"""한 녹음에서 발화 감지를 켰을 때 달라지는 입력 길이, 처리 시간과 글자 오류를 비교한다."""

import argparse
import json
import re
from bisect import bisect_left, bisect_right
from collections import Counter
from pathlib import Path

from seamone_research import decoded_windows, outside_references, reference_scores
from seamone_research.bench_boundaries import (
    NS_PER_SECOND,
    coverage_report,
    recording_timing,
)
from seamone_research.bench_inputs import (
    SAMPLE_RATE,
    SPEECH,
    engine_metadata,
    recording_pair,
    required_integer,
    required_items,
    required_text,
    sample_counter,
    sample_range,
    unique_fields,
)
from seamone_research.cer import NORMALIZATION_VERSION


def _digest(report: dict, field: str) -> str:
    value = required_text(report, field)
    if not re.fullmatch("[0-9a-f]{64}", value):
        raise ValueError(f"{field}에 SHA-256 값이 필요하다")
    return value


def _same_recording(before: dict, after: dict) -> tuple[dict, str]:
    recording = recording_pair(before, after)
    engine = engine_metadata(before)
    if engine != engine_metadata(after):
        raise ValueError("전사기, 가중치와 기기 실행 조건이 같아야 한다")
    labels = _digest(before, "labels_sha256")
    if _digest(after, "labels_sha256") != labels:
        raise ValueError("정답 파일이 다르다")
    for run in (before, after):
        if run.get("language") != "ko" or run.get("normalization") != NORMALIZATION_VERSION:
            raise ValueError("한국어 지정과 글자 정규화 기준을 확인해야 한다")
    return {
        **recording,
        **engine,
        "language": "ko",
        "normalization": NORMALIZATION_VERSION,
    }, labels


def _identity(full: dict, detected: dict) -> dict:
    recording, labels = _same_recording(full, detected)
    if "vad" not in full or full["vad"] is not None:
        raise ValueError("기준 실행에서는 발화 감지를 꺼야 한다")
    return {
        **recording,
        "vad": required_text(detected, "vad"),
        "labels_sha256": labels,
        "full_predictions_sha256": _digest(full, "predictions_sha256"),
        "detected_predictions_sha256": _digest(detected, "predictions_sha256"),
    }


def _ranges(run: dict) -> tuple[list[tuple[int, int]], list[tuple[int, int]]]:
    windows = run.get("input_ranges")
    if not isinstance(windows, list) or len(windows) != required_integer(run, "chunks"):
        raise ValueError("실제 입력 구간 목록과 개수가 다르다")
    ranges = []
    with_text = []
    for window in windows:
        start, end = sample_range(window, run["input_samples"])
        if ranges and start < ranges[-1][1]:
            raise ValueError("전사 입력이 겹치거나 시간 순서와 다르다")
        ranges.append((start, end))
        lines = required_integer(window, "nonempty_segments")
        if lines < 0:
            raise ValueError("전사 줄 수는 음수가 될 수 없다")
        if lines:
            with_text.append((start, end))
    total = sum(end - start for start, end in ranges)
    if total != required_integer(run, "selected_samples"):
        raise ValueError("입력 구간과 합계가 다르다")
    if run["vad"] is None and total != run["input_samples"]:
        raise ValueError("기준 실행에서 원본 녹음 일부가 빠졌다")
    return ranges, with_text


def reference_spans(rows: list[dict]) -> list[tuple[int, int]]:
    """시작 시각 순으로 검증한 정답 구간이 덮는 시간을 중복 없이 구한다."""
    spans = []
    for row in rows:
        start, end = row["start"], row["end"]
        if spans and start <= spans[-1][1]:
            start, previous_end = spans.pop()
            end = max(end, previous_end)
        spans.append((start, end))
    return spans


def _possible_text_ranges(
    windows: list[tuple[int, int]], blank: list[tuple[int, int]]
) -> list[tuple[int, int]]:
    """전사 줄이 있는 각 입력에서 글이 없다고 보고된 정답 구간을 뺀다."""
    possible = []
    i = 0
    for start, end in windows:
        before = len(possible)
        cursor = start
        while i < len(blank) and blank[i][0] < end:
            left, right = blank[i]
            if cursor < left:
                possible.append((cursor, left))
            cursor = max(cursor, right)
            if cursor >= end:
                break
            i += 1
        if cursor < end:
            possible.append((cursor, end))
        if len(possible) == before:
            raise ValueError("전사 줄이 있는 입력 전체가 글이 없는 것으로 표시됐다")
    return possible


