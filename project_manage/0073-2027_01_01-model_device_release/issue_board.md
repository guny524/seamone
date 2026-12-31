# #73 모델 종료 backend 소유 경계
- 담당 dot (Codex), branch dot/model-device-release-20270101.
- [x] CPU 및 CUDA 지정 Whisper/Qwen 종료가 MPS 캐시를 정리하는 사례 재현.
- [x] 공용 release_memory(device)를 실제 device를 전달받는 단일 정리 경계로 변경.
- [x] 모델 없이 정상·오류 경로 및 연구 회귀 시험.
- [ ] Claude 교차 검토, develop merge 뒤 CI 확인. 실제 가속기·모델·CER·기기 검증은 별도.
