"""Cross-process tests using only synthetic or pinned public training fixtures."""

import hashlib
import io
import json
import multiprocessing
import subprocess
import sys
import tempfile
import unittest
from contextlib import ExitStack
from functools import cache
from multiprocessing.connection import wait
from pathlib import Path
from threading import Thread
from time import monotonic, time
from unittest.mock import Mock, patch

import numpy as np
from cryptography.exceptions import InvalidSignature
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from flwr.common import (
    ConfigRecord,
    Message,
    MessageType,
    RecordDict,
    bytes_to_ndarray,
    ndarray_to_bytes,
)
from flwr.common.secure_aggregation.secaggplus_constants import RECORD_KEY_CONFIGS, Key, Stage

from client.secagg_trial import Checkpoint, Ineligible, Sender, check_request, participate
from scripts.secagg_trial import (
    BOUND,
    COEFFICIENTS,
    MODEL,
    MODULUS,
    NODES,
    ROUND,
    SETUP,
    SIGNATURE_BYTES,
    STAGE_TIMEOUT,
    UNITS,
    TrialScope,
    decode_reply,
    encode_reply,
)
from server.secagg_trial import Intake, InterruptedRound, TrialGrid, reply, serve

ROOT = Path(__file__).resolve().parents[1]


@cache
def bridge():
    command = [
        "cargo",
        "build",
        "--locked",
        "-p",
        "seamone-server",
        "--example",
        "receive_trial",
        "--message-format=json",
    ]
    result = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE)
    artifacts = (json.loads(line) for line in result.stdout.splitlines())
    (binary,) = (
        Path(item["executable"])
        for item in artifacts
        if item.get("executable") and item["target"]["name"] == "receive_trial"
    )
    return binary


def provision(expires=None):
    keys = tuple(Ed25519PrivateKey.generate() for _ in NODES)
    roster = tuple(key.public_key().public_bytes_raw() for key in keys)
    return TrialScope(roster, int(time()) + 300 if expires is None else expires), keys


def directory():
    scratch = ROOT / ".tmp"
    scratch.mkdir(exist_ok=True)
    return tempfile.TemporaryDirectory(dir=scratch, prefix="admission-")


class CheckedPipe:
    """Examine actual outgoing frames locally without recording any payloads."""

    def __init__(self, pipe, local, attempts, retry=False):
        self.pipe = pipe
        self.local = local
        self.attempts = attempts
        self.retry = retry
        self.stages = iter((Stage.COLLECT_MASKED_VECTORS, Stage.UNMASK) if retry else Stage.all())

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        self.pipe.close()

    def recv_bytes(self, limit):
        data = self.pipe.recv_bytes(limit)
        if self.retry:
            if data != b"duplicate":
                raise AssertionError("retry was not acknowledged as a duplicate")
            self.retry = False
        return data

    def poll(self, timeout):
        return self.pipe.poll(timeout)

    def send_bytes(self, data):
        stage = next(self.stages)
        reply = decode_reply(stage, data[SIGNATURE_BYTES:])
        if stage == Stage.COLLECT_MASKED_VECTORS:
            factor, weights = map(bytes_to_ndarray, reply[Key.MASKED_PARAMETERS])
            if factor.shape != (1,) or weights.shape != self.local.shape:
                raise AssertionError("wrong masked vector shape")
            if np.array_equal(weights, self.local) or np.array_equal(
                weights, self.local + UNITS // 8
            ):
                raise AssertionError("clear vector on wire")
        if self.local.tobytes() in data or (self.local / UNITS).tobytes() in data:
            raise AssertionError("clear input in protocol frame")
        if stage in {Stage.COLLECT_MASKED_VECTORS, Stage.UNMASK}:
            self.attempts.append(stage)
        self.pipe.send_bytes(data)


def device_approval(local, point):
    try:
        local.send_bytes(point.value)
        if not local.poll(STAGE_TIMEOUT):
            raise TimeoutError("library did not respond")
        answer = local.recv_bytes(2)
    except (EOFError, OSError) as error:
        raise ValueError("library check failed") from error
    if answer not in {point.value + b"Y", point.value + b"N"}:
        raise ValueError("unexpected library response")
    return answer == point.value + b"Y"


