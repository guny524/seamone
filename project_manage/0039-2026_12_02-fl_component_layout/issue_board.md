# 데스크톱·휴대폰 앱과 연합학습 client·server의 폴더와 진입점을 나눈다
- 이슈: [데스크톱·휴대폰 앱과 연합학습 client·server의 폴더와 진입점을 나눈다 (#39)](https://github.com/guny524/seamone/issues/39), 유형: impl
- 운영 상태: 프로젝트 board 4절(이슈)

## 1. 사용자 지시 원문
2026-12-02

> 이거 이슈 만들어 폴더 구조 개편 이슈
>   - desktop: app 역할이고 fl client 폴더의 코드를 import 를 하던 활용을 하던 해서 desktop app 만드는 부분
>   - phone: 핸드폰 app
>   - server: fl server 역할
>   - client: fl client 역할, 다른 desktop/phone 에서 import 하거나 해서 사용

## 2. 배경
현재 `app/`의 Tauri 호스트와 Leptos 화면을 데스크톱과 모바일이 함께 쓰고, 기기 내 학습 대기열은 Rust runtime에 있다. `research/`에는 연합학습 모의실험이 있으며 실제 서비스에 쓰는 연합학습 client와 server는 구현 전이다.

## 3. 목표와 범위
- 목표: 네 역할의 소스·빌드 진입점을 분리하고 기기 내 앱 공용 코드는 재사용한다.
- 유지할 것: 이전 Rust 구조 검사와 기존 제품 계약
- 완료 기준과 검증은 7절(할 일과 검증)의 각 항목을 따른다
- 의존성: [레포 전용 pstack 검사 (#41)](https://github.com/guny524/seamone/issues/41)는 이 구성의 경계를 강제한다.

## 4. 조사
TODO

## 5. 판정
TODO

## 6. 사용자 승인
- 사용자 지시는 1절(사용자 지시 원문)에 보관한다

## 7. 할 일과 검증
- [ ] 루트의 `desktop/`과 `phone/`에 각각 데스크톱과 모바일 앱의 빌드 진입점과 플랫폼 전용 코드를 둔다. 두 앱이 공유하는 화면·runtime·타입은 기존 공용 모듈을 재사용한다
- [ ] `client/`에 두 앱이 사용할 기기 측 연합학습 라이브러리의 경계를 둔다. `server/`에 업데이트를 받는 서버의 진입점과 경계를 둔다. 제품 학습과 서버 배포는 후속 작업으로 둔다
- [ ] 의존 방향은 desktop → client, phone → client이고 공용 계약은 양측에서 가져올 수 있다. 앱 간 직접 참조, 앱·client와 server 구현 간 직접 참조는 금지한다. 사람의 음성과 전사 전달 기능은 앱 간 전송 전용 계약을 사용한다
- [ ] 기존 파일은 필요한 경우 `git mv`로 옮기고 Cargo, Makefile, GitHub Actions, README를 맞춘다. 기존 제품 JSON, 검수·학습 적격성 정책, 보관함 데이터의 호환성을 확인한다
- [ ] 기존 테스트와 대상별 빌드로 이동 전후 기능을 대조한다. 금지 의존 방향의 기계적 검사는 별도 pstack 이슈에서 적용한다

## 8. 수정 요약
TODO

## 9. 지금 상태
프로젝트 board 4절(이슈)에서 현재 상태와 다음 행동을 본다.

## 10. Closing
TODO
