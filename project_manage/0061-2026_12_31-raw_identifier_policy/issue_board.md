# #61 Rust 원시 식별자 구조 검사 일치
- 상태: 구현 완료, 교차 검토 대기
- 담당 dot (Codex), 브랜치 `dot/raw-identifier-policy-20261231`, 기준 `314db2f`
- W1/W8의 남은 구조 검사 강화 항목 중 raw identifier 표기. 공유 함수 범위 parser에서 기존 lexer의 canonical spelling 사용, 실제 구문 키워드와 구별. 재생·DB 권한, workflow 및 PD26/PD27 정책 불변.
- 합성 회귀 5건(Atomic 3, 할당 1, fake 모듈 1)과 SQL 함수 진단 확인. 정상 callback·read·raw 문자열·test-only gate 유지. `make check-architecture check-domain` 170 Python 시험과 no_std 컴파일 완료. 상대 검토 후 통합.
- 16시 회차: 최신 develop bf80a126 통합(W9의 canonical lexer 및 atomic 변이 시험과 중복 제거). raw keyword 이름의 가짜 부모 scope 두 건 재현·차단; 176 Python 시험 및 domain 완료. Draft 교차 리뷰 대기.
