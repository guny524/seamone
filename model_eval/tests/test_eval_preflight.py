import json
import math

import pytest

from seamone_research import data
from seamone_research.data import verify_eval_sets
from tests.fl_fixtures import (
    CLIP_SECONDS,
    EVAL_IDS,
    damage_wav,
    use_temporary_places,
    write_eval_audio,
    write_eval_ids,
)

LIMITS = {"zeroth_ko": 2, "fleurs_en": 1}


@pytest.fixture(autouse=True)
def places(monkeypatch, tmp_path):
    use_temporary_places(monkeypatch, tmp_path)


def test_prepared_evaluation_data_passes():
    write_eval_audio()
    verify_eval_sets(LIMITS)


def test_a_new_machine_without_audio_is_told_how_to_prepare_it(tmp_path):
    with pytest.raises(ValueError, match="eval-audio") as error:
        verify_eval_sets(LIMITS)
    assert all(name in str(error.value) for name in LIMITS)
    assert not (tmp_path / "hf").exists()


@pytest.mark.parametrize(
    "change",
    [
        {"revision": "0" * 40},
        {"source": "another/corpus"},
        {"ids": EVAL_IDS["zeroth_ko"][:1]},
        {"ids": EVAL_IDS["zeroth_ko"][:1] * 2},
        {"ids": EVAL_IDS["zeroth_ko"][::-1]},
    ],
)
def test_a_list_that_differs_from_the_pinned_sample_is_refused(change):
    write_eval_audio()
    write_eval_ids(zeroth_ko=change)
    with pytest.raises(ValueError, match="zeroth_ko"):
        verify_eval_sets(LIMITS)


@pytest.mark.parametrize(
    "ids", [EVAL_IDS["zeroth_ko"][::-1], [EVAL_IDS["zeroth_ko"][0], "zeroth-3"]]
)
def test_another_order_or_sample_is_refused_even_when_the_audio_was_prepared_from_it(ids):
    write_eval_ids(zeroth_ko={"ids": ids})
    write_eval_audio(zeroth_ko=ids)
    assert data.cache_is_valid("zeroth_ko", data.EVAL_SETS["zeroth_ko"], ids)
    with pytest.raises(ValueError, match=r"zeroth_ko: .*순서"):
        verify_eval_sets(LIMITS)


@pytest.mark.parametrize(
    "kind", ["all zeros", "no header", "half the samples", "another sample rate"]
)
def test_a_damaged_wav_of_the_same_size_is_refused(kind):
    write_eval_audio()
    wav = data.eval_audio_dir("zeroth_ko") / data._wav_name(EVAL_IDS["zeroth_ko"][1])
    size = wav.stat().st_size
    damage_wav(wav, kind)
    assert wav.stat().st_size == size
    with pytest.raises(ValueError, match=r"zeroth_ko: .*eval-audio"):
        verify_eval_sets(LIMITS)


@pytest.mark.parametrize(
    "change",
    [
        {"reference": "..."},
        {"reference": " "},
        {"reference": ""},
        {"reference": None},
        {"seconds": 0},
        {"seconds": -CLIP_SECONDS},
        {"seconds": math.nan},
        {"seconds": math.inf},
        {"seconds": True},
        {"seconds": str(CLIP_SECONDS)},
        {"seconds": CLIP_SECONDS * 2},
    ],
)
def test_a_reference_that_cannot_be_scored_or_timed_is_refused(change):
    write_eval_audio()
    path = data.eval_audio_dir("zeroth_ko") / "references.json"
    references = json.loads(path.read_text(encoding="utf-8"))
    references[EVAL_IDS["zeroth_ko"][1]] |= change
    path.write_text(json.dumps(references), encoding="utf-8")
    with pytest.raises(ValueError, match=r"zeroth_ko: .*eval-audio"):
        verify_eval_sets(LIMITS)


def test_a_damaged_wav_is_refused():
    write_eval_audio()
    wav = data.eval_audio_dir("zeroth_ko") / data._wav_name(EVAL_IDS["zeroth_ko"][0])
    wav.write_bytes(b"cut")
    with pytest.raises(ValueError, match="zeroth_ko"):
        verify_eval_sets(LIMITS)


@pytest.mark.parametrize("limits", [{}, {"zeroth_ko": 0}, {"zeroth_ko": 3}])
def test_an_empty_or_too_large_evaluation_is_refused(limits):
    write_eval_audio()
    with pytest.raises(ValueError, match="평가"):
        verify_eval_sets(limits)


def test_preparing_only_the_audio_keeps_the_recorded_sample_list(monkeypatch):
    counts = {"count": 2, "candidates": 2, "total_seconds": 0.4}
    write_eval_ids(**dict.fromkeys(EVAL_IDS, counts))
    write_eval_audio()
    recorded = data.EVAL_IDS_PATH.read_bytes()
    monkeypatch.setattr("sys.argv", ["data", "--audio-only"])
    data.main()
    assert data.EVAL_IDS_PATH.read_bytes() == recorded
