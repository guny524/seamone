"""발화 감지 방식 두 가지가 디코더에 보낸 원본 샘플을 비교한다."""

import hashlib
import json
import sys

import pytest

from seamone_research import bench_boundaries, compare_detections

USAGE_ERROR = 2
RECORDING = {"input_samples": 16_000, "sample_rate_hz": 16_000, "wav_sha256": "a" * 64}
MOCK = {"engine": "fake", "is_mock": True}
WHISPER = {
    "engine": "whisper-small",
    "is_mock": False,
    "model": "small",
    "model_sha256": "c" * 64,
    "backend": "whisper-rs 0.16.0",
}


def label(start, end, kind="short_speech"):
    return {
        "start": start,
        "end": end,
        "kind": kind,
        "ref": "비공개 정답" if kind in ("short_speech", "speech") else "",
    }


def digest(data):
    return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def report(labels, ranges, *, vad="기준", engine=MOCK, called=None, recording=RECORDING):
    trial = {
        **recording,
        **engine,
        "device": "cpu",
        "os": "macos",
        "arch": "aarch64",
        "threads": 1,
        "language": "ko",
        "vad": vad,
        "chunks": [{"start": a, "end": b, "segments": []} for a, b in ranges],
        "decoder_called": [True] * len(ranges) if called is None else called,
        "decoded_ms": [[] for _ in ranges],
    }
    return bench_boundaries.evaluate(recording | labels, trial) | {
        "labels_sha256": digest(labels),
        "predictions_sha256": digest(trial),
    }


@pytest.fixture
def pair():
    labels = {
        "utterances": [label(10, 40), label(40, 70), label(70, 90, "speech")],
        "non_speech": [label(100, 200, "noise")],
    }
    return (
        report(labels, [(10, 30), (70, 80)]),
        report(labels, [(40, 60), (80, 90), (100, 130)], vad="후보"),
    )


def test_equal_length_can_hide_lost_words_and_shifted_input(pair):
    result = compare_detections.compare(*pair)
    assert result["speech"] == {"lost": 1, "gained": 1, "both": 1, "neither": 0}
    assert result["short_speech"] == {"lost": 1, "gained": 1, "both": 0, "neither": 0}
    first, second, shifted = result["utterances"]
    assert (first["start"], first["end"], first["change"]) == (10, 40, "lost")
    assert first["baseline"]["status"] == "called_no_text"
    assert first["candidate"]["status"] == "no_input"
    assert second["change"] == "gained"
    assert shifted["change"] == "both"
    assert (shifted["added_samples"], shifted["removed_samples"]) == (10, 10)
    assert result["called_samples"]["inside_references"] == {
        "baseline": 30,
        "candidate": 30,
        "added": 30,
        "removed": 30,
    }
    assert result["calls_outside_references"]["noise"] == {
        "baseline": 0,
        "candidate": 1,
        "delta": 1,
    }


def test_overlap_counts_each_utterance_but_each_sample_only_once():
    labels = {"utterances": [label(10, 100), label(20, 60), label(80, 115, "speech")]}
    result = compare_detections.compare(
        report(labels, [(0, 30), (30, 50), (90, 120)]),
        report(labels, [(25, 45), (45, 70), (75, 115)]),
    )
    assert result["called_samples"]["inside_references"] == {
        "baseline": 65,
        "candidate": 85,
        "added": 35,
        "removed": 15,
    }
    assert result["called_samples"]["outside_references"] == {
        "baseline": 15,
        "candidate": 0,
        "removed": 15,
        "added": 0,
    }
    assert [r["removed_samples"] for r in result["utterances"]] == [15, 5, 0]
    assert [r["added_samples"] for r in result["utterances"]] == [35, 10, 10]


