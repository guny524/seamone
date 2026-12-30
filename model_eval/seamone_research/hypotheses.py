"""가설 글 파일(.tmp/research/hyp/<모델>/<세트>.jsonl)을 읽고 쓴다.

한 줄은 {"id", "ref", "hyp", "seconds"} 이고 eval_ids.json 의 순서대로 앞에서부터 쌓인다.
쓰는 중에 멈춰 마지막 줄이 잘렸으면 그 줄만 버린다(repair_hypotheses 가 마지막 완성 줄까지 자른다)
중간 줄이 깨졌으면 줄 번호를 적은 오류로 멈춘다(침묵하지 않는다).
"""

import hashlib
import json
from collections.abc import Sequence
from pathlib import Path

from seamone_research.cache import publish_partial
from seamone_research.cer import NORMALIZATION_VERSION
from seamone_research.data import EVAL_SETS
from seamone_research.models import ModelSpec


def ids_fingerprint(ids: Sequence[str]) -> str:
    """세트의 전체 표본 id 목록(순서 포함)의 해시, 몇 개를 잴지(limit)와 상관없다."""
    return hashlib.sha256("\n".join(ids).encode("utf-8")).hexdigest()


def measurement_config(
    model: str, spec: ModelSpec, set_name: str, device: str, dtype: str, ids: Sequence[str]
) -> dict:
    return {
        "model": model,
        "repo": spec.repo_id,
        "revision": spec.revision,
        "set": set_name,
        "data_revision": EVAL_SETS[set_name].revision,
        "ids_count": len(ids),
        "ids_sha256": ids_fingerprint(ids),
        "normalization": NORMALIZATION_VERSION,
        "device": device,
        "dtype": dtype,
        "decoding": "greedy, 언어 지정, 글 맥락 없음",
    }


def read_config(path: Path) -> dict | None:
    """저장된 설정, 파일이 없으면 None, 해석되지 않으면 위치를 적은 ValueError 다."""
    if not path.exists():
        return None
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
    except ValueError as error:
        message = f"{path} 의 측정 설정을 해석하지 못한다({type(error).__name__}: {error})"
        raise ValueError(message) from error
    if not isinstance(value, dict):
        message = f"{path} 의 측정 설정이 객체가 아니다"
        raise ValueError(message)
    return value


def encode_row(utterance_id: str, reference: str, hypothesis: str, seconds: float) -> str:
    row = {"id": utterance_id, "ref": reference, "hyp": hypothesis, "seconds": seconds}
    return json.dumps(row, ensure_ascii=False) + "\n"


def _parse(path: Path) -> tuple[list[dict], bool]:
    """(해석된 행들, 파일을 고쳐 써야 하는지), 끝 줄이 깨졌거나 끝 개행이 없으면 고쳐 써야 한다."""
    if not path.exists():
        return [], False
    data = path.read_bytes()
    lines = data.split(b"\n")
    ends_with_newline = data.endswith(b"\n") or not data
    if data.endswith(b"\n"):
        lines.pop()
    rows = []
    for number, raw in enumerate(lines, start=1):
        if not raw.strip():
            continue
        try:
            rows.append(json.loads(raw.decode("utf-8")))
        except (UnicodeDecodeError, json.JSONDecodeError) as error:
            if number == len(lines):
                return rows, True
            message = f"{path}:{number} 줄이 깨졌다({type(error).__name__}), 파일을 고쳐야 한다"
            raise ValueError(message) from error
    return rows, not ends_with_newline


def read_hypotheses(path: Path) -> list[dict]:
    """읽기만 한다, 마지막 줄이 깨졌으면 그 줄을 빼고 돌려준다."""
    return _parse(path)[0]


def repair_hypotheses(path: Path) -> list[dict]:
    """이어 쓰기 전에 부른다, 깨진 끝 줄을 버리고 끝 개행을 맞춰 마지막 완성 줄까지 자른다."""
    rows, needs_repair = _parse(path)
    if needs_repair:
        text = "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows)
        partial = path.with_name(path.name + ".part")
        partial.write_text(text, encoding="utf-8")
        publish_partial(partial, path)
    return rows
