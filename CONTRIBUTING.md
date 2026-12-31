# Contributing to Finora

Welcome! Finora is a local-first, privacy-focused personal finance workspace built with **Rust (`axum` + `rusqlite`/SQLCipher)**, a zero-dependency **HTML/CSS/ES module** frontend, and **Tauri v2** for macOS, Windows, Android, and iOS.

## Pull Request Rules

`main` is protected. Direct pushes from collaborators are blocked — all changes go through a Pull Request:

1. Fork or create a branch (`feat/...`, `fix/...`, `docs/...`, `chore/...`).
2. Keep each PR focused on a single topic.
3. All **CI checks** (`frontend-and-scripts` and `rust-tests`) must pass.
4. At least **1 approving review** from a code owner (`@bozelf200`) is required.
5. All review conversations must be resolved.
6. PRs are merged via **Squash & Merge** (branches auto-delete after merge).

## Where to Make Common Changes

| What you want to change | Where to edit |
| --- | --- |
| Desktop / web UI & workflows | `frontend/static/app.js`, `frontend/static/cobalt.css`, `frontend/static/index.html` |
| Mobile UI (Android & iOS) | `frontend/static/mobile.js`, `frontend/static/mobile.css` |
| UI text / translations (EN, 简体中文, NL) | `frontend/static/i18n.js` (**add all 3 locales**) |
| Backend REST API & business logic | `backend-rust/src/routes.rs`, `backend-rust/src/db.rs`, `backend-rust/src/wealth.rs`, etc. |
| Bank / broker integrations | `backend-rust/src/integrations.rs` |
| SQLCipher vaults / recovery / auth | `backend-rust/src/vault.rs`, `backend-rust/src/auth.rs`, `backend-rust/src/crypto.rs` |
| LAN sync & TLS certificates | `backend-rust/src/sync.rs`, `backend-rust/src/lan.rs`, `backend-rust/src/tls.rs`, `backend-rust/src/discovery.rs` |
| Local MCP server (opt-in AI tools) | `backend-rust/src/mcp.rs` + `docs/mcp.md` |
| Mobile offline SQLite & sync engine | `finora-core/src/lib.rs` |
| Desktop Tauri shell (Windows/macOS menus, popups, Touch ID) | `tauri-app/src-tauri/src/lib.rs`, `tauri-app/src-tauri/tauri.conf.json` |
| Mobile networking & TLS pinning | `tauri-app/src-tauri/src/mobile_net.rs` |
| iOS native bridge (QR scanner & Face ID) | `tauri-app/src-tauri/ios-native/FinoraNativeBridge.swift`, `scripts/setup-ios.sh` *(never edit only gitignored `gen/apple/`)* |
| iOS icons | `tauri-app/src-tauri/icons/ios/` *(full-bleed opaque RGB, no alpha corners)* |
| Static Enable Banking callback/privacy pages | `pages/` |
| Windows CI build | `.github/workflows/windows-build.yml` |

## Important Invariants (Please Don't Break These)

1. **Zero secrets or personal data in git**: never commit `data/`, `.master.key`, `.env`, `*.sqlite*`, `*.fosbak`, `*.pem`, `*.p12`, `build/`, `gen/`, or Apple `DEVELOPMENT_TEAM` IDs.
2. **Cache-buster sync**: when editing files in `frontend/static/`, bump `?v=X.Y.Z` identically across `index.html`, `app.js`, and `mobile.js`. CI fails if they drift apart.
3. **Trilingual UI**: add new user-facing strings to English, `zh-CN`, and `nl` in `frontend/static/i18n.js`. Non-Chinese locales show brand `Finora`; Chinese shows `财序 · Finora`.
4. **Financial math rules**:
   - Receivables/loans are excluded from `gross_assets` and `net_worth`.
   - `is_loan` splits and linked repayments are excluded from spending/income totals.
   - Auto-synced bank transaction amounts are strictly read-only on mobile.
   - Manual entries are prohibited on auto-synced bank accounts.
   - Do not auto-seed a phantom `Main Account` on fresh mobile installs.
5. **Security & privacy defaults**:
   - Desktop binds strictly to `127.0.0.1:17420`; LAN sync (`17421`) and MCP (`17422`) stay **OFF by default**.
   - Keep the LAN TLS certificate stable across IP changes (mobile clients pin the SHA-256 `cert_fp`).
   - Do not bypass TLS pin verification silently.

## Local Setup & Pre-PR Checks

```bash
# 1. Run backend & mobile core tests
make test
cargo test --manifest-path finora-core/Cargo.toml

# 2. Validate frontend ES modules
node --input-type=module --check < frontend/static/i18n.js
node --input-type=module --check < frontend/static/app.js
node --input-type=module --check < frontend/static/mobile.js

# 3. Validate shell scripts
bash -n scripts/setup-ios.sh
bash -n scripts/build-ios-ipa.sh

# 4. Run locally in browser (no Tauri build needed for most UI/API work)
make rust-run   # http://127.0.0.1:3000
```

## Platform Guides

- **Local MCP Server**: [docs/mcp.md](docs/mcp.md)
- **iOS Build & Install (Users & AI Agents)**: [docs/ios-install.md](docs/ios-install.md)
- **macOS / Windows / Android builds**: `make mac-app`, `make win-app`, `make android-apk`
