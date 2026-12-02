.PHONY: build dev

CARGO_FEATURE_ARGS = $(if $(CARGO_FEATURES),--features $(CARGO_FEATURES))
TAURI_BUILD_ARGS ?=

build: check-imports
	cargo tauri build $(CARGO_FEATURE_ARGS) $(TAURI_BUILD_ARGS)

dev: check-imports
	cargo tauri dev $(CARGO_FEATURE_ARGS)
