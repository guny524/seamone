"""같은 녹음에서 두 발화 감지 방식이 실제로 전사기에 보낸 음성을 대조한다."""

import argparse
import json
from collections import Counter
from collections.abc import Callable
from pathlib import Path

from seamone_research import compare_boundaries, decoded_windows
from seamone_research.bench_inputs import NON_SPEECH, sample_counter
from seamone_research.outside_references import Timeline

type Spans = list[tuple[int, int]]
type SampleCount = Callable[[int, int], int]


def _intersection(before: Spans, after: Spans) -> Spans:
    """각 실행에서 겹치지 않고 시간순인 호출 구간을 한 번씩만 훑는다."""
    common = []
    i = j = 0
    while i < len(before) and j < len(after):
        a, b = before[i]
        c, d = after[j]
        start, end = max(a, c), min(b, d)
        if start < end:
            common.append((start, end))
        if b <= d:
            i += 1
        if d <= b:
            j += 1
    return common


def _samples(spans: Spans, timeline: Timeline) -> dict[str, int]:
    total = sum(b - a for a, b in spans)

    def count_in(count: SampleCount) -> int:
        return sum(count(a, b) for a, b in spans)

    inside = count_in(timeline.speech)
    labeled = {kind: count_in(count) for kind, count in timeline.counts.items()}
    confirmed = sum(labeled.values())
    return {
        "all": total,
        "inside_references": inside,
        "outside_references": total - inside,
        "confirmed_non_speech": confirmed,
        "unverified": total - inside - confirmed,
        **labeled,
    }


def _sample_changes(before: Spans, after: Spans, common: Spans, timeline: Timeline) -> dict:
    left, right, shared = (_samples(blocks, timeline) for blocks in (before, after, common))
    return {
        kind: {
            "baseline": count,
            "candidate": right[kind],
            "removed": count - shared[kind],
            "added": right[kind] - shared[kind],
        }
        for kind, count in left.items()
    }


def _outside_windows(
    spans: Spans, timeline: Timeline, shared: SampleCount, field: str
) -> list[dict]:
    """발화 밖 호출마다 다른 실행에서 전혀 전달하지 않은 샘플의 수를 기록한다."""
    windows = []
    for start, end in spans:
        kind = timeline.kind(start, end)
        if kind is not None:
            windows.append(
                {"start": start, "end": end, "kind": kind, field: end - start - shared(start, end)}
            )
    return windows


def _outside_calls(before: list[dict], after: list[dict]) -> dict:
    def counts(windows: list[dict]) -> Counter:
        totals = Counter(row["kind"] for row in windows)
        totals["confirmed_non_speech"] = sum(totals[k] for k in (*NON_SPEECH, "mixed"))
        return totals

    left, right = counts(before), counts(after)
    return {
        kind: {"baseline": left[kind], "candidate": right[kind], "delta": right[kind] - left[kind]}
        for kind in ("confirmed_non_speech", *NON_SPEECH, "mixed", "unverified")
    }


def _change(before: int, after: int) -> str:
    if before:
        return "both" if after else "lost"
    return "gained" if after else "neither"


def _utterances(
    baseline: dict, candidate: dict, references: list[dict], shared: SampleCount
) -> list[dict]:
    before = decoded_windows.reference_inputs(baseline)
    after = decoded_windows.reference_inputs(candidate)
    rows = []
    for ref, left, right in zip(references, before, after, strict=True):
        kept = shared(ref["start"], ref["end"])
        rows.append(
            {
                **ref,
                "baseline": left,
                "candidate": right,
                "removed_samples": left["called_samples"] - kept,
                "added_samples": right["called_samples"] - kept,
                "change": _change(left["called_samples"], right["called_samples"]),
            }
        )
    return rows


def _summary(rows: list[dict]) -> dict:
    counts = Counter(row["change"] for row in rows)
    return {key: counts[key] for key in ("lost", "gained", "both", "neither")}


def compare(baseline: dict, candidate: dict) -> dict:
    """발화별 입력은 겹말을 각각 세고, 녹음 전체에서는 같은 시각을 한 번만 센다."""
    identity, references = compare_boundaries.checked_detection_pair(baseline, candidate)
    timeline = Timeline(
        identity["input_samples"],
        compare_boundaries.reference_spans(references),
        baseline["outside_references"]["non_speech"],
    )
    before, after = (decoded_windows.called_ranges(run) for run in (baseline, candidate))
    common = _intersection(before, after)
    shared = sample_counter(common)
    rows = _utterances(baseline, candidate, references, shared)
    left = _outside_windows(before, timeline, shared, "removed_samples")
    right = _outside_windows(after, timeline, shared, "added_samples")
    return {
        **identity,
        "called_samples": _sample_changes(before, after, common, timeline),
        "calls_outside_references": _outside_calls(left, right),
        "outside_windows": {"baseline": left, "candidate": right},
        "speech": _summary(rows),
        "short_speech": _summary([row for row in rows if row["kind"] == "short_speech"]),
        "utterances": rows,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--baseline", required=True, type=Path)
    parser.add_argument("--candidate", required=True, type=Path)
    args = parser.parse_args()
    try:
        result = compare(
            compare_boundaries.read_report(args.baseline),
            compare_boundaries.read_report(args.candidate),
        )
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
