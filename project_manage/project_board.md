# seamone 프로젝트 board
(이 파일: 기준 브랜치 develop 의 `project_manage/project_board.md`, 같은 곳에 `project_decision.md`, `project_log.md`, 자리와 이름은 rule `project_convention.md`, 형식은 `project-issue-conductor` skill 의 `references/record-format.md`)
- 마지막 갱신: 2026-12-02 18:43 KST
- 다른 세션이 남긴 전달: 없음

## 1. 프로젝트 맥락
- seamone 은 사용자 개인 프로젝트다, 기기 안에서 음성을 받아쓰고 음성과 글을 밖으로 보내지 않은 채 FL 로 받아쓰기 모델을 키우는 앱을 만든다
- 출발 메모(사용자 개인 노트 "local stt + fl", 2026-09-21): "내 목소리 다른 사람 목소리 녹음 한거 local 에서 stt 할 수 있는 앱 / 사람이 결과 보고 수동으로 고쳐서 라벨링할 수 있다 / fl 로 연결해서 데이터는 안보내고 모델 업데이트만 한다"
- 사용자가 ChatGPT 에 물은 글(2026-11-19 사용자가 붙여 줌): "나는 fl 로 학습시키기 가장 좋은 소재가 stt 인거 같거든 특히 한국어 stt? 근데 여러 다자 회의 내용 그대로 전사 하는 거랑 요약 하는게 제일 쓸모가 많다고 생각하고 이거 그냥 데스크탑 앱 핸드폰 앱으로 빨리 만들어서 배포하고 사람들이 많이 쓰면 쓸수록 fl이니까 성능이 올라갈거잖아 근데 문제가 이거 정답 라벨링을 어떻게 할까? pretrain 다음 단어 맞추는 거처럼 어떻게 라벨링 없이 stt 성능을 높힐지 아이디어를 내봐 아니면 gan 처럼 뭔가 적대적으로 stt 를 시킬 수 있나?"
- 레포: https://github.com/guny524/seamone (공개, Apache-2.0), 트래커는 GitHub 이슈, 작업과 기록의 기준 브랜치는 `develop`
- 큰 그림의 결정은 `project_decision.md` PD1~PD12

