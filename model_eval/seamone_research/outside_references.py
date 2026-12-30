"""긴 전사에서 정답 발화에 전혀 걸리지 않는 글과 말이 없다고 확인한 구간을 대조한다."""

from bisect import bisect_right
from collections import Counter
from collections.abc import Iterable
from sys import maxsize

from seamone_research.bench_inputs import NON_SPEECH, sample_counter, sample_range
from seamone_research.cer import normalize


class Timeline:
    """같은 녹음의 정답 구간과 말이 없다고 확인한 구간을 원본 시각으로 조회한다."""

    def __init__(self, samples: int, speech: list[tuple[int, int]], marks: list[dict]):
        self.speech = sample_counter(speech)
        if not isinstance(marks, list):
            raise ValueError("말 없는 구간에는 목록이 필요하다")
        ranges = {kind: [] for kind in NON_SPEECH}
        previous = 0
        for row in marks:
            start, end = sample_range(row, samples)
            if start < previous or self.speech(start, end):
                raise ValueError("말 없는 구간은 시각순으로 발화 및 다른 표시와 겹치지 않아야 한다")
            if (
                set(row) != {"start", "end", "kind", "ref"}
                or row["kind"] not in NON_SPEECH
                or row["ref"] != ""
            ):
                raise ValueError("무음, 소음, 음악 구간의 정답은 빈 문자열이어야 한다")
            ranges[row["kind"]].append((start, end))
            previous = end
        self.counts = {kind: sample_counter(spans) for kind, spans in ranges.items()}

    def kind(self, start: int, end: int) -> str | None:
        """한 샘플이라도 발화와 겹치면 제외한다. 나머지는 줄 전체가 확인돼야 분류한다."""
        if self.speech(start, end):
            return None
        covered = 0
        for kind, count in self.counts.items():
            length = count(start, end)
            if length == end - start:
                return kind
            covered += length
        return "mixed" if covered == end - start else "unverified"


def report(
    labels: dict, speech: list[tuple[int, int]], lines: Iterable[tuple[int, int, str]]
) -> dict:
    marks = labels.get("non_speech", [])
    timeline = Timeline(labels["input_samples"], speech, marks)
    segments = []
    for start, end, text in lines:
        kind = timeline.kind(start, end)
        if kind is not None:
            segments.append(
                {"start": start, "end": end, "characters": len(normalize(text)), "kind": kind}
            )
    return {"non_speech": marks, "segments": segments}


def _line_counts(run: dict, timeline: Timeline, segments: list[dict]) -> Counter[int]:
    windows = run["input_ranges"]
    starts = [window["start"] for window in windows]
    counts = Counter()
    previous = 0
    for row in segments:
        start, end = sample_range(row, run["input_samples"])
        i = bisect_right(starts, start) - 1
        if start < previous or i < 0 or end > windows[i]["end"]:
            raise ValueError("발화 밖 전사 줄은 시각순으로 한 입력 구간 안에 있어야 한다")
        kind = timeline.kind(start, end)
        if (
            kind is None
            or set(row) != {"start", "end", "kind", "characters"}
            or row["kind"] != kind
            or type(row["characters"]) is not int
            or not 0 < row["characters"] <= maxsize
        ):
            raise ValueError("발화 밖 전사 줄의 위치, 종류 또는 글자 수가 잘못됐다")
        counts[i] += 1
        previous = start
    return counts


def checked_windows(
    run: dict, speech: list[tuple[int, int]], blank: list[tuple[int, int]]
) -> list[tuple[int, int]]:
    """발화 밖의 전사 줄을 빼고 나서도 다른 전사 줄이 남은 입력 구간만 돌려준다."""
    outside = run["outside_references"]
    if (
        not isinstance(outside, dict)
        or set(outside) != {"non_speech", "segments"}
        or not isinstance(outside["segments"], list)
    ):
        raise ValueError("발화 밖 전사 줄과 말 없는 구간 표시가 필요하다")
    timeline = Timeline(run["input_samples"], speech, outside["non_speech"])
    counts = _line_counts(run, timeline, outside["segments"])
    no_text = sample_counter(blank)
    with_text = []
    for i, window in enumerate(run["input_ranges"]):
        start, end = window["start"], window["end"]
        remaining = window["nonempty_segments"] - counts[i]
        if remaining < 0:
            raise ValueError("입력 구간의 전사 줄 수와 발화 밖 전사 줄 수가 다르다")
        if remaining:
            if timeline.speech(start, end) == no_text(start, end):
                raise ValueError("발화가 없거나 글이 없는 발화만 있는 입력에 전사 줄이 남았다")
            with_text.append((start, end))
    return with_text


def _summary(segments: list[dict]) -> dict:
    lines = Counter(row["kind"] for row in segments)
    chars = Counter()
    for row in segments:
        chars[row["kind"]] += row["characters"]
    total = {"lines": len(segments), "characters": chars.total()}
    unverified = {"lines": lines["unverified"], "characters": chars["unverified"]}
    return {
        "total": total,
        "confirmed": {key: total[key] - unverified[key] for key in total},
        "unverified": unverified,
        "by_kind": {
            kind: {"lines": lines[kind], "characters": chars[kind]}
            for kind in (*NON_SPEECH, "mixed")
        },
    }


def compare(before: dict | None, after: dict | None) -> dict | None:
    if before is None or after is None:
        return None
    marks = before["non_speech"]
    if marks != after["non_speech"]:
        raise ValueError("두 보고서의 말 없는 구간 표시가 다르다")
    full, detected = _summary(before["segments"]), _summary(after["segments"])
    return {
        "labeled_samples": sum(row["end"] - row["start"] for row in marks),
        "full": full,
        "detected": detected,
        "delta": {
            group: {key: detected[group][key] - full[group][key] for key in full[group]}
            for group in ("total", "confirmed", "unverified")
        },
    }
