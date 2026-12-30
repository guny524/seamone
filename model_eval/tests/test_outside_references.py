"""발화 밖의 글을 시간으로 확인하고 미표시 구간을 무음으로 간주하지 않는다."""

import json
import sys

import pytest

from seamone_research import bench_boundaries, compare_boundaries

SOURCE = {"wav_sha256": "e" * 64, "input_samples": 160_000, "sample_rate_hz": 16_000}
ENGINE = {
    "engine": "fake",
    "is_mock": True,
    "device": "cpu",
    "os": "macos",
    "arch": "aarch64",
    "language": "ko",
    "threads": 1,
}


def mark(start, end, kind="silence"):
    return {"start": start, "end": end, "kind": kind, "ref": ""}


def chunk(start, end, *segments):
    return {
        "start": start,
        "end": end,
        "segments": [{"start": a, "end": b, "text": text} for a, b, text in segments],
    }


def reports(full, detected, *, input_samples=SOURCE["input_samples"], **labels):
    recording = SOURCE | {"input_samples": input_samples}
    source = recording | {"utterances": [{"start": 30, "end": 40, "ref": "네"}]} | labels

    def evaluate(inputs, vad):
        pred = recording | ENGINE | {"chunks": inputs, "vad": vad}
        return bench_boundaries.evaluate(source, pred) | {
            "labels_sha256": "f" * 64,
            "predictions_sha256": "a" * 64,
        }

    return evaluate(full, None), evaluate(detected, "Silero")


@pytest.fixture
def sample():
    return reports(
        [chunk(0, 160_000, (30, 40, "네"), (0, 30, "감사합니다"), (41, 42, "예"))],
        [chunk(29, 43, (30, 40, "네"), (40, 41, "…"), (41, 42, "아뇨"))],
        non_speech=[mark(0, 30)],
    )


def test_zero_speech_errors_can_hide_both_confirmed_and_unverified_outputs(sample):
    full, detected = sample
    result = compare_boundaries.compare(full, detected)
    assert result["characters"]["speech"]["full"]["cer"] == 0
    assert result["characters"]["speech"]["detected"]["cer"] == 0
    assert full["outside_references"]["segments"] == [
        {"start": 0, "end": 30, "kind": "silence", "characters": 5},
        {"start": 41, "end": 42, "kind": "unverified", "characters": 1},
    ]
    outside = result["outside_references"]
    assert outside["labeled_samples"] == len(range(0, 30))
    assert outside["full"]["total"] == {"lines": 2, "characters": 6}
    assert outside["detected"]["total"] == {"lines": 1, "characters": 2}
    assert outside["delta"] == {
        "total": {"lines": -1, "characters": -4},
        "confirmed": {"lines": -1, "characters": -5},
        "unverified": {"lines": 0, "characters": 1},
    }
    for item in (*sample, result):
        assert "감사합니다" not in json.dumps(item, ensure_ascii=False)


def test_adjacent_markers_have_no_gap_and_one_line_is_never_split_across_kinds():
    full, detected = reports(
        [
            chunk(
                0,
                160_000,
                (0, 5, "하나"),
                (3, 10, "같음"),
                (8, 12, "두 종류"),
                (10, 15, "잡음"),
                (15, 19, "노래"),
                (18, 21, "빈틈"),
                (20, 30, " \u1100\u1161. "),
                (29, 31, "네"),
                (40, 41, "…"),
            )
        ],
        [],
        non_speech=[
            mark(0, 4),
            mark(4, 10),
            mark(10, 15, "noise"),
            mark(15, 19, "music"),
            mark(20, 30),
        ],
    )
    lines = full["outside_references"]["segments"]
    assert [line["kind"] for line in lines] == [
        "silence",
        "silence",
        "mixed",
        "noise",
        "music",
        "unverified",
        "silence",
    ]
    assert lines[-1]["characters"] == 1
    result = compare_boundaries.compare(full, detected)
    assert result["outside_references"]["labeled_samples"] == len(range(0, 19)) + len(range(20, 30))
    assert result["outside_references"]["full"]["confirmed"] == {"lines": 6, "characters": 12}
    assert result["outside_references"]["detected"]["total"] == {"lines": 0, "characters": 0}
    assert result["characters"]["speech"]["full"]["errors"] == 0


def test_unlabeled_is_not_silence_and_an_overlap_by_one_sample_belongs_to_speech():
    full, detected = reports(
        [chunk(0, 160_000, (0, 1, "미확인"), (5, 30, "밖"), (40, 41, "밖"), (39, 50, "네"))],
        [chunk(40, 41, (40, 41, "밖"))],
    )
    result = compare_boundaries.compare(full, detected)["outside_references"]
    assert result["labeled_samples"] == 0
    assert result["full"]["confirmed"] == {"lines": 0, "characters": 0}
    assert result["full"]["unverified"] == {"lines": 3, "characters": 5}
    assert result["detected"]["unverified"] == {"lines": 1, "characters": 1}


