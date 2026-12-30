"""긴 전사의 입력 구간이 바뀌어도 같은 정답끼리 글자 오류를 비교한다."""

import json
import sys

import pytest

from seamone_research import bench_boundaries, compare_boundaries

SOURCE = {"wav_sha256": "a" * 64, "sample_rate_hz": 16_000, "input_samples": 160_000}
ENGINE = {
    "engine": "fake",
    "is_mock": True,
    "threads": 1,
    "os": "macos",
    "arch": "aarch64",
    "language": "ko",
    "device": "cpu",
}


def ref(start, end, text, kind="speech"):
    return {"start": start, "end": end, "ref": text, "kind": kind}


def window(start, end, *lines):
    return {
        "start": start,
        "end": end,
        "segments": [{"start": a, "end": b, "text": text} for a, b, text in lines],
    }


def reports(references, full, detected, recording=SOURCE):
    labels = recording | {"utterances": references}

    def run(chunks, vad):
        result = bench_boundaries.evaluate(
            labels, recording | ENGINE | {"chunks": chunks, "vad": vad}
        )
        return result | {"labels_sha256": "b" * 64, "predictions_sha256": "c" * 64}

    return run(full, None), run(detected, "Silero")


@pytest.fixture
def shifted():
    return reports(
        [ref(10, 60, "회의는 금요일"), ref(65, 80, "네", "short_speech")],
        [
            window(0, 32, (10, 32, "회의는")),
            window(32, 160_000, (32, 60, "금요일"), (65, 80, "네")),
        ],
        [
            window(11, 20, (11, 20, "회")),
            window(22, 45, (22, 35, "의"), (35, 45, "금")),
            window(45, 60, (45, 60, "요일")),
        ],
    )


def test_one_reference_one_score_even_with_multiple_cuts_and_missing_audio(shifted):
    full, detected = shifted
    assert full["scored"]["cer"] == 0
    assert detected["scored"]["cer"] is None
    result = compare_boundaries.compare(full, detected)
    total = result["characters"]["speech"]
    assert total["scored_references"] == len(result["utterances"])
    assert total["reference_chars"] == len("회의는금요일네")
    assert total["full"]["cer"] == 0
    assert total["detected"] == {
        "substitutions": 0,
        "deletions": 2,
        "insertions": 0,
        "errors": 2,
        "cer": 2 / 7,
    }
    assert total["cer_delta"] == 2 / 7
    assert total["deletion_delta"] == len("는네")
    assert total["unscored"] == {}
    short = result["characters"]["short_speech"]
    assert short["reference_chars"] == 1 and short["detected"]["cer"] == 1
    first, second = result["utterances"]
    assert first["change"] == "both_overlap" and first["characters"]["deletion_delta"] == 1
    assert second["change"] == "lost_no_input" and second["characters"]["deletion_delta"] == 1
    assert "회의" not in json.dumps([full, detected, result], ensure_ascii=False)


def test_recovered_and_lost_characters_do_not_cancel_in_the_timeline():
    pair = reports(
        [ref(0, 8, "가나"), ref(9, 16, "눈"), ref(20, 30, "끝")],
        [window(0, 160_000, (0, 8, "가"), (9, 16, "눈"), (20, 30, "다"))],
        [window(0, 30, (0, 8, "가나"), (9, 16, "…"), (20, 30, "끝끝"))],
    )
    result = compare_boundaries.compare(*pair)
    first, second, third = result["utterances"]
    assert first["characters"]["deletion_delta"] == -1
    assert second["change"] == "lost_no_text" and second["characters"]["deletion_delta"] == 1
    assert third["characters"]["full"]["substitutions"] == 1
    assert third["characters"]["detected"]["insertions"] == 1
    assert result["characters"]["speech"]["deletion_delta"] == 0
    assert result["characters"]["speech"]["cer_delta"] == 0


def test_one_ambiguous_run_excludes_the_same_references_from_both_sides():
    pair = reports(
        [
            ref(0, 5, "네", "short_speech"),
            ref(6, 9, "아니요"),
            ref(10, 40, "큰"),
            ref(11, 15, "안"),
            ref(20, 25, "또"),
            ref(40, 45, "끝"),
        ],
        [window(0, 160_000, (0, 5, "네"), (6, 9, "아니요"), (40, 45, "끝"))],
        [window(0, 9, (0, 9, "네아니요")), window(40, 45, (40, 45, "끔"))],
    )
    result = compare_boundaries.compare(*pair)
    total = result["characters"]["speech"]
    assert total["scored_references"] == total["reference_chars"] == 1
    assert total["unscored"] == {"ambiguous_text": 2, "overlapping_references": 3}
    assert total["unscored_chars"] == len("네아니요큰안또")
    assert total["full"]["cer"] == 0 and total["detected"]["cer"] == 1
    assert result["utterances"][0]["characters"]["unscored"] == "ambiguous_text"
    assert result["utterances"][2]["characters"]["unscored"] == "overlapping_references"
    short = result["characters"]["short_speech"]
    assert short["scored_references"] == short["reference_chars"] == 0
    assert short["full"]["cer"] is None and short["detected"]["cer"] is None
    assert short["cer_delta"] is None and short["deletion_delta"] is None


