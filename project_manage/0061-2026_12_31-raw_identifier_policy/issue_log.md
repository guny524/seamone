# #61 검증 기록

## 2026-12-31 12:47 KST dot
- W1/W8 완료 보고의 알려진 raw identifier 후속을 재현. 변경 전 `test_playback_boundary.py`: 10 methods, 5 failing subcases (atomic 쓰기 세 종류, `Vec::new` raw spelling, fake module declaration). SQL raw 이름은 허용되지 않은 쓰기를 거절하되 실제 scope 대신 `Store::r`로 진단했음. 기존 공유 lexer의 `normalize_raw_identifiers=True`를 scope 및 호출 검사 양쪽에 연결하고, raw identifier가 `fn`, `mod`, `impl` 구문 선언으로 오인되지 않게 했다. SQL test도 추가하여 정상 read, 실제 scope 진단을 대조. 제품 코드나 정책 범위 변경 없음.
- 정확한 develop 314db2f78a6f03f0876e901a0a6f917edd799665. `python3 scripts/test_playback_boundary.py` 10/10, `python3 scripts/test_review_writes.py` 30/30; 최종 `make check-architecture check-domain LINT_BASE_REF=314db2f78a6f03f0876e901a0a6f917edd799665` 170 Python 시험(151 구조 +19 research 삭제 정책) 및 no_std WASM 컴파일 통과. `git diff --check` pass. 제품 런타임/실기/실제 모델/학습은 변경·실행하지 않음.
- PD27 실제 반영 확인: develop `.github/workflows/` ci.yml develop push/manual, build.yml main push/manual만 남음. 이전 trusted guard 제거, #44/#58/#60 이전 startup_failure 여전히 job 0. 현재 기준 push CI run 52865113419 4/4 jobs, 단계 실행 모두 success; 이 결과는 기준 커밋에 관한 것. 이번 PR에는 hosted CI를 시작하지 않고 Draft로 검토 대기. #13, #44, #60 및 W3/W4/W7의 기존 작업은 건드리지 않음.
