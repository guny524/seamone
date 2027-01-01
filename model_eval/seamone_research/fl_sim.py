"""라벨 없는 FL 모의실험: 기기마다 라벨 없는 발화로 학생을 학습하고 서버가 합친다.

- 학생은 whisper-small 이고 글 디코더의 LoRA 만 학습한다
- 방법: A1 진짜 정답(상한), A2 큰 모델이 단 정답
  A3 학생이 단 정답에서 믿을 만한 조각만(입력에 SpecAugment 와 소음)
- A0(학습 없음)은 돌리지 않는다
  #2 가 잰 whisper-small 의 가설 글을 같은 표본의 앞부분으로 다시 센다
- 방법마다 같은 기기 뽑기(seed)와 같은 처음 LoRA 가중치에서 시작한다
  라운드마다 뽑힌 기기가 전역 가중치에서 자기 발화를 한 바퀴 학습하고
  서버가 발화 수로 가중 평균한다(fedavg.py)
- 마지막 라운드 뒤 시험 세트의 가설 글을 .tmp/research/hyp/fl-<방법><tag>/<세트>.jsonl 에 쌓는다
  score 와 compare 로 다시 센다
- 실행 설정, 라운드마다의 기록, 요약은 .tmp/research/fl_sim/<방법><tag>.jsonl 에 차례로 쌓는다
- 모델을 올리기 전에 평가 자료와 기기 데이터, 큰 모델의 정답을 대조한다
  같은 이름의 결과가 있으면 덮어쓰지 않고 멈춘다
- 자동 전사로 학습하는 A2 와 A3 는 연구용이다, 제품은 사람이 확인한 전사만 학습한다
"""

import argparse
import json
import math
import re
import time
from collections.abc import Iterator, Sequence
from dataclasses import asdict, dataclass
from pathlib import Path

import numpy as np

from seamone_research.cer import NORMALIZATION_VERSION, corpus_counts, normalize
from seamone_research.data import (
    EVAL_SETS,
    Utterance,
    ids_fingerprint,
    load_eval_ids,
    load_eval_set,
    parse_set_limits,
    read_audio,
    verify_eval_sets,
)
from seamone_research.fedavg import fedavg, sample_devices, state_megabytes
from seamone_research.fl_data import (
    DEVICES,
    SOURCE,
    TRAIN_FILE,
    UTTS_PER_DEVICE,
    Client,
    load_clients,
)
from seamone_research.fl_train import Student
from seamone_research.hypotheses import encode_row
from seamone_research.memory import release_memory
from seamone_research.models import MODEL_SPECS
from seamone_research.paths import fl_rounds_path, hypothesis_path
from seamone_research.pseudo_label import (
    RELIABLE_THRESHOLD,
    TEACHER,
    Labeled,
    load_teacher_labels,
    select_reliable,
)

STUDENT = "whisper-small"
STUDENT_DEVICE = "mps"
STUDENT_DTYPE = "float16"
SEED = 20261119
TRAIN_BATCH = 4
LABEL_BATCH = 8
EVAL_BATCH = 8
METHODS = ("a1", "a2", "a3")
EVAL_SETS_DEFAULT = "zeroth_ko=40 fleurs_ko=40 fleurs_en=20"


@dataclass(frozen=True)
class SimConfig:
    devices: int
    utts: int
    rounds: int
    per_round: int
    lr: float
    threshold: float
    eval_limits: dict[str, int]
    teacher: str = TEACHER
    tag: str = ""


def result_paths(name: str) -> list[Path]:
    """이름 하나로 쌓는 결과 파일 전부, 이번에 고르지 않은 시험 세트의 가설 글도 들어간다."""
    return [fl_rounds_path(name), *(hypothesis_path(f"fl-{name}", s) for s in EVAL_SETS)]


