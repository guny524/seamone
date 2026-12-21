"""Pinned, single-round Flower protocol for the public CPU trial only."""

from flwr.common import ConfigRecord, serde
from flwr.common.secure_aggregation.secaggplus_constants import Key, Stage

NODES = (1, 2, 3)
ROUND = 7
COEFFICIENTS = 207_460
UNITS = 1 << 20
BOUND = UNITS // 16 + 32
CLIP = 0.125
LEVELS = UNITS // 4
MODULUS = 1 << 32
FRAME_LIMIT = 4 << 20
STAGE_TIMEOUT = 15.0
SETUP = {
    Key.SAMPLE_NUMBER: len(NODES),
    Key.SHARE_NUMBER: len(NODES),
    Key.THRESHOLD: len(NODES),
    Key.CLIPPING_RANGE: CLIP,
    Key.TARGET_RANGE: LEVELS,
    Key.MOD_RANGE: MODULUS,
    Key.MAX_WEIGHT: 1.0,
}
RESPONSE_FIELDS = {
    Stage.SETUP: {Key.PUBLIC_KEY_1, Key.PUBLIC_KEY_2},
    Stage.SHARE_KEYS: {Key.DESTINATION_LIST, Key.CIPHERTEXT_LIST},
    Stage.COLLECT_MASKED_VECTORS: {Key.MASKED_PARAMETERS},
    Stage.UNMASK: {Key.NODE_ID_LIST, Key.SHARE_LIST},
}


def encode_reply(stage: str, record: ConfigRecord) -> bytes:
    """Only the protocol config goes over the pipe, never a FitRes or Context."""
    if set(record) != RESPONSE_FIELDS[stage]:
        raise ValueError("unexpected reply fields")
    return serde.config_record_to_proto(record).SerializeToString()


def decode_reply(stage: str, data: bytes) -> ConfigRecord:
    record = serde.config_record_from_proto(serde.ProtoConfigRecord.FromString(data))
    if set(record) != RESPONSE_FIELDS[stage]:
        raise ValueError("wrong protocol stage")
    return record
