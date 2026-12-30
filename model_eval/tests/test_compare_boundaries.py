"""같은 녹음에서 발화 감지만 바꾼 두 전사 보고서를 대조한다."""

import hashlib
import json
import sys

import pytest

from seamone_research import bench_boundaries, compare_boundaries

RECORDING = {"sample_rate_hz": 16_000, "input_samples": 160_000, "wav_sha256": "a" * 64}
MOCK = {
    "engine": "fake",
    "is_mock": True,
    "threads": 1,
    "device": "cpu",
    "os": "macos",
    "arch": "aarch64",
    "language": "ko",
}
WHISPER = {
    "engine": "whisper-small",
    "is_mock": False,
    "model": "small",
    "backend": "whisper.cpp",
    "model_sha256": "b" * 64,
}


def reference(start, end, kind="speech"):
    return {"start": start, "end": end, "kind": kind, "ref": "비공개 정답"}


def chunk(start, end, *lines):
    segments = [{"start": a, "end": b, "text": "비공개 전사"} for a, b in lines]
    return {"start": start, "end": end, "segments": segments}


def digest(data):
    return hashlib.sha256(json.dumps(data).encode()).hexdigest()


def reports(references, full, detected, recording=RECORDING, engine=MOCK, times=(None, None)):
    labels = recording | {"utterances": references}

    def report(vad, chunks, timing):
        trial = recording | engine | {"vad": vad, "chunks": chunks}
        if timing is not None:
            trial["timing"] = timing
        return bench_boundaries.evaluate(labels, trial) | {
            "labels_sha256": digest(labels),
            "predictions_sha256": digest(trial),
        }

    return report(None, full, times[0]), report("Silero", detected, times[1])


@pytest.fixture
def timed_pair():
    return reports(
        [reference(20_000, 40_000)],
        [chunk(0, 160_000, (20_000, 40_000))],
        [chunk(16_000, 48_000, (20_000, 40_000))],
        times=(
            {"vad_ns": 0, "transcription_ns": 4_000_000_000},
            {"vad_ns": 2_000_000_000, "transcription_ns": 3_000_000_000},
        ),
    )


def test_reducing_input_can_still_increase_total_elapsed_time(timed_pair):
    result = compare_boundaries.compare(*timed_pair)
    assert result["skipped_seconds"] == 10 - 2
    timing = result["timing"]
    assert (timing["full"]["processing_secs"], timing["detected"]["processing_secs"]) == (4, 5)
    assert timing["processing_delta_secs"] == 1
    assert timing["detected"]["rtf"] == 5 / 10
    assert timing["detected"]["speed_x"] == 10 / 5


def test_time_difference_keeps_a_one_nanosecond_gain_when_nothing_was_transcribed():
    elapsed_ns = 2**54
    pair = reports(
        [reference(0, 10_000)],
        [chunk(0, 160_000)],
        [],
        times=(
            {"vad_ns": 0, "transcription_ns": elapsed_ns},
            {"vad_ns": elapsed_ns - 1, "transcription_ns": 0},
        ),
    )
    timing = compare_boundaries.compare(*pair)["timing"]
    assert timing["processing_delta_secs"] == -1 / 1_000_000_000


def test_missing_timing_is_not_zero(timed_pair):
    full, detected = timed_pair
    del detected["timing"]
    assert compare_boundaries.compare(full, detected)["timing"] == {
        "full": full["timing"],
        "detected": None,
        "processing_delta_secs": None,
    }
    del full["timing"]
    assert "timing" not in compare_boundaries.compare(full, detected)


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("transcription_ns", 1),
        ("vad_ns", 0),
        ("processing_secs", 3),
        ("selected_secs", 10),
        ("audio_secs", 2),
        ("speed_x", 1),
        ("rtf", float("nan")),
    ],
)
def test_recomputes_elapsed_times_before_comparison(timed_pair, field, value):
    timed_pair[1]["timing"][field] = value
    with pytest.raises(ValueError):
        compare_boundaries.compare(*timed_pair)


