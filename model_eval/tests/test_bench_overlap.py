"""한 마이크에서 화자별 발화 시간과 원본 시계가 다른 경우를 검증한다."""

import hashlib
import io
import json
import sys

import pytest

from seamone_research import bench_overlap

FIRST_ALONE = 6_400
TOGETHER = 22_400
SECOND_ALONE = 4_800


def label(speaker, start, end, ref="회의"):
    return {"speaker": speaker, "start": start, "end": end, "ref": ref}


def line(speaker, start, end, text="회의"):
    return {"speaker": speaker, "start": start, "end": end, "text": text}


def document(*turns, samples=240_000):
    return {
        "wav_sha256": "c" * 64,
        "sample_rate_hz": 16_000,
        "input_samples": samples,
        "turns": list(turns),
    }


def prediction(*turns, samples=240_000):
    return document(*turns, samples=samples) | {"is_mock": True}


@pytest.fixture
def meeting():
    return document(
        label(1, 192_000, 220_800, "다음 회의는 금요일입니다."),
        label(2, 198_400, 225_600, "잠깐만요, 목요일이요."),
    )


def test_both_speakers_in_the_same_mixed_recording_count_once_on_the_clock(meeting):
    predictions = prediction(
        line(2, 198_400, 225_600, "잠깐만요 목요일이요"),
        line(1, 192_000, 220_800, "다음 회의는 금요일입니다"),
    )
    report = bench_overlap.evaluate(meeting, predictions)
    assert report["timeline"] == {
        "speech_samples": 33_600,
        "overlap_samples": TOGETHER,
        "uncovered_speech_samples": 0,
        "unassigned_samples": 0,
        "text_in_silence_samples": 0,
    }
    first, second = report["speakers"]
    assert [first["speaker"], second["speaker"]] == [1, 2]
    assert first["solo"]["matched_samples"] == FIRST_ALONE
    assert second["solo"]["matched_samples"] == SECOND_ALONE
    for speaker in report["speakers"]:
        assert speaker["overlap"]["matched_samples"] == TOGETHER
        assert speaker["stacked_samples"] == speaker["outside_samples"] == 0
        assert speaker["content"]["cer"] == 0


def test_a_duplicate_does_not_hide_the_second_speaker_or_a_silent_tail(meeting):
    text = "다음 회의는 금요일입니다"
    report = bench_overlap.evaluate(
        meeting, prediction(line(1, 192_000, 220_800, text), line(1, 192_000, 220_800, text))
    )
    first, second = report["speakers"]
    assert first["stacked_samples"] == FIRST_ALONE + TOGETHER
    assert first["overlap"]["matched_samples"] == TOGETHER
    assert first["content"]["cer"] == 1
    assert second["overlap"]["missing_samples"] == TOGETHER
    assert second["solo"]["missing_samples"] == SECOND_ALONE
    assert second["content"]["cer"] == 1
    assert report["timeline"]["uncovered_speech_samples"] == SECOND_ALONE


def test_unassigned_lines_are_neither_a_speaker_match_nor_definite_loss(meeting):
    predictions = prediction(
        line(1, 192_000, 220_800),
        line(None, 198_400, 210_000),
        line(None, 200_000, 220_800),
        line(2, 210_000, 225_600, "  …  "),
    )
    report = bench_overlap.evaluate(meeting, predictions)
    first, second = report["speakers"]
    assert report["timeline"]["unassigned_samples"] == TOGETHER
    assert first["overlap"]["matched_samples"] == TOGETHER
    assert second["overlap"] == {
        "matched_samples": 0,
        "missing_samples": 0,
        "unresolved_samples": TOGETHER,
    }
    assert second["solo"]["missing_samples"] == SECOND_ALONE
    assert first["content"] is second["content"] is None


def test_no_output_means_all_speakers_missing_even_after_two_hours():
    offset = 16_000 * 7_200
    end = offset + 3
    reference = document(
        label(9, offset, end), label(2, offset + 1, end), label(5, offset + 2, end), samples=end
    )
    report = bench_overlap.evaluate(reference, prediction(samples=end))
    assert report["timeline"]["overlap_samples"] == end - (offset + 1)
    assert report["timeline"]["uncovered_speech_samples"] == end - offset
    assert [s["overlap"]["missing_samples"] for s in report["speakers"]] == [2, 1, 2]


def test_touching_turns_and_identical_words_do_not_imply_overlap_or_repetition():
    reference = document(label(3, 4, 7), label(3, 0, 4), label(8, 7, 11))
    predictions = prediction(line(3, 0, 4), line(3, 4, 7), line(8, 7, 11))
    report = bench_overlap.evaluate(reference, predictions)
    assert report["timeline"]["overlap_samples"] == 0
    assert all(s["stacked_samples"] == s["content"]["errors"] == 0 for s in report["speakers"])


def test_time_and_text_are_measured_independently():
    reference = document(label(1, 1, 5, "가"), label(2, 2, 3, "나"))
    predictions = prediction(line(1, 1, 5, "다"), line(2, 5, 8, "나"))
    report = bench_overlap.evaluate(reference, predictions)
    first, second = report["speakers"]
    assert first["content"]["cer"] == 1
    assert first["overlap"]["matched_samples"] == 1
    assert second["content"]["cer"] == 0
    assert second["overlap"]["missing_samples"] == 1
    misplaced = predictions["turns"][1]["end"] - predictions["turns"][1]["start"]
    assert second["outside_samples"] == report["timeline"]["text_in_silence_samples"] == misplaced


