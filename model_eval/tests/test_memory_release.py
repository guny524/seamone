import sys
from types import SimpleNamespace
from unittest.mock import Mock

import pytest
import torch

from seamone_research import memory, transcribe


@pytest.fixture
def caches(monkeypatch):
    mps = Mock()
    cuda = Mock()
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: True)
    monkeypatch.setattr(torch.cuda, "is_available", lambda: True)
    monkeypatch.setattr(torch.cuda, "is_initialized", lambda: True)
    monkeypatch.setattr(torch.mps, "empty_cache", mps)
    monkeypatch.setattr(torch.cuda, "empty_cache", cuda)
    return {"mps": mps, "cuda": cuda}


def build_without_weights(monkeypatch, family, device):
    model = Mock()
    model.to.return_value = model
    model.eval.return_value = model
    if family == "whisper":
        monkeypatch.setattr(transcribe.WhisperProcessor, "from_pretrained", Mock())
        monkeypatch.setattr(
            transcribe.WhisperForConditionalGeneration, "from_pretrained", lambda *a, **k: model
        )
        return transcribe.WhisperTranscriber("fixture", device, torch.float32)
    fake_qwen = SimpleNamespace(
        Qwen3ASRModel=SimpleNamespace(from_pretrained=lambda *a, **k: model)
    )
    monkeypatch.setitem(sys.modules, "qwen_asr", fake_qwen)
    return transcribe.QwenAsrTranscriber("fixture", device, torch.float32, 1)


@pytest.mark.parametrize("family", ["whisper", "qwen"])
@pytest.mark.parametrize(
    ("device", "expected"),
    [("cpu", None), ("mps", "mps"), ("mps:0", "mps"), ("cuda:2", "cuda")],
)
def test_close_uses_the_model_backend(monkeypatch, caches, family, device, expected):
    model = build_without_weights(monkeypatch, family, device)
    model.close()
    assert not hasattr(model, "_model")
    for backend, cache in caches.items():
        assert cache.call_count == int(backend == expected)


@pytest.mark.parametrize("device", ["mps", "cuda:2"])
def test_close_does_not_touch_unavailable_backend(monkeypatch, caches, device):
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: False)
    monkeypatch.setattr(torch.cuda, "is_available", lambda: False)
    model = build_without_weights(monkeypatch, "whisper", device)
    model.close()
    for cache in caches.values():
        cache.assert_not_called()


def test_cuda_cleanup_does_not_initialize_the_allocator(monkeypatch, caches):
    monkeypatch.setattr(torch.cuda, "is_initialized", lambda: False)
    model = build_without_weights(monkeypatch, "whisper", "cuda:2")
    model.close()
    for cache in caches.values():
        cache.assert_not_called()


def test_invalid_device_cleanup_does_not_mask_model_error(caches):
    memory.release_memory("invalid-device")
    for cache in caches.values():
        cache.assert_not_called()


def test_cuda_close_when_mps_is_not_available(monkeypatch, caches):
    monkeypatch.setattr(torch.backends.mps, "is_available", lambda: False)
    model = build_without_weights(monkeypatch, "whisper", "cuda:2")
    model.close()
    caches["mps"].assert_not_called()
    caches["cuda"].assert_called_once_with()


@pytest.mark.parametrize("strategy", ["auto", "balanced", "balanced_low_0", "sequential"])
def test_automatic_qwen_placement_cleans_available_initialized_backends(
    monkeypatch, caches, strategy
):
    model = build_without_weights(monkeypatch, "qwen", strategy)
    model.close()
    for cache in caches.values():
        cache.assert_called_once_with()
