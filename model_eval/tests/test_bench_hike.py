import hashlib
import json
import sys

import pyarrow as pa
import pyarrow.parquet as pq
import pytest

from seamone_research import bench_hike as hike

FULL_PERCENT = 100


def sample(name, level, text, tags, prediction, loans=()):
    return {
        "sample_id": name,
        "cs_level": level,
        "text_normalized": text,
        "text_pier_labeled": tags,
        "loanwords": json.dumps(
            [{"Korean": k, "English": v} for k, v in loans], ensure_ascii=False
        ),
        "pred_text": prediction,
    }


@pytest.mark.parametrize(
    ("prediction", "mixed", "transition"),
    [
        ("함께 TALK는 끝!", 0, 0),
        ("함께 walk는 끝", 1, 1),
        ("함께 는 끝", 1, 1),
        ("함께 talk는 빛", 1, 0),
        ("함께 talk는\u00a0끝", 0, 1),
        ("함께 a b talk는 끝", 2, 2),
        ("함께 talk는 a b 끝", 2, 0),
        ("함께 talk는 끝 a", 1, 0),
        ("", 5, 2),
    ],
)
def test_mixed_syllables_and_tagged_words_use_different_alignments(prediction, mixed, transition):
    row = sample("a", "word", "함께 talk는 끝", "함께 <tag talk> <tag 는> 끝", prediction)
    assert hike.score_utterance(row, replace_loanwords=True) == hike.Errors(mixed, 5, transition, 2)


def test_all_tagged_end_insertions_and_insertions_over_100_percent():
    row = sample("a", "word", "네 go", "<tag 네> <tag go>", "네 go now")
    assert hike.score_utterance(row, replace_loanwords=True) == hike.Errors(1, 2, 0, 2)
    row["pred_text"] = "one two three 네 go"
    assert hike.score_utterance(row, replace_loanwords=True) == hike.Errors(3, 2, 3, 2)


def test_hike_normalizes_the_prediction_only():
    row = sample("a", "phrase", "이건 it is ok", "이건 <tag it> is ok", "이건\tIT'S [noise] OK.")
    assert hike.score_utterance(row, replace_loanwords=False) == hike.Errors(0, 5, 0, 1)
    row["pred_text"] = "이건 IT'S (noise) OK."
    assert hike.score_utterance(row, replace_loanwords=False) == hike.Errors(1, 5, 0, 1)


@pytest.mark.parametrize("separator", ["\u00a0", "\u3000", "\x1d"])
def test_single_special_separator_splits_mixed_units_but_not_pier_words(separator):
    row = sample(
        "a", "phrase", "지금 go ahead", "<tag 지금> <tag go> ahead", f"지금 go{separator}ahead"
    )
    assert hike.score_utterance(row, replace_loanwords=False) == hike.Errors(0, 4, 1, 2)


def test_loanword_equivalence_and_control_without_replacement():
    row = sample("a", "word", "이건 bug", "<tag 이건> <tag bug>", "이건 버그", [("버그", "bug")])
    assert hike.score_utterance(row, replace_loanwords=True) == hike.Errors(0, 3, 0, 2)
    assert hike.score_utterance(row, replace_loanwords=False) == hike.Errors(2, 3, 1, 2)


def test_multiword_loanword_expands_a_tag_and_preserves_case_in_the_reference():
    row = sample(
        "a", "word", "빅데이터 go", "<tag 빅데이터> go", "빅데이터 GO", [("빅데이터", "Big data")]
    )
    assert hike.score_utterance(row, replace_loanwords=True) == hike.Errors(1, 3, 1, 2)


@pytest.fixture
def corpus(monkeypatch):
    rows = [
        sample("z", "word", "네 go", "<tag 네> <tag go>", ""),
        sample("a", "phrase", "일단 go home", "<tag 일단> <tag go> home", "일단 go home"),
        sample(
            "b",
            "sentence",
            "로봇은 fast",
            "<tag 로봇은> <tag fast>",
            "로봇은 fast",
            [("로봇", "robot")],
        ),
    ]
    labels = sorted(
        [
            r["sample_id"],
            r["cs_level"],
            r["text_normalized"],
            r["text_pier_labeled"],
            r["loanwords"],
        ]
        for r in rows
    )
    payload = json.dumps(labels, ensure_ascii=False, separators=(",", ":")).encode()
    monkeypatch.setattr(hike, "REFERENCE_SHA256", hashlib.sha256(payload).hexdigest())
    return rows


