"""Cross-process tests using only synthetic or pinned public training fixtures."""

import hashlib
import io
import multiprocessing
import struct
import subprocess
import sys
import unittest
from contextlib import ExitStack
from pathlib import Path
from threading import Thread
from time import time
from unittest.mock import MagicMock, Mock, patch

import numpy as np
from cryptography.exceptions import InvalidSignature
from flwr.common import ConfigRecord, Context, RecordDict, ndarray_to_bytes
from flwr.common.secure_aggregation.secaggplus_constants import Key, Stage

from client.secagg_trial import (
    Checkpoint,
    Ineligible,
    Outbox,
    Sender,
    check_request,
    resume,
)
from scripts import test_device_restart, test_two_stage_evaluation
from scripts.decoder_trial import contribute, contributing_group
from scripts.secagg_harness import (
    EVIDENCE,
    Group,
    Scenario,
    admission,
    device_approval,
    device_bridge,
    directory,
    enroll,
    provision,
    request,
    run_round,
)
from scripts.secagg_trial import (
    BOUND,
    COEFFICIENTS,
    MODEL,
    MODULUS,
    NODES,
    ROUND,
    SETUP,
    RoundExpired,
    TrialScope,
    encode_reply,
)
from server.secagg_trial import Intake, InterruptedRound, TrialGrid, reply, serve


