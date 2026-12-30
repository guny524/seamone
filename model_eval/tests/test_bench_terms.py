import hashlib
import json
import sys
import unicodedata

import pytest

from seamone_research import bench_terms
from seamone_research.data import load_eval_ids
from seamone_research.hypotheses import encode_row, measurement_config
from seamone_research.models import MODEL_SPECS


def counts(reference, hypothesis, group="quantity"):
    return bench_terms.score_terms([(reference, hypothesis)])["terms"][group]


@pytest.mark.parametrize(
    ("reference", "hypothesis", "total"),
    [
        ("400년과 1100년", "사백 년과 천백년", 2),
        ("1940년 8월 15일", "천구백사십년 팔월 십오일", 3),
        ("25~30년", "25에서 30년", 1),
        ("오후 10 - 11시", "오후 열 시에서 열한 시", 1),
        ("2명이 다섯 경기", "두 명이 5경기", 2),
        ("15미터 80 km 4만 명", "15m 팔십 킬로미터 사만명이", 3),
    ],
)
def test_equivalent_value_and_unit_do_not_imply_exact_display(reference, hypothesis, total):
    assert counts(reference, hypothesis) == {
        "reference": total,
        "matched": total,
        "verbatim": 0,
        "unmatched_reference": 0,
        "unmatched_hypothesis": 0,
    }


@pytest.mark.parametrize(
    ("reference", "hypothesis"),
    [
        ("20명", "120명"),
        ("20명", "백 이십 명"),
        ("두 번", "열 두 번"),
        ("다섯 경기", "열 다섯 경기"),
        ("2명", "스물 두 명"),
        ("20명", "20년"),
        ("100년", "1,100년"),
        ("100년", "수백 년"),
        ("100년", "수 백 년"),
        ("100년", "몇 백 년"),
        ("100년", "천 백 년"),
        ("15미터", "15mm"),
        ("15미터", "15m/s"),
        ("15미터", "15m / s"),
        ("15미터", "15미터 / 초"),
        ("15미터", "0.15m"),
        ("15미터", "-15m"),
        ("15미터", "- 15m"),
        ("15미터", "\u2212 15미터"),
        ("15미터", "10\uff5e15m"),
        ("15미터", "10\u223c15m"),
        ("15미터", "15m \u223c 30m"),
        ("15미터", "10\u201315m"),
        ("15미터", "10 ~ 15m"),
        ("15미터", "15m ~ 30m"),
        ("80 km", "80kg"),
        ("25~30년", "30에서 25년"),
    ],
)
def test_other_values_units_and_substrings_do_not_count(reference, hypothesis):
    result = counts(reference, hypothesis)
    assert result["unmatched_reference"] == 1
    assert result["matched"] == result["verbatim"] == 0


def test_names_keep_duplicates_and_never_span_utterances():
    pairs = [
        ("라카 싱은 라주 칸델왈과 라카 싱을", "라카싱은 라주 칸델왈과"),
        ("확인", "라카 싱"),
    ]
    assert bench_terms.score_terms(pairs)["terms"]["person"] == {
        "reference": 3,
        "matched": 2,
        "verbatim": 1,
        "unmatched_reference": 1,
        "unmatched_hypothesis": 1,
    }


def test_order_matters_and_exact_display_breaks_alignment_ties():
    swapped = counts("2명 20명", "20명 2명")
    assert swapped["matched"] == swapped["unmatched_reference"] == 1
    assert swapped["unmatched_hypothesis"] == 1
    repeated = counts("두 명", "2명 두 명")
    assert repeated["verbatim"] == repeated["matched"] == 1
    assert repeated["unmatched_hypothesis"] == 1


def test_latin_name_requires_the_complete_expression_but_tolerates_case_and_word_spacing():
    result = counts("ASUS Eee PC는 IT Month에서", "Asus EPC는 ITMonth에서", "latin_name")
    assert result == {
        "reference": 2,
        "matched": 1,
        "verbatim": 0,
        "unmatched_reference": 1,
        "unmatched_hypothesis": 0,
    }
    assert counts("USOC와 TMZ", "xUSOC와 TMZx", "latin_name")["matched"] == 0
    assert counts("80 km (50 mi)", "km", "latin_name")["reference"] == 0


def test_parenthetical_reference_units_and_outside_digits_are_visible_separately():
    score = bench_terms.score_terms([("80 km (50 mi)", "80km 300달러")])
    assert score["terms"]["quantity"]["matched"] == 1
    assert score["terms"]["note_quantity"]["unmatched_reference"] == 1
    assert score["uncovered_digit_runs"] == {"reference": 0, "hypothesis": 1}


def test_calendar_units_survive_following_particles():
    score = bench_terms.score_terms([("400년경에 3월까지이다.", "사백 년 경에 3월까지이다.")])
    assert score["terms"]["quantity"] == {
        "reference": 2,
        "matched": 2,
        "verbatim": 1,
        "unmatched_reference": 0,
        "unmatched_hypothesis": 0,
    }
    assert score["uncovered_digit_runs"] == {"reference": 0, "hypothesis": 0}