def _cover_references(
    pending: list[tuple[int, int]], candidates: list[tuple[int, int]], available: int
) -> None:
    """끝이 이른 정답부터 채운다. 같은 입력에서는 가장 멀리 닿는 줄이 이후 정답도 덮는다.

    정답이 여러 입력에 걸치면 앞 입력부터 써야 뒤 입력에만 있는 정답에 쓸 줄을 남긴다.
    pending은 (끝, 시작) 역순이고, 후보 줄은 (시작, 끝)으로 받아 시작이 이른 순서로 꺼낸다.
    """
    candidates.sort(reverse=True)
    while available and pending and candidates:
        end, start = pending[-1]
        reach = 0
        while candidates and candidates[-1][0] < end:
            reach = max(reach, candidates.pop()[1])
        if reach <= start:
            return
        while pending and pending[-1][1] < reach:
            pending.pop()
        available -= 1


def _check_line_times(
    run: dict,
    intervals: list[list[tuple[int, int]]],
    blank: list[tuple[int, int]],
    shared: list[tuple[int, int]],
) -> None:
    """정규화 후 남은 줄 수로 발화별 글 유무와 귀속 판정이 동시에 가능한지 확인한다."""
    rows = run["coverage"]["utterances"]
    starts = [row["start"] for row in rows]
    ends = sorted(row["end"] for row in rows)
    no_text = sample_counter(blank)
    must_share = sample_counter(shared)
    exclusive = sample_counter(
        [(row["start"], row["end"]) for row in rows if row["status"] == "text_overlap"]
    )
    pending = sorted(
        (
            (row["end"], row["start"])
            for row in rows
            if row["status"] in ("text_overlap", "ambiguous_text")
        ),
        reverse=True,
    )
    outside = run.get("outside_references")
    expected = (
        Counter((s["start"], s["end"]) for s in outside["segments"]) if outside else Counter()
    )
    for window, lines in zip(run["input_ranges"], intervals, strict=True):
        needed = window["nonempty_segments"]
        candidates = []
        eligible = 0
        for start, end in lines:
            hits = bisect_left(starts, end) - bisect_right(ends, start)
            if outside is not None and not hits:
                if expected[start, end]:
                    expected[start, end] -= 1
                    needed -= 1
            elif not no_text(start, end) and (hits <= 1 or not exclusive(start, end)):
                eligible += 1
                if hits > 1 or not must_share(start, end):
                    candidates.append((start, end))
        if not 0 <= needed <= eligible:
            raise ValueError("전사 시각과 글이 남은 줄 수가 맞지 않는다")
        _cover_references(pending, candidates, needed)
    if any(expected.values()):
        raise ValueError("발화 밖 전사 줄이 해당 시각의 전사기 출력에 없다")
    if pending:
        raise ValueError("전사 줄의 시각과 개수로 발화별 글 유무와 귀속 판정을 설명할 수 없다")


def _check_text(
    rows: list[dict], with_text: list[tuple[int, int]], blank: list[tuple[int, int]]
) -> list[tuple[int, int]]:
    """정답끼리 겹치지 않아 전사 한 줄이 이웃 발화에 걸쳐야만 모호해지는 구간을 반환한다."""
    shared = []
    possible = sample_counter(_possible_text_ranges(with_text, blank))
    has_scores = any("characters" in row for row in rows)
    previous_end = 0
    for i, row in enumerate(rows):
        start, end = row["start"], row["end"]
        if row["status"] in ("text_overlap", "ambiguous_text") and not possible(start, end):
            raise ValueError("해당 발화에 전사 줄이 걸릴 수 있는 시각이 없다")
        next_start = rows[i + 1]["start"] if i + 1 < len(rows) else None
        overlapping = reference_scores.overlaps_reference(start, end, previous_end, next_start)
        if row["status"] == "text_overlap" and overlapping:
            raise ValueError("다른 정답과 겹치는 발화의 글을 한 발화에 귀속할 수 없다")
        if row["status"] == "ambiguous_text" and not overlapping:
            shared.append((start, end))
        if has_scores:
            reference_scores.validate(row, overlapping=overlapping)
        previous_end = max(previous_end, end)
    return shared


