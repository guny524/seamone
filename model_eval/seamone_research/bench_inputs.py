"""저장 전사와 원본 시험 라벨을 읽고 중복된 필드와 모델 이름을 거절한다."""

import argparse
import hashlib
import json
import re
import sys
from bisect import bisect_left
from collections.abc import Callable, Iterator
from decimal import Decimal
from itertools import accumulate
from pathlib import Path

SAMPLE_RATE = 16_000
MAX_THREADS = 255
SPEECH = ("speech", "short_speech")
NON_SPEECH = ("silence", "noise", "music")


def unique_fields(pairs: list[tuple[str, object]]) -> dict:
    fields = dict(pairs)
    if len(fields) != len(pairs):
        raise ValueError("JSON에 중복된 필드가 있다")
    return fields


def required_text(row: dict, field: str) -> str:
    value = row.get(field) if isinstance(row, dict) else None
    if not isinstance(value, str) or not value.strip():
        raise ValueError(f"{field}에 비어 있지 않은 문자열이 필요하다")
    return value


def required_items(row: dict, field: str) -> list:
    values = row.get(field) if isinstance(row, dict) else None
    if not isinstance(values, list) or not values:
        raise ValueError(f"{field}에 항목이 하나 이상 필요하다")
    return values


def label_documents(path: Path) -> Iterator[dict]:
    paths = (
        [path]
        if path.is_file()
        else sorted(f for f in path.rglob("*") if f.is_file() and f.suffix.lower() == ".json")
    )
    if not paths:
        raise ValueError("시험 라벨 JSON 파일이 없다")
    for file in paths:
        with file.open(encoding="utf-8-sig") as source:
            row = json.load(source, object_pairs_hook=unique_fields, parse_float=Decimal)
        if not isinstance(row, dict):
            raise ValueError("시험 라벨 파일에 녹음 객체 하나가 필요하다")
        yield row


def read_predictions(files: list[list[str]], read: Callable[[Iterator[dict]], dict]) -> dict:
    if not files:
        raise ValueError("전사 파일을 하나 이상 지정해야 한다")
    results = {}
    for name, path in files:
        if not name.strip() or name in results:
            raise ValueError("비교할 모델 이름을 중복 없이 지정해야 한다")
        with Path(path).open(encoding="utf-8") as source:
            rows = (
                json.loads(line, object_pairs_hook=unique_fields, parse_float=Decimal)
                for line in source
            )
            results[name] = read(rows)
    return results


def required_integer(row: dict, key: str) -> int:
    value = row.get(key) if isinstance(row, dict) else None
    if type(value) is not int:
        raise ValueError(f"{key}에 정수 표본 위치 또는 개수가 필요하다")
    return value


def engine_metadata(run: dict) -> dict:
    engine = required_text(run, "engine")
    mock = engine == "fake"
    if engine not in ("fake", "whisper-small") or run.get("is_mock") is not mock:
        raise ValueError("전사기와 모의 실행 표시가 다르다")
    threads = required_integer(run, "threads")
    if run.get("device") != "cpu" or not 1 <= threads <= MAX_THREADS:
        raise ValueError("CPU의 실행 설정이 올바르지 않다")
    if required_integer(run, "sample_rate_hz") != SAMPLE_RATE:
        raise ValueError("16 kHz 음성만 비교한다")
    if mock:
        if threads != 1 or any(
            run.get(k) is not None for k in ("model", "backend", "model_sha256")
        ):
            raise ValueError("모의 전사기에 실제 모델 설정을 쓸 수 없다")
    else:
        required_text(run, "model")
        required_text(run, "backend")
        if not re.fullmatch("[0-9a-f]{64}", required_text(run, "model_sha256")):
            raise ValueError("모델 해시 형식이 다르다")
    return {
        "engine": engine,
        "is_mock": mock,
        "threads": threads,
        "model": run.get("model"),
        "backend": run.get("backend"),
        "model_sha256": run.get("model_sha256"),
        "sample_rate_hz": SAMPLE_RATE,
        **{k: required_text(run, k) for k in ("device", "os", "arch")},
    }


def _recording(row: dict) -> tuple[str, int]:
    if not isinstance(row, dict):
        raise ValueError("녹음 한 건의 JSON 객체가 필요하다")
    digest = row.get("wav_sha256")
    if not isinstance(digest, str) or not re.fullmatch("[0-9a-f]{64}", digest):
        raise ValueError("녹음의 SHA-256 값이 필요하다")
    rate, samples = row.get("sample_rate_hz"), row.get("input_samples")
    if type(rate) is not int or rate != SAMPLE_RATE or type(samples) is not int or samples <= 0:
        raise ValueError("16 kHz 원본 녹음의 전체 샘플 수를 확인할 수 없다")
    return digest, samples


def recording_pair(labels: dict, predictions: dict) -> dict:
    digest, samples = _recording(labels)
    if _recording(predictions) != (digest, samples):
        raise ValueError("정답과 전사의 녹음 또는 전체 샘플 수가 다르다")
    if not isinstance(predictions.get("is_mock"), bool):
        raise ValueError("실제 전사와 모의 전사를 구별하는 is_mock 값이 필요하다")
    return {
        "wav_sha256": digest,
        "is_mock": predictions["is_mock"],
        "sample_rate_hz": SAMPLE_RATE,
        "input_samples": samples,
    }


def sample_range(item: dict, samples: int) -> tuple[int, int]:
    if not isinstance(item, dict):
        raise ValueError("시작과 끝이 있는 구간이 필요하다")
    start, end = item.get("start"), item.get("end")
    if type(start) is not int or type(end) is not int or not 0 <= start < end <= samples:
        raise ValueError("발화 시각은 원본 녹음 안의 정수 샘플 위치여야 한다")
    return start, end


def sample_counter(ranges: list[tuple[int, int]]) -> Callable[[int, int], int]:
    """시간순으로 겹치지 않는 입력에서 주어진 구간에 포함된 샘플 수를 센다."""
    starts = [start for start, _ in ranges]
    lengths = list(accumulate((end - start for start, end in ranges), initial=0))

    def selected_before(position: int) -> int:
        """겹치지 않는 입력 구간의 누계에서 마지막 구간의 남은 부분만 뺀다."""
        i = bisect_left(starts, position)
        return lengths[i] - max(0, ranges[i - 1][1] - position) if i else 0

    def selected(start: int, end: int) -> int:
        return selected_before(end) - selected_before(start)

    return selected


def score_recording(description: str | None, evaluate: Callable[[dict, dict], dict]) -> None:
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--labels", required=True, type=Path)
    args = parser.parse_args()
    try:
        data = args.labels.read_bytes()
        raw = sys.stdin.buffer.read()
        labels = json.loads(data.decode("utf-8-sig"), object_pairs_hook=unique_fields)
        predictions = json.loads(raw.decode("utf-8-sig"), object_pairs_hook=unique_fields)
        result = evaluate(labels, predictions)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    result["labels_sha256"] = hashlib.sha256(data).hexdigest()
    result["predictions_sha256"] = hashlib.sha256(raw).hexdigest()
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))
