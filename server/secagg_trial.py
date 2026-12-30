"""Server side of a fixed public round, with one local byte pipe per participant."""

import hashlib
import struct
import subprocess
from dataclasses import dataclass
from multiprocessing.connection import Connection, wait
from pathlib import Path
from time import monotonic

import numpy as np
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PublicKey
from flwr.common import (
    Code,
    ConfigRecord,
    Context,
    FitRes,
    Message,
    Parameters,
    RecordDict,
    Status,
    bytes_to_ndarray,
    recorddict_compat,
    serde,
)
from flwr.common.secure_aggregation.crypto.shamir import combine_shares
from flwr.common.secure_aggregation.secaggplus_constants import (
    RECORD_KEY_CONFIGS,
    Key,
    Stage,
)
from flwr.server.compat.grid_client_proxy import GridClientProxy
from flwr.server.compat.legacy_context import LegacyContext
from flwr.server.strategy import FedAvg
from flwr.server.workflow import SecAggPlusWorkflow
from flwr.server.workflow.constant import MAIN_CONFIGS_RECORD, MAIN_PARAMS_RECORD
from flwr.server.workflow.constant import Key as WorkflowKey

from scripts.secagg_trial import (
    CLIP,
    COEFFICIENTS,
    FRAME_LIMIT,
    LEVELS,
    MODULUS,
    NODES,
    ROUND,
    SIGNATURE_BYTES,
    STAGE_TIMEOUT,
    TrialScope,
    decode_reply,
)


class InterruptedRound(Exception):
    """One channel closed before the full group answered a protocol stage."""


def reply(request: Message, data: bytes) -> Message:
    """Flower expects empty FitRes metadata at the masked vector stage."""
    stage = request.content.config_records[RECORD_KEY_CONFIGS][Key.STAGE]
    content = RecordDict()
    record = decode_reply(stage, data)
    if stage == Stage.COLLECT_MASKED_VECTORS:
        for encoded, size in zip(record[Key.MASKED_PARAMETERS], (1, COEFFICIENTS), strict=True):
            array = bytes_to_ndarray(encoded)
            if array.shape != (size,) or array.dtype != np.int64:
                raise ValueError("unexpected masked vector")
            if array.min() < 0 or array.max() >= MODULUS:
                raise ValueError("masked coefficient outside round")
        empty = FitRes(Status(Code.OK, ""), Parameters([], "numpy.ndarray"), 1, {})
        content = recorddict_compat.fitres_to_recorddict(empty, False)
    content.config_records[RECORD_KEY_CONFIGS] = record
    return Message(content, reply_to=request)


def private_seeds(responses: list[Message]) -> tuple[bytes, ...]:
    """Rebuild the seed of each member's private mask from the shares of all members."""
    shares: dict[int, list[bytes]] = {node: [] for node in NODES}
    for response in responses:
        record = response.content.config_records[RECORD_KEY_CONFIGS]
        owners = record[Key.NODE_ID_LIST]
        if sorted(owners) != list(NODES):
            raise ValueError("incomplete shares")
        for owner, share in zip(owners, record[Key.SHARE_LIST], strict=True):
            shares[owner].append(share)
    return tuple(combine_shares(shares[node]) for node in NODES)


@dataclass(frozen=True)
class Intake:
    """The server receives public keys and derives each slot from the assigned channel.

    Enrollment must have started this round in the same directory.
    """

    scope: TrialScope
    executable: Path
    directory: Path

    def place(self, node: int) -> bytes:
        """The offer, group and slot that enrollment fixed for this participant."""
        slot = struct.pack("<I", NODES.index(node))
        return self.scope.offer + b"".join(self.scope.keys) + slot

    def admit(self, request: Message, frame: bytes) -> tuple[Message, bytes | None]:
        self.scope.check_deadline()
        node = request.metadata.dst_node_id
        stage = request.content.config_records[RECORD_KEY_CONFIGS][Key.STAGE]
        public = Ed25519PublicKey.from_public_bytes(self.scope.keys[NODES.index(node)])
        signature, data = frame[:SIGNATURE_BYTES], frame[SIGNATURE_BYTES:]
        public.verify(signature, self.scope.signed_content(node, stage, data))
        response = reply(request, data)
        if stage != Stage.COLLECT_MASKED_VECTORS:
            return response, None
        return response, self._store(node, response, frame)

    def _store(self, node: int, response: Message, frame: bytes) -> bytes:
        record = response.content.config_records[RECORD_KEY_CONFIGS]
        protected = b"".join(
            bytes_to_ndarray(array).astype("<u4").tobytes()
            for array in record[Key.MASKED_PARAMETERS]
        )
        self.scope.check_deadline()
        payload = self.place(node) + hashlib.sha256(frame).digest() + protected
        result = subprocess.run(
            [self.executable, self.directory],
            input=payload,
            stdout=subprocess.PIPE,
            timeout=STAGE_TIMEOUT,
            check=False,
        )
        if result.returncode or result.stdout not in {b"stored\n", b"duplicate\n"}:
            raise ValueError("masked submission rejected")
        return result.stdout.strip()


