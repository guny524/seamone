"""FL 모의실험 시험의 입력: 짧은 합성 음성, 합성 parquet, 무작위 가중치의 작은 Whisper."""

import dataclasses
import io
import json
from pathlib import Path

import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq
import soundfile
import torch
from transformers import (
    GenerationConfig,
    WhisperConfig,
    WhisperFeatureExtractor,
    WhisperForConditionalGeneration,
    WhisperProcessor,
    WhisperTokenizer,
)
from transformers.models.whisper.tokenization_whisper import LANGUAGES, bytes_to_unicode

from seamone_research import data, fl_data, paths
from seamone_research.data import EVAL_SETS, SAMPLE_RATE, ids_fingerprint

EVAL_IDS = {
    "fleurs_ko": ["ko-1.wav", "ko-2.wav"],
    "fleurs_en": ["en-1.wav", "en-2.wav"],
    "zeroth_ko": ["zeroth-1", "zeroth-2"],
}
TEST_SPEAKER = 900
CLIP_SECONDS = 0.2


def wav_bytes(seed: int, seconds: float = CLIP_SECONDS) -> bytes:
    noise = np.random.default_rng(seed).standard_normal(int(SAMPLE_RATE * seconds))
    buffer = io.BytesIO()
    soundfile.write(buffer, noise.astype(np.float32) * 0.1, SAMPLE_RATE, format="WAV")
    return buffer.getvalue()


def use_temporary_places(monkeypatch, tmp_path: Path) -> None:
    """cache, 결과, id 목록의 자리를 모두 tmp_path 안으로 옮기고 평가 세트를 두 발화로 줄인다."""
    monkeypatch.setenv("HF_HOME", str(tmp_path / "hf"))
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path / "run")
    monkeypatch.setattr(data, "EVAL_IDS_PATH", tmp_path / "eval_ids.json")
    monkeypatch.setattr(fl_data, "FL_IDS_PATH", tmp_path / "fl_client_ids.json")
    for name, ids in EVAL_IDS.items():
        small = dataclasses.replace(
            EVAL_SETS[name], count=len(ids), ids_sha256=ids_fingerprint(ids)
        )
        monkeypatch.setitem(EVAL_SETS, name, small)
    write_eval_ids()


def write_eval_ids(**changes: dict) -> None:
    sets = {
        name: {
            "source": EVAL_SETS[name].repo_id,
            "revision": EVAL_SETS[name].revision,
            "language": EVAL_SETS[name].language,
            "split": "test",
            "count": len(ids),
            "ids": ids,
        }
        | changes.get(name, {})
        for name, ids in EVAL_IDS.items()
    }
    data.EVAL_IDS_PATH.write_text(json.dumps({"sets": sets}), encoding="utf-8")


def write_eval_audio(**changed_ids: list[str]) -> None:
    """세트마다 음성과 정답, manifest 를 만든다, changed_ids 로 준 세트는 그 id 와 순서로 만든다."""
    for name, ids in (EVAL_IDS | changed_ids).items():
        out_dir = paths.eval_audio_dir(name)
        out_dir.mkdir(parents=True)
        for seed, utterance_id in enumerate(ids):
            (out_dir / data._wav_name(utterance_id)).write_bytes(wav_bytes(seed))
        references = {i: {"reference": "가나다", "seconds": CLIP_SECONDS} for i in ids}
        (out_dir / "references.json").write_text(json.dumps(references), encoding="utf-8")
        manifest = data.manifest_for(EVAL_SETS[name], ids, data.wav_sizes_of(name, ids))
        (out_dir / "manifest.json").write_text(json.dumps(manifest), encoding="utf-8")


