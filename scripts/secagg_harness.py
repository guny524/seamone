"""Starts device and server processes for one round and checks what they send."""

import json
import multiprocessing
import signal
import struct
import subprocess
import tempfile
from collections.abc import Callable, Sequence
from contextlib import ExitStack
from dataclasses import dataclass, field
from functools import cache
from multiprocessing.connection import wait
from pathlib import Path
from time import monotonic, time
from unittest.mock import patch

import numpy as np
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey
from flwr.common import ConfigRecord, Message, MessageType, RecordDict, bytes_to_ndarray
from flwr.common.secure_aggregation.secaggplus_constants import RECORD_KEY_CONFIGS, Key, Stage

from client.secagg_trial import Checkpoint, Outbox, Sender, participate, resume
from scripts.secagg_trial import (
    ADAPTER,
    COEFFICIENTS,
    NODES,
    ROUND,
    SIGNATURE_BYTES,
    STAGE_TIMEOUT,
    UNITS,
    TrialScope,
    decode_reply,
)
from server.secagg_trial import Intake, TrialGrid, serve

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = bytes(range(32))
CHANGED = 2
KEY_BYTES = 32


@cache
def bridge(package: str, example: str) -> Path:
    command = ["cargo", "build", "--locked", "--message-format=json"]
    command += ["-p", package, "--example", example]
    result = subprocess.run(command, cwd=ROOT, check=True, stdout=subprocess.PIPE)
    artifacts = (json.loads(line) for line in result.stdout.splitlines())
    (binary,) = (
        Path(item["executable"])
        for item in artifacts
        if item.get("executable") and item["target"]["name"] == example
    )
    return binary


def admission() -> Path:
    return bridge("seamone-server", "receive_trial")


def device_bridge() -> Path:
    return bridge("seamone-client", "device_trial")


def coordinator_bridge() -> Path:
    return bridge("seamone-server", "release_trial")


def provision(expires=None):
    keys = tuple(Ed25519PrivateKey.generate() for _ in NODES)
    roster = tuple(key.public_key().public_bytes_raw() for key in keys)
    return TrialScope(roster, int(time()) + 600 if expires is None else expires), keys


def directory():
    scratch = ROOT / ".tmp"
    scratch.mkdir(exist_ok=True)
    return tempfile.TemporaryDirectory(dir=scratch, prefix="admission-")


def enroll(
    rounds: Path, invited: Sequence[bytes], joined: Sequence[bytes], expires: int
) -> tuple[bytes, ...]:
    """Fix the group in the server's own process and start its round in `rounds`."""

    def group(keys):
        return struct.pack("<I", len(keys)) + b"".join(keys)

    limits = struct.pack("<IIQ", COEFFICIENTS, len(NODES), expires)
    result = subprocess.run(
        [coordinator_bridge(), rounds, rounds, "enroll"],
        input=struct.pack("<Q", ROUND) + ADAPTER + limits + group(invited) + group(joined),
        capture_output=True,
        check=False,
    )
    if result.returncode:
        raise ValueError(result.stderr.decode())
    return divide(result.stdout)


def divide(joined: bytes) -> tuple[bytes, ...]:
    return tuple(joined[at : at + KEY_BYTES] for at in range(0, len(joined), KEY_BYTES))


@dataclass(frozen=True)
class Group:
    """An enrolled group whose changes passed. Only the test reads their samples."""

    scope: TrialScope
    keys: Sequence[Ed25519PrivateKey]
    samples: np.ndarray
    outboxes: dict[int, Path]
    rounds: Path


@dataclass(frozen=True)
class Opened:
    """What the server learned: the mean from Flower and the seeds that open the sum."""

    mean: np.ndarray
    seeds: tuple[bytes, ...]


@dataclass(frozen=True)
class Scenario:
    """What happens to participant 2. Each refusal names the check that finds it."""

    stop: str | None = None
    lose_ack: bool = False
    restart: bool = False
    denied: Checkpoint | None = None
    superseded: Checkpoint | None = None
    expired: Checkpoint | None = None

    @property
    def refused(self) -> Checkpoint | None:
        return self.denied or self.superseded or self.expired

    @property
    def interrupted(self) -> str | None:
        """The protocol stage at which the server gives up, if it does."""
        if self.refused is None:
            return self.stop
        if self.refused == Checkpoint.RELEASE:
            return Stage.UNMASK
        return Stage.COLLECT_MASKED_VECTORS


