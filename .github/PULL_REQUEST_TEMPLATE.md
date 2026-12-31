## Summary

<!-- Briefly describe what changed and why. -->

## Affected Areas

- [ ] Desktop / Web UI (`frontend/static/`)
- [ ] Mobile UI (`frontend/static/mobile.js`, `mobile.css`)
- [ ] Rust backend (`backend-rust/`)
- [ ] Mobile core engine (`finora-core/`)
- [ ] Tauri native shell / Windows / Android / iOS (`tauri-app/`, `scripts/`)
- [ ] Docs / Workflows (`docs/`, `README*.md`, `.github/`)

## Verification

- [ ] `node --input-type=module --check` passed on edited JS files (`i18n.js`, `app.js`, `mobile.js`)
- [ ] `?v=` cache-buster matches across `index.html`, `app.js`, and `mobile.js` (if frontend changed)
- [ ] Added/updated EN, 简体中文 (`zh-CN`), and Nederlands (`nl`) strings in `frontend/static/i18n.js` (if UI text changed)
- [ ] `cargo test --manifest-path backend-rust/Cargo.toml` passed (if backend changed)
- [ ] `cargo test --manifest-path finora-core/Cargo.toml` passed (if mobile core changed)
- [ ] No secrets, `.master.key`, `*.sqlite*`, `*.pem`, `*.fosbak`, `data/`, `build/`, or Apple Team IDs committed

## Screenshots (required for UI changes)

<!-- Attach before/after screenshots for desktop or mobile UI changes. -->
