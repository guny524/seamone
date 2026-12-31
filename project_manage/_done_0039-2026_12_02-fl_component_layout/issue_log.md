# 데스크톱·휴대폰 앱과 연합학습 client·server의 폴더와 진입점을 나눈다 작업 기록

## 2026-12-02 이슈 생성
- GitHub 이슈 본문을 다시 조회해 게시 문안과 일치함을 확인했다
- 폴더와 빌드 진입점 이동은 구현 전

## 2026-12-02 패키징 진입점 분리
- 데스크톱 `build`·`dev`를 `desktop/Makefile`에, Android와 iOS 패키징을 `phone/Makefile`에 두고 GitHub Actions를 연결했다. 공용 Tauri 호스트와 Leptos 화면은 재사용한다
- `make check-architecture` 166개가 통과했다. 데스크톱 Whisper·번들 옵션과 모바일 대상·서명 옵션을 `make -n`으로 확인했다. 플랫폼 설치본 CI는 남았다
- `ef9efd7`을 [패키징 진입점 분리 (초안 PR #46)](https://github.com/guny524/seamone/pull/46)에 올렸다. 연합학습 client·server 제품 경계는 이어서 작업한다
- `ccfe605`에서 독립 Make 시험의 사본에도 앱별 Makefile을 포함하고, 별도 pstack 브랜치와 보호 검사 변경을 합칠 때 생기는 충돌을 없앴다. `make test-architecture`와 `make check-architecture`를 다시 통과했고 `git merge-tree`로 두 브랜치의 충돌이 없음을 확인했다. [플랫폼별 설치 파일 CI](https://github.com/guny524/seamone/actions/runs/46849166027)를 시작했다

## 2026-12-02 18:37 점검과 연합학습 라운드 경계
- 패키징 판본 `ccfe605`의 Android, iOS, Linux, Windows, macOS 두 대상의 [설치 파일 CI](https://github.com/guny524/seamone/actions/runs/46849166027) 작업 6개가 성공했다
- `213fe1a`에 `client/`, `server/`, 음성·전사 타입 없는 `seamone-fl-contract`를 추가했다. 장치와 서버에서 다른 기본 모델·LoRA 텐서 구조·지난 라운드를 구분한다. 앱 학습 대기열과 기존 공개 API는 유지했다
- `make lint-fl-round`, `make test-fl-round` 3개, `make check-architecture` 168개가 통과했다. 서버의 별칭을 통한 앱 도메인 의존과 잘못된 폴더 위치를 거절했다. [앱 패키징과 연합학습 라운드 경계 (초안 PR #46)](https://github.com/guny524/seamone/pull/46)