@dataclass(frozen=True)
class Seat:
    """What one device process owns. The server process never receives it."""

    scope: TrialScope
    node: int
    key: bytes
    executable: Path
    directory: Path

    def outbox(self) -> Outbox:
        return Outbox(self.executable, self.directory, self.scope, self.node)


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
    """Return evidence of what the library currently allows, or None."""
    try:
        local.send_bytes(point.value)
        if not local.poll(STAGE_TIMEOUT):
            raise TimeoutError("library did not respond")
        answer = local.recv_bytes(34)
    except (EOFError, OSError) as error:
        raise ValueError("library check failed") from error
    decision, evidence = answer[:2], answer[2:]
    if decision not in {point.value + b"Y", point.value + b"N"} or len(evidence) != 32:
        raise ValueError("unexpected library response")
    return evidence if decision == point.value + b"Y" else None


def library_checks(local, expired, scope, stack):
    def eligible(point):
        evidence = device_approval(local, point)
        if point == expired:
            stack.enter_context(patch("scripts.secagg_trial.time", return_value=scope.expires))
        return evidence

    return eligible


def device(seat, channel, sample, scenario, spare, local):
    """Runs without the clear input. The test only looks for it on the pipe."""
    attempts = []
    with local, ExitStack() as stack:
        eligible = library_checks(local, scenario.expired, seat.scope, stack)
        retry = CheckedPipe(spare, sample, attempts, retry=True) if spare is not None else None
        sender = Sender(seat.outbox(), seat.key, retry, eligible)
        participate(CheckedPipe(channel, sample, attempts), sender, scenario.stop)
    if scenario.refused:
        sent = {Checkpoint.RETRY: 1, Checkpoint.RELEASE: 1 + int(spare is not None)}
        if attempts != [Stage.COLLECT_MASKED_VECTORS] * sent.get(scenario.refused, 0):
            raise AssertionError("unexpected writes after revocation or expiry")


def restarted_device(seat, channel, sample, scenario, local):
    """Runs without the clear input. The test only looks for it on the pipe."""
    attempts = []
    with local, ExitStack() as stack:
        eligible = library_checks(local, scenario.expired, seat.scope, stack)
        pipe = CheckedPipe(channel, sample, attempts, retry=True)
        resume(pipe, Sender(seat.outbox(), seat.key, None, eligible))
    complete = [Stage.COLLECT_MASKED_VECTORS, Stage.UNMASK]
    if attempts != ([] if scenario.refused else complete):
        raise AssertionError("unexpected writes after a restart")


def coordinator(channels, output, intake, spares, control):
    grid = TrialGrid(channels, intake, spares)
    if not spares:
        serve(grid, output)
        return
    primary = channels[CHANGED]
    transmit = primary.send_bytes

    def lose_receipt(data):
        if data == b"stored":
            if control is None:
                raise BrokenPipeError
            control.send_bytes(data)
            control.recv_bytes()
        return transmit(data)

    with patch.object(primary, "send_bytes", lose_receipt):
        serve(grid, output)
    if spares:
        raise AssertionError("connection was not replaced")


@dataclass
class Processes:
    """Spawn rather than fork so that the server never inherits the test vectors."""

    context: multiprocessing.context.SpawnContext = field(
        default_factory=lambda: multiprocessing.get_context("spawn")
    )
    running: dict[object, multiprocessing.Process] = field(default_factory=dict)

    def launch(self, name, target, *args):
        process = self.context.Process(target=target, args=args)
        process.start()
        self.running[name] = process

    def kill(self, name):
        """Stop a process without letting it clean up, as an operating system would."""
        process = self.running.pop(name)
        process.kill()
        process.join(30)
        if process.exitcode != -signal.SIGKILL:
            raise AssertionError("the device stopped before it was killed")
        process.close()

    def finish(self):
        for process in self.running.values():
            process.join(30)
            if process.exitcode != 0:
                raise AssertionError("trial process did not exit cleanly")

    def reap(self):
        for process in self.running.values():
            if process.is_alive():
                process.terminate()
            process.join(5)
            process.close()


def stored_slots(intake):
    return {path.name: path.read_bytes() for path in intake.directory.glob("*.slot")}


def check_slots(intake, scenario, before_restart):
    slots = stored_slots(intake)
    changed = f"{ROUND}-{NODES.index(CHANGED)}.slot"
    if scenario.refused:
        stored = scenario.refused in {Checkpoint.RETRY, Checkpoint.RELEASE}
        if (changed in slots) != stored:
            raise AssertionError("unexpected stored submission for revoked participant")
    elif not scenario.stop and set(slots) != {f"{ROUND}-{slot}.slot" for slot in range(len(NODES))}:
        raise AssertionError("wrong number of stored submissions")
    if scenario.restart and before_restart[changed] != slots[changed]:
        raise AssertionError("the restart changed the stored submission")


