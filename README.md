# Finance OS

Finance OS is a local-first, encrypted personal finance workspace built with a **Rust (`axum` + `tokio` + `rusqlite`) backend** and a dependency-free **Cobalt Studio** web client.

Your ledger stays on your machine. Sensitive credentials and API keys are encrypted at rest with **AES-256-GCM (AAD-bound)**, and portable backups are encrypted with **Argon2id + AES-256-GCM (`.fosbak`)**.

## Core Features

- **Zero hardcoded rules:** all categories, exact merchant rules, and substring/regex rules are user-defined, with hit-count preview before adding rules. Both income and expenses match user rules.
- **Cashflow & planning:** monthly budget ruler, category CRUD with live caps, percentage-tolerance recurring floor, generic transfer & refund pairing, **split transactions** (atomic exact-sum validation), and trip/event isolation (pre-trip bookings supported).
- **Wealth & portfolio (P0):** multi-asset stacked trend chart with **liabilities plotted below €0** and dashed Net Worth curve (`€ Stacked` / `% Share`), full Holdings CRUD (`ETF`, `Stock`, `Crypto`, `Other`), **target allocation & rebalancing drift**, cash snapshots, and ECB daily FX conversion.
- **Yearly tax summary foundation:** `investment_events` ledger computing FIFO realized gains on trade-date FX, gross dividends, withholding tax, fees, and year-end net worth snapshots.
- **Security & encryption:**
  - `AES-256-GCM` field-level encryption with AAD binding (`table:column:row_id`) and `Zeroizing` key buffers.
  - `FINANCE_MASTER_KEY` or `FINANCE_PASSPHRASE` (Argon2id) or auto-generated `0600` key file at `data/.master.key`.
  - Passphrase-encrypted `.fosbak` SQLite backups with SHA-256 & schema verification before atomic restore.
  - Strict CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, optional constant-time Bearer token auth (`FINANCE_API_TOKEN`), and `127.0.0.1` default binding.
- **Idempotent CSV import:** preview and SHA-256 deduplicated import.
- **Privacy-aware AI:** encrypted provider keys (OpenAI, Gemini, OpenRouter, DeepSeek, local OpenAI-compatible) and strictly aggregated summaries.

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

### Docker

```bash
cp backend-rust/.env.example .env
make docker-ui
```

Docker publishes to `127.0.0.1:3000` by default and runs as non-root user `financeos` (`uid 10001`).

## Repository Layout

```text
backend-rust/     Rust API, AEAD crypto, SQLite schema, CSV import, wealth & tax engine
frontend/static/  Cobalt Studio responsive web client (CSP-clean, zero dependencies)
docs/             Product requirements and design notes
data/             Local runtime database & master key (ignored by Git)
```

## License

Finance OS is available under the [MIT License](LICENSE).