def _verify_settings(methods: Sequence[str], config: SimConfig) -> None:
    counts = (config.devices, config.utts, config.rounds, config.per_round)
    conditions = {
        f"방법은 {METHODS} 에서 겹치지 않게 하나 이상 고른다: {list(methods)}": bool(methods)
        and set(methods) <= set(METHODS)
        and len(set(methods)) == len(methods),
        f"기기, 발화, 라운드, 라운드마다의 기기 수는 1 이상이어야 한다: {counts}": min(counts) >= 1,
        f"기기 {config.devices}개에서 라운드마다 {config.per_round}개를 뽑을 수 없다": (
            config.per_round <= config.devices
        ),
        f"학습률은 0 보다 큰 유한한 수여야 한다: {config.lr}": 0 < config.lr < math.inf,
        f"믿음도 문턱은 0 이상 1 이하여야 한다: {config.threshold}": 0 <= config.threshold <= 1,
        f"FL_TAG 는 영문, 숫자, 점, 밑줄, 붙임표만 쓴다: {config.tag!r}": bool(
            re.fullmatch(r"[A-Za-z0-9._-]*", config.tag)
        ),
    }
    broken = [condition for condition, holds in conditions.items() if not holds]
    if broken:
        message = "실행 설정이 맞지 않는다\n" + "\n".join(broken)
        raise ValueError(message)


def verify_before_training(methods: Sequence[str], config: SimConfig) -> None:
    """내려받기와 학습 전에 설정, 결과 이름, 평가 자료를 대조한다, 파일을 만들거나 고치지 않는다."""
    _verify_settings(methods, config)
    existing = [p for m in methods for p in result_paths(f"{m}{config.tag}") if p.exists()]
    if existing:
        message = "이미 있는 결과를 덮어쓰지 않는다, FL_TAG 로 다른 이름을 준다\n" + "\n".join(
            str(p) for p in existing
        )
        raise ValueError(message)
    verify_eval_sets(config.eval_limits)


def run_settings(method: str, config: SimConfig, clients: Sequence[Client]) -> dict:
    """결과를 다시 만들 때 필요한 값, 큰 모델은 그 정답으로 학습하는 A2 에만 적는다."""
    eval_ids = load_eval_ids()["sets"]
    settings = asdict(config)
    del settings["eval_limits"], settings["teacher"]
    return settings | {
        "method": method,
        "teacher": config.teacher if method == "a2" else None,
        "teacher_revision": MODEL_SPECS[config.teacher].revision if method == "a2" else None,
        "student": STUDENT,
        "student_revision": MODEL_SPECS[STUDENT].revision,
        "device": STUDENT_DEVICE,
        "dtype": STUDENT_DTYPE,
        "seed": SEED,
        "train_batch": TRAIN_BATCH,
        "data": {"repo": SOURCE.repo_id, "revision": SOURCE.revision, "train_file": TRAIN_FILE},
        "clients": {c.name: [u.id for u in c.utterances] for c in clients},
        "eval": {
            name: {
                "n": limit,
                "revision": EVAL_SETS[name].revision,
                "ids_sha256": ids_fingerprint(eval_ids[name]["ids"]),
            }
            for name, limit in config.eval_limits.items()
        },
        "normalization": NORMALIZATION_VERSION,
    }


def label_by_student(student: Student, utterances: Sequence[Utterance]) -> list[Labeled]:
    """학생이 지금 전역 가중치로 정답을 달고 믿음도를 잰다."""
    labeled = []
    for start in range(0, len(utterances), LABEL_BATCH):
        chunk = utterances[start : start + LABEL_BATCH]
        waves = [read_audio(u) for u in chunk]
        texts = student.transcribe(waves, "ko")
        confidences = student.confidences(waves, texts)
        labeled += [Labeled(u.id, t, c) for u, t, c in zip(chunk, texts, confidences, strict=True)]
    return labeled


def cer_against_references(items: Sequence[Labeled], references: dict[str, str]) -> float | None:
    if not items:
        return None
    return corpus_counts((references[i.id], i.text) for i in items).cer


