import dataclasses
import json
import re
import shlex
from pathlib import Path

import pytest
import torch

from seamone_research import data, fl_sim, fl_train, pseudo_label, score
from seamone_research.data import EVAL_SETS
from seamone_research.fl_data import load_clients, prepare_clients
from seamone_research.fl_sim import SimConfig, parse_arguments, result_paths, run
from seamone_research.models import MODEL_SPECS
from seamone_research.paths import RESEARCH_DIR, fl_rounds_path, hypothesis_path
from tests.fl_fixtures import (
    EVAL_IDS,
    damage_wav,
    save_tiny_whisper,
    serve_synthetic_corpus,
    use_temporary_places,
    write_eval_audio,
    write_eval_ids,
)

TEACHER, OTHER_TEACHER = "whisper-large-v3-turbo", "whisper-large-v3"
CONFIG = SimConfig(
    devices=3,
    utts=2,
    rounds=2,
    per_round=2,
    lr=1e-3,
    threshold=0.9,
    eval_limits={"zeroth_ko": 2, "fleurs_en": 1},
    teacher=TEACHER,
)


class FakeStudent:
    """배운 글의 수를 가중치로 삼고, 시험 음성에는 마지막으로 배운 글을 받아쓴다."""

    def __init__(self, *args):
        self.weight = torch.zeros(1)
        self.heard = "가"

    def lora_state(self):
        return {"weight": self.weight.clone()}

    def load_lora_state(self, state):
        self.weight = state["weight"].clone()

    def train_client(self, utterances, texts, lr, batch_size, augment_rng=None):
        self.weight = self.weight + len(texts)
        self.heard = texts[-1]
        return 1.0, 0.1

    def transcribe(self, waves, language):
        return [self.heard for _ in waves]

    def confidences(self, waves, texts):
        return [1.0 for _ in texts]


class FakeTeacher:
    def __init__(self, text):
        self.text = text

    def transcribe(self, waves, language):
        return [self.text for _ in waves]

    def close(self):
        pass


@pytest.fixture(autouse=True)
def places(monkeypatch, tmp_path):
    use_temporary_places(monkeypatch, tmp_path)
    serve_synthetic_corpus(monkeypatch)
    monkeypatch.setattr(fl_sim, "Student", FakeStudent)
    monkeypatch.setattr(fl_sim, "release_memory", lambda device: None)


def label(monkeypatch, model: str, text: str) -> None:
    monkeypatch.setattr(pseudo_label, "build_transcriber", lambda *args: FakeTeacher(text))
    utterances = [u for c in load_clients(CONFIG.devices, CONFIG.utts) for u in c.utterances]
    pseudo_label.label_with_teacher(model, utterances)


@pytest.fixture
def prepared(monkeypatch):
    write_eval_audio()
    prepare_clients(CONFIG.devices, CONFIG.utts)
    label(monkeypatch, TEACHER, "큰 모델의 글")


def forbid_training(monkeypatch):
    def student(*args):
        pytest.fail("입력이 맞지 않는데 학생 모델을 불러왔다")

    monkeypatch.setattr(fl_sim, "Student", student)


def records(name: str) -> list[dict]:
    lines = fl_rounds_path(name).read_text(encoding="utf-8").splitlines()
    return [json.loads(line) for line in lines]


def hypotheses(name: str, set_name: str) -> list[str]:
    lines = hypothesis_path(f"fl-{name}", set_name).read_text(encoding="utf-8").splitlines()
    return [json.loads(line)["hyp"] for line in lines]


def test_a_run_keeps_its_settings_rounds_and_summary(prepared):
    run(["a2"], CONFIG)
    settings, *rounds, summary = records("a2")
    assert settings["settings"]["teacher"] == TEACHER
    assert settings["settings"]["teacher_revision"] == MODEL_SPECS[TEACHER].revision
    assert settings["settings"]["student_revision"] == MODEL_SPECS["whisper-small"].revision
    assert settings["settings"]["lr"] == CONFIG.lr
    assert settings["settings"]["clients"] == {
        c.name: [u.id for u in c.utterances] for c in load_clients(CONFIG.devices, CONFIG.utts)
    }
    assert [r["trained_utterances"] for r in rounds] == [CONFIG.per_round * CONFIG.utts] * 2
    assert set(summary["eval_cer"]) == set(CONFIG.eval_limits)