def _checked_coverage(run: dict) -> dict:
    ranges, with_text = _ranges(run)
    selected = sample_counter(ranges)
    coverage = run.get("coverage")
    rows = required_items(coverage, "utterances")
    previous = 0
    for row in rows:
        start, end = sample_range(row, run["input_samples"])
        if start < previous or row.get("kind") not in SPEECH:
            raise ValueError("정답 발화의 순서나 종류가 잘못됐다")
        previous = start
        kept = selected(start, end)
        if required_integer(row, "selected_samples") != kept:
            raise ValueError("발화에 남은 샘플 수와 실제 전사 입력이 다르다")
        allowed = ("no_text", "text_overlap", "ambiguous_text") if kept else ("no_input",)
        if row.get("status") not in allowed:
            raise ValueError("발화의 전사 입력과 글 유무 판정이 맞지 않는다")
    speech = reference_spans(rows)
    blank = reference_spans([row for row in rows if row["status"] == "no_text"])
    if "outside_references" in run:
        with_text = outside_references.checked_windows(run, speech, blank)
    shared = _check_text(rows, with_text, blank)
    trace = decoded_windows.checked_trace(run)
    totals = None
    if trace is not None:
        totals, intervals = trace
        _check_line_times(run, intervals, blank, shared)
    checked = coverage_report(rows)
    if coverage != checked:
        raise ValueError("발화별 판정과 보고서의 합계가 다르다")
    skipped = sum(end - start - selected(start, end) for start, end in speech)
    return checked | {"skipped_inside": skipped, "window_timestamps": totals}


def _change(before: str, after: str) -> str:
    if "ambiguous_text" in (before, after):
        return "ambiguous"
    if before == "text_overlap":
        return "both_overlap" if after == "text_overlap" else f"lost_{after}"
    return "gained" if after == "text_overlap" else "both_empty"


def _same_reference(before: dict, after: dict) -> dict:
    reference = {key: before[key] for key in ("start", "end", "kind")}
    if any(after[key] != value for key, value in reference.items()):
        raise ValueError("두 실행의 정답 시각이나 발화 종류가 다르다")
    return reference


def _pair(before: dict, after: dict) -> dict:
    reference = _same_reference(before, after)
    if "characters" in before and "characters" in after:
        reference["characters"] = reference_scores.pair(before["characters"], after["characters"])
    return {
        **reference,
        "selected_samples": after["selected_samples"],
        "full_status": before["status"],
        "detected_status": after["status"],
        "change": _change(before["status"], after["status"]),
    }


def _summary(rows: list[dict], coverage: dict) -> dict:
    return {
        "references": coverage["references"],
        "dropped_inputs": coverage["counts"].get("no_input", 0),
        "partial_inputs": coverage["partial_input"],
        "changes": dict(Counter(row["change"] for row in rows)),
    }


def _checked_timing(run: dict) -> dict | None:
    if "timing" not in run:
        return None
    reported = run["timing"]
    checked = recording_timing(run, reported)
    if reported != checked or any(isinstance(value, bool) for value in reported.values()):
        raise ValueError("저장한 처리 시간이나 속도가 단계별 측정값과 다르다")
    return checked


def _compare_timing(full: dict, detected: dict) -> dict:
    before, after = _checked_timing(full), _checked_timing(detected)
    delta = None
    if before is not None and after is not None:
        delta_ns = after["vad_ns"] + after["transcription_ns"] - before["transcription_ns"]
        delta = delta_ns / NS_PER_SECOND
    return {"full": before, "detected": after, "processing_delta_secs": delta}


