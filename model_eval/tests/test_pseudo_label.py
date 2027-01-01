import json

import numpy as np
import pytest

from seamone_research import paths, pseudo_label
from seamone_research.data import Utterance
from seamone_research.paths import teacher_labels_path
from seamone_research.pseudo_label import (
    Labeled,
    label_with_teacher,
    load_teacher_labels,
    mean_token_probability,
    select_reliable,
)

TEACHER, OTHER_TEACHER = "whisper-large-v3-turbo", "whisper-large-v3"


def test_threshold_keeps_items_at_or_above():
    items = [Labeled("a", "안녕", 0.95), Labeled("b", "안녕", 0.9), Labeled("c", "안녕", 0.89)]
    assert [i.id for i in select_reliable(items, 0.9)] == ["a", "b"]


def test_empty_or_punctuation_only_text_is_dropped_even_when_sure():
    items = [Labeled("a", "", 1.0), Labeled("b", "  ", 1.0), Labeled("c", "...", 1.0)]
    assert select_reliable(items, 0.5) == []


def test_order_is_kept():
    items = [Labeled("x", "가", 0.99), Labeled("y", "나", 0.2), Labeled("z", "다", 0.91)]
    assert [i.id for i in select_reliable(items, 0.9)] == ["x", "z"]


def test_nothing_passes_a_threshold_above_every_confidence():
    assert select_reliable([Labeled("a", "가", 0.97)], 0.99) == []


def test_default_threshold_is_point_nine():
    kept = select_reliable([Labeled("a", "가", 0.9), Labeled("b", "나", 0.8999)])
    assert [i.id for i in kept] == ["a"]


def test_mean_token_probability():
    middle = 0.75
    assert mean_token_probability([0.5, 1.0]) == middle
    assert mean_token_probability([]) == 0.0


class FakeTeacher:
    """부를 때마다 다음 글을 달고, 글이 떨어지면 끊긴 실행처럼 예외를 낸다."""

    def __init__(self, texts):
        self.texts = iter(texts)

    def transcribe(self, waves, language):
        batch = [next(self.texts, None) for _ in waves]
        if None in batch:
            message = "끊김"
            raise RuntimeError(message)
        return batch

    def close(self):
        pass


@pytest.fixture
def utterances(monkeypatch, tmp_path):
    monkeypatch.setenv("HF_HOME", str(tmp_path / "hf"))
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path / "run")
    monkeypatch.setattr(pseudo_label, "read_audio", lambda utterance: np.zeros(160))
    return [Utterance(f"u{k}", "정답", tmp_path / f"u{k}.wav", 1.0) for k in range(6)]


def use_teacher(monkeypatch, texts):
    monkeypatch.setattr(pseudo_label, "build_transcriber", lambda *args: FakeTeacher(texts))


def test_an_interrupted_teacher_keeps_finished_labels_and_continues(monkeypatch, utterances):
    use_teacher(monkeypatch, ["가"] * 4)
    with pytest.raises(RuntimeError, match="끊김"):
        label_with_teacher(TEACHER, utterances)
    use_teacher(monkeypatch, ["나"] * 2)
    label_with_teacher(TEACHER, utterances)
    labels = load_teacher_labels(TEACHER, utterances)
    assert list(labels.values()) == ["가"] * 4 + ["나"] * 2


def test_training_without_every_teacher_label_is_refused(monkeypatch, utterances):
    use_teacher(monkeypatch, ["가"] * 5)
    label_with_teacher(TEACHER, utterances[:5])
    with pytest.raises(ValueError, match=f"FL_TEACHER={TEACHER}"):
        load_teacher_labels(TEACHER, utterances)


def test_labels_of_another_teacher_are_not_used_instead(monkeypatch, utterances):
    use_teacher(monkeypatch, ["가"] * 6)
    label_with_teacher(TEACHER, utterances)
    with pytest.raises(ValueError, match=f"FL_TEACHER={OTHER_TEACHER}"):
        load_teacher_labels(OTHER_TEACHER, utterances)


def test_silence_is_a_label_even_when_the_teacher_wrote_nothing(monkeypatch, utterances):
    use_teacher(monkeypatch, [""] * 6)
    label_with_teacher(TEACHER, utterances)
    assert set(load_teacher_labels(TEACHER, utterances).values()) == {""}


@pytest.mark.parametrize("changed", [{"revision": "0" * 40}, {"data_revision": "0" * 40}, None])
def test_labels_of_another_or_unknown_revision_are_refused(monkeypatch, utterances, changed):
    use_teacher(monkeypatch, ["가"] * 6)
    label_with_teacher(TEACHER, utterances)
    config_path = teacher_labels_path(TEACHER).with_suffix(".config.json")
    saved = json.loads(config_path.read_text(encoding="utf-8"))
    config_path.write_text(json.dumps(saved | changed) if changed else "", encoding="utf-8")
    with pytest.raises(ValueError, match="config"):
        load_teacher_labels(TEACHER, utterances)


@pytest.mark.parametrize(
    "document",
    [
        '{"u0":null}',
        '{"u0":42}',
        '{"u0":["가"]}',
        '{"u0":"가","unused":false}',
        '{"u0":"가","":"나"}',
        '{"u0":"가","u0":"나"}',
        '["u0"]',
    ],
)
def test_invalid_teacher_cache_is_rejected_before_training_or_resume(
    monkeypatch, utterances, document
):
    use_teacher(monkeypatch, ["가"])
    label_with_teacher(TEACHER, utterances[:1])
    path = teacher_labels_path(TEACHER)
    path.write_text(document, encoding="utf-8")

    def unexpected_teacher(*args):
        pytest.fail("invalid cached labels must be rejected before model load")

    monkeypatch.setattr(pseudo_label, "build_transcriber", unexpected_teacher)
    with pytest.raises(ValueError, match=r"a2-.*\.json"):
        load_teacher_labels(TEACHER, utterances[:1])
    with pytest.raises(ValueError, match=r"a2-.*\.json"):
        label_with_teacher(TEACHER, utterances[:2])
    assert path.read_text(encoding="utf-8") == document


@pytest.mark.parametrize("response", ["가", ("가",), [None], [12], [], ["가", "나"]])
def test_invalid_teacher_batch_preserves_completed_cache(monkeypatch, utterances, response):
    use_teacher(monkeypatch, [""])
    label_with_teacher(TEACHER, utterances[:1])
    path = teacher_labels_path(TEACHER)
    before = path.read_bytes()

    class InvalidTeacher:
        def transcribe(self, waves, language):
            return response

        def close(self):
            pass

    monkeypatch.setattr(pseudo_label, "build_transcriber", lambda *args: InvalidTeacher())
    with pytest.raises(ValueError, match="transcriber"):
        label_with_teacher(TEACHER, utterances[:2])
    assert path.read_bytes() == before
    use_teacher(monkeypatch, ["나"])
    assert label_with_teacher(TEACHER, utterances[:2]) == {"u0": "", "u1": "나"}


def test_generated_invalid_id_cannot_publish_teacher_cache(monkeypatch, utterances):
    use_teacher(monkeypatch, ["가"])
    invalid = Utterance("", "정답", utterances[0].audio_path, 1.0)
    with pytest.raises(ValueError, match=r"a2-.*\.json"):
        label_with_teacher(TEACHER, [invalid])
    assert not teacher_labels_path(TEACHER).exists()
