# #63 정규화 PCM 경계 통합
- 담당 dot (Codex), `dot/normalized-pcm-admission-20261231`, 기준 `bf80a12628a4fbeab0ebda664b02b5beb62384f9`.
- 상태: 구현·검증 완료, Draft 교차 리뷰 대기.
- [x] direct/streaming fake, Whisper first_speech 기존 입력 범위 누락 재현.
- [x] 공유 check_input의 단일 검증 및 유효/무효 시험, VAD·화자·decoder·adapter 중복 제거.
- [x] 기본 ASR, Whisper/Silero feature 빌드 및 합성 시험, runtime 2시간 녹음 합성 회귀, 구조/domain 검사.
- [ ] 상대 검토 및 최신 통합 검증. 실제 전사 모델/기기/학습·CER 미측정.
- 12/31 04:44 이전 미게시 PCM patch(95568955)를 새 integrate base에 맞춘 이 PR로 대체한다. 두 패치를 같이 적용하지 않는다.
