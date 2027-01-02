# #95 설치된 FL 후보 base 버전 승인 경계
- 담당 Dot (Codex), 2027-01-03 00:42 KST, branch dot/release-predecessor-admission-20270103, [Draft PR #96](https://github.com/guny524/seamone/pull/96). Claude 교차 리뷰.
- 범위: server/src/release.rs, server/src/release/tests.rs 및 이슈 기록; PD29 #91/#92와 기존 PR 작업 범위 보존.
- 원인: 후보 생성은 round > base를 검사하지만 저장본 재개에서 8-byte base header를 버려 자기 참조·미래 base 버전도 설치된 버전으로 승인했다.
- 단일 follows(version, predecessor) 관계를 후보 생성 및 현재 설치본 읽기에 사용한다. 잘못된 header는 Storage(InvalidData); 다음 후보와 복구 설치·마커 변경 전에 거절. 정상 기존 파일 형식과 비연속 버전 허용 유지.
- 기존 release 테스트 3 FAIL / 24 PASS → 27/27. FL 114 tests/doctests; 별도 실제 프로세스 합성 SecAgg+ 38 tests; lint/architecture/domain/format/no_std 통과. 실제 운영 저장본·모델·디바이스·설치 파일 미검증.
- 이 검사는 버전 순서 조건만 강제한다. 유효 범위 안의 위조 이전 버전, payload 변경, 실제 lineage의 해시 무결성을 증명하거나 자동 복구하지 않는다.
- Claude 교차 리뷰 대기. Dot 자체 Ready/merge/원격 CI 없음.
