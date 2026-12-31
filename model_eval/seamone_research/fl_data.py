"""라벨 없는 FL 모의실험의 기기 데이터: Zeroth-Korean train 의 화자 하나를 기기 하나로 삼는다.

- 후보: train 조각 한 파일에서 30초 이하이고 정규화한 정답이 비지 않은 녹음
  시험 세트(test)의 화자는 뺀다
- 기기: 후보가 충분한 화자 가운데 seed 와 화자 id 를 이은 글의 SHA-256 순서로 n 명
  화자마다 같은 방식으로 발화 n 개
- 음성은 .tmp/hf/seamone_fl 에만 둔다
  정답과 manifest(revision, id 목록의 해시, wav 크기)도 같이 둔다
- 내려받은 원본은 전용 cache(.tmp/hf/eval-raw/fl_zeroth_train)에 둔다
  wav 를 꺼낸 뒤 그 폴더만 지운다
- 뽑은 id 목록은 model_eval/data/fl_client_ids.json 이다
"""

import argparse
import hashlib
import io
import json
from collections.abc import Sequence
from dataclasses import dataclass
from pathlib import Path

import pyarrow.parquet as pq
import soundfile
from huggingface_hub import hf_hub_download

from seamone_research.cer import normalize
from seamone_research.data import (
    EVAL_SETS,
    MAX_SECONDS,
    SEED,
    Utterance,
    _save_wav,
    _wav_name,
    _write_json_atomically,
    audio_dir_is_valid,
    drop_raw_cache,
    load_eval_ids,
    manifest_for,
    raw_cache_dir,
    set_lock,
    wav_sizes_in,
)
from seamone_research.paths import RESEARCH_DIR, hf_home

SOURCE = EVAL_SETS["zeroth_ko"]
TRAIN_FILE = "data/train-00000-of-00006.parquet"
RAW_CACHE = "fl_zeroth_train"
FL_IDS_PATH = RESEARCH_DIR / "data" / "fl_client_ids.json"
DEVICES = 8
UTTS_PER_DEVICE = 6
BATCH_ROWS = 128


@dataclass(frozen=True)
class FlCandidate:
    id: str
    speaker: int
    reference: str
    seconds: float


@dataclass(frozen=True)
class Client:
    name: str
    speaker: int
    utterances: list[Utterance]


def fl_audio_dir() -> Path:
    return hf_home() / "seamone_fl"


def _rank_key(seed: int, key: str) -> str:
    return hashlib.sha256(f"{seed}:{key}".encode()).hexdigest()


def select_clients(
    candidates: Sequence[FlCandidate],
    n_devices: int,
    utts_per_device: int,
    excluded_speakers: frozenset[int] | set[int] = frozenset(),
    seed: int = SEED,
) -> dict[int, list[str]]:
    """화자 id 에서 발화 id 목록으로, 화자 순서와 발화 순서 모두 SHA-256 순서다."""
    by_speaker: dict[int, list[FlCandidate]] = {}
    for candidate in sorted(candidates, key=lambda c: c.id):
        if candidate.speaker in excluded_speakers or candidate.seconds > MAX_SECONDS:
            continue
        if normalize(candidate.reference):
            by_speaker.setdefault(candidate.speaker, []).append(candidate)
    enough = [s for s, items in by_speaker.items() if len(items) >= utts_per_device]
    if len(enough) < n_devices:
        message = (
            f"발화 {utts_per_device}개 이상인 화자 {len(enough)}명으로 {n_devices}명을 뽑을 수 없다"
        )
        raise ValueError(message)
    speakers = sorted(enough, key=lambda s: _rank_key(seed, f"speaker:{s}"))[:n_devices]
    return {
        speaker: [
            c.id
            for c in sorted(by_speaker[speaker], key=lambda c: _rank_key(seed, c.id))[
                :utts_per_device
            ]
        ]
        for speaker in speakers
    }


def _scan(path: Path) -> list[FlCandidate]:
    candidates = []
    columns = ["id", "speaker_id", "text", "audio"]
    for batch in pq.ParquetFile(path).iter_batches(batch_size=BATCH_ROWS, columns=columns):
        for row in batch.to_pylist():
            seconds = soundfile.info(io.BytesIO(row["audio"]["bytes"])).duration
            candidates.append(FlCandidate(row["id"], int(row["speaker_id"]), row["text"], seconds))
    return candidates


def _extract(path: Path, wanted: set[str]) -> dict[str, bytes]:
    found = {}
    for batch in pq.ParquetFile(path).iter_batches(batch_size=BATCH_ROWS, columns=["id", "audio"]):
        for row in batch.to_pylist():
            if row["id"] in wanted:
                found[row["id"]] = row["audio"]["bytes"]
    return found


