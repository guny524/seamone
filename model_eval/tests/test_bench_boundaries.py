"""긴 전사의 실제 호출 경계에서 누락과 반복을 구별하는 시험."""

import hashlib
import io
import json
import sys

import pytest

from seamone_research import bench_boundaries

SPLIT = 960_000
LEFT = SPLIT - 16_000
RIGHT = SPLIT + 16_000
RECORDING = {"wav_sha256": "c" * 64, "input_samples": RIGHT, "sample_rate_hz": 16_000}


def answer(start=LEFT, end=RIGHT, ref="회의는 금요일"):
    return {"start": start, "end": end, "ref": ref}


def output(start, end, text):
    return {"start": start, "end": end, "text": text}


def chunk(start, end, *segments):
    return {"start": start, "end": end, "segments": list(segments)}


def score(utterances, chunks):
    labels = RECORDING | {"utterances": utterances}
    predictions = RECORDING | {"is_mock": True, "chunks": chunks}
    return bench_boundaries.evaluate(labels, predictions)


def pair(left, right):
    return [
        chunk(0, SPLIT, output(LEFT, SPLIT, left)),
        chunk(SPLIT, RIGHT, output(SPLIT, RIGHT, right)),
    ]


@pytest.mark.parametrize(
    ("left", "right", "kind", "errors"),
    [
        ("회의는", "금요일", "exact", 0),
        ("회의", "금요일", "omission_candidate", 1),
        ("회의는", "는 금요일", "repeat_candidate", 1),
        ("회의는", "요 금요일", "other_error", 1),
        ("회의는", "목요일", "other_error", 1),
        ("회의는", " … ", "omission_candidate", 3),
        ("…", "", "empty", 6),
        ("회의는 금요일", "회의는 금요일", "repeat_candidate", 6),
    ],
)
def test_same_character_error_rate_can_hide_different_boundary_behavior(left, right, kind, errors):
    report = score([answer()], pair(left, right))
    assert report["boundaries"] == [{"sample": SPLIT, "kind": kind, "chars": 6, "errors": errors}]
    assert report["scored"]["counts"][kind] == 1
    assert report["scored"]["cer"] == errors / 6


def test_natural_repetition_is_correct_even_when_both_sides_match():
    report = score([answer(ref="네, 네. 다시요")], pair("네", "네 다시요"))
    assert report["boundaries"][0]["kind"] == "exact"
    assert report["scored"]["cer"] == 0


def test_actual_input_windows_after_silence_set_the_boundary():
    shift = 2_000
    cut = SPLIT + shift
    report = score(
        [answer()],
        [
            chunk(0, 400),
            chunk(shift, cut, output(LEFT, SPLIT, "회의"), output(SPLIT, cut, "는")),
            chunk(cut, RIGHT, output(cut, RIGHT, "는 금요일")),
        ],
    )
    assert report["gaps"] == 1
    assert report["selected_samples"] == RIGHT - (shift - 400)
    assert report["boundaries"] == [
        {"sample": cut, "kind": "repeat_candidate", "chars": 6, "errors": 1}
    ]


def test_touching_answers_are_not_cut_utterances():
    labels = [answer(0, SPLIT, "네"), answer(SPLIT, RIGHT, "네")]
    report = score(labels, pair("네", "네"))
    assert report["boundaries"] == [{"sample": SPLIT, "kind": "no_reference"}]
    assert report["scored"]["cer"] is None


def test_empty_chunks_and_gaps_cannot_invent_boundaries():
    for chunks in ([], [chunk(0, LEFT), chunk(SPLIT, RIGHT)]):
        report = score([answer()], chunks)
        assert not report["boundaries"]
        assert report["scored"]["cer"] is None
    assert score([answer()], [chunk(0, SPLIT), chunk(SPLIT, RIGHT)])["scored"]["counts"]["empty"]


def test_overlapping_reference_and_unassignable_output_are_never_charged_as_loss():
    nearby = answer(LEFT - 1, LEFT + 1, "잠깐")
    overlap = score([answer(), nearby], pair("회의", "금요일"))
    assert overlap["boundaries"] == [{"sample": SPLIT, "kind": "overlapping_references"}]
    assert overlap["scored"]["cer"] is None
    chunks = pair("앞 발화와 회의", "금요일")
    chunks[0]["segments"][0]["start"] = LEFT - 1
    ambiguous = score([answer(), answer(0, LEFT, "앞 발화")], chunks)
    assert ambiguous["boundaries"] == [{"sample": SPLIT, "kind": "ambiguous_segments"}]
    assert ambiguous["scored"]["cer"] is None


