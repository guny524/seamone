"""Public pilot splits must not turn listening or diagnostic rows into labels."""

import io
import json
from collections import Counter
from types import SimpleNamespace

import numpy as np
import pyarrow as pa
import pyarrow.parquet as pq
import pytest
import soundfile as sf
import torch

from seamone_research import pilot_cleanup, pilot_data, pilot_fit


def waveform(number=1, *, rate=16000, channels=1):
    with io.BytesIO() as stream:
        sf.write(stream, np.full((rate * 2, channels), number / 100), rate, format="WAV")
        return stream.getvalue()


def test_decode_checks_actual_samples():
    assert pilot_data.decode(waveform()).shape == (32000,)
    assert pilot_data.decode(waveform(0)) is None
    assert pilot_data.decode(waveform(rate=8000)) is None
    assert pilot_data.decode(waveform(channels=2)) is None


def test_unexpected_data_revision_is_not_opened(tmp_path):
    (tmp_path / "ko_train").write_bytes(b"not the reviewed shard")
    with pytest.raises(ValueError, match="revision"):
        pilot_data.checked(tmp_path, "ko_train")


def test_zeroth_balancing_preserves_exclusions_and_held_voices(tmp_path, monkeypatch):
    monkeypatch.setattr(pilot_data, "LISTEN", 1)
    monkeypatch.setattr(pilot_data, "TRAIN", 4)
    monkeypatch.setattr(pilot_data, "VALID", 1)
    speakers = [1, 2, 3, 3, 3, 3, 3, 3, 3, 4, 4]
    examples = [
        {
            "speaker_id": speaker,
            "id": str(i),
            "text": f"발화 {i}",
            "audio": {"bytes": waveform(i + 1)},
        }
        for i, speaker in enumerate(speakers)
    ]
    examples[4]["audio"] = examples[2]["audio"]
    examples[5]["text"] = "발화  2."
    pq.write_table(pa.Table.from_pylist(examples), tmp_path / "zeroth")
    table = pq.ParquetFile(tmp_path / "zeroth")
    rows = list(pilot_data._select(table, "zeroth", set(), {"3"}, spread=True))
    train, valid = pilot_fit.partition(rows)
    assert [r["uid"] for r in train] == ["6", "7", "9", "10"]
    assert [r["speaker"] for r in valid] == [1]
    assert Counter(r["speaker"] for r in train) == {3: 2, 4: 2}
    assert [r["uid"] for r in rows if r["role"] == "listen"] == ["2"]
    with pytest.raises(ValueError, match="incomplete"):
        list(pilot_data._select(table, "zeroth", set(), {"9", "10"}, spread=True))


def test_cleanup_balanced_and_disjoint_even_across_fields(tmp_path, monkeypatch):
    for key in ("clean_train", "clean_valid"):
        rows = [{"transcript_a": "repeat me", "transcript_c": "same"}]
        for i in range(25):
            rows.extend(
                [
                    {"transcript_a": f"{key} uh {i}", "transcript_c": f"{key} {i}"},
                    {"transcript_a": f"{key} stays {i}", "transcript_c": f"{key} stays {i}"},
                ]
            )
        if key == "clean_valid":
            rows.insert(0, {"transcript_a": "SAME!", "transcript_c": "other"})
        pq.write_table(pa.Table.from_pylist(rows), tmp_path / key)
        monkeypatch.setitem(pilot_data.SOURCES[key], "sha256", pilot_data.digest(tmp_path / key))
    examples = pilot_cleanup.rows(tmp_path)
    train, holdout = pilot_fit.partition(examples)
    assert Counter(r["dataset"] for r in train) == {"en_edit": 24, "en_keep": 24}
    assert Counter(r["dataset"] for r in holdout) == {
        "en_edit": 6,
        "en_keep": 6,
        "ko_synthetic": 10,
    }

    def strings(rows):
        return {pilot_data.key_text(r[key]) for r in rows for key in ("raw", "reference")}

    assert strings(train).isdisjoint(strings(holdout))


