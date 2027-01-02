"""후보 모델의 받아쓰기: 음성 목록을 받아 글 목록을 내는 같은 interface(Transcriber) 뒤에 둔다.

- Whisper 계열은 transformers, Qwen3-ASR 은 공식 패키지(qwen-asr)의 transformers backend 를 쓴다
- 언어는 세트의 언어로 지정하고, 풀어 쓰기는 greedy(빔 1, 표집 없음)다
"""

from collections.abc import Sequence
from typing import Protocol

import numpy as np
import torch
from transformers import WhisperForConditionalGeneration, WhisperProcessor

from seamone_research.data import SAMPLE_RATE
from seamone_research.memory import release_memory
from seamone_research.models import ModelSpec, resolve_model_path

# Whisper 의 디코더 길이 한도는 448 이다
WHISPER_DECODER_LIMIT = 448
WHISPER_START_TOKENS = 4
WHISPER_TOKEN_MARGIN = 4
WHISPER_MAX_NEW_TOKENS = WHISPER_DECODER_LIMIT - WHISPER_START_TOKENS - WHISPER_TOKEN_MARGIN
QWEN_MAX_NEW_TOKENS = 512
QWEN_LANGUAGE_NAMES = {"ko": "Korean", "en": "English"}


class Transcriber(Protocol):
    def transcribe(self, audio: Sequence[np.ndarray], language: str) -> list[str]: ...

    def close(self) -> None: ...


def validated_batch_texts(texts: object, expected_count: int) -> list[str]:
    """Admit the complete model response before any caller persists a batch."""
    if not isinstance(texts, list):
        message = "transcriber response must be a list of strings"
        raise ValueError(message)
    if len(texts) != expected_count:
        message = f"transcriber returned {len(texts)} texts for {expected_count} utterances"
        raise ValueError(message)
    for index, text in enumerate(texts):
        if not isinstance(text, str):
            message = f"transcriber response at batch index {index} must be a string"
            raise ValueError(message)
    return texts


class WhisperTranscriber:
    def __init__(self, model_path: str, device: str, dtype: torch.dtype) -> None:
        self._device = device
        self._dtype = dtype
        self._processor = WhisperProcessor.from_pretrained(model_path)
        model = WhisperForConditionalGeneration.from_pretrained(model_path, dtype=dtype)
        self._model = model.to(device).eval()

    @torch.inference_mode()
    def transcribe(self, audio: Sequence[np.ndarray], language: str) -> list[str]:
        features = self._processor.feature_extractor(
            list(audio), sampling_rate=SAMPLE_RATE, return_tensors="pt"
        )
        generated = self._model.generate(
            features.input_features.to(self._device, self._dtype),
            language=language,
            task="transcribe",
            num_beams=1,
            do_sample=False,
            max_new_tokens=WHISPER_MAX_NEW_TOKENS,
            return_timestamps=False,
        )
        decoded = self._processor.batch_decode(generated, skip_special_tokens=True)
        return [text.strip() for text in decoded]

    def close(self) -> None:
        del self._model
        release_memory(self._device)


class QwenAsrTranscriber:
    def __init__(self, model_path: str, device: str, dtype: torch.dtype, batch_size: int) -> None:
        from qwen_asr import Qwen3ASRModel

        self._device = device
        self._model = Qwen3ASRModel.from_pretrained(
            model_path,
            dtype=dtype,
            device_map=device,
            max_inference_batch_size=batch_size,
            max_new_tokens=QWEN_MAX_NEW_TOKENS,
        )

    @torch.inference_mode()
    def transcribe(self, audio: Sequence[np.ndarray], language: str) -> list[str]:
        results = self._model.transcribe(
            audio=[(wave, SAMPLE_RATE) for wave in audio],
            language=[QWEN_LANGUAGE_NAMES[language]] * len(audio),
        )
        return [result.text.strip() for result in results]

    def close(self) -> None:
        del self._model
        release_memory(self._device)


def build_transcriber(spec: ModelSpec, device: str, dtype: str) -> Transcriber:
    torch_dtype = getattr(torch, dtype)
    model_path = resolve_model_path(spec)
    if spec.family == "whisper":
        return WhisperTranscriber(model_path, device, torch_dtype)
    return QwenAsrTranscriber(model_path, device, torch_dtype, spec.batch_size)
