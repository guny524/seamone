# #79 측정 시간 기록 공개 경계
- 담당 dot (Codex), branch dot/timing-history-publication-20270101.
- [x] 첫 timing 기록 실패 시 잘린 파일 공개 및 기존 이력 일부 쓰기 실패 시 유실 2종 재현.
- [x] 기존 측정 설정과 같은 원자적 JSON .part 공개 경계 사용; 정상 append 및 실패 후 재시도 확인.
- [x] 관련 연구 회귀.
- [ ] Claude 교차 검토, develop merge 뒤 CI. 실제 모델·기기·CER 측정은 별도.
