"""실제 발화와 표준어 대응문을 혼동하거나 누락된 발화를 비교하는 회귀를 막는다."""

import json
import sys

import pytest

from seamone_research import bench_dialect


def turn(uid, speaker, spoken, standard, start, marked):
    items = [
        {"id": i, "eojeol": word, "isDialect": i in marked}
        for i, word in enumerate(spoken.split(), 1)
    ]
    return {
        "id": uid,
        "speaker_id": speaker,
        "start": start,
        "end": start + 1,
        "dialect_form": spoken,
        "standard_form": standard,
        "eojeolList": items,
    }


def recording(name="녹음가"):
    return {
        "id": name,
        "metadata": {"category": "제주방언 > 일상 대화"},
        "speaker": [{"id": "1"}, {"id": "2"}],
        "utterance": [
            turn("a", "1", "작은 집?", "작은 집", 0, ()),
            turn("b", "1", "집드레", "집으로", 1.25, (1,)),
            turn("c", "2", "오늘 집드레 가", "오늘 집으로 가", 1.25, (2,)),
        ],
    }


def label_file(root, data, code="121", device="미상"):
    folder = root / data["id"]
    folder.mkdir()
    (folder / "label.Json").write_text(json.dumps(data), encoding="utf-8-sig")
    return [code, device, str(folder)]


def predictions(data, *texts):
    return [
        {
            "recording_id": data["id"],
            **{key: item[key] for key in ("id", "speaker_id", "start", "end", "dialect_form")},
            "pred_text": text,
        }
        for item, text in zip(data["utterance"], texts, strict=True)
    ]


def model_file(root, name, rows):
    path = root / f"{name}.jsonl"
    path.write_text("".join(json.dumps(row) + "\n" for row in rows), encoding="utf-8")
    return [name, str(path)]


def run_cli(monkeypatch, labels, models):
    args = ["bench_dialect"]
    for label in labels:
        args.extend(["--labels", *label])
    for model in models:
        args.extend(["--prediction", *model])
    monkeypatch.setattr(sys, "argv", args)
    bench_dialect.main()


def test_dialect_uses_spoken_reference_and_standard_rendering_is_an_error(
    tmp_path, monkeypatch, capsys
):
    data = recording()
    labels = [label_file(tmp_path, data)]
    a = predictions(data, "작은집", "집으로", "오늘 집드레 가")
    b = predictions(data, "", "집드레", "오늘 집드레 가")
    a[0]["start"] = 0.0
    models = [model_file(tmp_path, "A", a), model_file(tmp_path, "B", reversed(b))]
    before = {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file()}
    run_cli(monkeypatch, labels, models)
    raw = capsys.readouterr().out
    assert not any(word in raw for word in ("녹음가", "작은", "집드레", "집으로", "speaker_id"))
    assert before == {p: p.read_bytes() for p in tmp_path.rglob("*") if p.is_file()}
    result = json.loads(raw)
    assert result["reference_sha256"] == result["compared_sha256"]
    assert result == bench_dialect.evaluate(labels, list(reversed(models)))
    (group,) = result["groups"]
    assert (group["region"], group["device"], group["unclassified"]) == ("제주도", "미상", 0)
    assert group["shared_recording_speakers"] == 1
    plain = group["standard"]
    assert plain["scores"]["A"]["errors"] == 0
    assert plain["scores"]["B"]["cer_percent"] == pytest.approx(100)
    marked = group["dialectal"]
    assert (marked["compared"], marked["recording_speakers"], marked["recordings"]) == (2, 2, 1)
    assert (marked["reference_chars"], marked["distinct_standard_forms"]) == (9, 2)
    score = marked["scores"]["A"]
    assert (score["errors"], score["cer_percent"], score["matches_standard_form"]) == (
        2,
        pytest.approx(200 / 9),
        1,
    )
    assert marked["scores"]["B"]["matches_standard_form"] == 0


@pytest.mark.parametrize("bad", [7, "다른말"])
def test_invalid_word_correspondence_without_sentence_conflict(tmp_path, bad):
    data = recording()
    data["utterance"][0]["eojeolList"][0]["standard"] = bad
    rows = predictions(data, "작은 집", "", "")
    result = bench_dialect.evaluate([label_file(tmp_path, data)], [model_file(tmp_path, "A", rows)])
    group = result["groups"][0]
    assert group["unclassified"] == 1
    assert group["standard"]["scores"] is None


