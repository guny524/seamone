"""전사기가 반환한 시각과 녹음의 원래 시간축에 남은 줄을 대조한다."""

import json

import pytest

from seamone_research import bench_boundaries, compare_boundaries

RECORDING = {"wav_sha256": "c" * 64, "sample_rate_hz": 16_000, "input_samples": 720}
LABELS = RECORDING | {"utterances": [{"start": 67, "end": 195, "ref": "사람 정답"}]}


def predictions():
    return RECORDING | {
        "engine": "fake",
        "language": "ko",
        "vad": "Silero",
        "threads": 1,
        "os": "macos",
        "arch": "aarch64",
        "device": "cpu",
        "is_mock": True,
        "chunks": [
            {"start": 35, "end": 195, "segments": [{"start": 67, "end": 195, "text": "모의 전사"}]},
            {"start": 320, "end": 480, "segments": []},
            {"start": 560, "end": 720, "segments": []},
        ],
        "decoded_ms": [[[2, 14], [7, 7], [10, 11]], [[11, 20]], []],
    }


def evaluate(trial):
    labels = LABELS | {"input_samples": trial["input_samples"]}
    return bench_boundaries.evaluate(labels, trial) | {
        "labels_sha256": "a" * 64,
        "predictions_sha256": "b" * 64,
    }


def full():
    return predictions() | {
        "vad": None,
        "chunks": [{"start": 0, "end": 720, "segments": []}],
        "decoded_ms": [[]],
    }


def whisper_trial(*, detected=True):
    trial = full() | {
        "engine": "whisper-small",
        "model": "small",
        "backend": "whisper-rs 0.16.0",
        "model_sha256": "f" * 64,
        "input_samples": 8000,
        "is_mock": False,
        "chunks": [{"start": 0, "end": 8000, "segments": []}],
        "decoder_called": [True],
    }
    if not detected:
        return trial
    return trial | {
        "vad": "Silero",
        "chunks": [
            {"start": 5, "end": 1644, "segments": []},
            {"start": 1920, "end": 3560, "segments": []},
            {"start": 4000, "end": 5640, "segments": []},
            {"start": 6000, "end": 7640, "segments": [{"start": 6000, "end": 6016, "text": "..."}]},
        ],
        "decoded_ms": [[], [], [[103, 104]], [[0, 1]]],
        "decoder_called": [False, True, True, True],
    }


def test_whisper_input_excludes_short_windows_but_counts_empty_and_discarded_results():
    trial = whisper_trial()
    run = evaluate(trial)
    calls = run.pop("decoder_input")
    assert calls["called"] == [False, True, True, True]
    assert calls["totals"] == {
        "called_windows": 3,
        "called_samples": 4920,
        "called_seconds": 4920 / 16_000,
        "too_short_windows": 1,
        "too_short_samples": 1639,
        "empty_after_call_windows": 1,
    }
    timestamps = run["window_timestamps"]["totals"]
    assert (timestamps["no_output_windows"], timestamps["all_dropped_windows"]) == (2, 1)
    assert timestamps["normalized_empty"] == 1
    assert run["selected_samples"] == 1639 + 4920
    del trial["decoder_called"]
    assert evaluate(trial) == run


def test_compare_separates_silero_selection_from_actual_decoder_input_and_old_reports():
    before, after = whisper_trial(detected=False), whisper_trial()
    pair = compare_boundaries.compare(evaluate(before), evaluate(after))
    calls = pair["decoder_input"]
    assert calls["full"]["called_samples"] == before["input_samples"]
    assert calls["detected"]["called_samples"] == 3 * 1640
    assert calls["called_delta_seconds"] == (4920 - 8000) / 16_000
    assert pair["skipped_seconds"] == (8000 - 6559) / 16_000
    del before["decoder_called"]
    legacy = compare_boundaries.compare(evaluate(before), evaluate(after))["decoder_input"]
    assert legacy["full"] is legacy["called_delta_seconds"] is None
    assert legacy["detected"] == calls["detected"]
    del after["decoder_called"]
    assert "decoder_input" not in compare_boundaries.compare(evaluate(before), evaluate(after))


