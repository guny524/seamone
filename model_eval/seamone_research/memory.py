"""메모리를 재고 모델을 내린 뒤 메모리를 돌려준다(노트북 메모리가 모자라 모델은 하나씩 올린다)."""

import gc
import resource
import sys

import torch

KIB_PER_MIB = 1024
BYTES_PER_MIB = 1024 * KIB_PER_MIB
AUTOMATIC_DEVICE_MAPS = frozenset({"auto", "balanced", "balanced_low_0", "sequential"})


def release_memory(device: str) -> None:
    gc.collect()
    if device in AUTOMATIC_DEVICE_MAPS:
        backends = {"mps", "cuda"}
    else:
        try:
            backends = {torch.device(device).type}
        except RuntimeError:
            return
    if "mps" in backends and torch.backends.mps.is_available():
        torch.mps.empty_cache()
    if "cuda" in backends and torch.cuda.is_initialized() and torch.cuda.is_available():
        torch.cuda.empty_cache()


def peak_process_mib() -> float:
    # Linux 는 KiB, macOS 는 byte 단위로 ru_maxrss 를 반환한다
    if sys.platform == "linux":
        units_per_mib = KIB_PER_MIB
    elif sys.platform == "darwin":
        units_per_mib = BYTES_PER_MIB
    else:
        msg = f"unsupported RSS units on {sys.platform}"
        raise RuntimeError(msg)
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / units_per_mib


def device_allocated_mib(device: str) -> float:
    if device == "mps":
        return torch.mps.driver_allocated_memory() / BYTES_PER_MIB
    return 0.0
