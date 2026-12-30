"""단일 마이크 한국어 녹음에서 겹말과 단독 발화의 화자별 전사 시간을 비교한다."""

from collections import defaultdict
from dataclasses import asdict

from seamone_research.bench_inputs import recording_pair, sample_range, score_recording
from seamone_research.cer import NORMALIZATION_VERSION, count_errors, normalize
from seamone_research.overlap_timeline import Turn, measure


def _turns(row: dict, *, reference: bool) -> list[Turn]:
    key = "ref" if reference else "text"
    rows = row.get("turns")
    if not isinstance(rows, list) or (reference and not rows):
        raise ValueError("정답은 한 줄 이상, 전사는 빈 목록까지 허용한다")
    turns = []
    for item in rows:
        if not isinstance(item, dict) or set(item) != {"speaker", "start", "end", key}:
            raise ValueError(f"각 발화에 speaker, start, end, {key}가 필요하다")
        start, end = sample_range(item, row["input_samples"])
        speaker, text = item["speaker"], item[key]
        if (reference or speaker is not None) and (type(speaker) is not int or speaker <= 0):
            raise ValueError("화자 번호는 양의 정수이며 미확정 전사에만 null을 쓴다")
        if not isinstance(text, str):
            raise ValueError("전사 내용은 문자열이어야 한다")
        if reference and not normalize(text):
            raise ValueError("정규화 후 정답이 비어 있다")
        turns.append(Turn(speaker, start, end, text))
    return turns


def _transcripts(turns: list[Turn]) -> dict[int, str]:
    parts = defaultdict(list)
    for turn in sorted(turns, key=lambda t: (t.start, t.end)):
        parts[turn.speaker].append(turn.text)
    return {speaker: " ".join(lines) for speaker, lines in parts.items()}


def _content(reference: list[Turn], output: list[Turn]) -> dict[int, dict]:
    if any(line.speaker is None for line in output):
        return {}
    transcripts = _transcripts(output)
    result = {}
    for speaker, ref in _transcripts(reference).items():
        counts = count_errors(ref, transcripts.get(speaker, ""))
        result[speaker] = {
            "errors": counts.errors,
            "chars": counts.reference_chars,
            "cer": counts.cer,
        }
    return result


def evaluate(labels: dict, predictions: dict) -> dict:
    recording = recording_pair(labels, predictions)
    reference = _turns(labels, reference=True)
    lines = _turns(predictions, reference=False)
    speakers = {turn.speaker for turn in reference}
    if any(line.speaker is not None and line.speaker not in speakers for line in lines):
        raise ValueError("전사 화자 번호와 정답 화자 번호의 대응을 확인해야 한다")
    output = [line for line in lines if normalize(line.text)]
    clock, times = measure(reference, output)
    content = _content(reference, output)
    return {
        **recording,
        "normalization": NORMALIZATION_VERSION,
        "timeline": asdict(clock),
        "speakers": [
            {"speaker": speaker, **asdict(times[speaker]), "content": content.get(speaker)}
            for speaker in sorted(speakers)
        ],
    }


def main() -> None:
    score_recording(__doc__, evaluate)


if __name__ == "__main__":
    main()