class TrialGrid:
    def __init__(self, channels: dict[int, Connection], intake: Intake, spares: dict):
        pipes = [*channels.values(), *spares.values()]
        if (
            set(channels) != set(NODES)
            or not spares.keys() <= channels.keys()
            or len(set(pipes)) != len(pipes)
        ):
            raise ValueError("missing or repeated participant")
        self.channels = channels
        self.intake = intake
        self.spares = spares
        self.retrying: set[int] = set()
        self.seeds: tuple[bytes, ...] = ()

    def receive(self, channel, request, pending):
        frame = channel.recv_bytes(FRAME_LIMIT)
        response, receipt = self.intake.admit(request, frame)
        if receipt is not None:
            node = request.metadata.dst_node_id
            expected = b"duplicate" if node in self.retrying else b"stored"
            if receipt != expected:
                raise ValueError("unexpected receipt")
            try:
                channel.send_bytes(receipt)
            except ConnectionError:
                if node not in self.spares:
                    raise
                channel.close()
                replacement = self.spares.pop(node)
                self.retrying.add(node)
                self.channels[node] = replacement
                pending[replacement] = request
                return None
            self.retrying.discard(node)
        return response

    def send_and_receive(self, messages, *, timeout):
        requests = list(messages)
        if sorted(m.metadata.dst_node_id for m in requests) != list(NODES):
            raise ValueError("incomplete cohort")
        stage = requests[0].content.config_records[RECORD_KEY_CONFIGS][Key.STAGE]
        pending = {self.channels[msg.metadata.dst_node_id]: msg for msg in requests}
        deadline = monotonic() + timeout
        try:
            for channel, msg in pending.items():
                channel.send_bytes(serde.message_to_proto(msg).SerializeToString())
            responses = []
            while pending:
                remaining = deadline - monotonic()
                if remaining <= 0:
                    raise TimeoutError
                ready = wait(list(pending), timeout=remaining)
                if not ready:
                    raise TimeoutError
                for channel in ready:
                    response = self.receive(channel, pending.pop(channel), pending)
                    if response is not None:
                        responses.append(response)
        except (ConnectionError, EOFError, TimeoutError) as exc:
            raise InterruptedRound(stage) from exc
        if stage == Stage.UNMASK:
            self.seeds = private_seeds(responses)
        return responses


def aggregate(grid: TrialGrid) -> np.ndarray:
    count = len(NODES)
    strategy = FedAvg(min_fit_clients=count, min_available_clients=count, accept_failures=False)
    context = LegacyContext(Context(0, 0, {}, RecordDict(), {}), strategy=strategy)
    for node in NODES:
        context.client_manager.register(GridClientProxy(node, grid, 0))
    context.state[MAIN_CONFIGS_RECORD] = ConfigRecord({WorkflowKey.CURRENT_ROUND: ROUND})
    initial = recorddict_compat.parameters_to_arrayrecord(Parameters([], "numpy.ndarray"), False)
    context.state[MAIN_PARAMS_RECORD] = initial
    workflow = SecAggPlusWorkflow(
        num_shares=count,
        reconstruction_threshold=1.0,
        max_weight=1.0,
        clipping_range=CLIP,
        quantization_range=LEVELS,
        modulus_range=MODULUS,
        timeout=STAGE_TIMEOUT,
    )
    workflow(grid, context)
    arrays = context.state.array_records[MAIN_PARAMS_RECORD].to_numpy_ndarrays()
    if len(arrays) != 1 or arrays[0].shape != (COEFFICIENTS,) or not np.isfinite(arrays[0]).all():
        raise ValueError("round did not produce a complete aggregate")
    return arrays[0]


def serve(grid: TrialGrid, output: Connection) -> None:
    """Report the seeds that open the stored sum, then Flower's own mean of it."""
    with output:
        try:
            result = aggregate(grid)
        except InterruptedRound as exc:
            output.send_bytes(str(exc).encode("ascii"))
        else:
            output.send_bytes(b"".join(grid.seeds) + result.astype("<f8").tobytes())
        finally:
            for channel in (*grid.channels.values(), *grid.spares.values()):
                channel.close()
