import json
import sys
import unicodedata
from copy import deepcopy

import pytest

from seamone_research import bench_noise

RECORDER = "녹음장치"
PHONE = "휴대폰"


def dialog(speaker, text, start="1", end="3"):
    return {"speaker": speaker, "speakerText": text, "startTime": start, "endTime": end}


def label(stem, dialogs, device=RECORDER, categories=("가전소음",)):
    return {
        "dataSet": "소음환경음성데이터",
        "version": "1.0",
        "mediaUrl": f"실험/{stem}_SD.wav",
        "recDevice": device,
        "recLen": 30,
        "typeInfo": [{"category": category} for category in categories],
        "speakers": [{"speaker": name} for name in ("화자1", "화자2")],
        "dialogs": dialogs,
    }


def prediction(source, index, side, text):
    return {
        "mediaUrl": source["mediaUrl"].replace("_SD.wav", f"_{side}.wav"),
        "recDevice": source["recDevice"],
        **source["dialogs"][index],
        "pred_text": text,
    }


def pair(source, index, sd, sn):
    return [prediction(source, index, "SD", sd), prediction(source, index, "SN", sn)]


def save_labels(tmp_path, labels):
    folder = tmp_path / "reference"
    folder.mkdir()
    for i, item in enumerate(labels):
        (folder / f"{i}.Json").write_text(json.dumps(item, ensure_ascii=False), encoding="utf-8")
    return folder


def save_predictions(tmp_path, name, records):
    path = tmp_path / f"{name}.jsonl"
    path.write_text(
        "".join(json.dumps(row, ensure_ascii=False) + "\n" for row in records), encoding="utf-8"
    )
    return [name, str(path)]


def run_cli(monkeypatch, directory, files):
    args = ["bench_noise", "--labels", str(directory)]
    for model, path in files:
        args.extend(["--prediction", model, path])
    monkeypatch.setattr(sys, "argv", args)
    bench_noise.main()


def test_shared_dialogs_pooled_by_device_and_recording(tmp_path, monkeypatch, capsys):
    a = label("원본가", [dialog("화자1", "가"), dialog("화자2", "나 다 라!")])
    b = label("원본나", [dialog("화자1", "abcdef", "1.250", "4")], categories=("버스", "비"))
    c = label("원본다", [dialog("화자1", "마바")], PHONE)
    records = (
        pair(a, 0, "하", "가")
        + pair(a, 1, "나다라", "")
        + pair(b, 0, "ABCDEF", "abcde")
        + pair(c, 0, "", "마바")
    )
    records[4]["startTime"] = "1.25"
    records[4]["mediaUrl"] = unicodedata.normalize("NFD", records[4]["mediaUrl"])
    files = [
        save_predictions(tmp_path, "alpha", records),
        save_predictions(tmp_path, "beta", reversed(records)),
    ]
    folder = save_labels(tmp_path, [c, a, b])
    before = {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file()}
    run_cli(monkeypatch, folder, files)
    raw = capsys.readouterr().out
    assert not any(word in raw for word in ("원본", "화자1", "abcdef", "나 다 라", "ABCDEF"))
    assert before == {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file()}
    result = json.loads(raw)
    assert result["label_version"] == "1.0"
    assert result["reference_sha256"] == result["paired_sha256"]
    recorder = result["by_device"][RECORDER]
    assert (recorder["compared"], recorder["recordings"], recorder["recording_speakers"]) == (
        3,
        2,
        3,
    )
    assert recorder["scores"]["alpha"] == recorder["scores"]["beta"]
    assert recorder["scores"]["alpha"] == pytest.approx(
        {
            "reference_chars": 10,
            "sd_errors": 1,
            "sn_errors": 4,
            "sd_cer_percent": 10,
            "sn_cer_percent": 40,
            "delta_pp": 30,
            "delta_se_pp": 16,
        }
    )
    phone = result["by_device"][PHONE]["scores"]["alpha"]
    assert phone["delta_pp"] == pytest.approx(-100)
    assert phone["delta_se_pp"] is None
    groups = result["by_device_and_noise"]
    assert sum(g["compared"] for g in groups) == len(records) // 2
    multi = next(g for g in groups if g["categories"] == ["버스", "비"])
    assert multi["compared"] == 1
    assert multi["scores"]["alpha"]["delta_pp"] == pytest.approx(100 / 6)


def test_coverage_counts_missing_sides_for_each_model_and_excludes_union(tmp_path):
    data = label("a", [dialog("화자1", "가", str(n), str(n + 1)) for n in range(4)])
    folder = save_labels(tmp_path, [data])
    all_rows = [p for i in range(4) for p in pair(data, i, "가", "가" if i == 1 else "틀림")]
    complete = save_predictions(tmp_path, "all", all_rows)
    sparse = save_predictions(tmp_path, "some", [all_rows[i] for i in (0, 2, 3, 5)])
    baseline = bench_noise.evaluate(folder, [complete])
    result = bench_noise.evaluate(folder, [complete, sparse])
    assert baseline["reference_sha256"] == result["reference_sha256"]
    assert baseline["paired_sha256"] != result["paired_sha256"]
    info = result["by_device"][RECORDER]
    assert (info["compared"], info["excluded"]) == (1, 3)
    assert info["coverage"]["some"] == {"both": 1, "sd_only": 1, "sn_only": 1, "neither": 1}
    assert info["coverage"]["all"]["both"] == len(data["dialogs"])
    assert info["scores"]["all"]["sn_errors"] == info["scores"]["some"]["sn_errors"] == 0


