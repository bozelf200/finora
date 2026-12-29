<div align="center">

<img src="frontend/static/logo.svg" alt="Finora logo" width="88" height="88" />

# Finora

**Lokaal-eerste, versleutelde persoonlijke financiën-app voor macOS & Android**

[![Release](https://img.shields.io/badge/release-v0.2.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/personal-finance-os/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/personal-finance-os/releases)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLite-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-AES--256--GCM%20%C2%B7%20X25519-0f766e?style=flat-square)](#beveiligingsarchitectuur)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#lokale-mcp-server)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · **Nederlands**

</div>

---

**Finora** is een lokaal-eerste, privacygerichte applicatie voor persoonlijke financiën, aangedreven door een **Rust (`axum` + `tokio` + `rusqlite`)**-engine en een afhankelijkheidsvrije **Cobalt Studio**-interface. Je administratie blijft versleuteld op je eigen apparaat — geen cloudaccount, geen telemetrie, geen vooraf ingestelde persoonlijke regels.

## Belangrijkste functies

- **Cashflow, budgetten & grafieken:** instelbare startdag van de maandcyclus (1–28), aangepaste datumbereiken, categorieën met budgetlimieten, terugkerende lasten op basis van procentuele marge, atomisch gesplitste transacties, generieke koppeling van overboekingen & terugbetalingen, **reis-/eventisolatie** met PDF-rapport, **spaardoelen / potjes**, en 5 interactieve SVG-grafieken (inkomsten vs. uitgaven & nettotrend, categorie-donut met doorklikfilter, topwinkels, dag- en weekritme).
- **Vermogen & FIFO-belastingbasis:** gestapelde vermogenstrend met **schulden onder €0**, beleggingsposities (`ETF`, `Stock`, `Crypto`, `Other`), doelweging & herbalancering, cashsnapshots, dagelijkse ECB-wisselkoersen en FIFO gerealiseerde winst, dividend & bronbelasting.
- **Directe koppelingen (live gecontroleerd vóór opslaan):**
  - **Enable Banking** — RS256 OAuth, live controle van inloggegevens, instelbare HTTPS-redirect, code plakken, rekeningkoppeling controleren, 90-dagen synchronisatie & aangepaste terugkoppeling.
  - **eToro** — alleen-lezen portefeuillesynchronisatie met live controle.
  - **Idempotente CSV-import** — voorbeeldweergave + SHA-256-ontdubbeling.
- **Lokale MCP-server (optioneel):** koppel Claude Desktop, Cursor of eigen AI-tools privé via `127.0.0.1:17422/mcp` (**standaard UIT**).
- **Native macOS-ervaring:** ingebouwde Rust-backend (`127.0.0.1:17420`), overlay-titelbalk, sneltoetsen (`⌘1–⌘5`, `⌘N`, `⌘R`, `⌘L`), automatische schermvergrendeling en **native Touch ID + Sleutelhanger-ontgrendeling** (Touch ID standaard, wachtwoord optioneel).
- **Drietalige interface:** schakel direct tussen **English**, **简体中文** en **Nederlands** (toont `Finora` in niet-Chinese talen en `财序 · Finora` in het Chinees).

## Beveiligingsarchitectuur

| Laag | Implementatie |
| --- | --- |
| Versleuteling in rust | `AES-256-GCM` met AAD-binding (`table:column:row_id`) & `Zeroizing` RAM-buffers |
| Sleutelbeheer | `FINANCE_MASTER_KEY`, `FINANCE_PASSPHRASE` (Argon2id) of automatisch gegenereerd `0600` `.master.key` |
| Back-ups (`.fosbak`) | **v2** X25519 efemere ECDH + HKDF-SHA256 + AES-256-GCM (privésleutel wordt nooit opgeslagen op de server); **v1** Argon2id-wachtwoordcompatibiliteit |
| Inloggen & MFA | Argon2id-wachtwoordhash, SHA-256 sessietokens, RFC 6238 TOTP (offline SVG-QR), 8 eenmalige herstelcodes, brute-force-blokkering |
| Vergrendeling & Touch ID | Server-afgedwongen `is_locked`, automatische vergrendeling bij inactiviteit, macOS `LocalAuthentication` + Sleutelhanger (alleen SHA-256-hash in DB) |
| Geïsoleerde SQLCipher-kluizen | Afzonderlijke SQLCipher AES-256 SQLite-kluis per gebruiker (`0600`) met `password` (Argon2id + offline herstelsleutel) of `managed`-modus & `rotate-kek` |
| Netwerk | Loopback-eerst (`127.0.0.1:17420`). Optionele LAN-sync (`0.0.0.0:17421`, **standaard UIT**) biedt zelfondertekende ECDSA P-256 **TLS 1.2/1.3** (`HSTS` + `; Secure` cookies), start niet zonder login, blokkeert netwerk-/MCP-beheerroutes (`403 Forbidden`) en zet SHA-256 `cert_fp` in mDNS & QR |
| Hardening | Strikte CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, `no-store`, geen wildcard CORS-credentials |

## Lokale MCP-server

Schakel **Instellingen → MCP** in om een lokale **Model Context Protocol (JSON-RPC 2.0)**-server op `http://127.0.0.1:17422/mcp` te openen voor Claude Desktop, Cursor en eigen AI-workflows:

- **Standaard gesloten** — poort `17422` wordt pas geopend wanneer je deze inschakelt.
- **Bearer-tokenauthenticatie** — alleen de SHA-256-hash wordt opgeslagen in `mcp.json` (`0600`); het token zelf wordt eenmalig getoond.
- **17 tools verdeeld over 4 rechtenniveaus:**
  - *Samenvatting & handleiding (altijd actief als MCP aan staat):* `get_usage_guide`, `get_financial_summary`, `get_budget_status`, `get_savings_goals`, `get_wealth_overview`, `get_monthly_trends`, `list_categories`, `list_accounts`, `list_external_assets`
  - *Individuele transacties (`Individuele transacties mogen lezen`, standaard UIT):* `list_transactions`, `list_uncategorized_transactions`
  - *Schrijfacties (`Transacties categoriseren & regels maken toestaan`, standaard UIT):* `categorize_transaction`, `categorize_transactions_batch`, `create_category_rule`, `update_transaction_flags` (`is_recurring`, `is_transfer`, `category_id`, `note`)
  - *Externe bezittingen (`Externe bezittingen importeren toestaan`, standaard UIT):* `import_external_assets`, `clear_external_assets` — aparte `external_assets`-tabel met label `source = 'external'`, `dry_run`-voorbeeld en wissen in één klik

Bankgegevens, wachtwoorden, back-upsleutels en IBAN's worden nooit door een MCP-tool blootgegeven. Zie [docs/mcp.md](docs/mcp.md) voor client-JSON, workflows en promptvoorbeelden.

## Enable Banking instellen

Geen Cloudflare-account, eigen domein of tunnel nodig. Finora levert open-source statische GitHub Pages URL's mee (`pages/`):

<p align="center">
  <a href="pages/enable-banking-guide.png">
    <img src="pages/enable-banking-guide.png" alt="Geannoteerde Enable Banking installatiehandleiding" width="100%" />
  </a>
</p>

1. Open het Enable Banking Control Panel → **API Applications** → **Add a new application**.
2. Kies **Production** (gratis persoonlijke Restricted Mode voor echte banken).
3. Laat **Generate in the browser (using SubtleCrypto) and export private key** geselecteerd.
4. Vul in:
   - **Allowed redirect URLs:** `https://bozelf200.github.io/personal-finance-os/callback.html`
   - **Email for data protection matters:** je eigen e-mailadres
   - **Privacy URL:** `https://bozelf200.github.io/personal-finance-os/privacy.html`
   - **Terms URL:** `https://bozelf200.github.io/personal-finance-os/terms.html`
5. Klik op **Register**, bewaar het gedownloade `<UUID>.pem`-bestand (eenmalig beschikbaar), kopieer de **Application ID (UUID)** naar **Finora → Instellingen → Koppelingen → Enable Banking** en klik in Enable Banking op **Activate by linking accounts**.
6. Als je browser niet automatisch terugkeert naar Finora, klik dan op **Paste code** en plak de code of volledige callback-URL.

## Downloaden & starten

- **macOS (Aanbevolen):** download `Finora_0.2.0_aarch64.dmg` via [GitHub Releases](https://github.com/bozelf200/personal-finance-os/releases/tag/v0.2.0), sleep **Finora.app** naar **Applications** en open de app.
  > **Let op:** voor een niet-genotariseerde build kan bij de eerste keer starten rechtsklik → **Open** (of `xattr -cr /Applications/Finora.app`) nodig zijn.
- **Draaien vanaf broncode (Rust):**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 21 unit- en integratietests
  ```
- **Bouwen voor macOS / Android (Tauri 2):**
  ```bash
  make mac-app
  make android-apk
  ```
- **Docker (24/7 server):**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## Roadmap & mobiele pariteit (TODO)

- **Jaaroverzichten van brokers:** eToro XLSX/CSV, Interactive Brokers (IBKR) Flex Query en DEGIRO / Trade Republic CSV naar `investment_events`.
- **Per winkel gegroepeerde beoordelingsrij**, **historische maandbudgetten**, **paginering op de backend** en **ECB historische wisselkoersen** (90 dagen / volledig archief).
- **Mobiele pariteit (wel op macOS desktop, nog niet op mobiel):**
  - Native biometrische ontgrendeling: Android (`BiometricPrompt` + Keystore) en iOS (`Face ID` / `Touch ID` + Sleutelhanger)
  - Android WebView TLS-certificaatpinning (`cert_fp`)
  - Native QR-scanner voor koppeling
  - Android APK opnieuw bouwen en testen met laatste frontend/ACL-wijzigingen (`discover_lan_servers`)
  - Bestandsdownloads/exports in Android WebView controleren (2FA-herstelcodes `.txt`, `.fosbak`, reis-PDF)
  - Optionele offline mobiele modus & iOS-bouw/ondertekeningsflow
  - Mobiele snelacties als equivalent van desktop-sneltoetsen (`⌘L`, `⌘R`)

## Mapstructuur

```text
backend-rust/     Rust API, AEAD-crypto, MCP-server, SQLite-schema, vermogen & belasting
frontend/static/  Cobalt Studio webclient (EN / 中文 / NL, zonder afhankelijkheden)
tauri-app/        macOS desktop-app (Touch ID, ingebedde Rust) & Android thin client
pages/            Statische GitHub Pages (Enable Banking callback, privacy, voorwaarden, gids)
docs/             Lokale MCP-handleiding en promptvoorbeelden
```

## Licentie

Uitgebracht onder de [MIT License](LICENSE).
