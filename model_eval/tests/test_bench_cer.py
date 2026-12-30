import hashlib
import json
import sys

import pytest

from seamone_research import bench_cer
from seamone_research.data import load_eval_ids
from seamone_research.hypotheses import encode_row, measurement_config
from seamone_research.models import MODEL_SPECS

MODELS = ("whisper-small", "qwen3-asr-0.6b")
REFERENCE = "아, 네."


@pytest.fixture
def archive(tmp_path, monkeypatch):
    ids = load_eval_ids()["sets"]["fleurs_ko"]["ids"]
    for clips in (5, 10):
        labels = [[name, REFERENCE, 16_000] for name in ids[:clips]]
        payload = json.dumps(labels, ensure_ascii=False, separators=(",", ":")).encode()
        monkeypatch.setitem(bench_cer.REFERENCE_SHA256, clips, hashlib.sha256(payload).hexdigest())
    for model in MODELS:
        folder = tmp_path / model
        folder.mkdir()
        config = measurement_config(model, MODEL_SPECS[model], "fleurs_ko", "mps", "float16", ids)
        (folder / "fleurs_ko.config.json").write_text(json.dumps(config), encoding="utf-8")
        hypotheses = ["아네"] * 5 + [""] * 5 if model == MODELS[0] else [REFERENCE] * 10
        rows = [
            encode_row(name, REFERENCE, hyp, 1.0)
            for name, hyp in zip(ids[:10], hypotheses, strict=True)
        ]
        (folder / "fleurs_ko.jsonl").write_text("".join(rows), encoding="utf-8")
    return tmp_path


def run_cli(monkeypatch, archive, clips):
    args = ["bench_cer", "--models", *MODELS, "--hyp-dir", str(archive), "--clips", str(clips)]
    monkeypatch.setattr(sys, "argv", args)
    bench_cer.main()


@pytest.mark.parametrize(("clips", "content", "display"), [(5, 0, 15), (10, 10, 40)])
def test_cli_scores_exact_prefix_in_both_modes_without_text_or_writes(
    archive, monkeypatch, capsys, clips, content, display
):
    before = {p: p.read_bytes() for p in archive.glob("*/*")}
    run_cli(monkeypatch, archive, clips)
    raw = capsys.readouterr().out
    result = json.loads(raw)
    assert REFERENCE not in raw and "아네" not in raw
    assert {p: p.read_bytes() for p in archive.glob("*/*")} == before
    assert result["clips"] == clips
    assert result["input_samples"] == clips * 16_000
    first, second = (result["models"][name] for name in MODELS)
    assert first["content"]["errors"] == content
    assert first["display"]["deletions"] == display
    assert first["content"]["cer"] == pytest.approx(content / (clips * 2))
    assert first["display"]["cer"] == pytest.approx(display / (clips * 5))
    assert second["content"]["cer"] == second["display"]["cer"] == 0


def test_truncated_run_never_falls_back_to_a_smaller_sample(archive, monkeypatch, capsys):
    path = archive / MODELS[1] / "fleurs_ko.jsonl"
    truncated = path.read_bytes()[:-6]
    path.write_bytes(truncated)
    with pytest.raises(SystemExit) as error:
        run_cli(monkeypatch, archive, 10)
    assert error.value.code != 0
    captured = capsys.readouterr()
    assert not captured.out
    assert "10개 중 9개" in captured.err
    assert path.read_bytes() == truncated


@pytest.mark.parametrize("key", ["data_revision", "revision", "model", "ids_sha256", "decoding"])
def test_mismatched_measurement_settings_cannot_be_scored(archive, key):
    path = archive / MODELS[0] / "fleurs_ko.config.json"
    config = json.loads(path.read_text(encoding="utf-8"))
    config[key] = "changed"
    path.write_text(json.dumps(config), encoding="utf-8")
    with pytest.raises(ValueError, match="측정 설정"):
        bench_cer.evaluate(archive, MODELS, 5)


@pytest.mark.parametrize(("key", "value"), [("ref", "아 네."), ("seconds", 2.0)])
def test_shared_but_wrong_reference_or_duration_is_not_the_pinned_sample(archive, key, value):
    for model in MODELS:
        path = archive / model / "fleurs_ko.jsonl"
        lines = path.read_text(encoding="utf-8").splitlines()
        lines[0] = json.dumps(json.loads(lines[0]) | {key: value})
        path.write_text("\n".join(lines), encoding="utf-8")
    with pytest.raises(ValueError, match="공개 한국어 FLEURS"):
        bench_cer.evaluate(archive, MODELS, 5)


@pytest.mark.parametrize(("key", "value"), [("seconds", []), ("seconds", True), ("hyp", None)])
def test_malformed_transcript_is_rejected(archive, key, value):
    path = archive / MODELS[1] / "fleurs_ko.jsonl"
    lines = path.read_text(encoding="utf-8").splitlines()
    lines[0] = json.dumps(json.loads(lines[0]) | {key: value})
    path.write_text("\n".join(lines), encoding="utf-8")
    with pytest.raises(ValueError, match="전사 행"):
        bench_cer.evaluate(archive, MODELS, 5)


def test_duplicate_model_names_do_not_collapse_to_one_result(archive):
    with pytest.raises(ValueError, match="중복"):
        bench_cer.evaluate(archive, [MODELS[0]] * 2, 10)
