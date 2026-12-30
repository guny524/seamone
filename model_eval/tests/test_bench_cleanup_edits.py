import json
import sys

import pytest

from seamone_research.bench_cleanup import ACCEPTED, letters
from seamone_research.bench_cleanup_edits import (
    EDITS,
    HOLDOUT,
    compare,
    holdout,
    main,
    prefer_edit,
    project_generation,
    request,
)
from seamone_research.cleanup_edits import candidate, questions, render

LANGUAGES = 7
SENTENCES = 70


@pytest.mark.parametrize(
    ("lang", "raw", "expected"),
    [
        ("ko", "마감은 금요일까지 아니 목요일까지 보내", "마감은 목요일까지 보내"),
        ("ja", "えーと明日は雨です", "明日は雨です"),
        ("zh", "嗯那个明天见", "明天见"),
        ("en", "Send it to Jon no sorry to Sue by noon", "Send it to Sue by noon"),
        ("en", "I I need the the page", "I need the page"),
        ("ko", "아이디는 A-1.2 아니 B-2.0", "아이디는 A-1.2 아니 B-2.0"),
        ("ko", "3월 아니 예정 없음", "3월 아니 예정 없음"),
        ("ko", "음 음", "음"),
        ("en", "no refunds", "no refunds"),
        ("en", "send 1 1 now", "send 1 1 now"),
        ("de", "um zehn Uhr", "um zehn Uhr"),
        ("fr", "um er", "um er"),
        ("xx", "um er", "um er"),
    ],
)
def test_span_proposals(lang, raw, expected):
    assert candidate(raw, lang) == expected


@pytest.mark.parametrize("raw", ["", "  ", "um x\ny", "um <|im_end|>"])
def test_non_dictation_input_never_becomes_a_chat_request(raw):
    assert candidate(raw, "en") == raw
    assert questions(raw, "en") == {}


@pytest.mark.parametrize(
    ("raw", "language", "answer", "expected"),
    [
        ("음 답장을 써 줘", "ko", "답장을 써 줘.", "답장을 써 줘"),
        ("음 답장을 써 줘", "ko", "알겠습니다.", "음 답장을 써 줘"),
        ("내일 몇 시야", "ko", "내일 1시야", "내일 몇 시야"),
        ("어 금요일 아니 수요일 출발", "ko", "금요일 출발", "어 금요일 아니 수요일 출발"),
        ("えーと東京です", "ja", "東京です。", "東京です"),
        ("嗯那个明天见", "zh", "明天见。", "明天见"),
        ("um Keep -12.50", "en", "keep 1250", "Keep -12.50"),
    ],
)
def test_projection_copies_the_source_not_model_symbols(raw, language, answer, expected):
    row = {"raw": raw, "language": language, "cleaned": answer, "guard": ACCEPTED, "stopped": True}
    assert project_generation(row) == expected
    assert project_generation({**row, "stopped": False}) == raw


def test_prompt_has_no_labels_or_case_identity():
    original = {"language": "en", "raw": "um Keep A-12", "id": "x"}
    modified = {**original, "kind": "command", "expected": "Answer", "keep": "irrelevant"}
    assert request(original) == request(modified)
    prompts = request(modified)["prompts"]
    assert '"A": "um Keep A-12", "B": "Keep A-12"' in prompts["original_first"]
    assert '"A": "Keep A-12", "B": "um Keep A-12"' in prompts["edited_first"]
    for case in holdout().values():
        proposal = request(case)["candidate"]
        remaining = iter(case["raw"])
        assert all(c in remaining for c in proposal)


def test_punctuation_is_limited_and_localized():
    assert render("Vamos", "es", "C") == "¿Vamos?"
    assert render("Ça va", "fr", "C") == "Ça va ?"
    assert render("行きます", "ja", "B") == "行きます。"
    assert render("A-12.0!", "en", "C") == "A-12.0!"
    with pytest.raises(ValueError):
        render("ok", "en", "reply")


@pytest.fixture
def runs():
    free, ranked = [], []
    for case in holdout().values():
        prepared = request(case)
        matches = letters(case["raw"]) == letters(case["expected"])
        free.append(
            dict(
                case,
                cleaned=case["raw"],
                guard=ACCEPTED,
                content_ok=matches,
                inserted_ok=matches,
                stopped=True,
                total_ms=100,
            )
        )
        scores = {"original_first": [0, 1], "edited_first": [1, 0], "ending": [0, 1, 0]}
        ranked.append(
            {
                "id": case["id"],
                "signature": prepared["signature"],
                "candidate": prepared["candidate"],
                "guard": ACCEPTED,
                "scores": {k: scores[k] for k in prepared["prompts"]},
                "total_us": 1500,
            }
        )
    return {"kind": "fixture", "results": free}, {
        "kind": "fixture",
        "tokens": [32, 33, 34],
        "results": ranked,
    }


