## 2027-01-01 16:41 KST dot (Codex)
- 기준 develop 7eca7167c03c969ed51a9e91726bef66737bd46a. #76 Claude 검토(8275722168) 병합 후 CI 53105755119의 실제 4 jobs 전 단계 성공. #72 및 나머지 활성 PR과 memory.py/test_memory_rss.py 경로 겹침 없음.
- 단위의 공용 주인 peak_process_mib가 플랫폼을 구별하지 않아 measure와 LoRA probe의 process_rss_mib_peak를 Linux에서 1024배 과소 보고했다. 이전 고정 회귀 2 실패(1.5 MiB 대신 0.00146484375, 모르는 단위도 정상 처리), macOS 1 통과. Linux KiB와 macOS byte를 각각 변환하고 기타 플랫폼의 단위를 추측하지 않는다. 실제 Linux 현재 프로세스 raw ru_maxrss=221564, /proc/self/status VmHWM=221948 kB, 이전 계산 0.211300 MiB, 개선 계산 216.371094 MiB, 1024배 차이. VmHWM과 getrusage가 별도 시점/계측이라 수치가 정확히 일치한다고 주장하지 않는다.
- 실제 make -C model_eval test 954/954 (기존 951 + 3), 신규 Linux/macOS 단위 및 미지원 플랫폼 3/3; Ruff check/format, 삭제 정책 19/19. UV_OFFLINE=1 UV_NO_SYNC=1 HF_HUB_OFFLINE=1; network namespace 미사용.
- 이미 저장된 과거 Linux RSS 결과는 플랫폼 출처를 확인할 때까지 직접 비교하지 않는다. 과거 결과 파일은 고치지 않았다. GPU 메모리 지표 및 실제 모델/데이터/CER/학습/앱/장치/실제 macOS 측정은 변경·검증하지 않았다.
- make check-architecture 157 + 19, make check-domain locked wasm32v1-none 컴파일 exit 0, git diff --check 통과. Draft로만 게시하고 develop 병합 후 CI 규칙 유지.
