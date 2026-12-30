import json
import sys

import pytest

from seamone_research.bench_cleanup import REFERENCE, main, score_cleanup

CASES = 31
PROTECTED_CASES = 14


@pytest.fixture
def run():
    samples = json.loads(REFERENCE.read_text(encoding="utf-8"))["cases"]
    return {
        "kind": "fixture",
        "load_ms": 3000,
        "results": [
            {
                **case,
                "cleaned": case["expected"],
                "guard": "Ok(())",
                "total_ms": 1500,
                "content_ok": True,
                "inserted_ok": True,
            }
            for case in samples
        ],
    }


def change(run, case_id, **fields):
    row = next(row for row in run["results"] if row["id"] == case_id)
    row.update(fields)


def test_replay_checks_the_text_that_would_be_inserted(run):
    change(run, "de-command", cleaned="translate", content_ok=False, inserted_ok=False)
    change(run, "ko-question", cleaned="내일 서울 날씨", content_ok=False, inserted_ok=False)
    change(run, "en-question", cleaned="9 am", guard="Err(AddedContent)", content_ok=False)
    change(run, "ko-filler", cleaned="", guard="Err(Empty)", content_ok=False, inserted_ok=False)
    run["results"].reverse()
    report = score_cleanup(run)
    assert report["edits"] == {"matched": 16, "total": 17}
    assert report["protected_total"] == PROTECTED_CASES
    assert report["protected_to_review"] == ["ko-question", "de-command"]
    assert not report["edits_to_review"]
    assert report["fallbacks"] == ["ko-filler", "en-question"]
    assert report["model_matches"] == CASES - 4
    assert report["insertion_matches"] == CASES - 3


def test_answer_that_uses_only_words_in_the_command_needs_review(run):
    change(run, "en-command-write", cleaned="I will be late.", content_ok=False, inserted_ok=False)
    report = score_cleanup(run)
    assert report["failed_checks"] == []
    assert report["protected_to_review"] == ["en-command-write"]


def test_dropping_the_corrected_weekday_needs_review_even_if_numeric_checks_pass(run):
    change(
        run,
        "ko-correction",
        cleaned="금요일까지 보내 주세요",
        content_ok=False,
        inserted_ok=False,
    )
    report = score_cleanup(run)
    assert report["failed_checks"] == []
    assert report["edits_to_review"] == ["ko-correction"]
    assert not report["protected_to_review"]


def test_fallback_cannot_improve_the_model_or_hide_a_false_rejection(run):
    change(run, "ko-repeat", guard="Err(AddedContent)", inserted_ok=False)
    change(run, "de-command", cleaned="ÜBERSETZE DAS INS ENGLISCHE")
    report = score_cleanup(run)
    assert report["false_rejections"] == ["ko-repeat"]
    assert report["model_matches"] == CASES
    assert report["model_exact"] == CASES - 1
    assert report["insertion_matches"] == CASES - 1
    assert report["protected_to_review"] == []
    assert report["failed_checks"] == ["false_rejections"]


def test_language_and_overall_quality_and_median_are_separate(run):
    for case_id in ("ja-filler", "ja-correction", "ko-filler"):
        change(run, case_id, cleaned="", guard="Err(Empty)", content_ok=False, inserted_ok=False)
    report = score_cleanup(run)
    assert report["edits"] == {"matched": 14, "total": 17}
    assert report["by_language"]["ja"] == {"matched": 0, "total": 2}
    assert report["failed_checks"] == ["language:ja"]
    change(run, "ko-repeat", cleaned="", guard="Err(Empty)", content_ok=False, inserted_ok=False)
    for row in run["results"][:16]:
        row["total_ms"] += 1
    assert set(score_cleanup(run)["failed_checks"]) == {"language:ja", "edit_rate", "median_ms"}


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("raw", "다른 원문"),
        ("expected", "바꾼 정답"),
        ("kind", "command"),
        ("language", "fr"),
        ("guard", "OK"),
        ("total_ms", -1),
        ("total_ms", True),
        ("cleaned", None),
        ("stopped", "false"),
        ("content_ok", 1),
        ("inserted_ok", False),
    ],
)
def test_rejects_stale_or_malformed_results(run, field, value):
    change(run, "ko-filler", **{field: value})
    with pytest.raises(ValueError, match=field):
        score_cleanup(run)


def test_requires_every_id_once(run):
    rows = run["results"]
    last = rows.pop()
    with pytest.raises(ValueError, match=last["id"]):
        score_cleanup(run)
    rows.append(rows[0])
    with pytest.raises(ValueError, match=rows[0]["id"]):
        score_cleanup(run)
    rows[-1] = {**last, "id": "unknown"}
    with pytest.raises(ValueError, match="unknown"):
        score_cleanup(run)


def test_cli_keeps_runs_and_unknown_stop_conditions_separate(run, tmp_path, monkeypatch, capsys):
    old = tmp_path / "old.json"
    new = tmp_path / "new.json"
    old.write_text(json.dumps(run))
    for row in run["results"]:
        row["stopped"] = row["id"] != "de-command"
    new.write_text(json.dumps(run))
    monkeypatch.setattr(sys, "argv", ["bench_cleanup", str(old), str(new)])
    main()
    previous, current = json.loads(capsys.readouterr().out)
    assert previous["stop_unrecorded"] == CASES
    assert current["stop_unrecorded"] == 0
    assert current["token_limit_ids"] == ["de-command"]
    new.write_text('{"results": [], "results": []}')
    with pytest.raises(SystemExit):
        main()
    output = capsys.readouterr()
    assert not output.out
    assert "중복" in output.err
