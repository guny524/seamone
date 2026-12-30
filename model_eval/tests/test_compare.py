import math

import pytest

from seamone_research import paths
from seamone_research.cer import CerCounts, ratio_estimate
from seamone_research.compare import counts_on_common_prefix, paired_difference, pooled_rate
from seamone_research.data import load_eval_ids
from seamone_research.hypotheses import encode_row
from seamone_research.score import collect


def counts(errors: int, chars: int) -> CerCounts:
    return CerCounts(substitutions=errors, deletions=0, insertions=0, reference_chars=chars)


def test_ratio_estimate_of_one_utterance_has_no_standard_error():
    value, stderr = ratio_estimate([1], [4])

    assert value == pytest.approx(0.25)
    assert math.isnan(stderr)


def test_pooled_rate_matches_the_hand_calculation():
    rate, stderr = pooled_rate([counts(0, 4), counts(2, 4)])

    assert rate == pytest.approx(0.25)
    assert stderr == pytest.approx(0.25)


def test_paired_difference_is_negative_when_model_a_has_fewer_errors():
    delta, _ = paired_difference([counts(0, 4), counts(1, 4)], [counts(1, 4), counts(2, 4)])

    assert delta == pytest.approx(-0.25)


def test_paired_difference_standard_error_matches_the_hand_calculation():
    delta, stderr = paired_difference([counts(0, 4), counts(2, 4)], [counts(1, 4), counts(1, 4)])

    assert delta == pytest.approx(0.0)
    assert stderr == pytest.approx(0.25)


def test_paired_difference_of_identical_results_is_zero_with_no_spread():
    same = [counts(1, 4), counts(2, 5), counts(0, 3)]

    delta, stderr = paired_difference(same, same)

    assert delta == 0.0
    assert stderr == 0.0


def test_paired_difference_requires_the_same_denominator_per_utterance():
    with pytest.raises(ValueError, match="정답 글자 수"):
        paired_difference([counts(1, 4), counts(0, 2)], [counts(1, 2), counts(0, 4)])


@pytest.mark.parametrize(
    "calculate", [pooled_rate, lambda values: paired_difference(values, values)]
)
def test_no_shared_utterances_is_not_a_score(calculate):
    with pytest.raises(ValueError, match="정답 글자"):
        calculate([])


def save_hypotheses(model, rows):
    path = paths.hypothesis_path(model, "fleurs_ko")
    path.parent.mkdir(parents=True)
    ids = load_eval_ids()["sets"]["fleurs_ko"]["ids"]
    path.write_text(
        "".join(encode_row(ids[i], ref, ref, seconds) for i, (ref, seconds) in enumerate(rows)),
        encoding="utf-8",
    )


@pytest.mark.parametrize("calculate", [counts_on_common_prefix, collect])
@pytest.mark.parametrize(("ref", "seconds"), [("과자", 1.0), ("가 자.", 1.0), ("가자", 1.5)])
def test_same_id_with_different_reference_or_duration_is_rejected(
    tmp_path, monkeypatch, calculate, ref, seconds
):
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path)
    save_hypotheses("a", [("가자", 1.0)])
    save_hypotheses("b", [(ref, seconds)])
    with pytest.raises(ValueError, match=r"정답|길이"):
        calculate(["a", "b"], ["fleurs_ko"])


def test_normal_scoring_still_compares_the_shared_part_of_unequal_runs(tmp_path, monkeypatch):
    monkeypatch.setattr(paths, "RUN_DIR", tmp_path)
    save_hypotheses("a", [("가자", 1.0), ("다음", 2.0)])
    save_hypotheses("b", [("가자", 1.0)])
    summary = collect(["a", "b"], ["fleurs_ko"])
    assert [(score["n"], score["common_n"]) for score in summary] == [(2, 1), (1, 1)]
    paired = counts_on_common_prefix(["a", "b"], ["fleurs_ko"])
    assert paired["a"] == paired["b"] == [counts(0, 2)]