@pytest.mark.parametrize(
    ("hypothesis", "outcome"),
    [
        ("오늘 집으로 가요", "standard"),
        ("지금 오늘 집드레 가", "spoken"),
        ("오늘 집으로 집으로 가", "ambiguous"),
        ("오늘 가", "deleted"),
        ("오늘 산으로 가", "other"),
        ("오늘 집으로 가", "standard"),
    ],
)
def test_marked_word_with_other_edits_and_ties(tmp_path, hypothesis, outcome):
    data = recording()
    data["utterance"][2]["eojeolList"][1]["standard"] = "집으로"
    rows = predictions(data, "", "집드레", hypothesis)
    labels = [label_file(tmp_path, data)]
    result = bench_dialect.evaluate(labels, [model_file(tmp_path, "A", rows)])
    score = result["groups"][0]["dialectal"]["scores"]["A"]
    counts = score["dialect_words"]
    assert counts[outcome] == counts["unavailable"] == 1
    assert sum(counts.values()) == len(data["utterance"][1:])
    assert score["matches_standard_form"] == int(hypothesis == "오늘 집으로 가")
    without = bench_dialect.evaluate(labels, [model_file(tmp_path, "B", rows[:2])])
    assert without["groups"][0]["dialectal"]["scores"]["B"]["dialect_words"]["unavailable"] == 1


@pytest.mark.parametrize("alternative", ["집 으로", "집드레", "산으로", ""])
def test_unusable_word_alternative_cannot_change_character_error_rate(tmp_path, alternative):
    data = recording()
    data["utterance"][2]["eojeolList"][1]["standard"] = alternative
    rows = predictions(data, "", "집드레", "오늘 집으로 가")
    labels = [label_file(tmp_path, data)]
    models = [model_file(tmp_path, "A", rows)]
    before = bench_dialect.evaluate(labels, models)
    score = before["groups"][0]["dialectal"]["scores"]["A"]
    assert score["dialect_words"]["unavailable"] == len(data["utterance"][1:])
    assert score["matches_standard_form"] == 1
    data["utterance"][2]["eojeolList"][1]["standard"] = "집으로"
    (tmp_path / data["id"] / "label.Json").write_text(json.dumps(data))
    after = bench_dialect.evaluate(labels, models)
    assert before["reference_sha256"] != after["reference_sha256"]
    assert before["compared_sha256"] != after["compared_sha256"]
    assert after["groups"][0]["dialectal"]["scores"]["A"]["errors"] == score["errors"]


@pytest.mark.parametrize(
    ("spoken", "standard", "prediction", "expected"),
    [
        ("가 가 라", "나 나 라", "나 라", {"ambiguous": 2}),
        ("가 나", "나 다", "나", {"deleted": 1, "spoken": 1}),
        ("가 나", "나 다", "나 나", {"standard": 1, "spoken": 1}),
        ("가 나", "나 다", "", {"deleted": 2}),
    ],
)
def test_multiple_dialect_words_cannot_reuse_the_same_prediction(
    tmp_path, spoken, standard, prediction, expected
):
    data = recording()
    item = turn("a", "1", spoken, standard, 0, (1, 2))
    data["utterance"] = [item]
    for word, alternative in zip(item["eojeolList"], standard.split(), strict=True):
        word["standard"] = alternative
    model = model_file(tmp_path, "A", predictions(data, prediction))
    result = bench_dialect.evaluate([label_file(tmp_path, data)], [model])
    counts = result["groups"][0]["dialectal"]["scores"]["A"]["dialect_words"]
    assert {k: n for k, n in counts.items() if n} == expected


def test_only_common_ids_and_recording_local_speakers_count(tmp_path):
    first, other = recording(), recording("녹음나")
    labels = [label_file(tmp_path, data) for data in (first, other)]
    rows = predictions(first, "", "집드레", "") + predictions(other, "", "", "")
    a = model_file(tmp_path, "A", rows)
    b = model_file(tmp_path, "B", rows[:2] + rows[3:5])
    c = model_file(tmp_path, "C", [rows[2], rows[5]])
    baseline = bench_dialect.evaluate(labels, [a])
    common = bench_dialect.evaluate(labels[::-1], [a, b])
    assert baseline["reference_sha256"] == common["reference_sha256"]
    assert baseline["compared_sha256"] != common["compared_sha256"]
    group = common["groups"][0]
    assert group["shared_recording_speakers"] == len(labels)
    marked = group["dialectal"]
    assert (marked["compared"], marked["excluded"], marked["recording_speakers"]) == (2, 2, 2)
    assert marked["missing"] == {"A": 0, "B": 2}
    assert marked["scores"]["A"]["cer_percent"] == pytest.approx(50)
    none = bench_dialect.evaluate(labels, [b, c])["groups"][0]
    for name in ("standard", "dialectal"):
        assert none[name]["scores"] is None
        assert none[name]["compared"] == 0


def test_groups_do_not_mix_region_or_device(tmp_path):
    data = [recording(str(n)) for n in range(3)]
    data[2]["metadata"]["category"] = "충청방언 > 일상 대화"
    labels = [
        label_file(tmp_path, data[0], device="휴대폰"),
        label_file(tmp_path, data[1], device="녹음장치"),
        label_file(tmp_path, data[2], "122", "휴대폰"),
    ]
    rows = [row for rec in data for row in predictions(rec, "작은 집", "", "")]
    out = bench_dialect.evaluate(labels, [model_file(tmp_path, "B", rows)])
    assert {(g["region"], g["device"]) for g in out["groups"]} == {
        ("제주도", "휴대폰"),
        ("제주도", "녹음장치"),
        ("충청도", "휴대폰"),
    }
    assert all(g["standard"]["compared"] == 1 for g in out["groups"])


