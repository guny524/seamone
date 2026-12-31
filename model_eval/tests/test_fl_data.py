import json

import pytest

from seamone_research import data, fl_data
from seamone_research.fl_data import FlCandidate, load_clients, prepare_clients, select_clients
from seamone_research.paths import hf_home
from tests.fl_fixtures import (
    TEST_SPEAKER,
    damage_wav,
    serve_synthetic_corpus,
    use_temporary_places,
)

DEVICES, UTTS = 3, 2


def make_candidates() -> list[FlCandidate]:
    candidates = []
    for speaker in range(1, 6):
        candidates += [
            FlCandidate(f"{speaker}-{k}", speaker, f"문장 {speaker} {k}", 5.0) for k in range(10)
        ]
    candidates += [FlCandidate(f"6-{k}", 6, "문장", 5.0) for k in range(2)]
    candidates += [FlCandidate(f"7-{k}", 7, "문장", 5.0) for k in range(10)]
    return candidates


def test_picks_requested_number_of_speakers_and_utterances():
    chosen = select_clients(make_candidates(), DEVICES, UTTS)
    assert len(chosen) == DEVICES
    for speaker, ids in chosen.items():
        assert len(ids) == UTTS
        assert all(i.startswith(f"{speaker}-") for i in ids)


def test_speakers_with_too_few_utterances_are_not_picked():
    chosen = select_clients(make_candidates(), 6, 5)
    assert set(chosen) == {1, 2, 3, 4, 5, 7}


def test_excluded_speakers_are_not_picked():
    chosen = select_clients(make_candidates(), 3, 5, excluded_speakers={1, 2, 3})
    assert set(chosen) == {4, 5, 7}


def test_selection_is_deterministic_and_depends_on_seed():
    first = select_clients(make_candidates(), 3, 4, seed=1)
    assert first == select_clients(make_candidates(), 3, 4, seed=1)
    assert first != select_clients(make_candidates(), 3, 4, seed=2)


def test_too_long_and_empty_utterances_are_skipped():
    lengths = [31.0, 31.0, 5.0, 5.0, 5.0]
    candidates = [FlCandidate(f"1-{k}", 1, "문장", s) for k, s in enumerate(lengths)]
    candidates += [FlCandidate("1-9", 1, "...", 5.0)]
    chosen = select_clients(candidates, 1, 3)
    assert sorted(chosen[1]) == ["1-2", "1-3", "1-4"]


def test_not_enough_speakers_is_an_error():
    with pytest.raises(ValueError, match="뽑을 수 없다"):
        select_clients(make_candidates(), 9, 5)


@pytest.fixture
def corpus(monkeypatch, tmp_path):
    use_temporary_places(monkeypatch, tmp_path)
    serve_synthetic_corpus(monkeypatch)


def forbid_downloads(monkeypatch):
    def download(*args, **kwargs):
        pytest.fail("준비된 기기 데이터가 있는데 다시 내려받는다")

    monkeypatch.setattr(fl_data, "hf_hub_download", download)


def change_ids_file(**changes):
    info = json.loads(fl_data.FL_IDS_PATH.read_text(encoding="utf-8")) | changes
    fl_data.FL_IDS_PATH.write_text(json.dumps(info), encoding="utf-8")


def test_preparing_devices_removes_only_its_own_raw_cache(corpus):
    neighbours = [
        hf_home() / "hub" / "datasets--kresnik--zeroth_korean" / "train-shard",
        data.raw_cache_dir("zeroth_ko") / "test-shard",
        data.eval_audio_dir("zeroth_ko") / "kept.wav",
    ]
    for path in neighbours:
        path.parent.mkdir(parents=True)
        path.write_bytes(b"keep")
    prepare_clients(DEVICES, UTTS)
    assert not data.raw_cache_dir(fl_data.RAW_CACHE).exists()
    assert [p.read_bytes() for p in neighbours] == [b"keep"] * len(neighbours)


