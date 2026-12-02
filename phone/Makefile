.PHONY: phone-android-init phone-android-build phone-ios-init phone-ios-build

phone-android-init: check-imports
	cargo tauri android init --ci --skip-targets-install

phone-android-build: phone-android-init
	cargo tauri android build --debug --apk --target aarch64

phone-ios-init: check-imports
	cargo tauri ios init --ci --skip-targets-install

phone-ios-build: phone-ios-init
	cargo tauri ios build --debug --target aarch64-sim --no-sign
