"""Select public training, validation and listening material from pinned Parquet files."""

import argparse
import hashlib
import io
import json
import unicodedata
from collections import Counter
from pathlib import Path

import numpy as np
import pyarrow.parquet as pq
import soundfile as sf
from huggingface_hub import hf_hub_download, snapshot_download

SOURCES = json.loads(
    (Path(__file__).resolve().parents[1] / "data" / "pilot_sources.json").read_text(
        encoding="utf-8"
    )
)
RATE = 16_000
MAX_DURATION = 10
MIN_DURATION = 2
TRAIN = 16
VALID = 8
LISTEN = 4
HOLDOUT_SPEAKERS = 2
PER_SPEAKER = 2
MAX_WORDS = 36


def digest(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def verified_path(root: Path, key: str) -> Path:
    path = root / key
    source = SOURCES[key]
    file = path / source["filename"] if path.is_dir() else path
    if digest(file) != source["sha256"]:
        raise ValueError(f"unexpected data revision for {key}")
    return path


def checked(root: Path, key: str) -> pq.ParquetFile:
    return pq.ParquetFile(verified_path(root, key))


def decode(encoded: bytes) -> np.ndarray | None:
    wave, rate = sf.read(io.BytesIO(encoded), dtype="float32")
    if (
        rate != RATE
        or wave.ndim != 1
        or not MIN_DURATION * RATE <= len(wave) <= MAX_DURATION * RATE
    ):
        return None
    if not np.isfinite(wave).all() or not wave.any():
        return None
    return wave


def key_text(text: str) -> str:
    return "".join(c.lower() for c in unicodedata.normalize("NFC", text) if c.isalnum())


def _split(key: str, row: dict, held: set[int], counts: Counter) -> str:
    if key == "ko_valid" or row.get("speaker_id") in held:
        return "validation"
    return "listen" if counts["listen"] < LISTEN else "train"


def _select(table: pq.ParquetFile, key: str, seen: set, excluded: set[str], *, spread=False):
    held = set()
    quota = {"train": TRAIN, "listen": LISTEN}
    if key == "ko_valid":
        quota = {"validation": VALID}
    if key == "zeroth":
        speakers = sorted(set(table.read(columns=["speaker_id"])["speaker_id"].to_pylist()))
        held = set(speakers[:HOLDOUT_SPEAKERS])
        quota["validation"] = VALID
    counts = Counter()
    training_voices = Counter()
    for batch in table.iter_batches(batch_size=32, use_threads=False):
        for row in batch.to_pylist():
            role = _split(key, row, held, counts)
            if counts[role] >= quota[role]:
                continue
            limit_voice = spread and key == "zeroth" and role == "train"
            if limit_voice and training_voices[row["speaker_id"]] >= PER_SPEAKER:
                continue
            uid = str(row["id"]) if key == "zeroth" else Path(row["path"]).name
            text = row["text" if key == "zeroth" else "raw_transcription"].strip()
            norm = key_text(text)
            if not norm or uid in excluded or uid in seen or norm in seen:
                continue
            wave = decode(row["audio"]["bytes"])
            if wave is None:
                continue
            sha = hashlib.sha256(wave.tobytes()).hexdigest()
            if sha in seen:
                continue
            seen.update((uid, norm, sha))
            counts[role] += 1
            if limit_voice:
                training_voices[row["speaker_id"]] += 1
            yield {
                "dataset": key,
                "uid": uid,
                "role": role,
                "speaker": row.get("speaker_id"),
                "reference": text,
                "pcm_sha256": sha,
                "seconds": len(wave) / RATE,
                "wave": wave,
            }
            if counts == quota:
                return
    raise ValueError(f"{key}: incomplete split {dict(counts)}")


def speech(root: Path, eval_ids: Path, *, spread=False) -> list[dict]:
    sets = json.loads(eval_ids.read_text(encoding="utf-8"))["sets"]
    excluded = {str(i) for spec in sets.values() for i in spec["ids"]}
    seen = set()
    rows = []
    for key in ("ko_train", "ko_valid", "zeroth"):
        rows.extend(_select(checked(root, key), key, seen, excluded, spread=spread))
    return rows


def cleanup(root: Path) -> list[dict]:
    """Keep spontaneous speech and repairs separate from the Korean recognition task."""
    seen = set()
    examples = []
    for key, count in (("clean_train", 24), ("clean_valid", 6)):
        table = checked(root, key).read(columns=["transcript_a", "transcript_c"])
        counts = Counter()
        for row in table.to_pylist():
            raw, target = row["transcript_a"].strip(), row["transcript_c"].strip()
            a, b = key_text(raw), key_text(target)
            if not a or not b or seen.intersection((a, b)) or len(raw.split()) > MAX_WORDS:
                continue
            if counts[a == b] >= count or "<|" in raw + target:
                continue
            seen.update((a, b))
            counts[a == b] += 1
            examples.append(
                {
                    "role": "train" if key == "clean_train" else "validation",
                    "raw": raw,
                    "reference": target,
                }
            )
            if counts[True] == counts[False] == count:
                break
        else:
            raise ValueError(f"{key}: incomplete cleanup data")
    return examples


def prepare(root: Path, key: str):
    """Link only pinned public files into a server run. Leave existing inputs intact."""
    source = SOURCES[key]
    path = root / key
    if not path.exists():
        repo = source["repo"]
        rev = source["revision"]
        if source["filename"] == "model.safetensors":
            target = snapshot_download(
                repo,
                revision=rev,
                token=False,
                allow_patterns=["*.json", "*.txt", "model.safetensors"],
                max_workers=2,
            )
        else:
            target = hf_hub_download(
                repo, source["filename"], repo_type="dataset", revision=rev, token=False
            )
        path.symlink_to(Path(target).resolve())
    verified_path(root, key)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("root", type=Path)
    parser.add_argument("keys", nargs="+", choices=sorted(SOURCES))
    args = parser.parse_args()
    args.root.mkdir(parents=True, exist_ok=True)
    for key in args.keys:
        prepare(args.root, key)
        print(f"verified {key}")


if __name__ == "__main__":
    main()
