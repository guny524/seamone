# 이슈 결정 기록 (#91 Quick Write UX와 백그라운드 오픈 FL 모델 업그레이드)

## D1. [미결정] 로컬 LLM 추론 백엔드 실행 방식
- 상태: 다음 세션 구현 시작 전 결정 필요
- 배경: `none-2026_12_17-personal_voice_keyboard` D11에서 `whisper-rs`와 `llama.cpp`를 한 바이너리에 직접 링크하면 ggml 심볼이 충돌함을 확인했다.
- 선택지 후보:
  1. 별도 로컬 sidecar 프로세스(`llama-server` 등)로 격리 실행 (크래시·메모리 격리 유리, 배포 번들 관리 필요)
  2. ggml을 쓰지 않는 온디바이스 런타임(예: macOS MLX / Candle / ONNX Runtime) 사용
- 결정 시 기준: macOS·Windows·Linux 멀티플랫폼 지원, 로컬 LoRA 어댑터 로딩 및 기기 안 학습(PD23) 호환성.

## D2. [미결정] 저사양 기기용 선택적 로컬 서버 / BYOK 연결 허용 여부
- 상태: 다음 세션 구현 시작 전 결정 필요
- 배경: 기본은 100% 온디바이스 로컬 모델(원본 텍스트 외부 미전송)을 유지한다. 다만 저사양 기기에서 Quick Write 지시 수행(번역·초안·요약) 품질/속도가 부족할 때 사용자가 직접 선택한 로컬 서버(Ollama/vLLM)나 본인 API 키를 옵션으로 붙일 수 있게 할지 정해야 한다.

## D3. [미결정] 접근성 미지원 앱(Electron 등)에서 선택 텍스트 읽기 폴백
- 상태: 다음 세션 구현 시작 전 결정 필요
- 배경: macOS `AXSelectedText`가 동작하지 않는 일부 앱에서 클립보드를 백업·복원하며 `Cmd+C`를 시뮬레이션해 선택 텍스트를 읽을지, 아니면 접근성이 읽히는 앱만 지원할지 정해야 한다.

## D4. [미결정] Quick Write 3모드 기본 단축키 구성
- 상태: 다음 세션 구현 시작 전 결정 필요
- 배경: Claude Quick Write는 Right Command / Right Command+Option / Right Option 같은 단일·조합 수정자 키를 사용한다. Tauri `global-shortcut`에서 우측 수정자 키 단독 감지가 가능한지 플랫폼별로 확인하고, 불가능할 때의 기본 조합(예: `Alt+Space`, `Alt+Shift+Space`, `Alt+Ctrl+Space`)과 사용자 재지정 UI를 정한다.
