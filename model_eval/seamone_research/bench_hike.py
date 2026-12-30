"""HiKE의 한영 혼용 발화에서 전체 오류율과 언어 전환 위치의 오류율을 비교한다."""

import argparse
import hashlib
import json
import re
from dataclasses import dataclass
from importlib.metadata import version
from pathlib import Path
from statistics import mean

import pyarrow.parquet as pq
import regex
from jiwer import transforms, wer_default
from rapidfuzz.distance import Levenshtein

from seamone_research.bench_inputs import read_predictions

DATA_REVISION = "255609b24005e1fcce3f8b3a452260aaf2872cc9"
HIKE_REVISION = "436f6aaa7390ab94c78a928baba47ec668a5621c"
PIER_REVISION = "e3436cd269a6c3e89495d16f0376877c936ebd1e"
REFERENCE_SHA256 = "0afcd3f85f7c3ea6b83137c6e6dbb2f3faf7c23b4d4e2b2679556db4aec4245b"
LABELS = ("sample_id", "cs_level", "text_normalized", "text_pier_labeled", "loanwords")
LEVELS = ("word", "phrase", "sentence")
NORMALIZE = transforms.Compose(
    [
        transforms.ToLowerCase(),
        transforms.ExpandCommonEnglishContractions(),
        transforms.RemoveKaldiNonWords(),
        transforms.SubstituteWords({"—": " "}),
        transforms.RemovePunctuation(),
        transforms.RemoveWhiteSpace(replace_by_space=True),
        transforms.RemoveMultipleSpaces(),
        transforms.Strip(),
    ]
)


@dataclass(frozen=True)
class Errors:
    mixed_edits: int
    mixed_units: int
    tagged_edits: int
    tagged_units: int


def _mixed_units(text: str) -> list[str]:
    return re.findall(r"[가-힣]|[^\s가-힣]+", text)


def _tagged_errors(label: str, prediction: str) -> tuple[int, int]:
    """전체 어절을 정렬한 뒤 정답의 태그 위치에 해당하는 편집만 센다."""
    reference = []
    tagged = set()
    for item in regex.finditer(r"<tag ([^>]+)>|\S+", label):
        if group := item.group(1):
            words = group.split()
            tagged.update(range(len(reference), len(reference) + len(words)))
            reference.extend(words)
        else:
            reference.append(item.group())
    if not tagged:
        raise ValueError("언어 전환 위치가 표시되지 않았다")
    spaced = regex.sub(r"(?<=[A-Za-z0-9])(?=\p{Script=Hangul})", " ", prediction)
    edits = Levenshtein.editops([*reference, "뷁"], wer_default(f"{spaced} 뷁")[0])
    return sum(edit.src_pos in tagged for edit in edits), len(tagged)


def score_utterance(row: dict, *, replace_loanwords: bool) -> Errors:
    """HiKE의 외래어 치환 순서와 전사에만 적용하는 정규화를 유지한다."""
    reference, tags, prediction = row["text_normalized"], row["text_pier_labeled"], row["pred_text"]
    if replace_loanwords:
        for pair in json.loads(row["loanwords"]):
            korean, english = pair["Korean"], pair["English"]
            reference = reference.replace(korean, english)
            tags = tags.replace(korean, english)
            prediction = prediction.replace(korean, english)
    prediction = NORMALIZE(prediction)
    units = _mixed_units(reference)
    tagged_edits, tagged_units = _tagged_errors(tags, prediction)
    return Errors(
        Levenshtein.distance(units, _mixed_units(prediction)),
        len(units),
        tagged_edits,
        tagged_units,
    )


def _summarize(scores: list[Errors]) -> dict:
    return {
        "clips": len(scores),
        "mixed_units": sum(s.mixed_units for s in scores),
        "tagged_units": sum(s.tagged_units for s in scores),
        "mer_nonzero_clips": sum(s.mixed_edits > 0 for s in scores),
        "pier_nonzero_clips": sum(s.tagged_edits > 0 for s in scores),
        "mer_percent": mean(s.mixed_edits / s.mixed_units * 100 for s in scores),
        "pier_percent": mean(s.tagged_edits / s.tagged_units * 100 for s in scores),
    }


def _by_level(rows: list[dict], *, replace_loanwords: bool) -> dict:
    groups = {level: [] for level in (*LEVELS, "all")}
    for row in rows:
        score = score_utterance(row, replace_loanwords=replace_loanwords)
        groups[row["cs_level"]].append(score)
        groups["all"].append(score)
    return {level: _summarize(values) for level, values in groups.items()}


def _score(rows: list[dict]) -> dict:
    """발화 순서에 관계없이 모든 정답과 치환표를 공개 자료의 고정 버전과 대조한다."""
    for index, row in enumerate(rows, 1):
        if not isinstance(row, dict) or not all(
            isinstance(row.get(key), str) for key in (*LABELS, "pred_text")
        ):
            raise ValueError(f"{index}번째 발화의 정답 또는 전사 필드가 없거나 문자열이 아니다")
    labels = sorted([row[key] for key in LABELS] for row in rows)
    payload = json.dumps(labels, ensure_ascii=False, separators=(",", ":")).encode()
    if hashlib.sha256(payload).hexdigest() != REFERENCE_SHA256:
        raise ValueError("발화 목록 또는 정답이 공개 HiKE 시험 자료와 다르다")
    return {
        "default": _by_level(rows, replace_loanwords=True),
        "without_replacement": _by_level(rows, replace_loanwords=False),
    }


def _label_control(path: Path) -> dict:
    """음성 열을 읽지 않고 정답을 전사로도 넣어 채점 과정 자체에서 생기는 오류를 잰다."""
    with path.open("rb") as source:
        rows = pq.ParquetFile(source).read(columns=list(LABELS)).to_pylist()
    for row in rows:
        row["pred_text"] = row.get("text_normalized")
    return _score(rows)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    inputs = parser.add_mutually_exclusive_group(required=True)
    inputs.add_argument("--prediction", action="append", nargs=2, metavar=("MODEL", "JSONL"))
    inputs.add_argument("--check-labels", type=Path, metavar="PARQUET")
    args = parser.parse_args()
    result = {
        "set": "thetaone-ai/HiKE",
        "split": "test",
        "data_revision": DATA_REVISION,
        "reference_sha256": REFERENCE_SHA256,
        "hike_revision": HIKE_REVISION,
        "pier_revision": PIER_REVISION,
        "versions": {package: version(package) for package in ("jiwer", "rapidfuzz", "regex")},
    }
    try:
        if args.check_labels:
            result["label_control"] = _label_control(args.check_labels)
        else:
            result["models"] = read_predictions(args.prediction, lambda rows: _score(list(rows)))
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
