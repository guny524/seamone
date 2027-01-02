# 이슈 로그 (#91 Quick Write UX와 백그라운드 오픈 FL 모델 업그레이드)

## 2027-01-02 19:35 방향 수립 및 아키텍처 플랜 작성
- 사용자가 [Claude Desktop Quick Write 영상](https://www.youtube.com/watch?v=jSAOzxGd-hQ)과 Typeless 사용 경험을 근거로, 앞단 UX는 커서·드래그 선택 텍스트 인식과 음성·텍스트 지시 수행까지 확장하고 백그라운드에서는 오픈 연합학습(FL)으로 모델을 지속 업그레이드하는 방향을 지시했다([PD29](../project_decision.md#pd29-앞단-ux는-quick-write커서드래그-인식과-음성텍스트-지시로-확장하고-백그라운드는-오픈-fl로-모델을-지속-업그레이드한다)).
- 현재 `develop`(`14f5c46`)의 `crates/seamone-runtime/src/insert/macos.rs`, `keyboard.rs`, `keyboard/clean.rs`, `crates/seamone-core/src/cleanup.rs`, `app/src-tauri/src/dictation.rs`, `client/`, `server/` 구조를 대조해 재사용할 기반과 5개 영역의 갭을 정리했다.
- GitHub 이슈 `#91`을 생성하고 `issue_board.md`(Phase 1~5 계획)와 `issue_decision.md`(미결정 4건 D1~D4)를 작성했다. 사용자 지시에 따라 코드 구현은 이번 턴에서 수행하지 않고 다음 세션으로 넘긴다.
