# #93 FL 평가 표본 버전 승인 경계
- 담당 dot (Codex), 2027-01-02 20:48 KST, branch dot/fl-evaluation-set-admission-20270102, [Draft PR #94](https://github.com/guny524/seamone/pull/94).
- 범위: crates/seamone-fl-contract/src/evaluation.rs 및 evaluation/tests.rs, client/src/evaluation/tests.rs, server/src/release/tests.rs. #91/#92 설계 및 #72/과거 PR 별도.
- 공용 판정이 평가 시작 시 보고된 set ID를 각 측정 뒤 대조한다. 바뀌면 Unmeasured, 기기·서버 기존 거절 경로, base 변경 시 candidate 측정 생략. 안정된 ID 재평가 및 설치 규칙 유지.
- 기존 네 승인 실패 재현, 안정된 정상 대조. 110 FL tests/doctests, 234 runtime/1 ignored, FL lint/architecture/no_std/format 통과. 실제 모델/데이터/기기/설치 파일 미검증.
- Claude 교차 리뷰 대기. 자체 merge/Ready/원격 CI 없음.
