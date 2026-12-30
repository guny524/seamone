import hashlib
import io
import json
import sys

import pytest

from seamone_research import bench_vad

USAGE_ERROR = 2


def write_labels(path, regions):
    data = {"wav_sha256": "a" * 64, "regions": regions}
    path.write_text(json.dumps(data, ensure_ascii=False), encoding="utf-8")
    return hashlib.sha256(path.read_bytes()).hexdigest()


@pytest.fixture
def trial(tmp_path):
    labels = tmp_path / "labels.json"
    regions = []
    decoded = []
    for i, (kind, ref, selected, full_auto, full_ko, auto, ko) in enumerate(
        [
            ("silence", "", 0, "헛말", "…", "", ""),
            ("noise", "", 1, "", "헛말", "네", ""),
            ("music", "", 2, "", "", "", "$"),
            ("short_speech", "네", 0, "네", "네", "", ""),
            ("short_speech", "예", 1, "…", "예", "예", ""),
            ("speech", "다음 회의", 2, "다음 회의", "다음", "다음 외의", "다음 회의"),
        ]
    ):
        start = 2 * i
        regions.append({"start": start, "end": start + 2, "kind": kind, "ref": ref})
        decoded.append(
            {
                "start": start,
                "end": start + 2,
                "selected_samples": selected,
                "full": {"auto": full_auto, "ko": full_ko},
                "detected": {"auto": auto, "ko": ko},
            }
        )
    run = {
        "engine": "fake",
        "model": None,
        "model_sha256": None,
        "is_mock": True,
        "device": "cpu",
        "threads": 1,
        "backend": None,
        "os": "macos",
        "arch": "aarch64",
        "sample_rate_hz": 16000,
        "vad": "Silero VAD 5.1.2 CPU, 1 thread",
        "comparison": {
            "input_samples": 12,
            "wav_sha256": "a" * 64,
            "labels_sha256": write_labels(labels, regions),
            "regions": decoded,
        },
    }
    return labels, regions, run


def invoke(monkeypatch, labels, stdin):
    monkeypatch.setattr(sys, "argv", ["bench_vad", "--labels", str(labels)])
    monkeypatch.setattr(sys, "stdin", io.StringIO(stdin))
    bench_vad.main()


def test_four_paired_conditions_from_stdin_emit_counts_without_text(trial, monkeypatch, capsys):
    labels, _, run = trial
    invoke(monkeypatch, labels, json.dumps(run))
    output = capsys.readouterr().out
    assert all(word not in output for word in ("헛말", "다음", "회의", "외의"))
    result = json.loads(output)
    assert result["is_mock"] is True
    assert result["wav_sha256"] == "a" * 64
    assert result["coverage"]["short_speech"] == {
        "regions": 2,
        "input_samples": 4,
        "selected_samples": 1,
        "dropped": 1,
    }
    auto, ko = result["scores"]["auto"], result["scores"]["ko"]
    assert auto["full"]["speech"] == {"missing": 1, "errors": 1, "chars": 6, "cer": 1 / 6}
    assert auto["detected"]["speech"] == {"missing": 1, "errors": 2, "chars": 6, "cer": 2 / 6}
    assert ko["full"]["speech"]["missing"] == 0
    assert ko["full"]["speech"]["cer"] == pytest.approx(2 / 6)
    assert ko["detected"]["short_speech"] == {"missing": 2, "errors": 2, "chars": 2, "cer": 1}
    assert ko["detected"]["speech"] == {"missing": 2, "errors": 2, "chars": 6, "cer": 2 / 6}
    assert auto["full"]["false_outputs"] == {"silence": 1, "noise": 0, "music": 0}
    assert ko["detected"]["false_outputs"] == {"silence": 0, "noise": 0, "music": 1}
    assert auto["change"] == {
        "newly_missing": 1,
        "recovered": 1,
        "prevented_false": 1,
        "new_false": 1,
    }
    assert ko["change"] == {
        "newly_missing": 2,
        "recovered": 0,
        "prevented_false": 1,
        "new_false": 1,
    }


def test_non_speech_does_not_enter_cer_and_no_speech_score_is_null(trial):
    labels, regions, run = trial
    comparison = run["comparison"]
    comparison["regions"] = comparison["regions"][:1]
    comparison["labels_sha256"] = write_labels(labels, regions[:1])
    result = bench_vad.evaluate(labels, run)
    auto = result["scores"]["auto"]["full"]
    assert auto["speech"]["cer"] is None
    assert auto["short_speech"]["cer"] is None
    assert auto["false_outputs"] == {"silence": 1, "noise": 0, "music": 0}
    assert result["coverage"]["noise"]["regions"] == 0
    assert result["coverage"]["speech"]["regions"] == 0