def test_overlapping_references_are_not_a_gap_and_duplicate_output_lines_count_separately():
    full, detected = reports(
        [chunk(0, 160_000, (0, 5, "가"), (0, 5, "가"), (11, 13, "나"), (49, 52, "다"))],
        [chunk(0, 5, (0, 5, "가"))],
        utterances=[
            {"start": 10, "end": 50, "ref": "가나다"},
            {"start": 10, "end": 11, "ref": "가"},
            {"start": 49, "end": 51, "ref": "다"},
        ],
        non_speech=[mark(0, 10, "noise")],
    )
    result = compare_boundaries.compare(full, detected)
    assert result["characters"]["speech"]["scored_references"] == 0
    assert result["outside_references"]["full"]["confirmed"] == {"lines": 2, "characters": 2}
    assert result["outside_references"]["delta"]["total"] == {"lines": -1, "characters": -1}


def test_last_sample_after_two_hours_is_measured_without_rounding():
    end = 7200 * 16_000 + 7
    full, detected = reports(
        [chunk(0, end - 1), chunk(end - 1, end, (end - 1, end, "끝"))],
        [chunk(0, end - 1)],
        non_speech=[mark(end - 1, end, "music")],
        input_samples=end,
    )
    assert full["outside_references"]["segments"][0]["start"] == end - 1
    result = compare_boundaries.compare(full, detected)
    assert result["outside_references"]["delta"]["confirmed"] == {"lines": -1, "characters": -1}


@pytest.mark.parametrize("side", [0, 1])
def test_an_old_report_does_not_turn_missing_counts_into_zero(sample, side):
    del sample[side]["outside_references"]
    result = compare_boundaries.compare(*sample)
    assert result["outside_references"] is None
    assert result["characters"]["speech"]["full"]["errors"] == 0
    del sample[1 - side]["outside_references"]
    assert "outside_references" not in compare_boundaries.compare(*sample)


@pytest.mark.parametrize(
    "markers",
    [
        None,
        {},
        [None],
        [mark(True, 3)],
        [mark(0, 0)],
        [mark(0, 160_001)],
        [mark(0, 31)],
        [mark(0, 6), mark(5, 10)],
        [mark(5, 6), mark(0, 5)],
        [mark(0, 5, "speech")],
        [mark(0, 5, "unknown")],
        [mark(0, 5, [])],
        [mark(0, 5) | {"ref": " "}],
        [mark(0, 5) | {"text": "숨김"}],
    ],
)
def test_refuse_invalid_non_speech_marks_even_when_there_is_no_output(markers):
    with pytest.raises(ValueError):
        reports([chunk(0, 160_000)], [], non_speech=markers)


@pytest.mark.parametrize(
    "patch",
    [
        {"start": True},
        {"start": 31, "end": 32},
        {"end": 31},
        {"characters": 0},
        {"characters": 1.5},
        {"characters": True},
        {"kind": "unverified"},
        {"text": "원문"},
    ],
)
def test_recheck_line_positions_and_types_even_when_only_one_side_has_counts(sample, patch):
    full, detected = sample
    del detected["outside_references"]
    full["outside_references"]["segments"][0].update(patch)
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)


def test_identical_hash_does_not_override_different_annotations(sample):
    full, detected = sample
    detected["outside_references"]["non_speech"] = [mark(0, 5)]
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)


@pytest.mark.parametrize(
    "bad", ["overcount", "none_for_speech", "wrong_chunk", "unsorted", "cross_cut"]
)
def test_outside_lines_must_fit_the_recorded_inputs_and_leave_room_for_speech(sample, bad):
    full, detected = sample
    lines = detected["outside_references"]["segments"]
    if bad == "overcount":
        lines.extend([lines[0], lines[0]])
    elif bad == "none_for_speech":
        lines.append(lines[0])
    elif bad == "wrong_chunk":
        lines[0].update(start=46, end=47)
    elif bad == "unsorted":
        full["outside_references"]["segments"].reverse()
    else:
        full, detected = reports([chunk(0, 10, (0, 10, "가")), chunk(10, 160_000)], [])
        full["outside_references"]["segments"][0]["end"] = 11
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)


@pytest.mark.parametrize("cut", [30, 35, 40, 41])
def test_input_with_no_text_on_speech_cannot_hide_an_outside_line(cut):
    full, detected = reports([chunk(0, cut, (0, 30, "아")), chunk(cut, 160_000)], [])
    assert compare_boundaries.compare(full, detected)["speech"]["changes"] == {"both_empty": 1}
    full["outside_references"]["segments"].clear()
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)


def test_comparison_rejects_raw_text_without_echoing_it(sample, tmp_path, monkeypatch, capsys):
    args = ["compare_boundaries"]
    sample[1]["outside_references"]["segments"][0]["text"] = "출력하면 안 되는 전사"
    for flag, run in zip(("full", "detected"), sample, strict=True):
        path = tmp_path / (flag + ".json")
        path.write_text(json.dumps(run), encoding="utf-8")
        args.extend(["--" + flag, str(path)])
    monkeypatch.setattr(sys, "argv", args)
    with pytest.raises(SystemExit):
        compare_boundaries.main()
    output = capsys.readouterr()
    assert not output.out and "출력하면 안 되는 전사" not in output.err