def test_no_selected_input_is_measured_zero_and_fake_decodes_even_the_shortest_window():
    skipped = whisper_trial() | {"chunks": [], "decoded_ms": [], "decoder_called": []}
    report = evaluate(skipped)
    assert set(report["decoder_input"]["totals"].values()) == {0}
    pair = compare_boundaries.compare(evaluate(whisper_trial(detected=False)), report)
    assert pair["decoder_input"]["called_delta_seconds"] == -skipped["input_samples"] / 16_000
    fake = full() | {"decoder_called": [True]}
    assert evaluate(fake)["decoder_input"]["totals"]["called_samples"] == RECORDING["input_samples"]
    with pytest.raises(ValueError):
        evaluate(fake | {"decoder_called": [False]})


def test_only_short_windows_still_take_time_but_send_no_audio_to_whisper():
    trial = whisper_trial()
    timing = {"vad_ns": 300, "transcription_ns": 120}
    short_samples = 1639
    run = evaluate(
        trial
        | {
            "chunks": trial["chunks"][:1],
            "decoded_ms": [[]],
            "decoder_called": [False],
            "timing": timing,
        }
    )
    assert run["timing"]["selected_secs"] == short_samples / 16_000
    assert run["timing"]["transcription_ns"] == timing["transcription_ns"]
    totals = run["decoder_input"]["totals"]
    assert totals["too_short_samples"] == short_samples
    assert totals["called_seconds"] == totals["empty_after_call_windows"] == 0
    totals["called_seconds"] = 0
    before = evaluate(whisper_trial(detected=False))
    pair = compare_boundaries.compare(before, run)
    assert pair["decoder_input"]["called_delta_seconds"] == -before["input_samples"] / 16_000
    totals["called_seconds"] = False
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, run)


def test_compare_rechecks_saved_flags_even_against_a_legacy_run():
    legacy = evaluate(whisper_trial(detected=False))
    del legacy["decoder_input"]
    run = evaluate(whisper_trial())
    run["decoder_input"]["called"][0] = 0
    with pytest.raises(ValueError):
        compare_boundaries.compare(legacy, run)
    run["decoder_input"]["called"][0] = False
    del run["window_timestamps"]
    with pytest.raises(ValueError):
        compare_boundaries.compare(legacy, run)


@pytest.mark.parametrize(
    "flags",
    [
        None,
        "no",
        [],
        [True] * 4,
        [False, False, True, True],
        [False, 1, True, True],
        [0, True, True, True],
        [False, True, True],
        [False, True, True, True, False],
    ],
)
def test_decoder_flags_must_be_one_boolean_per_window_and_match_the_engine(flags):
    with pytest.raises(ValueError):
        evaluate(whisper_trial() | {"decoder_called": flags})


def test_a_skipped_window_cannot_have_raw_output_and_flags_need_timestamps():
    trial = whisper_trial()
    trial["decoded_ms"][0] = [[103, 104]]
    with pytest.raises(ValueError):
        evaluate(trial)
    del trial["decoded_ms"]
    with pytest.raises(ValueError):
        evaluate(trial)


@pytest.mark.parametrize(
    ("key", "bad"),
    [
        ("called_windows", 3.0),
        ("empty_after_call_windows", True),
        ("called_seconds", 0.4),
        ("too_short_samples", 0),
        ("text", "노출 금지"),
    ],
)
def test_saved_decoder_counts_are_rebuilt_before_comparing(key, bad):
    run = evaluate(whisper_trial())
    run["decoder_input"]["totals"][key] = bad
    with pytest.raises(ValueError) as error:
        compare_boundaries.compare(evaluate(whisper_trial(detected=False)), run)
    assert "노출 금지" not in str(error.value)


def reports_for(utterances, before, after):
    labels = LABELS | {"input_samples": before["input_samples"], "utterances": utterances}
    return [
        bench_boundaries.evaluate(labels, trial)
        | {"labels_sha256": "a" * 64, "predictions_sha256": "b" * 64}
        for trial in (before, after)
    ]


