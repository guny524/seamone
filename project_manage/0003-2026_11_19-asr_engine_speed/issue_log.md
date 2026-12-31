# 이슈 log
(형식은 `project-issue-conductor` skill 의 `references/record-format.md` 7절, 시각 순으로 쌓고 지우지 않는다)

## 2026-11-19 08:20 worker(app, Sonnet 5.5 max) 보고
- 시작 지시는 이슈 폴더 `.tmp/start-1.md`(메인 08:00, 시간 한도 08:35, 무거운 일 없이), 보고 원문은 `.tmp/report-1.md`(git 에서 빠지는 임시 파일이라 요점을 아래에 남긴다), 파일은 앱 뼈대 worktree(`/Users/min-jo/orca/workspaces/seamone/1-app-skeleton-ci`)에 stage 하지 않고 뒀다
- 한 일: 7-1 전체(전사 조각 `TranscriptSegment`, `Transcriber` interface 와 오류 타입, 입력 검사, 시험용 가짜 엔진), 7-2 의 조사만(엔진 후보 셋과 그 밖의 넷을 조회해 board 5절에 견줌), 7-3 의 순수 함수만(실시간 배수, 가운데값, 음성 길이)
- 직접 확인한 것: `make lint`(08:02, `CARGO_BUILD_JOBS=1 nice -n 10`, EXIT=0, 경고 0건)와 `make test`(08:03, EXIT=0, `seamone-asr` 20개와 `seamone-core` 6개, 앞 이슈 시험 포함 모두 통과), 새 crate 는 외부 crate 를 늘리지 않았고(`Cargo.lock` 에 새 crate 한 묶음), 엔진 후보의 판, 갱신일, 라이선스, feature, 빌드 의존성은 crates.io API, GitHub API, Codeberg API, README 로 조회했다
- 못 한 것: 엔진 구현과 모델 내려받기, C++ 빌드, 측정 CLI 와 `make bench-asr`, 한국어 음성 꺼내기(#2 의 표본 필요), CI 확인(push 전), 엔진 후보를 실제로 빌드해 보는 일
- 결정: board 와 `issue_decision.md` D1 ~ D8, 엔진은 잠정으로 가속기 `whisper-rs`(Metal)와 순수 Rust `qwen-asr`(D8), Candle 의 Whisper 는 `whisper-rs` 가 막힐 때의 대안
- 엔진 후보 견줌 요약: `whisper-rs` 0.16.0(Unlicense, 갱신 2026-03, 묶은 whisper.cpp v1.8.3 대 원본 v1.9.5, Metal 이 feature, cmake 와 libclang 과 C++ 필요, Android 와 iOS 는 래퍼가 시험하지 않음), Candle 0.11.1(MIT OR Apache-2.0, 갱신 2026-10-31, Whisper 구현과 Metal feature, 순수 Rust 로 읽힘), `qwen-asr` 0.11.4(MIT, 갱신 2026-11-12, Qwen3-ASR 전용, CPU 전용, 의존이 `libc` 하나, iOS 와 Android 빌드 안내 있음, Windows 는 프로젝트 CI 에 없음, 작은 프로젝트)
- 다음에 할 일: (1) `whisper-rs` 를 feature 뒤에 넣어 이 노트북과 CI 에서 빌드되는지부터 본다, (2) `qwen-asr` 를 같은 방식으로, (3) 측정 CLI 와 `make bench-asr`, (4) #2 의 한국어 음성 10개가 오면 측정

## 2026-12-10 다국어 전사 모델 비교의 첫 점검

- develop 기준 커밋은 `18ce70f`다. 기기별 속도 비교는 열린 이슈다. [받아쓰기 엔진과 기기별 속도 측정 (#3)](https://github.com/guny524/seamone/issues/3)
- 보존해 둔 모델별 전사 JSONL에서 네 모델이 모두 처리한 FLEURS 한국어 56개, Zeroth-Korean 8개의 ID와 정답 원문이 일치하는지 확인하고 글자 편집 거리를 다시 계산했다. 정답 3,052글자에서 Qwen3-ASR 1.7B가 128개(4.19%), Whisper large-v3-turbo가 166개(5.44%), Small이 228개(7.47%), Base가 424개(13.89%) 틀렸다. Qwen과 Small을 발화별로 비교하면 Qwen의 오류가 적은 경우가 41개, 같은 경우가 18개, 많은 경우가 5개였다
- 다음 점검에서는 낭독 이외의 네 평가 축에서 공개 결과가 어떤 언어·채널·평가 조건에 해당하는지 출처를 확인하고, 직접 측정해야 할 항목을 추린다. 이번 재채점에는 모델을 새로 실행하지 않았다. 휴대폰 처리 속도와 메모리는 미측정이다

## 2026-12-10 02:08 KST 두 사람이 대화한 음성에서의 모델 비교

- David AI의 DAIS-2에서 두 사람의 마이크를 따로 전사한 한국어 글자 오류율(CER)을 대조했다. 전체 평가에서는 Qwen3-ASR 1.7B 8.75%, Whisper large-v3 19.45%였고, 접근 신청이 가능한 공개분만 고르면 각각 13.01%, 18.85%였다. 두 모델은 전체와 공개분 각각에서 목표 10개 언어 모두 Qwen 쪽의 오류율이 낮았다. 앞서 로컬에서 재채점한 Whisper Small과 이번 large-v3는 다른 모델이다. [DAIS-2 원본 성적표의 Dataset, Audio input 선택](https://research.withdavid.ai/blog/dais)
- 두 사람의 음성을 한 채널로 합치고 화자 배정까지 채점한 한국어 cpCER는 공개분에서 MAI-Transcribe-2.5가 3.52%였다. Qwen3-ASR 1.7B와 Whisper large-v3에는 해당 결과가 없다. 두 채널을 합친 자료도 방 안의 마이크 하나로 녹음할 때의 거리·잔향을 재현하지 않는다. 한국어 회의 비교에는 같은 단일 마이크 입력에서의 전사 누락과, 동일한 화자 분리기를 붙였을 때의 화자별 오류를 따로 측정할 필요가 있다. [DAIS-2 지표 정의](https://research.withdavid.ai/blog/dais)
- 공개분 자료는 사람 전사와 화자별 채널을 포함하고, 신청 승인이 필요하며 학습에 쓸 수 없다. 국내 실제 회의 음성 후보인 AI Hub 자료는 WAV와 JSON을 제공하지만 이번에는 같은 시간대에 겹쳐 말하는 두 사람의 정답이 모두 있는지까지 확인하지 않았다. [DAIS-2 배포 조건](https://huggingface.co/datasets/davidai-labs/DAI-ASR-I18N) / [AI Hub 주요 영역별 회의 음성인식 데이터](https://aihub.or.kr/aihubdata/data/view.do?currMenu=115&dataSetSn=464&topMenu=100)

### Cohere Transcribe 2.0의 한국어 전사와 휴대폰 실행

- Cohere가 같은 방식으로 채점한 FLEURS 한국어 낭독의 문자 오류율은 Transcribe 2.0 2B 2.28%, Nano 450M 2.67%, Qwen3-ASR 1.7B 2.67%, Qwen3-ASR 0.6B 3.28%, Whisper large-v3 2.69%다. Seamone 목표와 Cohere 공식 지원이 겹치는 한국어·영어·중국어·일본어·스페인어·베트남어·독일어 7개에서 2B가 Qwen 1.7B보다 낮았다. 러시아어·힌디어·인도네시아어는 Qwen의 지원 목록에 있다. DAIS-2에는 Cohere 두 모델이 등재돼 있지 않아 한국어 자연대화에서 같은 비교를 할 수 없다. [Cohere 언어별 원본 성적표](https://huggingface.co/CohereLabs/cohere-transcribe-2.0#results) / [Qwen 지원 언어](https://github.com/QwenLM/Qwen3-ASR#released-models-description-and-download) / [DAIS-2 참가 모델](https://research.withdavid.ai/blog/dais)
- 외부 평가자가 M1 Max에서 같은 한국어 발화 208개를 전사했을 때 8비트 Nano의 CER는 4.24%, 8비트 Qwen 0.6B는 6.11%였다. 휴대폰 추론은 영어 전용 LiteRT 변환판으로 Pixel 11 Pro CPU에서 영어 3개 클립을 전사한 기록, 4비트 변환판으로 iPhone Safari에서 전사한 기록이 있다. 이들 기록으로 한국어 장시간 회의나 모바일 학습 성능을 정할 수 없다. [같은 음성으로 비교한 8비트 모델](https://huggingface.co/orangepark/cohere-transcribe-2.0-nano-mlx-8bit) / [Android CPU 시험](https://huggingface.co/litert-community/cohere-transcribe-2.0-nano) / [iPhone 직접 실행 기록](https://feeds.simonwillison.net/2026/Dec/8/earshot/)

## 2026-12-10 03:08 KST 휴대폰 CPU 측정과 한국어 변환판

- TranscribePsy 연구진은 MLS의 유럽 언어 낭독 160개(각 10~20초)를 같은 휴대폰 CPU 6스레드에서 8비트 Qwen3-ASR 0.6B와 Whisper Small로 전사했다. 모델 로드 시간을 뺀 처리시간을 음성 길이로 나눈 평균 비율은 Qwen / Whisper 순서로 Galaxy S26 Ultra 0.231 / 0.193, Pixel 9 0.729 / 0.598, iPhone 17 Pro Max 0.388 / 0.336이었다. 별도 10.06초 입력의 iPhone 최대 메모리는 1,180 / 738 MiB였다. 한국어 장시간 회의의 발열, 배터리, 인식률은 이 수치로 판단할 수 없다. [TranscribePsy 논문, 실험 조건과 기기별 결과 표 7](https://arxiv.org/html/2612.01891v1#S4.T7)
- Qwen의 LiteRT 배포본에는 CPU·GPU용 번들과 Snapdragon·Dimensity 칩별 NPU+CPU 파일이 따로 있다. 어떤 연산이 실제 NPU를 사용했는지는 기기별 실행 기록을 확인해야 한다. [Qwen LiteRT 파일 목록과 제한](https://huggingface.co/litert-community/Qwen3-ASR-0.6B)
- Cohere Nano의 Pixel 11 Pro CPU 실행에 쓰인 451 MB LiteRT 파일은 변환할 때 영어를 지정했다. 한국어에는 한국어로 내보낸 파일이 필요하고 고정된 변환기 소스에 언어 옵션이 있다. iOS의 OpenCaptions가 보고한 Nano 17.9배는 iPhone 앱 코드를 Mac Neural Engine에서 돌린 값이다. 위 Qwen 휴대폰 측정과 직접 비교할 수 없다. [Android 모델 카드](https://huggingface.co/litert-community/cohere-transcribe-2.0-nano) / [언어 지정 코드](https://github.com/john-rocky/hf-to-litertlm/blob/3c4dc07bd240fc003ab346ead7dfa27185c8484c/asr/export_cohere_asr_v2.py#L466) / [OpenCaptions 측정 환경](https://docs.opencaptions.app/project/speech-model-benchmarks/#on-the-phone)

## 2026-12-10 04:08 KST 한국어 전사와 재생 위치의 일치

- Cohere Transcribe 2.0 Nano는 전사에 사용한 인코더에서 단어 시각도 계산한다. Transformers는 10 ms 단위, vLLM은 80 ms 단위로 출력한다. 개발사가 단어 시각을 평가한 언어는 영어, 프랑스어, 네덜란드어다. 한국어에서 두 경로의 실제 오차와 휴대폰 변환판의 정렬 출력 지원 여부는 미측정이다. [Cohere 모델 카드의 단어 시각과 평가 범위](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano#limitations)
- Qwen3-ASR에서는 음성과 전사문을 별도 Qwen3-ForcedAligner-0.6B에 넣는다. 한국어의 예측 시각과 자동 기준 시각 사이 평균 절대 차이는 원본 37.2 ms, 여러 발화를 이어 붙인 300초 음성 42.2 ms다. 사람 기준 한국어 단독 결과는 표에 없다. Seamone이 목표로 하는 언어 중 한국어 등 7개는 이 정렬기가 지원하지만 힌디어, 인도네시아어, 베트남어는 전사만 지원한다. [Qwen 논문 표 9](https://arxiv.org/html/2601.21337v1#S4.T9) / [전사와 정렬 모델별 지원 언어](https://github.com/QwenLM/Qwen3-ASR#released-models-description-and-download)
- 서울 자연발화 코퍼스는 사람이 교정한 한국어 어절 경계를 제공한다. 공개 라벨 파일의 첫 TextGrid에서 613.76초 분량의 철자 어절 층(`pWord.ortho.`)과 시간 구간을 확인했다. 배포 조건은 CC BY-NC 2.0이다. [서울 코퍼스 자료와 이용 조건](https://www.openslr.org/113/) / [수동 교정 과정](https://mfa-models.readthedocs.io/en/latest/benchmarks/korean_alignments.html)
- 후속 실측은 두 번 나눈다. 같은 정답 전사와 같은 음성으로 어절 시작과 끝의 절대 오차 중앙값과 95백분위수를 각각 잰다. 이어 각 모델이 직접 전사한 결과에서 정답 어절 중 글과 시각이 모두 대응되는 비율, 누락·삽입 수, 청크 경계 직후 오차를 기록한다. 구두점과 공백을 포함한 표시 원문은 보존하고, 유효한 구간이 없는 줄은 따로 센다. 현재 앱도 Whisper가 준 구간이 유효할 때 해당 글을 시간에 맞춰 강조한다. [정렬 유효성 검사](../../crates/seamone-core/src/transcript.rs) / [검수 시간축](../../app/ui/src/timeline.rs)

## 2026-12-10 05:08 KST 한영 혼용과 이름·숫자 표기

- Cohere 발표의 SwitchLingua 시험에서 사람 발화로 영어와 8개 언어가 섞인 음성을 전사했을 때 단어 오류율(WER)은 Transcribe 2.0 2B 7.05%, Nano 14.91%, Qwen3-ASR 1.7B 18.57%, Whisper large-v3 36.63%였다. 이 성적표는 언어쌍을 합친 값이다. 한국어와 영어만 섞이는 회의에서는 HiKE의 시험용 발화 1,121개(단어 단위 전환 457개, 구 단위 607개, 문장 단위 57개)로 비교할 수 있다. HiKE는 문장 전체를 한글 글자와 영어 단어 단위로 채점한 혼합 오류율(MER)과 언어 전환 지점의 오류율(PIER)을 제공한다. 평가자가 녹음 대본을 읽은 음성이므로 실제 회의 결과도 함께 봐야 한다. [Cohere 발표 그림 9](https://cohere.com/blog/transcribe-2) / [HiKE 논문](https://aclanthology.org/2026.findings-eacl.33/) / [공개 시험 데이터](https://huggingface.co/datasets/thetaone-ai/HiKE)
- 한 외부 평가의 HiKE MER / PIER는 Qwen3-ASR 1.7B 23.26% / 35.59%, Whisper large-v3 34.44% / 48.07%였다. 같은 표의 한국어 강의 등에 추가 학습한 모델은 모체 Qwen의 MER 23.26%에서 53.92%로 악화됐다. 제작자는 학습 전사에 영어 용어를 한글로 적는 관례가 있었음을 보고했다. 다른 변경도 함께 적용했으므로 표기 관례 하나의 효과로 단정할 수 없다. 한국어 HiKE에서 Cohere 두 모델까지 포함한 같은 조건의 직접 비교는 확인하지 못했다. [Singlate 제작자의 HiKE 평가와 학습 조건](https://huggingface.co/Singlate/Singlate-ASR-Korean-LongDistance-1.7B#public-benchmarks)
- 회의에서는 모델 순위가 지표에 따라 달라졌다. Tractus 제작자가 한국어로 언어를 지정하고 M3에서 비교한 한국어 회의 4건(5.2시간)에서 8비트 Qwen 1.7B와 Whisper large-v3-turbo의 글자 오류율은 각각 9.49%, 14.92%였고 정답에 등장한 영어 용어를 출력에서도 찾은 비율은 각각 71.6%, 87.4%였다. [측정 조건과 용어 재현율 정의](https://huggingface.co/voyagar/BuzzASR-korean-mlx-8bit#evaluation)
- Seamone 보관 전사에서 네 모델이 모두 처리한 한국어 64개를 발화 ID와 정답 원문으로 맞췄다. 정답에 아라비아 숫자가 있는 14개에서 숫자열을 순서와 개수까지 그대로 쓴 발화는 Qwen 1.7B 11개, Whisper large-v3-turbo 8개, Small 12개, Base 9개였다. 영문자가 있는 10개에서 영문자열 목록이 일치한 발화는 각각 3개, 2개, 2개, 1개였다. 해당 발화는 모두 FLEURS에 속한다. 집계 전에 유니코드 표기와 대소문자, 숫자의 천 단위 쉼표를 맞췄고, 단위와 숫자의 실제 의미는 채점하지 않았다. 영문자에는 측정 단위 등도 있어 이 수치를 고유명사 정확도로 해석할 수 없다. 예를 들어 정답 ‘400년’, ‘1100년’을 Qwen과 Turbo가 모두 ‘사백 년’, ‘천백 년’으로 적어 값은 맞고 표기 일치는 실패했다. 반면 두 모델 모두 제품명의 ‘Eee PC’를 ‘EPC’로 적었다. Cohere의 같은 발화 출력은 없어 이 집계에서 제외했다. [저장된 전사의 출처와 한국어 공통 표본](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/research/results/2026_11_19_start_model_cer.md)
- 다음 비교에서는 확인된 지칭 대상과 값·단위의 일치, 사용자가 화면에서 보는 영문 철자와 숫자 표기를 각각 채점한다. 예를 들어 ‘오만 원’과 ‘50,000원’은 값이 같고, ‘5,000원’은 다르다. 이름과 숫자는 누락과 잘못 덧붙인 항목도 센다. 한국어 회의의 표기형과 발음형을 함께 둔 전사에서 숫자가 포함된 207쌍을 조사한 선례가 있다. [한국어 회의 180건의 전사 표기 연구](https://www.mdpi.com/2076-3417/16/23/12127)

## 2026-12-10 06:08 KST 소음과 한국어 발음에 따른 전사 오류

- Cohere의 영어 원거리 대화 시험(CHiME-6)에서 단어 오류율은 Transcribe 2.0 2B 13.26%, Qwen3-ASR 1.7B 14.67%, Cohere Nano 14.92%, Qwen 0.6B 15.37%, Whisper large-v3 20.29%였다. 가정에서 여러 사람이 대화한 녹음이다. 한국어 휴대폰 마이크 입력에서의 순위는 미측정이다. [Cohere 원거리 비교 그림 6·10](https://cohere.com/blog/transcribe-2)
- 한국음향학회지 연구진은 같은 발화를 16 kHz로 맞추고 한국어 지정, 탐욕 디코딩, 최대 512토큰으로 Qwen 두 모델을 비교했다. 전체 평가셋에서 공백을 제외한 글자 오류율은 1.7B / 0.6B 순서로 회의 11.51% / 13.53%(16,113개 발화), 비원어민 한국어 8.31% / 10.49%, 저음질 전화 16.12% / 21.18%였다. 회의와 전화는 서로 다른 발화 집합이므로 같은 발화에서 녹음 품질만 바뀐 결과로 해석할 수 없다. [다중 한국어 코퍼스 연구 표 1·4](https://www.jask.or.kr/articles/xml/wJay/)
- Singlate 제작자가 Qwen 1.7B와 한국어·영어에 추가 학습한 모델을 같은 한국어 소음 녹음에서 비교했다. 카페·식당의 글자 오류율은 28.19%에서 22.48%로 5.71%p 낮아졌으나 소음원 둘 이상이 섞인 경우 24.90%에서 26.78%로 1.88%p 높아졌다. 지하철·버스·기차 내부도 악화됐으나 19개 발화뿐이다. 배포 여부를 판단할 때 환경별 발화 수와 오차를 함께 보는 이유다. [제작자가 공개한 환경별 원표](https://huggingface.co/Singlate/Singlate-ASR-Korean-LongDistance-1.7B/blob/4f7a9b433a2f14c898f6c89af83a3103db9c8e9b/README.md)
- 지역 발음과 방언 어휘는 평가 조건이 다르다. ThakiCloud가 공개한 깨끗한 단일 채널 녹음에서 기본 Qwen 1.7B의 글자 오류율은 제주 화자가 표준어를 쓴 166개 발화에서 24.15%, 제주어 표현을 쓴 134개에서 39.07%였다. 두 집합은 문장이 다르고 시험 화자의 연령·성별도 편중돼 있다. 소음 속 지역별 성능은 별도 측정이 필요하다. [제주 하위집단과 측정 범위](https://www.thakicloud.com/tech-blog/en/llmops/thaki-asr-ko-dialects-v1-release/)
- 한국어 소음 비교에는 AI Hub의 ‘소음 환경 음성인식 데이터’가 음성 위주 파일(`*_SD.wav`), 주변 소음이 섞인 파일(`*_SN.wav`), 전사와 녹음 장치 정보를 제공한다. 데이터 명세까지 확인했다. 실측 때 같은 녹음 ID·발화 시각·전사를 짝지어 휴대폰과 녹음장치를 나눈 뒤 각 모델의 두 입력 간 오류율 차이를 계산한다. 쌍이 빠지면 제외 수를 남기고, 같은 화자·세션을 학습용과 평가용에 나누어 넣지 않는다. [AI Hub 파일 구성과 라벨 명세](https://www.aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=568&topMenu=100)

## 2026-12-10 07:08 KST 긴 회의의 전사와 원본 시간축

- 외부 프로젝트 Tractus가 한국어 다자 회의 4건(한 건당 66~90분, 총 5.2시간)을 M3 16GB에서 비교했다. 무음에서 최대 30초로 나눠 전사했을 때 글자 오류율은 Qwen3-ASR 1.7B 9.49%, Qwen 0.6B 11.47%, Whisper large-v3-turbo 14.92%였다. 1.7B의 최대 구간을 15초, 30초, 60초로 바꾼 결과는 각각 9.69%, 9.49%, 9.39%였다. 한 분야 회의 네 건으로, 각 경계의 누락·반복이나 2시간 뒤 재생 오차는 보고하지 않았다. [Tractus 한국어 회의 측정 보고](https://github.com/sjoon21/Tractus/blob/fb3eed2bc0bc1edd8368f3f35696598554937d97/docs/benchmark.md)
- Cohere가 영어 장시간 자료 6종에서 발표한 평균 단어 오류율은 Transcribe 2.0 2B 7.77%, Nano 8.20%, Qwen3-ASR 1.7B 8.68%, Whisper large-v3 10.89%다. 이 수치는 한국어 회의에서 얻은 글자 오류율과 직접 비교할 수 없다. [영어 자료와 산식](https://cohere.com/blog/transcribe-2) / [그림 8 원본](https://cdn.sanity.io/images/rjtqmwfu/web3-prod/400313d1360b03c28fe7dd2947d7cf5d77770c8b-3140x1444.png)
- Rev의 공개 목록을 녹음 ID 기준으로 집계했다. Earnings-21의 44건 중 최장은 95분 40.64초, Earnings-22의 125건 중 2시간 이상은 1건(영어 실적 발표, 파일 4469669, 2시간 3분 27초)이다. 이 파일의 자동 정렬본에서 2시간 이후에 시작과 끝 시각이 모두 붙은 영숫자로 시작하는 토큰은 488개이고 마지막 끝 시각은 2시간 3분 25.39초다. 전체 17,021행 중 1,181행에 시작 시각이 없어 누락 기준은 원문 전사, 구간별 위치 확인은 시각이 있는 행으로 따로 잡아야 한다. 한국어 회의나 사람 검수 정렬을 대신하는 자료는 아니다. [Earnings-21 파일 길이](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings21/earnings21-file-metadata.csv) / [Earnings-22 파일 길이](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/metadata.csv) / [자동 단어 정렬본](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/transcripts/force_aligned_nlp_references/4469669.aligned.nlp)
- 현재 develop의 녹음·가져오기 경로는 30분 제한을 쓰고, 데스크톱 전사 경로는 WAV를 부동소수점 배열 하나로 읽는다. 이전 대화에서 언급한 2시간 17초 모의 시험은 이 브랜치의 앱 동작으로 확인되지 않았다. 후속 시험은 회의 전체를 앱에 한 번 넣고, 같은 원본 시간축에서 첫 구간·경계 전후·마지막 구간을 확인한다. 전체 글자 오류율과 함께 경계에서 빠진 말, 두 번 붙은 말, 마지막 발화의 누락 여부, 맞게 전사한 발화의 시작·끝 시각 오차를 기록한다. 한국어 2시간 이상 회의의 실제 모델·기기 측정은 남아 있다. [녹음 길이](../../crates/seamone-core/src/capture.rs) / [가져오기](../../crates/seamone-runtime/src/audio_ingest.rs) / [전사 입력 준비](../../crates/seamone-runtime/src/store.rs)

## 2026-12-10 08:08 KST 모바일 증류에 쓸 교사 모델과 학습 코드

- 고정한 모델 카드와 설정 파일 네 개를 대조했다. Qwen3-ASR 1.7B와 0.6B는 목표 10개 언어를 모두 지원한다. Cohere Transcribe 2.0 2B와 Nano 450M은 한국어·영어·중국어·일본어·스페인어·베트남어·독일어를 지원하고, 러시아어·힌디어·인도네시아어는 공식 목록에 없다. 네 체크포인트 모두 Apache 2.0을 명시한다. 공개 가중치로 직접 전사해 모바일 학생의 학습에 활용하는 경로를 검토할 수 있다. 원본 모델이나 수정본을 재배포할 때는 라이선스 사본, 적용되는 고지 및 수정 표시를 챙기고, 음성 자료는 해당 자료의 학습·배포 조건을 따로 확인한다. [Qwen 1.7B](https://huggingface.co/Qwen/Qwen3-ASR-1.7B/blob/7278e1e70fe206f11671096ffdd38061171dd6e5/README.md) / [Qwen 0.6B](https://huggingface.co/Qwen/Qwen3-ASR-0.6B/blob/5eb144179a02acc5e5ba31e748d22b0cf3e303b0/README.md) / [Cohere 2B](https://huggingface.co/CohereLabs/cohere-transcribe-2.0/blob/48365bd792a8542f8a833ee468c261106a9dc80d/README.md) / [Cohere Nano](https://huggingface.co/CohereLabs/cohere-transcribe-2.0-nano/blob/5c711e69110b7a9759876fe2e1ad4d831ab7bdc8/README.md) / [Apache 2.0 재배포 조건](https://www.apache.org/licenses/LICENSE-2.0)
- Qwen의 공식 스크립트는 Qwen 체크포인트를 불러와 WAV 경로와 전사문으로 같은 구조의 모델을 지도학습한다. Cohere의 Transformers 구현에는 전사 라벨을 받아 손실을 계산하는 경로가 있다. 두 코드에서 100~250M급 새 학생을 훈련하고 휴대폰에 내보내는 완성된 예제는 확인하지 못했다. Cohere의 모델 카드는 Nano의 전사 학습 방식을 처음부터 지도학습한 것으로 설명한다. Nano는 같은 기기에서 속도와 품질을 비교할 독립적인 기준이다. [Qwen 학습 코드](https://github.com/QwenLM/Qwen3-ASR/blob/7c6daf77a2421100f5fb066495372c00129d39ff/finetuning/qwen3_asr_sft.py#L249) / [Cohere 전사 손실 계산](https://github.com/huggingface/transformers/blob/3117ef2dfacf2f2056474db8661944767f1f113a/src/transformers/models/cohere_asr_v2/modeling_cohere_asr_v2.py#L1382)
- 전사 디코더의 출력 칸 수는 Qwen이 151,936개, Cohere가 16,384개다. 첫 증류에서는 교사가 쓴 문장을 학생 토크나이저로 읽어 음성과 짝짓는다. 두 모델의 같은 번호가 같은 글자라고 가정할 필요가 없다. Qwen을 공통 교사로 두고, 두 교사가 지원하는 7개 언어에서만 같은 학습용 음성·학생·연산량으로 교사를 바꿔 비교할 수 있다. 사람 정답으로만 학습한 학생도 두고, 각 학생을 학습에서 제외한 사람 정답으로 채점한다. 교사 전사는 연구용 자동 라벨로 기록한다. 앱의 학습 대기열에는 사람이 확인한 전사만 들어간다. [Qwen 출력 설정](https://huggingface.co/Qwen/Qwen3-ASR-1.7B/blob/7278e1e70fe206f11671096ffdd38061171dd6e5/config.json) / [Cohere 출력 설정](https://huggingface.co/CohereLabs/cohere-transcribe-2.0/blob/48365bd792a8542f8a833ee468c261106a9dc80d/config.json) / [제품 학습 정책](../project_decision.md#pd13-사람-확인-전사로-기기에서-자동-학습한다)

## 2026-12-10 09:08 KST MAI와 Soniox의 한국어 성적과 휴대폰 배포

- David AI의 DAIS-2 원본 결과에서 화자별 마이크로 녹음한 두 사람의 자연 대화를 따로 전사한 값을 추출했다. 전체 한국어 글자 오류율(CER)은 MAI-Transcribe-2.5가 2.75%, Qwen3-ASR 1.7B가 8.75%, Whisper large-v3가 19.45%다. 공개분으로 좁히면 각각 2.60%, 13.01%, 18.85%다. 이 조건에서는 전체·공개분 모두 목표 10개 언어 각각에서 MAI의 오류율이 Qwen보다 낮았다. 한국어·일본어·중국어는 CER, 나머지 7개 언어는 단어 오류율로 비교했다. 평가에 등재된 31개 시스템에 Soniox는 없었다. [David AI의 전체 및 공개분 성적표](https://research.withdavid.ai/blog/dais)
- Speko가 FLEURS 한국어 낭독 50개 중 공통 48개를 채점한 실시간 API 시험에서 CER는 Soniox stt-rt-v6 4.2%, Alibaba Qwen3-ASR 4.7%였다. 공개한 구간은 각각 2.5~6.3%, 2.5~7.4%이고, 평가자는 최상위권을 통계적 동률로 분류했다. Alibaba 행은 공개 1.7B 체크포인트를 명시하지 않고 실시간 Flash API를 가리킨다. 이 한국어 표에는 MAI-Transcribe-2.5가 없다. 따라서 앞 단락의 자연 대화 성적과 이어 붙여 MAI와 Soniox의 우열을 정할 수 없다. [한국어 성적표](https://speko.com/benchmarks/stt-multilingual/ko) / [표본 수·모델 식별자·구간이 담긴 원본](https://speko.com/benchmarks/data.json)
- Microsoft가 안내하는 MAI-Transcribe-2.5의 공개 배포 경로는 Azure Speech 등 호스팅 API다. Soniox의 현재 웹 SDK는 마이크 음성을 서버로 전송한다. Soniox는 2021년에 iOS 오프라인 엔진 개발을 발표했지만, 현재 한국어 v6 가중치나 Seamone이 배포할 수 있는 휴대폰용 오프라인 SDK는 확인하지 못했다. 두 서비스의 성적은 휴대폰에서 목표로 삼을 외부 참고값으로 남긴다. 이번 점검에는 전사 API 호출이나 음성 전송이 없었다. [Microsoft 배포 안내](https://techcommunity.microsoft.com/blog/azure-ai-foundry-blog/mai-transcribe-2-5-1-on-multilingual-accuracy-and-speed-at-0-10-per-hour-of-audi/4578746) / [Soniox의 현재 SDK](https://docs.soniox.com/sdk/web-SDK) / [iOS 오프라인 엔진의 2021년 발표](https://soniox.com/blog/2021-05-13-soniox-launch)

## 2026-12-10 10:08 KST 한국어 띄어쓰기와 문장부호가 전사 순위에 미치는 영향

- 보관해 둔 한국어 전사를 발화 ID와 정답 원문으로 맞췄다. 각 모델에 같은 정답과 같은 채점 규칙을 적용하고, 유니코드 NFC와 소문자 변환, 제어·서식 문자 제거, 숫자·기호 유지를 고정했다. 공백과 문장부호는 둘 다 제외, 공백만 포함, 문장부호만 포함, 둘 다 포함하는 네 경우를 시험했다. 글자 오류율(CER)은 발화별 편집 오류 수를 모두 더해 그 조건의 전체 정답 글자 수로 나눈 값이다. [기존 채점 규칙](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/research/seamone_research/cer.py) / [발화 선정과 원래 측정](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/research/results/2026_11_19_start_model_cer.md)
- FLEURS 56개와 Zeroth-Korean 8개를 네 모델로 견주면 어느 규칙에서든 Qwen3-ASR 1.7B, Whisper large-v3-turbo, Small, Base 순으로 오류가 적었다. 공백과 문장부호를 제외했을 때 각각 4.19%, 5.44%, 7.47%, 13.89%였고, 둘 다 포함했을 때 5.89%, 7.69%, 9.10%, 14.41%였다. 자료를 따로 채점해도 네 모델 순서는 같았다
- Qwen 0.6B까지 결과가 있는 발화는 27개(FLEURS 19개와 Zeroth-Korean 8개)다. 공백·문장부호를 제외하면 같은 1,302글자에서 Whisper Turbo 54개 오류(4.15%), Qwen 0.6B 55개 오류(4.22%)였다. 둘 다 포함하면 같은 1,741글자에서 Qwen 0.6B 107개(6.15%), Turbo 117개(6.72%)였다. 이 조건을 자료별로 보면 FLEURS에서는 Qwen 0.6B 6.26%, Turbo 7.36%였고, Zeroth-Korean에서는 Qwen 0.6B 5.83%, Turbo 4.97%였다. 같은 발화를 두 모델에서 짝지어 자료별 표본 수를 유지하며 10,000번 재추출한 오류율 차이(Qwen 0.6B에서 Turbo를 뺀 값)의 95% 구간은 기존 규칙에서 −1.26~+1.29%p, 둘 다 포함하면 −1.77~+0.63%p였다. 이 구간은 이 표본 안 발화별 변동을 나타내며, 한국어 회의 전체의 정확도를 추정한 값은 아니다
- FLEURS 56개 정답에는 모두 문장부호가 있었고 Zeroth-Korean 8개 정답에는 한 건도 없었다. 후자의 여덟 문장 모두에서 Qwen 두 모델은 문장 끝에 부호를 찍었다. 그 차이는 표기까지 채점하면 삽입 오류로 들어간다. 후속 비교에서는 내용 인식과 화면 표기를 따로 보고하고, 표기가 채점 대상인 시험에는 문장부호가 검수된 정답을 쓴다. 두 모바일 후보의 한국어 회의 정확도와 실기기 성능은 아직 측정이 필요하다

## 2026-12-10 11:08 KST 작은 모델로 바꿀 때 언어별 정확도 차이

- Qwen 연구진의 FLEURS 낭독 평가에서 목표 10개 언어 모두 1.7B의 전사 오류율이 0.6B보다 낮았다. 아래 값은 1.7B / 0.6B 순이고, 괄호는 작은 모델에서 늘어난 퍼센트포인트다. 언어별 사용 단위는 글자 또는 단어다. [Qwen 기술 보고서의 언어별 원본](https://arxiv.org/html/2601.21337v1#A1.T2.st2)
  - 한국어 2.57% / 3.72% (+1.15%p), 중국어(표준중국어) 2.41% / 2.88% (+0.47%p), 일본어 5.20% / 8.33% (+3.13%p)
  - 영어 3.35% / 4.39% (+1.04%p), 독일어 3.92% / 6.48% (+2.56%p), 스페인어 3.36% / 4.94% (+1.58%p), 러시아어 5.99% / 9.91% (+3.92%p)
  - 힌디어 17.15% / 19.12% (+1.97%p), 인도네시아어 5.16% / 7.92% (+2.76%p), 베트남어 5.55% / 8.52% (+2.97%p)
- 같은 언어에서도 평가 자료에 따라 차이의 크기가 달랐다. 한국어에서 0.6B의 오류율 증가는 FLEURS 1.15%p, Common Voice 2.60%p, MLC-SLM 1.70%p였다. 러시아어에서는 각각 3.92%p, 5.79%p, 4.07%p였다. 이는 공개된 두 체크포인트를 비교한 값이다. 별도로 학습할 100~250M 학생의 오류율과 휴대폰 양자화에 따른 변화는 아직 측정하지 않았다. [Qwen의 다른 평가 자료별 결과](https://arxiv.org/html/2601.21337v1#A1.T2.st1)
- Cohere 자체 FLEURS 재평가에서는 두 모바일 후보가 지원하는 목표 언어 7개 중 6개에서 Nano의 오류율이 낮았다. 아래 값은 Nano 450M / Qwen 0.6B 순이다. 한국어·중국어·일본어는 글자 오류율, 나머지는 단어 오류율이다. 러시아어·힌디어·인도네시아어는 Nano의 공식 지원 목록에서 빠져 있다. [Cohere의 평가 방식과 언어별 원본](https://huggingface.co/CohereLabs/cohere-transcribe-2.0/blob/48365bd792a8542f8a833ee468c261106a9dc80d/README.md#L384)
  - 한국어 2.67% / 3.28%, 중국어(표준중국어) 8.83% / 7.73%, 일본어 4.17% / 8.50%
  - 영어 3.95% / 4.11%, 독일어 3.68% / 6.43%, 스페인어 2.68% / 4.35%, 베트남어 5.54% / 8.68%
- 같은 Qwen 0.6B의 중국어 FLEURS 오류율도 Qwen 발표에서는 2.88%, Cohere 발표에서는 7.73%였다. 두 기관의 수치를 한 순위표에 섞지 않는다. 모바일 학생을 시험할 때는 같은 발화·전사 정답·채점 코드로 비교하고, 교사부터 오류가 잦은 힌디어와 소형화 차이가 큰 러시아어·일본어·베트남어의 결과를 따로 확인한다

## 2026-12-10 12:08 KST 100~250M급 모바일 전사 모델의 언어와 실기기 측정

- Whisper Small 다국어판(244M)의 배포 설정에서 목표 10개 언어의 디코더 언어 토큰을 확인했다. SenseVoice Small(234M)의 지원 목록과 겹치는 목표 언어는 한국어, 표준중국어, 영어, 일본어다. 10개 언어를 받아쓰는 새 학생 모델의 첫 실기기 비교 기준으로는 Whisper Small을, 네 언어에서 빠른 모델과 견주는 데에는 SenseVoice를 사용한다. [Whisper 언어 토큰](https://huggingface.co/openai/whisper-small/blob/973afd24965f72e36ca33b3055d56a652f456b4d/generation_config.json) / [SenseVoice 모델 카드](https://huggingface.co/FunAudioLLM/SenseVoiceSmall/tree/3847d57b6bdf2dd8875cb1508d2af43d80a16bf7)
- VoicePing은 Galaxy S10에서 영어 연설 11초를 반복한 동일한 30초 파일을 sherpa-onnx로 처리했다. 모델을 읽는 시간을 제외한 전사 시간은 Whisper Small 12.329초, SenseVoice Small 1.725초였다. 성공 판정은 영어 키워드 포함 여부였다. 별도 Transcriber 평가에서 같은 한국어 FLEURS 낭독 100개를 PC CPU로 채점한 글자 오류율은 8비트 Whisper Small 7.4%, SenseVoice Small 7.9%, Cohere Transcribe 2 Nano 5.2%였다. 두 시험은 장치, 입력, 배포 형식이 다르다. Galaxy에서 한국어 회의 정확도와 속도를 함께 측정한 값은 이번 자료에서 확인되지 않았다. [Galaxy 측정 조건과 배포 파일](https://github.com/voiceping-ai/android-offline-transcribe/blob/d70bc9a45c4764f4cb66ab509a86f9b750becba2/README.md#supported-models--benchmarks) / [한국어 채점 방식과 PC CPU 결과](https://transcriber.tools.ryusei.io/en/models)
- Kanana Tiny는 121.6M 가중치로 16kHz 음성을 시점별 512차원 벡터로 바꾼다. 카카오가 발표한 한국어 글자 오류율 7.69%(80ms 청크)는 카카오 전사 평가의 결과다. 공개된 인코더에 Seamone의 새 CTC 출력층을 붙일 경우 그 조합을 학습하고 다시 채점해야 한다. TranscribePsy EU-sub은 전사기 전체가 254M이고 휴대폰용 GGUF와 Core ML 파일도 확인했다. 이 판이 지원하는 목표 언어는 영어, 독일어, 스페인어이며 25개 언어 EU판은 여기에 러시아어가 추가된다. 두 판 모두 한국어 평가를 대신하지 못한다. [Kanana Tiny 공개 입출력과 성적](https://huggingface.co/kakaocorp/kanana-2-audio-encoder-tiny/blob/4ff205e17b875ff5606b870e266a9a5e1a292161/README.md) / [EU판 언어 목록](https://huggingface.co/qvac/TranscribePsy-250M-EU) / [EU-sub 휴대폰 배포판과 측정](https://arxiv.org/html/2612.01891v1#S4.SS3)

## 2026-12-10 14:08 KST 무음에서 생기는 전사와 언어 지정

- Cohere 연구진이 HushBench 659개 녹음에서 측정한 전사 출력 비율은 **언어 지정 방식**에 따라 달랐다. 영어로 지정했을 때와 자동 감지를 썼을 때의 순서로 Qwen3-ASR 1.7B는 96.97%와 0.00%, 0.6B는 85.58%와 1.37%였다. 같은 시험에서 Cohere Transcribe 2는 0.46%와 0.00%, Nano는 0.76%와 0.61%였다. 영어를 지정한 실험이라 한국어 지정 결과는 아직 알 수 없다. [Cohere 기술 보고서 33쪽 표 18](https://raw.githubusercontent.com/Cohere-Labs/cohere-transcribe-2.0-tech-report/d01b47c68b70f90ba7725f67b82da52a177034a6/cohere_transcribe_2_0_report.pdf#page=33)
- HushBench 배포본에서 사람 목소리가 없는 무음 150개, 소음 296개, 음악 213개의 발화별 결과를 다시 집계했다. 자동 언어 감지에서 발화 감지기(Silero VAD)를 끄고 켰을 때 단어가 나온 녹음 수는 Qwen 1.7B 0개와 0개, Qwen 0.6B 10개와 0개, Whisper Small 629개와 12개, Whisper large-v3-turbo 384개와 12개였다. 웃음·기침 등 비언어 음성 91개는 이 분모에서 제외했다. 후보 2개에서 VAD 적용 후에도 남은 12개는 음악 11개와 소음 1개였다. [HushBench 발화별 점수](https://huggingface.co/datasets/udgamlabs/hush-bench/blob/f8785d3ecf6171def7f113dba555b8a963f6226f/results/per_clip_full.csv) / [집계 원본](https://huggingface.co/datasets/udgamlabs/hush-bench/blob/f8785d3ecf6171def7f113dba555b8a963f6226f/results/headline.csv)
- 같은 시험의 별도 영어 발화 200개에서는 앞뒤에 무음이나 소음이 있다. VAD를 켰을 때 Qwen 1.7B의 단어 오류율은 8.14%에서 10.11%로, Whisper Small은 28.82%에서 32.96%로 올랐다. 감지기가 줄인 잘못된 전사 수와 실제 말에서 생기는 오류를 별도로 채점해야 한다. 이 자료에는 한국어 회의가 없다. [시험 음성과 채점 조건](https://udgamlabs.com/blog/hush-bench)
- Seamone의 현재 연구용 Qwen 측정기는 한국어 평가셋에서 `Korean`을 명시한다. 다음 한국어 시험에서는 같은 회의 파일과 실제 배포 엔진에서 자동 감지와 한국어 지정을 각각 돌리고, 각 조건에서 VAD를 끄고 켠다. 아무 말도 없는 구간에 생긴 전사 수와 실제 한국어 발화의 글자 오류율 및 통째로 누락된 짧은 발화 수를 함께 기록한다. [평가셋의 언어를 읽는 코드](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/research/seamone_research/measure.py) / [Qwen에 언어를 전달하는 코드](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/research/seamone_research/transcribe.py)

## 2026-12-10 15:08 KST 다국어 전사 모델 비교 결과

- 한국어 낭독·전화·회의 성적, 목표 언어 지원, 모바일 배포 파일을 기준으로 교사·학생·비교 모델의 역할을 정리했다. 다섯 평가 항목마다 비교 가능한 자료와 새로 측정할 조건을 연결했다. 새 학생 가중치, 휴대폰 실측과 학습 결과는 후속 과제다. [모델 선정 근거와 휴대폰 시험 항목](issue_board.md#9-1-다국어-교사와-휴대폰-학생-모델-비교)

## 2026-12-11 기기 내 발화 검출과 화자 비교

- 데스크톱 전사 경로에 CPU Silero v5.1.2를 연결했다. 원본의 16 kHz mono 샘플 위치에서 발화 구간을 구하고, 무음 사이의 두 발화가 떨어진 원본 위치에 저장되도록 줄과 단어에 각각 오프셋을 더한다. 소리 크기만으로 조용한 발화를 버리는 방식은 쓰지 않는다. 패키징 때 포함한 모델 또는 로컬 모델의 해시가 설치 기준과 일치해야 한다
- Rust CAM++ 경로는 공개 3D-Speaker advanced 체크포인트의 80-bin log-mel 특징과 발화별 192차원 출력을 사용한다. 같은 화자의 참조 발화가 여러 개면 가장 가까운 세 코사인 거리의 평균을 쓴다. 화자 수나 합격 임곗값을 이 함수가 정하지 않는다. [공개 Rust 추론 라이브러리](https://github.com/k2-fsa/sherpa-onnx)
- 카카오의 Kanana-2-audio-encoder는 음성 특징을 추출하는 구성요소이고, Kanana-o는 음성·이미지·텍스트를 해석하고 음성으로 답할 수 있는 시스템이다. 음성과 텍스트가 입력부터 같은 토큰이거나 동일한 의미 좌표에 있다는 가정은 필요 없다. 연결층과 언어모델은 인코더 출력을 해석하도록 학습돼야 한다. [카카오 개발기](https://tech.kakao.com/posts/851), [Qwen2.5-Omni의 인코더와 Thinker/Talker](https://arxiv.org/abs/2503.20215)
- 실시간 메모리 실험에서 한 청크 안의 양방향 attention은 그 청크가 끝나는 시간만큼 기다려야 한다. 프레임 단위 무선행 조건에서는 프레임 causal mask를 쓴다. 회의 시작을 넘겨 메모리를 재사용하지 않는다. ViT register는 한 이미지 안의 계산 공간으로 학습됐고, 녹음 전체의 장기 기억에는 과거 상태를 다음 청크에 전달하는 별도 학습이 필요하다
- Mac CPU에서 공개 음성 앞뒤의 무음, 발화 중간에 걸친 20초 처리 경계, 녹음 간 감지기 초기화를 확인했다. 참조 음성이 같은 화자의 다른 녹음 한 쌍과 다른 화자 한 쌍에서, CAM++ 두 ONNX 배포본의 코사인 거리는 각각 0.175/0.785, 0.178/0.790이었다. 비교 한 번에 같은 모델 파일을 썼다. 이 두 쌍으로 회의의 화자 판정 임곗값을 정할 수 없다
- 전사 라이브러리 시험 25개, Whisper 기능을 켠 runtime 시험 83개, 별도 실모델 시험(두 CAM++ 배포본 각각), Clippy와 구조 검사를 통과했다. 설치 파일용 모델 준비와 공개 음성 시험 명령을 Mac에서 실행했다. 잘못된 Silero 파일로는 빌드가 실패했다. Whisper 가중치로 회의 전체를 전사한 전후 비교, 실기기 재생과 휴대폰 시험, GitHub Actions 실행 및 릴리스는 남았다

## 2026-12-14 설치본의 Silero 선택 순서 검토
- Claude Opus 5.5 xhigh가 `18ce70f` 위의 미커밋 음성 처리 코드를 읽기 전용으로 검토했다. Codex가 [감지기 로딩 순서와 시험](../../crates/seamone-asr/src/whisper.rs) 및 [사용 안내](../../README.md#말-감지와-화자-비교)를 대조했다. 설치본에서도 Whisper 옆의 외부 파일을 먼저 열며, 잘못된 파일이 있을 때 내장 모델을 사용하지 않고 실패하도록 시험이 작성돼 있다. 사용 안내는 외부 파일 사용을 개발 빌드에 대해서만 설명한다
- 발화 구간마다 Whisper가 새로 디코딩한다. 짧은 발화가 잦은 회의의 처리시간이 늘어날 가능성은 실측이 필요하다. 같은 녹음으로 VAD 사용 전후의 전사 호출 수와 처리시간, 누락, 원본 시각을 대조한다. 설치본을 Windows와 macOS에서 직접 실행한 결과도 아직 없다

## 2026-12-14 14:22 KST 내장 Silero와 개발용 모델 선택 시험
- [검토에서 발견한 오류](#2026-12-14-설치본의-silero-선택-순서-검토)를 수정 전 시험으로 재현했다. 내장 모델이 있어도 Whisper 옆의 잘못된 파일을 열어 SHA-256 불일치로 실패했다. [모델을 여는 함수](../../crates/seamone-asr/src/whisper.rs)를 빌드 설정으로 분리하고 [사용 안내](../../README.md#말-감지와-화자-비교)를 맞췄다
- 내장 빌드는 Whisper 옆에 파일이 없거나 정상 또는 손상된 파일이 있을 때 모두 내장 모델을 불러왔다. 개발 빌드는 파일이 없으면 감지기를 생략하고 정상 파일은 불러오며 손상된 파일은 거절했다
- Mac CPU에서 [실제 모델 시험](../../crates/seamone-asr/Makefile) `make -C crates/seamone-asr test-speech-models`를 실행했다. 두 빌드 모두 공개 영어 음성 [jfk.wav](https://raw.githubusercontent.com/ggml-org/whisper.cpp/v1.8.3/samples/jfk.wav)에서 발화를 찾았다. 발화 앞뒤 무음, 20초 경계, 감지기 초기화와 CAM++ 화자 비교 시험도 통과했다
- 두 빌드에서 각각 `make -C crates/seamone-asr test-speech lint-speech`로 전사 시험 25개, runtime 시험 83개와 Clippy를 통과했다. `make lint-format`과 `make check-architecture`도 통과했다. 첫 컴파일에서 macOS가 C++ `array` 헤더를 찾지 못해 [SDK 경로](../../README.md#3-2-offline-whisper-small)를 이번 검증 명령에만 지정했다
- Windows와 macOS 설치본 실행, 실제 Whisper로 한국어 회의를 전사한 전후 비교와 물리 장치 재생은 확인하지 않았다

## 2026-12-14 14:25 KST 끊어진 모델 링크와 내장 빌드 검사
- Claude Opus 5.5 xhigh 검토에서 지적한 개발 빌드의 끊어진 링크를 Unix 시험으로 재현했다. `try_exists`는 링크의 대상이 없으면 파일도 없는 것으로 처리했다. [개발 빌드의 모델 선택](../../crates/seamone-asr/src/whisper.rs)은 `symlink_metadata`로 항목을 확인한다. 항목 자체가 없을 때만 발화 감지를 생략한다. 링크가 끊겼을 때는 모델을 불러오지 못했다는 오류를 반환한다
- [설치 파일 빌드](../../.github/workflows/build.yml)와 [빌드 스크립트](../../crates/seamone-asr/build.rs)를 대조했다. GitHub Actions에서 Whisper를 포함하면 `SEAMONE_BUNDLE_SILERO`를 설정한다. 로컬에서 `desktop-whisper` 기능만 켜면 내장되지 않는다는 점을 README에 명시했다
- [실제 모델 시험](../../crates/seamone-asr/Makefile)에 내장 설정의 Clippy 검사를 넣었다. Mac에서 이번에 추가한 링크 시험까지 포함해 개발 빌드 전사 시험 26개, 내장 빌드 전사 시험 25개, 각 runtime 시험 83개가 통과했다. 두 빌드의 Clippy와 형식 검사, 구조 시험 167개도 통과했다. 한글과 공백을 포함한 임시 경로에서 내장 모델을 불러오는 시험은 macOS에서만 실행했다

## 2026-12-14 14:28 KST 내장 모델 검사의 적용 범위
- Claude Opus 5.5 xhigh 후속 검토에서 내장 조건 안내, 개발 빌드의 끊어진 링크 처리, 내장 모델 Clippy 명령의 변수 전달을 확인했다. [일반 CI](../../.github/workflows/ci.yml)는 외부 파일 설정에서 시험한다. [수동 패키징](../../.github/workflows/build.yml)에서 Whisper를 선택하면 Linux 작업이 두 빌드의 모델 경로를 시험한다. 이번 점검에서 GitHub Actions를 실행하지 않았다
- [Clippy 명령 검사](../../scripts/check_lint_exceptions.py)와 [변경 검토 목록](../../.github/workflows/guard-review-trusted.yml)은 루트 Makefile을 대상으로 한다. 현재 `crates/seamone-asr/Makefile`에서 `-D warnings`를 빼는 변경은 이 두 검사의 대상에 들지 않는다. README에 현재 검사 범위와 설치본에 포함되는 모델을 구분해 적었다. 보호 목록과 workflow는 수정하지 않았다

## 2026-12-14 15:30 KST 20초 경계와 낮은 음량의 발화
- [Silero v5.1.2](https://github.com/snakers4/silero-vad/tree/v5.1.2), [whisper.cpp v1.8.3의 jfk.wav](https://raw.githubusercontent.com/ggml-org/whisper.cpp/v1.8.3/samples/jfk.wav), Wikimedia Commons의 [네, HappyMidnight, CC BY-SA 4.0](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EB%84%A4.wav), [예, CHK2605, CC0](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EC%98%88.wav), [그래, 호로조, CC0](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B7%B8%EB%9E%98.wav)를 사용했다. 한국어 원본은 FFmpeg로 16 kHz mono PCM16으로 변환하고 구간과 진폭을 바꿔 로컬에서만 시험했다. [측정 명령과 모델 준비](../../README.md#말-감지와-화자-비교)
- [감지기](../../crates/seamone-asr/src/speech.rs)가 20초씩 처리할 때 다음 창에서만 앞부분을 찾으면 창의 시작점에서 잘랐다. 영어 원본의 3.2초부터 3.7초까지를 진폭 1/10로 줄여 19.75초부터 20.25초까지 놓았다. 수정 전에는 20.000초부터 20.444초까지 넘겨 앞 250ms를 잃었다. 감지한 구간을 원본 시각순으로 정렬해 겹치거나 맞닿은 구간을 합친 뒤에는 19.492초부터 20.444초까지 한 번 넘겼다. 감지 기준과 앞뒤 여유 시간은 유지했다
- [두 빌드의 회귀 시험](../../crates/seamone-asr/src/whisper.rs)에서 수정 전 실패와 수정 후 통과를 확인한 경로는 개발 빌드다. 내장 빌드에서도 수정 후 통과했다. 마지막 발화는 원본 360,017번째 샘플에서 끝난다. 실제 Silero가 고른 범위와 모의 전사기에 전달된 음성, 복원한 줄과 단어의 시작 및 끝을 대조했다. 실제 Whisper의 글자 오류나 재생 화면은 시험하지 않았다
- 별도 12초 파일에 ‘네’, ‘예’, ‘그래’를 2초, 6초, 10초부터 차례로 넣었다. 원래 진폭과 1/10에서는 세 발화를 모두 감지해 각각 2.600초와 2.568초를 골랐다. 1/100에서는 ‘네’만 남아 0.856초를 골랐다. 3초 무음과 3초 합성 잡음은 각각 0구간이었다. 1초 단위로 앞뒤 1초까지 가장 큰 진폭에 맞춰 키운 실험은 한국어 세 발화를 찾았지만, 잡음 뒤 영어 첫 발화를 놓쳐 제품에는 적용하지 않았다
- 경계 반복 시험은 500초 무음에 한국어 세 조각과 영어 세 조각을 네 번 배치했다. 0부터 세고 끝은 제외한 샘플 범위는 ‘네’ [4000, 10400), ‘예’ [2600, 8000), ‘그래’ [3000, 10000), 영어 [51200, 59200), [11520, 21760), [12800, 20800)이다. 20초부터 480초까지 20초 간격으로 각 조각의 중심을 두고, 여섯 조각씩 중심을 각각 −90ms, 0ms, +90ms, +180ms 옮겼다. 각 묶음의 진폭은 원본의 1, 1/10, 1/100, 1/10이며 PCM16 정수로 반올림했다
- 24개 중 전사 입력에 전체가 포함된 조각은 12개에서 18개로, 일부만 포함된 조각은 9개에서 3개로 바뀌었다. 두 번 모두 1/100 진폭의 ‘예’와 영어 두 조각을 놓쳤다. 수정 전 선택한 샘플을 모두 보존했고, 여유 구간을 포함한 전체 선택 시간은 14.860초에서 17.688초로 늘었다. 조각 안에 들어가는 샘플만 세면 총 180,160개 중 127,708개에서 149,896개로 늘었다. 여섯 조각을 반복한 시험이므로 회의에서의 인식률이나 속도 개선으로 해석할 수 없다

## 2026-12-14 17:19 KST 화자 비교 입력과 겹말
- [CAM++와 공개 모델 출처](speech_references.md), [한국어와 영어 원본, 음량 기준](#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화), [Mac CPU 시험 명령](../../crates/seamone-asr/Makefile). 이 회차에서 사용한 CAM++ 파일의 SHA-256은 `53cab20ba8f2eb2f6e2d89ecc18e88ef3222169b61b4419cbc13666744a4574b`다
- 수정 전에는 3초 무음, 일정한 값만 있는 신호, 오른쪽 채널에만 음성이 있는 스테레오 파일에서도 각각 0.921857, 0.908971, 0.939269의 화자 거리가 나왔다. [두 측정 도구의 공통 WAV 읽기](../../crates/seamone-runtime/examples/wav/mod.rs)는 16 kHz mono PCM16만 받는다. [화자 비교](../../crates/seamone-asr/src/speech.rs)에서 길이, 유한한 진폭과 값의 변화를 검사한다. 값이 변하는 잡음은 통과할 수 있다
- 비교 대상과 참조 음성 각각에 무음, 일정한 신호, 스테레오, 7,999개 샘플, 8 kHz를 넣은 10건이 모두 거절됐다. [비교 도구](../../crates/seamone-runtime/examples/compare_voices.rs)는 어떤 입력에서 실패했는지 알려 주고 거리를 출력하지 않았다. 유효한 9쌍의 소수점 여섯 자리 거리는 모두 수정 전과 같았다. 발화 감지 도구의 유효한 mono 파일 10개도 읽기 경로를 바꾸기 전후의 시작점과 끝점이 일치했다
- 한국어 ‘네’와 ‘그래’를 첫 샘플에서 맞추고 짧은 쪽 뒤에 0을 채웠다. 두 값의 평균을 반올림한 혼합 신호와 ‘네’, ‘그래’, ‘예’ 사이 거리는 각각 0.392894, 0.326315, 0.873438이었다. ‘네’ 단독과 ‘그래’의 거리는 0.694041이었다. 혼합에 쓴 두 녹음을 참조로 다시 쓴 관찰이다. 이 값만으로 실제 회의의 화자를 지정하거나 겹친 두 문장을 분리할 수 없다
- [실제 모델 시험](../../crates/seamone-asr/tests/speech_models.rs)에서 한국어 파일 첫 0.5초에는 말이 없어 실패했다. 첫 감지 구간 시작부터 8,000개 샘플로 바꾸자 한국어와 영어에서 모두 벡터를 얻었고 한 샘플을 빼면 거절됐다. 개발 빌드의 전사 단위 시험 28개, 내장 빌드 27개, 두 빌드의 runtime 시험 각 83개, WAV 형식 시험 2개, Clippy와 구조 검사 167개가 통과했다
- Claude Opus 5.5 xhigh 검토에서 나온 측정 시간 해석, 예제 시험의 lint 범위, 입력 오류 구별, 짧은 발화와 참조 여러 개의 계산을 대조했다. [사용 안내](../../README.md#말-감지와-화자-비교)에 개발 빌드에서 첫 실행한 시간과 참조 거리 계산을 명시했다. 예제의 시험도 Clippy 대상에 넣었다
- 실제 사용자의 같은 화자와 다른 화자, 미등록 화자, 동시 발화에 대한 오귀속률과 휴대폰 비용은 미측정이다

## 2026-12-14 17:26 KST FLEURS 연구용 표본의 길이와 정답
- [고정한 한국어 자료](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr), [준비 도구](../../model_eval/seamone_research/training_fixture.py), [합성 자료를 쓰는 시험](../../model_eval/tests/test_training_fixture.py)
- 원본 목록에는 짧다고 적힌 0개와 192,001개 샘플의 WAV가 채택됐다. 캐시도 SHA-256이 맞으면 실제 길이와 채널을 검사하지 않았다. 수정 전 시험 7개가 실패했다. 새 표본과 캐시에서 16 kHz mono를 최대 192,001개까지 읽고 1~192,000개만 허용한다. 넘치는 음성은 잘라 쓰지 않는다. 잘못된 캐시는 원본을 남긴 채 거절한다
- Claude Opus 5.5 xhigh 검토 뒤 32,769바이트 정답을 저장한 뒤에야 거절하는 문제와 출처 또는 버전이 바뀐 캐시를 받는 문제를 시험 3개로 재현했다. 후보를 고를 때 [정답 검사](../../model_eval/seamone_research/verified_step.py)를 먼저 적용한다. 작성한 WAV와 임시 명세를 다시 확인한 뒤 명세를 완성된 이름으로 바꾼다. 명세 공개 직전에 중단한 다음 같은 표본을 다시 준비하는 시험도 통과했다
- `make -C model_eval test`에서 연구 시험 119개와 파일 관리 검사 19개가 통과했다. 네트워크 대신 메모리에서 만든 TSV와 압축 파일을 썼다. 실제 FLEURS 다운로드와 모델 학습은 하지 않았다. 12초는 연구 표본 한 건을 선택하는 기준이다. 범용 학습 시험의 30초 입력과 앱의 회의 길이 정책은 유지했다

## 2026-12-14 17:40 KST 한 녹음의 발화별 화자 거리
- [측정 명령과 출력](../../README.md#말-감지와-화자-비교), [입력 자료와 동일 화자 참조 계산](#2026-12-14-1719-kst-화자-비교-입력과-겹말), [구간별 비교 구현](../../crates/seamone-runtime/examples/compare_voices.rs)
- `compare-voice-spans`는 Silero로 찾은 뒤 여유 시간을 붙이고 합친 Whisper 입력 구간을 사용한다. 원본 샘플의 시작과 끝, 참조 음성까지의 코사인 거리를 출력한다. 비교할 수 없는 구간은 시각과 `status=unavailable`을 남긴다. 구간에 말한 사람 수나 화자 이름은 부여하지 않는다
- 16 kHz mono PCM16의 무음 24초에 샘플 번호 0, 32,000, 96,000, 160,000, 224,000, 302,400, 370,400부터 차례로 ‘네’의 [4000, 8800), ‘네’, ‘예’, ‘그래’, ‘네’와 ‘그래’ 혼합, jfk.wav의 [0, 36000), ‘그래’를 넣었다. 각 원본은 앞 절의 16 kHz 변환본이다. 참조는 한국어 세 단어와 jfk.wav의 [84000, 120000)을 한 번에 하나씩 썼다
- 감지된 7구간은 총 7.320초다. 참조 4개 모두 구간별 출력의 원본 시각이 [발화 감지 도구](../../crates/seamone-runtime/examples/measure_vad.rs)와 일치했다. ‘네’를 참조로 썼을 때 각 구간을 잘라 따로 잰 값과 일괄 처리한 7개 거리가 소수점 여섯 자리까지 일치했다
- 혼합 구간 [222400, 236608)의 거리는 ‘네’ 0.386123, ‘그래’ 0.332285, ‘예’ 0.877558이다. 20초 경계를 지난 영어 [302144, 340416)는 같은 녹음의 뒤쪽 영어 참조와 0.258353이었다. 녹음 끝의 발화는 [368704, 384000)까지 남았다. 단어를 섞을 때 쓴 원본을 다시 참조했으므로 새 화자를 알아보는 정확도는 이 결과로 추정할 수 없다
- 첫 ‘네’를 [4000, 8000)으로 줄이면 첫 구간은 [0, 7232), 452ms다. 시각은 남고 거리는 없었으며 뒤 6구간은 그대로였다. 무음은 0구간이었다. 무음 참조, 스테레오 입력, 모델 둘을 서로 잘못 지정한 경우는 측정을 중단했다
- Opus 검토에서 지적한 구간 차이를 [실제 모델 검사](../../crates/seamone-asr/Makefile)의 `test-voice-spans`에 반영했다. 두 도구의 구간이 같은 경우를 통과시켰다. 끝 샘플 한 개가 다른 결과와 452ms 한 구간뿐이어서 거리 값이 없는 결과는 거절했다. 이 조건은 회귀 시험용 공개 음성에만 적용한다. 일반 측정에서는 무음과 비교할 수 없는 구간도 정상적인 관찰 결과다

## 2026-12-14 17:54 KST 학습 직전의 표본 출처 확인
- [표본 준비와 재사용](#2026-12-14-1726-kst-fleurs-연구용-표본의-길이와-정답), [학습 입력 검사](../../model_eval/seamone_research/verified_step.py), [재현 시험](../../model_eval/tests/test_training_fixture.py)
- Claude Opus 5.5 xhigh 재검토에서 `verified-step`만 실행하면 표본 준비 때의 출처 검사가 빠지는 경로를 찾았다. 기본 경로와 별도 경로에서 출처 또는 버전을 바꾼 네 경우 모두 잘못된 입력으로 모델을 읽으려 했다. 실제 모델 접근은 시험 대역에서 중단했다
- 두 경로가 같은 검사로 한국어 FLEURS 출처와 고정 버전을 대조한다. 기본 경로 밖에서 원본 목록 해시를 뺀 뒤 출처나 버전 하나를 바꾸는 사례도 두 건 모두 재현했다. 한쪽만 원래 값과 맞는 표본을 거절한다
- 연구 시험 129개와 파일 관리 검사 19개가 통과했다. 올바른 FLEURS 표본과 별도 공개 자료로 만든 30초 입력은 모의 모델 읽기까지 진행했다. 실제 모델과 사용자 녹음을 쓰지 않았다. 명세의 출처와 버전을 대조해도 사람이 쓴 전사문이 실제 음성과 일치하는지까지 증명할 수는 없다
- 17:57 KST 후속 검토에서 일반 공개 자료를 기본 경로에 두거나 TSV 해시를 기록하면 잘못 거절하는 문제를 두 시험으로 재현했다. [연구용 명세](../../model_eval/README.md#3-사람-정답-fixture로-실제-optimizer-한-번-돌리기)에 생성 도구를 기록해 구별했다. 기존 명세는 출처나 버전이 남아 있을 때 불일치를 찾을 수 있다. 두 경우를 포함한 연구 시험 131개와 파일 관리 검사 19개, Ruff가 통과했다. 제품 JSON은 바꾸지 않았다

## 2026-12-15 01:24 KST 기준 발화에서 남은 샘플 측정
- [측정 명령과 파일 형식](../../README.md#말-감지와-화자-비교), [샘플 집계와 회귀 시험](../../crates/seamone-runtime/examples/measure_vad.rs), [실제 모델을 쓰는 명령 시험](../../crates/seamone-asr/Makefile), [20초 경계 시험에 쓴 원본과 배치](#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화)
- `measure-vad-coverage`는 16 kHz mono PCM16 WAV와 원본 기준 구간 목록을 받는다. 각 구간과 [제품 감지기가 고른 범위](../../crates/seamone-asr/src/speech.rs)가 겹친 샘플을 합산한다. 구간의 양 끝이 남아도 중간에 빠진 샘플은 제외한다. 전체 선택량은 앞뒤 여유분을 포함하며, 기준 구간 안에 든 여유분도 남은 샘플로 센다
- 500초 녹음에서 기준 조각 24개 중 전부 남은 것은 18개, 일부만 남은 것은 3개, 통째로 빠진 것은 3개였다. 기준 샘플 180,160개 중 149,896개가 남았다. 별도로 각 샘플의 포함 여부를 표시한 배열과 대조했다. 감지 경계와 바로 앞뒤 한 샘플, 임의의 위치를 구분선으로 전체 녹음을 1,627구간으로 나누었을 때 각 구간의 결과가 모두 일치했고, 합계는 8,000,000개 중 283,008개였다
- 실험에서는 1초씩 앞뒤 1초를 포함한 원본의 최대 절댓값이 PCM16 정수 1~3,276일 때만 가운데 1초를 10배로 키워 Silero에 입력했다. 같은 24개 중 전부 남은 것은 22개, 일부만 남은 것은 2개였다. 기준 샘플 176,864개가 남았고, 여유분을 포함한 선택 시간은 17.688초에서 20.928초로 늘었다. 두 결과의 합집합은 21.216초였다. 무음 3초, 60 Hz 정현파 7초와 합성 잡음 8초는 증폭 전후 모두 0구간이었다
- 아래의 한국어 단어 9개를 원래 진폭의 1/100로 줄이면 5개가 통째로 빠졌다. 증폭 후에는 9개 모두 일부 이상 남았지만 ‘네’와 ‘가슴’의 끝에서 기존 결과 중 각각 512개와 1,024개가 빠졌다. 두 결과를 합치면 130,901개 중 127,573개가 남았다. 기준은 원본 파일의 앞뒤 무음도 포함한다. 빠진 96ms에 실제 말소리가 있었는지는 이 시험으로 알 수 없다. 증폭은 측정에만 썼고 제품의 감지 기준은 유지했다
- Claude Opus 5.5 xhigh 검토에서 지적한 UTF-8 BOM 오거절을 실제 명령과 시험에서 재현했다. 파일 맨 앞의 BOM 하나만 허용한 뒤 같은 시험이 통과했다. 잘못된 범위, 정수 넘침, 중첩, 빈 줄, 중복 BOM, 중간 BOM 등 6개 입력은 모델을 읽기 전 해당 줄 번호와 함께 거절했다. `make -C` 상대경로는 작업 폴더 기준임을 재현해 시작점의 1ms 정렬과 함께 사용법에 명시했다

## 2026-12-15 01:24 KST 다른 단어로 본 화자 거리와 겹말
- [CAM++ 모델과 거리 계산](#2026-12-14-1719-kst-화자-비교-입력과-겹말), [‘네’, ‘예’, ‘그래’와 영어 녹음의 출처](#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화). 아래 Wikimedia Commons 녹음 18개의 원본 SHA-1을 대조하고 16 kHz mono PCM16으로 변환했다. 같은 사람의 참조와 시험에는 서로 다른 단어를 사용했다
  - HappyMidnight(CC BY-SA 4.0)의 참조는 [구조](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EA%B5%AC%EC%A1%B0.wav), [결국](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EA%B2%B0%EA%B5%AD.wav), [교수](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EA%B5%90%EC%88%98.wav), 시험은 ‘네’, [가슴](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EA%B0%80%EC%8A%B4.wav), [걸리다](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-HappyMidnight-%EA%B1%B8%EB%A6%AC%EB%8B%A4.wav)
  - CHK2605(CC0)의 참조는 [가수](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EA%B0%80%EC%88%98.wav), [가족](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EA%B0%80%EC%A1%B1.wav), [가나](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EA%B0%80%EB%82%98.wav), 시험은 ‘예’, [가위](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EA%B0%80%EC%9C%84.wav), [가방](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-CHK2605-%EA%B0%80%EB%B0%A9.wav)
  - 호로조(CC0)의 참조는 [가르다](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B0%80%EB%A5%B4%EB%8B%A4.wav), [가두다](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B0%80%EB%91%90%EB%8B%A4.wav), [가리다](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B0%80%EB%A6%AC%EB%8B%A4.wav), 시험은 ‘그래’, [가르치다](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B0%80%EB%A5%B4%EC%B9%98%EB%8B%A4.wav), [가루](https://commons.wikimedia.org/wiki/File:LL-Q9176_(kor)-%ED%98%B8%EB%A1%9C%EC%A1%B0-%EA%B0%80%EB%A3%A8.wav)
- 무음 30초에 ‘네, 예, 그래, 가슴, 가위, 가르치다, 걸리다, 가방, 가루’의 파일 전체를 2초부터 3초 간격으로 넣었다. [발화별 비교](../../crates/seamone-runtime/examples/compare_voices.rs)에서 참조 9개 모두 같은 원본 구간 9개를 얻었다. 구간마다 각 사람의 참조 3개까지의 코사인 거리 출력값을 평균했다. 9개 모두 같은 사람의 평균이 가장 작았다. 같은 사람과의 거리 중 최댓값은 0.702372, 다른 사람과의 거리 중 최솟값은 0.735748이었다. 세 사람의 짧은 낭독에 한정된 결과다
- 겹말 시험은 [500초 시험의 기준 구간](#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화)에서 자른 ‘네와 예’, ‘예와 그래’, ‘그래와 네’의 중앙을 맞추고 진폭 가중치를 1 대 1, 3 대 1, 1 대 3으로 바꿨다. 각 샘플의 가중합을 가중치 합으로 나눠 반올림했다. 32초 녹음에 순서대로 2초부터 3초 간격으로 놓고 29초에 참조에 없는 영어 음성 `jfk.wav`의 [48000, 72000) 구간을 넣었다
- 겹말 9개는 각각 한 구간으로 합쳐졌다. 가장 가까운 사람이 두 화자 중 한 명이어도 두 발화를 분리하지 못한다. 영어 화자의 거리도 세 참조 집단과 차례로 1.073486, 0.881999, 0.876101이어서 가장 작은 값만 쓰면 다른 사람에게 잘못 연결된다. 자동으로 화자 이름을 붙이거나 전사를 생략하는 기준을 추가하지 않았다. 실제 회의에서의 오류율과 휴대폰 성능은 미측정이다

## 2026-12-15 01:25 KST 발화 구간 측정 검증
- [BOM과 상대경로를 포함한 기준 구간 시험](#2026-12-15-0124-kst-기준-발화에서-남은-샘플-측정)을 고친 뒤 Claude Opus 5.5 xhigh가 변경 범위를 재검토했다. 추가 지적은 없었다
- `make -C crates/seamone-asr test-speech-models`에서 입력과 구간 시험 8개, 공개 모델 시험 1개, 개발 빌드 4개와 내장 빌드 3개가 통과했다. `test-voice-spans`는 UTF-8 BOM과 CRLF가 있는 기준 구간을 새 명령으로 읽는다. 11초 영어 파일 전체를 기준으로 했을 때 176,000개 중 144,384개가 남아 기존 명령의 선택량과 같았다
- [같은 회차의 공통 검사와 제외 범위](../project_log.md#2026-12-15-0125-kst-정기-점검-수신과-발화-구간-검증)

## 2026-12-15 02:48 KST 60초 경계를 걸친 발화
- [공개 음성](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/samples/jfk.wav)에서 0.5초를 잘라 61초 녹음의 59.75초부터 60.25초까지 넣었다. [경계 시험](../../crates/seamone-asr/src/whisper.rs)에서 Silero가 네 번에 나눠 읽은 구간은 각각 22초 이하였다. 발화 전체를 덮는 구간 한 개를 얻었고, 전체 배열을 입력했을 때와 시작과 끝이 같았다. 실제 Whisper의 단어 인식률은 측정하지 않았다
- [빌드에 쓰는 환경 변수](../../.github/workflows/build.yml)인 `SEAMONE_SPEECH_WAV`만 지정하면 시험이 `SEAMONE_JFK_WAV`를 찾다 실패했다. 이제 두 변수 중 하나로 원본을 열고 SHA-256을 확인한다. [모델 시험](../../crates/seamone-asr/Makefile)에서 입력과 구간 시험 8개, 공개 모델 시험 1개, 개발 빌드 5개와 내장 빌드 4개가 통과했다. 공개 음성 11초에서 Silero로 얻은 네 구간의 시작과 끝은 CAM++가 비교한 구간과 일치했다
- [긴 회의의 전사와 재생 위치](../0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0227-kst-긴-회의의-전사와-재생-위치)는 모의 전사기로 별도 확인했다

## 2026-12-15 03:24 KST 한국어 발화 10개의 전사 입력과 측정 명령
- [고정한 오류율 평가 목록](../../model_eval/data/eval_ids.json)의 `fleurs_ko` 첫 10개와 [해당 버전의 한국어 시험 음성](https://huggingface.co/datasets/google/fleurs/tree/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/audio)을 사용했다. 원본 압축 파일의 SHA-256은 `3489e529f2aad18d3357b746c5f955941d258b79dc60d8a102d5bced2a223184`다. [기존 변환 방식](../../model_eval/seamone_research/data.py)대로 16 kHz mono float32를 읽어 PCM16 WAV로 저장했다. 표본 하나의 길이 검사는 이 목록에만 적용한다
- [입력 검사](../../crates/seamone-runtime/examples/benchmark/corpus.rs)는 파일마다 이름의 UTF-8 바이트, 64비트 little-endian 샘플 수, 정규화된 각 샘플의 32비트 little-endian float를 순서대로 해시에 넣는다. [측정 명령과 실행 예](../../README.md#한국어-공개-음성으로-cpu-전사-속도-재기)는 모델과 음성을 준비한 뒤 10개 전체를 한 번 처리하고 이후 세 번의 처리 시간 중앙값을 구한다. [실시간 배수](../../crates/seamone-asr/src/speed.rs)는 발화 감지를 켜도 원본 길이를 사용한다
- Apple M1 CPU에서 [모의 전사기](../../crates/seamone-asr/src/fake.rs)에 넘긴 입력은 감지 없이 10구간 2,532,480샘플(158.28초), Silero v5.1.2를 켜면 15구간 1,774,720샘플(110.92초)이다. 전사기 입력은 47.36초(29.92%) 줄고 구간은 5개 늘었다. 같은 10개를 [발화 구간 측정 도구](../../crates/seamone-runtime/examples/measure_vad.rs)로 따로 읽어 모든 구간의 시작과 끝을 대조했다. 한 파일도 통째로 빠지지 않았다
- 오디오 누락, 잘림, 같은 길이의 샘플 변경, 잘못된 Silero와 Whisper 파일, 모의 전사기에 모델 지정, 모델 미지정, 알 수 없는 엔진, 스레드 수 0, 미지원 장치를 명령에서 각각 거절했다. 실패한 열 건 모두 표준 출력에 측정값이 없었다
- 실제 Whisper small의 처리 시간과 글자 오류율은 미측정이다. 짧은 구간마다 전사를 시작하는 비용이 있어 입력 길이 변화로 처리 속도를 계산할 수 없다. 실제 한국어 회의와 낮은 음량의 짧은 맞장구가 사라지지 않는지도 별도로 확인해야 한다

## 2026-12-15 03:32 KST 전사 속도 측정의 시간 한도
- [이슈의 시간 한도](issue_board.md#7-할-일과-검증)에 따라 [각 파일의 처리를 마칠 때](../../crates/seamone-runtime/examples/benchmark/mod.rs) 준비 실행부터 흐른 시간을 확인한다. 15분을 넘으면 10개로 잰 값을 버리고 같은 순서의 첫 5개로 준비 실행 1회와 측정 3회를 새로 한다. 정규 표본 10개는 158.28초, 첫 5개는 83.52초다. 원본 길이, 선택 구간과 속도는 최종 표본에 맞게 다시 계산하고 프로세스 최대 메모리는 두 시도를 모두 포함한다
- 시간이 정확히 15분인 모의 시계에서는 10개를 유지했다. 준비 실행 첫 파일과 마지막 파일, 첫 측정의 첫 파일, 두 번째 측정의 일곱 번째 파일, 마지막 측정의 마지막 파일에서 15분을 초과시키면 5개 결과만 남았다. 각 시도의 처리 시간을 다르게 설정해 이전 값이 섞이지 않는지 확인했다. 실제 15분짜리 모델 실행은 하지 않았다
- 기본 빌드와 Whisper 빌드에서 [측정 도구 시험](../../crates/seamone-asr/Makefile)이 각각 9개 통과했다. 공개 음성으로 감지를 켜고 꺼서 다시 확인한 두 결과 모두 요청 10개와 측정 10개를 구분해 출력했고 [앞서 대조한 구간](#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)과 같았다. 앱의 기본 빌드와 데스크톱 Whisper 빌드의 Cargo 의존성에는 측정 전용 feature가 없었다

## 2026-12-15 04:21 KST 한국어 낭독의 내용과 화면 표기 채점
[한국어 FLEURS test 원문](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv), [표본 순서](../../model_eval/data/eval_ids.json), [채점 명령과 기준 해시 계산법](../../model_eval/README.md#4-한국어-낭독의-내용과-화면-표기-채점)
- [속도 시험](#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)과 같은 파일 순서에서 모델 5개의 기존 전사와 정답을 대조했다. 당시 측정 설정은 MPS, float16, 한국어 지정, greedy였다. 첫 10개는 158.28초, [시간을 넘긴 경우에 쓰는 첫 5개](#2026-12-15-0332-kst-전사-속도-측정의-시간-한도)는 83.52초다. 현재 보관한 WAV 10개의 해시를 다시 계산해 감지 전후의 속도 시험 기록과 대조했다
- 10개 모두 원본 `raw_transcription`에 띄어쓰기와 문장부호가 있다. 각 모델의 오류 수와 글자 오류율(CER)은 내용만 채점한 값, 표기까지 포함한 값 순이다. 10개의 정답은 각각 542자와 748자, 첫 5개는 276자와 377자다
  - Qwen3-ASR 1.7B는 10개에서 14개(2.58%)와 35개(4.68%), 5개에서 3개(1.09%)와 12개(3.18%)
  - Qwen3-ASR 0.6B는 10개에서 17개(3.14%)와 39개(5.21%), 5개에서 5개(1.81%)와 14개(3.71%)
  - Whisper large-v3-turbo는 10개에서 17개(3.14%)와 49개(6.55%), 5개에서 6개(2.17%)와 21개(5.57%)
  - Whisper Small은 10개에서 29개(5.35%)와 55개(7.35%), 5개에서 15개(5.43%)와 26개(6.90%)
  - Whisper Base는 10개에서 55개(10.15%)와 84개(11.23%), 5개에서 32개(11.59%)와 43개(11.41%)
- Qwen 0.6B와 Whisper Turbo는 10개에서 내용 오류 수가 같았지만 발화별로는 Qwen이 2개에서 앞섰고 5개에서 같았고 3개에서 뒤졌다. 표기까지 채점하면 Qwen이 6개에서 앞서고 4개에서 같았다. 원문 전사가 완전히 일치한 발화는 1개였다
- 첫 5개는 같은 자료의 일부다. 이 낭독 표본으로 회의 성능, 휴대폰 속도, Silero 사용에 따른 오류 차이나 배포 모델을 결정할 수 없다. 기존 전사에는 당시 입력 WAV의 해시가 없다
- 같은 ID에 서로 다른 정답을 기록해도 각자 자기 정답을 맞히면 공통 오류율이 둘 다 0%로 나오던 현상을 재현했다. [기본 채점](../../model_eval/seamone_research/score.py)과 [모델 비교](../../model_eval/seamone_research/compare.py)가 정규화 전 정답과 길이를 대조한다. [고정 표본 채점](../../model_eval/seamone_research/bench_cer.py)은 모든 모델이 같은 오답을 정답으로 저장한 경우도 공개 원본과 대조해 거절한다
- 공개 자료에서 편집 거리를 별도로 계산해 모델 5개, 표본 수 2가지, 채점 기준 2가지의 오류 수와 분모, 오류율이 모두 같은지 확인했다. 정답·시간·순서 변경, 설정 누락이나 다른 판, 전사 누락·잘림·잘못된 값, 중복 지정 등 11가지 잘못된 입력은 모두 점수를 출력하지 않고 입력 파일을 보존했다
- 04:24 KST에 Opus 5.5 xhigh가 지적한 두 조건을 확인했다. [녹음 길이를 밀리초 단위로 반올림](../../model_eval/seamone_research/data.py)하면 16 kHz 기준 표본 100,001개가 100,000개로 계산될 수 있다. 이 판의 한국어 test 382개는 모두 표본 수가 16의 배수라 차이가 없었다. 원본 표본 수로 계산한 첫 5개와 10개의 해시도 일치했다. 다른 자료에 이 계산을 그대로 적용해 표본 수를 복원할 수 있다고 가정하지 않는다
- [Whisper와 Qwen의 전사 저장 전 처리](../../model_eval/seamone_research/transcribe.py)를 확인했다. 두 경로 모두 앞뒤 공백을 제거한다. 공백 하나를 맨 앞에 둔 합성 전사는 표기 오류가 1개 늘었지만 실제 비교한 전사 50건과 정답에는 앞뒤 공백이 없어 점수 차이가 없었다

## 2026-12-15 07:29 KST 한국어 낭독의 이름과 수량 표기
- [정답 원문과 녹음 길이](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv), [발화 순서](../../model_eval/data/eval_ids.json), [표현 목록과 채점 코드](../../model_eval/seamone_research/bench_terms.py), [실행 명령과 점수 읽는 법](../../model_eval/README.md#5-한국어-낭독에서-이름과-수량을-확인하는-방법)
- [영문자와 숫자열만 비교했을 때](#2026-12-10-0508-kst-한영-혼용과-이름숫자-표기)는 단위인 ‘cm’도 영문에 포함됐고 ‘사백 년’은 ‘400년’과 표기가 달라 불일치로 집계됐다. 이번에는 인명과 영문 이름을 골라 철자를 대조하고, 수량은 같은 값과 단위를 나타내는 표기를 목록으로 정했다. 발화 안에서 같은 분류의 표현을 나온 순서대로 한 번씩 짝지었다. 괄호 안은 짝지은 표현 중 띄어쓰기와 대소문자까지 같은 건수다
- Mac에서 MPS와 float16으로 저장한 전사를 사용했다. 첫 19개 발화(277.02초)에 인명 5건, 영문 이름 3건, 본문 수량 6건이 있다
  - Qwen3-ASR 1.7B에서 인명 5건(3건), 영문 이름 0건(0건), 수량 6건(5건)
  - Whisper large-v3-turbo에서 인명 3건(1건), 영문 이름 0건(0건), 수량 6건(5건)
  - Whisper Small에서 인명 2건(0건), 영문 이름 1건(0건), 수량 6건(4건)
  - Whisper Base에서 인명 0건(0건), 영문 이름 0건(0건), 수량 5건(3건)
  - Qwen3-ASR 0.6B에서 인명 4건(2건), 영문 이름 0건(0건), 수량 5건(3건)
- 첫 56개 발화(728.70초)에 인명 10건, 영문 이름 5건, 본문 수량 23건이 있다. 앞의 19개가 포함된다. Qwen 0.6B의 저장 전사는 19개뿐이라 이 비교에서 뺐다
  - Qwen3-ASR 1.7B에서 인명 8건(6건), 영문 이름 2건(2건), 수량 23건(17건)
  - Whisper large-v3-turbo에서 인명 7건(5건), 영문 이름 2건(2건), 수량 23건(13건)
  - Whisper Small에서 인명 3건(1건), 영문 이름 2건(1건), 수량 23건(17건)
  - Whisper Base에서 인명 0건(0건), 영문 이름 1건(1건), 수량 20건(14건)
- 첫 56개에서 수량을 같은 값으로 적은 건수는 Qwen 1.7B, Whisper Turbo와 Small이 같았다. Turbo는 날짜를 한글로도 적었다. 영문 이름 중 ‘ASUS Eee PC’를 온전히 적은 모델은 없었다. 한글 인명 ‘라카 싱’은 같은 발화에서 두 번 나와 두 건으로 셌다
- 괄호 속 치수 두 건과 환산 거리 한 건은 해당 발화를 처리한 어느 모델에서도 찾지 못했다. 실제로 소리 내어 읽었는지 확인하지 못해 따로 셌다. 전사기가 해당 음성을 놓쳤다고 단정할 수 없다
- 정답에 있는 아라비아 숫자열은 모두 목록의 표현으로 확인했다. Whisper Base의 전사에서는 다섯 숫자열이 표현과 연결되지 않았다. ‘400년정의’에는 ‘400년’이 있지만 뒤의 ‘정의’를 채점기가 조사로 인정하지 않았다. 나머지는 ‘1000년정까지’와 ‘3국’, 영문 뒤에 나온 숫자 1 두 개다. 다섯 건 전체를 잘못 쓴 값으로 해석할 수 없다
- Qwen 1.7B는 ‘시간당 6인치’에서 ‘6인치’를 남겼지만 앞말을 ‘시간 단기’로 적었다. 이 시험은 수량 표현만 세므로 문장의 뜻이 어긋나도 일치할 수 있다. 한글로 풀어 쓴 영문 이름이 같은 대상을 가리키는지도 판정하지 않는다
- 저장된 출력을 보며 허용할 표기를 정한 탐색 결과다. 정답에는 없는 새 이름과 수량 중 목록에 없는 것은 집계할 수 없다. 다음에는 같은 표현 목록을 미리 고정한 뒤 독립 자료로 확인한다. 한영 혼용 발화의 전환 지점과 실제 회의의 지칭 대상은 별도 평가로 남긴다
- [채점 시험](../../model_eval/tests/test_bench_terms.py)에서 정답·설정 불일치, 전사 잘림과 순서·중복, 어절 경계를 확인했다. 실제 전사에서도 56개 비교에 Qwen 0.6B를 넣거나 모델을 중복 지정하면 점수 없이 종료했다. 원본 목록과 모델 출력에서 표현 위치를 따로 찾아 두 표본의 36개 집계를 검산했다

## 2026-12-15 07:40 KST 수량을 잘못 나누는 사례
- [이름과 수량 비교](#2026-12-15-0729-kst-한국어-낭독의-이름과-수량-표기)의 첫 채점에서 ‘400년경에’와 ‘3월까지이다’의 두 수량이 빠졌다. 날짜 뒤의 조사와 어미를 구분하고, 정답에 있는 숫자열을 빠뜨리지 않았는지 따로 대조했다
- Opus 5.5 검토에서 ‘백 이십 명’의 뒷부분을 ‘이십 명’으로 센 사례와 붙여 쓴 날짜, 따옴표 및 범위 기호에 따른 오류를 확인했다. ‘- 15m’와 ‘15m / s’를 ‘15미터’와 같게 센 경우도 재현했다. [수정과 회귀 시험](../../model_eval/tests/test_bench_terms.py)에서 16개가 수정 전 실패하고 수정 후 통과했다
- 재검토에서 ‘열 두 번’ 중 ‘두 번’만 세는 문제, ‘십오일 두 번’ 중 날짜만 세는 문제, 범위 기호 ‘∼’를 놓치는 문제를 재현했다. 이미 찾은 항목의 끝에서 다음 수사 조각을 검색하되 앞 글자가 조사와 붙었는지 확인한다. 추가 시험 8개가 수정 전 실패하고 수정 후 통과했다
- 목록의 표기 77개로 만든 순서 있는 두 표현 조합 5,929개에서 각각 두 항목이 모두 남았다. 고유어 수사 조각이 앞에 달린 54가지 대조에서는 뒷부분만 따로 세지 않았다. 두 표본의 공개 전사 집계는 위 두 차례 경계 수정 전후에 동일했다

## 2026-12-15 07:45 KST 날짜 범위 뒤에 나오는 횟수
- [수량 경계 수정](#2026-12-15-0740-kst-수량을-잘못-나누는-사례)을 검토할 때 날짜 범위를 한글로 적은 ‘십사일∼십오일 두 번’에서 ‘두 번’을 놓치는 사례를 찾았다. 아라비아 숫자로 적은 ‘14∼15일 두 번’에서는 횟수를 셌다
- [표현을 찾는 반복문](../../model_eval/seamone_research/bench_terms.py)에서 평가 대상에서 빠진 범위의 끝을 지나 다음 표현을 찾는다. 범위 안의 아라비아 숫자열은 미분류 수에 더한다. [한글과 숫자 대조](../../model_eval/tests/test_bench_terms.py)에서 네 사례 중 한글 두 사례가 수정 전에 실패했고, 고친 뒤 모두 통과했다
- ‘25~30년 - 15일’처럼 대시로 이어진 두 수량은 범위와 별도 음수 표기를 구분할 수 없어 둘 다 제외한다. 쉼표로 구분된 음수 등 양쪽 경계가 분명한 7,700가지 조합에서는 가운데 표현을 세고 양쪽 미분류 숫자열 수를 확인했다
- 수정 뒤 첫 19개와 56개 발화의 [이름과 수량 집계](#2026-12-15-0729-kst-한국어-낭독의-이름과-수량-표기)는 바뀌지 않았다. [공개 시험 원문](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv)과 모델 전사의 표현 위치를 대조한 36개 집계 결과가 모두 일치했다

## 2026-12-15 08:22 KST 한영 혼용 발화의 정답 대조
[HiKE 논문](https://aclanthology.org/2026.findings-eacl.33/)과 [공개 시험본](https://huggingface.co/datasets/thetaone-ai/HiKE/tree/255609b24005e1fcce3f8b3a452260aaf2872cc9), [평가 코드](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/main.py#L77-L118), [고정 버전의 전환 위치 채점기](https://github.com/enesyugan/PIER-CodeSwitching-Evaluation/blob/e3436cd269a6c3e89495d16f0376877c936ebd1e/jiwer/process.py#L697-L763)를 대조했다. [실행 방법과 두 지표](../../model_eval/README.md#6-hike-한영-혼용-전사-채점)를 기록했다.

- 공개 Parquet에서 음성 열을 건너뛰고 정답과 메타데이터를 읽었다. 1,121개 발화의 ID는 모두 달랐고, 단어 단위 457개, 구 단위 607개, 문장 단위 57개였다. 이 중 583개에 외래어 대응표가 있었다. 원문에 표시된 전환 위치에는 한국어와 영어를 합쳐 5,787개 어절이 있었다
- `text_normalized`를 전사로도 사용했다. 외래어 치환을 끄면 혼합 오류율(MER)과 전환 위치 오류율(PIER)은 모든 발화에서 0%였다. 기본 치환을 켜면 평균 MER은 0.0154%(오류가 있는 발화 3개), 평균 PIER은 1.2124%(41개)였다. 단어 단위 발화 11개, 구 단위 발화 30개에서 전환 오류가 생겼다
- [공개 코드의 전처리](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/utils.py#L26-L63)는 치환 뒤 전사 쪽의 대문자를 소문자로 바꾸고 영문·숫자 뒤 한글을 띄워 전환 위치를 채점한다. 띄어쓰기와 대소문자 처리를 하나씩 적용해 확인한 결과 41개 중 38개는 띄어쓰기만, 1개는 대소문자만, 2개는 두 조건에서 모두 전환 오류가 생겼다. 한 태그 안의 외래어 한 개가 두 단어로 바뀌어 기본 치환 후 전환 위치의 정답은 5,788개 어절이 됐다
- 이 수치는 채점 절차를 확인한 결과다. 실제 모델이 다르게 전사하면 같은 현상이 다른 위치에서 나타나거나 사라질 수 있다. 모델별 기본 점수와 치환을 끈 점수를 나란히 기록한다. 같은 음성을 처리한 Cohere, Qwen과 Whisper의 전사 결과가 아직 없어 모델 간 우열은 판단하지 않았다

## 2026-12-15 08:26 KST 전환 위치의 특수 공백과 모델별 입력 검증
[혼합 오류율의 분리 단위](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/metrics/mer.py)와 [전환 위치 채점기의 공백 처리](https://github.com/enesyugan/PIER-CodeSwitching-Evaluation/blob/e3436cd269a6c3e89495d16f0376877c936ebd1e/jiwer/transforms.py#L150-L179), [HiKE의 라이브러리 버전](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/requirements.txt)을 확인했다.

- 특수 공백으로 대조 범위를 넓히고 Opus가 지적한 줄바꿈 방지 공백 사례를 재현했다. 예를 들어 `함께 talk는 끝`에서 `는`과 `끝` 사이를 줄바꿈 방지 공백 하나로 바꾸고 `talk`와 `는`을 채점하면 전환 위치 두 곳 중 한 곳이 틀린다. 처음에는 두 곳 모두 맞게 셌다. [채점기](../../model_eval/seamone_research/bench_hike.py)가 전체 음절·단어와 전환 어절을 분리할 때 각각 원본의 공백 처리 방법을 쓰도록 고쳤다
- 정답 1,121개마다 원문, 빈 전사, 영문 대문자와 구두점, 일부 누락, 삽입, 부분 문자열, 특수 공백 3종, 외래어 역치환, 줄바꿈과 잡음 표시, 기호와 수량을 포함한 합성 입력 12종을 만들었다. 치환을 켜고 끈 26,904개 조합 가운데 수정 전에는 특수 공백을 넣은 6,726개 조합에서 차이가 났고, 수정 후 발화별 두 오류율과 두 분모가 모두 일치했다
- 비교 기준은 HiKE와 같은 JiWER 4.0.0, RapidFuzz 3.14.1, regex 2025.9.18로 원본 계산 과정을 따로 구현한 결과다. Seamone은 JiWER 4.0.0, RapidFuzz 3.14.6, regex 2026.11.19를 사용했다. 공개 저장소의 전사 프로그램 전체나 모델을 실행하지 않았다
- [회귀 시험](../../model_eval/tests/test_bench_hike.py)과 별도로 시험본 크기의 파일 두 개를 함께 채점했다. 정답을 그대로 넣은 파일은 [정답 대조](#2026-12-15-0822-kst-한영-혼용-발화의-정답-대조)와 일치했다. 발화 순서를 거꾸로 하고 모두 빈 문자열을 넣은 파일은 두 설정과 모든 분류에서 두 오류율이 모두 100%였다. 두 번째 파일에서 발화 하나를 빼면 종료 코드 2로 멈추고 첫 번째 파일의 점수도 출력하지 않았다. 입력 파일 해시가 유지됐다

## 2026-12-15 09:21 KST 한국어 소음 녹음 쌍의 채점
[AI Hub 소음 환경 음성인식 데이터의 파일 구성과 라벨 예시](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=568&topMenu=100)를 [두 녹음의 채점 기준](../../model_eval/README.md#7-한국어-소음-녹음-쌍-비교)과 대조했다.

- 휴대폰과 녹음장치를 나눠 음성 위주 녹음과 소음 혼합 녹음의 글자 오류율 차이를 구한다. 한 모델이라도 한쪽 전사가 없으면 모든 모델의 비교에서 그 발화를 빼고 누락 수를 남긴다. [입력 대조와 집계 시험](../../model_eval/tests/test_bench_noise.py)에서 빈 전사는 삭제 오류로 세고 전사 행이 없는 경우와 구별했다
- 공개 예시의 라벨 버전은 `1.0`이다. 예시에서 생략 표시를 제외하고 보이는 발화 하나의 원문과 시각을 사용했다. 한쪽 전사는 정답과 같게 만들고 다른 쪽에서 한 글자만 빼자 114글자 중 1개 오류로 차이는 0.8772%p였다. 녹음 하나라 표준오차는 계산하지 않았다
- 합성 녹음 28건의 발화 164개로 가상 모델 세 개의 전사 770행을 만들었다. 세 모델에 두 조건이 다 있는 발화는 49개였고 115개는 제외됐다. 장치별 두 집단과 장치 및 소음 조합별 여덟 집단 중 하나에는 공통 발화가 없어 점수가 없었다. 나머지 아홉 집단에서 모델별 두 오류율과 그 차이, 녹음별로 묶은 표준오차 108개 값이 별도로 구현한 편집 거리와 분수 계산 결과와 일치했다. 모델 순서를 뒤집어도 결과가 같았고 입력 파일 45개의 해시가 유지됐다
- 실제 배포 자료에 나온 녹음 쌍이나 Qwen, Cohere, Whisper의 전사를 확보하지 못했다. 공개 예시에는 `_SD.wav` 경로만 나온다. 실측 전에 같은 폴더에서 접미사만 `_SN.wav`로 바꾼 파일이 같은 시각의 같은 발화인지 확인하고 라벨 버전을 기록한다. 누락 수는 제공한 시험용 라벨 안에서만 알 수 있다. 학습과 평가에 같은 화자나 세션이 섞이지 않았는지도 자료를 준비할 때 확인한다

## 2026-12-15 10:20 KST 지역별 표준어와 방언 발화 비교
[AI Hub 제주 방언 발화의 어절 표지](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=121&topMenu=100)와 [ThakiCloud가 나눈 두 평가 집단](https://huggingface.co/ThakiCloud/Thaki-ASR-KO-Dialects-v1/blob/ec32ba9a07f327103486f6ef02fe6fc33ceab94f/MODEL_CARD.ko.md#12-방언형-발화와-표준형-발화)을 확인하고 [지역별 채점 명령](../../model_eval/README.md#8-지역별-표준어와-방언-발화-비교)을 추가했다.

- 강원, 경상, 전라, 제주, 충청 자료의 공개 명세와 예시 이미지를 대조했다. 화자 번호는 녹음마다 다시 쓸 수 있고, 녹음 장치는 공개 명세만으로 확인할 수 없다. 녹음별 화자 수와 한 녹음에서 표준어와 방언 표현을 모두 쓴 화자 수를 센다. 녹음 장치를 알 수 없는 자료는 `미상`으로 구분한다
- 제주와 충청의 예시 이미지에서 보이는 세 발화의 필드를 직접 옮기고, 파일을 구성하는 데 필요한 녹음 정보와 시험용 전사를 만들었다. 어절 표지가 끝까지 나온 두 발화의 정답을 복사하면 오류가 없었다. 한 글자를 빼자 제주 10글자에서 10%, 충청 21글자에서 4.76%였다. 어절 목록이 중간에 잘린 제주 발화는 분류할 수 없는 한 건으로 남겼다. 원본 배포 파일을 읽은 결과와 구별한다
- 별도로 합성 녹음 45건과 가상 모델 세 개의 전사 923행을 만들었다. 발화 352개 중 어절 표지가 불충분한 79개, 한 모델 이상에서 전사 행이 빠진 92개를 빼고 표준어 64개와 방언 포함 117개를 비교했다. 다섯 지역과 녹음 장치 세 조건에 걸쳐 공통 발화가 있는 집단의 모델별 점수 87개와 표준어 대응문 일치 수가 별도로 계산한 값과 일치했다. 자료와 모델 순서를 뒤집어도 같은 결과가 나왔고 입력 파일 48개의 해시는 유지됐다
- [회귀 시험](../../model_eval/tests/test_bench_dialect.py)과 별도로 사용법에 적은 명령을 실행했다. 표준어 대응문을 출력한 합성 전사는 세 글자 중 두 글자가 달라 오류율 66.67%였고 원문을 출력한 전사는 0%였다. 두 번째 모델이 다른 시작 시각을 제출하면 종료 코드 2로 멈추고 첫 번째 모델 점수도 출력하지 않았다
- [ThakiCloud가 공개한 결과](https://www.thakicloud.com/tech-blog/en/llmops/thaki-asr-ko-dialects-v1-release/)는 별도 시험셋에 대한 외부 참고값이다. 실제 시험 녹음과 발화별 정답, 모델 전사가 없어 그 점수를 재현하지 않았다. 향후 같은 자료에 Qwen, Cohere, Whisper를 실행하고 집단별 누락과 화자 구성 차이를 함께 확인한다

## 2026-12-15 10:28 KST 문장 일부의 방언 어절 변환
[문장 일부의 방언 어절 판정 기준](../../model_eval/README.md#8-3-문장-일부만-표준어로-바뀐-경우)과 [어절 정렬 구현](../../model_eval/seamone_research/dialect_words.py)을 추가했다.

- Opus 검토에서 지적한 사례를 재현했다. 원문이 ‘오늘 집드레 가’이고 전사가 ‘오늘 집으로 가요’이면 표준어 대응문과 문장이 완전히 일치한 횟수는 0이지만 ‘집으로’로 바뀐 어절은 1개다. 기존 글자 오류율 50%는 그대로다. 어절의 표준어 필드가 잘못된 두 경우도 [시험](../../model_eval/tests/test_bench_dialect.py)에 넣었다
- 원문 1~4어절과 전사 0~4어절로 만든 합성 문장 3,630쌍에서 어절 순서를 지키는 모든 대응을 열거해 최적 정렬을 비교했다. 11,858곳 중 원문 유지 3,536곳, 표준어 치환 934곳, 다른 표현 1,452곳, 삭제 474곳, 위치나 삭제 여부를 확정할 수 없는 곳 5,462곳이 모두 별도 계산과 일치했다
- [지역별 합성 자료](#2026-12-15-1020-kst-지역별-표준어와-방언-발화-비교)의 표준어 대응문에서 공백을 뺀 채 처음 검산했을 때, 원문과 대응문의 어절 수가 달라 판정을 보류했다. 공백만 바꾼 두 입력을 비교하니 가상 모델 3개와 방언 발화 117개에 해당하는 351곳에서 어절 판정 가능 여부만 달라졌다. 글자 오류율 87개와 문장 전체 일치 수는 그대로였다

## 2026-12-15 11:25 KST 앞선 소리에 따라 달라지는 짧은 대답의 감지
[세 단어의 원본과 라이선스](issue_log.md#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화), [한국어 낭독 10개의 원본과 순서](issue_log.md#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령), [발화 감지기](../../crates/seamone-asr/src/speech.rs), [언어와 발화 감지 비교 명령](../../model_eval/README.md#9-한국어-발화-구간에서-언어-설정과-발화-감지-비교)

- ‘네’, ‘예’, ‘그래’ 원본의 SHA-1을 기존 자료와 대조한 뒤 FFmpeg 9.1로 16 kHz mono PCM16으로 변환했다. 각 파일의 샘플 수는 15,488개, 11,093개, 13,227개다. 12초 무음의 2초, 6초, 10초부터 단어를 하나씩 넣고 단어 파일 시작부터 끝까지를 기준 구간으로 두었다. 실제 발음에 앞뒤 무음도 포함될 수 있다
- 원래 진폭, 10분의 1, 100분의 1로 각각 정수 반올림한 세 파일에서 Silero가 일부라도 남긴 단어는 각각 3개, 3개, 1개였다. 가장 작은 소리에서는 ‘네’만 남았다. 각 파일에서 감지기가 고른 전체 샘플은 41,600개, 41,088개, 13,696개였다
- 세 파일을 큰 소리부터 차례로 연결하니 18초의 ‘예’도 빠졌다. 같은 36초 파일의 첫 12초만 무음, 진폭 100분의 1, 10분의 1, 원래 진폭으로 바꿨다. 18초부터의 ‘예’는 매번 원래 진폭의 10분의 1이고 샘플 범위는 [288000, 299093)이다. 이 구간에서 남은 샘플은 앞의 세 조건에서 각각 10,560개, 마지막 조건에서 0개였다. 이 단어의 PCM16 바이트 SHA-256은 `cac366a81e7e61a3ae3eaca82beef8b7ab528a5e2abea23a48c006a62a7f1e53`이다
- 앞 12초의 세 단어 중 원래 진폭으로 한 단어 또는 두 단어만 남긴 여섯 조건도 대조했다. ‘예’만 앞에 남긴 조건에서 18초의 ‘예’가 10,560개 남고, 나머지 다섯 조건에서는 0개였다. 앞에 무음만 0, 1, 2, 4, 6, 8, 10, 12, 14, 16, 18, 20, 24초 넣어 위치를 바꾼 13개 조건에서는 각각 10,432~11,093개가 남았다. 앞선 발화가 이 사례의 감지에 영향을 준다. 감지기 내부의 원인과 자연 회의의 누락률은 확인하지 못했다
- 세 파일 뒤에 3초 합성 잡음(Python 3.12의 `random.Random(1107).randint(-500, 500)`), 2초 무음, 한국어 FLEURS 낭독 10개와 각 낭독 뒤 1초 무음을 넣었다. 209.28초 중 116.168초가 남았다. 낭독은 10개 모두 일부 남았고, 짧은 말은 9개 중 6개가 일부 남았다. 발화가 없는 소음은 남지 않았고 무음 29구간 중 4구간은 앞뒤 여유를 포함해 6,528샘플이 남았다. 이 수는 전사기가 무음에 글자를 썼다는 뜻이 아니다
- Mac CPU에서 실제 Silero v5.1.2와 모의 전사기를 사용했다. 네 파일의 76구간에서 [기존 발화 감지 범위 측정](../../crates/seamone-runtime/examples/measure_vad.rs)과 새 명령의 집계를 선택한 샘플 위치로 다시 대조했다. 실제 Whisper를 이용한 한국어 지정과 자동 감지의 우열, 실제 회의에서 글자가 얼마나 빠지는지는 아직 알 수 없다

## 2026-12-15 11:35 KST 짧은 입력과 네 조건의 채점
[Whisper 입력 검사](../../crates/seamone-asr/src/whisper.rs), [whisper.cpp v1.8.3의 창 크기와 이동 간격](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/include/whisper.h#L33-L35), [프레임 수 계산](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/src/whisper.cpp#L3189-L3208), [언어 감지에서 시작 시각을 확인하는 조건](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/src/whisper.cpp#L4030-L4037), [언어 감지와 최소 길이 판정 순서](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/src/whisper.cpp#L6812-L6849), [구간 비교](../../crates/seamone-runtime/examples/benchmark/regions.rs), [채점기](../../model_eval/seamone_research/bench_vad.py)

- Silero가 고른 범위를 정답 경계에서 자르거나 녹음을 60초씩 읽으면 마지막에 한 샘플만 남을 수 있다. 고정한 whisper.cpp는 음성의 멜 프레임이 10개 미만일 때 글자를 만들지 않는다. 언어 감지는 이 검사보다 앞서므로 1~40샘플로 프레임이 0개가 되면 자동 감지에서 실패할 수 있다
- 빌드에 쓰인 소스 두 파일의 SHA-256이 위 버전과 일치했다. 첫 프레임에 200샘플, 이후 프레임마다 160샘플을 더하는 식으로 10프레임에 필요한 최소 길이는 1,640샘플이다. 1~960,000샘플에서 원본 정수식과 이 경계의 판정이 일치했다. 이는 Whisper의 계산 조건이며 Silero가 말을 고르는 기준은 그대로다
- 빈 입력, 숫자가 아닌 값, 범위 밖 표본은 계속 거절한다. 유효한 조각이 1,640샘플보다 짧으면 빈 전사를 반환하고 다른 조각은 원래대로 처리한다. 수정 전 짧은 입력도 디코더를 호출한 두 시험이 실패했다. 수정 후 1,639샘플까지 호출하지 않고, 1,640샘플부터 디코더 오류를 전달하며, 60초 뒤에 한 샘플이 남아도 앞 문장의 원본 시각이 유지됨을 모의 디코더로 확인했다
- 네 조건은 언어 자동 감지와 한국어 지정 각각에서 Silero를 끄고 켠다. 18개 합성 시험의 1,494구간에서 얻은 전사 5,976개를 별도 계산과 대조했다. 발화 전체와 짧은 말의 글자 오류율 144개, 발화 누락과 비발화 출력의 증감이 일치했다. WAV와 정답이 다르거나 구간, 채널, 표본율 등이 잘못된 입력 16개는 모두 점수 없이 거절했다
- 연구 시험 첫 실행에서 모델 해시를 빈 문자열로 준 시험이 형식 오류 문구를 기대해 실패했다. 빈 값과 형식 오류를 따로 시험했다. 전체 Clippy에서 빈 결과 비교 방식도 바로잡았다. Opus 5.5 xhigh의 후속 검토에서는 추가 결함이 없었다
- 실제 Whisper의 인식률과 자연 회의의 무음 오인식은 아직 측정하지 않았다. 정답 경계에서 미리 자른 결과와 긴 회의 전체를 연속 처리하는 결과를 따로 비교해야 한다

## 2026-12-15 12:27 KST 낮은 음량의 한국어 발화와 환경음 감지
[비교 명령과 집계 기준](../../README.md#작은-소리를-키우기-전후의-감지-범위-비교), [원본 감지기](../../crates/seamone-asr/src/speech.rs), [선택한 샘플의 합집합 계산](../../crates/seamone-runtime/examples/benchmark/regions/gain.rs), [10배 증폭 조건을 정한 첫 비교](#2026-12-15-0124-kst-기준-발화에서-남은-샘플-측정)

- Mac CPU에서 같은 녹음을 원본과 증폭본으로 각각 새 Silero v5.1.2에 넣었다. 한쪽에만 남은 시간과 양쪽에서 모두 빠진 발화를 따로 셌다. 감지 전처리가 실제 말소리를 덜 자르는지 보려는 실험이다. 앞뒤 여유와 단어 파일 자체의 무음도 포함되므로 한 샘플이라도 남은 단어를 인식 성공으로 세지 않는다
- [짧은 대답과 낭독을 합친 209.28초 시험 녹음](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지)에서 선택한 길이는 원본 116.168초, 증폭본 117.592초, 합집합 118.296초다. 짧은 대답 9개 중 원본에서 전부 사라진 3개 가운데 18초의 ‘예’와 34초의 ‘그래’는 증폭 후 각각 10,560개와 11,968개 샘플이 남았다. 30초의 ‘예’는 두 번 모두 빠졌다
- 같은 녹음에서 증폭본에만 있는 발화는 1.980초, 무음은 0.148초였다. 원본에서만 잡힌 발화도 0.704초 있었다. 두 결과를 합치면 원본 감지기가 골랐던 부분을 모두 유지하지만, 감지기를 두 번 돌리고 전사 입력도 2.128초 늘어난다

### 한국어 발화에 섞은 소음의 영향
[세 화자의 공개 원본과 라이선스](#2026-12-15-0124-kst-다른-단어로-본-화자-거리와-겹말), [Karol J. Piczak의 ESC-10 환경음과 이용 조건](https://github.com/karolpiczak/ESC-50/blob/33c8ce9eb2cf0b1c2f8bcf322eb349b6be34dbb6/README.md#license), [시험 파일 목록의 기준](https://github.com/karolpiczak/ESC-50/blob/33c8ce9eb2cf0b1c2f8bcf322eb349b6be34dbb6/meta/esc50.csv)

- 공개 단어를 ‘구조, 가수, 가르다, 결국, 가족, 가두다, 교수, 가나, 가리다, 가슴, 가위, 가르치다, 걸리다, 가방, 가루’ 순서로 놓았다. FFmpeg 9.1로 16 kHz mono PCM16으로 변환하고 기존 WAV 해시와 대조했다. 4초마다 첫 1초 뒤에 파일 전체를 넣고 그 범위를 짧은 말로 표시했다. 단어 사이에는 무음을 넣었다
- 각 샘플을 원래 진폭의 1/100로 줄이고 반올림한 60초 녹음에서 원본 감지기는 15개 중 9개를 통째로 놓쳤다. 합집합에서는 15개 모두 일부 이상 남았다. 단어 파일의 총 229,673개 샘플 중 남은 비율은 원본 36.8%, 증폭본 94.3%, 합집합 95.6%였다. 원본에 합집합을 적용하면 단어 구간 중 135,061개 샘플과 무음 12,779개 샘플이 새로 남았다. 증폭본만 썼다면 기존 단어 구간에서 3,072개 샘플이 빠졌다
- ESC-10의 빗소리 [1-17367-A-10.wav](https://github.com/karolpiczak/ESC-50/blob/33c8ce9eb2cf0b1c2f8bcf322eb349b6be34dbb6/audio/1-17367-A-10.wav)와 시계 소리 [1-21934-A-38.wav](https://github.com/karolpiczak/ESC-50/blob/33c8ce9eb2cf0b1c2f8bcf322eb349b6be34dbb6/audio/1-21934-A-38.wav)를 같은 형식으로 변환했다. 각각 최대 절댓값을 PCM16 정수로 100 또는 400에 맞춰 반올림한 뒤, 5초 파일을 12번 이어 앞의 60초에 더했다. 두 소리의 최대 절댓값이 같아도 평균 에너지는 다를 수 있다
- 소음의 최대 절댓값이 100이면 빗소리와 시계 소리 모두 원본에서 9개가 빠졌고 합집합에서는 모두 일부 이상 남았다. 400이면 빗소리에서 11개 중 2개만 다시 잡혀 9개가 여전히 빠졌다. 단어 구간의 샘플 중 남은 비율은 27.4%에서 38.1%로 늘었다. 시계 소리에서는 14개 중 11개가 다시 잡혀 3개가 빠졌고, 남은 샘플 비율은 6.2%에서 68.6%로 늘었다. 소음만 같은 크기로 반복한 네 대조 녹음에서는 두 감지 결과 모두 빈 구간 목록이었다
- 같은 15단어를 원래 진폭, 1/10, 1/100으로 각각 한 차례씩 배치했다. 세 묶음의 순서를 큰 소리부터, 작은 소리부터, 원래 진폭과 1/100과 1/10 순서로 바꿨다. 세 녹음 모두 원본에서 45개 중 9개가 빠졌고 합집합에서는 모두 일부 이상 남았다. 원래 진폭부터 작아지는 순서로 단어 앞에 0.25초의 무음만 둔 경우에는 원본에서 2개가 빠졌고 합집합에서는 모두 일부 이상 남았다

### 소리만 있는 녹음과 채점 검증
- ESC-10에서 `esc10=True`이고 `fold=1`인 행을 파일 이름순으로 정렬해 각 종류마다 `src_file`이 다른 첫 두 파일씩 골랐다. CSV와 20개 원본의 Git 객체를 위 버전과 대조했다. 파일 하나에 5초이며, 변환한 원래 크기의 소리와 최대 절댓값을 1,024에 맞춘 소리를 파일별로 따로 검사했다. 20개 합계 100초 중 원래 크기에서 3.840초가 선택됐고 합집합에서는 3.872초였다. 1,024에 맞추면 원본은 0초, 합집합은 아기 울음과 재채기에서 각 0.632초씩 총 1.264초였다. 환경음 분류 표지는 녹음 내 모든 시간에 사람 말이 없다는 보증이 아니다
- 합성 대조 파일은 16 kHz PCM16으로 만들었다. 5초 무음, 진폭 360인 60 Hz 정현파 10초, 2초 무음, 300 Hz와 4 Hz 정현파의 곱에 420을 곱한 소리 10초, 2초 무음, 0.5초마다 220, 330, 440, 550 Hz 순서로 반복하는 진폭 700의 정현파 20초, 1초 무음, 0.2초마다 첫 샘플만 3,000이고 나머지는 0인 소리 10초, 끝에 무음 16,001개 샘플을 차례로 넣었다. 정현파는 매 구간에서 위상 0으로 시작했고 값을 가장 가까운 정수로 반올림했다
- 두 정현파를 곱한 10초 중 원본 감지기는 9.964초를 선택했다. 주파수를 바꾼 20초는 원본에서는 선택되지 않았고 증폭 후에는 0.720초가 선택됐다. 이처럼 말이 없는 음성도 전사 입력에 들어갈 수 있으므로 발화 누락과 별도로 집계한다
- 7개 녹음의 598개 기준 구간을 기존 감지 명령과 샘플별 포함 여부로 독립 검산했다. 별도로 감지 경계와 그 앞뒤 한 샘플, 임의 위치로 나눈 1,873개 표시 구간과 313개 미표시 구간에서 합계와 종류별 수치가 일치했다. 잘못된 입력 16개는 모두 거절했다. 알 수 없는 구간 종류를 오류에 그대로 출력하던 문제는 위치만 표시하도록 수정해 입력값이 노출되지 않는지 확인했다
- 현재 제품 감지 기준은 유지한다. 같은 조건의 실제 회의에서 전사 정확도, 비발화 구간의 잘못된 글자 출력, 전체 처리 시간과 기기 부담을 확인한 뒤 도입 여부를 판단한다

## 2026-12-15 12:36 KST 단어 구간의 신호 대 잡음비를 맞춘 대조 시험
[ESC-10 자료 목록](https://github.com/karolpiczak/ESC-50/blob/33c8ce9eb2cf0b1c2f8bcf322eb349b6be34dbb6/meta/esc50.csv)에서 빗소리 `1-17367-A-10.wav`와 `1-21189-A-10.wav`, 시계 소리 `1-21934-A-38.wav`와 `1-21935-A-38.wav`를 썼다.

- 최대 절댓값을 400으로 맞춘 앞의 녹음에서 실제 신호 대 잡음비(SNR)는 빗소리 -2.18 dB, 시계 소리 +2.57 dB였다. 두 소리의 종류와 세기가 동시에 달라지므로 전력비를 따로 맞췄다
- 같은 15개 단어를 썼다. 각 배경음을 0초, 0.25초, 0.5초부터 시작해 끝에서 처음으로 이어 60초를 채웠다. 단어 파일에 해당하는 총 229,673개 샘플에서 말소리의 제곱합을 S, 배경음의 제곱합을 N으로 두었다. 배경음 전체에 `sqrt(S / N) * 10^(-목표dB / 20)`을 곱해 가장 가까운 정수로 반올림한 뒤 말소리에 더했다. 전체 단어 구간의 전력비를 맞춰도 단어마다 배경음이 겹치는 순간과 세기는 다르다
- 목표 SNR은 +10, +5, 0, -5 dB다. 배경음 4개, 시작 위치 3개, 전력비 4개를 조합한 48개 녹음과 각 녹음에서 말소리만 뺀 48개 대조 녹음을 만들었다. 48개 혼합음 각각에서 대조음을 뺀 결과는 원래 작은 말소리와 샘플마다 같았다. 같은 종류와 전력비에서 6개 녹음에 있는 단어 구간은 90개다. 같은 15개를 여섯 번씩 재사용한 결과다
- 반올림한 뒤 목표와 실제 SNR의 차이는 모두 0.003 dB 미만이었다. 빗소리에서 통째로 빠진 단어 수는 +10 dB에서 90개 중 54개에서 1개로, +5 dB에서 60개에서 16개로, 0 dB에서 65개에서 48개로, -5 dB에서 68개에서 63개로 줄었다. +10 dB에서 합집합은 단어 파일 외부의 소리도 6개 녹음에서 총 7.572초 더 남겼다
- 시계 소리에서는 같은 순서로 90개 중 64개에서 22개, 70개에서 36개, 75개에서 44개, 81개에서 60개로 줄었다. 첫 시계 소리의 +10 dB 조건에서 시작 위치를 0초, 0.25초, 0.5초로 바꾸면 합집합에서도 15개 중 각각 1개, 7개, 0개가 빠졌다. 같은 크기의 소음을 더해도 말과 소리가 겹치는 시점에 따라 결과가 달랐다
- 배경음만 있는 48개 대조 녹음의 총 2,880초 중 원본 감지기는 아무 구간도 선택하지 않았다. 증폭본에서는 `1-21934-A-38.wav`를 사용한 대조 녹음 6개에서 7.712초를 선택했다. 같은 조합에 말소리를 넣었을 때 새로 남은 단어 구간 31개의 선택된 샘플과 대조 녹음에서 고른 샘플의 위치는 겹치지 않았다. 이 대조만으로 남은 구간에서 실제 발음이 정확히 전사될지는 알 수 없다
- 증폭은 말소리와 잡음을 동시에 키운다. 소음이 약할 때 놓쳤던 구간을 일부 보완할 수 있지만, 신호 대 잡음비 자체는 좋아지지 않는다. 위 수치는 이 15개 단어와 네 배경음에서 측정한 감지 범위로, 일반 회의의 전사 정확도를 나타내지 않는다

## 2026-12-15 16:23 KST 한 마이크의 겹말과 화자별 전사 누락
[평가 입력과 해석](../../model_eval/README.md#10-한-마이크로-녹음한-겹말에서-빠진-전사-찾기), [원본 시각과 화자별 시간 계산](../../model_eval/seamone_research/overlap_timeline.py), [채점 시험](../../model_eval/tests/test_bench_overlap.py), [공개 단어 원본과 라이선스](#2026-12-15-0124-kst-다른-단어로-본-화자-거리와-겹말)

- [화자 두 명이 말을 겹쳐 하는 검수 예시](../0005-2026_11_19-record_transcribe_edit/quick_review_design.md#4-2-화자-정보가-있는-파일의-설계)를 기존 발화 감지 비교기에 넣으면 정답 구간 중첩으로 거절한다. 한 구간에 정답 하나를 두는 그 시험은 유지하고, 겹말은 화자별 전사를 따로 받는 명령에서 확인한다. 두 번째 사람의 전사만 빠지면 녹음 시계에 비는 시간은 0.3초, 그 사람에게 빠진 시간은 겹말 1.4초를 포함한 1.7초였다
- 공개 발음 파일 ‘가슴’(HappyMidnight), ‘가위’(CHK2605), ‘가루’(호로조)의 원본 SHA-1과 변환한 16 kHz mono PCM16 WAV의 SHA-256을 이전 시험과 대조했다. 22초 무음의 312,000번째 샘플부터 4,000샘플 간격으로 세 파일을 놓고 각 시점의 합을 3으로 나눠 가장 가까운 정수로 반올림했다. 합성 WAV의 SHA-256은 `a549254b1b45d56c1d67ea7c4a7e28a975663b75ea62b7bc2f1b49925558a549`다. 세 발음 파일의 길이는 18,219개, 12,629개, 14,336개 샘플이었다. 파일 안의 무음도 포함해 배치한 길이를 시간 정답으로 썼다
- 전사를 미리 구성한 여섯 조건에서 세 파일 중 하나라도 놓인 시간은 22,336샘플, 두 개 이상 겹친 시간은 14,219샘플이었다. 모두 맞힌 대조군에서 화자별 누락과 같은 화자의 전사 줄 중첩은 0이었다. 전사를 모두 지우면 22,336샘플 전체가 비었다
- 가운데 ‘가위’만 빼면 전사 없는 시간은 0이지만 두 번째 화자에게는 12,629샘플이 빠졌다. 이때 ‘가슴’을 두 줄로 복제하면 첫 화자의 전사 중첩은 18,219샘플이 되고 두 번째 화자의 누락은 그대로였다. ‘가위’의 화자만 지우면 그 12,629샘플은 미확정이고 모든 화자의 글자 오류율은 계산하지 않았다. ‘가위’를 ‘가게’로 바꾸면 시간 누락은 0이고 두 글자 중 한 글자가 틀렸다
- 녹음 한 건마다 실제 출력과 모의 출력의 구분, 녹음 해시, 정답 및 전사 파일 해시를 남긴다. 모든 조건은 `is_mock=true`였다. 1~5명으로 구성한 10,000개 구간 배치(난수 시드 161207)를 204,644개 샘플 위치에서 직접 센 값과 대조해 모든 시간 항목이 일치했다. 실제 회의에서는 한 마이크로 녹음한 음성과 사람이 확인한 양쪽 발화의 시각, 화자 번호의 대응이 필요하다. 음성 분리나 전사 모델의 성능은 아직 측정하지 않았다
- 2시간 17초의 모의 시간표를 따로 만들었다. 1초마다 한 사람은 앞 0.75초, 다른 사람은 뒤 0.5초에 말하도록 두고 14,434개 발화의 전사를 역순으로 넣었다. 2시간 지점에서 첫 사람의 줄을 두 번 넣고 다른 사람의 줄을 빼면 전사 중첩 0.75초, 두 번째 사람의 단독 발화 누락과 겹말 누락이 각각 0.25초였다. 긴 녹음을 실제로 전사한 시험은 아니다
- 16:28 KST에 Opus 5.5 xhigh의 지적을 반영해 검증을 마쳤다. 정답에 없는 화자 번호가 붙은 빈 전사가 입력 검사를 통과하는 문제를 재현하고, 글을 거르기 전에 번호를 대조하도록 고쳤다. 재검토에서 추가 결함은 없었다. [회귀 시험](../../model_eval/tests/test_bench_overlap.py#L190)에는 발화 밖과 겹말 안에 놓은 빈 줄을 모두 포함했다. 겹말 시험 43개를 포함한 `make -C model_eval test` 411개, `make check-architecture` 167개가 통과했다. 마지막에 시험 입력만 늘린 뒤에는 평가 전체와 `make check-comments`를 확인했다

## 2026-12-15 17:29 KST 긴 전사 경계의 글자 누락과 반복
- [ETRI의 KMSAV 연구](https://onlinelibrary.wiley.com/doi/full/10.4218/etrij.2023-0352), [시험 영상 목록](https://github.com/etri/kmsav/blob/8a96a7d147eccfc8236ae78f42d32f681f5a46e2/data/list.txt), [공개 라벨 v0.2.0](https://github.com/etri/kmsav/releases/tag/v0.2.0), [Rev의 Earnings-22 녹음 목록](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/metadata.csv)과 [영어 실적 발표의 단어 정렬본](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/transcripts/force_aligned_nlp_references/4469669.aligned.nlp)을 대조했다. 음성과 영상은 받지 않았다
- 한 마이크에서 동시에 말한 두 사람의 누락을 재려면 두 사람의 정답과 발화 시각을 구분할 수 있어야 한다. KMSAV의 공개 ASD 시험 분할 22건, 1,847개 발화에서 발화 시간이 서로 겹치는 쌍은 0개였고 끝과 시작만 맞닿은 쌍은 897개였다. 사용한 파일에는 발화마다 대본과 시각, 얼굴 위치가 있지만 화자 번호는 없었다. 이 결과만으로 녹음에 겹말이 없다고 단정할 수 없다. [AI Hub 회의 음성](https://www.aihub.or.kr/aihubdata/data/view.do?dataSetSn=464)은 신청 전이라 동시 발화의 화자별 정답을 대조하지 못했다
- 같은 시간에 ‘회의는 금요일’을 ‘회의 금요일’ 또는 ‘회의는 는 금요일’로 적으면 두 경우 모두 글자 오류율은 1/6이고, 전사 줄의 시각만 보면 빠지거나 중복된 시간이 없다. [긴 녹음 경계 채점기](../../model_eval/README.md#11-긴-녹음에서-전사-구간을-이을-때-빠지거나-반복된-글-찾기)는 실제 입력 경계 양쪽의 글을 이어 정답과 비교한다. 결과에는 다시 들을 원본 샘플 위치와 오류 종류를 남긴다. 자동으로 글을 고치지 않는다
- 재현할 때는 자료별로 원본 시각을 16 kHz 정수 샘플로 바꾸고 0부터 960,000개씩 나눈다. 마지막 구간은 남은 길이만 쓴다. 녹음 식별값에는 같은 길이의 무음 PCM16 mono WAV의 SHA-256을 사용하고 `is_mock=true`로 둔다. 경계에 걸친 정답을 정규화한 뒤 절반에서 나눴다. 왼쪽 길이는 소수점을 버리고 최소 한 글자로 했다. 원래 글, 왼쪽 끝 한 글자를 뺀 글, 그 글을 오른쪽 앞에 한 번 더 쓴 글을 따로 채점했다. 실제 음성에서 그 글자가 나온 위치를 추정한 시험은 아니다
- KMSAV는 밀리초에 16을 곱했다. 목록의 초 단위 길이보다 마지막 발화가 늦게 끝나는 자료가 네 건이라 각 영상의 마지막 라벨 끝을 모의 길이로 썼다. 경계 377곳 중 170곳에는 걸친 발화가 없었다. 나머지 207곳의 정답 11,098글자는 원문을 그대로 이었을 때 오류가 없었다. 삭제 조건에서는 누락 후보 206건과 한 글자 발화 전체가 빈 경우 1건, 반복 조건에서는 반복 후보 207건을 찾았다. 두 조건의 오류율은 모두 207/11,098이었다
- Earnings-22의 2시간 3분 27초 자료는 정렬된 15,840행의 시작과 끝에 16,000을 곱해 가장 가까운 정수로 반올림했다. 시각이 없는 1,181행은 뺐다. 경계 123곳 중 걸친 단어가 없는 44곳과 정렬 시각이 겹친 10곳을 제외했다. 69곳은 원문을 모두 맞혔고, 삭제 조건은 누락 66곳과 빈 전사 3곳, 반복 조건은 반복 69곳으로 나뉘었다. 2시간, 2시간 2분, 2시간 3분 지점에서도 누락과 반복을 각 위치에 표시했고, 2시간 1분에는 걸친 단어가 없었다. 이 수치는 모델 성능이나 실제 재생 오차를 나타내지 않는다
- Opus 5.5 xhigh가 지적한 두 조건을 [채점 시험](../../model_eval/tests/test_bench_boundaries.py#L114)으로 재현했다. 한 발화 안에서 같은 시각에 전사한 글도 모두 세고, 발화 앞뒤 여백에 걸친 줄에 붙은 단어도 오류에 반영한다. 전사 한 줄이 다른 정답에도 걸릴 때는 구분이 어려워 채점에서 뺀다. 수정 전 실패한 네 시험이 수정 후 통과했고 재검토에서 추가 결함은 나오지 않았다
- 두 한글 음절을 조합한 정답과 경계 양쪽 문자열 246,078가지에서 누락과 반복 판정을 직접 비교했다. 별도로 20,000개 구간 배치(난수 시드 12151707)에서 샘플별로 겹침을 따져 구한 채점 여부와 오류 수가 모두 일치했다. 경계 시험 38개와 기존 겹말 시험 43개를 포함한 `make -C model_eval test` 449개, `make check-architecture` 167개가 통과했다

## 2026-12-15 18:31 KST 긴 녹음의 실제 전사 입력과 원본 시각
- [실행 방법](../../model_eval/README.md#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)과 [WAV 읽기 및 전사](../../crates/seamone-runtime/examples/benchmark/boundaries.rs). `bench-asr-boundaries`는 녹음 전체의 해시를 구한 다음 같은 파일에서 필요한 범위만 읽는다. Silero를 켜면 [앱과 같은 감지기](../../crates/seamone-asr/src/speech.rs)가 선택한 각 발화에 [전사기의 분할 처리](../../crates/seamone-asr/src/recording.rs)를 적용한다. 각 호출에 건넨 샘플 범위와 글이 남은 줄 수를 보고한다. 전사를 시도한 뒤 글이 없었던 경우와 감지 단계에서 건너뛴 경우를 구별할 수 있다
- 16 kHz mono PCM16 무음 WAV 118,512,007샘플(2시간 3분 27초와 7샘플)을 감지 없이 모의 전사했다. 60초씩 나눈 124개 입력을 원본 순서로 확인했다. 경계 양쪽 1초의 시험용 정답은 ‘조각 60 조각 1’이고, 2시간 위치에만 가운데 ‘검증’을 더했다. 123곳 중 122곳이 일치했고 115,200,000번째 샘플에서 두 글자의 누락 후보를 찾았다. 237,024,058바이트 파일을 처리한 Rust 모의 전사 프로세스의 최대 상주 메모리는 20,643,840바이트였다. Python 채점기와 실제 모델은 이 수치에 포함되지 않는다
- [FLEURS 한국어 공개 시험 자료](../../model_eval/data/eval_ids.json)의 `12195514766787871900.wav`에서 샘플 25,088 이상 132,864 미만을 66초 길이로 반복하고 앞에 무음 80,001샘플, 뒤에 16,010샘플을 붙였다. Silero v5.1.2가 선택한 범위는 74,432 이상 1,138,624 미만이었다. 첫 입력 경계는 64.652초(1,034,432샘플)였다. 63~66초의 시험용 정답과 모의 전사를 비교해 일치와 두 글자 누락을 구분했다. 감지를 끄면 경계가 60초라 이 발화를 채점하지 않았고 오류율은 `null`이었다
- [별도 발화 구간 측정](../../crates/seamone-runtime/examples/measure_vad.rs) 결과를 각 시작점부터 최대 960,000샘플씩 잘라 대조했다. 무음, 60초를 가로지르는 짧은 발화, 무음 간격이 있는 반복 음성, 앞의 한국어 음성에서 전사기 입력은 각각 0개, 1개, 13개, 2개였다. 16개 모두 시작과 끝이 일치했다. 60초 뒤 7샘플만 남은 입력에서도 끝 위치를 보존했다. 녹음 길이가 같아도 해시가 다르거나, WAV가 한 샘플 잘렸거나, 요청한 감지기가 없으면 점수를 출력하지 않았다
- [Rust 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)과 [Python 시험](../../model_eval/tests/test_bench_boundaries.py)으로 입력 범위와 채점 결과를 확인했다. `make -C crates/seamone-asr test-bench-asr` 기본과 Whisper 포함 각 23개, `test-vad-input` 8개, `make -C model_eval test` 457개, `make check-architecture` 167개가 통과했다. `lint-bench-asr`와 `make lint-format`도 통과했다. macOS에서 C++ 표준 헤더를 찾지 못해 이번 빌드 명령에만 설치된 SDK의 헤더 경로를 지정했다. Opus 5.5 xhigh의 읽기 전용 검토에서 재현 가능한 결함은 나오지 않았다
- 이번 시험은 실제 Silero와 모의 전사기를 썼다. 시험용 정답은 글자 누락을 검출하는지 확인하기 위해 만든 값이다. 실제 Whisper로 한국어 회의를 끝까지 전사하고 원본과 재생 위치를 대조하는 시험은 남아 있다

## 2026-12-15 19:20 KST 긴 녹음에서 빠진 발화와 전사 줄 구분
[발화별 평가 명령과 결과 해석](../../model_eval/README.md#11-4-짧은-대답이-어느-단계에서-빠졌는지-확인하기), [209.28초 시험 녹음의 구성과 출처](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지), [FLEURS 한국어 시험 정답](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv), [Earnings-22의 단어 시각과 사용 범위](#2026-12-15-1729-kst-긴-전사-경계의-글자-누락과-반복)

- Silero를 거쳐 전사기에 넣은 구간 19개 사이에 모두 공백이 있었다. 그래서 [입력 경계 채점기](../../model_eval/seamone_research/bench_boundaries.py)의 경계 목록은 비었고, 어떤 대답이 통째로 빠졌는지 알 수 없었다. 이제 입력이 맞닿지 않아도 모든 정답 발화의 시작과 끝, 전사기에 들어간 샘플 수를 집계한다. 시간상 글이 걸친 경우와 여러 발화 중 어느 쪽의 글인지 가릴 수 없는 경우도 구분한다
- [공개 단어 세 개](#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화)와 낭독 10개로 재구성한 WAV의 SHA-256은 `8f97105624b4a5a18436c6219f73a3c0298e3a25080ac725de4391a7750e4384`로 이전 측정과 일치했다. 단어 파일을 넣은 9곳만 `short_speech`로 표시하고 각 낭독은 파일 전체와 그 원문을 썼다. 음성은 정답 시각에서 자르지 않고 `bench-asr-boundaries`에 한 건으로 넣었다
- 감지를 끄면 짧은 대답 9개가 모두 들어갔다. Silero v5.1.2를 켜면 18초의 ‘예’, 30초의 ‘예’, 34초의 ‘그래’는 한 샘플도 들어가지 않았다. 나머지 6개는 일부씩 들어가 119,424샘플 중 74,112샘플이 남았다. 낭독을 포함한 발화 19개에서 입력된 샘플 수가 각각 이전의 독립 측정과 일치했다. 단어 파일 자체에 앞뒤 무음이 있을 수 있어 일부가 잘렸다는 사실만으로 글자 누락을 단정할 수 없다
- 선택 범위는 그대로 두고 모의 전사 줄을 전부 비우자 짧은 대답 6개는 입력 후 글 없음(`no_text`), 3개는 입력 없음(`no_input`)으로 구분됐다. 실제 감지기와 모의 전사기를 사용했다. 실제 Whisper의 글자 오류, 회의에서의 누락률과 재생 시각 오차는 미측정이다
- 2시간 3분 27초의 영어 단어 시각 15,840개에 매분 첫 5초는 입력을 빼고 다음 5초에는 글을 비운 모의 전사를 적용했다. 이후 50초는 각 단어와 해당 구간이 겹친 부분에 그 단어를 적었다. 입력 없음 1,228개, 글 없음 1,355개, 글이 걸리지만 귀속이 모호한 경우 2,058개, 그 밖에 글이 걸친 경우 11,199개였다. 2시간 이후 488개를 포함해 매분의 제외 구간과 직접 대조한 결과가 일치했다
- [회귀 시험](../../model_eval/tests/test_bench_boundaries.py)에서 기존 코드로 실패한 다섯 경우가 수정 후 통과했다. 시간 배치 20,000건의 정답 발화 110,110개를 샘플 집합으로 직접 대조했다(난수 시드 12151907). 발화마다 입력 길이와 판정이 일치했고 기존 경계 오류율과 결과 필드는 그대로였다. 잘못된 정답 종류 다섯 가지는 원문과 부분 점수를 출력하지 않고 거절했다. `make -C model_eval test` 471개와 `make check-architecture` 167개가 통과했다. Opus 5.5 xhigh의 읽기 전용 검토에서 재현 가능한 결함은 나오지 않았다

## 2026-12-15 20:19 KST 같은 녹음에서 발화 감지 전후의 전사 입력 비교
[감지 전후 비교 명령과 해석](../../model_eval/README.md#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점), [비교 코드](../../model_eval/seamone_research/compare_boundaries.py), [회귀 시험](../../model_eval/tests/test_compare_boundaries.py), [공개 음성을 조합한 209.28초 녹음과 기준 실행](#2026-12-15-1920-kst-긴-녹음에서-빠진-발화와-전사-줄-구분), [Earnings-22의 영어 단어 시각](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/transcripts/force_aligned_nlp_references/4469669.aligned.nlp)

- 두 실행의 글 없는 발화 수가 같아도 사라진 발화와 새로 글이 나온 발화가 다를 수 있다. 원본 전체를 처리한 보고서와 발화 감지기를 켠 보고서를 정답 발화별로 대조한다. 입력 경계가 달라질 수 있어 경계에 걸친 발화만 채점하는 두 오류율을 직접 빼지 않는다. 한쪽이라도 글의 귀속이 모호하면 별도 집계한다
- 앞서 저장한 두 보고서에서 실제 Silero v5.1.2로 모의 전사기에 넣은 음성이 209.280초에서 116.168초로 줄었다. 건너뛴 93.112초 중 49.984초(799,744샘플)는 정답 구간 안이었고 43.128초(690,048샘플)는 밖이었다. 정답은 단어와 낭독 파일 전체에 붙였으므로 안에는 무음도 있을 수 있다. 밖에 말이 없었다거나 실제 처리 시간이 93.112초 줄었다고 볼 수 없다
- 짧은 대답 9개 가운데 18초와 30초의 ‘예’, 34초의 ‘그래’가 감지를 켠 실행에서 통째로 빠졌다. 나머지 짧은 대답 6개와 낭독 10개는 입력이 일부씩 남고 두 실행 모두 그 시각에 모의 전사 줄이 있었다. 실제 단어 인식과 회의의 누락률은 확인하지 않았다
- 2시간 3분 27초의 공개 단어 시각 15,840개로 두 모의 보고서를 만들었다. 시각만 사용하고 정답과 전사에는 고정 문자열을 넣었다. 매분 기준 실행은 10초부터 15초까지 글을 비웠다. 비교 실행은 첫 5초를 입력에서 빼고 다음 5초의 글을 비웠다. 실제 발화 감지기와 음성 모델은 이 시험에 쓰지 않았다
- 기준 실행에서 글이 걸리다가 입력이 빠진 경우 1,043개, 입력이 남았으나 글이 없어진 경우 1,114개, 새로 글이 걸친 경우 1,022개, 두 실행 모두 걸친 경우 10,177개, 귀속이 모호한 경우 2,484개였다. 2시간 이후 488개를 포함한 모든 판정이 직접 계산과 일치했다. 입력에서 빠진 620초를 정답 안팎으로 나눌 때 겹친 시간은 한 번만 셌다
- 난수 시드 12152007로 만든 20,000쌍에서 정답 발화 100,146개의 판정과 제외한 길이를 샘플 집합으로 대조했다. 두 실행을 따로 채점한 결과도 변경 전과 같았다. 녹음이나 모델을 바꾼 경우 등 잘못된 입력 17건은 원문과 부분 점수 없이 거절했다. `make -C model_eval test` 510개와 `make check-architecture` 167개가 통과했다

## 2026-12-15 20:25 KST 입력 구간과 글 없음 판정이 모순된 보고서 거절
[같은 녹음의 감지 전후 비교](#2026-12-15-2019-kst-같은-녹음에서-발화-감지-전후의-전사-입력-비교), [전사 입력과 발화별 판정 대조](../../model_eval/seamone_research/compare_boundaries.py), [빈 구간과 겹치는 정답의 회귀 시험](../../model_eval/tests/test_compare_boundaries.py)

- Opus 5.5 xhigh가 지적한 오류를 양쪽 보고서에서 재현했다. 글이 들어 있는 첫 10개 샘플의 구간 `[0, 10)` 전체를 글 없음으로 바꾸고 합계까지 맞추면 잘못된 보고서가 통과했다. 감지를 켠 쪽을 바꾸면 전사 줄이 새로 사라진 것으로, 끈 쪽을 바꾸면 새로 나타난 것으로 잘못 집계됐다
- 시작을 포함하고 끝을 제외하는 구간으로 계산한다. 글이 있는 전사 입력마다 글이 없다고 표시한 모든 정답 시간을 빼고도 글이 놓일 자리가 있어야 한다. 그 구간에 한 샘플이라도 남아 있는 정상 보고서를 받아들였다. 긴 발화 안에서 글이 없다고 했는데 그 안의 짧은 발화에 글이 있다고 하거나, 겹친 정답에 글을 단독으로 귀속하는 경우도 거절했다
- 수정 전 실패한 시험 11개가 통과했다. 8개 샘플에서 가능한 전사 입력 배치 1,597가지와 글이 없다고 표시하는 위치 256가지를 조합했다. 408,832건의 판정과 남은 시간이 샘플을 직접 뺀 결과와 같았다. 채점 명령에서 받은 두 보고서 중 한쪽을 잘못 바꾼 두 경우 모두 비교 명령이 원문과 부분 점수를 내지 않고 멈췄다
- 수정 뒤 공개 음성의 비교 결과와 2시간 이후를 포함한 단어 시각 15,840개의 판정이 그대로였다. `make -C model_eval test` 522개와 `make check-architecture` 167개가 통과했다
- 20:26 KST에 Opus 5.5 xhigh가 바뀐 구간 계산과 회귀 시험을 읽고 재검토했다. 추가 지적은 없었다. 개별 전사 줄의 시각이 없는 보고서에서 모든 줄의 실제 위치를 복원할 수는 없다

## 2026-12-15 21:23 KST 긴 녹음의 발화 감지 시간과 전사 시간
[실행 명령과 처리 시간의 정의](../../model_eval/README.md#11-6-발화-감지와-전사에-걸린-시간), [209.28초 녹음의 구성과 출처](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지), [구간별 시계 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs), [비교 시험](../../model_eval/tests/test_compare_boundaries.py)

- Mac의 CPU에서 실제 Silero v5.1.2와 모의 전사기로 각 조건을 한 번씩 실행했다. WAV 구간을 읽는 시간은 포함하고 모델 초기화, WAV 해시 계산과 채점은 제외했다. 처리 시간을 원본 전체 길이로 나눈다. 짧은 음성의 준비 실행 뒤 3회 중앙값과는 측정 조건이 다르다. 실제 Whisper의 속도와 글자 오류율은 아직 측정하지 않았다
- 같은 209.28초 녹음에서 발화 감지를 끄면 모의 전사에 0.023374초가 걸렸다. 감지를 켜면 감지 0.797882초와 전사 0.012835초를 합쳐 0.810717초가 걸렸다. 전사기에 넣은 음성이 93.112초 줄어도 총 처리 시간은 0.787343초 늘었다. 앞선 보고서와 WAV 및 정답 해시, 발화별 입력과 판정, 경계와 누락 집계가 같았다. 시간 필드가 들어간 중간 JSON의 해시는 달라졌다
- 16 kHz mono PCM16 무음 7,407초와 끝의 7개 샘플을 합친 WAV에서 발화 감지를 끄면 전사 입력이 124개였다. 감지기를 켜면 모든 구간이 걸러졌고 감지에만 26.817958초가 걸렸다. 전사 시간은 0이고 처리 시간과 원본 길이의 비율은 약 0.003621이었다
- 같은 공개 음성을 0초와 7,200초에 넣고 사이를 무음으로 채운 뒤 끝에 무음 7개 샘플을 더했다. WAV는 118,548,487샘플이며 SHA-256은 `ee6fc9d9368741f477ee72381360e3453cee9fed760e03e864d3d58356ae8071`이다. 감지에는 26.832344초, 남은 232.336초 분량의 모의 전사에는 0.024985초가 걸렸다. 정답 38개의 입력 샘플 수를 구간별로 직접 계산해 모두 대조했다. 18초, 30초, 34초와 7,218초, 7,230초, 7,234초에 같은 짧은 대답이 통째로 빠졌다
- [발화 감지기](../../crates/seamone-asr/src/speech.rs)는 20초마다 앞뒤 최대 1초를 더 읽고 상태를 초기화한다. 2시간 차이를 빼고 대조하면 첫 네 입력의 양 끝은 8~24ms 달랐다. 같은 16초를 잘라 앞에 무음을 0, 128, 512, 15,872, 16,000, 16,384, 16,512, 320,000샘플씩 붙였다. 추가한 길이를 빼면 0개에서 녹음 첫 부분과 일치했고 128, 16,000, 16,512, 320,000개에서 2시간 뒤와 일치했다. 짧은 녹음에서도 차이가 재현됐다. 이 결과만으로 긴 회의에서 재생 시각이 누적해서 어긋난다고 볼 수 없다
- 시간 기록이 없는 두 보고서와 한쪽에만 시간이 있는 두 조합에서 발화별 판정이 유지됐다. 잘못된 시간 값이나 계산이 맞지 않는 보고서 26개는 부분 출력 없이 거절했다. 난수 시드 12152107로 만든 보고서 10,000쌍에서 두 실행의 시간과 속도, 차이를 분수로 계산한 결과와 대조했다. 빨라진 4,797쌍, 같은 2,993쌍, 느려진 2,210쌍이 일치했다
- `make -C crates/seamone-asr test-bench-asr`의 기본과 Whisper 포함 구성에서 각각 26개가 통과했다. C++ 표준 헤더를 찾지 못한 빌드는 해당 명령에만 설치된 macOS SDK의 헤더 경로를 지정했다. `lint-bench-asr`, `make lint-format`, `make -C model_eval test` 547개와 `make check-architecture` 167개가 통과했다. Opus 5.5 xhigh가 소스와 시험을 읽고 검토했으며 추가 지적은 없었다

## 2026-12-15 22:22 KST 같은 정답으로 발화별 글자 누락 비교
[채점 방법과 지표](../../model_eval/README.md#11-7-같은-정답으로-발화별-글자-누락-비교), [발화별 시험](../../model_eval/tests/test_reference_scores.py), [한국어 FLEURS의 원본과 채점 방식](#2026-12-15-0421-kst-한국어-낭독의-내용과-화면-표기-채점), [Silero로 얻은 입력 구간](#2026-12-15-2123-kst-긴-녹음의-발화-감지-시간과-전사-시간), [Earnings-22 녹음 4469669의 시각 자료](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/transcripts/force_aligned_nlp_references/4469669.aligned.nlp)

- 감지가 입력을 나누는 위치를 바꾸면 경계에 걸린 발화도 바뀐다. 두 실행에서 같은 정답 발화에 대응하는 전사 줄을 이어 붙여 한 번씩 채점했다. 입력이 통째로 빠지거나 전사가 비면 삭제로 세고, 겹친 정답이나 여러 정답에 걸친 전사 줄은 양쪽에서 빼고 그 수를 기록한다. 전사 줄이 정답 밖에만 있으면 이 글자 오류율에 들어가지 않는다
- 저장된 한국어 낭독 전사를 한 구간에 두거나 첫 샘플을 빼고 세 구간으로 나누어 모의 입력을 만들었다. FLEURS 첫 10개에서 모델 5개, 첫 56개에서 모델 4개의 교체, 삭제, 삽입 수가 파일별 원래 채점 결과와 전부 일치했다. 첫 10개는 56개에 포함된다. Whisper Small은 56개 정답 2,694자에서 교체 114자, 삭제 80자, 삽입 12자였다. 명령행으로도 입력 56개와 168개의 결과를 대조했다
- 기존 209.28초 녹음에서 Silero가 고른 입력 구간을 그대로 썼다. 짧은 대답은 정답, 낭독은 보관한 Whisper Small 전사를 썼다. 각 발화의 입력이 조금이라도 남으면 그 글을 남은 구간 수에 따라 나눠 배치했다. 18초와 30초의 ‘예’, 34초의 ‘그래’는 입력이 없어 3개 발화, 4자 삭제로 집계됐다. 같은 음성이 2시간 뒤 한 번 더 나오는 자료에서는 6개 발화, 8자였다. 글 배치는 모의시험이며 실제로 감지를 켜고 Whisper를 실행해 얻은 누락률은 아니다
- Earnings-22의 시각 15,840개를 16 kHz 샘플 위치로 환산해 7,407초 시간축에 배치했다. 정답은 모두 ‘한국어’로 두었다. 매분 기준 실행은 10초부터 15초까지 전사를 비웠다. 비교 실행은 처음 5초를 건너뛰고 다음 5초의 전사를 비운 뒤 남은 곳에 ‘한국’을 썼다. 겹친 구간 2,484개를 빼고 13,356개의 편집 거리를 별도로 계산한 값과 대조했다. 2시간 뒤에 시작한 488개 중 370개를 채점하고 118개를 제외했다. 원본의 음성이나 영문 인식 성능은 평가하지 않았다
- 난수 시드 12152207로 만든 10,000쌍의 정답 49,675개에서 15,141개를 채점했다. 정답이 겹친 31,284개와 어느 발화의 전사인지 모호한 3,250개를 제외했다. 직접 계산한 시간 교집합과 편집 거리, 기존 구간 판정이 일치했다. 기존 보고서 4쌍의 비교 결과는 변하지 않았고 한쪽만 글자 기록이 있는 두 조합은 글자 비교를 보류했다. 수치나 필드가 잘못된 보고서 4개는 출력 없이 거절했다
- 관련 시험 160개와 이를 포함한 `make -C model_eval test` 571개, `make check-architecture` 167개가 통과했다. Opus 5.5 xhigh가 읽기 전용으로 검토했다. 계산 오류 지적은 없었고 글자 집계 해석과 비교에서 제외하는 조건을 평가 안내에 보완했다

## 2026-12-15 23:20 KST 정답 발화 밖의 전사와 무음 구간 비교
[정답 표시와 비교 명령](../../model_eval/README.md#11-8-정답-발화-밖에-나온-글), [전사 줄의 위치와 분류 시험](../../model_eval/tests/test_outside_references.py), [209.28초 녹음의 구성](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지), [원본과 2시간 뒤의 Silero 입력 범위](#2026-12-15-2123-kst-긴-녹음의-발화-감지-시간과-전사-시간), [Earnings-22 녹음 4469669의 시각 자료](https://github.com/revdotcom/speech-datasets/blob/c05ab6fd8b4b627d123c922a22a39e993dd37635/earnings22/transcripts/force_aligned_nlp_references/4469669.aligned.nlp)

- 정답 발화 “네”를 맞히고 앞의 무음에 “감사합니다”를 붙인 모의시험에서 기존 발화 글자 오류율은 0%였다. 새 비교에서는 무음에 나온 1줄 5자가 별도로 보였다. 무음 표시를 뺀 경우에는 미확인으로 남았다. 같은 예시를 정답 파일과 전사 입력으로 만들어 명령행에서도 확인했다
- 발화와 한 샘플도 겹치지 않는 전사 줄을 센다. 말이 없다고 확인한 곳만 무음, 소음, 음악, 혼합으로 나눈다. 줄 안에 표시하지 않은 시간이 한 샘플이라도 있으면 미확인이다. 발화에 걸친 줄을 둘로 나누거나 발화의 오류율에 발화 밖 글자를 더하지 않는다
- 209.28초 녹음에 대해 기존 Silero의 입력 시각만 재사용했다. 처음 2초와 39~41초를 무음으로, 36~39초를 소음으로 표시하고 나머지 발화 밖 시간은 비워 두었다. 0.5~1초, 1.98~2초, 5.98~6초, 36.1~36.9초, 38.9~39.1초, 40~40.6초에 각각 7자, 1자, 2자, 2자, 4자, 2자를 배치했다. 입력에 온전히 들어온 줄만 남겼다
- 감지 전에는 확인된 구간에 5줄 16자, 미확인 구간에 1줄 2자였다. 감지 후에는 1.98초의 무음에 1줄 1자, 5.98초의 미확인 구간에 1줄 2자가 남았다. 같은 음성 및 시험 줄을 2시간 뒤에 한 번 더 놓고 마지막 무음 한 샘플에도 한 글자를 추가하니 전체 13줄 37자 중 4줄 6자가 남았다. 글은 모의 입력이므로 실제 Whisper가 무음에서 내는 글의 빈도나 감지 효과는 알 수 없다
- Earnings-22의 시각 15,840개를 16 kHz로 환산하고 발화 사이와 양 끝의 빈 구간 6,510곳에 두 글자씩 넣었다. 무음, 소음, 음악, 혼합, 미확인을 1,302곳씩 순서대로 반복했다. 매분 첫 5초를 제외한 입력에서 5,982줄이 남아 개별 위치와 종류를 대조했다. 2시간 뒤의 172줄 중 156줄이 남았다. 실제 무음이나 소음 여부를 원본에서 추정하지 않고 시각만 사용한 합성 시험이다
- 난수 시드 12152307의 10,000쌍에서 정규화 후 남은 133,181줄을 샘플별로 직접 대조했다. 발화에 걸친 59,432줄과 발화 밖 73,749줄이 일치했다. 후자 중 46,898줄이 말 없는 표시 안에 있었고 26,851줄은 미확인이었다. 기존 경계, 발화별 입력, 글자 오류의 집계도 변경 전과 같았다
- 입력에서 글이 있을 수 있는 곳이 발화 밖뿐인 경우 보고서에서 그 줄을 지워도 비교가 되던 문제를 재현했다. 발화 밖 전사 줄을 뺀 뒤 남은 줄을 담을 발화가 없으면 거절한다. 손상된 보고서 33개는 원문이나 부분 결과를 출력하지 않고 거절했다. 기존 비교 4쌍은 결과를 유지했고 한쪽에만 기록이 있는 두 조합에서 새 지표를 미측정으로 표시했다
- 여섯 샘플 각각을 발화, 무음, 소음, 음악, 미확인 중 하나로 놓고 발화가 있는 모든 조합을 시험했다. 11,529개 조합의 구간 242,109개에서 한 샘플만 겹치거나 경계만 닿을 때도 발화 밖 판정과 분류가 일치했다
- 23:22 KST에 관련 시험 244개와 이를 포함한 `make -C model_eval test` 611개, `make check-architecture` 167개의 통과를 확인했다. Opus 5.5 xhigh가 코드와 시험을 읽기 전용으로 검토했고 재현 가능한 오류를 찾지 못했다

## 2026-12-16 00:16 KST 공통 전사기와 앱 호출부
- `develop`의 [전사기 정의](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/crates/seamone-asr/src/lib.rs#L47)와 [데스크톱 호출부](https://github.com/guny524/seamone/blob/18ce70f8c420c5293e5042eede49b6b088709af9/crates/seamone-runtime/src/inference.rs#L33)를 대조했다. `Transcriber::transcribe`는 전체 녹음의 16 kHz mono 표본을 `&[f32]`로, 언어를 `Some("ko")`로 받아 `Result<Vec<TranscriptSegment>, TranscribeError>`를 돌려준다
- 로컬 [전사기](../../crates/seamone-asr/src/lib.rs)의 `transcribe_recording`은 원본 길이와 언어, [구간을 읽고 조각을 넘기는 두 함수](../../crates/seamone-asr/src/recording.rs)를 받는다. [데스크톱 실행 경로](../../crates/seamone-runtime/src/inference.rs)는 Whisper를, 시험은 모의 전사기를 [같은 구간 처리 함수](../../crates/seamone-runtime/src/audio.rs)에 넘긴다. Whisper는 감지기가 있으면 발화 범위를 먼저 고른다
- [앱 명령](../../app/src-tauri/src/commands.rs)은 두 경우 모두 녹음 ID로 [LibraryService](../../crates/seamone-runtime/src/lib.rs)를 호출한다. [보관함](../../crates/seamone-runtime/src/store.rs)은 밀리초 단위로 받은 줄 시각을 원본 표본 번호로 바꾸고, 글과 범위가 맞는 단어 시각을 저장한다. 앱으로 돌아가는 형식은 `Result<Vec<Segment>, String>`이다

## 2026-12-16 00:22 KST 전사 시간 측정 시험의 시계 역전
- 전체 lint에서 [긴 녹음 측정 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)의 무음 벡터를 만드는 함수와 시각 뺄셈이 걸렸다. 무음 표본을 만드는 함수는 벡터를 돌려주고 읽기 함수가 성공·실패를 표시한다. 시계가 멈춘 경우와 거꾸로 간 경우는 종료 시각을 고정하고 시작 시각을 같거나 1 ns 늦게 줘서 확인한다. [실제 측정 코드](../../crates/seamone-runtime/examples/benchmark/boundaries.rs)는 그대로다
- `make -C crates/seamone-asr test-bench-asr`의 기본 설정과 Whisper 설정에서 각각 26개가 통과했다. `make lint CARGO_FEATURES=desktop-whisper`와 `make check-domain`도 통과했다. 이번 전사 조각 검사 변경 후 `make check-architecture`에서 구조 시험 167개가 통과했다

## 2026-12-16 01:23 KST 입력 끝에서 잘리거나 제외된 전사 줄
- [전사기가 받은 입력 구간](../../crates/seamone-runtime/examples/benchmark/boundaries.rs)마다 [시각을 조정하기 전](../../crates/seamone-asr/src/recording.rs)의 밀리초 쌍을 함께 받는다. [Whisper 평가 경로](../../crates/seamone-asr/src/whisper.rs)는 선택한 구간을 한 번만 처리한다. [채점기](../../model_eval/seamone_research/decoded_windows.py)가 남아야 할 줄의 원본 샘플 위치를 정규화 전 결과와 대조한다. [보고서를 읽는 법](../../model_eval/README.md#11-9-전사-줄의-시각을-입력에-맞출-때-잘린-부분)에 입력이 10 ms인 예시를 적었다
- [모의 전사 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)에서 세 입력에 걸쳐 나온 4줄 중 1줄은 끝을 줄여 남겼고 길이 0인 1줄과 입력 끝부터 시작한 2줄은 제외했다. 모든 줄이 사라진 입력과 처음부터 빈 입력이 각각 하나였다. 마지막 입력이 17개 샘플이면 끝을 2 ms로 올려도 잘림은 0건이다
- 공개 음성 일부가 60초 경계에 걸치도록 만든 1,920,017개 샘플의 WAV로 `make -C crates/seamone-asr bench-asr-boundaries`를 실행했다. 전체 입력 3구간과 실제 Silero가 고른 4구간(151,040개 샘플)에서 모의 전사기의 줄은 모두 남았다. [비교 명령](../../model_eval/seamone_research/compare_boundaries.py)의 기존 보고서 4쌍은 변경 전과 결과가 같았다. 2시간 뒤의 원본 샘플 위치에서 시각 조합 2,158개를 대조했다. 실제 한국어 회의에서 Whisper가 내는 시각과 글자 오류는 아직 측정하지 않았다
- [평가 시험](../../model_eval/tests/test_decoded_windows.py)을 포함한 `make -C model_eval test` 640개, `make -C crates/seamone-asr test-bench-asr` 기본과 Whisper 설정 각 28개, `make check-architecture` 167개가 통과했다. `make -C crates/seamone-asr lint-bench-asr`와 `make lint-code CARGO_FEATURES=desktop-whisper`도 통과했다. 시각이 맞지 않거나 잘못된 입력 5건과 집계가 어긋난 저장 보고서 1건은 CLI가 전사문을 출력하지 않고 거절했다
- `make test CARGO_FEATURES=desktop-whisper`에서 Rust 285개와 화면 시험 8개가 통과했다. 건너뛴 6개 중 4개는 기존 공개 음성과 모델 파일로 `make -C crates/seamone-asr -o test-bench-asr test-speech-models`에서 확인했다. Silero가 고른 발화 4구간을 CAM++에 같은 샘플 위치로 넣었고 외부 파일과 내장 방식 모두 낮은 음량, 60초 경계, 마지막 발화를 확인했다. 실물 스피커 출력과 한국어 WAV의 실제 Whisper 전사는 실행하지 않았다

## 2026-12-16 01:30 KST 한 발화의 두 번째 입력과 시각 대조 시험
- 검토에서 짚은 60초 경계 시험을 [Rust](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)와 [Python](../../model_eval/tests/test_decoded_windows.py)에 추가했다. 원본 35번 샘플에서 시작한 발화를 960,000개와 17개 샘플로 나눴다. 첫 줄의 60,001 ms는 60,000 ms까지 남기고 두 번째 줄의 0~2 ms는 원본 960,035번에서 960,052번 직전까지로 계산해 잘림 1줄, 남은 줄 2줄을 확인했다
- 한 번에 60초를 넘겨 보낸 입력, 시각 처리로 모두 제외했는데 글이 남은 것으로 기록한 보고서, 발화 감지기를 중복으로 쓰는 설정을 거절한다. [Whisper 입력 검사](../../crates/seamone-asr/src/whisper.rs)에서 17개 샘플은 모델을 호출하지 않고 빈 목록을 반환했다. 실제 가중치를 쓰는 대조 시험은 [실행 방법](../../model_eval/README.md#11-9-전사-줄의-시각을-입력에-맞출-때-잘린-부분)과 컴파일, 시험 목록 등록까지 확인했다
- 보강 뒤 `make -C model_eval test` 642개, `make -C crates/seamone-asr test-bench-asr` 기본과 Whisper 설정 각 29개, `make test CARGO_FEATURES=desktop-whisper`의 Rust 287개와 화면 시험 8개, `make check-architecture` 167개가 통과했다. Clippy가 짚은 빈 목록 검증을 실패 때 값을 보여주는 비교로 고쳤다. 해당 시험과 `make lint CARGO_FEATURES=desktop-whisper`, `make -C crates/seamone-asr lint-bench-asr`가 통과했다
- Opus 5.5 xhigh의 후속 코드 검토에서 재현할 추가 결함은 없었다. 검토가 전제로 둔 [기본 전사 호출부](../../crates/seamone-asr/src/lib.rs)가 같은 구간 처리 함수를 쓰는지 확인했다. Python에서 60초 초과와 저장한 줄 수의 모순을 각각 거절한 지점도 [시각 대조 함수](../../model_eval/seamone_research/decoded_windows.py)로 확인했다

## 2026-12-16 02:23 KST 긴 녹음에서 디코더에 실제로 전달한 음성
- [측정 항목과 예시](../../model_eval/README.md#11-10-디코더에-실제로-전달한-음성), [Whisper 호출 조건](../../crates/seamone-asr/src/whisper.rs), [Rust 구간별 기록](../../crates/seamone-runtime/examples/benchmark/boundaries.rs), [Python 집계](../../model_eval/seamone_research/decoded_windows.py)
- 이전 보고서에서 1,639개와 1,640개 샘플을 입력하고 전사 줄이 없으면 둘 다 같은 결과로 보였다. [경계값 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)에서 전자는 디코더를 호출하지 않고 후자는 호출한 뒤 빈 결과를 받는 경우를 나눴다. 호출 오류는 보고서를 만들지 않고 실패한다
- [합성 전사 시험](../../model_eval/tests/test_decoded_windows.py)에서 발화 감지기가 6,559개 샘플을 남기고 디코더는 그중 4,920개를 받았다. 건너뛴 입력, 호출 뒤 빈 결과, 원본 시각 밖으로 벗어난 줄, 문장 부호만 있어 정규화 후 빈 줄이 된 경우가 각각 하나였다. 저장된 호출 여부와 합계를 바꿔 비교하면 거절했다. 기존 보고서 여섯 쌍의 비교 결과가 바뀌지 않았다
- 120초와 17개 샘플로 만든 시험 녹음에 공개 발화를 넣었다. 모의 전사기는 감지를 끄면 3개 구간 1,920,017개 샘플을 받았고 Silero를 켜면 4개 구간 151,040개 샘플(9.44초)을 받았다. 무음 80,001개 샘플에 감지를 켜면 호출이 0회였다. 기존 실행과 같은 구간, 시각, 채점 결과를 확인했다
- `make -C model_eval test`에서 662개, `make -C crates/seamone-asr test-bench-asr`에서 기본과 Whisper 설정 각 30개, `make test CARGO_FEATURES=desktop-whisper`에서 Rust 288개와 화면 8개, `make check-architecture`에서 167개가 통과했다. `make lint-code CARGO_FEATURES=desktop-whisper`와 `make -C crates/seamone-asr lint-bench-asr`도 통과했다
- Opus 5.5 xhigh 검토에서 실제 Whisper 대조 시험이 호출 기록을 확인하지 않는 점을 짚어 [기존 경로가 읽은 길이와 호출 여부를 비교](../../model_eval/README.md#11-9-전사-줄의-시각을-입력에-맞출-때-잘린-부분)하도록 보강했다. 이 시험은 컴파일과 목록 등록까지 확인했다. 실제 Whisper 가중치로 한국어 회의의 인식률, 처리 시간과 재생 위치를 확인하는 일은 남아 있다
- Opus 5.5 xhigh가 보강한 시험과 문서를 다시 대조했고 재현 가능한 추가 결함은 없었다. 두 전사 경로가 감지를 껐을 때 [같은 구간 처리 함수](../../crates/seamone-asr/src/recording.rs)를 쓰는지 확인했다. Python에 1~1,700개와 959,999개, 960,000개 샘플의 합성 기록을 넣어 길이별로 올바른 호출 여부를 받아들이고 반대로 기록한 값은 거절하는지 대조했다

## 2026-12-16 03:17 KST 짧은 대답이 디코더까지 전달됐는지 발화별로 대조
- [보고서 읽는 법](../../model_eval/README.md#11-11-짧은-대답이-디코더까지-전달됐는지-확인하기), [정답과 호출 구간의 교집합](../../model_eval/seamone_research/decoded_windows.py), [감지 전후 비교](../../model_eval/seamone_research/compare_boundaries.py), [경계와 겹말 시험](../../model_eval/tests/test_decoded_windows.py)
- 합성 정답 두 건이 각각 100개 샘플씩 선택되고도 글이 없어 모두 `no_text`로 표시되는 사례를 재현했다. 첫 정답은 1,639개 샘플인 입력에만 겹쳤고 둘째 정답은 1,640개 샘플인 입력에 겹쳤다. 저장된 호출 기록을 대조해 첫 정답은 호출을 생략했고 둘째는 호출했지만 해당 시각에 글이 없었다고 표시한다. 다른 시각에 글이 있을 수 있어 호출 결과 전체가 비었다고 판단하지 않는다
- 기존 Silero와 모의 전사기의 보고서를 다시 비교했다. 60초 경계에 걸친 시험용 정답 176,000개 샘플 중 25,283개가 선택되지 않았고 150,717개가 전달됐다. 감지기가 선택한 전체 151,040개 중 323개는 정답 시각 밖에 있었다. 무음에 놓은 별도 시험용 정답 376개 샘플은 모두 선택되지 않았다
- 합성 보고서 256쌍의 정답 15,576건을 샘플별로 직접 센 값과 대조했다. 세 부분이 모두 있는 2,865건을 포함해 정답별 길이와 판정별 발화 수가 일치했다. 2시간과 17개 샘플로 설정한 합성 보고서에서 맨 끝 한 샘플은 17개짜리 입력으로 남으면 호출 전에 빠지고 1,640개짜리 입력에 포함되면 전달됐다
- 호출 기록이 없는 예전 보고서 6쌍은 변경 전과 비교 결과가 같았다. 기록이 한쪽에만 있는 두 조합은 미측정을 유지했고 호출 여부, 합계, 시각, 선택한 길이, 발화 판정을 잘못 기록한 다섯 입력은 비교 명령이 거절했다. `make -C model_eval test`에서 668개와 Ruff 검사, `make check-architecture`에서 167개가 통과했다. 실제 한국어 회의와 Whisper 가중치로 측정한 결과는 아니다

## 2026-12-16 03:33 KST 저장한 전사 줄의 시각과 발화별 판정 대조
- [비교 명령과 한계](../../model_eval/README.md#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점), [전사 줄의 시각 복원](../../model_eval/seamone_research/decoded_windows.py), [발화별 판정 대조](../../model_eval/seamone_research/compare_boundaries.py), [경계와 겹말 시험](../../model_eval/tests/test_decoded_windows.py)
- 전사기의 유일한 출력 시각을 첫 대답의 1~2 ms에서 둘째 대답의 21~22 ms로 바꿔도 이전 판정이 유지됐다. 원문을 추가로 저장하지 않고 각 줄의 시각을 녹음 기준으로 복원해 글이 없는 발화와 발화 밖 전사 기록을 대조한다
- Opus 5.5 xhigh가 짚은 두 경우를 재현했다. 문장부호를 빼고 한 줄만 남았는데 떨어진 두 발화에 각각 글이 있다고 하거나, 두 발화에 걸친 한 줄을 각 발화에 따로 채점해도 통과했다. 이제 각 입력에 남은 줄 수 안에서 모든 발화 판정을 동시에 만족하는 시각 조합이 있어야 한다. 어느 조합이 실제 전사였는지나 원문 내용까지 확인할 수는 없다
- 입력이 여러 개면 앞 입력부터 해당 시각에 글이 필요한 발화를 확인한다. 한 입력에서는 가장 먼저 끝나는 발화에 걸친 후보 중 끝이 가장 늦은 줄을 고른다. 정답이 60초 경계를 넘는 경우와, 두 입력에 걸친 발화를 앞 입력에서 처리해야 다음 발화를 설명할 수 있는 경우를 시험했다
- `make -C model_eval test`에서 679개와 Ruff 검사, `make check-architecture`에서 167개가 통과했다. 정상 합성 보고서 1,200쌍과 예전 보고서 6쌍을 비교했다. 작은 합성 입력 12,000건에서 남길 수 있는 줄 조합을 직접 열거해 32,656건의 통과와 24,253건의 거절이 일치했다. 비교 명령은 감지 전후 양쪽의 시각이나 판정을 바꾼 16건을 모두 거절하고 결과를 출력하지 않았다
- 2시간과 17개 샘플 길이로 구성한 합성 보고서에서 121개 입력의 정답 7,201건과 전사 줄을 대조했다. 끝의 17개 샘플까지 일치했다. 끝에서 두 번째 줄의 시각을 바로 앞줄과 같게 고쳤을 때 비교 도구가 모순을 찾아 중단했다. WAV를 읽거나 실제 전사 모델을 호출한 시험은 아니다
- Opus 5.5 xhigh가 수정한 비교 코드와 시험을 다시 읽고 앞서 지적한 두 경우가 거절되는지 확인했다. 정상 보고서를 잘못 거절하는 반례는 찾지 못했다

## 2026-12-16 04:25 KST 원본과 증폭본에서 찾은 구간을 합쳐 전사하기
[평가 명령과 출력 해석](../../model_eval/README.md#11-12-작은-소리를-키워-찾은-구간까지-원본으로-전사하기), [구간 합치기](../../crates/seamone-runtime/examples/benchmark/boundaries/detection.rs), [시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs), [공개 단어와 낭독의 원본, 음량과 순서](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지), [증폭 기준과 합성 소리](#2026-12-15-1227-kst-낮은-음량의-한국어-발화와-환경음-감지)

- `compare-vad-gain`은 두 감지 결과가 남긴 길이를 센다. 새 `bench-asr-boundaries-union` 명령은 원본과 작은 소리를 10배 키운 입력에 각각 Silero v5.1.2를 적용한다. 겹치거나 맞닿은 범위를 합친 뒤 원본 WAV에서 한 번씩 읽어 디코더 호출과 전사 시각을 기록한다. 이번 측정은 Mac CPU, 스레드 1개, 실제 감지기와 모의 전사기를 썼다. 제품의 감지 방식은 유지했다
- 209.28초 시험 WAV의 SHA-256은 `8f97105624b4a5a18436c6219f73a3c0298e3a25080ac725de4391a7750e4384`이다. 원본 감지에서 모의 전사기에 들어간 길이는 19회에 걸쳐 116.168초, 합집합에서는 21회에 걸쳐 118.296초였다. 추가된 2.128초 중 짧은 단어 파일 범위가 1.500초, 낭독 범위가 0.480초, 정답 밖이 0.148초다. 36초부터 넣은 3초 잡음과 뒤의 2초 무음은 두 실행 모두 선택되지 않았다
- 9개 대답 중 일부라도 전달된 대답이 6개에서 8개로 늘었다. 18초의 ‘예’ 10,560샘플과 34초의 ‘그래’ 11,968샘플이 새로 들어갔다. 30초의 ‘예’는 두 번 모두 빠졌다. 읽기와 구간 처리를 포함한 감지 시간은 한 번씩 잰 값으로 각각 0.806초와 1.654초였다. 모델을 불러오는 시간은 제외했다
- Python에서 원본 PCM16 전체에 초 단위 증폭을 적용하고 기존 한 번 감지 명령으로 측정했다. 원본 감지와 이 결과를 샘플마다 합친 값이 새 명령의 3,348,480개 위치와 모두 일치했다. 증폭한 입력만 썼다면 원본이 남긴 11,264샘플이 빠진다. 기존 한 번 감지 결과는 실행 시간과 그 시간이 들어간 출력의 해시를 제외하고 변경 전과 같았다

### 앞선 소리와 녹음 안 위치를 따로 바꾼 결과
- 36초 녹음에서 18초의 ‘예’는 같은 11,093샘플로 고정했다. 첫 12초의 음량을 바꾼 네 조건과 단어 한두 개만 남긴 여섯 조건의 WAV 해시가 이전 실험과 모두 일치했다. 원본 감지는 10개 조건 중 4개에서만 10,560샘플을 전달했고 합집합은 10개 모두에서 그만큼 전달했다
- 같은 36초 녹음 앞에 60~79초 무음을 1초 단위로 붙였다. 무음을 제외한 원본 PCM과 별도로 전체 증폭한 PCM이 각각 20개 조건에서 같음을 확인했다. 9개 대답을 20개 위치에서 반복한 180건 중 한 샘플 이상 전달된 건 원본 감지 126건, 합집합 167건이었다. 감지 전후 보고서의 각 수치를 원본 범위와 디코더 호출로 다시 계산했다. 독립된 180개 발화의 인식률로 해석할 수 없다
- 원본 녹음 기준 18초의 ‘예’는 20개 위치 중 8개에서 20개로, 30초의 ‘예’는 1개에서 8개로, 34초의 ‘그래’는 6개에서 19개로 늘었다. 30초의 ‘예’가 합집합에서 남은 조건은 앞에 69~76초 무음을 넣었을 때뿐이다. 같은 말이라도 처리 구간 안의 위치에 따라 결과가 달라졌다. 20초 단위 문맥과 512샘플 단위 입력의 영향은 분리하지 않았다
- 앞에 61초와 1샘플의 무음을 놓은 경우와 같은 길이의 합성 소리를 놓은 경우는 9개 대답에 전달된 길이가 방식별로 모두 일치했다. 합성 소리 중 29~49초에 주파수를 바꿔 넣은 정현파에서 합집합은 0.720초를 더 전달했다. 실제 회의에서의 글자 누락과 비발화 오인식은 Whisper로 별도 확인해야 한다

### 명령과 코드 확인
- `make -C crates/seamone-asr test-bench-asr`에서 기본과 Whisper 기능을 켠 구성 모두 34개씩 통과했다. 실제 Whisper 가중치가 필요한 대조 한 건은 실행하지 않았다. `make -C crates/seamone-asr lint-bench-asr`와 `make lint-format`, `make check-architecture`의 167개, `make -C model_eval test`의 679개와 Ruff 검사가 통과했다
- 감지 파일 누락과 해시 불일치, 다른 녹음의 정답, WAV 형식 오류와 경로 누락, 알 수 없는 전사기와 Whisper 모델 경로 누락을 각각 결과 없이 거절했다. 발화 감지를 켠 파일을 전체 입력 기준으로 쓴 비교도 거절했다. 무음만 있는 시험 WAV에서는 디코더 호출과 전사 시간이 모두 0이었다
- Opus 5.5 xhigh가 감지 구간의 앞뒤 문맥, 원본 음성 전달, 기존 명령과 측정 시간, 사용 설명을 읽기 전용으로 검토했다. 재현 가능한 오류를 지적하지 않았다

## 2026-12-16 05:26 KST 두 번째 감지 간격에 따른 짧은 대답과 소음 비교
[8초 간격으로 다시 감지하는 평가 명령](../../model_eval/README.md#11-13-두-번째-발화-감지를-8초마다-다시-시작하기), [공개 단어와 시험 구성](#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지), [세 화자와 환경음](#2026-12-15-1227-kst-낮은-음량의-한국어-발화와-환경음-감지), [이전 두 감지 비교](#2026-12-16-0425-kst-원본과-증폭본에서-찾은-구간을-합쳐-전사하기)

- 기존 20초 간격에서는 같은 녹음의 30초 지점에 둔 작은 ‘예’가 감지 구간 시작 기준 19초 또는 0~6초에 놓일 때만 일부 이상 남았다. 이 위치 차이를 줄일 수 있는지 보려고 두 번째 감지 간격을 8초로 줄인 평가 명령을 추가했다. 16 kHz에서 512샘플씩 250번 처리하는 길이다. 최적값으로 정하지 않았다
- 원본은 20초마다 처리한다. 두 번째 감지에서만 작은 소리를 10배 키우고 8초마다 앞뒤 1초를 붙여 Silero v5.1.2를 새 상태로 실행한다. 감지 범위를 원본 시각으로 옮긴 뒤 두 결과에서 겹치거나 맞닿은 구간을 합친다. 모의 전사기에는 원본 음성을 보낸다. 아래 건수는 정답 파일 구간의 한 샘플이라도 전사기에 들어간 경우다. 단어 파일에 포함된 무음도 세므로 실제 단어를 인식했는지는 알 수 없다

### 같은 대답의 위치를 옮긴 결과
- ‘네’, ‘예’, ‘그래’를 세 음량으로 배치한 36초 녹음 앞에 60~99초 무음을 1초씩 늘려 붙였다. 20초와 8초의 경계가 다시 일치하는 40초를 한 번 훑었다. 이전 36개 시험 녹음은 WAV와 정답 파일의 해시를 대조해 기존 측정값을 재사용했다
- 같은 대답 9개를 40번 배치한 360건 중 원본만 감지하면 252건, 두 번 모두 20초마다 감지하면 334건, 두 번째만 8초마다 감지하면 360건이 남았다. 30초의 ‘예’는 차례로 2건, 16건, 40건이었다. 8초 방식에서 이 ‘예’의 11,093샘플 중 10,432~11,093개가 전달됐다
- 두 번째 감지 간격을 줄이면 정답 구간에서 넘어간 샘플 수가 148건은 늘고 205건은 같고 7건은 줄었다. 정답 밖 입력은 합계 490,274샘플에서 646,800샘플로 늘었다. 같은 Mac CPU에서 40회 감지 시간의 중앙값은 각각 0.834초와 0.916초였다. 기존 측정값이 섞였고 실행 시점과 부하가 달라 속도 순위를 정하지 않았다
- 짧은 대답 뒤에 한국어 낭독 10개를 붙인 209.28초 녹음에서는 9개 대답 중 8개에서 9개로 늘었다. 전사기에 들어간 길이는 118.296초에서 119.900초로, 호출은 21회에서 22회로 늘었다. 앞의 61초와 한 샘플에 말이 없는 합성음을 넣은 별도 녹음에서는 그 부분이 11.008초에서 11.940초로 늘었다

### 다른 세 화자의 단어와 환경음
- 공개 단어 15개를 진폭의 1/100로 줄인 녹음 앞에 0.25~7.25초 무음을 1초씩 늘려 붙였다. 120건 중 원본만 쓰면 52건, 두 번 감지하면 두 방식 모두 120건이 남았다. 두 번째 감지 간격을 20초에서 8초로 줄이면 단어 구간 입력은 총 12,264샘플, 단어 밖 입력은 25,496샘플 늘었다
- 앞에 무음을 붙이지 않은 60초 녹음에 ESC-10의 빗소리와 시계 소리를 각각 섞었다. 소음의 PCM16 최대 절댓값이 100일 때 두 방식 모두 각각 15개가 남았다. 400일 때 빗소리에서는 6개에서 7개로 늘면서 ‘가나’가 새로 들어갔다. 시계 소리에서는 12개에서 13개로 늘었지만 ‘가리다’와 ‘가루’가 새로 들어오고 21초의 ‘가두다’는 14,677샘플이 전부 빠졌다. 시계 소리만 있는 단어 밖 입력도 18,540샘플에서 86,721샘플로 4.261초 늘었다
- 단어를 뺀 환경음 네 파일은 이전 대조 녹음과 WAV 해시가 같았다. 이 60초 뒤에 무음을 두고 66초에 ‘네’를 붙인 68초 녹음으로 모의 전사기 호출을 확인했다. 20초 방식은 앞의 환경음을 모두 걸렀다. 8초 방식은 빗소리를 모두 걸렀지만 시계 소리는 최대 절댓값 100에서 2회 1.392초, 400에서 5회 3.256초를 전사기에 보냈다. 뒤의 ‘네’는 모든 조건에서 같은 길이와 위치로 들어갔다
- 앞뒤 1초에서만 잡힌 부분을 제외해 기존 감지 결과를 다시 계산했다. 시계 소리만 넣은 400 조건의 선택 길이는 3.256초에서 1.264초로 줄지만, 209.28초 녹음에서 정답 구간의 5,824샘플도 빠진다. 이 계산은 앱이나 평가 명령에 적용하지 않았다. 실제 Whisper로 대답 누락과 말이 없는 시간의 잘못된 전사를 함께 측정하기 전까지 앱 설정을 유지한다

### 명령과 코드 확인
- 5개 녹음의 증폭본을 별도로 계산하고 앞뒤 문맥을 붙인 59개 조각을 `make -C crates/seamone-asr measure-vad`로 감지했다. 원본 감지와 합친 7,092,499개 샘플의 선택 여부가 새 명령과 모두 일치했다. 추가로 환경음 네 조건과 소음이 섞인 두 녹음을 48개로 나눠 계산한 결과도 대조했다
- 변경 전에 새 명령을 거절하던 시험을 확인했다. 변경 후 `make -C crates/seamone-asr test-bench-asr`에서 기본과 Whisper 기능을 켠 구성 모두 38개씩 통과했다. 실제 Whisper 가중치가 필요한 한 건은 실행하지 않았다. `make -C crates/seamone-asr lint-bench-asr`, `make lint-format`, `make check-architecture`의 167개 검사도 통과했다
- 감지 파일 누락과 해시 불일치, 다른 녹음의 정답, WAV 형식 오류와 경로 누락, 알 수 없는 전사기를 모두 결과 없이 거절했다. 문서의 비교 명령은 저장한 결과와 일치했고 발화 감지를 켠 결과를 전체 입력 기준으로 쓰면 거절했다
- Opus 5.5 xhigh가 원본 시각과 읽기 범위, 명령과 설명을 검토했다. 증폭 명령이 하나뿐이라고 적힌 설명을 고쳤고 재검토에서 두 명령의 설명이 구현과 일치함을 확인했다

## 2026-12-16 06:20 KST 두 발화 감지 방식의 디코더 입력 대조
[비교 명령과 결과 읽는 법](../../model_eval/README.md#11-14-두-감지-방식에서-빠지거나-추가된-입력-찾기), [비교 코드](../../model_eval/seamone_research/compare_detections.py), [호출 구간 대조 시험](../../model_eval/tests/test_compare_detections.py), [사용한 공개 음성과 앞선 감지 결과](#2026-12-16-0526-kst-두-번째-감지-간격에-따른-짧은-대답과-소음-비교)

- 같은 녹음과 정답, 전사 조건에서 발화 감지를 켠 두 채점 결과를 입력한다. 전사기를 실제로 호출한 구간의 교집합을 원본 샘플 위치로 구한다. 한쪽만 받은 부분은 방향별로 센다. 겹말은 각 발화에 따로 기록하고 녹음 전체에서는 겹친 시간을 한 번만 센다
- 두 번째 감지 간격이 20초인 경우를 기준으로 8초일 때를 비교했다. 저장한 보고서 73쌍에 포함된 정답 625개와 녹음 105,636,501샘플을 별도 계산으로 대조했다. 같은 음성을 다른 위치와 소음 조건에서 재사용한 시험이다. 지표는 모의 전사기가 받은 음성의 범위다. 실제 글자 오류율과 사람의 청취 판단은 측정하지 않았다
- 시계 소리의 최대 절댓값이 100과 400인 두 녹음 모두 13초의 ‘결국’은 두 방식에서 각각 14,720샘플이 들어갔다. 기준은 13.036~13.956초, 후보는 13.060~13.980초다. 길이는 0.920초로 같아도 앞 384샘플이 빠지고 뒤 384샘플이 새로 들어갔다. 첫 시각과 끝 시각이 모두 24 ms 늦어졌다
- 시계 소리가 큰 15단어 시험에서 21초의 ‘가두다’ 14,677샘플이 모두 빠진 반면 ‘가리다’와 ‘가루’는 새로 들어갔다. 단어 밖 시각에 말이 없다는 표시가 없는 이 녹음에서 발화 밖 호출은 1회에서 6회로 늘었다. 다섯 번의 차이는 미확인으로 남긴다
- 60초 동안 시계 소리만 넣었다고 표시하고 66초에 ‘네’를 넣은 대조 녹음에서는 소음으로만 호출한 횟수가 0회에서 5회로 늘었다. 처음은 7.204~7.900초였고 다섯 번에 걸쳐 총 52,096샘플이 추가됐다. 73쌍의 전체 호출 1,347회 중 발화 밖 149회는 미확인 136회, 소음 11회, 여러 종류의 비발화가 이어진 호출 2회다
- 임의로 만든 구간 배치 500개를 양방향으로 비교했다. 추가와 누락, 무음과 소음, 음악이 섞인 호출과 미확인 호출 모두 샘플 위치별로 따로 계산한 결과와 일치했다. 전체 녹음과 비교하는 기존 명령의 출력 36개도 저장된 파일과 바이트 단위로 일치했다
- 전체 녹음 대신 감지를 켠 결과를 넣은 기존 비교와 감지를 끈 결과를 기준이나 후보로 넣은 새 비교는 모두 거절했다. 다른 녹음과 짝을 짓거나 비교 결과를 원본 채점 파일 대신 넣거나 파일이 없을 때도 부분 결과를 출력하지 않았다
- `make -C model_eval test`에서 새 시험 32개를 포함한 711개와 Ruff 검사가 통과했다. 같은 명령의 연구 파일 삭제 검사 19개, `make -k check-lint-policy test-architecture`의 정책 대조와 구조 시험 148개가 통과했다. 발화 밖 호출 시각을 추가한 뒤 주석과 lint 예외 검사도 확인했다
- 2026-12-16 06:22 KST에 Opus 5.5 xhigh가 두 감지 방식의 비교, 기존 전체 입력 비교와의 호환성, 입력 검증과 설명을 읽기 전용으로 검토했다. 이번 변경에서 재현 가능한 결함을 지적하지 않았다

## 2026-12-16 10:34 KST 음성 구간 평가 시험의 비교 결과 표시
[감지 구간과 전사 결과 비교 시험](../../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)

- 평가 예제만 검사할 때는 통과했지만 `make lint`가 시험 코드의 비교 세 곳을 거절했다. Whisper 평가 기능을 켜고 시험까지 포함하자 한 곳이 더 드러났다
- 합성 음성은 길이를 먼저 비교하고 첫 차이가 난 블록 안의 샘플 위치와 두 값을 표시한다. 감지 결과가 비어 있어야 하는데 구간이 남으면 해당 구간을 표시한다. Whisper의 원본 전사와 측정 결과는 구간 수와 각 구간의 내용을 순서대로 대조한다. 불일치 때는 첫 차이가 난 구간의 번호만 표시해 시험 로그에 전사문을 남기지 않는다
- 두 시험의 비교 부분을 분리해 합성 자료로도 확인했다. 음성 샘플은 앞뒤 두 배열 중 하나가 짧은 경우 두 가지, 값 변경과 순서 변경을 거절했다. 전사 결과는 구간 누락과 추가, 순서 변경, 글 수정, 시작 시각 수정을 모두 거절했다. 다섯 실패 메시지에 시험 전사문이 들어 있지 않았다
- `make -C crates/seamone-asr test-bench-asr`에서 기본 설정과 Whisper 평가 설정이 각각 38개 통과했다. 실제 가중치와 공개 한국어 WAV를 쓰는 대조 한 건은 제외했다. `make lint`와 `make lint-workspace-code CARGO_FEATURES=seamone-runtime/bench-whisper`가 통과했다. 10:32 KST에 Opus 5.5 xhigh가 비교 조건과 실패 출력을 읽기 전용으로 검토했고 재현 가능한 결함은 나오지 않았다
