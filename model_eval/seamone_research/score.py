"""저장된 가설 글(.tmp/research/hyp)로 CER 을 계산한다.

- 모델과 세트마다: 잰 수, CER, 대체와 삭제와 삽입의 비율, 정답보다 두 배 넘게 긴 가설의 수
- 모든 모델이 같은 앞부분(eval_ids.json 순서의 앞에서부터)을 가진 만큼의 CER 을 따로 낸다
  (큰 모델의 표본을 줄였을 때도 같은 표본으로 견줄 수 있다)
"""

import argparse
import json
from collections.abc import Mapping, Sequence
from dataclasses import dataclass

from seamone_research.cer import CerCounts, corpus_counts, corpus_standard_error, normalize
from seamone_research.data import EVAL_SETS, load_eval_ids
from seamone_research.hypotheses import read_hypotheses
from seamone_research.paths import RUN_DIR, hypothesis_path

RUNAWAY_LENGTH_RATIO = 2.0


@dataclass(frozen=True)
class SetScore:
    model: str
    set_name: str
    n: int
    counts: CerCounts
    runaway: int


def runaway_count(rows: Sequence[Mapping[str, str]]) -> int:
    """정규화한 가설이 정답보다 두 배 넘게 긴 발화의 수, 길이만 견주므로 반복 검사는 아니다."""
    return sum(
        len(normalize(row["hyp"])) > RUNAWAY_LENGTH_RATIO * len(normalize(row["ref"]))
        for row in rows
    )


def score_rows(model: str, set_name: str, rows: Sequence[Mapping[str, str]]) -> SetScore:
    counts = corpus_counts((row["ref"], row["hyp"]) for row in rows)
    return SetScore(model, set_name, len(rows), counts, runaway_count(rows))


def common_prefix_length(
    ids_by_model: Mapping[str, Sequence[str]], expected_ids: Sequence[str]
) -> int:
    """모든 모델이 eval_ids.json 순서의 앞에서부터 가진 발화 수의 최솟값."""
    lengths = []
    for model, ids in ids_by_model.items():
        if list(ids) != list(expected_ids[: len(ids)]):
            message = f"{model} 의 가설 id 가 eval_ids.json 의 앞부분과 다르다"
            raise ValueError(message)
        lengths.append(len(ids))
    return min(lengths, default=0)


def _checked_ids(model: str, rows: Sequence[dict]) -> list[str]:
    for index, row in enumerate(rows, start=1):
        if (
            not isinstance(row, dict)
            or not all(isinstance(row.get(k), str) for k in ("id", "ref", "hyp"))
            or type(row.get("seconds")) not in (int, float)
            or not 0 < row["seconds"] < float("inf")
        ):
            raise ValueError(f"{model}의 {index}번째 전사 행 형식이나 음성 길이가 잘못됐다")
    return [row["id"] for row in rows]


def checked_common_prefix_length(
    rows_by_model: Mapping[str, Sequence[dict]], expected_ids: Sequence[str]
) -> int:
    """공통 발화의 순서와 정규화 전 정답, 녹음 길이가 같은지 채점 전에 대조한다."""
    ids = {model: _checked_ids(model, rows) for model, rows in rows_by_model.items()}
    common = common_prefix_length(ids, expected_ids)
    for index in range(common):
        references = {
            (rows[index]["ref"], rows[index]["seconds"]) for rows in rows_by_model.values()
        }
        if len(references) != 1:
            message = f"{expected_ids[index]}의 정답 또는 음성 길이가 모델마다 다르다"
            raise ValueError(message)
    return common


def format_score(score: SetScore) -> str:
    counts = score.counts
    total = counts.reference_chars
    return (
        f"{score.model} {score.set_name}: n={score.n} CER {counts.cer:.2%} "
        f"(대체 {counts.substitutions / total:.2%}, 삭제 {counts.deletions / total:.2%}, "
        f"삽입 {counts.insertions / total:.2%}) 정답 글자 {total}, "
        f"두 배 넘게 긴 가설 {score.runaway}"
    )


def collect(models: Sequence[str], set_names: Sequence[str]) -> list[dict]:
    expected = load_eval_ids()["sets"]
    summary = []
    for set_name in set_names:
        rows_by_model = {
            model: read_hypotheses(hypothesis_path(model, set_name)) for model in models
        }
        measured = {model: rows for model, rows in rows_by_model.items() if rows}
        if not measured:
            continue
        common = checked_common_prefix_length(measured, expected[set_name]["ids"])
        for model, rows in measured.items():
            full = score_rows(model, set_name, rows)
            shared = score_rows(model, set_name, rows[:common])
            summary.append(
                {
                    "model": model,
                    "set": set_name,
                    "n": full.n,
                    "cer": full.counts.cer,
                    "substitutions": full.counts.substitutions,
                    "deletions": full.counts.deletions,
                    "insertions": full.counts.insertions,
                    "reference_chars": full.counts.reference_chars,
                    "runaway": full.runaway,
                    "cer_stderr": corpus_standard_error((r["ref"], r["hyp"]) for r in rows),
                    "common_n": common,
                    "common_cer": shared.counts.cer,
                    "common_cer_stderr": corpus_standard_error(
                        (r["ref"], r["hyp"]) for r in rows[:common]
                    ),
                }
            )
    return summary


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--models", required=True)
    parser.add_argument("--sets", default=" ".join(EVAL_SETS))
    args = parser.parse_args()
    summary = collect(args.models.split(), args.sets.split())
    for item in summary:
        print(
            f"{item['model']} {item['set']}: n={item['n']} CER {item['cer']:.2%} "
            f"(대체 {item['substitutions'] / item['reference_chars']:.2%}, "
            f"삭제 {item['deletions'] / item['reference_chars']:.2%}, "
            f"삽입 {item['insertions'] / item['reference_chars']:.2%}), "
            f"두 배 넘게 긴 가설 {item['runaway']}, 표준오차 ±{item['cer_stderr']:.2%}p, "
            f"공통 앞부분 {item['common_n']}개의 CER {item['common_cer']:.2%} "
            f"(±{item['common_cer_stderr']:.2%}p)"
        )
    RUN_DIR.mkdir(parents=True, exist_ok=True)
    (RUN_DIR / "cer_summary.json").write_text(
        json.dumps(summary, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )


if __name__ == "__main__":
    main()