def test_padded_timestamps_into_silence_do_not_hide_spurious_words():
    labels = [answer(LEFT, RIGHT - 8_000)]
    chunks = pair("회의는", "금요일 감사합니다")
    report = score(labels, chunks)
    assert report["boundaries"] == [
        {"sample": SPLIT, "kind": "other_error", "chars": 6, "errors": 5}
    ]
    assert report["scored"]["cer"] == 5 / 6
    labels.append(answer(RIGHT - 7_000, RIGHT, "감사합니다"))
    assert score(labels, chunks)["unscored"] == {"ambiguous_segments": 1}


def test_padded_segment_can_touch_another_answer_without_overlapping_it():
    chunks = pair("회의는", "금요일")
    chunks[0]["segments"][0]["start"] = LEFT - 1
    assert score([answer()], chunks)["scored"]["counts"] == {"exact": 1}
    labels = [answer(0, LEFT - 1, "이전 발화"), answer()]
    assert score(labels, chunks)["scored"]["counts"] == {"exact": 1}


def test_duplicate_segments_inside_a_single_utterance_raise_the_error_rate():
    chunks = pair("회의는", "금요일")
    chunks[0]["segments"].append(output(LEFT, SPLIT, "회의는"))
    report = score([answer()], chunks)
    assert report["boundaries"] == [
        {"sample": SPLIT, "kind": "other_error", "chars": 6, "errors": 3}
    ]
    assert report["scored"]["cer"] == 3 / 6


def test_a_syllable_split_between_two_chunks_counts_as_one_hangul_character():
    report = score([answer(ref="가")], pair("\u1100", "\u1161"))
    assert report["boundaries"] == [{"sample": SPLIT, "kind": "exact", "chars": 1, "errors": 0}]
    assert report["scored"]["cer"] == 0


def test_content_is_joined_in_sample_order_within_each_chunk():
    chunks = [
        chunk(
            0,
            SPLIT,
            output(LEFT + 1, SPLIT, "의는"),
            output(0, LEFT, "이전 발화"),
            output(LEFT, LEFT + 1, "회"),
        ),
        chunk(SPLIT, RIGHT, output(SPLIT, RIGHT, "금요일")),
    ]
    assert score([answer()], chunks)["scored"]["counts"] == {"exact": 1}
    chunks[0]["segments"][2]["end"] = SPLIT
    assert score([answer()], chunks)["scored"]["counts"] == {"exact": 1}


def test_an_utterance_across_three_chunks_is_not_scored_twice():
    chunks = [chunk(0, LEFT + 1), chunk(LEFT + 1, SPLIT), chunk(SPLIT, RIGHT)]
    report = score([answer()], chunks)
    assert report["unscored"] == {"outside_pair": 2}
    assert report["scored"]["chars"] == 0


def test_overlap_through_a_chain_or_an_enclosing_answer_is_not_one_clear_answer():
    labels = [answer(7, 11), answer(1, 20), answer(0, 3), answer(4, 6)]
    chunks = [chunk(0, 2), chunk(2, 9), chunk(9, 15), chunk(15, 22)]
    report = score(labels, chunks)
    assert report["unscored"] == {"overlapping_references": 3}


def test_cer_weights_reference_characters_and_retains_positions_after_two_hours():
    offset = SPLIT * 120
    meta = RECORDING | {"input_samples": offset + SPLIT}
    labels = [
        answer(10, 30, "가"),
        answer(offset - 1, offset + 1, "회의는 금요일"),
        answer(offset + 2, offset + 4, "확인"),
    ]
    chunks = [
        chunk(0, 20),
        chunk(20, 50),
        chunk(offset - SPLIT, offset, output(offset - 1, offset, "회의는")),
        chunk(offset, offset + SPLIT, output(offset, offset + 1, "는 금요일")),
    ]
    report = bench_boundaries.evaluate(
        meta | {"utterances": labels}, meta | {"chunks": chunks, "is_mock": True}
    )
    assert report["boundaries"] == [
        {"sample": 20, "kind": "empty", "chars": 1, "errors": 1},
        {"sample": offset, "kind": "repeat_candidate", "chars": 6, "errors": 1},
    ]
    assert report["scored"]["cer"] == 2 / 7
    assert report["gaps"] == 1