def build_clients(n_devices: int = DEVICES, utts_per_device: int = UTTS_PER_DEVICE) -> dict:
    fetch = {
        "repo_type": "dataset",
        "revision": SOURCE.revision,
        "cache_dir": raw_cache_dir(RAW_CACHE),
    }
    test_path = hf_hub_download(SOURCE.repo_id, SOURCE.split_file, **fetch)
    test_speakers = set(
        pq.read_table(test_path, columns=["speaker_id"]).column("speaker_id").to_pylist()
    )
    train_path = Path(hf_hub_download(SOURCE.repo_id, TRAIN_FILE, **fetch))
    candidates = _scan(train_path)
    chosen = select_clients(candidates, n_devices, utts_per_device, test_speakers)
    by_id = {c.id: c for c in candidates}
    all_ids = [i for ids in chosen.values() for i in ids]
    raw = _extract(train_path, set(all_ids))
    out_dir = fl_audio_dir()
    out_dir.mkdir(parents=True, exist_ok=True)
    references, devices = {}, []
    for index, (speaker, ids) in enumerate(chosen.items()):
        total = 0.0
        for utterance_id in ids:
            seconds = _save_wav(out_dir / _wav_name(utterance_id), raw[utterance_id])
            references[utterance_id] = {
                "reference": by_id[utterance_id].reference,
                "seconds": round(seconds, 3),
                "speaker": speaker,
            }
            total += seconds
        devices.append(
            {"name": f"device-{index}", "speaker": speaker, "ids": ids, "seconds": round(total, 1)}
        )
    _write_json_atomically(out_dir / "references.json", references)
    sizes = wav_sizes_in(out_dir, all_ids)
    _write_json_atomically(out_dir / "manifest.json", manifest_for(SOURCE, all_ids, sizes))
    result = {
        "seed": SEED,
        "source": SOURCE.repo_id,
        "revision": SOURCE.revision,
        "train_file": TRAIN_FILE,
        "train_candidates": len(candidates),
        "train_speakers": len({c.speaker for c in candidates}),
        "test_speakers": sorted(test_speakers),
        "overlap_with_test_speakers": len({d["speaker"] for d in devices} & test_speakers),
        "devices": devices,
    }
    _write_json_atomically(FL_IDS_PATH, result)
    drop_raw_cache(RAW_CACHE)
    return result


def clients_problem(n_devices: int, utts_per_device: int) -> str | None:
    """이 규모의 기기 데이터를 학습에 쓸 수 없는 까닭, 쓸 수 있으면 None 이다."""
    if not FL_IDS_PATH.exists():
        return f"기기 목록 {FL_IDS_PATH} 이 없다"
    info = json.loads(FL_IDS_PATH.read_text(encoding="utf-8"))
    expected = (SOURCE.repo_id, SOURCE.revision, TRAIN_FILE, SEED)
    if tuple(info.get(k) for k in ("source", "revision", "train_file", "seed")) != expected:
        return f"{FL_IDS_PATH} 의 출처, revision, train 조각, seed 가 {expected} 와 다르다"
    devices = info["devices"]
    if len(devices) != n_devices or any(len(d["ids"]) != utts_per_device for d in devices):
        return f"{FL_IDS_PATH} 이 기기 {n_devices}개, 기기마다 발화 {utts_per_device}개가 아니다"
    ids = [i for d in devices for i in d["ids"]]
    held_out = set(load_eval_ids()["sets"][SOURCE.name]["ids"])
    if held_out & set(ids) or {d["speaker"] for d in devices} & set(info["test_speakers"]):
        return "시험 세트의 화자나 발화가 기기 데이터에 들어 있다"
    if not audio_dir_is_valid(fl_audio_dir(), SOURCE, ids):
        return f"{fl_audio_dir()} 의 음성이나 정답이 없거나 깨졌거나 기기 목록과 다르다"
    return None


def prepare_clients(n_devices: int, utts_per_device: int) -> dict | None:
    """기기 데이터를 만들고 요약을 돌려준다, 이 규모로 이미 있으면 받지 않고 None 이다."""
    with set_lock(RAW_CACHE):
        if clients_problem(n_devices, utts_per_device) is None:
            return None
        return build_clients(n_devices, utts_per_device)


def load_clients(n_devices: int, utts_per_device: int) -> list[Client]:
    problem = clients_problem(n_devices, utts_per_device)
    if problem:
        message = f"{problem}, make -C model_eval fl-data 로 같은 규모의 기기 데이터를 준비한다"
        raise ValueError(message)
    info = json.loads(FL_IDS_PATH.read_text(encoding="utf-8"))
    references = json.loads((fl_audio_dir() / "references.json").read_text(encoding="utf-8"))
    return [
        Client(
            device["name"],
            device["speaker"],
            [
                Utterance(
                    id=utterance_id,
                    reference=references[utterance_id]["reference"],
                    audio_path=fl_audio_dir() / _wav_name(utterance_id),
                    seconds=references[utterance_id]["seconds"],
                )
                for utterance_id in device["ids"]
            ],
        )
        for device in info["devices"]
    ]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--devices", type=int, default=DEVICES)
    parser.add_argument("--utts", type=int, default=UTTS_PER_DEVICE)
    args = parser.parse_args()
    result = prepare_clients(args.devices, args.utts)
    if result is None:
        print("기기 데이터가 이미 있다, 다시 받지 않는다")
        return
    print(f"train 후보 {result['train_candidates']}개, 화자 {result['train_speakers']}명")
    print(f"시험 세트(test) 화자와 겹치는 기기 화자: {result['overlap_with_test_speakers']}명")
    for device in result["devices"]:
        count = len(device["ids"])
        print(f"{device['name']}: 화자 {device['speaker']}, 발화 {count}개, {device['seconds']}초")


if __name__ == "__main__":
    main()
