# 财序 · Finora

**财序 · Finora** is a local-first, encrypted personal finance workspace built with a **Rust (`axum` + `tokio` + `rusqlite`) backend** and a dependency-free **Cobalt Studio** web client.

Your ledger stays on your machine. Sensitive credentials and API keys are encrypted at rest with **AES-256-GCM (AAD-bound)**, and portable backups support both **X25519 asymmetric public-key encryption (`.fosbak` v2)** and **Argon2id passphrase encryption (`.fosbak` v1)**.

## Core Features

- **Zero hardcoded rules:** all categories, exact merchant rules, and substring/regex rules are user-defined, with hit-count preview before adding rules. Both income and expenses match user rules.
- **Cashflow, charts & planning:** monthly budget ruler, category CRUD with live caps, percentage-tolerance recurring floor, **Savings goals / sinking funds** (`Plan → Savings goals`), **multi-chart analytics** (`Activity → Charts`: monthly income vs spend & net trend, category donut, top merchants, daily & weekday rhythm), generic transfer & refund pairing, **split transactions** (atomic exact-sum validation), and trip/event isolation (pre-trip bookings supported).
- **Wealth & portfolio (P0):** multi-asset stacked trend chart with **liabilities plotted below €0** and dashed Net Worth curve (`€ Stacked` / `% Share`), full Holdings CRUD (`ETF`, `Stock`, `Crypto`, `Other`), **target allocation & rebalancing drift**, cash snapshots, and ECB daily FX conversion.
- **Yearly tax summary foundation:** `investment_events` ledger computing FIFO realized gains on trade-date FX, gross dividends, withholding tax, fees, and year-end net worth snapshots.
- **Security & encryption:**
  - `AES-256-GCM` field-level encryption with AAD binding (`table:column:row_id`) and `Zeroizing` key buffers.
  - `FINANCE_MASTER_KEY` or `FINANCE_PASSPHRASE` (Argon2id) or auto-generated `0600` key file at `data/.master.key`.
  - **Asymmetric & symmetric backups (`.fosbak`):** v2 uses X25519 ephemeral ECDH + HKDF-SHA256 + AES-256-GCM with the recipient public key & fingerprint AAD-bound in the header (private key is **never** persisted by the server); v1 retains Argon2id passphrase compatibility. Both verify SHA-256 & SQLite integrity before atomic restore.
  - **Per-user database isolation & BYOK envelope encryption:** each account after the first gets an isolated SQLite vault (`vaults/user-<id>-<rand>.sqlite`, `0600`) scoped via `tokio::task_local!`, with `managed`, `password` (Argon2id), or `byok` (user 256-bit hex key) KEK modes, zero-rewrite `rotate-kek`, and idle auto-lock with `Zeroizing` RAM buffers.
  - **Loopback-first desktop networking & optional LAN TLS sync:** Mac app UI always binds strictly to loopback (`127.0.0.1:17420`). Optional phone sync runs on a **separate listener** (`0.0.0.0:17421`, **OFF by default**, persisted in `network.json` `0600`), refuses to enable without user authentication configured, serves **self-signed ECDSA P-256 TLS 1.2/1.3** (`axum-server` + `rustls` + `rcgen`, key `0600`) by default, sets `HSTS` and `; Secure` cookies over TLS, blocks network setting changes from LAN clients (`403 Forbidden`), and exposes the SHA-256 certificate fingerprint in mDNS TXT records and pairing QR codes for pinning.
  - Strict CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, `no-store`, optional constant-time Bearer token auth (`FINANCE_API_TOKEN`), and no wildcard `Access-Control-Allow-Credentials`.
  - **Login & TOTP MFA:** Argon2id password hashing, SHA-256-hashed session tokens (`HttpOnly; SameSite=Lax` cookie + `X-Session-Token` for mobile/Tauri), RFC 6238 6-digit TOTP with AES-256-GCM-encrypted secret at rest, **offline SVG QR code** (zero external CDN), 8 single-use recovery codes (SHA-256 hashed), brute-force lockout, and active session management.