def test_equal_selected_lengths_can_hide_a_skipped_call_and_an_empty_result():
    starts = [90, 1700, 2100]
    refs = [
        {"start": start, "end": start + 100, "ref": "맞장구", "kind": "short_speech"}
        for start in starts
    ]
    before = whisper_trial(detected=False)
    times = [[5, 12], [106, 113], [131, 138]]
    before["decoded_ms"] = [times]
    before["chunks"][0]["segments"] = [
        {"start": start * 16, "end": end * 16, "text": "맞장구"} for start, end in times
    ]
    full_run, detected = reports_for(refs, before, whisper_trial())
    original = json.dumps([full_run, detected])
    pair = compare_boundaries.compare(full_run, detected)
    assert json.dumps([full_run, detected]) == original
    assert "맞장구" not in json.dumps(pair, ensure_ascii=False)
    assert [row["change"] for row in pair["utterances"]] == [
        "lost_no_text",
        "lost_no_input",
        "lost_no_text",
    ]
    assert [row["decoder_input"]["detected"] for row in pair["utterances"]] == [
        {
            "status": "too_short_only",
            "unselected_samples": 0,
            "too_short_samples": 100,
            "called_samples": 0,
        },
        {
            "status": "no_input",
            "unselected_samples": 100,
            "too_short_samples": 0,
            "called_samples": 0,
        },
        {
            "status": "called_no_text",
            "unselected_samples": 0,
            "too_short_samples": 0,
            "called_samples": 100,
        },
    ]
    assert pair["decoder_input"]["short_speech"] == {
        "full": {"text_overlap": 3},
        "detected": {"too_short_only": 1, "no_input": 1, "called_no_text": 1},
    }
    assert pair["decoder_input"]["speech"] == pair["decoder_input"]["short_speech"]
    for run in (full_run, detected):
        del run["decoder_input"]
    legacy = compare_boundaries.compare(full_run, detected)
    for row in pair["utterances"]:
        del row["decoder_input"]
    del pair["decoder_input"]
    assert pair == legacy


def test_mixed_windows_and_overlapping_references_keep_sample_counts_and_scoring_separate():
    refs = [
        {"start": 1644, "end": 1920, "ref": "사이", "kind": "short_speech"},
        {"start": 1600, "end": 2000, "ref": "둘"},
    ]
    runs = reports_for(refs, whisper_trial(detected=False), whisper_trial())
    pair = compare_boundaries.compare(*runs)
    mixed, inside = pair["utterances"]
    assert mixed["decoder_input"]["detected"] == {
        "status": "called_no_text",
        "called_samples": 80,
        "unselected_samples": 276,
        "too_short_samples": 44,
    }
    assert inside["decoder_input"]["detected"]["status"] == "no_input"
    assert pair["decoder_input"]["speech"]["detected"] == {"called_no_text": 1, "no_input": 1}
    assert pair["decoder_input"]["short_speech"]["detected"] == {"no_input": 1}
    assert pair["characters"]["speech"]["scored_references"] == 0


def test_text_elsewhere_in_the_same_window_does_not_resolve_an_empty_or_ambiguous_reference():
    refs = [
        {"start": 35, "end": 67, "ref": "네", "kind": "short_speech"},
        {"start": 67, "end": 128, "ref": "먼저"},
        {"start": 100, "end": 194, "ref": "같이"},
    ]
    before = full() | {"decoder_called": [True]}
    after = predictions() | {"decoder_called": [True]}
    after["chunks"] = after["chunks"][:1]
    after["decoded_ms"] = after["decoded_ms"][:1]
    pair = compare_boundaries.compare(*reports_for(refs, before, after))
    assert pair["decoder_input"]["detected"]["empty_after_call_windows"] == 0
    assert pair["decoder_input"]["speech"]["detected"] == {
        "called_no_text": 1,
        "ambiguous_text": 2,
    }
    assert pair["decoder_input"]["short_speech"]["detected"] == {"called_no_text": 1}
    assert [row["change"] for row in pair["utterances"]] == ["both_empty", "ambiguous", "ambiguous"]