def test_no_common_pair_never_looks_like_zero_error(tmp_path):
    a = label("중복", [dialog("화자1", "하나")])
    b = dict(a, mediaUrl="다른폴더/중복_SD.wav")
    folder = save_labels(tmp_path, [a, b])
    rows = [prediction(a, 0, "SD", "하나"), prediction(b, 0, "SN", "하나")]
    files = [save_predictions(tmp_path, "one", rows)]
    result = bench_noise.evaluate(folder, files)["by_device"][RECORDER]
    assert (result["compared"], result["excluded"]) == (0, 2)
    assert result["scores"] is None


def test_identical_channel_labels_count_once_regardless_of_dialog_order(tmp_path):
    a = label("a", [dialog("화자1", "one"), dialog("화자2", "two")])
    b = dict(a, mediaUrl="실험/a_SN.WAV", dialogs=list(reversed(a["dialogs"])))
    folder = save_labels(tmp_path, [a, b])
    rows = pair(a, 0, "one", "one") + pair(a, 1, "two", "two")
    files = [save_predictions(tmp_path, "m", rows)]
    single = bench_noise.evaluate(folder / "0.Json", files)
    assert single == bench_noise.evaluate(folder, files)
    assert single["by_device"][RECORDER]["compared"] == len(a["dialogs"])


@pytest.mark.parametrize(
    ("field", "bad"),
    [
        ("mediaUrl", "다른경로/a_SN.wav"),
        ("mediaUrl", "실험/a_SN.mp3"),
        ("startTime", "1.001"),
        ("endTime", "3.001"),
        ("endTime", "NaN"),
        ("recDevice", PHONE),
        ("speaker", "화자2"),
        ("speakerText", "정답!"),
        ("pred_text", None),
        ("pred_text", True),
    ],
)
def test_reject_mismatched_turn_in_second_model_without_partial_output(
    field, bad, tmp_path, monkeypatch, capsys
):
    a = label("a", [dialog("화자1", "정답")])
    folder = save_labels(tmp_path, [a])
    good = pair(a, 0, "정답", "오답")
    wrong = [good[0], dict(good[1], **{field: bad})]
    files = [save_predictions(tmp_path, "x", good), save_predictions(tmp_path, "y", wrong)]
    with pytest.raises(SystemExit, match="2"):
        run_cli(monkeypatch, folder, files)
    out = capsys.readouterr()
    assert not out.out and "오답" not in out.err


@pytest.mark.parametrize(
    "fault", ["duplicate", "model", "broken", "duplicate_key", "missing_field", "not_object"]
)
def test_reject_ambiguous_or_corrupt_prediction(fault, tmp_path):
    a = label("a", [dialog("화자1", "네")])
    folder = save_labels(tmp_path, [a])
    rows = pair(a, 0, "네", "네")
    if fault == "duplicate":
        rows.append(dict(rows[0], startTime="1.0"))
    if fault == "missing_field":
        del rows[0]["pred_text"]
    if fault == "not_object":
        rows.append([])
    files = [save_predictions(tmp_path, "m", rows)]
    if fault == "model":
        files += files
    path = tmp_path / "m.jsonl"
    if fault == "broken":
        path.write_bytes(path.read_bytes() + b"{")
    if fault == "duplicate_key":
        path.write_text(path.read_text().replace('"pred_text":', '"pred_text":"x","pred_text":'))
    with pytest.raises(ValueError):
        bench_noise.evaluate(folder, files)


@pytest.mark.parametrize(
    "fault",
    [
        "empty",
        "duplicate",
        "conflicting",
        "version",
        "device",
        "interval",
        "overrun",
        "unlisted",
        "text",
        "speaker",
        "category",
    ],
)
def test_reject_invalid_reference_even_when_no_model_returned_that_clip(fault, tmp_path):
    a = label("a", [dialog("화자1", "원문")])
    b = deepcopy(a)
    b["mediaUrl"] = "실험/b_SD.wav"
    if fault == "duplicate":
        b["mediaUrl"] = a["mediaUrl"]
    if fault == "conflicting":
        b["mediaUrl"] = "실험/a_SN.wav"
        b["dialogs"][0]["speakerText"] = "다름"
    if fault == "version":
        b["version"] = "1.2"
    if fault == "device":
        b["recDevice"] = "미상"
    if fault == "interval":
        b["dialogs"][0]["startTime"] = "3"
    if fault == "overrun":
        b["dialogs"][0]["endTime"] = "30.01"
    if fault == "unlisted":
        b["dialogs"][0]["speaker"] = "화자3"
    if fault == "text":
        b["dialogs"][0]["speakerText"] = " ! "
    if fault == "speaker":
        b["dialogs"].append(dict(b["dialogs"][0]))
    if fault == "category":
        b["typeInfo"] = []
    folder = save_labels(tmp_path, [] if fault == "empty" else [a, b])
    with pytest.raises(ValueError):
        bench_noise.evaluate(folder, [save_predictions(tmp_path, "m", pair(a, 0, "원문", "원문"))])
