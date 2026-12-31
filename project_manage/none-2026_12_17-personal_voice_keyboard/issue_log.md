# 사용자의 말을 잘 받아쓰는 받아쓰기 키보드의 과정
(이 파일: 기준 브랜치의 `project_manage/none-2026_12_17-personal_voice_keyboard/issue_log.md`, 시각 순으로 쌓고 지우지 않는다)

## 2026-12-17 12:32 메인(Claude Opus 5.5) 컨셉 초안
- 사용자가 Pi 세션의 Typeless 분석을 보라고 하고 컨셉 1(1절)을 줬다, 메인이 분석을 `.tmp/rea/` 의 풀어 놓은 Typeless 파일과 대조했다(결과는 board 4-1절)
- 사용자가 "DB가 왜 필요해? 로컬에 사람들이 쓰는 앱에다가 DB를 박겠다고?" 라고 물었다, 답: 앱 데이터 폴더의 SQLite 파일 하나이고 앱 안에 같이 들어간다, Typeless 도 같다, 저장 방식은 바꾸지 않았다
- 초안을 `project_manage/_draft_2026_12_17-korean_voice_keyboard/issue_board.md` 에 쓰고 PD20 을 더했다

## 2026-12-17 13:14 메인(Claude Opus 5.5) 컨셉을 언어 무관으로 넓히고 이슈 폴더로 옮겼다
- 사용자가 컨셉 2(1절)로 언어를 한국어로 묶지 않게 했다, PD21 을 더하고 PD20 에 "PD21 로 바뀜" 을 달았다
- 사용자가 "그래 허락해 줄게 ... 알아서 해" 로 진행을 허락했다, 그래서 `_draft_` 가 아니라 진행하는 이슈다, GitHub 이슈는 만들지 않아 `none-2026_12_17-personal_voice_keyboard` 로 옮겼다(추적되지 않은 파일이라 `git mv` 대신 `mv`)
- 메인이 확인한 것: 언어 고정 `crates/seamone-runtime/src/audio.rs:192`, 모델 파일 머리의 어휘 수 51865(다국어)
- 정한 것: D1~D5(메인), 다음 할 일: 7-1 Stitch 시안
- Claude conductor hook 등록을 읽기 전용 옛 세션 `439670f3-5fd7-41ca-af7f-55aad6c46908` 에서 이 세션으로 넘겼다(`register.py --takeover`)

