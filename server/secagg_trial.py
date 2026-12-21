"""Server side of a fixed public round, with one local byte pipe per participant."""

from multiprocessing.connection import Connection, wait
from time import monotonic

import numpy as np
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
    STAGE_TIMEOUT,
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


class TrialGrid:
    def __init__(self, channels: dict[int, Connection]):
        if set(channels) != set(NODES) or len(set(channels.values())) != len(NODES):
            raise ValueError("missing or repeated participant")
        self.channels = channels

    def send_and_receive(self, messages, *, timeout):
        requests = list(messages)
        if sorted(m.metadata.dst_node_id for m in requests) != list(NODES):
            raise ValueError("incomplete cohort")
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
                    responses.append(reply(pending.pop(channel), channel.recv_bytes(FRAME_LIMIT)))
            return responses
        except (ConnectionError, EOFError, TimeoutError) as exc:
            stage = requests[0].content.config_records[RECORD_KEY_CONFIGS][Key.STAGE]
            raise InterruptedRound(stage) from exc


def aggregate(channels: dict[int, Connection]) -> np.ndarray:
    grid = TrialGrid(channels)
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


def serve(channels: dict[int, Connection], output: Connection) -> None:
    with output:
        try:
            result = aggregate(channels)
        except InterruptedRound as exc:
            output.send_bytes(str(exc).encode("ascii"))
        else:
            output.send_bytes(result.astype("<f8").tobytes())
        finally:
            for channel in channels.values():
                channel.close()
