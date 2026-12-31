"""A small public decoder with the output adapter's shape, for evaluation tests.

It scores a few candidate tokens per example. Each token's score is a fixed base
score plus its adapter row times the example's features. The features stand for
the hidden state after the fixed factor, so the scores are linear in the adapter.
"""

import hashlib
import struct
import subprocess
from collections import Counter
from collections.abc import Iterable, Sequence
from dataclasses import dataclass
from pathlib import Path

import numpy as np

from scripts.secagg_harness import EVIDENCE, Group, device_bridge, enroll
from scripts.secagg_trial import ADAPTER, COEFFICIENTS, NODES, UNITS, TrialScope

RANK = 4
VOCABULARY = COEFFICIENTS // RANK
WRONG, RIGHT, UNTRAINED = 11, 29, 40
UNAVAILABLE = b"\xff" * 4


@dataclass(frozen=True)
class Example:
    """One confirmed answer. `lead` is the base score of the first token minus the second."""

    source: str
    axis: int
    strength: float
    lead: float
    answer: int = RIGHT
    group: bytes = b"koW"
    tokens: tuple[int, int] = (WRONG, RIGHT)

    @property
    def inputs(self) -> tuple[int, float, float]:
        """What the decoder reads, without the source name or the confirmed answer."""
        return self.axis, self.strength, self.lead

    @property
    def digest(self) -> bytes:
        return hashlib.sha256(self.source.encode()).digest()

    def scores(self, adapter: np.ndarray) -> np.ndarray:
        rows = adapter.reshape(VOCABULARY, RANK)[list(self.tokens), self.axis]
        return np.array([self.lead, 0.0]) + rows.astype(np.float64) * self.strength

    def correct(self, adapter: np.ndarray) -> bool:
        first, second = self.scores(adapter)
        return self.tokens[int(second > first)] == self.answer


def train(examples: Iterable[Example], installed: np.ndarray, rate: float = 0.08) -> np.ndarray:
    """One cross-entropy gradient step on the examples, as the change to send."""
    change = np.zeros((VOCABULARY, RANK))
    for example in examples:
        scores = example.scores(installed)
        probabilities = np.exp(scores - scores.max())
        probabilities /= probabilities.sum()
        for token, probability in zip(example.tokens, probabilities, strict=True):
            error = probability - float(token == example.answer)
            change[token, example.axis] -= rate * error * example.strength
    return change.astype("<f4").reshape(-1)


def measure(examples: Sequence[Example], adapter: np.ndarray) -> bytes:
    """Error counts per language and metric in the bridge's format, without text."""
    totals = Counter(example.group for example in examples)
    errors = Counter(example.group for example in examples if not example.correct(adapter))
    groups = [group + struct.pack("<QQ", errors[group], totals[group]) for group in totals]
    return struct.pack("<I", len(groups)) + b"".join(groups)


def set_version(examples: Sequence[Example]) -> bytes:
    return hashlib.sha256(repr(tuple(examples)).encode()).digest()


def read_exactly(stream, length: int) -> bytes:
    data = stream.read(length)
    if len(data) != length:
        raise ValueError("the bridge stopped early")
    return data


def answer_evaluation(process: subprocess.Popen, examples: Sequence[Example], fails: bool) -> None:
    """Measure the installed adapter, then the candidate, as the bridge sends them."""
    for _ in range(2):
        adapter = np.frombuffer(read_exactly(process.stdout, 4 * COEFFICIENTS), dtype="<f4")
        process.stdin.write(UNAVAILABLE if fails else measure(examples, adapter))
        process.stdin.flush()
        if fails:
            return


@dataclass
class Contribution:
    """One device's trained change between its own evaluation and the round."""

    process: subprocess.Popen
    directory: Path
    passed: bool
    record: str

    @classmethod
    def evaluate(
        cls,
        directory: Path,
        training: Sequence[Example],
        withheld: Sequence[Example],
        installed: np.ndarray,
        *,
        fails: bool = False,
    ) -> "Contribution":
        def digests(examples):
            return struct.pack("<I", len(examples)) + b"".join(x.digest for x in examples)

        process = subprocess.Popen(
            [device_bridge(), directory, "contribute"],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
        process.stdin.write(ADAPTER + struct.pack("<I", COEFFICIENTS))
        process.stdin.write(installed.astype("<f4").tobytes())
        process.stdin.write(train(training, installed).tobytes())
        process.stdin.write(digests(training) + digests(withheld) + set_version(withheld))
        process.stdin.flush()
        answer_evaluation(process, withheld, fails)
        passed, length = struct.unpack("<?I", read_exactly(process.stdout, 5))
        return cls(process, directory, passed, read_exactly(process.stdout, length).decode())

    def sample(self, scope: TrialScope, node: int, evidence: bytes) -> np.ndarray:
        """Take a place in the round and get the stored noisy integers."""
        request = scope.place(node) + evidence + struct.pack("<Q", scope.now())
        output, errors = self.process.communicate(request)
        if self.process.returncode or len(output) != 4 * COEFFICIENTS:
            raise ValueError(f"no contribution: {errors.decode()}")
        return np.frombuffer(output, dtype="<i4")

    def leave(self) -> None:
        self.process.communicate()


def contribute(directory: Path, scope: TrialScope, node: int) -> np.ndarray:
    """Pass one small change through its own evaluation into this device's outbox."""
    axis = NODES.index(node)
    contribution = Contribution.evaluate(
        directory,
        [Example(f"fixture-{node}/training", axis, 1.0, 0.0)],
        [Example(f"fixture-{node}/withheld", axis, 4.0, 0.1)],
        np.zeros(COEFFICIENTS, dtype="<f4"),
    )
    if not contribution.passed:
        raise AssertionError(contribution.record)
    return contribution.sample(scope, node, EVIDENCE)


def contributing_group(root: Path, scope: TrialScope, keys: Sequence) -> Group:
    """Enroll three devices whose changes passed their own evaluation."""
    outboxes = {node: root / str(node) for node in NODES}
    samples = np.stack([contribute(outboxes[node], scope, node) for node in NODES])
    enroll(root / "rounds", scope.keys, scope.keys, scope.expires)
    return Group(scope, keys, samples, outboxes, root / "rounds")


def average(samples: Sequence[np.ndarray]) -> np.ndarray:
    """The reference mean of the devices' changes, computed directly from their integers."""
    return np.sum(samples, axis=0, dtype=np.int64) / (len(samples) * UNITS)