@pytest.mark.parametrize(
    "chunks",
    [
        None,
        [chunk(2, 1)],
        [chunk(0, True)],
        [chunk(0, RIGHT + 1)],
        [chunk(0, 12), chunk(11, 13)],
        [chunk(15, 20), chunk(0, 15)],
        [chunk(3, 10, output(0, 4, ""))],
        [chunk(3, 10, output(9, 11, "문장"))],
        [chunk(3, 10, output(4.0, 6, "문장"))],
        [chunk(3, 10, output(3, 10, None))],
        [{"start": 0, "end": 1}],
        [chunk(0, 10, {"start": 3, "end": 4, "ref": "정답"})],
    ],
)
def test_invalid_output_is_not_treated_as_an_empty_decoding(chunks):
    with pytest.raises(ValueError):
        score([answer()], chunks)


@pytest.mark.parametrize(
    "labels", [[], [answer(ref="…  ")], [answer(start=-1)], [answer(end=RIGHT + 1)]]
)
def test_invalid_reference_is_not_treated_as_silence(labels):
    with pytest.raises(ValueError):
        score(labels, pair("회의는", "금요일"))


def test_cli_keeps_trial_identity_but_does_not_echo_transcripts(tmp_path, monkeypatch, capsys):
    path = tmp_path / "labels.json"
    path.write_bytes(json.dumps(RECORDING | {"utterances": [answer()]}).encode())
    trial = RECORDING | {"is_mock": True, "chunks": pair("회의는", "는 금요일")}
    raw = json.dumps(trial, ensure_ascii=False).encode()
    monkeypatch.setattr(sys, "argv", ["bench_boundaries", "--labels", str(path)])
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(raw)))
    bench_boundaries.main()
    stream = capsys.readouterr()
    result = json.loads(stream.out)
    assert "회의" not in stream.out and "금요일" not in stream.out
    assert result["is_mock"] is True
    assert result["labels_sha256"] == hashlib.sha256(path.read_bytes()).hexdigest()
    assert result["predictions_sha256"] == hashlib.sha256(raw).hexdigest()
    assert result["scored"]["counts"] == {"repeat_candidate": 1}
    corrupt = raw.replace(b'"is_mock": true', b'"is_mock": true, "is_mock": false')
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(corrupt)))
    with pytest.raises(SystemExit):
        bench_boundaries.main()
    stream = capsys.readouterr()
    assert not stream.out and "중복" in stream.err and "금요일" not in stream.err


@pytest.fixture
def measured_trial():
    return RECORDING | {
        "chunks": pair("회의는", "금요일"),
        "engine": "fake",
        "is_mock": True,
        "device": "cpu",
        "threads": 1,
        "os": "macos",
        "arch": "aarch64",
        "language": "ko",
        "vad": None,
    }


@pytest.mark.parametrize("vad", [None, "Silero VAD 5.1.2 CPU, 1 thread"])
def test_measured_run_keeps_engine_and_detection_separate_from_the_words(measured_trial, vad):
    measured_trial["vad"] = vad
    report = bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, measured_trial)
    assert report["engine"] == "fake" and report["is_mock"]
    assert report["vad"] == vad and report["language"] == "ko"
    assert report["scored"]["counts"] == {"exact": 1}
    assert "회의는" not in str(report)


def test_times_each_pass_against_the_original_audio_including_detection(measured_trial):
    labels = RECORDING | {"utterances": [answer()]}
    assert "timing" not in bench_boundaries.evaluate(labels, measured_trial)
    measured_trial.update(
        vad="Silero",
        chunks=[chunk(LEFT, RIGHT)],
        timing={"vad_ns": 500_000_000, "transcription_ns": 2_000_000_000},
    )
    report = bench_boundaries.evaluate(labels, measured_trial)
    assert report["timing"] == {
        "vad_ns": 500_000_000,
        "transcription_ns": 2_000_000_000,
        "audio_secs": 61.0,
        "selected_secs": 2.0,
        "processing_secs": 2.5,
        "rtf": 2.5 / 61,
        "speed_x": 61 / 2.5,
    }
    assert report["coverage"]["speech"]["counts"] == {"no_text": 1}


def test_silence_still_costs_detector_time(measured_trial):
    measured_trial.update(
        vad="Silero", chunks=[], timing={"vad_ns": 100_000_000, "transcription_ns": 0}
    )
    report = bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, measured_trial)
    assert report["timing"]["processing_secs"] == 100 / 1000
    assert report["timing"]["selected_secs"] == 0
    assert report["timing"]["rtf"] == 0.1 / 61
    assert report["coverage"]["speech"]["counts"] == {"no_input": 1}


