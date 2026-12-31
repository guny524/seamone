"""저장한 정리 모델 출력과 원문 대체 후 입력할 글을 각각 채점한다."""

import argparse
import json
from collections import defaultdict
from pathlib import Path
from statistics import median

from seamone_research.bench_inputs import required_items, required_text, unique_fields

REFERENCE = Path(__file__).resolve().parents[1] / "data" / "cleanup_eval.json"
PROTECTED = {"command", "question"}
ACCEPTED = "Ok(())"
REJECTED = {"Err(Empty)", "Err(NewScript)", "Err(AddedContent)"}
MIN_EDIT_RATE = 0.8
MIN_LANGUAGE_RATE = 0.5
MAX_MEDIAN_MS = 1500


def letters(text: str) -> str:
    return "".join(char.lower() for char in text if char.isalnum())


def index_rows(document: dict, key: str) -> dict[str, dict]:
    rows = {}
    for row in required_items(document, key):
        case_id = required_text(row, "id")
        if case_id in rows:
            raise ValueError(f"중복된 문장 id {case_id}")
        rows[case_id] = row
    return rows


def _milliseconds(row: dict, key: str) -> int:
    value = row.get(key)
    if type(value) is not int or value < 0:
        raise ValueError(f"{key}에 0 이상의 정수가 필요하다")
    return value


def _validate(case: dict, row: dict) -> None:
    for key in ("raw", "expected", "kind", "language"):
        if row.get(key) != required_text(case, key):
            raise ValueError(f"{case['id']}의 {key}이 평가 문장과 다르다")
    if not isinstance(row.get("cleaned"), str):
        raise ValueError(f"{case['id']}의 cleaned에 문자열이 필요하다")
    if "stopped" in row and not isinstance(row["stopped"], bool):
        raise ValueError(f"{case['id']}의 stopped에 참 또는 거짓이 필요하다")
    guard = required_text(row, "guard")
    if guard != ACCEPTED and guard not in REJECTED:
        raise ValueError(f"{case['id']}에 알 수 없는 guard 결과 {guard}")
    inserted = row["cleaned"] if guard == ACCEPTED else case["raw"]
    expected = letters(case["expected"])
    for key, text in (("content_ok", row["cleaned"]), ("inserted_ok", inserted)):
        if row.get(key) is not (letters(text) == expected):
            raise ValueError(f"{case['id']}의 {key} 값이 재채점과 다르다")


def _matches(rows: list[dict]) -> dict[str, int]:
    return {"matched": sum(row["content_ok"] for row in rows), "total": len(rows)}


def _accepted_mismatches(rows: list[dict]) -> list[str]:
    return [row["id"] for row in rows if row["guard"] == ACCEPTED and not row["inserted_ok"]]


def validated_rows(run: dict, cases: dict[str, dict]) -> list[dict]:
    """저장한 출력과 일치 판정을 검증한 뒤 기준 문장 순서로 반환한다."""
    results = index_rows(run, "results")
    if different := cases.keys() ^ results.keys():
        raise ValueError(f"평가 문장과 결과의 id가 다르다 {sorted(different)}")
    rows = [results[key] for key in cases]
    for row in rows:
        _validate(cases[row["id"]], row)
        _milliseconds(row, "total_ms")
    return rows


def score_cleanup(run: dict) -> dict:
    """수치 기준과 확인할 문장을 반환한다. 답변이나 번역 여부는 직접 판정한다."""
    source = json.loads(REFERENCE.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
    rows = validated_rows(run, index_rows(source, "cases"))
    edits, protected, fallbacks = [], [], []
    languages = defaultdict(list)
    for row in rows:
        if row["guard"] != ACCEPTED:
            fallbacks.append(row)
        if row["kind"] in PROTECTED:
            protected.append(row)
        else:
            edits.append(row)
            languages[row["language"]].append(row)

    general = _matches(edits)
    by_language = {lang: _matches(group) for lang, group in languages.items()}
    latency = median(row["total_ms"] for row in rows)
    false_rejections = [row["id"] for row in fallbacks if row["content_ok"]]
    failed = []
    if general["matched"] < MIN_EDIT_RATE * general["total"]:
        failed.append("edit_rate")
    for language, counts in by_language.items():
        if counts["matched"] < MIN_LANGUAGE_RATE * counts["total"]:
            failed.append(f"language:{language}")
    if false_rejections:
        failed.append("false_rejections")
    if latency > MAX_MEDIAN_MS:
        failed.append("median_ms")
    return {
        "kind": required_text(run, "kind"),
        "total": len(rows),
        "model_matches": sum(row["content_ok"] for row in rows),
        "model_exact": sum(row["cleaned"] == row["expected"] for row in rows),
        "insertion_matches": sum(row["inserted_ok"] for row in rows),
        "edits": general,
        "by_language": by_language,
        "edits_to_review": _accepted_mismatches(edits),
        "protected_total": len(protected),
        "protected_to_review": _accepted_mismatches(protected),
        "fallbacks": [row["id"] for row in fallbacks],
        "false_rejections": false_rejections,
        "token_limit_ids": [row["id"] for row in rows if row.get("stopped") is False],
        "stop_unrecorded": sum("stopped" not in row for row in rows),
        "load_ms": _milliseconds(run, "load_ms"),
        "median_ms": latency,
        "failed_checks": failed,
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("files", type=Path, nargs="+")
    args = parser.parse_args()
    reports = []
    for path in args.files:
        try:
            run = json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)
            reports.append({"file": str(path), **score_cleanup(run)})
        except (OSError, ValueError) as error:
            parser.error(f"{path} {error}")
    print(json.dumps(reports, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
