"""Device side of the public three-participant SecAgg+ trial."""

from multiprocessing.connection import Connection

import numpy as np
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
    UNITS,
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


def participate(channel: Connection, node: int, sample: np.ndarray, stop: str | None) -> None:
    """The fixture driver supplies only this participant's local signed integers."""
    if (
        node not in NODES
        or sample.dtype != np.dtype("<i4")
        or sample.shape != (COEFFICIENTS,)
        or sample.min() < -BOUND
        or sample.max() > BOUND
    ):
        raise ValueError("invalid local input")

    def fit(request: Message, _context: Context) -> Message:
        values = ndarrays_to_parameters([sample.astype(np.float64) / UNITS])
        result = FitRes(Status(Code.OK, ""), values, 1, {})
        return Message(recorddict_compat.fitres_to_recorddict(result, False), reply_to=request)

    context = Context(0, node, {}, RecordDict(), {})
    with channel:
        for stage in Stage.all():
            try:
                frame = channel.recv_bytes(FRAME_LIMIT)
            except (EOFError, ConnectionError):
                return
            request = serde.message_from_proto(serde.ProtoMessage.FromString(frame))
            check_request(request, node, stage)
            if stage == stop:
                return
            response = secaggplus_mod(request, context, fit)
            record = response.content.config_records[RECORD_KEY_CONFIGS]
            data = encode_reply(stage, record)
            try:
                channel.send_bytes(data)
            except ConnectionError:
                return