def device(channel, node, sample, stop, scope, key, spare, local, expire_at_release):
    attempts = []
    denied = []

    def eligible(point):
        if not device_approval(local, point):
            denied.append(point)
            return False
        if expire_at_release and point == Checkpoint.RELEASE:
            stack.enter_context(patch("scripts.secagg_trial.time", return_value=scope.expires))
        return True

    with local, ExitStack() as stack:
        retry = CheckedPipe(spare, sample, attempts, retry=True) if spare is not None else None
        sender = Sender(scope, node, key, retry, eligible)
        participate(CheckedPipe(channel, sample, attempts), sender, sample, stop)
        if denied or expire_at_release:
            point = denied[0] if denied else Checkpoint.RELEASE
            expected = {Checkpoint.RETRY: 1, Checkpoint.RELEASE: 1 + int(spare is not None)}
            if attempts != [Stage.COLLECT_MASKED_VECTORS] * expected.get(point, 0):
                raise AssertionError("unexpected writes after revocation or expiry")


def coordinator(channels, output, intake, spares):
    grid = TrialGrid(channels, intake, spares)
    if not spares:
        serve(grid, output)
        return
    primary = channels[2]
    transmit = primary.send_bytes

    def lose_receipt(data):
        if data == b"stored":
            raise BrokenPipeError
        return transmit(data)

    with patch.object(primary, "send_bytes", lose_receipt):
        serve(grid, output)
    if spares:
        raise AssertionError("connection was not replaced")


def finish(workers, intake, stop, denied):
    for process in workers:
        process.join(10)
        if process.exitcode != 0:
            raise AssertionError("trial process did not exit cleanly")
    slots = {p.name for p in intake.directory.glob("*.slot")}
    if denied:
        stored = f"{ROUND}-1.slot" in slots
        if stored != (denied in {Checkpoint.RETRY, Checkpoint.RELEASE}):
            raise AssertionError("unexpected stored submission for revoked participant")
    elif not stop:
        if slots != {f"{ROUND}-{slot}.slot" for slot in range(len(NODES))}:
            raise AssertionError("wrong number of stored submissions")


def collect(result, checks, authorize, denied):
    """Forward device checks to the local fixture only. The server never gets these pipes."""
    deadline = monotonic() + len(Stage.all()) * STAGE_TIMEOUT + 15
    rejected = set()
    payload = None
    while checks or payload is None:
        readers = list(checks)
        if payload is None:
            readers.append(result)
        ready = wait(readers, timeout=max(0, deadline - monotonic()))
        if not ready:
            raise TimeoutError("no round result")
        for pipe in ready:
            if pipe is result:
                payload = result.recv_bytes(COEFFICIENTS * 8)
                continue
            try:
                point = Checkpoint(pipe.recv_bytes(1))
            except EOFError:
                del checks[pipe]
                continue
            node = checks[pipe]
            approved = authorize(node, point)
            if not approved:
                rejected.add((node, point))
            pipe.send_bytes(point.value + (b"Y" if approved else b"N"))
    if rejected != ({(2, denied)} if denied else set()):
        raise AssertionError("revocation was not checked at the requested point")
    return payload


def exchange(samples, stop, lose_ack, expires, authorize, denied, expire_at_release):
    """Spawn rather than fork so that the server never inherits the test vectors."""
    ctx = multiprocessing.get_context("spawn")
    scope, keys = provision(expires)
    workers = []
    with ExitStack() as stack:
        intake = Intake(scope, bridge(), Path(stack.enter_context(directory())))

        def launch(target, *args):
            process = ctx.Process(target=target, args=args)
            process.start()
            workers.append(process)

        def reap():
            for process in workers:
                if process.is_alive():
                    process.terminate()
                process.join(5)
                process.close()

        stack.callback(reap)
        result, output = ctx.Pipe(duplex=False)
        stack.enter_context(result)
        checks = {}
        with ExitStack() as ends:
            ends.enter_context(output)
            channels = {}
            spares = {}
            for node, sample in zip(NODES, samples, strict=True):
                server_end, device_end = ctx.Pipe()
                channels[node] = ends.enter_context(server_end)
                library, local = ctx.Pipe()
                checks[stack.enter_context(library)] = node
                retry = None
                if lose_ack and node == 2:
                    extra, replacement = ctx.Pipe()
                    spares[node] = ends.enter_context(extra)
                    retry = ends.enter_context(replacement)
                launch(
                    device,
                    ends.enter_context(device_end),
                    node,
                    sample,
                    stop if node == 2 else None,
                    scope,
                    keys[NODES.index(node)].private_bytes_raw(),
                    retry,
                    ends.enter_context(local),
                    expire_at_release and node == 2,
                )
            launch(coordinator, channels, output, intake, spares)
        payload = collect(result, checks, authorize, denied)
        finish(workers, intake, stop, denied)
    return payload