def collect(result, checks, authorize, scenario, control, restart):
    """Forward device checks to the local fixture only. The server never gets these pipes."""
    deadline = monotonic() + len(Stage.all()) * STAGE_TIMEOUT + 15
    rejected = set()
    payload = None
    while checks or payload is None:
        readers = list(checks)
        if payload is None:
            readers.append(result)
        if control is not None:
            readers.append(control)
        ready = wait(readers, timeout=max(0, deadline - monotonic()))
        if not ready:
            raise TimeoutError("no round result")
        for pipe in ready:
            if pipe is result:
                payload = result.recv_bytes(KEY_BYTES * len(NODES) + COEFFICIENTS * 8)
            elif pipe is control:
                control.recv_bytes(16)
                restart()
                control.send_bytes(b"stopped")
                control = None
            else:
                try:
                    point = Checkpoint(pipe.recv_bytes(1))
                except EOFError:
                    del checks[pipe]
                    continue
                evidence = authorize(checks[pipe], point)
                if evidence is None:
                    rejected.add((checks[pipe], point))
                answer = b"N" + bytes(32) if evidence is None else b"Y" + evidence
                pipe.send_bytes(point.value + answer)
    if rejected != ({(CHANGED, scenario.denied)} if scenario.denied else set()):
        raise AssertionError("revocation was not checked at the requested point")
    return payload


def exchange(group, scenario, authorize):
    scope, samples = group.scope, group.samples
    processes = Processes()
    before_restart = {}
    with ExitStack() as stack:
        intake = Intake(scope, admission(), group.rounds)
        stack.callback(processes.reap)
        pipe = processes.context.Pipe
        result, output = pipe(duplex=False)
        stack.enter_context(result)
        checks = {}
        replacement = control = None
        with ExitStack() as ends:
            ends.enter_context(output)
            channels = {}
            spares = {}
            seats = {}
            server_control = None
            for node, sample in zip(NODES, samples, strict=True):
                key = group.keys[NODES.index(node)].private_bytes_raw()
                seats[node] = Seat(scope, node, key, device_bridge(), group.outboxes[node])
                server_end, device_end = pipe()
                channels[node] = ends.enter_context(server_end)
                library, local = pipe()
                checks[stack.enter_context(library)] = node
                spare = None
                if node == CHANGED and (scenario.lose_ack or scenario.restart):
                    extra, spare = pipe()
                    spares[node] = ends.enter_context(extra)
                    if scenario.restart:
                        replacement, spare = stack.enter_context(spare), None
                        control, server_control = pipe()
                        stack.enter_context(control)
                        ends.enter_context(server_control)
                    else:
                        ends.enter_context(spare)
                processes.launch(
                    node,
                    device,
                    seats[node],
                    ends.enter_context(device_end),
                    sample,
                    scenario if node == CHANGED else Scenario(),
                    spare,
                    ends.enter_context(local),
                )
            processes.launch(
                "server", coordinator, channels, output, intake, spares, server_control
            )

        def restart():
            processes.kill(CHANGED)
            before_restart.update(stored_slots(intake))
            library, local = pipe()
            checks[stack.enter_context(library)] = CHANGED
            with local, replacement:
                sample = samples[NODES.index(CHANGED)]
                arguments = (seats[CHANGED], replacement, sample, scenario, local)
                processes.launch(CHANGED, restarted_device, *arguments)

        payload = collect(result, checks, authorize, scenario, control, restart)
        processes.finish()
        check_slots(intake, scenario, before_restart)
    return payload


def synthetic_approval(_node: int, _point: Checkpoint) -> bytes | None:
    return EVIDENCE


def run_round(
    group: Group,
    scenario: Scenario = Scenario(),
    *,
    authorize: Callable[[int, Checkpoint], bytes | None] = synthetic_approval,
) -> Opened | None:
    """Return what the server opened, or None when it had to give up."""
    payload = exchange(group, scenario, authorize)
    if scenario.interrupted:
        if payload != scenario.interrupted.encode("ascii"):
            raise AssertionError("interrupted cohort produced a result")
        return None
    seeds = divide(payload[: KEY_BYTES * len(NODES)])
    mean = np.frombuffer(payload[KEY_BYTES * len(NODES) :], dtype="<f8")
    expected_sum = np.sum(group.samples, axis=0, dtype=np.int64)
    if mean.shape != expected_sum.shape or not np.allclose(
        mean * (len(NODES) * UNITS), expected_sum, atol=1e-8, rtol=0
    ):
        raise AssertionError("incorrect aggregate")
    return Opened(mean, seeds)


def request(stage, node=1, **fields):
    config = ConfigRecord({Key.STAGE: stage, **fields})
    content = RecordDict({RECORD_KEY_CONFIGS: config})
    return Message(content, dst_node_id=node, message_type=MessageType.TRAIN, group_id=str(ROUND))
