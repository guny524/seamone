"""지역과 녹음 장치별로 방언 어절을 포함한 발화와 표준어 발화의 오류율을 나눈다."""

import argparse
import json
from collections import Counter, defaultdict
from collections.abc import Iterable

from seamone_research.bench_inputs import read_predictions
from seamone_research.cer import NORMALIZATION_VERSION, count_errors, normalize
from seamone_research.dialect_labels import (
    REGIONS,
    Key,
    Reference,
    fingerprint,
    match_prediction,
    read_labels,
)
from seamone_research.dialect_words import tally

Labels = dict[Key, Reference]
Predictions = dict[Key, str]


def _predictions(rows: Iterable[dict], labels: Labels) -> Predictions:
    results = {}
    for row in rows:
        key = match_prediction(row, labels)
        if key in results or not isinstance(row.get("pred_text"), str):
            raise ValueError("발화마다 전사 문자열을 하나만 지정해야 한다")
        results[key] = row["pred_text"]
    return results


def _speakers(labels: Labels, keys: Iterable[Key]) -> set[tuple[str, str]]:
    return {(key[0], labels[key].speaker) for key in keys}


def _distinct(ref: Reference) -> bool:
    return ref.standard is not None and normalize(ref.standard) != normalize(ref.spoken)


def _score(labels: Labels, keys: list[Key], predictions: Predictions, chars: int) -> dict:
    errors = matches = 0
    counts = Counter(spoken=0, standard=0, other=0, deleted=0, ambiguous=0, unavailable=0)
    for key in keys:
        ref = labels[key]
        pred = predictions[key]
        errors += count_errors(ref.spoken, pred).errors
        if ref.pairs is not None:
            counts.update(tally(ref.pairs, pred))
        if (
            ref.standard is not None
            and _distinct(ref)
            and normalize(pred) == normalize(ref.standard)
        ):
            matches += 1
    return {
        "errors": errors,
        "cer_percent": 100 * errors / chars,
        "matches_standard_form": matches,
        "dialect_words": dict(counts),
    }


def _summary(
    labels: Labels, keys: list[Key], common: set[Key], models: dict[str, Predictions]
) -> dict:
    selected = [key for key in keys if key in common]
    chars = sum(len(normalize(labels[key].spoken)) for key in selected)
    return {
        "compared": len(selected),
        "excluded": len(keys) - len(selected),
        "recordings": len({key[0] for key in selected}),
        "recording_speakers": len(_speakers(labels, selected)),
        "reference_chars": chars,
        "distinct_standard_forms": sum(_distinct(labels[key]) for key in selected),
        "missing": {name: sum(key not in rows for key in keys) for name, rows in models.items()},
        "scores": {name: _score(labels, selected, rows, chars) for name, rows in models.items()}
        if selected
        else None,
    }


def _group(
    labels: Labels, keys: list[Key], common: set[Key], models: dict[str, Predictions]
) -> dict:
    standard = [k for k in keys if labels[k].group == "standard"]
    dialectal = [k for k in keys if labels[k].group == "dialectal"]
    shared = _speakers(labels, common.intersection(standard)) & _speakers(
        labels, common.intersection(dialectal)
    )
    return {
        "utterances": len(keys),
        "unclassified": len(keys) - len(standard) - len(dialectal),
        "shared_recording_speakers": len(shared),
        "standard": _summary(labels, standard, common, models),
        "dialectal": _summary(labels, dialectal, common, models),
    }


def evaluate(inputs: list[list[str]], files: list[list[str]]) -> dict:
    labels = read_labels(inputs)
    models = read_predictions(files, lambda rows: _predictions(rows, labels))
    common = {k for k, ref in labels.items() if ref.group is not None}
    groups = defaultdict(list)
    for rows in models.values():
        common.intersection_update(rows)
    for key, ref in labels.items():
        groups[ref.source, ref.device].append(key)
    return {
        "normalization": NORMALIZATION_VERSION,
        "reference_sha256": fingerprint(labels, labels),
        "compared_sha256": fingerprint(labels, common),
        "groups": [
            {
                "dataset_sn": source,
                "region": REGIONS[source],
                "device": device,
                **_group(labels, keys, common, models),
            }
            for (source, device), keys in sorted(groups.items())
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--labels",
        action="append",
        required=True,
        nargs=3,
        metavar=("DATASET_SN", "DEVICE", "PATH"),
        help="AI Hub 자료 번호, 녹음 장치 또는 미상, 시험 라벨 JSON 또는 폴더",
    )
    parser.add_argument(
        "--prediction", required=True, action="append", nargs=2, metavar=("MODEL", "JSONL")
    )
    args = parser.parse_args()
    try:
        result = evaluate(args.labels, args.prediction)
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
