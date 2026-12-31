# 레포 전용 pstack 검사로 앱과 연합학습 폴더의 import 방향을 강제한다 작업 기록

## 2026-12-02 이슈 생성
- GitHub 이슈 본문을 다시 조회해 게시 문안과 일치함을 확인했다
- 별도 브랜치에서 기존 Cargo 구조 검사 확장을 시작함

## 2026-12-02 첫 구조 검사 검증
- `CLAUDE.md`가 레포의 `AGENTS.md`를 읽게 하고 기존 `make check-imports`에 Cargo 역할별 폴더와 의존 방향 검사를 연결했다
- `make check-architecture` 171개가 통과했다. 실제 임시 Cargo workspace에서 앱 → client 의존은 통과했고, Android 조건부 별칭으로 추가한 휴대폰 앱 → 데스크톱 의존은 파일과 경계를 표시하며 실패했다
- 커밋 `d216e30`을 [레포 전용 Cargo 구조 검사 (초안 PR #43)](https://github.com/guny524/seamone/pull/43)에 올렸다. GitHub의 보호 검사 변경 검토가 요청됐으며, 네 제품 진입점을 옮기는 작업은 폴더 분리 이슈에 남았다
- `CLAUDE.md` 단독 변경이 기존 보호 검사에서는 통과했다. `84bfd54`에서 `CLAUDE.md`도 사람 검토 대상으로 추가했다. 같은 변경을 거절하는 회귀 사례를 포함해 `make test-architecture` 153개가 통과했다

## 2026-12-02 18:37 점검과 연합학습 폴더 검사 통합
- 앱·연합학습 폴더 브랜치와 합치면서 의존 검사 충돌을 해결했다. 두 앱에서 같은 client를 쓰는 정상 경로를 보존하고 라운드 client와 server는 음성·전사 없는 공용 계약에만 의존하게 했다
- `make lint-fl-round`, `make test-fl-round` 3개, `make check-architecture` 176개가 통과했다. 로컬 통합 커밋은 `53eb697`이다. 목요일 예약 검토에 `git show --remerge-diff` 결과를 포함한다