def test_calls_must_fall_wholly_outside_speech_and_inside_marks_to_be_confirmed():
    labels = {
        "utterances": [label(0, 10)],
        "non_speech": [
            label(10, 20, "silence"),
            label(20, 30, "noise"),
            label(30, 40, "noise"),
            label(40, 50, "music"),
        ],
    }
    result = compare_detections.compare(
        report(labels, []),
        report(labels, [(9, 12), (12, 15), (15, 24), (24, 40), (40, 45), (45, 51), (51, 52)]),
    )
    calls = result["calls_outside_references"]
    assert {k: v["candidate"] for k, v in calls.items()} == {
        "confirmed_non_speech": 4,
        "silence": 1,
        "noise": 1,
        "music": 1,
        "mixed": 1,
        "unverified": 2,
    }
    assert {k: v["added"] for k, v in result["called_samples"].items()} == {
        "all": 43,
        "inside_references": 1,
        "outside_references": 42,
        "confirmed_non_speech": 40,
        "unverified": 2,
        "silence": 10,
        "noise": 20,
        "music": 10,
    }


def test_splitting_a_noise_call_changes_call_count_but_not_samples():
    labels = {"utterances": [label(50, 100)], "non_speech": [label(0, 50, "noise")]}
    result = compare_detections.compare(
        report(labels, [(0, 50)]), report(labels, [(0, 10), (10, 35), (35, 50)])
    )
    assert result["calls_outside_references"]["noise"] == {
        "baseline": 1,
        "candidate": 3,
        "delta": 2,
    }
    assert result["called_samples"]["noise"] == {
        "baseline": 50,
        "candidate": 50,
        "added": 0,
        "removed": 0,
    }
    assert result["speech"]["neither"] == 1


def test_silero_selection_without_a_whisper_call_cannot_cover_a_word_or_count_as_noise():
    labels = {"utterances": [label(0, 100)], "non_speech": [label(2000, 4000, "noise")]}
    result = compare_detections.compare(
        report(labels, [(0, 1640)], engine=WHISPER),
        report(labels, [(0, 1639), (2000, 3639)], engine=WHISPER, called=[False, False]),
    )
    row = result["utterances"][0]
    assert row["change"] == "lost" and row["removed_samples"] == row["end"] - row["start"]
    assert row["candidate"] == {
        "status": "too_short_only",
        "called_samples": 0,
        "too_short_samples": 100,
        "unselected_samples": 0,
    }
    assert result["candidate"]["too_short_samples"] == 2 * 1639
    assert result["calls_outside_references"]["noise"]["candidate"] == 0
    assert result["called_samples"]["noise"]["added"] == 0


def test_final_sample_after_two_hours_and_empty_calls():
    last = 16_000 * 7200
    recording = RECORDING | {"input_samples": last + 1}
    labels = {"utterances": [label(last, last + 1, "speech")]}
    result = compare_detections.compare(
        report(labels, [], recording=recording),
        report(labels, [(last, last + 1)], recording=recording),
    )
    assert result["called_samples"]["all"]["added"] == 1
    assert result["utterances"][0]["change"] == "gained"
    assert not any(result["short_speech"].values())


@pytest.mark.parametrize(
    ("key", "value"),
    [
        ("wav_sha256", "d" * 64),
        ("labels_sha256", "d" * 64),
        ("predictions_sha256", "not a digest"),
        ("input_samples", 15_999),
        ("language", "en"),
        ("normalization", "other"),
        ("is_mock", False),
        ("arch", "other"),
        ("vad", None),
        ("vad", " "),
        ("timing", {"vad_ns": 0}),
    ],
)
def test_comparison_rejects_incompatible_reports_in_either_position(pair, key, value):
    bad = pair[1] | {key: value}
    for reports in [(pair[0], bad), (bad, pair[0])]:
        with pytest.raises(ValueError):
            compare_detections.compare(*reports)


@pytest.mark.parametrize("field", ["decoder_input", "window_timestamps", "outside_references"])
def test_missing_trace_is_never_inferred_from_selected_samples(pair, field):
    del pair[0][field]
    with pytest.raises(ValueError):
        compare_detections.compare(*pair)


