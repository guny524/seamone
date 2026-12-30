"""전사기 시각을 녹음에 맞출 때 줄어들거나 사라진 줄을 센다."""

from collections.abc import Iterator
from itertools import repeat

from seamone_research.bench_inputs import SAMPLE_RATE, required_integer, sample_counter

SAMPLES_PER_MS = SAMPLE_RATE // 1000
MAX_WINDOW_SAMPLES = 60 * SAMPLE_RATE
MAX_MS = 2**64 - 1
INTERVAL_SIZE = 2
MIN_DECODER_SAMPLES = {"fake": 1, "whisper-small": 1640}
COUNTS = ("decoded", "emitted", "clipped", "zero_duration", "outside", "normalized_empty")


def _interval(pair: object) -> tuple[int, int]:
    if (
        not isinstance(pair, list)
        or len(pair) != INTERVAL_SIZE
        or any(type(n) is not int or not 0 <= n <= MAX_MS for n in pair)
        or pair[0] > pair[1]
    ):
        raise ValueError("전사기가 반환한 시작과 끝은 순서대로 나열한 음이 아닌 정수 ms여야 한다")
    return pair[0], pair[1]


def _window(source: dict, pairs: list) -> tuple[dict, list[tuple[int, int]]]:
    """녹음 입력의 끝을 ms 단위로 올린 뒤, 마지막 샘플까지만 남긴다."""
    start, end = source["start"], source["end"]
    if not isinstance(pairs, list) or end - start > MAX_WINDOW_SAMPLES:
        raise ValueError("전사 입력마다 최대 60초 구간 안에서 얻은 시각 목록이 필요하다")
    duration_ms = (end - start + SAMPLES_PER_MS - 1) // SAMPLES_PER_MS
    emitted = []
    clipped = zero_duration = outside = 0
    for pair in pairs:
        left, right = _interval(pair)
        if left == right:
            zero_duration += 1
        elif left >= duration_ms:
            outside += 1
        else:
            clipped += right > duration_ms
            emitted.append(
                (start + left * SAMPLES_PER_MS, min(end, start + right * SAMPLES_PER_MS))
            )
    empty = len(emitted) - source["nonempty_segments"]
    if empty < 0:
        raise ValueError("시각을 맞춘 뒤 남은 줄보다 글이 있는 줄이 많다")
    return {
        "start": start,
        "end": end,
        "decoded_ms": pairs,
        "decoded": len(pairs),
        "emitted": len(emitted),
        "clipped": clipped,
        "zero_duration": zero_duration,
        "outside": outside,
        "normalized_empty": empty,
    }, emitted


def _totals(windows: list[dict]) -> dict:
    return {
        **{field: sum(row[field] for row in windows) for field in COUNTS},
        "no_output_windows": sum(row["decoded"] == 0 for row in windows),
        "all_dropped_windows": sum(row["decoded"] > 0 and row["emitted"] == 0 for row in windows),
    }


def report(predictions: dict, ranges: list[dict]) -> dict:
    """글자 정규화로 빈 줄을 빼기 전의 모든 전사 줄과 원래 시각을 대조한다."""
    trace = predictions["decoded_ms"]
    if not isinstance(trace, list) or len(trace) != len(ranges):
        raise ValueError("실제 전사 입력 수와 전사기가 돌려준 시각 목록 수가 다르다")
    windows = []
    for source, pairs, chunk in zip(ranges, trace, predictions["chunks"], strict=True):
        row, emitted = _window(source, pairs)
        if emitted != [(s["start"], s["end"]) for s in chunk["segments"]]:
            raise ValueError("원래 시각을 입력 구간에 맞춘 결과가 실제 전사 줄과 다르다")
        windows.append(row)
    return {"windows": windows, "totals": _totals(windows)}


def _check_fields(saved: dict, expected: dict) -> None:
    if not isinstance(saved, dict) or set(saved) != set(expected):
        raise ValueError("전사 시각 보고서의 항목이 잘못됐다")
    for field, count in expected.items():
        if field != "decoded_ms" and required_integer(saved, field) != count:
            raise ValueError("기록한 전사 줄 수나 입력 범위가 원래 시각과 다르다")


