"""Each device evaluates its own change, then the server evaluates their mean."""

import struct
import subprocess
import unittest
from collections.abc import Sequence
from dataclasses import dataclass, replace
from pathlib import Path

import numpy as np
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

from scripts.decoder_trial import (
    RANK,
    RIGHT,
    UNTRAINED,
    VOCABULARY,
    WRONG,
    Contribution,
    Example,
    answer_evaluation,
    average,
    measure,
    set_version,
    train,
)
from scripts.secagg_harness import (
    EVIDENCE,
    Group,
    coordinator_bridge,
    directory,
    enroll,
    provision,
    run_round,
)
from scripts.secagg_trial import (
    ADAPTER,
    BASE,
    COEFFICIENTS,
    LAYOUT,
    NODES,
    ROUND,
    UNITS,
    TrialScope,
)

GROUPS = (b"koW", b"enW", b"koN")
SERVER_GROUPS = (b"koC", b"enC", b"koD")


@dataclass(frozen=True)
class Person:
    """The corrections one device trains on and the ones it keeps for evaluation."""

    training: tuple[Example, ...]
    withheld: tuple[Example, ...]
    evaluation_fails: bool = False


def improving(axis: int, **options) -> Person:
    group = GROUPS[axis % len(GROUPS)]
    return Person(
        (Example(f"person-{axis}/training", axis, 1.0, 0.0, RIGHT, group),),
        (Example(f"person-{axis}/withheld", axis, 4.0, 0.1, RIGHT, group),),
        **options,
    )


def regressing(axis: int) -> Person:
    """A device whose wrong correction undoes an answer that the base gets right."""
    return Person(
        (Example(f"person-{axis}/training", axis, 1.0, 0.0, WRONG),),
        (Example(f"person-{axis}/withheld", axis, 4.0, -0.1, RIGHT),),
    )


def trading(axis: int) -> Person:
    """A device that repairs one close answer and breaks one strongly voiced answer."""
    return Person(
        (Example(f"person-{axis}/training", axis, 1.0, 0.0),),
        (
            Example(f"person-{axis}/close", axis, 1.0, 0.05, RIGHT),
            Example(f"person-{axis}/strong", axis, 10.0, 0.1, WRONG),
        ),
    )


def traded_set(axes: Sequence[int]) -> tuple[Example, ...]:
    """Server answers that one whole change repairs and breaks in equal number.

    A third of a change still breaks the strongly voiced answer of each axis, but
    is too small to repair the close one.
    """
    group = SERVER_GROUPS[0]
    return tuple(
        example
        for axis in axes
        for example in (
            Example(f"server/{axis}/close", axis, 1.2, 0.03, UNTRAINED, group, (WRONG, UNTRAINED)),
            Example(f"server/{axis}/strong", axis, 9.0, 0.11, UNTRAINED, group, (UNTRAINED, RIGHT)),
        )
    )


def independent_set(axes: Sequence[int]) -> tuple[Example, ...]:
    """Server answers that the mean of three improving changes repairs."""
    return tuple(
        Example(
            f"server/{axis}",
            axis,
            12.0,
            0.12,
            UNTRAINED,
            SERVER_GROUPS[axis % len(SERVER_GROUPS)],
            (WRONG, UNTRAINED),
        )
        for axis in axes
    )


@dataclass(frozen=True)
class Collected:
    """A finished round. The server has its own record of it, the seeds and the roster."""

    scope: TrialScope
    seeds: tuple[bytes, ...]
    samples: np.ndarray


class Coordinator:
    """The server's own process. It gets keys, mask seeds and its own test results."""

    def __init__(self, root: Path, rounds: Path):
        self.root = root
        self.rounds = rounds

    def start(self, command: str) -> subprocess.Popen:
        return subprocess.Popen(
            [coordinator_bridge(), self.root, self.rounds, command],
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )

    @staticmethod
    def finish(process: subprocess.Popen, payload: bytes = b"") -> bytes:
        output, errors = process.communicate(payload)
        if process.returncode:
            raise ValueError(errors.decode() or f"exit {process.returncode}")
        return output

    def installed(self) -> tuple[int, np.ndarray]:
        scope = BASE + LAYOUT + struct.pack("<I", COEFFICIENTS)
        output = self.finish(self.start("installed"), scope)
        return int.from_bytes(output[:8], "little"), np.frombuffer(output[8:], dtype="<f4")

    def recover(self) -> int:
        scope = BASE + LAYOUT + struct.pack("<I", COEFFICIENTS)
        return int.from_bytes(self.finish(self.start("recover"), scope), "little")

    def propose(
        self, collected: Collected, examples: Sequence[Example], command: str = "release"
    ) -> subprocess.Popen:
        """Ask for the sum of a recorded round. No summed number is given."""
        process = self.start(command)
        process.stdin.write(BASE + LAYOUT + struct.pack("<I", COEFFICIENTS))
        process.stdin.write(struct.pack("<Q", ROUND) + ADAPTER)
        process.stdin.write(struct.pack("<IQ", len(NODES), collected.scope.expires))
        for keys in (collected.scope.keys, collected.seeds):
            process.stdin.write(struct.pack("<I", len(keys)) + b"".join(keys))
        process.stdin.write(set_version(examples))
        process.stdin.flush()
        return process

    def release(
        self,
        collected: Collected,
        examples: Sequence[Example],
        *,
        evaluation_fails: bool = False,
        command: str = "release",
    ) -> str:
        process = self.propose(collected, examples, command)
        answer_evaluation(process, examples, evaluation_fails)
        return self.finish(process).decode()

    def files(self) -> set[str]:
        return {path.name for path in self.root.iterdir()} - {"lock", "scope"}


class TwoStageEvaluationTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(directory()))
        self.server = Coordinator(self.root / "server", self.root / "rounds")

    def assert_independent(self, test_set: Sequence[Example], people: Sequence[Person]) -> None:
        """The server's test set shares nothing with what any device trained on or withheld."""
        local = [example for x in people for example in (*x.training, *x.withheld)]
        for name in ("source", "inputs", "answer", "group"):
            ours, theirs = ({getattr(x, name) for x in examples} for examples in (test_set, local))
            self.assertTrue(ours and theirs)
            self.assertEqual(ours & theirs, set(), name)

    def evaluate(self, people: Sequence[Person]) -> list[Contribution]:
        version, installed = self.server.installed()
        self.assertEqual(version, 0)
        contributions = []
        for place, person in enumerate(people):
            contribution = Contribution.evaluate(
                self.root / f"device-{place}",
                person.training,
                person.withheld,
                installed,
                fails=person.evaluation_fails,
            )
            self.addCleanup(contribution.leave)
            contributions.append(contribution)
        return contributions

    def enroll(self, contributions: Sequence[Contribution]):
        keys = [Ed25519PrivateKey.generate() for _ in contributions]
        devices = {key.public_key().public_bytes_raw(): key for key in keys}
        joined = [
            device
            for device, contribution in zip(devices, contributions, strict=True)
            if contribution.passed
        ]
        expires = provision()[0].expires
        members = enroll(self.server.rounds, list(devices), joined, expires)
        self.assertEqual(list(members), joined)
        return TrialScope(members, expires), tuple(devices[member] for member in members)

    def aggregate(self, contributions: Sequence[Contribution]) -> Collected:
        """Run the whole protocol. The test keeps the devices' inputs for its reference."""
        scope, keys = self.enroll(contributions)
        members = [contribution for contribution in contributions if contribution.passed]
        places = list(zip(NODES, members, strict=True))
        samples = np.stack([member.sample(scope, node, EVIDENCE) for node, member in places])
        outboxes = {node: member.directory for node, member in places}
        opened = run_round(Group(scope, keys, samples, outboxes, self.server.rounds))
        total = np.rint(opened.mean * (len(NODES) * UNITS)).astype(np.int64)
        np.testing.assert_array_equal(total, samples.sum(axis=0, dtype=np.int64))
        return Collected(scope, opened.seeds, samples)

    def test_a_passing_mean_matches_the_reference_and_becomes_the_next_version(self):
        people = [improving(axis) for axis in range(3)]
        test_set = independent_set(range(3))
        self.assert_independent(test_set, people)
        collected = self.aggregate(self.evaluate(people))
        samples = collected.samples
        record = self.server.release(collected, test_set)
        self.assertEqual(record.splitlines()[0], "outcome passed")
        self.assertIn("ko character 1 -> 0 of 1", record)

        version, adapter = self.server.installed()
        self.assertEqual(version, ROUND)
        reference = average(samples)
        np.testing.assert_allclose(adapter, reference, rtol=0, atol=1e-8)
        deployed = struct.pack("<Q", ROUND) + adapter.tobytes()
        self.assertEqual((self.server.root / "deployed").read_bytes(), deployed)

        fixed = np.random.default_rng(7).normal(size=(RANK, 6))
        changes = [(x / UNITS).reshape(VOCABULARY, RANK) @ fixed for x in samples]
        combined = adapter.astype(np.float64).reshape(VOCABULARY, RANK) @ fixed
        np.testing.assert_allclose(combined, np.mean(changes, axis=0), rtol=0, atol=1e-7)

        folders = (self.server.root, self.server.rounds)
        stored = b"".join(path.read_bytes() for root in folders for path in root.iterdir())
        for sample in samples:
            self.assertNotIn(sample.tobytes(), stored)
            self.assertNotIn((sample / UNITS).astype("<f4").tobytes(), stored)

    def test_only_the_recorded_round_and_its_own_seeds_can_be_released(self):
        test_set = independent_set(range(3))
        collected = self.aggregate(self.evaluate([improving(axis) for axis in range(3)]))
        other_roster = TrialScope(provision()[0].keys, collected.scope.expires)
        other_deadline = TrialScope(collected.scope.keys, collected.scope.expires + 1)
        invented = tuple(bytes([node]) + bytes(31) for node in NODES)
        for reason, claimed in (
            ("Scope", replace(collected, scope=other_roster)),
            ("Scope", replace(collected, scope=other_deadline)),
            ("Incomplete", replace(collected, seeds=collected.seeds[:2])),
            ("Unopened", replace(collected, seeds=(*collected.seeds[:2], invented[2]))),
            ("Unopened", replace(collected, seeds=invented)),
        ):
            with self.subTest(reason), self.assertRaisesRegex(ValueError, reason):
                self.server.finish(self.server.propose(claimed, test_set))
        elsewhere = Coordinator(self.server.root, self.root / "not enrolled")
        with self.assertRaisesRegex(ValueError, "Scope"):
            elsewhere.finish(elsewhere.propose(collected, test_set))
        self.assertEqual(self.server.files(), set())

        slot = self.server.rounds / f"{ROUND}-0.slot"
        stored = slot.read_bytes()
        slot.unlink()
        with self.assertRaisesRegex(ValueError, "Incomplete"):
            self.server.finish(self.server.propose(collected, test_set))
        slot.write_bytes(stored)
        self.assertIn("outcome passed", self.server.release(collected, test_set))

    def test_a_round_continues_without_the_one_device_that_regressed(self):
        people = [improving(0), regressing(3), improving(1), improving(2)]
        contributions = self.evaluate(people)
        self.assertEqual([x.passed for x in contributions], [True, False, True, True])
        self.assertIn("outcome regressed ko word", contributions[1].record)
        self.assertIn("ko word 0 -> 1 of 1", contributions[1].record)
        collected = self.aggregate(contributions)
        self.assertFalse(contributions[1].directory.exists())
        test_set = independent_set(range(3))
        self.assert_independent(test_set, people)
        self.assertIn("outcome passed", self.server.release(collected, test_set))
        reference = average(collected.samples)
        np.testing.assert_allclose(self.server.installed()[1], reference, rtol=0, atol=1e-8)

    def test_a_round_stops_when_an_exclusion_leaves_too_few_devices(self):
        excluded = {
            "outcome regressed ko word": regressing(3),
            "outcome unmeasured": improving(2, evaluation_fails=True),
        }
        for reason, person in excluded.items():
            with self.subTest(reason):
                contributions = self.evaluate([improving(0), improving(1), person])
                self.assertIn(reason, contributions[2].record)
                with self.assertRaisesRegex(ValueError, r"TooFew \{ joined: 2, minimum: 3 \}"):
                    self.enroll(contributions)
                self.assertFalse(any(x.directory.exists() for x in contributions))
                self.assertEqual(self.server.files(), set())
                self.assertFalse(self.server.rounds.exists())

    def test_changes_that_pass_alone_can_regress_together(self):
        people = [trading(axis) for axis in range(3)]
        test_set = traded_set(range(3))
        self.assert_independent(test_set, people)
        nothing = np.zeros(COEFFICIENTS, dtype="<f4")
        for person in people:
            alone = train(person.training, nothing)
            self.assertEqual(measure(test_set, alone), measure(test_set, nothing))
        contributions = self.evaluate(people)
        self.assertTrue(all(x.passed for x in contributions))
        collected = self.aggregate(contributions)

        record = self.server.release(collected, test_set)
        self.assertIn("outcome regressed ko character", record)
        self.assertIn("ko character 3 -> 6 of 6", record)
        self.assertEqual(self.server.installed()[0], 0)
        kept = {f"{ROUND}.candidate", f"{ROUND}.evaluation", f"{ROUND}-regressed.judgement"}
        self.assertEqual(self.server.files(), kept)
        candidate = (self.server.root / f"{ROUND}.candidate").read_bytes()
        rejected = np.frombuffer(candidate[8:], dtype="<f4")
        np.testing.assert_allclose(rejected, average(collected.samples), rtol=0, atol=1e-8)
        with self.assertRaisesRegex(ValueError, "Regressed"):
            self.server.finish(self.server.propose(collected, test_set))

    def test_a_failed_evaluation_or_a_stopped_installation_keeps_the_previous_version(self):
        people = [improving(axis) for axis in range(3)]
        test_set = independent_set(range(3))
        self.assert_independent(test_set, people)
        collected = self.aggregate(self.evaluate(people))
        record = self.server.release(collected, test_set, evaluation_fails=True)
        self.assertEqual(record.splitlines()[0], "outcome unmeasured")
        self.assertEqual(self.server.installed()[0], 0)
        self.assertNotIn("deployed", self.server.files())

        with self.assertRaisesRegex(ValueError, "exit 3"):
            self.server.release(collected, test_set, command="release-and-stop")
        self.assertEqual(self.server.installed()[0], 0)
        self.assertIn("installing", self.server.files())
        with self.assertRaisesRegex(ValueError, "Interrupted"):
            self.server.release(collected, test_set)
        self.assertEqual(self.server.recover(), 0)
        original = struct.pack("<Q", 0) + bytes(4 * COEFFICIENTS)
        self.assertEqual((self.server.root / "deployed").read_bytes(), original)
        self.assertIn("outcome passed", self.server.release(collected, test_set))
        self.assertEqual(self.server.installed()[0], ROUND)


if __name__ == "__main__":
    unittest.main()
