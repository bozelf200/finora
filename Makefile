.PHONY: test js-test rust-test rust-run docker-build docker-test docker-ui mac-app win-app android-apk ios-setup ios-ipa

rust-test:
	cd backend-rust && cargo test

rust-run:
	FINANCE_FRONTEND_DIST=frontend/static FINANCE_DB_PATH=data/finance-os.sqlite cargo run --manifest-path backend-rust/Cargo.toml

js-test:
	node --test frontend/tests/*.test.mjs

test: js-test rust-test

mac-app:
	cd tauri-app && SDKROOT=/Applications/Xcode.app/Contents/Developer/Platforms/MacOSX.platform/Developer/SDKs/MacOSX.sdk npx tauri build --bundles app

win-app:
	cd tauri-app && npx tauri build --bundles msi,nsis

android-apk:
	cd tauri-app && JAVA_HOME=/opt/homebrew/opt/openjdk@17 ANDROID_HOME=$(HOME)/Library/Android/sdk NDK_HOME=$(HOME)/Library/Android/sdk/ndk/26.3.11579264 npx tauri android build --apk --debug --target aarch64

ios-setup:
	chmod +x scripts/setup-ios.sh && ./scripts/setup-ios.sh

ios-ipa:
	chmod +x scripts/setup-ios.sh scripts/build-ios-ipa.sh && ./scripts/build-ios-ipa.sh

docker-build:
	docker build -t finance-os .

docker-test:
	cd backend-rust && cargo test

docker-ui:
	docker build -t finance-os .
	docker run --rm --name finance-os-ui --env-file .env -p 127.0.0.1:3000:3000 -v $(PWD)/data:/app/data finance-os
