"""같은 정답에 대응하는 전사끼리 글자 오류를 비교한다. 원문은 보고서에 담지 않는다."""

from collections import Counter
from dataclasses import asdict
from sys import maxsize

from seamone_research.cer import count_errors, normalize

_EDITS = ("substitutions", "deletions", "insertions")


def overlaps_reference(start: int, end: int, previous_end: int, next_start: int | None) -> bool:
    return previous_end > start or (next_start is not None and next_start < end)


def _exclusion(status: str, overlapping: bool) -> str | None:
    if overlapping:
        return "overlapping_references"
    if status == "ambiguous_text":
        return status
    return None


def score(reference: str, hypothesis: str, status: str, *, overlapping: bool) -> dict:
    reason = _exclusion(status, overlapping)
    if reason:
        return {"reference_chars": len(normalize(reference)), "unscored": reason}
    counts = count_errors(reference, hypothesis)
    return {**asdict(counts), "hypothesis_chars": len(normalize(hypothesis))}


def validate(row: dict, *, overlapping: bool) -> None:
    """원문이 없는 보고서에서 글자 수와 편집 횟수, 입력 및 전사 유무가 함께 가능한지 확인한다."""
    values = row.get("characters")
    chars = values.get("reference_chars") if isinstance(values, dict) else None
    if type(chars) is not int or not 0 < chars <= maxsize:
        raise ValueError("발화마다 정규화한 정답 글자 수가 필요하다")
    reason = _exclusion(row["status"], overlapping)
    if reason:
        if values != {"reference_chars": chars, "unscored": reason}:
            raise ValueError("다른 발화와 구별할 수 없는 글은 채점하지 않는다")
        return
    if set(values) != {"reference_chars", "hypothesis_chars", *_EDITS} or any(
        type(value) is not int or not 0 <= value <= maxsize for value in values.values()
    ):
        raise ValueError("전사 글자 수와 교체, 삭제, 삽입 횟수에 음수가 아닌 정수가 필요하다")
    emitted = values["hypothesis_chars"]
    if bool(emitted) != (row["status"] == "text_overlap"):
        raise ValueError("전사 글자 수와 해당 발화의 전사 유무가 다르다")
    removed, added, changed = values["deletions"], values["insertions"], values["substitutions"]
    if (
        chars - removed + added != emitted
        or removed + changed > chars
        or removed + added + changed > max(chars, emitted)
    ):
        raise ValueError("정답과 전사의 글자 수에 비해 편집 횟수가 맞지 않는다")


def pair(before: dict, after: dict) -> dict:
    chars = before["reference_chars"]
    if chars != after["reference_chars"]:
        raise ValueError("같은 발화의 정답 글자 수가 다르다")
    reason = before.get("unscored") or after.get("unscored")
    if reason:
        return {"reference_chars": chars, "unscored": reason}
    fields = ("hypothesis_chars", *_EDITS)
    return {
        "reference_chars": chars,
        "full": {key: before[key] for key in fields},
        "detected": {key: after[key] for key in fields},
        "deletion_delta": after["deletions"] - before["deletions"],
    }


def summary(rows: list[dict]) -> dict:
    """두 실행에서 모두 귀속이 분명한 발화만 모아 같은 분모로 오류율을 계산한다."""
    scores = [row["characters"] for row in rows]
    scored = [entry for entry in scores if "unscored" not in entry]
    excluded = [entry for entry in scores if "unscored" in entry]
    chars = sum(entry["reference_chars"] for entry in scored)

    def totals(side: str) -> dict:
        edits = {key: sum(entry[side][key] for entry in scored) for key in _EDITS}
        errors = sum(edits.values())
        return {**edits, "errors": errors, "cer": errors / chars if chars else None}

    full, detected = totals("full"), totals("detected")
    return {
        "scored_references": len(scored),
        "reference_chars": chars,
        "unscored": dict(Counter(entry["unscored"] for entry in excluded)),
        "unscored_chars": sum(entry["reference_chars"] for entry in excluded),
        "full": full,
        "detected": detected,
        "deletion_delta": detected["deletions"] - full["deletions"] if chars else None,
        "cer_delta": (detected["errors"] - full["errors"]) / chars if chars else None,
    }
