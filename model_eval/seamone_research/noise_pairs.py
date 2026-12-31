"""AI Hub 소음 환경 자료의 녹음과 발화 위치에 저장 전사를 맞춘다."""

import hashlib
import json
import re
import unicodedata
from collections.abc import Iterable
from dataclasses import dataclass
from decimal import Decimal
from pathlib import Path

from seamone_research.bench_inputs import label_documents, required_items, required_text
from seamone_research.cer import count_errors, normalize

DATASET = "소음환경음성데이터"


@dataclass(frozen=True, order=True, slots=True)
class Turn:
    recording: str
    speaker: str
    start: Decimal
    end: Decimal


@dataclass(frozen=True, slots=True)
class Reference:
    device: str
    categories: tuple[str, ...]
    text: str
    chars: int


def _media(row: dict) -> tuple[str, str]:
    url = unicodedata.normalize("NFC", required_text(row, "mediaUrl"))
    match = re.fullmatch(r"(.*[^/\\])_(SD|SN)\.wav", url, flags=re.IGNORECASE | re.ASCII)
    if not match:
        raise ValueError("mediaUrl은 녹음 식별자 뒤에 _SD.wav 또는 _SN.wav가 와야 한다")
    return match[1], match[2].upper()


def _seconds(row: dict, field: str) -> Decimal:
    text = required_text(row, field)
    if not re.fullmatch(r"[0-9]+(?:\.[0-9]+)?", text):
        raise ValueError(f"{field}에 음수가 아닌 초 단위 숫자 문자열이 필요하다")
    return Decimal(text.rstrip("0").rstrip(".") if "." in text else text)


def _turn(recording: str, dialog: dict) -> Turn:
    start = _seconds(dialog, "startTime")
    end = _seconds(dialog, "endTime")
    if end <= start:
        raise ValueError("발화의 끝은 시작보다 뒤에 있어야 한다")
    return Turn(recording, required_text(dialog, "speaker"), start, end)


def _references(recording: str, row: dict) -> dict[Turn, Reference]:
    device = required_text(row, "recDevice")
    if device not in ("휴대폰", "녹음장치"):
        raise ValueError("녹음 장치 구분을 확인할 수 없다")
    categories = tuple(
        sorted({required_text(item, "category") for item in required_items(row, "typeInfo")})
    )
    speakers = {required_text(item, "speaker") for item in required_items(row, "speakers")}
    duration = row.get("recLen")
    if type(duration) not in (int, Decimal) or duration <= 0:
        raise ValueError("recLen은 양수여야 한다")
    labels = {}
    for dialog in required_items(row, "dialogs"):
        key = _turn(recording, dialog)
        text = required_text(dialog, "speakerText")
        chars = len(normalize(text))
        if key.speaker not in speakers or key.end > duration or not chars:
            raise ValueError("등록한 화자, 녹음 길이 또는 정규화한 정답이 잘못됐다")
        if key in labels:
            raise ValueError("같은 화자와 시각에 발화 정답이 중복됐다")
        labels[key] = Reference(device, categories, text, chars)
    return labels


def read_labels(path: Path) -> tuple[str, dict[Turn, Reference]]:
    """두 파일에 각각 라벨이 있으면 같은 녹음의 정답이 일치할 때만 한 번 센다."""
    recordings = {}
    seen = set()
    versions = set()
    for row in label_documents(path):
        if required_text(row, "dataSet") != DATASET:
            raise ValueError("소음 환경 음성인식 자료의 정답 파일이 필요하다")
        versions.add(required_text(row, "version"))
        recording, channel = _media(row)
        if (recording, channel) in seen:
            raise ValueError("같은 녹음과 채널의 정답 파일이 중복됐다")
        seen.add((recording, channel))
        labels = _references(recording, row)
        if recording in recordings and recordings[recording] != labels:
            raise ValueError("음성 위주 녹음과 소음 혼합 녹음의 라벨이 다르다")
        recordings[recording] = labels
    if len(versions) != 1:
        raise ValueError("정답 파일이 없거나 라벨 버전이 섞였다")
    return versions.pop(), {k: ref for labels in recordings.values() for k, ref in labels.items()}


def read_errors(rows: Iterable[dict], labels: dict[Turn, Reference]) -> dict[Turn, dict[str, int]]:
    """누락한 채널은 비워 두고 빈 전사 문자열은 전체 삭제로 계산한다."""
    errors = {}
    for index, row in enumerate(rows, 1):
        recording, channel = _media(row)
        key = _turn(recording, row)
        ref = labels.get(key)
        if ref is None or row.get("recDevice") != ref.device or row.get("speakerText") != ref.text:
            raise ValueError(f"{index}번째 행의 녹음, 장치, 발화 또는 정답이 라벨과 다르다")
        text = row.get("pred_text")
        values = errors.setdefault(key, {})
        if not isinstance(text, str) or channel in values:
            raise ValueError(f"{index}번째 행의 전사가 문자열이 아니거나 같은 채널이 중복됐다")
        values[channel] = count_errors(ref.text, text).errors
    return errors


def fingerprint(labels: dict[Turn, Reference], keys: Iterable[Turn]) -> str:
    """정답과 비교 대상을 다시 대조할 수 있도록 발화 순서와 무관한 해시를 만든다."""
    digest = hashlib.sha256()
    for key in sorted(keys):
        ref = labels[key]
        fields = (
            key.recording,
            key.speaker,
            str(key.start),
            str(key.end),
            ref.device,
            ref.categories,
            ref.text,
        )
        digest.update(json.dumps(fields, ensure_ascii=False, separators=(",", ":")).encode())
        digest.update(b"\n")
    return digest.hexdigest()
