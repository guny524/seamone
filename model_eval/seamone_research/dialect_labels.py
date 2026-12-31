"""AI Hub 한국어 방언 발화 자료에서 실제 발화와 어절별 표지를 대조한다."""

import hashlib
import json
from collections.abc import Iterable
from dataclasses import dataclass
from decimal import Decimal
from pathlib import Path

from seamone_research.bench_inputs import label_documents, required_items, required_text
from seamone_research.cer import normalize
from seamone_research.dialect_words import WordPairs, word_pairs

REGIONS = {"118": "강원도", "119": "경상도", "120": "전라도", "121": "제주도", "122": "충청도"}
Key = tuple[str, str]


@dataclass(frozen=True, slots=True)
class Reference:
    source: str
    device: str
    speaker: str
    start: Decimal
    end: Decimal
    spoken: str
    standard: str | None
    group: str | None
    pairs: WordPairs | None


def _mark(word: dict) -> bool | None:
    if not isinstance(word, dict) or type(word.get("id")) is not int:
        return None
    spoken = word.get("eojeol")
    flag = word.get("isDialect")
    if not isinstance(spoken, str) or not spoken.strip() or not isinstance(flag, bool):
        return None
    standard = word.get("standard")
    if standard is not None and (
        not isinstance(standard, str) or (not flag and normalize(standard) != normalize(spoken))
    ):
        return None
    return flag


def _group(row: dict, spoken: str, standard: str | None) -> str | None:
    """발화 전체에 어절 표지가 있을 때만 방언 포함 여부를 정한다."""
    words = row.get("eojeolList")
    if not isinstance(words, list) or not words or "{" in spoken or "}" in spoken:
        return None
    flags = [_mark(word) for word in words]
    if None in flags or len({word["id"] for word in words}) != len(words):
        return None
    if normalize(" ".join(word["eojeol"] for word in words)) != normalize(spoken):
        return None
    if any(flags):
        return "dialectal"
    if standard is not None and normalize(standard) != normalize(spoken):
        return None
    return "standard"


def _time(row: dict, field: str) -> Decimal:
    value = row.get(field)
    if type(value) not in (int, Decimal) or value < 0:
        raise ValueError(f"{field}에 음수가 아닌 초 단위 숫자가 필요하다")
    return Decimal(value)


def _recording(row: dict, source: str, device: str) -> dict[Key, Reference]:
    recording = required_text(row, "id")
    speakers = [required_text(item, "id") for item in required_items(row, "speaker")]
    if len(set(speakers)) != len(speakers):
        raise ValueError("녹음 안에서 화자 번호가 중복됐다")
    labels = {}
    intervals = set()
    for turn in required_items(row, "utterance"):
        key = recording, required_text(turn, "id")
        speaker = required_text(turn, "speaker_id")
        start, end = _time(turn, "start"), _time(turn, "end")
        interval = speaker, start, end
        if speaker not in speakers or end <= start:
            raise ValueError("등록된 화자와 양의 발화 길이가 필요하다")
        if key in labels or interval in intervals:
            raise ValueError("녹음 안에서 같은 발화가 중복됐다")
        intervals.add(interval)
        spoken = required_text(turn, "dialect_form")
        if not normalize(spoken):
            raise ValueError("글자로 채점할 수 있는 발화 원문이 필요하다")
        standard = turn.get("standard_form")
        if standard is not None and not isinstance(standard, str):
            raise ValueError("표준어 대응문은 문자열이어야 한다")
        if standard is not None and not normalize(standard):
            standard = None
        group = _group(turn, spoken, standard)
        pairs = word_pairs(turn["eojeolList"], spoken, standard) if group == "dialectal" else None
        labels[key] = Reference(source, device, speaker, start, end, spoken, standard, group, pairs)
    return labels


def _check_region(row: dict, source: str) -> None:
    metadata = row.get("metadata", {})
    category = metadata.get("category", "") if isinstance(metadata, dict) else ""
    if isinstance(category, str):
        prefix = "".join(category.partition(">")[0].split())
        for code, region in REGIONS.items():
            if prefix in (region + "방언", region.removesuffix("도") + "방언") and source != code:
                raise ValueError("입력 자료 번호와 녹음의 지역 분류가 다르다")


def read_labels(inputs: list[list[str]]) -> dict[Key, Reference]:
    labels = {}
    recordings = set()
    for source, device, path in inputs:
        if source not in REGIONS or not device.strip():
            raise ValueError("방언 자료 번호와 녹음 장치 구분이 필요하다")
        for row in label_documents(Path(path)):
            recording = required_text(row, "id")
            if recording in recordings:
                raise ValueError("같은 녹음이 두 번 들어왔다")
            recordings.add(recording)
            _check_region(row, source)
            labels.update(_recording(row, source, device))
    if not labels:
        raise ValueError("시험용 방언 발화 정답이 없다")
    return labels


def match_prediction(row: dict, labels: dict[Key, Reference]) -> Key:
    key = required_text(row, "recording_id"), required_text(row, "id")
    ref = labels.get(key)
    if ref is None or (
        row.get("speaker_id"),
        _time(row, "start"),
        _time(row, "end"),
        row.get("dialect_form"),
    ) != (ref.speaker, ref.start, ref.end, ref.spoken):
        raise ValueError("전사 행의 녹음, 발화, 화자, 시각 또는 원문이 정답과 다르다")
    return key


def fingerprint(labels: dict[Key, Reference], keys: Iterable[Key]) -> str:
    digest = hashlib.sha256()
    for key in sorted(keys):
        ref = labels[key]
        fields = (
            key,
            ref.source,
            ref.device,
            ref.speaker,
            str(ref.start),
            str(ref.end),
            ref.spoken,
            ref.standard,
            ref.group,
            ref.pairs,
        )
        digest.update(json.dumps(fields, ensure_ascii=False, separators=(",", ":")).encode())
        digest.update(b"\n")
    return digest.hexdigest()
