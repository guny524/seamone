"""같은 녹음에서 언어 지정과 발화 감지에 따라 사라지거나 새로 생긴 전사를 센다."""

import argparse
import hashlib
import json
import re
import sys
from dataclasses import dataclass
from pathlib import Path

from seamone_research.bench_inputs import (
    NON_SPEECH,
    SPEECH,
    engine_metadata,
    required_integer,
    required_items,
    required_text,
    unique_fields,
)
from seamone_research.cer import NORMALIZATION_VERSION, corpus_counts, normalize


@dataclass(frozen=True)
class Region:
    kind: str
    ref: str
    samples: int
    selected: int
    full: dict[str, str]
    detected: dict[str, str]


def _hypotheses(row: dict, field: str, samples: int) -> dict[str, str]:
    texts = row.get(field)
    if not isinstance(texts, dict) or set(texts) != {"auto", "ko"}:
        raise ValueError("구간별 자동·한국어 두 전사가 필요하다")
    if not all(isinstance(text, str) for text in texts.values()):
        raise ValueError("전사 결과는 빈 문자열 또는 글이어야 한다")
    if samples == 0 and any(texts.values()):
        raise ValueError("발화 감지기가 고른 표본이 없는데 전사가 있다")
    return texts


def _regions(labels: dict, comparison: dict) -> list[Region]:
    total = required_integer(comparison, "input_samples")
    rows = required_items(comparison, "regions")
    windows = required_items(labels, "regions")
    if len(rows) != len(windows):
        raise ValueError("정답과 전사의 구간 수가 다르다")
    result = []
    previous = 0
    for window, row in zip(windows, rows, strict=True):
        start, end = required_integer(window, "start"), required_integer(window, "end")
        if not previous <= start < end <= total:
            raise ValueError("정답 구간이 겹치거나 녹음 범위를 벗어났다")
        if (required_integer(row, "start"), required_integer(row, "end")) != (start, end):
            raise ValueError("정답과 전사의 구간이 다르다")
        kind = required_text(window, "kind")
        ref = window.get("ref")
        if kind not in (*SPEECH, *NON_SPEECH) or not isinstance(ref, str):
            raise ValueError("구간 종류와 정답을 확인할 수 없다")
        if (kind in SPEECH and not normalize(ref)) or (kind in NON_SPEECH and ref):
            raise ValueError("실제 발화에는 정답이, 말 없는 구간에는 빈 문자열이 필요하다")
        selected = required_integer(row, "selected_samples")
        if not 0 <= selected <= end - start:
            raise ValueError("선택한 표본 수가 구간 길이와 맞지 않는다")
        result.append(
            Region(
                kind,
                ref,
                end - start,
                selected,
                _hypotheses(row, "full", end - start),
                _hypotheses(row, "detected", selected),
            )
        )
        previous = end
    return result


def _coverage(group: list[Region]) -> dict:
    return {
        "regions": len(group),
        "input_samples": sum(r.samples for r in group),
        "selected_samples": sum(r.selected for r in group),
        "dropped": sum(r.selected == 0 for r in group),
    }


def _speech(pairs: list[tuple[str, str]]) -> dict:
    counts = corpus_counts(pairs)
    return {
        "missing": sum(not normalize(text) for _, text in pairs),
        "errors": counts.errors,
        "chars": counts.reference_chars,
        "cer": counts.cer if pairs else None,
    }


def _condition(groups: dict[str, list[Region]], language: str, *, detected: bool) -> dict:
    def prediction(region: Region) -> str:
        return (region.detected if detected else region.full)[language]

    return {
        **{kind: _speech([(r.ref, prediction(r)) for r in groups[kind]]) for kind in SPEECH},
        "false_outputs": {
            kind: sum(bool(normalize(prediction(r))) for r in groups[kind]) for kind in NON_SPEECH
        },
    }


def _change(regions: list[Region], language: str) -> dict:
    changes = {"newly_missing": 0, "recovered": 0, "prevented_false": 0, "new_false": 0}
    for region in regions:
        before = bool(normalize(region.full[language]))
        after = bool(normalize(region.detected[language]))
        if before == after:
            continue
        if region.kind in SPEECH:
            changes["recovered" if after else "newly_missing"] += 1
        else:
            changes["new_false" if after else "prevented_false"] += 1
    return changes


def evaluate(path: Path, run: dict) -> dict:
    metadata = engine_metadata(run) | {"vad": required_text(run, "vad")}
    comparison = run.get("comparison")
    data = path.read_bytes()
    digest = hashlib.sha256(data).hexdigest()
    if not isinstance(comparison, dict) or comparison.get("labels_sha256") != digest:
        raise ValueError("측정 때 사용한 정답 파일과 다르다")
    labels = json.loads(data.decode("utf-8"), object_pairs_hook=unique_fields)
    wav = required_text(labels, "wav_sha256")
    if not re.fullmatch("[0-9a-f]{64}", wav) or comparison.get("wav_sha256") != wav:
        raise ValueError("정답과 측정에 사용한 녹음이 다르다")
    regions = _regions(labels, comparison)
    groups = {kind: [r for r in regions if r.kind == kind] for kind in (*NON_SPEECH, *SPEECH)}
    groups["speech"] = [r for r in regions if r.kind in SPEECH]
    return {
        **metadata,
        "wav_sha256": wav,
        "labels_sha256": digest,
        "input_samples": comparison["input_samples"],
        "normalization": NORMALIZATION_VERSION,
        "coverage": {kind: _coverage(group) for kind, group in groups.items()},
        "scores": {
            lang: {
                "full": _condition(groups, lang, detected=False),
                "detected": _condition(groups, lang, detected=True),
                "change": _change(regions, lang),
            }
            for lang in ("auto", "ko")
        },
    }


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--labels", required=True, type=Path)
    args = parser.parse_args()
    try:
        report = json.load(sys.stdin, object_pairs_hook=unique_fields)
        result = evaluate(args.labels, report)
    except (ValueError, OSError) as error:
        parser.error(str(error))
    print(json.dumps(result, ensure_ascii=False, indent=2, allow_nan=False))


if __name__ == "__main__":
    main()