def save(path, rows):
    path.write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in rows), encoding="utf-8"
    )
    return path


def run_cli(monkeypatch, *args):
    monkeypatch.setattr(sys, "argv", ["bench_hike", *map(str, args)])
    hike.main()


def test_cli_averages_utterances_and_checks_each_file_without_writing(
    corpus, tmp_path, monkeypatch, capsys
):
    first = save(tmp_path / "one.jsonl", corpus)
    second = save(
        tmp_path / "two.jsonl", [dict(r, pred_text=r["text_normalized"]) for r in reversed(corpus)]
    )
    original = [p.read_bytes() for p in (first, second)]
    run_cli(monkeypatch, "--prediction", "x", first, "--prediction", "y", second)
    output = capsys.readouterr().out
    result = json.loads(output)
    assert "로봇" not in output and "go home" not in output
    assert result["reference_sha256"] == hike.REFERENCE_SHA256
    models = result["models"]
    score = models["x"]["default"]
    assert score["all"]["clips"] == len(corpus)
    assert score["all"]["mer_percent"] == pytest.approx(100 / 3)
    assert score["all"]["pier_percent"] == pytest.approx(200 / 3)
    assert score["word"]["mer_percent"] == FULL_PERCENT
    assert score["phrase"]["pier_percent"] == 0
    assert score["sentence"]["pier_percent"] == FULL_PERCENT
    assert models["y"]["default"]["all"]["pier_nonzero_clips"] == 1
    assert models["y"]["without_replacement"]["all"]["pier_percent"] == 0
    assert [p.read_bytes() for p in (first, second)] == original


def test_public_label_control_projects_only_text_columns(corpus, tmp_path, monkeypatch, capsys):
    path = tmp_path / "test.parquet"
    table = pa.Table.from_pylist(corpus).drop(["pred_text"])
    pq.write_table(table.append_column("audio", pa.array([b"invalid"] * len(corpus))), path)
    run_cli(monkeypatch, "--check-labels", path)
    result = json.loads(capsys.readouterr().out)
    assert "models" not in result
    control = result["label_control"]
    assert control["default"]["all"]["mer_nonzero_clips"] == 0
    assert control["default"]["all"]["pier_nonzero_clips"] == 1
    assert control["without_replacement"]["all"]["pier_nonzero_clips"] == 0


@pytest.mark.parametrize(
    "field", ["sample_id", "cs_level", "text_normalized", "text_pier_labeled", "loanwords"]
)
def test_reject_changed_label_even_if_models_agree(field, corpus, tmp_path, monkeypatch, capsys):
    corpus[0][field] = "changed"
    path = save(tmp_path / "changed.jsonl", corpus)
    with pytest.raises(SystemExit, match="2"):
        run_cli(monkeypatch, "--prediction", "x", path, "--prediction", "y", path)
    assert not capsys.readouterr().out


@pytest.mark.parametrize(
    "fault", ["duplicate", "missing", "truncated", "null", "absent", "key", "model"]
)
def test_bad_second_file_does_not_emit_partial_scores(fault, corpus, tmp_path, monkeypatch, capsys):
    first = save(tmp_path / "one.jsonl", corpus)
    if fault == "duplicate":
        corpus[-1] = corpus[0]
    if fault == "missing":
        corpus.pop()
    if fault == "null":
        corpus[1]["pred_text"] = None
    if fault == "absent":
        del corpus[1]["pred_text"]
    second = save(tmp_path / "two.jsonl", corpus)
    if fault == "truncated":
        second.write_bytes(second.read_bytes() + b'{"pred_text":')
    if fault == "key":
        second.write_text(
            second.read_text().replace('"pred_text":', '"pred_text":"", "pred_text":')
        )
    label = "x" if fault == "model" else "y"
    with pytest.raises(SystemExit, match="2"):
        run_cli(monkeypatch, "--prediction", "x", first, "--prediction", label, second)
    assert not capsys.readouterr().out
