## 2027-01-01 08:41 KST dot (Codex)
- 기준 develop e6b305d0b8037fe3bf7f1edbac4381d993c926cb. 이슈 #73.
- 기존 release_memory()는 MPS 가용 여부만 검사한다. 가중치를 불러오지 않는 Whisper/Qwen 생성·종료 시험에서 CPU 및 CUDA 지정도 MPS 정리 호출로 이어져 최종 비교에서 10 실패, 정상 6 통과 (새 인자 직접 검사 1 제외).
- 단일 경계 release_memory(device)에서 torch.device 유형으로 분기한다. CPU는 gc만 수행하고 MPS/CUDA는 해당 backend 가용 여부를 확인한다. Qwen의 자동 배치 전략 4종은 실제 배치를 지정하지 않으므로 가용·초기화된 두 backend를 정리 후보로 둔다. CUDA allocator 초기화 전에는 empty_cache를 호출하지 않는다. 파싱할 수 없는 device는 cleanup이 기존 모델 오류를 가리지 않도록 가속기를 만지지 않는다. CUDA API가 모든 미사용 allocator 캐시를 정리할 수 있으므로 특정 GPU 또는 전체 메모리 회수를 보장하지 않는다.
- 실제 five call sites (Whisper/Qwen, LoRA, FL train/sim)와 기존 mock을 갱신. model_eval/tests/test_memory_release.py 17/17, make -C model_eval test 945/945 (기존 928 + 신규 17); Ruff check/format 및 삭제 정책 19/19 통과. UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1, 로컬 네트워크 namespace는 사용하지 않았다. make check-architecture 157 + 삭제 정책 19 통과(첫 시도 cargo PATH 누락, toolchain 적용 후 성공); make check-domain wasm32v1-none 성공(초기 오프라인 Tauri index 누락, 잠금 파일 그대로 registry 조회 후 통과).
- 장치 mock과 기존 synthetic tiny model 시험이며 실제 가속기/모델 무게/학습 개선/CER/앱/설치 파일/실기기 검증 없음. 메모리 사용량 측정 로직과 제품 정책은 변경하지 않았다.
