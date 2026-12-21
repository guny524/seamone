"""Device side of the public three-participant SecAgg+ trial."""

from collections.abc import Callable
from contextlib import ExitStack
from enum import Enum
from multiprocessing.connection import Connection

import numpy as np
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from flwr.client.mod import secaggplus_mod
from flwr.common import (
    Code,
    Context,
    FitRes,
    Message,
    MessageType,
    RecordDict,
    Status,
    ndarrays_to_parameters,
    recorddict_compat,
    serde,
)
from flwr.common.secure_aggregation.secaggplus_constants import (
    RECORD_KEY_CONFIGS,
    Key,
    Stage,
)

from scripts.secagg_trial import (
    BOUND,
    COEFFICIENTS,
    FRAME_LIMIT,
    NODES,
    ROUND,
    SETUP,
    STAGE_TIMEOUT,
    UNITS,
    RoundExpired,
    TrialScope,
    encode_reply,
)


def check_request(msg: Message, node: int, stage: str) -> None:
    metadata = msg.metadata
    if (
        metadata.dst_node_id != node
        or metadata.group_id != str(ROUND)
        or metadata.message_type != MessageType.TRAIN
    ):
        raise ValueError("wrong trial")
    config = dict(msg.content.config_records[RECORD_KEY_CONFIGS])
    if config.pop(Key.STAGE) != stage or (stage == Stage.SETUP and config != SETUP):
        raise ValueError("wrong protocol parameters")
    if stage == Stage.SHARE_KEYS and set(config) != {str(peer) for peer in NODES}:
        raise ValueError("incomplete roster")
    if stage == Stage.COLLECT_MASKED_VECTORS and (
        sorted(config[Key.SOURCE_LIST]) != [peer for peer in NODES if peer != node]
        or len(config[Key.CIPHERTEXT_LIST]) != len(NODES) - 1
    ):
        raise ValueError("missing peer contributions")
    if stage == Stage.UNMASK and (
        sorted(config[Key.ACTIVE_NODE_ID_LIST]) != list(NODES) or config[Key.DEAD_NODE_ID_LIST]
    ):
        raise ValueError("incomplete cohort")


class Checkpoint(bytes, Enum):
    PROTECT = b"P"
    SUBMIT = b"S"
    RETRY = b"R"
    RELEASE = b"U"


class Ineligible(Exception):
    """The local library no longer authorizes this exact contribution."""


class Sender:
    """Retry the already signed response on the replacement pipe after a lost receipt."""

    def __init__(
        self,
        scope: TrialScope,
        node: int,
        key: bytes,
        spare: Connection | None,
        eligible: Callable[[Checkpoint], bool],
    ):
        self.scope = scope
        self.node = node
        self.key = Ed25519PrivateKey.from_private_bytes(key)
        self.spare = spare
        self.eligible = eligible
        if self.key.public_key().public_bytes_raw() != scope.keys[NODES.index(node)]:
            raise ValueError("wrong participant key")

    def recheck(self, point: Checkpoint) -> None:
        if not self.eligible(point):
            raise Ineligible
        self.scope.header(self.node)

    def send(self, channel: Connection, stage: str, data: bytes) -> Connection:
        if stage == Stage.COLLECT_MASKED_VECTORS:
            self.recheck(Checkpoint.SUBMIT)
        elif stage == Stage.UNMASK:
            self.recheck(Checkpoint.RELEASE)
        content = self.scope.signed_content(self.node, stage, data)
        frame = self.key.sign(content) + data
        self.scope.header(self.node)
        channel.send_bytes(frame)
        if stage == Stage.COLLECT_MASKED_VECTORS:
            try:
                self.receipt(channel)
            except (ConnectionError, EOFError):
                if self.spare is None:
                    raise
                channel, self.spare = self.spare, None
                self.recheck(Checkpoint.RETRY)
                channel.send_bytes(frame)
                self.receipt(channel)
        return channel

    @staticmethod
    def receipt(channel: Connection) -> None:
        if not channel.poll(STAGE_TIMEOUT):
            raise TimeoutError
        if channel.recv_bytes(16) not in {b"stored", b"duplicate"}:
            raise ValueError("unexpected receipt")


def participate(channel: Connection, sender: Sender, sample: np.ndarray, stop: str | None) -> None:
    """The fixture driver supplies only this participant's local signed integers."""
    node = sender.node
    if (
        node not in NODES
        or sample.dtype != np.dtype("<i4")
        or sample.shape != (COEFFICIENTS,)
        or sample.min() < -BOUND
        or sample.max() > BOUND
    ):
        raise ValueError("invalid local input")

    def fit(request: Message, _context: Context) -> Message:
        sender.recheck(Checkpoint.PROTECT)
        values = ndarrays_to_parameters([sample.astype(np.float64) / UNITS])
        result = FitRes(Status(Code.OK, ""), values, 1, {})
        return Message(recorddict_compat.fitres_to_recorddict(result, False), reply_to=request)

    context = Context(0, node, {}, RecordDict(), {})
    with ExitStack() as stack:
        stack.enter_context(channel)
        if sender.spare is not None:
            stack.enter_context(sender.spare)
        for stage in Stage.all():
            try:
                frame = channel.recv_bytes(FRAME_LIMIT)
            except (EOFError, ConnectionError):
                return
            request = serde.message_from_proto(serde.ProtoMessage.FromString(frame))
            check_request(request, node, stage)
            if stage == stop:
                return
            try:
                response = secaggplus_mod(request, context, fit)
                record = response.content.config_records[RECORD_KEY_CONFIGS]
                data = encode_reply(stage, record)
                channel = sender.send(channel, stage, data)
            except (ConnectionError, EOFError, Ineligible, RoundExpired):
                return