def _add_decoder_inputs(full: dict, detected: dict, rows: list[dict], short: list[dict]) -> dict:
    """기존 전사 판정과 채점은 보존하고 비교할 발화에만 호출 내역을 붙인다."""
    totals = decoded_windows.compare_decoder_input(full, detected)
    before = decoded_windows.reference_inputs(full)
    after = decoded_windows.reference_inputs(detected)
    for row, left, right in zip(rows, before, after, strict=True):
        row["decoder_input"] = {"full": left, "detected": right}

    def counts(group: list[dict]) -> dict:
        return {
            side: None
            if totals[side] is None
            else dict(Counter(row["decoder_input"][side]["status"] for row in group))
            for side in ("full", "detected")
        }

    return {**totals, "speech": counts(rows), "short_speech": counts(short)}


def compare(full: dict, detected: dict) -> dict:
    """입력 경계가 달라져도 같은 정답 발화끼리 대조하고 두 실행에서 채점 가능한 글을 비교한다."""
    identity = _identity(full, detected)
    baseline = _checked_coverage(full)
    before = baseline["utterances"]
    coverage = _checked_coverage(detected)
    if "window_timestamps" in full or "window_timestamps" in detected:
        identity["window_timestamps"] = {
            "full": baseline["window_timestamps"],
            "detected": coverage["window_timestamps"],
        }
    if "timing" in full or "timing" in detected:
        identity["timing"] = _compare_timing(full, detected)
    after = coverage["utterances"]
    if len(before) != len(after):
        raise ValueError("두 실행의 정답 발화 수가 다르다")
    rows = [_pair(a, b) for a, b in zip(before, after, strict=True)]
    if "outside_references" in full or "outside_references" in detected:
        identity["outside_references"] = outside_references.compare(
            full.get("outside_references"), detected.get("outside_references")
        )
    skipped = identity["input_samples"] - detected["selected_samples"]
    short = [r for r in rows if r["kind"] == "short_speech"]
    if "decoder_input" in full or "decoder_input" in detected:
        identity["decoder_input"] = _add_decoder_inputs(full, detected, rows, short)
    if "characters" in rows[0]:
        identity["characters"] = {
            "speech": reference_scores.summary(rows),
            "short_speech": reference_scores.summary(short),
        }
    elif "characters" in before[0] or "characters" in after[0]:
        identity["characters"] = None
    return {
        **identity,
        "selected_samples": detected["selected_samples"],
        "skipped_seconds": skipped / SAMPLE_RATE,
        "skipped_samples": {
            "inside_references": coverage["skipped_inside"],
            "outside_references": skipped - coverage["skipped_inside"],
        },
        "speech": _summary(rows, coverage["speech"]),
        "short_speech": _summary(short, coverage["short_speech"]),
        "utterances": rows,
    }


def checked_detection_pair(baseline: dict, candidate: dict) -> tuple[dict, list[dict]]:
    """같은 조건에서 감지한 두 보고서의 실제 호출과 기준 시각을 대조한다."""
    recording, labels = _same_recording(baseline, candidate)
    identity = {**recording, "labels_sha256": labels}
    for side, run in (("baseline", baseline), ("candidate", candidate)):
        identity[side] = {
            "vad": required_text(run, "vad"),
            "predictions_sha256": _digest(run, "predictions_sha256"),
        }
        _checked_coverage(run)
        _checked_timing(run)
        calls = decoded_windows.checked_decoder_input(run)
        if calls is None or "outside_references" not in run:
            raise ValueError("두 실행 모두 디코더 호출과 발화 밖 구간의 기록이 필요하다")
        identity[side].update(calls)
    if (
        baseline["outside_references"]["non_speech"]
        != candidate["outside_references"]["non_speech"]
    ):
        raise ValueError("두 보고서의 말 없는 구간 표시가 다르다")
    before, after = (run["coverage"]["utterances"] for run in (baseline, candidate))
    if len(before) != len(after):
        raise ValueError("두 실행의 정답 발화 수가 다르다")
    references = []
    for left, right in zip(before, after, strict=True):
        references.append(_same_reference(left, right))
        if "characters" in left and "characters" in right:
            reference_scores.pair(left["characters"], right["characters"])
    return identity, references


def read_report(path: Path) -> dict:
    with path.open(encoding="utf-8-sig") as source:
        return json.load(source, object_pairs_hook=unique_fields)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--full", required=True, type=Path)
    parser.add_argument("--detected", required=True, type=Path)
    args = parser.parse_args()
    try:
        result = compare(read_report(args.full), read_report(args.detected))
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