class TrialTests(unittest.TestCase):
    def setUp(self):
        self.scope, self.keys = provision()
        self.root = Path(self.enterContext(directory()))
        self.intake = Intake(self.scope, admission(), self.root / "server")
        enroll(self.intake.directory, self.scope.keys, self.scope.keys, self.scope.expires)

    def sender(self, node, spare, eligible):
        outbox = Outbox(device_bridge(), self.root / str(node), self.scope, node)
        key = self.keys[NODES.index(node)].private_bytes_raw()
        return Sender(outbox, key, spare, eligible), Context(0, node, {}, RecordDict(), {})

    def group(self):
        """Three new devices whose changes passed their own evaluation."""
        return contributing_group(Path(self.enterContext(directory())), *provision())

    def test_signed_sum(self):
        run_round(self.group())

    def test_the_largest_stored_inputs_are_summed_exactly(self):
        group = self.group()
        group.samples[:] = 0
        group.samples[:, :4] = [[BOUND, 0, -1, 0], [-1, -BOUND, 1, 1], [0, 1, 0, -5]]
        group.samples[:, -1] = [3, -4, 2]
        for node, sample in zip(NODES, group.samples, strict=True):
            self.replace_values(group.outboxes[node], sample)
        run_round(group)

    @staticmethod
    def replace_values(outbox, sample):
        """Stand in for the noise that this device could have drawn."""
        stored = outbox / f"{ROUND}.sample"
        place = stored.read_bytes()[: -4 * COEFFICIENTS]
        stored.write_bytes(place + sample.astype("<i4").tobytes())

    def test_lost_ack(self):
        run_round(self.group(), Scenario(lose_ack=True))

    def test_library_answer_must_match_device_and_checkpoint(self):
        for answer in (
            b"",
            b"Y" + EVIDENCE,
            b"\x01RY",
            b"\x01RY" + EVIDENCE[1:],
            b"\x00RY" + EVIDENCE,
            b"\x01SY" + EVIDENCE,
            b"\x01R?" + EVIDENCE,
        ):
            with (
                self.subTest(answer=answer),
                patch.object(sys, "stdin") as rx,
                patch.object(sys, "stdout") as tx,
            ):
                rx.buffer = io.BytesIO(answer)
                tx.buffer = io.BytesIO()
                with self.assertRaises(ValueError):
                    library_approval(2, Checkpoint.RETRY)
                self.assertEqual(tx.buffer.getvalue(), b"\x01R")

    def test_revocation_blocks_protection_submission_retry_or_release(self):
        for point in Checkpoint:
            with self.subTest(point=point):
                scenario = Scenario(
                    lose_ack=point in {Checkpoint.RETRY, Checkpoint.RELEASE}, denied=point
                )
                run_round(
                    self.group(),
                    scenario,
                    authorize=lambda n, p, target=point: (
                        None if (n, p) == (2, target) else EVIDENCE
                    ),
                )

    def test_a_new_review_during_the_round_is_not_the_reviewed_contribution(self):
        for point in (Checkpoint.SUBMIT, Checkpoint.RETRY, Checkpoint.RELEASE):
            with self.subTest(point=point):
                scenario = Scenario(
                    lose_ack=point in {Checkpoint.RETRY, Checkpoint.RELEASE}, superseded=point
                )
                run_round(
                    self.group(),
                    scenario,
                    authorize=lambda n, p, target=point: (
                        EVIDENCE[::-1] if (n, p) == (2, target) else EVIDENCE
                    ),
                )

    def test_revoked_retry_never_writes_the_spare(self):
        first, replacement = Mock(), Mock()
        first.recv_bytes.side_effect = EOFError
        review = Mock(side_effect=[EVIDENCE, None])
        sender, context = self.sender(1, replacement, review)
        contribute(sender.outbox.directory, self.scope, 1)
        with self.assertRaises(Ineligible):
            sender.send(first, Stage.COLLECT_MASKED_VECTORS, b"trial", context)
        self.assertEqual(
            [item.args[0] for item in review.call_args_list], [Checkpoint.SUBMIT, Checkpoint.RETRY]
        )
        first.send_bytes.assert_called_once()
        replacement.send_bytes.assert_not_called()

    def test_no_signature_or_write_when_last_share_is_revoked(self):
        channel = Mock()
        sender, context = self.sender(2, None, lambda _: None)
        sender.key = Mock(wraps=sender.key)
        with self.assertRaises(Ineligible):
            sender.send(channel, Stage.UNMASK, b"trial", context)
        sender.key.sign.assert_not_called()
        channel.send_bytes.assert_not_called()

    def test_device_distinguishes_a_broken_check_pipe_from_denial(self):
        broken = (EOFError(), BrokenPipeError())
        for response in (b"SY" + EVIDENCE, b"R?" + EVIDENCE, b"RY", b"", *broken):
            with self.subTest(response=response):
                local = Mock()
                local.recv_bytes.side_effect = [response]
                with self.assertRaises(ValueError):
                    device_approval(local, Checkpoint.RETRY)

    def test_expiry_on_replacement_before_last_share(self):
        run_round(self.group(), Scenario(lose_ack=True, expired=Checkpoint.RELEASE))

    def test_expired_retry_does_not_write_again(self):
        first, replacement = Mock(), Mock()
        sender, context = self.sender(1, replacement, lambda _: EVIDENCE)
        contribute(sender.outbox.directory, self.scope, 1)
        end = self.scope.expires
        with patch("scripts.secagg_trial.time", return_value=end - 1) as clock:

            def lose_receipt(_limit):
                clock.return_value = end
                raise EOFError

            first.recv_bytes.side_effect = lose_receipt
            with self.assertRaises(RoundExpired):
                sender.send(first, Stage.COLLECT_MASKED_VECTORS, b"trial", context)
            clock.return_value = end - 1
            with self.assertRaises(Ineligible):
                sender.recheck(Checkpoint.RETRY)
        first.send_bytes.assert_called_once()
        replacement.send_bytes.assert_not_called()

    def assert_closed(self, sender):
        stored = {path.name for path in sender.outbox.directory.iterdir()} - {"lock"}
        self.assertEqual(stored, {"active", f"{ROUND}.closed"})
        channel = Mock()
        resume(MagicMock(wraps=channel), sender)
        channel.send_bytes.assert_not_called()
        with self.assertRaisesRegex(Ineligible, "Closed"):
            sender.recheck(Checkpoint.RETRY)

    def expire_after(self, command, clock, outbox):
        """Move the clock to the deadline once the outbox has answered this command."""
        answer = outbox.call

        def call(name, payload=b""):
            result = answer(name, payload)
            if name == command:
                clock.return_value = self.scope.expires
            return result

        return patch.object(outbox, "call", call)

    def test_a_deadline_seen_before_the_first_send_survives_a_clock_set_back(self):
        end = self.scope.expires
        for node, command in ((1, "check"), (2, "seal")):
            with (
                self.subTest(command=command),
                patch("scripts.secagg_trial.time", return_value=end - 1) as clock,
            ):
                channel = Mock()
                sender, context = self.sender(node, None, lambda _: EVIDENCE)
                contribute(sender.outbox.directory, self.scope, node)
                with (
                    self.expire_after(command, clock, sender.outbox),
                    self.assertRaises(RoundExpired),
                ):
                    sender.send(channel, Stage.COLLECT_MASKED_VECTORS, b"trial", context)
                channel.send_bytes.assert_not_called()
                clock.return_value = end - 1
                self.assert_closed(self.sender(node, None, lambda _: EVIDENCE)[0])

    def test_a_deadline_seen_before_resending_survives_a_clock_set_back(self):
        end = self.scope.expires
        for node, command in ((1, "check"), (2, "sealed")):
            with (
                self.subTest(command=command),
                patch("scripts.secagg_trial.time", return_value=end - 1) as clock,
            ):
                first = Mock()
                first.recv_bytes.side_effect = EOFError
                sender, context = self.sender(node, None, lambda _: EVIDENCE)
                contribute(sender.outbox.directory, self.scope, node)
                with self.assertRaises(EOFError):
                    sender.send(first, Stage.COLLECT_MASKED_VECTORS, b"trial", context)
                first.send_bytes.assert_called_once()

                channel = Mock()
                restarted, _ = self.sender(node, None, lambda _: EVIDENCE)
                with (
                    self.expire_after(command, clock, restarted.outbox),
                    self.assertRaises(RoundExpired),
                ):
                    restarted.resend(channel)
                channel.send_bytes.assert_not_called()
                clock.return_value = end - 1
                self.assert_closed(self.sender(node, None, lambda _: EVIDENCE)[0])

    def test_a_change_without_its_own_evaluation_is_never_sent(self):
        channel = Mock()
        sender, context = self.sender(1, None, lambda _: EVIDENCE)
        sender.recheck(Checkpoint.PROTECT)
        with self.assertRaisesRegex(Ineligible, "Unevaluated"):
            sender.outbox.sampled()
        with self.assertRaisesRegex(Ineligible, "Unevaluated"):
            sender.send(channel, Stage.COLLECT_MASKED_VECTORS, b"trial", context)
        channel.send_bytes.assert_not_called()
        self.assertFalse((sender.outbox.directory / f"{ROUND}.sealed").exists())

    def test_unsolicited_duplicate_is_not_another_contribution(self):
        channels = {node: Mock() for node in NODES}
        intake = Mock()
        intake.admit.return_value = (object(), b"duplicate")
        grid = TrialGrid(channels, intake, {})
        with self.assertRaisesRegex(ValueError, "unexpected receipt"):
            grid.receive(channels[1], request(Stage.COLLECT_MASKED_VECTORS), {})
        channels[1].send_bytes.assert_not_called()

    def test_participant_leaves(self):
        for stage in Stage.all():
            with self.subTest(stage=stage):
                run_round(self.group(), Scenario(stop=stage))

    def test_missing_or_duplicate_channel(self):
        with self.assertRaises(ValueError):
            TrialGrid({1: object(), 2: object()}, self.intake, {})
        with self.assertRaises(ValueError):
            TrialGrid(dict.fromkeys(NODES, object()), self.intake, {})
        channels = {node: object() for node in NODES}
        for spares in ({1: channels[2]}, {4: object()}, dict.fromkeys(NODES, object())):
            with self.assertRaises(ValueError):
                TrialGrid(channels, self.intake, spares)

    def test_closed_peer_does_not_wait_for_a_stalled_peer(self):
        with ExitStack() as stack:
            pairs = [multiprocessing.Pipe() for _ in NODES]
            for endpoints in pairs:
                for endpoint in endpoints:
                    stack.enter_context(endpoint)
            grid = TrialGrid(
                {n: pair[0] for n, pair in zip(NODES, pairs, strict=True)}, self.intake, {}
            )

            def leave():
                with pairs[1][1] as peer:
                    peer.recv_bytes()

            departing = Thread(target=leave)
            departing.start()
            with self.assertRaises(InterruptedRound) as caught:
                grid.send_and_receive([request(Stage.SETUP, n) for n in NODES], timeout=1.0)
            departing.join(2)
            self.assertIsInstance(caught.exception.__cause__, (EOFError, ConnectionError))

    def test_oversized_frame_is_not_a_dropout(self):
        with ExitStack() as stack:
            channels = {}
            for node in NODES:
                server, peer = multiprocessing.Pipe()
                channels[node] = stack.enter_context(server)
                stack.enter_context(peer).send_bytes(b"xx")
            reader, output = multiprocessing.Pipe(duplex=False)
            stack.enter_context(reader)
            stack.enter_context(output)
            with patch("server.secagg_trial.FRAME_LIMIT", 1), self.assertRaises(OSError):
                serve(TrialGrid(channels, self.intake, {}), output)

    def test_no_extra_reply_fields(self):
        record = ConfigRecord({Key.MASKED_PARAMETERS: [b"fixture"], "text": "fixture"})
        with self.assertRaises(ValueError):
            encode_reply(Stage.COLLECT_MASKED_VECTORS, record)

    def test_reject_bad_local_inputs(self):
        sender, _ = self.sender(1, None, lambda _: EVIDENCE)
        outbox = sender.outbox
        contribute(outbox.directory, self.scope, 1)
        sender.recheck(Checkpoint.PROTECT)
        self.assertEqual(outbox.sampled().shape, (COEFFICIENTS,))
        for sample in (np.zeros(1, dtype="<i4"), np.full(COEFFICIENTS, BOUND + 1, dtype="<i4")):
            with (
                self.subTest(size=sample.size),
                patch.object(outbox, "call", return_value=sample.tobytes()),
                self.assertRaisesRegex(ValueError, "invalid local input"),
            ):
                outbox.sampled()
        self.replace_values(outbox.directory, np.full(COEFFICIENTS, BOUND + 1))
        with self.assertRaisesRegex(ValueError, "InvalidData"):
            outbox.sampled()

    def test_authentication_binds_slot_stage_and_session(self):
        stage = Stage.SETUP
        data = encode_reply(stage, ConfigRecord({Key.PUBLIC_KEY_1: b"x", Key.PUBLIC_KEY_2: b"y"}))
        frame = self.keys[0].sign(self.scope.signed_content(1, stage, data)) + data
        self.intake.admit(request(stage), frame)
        with self.assertRaises(InvalidSignature):
            self.intake.admit(request(stage, 2), frame)
        with self.assertRaises(InvalidSignature):
            self.intake.admit(request(Stage.UNMASK), frame)
        with self.assertRaises(InvalidSignature):
            self.intake.admit(request(stage), frame + b"x")
        other_keys = (self.scope.keys[0], *provision()[0].keys[1:])
        other = Intake(
            TrialScope(other_keys, self.scope.expires), admission(), self.intake.directory
        )
        with self.assertRaises(InvalidSignature):
            other.admit(request(stage), frame)

    def signed_vector(self, weight=17, first=MODULUS - 1):
        stage = Stage.COLLECT_MASKED_VECTORS
        values = np.full(COEFFICIENTS, MODULUS - 1, dtype=np.int64)
        values[0] = first
        factor = ndarray_to_bytes(np.array([weight], dtype=np.int64))
        record = ConfigRecord({Key.MASKED_PARAMETERS: [factor, ndarray_to_bytes(values)]})
        data = encode_reply(stage, record)
        return self.keys[0].sign(self.scope.signed_content(1, stage, data)) + data

    def test_persisted_masked_weight_and_frame(self):
        message = request(Stage.COLLECT_MASKED_VECTORS)
        frame = self.signed_vector()
        self.assertEqual(self.intake.admit(message, frame)[1], b"stored")
        for changed in (self.signed_vector(weight=18), self.signed_vector(first=1)):
            with self.assertRaisesRegex(ValueError, "submission rejected"):
                self.intake.admit(message, changed)
        self.assertEqual(self.intake.admit(message, frame)[1], b"duplicate")
        stored = (self.intake.directory / f"{ROUND}-0.slot").read_bytes()
        self.assertEqual(stored[:32], hashlib.sha256(frame).digest())
        self.assertEqual(stored[32:36], (17).to_bytes(4, "little"))
        self.assertTrue(stored[36:] == b"\xff" * (4 * COEFFICIENTS))

    def test_changed_retry_after_lost_receipt_is_not_forwarded(self):
        message = request(Stage.COLLECT_MASKED_VECTORS)
        channels = {node: Mock() for node in NODES}
        first, replacement = channels[1], Mock()
        grid = TrialGrid(channels, self.intake, {1: replacement})
        first.recv_bytes.return_value = self.signed_vector()
        first.send_bytes.side_effect = BrokenPipeError
        pending = {}
        self.assertIsNone(grid.receive(first, message, pending))
        first.send_bytes.assert_called_once_with(b"stored")
        replacement.recv_bytes.return_value = self.signed_vector(first=1)
        with self.assertRaisesRegex(ValueError, "submission rejected"):
            grid.receive(replacement, pending.pop(replacement), pending)
        replacement.send_bytes.assert_not_called()
        self.assertEqual(self.intake.admit(message, first.recv_bytes.return_value)[1], b"duplicate")

    def test_bridge_rejects_changed_scope_and_bad_payloads(self):
        header = self.intake.place(1)
        body = bytes(32 + 4 + COEFFICIENTS * 4)

        def receive(payload, rounds=self.intake.directory):
            return subprocess.run(
                [admission(), rounds],
                input=payload,
                stdout=subprocess.PIPE,
                check=False,
            )

        other_scope = TrialScope(provision()[0].keys, self.scope.expires)
        other = Intake(other_scope, admission(), self.intake.directory)
        self.assertNotEqual(receive(header + body, self.root / "not enrolled").returncode, 0)
        self.assertFalse((self.root / "not enrolled" / "active").exists())
        wrong_count = (
            MODEL[:-8] + (COEFFICIENTS - 1).to_bytes(4, "little") + header[len(MODEL) - 4 :]
        )
        wrong_slot = header[:-4] + len(NODES).to_bytes(4, "little")
        self.assertEqual(receive(header + body).stdout, b"stored\n")
        for invalid in (
            other.place(2) + body,
            wrong_count + body,
            wrong_slot + body,
            header + body + b"x",
            header + body[:-1],
        ):
            rejected = receive(invalid)
            self.assertNotEqual(rejected.returncode, 0)
            self.assertEqual(rejected.stdout, b"")
        self.assertEqual(receive(header + body).stdout, b"duplicate\n")
        self.assertEqual(len(list(self.intake.directory.glob("*.slot"))), 1)

    def test_reject_numbers_outside_masked_range_and_wrong_array_count(self):
        stage = Stage.COLLECT_MASKED_VECTORS
        for invalid in (-1, MODULUS):
            for frame in (self.signed_vector(weight=invalid), self.signed_vector(first=invalid)):
                with self.assertRaisesRegex(ValueError, "outside round"):
                    self.intake.admit(request(stage), frame)
        factor = ndarray_to_bytes(np.ones(1, dtype=np.int64))
        values = ndarray_to_bytes(np.zeros(COEFFICIENTS, dtype=np.int64))
        for fields in ([factor], [factor, values, values]):
            with self.assertRaises(ValueError):
                reply(
                    request(stage),
                    encode_reply(stage, ConfigRecord({Key.MASKED_PARAMETERS: fields})),
                )
        self.assertFalse(list(self.intake.directory.glob("*.slot")))

    def test_public_cohort_cannot_be_reduced(self):
        reduced = {**SETUP, Key.THRESHOLD: 2}
        with self.assertRaises(ValueError):
            check_request(request(Stage.SETUP, **reduced), 1, Stage.SETUP)
        with self.assertRaises(ValueError):
            check_request(request(Stage.SHARE_KEYS, **{"1": [], "2": []}), 1, Stage.SHARE_KEYS)
        incomplete = {Key.ACTIVE_NODE_ID_LIST: [1, 2], Key.DEAD_NODE_ID_LIST: [3]}
        with self.assertRaises(ValueError):
            check_request(request(Stage.UNMASK, **incomplete), 1, Stage.UNMASK)

    def test_wrong_vector_rejected_before_summation(self):
        stage = Stage.COLLECT_MASKED_VECTORS
        weight = ndarray_to_bytes(np.ones(1, dtype=np.int64))
        for bad in (np.ones(1, dtype=np.int64), np.full(COEFFICIENTS, np.nan)):
            record = ConfigRecord({Key.MASKED_PARAMETERS: [weight, ndarray_to_bytes(bad)]})
            with self.assertRaises(ValueError):
                reply(request(stage), encode_reply(stage, record))


