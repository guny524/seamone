"""긴 녹음의 발화별 전사 입력과 출력, 입력 경계의 글자 누락과 반복을 확인한다."""

from bisect import bisect_left, bisect_right
from collections import Counter
from dataclasses import dataclass
from itertools import accumulate, pairwise

from seamone_research import decoded_windows, outside_references, reference_scores
from seamone_research.bench_inputs import (
    SAMPLE_RATE,
    SPEECH,
    engine_metadata,
    recording_pair,
    required_items,
    required_text,
    sample_counter,
    sample_range,
    score_recording,
)
from seamone_research.cer import NORMALIZATION_VERSION, count_errors, normalize

NS_PER_SECOND = 1_000_000_000


def _elapsed_ns(timing: dict, field: str, ran: bool) -> int:
    value = timing.get(field) if isinstance(timing, dict) else None
    if type(value) is not int or not 0 <= value < 2**64 or (value > 0) != ran:
        raise ValueError(f"{field}에는 실행한 단계만 양의 정수 나노초를 기록한다")
    return value


def recording_timing(run: dict, timing: dict) -> dict:
    """한 번 처리한 시간에 발화 감지 비용을 더하고, 비율은 원본 길이를 기준으로 계산한다."""
    if "engine" not in run:
        raise ValueError("처리 시간에는 전사기와 기기 설정이 필요하다")
    samples, selected = run["input_samples"], run["selected_samples"]
    detected = run["vad"] is not None
    if not detected and selected != samples:
        raise ValueError("발화 감지를 껐을 때는 녹음 전체를 전사해야 한다")
    vad_ns = _elapsed_ns(timing, "vad_ns", detected)
    transcription_ns = _elapsed_ns(timing, "transcription_ns", selected > 0)
    processing_secs = (vad_ns + transcription_ns) / NS_PER_SECOND
    audio_secs = samples / SAMPLE_RATE
    return {
        "vad_ns": vad_ns,
        "transcription_ns": transcription_ns,
        "audio_secs": audio_secs,
        "selected_secs": selected / SAMPLE_RATE,
        "processing_secs": processing_secs,
        "rtf": processing_secs / audio_secs,
        "speed_x": audio_secs / processing_secs,
    }


@dataclass(frozen=True)
class Line:
    start: int
    end: int
    text: str
    overlapping: bool = False
    kind: str | None = None


@dataclass(frozen=True)
class Chunk:
    start: int
    end: int
    segments: list[Line]


def _line(item: dict, samples: int, field: str) -> Line:
    start, end = sample_range(item, samples)
    keys = {"start", "end", field}
    kind = None
    if field == "ref":
        kind = item.get("kind", "speech")
        if kind not in SPEECH:
            raise ValueError("정답 발화의 종류는 speech 또는 short_speech여야 한다")
        if "kind" in item:
            keys.add("kind")
    if set(item) != keys or not isinstance(item[field], str):
        raise ValueError(f"각 구간에는 start, end와 문자열 {field}가 필요하다")
    return Line(start, end, item[field], kind=kind)


def _groups(lines: list[Line]) -> list[Line]:
    """서로 겹치는 정답들은 한 묶음으로 남겨 채점에서 제외한다."""
    groups: list[Line] = []
    for line in lines:
        if not normalize(line.text):
            raise ValueError("정규화 후 정답이 비어 있다")
        if groups and line.start < groups[-1].end:
            prev = groups.pop()
            groups.append(Line(prev.start, max(line.end, prev.end), "", overlapping=True))
        else:
            groups.append(line)
    return groups