def test_real_engine_provenance_and_visible_text_are_different_fields(trial):
    labels, _, run = trial
    run.update(
        engine="whisper-small",
        is_mock=False,
        backend="whisper-rs 0.16.0",
        model="fixture-model",
        model_sha256="f" * 64,
        threads=4,
    )
    score = bench_vad.evaluate(labels, run)
    assert score["is_mock"] is False
    assert score["model_sha256"] == run["model_sha256"]
    assert score["backend"] == run["backend"]
    assert "comparison" not in score
    run["model_sha256"] = ""
    with pytest.raises(ValueError, match="model_sha256"):
        bench_vad.evaluate(labels, run)
    run["model_sha256"] = "F" * 64
    with pytest.raises(ValueError, match="해시"):
        bench_vad.evaluate(labels, run)


def test_changed_answer_without_moving_the_window_is_not_the_same_trial(trial):
    labels, regions, run = trial
    regions[-1]["ref"] = "다른 문장"
    write_labels(labels, regions)
    with pytest.raises(ValueError, match="정답 파일"):
        bench_vad.evaluate(labels, run)


@pytest.mark.parametrize(
    ("field", "invalid"),
    [
        ("kind", "unknown"),
        ("kind", None),
        ("kind", "speech"),
        ("ref", "발화가 있으면 안 됨"),
        ("start", False),
        ("end", 2.0),
        ("start", -1),
        ("end", 0),
        ("end", 3),
        ("end", 13),
    ],
)
def test_rejects_invalid_labels_even_if_prediction_matches(trial, field, invalid):
    labels, regions, run = trial
    regions[0][field] = invalid
    comparison = run["comparison"]
    comparison["regions"][0][field] = invalid
    comparison["labels_sha256"] = write_labels(labels, regions)
    with pytest.raises(ValueError):
        bench_vad.evaluate(labels, run)


@pytest.mark.parametrize("ref", ["", "\uff1f\u200b", " ", None, 3])
def test_unusable_speech_references_are_not_silence(trial, ref):
    labels, regions, run = trial
    regions[-1]["ref"] = ref
    run["comparison"]["labels_sha256"] = write_labels(labels, regions)
    with pytest.raises(ValueError):
        bench_vad.evaluate(labels, run)


@pytest.mark.parametrize(
    "change",
    [
        lambda r: r.update(is_mock=False),
        lambda r: r.update(is_mock=1),
        lambda r: r.update(model="whisper-small"),
        lambda r: r.update(threads=2),
        lambda r: r.update(device="gpu"),
        lambda r: r.update(sample_rate_hz=8000),
        lambda r: r.update(vad=None),
        lambda r: r["comparison"].update(wav_sha256="b" * 64),
        lambda r: r["comparison"].update(labels_sha256="b" * 64),
        lambda r: r["comparison"].update(input_samples=11),
        lambda r: r["comparison"]["regions"].pop(),
        lambda r: r["comparison"]["regions"].reverse(),
        lambda r: r["comparison"]["regions"][0].update(start=False),
        lambda r: r["comparison"]["regions"][0].update(selected_samples=-1),
        lambda r: r["comparison"]["regions"][0].update(selected_samples=1.0),
        lambda r: r["comparison"]["regions"][0].update(selected_samples=3),
        lambda r: r["comparison"]["regions"][0]["detected"].update(auto="헛말"),
        lambda r: r["comparison"]["regions"][0]["detected"].pop("ko"),
        lambda r: r["comparison"]["regions"][0]["full"].update(ko=None),
        lambda r: r["comparison"]["regions"][0].pop("full"),
    ],
)
def test_corrupt_or_incomplete_measurements_never_print_scores(trial, monkeypatch, capsys, change):
    labels, _, run = trial
    change(run)
    with pytest.raises(SystemExit) as error:
        invoke(monkeypatch, labels, json.dumps(run))
    assert error.value.code == USAGE_ERROR
    assert not capsys.readouterr().out


@pytest.mark.parametrize("raw", ["", "{", "null", '{"a":1, "a":2}', '["헛말"]'])
def test_bad_input_never_echoes_any_transcript(trial, monkeypatch, capsys, raw):
    labels, _, _ = trial
    with pytest.raises(SystemExit):
        invoke(monkeypatch, labels, raw)
    streams = capsys.readouterr()
    assert not streams.out
    assert "헛말" not in streams.err
