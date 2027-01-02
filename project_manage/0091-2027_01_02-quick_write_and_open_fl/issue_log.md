# 이슈 로그 (#91 Quick Write UX와 백그라운드 오픈 FL 모델 업그레이드)

## 2027-01-02 19:35 방향 수립 및 아키텍처 플랜 작성
- 사용자가 [Claude Desktop Quick Write 영상](https://www.youtube.com/watch?v=jSAOzxGd-hQ)과 Typeless 사용 경험을 근거로, 앞단 UX는 커서·드래그 선택 텍스트 인식과 음성·텍스트 지시 수행까지 확장하고 백그라운드에서는 오픈 연합학습(FL)으로 모델을 지속 업그레이드하는 방향을 지시했다([PD29](../project_decision.md#pd29-앞단-ux는-quick-write커서드래그-인식과-음성텍스트-지시로-확장하고-백그라운드는-오픈-fl로-모델을-지속-업그레이드한다)).
- 현재 `develop`(`14f5c46`)의 `crates/seamone-runtime/src/insert/macos.rs`, `keyboard.rs`, `keyboard/clean.rs`, `crates/seamone-core/src/cleanup.rs`, `app/src-tauri/src/dictation.rs`, `client/`, `server/` 구조를 대조해 재사용할 기반과 5개 영역의 갭을 정리했다.
- GitHub 이슈 `#91`을 생성하고 `issue_board.md`(Phase 1~5 계획)와 `issue_decision.md`(미결정 4건 D1~D4)를 작성했다. 사용자 지시에 따라 코드 구현은 이번 턴에서 수행하지 않고 다음 세션으로 넘긴다.


## 2027-01-02 20:35 Astra 6.3 Extra High 공동 설계 반영 (번역 제외 2모드, BUADive 화면 맥락, 화자 슬라이딩 윈도우)
- 사용자 세부 지시(번역 제외 2모드, 드래그+모니터 화면 맥락, BUADive 참고, 화자 등록+슬라이딩 윈도우+마이크 옆 토글 버튼, 최신 STT 재리서치)를 반영했다.
- `AliSharjeell/BUADive` 원본 코드(`ARCHITECTURE.md`, `cv_watch.rs`, `screenshot/macos.rs`, `observer.rs`, `speaker.rs`)를 직접 확인한 뒤 Codex Astra 6.3 Extra High 읽기 전용 설계 자문을 실행했다.
- 공동 결정 요약: WebRTC 제외 + OS 네이티브 캡처와 96×54 타일 변화 감지 및 발화 시각 동기화 키프레임 링 버퍼 채택, 고정 앵커 A + 슬라이딩 윈도우 W 오염 방지 수식 및 3버전 롤백 설계, 사람 확인 전사와 FL 학습 자격 분리, 최신 STT 재리서치는 별도 이슈 `#92`로 분리.
- GitHub 이슈 `#91` 본문과 `#92` 신규 이슈, `project_decision.md`(PD29), `project_board.md`를 최신화했다.