def library_approval(node: int, point: Checkpoint) -> bytes | None:
    query = bytes([NODES.index(node)]) + point.value
    sys.stdout.buffer.write(query)
    sys.stdout.buffer.flush()
    answer = sys.stdin.buffer.read(len(query) + 33)
    decision, evidence = answer[: len(query) + 1], answer[len(query) + 1 :]
    if decision not in {query + b"Y", query + b"N"} or len(evidence) != 32:
        raise ValueError("missing or mismatched library decision")
    return evidence if decision == query + b"Y" else None


LIBRARY_SCENARIOS = {
    "success": Scenario(lose_ack=True),
    "candidate": Scenario(denied=Checkpoint.PROTECT),
    "source": Scenario(denied=Checkpoint.SUBMIT),
    "revoke": Scenario(lose_ack=True, denied=Checkpoint.RETRY),
    "expiry": Scenario(lose_ack=True, expired=Checkpoint.RELEASE),
    "restart": Scenario(restart=True),
    "restart-revoke": Scenario(restart=True, denied=Checkpoint.RETRY),
    "restart-source": Scenario(restart=True, denied=Checkpoint.RETRY),
    "restart-reconfirm": Scenario(restart=True, superseded=Checkpoint.RETRY),
    "restart-expiry": Scenario(restart=True, expired=Checkpoint.RETRY),
}


