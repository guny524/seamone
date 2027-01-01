## 2027-01-01 12:41 KST dot (Codex)
- 기준 develop 5f3edc385690148b367ec942babc459b5eb44b46. #75. 기존 #74 교차 검토 및 병합 후 실제 CI 53081662217의 4 jobs/전 step 성공 확인. #72는 data.py의 limit 경계이고 다른 open PR 경로와 이번 변경 겹침 없음.
- 기존 measure_set는 zip(strict=True)을 순회하며 각 행을 파일에 append한다. 2개 응답 중 1개만 반환하면 첫 행, 3개 반환하면 첫 2행이 남은 채 ValueError가 난다. None/정수/문자열 자체를 반환해도 정상 형식으로 저장될 수 있다. 이 행은 다음 재개에서 이미 완료 취급된다. 실제 기존 코드에서 5 실패, 정상 6 통과.
- encode_batch에서 list[str], 정확한 응답 수 및 모든 항목 형식을 승인하고 전체 배치를 직렬화한 뒤 한 번 write한다. 이미 완료된 이전 배치는 유지하며 재개에서 거절된 배치를 다시 측정한다. 빈 전사와 마지막 부분 배치는 정상. 오류에 전사 내용 없음. 저장장치 장애/프로세스 중단 또는 동시 writer를 원자화하는 변경은 아니며 같은 길이의 잘못된 모델 출력도 판별하지 않는다.
- 실제 make -C model_eval test 951/951 (기존 945 + 6, 해당 파일 11/11), Ruff check/format 및 삭제 정책 19/19. 초기 직접 pytest는 HF_HOME 누락으로 실패했고 첫 make lint는 테스트 magic value 2건으로 실패; lint 억제 없이 고쳐 실제 make 진입점 통과. UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1, 로컬 network namespace 미사용.
- make check-architecture 157 + 19, make check-domain wasm32v1-none exit 0, git diff --check. 비공개 사용자 음성, 실제 모델·가중치·CER·기기 검증 없음. Draft만 게시, merge 후 CI 규칙 유지.
