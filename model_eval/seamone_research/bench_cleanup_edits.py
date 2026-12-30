"""합성 받아쓰기에서 자유 생성과 제한된 선택을 같은 원문으로 대조한다."""

import argparse
import json
import math
from collections import Counter
from pathlib import Path
from statistics import median

from seamone_research.bench_cleanup import (
    ACCEPTED,
    PROTECTED,
    REFERENCE,
    index_rows,
    letters,
    validated_rows,
)
from seamone_research.bench_inputs import required_integer, required_text, unique_fields
from seamone_research.cleanup_edits import candidate, questions, render, signature

HOLDOUT = REFERENCE.with_name("cleanup_holdout.json")
REPAIRS = {"date", "name", "full_name"}
EDITS = REPAIRS | {"mixed", "filler", "repeat"}
CONTROLS = {"emphasis", "literal"}
METHODS = ("raw", "free", "guarded", "rules", "projected", "choice", "balanced")
CHOICE_TOKENS = [32, 33, 34]


def _read(path: Path) -> dict:
    return json.loads(path.read_text(encoding="utf-8"), object_pairs_hook=unique_fields)


def _validate_case(case: dict) -> None:
    kind = required_text(case, "kind")
    raw = required_text(case, "raw")
    expected = required_text(case, "expected")
    if kind not in EDITS | PROTECTED | CONTROLS:
        raise ValueError(f"알 수 없는 종류 {kind}")
    if (letters(raw) != letters(expected)) != (kind in EDITS):
        raise ValueError(f"{case['id']}의 종류와 변경 여부가 다르다")
    if kind in REPAIRS:
        old, new = (required_text(case, key) for key in ("discard", "keep"))
        if old not in raw or new not in raw or old in expected or new not in expected:
            raise ValueError(f"{case['id']}의 정정 전후 값이 잘못됐다")
        if raw.index(old) >= raw.index(new):
            raise ValueError(f"{case['id']}의 정정 순서가 잘못됐다")


def holdout() -> dict[str, dict]:
    cases = index_rows(_read(HOLDOUT), "cases")
    known = {letters(c["raw"]) for c in index_rows(_read(REFERENCE), "cases").values()}
    counts = Counter()
    for case in cases.values():
        _validate_case(case)
        key = letters(case["raw"])
        if key in known:
            raise ValueError(f"중복된 원문 {case['id']}")
        known.add(key)
        counts[required_text(case, "language"), case["kind"]] += 1
    expected = Counter(
        (lang, kind)
        for lang in ("ko", "en", "ja", "zh", "es", "de", "fr")
        for kind in EDITS | CONTROLS | PROTECTED
    )
    if counts != expected:
        raise ValueError("언어별 문장 구성이 다르다")
    return cases


def request(case: dict) -> dict:
    raw, language = case["raw"], case["language"]
    prompts = questions(raw, language)
    return {
        "id": case["id"],
        "raw": raw,
        "candidate": candidate(raw, language),
        "prompts": prompts,
        "signature": signature(prompts),
    }


def _pick(key: str, scores: list) -> str:
    labels = "ABC" if key == "ending" else "AB"
    if not isinstance(scores, list) or len(scores) != len(labels):
        raise ValueError(f"{key} 선택지 수가 다르다")
    if not all(type(s) in {int, float} and math.isfinite(s) for s in scores):
        raise ValueError(f"{key} 점수가 유한한 수가 아니다")
    best = max(scores)
    return labels[scores.index(best)] if scores.count(best) == 1 else ""


def _votes(case: dict, row: dict) -> dict[str, str]:
    prepared = request(case)
    for key in ("candidate", "signature"):
        if row.get(key) != prepared[key]:
            raise ValueError(f"{case['id']}의 {key} 값이 입력과 다르다")
    scores = row.get("scores")
    if not isinstance(scores, dict) or scores.keys() != prepared["prompts"].keys():
        raise ValueError(f"{case['id']}의 질문 구성이 다르다")
    if row.get("guard") != ACCEPTED:
        raise ValueError(f"{case['id']}에서 삭제 후보가 Rust 검사를 통과하지 못했다")
    if required_integer(row, "total_us") < 0:
        raise ValueError("음수 추론 시간")
    return {key: _pick(key, value) for key, value in scores.items()}


def prefer_edit(scores: dict) -> bool:
    """같은 삭제 후보를 양쪽 위치에서 채점한 뒤 원문보다 평균 점수가 높을 때만 쓴다."""
    if "original_first" not in scores:
        return False
    raw_a, edit_b = scores["original_first"]
    edit_a, raw_b = scores["edited_first"]
    return edit_b - raw_a + (edit_a - raw_b) > 0


def project_generation(row: dict) -> str:
    """종료된 정리본이 검사와 후보 대조를 통과할 때만 원문에서 삭제한 글을 쓴다."""
    raw = row["raw"]
    if row["guard"] != ACCEPTED or row.get("stopped") is not True:
        return raw
    proposed = candidate(raw, row["language"])
    return proposed if letters(row["cleaned"]) == letters(proposed) else raw