def _chunks(predictions: dict, samples: int) -> list[Chunk]:
    rows = predictions.get("chunks")
    if not isinstance(rows, list):
        raise ValueError("실제 전사기에 넣은 구간 목록이 필요하다")
    chunks: list[Chunk] = []
    for row in rows:
        start, end = sample_range(row, samples)
        if chunks and start < chunks[-1].end:
            raise ValueError("입력 구간이 겹치거나 시간 순서와 다르다")
        if not isinstance(row.get("segments"), list):
            raise ValueError("출력이 없는 구간도 전사 줄의 빈 목록이 필요하다")
        segments = []
        for item in row["segments"]:
            line = _line(item, samples, "text")
            if line.start < start or line.end > end:
                raise ValueError("전사 줄이 해당 입력 구간을 벗어났다")
            if normalize(line.text):
                segments.append(line)
        chunks.append(Chunk(start, end, sorted(segments, key=lambda seg: seg.start)))
    return chunks


def _summary(rows: list[dict]) -> dict:
    return {
        "references": len(rows),
        "input_samples": sum(row["end"] - row["start"] for row in rows),
        "selected_samples": sum(row["selected_samples"] for row in rows),
        "partial_input": sum(0 < r["selected_samples"] < r["end"] - r["start"] for r in rows),
        "counts": dict(Counter(row["status"] for row in rows)),
    }


def coverage_report(rows: list[dict]) -> dict:
    return {
        "speech": _summary(rows),
        "short_speech": _summary([row for row in rows if row["kind"] == "short_speech"]),
        "utterances": rows,
    }


def _coverage(utterances: list[Line], chunks: list[Chunk]) -> dict:
    """정답마다 실제 입력과 글의 유무를 따로 센다. 같은 전사 줄을 여럿에 귀속하지 않는다."""
    selected = sample_counter([(chunk.start, chunk.end) for chunk in chunks])
    lines = [line for chunk in chunks for line in chunk.segments]
    text_starts = [line.start for line in lines]
    text_ends = list(accumulate((line.end for line in lines), max, initial=0))

    def furthest_end(position: int) -> int:
        """주어진 시각 전에 시작한 전사 줄 중 가장 늦은 끝을 찾는다."""
        return text_ends[bisect_left(text_starts, position)]

    def transcript(start: int, end: int) -> str:
        """누적 종료 시각으로 첫 후보를 찾고 그 뒤에 시작했지만 먼저 끝난 줄은 제외한다."""
        first = bisect_right(text_ends, start) - 1
        limit = bisect_left(text_starts, end)
        return "".join(line.text for line in lines[first:limit] if line.end > start)

    rows = []
    previous_end = 0
    for i, ref in enumerate(utterances):
        kept = selected(ref.start, ref.end)
        text_end = furthest_end(ref.end)
        next_start = utterances[i + 1].start if i + 1 < len(utterances) else None
        overlapping = reference_scores.overlaps_reference(
            ref.start, ref.end, previous_end, next_start
        )
        if not kept:
            status = "no_input"
        elif text_end <= ref.start:
            status = "no_text"
        elif (
            overlapping
            or furthest_end(previous_end) > ref.start
            or (next_start is not None and text_end > next_start)
        ):
            status = "ambiguous_text"
        else:
            status = "text_overlap"
        hypothesis = transcript(ref.start, ref.end) if status == "text_overlap" else ""
        previous_end = max(previous_end, ref.end)
        rows.append(
            {
                "start": ref.start,
                "end": ref.end,
                "kind": ref.kind,
                "selected_samples": kept,
                "status": status,
                "characters": reference_scores.score(
                    ref.text, hypothesis, status, overlapping=overlapping
                ),
            }
        )
    return coverage_report(rows)


def _inside(chunk: Chunk, reference: Line, neighbor: Line | None) -> str | None:
    """같은 발화에 걸친 줄은 모두 세고, 앞뒤의 다른 발화까지 걸친 줄만 보류한다."""
    parts = []
    for line in chunk.segments:
        if line.end <= reference.start or line.start >= reference.end:
            continue
        if neighbor and line.start < neighbor.end and neighbor.start < line.end:
            return None
        parts.append(line.text)
    return "".join(parts)


