# seamone
기기에서 녹음하거나 가져온 음성을 받아쓰고, 음성과 글을 함께 확인하며 수정하는 Rust 앱이다. macOS, Windows, Linux, Android, iOS 설치 파일을 GitHub Actions에서 만든다. 실제 Whisper small 받아쓰기는 선택한 데스크톱 feature로 켠다.

전사 모델을 고른 근거, 기기에서 무라벨 음성을 학습하는 실험, 한국어 겹말 검수와 휴대폰 평가에 쓰는 자료는 [음성 처리와 학습에 쓰는 논문·자료](project_manage/0003-2026_11_19-asr_engine_speed/speech_references.md)에 모았다.

## 1. 사용하는 흐름
1. 데스크톱에서 `녹음 시작`으로 기본 마이크를 열고 `멈추고 저장`을 누른다. 파일을 쓰려면 `음성 파일 가져오기`에서 WAV, MP3 또는 AAC-LC M4A를 고른다. 다른 작업 중이 아니면 저장한 녹음이 바로 열리고, 모델을 뒤에서 내려받는 중이어도 같다. 받아쓰기, 편집이나 검수 중에 마이크 녹음을 저장하면 현재 화면을 유지한다. 저장을 누른 뒤 다른 녹음을 열거나 받아쓰기를 시작해도 새 녹음이 현재 선택과 오류 안내를 덮지 않는다. 작업을 마친 뒤 `저장한 녹음 열기`로 새 녹음을 확인한다
2. Whisper 엔진이 포함된 설치본은 처음 열 때 [공식 ggml-small.bin](#3-2-offline-whisper-small)(488 MB)을 고정한 주소에서 자동으로 내려받고 SHA-256을 확인한다. 보관함이 비어 있으면 첫 실행 화면에 진행률이 보이고, `기다리는 동안 보관함 열기`로 녹음과 가져오기를 먼저 할 수 있다. 내려받는 동안 보관함과 `받아쓰기 준비`의 모델 카드에서 `일시 정지`, `이어 받기`, `취소`, 실패 뒤 `다시 시도`를 누를 수 있다. `취소`는 받던 파일을 지우고, 이번 실행에서는 `내려받기`를 누를 때까지 다시 받지 않으며, 앱을 다시 열면 다시 받는다. 받는 중에 누른 `일시 정지`와 `취소`는 진행 중인 읽기가 끝난 뒤 반영되고, 취소는 그 뒤에 누른 일시 정지나 이어 받기로 바뀌지 않는다. 반영되기 전에 앱을 끄면 다음 실행에서 받던 곳부터 이어받는다. 받던 파일을 지우지 못하면 그 이유를 실패로 알린다. 확인이 끝나면 `기기 안에서 받아쓰기`가 열리고 선택한 녹음을 전사한다
3. `빠른 검수 시작`을 누르면 원본 음성이 끝까지 이어진다, 맞는 곳은 그대로 지나가고 오류를 알아챘을 때 `Space` 또는 `오류 표시`를 누른다
4. `앞 절반 듣기`와 `뒤 절반 듣기`로 같은 시간축의 원본 음성을 비교한다. `←`·`→`로 회색 후보를 고르고, `Enter`로 그 범위를 검은색으로 확정해 한 단계 더 좁힌다. `↑`로 오류를 빨간색으로 남겨 다른 갈래를 볼 수 있다
5. 빠른 검수의 `교정 목록 열기` 또는 저장한 글의 `오류와 수정본 교정 목록`에서 표시한 오류와 겹치는 원본 조각 전체를 듣고, 나온 말을 그대로 고친 뒤 `이대로 교정 확정`을 누른다, 중간에 멈추려면 `초안 저장`을 누른다
6. 저장한 글은 검증 여부와 관계없이 내보낼 수 있다. `저장한 글 복사`는 본문을 복사한다. 데스크톱에서 `텍스트 파일로 저장`을 누르면 `본문만`과 [`시각 포함`](project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md#4-1-텍스트-파일-예시) 중 하나를 고른다. 시각을 넣으면 각 줄에 녹음 시작부터 잰 시작·끝 시각이 붙고, 시간이 겹친 전사도 줄마다 따로 남는다. 현재 저장한 전사에는 화자 정보가 없어 모두 `화자 미확정`으로 표시한다
7. 휴대폰의 녹음을 데스크톱에서 교정하려면 데스크톱에서 `휴대폰에서 받기`의 `받기 켜기`를 누르고, 휴대폰에서 녹음을 연 뒤 `데스크톱 찾기`로 그 데스크톱을 고른다. 두 화면의 여섯 자리 번호가 같으면 휴대폰에서 `번호가 같습니다`를, 데스크톱에서 `받기`를 누른다

[빠른 검수 키와 시간축 예시](project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md)에서 한 줄의 오류 두 곳을 함께 저장하는 흐름을 볼 수 있다. [녹음·받아쓰기·수정 화면 이슈](https://github.com/guny524/seamone/issues/5)에 첫 전사와 설치본 검증 순서가 있다.

- 첫 실행 안내에서 데스크톱 마이크를 바로 시작하거나 음성 파일을 고를 수 있다. 닫은 뒤에는 `개인정보와 학습 안내`로 다시 읽을 수 있다
- 다음 30초를 준비하는 중이거나 녹음을 끝까지 들은 직후에도 `Space`로 방금 들은 말의 오류를 표시할 수 있다. `N`으로 끝까지 건너뛴 부분은 후보에 넣지 않는다. 검수를 나간 뒤에는 이전 음성의 준비와 취소가 끝나야 다른 화면에서 재생할 수 있다
- 빠른 검수에서 지나간 미확인 조각은 그대로 남으며 학습에서 제외한다, 짧은 무음과 줄 경계에서는 최대 2초 동안 앞서 들은 전사 줄도 보여 준다
- [빠른 검수에서 전사가 겹칠 때](project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md#1-2-두-전사가-겹칠-때-다음-조각으로-이동하기) `N`과 `다음 조각` 버튼은 현재 위치에서 다음으로 만나는 전사 줄의 시작이나 끝으로 이동한다. 먼저 말하던 사람이 말을 마치기 전에 다른 사람이 끼어들면 그 시작부터 들을 수 있다. 두 발화 사이에 무음이 있으면 한 번 눌러 앞줄 끝으로, 다시 눌러 다음 줄 시작으로 간다
- 좁은 창과 터치 환경의 빠른 검수에는 후보 선택과 듣기, 범위 좁히기, 보관 후 올라가기, 선택 취소, 저장 후 이어듣기 버튼이 표시된다
- 데스크톱 교정 화면에서 `구간 재생`을 누르면 스펙트로그램, 저장된 전사와 오류 막대를 같은 시간축에서 볼 수 있다. 첫 줄은 교정 대상이다. 같은 녹음에서 시간대가 겹치는 다른 전사는 아래 줄에 읽기 전용으로 표시한다
- 같은 시간에 두 줄이 겹치면 [교정할 조각 목록](project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md#3-1-데스크톱에서-겹친-전사를-교정할-때)에서 녹음 안의 순번과 글을 보고 먼저 고칠 줄을 선택한다. 다른 줄을 고르기 전에 입력한 초안을 저장하거나 원래 글로 되돌린다. 선택한 줄을 확정하면 남은 조각 중 가장 앞선 조각으로 돌아간다
- `구간 재생` 직후 `Esc`로 나가거나 `N`으로 다음 조각을 고르면 앱은 이전 재생을 취소한다. 첫 재생 요청을 정리하는 동안에는 새 재생을 시작할 수 없다. 그동안 저장한 글을 내보내거나 교정 목록을 열어 초안을 쓸 수 있다
- 재생 명령을 이미 보냈다면 앱은 기기의 응답을 기다리지 않고 그 구간의 정지를 요청한다. 일시 정지나 위치 이동, 이어 재생 직후에도 같다. 기기가 정지 뒤에 재생 명령을 받으면 잠깐 소리가 날 수 있어 앱이 같은 구간에 다시 정지를 요청한다. 이전 재생으로 새 조각의 교정을 확정할 수 없다
- 교정 내용을 저장하는 중에 `Esc`로 나가도 저장은 계속된다. 보관함에서 ‘검수 내용 저장 중’ 표시가 사라지면 그 녹음을 다시 열거나 글을 내보낼 수 있다. 그동안 다른 녹음을 열거나 파일을 가져올 수 있다
- 저장에 실패하면 해당 녹음에 ‘검수 내용 저장 실패’가 표시된다. 편집 화면을 열어 뒀다면 초안을 다시 저장할 수 있다. 이미 나갔다면 녹음을 다시 열어 마지막으로 저장된 글을 확인하고 실패한 수정은 다시 입력한다
- 재생 위치에 맞춰 엔진이 시각을 기록한 글을 강조한다. 저장한 글이 자동 전사와 다르거나 시각이 유효하지 않으면 전사 한 줄 전체를 표시한다. 입력 중인 내용은 `수정 초안`에서만 바뀐다. 조각을 바꾸면 새로 선택한 조각의 음성을 끝까지 들어야 확정할 수 있다
- 마이크는 macOS, Windows, Linux에서 쓴다. Android와 iOS에서는 파일을 가져올 수 있다. 기본 마이크가 없거나 접근이 거부되면 장치와 시스템 권한을 확인한 뒤 다시 시작한다
- 회의 길이와 가져올 파일의 크기에 고정 상한을 두지 않는다. 보관함에는 회의 한 건을 16kHz mono PCM16 WAV 한 파일로 저장한다. 이 형식에는 약 37시간 17분이 들어간다. 한도에 닿으면 마이크를 해제하고 녹음을 저장하거나 취소할 수 있다. 변환한 음성이 한 파일에 들어가지 않으면 가져오기를 중단한다
- 녹음 한 시간당 약 110MiB가 필요하다. 저장할 때는 임시 음성과 보관함 파일이 잠시 함께 존재한다. 휴대폰 문서 스트림은 원본 복사본을 만들 공간도 필요하다. 장치가 끊기거나 창을 닫으려 할 때 받은 음성을 저장하거나 취소할 수 있다. 임시 WAV가 완성된 뒤 보관함 쓰기에 실패하면 다시 저장할 수 있다. 녹음 도중 임시 파일에 쓸 공간이 부족하면 녹음을 잃을 수 있다
- 파일은 WAV, MP3, AAC-LC M4A를 지원한다. WAV는 PCM 정수(8·16·24·32bit) 또는 32bit float를 읽는다. 빈 음성, 지원하지 않는 인코딩, 읽을 수 없는 오디오 트랙, 확인된 손상에는 오류 이유를 표시한다
- 재생 중 `Space`를 누르면 기기에 일시 정지를 요청하고 응답에 담긴 원본 시각까지 오류 후보로 잡는다. 전사 줄 시작보다 최대 1초 앞에서 시작하되 이번에 이어 들은 최근 6초 안으로 제한한다
- 첫 소리가 나오기 전에 `Space`를 눌러도 오류를 표시하지 않고 재생을 이어 간다. 일시 정지 응답을 기다리다가 `N`으로 다음 조각으로 가거나 검수를 나갔다 다시 열면 새로 들은 범위에서만 오류를 표시한다
- 새 단계의 왼쪽 절반이 먼저 회색으로 표시된다. 각 절반이 4,000 samples(250ms) 이상일 때 나눈다. 더 나눌 수 없으면 현재 범위를 마지막 후보로 표시한다. 처음부터 나눌 수 없는 범위는 `Enter`로 선택한다
- `↑`로 올라가면 오류의 빨간 막대와 그 갈래에서 `Enter`로 고른 검은 막대가 남는다. 같은 갈래에서 한 번 더 올라가도 보관한 오류 범위를 넓히지 않는다
- `Backspace`는 현재 회색 후보를 버리고 한 단계 올라간다. 처음 단계에서 보관한 오류가 없으면 재생으로 돌아간다. 보관한 오류가 있으면 `Esc`로 그 범위만 저장할 수 있다
- [마지막 말을 다시 표시하려면](project_manage/0005-2026_11_19-record_transcribe_edit/quick_review_design.md#1-1-마지막-말을-다-듣고-오류를-발견한-경우) 오류를 저장하지 않고 탐색을 취소한 뒤 ‘녹음 끝’에서 `Space`를 다시 누른다. 처음 단계에서 보관한 오류도 직접 고른 후보도 없다면 `Esc`로 나온 뒤 같은 범위를 다시 열 수 있다
- 탐색 중 `Esc`를 누르면 고른 회색 후보와 보관한 빨간 오류를 함께 저장하고, `Space`를 누르던 재생 위치부터 이어간다. 처음 단계의 기본 회색은 직접 고른 경우에 저장한다. 저장이 실패하면 다시 `Esc`를 눌러 같은 요청을 재시도하거나 `Backspace`로 위치를 고칠 수 있다. 재생 중에는 `N`으로 다음 조각으로 넘어가거나 `Esc`로 검수를 나간다
- 빠른 검수의 가운데 시간축에 원본 음성 스펙트로그램과 시각이 맞는 전사를 표시한다. 재생 중에는 현재 글을 강조하고, 오류 탐색 중에는 깊이별 범위 막대를 같은 축에 쌓는다. 저장한 오류는 시간축과 교정 대기에 표시한다. 오류 탐색 중에는 화면에 단어가 없는 구간에서도 아래에서 해당 전사 줄 전체를 읽을 수 있다
- 조각과 겹치지 않는 오류는 보관함의 `표시한 오류 구간`에 원본 시간으로 표시한다, 겹치는 조각은 교정 목록에 추가한다
- 조각별 검증과 교정 화면에서 `Space`는 현재 조각 재생, `N`은 다음 조각, `Esc`는 나가기다, 조각별 검증에서 `1`은 Yes 판정이며 교정 확정은 `Ctrl/Command+Enter`로도 한다
- 처음 No로 판정한 글은 앞뒤 공백만 바꿔 교정 확정할 수 없다, 원래 글이 맞았다면 `처음 판정 취소하고 다시 검수`로 돌아가 다시 듣고 Yes를 고른다
- 오류 위치를 표시한 조각은 가장 최근에 오류를 표시할 때 저장된 글을 고쳐야 교정 확정할 수 있다, 초안을 따로 저장해도 비교하는 글은 유지한다, 앞뒤 공백만 바꾼 글은 확정할 수 없고 본문 안의 띄어쓰기를 고친 글은 조각 전체를 들은 뒤 확정할 수 있다
- 표시한 범위가 일부만 겹쳤거나 이 조각의 글이 맞았다면 `이 조각의 오류 판정 해제`를 누른다, 저장한 글과 원본 시간으로 기록한 오류 구간은 남고 학습 대기열에는 추가되지 않는다
- 잘 안 들리거나 잘린 구간은 확인하지 않고 남긴다, 재생할 수 없는 첫 조각도 건너뛰어 다음 조각을 확인할 수 있다
- 조각별 검증과 교정에서는 원본 조각 전체를 끝까지 재생한 뒤 확인할 수 있다, 저장이 실패하면 현재 조각에 남는다
- 일반 편집과 초안 저장은 정답을 만들지 않는다. 저장된 글과 같으면 초안 저장 버튼은 꺼지고 기존 검증은 유지된다
- 한 구간의 초안과 교정문은 UTF-8 기준 32,768바이트까지 저장한다. 공백만 있거나 한도를 넘으면 입력을 그대로 두고 저장과 확정을 막는다. 입력을 고치면 같은 수정본에서 이미 완료한 재생은 유지된다
- 초안 저장으로 수정본이 바뀌면 다시 들어야 한다, 수정 목록에서 재생 후 편집하고 곧바로 확정하는 경우에는 한 번의 재생으로 충분하다
- `desktop-whisper` 빌드에서 공식 Whisper small 모델이 준비되면 사람이 확인한 전사와 해당 음성 구간으로 CPU에서 자동 학습한다. 받아쓸 때 저장한 녹음의 언어로 학습한다. 녹음·가져오기·전사가 시작되면 다음 계산 단계에서 양보한다. 모바일과 엔진이 없는 빌드는 대기열을 유지한다
- 음성, 글, 검증 결과는 이 기기에 남는다, 휴대폰에서 보내기로 고른 녹음의 음성과 글만 같은 네트워크의 데스크톱으로 직접 보낸다, 인터넷 서버로 보내는 기능과 연합학습은 구현하지 않았다, 첫 실행 안내는 언제든 다시 연다
- 휴대폰에서는 듣기와 글 확인, 보내기만 한다, 오류 표시와 검수, 교정은 데스크톱에서 한다
- 데스크톱은 받은 글을 자동 전사문으로 저장한다, 휴대폰에서 확인했더라도 데스크톱에서 다시 듣고 확정하기 전에는 학습 대기열에 들어가지 않는다
- 글이 없는 녹음을 받으면 데스크톱에서 받아쓸 수 있다, 음성과 글, 글의 언어, 제목이 같은 녹음을 다시 받으면 새로 만들지 않고 먼저 저장한 녹음을 연다

## 2. 구조
```mermaid
graph LR
  User[사용자] --> UI[Leptos 화면, WASM]
  UI -->|Tauri IPC, main 로컬 창만| Host[Tauri 창과 파일 선택, 모델 내려받기]
  Host -->|HTTPS GET, Range 이어받기| Model[고정한 Hugging Face 모델 주소]
  Host -->|LibraryService, 선택한 파일 또는 문서 스트림| Runtime[기기 안 Rust 작업]
  Runtime -->|기본 마이크 입력과 디코딩| Audio[앱 소유 16kHz mono PCM16 WAV]
  Runtime -->|수정본, 검증, 대기열 transaction| DB[SQLite 하나]
  Runtime -->|16kHz mono f32, Transcriber| ASR[선택한 Whisper small 엔진]
  ASR -->|밀리초 구간, 자동 전사문, 선택적 DTW 시간| Runtime
  Phone[휴대폰에서 실행한 같은 앱] -->|같은 네트워크의 암호화 TCP, 두 사람이 동의한 녹음 하나| Runtime
```
- `crates/seamone-core`: 음성 구간, 자동 전사문, 수정본, 실제 Yes/No 판정, 정답 snapshot, 학습 적격 조건과 검토 화면의 상태 전이, 화면과 native가 함께 쓴다
- `crates/seamone-asr`: 기존 `Transcriber` interface와 시험용 `FakeTranscriber`, `whisper` feature의 실제 엔진, 시험용 전사문은 제품 화면에 넣지 않는다
- `crates/seamone-runtime`: `LibraryService`가 CPAL 마이크, 입력 디코딩, WAV 보관, SQLite migration, 받아쓰기, 재생 증거, 검수 저장과 학습 대기열을 소유한다, Store와 raw mutate는 crate 밖에 공개하지 않아 host가 Store를 직접 바꿀 수 없다
- runtime의 비공개 `playback_evidence`는 현재 조각과 revision의 음성을 준비하고 `player`에 한 session을 둔다, 비공개 `output`의 Renderer가 CPAL callback의 장치 시계로 출력 완료를 확인한 범위만 `PlayedRun`으로 보내고 `Heard`가 합집합을 만든다, 조각 전체를 덮은 session만 `AuthorizedReview`를 발급한다, `Store::mutate`는 이 승인 값의 불변 요청만 저장한다, Yes와 No 판정 및 교정 확정은 이 증거를 요구하며 초안 저장과 오류 표시 해제, 검증 취소는 재생 없이 승인한다
- runtime의 비공개 `nearby`는 데스크톱 찾기와 녹음 전송을 맡는다, 보내는 쪽은 `LibraryService::handoff_bundle`이 돌려주는 읽기 전용 `HandoffStream`을 읽고, 받는 쪽은 묶음 전체를 검사한 뒤 보관함에 저장한다, 묶음과 메시지의 모양은 core의 `handoff`와 `nearby`에 있다
- `VerifiedText`의 필드는 core의 검수 전이 밖에서 직접 조립하지 못하고 getter로 읽는다. DB와 IPC의 JSON 모양을 유지하기 위해 Deserialize는 남긴다. 따라서 타입의 필드 비공개만으로 저장 권한을 보장하지 않으며 Store의 확인 전사 쓰기와 학습 대기열 삽입 위치도 검사한다
- `desktop/Makefile`은 데스크톱 빌드와 개발 실행을, `phone/Makefile`은 Android 개발 APK와 iOS 시뮬레이터 빌드를 맡는다. 두 진입점은 `app/src-tauri`와 `app/ui`를 공유한다
- `app/src-tauri`는 신뢰할 창과 command 권한, 파일 dialog, mobile 문서 URI 접근과 해제, clipboard와 Tauri 이벤트, 데스크톱의 모델 내려받기를 맡고 `LibraryService`를 호출한다. Android 문서 스트림에서 앞뒤로 이동할 수 없으면 runtime이 1 MiB씩 임시 파일로 복사한 뒤 디코딩한다. 다음 블록을 읽기 전에 창이 열려 있는지 확인한다
- 호스트는 공용 IPC 목록에서 Tauri 진입 함수를 생성한다. 진입 함수가 명령별 요청 타입으로 JSON을 읽고 창을 확인한 뒤 구현 함수를 호출한다. 구현 함수에 공용 타입 밖의 인자를 추가하거나 원본 Tauri 요청을 받도록 바꾸면 컴파일에서 거절된다
- `app/ui`: 빠른 검수, 조각별 검증, 교정, 일반 편집 화면, 빠른 검수와 검증·교정은 runtime의 재생 상태를 조회한다, 빠른 검수는 preview session으로 원본을 최대 30초씩 이어 재생하며 확인 전사를 만드는 증거는 발급받지 않는다
- `client/`는 설치된 기본 모델과 LoRA 텐서 구조가 공통 라운드와 일치하는지 확인한다. `server/`는 다른 기본 모델, LoRA 구조, 이미 지난 라운드의 업데이트를 집계에서 구분하는 범위 검사를 맡는다
- `crates/seamone-fl-contract/`는 양쪽이 사용하는 기본 모델·LoRA 구조의 식별자와 라운드 키만 정의한다. 이 패키지에는 음성·전사·사용자 확인 상태가 들어가지 않는다. 제품 앱은 서버와 통신하지 않는다. 보안 집계는 [공개 자료 시험](#3-7-공개-자료로-보안-집계-결과-확인)에서만 실행한다
- [`research/`](research/)에는 Deep Research 결과를 Markdown으로 보관한다
- [`model_eval/`](model_eval/README.md)은 PyTorch로 전사 모델의 CER과 LoRA 학습을 검증한다. 앱은 Python을 포함하지 않고 평가용 adapter를 활성화하지 않는다
- `model_eval/`의 직접 삭제 API는 `seamone_research/cache.py`의 `remove_inside`에 모은다. 이 함수는 HF_HOME 아래 전용 eval-raw/seamone_eval cache 안에서 root의 자식만 삭제하고 공유 HF_HOME/hub와 root 밖의 symlink를 거절한다. manifest 파일 삭제는 기존 missing_ok 동작을 유지한다
- UI는 HTML audio·video node와 media API로 소리를 내지 않는다, UI Cargo의 HtmlAudioElement·HtmlMediaElement feature를 제거했으며 Cargo 경계 검사가 별칭·platform·optional feature 전달의 재도입을 거절한다, Leptos의 tachys가 media binding을 간접 활성화하므로 타입 자체가 compiler에서 사라지지는 않는다, 구조 검사는 제품 UI Rust와 index.html의 media 타입·tag, audio/video literal, data:audio/data:video URL과 명시적인 media JavaScript도 거절하며 iframe·embed·object도 허용하지 않는다, 임의의 동적 JavaScript를 격리하는 sandbox는 아니다
- 재생 확인은 1배속 출력 callback에 제출한 모든 source sample의 버퍼 끝이 장치 시계를 지난 상태다, 일시 정지와 되감기, 앞으로 넘긴 뒤 빈 구간을 다시 듣는 것을 허용한다, macOS의 device, stream 지연과 safety offset, Windows의 stream 지연과 장치 period를 CPAL의 playback 시각에 더하며 ALSA는 CPAL이 읽은 get_delay를 쓴다, 지연 조회 실패와 장치 오류, 잘못된 시각은 session 전체를 무효로 하며 처음부터 다시 열어야 한다, OS mute나 실제 사람의 청취는 확인할 수 없다, 앱에 별도 음량 조절은 없다

### 2-1. 데이터와 저장
- native가 앱 데이터 폴더의 `seamone.sqlite3`와 `audio/<UUID>.wav`를 소유한다, 화면에서 임의 파일 경로를 넘겨 읽을 수 없다
- 마이크와 파일은 채널을 평균해 mono로 합치고 8–192kHz 입력을 저역통과한 뒤 16kHz PCM16 WAV로 저장한다. 16kHz mono PCM16 WAV의 샘플 값은 그대로 복사한다. MP3와 AAC-LC M4A는 Symphonia로 디코딩한다
- 녹음 thread가 CPAL Stream을 열고 닫는다. 입력 callback은 크기가 고정된 queue에 샘플을 보내고, thread는 이를 앱 소유의 임시 WAV에 기록한다. 녹음 또는 파일 디코딩·저장 동안 기존 학습 foreground gate를 공유한다
- 보관함은 WAV를 복사하고 SHA-256을 계산하는 동안 다른 녹음의 목록 조회를 허용한다. 파일을 가져올 때는 디코딩한 표본 65,536개마다, 복사와 해시 계산 때는 1 MiB마다 창의 접근 권한을 확인한다. SQLite에 녹음 정보를 추가하기 직전에도 다시 확인한다. 저장이 취소되거나 실패하면 새로 만든 WAV를 정리한다
- 녹음마다 엔진과 모델 metadata를 보관한다, 자동 전사문과 사용자가 편집한 글은 별도 칸이다
- [긴 녹음 전사](crates/seamone-asr/src/recording.rs)는 한 번에 최대 60초씩 원본에서 읽는다. 발화 감지기를 쓰면 앞뒤 문맥을 포함해 최대 22초씩 먼저 살핀 뒤, 감지한 구간만 전사한다. 한 구간이 60초를 넘으면 그 안에서 나눈다. 감지기가 없으면 처음부터 60초씩 읽는다. 전사문과 단어 시각에 각각 원본 시작 시각과 시작 표본 번호를 더한다
- 모든 구간이 성공해야 전사문을 한꺼번에 저장한다. 한 녹음에 최대 10,000조각을 저장하며 UTF-8 기준으로 전체 전사문은 2 MiB, 한 조각은 32 KiB까지 허용한다. 한도를 넘거나 끝이 시작보다 이르거나 시작 시각이 앞 조각보다 이르면 다음 구간을 읽지 않고 중단한다. 시작 시각이 같거나 두 구간이 겹쳐도 시작 순서가 맞으면 저장한다. 실패한 녹음은 보관함에서 처음부터 다시 전사할 수 있다
- 데스크톱의 Whisper에는 한국어를 지정한다. 60초 넘게 말이 이어지거나 발화 감지기 없이 전사하면 구간 경계가 단어 중간에 놓일 수 있다. 합성 회의 시험은 원본의 시간 위치와 저장을 확인한다. 실제 긴 회의에서 단어가 빠지거나 반복되는 정도는 아직 측정하지 않았다
- native는 `Transcriber`가 반환한 줄의 밀리초 범위를 16kHz 원본 샘플 범위로 변환한다. Whisper small의 DTW token 시각은 실제 디코딩된 텍스트와 일치하고 줄 범위 안에서 순서가 맞을 때 함께 저장한다
- 여러 글자로 된 token, UTF-8이 나뉜 token, grapheme에 걸친 token은 확인 가능한 시간 범위를 공유한다. 타이밍이 없는 기존 데이터나 사람이 수정한 글은 전사 줄 전체의 범위로 표시한다
- 재생은 파일에서 해당 구간만 seek해 읽는다, 시작을 포함하고 끝을 제외하는 최대 60초 WAV를 만들어 제한된 IPC 응답으로 보낸다
- `get_recording_playback`은 녹음 ID, 녹음 revision, 원본 표본 범위를 받아 WAV를 돌려준다, 빠른 검수의 스펙트로그램 분석에 쓰며 소리를 내거나 학습에 필요한 재생 증명을 발급받지 않는다
- 빠른 검수의 `save_error_marks`는 요청 ID, 녹음 ID와 revision, 원본 샘플 범위 목록 `ranges`와 그 범위에 표시할 화자 `speaker`를 받는다. `speaker`가 없으면 모든 화자에 표시한다. 한 번에 여러 화자를 고르면 나머지 화자의 `ranges`와 `speaker`를 같은 요청의 `others` 목록에 넣는다
- 한 요청에 든 모든 화자의 표시는 한 SQLite transaction에서 저장한다. 한 화자의 저장이라도 실패하면 오류 표시, 조각의 검수 상태와 학습 대기열을 모두 요청 전으로 되돌린다
- 표시한 범위와 겹치는 조각 가운데 고른 화자의 조각을 교정 대상으로 바꾸고 기존 학습 자격을 거둔다. 앞서 기록한 샘플을 새 요청으로 다시 표시해도 다시 교정 대상으로 올린다. 고른 화자의 전사가 녹음에 없으면 요청을 거절한다
- 이미 표시한 샘플은 같은 화자에 다시 표시해도 중복 저장하지 않는다. 모든 화자에 한 표시와 한 화자에 한 표시는 따로 저장한다. 같은 요청 ID와 내용으로 재전송하면 처음 저장한 결과를 유지하고, 같은 ID로 다른 내용을 보내면 거절한다
- 기존 단일 범위 저장 명령 `save_error_mark`와 페이지 조회 명령 `get_error_marks`도 쓸 수 있다. 오류 범위를 저장할 때 조각의 원본 시간, 자동 전사문, 편집한 글, 기존 Yes/No 판정을 보존한다
- 조각 목록은 한 응답에 최대 32개, 각 글은 최대 32KB, 녹음 전체의 편집 글은 최대 2MB다
- 검증 요청은 event ID, 조각 ID, 정확한 revision, 동작을 담는다, 같은 event의 재전송은 같은 결과를 돌려주며 다른 내용이나 오래된 revision은 오류다
- 화면과 Tauri는 `save_review`의 요청·응답 타입을 공용 명령 목록에서 가져온다. JSON 최상위의 `request`와 선택 필드 `proof`를 받아 `Segment`를 반환한다
- 화면에서 Tauri를 부르는 모든 명령의 이름·요청·응답 타입은 `seamone-core::ipc`의 명령 목록에 한 번 등록한다. 화면의 호출 함수는 등록된 명령 타입만 받고, Tauri 등록과 창·플랫폼 권한 검사도 같은 목록을 쓴다
- 변경은 짧은 SQLite transaction에서 revision을 비교한 뒤 저장한다, 정답 snapshot과 대기열도 함께 저장해 일부만 남지 않는다
- 자동 글을 그대로 맞다고 한 정답과 수정 후 확인한 정답은 출처를 구분한다, 편집이나 검증 취소는 그 수정본의 정답과 대기열을 무효화한다
- 학습 시작과 결과 공개 직전에 현재 수정본, 녹음 revision, 원본 존재와 SHA-256을 다시 검사한다, 원본 읽기 실패는 복구 뒤 재시도하며 바뀐 수정본은 제외한다
- 대기열 claim은 소유자와 5분 lease를 사용한다, 보관함을 다른 연결로 열었다는 이유로 진행 중인 claim을 되돌리지 않는다, 만료한 claim만 회복한다
- Whisper small의 출력 가중치 W를 고정하고, 검수한 전사를 한 토큰씩 입력해 다음 토큰의 교차 엔트로피 기울기를 구한다. 출력 가중치에 더할 값은 B(PW)다. P는 모든 기기에 같은 네 줄의 고정 행렬이고 B만 한 번 갱신한다. 기존 인코더 LoRA와 따로 평가할 실험 후보다
- 학습은 구간 전체가 한 번에 들어갈 때만 한다. Whisper의 30초 입력창이나 토큰 한도를 넘으면 구간을 자르지 않고 해당 버전을 보류한다. 녹음 길이와 검수 가능 길이는 그대로다
- 어댑터 파일은 보관함의 `speech-adapters`에 두며, SHA-256으로 이름을 정한다. 파일에는 어댑터와 함께 학습을 시작할 때 설치돼 있던 어댑터 버전을 적고, 버전이 없는 파일은 라운드에 쓰지 않는다. 저장을 마치고 유효한 claim을 가진 작업만 대기열에 식별자를 기록한다. 검수 취소나 수정으로 참조가 사라진 파일은 다시 열 때 정리한다. 받아쓰기 모델은 그대로 유지한다
- 기기 안에서 저장한 변경분을 읽을 때마다 원본 음성과 어댑터의 해시, 녹음과 전사의 버전, 현재 검수 상태를 확인한다. 재시도 전 확정을 취소하거나 전사문을 고치면 이전 변경분은 사용할 수 없다. 다시 확인한 구간이 같은 가중치를 만들어도 새 버전에만 자격이 있다
- 로컬에서 변경분을 넘기는 동안 다른 연결은 검수 상태를 쓸 수 없다. 이 구간에서는 기기 안의 짧은 처리만 한다
- 기기와 서버는 `seamone-fl-contract`에서 같은 라운드 조건을 읽는다. 기준 모델과 어댑터 구조의 SHA-256, 설치된 어댑터 버전, 라운드 번호, 계수 개수, 참가자 수와 마감 시각이 모두 일치해야 한다. 어댑터 버전은 그 버전을 배포한 라운드 번호이고 처음 어댑터는 0이다. 기기는 설치된 버전을 보관함의 `adapter_version` 설정에서 읽고, 설정이 없으면 0으로 본다. 앱은 어댑터 파일에 기준 버전을 저장하기만 하고, 변경분을 평가하거나 제출하는 기능은 아직 없다. [공개 자료 시험](#3-7-공개-자료로-보안-집계-결과-확인)은 평가할 때와 제출 직전에 파일에 적힌 버전이 지금 설치된 버전과 같은지 확인하고, 다르면 그 결과로 어느 라운드에도 참여하지 않는다. 앱에 제출 기능을 넣을 때도 같은 확인을 거쳐야 한다. 새 버전에서 같은 구간을 자동으로 다시 학습하는 기능은 아직 없다. 배포된 어댑터를 기기에 설치하고 이 설정을 바꾸는 기능은 아직 없다. 기기는 저장 전에 유한한 계수만 허용한다. 참여 시점과 보호 처리 직전에 크기와 기한을 확인한다. 서버는 마감을 확인한 라운드를 디스크에 기록해 시계가 뒤로 가도 다시 열지 않는다
- `seamone-server`는 전용 로컬 폴더에 라운드별로 각 참가자에게 배정한 번호마다 한 건만 저장한다. 같은 내용으로 다시 제출하면 기존 접수를 알리고 다른 내용이면 거절한다. 접수는 [참가자 확정](server/src/cohort.rs)을 마친 라운드에서만 시작하고, 그때 정한 명단과 마감을 끝까지 쓴다. 라운드 기록에는 명단을 확정했는지도 적으므로, 명단 없이 시작한 라운드는 보안 집계로 열리지 않는다. 모든 참가자의 접수가 있고 기기들이 공개한 마스크 seed로 저장된 값의 마스크가 모두 벗겨질 때만 [합계](server/src/secure_sum.rs)를 만든다. [공개 자료 시험](#3-7-공개-자료로-보안-집계-결과-확인)에서만 기기 서명과 Flower 보안 집계를 이 저장소에 연결한다. 앱은 변경분을 보내지 않는다
- `seamone-client`의 [송신 보관함](client/src/outbox.rs)은 라운드마다 노이즈를 더한 정수와 처음 만든 요청을 보내기 전에 기기 디스크에 저장한다. 정수 파일에는 라운드 조건, 참가자 명단과 번호, 검수 기록의 해시를 함께 적는다. 개별 평가를 거쳐 저장한 정수가 없거나 이 기록이 다르면 요청을 저장하지도 돌려주지도 않는다. 정수를 저장하기 전에 노이즈를 뽑았다는 표시를 `.drawn` 파일로 먼저 남긴다. 표시나 요청이 있는데 정수 파일이 없으면 노이즈를 다시 뽑지 않고 손상으로 거절한다. 표시만 남기고 프로세스가 끝난 때도 같다. 프로세스를 다시 시작해도 검수, 원본, 어댑터와 라운드 조건이 저장할 때와 같으면 같은 요청만 다시 보낸다. 하나라도 바뀌었거나 마감이 지났으면 정수와 요청을 지우고 그 라운드에 다시 참여하지 않는다. 파일과 폴더는 소유자만 읽고 쓴다
- 변경분은 두 번 평가한다. 두 평가는 언어와 지표별 오류 수를 비교하고, 한 묶음이라도 오류가 늘거나 측정하지 못하면 탈락시킨다. 판정 기록에는 버전과 오류 수만 남기고 음성과 전사문은 남기지 않는다
  - [기기의 개별 평가](client/src/evaluation.rs)는 설치된 어댑터와 여기에 자기 변경분만 더한 후보를 학습에 쓰지 않은 확인 자료로 비교한다. 통과한 변경분만 송신 보관함에 넣을 수 있다. 탈락한 기기를 뺀 인원이 최소 참여 인원보다 적으면 [서버](server/src/cohort.rs)는 아무것도 받지 않고 라운드를 끝낸다
  - [서버의 합산 평가](server/src/release.rs)는 보안 집계한 합의 평균을 설치된 버전에 더해 별도 후보로 저장하고 서버의 정답셋으로 비교한다. 합은 위의 접수 저장소가 만든 것만 받고 밖에서 계산한 숫자는 받지 않는다. 통과한 후보만 다음 버전으로 설치한다. 탈락하면 기존 버전을 유지한다. 같은 후보를 다시 평가하기 시작하면 이전 승인은 무효가 되고, 다시 통과해야 설치할 수 있다. 평가마다 시작할 때 순번을 저장하고, 여러 평가가 겹치면 가장 나중에 시작한 평가만 후보를 승인하거나 측정 실패로 기록한다. 오류가 늘었다는 판정은 먼저 시작한 평가가 늦게 내도 기록하고, 그 후보는 다시 평가하지 않는다. 서버는 같은 후보의 평가가 하나라도 진행 중이면 설치를 거절한다. 이미 통과한 후보는 남은 평가가 오류 증가 없이 모두 끝난 뒤에 설치할 수 있다. 평가하던 프로세스가 중단되면 그 평가는 더 이상 설치를 막지 않는다. 설치나 설치 기록이 실패하면 바로 이전 버전을 다시 설치하고, 설치하다 프로세스가 중단되면 다음에 시작할 때 이전 버전을 다시 설치한다
- 어댑터는 고정 행렬 A(위의 PW)와 학습하는 행렬 B의 곱이다. 모든 기기의 A가 같아서 B의 평균이 실제 가중치 변화의 평균과 같다. A와 B를 모두 학습하면 두 행렬을 각각 평균한 뒤 곱한 값이 기기별 곱의 평균과 달라지므로 이 합산 방식을 쓸 수 없다
- 두 평가의 채점기는 인터페이스만 있다. 실제 Whisper에 후보를 적용해 언어별 오류율, 이름과 숫자 누락을 세는 채점기는 아직 없다

### 2-2. 음성 입력 IPC

- 앱에 포함된 `main` 창의 로컬 화면에서만 아래 명령을 쓴다. 화면은 파일 경로나 음성 버퍼를 보내지 않는다
- `import_audio({})`는 native 파일 선택기를 연다. 선택을 취소하면 `null`, 저장하면 기존 `RecordingInfo`를 반환한다
- `get_capture_status({})`는 `state`로 상태를 반환한다. 모바일은 `unavailable`이다. 데스크톱은 `idle`, `starting`, `recording`, `limit_reached`, `interrupted`, `finishing`, `failed` 중 하나다. 진행 중인 세션에는 `session_id`가 있고, 녹음 중과 중단 상태에는 `elapsed_seconds`가 있다. 중단은 `reason`, 시작이나 복구가 불가능한 오류는 `message`를 함께 반환한다
- `get_model_download({})`는 모델 내려받기 상태를 `state`로 반환한다. `unavailable`(엔진이 없는 설치본과 모바일), `missing`, `downloading`, `paused`, `waiting_for_network`, `failed`, `verifying`, `ready` 중 하나다. 내려받는 중의 상태에는 `received`와 `total` 바이트가 있고 `failed`에는 `reason`이 있다. `control_model_download({ action })`은 `start`, `pause`, `cancel`을 받아 바뀐 상태를 반환한다. 화면은 주소나 저장 경로를 보내지 않는다
- 데스크톱의 `start_recording({})`은 세션을 만들고 현재 상태를 반환한다. `finish_recording({ sessionId, save })`는 해당 세션을 마무리한다. `save: true`면 `RecordingInfo`, `save: false`면 `null`을 반환한다. 동시에 하나만 녹음할 수 있고 이전 세션의 종료 요청은 거절한다. 저장에 실패해도 완성된 음성을 같은 세션에서 다시 저장하거나 취소할 수 있다

### 2-3. 음성 출력 IPC
- 조각과 녹음의 재생 준비, 재생 제어, 상태 조회에 쓰는 다섯 명령은 공용 명령 목록에서 요청과 응답 타입을 정한다. 화면의 공개 호출 함수는 이 명령에 공용 타입만 받는다
- 아래 명령은 `main` 로컬 창에서만 쓴다, 모든 위치는 녹음 원본의 16kHz sample 절대 위치이고 범위는 시작 포함, 끝 제외다
- `get_playback({ segmentId, revision })`은 현재 조각 전체의 WAV와 `session`, `segment_id`, `revision`을 반환한다, 아직 재생하지 않으며 이전 session과 증거를 버린다
- `play_recording({ recordingId, revision, range })`은 검수 증거를 만들지 않는 미리 듣기를 시작하고 Status를 반환한다, 이전 session은 닫는다, 빠른 검수의 30초 연속 재생과 절반 듣기가 이 명령을 쓴다
- `control_playback({ session, action })`은 `action.kind`의 `play`, `pause`, `seek`, `stop`을 받고 Status를 반환한다, `seek`는 절대 위치 `at`을 함께 받으며 현재 구간 밖을 거절한다, `stop`은 장치를 닫고 확인된 범위를 유지해 다시 `play`할 수 있게 한다, 다른 session의 조작은 거절한다
- `get_playback_status({})`는 `session`, `state`, `position`, `heard`, `error`를 반환한다, state는 `idle`, `ready`, `playing`, `paused`, `finished`, `failed`다, 끝 위치여도 건너뛴 구간이 남으면 heard는 false다, UI가 보내는 완료 명령은 없다
- 데스크톱의 출력 thread가 CPAL stream을 소유한다, 출력 callback은 미리 준비한 음성과 고정 크기 queue를 쓰고 lock과 할당을 하지 않는다, 장치 buffer 시각이 거꾸로 가거나 playback 시각이 callback보다 앞이면 오류다, 벽시계를 기다려 증거를 만들지 않는다
- Android와 iOS의 `play_recording`은 검수 증거를 만들지 않는 미리 듣기 출력만 쓴다, 휴대폰에서 들은 범위는 검수에 쓰지 못한다

### 2-4. 휴대폰에서 데스크톱으로 보내기
휴대폰이 보내고 데스크톱이 받는다. 중간 서버는 없다. 데스크톱은 `받기 켜기`를 누른 동안만 연결을 기다린다.

1. 찾기: 휴대폰이 UDP 47823으로 질문을 보내고, 받기를 켠 데스크톱이 이름과 TCP port를 답한다. 질문은 multicast 239.255.71.83과 휴대폰이 속한 /24 대역의 주소마다 보낸다. multicast를 막는 공유기가 있고 iOS는 별도 허가를 받은 앱만 multicast를 보낼 수 있기 때문이다. 두 기기는 상대 주소가 자기 네트워크 인터페이스의 서브넷 안에 있을 때만 질문, 답, 연결을 받는다. VPN 같은 point-to-point 인터페이스는 같은 네트워크로 세지 않는다
2. 번호 비교: 휴대폰이 TLS 1.3으로 연결하면 두 기기가 그 연결에서 계산한 여섯 자리 번호를 보여 준다. 중간에 다른 기기가 끼면 두 번호가 달라진다. 휴대폰은 사람이 번호를 확인한 뒤에 녹음 제목과 길이를 보낸다
3. 수락: 데스크톱이 제목, 길이, 글의 줄 수를 보여 준다. 사람이 `받기`를 눌러야 휴대폰이 음성을 보낸다. 거절하면 보내지 않는다
4. 저장: 데스크톱은 앱 데이터 폴더의 임시 파일에 음성을 받는다. 묶음의 길이와 SHA-256, 글의 구간이 모두 맞으면 저장할 준비가 됐다고 휴대폰에 알린다. 휴대폰에서 취소하지 않았으면 휴대폰이 저장하라고 답하고, 데스크톱은 이 답을 받은 뒤에만 보관함에 저장하고 결과를 알린다. 취소, 연결 끊김, 손상, 알린 길이를 넘는 바이트가 있으면 임시 파일을 지우고 보관함을 바꾸지 않는다

- 취소는 저장하라는 답이 오가기 전까지 할 수 있다. 휴대폰은 답을 보낼 때, 데스크톱은 답을 받을 때 상태가 `saving`으로 바뀌고 그 뒤의 취소는 오류를 돌려준다. 저장하는 중에 연결이 끊기면 휴대폰은 결과를 모른다고 알리며, 같은 녹음을 다시 보내도 데스크톱에는 하나만 남는다
- 묶음(`.seamone`)에는 16kHz 음성과 지금 저장된 글, 글의 언어, 제목이 들어간다. 언어가 없는 글도 받아서 읽고 고칠 수 있지만, 데스크톱은 언어를 추측해 채우지 않으므로 그 글은 정답으로 확정할 수 없다. 확인 전사, Yes/No 판정, 오류 표시, 학습 자격은 넣지 않는다
- 데스크톱은 한 번에 휴대폰 한 대의 녹음 하나를 받는다. 상대 기기가 30초 동안 응답하지 않거나 사람이 5분 동안 고르지 않으면 전송을 끝낸다
- 기기를 등록해 두지 않는다. 연결 열쇠는 데스크톱에서 받기를 켤 때마다 새로 만들므로 보낼 때마다 번호를 비교한다
- 두 기기가 같은 IPv4 서브넷에 있어야 한다. 서브넷이 /24보다 넓고 두 기기의 /24 대역이 다르면 multicast가 통해야 찾을 수 있다. 기기 사이 통신을 막는 손님용 Wi-Fi에서는 찾지 못한다
- 휴대폰 화면이 쓰는 명령은 `find_desktops({})`, `start_handoff({ desktopId, recordingId, revision })`, `confirm_handoff({ session })`, `cancel_handoff({ session })`, `get_handoff_status({})`다. 상태의 `step.state`는 `connecting`, `comparing`, `waiting`, `sending`, `saving`, `saved`, `declined`, `cancelled`, `failed` 중 하나다
- 데스크톱에만 있는 명령은 `start_receiving({})`, `stop_receiving({})`, `get_receive_status({})`, `answer_handoff({ session, accept })`다. 상태의 `visit.step.state`는 `comparing`, `offered`, `receiving`, `saving`, `saved`, `declined`, `cancelled`, `failed` 중 하나다. `stop_receiving`은 이미 시작한 저장을 마친 뒤 마지막 상태를 돌려주고, 화면은 그 상태에 저장된 녹음이 있으면 보관함을 새로 불러온다. Android와 iOS 앱에는 이 명령과 검수·교정 명령을 등록하지 않아 화면 밖에서 호출해도 거절된다
- `make test`는 이 전송을 같은 컴퓨터의 loopback 주소에서 보관함 두 개로 시험한다. 거절, 저장 직전까지의 취소, 연결 끊김, 손상, 길이 초과, 다른 네트워크의 기기, 다시 보내기 뒤의 보관함과 임시 파일을 확인한다

## 3. 실행과 검증
### 3-1. 준비
- 구조 검사는 Python 3.11 이상을 사용한다, CI는 Python 3.12에서 Cargo/Ruff의 TOML lint 설정까지 검사한다
- `make test`의 보안 집계 시험에는 uv와 Python 3.12가 필요하다. uv가 [버전을 고정한 시험용 패키지](scripts/secagg-requirements.txt)를 별도 환경에 준비한다. 앱에는 Flower를 포함하지 않는다
- `rustup`을 설치한 뒤 레포 맨 위에서 `make install`을 실행한다, `rust-toolchain.toml`의 Rust와 고정한 tauri-cli, Trunk를 설치한다
- 로컬 데스크톱 실행에는 해당 OS의 Tauri 개발 환경이 필요하다, 설치 파일은 로컬에서 만들지 않는다
- Linux 빌드에는 ALSA 개발 패키지(`libasound2-dev`)가 필요하다. macOS는 `Info.plist`의 마이크 사용 목적을 표시하고 처음 녹음할 때 시스템 권한을 요청한다
- 기본 실행은 `make dev`다. 기본 feature에는 ASR 엔진이 없어 기존 전사를 열 수 있고 새 받아쓰기 버튼은 비활성화되며 모델을 내려받지 않는다

### 3-2. offline Whisper small
공식 모델은 [고정한 whisper.cpp 모델 저장소](https://huggingface.co/ggerganov/whisper.cpp/tree/80da2d8bfee42b0e836fc3a9890373e5defc00a6)의 `ggml-small.bin`이다.
- SHA-256은 `1be3a9b2063867b937e64e2ec7483364a79917e157fa98c5d94b5c1fffea987b`다, 내려받은 뒤와 엔진이 불러올 때 확인한다
- 데스크톱 호스트가 앱을 열 때마다 앱 데이터 폴더의 `models/ggml-small.bin`을 확인한다. 없으면 [고정한 주소](https://huggingface.co/ggerganov/whisper.cpp/resolve/80da2d8bfee42b0e836fc3a9890373e5defc00a6/ggml-small.bin)에서 `ggml-small.bin.part`로 내려받는다. 크기가 487,601,967 바이트가 되면 `ggml-small.bin`으로 이름을 바꾸고 runtime이 SHA-256을 확인한 뒤 경로를 저장한다. 해시가 다를 때만 그 파일을 지우고, 경로 저장처럼 다른 이유로 실패하면 파일을 남겨 `다시 시도`에서 다시 확인한다. 확인이 끝나기 전에 앱이 꺼지면 다음 실행에서 다시 확인한다. 받아쓰기는 호스트가 확인을 마쳤다고 알린 뒤에만 열린다
- 이어받을 때마다 고정한 주소에 다시 요청하고 `Range`로 받은 곳부터 받는다. 서버가 범위를 무시하면 처음부터 다시 받는다. 연결이 끊기거나 30초 동안 데이터가 오지 않으면 `waiting_for_network`로 바꾸고 5초마다 다시 시도한다. 404 같은 응답은 다시 시도하지 않고 실패로 알린다. Hugging Face는 고정 주소에서 내려받기 서버로 redirect한다(2026-12-17 확인 때 `us.aws.cdn.hf.co`). 호스트는 `huggingface.co`, `hf.co`와 그 하위 도메인의 HTTPS 주소로만 10번까지 따라가고, 그 밖으로 넘기면 실패로 알린다. 이어받을 때 `206` 응답의 `Content-Range`가 받은 위치부터 파일 끝까지, 전체 487,601,967 바이트를 가리키지 않으면 받은 부분을 버리고 처음부터 받는다. 처음 요청에 `206`이 오면 실패로 알린다
- 프록시는 `HTTPS_PROXY` 같은 환경 변수만 따른다. OS의 프록시 설정과 OS 인증서 저장소는 읽지 않고, 내장한 공개 루트 인증서로 TLS를 확인한다. 회사망처럼 자체 인증서로 TLS를 가로채는 망에서는 내려받기가 실패한다
- 보관함 조회에 실패하면 `보관함 다시 불러오기`를 누른다. 첫 조회가 성공해야 이 설치본의 엔진 지원 여부를 알 수 있다. 이전에 불러온 목록이 있으면 그대로 표시한다
- 받아쓰기에 실패하면 오류 안내를 확인한다. 모델 파일에 문제가 있으면 앱을 다시 열어 모델을 다시 확인하고 내려받은 뒤 `같은 녹음 다시 받아쓰기`를 누른다. 새로 녹음하거나 파일을 다시 가져올 필요가 없다
- 저장한 글이나 오류 표시를 읽지 못하면 저장한 글 화면에서는 `수정본 새로 불러오기`, 빠른 검수에서는 `교정 목록 다시 불러오기`를 누른다. 같은 녹음에서 마지막으로 읽은 수정본은 다시 조회할 때까지 읽기 전용으로 남는다. 이미 전사를 마친 녹음은 인식된 글이 0개여도 다시 받아쓰지 않는다
- 실제 데스크톱 엔진 실행 명령은 `make dev CARGO_FEATURES=desktop-whisper`다, 현재 엔진은 CPU 경로를 쓴다
- macOS Command Line Tools에서 C++ `<array>` header를 찾지 못하면 설치된 SDK의 header를 이 명령에만 지정한다
```sh
CXXFLAGS="-isystem $(xcrun --sdk macosx --show-sdk-path)/usr/include/c++/v1" make dev CARGO_FEATURES=desktop-whisper
```
- 모델 파일은 가져온 음성과 별도다, 이 연구의 PyTorch LoRA adapter는 GGML 엔진에서 불러오지 않는다

#### 한국어 공개 음성으로 CPU 전사 속도 재기
[측정 명령](crates/seamone-runtime/examples/bench_asr.rs)은 [오류율 평가 목록](model_eval/data/eval_ids.json)의 `fleurs_ko` 첫 10개를 순서대로 읽는다. 16 kHz mono PCM16 WAV를 메모리에 올린 뒤 파일명과 길이, 정규화한 샘플의 SHA-256을 확인한다. 목록의 버전, 순서 또는 음성이 다르면 측정을 시작하지 않는다. 이 표본은 한국어 낭독 158.28초다. 회의나 휴대폰의 성능은 별도로 잰다.

기본 위치는 메인 작업 사본의 `.tmp/hf/seamone_eval/fleurs_ko/`다. 첫 10개가 이미 있으면 준비 단계를 건너뛴다. 없으면 [평가 환경의 의존성](model_eval/README.md)을 준비한 뒤 저장소 루트에서 다음 명령을 실행한다. [평가용 변환 함수](model_eval/seamone_research/data.py)가 공개 한국어 시험 음성을 내려받고 200개를 변환한다.

```sh
(
  git_dir="$(git rev-parse --path-format=absolute --git-common-dir)" &&
  cd model_eval &&
  HF_HOME="${git_dir%/*}/.tmp/hf" uv run --no-sync python -c 'from seamone_research.data import prepare_audio; prepare_audio("fleurs_ko")'
)
```

경로는 절대경로나 `crates/seamone-asr` 기준으로 쓴다. 다른 폴더에 있는 동일한 표본은 `AUDIO_DIR`로 지정한다. `ENGINE=fake`는 측정 절차를 시험하고 결과에 `is_mock=true`를 붙인다. 실제 전사 성능을 재려면 위에서 지정한 Whisper small 가중치가 필요하다. 이 명령은 모델을 내려받지 않는다.

```sh
make -s --no-print-directory -C crates/seamone-asr bench-asr ENGINE=fake
make -s --no-print-directory -C crates/seamone-asr bench-asr ENGINE=fake VAD=/path/to/silero_vad.onnx
make -s --no-print-directory -C crates/seamone-asr bench-asr ENGINE=whisper-small MODEL=/path/to/ggml-small.bin DEVICE=cpu THREADS=4
make -s --no-print-directory -C crates/seamone-asr bench-asr ENGINE=whisper-small MODEL=/path/to/ggml-small.bin DEVICE=cpu THREADS=4 VAD=/path/to/silero_vad.onnx
```

- 전사 장치는 CPU만 지원한다. 기본 스레드는 1개이며 모의 전사기는 이 값만 받는다. `VAD`를 지정한 경우에만 Silero가 CPU 스레드 1개로 발화 구간을 고른다. 앱의 자동 감지 설정은 이 측정에 적용하지 않는다
- 표본 전체를 한 번 처리한 뒤 같은 순서로 세 번 잰다. 매번 감지와 전사에 걸린 시간은 `processing_secs`, 세 번의 중앙값은 `median_secs`다. 음성 읽기와 모델 초기화는 제외한다. 실행마다 선택한 구간이 달라지면 결과를 내지 않는다
- [측정 시간 한도](project_manage/0003-2026_11_19-asr_engine_speed/issue_board.md#7-할-일과-검증)는 준비 실행을 시작한 뒤 각 파일을 처리할 때마다 확인한다. 15분을 넘으면 진행 중인 측정값을 버리고 첫 5개로 준비 실행부터 다시 진행한다. `corpus_sha256`과 `requested_clips`는 처음 확인한 10개를 가리키고, `measured_clips`는 최종 측정에 쓴 개수다. 같은 개수를 사용한 결과끼리 비교한다
- `speed_x`는 측정에 쓴 파일의 원본 길이 ÷ 처리 시간 중앙값이고 `rtf`는 그 역수다. 감지 여부에 관계없이 원본 길이를 쓴다. `selected_secs`는 전사기에 전달한 길이이며 `selected_ranges`는 각 파일의 0부터 세는 샘플 구간이다. 시작점은 포함하고 끝점은 제외한다
- `peak_rss_bytes`는 macOS와 Linux에서 모델과 음성 준비까지 포함한 측정 프로세스의 최대 상주 메모리다. 5개로 다시 잴 때는 앞선 10개 실행 중의 최고치도 포함한다. 측정할 수 없으면 `null`로 둔다. 결과에는 원본 음성과 전사문을 넣지 않는다. 실제 누락 여부는 정답과 따로 대조해야 한다

#### 같은 녹음에서 언어와 발화 감지 조건을 바꿔 비교하기
[한국어 발화 구간 비교 방법](model_eval/README.md#9-한국어-발화-구간에서-언어-설정과-발화-감지-비교)에 따라 `bench-asr-regions`를 실행하면 자동 언어 감지와 한국어 지정 각각에서 Silero를 끄고 켠 결과를 비교한다. 말을 놓친 구간과 말이 없는데 글이 나온 구간을 따로 센다. 이 시험은 직접 정한 구간을 잘라 전사하므로 회의 전체를 연속으로 처리할 때의 성능은 별도로 측정한다.

#### 긴 녹음의 전사 경계에서 빠지거나 반복된 글 찾기
[긴 녹음 평가 명령](model_eval/README.md#11-3-wav를-나눠-읽으며-전사와-채점을-함께-실행하기)인 `bench-asr-boundaries`는 WAV 한 건을 한국어로 전사한 뒤 정답과 대조한다. Silero가 4.652초부터 이어지는 긴 발화를 고르면 첫 입력 경계는 64.652초다. 결과에서 전사기에 넣은 범위와 누락·반복 후보의 원본 시각을 볼 수 있다. 전사 원문은 최종 보고서에서 제외한다.

[긴 녹음의 처리 시간 비교](model_eval/README.md#11-6-발화-감지와-전사에-걸린-시간)에서는 같은 파일에서 Silero를 켰을 때와 껐을 때의 차이를 확인한다. 각 실행에서 구간을 읽는 시간까지 포함해 한 번 잰다. 전사기에 넘기는 음성이 짧아져도 발화 감지에 시간이 들기 때문에 총 처리 시간은 늘어날 수 있다.

[발화별 글자 누락 비교](model_eval/README.md#11-7-같은-정답으로-발화별-글자-누락-비교)에서는 Silero가 입력을 자르는 위치가 달라져도 같은 정답으로 글자 오류율을 계산한다. 짧은 대답은 따로 집계한다. 한 전사 줄이 두 발화에 걸려 어느 발화의 글인지 구분할 수 없으면 두 실행의 집계에서 모두 빼고 제외한 글자 수를 표시한다.

[정답 발화 밖에 나온 글](model_eval/README.md#11-8-정답-발화-밖에-나온-글)도 확인한다. 발화를 모두 정확히 받아써도 무음에서 글이 나올 수 있다. 말이 없다고 확인한 구간과 아직 확인하지 않은 구간의 전사 줄 수와 글자 수를 따로 비교한다.

#### 작은 소리를 키우기 전후의 감지 범위 비교
[발화 감지 실험](crates/seamone-runtime/examples/benchmark/regions/gain.rs)은 같은 WAV에 Silero를 두 번 적용한다. 평소 녹음이나 전사에서는 이 실험을 실행하지 않는다. 입력은 [한국어 구간 표시 방법](model_eval/README.md#9-1-시험-녹음과-정답-준비)에 맞춰 준비한다. 이 실험에는 전사문(`ref`)이 필요 없으므로 말이 있는지와 위치만 표시해도 된다.

```sh
make -s -C crates/seamone-asr compare-vad-gain \
  VAD="$VAD" AUDIO="$AUDIO" LABELS="$LABELS"
```

- `VAD`는 아래의 Silero ONNX 파일, `AUDIO`는 16 kHz mono PCM16 WAV, `LABELS`는 WAV의 SHA-256과 구간 목록이 든 JSON이다. 세 파일 모두 절대경로를 쓴다. 각 구간에는 시작 샘플(`start`), 끝 샘플(`end`, 제외), 종류(`kind`)를 넣는다
- 먼저 원본으로 감지한다. 다음에는 원본을 1초씩 나눠 앞뒤 각 1초까지 포함한 최대 절댓값이 PCM16 정수로 1~3,276인 구간만 가운데 1초의 진폭을 10배 키운다. 맨 앞과 끝은 존재하는 샘플만 쓴다. 원본 파일은 그대로 두고 두 번째 감지기에는 메모리에서 바꾼 음성을 준다
- `selected_samples`는 파일 전체에서 원본(`original`), 증폭한 음성(`boosted`), 둘 중 한 번이라도 선택한 구간(`union`)에 남은 샘플 수다. 합집합에서는 같은 위치를 한 번만 센다. `time_us`는 모델 로딩을 뺀 두 번의 감지 시간과 음량 조정 시간(`gain`)을 마이크로초로 표시한다
- `coverage`에는 표시한 구간만 종류별로 집계한다. 발화 전체(`speech`)에 짧은 말(`short_speech`)도 들어간다. 무음(`silence`), 잡음(`noise`), 음악(`music`)은 각각 분리한다. 표시하지 않은 종류는 출력에서 빠진다
- 종류별 `added_samples`는 증폭했을 때만 남은 샘플 수, `lost_samples`는 원본에서만 남은 샘플 수다. `empty_regions`는 한 샘플도 남지 않은 구간 수다. `newly_selected_regions`는 원래 전부 빠졌다가 한 샘플 이상 남은 구간 수, `newly_empty_regions`는 반대로 전부 사라진 구간 수다
- 감지기의 앞뒤 여유도 포함하므로 말의 일부가 실제로 들리는지는 원본과 대조한다. 이 명령은 Whisper를 호출하지 않는다. 실제 글자 오류율은 위의 전사 비교에서 별도로 잰다

[두 감지 결과를 합쳐 전사하기](model_eval/README.md#11-12-작은-소리를-키워-찾은-구간까지-원본으로-전사하기)에서는 `bench-asr-boundaries-union`을 쓴다. 두 번 중 한 번이라도 감지한 범위를 합친 뒤 원본 WAV에서 해당 부분을 읽어 전사한다. 이때는 발화별 정답 전사와 시각이 있어야 짧은 대답이 디코더까지 전달됐는지 비교할 수 있다.

[두 번째 감지에 쓰는 구간 길이 비교](model_eval/README.md#11-13-두-번째-발화-감지를-8초마다-다시-시작하기)에서는 원본 감지를 유지한 채 작은 소리를 키운 입력만 8초마다 다시 감지한다. 짧은 대답이 더 들어가는지, 발화 밖의 소리도 늘어나는지 같은 녹음으로 확인한다.

[두 감지 방식의 전사기 입력 대조](model_eval/README.md#11-14-두-감지-방식에서-빠지거나-추가된-입력-찾기)에서는 저장한 결과 두 개로 새로 빠진 대답과 새로 들어간 대답을 따로 찾는다. 말이 없는 구간만으로 전사기를 호출한 시각과 길이도 확인할 수 있다.

#### 말 감지와 화자 비교

[Silero v5.1.2 원본](https://github.com/snakers4/silero-vad/tree/v5.1.2)과 [라이선스](crates/seamone-asr/Silero-LICENSE.txt)를 참조한다. Silero는 CPU에서 20초씩 발화를 찾을 때 앞뒤 1초도 함께 살핀다. [발화 감지기](crates/seamone-asr/src/speech.rs)는 한쪽에서만 감지한 말도 보존하고, 겹치거나 맞닿은 구간을 합친 뒤 최대 60초씩 Whisper에 넘긴다. 발화 앞 300ms와 뒤 120ms를 함께 읽되 녹음 범위에서 자른다. 시작점은 바로 앞 1ms 단위에 맞춰 최대 15샘플을 더 포함한다. 전사 줄과 단어는 원본 녹음 시각을 따르고, 녹음 정보에는 사용한 엔진 이름을 남긴다.

- [GitHub Actions에서 Whisper를 포함해 만드는 데스크톱 설치본](.github/workflows/build.yml)은 `SEAMONE_BUNDLE_SILERO`로 모델 파일을 지정한다. [빌드 스크립트](crates/seamone-asr/build.rs)가 SHA-256을 확인해 모델을 내장한다. 이 빌드는 Whisper 파일 옆의 `silero_vad.onnx`를 읽지 않는다
- `desktop-whisper` 기능만 켜고 `SEAMONE_BUNDLE_SILERO`를 지정하지 않으면 Whisper 파일과 같은 폴더에서 `silero_vad.onnx`를 찾는다. 해당 항목이 없으면 Whisper로 전체 음성을 전사한다. 링크가 끊겼거나 파일을 읽을 수 없거나 [고정한 SHA-256](crates/seamone-asr/silero-v5.1.2.sha256)과 다르면 전사를 중단한다

아래 측정 명령은 저장소 맨 위에서 실행한다. `make -C crates/seamone-asr`로 작업 폴더가 바뀌므로 모델, 녹음, 기준 구간 파일은 절대경로나 `crates/seamone-asr` 기준 상대경로로 지정한다.

[발화 구간 측정 도구](crates/seamone-runtime/examples/measure_vad.rs)는 16 kHz mono PCM16 WAV에서 Whisper에 넘길 구간을 출력한다. 다른 형식은 측정 전에 거절한다. 결과는 원본과 선택 구간의 길이, 원본 기준 시작 샘플과 끝 샘플(끝은 제외)이다. `vad_us`는 최적화를 켜지 않은 개발 빌드에서 모델을 읽은 뒤 첫 실행으로 구간을 찾는 데 걸린 마이크로초다. 준비 실행을 따로 하지 않으므로 배포본의 속도 비교에는 쓸 수 없다. Whisper는 실행하지 않는다.
```sh
make -C crates/seamone-asr measure-vad MODEL=/path/to/silero_vad.onnx AUDIO=/path/to/recording.wav
```

같은 음성에서 발화의 일부가 잘렸는지 확인하려면 `measure-vad-coverage`에 기준 구간을 함께 준다. UTF-8 파일에 원본 기준 시작 샘플과 끝 샘플을 공백으로 나눠 한 줄에 한 구간씩 쓴다. 파일 맨 앞에는 UTF-8 표시(BOM)가 한 번 들어가도 된다. 첫 샘플은 0이며 끝 샘플은 제외한다. 예를 들어 `32000 38400`은 2.0초부터 2.4초 직전까지다. 한 구간 이상을 시간순으로 적어야 하며, 빈 줄, 길이가 0인 구간, 서로 겹치거나 파일을 벗어난 구간은 거절한다.

```sh
make -C crates/seamone-asr measure-vad-coverage MODEL=/path/to/silero_vad.onnx AUDIO=/path/to/recording.wav REGIONS=/path/to/regions.txt
```

- `selected_samples`는 앞뒤 여유분까지 포함해 Whisper에 넘길 샘플 수다. `kept_samples`는 이 중 기준 구간 안에 남은 샘플만 센다. 한 발화가 여러 조각으로 나뉘면 중간에 빠진 샘플은 제외한다
- 마지막 줄에는 전체 기준 구간 수(`regions`), 전부 남은 구간 수(`full`), 일부만 남은 구간 수(`partial`), 통째로 빠진 구간 수(`missed`), 기준 샘플 수(`reference_samples`)와 남은 샘플 수의 합계를 표시한다. 기준 구간에 무음이 들어 있으면 무음도 집계하므로 이 수치만으로 글자 누락을 판단할 수 없다

[CAM++ 화자 비교](crates/seamone-runtime/examples/compare_voices.rs)는 기기에서 두 발화의 192차원 화자 벡터 사이 코사인 거리를 계산한다. 비교 대상과 참조 파일은 모두 [16 kHz mono PCM16 WAV](crates/seamone-runtime/examples/wav/mod.rs)여야 한다. 0.5초보다 짧거나 모든 샘플 값이 같으면 비교를 중단한다. 잡음도 샘플 값이 변할 수 있어서 이 검사만으로 사람이 말했다고 판단할 수 없다. 거리가 작을수록 두 목소리가 비슷하다. 아래 명령은 참조 하나와 비교한다. Rust 예제에 같은 사람의 참조를 여러 개 주면 거리가 작은 순으로 최대 세 개의 평균을 구한다. 잘못된 입력은 비교 대상과 몇 번째 참조인지 구분해 알린다. 다음 명령은 화자 이름을 결정하지 않으며 벡터와 녹음을 외부로 보내지 않는다. 화자 등록, 겹말의 음원 분리, 휴대폰 앱 연결은 후속 작업이다. 현재 승인된 체크포인트 파일명은 `3dspeaker_speech_campplus_sv_zh_en_16k-common_advanced.onnx`다. [CAM++ 공개 가중치](https://github.com/k2-fsa/sherpa-onnx/releases/tag/speaker-recongition-models)

```sh
make -C crates/seamone-asr compare-voices MODEL=/path/to/campplus.onnx QUERY=/path/to/utterance.wav REFERENCE=/path/to/reference.wav
```

같은 녹음 안에서 발화별 거리를 비교하려면 다음 명령을 쓴다. 참조 음성에는 비교하려는 한 사람의 말만 담는다.

```sh
make -C crates/seamone-asr compare-voice-spans VAD=/path/to/silero_vad.onnx MODEL=/path/to/campplus.onnx AUDIO=/path/to/recording.wav REFERENCE=/path/to/reference.wav
```

- `spans`는 Silero가 감지한 발화에 앞뒤 여유 시간을 붙이고 겹치는 구간을 합친 뒤 전사기로 보내는 구간 수다. 각 줄의 `start_sample`과 `end_sample`은 원본 녹음에서 센 시작과 끝이다. 끝 샘플은 제외한다
- 비교 가능한 구간에는 `cosine_distance`를 쓴다. 0.5초 기준은 여유 시간을 포함한 입력 길이에 적용한다. 너무 짧거나 모든 샘플 값이 같으면 시각은 남기고 `status=unavailable`로 표시한다
- 감지한 발화가 없으면 `spans=0`이다. 참조 음성이나 모델에 문제가 있으면 측정을 중단한다. 동시에 말한 두 사람도 한 구간에 들어갈 수 있어 거리로 화자 이름을 정하거나 전사 대상을 걸러내지 않는다

macOS와 Linux에서 아래 명령으로 내장 빌드의 Clippy 검사, 두 빌드의 Silero 파일 선택과 발화 검출, CAM++ 화자 비교를 실행한다. 각 경로는 절대경로로 지정한다. 20초와 60초 경계, 파일 끝을 재현하는 시험은 [whisper.cpp v1.8.3의 jfk.wav](https://github.com/ggml-org/whisper.cpp/blob/v1.8.3/samples/jfk.wav)를 쓴다. `SEAMONE_SPEECH_WAV`에 다른 공개 16 kHz mono PCM16 WAV를 지정할 때는 `SEAMONE_JFK_WAV`에 위 파일의 경로를 따로 지정한다. macOS에서 C++ `<array>` 헤더를 찾지 못하면 위의 `CXXFLAGS`를 이 명령에도 지정한다.
```sh
SEAMONE_VAD=/path/to/silero_vad.onnx \
SEAMONE_CAMPLUS=/path/to/campplus.onnx \
SEAMONE_SPEECH_WAV=/path/to/jfk.wav \
make -C crates/seamone-asr test-speech-models
```

### 3-3. 시험 범위
- `make check-architecture`는 앱을 빌드하지 않고 Cargo가 읽은 직접 의존성과 검사기의 부정 사례를 확인한다. host는 core와 runtime, runtime은 core와 ASR, client만 참조할 수 있다. 연합학습은 `runtime -> client -> seamone-fl-contract <- server` 방향만 허용하고 두 앱끼리의 의존과 앱에서 server로 가는 의존은 거절한다. SQLite와 마이크, 디코더는 runtime, Tauri는 host, Whisper는 ASR, Leptos는 UI에서 사용한다. UI의 hound는 IPC로 받은 재생 WAV를 읽는 데 쓴다. 데스크톱과 모바일 패키지 빌드도 같은 의존성 검사를 먼저 실행한다. host의 normal 의존은 core, runtime, serde, serde_json, Tauri와 Tauri plugin으로 제한한다. 새 함수, 타입, 주석과 migration은 승인 목록 없이 더한다. 새 workspace crate를 추가할 때는 `scripts/check_crate_boundaries.py`에 허용 방향을 지정한다
- 화면의 공용 호출 함수가 Tauri의 비공개 binding을 사용한다. `make check-imports`는 `app/ui/src/api/tauri.rs`의 binding이 비공개이고 공용 명령 타입의 `NAME`으로만 호출되는지 확인한다. 나머지 `src/`의 Rust 이름과 문자열, Trunk 시작 HTML의 속성과 인라인 스크립트에 직접 쓰인 `__TAURI__`와 `__TAURI_INTERNALS__`를 검사한다. 브라우저 시험의 Tauri 대역은 `app/ui/tests/`에서 제공한다
- `make check-imports`는 호스트 제품 타깃의 시작점을 `app/src-tauri/src/` 안으로 제한한다. 해당 Rust 소스에서 직접 등록에 쓰이는 `invoke_handler`, `generate_handler`, 플러그인의 `extend_api`, 명령 속성과 외부 소스 로딩을 검사한다. `src/ipc.rs`는 공용 목록에서 만든 처리 함수만 등록하고 각 함수가 명령을 부르기 전에 창을 확인해야 한다. 등록 함수를 만드는 매크로는 조건 없는 `seamone_core::with_ipc_commands!` 호출 한 곳에서만 쓴다. `build.rs`는 같은 목록으로 권한 이름을 만들어야 하며 Cargo의 빌드 스크립트 교체와 비활성화는 거절한다. 제품 시작 함수 `run()`은 `register_commands(builder)`의 결과에 바로 `.build(tauri::generate_context!())`를 이어 앱을 만들어야 한다. 이 호출이 없거나 주석, 시험 코드, 조건 안에만 있으면 거절한다. 이 호출 앞의 `run()` 본문에 직접 쓴 `return`, 프로세스 종료(`exit`, `abort`), 블록 안의 `?`도 거절한다
- 제품 UI의 Cargo 타깃은 `src/`에서 시작한다. 검사 범위를 건너뛰는 Rust 모듈 로딩을 막기 위해 UI의 Cargo build script, 직접 쓴 `include!`와 그 별칭, 모듈 경로 속성과 소스 symlink를 거절한다. 속성의 대괄호 안에 들어간 매크로 변수와 `$name!(...)` 형태의 호출도 검사한다
- 저장소의 Trunk 설정은 UI의 `index.html`을 읽고 같은 디렉터리의 `dist/`에 빌드한다. `make check-imports`는 시작 HTML에 인접한 `Cargo.toml`을 고르는 Rust 링크가 하나인지 확인하고 script와 Trunk의 inline 자산을 거절한다. Makefile의 빌드·개발 명령과 모바일 CI는 `TAURI_APP_PATH`로 검사한 `app/src-tauri`를 선택한다. Trunk build hook과 Tauri overlay의 프런트엔드 build 설정은 거절하며, overlay 이름은 대소문자를 구분하지 않고 비교한다. macOS 패키지의 최소 버전 같은 번들 설정은 별도 JSON overlay로 둔다
- `make check-domain`은 운영체제 표준 라이브러리가 없는 타깃에서 도메인 crate를 단독으로 컴파일한다. CI가 `rustup target add wasm32v1-none`으로 타깃을 준비한다
- `make lint-ios`는 macOS CI에서 host와 runtime의 iOS simulator 전용 코드를 Clippy로 컴파일한다. CI가 `aarch64-apple-ios-sim` 타깃을 준비하며 이 명령은 타깃을 설치하거나 앱을 패키징하지 않는다
- 새 Cargo member는 workspace lint를 전부 상속해야 한다. 기존 Clippy 필수 명령은 유지하고 추가한 명령도 `-D warnings`를 쓴다
- `make test-runtime-doc`는 host의 test-support feature 없이 runtime doctest만 검증하며 CI에서도 workspace 시험과 별도 step으로 실행한다
- `make lint`는 정책 검사(`make check-lint-policy`)와 Rust 서식, native/WASM Clippy, UI 시험 JavaScript 구문(`make lint-code`)을 각각 실행한다. `lint-code`는 `lint-runtime-minimal`, `lint-format`, `lint-workspace-code`, `lint-wasm-code`를 `make -k`로 나눠 실행해 앞 컴파일이 실패해도 뒤 컴파일 진단을 확인한다. `lint-runtime-minimal`은 test-support와 Whisper 없이 runtime 제품 라이브러리를 컴파일해 시험 feature가 죽은 코드를 가리지 못하게 하며 Linux와 macOS CI에서도 별도 step으로 실행한다. 정책이 실패해도 컴파일은 실행하고 둘 중 하나라도 실패하면 전체가 실패한다. `make lint-native`와 `make lint-ios`도 같은 방식으로 정책 검사와 `lint-native-code`, `lint-ios-code`를 실행한다. CI도 구조 검사와 컴파일을 별도 step으로 나누며 취소하지 않은 실행에서는 정책 실패 뒤에도 컴파일과 Rust 시험을 진행한다
- lint 예외는 없다. `scripts/lint_exceptions.json`의 `existing`은 비어 있으며 Rust `allow`/`expect`, Python `noqa`/`type: ignore`, Cargo와 Ruff의 억제를 추가하면 `make check-lint-exceptions`가 거절한다. `missing_errors_doc`, `missing_panics_doc`, `module_name_repetitions`를 켜서 공개 오류와 panic의 설명, module 안 이름도 검사한다. 수치 변환은 범위가 정해진 값과 명시적 변환으로 나타낸다
- lint 설정은 `LINT_BASE_REF`(기본 `origin/develop`)와 비교한다. Cargo의 문서와 이름 lint를 켜거나 Ruff lint의 ignore를 줄이는 변경만 허용하며 다른 설정 표, 임계값과 필수 Clippy 명령은 유지한다. Ruff의 lint 밖 표 전체도 기준과 대조하고 `extend`로 다른 설정 파일을 불러오는 것은 거절한다. `model_eval/Makefile`의 Ruff 실행 명령은 기준과 대조해 검사 대상과 서식 검사를 줄이지 못하게 한다. 별도 clippy/Ruff 설정, Cargo rustflags의 `-A`와 `--cap-lints`, Clippy 명령의 억제와 `-D warnings` 삭제를 거절한다. 기준 ref나 JSON이 없으면 실패한다
- Git이 파일 이동으로 판정하면 옮겨진 경로에서도 기존 lint 설정과 Ruff 명령을 비교한다
- Rust 일반 주석과 Python 주석은 외부 API, 플랫폼과 파일 형식처럼 이 코드에서 바꿀 수 없는 사정만 남긴다. 설명은 이름과 구조로, 지켜야 할 제약은 타입과 검사와 행동 시험으로 나타낸다. 주석 추가를 막는 검사는 두지 않는다
- UI가 호출할 Tauri 명령 이름은 `crates/seamone-core/src/ipc.rs`에 선언한다. 같은 선언이 UI 명령 타입, native 처리 함수 등록, 빌드 시 권한 이름을 만든다. 새 명령은 허용할 창과 플랫폼의 capability에도 추가해야 권한 시험을 통과한다
- `make test`: runtime에서 합성 녹음 수명과 저장 복구, WAV·MP3·M4A 변환, 실제 SQLite 저장과 검수 증거를 확인한다. public 서비스와 비공개 저장소의 통과/컴파일 거절 doctest도 실행한다. host는 dev 의존에서만 켜는 runtime `test-support`로 보관함을 준비하고 등록 IPC로 재생 완료, 검수 저장과 내보내기, 오류 위치, 녹음 상태의 JSON과 창 닫기 차단을 확인한다. host의 const assert는 녹음 지원 플랫폼을 제품 컴파일에서도 대조한다. fixture는 runtime에 두며 실제 마이크나 OS 파일 선택기는 열지 않는다. `make test CARGO_FEATURES=desktop-whisper`는 host feature만 켜서 runtime 엔진까지 전달되는지도 확인한다
- 같은 crate 안의 증거 경계도 `make test`로 확인한다, 실제 Store와 증거 모듈 소스를 함께 컴파일하는 compile_fail 예제마다 금지 줄 하나를 허용 호출로 바꾼 정상 짝을 둔다, 증거 없는 저장 호출, 증거와 승인 값의 직접 생성, Default 생성 및 output 밖의 PlayedRun·Heard 생성을 거절한다, 오류 번호는 예상 번호이며 rustdoc이 번호 자체를 검증하지는 않는다, `make check-playback-boundary`는 재생 준비, 승인, 출력 함수를 부르는 곳, 실시간 callback의 lock과 할당, 출력 진행 상태를 쓰는 함수와 가짜 장치의 cfg 경계를 확인한다, 검사할 함수의 이름이 바뀌면 검사 대상을 잃지 않도록 실패한다
- `make check-research-deletions`는 `model_eval/` 소스와 시험의 직접 삭제, HF cache 삭제, 경로 이름 변경과 Make recipe의 rm을 확인한다. 삭제는 cache.remove_inside, 같은 폴더의 일반 .part 파일 공개는 cache.publish_partial에서만 한다. 타입을 모르는 값도 위치 인자가 하나인 replace는 경로 교체로 거절하고, old/new 두 인자를 주는 문자열 replace는 허용한다. builtins의 동적 getattr도 거절한다. eval/exec/compile은 거절한다. subprocess와 os 실행 명령은 현재 쓰는 곳이 없어 모두 거절하며, git/ffmpeg 같은 실행을 허용할지는 사람이 정할 정책으로 남긴다. path와 공유 hub 보존, symlink 거절은 행동 시험으로 확인한다. 임의의 외부 라이브러리 부작용을 모두 분석하는 sandbox는 아니다
- `make check-unsafe`는 unsafe를 runtime의 플랫폼 adapter(`access`, `capture`, `insert`, `playback_evidence/output/native/`)에서 `target_os`를 지정해 컴파일하는 함수나 모듈로 제한한다. capture의 저장소·증거 접근, runtime의 transmute와 include!는 거절한다. 조건을 지킨 새 플랫폼 함수는 목록을 고치지 않고 더한다
- `make check-review-writes`는 보호 SQL을 `write_guard.rs`의 비공개 WritePermit 메서드로 제한한다. 이 메서드가 확인 전사를 저장하거나 학습 대기열에 넣으려면 먼저 AuthorizedReview의 admit에 DB의 현재 전사와 저장할 전사를 차례로 넘겨 승인을 확인해야 하고, 승인 없는 저장은 확인 전사를 지우거나 없는지 확인해야 한다. 호출자에게 열린 permit을 돌려주지 않으며, 메서드 안에서 실제 저장값을 검사하고 직렬화한다. 검수 저장은 DB의 현재 값과 승인된 요청의 core 전이를 대조하고, 새 확인 전사에는 Played 승인을 요구한다. SQLite authorizer는 메서드 밖의 보호 쓰기, training_queue 대상·revision 열 UPDATE, trigger를 통한 보호 쓰기를 거절한다. 정적 검사는 SQL 인자의 리터럴 전체를 EXPLAIN하고, prepare*로 만든 Statement의 실행 인자는 데이터로 구분한다. 동적 SQL과 메서드 참조, Batch/raw API와 외부 소스 경로(cfg_attr 포함)를 막고, 시험 외의 Connection::open*은 Store::open으로 제한한다. authorizer/hooks 변경도 Store::open과 저장 module로 제한하며, migration 뒤 DDL과 writable_schema를 거절한다. migration은 Store::open이 적용하는 순서대로 실행하며 trigger와 view 생성, segments의 확인 전사 쓰기, 교체하는 옛 대기열에서 복사하지 않은 학습 대기열 추가를 거절한다. 그 밖의 새 migration은 목록을 고치지 않고 더한다. 임의의 외부 프로그램까지 막는 sandbox는 아니다
- CI는 `develop`에 push된 커밋을 검사하고 `LINT_BASE_REF`로 그 커밋의 첫 parent를 쓴다. 이 기준은 lint 설정과 예외 목록을 비교할 때만 쓴다. CI에서 기준이 HEAD와 같거나 기준을 읽지 못하면 실패하고, 로컬에서는 HEAD와 같아도 된다
- `make test-ui-state`는 native에서 빠른 검수의 준비 중 Space, 화면 전환 때 재생 차단과 실패 위치 보존을 확인한다, 시험 executor는 실제 IPC future를 실행하지 않고 상태 전이만 확인한다, `make test-ui-fixture`는 브라우저 없이 Node로 command가 callback 전에 ready/playing을 반환하는 것과 preview의 검수 권한 거절을 확인하며 `make test`에도 포함된다
- `make ui-test`: 실제 WASM 화면을 Chrome에서 실행해 첫 실행, 녹음과 파일 가져오기, 키보드와 터치 오류 탐색, 원본 PCM 스펙트로그램과 미리 듣기의 샘플 위치를 확인한다, 빠른 검수의 chunk 전환과 늦은 준비 취소, 교정 화면의 확인은 runtime 상태 조회로 시험하며 준비 중 오류 표시와 다른 화면의 재생 대기, 오래된 session의 stop을 확인한다, 앱의 IPC 서비스와 출력 진행은 시험용이다, 다운로드 페이지의 화면과 빌드 링크도 확인한다
- `make site-preview`: [다운로드 안내](site/index.html)를 로컬 `http://127.0.0.1:4173`에서 열어 본다. 포트가 쓰이는 중이면 `make site-preview SITE_PORT=4174`로 바꾼다
- macOS 패키지 CI는 업로드할 DMG를 읽기 전용으로 열어 체크섬, 앱 식별자, CPU 종류와 마이크 권한 안내를 검사한다. Whisper 빌드에서는 Mach-O와 Info.plist의 최소 macOS 버전을 빌드 설정과 대조한다
- `CARGO_BUILD_JOBS=2 make playback-device-proof`: 기본 출력 장치로 1초의 작은 400Hz tone을 내고 장치 시계와 들은 범위를 확인한다, 기본 시험에서는 ignored이며 실제 장치가 있는 macOS·Windows·Linux에서 사람이 별도로 실행한다, 소리가 나므로 자동 CI와 worker에서는 실행하지 않는다
- `make desktop-proof`: 실제 Whisper small과 공개 음성 파일로 가져오기, 받아쓰기와 DTW 시간 저장, 짧은 구간 듣기, 오류 위치 저장, 전체 조각 교정 확인, 학습 자격과 다시 열기를 확인한다. 시험에서 학습은 실행하지 않는다. 학습 결과는 [3-5절의 시험](#3-5-공개-한국어-음성으로-기기-학습-확인)으로 확인한다
- `make -C model_eval test`: 모델 평가 규칙과 optimizer 계산의 회귀시험, 실제 모델 optimizer 증명은 별도 `verified-step` target이다
- `make fmt`와 `make -C model_eval fmt`: 소스 형식을 맞춘다

UI 시험 의존성은 시험 폴더에만 설치한다, 기존 Chrome을 사용하면 브라우저를 따로 내려받지 않는다.
```sh
npm ci --prefix app/ui/tests --ignore-scripts --no-audit --no-fund
SEAMONE_CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" make ui-test
```
Linux에서는 `SEAMONE_CHROME="$(command -v google-chrome)" make ui-test`를 쓴다.

실제 모델 내려받기 시험은 비어 있는 폴더를 지정한다. 앱과 같은 코드로 Hugging Face에서 487,601,967 바이트를 받고, 32 MiB를 넘으면 한 번 멈췄다가 받은 곳부터 이어받은 뒤 runtime이 SHA-256을 확인한다. 받은 모델은 그 폴더에 남는다.
```sh
SEAMONE_REAL_MODEL_DIR=/path/to/empty-folder make model-download-proof
```

실제 native 모델 시험은 준비한 파일 경로를 지정한다.
```sh
SEAMONE_WHISPER_MODEL=/path/to/ggml-small.bin SEAMONE_TEST_WAV=/path/to/public-ko.wav make desktop-proof
```
`SEAMONE_TEST_WAV`에는 공개 한국어 WAV, MP3 또는 AAC-LC M4A 파일을 지정할 수 있다. macOS에서 위 C++ header 오류가 나면 같은 `CXXFLAGS`를 이 명령에도 지정한다. `CARGO_TARGET_DIR`을 지정하면 각 make target이 같은 Cargo cache를 쓴다.

### 3-4. CI 설치 파일
- `.github/workflows/ci.yml`은 `develop` push와 수동 실행에서만 `make lint`, `make test`, `make ui-test`, `make -C model_eval test-offline`을 실행한다, UI 시험은 runner에 설치된 Chrome/Chromium을 찾고 없으면 실패한다
- `.github/workflows/build.yml`은 `main` push와 수동 실행에서만 macOS arm64와 x86_64 dmg, Windows exe와 msi, Linux deb와 AppImage, Android debug apk, iOS simulator app을 만든다
- 기본 다섯 플랫폼 빌드는 유지한다. Actions에서 build를 수동 실행할 때 `desktop-whisper`를 선택하면 데스크톱 설치본에 Whisper 엔진과 Silero 발화 감지 모델을 포함한다. Whisper 가중치 `ggml-small.bin`은 설치 파일에 넣지 않고 앱이 처음 열 때 내려받는다. 이때 Linux 작업에서 [두 빌드의 발화 감지 시험](#말-감지와-화자-비교)도 실행한다
- Whisper를 포함한 macOS 설치본만 macOS 11.0 이상을 요구한다, CI가 전용 config를 병합하면 Tauri CLI가 컴파일 deployment target과 bundle 최소 version에 함께 적용한다
- CI는 레포 루트에서 데스크톱은 `make build`, 모바일은 `make phone-android-build` 또는 `make phone-ios-build`를 실행한다. 각 target이 구조 검사를 먼저 실행한다. 출시용 서명과 앱 장터 배포는 별도다
- Actions 실행의 Artifacts에서 설치 파일을 받는다, Android 시험용 debug 키는 `.github/android/debug.keystore`로 고정한다
- macOS와 Windows 설치 파일은 인증서로 서명하지 않았다, macOS는 `xattr -dr com.apple.quarantine seamone.app` 뒤에 열고 Windows는 SmartScreen의 추가 정보, 실행을 누른다
- Linux AppImage는 실행 권한을 준 뒤 연다, Android는 시험용 debug 서명 APK이며 iOS는 시뮬레이터용이다

### 3-5. 공개 한국어 음성으로 기기 학습 확인
- 공식 GGML small 경로를 `SEAMONE_WHISPER_MODEL`로, FLEURS 한국어 학습 자료에서 만든 `fixture.json`과 `fixture.wav` 폴더를 `SEAMONE_TRAINING_FIXTURE`로 지정한다
- `cargo test --locked -p seamone-runtime --features desktop-whisper --lib verified_fleurs -- --ignored --nocapture`로 실행한다. 시험 장치가 재생 신호를 만들고, 검수 확정 뒤 실제 CPU 학습과 보관함 재개방, 원본 해시와 어댑터 재로딩을 확인한다. 시험용 라운드에서 계수 207,460개를 기기 안에서 검사한다. 전사 성능이나 서버 전송은 측정하지 않는다
- `cargo test --locked -p seamone-client -p seamone-server -p seamone-fl-contract`로 라운드 조건 불일치, 만료, 동시 제출, 응답 유실 후 저장소를 다시 열어 재시도하는 경우를 시험한다. 송신 보관함의 재시작, 개별 평가와 합산 평가의 판정, 최소 참여 인원, 설치 실패 후 복구도 함께 시험한다

### 3-6. 보안 집계 전 기기에서 만드는 정수 입력
- [cpSGD의 이항 노이즈 연구](https://arxiv.org/abs/1805.10559)와 [기기 내 노이즈 및 보안 집계 연구](https://arxiv.org/abs/2102.06387)를 참고한다. 아래 수치는 공개 자료로 계산을 확인하기 위한 시험값이다. 사용자별 개인정보 보호 수준과 배포 기준은 정하지 않았다
- 기기 한 대가 한 번 제출할 출력 어댑터 B 전체의 L2 크기를 최대 1/16로 줄인다. 각 계수에 2의 20제곱을 곱하고 0 방향으로 소수 부분을 버린다. 정수화된 벡터의 크기는 65,536 이하다. 전부 0이 되면 중단한다
- 난수는 송신 보관함의 `sample_once`를 부르는 쪽이 넘긴다. 운영체제의 암호용 난수 생성기를 써야 한다. 이 값을 예측할 수 있으면 잡음을 빼서 원래 값을 알아낼 수 있다. 연합학습 라이브러리는 `seamone-fl-contract`에만 의존하므로 난수 생성기를 직접 가져오지 않는다
- 계수마다 넘겨받은 64비트에서 1의 개수를 세고 32를 빼서 더한다. 도중에 난수를 얻지 못하면 전체 결과를 버린다. 잡음을 더한 정수도 기기 안에 둔다. 보안 집계에 전달하기 전 단계다
- `cargo test --locked -p seamone-runtime --features desktop-whisper --lib public_trial`은 모델 다운로드 없이 합성 자료로 시험한다. 위의 FLEURS 시험은 실제 학습 결과를 사용한다. 두 시험 모두 보관함을 다시 열고 같은 요청을 재시도한 뒤, 다른 연결에서 검수를 취소하면 더 이상 입력을 넘기지 않는지 확인한다. 합성 자료 시험은 3-7절의 보안 집계도 실행하므로 uv가 필요하다. 이때 기기 프로세스를 강제로 종료하고, 검수 유지, 취소, 재확정, 원본 교체와 마감을 실제 보관함으로 확인한다. 개별 평가는 합성한 디코더 점수에 어댑터를 적용해 틀린 토큰 수를 센다. 나빠진 변경분, 학습한 원본으로 평가한 변경분, 설치된 버전과 다른 라운드, 다른 버전에서 학습한 결과는 저장하지 않는지 확인한다. 정상 시험과 같은 채점 자료로 해로운 변경분도 평가해 실제로 탈락하는지 본다
- `cargo test --locked -p seamone-runtime --lib handoff`는 실제 보관함과 송신 보관함을 다시 열어, 검수가 그대로면 처음 만든 정수와 요청을 그대로 돌려주는지 확인한다. 검수 취소, 재확정, 원본 교체나 마감 뒤에는 둘 다 지우는지 확인한다

### 3-7. 공개 자료로 보안 집계 결과 확인
- [Flower 1.23의 기기 모듈](https://flower.ai/docs/framework/1.23/en/ref-api/flwr.client.mod.secaggplus_mod.html)과 [서버의 SecAgg+ 절차](https://flower.ai/docs/framework/1.23/en/ref-api/flwr.server.workflow.SecAggPlusWorkflow.html)를 사용한다. 한 컴퓨터에서 [시험 프로그램](scripts/test_secagg.py)이 [공용 실행 코드](scripts/secagg_harness.py)로 기기 역할의 프로세스 세 개와 서버 프로세스 한 개를 시작한다
- [기기](client/secagg_trial.py)는 전용 파이프로 서버에 공개키, 암호화된 메시지, 마스킹한 벡터와 집계에 필요한 조각을 단계별로 보낸다. [전송 형식](scripts/secagg_trial.py)은 해당 단계의 필드만 허용한다. [서버](server/secagg_trial.py)는 세 기기에 같은 비중을 두고 평균을 구한다. 한 기기라도 중단되면 평균을 내놓지 않는다
- 시험 프로그램은 실행마다 참가자별 [Ed25519 서명 키](https://cryptography.io/en/44.0.3/hazmat/primitives/asymmetric/ed25519/)를 만들고 서버에는 공개키 명단을 준다. 서버는 연결에 배정한 Flower 번호 1, 2, 3을 저장 위치 0, 1, 2에 각각 대응시킨다. 모델과 어댑터 구조, 라운드 조건과 마감 시각, 공개키 명단, 참가 번호, 단계와 응답 내용이 서명과 일치해야 처리한다
- 서버는 마스킹한 비중과 계수, 서명을 포함한 응답의 SHA-256을 [Rust 접수 프로그램](server/examples/receive_trial.rs)에 전달한다. [저장소](server/src/inbox.rs)는 참가자를 확정하지 않은 라운드, 확정한 것과 다른 명단이나 마감, 같은 번호의 다른 내용을 거절한다. 최초 저장 직후 두 번째 기기의 연결을 끊는 시험에서 기기는 예비 [파이프](https://docs.python.org/3.12/library/multiprocessing.html#multiprocessing.Pipe)로 서명한 응답을 그대로 한 번 더 보낸다. 서버는 기존 접수와 일치하는지 확인한 뒤 이 기기의 응답을 한 번만 합산한다
- 공개 음성 시험에서 각 기기는 학습값을 보호하기 전, 첫 전송과 재전송 직전, 마지막 집계 조각을 보내기 직전에 [기기 보관함](crates/seamone-runtime/src/store/public_trial.rs)을 다시 확인한다. 시험 프로그램은 기기별 로컬 파이프를 통해 참가 위치와 단계를 묻고, 같은 위치와 단계에 대한 판정만 받는다. 서버는 이 파이프를 받지 않는다. [검수 이력과 원본 및 학습 결과를 대조하는 작업](crates/seamone-runtime/src/store/handoff.rs)이 끝나면 보관함 잠금을 풀고 판정을 돌려준다
- 두 번째 기기에서 보호 처리 전에 어댑터 파일을 바꾸거나 첫 전송 전에 원본 음성 사본을 바꾸면 이 기기의 송신과 서버 접수가 모두 0건이어야 한다. 첫 접수 뒤 검수를 취소하면 기존 한 건은 남고 재전송하지 않는다. 재전송까지 마친 뒤 마지막 조각 전송 시점에 기기 시계를 마감으로 옮기면 그 조각은 전송하지 않는다. 네 경우 모두 서버는 평균을 내지 않는다. 기기는 전송 직전마다 마감을 확인하고, 지났으면 송신 보관함을 닫은 뒤 끝낸다. 그 뒤 시계를 되돌려 다시 시작해도 보내지 않는다. 마지막 검사 이후 이미 전송한 내용을 회수하는 기능은 없다
- [재시작 시험](scripts/test_device_restart.py)은 서버가 두 번째 기기의 요청을 저장한 뒤 수신 확인을 보내기 전에 그 기기 프로세스를 강제로 종료한다. 서버의 접수 폴더, 참가자 명단과 마감은 그대로 두고 새 프로세스가 같은 송신 보관함을 연다. 검수가 그대로면 저장한 요청을 다시 보내 라운드를 끝내고 기존 접수 한 건만 합산한다. 검수 취소나 원본 교체, 재확정, 마감 뒤에는 새 프로세스가 아무것도 보내지 않는다. 서버에는 기존 접수 한 건이 그대로 남고 평균은 나오지 않는다. 첫 요청을 저장하기 전에 기기가 종료되면 서버는 그 라운드를 중단한다
- [두 단계 평가 시험](scripts/test_two_stage_evaluation.py)은 출력 어댑터와 크기가 같은 [작은 합성 디코더](scripts/decoder_trial.py)로 학습, 개별 평가, 보안 집계, 합산 평가와 배포를 잇는다. 한 기기만 나빠진 자료와 각각은 통과하지만 합치면 나빠지는 자료를 따로 쓴다. 서버의 정답셋은 기기의 학습 자료와 평가 자료 어느 쪽과도 입력, 정답, 언어와 지표 묶음이 겹치지 않는다. 서버는 마지막 단계의 조각에서 참가자별 마스크 seed를 복원하고, [배포 프로그램](server/examples/release_trial.rs)은 그 seed와 접수 기록으로 합계를 직접 구한다. 확정하지 않은 라운드, 다른 명단이나 마감, 빠진 접수와 틀린 seed로는 배포할 수 없다. 합친 후보는 기기별 정수로 직접 계산한 평균 및 고정 행렬을 곱한 가중치 변화의 평균과 대조한다
- 기기 정수를 2의 20제곱으로 나눈 값에 Flower의 범위 ±1/8, 양자화 구간 수 2의 18제곱을 적용하면 한 칸이 기기 정수 한 단위다. 시험 프로그램은 서버가 돌려준 평균에 `3 * 2^20`을 곱해 원래 정수 합과 계수별로 대조한다. 절대 오차 허용치는 정수 단위로 1e-8이다
- `make test`는 서로 다른 합성 입력으로 정상 집계, Flower의 네 단계 각각의 참여 중단과 기기 안의 네 시점별 검수 취소, 재시작과 두 단계 평가를 시험한다. uv가 PATH에 없으면 `.tmp/uv`에 받아 쓴다. 보안 집계 시험은 처음 패키지를 받을 때 인터넷 연결이 필요하다. 오프라인에서 시험하려면 온라인일 때 아래 첫 명령으로 같은 컴퓨터의 uv 캐시를 먼저 준비한다. 이후 `UV_OFFLINE=1`로 이 캐시만 사용하도록 지정할 수 있다
- 3-5절의 공개 자료와 모델이 있고 Rust 의존성을 준비했다면 아래 두 번째 명령으로 실제 CPU 학습 결과도 확인할 수 있다. Rust 시험이 직접 같은 uv 환경을 구성한다

```sh
uv run --isolated --no-project --python 3.12 --with-requirements scripts/secagg-requirements.txt python -c "import flwr, numpy"
cargo test --locked -p seamone-runtime --features desktop-whisper --lib secure_fleurs -- --ignored --nocapture
```

- 공개 FLEURS 시험은 같은 공개 음성을 세 보관함에 각각 가져와 모의 재생과 검수 절차를 거친다. 한 번 학습한 어댑터를 세 보관함에 각각 저장하고 기기별로 난수를 적용한다. 로컬 시험 프로그램은 기준 합계를 계산하기 위해 세 입력을 모두 받는다. 서버 프로세스는 기기별 원래 입력을 받지 않는다. 실기기 세 대의 독립 학습, 네트워크 인증, 전원이 꺼진 뒤의 복구, 성능 개선과 개인정보 보호 수준은 이 시험으로 검증하지 않는다
- 시험 의존성을 바꿀 때는 [직접 의존성](scripts/secagg-requirements.in)을 수정하고 `uv pip compile --universal --python-version 3.12 --no-header --no-annotate scripts/secagg-requirements.in -o scripts/secagg-requirements.txt`로 전이 의존성까지 고정한다

## 4. 라이선스
Apache-2.0, 모델과 공개 corpus의 이용 조건은 각각의 배포처에서 확인한다.
