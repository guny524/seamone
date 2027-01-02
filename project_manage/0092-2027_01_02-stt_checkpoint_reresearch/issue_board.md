# 최신 오픈소스 STT/ASR 시작 체크포인트 재리서치 및 다중 모델 평가 어댑터 분리
(이 파일: 기준 브랜치 `develop`의 이슈 board, 트래커 [이슈 #92](https://github.com/guny524/seamone/issues/92))
- 유형: research / model_eval
- 운영 상태: [project_board.md](../project_board.md) 4절(이슈) #92
- 마지막 갱신: 2027-01-02 20:35 KST

## 1. 사용자 지시 원문
- 2027-01-02 20:19 KST:
  > 나중에 내가 모델들을 좀 더 던져주긴 할 건데, 너도 인터넷에서 검색해보긴 해야 돼. 까먹지 말고 잘 기록해 둬.
  >
  > 나중에 해야 될 건, 우리가 지금 Qwen3 ASR 모델에서 시작하기로 했잖아. 아니면 Whisper large 모델 코리안이나. 근데 그거 말고도 요새 좋은 STT/ASR 모델들이 너무 많이 나왔거든.
  >
  > 그래서 좀 리서치를 해가지고 어떤 모델이 제일 성능이 좋은지, 어떤 모델에서 우리가 체크포인트를 시작해야 될지를 좀 다시 정해야 돼.

## 2. 비교 후보군 (초기 목록 + 사용자 추가 후보 병합 예정)
### 기존 기준선 (`model_eval/seamone_research/models.py`)
- Whisper: `base`, `small`, `large-v3-turbo`, `large-v3`
- Qwen3-ASR: `0.6B`, `1.7B`

### 우선 비교 신규 후보 (2027-01-02 Astra 6.3 Extra High 공동 선정)
1. **Telegram TinyASR** (`TelegramMessenger/TinyASR`, Apache-2.0): Rust 실행 경로, 스트리밍·재전사, 한국어 원본 체크포인트 보유 — 휴대폰 및 저사양 CPU 최우선 후보
2. **Cohere Transcribe 2 Nano 450M / 2B** (`CohereLabs/cohere-transcribe-2.0-nano`, Apache-2.0): 한국어 포함 14개 언어, 원문 전사와 정리 전사 지원
3. **NVIDIA Nemotron 3.5 ASR Streaming 0.6B** (`nvidia/nemotron-3.5-asr-streaming-0.6b`): 한국어 지원, 80~1,120ms 스트리밍(OpenMDW-1.1 재배포 조건 별도 검토)
4. **Microsoft VibeVoice-ASR-Streaming 1.5B** (`microsoft/VibeVoice-ASR-Streaming-1.5B`, MIT): 한국어 및 화자별 스트리밍 전사 — 다자 회의 비교 후보
5. **KoASR 0.6B** (`minpeter/koasr-0.6b`): 한국어·영어 혼용, 개발 용어 받아쓰기 비교 후보(공개 평가셋 학습 중복 여부 검증 필요)
6. **추가 웹 리서치 + 사용자가 추후 공유할 모델 후보군** (예: SenseVoice Small/Nano 등 CJK 경량 모델 포함)

- 1차 동일 기기 비교 순서: **TinyASR -> Cohere Nano -> Nemotron -> Qwen3-ASR 0.6B -> Whisper small**, 대형 모델은 품질 상한 및 증류 교사 후보로 병행 측정.
- 최종 선정은 **데스크톱용 / 휴대폰용 / 증류 교사용** 3개 축으로 분리 결정한다.

## 3. 고정 평가 기준
1. **인식 품질**: 한국어(FLEURS, Zeroth-Korean, HiKE 한영 혼용, 실제 회의, 전화, 방언, 소음, 겹말) + 목표 10개 언어(한·영·중·일·스페인·러시아·베트남·힌디·인도네시아·독일어), CER/WER, 인명·수량·단위·영어 용어 재현율, 원문 vs 화면 표기(띄어쓰기·문장부호) 분리 채점, 95% 신뢰구간.
2. **실시간 사용성**: RTF(M1 CPU ≤ 1.0, Apple Silicon 가속기 ≤ 0.33, 휴대폰 가속기 ≤ 1.0, PD7 기준), 첫 글자/최종 확정 지연, 부분 전사 수정 빈도, 0.5초 미만/0.5~1초/1~2초 발화 및 "네/예/아니/취소" 누락률, 30분·2시간 연속 전사 안정성.
3. **실제 제품 비용**: CPU 단독 / Apple Metal / Android·iPhone 실기기별 초기화 시간, 모델 크기, 최대 메모리, 전력·발열, Silero+CAM++ 및 화면 관측 동시 실행 비용.
4. **기기 학습과 FL 호환성**: LoRA 적용 가능 계층과 학습 가능 파라미터 수, 기기 1회 학습 비용, 기울기 계산·어댑터 재적용 검증, 다화자/다국어 집계 후 타 사용자 회귀 여부, 코드·가중치·학습 데이터 라이선스 및 공개 어댑터 재배포 가능성.

## 4. 할 일과 검증
- [ ] 4-1. 추가 웹 리서치 및 사용자가 제공할 최신 STT/ASR 후보군 취합·라이선스 검증
- [ ] 4-2. `model_eval/seamone_research/transcribe.py`의 Qwen 한/영 한정 및 비-Whisper 일괄 Qwen 처리 제거, 모델별 전사·스트리밍 어댑터 분리
- [ ] 4-3. `model_eval/seamone_research/lora_probe.py`와 `fl_train.py`의 모델 계열·한국어 고정 의존 해제
- [ ] 4-4. 동일 체크포인트·음성 해시·정답·스레드 고정 조건에서 1차 후보군 벤치마크 실행 및 95% 신뢰구간 비교표 작성
- [ ] 4-5. 데스크톱용·휴대폰용·증류 교사용 시작 체크포인트 최종 결정([PD9](../project_decision.md) 확정)

## 5. 지금 상태
- 2027-01-02: 사용자 지시와 Astra 6.3 Extra High 자문을 바탕으로 리서치 후보군, 평가 축, `model_eval` 선행 수정 지점을 정리했다. 사용자가 추가 후보를 전달하거나 리서치 착수를 지시하면 4-1부터 진행한다.
