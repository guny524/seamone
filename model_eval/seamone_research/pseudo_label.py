"""기기 발화에 다는 정답: A2 는 큰 모델이 한 번 달고, A3 는 학생이 달고 믿을 만한 것만 쓴다.

- A2: 큰 모델(기본 whisper-large-v3-turbo)이 모든 기기 발화에 달고 내린다
  결과는 .tmp/research/pseudo/a2-<모델>.json 이고 이어서 쓴다
  옆의 a2-<모델>.config.json 이 모델과 데이터의 revision 을 기록하고, 다르면 쓰지 않는다
- A3: 학생이 단 정답의 평균 토큰 확률이 문턱(기본 0.9) 이상인 것만 학습에 쓴다(select_reliable)
"""

import argparse
import json
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

from seamone_research.bench_inputs import unique_fields
from seamone_research.cer import corpus_counts, normalize
from seamone_research.data import Utterance, _write_json_atomically, read_audio
from seamone_research.fl_data import DEVICES, SOURCE, TRAIN_FILE, UTTS_PER_DEVICE, load_clients
from seamone_research.measure import ensure_same_config
from seamone_research.models import MODEL_SPECS
from seamone_research.paths import teacher_labels_path
from seamone_research.transcribe import build_transcriber, validated_batch_texts

RELIABLE_THRESHOLD = 0.9
TEACHER = "whisper-large-v3-turbo"


@dataclass(frozen=True)
class Labeled:
    id: str
    text: str
    confidence: float


def mean_token_probability(probabilities: Sequence[float]) -> float:
    """정답 조각의 평균 토큰 확률, 토큰이 없으면 0 이다."""
    return sum(probabilities) / len(probabilities) if probabilities else 0.0


def select_reliable(
    items: Sequence[Labeled], threshold: float = RELIABLE_THRESHOLD
) -> list[Labeled]:
    """글이 비지 않고 믿음도가 문턱 이상인 조각만 남긴다(문턱과 같으면 남긴다)."""
    return [item for item in items if normalize(item.text) and item.confidence >= threshold]


def teacher_config(model_key: str) -> dict:
    spec = MODEL_SPECS[model_key]
    return {
        "model": model_key,
        "repo": spec.repo_id,
        "revision": spec.revision,
        "device": spec.device,
        "dtype": spec.dtype,
        "data_repo": SOURCE.repo_id,
        "data_revision": SOURCE.revision,
        "train_file": TRAIN_FILE,
        "decoding": "greedy, 언어 지정, 글 맥락 없음",
    }


def ensure_same_teacher(model_key: str, has_labels: bool) -> None:
    config_path = teacher_labels_path(model_key).with_suffix(".config.json")
    ensure_same_config(config_path, teacher_config(model_key), has_labels)


def saved_teacher_labels(model_key: str) -> dict[str, str]:
    """저장된 정답, 없으면 빈 dict 이고 다른 revision 이 단 정답이면 ValueError 다."""
    path = teacher_labels_path(model_key)
    if not path.exists():
        return {}
    ensure_same_teacher(model_key, has_labels=True)
    try:
        labels = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
    except ValueError as error:
        message = f"{path}: invalid teacher label JSON"
        raise ValueError(message) from error
    return _checked_labels(labels, path)


def _checked_labels(labels: object, path: Path) -> dict[str, str]:
    if not isinstance(labels, dict) or any(
        not isinstance(id_, str) or not id_.strip() or not isinstance(text, str)
        for id_, text in labels.items()
    ):
        message = f"{path}: teacher labels must map non-blank utterance IDs to strings"
        raise ValueError(message)
    return labels


def load_teacher_labels(model_key: str, utterances: Sequence[Utterance]) -> dict[str, str]:
    """A2 학습에 쓸 정답, 기기 발화 가운데 정답이 없는 것이 하나라도 있으면 ValueError 다."""
    labels = saved_teacher_labels(model_key)
    missing = [u.id for u in utterances if u.id not in labels]
    if missing:
        message = (
            f"{model_key} 가 정답을 달지 않은 기기 발화가 {len(missing)}개다(첫 id {missing[0]}), "
            f"make -C model_eval fl-label FL_TEACHER={model_key} 로 먼저 단다"
        )
        raise ValueError(message)
    return {u.id: labels[u.id] for u in utterances}


def label_with_teacher(model_key: str, utterances: Sequence[Utterance]) -> dict[str, str]:
    spec = MODEL_SPECS[model_key]
    labels = saved_teacher_labels(model_key)
    todo = [u for u in utterances if u.id not in labels]
    if todo:
        ensure_same_teacher(model_key, bool(labels))
        transcriber = build_transcriber(spec, spec.device, spec.dtype)
        try:
            for start in range(0, len(todo), spec.batch_size):
                batch = todo[start : start + spec.batch_size]
                texts = transcriber.transcribe([read_audio(u) for u in batch], "ko")
                labels.update(
                    zip(
                        (u.id for u in batch), validated_batch_texts(texts, len(batch)), strict=True
                    )
                )
                path = teacher_labels_path(model_key)
                _write_json_atomically(path, _checked_labels(labels, path))
                print(f"  정답 달기 {start + len(batch)}/{len(todo)}", flush=True)
        finally:
            transcriber.close()
    return {u.id: labels[u.id] for u in utterances}


def label_quality(references: dict[str, str], labels: dict[str, str]) -> float:
    """기기 발화의 진짜 정답 대비 단 정답의 CER."""
    return corpus_counts((references[i], text) for i, text in labels.items()).cer


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--model", default=TEACHER, choices=sorted(MODEL_SPECS))
    parser.add_argument("--devices", type=int, default=DEVICES)
    parser.add_argument("--utts", type=int, default=UTTS_PER_DEVICE)
    args = parser.parse_args()
    utterances = [u for c in load_clients(args.devices, args.utts) for u in c.utterances]
    labels = label_with_teacher(args.model, utterances)
    cer = label_quality({u.id: u.reference for u in utterances}, labels)
    print(f"{args.model} 가 단 정답 {len(labels)}개, 진짜 정답 대비 CER {cer:.2%}")


if __name__ == "__main__":
    main()
