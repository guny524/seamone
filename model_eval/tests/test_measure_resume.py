import json
from dataclasses import replace

import numpy as np
import pytest

from seamone_research import measure
from seamone_research.data import Utterance
from seamone_research.hypotheses import encode_row, read_hypotheses
from seamone_research.models import MODEL_SPECS

SET = "fleurs_ko"


class FakeTranscriber:
    def transcribe(self, audio, language):
        return ["글"] * len(audio)

    def close(self):
        pass


def use_samples(monkeypatch, tmp_path, ids):
    def load_eval_set(set_name, limit=None):
        chosen = ids if limit is None else ids[:limit]
        return [Utterance(i, "정답", tmp_path / f"{i}.wav", 1.0) for i in chosen]

    monkeypatch.setattr(measure, "load_eval_set", load_eval_set)
    monkeypatch.setattr(measure, "load_eval_ids", lambda: {"sets": {SET: {"ids": ids}}})
    monkeypatch.setattr(
        measure, "hypothesis_path", lambda model, name: tmp_path / "hyp" / f"{name}.jsonl"
    )
    monkeypatch.setattr(measure, "read_audio", lambda utterance: np.zeros(160, dtype=np.float32))
    monkeypatch.setattr(measure, "device_allocated_mib", lambda device: 0.0)
    monkeypatch.setattr(measure, "peak_process_mib", lambda: 0.0)


def run(limit):
    spec = MODEL_SPECS["whisper-small"]
    return measure.measure_set(
        "whisper-small", SET, FakeTranscriber(), spec, limit, "mps", "float16"
    )


def hypothesis_ids(tmp_path):
    return [row["id"] for row in read_hypotheses(tmp_path / "hyp" / f"{SET}.jsonl")]


def test_resuming_with_a_larger_n_is_allowed_and_keeps_the_sample_order(monkeypatch, tmp_path):
    ids = ["a", "b", "c", "d"]
    use_samples(monkeypatch, tmp_path, ids)
    run(2)
    run(4)
    assert hypothesis_ids(tmp_path) == ids


def test_the_same_sample_resumes_and_has_nothing_more_to_do(monkeypatch, tmp_path):
    use_samples(monkeypatch, tmp_path, ["a", "b"])
    assert run(2) is not None
    assert run(2) is None


def test_a_reordered_sample_list_refuses_to_resume_and_writes_nothing(monkeypatch, tmp_path):
    use_samples(monkeypatch, tmp_path, ["a", "b"])
    run(1)
    use_samples(monkeypatch, tmp_path, ["b", "a"])
    with pytest.raises(ValueError, match="ids_sha256"):
        run(2)
    assert hypothesis_ids(tmp_path) == ["a"]


def test_hypotheses_outside_the_current_front_refuse_to_resume_even_with_a_matching_config(
    monkeypatch, tmp_path
):
    use_samples(monkeypatch, tmp_path, ["a", "b", "c"])
    run(1)
    path = tmp_path / "hyp" / f"{SET}.jsonl"
    path.write_text(encode_row("z", "정답", "글", 1.0), encoding="utf-8")
    with pytest.raises(ValueError, match="앞부분과 다르다"):
        run(3)


def test_a_truncated_config_without_hypotheses_does_not_block_a_restart(monkeypatch, tmp_path):
    use_samples(monkeypatch, tmp_path, ["a", "b"])
    config_path = tmp_path / "hyp" / f"{SET}.config.json"
    config_path.parent.mkdir(parents=True)
    config_path.write_text('{"model": "whisper-sm', encoding="utf-8")
    assert run(2) is not None
    assert json.loads(config_path.read_text(encoding="utf-8"))["set"] == SET
    assert hypothesis_ids(tmp_path) == ["a", "b"]


@pytest.mark.parametrize(
    "bad_response",
    [["wrong"], ["wrong", "wrong", "extra"], ["wrong", None], "ab", ["wrong", 17]],
)
def test_invalid_batch_does_not_publish_any_of_its_rows(monkeypatch, tmp_path, bad_response):
    ids = ["a", "b", "c", "d"]
    use_samples(monkeypatch, tmp_path, ids)
    spec = replace(MODEL_SPECS["whisper-small"], batch_size=2)
    transcriber = FakeTranscriber()
    responses = iter([["first", ""], bad_response])
    monkeypatch.setattr(transcriber, "transcribe", lambda audio, language: next(responses))
    with pytest.raises(ValueError):
        measure.measure_set("whisper-small", SET, transcriber, spec, 4, "mps", "float16")
    path = tmp_path / "hyp" / f"{SET}.jsonl"
    assert hypothesis_ids(tmp_path) == ["a", "b"]
    assert [row["hyp"] for row in read_hypotheses(path)] == ["first", ""]
    result = measure.measure_set("whisper-small", SET, FakeTranscriber(), spec, 4, "mps", "float16")
    assert result["n"] == len(ids) - spec.batch_size
    assert hypothesis_ids(tmp_path) == ids


def test_valid_complete_batches_include_empty_transcripts(monkeypatch, tmp_path):
    ids = ["a", "b", "c"]
    use_samples(monkeypatch, tmp_path, ids)
    spec = replace(MODEL_SPECS["whisper-small"], batch_size=2)
    transcriber = FakeTranscriber()
    responses = iter([["one", ""], ["three"]])
    monkeypatch.setattr(transcriber, "transcribe", lambda audio, language: next(responses))
    result = measure.measure_set("whisper-small", SET, transcriber, spec, 3, "mps", "float16")
    assert result["n"] == len(ids)
    path = tmp_path / "hyp" / f"{SET}.jsonl"
    assert [row["hyp"] for row in read_hypotheses(path)] == ["one", "", "three"]
    assert hypothesis_ids(tmp_path) == ids