def test_full_run_can_also_skip_a_short_tail_that_detection_keeps():
    end = 960_017
    before = whisper_trial(detected=False) | {
        "input_samples": end,
        "chunks": [
            {"start": 0, "end": 960_000, "segments": []},
            {"start": 960_000, "end": end, "segments": []},
        ],
        "decoded_ms": [[], []],
        "decoder_called": [True, False],
    }
    after = whisper_trial() | {
        "input_samples": end,
        "chunks": [{"start": end - 1640, "end": end, "segments": []}],
        "decoded_ms": [[]],
        "decoder_called": [True],
    }
    refs = [
        {"start": 959_990, "end": 960_010, "ref": "경계"},
        {"start": end - 1, "end": end, "ref": "끝"},
    ]
    runs = reports_for(refs, before, after)
    pair = compare_boundaries.compare(*runs)
    crossing, last = pair["utterances"]
    assert crossing["decoder_input"]["full"] == {
        "status": "called_no_text",
        "unselected_samples": 0,
        "called_samples": 10,
        "too_short_samples": 10,
    }
    assert crossing["decoder_input"]["detected"]["called_samples"] == 960_010 - 959_990
    calls = last["decoder_input"]
    assert calls["full"]["too_short_samples"] == calls["detected"]["called_samples"] == 1
    assert pair["decoder_input"]["speech"] == {
        "full": {"called_no_text": 1, "too_short_only": 1},
        "detected": {"called_no_text": 2},
    }
    assert pair["decoder_input"]["short_speech"] == {"full": {}, "detected": {}}


@pytest.mark.parametrize("legacy", ["full", "detected"])
def test_missing_call_records_do_not_mean_that_detection_skipped_everything(legacy):
    before = whisper_trial(detected=False)
    after = whisper_trial() | {"chunks": [], "decoded_ms": [], "decoder_called": []}
    old_trial = before if legacy == "full" else after
    del old_trial["decoder_called"]
    pair = compare_boundaries.compare(evaluate(before), evaluate(after))
    assert pair["utterances"][0]["decoder_input"][legacy] is None
    assert pair["decoder_input"]["speech"][legacy] is None
    assert pair["decoder_input"]["short_speech"][legacy] is None
    if legacy == "full":
        assert pair["decoder_input"]["speech"]["detected"] == {"no_input": 1}
    else:
        assert pair["decoder_input"]["speech"]["full"] == {"called_no_text": 1}


def test_raw_window_times_distinguish_no_lines_from_discarded_lines_without_saving_text():
    result = evaluate(predictions())
    trace = result["window_timestamps"]
    assert trace["totals"] == {
        "decoded": 4,
        "emitted": 1,
        "clipped": 1,
        "zero_duration": 1,
        "outside": 2,
        "normalized_empty": 0,
        "no_output_windows": 1,
        "all_dropped_windows": 1,
    }
    assert [(w["start"], w["decoded"], w["emitted"]) for w in trace["windows"]] == [
        (35, 3, 1),
        (320, 1, 0),
        (560, 0, 0),
    ]
    output = json.dumps(result, ensure_ascii=False)
    assert "사람 정답" not in output
    assert "모의 전사" not in output
    legacy = predictions()
    del legacy["decoded_ms"]
    del result["window_timestamps"]
    assert result == evaluate(legacy)


def test_rounding_the_final_sample_and_removing_punctuation_do_not_count_as_time_loss():
    trial = predictions() | {
        "chunks": [{"start": 41, "end": 58, "segments": [{"start": 57, "end": 58, "text": "..."}]}],
        "decoded_ms": [[[1, 2]]],
    }
    report = evaluate(trial)
    assert report["input_ranges"][0]["nonempty_segments"] == 0
    totals = report["window_timestamps"]["totals"]
    assert totals["clipped"] == totals["all_dropped_windows"] == totals["no_output_windows"] == 0
    assert totals["emitted"] == totals["normalized_empty"] == 1
    assert (
        compare_boundaries.compare(evaluate(full()), report)["window_timestamps"]["detected"]
        == totals
    )


@pytest.mark.parametrize(
    "bad",
    [
        None,
        {},
        [],
        [[]],
        [[], [], [], []],
        [None, [], []],
        [[[2, 14]], [[11, 9]], []],
        [[[2, 14]], [[-1, 0]], []],
        [[[2, 14]], [[10, 2**64]], []],
        [[[2, 14]], [[10, 11, "노출 금지"]], []],
        [[[2, 14]], [[True, 1]], []],
        [[[2, 14]], [[10, 10.0]], []],
        [[[3, 14]], [], []],
        [[[2, 9]], [], []],
        [[], [], []],
        [[[2, 14]], [[9, 10]], []],
    ],
)
def test_invalid_or_inconsistent_window_times_are_refused(bad):
    with pytest.raises(ValueError) as error:
        evaluate(predictions() | {"decoded_ms": bad})
    assert "노출 금지" not in str(error.value)


