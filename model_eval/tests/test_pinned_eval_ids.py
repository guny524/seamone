import json

import pytest

from seamone_research import data, training_fixture, verified_step
from tests.test_training_fixture import train_archive, wav

SET = "fleurs_ko"
PINNED_COUNT = 500


def alter(document, damage):
    sets = document["sets"]
    entry = sets[SET]
    if damage == "missing set":
        del sets[SET]
    elif damage == "extra set":
        sets["extra"] = entry
    elif damage == "same-count replacement":
        entry["ids"][0] = "different.wav"
    elif damage == "order":
        entry["ids"].reverse()
    elif damage == "duplicate":
        entry["ids"][0] = entry["ids"][1]
    elif damage == "nonstring":
        entry["ids"][0] = 5
    elif damage == "newline":
        entry["ids"][0] += "\n"
    elif damage == "count":
        entry["count"] += 1
    elif damage in {"split", "language", "revision"}:
        entry[damage] = "other"
    elif damage == "shape":
        sets[SET] = []
    else:
        raise AssertionError(damage)


@pytest.mark.parametrize(
    "damage",
    [
        "missing set",
        "extra set",
        "same-count replacement",
        "order",
        "duplicate",
        "nonstring",
        "newline",
        "count",
        "split",
        "language",
        "revision",
        "shape",
    ],
)
def test_changed_pinned_manifest_is_not_admitted(monkeypatch, tmp_path, damage):
    document = data.load_eval_ids()
    alter(document, damage)
    path = tmp_path / "eval_ids.json"
    path.write_text(json.dumps(document))
    monkeypatch.setattr(data, "EVAL_IDS_PATH", path)
    with pytest.raises(ValueError, match=r"eval_ids\.json"):
        data.load_eval_ids()


def test_duplicate_json_member_does_not_choose_the_last_value(monkeypatch, tmp_path):
    document = data.load_eval_ids()
    entry = document["sets"][SET]
    text = json.dumps(document).replace(
        f'"{SET}": {json.dumps(entry)}', f'"{SET}": {{}}, "{SET}": {json.dumps(entry)}'
    )
    path = tmp_path / "eval_ids.json"
    path.write_text(text)
    monkeypatch.setattr(data, "EVAL_IDS_PATH", path)
    with pytest.raises(ValueError, match=r"eval_ids\.json"):
        data.load_eval_ids()


def test_real_pinned_manifest_keeps_all_ids():
    expected = json.loads(data.EVAL_IDS_PATH.read_text())
    actual = data.load_eval_ids()
    assert actual == expected
    assert sum(len(entry["ids"]) for entry in actual["sets"].values()) == PINNED_COUNT


@pytest.mark.parametrize("damage", ["missing set", "same-count replacement", "order"])
@pytest.mark.parametrize("consumer", ["prepare", "verified"])
def test_cached_training_and_verified_step_admit_same_pinned_manifest(
    monkeypatch, tmp_path, damage, consumer
):
    output = train_archive(monkeypatch, tmp_path, [("valid.wav", 1, wav(1))])
    manifest = training_fixture.prepare(output)
    saved = manifest.read_bytes()
    audio = (output / "fixture.wav").read_bytes()
    document = json.loads(data.EVAL_IDS_PATH.read_text())
    alter(document, damage)
    data.EVAL_IDS_PATH.write_text(json.dumps(document))
    monkeypatch.setattr(verified_step, "EVAL_IDS_PATH", data.EVAL_IDS_PATH)

    def forbid_access(*args, **kwargs):
        pytest.fail("invalid exclusion file reached model or download")

    monkeypatch.setattr(training_fixture, "urlopen", forbid_access)
    monkeypatch.setattr(verified_step, "snapshot_download", forbid_access)
    with pytest.raises(ValueError, match=r"eval_ids\.json"):
        if consumer == "prepare":
            training_fixture.prepare(output)
        else:
            verified_step.run(manifest, tmp_path / "proof", "cpu")
    assert manifest.read_bytes() == saved
    assert (output / "fixture.wav").read_bytes() == audio
    assert not (tmp_path / "proof").exists()
