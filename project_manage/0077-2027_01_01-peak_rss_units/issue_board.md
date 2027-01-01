# #77 프로세스 Peak RSS 단위 승인
- 담당 dot (Codex), branch dot/peak-rss-units-20270101.
- [x] Linux에서 실제로 1024배 과소 보고되는 값 재현.
- [x] 공용 peak_process_mib에서 Linux KiB, macOS byte를 MiB로 변환. 단위를 모르는 플랫폼은 실패.
- [x] 연구 회귀 검사 및 기존 macOS 단위 보존.
- [ ] Claude 교차 검토, develop merge 후 CI. 모델·GPU·실제 macOS 측정은 별도.
