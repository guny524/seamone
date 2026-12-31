import hashlib
import io
import json
import tarfile

import numpy as np
import pytest
import soundfile

from seamone_research import data, paths, training_fixture, verified_step
from seamone_research.verified_step import MAX_TEXT_BYTES
from tests.fl_fixtures import EVAL_IDS, use_temporary_places

RATE = 16_000
LIMIT = RATE * 12


def wav(frames, rate=RATE, channels=1):
    data = io.BytesIO()
    samples = np.zeros((frames, channels), dtype="float32")
    if frames:
        samples[-1] = 0.25
    soundfile.write(data, samples, rate, format="WAV", subtype="PCM_16")
    return data.getvalue()


def train_archive(monkeypatch, tmp_path, entries, *, labels=None):
    monkeypatch.setitem(EVAL_IDS, "fleurs_ko", ["held-out.wav", "other-held-out.wav"])
    use_temporary_places(monkeypatch, tmp_path)
    monkeypatch.setattr(training_fixture, "EVAL_IDS_PATH", data.EVAL_IDS_PATH)
    rows = []
    stream = io.BytesIO()
    with tarfile.open(fileobj=stream, mode="w:gz") as archive:
        for name, count, payload in entries:
            text = (labels or {}).get(name, f"{name} 사람 정답")
            rows.append(f"id\t{name}\t{text}\ttext\twords\t{count}\tF\n")
            member = tarfile.TarInfo(f"train/{name}")
            member.size = len(payload)
            archive.addfile(member, io.BytesIO(payload))
    responses = {
        f"{training_fixture.BASE_URL}/train.tsv": "".join(rows).encode(),
        f"{training_fixture.BASE_URL}/audio/train.tar.gz": stream.getvalue(),
    }

    def download(url, *, timeout):
        return io.BytesIO(responses.pop(url))

    monkeypatch.setattr(training_fixture, "urlopen", download)
    return tmp_path / "prepared"


def test_prepare_skips_unusable_members_and_reuses_exact_limit(monkeypatch, tmp_path):
    output = train_archive(
        monkeypatch,
        tmp_path,
        [
            ("held-out.wav", 1, wav(1)),
            ("zero-count.wav", 0, wav(1)),
            ("bad-count.wav", LIMIT + 1, wav(1)),
            ("unreadable.wav", 1, b"not audio"),
            ("empty.wav", 1, wav(0)),
            ("long.wav", 1, wav(LIMIT + 1)),
            ("stereo.wav", 1, wav(1, channels=2)),
            ("wrong-rate.wav", 1, wav(1, rate=8_000)),
            ("valid.wav", LIMIT, wav(LIMIT)),
        ],
    )
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    assert data["utterance_id"] == "valid.wav"
    assert data["text"] == "valid.wav 사람 정답"
    assert soundfile.info(output / "fixture.wav").frames == LIMIT
    assert training_fixture.prepare(output) == manifest


def test_invalid_labels_are_skipped_before_publishing(monkeypatch, tmp_path):
    exact = "한" * (MAX_TEXT_BYTES // 3) + "ab"
    assert len(exact.encode()) == MAX_TEXT_BYTES
    output = train_archive(
        monkeypatch,
        tmp_path,
        [("blank.wav", 1, wav(1)), ("long.wav", 1, wav(1)), ("ok.wav", 2, wav(2))],
        labels={"blank.wav": "  ", "long.wav": exact + "c", "ok.wav": exact},
    )
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    assert data["utterance_id"] == "ok.wav"
    assert data["text"] == exact
    samples, _ = soundfile.read(output / "fixture.wav")
    np.testing.assert_array_equal(samples, [0.0, 0.25])


@pytest.mark.parametrize("field", ["source", "revision"])
def test_cached_fixture_requires_the_pinned_dataset(monkeypatch, tmp_path, field):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    data[field] = "unrelated"
    manifest.write_text(json.dumps(data))
    with pytest.raises(ValueError, match="FLEURS"):
        training_fixture.prepare(output)
    assert json.loads(manifest.read_text()) == data


@pytest.mark.parametrize("fields", [("source",), ("revision",), ("source", "revision")])
@pytest.mark.parametrize("default_location", [True, False])
def test_verified_step_rechecks_origin_before_model_access(
    monkeypatch, tmp_path, fields, default_location
):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path)
    if default_location:
        output = tmp_path / "training-fixture"
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    for field in fields:
        data[field] = "unrelated"
    if default_location:
        del data["source_tsv_sha256"]
    manifest.write_text(json.dumps(data))
    proof = tmp_path / "proof"
    monkeypatch.setattr(verified_step, "EVAL_IDS_PATH", training_fixture.EVAL_IDS_PATH)
    monkeypatch.setattr(verified_step, "snapshot_download", fail_model_access)
    with pytest.raises(ValueError, match="FLEURS"):
        verified_step.run(manifest, proof, "cpu")
    assert not proof.exists()


