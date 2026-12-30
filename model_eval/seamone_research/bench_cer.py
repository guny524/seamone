"""bench-asr의 한국어 낭독 표본과 같은 순서로 저장 전사의 내용과 표기를 채점한다."""

import argparse
import hashlib
import json
from collections.abc import Callable, Collection, Sequence
from dataclasses import asdict
from pathlib import Path

from seamone_research.cer import CerCounts, corpus_counts
from seamone_research.data import EVAL_SETS, MAX_SECONDS, SAMPLE_RATE, load_eval_ids
from seamone_research.hypotheses import measurement_config, read_config, read_hypotheses
from seamone_research.models import MODEL_SPECS
from seamone_research.paths import RUN_DIR
from seamone_research.score import checked_common_prefix_length

SET_NAME = "fleurs_ko"
REFERENCE_SHA256 = {
    5: "1fdf46bad459d17380a22d822e75570952f7a40545c25ec821a7d139f75a9e7b",
    10: "460858953375645431f308cfe449a3e9f001a47c3f06012f8b6b327d780ef862",
}


def _sample_ids() -> list[str]:
    manifest = load_eval_ids()["sets"][SET_NAME]
    spec = EVAL_SETS[SET_NAME]
    if (
        manifest["source"] != spec.repo_id
        or manifest["language"] != spec.language
        or manifest["split"] != "test"
        or manifest["revision"] != spec.revision
        or len(manifest["ids"]) != spec.count
    ):
        raise ValueError("한국어 FLEURS 평가 목록의 출처, 언어, 판 또는 표본 수가 다르다")
    return manifest["ids"]


def _saved_config(path: Path, model: str, ids: Sequence[str]) -> dict:
    saved = read_config(path)
    if saved is None:
        raise ValueError(f"{model}의 측정 설정 파일이 없다")
    device, dtype = saved.get("device"), saved.get("dtype")
    if not all(isinstance(label, str) and label.strip() for label in (device, dtype)):
        raise ValueError(f"{model}의 장치 또는 자료형을 확인할 수 없다")
    expected = measurement_config(model, MODEL_SPECS[model], SET_NAME, device, dtype, ids)
    if saved != expected:
        raise ValueError(f"{model}의 측정 설정이 현재 모델 또는 평가 목록과 다르다")
    return saved


def _sample_count(seconds: float) -> int:
    if seconds > MAX_SECONDS:
        raise ValueError("녹음 길이가 유효하지 않다")
    samples = round(seconds * SAMPLE_RATE)
    if samples / SAMPLE_RATE != seconds:
        raise ValueError("녹음 길이가 16 kHz 표본 수와 맞지 않는다")
    return samples


def _reference_sample(rows: Sequence[dict]) -> tuple[str, int]:
    """공개 test.tsv의 file_name, raw_transcription, num_samples를 표본 순서대로 대조한다."""
    records = [[row["id"], row["ref"], _sample_count(row["seconds"])] for row in rows]
    encoded = json.dumps(records, ensure_ascii=False, separators=(",", ":"))
    return hashlib.sha256(encoded.encode("utf-8")).hexdigest(), sum(n for _, _, n in records)


def _metrics(counts: CerCounts) -> dict:
    return {**asdict(counts), "errors": counts.errors, "cer": counts.cer}


def score_sample(
    hyp_dir: Path,
    models: Sequence[str],
    clips: int,
    expected_sha256: str,
    score: Callable[[list[tuple[str, str]]], dict],
) -> dict:
    """모든 모델의 설정, 발화 순서, 원문과 길이를 대조한 뒤에만 채점한다."""
    if not models or len(models) != len(set(models)) or not set(models) <= MODEL_SPECS.keys():
        raise ValueError("등록한 모델을 중복 없이 지정해야 한다")
    ids = _sample_ids()
    configs = {}
    rows_by_model = {}
    for model in models:
        path = hyp_dir / model / f"{SET_NAME}.jsonl"
        configs[model] = _saved_config(path.with_suffix(".config.json"), model, ids)
        rows = read_hypotheses(path)[:clips]
        if len(rows) != clips:
            raise ValueError(f"{model}에 필요한 {clips}개 중 {len(rows)}개만 있다")
        rows_by_model[model] = rows
    checked_common_prefix_length(rows_by_model, ids)
    digest, input_samples = _reference_sample(rows_by_model[models[0]])
    if digest != expected_sha256:
        raise ValueError("공개 한국어 FLEURS의 정답 또는 녹음 길이와 다르다")
    results = {}
    for model, rows in rows_by_model.items():
        pairs = [(row["ref"], row["hyp"]) for row in rows]
        config = configs[model]
        results[model] = {
            "revision": config["revision"],
            "device": config["device"],
            "dtype": config["dtype"],
            **score(pairs),
        }
    return {
        "set": SET_NAME,
        "data_revision": EVAL_SETS[SET_NAME].revision,
        "clips": clips,
        "input_samples": input_samples,
        "reference_sha256": digest,
        "models": results,
    }


def _score_cer(pairs: list[tuple[str, str]]) -> dict:
    return {
        "content": _metrics(corpus_counts(pairs)),
        "display": _metrics(corpus_counts(pairs, keep_formatting=True)),
    }


def evaluate(hyp_dir: Path, models: Sequence[str], clips: int) -> dict:
    """선택한 표본을 전부 확인한 뒤 원문과 전사를 제외한 집계만 반환한다."""
    if clips not in REFERENCE_SHA256:
        raise ValueError("bench-asr의 발화 수는 5 또는 10이다")
    return score_sample(hyp_dir, models, clips, REFERENCE_SHA256[clips], _score_cer)


def run_benchmark(
    description: str | None,
    sizes: Collection[int],
    evaluator: Callable[[Path, Sequence[str], int], dict],
) -> None:
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("--models", required=True, nargs="+", choices=MODEL_SPECS)
    parser.add_argument("--clips", required=True, type=int, choices=sizes)
    parser.add_argument("--hyp-dir", type=Path, default=RUN_DIR / "hyp")
    args = parser.parse_args()
    try:
        result = evaluator(args.hyp_dir, args.models, args.clips)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


def main() -> None:
    run_benchmark(__doc__, REFERENCE_SHA256.keys(), evaluate)


if __name__ == "__main__":
    main()