def synthetic_approval(_node, _point):
    return True


def run_round(
    samples,
    stop=None,
    *,
    authorize,
    lose_ack=False,
    expires=None,
    denied=None,
    expire_at_release=False,
):
    payload = exchange(samples, stop, lose_ack, expires, authorize, denied, expire_at_release)
    if expire_at_release:
        stop = Stage.UNMASK
    if denied:
        stop = Stage.UNMASK if denied == Checkpoint.RELEASE else Stage.COLLECT_MASKED_VECTORS
    if stop:
        if payload != stop.encode("ascii"):
            raise AssertionError("interrupted cohort produced a result")
        return
    mean = np.frombuffer(payload, dtype="<f8")
    expected_sum = np.sum(samples, axis=0, dtype=np.int64)
    if mean.shape != expected_sum.shape or not np.allclose(
        mean * (len(NODES) * UNITS), expected_sum, atol=1e-8, rtol=0
    ):
        raise AssertionError("incorrect aggregate")


def request(stage, node=1, **fields):
    config = ConfigRecord({Key.STAGE: stage, **fields})
    content = RecordDict({RECORD_KEY_CONFIGS: config})
    return Message(content, dst_node_id=node, message_type=MessageType.TRAIN, group_id=str(ROUND))


def fixture():
    samples = np.zeros((len(NODES), COEFFICIENTS), dtype="<i4")
    samples[:, :4] = [[BOUND, 0, -1, 0], [-1, -BOUND, 1, 1], [0, 1, 0, -5]]
    samples[:, -1] = [3, -4, 2]
    return samples