def test_prepared_devices_load_with_their_own_speaker_and_audio(corpus):
    prepare_clients(DEVICES, UTTS)
    clients = load_clients(DEVICES, UTTS)
    assert len({c.speaker for c in clients}) == DEVICES
    assert TEST_SPEAKER not in {c.speaker for c in clients}
    for client in clients:
        assert len(client.utterances) == UTTS
        for utterance in client.utterances:
            assert utterance.id.startswith(f"{client.speaker}-")
            assert utterance.reference == f"문장 {utterance.id.replace('-', ' ')}"
            assert len(data.read_audio(utterance)) == int(data.SAMPLE_RATE * utterance.seconds)


def test_prepared_devices_are_not_downloaded_again(corpus, monkeypatch):
    prepare_clients(DEVICES, UTTS)
    forbid_downloads(monkeypatch)
    assert prepare_clients(DEVICES, UTTS) is None


def test_devices_are_prepared_again_when_the_audio_is_gone_from_a_new_machine(
    corpus, monkeypatch, tmp_path
):
    prepare_clients(DEVICES, UTTS)
    recorded = fl_data.FL_IDS_PATH.read_bytes()
    monkeypatch.setenv("HF_HOME", str(tmp_path / "another-machine"))
    prepare_clients(DEVICES, UTTS)
    assert len(load_clients(DEVICES, UTTS)) == DEVICES
    assert fl_data.FL_IDS_PATH.read_bytes() == recorded


@pytest.mark.parametrize(("devices", "utts"), [(DEVICES + 1, UTTS), (DEVICES, UTTS + 1), (1, UTTS)])
def test_a_different_scale_is_refused_instead_of_training_on_what_exists(corpus, devices, utts):
    prepare_clients(DEVICES, UTTS)
    with pytest.raises(ValueError, match="fl-data"):
        load_clients(devices, utts)


@pytest.mark.parametrize(
    "changes",
    [
        {"revision": "0" * 40},
        {"train_file": "data/train-00001-of-00006.parquet"},
        {"test_speakers": [1, 2, 3, 4]},
    ],
)
def test_devices_from_another_source_or_with_a_test_speaker_are_refused(corpus, changes):
    prepare_clients(DEVICES, UTTS)
    change_ids_file(**changes)
    with pytest.raises(ValueError, match="fl-data"):
        load_clients(DEVICES, UTTS)


def test_an_evaluation_utterance_among_the_devices_is_refused(corpus, monkeypatch):
    prepare_clients(DEVICES, UTTS)
    trained = load_clients(DEVICES, UTTS)[0].utterances[0].id
    monkeypatch.setattr(
        fl_data, "load_eval_ids", lambda: {"sets": {"zeroth_ko": {"ids": [trained]}}}
    )
    with pytest.raises(ValueError, match="시험 세트"):
        load_clients(DEVICES, UTTS)


@pytest.mark.parametrize("name", ["references.json", "manifest.json", "wav"])
def test_damaged_device_audio_is_refused(corpus, name):
    prepare_clients(DEVICES, UTTS)
    wav = load_clients(DEVICES, UTTS)[0].utterances[0].audio_path
    path = wav if name == "wav" else fl_data.fl_audio_dir() / name
    path.write_bytes(path.read_bytes()[:20])
    with pytest.raises(ValueError, match="fl-data"):
        load_clients(DEVICES, UTTS)


def test_a_device_wav_of_the_same_size_that_cannot_be_read_is_refused(corpus):
    prepare_clients(DEVICES, UTTS)
    damage_wav(load_clients(DEVICES, UTTS)[0].utterances[0].audio_path, "no header")
    with pytest.raises(ValueError, match="fl-data"):
        load_clients(DEVICES, UTTS)


def test_the_recorded_device_list_matches_the_default_scale_and_the_pinned_corpus(
    monkeypatch, tmp_path
):
    """git 에 둔 목록이 맞으면 새 환경에서 모자란 것은 음성뿐이다."""
    monkeypatch.setenv("HF_HOME", str(tmp_path))
    problem = fl_data.clients_problem(fl_data.DEVICES, fl_data.UTTS_PER_DEVICE)
    assert problem is not None
    assert str(fl_data.fl_audio_dir()) in problem
