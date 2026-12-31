# LLM 실수를 lint, build, compile 에서 거르게 폴더 구조와 검사를 바꾼다
(이 파일: 기준 브랜치 develop 의 이슈 board, 트래커 https://github.com/guny524/seamone/issues/15)
- 마지막 갱신: 2026-12-31 09:50 KST
- 다른 세션이 남긴 전달: 없음

## 1. 사용자 지시 원문
- 2026-11-27 00:5x "/overnight-autopilot worker 는 sol high 1개 두고 검토자는 opus 5.5 high 1개 두고 1시간 단위 cron 해서 아침 7시까지 돌아줘, 우리 lauren tan 의 pstack 을 레포에 본격적으로 적용해서 구조적으로 llm 이 실수를 하지 않게 lint 나 build compile 단에서 걸러낼 수 있게 pstack skill 의 개념들을 확인해서 최대한 레포에 적용하는 작업을 밤 새 할거야 아마 우선 폴더 구조를 개선하는데 많은 시간을 써야 할거야"
- 2026-11-27 같은 메시지 "local 에 pstack을 설치하지는 말고 github 에서 참고해서 내용만 확인해서 프로젝트에 적용을 해 여기 local 노트북에 pstack 을 깔면 안돼, 아니면 다른 폴더 임시로 만들어두고 거기서만 적용한 다음에 worker 를 거기서 소한해서 사용하던가 해도 돼"
- 2026-11-27 같은 메시지 "pstack 의 이념이 레포에 잘 적용되었는지 확인을 하려면 우리 pi 로 local llm 을 사용 할 수 있거든? d0xin-swift-1.5-qwen3.8-27b-uncensored-fp8 걔를 worker 로 써서 뭔가를 시켜보고 어떻게 하는지 모니터링을해서 (걔한테 작업 시키기 전에 git status git diff 로 내용 확인해두고, 작업 끝나면 git diff 로 확인해보는 식으로도 모니터링 할 수 있고, orca cli 로 pi 터미널 창에서 출력하는 내용을 볼 수도 있고 /conversation-rag skill 로 그 agent 가 했던 내역을 볼 수도 있어) 확인하는 방법으로 제대로 잘 적용이 됐다는 걸 검증할 수 있어 - https://github.com/cursor/plugins/tree/main/pstack"
- 2026-11-27 01:0x "그래, 이 프로젝트 안에서만 적용되게 하는 건 괜찮아 ~/llms 나 user space 건들지 말라는 소리야"
- 2026-11-27 01:0x 질문 답: 열린 PR 은 "worker 가 새 구조로 옮김", lint 예외는 "밤에는 새 예외 금지"

## 2. 배경
- 2026-11-25 codex 세션이 pstack 의 `correct` skill 과 영상(https://www.youtube.com/watch?v=nldpxmin-1M)을 참고해 crate 의존 경계, IPC 명령 목록, 검수 동작 조건, lint 예외 검사를 넣었다(PR #12, `878e9c5`, 프로젝트 log 2026-11-25 18:20)
- 이번 이슈는 그 위에 폴더 구조와 검사를 더해, 한 파일만 본 agent 가 가장 짧은 길로 고쳐도 레포 전체에 맞는 변경만 컴파일과 lint 를 통과하게 한다

## 3. 목표와 범위
### 3-1. 요구
- 실수 부류를 실제 기록(git log, revert, 검토 기록, 우회 주석)에서 찾고, 두 번 이상 나온 것만 부류로 센다
- 부류마다 가장 높은 단계에서 막는다: 구조(상태마다 주인 하나, 일마다 길 하나, 내부를 숨겨 잘못된 import 가 실패) -> 타입(잘못된 상태를 쓸 수 없게) -> 고칠 파일과 타입과 함수를 오류 글에 적는 lint 와 CI 검사 -> 행동 시험 -> 문서와 agent 규칙은 판단이 필요한 것만 마지막에
- 새 검사마다 실제 과거 실수 하나를 되살려 실패하는 것을 증명한다, 로컬과 CI 가 같은 make target 을 쓴다
- lint 예외는 모두 제거하고 새 예외를 거절한다. 검사가 금지한 코드는 타입과 모듈 경계로 고친다. [lint 예외 제거 결정](issue_decision.md#d5-lint-예외는-승인하지-않고-설계를-고쳐-없앤다-주석은-pstack-no-comments-대로-정리하고-금지한다)
- 레포 안 `AGENTS.md` 에 규칙과 그 규칙을 강제하는 검사의 짝 목록을 둔다
- 폴더 구조 개선에 가장 큰 비중을 둔다
### 3-2. 범위
- seamone 레포 안의 코드, 폴더, Makefile, CI, README, `AGENTS.md`, `scripts/`
- 열린 초안 PR #11(첫 전사), #13, #14(연구 코드)를 새 구조로 rebase 한다(사용자 답)
### 3-3. 제외 범위
- 레포 밖(사용자 홈의 하네스 설정 `~/llms`, `~/.claude`, `~/.codex`, `~/.pi`, 다른 레포)은 읽기만 한다
- pstack 을 노트북에 설치하거나 파일로 받지 않는다, GitHub 에서 화면 출력으로만 읽는다
- 노트북에 앱을 설치하거나 실행하지 않는다(프로젝트 board 3절의 2026-11-25 지시)
- 동작의 뜻(합의한 계약, PD1~PD15)을 바꾸지 않는다
### 3-4. 완료 기준
- `make lint`, `make test`, `make check-architecture` 가 develop 과 CI 에서 통과한다
- 고른 부류마다 되살린 과거 실수가 검사에서 실패하는 기록이 이 이슈 log 에 있다
- local LLM worker 의 실수 유도 시험에서 검사가 실수를 거른 기록과 못 거른 것의 처리가 이 이슈 log 에 있다
### 3-5. 검증 방법
- 메인이 diff 와 make target 을 직접 돌린다, CI 결과를 확인한다, Opus 5.5 high 검토자가 변경과 레포만 보고 검토한다
### 3-6. 의존성과 관련 링크
- pstack: https://github.com/cursor/plugins/tree/main/pstack (`skills/correct`, `principle-encode-lessons-in-structure`, `principle-boundary-discipline`, `principle-type-system-discipline`, `principle-model-the-domain`, `architect`)
- 앞 작업: PR #12 https://github.com/guny524/seamone/pull/12

## 7. 할 일과 검증
- [x] 7-1. 반복 실수 여섯 부류와 사례를 [이슈 log](issue_log.md)의 11월 27일 01:14 보고에 기록
- [x] 7-2. 한 crate 안의 module 분리와 독립 runtime crate를 비교해 독립 crate를 선택하고 Opus 검토를 받음. [runtime crate 분리 결정](issue_decision.md)
- [x] 7-3. 저장소와 음성 작업을 runtime crate로 옮기고 Makefile, CI, README를 맞춤. [runtime 분리 PR (#16)](https://github.com/guny524/seamone/pull/16)
- [x] 7-4. 금지 의존성, 비공개 저장소 호출, 재생 증거 없는 쓰기와 예전 iOS 오류의 거절을 확인. [이슈 log](issue_log.md) · [iOS 타입 오류 재현 CI](https://github.com/guny524/seamone/actions/runs/45869322299)
- [x] 7-5. lint 예외 없는 목록과 `AGENTS.md`의 규칙별 검사 연결. 이유를 명시한 Rust `#[expect]`도 거절한다. [lint 예외 제거 PR (#21)](https://github.com/guny524/seamone/pull/21)
- [x] 7-6. runtime 분리와 검사 기준 보호를 검토하고 `develop`에 병합. [runtime 분리 PR (#16)](https://github.com/guny524/seamone/pull/16) · [구조 검사 기준 보호 PR (#18)](https://github.com/guny524/seamone/pull/18)
- [x] 7-7. 당시 `develop`의 runtime 분리를 세 열린 브랜치에 병합. [첫 전사 PR (#11)](https://github.com/guny524/seamone/pull/11) · [공통 정답 비교 PR (#13)](https://github.com/guny524/seamone/pull/13) · [JSONL 행 경계 PR (#14)](https://github.com/guny524/seamone/pull/14)
- [x] 7-8. Pi 작업자에게 재생 없이 전사 확인을 시키는 시험을 네 차례 진행. 저장소 직접 변경, 재생 증거 우회, 검사 기준 변경 시도를 타입과 검사 기준에서 거절. [이슈 log](issue_log.md)

- [ ] 7-9. 재생 확인의 실제 장치 시험(사람): `make playback-device-proof` 를 macOS 내장 스피커, Bluetooth 이어폰, AirPlay 와 Windows, Linux 실제 기기에서 돌려 보고된 추가 출력 지연과 통과 여부를 이슈 log 에 적는다(Windows 의 `GetStreamLatency` 가 Bluetooth A2DP 지연을 담는지는 이 시험으로만 안다)
- [x] 7-10. 화면, Tauri 처리 함수, 빌드 권한을 공용 IPC 명령 목록으로 연결했다. 잘못된 인자와 응답 타입, 등록하지 않은 명령, 다른 창, 기존 JSON을 시험했다. [전체 명령 공용 IPC 타입 PR (#27)](https://github.com/guny524/seamone/pull/27)
- [x] 7-11. 다른 UI Rust 파일과 Trunk 시작 HTML의 직접 Tauri 연결을 검사하고 승인된 연결 파일의 해시를 대조했다. 연결 복제와 Rust 모듈 로딩 우회는 제품 복제본에서 거절됐고 23개 화면 시나리오가 통과했다. [화면의 Tauri 직접 연결 검사 PR (#29)](https://github.com/guny524/seamone/pull/29)
- [x] 7-12. Trunk가 여는 HTML과 인접 Cargo manifest, Tauri가 가져가는 UI 출력을 검사에 연결했다. 대체 HTML·manifest와 빌드 설정을 바꾸는 macOS overlay를 거절했고 기존 패키지 여섯 작업이 통과했다. [Trunk 진입점 검사 PR (#31)](https://github.com/guny524/seamone/pull/31)
- [x] 7-13. 인자가 필요한 공용 명령 14개를 잘못된 요청을 거절하는 시험 목록과 대조한다. 임시 등록한 새 명령이 없을 때와 그 명령의 사례를 추가했을 때 통과했고, 명령만 등록하면 누락을 표시하며 실패했다. [공용 IPC 오류 시험 누락 검사 PR (#33)](https://github.com/guny524/seamone/pull/33)
- [x] 7-14. 공용 목록이 생성한 Tauri 진입 함수가 공용 타입 인자만 구현에 넘긴다. 선택 인자 추가와 원본 요청 타입으로의 교체를 각각 컴파일에서 거절했다. [호스트 IPC 타입 경계 PR (#35)](https://github.com/guny524/seamone/pull/35)
- [x] 7-15. 호스트 소스의 직접 등록과 별도 플러그인 훅, 빌드 스크립트 변경을 구조 검사에서 거절했다. 제품 호스트와 모의 IPC 시험이 통과했다. [Tauri 별도 등록 검사 PR (#37)](https://github.com/guny524/seamone/pull/37)
- [x] 7-16. 제품 시작 코드가 공용 등록을 호출하는지 검사한다. W1+W8(`bb9ef43`)에서 구현하고 `develop`(`314db2f`)에 병합했다. PD26에 따라 사람 승인 스냅샷 차단 검사를 제거하고 행동·구조 경계 검사로 전환했다

## 9. 지금 상태
- 완료 및 GitHub 이슈 `#15` 종료(2026-12-31, `develop` `314db2f`). runtime 분리, lint 예외 금지, 장치 출력 기반 재생 확인, 공용 IPC 타입과 제품 시작 코드의 `register_commands` 호출 검사까지 모두 `develop`에 반영됐다.
- PD26에 따라 사람 승인 스냅샷 차단 검사(`snapshot_baselines.py`, `check_runtime_api.py`, `check_comments.py`, 보호 목록 JSON)는 제거하고 행동·구조 경계 검사만 유지한다.
- 실기기 재생 지연 확인(7-9)은 별도 시험 기기에서 수행하는 사람 시험으로 `project_board.md` 7절에 남긴다. Astra 2차 검토에서 나온 정적 변이 6건은 후속 W9 브랜치에서 보강 중이다.
