# 받아쓰기 엔진 interface 를 세우고 기기별 속도를 잰다
(이 파일: 기준 브랜치 develop 의 `project_manage/0003-2026_11_19-asr_engine_speed/issue_board.md`, 같은 폴더에 `issue_decision.md`, `issue_log.md`)
- 이슈: https://github.com/guny524/seamone/issues/3, 유형: impl(범위가 정해진 구현)
- 운영 상태(상태, 브랜치, worktree, worker, 세션, 선행과 후속): 프로젝트 `project_manage/project_board.md` 4절(이슈) #3

## 1. 사용자 지시 원문
- 2026-11-19 "그리고 이제 아까 최종적으로 보고 있는 모델 크기는 CPU에서 돌아가는 모델 크기였으면 좋겠어. 한 3빌리언 정도면 그래도 CPU에서 빨리 돌지 않을까?"
- 2026-11-19 "폰에서 폰 AP 가속기 써가지고 못해? 최대한 일단 할 수 있는 거에서 모델 크기가 컸으면 좋겠어. 아니면은 폰과 노트북 모델은 따로 가는 걸로 하자. 그 노트북이나 그런 데서도 맥 같은 거는 GPU 그 AP 가속기를 쓸 수가 있잖아. M1 이런 것들은 그런 거 좀 감안을 하고 우리 CPU에서 계산할 때도 심드 같은 걸로 최대한 가속해서 계산할 수 있게끔 하고"
- 2026-11-19 "그리고 최대한 고나 로스트 같은 걸로 그냥 빌드가 됐으면 좋겠고,"

## 2. 배경
### 2-1. 배경
- 기기마다 쓸 수 있는 가속기가 다르다(Apple GPU, 폰 GPU 와 NPU, 가속기 없는 CPU), 엔진을 기기마다 갈아 끼우려면 받아쓰기 interface 가 먼저 있어야 한다
- 시작 모델은 "쓸 수 있는 속도 안에서 가장 큰 모델" 로 고른다(프로젝트 PD7), 공개된 속도 수치는 기기와 엔진이 제각각이라 앱에 실제로 들어갈 엔진으로 직접 잰다
### 2-2. 목표
- `Transcriber` interface 뒤에서 엔진 둘 이상이 같은 음성을 받아쓰고, 후보 모델마다 이 노트북의 CPU 와 가속기 속도가 나온다, #2 의 오류율과 합쳐 계층마다 시작 모델을 추천한다
### 2-3. 구현 방향
(이미 정해진 것, 출처 프로젝트 `project_manage/project_decision.md`)
- PD5: Rust, PD7: 가속기를 쓰고 CPU 는 SIMD 로 가속한다, 속도 기준은 데스크톱 계층이 가속기로 실시간의 3배 이상과 CPU 만으로 실시간 이상, 폰 계층이 가속기로 실시간 이상
- interface 의 계약: 입력은 16kHz mono 음성 표본과 언어 힌트(없을 수 있다), 출력은 전사 조각의 목록(시작 시각, 끝 시각, 글, 화자 칸은 비워 둔다), 조각의 타입은 `seamone-core` 에 한 번만 정의한다
- 엔진은 cargo feature 로 켜고 끈다, 기본 feature 만으로 다섯 플랫폼의 빌드와 CI 가 그대로 통과해야 한다(C++ 를 빌드하는 엔진은 기본으로 켜지 않는다)
- 엔진 후보: whisper.cpp 를 감싼 crate(CPU SIMD 와 Apple GPU), 순수 Rust 엔진(Candle 의 Whisper, `qwen-asr` crate), 지금 판과 유지 상태는 조회해 확인한다
### 2-4. 해치지 말아야 할 것, 기존 구현 의도
- #1 이 만든 workspace, Makefile, CI 를 깨지 않는다
- 모델 파일은 레포에 넣지 않는다, `/Users/min-jo/Documents/Developments/seamone/.tmp/` 아래에 받고 측정이 끝나면 지운다(PD12)

