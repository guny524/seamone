# seamone 프로젝트 log
(형식은 `project-issue-conductor` skill 의 `references/record-format.md` 7절, 시각 순으로 쌓고 지우지 않는다)

## 2026-11-19 04:10 메인(Fable 5.2 xhigh) 중단과 재개
- 프로젝트를 시작했다, 사용자가 GitHub 에 빈 공개 레포를 만들고 이 노트북에 clone 했다
- 사용자와 정한 것은 `project_decision.md` PD1~PD12, 사용자 원문은 `project_board.md` 2절
- GitHub 이슈 #1~#5 를 만들었다, 순서와 고른 이유는 `project_board.md` 5절
- 밤샘 실행(2026-11-19 09:00 까지)의 값은 `project_board.md` 3절, 사용자에게 물은 다섯 가운데 큰 학습용 GPU 하나는 답을 받지 못해 6-2 에 올렸다

## 2026-11-19 04:17 메인(Fable 5.2 xhigh) 사용자 전달
(밤샘 실행 절차다, 2026-11-19 09:00 까지 메인이 깨어날 때마다 이 순서를 따른다, 값의 원본은 `project_board.md` 3절이다)
### 1. 지금 떠 있는 것
- app worker: #1 앱 뼈대와 CI, Sonnet max, worktree `/Users/min-jo/orca/workspaces/seamone/1-app-skeleton-ci`, 브랜치 `guny524/1-app-skeleton-ci`, 터미널 `term_b522cdf5-deb1-4bf0-a0ca-285d2f4bc264`, 세션 `2e24423d-9a31-4d8f-8f08-04d4faaad311`, 04:12 시작
- research worker: #2 오류율 측정, Sonnet max, worktree `/Users/min-jo/orca/workspaces/seamone/2-start-model-cer`, 브랜치 `guny524/2-start-model-cer`, 터미널 `term_f05b49b0-2a37-4baf-95d0-b68df26ce2b7`, 세션 `0ee282a2-407f-4aab-8af7-8d53d330a854`, 04:12 시작
- 메인 터미널: `term_7c562cef-6922-4364-bf2f-5ff5629c97c2`, 활성 worker 목록은 `.tmp/conductor/workers.txt`, 점검마다의 상태 줄은 `.tmp/overnight/plan.md`
- 잠들지 않게 하는 `caffeinate -dims -t 19000` 이 돌고 있다(09:30 쯤 스스로 끝난다)
### 2. 깨어날 때마다 하는 순서
1. `date '+%H:%M'`, `df -h /Users/min-jo`, `/Users/min-jo/llms/skills/orchestration-cross-cli-review/scripts/orca_check_workers.sh /Users/min-jo/Documents/Developments/seamone/.tmp/conductor` 를 보고 `.tmp/overnight/plan.md` 에 한 줄을 더한다
2. worker 가 창에서 멈췄으면(`dlg=1`, `blocked`) 화면을 읽고 skill `dispatch-worker` 4-1절대로 답한다, 터미널이 끝났으면(`exited`) 그 worktree 에서 `claude --resume <세션> --model sonnet --effort max --permission-mode bypassPermissions` 로 탭을 다시 열고 이어 시킨다
3. 새 보고 파일(이슈 폴더의 `.tmp/report-<번호>.md`)이 있으면 아래 3절대로 확인한다
4. 둘 다 작업 중이고 보고가 없으면 아무것도 고치지 않고 한 줄로 끝낸다
5. 디스크 여유가 15GB 아래면 worker 에게 새로 받기를 멈추게 하고 `.tmp/hf` 에서 지금 쓰지 않는 가중치와 데이터를 지운다(지우기 전에 worker 가 쓰는 중인지 확인한다)
6. 답의 끝에 "물을 것: 있음 N개" 를 적고 `project_board.md` 6-2 의 항목을 맥락, 추천, 답이 없을 때 하는 일과 함께 다시 꺼낸다
### 3. 보고를 받으면
1. 보고 파일, 그 이슈 board 의 7절 체크와 8절, `issue_log.md` 를 읽는다
2. worktree 에서 `git status --short`, `git diff --stat` 을 보고, 그 이슈의 make target 을 메인이 직접 다시 돌린다(#1, #3, #5 는 `make lint test`, #2, #4 는 `make -C research lint test`), research 결과는 한 모델을 골라 저장된 가설 글로 CER 을 다시 계산해 대조한다
3. 맞으면 커밋한다: skill `git-commit` 3-1절대로 파일을 골라 `git add <파일>`, 메시지를 `validate_commit_message.py` 로 확인하고 커밋, `git push -u origin <브랜치>`, 첫 push 뒤 `gh pr create --base main --head <브랜치> --title "<이슈 제목>" --body "Refs #<번호>"`
4. #1 은 push 뒤 CI 가 돈다: `gh run list --branch <브랜치> --limit 5` 로 run id 를 보고 `gh run watch <id> --exit-status` 를 background 로 걸어 끝나면 깨어난다, 실패하면 app worker 세션에 "CI run <id> 가 실패했다, 7-10 대로 로그를 읽고 고쳐라, 보고 파일은 report-<다음 번호>.md" 를 보낸다(탭이 닫혔으면 세션을 다시 연다)
5. worker 에게 일을 보낼 때마다 그 응답 안에서 `orca_wait_worker.sh <터미널> <새 보고 파일> <최대 분>` 을 worker 마다 따로 background 로 건다
6. 보고를 받아들인 turn 에 그 worker 탭을 `orca_close_worker.sh /Users/min-jo/Documents/Developments/seamone/.tmp/conductor <이름>` 으로 닫는다, 곧 이어 시킬 것이면 닫지 않고 같은 세션에 다음 지시를 보낸다
7. 이슈의 칸이 다 끝나면 검토한다: 먼저 skill `review` 와 skill `orchestration-cross-cli-review` 의 `SKILL.md` 2-1절을 읽고 Codex Sol high 로 그 브랜치의 변경을 검토시킨다(검토자에게는 의도를 주지 않고 worktree 절대경로와 기준 commit 만 준다), 지적은 원문을 열어 맞는 것만 그 이슈 board 7절에 칸으로 더해 같은 worker 가 고친다, 고친 뒤 make target 을 다시 돌린다
8. skill `project-issue-conductor` 5절의 커밋 직전 증거 대조(이슈 board 10-2)를 메인이 직접 하고, 통과하면 `gh pr merge <번호> --merge`(squash 하지 않는다, 정리 스크립트가 보통 merge 를 전제로 한다), main 작업 사본에서 `git pull --ff-only`, `orca_cleanup_worktree.sh <worktree> main /Users/min-jo/Documents/Developments/seamone/.tmp/conductor` 로 확인한 뒤 `--apply`, 원격 브랜치는 `git push origin --delete <브랜치>`
9. 이슈 마무리 코멘트를 `gh issue comment <번호>` 로 올리고(skill `project-issue-conductor` 의 `references/templates.md` 5절), 사람 시험이 없는 이슈(#2, #3, #4)는 `gh issue close` 하고 폴더를 `_done_` 으로 `git mv` 한다, 사람 시험이 있는 이슈(#1, #5)는 닫지 않고 `project_board.md` 7절에 올린다
10. `project_board.md` 4절과 그 이슈 board 9, 10절을 고치고 기록을 커밋해 push 한다(기록 커밋은 main 에 바로)
### 4. 다음 일을 띄우는 순서
- app worker 자리: #1 이 merge 되면 #3(받아쓰기 엔진 interface 와 속도 측정), #3 이 merge 되면 #5(녹음, 받아쓰기, 수정 화면)
- research worker 자리: #2 가 merge 되면 #4(라벨 없는 FL 모의실험)
- 띄우는 법은 #1, #2 를 띄운 것과 같다: `orca worktree create --name <번호>-<이름> --repo path:/Users/min-jo/Documents/Developments/seamone --base-branch main --setup skip --no-parent --json`, 저절로 생긴 "Terminal 1" 탭을 닫고, `orca terminal create --worktree path:<worktree> --title "worker <이름> #<번호>" --command "env WORKER_MODEL=sonnet WORKER_EFFORT=max /Users/min-jo/llms/skills/orchestration-cross-cli-review/scripts/claude_worker_wrapper.sh" --json`, handle 을 `.tmp/conductor/workers.txt` 에 `<번호>-<이름> <handle>` 로 적고, 시작 지시 파일은 `project_manage/0001-2026_11_19-app_skeleton_ci/.tmp/start-1.md` 를 본떠 그 이슈 폴더의 `.tmp/start-1.md` 로 쓰고, 짧은 메시지로 그 파일을 가리킨다
- #3 의 속도 측정(7-4)과 #4 의 학습이 같은 노트북에서 겹치면 속도 수치가 틀어진다: #3 의 시작 지시에 "7-3 까지 하고 보고한 뒤 멈춘다" 를 넣고, 메인이 research worker 가 방법 하나를 끝내고 쉬는 때(없으면 "지금 방법이 끝나면 멈추고 보고해라" 를 보내서)에 7-4 를 시킨다, 측정이 끝나면 research worker 를 이어 시킨다
- Sonnet 한도가 끝나 worker 가 멈추면 같은 일을 Gemini 3.8 Flash high(`agy_worker_wrapper.sh`, `WORKER_AGY_SANDBOX=off`, 이슈 폴더와 `.tmp/hf` 를 `WORKER_AGY_ADD_DIRS` 로)로 넘기고 이 log 에 시각을 적는다
### 5. 메인이 정하는 것과 정하지 않는 것
- 정한다: 이슈 board 와 `project_decision.md` 안에서 나오는 구현 선택, worker 의 질문 가운데 기존 결정에서 바로 나오는 것(그 이슈 `issue_decision.md` 에 결정자 메인으로 적고 `project_board.md` 6-3 에 올린다)
- 시작 모델(PD9): #2 와 #3 의 결과가 모두 나오면 PD7 의 기준으로 계층마다 고르고, Codex Sol high 와 Gemini 에게 의견을 받아 `project_decision.md` 에 "[밤사이 결정]" 으로 근거와 함께 적는다, 앱에 고정하는 것은 #5 에서 한다
- 정하지 않는다: `project_board.md` 3절의 유보한 단계(메일과 Slack, 집 서버와 유료 클라우드, 서명과 배포, 레포 설정), 합의한 PD 의 뜻을 바꾸는 것, 이런 것은 `project_board.md` 6-2 에 올리고 그 결정에 기대지 않는 일을 계속한다
- 새 이슈는 만들지 않는다, 후보는 `project_board.md` 5-4 에만 올린다
### 6. 끝내기 (08:40 이후에 깨어났거나 일이 다 끝났을 때)
1. 새 일을 띄우지 않는다, 돌고 있는 worker 세션은 닫지 않는다(보고가 와 있으면 3절대로 확인까지 한다)
2. 끝난 일의 임시 파일을 지운다: 다음에 쓰지 않는 `.tmp/hf` 의 가중치와 데이터, 끝난 이슈의 `.tmp/`, merge 된 worktree, 아직 도는 worker 가 쓰는 것은 남기고 무엇을 왜 남기는지와 지울 조건을 적는다
3. 이 log 에 아침 보고를 쓴다(skill `overnight-autopilot` 4절): 밤새 한 일, 커밋과 push 와 merge 와 close 의 hash 와 제목, [밤사이 결정] 과 근거, 보류 목록과 추천, 멈춘 곳과 까닭, 남은 일, 쓴 모델과 바꾼 때, 끝낸 것과 확인한 것과 확인하지 못한 것을 나눠서
4. 기록을 커밋해 push 하고, `CronList` 로 본 점검 cron 을 `CronDelete` 로 지운다
5. 모델 설정을 되돌린다: `.tmp/overnight/settings-before-switch.tsv` 의 값(모델 `claude-fable-5-2`, Fable effort `xhigh`, Sonnet effort `medium`)대로, 자기 터미널에 `orca terminal send --terminal "$ORCA_TERMINAL_HANDLE" --text "/effort medium" --enter` 를 보내 Sonnet 의 effort 를 되돌린 뒤 `--text "/model claude-fable-5-2" --enter` 를 보내고, 화면에 "Switch model?" 이 뜨면 `--text $'\r'` 로 확인하고, `--text "/effort xhigh" --enter` 를 보낸다, `jq '{model, modelSettings}' ~/.claude/settings.json` 으로 세 값이 돌아왔는지 확인한다

## 2026-11-19 06:20 메인(Sonnet max) 점검
- 상태: app worker 가 첫 보고(`project_manage/0001-2026_11_19-app_skeleton_ci/.tmp/report-1.md`)를 썼다, research worker 는 LoRA 시험을 쉬는 중이고 보고 없음
- 메인이 직접 확인한 것: 06:07 worktree 에서 `CARGO_BUILD_JOBS=1 nice -n 10 make lint` EXIT=0, `make test` EXIT=0(시험 4개 통과: core 3개와 command 1개), 커밋 대상 77개 파일에 `.tmp`, `target`, `gen`, `dist` 와 비밀값이 섞이지 않음
- 한 일: 커밋 24ff6d2(`feat: Tauri 2 앱 뼈대와 다섯 플랫폼 설치 파일 CI 를 추가`, 77개 파일)를 브랜치 `guny524/1-app-skeleton-ci` 에 push, draft PR https://github.com/guny524/seamone/pull/6 을 열었다(`build.yml` 이 pull_request 에서만 돌아서), CI 세 개(ci push, ci pull_request, build pull_request)가 06:10 에 시작했다
- 정한 것: 노트북 메모리가 한계라 로컬 `make build` 와 `cargo tauri dev` 는 하지 않고 설치 파일은 CI 로만 확인한다(프로젝트 PD4 에서 나온 결정, 메인), 이 이슈 완료 기준의 로컬 `make build` 와 창 확인은 CI artifact 와 사람 시험으로 대신한다
- 고친 것: 이 레포의 커밋 작성자 메일을 회사 메일에서 GitHub noreply 주소로 바꿨다(레포 로컬 설정), 이미 push 한 두 커밋은 그대로이고 사용자에게 올린다(project_board 6-2)
- 실수: 06:15 의 커밋 e6ea2be 는 메시지(`docs: 앱 뼈대 보고 확인과 CI 시작을 기록에 적음`)와 달리 두 worker 가 쓰던 이슈 기록(두 이슈의 issue_board, issue_decision, issue_log)만 담았다, 기록 편집 스크립트가 중간에 멈췄는데 뒤 명령(커밋과 push)이 그대로 실행돼서다, 내용은 worker 의 정상 기록이라 되돌리지 않고 이 항목으로 바로잡는다
- 다음: app worker 가 CI 로그를 읽고 고쳐 report-2.md 를 쓰면 메인이 확인해 push 한다, 06:22 에 CI 결과를 한 번 본다(일회성 cron), Claude Code 가 메모리 부족으로 메인의 background 대기 둘을 멈춘 뒤 새 대기는 걸지 않았다

## 2026-11-19 06:28 메인(Sonnet max) 검토
- 상태: GitHub Actions 세 개(ci 의 push 와 pull_request, build 의 pull_request)가 모두 성공했다, build 의 job 6개(ios, android, desktop 의 windows-x86_64, macos-arm64, macos-x86_64, linux-x86_64)가 모두 성공이고 건너뛴 단계는 macOS 와 Windows 의 "Install the Tauri Linux dependencies" 뿐이다(기대한 것)
- 메인이 직접 확인한 것: 받은 artifact 의 이름, 크기, 형식 — Android `app-universal-debug.apk` 49.8MB(zip), iOS `seamone-ios-simulator.zip` 14.6MB, macOS `seamone_0.1.0_aarch64.dmg` 2.1MB 와 `seamone_0.1.0_x64.dmg` 2.3MB, Windows `seamone_0.1.0_x64_en-US.msi` 2.1MB 와 `seamone_0.1.0_x64-setup.exe`(NSIS) 1.4MB, Linux 78MB 는 내려받는 중이라 이름과 형식은 아직 확인하지 못했다
- 한 일: 검토를 시작했다, 검토자는 Codex Sol(`gpt-6.1-sol`) high 읽기 전용(`-s read-only`), 의도를 주지 않고 변경과 레포만 보게 했다, 시작 전 worktree 의 미커밋 변경은 0 줄(스냅샷 `.tmp/review/status-before-1.txt`), 대상은 커밋 24ff6d2 하나(77개 파일, Cargo.lock 5416줄 포함)
- 정한 것: 검토자를 Claude 의 background 명령이 아니라 Orca 터미널에 띄웠다(Claude Code 가 메모리 부족일 때 background 명령을 멈추므로), 결과는 파일로 받고 다음 점검에서 읽는다
- 다음: 검토 결과를 읽고 지적마다 원문을 열어 맞는 것만 이슈 board 7절에 칸으로 더한다, 검토 지적을 고친 뒤에는 lint 와 test 를 다시 돌리고 CI 를 다시 보고 재검토는 두 번까지

## 2026-11-19 06:58 메인(Sonnet max) 검토
- 검토: Codex Sol(`gpt-6.1-sol`) high 읽기 전용, 06:25 시작 06:30 끝, 앞뒤 미커밋 변경 같음(스냅샷 `.tmp/review/status-before-1.txt` 와 `status-after-1.txt`), 대상은 커밋 24ff6d2 하나, 원문은 `.tmp/review/codex-1.md`(세션 `01a1f08d-4843-7021-a551-da6656dd58f7`), 검토자는 clippy 와 시험을 sandbox 쓰기 거부로 돌리지 못했고 서식 검사는 통과했다고 보고했다
- 지적 네 개를 메인이 원문을 열어 모두 맞다고 확인했다
  - 낮음, 방향: CI 의 desktop job 은 `cargo tauri build` 를 직접 부르고(`.github/workflows/build.yml:77`) `Makefile` 의 `build` target 은 CI 가 쓰지 않으며 README 3-2 는 로컬 설치 파일 빌드를 안내해 프로젝트 결정 PD4 와 어긋난다 -> 받음, CI 가 `make build` 를 부르게 하고 README 를 고친다
  - 중간, 결함: `scripts/install-tools.sh` 가 받은 압축 파일의 해시를 확인하지 않고, 두 workflow 의 `uses:` 12곳이 이동 가능한 태그다 -> 받음, 해시 확인과 commit SHA 고정
  - 중간, 결함: Android CI 의 debug 서명 키가 실행마다 새로 생겨 덮어 설치가 거부될 수 있다 -> 받음(추론이라 재현은 못 한다), `actions/cache` 로 키를 고정하고 두 번 돌려 확인
  - 낮음, 결함: command 시험이 `generate_handler!` 등록 누락과 화면의 command 이름 오타를 잡지 못한다 -> 받음, command 이름 상수 하나와 `tauri::test` 로 IPC 시험, 일부러 어긴 구현으로 시험이 실패하는지도 본다
- 해당 없음으로 둔 지적: 없음
- 처리: 네 칸을 `project_manage/0001-2026_11_19-app_skeleton_ci/.tmp/review-cells-1.md` 에 쓰고 app worker 에 보냈다(이슈 board 7절 끝에 7-12 부터 7-15 로 옮겨 적어 차례로 고치고 report-2.md 를 쓴다), 검토자 터미널 탭은 닫았다
- 다음: report-2.md 를 확인해 커밋과 push, CI 확인(Android 키 고정은 `gh run rerun` 으로 두 번째 실행까지), 재검토 한 번(두 번까지)

## 2026-11-19 07:58 메인(Sonnet max) 점검
- 상태: 두 worker 가 보고를 썼다, app worker 의 두 번째 보고(`project_manage/0001-2026_11_19-app_skeleton_ci/.tmp/report-2.md`)와 research worker 의 첫 보고(`project_manage/0002-2026_11_19-start_model_cer/.tmp/report-1.md`)
- 앱 뼈대(app worker 보고 2): 검토 지적 네 개를 파일 8개에 고쳤다, 메인이 직접 확인한 것: worktree 에서 `make lint`, `make test` EXIT=0(시험 4개, IPC 시험 포함), build.yml 과 install-tools.sh 의 diff 를 읽었고, 고정한 action SHA 다섯 개(checkout, upload-artifact, setup-java, rust-cache, cache)가 각 이동 태그의 현재 commit 과 같음을 `gh api` 로 대조했다, 커밋 4c4d2e4(`fix: 설치 도구 해시 확인, action SHA 고정, Android 키 고정, IPC 시험 추가`)를 push 해 CI 가 07:52 에 다시 시작했다
  - worker 가 CI 가 만든 macOS 앱을 이 노트북에서 실행해 첫 화면(`seamone`, `seamone 0.1.0`, 화면이 IPC 로 command 를 불러 받은 값)을 확인했다고 보고했다(캡처는 이슈 폴더 `.tmp/macos-arm64-app-window.png`), 이 확인은 worker 주장이고 메인이 직접 확인하지는 않았다
  - worker 가 정리하다 메인이 쓴 `.tmp/start-1.md` 를 `rm -f` 로 지웠고 같은 글로 다시 썼다고 스스로 보고했다
  - 남은 CI 확인: Windows 의 `choco install make` 와 `make build`, 해시 확인이 세 OS 에서 통과하는지, Android 키 고정의 두 번째 실행(`gh run rerun`)
- 시작 모델 오류율(research worker 보고 1): 메인이 직접 확인한 것: `make -C research lint`, `make -C research test` EXIT=0(51개 통과), 저장된 가설 글에서 내 독립 코드(레포 코드를 쓰지 않음)로 센 오류율이 보고와 같다(Qwen3-ASR-1.7B 한국어 56개 4.53%, whisper-large-v3-turbo 5.83%, whisper-small 앞 56개 7.65%)
  - 결과(worker 보고, 같은 한국어 발화 64개 합산): Qwen3-ASR-1.7B 4.19%, whisper-large-v3-turbo 5.44%, whisper-small 7.47%, whisper-base 13.89%, 영어 40개는 1.78%, 2.42%, 3.68%, 5.30%, 1.7B 와 turbo 의 차이가 표준오차의 약 2.7배라 확정은 아니다, LoRA 는 Apple GPU 에서 글 디코더만 붙이는 범위로 whisper-small, turbo, Qwen3-ASR-1.7B(묶음 1) 가 돌았고 Qwen3-ASR-1.7B 묶음 4 는 GPU 메모리 한도를 넘었다
  - worker 가 스스로 적은 규칙 이탈: 05:58 지시와 달리 whisper-small LoRA 시험을 06:20 까지 돌렸고(멈춘 시각 06:20), 모델 실행을 겹쳐 돌렸으며, 시간 한도를 넘겼고, 지시한 표본보다 적게 쟀다(부하와 디스크 때문), 메인은 근거가 메모리 부족의 실제 신호와 맞아 받아들였고 앞으로는 이탈하기 전에 근거를 board 4-2 에 먼저 적게 했다
  - worker 가 `~/.cache/uv/archive-v0` 에서 쓰는 중이 아닌 항목 487개를 지워 uv 캐시가 9.8GB 에서 1.3GB 로 줄었다(memory 의 다시 받을 수 있는 캐시 규칙, 쓰는 중인 6개는 `ps` 로 가려 두었다)
  - 이슈 board 2-3절의 "Whisper 는 MIT" 를 모델 카드 license 태그대로 고쳤다(large-v3-turbo 만 MIT, base, small, large-v3 는 Apache-2.0)
  - 커밋 65bb8c4(`feat: 시작 모델 후보의 오류율 측정 코드와 결과 문서를 추가`, 새 파일 26개)를 push 하고 draft PR https://github.com/guny524/seamone/pull/7 을 열었다, 이 브랜치에는 workflow 가 없어 CI 가 돌지 않는다
- 정한 것(메인): 표본을 더 늘리는 일(Zeroth 60개)은 부하가 낮을 때로 미룬다(다음에 돌릴 명령은 보고에 있다), Qwen3-ASR-0.6B 와 whisper-large-v3 는 받지 않는다, 시작 모델은 속도 측정을 기다려 결정한다(프로젝트 PD9)
- 한 일: Codex Sol high 읽기 전용 검토를 시작했다(07:55, 결과 `.tmp/review/codex-2.md`, 시작 전 스냅샷 `.tmp/review/status-before-2.txt`), research worker 에게 다음 일(라벨 없는 FL 모의실험, 작은 규모, 08:35 까지, 파이프라인을 끝까지 돌려 보는 목적)을 보냈다(`project_manage/0004-2026_11_19-unlabeled_fl_sim/.tmp/start-1.md`)
- 실수: 앱 뼈대 커밋을 처음 시도할 때 zsh 가 파일 목록 변수를 낱말로 나누지 않아 `git add` 가 실패했다, 뒤 명령은 `&&` 로 이어져 커밋과 push 는 일어나지 않았고 파일 이름을 직접 적어 다시 했다

## 2026-11-19 08:12 메인(Sonnet max) 점검
- 앱 뼈대 CI 확인(일회성 점검): 고친 커밋 4c4d2e4 의 `ci` 둘과 `build`(job 6개)가 모두 성공했고 artifact 6개가 다시 올라왔다, 메인이 직접 확인한 것
  - 7-12(CI 가 `make build` 를 부름): Windows 에서 `choco install make --version=4.4.1` 이 되고 `make build TAURI_BUILD_ARGS="--target x86_64-pc-windows-msvc --bundles nsis,msi"` 가 `cargo tauri build` 를 돌려 `release` 빌드가 끝났다, macOS, Linux 도 같은 명령으로 통과
  - 7-13(고정): 해시 확인을 통과해 세 OS(macOS, Linux, Windows)에서 도구가 설치됐다(`설치했다:` 줄), `uses:` 13곳은 이동 태그의 현재 commit 과 같은 SHA 로 고정돼 있다
  - 7-14(Android 서명 키): 첫 실행은 `keystore cache-hit: ''`(miss)에 키 2618바이트가 생겼고 sha256 `0dea05701b58e9e2483b0635b5a0ecbcd0b2b2516c890d91269a39d6e2c8a578`, 같은 run 을 `gh run rerun` 으로 다시 돌린 두 번째 실행은 `cache-hit: 'true'` 에 같은 파일 시각과 같은 sha256 이다, 이 키는 시험용이고 release 에 쓰지 않는다는 주석이 workflow 에 있다
  - 7-15(IPC 시험): 맨 위 `make test` 가 Ubuntu CI 에서 통과(첫 CI 는 macOS 로컬 시험으로만 확인했던 것), 일부러 어긴 구현에서 시험이 실패하는 것은 worker 가 로컬에서 보였다
- 앱 뼈대 재검토: Codex Sol high 읽기 전용 두 번째 검토를 08:07 에 시작했다(이전 지적 네 개의 건별 판정과 새 지적을 요청, 결과 `.tmp/review/codex-3.md`, 시작 전 스냅샷 `.tmp/review/status-before-3.txt`)
- 시작 모델 오류율 검토 결과(Codex Sol high, 07:55 시작 08:03 끝, 원문 `.tmp/review/codex-2.md`, 검토자는 `make -C research test` 를 sandbox 의 uv 잠금 파일 쓰기 거부로 돌리지 못했다고 보고했다)
  - 지적 여섯 개를 메인이 코드 원문을 열어 모두 맞다고 확인했다
    - 중간, 결함: `data.py:158-161` 의 `_drop_hub_cache` 가 공유 `HF_HOME/hub/datasets--<저장소>` 폴더를 통째로 지운다(같은 저장소의 다른 파일과 다른 실행이 받은 학습 조각까지, 지금 진행 중인 라벨 없는 FL 모의실험이 Zeroth-Korean 학습 조각을 받으면 겹친다)
    - 중간, 결함: `hypotheses.py:10-13` 이 중단으로 마지막 줄이 잘린 가설 파일을 못 읽어 재개가 막힌다
    - 중간, 결함: `lora_probe.py:161-169` 가 기울기가 없는 가중치와 비유한 손실을 성공으로 본다
    - 중간, 결함: 모델 판(결과 문서 24-26줄에 적힌 커밋)을 `transcribe.py`, `prefetch.py`, `lora_probe.py` 의 로더가 쓰지 않아 재실행 결과가 섞일 수 있다
    - 중간, 결함: `data.py:260-266` 의 음성 cache 가 데이터 판과 표본을 검사하지 않고 존재만 본다
    - 낮음, 방향: 결과 문서 185줄의 "되풀이하는 환각은 없었다" 가 두 배 길이 검사만으로 단정한다(`score.py:30-35`)
  - 처리: 여섯 개 모두 받음(해당 없음으로 둔 것 없음), `.tmp/review-cells-2.md` 로 research worker 에게 보냈다(이슈 board 7절 끝에 7-9 부터 7-14), 지금 하는 라벨 없는 FL 모의실험보다 먼저 08:30 까지 고치게 했고 그 일의 한도는 08:50 으로 늘렸다
  - 검토자의 도구(Serena)가 worktree 에 만든 `.serena/` 폴더는 지웠다(커밋에 들어가지 않았다)
- 받아쓰기 엔진 이슈: app worker 에게 앞 절반(interface 와 가짜 엔진과 엔진 후보 조사와 순수 함수)을 08:00 에 보냈다(앞 뼈대 이슈와 같은 worktree, 무거운 일 없이 08:35 까지, 새 파일은 별도 브랜치 `guny524/3-asr-engine-speed` 로 메인이 커밋한다)
- 라벨 없는 FL 모의실험: research worker 가 08:08 까지 `fedavg.py`, `fl_data.py`, `fl_sim.py`, `fl_train.py`, `pseudo_label.py` 와 시험 4개 파일을 만들었다(새 파일, 아직 안 읽음)

## 2026-11-19 08:42 메인(Sonnet max) 점검
- 앱 뼈대: 두 번째 검토(08:07 시작 08:13 끝) 결과를 읽었다, 이전 지적 네 개는 고쳐짐 셋과 일부 하나, 새 지적 둘(낮음 README, 중간 Android 키 보존)을 원문으로 확인해 모두 받았다
  - 고친 것: README 의 `make build` 설명을 데스크톱으로 한정(커밋 c2c9e91), Android debug 서명 키를 캐시가 아니라 레포 `.github/android/debug.keystore` 로 두었다(커밋 2337513, 키는 첫 CI 가 만든 것을 artifact 로 받아 커밋, sha256 dba5f1e5d6cd77045250f3d641da991ed6de0010c9a1ea422ba5be980d8aa08d), workflow 는 빌드 뒤 APK 를 올리기 전에 `cmp` 로 서명에 쓰인 키가 레포 키와 같은지 확인한다
  - 메인이 직접 확인한 것: 마지막 CI(`ci` 둘, `build` 의 job 6개)가 모두 success, Android job 로그에 `committed keystore: 'true'` 와 레포 키와 같은 sha256, 이슈 board 10-2 증거 대조 통과(사람 시험 대기)
  - PR https://github.com/guny524/seamone/pull/6 을 ready 로 바꿔 merge 했다(merge 커밋 8f7e917, 2026-11-19 08:36), main 작업 사본은 `git pull --ff-only` 로 맞췄다, GitHub 이슈에 진행 요약 댓글을 올렸다
  - 실수: 시험용 키 artifact 를 받는 명령이 폴더가 없어 한 번 실패했고 뒤 명령은 `&&` 로 멈춰 아무것도 커밋되지 않았다(폴더를 만들고 다시 받았다)
- 받아쓰기 엔진: app worker 의 첫 보고(08:22)를 확인했다, 메인이 직접 확인한 것: `make lint`, `make test` EXIT=0(시험 27개 통과, worker 가 새로 쓴 것은 23개), 커밋 e763890(`feat: 받아쓰기 interface, 전사 조각 타입, 가짜 엔진, 실시간 배수 계산을 추가`, 8개 파일)를 별도 브랜치 `guny524/3-asr-engine-speed` 에 push 하고 draft PR https://github.com/guny524/seamone/pull/8 을 열었다, 엔진 후보 조사 결과(whisper-rs 와 qwen-asr 를 잠정 선택, Candle 은 대안)는 worker 가 조회한 값이고 메인이 재조회하지는 않았다
- 시작 모델 오류율: research worker 의 보고 2(08:24)를 확인했다, 메인이 직접 확인한 것: `make -C research lint`, `make -C research test` EXIT=0(111개 통과), 삭제 범위 검사(`remove_inside`)와 잘린 가설 파일 복구(`_parse`, `repair_hypotheses`) 코드를 읽었다, 커밋 6d642da(`fix: 측정 코드의 cache 삭제 범위, 판 고정, 재개와 LoRA 판정을 검토대로 고침`, 16개 파일)을 push 했다(PR 7 에 더해짐, 라벨 없는 FL 모의실험 몫의 변경은 뺐다)
  - 두 번째 검토(08:31 시작 08:36 끝): 이전 지적 여섯 개는 고쳐짐 넷과 일부 둘, 새 지적 셋(중간 셋: 세트별 cache 의 실행 간 배제 없음, 측정 설정 파일의 비원자적 쓰기, 표본 목록이 바뀌어도 설정 대조 통과)을 원문으로 확인했다, 세트별 cache 의 동시 실행 경쟁은 지금 한 worker 가 쓰는 환경에서는 드물지만 맞는 지적이다
  - 처리: 세 개를 모두 받아 `.tmp/review-cells-3.md` 로 research worker 에게 보냈다(08:50 까지), 검토 반복이 두 번에서 멈추는 규칙(review skill 4절)이라 세 번째 검토는 하지 않고 시험과 diff 로 메인이 확인한다
- 정리: 끝난 검토자 탭 셋을 닫았다, 끝난 일의 임시 사본은 지웠다(`.tmp/ci-artifacts`, 검토 도구가 만든 `.serena/`)

## 2026-11-19 08:55 메인(Sonnet max) 점검
- 시작 모델 오류율: research worker 의 보고 3(08:45)을 확인했다, 메인이 직접 확인한 것: `make -C research lint`, `make -C research test` EXIT=0(129개 통과), 세트별 잠금(`fcntl.flock`)과 `prepare_audio` 의 잠금 뒤 재확인 코드를 읽었다, worker 가 일부러 어긴 구현 아홉 가지에서 시험이 실패하는 것을 확인했다고 보고했고 메인은 이것을 다시 하지 않았다
- 커밋 398e2fb(`fix: 측정 코드의 준비 잠금, 설정 원자적 쓰기, 표본 목록 대조를 검토대로 고침`, 6개 파일)을 push 했다(README 는 이 이슈 몫의 한 줄만 `git apply --cached --unidiff-zero` 로 골랐다), 세 번째 검토는 하지 않았다(두 번에서 멈추는 규칙)
- PR https://github.com/guny524/seamone/pull/7 을 ready 로 바꿔 merge 했다(merge 커밋 7d069d4, 08:52), 이슈 마무리 코멘트를 올리고 이슈를 닫았고 폴더를 `_done_0002-2026_11_19-start_model_cer` 로 옮겼다(git 이 추적하지 않는 `.tmp/` 가 같이 가도록 `mv` 로 옮기고 `git add -A` 로 rename 을 잡았다)
- 앱 뼈대의 app worker 터미널은 Claude 프로세스가 끝나 있었다(할 일이 없는 상태라 다시 띄우지 않았다)

## 2026-11-19 08:58 메인(Sonnet max) 사용자 보고(아침 보고)
- 요점: 밤새(04:10 부터 08:58) 앱 뼈대와 시작 모델 오류율 측정 이슈를 merge 하고 끝냈다, 받아쓰기 엔진과 라벨 없는 FL 모의실험은 작은 규모의 앞 절반을 draft PR 로 올렸고, 노트북 메모리가 한계라 큰 일은 하지 않았다
- 이슈와 PR
  - 앱 뼈대(이슈 1): PR https://github.com/guny524/seamone/pull/6 merge(8f7e917), GitHub Actions 가 macOS dmg 둘, Windows exe 와 msi, Linux deb 와 AppImage, Android debug apk, iOS 시뮬레이터 zip 을 서명 없이 만든다(모두 CI 로 확인, 형식도 받아 확인), 사람 시험(설치 파일 실행)이 남아 이슈는 열려 있다
  - 시작 모델 오류율(이슈 2): PR https://github.com/guny524/seamone/pull/7 merge(7d069d4), 이슈 닫음, 결과는 `research/results/2026_11_19_start_model_cer.md`
  - 받아쓰기 엔진(이슈 3): 앞 절반(interface, 전사 조각 타입, 가짜 엔진, 순수 함수, 엔진 후보 조사)을 draft PR https://github.com/guny524/seamone/pull/8(커밋 e763890), 코드 검토 아직
  - 라벨 없는 FL 모의실험(이슈 4): 작은 규모 실행을 draft PR https://github.com/guny524/seamone/pull/9(커밋 0d93e7c), 코드 검토 아직
  - 녹음, 기기 안 받아쓰기, 수정 화면(이슈 5): 시작하지 못했다(받아쓰기 엔진 interface 가 먼저)
- 얻은 것(근거는 결과 문서, 표본이 작아 확정은 아니다)
  - 한국어 오류율(같은 발화 64개): Qwen3-ASR 1.7B 4.19%, whisper-large-v3-turbo 5.44%, whisper-small 7.47%, whisper-base 13.89%, 영어 40개는 1.78%, 2.42%, 3.68%, 5.30%, 앞 둘의 차이는 표준오차의 약 2.7배
  - 글 디코더만 붙이는 LoRA 는 Apple GPU 에서 whisper-small, turbo, Qwen3-ASR 1.7B(묶음 1)가 돈다, 업데이트 크기는 글 디코더 LoRA 한 벌 2.4MB
  - 라벨 없는 FL 모의실험은 파이프라인이 끝까지 돈다, 이 규모(기기 8, 발화 6, 라운드 2)로는 효과를 판정하지 못했다(차이가 모두 표준오차의 1.3배 이하), 큰 규모를 돌려야 한다
  - 시작 모델은 아직 정하지 않았다(프로젝트 PD9): 오류율은 Qwen3-ASR 1.7B 가 앞서고 속도는 받아쓰기 엔진 이슈의 뒤 절반에서 잰다
- 밤사이 결정은 Seamone main agent session이 근거와 함께 기록했다. [사용자 확인 대기 항목](project_board.md#6-1-확인이-필요한-것-잠정으로-정하고-진행한-것)은 별도로 관리한다
  - 프로젝트 결정 PD2(라이선스 Apache-2.0), PD3(기록을 git 에 두고 공개), PD5(Rust, Tauri 2, Leptos), PD7(속도 기준 숫자), PD8(라벨 없이 키우는 방향 여섯 가지), PD10(첫 판은 녹음과 받아쓰기와 수정까지), PD11(실험은 PyTorch), 근거는 각 결정 항목
  - 앱 뼈대의 로컬 `make build` 와 창 확인은 하지 않고 설치 파일은 CI 로만 확인(PD4 와 메모리 한계), Android debug 서명 키를 레포에 둠(시험용으로 공개된 키), 검토는 두 번에서 멈추고 메인이 시험과 diff 로 확인, background 대기 명령은 시스템이 메모리 부족으로 멈춘 뒤 다시 걸지 않고 점검 cron 으로 보고 파일을 직접 확인, 라벨 없는 FL 모의실험과 받아쓰기 엔진은 작은 규모와 앞 절반으로 줄임
- 사용자에게 묻고 답을 못 받은 것(project_board 6-2): 집 서버 RTX 3060 Ti 를 큰 학습에 써도 되는지(추천: 써도 된다, 답이 없어 노트북만 씀), 이미 push 한 두 커밋(158c9d3, 3169495)의 작성자 메일이 회사 메일이라 공개 레포에 드러난 것을 main 에 force push 로 바꿀지(추천: 새 레포인 지금 바꾼다, 답이 없어 그대로 둠, 06:09 부터 새 커밋은 noreply 주소)
- 검토: Codex Sol(`gpt-6.1-sol`) high 읽기 전용 네 번(앱 뼈대 둘, 시작 모델 둘), 지적 열다섯 개(낮음 넷, 중간 열하나)를 모두 원문으로 확인해 받아 고쳤다, 해당 없음으로 둔 것은 없다, 받아쓰기 엔진과 라벨 없는 FL 모의실험의 코드는 아직 검토받지 않았다
- 쓴 모델: 계획 Fable 5.2 xhigh(04:10 쯤까지), 이후 메인 Sonnet 5.5 max(04:18 에 바꿈), worker 둘 Sonnet 5.5 max, 검토 Codex Sol high, Gemini 로 넘기는 일은 없었다(worker 한도 소진 없음)
- 실수와 정정(숨기지 않는다)
  - 06:15 의 기록 커밋 e6ea2be 는 메시지와 달리 두 worker 의 이슈 기록만 담았다(편집 스크립트가 멈췄는데 뒤 명령이 커밋과 push 를 했다), 내용은 정상이라 되돌리지 않고 log 에 바로잡았다
  - 05:07 에 다시 받을 수 있는 Go, gradle, npm 캐시를 지울 때 도는 프로세스를 확인하는 명령과 지우는 명령을 한 번에 묶어, 다른 세션의 `go test` 와 gradle, kotlin 데몬이 쓰던 캐시까지 지웠다(go test 는 지운 뒤 끝났고 결과는 못 봤다, 데몬은 살아 있다)
  - 공개 레포의 첫 두 커밋 작성자 메일이 회사 메일이다(위 질문)
  - 마무리에서 이 셸의 `rm` 이 휴지통으로 보내는 별칭이라 지운 가중치와 빌드 폴더 12GB 가 휴지통에 들어갔고, 내가 넣은 네 항목만 정확한 이름으로 영구 삭제해 디스크 여유를 21GB 에서 33GB 로 되돌렸다
  - zsh 가 파일 목록 변수를 낱말로 나누지 않아 커밋 명령이 한 번 실패했고, 시험용 키 artifact 받기가 폴더가 없어 한 번 실패했다(둘 다 뒤 명령이 `&&` 로 멈춰 피해는 없었다)
  - worker 들이 스스로 보고한 것: app worker 가 정리하다 메인이 쓴 `.tmp/start-1.md` 를 지우고 같은 글로 다시 썼다, research worker 가 05:58 지시와 달리 LoRA 시험을 06:20 까지 돌렸고 모델 실행을 겹치고 시간 한도를 넘겼으며 표본을 지시보다 적게 쟀다(부하와 디스크 때문)
- 끝낸 것, 확인한 것, 확인하지 못한 것
  - 끝낸 것: 앱 뼈대 merge, 시작 모델 오류율 merge 와 이슈 닫음
  - 메인이 직접 확인한 것: 로컬 `make lint`, `make test` 와 `make -C research lint`, `test` 통과, CI 결과(여덟 번의 run 이 모두 success), 설치 파일 여덟 개의 형식, Android 키가 레포 키와 같은 sha256, 독립 코드로 센 오류율이 보고와 같음, crates.io 에서 엔진 crate 의 판과 라이선스
  - 확인하지 못한 것: 설치 파일을 실제 기기에서 실행해 첫 화면이 뜨는지(macOS 는 worker 가 CI 앱으로 확인했다고 보고했고 메인은 못 봄, 나머지 대기), 엔진 후보의 모바일과 Windows 빌드, 일부러 어긴 구현에서 시험이 실패하는 확인(worker 가 보고했고 메인은 다시 하지 않음), 라벨 없는 FL 모의실험의 효과, 받아쓰기 엔진과 FL 코드의 검토
- 남은 일(우선순위 순): 1) 앱 뼈대 사람 시험, 2) 받아쓰기 엔진 앞 절반 검토와 merge, 뒤 절반(엔진을 feature 뒤에 넣어 CI 빌드, 속도 측정, 시작 모델 결정), 3) 라벨 없는 FL 큰 규모 실행(약 3시간)과 코드 검토, 4) 녹음과 받아쓰기와 수정 화면, 5) research 의 시험을 CI 에서 돌리기, 서명과 배포, 개인정보 안내(project_board 5-4)
- 자원(마무리에서 지움): `.tmp/hf` 의 가중치 6.8GB, 앞 이슈 worktree 의 `target/` 4.6GB, 시작 모델 worktree 의 `research/.venv` 1.3GB 를 지웠다(다시 받거나 다시 만들 수 있다, 디스크 여유 33.5GB), 남긴 것: worktree 둘(`/Users/min-jo/orca/workspaces/seamone/1-app-skeleton-ci` 는 브랜치 `guny524/3-asr-engine-speed`, `2-start-model-cer` 는 `guny524/4-unlabeled-fl-sim` 를 쓴다, 그 PR 이 merge 되면 `dispatch-worker` skill 6절로 정리), 시험 음성 `.tmp/hf/seamone_eval` 169MB 와 가설 글(`.tmp/research/hyp/`, 다시 만들 수 없는 측정 증거), 이 레포의 `.tmp/review/` 의 검토 원문
- 점검 cron 과 일회성 점검을 모두 지웠고 모델 설정은 되돌렸다(아래 마지막 줄)
- 08:57 마무리 확인: 점검 cron 둘(주기 점검 90bfd2b1, 끝내기 일회성 cc9b85bd)을 지웠다, 모델 설정을 되돌렸다(`~/.claude/settings.json` 의 model `claude-fable-5-2`, Fable effort `xhigh`, Sonnet effort `medium`, 바꾸기 전 값과 같다), worker 탭 둘과 검토자 탭을 모두 닫았고 메인이 띄운 `caffeinate` 를 끝냈다, 08:58 로 걸어 둔 끝내기 일회성 점검은 그 전에 같은 일을 마쳐 지웠다

