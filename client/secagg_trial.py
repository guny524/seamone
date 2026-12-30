"""Device side of the public three-participant SecAgg+ trial."""

import struct
import subprocess
from collections.abc import Callable, Iterable
from contextlib import ExitStack
from enum import Enum
from multiprocessing.connection import Connection
from pathlib import Path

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
    """The local library or outbox no longer authorizes this exact contribution."""


class Outbox:
    """The device's durable place in the round, kept by the Rust client.

    The caller provides evidence of the current review, source and adapter with
    each check. Any later call for the same round needs the same evidence.
    """

    def __init__(self, executable: Path, directory: Path, scope: TrialScope, node: int):
        self.executable = executable
        self.directory = directory
        self.scope = scope
        self.node = node
        self.evidence = bytes(32)

    def call(self, command: str, payload: bytes = b"") -> bytes:
        now = struct.pack("<Q", self.scope.now())
        result = subprocess.run(
            [self.executable, self.directory, command],
            input=self.scope.place(self.node) + self.evidence + now + payload,
            capture_output=True,
            timeout=STAGE_TIMEOUT,
            check=False,
        )
        if result.returncode == 0:
            return result.stdout
        reason = result.stderr.decode()
        if reason == "Expired":
            raise RoundExpired(reason)
        if reason in {"Superseded", "Closed", "Unevaluated"}:
            raise Ineligible(reason)
        raise ValueError(f"outbox refused the round: {reason}")

    def check(self, evidence: bytes) -> None:
        self.evidence = evidence
        self.call("check")

    def sampled(self) -> np.ndarray:
        """The noisy integers of the change that passed this device's own evaluation."""
        sample = np.frombuffer(self.call("sampled"), dtype="<i4")
        if sample.shape != (COEFFICIENTS,) or sample.min() < -BOUND or sample.max() > BOUND:
            raise ValueError("invalid local input")
        return sample

    def seal(self, frame: bytes, state: RecordDict) -> tuple[bytes, RecordDict]:
        """Store the first request with the protocol state that can finish it."""
        encoded = serde.recorddict_to_proto(state).SerializeToString()
        return self._open(self.call("seal", struct.pack("<I", len(frame)) + frame + encoded))

    def sealed(self) -> tuple[bytes, RecordDict] | None:
        stored = self.call("sealed")
        return self._open(stored) if stored else None

    def close(self) -> None:
        self.call("close")

    @staticmethod
    def _open(stored: bytes) -> tuple[bytes, RecordDict]:
        (length,) = struct.unpack_from("<I", stored)
        frame, state = stored[4 : 4 + length], stored[4 + length :]
        return frame, serde.recorddict_from_proto(serde.ProtoRecordDict.FromString(state))


class Sender:
    """Send each signed response once, and only the stored one after a lost receipt."""

    def __init__(
        self,
        outbox: Outbox,
        key: bytes,
        spare: Connection | None,
        eligible: Callable[[Checkpoint], bytes | None],
    ):
        self.outbox = outbox
        self.scope = outbox.scope
        self.node = outbox.node
        self.key = Ed25519PrivateKey.from_private_bytes(key)
        self.spare = spare
        self.eligible = eligible
        if self.key.public_key().public_bytes_raw() != self.scope.keys[NODES.index(self.node)]:
            raise ValueError("wrong participant key")

    def recheck(self, point: Checkpoint) -> None:
        evidence = self.eligible(point)
        if evidence is None:
            self.outbox.close()
            raise Ineligible(point.name)
        self.outbox.check(evidence)
        self.check_deadline()

    def check_deadline(self) -> None:
        """Record a passed deadline, so that a clock set back cannot reopen the round."""
        try:
            self.scope.check_deadline()
        except RoundExpired:
            self.outbox.close()
            raise

    def transmit(self, channel: Connection, frame: bytes) -> None:
        self.check_deadline()
        channel.send_bytes(frame)

    def send(self, channel: Connection, stage: str, data: bytes, context: Context) -> Connection:
        if stage == Stage.COLLECT_MASKED_VECTORS:
            self.recheck(Checkpoint.SUBMIT)
        elif stage == Stage.UNMASK:
            self.recheck(Checkpoint.RELEASE)
        content = self.scope.signed_content(self.node, stage, data)
        frame = self.key.sign(content) + data
        if stage == Stage.COLLECT_MASKED_VECTORS:
            frame, context.state = self.outbox.seal(frame, context.state)
        self.transmit(channel, frame)
        if stage == Stage.UNMASK:
            self.outbox.close()
        if stage == Stage.COLLECT_MASKED_VECTORS:
            try:
                self.receipt(channel)
            except (ConnectionError, EOFError):
                if self.spare is None:
                    raise
                channel, self.spare = self.spare, None
                self.recheck(Checkpoint.RETRY)
                self.transmit(channel, frame)
                self.receipt(channel)
        return channel

    def resend(self, channel: Connection) -> Context | None:
        """After a restart, send the stored request again without protecting anew."""
        self.recheck(Checkpoint.RETRY)
        sealed = self.outbox.sealed()
        if sealed is None:
            return None
        frame, state = sealed
        self.transmit(channel, frame)
        self.receipt(channel)
        return Context(0, self.node, {}, state, {})

    @staticmethod
    def receipt(channel: Connection) -> None:
        if not channel.poll(STAGE_TIMEOUT):
            raise TimeoutError
        if channel.recv_bytes(16) not in {b"stored", b"duplicate"}:
            raise ValueError("unexpected receipt")


def participate(channel: Connection, sender: Sender, stop: str | None) -> None:
    """Protect and send what the outbox stored after this device's own evaluation."""
    node = sender.node

    def fit(request: Message, _context: Context) -> Message:
        sender.recheck(Checkpoint.PROTECT)
        sample = sender.outbox.sampled()
        values = ndarrays_to_parameters([sample.astype(np.float64) / UNITS])
        result = FitRes(Status(Code.OK, ""), values, 1, {})
        return Message(recorddict_compat.fitres_to_recorddict(result, False), reply_to=request)

    context = Context(0, node, {}, RecordDict(), {})
    with ExitStack() as stack:
        stack.enter_context(channel)
        if sender.spare is not None:
            stack.enter_context(sender.spare)
        answer(channel, sender, context, fit, Stage.all(), stop)


def resume(channel: Connection, sender: Sender) -> None:
    """Finish a round in a new process with only what the stopped one stored."""

    def fit(_request: Message, _context: Context) -> Message:
        raise ValueError("a resumed round cannot protect another contribution")

    with channel:
        try:
            context = sender.resend(channel)
        except (ConnectionError, EOFError, Ineligible, RoundExpired):
            return
        if context is not None:
            answer(channel, sender, context, fit, (Stage.UNMASK,), None)


def answer(
    channel: Connection,
    sender: Sender,
    context: Context,
    fit: Callable[[Message, Context], Message],
    stages: Iterable[str],
    stop: str | None,
) -> None:
    for stage in stages:
        try:
            frame = channel.recv_bytes(FRAME_LIMIT)
        except (EOFError, ConnectionError):
            return
        request = serde.message_from_proto(serde.ProtoMessage.FromString(frame))
        check_request(request, sender.node, stage)
        if stage == stop:
            return
        try:
            response = secaggplus_mod(request, context, fit)
            record = response.content.config_records[RECORD_KEY_CONFIGS]
            data = encode_reply(stage, record)
            channel = sender.send(channel, stage, data, context)
        except (ConnectionError, EOFError, Ineligible, RoundExpired):
            return
