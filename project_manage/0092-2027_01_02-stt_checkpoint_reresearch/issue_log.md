# 이슈 로그 (#92 최신 오픈소스 STT/ASR 시작 체크포인트 재리서치)

## 2027-01-02 20:35 리서치 이슈 신설 및 초기 후보·평가 기준 고정
- 사용자 지시(기존 Qwen3-ASR/Whisper 외 최신 오픈소스 STT/ASR 모델 재리서치 후 시작 체크포인트 재결정, 추후 사용자 후보 추가 예정)에 따라 GitHub 이슈 `#92`와 이 폴더를 만들었다.
- Codex Astra 6.3 Extra High 자문을 거쳐 우선 비교 후보 5종(Telegram TinyASR, Cohere Transcribe 2 Nano/2B, NVIDIA Nemotron 3.5 ASR Streaming 0.6B, Microsoft VibeVoice-ASR-Streaming 1.5B, KoASR 0.6B)과 4대 평가 축, `model_eval` 코드의 선행 수정 지점(`transcribe.py`, `lora_probe.py`, `fl_train.py`)을 기록했다.