def test_stacked_time_is_a_union_even_for_three_lines_with_different_words():
    reference = document(label(1, 0, 8))
    predictions = prediction(line(1, 0, 7, "가"), line(1, 2, 5, "나"), line(1, 3, 8, "다"))
    report = bench_overlap.evaluate(reference, predictions)
    speaker = report["speakers"][0]
    assert (
        speaker["stacked_samples"]
        == predictions["turns"][0]["end"] - predictions["turns"][1]["start"]
    )
    assert speaker["solo"]["matched_samples"] == reference["turns"][0]["end"]
    assert report["timeline"]["overlap_samples"] == 0


@pytest.mark.parametrize(
    "reference",
    [
        document(),
        document(label(1, 0, 3), label(1, 2, 4)),
        document(label(None, 0, 2)),
        document(label(1, 0, 2, "  … ")),
        document(label(1, 0, 2, None)),
        document(line(1, 0, 2)),
        document(label(1, 0, 2)) | {"wav_sha256": "INVALID"},
    ],
)
def test_reference_must_have_distinct_speakers_at_each_instant(reference):
    with pytest.raises(ValueError):
        bench_overlap.evaluate(reference, prediction())


@pytest.mark.parametrize(
    "entry",
    [
        line(True, 0, 1),
        line(0, 0, 1),
        line(7, 0, 1),
        line("speaker A", 0, 1),
        line(1, -1, 1),
        line(1, 0, 240_001),
        line(1, 1, 1),
        line(1, 2, 1),
        line(1, 0.0, 1),
        line(1, 0, True),
        line(1, 0, 1, None),
        {"start": 0, "end": 1, "text": ""},
        label(1, 0, 1),
    ],
)
def test_corrupt_turns_cannot_be_treated_as_missing_speech(meeting, entry):
    with pytest.raises(ValueError):
        bench_overlap.evaluate(meeting, prediction(entry))


@pytest.mark.parametrize("text", ["", "  …  "])
@pytest.mark.parametrize(("start", "end"), [(0, 1), (198_400, 220_800)])
def test_speaker_mapping_is_checked_before_discarding_empty_output(meeting, text, start, end):
    with pytest.raises(ValueError, match="화자 번호의 대응"):
        bench_overlap.evaluate(meeting, prediction(line(7, start, end, text)))
    expected = bench_overlap.evaluate(meeting, prediction())
    for speaker in (1, None):
        actual = bench_overlap.evaluate(meeting, prediction(line(speaker, start, end, text)))
        assert actual == expected


@pytest.mark.parametrize(
    ("field", "value"),
    [
        ("wav_sha256", "d" * 64),
        ("input_samples", 240_001),
        ("input_samples", 240_000.0),
        ("sample_rate_hz", 8_000),
        ("sample_rate_hz", 16_000.0),
        ("is_mock", 1),
        ("is_mock", "false"),
        ("turns", None),
    ],
)
def test_different_recording_or_broken_export_fails_before_scoring(meeting, field, value):
    with pytest.raises(ValueError):
        bench_overlap.evaluate(meeting, prediction() | {field: value})


def test_source_kind_must_be_explicit(meeting):
    with pytest.raises(ValueError, match="is_mock"):
        bench_overlap.evaluate(meeting, document())
    report = bench_overlap.evaluate(meeting, document() | {"is_mock": False})
    assert report["is_mock"] is False


def invoke(tmp_path, monkeypatch, reference, predictions):
    path = tmp_path / "labels.json"
    path.write_text(reference, encoding="utf-8")
    monkeypatch.setattr(sys, "argv", ["bench_overlap", "--labels", str(path)])
    monkeypatch.setattr(sys, "stdin", io.TextIOWrapper(io.BytesIO(predictions.encode())))
    bench_overlap.main()


def test_cli_reports_identity_and_counts_without_the_lines(tmp_path, monkeypatch, capsys, meeting):
    labels = json.dumps(meeting, ensure_ascii=False)
    predictions = json.dumps(prediction(line(None, 192_000, 225_600, "시험 전사")))
    invoke(tmp_path, monkeypatch, labels, predictions)
    output = capsys.readouterr().out
    report = json.loads(output)
    assert report["labels_sha256"] == hashlib.sha256(labels.encode()).hexdigest()
    assert report["predictions_sha256"] == hashlib.sha256(predictions.encode()).hexdigest()
    assert report["is_mock"] is True
    assert report["wav_sha256"] == meeting["wav_sha256"]
    assert "시험 전사" not in output and "금요일" not in output
    assert report["timeline"]["uncovered_speech_samples"] == 0
    assert all(s["overlap"]["unresolved_samples"] == TOGETHER for s in report["speakers"])


@pytest.mark.parametrize("in_labels", [True, False])
def test_cli_does_not_collapse_duplicate_fields(tmp_path, monkeypatch, capsys, in_labels):
    reference = json.dumps(document(label(1, 0, 2)))
    output = json.dumps(prediction(line(1, 0, 2)))
    duplicate = '{"speaker":1,"speaker":2,"text":"숨긴 내용"}'
    with pytest.raises(SystemExit):
        invoke(
            tmp_path,
            monkeypatch,
            duplicate if in_labels else reference,
            output if in_labels else duplicate,
        )
    streams = capsys.readouterr()
    assert not streams.out
    assert "중복" in streams.err
    assert "숨긴 내용" not in streams.err