def test_missing_trace_is_unknown_and_a_skipped_recording_has_no_decode_windows():
    before = full()
    del before["decoded_ms"]
    trial = predictions() | {"chunks": [], "decoded_ms": []}
    pair = compare_boundaries.compare(evaluate(before), evaluate(trial))
    assert pair["window_timestamps"]["full"] is None
    assert set(pair["window_timestamps"]["detected"].values()) == {0}
    del trial["decoded_ms"]
    assert "window_timestamps" not in compare_boundaries.compare(evaluate(before), evaluate(trial))


def test_one_span_crossing_a_minute_restarts_only_the_local_decoder_clock():
    start = 35
    cut = start + 960_000
    end = cut + 17
    labels = LABELS | {"input_samples": end}
    trial = predictions() | {
        "input_samples": end,
        "chunks": [
            {"start": a, "end": b, "segments": [{"start": a, "end": b, "text": "한 줄"}]}
            for a, b in [(start, cut), (cut, end)]
        ],
        "decoded_ms": [[[0, 60_001]], [[0, 2]]],
    }
    trace = bench_boundaries.evaluate(labels, trial)["window_timestamps"]
    assert [(w["start"], w["end"], w["clipped"]) for w in trace["windows"]] == [
        (start, cut, 1),
        (cut, end, 0),
    ]
    assert (trace["totals"]["emitted"], trace["totals"]["clipped"]) == (2, 1)
    merged = trial | {
        "chunks": [{"start": start, "end": end, "segments": []}],
        "decoded_ms": [[]],
    }
    with pytest.raises(ValueError, match="60초"):
        bench_boundaries.evaluate(labels, merged)


def timed_reports(lines, refs=None):
    if refs is None:
        refs = [
            {"start": 0, "end": 160, "ref": "첫"},
            {"start": 320, "end": 480, "ref": "둘", "kind": "short_speech"},
        ]
    trial = full() | {
        "decoder_called": [True],
        "decoded_ms": [[[left, right] for left, right, _ in lines]],
    }
    trial["chunks"][0]["segments"] = [
        {"start": 16 * left, "end": 16 * right, "text": text} for left, right, text in lines
    ]
    return reports_for(refs, trial, trial | {"vad": "Silero"})


def test_saved_line_times_cannot_move_text_to_an_empty_response():
    before, after = timed_reports([(1, 2, "첫")])
    pair = compare_boundaries.compare(before, after)
    assert pair["utterances"][1]["decoder_input"]["detected"]["status"] == "called_no_text"
    after["window_timestamps"]["windows"][0]["decoded_ms"] = [[21, 22]]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


def test_saved_line_times_recheck_each_response_even_when_both_have_text():
    before, after = timed_reports([(1, 2, "첫"), (21, 22, "둘")])
    compare_boundaries.compare(before, after)
    before["window_timestamps"]["windows"][0]["decoded_ms"] = [[1, 2], [3, 4]]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


def test_saved_line_times_allow_unsorted_punctuation_but_not_text_crossing_a_blank():
    before, after = timed_reports([(20, 21, "둘"), (1, 2, "...")])
    pair = compare_boundaries.compare(before, after)
    assert pair["window_timestamps"]["detected"]["normalized_empty"] == 1
    after["window_timestamps"]["windows"][0]["decoded_ms"] = [[9, 21], [1, 2]]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


def test_saved_line_times_match_every_outside_line_including_duplicates():
    lines = [(10, 11, "밖"), (10, 11, "밖"), (11, 12, "...")]
    before, after = timed_reports(lines)
    pair = compare_boundaries.compare(before, after)
    assert pair["window_timestamps"]["detected"]["emitted"] == len(lines)
    after["window_timestamps"]["windows"][0]["decoded_ms"][1] = [11, 12]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


@pytest.mark.parametrize("lines", [[(1, 2, "첫"), (21, 22, "...")], [(5, 25, "걸침")]])
def test_saved_line_times_cannot_score_two_responses_from_one_nonempty_line(lines):
    before, after = timed_reports(lines)
    _, separately_scored = timed_reports([(1, 2, "첫"), (21, 22, "둘")])
    compare_boundaries.compare(before, after)
    after["coverage"] = separately_scored["coverage"]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