@pytest.mark.parametrize("key", ["called", "totals", "range", "timestamps"])
def test_inconsistent_decoder_records_cannot_change_the_result(pair, key):
    run = pair[1]
    if key == "called":
        run["decoder_input"]["called"][0] = False
    elif key == "totals":
        run["decoder_input"]["totals"]["called_samples"] += 1
    elif key == "range":
        run["input_ranges"][-1]["start"] += 1
    else:
        run["window_timestamps"]["windows"][0]["decoded_ms"] = [[3, 2]]
    with pytest.raises(ValueError):
        compare_detections.compare(*pair)


@pytest.mark.parametrize(
    "labels",
    [
        {"utterances": [label(10, 30)]},
        {"utterances": [label(10, 20, "speech")]},
        {"utterances": [label(10, 20), label(30, 40)]},
        {"utterances": [label(10, 20)], "non_speech": [label(80, 100, "noise")]},
        {"utterances": [label(10, 20) | {"ref": "한"}]},
    ],
)
def test_checks_actual_reference_intervals_and_annotations_even_if_hashes_match(labels):
    before = report({"utterances": [label(10, 20)]}, [])
    after = report(labels, []) | {"labels_sha256": before["labels_sha256"]}
    with pytest.raises(ValueError):
        compare_detections.compare(before, after)


def test_cli_uses_scored_reports_and_rejects_duplicate_fields_without_partial_output(
    pair, tmp_path, monkeypatch, capsys
):
    before, after = tmp_path / "first.json", tmp_path / "second.json"
    for path, run in zip((before, after), pair, strict=True):
        path.write_text(json.dumps(run), encoding="utf-8-sig")
    monkeypatch.setattr(
        sys, "argv", ["compare_detections", "--baseline", str(before), "--candidate", str(after)]
    )
    compare_detections.main()
    output = capsys.readouterr().out
    result = json.loads(output)
    assert result == compare_detections.compare(*pair)
    assert result["labels_sha256"] == pair[0]["labels_sha256"]
    assert result["baseline"]["predictions_sha256"] == pair[0]["predictions_sha256"]
    assert result["candidate"]["vad"] == "후보"
    assert "비공개 정답" not in output
    after.write_text('{"vad": "다른 감지기",' + json.dumps(pair[1])[1:], encoding="utf-8")
    with pytest.raises(SystemExit) as error:
        compare_detections.main()
    captured = capsys.readouterr()
    assert error.value.code == USAGE_ERROR and not captured.out and "중복된 필드" in captured.err


def test_same_number_of_noise_calls_can_move_to_different_times():
    labels = {"utterances": [label(50, 100)], "non_speech": [label(0, 50, "noise")]}
    result = compare_detections.compare(
        report(labels, [(0, 20), (25, 50)]), report(labels, [(5, 15), (16, 40)])
    )
    assert result["calls_outside_references"]["noise"]["delta"] == 0
    assert result["outside_windows"] == {
        "baseline": [
            {"start": 0, "end": 20, "kind": "noise", "removed_samples": 6},
            {"start": 25, "end": 50, "kind": "noise", "removed_samples": 10},
        ],
        "candidate": [
            {"start": 5, "end": 15, "kind": "noise", "added_samples": 0},
            {"start": 16, "end": 40, "kind": "noise", "added_samples": 5},
        ],
    }


def test_mixed_input_becoming_a_noise_only_call_does_not_add_new_samples():
    labels = {"utterances": [label(5, 10)], "non_speech": [label(0, 5, "noise")]}
    result = compare_detections.compare(
        report(labels, [(0, 10)]), report(labels, [(0, 5), (5, 10)])
    )
    assert result["calls_outside_references"]["noise"]["delta"] == 1
    assert result["outside_windows"] == {
        "baseline": [],
        "candidate": [{"start": 0, "end": 5, "kind": "noise", "added_samples": 0}],
    }
