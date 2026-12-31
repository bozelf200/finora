# AGENTS.md — AI Contributor Guide for Finora

Read [CONTRIBUTING.md](CONTRIBUTING.md) first for the full repo map, PR rules, and domain invariants.

## Key Architecture Facts

- **Backend**: `backend-rust/` (`axum` + `tokio` + `rusqlite`/SQLCipher + `rustls`). Tests: `cargo test --manifest-path backend-rust/Cargo.toml`.
- **Mobile core**: `finora-core/` (trimmed offline SQLite + LWW sync + conflicts; no MCP, HTTP listener, or bank keys). Tests: `cargo test --manifest-path finora-core/Cargo.toml`.
- **Frontend**: zero-dependency vanilla ES modules in `frontend/static/` (`app.js`, `mobile.js`, `i18n.js`, `cobalt.css`, `mobile.css`, `index.html`). No bundler!
- **Tauri v2 shell**: `tauri-app/src-tauri/` embeds `backend-rust` on desktop and `finora-core` on Android/iOS.
- **Gitignored generated dirs**: `tauri-app/src-tauri/gen/` is NOT tracked. For iOS native code edits, edit `tauri-app/src-tauri/ios-native/FinoraNativeBridge.swift` and `scripts/setup-ios.sh` (see [docs/ios-install.md](docs/ios-install.md)).

## Mandatory Rules Before Opening a PR

1. Keep `?v=X.Y.Z` **identical** across `frontend/static/index.html`, `frontend/static/app.js`, and `frontend/static/mobile.js`.
2. Validate JS with `node --input-type=module --check < frontend/static/{i18n,app,mobile}.js`.
3. Update all 3 locales (`en`, `zh-CN`, `nl`) in `frontend/static/i18n.js` for any new UI text. Brand name: `Finora` (non-Chinese) / `财序 · Finora` (Chinese).
4. Run `cargo test` for any crate you modify (`backend-rust`, `finora-core`) and `cargo check --manifest-path tauri-app/src-tauri/Cargo.toml` for Tauri shell edits.
5. For UI changes, visually verify rendered screenshots (light & dark mode if relevant) and attach them to the PR.
6. Never commit `data/`, `.master.key`, `.env`, `*.sqlite*`, `*.fosbak`, `*.pem`, `build/`, `gen/`, or Apple Team IDs / device UDIDs.
7. Never weaken security defaults (loopback-first bind, LAN/MCP off by default, TLS cert-pin checks, SQLCipher isolation, strict CSP).