def _kind(ref: str, left: str, right: str) -> str:
    ref = normalize(ref)
    combined = normalize(left + right)
    if not combined:
        return "empty"
    if combined == ref:
        return "exact"
    left, right = normalize(left), normalize(right)
    if combined != left + right:
        return "other_error"
    extra = len(combined) - len(ref)
    if extra < 0 and ref.startswith(left) and ref.endswith(right):
        return "omission_candidate"
    if (
        0 < extra <= min(len(left), len(right))
        and left[-extra:] == right[:extra]
        and left + right[extra:] == ref
    ):
        return "repeat_candidate"
    return "other_error"


def _score(references: list[Line], index: int, first: Chunk, second: Chunk) -> dict:
    reference = references[index]
    if reference.overlapping:
        return {"kind": "overlapping_references"}
    if reference.start < first.start or reference.end > second.end:
        return {"kind": "outside_pair"}
    previous = references[index - 1] if index else None
    following = references[index + 1] if index + 1 < len(references) else None
    left, right = _inside(first, reference, previous), _inside(second, reference, following)
    if left is None or right is None:
        return {"kind": "ambiguous_segments"}
    counts = count_errors(reference.text, left + right)
    return {
        "kind": _kind(reference.text, left, right),
        "chars": counts.reference_chars,
        "errors": counts.errors,
    }


def evaluate(labels: dict, predictions: dict) -> dict:
    recording = recording_pair(labels, predictions)
    if "engine" in predictions:
        if predictions.get("language") != "ko" or "vad" not in predictions:
            raise ValueError("기기 측정에 한국어 지정과 발화 감지 설정이 필요하다")
        recording.update(engine_metadata(predictions))
        recording["language"] = "ko"
        recording["vad"] = None if predictions["vad"] is None else required_text(predictions, "vad")
    utterances = [
        _line(item, recording["input_samples"], "ref")
        for item in required_items(labels, "utterances")
    ]
    utterances.sort(key=lambda line: line.start)
    references = _groups(utterances)
    starts = [line.start for line in references]
    chunks = _chunks(predictions, recording["input_samples"])
    input_ranges = [
        {"start": c.start, "end": c.end, "nonempty_segments": len(c.segments)} for c in chunks
    ]
    if "decoded_ms" in predictions:
        recording["window_timestamps"] = decoded_windows.report(predictions, input_ranges)
    if "decoder_called" in predictions:
        recording["decoder_input"] = decoded_windows.decoder_input(
            recording, predictions["decoder_called"]
        )
    recording["selected_samples"] = sum(chunk.end - chunk.start for chunk in chunks)
    if "timing" in predictions:
        recording["timing"] = recording_timing(recording, predictions["timing"])
    boundaries = []
    gaps = 0
    for first, second in pairwise(chunks):
        cut = second.start
        if first.end != cut:
            gaps += 1
            continue
        index = bisect_left(starts, cut) - 1
        if index < 0 or references[index].end <= cut:
            result = {"kind": "no_reference"}
        else:
            result = _score(references, index, first, second)
        boundaries.append({"sample": cut, **result})
    scored = [row for row in boundaries if "chars" in row]
    chars = sum(row["chars"] for row in scored)
    errors = sum(row["errors"] for row in scored)
    return {
        **recording,
        "normalization": NORMALIZATION_VERSION,
        "chunks": len(chunks),
        "input_ranges": input_ranges,
        "coverage": _coverage(utterances, chunks),
        "outside_references": outside_references.report(
            labels,
            [(ref.start, ref.end) for ref in references],
            ((s.start, s.end, s.text) for chunk in chunks for s in chunk.segments),
        ),
        "gaps": gaps,
        "boundaries": boundaries,
        "unscored": dict(Counter(row["kind"] for row in boundaries if "chars" not in row)),
        "scored": {
            "counts": dict(Counter(row["kind"] for row in scored)),
            "chars": chars,
            "errors": errors,
            "cer": errors / chars if chars else None,
        },
    }


def main() -> None:
    score_recording(__doc__, evaluate)


if __name__ == "__main__":
    main()
