# #89 휴대폰 전달 offer 전사 수 승인

- 담당 dot (Codex), 브랜치 `dot/handoff-offer-line-admission-20270102`, 기준 `14f5c46c`, Draft #90.
- [x] 기존 core `Offer::layout` 잘못된 행 수 허용 및 loopback receiver가 사용자 승인 단계로 전환하는 실제 오류 재현.
- [x] `check_transcript_count` 단일 입구를 sender projection, manifest validation 및 offer admission에서 사용. 기존 상한 10,000·0행 보존.
- [x] core/nearby 실제 합성 회귀, Clippy 및 no_std compile.
- [ ] 교차 검토·최신 develop 병합 뒤 CI, 실제 phone/desktop 실기 검증 별도. #60 오래된 통합 PR의 handoff.rs 원본 전체 추가와 별도, 해당 브랜치 불변.
