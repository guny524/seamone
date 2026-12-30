# 스마트글래스 단일 마이크 Target Speaker Extraction 조사

## 결론과 권고

- 현재 조건에서는 **TSE를 기존 CAM++ 화자 확인의 대체재가 아니라, 겹침 음성에만 선택적으로 개입하는 전처리기**로 두는 것이 가장 안전하다. 이유는 TSE가 clean speech와 non-speech noise 조건에서 target speech 자체를 손상시키는 실패 모드가 실제 ASR WER 악화로 관측되어 왔고, VoiceFilter-Lite는 이를 해결하기 위해 asymmetric loss와 adaptive suppression을 별도로 도입했다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- 발화 단위 1차 도입 후보는 **WeSep의 BSRNN 계열 TSE 또는 USEF-TFGridNet 계열**을 우선 권한다. WeSep은 현재 TSE 전용 toolkit으로 BSRNN, SpEx+, DPCCN, TF-GridNet 계열과 다양한 speaker cue를 지원하고 Apache-2.0으로 공개되어 있어 제품 PoC에 가장 다루기 쉽다. 반면 USEF-TFGridNet은 WSJ0-2mix에서 23.3 dB SI-SDRi, WHAM!에서 17.6 dB, WHAMR!에서 16.1 dB로 매우 강하지만 공식 USEF-TSE 구현은 CC BY-NC 4.0이라 상용 서비스에 그대로 넣을 수 없다. [WeSep 논문](https://arxiv.org/abs/2409.15799?utm_source=chatgpt.com) [WeSep 저장소](https://github.com/wenet-e2e/WeSep?utm_source=chatgpt.com) [USEF-TSE 논문](https://arxiv.org/abs/2409.02615) [USEF-TSE 저장소](https://github.com/ZBang/USEF-TSE?utm_source=chatgpt.com)

- **CAM++ embedding을 기존 pretrained TSE checkpoint의 speaker embedding 자리에 그대로 꽂는 것은 권하지 않는다.** VoiceFilter는 특정 d-vector encoder, SpEx+는 자체 speaker encoder와 mixture encoder가 공유하는 latent space, X-TF-GridNet류는 학습에 사용된 speaker representation을 전제로 separator가 conditioning distribution을 학습한다. embedding dimension을 projection으로 맞추는 것만으로는 representation geometry가 맞지 않는다. 따라서 CAM++을 유지하려면 separator를 CAM++ embedding으로 다시 학습하거나 최소한 conditioning adapter를 포함해 fine-tuning해야 한다. 이것은 논문들의 구조에서 직접 따라오는 **추론**이다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323) [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- 반대로 등록 음성 5문장을 이미 저장하고 있다면 **embedding-free TSE가 오히려 깔끔한 선택**이다. USEF-TSE는 enrollment waveform 자체를 cross-attention으로 참조하여 별도 speaker embedding extractor를 제거한다. SpEx+ 실험에서는 평균 7.3초 enrollment에서 16.9 dB SI-SDR, 15초에서 17.2 dB, 30초에서 17.3 dB, 60초에서 17.4 dB였으므로, 질문에 제시된 5문장 합계 약 15초에서 50초는 enrollment 정보량 자체는 충분한 편이다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615) [SpEx+ 논문](https://arxiv.org/abs/2005.04686)

- streaming 단계에서는 **REAL-TSE의 causal BSRNN baseline을 첫 후보**, 더 실험적인 후보로 **VoxLock 또는 DENSE**를 권한다. 2026 REAL-TSE는 실제 회의와 dinner-party 환경을 사용하고 online track에 100 ms 이하 응답 제약을 둔 최신 실전형 benchmark이며, 공식 baseline에 causal BSRNN과 pretrained speaker embedding conditioning이 있다. VoxLock은 이 causal BSRNN 계열을 fine-tune한 27M 모델로 CPU streaming과 ONNX int8을 제공하지만, 2026년 10월 말 나온 단일 저자 preprint라 재현 검증이 필요하다. [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com) [REAL-TSE WeSep baseline](https://github.com/REAL-TSE/wesep-real-tse?utm_source=chatgpt.com) [VoxLock 논문](https://arxiv.org/abs/2610.40727?utm_source=chatgpt.com) [VoxLock 저장소](https://github.com/arbazsiddiqui/voxlock?utm_source=chatgpt.com)

## TSE 모델 계보와 현재 지형

- **VoiceFilter, 2018.** STFT magnitude에 enrollment d-vector를 concatenate하고 soft mask를 예측하는 초기 대표 구조다. speaker encoder와 separator가 분리되어 있고 waveform을 다시 reconstruct한다. 논문은 SI-SDRi나 RTF보다 ASR 개선을 중심으로 평가했다. arXiv:1810.04826. [VoiceFilter 논문](https://arxiv.org/abs/1810.04826?utm_source=chatgpt.com)

- **SpeakerBeam, 2018에서 2019.** enrollment utterance에서 target representation을 얻어 mixture network를 adaptation하는 계열이다. 단일 마이크에서도 동작하며 target identity가 주어지므로 blind separation의 speaker permutation과 speaker-count 문제를 피한다. 다만 same-gender와 유사 음색에서 성능 저하가 명확히 보고됐다. 원 논문은 IEEE JSTSP 2019, 이후 TD-SpeakerBeam이 time-domain TasNet 계열로 확장됐다. [SpeakerBeam 논문](https://ieeexplore.ieee.org/abstract/document/8736286?utm_source=chatgpt.com) [TD-SpeakerBeam 논문](https://arxiv.org/abs/2001.08378?utm_source=chatgpt.com)

- **TD-SpeakerBeam, 2020.** SpeakerBeam을 time-domain separator로 옮기고 auxiliary speaker-ID loss를 추가해 speaker discrimination을 강화했다. 핵심 목적 중 하나가 same-gender confusion 개선이다. 공개 구현 [speakerbeam 저장소](https://github.com/BUTSpeechFIT/speakerbeam)은 Asteroid 기반이며 Libri2Mix recipe가 있다. 다만 현재 repository의 license는 permissive open-source license가 아니라 별도 Software Evaluation License이므로 상용 배포 전 법무 확인이 필요하다. [TD-SpeakerBeam 논문](https://arxiv.org/abs/2001.08378?utm_source=chatgpt.com) [SpeakerBeam 구현 안내](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/README.md?utm_source=chatgpt.com) [SpeakerBeam 라이선스](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/LICENSE.txt?utm_source=chatgpt.com)

- **SpEx+, 2020.** 완전 time-domain TSE로, mixture speech encoder와 enrollment speech encoder의 weights를 공유한다. WSJ0-2mix에서 11.1M parameters, SDRi 17.6 dB, SI-SDR 17.4 dB를 보고했다. 7.3초 enrollment에서도 거의 포화 성능을 보였고 longer enrollment의 추가 이득은 작았다. causal model로 설계된 것은 아니며 논문에 RTF 보고는 없다. arXiv:2005.04686. [SpEx+ 논문](https://arxiv.org/abs/2005.04686)

- **SpEx++, 2021.** utterance-level speaker representation과 frame-level reference를 단계적으로 결합한다. USEF-TSE 논문의 동일 benchmark 재정리에서 WSJ0-2mix SI-SDRi 약 18.0 dB, WHAM! 14.3 dB, WHAMR! 11.7 dB로 보고된다. causal 지원이나 공식 RTF는 보고되지 않았다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **DPCCN, 2021.** complex STFT domain의 Dense U-Net 계열이며 noisy, reverberant, cross-domain robustness에 초점을 둔다. 특히 Mixture-Remix unsupervised domain adaptation을 사용하면 target-domain TSE에서 TD-SpeakerBeam보다 약 3.5 dB SI-SNR 향상을 보고했다. 한국어처럼 training language와 deployment language가 달라지는 경우 이 결과가 중요하다. 논문의 기본 구조는 offline이고 RTF는 보고하지 않았다. arXiv:2112.13520. [DPCCN 논문](https://arxiv.org/abs/2112.13520)

- **X-SepFormer, X-TF-GridNet, 2023에서 2024.** separator 내부 여러 depth에서 speaker conditioning을 사용하고 speaker-confusion 방지를 학습 objective에 포함하는 계보다. USEF-TSE가 동일 조건으로 정리한 WSJ0-2mix 결과는 X-SepFormer 약 17.9M parameters와 19.0 dB SI-SDRi, X-TF-GridNet 12.7M parameters와 20.7 dB SI-SDRi다. X-TF-GridNet의 계산량은 약 113.2 GMAC/s로 가볍다고 보기는 어렵다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **SMMA-Net과 CIENet-mDPTNet, 2024.** embedding 하나로 enrollment를 압축하기보다 reference의 spectro-temporal context를 직접 이용하는 흐름이다. WSJ0-2mix에서 각각 약 1.6M과 2.9M parameters, SI-SDRi 20.4 dB와 21.4 dB가 정리되어 있다. 특히 CIENet-mDPTNet은 WHAM! 16.6 dB, WHAMR! 15.7 dB로 time-domain 계열보다 noisy-reverberant 조건에 강했다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **USEF-TSE, 2024.** enrollment를 fixed speaker embedding으로 압축하지 않고 reference sequence와 mixture 사이 multi-head cross-attention으로 frame-level target feature를 만든다. USEF-SepFormer는 19.7M parameters, 45.8 GMAC/s, SI-SDRi 19.9 dB이며 USEF-TFGridNet은 15.2M, 125.3 GMAC/s, 23.3 dB다. noisy WHAM!은 17.6 dB, noisy-reverberant WHAMR!은 16.1 dB다. 둘 다 offline full-context 모델이고 논문은 RTF를 보고하지 않는다. arXiv:2409.02615. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **USED, 2023에서 2024.** extraction과 diarization을 한 모델에서 같이 풀어 target speech의 waveform과 activity를 함께 예측한다. LibriMix max mode처럼 target-only, interferer-only, partial overlap이 섞인 현실적인 조건에서 단순 fixed-embedding TSE의 speaker confusion 문제를 줄이려는 방향이다. USEF-TSE 비교에서 LibriMix max mode SI-SDRi 12.7 dB를 기록했다. arXiv:2309.10674. [USED 논문](https://arxiv.org/abs/2309.10674?utm_source=chatgpt.com) [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **DENSE, 2024.** static enrollment embedding만 계속 사용하는 대신 이미 추출된 target speech에서 autoregressive하게 dynamic embedding을 갱신하는 causal frame-level TSE다. 논문은 causal real-time extraction을 명시하지만 공개 abstract 수준에서는 parameter count와 RTF를 제시하지 않는다. arXiv:2409.06136. [DENSE 논문](https://arxiv.org/abs/2409.06136)

- **2026 streaming generative TSE.** Chunk-wise Interleaved Splicing 방식은 autoregressive generative TSE를 streaming에 맞춰 재설계했고 Libri2Mix에서 consumer GPU RTF 0.248을 보고했다. 다만 귀하의 조건처럼 shared GPU와 CPU-friendly serving을 우선하면 현재는 BSRNN causal 계열보다 운영 난도가 높다. arXiv:2604.19635. [Streaming TSE 논문](https://arxiv.org/abs/2604.19635?utm_source=chatgpt.com)

- **2026 REAL-TSE.** 이 시점부터 benchmark 자체가 simulated LibriMix SI-SDR 중심에서 실제 conversation의 TER, speaker similarity, quality, target-activity F1 중심으로 이동하고 있다. Online track은 effective latency 100 ms 이하를 요구하고 offline track은 full utterance context를 허용한다. 이는 스마트글래스 사용 사례와 기존 WSJ0-2mix benchmark보다 훨씬 가깝다. [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com) [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com)

## Speaker embedding 호환성과 enrollment 설계

- TSE의 speaker embedding은 단순히 "같은 사람일수록 cosine similarity가 높은 벡터"이면 충분한 API가 아니다. separator는 training 동안 특정 encoder의 embedding distribution, dimension, normalization, intra-speaker variation을 조건으로 최적화된다. VoiceFilter는 GE2E 계열 d-vector를 사용하고, SpEx+는 separator와 tied된 자체 encoder를 사용하며, USEF-TSE의 비교 baseline은 ResNet34 또는 X-vector 계열을 명시적으로 사용한다. 따라서 checkpoint가 기대하는 encoder를 CAM++으로 교체하면 conditioning distribution shift가 발생한다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323) [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **CAM++을 계속 쓰는 방법은 있다.** separator training 때 enrollment를 CAM++으로 모두 embedding하고 그 vector를 conditioning input으로 삼으면 된다. 기존 TSE checkpoint를 유지하고 싶다면 CAM++ vector에서 원래 speaker-vector space로 mapping하는 작은 MLP adapter를 학습할 수 있지만, target confusion까지 고려하면 separator와 adapter를 joint fine-tuning하는 편이 더 안전하다. 후자의 성능 우위는 직접 비교 논문이 확인되지 않았으므로 이 부분은 **설계 권고**다.

- 이미 운영 중인 CAM++은 **TSE 밖에서 매우 유용하다.** 입력 VAD segment가 target인지 확인하는 gate, TSE output이 target speaker인지 검증하는 post-filter, enrollment quality 관리에 사용할 수 있다. Target Confusion 연구 역시 inference 시 enrollment와 TSE output의 speaker similarity를 다시 측정해 잘못 추출된 결과를 검출하고 교정했으며 1 dB 이상의 SI-SDRi 개선을 보고했다. arXiv:2204.01355. [Target Confusion 논문](https://arxiv.org/abs/2204.01355?utm_source=chatgpt.com)

- 등록 음성 5개가 각각 3초에서 10초라면 총 15초에서 50초다. SpEx+는 평균 7.3초에서 SI-SDR 16.9 dB, 15초 17.2 dB, 30초 17.3 dB, 60초 17.4 dB였으므로 reference length 때문에 병목이 생길 가능성은 낮다. 실제로는 길이보다 microphone/channel match, background noise, prosody diversity가 더 중요한 문제가 될 가능성이 높다. 앞 문장은 직접 실험 결과이고 뒷 문장은 cross-domain 결과에 근거한 **추론**이다. [SpEx+ 논문](https://arxiv.org/abs/2005.04686) [DPCCN 논문](https://arxiv.org/abs/2112.13520)

- 추천 enrollment representation은 두 가지다. CAM++ 기반 모델을 학습한다면 5문장 각각 embedding을 내고 L2 normalize 후 평균한 centroid와 개별 embedding을 모두 저장한다. USEF나 contextual enrollment 계열이라면 waveform 자체를 유지하고 inference 때 5개 중 1개 또는 concatenated reference를 사용한다. 후자의 경우 USEF 계열은 reference의 speaker identity 이외 contextual acoustic information도 활용한다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

## 실패 모드와 STT 영향

- **Clean target speech를 TSE가 망가뜨리는 문제는 실제 production blocker다.** VoiceFilter-Lite의 초기 L2 모델은 speech interference에서는 WER를 크게 낮췄지만 clean 또는 non-speech noise에서 WER를 악화시켰고, 오류의 상당 부분이 false deletion, 즉 over-suppression 때문이라고 분석했다. 이를 위해 target energy를 지우는 오류에 더 큰 penalty를 주는 asymmetric L2 loss를 도입했다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- VoiceFilter-Lite는 여기에 **adaptive suppression strength**를 추가했다. 모델이 현재 frame이 overlapping speech인지 추정하고, 필요할 때만 강한 suppression을 적용하며 그렇지 않을 때는 원본 feature와 enhanced feature를 blend한다. 실제 realistic query 실험에서 adaptive model은 clean과 non-speech noise WER을 거의 유지하면서 additive speech-noise WER을 56.5%에서 28.8%까지 낮췄다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- 따라서 현재 서버에서 가장 실용적인 정책은 **항상 TSE를 거는 것이 아니라 overlap 가능성이 높을 때만 TSE를 활성화하거나 원본과 TSE output 중 STT-friendly한 것을 선택하는 것**이다. 특히 이미 CAM++이 있으므로 `Silero VAD -> overlap 또는 interfering-speaker 판정 -> TSE -> CAM++ output verification -> STT` 구조가 안전하다. overlap detector가 없으면 첫 PoC에서는 original과 TSE 두 경로를 모두 STT하여 CER을 비교할 수 있다. 이는 위 VoiceFilter-Lite 결과를 현재 시스템에 적용한 **설계 권고**다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- **target absent 구간**은 일반적인 SI-SDR loss로 다루기 까다롭다. target reference가 silence이므로 conventional waveform reconstruction objective가 불안정해지고, separator가 residual interfering voice를 내거나 artifact를 생성할 수 있다. USED처럼 diarization을 동시에 학습해 target activity를 명시적으로 예측하는 구조가 이 문제와 partial overlap을 직접 모델링한다. 2026 REAL-TSE도 waveform metric만 사용하지 않고 target-speaker activity F1을 별도 metric으로 평가한다. [USED 논문](https://arxiv.org/abs/2309.10674?utm_source=chatgpt.com) [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

- **비슷한 목소리, 특히 same-gender**는 오래된 문제다. SpeakerBeam은 same-gender mixture에서 다른 성별 mixture보다 훨씬 크게 성능이 떨어졌고 TD-SpeakerBeam은 auxiliary speaker-ID loss를 통해 이를 보완했다. SpEx+ 역시 different-gender SDR 20.08 dB에 비해 same-gender 16.77 dB였지만 이전 SpeakerBeam의 12.01 dB와 6.87 dB보다는 크게 개선됐다. 최신 USEF-TFGridNet에서는 같은 비교에서 different 24.83 dB, same 24.41 dB로 격차가 많이 줄었다. [TD-SpeakerBeam 논문](https://arxiv.org/abs/2001.08378?utm_source=chatgpt.com) [SpEx+ 논문](https://arxiv.org/abs/2005.04686) [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)

- **좋은 SI-SDR이 좋은 STT를 보장하지 않는다.** MISP 2023 TSE 연구는 audio-quality objective만 최적화하면 ASR용 speech를 over-enhance할 수 있다고 명시하고, CER 기반으로 front-end를 선택했다. 2026 streaming TSE 연구에서도 perceptual quality metric을 직접 optimize하면 발음에 중요한 content를 지우는 reward hacking이 관측됐으며, WavLM feature similarity를 anchor로 사용한 뒤 560 ms chunk에서 WER을 0.138에서 0.123으로 개선했다. [MISP 2023 TSE 논문](https://arxiv.org/pdf/2401.03697?utm_source=chatgpt.com) [Streaming TSE 품질과 명료도 논문](https://arxiv.org/abs/2607.10191?utm_source=chatgpt.com)

- 이 때문에 귀하의 최종 KPI는 SI-SDRi가 아니라 **Qwen3-ASR CER**이어야 한다. SI-SDRi는 separator 자체를 디버깅하기 위한 secondary metric으로 두고, target deletion rate와 non-target leakage, CER을 함께 봐야 한다. 이는 최근 REAL-TSE가 TER, speaker similarity, quality, target activity를 병렬 평가하는 방향과도 일치한다. [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

## TSE와 ASR, TS-ASR, personalized VAD 비교

- VoiceFilter-Lite는 TSE가 STT 앞단에서 실제로 이득을 주는 가장 명확한 연구 중 하나다. LibriSpeech 기반 실험에서 voice filtering이 없는 경우 additive interfering speech WER이 77.9%였고 특정 filterbank TSE는 약 25%에서 35% 수준까지 낮췄다. realistic speech-query 실험에서는 baseline additive speech interference WER 56.5%가 adaptive VoiceFilter-Lite에서 28.8%로 감소했고, clean WER은 15.2% 대비 15.3%로 거의 유지됐다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- MISP 2023의 audio-visual TSE 연구는 Dev CER 24.2%, Eval CER 33.2%를 달성했으며, 연구 자체가 "signal quality가 아니라 downstream ASR CER까지 포함하여 TSE를 선택해야 한다"는 사례다. 다만 multi-channel과 lip video를 사용하므로 스마트글래스의 single-mic audio-only 절대 성능과 직접 비교하면 안 된다. [MISP 2023 TSE 논문](https://arxiv.org/pdf/2401.03697?utm_source=chatgpt.com)

- **한국어 audio-only TSE 뒤 STT의 공개 CER 연구는 이번 조사에서 신뢰할 수 있는 대표 benchmark를 찾지 못했다.** 2024 이후 공개 연구의 실전 evaluation은 영어 LibriSpeech, 영어와 중국어 REAL-T, Mandarin MISP 계열이 중심이다. 따라서 한국어에서는 반드시 자체 CER benchmark를 만드는 것이 필요하다. REAL-TSE 자체도 2026년 현재 영어와 Mandarin을 대상으로 한다. [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com)

- **TS-ASR은 충분히 경쟁 후보가 됐다.** 2024 Diarization-Conditioned Whisper 계열은 speaker embedding을 ASR에 직접 넣는 대신 frame-level diarization output으로 Whisper 내부를 condition했고 NOTSOFAR-1에서 separation plus diarization cascade보다 ORC-WER을 12.9 percentage points 낮췄다. arXiv:2409.09543. [Target Speaker ASR with Whisper](https://arxiv.org/abs/2409.09543?utm_source=chatgpt.com)

- 2025 NVIDIA 계열 연구는 streaming multi-talker ASR에서 speaker activity supervision으로 ASR encoder 자체를 target speaker에 적응시키는 self-speaker adaptation을 제안했다. explicit enrollment embedding 없이 full-overlap speech까지 처리하는 구조여서 향후 Nemotron streaming ASR을 직접 fine-tune할 수 있는 환경이라면 별도 TSE보다 architectural fit이 좋을 수 있다. arXiv:2506.22646. [Self-Speaker Adaptation 논문](https://arxiv.org/abs/2506.22646?utm_source=chatgpt.com)

- 다만 현재 Qwen3-ASR을 OpenAI-compatible transcription endpoint의 black box처럼 사용한다면 TS-ASR은 바로 적용하기 어렵다. 이 경우 TSE가 ASR-independent waveform frontend라는 운영상 장점이 있다. 반대로 향후 Nemotron이나 Whisper를 직접 소유하고 fine-tune할 수 있다면 `TSE + ASR`과 `TS-ASR`을 반드시 비교해야 한다. 전자는 위 논문 구조에서 도출되는 **시스템 설계 판단**이다. [Target Speaker ASR with Whisper](https://arxiv.org/abs/2409.09543?utm_source=chatgpt.com) [Self-Speaker Adaptation 논문](https://arxiv.org/abs/2506.22646?utm_source=chatgpt.com)

- **Personalized VAD 또는 TS-VAD는 더 싼 대안이 될 수 있지만 겹침 음성 자체를 제거하지는 않는다.** TS-VAD는 frame마다 target speaker의 activity 여부를 판정한다. 2025 DN-APC 기반 causal TS-VAD는 noise condition에서 약 2% 수준의 detection 개선을 보고했고 FiLM speaker conditioning이 가장 좋은 결과를 냈다. 따라서 "착용자가 말했는지만 알고 싶은 발화 판정"에는 TSE보다 적합하지만, target과 interferer가 동시에 말한 waveform을 Qwen3-ASR에 넣는 문제는 해결하지 못한다. [Noise-Robust TS-VAD 논문](https://arxiv.org/abs/2501.03184?utm_source=chatgpt.com)

- 현재 파이프라인에 대한 역할 분리는 다음이 적합하다.
  - Silero VAD는 "누군가 말하는가"를 담당한다.
  - CAM++ 또는 TS-VAD는 "착용자가 말하는가"를 담당한다.
  - TSE는 "착용자와 다른 사람이 동시에 말할 때 착용자 waveform만 복원"하는 역할을 담당한다.
  - STT는 최종 transcription을 담당한다.

  이 분리는 TSE와 TS-VAD가 해결하는 문제가 본질적으로 다르다는 연구 정의에 기반한 설계다. [TS-VAD 논문](https://arxiv.org/abs/2005.07272?utm_source=chatgpt.com) [WeSep 논문](https://arxiv.org/abs/2409.15799?utm_source=chatgpt.com)

## 오픈소스와 라이선스

- **WeSep**
  - 저장소: [WeSep 저장소](https://github.com/wenet-e2e/WeSep)
  - 논문: arXiv:2409.15799.
  - TSE 전용 toolkit이고 BSRNN, SpEx+, DPCCN, TF-GridNet 계열과 WeSpeaker conditioning, on-the-fly mixture simulation, deployment support를 제공한다. [WeSep 논문](https://arxiv.org/abs/2409.15799?utm_source=chatgpt.com)
  - 본체는 Apache-2.0이라 상용 서비스에서 사용 가능하다. 단 USEF-TSE 등 third-party component는 upstream CC BY-NC를 그대로 따르므로 해당 component는 상용 제품에 넣으면 안 된다. [WeSep 저장소](https://github.com/wenet-e2e/WeSep?utm_source=chatgpt.com)
  - 현재 목적에는 가장 먼저 clone할 repository다.

- **REAL-TSE WeSep baseline**
  - 저장소: [wesep-real-tse 저장소](https://github.com/REAL-TSE/wesep-real-tse)
  - causal과 non-causal BSRNN, speaker embedding, TF-Map, contextual embedding을 지원한다. 16 kHz를 기준으로 하므로 현재 glass PCM format과 바로 맞는다. [REAL-TSE WeSep baseline](https://github.com/REAL-TSE/wesep-real-tse?utm_source=chatgpt.com) [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com)
  - streaming 구현을 직접 확인하기에 2026년 기준 가장 관련성이 높다.

- **USEF-TSE**
  - 저장소: [USEF-TSE 저장소](https://github.com/ZBang/USEF-TSE)
  - pretrained checkpoint가 공개돼 있으며 reference waveform을 직접 사용하는 embedding-free 모델이다. [USEF-TSE 저장소](https://github.com/ZBang/USEF-TSE?utm_source=chatgpt.com)
  - license는 CC BY-NC 4.0이므로 상용 서비스 직접 사용 불가다. 연구 PoC와 architecture 검증용으로만 보는 것이 안전하다. [USEF-TSE 저장소](https://github.com/ZBang/USEF-TSE?utm_source=chatgpt.com)

- **TD-SpeakerBeam**
  - 저장소: [speakerbeam 저장소](https://github.com/BUTSpeechFIT/speakerbeam)
  - Asteroid 기반 공식 구현과 Libri2Mix recipe가 있다. [SpeakerBeam 구현 안내](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/README.md?utm_source=chatgpt.com)
  - repository license가 Software Evaluation License라서 "Apache-2.0이므로 상용 가능"이라고 보면 안 된다. [SpeakerBeam 라이선스](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/LICENSE.txt?utm_source=chatgpt.com)

- **ESPnet**
  - 저장소: [espnet 저장소](https://github.com/espnet/espnet)
  - enhancement recipe에 `is_tse_task`와 enrollment reference input이 명시적으로 존재한다. 따라서 custom TSE separator를 실험하기 좋은 general toolkit이다. [ESPnet enhancement recipe](https://github.com/espnet/espnet/blob/master/egs2/TEMPLATE/enh1/enh.sh?utm_source=chatgpt.com)
  - ESPnet 본체는 Apache-2.0 계열이고 현재도 separation, enhancement, diarization stack이 활발히 유지된다. 특정 pretrained checkpoint는 별도 license 확인이 필요하다. [ESPnet 안내](https://github.com/espnet/espnet/blob/master/README.md?utm_source=chatgpt.com)

- **Asteroid**
  - 저장소: [asteroid 저장소](https://github.com/asteroid-team/asteroid)
  - source separation framework 자체는 MIT license이고 TD-SpeakerBeam 공식 구현이 Asteroid 위에서 작성됐다. [Asteroid 라이선스](https://github.com/asteroid-team/asteroid/blob/master/LICENSE?utm_source=chatgpt.com) [SpeakerBeam 구현 안내](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/README.md?utm_source=chatgpt.com)
  - Asteroid core에 최신 TSE checkpoint catalog가 풍부한 것은 아니므로 framework로 보는 편이 맞다.

- **SpeechBrain**
  - 저장소: [speechbrain 저장소](https://github.com/speechbrain/speechbrain)
  - 본체는 Apache-2.0이며 SepFormer, speaker encoder, LibriMix separation recipe는 풍부하다. [SpeechBrain 패키지 설정](https://github.com/speechbrain/speechbrain/blob/develop/pyproject.toml?utm_source=chatgpt.com)
  - 그러나 현재 공식 main repository에서 WeSep 수준의 최신 audio-only TSE recipe와 pretrained TSE model군은 확인되지 않았다. 별도 `ts-asr` SpeechBrain recipe는 streaming TS-ASR 실험에 사용할 수 있다. [ts-asr 저장소](https://github.com/lucadellalib/ts-asr). [SpeechBrain TS-ASR recipe](https://github.com/lucadellalib/ts-asr?utm_source=chatgpt.com)

- **ClearerVoice-Studio**
  - 저장소: [ClearerVoice-Studio 저장소](https://github.com/modelscope/ClearerVoice-Studio)
  - Apache-2.0이며 TSE training tree와 pretrained checkpoints를 제공한다. [ClearerVoice-Studio 패키지 설정](https://github.com/modelscope/ClearerVoice-Studio/blob/main/clearvoice/pyproject.toml?utm_source=chatgpt.com)
  - 다만 현재 공개 TSE benchmark의 중심은 audio-visual 모델이고 audio-only TSE는 8 kHz recipe가 포함되어 있어 귀하의 16 kHz audio-only 목적에는 WeSep보다 바로 맞지는 않는다. [ClearerVoice-Studio 안내](https://github.com/modelscope/ClearerVoice-Studio/blob/main/README.md?utm_source=chatgpt.com)

- **VoxLock**
  - 저장소: [voxlock 저장소](https://github.com/arbazsiddiqui/voxlock)
  - 27M causal BSRNN 계열, ONNX int8, CPU streaming 구현을 공개한다. 공개 benchmark에서 40 ms chunk 기준 Apple M2 Pro에서 int8 RTF 0.69 with 4 threads, Xeon 환경에서는 80 ms chunk 2 threads로 real-time 동작을 주장한다. [VoxLock 저장소](https://github.com/arbazsiddiqui/voxlock?utm_source=chatgpt.com)
  - 2026년 10월 29일 공개된 매우 최신 단일 저자 결과이므로 production adoption 전 데이터 leakage와 benchmark protocol을 독립적으로 재현해야 한다. [VoxLock 논문](https://arxiv.org/abs/2610.40727?utm_source=chatgpt.com)

## 한국어 학습 데이터와 domain adaptation

- **KsponSpeech**
  - AI Hub의 한국어 자유발화 corpus로 약 1,000시간, 약 2,000명의 화자가 조용한 환경에서 자유 대화를 녹음한 데이터다. 두 사람의 대화가 원천이지만 TSE training용 isolated clean speaker source로 바로 정렬된 mixture corpus는 아니므로 utterance 단위 source를 뽑아 artificial mixture를 생성해야 한다. [AI Hub 한국어 자유대화 음성](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=realm&dataSetSn=123&utm_source=chatgpt.com)
  - AI Hub는 해당 데이터를 AI 모델 학습에 사용해 만든 모델과 서비스 결과물을 영리 목적으로 사용할 수 있다고 안내한다. 원본 데이터의 외부 공유와 재배포는 금지된다. [AI Hub 이용 정책](https://www.aihub.or.kr/intrcn/guid/usagepolicy.do?currMenu=151&topMenu=105&utm_source=chatgpt.com)

- **Zeroth-Korean**
  - OpenSLR SLR40에 51.6시간 training speech, 105 speakers가 공개되어 있고 CC BY 4.0이다. 작은 규모지만 mixture simulation과 regression test에는 편하다. [OpenSLR SLR40](https://us.openslr.org/40/?utm_source=chatgpt.com)
  - speaker 수와 acoustic diversity가 KsponSpeech보다 제한되므로 단독 TSE training corpus로는 부족하다. 이는 규모에 근거한 **판단**이다. [OpenSLR SLR40](https://us.openslr.org/40/?utm_source=chatgpt.com)

- **RIR과 noise**
  - OpenSLR SLR28 RIRS_NOISES는 16 kHz, 16-bit 형식의 real 및 simulated RIR과 noise를 제공하고 Apache-2.0이다. 현재 PCM format과 바로 맞으며 첫 simulation corpus에 쓰기 좋다. [OpenSLR SLR28](https://www.openslr.org/28/?utm_source=chatgpt.com)
  - 실제 glass 환경에는 길거리, 매장 음악, 차량, 바람, nearby speech가 중요하므로 공개 RIR/noise만으로 끝내지 말고 실제 device microphone으로 수집한 noise-only recording을 별도 augmentation pool에 넣는 것이 필요하다. 이 부분은 **실험 설계 권고**다.

- 영어 TSE를 한국어에 zero-shot으로 적용할 수 있느냐에 대해서는 **speaker identity extraction 자체는 언어에 완전히 종속적이지 않으므로 동작은 하지만 production 수준의 zero-shot 보장은 없다.** DPCCN은 cross-domain mismatch에서 성능이 크게 떨어질 수 있고 Mixture-Remix adaptation으로 약 3.5 dB SI-SNR을 회복했다. REAL-TSE 역시 simulated read speech에서 real conversational environment로 갈 때 성능 저하를 주요 문제로 삼는다. [DPCCN 논문](https://arxiv.org/abs/2112.13520) [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

- 따라서 한국어 fine-tuning은 거의 필수로 보는 편이 안전하다. 특히 스마트글래스는 training corpus와 달리 microphone frequency response, mouth-to-mic geometry, walking noise, wind noise, store music, reverberation이 동시에 바뀐다. 처음부터 대규모 학습할 필요는 없고 영어 pretrained TSE를 시작점으로 Korean synthetic mixture와 실제 glass recording을 domain fine-tune하는 구성이 현실적이다. 앞의 domain mismatch 연구에 근거한 **권고**다. [DPCCN 논문](https://arxiv.org/abs/2112.13520) [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

## 권장 아키텍처와 두 주 검증 계획

- **발화 단위 1차 후보 A는 WeSep BSRNN 기반 non-causal TSE다.**
  - 이유는 2026 REAL-TSE의 offline과 online baseline이 같은 BSRNN family를 사용하므로 추후 streaming으로 architecture migration하기 쉽고, 16 kHz와 audio enrollment를 지원하며 code license도 제품 친화적이기 때문이다. [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com) [REAL-TSE WeSep baseline](https://github.com/REAL-TSE/wesep-real-tse?utm_source=chatgpt.com) [WeSep 저장소](https://github.com/wenet-e2e/WeSep?utm_source=chatgpt.com)
  - 처음에는 WeSpeaker 또는 baseline ECAPA speaker cue를 그대로 사용해 baseline을 만들고, 그 다음 CAM++ conditioning variant를 별도로 학습한다.
  - TSE model 자체의 최고 SI-SDR 경쟁보다 실제 glass CER과 CPU 또는 shared-GPU throughput을 우선한다.

- **발화 단위 후보 B는 USEF-TFGridNet이다.**
  - WSJ0-2mix 23.3 dB, WHAM! 17.6 dB, WHAMR! 16.1 dB로 offline quality upper bound를 보기 좋다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615)
  - 단 15.2M parameters라도 125.3 GMAC/s라서 shared GPU 환경에서는 부담이 있으며 공식 implementation license가 non-commercial이다. 따라서 production candidate보다는 "현재 데이터에서 TSE가 얻을 수 있는 최대 CER 개선폭"을 재는 research oracle로 쓰는 것이 적합하다. [USEF-TSE 논문](https://arxiv.org/abs/2409.02615) [USEF-TSE 저장소](https://github.com/ZBang/USEF-TSE?utm_source=chatgpt.com)

- **streaming 후보 A는 REAL-TSE causal BSRNN이다.**
  - 공식 2026 real-world benchmark가 100 ms 이하 temporal response를 요구하며 causal pretrained baseline을 제공한다. architecture가 offline 후보와 같아 구현을 재사용하기 좋다. [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com) [REAL-TSE WeSep baseline](https://github.com/REAL-TSE/wesep-real-tse?utm_source=chatgpt.com)

- **streaming 후보 B는 VoxLock이다.**
  - CPU ONNX int8와 stateful chunk inference가 이미 구현되어 있어 latency feasibility 확인 속도가 매우 빠르다. 27M 모델이고 공개 결과 기준 single-server CPU에서도 real-time 범위다. [VoxLock 저장소](https://github.com/arbazsiddiqui/voxlock?utm_source=chatgpt.com)
  - 그러나 매우 최신 연구라 성능 수치는 그대로 신뢰하지 말고 귀하의 Korean glass corpus로 재측정해야 한다. [VoxLock 논문](https://arxiv.org/abs/2610.40727?utm_source=chatgpt.com)

- **첫 주 데이터셋은 세 축으로 만든다.**
  - `clean`: target Korean speech 단독. 여기서는 TSE가 아무것도 망가뜨리지 않아야 한다.
  - `noise`: target plus non-speech noise. 매장 music, traffic, wind, cafe, RIR를 사용한다.
  - `overlap`: target plus one interfering Korean speaker. same-gender 비율을 최소 50%로 두고 target-to-interferer ratio를 예를 들어 -10, -5, 0, +5, +10 dB로 sweep한다.
  - speech source는 KsponSpeech를 주력, Zeroth-Korean을 out-of-domain test source로 두는 것이 좋다. RIR은 SLR28과 실제 glass-recorded RIR 또는 noise를 병행한다. [AI Hub 한국어 자유대화 음성](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=realm&dataSetSn=123&utm_source=chatgpt.com) [OpenSLR SLR40](https://us.openslr.org/40/?utm_source=chatgpt.com) [OpenSLR SLR28](https://www.openslr.org/28/?utm_source=chatgpt.com)

- **speaker split은 반드시 disjoint하게 한다.**
  - train, validation, test 사이 speaker를 겹치지 않게 해야 한다. 그렇지 않으면 separator가 enrollment conditioning 대신 training speaker identity를 암기해 zero-shot target-speaker 성능을 과대평가할 수 있다. 이 항목은 TSE가 unseen target speaker generalization을 요구한다는 task 정의에 따른 **실험 설계 원칙**이다. [WeSep 논문](https://arxiv.org/abs/2409.15799?utm_source=chatgpt.com)

- **각 test sample에는 네 waveform을 저장한다.**
  - clean target ground truth
  - raw mixture
  - TSE output
  - optional bypass 또는 blended output

  이렇게 해야 raw versus TSE versus adaptive gating을 정확히 비교할 수 있다.

- **핵심 metric은 condition별로 분리한다.**
  - overlap에서는 SI-SDRi, Qwen3-ASR CER, non-target leakage를 측정한다.
  - clean에서는 SI-SDR보다 `CER delta = CER(TSE) - CER(raw)`와 target energy deletion을 우선한다.
  - noise에서도 CER delta와 target speaker similarity를 본다.
  - target absent sample을 별도로 만들고 output RMS, false target activity, CAM++ target similarity를 측정한다.

  REAL-TSE가 separation quality 외에 TER, speaker similarity, target activity를 동시에 평가하는 이유와 같은 구조다. [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

- **첫 번째 acceptance criterion은 평균 SI-SDRi가 아니다.**
  - clean CER regression이 통계적으로 거의 없어야 한다.
  - non-speech noise CER regression 역시 거의 없어야 한다.
  - overlap CER은 raw 대비 명확히 줄어야 한다.

  VoiceFilter-Lite가 실제 production frontend에서 채택한 "harmless on normal conditions, helpful on overlap" 기준이 이 문제에 더 적합하다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323)

- **두 번째 acceptance criterion은 latency와 resource다.**
  - utterance mode에서는 3초, 5초, 10초 waveform에 대해 CPU 1 core, CPU 4 core, shared GPU에서 p50, p95 wall time과 peak memory를 잰다.
  - 목표가 "수초 발화를 수백 ms에 처리"라면 5초 utterance 기준 RTF 0.1 이하를 첫 목표로 잡는 것이 실용적이다. 이 수치는 논문 기준이 아니라 현재 서비스 요구에서 도출한 **내부 목표값 제안**이다.
  - streaming은 40 ms, 80 ms, 160 ms chunk를 각각 시험하고 algorithmic latency, RTF, boundary artifact, CER을 측정한다. VoxLock도 chunk size가 CPU throughput과 latency를 직접 trade-off하는 결과를 공개하고 있다. [VoxLock 저장소](https://github.com/arbazsiddiqui/voxlock?utm_source=chatgpt.com)

- **CAM++ 실험은 별도 ablation으로 둔다.**
  - baseline TSE native speaker encoder
  - CAM++ embedding plus learned adapter
  - CAM++ embedding으로 separator 전체 fine-tuning
  - USEF contextual enrollment

  네 조건을 같은 mixtures에서 비교한다.
  raw CAM++ vector를 pretrained native-embedding checkpoint에 바로 넣은 결과는 참고용 negative control로만 둔다.

- **현재 서버 pipeline에 넣을 최종 형태는 다음 구조를 권한다.**
  - Silero VAD가 coarse utterance를 만든다.
  - CAM++이 target likelihood를 계산한다.
  - clean target 단독으로 판단되면 TSE를 bypass한다.
  - overlap 또는 speaker uncertainty가 높으면 TSE를 실행한다.
  - TSE output을 CAM++으로 다시 검사한다.
  - target similarity가 낮거나 output energy가 비정상적으로 작으면 raw 또는 softly blended signal로 fallback한다.
  - 최종 waveform 하나만 Qwen3-ASR에 전달한다.

  이 구조는 VoiceFilter-Lite의 adaptive suppression, Target Confusion의 post-verification, USED와 REAL-TSE의 activity-aware extraction에서 공통적으로 확인되는 실패 방지 원리를 현재 구성에 맞게 단순화한 것이다. [VoiceFilter-Lite](https://arxiv.org/abs/2009.04323) [Target Confusion 논문](https://arxiv.org/abs/2204.01355?utm_source=chatgpt.com) [USED 논문](https://arxiv.org/abs/2309.10674?utm_source=chatgpt.com) [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

- **최종 선택 기준은 다음 순서가 적합하다.**
  - 첫째, clean과 noise CER을 망가뜨리지 않는가.
  - 둘째, overlap Korean CER을 의미 있게 줄이는가.
  - 셋째, same-gender와 target-absent에서 catastrophic failure가 없는가.
  - 넷째, utterance mode p95 latency가 현재 serving budget에 들어오는가.
  - 다섯째, 그 뒤에 SI-SDRi를 본다.

  최신 TSE 연구 흐름은 이미 순수 SI-SDR leaderboard보다 실제 ASR intelligibility와 real-world target activity를 더 중요하게 평가하는 방향으로 이동하고 있다. [Streaming TSE 품질과 명료도 논문](https://arxiv.org/abs/2607.10191?utm_source=chatgpt.com) [REAL-TSE 논문](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)

## 출처

- [VoiceFilter-Lite: Streaming Targeted Voice Separation for On-Device Speech Recognition](https://arxiv.org/abs/2009.04323)
- [WeSep: A Scalable and Flexible Toolkit Towards Generalizable Target Speaker Extraction](https://arxiv.org/abs/2409.15799?utm_source=chatgpt.com)
- [USEF-TSE: Universal Speaker Embedding Free Target Speaker Extraction](https://arxiv.org/abs/2409.02615)
- [REAL-TSE Challenge](https://real-tse.github.io/challenge/?utm_source=chatgpt.com)
- [VoiceFilter: Targeted Voice Separation by Speaker-Conditioned Spectrogram Masking](https://arxiv.org/abs/1810.04826?utm_source=chatgpt.com)
- [SpeakerBeam: Speaker Aware Neural Network for Target Speaker Extraction in Speech Mixtures | IEEE Journals & Magazine | IEEE Xplore](https://ieeexplore.ieee.org/abstract/document/8736286?utm_source=chatgpt.com)
- [Improving speaker discrimination of target speech extraction with time-domain SpeakerBeam](https://arxiv.org/abs/2001.08378?utm_source=chatgpt.com)
- [SpEx+: A Complete Time Domain Speaker Extraction Network](https://arxiv.org/abs/2005.04686)
- [DPCCN: Densely-Connected Pyramid Complex Convolutional Network for Robust Speech Separation And Extraction](https://arxiv.org/abs/2112.13520)
- [USED: Universal Speaker Extraction and Diarization](https://arxiv.org/abs/2309.10674?utm_source=chatgpt.com)
- [DENSE: Dynamic Embedding Causal Target Speech Extraction](https://arxiv.org/abs/2409.06136)
- [Towards Streaming Target Speaker Extraction via Chunk-wise Interleaved Splicing of Autoregressive Language Model](https://arxiv.org/abs/2604.19635?utm_source=chatgpt.com)
- [SLT 2026 REAL-TSE Challenge: Real-world Target Speaker Extraction from Conversational Recordings](https://arxiv.org/abs/2607.15198?utm_source=chatgpt.com)
- [Target Confusion in End-to-end Speaker Extraction: Analysis and Approaches](https://arxiv.org/abs/2204.01355?utm_source=chatgpt.com)
- [AN AUDIO-QUALITY-BASED MULTI-STRATEGY APPROACH FOR TARGET SPEAKER](https://arxiv.org/pdf/2401.03697?utm_source=chatgpt.com)
- [Target Speaker ASR with Whisper](https://arxiv.org/abs/2409.09543?utm_source=chatgpt.com)
- [Speaker Targeting via Self-Speaker Adaptation for Multi-talker ASR](https://arxiv.org/abs/2506.22646?utm_source=chatgpt.com)
- [Noise-Robust Target-Speaker Voice Activity Detection Through Self-Supervised Pretraining](https://arxiv.org/abs/2501.03184?utm_source=chatgpt.com)
- [Target-Speaker Voice Activity Detection: a Novel Approach for Multi-Speaker Diarization in a Dinner Party Scenario](https://arxiv.org/abs/2005.07272?utm_source=chatgpt.com)
- [GitHub - wenet-e2e/wesep: Target Speaker Extraction Toolkit - GitHub](https://github.com/wenet-e2e/WeSep?utm_source=chatgpt.com)
- [GitHub - REAL-TSE/wesep-real-tse - GitHub](https://github.com/REAL-TSE/wesep-real-tse?utm_source=chatgpt.com)
- [GitHub - ZBang/USEF-TSE - GitHub](https://github.com/ZBang/USEF-TSE?utm_source=chatgpt.com)
- [speakerbeam/README.md at main - BUTSpeechFIT/speakerbeam - GitHub](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/README.md?utm_source=chatgpt.com)
- [speakerbeam/LICENSE.txt at main - BUTSpeechFIT/speakerbeam - GitHub](https://github.com/BUTSpeechFIT/speakerbeam/blob/main/LICENSE.txt?utm_source=chatgpt.com)
- [espnet/egs2/TEMPLATE/enh1/enh.sh at master - espnet/espnet - GitHub](https://github.com/espnet/espnet/blob/master/egs2/TEMPLATE/enh1/enh.sh?utm_source=chatgpt.com)
- [espnet/README.md at master - espnet/espnet - GitHub](https://github.com/espnet/espnet/blob/master/README.md?utm_source=chatgpt.com)
- [asteroid/LICENSE at master - asteroid-team/asteroid - GitHub](https://github.com/asteroid-team/asteroid/blob/master/LICENSE?utm_source=chatgpt.com)
- [speechbrain/pyproject.toml at develop - speechbrain/speechbrain - GitHub](https://github.com/speechbrain/speechbrain/blob/develop/pyproject.toml?utm_source=chatgpt.com)
- [GitHub - lucadellalib/ts-asr: Target speaker automatic speech recognition (TS-ASR) - GitHub](https://github.com/lucadellalib/ts-asr?utm_source=chatgpt.com)
- [ClearerVoice-Studio/clearvoice/pyproject.toml at main - modelscope/ClearerVoice-Studio - GitHub](https://github.com/modelscope/ClearerVoice-Studio/blob/main/clearvoice/pyproject.toml?utm_source=chatgpt.com)
- [ClearerVoice-Studio/README.md at main - modelscope/ClearerVoice-Studio - GitHub](https://github.com/modelscope/ClearerVoice-Studio/blob/main/README.md?utm_source=chatgpt.com)
- [GitHub - arbazsiddiqui/voxlock: The best performing voice isolator there is. Keeps the caller's voice and removes the other voices in the room before speech-to-text hears them. Open source, streaming, runs on CPU and in the browser. pip install voxlock - GitHub](https://github.com/arbazsiddiqui/voxlock?utm_source=chatgpt.com)
- [VoxLock: Target-Speaker Extraction for Voice Agents Without an Enrollment Step](https://arxiv.org/abs/2610.40727?utm_source=chatgpt.com)
- [AI Hub 한국어 자유대화 음성](https://aihub.or.kr/aihubdata/data/view.do?aihubDataSe=realm&dataSetSn=123&utm_source=chatgpt.com)
- [AI Hub 이용 정책](https://www.aihub.or.kr/intrcn/guid/usagepolicy.do?currMenu=151&topMenu=105&utm_source=chatgpt.com)
- [OpenSLR SLR40](https://us.openslr.org/40/?utm_source=chatgpt.com)
- [OpenSLR SLR28](https://www.openslr.org/28/?utm_source=chatgpt.com)
- [Breaking the Quality--Intelligibility Trade-off in Streaming Target Speaker Extraction via Deep-Feature-Anchored Preference Optimization](https://arxiv.org/abs/2607.10191?utm_source=chatgpt.com)
