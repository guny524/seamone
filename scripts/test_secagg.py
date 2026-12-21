"""Cross-process tests using only synthetic or pinned public training fixtures."""

import multiprocessing
import sys
import unittest
from contextlib import ExitStack
from threading import Thread
from unittest.mock import patch

import numpy as np
from flwr.common import (
    ConfigRecord,
    Message,
    MessageType,
    RecordDict,
    bytes_to_ndarray,
    ndarray_to_bytes,
)
from flwr.common.secure_aggregation.secaggplus_constants import RECORD_KEY_CONFIGS, Key, Stage

from client.secagg_trial import check_request, participate
from scripts.secagg_trial import (
    BOUND,
    COEFFICIENTS,
    NODES,
    ROUND,
    SETUP,
    STAGE_TIMEOUT,
    UNITS,
    decode_reply,
    encode_reply,
)
from server.secagg_trial import InterruptedRound, TrialGrid, reply, serve


class CheckedPipe:
    """Examine actual outgoing frames locally without recording any payloads."""

    def __init__(self, pipe, local):
        self.pipe = pipe
        self.local = local
        self.stages = iter(Stage.all())

    def __enter__(self):
        return self

    def __exit__(self, *_args):
        self.pipe.close()

    def recv_bytes(self, limit):
        return self.pipe.recv_bytes(limit)

    def send_bytes(self, data):
        stage = next(self.stages)
        reply = decode_reply(stage, data)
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
        self.pipe.send_bytes(data)


def device(channel, node, sample, stop):
    participate(CheckedPipe(channel, sample), node, sample, stop)


def exchange(samples, stop):
    """Spawn rather than fork so that the server never inherits the test vectors."""
    ctx = multiprocessing.get_context("spawn")
    workers = []
    with ExitStack() as stack:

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
        with ExitStack() as ends:
            ends.enter_context(output)
            channels = {}
            for node, sample in zip(NODES, samples, strict=True):
                server_end, device_end = ctx.Pipe()
                channels[node] = ends.enter_context(server_end)
                launch(
                    device,
                    ends.enter_context(device_end),
                    node,
                    sample,
                    stop if node == 2 else None,
                )
            launch(serve, channels, output)
        if not result.poll(len(Stage.all()) * STAGE_TIMEOUT + 15):
            raise TimeoutError("no round result")
        payload = result.recv_bytes(COEFFICIENTS * 8)
        for process in workers:
            process.join(10)
            if process.exitcode != 0:
                raise AssertionError("trial process did not exit cleanly")
    return payload


def run_round(samples, stop=None):
    payload = exchange(samples, stop)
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
    def test_signed_sum(self):
        run_round(fixture())

    def test_participant_leaves(self):
        for stage in Stage.all():
            with self.subTest(stage=stage):
                run_round(fixture(), stage)

    def test_missing_or_duplicate_channel(self):
        with self.assertRaises(ValueError):
            TrialGrid({1: object(), 2: object()})
        with self.assertRaises(ValueError):
            TrialGrid(dict.fromkeys(NODES, object()))

    def test_closed_peer_does_not_wait_for_a_stalled_peer(self):
        with ExitStack() as stack:
            pairs = [multiprocessing.Pipe() for _ in NODES]
            for endpoints in pairs:
                for endpoint in endpoints:
                    stack.enter_context(endpoint)
            grid = TrialGrid({n: pair[0] for n, pair in zip(NODES, pairs, strict=True)})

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
                serve(channels, output)

    def test_no_extra_reply_fields(self):
        record = ConfigRecord({Key.MASKED_PARAMETERS: [b"fixture"], "text": "fixture"})
        with self.assertRaises(ValueError):
            encode_reply(Stage.COLLECT_MASKED_VECTORS, record)

    def test_reject_bad_local_inputs(self):
        for sample in (np.zeros(1, dtype="<i4"), np.full(COEFFICIENTS, BOUND + 1, dtype="<i4")):
            with self.assertRaises(ValueError):
                participate(None, 1, sample, None)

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


def public_fleurs():
    length = len(NODES) * COEFFICIENTS * 4
    data = sys.stdin.buffer.read(length + 1)
    if len(data) != length:
        raise ValueError("wrong fixture length")
    run_round(np.frombuffer(data, dtype="<i4").reshape(len(NODES), COEFFICIENTS))
    print("FLEURS SecAgg+ verified all coefficients of the three-device mean")


if __name__ == "__main__":
    if sys.argv[1:] == ["--public-fleurs"]:
        public_fleurs()
    else:
        unittest.main()
