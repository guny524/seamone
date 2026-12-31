.PHONY: test-speech lint-speech compare-voices compare-voice-spans measure-vad measure-vad-coverage test-vad-input test-voice-spans test-speech-models

SPEECH_RUNTIME = -p seamone-runtime --features seamone-asr/speech-analysis

BOUNDARY_TARGETS = bench-asr-boundaries bench-asr-boundaries-union bench-asr-boundaries-union-8s
.PHONY: bench-asr bench-asr-regions $(BOUNDARY_TARGETS) compare-vad-gain test-bench-asr lint-bench-asr

BENCH_ASR = -p seamone-runtime --example bench_asr
BENCH_FEATURES = $(if $(filter whisper-small,$(ENGINE)),--features bench-whisper,$(if $(strip $(VAD)),--features bench-vad))

bench-asr:
	@set -e; \
	if test -z "$$AUDIO_DIR"; then \
		git_dir="$$(git rev-parse --path-format=absolute --git-common-dir)"; \
		AUDIO_DIR="$${git_dir%/*}/.tmp/hf/seamone_eval/fleurs_ko"; \
	fi; \
	cargo run --quiet --locked --release $(BENCH_ASR) $(BENCH_FEATURES) -- \
		"$$ENGINE" "$${DEVICE-cpu}" "$${THREADS-1}" "$$MODEL" "$$VAD" "$$AUDIO_DIR"

bench-asr-regions:
	@cargo run --quiet --locked --release $(BENCH_ASR) $(BENCH_FEATURES) -- \
		"$$ENGINE" "$${DEVICE-cpu}" "$${THREADS-1}" "$$MODEL" "$$VAD" "$$AUDIO" --regions "$$LABELS" | \
		PYTHONPATH=../../model_eval uv run --project ../../model_eval --no-sync \
		python -m seamone_research.bench_vad --labels "$$LABELS"

$(BOUNDARY_TARGETS):
	@cargo run --quiet --locked --release $(BENCH_ASR) $(BENCH_FEATURES) -- \
		"$$ENGINE" "$${DEVICE-cpu}" "$${THREADS-1}" "$$MODEL" "$$VAD" "$$AUDIO" --$(patsubst bench-asr-%,%,$@) | \
		PYTHONPATH=../../model_eval uv run --project ../../model_eval --no-sync \
		python -m seamone_research.bench_boundaries --labels "$$LABELS"

compare-vad-gain:
	@cargo run --quiet --locked --release $(BENCH_ASR) --features bench-vad -- \
		--compare-gain "$$VAD" "$$AUDIO" "$$LABELS"

test-bench-asr:
	cargo test --locked $(BENCH_ASR)
	cargo test --locked $(BENCH_ASR) --features bench-whisper

lint-bench-asr:
	cargo clippy --locked $(BENCH_ASR) -- -D warnings
	cargo clippy --locked $(BENCH_ASR) --features bench-whisper -- -D warnings

test-speech: test-vad-input
	cargo test -p seamone-asr --features whisper
	cargo test -p seamone-runtime --lib --features desktop-whisper

lint-speech: lint-bench-asr
	cargo clippy --locked $(SPEECH_RUNTIME) --all-targets -- -D warnings
	cargo clippy --locked -p seamone-asr --all-targets --features whisper -- -D warnings

compare-voices:
	@cargo run --quiet --locked $(SPEECH_RUNTIME) --example compare_voices -- "$$MODEL" "$$QUERY" "$$REFERENCE"

compare-voice-spans:
	@cargo run --quiet --locked $(SPEECH_RUNTIME) --example compare_voices -- --by-span "$$VAD" "$$MODEL" "$$AUDIO" "$$REFERENCE"

measure-vad:
	@cargo run --quiet --locked $(SPEECH_RUNTIME) --example measure_vad -- "$$MODEL" "$$AUDIO"

measure-vad-coverage:
	@cargo run --quiet --locked $(SPEECH_RUNTIME) --example measure_vad -- "$$MODEL" "$$AUDIO" --regions "$$REGIONS"

test-vad-input:
	cargo test --locked $(SPEECH_RUNTIME) --example measure_vad --example compare_voices

test-voice-spans:
	@set -eu; \
	vad="$$($(MAKE) -s --no-print-directory measure-vad MODEL="$$SEAMONE_VAD" AUDIO="$$SEAMONE_SPEECH_WAV")"; \
	scores="$$($(MAKE) -s --no-print-directory compare-voice-spans VAD="$$SEAMONE_VAD" MODEL="$$SEAMONE_CAMPLUS" AUDIO="$$SEAMONE_SPEECH_WAV" REFERENCE="$$SEAMONE_SPEECH_WAV")"; \
	printf '%s\n%s\n' "$$vad" "$$scores"; \
	samples="$$(printf '%s\n' "$$vad" | awk -F '[ =]' '/^input_samples=/ {print $$2}')"; \
	selected="$$(printf '%s\n' "$$vad" | awk -F '[ =]' '/^input_samples=/ {print $$4}')"; \
	coverage="$$(printf '\357\273\2770 %s\r\n' "$$samples" | $(MAKE) -s --no-print-directory measure-vad-coverage MODEL="$$SEAMONE_VAD" AUDIO="$$SEAMONE_SPEECH_WAV" REGIONS=/dev/stdin)"; \
	printf '%s\n' "$$coverage" | grep -Fxq "region_start=0 region_end=$$samples kept_samples=$$selected" || { echo "녹음 전체를 기준으로 센 샘플 수가 감지기가 고른 샘플 수와 다릅니다" >&2; exit 1; }; \
	expected="$$(printf '%s\n' "$$vad" | awk '/^start_sample=/ { print $$1, $$2 }')"; \
	actual="$$(printf '%s\n' "$$scores" | awk '/^start_sample=/ { print $$1, $$2 }')"; \
	if test -z "$$expected" || test "$$expected" != "$$actual"; then echo "발화 감지와 화자 비교의 구간이 없거나 일치하지 않습니다" >&2; exit 1; fi; \
	printf '%s\n' "$$scores" | grep -Eq '^start_sample=[0-9]+ end_sample=[0-9]+ cosine_distance=[0-9]+\.[0-9]+$$' || { echo "화자 거리를 계산한 구간이 없습니다" >&2; exit 1; }

test-speech-models: test-vad-input test-voice-spans test-bench-asr
	$(MAKE) compare-voices MODEL="$$SEAMONE_CAMPLUS" QUERY="$$SEAMONE_SPEECH_WAV" REFERENCE="$$SEAMONE_SPEECH_WAV"
	env -u SEAMONE_BUNDLE_SILERO cargo test --locked -p seamone-asr --features speech-analysis --test speech_models -- --ignored --nocapture
	env -u SEAMONE_BUNDLE_SILERO cargo test --locked -p seamone-asr --lib --features whisper detector_ -- --include-ignored
	$(MAKE) lint-speech SEAMONE_BUNDLE_SILERO="$$SEAMONE_VAD"
	SEAMONE_BUNDLE_SILERO="$$SEAMONE_VAD" cargo test --locked -p seamone-asr --lib --features whisper detector_ -- --include-ignored
