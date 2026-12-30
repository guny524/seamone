"""한국어 소음 환경 자료에서 모든 모델에 공통인 녹음 쌍의 글자 오류율을 비교한다."""

import argparse
import json
import math
from collections import Counter, defaultdict
from pathlib import Path

from seamone_research.bench_inputs import read_predictions
from seamone_research.cer import NORMALIZATION_VERSION, ratio_estimate
from seamone_research.noise_pairs import (
    DATASET,
    Reference,
    Turn,
    fingerprint,
    read_errors,
    read_labels,
)

Errors = dict[Turn, dict[str, int]]


def _complete(channels: dict[str, int]) -> bool:
    return "SD" in channels and "SN" in channels


def _coverage(keys: list[Turn], errors: Errors) -> dict[str, int]:
    counts = {"both": 0, "sd_only": 0, "sn_only": 0, "neither": 0}
    for key in keys:
        channels = errors.get(key, {})
        if _complete(channels):
            counts["both"] += 1
        elif "SD" in channels:
            counts["sd_only"] += 1
        elif "SN" in channels:
            counts["sn_only"] += 1
        else:
            counts["neither"] += 1
    return counts


def _score(keys: list[Turn], labels: dict[Turn, Reference], errors: Errors) -> dict:
    """같은 녹음 안의 발화를 묶어 소음에 따른 오류율 차이의 표준오차를 구한다."""
    chars = Counter()
    changes = Counter()
    sd_errors = sn_errors = 0
    for key in keys:
        sd, sn = errors[key]["SD"], errors[key]["SN"]
        sd_errors += sd
        sn_errors += sn
        chars[key.recording] += labels[key].chars
        changes[key.recording] += sn - sd
    total = chars.total()
    delta, se = ratio_estimate([changes[r] for r in chars], list(chars.values()))
    return {
        "reference_chars": total,
        "sd_errors": sd_errors,
        "sn_errors": sn_errors,
        "sd_cer_percent": 100 * sd_errors / total,
        "sn_cer_percent": 100 * sn_errors / total,
        "delta_pp": 100 * delta,
        "delta_se_pp": None if math.isnan(se) else 100 * se,
    }


def _group(
    keys: list[Turn], labels: dict[Turn, Reference], paired: set[Turn], models: dict[str, Errors]
) -> dict:
    common = [key for key in keys if key in paired]
    return {
        "compared": len(common),
        "excluded": len(keys) - len(common),
        "recordings": len({key.recording for key in common}),
        "recording_speakers": len({(key.recording, key.speaker) for key in common}),
        "coverage": {name: _coverage(keys, errors) for name, errors in models.items()},
        "scores": {name: _score(common, labels, errors) for name, errors in models.items()}
        if common
        else None,
    }


def evaluate(label_path: Path, files: list[list[str]]) -> dict:
    version, labels = read_labels(label_path)
    models = read_predictions(files, lambda rows: read_errors(rows, labels))
    paired = {
        key for key in labels if all(_complete(errors.get(key, {})) for errors in models.values())
    }
    devices = defaultdict(list)
    environments = defaultdict(list)
    for key, ref in labels.items():
        devices[ref.device].append(key)
        environments[ref.device, ref.categories].append(key)
    return {
        "set": DATASET,
        "label_version": version,
        "normalization": NORMALIZATION_VERSION,
        "reference_sha256": fingerprint(labels, labels),
        "paired_sha256": fingerprint(labels, paired),
        "by_device": {
            device: _group(keys, labels, paired, models) for device, keys in sorted(devices.items())
        },
        "by_device_and_noise": [
            {"device": device, "categories": categories, **_group(keys, labels, paired, models)}
            for (device, categories), keys in sorted(environments.items())
        ],
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--labels", required=True, type=Path, help="시험용 라벨 JSON 파일 또는 폴더"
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