@pytest.fixture
def paired():
    return reports(
        [
            reference(0, 10_000, "short_speech"),
            reference(10_000, 25_000, "short_speech"),
            reference(25_000, 40_000),
            reference(45_000, 48_000),
            reference(50_000, 55_000),
            reference(90_000, 100_000),
        ],
        [
            chunk(0, 60_000, (5, 10), (14_000, 15_000), (46_000, 47_000)),
            chunk(60_000, 160_000, (91_000, 92_000)),
        ],
        [
            chunk(12_000, 26_000, (25_000, 26_000)),
            chunk(26_000, 48_000, (46_000, 47_000)),
            chunk(90_000, 100_000, (91_000, 92_000)),
        ],
    )


def test_compare_uses_reference_times_not_chunk_pairs_or_boundary_scores(paired):
    result = compare_boundaries.compare(*paired)
    selected = (48_000 - 12_000) + (100_000 - 90_000)
    assert result["input_samples"] == RECORDING["input_samples"]
    assert result["selected_samples"] == selected
    assert result["skipped_seconds"] == (RECORDING["input_samples"] - selected) / 16_000
    assert result["speech"] == {
        "references": 6,
        "dropped_inputs": 2,
        "partial_inputs": 1,
        "changes": {
            "lost_no_input": 1,
            "lost_no_text": 1,
            "gained": 1,
            "both_empty": 1,
            "both_overlap": 2,
        },
    }
    assert result["short_speech"] == {
        "references": 2,
        "dropped_inputs": 1,
        "partial_inputs": 1,
        "changes": {"lost_no_input": 1, "lost_no_text": 1},
    }
    assert result["utterances"][1] == {
        "start": 10_000,
        "end": 25_000,
        "kind": "short_speech",
        "selected_samples": 13_000,
        "full_status": "text_overlap",
        "detected_status": "no_text",
        "change": "lost_no_text",
        "characters": {
            "reference_chars": 5,
            "full": {"hypothesis_chars": 5, "substitutions": 2, "deletions": 0, "insertions": 0},
            "detected": {
                "hypothesis_chars": 0,
                "substitutions": 0,
                "deletions": 5,
                "insertions": 0,
            },
            "deletion_delta": 5,
        },
    }
    across_inputs = result["utterances"][2]
    assert across_inputs["selected_samples"] == across_inputs["end"] - across_inputs["start"]
    assert "cer" not in result


def test_cli_reports_only_timing_and_identity(paired, tmp_path, monkeypatch, capsys):
    args = ["compare_boundaries"]
    for name, report in zip(("full", "detected"), paired, strict=True):
        path = tmp_path / f"{name} run.json"
        path.write_text(json.dumps(report | {"extra": "자료 원문"}), encoding="utf-8-sig")
        args.extend([f"--{name}", str(path)])
    monkeypatch.setattr(sys, "argv", args)
    compare_boundaries.main()
    output = capsys.readouterr().out
    result = json.loads(output)
    assert "비공개" not in output and "자료 원문" not in output
    assert result["is_mock"] is True
    assert result["labels_sha256"] == paired[0]["labels_sha256"]
    assert result["full_predictions_sha256"] == paired[0]["predictions_sha256"]
    assert result["detected_predictions_sha256"] == paired[1]["predictions_sha256"]
    assert result["vad"] == "Silero"
    path.write_text('{"vad":"자료 원문","vad":false}', encoding="utf-8")
    with pytest.raises(SystemExit):
        compare_boundaries.main()
    stream = capsys.readouterr()
    assert not stream.out and "중복" in stream.err and "자료 원문" not in stream.err


def test_ambiguous_lines_in_either_direction_are_not_counted_as_lost_or_gained():
    full, detected = reports(
        [reference(0, 10), reference(10, 20), reference(40, 55), reference(50, 60)],
        [chunk(0, 160_000, (5, 11))],
        [chunk(40, 60, (40, 60))],
    )
    report = compare_boundaries.compare(full, detected)
    assert report["speech"] == {
        "references": 4,
        "dropped_inputs": 2,
        "partial_inputs": 0,
        "changes": {"ambiguous": 4},
    }
    assert report["short_speech"]["references"] == 0
    only_input = detected["input_ranges"][0]
    assert report["selected_samples"] == only_input["end"] - only_input["start"]
    assert report["skipped_samples"] == {"inside_references": 20, "outside_references": 159_960}