def test_every_device_in_a_round_starts_from_the_same_merged_weights(prepared):
    """기기마다 가중치를 배운 글의 수만큼 올리므로, 합친 값은 라운드마다 그 수만큼만 오른다."""
    student = FakeStudent()
    clients = load_clients(CONFIG.devices, CONFIG.utts)
    list(fl_sim.run_rounds("a1", student, clients, {}, CONFIG, student.lora_state()))
    assert student.weight.item() == CONFIG.rounds * CONFIG.utts


def test_only_the_teacher_trained_method_records_a_teacher(prepared):
    run(["a1", "a3"], CONFIG)
    assert [records(name)[0]["settings"]["teacher"] for name in ("a1", "a3")] == [None, None]


def test_saved_hypotheses_can_be_scored_like_any_other_model(prepared):
    run(["a2"], CONFIG)
    summary = score.collect(["fl-a2"], list(CONFIG.eval_limits))
    assert {item["set"]: item["n"] for item in summary} == CONFIG.eval_limits
    assert {item["set"]: item["cer"] for item in summary} == records("a2")[-1]["eval_cer"]


def test_the_chosen_teacher_is_the_one_whose_labels_are_learned(prepared, monkeypatch):
    label(monkeypatch, OTHER_TEACHER, "다른 모델의 글")
    run(["a2"], dataclasses.replace(CONFIG, teacher=OTHER_TEACHER, tag="-other"))
    assert set(hypotheses("a2-other", "zeroth_ko")) == {"다른 모델의 글"}


def test_a_teacher_without_labels_stops_before_the_student_loads(prepared, monkeypatch):
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match=f"FL_TEACHER={OTHER_TEACHER}"):
        run(["a2"], dataclasses.replace(CONFIG, teacher=OTHER_TEACHER))


def test_missing_evaluation_audio_stops_before_the_student_loads(monkeypatch):
    prepare_clients(CONFIG.devices, CONFIG.utts)
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match="eval-audio"):
        run(["a1"], CONFIG)
    assert not fl_rounds_path("a1").exists()


def test_an_unreadable_evaluation_wav_stops_before_the_student_loads(prepared, monkeypatch):
    wav = data.eval_audio_dir("zeroth_ko") / data._wav_name(EVAL_IDS["zeroth_ko"][0])
    damage_wav(wav, "no header")
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match="eval-audio"):
        run(["a1"], CONFIG)
    assert not fl_rounds_path("a1").exists()


def test_another_evaluation_revision_stops_before_the_student_loads(prepared, monkeypatch):
    write_eval_ids(zeroth_ko={"revision": "0" * 40})
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match="revision"):
        run(["a1"], CONFIG)


def test_missing_device_audio_stops_before_the_student_loads(monkeypatch):
    write_eval_audio()
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match="fl-data"):
        run(["a1"], CONFIG)


@pytest.mark.parametrize("index", range(1 + len(EVAL_SETS)))
def test_any_existing_result_of_the_same_name_is_kept(prepared, monkeypatch, index):
    """이번에 고르지 않은 시험 세트의 가설 글이 남아 있어도 두 실행의 결과가 섞이지 않게 멈춘다."""
    existing = result_paths("a3")[index]
    existing.parent.mkdir(parents=True)
    existing.write_text("먼저 잰 결과\n", encoding="utf-8")
    forbid_training(monkeypatch)
    with pytest.raises(ValueError, match="FL_TAG"):
        run(["a1", "a3"], CONFIG)
    assert existing.read_text(encoding="utf-8") == "먼저 잰 결과\n"
    assert not fl_rounds_path("a1").exists()


def test_another_tag_runs_beside_the_first_result(prepared):
    run(["a1"], CONFIG)
    first = {p: p.read_bytes() for p in result_paths("a1") if p.exists()}
    run(["a1"], dataclasses.replace(CONFIG, tag="-again"))
    assert {p: p.read_bytes() for p in first} == first
    assert fl_rounds_path("a1-again").exists()


