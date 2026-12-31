# 레포 전용 pstack 검사로 앱과 연합학습 폴더의 import 방향을 강제한다
- 이슈: [레포 전용 pstack 검사로 앱과 연합학습 폴더의 import 방향을 강제한다 (#41)](https://github.com/guny524/seamone/issues/41), 유형: impl
- 운영 상태: 프로젝트 board 4절(이슈)

## 1. 사용자 지시 원문
2026-12-02

> 이 이슈도 만들어 laren tan 의 pstack 을 user space 범위가 아니라 이 프로젝트 repo 범위에 AGENTS.md CLAUDE.md 에 적용하는 이슈 만들어서 따로 branch 파서 작업하고, 위 폴더 구조 강제로 적용되게 하고 서로 import 하면 안되는 것 끼리는 import 못하게 강제 lint 나 그런거 걸어

## 2. 배경
[기존 pstack 구조 검사](https://github.com/guny524/seamone/issues/15)는 Tauri·Rust 내부 경계를 다룬다. 이번 작업은 [데스크톱·휴대폰 앱과 연합학습 폴더 분리](https://github.com/guny524/seamone/issues/39)의 최상위 네 구성요소 경계를 추가한다. [Lauren Tan의 pstack correct](https://github.com/cursor/plugins/tree/main/pstack/skills/correct)의 방법을 참고한다.

## 3. 목표와 범위
- 목표: 이 레포의 규칙 두 진입점을 맞추고, 금지된 Cargo 의존과 역할 폴더 위반을 검사에서 거절한다.
- 유지할 것: 예외 없이 기준 브랜치와 대조하는 기존 구조 검사
- 완료 기준과 검증은 7절(할 일과 검증)의 각 항목을 따른다
- 의존성: [연합학습과 앱 폴더 분리 (#39)](https://github.com/guny524/seamone/issues/39)의 실제 이동을 검증한다. [기존 구조 검사 (#15)](https://github.com/guny524/seamone/issues/15)와 같은 Makefile 진입점을 쓴다.

## 4. 조사
TODO

## 5. 판정
TODO

## 6. 사용자 승인
- 사용자 지시는 1절(사용자 지시 원문)에 보관한다

## 7. 할 일과 검증
- [x] 이 작업은 별도 브랜치에서 진행한다. 레포의 `AGENTS.md`와 `CLAUDE.md`가 같은 레포 전용 규칙과 집행 명령을 가리키게 한다 (`GEMINI.md` 포함)
- [x] 허용 Cargo 의존 방향과 패키지 위치를 한 곳에서 검사하고, `make check-architecture`와 CI에 연결한다. 두 앱의 직접 상호 의존, client·server 구현의 직접 의존, 새 위치에서의 금지 경로와 의존 별칭·조건부 의존 우회를 검사한다
- [x] 규칙을 위반한 구성은 파일·경계·수정 방향을 알려 주며 실패하고 정상 앱 → client 구성은 통과한다. 어느 Rust workspace 패키지가 어느 구성요소인지 경로로 판정하고, 새 workspace 멤버가 검사에서 빠지지 않게 한다
- [x] 기존 제품 JSON, 보관함 및 검수 정책, 린트 예외 없는 기존 검사, 보호된 CI 검사 흐름을 유지한다 (PD26에 따라 스냅샷 차단만 제거)
- [x] 사용자 홈, `~/llms`, 전역 하네스 설정과 다른 레포는 변경하지 않는다

## 8. 수정 요약
- `scripts/check_crate_boundaries.py`와 `scripts/test_crate_boundaries.py`에 `desktop/`, `phone/`, `client/`, `server/`, `crates/seamone-fl-contract/` 의존 방향과 별칭·플랫폼 조건 검사를 통합했다.
- `CLAUDE.md`와 `GEMINI.md`에 `@AGENTS.md`를 두어 모든 하네스가 같은 레포 진입 문서를 읽게 맞췄다.

## 9. 지금 상태
- 완료 및 GitHub 이슈 `#41` 종료(2026-12-31, `develop` `314db2f`). 통합 `develop`에서 `make check-architecture LINT_BASE_REF=origin/develop`(167개 Python 시험) 통과를 확인했다.

## 10. Closing
TODO