def test_nested_and_overlapping_labels_count_time_once_even_when_inputs_have_gaps():
    full, detected = reports(
        [reference(5, 30), reference(10, 20), reference(25, 45), reference(45, 50)],
        [chunk(0, 160_000)],
        [chunk(0, 6), chunk(12, 14), chunk(40, 55)],
    )
    result = compare_boundaries.compare(full, detected)
    assert result["skipped_samples"] == {"inside_references": 32, "outside_references": 159_945}
    skipped = sum(result["skipped_samples"].values())
    assert skipped + result["selected_samples"] == result["input_samples"]


def test_lost_and_gained_are_both_visible_when_the_total_number_of_empty_lines_is_unchanged():
    full, detected = reports(
        [reference(10, 20), reference(30, 40)],
        [chunk(0, 160_000, (10, 20))],
        [chunk(30, 40, (30, 40))],
    )
    result = compare_boundaries.compare(full, detected)
    assert result["speech"]["changes"] == {"lost_no_input": 1, "gained": 1}
    assert [row["start"] for row in result["utterances"]] == [10, 30]


def test_dropped_final_sample_after_two_hours_is_not_rounded_or_ignored():
    end = 16_000 * 7200 + 7
    full, detected = reports(
        [reference(end - 1, end, "short_speech")],
        [chunk(0, end, (end - 1, end))],
        [],
        RECORDING | {"input_samples": end},
        MOCK | WHISPER,
    )
    result = compare_boundaries.compare(full, detected)
    assert result["is_mock"] is False and result["model_sha256"] == WHISPER["model_sha256"]
    assert result["selected_samples"] == 0
    assert result["short_speech"]["changes"] == {"lost_no_input": 1}
    assert result["utterances"][0]["end"] == end


@pytest.mark.parametrize(
    "settings",
    [
        {"wav_sha256": "d" * 64},
        {"labels_sha256": "d" * 64},
        {"sample_rate_hz": 8000},
        {"input_samples": 159_999},
        {"is_mock": False},
        {"normalization": "v0"},
        {"language": "auto"},
        {"device": "gpu"},
        {"arch": "x86_64"},
        {"os": "linux"},
        {"predictions_sha256": "짧음"},
        {"vad": None},
        WHISPER,
    ],
)
def test_refuses_different_conditions_and_invalid_metadata(paired, settings):
    full, detected = paired
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected | settings)


@pytest.mark.parametrize(
    "settings",
    [{"model_sha256": "d" * 64}, {"model": "other"}, {"backend": "other"}, {"threads": 2}],
)
def test_real_engine_requires_identical_weights_backend_and_threads(paired, settings):
    full, detected = paired
    with pytest.raises(ValueError):
        compare_boundaries.compare(full | WHISPER, detected | WHISPER | settings)


def test_full_run_must_cover_the_whole_recording_and_have_detection_off(paired):
    full, detected = paired
    with pytest.raises(ValueError):
        compare_boundaries.compare(detected, full)
    with pytest.raises(ValueError, match="일부가 빠졌다"):
        compare_boundaries.compare(detected | {"vad": None}, detected)


@pytest.mark.parametrize(
    "settings",
    [
        {"chunks": True},
        {"selected_samples": 27},
        {"coverage": []},
        {"input_ranges": [{}]},
    ],
)
def test_refuses_incomplete_or_inconsistent_reports(paired, settings):
    full, detected = paired
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected | settings)


def test_aggregate_must_agree_with_positions_and_input_counts(paired):
    full, detected = paired
    detected["coverage"]["short_speech"]["partial_input"] = 0
    with pytest.raises(ValueError, match="합계"):
        compare_boundaries.compare(full, detected)