## 2. 사용자 지시 원문
- 2026-11-27 밤샘 지시 원문은 [구조 검사 이슈 board](0015-2026_11_27-pstack_structure_checks/issue_board.md) 1절, 요점: worker Sol high 1, 검토 Opus 5.5 high 1, 1시간 cron, 07:00 까지, pstack 개념으로 LLM 실수를 lint, build, compile 에서 거른다, 폴더 구조 개선 위주
- 2026-11-27 “그래, 이 프로젝트 안에서만 적용되게 하는 건 괜찮아 ~/llms 나 user space 건들지 말라는 소리야”
- 2026-11-24 “1시간 마다 cron 돌아 아침 8시까지 $overnight-autopilot”
- 2026-11-24 “worker 는 왜 2개지? 지금 worker 들 까진 냅두고 종료되면 1개 worker 로 줄여”
- 2026-11-19 "나는 이거 맥이든 윈도우든 리눅스든 다 돌아가고 핸드폰에서도 됐으면 좋겠어. 그리고 모델은 굳이 오픈소스 모델을 쓸 필요 없지. 우리가 어차피 파인튜닝을 할 거니까 FL로. 근데 이제 처음에 시작할 모델을 뭘로 할지만 정하는 게 좀 필요해. 근데 영어나 뭐 최대한 다양한 언어나 됐으면 좋겠고, 특히 한국어가 잘 돼야 돼."
- 2026-11-19 "그리고 이게 핸드폰에서도 다 됐으면 좋겠고, 상관없이 다 됐으면 좋겠어. 그리고 최대한 고나 로스트 같은 걸로 그냥 빌드가 됐으면 좋겠고,"
- 2026-11-19 "근데 이제 결과물이 뭐 맥에 DSG, DMSG 뭐 하여튼 그 설치 파일 뭐 그걸로 들어가고, 윈도우는 뭐 EXE 파일 설치 파일로 뭐 돼야 될 테고, 리눅스는 뭐 대 파일 뭐 그런 걸로 돼야겠지. 근데 그 핸드폰은 안드로이드 APK나 뭐 iOS 걸로 돼야 되니까 멀티 플랫폼 될 수 있는 걸로 하는 게 나을 것 같아. 그리고 만약에 그런 프레임워크 쓰는 게 러스트나 고가 없어도 그래도 강타입 언어로 이제 컴파일 되는 애들이었으면 좋겠어. 러스트면 베스트고."
- 2026-11-19 "그리고 이제 아까 최종적으로 보고 있는 모델 크기는 CPU에서 돌아가는 모델 크기였으면 좋겠어. 한 3빌리언 정도면 그래도 CPU에서 빨리 돌지 않을까? 이게 만약에 그런 모델이 없다고 하더라도 우리가 그냥 토치로 모델을 잘 설계해서 기존 다른 STT 모델로부터 디스틸레이션 해가지고 그냥 해도 괜찮을 것 같아 중요한 게 로컬에서 다른 사람들이 그 녹음을 하잖아. 그거 가지고 어떻게 성능을 높일, 라벨링 없이도 언슈퍼바이즈드로 어떻게 성능을 높일 수 있는지 그런 걸 좀 강구하는 게 필요해."
- 2026-11-19 "sea anemone 라서 seamone 라고 하자"
- 2026-11-19 "30분 간격으로 크론 돌고 아침 9시에 끝내. 워커는 소넷 맥스 2개, 검토자는 솔 하이, 이거 깃허브에 레포도 만들었고 지금 현재 네 pwd 처가 네 위치도 시몬의 git clone 받은 위치니까 이제 너가 알아서 자율주행 해야 하거든."
- 2026-11-19 "나 잘 거니까 스톡 걸릴 것 같은 거 물어보라고"
- 2026-11-19 "GitHub 액션에서 CI로만 빌드를 해. 폰에서 폰 AP 가속기 써가지고 못해? 최대한 일단 할 수 있는 거에서 모델 크기가 컸으면 좋겠어. 아니면은 폰과 노트북 모델은 따로 가는 걸로 하자. 그 노트북이나 그런 데서도 맥 같은 거는 GPU 그 AP 가속기를 쓸 수가 있잖아. M1 이런 것들은 그런 거 좀 감안을 하고 우리 CPU에서 계산할 때도 심드 같은 걸로 최대한 가속해서 계산할 수 있게끔 하고 아 됐어, 시몬 그냥 해. 이름 뭐 나중에 바꾸든가 해. 무료로 가져다 쓸 수 있고 할 수 있는 라이센스로 그냥 그래, 프로젝트 매니지의 포지션만 보여도 돼. 이 프로젝트는 프로젝트 manage git 이그노에다가 넣어놓고 하든가. 아니야 폰에 있는 것도 학습을 해야 해. 노트북에 도구 설치는 하지마. 아이 뭐 카고, 타우리, 트렁크, 왓슨타기 이런건 괜찮아. 터치 뭐 되는데 그 볼륨 없으니까 그 우리 롤과 스킬에 쓰고 나면은 찌꺼기들 잘 지우라고 해놓은 거 있거든. 그거 잘 준수해서 용량 크게 안 남게 해. 그래, 엑스코드와 JDX는 안 설치하는 게 맞지. 근데 자바가 왜 필요해?"
- 2026-11-19 "어쨌든 모르겠고 이제 나한테 물어보지 말고 지금 너 /conversation-rag 보면은 예전에 너 스스로 모델 바꿔서 한 거 있거든. 그러니까 지금은 페이블 5.2로 플랜 세울 때 동안 페이블 5.2 엑스트라 하이로 가고, 그 이후부터는 소넷 맥스로 너가 스스로 바꿔서 계속 진행을 해."

## 3. 운영 방침
- 2026-12-02 현재 Codex 세션이 conductor와 작업자를 함께 맡았다. 사용자 지시 “나 퇴근 할거니까 21시반을 마지막으로 돌고 멈춰”에 따라 21:30 KST를 마지막 작업 회차로 정했다. 2026-12-03 목요일 09:05 KST에는 Claude 구독 한도를 확인한 뒤 별도 Claude Opus max 검토를 한 번 실행한다
- 2026-12-02 배포 지시 “아니 github artifact 말고 완성되면 release 등록을 해야지”. 완성된 설치본은 GitHub Releases에 올린다. GitHub Actions Artifacts는 빌드와 시험에 쓴다
- 2026-11-30 지시 “$overnight-autopilot 2시간 마다 한번씩 worker 는 너 1개이고 검토자는 opus 5.5 xhigh, 오늘 저녁 19시까지 돌아”
  - 현재 Codex 세션 하나가 작업한다. 독립 검토는 Claude Opus 5.5 xhigh 한 세션씩 받고, 한도 소진 시 기존 기본값 Sonnet high를 쓴다. 기존 작업자가 검토 지적을 고친다
  - KST 14:29, 16:29, 18:29에 현재 세션을 점검한다. 19:00에 종료하고 범위 안의 작업이 먼저 끝나면 예약을 먼저 멈춘다. 다른 작업 세션은 유지한다
  - 구조 검사 이슈의 공용 IPC와 pstack 범위를 이어 간다. 제품 JSON·검수 정책과 노트북 앱 설치·실행 보류를 지킨다. 사람이 정할 항목은 현재 없다
  - 같은 날 확인 “laren tab 의 pstack 을 이 레포에서만 적용하고 있는거 맞지? (user space 전체에 적용해 버리면 안 됨)”. pstack 원칙은 Seamone의 파일과 CI에만 적용하며 `~/llms`와 사용자 전역 하네스 설정을 수정하지 않는다
