# 받아쓰기와 글 정리 모델 평가, LoRA 검증
- Seamone의 전사 오류율, [받아쓴 글의 정리 품질](#12-받아쓴-글의-정리-품질), 기기 안 학습 계산을 확인한다. 평가 코드는 앱에 포함하지 않는다
- [라벨 없는 연합학습 모의실험](#14-라벨-없는-연합학습-모의실험)은 공개 음성으로만 돌리는 연구다. 제품은 사람이 확인한 전사만 학습한다
- Python 3.12 와 uv, 가상환경은 `model_eval/.venv`

## 1. make target
- `make -C model_eval install`: 의존성을 설치한다
- `make -C model_eval lint`: 삭제 경계 AST 검사와 행동 시험, ruff 검사와 형식 검사
- `make -C model_eval test`: lint 를 돌린 뒤 pytest
- `make -C model_eval test-offline`: CI의 Linux runner에서 외부 네트워크를 분리한 뒤 같은 lint와 pytest를 실행한다. 먼저 `uv sync --locked --project model_eval`로 가상환경을 준비한다. `sudo` 권한으로 네트워크 namespace를 만들고 원래 사용자로 돌아와 loopback 인터페이스만 있는지 확인한다
- `make -C model_eval eval-ids`: 시험 세트의 표본 id 목록(`data/eval_ids.json`)을 만들고 음성을 `.tmp/hf` 에 둔다
- `make -C model_eval eval-audio`: 표본 id 목록은 그대로 두고 그 음성만 `.tmp/hf` 에 준비한다. 레포를 새로 받은 컴퓨터에서 쓴다
- `make -C model_eval prefetch MODELS="whisper-small ..."`: 모델 가중치를 미리 받는다
- `make -C model_eval cer`: 후보 모델의 글자 오류율(CER)을 잰다
  - `MODELS` 로 모델, `SETS` 로 세트를 고르고, `N` 은 세트마다 앞에서부터 잴 발화 수다(`N=5` 면 빠른 확인)
  - 모델마다 process 하나로 돌고 가설 글을 `.tmp/research/hyp/<모델>/<세트>.jsonl` 에 쌓는다, 멈췄다 다시 돌려도 이어 쓴다
  - 끝에 `score` 가 저장된 가설 글로 CER 을 다시 계산해 낸다
  - 가설 글 옆의 `<세트>.config.json` 이 측정 설정(모델과 데이터의 revision, 정규화 판, 표본 목록 해시)을 기록하고, 이어 쓸 때 대조해 다르면 멈춘다
- `make -C model_eval score MODELS="..."`: 저장된 가설 글로 CER 을 다시 계산한다(모델을 돌리지 않는다)
- `make -C model_eval compare MODELS="a b" SETS="fleurs_ko zeroth_ko" PAIR="a b"`: 같은 발화에서 세트들을 합친 CER 과 두 모델의 CER 차이를 낸다
- `make -C model_eval lora LORA_MODELS=... LORA_DEVICES=mps`: LoRA 를 붙여 순전파와 역전파를 돌려 성공 여부와 시간과 메모리를 잰다
  - `LORA_BATCH`(기본 4)는 음성 묶음 크기, `LORA_SCOPE` 는 LoRA 를 붙일 범위(`all` 은 음성 인코더와 글 디코더 모두, `decoder` 는 글 디코더만)
- `make -C model_eval fl-sim`: 라벨 없는 연합학습 모의실험을 돌린다. 옵션과 순서는 [14절](#14-라벨-없는-연합학습-모의실험)에 있다

## 2. 자리
- `seamone_research/cer.py`: 글 정규화와 CER 계산
- `seamone_research/data.py`: 시험 세트(FLEURS 한국어와 영어, Zeroth-Korean)의 표본 뽑기와 음성 준비
- `seamone_research/cache.py`: 전용 cache의 삭제 입구 `remove_inside`, HF_HOME 아래 eval-raw/seamone_eval 안에서만 root의 자식을 지우며 공유 hub는 거절한다, 소스와 시험의 직접 삭제 API는 AST 검사로 막고 경로와 symlink는 행동 시험으로 확인한다
- `seamone_research/models.py`, `transcribe.py`: 후보 모델과 같은 interface 의 받아쓰기
- `seamone_research/measure.py`, `hypotheses.py`: 받아쓰기 실행과 가설 글 파일 읽기와 쓰기
- `seamone_research/score.py`, `compare.py`: 채점, 같은 발화에서 모델끼리 견주기
- `seamone_research/lora_probe.py`: 학습 가능성 시험
- `seamone_research/fl_data.py`, `pseudo_label.py`, `fedavg.py`, `fl_train.py`, `fl_sim.py`: 라벨 없는 연합학습 모의실험의 기기 데이터, 자동 전사, 가중치 합치기, 학생 모델의 학습, 방법 비교
- `seamone_research/paths.py`, `memory.py`, `prefetch.py`: 폴더 자리, 메모리 재기와 돌려주기, 가중치 미리 받기
- `data/eval_ids.json`, `data/fl_client_ids.json`: 시험 표본과 모의실험 기기의 발화 id 목록, git 에 둔다
- `results/`: 결과 문서
- 가중치와 시험 음성은 메인 레포의 `.tmp/hf` 한 곳에만 둔다(Makefile 이 `HF_HOME` 으로 정한다, worktree 마다 받지 않는다)

## 3. 사람 정답 fixture로 실제 optimizer 한 번 돌리기
- `make -C model_eval prefetch MODELS=whisper-small`로 고정한 PyTorch 모델을 먼저 준비한다, `verified-step`은 로컬 cache의 revision만 읽는다
- `make -C model_eval training-fixture`는 고정한 `google/fleurs` revision의 한국어 train split에서 짧은 발화 하나와 사람 정답을 받아 `.tmp/research/training-fixture/`에 둔다, archive를 끝까지 내려받지 않는다
  - [표본 준비 도구](seamone_research/training_fixture.py)는 목록의 길이와 별개로 실제 음성을 읽는다. 16 kHz mono에서 1~192,000개 샘플만 받는다. 12초를 넘으면 문장과 음성이 어긋나지 않도록 발화 전체를 건너뛴다
  - 공백만 있거나 UTF-8 기준 32,768바이트를 넘는 정답은 후보에서 뺀다. 캐시는 평가 ID, 음성 SHA-256, 출처와 버전을 확인하고 같은 음성 검사를 한다. 실패하면 파일을 덮어쓰거나 다시 받지 않고 중단한다
  - 12초 기준은 이 도구가 고르는 연구 표본 한 건에만 적용한다. 회의 녹음과 전사에는 적용하지 않는다
- `make -C model_eval verified-step PROOF_DEVICE=cpu`는 Whisper small decoder의 q/v projection에 LoRA를 붙여 AdamW optimizer step 한 번을 실행한다
  - [모델을 읽기 전](seamone_research/verified_step.py)에 표본의 출처와 버전을 대조한다. 새 연구용 명세에 `prepared_by`가 `seamone_research.training_fixture`로 적혀 있으면 한국어 FLEURS 출처와 고정한 버전이 모두 맞아야 한다. 예전 명세도 두 값 중 하나만 일치하면 거절한다
  - 다른 공개 자료도 같은 폴더에 두거나 원본 TSV의 해시를 기록할 수 있다. 일반 입력은 16 kHz mono 기준 0초 초과 30초 이하까지 받는다. 명세 검사는 기록의 불일치를 찾는 용도다. 생성 도구, 출처, 버전을 모두 바꾼 파일의 원본은 이 정보만으로 식별할 수 없다
- 기반 모델의 모든 고정 parameter를 전후 SHA-256으로 대조하고 adapter 변화량이 0보다 큰지 확인한다, `proof.json`과 adapter는 `.tmp/research/verified-step/`에 둔다
- `FIXTURE`와 `PROOF_DIR`로 입력 manifest와 출력 폴더를 지정한다, manifest는 공개 사람 정답의 train split만 받고 평가 ID와 충돌하거나 음성 SHA-256이 다르면 거절한다
- fixture와 정답, 모델 가중치, adapter는 git에 넣지 않는다, 이 입력은 앱의 검증이나 학습 대기열로 들어가지 않는다
- 이 시험은 학습 계산이 실행됐는지 확인한다, CER 개선이나 앱의 native 학습, GGML adapter 적용을 증명하지 않는다

## 4. 한국어 낭독의 내용과 화면 표기 채점
[고정한 한국어 FLEURS 정답](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv)과 [발화 순서](data/eval_ids.json)를 쓴다. [CPU 속도 시험](../README.md#한국어-공개-음성으로-cpu-전사-속도-재기)의 발화 수에 맞춰 기존 전사를 다시 채점할 수 있다.

- `make -C model_eval install`로 준비한 환경에서 저장소 최상위 폴더를 기준으로 아래 명령을 실행한다. `--clips`는 속도 결과의 `measurement.measured_clips`와 같은 10 또는 5를 고른다
- 입력은 `.tmp/research/hyp/<모델>/fleurs_ko.jsonl`과 같은 폴더의 `fleurs_ko.config.json`이다. 다른 곳에 저장했다면 `--hyp-dir`에 모델 폴더들의 상위 경로를 준다
- [채점 명령](seamone_research/bench_cer.py)은 모델을 불러오거나 파일을 고치지 않는다. 모델별 버전, 장치, 자료형과 오류 수, 정답 글자 수, 글자 오류율(CER)을 표준 출력에 JSON으로 쓴다

```sh
uv run --directory model_eval --no-sync python -m seamone_research.bench_cer \
  --clips 10 --models whisper-base whisper-small whisper-large-v3-turbo qwen3-asr-0.6b qwen3-asr-1.7b
```

### 4-1. 같은 발화를 비교하는 방법
- 기존 `score`와 `compare`는 모델별 발화 수가 다르면 공통으로 전사한 앞부분에서 같은 순서, 원문 정답과 음성 길이를 확인한다. `bench_cer`는 요청한 개수까지 없는 모델이 하나라도 있으면 점수를 내지 않는다
- `bench_cer`는 측정 설정의 모델 및 자료 버전과 전체 ID 목록의 해시를 대조한다. 이어서 첫 5개 또는 10개의 파일명, 편집 전 정답과 표본 수를 원본과 대조한다. 기준 해시는 원본 TSV에서 해당 순서대로 고른 `[file_name, raw_transcription, num_samples]` 배열들의 목록을 `json.dumps(records, ensure_ascii=False, separators=(",", ":"))`로 직렬화한 UTF-8 바이트의 SHA-256이다. 표본 수는 정수다
- 속도 시험은 WAV 내용도 검사한다. 기존 전사 파일에는 당시 입력한 WAV 해시가 없어 그 실행의 음성 바이트나 발화 감지 설정까지 확인할 수 없다. 이 점수만으로 CPU 전사 속도나 감지 전후의 인식 차이를 판단하지 않는다

### 4-2. 정답과 전사의 채점 기준
- 두 점수 모두 NFC로 합치고 소문자로 바꾼 뒤 제어 문자와 서식 문자(Cc, Cf)를 제외한다. 숫자와 기호를 유지하고 발화별 편집 거리의 합을 해당 기준의 전체 정답 글자 수로 나눈다
- `content`는 기존 내용 채점 규칙에 따라 문장부호와 공백(P*, Z*)을 제거한다
- `display`는 원본 정답에 있는 문장부호와 띄어쓰기를 그대로 센다. 앞뒤 공백도 포함한다. 두 점수의 분모가 다르므로 오류율을 빼서 띄어쓰기 오류율로 해석할 수 없다

## 5. 한국어 낭독에서 이름과 수량을 확인하는 방법
[한국어 FLEURS 시험 원문](https://huggingface.co/datasets/google/fleurs/blob/70bb2e84b976b7e960aa89f1c648e09c59f894dd/data/ko_kr/test.tsv)과 [평가 순서](data/eval_ids.json)를 기준으로 [지정한 표현 목록](seamone_research/bench_terms.py)만 비교한다. `400년`을 `사백 년`으로 적었는지, 다른 연도를 썼는지 구분하기 위해 원문 표기와 허용한 다른 표기를 함께 센다.

### 5-1. 저장한 전사로 실행하기
- 저장소 최상위 폴더에서 실행한다. 입력 경로와 측정 설정, 정답 및 녹음 길이 대조 방법은 4-1절(같은 발화를 비교하는 방법)과 같다. 모델을 실행하지 않고 표본과 모델 정보, 집계만 출력한다
- 다섯 모델에는 첫 19개 발화의 전사가 있다. Qwen 0.6B를 뺀 네 모델에는 첫 56개의 전사가 있다. 19개가 56개에 포함되므로 두 결과를 합산하지 않는다. 선택한 모델에 필요한 전사가 부족하면 비교를 중단한다

```sh
uv run --directory model_eval --no-sync python -m seamone_research.bench_terms \
  --clips 19 --models whisper-base whisper-small whisper-large-v3-turbo qwen3-asr-0.6b qwen3-asr-1.7b
uv run --directory model_eval --no-sync python -m seamone_research.bench_terms \
  --clips 56 --models whisper-base whisper-small whisper-large-v3-turbo qwen3-asr-1.7b
```

### 5-2. 무엇을 세는가
- 정답과 전사 양쪽에서 `person`은 한글로 적은 인명 9종, `latin_name`은 제품·행사·방송·단체 등의 영문 이름 5종을 찾는다. 같은 이름의 반복도 매번 센다. 길이 단위나 괄호 안 번역문은 영문 이름에 넣지 않는다
- `quantity`는 값과 단위를 함께 본다. 날짜는 연도·월·일을 각각 센다. `8월15일`과 `8월 15일`에서 월과 일의 표기는 각각 같다. 항목 사이 공백은 4-2절의 `display`로 확인한다. `25~30년`처럼 목록에 정한 범위는 한 건으로 센다. `note_quantity`는 공개 정답의 괄호 안에만 있는 치수와 환산값 세 가지다. 실제 낭독 여부는 확인하지 못했다
- `reference`는 정답에서 찾은 횟수다. `matched`는 발화와 분류가 같고 순서가 유지되는 표현 쌍의 최대 개수다. 목록에 표시한 낱말 경계에서 공백과 탭이 달라도 인정하고 영문 이름은 대소문자 차이도 허용한다. 수량은 목록에 지정한 표기만 같은 값으로 센다. 예를 들어 `15미터`와 `15m`는 짝이 되고 `15mm`는 빠진다
- `verbatim`은 그중 NFC로 합친 표현의 철자, 대소문자와 띄어쓰기까지 같은 횟수다. 같은 개수로 여러 가지 짝을 지을 수 있으면 표기가 더 많이 일치하는 쪽을 쓴다. 조사와 문장의 다른 부분은 이 숫자에 들어가지 않는다
- `unmatched_reference`와 `unmatched_hypothesis`는 각 쪽에서 짝이 없는 **목록 안의 표현**이다. 앞뒤 순서가 바뀌어도 양쪽에 남을 수 있다. `uncovered_digit_runs`는 목록으로 해석하지 못한 연속된 0~9 숫자열의 수다. 잘못된 숫자를 쓴 건지 경계 인식에 실패한 건지 원문과 대조해야 한다
- 한 번 찾은 항목은 다음 수량을 판단할 때 제외한다. `십오일 두 번`에서는 날짜와 횟수를 모두 센다. 그 밖의 앞말이 채점기에서 지정한 수사 조각이면 뒷부분을 별개로 세지 않는다. 예를 들어 `백 이십 명`에서 `이십 명`을, `열 두 번`에서 `두 번`을 따로 세지 않는다. 부호·범위·나눗셈 기호와 이어진 수량도 제외한다. `14∼15일 두 번`에서는 `15일`을 범위의 일부로 보고 뒤에 나오는 `두 번`만 센다. 두 숫자열은 `uncovered_digit_runs`에 남긴다. 이 규칙은 `만 53세`의 `만`처럼 수사와 같은 글자가 다른 뜻으로 쓰일 때 실제 수량을 놓칠 수 있다
- 목록에 없는 이름·수량, 알려지지 않은 어미, 발음만 같은 이름은 인식하지 못할 수 있다. 같은 표현이 있어도 그 표현이 가리키는 사람이나 문장의 의미가 맞는지 알 수 없다. 이 결과로 한영 언어 전환이나 실제 회의 전체의 인식률을 추정하지 않는다

## 6. HiKE 한영 혼용 전사 채점
[HiKE 논문](https://aclanthology.org/2026.findings-eacl.33/)과 [공개 시험 자료](https://huggingface.co/datasets/thetaone-ai/HiKE/tree/255609b24005e1fcce3f8b3a452260aaf2872cc9)의 한영 혼용 발화 1,121개를 [저장한 전사 채점기](seamone_research/bench_hike.py)로 비교한다. 단어에서 언어가 바뀌는 발화는 457개, 구에서 바뀌는 발화는 607개, 문장에서 바뀌는 발화는 57개다.

### 6-1. 정답 대조와 모델 평가
- 저장소 최상위 폴더에서 `make -C model_eval install`로 환경을 준비한다. 아래 경로 변수에 이미 보관한 파일의 절대경로를 지정한다. 채점 명령은 음성을 전사하거나 자료를 내려받지 않는다
- 첫 명령의 `HIKE_TEST`는 공개 시험 파일 `data/test-00000-of-00001.parquet`이다. 정답 열만 읽고 정답을 전사로도 넣어 채점 과정에서 생기는 차이를 찾는다. 이 결과는 `label_control`에 출력한다
- 두 번째 명령의 `HIKE_A`와 `HIKE_B`는 각각 [HiKE 평가 코드](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/main.py#L77-L118)가 읽는 모델별 `prediction.jsonl`이다. `--prediction` 뒤에 실행을 구분할 이름과 경로를 한 쌍씩 준다. 이름에는 실제 모델 버전과 실행 조건을 넣는다. 파일만으로 실행 장치와 사용한 가중치를 확인할 수는 없다

```sh
uv run --directory model_eval --no-sync python -m seamone_research.bench_hike \
  --check-labels "$HIKE_TEST"

uv run --directory model_eval --no-sync python -m seamone_research.bench_hike \
  --prediction "$MODEL_A" "$HIKE_A" --prediction "$MODEL_B" "$HIKE_B"
```

- 한 줄에 발화 하나를 둔다. `sample_id`, `cs_level`, `text_normalized`, `text_pier_labeled`, `loanwords`는 공개 자료의 문자열을 그대로 유지한다. 각 행에서 이 순서로 뽑은 배열을 ID 순으로 정렬한 뒤 `json.dumps(labels, ensure_ascii=False, separators=(",", ":"))`의 UTF-8 바이트로 SHA-256을 구한다. 모든 모델에서 같은 고정값과 대조한다
- `pred_text`에는 해당 발화의 전사 문자열을 넣는다. 아무 글자도 내지 못했으면 빈 문자열을 쓴다. 발화가 빠지거나 중복되거나 정답이 달라지면 전체 비교를 중단한다. 입력을 고치지 않고 버전과 집계만 표준 출력에 쓴다

### 6-2. 점수를 읽는 방법
- [혼합 오류율(MER)](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/metrics/mer.py)은 한글 음절 하나와 영어 단어 하나를 각각 한 단위로 세고 발화 전체의 삽입·삭제·대치 수를 정답 단위 수로 나눈다
- [전환 위치 오류율(PIER)](https://github.com/enesyugan/PIER-CodeSwitching-Evaluation/blob/e3436cd269a6c3e89495d16f0376877c936ebd1e/jiwer/process.py#L697-L763)은 전체 어절을 정렬한 뒤 `text_pier_labeled`의 `<tag …>`가 표시한 위치에서만 오류를 센다. 한국어도 표시 대상이다. 삽입은 정답의 다음 위치가 표시됐을 때 센다. [HiKE의 끝 처리](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/metrics/__init__.py#L9-L18)에 맞춰 양쪽에 표시 없는 어절 하나를 덧붙이므로 끝에 추가한 단어는 전환 오류에 들어가지 않는다
- [특수 공백 시험](../project_manage/0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0826-kst-전환-위치의-특수-공백과-모델별-입력-검증)에서 줄바꿈 방지 공백 하나를 글자 사이에 넣으면 MER은 그 공백에서 단어를 나누지만 PIER은 같은 어절로 처리했다. 따라서 전사 파일을 만들 때 공백을 임의로 바꾸면 전환 위치 점수가 달라질 수 있다
- [발화별 평균](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/main.py#L77-L118)을 `word`, `phrase`, `sentence`, `all`로 나눠 백분율로 표시한다. 길이가 달라도 발화 하나의 비중은 같다. 삽입이 많으면 100%를 넘을 수 있다
- `default`는 [공개 코드의 순서](https://github.com/ThetaOne-AI/HiKE/blob/436f6aaa7390ab94c78a928baba47ec668a5621c/src/utils.py#L26-L63)대로 발화별 외래어를 치환한다. `without_replacement`는 그 치환만 끈 대조다. 예를 들어 `로봇은`을 `robot은`으로 바꾸면 전환 위치를 채점할 때 전사 쪽만 `robot 은`으로 나뉠 수 있다. 정답을 그대로 전사로 넣어도 차이가 생기므로 같은 설정끼리 비교하고, 모델 점수에서 대조 결과를 일괄 차감하지 않는다

## 7. 한국어 소음 녹음 쌍 비교
[AI Hub 소음 환경 음성인식 데이터](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=568&topMenu=100)의 음성 위주 녹음(`_SD.wav`)과 소음이 섞인 녹음(`_SN.wav`)에서 같은 발화의 글자 오류율(CER)이 얼마나 달라지는지 비교한다. 음성 위주 녹음에도 소음이 남아 있을 수 있다. [채점기](seamone_research/bench_noise.py)는 이미 저장한 전사와 시험용 정답을 읽는다. 실제 음성의 동기화와 모델 실행은 전사 파일을 준비하는 쪽에서 확인한다.

### 7-1. 정답과 전사 준비
- 시험에 쓸 녹음의 라벨 JSON 하나 또는 그 파일들만 담은 폴더를 `NOISE_LABELS`에 지정한다. 하위 폴더의 JSON도 읽는다. 공식 예시의 필드명과 대소문자를 따른다. 자료의 `dataSet`은 `소음환경음성데이터`이고 모든 파일의 `version`이 같아야 한다
- 모델마다 이름과 UTF-8 JSONL 파일 하나를 지정한다. 모델 이름에 버전과 양자화 조건을 포함한다. 한 행에 한 발화의 한 조건을 담는다. `speaker`, `speakerText`, `startTime`, `endTime`은 라벨의 `dialogs`에서 복사한다. 시각은 초 단위 문자열이며 `1`과 `1.0`은 같다. 모델에 정답을 입력하지 않고 결과를 저장할 때만 붙인다
- 아래 두 행은 형식을 보여 주는 합성 예시다. 소음이 섞인 녹음의 전사에서 한 글자가 빠졌다

```jsonl
{"mediaUrl":"실험/01_SD.wav","recDevice":"휴대폰","speaker":"화자1","startTime":"1","endTime":"3","speakerText":"다시 봐요","pred_text":"다시 봐요"}
{"mediaUrl":"실험/01_SN.wav","recDevice":"휴대폰","speaker":"화자1","startTime":"1","endTime":"3","speakerText":"다시 봐요","pred_text":"다 봐요"}
```

```sh
uv run --directory model_eval --no-sync python -m seamone_research.bench_noise \
  --labels "$NOISE_LABELS" \
  --prediction "$MODEL_A" "$PREDICTION_A" --prediction "$MODEL_B" "$PREDICTION_B"
```

### 7-2. 같은 발화를 고르는 기준
- [녹음과 발화 대조](seamone_research/noise_pairs.py)는 `mediaUrl`의 폴더를 포함한 경로에서 조건과 확장자만 제거해 녹음을 식별한다. 두 조건의 경로가 이 규칙에 맞고 발화 시각도 맞는지 실측 전에 원본으로 확인한다. 표시가 같은 파일명이라도 상위 폴더가 다르면 별개 녹음이다
- 녹음에 공통 라벨 하나를 써도 된다. 양쪽 라벨을 모두 넣으면 장치, 소음 분류, 발화별 화자와 시각, 정답이 일치해야 한 번만 센다. 같은 녹음에서 화자와 시작 및 종료 시각으로 발화를 구별한다. 등록하지 않은 화자, 녹음 길이 밖의 발화, 중복 행, 정답 불일치는 채점을 중단한다
- `coverage`는 모델별로 양쪽 전사가 있는 발화(`both`), 한쪽만 있는 발화(`sd_only`, `sn_only`), 양쪽이 다 없는 발화(`neither`)를 센다. `pred_text`가 빈 문자열이면 모델이 아무 글자도 내지 않은 것으로 보고 정답 글자 수만큼 삭제 오류를 센다
- 모든 모델에 두 조건이 다 있는 발화만 `compared`에 넣고 빠진 발화는 `excluded`에 한 번씩 센다. 공통 발화가 없으면 `scores`는 `null`이다. 어려운 녹음이 많이 빠지면 점수가 좋아 보일 수 있으므로 누락 수를 함께 보고한다. 평가끼리 라벨 버전과 전체 정답 목록(`reference_sha256`), 실제 비교 목록(`paired_sha256`)이 같은지 확인한다

### 7-3. 결과 해석
- `by_device`는 휴대폰과 녹음장치를 나눈다. `by_device_and_noise`는 장치 안에서 `typeInfo[].category` 조합별로 나눈다. 여러 종류의 소음이 한 녹음에 함께 있으면 그 조합에 한 번만 센다. `recording_speakers`는 녹음별 화자 수의 합이다. 같은 사람이라도 녹음이 다르면 다시 센다
- 두 조건 각각 [정규화 기준](seamone_research/cer.py)에 따라 공백과 문장 부호를 뺀 뒤 삽입, 삭제, 치환 횟수의 합을 공통 발화의 정답 글자 수 합으로 나눈다. `delta_pp`는 소음 혼합 CER에서 음성 위주 CER을 뺀 퍼센트포인트다. 위 예시에서는 정답 네 글자 중 한 글자가 빠져 0%에서 25%로 25%p 높아진다
- `delta_se_pp`는 같은 녹음의 발화를 묶어 계산한 차이의 표준오차다. 녹음이 하나면 `null`이다. 녹음 사이에 같은 사람이 반복해서 나온 경우의 상관은 반영하지 않는다

## 8. 지역별 표준어와 방언 발화 비교
[AI Hub의 제주도 방언 발화 명세](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=121&topMenu=100)와 [ThakiCloud의 방언형·표준형 평가](https://huggingface.co/ThakiCloud/Thaki-ASR-KO-Dialects-v1/blob/ec32ba9a07f327103486f6ef02fe6fc33ceab94f/MODEL_CARD.ko.md#12-방언형-발화와-표준형-발화)를 참고했다. 같은 지역의 발화라도 방언 표현을 썼는지에 따라 두 집단으로 나눈다. [채점기](seamone_research/bench_dialect.py)는 시험용 라벨과 저장한 전사를 읽는다. 오디오나 모델 가중치는 필요 없다.

### 8-1. 시험 라벨과 모델별 전사 준비
- AI Hub의 한국어 방언 발화 자료 번호는 [강원도(118)](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=118&topMenu=100), [경상도(119)](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=119&topMenu=100), [전라도(120)](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=120&topMenu=100), [제주도(121)](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=121&topMenu=100), [충청도(122)](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=data&currMenu=115&dataSetSn=122&topMenu=100)다. 한 폴더에는 한 지역과 한 녹음 장치의 시험 라벨만 둔다. 원본 녹음과 화자가 학습용 자료에 겹치지 않는지 먼저 확인한다
- `--labels` 뒤에 자료 번호, 녹음 장치, JSON 파일 또는 폴더의 절대경로를 적는다. 지역이나 장치가 여럿이면 이 옵션을 반복한다. 녹음 장치는 별도 기록으로 확인한 값만 적고 모르면 `미상`으로 둔다. 전사를 실행한 기기와 모델 버전, 양자화 조건은 `--prediction`에 넣는 모델 이름에서 구분한다
- [라벨 대조](seamone_research/dialect_labels.py)에는 녹음의 `id`, `speaker[].id`와 `utterance` 배열이 필요하다. 모델마다 UTF-8 JSONL 파일을 하나 만들고 발화마다 한 줄씩 쓴다. 모델이 음성을 전사한 뒤 녹음의 `id`를 `recording_id`에, 발화의 `id`, `speaker_id`, `start`, `end`, `dialect_form`을 같은 이름의 필드에 옮긴다. 시각은 초 단위 숫자다. `pred_text`에 전사문을 쓴다
- 아래 예시는 제주도 자료의 방언과 표준어 대응쌍을 이용해 만든 가상 발화다. 실제로 말한 `집드레`를 모델이 `집으로`로 바꿔 적었다면 세 글자 중 두 글자를 틀린 것으로 센다

```jsonl
{"recording_id":"시험가","id":"발화1","speaker_id":"1","start":0.25,"end":1.5,"dialect_form":"집드레","pred_text":"집으로"}
```

```sh
uv run --directory model_eval --no-sync python -m seamone_research.bench_dialect \
  --labels 121 미상 "$JEJU_LABELS" \
  --prediction "$MODEL_A" "$PREDICTION_A" --prediction "$MODEL_B" "$PREDICTION_B"
```

### 8-2. 발화를 분류하고 비교하는 방법
- `eojeolList`의 어절이 발화 원문 전체와 일치하고 각 어절의 `isDialect`가 명시돼야 한다. 방언으로 표시한 어절이 하나라도 있으면 `dialectal`, 모두 거짓이면 `standard`로 센다. 어절 목록이 잘렸거나 표지가 빠진 발화, 방언 표시가 없는데 표준어 대응문과 내용이 다른 발화, 중괄호로 비언어 소리를 표시한 발화는 `unclassified`에만 센다
- 모든 모델이 공통으로 전사를 제출한 발화(`compared`)에서만 [글자 오류율](seamone_research/cer.py)을 구한다. 정답은 `dialect_form`이다. 발화별 삽입, 삭제, 치환 횟수의 합을 정답 글자 수의 합으로 나눈다. 빈 문자열을 제출하면 전부 삭제한 것으로 센다. 제출하지 않은 행은 모델별 `missing`에 세고 해당 발화는 공통 비교에서 한 번만 제외한다(`excluded`). 비교할 발화가 없으면 `scores`는 `null`이다
- 정규화한 `standard_form`이 원문과 다른 발화 수(`distinct_standard_forms`)와 그중 전사 전체가 표준어 대응문과 일치한 횟수(`matches_standard_form`)를 함께 표시한다. 방언을 표준어로 바꿔 적은 일부 사례만 잡는다
- `recording_speakers`는 같은 녹음 안에서 구분한 화자 수를 합한 값이다. `shared_recording_speakers`는 같은 녹음에서 두 집단에 모두 비교 가능한 발화가 있는 화자 수를 합한 값이다. 다른 녹음에서 같은 화자 번호를 써도 별개로 센다. 두 집단은 문장과 화자 구성이 다를 수 있어 오류율 차이만으로 발음의 영향을 단정할 수 없다
- 모델 결과를 다른 실행과 비교하기 전에 전체 라벨 목록의 해시(`reference_sha256`)와 공통 비교 목록의 해시(`compared_sha256`)를 대조한다. 해시는 녹음과 발화의 식별 정보, 지역, 장치, 시각, 원문과 표준어 대응문, 최종 분류와 채점 가능한 방언 어절의 대응 정보를 기준으로 계산한다. 출력에는 개별 화자 번호와 전사문을 싣지 않는다

### 8-3. 문장 일부만 표준어로 바뀐 경우
[방언 어절 대조](seamone_research/dialect_words.py)는 `scores` 안의 `dialect_words`에 방언 표지가 있는 어절을 한 번씩 센다. 예를 들어 원문이 ‘오늘 집드레 가’이고 표준어 대응문이 ‘오늘 집으로 가’라고 하자. 전사가 ‘오늘 집으로 가요’이면 문장 전체 일치는 0건이고 ‘집드레’를 ‘집으로’로 적은 어절은 1건이다. 글자 오류율은 원문 여섯 글자에 치환 두 건과 삽입 한 건이 발생해 50%다.

- 공백으로 나눈 어절을 하나씩 정규화한다. 방언 어절에 원문과 다른 표준어 한 어절(`eojeolList[].standard`)이 명시돼야 한다. 원문과 어절 목록의 경계가 맞지 않거나, 표준어 대응문이 있을 때 원문과 어절 수 또는 해당 위치의 표준어가 맞지 않으면 비교할 수 없는 표지를 `unavailable`에 센다
- 어절 하나의 삽입, 삭제, 치환에 각각 비용 1을 준다. 전체 비용이 최소인 모든 정렬에서 그 방언 어절이 전사의 같은 위치와 이어질 때만 원문 유지(`spoken`), 표준어로 치환(`standard`), 다른 표현(`other`)을 구분한다. 모든 정렬에서 사라진 어절은 `deleted`에 센다
- ‘오늘 집으로 집으로 가’처럼 어느 위치에 대응하는지 갈리거나 삭제와 치환이 모두 가능하면 `ambiguous`에 센다. 전사의 띄어쓰기에 따라 어절 판정은 달라질 수 있다. 어절 판정을 보류해도 원문 기준 글자 오류율은 계산한다

## 9. 한국어 발화 구간에서 언어 설정과 발화 감지 비교
[구간별 전사 명령](../crates/seamone-runtime/examples/benchmark/regions.rs)과 [채점기](seamone_research/bench_vad.py)로 같은 녹음에서 네 조건을 비교한다. 언어를 자동으로 감지하거나 한국어로 지정하고, 각각에 대해 발화 감지기(Silero VAD)를 끄고 켠다. 말이 없을 때 잘못 나온 글과 실제 발화에서 빠진 말을 따로 세야 한쪽의 개선이 다른 쪽의 손실을 가리지 않는다.

### 9-1. 시험 녹음과 정답 준비
- 공개 시험용 16 kHz mono PCM16 WAV 한 개를 고르고 사람이 먼저 듣고 구간을 표시한다. 자동 전사 또는 Silero가 선택한 범위로 정답을 만들면 놓친 말이 평가에서 사라진다
- UTF-8 JSON 객체 하나에 WAV 파일 전체 바이트의 SHA-256 소문자 16진수(`wav_sha256`)와 구간 목록(`regions`)을 쓴다. macOS에서는 `shasum -a 256 "$AUDIO"`의 첫 번째 값이 해시다
- `start`와 `end`는 0부터 세는 정수 샘플 위치다. 시작은 포함하고 끝은 제외한다. 순서대로 겹치지 않게 쓰고, 겹말이나 판단이 어려운 부분은 비워 둔다. 비워 둔 시간은 채점에서 빠진다
- 한국어 발화는 `speech`, 짧은 대답이나 맞장구는 `short_speech`로 적고 `ref`에 들은 그대로 쓴다. 짧은 말의 분류 기준은 시험 전에 정해 같은 파일을 쓴다. 무음(`silence`), 말이 없는 소음(`noise`), 가사와 말이 없는 음악(`music`)은 `ref`에 빈 문자열을 쓴다

예를 들어 처음 1초가 무음이고 다음 1초에 ‘네’라고 대답하는 녹음이면 `regions`는 다음과 같다.

```json
[
  {"start": 0, "end": 16000, "kind": "silence", "ref": ""},
  {"start": 16000, "end": 32000, "kind": "short_speech", "ref": "네"}
]
```

### 9-2. 로컬에서 비교하기
[Silero와 Whisper 파일 준비](../README.md#말-감지와-화자-비교)를 확인하고 `make -C model_eval install`로 채점 환경을 준비한다. 저장소 맨 위에서 실행하며 경로는 절대경로를 쓴다.

```sh
make -s -C crates/seamone-asr bench-asr-regions ENGINE=fake \
  VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS"
make -s -C crates/seamone-asr bench-asr-regions ENGINE=whisper-small THREADS=4 \
  MODEL="$MODEL" VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS"
```

- `VAD`는 Silero v5.1.2 ONNX 파일, `AUDIO`는 WAV, `LABELS`는 정답 JSON, `MODEL`은 Whisper small의 `ggml-small.bin`이다. 첫 명령은 실제 Silero와 모의 전사기(`is_mock=true`)를 사용한다. 모의 전사의 오류율과 무음 출력 수는 모델 성적으로 쓰지 않는다
- Rust는 WAV 해시와 구간을 대조한다. 전체 녹음에서 Silero를 한 번 실행하고, 각 기준 구간 전체(`full`)와 그 안에서 감지기가 고른 부분(`detected`)을 전사한다. 감지기가 나눈 조각은 따로 전사하고 결과를 시간순으로 합친다. 각 호출에서 언어 자동 감지(`auto`)와 한국어 지정(`ko`)을 비교한다. 감지 결과가 비면 그 조건에서는 전사기를 호출하지 않는다
- [Make 명령](../crates/seamone-asr/Makefile)은 중간 전사를 파이프로 채점기에 넘긴다. 채점기는 정답 파일의 해시와 구간별 위치, 네 전사의 존재를 대조하고 원문과 전사를 뺀 JSON을 출력한다. 녹음과 정답은 Git 밖에 둔다

### 9-3. 해석할 때 구별할 값
- `coverage.speech`는 짧은 말을 포함한 전체 발화다. `coverage.short_speech`는 그중 짧은 발화다. 각 집단에서 `regions`는 구간 수, `input_samples`와 `selected_samples`는 원래 샘플 수와 남은 샘플 수, `dropped`는 감지 후 한 샘플도 남지 않은 구간 수다
- `selected_samples`는 Silero가 남긴 길이다. [Whisper 입력 검사](../crates/seamone-asr/src/whisper.rs)는 각 조각이 [멜 스펙트로그램 10프레임](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/src/whisper.cpp#L6838-L6849)에 못 미치면 빈 전사를 반환한다. 16 kHz에서 한 조각이 1,640샘플보다 짧으면 이 경우에 해당한다. 따라서 말이 조금 남아 있어도 아무 글자도 얻지 못한 발화는 `missing`에만 들어가고 `dropped`에서는 빠진다
- `scores`에서 [내용 정규화](seamone_research/cer.py) 후 글자가 없으면 발화 전체가 빠진 것으로 센다(`missing`). 실제 발화에서 이 수와 `dropped`의 차이는 입력이 남았는데 전사 내용은 없는 구간 수다. 글자 오류율(`cer`)은 발화별 오류 수의 합을 정답 글자 수의 합으로 나눈다. 정답이 없는 집단의 오류율은 `null`이다
- `false_outputs`는 말이 없는 구간에서 정규화 뒤에도 글자가 남은 횟수다. 구간 종류별 분모는 `coverage`의 각 `regions`다. 발화 앞뒤 여유 구간으로 남긴 무음도 전사기에 들어갈 수 있다
- `change`는 같은 언어 설정에서 감지기를 켰을 때 새로 비거나(`newly_missing`) 다시 글자가 나온 발화(`recovered`), 글자가 사라지거나(`prevented_false`) 새로 나온 비발화 구간(`new_false`)의 수다. 글자가 돌아와도 정답인지 여부는 별도로 확인한다
- 사람이 지정한 경계에서 전사 입력을 자른다. 연속 회의에서의 경계 오류와 처리 속도는 이 점수로 알 수 없다. 같은 음량도 앞선 소리에 따라 결과가 달라질 수 있으므로 발화 앞뒤를 포함한 녹음을 조건마다 유지한다

## 10. 한 마이크로 녹음한 겹말에서 빠진 전사 찾기
[겹말 채점기](seamone_research/bench_overlap.py)는 같은 시각에 여러 사람이 말한 정답을 받는다. [시간 계산](seamone_research/overlap_timeline.py)은 원본 녹음의 시계와 각 화자에게 남은 전사 길이를 구분한다. 한 사람이 대답하는 동안 다른 사람의 전사만 남아도 녹음 전체로 보면 빈 시간이 없을 수 있다.

### 10-1. 정답과 전사 준비
- 평가용 16 kHz mono WAV 한 건을 고른다. 같은 녹음에서 사람이 확인한 모든 발화를 화자별로 표시한다. 정답이 없는 시각은 무음으로 집계하므로 일부 구간만 라벨링한 녹음은 쓰지 않는다
- 정답과 전사를 각각 UTF-8 JSON 객체 하나로 만든다. 양쪽에 WAV 전체 바이트의 SHA-256 소문자 16진수(`wav_sha256`), `sample_rate_hz` 16000, 전체 샘플 수(`input_samples`), 발화 배열(`turns`)을 넣는다. 전사에는 실제 모델 출력이면 `"is_mock": false`, 결과를 미리 구성한 시험이면 `"is_mock": true`도 넣는다
- `speaker`는 해당 녹음에서만 쓰는 양의 정수다. 두 파일의 같은 번호가 같은 사람을 가리키도록 미리 대응시킨다. 자동 분리한 화자의 순서나 전사 문장으로 대응을 추측하지 않는다. 확인할 수 없는 전사는 `null`로 표시한다. 글자가 없는 줄에도 정답에 없는 번호를 쓰면 채점을 중단한다
- `start`와 `end`는 녹음 시작부터 센 정수 샘플 번호다. 시작은 포함하고 끝은 제외한다. 같은 사람의 정답끼리는 겹칠 수 없다. 모델이 발화 일부를 놓쳤으면 출력한 줄만 넣고 전사가 전혀 없으면 빈 배열을 넣는다

[검수 화면의 두 화자 예시](../project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md#4-2-화자-정보가-있는-파일의-설계)에서 정답의 `turns`는 아래와 같다.

```json
[
  {"speaker": 1, "start": 192000, "end": 220800, "ref": "다음 회의는 금요일입니다."},
  {"speaker": 2, "start": 198400, "end": 225600, "ref": "잠깐만요, 목요일이요."}
]
```

첫 사람의 말만 전사됐다고 가정한 시험에서 전사의 `turns`는 아래와 같다.

```json
[
  {"speaker": 1, "start": 192000, "end": 220800, "text": "다음 회의는 금요일입니다."}
]
```

### 10-2. 실행과 결과 해석
저장소 루트에서 `LABELS`와 `PREDICTIONS`에 두 파일의 절대경로를 지정한다. 이 형식은 평가용으로만 쓰며 앱의 내보내기 파일과 학습 대기열은 읽지 않는다.

```sh
cd model_eval
uv run python -m seamone_research.bench_overlap --labels "$LABELS" < "$PREDICTIONS"
```

위 예시에서 두 사람이 말한 12.0초부터 14.1초까지 녹음에 남은 발화 시간은 2.1초다. 전사가 한 줄도 없는 시간은 마지막 0.3초다. 두 번째 사람은 그 전 1.4초 동안에도 말했으므로 이 사람에게 빠진 전사는 총 1.7초다.

- 결과의 시간은 샘플 수다. 16,000으로 나누면 초가 된다. `timeline`의 `speech_samples`는 한 명 이상, `overlap_samples`는 두 명 이상이 말한 시간이다. 세 사람이 겹쳐도 같은 시각은 한 번만 센다. `uncovered_speech_samples`는 전사 없는 발화, `text_in_silence_samples`는 발화 밖에 나온 전사, `unassigned_samples`는 화자를 모르는 전사가 있는 시간이다
- `speakers`는 화자별로 단독 발화(`solo`)와 겹말(`overlap`)을 나눈다. 각 구간에서 본인의 전사 줄이 있으면 `matched_samples`, 본인의 줄이 없고 화자 미확정 줄이 있으면 `unresolved_samples`, 둘 다 없으면 `missing_samples`에 센다. 세 값의 합이 그 사람이 말한 시간이다. [내용 정규화](seamone_research/cer.py) 뒤 빈 줄은 전사로 세지 않는다
- `stacked_samples`는 같은 화자 번호의 전사 줄이 둘 이상 있는 시간이다. 내용이 같다는 뜻은 아니다. `outside_samples`는 해당 화자의 정답 시간 밖에 그 번호로 전사한 시간이다. 이 두 값은 서로 겹칠 수 있다
- `content`는 각 화자의 글을 시작과 끝 시각 순으로, 둘 다 같으면 입력 순으로 이어 붙여 구한 전체 글자 오류 수와 정답 글자 수, 글자 오류율(CER)이다. 시간에 맞는 줄이 있어도 글자가 틀릴 수 있다. 화자 미확정 글이 하나라도 있으면 사람별로 배분할 근거가 없어 모두 `null`로 둔다
- 채점기는 두 파일에 적힌 녹음 해시와 길이를 대조한다. WAV 자체는 열지 않는다. 결과에는 모의 여부와 정답 파일 및 전사 입력의 SHA-256을 남기며 전사 문장을 넣지 않는다. 이 값으로 정답 출처나 화자 번호의 대응까지 보증하지는 않는다

## 11. 긴 녹음에서 전사 구간을 이을 때 빠지거나 반복된 글 찾기
[녹음 읽기](../crates/seamone-asr/src/recording.rs)는 감지된 말소리 구간의 시작부터 최대 60초씩 읽는다. 8초에 시작한 구간이 충분히 길면 첫 경계는 원본의 68초다. [경계 채점기](seamone_research/bench_boundaries.py)는 실제 전사기에 넣은 두 구간이 맞닿은 시각을 기준으로 삼는다. 사용자가 보는 전사 줄이 바뀌는 곳과 다를 수 있다.

### 11-1. 입력 준비
- [WAV에서 바로 측정](#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)하려면 16 kHz mono PCM16 WAV 한 건과 UTF-8 정답 JSON 한 개를 준비한다. 이미 전사한 결과를 채점할 때는 전사 JSON도 준비한다
- 각 JSON에 원본 WAV 전체의 SHA-256 소문자 16진수(`wav_sha256`), `sample_rate_hz` 16000, 원본 전체 샘플 수(`input_samples`)를 넣는다. 모든 `start`와 `end`는 **원본에서** 센 정수 샘플 위치다. 시작은 포함하고 끝은 제외한다
- 정답 파일에는 사람이 확인한 발화 배열 `utterances`를 넣는다. 평가할 발화와 앞뒤 발화를 모두 표시한다. 정답 문장을 전사 구간 경계에서 미리 자르지 않는다. 짧은 대답과 맞장구를 따로 보려면 [발화 구간 비교](#9-1-시험-녹음과-정답-준비)와 같은 기준으로 해당 정답에만 `"kind": "short_speech"`를 넣는다. 생략하면 `speech`다. 전사 줄에는 종류를 넣지 않는다
- 사람이 말하지 않았다고 확인한 구간은 같은 정답 파일의 [선택 항목 `non_speech`](#11-8-정답-발화-밖에-나온-글)으로 표시한다. 확인하지 않은 시간은 비워 둔다
- 전사 파일에는 `is_mock`과 `chunks`를 넣는다. 모델이 출력한 전사면 `false`, 미리 만든 비교용 전사면 `true`다. `chunks`에 실제로 전사한 입력 범위를 겹치지 않게 시각순으로 적고, 각 호출에서 받은 전사 줄을 `segments`에 넣는다. 전사가 없으면 해당 호출을 남기고 `segments`를 빈 배열로 둔다. 입력과 출력의 시각을 모르는 앱 TXT에서는 이 값을 추측하지 않는다
- Rust에서 평가 자료를 만들 때는 [읽기 요청에 쓰는 원본 범위](../crates/seamone-asr/src/recording.rs#L26)를 그대로 기록한다. 전사 줄에 호출 시작부터 센 밀리초가 있으면 16을 곱한 값에 해당 입력의 시작 샘플을 더한다. [입력 길이는 밀리초로 올림](../crates/seamone-asr/src/lib.rs#L127)하므로 끝은 실제 마지막 샘플의 다음 위치까지만 쓴다. 이미 원본 시각으로 바꾼 줄에는 시작 위치를 다시 더하지 않는다

예를 들어 62초 녹음의 59초부터 61초까지 말한 정답은 다음과 같다. 아래 배열은 정답 파일의 `utterances` 값이다.

```json
[
  {"start": 944000, "end": 976000, "ref": "회의는 금요일"}
]
```

60초 경계에서 ‘는’이 두 번 나온 모의 전사의 `chunks` 값은 아래와 같다.

```json
[
  {"start": 0, "end": 960000,
   "segments": [{"start": 944000, "end": 960000, "text": "회의는"}]},
  {"start": 960000, "end": 992000,
   "segments": [{"start": 960000, "end": 976000, "text": "는 금요일"}]}
]
```

### 11-2. 실행과 해석
저장소 루트에서 `LABELS`와 `PREDICTIONS`에 두 파일의 절대경로를 지정한다.

```sh
cd model_eval
uv run python -m seamone_research.bench_boundaries --labels "$LABELS" < "$PREDICTIONS"
```

- 결과의 `input_ranges`에서 전사기에 실제로 넣은 각 구간의 시작과 끝, 정규화 후 글이 남은 줄 수(`nonempty_segments`)를 확인한다. 줄 수가 0인 구간은 전사기에 넣었지만 읽을 글이 없는 경우다. 발화 감지기가 거른 구간은 목록에 없다
- 결과의 `boundaries`에서 `sample`을 16,000으로 나누면 녹음에서 다시 들을 시각이 나온다. 선택한 전체 길이는 `selected_samples`에, 앞뒤 입력이 떨어져 있는 횟수는 `gaps`에 남긴다. 떨어진 구간은 발화 감지로 생략된 부분일 수 있어 전사를 이은 경계로 세지 않는다
- 위 예시는 두 줄의 시간을 합치면 빈 곳이나 중첩이 없다. [글자 정규화](seamone_research/cer.py) 뒤 정답 여섯 글자에 오류가 한 글자다. ‘회의’와 ‘금요일’로 전사해 ‘는’을 빼도 글자 오류율은 1/6이다. 두 경우는 아래의 `kind`로 구별한다
- `exact`는 경계 양쪽의 전사를 이으면 정답과 같은 경우다. 정답 자체가 ‘네, 네’라면 양쪽에서 ‘네’가 한 번씩 나와도 그대로 인정한다. `empty`는 해당 발화에 글이 전혀 없는 경우다
- `omission_candidate`는 양쪽 글이 정답의 앞뒤와 맞고 그 사이 글만 빠진 경우다. `repeat_candidate`는 앞의 끝과 뒤의 시작에서 같은 글이 반복됐고 그 부분을 한 번만 읽으면 정답이 되는 경우다. 그 외 오인은 `other_error`로 둔다. 두 후보는 전사를 다시 들을 위치를 알려 준다. 경계가 오류의 원인이라고 단정하거나 글을 자동으로 고치지 않는다
- 채점할 발화와 시간이 겹치는 전사 줄을 시작 시각순으로 잇는다. 시작 시각이 같으면 전사기가 내놓은 순서를 따른다. 한 발화 안에서 전사 줄이 겹치거나 앞뒤 여백까지 늘어나도 글을 모두 센다. 예를 들어 같은 시각에 ‘회의는’이 두 번 나오면 세 글자가 더 들어간 오류다. 발화와 전혀 겹치지 않는 줄은 이 점수에 넣지 않는다
- `unscored`에는 경계를 가로지르는 정답이 없거나(`no_reference`), 다른 정답과 시간이 겹치거나(`overlapping_references`), 발화가 두 입력 안에 다 들어오지 않거나(`outside_pair`), 전사 한 줄이 앞뒤의 다른 발화에도 걸친 경우(`ambiguous_segments`)를 구분해 센다. 화자별 정답이 있는 겹말은 [화자별 평가](#10-한-마이크로-녹음한-겹말에서-빠진-전사-찾기)에서 확인한다
- `scored.cer`는 채점한 경계 발화에서 오류 수의 합을 정답 글자 수의 합으로 나눈 값이다. 채점한 발화가 없으면 `null`이다. 전체 회의의 오류율과 다르며, 비교할 때는 녹음과 정답의 해시, 경계의 위치와 제외한 발화도 함께 확인한다. 결과에는 정답과 전사 원문을 남기지 않는다

### 11-3. WAV를 나눠 읽으며 전사와 채점을 함께 실행하기
[평가용 Rust 예제](../crates/seamone-runtime/examples/benchmark/boundaries.rs)와 [Make 명령](../crates/seamone-asr/Makefile)은 한국어 힌트와 CPU를 사용한다. 저장소 루트에서 `make -C model_eval install`로 평가 환경을 준비한다. `AUDIO`와 `LABELS`에 평가용 WAV와 정답 JSON의 절대경로를 지정한다. 실제 모델 사용 시 `MODEL`에는 [Whisper small](../README.md#3-2-offline-whisper-small), `VAD`에는 [Silero v5.1.2](../README.md#말-감지와-화자-비교) 파일의 절대경로를 지정한다.

```sh
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries \
  ENGINE=fake MODEL="" VAD="" AUDIO="$AUDIO" LABELS="$LABELS"
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries \
  ENGINE=whisper-small THREADS=4 MODEL="$MODEL" VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS"
```

- 첫 명령은 구간과 시각을 확인하는 모의 전사다. 매 입력에서 1초마다 ‘조각 1’, ‘조각 2’처럼 출력하므로 실제 모델 성적에 포함하지 않는다. 예를 들어 62초 WAV에서 59초부터 61초까지의 시험용 정답을 ‘조각 60 조각 1’로 두면 60초 경계에서 일치한다. 같은 정답 가운데 ‘검증’을 넣으면 두 글자가 빠진 후보로 표시된다
- 두 번째 명령은 지정한 파일로 전사한다. 두 명령 모두 `VAD=""`이면 녹음 전체를 순서대로 읽는다. 감지 조건을 비교할 때는 전사기와 WAV, 정답을 고정하고 `VAD`만 바꾼다. 감지한 발화의 시작점에 따라 경계가 달라지므로 한쪽에서만 채점한 발화가 있는지 확인한다
- [발화 감지기](../crates/seamone-asr/src/speech.rs)는 앞뒤 문맥을 포함해 한 번에 최대 22초를 읽는다. 선택된 각 구간에서 [전사기](../crates/seamone-asr/src/recording.rs)가 요청한 최대 60초의 입력과 해당 출력을 함께 기록한다. 마지막 입력이 1밀리초보다 짧아도 전사 끝은 원본을 넘지 않는다. 감지기가 음성 전체를 거르면 `chunks`가 0이고 `scored.cer`는 `null`이다
- 작은 소리를 키워 한 번 더 감지하려면 [두 번 모두 20초씩 처리하는 `bench-asr-boundaries-union`](#11-12-작은-소리를-키워-찾은-구간까지-원본으로-전사하기)이나 [두 번째만 8초씩 처리하는 `bench-asr-boundaries-union-8s`](#11-13-두-번째-발화-감지를-8초마다-다시-시작하기)를 쓴다. 두 명령 모두 `VAD`에 Silero 파일을 지정해야 한다
- 정답 파일은 Python 채점기에서만 읽는다. Rust 예제가 내는 중간 JSON에는 전사 원문이 있으므로 Make 명령이 파이프로 채점기에 넘긴다. 최종 결과는 원문 없이 구간별 판정과 실행 조건, WAV와 정답 및 전사 JSON의 해시를 담는다. 평가용 입력과 결과는 Git 밖에 보관한다
- 원본 PCM은 구간별로 읽고 전사 결과와 구간 목록은 메모리에 모은다. 앱의 저장 한도, 보관함 재열기, 실제 재생 위치는 별도로 검증한다

### 11-4. 짧은 대답이 어느 단계에서 빠졌는지 확인하기
[발화별 집계](seamone_research/bench_boundaries.py)와 [입력 및 출력 대조 시험](tests/test_bench_boundaries.py)에서 쓰는 기준이다. 정답 발화가 입력 경계를 가로지르지 않아도 `coverage.utterances`에 시작 시각순으로 한 번씩 나온다. 감지기가 한 발화를 통째로 건너뛰면 그 자리에 비교할 전사 경계가 없으므로 `boundaries`만 봐서는 찾을 수 없다.

예를 들어 18초의 ‘예’를 아래처럼 정답에 넣는다. [감지 전후 비교](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)는 같은 정답 시각에 걸린 두 실행의 결과를 대조한다.

```json
{"start": 288000, "end": 299093, "kind": "short_speech", "ref": "예"}
```

- `selected_samples`는 실제로 전사기에 넣은 구간과 이 정답이 겹친 샘플 수다. 위 발화가 통째로 들어가면 11,093이다. 여러 입력으로 나뉘면 겹친 길이를 합한다
- `no_input`은 한 샘플도 선택되지 않은 경우다. `no_text`는 일부라도 선택됐지만 이 시간과 겹친 전사 줄에 정규화 후 글이 남지 않은 경우다. 같은 입력의 다른 시각에 글이 있어도 이 발화의 글로 세지 않는다. 디코더 호출 전후를 나누려면 [발화별 입력 비교](#11-11-짧은-대답이-디코더까지-전달됐는지-확인하기)를 본다
- `ambiguous_text`는 글이 있으나 정답끼리 시간이 겹치거나 한 줄이 다른 정답에도 걸린 경우다. `text_overlap`은 이런 모호함 없이 글이 시간상 겹친 경우다. 두 값 모두 글자가 맞았는지, 어떤 화자가 말했는지는 알려 주지 않는다
- `coverage.speech`는 모든 정답, `coverage.short_speech`는 미리 짧은 말로 표시한 정답만 센다. `references`는 발화 수, `counts`는 위 상태별 횟수다. `partial_input`은 일부만 전사기에 들어간 발화 수로 이미 상태별 횟수에 포함된다
- 각 집단의 `input_samples`와 `selected_samples`는 발화별 길이를 합한다. 두 사람이 겹쳐 말한 시간은 각 발화에 한 번씩 들어간다. 녹음 전체에서 전사기에 넣은 길이는 보고서 최상위 `selected_samples`를 쓴다. 발화가 일부 남은 경우 파일에 딸린 무음만 남았을 수도 있으므로 원본을 다시 듣는다

### 11-5. 같은 녹음에서 발화 감지를 켰을 때 달라진 점
[두 보고서를 대조하는 도구](seamone_research/compare_boundaries.py)와 [비교 시험](tests/test_compare_boundaries.py)은 녹음을 자르는 위치가 달라져도 같은 정답 발화를 기준으로 삼는다. 예를 들어 감지를 켜고 나서 ‘예’가 빠지고 ‘그래’가 새로 나타나면 글이 없는 발화 수는 그대로다. 두 발화의 원본 시각을 따로 대조해야 바뀐 위치를 찾을 수 있다.

[WAV 측정](#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)에서 감지를 끈 결과를 `FULL`, 켠 결과를 `DETECTED`에 저장한다. 두 변수에 서로 다른 출력 파일의 절대경로를 지정한다. 아래 명령은 저장소 루트에서 모의 전사기와 실제 발화 감지기를 쓴다. 같은 조건의 두 보고서가 이미 있으면 마지막 명령만 실행한다.

```sh
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries \
  ENGINE=fake THREADS=1 MODEL="" VAD="" AUDIO="$AUDIO" LABELS="$LABELS" > "$FULL"
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries \
  ENGINE=fake THREADS=1 MODEL="" VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS" > "$DETECTED"
uv run --no-sync --directory model_eval \
  python -m seamone_research.compare_boundaries --full "$FULL" --detected "$DETECTED"
```

- 실제 Whisper를 비교하려면 두 명령 모두 `ENGINE=whisper-small THREADS=4 MODEL="$MODEL"`로 바꾼다. 같은 WAV와 정답의 해시, 언어와 정규화, 전사기, 모의 여부, 가중치, backend, 장치, OS, 아키텍처와 스레드 수가 일치해야 한다. 원본 전체가 들어간 기준 실행과 감지기를 켠 실행을 이 순서로 지정한다. 원문이 없는 보고서의 기록을 대조하므로 가중치나 녹음 파일 자체를 다시 확인하지는 않는다
- 비교 도구는 입력 시각과 발화별 샘플 수, 글 유무와 집계를 대조한다. [전사 줄의 시각](#11-9-전사-줄의-시각을-입력에-맞출-때-잘린-부분)이 있으면 각 줄을 원본 녹음의 시간축으로 옮긴다. 유일한 전사 줄이 둘째 발화에만 걸리는데 첫 발화에 글이 있다고 기록한 보고서는 거절한다. 발화 밖에 나온 줄도 같은 시각에 기록된 횟수까지 대조한다
- 예를 들어 ‘네’와 ‘맞아요’가 시간상 떨어져 있고 전사 두 줄 중 한 줄은 문장부호뿐이라면, 남은 한 줄로 두 대답을 따로 채점할 수 없다. 한 줄이 두 대답에 걸쳤다면 두 발화 모두 어느 쪽 글인지 모호하다고 표시해야 한다. 비교 도구는 각 입력에 남은 줄 수와 시각으로 모든 발화의 판정을 동시에 설명할 수 있는지 확인한다
- 시각 기록이 없는 옛 보고서에서는 입력 구간과 줄 수로만 대조한다. 시각이 있어도 원문을 저장하지 않아 어느 줄이 문장부호뿐이었는지 항상 가려낼 수는 없다. 여러 조합이 가능하면 한 가지를 골라 글자 오류율을 다시 계산하지 않는다
- `input_samples`와 `selected_samples`를 각각 16,000으로 나누면 감지를 끄고 켰을 때 전사기에 넣은 초가 나온다. `skipped_seconds`는 건너뛴 음성의 길이다. [실제 처리 시간의 차이](#11-6-발화-감지와-전사에-걸린-시간)는 `timing.processing_delta_secs`에서 확인한다
- `skipped_samples.inside_references`와 `outside_references`는 건너뛴 샘플을 정답 구간 안팎으로 나눈다. 겹친 시간은 한 번만 센다. 정답 안에 무음이 있을 수 있고 정답 밖에도 표시하지 않은 말이 있을 수 있다
- `speech`는 전체, `short_speech`는 짧은 대답이다. `dropped_inputs`와 `partial_inputs`는 각각 입력이 통째로 빠진 발화 수와 일부만 들어간 발화 수다. 이 발화들은 아래의 `changes`에도 포함되므로 두 집계를 더하지 않는다
- `utterances`의 각 행에는 원본 시각, 종류, 감지 후 입력 샘플 수, 전후 판정과 변화가 있다. 시간상 글이 걸리다가 사라진 경우를 입력이 통째로 빠진 `lost_no_input`과 입력이 남은 `lost_no_text`로 구분한다. 감지 후에만 글이 걸리면 `gained`, 양쪽 모두 글이 걸리면 `both_overlap`, 양쪽 모두 없으면 `both_empty`다. 한쪽이라도 어느 발화의 글인지 모호하면 `ambiguous`로 따로 센다
- `both_overlap`은 두 실행에서 글이 있었다는 뜻이다. 글자가 빠졌는지는 [같은 정답 발화로 계산한 글자 오류](#11-7-같은-정답으로-발화별-글자-누락-비교)에서 확인한다. 각 실행의 `scored.cer`는 입력 경계에 걸린 발화만 채점하므로 구간을 자르는 위치가 달라지면 두 값의 분모도 달라질 수 있다

### 11-6. 발화 감지와 전사에 걸린 시간
[긴 녹음 측정 코드](../crates/seamone-runtime/examples/benchmark/boundaries.rs)와 [단계별 시간 시험](../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)은 WAV 한 건을 처리하는 동안 발화 감지와 전사에 걸린 시간을 각각 잰다. [같은 녹음의 감지 전후 비교 명령](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)으로 두 결과를 함께 읽을 수 있다.

예를 들어 10초 녹음을 전부 전사하는 데 4초가 걸렸다고 하자. 발화 감지에 2초, 남은 음성 2초를 전사하는 데 3초가 걸리면 8초 분량을 건너뛰었어도 처리에는 5초가 든다. 이때 `skipped_seconds`는 8이고 `timing.processing_delta_secs`는 +1이다.

- `bench-asr-boundaries`는 조건마다 녹음 한 건을 한 번 처리한다. 각 단계에서 필요한 구간을 읽는 시간과 전사 줄을 모으는 시간을 포함한다. 모델 초기화, WAV 해시 계산, 보고서 출력과 정답 채점은 제외한다. 짧은 음성을 미리 읽고 준비 실행 뒤 세 번 재는 `bench-asr`의 중앙값과 구분한다
- 단일 보고서의 `timing.vad_ns`와 `timing.transcription_ns`는 각각 감지와 전사에 걸린 나노초다. 감지를 끄면 감지 시간이 0이다. 감지기가 녹음 전체를 거르면 감지 시간만 남고 전사 시간은 0이다. 전사기에 넣은 음성이 있으면 전사문이 비어도 전사 시간을 센다
- `timing.audio_secs`는 원본 길이, `timing.selected_secs`는 전사기에 넣은 길이, `timing.processing_secs`는 두 단계의 처리 시간을 합쳐 초로 바꾼 값이다. `timing.rtf`는 처리 시간을 원본 길이로 나눈 값이고 `timing.speed_x`는 그 역수다. 위 예에서 감지를 켠 쪽의 값은 각각 0.5와 2다
- 비교 결과의 `timing.full`은 감지를 끈 실행, `timing.detected`는 켠 실행이다. `timing.processing_delta_secs`는 켠 쪽의 총 처리 시간에서 끈 쪽을 뺀 값이다. 음수면 빨라졌고 양수면 느려졌다. 단계별 나노초와 입력 길이로 총 시간과 비율을 다시 계산해 저장된 값과 대조한다
- 한쪽 보고서에 시간 기록이 없으면 그쪽과 시간 차이는 `null`이다. 두 보고서 모두 시간 기록이 없으면 비교 결과에 `timing`이 없다. 어느 경우든 두 보고서의 발화별 입력과 글 유무는 비교한다
- `ENGINE=fake`는 계산과 구간을 확인할 때만 쓴다. 실제 성능은 같은 기기와 모델로 반복해서 재고, 건너뛴 발화와 글자 오류도 함께 확인한다

### 11-7. 같은 정답으로 발화별 글자 누락 비교
[감지 전후 비교 명령](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점), [글자 채점 코드](seamone_research/reference_scores.py), [입력 경계가 바뀌는 시험](tests/test_reference_scores.py)

예를 들어 두 사람이 차례로 “회의는 금요일”, “네”라고 말했다. 감지를 끄면 둘 다 맞고, 켜면 “회의 금요일”만 남는 경우를 보자. 첫 발화에는 글이 있지만 ‘는’이 빠졌다. 둘째 발화는 입력에서 통째로 빠졌다. 띄어쓰기를 제외한 정답 7자 중 2자가 빠졌으므로 `characters.speech.deletion_delta`는 +2이고 `cer_delta`는 2/7이다. 짧은 대답만 보면 1자 중 1자가 빠졌다.

- 각 실행에서 정답 발화와 시간이 겹치는 전사 줄을 시작 시각 순서로 이어 붙인다. 여러 입력에 걸쳐도 한 발화를 한 번만 채점한다. 시작 시각을 포함하고 끝 시각은 제외하므로 경계만 맞닿은 줄은 포함하지 않는다. [내용 채점 기준](seamone_research/cer.py)으로 정규화한 뒤 교체, 삭제, 삽입 횟수를 센다
- 단일 보고서의 `coverage.utterances[].characters`에는 정답과 전사의 글자 수, 편집 횟수 또는 채점하지 못한 이유를 남긴다. 원문은 남기지 않는다. 정답 구간이 겹치면 `overlapping_references`, 한 전사 줄이 여러 정답에 걸려 귀속이 모호하면 `ambiguous_text`다. 한쪽이라도 채점하지 못한 발화는 비교할 때 양쪽에서 뺀다
- 겹치지 않는 정답에서 전사 입력이 없거나(`no_input`) 입력은 있지만 글이 없으면(`no_text`) 정답 글자가 모두 삭제된 것으로 센다. 비교 결과의 `utterances[].characters`에서 발화별 삭제 수의 차이를 보고, 같은 행의 `full_status`와 `detected_status`에서 입력이 있었는지 확인한다
- `characters.speech`는 두 실행에서 함께 채점한 전체 발화, `characters.short_speech`는 그중 짧은 대답을 집계한다. 두 값을 더하지 않는다. `scored_references`는 채점한 발화 수, `reference_chars`는 그 정답의 총 글자 수다. `unscored`와 `unscored_chars`는 제외한 발화의 사유별 건수와 제외한 총 글자 수다
- 각 집계의 `full.cer`와 `detected.cer`는 교체, 삭제, 삽입 횟수의 합을 같은 `reference_chars`로 나눈 값이다. `deletion_delta`와 `cer_delta`는 각각 감지를 켠 값에서 끈 값을 뺀다. 양수면 삭제 또는 오류율이 늘었다. 공통 정답 글자 수가 0이면 두 오류율과 두 차이는 `null`이다
- [정답 구간과 겹치지 않는 전사 줄](#11-8-정답-발화-밖에-나온-글)은 따로 센다. 따라서 이 값은 회의 전체의 오류율로 해석할 수 없다. 삭제 횟수만으로 감지기가 어떤 소리를 잘랐는지도 알 수 없다. 원본 시각과 전사기에 남은 입력을 함께 확인한다
- 한쪽 보고서에만 글자 기록이 있으면 비교 결과의 `characters`는 `null`이고 양쪽 모두 없으면 필드가 없다. 두 경우 모두 기존의 시간과 구간 판정은 비교할 수 있다. 같은 실행에서 일부 발화에만 글자 기록이 있거나 글자 수와 편집 횟수가 맞지 않으면 비교를 중단한다

### 11-8. 정답 발화 밖에 나온 글
[전후 비교 명령](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점), [구간 분류 코드](seamone_research/outside_references.py), [경계와 누락 시험](tests/test_outside_references.py)

“네”를 정확히 받아써도 앞의 무음에 “감사합니다”가 나올 수 있다. 이때 발화의 글자 오류율은 0%다. 무음에 나온 1줄 5자는 `outside_references`에서 확인한다. 정답을 달지 않은 다른 시간에 나온 글은 실제 발화일 수 있으므로 구분해서 센다.

예를 들어 16 kHz 녹음에서 처음 2초가 무음이고 바로 다음에 “네”가 들렸다고 하자. 다음은 [긴 녹음 정답 파일](#11-1-입력-준비)에 WAV 해시, 샘플레이트와 원본 샘플 수와 함께 넣을 두 배열이다.

```json
{
  "utterances": [{"start": 32000, "end": 42000, "kind": "short_speech", "ref": "네"}],
  "non_speech": [{"start": 0, "end": 32000, "kind": "silence", "ref": ""}]
}
```

- `non_speech`에는 [구간별 평가](#9-1-시험-녹음과-정답-준비)에서 쓰는 무음(`silence`), 말이 없는 소음(`noise`), 말과 가사가 없는 음악(`music`)만 시각순으로 넣는다. `ref`는 빈 문자열이다. 발화나 다른 표시와 시간이 겹치면 채점을 중단한다. 발화 감지기가 거른 곳을 자동으로 무음이라고 표시하지 않는다
- 한 번의 실행에서 `outside_references.segments`는 정답 발화와 한 샘플도 겹치지 않는 전사 줄의 원본 시작과 끝, 분류(`kind`), [정규화](seamone_research/cer.py)한 글자 수(`characters`)를 남긴다. 정규화한 뒤 빈 줄은 제외한다. 같은 시각에 같은 글을 두 번 출력하면 두 줄로 센다. 발화에 일부 걸친 줄은 여기서 다시 세지 않는다
- 한 줄 전체가 같은 종류의 표시 안에 있으면 그 종류로 센다. 서로 다른 종류가 줄 전체를 빈틈없이 덮으면 `mixed`로 한 번 센다. 한 샘플이라도 표시가 없으면 `unverified`로 둔다. 예시에서 32,000에 끝난 줄은 무음이고 42,000부터 시작한 줄은 미확인이다
- 비교 결과의 `outside_references.labeled_samples`는 말이 없다고 표시한 전체 샘플 수다. `non_speech`를 생략하거나 빈 배열을 주면 0이고, 발화 밖에 나온 모든 줄은 미확인이다. 이때 말 없는 구간에서 모델이 얼마나 자주 글을 내는지는 알 수 없다
- `full`과 `detected`에서 각각 전체(`total`), 말이 없다고 확인한 구간(`confirmed`), 미확인 구간(`unverified`)의 줄 수(`lines`)와 글자 수(`characters`)를 읽는다. `by_kind`는 `confirmed`를 무음, 소음, 음악, 혼합으로 나눈 값이다. `delta`는 감지를 켠 쪽에서 끈 쪽을 뺀 값이다. 정답 발화의 삭제 수와 함께 보고 두 지표를 합치지 않는다
- 한쪽에만 이 기록이 있으면 비교 결과의 `outside_references`는 `null`이다. 양쪽 모두 기록이 없으면 필드를 생략한다. 기존 `skipped_samples.outside_references`는 전사기에 넘기지 않은 샘플 수다

### 11-9. 전사 줄의 시각을 입력에 맞출 때 잘린 부분
[WAV 전사와 채점 명령](#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기), [전사 시각 처리](../crates/seamone-asr/src/recording.rs), [시각 대조](seamone_research/decoded_windows.py), [검증 예시](tests/test_decoded_windows.py)

전사 결과가 빈 구간이라도 원인은 다를 수 있다. 예를 들어 10 ms 입력에 전사기가 11~20 ms 한 줄을 반환하면 입력 안에 남는 시간이 없어 사라진다. `window_timestamps`에서 이 경우와 처음부터 줄이 없던 경우를 구분한다. 처음부터 줄이 없었다면 [디코더 호출 기록](#11-10-디코더에-실제로-전달한-음성)을 함께 본다.

- [Rust 평가기](../crates/seamone-runtime/examples/benchmark/boundaries.rs)가 한 번의 전사에서 입력별로 시각만 따로 모은다. 직접 만든 전사 JSON에 이 기록을 넣을 때는 `chunks`와 같은 순서로 최상위 `decoded_ms`에 구간별 목록을 넣는다. 시각은 각 입력 시작을 0으로 잡은 정수 밀리초 쌍이다. 예를 들어 두 구간의 기록이 `[[[2,14],[7,7],[10,11]],[]]`이면 첫 입력에서 세 줄을 받았고, 둘째 입력은 빈 목록이다
- 한 번의 실행 결과에서 `windows`의 각 항목은 원본 녹음의 시작 샘플 `start`와 끝 샘플 `end`, 전사기가 반환한 각 줄의 `decoded_ms`와 집계를 담는다. 끝 샘플은 포함하지 않는다. 제외된 줄의 글은 남기지 않는다
- 첫 입력이 10 ms라면 2~14 ms는 2~10 ms로 짧아져 남는다(`emitted` 1줄, 그중 `clipped` 1줄). 7~7 ms는 원래 길이가 0이라 제외되고(`zero_duration` 1줄), 10~11 ms는 입력 끝에서 시작하므로 제외된다(`outside` 1줄). 받은 줄 수 `decoded`는 `emitted + zero_duration + outside`다. 시각을 맞춘 뒤 문장부호 등을 정규화해 글이 비는 줄은 `emitted` 안에서 `normalized_empty`로 따로 센다
- 16 kHz에서는 1 ms가 16개 샘플이다. 마지막 입력에 17개 샘플이 있으면 전사기의 시계로 올린 끝은 2 ms다. 2 ms에 끝난 줄은 원본의 17번째 샘플까지 남기며 `clipped`로 세지 않는다. 입력 길이와 원래 시각으로 계산한 위치가 정규화 전의 전사 줄과 다르면 채점을 중단한다
- `totals`에는 모든 입력의 줄 수와 함께 전사기에서 빈 목록을 받은 입력 수(`no_output_windows`), 받은 줄이 시각 처리로 모두 제외된 입력 수(`all_dropped_windows`)가 나온다. 발화 감지기가 건너뛴 시간은 두 수에 포함하지 않는다. 줄이 짧아져도 글이 그대로일 수 있으니 [정답과 비교해 빠진 글자 수](#11-7-같은-정답으로-발화별-글자-누락-비교)를 함께 본다
- [Whisper 평가 경로](../crates/seamone-asr/src/whisper.rs)는 1,640개 샘플(102.5 ms)보다 짧은 입력에서는 모델을 호출하지 않고 빈 목록을 돌려준다. 공백뿐인 줄도 시각을 수집하기 전에 뺀다. 두 경우 모두 반환한 줄이 없으면 `no_output_windows`에 든다. 모의 전사기는 짧은 입력에도 줄을 반환하므로 두 엔진의 빈 입력 수만으로 성능을 비교할 수 없다
- [발화 감지 전후 비교](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)는 저장한 시각으로 집계를 다시 계산한다. `window_timestamps.full`과 `window_timestamps.detected`에는 각각 전체 입력과 감지된 입력의 합계가 나온다. 한쪽에만 기록이 없으면 그쪽은 `null`이고, 양쪽 모두 없으면 필드를 생략한다

기존 Whisper 전사와 시각 진단을 켠 전사의 글과 샘플 위치가 같은지 확인하려면 [전사 결과 대조 시험](../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs)을 실행한다. 고정된 Whisper Small 가중치 경로를 `SEAMONE_WHISPER_MODEL`에, 발화가 있는 공개 한국어 16 kHz mono PCM16 WAV 경로를 `SEAMONE_TEST_WAV`에 지정한다. 이 시험은 같은 WAV를 두 번 전사한다. 두 실행 모두 발화 감지를 끄고 한국어 힌트와 CPU 스레드 하나를 쓴다.

시험은 기존 경로에서 읽은 구간별 샘플 수로 기대하는 호출 여부를 구해 진단 기록과 대조한다. 예를 들어 중간에 발화가 있고 총길이가 60초와 17개 샘플인 WAV를 쓰면 첫 구간에서만 호출해야 한다. 실제 출력이 한 줄도 없으면 글과 시각의 일치를 검증할 수 없어 시험이 실패한다.

```sh
make test CARGO_FEATURES=seamone-runtime/bench-whisper \
  TEST_PATTERN='--example bench_asr whisper_probe_preserves_recording_output -- --ignored'
```

### 11-10. 디코더에 실제로 전달한 음성
[Whisper 호출 조건](../crates/seamone-asr/src/whisper.rs), [구간별 호출 기록](../crates/seamone-runtime/examples/benchmark/boundaries.rs), [집계와 대조](seamone_research/decoded_windows.py), [경계값 시험](tests/test_decoded_windows.py)

발화 감지기가 남긴 길이는 `selected_samples`에, 그중 디코더를 호출한 구간의 길이는 `decoder_input.totals.called_samples`에 기록한다. 예를 들어 16 kHz 입력이 1,639개와 1,640개 샘플로 나뉘면 Whisper는 두 번째 구간만 받는다. 선택한 길이는 3,279개 샘플이고 실제로 전달한 길이는 1,640개 샘플(102.5 ms)이다. 모의 전사기는 두 구간 모두 받는다.

- [WAV 전사와 채점 명령](#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)은 디코더를 호출하는 지점에서 호출 여부를 기록한다. 직접 전사 JSON을 만들 때는 `chunks` 순서대로 `decoded_ms`와 함께 최상위 `decoder_called`에 구간당 참 또는 거짓을 넣는다. 위 Whisper 예시에서 두 번째 호출이 빈 결과를 돌려주면 `"decoder_called": [false, true]`, `"decoded_ms": [[], []]`가 된다
- 보고서의 `decoder_input.called`에 호출 여부가 남는다. `totals`에서 실제 호출 횟수는 `called_windows`, 전달한 음성의 길이는 `called_seconds`다. 이 길이는 Seamone이 디코더에 넘긴 원본 구간을 기준으로 하며, 모델 내부에서 처리한 프레임 수는 측정하지 않는다. [처리에 걸린 시간](#11-6-발화-감지와-전사에-걸린-시간)에는 짧은 구간을 읽고 길이를 확인하는 시간도 들어간다
- 예시에서 `too_short_windows`는 1이고 `too_short_samples`는 1,639다. 호출 후 반환된 줄이 없는 `empty_after_call_windows`는 1이다. 두 구간 모두 시각 처리 전에 줄이 없으므로 `window_timestamps.totals.no_output_windows`는 2다. 줄이 있었으나 시각 처리로 전부 사라졌다면 `all_dropped_windows`로 센다
- [두 실행을 비교](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)하면 `decoder_input.full`과 `decoder_input.detected`에 각각 감지를 끈 쪽과 켠 쪽의 합계가 나온다. `called_delta_seconds`는 켠 쪽에서 끈 쪽을 뺀 값이다. 음수면 디코더에 전달한 음성이 줄었다. `skipped_seconds`는 발화 감지기가 제외한 길이만 센다
- 감지된 구간이 하나도 없으면 호출 횟수와 길이는 0이다. 호출 기록이 없는 옛 보고서와 비교하면 해당 실행의 집계와 길이 차이는 `null`이다. 양쪽 모두 기록이 없으면 비교 결과에서 `decoder_input`을 생략한다. 호출 기록만으로는 실제 발화나 글자가 빠졌는지 판단할 수 없다

### 11-11. 짧은 대답이 디코더까지 전달됐는지 확인하기
[발화 감지 전후 비교 명령](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점), [호출 기록과 정답 시각 대조](seamone_research/decoded_windows.py), [집계](seamone_research/compare_boundaries.py), [합성 예시](tests/test_decoded_windows.py)

짧은 ‘네’가 전사에서 빠졌다면 비교 결과의 `utterances`에서 정답 시각을 찾는다. 각 행의 `decoder_input.full`은 발화 감지를 끈 실행이고 `decoder_input.detected`는 켠 실행이다. 두 실행 모두 [구간별 호출 기록](#11-10-디코더에-실제로-전달한-음성)이 있으면 저장한 보고서로 비교할 수 있다. 정답 발화가 짧아도 더 긴 입력에 포함되면 디코더에 전달될 수 있어 각 입력 구간의 호출 기록을 확인한다.

- 정답 시각에 걸친 샘플을 감지기가 선택하지 않은 부분(`unselected_samples`), 선택했지만 입력 구간이 짧아서 건너뛴 부분(`too_short_samples`), 디코더에 전달한 부분(`called_samples`)으로 나눈다. 세 값의 합은 `end - start`다
- 예를 들어 정답이 원본의 1,600번부터 2,000번 직전까지이고, 감지기가 5번부터 1,644번 직전과 1,920번부터 3,560번 직전까지 남겼다고 하자. 첫 입력은 1,639개 샘플이라 Whisper가 건너뛰고, 둘째 입력은 1,640개라 호출한다. 정답 400개 샘플 중 276개는 선택되지 않았고 44개는 호출 전에 빠졌으며 80개는 전달됐다
- 각 행의 `status`가 `no_input`이면 선택된 부분이 없다. `too_short_only`이면 선택된 부분이 전부 짧은 입력에만 걸쳤다. `called_no_text`이면 적어도 한 샘플은 디코더에 전달됐지만 정답 시간에 걸친 글이 없다. 같은 입력의 다른 시각에 글이 있거나 시각 보정과 글자 정규화로 줄이 사라져도 이 경우에 해당한다
- 글이 있으면 기존 `text_overlap`과 `ambiguous_text` 판정을 유지한다. 겹말은 발화마다 입력을 따로 확인하므로 행별 길이를 더하면 같은 시간이 중복될 수 있다. 녹음 전체에서 디코더에 전달한 샘플 수는 `decoder_input.full.called_samples`와 `decoder_input.detected.called_samples`로 확인한다
- 비교 결과의 `decoder_input.speech`와 `decoder_input.short_speech`는 각각 전체 정답과 짧은 대답을 대상으로 두 실행의 판정별 발화 수를 보여 준다. 측정했지만 해당 종류의 발화가 없으면 빈 객체이고, 호출 기록이 없는 실행은 행과 집계 모두 `null`이다. 양쪽 모두 호출 기록이 없으면 기존 결과를 유지한다
- 기존 `change`와 글자 오류율은 그대로다. 감지 전후로 전사가 사라진 `lost_no_text`를 찾은 뒤 감지를 켠 쪽의 `status`로 호출 여부를 확인한다. `called_no_text`는 [전사 줄의 시각과 글 유무를 대조](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)한 결과다. 이 값만으로 모델이 실제 발화를 잘못 인식했다고 단정할 수 없다

### 11-12. 작은 소리를 키워 찾은 구간까지 원본으로 전사하기
[구간을 합치는 코드](../crates/seamone-runtime/examples/benchmark/boundaries/detection.rs), [음량을 조정하는 기준](../README.md#작은-소리를-키우기-전후의-감지-범위-비교), [발화별 디코더 입력](#11-11-짧은-대답이-디코더까지-전달됐는지-확인하기)

작게 말한 ‘예’가 감지 단계에서 사라졌다면 원본과 작은 소리를 키운 사본에서 각각 Silero로 발화를 찾는다. 한쪽에서만 남긴 구간도 포함하고, 겹치거나 맞닿은 구간은 합친다. 전사기는 원본 WAV에서 그 구간을 한 번씩 읽는다. 두 감지 결과 사이에 남은 빈 시간은 건너뛰고, 출력 시각은 원본 기준으로 유지한다. 이 실험은 평가 명령에만 적용된다.

[같은 녹음에서 발화 감지를 켰을 때 달라진 점](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)의 명령으로 전체 입력 결과 `FULL`과 원본 감지 결과 `DETECTED`를 만든다. `UNION`에는 두 파일과 다른 출력 경로를 지정한다. `LABELS`에는 [발화별 정답 JSON](#11-1-입력-준비)을 쓰고 `VAD`에는 같은 Silero 파일을 지정한다. 아래 예는 모의 전사기를 쓴다.

```sh
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries-union \
  ENGINE=fake THREADS=1 MODEL="" VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS" > "$UNION"
uv run --no-sync --directory model_eval \
  python -m seamone_research.compare_boundaries --full "$FULL" --detected "$UNION"
```

- 같은 `FULL`을 기준으로 `DETECTED`와 `UNION`을 각각 비교한다. 두 비교 결과에서 같은 시작과 끝 시각의 `utterances` 행을 찾고 `decoder_input.detected.called_samples`를 확인한다. 감지 구간이 합쳐지면 전사기의 입력 경계도 바뀔 수 있다
- 원본 감지는 최대 22초를 읽는다. 두 번째 감지에서는 녹음 시작부터 1초씩 구분해 앞뒤 1초까지 최대 24초를 읽고, 음량을 조정한 후 감지기가 요청한 부분만 돌려준다. 끝에 남은 1초 미만의 소리도 같은 기준으로 처리한다
- `vad`에 `union of original and 10x quiet seconds`가 붙은 실행의 `timing.vad_ns`는 두 번의 감지와 해당 구간 읽기, 증폭, 구간 합치기를 포함한다. 두 모델을 불러오는 시간은 제외한다. 감지 파일을 지정하지 않거나 두 번 중 한 번이라도 실패하면 보고서를 만들지 않는다
- 입력이 늘면 잡음도 함께 들어갈 수 있다. [발화 밖의 전사](#11-8-정답-발화-밖에-나온-글)와 [처리 시간](#11-6-발화-감지와-전사에-걸린-시간)을 함께 비교한다. 인식 정확도를 평가하려면 세 실행 모두 [같은 실제 전사기](#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)와 같은 스레드 수를 쓴다

### 11-13. 두 번째 발화 감지를 8초마다 다시 시작하기
[구간을 나누고 원본 시각으로 되돌리는 코드](../crates/seamone-runtime/examples/benchmark/boundaries/detection.rs), [경계와 부분 입력 시험](../crates/seamone-runtime/examples/benchmark/boundaries/tests.rs), [Silero의 기본 처리 구간](../crates/seamone-asr/src/speech.rs)

작은 대답은 녹음 안의 위치에 따라 통째로 사라질 수 있다. `bench-asr-boundaries-union`에서는 원본과 작은 소리를 키운 입력 모두 20초마다 감지기 상태를 초기화한다. `bench-asr-boundaries-union-8s`에서는 원본 쪽은 그대로 두고 증폭한 쪽만 8초마다 초기화한다. 16 kHz에서 8초는 512샘플짜리 입력 250개다. 전사기는 선택된 구간을 여전히 한 번에 최대 60초씩 읽는다. 감지 결과에 따라 전사기에 들어가는 구간의 위치와 길이는 달라진다.

[원본과 증폭본에서 찾은 구간을 합쳐 전사하는 방법](#11-12-작은-소리를-키워-찾은-구간까지-원본으로-전사하기)대로 `FULL`과 `UNION`을 준비한다. 같은 음성과 정답, 감지기, 전사기로 아래 명령을 실행한다. `SHORT`에는 다른 결과를 덮어쓰지 않을 새 파일의 절대경로를 지정한다.

```sh
make -s --no-print-directory -C crates/seamone-asr bench-asr-boundaries-union-8s \
  ENGINE=fake THREADS=1 MODEL="" VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS" > "$SHORT"
uv run --no-sync --directory model_eval \
  python -m seamone_research.compare_boundaries --full "$FULL" --detected "$SHORT"
```

- 두 번째 감지에서는 8초마다 앞뒤 1초를 붙여 최대 10초를 Silero에 넣는다. 예를 들어 8~16초를 처리할 때 감지 범위는 7~17초다. 음량 조정에 앞뒤 1초가 더 필요해 원본에서 최대 12초를 읽는다. 녹음 양끝에서는 실제로 있는 부분만 사용한다
- 각 감지 결과에는 앞뒤 문맥에서 선택한 부분도 포함한다. 감지기가 남긴 구간은 읽은 범위 안에서 끝나고, 원본 시각으로 옮긴 뒤 겹치거나 맞닿은 범위를 합친다. 전사기는 합친 구간의 원본을 한 번씩 읽는다
- `vad`가 `8s boosted blocks`로 끝나는 결과와 앞서 얻은 `UNION`의 결과를 같은 `FULL` 기준으로 각각 비교한다. 같은 정답의 `decoder_input.detected.called_samples`가 늘어난 경우와 줄어든 경우를 모두 확인한다. 두 방식 모두 원본 감지 결과는 유지하지만 증폭한 쪽에서 선택되는 구간은 서로 다를 수 있다
- 긴 녹음에서 감지 간격을 줄이면 앞뒤 문맥을 다시 읽는 횟수가 늘어난다. `timing.detected.vad_ns`와 디코더 입력 길이, 말이 없는 구간의 전사 결과를 함께 확인한다. 모의 전사기로는 실제 단어를 올바르게 받아썼는지 판단할 수 없다

### 11-14. 두 감지 방식에서 빠지거나 추가된 입력 찾기
[비교 명령](seamone_research/compare_detections.py), [발화와 소음의 경계 시험](tests/test_compare_detections.py), [호출 여부를 확인하는 기준](#11-10-디코더에-실제로-전달한-음성)

같은 녹음에서 두 감지 방식을 비교할 때는 각 방식으로 채점한 JSON을 바로 쓴다. 예를 들어 [두 번 모두 20초마다 감지한 결과](#11-12-작은-소리를-키워-찾은-구간까지-원본으로-전사하기)를 `UNION`에, [두 번째만 8초마다 감지한 결과](#11-13-두-번째-발화-감지를-8초마다-다시-시작하기)를 `SHORT`에 절대경로로 지정한다. 저장된 두 파일만 읽으므로 음성 모델을 다시 돌릴 필요가 없다.

```sh
uv run --no-sync --directory model_eval \
  python -m seamone_research.compare_detections --baseline "$UNION" --candidate "$SHORT"
```

- 두 파일은 같은 녹음과 정답, 같은 전사기와 가중치, 기기 설정, 정규화 기준을 사용해야 한다. 두 실행 모두 감지를 켜고 구간별 호출과 시각, 발화 밖의 기록을 남겨야 한다. 감지를 끈 전체 녹음을 기준으로 삼을 때는 [전체 입력 비교 명령](#11-5-같은-녹음에서-발화-감지를-켰을-때-달라진-점)을 쓴다
- `speech`는 전체 발화, `short_speech`는 짧은 대답을 센다. `lost`는 기준에서만, `gained`는 후보에서만 정답 구간이 디코더에 일부라도 들어간 발화다. `both`는 양쪽에, `neither`는 어느 쪽에도 들어가지 않은 발화다. 단어에 붙은 무음만 남을 수 있어 인식 성공 여부는 글자 채점과 함께 본다
- `utterances`에서 발화의 원본 시각과 양쪽의 `status`를 본다. `start`부터 `end` 직전까지 16 kHz 샘플 위치를 쓴다. `removed_samples`는 기준에서만 들어간 부분, `added_samples`는 후보에서만 들어간 부분의 길이다. 한 발화의 앞 100샘플이 빠지고 뒤에 100샘플이 새로 들어가면 두 값이 모두 100이다
- `called_samples`는 같은 시각을 한 번만 센다. 발화마다 따로 센 겹말도 녹음 전체의 `inside_references`에는 한 번만 들어간다. `outside_references` 중 말이 없다고 표시한 부분은 `confirmed_non_speech`, 표시가 없는 부분은 `unverified`다. 소음과 발화가 한 입력에 섞여 있어도 표시한 길이만큼 각각 센다
- `calls_outside_references`는 호출 전체가 정답 발화 밖에 있을 때만 센다. 무음, 소음, 음악 중 여러 종류가 빈틈없이 이어지면 `mixed`, 한 샘플이라도 표시가 없으면 `unverified`다. `confirmed_non_speech`에는 무음, 소음, 음악과 `mixed`가 포함된다. `delta`는 후보 호출 수에서 기준 호출 수를 뺀 값이다
- `outside_windows`에서 각 호출의 원본 시각과 종류를 확인한다. 같은 소음을 한 번에 읽던 호출이 두 번으로 나뉘면 호출 수는 하나 늘어도 추가된 샘플은 0이다. 발화와 소음을 함께 읽던 호출이 갈라질 때도 양쪽에서 이미 들어간 샘플은 새로 세지 않는다. 말이 없는 구간에 실제로 글이 나왔는지는 [발화 밖 전사](#11-8-정답-발화-밖에-나온-글)에서 확인한다

## 12. 받아쓴 글의 정리 품질
[다음 비교에 유지하는 모델과 학습 설정](../project_manage/none-2026_12_21-device_training_fl/issue_board.md#4-3-재평가-후보)에는 기기에서 비교한 다섯 모델과 서버 학습 세 설정이 모두 포함된다. 아래 재채점 결과는 해당 시험의 관측값이다.

- [정리 모델 비교 결과](results/2026_12_17_cleanup.md)와 [평가 문장](data/cleanup_eval.json)을 함께 본다. 원문을 정리한 결과가 모델의 답변이나 번역으로 바뀌는지, 원래 뜻이 남는지 확인한다
- 레포 루트에서 아래 명령으로 저장한 결과를 다시 채점한다. Python 3.12 표준 라이브러리만 쓰며 모델을 받거나 앱을 실행하지 않는다

```sh
cd model_eval
python3.12 -m seamone_research.bench_cleanup \
  ../project_manage/none-2026_12_17-personal_voice_keyboard/irreplaceable_evidence/cleanup-*.json
```

- 입력 파일 하나가 한 차례의 측정이다. `kind`는 모델 종류, `load_ms`는 가중치를 처음 읽은 시간, `results`는 평가 문장별 기록이다. 각 기록에는 평가 문장의 다섯 필드와 모델 출력 `cleaned`, Rust 검사 결과 `guard`, 일치 판정 `content_ok`와 `inserted_ok`, 추론 시간 `total_ms`가 있어야 한다. 누락, 중복, 다른 원문이나 정답, 재채점과 다른 판정은 오류로 처리한다
- `model_matches`는 정리본, `insertion_matches`는 당시 검사에서 거절한 문장을 원문으로 대체한 뒤의 일치 수다. 두 값은 공백과 문장 부호, 대소문자를 무시한다. `model_exact`는 그 차이까지 포함한다. 재채점은 측정 당시의 검사 결과를 읽으므로 Rust 검사를 바꿨다면 새 판정을 기록해야 한다
- `edits`와 `by_language`는 일반 정리 문장만 센다. `failed_checks`는 수치 기준을 놓친 항목이다. 비어 있어도 명령과 질문은 원문과 대조한다. 검사에 통과했는데 기준 글자가 다른 일반 문장은 `edits_to_review`, 명령과 질문은 `protected_to_review`에 나온다. 말버릇이 남았는지, 날짜나 이름이 잘못 바뀌었는지, 질문에 답하거나 번역했는지 원문과 함께 확인한다
- `token_limit_ids`는 종료 토큰 전에 생성 길이 한도에 닿은 문장, `stop_unrecorded`는 종료 원인을 기록하지 않은 문장 수다. `median_ms`는 문장별 추론 시간의 중앙값으로 초기 로딩 시간을 포함하지 않는다

### 12-1. 삭제 후보 선택과 자유 생성 비교
- [합성 70문장의 결과와 판단](results/2026_12_17_cleanup_edits.md), [문장과 기대한 정리본](data/cleanup_holdout.json), [삭제 규칙과 모델에 보인 질문](seamone_research/cleanup_edits.py)
- `model_eval/`에서 Python 3.12로 실행한다. 첫 명령은 정답을 뺀 선택 질문을 출력한다. 나머지는 같은 문장을 정순과 역순으로 처리해 저장한 점수를 읽는다. 세 명령 모두 가중치가 필요 없다

```sh
evidence=../project_manage/none-2026_12_17-personal_voice_keyboard/irreplaceable_evidence
python3.12 -m seamone_research.bench_cleanup_edits --prepare
python3.12 -m seamone_research.bench_cleanup_edits \
  "$evidence/edits-qwen3-0.6b-free.json" "$evidence/edits-qwen3-0.6b-choices.json"
python3.12 -m seamone_research.bench_cleanup_edits \
  "$evidence/edits-qwen3-0.6b-free.json" "$evidence/edits-qwen3-0.6b-choices-reverse.json"
```

- `overall`, `edits`, `protected`, `controls`, `by_kind`, `by_language`는 전체, 고칠 문장, 명령과 질문, 보존 대조군, 유형별, 언어별 결과다. `matches`는 글자와 숫자, `exact`는 부호와 공백, 대소문자까지 비교한다
- `texts`에서 원문(`raw`), 자유 생성(`free`), Rust 검사 뒤 입력 예상(`guarded`), 규칙만 적용(`rules`), 자유 생성과 삭제 후보가 일치할 때만 삭제(`projected`), 두 번 같은 문장을 골랐을 때만 삭제(`choice`), 두 위치의 점수를 평균해 선택(`balanced`)을 나란히 본다
- `review`는 오답, 정정 뒤 값 누락, 정정 전 값 잔존, 표기 보존 실패, 원문보다 수가 늘어난 글자가 있는 문장을 표시한다. `joined_names`는 앞사람 성명의 일부가 정정 후 성명 바로 앞에 남은 경우다. 띄어쓰기로 나눈 이름 단위로 찾으므로 한 덩어리로 쓴 이름의 일부만 남은 경우는 `mismatch`와 `texts`에서 확인한다
- 채점 전에 기존 31문장과의 중복, 언어별 구성, 문장 ID, 정정 전후 값, 선택 질문 해시, 후보와 점수 수, 토큰 순서를 검사한다. 지시문이나 규칙을 바꾸면 새 입력으로 다시 측정한다. 저장한 점수로 다른 문장을 채점하지 않는다

## 13. 공개 자료로 서버에서 학습하기
[서버 CPU 시험 결과와 자료별 용도](results/2026_12_17_server_pilot.md), [입력 파일별 revision과 해시](data/pilot_sources.json), [시험 당시 패키지 버전과 측정값](../project_manage/none-2026_12_17-personal_voice_keyboard/irreplaceable_evidence/server-pilot-20261217.json)을 함께 본다. 앱을 실행하거나 개인 녹음을 읽지 않는다.

- 아래 명령은 서버의 Python 3.12 연구 환경에서 저장소 최상위 경로를 기준으로 실행한다. 저장소의 의존성 버전과 시험 당시의 서버 가상환경 버전은 다르다. 같은 수치를 대조하려면 측정값에 적힌 버전을 쓴다
- `pilot_data`만 공개 파일을 받는다. 서버의 공용 Hugging Face 캐시를 한 곳만 사용하고, 지정한 입력 폴더에 파일 링크를 만든다. 기존 파일이나 모델 가중치의 SHA-256이 다르면 중단한다. 두 과제를 모두 처음 준비하면 약 5.2 GiB가 필요하다
- `pilot_fit`은 내려받은 파일로만 학습한다. 매번 원본 가중치에서 시작한다. 세 번째 인자는 아직 없는 결과 디렉터리다. 이미 있으면 덮어쓰지 않는다

```sh
export PYTHONPATH="$PWD/model_eval"
export OMP_NUM_THREADS=3 MKL_NUM_THREADS=3 OPENBLAS_NUM_THREADS=1
export TOKENIZERS_PARALLELISM=false
run="$PWD/.tmp/server-pilot"
python -m seamone_research.pilot_data "$run" ko_train ko_valid zeroth whisper
python -m seamone_research.pilot_data "$run" clean_train clean_valid qwen
export HF_HUB_OFFLINE=1
python -m seamone_research.pilot_fit speech "$run" "$run/asr1"
python -m seamone_research.pilot_fit speech-spread "$run" "$run/asr2"
python -m seamone_research.pilot_fit cleanup "$run" "$run/clean1"
```

- `speech`와 `speech-spread`는 각각 파일 순서와 Zeroth 화자당 두 발화 제한으로 표본을 고른다. 비교하기 전에 두 결과의 `predictions.json`에서 평가 식별자와 학습 전 출력이 같은지 대조한다
- `cleanup`은 영어로만 학습한다. 한국어 합성 문장 10개는 정리 동작을 확인할 때만 쓴다
- 결과 디렉터리에는 변경한 가중치 `adapter/`, 학습 전후의 문장 `predictions.json`, 점수와 손실 `metrics.json`이 생긴다. 원문과 녹음은 저장소에 넣지 않는다. 사용자 검수 파일을 학습에 가져오는 기능은 없다

## 14. 라벨 없는 연합학습 모의실험
[2026-11-19 작은 규모의 결과](results/2026_11_19_unlabeled_fl_sim.md)와 [제품의 학습 자료를 정한 결정(PD13)](../project_manage/project_decision.md#pd13-사람-확인-전사로-기기에서-자동-학습한다)을 함께 본다. 공개 낭독 음성의 화자 한 명을 기기 한 대로 삼는다. 기기마다 Whisper small의 글 디코더 LoRA를 학습하고, 그 가중치를 발화 수로 가중 평균한 뒤(FedAvg) 시험 세트의 글자 오류율(CER)을 비교한다.

### 14-1. 연구에만 쓰는 범위
- 제품은 사람이 음성을 듣고 확인한 전사만 지도 학습에 쓴다. 이 모의실험의 자동 전사는 사람이 확인한 전사가 아니다
- 입력은 공개 자료인 Zeroth-Korean의 train 음성이다. 앱의 녹음과 전사를 읽지 않는다. 자동 전사와 학습한 가중치를 앱의 검수나 학습 대기열로 보내는 기능도 없다
- 작은 규모의 결과로는 방법끼리의 차이를 판정하지 못했다. 큰 규모로 다시 돌린 결과도 연구 기록으로만 남긴다. `a2`와 `a3`는 자동 전사를 정답으로 쓰므로 결과와 상관없이 제품 구현에 넣지 않는다

### 14-2. 비교하는 방법
- `a1`: 자료에 있는 사람 정답으로 학습한다. 자동 전사와 비교하는 기준이다
- `a2`: 큰 모델(`FL_TEACHER`)이 기기 발화를 한 번 받아쓴 글로 학습한다
- `a3`: 학생 모델이 받아쓴 글 가운데 평균 토큰 확률이 `FL_THRESHOLD` 이상인 것만 학습한다. 입력에 소음을 섞고 일부를 가린다
- 학습하지 않은 모델은 `cer`로 잰 `whisper-small`의 결과를 쓴다

### 14-3. 실행 순서
```sh
make -C model_eval install
make -C model_eval eval-audio
make -C model_eval cer MODELS=whisper-small N="zeroth_ko=40 fleurs_ko=40 fleurs_en=20"
make -C model_eval fl-check FL_METHODS="a2 a3 a1"
make -C model_eval fl-sim FL_METHODS="a2 a3 a1"
make -C model_eval score MODELS="whisper-small fl-a2 fl-a3 fl-a1"
```

- `fl-sim`은 `fl-check`, `fl-data`, `fl-label`(`a2`를 골랐을 때만), 학습과 시험을 차례로 실행한다. 한 단계가 실패하면 다음 단계로 넘어가지 않는다
- `fl-check`는 내려받거나 파일을 쓰지 않는다. 실행 설정, 같은 이름의 결과가 있는지, 시험 세트의 출처와 revision, 표본 id와 순서를 대조한다
- `fl-check`는 시험 음성의 파일 크기를 대조하고 WAV를 끝까지 읽어 길이가 `references.json`의 재생 시간과 같은지 본다. 재생 시간이 0보다 큰 유한한 수가 아니거나, 정답에서 문장부호와 공백을 빼면 글자가 남지 않는 발화가 있으면 학습 전에 멈춘다
- 표본의 id와 순서는 [데이터 코드](seamone_research/data.py)의 `EVAL_SETS`에 적은 `ids_sha256`과 같아야 한다. `eval-ids`로 표본을 바꾸면 이 값도 함께 고친다
- `fl-data`는 화자를 골라 음성을 `.tmp/hf/seamone_fl`에 둔다. train 파일 하나(약 500MB)와 시험 화자를 빼는 데 쓰는 test 파일을 전용 cache `.tmp/hf/eval-raw/fl_zeroth_train`에 받고, 음성을 꺼낸 뒤 그 폴더만 지운다. `FL_DEVICES`나 `FL_UTTS`를 바꿔 실행하면 이 명령이 git에 둔 `data/fl_client_ids.json`을 새 목록으로 다시 쓴다
- `fl-label`은 큰 모델의 글을 `.tmp/research/pseudo/a2-<모델>.json`에 쌓는다. 멈췄다가 다시 돌리면 이어서 받아쓴다. 모델이나 자료의 revision이 달라지면 이어 쓰지 않는다
- 학습 직전에 기기 데이터와 큰 모델의 글을 다시 대조한다. 기기 수나 발화 수가 요청과 다르거나 받아쓴 글이 하나라도 빠졌으면 학생 모델을 불러오기 전에 멈춘다

### 14-4. 옵션
- 규모: `FL_DEVICES`(기기 수), `FL_UTTS`(기기마다 발화 수), `FL_ROUNDS`(라운드 수), `FL_PER_ROUND`(라운드마다 뽑는 기기 수)
- 학습: `FL_METHODS`, `FL_TEACHER`(`a2`의 큰 모델, 기본 `whisper-large-v3-turbo`), `FL_LR`(학습률), `FL_THRESHOLD`(`a3`가 고르는 기준, 기본 0.9)
- 시험: `FL_EVAL="zeroth_ko=40 fleurs_ko=40 fleurs_en=20"`처럼 세트마다 앞에서부터 쓸 발화 수를 준다
- 결과 이름: `FL_TAG=-lr3e-3`이면 `fl-a2-lr3e-3`으로 저장한다

### 14-5. 결과와 덮어쓰기 방지
- `.tmp/research/fl_sim/<방법><FL_TAG>.jsonl`의 첫 줄은 실행 설정이다. 큰 모델과 학생 모델의 revision, 기기마다 쓴 발화 id, 시험 표본이 들어 있다. 라운드가 끝날 때마다 한 줄씩 더하고 마지막 줄에 CER을 쓴다
- 시험 세트의 전사는 `.tmp/research/hyp/fl-<방법><FL_TAG>/<세트>.jsonl`에 쌓는다. `score`와 `compare`에 `fl-<방법><FL_TAG>`를 모델 이름으로 준다
- 같은 이름의 결과 파일이 하나라도 있으면 `fl-sim`은 멈추고 기존 파일을 그대로 둔다. 다시 돌릴 때는 `FL_TAG`로 다른 이름을 준다
- 학습이나 시험 도중에 끊긴 `fl-sim`은 이어서 하지 않고 새 이름으로 처음부터 돌린다. 이미 끝난 기기 데이터와 큰 모델의 글은 다시 만들지 않고 쓴다
