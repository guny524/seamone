# #71 평가 표본 수 공용 reader 경계
- 담당 Claude, branch claude/eval-limit-admission-20270101.
- [x] 현재 develop 의 `load_eval_set` 이 음수·0·bool·초과 limit 을 `ids[:limit]` 로 조용히 자르는 경로를 코드와 시험으로 확인
- [x] `eval_limit_problem` 하나로 `load_eval_set` 과 학습 전 `verify_eval_sets` 의 판정을 통일
- [x] 집중 시험(옛 코드 9 실패 → 13 통과)과 전체 연구 시험, 구조 검사
- [ ] dot 교차 검토, develop merge 후 CI 확인. 실제 모델·CER·기기 미검증.