- 2026-11-28 주말 실행 지시 “$overnight-autopilot 4시간 마다 한번씩 worker 는 너 1개이고 검토자는 opus 5.5 xhigh, 일요일 지나서 월요일 아침 7시까지 돌아”
  - 4시간마다 현재 Codex 세션을 깨운다. 2026-11-30 월요일 07:00 KST에 끝낸다. 맡긴 작업이 모두 끝나면 타이머를 먼저 멈춘다
  - 작업자는 현재 Codex Sol 세션 한 명이다. 검토는 Claude Opus 5.5 xhigh가 맡고, 한도를 다 쓰면 Sonnet high로 바꾼다. 검토 지적은 현재 작업자가 고친다. 현재 작업자가 한도에 걸리면 같은 자리에 작업자를 추가하지 않고 점검 상태에 남긴다
  - 검수 저장 명령의 요청·응답 타입을 공용으로 연결하고 기존 pstack 구조 검사를 대조한다. 현재 JSON, 검수 규칙, 사용자 전역 설정, 노트북 앱 설치·실행 보류 지시를 따른다. 관련 없는 PR과 GitHub 보호 규칙 변경은 이 실행에 포함하지 않는다
  - 매 점검에서 범위 안의 실제 구조적 결함을 찾아 가능한 경우 한 건 이상을 타입, 모듈 경계 또는 CI 검사로 막는다. 정상 경로 통과와 해당 위반의 실패를 확인한 경우만 개선으로 센다