@pytest.mark.parametrize(
    ("reference", "hypothesis", "total", "verbatim"),
    [
        ("400년과 1100년", "사백 년과 천 백 년", 2, 0),
        ("8월 15일", "8월15일", 2, 2),
        ("1940년 8월 15일", "천구백사십년팔월십오일", 3, 0),
        ("2017년 3월까지이다", "2017년3월까지이다", 2, 2),
        ("15일 두 번", "십오일 두 번", 2, 1),
        ("8월 15일 2명", "팔월십오일 두 명", 3, 0),
    ],
)
def test_number_components_are_not_split_into_other_values(reference, hypothesis, total, verbatim):
    for pair in [(reference, hypothesis), (hypothesis, reference)]:
        result = bench_terms.score_terms([pair])
        assert result["terms"]["quantity"] == {
            "reference": total,
            "matched": total,
            "verbatim": verbatim,
            "unmatched_reference": 0,
            "unmatched_hypothesis": 0,
        }
        assert result["uncovered_digit_runs"] == {"reference": 0, "hypothesis": 0}


def test_typographic_quotes_are_valid_boundaries_in_both_texts():
    assert counts("“TMZ”는", "TMZ는", "latin_name")["verbatim"] == 1
    assert counts("USOC는", "\u2018USOC\u2019는", "latin_name")["verbatim"] == 1


@pytest.mark.parametrize(
    ("excluded", "digits"),
    [("십사일\u223c십오일", 0), ("14\u223c15일", 2), ("십사일~십오일", 0), ("- 15일", 1)],
)
def test_ignored_endpoints_do_not_hide_the_next_quantity(excluded, digits):
    utterance = f"{excluded} 두 번"
    for source, target, remaining in [
        (utterance, "두 번", {"reference": digits, "hypothesis": 0}),
        ("두 번", utterance, {"reference": 0, "hypothesis": digits}),
    ]:
        result = bench_terms.score_terms([(source, target)])
        assert result["terms"]["quantity"] == {
            "reference": 1,
            "matched": 1,
            "verbatim": 1,
            "unmatched_reference": 0,
            "unmatched_hypothesis": 0,
        }
        assert result["uncovered_digit_runs"] == remaining


def test_all_declared_forms_map_to_one_entry_without_losing_digits():
    for group, entries in bench_terms.LEXICON.items():
        for canonical, *aliases in entries:
            for variant in [canonical, *aliases]:
                score = bench_terms.score_terms([(canonical, variant)])
                assert score["terms"][group]["matched"] == 1, variant
                assert score["uncovered_digit_runs"] == {"reference": 0, "hypothesis": 0}


def test_empty_transcript_and_nfc():
    assert counts("올리버 색스는", "", "person")["unmatched_reference"] == 1
    name = "도널드 트럼프"
    assert counts(name, unicodedata.normalize("NFD", name), "person")["verbatim"] == 1


@pytest.fixture
def archive(tmp_path, monkeypatch):
    ids = load_eval_ids()["sets"]["fleurs_ko"]["ids"]
    clips = 19
    model = "whisper-small"
    reference = "올리버 색스는 400년"
    records = [[name, reference, 16_000] for name in ids[:clips]]
    digest = hashlib.sha256(json.dumps(records, ensure_ascii=False, separators=(",", ":")).encode())
    monkeypatch.setitem(bench_terms.REFERENCE_SHA256, clips, digest.hexdigest())
    folder = tmp_path / model
    folder.mkdir()
    config = measurement_config(model, MODEL_SPECS[model], "fleurs_ko", "cpu", "float32", ids)
    (folder / "fleurs_ko.config.json").write_text(json.dumps(config), encoding="utf-8")
    rows = [encode_row(name, reference, "올리버색스는 사백 년", 1.0) for name in ids[:clips]]
    path = folder / "fleurs_ko.jsonl"
    path.write_text("".join(rows), encoding="utf-8")
    args = ["bench_terms", "--models", model, "--hyp-dir", str(tmp_path), "--clips", str(clips)]
    monkeypatch.setattr(sys, "argv", args)
    return path


def test_cli_keeps_text_private_and_inputs_unchanged(archive, capsys):
    before = archive.read_bytes()
    bench_terms.main()
    output = capsys.readouterr().out
    report = json.loads(output)
    terms = report["models"]["whisper-small"]["terms"]
    assert terms["person"]["matched"] == terms["quantity"]["matched"] == report["clips"]
    assert terms["quantity"]["verbatim"] == 0
    assert terms["latin_name"]["reference"] == 0
    assert "올리버" not in output and "사백" not in output and "400년" not in output
    assert archive.read_bytes() == before


@pytest.mark.parametrize("case", ["wrong_reference", "short_prefix", "wrong_model"])
def test_cli_declines_unverified_comparisons(archive, capsys, case):
    if case == "wrong_model":
        path = archive.with_suffix(".config.json")
        path.write_text(json.dumps(json.loads(path.read_text()) | {"model": "wrong"}))
    elif case == "short_prefix":
        archive.write_bytes(archive.read_bytes()[:-8])
    else:
        archive.write_text(archive.read_text().replace("400년", "100년"))
    before = archive.read_bytes()
    with pytest.raises(SystemExit):
        bench_terms.main()
    assert not capsys.readouterr().out
    assert archive.read_bytes() == before
