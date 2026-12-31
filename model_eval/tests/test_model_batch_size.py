from dataclasses import replace

import pytest

from seamone_research import measure
from seamone_research.models import MODEL_SPECS
from tests.test_measure_resume import SET, FakeTranscriber, hypothesis_ids, use_samples


@pytest.mark.parametrize("size", [-1, 0, True, False, 1.5, "2"])
def test_invalid_spec_never_reaches_evaluation_or_publication(monkeypatch, tmp_path, size):
    use_samples(monkeypatch, tmp_path, ["a", "b", "c"])
    observed = []

    original = measure.load_eval_set

    def visit(*args):
        observed.append(args)
        return original(*args)

    monkeypatch.setattr(measure, "load_eval_set", visit)
    with pytest.raises(ValueError, match="batch_size"):
        spec = replace(MODEL_SPECS["whisper-small"], batch_size=size)
        measure.measure_set("whisper-small", SET, FakeTranscriber(), spec, 3, "cpu", "float32")
    assert observed == []
    assert not (tmp_path / "hyp").exists()


def test_positive_batch_size_measures_every_sample_including_remainder(monkeypatch, tmp_path):
    ids = ["a", "b", "c"]
    use_samples(monkeypatch, tmp_path, ids)
    sizes = []

    class TrackingTranscriber(FakeTranscriber):
        def transcribe(self, audio, language):
            sizes.append(len(audio))
            return super().transcribe(audio, language)

    spec = replace(MODEL_SPECS["whisper-small"], batch_size=2)
    record = measure.measure_set(
        "whisper-small", SET, TrackingTranscriber(), spec, 3, "cpu", "float32"
    )
    assert record["n"] == len(ids)
    assert sizes == [2, 1]
    assert hypothesis_ids(tmp_path) == ids