@pytest.mark.parametrize(
    "fault",
    [
        "missing",
        "missing_flag",
        "truncated",
        "reordered",
        "changed",
        "overwritten",
        "int_flag",
        "string_flag",
        "duplicate_word",
        "nonspeech",
    ],
)
def test_incomplete_or_inconsistent_annotations_are_not_standard_speech(tmp_path, fault):
    data = recording()
    item = data["utterance"][2]
    words = item["eojeolList"]
    if fault == "missing":
        del item["eojeolList"]
    if fault == "missing_flag":
        del words[1]["isDialect"]
    if fault == "truncated":
        del words[1:]
    if fault == "reordered":
        words.reverse()
    if fault == "changed":
        words[1]["eojeol"] = "집으로"
    if fault == "overwritten":
        words[1]["isDialect"] = False
    if fault == "int_flag":
        words[1]["isDialect"] = 1
    if fault == "string_flag":
        words[1]["isDialect"] = "false"
    if fault == "duplicate_word":
        words[1]["id"] = words[0]["id"]
    if fault == "nonspeech":
        data["utterance"][2] = turn("c", "2", "{laughing}", "{laughing}", 1, ())
    rows = predictions(data, "", "", "")
    out = bench_dialect.evaluate([label_file(tmp_path, data)], [model_file(tmp_path, "A", rows)])
    g = out["groups"][0]
    assert (g["unclassified"], g["standard"]["compared"], g["dialectal"]["compared"]) == (1, 1, 1)
    assert out["reference_sha256"] != out["compared_sha256"]


@pytest.mark.parametrize(
    ("field", "bad"),
    [
        ("recording_id", "기타"),
        ("id", "d"),
        ("speaker_id", "2"),
        ("dialect_form", "집으로"),
        ("start", True),
        ("end", 2.26),
        ("end", "2.25"),
        ("pred_text", None),
    ],
)
def test_wrong_second_model_rejects_without_partial_results(
    tmp_path, monkeypatch, capsys, field, bad
):
    rec = recording()
    labels = [label_file(tmp_path, rec)]
    rows = predictions(rec, "", "집으로", "")
    models = [model_file(tmp_path, "A", rows)]
    rows[1][field] = bad
    models.append(model_file(tmp_path, "B", rows))
    with pytest.raises(SystemExit, match="2"):
        run_cli(monkeypatch, labels, models)
    output = capsys.readouterr()
    assert not output.out and "집으로" not in output.err


@pytest.mark.parametrize(
    "fault",
    [
        "region",
        "duplicate_id",
        "duplicate_interval",
        "unregistered",
        "empty_reference",
        "start",
        "end",
        "speaker",
    ],
)
def test_reject_bad_label_even_when_no_model_returned_predictions(tmp_path, fault):
    data = recording()
    if fault == "region":
        data["metadata"]["category"] = "강원방언 > 사적 대화"
    if fault == "duplicate_id":
        data["utterance"][1]["id"] = "a"
    if fault == "duplicate_interval":
        data["utterance"][2]["speaker_id"] = "1"
    if fault == "unregistered":
        data["utterance"][1]["speaker_id"] = "없음"
    if fault == "empty_reference":
        data["utterance"][1]["dialect_form"] = " ? "
    if fault == "start":
        data["utterance"][1]["start"] = -1
    if fault == "end":
        data["utterance"][1]["end"] = 1.25
    if fault == "speaker":
        data["speaker"].append({"id": "1"})
    with pytest.raises(ValueError):
        bench_dialect.evaluate([label_file(tmp_path, data)], [model_file(tmp_path, "A", [])])


@pytest.mark.parametrize(
    "fault",
    [
        "unknown_source",
        "device",
        "duplicate_label",
        "duplicate_row",
        "duplicate_model",
        "empty_folder",
    ],
)
def test_reject_incomplete_sources_and_duplicate_inputs(tmp_path, fault):
    data = recording()
    labels = [label_file(tmp_path, data)]
    if fault == "unknown_source":
        labels[0][0] = "568"
    if fault == "device":
        labels[0][1] = " "
    if fault == "duplicate_label":
        labels += labels
    if fault == "empty_folder":
        empty = tmp_path / "empty"
        empty.mkdir()
        labels.append(["121", "미상", str(empty)])
    rows = predictions(data, "", "", "")
    if fault == "duplicate_row":
        rows += rows
    models = [model_file(tmp_path, "A", rows), model_file(tmp_path, "B", [])]
    if fault == "duplicate_model":
        models += models
    with pytest.raises(ValueError):
        bench_dialect.evaluate(labels, models)
