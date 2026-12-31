<div align="center">

<img src="frontend/static/logo.svg" alt="Finora logo" width="88" height="88" />

# Finora

**Lokaal-eerste, versleutelde persoonlijke financiën-app voor macOS, Windows, Android & iOS**

[![Release](https://img.shields.io/badge/release-v0.3.0-1d4ed8?style=flat-square)](https://github.com/bozelf200/finora/releases)
[![macOS](https://img.shields.io/badge/macOS-Apple%20Silicon%20%7C%20Tauri%202-111827?style=flat-square&logo=apple)](https://github.com/bozelf200/finora/releases)
[![Windows](https://img.shields.io/badge/Windows-x64%20%7C%20Tauri%202-2563eb?style=flat-square&logo=windows)](https://github.com/bozelf200/finora/releases)
[![Android](https://img.shields.io/badge/Android-Offline%20%7C%20Tauri%202-0f766e?style=flat-square&logo=android)](https://github.com/bozelf200/finora/releases)
[![iOS](https://img.shields.io/badge/iOS-Offline%20%7C%20Tauri%202-334155?style=flat-square&logo=apple)](docs/ios-install.md)
[![Backend](https://img.shields.io/badge/backend-Rust%20%C2%B7%20Axum%20%C2%B7%20SQLCipher-b45309?style=flat-square&logo=rust)](backend-rust/)
[![Encryption](https://img.shields.io/badge/encryption-SQLCipher%20AES--256%20%C2%B7%20X25519-0f766e?style=flat-square)](#beveiligingsarchitectuur)
[![MCP](https://img.shields.io/badge/MCP-local%20%C2%B7%20opt--in-4338ca?style=flat-square)](#lokale-mcp-server)
[![License](https://img.shields.io/badge/license-MIT-475569?style=flat-square)](LICENSE)

[English](README.md) · [简体中文](README.zh-CN.md) · **Nederlands**

</div>

---

**Finora** is een lokaal-eerste, privacygerichte applicatie voor persoonlijke financiën, aangedreven door een **Rust (`axum` + `tokio` + `rusqlite`)**-engine en een afhankelijkheidsvrije **Cobalt Studio**-interface. Je administratie blijft versleuteld op je eigen apparaat — geen cloudaccount, geen telemetrie, geen vooraf ingestelde persoonlijke regels.

## Belangrijkste functies

- **Cashflow, budgetten & grafieken:** instelbare startdag van de maandcyclus (1–28), maandkiezer met pijltjes & pop-over, aangepaste datumbereiken, categorieën (met veilige hertoewijzing bij verwijderen), terugkerende lasten op basis van procentuele marge, atomisch gesplitste transacties & uitgeleend geld, generieke **automatische overboekingsregels** met saldobehoudende spiegeling, **reis-/eventisolatie** met PDF-rapport, **spaardoelen / potjes**, en interactieve SVG-grafieken.
- **Beleggingen, Vermogen & FIFO-belastingbasis:** eigen tab **Beleggingen** met lokale dagelijkse snapshots (`Gestapeld / Overlay / Rendement %`), **Per positie | Per rekening | Per klasse** & meervoudig rekeningfilter (inclusief externe `position`-activa); gestapelde **Vermogen**-trend met **schulden onder €0**, ontdubbelde cashsnapshots op `account_id`, doelweging & herbalancering, ECB-wisselkoersen en FIFO gerealiseerde winst, dividend & bronbelasting.
- **Directe koppelingen (live gecontroleerd vóór opslaan):**
  - **Enable Banking** — **3-staps wizard** (31 EU/EER-landen → zoekbare bank → details), **ingebouwd autorisatievenster** met automatische callback-verwerking en inline statusmeldingen, RS256 OAuth, **Pauzeren/Hervatten** per rekening en 0-rekeningen waarschuwing.
  - **eToro** — alleen-lezen portefeuillesynchronisatie (USD→EUR) met live controle.
  - **Trading 212** — alleen-lezen portefeuillesynchronisatie voor Invest- en Stocks ISA-rekeningen.
  - **OKX** — alleen-lezen synchronisatie van handels-, funding- en earn-saldo's voor Europese accounts.
  - **Bitvavo** — alleen-lezen synchronisatie van saldo's, gewaardeerd in euro.
  - **DEGIRO en BUX** — posities uit hun CSV-export (geen van beide heeft een officiële API).
  - **Idempotente CSV-import** — ingebouwde formaatgids + voorbeeldbestand + voorbeeldweergave + SHA-256-ontdubbeling.
- **Lokale MCP-server (optioneel):** privé via `127.0.0.1:17422/mcp` (**standaard UIT**) met **schakelaars per tool** (9 core alleen-lezen tools altijd aan; 8 optionele tools individueel schakelbaar).
- **Native macOS-ervaring:** ingebouwde Rust-backend (`127.0.0.1:17420`), overlay-titelbalk, sneltoetsen (`⌘1–⌘5`, `⌘N`, `⌘R`, `⌘L`), licht/donker thema, globale **Bedragen verbergen**-knop, automatische vergrendeling en **native Touch ID + Sleutelhanger**.
- **Zelfstandige Android offline-app:** compacte `finora-core` SQLite-engine (zonder MCP/banksleutels) met LAN push/pull-sync, TLS-pinning, conflict-sheets en een volledig **Apple HIG mobiel herontwerp** (5-tab zwevende balk, kaarten, swipe-sheets, licht/donker).
- **Drietalige interface:** schakel direct tussen **English**, **简体中文** en **Nederlands** (toont `Finora` in niet-Chinese talen en `财序 · Finora` in het Chinees).

## Beveiligingsarchitectuur

| Laag | Implementatie |
| --- | --- |
| Versleuteling in rust | `AES-256-GCM` met AAD-binding (`table:column:row_id`) & `Zeroizing` RAM-buffers |
| Sleutelbeheer | `FINANCE_MASTER_KEY`, `FINANCE_PASSPHRASE` (Argon2id) of automatisch gegenereerd `0600` `.master.key` |
| Back-ups (`.fosbak`) | **v2** X25519 efemere ECDH + HKDF-SHA256 + AES-256-GCM (privésleutel wordt nooit opgeslagen op de server); **v1** Argon2id-wachtwoordcompatibiliteit |
| Inloggen & MFA | Argon2id-wachtwoordhash, SHA-256 sessietokens, RFC 6238 TOTP (offline SVG-QR), 8 eenmalige herstelcodes, brute-force-blokkering |
| Vergrendeling & Touch ID | Server-afgedwongen `is_locked`, automatische vergrendeling bij inactiviteit, macOS `LocalAuthentication` + Sleutelhanger (alleen SHA-256-hash in DB) |
| Geïsoleerde SQLCipher-kluizen | Afzonderlijke **SQLCipher AES-256** SQLite-kluis per gebruiker (`0600`) met gebundelde OpenSSL, verliesvrije migratie (`POST /api/vault/encrypt-db`), overnamebeveiliging (`409 Conflict`), `password` (Argon2id + **offline 256-bit Recovery Key** reset/rotatie/verificatie) of `managed` (Touch ID) — **zonder BYOK** |
| Netwerk | Loopback-eerst (`127.0.0.1:17420`). Optionele LAN-sync (`0.0.0.0:17421`, **standaard UIT**) biedt zelfondertekende ECDSA P-256 **TLS 1.2/1.3** (`HSTS` + `; Secure` cookies), start niet zonder login, blokkeert netwerk-/MCP-beheerroutes (`403 Forbidden`) en zet SHA-256 `cert_fp` in mDNS & QR |
| Hardening | Strikte CSP (`script-src 'self'`), `nosniff`, `DENY`, `no-referrer`, `no-store`, geen wildcard CORS-credentials |

## Lokale MCP-server

Schakel **Instellingen → MCP** in om een lokale **Model Context Protocol (JSON-RPC 2.0)**-server op `http://127.0.0.1:17422/mcp` te openen voor Claude Desktop, Cursor en eigen AI-workflows:

- **Standaard gesloten** — poort `17422` wordt pas geopend wanneer je deze inschakelt.
- **Bearer-tokenauthenticatie** — alleen de SHA-256-hash wordt opgeslagen in `mcp.json` (`0600`); het token zelf wordt eenmalig getoond.
- **17 tools met schakelaars per tool:**
  - *Samenvatting & handleiding (9 tools, altijd actief als MCP aan staat):* `get_usage_guide`, `get_financial_summary`, `get_budget_status`, `get_savings_goals`, `get_wealth_overview`, `get_monthly_trends`, `list_categories`, `list_accounts`, `list_external_assets`
  - *Individuele transacties (2 optionele schakelaars, standaard UIT):* `list_transactions`, `list_uncategorized_transactions`
  - *Schrijfacties (4 optionele schakelaars, standaard UIT):* `categorize_transaction`, `categorize_transactions_batch`, `create_category_rule`, `update_transaction_flags` (`is_recurring`, `is_transfer`, `category_id`, `note`)
  - *Externe bezittingen (2 optionele schakelaars, standaard UIT):* `import_external_assets`, `clear_external_assets` — aparte `external_assets`-tabel gegroepeerd per rekening (expliciet `kind`: `position` | `cash` | `liability`) met label `source = 'external'`, `dry_run`-voorbeeld en wissen per rekening of in één klik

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
   - **Allowed redirect URLs:** `https://bozelf200.github.io/finora/callback.html`
   - **Email for data protection matters:** je eigen e-mailadres
   - **Privacy URL:** `https://bozelf200.github.io/finora/privacy.html`
   - **Terms URL:** `https://bozelf200.github.io/finora/terms.html`
5. Klik op **Register**, bewaar het gedownloade `<UUID>.pem`-bestand (eenmalig beschikbaar), kopieer de **Application ID (UUID)** naar **Finora → Instellingen → Koppelingen → Enable Banking** en klik in Enable Banking op **Activate by linking accounts**.
6. Als je browser niet automatisch terugkeert naar Finora, klik dan op **Paste code** en plak de code of volledige callback-URL.

## Downloaden & starten

- **macOS (Aanbevolen):** download `Finora_0.3.0_aarch64.dmg` via [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0), sleep **Finora.app** naar **Applications** en open de app.
  > **Let op:** voor een niet-genotariseerde build kan bij de eerste keer starten rechtsklik → **Open** (of `xattr -cr /Applications/Finora.app`) nodig zijn.
- **Windows:** download `Finora_0.3.0_x64-setup.exe` of `Finora_0.3.0_x64_en-US.msi` via [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0).
- **Android:** download `Finora_0.3.0_aarch64.apk` via [GitHub Releases](https://github.com/bozelf200/finora/releases/tag/v0.3.0) of bouw lokaal met `make android-apk`.
- **iOS (USB / SideStore / AltStore):** zie **[docs/ios-install.md](docs/ios-install.md)** voor de volledige handleiding voor gebruikers en AI-agents (`make ios-setup` → `APPLE_DEVELOPMENT_TEAM=<TEAM_ID> ./scripts/build-ios-ipa.sh --signed`, of `make ios-ipa` voor een niet-ondertekende IPA).
- **Draaien vanaf broncode (Rust):**
  ```bash
  make rust-run   # http://127.0.0.1:3000
  make test       # 31 tests (27 backend-rust + 4 finora-core)
  ```
- **Bouwen voor macOS / Windows / Android / iOS (Tauri 2):**
  ```bash
  make mac-app
  make win-app
  make android-apk
  make ios-ipa    # niet-ondertekende IPA; zie docs/ios-install.md voor USB-installatie
  ```
- **Docker (24/7 server):**
  ```bash
  cp .env.example .env
  make docker-ui
  ```

## Roadmap & mobiele pariteit (TODO)

- **Jaaroverzichten van brokers:** eToro XLSX/CSV, Interactive Brokers (IBKR) Flex Query en DEGIRO / Trade Republic CSV naar `investment_events`.
- **Per winkel gegroepeerde beoordelingsrij**, **historische maandbudgetten**, **paginering op de backend** en **ECB historische wisselkoersen** (90 dagen / volledig archief).
- **Mobiele pariteit:**
  - Native Android socket TLS-certificaatpinning (nu via `/api/health` SHA-256 `cert_fp`-check)
  - Native Android QR-scannermodal (iOS `AVFoundation` voltooid) & Linux desktop workflow
  - *Uitgebracht in v0.3.0:* zelfstandige offline Android- & iOS-apps (`finora-core` + LAN-sync + conflict-sheets), chart-first mobiele v3 UI, split bills & leningen, biometrische app-vergrendeling (Android `BiometricPrompt` + iOS `Face ID` / `Touch ID`), iOS QR-scanner en installatiegids ([docs/ios-install.md](docs/ios-install.md)).

## Mapstructuur

```text
backend-rust/     Rust API, SQLCipher-kluizen, AEAD-crypto, MCP-server, beleggingen & belasting
finora-core/      Compacte offline SQLite-, sync- & conflict-engine voor mobiel (zonder MCP/sleutels)
frontend/static/  Cobalt Studio webclient + Apple HIG mobiele UI (EN / 中文 / NL)
tauri-app/        macOS desktop-app (Touch ID, ingebedde Rust) & Android offline-client
pages/            Statische GitHub Pages (Enable Banking callback, privacy, voorwaarden, gids)
docs/             Lokale MCP-handleiding en promptvoorbeelden
```

## Bijdragen

Pull requests zijn welkom! Zie **[CONTRIBUTING.md](CONTRIBUTING.md)** voor de code-overzichtskaart, PR-regels, randvoorwaarden en lokale tests (en **[AGENTS.md](AGENTS.md)** voor AI-agents).

## Licentie

Uitgebracht onder de [MIT License](LICENSE).