- 2026-11-27 밤샘 실행(구조 검사 이슈 #15)
  - 점검 간격: 1시간(사용자), 매시 7분에 건다
  - 끝낼 시각: 2026-11-27 07:00(사용자), 일이 먼저 끝나면 cron 을 먼저 지운다(기본값)
  - worker: Codex `gpt-6.1-sol` high 1개(사용자), 한도가 끝나면 Gemini 3.8 Flash 최고 effort(기본값)
  - 검토: Claude Opus 5.5 high 1개(사용자), 한도가 끝나면 Sonnet high(기본값), 지적은 그 코드를 쓴 worker 가 고친다(기본값)
  - 적용 확인: Pi 의 local LLM `d0xin-swift-1.5-qwen3.8-27b-uncensored-fp8` 에게 따로 만든 worktree 에서 실수하기 쉬운 일을 시키고 git diff, Orca 화면, conversation-rag 로 본다, 그 worktree 의 수정은 확인 뒤 버린다(사용자)
  - 바꾸는 범위: 이 레포 안만, `~/llms` 와 사용자 홈의 하네스 설정은 고치지 않는다, pstack 은 설치하지도 파일로 받지도 않는다(사용자)
  - 열린 초안 PR #11, #13, #14 는 worker 가 새 구조로 rebase 한다, 밤에는 lint 예외를 새로 달지 않는다(2026-11-27 사용자 답)
  - 밖으로 나가는 일: push, PR, develop merge, PR 댓글은 검사와 검토를 통과하면 한다, 메일과 Slack 은 보내지 않는다(기본값)
  - 물을 것: 없음(2026-11-27 아침 사용자 답, 이슈 decision D4~D6)
- 2026-11-25 사용자 지시 “여기 노트북에서 깔아서 하는건 지금 load 걸리니까 하지말고”. 이번 검증은 GitHub Actions에서 컴파일·시험·패키지 검사를 실행하고 노트북에서는 앱 설치와 실행을 보류한다
- 2026-11-24 야간 작업은 소규모 모의실험 검토, 첫 전사 흐름 초안 PR과 설치 파일 확인을 마치고 04:11 KST에 점검 타이머를 종료했다
- 이미 시작한 작업자 2명은 하던 일을 마친다. 한 명이 끝나면 그 자리를 채우지 않고 이후 작업자를 동시에 최대 1명으로 유지한다. 기본 모델은 Codex Sol high이며 한도를 소진하면 가용한 Gemini Flash의 최고 effort로 넘긴다. 구현 검토는 Claude Opus medium, 한도 소진 시 Sonnet high다. 결함은 해당 코드를 작성한 작업자가 고친다
- 범위: 녹음·파일 가져오기부터 첫 전사와 오류 복구까지 잇고, 별도로 연합학습 모의실험 초안의 비교 조건과 재현성을 검토한다. 실제 기기 조작이나 서명이 필요한 항목은 시험 결과가 있는 범위까지 기록한다
- 물을 것: 없음
- 2026-11-20 밤샘 실행: 오전 7시 한국 시간까지 60분마다 점검한다. 계획 검토자는 Claude Opus 5.5 max, 구현 worker는 Codex Sol high 한 명, 구현 검토자는 Claude Sonnet max다
- 현재 우선순위는 데스크톱 녹음·파일 가져오기부터 첫 전사와 오류 복구까지 잇는 일이다. 후속 작업은 `develop`에서 시작한다. 학습 입력은 사람이 확인한 전사를 쓴다(PD13)
- 원문: "opus 5.5 max 한테 검토 받고 받아들여야 할것만 걸러서 받아들인 후에 바로 구현 시작해 goal 로 잡아서 내일 아침 7시까지 돌아"
- 위임 범위: 별도 worktree에서 구현, 프로젝트의 make target으로 시험, 필요 시 작업 브랜치의 GitHub Actions로 설치 파일을 확인한다. 실제 연합학습 서버와 생산 모델 배포는 이후 작업이다
- 물을 것: 없음
- 2026-11-21 Stitch 시안 반영은 이슈의 [Stitch 시안 반영 지시](0005-2026_11_19-record_transcribe_edit/issue_board.md#2026-11-21-stitch-시안-반영-지시)를 따른다
- 아래 값은 2026-11-19 밤샘 실행 기록이다
- 우선순위 문서: 이 board 5절
- 동시 worker 수와 모델: Sonnet max 2개(2026-11-19 밤샘 실행), 한도가 끝나면 Gemini 3.8 Flash high(기본값)
- 검토 모델: Codex Sol high(2026-11-19 사용자), 검토 지적은 그 코드를 쓴 worker 가 고친다(기본값), 자문 모델: 정하지 않음
- 메인 모델: 계획은 Fable 5.2 xhigh, 계획 뒤부터 Sonnet max(2026-11-19 사용자, 메인이 스스로 바꾼다), 밤이 끝나면 바꾸기 전 설정으로 되돌린다
- 위임: 2026-11-19 "어쨌든 모르겠고 이제 나한테 물어보지 말고 ... 계속 진행을 해", 범위는 이 레포에 push, GitHub 이슈와 PR 만들기와 merge, GitHub Actions 실행, PD4 가 허용한 도구 설치, 유보한 단계: 메일과 Slack 보내지 않음, 집 서버와 유료 클라우드를 쓰지 않음, 서명과 앱 장터 배포를 하지 않음, 레포 설정(공개 범위)을 바꾸지 않음, 끝나는 때: 2026-11-19 09:00
- 점검 간격: 30분(2026-11-19 사용자, 밤샘 실행 동안 그대로 쓴다)
- 멈추는 시각: 2026-11-19 09:00, 일이 다 끝나면 그 전에 cron 을 지운다
- 채우기 중단: 없음
- 환경과 자원 제약: 노트북 M1 Air 16GB, 디스크 여유 49GB(2026-11-19 03:50), 무거운 일(모델 학습과 큰 cargo 빌드)은 한 번에 하나씩, 내려받는 것은 `/Users/min-jo/Documents/Developments/seamone/.tmp/hf` 한 곳에(PD12), 노트북은 전원을 꽂고 덮개를 열어 둔다
- 다른 프로젝트와 합의한 것: 없음

## 4. 이슈
### #1 앱 뼈대(Tauri 2 + Leptos)를 세우고 다섯 플랫폼 설치 파일을 CI 로 만든다 (빈 앱으로 다섯 플랫폼 묶기를 먼저 확인한다)
- 상태: 앱 뼈대를 병합한 뒤 의존 경계, IPC 명령, 검수 조건, 배포할 DMG 검사를 `develop`에 적용했다. 플랫폼별 설치 파일 첫 실행은 별도 시험 기기에서 확인한다. [앱 뼈대 PR (#6)](https://github.com/guny524/seamone/pull/6) · [컴파일과 CI 검사 PR (#12)](https://github.com/guny524/seamone/pull/12)
- 폴더: `project_manage/0001-2026_11_19-app_skeleton_ci` (절대 경로 `/Users/min-jo/Documents/Developments/seamone/project_manage/0001-2026_11_19-app_skeleton_ci`)
- 작업: 기존 작업 사본과 로컬 브랜치를 정리했다
- 선행: 없음, 후속: #3 받아쓰기 엔진 interface 와 속도 측정, #5 녹음과 받아쓰기와 수정 화면
- 막힌 이유: 없음
- 다음 행동: Windows, Linux, Android에서 설치본 첫 화면을 확인한다. macOS는 worker가 확인했다고 보고했다. 사람 시험과 마무리 뒤 이슈를 닫는다

### #2 시작 모델 후보의 한국어 오류율을 같은 잣대로 잰다 (출발점 모델을 고를 근거의 절반)
- 상태: 시작 모델 후보의 오류율 측정은 [PR #7](https://github.com/guny524/seamone/pull/7)로 병합됐다(현재 main 이력의 `7d069d4`). GitHub 이슈는 닫혔다
- 폴더: `project_manage/_done_0002-2026_11_19-start_model_cer` (절대 경로 `/Users/min-jo/Documents/Developments/seamone/project_manage/_done_0002-2026_11_19-start_model_cer`)
- 작업: 시작 모델 측정의 로컬 브랜치를 정리했다. 같은 경로에서 계속 쓰는 작업 사본은 연합학습 모의실험 이슈 항목에 있다
- 선행: 없음, 후속: #4 라벨 없는 FL 모의실험, PD9 시작 모델 결정
- 막힌 이유: 없음
- 다음 측정은 장비에 여유가 있을 때 whisper-large-v3와 늘린 표본으로 진행한다. 연구 lint와 회귀 시험은 GitHub의 Linux 작업에서 실행한다. [연구 회귀 시험](https://github.com/guny524/seamone/actions/runs/45582899012/job/139097103107)

### #3 받아쓰기 엔진 interface 를 세우고 기기별 속도를 잰다 (출발점 모델을 고를 근거의 나머지 절반)
- 상태: 공통 interface, 가짜 엔진과 속도 계산(`e763890`)이 녹음·빠른 검수 병합을 통해 `develop`에 포함됐다. 실제 엔진과 모델별 실측은 남았다
- 폴더: `project_manage/0003-2026_11_19-asr_engine_speed`
- 작업: 공통 interface의 작업 사본과 로컬 브랜치를 정리했다. 다음 작업은 `develop`에서 새 브랜치를 만들어 시작한다
- 선행: 앱 뼈대와 공통 interface는 `develop`에 있다. 후속은 실제 엔진 연결과 속도 실측, 시작 모델 결정이다
- 막힌 이유: 속도 측정(뒤 절반)은 모델 내려받기와 C++ 빌드가 무거워 노트북이 한가할 때 한다
- 다음 행동: `develop`의 앱 호출부와 엔진 interface를 대조하고, 엔진 비교와 M1 속도 측정을 진행한다

### #4 라벨 없는 FL 모의실험으로 오류율을 낮추는 방법을 고른다 (이 프로젝트의 핵심 물음)
- 상태: 작은 규모 실행 끝(기기 8, 기기마다 발화 6, 라운드 2, 파이프라인은 끝까지 돌고 효과는 판정하지 못함), 커밋 0d93e7c 을 브랜치 `guny524/4-unlabeled-fl-sim` 에 push 하고 draft PR https://github.com/guny524/seamone/pull/9 을 열었다, 코드 검토는 아직 받지 않았다
- 폴더: `project_manage/0004-2026_11_19-unlabeled_fl_sim`
- 작업: Orca의 `4-unlabeled-fl-sim` 작업 사본(`/Users/min-jo/orca/workspaces/seamone/2-start-model-cer`)을 보존했다. 모의실험 이슈와 초안 PR을 연결했고 검토 상태로 표시했다
- 야간 작업: 소규모 결과를 재채점했고 연구 시험 129개가 통과했다. 새 환경에서 평가 자료를 학습 전에 검증하고, 교사 옵션 전달과 결과 덮어쓰기를 보완해야 한다. [연합학습 모의실험 이슈 (#4)](https://github.com/guny524/seamone/issues/4)
- 선행: #2 시작 모델 오류율 측정의 평가 코드와 데이터를 쓴다. 후속은 사람 확인 전사를 쓰는 실험과 뒤의 기기 학습 엔진이다
- 막힌 이유: 새 환경 재현을 확인하기 전에 평가 자료 준비와 실행 설정 보존을 보완해야 한다
- 다음 행동: 기존 소규모 실행 결과를 연구 기록으로 보존한다. 다음 LoRA 학습 실험의 입력은 현재 정책에 따라 사람이 확인한 전사로 준비한다

### #5 녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (앱의 첫 쓸모)
- 상태: 데스크톱 녹음·재생·빠른 검수·별도 교정과 모바일 파일 가져오기·터치 화면을 `develop`에 병합했다. 사용자 지시에 따라 오류 판별과 교정은 데스크톱에서만 한다
- 폴더: `project_manage/0005-2026_11_19-record_transcribe_edit`
- 작업: 첫 전사 브랜치 `1cb09ec`는 Chrome 시나리오 33개를 통과한 `3d82dec`와 소스 트리가 같다. GitHub에서 `develop`과 비교하면 첫 전사 화면·시험 파일 여섯 개가 남는다. [첫 전사 흐름 초안 PR (#11)](https://github.com/guny524/seamone/pull/11) · [빠른 검수 키와 시간축 설계](0005-2026_11_19-record_transcribe_edit/quick_review_design.md)
- 선행: 받아쓰기 엔진의 공통 interface가 `develop`에 있고 제품 시작 모델은 속도 실측 뒤 정한다. 학습 엔진은 후속 작업이다
- 인계 기준: `develop`의 병합 커밋 `3ba1047`이 작업분을 포함한다. [녹음과 기기 안 받아쓰기, 빠른 검수·교정 화면 PR (#10)](https://github.com/guny524/seamone/pull/10)
- 다음 행동: 별도 시험 기기에서 첫 실행, 마이크 입력, 모델 선택과 첫 전사를 확인한다. 휴대폰 재생과 앱 간 전송은 [휴대폰 전사 확인과 로컬 전송 (#40)](https://github.com/guny524/seamone/issues/40)에서 다룬다. 사용자 노트북 설치는 3절의 2026-11-25 지시를 따른다

### #15 LLM 실수를 lint, build, compile 에서 거르게 폴더 구조와 검사를 바꾼다 (pstack 개념 적용)
- [구조 검사 이슈 기록](0015-2026_11_27-pstack_structure_checks/issue_board.md). runtime 분리, CI 기준 보호, lint 예외 제거와 장치 출력 기반 재생 확인은 `develop`에 반영했다
- 검수 저장과 재생을 포함한 앱 명령 22개를 공용 타입에 연결했다. Opus 재검토, CI와 패키지 여섯 작업을 확인하고 `develop`에 병합했다. [전체 명령 공용 IPC 타입 PR (#27)](https://github.com/guny524/seamone/pull/27)
- 화면의 개별 Tauri 연결을 구조 검사에서 거절한다. 실제 제품 소스에서 복제 연결과 Rust 모듈 경로·매크로를 이용한 경우의 실패를 확인했다. [화면의 Tauri 직접 연결 검사 PR (#29)](https://github.com/guny524/seamone/pull/29)
- Trunk가 여는 HTML, Cargo manifest와 Tauri가 가져가는 UI 출력을 구조 검사에 연결했다. 대체 HTML·manifest와 빌드 설정을 바꾸는 macOS overlay가 거절됐고 기존 패키지 여섯 작업은 통과했다. [Trunk 진입점 검사 PR (#31)](https://github.com/guny524/seamone/pull/31)
- 인자가 필요한 명령 14개의 잘못된 요청 시험을 공용 목록과 대조한다. 새 명령이 사례 없이 추가되면 CI가 실패한다. [공용 IPC 오류 시험 누락 검사 PR (#33)](https://github.com/guny524/seamone/pull/33)
- 호스트의 Tauri 진입 함수는 공용 IPC 목록에서 생성한다. 구현 함수에 자체 인자를 더하거나 원본 요청 타입으로 바꾸면 컴파일에서 거절한다. [호스트 IPC 타입 경계 PR (#35)](https://github.com/guny524/seamone/pull/35)
- 구조 검사에서 호스트의 직접 등록과 별도 플러그인 명령 훅을 거절한다. 승인된 IPC 진입 함수와 빌드 스크립트는 해시와 경로를 확인한다. [Tauri 별도 등록 검사 PR (#37)](https://github.com/guny524/seamone/pull/37)
- 다음 점검에서는 제품 시작 코드가 공용 등록을 호출하는지 확인한다. 그 호출을 뺀 복제본도 기존 모의 IPC 시험을 통과했다. 실기기 출력 지연은 별도 장치 시험으로 확인한다. [구조 검사 이슈 (#15)](https://github.com/guny524/seamone/issues/15)

### #39 데스크톱·휴대폰 앱과 연합학습 client·server의 폴더와 진입점을 나눈다
- 상태: 플랫폼별 패키징 작업 6개가 통과했다. 기기와 서버에 기본 모델·LoRA 구조·라운드가 맞는지 확인하는 Rust 패키지를 두었다. [앱 패키징과 연합학습 라운드 경계 (초안 PR #46)](https://github.com/guny524/seamone/pull/46)
- 폴더: `project_manage/0039-2026_12_02-fl_component_layout`
- 작업: `guny524/39-fl-layout`, Orca 작업 사본 `/Users/min-jo/orca/workspaces/seamone/39-fl-layout`
- 다음 행동: 새 라운드 계약을 앱·런타임과 연결할 때 기존 `LocalTrainer` 호출 경로와 학습 적격 조건을 유지한다. 실제 로컬 학습, 전송과 집계는 후속 범위다. [앱과 연합학습 폴더 분리 (#39)](https://github.com/guny524/seamone/issues/39)

### #40 휴대폰에서 전사를 들으며 확인하고 같은 네트워크의 데스크톱으로 보낸다
- 상태: 데스크톱이 제목·전사 범위·단어 타이밍을 검사한 뒤에만 WAV를 읽고 해시를 대조한다. 같은 묶음을 되받으면 기존 녹음과 교정 초안을 보존한다. [휴대폰 재생과 데스크톱 전달 묶음 받기 (초안 PR #44)](https://github.com/guny524/seamone/pull/44) · [설치 파일 CI](https://github.com/guny524/seamone/actions/runs/46882455464)
- 폴더: `project_manage/0040-2026_12_02-phone_playback_lan_handoff`
- 작업: `guny524/40-mobile-lan-handoff`, Orca 작업 사본 `/Users/min-jo/orca/workspaces/seamone/40-mobile-lan-handoff`
- 다음 행동: 휴대폰 앱의 보내기 조작을 송신 묶음 생성과 연결하고, 같은 네트워크에서 수락한 데스크톱으로 전송한다. 기기 내 전사와 별도 휴대폰의 실제 출력·시간축 확인도 남았다. [휴대폰 전사 확인과 로컬 전송 (#40)](https://github.com/guny524/seamone/issues/40)

### #41 레포 전용 pstack 검사로 앱과 연합학습 폴더의 import 방향을 강제한다
- 상태: [레포 전용 Cargo 구조 검사 (초안 PR #43)](https://github.com/guny524/seamone/pull/43)를 앱 패키징과 연합학습 라운드 경계 브랜치와 로컬에서 통합했고 구조 검사 176개가 통과했다
- 폴더: `project_manage/0041-2026_12_02-repo_pstack_component_guards`
- 작업: `guny524/41-repo-pstack`, Orca 작업 사본 `/Users/min-jo/orca/workspaces/seamone/41-repo-pstack`
- 다음 행동: 로컬 통합 커밋 `53eb697`의 충돌 해결 diff를 목요일 09:05 예약 검토에 넘긴 뒤, GitHub의 보호 규칙 검토 절차를 따른다. [레포 전용 pstack 검사 (#41)](https://github.com/guny524/seamone/issues/41)

## 5. 순서
### 5-1. 지금 진행하는 이슈와 고른 이유
- 2026-12-02. 앱·연합학습 폴더 분리를 먼저 진행한다. 실제 폴더의 소유권이 정해져야 레포 전용 pstack 검사를 제품 패키지에 적용할 수 있다
- 2026-11-27 밤: [구조 검사 이슈 (#15)](https://github.com/guny524/seamone/issues/15), 사용자 지시로 이 밤의 유일한 일이다
- 앱은 [녹음·받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)의 첫 녹음·파일 가져오기에서 첫 전사까지를 이어 간다. `develop`에서 새 작업 브랜치를 만들어 모델 선택, 처리 중 표시, 결과 화면, 실패 후 복구와 실제 설치 파일 시험을 순서대로 확인한다
- [앱 뼈대 이슈 #1](https://github.com/guny524/seamone/issues/1)은 설치 실행 확인이 남았다. [받아쓰기 엔진 속도 이슈 #3](https://github.com/guny524/seamone/issues/3)은 초안 검토와 실측이 남았다. [연합학습 모의실험 이슈 #4](https://github.com/guny524/seamone/issues/4)는 소규모 실행의 검토와 사람 확인 전사를 쓰는 다음 실험 계획이 남았다
### 5-2. merge 순서와 얽힘
- 앱과 연합학습 폴더 분리를 반영한 뒤 레포 전용 pstack 검사로 네 역할을 모두 강제한다. 휴대폰 로컬 전송을 기존 앱 구조에서 개발할 수 있으나 통합할 때 새 경계를 지킨다
- 두 갈래가 함께 고치는 파일은 맨 위 `Makefile`, `.gitignore`, `README.md`, `.github/workflows/` 다, #1 이 맨 위 `Makefile` 과 CI 를 만들고 #2 는 `research/Makefile` 만 만든다, 맨 위 `Makefile` 에 research target 을 잇는 일은 먼저 merge 된 쪽 위에서 나중 쪽이 한다
### 5-3. 자리가 나면 띄울 순서
1. #3 받아쓰기 엔진 interface 와 속도 측정, #1 merge 뒤 app worker 자리
2. #4 라벨 없는 FL 모의실험, #2 merge 뒤 research worker 자리
3. #5 녹음과 받아쓰기와 수정 화면, `develop`에서 첫 전사 흐름을 잇는다
### 5-4. 새 이슈 후보
- [ ] 연합학습 모의실험 초안 브랜치를 통합할 때 새 연구 시험까지 외부망을 끊은 CI에서 통과하는지 확인한다. 현재 기준 코드의 연구 시험은 104개다. [모의실험 초안 PR (#9)](https://github.com/guny524/seamone/pull/9)
- action 의 commit SHA 와 `scripts/install-tools.sh` 의 `expected_sha256` 을 갱신하는 절차(Dependabot 의 github-actions 갱신 등): 고정한 값은 시간이 지나면 낡는다, 나온 곳 앞 이슈 검토와 worker 보고
- Windows runner 의 `choco install make` 는 판은 고정했지만 해시를 확인하지 않는 외부 설치다: `make` 를 쓰지 않고 한 줄 명령을 Makefile 과 workflow 가 같은 변수에서 읽게 하는 방법, 나온 곳 앞 이슈 worker 보고
- 기기 안 학습 엔진: 얼린 몸통 위의 작은 부분만 학습하는 `Trainer`, Rust 자동 미분 엔진(Burn, Candle) 고르기, 나온 곳 PD8
- FL 서버와 통신 규약: 업데이트 모으기, 공개 라벨 데이터 검증 관문, 나온 곳 PD8
- 폰 가속기로 받아쓰기: Android 와 iOS 의 GPU, NPU 엔진, 나온 곳 PD7
- 두 계층 사이 증류: 데스크톱 계층 모델에서 폰 계층 모델로, 나온 곳 PD6
- 화자 구분과 요약, 나온 곳 PD10
- 서명과 배포: Apple 과 Windows 인증서, 앱 장터, 나온 곳 #1 제외 범위
- 첫 실행의 개인정보 안내와 연합학습 보호 경계, 나온 곳 PD13

## 6. 사용자에게 올릴 것
### 6-1. 확인이 필요한 것 (잠정으로 정하고 진행한 것)
- Android debug 서명 키를 레포(`.github/android/debug.keystore`)에 두었다: 시험용으로 공개된 키라 누구나 같은 서명을 만들 수 있다, release 에는 쓰지 않는다(README 에 적음), 추천은 그대로 두고 release 서명은 서명과 배포 이슈에서 따로 정한다
- 앱 뼈대 이슈의 `make build` 는 노트북에서 돌리지 않고 CI 로만 확인했다(PD4, 메모리 한계)
- 앱 identifier `io.github.guny524.seamone`(앱 뼈대 이슈 board 의 D4), 임시 아이콘(말미잘 모양, `app/src-tauri/app-icon.png`): 앱 장터에 올리기 전까지 바꿀 수 있다, 추천은 그대로
- PD2: 라이선스를 Apache-2.0 으로 정했다
- PD3: 기록을 git 에 두고 공개한다
- PD7: 속도 기준 숫자(데스크톱은 가속기로 실시간의 3배와 CPU 만으로 실시간, 폰은 가속기로 실시간)
- PD8: 라벨 없이 키우는 방향 여섯 가지와 안전장치
### 6-2. 아직 정하지 않은 것 (기다리는 것)
- 큰 학습에 쓸 GPU: 집 서버를 써도 되는지와 클라우드 예산, 2026-11-19 에 물었고 답을 받지 못했다, 오늘 밤은 노트북만 쓴다, 직접 설계한 모델의 증류는 이 답 뒤에 한다
- PD9: 시작 모델, #2 와 #3 의 측정을 기다린다
- 서명: iOS 실기기 설치와 앱 장터 배포에는 사용자의 Apple 개발자 계정이 필요하다
### 6-3. 보고만 하는 것 (원칙에서 바로 나와 메인이 정한 것)
- PD5: Rust, Tauri 2, Leptos
- PD10: 첫 판은 녹음, 받아쓰기, 수정까지
- PD11: 실험은 PyTorch, 앱은 Rust

## 7. 사람 시험 대기
- 앱 뼈대 이슈(#1): 설치 파일을 받아 실행해 첫 화면(`seamone`, `seamone 0.1.0`)이 뜨는지, macOS 는 worker 가 CI 가 만든 앱으로 확인했다고 보고했고(메인 미확인), Windows, Linux, Android 는 대기, 이슈 board 10-4
