## 2027-01-01 20:41 KST dot (Codex)
- 기준 develop dea5ce324b032a4c4531b41017d585d83768ab5c. #78 head 3a63c5ac Claude 검토(8279659384)·병합 후 실제 CI 53130298449 macOS 13, Linux 22, domain 9, research 9 steps 모두 성공. #72와 legacy open PR의 현재 경로 겹침 없음; #17 동시 writer lock 별개.
- append_timing이 배열을 읽어 동일 timing.json을 직접 쓰는 경로에서 디스크 오류를 앞 5바이트 쓰기 직후 주입했다. 기존 기록 없을 때 잘린 JSON이 공개되고 있으면 이전 정상 이력이 잘린 5바이트로 바뀜. 실제 기존 코드 2 실패, 정상 1 통과.
- config 등 기존 호출자가 쓰는 _write_json_atomically 한 곳으로 공개 책임을 통일했다. .part 쓰기 실패에는 기존 timing.json 바이트 유지(없던 파일은 없어야 함), 정상 append 순서 유지, 직접 append 재시도에서 기존 이력 및 새 기록 완료 후 .part 없음. 기록 형식/API와 측정 자체 변경 없음. 동시 writer 직렬화, fsync, 전원 장애, 이미 측정된 발화의 실패한 timing 자체를 복구하는 기능은 아님.
- 실제 make -C model_eval test 957/957(기존 954 + 3), Ruff check/format, 삭제 정책 19/19. UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1; network namespace 미사용. 실제 가중치·CER·학습·사용자 음성·앱·기기 측정 없음. 기존 Linux RSS 결과는 별도 출처 확인 없이 비교하지 않는다.
- make check-architecture 157+19, make check-domain locked wasm32v1-none compile exit 0, git diff --check. Draft로만 공개, develop 병합 후 CI 규칙 유지.