def confidence_and_error(items: Sequence[Labeled], references: dict[str, str]) -> list[list[float]]:
    """단 정답마다 [믿음도, 진짜 정답 대비 CER], 문턱을 어디에 둘지 살필 때 쓴다."""
    return [
        [round(i.confidence, 3), round(corpus_counts([(references[i.id], i.text)]).cer, 3)]
        for i in items
    ]


def training_pairs(
    method: str, client: Client, labels: dict[str, str]
) -> tuple[list[Utterance], list[str]]:
    """A1 은 진짜 정답, A2 와 A3 는 labels 의 정답을 쓴다(없거나 빈 글은 뺀다)."""
    if method == "a1":
        return list(client.utterances), [u.reference for u in client.utterances]
    kept = [(u, labels[u.id]) for u in client.utterances if normalize(labels.get(u.id, ""))]
    return [u for u, _ in kept], [text for _, text in kept]


def run_rounds(
    method: str,
    student: Student,
    clients: Sequence[Client],
    teacher_labels: dict[str, str],
    config: SimConfig,
    init_state: dict,
) -> Iterator[dict]:
    """라운드가 끝날 때마다 기록을 낸다, 끝까지 돌면 학생은 마지막 전역 가중치다."""
    global_state = {k: v.clone() for k, v in init_state.items()}
    rng = np.random.default_rng(SEED)
    references = {u.id: u.reference for c in clients for u in c.utterances}
    draws = sample_devices(len(clients), config.per_round, config.rounds, SEED)
    for round_number, device_indexes in enumerate(draws, start=1):
        started = time.perf_counter()
        student.load_lora_state(global_state)
        labels, record = teacher_labels, {"round": round_number, "devices": device_indexes}
        if method == "a3":
            selected = [u for i in device_indexes for u in clients[i].utterances]
            labeled = label_by_student(student, selected)
            kept = select_reliable(labeled, config.threshold)
            labels = {item.id: item.text for item in kept}
            record |= {
                "labeled": len(labeled),
                "kept": len(kept),
                "label_cer_all": cer_against_references(labeled, references),
                "label_cer_kept": cer_against_references(kept, references),
                "confidence_and_error": confidence_and_error(labeled, references),
            }
        updates, losses, train_seconds, trained = [], [], 0.0, 0
        for index in device_indexes:
            utterances, texts = training_pairs(method, clients[index], labels)
            if not utterances:
                continue
            student.load_lora_state(global_state)
            augment = rng if method == "a3" else None
            loss, seconds = student.train_client(utterances, texts, config.lr, TRAIN_BATCH, augment)
            updates.append((student.lora_state(), len(utterances)))
            losses.append(loss)
            train_seconds += seconds
            trained += len(utterances)
        if updates:
            global_state = fedavg(updates)
            record["update_mb"] = round(state_megabytes(updates[0][0]), 3)
        record |= {
            "trained_utterances": trained,
            "clients_with_update": len(updates),
            "mean_loss": sum(losses) / len(losses) if losses else None,
            "train_seconds": round(train_seconds, 2),
            "seconds_per_utterance": round(train_seconds / trained, 3) if trained else None,
            "round_seconds": round(time.perf_counter() - started, 1),
        }
        print(
            f"  {method} 라운드 {round_number}: {json.dumps(record, ensure_ascii=False)}",
            flush=True,
        )
        yield record
    student.load_lora_state(global_state)


def evaluate(student: Student, name: str, eval_limits: dict[str, int]) -> dict[str, float]:
    """시험 세트마다 받아써 가설 글을 새 파일에 쌓고 CER 을 돌려준다."""
    cers = {}
    for set_name, limit in eval_limits.items():
        utterances = load_eval_set(set_name, limit)
        language = EVAL_SETS[set_name].language
        path = hypothesis_path(f"fl-{name}", set_name)
        path.parent.mkdir(parents=True, exist_ok=True)
        pairs = []
        with path.open("x", encoding="utf-8") as out:
            for start in range(0, len(utterances), EVAL_BATCH):
                chunk = utterances[start : start + EVAL_BATCH]
                texts = student.transcribe([read_audio(u) for u in chunk], language)
                for utterance, text in zip(chunk, texts, strict=True):
                    out.write(
                        encode_row(utterance.id, utterance.reference, text, utterance.seconds)
                    )
                    pairs.append((utterance.reference, text))
                out.flush()
                print(f"  {name} 시험 {set_name} {len(pairs)}/{len(utterances)}", flush=True)
        cers[set_name] = corpus_counts(pairs).cer
    return cers


