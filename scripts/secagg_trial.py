"""Pinned, single-round Flower protocol for the public CPU trial only."""

import hashlib
import struct
from dataclasses import dataclass
from time import time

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
STAGE_TIMEOUT = 60.0
SIGNATURE_BYTES = 64
BASE = bytes.fromhex("1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b")
LAYOUT = hashlib.sha256(b"seamone/whisper-small/output-paired-v1/r4/f32le/").digest()
VERSION = 0
ADAPTER = struct.pack("<32s32sQ", BASE, LAYOUT, VERSION)
MODEL = struct.pack("<Q", ROUND) + ADAPTER + struct.pack("<II", COEFFICIENTS, len(NODES))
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


class RoundExpired(ValueError):
    """The local deadline has passed."""


@dataclass(frozen=True)
class TrialScope:
    """The fixture driver assigns a fresh public roster and deadline before launch."""

    keys: tuple[bytes, ...]
    expires: int

    def __post_init__(self):
        if len(self.keys) != len(NODES) or len(set(self.keys)) != len(NODES):
            raise ValueError("expected one distinct public key per participant")
        if any(len(key) != 32 for key in self.keys):
            raise ValueError("wrong public key size")

    @staticmethod
    def now() -> int:
        return int(time())

    @property
    def offer(self) -> bytes:
        return MODEL + struct.pack("<Q", self.expires)

    @property
    def session(self) -> bytes:
        return hashlib.sha256(b"".join(self.keys)).digest()

    def place(self, node: int) -> bytes:
        """The offer, roster and slot that both sides sign for this participant."""
        return self.offer + self.session + struct.pack("<I", NODES.index(node))

    def check_deadline(self) -> None:
        if self.now() >= self.expires:
            raise RoundExpired("expired round")

    def signed_content(self, node: int, stage: str, data: bytes) -> bytes:
        return b"seamone/trial/1/" + self.place(node) + stage.encode("ascii") + b"\0" + data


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
