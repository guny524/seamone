"""전사 경계에서만 시간을 나눠 원본 녹음의 길이와 화자별 길이를 따로 센다."""

from collections import Counter, defaultdict
from dataclasses import dataclass, field
from itertools import pairwise


@dataclass(frozen=True)
class Turn:
    speaker: int | None
    start: int
    end: int
    text: str


@dataclass
class Coverage:
    matched_samples: int = 0
    missing_samples: int = 0
    unresolved_samples: int = 0

    def record(self, speaker: int, active: Counter, length: int) -> None:
        if speaker in active:
            self.matched_samples += length
        elif None in active:
            self.unresolved_samples += length
        else:
            self.missing_samples += length


@dataclass
class SpeakerTime:
    solo: Coverage = field(default_factory=Coverage)
    overlap: Coverage = field(default_factory=Coverage)
    stacked_samples: int = 0
    outside_samples: int = 0


@dataclass
class Timeline:
    speech_samples: int = 0
    overlap_samples: int = 0
    uncovered_speech_samples: int = 0
    unassigned_samples: int = 0
    text_in_silence_samples: int = 0

    def record(self, reference: Counter, output: Counter, length: int) -> None:
        if reference:
            self.speech_samples += length
            if len(reference) > 1:
                self.overlap_samples += length
            if not output:
                self.uncovered_speech_samples += length
        elif output:
            self.text_in_silence_samples += length
        if None in output:
            self.unassigned_samples += length


def _changes(turns: list[Turn]) -> dict[int, Counter]:
    events = defaultdict(Counter)
    for turn in turns:
        events[turn.start][turn.speaker] += 1
        events[turn.end][turn.speaker] -= 1
    return events


def measure(reference: list[Turn], output: list[Turn]) -> tuple[Timeline, dict[int, SpeakerTime]]:
    """같은 시각의 시작과 끝을 함께 반영한 뒤 다음 경계까지 한 번만 센다."""
    expected, observed = _changes(reference), _changes(output)
    labels, lines = Counter(), Counter()
    clock = Timeline()
    times = defaultdict(SpeakerTime)
    for start, end in pairwise(sorted(expected.keys() | observed.keys())):
        labels += expected.get(start, Counter())
        lines += observed.get(start, Counter())
        if any(count > 1 for count in labels.values()):
            raise ValueError("같은 화자의 정답 구간이 겹친다")
        length = end - start
        clock.record(labels, lines, length)
        for speaker in labels:
            current = times[speaker]
            group = current.overlap if len(labels) > 1 else current.solo
            group.record(speaker, lines, length)
        for speaker, count in lines.items():
            if speaker is None:
                continue
            if speaker not in labels:
                times[speaker].outside_samples += length
            if count > 1:
                times[speaker].stacked_samples += length
    return clock, times
