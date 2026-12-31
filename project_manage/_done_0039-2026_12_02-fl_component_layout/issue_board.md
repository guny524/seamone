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
현재 `app/`의 Tauri 호스트와 Leptos 화면을 데스크톱과 모바일이 함께 쓰고, 기기 내 학습 대기열은 Rust runtime에 있다. `model_eval/`에는 전사 모델 평가와 LoRA 검증 코드가 있다. 연합학습 모의실험은 [라벨 없는 연합학습 모의실험 이슈](../0004-2026_11_19-unlabeled_fl_sim/issue_board.md)에서 관리한다. 실제 서비스에 쓰는 연합학습 client와 server는 구현 전이다.

## 3. 목표와 범위
- 목표: 네 역할의 소스·빌드 진입점을 분리하고 기기 내 앱 공용 코드는 재사용한다.
- 유지할 것: 이전 Rust 구조 검사와 기존 제품 계약
- 완료 기준과 검증은 7절(할 일과 검증)의 각 항목을 따른다
- 의존성: [레포 전용 pstack 검사 (#41)](https://github.com/guny524/seamone/issues/41)는 이 구성의 경계를 강제한다.

## 4. 조사
- Tauri 패키지와 Leptos 화면은 `app/`을 공유한다. 데스크톱은 루트 Makefile을, 모바일은 GitHub Actions에서 직접 Tauri를 호출하던 경로를 쓴다
- 런타임의 학습 대기열과 `LocalTrainer`는 보관함의 `EligibleExample`을 쓰며 외부 업데이트 서버에 연결하지 않는다
- `LocalTrainer` 선언과 공개 경로는 런타임 공개 API 목록의 검사를 받는다. `client/`로 옮길 때 기존 호출 호환성과 확인된 예시만 받는 성질을 보존하고, 공개 목록의 차이는 보호 검토에서 확인한다

## 5. 판정
- 패키징 진입점은 각 플랫폼 폴더에 두고, Tauri 호스트·화면과 파일 형식은 공유한다. 공용 호스트를 복제하면 앱 권한과 저장 계약의 변경을 두 번 반영해야 한다
- 연합학습 라운드 식별에는 기본 모델과 LoRA 텐서 구조의 해시, 라운드 번호를 함께 쓴다. 서버의 라운드 패키지는 음성·전사 타입을 포함하지 않는 공용 계약만 가져온다

## 6. 사용자 승인
- 사용자 지시는 1절(사용자 지시 원문)에 보관한다

## 7. 할 일과 검증
- [x] 루트의 `desktop/`과 `phone/`에 각각 데스크톱과 모바일 앱의 빌드 진입점과 플랫폼 전용 코드를 둔다. 두 앱이 공유하는 화면·runtime·타입은 기존 공용 모듈을 재사용한다
- [x] `client/`에 두 앱이 사용할 기기 측 연합학습 라이브러리의 경계를 둔다. `server/`에 업데이트를 받는 서버의 진입점과 경계를 둔다. 제품 학습과 서버 배포는 후속 작업으로 둔다
- [x] 의존 방향은 desktop → client, phone → client이고 공용 계약은 양측에서 가져올 수 있다. 앱 간 직접 참조, 앱·client와 server 구현 간 직접 참조는 금지한다. 사람의 음성과 전사 전달 기능은 앱 간 전송 전용 계약을 사용한다
- [x] 기존 파일은 필요한 경우 `git mv`로 옮기고 Cargo, Makefile, GitHub Actions, README를 맞춘다. 기존 제품 JSON, 검수·학습 적격성 정책, 보관함 데이터의 호환성을 확인한다
- [x] 기존 테스트와 대상별 빌드로 이동 전후 기능을 대조한다. 금지 의존 방향의 기계적 검사는 별도 pstack 이슈에서 적용한다

## 8. 수정 요약
- `desktop/Makefile`과 `phone/Makefile`이 각각의 패키징 명령을 소유하고 모바일 CI가 폰 전용 target을 호출한다
- 새 두 Makefile은 보호 검사 검토 대상이다. 구조 시험에서 기존 옵션과 구조 검사 선행, GitHub Actions 진입점을 대조한다
- `client/`와 `server/`에서 기본 모델·LoRA 구조·라운드의 일치를 검증한다. `crates/seamone-fl-contract/`는 식별자만 정의한다. 기존 앱과 런타임 공개 API는 유지한다

## 9. 지금 상태
- 완료 및 GitHub 이슈 `#39` 종료(2026-12-31, `develop` `314db2f`). `desktop/`, `phone/`, `client/`, `server/`, `crates/seamone-fl-contract/` 분리와 Cargo 경계 반영을 완료했다.

## 10. Closing
- 병합 커밋: `develop` `314db2f` (W1+W8 `bb9ef43` 병합)
- 검증: `make check-architecture LINT_BASE_REF=origin/develop`, `make check-domain`, `make lint` 통과.
- 후속: 아래 로컬 학습 자료와 서버 후보 업데이트 확인 화면은 `none-2026_12_21-device_training_fl`에서 이어 간다.

## 로컬 학습 자료와 서버 후보 업데이트의 확인 경로

- [ ] 기기에서만 학습 묶음을 열어 원본 녹음의 구간, 대응하는 확인 전사와 버전, 확인 취소 및 학습 대기 상태를 볼 수 있게 한다. 무라벨 실험은 확인 전사 목록에 정답을 만들어 넣지 않는다
- [ ] [개별 평가와 보안 집계 후 평가](../project_decision.md#pd25-개별-평가와-보안-집계-후-평가를-모두-한다)를 모두 연결한다. [기기와 서버의 검증 순서](../none-2026_12_21-device_training_fl/issue_board.md#5-2-개별-평가와-보안-집계-후-평가)에 따라 같은 기준 버전에서 개별 후보의 회귀를 확인하고, 서버는 통과한 변경분을 보안 집계한 후보를 자체 정답셋으로 다시 평가한다
- [ ] 관리자 화면에는 기준 버전, 집계 후보, 평가 항목, 채택 사유와 배포 이력을 제공한다. 기기의 원본 녹음, 확인 전사, 개별 평문 변경분은 서버로 보내지 않는다
- [ ] 변경량 제한 단위, 노이즈 규모, 여러 라운드의 프라이버시 예산과 품질 변화를 측정한다. [공개 자료로 수행한 기기 계산 시험](../none-2026_12_21-device_training_fl/issue_decision.md#d6-밤사이-결정-공개-자료로-기기별-변경량-제한과-노이즈를-시험한다)과 제품 설정을 구분한다
