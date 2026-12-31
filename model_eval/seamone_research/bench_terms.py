"""한국어 FLEURS에서 지정한 이름과 수량이 저장 전사에 어떤 표기로 남았는지 센다."""

import re
import unicodedata
from collections.abc import Iterable, Sequence
from dataclasses import asdict, dataclass
from pathlib import Path

from seamone_research.bench_cer import run_benchmark, score_sample

REFERENCE_SHA256 = {
    19: "d7e514d6874a49c33da88cfe1292232cdd928011925f651f1b62f7826a8a88ae",
    56: "37589ede25e082da366f5c94ef6c97ca8a5abe49ec4ae4f5227452370013e6cc",
}

LEXICON = {
    "person": (
        ("라카 싱",),
        ("라주 칸델왈",),
        ("올리버 색스",),
        ("쿠오모",),
        ("다니엘 란타뉴",),
        ("도널드 트럼프",),
        ("찬드라 셰카르 솔랑키",),
        ("에드 데이비",),
        ("노먼 램",),
    ),
    "latin_name": (
        ("ASUS Eee PC",),
        ("IT Month",),
        ("TogiNet Radio",),
        ("USOC",),
        ("TMZ",),
    ),
    "quantity": (
        ("25 ~ 30 년", "25 에서 30 년", "25 년 에서 30 년", "이십오 에서 삼십 년"),
        ("53 세", "오 십 삼 세"),
        ("다섯 경기", "5 경기"),
        ("2 명", "두 명"),
        ("20 명", "스무 명", "이 십 명"),
        ("2007 년", "이 천 칠 년"),
        ("6 인치", "육 인치"),
        ("두 번", "2 번"),
        ("15 미터", "15 m", "십 오 미터"),
        ("2011 년", "이 천 십 일 년"),
        ("8 월", "팔 월"),
        ("2017 년", "이 천 십 칠 년"),
        ("3 월", "삼 월"),
        ("400 년", "사 백 년"),
        ("1100 년", "1,100 년", "천 백 년"),
        ("80 km", "80 킬로미터", "팔 십 킬로미터"),
        ("100 년", "백 년"),
        ("1940 년", "천 구 백 사 십 년"),
        ("15 일", "십 오 일"),
        ("10 - 11 시", "10 시 에서 11 시", "열 시 에서 열한 시"),
        ("25 개", "이 십 오 개", "스물다섯 개"),
        ("4 만 명", "사 만 명", "40,000 명", "40000 명"),
    ),
    "note_quantity": (
        ("75.6 cm", "75.6 센티미터", "칠십오 점 육 센티미터"),
        ("62.2 cm", "62.2 센티미터", "육십이 점 이 센티미터"),
        ("50 mi", "50 마일", "오십 마일"),
    ),
}


def _pattern(group: str, aliases: tuple[str, ...]) -> str:
    alternatives = "|".join(re.escape(alias).replace(r"\ ", r"[ \t]*") for alias in aliases)
    if group == "latin_name":
        return f"((?ai:{alternatives}))"
    return f"({alternatives})"


_ENTRIES = [(group, aliases) for group, entries in LEXICON.items() for aliases in entries]
_TERM = re.compile(
    r"(?<!\w)(?<!\d[.,:])(?:"
    + "|".join(_pattern(group, aliases) for group, aliases in _ENTRIES)
    + r")(?=(?:경)?(?:부터|까지)?(?:에서|으로|이다|이며|이나|을|를|에|의|이|가|은|는|과|와|도)?"
    r"(?:$|[\s.,!?;:'\"()\[\]…\u2018\u2019\u201c\u201d]))"
)
_DIGITS = re.compile("[0-9]+")
_DATE_PART = r"(?:[0-9일이삼사오육칠팔구십][ \t]*)+"
_JOINED_DATE = re.compile(rf"(?<=년)(?={_DATE_PART}월)|(?<=월)(?={_DATE_PART}일)")
_NUMBER_PREFIX = re.compile(
    r"(?<!\w)(?:[영공일이삼사오육칠팔구십백천만억조수점몇]+|[0-9]+"
    r"|열|스물|서른|마흔|쉰|예순|일흔|여든|아흔)$"
)
_OPERATORS = frozenset("+~/\u2212\u223c\u301c\u2044\u2215")