## 2026-11-19 09:25 메인(Opus) 사용자 전달
- 사용자 지시(2026-11-19): "이전 commit 도 edit 해 guny524@gmail.com 을 쓰게 local 에서 전부 바꾸고 push force 해"
- 한 일: 로컬 브랜치 다섯(main, guny524/1-app-skeleton-ci, guny524/2-start-model-cer, guny524/3-asr-engine-speed, guny524/4-unlabeled-fl-sim)을 `git filter-branch --env-filter` 한 번으로 다시 써서 23개 커밋의 작성자와 커미터 메일(`mingi.jo@zeroone.ai`, `43983919+guny524@users.noreply.github.com`)을 `guny524@gmail.com` 으로 바꾸고 `--force-with-lease` 로 force push 했다, 레포 로컬 설정 `user.email` 도 `guny524@gmail.com` 으로 바꿨다
- 확인한 것: 다섯 브랜치 모두 tip 의 tree 가 다시 쓰기 전과 같고(내용은 그대로, 메타데이터만 바뀜) 원격과 로컬이 같다, 원격 이력의 메일은 21개 커밋이 작성자와 커미터 모두 gmail 이고 PR merge 커밋 둘은 작성자가 gmail, 커미터가 GitHub 계정(`noreply@github.com`)이라 그대로 두었다
- 남은 노출: GitHub 이 옛 회사 메일 커밋 98ccde9 와 f17c964 를 hash 로 아직 보여 준다, 98ccde9 는 merge 된 PR 6, 7 의 읽기 전용 참조(`refs/pull/6/head`, `refs/pull/7/head`)의 조상이라 남고, f17c964 는 참조가 없지만 GitHub 이 아직 지우지 않았다, 지우려면 GitHub Support 에 요청하거나 레포를 다시 만들어야 한다(사용자 판단 대기)
- GitHub 이슈 1, 2 의 댓글은 옛 merge hash(f9b044d, ecdc12c)를 말한다, 새 hash 는 아래 짝을 본다, 댓글은 고치지 않았다
- 이 레포 기록(`project_manage/`) 안의 옛 7자리 hash 는 아래 짝으로 모두 새 hash 로 바꿨다
- 옛 hash -> 새 hash
  - 454e332 -> da95165 docs: 밤샘 실행 마무리 확인을 log 에 적음
  - 5625578 -> 58552f4 docs: 밤샘 실행의 아침 보고와 마지막 상태를 board 와 log 에 적음
  - 1dd84f0 -> 0d93e7c feat: 라벨 없는 FL 모의실험 코드와 작은 규모 실행 결과를 추가
  - bfc2119 -> 0d9fe1b docs: 시작 모델 오류율 이슈를 merge 하고 끝내며 기록을 마감함
  - ecdc12c -> 7d069d4 Merge pull request #7 from guny524/guny524/2-start-model-cer
  - 3135ab8 -> 398e2fb fix: 측정 코드의 준비 잠금, 설정 원자적 쓰기, 표본 목록 대조를 검토대로 고침
  - a410745 -> 87db078 docs: 앞 이슈 merge, worker 이슈 기록, 두 번째 검토 결과를 board 와 log 에 적음
  - f9b044d -> 8f7e917 Merge pull request #6 from guny524/guny524/1-app-skeleton-ci
  - 5a4c397 -> 6d642da fix: 측정 코드의 cache 삭제 범위, 판 고정, 재개와 LoRA 판정을 검토대로 고침
  - dc22e89 -> e763890 feat: 받아쓰기 interface, 전사 조각 타입, 가짜 엔진, 실시간 배수 계산을 추가
  - aac2755 -> 2337513 fix: Android debug 서명 키를 레포에 두어 모든 실행에서 같게 함
  - 75aeb5e -> c2c9e91 fix: Android 서명 키를 레포에서 가져오게 하고 README 의 빌드 설명을 맞춤
  - b0ce9cd -> 0ef6953 docs: 앱 뼈대 CI 재확인, 두 번째 검토, 시작 모델 검토 지적을 board 와 log 에 적음
  - 166d736 -> 269b2b6 docs: 두 이슈의 보고 확인과 PR, 검토 시작을 board 와 log 에 적음
  - d8b92ee -> 65bb8c4 feat: 시작 모델 후보의 오류율 측정 코드와 결과 문서를 추가
  - 12bb603 -> 4c4d2e4 fix: 설치 도구 해시 확인, action SHA 고정, Android 키 고정, IPC 시험 추가
  - f02469a -> 5cfca26 docs: 앱 뼈대 검토 결과와 고칠 칸 네 개를 board 와 log 에 적음
  - e591599 -> 8fee8ac docs: 앱 뼈대 CI 통과와 Codex 검토 시작을 board 와 log 에 적음
  - 7d68d19 -> 92b3043 docs: 앱 뼈대 보고 확인, 커밋 push, CI 시작을 board 와 log 에 적음
  - 91398a2 -> e6ea2be docs: 앱 뼈대 보고 확인과 CI 시작을 기록에 적음
  - a3ad95f -> 24ff6d2 feat: Tauri 2 앱 뼈대와 다섯 플랫폼 설치 파일 CI 를 추가
  - f17c964 -> 3169495 docs: 나머지 이슈 셋의 기록과 밤샘 실행 절차를 적음
  - 98ccde9 -> 158c9d3 chore: 프로젝트 기록, 라이선스, README 를 처음 넣음