def run_method(
    method: str,
    student: Student,
    clients: Sequence[Client],
    teacher_labels: dict[str, str],
    config: SimConfig,
    init_state: dict,
) -> None:
    """방법 하나를 학습하고 시험한다, 기록 파일을 새로 만들어 끝난 라운드까지 남긴다."""
    started = time.perf_counter()
    name = f"{method}{config.tag}"
    path = fl_rounds_path(name)
    path.parent.mkdir(parents=True, exist_ok=True)
    with path.open("x", encoding="utf-8") as log:

        def append(record: dict) -> None:
            log.write(json.dumps(record, ensure_ascii=False) + "\n")
            log.flush()

        append({"settings": run_settings(method, config, clients)})
        for record in run_rounds(method, student, clients, teacher_labels, config, init_state):
            append(record)
        summary = {
            "method": method,
            "tag": config.tag,
            "eval_cer": evaluate(student, name, config.eval_limits),
            "seconds": round(time.perf_counter() - started, 1),
        }
        append(summary)
    print(f"{name} 끝: {json.dumps(summary, ensure_ascii=False)}", flush=True)


def run(methods: Sequence[str], config: SimConfig) -> None:
    verify_before_training(methods, config)
    clients = load_clients(config.devices, config.utts)
    utterances = [u for c in clients for u in c.utterances]
    teacher_labels = load_teacher_labels(config.teacher, utterances) if "a2" in methods else {}
    student = Student(STUDENT, STUDENT_DEVICE, STUDENT_DTYPE, SEED)
    init_state = student.lora_state()
    for method in methods:
        run_method(method, student, clients, teacher_labels, config, init_state)
        release_memory(STUDENT_DEVICE)


def parse_arguments(argv: Sequence[str] | None = None) -> tuple[list[str], SimConfig, bool]:
    """(방법 목록, 실행 설정, 대조만 하는지)를 돌려준다."""
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--methods", default="a2 a3")
    parser.add_argument("--devices", type=int, default=DEVICES)
    parser.add_argument("--utts", type=int, default=UTTS_PER_DEVICE)
    parser.add_argument("--rounds", type=int, default=2)
    parser.add_argument("--per-round", type=int, default=4)
    parser.add_argument("--lr", type=float, default=1e-4)
    parser.add_argument("--threshold", type=float, default=RELIABLE_THRESHOLD)
    parser.add_argument("--eval", default=EVAL_SETS_DEFAULT)
    parser.add_argument("--teacher", default=TEACHER, choices=sorted(MODEL_SPECS))
    parser.add_argument("--tag", default="", help="결과 이름 끝에 붙일 말(예: -lr3e-3)")
    parser.add_argument(
        "--check", action="store_true", help="설정과 결과 이름, 평가 자료만 대조하고 끝낸다"
    )
    args = parser.parse_args(argv)
    limits = parse_set_limits(args.eval, list(EVAL_SETS))
    config = SimConfig(
        devices=args.devices,
        utts=args.utts,
        rounds=args.rounds,
        per_round=args.per_round,
        lr=args.lr,
        threshold=args.threshold,
        eval_limits={name: n for name, n in limits.items() if n is not None},
        teacher=args.teacher,
        tag=args.tag,
    )
    return args.methods.split(), config, args.check


def main() -> None:
    methods, config, check_only = parse_arguments()
    if check_only:
        verify_before_training(methods, config)
        print("평가 자료와 실행 설정을 확인했다, 같은 이름의 결과도 없다")
        return
    run(methods, config)


if __name__ == "__main__":
    main()
