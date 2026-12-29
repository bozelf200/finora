<div align="center">

<img src="frontend/static/logo.svg" alt="Finora logo" width="88" height="88" />

# Finora

**Local-first, encrypted personal finance workspace for macOS & Android**

[![Release](https://img.shields.io/badge/release-v0.2.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/personal-finance-os/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/personal-finance-os/releases)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLite-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-AES--256--GCM%20%C2%B7%20X25519-0f766e?style=flat-square)](#security-architecture)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#local-mcp-server)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

**English** · [简体中文](README.zh-CN.md) · [Nederlands](README.nl.md)

</div>

---

**Finora** is a local-first, privacy-focused personal finance application powered by a **Rust (`axum` + `tokio` + `rusqlite`)** engine and a zero-dependency **Cobalt Studio** interface. Your ledger stays encrypted on your own device — zero cloud accounts, zero telemetry, zero hardcoded rules.

## Highlights

- **Cashflow, budgets & analytics:** customizable monthly cycle start day (1–28), custom date ranges, category CRUD with budget caps, percentage-tolerance recurring floor, atomic split transactions, generic transfer & refund pairing, **trip/event isolation** with PDF reports, **savings goals / sinking funds**, and 5 interactive SVG charts (income vs. spend & net trend, category donut with drill-down filtering, top merchants, daily & weekday rhythm).
- **Wealth & FIFO tax foundation:** multi-asset stacked trend chart with **liabilities plotted below €0**, holdings CRUD (`ETF`, `Stock`, `Crypto`, `Other`), target allocation & rebalancing drift, cash snapshots, ECB daily FX sync, and `investment_events` FIFO realized gains, dividends, and withholding tax summaries.
- **Direct connectors (verified live before saving):**
  - **Enable Banking** — RS256 OAuth, live credential verification, custom HTTPS redirect URL, paste-code exchange, account mapping review, 90-day sync & custom backfill.
  - **eToro** — read-only portfolio sync with live credential verification.
  - **Idempotent CSV import** — preview + SHA-256 deduplication.
- **Local MCP Server (opt-in):** connect Claude Desktop, Cursor, or your own AI tools privately via `127.0.0.1:17422/mcp` (**OFF by default**).
- **Native macOS desktop UX:** embedded Rust backend (`127.0.0.1:17420`), overlay titlebar, keyboard shortcuts (`⌘1–⌘5`, `⌘N`, `⌘R`, `⌘L`), server-enforced idle auto-lock, and **native Touch ID + Keychain unlock** (Touch ID default with switchable password mode).
- **Trilingual UI:** instant switching between **English**, **简体中文**, and **Nederlands** (shows `Finora` in non-Chinese locales and `财序 · Finora` in Chinese).

## Security Architecture

| Layer | Implementation |
| --- | --- |
| At-rest credential encryption | `AES-256-GCM` with AAD binding (`table:column:row_id`) & `Zeroizing` RAM buffers |
| Key management | `FINANCE_MASTER_KEY`, `FINANCE_PASSPHRASE` (Argon2id), or auto-generated `0600` `.master.key` |
| Backups (`.fosbak`) | **v2** X25519 ephemeral ECDH + HKDF-SHA256 + AES-256-GCM (private key never stored on server); **v1** Argon2id passphrase compatibility |
| Auth & MFA | Argon2id password hashing, SHA-256 session tokens, RFC 6238 TOTP (offline SVG QR), 8 single-use recovery codes, brute-force lockout |
| Screen lock & Touch ID | Server-enforced `is_locked`, idle auto-lock, native macOS `LocalAuthentication` + Keychain (only SHA-256 token hash in DB) |
| Isolated SQLCipher vaults | Per-user isolated SQLCipher AES-256 SQLite vaults (`0600`) with `password` (Argon2id + offline Recovery Key) or `managed` mode & zero-rewrite `rotate-kek` |
| Networking | Loopback-first (`127.0.0.1:17420`). Optional LAN sync (`0.0.0.0:17421`, **OFF by default**) serves self-signed ECDSA P-256 **TLS 1.2/1.3** (`HSTS` + `; Secure` cookies), refuses to start without auth, blocks network/MCP admin routes (`403 Forbidden`), embeds SHA-256 `cert_fp` in mDNS & QR |
| Hardening | Strict CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, `no-store`, no wildcard `Access-Control-Allow-Credentials` |

## Local MCP Server

Toggle **Settings → MCP** to expose a private, loopback-only **Model Context Protocol (JSON-RPC 2.0)** server on `http://127.0.0.1:17422/mcp` for Claude Desktop, Cursor, and custom AI workflows:

- **Closed by default** — port `17422` is not opened until you enable it.
- **Bearer token auth** — only the SHA-256 hash is persisted in `mcp.json` (`0600`); plaintext token is shown once on enable/rotate.
- **17 tools across 4 permission tiers:**
  - *Summary & guide (always on when MCP is enabled):* `get_usage_guide`, `get_financial_summary`, `get_budget_status`, `get_savings_goals`, `get_wealth_overview`, `get_monthly_trends`, `list_categories`, `list_accounts`, `list_external_assets`
  - *Individual transactions (`Allow reading individual transactions`, default OFF):* `list_transactions`, `list_uncategorized_transactions`
  - *Write actions (`Allow categorizing transactions & creating rules`, default OFF):* `categorize_transaction`, `categorize_transactions_batch`, `create_category_rule`, `update_transaction_flags` (`is_recurring`, `is_transfer`, `category_id`, `note`)
  - *External assets (`Allow importing external assets`, default OFF):* `import_external_assets`, `clear_external_assets` — isolated `external_assets` table tagged `source = 'external'` with `dry_run` preview and one-click clear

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
   - **Allowed redirect URLs:** `https://bozelf200.github.io/personal-finance-os/callback.html`
   - **Email for data protection matters:** your own email address
   - **Privacy URL:** `https://bozelf200.github.io/personal-finance-os/privacy.html`
   - **Terms URL:** `https://bozelf200.github.io/personal-finance-os/terms.html`
5. Click **Register**, save the downloaded `<UUID>.pem` private key (shown only once), copy the **Application ID (UUID)** into **Finora → Settings → Connections → Enable Banking**, and click **Activate by linking accounts** in Enable Banking.
6. If your browser does not automatically jump back to Finora, click **Paste code** and paste the code or full callback URL.

## Download & Quick Start

- **macOS (Recommended):** download `Finora_0.2.0_aarch64.dmg` from [GitHub Releases](https://github.com/bozelf200/personal-finance-os/releases/tag/v0.2.0), drag **Finora.app** to **Applications**, and launch.
  > **Note:** Unsigned local builds may require right-click → **Open** (or `xattr -cr /Applications/Finora.app`) on first launch.
- **Run from source (Rust):**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 21 unit + integration tests
  ```
- **Build macOS / Android (Tauri 2):**
  ```bash
  make mac-app
  make android-apk
  ```
- **Docker (headless 24/7 server):**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## Roadmap & Mobile Parity TODO

- **Broker yearly tax statement importers:** eToro XLSX/CSV, Interactive Brokers (IBKR) Flex Query, DEGIRO / Trade Republic CSV feeding `investment_events`.
- **Merchant-grouped review queue**, **monthly-scoped historical budgets**, **backend transaction pagination**, and **ECB historical FX backfill** (90-day / full archive).
- **Mobile parity (implemented on macOS desktop, pending on mobile):**
  - Native biometric unlock: Android (`BiometricPrompt` + Keystore) and iOS (`Face ID` / `Touch ID` + Keychain)
  - Android WebView TLS certificate fingerprint pinning (`cert_fp`)
  - Native camera QR code pairing scanner
  - Rebuild & verify Android APK against latest frontend/ACL changes (`discover_lan_servers`)
  - Verify Android in-WebView downloads/exports (2FA recovery codes `.txt`, `.fosbak`, trip PDF)
  - Optional standalone offline mobile mode & iOS build/signing workflow
  - Mobile one-tap quick actions equivalent to desktop shortcuts (`⌘L`, `⌘R`)

## Repository Layout

```text
backend-rust/     Rust API, AEAD crypto, MCP server, SQLite schema, wealth & tax engine
frontend/static/  Cobalt Studio web client (EN / 中文 / NL, zero dependencies)
tauri-app/        macOS desktop app (Touch ID, embedded Rust) & Android thin client
pages/            Static GitHub Pages (Enable Banking callback, privacy, terms, guide)
docs/             Local MCP server guide and prompt templates
```

## License

Released under the [MIT License](LICENSE).
