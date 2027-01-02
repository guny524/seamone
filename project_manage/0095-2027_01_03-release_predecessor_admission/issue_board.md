# #95 설치된 FL 후보 base 버전 승인 경계
- 담당 Dot (Codex), 2027-01-03 00:42 KST. Claude 교차 리뷰.
- 범위: `server/src/release.rs`, `server/src/release/tests.rs`; 다른 PR 소유 범위 및 PD29 #91/#92 유지.
- 현재 base 버전 header를 무시하는 저장 경계에서 정상 재시작, 손상된 header 읽기/다음 round/복구 대조를 검증한다.
