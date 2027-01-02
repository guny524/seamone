# Quick Write(커서·드래그 인식, 음성·텍스트 지시) UX와 백그라운드 오픈 FL 모델 업그레이드 아키텍처
(이 파일: 기준 브랜치 `develop`의 이슈 board, 트래커 [이슈 #91](https://github.com/guny524/seamone/issues/91))
- 유형: impl / architecture
- 운영 상태: [project_board.md](../project_board.md) 4절(이슈) #91
- 마지막 갱신: 2027-01-02 19:35 KST

## 1. 사용자 지시 원문
- 2027-01-02 19:31 KST
  > https://www.youtube.com/watch?v=jSAOzxGd-hQ 이거 보면 내가 현재 타임리스를 쓰고 있긴 한데, 내가 시모네를 만들고 있는 이유가 타임리스 같은 앱이 내가 말한 걸 전사도 해주고 뭔가 요청한 걸 해결해 주기도 하는데, 따로 앱에서만 되는 게 아니라 커서랑 커서의 텍스트 입력란에 들어가는 텍스트를 드래그했을 때 인식하는 거를 타임리스에서 다 해주는 거거든. 그런 게 좀 필요해서 시모네도 약간 그런 방향으로 가야 될 것 같긴 한데.
  >
  > 시모네가 지향하는 방향은 오픈으로 모델을 다른 사람들의 FL 클라이언트에서 학습한 거를 다 받아서 모델을 지속적으로 성능 업그레이드할 수 있다는 거를 좀 장점으로 생각했으면 좋겠어.
  >
  > 근데 실제 앱 사용자 입장에서는 타임리스나 유튜브 동영상 링크에서 설명하는 클라우드 코드 클라우드 데스크탑 앱의 퀸라이트라는 기능이 사실상 타임리스 벤치마킹 기반으로 보거든. 그러니까 이런 기능이 사용자 입장에서는 진짜 꼭 필요해. 이런 앱은 저런 식으로 쓰게 하되, 그 앱의 백그라운드 단에서는 따로 학습이 돌아가면서 성능이 개선될 수 있게끔 해야 된단 말이야.
  >
  > 그런 방향으로 가고 싶은데, 그러면 지금 현재 시모네의 구조에서 어떤 걸 반영해야 될지 정리해서 플랜을 세워봐. 이거를 그냥 깃허브에 이슈로 만들어도 되고, 리듬이나 프로젝트 매니지 폴더 같은 데다가 정리해도 되고.
  >
  > 이거 지금 할 건 아니고, 지금은 이슈랑 프로젝트 매니지 폴더 같은 데다 정리만 해두고, 다음에 켰을 때 쭉 이어서 작업을 진행할 거야

## 2. 배경 및 참고 자료
- 참고 영상: [클로드 쓰신다면 오늘부터 이 기능 꼭 켜두세요 | QUICK WRITE](https://www.youtube.com/watch?v=jSAOzxGd-hQ) (채널 에딩 초이, Claude Desktop Quick Write 소개)
  - 별도 앱 창 없이 어느 앱의 커서 위에서나 작동
  - 3모드 단축키: 받아쓰기(Dictate), 음성 지시/초안 작성·편집(Draft/Speak), 조용한 곳용 텍스트 지시(Write)
  - 드래그로 선택한 텍스트와 활성 입력칸 문맥을 인식해 번역, 요약, 톤 변경, 답장 초안, 프롬프트 다듬기 결과를 그 자리에 바로 반영
- 결정 변경: 기존 [PD20~PD22](../project_decision.md#pd20-한국어-받아쓰기-키보드에-라벨링을-붙인-앱으로-간다)의 "번역과 입력기 안 요청 들어주기 제외" 범위를 [PD29](../project_decision.md#pd29-앞단-ux는-quick-write커서드래그-인식과-음성텍스트-지시로-확장하고-백그라운드는-오픈-fl로-모델을-지속-업그레이드한다)로 확장한다.
- 불변 원칙: 원본 음성, 원문 전사, 개인 선택 텍스트를 FL 서버에 보내지 않는다(PD13, PD25). STT 학습(1배속 확인 전사)과 LLM 학습(정리/편집)의 자격을 엄격히 분리한다.

## 3. 현재 Seamone 구조 진단 (2027-01-02 `develop` `14f5c46` 기준)
### 이미 있는 기반 (재사용)
1. **macOS 접근성 입력칸 제어** (`crates/seamone-runtime/src/insert/macos.rs`): `AXFocusedUIElement`, `AXSelectedText`, `AXSelectedTextRange`, `AXStringForRange`, `AXFocusedApplication`, `AXTitle` 조회와 커서 삽입/`Command+V` 폴백, 삽입 후 수정 관찰(`Watch`)이 구현돼 있다.
2. **전역 단축키와 플로팅 상태 막대** (`app/src-tauri/src/dictation.rs`, `app/ui/src/status_bar.rs`): `Alt+Space` 단축키, `Esc` 취소, 포커스를 빼앗지 않는 플로팅 창(`status`)이 있다.
3. **정리기 경계와 폴백** (`crates/seamone-core/src/cleanup.rs`, `crates/seamone-runtime/src/keyboard/clean.rs`): 타임아웃·크기·제어문자 검사 및 원문 폴백 구조가 있다.
4. **기기 학습과 보안 집계 뼈대** (`client/`, `server/`, `crates/seamone-runtime/src/training.rs`, `store/handoff.rs`): 확인 전사 기반 `LocalTrainer`, 재시작 안전 `Outbox`, `SecAgg+`, 서버 2단계 평가(PD25), 버전 릴리스·롤백 구조가 `develop`에 통합돼 있다.

### 비어 있거나 바꿔야 할 구조 (갭)
1. **선택 텍스트·주변 문맥 입력 경로 부재**: 단축키 시작 시점의 `AXSelectedText`와 커서 주변 문맥을 캡처해 LLM 입력으로 넘기는 `TargetContext` 계약이 없다. 비밀번호칸(`AXSecureTextField`)과 민감 앱 차단 규칙도 명시적으로 추가해야 한다.
2. **단일 받아쓰기 모드 및 엄격한 `cleanup::check()`**: 현재 `cleanup::check()`는 `Rejection::NewScript`(다른 문자 체계 금지 = 번역 차단)와 `Rejection::AddedContent`(10% 초과 추가 금지 = 요약·초안·질문 답변 차단)를 일괄 강제한다. 받아쓰기 모드와 지시 수행 모드를 분리해야 한다.
3. **실제 LLM 엔진 미연결**: 제품 빌드 `Keyboard::default()`에서 `Cleaner`가 `None`(`Outcome::Unavailable`)이다.
4. **백그라운드 자동 학습·오픈 FL 루프 미연결**: 앱 유휴 시 자동 학습 스케줄러, 클라이언트-서버 실제 네트워크 제출, 공개 어댑터 버전 자동 확인·다운로드·설치·롤백 루프가 아직 앱 런타임과 연결되지 않았다.
5. **멀티플랫폼 접근성 어댑터**: 현재 `insert/` 구현은 `macos.rs`뿐이며 Windows(UI Automation)와 Linux(AT-SPI2) 어댑터가 없다.

## 4. 목표 아키텍처
```text
[사용자 앞단 UX: 어느 앱의 커서 위에서 즉시 동작]
  단축키 시작 ──▶ TargetContext 캡처 (AXSelectedText / 주변 문맥 / 앱 이름, 비밀번호칸 차단)
        │
        ├── 모드 A: Dictate (음성 받아쓰기)
        │     Whisper STT ─▶ Cleanup LLM (원문 보존 검사 유지) ─▶ 커서 삽입 ─▶ 수정 관찰(Watch)
        │
        ├── 모드 B: Voice Command / Draft (음성 지시 + 드래그 편집)
        │     Whisper STT ─▶ Transform LLM (선택 텍스트 + 음성 지시) ─▶ 선택 영역 교체 / 커서 삽입 (+ 복원)
        │
        └── 모드 C: Quick Write Text (조용한 환경 텍스트 지시)
              플로팅 미니 프롬프트 ─▶ Transform LLM (선택 텍스트 + 텍스트 지시) ─▶ 선택 영역 교체 / 커서 삽입

[백그라운드 단: 오픈 연합학습(Open FL) 지속 업그레이드]
  로컬 확인 자료 (원본 음성·전사·선택 텍스트는 기기 밖 전송 0)
        ├── STT 큐: 1배속 확인 전사(VerifiedText)만 허용 ──▶ 유휴+전원 시 Whisper LoRA 학습
        └── LLM 큐: 확정 정리본 / 채택된 편집 쌍만 허용 ──▶ 유휴+전원 시 LLM 어댑터 학습
              │
              ▼
        Outbox(클리핑+노이즈+재시작 안전) ──▶ SecAgg+ 보안 집계 ──▶ 오픈 FL 서버
              │                                                          │
              ▼                                                          ▼
   클라이언트 자동 다운로드·해시 검증·적용 ◀── 공개 릴리스 매니페스트 ◀── 2단계 평가(PD25) 통과
   (기기 로컬 회귀 시 자동 롤백)                (가중치 + SHA-256 + 공개 지표)
```

## 5. 구현 전 결정이 필요한 항목 (다음 세션 시작 시 확인)
- [ ] **D1 (미정) 로컬 LLM 백엔드 실행 방식**: 별도 로컬 sidecar(예: `llama-server`, MLX, ONNX) vs Rust 내장 추론. (기존 `none-2026_12_17` D11에서 `whisper-rs`와 `llama.cpp` 직접 링크의 ggml 충돌을 이미 확인해 별도 프로세스나 충돌 없는 백엔드가 필요)
- [ ] **D2 (미정) 저사양 기기용 선택적 외부/로컬 서버 연결(BYOK)**: 기본은 100% 온디바이스 로컬 LLM으로 두되, 사용자가 원할 때 로컬 Ollama/vLLM 또는 본인 API 키를 연결할 수 있는 선택 옵션을 둘지 여부(외부 전송 시 명시적 동의 및 학습 분리 전제).
- [ ] **D3 (미정) Electron/브라우저 앱에서 `AXSelectedText` 실패 시 선택 텍스트 읽기 폴백**: 접근성으로 선택 텍스트를 못 읽는 앱에서 클립보드 보존 후 `Cmd+C` 시뮬레이션 폴백을 허용할지 여부.
- [ ] **D4 (미정) 3모드 기본 단축키 배치**: macOS Right Cmd / Right Cmd+Opt / Right Opt 등 수정자 단독/조합 키 지원(Tauri global-shortcut 한계 확인 필요) vs 일반 단축키 조합(`Alt+Space`, `Alt+Shift+Space` 등).

## 6. 단계별 구현 계획 (할 일과 검증)
### Phase 1. 커서·드래그 문맥 캡처와 보안 경계
- [ ] 6-1. `crates/seamone-core/src/insert.rs`에 `TargetContext`(선택 텍스트, 주변 문맥, 앱 이름, 민감 필드 여부) 타입과 계약 정의
- [ ] 6-2. `crates/seamone-runtime/src/insert/macos.rs`에 단축키 시작 시점 선택 텍스트(`AXSelectedText`, `AXSelectedTextRange`+`AXStringForRange`) 및 앱 이름 캡처 구현, `AXSecureTextField`와 민감 앱 제외 목록 차단
- [ ] 6-3. 선택 영역 교체(replace selection) 및 교체 전 원본 선택 텍스트 1회 복원(Undo/되돌리기) 안전장치와 단위 시험

### Phase 2. Quick Write 3모드 UX와 출력 검증 분리
- [ ] 6-4. `crates/seamone-core/src/dictation.rs`에 `Mode::{Dictate, VoiceCommand, TextCommand}`와 상태 전이 확장
- [ ] 6-5. `crates/seamone-core/src/cleanup.rs`에서 Dictate용 엄격 검사(`cleanup::check`)와 Command/Transform용 출력 검증(빈 글·제어문자·길이·안전성)을 분리
- [ ] 6-6. `app/src-tauri/src/dictation.rs`와 `app/ui/src/status_bar.rs`에 3모드 단축키 및 조용한 환경용 텍스트 지시 미니 입력창 연결, 브라우저 UI 시나리오 시험 추가

### Phase 3. 실제 온디바이스 LLM 엔진 연결
- [ ] 6-7. D1 결정에 따라 로컬 LLM 추론 백엔드(`Cleanup` 정리 + `Transform` 지시 수행)를 `Keyboard`에 실제 연결(현재 `Outcome::Unavailable` 해소)
- [ ] 6-8. 모델 다운로드·SHA-256 검증·메모리 제한·타임아웃 원문 폴백 및 한국어/영어 편집·번역·정리 품질 회귀 시험

### Phase 4. 백그라운드 자동 학습과 오픈 FL 지속 업그레이드 루프
- [ ] 6-9. 보관함/DB에서 STT 학습 자료(오직 발화 전사 `VerifiedText`)와 LLM 학습 자료(정리/편집 쌍)를 엄격히 분리하는 스키마·검증 추가(음성 지시 결과가 STT 큐에 절대 들어가지 않음을 테스트로 강제)
- [ ] 6-10. 앱 백그라운드 스케줄러 구현: 유휴 + 전원 연결 감지, 포그라운드 녹음/전사/편집 시작 시 즉시 양보(`BackgroundWork` 인터럽트 가드)
- [ ] 6-11. 클라이언트-서버 실제 네트워크 FL 라운드 연동(`Outbox` -> `SecAgg+` -> 2단계 평가 PD25) 및 공개 릴리스 매니페스트(버전, SHA-256, 공개 벤치마크 지표) 포맷 확정
- [ ] 6-12. 앱의 공개 어댑터 자동 확인·다운로드·무결성 검증·설치 및 기기 로컬 회귀 감지 시 자동 롤백, 설정 화면에 "오픈 FL 참여 상태 / 현재 모델 버전 / 백그라운드 학습 상태" 표시

### Phase 5. 멀티플랫폼 및 모바일 증류 확장
- [ ] 6-13. Windows(UI Automation)와 Linux(AT-SPI2) `Target` 문맥 캡처·삽입 어댑터 구현
- [ ] 6-14. 데스크톱 -> 휴대폰 모델 증류(PD23) 파이프라인 연결

## 7. 의존성 및 관련 이슈
- 선행 완료 기반: `_done_0039`, `_done_0041`, `none-2026_12_17-personal_voice_keyboard`(`develop` 병합본), `none-2026_12_21-device_training_fl`(`develop` 병합본)
- 병행/연관 이슈: `#3`(ASR 속도), `#4`(FL 모의실험), `#5`(녹음·전사·검수 화면), `#40`(휴대폰 전송)

## 8. 지금 상태
- 2027-01-02: 사용자 지시에 따라 방향 수립(PD29), GitHub 이슈 `#91` 생성 및 아키텍처 플랜 작성 완료. 구현은 다음 세션에서 D1~D4 확인 후 Phase 1부터 시작한다.
