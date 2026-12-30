# 서버에서 받아쓰기와 문장 정리를 따로 학습한 결과
2026-12-17에 공개 자료만으로 LoRA 세 벌을 학습했다. 기본 가중치를 고정하고 일부 층에 더한 작은 행렬만 바꿨다. 이 표본에서 원본보다 총 오류가 줄어든 후보가 없어 앱에 적용하지 않았다. 기기 학습, 연합학습, 사용자 음성 전송은 시험에 포함하지 않았다.

## 1. 한국어 받아쓰기
[Whisper small](https://huggingface.co/openai/whisper-small)과 [학습 전후 수치 및 파일 해시](../../project_manage/none-2026_12_17-personal_voice_keyboard/irreplaceable_evidence/server-pilot-20261217.json)를 함께 본다. [글자 오류율 계산](../seamone_research/cer.py)은 공백과 문장부호를 빼고 세트 전체의 삽입·삭제·치환 수를 정답 글자 수로 나눈다. 숫자는 원문 표기를 유지한다.

- 매번 원본 모델에서 시작했다. 한국어 FLEURS 16개와 Zeroth 16개를 학습에 썼다. 첫 시험은 약 236초, 다음 시험은 약 234초다. 짧은 파일을 고르는 2~10초 조건은 이 시험에만 썼다
- 첫 시험에서 파일 순으로 고른 Zeroth 학습 음성은 모두 한 사람이 읽었다. 다음 시험에서는 한 사람당 두 개로 제한해 여덟 사람의 발화를 골랐다. 문장도 달라져 화자 수만의 효과로 볼 수 없다
- 두 시험에서 똑같은 16개 녹음, 정답 518자를 검증에 썼다. 원본은 53개 오류(10.23%), 첫 시험은 56개(10.81%), 여덟 명으로 분산한 시험은 54개(10.42%)였다
- FLEURS 공식 validation 8개, 정답 221자에서 각각 15개, 18개, 17개가 틀렸다. Zeroth는 train 파일 안에서 화자 두 명을 학습에서 제외했고, 검증에 뽑힌 8개는 그중 한 사람의 목소리였다. 정답 297자에서 각각 38개, 38개, 37개가 틀렸다. 공식 test 점수와 비교하지 않는다
- 두 번째 시험에서 원본보다 두 문장이 나아졌고 한 문장이 나빠졌다. 나빠진 FLEURS 발화 `1327615902560662022.wav`의 정답은 “100피트”다. 원본은 “100비트”, 두 학습본은 “백비트”라고 썼다. 늘어난 세 글자 오류는 숫자 표기 차이이고 단위 인식은 모두 실패했다. 다음 검증에서는 원문 표기 점수와 숫자 값·단위의 정확도를 함께 본다
- 검수 연습용 음성 8개(59.352초)는 학습·검증에서 뺐다. Zeroth의 검수용 화자는 학습에도 등장하므로 새 화자에 대한 평가에 쓸 수 없다. 기존 [공식 시험 목록](../data/eval_ids.json)의 식별자를 제외하고, 뽑은 표본 사이에서 파일 식별자, 정규화한 글과 디코딩한 파형 해시의 중복을 거절했다

## 2. 받아쓴 글 정리
[Qwen3 0.6B 텍스트 모델](https://huggingface.co/Qwen/Qwen3-0.6B)에 [DisfluencySpeech 데이터 설명](https://huggingface.co/datasets/amaai-lab/DisfluencySpeech/blob/main/README.md)의 영어 전사 두 종류를 사용했다. 한 화자가 대화를 재연한 자료다. 머뭇거림과 말 바꾸기가 들어 있는 전사 A를 입력으로, 이를 덜어낸 전사 C를 목표로 삼았다. 정리한 글과 실제 발화가 다른 예를 받아쓰기 모델에 가르치지 않았다.

- 학습 48쌍, 검증 12쌍에서 글자나 숫자가 달라지는 예와 유지되는 예를 절반씩 골랐다. 같은 원문이나 목표 문장이 다른 쌍에 나타나면 제외했다. 입력 지시와 빈자리는 손실에서 뺐다
- 영어 검증에서 정리가 필요한 6건은 학습 전후 모두 365자 중 오류 45개, 완전 일치 0건이다. 유지할 6건은 두 번 모두 557자 중 오류 11개, 완전 일치 4건이다
- [한국어 합성 진단 10건](../data/cleanup_holdout.json)은 학습에 넣지 않았다. 공백과 부호까지 완전 일치한 문장은 전후 모두 1건이다. 정규화한 오류는 124자 중 23개에서 24개가 됐다. “오늘은”을 “오늘”로 바꿨고 “몇 시에”를 “1시”로 쓰는 오류도 남았다. 이 예문은 사람이 판정한 정답이 없어 실제 한국어 성능을 추정하는 데 쓰지 않는다
- 기존 [기기 시험](2026_12_17_cleanup_edits.md)과 실행 방식이 다르다. 이번에는 서버의 FP32 모델로 자유 생성한 글을 직접 비교했다. 양자화나 앱의 원문 복원 검사 효과는 포함하지 않았다
- 다음 자료는 한국어에서 같은 녹음에 대해 들린 그대로의 글과 사용자가 입력창에 남기려는 글을 따로 확인한 쌍이다. 반복 강조, 정정 전후 성명 전체, 뜻이 있는 “음”, 날짜와 수량, 질문 보존을 구분한다. 정리 의도를 비워 둔 경우는 원문 유지로 간주하지 않는다

## 3. 이번에 쓴 공개 자료와 추가 후보
[고정한 저장소, revision, 파일, SHA-256](../data/pilot_sources.json)과 [실행 방법](../README.md#13-공개-자료로-서버에서-학습하기)을 기록했다. 자료별로 학습 허용 범위와 어떤 정답을 제공하는지 확인한다.

- 이번에 사용한 [Google FLEURS](https://huggingface.co/datasets/google/fleurs) 한국어와 [Zeroth 한국어](https://huggingface.co/datasets/kresnik/zeroth_korean)의 [원배포처](https://www.openslr.org/40/)는 CC BY 4.0을 표시한다. [DisfluencySpeech](https://huggingface.co/datasets/amaai-lab/DisfluencySpeech)는 Apache 2.0을 표시한다. 서버에서 각 자료의 일부만 썼다
- 한국어 자연 발화는 AI Hub의 [한국어 음성](https://www.aihub.or.kr/aihubdata/data/view.do?dataSetSn=123)과 [감정이 태깅된 성인 자유대화](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=71631)를 먼저 확인한다. 신청과 이용 조건을 충족한 원본에서 발음, 정서법, 비유창성 표기의 뜻을 확인한 뒤 학습용 쌍을 만든다. 정서법 전사를 사용자 의도에 맞춘 편집문으로 간주하지 않는다
- 소음은 [소음 환경 음성인식](https://www.aihub.or.kr/aihubdata/data/view.do?currMenu=115&topMenu=100&aihubDataSe=data&dataSetSn=568)과 [명령어 인식을 위한 소음 환경](https://www.aihub.or.kr/aihubdata/data/view.do?currMenu=115&topMenu=100&aihubDataSe=data&dataSetSn=71405), 겹말은 [주요 영역별 회의](https://www.aihub.or.kr/aihubdata/data/view.do?dataSetSn=464)와 [회의 음성](https://www.aihub.or.kr/aihubdata/data/view.do?dataSetSn=132)이 후보다. 화자별 정답이 있는지 확인하고 같은 회의가 학습과 평가에 걸치지 않게 한다
- [DEMAND](https://zenodo.org/records/1227121) 지하철·식당, [MUSAN](https://www.openslr.org/17/), [잔향과 소음](https://www.openslr.org/28/)은 확인된 발화의 환경을 바꾸는 자료다. 먼저 원본과 소음 파일을 목적별로 분리한다. 배경 말소리와 목표 화자가 겹치는 조건은 [LibriMix](https://github.com/JorisCos/LibriMix)처럼 원화자별 음성을 보존해 평가한다
- [VoxCeleb](https://www.robots.ox.ac.uk/~vgg/data/voxceleb/)과 [화자 인식용 음성](https://aihub.or.kr/aihubdata/data/view.do?dataSetSn=537)은 화자 확인, [WearVox](https://huggingface.co/datasets/zlinao/WearVox)는 기기에 건넨 말 판별에 해당한다. WearVox는 비영리 조건이 있다. [Speech-MASSIVE-test](https://huggingface.co/datasets/FBK-MT/Speech-MASSIVE-test)와 [DAI-ASR-I18N](https://huggingface.co/datasets/davidai-labs/DAI-ASR-I18N)은 학습에서 제외했다
- 추가 언어별 받아쓰기 후보는 [Common Voice](https://commonvoice.mozilla.org/en/datasets)와 영어 [LibriSpeech](https://huggingface.co/datasets/openslr/librispeech_asr)다. 영어 정리 후보인 [Proofed](https://huggingface.co/datasets/danielrosehill/Proofed-ASR-Cleanup-Training-Data)는 원문 오류가 섞이는지 먼저 확인한다. [LVW](https://huggingface.co/datasets/Lucasgitguy-co/lvw-dictate-cleanup)에는 DisfluencySpeech에서 온 쌍이 있어 같은 자료의 중복 학습과 평가 유출을 점검해야 한다

## 4. 재현 범위
- Linux CPU, Python 3.12.12, FP32, 스레드 3개, seed 20261217, AdamW 학습률 0.0002, 한 묶음 4개, 2회 반복, LoRA rank 8과 alpha 16, 최대 생성 길이 96토큰을 썼다. 서버 전용 가상환경의 버전은 결과 JSON에 남겼다. 저장소의 의존성 잠금 파일과 다르다
- Whisper는 동결한 인코더 출력을 재사용하고 디코더의 self-attention과 cross-attention에서 q_proj와 v_proj만 바꿨다. 학습 가능 변수 589,824개로 16회 업데이트했다. Qwen은 마지막 네 층의 q_proj와 v_proj에 학습 가능 변수 163,840개로 24회 업데이트했다
- 저장한 어댑터를 원본에 다시 불러와 Whisper 두 벌은 각각 16건, Qwen은 22건 전부 저장 당시와 같은 글을 냈다. Whisper 최초 실행에서 패딩 마스크 경고가 있어 재검증에는 실제 입력 길이로 만든 마스크를 넘겼다. 생성 결과에 차이가 없었다
