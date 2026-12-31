<div align="center">

<img src="frontend/static/logo.svg" alt="Finora logo" width="88" height="88" />

# Finora

**Local-first, encrypted personal finance workspace for macOS, Windows, Android & iOS**

[![Release](https://img.shields.io/badge/release-v0.3.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/finora/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/finora/releases)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20Tauri%202-2563eb?style=flat-square&logo=windows)](https://github.com/bozelf200/finora/releases)
[![Android](https://img.shields.io/badge/Android-Offline%20%7C%20Tauri%202-0f766e?style=flat-square&logo=android)](https://github.com/bozelf200/finora/releases)
[![iOS](https://img.shields.io/badge/iOS-Offline%20%7C%20Tauri%202-334155?style=flat-square&logo=apple)](docs/ios-install.md)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLCipher-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-SQLCipher%20AES--256%20%C2%B7%20X25519-0f766e?style=flat-square)](#security-architecture)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#local-mcp-server)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

**English** · [简体中文](README.zh-CN.md) · [Nederlands](README.nl.md)

</div>

---

**Finora** is a local-first, privacy-focused personal finance application powered by a **Rust (`axum` + `tokio` + `rusqlite`)** engine and a zero-dependency **Cobalt Studio** interface. Your ledger stays encrypted on your own device — zero cloud accounts, zero telemetry, zero hardcoded rules.

## Highlights

- **Cashflow, budgets & analytics:** customizable monthly cycle start day (1–28), month stepper & popover picker, custom date ranges, category CRUD (with safe target-category reassignment on delete), percentage-tolerance recurring floor, atomic split transactions & loans/receivables (excluded from net worth & spending), generic **auto-transfer rules** with balance-conserving mirroring, **trip/event isolation** with PDF reports, **savings goals / sinking funds**, and interactive SVG charts (income vs. spend & net trend, category donut with drill-down popup & multi-month trends, top merchants, daily rhythm).
- **Investments, Wealth & FIFO tax foundation:** dedicated top-level **Investments** tab with 100% local daily snapshots (`Stacked` / `Overlay` / `Return %`), **By holding | By account | By class** toggle & multi-account filter bar (includes native & external `position` assets); multi-asset **Wealth** trend with **liabilities plotted below €0**, deduplicated cash snapshots by `account_id`, target allocation & rebalancing drift, ECB daily FX sync, and `investment_events` FIFO realized gains, dividends, and withholding tax summaries.
- **Direct connectors (verified live before saving):**
  - **Enable Banking** — **3-step guided bank-linking wizard** (31 EU/EEA countries → searchable bank → details), **native in-app authorization window** with auto-capture & inline success/error feedback, RS256 OAuth, per-account **Pause/Resume sync**, 0-account warning, and already-configured provider cards disabled.
  - **eToro** — read-only USD→EUR portfolio sync with live credential verification.
  - **Trading 212** — read-only portfolio sync for Invest and Stocks ISA accounts.
  - **OKX** — read-only sync of trading, funding and earn balances for European accounts.
  - **Bitvavo** — read-only sync of balances, valued in euros.
  - **DEGIRO and BUX** — holdings from their CSV export (neither offers an official API).
  - **Idempotent CSV import** — built-in format guide + downloadable sample CSV + preview + SHA-256 deduplication.
- **Local MCP Server (opt-in):** connect Claude Desktop, Cursor, or your own AI tools privately via `127.0.0.1:17422/mcp` (**OFF by default**) with **per-tool toggle switches** (9 core read-only tools always on when enabled; 8 optional read/write/external-asset tools individually toggled).
- **Native macOS desktop UX:** embedded Rust backend (`127.0.0.1:17420`), overlay titlebar, keyboard shortcuts (`⌘1–⌘5`, `⌘N`, `⌘R`, `⌘L`), Light/Dark mode, global **Hide Amounts** privacy toggle, server-enforced idle auto-lock, and **native Touch ID + Keychain unlock**.
- **Standalone Android offline-first client:** powered by trimmed `finora-core` SQLite (no MCP, HTTP listener, or bank keys on device) with LAN push/pull sync, TLS SHA-256 pin verification, conflict resolution sheets, and a full **Apple HIG mobile redesign** (translucent 5-tab bar, inset grouped cards, swipeable bottom sheets, Light/Dark modes).
- **Trilingual UI:** instant switching between **English**, **简体中文**, and **Nederlands** (shows `Finora` in non-Chinese locales and `财序 · Finora` in Chinese).

## Security Architecture

| Layer | Implementation |
| --- | --- |
| At-rest credential encryption | `AES-256-GCM` with AAD binding (`table:column:row_id`) & `Zeroizing` RAM buffers |
| Key management | `FINANCE_MASTER_KEY`, `FINANCE_PASSPHRASE` (Argon2id), or auto-generated `0600` `.master.key` |
| Backups (`.fosbak`) | **v2** X25519 ephemeral ECDH + HKDF-SHA256 + AES-256-GCM (private key never stored on server); **v1** Argon2id passphrase compatibility |
| Auth & MFA | Argon2id password hashing, SHA-256 session tokens, RFC 6238 TOTP (offline SVG QR), 8 single-use recovery codes, brute-force lockout |
| Screen lock & Touch ID | Server-enforced `is_locked`, idle auto-lock, native macOS `LocalAuthentication` + Keychain (only SHA-256 token hash in DB) |
| Isolated SQLCipher vaults | Per-user isolated **SQLCipher AES-256** whole-DB encrypted SQLite vaults (`0600`) with vendored OpenSSL, lossless migration (`POST /api/vault/encrypt-db`), silent-takeover guard (`409 Conflict`), `password` (Argon2id + **offline 256-bit Recovery Key** reset/rotate/verify) or `managed` (Touch ID) mode — **no BYOK clutter** |
| Networking | Loopback-first (`127.0.0.1:17420`). Optional LAN sync (`0.0.0.0:17421`, **OFF by default**) serves self-signed ECDSA P-256 **TLS 1.2/1.3** (`HSTS` + `; Secure` cookies), refuses to start without auth, blocks network/MCP admin routes (`403 Forbidden`), embeds SHA-256 `cert_fp` in mDNS & QR |
| Hardening | Strict CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, `no-store`, no wildcard `Access-Control-Allow-Credentials` |

## Local MCP Server

Toggle **Settings → MCP** to expose a private, loopback-only **Model Context Protocol (JSON-RPC 2.0)** server on `http://127.0.0.1:17422/mcp` for Claude Desktop, Cursor, and custom AI workflows:

- **Closed by default** — port `17422` is not opened until you enable it.
- **Bearer token auth** — only the SHA-256 hash is persisted in `mcp.json` (`0600`); plaintext token is shown once on enable/rotate.
- **17 tools with per-tool toggles:**
  - *Core summary & guide (9 tools, always on when MCP is enabled):* `get_usage_guide`, `get_financial_summary`, `get_budget_status`, `get_savings_goals`, `get_wealth_overview`, `get_monthly_trends`, `list_categories`, `list_accounts`, `list_external_assets`
  - *Individual transactions (2 optional toggles, default OFF):* `list_transactions`, `list_uncategorized_transactions`
  - *Write actions (4 optional toggles, default OFF):* `categorize_transaction`, `categorize_transactions_batch`, `create_category_rule`, `update_transaction_flags` (`is_recurring`, `is_transfer`, `category_id`, `note`)
  - *External assets (2 optional toggles, default OFF):* `import_external_assets`, `clear_external_assets` — isolated `external_assets` table grouped by account (explicit `kind`: `position` | `cash` | `liability`) tagged `source = 'external'`, with `dry_run` preview and per-account or one-click clear

Credentials, passwords, backup keys, and IBANs are never exposed by any MCP tool. See [docs/mcp.md](docs/mcp.md) for client JSON configs, recommended workflows, and prompt templates.

## Enable Banking Setup

No Cloudflare account, custom domain, or tunnel is required. Finora ships open-source static GitHub Pages URLs (`pages/`):

<p align="center">
  <a href="pages/enable-banking-guide.png">
    <img src="pages/enable-banking-guide.png" alt="Annotated Enable Banking application setup guide" width="100%" />
  </a>
</p>

1. Open the Enable Banking Control Panel → **API Applications** → **Add a new application**.
2. Select **Production** (free personal Restricted Mode for real banks).
3. Keep **Generate in the browser (using SubtleCrypto) and export private key** selected.
4. Fill in:
   - **Allowed redirect URLs:** `https://bozelf200.github.io/finora/callback.html`
   - **Email for data protection matters:** your own email address
   - **Privacy URL:** `https://bozelf200.github.io/finora/privacy.html`
   - **Terms URL:** `https://bozelf200.github.io/finora/terms.html`
5. Click **Register**, save the downloaded `<UUID>.pem` private key (shown only once), copy the **Application ID (UUID)** into **Finora → Settings → Connections → Enable Banking**, and click **Activate by linking accounts** in Enable Banking.
6. If your browser does not automatically jump back to Finora, click **Paste code** and paste the code or full callback URL.

## Download & Quick Start

- **macOS (Recommended):** download `Finora_0.3.0_aarch64.dmg` from [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0), drag **Finora.app** to **Applications**, and launch.
  > **Note:** Unsigned local builds may require right-click → **Open** (or `xattr -cr /Applications/Finora.app`) on first launch.
- **Windows:** download `Finora_0.3.0_x64-setup.exe` or `Finora_0.3.0_x64_en-US.msi` from [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0).
- **Android:** download `Finora_0.3.0_aarch64.apk` from [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0) or build locally with `make android-apk`.
- **iOS (USB / SideStore / AltStore):** see the full guide for users and AI agents in **[docs/ios-install.md](docs/ios-install.md)** (`make ios-setup` → `APPLE_DEVELOPMENT_TEAM=<TEAM_ID> ./scripts/build-ios-ipa.sh --signed`, or `make ios-ipa` for an unsigned IPA).
- **Run from source (Rust):**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 31 tests (27 backend-rust + 4 finora-core)
  ```
- **Build macOS / Windows / Android / iOS (Tauri 2):**
  ```bash
  make mac-app
  make win-app
  make android-apk
  make ios-ipa    # unsigned IPA; see docs/ios-install.md for signed USB install
  ```
- **Docker (headless 24/7 server):**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## Roadmap & Mobile Parity TODO

- **Broker yearly tax statement importers:** eToro XLSX/CSV, Interactive Brokers (IBKR) Flex Query, DEGIRO / Trade Republic CSV feeding `investment_events`.
- **Merchant-grouped review queue**, **monthly-scoped historical budgets**, **backend transaction pagination**, and **ECB historical FX backfill** (90-day / full archive).
- **Mobile parity:**
  - Android native TLS socket certificate pinning (currently verified via `/api/health` SHA-256 `cert_fp` check)
  - Android native camera QR scanner modal (iOS `AVFoundation` modal shipped)
  - Mobile file export/download verification & Linux desktop build workflow
  - *Shipped in v0.3.0:* standalone offline-first Android & iOS clients (`finora-core` + LAN push/pull sync + conflict sheets), chart-first mobile v3 UI, split bills & loans/receivables, native biometric app lock (Android `BiometricPrompt` + iOS `Face ID` / `Touch ID`), iOS native QR scanner & reproducible signing guide ([docs/ios-install.md](docs/ios-install.md)).

## Repository Layout

```text
backend-rust/     Rust API, SQLCipher vaults, AEAD crypto, MCP server, investments & tax engine
finora-core/      Trimmed offline-first SQLite, sync & conflict engine for mobile (no MCP/keys)
frontend/static/  Cobalt Studio desktop/web client + Apple HIG standalone mobile UI (EN / 中文 / NL)
tauri-app/        macOS desktop app (Touch ID, embedded Rust) & Android offline-first client
pages/            Static GitHub Pages (Enable Banking callback, privacy, terms, guide)
docs/             Local MCP server guide and prompt templates
```

## Contributing

Pull requests are welcome! See **[CONTRIBUTING.md](CONTRIBUTING.md)** for the repo change map, PR merge rules, invariants, and local test commands (and **[AGENTS.md](AGENTS.md)** for AI coding agents).

## License

Released under the [MIT License](LICENSE).