@pytest.mark.parametrize(
    ("vad", "chunks", "timing"),
    [
        (None, [chunk(0, RIGHT)], None),
        (None, [chunk(0, RIGHT)], {"vad_ns": 0}),
        (None, [chunk(0, RIGHT)], {"vad_ns": False, "transcription_ns": 1}),
        (None, [chunk(0, RIGHT)], {"vad_ns": 0, "transcription_ns": 1.5}),
        (None, [chunk(0, RIGHT)], {"vad_ns": 0, "transcription_ns": 2**64}),
        (None, [chunk(0, RIGHT)], {"vad_ns": 0, "transcription_ns": -1}),
        (None, [chunk(0, RIGHT)], {"vad_ns": 1, "transcription_ns": 1}),
        (None, [chunk(0, LEFT)], {"vad_ns": 0, "transcription_ns": 1}),
        (None, [chunk(0, RIGHT)], {"vad_ns": 0, "transcription_ns": 0}),
        ("Silero", [chunk(LEFT, RIGHT)], {"vad_ns": 0, "transcription_ns": 2}),
        ("Silero", [chunk(LEFT, RIGHT)], {"vad_ns": 3, "transcription_ns": 0}),
        ("Silero", [], {"vad_ns": 1, "transcription_ns": 1}),
    ],
)
def test_rejects_malformed_times_or_inconsistent_work(measured_trial, vad, chunks, timing):
    measured_trial.update(vad=vad, chunks=chunks, timing=timing)
    with pytest.raises(ValueError):
        bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, measured_trial)


def test_cannot_claim_timing_without_the_engine_settings():
    predictions = RECORDING | {
        "chunks": [chunk(0, RIGHT)],
        "is_mock": True,
        "timing": {"vad_ns": 0, "transcription_ns": 50},
    }
    with pytest.raises(ValueError):
        bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, predictions)


def test_report_distinguishes_an_empty_decode_from_a_skipped_interval(measured_trial):
    measured_trial.update(
        vad="Silero VAD 5.1.2 CPU, 1 thread",
        chunks=[
            chunk(5, 200),
            chunk(LEFT, SPLIT, output(LEFT, SPLIT, "회의는")),
            chunk(SPLIT, RIGHT, output(SPLIT, RIGHT, "…")),
        ],
    )
    report = bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, measured_trial)
    assert report["input_ranges"] == [
        {"start": 5, "end": 200, "nonempty_segments": 0},
        {"start": LEFT, "end": SPLIT, "nonempty_segments": 1},
        {"start": SPLIT, "end": RIGHT, "nonempty_segments": 0},
    ]
    assert report["gaps"] == 1
    measured_trial["chunks"] = []
    empty = bench_boundaries.evaluate(RECORDING | {"utterances": [answer()]}, measured_trial)
    assert empty["input_ranges"] == []
    assert empty["scored"]["cer"] is None


@pytest.mark.parametrize(
    "bad_settings",
    [
        {"engine": "whisper-small"},
        {"engine": "whisper-small", "is_mock": False},
        {"language": "en"},
        {"threads": True},
        {"vad": ""},
    ],
)
def test_measured_run_rejects_conflicting_engine_settings(measured_trial, bad_settings):
    with pytest.raises(ValueError):
        bench_boundaries.evaluate(
            RECORDING | {"utterances": [answer()]}, measured_trial | bad_settings
        )


def test_short_utterances_are_traced_even_without_a_single_shared_boundary():
    labels = [
        answer(55, 70, "마지막"),
        answer(0, 10, "네") | {"kind": "short_speech"},
        answer(10, 20, "예") | {"kind": "short_speech"},
        answer(20, 30, "그래") | {"kind": "short_speech"},
        answer(35, 50, "다음") | {"kind": "speech"},
    ]
    report = score(
        labels,
        [
            chunk(10, 25, output(10, 20, "…"), output(20, 25, "틀린 말")),
            chunk(28, 40, output(30, 35, "앞쪽 무음")),
            chunk(60, 70, output(60, 62, "끝")),
        ],
    )
    assert report["boundaries"] == []
    assert report["scored"]["cer"] is None
    coverage = report["coverage"]
    assert coverage["speech"] == {
        "references": 5,
        "input_samples": 60,
        "selected_samples": 32,
        "partial_input": 3,
        "counts": {"no_input": 1, "no_text": 2, "text_overlap": 2},
    }
    assert coverage["short_speech"] == {
        "references": 3,
        "input_samples": 30,
        "selected_samples": 17,
        "partial_input": 1,
        "counts": {"no_input": 1, "no_text": 1, "text_overlap": 1},
    }
    assert [
        (u["start"], u["end"], u["selected_samples"], u["status"]) for u in coverage["utterances"]
    ] == [
        (0, 10, 0, "no_input"),
        (10, 20, 10, "no_text"),
        (20, 30, 7, "text_overlap"),
        (35, 50, 5, "no_text"),
        (55, 70, 10, "text_overlap"),
    ]
    assert "마지막" not in str(report) and "틀린 말" not in str(report)


