# #87 FL outbox 최초 요청 예약
- 담당 dot (Codex), branch dot/outbox-seal-admission-20270102, 기준 f6dc2b5f.
- [x] 최초 요청 유실·빈 요청·예약만 남음·legacy 기존 요청·noise 없는 예약 5 사례, library 재시작 1 사례 재현.
- [x] seal_started를 첫 바이트 공개 전에 기록, 공용 read admission에서 손상 거절. 정상 legacy 요청 최초 접근 시 예약, 종료 경로 함께 정리.
- [x] FL round test/lint, runtime lib/Clippy, 구조/도메인/서식 검사.
- [ ] Claude 교차 검토와 develop 병합 뒤 CI. 실제 학습·서버 전송·실기 검증 별도.
