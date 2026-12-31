# #67 평가 목록의 공통 admission
- 담당 dot (Codex), branch dot/pinned-eval-admission-20270101.
- [x] 고정 표본과 다름에도 loader/fixture 사용 가능함을 현재 develop에서 재현
- [x] 공통 loader에서 전체 세트·metadata·ID shape와 고정 해시 검증, 두 fixture entrypoints 연결
- [x] 모델 없는 집중 시험 및 전체 model_eval·policy·domain 통과
- [ ] 교차 검토 및 develop merge 후 실제 CI 확인. 실데이터 모델/CER/기기 미검증.