def checked_trace(run: dict) -> tuple[dict, list[list[tuple[int, int]]]] | None:
    """보고서의 합계를 검증하고 각 입력에 남은 줄의 원본 녹음 시각을 복원한다."""
    if "window_timestamps" not in run:
        return None
    trace = run["window_timestamps"]
    if (
        not isinstance(trace, dict)
        or set(trace) != {"windows", "totals"}
        or not isinstance(trace["windows"], list)
        or len(trace["windows"]) != len(run["input_ranges"])
    ):
        raise ValueError("전사 시각 보고서와 입력 구간 목록이 맞지 않는다")
    intervals = []
    for saved, source in zip(trace["windows"], run["input_ranges"], strict=True):
        if not isinstance(saved, dict):
            raise ValueError("입력 구간마다 전사 시각 보고서가 필요하다")
        row, emitted = _window(source, saved.get("decoded_ms"))
        _check_fields(saved, row)
        intervals.append(emitted)
    totals = _totals(trace["windows"])
    _check_fields(trace["totals"], totals)
    return totals, intervals


def decoder_input(run: dict, called: list) -> dict:
    """실제 호출 기록을 전사기별 최소 길이와 대조한다. 과거 실행의 호출 여부는 추정하지 않는다."""
    trace = run.get("window_timestamps")
    minimum = MIN_DECODER_SAMPLES.get(run.get("engine"))
    if minimum is None or not isinstance(trace, dict):
        raise ValueError("디코더 호출을 확인하려면 전사기와 입력별 시각 기록이 필요하다")
    windows = trace["windows"]
    if not isinstance(called, list) or len(called) != len(windows):
        raise ValueError("입력 구간별 디코더 호출 기록이 필요하다")
    samples = too_short = empty = 0
    for ran, window in zip(called, windows, strict=True):
        length = window["end"] - window["start"]
        if type(ran) is not bool or ran != (length >= minimum):
            raise ValueError("디코더 호출 여부와 전사기가 받는 입력 길이가 맞지 않는다")
        if ran:
            samples += length
            empty += window["decoded"] == 0
        elif window["decoded"]:
            raise ValueError("디코더를 호출하지 않은 구간에 전사 줄이 있다")
        else:
            too_short += length
    num_calls = sum(called)
    return {
        "called": called,
        "totals": {
            "called_windows": num_calls,
            "called_samples": samples,
            "called_seconds": samples / SAMPLE_RATE,
            "too_short_windows": len(windows) - num_calls,
            "too_short_samples": too_short,
            "empty_after_call_windows": empty,
        },
    }


def checked_decoder_input(run: dict) -> dict | None:
    """대조를 마친 입력 시각을 사용해 호출 기록과 합계를 확인한다."""
    if "decoder_input" not in run:
        return None
    saved = run["decoder_input"]
    if not isinstance(saved, dict) or set(saved) != {"called", "totals"}:
        raise ValueError("디코더 호출 기록과 집계가 필요하다")
    totals = decoder_input(run, saved["called"])["totals"]
    recorded = saved["totals"]
    if recorded != totals or any(
        type(value) is not int and (field != "called_seconds" or type(value) is not float)
        for field, value in recorded.items()
    ):
        raise ValueError("디코더 호출 기록과 집계가 다르다")
    return totals


def called_ranges(run: dict) -> list[tuple[int, int]]:
    """검증한 입력에서 실제로 디코더를 호출한 구간만 원본 시각으로 반환한다."""
    return [
        (window["start"], window["end"])
        for window, ran in zip(run["input_ranges"], run["decoder_input"]["called"], strict=True)
        if ran
    ]


def reference_inputs(run: dict) -> Iterator[dict | None]:
    """검증한 호출 기록과 정답 시간의 교집합을 구한다. 겹말은 각 발화에서 따로 센다."""
    references = run["coverage"]["utterances"]
    if "decoder_input" not in run:
        yield from repeat(None, len(references))
        return
    called = sample_counter(called_ranges(run))
    for ref in references:
        start, end = ref["start"], ref["end"]
        selected = ref["selected_samples"]
        sent = called(start, end)
        status = ref["status"]
        if status == "no_text":
            status = "called_no_text" if sent else "too_short_only"
        yield {
            "status": status,
            "unselected_samples": end - start - selected,
            "too_short_samples": selected - sent,
            "called_samples": sent,
        }


def compare_decoder_input(full: dict, detected: dict) -> dict:
    """시각 처리를 검증한 두 보고서에서 디코더에 전달된 음성의 길이만 비교한다."""
    before, after = checked_decoder_input(full), checked_decoder_input(detected)
    delta = None
    if before is not None and after is not None:
        delta = (after["called_samples"] - before["called_samples"]) / SAMPLE_RATE
    return {"full": before, "detected": after, "called_delta_seconds": delta}