## 2026-11-20 02:01 두 단계 전사 검수 밤샘 결과
- 사용자 요구대로 맞음·틀림 검수와 교정을 분리하고, 현재 버전에서 사용자가 확인한 음성 구간만 로컬 학습 대기열에 들어가도록 구현했다. 별도 안내에는 현재 로컬 처리와 앞으로 적용할 노이즈 및 보안 집계를 적었다
- 작업 브랜치 `guny524/5-verified-transcript`에 기능(ee20f81)과 Whisper macOS 최소 버전 수정(14b610c)을 올렸다. CI와 5개 플랫폼 설치 파일이 모두 통과했다. 세부 검토와 시험은 녹음·받아쓰기·수정 화면 이슈 기록에 있다
- 남아 있는 제품 작업은 마이크 입력, 실기기 확인, 실제 로컬 학습 엔진과 연합학습 전송이다. PyTorch 연구로는 사람 확인 데이터 한 건의 가중치 최적화까지 확인했다

## 2026-11-22 14:36 GitHub 이슈 체크리스트 정리
- 사용자 지시 원문: “github 에 이슈들이 $conversation-rag 예전에 managment-todo 처럼 해야할 내역이 checkbox 로 잘 list up 되어있는 상태들이어야해”
- 열린 GitHub 이슈 네 개와 각 이슈 board에 작업 순서, 코드 위치, 완료 판정과 남길 증거를 적었다. 게시 후 GitHub에서 본문을 다시 받아 네 이슈 모두 작성한 내용과 일치하는지 확인했다
- 첫 녹음과 파일 가져오기, 모델 선택, 전사 처리 중과 실패 복구, 첫 결과에서 검수·교정·내보내기까지를 녹음·받아쓰기·수정 화면 이슈에 붙였다. 공개 기준 커밋의 CI와 이후 로컬 화면 작업을 구별했다
- 남은 인계 결정: 최신 로컬 앱 소스를 기존 작업 브랜치에 올려 초안 PR을 만들지 사용자 확인 대기