def test_two_valid_reports_cannot_compare_different_label_positions_under_one_digest():
    full, _ = reports([reference(0, 5)], [chunk(0, 160_000)], [])
    _, detected = reports([reference(2, 7)], [chunk(0, 160_000)], [])
    detected["labels_sha256"] = full["labels_sha256"]
    with pytest.raises(ValueError, match="시각"):
        compare_boundaries.compare(full, detected)


def test_refuses_a_line_when_only_other_windows_produced_text(paired):
    full, detected = paired
    detected["input_ranges"][-1]["nonempty_segments"] = 0
    with pytest.raises(ValueError, match="전사 줄"):
        compare_boundaries.compare(full, detected)


@pytest.mark.parametrize("corrupt_full", [True, False])
@pytest.mark.parametrize(
    "references",
    [
        [reference(0, 10)],
        [reference(0, 30)],
        [reference(0, 5), reference(5, 10)],
        [reference(0, 6), reference(2, 4), reference(5, 10)],
    ],
)
def test_refuses_text_inside_time_reported_entirely_blank(references, corrupt_full):
    windows = [chunk(0, 10, (0, 10)), chunk(10, 160_000)]
    full, detected = reports(references, windows, windows)
    compare_boundaries.compare(full, detected)
    corrupted = full if corrupt_full else detected
    coverage = corrupted["coverage"]
    for row in coverage["utterances"]:
        row["status"] = "no_text"
    coverage["speech"]["counts"] = {"no_text": len(references)}
    with pytest.raises(ValueError, match="글이 없는"):
        compare_boundaries.compare(full, detected)


def test_a_window_can_have_text_in_a_single_sample_outside_the_blank_references():
    windows = [chunk(0, 10, (5, 6)), chunk(10, 160_000)]
    full, detected = reports([reference(0, 5), reference(6, 10)], windows, windows)
    assert compare_boundaries.compare(full, detected)["speech"]["changes"] == {"both_empty": 2}


@pytest.mark.parametrize("status", ["text_overlap", "ambiguous_text"])
def test_text_elsewhere_cannot_support_an_utterance_within_a_blank_reference(status):
    full, detected = reports(
        [reference(0, 20), reference(0, 15)],
        [chunk(0, 160_000)],
        [chunk(0, 30, (20, 24))],
    )
    assert compare_boundaries.compare(full, detected)["speech"]["changes"] == {"both_empty": 2}
    coverage = detected["coverage"]
    coverage["utterances"][1]["status"] = status
    coverage["speech"]["counts"] = {"no_text": 1, status: 1}
    with pytest.raises(ValueError, match="전사 줄"):
        compare_boundaries.compare(full, detected)


def test_text_in_the_part_outside_an_overlapping_blank_reference_is_ambiguous():
    full, detected = reports(
        [reference(0, 20), reference(15, 25)],
        [chunk(0, 160_000)],
        [chunk(0, 30, (20, 21))],
    )
    result = compare_boundaries.compare(full, detected)
    assert result["speech"]["changes"] == {"both_empty": 1, "ambiguous": 1}
    coverage = detected["coverage"]
    coverage["utterances"][1]["status"] = "text_overlap"
    coverage["speech"]["counts"] = {"no_text": 1, "text_overlap": 1}
    with pytest.raises(ValueError, match="겹치"):
        compare_boundaries.compare(full, detected)


@pytest.mark.parametrize(
    "field,value",
    [
        ("start", True),
        ("end", 9999),
        ("kind", "speech"),
        ("status", "text_overlap"),
        ("status", "unknown"),
        ("selected_samples", 1),
        ("selected_samples", False),
    ],
)
def test_refuses_misaligned_or_impossible_reference_rows(paired, field, value):
    full, detected = paired
    detected["coverage"]["utterances"][0][field] = value
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)


def test_refuses_dropped_rows_and_wrong_input_positions_even_when_totals_match(paired):
    full, detected = paired
    rows = detected["coverage"]["utterances"]
    last = rows.pop()
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)
    rows.append(last)
    detected["input_ranges"][-1].update(start=110_000, end=120_000)
    with pytest.raises(ValueError):
        compare_boundaries.compare(full, detected)