def damage_wav(path: Path, kind: str) -> None:
    """파일 크기를 그대로 두고 WAV 머리(44바이트)나 전체를 망가뜨린다."""
    content = bytearray(path.read_bytes())
    if kind == "all zeros":
        content[:] = bytes(len(content))
    elif kind == "no header":
        content[:44] = b"x" * 44
    elif kind == "half the samples":
        content[40:44] = ((len(content) - 44) // 2).to_bytes(4, "little")
    elif kind == "another sample rate":
        content[24:28] = (SAMPLE_RATE // 2).to_bytes(4, "little")
    else:
        raise ValueError(kind)
    path.write_bytes(content)


def serve_synthetic_corpus(monkeypatch, speakers: range = range(1, 5), utts: int = 4) -> None:
    """Zeroth-Korean 내려받기를 같은 열의 합성 parquet 으로 바꾼다."""
    rows = {
        fl_data.TRAIN_FILE: [(s, k) for s in (*speakers, TEST_SPEAKER) for k in range(utts)],
        fl_data.SOURCE.split_file: [(TEST_SPEAKER, k) for k in range(utts)],
    }

    def download(repo_id: str, filename: str, *, cache_dir: Path, **_: str) -> str:
        path = Path(cache_dir) / Path(filename).name
        path.parent.mkdir(parents=True, exist_ok=True)
        pairs = rows[filename]
        table = {
            "id": [f"{s}-{k}" for s, k in pairs],
            "speaker_id": [s for s, _ in pairs],
            "text": [f"문장 {s} {k}" for s, k in pairs],
            "audio": [{"bytes": wav_bytes(s * 10 + k), "path": f"{s}-{k}.wav"} for s, k in pairs],
        }
        pq.write_table(pa.table(table), path)
        return str(path)

    monkeypatch.setattr(fl_data, "hf_hub_download", download)


def save_tiny_whisper(out_dir: Path) -> None:
    """whisper-small 과 같은 짜임에 글자 256개와 특수 토큰만 아는, 학습하지 않은 모델을 저장한다."""
    out_dir.mkdir(parents=True)
    languages = {f"<|{code}|>" for code in LANGUAGES}
    names = [
        "<|endoftext|>",
        "<|startoftranscript|>",
        *(f"<|{code}|>" for code in LANGUAGES),
        "<|translate|>",
        "<|transcribe|>",
        "<|startoflm|>",
        "<|startofprev|>",
        "<|nospeech|>",
        "<|notimestamps|>",
    ]
    vocabulary = {
        token: index for index, token in enumerate([*bytes_to_unicode().values(), *names])
    }
    (out_dir / "vocab.json").write_text(json.dumps(vocabulary), encoding="utf-8")
    (out_dir / "merges.txt").write_text("#version: 0.2\n", encoding="utf-8")
    end = vocabulary["<|endoftext|>"]
    special_ids = {
        "bos_token_id": end,
        "eos_token_id": end,
        "pad_token_id": end,
        "decoder_start_token_id": vocabulary["<|startoftranscript|>"],
    }
    tokenizer = WhisperTokenizer(
        str(out_dir / "vocab.json"),
        str(out_dir / "merges.txt"),
        additional_special_tokens=names[1:],
        pad_token="<|endoftext|>",
    )
    torch.manual_seed(0)
    model = WhisperForConditionalGeneration(
        WhisperConfig(
            vocab_size=len(vocabulary),
            d_model=16,
            encoder_layers=1,
            decoder_layers=1,
            encoder_attention_heads=2,
            decoder_attention_heads=2,
            encoder_ffn_dim=16,
            decoder_ffn_dim=16,
            suppress_tokens=None,
            begin_suppress_tokens=None,
            **special_ids,
        )
    )
    model.generation_config = GenerationConfig(
        is_multilingual=True,
        lang_to_id={token: vocabulary[token] for token in languages},
        task_to_id={name: vocabulary[f"<|{name}|>"] for name in ("transcribe", "translate")},
        no_timestamps_token_id=vocabulary["<|notimestamps|>"],
        max_length=448,
        **special_ids,
    )
    model.save_pretrained(out_dir)
    WhisperProcessor(WhisperFeatureExtractor(), tokenizer).save_pretrained(out_dir)