def test_no_selected_samples_and_a_blank_decode_are_different_after_two_hours():
    end = 2 * 3600 * 16_000 + 7
    meta = RECORDING | {"input_samples": end}
    labels = meta | {"utterances": [answer(end - 7, end, "네")]}
    trial = meta | {"is_mock": True}
    for chunks, status, kept in [
        ([], "no_input", 0),
        ([chunk(0, end - 7, output(0, end - 7, "다른 말"))], "no_input", 0),
        ([chunk(0, end - 7), chunk(end - 7, end)], "no_text", 7),
        ([chunk(end - 1, end)], "no_text", 1),
        ([chunk(end - 1, end, output(end - 1, end, "네"))], "text_overlap", 1),
    ]:
        result = bench_boundaries.evaluate(labels, trial | {"chunks": chunks})["coverage"]
        assert result["short_speech"]["references"] == 0
        assert result["utterances"] == [
            {
                "start": end - 7,
                "end": end,
                "kind": "speech",
                "selected_samples": kept,
                "status": status,
                "characters": {
                    "reference_chars": 1,
                    "hypothesis_chars": int(status == "text_overlap"),
                    "substitutions": 0,
                    "deletions": int(status != "text_overlap"),
                    "insertions": 0,
                },
            }
        ]


def test_one_utterance_can_cross_many_windows_without_being_counted_twice():
    chunks = [chunk(0, 5), chunk(5, 8), chunk(8, 15, output(8, 15, "네"))]
    report = score([answer(2, 10, "네")], chunks)
    assert report["coverage"]["speech"] == {
        "references": 1,
        "input_samples": 8,
        "selected_samples": 8,
        "partial_input": 0,
        "counts": {"text_overlap": 1},
    }
    assert report["unscored"] == {"outside_pair": 2}
    assert report["scored"]["cer"] is None


def test_output_spanning_multiple_answers_is_not_proof_that_each_was_transcribed():
    labels = [answer(0, 4), answer(5, 8), answer(9, 12), answer(13, 16)]
    chunks = [
        chunk(0, 16, output(11, 12, "끝"), output(3, 10, "겹친 말"), output(13, 15, "따로")),
    ]
    coverage = score(labels, chunks)["coverage"]
    assert [u["status"] for u in coverage["utterances"]] == [
        "ambiguous_text",
        "ambiguous_text",
        "ambiguous_text",
        "text_overlap",
    ]
    assert coverage["speech"]["selected_samples"] == sum(u["end"] - u["start"] for u in labels)


def test_a_nested_segment_cannot_hide_a_longer_line_crossing_two_answers():
    labels = [answer(0, 4), answer(5, 8), answer(9, 12)]
    chunks = [chunk(0, 12, output(0, 9, "긴 줄"), output(1, 2, "짧은 줄"))]
    rows = score(labels, chunks)["coverage"]["utterances"]
    assert [u["status"] for u in rows] == ["ambiguous_text", "ambiguous_text", "no_text"]


def test_overlapping_labels_retain_individual_input_counts_without_assigning_a_speaker():
    labels = [answer(0, 30), answer(1, 3), answer(8, 12), answer(20, 29)]
    chunks = [chunk(0, 5), chunk(21, 30, output(21, 22, "글"))]
    report = score(labels, chunks)
    assert report["selected_samples"] == sum(c["end"] - c["start"] for c in chunks)
    assert [(u["selected_samples"], u["status"]) for u in report["coverage"]["utterances"]] == [
        (14, "ambiguous_text"),
        (2, "no_text"),
        (0, "no_input"),
        (8, "ambiguous_text"),
    ]


@pytest.mark.parametrize("kind", ["noise", "silence", "short", "", None, False, []])
def test_reference_rejects_non_speech_and_unknown_kinds(kind):
    with pytest.raises(ValueError):
        score([answer() | {"kind": kind}], [])


def test_output_cannot_mark_the_reference_as_a_short_utterance():
    with pytest.raises(ValueError):
        score([answer()], [chunk(0, RIGHT, output(0, RIGHT, "네") | {"kind": "short_speech"})])