def test_reference_order_normalization_and_strictly_touching_segments():
    pair = reports(
        [ref(10, 20, "가B!"), ref(20, 25, "네")],
        [window(0, 160_000, (20, 23, "네"), (8, 10, "밖"), (10, 20, "가 b"))],
        [
            window(0, 15, (10, 15, "ᄀ")),
            window(15, 30, (15, 18, "ᅡ"), (15, 16, "b"), (20, 25, "네"), (25, 27, "밖")),
        ],
    )
    result = compare_boundaries.compare(*pair)["characters"]["speech"]
    assert result["reference_chars"] == len("가b네")
    assert result["full"]["errors"] == result["detected"]["errors"] == 0


def test_a_very_long_line_cannot_hide_a_shorter_match_in_the_next_reference():
    pair = reports(
        [ref(0, 20, "가나"), ref(22, 26, "다")],
        [window(0, 160_000, (0, 21, "가"), (1, 3, "나"), (21, 22, "밖"), (22, 25, "다"))],
        [window(3, 30, (3, 15, "가나다라"), (21, 27, "다"))],
    )
    result = compare_boundaries.compare(*pair)["characters"]["speech"]
    assert result["full"]["errors"] == 0
    assert result["detected"]["insertions"] == len("다라")


def test_tiny_tail_after_two_hours_is_scored_without_rounding():
    end = 2 * 3600 * 16_000 + 7
    pair = reports(
        [ref(end - 1, end, "네")],
        [window(0, end, (end - 1, end, "네"))],
        [window(0, end - 1)],
        SOURCE | {"input_samples": end},
    )
    result = compare_boundaries.compare(*pair)
    assert result["utterances"][0]["end"] == end
    assert result["characters"]["speech"]["deletion_delta"] == 1


@pytest.mark.parametrize("side", [0, 1])
def test_legacy_runs_keep_their_coverage_without_inventing_an_error_rate(shifted, side):
    for row in shifted[side]["coverage"]["utterances"]:
        del row["characters"]
    result = compare_boundaries.compare(*shifted)
    assert result["characters"] is None
    assert result["short_speech"]["dropped_inputs"] == 1
    for row in shifted[1 - side]["coverage"]["utterances"]:
        del row["characters"]
    legacy = compare_boundaries.compare(*shifted)
    assert "characters" not in legacy
    assert result["utterances"] == legacy["utterances"]


@pytest.mark.parametrize("side", [0, 1])
@pytest.mark.parametrize(
    ("field", "bad"),
    [
        ("deletions", False),
        ("insertions", -1),
        ("substitutions", 7),
        ("hypothesis_chars", 0),
        ("reference_chars", 2.5),
        ("unscored", "ambiguous_text"),
        ("raw", "비공개 전사문"),
    ],
)
def test_refuses_impossible_edits_and_unknown_fields_on_either_side(shifted, side, field, bad):
    shifted[side]["coverage"]["utterances"][0]["characters"][field] = bad
    with pytest.raises(ValueError):
        compare_boundaries.compare(*shifted)


def test_refuses_missing_scores_and_different_reference_lengths_even_under_one_digest(shifted):
    rows = shifted[1]["coverage"]["utterances"]
    edited = rows[0].pop("characters")
    with pytest.raises(ValueError):
        compare_boundaries.compare(*shifted)
    rows[0]["characters"] = edited | {"reference_chars": 7, "hypothesis_chars": 6}
    with pytest.raises(ValueError):
        compare_boundaries.compare(*shifted)


def test_rejects_a_nonempty_hypothesis_for_skipped_audio_without_leaking_text(
    shifted, tmp_path, capsys, monkeypatch
):
    detected = shifted[1]["coverage"]["utterances"][1]["characters"]
    detected.update(deletions=0, hypothesis_chars=1)
    args = ["compare_boundaries"]
    for key, obj in zip(("full", "detected"), shifted, strict=True):
        path = tmp_path / f"{key}.json"
        path.write_text(json.dumps(obj | {"raw": "확인하면 안 되는 원문"}))
        args.extend([f"--{key}", str(path)])
    monkeypatch.setattr(sys, "argv", args)
    with pytest.raises(SystemExit):
        compare_boundaries.main()
    stream = capsys.readouterr()
    assert not stream.out and "확인하면 안 되는 원문" not in stream.err