## 2026-12-17 13:35 메인(Claude Opus 5.5) Stitch 첫 시안과 Typeless 복사 팝업 확인
- Aside 에이전트(세션 `oBBuF1rca2ZlMQiP`)가 새 Stitch 프로젝트 [Seamone 받아쓰기 키보드](https://stitch.google.com/projects/15259803811637121105)에 1440x900 화면 11개를 만들었다, 메인이 내보내기를 `.tmp/stitch-voice-keyboard/export/` 에 풀어 화면마다 그림으로 확인했다, 요청과 다른 곳은 3번 화면 (b) 하나(클립보드에 바로 복사)다
- 사용자가 Typeless 의 입력칸 없을 때 복사 팝업을 확인하라고 했다(1절), 메인이 원본에서 확인한 내용은 4-1절, 정한 것은 D6
- 다음: 3번 화면을 D6 대로 고치고 설정과 연습 화면에 "마지막 받아쓰기 붙여넣기" 단축키를 더한다
- Downloads 의 옛 재설계 zip 은 사용자 지시로 휴지통에 옮겼다(프로젝트 log), 새 내보내기 `.tmp/stitch-voice-keyboard/` 는 7-6 까지 화면을 구현한 뒤 지운다
- 3번(결과), 7번(단축키와 연습), 10번(설정) 화면을 D6 대로 고쳤다, 메인이 다시 내보낸 그림으로 확인했다, 7-1 끝

## 2026-12-17 14:12 메인(Claude Opus 5.5) 7-2 언어 구조 구현 중
- 한 일(메인이 직접 고침, 커밋 안 함)
  - core: `crates/seamone-core/src/speech.rs` 새 파일(`Language`, `LanguageChoice`, `InvalidLanguage`), `RecordingInfo.language`, `EligibleExample` 이 녹음의 언어를 받고 없으면 `MissingLanguage` 로 거절, IPC `get_language`, `set_language`
  - asr: `Transcriber::detect_language`(기본은 감지 못 함 오류), Whisper 는 말소리 구간을 최대 30초 모아 `detect_language` 로 한 번 감지, 가짜 엔진은 `with_detected_language`
  - runtime: `audio.rs` 의 고정 `Some("ko")` 를 설정(`LanguageChoice`)으로 바꿈, `schema-v5.sql`, `LibraryService::language`, `set_language`, host 처리기와 capability
  - 보호 목록: `scripts/runtime_api.json` 2줄, `scripts/review_writes.json` migrations 1줄(D7)
  - 벤치마크 예제(`examples/benchmark`)와 `whisper.rs` 의 `decode_benchmark_window` 의 `ko` 는 한국어 FLEURS 측정용이라 그대로 둔다
- 확인(메인이 직접 돌림): `cargo test -p seamone-core` 통과, `cargo test -p seamone-runtime --features test-support` 기존 165개 통과와 새 언어 시험 4개 통과, `cargo test -p seamone` 44개 통과, UI wasm 검사 통과, `make check-runtime-api` 와 `make check-review-writes` 는 기준 브랜치 대조에서 늘어난 3줄로만 실패(예상 실패, D7)
- 실제 모델 시험 준비: `make -C model_eval training-fixture` 가 공개 한국어 FLEURS 발화 하나를 `.tmp/research/training-fixture/fixture.wav`(286 KB)에 받았다, 이때 `model_eval/.venv` 가 만들어졌다, 둘 다 이 이슈의 실제 모델 시험이 끝나면 지운다
- whisper 를 이 노트북에서 빌드하려면 `CPLUS_INCLUDE_PATH=$(xcrun --show-sdk-path)/usr/include/c++/v1` 가 필요하다(README 3-3절의 C++ header 오류)
- 다음: lint 와 test 전체 재실행, 실제 모델로 한국어 자동 감지(`make desktop-proof`)와 영어 감지(jfk.wav) 시험, 그 뒤 7-2-1

## 2026-12-17 14:25 메인(Claude Opus 5.5) 7-2 끝
- 메인이 직접 확인한 것: 위 7-2 칸의 결과 줄, 사용자가 stage 해 둔 변경의 `git diff --cached` sha256 이 `83d2d96a…` 그대로
- 고친 것: 서식 정리(`cargo fmt`)가 `set_language` 선언에 끝 쉼표를 넣어 `runtime_api.json` 의 글자를 맞췄다, 실제 모델 시험 `real_desktop_path` 가 clippy 의 100줄 한도를 넘지 않게 언어 확인을 두 줄로 줄였다, 언어 시험의 `assert!(…is_empty())` 를 clippy 가 권하는 `assert_eq!`/`assert_ne!` 로 바꿨다
- 결정 보충: D8 에 옛 보관함은 "ko 고정" 설정으로 이어진다는 줄을 더했다
- 다음: 7-2-1(첫 실행의 언어 단계와 설정 화면의 언어 바꾸기)

## 2026-12-17 15:27 메인(Claude Opus 5.5) 7-2-1 끝
- 결정: D9(언어는 Whisper small 의 99개 목록에서만, "아직 고르지 않음" 과 "자동" 을 가른다, 첫 실행 단계 틀은 구조만 잡고 언어 단계만 구현), D8 에 옛 보관함은 "ko 고정" 으로 이어진다는 보충
- 목록은 기억으로 쓰지 않고 whisper.cpp 원본(`whisper-rs-sys-0.15.0/whisper.cpp/src/whisper.cpp` 의 언어 표)에서 코드와 순서를 뽑았다, `yue` 는 small 모델 어휘에 없어 뺐다, 그 언어로 쓴 이름과 한국어 이름은 메인이 적었고 시험은 비어 있지 않은지만 본다
- 메인이 직접 확인한 것: 7-2-1 칸의 결과 줄, 사용자가 stage 해 둔 변경의 `git diff --cached` sha256 이 `83d2d96a…` 로 처음과 같다
- 고친 것: clippy 가 지적한 시험의 `assert!(…is_empty())` 와 불필요한 closure, 언어 읽기 응답이 `Option` 이 되어 `runtime_api.json` 의 글자를 다시 맞췄다
- 로그: `.tmp/final-7-2-1/`(lint, arch, test, lintw, testw, asrreal, proof, ui), 버려도 된다
- 다음: 7-3(전역 단축키와 상태 막대 창)

## 2026-12-17 15:46 메인(Claude Opus 5.5) 제품 컨셉 3
- 사용자 원문은 이 이슈 board 1절, 받아쓴 글을 기기 안 LLM 이 정리해서 넣는다(R9, D11, 프로젝트 PD22)
- Typeless 내려받은 앱 글자(`.tmp/rea/ko-locale.txt`)에서 정리 방식의 설명은 찾지 못했다, 기록 동기화 문구만 있다, 그래서 정리의 범위는 사용자 말("LLM이 한번 내용을 보고 그걸 정리해서")과 Typeless 의 공개 설명에서 흔히 말하는 범위(말버릇과 되풀이 지우기, 말하다 고친 곳 반영, 문장 부호)로 잡았다, 이 범위는 7-3-2 의 비교에서 실제 출력으로 다시 본다
- 사용자에게 물은 것: FL 로 키울 대상(받아쓰기 모델만, 둘 다, 정리 LLM 만), 추천은 받아쓰기 모델만

## 2026-12-17 15:59 메인(Claude Opus 5.5) 7-3 끝
- 메인이 직접 확인한 것: 7-3 칸의 결과 줄, 상태 막대 그림 4장(`.tmp/final-7-3/status-*.png`), 사용자가 stage 해 둔 변경의 `git diff --cached` sha256 이 `83d2d96a…` 그대로
- 고친 것: 창 검사 `commands::trusted` 가 `main` 만 받아 상태 막대 창의 읽기를 거절하던 것을 `main` 과 `status` 를 받게 했다, command 의 범위는 창마다의 capability 파일이 정한다(D10 보충), 받아쓰기 단계 읽기가 보관함 상태가 없을 때 panic 하지 않고 오류를 돌려주게 했다
- 다른 세션의 요청: 같은 맥의 hub bot 이 디스크 부족을 알려 와 `.tmp/20261217-claude/target`(13GB)과 `target` 의 incremental 캐시(5GB)를 지웠다, 자세한 것은 프로젝트 log
- 다음: 7-3-2 정리 LLM 후보 비교

## 2026-12-17 16:25 메인(Claude Opus 5.5) 정리 LLM runtime 링크 시험
- 결과는 이슈 board 7-3-2 칸 아래 줄: whisper-rs 와 llama-cpp-2 를 함께 넣으면 링크는 되지만 판이 다른 ggml 함수 1,280개가 겹쳐 그 길은 쓰지 않는다
- 근거: `nm -g --defined-only` 로 두 crate 의 `libggml-base.a`, `libggml-cpu.a` 에서 정의된 이름을 뽑아 겹친 수를 셌다(whisper 1,290개, llama 1,607개, 겹침 1,280개), 판은 두 crate 에 든 `ggml/CMakeLists.txt` 의 `GGML_VERSION_*`
- 다음: FL 대상 답을 받은 뒤 runtime 을 정한다(D12 로 적는다), 그 답에 기대지 않는 7-4(입력칸에 글 넣기)를 먼저 시작할 수 있다

## 2026-12-17 17:27 메인(Claude Opus 5.5) 학습 엔진 시험(candle 0.11.1)
- 무엇을: 두 층짜리 작은 망(입력 256, 출력 256, LoRA rank 8)의 몸통을 Q4K 로 양자화해 얼리고 LoRA 만 학습할 때 기울기가 맞는지, 풀어 쓴 몸통(f32)의 기울기와 견줬다, CPU 와 Metal 에서 돌렸다
- 결과(기울기의 상대 차이, 앞 층 a0/b0, 뒤 층 a1/b1)
  - candle 의 `QMatMul` 그대로: CPU a0 0.956, b0 0.982, a1 0.007, b1 0.008 / Metal a0 1.003, b0 1.003, a1 0.0045, b1 0.0040, 앞 층 기울기가 거의 다 빠진다
  - 우리 연산(학습 때 가중치를 풀어 입력 기울기를 낸다): CPU a0 0.053, b0 0.054 / Metal a0 0.035, b0 0.046, 뒤 층은 같다
  - 우리 연산으로 SGD 20번: CPU 손실 1.25889 -> 1.21449, Metal 1.31502 -> 1.28126
  - 기울기를 넘기는지(작은 텐서에 연산 하나를 걸고 backward): `rms_norm`, `softmax_last_dim`, `rope`, `rope_i` 는 오류 없이 기울기 없음, `rms_norm_slow`, `softmax`(기본 연산), `rope_slow`, `rope_i_slow`, `silu` 는 있음
- 결정은 D12

## 2026-12-17 17:49 메인(Claude Opus 5.5) 사용자 지시로 모델 일 멈춤
- 정리 모델 후보 비교 도중 사용자가 "아, 잠깐만. 너 모델 관련된 거는 너가 건들지 마." 라고 했다, 돌던 비교는 끊겼고 남은 프로세스는 없다(`pgrep` 확인)
- 멈춘 자리: Qwen3-0.6B(Q4_K_M) 측정을 마쳤고, Qwen3-1.7B 는 받은 뒤 측정 전에 끊겼다
- 남은 것: `.tmp/hf/cleanup/`(1.1GB, Qwen3-1.7B 모델 파일과 0.6B 결과 JSON), `.tmp/engine-probe/`(빌드 폴더 717MB, 엔진 시험과 측정 프로그램), `model_eval/data/cleanup_eval.json`, `crates/seamone-core/src/cleanup.rs`(정리본 검사), D12, 7-3-2 의 시험 기준, 어떻게 할지 사용자에게 물었다

## 2026-12-17 18:31 Codex Astra 정리 모델 비교와 기기 안 학습 검증
- [역할 분리](../project_board.md#3-운영-방침)에 따라 Claude의 중단 지점에서 이어 받았다. 기존 0.6B 결과와 동일하게 재현한 출력 31개를 대조하고 1.7B, 4B, Gemma 3 1B, LFM2 1.2B를 같은 31문장으로 측정했다. [비교 결과와 근거](../../model_eval/results/2026_12_17_cleanup.md)에 따라 전부 보류했다
- Qwen3는 가중치를 매번 읽은 결과와 문맥만 비운 결과를 0.6B와 1.7B에서 대조했다. Gemma와 LFM2는 순서를 뒤집어 31개 출력과 검사 판정이 같은지 확인했다. LFM2 기본 경로는 세 문장에서 중단하고 채널별 계산을 묶은 연구용 경로를 CPU와 Metal에서 대조한 뒤 31문장을 측정했다
- [정리 모델 LoRA 검증](../../model_eval/results/2026_12_17_cleanup.md#5-실제-정리-모델로-lora-계산이-되는-범위)에서 기본 양자화 연산으로 앞 어댑터의 기울기가 끊기는 현상을 재현했다. 역전파 때 입력 기울기를 직접 계산하면 마지막 블록의 어댑터 두 개를 갱신할 수 있었다. 합성 한 문장 시험이며 사용자 데이터, 제품 학습 큐와 서버는 쓰지 않았다
- `UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1 make -C model_eval test`로 pytest 729개, 삭제 경로 시험 19개, Ruff 검사·서식이 통과했다. `make -k check-comments check-lint-exceptions`도 통과했다. [재채점 방법](../../model_eval/README.md#12-받아쓴-글의-정리-품질)과 [측정별 원본](irreplaceable_evidence/)을 남기고 시험에 쓴 GGUF는 정리했다. 앱 설치·실행, 제품 Rust 변경과 원격 반영은 하지 않았다
- 다음 검증은 [정리 과정에서 지운 이름·날짜와 명령의 의미 보존](issue_board.md#7-할-일과-검증)이다. Claude는 모델이 없어도 원문을 쓰는 런타임 연결을 별도로 진행할 수 있다

## 2026-12-17 19:10 메인(Claude Opus 5.5) 정리 단계 인터페이스 합의와 cleanup.rs 포맷
- `make test` 통과, `make -k lint` 와 `make check-architecture` 는 보호 목록 3줄의 예상 실패에 더해 `cleanup.rs` 의 rustfmt 실패가 있었다(제가 쓸 때 시험 줄을 접지 않음), 로그 `.tmp/final-7-4/`
- Codex Astra 에 7-3-3 인터페이스와 포맷을 먼저 알렸고(msg_75c73166249a) 동의를 받았다(msg_264d55c7772a), rustfmt 만 돌려 `cleanup.rs` sha256 이 `3a6e4312…` 에서 `bdffff5d…` 로 바뀌었다, 시험 3개 통과, 새 해시를 답했다
- 받은 조건은 이슈 board 7-3-3 칸

## 2026-12-17 19:19 Codex Astra 받아쓰기 삭제 후보 검증
- [합성 70문장과 원본 측정 결과](../../model_eval/results/2026_12_17_cleanup_edits.md)를 기록했다. 이번 시험에서 자유 생성이 질문에 시간을 지어 넣고 정정한 값을 지웠다. 삭제 후보 중에는 앞사람의 성명 일부가 뒷사람 성명에 붙은 사례도 있어 재채점할 때 따로 찾게 했다
- [이슈의 정리 단계 연결](issue_board.md#7-할-일과-검증)에 맞춰 Claude와 언어 힌트 전달과 시간 초과 후 결과 처리를 맞췄다. 검사 파일 포맷 전후에 실험 도구가 각각 빌드돼, 테스트 모듈 앞부분의 차이가 글자 추출 함수 줄바꿈과 들여쓰기뿐임을 확인했다. 기존 측정 해시도 [비교 방법](../../model_eval/results/2026_12_17_cleanup.md#2-비교-방법)에 보존했다
- 입력 문장을 역순으로 처리해 선택지 점수가 모두 같은지 대조했다. 저장한 결과에서 7개 방식의 언어별 점수를 독립적으로 다시 계산했다. 앞선 31문장 기록 8개도 재채점했다. 가중치와 토크나이저, 임시 빌드 산출물은 정리했다
- `UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1 make -C model_eval test`에서 pytest 773개와 삭제 경로 시험 19개, Ruff 검사와 서식이 통과했다. `make -k check-comments check-lint-exceptions`도 통과했다. 앱 설치·실행과 모델 채택, 사용자 데이터 학습은 하지 않았다
- 다음 확인은 사람이 정리 의도를 확인한 별도 문장으로 한다. 합성 정답이나 모델의 출력은 사람 정답에 포함하지 않는다

## 2026-12-17 19:49 메인(Claude Opus 5.5) Stitch 재설계 시작
- 사용자 지시(이 board 1절 19:29)를 받고 Stitch 프로젝트를 Aside 로 읽기만 해 확인했다: 링크의 6594117597992921876 은 "Seamone Korean Audio Editor"(11월 21일 회의 녹음 교정 화면 11개), 같은 화면의 "MIGRATED COPY"(7898075169581644703), 받아쓰기 키보드(15259803811637121105, 13:36, 11개), 2026-12 재설계(4876078103274531055, 12개), 이름이 정확히 "Seamone" 인 프로젝트는 없다
- 받아쓰기 키보드 시안은 그 뒤 정한 요구가 빠졌거나 반대다: 정리 LLM 단계(PD22, 시안 지시에 "AI 가 다듬는 기능은 없다"), 정리본 라벨링과 FL(PD23), 넣지 못할 때 누를 때만 복사(D6, 시안 지시는 자동 복사), 단축키(D10, 시안은 오른쪽 Option 두 번)
- 어느 프로젝트에 그릴지 물었고 사용자 답 "스티치 프로젝트 이름 중에 Seamone이라고 있잖아", 링크와 "여기서" 와 맞춰 링크의 "Seamone Korean Audio Editor" 로 읽었다, 기존 화면 11개는 두고 새 화면 K01~K14 를 더한다, 시안 지시는 `.tmp/stitch-voice-keyboard/brief-2.md`
- 기록과 구현의 어긋남: 복사 팝업은 "다음 받아쓰기를 시작하거나 닫을 때까지 떠 있다"(board 5-2-1)인데 host 가 10초 뒤 숨기게 짰다, 새 시안의 팝업을 구현할 때 닫기 버튼과 함께 고친다

## 2026-12-17 19:58 메인(Claude Opus 5.5) Stitch 지시가 바뀜: 옛 Seamone 프로젝트를 모두 지우고 새로 만든다
- 19:49 항목의 해석(옛 회의 녹음 교정 프로젝트에 화면 K01~K14 를 더한다)으로 Aside 그리기를 시작했으나, 사용자가 "기존 Seamone이라는 이름 들어간 프로젝트 다 지우고 그냥 너가 새로 만들어서 하자" 고 해 그 Aside 세션(`0Q8jFPpKZuzgvQtR`)을 멈췄다, 멈출 때 Aside 는 기존 화면 11개의 이름과 위치만 읽었고 새 화면은 만들지 않았다
- Aside 세션 `75QeGYdh128gj3Eg` 가 지우기 직전에 주소 번호와 이름의 짝을 확인하고 넷을 지웠다, Stitch 확인 창은 영구 삭제라고 적었다, 다시 읽은 목록에는 character-chat(17212978078620144996)과 Korean AI Story Chat Platform(1624838443193691607)만 남았다
- 결정은 D13, 시안 칸은 board 7-1-1, 요구 R4 의 옛 문구("AI 다듬기 모드는 넣지 않는다")가 정리 단계(R9)와 어긋나 고쳤다, 첫 키보드 시안에 "AI 가 다듬는 기능은 없다" 가 들어간 출처가 이 문구였다
- 새 시안의 화면 목록을 정하려고 지금 앱 화면(`app/ui/src` 의 첫 실행 언어와 모델 카드의 상태, 보관함과 빈 보관함, 녹음 패널, 저장한 글, 빠른 검수와 틀린 곳 좁히기, 교정 대기와 교정할 조각, 개인정보 안내 창, 모바일 배치)과 `site/index.html`, 지울 프로젝트 넷의 화면 이름을 대조했다
- 프로젝트 board 6-2 의 "어느 프로젝트에 그릴지" 줄은 답을 받아 뺐다

## 2026-12-17 20:18 Codex Astra 서버 학습과 음성 검수
- [서버에서 학습한 결과](../../model_eval/results/2026_12_17_server_pilot.md)와 [세 어댑터의 수치와 해시](irreplaceable_evidence/server-pilot-20261217.json)를 남겼다. 공개 자료로만 훈련했다. Whisper의 한국어 받아쓰기와 Qwen의 문장 정리 모두 전체 오류가 줄지 않았다. 가중치는 서버에 별도 보관하고 제품에는 적용하지 않았다
- 파일 순서로 뽑은 Zeroth 학습 자료가 한 화자에 몰려 두 번째 시험은 화자 여덟 명으로 분산했다. 두 시험의 검증 및 검수 목록이 일치했다. 어댑터를 다시 불러와 Whisper 각각 16건과 Qwen 22건의 출력을 대조했다. Whisper 입력 마스크를 추가한 실행 코드로 각 어댑터의 첫 검증 묶음도 다시 대조했다
- 사용자 요청에 따라 검수 화면에서 음성을 듣고 원문과 정리문을 따로 확인한 뒤 JSON으로 저장하도록 했다. 연구용 공개 녹음 여덟 개는 학습·검증에서 제외했다. 원래 글만 있던 세 문장은 합성해서 다른 화면에 뒀다. 두 화면의 저장 파일을 분리하고 확인 뒤 수정하거나 재생 중 건너뛰었을 때 확인을 막는지 브라우저에서 시험했다. 사용자 라벨은 아직 받지 않았다
- `make -C model_eval test`에서 삭제 경로 검사 시험 19개와 연구 시험 783개 통과, `make check-lint-exceptions` 통과. `make check-comments`는 별도 macOS 입력 코드의 주석 다섯 개가 기준 목록에 없어 실패했다. 보호 목록은 수정하지 않았다

## 2026-12-17 20:51 메인(Claude Opus 5.5) 새 Stitch 시안 확인과 상태 막대 구현
- 새 프로젝트 [Seamone](https://stitch.google.com/projects/16102747654880038132) 의 화면 27개를 내보내기 그림으로 모두 열어 요구와 대조했다, 어긋난 일곱 곳은 모두 메인이 쓴 지시문(`brief-3.md`)에서 나왔다, Aside 가 같은 화면 제자리에서 고쳤고 고친 그림 일곱 장을 메인이 다시 열어 확인했다, 내용은 board 7-1-1 결과와 D13 보충
- 보존 기간은 지난 대화(conversation-rag 검색)와 기록에서 사용자가 말한 적이 없어 뺐다
- 상태 막대(7-4): 시안 01~06 대로 다시 만들었다, 복사 팝업을 10초 뒤 숨기던 어긋남(19:49 항목)을 고쳤다, 결정은 D10 보충
- 검증: `cargo test -p seamone` 50 통과(처음 돌렸을 때 실패 셋: 권한 파일 대조와 잘못된 인자 시험에 새 command 가 빠졌고, 마지막 받아쓰기 시험이 키를 떼지 않은 채 두 번째 누름으로 끝내려 했다, 셋 다 고쳤다), `make ui-test` 64 통과, 상태 막대 그림 `.tmp/final-7-4/shots/seamone-status-*.png` 를 시안 01, 05 와 견줬다
- 옛 받아쓰기 키보드 시안 내보내기 `.tmp/stitch-voice-keyboard/export/` 와 `brief.md` 는 새 시안 확인이 끝나 지웠다
- 검토(advisor)가 짚은 것을 고쳤다: 취소 막대가 3초 뒤 숨는지(`settled`, `shown_for`) Esc 취소 시험에 단언을 더했다, 상태 막대 안내의 단축키 이름이 macOS 이름(Option+Space, Ctrl+Command+V)으로 고정돼 Windows 와 Linux 에서 틀린 키를 보였다, user agent 로 운영체제를 갈라 Alt+Space 와 Ctrl+Win+V(Windows), Ctrl+Super+V(Linux)로 부른다(브라우저 시험도 같은 기준으로 기대값을 고른다), 복사 팝업의 아이콘(권한 없음은 자물쇠, 복사 단추의 복사 아이콘과 복사한 뒤 체크)을 시안 05 와 맞췄다
- 다시 돌린 것: `cargo test -p seamone-ui` 99 통과, `make -k lint` 와 Whisper 포함 `make -k lint` 는 보호 목록 대조 14줄(`comments.json` 5, `runtime_api.json` 3, `unsafe_files.json` 5, `review_writes.json` 1)만 실패했다, Whisper 포함 `make test` 통과, `make ui-test` 64 통과

## 2026-12-17 21:07 서버 시험 가중치 삭제
- 사용자 지시 “아니, 가중치 안 보관해도 돼. 지워”에 따라 [시험 기록](irreplaceable_evidence/server-pilot-20261217.json)의 해시와 일치하는 Whisper LoRA 두 벌과 Qwen LoRA 한 벌을 삭제했다. 시험 폴더에 어댑터 가중치가 남지 않았고 세 번의 측정 결과는 유지했다

## 2026-12-17 21:36 단축키와 상태 막대 독립 검토 시작
- [앱 검토 담당과 세션 키](../project_log.md#2026-12-17-2136-앱-검토-담당). 21:35:25의 develop 작업 사본에서 받아쓰기 단축키, 상태 막대, 입력칸 삽입과 복사 동작의 변경과 새 파일을 고정했다. 첫 실행 단계 연결과 모델링은 이번 범위에서 제외했다
- 21:43에 conductor가 [단축키 종료](../../app/src-tauri/src/dictation.rs#L101)와 [녹음 종료 요청 처리](../../crates/seamone-runtime/src/capture.rs#L224)를 대조했다. 마이크 준비 중에 저장을 요청하면 녹음기는 종료 요청을 받기 전에 오류를 돌려준다. 이때 단축키 쪽은 녹음 ID를 이미 비웠고 오류 뒤 대기 상태로 돌아간다. 저장 실패 후 다시 저장할 녹음이 남는 경우에도 ID가 필요하다. 가짜 입력으로 두 경우를 따로 검증하도록 앱 워커에게 전달했다. 실제 마이크 시험은 하지 않았다

## 2026-12-17 21:46 단축키와 상태 막대 검토 결과
- [Claude Opus 5.5 xhigh 검토 세션](../project_log.md#2026-12-17-2136-앱-검토-담당)이 읽기 전용 검토를 마쳤다. 검토 중 작업 사본의 파일 12개가 달라졌다. 첫 실행 화면과 시험 등 새 변경은 이번 판정에서 제외했다. 기존 판정에 쓰인 단축키, 상태 막대, 녹음기, 입력 코드와 명령 처리 부분을 현재 파일과 대조했다
- 우선 수정할 사항은 마이크 준비 중 종료를 놓치는 경로와 저장 재시도 시 녹음 ID가 사라지는 문제다. 21:47에 앱 워커가 제안한 재시도와 보관함 연결 범위를 [종료와 자동 입력 처리 결정](issue_decision.md#d14-받아쓰기-종료와-자동-입력-대상을-확인한다)대로 정했고 워커가 답을 수신했다
- [단축키 상태 처리](../../app/src-tauri/src/dictation.rs#L206)가 녹음기 실패를 반영하지 않고 중단을 듣는 중으로 표시한다. 메인 창과 단축키가 같은 녹음기를 쓰며 [일반 종료 명령](../../app/src-tauri/src/commands.rs#L274)이 단축키 소유 여부를 검사하지 않는다. 취소 중에는 잠금을 쥐고 장치 종료를 기다린다. 상태 전이와 소유권을 함께 검증한다(7-9-2)
- 등록에 실패하면 단축키를 눌러도 숨은 창을 표시할 경로가 없다. [상태 조회](../../app/ui/src/status_bar.rs#L165)가 성공할 때마다 복사나 설정 열기 오류도 지운다. 둘을 분리한다(7-9-3)
- [입력 대상 조회](../../crates/seamone-runtime/src/insert/macos.rs#L53)가 전사 완료 후에만 일어난다. 글을 쓸 수 있는지 확인할 때 일반 속성 변경 가능 여부만으로 붙여넣기도 허용한다. 대상이 바뀐 경우와 글을 받지 않는 요소를 시험한다(7-9-4)
- 접근성 응답 지연으로 인한 중복 입력과 클립보드 복원에 따른 잘못된 붙여넣기는 가설이다. 대기 시간만 늘리지 않고 실제 기기 확인 목록에 남겼다. 창의 포커스와 모니터 위치, 단축키 충돌, 클립보드 기록도 실제 기기에서 확인해야 한다
- 전사 스레드 panic으로 멈추는 실제 입력은 확인되지 않았다. 마지막 글이 없을 때 안내할지, 창을 닫은 뒤 실행을 유지할지와 배포 환경별 제약은 이번 결함 수정으로 동작을 바꾸지 않는다. 모델링은 검토 범위에 포함하지 않았다

## 2026-12-21 00:21 앱 구현 인수
- [두 세션의 종료 기록](../project_log.md#2026-12-21-0021-앱-구현과-검토-탭-종료)에 따라 12월 17일 워커의 실행 결과를 로컬 코드와 대조했다. Opus가 읽은 시점은 Astra의 마지막 수정 전이다
- [단축키 종료와 재저장 시험](../../app/src-tauri/src/dictation.rs#L765)은 준비 중 종료와 저장 실패 뒤 재시도, 취소를 다룬다. [녹음기 시험](../../crates/seamone-runtime/src/capture/tests.rs#L194)은 장치를 해제하는 동안의 상태 조회와 단축키로 보관함 녹음을 끝내려는 요청을 확인한다
- 등록 실패와 복사, 설정 열기, 닫기 오류를 상태 조회와 분리했다. [창 권한 시험](../../app/src-tauri/src/lib.rs#L660)은 저장을 기다리는 현재 요청 한 건만 허용한다. [입력 대상 시험](../../crates/seamone-core/src/insert.rs#L288)은 입력칸이 바뀔 때 자동 입력을 중단하고 수동 붙여넣기는 현재 입력칸을 쓰는지 확인한다
- [받아쓰기 보관함 시험](../../crates/seamone-runtime/src/keyboard/tests.rs)은 음성과 언어, 원문, 정리 결과, 입력 여부를 같이 보존하고 원문 전체가 확인된 경우에만 정리본의 학습 자격을 인정한다. 입력칸 수정 수집은 기본으로 꺼 두고 허용해도 초안으로만 저장한다. 긴 녹음은 일시 정지 중 입력을 제외한다. 1.2배속과 1.5배속 미리듣기는 검수 재생으로 인정하지 않는다
- 12월 17일 최종 시험에서 `make test`는 Rust 447개 통과와 2개 제외, `make test CARGO_FEATURES=desktop-whisper`는 Rust 469개 통과와 9개 제외였다. JavaScript는 각각 14개가 통과했다. `make ui-test`는 가짜 IPC를 사용한 Chromium 시나리오 74개가 통과했다. 두 빌드의 시험은 서로 겹친다
- 구조 검사 자체의 시험 167개가 통과했다. `make -k lint`와 `make check-architecture`는 기준 커밋 `18ce70f`와 비교해 공개 API 23개, 검수 저장 2개, unsafe 함수 8개와 안전 설명 9개의 변경을 거절했다. 재생 경계를 별도로 대조했을 때도 10개 차이가 있었다. 인수 전부터 있던 변경을 포함한다. 기준과 예외를 바꾸지 않았다
- 별도 기기에서 macOS 마이크와 단축키, 포커스, 메모와 브라우저 및 Slack 입력, 클립보드 복구를 확인해야 한다. 시험용 클립보드 복원은 통과했지만 백그라운드 스레드의 동기 요청 경고가 있었다. 실제 정리 모델과 기기 학습 엔진은 연결하지 않았다