def library_input(length: int) -> bytes:
    data = sys.stdin.buffer.read(length)
    if len(data) != length:
        raise ValueError("wrong fixture length")
    return data


def library_group(rounds: Path) -> Group:
    """Name the roster to the libraries, then learn where each one stored its change."""
    if library_input(len(MODEL)) != MODEL:
        raise ValueError("wrong model or round")
    expires = int.from_bytes(library_input(8), "little")
    if expires <= time():
        raise ValueError("invalid fixture deadline")
    scope, keys = provision(expires)
    enroll(rounds, scope.keys, scope.keys, expires)
    sys.stdout.buffer.write(scope.session)
    sys.stdout.buffer.flush()
    samples, outboxes = [], {}
    for node in NODES:
        (length,) = struct.unpack("<I", library_input(4))
        outboxes[node] = Path(library_input(length).decode())
        samples.append(np.frombuffer(library_input(4 * COEFFICIENTS), dtype="<i4"))
    return Group(scope, keys, np.stack(samples), outboxes, rounds)


def library_round(name: str) -> None:
    """Run one round for a Rust test that owns the device libraries."""
    scenario = LIBRARY_SCENARIOS[name]
    with directory() as rounds:
        run_round(library_group(Path(rounds)), scenario, authorize=library_approval)
    print(f"SecAgg+ verified with device libraries: {name}", file=sys.stderr)


def load_tests(
    loader: unittest.TestLoader, tests: unittest.TestSuite, _pattern: str | None
) -> unittest.TestSuite:
    for module in (test_device_restart, test_two_stage_evaluation):
        tests.addTests(loader.loadTestsFromModule(module))
    return tests


if __name__ == "__main__":
    if sys.argv[1:2] == ["--library"]:
        library_round(sys.argv[2])
    else:
        unittest.main()