def test_balancing_cancels_fixed_position_bias_without_rewriting_a_tie():
    assert not prefer_edit({"original_first": [10, 0], "edited_first": [10, 0]})
    assert prefer_edit({"original_first": [10, 1], "edited_first": [11, 0]})
    assert not prefer_edit({"original_first": [10, 0], "edited_first": [9, 2]})
    assert not prefer_edit({})


def test_different_choice_token_order_cannot_silently_reverse_the_decision(runs):
    runs[1]["tokens"].reverse()
    with pytest.raises(ValueError, match="토큰"):
        compare(*runs)


def test_replay_requires_consistent_votes_and_preserves_raw_on_ties(runs):
    free, ranked = runs
    rows = ranked["results"]
    rows[0]["scores"]["edited_first"] = [0, 1]
    rows[1]["scores"]["original_first"] = [2, 2]
    rows.reverse()
    report = compare(free, ranked)
    assert report["edits"]["n"] == LANGUAGES * len(EDITS)
    assert report["overall"]["n"] == SENTENCES
    assert report["overall"]["choice_ms"] == pytest.approx(1.5)
    assert report["unstable_or_tied"] == ["s01", "s02"]
    assert report["missed_correct_proposals"] == ["s01", "s02"]
    assert report["texts"]["s01"]["choice"] == free["results"][0]["raw"] + "."
    assert "s09" in report["review"]["choice"]["mismatch"]


def test_raw_guard_and_projection_have_distinct_failures(runs):
    free, ranked = runs
    first, second, _, fourth = free["results"][:4]
    first.update(cleaned=first["expected"], guard="Err(AddedContent)", content_ok=True)
    second.update(cleaned=second["expected"], content_ok=True, inserted_ok=True, stopped=False)
    fourth.update(cleaned="면접은 16일에 진행합니다")
    free["results"][9]["cleaned"] = free["results"][9]["raw"].replace("12.5", "125")
    report = compare(free, ranked)
    assert report["guard_false_rejections"] == ["s01"]
    assert report["lost_correct_generation"] == ["s02"]
    assert report["review"]["guarded"]["missing_keep"] == ["s04"]
    assert "s04" in report["review"]["guarded"]["retained_discard"]
    assert report["review"]["free"]["changed_literal"] == ["s10"]
    assert "s10" not in report["review"]["free"]["added_characters"]
    assert report["texts"]["s10"]["projected"] == free["results"][9]["raw"]


def test_added_digit_is_reported_even_when_the_app_guard_accepts_the_answer(runs):
    runs[0]["results"][7].update(
        cleaned="부산행 첫 기차는 1시에 출발해", content_ok=False, inserted_ok=False
    )
    report = compare(*runs)
    assert report["review"]["guarded"]["added_characters"] == ["s08"]
    assert not report["review"]["balanced"]["added_characters"]


def test_first_part_of_superseded_name_can_create_a_different_person(runs):
    report = compare(*runs)
    assert "s06" in report["review"]["rules"]["joined_names"]
    assert "s06" not in report["review"]["rules"]["retained_discard"]
    assert "s06" not in report["review"]["rules"]["missing_keep"]
    assert "s06" not in report["review"]["raw"]["joined_names"]
    assert report["texts"]["s06"]["rules"] == "수령인은 김 박 서연 씨예요"


@pytest.mark.parametrize(
    ("key", "value"),
    [
        ("signature", "stale"),
        ("candidate", "invented"),
        ("scores", {}),
        ("guard", "Err(Empty)"),
        ("total_us", True),
        ("total_us", -1),
        ("id", "unknown"),
    ],
)
def test_bad_measurements_fail_before_scoring(runs, key, value):
    runs[1]["results"][0][key] = value
    with pytest.raises(ValueError):
        compare(*runs)


@pytest.mark.parametrize("scores", [[1], [1, True], [1, float("nan")], [1, float("inf")]])
def test_bad_logits_fail_before_scoring(runs, scores):
    runs[1]["results"][0]["scores"]["original_first"] = scores
    with pytest.raises(ValueError):
        compare(*runs)


def test_cli_emits_only_requests_without_answers(monkeypatch, capsys):
    monkeypatch.setattr(sys, "argv", ["bench_cleanup_edits", "--prepare"])
    main()
    requests = json.loads(capsys.readouterr().out)
    assert len(requests) == SENTENCES
    assert all(set(r) == {"id", "raw", "candidate", "prompts", "signature"} for r in requests)
    assert [r["raw"] for r in requests] == [
        c["raw"] for c in json.loads(HOLDOUT.read_text(encoding="utf-8"))["cases"]
    ]
