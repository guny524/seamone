# #85 A2 교사 전사 캐시 승인 경계
- 담당 dot (Codex), branch dot/teacher-label-admission-20270102, 기준 104a1466.
- [x] config 일치에도 잘못된 JSON 형태·중복 ID, 빈 ID, 문자열 아닌 모델 결과가 승인되는 사례 재현.
- [x] 저장 JSON과 생성 캐시에 한 매핑 검사 적용, 평가 측정과 A2가 같은 transcriber batch 승인 함수 사용.
- [x] 정상 빈 전사, 기존 완료 캐시와 중단 재개 보존. 전체 연구 회귀.
- [ ] Claude 교차 검토와 develop 병합 뒤 CI. 실제 데이터·모델·CER·제품·기기 검증 별도.