def test_a_result_that_appears_after_the_check_is_not_overwritten(prepared, monkeypatch):
    path = fl_rounds_path("a1")

    def other_run_starts_first(*args):
        path.parent.mkdir(parents=True)
        path.write_text("동시에 시작한 실행\n", encoding="utf-8")
        return FakeStudent()

    monkeypatch.setattr(fl_sim, "Student", other_run_starts_first)
    with pytest.raises(FileExistsError):
        run(["a1"], CONFIG)
    assert path.read_text(encoding="utf-8") == "동시에 시작한 실행\n"


def test_an_interrupted_run_keeps_the_finished_rounds(prepared, monkeypatch):
    def fail(*args):
        message = "끊김"
        raise RuntimeError(message)

    monkeypatch.setattr(fl_sim, "evaluate", fail)
    with pytest.raises(RuntimeError, match="끊김"):
        run(["a1"], CONFIG)
    assert [r["round"] for r in records("a1")[1:]] == [1, 2]


@pytest.mark.parametrize(
    ("methods", "changes"),
    [
        ([], {}),
        (["a0"], {}),
        (["a1", "a1"], {}),
        (["a1"], {"rounds": 0}),
        (["a1"], {"per_round": 4}),
        (["a1"], {"lr": 0.0}),
        (["a1"], {"lr": float("nan")}),
        (["a3"], {"threshold": float("nan")}),
        (["a1"], {"tag": "/../../other"}),
        (["a1"], {"eval_limits": {}}),
    ],
)
def test_settings_that_cannot_run_are_refused_before_the_student_loads(
    prepared, monkeypatch, methods, changes
):
    forbid_training(monkeypatch)
    with pytest.raises(ValueError):
        run(methods, dataclasses.replace(CONFIG, **changes))


def test_check_only_reads(monkeypatch, tmp_path):
    write_eval_audio()
    before = {p for p in tmp_path.rglob("*") if p.is_file()}
    arguments = ["fl_sim", "--check", "--eval", "zeroth_ko=2", "--tag=-new"]
    monkeypatch.setattr("sys.argv", arguments)
    forbid_training(monkeypatch)
    fl_sim.main()
    assert {p for p in tmp_path.rglob("*") if p.is_file()} == before


def make_variables() -> dict[str, str]:
    text = Path(RESEARCH_DIR / "Makefile").read_text(encoding="utf-8")
    return dict(re.findall(r"^(\w+) *[?:]?= *(.*)$", text, flags=re.MULTILINE))


def expand(command: str, variables: dict[str, str]) -> str:
    while re.search(r"\$\((\w+)\)", command):
        command = re.sub(r"\$\((\w+)\)", lambda m: variables[m[1]], command)
    return command


def recipe(target: str) -> list[str]:
    text = Path(RESEARCH_DIR / "Makefile").read_text(encoding="utf-8")
    body = re.search(rf"^{target}:\n((?:\t.*\n)+)", text, flags=re.MULTILINE)
    assert body is not None
    return [line.strip() for line in body[1].splitlines()]


CHOSEN_VARIABLES = {
    "FL_DEVICES": "12",
    "FL_UTTS": "60",
    "FL_ROUNDS": "4",
    "FL_PER_ROUND": "6",
    "FL_METHODS": "a1 a2",
    "FL_EVAL": "fleurs_en=7",
    "FL_TEACHER": OTHER_TEACHER,
    "FL_LR": "3e-3",
    "FL_THRESHOLD": "0.5",
    "FL_TAG": "-lr3e-3",
}


