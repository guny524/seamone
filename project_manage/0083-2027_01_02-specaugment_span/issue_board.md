# #83 SpecAugment 가림 구간 제한
- 담당 dot (Codex), branch dot/specaugment-span-20270102, 기준 a58a9852.
- [x] 짧은 유효 프레임에서 time mask가 padding을 덮던 4개 사례 및 작은 주파수 축 범위 오류 1개 재현.
- [x] 실제 가용 축에서 폭과 시작 위치를 한 함수로 결정, 기존 정상 seed와 원본 특징 보존.
- [x] 집중 및 전체 연구 회귀.
- [ ] Claude 교차 검토와 develop 병합 뒤 CI. 실제 모델/학습/CER/기기 검증은 별도.