def test_loss_ignores_prompt_and_padding_but_keeps_answer_end():
    inputs = pilot_cleanup.supervised(
        [{"prompt": [1, 2], "answer": [3, 4]}, {"prompt": [5], "answer": [4]}], 0
    )
    assert inputs["input_ids"].tolist() == [[1, 2, 3, 4], [5, 4, 0, 0]]
    assert inputs["attention_mask"].tolist() == [[1, 1, 1, 1], [1, 1, 0, 0]]
    assert inputs["labels"].tolist() == [[-100, -100, 3, 4], [-100, 4, -100, -100]]


def test_scores_are_paired_and_use_the_total_number_of_reference_characters():
    rows = [
        {"dataset": "ko_valid", "reference": "가 나."},
        {"dataset": "ko_valid", "reference": "100피트"},
    ]
    scores = pilot_fit.score(rows, ["가나", "100비트"], ["가 나.", "백비트"])
    assert scores["ko_valid"] == {
        "n": 2,
        "chars": 7,
        "old_errors": 1,
        "new_errors": 4,
        "old_exact": 0,
        "new_exact": 1,
        "better": 0,
        "worse": 1,
    }
    with pytest.raises(ValueError, match="shorter"):
        pilot_fit.score(rows, ["가"], ["가", "나"])


def test_base_weights_cannot_enter_optimizer():
    task = SimpleNamespace(model=torch.nn.Linear(1, 1))
    with pytest.raises(ValueError, match="LoRA only"):
        pilot_fit.train(task, [{}])


def test_public_test_ids_rejected_before_audio_decode(tmp_path, monkeypatch):
    ids = tmp_path / "ids.json"
    ids.write_text(json.dumps({"sets": {"test": {"ids": ["blocked.wav"]}}}), encoding="utf-8")
    example = {"path": "dir/blocked.wav", "raw_transcription": "금지", "audio": {"bytes": b"bad"}}
    pq.write_table(pa.Table.from_pylist([example]), tmp_path / "ko_train")
    monkeypatch.setitem(
        pilot_data.SOURCES["ko_train"], "sha256", pilot_data.digest(tmp_path / "ko_train")
    )
    with pytest.raises(ValueError, match="incomplete"):
        pilot_data.speech(tmp_path, ids)


def test_prepare_reuses_checked_cache_and_refuses_model_substitution(tmp_path, monkeypatch):
    snapshot = tmp_path / "snapshot"
    snapshot.mkdir()
    weight = snapshot / "model.safetensors"
    weight.write_bytes(b"frozen")
    source = pilot_data.SOURCES["whisper"]
    monkeypatch.setitem(source, "sha256", pilot_data.digest(weight))
    calls = []

    def download(repo, **kwargs):
        calls.append((repo, kwargs["revision"], kwargs["token"]))
        return snapshot

    monkeypatch.setattr(pilot_data, "snapshot_download", download)
    pilot_data.prepare(tmp_path, "whisper")
    pilot_data.prepare(tmp_path, "whisper")
    assert calls == [("openai/whisper-small", source["revision"], False)]
    weight.write_bytes(b"changed")
    with pytest.raises(ValueError, match="revision"):
        pilot_data.prepare(tmp_path, "whisper")
    assert weight.read_bytes() == b"changed"


def test_whisper_keeps_masks_in_the_same_order_as_encoder_outputs():
    task = pilot_fit.Speech.__new__(pilot_fit.Speech)
    seen = {}

    def generate(**kwargs):
        seen.update(kwargs)
        return [[1], [2]]

    task.model = SimpleNamespace(get_base_model=lambda: SimpleNamespace(generate=generate))
    task.proc = SimpleNamespace(batch_decode=lambda ids, **kwargs: ["가", "나"])
    batch = [
        {"encoded": torch.tensor([5]), "mask": torch.tensor([1, 0])},
        {"encoded": torch.tensor([7]), "mask": torch.tensor([1, 1])},
    ]
    assert task.predict(batch) == ["가", "나"]
    assert seen["encoder_outputs"].last_hidden_state.tolist() == [[5], [7]]
    assert seen["attention_mask"].tolist() == [[1, 0], [1, 1]]