@pytest.mark.parametrize(
    ("lines", "moved"),
    [
        ([(1, 22, "함께"), (41, 42, "...")], [[1, 2], [21, 22]]),
        ([(1, 2, "첫"), (20, 22, "둘")], [[1, 22], [21, 22]]),
    ],
)
def test_saved_line_times_cannot_swap_shared_text_and_separately_scored_text(lines, moved):
    before, after = timed_reports(lines)
    compare_boundaries.compare(before, after)
    after["window_timestamps"]["windows"][0]["decoded_ms"] = moved
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


@pytest.mark.parametrize(
    "lines",
    [
        [(12, 17, "함께"), (24, 26, "...")],
        [(1, 2, "..."), (12, 17, "함께")],
    ],
)
def test_saved_line_times_cannot_count_one_remaining_line_twice_at_disjoint_times(lines):
    refs = [{"start": 0, "end": 300, "ref": "첫"}, {"start": 200, "end": 640, "ref": "둘"}]
    before, after = timed_reports(lines, refs)
    pair = compare_boundaries.compare(before, after)
    assert [item["change"] for item in pair["utterances"]] == ["ambiguous", "ambiguous"]
    after["window_timestamps"]["windows"][0]["decoded_ms"] = [[1, 2], [24, 26]]
    with pytest.raises(ValueError):
        compare_boundaries.compare(before, after)


def test_saved_line_times_can_use_an_earlier_window_for_a_reference_across_two_windows():
    refs = [
        {"start": 16, "end": 400, "ref": "첫"},
        {"start": 360, "end": 640, "ref": "둘"},
    ]
    segments = [
        [{"start": 16, "end": 32, "text": "첫"}],
        [{"start": 320, "end": 336, "text": "..."}, {"start": 400, "end": 416, "text": "둘"}],
    ]
    trial = full() | {
        "chunks": [
            {"start": 0, "end": 320, "segments": segments[0]},
            {"start": 320, "end": 720, "segments": segments[1]},
        ],
        "decoded_ms": [[[1, 2]], [[0, 1], [5, 6]]],
        "decoder_called": [True, True],
    }
    before, after = reports_for(refs, trial, trial | {"vad": "Silero"})
    pair = compare_boundaries.compare(before, after)
    assert [item["change"] for item in pair["utterances"]] == ["ambiguous", "ambiguous"]


def test_saved_text_needs_at_least_one_line_left_after_timing_adjustment():
    report = evaluate(predictions())
    window = report["window_timestamps"]["windows"][0]
    window.update(decoded_ms=[], decoded=0, emitted=0, clipped=0, zero_duration=0, outside=0)
    with pytest.raises(ValueError, match="글이 있는 줄이 많다"):
        compare_boundaries.compare(evaluate(full()), report)


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("start", 36),
        ("end", 196),
        ("emitted", 0),
        ("decoded", 4),
        ("clipped", True),
        ("normalized_empty", 1),
        ("outside", 1.0),
        ("decoded_ms", [[2, 10], [7, 7], [10, 11]]),
        ("text", "노출 금지"),
    ],
)
def test_compare_checks_saved_diagnostics_before_printing_counts(field, value):
    report = evaluate(predictions())
    report["window_timestamps"]["windows"][0][field] = value
    with pytest.raises(ValueError) as error:
        compare_boundaries.compare(evaluate(full()), report)
    assert "노출 금지" not in str(error.value)


def test_compare_rejects_null_or_inconsistent_totals_even_with_one_legacy_report():
    before = full()
    del before["decoded_ms"]
    for bad in (None, {}, {"windows": [], "totals": {}}):
        with pytest.raises(ValueError):
            compare_boundaries.compare(
                evaluate(before), evaluate(predictions()) | {"window_timestamps": bad}
            )
    for value in (False, 0.0, -1, 1):
        report = evaluate(predictions())
        report["window_timestamps"]["totals"]["normalized_empty"] = value
        with pytest.raises(ValueError):
            compare_boundaries.compare(evaluate(before), report)
