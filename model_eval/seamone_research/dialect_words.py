"""최소 편집 거리의 모든 정렬에서 같은 위치로 대응하는 방언 어절만 판정한다."""

from collections import Counter
from typing import NamedTuple

from seamone_research.cer import normalize


class WordPairs(NamedTuple):
    spoken: tuple[str, ...]
    alternatives: tuple[tuple[int, str], ...]
    unavailable: int


def _tokens(text: str) -> tuple[str, ...]:
    return tuple(token for part in text.split() if (token := normalize(part)))


def word_pairs(words: list[dict], spoken: str, standard: str | None) -> WordPairs:
    """정답에서 한 어절씩 직접 대응할 수 있는 표준어만 비교에 쓴다."""
    tokens = _tokens(spoken)
    marked = [i for i, word in enumerate(words) if word["isDialect"]]
    target = _tokens(standard) if standard else None
    if (
        len(tokens) != len(words)
        or any(_tokens(word["eojeol"]) != (tokens[i],) for i, word in enumerate(words))
        or (target is not None and len(target) != len(tokens))
    ):
        return WordPairs((), (), len(marked))
    alternatives = []
    for i in marked:
        options = _tokens(words[i].get("standard") or "")
        if len(options) != 1 or options[0] == tokens[i]:
            continue
        if target is None or target[i] == options[0]:
            alternatives.append((i, options[0]))
    return WordPairs(tokens, tuple(alternatives), len(marked) - len(alternatives))


def _prefixes(
    source: tuple[str, ...], target: tuple[str, ...], indices: set[int]
) -> dict[int, list[int]]:
    """필요한 원문 위치 직전까지와 전사의 각 접두사 사이의 편집 거리를 구한다."""
    selected = {}
    costs = list(range(len(target) + 1))
    for i, word in enumerate(source):
        if i in indices:
            selected[i] = costs
        row = [i + 1]
        for j, pred in enumerate(target):
            row.append(min(row[-1] + 1, costs[j + 1] + 1, costs[j] + (word != pred)))
        costs = row
    return selected


def _outcome(
    spoken: str, standard: str, tokens: tuple[str, ...], left: list[int], right: list[int]
) -> str:
    """해당 어절을 삭제하거나 한 곳에 맞출 때의 앞뒤 비용까지 합쳐 최솟값을 비교한다."""
    deletion = min(a + 1 + b for a, b in zip(left, right, strict=True))
    aligned = [left[j] + (spoken != token) + right[j + 1] for j, token in enumerate(tokens)]
    best = min([deletion, *aligned])
    if aligned.count(best) + (deletion == best) > 1:
        return "ambiguous"
    if deletion == best:
        return "deleted"
    actual = tokens[aligned.index(best)]
    if actual == spoken:
        return "spoken"
    return "standard" if actual == standard else "other"


def tally(pairs: WordPairs, prediction: str) -> Counter[str]:
    counts = Counter(unavailable=pairs.unavailable)
    if not pairs.alternatives:
        return counts
    source, tokens = pairs.spoken, _tokens(prediction)
    indices = {i for i, _ in pairs.alternatives}
    last = len(source) - 1
    left = _prefixes(source, tokens, indices)
    reverse = _prefixes(source[::-1], tokens[::-1], {last - i for i in indices})
    for i, standard in pairs.alternatives:
        outcome = _outcome(source[i], standard, tokens, left[i], reverse[last - i][::-1])
        counts[outcome] += 1
    return counts