## 3. 목표와 범위
### 3-1. 요구
- R1. `seamone-asr` crate 에 `Transcriber` interface 와 엔진 구현 둘 이상이 있다, 출처 2-3
- R2. 속도 측정 CLI 가 엔진, 모델, 장치(CPU 만, 가속기), 스레드 수를 받아 음성 길이, 처리 시간, 실시간 배수(음성 길이 나누기 처리 시간), 메모리 최고치를 낸다, 출처 PD7
- R3. 후보 모델(Whisper base, small, large-v3-turbo, large-v3, Qwen3-ASR 0.6B 와 1.7B 가운데 엔진이 받는 것)을 같은 한국어 음성 10개로 재고, 첫 실행은 빼고 세 번 잰 가운데값을 쓴다, 출처 PD7
- R4. interface 와 실시간 배수 계산에 단위 시험이 있다(엔진 없이 가짜 엔진으로), 출처 rule `change.md` 6절
- R5. #2 의 오류율과 합쳐 계층마다 시작 모델을 추천한다, 폰 계층은 실측이 없으므로 어림임을 밝힌다, 출처 PD9
### 3-2. 범위
- `crates/seamone-asr`, `crates/seamone-core` 의 조각 타입, 속도 측정 CLI, 결과 문서(자리는 skill `project-structure` 로 정한다), `README.md` 2-2 의 받아쓰기 엔진 줄
### 3-3. 제외 범위
- 화면과 녹음, 이유: #5
- 학습, 이유: 뒤 이슈
- 폰 실측, 이유: 기기와 빌드 환경이 없다
### 3-4. 완료 기준
- [ ] `make lint`, `make test` 통과, 기본 feature 로 CI 의 다섯 플랫폼 빌드가 그대로 통과
- [ ] 엔진 둘이 같은 한국어 음성 하나를 받아써 글이 나온다
- [ ] 후보 모델마다 CPU 만 쓸 때와 Apple GPU 를 쓸 때의 실시간 배수와 메모리가 결과 문서에 있다, 재지 못한 조합은 까닭이 있다
- [ ] 계층마다 시작 모델 추천이 PD7 의 기준과 #2 의 오류율에 근거해 적혀 있다
### 3-5. 검증 방법
- `make lint`, `make test`, 측정은 make target 하나(`make bench-asr` 같은 이름)로 다시 돌릴 수 있게 한다
### 3-6. 의존성과 관련 링크
- 선행: #1 앱 뼈대, #2 오류율 측정(결과와 한국어 음성 표본), 후속: #5 녹음과 받아쓰기와 수정 화면, 프로젝트 PD9
### 3-7. 확인 필요
- 사실: 이 노트북에 cmake 가 있다, Xcode 는 명령줄 도구만 있다
- 가정: 명령줄 도구만으로 Apple GPU(Metal)를 쓰는 엔진이 빌드된다, 틀리면 CPU 측정만 하고 가속기 측정은 "재지 못함" 과 까닭을 적는다
- 질문: 없음
### 3-8. 우선 참조할 파일
- `/Users/min-jo/Documents/Developments/seamone/project_manage/project_decision.md` PD5, PD7, PD9, PD12
- `model_eval/results/2026_11_19_start_model_cer.md`(#2 가 merge 된 뒤)
- skill `contract-spec`(interface 와 DTO), `project-structure`, `design-test`

---
(아래는 AI 가 쓰는 절)

## 4. 조사
### 4-1. 기존 코드와 구현의 핵심, 의도
(`git ls-files` 와 `git grep` 으로 확인한 것, 이 worktree 는 앱 뼈대(#1)의 커밋 4c4d2e4 위다)
- 받아쓰기 코드는 레포에 없었다(`git grep -n -i transcri HEAD -- crates app Makefile scripts .github` 0건), `README.md:31` 에 "받아쓰기 엔진(계획)" 한 줄뿐이다
- `crates/seamone-core/src/lib.rs`: 화면과 앱 껍데기가 같이 쓰는 타입을 `serde` 만으로 정의한다(`AppInfo`), WASM 으로도 컴파일되고 `#![forbid(unsafe_code)]` 다, 의도 앞 이슈의 "화면과 껍데기가 주고받는 타입은 `seamone-core` 에 한 번만 정의", 그래서 전사 조각 타입도 `serde` 만 쓴다
- 맨 위 `Cargo.toml`: workspace 멤버와 공통 lint(clippy all 과 pedantic, `make lint` 가 `-D warnings` 로 돈다), 새 crate 는 `[lints] workspace = true` 로 같은 lint 를 받는다
- `Makefile` 의 `lint` 와 `test` 는 workspace 전체를 돈다(`cargo clippy --workspace --all-targets`, `cargo test --workspace`), 새 crate 는 Makefile 을 고치지 않고 workspace 멤버로만 들어간다
### 4-2. 바뀌어야 할 곳
(이번에 한 것과 남은 것)
- 새 파일(이번에 만들었다): `crates/seamone-core/src/transcript.rs`(전사 조각), `crates/seamone-asr/Cargo.toml`, `crates/seamone-asr/src/lib.rs`(interface, 오류, 입력 검사), `crates/seamone-asr/src/fake.rs`(가짜 엔진), `crates/seamone-asr/src/speed.rs`(순수 함수)
- 고친 파일(추적 중인 것 셋): 맨 위 `Cargo.toml`(workspace 멤버에 `crates/seamone-asr`), `Cargo.lock`(새 crate 한 묶음, 외부 crate 는 늘지 않았다), `crates/seamone-core/src/lib.rs`(`mod transcript;` 와 `pub use transcript::TranscriptSegment;`)
- 남은 곳(이번 범위 밖): 엔진 feature 와 구현(7-2), 측정 CLI 와 `make bench-asr`(7-3 나머지), 측정과 결과 문서(7-4, 7-5), `README.md` 2-2 의 받아쓰기 엔진 줄(7-6)

## 5. 방안과 판정
(엔진 후보를 2026-11-19 에 crates.io API, GitHub API, Codeberg API, 각 저장소의 README 와 BUILDING.md 로 조회해 견줬다, 이 노트북에서 빌드하거나 실행해 확인한 것은 없다, "확인하지 못함" 은 조회한 글에서 찾지 못했다는 뜻이다)
### 5-1. whisper.cpp 를 감싼 `whisper-rs`
- 판: whisper-rs 0.16.0, 그 안의 `whisper-rs-sys` 0.15.0
- 마지막 갱신: crates.io 2026-03-12, 저장소(https://codeberg.org/tazz4843/whisper-rs) 2026-03-15, 보관 처리 아님, 별 68개, 원본 whisper.cpp(ggml-org)는 2026-11-18 에 push 됐고 별 55,300개, 래퍼 저장소 master 가 묶은 whisper.cpp 는 v1.8.3(2026-01-15)이고 원본 최신 릴리스는 v1.9.5(2026-10-06)다
- 라이선스: Unlicense(래퍼), 원본 whisper.cpp 는 MIT
- 가속기: feature `metal`(Apple GPU), `coreml`(crates.io feature 목록에만 있고 README 설명은 없음), `cuda`, `hipblas`, `vulkan`, `openblas`, CPU SIMD 는 whisper.cpp 가 맡는다(원본 README: ARM NEON, Accelerate, Metal, Core ML), Android 와 iOS 는 래퍼 README 가 "Windows, macOS, Linux 밖은 시험할 방법이 없다" 고 밝혀 래퍼로는 확인되지 않았다, 원본 whisper.cpp 에는 iOS(`examples/whisper.objc`, `whisper.swiftui`)와 Android(`examples/whisper.android`) 예제가 있다
- 다섯 플랫폼 빌드: C++ 를 빌드한다, `whisper-rs-sys` 의 build 의존성이 `cmake`, `bindgen`(libclang 필요), C++ 컴파일러다, macOS M1 은 BUILDING.md 가 `.cargo/config.toml` 에 `rustflags = "-lc++ -l framework=Accelerate"` 와 cmake 를 요구하고, Windows 는 MSVC, LLVM(clang), cmake 를, Linux 는 "그냥 된다" 고 적었다, Android 와 iOS 빌드 안내는 없다
- 순수 Rust: 아니다(C++ 를 cmake 로 빌드)
- 장점: Whisper 계열(base, small, large-v3-turbo, large-v3)을 Apple GPU 로 돌리는 가장 널리 쓰이는 경로고 원본이 활발하다
- 단점: C++ 빌드라 다섯 플랫폼 CI 에서 무겁고 Android 와 iOS 는 래퍼가 확인하지 않았다, 래퍼의 갱신이 8개월 전이고 묶은 whisper.cpp 가 최신 릴리스보다 한 minor 판(v1.8.3 대 v1.9.5) 뒤다
- 판정: 채택(가속기 엔진, 잠정) -> 5-9
### 5-2. Candle 의 Whisper
- 판: candle-core 와 candle-transformers 0.11.1, Whisper 는 `candle-transformers` 의 `models::whisper`(`audio.rs`, `model.rs`, `quantized_model.rs`)
- 마지막 갱신: crates.io 2026-10-31, 저장소(https://github.com/huggingface/candle) 2026-11-18 push, 별 21,350개, 열린 이슈 997개
- 라이선스: crates.io 는 MIT OR Apache-2.0, GitHub 표기는 Apache-2.0
- 모델과 기능: 예제 README 가 언어 감지와 `--language` 고정, `--timestamps`, 모델 tiny 부터 large-v3 와 distil-large-v3 를 적었다, large-v3-turbo 를 받는지는 확인하지 못함
- 가속기: feature `metal`(Apple GPU, `candle-metal-kernels` 와 `objc2-metal`), `accelerate`(Apple CPU BLAS), `mkl`, `cuda`, Android 와 iOS 가속기는 확인하지 못함
- 다섯 플랫폼 빌드: C++ 나 cmake 가 필요 없는 Rust 의존(`gemm`, `rayon`, `safetensors`)이고 `candle-wasm-examples/whisper` 가 있어 브라우저 WASM 으로도 돈다, `tokenizers` 는 workspace 가 `default-features = false` 로 받고 `candle-core` 가 `fancy-regex`(순수 Rust)를 켜서 C 정규식(onig)은 들지 않는 것으로 읽힌다, `candle-metal-kernels` 에는 `build.rs` 가 없어(디렉터리 목록으로 확인) 빌드 때 Xcode 의 `metal` 컴파일러를 부르지 않는 것으로 추정하지만 확인하지 못함
- 순수 Rust: 기본 CPU 경로는 그렇다
- 장점: C++ 없이 Whisper 를 Apple GPU 로 돌릴 수 있는 후보라 다섯 플랫폼 빌드가 가장 단순할 것으로 추측한다(확인 전)
- 단점: Whisper 의 속도와 정확도 최적화가 whisper.cpp 만큼 다듬어졌는지 확인하지 못함, 열린 이슈가 많다
- 판정: 대안으로 보류(`whisper-rs` 가 모바일이나 CI 빌드에서 막힐 때) -> 5-9
### 5-3. `qwen-asr`
- 판: qwen-asr 0.11.4(CLI 는 별도 crate `qwen-asr-cli`)
- 마지막 갱신: crates.io 2026-11-12, 저장소(https://github.com/huanglizhuo/QwenASR) 2026-11-12 push, 별 66개, 열린 이슈 3개, 내려받은 수 2,419회(작고 새 프로젝트)
- 라이선스: MIT
- 모델: Qwen3-ASR 0.6B 와 1.7B, 오프라인과 streaming, 강제 정렬, `--language` 로 고정하거나 기본 자동 감지
- 가속기: CPU 전용이다(README 가 "GPU dispatch 없음" 이라 적었다), 손으로 짠 NEON, SME, Accelerate, AMX 커널, feature `blas`(기본, macOS 는 Accelerate, Linux 는 OpenBLAS), `vdsp`, `int8-encoder`, `int8-prefill`, 모바일은 feature `ios`(정적 라이브러리와 C-FFI, `cargo build --release --target aarch64-apple-ios --features ios`)와 `android`(JNI 공유 라이브러리, `cargo ndk -t arm64-v8a build --release --features android`)가 README 에 있다
- 다섯 플랫폼 빌드: 의존 crate 가 `libc` 하나고 cmake 나 C++ 가 필요 없다(`--no-default-features` 면 BLAS 링크도 없다), 기본 feature `blas` 는 Linux 에서 OpenBLAS 를 요구한다, README 의 빌드 안내는 macOS, Linux, iOS, Android 이고 Windows 는 적혀 있지 않다, 프로젝트 CI(`.github/workflows/ci.yml`)는 macOS 와 Ubuntu 만 돌리고 릴리스 바이너리도 aarch64-apple-darwin 과 x86_64-unknown-linux-gnu 둘뿐이라 Windows, Android, iOS 빌드는 프로젝트 CI 로 확인되지 않았다
- 순수 Rust: 그렇다
- 프로젝트가 밝힌 속도(우리가 잰 것이 아님): Apple M5 Pro 에서 0.6B 가 28.16초 음성을 추론 529ms 에 받아썼다(53배 실시간, 10번 가운데값), 이 노트북은 M1 이라 같은 수치를 기대할 수 없다
- 장점: Qwen3-ASR 를 받는 후보가 이것뿐이고 순수 Rust 에 모바일 빌드 안내가 있다
- 단점: 가속기(Apple GPU, 폰 GPU 와 NPU)를 쓰지 않는다(프로젝트 PD7 은 가속기를 쓴다), 작은 프로젝트라 유지 상태를 믿기 이르다, Windows 는 확인하지 못함
- 판정: 채택(순수 Rust 엔진, 잠정) -> 5-9
### 5-4. 그 밖에 찾았지만 이번에 평가하지 않은 것
- `sherpa-onnx` 2.0.1(k2-fsa, crates.io 2026-10-27, 내려받은 수 873,278회), `sherpa-rs` 0.6.8(2025-10-05), `ort` 2.0.0-rc.15(시험판, 2026-10-19), `transcribe-rs` 0.3.12(2026-10-02), 판과 갱신일만 조회했고 라이선스와 가속기와 플랫폼은 보지 않았다
### 5-9. 최종 방안
- 엔진 둘을 cargo feature 뒤에 구현한다: 가속기 엔진은 `whisper-rs`(feature `metal`), 순수 Rust 엔진은 `qwen-asr`, 근거와 상태는 `issue_decision.md` D8(결정자 worker, 잠정, 사용자 확인 필요 없음)
- 이유: 후보 모델(3-1 R3)이 Whisper 계열과 Qwen3-ASR 계열이고 Qwen3-ASR 를 받는 후보가 `qwen-asr` 뿐이며, Whisper 를 Apple GPU 로 돌리는 후보 가운데 `whisper-rs`(whisper.cpp)가 가장 널리 쓰이고 원본이 활발하다
- 기본 feature 에는 엔진을 넣지 않는다(2-3), `whisper-rs` 는 C++ 빌드라 feature 뒤에 두고 `qwen-asr` 도 Windows 빌드를 확인하기 전까지 기본에서 뺀다
- 갈림길: `whisper-rs` 가 Android, iOS 나 CI 의 C++ 빌드에서 막히면 Candle 의 Whisper 로 바꾼다
- 구현 전에 확인할 것(이번에 못 함): 두 crate 의 실제 빌드(이 노트북과 CI 다섯 플랫폼), 모델 파일 크기와 메모리, M1 에서 속도, 한국어 오류율은 #2 결과

## 6. 사용자 승인
- 해당 없음: 방향은 PD5, PD7 로 정해졌다, 시작 모델을 고르는 일은 프로젝트 PD9 에서 한다

## 7. 할 일과 검증
측정 순서는 아래와 같다. [한 모델의 측정이 15분을 넘으면 첫 5개로 다시 측정한다](issue_log.md#2026-12-15-0332-kst-전사-속도-측정의-시간-한도). 실제 사용한 개수를 남기고 같은 수의 표본을 사용한 결과끼리 비교한다.
- [x] 7-1. 조각 타입과 interface: skill `contract-spec` 을 읽고 `crates/seamone-core` 에 전사 조각 타입을, `crates/seamone-asr` 에 `Transcriber` interface 와 시험용 가짜 엔진을 만든다 / 검증: 가짜 엔진으로 interface 계약의 단위 시험
  - 결과: `crates/seamone-core/src/transcript.rs:7`(전사 조각 `TranscriptSegment`: `start_ms`, `end_ms`, `text`, `speaker`)와 `:21`(`new`, 화자 칸을 비운 조각), `crates/seamone-core/src/lib.rs` 의 `mod transcript;` 와 `pub use`, `crates/seamone-asr/src/lib.rs:33`(`Transcriber`, 계약은 doc comment 에 적었다), `:44`(`TranscribeError`: `ModelUnavailable`, `InvalidInput`, `Failed`), `:67`(`check_input`), `:86`(`audio_ms`), `crates/seamone-asr/src/fake.rs:12`(`FakeTranscriber`)
  - 지시한 계약: 입력과 출력 타입은 D1, D2, 오류 타입이 모델을 못 불러온 경우와 입력이 잘못된 경우를 가르는 것은 D4(입력 검사가 먼저), 언어 힌트가 없을 때는 엔진이 언어를 스스로 가리는 것이 D3, 한 번에 하나의 일만 하는 메서드 하나짜리 interface 로 두고 스트리밍 같은 스펙에 없는 쓰임은 넣지 않았다
  - 검증: `make test`(08:03, `CARGO_BUILD_JOBS=1 nice -n 10`, EXIT=0)가 `seamone-asr` 20개(interface 와 가짜 엔진 12개, 7-3 의 순수 함수 8개)와 `seamone-core` 6개(전사 조각 3개, 앞 이슈 3개)를 통과했다, 가짜 엔진 시험은 돌려받은 결과만 확인한다(호출 횟수를 기대값으로 걸지 않는다), `make lint`(08:02, EXIT=0, 경고 0건)
- [ ] 7-2. 엔진 고르기: 2-3 의 엔진 후보를 crates.io 와 저장소에서 조회해 5-9 에 견줘 적고 둘 이상을 cargo feature 뒤에 구현한다(가속기를 쓰는 것 하나, 순수 Rust 하나) / 검증: 엔진마다 한국어 음성 하나를 받아써 글이 나온다
  - 후보 셋(`whisper-rs`, Candle의 Whisper, `qwen-asr`)과 그 밖의 넷을 5절에서 비교했다. [데스크톱 Whisper small](../../crates/seamone-asr/src/whisper.rs)은 CPU에서 실행한다. 가속기와 순수 Rust 엔진 후보는 [잠정 선택 근거](issue_decision.md)의 D8을 따른다
  - 가속기 및 순수 Rust 경로를 구현하고, 두 엔진으로 같은 한국어 음성을 전사해 글과 원본 시각을 확인해야 한다
- [x] 7-3. [측정 CLI와 Make 대상](../../README.md#한국어-공개-음성으로-cpu-전사-속도-재기)을 추가했다. [오류율 평가 목록](../../model_eval/data/eval_ids.json)의 한국어 10개를 WAV로 준비해 감지 전후 모두 모의 전사기로 끝까지 실행했다. [입력 대조와 거절 시험](issue_log.md#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)
  - 측정 시간과 실시간 배수는 [순수 함수와 단위 시험 8개](../../crates/seamone-asr/src/speed.rs)를 사용한다. 준비 실행 제외, 표본 고정, 구간 변화와 모의 전사기 실패는 [측정 시험](../../crates/seamone-runtime/examples/benchmark/mod.rs)에서 확인한다
- [ ] 7-4. 측정: 모델 파일을 `.tmp/` 에 받아 작은 것부터 재고(CPU 만, Apple GPU), 한 모델이 끝나면 그 파일을 지운다 / 검증: 결과가 `.tmp/bench/` 에 남고 결과 문서로 옮겨진다
- [ ] 7-5. 결과 문서와 추천: 측정 조건(기기, 스레드 수, 양자화, 엔진 판), 모델마다 결과, 한계, #2 의 오류율과 합친 계층별 시작 모델 추천을 쓴다, 표를 쓰지 않고 목록으로 쓴다
- [ ] 7-6. `README.md` 2-2 의 받아쓰기 엔진 줄을 "있음" 으로 고치고 interface 와 조각 타입을 한 줄씩 적는다, 8절 수정 요약과 보고를 쓴다

### 7-7. GitHub 이슈에서 이어서 할 작업
- 게시본: [GitHub 이슈 #3](https://github.com/guny524/seamone/issues/3)

#### 목표와 범위
같은 한국어 음성으로 데스크톱 받아쓰기 엔진의 CPU·Apple GPU 속도를 비교하고, #2의 문자 오류율(CER)과 합쳐 시작 모델을 추천한다. 앱 연동은 #5에서 진행한다. 모바일 속도는 기기와 엔진이 준비된 뒤 측정한다.

- [x] 공통 `Transcriber` interface, 가짜 엔진과 실시간 배수 계산을 초안에 넣고 CI를 통과시킨다. [엔진 interface 초안 PR #8](https://github.com/guny524/seamone/pull/8), [CI](https://github.com/guny524/seamone/actions/runs/44428752393)
- [x] [공통 전사기와 앱 호출부](issue_log.md#2026-12-16-0016-kst-공통-전사기와-앱-호출부)를 대조했다. `develop`과 로컬 작업 사본 모두 앱은 녹음 ID를 보내고 저장한 조각 목록을 받는다. 로컬에서는 녹음을 구간별로 읽고 원본 시각으로 맞춘다. [녹음과 기기 안 받아쓰기, 빠른 검수·교정 화면 PR (#10)](https://github.com/guny524/seamone/pull/10)
- [ ] Whisper.cpp 계열과 순수 Rust 엔진을 Cargo feature 뒤에 연결한다. 같은 한국어 WAV를 두 엔진에 넣어 전사와 구간 시간이 반환되는지 확인한다
- [x] [고정한 한국어 음성 10개의 측정 명령](issue_log.md#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)에서 모의 전사기와 Whisper small CPU를 구분한다. 실시간 배수 계산과 모의 실행을 확인했다. 실제 모델 측정은 다음 항목에 둔다
- [ ] M1에서 같은 입력으로 CPU와 지원되는 Apple GPU의 속도를 잰다. 모델, 양자화 방식, 엔진 버전, 스레드 수, 음성 길이, 실행 시간과 실시간 배수를 기록한다. 가속기를 쓸 수 없는 조합은 이유를 적는다
- [ ] #2의 CER와 속도를 대조해 데스크톱 시작 모델과 근거를 적는다. 모바일 실측이 없는 조합과 #5의 검증용 Whisper small을 표시한다
  - 2026-12-10에는 화자별 입력으로 대화 전사 정확도를 대조했다. 다음은 Android·iPhone 후보별로 CPU 실행 증거와 가속기에 배치된 연산, 긴 녹음 측정 조건을 확인한다. [대화 입력 조건별 비교](issue_log.md#2026-12-10-0208-kst-두-사람이-대화한-음성에서의-모델-비교)
  - [ ] 한국어 회의에서 Cohere Transcribe 2.0 2B와 Qwen3-ASR 1.7B를 같은 음성으로 비교한다. 휴대폰에서는 Cohere Nano 450M과 Qwen 0.6B의 한국어 전사, 단어 시간 오차, 처리시간과 메모리를 대조한다. [Cohere 공개 결과와 실기기 조건](issue_log.md#cohere-transcribe-20의-한국어-전사와-휴대폰-실행)
  - Qwen 0.6B의 외부 CPU 실측과 Cohere Nano의 영어 고정 Android 파일을 확인했다. [휴대폰 측정과 변환판 기록](issue_log.md#2026-12-10-0308-kst-휴대폰-cpu-측정과-한국어-변환판)
  - [ ] 같은 한국어 음성에서 사람이 교정한 어절 시각과 두 모델의 시작·끝 오차를 비교한다. 정답 전사를 주는 시험과 앱이 직접 전사하는 시험에서 어절 누락을 따로 센다. [공개 수치와 서울 코퍼스 라벨 확인](issue_log.md#2026-12-10-0408-kst-한국어-전사와-재생-위치의-일치)
  - [x] [한국어 낭독의 이름과 수량 표기](issue_log.md#2026-12-15-0729-kst-한국어-낭독의-이름과-수량-표기)에서 한글 인명과 영문 이름을 구분하고 본문 수량과 괄호 안 수량을 나눠 채점했다. 19개 발화에서 다섯 모델을, 첫 19개를 포함한 56개에서 네 모델을 비교했다
  - [x] [한영 혼용 발화의 정답 대조](issue_log.md#2026-12-15-0822-kst-한영-혼용-발화의-정답-대조)에서 HiKE 시험 발화 1,121개의 전환 표시를 확인했다. 외래어 치환을 켜고 끈 두 조건에서 전체와 전환 위치의 오류율을 나눠 계산한다
  - [ ] HiKE 한영 혼용 시험에서 Cohere 2B·Nano, Qwen과 Whisper를 같은 조건으로 채점한다. 실제 회의의 이름·숫자는 의미와 화면 표기를 따로 비교한다. [모델별 공개 결과와 보관 전사 재점검](issue_log.md#2026-12-10-0508-kst-한영-혼용과-이름숫자-표기)
  - [x] [한국어 소음 녹음 쌍의 채점](issue_log.md#2026-12-15-0921-kst-한국어-소음-녹음-쌍의-채점)에서 발화와 장치가 일치하는 공통 쌍만 비교하고 모델마다 누락된 조건을 따로 셌다. 공개 라벨 예시와 합성 전사로 계산을 검증했다
  - [x] [지역별 표준어와 방언 발화 비교](issue_log.md#2026-12-15-1020-kst-지역별-표준어와-방언-발화-비교)에서 어절 표지와 실제 발화 원문을 대조했다. 공개 예시와 합성 전사로 장치별 화자 수와 글자 오류율, 표준어 대응문을 쓴 횟수를 검증했다
  - [x] [문장 일부의 방언 어절 변환](issue_log.md#2026-12-15-1028-kst-문장-일부의-방언-어절-변환)을 세고, 같은 비용으로 여러 위치에 대응하는 어절은 별도로 집계했다
  - [ ] 같은 한국어 발화의 음성 위주·소음 포함 녹음 쌍으로 Qwen, Cohere, Whisper의 오류율 변화를 잰다. 지역별 발음 시험에서는 표준어와 방언 어휘를 나누고 기기·화자·발화 수를 함께 기록한다. [한국어 측정 근거와 데이터 명세](issue_log.md#2026-12-10-0608-kst-소음과-한국어-발음에-따른-전사-오류)
  - [x] [긴 전사 경계의 글자 누락과 반복](issue_log.md#2026-12-15-1729-kst-긴-전사-경계의-글자-누락과-반복)을 구분하는 명령을 추가했다. 한국어 발화 207개와 영어 단어 69개에 한 글자씩 빼거나 반복한 모의 전사로 원본 위치와 판정을 확인했다
  - [x] [긴 녹음의 입력 범위와 원본 시각](issue_log.md#2026-12-15-1831-kst-긴-녹음의-실제-전사-입력과-원본-시각)을 기록해 채점기에 연결했다. Silero로 고른 음성의 입력 16개와 2시간 이상 합성 WAV의 모의 전사 경계 123곳을 확인했다
  - [ ] 2시간 이상 회의 한 건의 끝까지 전사하고 청크 경계의 누락·중복, 마지막 발화, 원본과 재생 위치의 차이를 같은 시간축으로 확인한다. 영어 공개 파일과 한국어 실기기 결과를 구별한다. [사용할 녹음과 현재 앱 제약](issue_log.md#2026-12-10-0708-kst-긴-회의의-전사와-원본-시간축)
  - [ ] 같은 학습 음성과 학생 모델을 사용해 사람 정답만 쓴 경우와 교사 전사를 추가한 경우를 비교한다. Qwen은 목표 10개 언어, Cohere와의 직접 비교는 공통 7개 언어에서 실시하고, 언어별 사람 정답 시험셋으로 채점한다. [공개 가중치와 학습 코드 확인](issue_log.md#2026-12-10-0808-kst-모바일-증류에-쓸-교사-모델과-학습-코드)
  - 한국어 품질의 외부 비교값은 MAI의 화자별 자연 대화 성적과 Soniox의 실시간 낭독 성적을 사용한다. 두 서비스의 한국어 직접 대결 및 현행 모델의 휴대폰 내 배포는 미확인이다. [평가 음성과 배포 근거](issue_log.md#2026-12-10-0908-kst-mai와-soniox의-한국어-성적과-휴대폰-배포)
  - [x] [한국어 낭독의 내용과 표기](issue_log.md#2026-12-15-0421-kst-한국어-낭독의-내용과-화면-표기-채점)를 같은 순서의 10개와 첫 5개에서 각각 채점했다. [저장 전사 비교 명령](../../model_eval/README.md#4-한국어-낭독의-내용과-화면-표기-채점)은 공개 정답과 길이가 다르거나 요청한 개수가 모자라면 멈춘다
  - [ ] 모바일 후보는 같은 한국어 회의 음성으로 내용 인식과 화면 표기를 각각 채점한다. 띄어쓰기와 문장부호까지 채점할 때는 정답의 편집 기준을 기록한다. [기존 27개 발화에서 채점 기준에 따라 바뀐 순위](issue_log.md#2026-12-10-1008-kst-한국어-띄어쓰기와-문장부호가-전사-순위에-미치는-영향)
  - [ ] 모바일 학생의 언어별 오류율을 Qwen 1.7B 및 0.6B와 비교한다. 러시아어·일본어·베트남어에서 소형화 차이를, 힌디어에서는 교사 자체의 오류를 따로 점검한다. [목표 10개 언어와 Cohere Nano 비교값](issue_log.md#2026-12-10-1108-kst-작은-모델로-바꿀-때-언어별-정확도-차이)
  - [ ] 같은 한국어 회의 파일을 같은 휴대폰에서 전사해 새 학생 모델과 Whisper Small의 글자 오류율, 처리 시간, 메모리를 함께 잰다. 기기와 변환 가중치 버전을 고정하고 SenseVoice Small도 한국어 속도 비교에 포함한다. [모델별 지원 언어와 공개 시험 조건](issue_log.md#2026-12-10-1208-kst-100250m급-모바일-전사-모델의-언어와-실기기-측정)
  - [x] [언어와 발화 감지 네 조건의 비교 명령](../../model_eval/README.md#9-한국어-발화-구간에서-언어-설정과-발화-감지-비교)을 검증했다. [앞선 소리만 바꾼 시험](issue_log.md#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지)에서 Silero가 같은 위치의 작은 ‘예’를 전부 제외하는 경우를 확인했다. 전사와 채점은 모의 결과로 시험했다
  - [ ] 실제 Whisper로 같은 한국어 회의 파일에서 자동 감지·한국어 지정과 발화 감지기 사용 여부를 조합해 비교한다. 무음에서 나온 전사와 실제 한국어 발화의 누락을 따로 센다. [공개 재집계와 연구 코드의 언어 설정](issue_log.md#2026-12-10-1408-kst-무음에서-생기는-전사와-언어-지정)
- [ ] `make lint`, `make test` 결과와 측정 재현 명령, 결과 문서, PR 링크를 이슈에 남긴다

#### 작업 위치와 선행 조건
`develop`의 `crates/seamone-asr/`에서 시작한다. #1의 앱 뼈대는 main에 병합됐고, #2의 오류율 결과는 `model_eval/results/`에 있다. 모델 파일과 샘플 원본은 Git에 추가하지 않는다.

### 7-8. 음성 입력과 모바일 학생을 검증하는 순서

- [x] Rust 데스크톱 전사 경로에 Silero를 연결하고 CAM++로 녹음 사이의 화자 거리를 구했다. Mac CPU에서 공개 음성·무음·20초 경계를 시험했다. [실행 결과와 남은 기기 시험](issue_log.md#2026-12-11-기기-내-발화-검출과-화자-비교)
- [x] [내장 Silero와 개발용 모델 선택 시험](issue_log.md#2026-12-14-1422-kst-내장-silero와-개발용-모델-선택-시험)에서 Whisper 옆에 파일이 없거나 정상 또는 손상된 파일이 있을 때 두 빌드의 선택을 확인했다. Mac에서 전사 라이브러리를 시험했다
- [x] 개발 빌드에서는 끊어진 `silero_vad.onnx` 링크를 오류로 처리한다. [실제 모델 시험](../../crates/seamone-asr/Makefile)에서 내장 빌드의 Clippy 검사도 실행한다
- [ ] [미합의] [내장 모델 검사의 적용 범위](issue_log.md#2026-12-14-1428-kst-내장-모델-검사의-적용-범위)를 보호 규칙 검토에 포함한다. 승인 후에는 내장 검사 명령을 유지한 경우와 `-D warnings`를 지운 경우를 대조한다
- [ ] GitHub Actions가 만든 Whisper 포함 설치본으로 Windows와 macOS에서 전사를 확인한다. Whisper 옆에 손상된 `silero_vad.onnx`가 있어도 내장 모델로 발화를 감지해야 한다. Windows에서는 임시 폴더 경로에 한글과 공백이 있는 경우도 확인한다
- [x] [20초 경계와 낮은 음량의 발화 시험](issue_log.md#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화)에서 Silero v5.1.2가 감지한 앞뒤 구간을 원본 시각 기준으로 합쳤다. 16 kHz mono의 무음과 합성 잡음, 짧은 한국어 발화, 경계와 파일 끝을 확인했다. 모의 전사기로 줄과 단어의 원본 시각을 대조했다
- [x] [60초 경계를 걸친 발화](issue_log.md#2026-12-15-0248-kst-60초-경계를-걸친-발화)가 Silero에서 한 구간으로 남는지 개발 빌드와 내장 빌드에서 확인했다
- [x] [기준 발화와 전사기로 넘길 구간을 대조한다](issue_log.md#2026-12-15-0124-kst-기준-발화에서-남은-샘플-측정). 500초 녹음에서 일부만 남거나 통째로 빠진 조각을 구분했고, 조용한 구간을 키웠을 때 기존 감지 결과가 줄어드는 사례도 확인했다
- [x] [작은 발화와 환경음을 구분한 비교](issue_log.md#2026-12-15-1227-kst-낮은-음량의-한국어-발화와-환경음-감지)에서 원본과 증폭본 감지 범위의 합집합을 검증했다. 발화 누락, 새로 들어온 잡음과 원본에서만 남은 부분을 따로 셌다
- [x] [긴 녹음에서 전사기에 들어가지 않은 발화와 글이 없는 발화](issue_log.md#2026-12-15-1920-kst-긴-녹음에서-빠진-발화와-전사-줄-구분)를 구분했다. 짧은 대답 9개가 든 녹음에서 실제 Silero로 측정한 입력 범위와 모의 전사 결과를 대조했다
- [x] [같은 녹음의 감지 전후 보고서 비교](issue_log.md#2026-12-15-2019-kst-같은-녹음에서-발화-감지-전후의-전사-입력-비교)에서 어느 발화에 글이 새로 나타나거나 사라졌는지 구분했다. 전사기에 넣지 않은 시간은 정답 구간 안팎으로 나누고, 겹친 시간은 한 번만 셌다. [입력 구간과 글 없음 판정이 모순된 보고서](issue_log.md#2026-12-15-2025-kst-입력-구간과-글-없음-판정이-모순된-보고서-거절)는 비교 전에 거절한다
- [x] [긴 녹음의 발화 감지 시간과 전사 시간](issue_log.md#2026-12-15-2123-kst-긴-녹음의-발화-감지-시간과-전사-시간)을 각각 재고 두 단계의 합을 원본 길이와 비교했다. 실제 Silero와 모의 전사기로 2시간 뒤의 짧은 대답까지 확인했다
- [x] [같은 정답으로 발화별 글자 누락을 비교한다](issue_log.md#2026-12-15-2222-kst-같은-정답으로-발화별-글자-누락-비교). 감지 전후로 입력 위치가 바뀌어도 짧은 대답과 전체 발화의 삭제 수, 글자 오류율, 채점에서 제외한 글자 수를 각각 확인했다
- [x] [정답 발화 밖의 전사와 무음 구간을 비교했다](issue_log.md#2026-12-15-2320-kst-정답-발화-밖의-전사와-무음-구간-비교). 말이 없다고 확인한 곳에 나온 전사와 아직 표시하지 않은 곳에 나온 전사를 구분하고 발화 글자 오류율이 그대로인 경우를 검증했다
- [x] [전사 시각을 입력에 맞출 때 줄어들거나 사라진 줄](issue_log.md#2026-12-16-0123-kst-입력-끝에서-잘리거나-제외된-전사-줄)을 센다. 전사 결과가 빈 구간에서 처음부터 줄이 없던 경우와 시각 처리로 모든 줄이 제외된 경우를 구분했다
- [x] [발화 감지 후 디코더에 실제로 넘긴 음성의 길이](issue_log.md#2026-12-16-0223-kst-긴-녹음에서-디코더에-실제로-전달한-음성)를 따로 센다. 입력이 짧아 호출하지 않은 구간과 호출했지만 전사 줄이 없던 구간을 구분했다. 호출 기록이 없는 예전 측정은 미측정으로 남긴다
- [x] [짧은 대답이 디코더에 전달됐는지 발화별로 대조한다](issue_log.md#2026-12-16-0317-kst-짧은-대답이-디코더까지-전달됐는지-발화별로-대조). 감지기가 선택하지 않은 부분, 입력이 짧아 호출 전에 빠진 부분, 디코더에 전달한 부분을 정답 시각에 맞춰 나눴다. 감지 전후 같은 대답에서 글이 빠졌을 때 호출 기록과 글자 채점을 함께 본다
- [x] [저장한 시각과 발화별 판정이 함께 가능한지 검사한다](issue_log.md#2026-12-16-0333-kst-저장한-전사-줄의-시각과-발화별-판정-대조). 정규화 후 한 줄만 남았는데 두 대답을 따로 채점하거나 한 줄이 두 발화에 걸쳤는데도 각자 채점한 보고서는 거절한다
- [x] [작은 소리를 키워 추가로 찾은 구간을 원본 음성으로 전사한다](issue_log.md#2026-12-16-0425-kst-원본과-증폭본에서-찾은-구간을-합쳐-전사하기). 앞선 소리와 녹음 안 위치가 달라질 때 모의 전사기에 들어가는 샘플 수와 말이 없는 시간의 증가분을 확인했다
- [x] [작은 소리를 키운 쪽만 감지 간격을 줄여 짧은 대답과 소음을 비교한다](issue_log.md#2026-12-16-0526-kst-두-번째-감지-간격에-따른-짧은-대답과-소음-비교). 8초마다 다시 감지하면 같은 대답이 위치에 따라 빠지는 일은 줄었지만, 시계 소리만으로 전사기를 추가로 호출했고 소음 속에서 새로 놓친 단어도 있었다
- [x] [두 감지 방식의 전사기 입력을 원본 시각으로 비교한다](issue_log.md#2026-12-16-0620-kst-두-발화-감지-방식의-디코더-입력-대조). 빠진 발화와 추가된 발화를 구분한다. 길이가 같아도 위치가 달라진 부분과 말이 없는 구간에서만 디코더를 호출한 횟수도 확인할 수 있다
- [ ] 같은 한국어 회의와 낮은 음량의 맞장구에서 VAD를 켜고 끈 Whisper에 들어간 초, 전체 처리시간과 글자 누락을 비교한다. 원본 시각으로 되돌린 줄과 단어를 실제 재생 화면과 대조한다
- [x] [화자 비교 입력과 겹말](issue_log.md#2026-12-14-1719-kst-화자-비교-입력과-겹말)에서 무음과 잘못된 형식을 비교 대상과 참조 양쪽에서 거절하고 정상 입력의 거리가 유지되는지 확인했다
- [x] [한 녹음의 발화별 화자 거리](issue_log.md#2026-12-14-1740-kst-한-녹음의-발화별-화자-거리)를 측정했다. 공개 음성을 합친 24초 녹음에서 발화 감지와 화자 비교가 같은 구간을 가리키는지, 짧은 구간 뒤의 발화가 남는지 대조했다
- [x] [한국어 낭독의 화자 비교와 겹말 대조 시험](issue_log.md#2026-12-15-0124-kst-다른-단어로-본-화자-거리와-겹말)에서 각 사람의 참조와 시험 단어를 분리했다. 겹말이 한 구간으로 합쳐지는 경우와 미등록 화자도 가장 가까운 후보를 갖는 경우를 확인했다
- [x] [한 마이크의 겹말과 화자별 전사 누락](issue_log.md#2026-12-15-1623-kst-한-마이크의-겹말과-화자별-전사-누락)에서 공개 단어 세 개를 합치고 전사를 미리 구성해 같은 화자의 줄 중첩, 다른 화자의 누락과 미확정을 구분했다
- [ ] 실제 회의에서 독립적으로 녹음한 참조 음성으로 같은 화자와 다른 화자, 미등록 화자, 짧은 발화, 동시 발화를 나눠 오귀속을 잰다. 거리 기준을 정하기 전에는 이름을 확정하지 않는다. Android와 iPhone에서 비행기 모드 CPU, 가속기 사용 연산, 최고 메모리, 발열을 따로 잰다
- [x] [FLEURS 연구용 한 표본을 만들거나 캐시에서 열 때](issue_log.md#2026-12-14-1726-kst-fleurs-연구용-표본의-길이와-정답) 목록과 별개로 디코딩한 음성이 0초 초과 12초 이하인지 검사한다. 잘못된 음성과 정답, 출처가 다른 캐시를 거절하는 회귀 시험을 추가했다
- [x] [학습 직전의 표본 출처 확인](issue_log.md#2026-12-14-1754-kst-학습-직전의-표본-출처-확인)에서 준비 과정을 건너뛰거나 파일을 옮겨도 FLEURS 출처와 버전이 어긋나면 모델을 읽기 전에 거절하는지 확인했다
- [ ] Qwen3-ASR 1.7B 교사가 만든 문장을 100~250M 학생의 어휘로 다시 토큰화해 CTC를 학습한다. 교사와 학생의 내부 벡터나 토큰 번호를 그대로 교환하지 않는다. 혼용 음성은 언어를 강제하지 않는다. 평가 음성이 섞인 배치와, 반복 글자 사이의 blank까지 넣기에 프레임이 부족한 표본을 학습 전에 거절한다
- [ ] 다섯 축에서 낭독(FLEURS, Common Voice, MLS), 억양과 소음(GigaSpeechBench, GigaSpeech2, Vimarsha), 혼용과 이름·숫자(ASCEND, MUCS, 자체 세트), 겹말(DAI-ASR-I18N, AMI, AliMeeting, AISHELL-4, 한국어 회의), 장문(Earnings-21/22, 30분 및 2시간 이상 회의)을 구분한다. 실제로 입수한 언어·채널·버전을 기록한다. 한국어 언어별 공개 점수로 단일 마이크 겹말 실측을 대신할 수 없다. 30분 연속 RTF 0.8은 실험 시작값으로 두고 제품 기준은 실기기 측정 뒤 정한다
- [ ] 작은 인코더 후보에서 창 크기를 고정한 대조군과 같은 창에 과거 요약 메모리를 추가한 모델을 비교한다. 현재 청크는 이전 메모리를 읽고 청크가 닫히면 다음 메모리를 쓴다. 미래 오디오를 바꿔도 이미 확정한 결과가 같은지, 녹음을 바꿀 때 상태가 초기화되는지 검증한다. 오래전 고유명사의 오류, 첫 결과 지연, RTF와 메모리를 함께 잰다. 채택 전 실험이다. [카카오의 청크와 attention 설계](https://tech.kakao.com/posts/851), [음성 인식용 Emformer](https://arxiv.org/abs/2010.10759), [비전용 register](https://arxiv.org/abs/2309.16588)

## 8. 수정 요약
### 8-1. 공통 전사 interface와 계산 함수
- `crates/seamone-core/src/transcript.rs`(새 파일): 전사 조각 `TranscriptSegment` 와 `new`, 단위 시험 3개
- `crates/seamone-core/src/lib.rs`(고침): `mod transcript;` 와 `pub use transcript::TranscriptSegment;` 를 더했다
- `crates/seamone-asr/Cargo.toml`(새 파일): 새 crate, 의존은 `seamone-core` 하나
- `crates/seamone-asr/src/lib.rs`(새 파일): `Transcriber`, `TranscribeError`, `check_input`, `audio_ms`, `SAMPLE_RATE_HZ`, interface 단위 시험 12개
- `crates/seamone-asr/src/fake.rs`(새 파일): 시험용 가짜 엔진 `FakeTranscriber`
- `crates/seamone-asr/src/speed.rs`(새 파일): 순수 함수 `audio_secs`, `realtime_factor`, `median` 과 단위 시험 8개
- `Cargo.toml`(고침): workspace 멤버에 `crates/seamone-asr`
- `Cargo.lock`(고침): 새 crate 한 묶음, 외부 crate 는 늘지 않았다

### 8-2. 한국어 공개 음성 측정 명령
- [긴 녹음 평가](../../model_eval/README.md#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)는 발화가 시작된 원본 위치부터 전사기가 요청한 구간을 기록한다. 정답 파일은 [채점기](../../model_eval/seamone_research/bench_boundaries.py)에서만 읽는다
- [전사기 선택](../../crates/seamone-runtime/examples/bench_asr.rs), [입력 검증](../../crates/seamone-runtime/examples/benchmark/corpus.rs), [반복 측정](../../crates/seamone-runtime/examples/benchmark/mod.rs)을 WAV 처리를 맡는 runtime 예제에 뒀다. macOS와 Linux의 최대 상주 메모리는 기존 잠금 파일에 있는 `nix`를 개발 의존성으로 사용해 읽는다
- [음성 도구의 Makefile](../../crates/seamone-asr/Makefile)이 실행과 검사를 맡는다. [Whisper 초기화](../../crates/seamone-asr/src/whisper.rs)는 측정용 feature에서만 명시한 스레드 수를 받고 자동 감지를 생략한다. 앱은 기존대로 4개 스레드를 사용하고 내장 또는 인접한 Silero를 찾는다

## 9. 지금 상태
- 공통 interface, 가짜 엔진과 속도 계산 커밋 `e763890`은 녹음·빠른 검수 병합을 통해 `develop`에 포함됐다
- [공개 음성의 전사 입력 비교](issue_log.md#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)는 로컬에서 마쳤다. 실제 엔진별 속도와 글자 오류율, 가속기 지원, 회의 발화 누락과 시작 모델 추천은 7-7절과 7-8절에 남아 있다

### 9-1. 다국어 교사와 휴대폰 학생 모델 비교

Qwen3-ASR 1.7B를 목표 10개 언어의 증류 교사로 사용한다. 휴대폰에 넣을 100~250M급 학생은 자체 학습 대상이다. 이미 실행 가능한 Whisper Small 244M과 Qwen 0.6B를 같은 기기에서 비교하고, Cohere Transcribe 2 Nano 450M은 지원 언어가 겹치는 7개에서 함께 평가한다. Cohere Transcribe 2 2B는 같은 7개 언어의 교사 후보로 비교한다. 현재 데스크톱 전사 경로에는 Whisper Small을 사용한다. [교사와 학생의 학습 방식](issue_log.md#2026-12-10-0808-kst-모바일-증류에-쓸-교사-모델과-학습-코드) / [휴대폰에서 확인된 측정](issue_log.md#2026-12-10-0308-kst-휴대폰-cpu-측정과-한국어-변환판)

1. 언어별 기본기. FLEURS에서 한국어·영어·표준중국어·일본어·스페인어·러시아어·베트남어·힌디어·인도네시아어·독일어를 각각 채점한다. Seamone의 FLEURS·Zeroth-Korean 공통 한국어 64개에서는 Qwen 1.7B의 글자 오류율이 4.19%, Whisper Small이 7.47%였다. Cohere가 같은 조건으로 비교한 한국어 FLEURS에서는 2B가 2.28%, Nano와 Qwen 1.7B가 각각 2.67%였다. 두 시험은 표본과 채점 방법이 다르다. [Seamone 공통 표본](issue_log.md#2026-12-10-다국어-전사-모델-비교의-첫-점검) / [Cohere의 비교 범위](issue_log.md#cohere-transcribe-20의-한국어-전사와-휴대폰-실행)
2. 소음과 억양. 한국어 전화 음성에서 Qwen 1.7B와 0.6B의 글자 오류율은 각각 16.12%, 21.18%였다. AI Hub 소음 환경 자료에서는 같은 발화의 음성 위주 녹음과 소음이 포함된 녹음을 짝지어 비교한다. 제주어와 제주 화자의 표준어는 따로 집계한다. [한국어 전화·방언·소음 측정 조건](issue_log.md#2026-12-10-0608-kst-소음과-한국어-발음에-따른-전사-오류)
3. 언어 혼용과 이름·숫자. 한국어 회의 4건에서 Qwen 1.7B는 Whisper large-v3-turbo보다 전체 글자 오류가 적었지만 영어 용어 재현율은 71.6%로 Whisper의 87.4%보다 낮았다. HiKE 한영 혼용과 한국어 회의에서 이름 철자, 숫자의 값과 단위, 언어 전환 지점의 누락을 함께 센다. [같은 회의에서의 용어 재현율과 HiKE 자료](issue_log.md#2026-12-10-0508-kst-한영-혼용과-이름숫자-표기)
4. 화자가 겹치는 회의. DAIS-2 전체 한국어 대화에서 화자별 마이크를 따로 전사한 글자 오류율은 MAI-Transcribe-2.5가 2.75%, Qwen 1.7B가 8.75%, Whisper large-v3가 19.45%였다. 한 마이크에서 두 사람이 동시에 말한 구간은 별도 입력이다. 사람이 양쪽 발화를 확인한 한국어 회의에서 [두 화자에게 빠진 시간과 글자 오류율](../../model_eval/README.md#10-한-마이크로-녹음한-겹말에서-빠진-전사-찾기)을 각각 잰다. [채널별 성적과 단일 마이크 시험의 차이](issue_log.md#2026-12-10-0208-kst-두-사람이-대화한-음성에서의-모델-비교) / [MAI와 Soniox의 평가 조건](issue_log.md#2026-12-10-0908-kst-mai와-soniox의-한국어-성적과-휴대폰-배포)
5. 긴 회의. 외부 M3 시험의 한국어 회의는 한 건당 66~90분이었다. Earnings-22에는 2시간이 넘는 영어 녹음이 있다. 한국어 2시간 이상 회의에서는 처음과 끝의 글자 오류, [입력 경계의 누락과 반복](../../model_eval/README.md#11-긴-녹음에서-전사-구간을-이을-때-빠지거나-반복된-글-찾기), 단어 재생 시각, 말이 없는 구간에 붙은 전사를 확인한다. [첫 전사 작업의 긴 회의 시험](../0005-2026_11_19-record_transcribe_edit/issue_board.md#7-8-긴-회의와-화자별-겹말-검수)에서 로컬 작업 사본의 원본 시간축을 검증했다. 실제 회의에서 Whisper의 오류율과 구간 경계의 누락은 미측정이다. [장시간 공개 녹음과 기존 앱 제약](issue_log.md#2026-12-10-0708-kst-긴-회의의-전사와-원본-시간축) / [무음과 실제 발화의 채점](issue_log.md#2026-12-10-1408-kst-무음에서-생기는-전사와-언어-지정)

배포 모델 선정에는 Android와 iPhone에서 같은 한국어 회의와 정답을 쓴 결과가 필요하다. 오프라인 CPU 전사를 먼저 확인하고, 가속기 경로는 실제로 실행한 연산, 처리시간을 음성 길이로 나눈 비율, 최대 메모리와 발열을 기록한다. 전사 정확도와 스펙토그램에서 들리는 단어의 시각 오차도 **같은 변환 파일**로 잰다. 휴대폰 내 학습 가능성은 어댑터 학습을 별도로 실행해야 확인할 수 있다. [한국어 단어 시간의 측정 기준](issue_log.md#2026-12-10-0408-kst-한국어-전사와-재생-위치의-일치) / [모바일 모델과 배포 파일](issue_log.md#2026-12-10-1208-kst-100250m급-모바일-전사-모델의-언어와-실기기-측정)

## 10. Closing
### 10-1. 검토
- TODO
### 10-2. 커밋 직전 증거 대조
- TODO
### 10-3. merge 직전 재확인
- TODO
### 10-4. 사람 시험
- 해당 없음: 측정과 시험은 명령으로 확인한다
### 10-5. 자원
- [12월 10일 다국어 비교와 한국어 재채점](irreplaceable_evidence/asr-20261210/)에는 외부 발표 수치와 로컬 재채점 결과가 함께 있다. [재채점 입력 해시](irreplaceable_evidence/asr-20261210/normalization-1008.json)를 [출발 모델의 전사 파일](../_done_0002-2026_11_19-start_model_cer/irreplaceable_evidence/hyp/)과 대조한다
- [당시 재채점 코드](irreplaceable_evidence/asr-20261210/rescore.patch)를 다시 실행하려면 저장소 루트에서 패치를 적용하고, 같은 폴더에 `first-check.json`을 복사한다. 전사 파일을 폴더 구조 그대로 `.tmp/worktree-evidence/2-start-model-cer/research/hyp/`에 복사한다. 새 `normalization-1008.json`은 임시 폴더에서 보관본과 비교한다
- [발화 감지와 소음 시험](irreplaceable_evidence/speech-frontend/)에서 모의 전사기로 잰 입력 길이와 발화 경계는 인식률 점수에 포함하지 않는다. [측정 조건과 해석](issue_log.md)을 함께 본다
- 공통 interface 작업 사본과 로컬 브랜치를 정리했다. 실제 엔진과 측정은 `develop`에서 시작한다
### 10-6. 이슈 마무리 코멘트
- 상태: TODO
### 10-7. 끝내기 승인
- TODO
### 10-8. 커밋과 merge
- TODO

## 11. 참고
- whisper.cpp https://github.com/ggml-org/whisper.cpp, CPU SIMD 와 Apple GPU 를 쓰는 Whisper 엔진
- Candle https://github.com/huggingface/candle, Rust 로 짠 ML 엔진과 Whisper 구현
- `qwen-asr` crate https://lib.rs/crates/qwen-asr, 순수 Rust 로 짠 Qwen3-ASR CPU 엔진