def fail_model_access(*args, **kwargs):
    pytest.fail("잘못된 표본으로 모델에 접근했습니다")


@pytest.mark.parametrize("field", ["source", "revision"])
def test_relocated_fixture_without_tsv_hash_still_checks_fleurs_identity(
    monkeypatch, tmp_path, field
):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    del data["source_tsv_sha256"]
    data.pop("prepared_by", None)
    data[field] = "unrelated"
    manifest.write_text(json.dumps(data))
    with pytest.raises(ValueError, match="FLEURS"):
        verified_step.load_fixture(manifest, {"sets": {}})


@pytest.mark.parametrize("kind", ["prepared", "custom", "other-tsv", "other-default"])
def test_verified_step_accepts_pinned_and_custom_inputs(monkeypatch, tmp_path, kind):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path)
    if kind == "other-default":
        output = tmp_path / "training-fixture"
    manifest = training_fixture.prepare(output)
    if kind != "prepared":
        data = json.loads(manifest.read_text())
        data.pop("prepared_by", None)
        if kind != "other-tsv":
            del data["source_tsv_sha256"]
        payload = wav(RATE * 30)
        (output / data["audio"]).write_bytes(payload)
        data.update(
            source="test-corpus", revision="fixed", sha256=hashlib.sha256(payload).hexdigest()
        )
        manifest.write_text(json.dumps(data))

    def stop_before_model(*args, **kwargs):
        assert kwargs["local_files_only"]
        raise FileNotFoundError("모델 읽기 직전에 중단")

    monkeypatch.setattr(verified_step, "EVAL_IDS_PATH", training_fixture.EVAL_IDS_PATH)
    monkeypatch.setattr(verified_step, "snapshot_download", stop_before_model)
    with pytest.raises(FileNotFoundError, match="모델 읽기 직전"):
        verified_step.run(manifest, tmp_path / "proof", "cpu")


@pytest.mark.parametrize("matching_digest", [True, False])
def test_cache_errors_preserve_unreadable_audio(monkeypatch, tmp_path, matching_digest):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    audio = output / data["audio"]
    payload = b"not a wav"
    audio.write_bytes(payload)
    if matching_digest:
        data["sha256"] = hashlib.sha256(payload).hexdigest()
        manifest.write_text(json.dumps(data))
    with pytest.raises(ValueError, match="12초" if matching_digest else "SHA-256"):
        training_fixture.prepare(output)
    assert json.loads(manifest.read_text()) == data
    assert audio.read_bytes() == payload


def test_missing_audio_does_not_replace_the_manifest(monkeypatch, tmp_path):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    data["audio"] = "missing.wav"
    manifest.write_text(json.dumps(data))
    with pytest.raises(FileNotFoundError):
        training_fixture.prepare(output)
    assert json.loads(manifest.read_text()) == data


def test_interrupted_publication_can_be_retried(monkeypatch, tmp_path):
    entries = [("valid.wav", 1, wav(1))]
    output = train_archive(monkeypatch, tmp_path, entries)

    def interrupt(partial, manifest):
        assert not manifest.exists()
        assert json.loads(partial.read_text())["utterance_id"] == "valid.wav"
        raise InterruptedError

    with monkeypatch.context() as patch:
        patch.setattr(training_fixture, "publish_partial", interrupt)
        with pytest.raises(InterruptedError):
            training_fixture.prepare(output)
    assert not (output / "fixture.json").exists()
    train_archive(monkeypatch, tmp_path, entries)
    assert training_fixture.prepare(output).is_file()
    assert not (output / "fixture.json.part").exists()


@pytest.mark.parametrize("frames", [0, LIMIT + 1])
def test_bad_duration_never_publishes_a_fixture(monkeypatch, tmp_path, frames):
    output = train_archive(monkeypatch, tmp_path, [("bad.wav", 1, wav(frames))])
    with pytest.raises(RuntimeError, match="fixture"):
        training_fixture.prepare(output)
    assert not list(output.iterdir())


@pytest.mark.parametrize(
    ("frames", "rate", "channels"),
    [(0, RATE, 1), (LIMIT + 1, RATE, 1), (1, RATE, 2), (1, 8_000, 1)],
)
def test_cache_with_matching_digest_still_needs_valid_audio(
    monkeypatch, tmp_path, frames, rate, channels
):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    data = json.loads(manifest.read_text())
    payload = wav(frames, rate, channels)
    audio = output / data["audio"]
    audio.write_bytes(payload)
    data["sha256"] = hashlib.sha256(payload).hexdigest()
    manifest.write_text(json.dumps(data))
    with pytest.raises(ValueError, match="12초"):
        training_fixture.prepare(output)
    assert json.loads(manifest.read_text()) == data
    assert audio.read_bytes() == payload