@pytest.mark.parametrize("target", ["fl-check", "fl-sim"])
def test_every_make_option_reaches_the_check_and_the_experiment(target):
    text = Path(RESEARCH_DIR / "Makefile").read_text(encoding="utf-8")
    assert set(re.findall(r"^(FL_\w+) \?=", text, flags=re.MULTILINE)) == set(CHOSEN_VARIABLES)
    command = expand(recipe(target)[-1], make_variables() | CHOSEN_VARIABLES)
    words = shlex.split(command)
    methods, config, check_only = parse_arguments(
        words[words.index("seamone_research.fl_sim") + 1 :]
    )
    assert methods == ["a1", "a2"]
    assert config == SimConfig(
        devices=12,
        utts=60,
        rounds=4,
        per_round=6,
        lr=3e-3,
        threshold=0.5,
        eval_limits={"fleurs_en": 7},
        teacher=OTHER_TEACHER,
        tag="-lr3e-3",
    )
    assert check_only == (target == "fl-check")


def test_make_defaults_equal_the_command_defaults():
    words = shlex.split(expand("$(FL_SIM)", make_variables()))
    given = parse_arguments(words[words.index("seamone_research.fl_sim") + 1 :])
    assert given == parse_arguments([])


def test_the_experiment_checks_before_it_downloads_or_labels():
    steps = recipe("fl-sim")
    assert steps[0] == "$(MAKE) fl-check"
    assert steps.index("$(MAKE) fl-data") < steps.index(
        "$(if $(filter a2,$(FL_METHODS)),$(MAKE) fl-label)"
    )


def test_the_labelling_step_uses_the_same_teacher_and_scale(monkeypatch):
    words = shlex.split(expand(recipe("fl-label")[-1], make_variables() | CHOSEN_VARIABLES))
    seen = {}
    monkeypatch.setattr("sys.argv", words[words.index("seamone_research.pseudo_label") :])
    monkeypatch.setattr(
        pseudo_label, "load_clients", lambda devices, utts: seen.update(scale=(devices, utts)) or []
    )
    monkeypatch.setattr(
        pseudo_label, "label_with_teacher", lambda model, _: seen.update(teacher=model) or {}
    )
    monkeypatch.setattr(pseudo_label, "label_quality", lambda *args: 0.0)
    pseudo_label.main()
    assert seen == {"scale": (12, 60), "teacher": OTHER_TEACHER}


@pytest.fixture
def one_thread():
    threads = torch.get_num_threads()
    torch.set_num_threads(1)
    yield
    torch.set_num_threads(threads)


@pytest.mark.usefixtures("one_thread")
def test_a_small_whisper_learns_merges_and_transcribes_on_cpu(prepared, monkeypatch, tmp_path):
    """무작위 가중치라 글은 뜻이 없다, 실제 Whisper 와 LoRA 로 세 방법이 끝까지 도는지만 본다."""
    save_tiny_whisper(tmp_path / "tiny")
    monkeypatch.setattr(fl_train, "resolve_model_path", lambda spec: str(tmp_path / "tiny"))
    monkeypatch.setattr(fl_train, "WHISPER_MAX_NEW_TOKENS", 4)
    monkeypatch.setattr(fl_train, "release_memory", lambda device: None)
    monkeypatch.setattr(fl_sim, "STUDENT_DEVICE", "cpu")
    monkeypatch.setattr(fl_sim, "STUDENT_DTYPE", "float32")
    students = []

    def student(*args):
        students.append(fl_train.Student(*args))
        return students[-1]

    monkeypatch.setattr(fl_sim, "Student", student)
    small = dataclasses.replace(CONFIG, rounds=1, threshold=0.0, eval_limits={"zeroth_ko": 1})
    run(["a3", "a2", "a1"], small)
    for name in ("a1", "a2"):
        assert all(r["mean_loss"] > 0 for r in records(name)[1:-1])
    for name in ("a1", "a2", "a3"):
        assert len(hypotheses(name, "zeroth_ko")) == small.eval_limits["zeroth_ko"]
    base = fl_train.WhisperForConditionalGeneration.from_pretrained(tmp_path / "tiny").state_dict()
    trained = students[0].model.get_base_model().state_dict()
    frozen = {n.replace(".base_layer", ""): t for n, t in trained.items() if "lora" not in n}
    assert all(torch.equal(tensor, base[name]) for name, tensor in frozen.items())
    learned = [t for name, t in students[0].lora_state().items() if "lora_B" in name]
    assert any(tensor.abs().sum() > 0 for tensor in learned)
