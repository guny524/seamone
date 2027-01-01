"""메모리를 재고 모델을 내린 뒤 메모리를 돌려준다(노트북 메모리가 모자라 모델은 하나씩 올린다)."""

import gc
import resource

import torch

BYTES_PER_MIB = 1024 * 1024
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
    # macOS 의 ru_maxrss 는 byte 단위다
    return resource.getrusage(resource.RUSAGE_SELF).ru_maxrss / BYTES_PER_MIB


def device_allocated_mib(device: str) -> float:
    if device == "mps":
        return torch.mps.driver_allocated_memory() / BYTES_PER_MIB
    return 0.0