@dataclass(frozen=True)
class Mention:
    key: str
    surface: str


def _operator(char: str) -> bool:
    if not char:
        return False
    return unicodedata.category(char) == "Pd" or unicodedata.normalize("NFKC", char) in _OPERATORS


def _part_of_expression(match: re.Match[str], unmatched_start: int) -> bool:
    """앞 항목이 끝난 뒤의 수사 조각과 양옆의 부호·범위·나눗셈 기호를 확인한다."""
    before = match.string[: match.start()].rstrip()
    after = match.string[match.end() :].lstrip()
    return (
        _operator(before[-1:])
        or _operator(after[:1])
        or _NUMBER_PREFIX.search(before, unmatched_start) is not None
    )


def _extract(text: str) -> tuple[dict[str, list[Mention]], int]:
    """정답과 전사에 같은 목록을 적용하고, 목록에서 빠진 숫자열은 따로 센다."""
    text = _JOINED_DATE.sub(" ", unicodedata.normalize("NFC", text))
    groups: dict[str, list[Mention]] = {group: [] for group in LEXICON}
    uncovered = 0
    start = 0
    for match in _TERM.finditer(text):
        group, aliases = _ENTRIES[match.lastindex - 1]
        if group in ("quantity", "note_quantity") and _part_of_expression(match, start):
            uncovered_end = match.end()
        else:
            groups[group].append(Mention(aliases[0], match.group()))
            uncovered_end = match.start()
        uncovered += len(_DIGITS.findall(text, start, uncovered_end))
        start = match.end()
    return groups, uncovered + len(_DIGITS.findall(text, start))


def _aligned(reference: list[Mention], hypothesis: list[Mention]) -> tuple[int, int]:
    """최장 공통 부분수열을 찾고, 길이가 같으면 표기가 더 많이 일치하는 쪽을 쓴다."""
    previous = [(0, 0)] * (len(hypothesis) + 1)
    for expected in reference:
        current = [(0, 0)]
        for index, actual in enumerate(hypothesis):
            best = max(previous[index + 1], current[-1])
            if expected.key == actual.key:
                matched, verbatim = previous[index]
                best = max(best, (matched + 1, verbatim + (expected.surface == actual.surface)))
            current.append(best)
        previous = current
    return previous[-1]


@dataclass
class TermCounts:
    reference: int = 0
    matched: int = 0
    verbatim: int = 0
    unmatched_reference: int = 0
    unmatched_hypothesis: int = 0

    def add(self, reference: list[Mention], hypothesis: list[Mention]) -> None:
        matched, verbatim = _aligned(reference, hypothesis)
        self.reference += len(reference)
        self.matched += matched
        self.verbatim += verbatim
        self.unmatched_reference += len(reference) - matched
        self.unmatched_hypothesis += len(hypothesis) - matched


def score_terms(pairs: Iterable[tuple[str, str]]) -> dict:
    totals = {name: TermCounts() for name in LEXICON}
    uncovered = {"reference": 0, "hypothesis": 0}
    for reference, hypothesis in pairs:
        expected, ref_digits = _extract(reference)
        actual, hyp_digits = _extract(hypothesis)
        uncovered["reference"] += ref_digits
        uncovered["hypothesis"] += hyp_digits
        for group, counts in totals.items():
            counts.add(expected[group], actual[group])
    return {
        "terms": {name: asdict(counts) for name, counts in totals.items()},
        "uncovered_digit_runs": uncovered,
    }


def evaluate(hyp_dir: Path, models: Sequence[str], clips: int) -> dict:
    if clips not in REFERENCE_SHA256:
        raise ValueError("이름과 수량을 채점하는 발화 수는 19 또는 56이다")
    return score_sample(hyp_dir, models, clips, REFERENCE_SHA256[clips], score_terms)


def main() -> None:
    run_benchmark(__doc__, REFERENCE_SHA256.keys(), evaluate)


if __name__ == "__main__":
    main()