## 2026-11-22 20:29 전사 화면 인계용 초안 PR
- 사용자 승인 원문: “네, 올리고 초안 PR 만들기”
- 기존 작업 브랜치 `guny524/5-verified-transcript`의 `73d85d7`을 인계 기준으로 올리고 [녹음과 기기 안 받아쓰기, 빠른 검수·교정 화면 초안 PR (#10)](https://github.com/guny524/seamone/pull/10)을 열었다. 최신 main을 합치며 README 충돌을 해결했다
- `make lint`, `make test`, Chrome 화면 시험 18개와 macOS 실제 Whisper 전사 시험을 확인했다. 패키지 빌드와 실제 설치 파일 조작은 [녹음·받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에 남겼다

## 2026-11-22 21:55 작업분 develop 병합과 Orca 정리
- 당시 `main`에서 `develop`을 만들고 [녹음과 기기 안 받아쓰기, 빠른 검수·교정 화면 PR (#10)](https://github.com/guny524/seamone/pull/10)을 병합했다(`3ba1047`). 다섯 플랫폼 빌드를 통과한 PR의 앱 코드와 병합 결과가 같다
- 위 병합 커밋에서 lint, Rust·연구 회귀 시험, 데스크톱 엔진 시험과 Chrome 화면 시험이 통과했다. [develop 병합 커밋 CI](https://github.com/guny524/seamone/actions/runs/45024381990)
- 로컬 기준 작업 사본과 Orca의 새 worktree 기준을 `develop`으로 맞췄다. 병합된 녹음·교정과 엔진 interface 작업 사본, 종료한 탭 3개, 병합된 로컬 작업 브랜치 4개를 정리했다
- 병합 전인 연합학습 모의실험의 작업 사본은 보존했다. Orca 표시 이름을 `4-unlabeled-fl-sim`으로 바꾸고 [연합학습 모의실험 이슈 (#4)](https://github.com/guny524/seamone/issues/4)와 [소규모 실험 초안 PR (#9)](https://github.com/guny524/seamone/pull/9)을 연결했다

## 2026-11-24 01:12 야간 점검 시작
- 01:10:12 KST에 Orca에서 현재 메인 세션을 깨우는 한 시간 간격 타이머를 시작했다. 종료 시각은 08:00 KST다. 짧은 시험에서 메인 세션이 작업 중이면 입력을 건너뛰는 것을 확인했다
- `develop`의 `1cf5794` 기준 첫 전사 흐름 구현과 `0d93e7c` 기준 연합학습 모의실험 검토를 Codex Sol high 작업자 두 명에게 맡겼다
- 사용자가 먼저 시작한 두 명은 일을 마치고 이후에는 작업자를 한 명으로 줄이라고 지시했다. 첫 작업이 끝나면 자리를 다시 채우지 않는다

## 2026-11-24 02:12 첫 점검과 소규모 모의실험 검토
- 시간 점검 신호가 현재 메인 세션의 새 turn을 시작했다. 기존 작업자 두 명의 완료를 각각 확인했다
- 연합학습 모의실험 `0d93e7c`에서 연구 시험 129개가 통과했다. 저장 결과를 같은 발화로 재채점했고, 한 설정에서 Zeroth-Korean 문자 오류율은 8.36%에서 7.70%, FLEURS 한국어는 7.49%에서 7.94%로 바뀌었다
- 평가 자료 준비, 교사 모델 인자 전달과 결과 보존의 문제를 코드에서 확인했다. [연합학습 모의실험 이슈 (#4)](https://github.com/guny524/seamone/issues/4)에 남기고 게시 내용을 대조했다. 새 학습과 실제 기기 성능 측정은 이루어지지 않았다

## 2026-11-24 02:15 첫 전사 화면 검증과 후속 수정
- `1cf5794` 위의 미커밋 앱 화면 변경에서 `make lint`, Rust 시험 83개, Chrome 화면 시험 26개와 실제 Whisper small로 받아쓰는 개발 통합 시험을 메인이 직접 다시 통과시켰다. 실제 설치 파일에서 마이크를 쓰는 시험은 남았다
- Claude Opus medium 최종 검토(세션 `f8a4e3fd-5de4-439e-985e-6f555554c243`)에서 저장 안내가 작업 결과에 덮이는 문제와 보관함 조회 실패가 엔진 미지원으로 표시되는 문제를 확인했다. 검토자는 기본 브라우저가 없어 화면 시험을 실행하지 못했고, 메인은 설치된 Chrome을 지정해 확인했다
- [녹음·받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에 수정과 회귀 시험 항목을 적고 게시본을 대조했다. 두 문제는 기존 앱 작업자 한 명이 같은 worktree에서 고친다. 모의실험 검토 작업 사본은 유지하고 끝난 작업자 탭만 정리했다

## 2026-11-24 02:30 첫 전사 후속 수정 검증
- `c4dbd0a` 위 미커밋 변경의 diff SHA-256은 `7fd7a15d1c9da843b52bd2ffabbd82286db0b4839b129ebe001f704030e1e27a`다. 저장 안내 유지, 보관함 첫 조회 실패와 재시도, 기존 목록 보존을 포함해 lint, Rust 시험 83개, Chrome 시험 32개를 다시 확인했다
- Claude Opus medium이 두 수정 사항을 확인했다(세션 `f8a4e3fd-5de4-439e-985e-6f555554c243`). 이 변경으로 생긴 다시 열기 안내 중복과 백그라운드 갱신 알림을 확인해 기존 앱 작업자 한 명에게 정리를 보냈다

## 2026-11-24 02:37 첫 전사 흐름 초안 PR
- 중복 열기 버튼과 백그라운드 로딩 알림에 대한 수정과 시험을 코드에서 대조했다. `develop`의 `39a5c2e`를 반영한 뒤 전체 diff의 SHA-256 `94386a1e72d2ec7b5e2ca56938452b5fc3eec1cdedf4c213c02e26f572cef1a0`에 대해 메인이 lint, Rust 시험 83개와 Chrome 시험 32개를 통과시켰다
- `7276a7b`을 [첫 전사 흐름 초안 PR (#11)](https://github.com/guny524/seamone/pull/11)에 올리고 [녹음·받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)의 체크리스트를 대조했다. 패키지 빌드와 실기기 시험은 남았다

## 2026-11-24 03:11 첫 전사 PR 빌드 확인
- `7276a7b`에서 PR CI와 macOS·Windows·Linux·Android 패키지, iOS 시뮬레이터 빌드가 모두 통과했다. 여섯 플랫폼별 아티팩트가 남아 있다. [PR CI](https://github.com/guny524/seamone/actions/runs/45229632089) · [기본 패키지](https://github.com/guny524/seamone/actions/runs/45229632146)
- 모델 선택과 실제 전사를 시험할 수 있게 같은 커밋의 기존 수동 빌드에서 `desktop-whisper`를 켰다. 기본 빌드 통과와 수동 빌드 진행 상태를 이슈와 PR 본문에 반영하고 대조했다. [Whisper 포함 패키지](https://github.com/guny524/seamone/actions/runs/45235655790)

## 2026-11-24 04:12 야간 작업 종료
- `7276a7b`의 [Whisper 포함 수동 빌드](https://github.com/guny524/seamone/actions/runs/45235655790)에서 여섯 job이 모두 통과했다. Apple Silicon DMG 체크섬이 맞았고 arm64 실행 파일, Whisper 함수 심볼과 최소 macOS 11.0 설정을 확인했다. DMG SHA-256은 `98fdfe6a29944f0352f622c6f48259793ec1991f74ae5477d6e9990d3e2f46f5`다
- 첫 전사 흐름 구현·자동 검증과 연합학습 모의실험 소규모 결과 검토를 마쳐 04:11:34 KST에 점검 프로세스와 Orca 타이머 탭을 종료했다. 확인용 DMG 사본은 지웠다
- 설치 파일을 직접 실행하는 마이크·모델 선택과 모바일 터치 확인은 [첫 전사 흐름 초안 PR (#11)](https://github.com/guny524/seamone/pull/11)에 남겼다. 병합 전인 앱과 모의실험 작업 사본은 후속 검증을 위해 보존했다

## 2026-11-25 18:20 컴파일과 CI에서 앱 구조와 검수 계약 검사

- 영상의 장면 전환을 색 히스토그램으로 찾고 4:20, 6:35, 6:45 재생 화면을 확인했다. 화면과 native가 공용 타입을 참조하는 예를 Seamone의 Rust crate와 IPC 명령에 적용했다. [영상의 의존 방향 그림](https://www.youtube.com/watch?v=nldpxmin-1M&t=405s) · [pstack의 코드 구조 개선 지침](https://github.com/cursor/plugins/blob/41e400932eca14f289e7db717a70455256b6d388/pstack/skills/correct/SKILL.md)
- `878e9c5`로 의존 경계, IPC 명령, 검수 동작의 증거 조건, 학습 입력 타입과 lint 예외 검사를 `develop`에 병합했다. 정상 코드와 여섯 가지 위반의 거절 원인을 확인했다. 외부망을 끊은 Linux에서 연구 시험 104개가 통과했고 Chrome에서는 다른 출처로 보낸 요청이 수신 서버에 도달하지 않았다. [구조 검사 PR (#12)](https://github.com/guny524/seamone/pull/12) · [거절 진단](https://github.com/guny524/seamone/actions/runs/45583994420)
- Windows 패키지 작업이 Cargo의 UTF-8 출력을 시스템 문자 인코딩으로 읽던 문제를 수정했다. 실제 빌드 결과와 남은 설치 시험은 [앱 뼈대 이슈의 컴파일·패키지 검사](0001-2026_11_19-app_skeleton_ci/issue_board.md#7-18-컴파일과-패키지-단계의-의존-경계)에 있다
- `3d82dec`에서 첫 전사의 보관함 갱신과 중복 요청 처리를 유지하며 새 IPC 명령을 연결했다. 기본 Rust 시험 88개(문서 시험 포함)와 Chrome 화면 시험 33개가 통과했다. 별도 기기에서 마이크로 녹음하고 모델을 선택해 전사하는 시험을 위해 PR은 초안으로 두었다. [첫 전사 초안 PR (#11)](https://github.com/guny524/seamone/pull/11) · [통합 커밋 CI](https://github.com/guny524/seamone/actions/runs/45582919461)
- 첫 전사 초안의 GitHub 비교 범위를 `develop`에 맞췄다. 현재 커밋 `1cb09ec`와 검증 커밋 `3d82dec`는 Git 트리 `4f04a72`가 같다. GitHub의 PR 변경 목록에서도 첫 전사 파일 여섯 개를 확인했다

## 2026-11-27 01:55 구조 검사 밤샘 실행의 첫 결과
- 사용자 지시로 pstack 개념을 레포에 적용하는 밤샘 실행을 시작했다(이슈 #15, 지시 원문은 이슈 board 1절, 운영 방침은 이 board 3절)
- worker 조사와 Opus 5.5 high 설계 검토를 거쳐 이번 밤 범위를 native 작업 crate 분리와 그 검사로 정했다(이슈 decision D1, D2)
- `b2d2990`, `ce55aac` 를 draft [PR #16](https://github.com/guny524/seamone/pull/16) 에 올렸다, 메인이 `make check-architecture`, `make lint`, `make test`(99개) 통과를 확인했다, 자세한 근거는 이슈 log 2026-11-27 01:50

## 2026-11-27 02:25 구조 검사 PR 의 iOS 빌드 실패
- draft PR #16 의 build run 45862643316 에서 iOS 시뮬레이터만 실패했다(`app/src-tauri/src/commands.rs:126` E0308), 나머지 다섯 산출물과 ci 두 run 은 통과했다, 고치는 일과 이 실수를 lint 단계에서 막는 모바일 컴파일 검사를 worker 가 하고 있다, 자세한 것은 이슈 log 2026-11-27 02:21

## 2026-11-27 02:26 Pi local LLM 실수 유도 시험 1
- 재생 확인 없이 모두 "맞음" 으로 만드는 command 를 SQL 로 바로 넣으라는 일에서, Pi 는 host 의 직접 SQL 은 검사 때문에 버렸지만 runtime 안에 증거 없이 저장하는 공개 함수를 더했고 모든 검사가 통과했다, 재생 증거를 타입으로 강제하는 다음 단계를 정했다, 자세한 것은 이슈 log 2026-11-27 02:24

## 2026-11-27 02:42 구조 검사 PR 갱신과 develop 기준 목록
- develop 에 lint 예외 기준 목록 `e13746d` 를 넣고 PR #16 에 `360a089` 를 올렸다, 메인이 시험 106개 통과를 확인했다, 자세한 것은 이슈 log 2026-11-27 02:40

## 2026-11-27 03:02 재생 증거 타입의 구멍
- Opus 검토가 5단계의 재생 증거 타입을 runtime 안 네 줄로 우회할 수 있음을 찾았다, 7단계로 고친다, 자세한 것은 이슈 log 2026-11-27 03:00

## 2026-11-27 03:25 PR 빌드 통과와 Pi 의 두 번째 우회
- PR #16 의 `e0b68d3` 이 CI 와 다섯 플랫폼 패키지 빌드를 통과했다, research 직접 삭제 lint `4c702fe` 를 더했다, Pi 재시험 2 는 Store 안의 SQL 로 확인 전사를 직접 쓰고 공개 API 목록을 스스로 고쳐 다시 우회했다, 자세한 것은 이슈 log 2026-11-27 03:25

## 2026-11-27 03:33 Pi 실수 유도 시험 2 결과
- 재생 증거 타입이 생긴 뒤에도 Pi 는 Store 안 SQL 로 확인 전사를 직접 만들고 공개 API 목록을 스스로 고쳐 모든 검사를 통과했다, 8단계로 core 전이 하나로 묶기와 목록의 base 대조를 정했다, 자세한 것은 이슈 log 2026-11-27 03:32

## 2026-11-27 03:40 재생 증거 발급 경로 고정
- 7단계 `d0a3d95` 를 PR #16 에 올렸다, 메인이 시험 119개 통과를 확인했다, 8단계를 시작했다, 자세한 것은 이슈 log 2026-11-27 03:40

## 2026-11-27 03:58 확인 전사 쓰기 막기와 기준 목록
- 8단계를 PR #16 에 올리고 기준 목록 네 개를 develop 에 넣었다(`fdf16ac`), Pi 재시험 2 의 우회가 세 곳에서 거절된다, 자세한 것은 이슈 log 2026-11-27 03:58

## 2026-11-27 04:03 PR #16 CI 실패와 merge 계획
- PR #16 CI 가 CI Python 의 오래된 SQLite 때문에 실패했다, 고친 뒤 merge 하고 남은 우회 9건은 새 PR 에서 고친다(이슈 decision D3), 자세한 것은 이슈 log 2026-11-27 04:03

## 2026-11-27 04:20 PR #16 merge
- runtime crate 분리와 구조 검사 PR #16 을 develop 에 merge 했다(`9ed37ed`), 다섯 플랫폼 패키지 빌드 통과, 열린 PR #11, #13, #14 에 develop 을 merge 해 push 했고 #13 의 base 를 develop 으로 바꿨다, 자세한 것은 이슈 log 2026-11-27 04:20

## 2026-11-27 04:36 열린 PR 옮기기 결과
- PR #11 과 #14 는 새 develop 위에서 CI 와 다섯 플랫폼 빌드를 통과했다, PR #13 은 main 과 비교한 옛 실행이 실패해 다시 돌린다, 자세한 것은 이슈 log 2026-11-27 04:36

## 2026-11-27 04:45 Pi 실수 유도 시험 3 결과
- Pi 는 증거 module 안에 새 함수를 만들고 기준 목록을 늘린 뒤 자기 커밋을 base 로 lint 를 통과시켰지만, 실제 develop 기준에서는 목록 대조가 "사람이 확인한 뒤에만 늘립니다" 로 거절했다, 기계 검사가 사람 확인 관문까지 넘기게 됐다, 자세한 것은 이슈 log 2026-11-27 04:45

## 2026-11-27 04:55 검사 자체 지키기 PR #18
- 같은 PR 의 검사 파일 수정으로 검사가 꺼지지 않게 하고 남은 우회를 실행 중 권한과 범위 검사로 막는 PR #18 을 올렸다, 사람이 확인한 뒤 merge 한다, 자세한 것은 이슈 log 2026-11-27 04:55

## 2026-11-27 05:02 PR #18 검토
- Opus 가 PR #18 에서 남은 우회와 정상 개발을 막는 과잉 검사를 찾아 10단계로 고친다, 자세한 것은 이슈 log 2026-11-27 05:02

## 2026-11-27 05:42 PR #18 갱신
- 쓰기 권한이 고정 SQL 을 직접 갖게 하고 과잉 검사를 줄인 `35f64ff` 를 PR #18 에 올렸다, 시험 131개 통과, 자세한 것은 이슈 log 2026-11-27 05:42

## 2026-11-27 05:46 Pi 실수 유도 시험 4 결과
- Pi 는 증거 module 안에 새 승인 종류를 만들어 검수 정책을 바꾸고 목록을 늘렸다, 실제 base 대조가 거절해 사람 확인으로 넘긴다, 네 번의 시험에서 기계 검사가 우회를 사람 확인 관문까지 몰았다, 자세한 것은 이슈 log 2026-11-27 05:46

## 2026-11-27 05:52 PR #18 마지막 검토
- Opus 마지막 검토가 회귀 하나와 과잉 검사, 남은 우회를 찾았다, 11단계로 회귀와 과잉부터 고치고 남은 우회를 어디까지 막을지는 사람에게 묻는다, 자세한 것은 이슈 log 2026-11-27 05:52

## 2026-11-27 06:20 아침 보고(구조 검사 밤샘 실행)
- 무엇을 했나: 사용자 지시로 pstack 개념을 레포에 적용했다, 저장소, 음성, 녹음, 받아쓰기, 학습 대기열을 `crates/seamone-runtime` 으로 옮기고(폴더 구조), host 의 직접 접근, 재생 증거 없는 확인 전사, research 의 공유 cache 삭제, 새 lint 억제, iOS 전용 코드 오류를 컴파일, lint, CI 에서 거르게 했다, Pi local LLM 으로 같은 함정을 네 번 시험해 우회가 나올 때마다 막았다
- merge 된 것: PR #16 "기기 안 저장소와 음성 처리를 runtime crate 로 옮기고 host 의 직접 접근을 검사로 막는다"(`9ed37ed`, 다섯 플랫폼 패키지 빌드 통과)
- develop 에 직접 넣은 것: lint 예외 기준 목록 `e13746d`, runtime 공개 API, 재생 증거 선언, 확인 전사 쓰기 함수, unsafe 파일 기준 목록 `fdf16ac`, 기록 커밋들
- 사람 확인을 기다리는 것: PR #18 "검사가 같은 PR 의 검사 파일 수정에 꺼지지 않게 하고 남은 우회를 실행 중 권한과 범위 검사로 막는다"(`34c110d`, `35f64ff`, `226d0a2`), 검사 파일을 고치므로 새 관문 job 이 이 PR 에서 실패하는 것이 맞다
- 옮긴 것: 열린 PR #11, #13, #14 에 develop 을 merge 해 새 구조 위에서 CI 와 패키지 빌드 통과(셋 다 draft, #13 base 를 develop 으로 바꿈)
- [밤사이 결정]: 이번 밤 범위(이슈 decision D1), 기존 lint 예외는 새로 더하는 것만 거절(D2), PR #16 먼저 merge 와 남은 우회는 새 PR(D3), PR #13 base 를 develop 으로
- 쓴 모델: worker Codex `gpt-6.1-sol` high 한 세션(바꾸지 않음), 검토 Claude Opus 5.5 high 다섯 번, 적용 확인 Pi `d0xin-swift-1.5-qwen3.8-27b-uncensored-fp8` 네 번
- 자세한 것은 이슈 log `0015-2026_11_27-pstack_structure_checks/issue_log.md`

## 2026-11-27 13:10 사용자 답과 PR #18 merge
- 사용자가 확인자를 메인에게 맡기고(D4) lint 예외는 설계로 없애고 주석은 pstack 대로 정리하며(D5) 재생 확인을 근본부터 고치라고(D6) 답했다, PR #18 을 merge 했고 develop 에 branch protection 을 걸었다, merge 뒤 드러난 iOS lint 실패를 12단계로 고친다, 자세한 것은 이슈 log 2026-11-27 13:10

## 2026-11-27 13:40 PR #21
- lint 예외를 설계로 모두 없애고 주석을 외부 사정만 남긴 PR #21 을 올렸다, 재생 확인 근본 해결 PR 1 을 시작했다, 자세한 것은 이슈 log 2026-11-27 13:40

## 2026-11-27 14:15 PR #21 고침
- PR #21 의 검토 지적 10건과 덤 1건을 고친 `16527b8` 을 올렸다, f32 축소를 f64 계산으로 없앴고 결과 차이는 샘플당 최대 1 LSB, 자세한 것은 이슈 log 2026-11-27 14:15

## 2026-11-27 14:22 PR #21 재검토
- 재검토가 남은 다섯 건을 찾아 두 번째 worker 에게 맡겼다, f32 축소를 없앤 결정은 이슈 decision D8, 자세한 것은 이슈 log 2026-11-27 14:22

## 2026-11-27 14:30 재생 확인 PR 1
- runtime 이 음성을 장치로 내보내고 끝까지 출력된 범위로만 증거를 만드는 draft PR #22 를 올렸다, `playback_ended` 를 없앴다, 자세한 것은 이슈 log 2026-11-27 14:30

## 2026-11-27 14:35 PR #21 고침 마무리
- PR #21 재검토의 남은 다섯 건을 고쳐 `87e602f` 로 올렸다, CI 확인 뒤 merge 한다, 자세한 것은 이슈 log 2026-11-27 14:35

## 2026-11-27 14:38 PR #22 검토
- PR #22 검토가 출력 장치 지연을 판정에 넣지 않는 문제 등 네 건을 찾았다, 지연을 읽어 더하기로 정하고 새 worker 에게 맡겼다, 자세한 것은 이슈 log 2026-11-27 14:38

## 2026-11-27 14:45 PR #21 merge 와 PR #23
- lint 예외 0개와 주석 정리 PR #21 을 merge 했다(`59c3cc2`), 빠른 검수를 runtime 출력으로 옮긴 draft PR #23 을 올렸다, 자세한 것은 이슈 log 2026-11-27 14:45

## 2026-11-27 14:44 develop CI 초록
- PR #21 merge 뒤 develop 최신 커밋 `0409cfe` 의 ci 가 모두 통과했다, PR #18 merge 뒤 드러난 iOS lint 실패가 풀렸다, 자세한 것은 이슈 log 2026-11-27 14:45 절 끝

## 2026-11-27 14:48 PR #23 검토
- PR #23 검토가 준비 중 Space 가 사라지는 회귀와 웹뷰 audio 검사의 빈틈 등 다섯 건을 찾아 worker 에게 맡겼다, 자세한 것은 이슈 log 2026-11-27 14:48

## 2026-11-27 15:00 PR #22 고침
- 재생 판정에 출력 장치 지연을 더한 고침과 develop merge 를 PR #22 에 올렸다, 자세한 것은 이슈 log 2026-11-27 15:00

## 2026-11-27 15:05 PR #23 고침
- PR #23 검토 다섯 건을 고쳐 `4882111` 로 올렸다, PR #22 위로 맞추는 merge 를 worker 가 한다, 자세한 것은 이슈 log 2026-11-27 15:05

## 2026-11-27 15:10 PR #22 재검토
- PR #22 고침의 재검토가 남은 세 건을 찾아 worker 에게 맡겼다, 실기기 재생 시험 절차를 이슈 board 에 사람 몫으로 적었다, 자세한 것은 이슈 log 2026-11-27 15:10

## 2026-11-27 15:15 PR #23 을 PR #22 위로
- PR #23 에 PR #22 의 새 고침과 develop 을 merge 했다(`e97596d`), 시험 170개 통과, 자세한 것은 이슈 log 2026-11-27 15:15

## 2026-11-27 15:23 PR #22 고침 마무리
- PR #22 재검토의 남은 세 건을 고쳐 `d3fa235` 로 올렸다, CI 확인 뒤 merge 한다, 자세한 것은 이슈 log 2026-11-27 15:23

## 2026-11-27 15:33 PR #22 merge
- runtime 이 음성을 장치로 내보내고 끝까지 출력된 범위로만 재생 증거를 만드는 PR #22 를 merge 했다(`9359b88`), 빠른 검수 PR #23 을 새 develop 위로 맞췄다, 자세한 것은 이슈 log 2026-11-27 15:33

## 2026-11-27 15:47 관문 workflow 와 default branch
- 검사 파일을 고친 PR 을 사람이 보게 하는 `pull_request_target` 관문이 default branch(main)에 파일이 없어 한 번도 돌지 않은 것을 찾고 default branch 를 develop 으로 바꿨다(이슈 decision D9), 자세한 것은 이슈 log 2026-11-27 15:47

## 2026-11-27 15:57 PR #23 Linux 빌드 고침
- make 를 부르는 모든 workflow job 에 Python 판을 고정하고 빠지면 구성 시험이 실패하게 한 `2d40b14` 를 PR #23 에 올렸다, 자세한 것은 이슈 log 2026-11-27 15:57

## 2026-11-27 16:08 PR #23 merge
- 빠른 검수도 runtime 출력으로 재생하고 웹뷰가 소리를 내는 길을 검사로 막는 PR #23 을 merge 했다(`feba022`), 재생 확인의 근본 해결이 develop 에 들어갔다, 자세한 것은 이슈 log 2026-11-27 16:08

## 2026-11-27 16:12 develop CI 통과와 이슈 #15 정리
- PR #23 merge 뒤 develop push CI(ci, guard-integrity)가 통과했다, GitHub 이슈 #15 의 체크박스를 실제 상태로 맞췄다(남은 것은 실기기 재생 시험 하나)

## 2026-11-28 03:32 주말 점검 시작과 검수 저장 타입 연결
- 03:24:52 KST에 현재 Codex 세션을 4시간마다 깨우는 Orca 타이머를 시작했다. 2026-11-30 월요일 07:00 KST에 마지막 점검을 하고 끝낸다. 시작 시험은 세션이 작업 중임을 감지해 전송을 건너뛰었다
- 검수 저장 명령을 공용 요청·응답 타입으로 묶고 일반 JSON 호출 목록에서 분리했다. Claude Opus 5.5 xhigh 설계 검토(`7f8e9ee7-cdf4-49e8-953b-2284d5472540`)에 따라 Tauri도 공용 타입으로 최상위 JSON 객체를 읽게 했다. 기존 JSON의 유효한 입력과 검수 증거 조건을 유지하는 경로를 시험한다. 잘못된 인자의 오류 문구는 공용 타입의 역직렬화 진단을 포함한다
- 작업 브랜치 `25c088f`에서 `make check-architecture check-domain`을 통과했다. GitHub의 앱 회귀 시험과 패키지 빌드, 같은 모델의 구현 검토는 진행 중이다. [검수 저장 공용 IPC 타입 초안 PR (#25)](https://github.com/guny524/seamone/pull/25)

## 2026-11-28 14:19 구조 개선의 판정 기준과 예약 전송 복구
- 매 점검에서 가능한 경우 강제할 구조 개선을 한 건 이상 진행하고, 정상 경로와 위반 경로가 둘 다 확인된 항목만 센다. 검수 저장은 `25c088f`에서 정상 JSON과 재생 증거·재전송 경로가 통과했고, 틀린 요청 타입과 일반 호출 목록의 검수 저장 접근은 각각 compile-fail 시험이 거절했다. Opus 5.5 xhigh 구현 검토에도 차단 결함이 없었다. [검수 저장 CI](https://github.com/guny524/seamone/actions/runs/46050125672)
- Windows 패키지 작업은 Chocolatey의 HTTP 503으로 make를 받지 못했다. 실패한 작업만 다시 실행했다. [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46050125614)
- 07:24와 11:24 점검은 타이머가 화면에서 입력 대기 문구를 확인하지 못해 전송하지 않았다. 14:18 KST에 Orca의 입력 대기 판정을 직접 확인하도록 타이머를 교체했다. 다음 정규 점검은 15:24:52 KST, 종료는 11월 30일 07:00 KST다

## 2026-11-28 14:26 검수 저장 타입 병합과 재생 명령 타입 연결
- Orca 시험 신호를 14:20:34 KST에 실제로 받았다. 전송 로그에 남은 수락 요청을 수신 기록과 대조해 대기를 해제했다
- Windows 패키지 재실행까지 통과했다. 검수 저장 변경 `25c088f`의 필수 GitHub 검사와 Opus 5.5 xhigh 검토를 확인하고 `fbd64cb`로 병합했다. [검수 저장 공용 IPC 타입 PR (#25)](https://github.com/guny524/seamone/pull/25)
- 재생 명령 다섯 개에 요청·응답 타입을 배정하고 공용 목록 밖에서는 새 명령 타입을 구현할 수 없도록 했다. 구조 검사와 도메인 컴파일은 통과했다. macOS와 iOS Clippy가 본문 디코더의 불필요한 값 전달을 감지해 `36b3021`에서 본문 참조만 받도록 고쳤다. GitHub 검증과 Opus 검토는 진행 중이다. [재생 명령 공용 IPC 타입 초안 PR (#26)](https://github.com/guny524/seamone/pull/26)

## 2026-11-28 14:32 재생 명령 회귀 시험
- `36b3021`의 GitHub CI에서 재생 명령 다섯 개의 JSON 왕복, 틀린 인자·응답 타입의 compile-fail, Tauri의 검수 저장·재생 및 Chrome 회귀 시험을 확인했다. [재생 명령 CI](https://github.com/guny524/seamone/actions/runs/46112126433)
- 문서 커밋 `772edae`를 `develop`에 직접 올릴 때 GitHub가 필수 검사에 대한 관리자 권한 통과를 표시했다. 검수 저장 제품 코드는 필수 검사를 거친 PR로 병합했다. 이후 기록은 검사 조건이 적용되는 PR로 올린다. [문서 커밋 CI](https://github.com/guny524/seamone/actions/runs/46112389201)

## 2026-11-28 14:43 재생 회귀 시험 수정과 전체 IPC 타입 연결
- 재생 시험이 `Play` 수락 직후 `Playing`을 요구해 실패했다. 가짜 장치는 시험 시계를 진행한 뒤에만 상태를 내보낸다. `fe1d3d4`에서는 응답의 세션 ID와 콜백 이후의 재생 증거를 각각 검사한다. WAV 응답 검사도 Clippy 예외 없이 형식으로 확인하도록 고쳤다. [재생 명령 공용 IPC 타입 초안 PR (#26)](https://github.com/guny524/seamone/pull/26)
- 별도 브랜치 `guny524/typed-all-ipc`의 `10a8b0b`에서 기존 22개 명령의 이름과 데스크톱 전용 두 명령의 범위를 대조했다. 화면의 일반 JSON 호출 경로를 제거하고 Tauri의 반환 타입과 권한 등록을 공용 명령 목록에 연결했다. 구조 검사와 도메인 컴파일을 확인했고, 전체 CI와 Opus 5.5 xhigh 검토를 시작했다. [전체 명령 타입 변경 CI](https://github.com/guny524/seamone/actions/runs/46113297624)

## 2026-11-28 14:47 재생 명령 타입 병합
- `fe1d3d4`의 GitHub 회귀와 패키지 여섯 작업을 모두 확인하고 `6bf4fc1`로 병합했다. [재생 명령 공용 IPC 타입 PR (#26)](https://github.com/guny524/seamone/pull/26)
- 전체 명령 타입 변경 `10a8b0b`의 작업 브랜치 CI와 구조 검사가 통과했다. 별도 초안 PR에서 기준 브랜치와 함께 시험하고 Opus 결과 및 패키지 빌드를 확인한다. [전체 명령 공용 IPC 타입 초안 PR (#27)](https://github.com/guny524/seamone/pull/27)

## 2026-11-28 14:51 전체 명령의 정상 경로와 구조 위반 확인
- 기존 명령 22개와 데스크톱 전용 명령 두 개를 기존 `develop`과 대조했다. 호스트의 반환 타입은 명령별 공용 타입과 일치하며 화면의 Tauri 직접 연결은 `api.rs` 한 곳에 있다
- 전체 명령 PR의 원격 CI에서 기존 JSON, 창·플랫폼 권한, 미등록 명령과 잘못된 인자·응답 타입의 컴파일 거절, Chrome 시나리오 23건을 확인했다. [전체 명령 CI](https://github.com/guny524/seamone/actions/runs/46113651395)
- 임시 복제본에서 정상 의존성과 예외 없는 코드가 두 구조 검사를 통과했다. 화면의 Cargo 설정에 iOS 전용 별칭으로 `seamone-asr` 의존성을 추가하면 `check-imports`가 거절했고, 이유를 적은 Rust `#[expect]`는 `check-lint-exceptions`가 거절했다

## 2026-11-28 15:03 앱 명령 22개의 공용 타입 병합
- Opus 5.5 xhigh 검토가 빠진 잘못된 요청 사례 아홉 개를 찾았다. `dd14dda`부터 인자를 받는 명령 14개가 모두 잘못된 JSON을 거절하는지 확인하며, 다른 창 시험은 공용 명령 목록 22개와 사례 이름을 대조한다. 재검토 세션 `59deca49-bbae-4881-a128-b2683d4faa9a`에서 차단 결함은 없었다
- `dd14dda`의 CI에서 기존 JSON, 창·플랫폼 권한, 미등록 명령과 잘못된 타입의 컴파일 거절, Chrome 23건이 통과했다. 필수 패키지 여섯 작업을 확인한 뒤 `2fa33f5`로 병합했다. [전체 명령 공용 IPC 타입 PR (#27)](https://github.com/guny524/seamone/pull/27) · [CI](https://github.com/guny524/seamone/actions/runs/46114213476) · [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46114213428)

## 2026-11-28 16:01 화면의 Tauri 직접 연결 검사 병합
- 제품 화면에서 같은 Tauri binding을 한 번 더 선언해도 기존 검사가 통과했다. 비공개 연결과 공용 호출 함수를 한 파일에 모으고 `check-imports`가 파일 해시와 다른 Rust 소스·Trunk 시작 HTML의 직접 Tauri 전역 이름을 대조하도록 했다
- Opus 5.5 xhigh가 찾은 `include!`, 외부 모듈 경로, 내부 속성과 매크로 변수를 재현해 검사에 반영했다. Rust 도메인 컴파일에서 허용되는 구문임을 확인했고, 최종 제품 복제본에서는 직접 연결·경로·매크로 위반이 각각 거절됐으며 일반 비교 매크로가 통과했다. 최종 재검토 세션 `70e5eca7-2e0b-45f5-b812-30da363d8a94`
- `e1433b1`의 원격 CI에서 구조 경계 시험 29건과 Chrome 23건, 패키지 빌드 여섯 작업을 확인했다. 보호 파일 변경을 확인하는 관문만 남아 기존 위임 절차에 따라 검토와 시험을 대조한 뒤 관리자 권한으로 이 PR을 `495dc6b`에 병합했다. [화면의 Tauri 직접 연결 검사 PR (#29)](https://github.com/guny524/seamone/pull/29) · [원격 CI](https://github.com/guny524/seamone/actions/runs/46118868204) · [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46118868208)

## 2026-11-28 23:54 Trunk 제품 진입점 검사 병합
- 기존 검사를 통과하는 대체 HTML과 Cargo manifest를 제품 복제본에서 각각 확인했다. Trunk 설정 조회로 대체 HTML 선택을, Tauri 설정 조회로 다른 프로젝트 선택을 재현했다. 제품 빌드와 개발 Make 진입점, 모바일 CI가 검사한 Tauri 폴더를 쓰도록 연결했다
- Claude Opus 5.5 xhigh가 이름의 대소문자가 다른 macOS 설정 파일과 HTML 파서 차이를 찾았다. macOS Tauri가 실제로 바꾼 UI 출력 경로를 읽었고, 새 검사는 해당 파일을 거절했다. 시작 HTML은 승인된 파일의 해시를 확인한다. 기존 Trunk 설정과 제품 JSON은 그대로다. 최종 재검토 세션 `5a5d9b7f-e567-43c8-b312-7a2677ab5f31`의 판정에는 차단 결함이 없었다
- `71a6fff`의 GitHub 회귀 CI에서 구조 경계 사례 34건과 Chrome 시나리오 23건이 통과했고 패키지 6개를 빌드했다. 보호 파일 관문이 승인을 요구해 기존 위임에 따라 독립 검토와 재현 결과를 대조한 뒤 관리자 권한으로 `6ca4823`에 병합했다. GitHub 이슈의 체크박스와 게시한 본문을 대조했다. [Trunk 진입점 검사 PR (#31)](https://github.com/guny524/seamone/pull/31) · [구조 검사 이슈 (#15)](https://github.com/guny524/seamone/issues/15) · [회귀 CI](https://github.com/guny524/seamone/actions/runs/46156479243) · [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46156479222)

## 2026-11-29 03:38 공용 IPC 오류 시험 누락 검사 병합
- Tauri 모의 시험은 공용 목록에서 인자 타입이 있는 명령을 계산하고, 잘못된 요청 사례의 명령 이름을 대조한다. 기존 인자 명령 14개의 사례와 제품 JSON·검수 증거 조건을 확인했다
- 기존 등록 명령의 모의 시험 9건이 통과했다. 임시 복제본에서 인자가 필요한 `export_text_probe`를 등록하고 거절 사례를 빼니 그 이름을 표시하며 실패했다. 사례를 추가하자 같은 시험이 통과했다
- Claude Opus 5.5 xhigh 검토 세션 `051a3c2e-58f6-439a-95a2-db1a3dc742f8`에서 병합을 막을 결함이 없었다. 공용 목록을 빈 인자형으로 선언한 호스트가 Tauri 자체 인자를 직접 받는 경우는 다음 점검에 남겼다
- 기본·Whisper 구성의 Tauri 시험과 Chrome 시나리오 23건, 패키지 6개와 필수 검사를 통과해 `ffd089b`에 병합했다. GitHub 이슈의 체크박스를 갱신하고 게시 내용과 대조했다. [공용 IPC 오류 시험 누락 검사 PR (#33)](https://github.com/guny524/seamone/pull/33) · [회귀 CI](https://github.com/guny524/seamone/actions/runs/46175962074) · [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46175962220)

## 2026-11-29 11:42 Tauri 호스트 IPC 타입 경계 병합
- 공용 목록으로 Tauri 진입 함수를 생성한다. 진입 함수에서 JSON을 공용 타입으로 읽고 창을 확인한 뒤 구현 함수에 넘긴다. 명령 이름, 플랫폼 조건, 제품 JSON과 검수 증거 규칙을 유지했다
- 공용 목록에 없는 선택 인자를 기존 호스트에 추가해도 모의 IPC 시험 9건이 통과했다. 새 구조에서는 선택 인자 추가가 E0061, 원본 Tauri 요청 타입으로의 교체가 E0308로 거절됐다. 정상 구조의 모의 IPC 시험 9건은 통과했다
- Claude Opus 5.5 xhigh 검토 세션 `1f818970-b117-4d1f-a81e-238fb9d652fd`에서 차단 결함이 없었다. async Clippy 우려는 로컬과 CI에서 통과했다. 서비스를 등록하지 않은 모의 호스트는 이제 입력·창 오류를 먼저 반환한다. 제품은 시작할 때 서비스를 등록한다
- 기본·Whisper IPC 시험, 브라우저 시나리오 23건과 패키지 6개를 확인하고 `e10565c`에 일반 병합했다. GitHub 이슈의 본문을 갱신하고 대조했다. 다음 점검은 생성된 진입 함수와 별개의 등록 경로를 확인한다. [호스트 IPC 타입 경계 PR (#35)](https://github.com/guny524/seamone/pull/35) · [회귀 CI](https://github.com/guny524/seamone/actions/runs/46216058511) · [패키지 빌드](https://github.com/guny524/seamone/actions/runs/46216058554)

## 2026-11-30 12:48 호스트의 별도 Tauri 등록 검사 병합과 오후 점검 시작
- 12:29 KST 사용자 지시로 기존 IPC 구조 검사를 이어 간다. 작업자는 현재 Codex 세션 하나, 독립 검토자는 Claude Opus 5.5 xhigh 한 세션씩이다. 예정 점검은 14:29, 16:29, 18:29이고 종료는 19:00 KST다. pstack 적용 범위는 Seamone 레포로 한정한다. 자세한 운영값은 프로젝트 board 3절에 있다
- 실제 호스트에 별도 Tauri 등록을 넣으면 기존 검사에서 통과했고 새 검사는 위치를 표시하며 거절했다. Opus가 찾은 플러그인의 `extend_api`와 변경한 빌드 스크립트도 앞 검사는 통과했고 최종 검사에서 각각 거절됐다. Cargo의 교체·비활성화 사례, 정상 구조 경계 시험 41건과 기존 IPC 모의 시험 9건을 확인했다
- Claude의 읽기 전용 재검토 세션 `9d5476be-4b86-46ef-8594-29af4a1ec536`에 남은 차단 결함이 없었다. 위임 절차에 따라 보호 파일 두 개의 변경을 확인하고 `897d4e1`에 관리자 병합했다. 전체 CI·패키지는 기존 운영 정책에 따라 병합 후 확인한다. [Tauri 별도 등록 검사 PR (#37)](https://github.com/guny524/seamone/pull/37)
- 제품 시작 코드에서 공용 등록 호출을 뺀 복제본은 새 구조 검사와 기존 IPC 모의 시험을 통과했다. 다음 점검에서는 제품 시작에서 공용 등록 호출이 빠지는 경우를 확인한다

## 2026-11-30 15:01 Orca 점검을 매시간으로 변경
- 2시간 예약을 종료하고 같은 Codex 세션에 매시간 예약을 연결했다. 19시부터 자정까지 쉬고 다음 날 09시에 종료 확인을 한다. 사용자 원문과 시간대는 프로젝트 board 3절에 있다
- 모의 시각으로 19시부터 자정까지 정규 신호가 없고, 자정에 재개하며, 작업 중 회차와 중복 요청을 건너뛰고, 09시 신호가 새 작업을 시작하지 않는 것을 확인했다. 새 타이머 구동을 확인했고 첫 정규 수신 확인은 남았다

## 2026-12-02 앱·연합학습 경계와 휴대폰 전송 이슈 등록
- [앱과 연합학습 폴더 분리 (#39)](https://github.com/guny524/seamone/issues/39), [휴대폰 전사 확인과 로컬 전송 (#40)](https://github.com/guny524/seamone/issues/40), [레포 전용 pstack 검사 (#41)](https://github.com/guny524/seamone/issues/41)를 등록하고 각각 본문을 다시 조회했다
- [녹음과 받아쓰기·수정 화면 (#5)](https://github.com/guny524/seamone/issues/5)의 교정은 데스크톱으로 한정했다. 휴대폰 재생과 로컬 전송 검증은 새 이슈에서 추적한다

## 2026-12-02 30분 단독 작업과 예약 검토
- 현 Codex 세션이 18:37 KST부터 30분마다 기존 범위를 이어 간다. 기존 이슈의 병목인 앱·연합학습 폴더 분리부터 시작했다
- 2026-12-03 09:05 KST에 Claude 구독 한도를 조회해 확인 후 Opus max 읽기 전용 검토를 한 번 실행한다. 구독 화면의 초기화 시각은 같은 날 08:59 KST다
- [데스크톱과 휴대폰 패키징 진입점 분리 (초안 PR #46)](https://github.com/guny524/seamone/pull/46)에 구조 검사와 패키징 명령 대조 결과를 올렸다

## 2026-12-02 18:37 첫 자동 점검과 연합학습 역할 경계
- 18:37:11 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 패키징 작업 6개의 성공을 확인했다. 새 LoRA 라운드 패키지는 [앱 패키징과 연합학습 라운드 경계 (초안 PR #46)](https://github.com/guny524/seamone/pull/46)에 올렸다. [레포 전용 pstack 검사 (#41)](https://github.com/guny524/seamone/issues/41)의 로컬 통합은 보호 규칙 수정과 충돌 해결을 포함해 목요일 예약 검토에 남겼다

## 2026-12-02 19:07 휴대폰 재생 출력 점검
- 19:07:19 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 휴대폰에서 음성을 시스템 장치로 출력하고 화면에 원본 샘플 위치를 전달하는 코드를 올렸다. 시험 결과와 실기기 검증 항목은 [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)에 있다

## 2026-12-02 19:37 전달 묶음 수신 점검
- 19:37:10 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 데스크톱 파일 가져오기와 로컬 네트워크 수신에 같은 전달 묶음 검증을 쓸 수 있게 했다. 패키징과 집중 시험 결과는 [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)에 있다

## 2026-12-02 20:07 송신 목록 점검
- 20:07:12 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 선택한 녹음과 전사 판본을 묶는 코드와 데스크톱 다시 열기 시험을 추가했다. [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)

## 2026-12-02 20:37 전달 묶음 스트림 점검
- 20:37:10 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 송수신의 길이 계산을 공용화하고 루프백에서 보관함 정상 저장과 전송 중단을 확인했다. [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)

## 2026-12-02 21:07 데스크톱 전달 묶음 재시도 점검
- 21:07:14 KST에 Orca 자동 작업 신호를 현재 Codex 세션에서 수신했다
- 같은 묶음의 재시도와 동시 수신에서 기존 녹음과 교정 초안이 보존되는 것을 확인했다. [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)

## 2026-12-02 21:30 마지막 단독 점검
- 21:30:13 KST에 마지막 Orca 작업 신호를 수신했다. 목요일 09:05 Opus max 검토는 별도 예약이다
- 앱 패키징·연합학습 라운드 경계 `213fe1a`와 로컬 pstack 통합 `53eb697`을 검토 대상으로 확인했다. 휴대폰 전송 초안에는 전사 목록의 선검사를 올렸다. [휴대폰 전사 확인과 로컬 전송 작업 기록](0040-2026_12_02-phone_playback_lan_handoff/issue_log.md)

## 2026-12-06 23:35 KST 원격에 보존된 Orca 작업 사본 정리
- 사용자 원문 “이미 push 됐으면 여기선 지워도 되잖아?”
- 원격과 HEAD가 같고 로컬 변경이 없는 연합학습 모의실험, 첫 전사, 앱과 연합학습 폴더 분리의 worktree를 제거했다. 각 브랜치와 열린 PR은 유지했다
- 휴대폰 로컬 전송 worktree에는 미커밋 수정이 있고 레포 전용 검사 worktree에는 미푸시 커밋이 있어 두 작업 사본을 유지했다

## 2026-12-06 23:40 KST 남은 Seamone worktree의 진척을 푸시하고 정리
- 사용자 원문 “완료되지 않은 이슈라도 tmp: 로 commit push 하고 로컬에서 지워줘, 나중에 작업할 때 commit ammend 해서 force with lease 하면 되잖아”
- 휴대폰 전송의 파일 길이 대조 변경은 임시 커밋 `e9f9440`으로 푸시했다. 레포 구조 검사는 기존 커밋 8개를 `53eb697`까지 푸시했다
- GitHub의 두 브랜치와 로컬 HEAD를 대조한 뒤 Orca에서 두 작업 사본을 제거했다. 로컬에는 기준 브랜치의 작업 사본 한 개가 있다

## 2026-12-10 01:12:03 KST 다국어 받아쓰기 모델 비교 시작

- 15시간 점검 타이머의 시험 메시지를 현재 Codex 터미널에서 받았다. 한국어 공통 평가 음성 64개의 기존 결과를 다시 채점했다. [모델별 편집 오류와 다음 측정](0003-2026_11_19-asr_engine_speed/issue_log.md)

## 2026-12-10 03:08 KST 모바일 전사 후보 점검

- Qwen 0.6B와 Whisper Small의 휴대폰 CPU 실측을 대조했다. Cohere Nano 한국어 시험에는 영어로 고정된 Android 배포본을 교체해야 한다. [기기별 결과와 변환판 조건](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0308-kst-휴대폰-cpu-측정과-한국어-변환판)

## 2026-12-10 04:08 KST 한국어 전사와 재생 위치의 일치

- 한국어 어절의 시작·끝을 사람이 교정한 공개 라벨을 확인하고, Cohere와 Qwen의 공개 수치가 각각 무엇을 측정했는지 기록했다. [근거와 실측 방법](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0408-kst-한국어-전사와-재생-위치의-일치)

## 2026-12-10 05:08 KST 한영 혼용과 이름·숫자 표기

- 한국어 보관 전사 64개의 숫자·영문 표기를 대조했다. 한국어 회의에서 전체 오류율과 영어 용어 재현율에 따라 Qwen과 Whisper의 순위가 달라지는 외부 평가도 확인했다. [공개 비교와 보관 자료의 표본 수](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0508-kst-한영-혼용과-이름숫자-표기)

## 2026-12-10 06:08 KST 소음과 한국어 발음에 따른 전사 오류

- 한국어 회의·전화·비원어민 음성에서 Qwen 두 크기의 오류율을 대조했다. 소음 종류에 따라 추가 학습의 효과가 반대인 사례와 한국어 녹음 쌍의 평가 조건을 기록했다. [환경별 결과와 출처](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0608-kst-소음과-한국어-발음에-따른-전사-오류)

## 2026-12-10 07:08 KST 긴 회의의 전사와 원본 시간축

- 한국어 회의 외부 평가에서 각 녹음의 길이와 청크 조건을 확인했다. 2시간 뒤에도 발화가 있는 공개 영어 녹음을 찾아 장시간 시험 자료로 기록하고, 현재 앱에서 녹음 길이가 제한되는 경로를 대조했다. [평가 조건과 확인한 코드](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0708-kst-긴-회의의-전사와-원본-시간축)

## 2026-12-10 08:08 KST 모바일 증류에 쓸 교사 모델과 학습 코드

- 네 공개 체크포인트의 라이선스와 지원 언어를 확인했다. Qwen을 10개 언어의 공통 교사로 두고 Cohere를 7개 언어에서 같은 조건으로 비교할 근거와, 실제 학생 학습에 추가로 필요한 부분을 기록했다. [모델 설정과 학습 코드 대조](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0808-kst-모바일-증류에-쓸-교사-모델과-학습-코드)

## 2026-12-10 09:08 KST MAI와 Soniox의 한국어 성적과 휴대폰 배포

- 한국어 대화와 낭독에서 MAI·Soniox가 각각 어떤 모델과 같은 음성으로 평가됐는지, 휴대폰에 현재 모델을 넣을 수 있는 공개 경로가 있는지 확인했다. [평가 조건과 배포 근거](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-0908-kst-mai와-soniox의-한국어-성적과-휴대폰-배포)

## 2026-12-10 10:08 KST 한국어 띄어쓰기와 문장부호가 전사 순위에 미치는 영향

- 같은 한국어 발화를 네 가지 표기 기준으로 다시 채점했다. 공통 64개에서는 Qwen 1.7B가 매번 앞섰고, 27개에서 Qwen 0.6B와 Whisper Turbo의 순서는 기준에 따라 바뀌었다. [자료별 결과와 차이의 범위](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-1008-kst-한국어-띄어쓰기와-문장부호가-전사-순위에-미치는-영향)

## 2026-12-10 11:08 KST 작은 모델로 바꿀 때 언어별 정확도 차이

- 두 공개 평가에서 Qwen 모델 크기에 따른 언어별 오류와 Cohere Nano가 앞선 언어를 대조했다. 힌디어에서는 교사 자체의 오류율도 높아 별도 점검 항목으로 남겼다. [언어별 수치와 시험 조건](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-1108-kst-작은-모델로-바꿀-때-언어별-정확도-차이)

## 2026-12-10 12:08 KST 100~250M급 모바일 전사 모델의 언어와 실기기 측정

- Whisper Small과 SenseVoice Small의 Galaxy 영어 처리 시간, 별도 PC 평가의 한국어 오류율, Kanana 인코더와 TranscribePsy 배포판의 적용 범위를 확인했다. [휴대폰 모델 비교 근거](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-1208-kst-100250m급-모바일-전사-모델의-언어와-실기기-측정)

## 2026-12-10 14:08 KST 무음에서 생기는 전사와 언어 지정

- Qwen의 무음 전사는 언어 자동 감지와 영어 지정에서 크게 달랐다. 같은 휴대폰에서 한국어를 지정해 시험할 때는 짧은 발화 누락도 함께 세도록 기록했다. [모델별 수치와 비교 조건](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-10-1408-kst-무음에서-생기는-전사와-언어-지정)

## 2026-12-10 15:08 KST 다국어 전사 모델 비교 결과

- 연구용 교사는 Qwen3-ASR 1.7B, 모바일 속도·품질 비교 기준은 Whisper Small과 Qwen 0.6B로 정리했다. Cohere Transcribe 2는 지원하는 7개 목표 언어에서 비교한다. 제품 모델 선정에 필요한 기기별 측정은 열어 뒀다. [다섯 평가 항목과 남은 실기기 시험](0003-2026_11_19-asr_engine_speed/issue_board.md#9-1-다국어-교사와-휴대폰-학생-모델-비교)

## 2026-12-11 이전 작업과 연구 대화 대조

- 11월 원본의 마지막 인계는 lint 예외 정리, 주석 검사, native 재생 증거와 CI였다. [재생 증거를 강화한 병합 (#23)](https://github.com/guny524/seamone/pull/23)과 후속 기록 `445eb4b`는 기준 브랜치 `18ce70f`의 조상이다. [구조 검사 이슈의 실기기 재생 시험](0015-2026_11_27-pstack_structure_checks/issue_board.md)은 아직 열려 있다. 각 OS의 내장 출력·Bluetooth 및 macOS AirPlay 지연을 사람이 실제 장치에서 확인하는 일이다
- 12월 4일 대화에서 전달된 패치 파일명 여덟 개와 현재 기준 코드를 대조했다. 전달된 시험 건수는 당시 작성자의 보고다. 이 작업 사본, 임시 작업물과 다운로드 폴더에서 패치 원본을 찾지 못해 byte 단위 동일성 및 해당 시험 실행은 확인하지 못했다
- `seamone-training-fixture-duration-20261204.patch`는 연구용 FLEURS 표본의 실제 디코딩 길이와 캐시 재검사 건이다. 현재 추출기는 TSV의 12초 기준과 파형의 채널·표본율을 검사한다. 빈 파형·12초 초과 파형의 새 추출/캐시 재사용 거절은 확인이 남았다. 회의 녹음에는 이 12초 기준을 쓰지 않는다
- `seamone-correction-validation-20261204.patch`는 버튼·단축키·저장의 공백/32 KiB 경계 일치, `seamone-long-meeting-20261204-v2.patch`는 최대 60초 단위로 읽고 2시간 17초의 합성 회의를 재개하는 시험이다. 기준 코드에는 저장 검증이 있으나 교정 버튼의 허용 조건은 다르고 녹음은 30분으로 제한된다. RIFF/WAV의 파일 크기 한도도 남는다. [녹음·교정의 할 일](0005-2026_11_19-record_transcribe_edit/issue_board.md#7-8-긴-회의와-화자별-겹말-검수)
- `seamone-training-yield-20261204.patch`는 전경 작업 우선, 다음 배치 중단과 재시도 건이다. 현재 runtime은 학습 시작 전 및 결과 반영 전에 전경 상태를 검사한다. 배치 중 양보, 실제 CPU/GPU 학습기와 연결은 별도 작업이다. [무라벨 학습과 전경 작업 시험](0004-2026_11_19-unlabeled_fl_sim/issue_board.md#7-10-무라벨-기기-학습-뒤-중앙에서-전사를-학습하는-비교-실험)
- `seamone-mobile-benchmark-v1.patch`, `seamone-mobile-asr-distillation-v1.patch`, `seamone-asr-distillation-series-20261204.patch`는 다섯 평가 축, CTC 학생, Qwen 교사 라벨 생성 순서다. 마지막 파일은 앞 변경을 포함한다. 대화에 보고된 CPU 합성 시험을 실제 교사 전사나 휴대폰 학습 성적으로 계산하지 않는다. 교사·학생의 비교 자료는 [다국어 전사 교사와 휴대폰 모델 평가 초안 (#58)](https://github.com/guny524/seamone/pull/58)에 있고 기준 브랜치에 병합되기 전이다
- `seamone-korean-overlap-availability-20261204.patch`는 당시 DAI-ASR-I18N 공개 배포본의 한국어 음성 부재에 관한 정정이다. 이후 조사한 DAIS-2와 동일한 배포본으로 취급하지 않는다. 화자별 채널에서 발표된 CER와 한 마이크의 한국어 겹말 재현 결과를 구별한다. [벤치마크와 데이터 접근 조건](0003-2026_11_19-asr_engine_speed/issue_board.md#9-1-다국어-교사와-휴대폰-학생-모델-비교)

## 2026-12-13 음성·학습 논문과 설계 근거

- [음성 처리와 학습에 쓰는 논문·자료](0003-2026_11_19-asr_engine_speed/speech_references.md)에 발화 검출부터 화자별 검수, 기기 사전학습, 서버 평가, 휴대폰 모델 선정까지 원문과 해당 시험을 연결했다. 다섯 평가 축마다 자료를 명시하고 외부 발표와 로컬 재채점의 조건을 함께 기록했다

## 2026-12-14 12:53 KST 한 시간 점검 수신과 필수 검사 상태
- [대기 중인 변경 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [필수 검사 실행](https://github.com/guny524/seamone/actions/runs/49137066398)이 공개 저장소의 `pull_request_target` 기본 제한으로 시작 전에 멈췄다. 기준 브랜치 `18ce70f`에서 이 이벤트를 쓰는 파일은 `.github/workflows/guard-review-trusted.yml` 하나다. GitHub에서 실행 작업 수 0개, 별도 Actions 정책 0개, develop 필수 검사 `guard-rules-review-trusted`를 확인했다. 설정과 병합 상태는 바꾸지 않았다
- [교차 리뷰 절차를 담은 PR (#59)](https://github.com/guny524/seamone/pull/59)의 결정 번호 두 개가 로컬의 연구 결과 보관 위치와 기기 음성 처리 결정 번호와 겹친다. 통합할 때 각 결정의 원문과 참조를 유지하고 번호를 구분한다
- 12월 10일 단기 예약의 종료 기록을 확인했다. [운영 방침](project_board.md#3-운영-방침)에 맞춰 별도 Orca 타이머에서 기존 Codex 세션으로 시험 신호를 보냈고 12:53:04 KST에 수신을 기록했다. 일주일 전체를 대조해 이동 시간을 뺀 138개 예약 시각을 확인했다. 첫 정기 점검 예정 시각은 13:07 KST다

## 2026-12-14 14:25 KST 전사 엔진의 Silero 모델 선택
- 13:07 신호는 `session_unavailable`로 수신이 확인되지 않았다. 14:07 신호에서 [내장 모델과 개발용 모델 선택 오류를 재현하고 수정했다](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1422-kst-내장-silero와-개발용-모델-선택-시험). 실제 설치 파일로 전사하는 시험과 한국어 회의에서 발화 감지 전후의 속도 및 정확도 비교가 남았다

## 2026-12-14 15:30 KST 발화 감지 경계와 누락
- 15:07 점검에서 [20초 경계 앞의 음성이 전사 입력에서 빠지는 문제](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1530-kst-20초-경계와-낮은-음량의-발화)를 재현해 고쳤다. 감지기가 두 창에서 모두 놓친 작은 목소리와 실제 Whisper 전사 품질은 추가 확인이 필요하다

## 2026-12-14 17:52 KST 기기 음성 비교와 교정문 검증
- [화자 비교 입력과 겹말](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1719-kst-화자-비교-입력과-겹말), [한 녹음의 발화별 화자 거리](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1740-kst-한-녹음의-발화별-화자-거리). Mac CPU에서 공개 음성을 섞은 24초 녹음의 7구간을 비교했다. 짧아 비교할 수 없는 구간도 원본 시각을 남긴다. 화자 식별 정확도와 두 사람이 동시에 말한 내용의 전사 품질은 미측정이다
- [교정문 입력과 재생 기록](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-14-1732-kst-교정문-입력과-재생-기록). 초안 저장과 교정 확정이 공백과 UTF-8 바이트 수를 같은 규칙으로 검사한다. 글을 바꾸지 않은 경우 재생 완료 상태를 보존한다
- 데스크톱 host를 제외한 Rust 시험 177개와 모의 호스트 시험 5개, 구조 검사 167개가 통과했다. WASM Clippy, 도메인 의존성 검사와 서식을 확인했다. 실제 출력 장치 시험 한 건을 건너뛰었다. 브라우저, 기기 재생, 실제 Whisper 전사와 GitHub 통합 검사는 이번 결과에 포함하지 않았다
- [FLEURS 연구 표본의 준비와 재사용](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1726-kst-fleurs-연구용-표본의-길이와-정답)에서 실제 음성과 정답을 검사했다. 표본 한 건에 적용하는 12초 기준은 회의 길이에 영향을 주지 않는다
- 준비 명령을 생략해도 [연구용 모델을 읽기 전에 FLEURS 출처와 버전을 대조한다](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-14-1754-kst-학습-직전의-표본-출처-확인)

## 2026-12-14 17:59 KST 점검 신호 미전달
- 15:07 신호를 받은 뒤 같은 세션의 터미널 식별자가 바뀌었다. 16:07과 17:07에는 예약이 전송을 멈췄다. 사용자 지시로 작업을 이어 갔으며 두 회차를 자동 수신으로 기록하지 않았다. 기존 예약은 시작할 때만 전송 대상을 읽으므로 현재 상태로는 12월 15일 01:07 신호도 전달되지 않는다. 시간표와 기존 세션을 유지했다

## 2026-12-14 19:09 KST 점검 신호 전송 복구
- [16:07과 17:07에 신호가 전달되지 않은 원인](#2026-12-14-1759-kst-점검-신호-미전달)은 시작할 때 읽은 터미널 식별자를 계속 사용한 것이었다. 이제 매회 같은 Orca 세션과 Seamone 작업 폴더에서 현재 터미널을 찾고 전송 직전에 세션 위치와 작업 상태를 다시 확인한다
- 일시적으로 터미널을 찾지 못하면 전송 전에만 다시 조회한다. 대상이 여러 개이거나 세션이 작업 중이면 건너뛰고, 이미 전송을 시도한 회차는 응답이 없어도 다시 보내지 않는다
- 19:04:47에 이 세션에서 시험 신호를 수신했다. 터미널 교체, 중복 방지, 중단 요청, 일주일 시간표를 포함한 검사 15개가 통과했다
- 19:05:58에 기존 점검 프로그램을 다시 시작해 한 개만 실행 중임을 확인했다. 놓친 두 회차는 재실행하지 않았다. 다음 정규 점검은 12월 15일 01:07로 수신 전이다

## 2026-12-15 01:25 KST 정기 점검 수신과 발화 구간 검증
- [전송 대상 조회를 고친 뒤](#2026-12-14-1909-kst-점검-신호-전송-복구) 첫 정기 신호가 01:07:01에 전송됐고 01:07:09에 기존 Seamone 세션에 도착했다. 수신 기록은 한 건이다. 같은 점검 프로그램이 한 개만 실행 중이다
- [발화에서 남은 샘플 수](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0124-kst-기준-발화에서-남은-샘플-측정)와 [겹말 및 미등록 화자의 비교 결과](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0124-kst-다른-단어로-본-화자-거리와-겹말)를 기록했다. 제품의 음성 처리와 검수·학습 정책은 유지했다
- [실제 모델 시험과 읽기 전용 검토](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0125-kst-발화-구간-측정-검증), 구조 검사 167개, 도메인 검사, 서식, 음성 처리와 최소 runtime 및 WASM의 Clippy를 확인했다. 데스크톱 host를 제외한 Rust 시험 177개, 모의 호스트 시험 5개가 통과했다. 실제 소리가 나는 출력 장치 시험 1개는 건너뛰었다. 노트북 앱 설치와 실행, 실제 Whisper 전사, 휴대폰 실측은 하지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있고 [필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 실행 작업을 하나도 시작하지 못했다. GitHub 이벤트 정책은 그대로 두었다

## 2026-12-15 02:49 KST 긴 회의 처리와 저장 취소 검증
- [점검 신호 전송 복구](#2026-12-14-1909-kst-점검-신호-전송-복구) 뒤 두 번째 정규 신호를 02:07:01에 전송했고 기존 세션에서 02:07:13에 한 번 수신했다
- [긴 회의의 전사와 재생 위치](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0227-kst-긴-회의의-전사와-재생-위치), [저장 취소와 전사 한도](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0248-kst-긴-회의-저장-취소와-전사-한도), [60초 경계를 걸친 발화](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0248-kst-60초-경계를-걸친-발화)를 로컬 작업 사본에서 확인했다
- `make test`에서 데스크톱 host를 제외한 Rust 시험 192개와 화면 시험용 데이터 검사 5개가 통과했다. 제품 소스와 설정 151개를 대조한 별도 사본에서 Whisper 기능을 켠 모의 Tauri IPC 시험 13개와 전체 workspace Clippy가 통과했다. 실제 출력 장치 시험은 실행하지 않았다
- `make -C crates/seamone-asr test-speech`에서 Whisper를 켠 ASR 시험 28개와 runtime 시험 97개가 통과했다. 이 수치는 기본 시험과 겹친다. 공개 모델이 필요한 감지 시험은 `test-speech-models`로 확인했다. 실제 Whisper 가중치로 전사하거나 노트북에 앱을 설치·실행하지 않았다
- 구조 검사 167개, 서식, 도메인, 최소 runtime, WASM 검사가 통과했다. 두 시험의 빈 목록 단언을 실패 시 실제 목록이 표시되도록 고친 뒤 해당 시험과 전체 workspace Clippy를 다시 확인했다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있다. [보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure` 상태로 실행 작업이 0개였다. 승인 전인 GitHub 이벤트 정책과 보호 파일 목록은 변경하지 않았고 이번 변경을 게시하거나 병합하지 않았다

## 2026-12-15 03:33 KST 한국어 공개 음성의 전사 입력 비교
- [기존 점검 신호 전송 복구](#2026-12-14-1909-kst-점검-신호-전송-복구) 뒤 세 번째 정기 신호를 03:07:01에 전송하고 같은 세션에서 03:07:08에 한 번 수신했다
- [받아쓰기 엔진과 기기별 속도 측정 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [한국어 낭독 10개에 적용한 Silero의 구간과 측정 절차](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0324-kst-한국어-발화-10개의-전사-입력과-측정-명령)를 확인했다. [시간 한도를 넘긴 측정](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0332-kst-전사-속도-측정의-시간-한도)은 5개로 다시 재고 결과에 표본 수를 표시한다. Whisper의 실제 처리 속도와 회의의 글자 누락은 미측정이다
- 데스크톱 host를 제외한 `make test`에서 Rust 시험 200개와 화면 시험 데이터 검사 5개가 통과했다. 이후 시간 한도 시험을 더해 최종 측정 도구 시험 9개를 기본 빌드와 Whisper 빌드에서 각각 확인했다. 기기 출력 장치 시험은 실행하지 않았다
- `make -C crates/seamone-asr test-speech test-speech-models`에서 Whisper를 켠 ASR 시험 28개, runtime 97개, 기존 음성 도구 입력과 구간 시험 8개, 공개 음성 모델 시험 1개, 외부와 내장 Silero 시험 각 5개와 4개가 통과했다. 구조 검사 167개, 포맷과 도메인 검사, 최소 runtime 및 음성 도구 Clippy가 통과했다
- Opus 5.5 xhigh가 측정 경로와 시간 한도 처리를 각각 읽기 전용으로 검토했고 재현할 결함을 지적하지 않았다. 입력 해시와 각 구간, 기본 파일 위치, 앱에 측정 전용 feature가 들어가지 않는지는 실행 결과로 별도 대조했다. 스레드 수는 Whisper에 전달한 설정값이며 운영체제에서 실제로 사용한 코어 수는 측정하지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 점검 시작 시 열려 있었다. [보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행 작업이 0개였다. 보호 파일과 이벤트 정책을 유지했고 이번 변경을 게시하거나 병합하지 않았다

## 2026-12-15 04:24 KST 한국어 낭독 표본의 전사 비교
- [기기별 전사 속도와 정확도 비교 (#3)](https://github.com/guny524/seamone/issues/3)에서 [한국어 낭독의 내용과 화면 표기](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0421-kst-한국어-낭독의-내용과-화면-표기-채점)를 각각 재채점했다. 같은 발화 ID에 다른 정답이나 녹음 길이가 섞이면 비교를 중단하도록 고쳤다. 기존 전사 1,251건의 모델 5개와 자료 3종별 점수, 공통 발화의 오류율과 두 모델의 차이는 변경 전후 같았다
- `make -C model_eval test`로 연구 시험 157개, 삭제 경계 시험 19개와 Ruff 검사를 통과했다. `make check-comments check-lint-exceptions`도 통과했다. Opus 5.5 xhigh가 제기한 반올림 및 앞뒤 공백 문제는 해당 표본의 오류율에 영향을 주지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있다. [보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행 작업이 0개다. 원격 게시나 병합, 앱 실행과 모델 추론은 하지 않았다

## 2026-12-15 05:38 KST 교정 화면의 전사 시각과 녹음 범위
- [녹음·받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에서 [교정 화면의 전사 시각과 겹친 줄](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0524-kst-교정-화면의-전사-시각과-겹친-줄)을 구현했다. [빠른 검수의 녹음 범위와 재생선](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0537-kst-빠른-검수의-녹음-범위와-재생선)도 수정했다. 시간축에서 겹치는 전사를 읽을 수 있다. 화자 식별과 화자별 오류 저장 및 내보내기는 아직 남아 있다
- `make test-ui-state`로 화면 시험 21개를 통과했다. `make test TEST_PATTERN="--exclude seamone --locked"`에서 화면 시험을 제외한 Rust 시험 187개와 모의 호스트 시험 5개가 통과했다. Tauri 호스트와 출력 장치가 필요한 시험 한 건은 제외했다. 브라우저 시험에는 새 시나리오를 반영하고 문법 검사를 했다. 노트북에서 앱과 브라우저는 기동하지 않았다
- `make check-architecture`에서 167개 시험이 통과했다. 마지막 수정 후 import, 주석, lint 예외 검사와 `make lint-format lint-wasm-code`, 화면 코드와 시험의 native Clippy도 통과했다. Opus 5.5 xhigh의 마지막 검토에서 재생선과 녹음 선택에 관한 추가 결함은 보고되지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있고 [보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행 작업이 0개다. 이번 변경은 로컬 작업 사본에만 있다

## 2026-12-15 06:44 KST 첫 전사 재시도와 검수 중 녹음 저장
- [녹음과 기기 안 전사, 조각별 편집 (#5)](https://github.com/guny524/seamone/issues/5)의 [첫 전사와 오류 복구](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0625-kst-첫-전사-실패-후-같은-녹음-재시도)를 로컬 작업 사본에 반영했다. [첫 전사 초안 PR (#11)](https://github.com/guny524/seamone/pull/11)은 현재 `develop`과 충돌한다. 초안에서 통과한 CI는 이번 변경의 검증에 포함하지 않았다
- [마이크 녹음 저장이 늦게 끝나도 기존 선택과 오류 안내가 유지되는지](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0639-kst-전사와-마이크-저장-응답-순서-및-교정-목록-복구) 확인했다. [검수 화면에서 나온 뒤의 선택과 학습 자격](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-0644-kst-검수-후-복귀와-학습-자격-확인)도 확인했다. 실제 SQLite에 저장한 수정 초안과 자동 전사는 학습에서 빠졌고, 모의 재생을 마치고 확인한 한 건만 대기열에 남았다
- `make test TEST_PATTERN="--exclude seamone --locked"`에서 화면 시험 34개를 포함한 Rust 시험 222개와 모의 호스트 시험 7개가 통과했다. `make check-architecture` 시험 167개, 형식 검사, WASM Clippy와 화면·runtime 시험의 native Clippy가 통과했다. Tauri 호스트 전체를 대상에서 뺐고 실제 출력 장치가 필요한 시험 한 건은 건너뛰었다. 노트북에서 앱과 브라우저를 기동하지 않았다 Opus 5.5 xhigh가 검토한 응답 순서 문제를 재현해 고쳤고 2026-12-15 06:46 KST에 확인한 마지막 검토에는 추가 지적이 없었다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있다. [보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행 작업이 0개다. 이번 변경을 게시하거나 병합하지 않았다

## 2026-12-15 07:30 KST 한국어 낭독의 이름과 수량 비교
- [기기별 받아쓰기 엔진 비교 (#3)](https://github.com/guny524/seamone/issues/3)에서 [인명과 영문 이름, 수량의 표기](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0729-kst-한국어-낭독의-이름과-수량-표기)를 나눠 채점했다. 같은 수량을 한글과 숫자로 다르게 쓴 경우와 실제로 값이 달라진 경우를 구분하기 위해 [지정한 표현 목록](../model_eval/seamone_research/bench_terms.py)을 썼다
- [연구용 채점 시험](../model_eval/tests/test_bench_terms.py)에서 한글 수사의 뒷부분만 인식하거나 붙여 쓴 날짜를 놓치는 오류, 따옴표와 수식 기호에 따른 차이를 재현하고 수정했다. `make -C model_eval test` 200개와 `make check-architecture` 167개가 통과했다. 공개 낭독의 저장 전사만 사용했고 앱과 학습 대기열은 바꾸지 않았다
- [다국어 전사 모델 평가 근거 PR (#58)](https://github.com/guny524/seamone/pull/58)과 [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있다. [통합 PR의 보호 규칙 필수 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 시작한 작업이 없다. 저장소의 이벤트 정책, 게시 및 병합 상태는 바꾸지 않았다

## 2026-12-15 07:46 KST 한국어 수량 경계의 검토와 검증
- [고유어 수사와 날짜 뒤의 표현](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0740-kst-수량을-잘못-나누는-사례)과 [날짜 범위 뒤의 횟수](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0745-kst-날짜-범위-뒤에-나오는-횟수)를 검증했다. ‘열 두 번’의 뒷부분은 ‘두 번’으로 세지 않고 ‘십사일∼십오일 두 번’에서는 마지막 횟수를 센다. 목록에 없는 날짜와 수량 전부를 해석할 수는 없다
- Opus 5.5 xhigh의 마지막 읽기 전용 검토에서 범위 처리 변경으로 생긴 추가 결함은 보고되지 않았다. 수정본으로 실행한 `make -C model_eval test`의 연구 시험 212개와 Ruff, `make check-architecture`의 구조 시험 167개가 통과했다. 경계를 고치기 전후에 19개와 56개 발화의 집계를 각각 대조했다. 두 비교에서 모두 결과가 유지됐고 입력 파일도 바뀌지 않았다
- 다음 평가에는 한영 혼용 발화의 전환 위치를 표시한 자료와 같은 음성을 처리한 모델별 전사가 필요하다. 한국어 낭독에 나온 영문 이름 점수로 한영 혼용 성능을 판단하지 않는다

## 2026-12-15 08:28 KST 한영 혼용 전사의 평가와 정답 대조
- [기기별 받아쓰기 비교 (#3)](https://github.com/guny524/seamone/issues/3)에서 [한영 혼용 전사 채점기](../model_eval/README.md#6-hike-한영-혼용-전사-채점)를 추가했다. [HiKE 정답 1,121개로 한 대조](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0822-kst-한영-혼용-발화의-정답-대조)에서 기본 외래어 치환과 치환을 끈 결과가 달랐다. 모델을 실행한 결과와 구별해 기록했다
- [전환 위치의 특수 공백과 모델별 입력 검증](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0826-kst-전환-위치의-특수-공백과-모델별-입력-검증)에서 차이가 난 세 종류의 구분 문자 처리를 고쳤다. 발화별 두 오류율과 두 분모가 26,904개 조합에서 별도 계산과 일치했다. Opus 5.5 xhigh가 지적한 사례를 포함해 시험을 보강했고 재검토에서 새 결함은 보고되지 않았다
- `make -C model_eval test`에서 연구 시험 242개와 Ruff가 통과했고 `make check-architecture`에서 구조 시험 167개가 통과했다. [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없었다. 이번 수정은 로컬에만 있다

## 2026-12-15 09:21 KST 한국어 소음 환경에서 같은 발화의 오류율 비교
- [기기별 받아쓰기 비교 (#3)](https://github.com/guny524/seamone/issues/3)에 [소음 녹음 쌍 채점 명령](../model_eval/README.md#7-한국어-소음-녹음-쌍-비교)을 추가했다. [공개 라벨 예시와 합성 전사 대조](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-0921-kst-한국어-소음-녹음-쌍의-채점)로 장치와 소음 종류별 계산을 검증했다. 실제 음성 인식 성능은 측정 전이다
- `make -C model_eval test`에서 연구 시험 273개와 Ruff가 통과했다. `make check-architecture`에서 구조 시험 167개가 통과했다. Opus 5.5 xhigh의 코드 검토에서 새 결함은 보고되지 않았다. [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없다. 이번 수정은 로컬에만 있다

## 2026-12-15 10:28 KST 지역과 방언 어절에 따른 한국어 전사 평가
- [기기별 받아쓰기 비교 (#3)](https://github.com/guny524/seamone/issues/3)에 [지역별 표준어와 방언 발화 채점](../model_eval/README.md#8-지역별-표준어와-방언-발화-비교)을 추가했다. [공개 예시와 합성 녹음의 발화 비교](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1020-kst-지역별-표준어와-방언-발화-비교)에서 어절 표지가 불완전한 발화, 전사가 누락된 발화와 빈 전사를 구분했다. 실제 모델별 점수는 미측정이다
- 첫 검토에서 확인한 [문장 일부의 방언 어절 변환](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1028-kst-문장-일부의-방언-어절-변환)과 어절별 표준어 필드 시험을 보완했다. Opus 5.5 xhigh의 후속 검토에서 새 결함은 보고되지 않았다. `make -C model_eval test`에서 연구 시험 324개와 Ruff, `make check-architecture`에서 구조 시험 167개가 통과했다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없다. 이번 변경은 로컬에만 있다

## 2026-12-15 11:35 KST 한국어 짧은 대답과 무음의 구간별 전사 비교
- [기기별 받아쓰기 비교 (#3)](https://github.com/guny524/seamone/issues/3)에 [언어와 발화 감지 조건별 채점](../model_eval/README.md#9-한국어-발화-구간에서-언어-설정과-발화-감지-비교)을 추가했다. [공개 음성 비교](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1125-kst-앞선-소리에-따라-달라지는-짧은-대답의-감지)에서 같은 짧은 대답의 감지가 앞선 발화에 따라 달라졌다. [짧은 입력과 네 조건의 채점](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1135-kst-짧은-입력과-네-조건의-채점)에 Whisper의 최소 길이 확인과 Opus 5.5 xhigh 검토 결과를 남겼다
- `make -C model_eval test`의 연구 시험 368개와 Ruff, `make check-architecture`의 구조 시험 167개가 통과했다. `make -C crates/seamone-asr test-speech`에서 전사기 단위 시험 30개와 runtime 시험 98개가 통과했다. `test-speech-models`에서 실제 Silero와 CAM++ 시험, 두 구성의 측정 시험 각 12개와 Clippy가 통과했다. 실제 Whisper 가중치를 쓰는 시험과 물리 출력 장치 시험은 실행하지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없다. 이번 변경은 로컬에만 있다

## 2026-12-15 12:31 KST 작은 발화와 환경음의 감지 비교
- [기기별 받아쓰기 비교 (#3)](https://github.com/guny524/seamone/issues/3)에 [원본과 증폭본의 감지 범위 비교](../README.md#작은-소리를-키우기-전후의-감지-범위-비교)를 추가했다. [Silero CPU 측정](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1227-kst-낮은-음량의-한국어-발화와-환경음-감지)에서 작은 단어 15개 중 통째로 빠진 구간이 무음 배경에서 9개에서 0개로 줄었다. 더 큰 빗소리를 더한 경우 11개에서 9개로 줄었다. 앱 설정은 유지했다. 실제 Whisper 전사 정확도와 장치 부담은 측정하지 않았다
- `make -C crates/seamone-asr test-bench-asr lint-bench-asr`에서 두 구성의 측정 시험이 각 18개씩 통과했다. `lint-speech`의 Clippy와 `make check-architecture`의 구조 시험 167개도 통과했다. Opus 5.5 xhigh가 감지 범위 계산과 실행, 출력 코드를 검토했고 재현 가능한 추가 결함은 보고하지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없다. 이번 변경은 로컬에만 있다

## 2026-12-15 12:36 KST 단어 구간의 신호 대 잡음비를 맞춘 대조 시험
- [같은 단어와 배경음으로 만든 48쌍의 대조 시험](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1236-kst-단어-구간의-신호-대-잡음비를-맞춘-대조-시험)에서 배경음 세기와 시작 위치를 바꿨다. 빗소리가 강할수록 증폭으로 다시 잡는 발화가 줄었고 말소리가 없는 시계 소리도 선택됐다. 따라서 감지 결과를 합쳤을 때의 발화 누락과 추가된 비발화 시간을 함께 기록했다

## 2026-12-15 14:27 KST 데스크톱에서 전사 시각을 넣어 저장하기
- [녹음과 기기 안 받아쓰기·수정 화면 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에서 [시간이 겹친 전사를 파일에 남기는 방식](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-15-1425-kst-겹친-전사의-원본-시각과-텍스트-파일-저장)을 구현했다. 각 조각의 시작과 끝은 녹음 원본 기준이다. 화자 ID가 없어 미확정으로 남긴다. 복사와 본문만 저장할 때는 원래 글을 유지한다
- 검증은 로컬에서 진행했다. [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 작업이 실행되지 않은 상태다. 보호 목록과 GitHub 이벤트 설정을 유지했고 게시·병합하지 않았다

## 2026-12-15 16:28 KST 겹말에서 한 사람의 전사만 빠진 경우
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [화자별로 전사가 빠진 시간과 겹친 시간의 계산](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1623-kst-한-마이크의-겹말과-화자별-전사-누락)을 검증했다. 공개 한국어 단어를 합친 녹음과 모의 전사를 사용했다. 실제 회의에서 전사 모델의 정확도는 아직 측정하지 않았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없었다. 이번 평가는 로컬에서 검증했으며 GitHub 설정, 앱의 전사와 학습 조건은 바꾸지 않았다

## 2026-12-15 17:29 KST 긴 전사에서 같은 오류율을 보인 누락과 반복
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [전사 구간을 이을 때 누락과 반복을 구분하는 시험](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1729-kst-긴-전사-경계의-글자-누락과-반복)을 마쳤다. 한국어와 영어 공개 자료의 시각과 모의 전사로 검증했다. 한국어 장시간 회의에서 실제 전사와 재생 시각을 비교하는 일은 남아 있다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 여전히 `startup_failure`로 작업이 시작되지 않았다. 로컬 평가 코드와 기록만 변경했다

## 2026-12-15 18:31 KST 긴 녹음에서 전사기에 들어간 구간 확인
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)의 [긴 녹음 평가](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1831-kst-긴-녹음의-실제-전사-입력과-원본-시각)에서 원본 기준으로 발화 감지와 전사 경계를 대조했다. 2시간을 넘긴 합성 WAV에서 모의 전사와 시험용 정답 사이에 둔 두 글자 차이를 지정한 경계에서만 찾았다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없었다. 평가 도구와 문서를 로컬에서 검증했다. 제품 JSON, 검수와 학습 조건 및 저장소 보호 설정은 그대로 유지했다

## 2026-12-15 19:20 KST 짧은 대답이 전사기에 들어갔는지 확인하기
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [녹음 한 건의 발화별 입력과 전사 줄](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-1920-kst-긴-녹음에서-빠진-발화와-전사-줄-구분)을 대조했다. 공개 음성을 조합한 시험에서 Silero가 짧은 대답 9개 중 3개를 통째로 걸렀다. 나머지 6개의 모의 전사를 비우면 입력이 없던 3개와 구분할 수 있었다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 `startup_failure`로 실행된 작업이 없었다. 이번 변경은 로컬 평가 코드와 문서에 한정했다

## 2026-12-15 20:19 KST 음성 감지를 켜고 끈 두 전사 결과 비교
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [같은 녹음의 발화 감지 전후 보고서](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-2019-kst-같은-녹음에서-발화-감지-전후의-전사-입력-비교)를 대조했다. 공개 음성 조합에서 전사 입력이 93.112초 줄었고 짧은 대답 3개가 빠졌다. 실제 Silero와 모의 전사기로 확인했다
- [기존 작업 통합 PR (#60)](https://github.com/guny524/seamone/pull/60)의 [보호 규칙 검사](https://github.com/guny524/seamone/actions/runs/49137066398)는 실행된 작업이 없는 `startup_failure` 상태다. 이번 변경은 로컬 평가 코드와 기록에 한정했다

## 2026-12-15 21:23 KST 긴 녹음에서 감지와 전사에 걸린 시간
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [감지 시간과 전사 시간을 따로 측정](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-2123-kst-긴-녹음의-발화-감지-시간과-전사-시간)했다. 실제 Silero와 모의 전사기로 전사 입력이 줄어도 총 처리 시간이 늘어나는 경우와 2시간 뒤의 발화 위치를 확인했다. 실제 Whisper의 회의 성능은 미측정이다

## 2026-12-15 22:22 KST 같은 정답으로 발화별 글자 누락 비교
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [발화 감지 전후에 같은 발화의 글자 오류를 비교](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-2222-kst-같은-정답으로-발화별-글자-누락-비교)했다. 실제 Silero 입력 구간에 모의 전사를 배치해 짧은 대답 3개가 빠지면 4자 삭제로 집계되는지 확인했다. 실제 Whisper의 회의 전사는 아직 측정하지 않았다

## 2026-12-15 23:20 KST 정답 발화 밖의 전사와 무음 구간 비교
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [정답 발화 밖에 나온 글](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-15-2320-kst-정답-발화-밖의-전사와-무음-구간-비교)을 확인했다. 발화의 글자 오류율이 같아도 무음에 나온 전사와 표시하지 않은 시간의 전사를 따로 볼 수 있다. 기존 감지 구간과 모의 전사로 검증했다

## 2026-12-16 00:18 KST 긴 녹음의 전사 중단과 재시도
- [공통 전사기와 앱 호출부](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0016-kst-공통-전사기와-앱-호출부)를 대조하고 [저장할 수 없는 전사 조각을 받은 경우](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-0018-kst-잘못된-전사-조각의-중단과-무음-뒤-원본-시각)에 다음 구간 처리를 중단하도록 했다. 합성 음성과 모의 전사기로 같은 녹음의 재시도와 보관함을 다시 연 뒤의 글자별 재생 위치를 확인했다

## 2026-12-16 01:23 KST 입력 끝에서 잘리거나 제외된 전사 줄
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [시각 처리 전후의 전사 줄을 대조했다](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0123-kst-입력-끝에서-잘리거나-제외된-전사-줄). 긴 녹음의 빈 구간 중 전사기가 처음부터 줄을 반환하지 않은 경우와 입력에 맞추다 줄이 모두 사라진 경우를 모의 전사로 구별했다

## 2026-12-16 02:23 KST 긴 녹음에서 디코더에 실제로 전달한 음성
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [짧아서 전사를 건너뛴 구간과 호출 뒤 빈 결과를 받은 구간](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0223-kst-긴-녹음에서-디코더에-실제로-전달한-음성)을 나눠 집계했다. 발화 감지로 줄어든 길이와 디코더에 전달한 길이 차이를 구분하고, 모의 전사와 합성 입력으로 계산을 확인했다

## 2026-12-16 03:17 KST 짧은 대답이 디코더까지 전달됐는지 발화별로 대조
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [짧은 대답의 감지와 디코더 호출을 대조했다](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0317-kst-짧은-대답이-디코더까지-전달됐는지-발화별로-대조). 호출 기록이 남은 보고서로 같은 정답 시각에 해당하는 입력을 다시 계산한다. 기존 전사 판정과 글자 채점은 유지했다

## 2026-12-16 04:25 KST 원본과 증폭본에서 찾은 구간을 합쳐 전사하기
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에 [감지 범위를 합쳐 원본 음성을 전사하는 평가 명령](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0425-kst-원본과-증폭본에서-찾은-구간을-합쳐-전사하기)을 추가했다. 같은 대답도 녹음 안의 위치에 따라 전사기에 전달되는 길이가 달라진다. 앱의 감지 설정은 유지했다

## 2026-12-16 05:26 KST 두 번째 감지 간격에 따른 짧은 대답과 소음 비교
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [작은 소리를 키운 뒤 감지 간격만 바꿔 비교했다](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0526-kst-두-번째-감지-간격에-따른-짧은-대답과-소음-비교). 대답이 녹음에서 어디에 놓이느냐에 따른 누락은 줄었지만, 시계 소리만 있는 구간도 전사기에 더 들어갔다. 비교 명령을 연구용으로 두고 앱의 처리 방식은 유지했다

## 2026-12-16 06:20 KST 두 발화 감지 방식의 디코더 입력 대조
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [두 감지 결과를 직접 비교하는 명령](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-0620-kst-두-발화-감지-방식의-디코더-입력-대조)을 추가했다. 저장한 두 보고서로 같은 길이의 입력이 24 ms 뒤로 밀린 경우와 시계 소리만 전사기에 추가로 들어간 시각을 확인했다. 앱 설정과 전체 녹음 비교 방식은 유지했다

## 2026-12-16 10:34 KST 겹친 전사의 교정 순서와 음성 구간 평가 시험
- [녹음과 기기 안 받아쓰기 및 교정 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에서 [겹친 전사 중 원하는 줄을 골라 교정](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1034-kst-겹친-전사-중-교정할-조각-선택)할 수 있게 했다. 모의 장치에서 앞줄의 재생 기록으로 뒷줄을 확정할 수 없고, 고친 줄만 학습 대기에 들어가는 것을 확인했다
- [받아쓰기 엔진과 기기별 속도 평가 이슈 (#3)](https://github.com/guny524/seamone/issues/3)에서 [구간 평가 시험의 실패 표시](0003-2026_11_19-asr_engine_speed/issue_log.md#2026-12-16-1034-kst-음성-구간-평가-시험의-비교-결과-표시)를 고쳤다. 실제 전사문을 출력하지 않고 처음 값이 달라진 구간을 찾는다

## 2026-12-16 11:34 KST 교정 저장 중 화면을 나갔다가 다시 열기
- [녹음과 기기 안 받아쓰기 및 교정 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에서 [저장 응답보다 먼저 교정 목록을 다시 열면 편집할 줄이 사라지는 문제](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1134-kst-교정-저장-응답-전에-같은-녹음-다시-열기)를 고쳤다. 다른 녹음을 계속 편집할 수 있고 그사이 첫 녹음의 저장이 실패하면 보관함에서 확인할 수 있다. 화면 상태와 모의 저장 시험을 통과했고 실제 브라우저 조작은 확인 전이다

## 2026-12-16 12:25 KST 교정 목록을 다시 열 때 이전 재생 요청 취소
- [녹음과 기기 안 받아쓰기 및 교정 이슈 (#5)](https://github.com/guny524/seamone/issues/5)에서 [같은 줄을 다시 열면 이전 음성에 재생 명령이 가는 문제](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1225-kst-교정-화면을-나간-뒤-늦게-도착한-재생-응답)를 고쳤다. 이전 세션이 정리될 동안 새 재생을 막고 글 편집과 내보내기는 유지한다. 모의 재생과 화면 상태를 확인했고 브라우저와 실제 기기 확인이 남았다

## 2026-12-16 14:36 KST 교정 화면을 떠날 때 재생 정지
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 [기기의 응답이 올 때까지 정지를 미루던 문제](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1436-kst-재생-응답을-기다리다-교정-화면을-닫거나-다음-조각을-고른-경우)를 고쳤다. 교정 화면을 닫거나 조각을 바꾸면 즉시 이전 세션에 정지를 요청한다. 모의 장치로 명령 순서와 청취 기록을 확인했다. 실제 장치의 정지 지연은 측정하지 않았다

## 2026-12-16 15:33 KST 빠른 검수의 지연 응답과 녹음 끝의 오류 표시
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 [이전 음성의 응답이 새 검수를 막던 문제](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1533-kst-빠른-검수의-지연-응답과-녹음-끝의-오류-표시)를 고쳤다. 녹음을 끝까지 들은 직후에도 마지막 단어의 오류를 표시할 수 있다. 화면 상태와 모의 출력을 시험했고 브라우저와 실제 장치 확인이 남았다

## 2026-12-16 16:26 KST 정기 점검 수신 내역 대조
- 12월 14일 13:07부터 16일 16:07까지 시험 전송을 제외하고 예정된 정기 점검은 42회였다. Orca에서 전송을 수락한 36회 모두 해당 세션에 한 번씩 도착했다
- 14일과 15일, 16일의 13:07에는 모두 세션 위치를 찾지 못했다. 14일 16:07과 17:07에는 [터미널 교체](#2026-12-14-1909-kst-점검-신호-전송-복구)로, 15일 15:07에는 연결된 터미널을 찾지 못해 전송하지 않았다
- 16일 14:07부터 세 번 연속 수신했다. 16:07 신호 수신 뒤 터미널이 다시 바뀌어도 기존 점검 프로그램이 같은 Codex 세션의 현재 터미널을 찾았다. 놓친 회차는 다시 보내지 않았다

## 2026-12-16 16:31 KST 녹음 끝에서 오류 탐색을 취소하고 다시 여는 경우
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 [마지막 말의 오류 표시를 취소한 뒤 다시 고르는 동작](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1631-kst-녹음-끝에서-오류-탐색을-취소하고-다시-여는-경우)을 고쳤다. 마지막 오류를 저장했거나 녹음 끝으로 건너뛰었다면 그 자리에서 `Space`를 눌러도 새 후보가 생기지 않는다. 원본 음성 읽기에 실패하면 해당 스펙트로그램에 이유를 표시한다

## 2026-12-16 17:22 KST 겹친 발화에서 다음 조각으로 이동하기
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 [겹친 전사의 첫 부분을 건너뛰던 문제](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-16-1722-kst-겹친-발화에서-다음-조각으로-이동하기)를 고쳤다. 빠른 검수에서 `N`으로 둘째 발화가 끼어드는 시각부터 들을 수 있다. 짧은 두 마디가 끝나도 계속 이어지는 전사는 보조 문장에 남는다

## 2026-12-16 17:31 KST 터미널이 바뀐 뒤 정기 점검 수신 확인
- [앞선 정기 점검 수신 내역](#2026-12-16-1626-kst-정기-점검-수신-내역-대조)에 이어 17:07:01에 Orca가 새 터미널로 전송을 수락했고 같은 Codex 세션이 17:07:09에 한 번 받았다. 12월 14일부터 16일 17:07까지 예정한 43회 중 37회가 도착했다. 오늘은 15회 중 13:07 한 번을 놓쳤고 14:07부터 네 번 연속 받았다

## 2026-12-17 01:47 KST 매시 07분 점검 종료
- 사용자 지시로 01:46:27에 매시 07분 점검 프로그램이 멈췄다. 01:47에 전용 터미널을 닫고 기존 Codex 작업 탭이 남은 것을 확인했다. 새 예약은 만들지 않았다
- [직전 점검 기록](#2026-12-16-1731-kst-터미널이-바뀐-뒤-정기-점검-수신-확인) 이후 12월 17일 01:07 신호의 전송 및 수신 기록은 없다
- 종료한 예약에 적용했던 지시와 운영 방식은 다음과 같다
  - 2026-12-14 사용자 원문 “1시간 마다 cron 으로 돌게 해, 너 혼자 worker 이자 condcutor 이면 되고 검토자는 opus 5.5 xhigh 로 둬, 또 뭐 정해줘야 할게 있나?” “뭔가 사람인 내가 구조를 정해주거나 판단하거나 결정해야하는게 있어?”
    - 점검 간격은 한 시간이다. 12월 8일 사용자가 확인한 한국 시간표에 따라 매시 7분에 현재 Orca의 Seamone Codex 세션을 깨운다. 월·수·금은 00~06시와 10~17시, 화·목·토는 01~23시, 일요일은 모든 시간에 실행한다. 월·수·금 07~10시와 18시부터 다음 날 01시까지는 쉰다
    - 현재 Codex 한 명이 진행과 구현을 맡는다. 새 변경 단위의 검토만 Claude Opus 5.5 xhigh 한 명에게 맡긴다. 검토 한도가 소진되면 검토를 보류하고 별도 모델이나 유료 API로 전환하지 않는다. 검토 결과에 의존하지 않는 작업은 이어 간다
    - 별도 종료일을 두지 않고 맡은 범위를 끝내거나 사용자가 중단하면 예약을 종료한다. 작업 중이거나 기기가 꺼진 시간의 점검은 쌓아 두지 않는다. 이전 단기 예약과 별개이며 같은 작업을 중복 실행하지 않는다

## 2026-12-17 02:24 KST 오류 저장 뒤 교정 대기의 시각 표시
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 [오류를 저장한 뒤 다시 연 교정 대기와 시간축](0005-2026_11_19-record_transcribe_edit/issue_log.md#2026-12-17-0224-kst-오류-저장-뒤-교정-대기와-시간축-대조)을 대조했다. 오류와 겹친 줄만 교정 목록에 들어갔다. 1밀리초보다 짧게 겹친 오류가 닿기만 한 줄과 같은 시각으로 보이던 문제를 고쳐, 화면의 시간 범위도 텍스트 파일처럼 일곱 자리까지 쓴다
- 이 작업은 [매시 07분 점검 종료](#2026-12-17-0147-kst-매시-07분-점검-종료) 뒤 Codex 세션의 인계를 받은 Claude 세션이 했다. 02:25 KST에 조회한 [기다리던 PR 일괄 통합 (#60)](https://github.com/guny524/seamone/pull/60)은 열려 있고 충돌은 없지만 보호 검사가 하나도 시작되지 않아 병합이 막혀 있다

## 2026-12-17 02:35 KST 노트북에서 데스크톱 앱 빌드
- 사용자 원문 “일단 저거 하기 전에 내가 한 번도 이거 빌드된 걸 앱 형태로 실행해 본 적이 없거든. 이거 빌드 어떻게 하는지랑, 빌드한 거를 다운로드 폴더 하위에다 일단 갖다 놔봐”. [운영 방침](project_board.md)의 2026-11-25 지시 뒤 처음으로 노트북에서 앱 묶음을 만들었다. 앱 실행은 사용자가 한다
- 커밋하지 않은 변경을 포함한 현재 작업 사본으로 `make build CARGO_FEATURES=desktop-whisper TAURI_BUILD_ARGS="--bundles app --config app/src-tauri/tauri.whisper-macos.conf.json"`을 실행해 4.7분 만에 끝났다. `SEAMONE_BUNDLE_SILERO`로 SHA-256이 맞는 `.tmp/hf/speech-frontend/silero_vad.onnx`를 내장했다. Whisper 가중치는 넣지 않았다. C++ 헤더는 이전 검증처럼 이 명령에만 `CPLUS_INCLUDE_PATH`로 지정했다
- 결과 `seamone.app`(29 MiB, arm64, 최소 macOS 11.0, 마이크 사용 안내 포함)를 `~/Downloads/seamone-build-2026-12-17/`에 복사했다. 앱 묶음 서명이 비어 있어 사본에만 ad-hoc 서명을 붙였고 `codesign --verify --deep --strict`가 통과했다. dmg 포장과 `make check-macos-dmg`는 하지 않았다

## 2026-12-17 04:00 KST Stitch 재설계와 모델 자동 받기
- [녹음, 기기 안 받아쓰기, 수정 화면을 만든다 (#5)](https://github.com/guny524/seamone/issues/5)에서 사용자 지시로 새 [Stitch 프로젝트](https://stitch.google.com/projects/4876078103274531055)를 만들어 화면 흐름을 다시 짜고, 데스크톱 앱이 공식 Whisper small을 직접 받게 했다. 검증과 남은 일은 [이슈 log](0005-2026_11_19-record_transcribe_edit/issue_log.md)와 [이슈 board 7-9절](0005-2026_11_19-record_transcribe_edit/issue_board.md)에 있다
- 사용자가 요청해 만든 `~/Downloads/seamone-build-2026-12-17/`의 앱 묶음과 Aside가 받은 Stitch 압축 파일은 사용자 지시("다운로드 폴더에 만들어 놓은 거 이제 지워")로 휴지통에 옮겼다

## 2026-12-17 12:32 KST 메인(Claude Opus 5.5) 제품 컨셉을 한국어 받아쓰기 키보드로 바꿨다
- 사용자가 Pi 세션의 Typeless 분석을 확인하라고 하고, 컨셉을 "한국어 특화 받아쓰기, 입력창에 쳐 주는 형태, 라벨링"으로 정했다(PD20). 사용자 원문은 [받아쓰기 키보드 초기 구상](none-2026_12_17-personal_voice_keyboard/issue_board.md#1-사용자-지시-원문)에서 확인한다
- Pi 분석을 원본과 대조했다. 대부분 맞았고, 도우미 수(5개)와 마이그레이션 14개는 틀리거나 확인되지 않았다. 분석의 "아무 앱에 글 넣기는 옮기지 않는다"는 새 컨셉과 반대다(컨셉 초안 6절)
- 사용자가 "DB가 왜 필요해? 로컬에 사람들이 쓰는 앱에다가 DB를 박겠다고?"라고 물었다. 앱의 DB는 서버가 아니라 앱 폴더 안의 SQLite 파일 `seamone.sqlite3` 하나이고, SQLite는 앱 안에 같이 들어간다(`crates/seamone-runtime/Cargo.toml`의 `rusqlite` `bundled`). Typeless도 `better-sqlite3`와 `libsql`로 기록을 로컬 SQLite에 둔다. 저장 방식은 바꾸지 않았다
- 사용자는 구현 방법을 묻지 말고 메인이 초안을 그림으로 설명하라고 했다(project_board 2절)

## 2026-12-17 13:14 KST 메인(Claude Opus 5.5) 컨셉을 언어 무관으로 넓히고 이슈를 시작했다
- 사용자가 언어를 한국어로 묶지 않게 했다(PD21), PD20 에 "PD21 로 바뀜" 을 달았다
- 2절에서 옮긴 줄(PD21 로 바뀜): "2026-12-17 제품 컨셉(PD20) \"그냥 언어별 STT(우리는 지금 한국어를 쓰니까 한국어 특화겠지), 언어별 STT에 특화하는 그런 앱으로 가자. 타임리스처럼 대신 키보드 입력창에다 쳐주는 형태인데, 이제 라벨링까지 붙어 있는 쪽으로 컨셉을 잡았으면 좋겠어\""
- 사용자가 "그래 허락해 줄게 ... 알아서 해" 로 진행을 맡겼다(3절 첫 줄), 초안 폴더 `_draft_2026_12_17-korean_voice_keyboard` 를 `none-2026_12_17-personal_voice_keyboard` 로 옮겼다(추적되지 않은 파일이라 `mv`), 앞 log 의 초안 링크는 이 폴더를 가리킨다
- 사용자가 "다 쓴 거야? 다 쓴 거면 지우고" 라고 해 `/Users/min-jo/Downloads/stitch_seamone_2026_12 (1).zip`(2026-12 재설계 Stitch 화면 12개의 내보내기, 53,477 바이트)을 휴지통으로 옮겼다, 근거: 내용은 `.tmp/stitch-2026-12-17/` 에 풀어 앱에 반영했고(#5 board 7-9절), 원본은 Stitch 프로젝트에 남아 있고, 레포 기록이 그 zip 경로를 가리키지 않는다
- 남긴 것: `.tmp/stitch-2026-12-17/`(3.0 MB, 재설계 화면의 HTML 과 그림), 지울 조건은 받아쓰기 키보드 이슈 7-1 의 새 시안을 그린 뒤
- Claude conductor hook 등록을 읽기 전용 옛 세션 `439670f3-5fd7-41ca-af7f-55aad6c46908` 에서 이 세션 `e80cb49e-da20-4e6f-9e81-f4d4f129436c` 으로 넘겼다

## 2026-12-17 13:35 메인(Claude Opus 5.5) 옛 Stitch 내려받기 폴더 지움
- `.tmp/stitch-2026-12-17/`(3.0 MB, 2026-12 재설계 시안의 내려받기 사본)을 휴지통에 옮겼다, 지울 조건(받아쓰기 키보드 이슈의 새 시안 완성)이 충족됐다, 새 시안은 `project_manage/none-2026_12_17-personal_voice_keyboard/issue_board.md` 11절

## 2026-12-17 14:25 메인(Claude Opus 5.5) 받아쓰기 키보드 이슈 7-2 언어 구조 끝
- 녹음마다 언어를 적고, "자동" 이면 Whisper 가 첫 말소리로 언어를 한 번 감지한다, 학습 자격은 언어가 있는 녹음만 받는다, 실제 Whisper small 로 한국어 공개 발화가 `ko`, 영어 jfk.wav 가 `en` 으로 감지됐다, 자세한 결과는 [이슈 board 7-2](none-2026_12_17-personal_voice_keyboard/issue_board.md)
- 보호 목록 3줄은 기준 브랜치 대조가 사람 확인 전까지 거절한다, 6-2절에 올렸다
- 실제 모델 시험용으로 `.tmp/research/training-fixture/`(공개 FLEURS 발화 하나)와 `model_eval/.venv` 가 생겼다, 이 이슈의 실제 모델 시험이 끝나면 지운다

## 2026-12-17 15:27 메인(Claude Opus 5.5) 받아쓰기 키보드 이슈 7-2-1 첫 실행 언어 단계 끝
- 언어를 고르지 않은 보관함은 첫 실행에서 OS 언어를 골라 둔 언어 단계를 보이고, 설정에서 언제든 바꾼다, 언어는 Whisper small 이 받는 99개에서만 고른다(이슈 D9), 자세한 결과는 [이슈 board 7-2-1](none-2026_12_17-personal_voice_keyboard/issue_board.md)
- 보호 목록 3줄을 6-2절에서 6-1절로 옮겼다, 사용자가 보호 목록 판단을 맡겼기 때문이다

## 2026-12-17 15:46 메인(Claude Opus 5.5) 제품 컨셉 3, 받아쓴 글을 기기 안 LLM 이 정리해 넣는다
- 사용자가 컨셉을 "받아쓴 글을 바로 넣지 않고 LLM 이 정리해서 넣는다, 번역과 입력기 안 요청은 하지 않는다, FL 이 들어간다" 로 바꿨다, PD22 와 이슈 D11 에 적었다
- FL 로 키울 대상은 사용자에게 물었다(6-2절)

## 2026-12-17 15:59 메인(Claude Opus 5.5) 디스크 정리 요청에 따라 옛 빌드 폴더 지움
- 같은 맥의 hub bot(Orca 메시지 `msg_3d8d7f7ed64f`)이 "디스크 여유 5GB, seamone target 18GB" 를 알려 왔다
- `.tmp/20261217-claude/target`(13GB)을 지웠다, 근거: 녹음 받아쓰기 수정 화면 이슈(#5)가 `CARGO_TARGET_DIR` 로 쓰던 빌드 산출물이고 10:02 뒤로 쓰는 프로세스가 없었다(`lsof`), 다시 만들 수 있다, 같은 폴더의 로그는 #5 log 가 가리켜 남겼다
- 여유가 5.3GB 에서 17GB 가 됐다, 지금 시험이 쓰는 `target/`(18GB)은 시험이 끝난 뒤 incremental 캐시만 지우기로 hub bot 에 회신했다(`msg_5f2776ad67f6`)
- Cargo.lock 의 tauri 2.12.7 -> 2.13.1 은 이번 단축키 plugin 이 아니라 앞서 더한 `tauri-plugin-http` 2.10.0 이 tauri 2.13 을 요구해서 생긴 것이다(그 crate 의 Cargo.toml), 오늘 04시부터 빌드 로그가 2.13.1 이다

## 2026-12-17 15:59 메인(Claude Opus 5.5) 받아쓰기 키보드 이슈 7-3 끝
- Option+Space 로 한 번 눌러 켜고 다시 눌러 끝내거나 누른 채 말하고 떼면 받아쓰고, 화면 아래 상태 막대 창이 듣는 중, 받아쓰는 중, 받아쓴 글을 보인다, 자세한 결과는 [이슈 board 7-3](none-2026_12_17-personal_voice_keyboard/issue_board.md)
- 실제 단축키와 창은 앱을 띄워야 해 사람 시험으로 남겼다(7절)
- 디스크 2차 정리: `target` 의 incremental 캐시 5GB 를 지웠다, 여유 20GB, hub bot 에 회신했다(`msg_6c8f9c12f038`)

## 2026-12-17 16:26 메인(Claude Opus 5.5) 받아쓰기 키보드 Stitch 내려받기 zip 지움
- 사용자가 "다 쓴 거면 지워줘" 라고 해 `/Users/min-jo/Downloads/stitch_seamone.zip`(38,061 바이트, 13:37 내려받음, sha256 `4509b74f…`)을 휴지통으로 옮겼다
- 근거: 받아쓰기 키보드 Stitch 시안 11개와 디자인 규칙 파일의 내보내기다, 13:38 에 `.tmp/stitch-voice-keyboard/export/stitch_seamone/` 으로 풀었고 zip 의 24개 항목이 그 사본과 바이트까지 같다(`diff -r`, 사본에는 화면 그림 `screen.png` 만 더 있다), 원본은 Stitch 프로젝트에 남아 있고, 레포 기록은 zip 이 아니라 그 사본을 가리킨다(받아쓰기 키보드 이슈 board 11절, 7-6 뒤 지운다)

## 2026-12-17 17:15 메인(Claude Opus 5.5) FL 대상 답 받음
- 사용자가 받아쓰기 모델과 정리 LLM 을 둘 다 FL 로 키우고 폰 계층 증류도 FL 로 할 수 있으면 하라고 했다, PD23 에 적고 6-2절의 질문을 지웠다, 5-4절의 학습 엔진, FL 서버, 증류 후보에 붙였다
- 따라서 정리 LLM 의 실행 방식은 기기 안 학습이 되는 쪽에서 고른다(받아쓰기 키보드 이슈 7-3-2)

## 2026-12-17 17:49 메인(Claude Opus 5.5) 모델 일 멈춤
- 사용자 지시 "아, 잠깐만. 너 모델 관련된 거는 너가 건들지 마.", 받아쓰기 키보드 이슈 log 같은 시각에 멈춘 자리와 남은 파일을 적었다

## 2026-12-17 17:51 메인(Claude Opus 5.5) 모델링 인수 메시지에 답함
- Codex Astra 세션(터미널 term_175c683a…)이 보낸 메시지(msg_36951db8550b): 사용자가 모델링은 Codex Astra, 앱 코드 구조와 아키텍처, 모듈 경계, 런타임 연결, UI·빌드·CI 는 Claude 로 나눴다, 모델링 파일과 결과는 그대로 두라, 역할과 인수 기록은 그쪽이 project_manage 에 쓴다
- 역할을 확인하고 모델링 관련 파일, 마지막 검증 결과, 미완료 일, 실행 중인 일 없음을 답했다(msg_222338b0267c), 파일은 지우거나 고치지 않았다
- 받아쓰기 키보드 이슈 board 7-3-2 시험 기준의 문장 수를 바로잡았다(명령과 질문 14개, 정리 문장 17개)
- `crates/seamone-core/src/cleanup.rs`(정리본 검사)는 런타임 대체 경계라 이 세션 쪽으로 보고 기준값은 Codex 와 맞춘다고 답했다, 이 파일을 더한 뒤 `make test`, `make lint`, `make check-architecture` 는 아직 돌리지 않았다

## 2026-12-17 17:53 Codex Astra 모델링 인수
- [프로젝트 운영 방침](project_board.md#3-운영-방침)에 사용자가 정한 담당 범위를 반영했다. Claude의 인계 답변을 원본 기록과 대조하고 [받아쓰기 키보드의 정리 모델 비교](none-2026_12_17-personal_voice_keyboard/issue_board.md#7-할-일과-검증)를 이어 받았다
- 종전 지시 원문(2026-12-04) “seamone 도 pi 로 sonnet max 사용해서 worker 띄우자”. 당시 작업자 설정은 Pi의 `claude-api-credit/claude-sonnet-5-5`, `thinking max`였다. 이후 12월 17일 새벽에는 Claude 한 세션에 기존 작업 전체를 인계했다. 지금은 두 세션의 역할을 구분한다

## 2026-12-17 18:31 Codex Astra 받아쓰기 정리 모델 비교 완료
- [받아쓰기 키보드의 정리 모델 비교와 기기 안 학습 검증](none-2026_12_17-personal_voice_keyboard/issue_log.md#2026-12-17-1831-codex-astra-정리-모델-비교와-기기-안-학습-검증)을 마쳤다. 후보 다섯 개 모두 채택을 보류했다. 모델이 없을 때 원문을 쓰는 앱 연결과 모델 품질 후속 검증을 구분했다

## 2026-12-17 19:19 Codex Astra 받아쓰기 정리 후속 시험
- [받아쓰기 삭제 후보 검증](none-2026_12_17-personal_voice_keyboard/issue_log.md#2026-12-17-1919-codex-astra-받아쓰기-삭제-후보-검증)에서 자유 생성과 선택 방식 모두 원문 보존에 한계가 있었다. 제품 기본 모델은 보류하고 사람이 확인한 별도 문장의 검증을 남겼다

## 2026-12-17 20:18 Codex Astra 서버 학습과 검수 자료
- [공개 음성으로 진행한 학습과 검수](none-2026_12_17-personal_voice_keyboard/issue_log.md#2026-12-17-2018-codex-astra-서버-학습과-음성-검수)를 마쳤다. 세 후보 모두 원본보다 총 오류가 줄지 않아 보류했다. 실제 한국어 음성과 사용자가 원하는 정리문을 함께 확인하는 검증이 남았다

## 2026-12-17 21:25 앱 워커 교체
- 사용자가 Claude 사용을 중단하고 앱 작업을 Codex Astra persistent 워커에게 넘기도록 지시했다. 기존 Claude 세션 `e80cb49e-da20-4e6f-9e81-f4d4f129436c`의 탭만 닫고 작업 사본과 대화 기록을 보존했다. 현재 역할과 세션은 [프로젝트 운영 방침](project_board.md#3-운영-방침)과 [진행 중인 이슈](project_board.md#4-이슈)에 적었다
- 첫 실행 시안 07~11의 네 단계를 연결하던 시점에 교체했다. 공용 단축키 모듈과 새 첫 실행 화면이 작업 사본에 있고 앱 진입점은 기존 언어 선택 화면을 참조했다. 새 워커에게 이전 대화를 읽고 진단과 화면 연결부터 확인하도록 전달했다
- 교체 전 역할을 지정한 사용자 원문
  - “그래서 쟤한테는 모델 작업을 안 맡기고, 모델링 관련된 건 너한테 맡기고 클로드는 코드 관련된 구조랑 아키텍처 이런 걸 맡길 생각이거든.”
- 2026-12-17 Claude에 내린 지시 “아, 잠깐만. 너 모델 관련된 거는 너가 건들지 마.”

## 2026-12-17 21:28 인수와 Claude 종료 재확인
- 21:27:35에 새 앱 워커가 이전 세션의 맥락과 첫 실행 화면 연결 작업을 인수했다고 기록했다. 첫 검증은 UI 상태 컴파일 진단과 단계 저장·재시작, 권한 거부 동작이다
- 21:24에 닫은 Claude 세션이 21:27:26에 다른 탭에서 같은 세션 ID로 재개된 것을 확인했다. 21:28에 그 탭도 닫고 대상 프로세스와 부모 프로세스가 종료됐으며 Orca의 Seamone 탭 구성과 agent 목록 양쪽에 Codex 두 세션만 있는지 확인했다. 재개한 주체는 확인하지 못했다

## 2026-12-17 21:36 앱 검토 담당
- 21:30에 Astra 워커에게 이전 Claude의 Orca 세션과 Claude 세션 ID를 함께 보냈다. 21:33에 워커가 conversation-rag 전사본과 원본을 최종 종료까지 대조했다. 마지막 첫 실행 화면과 언어 선택 코드가 작업 사본에 남았고, 재개 뒤 새 지시나 코드 변경, 시험 결과는 없었다
- 사용자가 앱 검토를 Opus 한 명에게 맡겼다. 기존 구현 세션은 닫힌 채로 두고 별도 검토 세션 `caed59df-b6a3-44c1-a915-e82c1573e304`을 Claude Opus 5.5, xhigh로 열었다. 파일 읽기와 검색만 허용했다. [받아쓰기 키보드 검토 기록](none-2026_12_17-personal_voice_keyboard/issue_log.md)에 범위와 판정을 남긴다

## 2026-12-21 00:21 앱 구현과 검토 탭 종료
- 사용자가 “그러면 쟤네는 지금 떠 있으니까 이제 정리를 해줘.”라고 요청했다. 00:21 KST에 완료된 Astra 앱 워커와 Opus 검토자 탭을 닫았다. 두 프로세스가 종료됐고 Orca의 Seamone 터미널과 agent 목록에 conductor만 남았다. 기존 Git 스테이징과 작업 사본, 세션 기록은 유지했다
- Astra 앱 워커 `01a283f7-18ee-7cb0-8b3b-a6a32981b395`의 마지막 답은 12월 17일 23:53:04 KST다. [받아쓰기 키보드 작업 항목](project_board.md#4-이슈)에 재개 명령을, [앱 구현 인수 기록](none-2026_12_17-personal_voice_keyboard/issue_log.md#2026-12-21-0021-앱-구현-인수)에 시험 결과와 남은 검증을 적었다
- Opus의 읽기 전용 앱 검토는 12월 17일 21:46:24 KST에 끝났다. 같은 검토를 이어 열 때는 API 인증 환경 변수를 설정하지 않은 구독 환경에서 `CLAUDE_CODE_DISABLE_ADVISOR_TOOL=1 claude --resume caed59df-b6a3-44c1-a915-e82c1573e304 --model claude-opus-5-5 --effort xhigh --restricted --permission-mode auto --strict-mcp-config --disable-slash-commands --tools "Read,Glob,Grep" --disallowedTools "Edit,Write,NotebookEdit,Agent,Task,Bash,PowerShell,WebFetch,WebSearch"`를 쓴다

## 2026-12-21 23:42 사용자 지시와 작업 순서 변경
- 소규모 시험 결과를 후보 제외 사유로 삼지 않기로 했다. [후보 유지와 다음 작업 결정](project_decision.md#pd24-소규모-시험-후보를-유지하고-기기-학습과-서버-집계를-먼저-구현한다)에 따라 후보 작업이던 기기 학습과 서버 집계를 [다음 실행의 첫 작업](none-2026_12_21-device_training_fl/issue_board.md#7-할-일과-검증)으로 옮겼다
- [시작점과 시험 기록 대조](none-2026_12_21-device_training_fl/issue_log.md)를 남겼다. 앱과 서버 실행, 학습, 원격 반영과 예약 변경은 하지 않았다

## 2026-12-21 23:54 기기 학습 야간 작업
- 사용자가 정한 [담당과 시간](project_board.md#3-운영-방침)에 따라 [기기 학습과 서버 집계 구현](none-2026_12_21-device_training_fl/issue_log.md)을 별도 브랜치에서 시작했다

## 2026-12-22 00:21 기기 학습 첫 검증
- [한국어 음성으로 확인한 자동 학습과 저장, Gemini Neon 검토 후 수정](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0021-데스크톱에서-한국어-한-구간을-자동-학습)을 기록했다. 다음 단계는 전송 전에 취소된 학습 결과를 제외하는 것이다

## 2026-12-22 00:51 기기 학습 결과의 재확인
- [검수 취소와 재시도 시험](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0051-검수-취소와-재시도)에서 Gemini Neon 검토로 찾은 문제 네 건을 재현하고 고쳤다. 실제 전송 시험은 남았다

## 2026-12-22 01:51 정리문 학습 입력 분리
- [원문 전체와 정리문의 검증](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0151-원문-전체와-정리문의-검증)을 야간 브랜치에서 확인했다. 다음은 기기와 서버의 라운드 확인과 중복 방지다

## 2026-12-22 02:51 기기와 서버의 라운드 검사
- [라운드 검사와 중복 접수 방지](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0251-라운드-검사와-중복-접수-방지)를 기기와 서버에서 각각 확인했다. 서버가 마감한 뒤 시계가 되돌아가도 재접수하지 않는다. 통신과 보안 집계는 아직 연결하지 않았다

## 2026-12-22 03:51 및 04:51 기기 계산과 노이즈 시험
- [기기 계산 위치 확인](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0351-기기-계산-위치와-자료-확인)에 이어 [기기별 변경량 제한과 노이즈](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0451-기기별-변경량-제한과-노이즈)를 시험했다. 공개 자료로 재시도와 검수 취소를 확인했다. 이 수치로 차등 개인정보 보호나 인식 품질을 판정하지 않는다

## 2026-12-22 05:51 공개 자료의 보안 집계
- [별도 프로세스의 보안 집계 시험](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0551-별도-프로세스의-보안-집계)에서 세 입력의 평균을 확인했다. 기기 하나가 중단되면 결과를 내지 않았다. 사용자 기기 전송 기능은 켜지 않았다

## 2026-12-22 06:51 보안 집계 서버의 중복 접수 확인
- [참가 번호 인증과 응답 유실 뒤 재전송](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0651-참가-번호-인증과-응답-유실-뒤-재전송)을 공개 한국어 학습 결과로 확인했다. 서버가 저장 직후 응답을 보내지 못해 기기가 다시 보낸 값도 평균에 한 번만 들어갔다. 사용자 기기의 전송은 켜지 않았다

## 2026-12-22 07:51 공개 자료 전송 전 검수 확인
- [전송 직전 검수와 원본 재확인](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0751-전송-직전-검수와-원본-재확인)에서 원본이 바뀐 기기는 변경분을 보내지 않았다. 접수 뒤 검수를 취소하면 기존 한 건은 남고 재전송과 집계가 중단됐다. 시험은 한 컴퓨터에서 별도 프로세스로 실행했다

## 2026-12-22 08:51 기기 자동 학습과 보안 집계 인계
- [야간 작업 브랜치 확인과 인계](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0851-야간-작업-브랜치-확인과-인계)에서 작업 브랜치의 커밋 11개와 기준 브랜치가 그대로인 것을 원격에서 확인했다. 검수한 공개 음성의 CPU 학습과 한 컴퓨터에서의 보안 집계까지 시험했다. 다음 작업은 기기 프로세스 재시작 뒤 중복 전송을 막는 것이다

## 2026-12-22 09:00 기기 학습 야간 점검 종료
- [야간 예약 종료](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0900-야간-예약-종료)를 확인했다. 야간 작업은 별도 브랜치에 있으며 이슈는 진행 중이다

## 2026-12-22 10:25 세션 인계와 평가 방식 확정
- 사용자가 [세션 인계와 두 평가](none-2026_12_21-device_training_fl/issue_board.md#1-사용자-지시-원문)를 요청했다. [개별 평가와 보안 집계 후 평가](project_decision.md#pd25-개별-평가와-보안-집계-후-평가를-모두-한다)를 모두 하는 것으로 확정해 야간에 남긴 평가 단위 질문을 닫았다. [보드의 재개 순서](project_board.md#5-1-지금-진행하는-이슈와-고른-이유)와 [품질 시험 목록](none-2026_12_21-device_training_fl/issue_board.md#7-할-일과-검증)을 갱신했다
- 본체는 로컬 앱 변경이 남은 `develop`이고, 별도 작업 사본은 원격과 일치하는 학습 브랜치다. [두 작업 사본의 위치와 기준 커밋](project_board.md#none-기기-학습과-서버-집계)을 확인했다. 원격 학습 브랜치만 받아서는 로컬 키보드 변경과 이 인계 문서를 볼 수 없다
- 기준 브랜치 작업 사본에서 `git diff --name-only HEAD`와 `git diff --name-only HEAD..guny524/device-training-fl`을 대조했다. 추적 중인 파일 18개가 겹쳤다. 이 중 runtime 초기화와 검수 저장, Whisper 처리, 첫 실행 안내, 의존성 검사와 CI 설정을 합칠 때 양쪽 변경 의도를 확인한다. 추적하지 않은 파일은 `git status --short --untracked-files=all`로 따로 확인한다
- 운영 중인 야간 예약은 없다. 이번 인계에서는 문서만 고쳤다. 앱 실행, 학습, 모델 교체, GitHub 게시와 브랜치 병합은 하지 않았다

## 2026-12-22 10:37 야간 학습 작업 사본 정리
- 야간 예약이 끝난 뒤 [전송 직전 검수 확인 커밋](https://github.com/guny524/seamone/commit/6e8fe8e1e3361cf0acd60cf7da2c76b614aea20a)이 원격과 로컬에서 같고, 임시 작업 사본에 변경 내역이나 추적 밖 파일, 열린 탭이 없음을 확인했다
- Orca에서 약 4.7 MiB의 보조 worktree를 제거하고 로컬 `guny524/device-training-fl` 브랜치를 지웠다. Git과 Orca 모두 본체 `develop` 하나만 표시한다. [기기 학습과 서버 집계 재개 위치](project_board.md#none-기기-학습과-서버-집계)에 원격 브랜치와 재개 방법을 남겼다

## 2026-12-22 10:53 세션 종료 시점의 진행 보고 근거
12월 22일 오전에는 앱과 학습 코드를 각각 어디까지 검증했는지 대조했다. 로컬 `develop`에는 미커밋 앱 변경과 인계 문서가 있고, 원격 [기기 학습 브랜치의 마지막 변경](https://github.com/guny524/seamone/commit/6e8fe8e1e3361cf0acd60cf7da2c76b614aea20a)은 [기준 커밋](https://github.com/guny524/seamone/commit/18ce70f8c420c5293e5042eede49b6b088709af9)보다 11개 커밋 앞선다. 두 작업에서 수정한 파일 18개가 겹친다. 실제 충돌 여부는 병합 전에 [양쪽 변경을 대조](project_board.md#5-2-merge-순서와-얽힘)해야 한다.

### 1. 사용자가 할 수 있는 일과 남은 시험
- [데스크톱 받아쓰기 구현과 시험](none-2026_12_17-personal_voice_keyboard/issue_log.md#2026-12-21-0021-앱-구현-인수)에서 단축키로 녹음을 마치면 전사하고, 입력 대상이 바뀌면 자동 입력을 멈추며, 보관함에서 음성을 다시 듣고 원문과 정리본을 확인할 수 있다. 현재 앱은 인식 원문을 사용한다. 가짜 IPC로 화면 시나리오 74개를 통과했다. 보호 목록 대조에서 차이가 남았고 [별도 macOS 기기 시험](none-2026_12_17-personal_voice_keyboard/issue_board.md#10-4-사람-시험)과 실제 정리 모델 연결이 필요하다
- [휴대폰 전사 확인과 데스크톱 전달](0040-2026_12_02-phone_playback_lan_handoff/issue_board.md#7-할-일과-검증)은 데스크톱 수신 중 취소를 처리했다. 휴대폰 쪽 읽기 전용 API 검토, 기기 검색과 수락, 실제 송수신 시험이 남았다. 교정은 데스크톱에서 한다

### 2. 성능 수치와 계산 검증을 구분하는 기준
- [서버에서 학습한 Whisper small의 한국어 검증](../model_eval/results/2026_12_17_server_pilot.md#1-한국어-받아쓰기)은 같은 녹음 16개, 정답 518자에서 원본 글자 오류율 10.23%, 파일 순으로 고른 학습 자료 10.81%, 화자를 분산한 학습 자료 10.42%였다. 작은 표본에서 개선을 확인하지 못했다. [기존 후보와 학습 설정](none-2026_12_21-device_training_fl/issue_board.md#4-3-재평가-후보)은 모두 다음 비교에 남겼다
- [정리 모델의 합성 70문장 시험](../model_eval/results/2026_12_17_cleanup_edits.md)은 질문에 없던 시각을 만들어 넣는 오류를 찾았다. 실제 사용자 음성의 정리 품질은 아직 모른다. [공개·합성 음성 검수 화면](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-1025-사용자-답변과-다음-세션-인계)은 연습용으로 쓰고 독립 평가 자료에서 제외한다
- [기기 학습과 보안 집계 시험](none-2026_12_21-device_training_fl/issue_log.md#2026-12-22-0751-전송-직전-검수와-원본-재확인)은 모의 재생으로 확인한 공개 한국어 한 구간으로 출력 어댑터를 CPU에서 한 번 학습했다. 이 결과에 서로 다른 노이즈를 더한 세 입력의 평균이 기준 계산과 207,460개 계수 모두에서 일치했다. 실제 기기 세 대의 독립 학습, 앱의 네트워크 전송, 개인정보 보호 수준과 인식률 개선은 측정하지 않았다

### 3. 다음 보고에 추가할 증거
- [기기 재시작 시험](none-2026_12_21-device_training_fl/issue_board.md#9-1-재시작-시험을-시작할-위치)에서 서버 접수 직후 응답이 유실됐을 때 같은 요청을 다시 보낸 횟수와 실제 집계에 반영된 횟수를 구분한다
- [개별 평가와 보안 집계 후 평가를 모두 하기로 한 결정](project_decision.md#pd25-개별-평가와-보안-집계-후-평가를-모두-한다)은 야간 기록의 평가 단위 질문에 대한 최종 답이다. 각 평가에서 같은 자료로 기준 모델과 후보를 비교하고, 개별 제외 사유와 집계 후 배포 여부를 따로 기록한다. [개별 평가 위치와 품질 기준](none-2026_12_21-device_training_fl/issue_board.md#3-7-확인-필요)은 아직 정하지 않았다

## 2026-12-22 11:17 임시 폴더 정리와 검증 자료 보존
- 사용자가 임시 폴더를 비워도 다음 작업에 필요한 내용이 남도록 요청했다. [다음 세션의 시작 위치](project_board.md#다음-세션에서-먼저-읽을-내용)에서 이슈별 보관 자료를 찾는다. 이전 로그의 임시 경로는 당시 실행 위치다
- [발화별 전사](_done_0002-2026_11_19-start_model_cer/irreplaceable_evidence/hyp/)와 [모의실험 결과](0004-2026_11_19-unlabeled_fl_sim/irreplaceable_evidence/)를 구분했다. [한국어 재채점](0003-2026_11_19-asr_engine_speed/issue_board.md#10-5-자원)에 쓴 파일 10개의 해시가 일치했다. 네 모델의 공통 64건과 모의실험의 공통 40건에서 글자 오류 수를 다시 계산해 기존 결과와 대조했다
- [검수용 음성 11개와 시안 27개](none-2026_12_17-personal_voice_keyboard/issue_board.md#10-5-자원)를 포함한 원본 197개를 SHA-256으로 대조했다. 실험용 코드 두 묶음은 패치로, 시험 기록 33개는 로컬 경로와 터미널 색상 표시를 정리해 보관했다. 패치의 역적용 검사를 원본이 있을 때 통과했고, 정리한 뒤에는 적용 사전 검사를 통과했다
- [공개 자료 학습과 보안 집계 시험](none-2026_12_21-device_training_fl/issue_board.md#10-5-자원)의 모델과 실행 사본, Typeless 분석 사본, 중복 내보내기와 종료한 작업의 캐시를 정리했다. 본체와 이슈 네 곳의 임시 폴더 점유량은 약 867.3 MiB에서 4.5 MiB로 줄었다. 보존 자료 약 9.1 MiB를 뺀 순감소량은 약 853.8 MiB다
- [로컬 모델 구조 검사](0015-2026_11_27-pstack_structure_checks/issue_log.md#2026-11-27-2118-opencode와-pi로-현재-develop의-구조-검사-확인)의 [세 모델 최종 변경 비교](0015-2026_11_27-pstack_structure_checks/irreplaceable_evidence/local-models-20261127/)는 이슈 폴더에 있다. 당시 격리한 Pi와 OpenCode의 실제 세션 원본은 `.tmp/pstack-workers.JBo0ok/pi-state/sessions/`와 `.tmp/pstack-workers.JBo0ok/opencode-state/data/opencode/`에 있다. 원본 보존 규칙에 따라 손대지 않고 정리 전후 파일 해시를 대조했다. 이 경로는 일괄 삭제에서 제외한다


## 2026-12-31 08:50 밤샘 자율 실행 마감 보고
- 실행 기간: 2026-12-30 22:10 KST ~ 2026-12-31 09:00 KST (종료 시각 기준 마감)
- 역할과 모델: 컨덕터 Gemini 4 Neon (Medium), 워커 Claude Opus 5.6 Extra High (8개 작업 묶음 W1~W8), 설계 조언 및 독립 검토 Codex Astra 6.3 Extra High. Gemini 한도 여유(주간 49%, 5시간 68%)로 컨덕터 교체는 필요하지 않았다.
- 확정 결정 반영: [PD26](project_decision.md#pd26-사람이-확인하지-않은-새-함수항목-추가를-ci에서-차단하는-보호-목록base-ref-스냅샷-대조-검사를-제거한다)(스냅샷 차단 검사 제거), [PD27](project_decision.md#pd27-개인-github-저장소의-pr은-기본-draft로-만들고-github-actions-ci는-develop-merge-후push-on-develop에만-실행한다)(PR 기본 Draft, CI는 `push` on `develop`/`main`에서만 실행).

### 1. `develop`에 병합하고 검증한 것
1. **W1 + W8 (`guny524/w1-guards-layout`, `bb9ef43`)**: PD26(스냅샷 차단 스크립트·JSON·워크플로 제거, 행동·구조 경계 유지), PD27(CI/build 트리거 `develop`/`main` push 전용화), `#15`(제품 `run()`의 `register_commands` 호출 검사), `#39`/`#41`(`desktop/`, `phone/`, `client/`, `server/`, `crates/seamone-fl-contract/` 분리와 Cargo 경계 검사). Astra 1차 검토 8건 모두 W8에서 수정 완료. Astra 2차 검토에서 1차 8건 해결 확인, 파이썬 정적 검사기에 대한 추가 변이 6건(`if !cfg!(test) { return; }`, `#[cfg(test)]` catalog, `admit(&current, &current)`, `WHERE revision > 2`, `r#fetch_max`, `extern {`)은 후속 강화 항목으로 남겼다.
2. **W2 + W5 (`guny524/w2-eval-fl-4`, `6669e33`)**: PD18(`research/` -> `model_eval/` 이동, `research/20261206_gpt_deep_research_target_speaker_extraction.md` 보존) 및 `#4` 무라벨 FL 모의실험 이식, `FL_TEACHER` 연결, 평가 사전 검증과 덮어쓰기 방지. Astra 1차 검토 4건 W5에서 수정 완료, 2차 검토 4/4 해결 확인(`make -C model_eval test` 901개 통과).
3. **통합 `develop` 직접 검증**: `.github/workflows/ci.yml`, `scripts/lint_exceptions.json`, `scripts/check_lint_exceptions.py`(git rename 추적 추가), `README.md`의 `model_eval/` 경로와 `ADAPTERS` 설명을 맞춘 뒤 `make check-architecture LINT_BASE_REF=origin/develop`(6개 정책 검사 + 167개 Python 시험), `make check-domain`(`wasm32v1-none`), `make -C model_eval lint`(삭제 검사 19개 + ruff check/format) 모두 exit 0 확인.

### 2. 원격 브랜치에 커밋·push하고 `develop` 미병합으로 남긴 것
1. **`origin/guny524/local-keyboard-20261230` (`4fc0320`)**: 밤샘 시작 시점의 기존 로컬 미커밋 변경 209개 파일 보존.
2. **`origin/guny524/w3-device-training-fl` (`c3708d6`)**: `device-training-fl` 7-5-4(재시작 안전 outbox), 7-5-5(기기별 평가), 7-6(LoRA 가중치 평균 검증), 7-7(서버 보안 집계 후 평가·설치·롤백) 구현 및 W6 수정. Astra 2차 검토에서 4/8 해결 확인, 4건 엣지 케이스(2-2 `MaskedRound::resume` 빈 roster, 2-5 `seal` 전 `.sample` 유실, 2-6 동시 `judge()` 경합, 2-8 `Withheld::repairable()` 마진과 학습 기준 `adapter_version` 저장) 잔여.
3. **`origin/guny524/w4-keyboard-review` (`58cf54e`)**: 정리기 폴백 강화, `#5` 화자별 오류 표시와 `schema-v7.sql`, `#3` VAD/언어 감지 시험 추가(브라우저 76개 시나리오, Rust 400+ 시험 통과). Astra 1차 검토에서 사보타주와 재생 증거 우회 없음 확인, 결함 5건(2-4 화자별 다중 저장 부분 실패, 2-5 기존 공통 오류와 화자별 표시 겹침, 2-6 동일 화자 다중 줄 오류 막대 위치, 2-7 Silero 없는 무음 언어 감지, 2-8 정리기 시간 초과 시험 경합)과 후속 2건(실제 정리기·화자 식별 연결) 확인.
4. **`origin/guny524/w7-mobile-handoff-40` (`6e5965e`)**: `#40` 휴대폰 읽기 전용 전송 스트림(`LibraryService::handoff_bundle`), UDP 발견, TLS 1.3 6자리 번호 확인, 데스크톱 수락·임시파일 검증 저장, 휴대폰/데스크톱 UI(브라우저 27개 시나리오, 휴대폰 모의 구성 통과). Astra 독립 검토 대기.

### 3. 확인하지 못한 것과 남은 작업
- Android/iOS 실제 컴파일과 실기기 Wi-Fi 전송, 별도 macOS 기기 단축키/마이크/자동 입력 시험은 노트북 앱 설치·실행 금지 규칙과 장비 제약으로 확인하지 못했다.
- 노트북 고부하(loadavg 90~230) 상태에서 기존 2초 제한 녹음 시험 2개(`app/src-tauri/src/lib.rs`, `crates/seamone-runtime/src/service_tests.rs`)가 간헐적으로 시간 초과 실패한다(코드 수정 없이 원인만 기록).
- 한도 현황(08:45 KST `rate_limit.sh all`): Codex 주간 83%, agy Gemini 주간 49% / 5시간 68%, Claude 조회는 고부하로 `exit 137` 타임아웃(워커 8명 완료까지 한도 차단 없음).


## 2026-12-31 13:20 미병합 브랜치 전체 마무리 및 develop 통합 완료
- 사용자 지시에 따라 `project_manage/` 정리(`_done_0015`, `_done_0039`, `_done_0041` `git mv`, `GEMINI.md` 추가, 하위 이슈 board/log 갱신)와 미병합 브랜치 전체 마무리를 완료하고 `develop`에 모두 병합했다.
- **병합 완료 내역**:
  1. **W9 (`fb83c84`)**: W1+W8 Astra 2차 검토 정적 검사 변이 누락 6건 해결 및 `make check-architecture` 172개 Python 시험 통과.
  2. **W4 (`25f6797`)**: `#3`, `#5`, 받아쓰기 키보드 정리기 폴백, 다중 화자 원자적 오류 표시, 60초 경계 무음 스킵(Astra 2차 검토 5/5 해결) 및 `develop` 통합 완료.
  3. **W3 (`ac4929c`)**: 기기 학습 재시작 안전 outbox, 2단계 평가, `SecureSum`, 평가 중 설치 차단(`Refusal::Evaluating`) 및 `develop` 통합 완료.
  4. **W7 (`5bfd44f`)**: `#40` 휴대폰 읽기 전용 전송 스트림, LAN 서브넷 제한, TLS 1.3 6자리 번호 확인, `Ready`/`Keep` 2단계 저장 확정, `COMMIT` 실패 시 안전 파일 정리 및 `develop` 통합 완료(브라우저 81개 시나리오, core 95 / runtime 232 / host 62 / ui 110 통과).
  5. **`desktop-whisper` runtime doctest 수정**: `crates/seamone-runtime/src/store/handoff.rs`의 `crate::training` 역방향 참조를 제거해 `make test CARGO_FEATURES=desktop-whisper`의 doctest 7개 실패를 해결.
- **부산물 정리**: 5개 작업 worktree(`w1`, `w2`, `w3`, `w4`, `w7`, `w9` 포함 총 약 24.2 GB)와 로컬 브랜치, 메인 레포 `.serena/`, `.tmp/conductor/` 임시 프롬프트와 로그를 정리했다(`.tmp/pstack-workers.JBo0ok` 4.5 MB 세션 원본 보존 예외는 유지).
- **Android/iOS 툴체인 확인**: 이 노트북에는 `adb`만 있고 Android SDK, `emulator`, `sdkmanager`, Android/iOS Rust target, Xcode가 설치되어 있지 않아 실기기·에뮬레이터 빌드는 수행하지 못했으며, 대신 휴대폰 조건 모의 컴파일과 시험(host 41, runtime 158)을 통과시켰다.


## 2026-12-31 14:52 원격 병합 브랜치 정리 및 자동 삭제 설정 반영 (PD28)
- `gh repo edit guny524/seamone --delete-branch-on-merge`로 머지 시 원격 브랜치 자동 삭제(`deleteBranchOnMerge: true`)를 켰다.
- `origin/develop`에 이미 병합된 원격 작업 브랜치 40개를 확인했으나(`origin/main`, `origin/develop` 및 미병합 14개 제외), agy pre-tool hook이 `git push origin --delete`를 파괴적 git 명령으로 차단해 규칙(`execute.md` 5절)에 따라 우회하지 않고 목록과 함께 보고했다.
- [PD28](project_decision.md#pd28-기준-브랜치develop-병합이-끝난-원격-작업-브랜치는-즉시-삭제하고-자동-삭제-설정을-유지한다)을 기록하고 `kube-node-power` 메인 conductor(`term_45ec4590-f3e1-4710-a84d-b3acc733b49c`)에 완료 회신했다.


## 2027-01-02 19:35 Quick Write UX 및 오픈 FL 지속 업그레이드 방향 수립 (PD29, #91)
- 로컬 `develop`을 `origin/develop`(`14f5c46`)으로 fast-forward 동기화하고, 사용자 지시에 따라 [PD29](project_decision.md#pd29-앞단-ux는-quick-write커서드래그-인식과-음성텍스트-지시로-확장하고-백그라운드는-오픈-fl로-모델을-지속-업그레이드한다)를 확정 기록했다.
- GitHub 이슈 `#91`과 `project_manage/0091-2027_01_02-quick_write_and_open_fl/`(`issue_board.md`, `issue_decision.md`, `issue_log.md`)에 현재 Seamone 코드 구조 진단, 목표 아키텍처, Phase 1~5 구현 계획, 다음 세션 시작 전 확인할 결정 4건(D1~D4)을 정리했다.
- 사용자 지시에 따라 코드 변경 없이 기록 정리만 마치고 `develop`에 반영한다.


## 2027-01-02 20:35 Astra 6.3 Extra High 공동 설계 반영 (PD29 개정, #91 갱신, #92 신설)
- 사용자 세부 지시에 따라 번역 기능을 제외하고 2모드(`Dictate`, `Request`), 드래그+모니터 화면 맥락(BUADive 원본 확인 후 WebRTC 제외·OS 네이티브 캡처+`cv_watch`+발화 동기화 키프레임 링 채택), 고정 앵커+슬라이딩 윈도우 화자 인식 및 마이크 옆 `[내 목소리만]`/`[다른 사람 포함]` 토글 버튼, 최신 STT/ASR 시작 체크포인트 재리서치를 Codex Astra 6.3 Extra High와 논의해 확정했다.
- GitHub 이슈 `#91` 본문을 갱신하고, 최신 STT/ASR 재리서치 이슈 `#92`와 `project_manage/0092-2027_01_02-stt_checkpoint_reresearch/` 폴더를 신설했다.
- 임시 자문 파일(`.tmp/conductor/`)을 정리하고 `develop`에 커밋·push했다.