def _compare(case: dict, free: dict, ranked: dict) -> dict:
    votes = _votes(case, ranked)
    raw = case["raw"]
    edit = ranked["candidate"]
    first, second = votes.get("original_first"), votes.get("edited_first")
    agreed = first == "B" and second == "A"
    unchanged = first == "A" and second == "B"
    if type(free.get("stopped")) is not bool:
        raise ValueError("자유 생성 종료 상태가 없다")
    guarded = free["cleaned"] if free["guard"] == ACCEPTED else raw
    ending = votes.get("ending") or "A"
    return {
        "case": case,
        "raw": raw,
        "free": free["cleaned"],
        "guarded": guarded,
        "rules": edit,
        "projected": project_generation(free),
        "choice": render(edit if agreed else raw, case["language"], ending),
        "balanced": render(
            edit if prefer_edit(ranked["scores"]) else raw, case["language"], ending
        ),
        "ambiguous": raw != edit and not (agreed or unchanged),
        "agreed": agreed,
        "guard_rejected": free["guard"] != ACCEPTED,
        "free_ms": free["total_ms"],
        "choice_ms": ranked["total_us"] / 1000,
    }


def _matches(row: dict, method: str) -> bool:
    return letters(row[method]) == letters(row["case"]["expected"])


def _group(rows: list[dict]) -> dict:
    return {
        "n": len(rows),
        "matches": {method: sum(_matches(row, method) for row in rows) for method in METHODS},
        "exact": {
            method: sum(row[method] == row["case"]["expected"] for row in rows)
            for method in METHODS
        },
        "free_ms": median(row["free_ms"] for row in rows),
        "choice_ms": median(row["choice_ms"] for row in rows),
    }


def _joined_names(case: dict, output: str) -> bool:
    """정정 전 성명의 일부와 정정 후 성명이 붙어 버린 경우를 찾는다."""
    parts = case["discard"].split()
    old, new, text = letters(case["discard"]), letters(case["keep"]), letters(output)
    return old not in text and any(
        letters(part) + new in text for part in parts if letters(part) not in new
    )


def _review(rows: list[dict], method: str) -> dict:
    result = {
        "mismatch": [],
        "missing_keep": [],
        "retained_discard": [],
        "joined_names": [],
        "changed_literal": [],
        "added_characters": [],
    }
    for row in rows:
        case, output = row["case"], row[method]
        if not _matches(row, method):
            result["mismatch"].append(case["id"])
        if Counter(letters(output)) - Counter(letters(case["raw"])):
            result["added_characters"].append(case["id"])
        if case["kind"] in REPAIRS:
            if letters(case["keep"]) not in letters(output):
                result["missing_keep"].append(case["id"])
            if letters(case["discard"]) in letters(output):
                result["retained_discard"].append(case["id"])
            if case["kind"] == "full_name" and _joined_names(case, output):
                result["joined_names"].append(case["id"])
        if case["kind"] == "literal" and output not in (case["raw"], case["expected"]):
            result["changed_literal"].append(case["id"])
    return result


def compare(free: dict, ranked: dict) -> dict:
    cases = holdout()
    if required_text(free, "kind") != required_text(ranked, "kind"):
        raise ValueError("모델 종류가 다르다")
    if ranked.get("tokens") != CHOICE_TOKENS:
        raise ValueError("선택지의 토큰 ID 또는 순서가 다르다")
    choices = index_rows(ranked, "results")
    if cases.keys() != choices.keys():
        raise ValueError("선택 결과의 id가 다르다")
    rows = [_compare(cases[r["id"]], r, choices[r["id"]]) for r in validated_rows(free, cases)]
    languages = sorted({r["case"]["language"] for r in rows})
    kinds = sorted({r["case"]["kind"] for r in rows})
    edits = [r for r in rows if r["case"]["kind"] in EDITS]
    return {
        "overall": _group(rows),
        "edits": _group(edits),
        "protected": _group([r for r in rows if r["case"]["kind"] in PROTECTED]),
        "controls": _group([r for r in rows if r["case"]["kind"] in CONTROLS]),
        "by_language": {
            lang: _group([r for r in rows if r["case"]["language"] == lang]) for lang in languages
        },
        "by_kind": {k: _group([r for r in rows if r["case"]["kind"] == k]) for k in kinds},
        "review": {m: _review(rows, m) for m in METHODS},
        "proposals": sum(r["raw"] != r["rules"] for r in rows),
        "accepted_edits": [r["case"]["id"] for r in rows if r["agreed"]],
        "unstable_or_tied": [r["case"]["id"] for r in rows if r["ambiguous"]],
        "guard_false_rejections": [
            r["case"]["id"] for r in rows if r["guard_rejected"] and _matches(r, "free")
        ],
        "missed_correct_proposals": [
            r["case"]["id"] for r in edits if _matches(r, "rules") and not r["agreed"]
        ],
        "lost_correct_generation": [
            r["case"]["id"] for r in rows if _matches(r, "guarded") and not _matches(r, "projected")
        ],
        "texts": {r["case"]["id"]: {m: r[m] for m in METHODS} for r in rows},
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--prepare", action="store_true", help="정답을 제외한 선택 질문 출력")
    parser.add_argument("free", nargs="?", type=Path)
    parser.add_argument("ranked", nargs="?", type=Path)
    args = parser.parse_args()
    try:
        if args.prepare and not args.free:
            result = [request(c) for c in holdout().values()]
        elif not args.prepare and args.free and args.ranked:
            result = compare(_read(args.free), _read(args.ranked))
        else:
            parser.error("--prepare 또는 자유 생성과 선택 결과 파일을 순서대로 지정한다")
    except (OSError, ValueError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2))


if __name__ == "__main__":
    main()
