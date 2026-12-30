"""Download one short human-labelled FLEURS Korean train item, never an evaluation item.

The archive is streamed and closed after one matching member. Neither the complete archive
nor any speech/text is tracked. Preparing this fixture does not verify anything in the app.
"""

import argparse
import hashlib
import io
import json
import tarfile
from pathlib import Path
from urllib.request import urlopen

import numpy as np
import soundfile

from seamone_research.cache import publish_partial
from seamone_research.data import FLEURS_REVISION, SAMPLE_RATE
from seamone_research.paths import EVAL_IDS_PATH
from seamone_research.verified_step import (
    FLEURS_PREPARER,
    FLEURS_SOURCE,
    load_fixture,
    valid_fixture_text,
)

MAX_TSV_BYTES = 4 * 1024 * 1024
MAX_ARCHIVE_BYTES = 64 * 1024 * 1024
MAX_FIXTURE_SECONDS = 12
MAX_FIXTURE_SAMPLES = SAMPLE_RATE * MAX_FIXTURE_SECONDS
BASE_URL = f"https://huggingface.co/datasets/google/fleurs/resolve/{FLEURS_REVISION}/data/ko_kr"


def _read_short_audio(source: Path | io.BytesIO) -> np.ndarray | None:
    """Read one sample past the limit so a longer utterance cannot be silently truncated."""
    try:
        with soundfile.SoundFile(source) as audio:
            if audio.samplerate != SAMPLE_RATE or audio.channels != 1:
                return None
            samples = audio.read(frames=MAX_FIXTURE_SAMPLES + 1, dtype="float32")
    except soundfile.LibsndfileError:
        return None
    return samples if 0 < len(samples) <= MAX_FIXTURE_SAMPLES else None


def _validate_prepared(manifest: Path, evaluation: dict) -> None:
    _, audio = load_fixture(manifest, evaluation, require_fleurs=True)
    if _read_short_audio(audio) is None:
        message = f"표본은 0초 초과 {MAX_FIXTURE_SECONDS}초 이하의 16 kHz mono여야 합니다"
        raise ValueError(message)


def prepare(output: Path) -> Path:
    output.mkdir(parents=True, exist_ok=True)
    manifest = output / "fixture.json"
    evaluation = json.loads(EVAL_IDS_PATH.read_text(encoding="utf-8"))
    if manifest.exists():
        _validate_prepared(manifest, evaluation)
        return manifest
    excluded = {i for spec in evaluation["sets"].values() for i in spec["ids"]}
    with urlopen(f"{BASE_URL}/train.tsv", timeout=60) as response:
        raw_tsv = response.read(MAX_TSV_BYTES + 1)
    if len(raw_tsv) > MAX_TSV_BYTES:
        message = "train.tsv가 허용 크기를 넘었습니다"
        raise ValueError(message)
    candidates = {}
    for line in raw_tsv.decode().splitlines():
        _, name, text, _, _, count, _ = line.split("\t")
        eligible_length = 0 < int(count) <= MAX_FIXTURE_SAMPLES
        if name not in excluded and eligible_length and valid_fixture_text(text):
            candidates[name] = text
    with (
        urlopen(f"{BASE_URL}/audio/train.tar.gz", timeout=60) as response,
        tarfile.open(fileobj=response, mode="r|gz") as archive,
    ):
        for member in archive:
            if archive.offset > MAX_ARCHIVE_BYTES:
                break
            name = Path(member.name).name
            if not member.isfile() or name not in candidates or member.size > MAX_TSV_BYTES:
                continue
            handle = archive.extractfile(member)
            if handle is None:
                continue
            wave = _read_short_audio(io.BytesIO(handle.read()))
            if wave is None:
                continue
            audio = output / "fixture.wav"
            soundfile.write(audio, wave, SAMPLE_RATE, subtype="PCM_16")
            data = {
                "kind": "public_human_labelled_fixture",
                "prepared_by": FLEURS_PREPARER,
                "source": FLEURS_SOURCE,
                "revision": FLEURS_REVISION,
                "split": "train",
                "utterance_id": name,
                "text": candidates[name],
                "audio": audio.name,
                "sha256": hashlib.sha256(audio.read_bytes()).hexdigest(),
                "source_tsv_sha256": hashlib.sha256(raw_tsv).hexdigest(),
            }
            partial = manifest.with_suffix(".json.part")
            content = json.dumps(data, ensure_ascii=False, indent=2) + "\n"
            partial.write_text(content, encoding="utf-8")
            _validate_prepared(partial, evaluation)
            publish_partial(partial, manifest)
            return manifest
    message = "stream의 앞 64MB에서 fixture를 찾지 못했습니다"
    raise RuntimeError(message)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True, type=Path)
    args = parser.parse_args()
    print(prepare(args.output))


if __name__ == "__main__":
    main()