class TrialTests(unittest.TestCase):
    def setUp(self):
        self.scope, self.keys = provision()
        self.intake = Intake(self.scope, bridge(), Path(self.enterContext(directory())))

    def test_signed_sum(self):
        run_round(fixture(), authorize=synthetic_approval)

    def test_lost_ack(self):
        run_round(fixture(), lose_ack=True, authorize=synthetic_approval)

    def test_library_answer_must_match_device_and_checkpoint(self):
        for answer in (b"", b"Y", b"YY", b"\x00RY", b"\x01SY", b"\x01R?"):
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
                run_round(
                    fixture(),
                    lose_ack=point in {Checkpoint.RETRY, Checkpoint.RELEASE},
                    denied=point,
                    authorize=lambda n, p, target=point: n != 2 or p != target,
                )

    def test_revoked_retry_never_writes_the_spare(self):
        first, replacement = Mock(), Mock()
        first.recv_bytes.side_effect = EOFError
        review = Mock(side_effect=[True, False])
        sender = Sender(self.scope, 1, self.keys[0].private_bytes_raw(), replacement, review)
        with self.assertRaises(Ineligible):
            sender.send(first, Stage.COLLECT_MASKED_VECTORS, b"trial")
        self.assertEqual(
            [item.args[0] for item in review.call_args_list], [Checkpoint.SUBMIT, Checkpoint.RETRY]
        )
        first.send_bytes.assert_called_once()
        replacement.send_bytes.assert_not_called()

    def test_no_signature_or_write_when_last_share_is_revoked(self):
        channel = Mock()
        sender = Sender(self.scope, 2, self.keys[1].private_bytes_raw(), None, lambda _: False)
        sender.key = Mock(wraps=sender.key)
        with self.assertRaises(Ineligible):
            sender.send(channel, Stage.UNMASK, b"trial")
        sender.key.sign.assert_not_called()
        channel.send_bytes.assert_not_called()

    def test_device_distinguishes_a_broken_check_pipe_from_denial(self):
        for response in (b"SY", b"R?", b"", EOFError(), BrokenPipeError()):
            with self.subTest(response=response):
                local = Mock()
                local.recv_bytes.side_effect = [response]
                with self.assertRaises(ValueError):
                    device_approval(local, Checkpoint.RETRY)

    def test_expiry_on_replacement_before_last_share(self):
        run_round(fixture(), lose_ack=True, authorize=synthetic_approval, expire_at_release=True)

    def test_expired_retry_does_not_write_again(self):
        first, replacement = Mock(), Mock()
        first.recv_bytes.side_effect = EOFError
        sender = Sender(
            self.scope, 1, self.keys[0].private_bytes_raw(), replacement, lambda _: True
        )
        end = self.scope.expires
        with patch("scripts.secagg_trial.time", side_effect=[end - 1, end - 1, end - 1, end]):
            with self.assertRaisesRegex(ValueError, "expired round"):
                sender.send(first, Stage.COLLECT_MASKED_VECTORS, b"trial")
        first.send_bytes.assert_called_once()
        replacement.send_bytes.assert_not_called()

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
                run_round(fixture(), stage, authorize=synthetic_approval)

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
        for sample in (np.zeros(1, dtype="<i4"), np.full(COEFFICIENTS, BOUND + 1, dtype="<i4")):
            with self.assertRaises(ValueError):
                sender = Sender(
                    self.scope, 1, self.keys[0].private_bytes_raw(), None, lambda _: True
                )
                participate(None, sender, sample, None)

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
        other = Intake(TrialScope(other_keys, self.scope.expires), bridge(), self.intake.directory)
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
        header = self.scope.header(1)
        body = bytes(32 + 4 + COEFFICIENTS * 4)

        def receive(payload):
            return subprocess.run(
                [bridge(), self.intake.directory],
                input=payload,
                stdout=subprocess.PIPE,
                check=False,
            )

        other = TrialScope(provision()[0].keys, self.scope.expires)
        wrong_count = (
            MODEL[:-8] + (COEFFICIENTS - 1).to_bytes(4, "little") + header[len(MODEL) - 4 :]
        )
        wrong_slot = header[:-4] + len(NODES).to_bytes(4, "little")
        self.assertEqual(receive(header + body).stdout, b"stored\n")
        for invalid in (
            other.header(2) + body,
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


def library_approval(node, point):
    query = bytes([NODES.index(node)]) + point.value
    sys.stdout.buffer.write(query)
    sys.stdout.buffer.flush()
    answer = sys.stdin.buffer.read(len(query) + 1)
    if answer not in {query + b"Y", query + b"N"}:
        raise ValueError("missing or mismatched library decision")
    return answer == query + b"Y"


def public_fleurs(scenario):
    denied = {
        "success": None,
        "candidate": Checkpoint.PROTECT,
        "source": Checkpoint.SUBMIT,
        "revoke": Checkpoint.RETRY,
        "expiry": None,
    }[scenario]
    if sys.stdin.buffer.read(len(MODEL)) != MODEL:
        raise ValueError("wrong model or round")
    deadline = sys.stdin.buffer.read(8)
    expires = int.from_bytes(deadline, "little")
    if len(deadline) != 8 or expires <= time():
        raise ValueError("invalid fixture deadline")
    length = len(NODES) * COEFFICIENTS * 4
    data = sys.stdin.buffer.read(length)
    if len(data) != length:
        raise ValueError("wrong fixture length")
    samples = np.frombuffer(data, dtype="<i4").reshape(len(NODES), COEFFICIENTS)
    run_round(
        samples,
        lose_ack=scenario in {"success", "revoke", "expiry"},
        expire_at_release=scenario == "expiry",
        expires=expires,
        authorize=library_approval,
        denied=denied,
    )
    print(f"FLEURS SecAgg+ verified {scenario}", file=sys.stderr)


if __name__ == "__main__":
    if sys.argv[1:2] == ["--public-fleurs"]:
        public_fleurs(sys.argv[2])
    else:
        unittest.main()