- **Idempotent CSV import:** preview and SHA-256 deduplicated import.
- **Direct connectors & background scheduler:** pure-Rust Enable Banking RS256 OAuth + initial 90-day sync + custom backfill `date_from`, eToro read-only portfolio sync, per-integration auto-sync scheduler (`ecb_fx`, `enablebanking`, `etoro`), unified **Sync all**, and account rename / archive / single-account sync.
- **Trip PDF reports:** dependency-free Cobalt-styled `GET /api/events/:id/report.pdf` summary export.
- **Refund & reimbursement linking:** automatic candidate matching plus manual purchase lookup and unlink from the transaction drawer.
- **Local MCP server (opt-in AI interface):** built-in AI provider integrations have been removed. Instead, `Settings → MCP` lets you toggle a private loopback-only **Model Context Protocol (MCP)** HTTP/JSON-RPC 2.0 endpoint (`127.0.0.1:17422/mcp`, **OFF by default**, SHA-256-hashed Bearer token, `mcp.json` `0600`) with separate opt-in toggles for reading individual transactions (default OFF) and categorizing transactions (default OFF). Management endpoints are blocked from the LAN listener (`403 Forbidden`).

## Quick Start

### Local (Rust)

```bash
make rust-run
```

Open [http://127.0.0.1:3000](http://127.0.0.1:3000).

Run the Rust unit and integration tests:

```bash
make test
```

### macOS Desktop App & Android Remote-Sync Client (Tauri 2)

`tauri-app/` reuses the exact same Cobalt Studio frontend (`frontend/static/`) for both platforms:

- **macOS (`Finance OS.app`)** embeds `backend-rust` in-process (dedicated port `17420`, persistent DB under `~/Library/Application Support/com.financeos.ledger/`), features an overlay titlebar with traffic-light clearance, drag regions, and keyboard shortcuts (`⌘1–⌘5` workspaces, `⌘N` add transaction, `⌘R` sync all).
- **Android (`app-universal-debug.apk`)** is a lightweight thin client (zero SQLite cross-compile bloat) that connects to your Mac or Docker Rust backend over **LAN or Tailscale**, with optional constant-time Bearer token auth (`FINANCE_API_TOKEN`) and a built-in **Server connection** screen.

```bash
# Build macOS desktop app
make mac-app

# Build Android debug APK (requires JDK 17 + Android SDK + NDK)
make android-apk
```

To sync your phone with your Mac host securely:

1. Start the host with a token and Tailscale/LAN bind:
   ```bash
   FINANCE_BIND_HOST=0.0.0.0 FINANCE_PORT=17420 FINANCE_API_TOKEN="<strong-random-token>" make rust-run
   ```
2. Install the APK on your Android phone (via `adb install` or file copy).
3. Enter `http://<mac-lan-or-tailscale-ip>:17420` and your `FINANCE_API_TOKEN` on the **Connect to Finance OS** screen (also editable under `Settings → Security & workspace`).

### Docker

```bash
cp backend-rust/.env.example .env
make docker-ui
```

Docker publishes to `127.0.0.1:3000` by default and runs as non-root user `financeos` (`uid 10001`).

## Enable Banking Setup

See the visual annotated guide at [`pages/enable-banking-guide.png`](pages/enable-banking-guide.png) (and inside **Finora → Settings → Connections → Enable Banking → Edit → Setup guide**).

1. Open Enable Banking Control Panel → **API Applications** → **Add a new application**.
2. Select **Production** (for real banks / free personal Restricted Mode).
3. Keep **Generate in the browser (using SubtleCrypto) and export private key** selected.
4. Fill in:
   - **Allowed redirect URLs:** `https://bozelf200.github.io/personal-finance-os/callback.html`
   - **Email for data protection matters:** your own email address
   - **Privacy URL:** `https://bozelf200.github.io/personal-finance-os/privacy.html`
   - **Terms URL:** `https://bozelf200.github.io/personal-finance-os/terms.html`
5. Click **Register**, save the downloaded `<UUID>.pem` private key (shown only once), copy the **Application ID (UUID)** into Finora, and click **Activate by linking accounts** in Enable Banking.

## Repository Layout

```text
backend-rust/     Rust API, AEAD crypto, SQLite schema, scheduler, PDF generator, CSV import, wealth & tax engine
frontend/static/  Cobalt Studio responsive web client (CSP-clean, zero dependencies)
docs/             Product requirements and design notes
data/             Local runtime database & master key (ignored by Git)
```

## TODO

Planned and remaining unmigrated items:

- **Broker yearly tax statement importers:** dedicated parsers for eToro XLSX/CSV account statements, Interactive Brokers (IBKR) Activity Flex Query XML/CSV, and DEGIRO / Trade Republic CSV exports feeding `investment_events`.
- **Merchant-grouped review queue:** group uncategorized transactions by merchant for faster one-click categorization and rule creation.
- **Monthly-scoped historical budgets:** store budget caps per month (`budget_month`) and add historical average budget suggestions.
- **Backend transaction pagination:** server-side `limit`/`offset` pagination for large multi-year ledgers.
- **ECB historical FX backfill:** 90-day and full historical ECB XML reference rates (`eurofxref-hist-90d.xml` / `eurofxref-hist.xml`) for accurate trade-date FX valuation.
- **Multi-user authentication:** optional user accounts and session management for shared/remote deployments.
- **Enable Banking public callback onboarding:** static GitHub Pages (`pages/callback.html`, `pages/privacy.html`, `pages/terms.html`, deployed via `.github/workflows/pages.yml`) plus customizable **Redirect URL** and **Paste code** exchange (`POST /api/integrations/enable-banking/exchange`). Enable GitHub Pages under repo *Settings → Pages → Source: GitHub Actions* to activate the live URLs.

### Mobile Parity (Implemented on macOS Desktop, Missing on Mobile)

- **Native biometric unlock on Android & iOS:** macOS desktop supports Touch ID + Keychain unlock (with biometric-default / switchable password lock screen via `/api/auth/biometric/*`). Android (`BiometricPrompt` + Android Keystore) and iOS (`Face ID` / `Touch ID` + Keychain) still return unsupported stubs in `tauri-app/src-tauri/src/lib.rs`.
- **Android TLS certificate pinning (`cert_fp`):** desktop LAN sync server serves self-signed ECDSA P-256 TLS 1.2/1.3 and publishes its SHA-256 `cert_fp` in mDNS TXT records and pairing QR codes, but Android WebView does not natively pin/verify `cert_fp` yet.
- **Native QR pairing scanner on mobile:** desktop shows pairing QR codes under `Settings → Devices`, while mobile currently relies on mDNS LAN discovery or manual URL entry (no camera QR scanner yet).
- **Android APK sync & ACL verification:** rebuild and smoke-test Android APK with recent frontend/ACL changes (`2127e8b`, `c11dc3a`), including `discover_lan_servers` under the new `AppManifest` ACL (`window.__TAURI__.core.invoke` vs `window.__TAURI_INTERNALS__.invoke`).
- **Mobile file downloads/exports:** verify in-WebView export/download flows on Android (2FA recovery codes `.txt`, `.fosbak` encrypted backup export/restore, and trip PDF reports).
- **Offline / standalone mobile mode (optional):** desktop embeds `backend-rust` in-process with local SQLite (`127.0.0.1:17420`); Android is currently a remote-sync thin client requiring a reachable Mac/Docker host.
- **iOS app build & signing:** iOS project build and free auto-resigning workflow (deferred).
- **Keyboard shortcuts equivalent / mobile polish:** desktop has `⌘1–⌘5`, `⌘N`, `⌘R`, `⌘L`; ensure quick mobile actions (one-tap Lock / Sync) stay equally accessible.

## License

Finance OS is available under the [MIT License](LICENSE).
