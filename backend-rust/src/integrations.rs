use crate::crypto::{mask_secret, sha256_hex, Keyring};
use crate::error::{AppError, AppResult};
use crate::rules::match_category;
use crate::wealth::record_net_worth_snapshot;
use chrono::{Duration, Utc};
use jsonwebtoken::{encode, Algorithm, EncodingKey, Header};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashMap;
use uuid::Uuid;
use zeroize::Zeroizing;

const ENABLE_BANKING_API: &str = "https://api.enablebanking.com";
/// Overridable so tests can run against a local stand-in.
fn etoro_api() -> String {
    std::env::var("ETORO_API_URL").unwrap_or_else(|_| "https://public-api.etoro.com".into())
}

fn trading212_api(environment: &str) -> String {
    let host = if environment == "demo" { "demo" } else { "live" };
    std::env::var("TRADING212_API_URL").unwrap_or_else(|_| format!("https://{host}.trading212.com"))
}

fn okx_api() -> String {
    std::env::var("OKX_API_URL").unwrap_or_else(|_| "https://eea.okx.com".into())
}

fn bitvavo_api() -> String {
    std::env::var("BITVAVO_API_URL").unwrap_or_else(|_| "https://api.bitvavo.com".into())
}

/// Brokers read with an API key pair: (provider id, name shown to the user and used as the holdings account).
pub const BROKERS: [(&str, &str); 4] = [("etoro", "eToro"), ("trading212", "Trading 212"), ("okx", "OKX"), ("bitvavo", "Bitvavo")];

/// Brokers without an official API: holdings come from a file the user exports.
pub const CSV_BROKERS: [(&str, &str); 2] = [("degiro", "DEGIRO"), ("bux", "BUX")];

pub fn broker_name(provider: &str) -> Option<&'static str> {
    BROKERS.iter().chain(&CSV_BROKERS).find(|b| b.0 == provider).map(|b| b.1)
}

#[derive(Serialize)]
struct EbClaims {
    iss: String,
    aud: String,
    iat: usize,
    exp: usize,
}

pub struct EnableBankingCreds {
    pub app_id: Zeroizing<String>,
    pub pem: Zeroizing<String>,
}

pub struct BrokerCreds {
    pub provider: &'static str,
    pub public_key: Zeroizing<String>,
    pub user_key: Zeroizing<String>,
    /// Third secret, only used by OKX. Kept in the encrypted `private_key_pem` column.
    pub passphrase: Zeroizing<String>,
    pub environment: String,
}

fn decrypt_col(keyring: &Keyring, provider: &str, col: &str, raw: Option<String>) -> AppResult<Zeroizing<String>> {
    let val = raw.ok_or_else(|| AppError::bad_request(format!("Configure {provider} credentials in Settings first")))?;
    if val.trim().is_empty() {
        return Err(AppError::bad_request(format!("Configure {provider} credentials in Settings first")));
    }
    let aad = format!("integration_credentials:{col}:{provider}");
    keyring.decrypt(&val, &aad).map_err(|_| AppError::internal("Failed decrypting provider credentials"))
}

pub fn load_enable_banking_creds(conn: &Connection, keyring: &Keyring) -> AppResult<EnableBankingCreds> {
    let (app_id_raw, pem_raw): (Option<String>, Option<String>) = conn
        .query_row(
            "SELECT application_id, private_key_pem FROM integration_credentials WHERE provider = 'enablebanking'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| AppError::bad_request("Enable Banking is not configured yet"))?;
    Ok(EnableBankingCreds {
        app_id: decrypt_col(keyring, "enablebanking", "application_id", app_id_raw)?,
        pem: decrypt_col(keyring, "enablebanking", "private_key_pem", pem_raw)?,
    })
}

pub fn load_broker_creds(conn: &Connection, keyring: &Keyring, provider: &'static str) -> AppResult<BrokerCreds> {
    let name = broker_name(provider).unwrap_or(provider);
    let (pub_raw, sec_raw, env, pass_raw): (Option<String>, Option<String>, Option<String>, Option<String>) = conn
        .query_row(
            "SELECT public_key, secret_key, environment, private_key_pem FROM integration_credentials WHERE provider = ?1",
            [provider],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::bad_request(format!("{name} is not configured yet")))?;
    let environment = env.unwrap_or_else(|| "real".into()).to_lowercase();
    if environment != "real" && environment != "demo" {
        return Err(AppError::bad_request(format!("{name} environment must be real or demo")));
    }
    Ok(BrokerCreds {
        provider,
        public_key: decrypt_col(keyring, provider, "public_key", pub_raw)?,
        user_key: decrypt_col(keyring, provider, "secret_key", sec_raw)?,
        passphrase: if provider == "okx" { decrypt_col(keyring, provider, "private_key_pem", pass_raw)? } else { String::new().into() },
        environment,
    })
}

/// Pure-Rust RS256 JWT signer (never writes PEM to temp files or spawns openssl).
pub fn sign_enable_banking_jwt(app_id: &str, pem: &str) -> AppResult<String> {
    let now = Utc::now().timestamp() as usize;
    let mut header = Header::new(Algorithm::RS256);
    header.kid = Some(app_id.trim().to_string());
    let claims = EbClaims {
        iss: "enablebanking.com".into(),
        aud: "api.enablebanking.com".into(),
        iat: now,
        exp: now + 900,
    };
    let key = EncodingKey::from_rsa_pem(pem.trim().as_bytes())
        .map_err(|_| AppError::bad_request("Invalid RSA PEM private key"))?;
    encode(&header, &claims, &key).map_err(|_| AppError::bad_request("Failed signing Enable Banking JWT"))
}

fn http_client() -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(25))
        .build()
        .map_err(|e| AppError::internal(format!("http client error: {e}")))
}

/* ================= Enable Banking API ================= */

pub async fn eb_list_aspsps(creds: &EnableBankingCreds, country: &str, psu_type: &str) -> AppResult<Value> {
    let jwt = sign_enable_banking_jwt(&creds.app_id, &creds.pem)?;
    let client = http_client()?;
    let res = client
        .get(format!("{ENABLE_BANKING_API}/aspsps"))
        .bearer_auth(jwt)
        .query(&[
            ("country", country.to_uppercase()),
            ("psu_type", psu_type.to_string()),
            ("service", "AIS".to_string()),
        ])
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching Enable Banking API"))?;
    if !res.status().is_success() {
        let code = res.status().as_u16();
        let txt = res.text().await.unwrap_or_default();
        return Err(AppError::bad_request(format!("Enable Banking error {code}: {txt}")));
    }
    let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid Enable Banking response"))?;
    Ok(body.get("aspsps").cloned().unwrap_or_else(|| json!([])))
}

pub async fn eb_start_auth(
    creds: &EnableBankingCreds,
    aspsp_name: &str,
    country: &str,
    redirect_url: &str,
    psu_type: &str,
    valid_days: i64,
) -> AppResult<Value> {
    let jwt = sign_enable_banking_jwt(&creds.app_id, &creds.pem)?;
    let state = Uuid::new_v4().to_string();
    let valid_until = (Utc::now() + Duration::days(valid_days.clamp(1, 180))).format("%Y-%m-%dT%H:%M:%SZ").to_string();
    let payload = json!({
        "access": { "valid_until": valid_until },
        "aspsp": { "name": aspsp_name, "country": country.to_uppercase() },
        "state": state,
        "redirect_url": redirect_url,
        "psu_type": psu_type,
    });
    let client = http_client()?;
    let res = client
        .post(format!("{ENABLE_BANKING_API}/auth"))
        .bearer_auth(jwt)
        .json(&payload)
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching Enable Banking API"))?;
    if !res.status().is_success() {
        let code = res.status().as_u16();
        let txt = res.text().await.unwrap_or_default();
        return Err(AppError::bad_request(format!("Enable Banking auth error {code}: {txt}")));
    }
    let mut body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid auth response"))?;
    if let Some(obj) = body.as_object_mut() {
        obj.insert("state".into(), json!(state));
    }
    Ok(body)
}

pub async fn eb_exchange_code(creds: &EnableBankingCreds, code: &str) -> AppResult<Value> {
    let jwt = sign_enable_banking_jwt(&creds.app_id, &creds.pem)?;
    let client = http_client()?;
    let res = client
        .post(format!("{ENABLE_BANKING_API}/sessions"))
        .bearer_auth(jwt)
        .json(&json!({ "code": code }))
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed exchanging Enable Banking code"))?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let txt = res.text().await.unwrap_or_default();
        return Err(AppError::bad_request(format!("Session exchange failed ({status}): {txt}")));
    }
    res.json().await.map_err(|_| AppError::bad_request("Invalid session payload"))
}

fn build_eb_tx_query_params(
    date_from: Option<&str>,
    date_to: Option<&str>,
    status_filter: Option<&str>,
    strategy: Option<&str>,
    continuation_key: Option<&str>,
) -> Vec<(&'static str, String)> {
    // Strict Berlin Group / XS2A gateways reject redundant filter params alongside continuation_key.
    if let Some(ck) = continuation_key {
        return vec![("continuation_key", ck.to_string())];
    }
    let mut params = Vec::new();
    if let Some(st) = status_filter {
        params.push(("transaction_status", st.to_string()));
    }
    if let Some(df) = date_from {
        params.push(("date_from", df.to_string()));
    }
    // Enable Banking ignores `date_to` when `strategy=longest`, so omit it to stay clean.
    if let Some(dt) = date_to {
        if strategy != Some("longest") {
            params.push(("date_to", dt.to_string()));
        }
    }
    if let Some(s) = strategy {
        params.push(("strategy", s.to_string()));
    }
    params
}

type EbTxFallback = (
    Option<String>,
    Option<String>,
    Option<&'static str>,
    Option<&'static str>,
    &'static str,
);

fn eb_fallback_variants(today: chrono::NaiveDate) -> Vec<EbTxFallback> {
    let fmt = |d: chrono::NaiveDate| d.format("%Y-%m-%d").to_string();
    let today_s = fmt(today);
    let d14 = fmt(today - chrono::Duration::days(14));

    // Keep fallback lean to avoid burning PSD2 daily request quotas on banks that reject /transactions.
    vec![
        (Some(d14), Some(today_s), None, None, "14d+to"),
        (None, None, None, None, "no-date"),
        (None, None, None, Some("longest"), "longest"),
    ]
}

fn extract_eb_error_status(msg: &str) -> &str {
    msg.strip_prefix("Transactions fetch error ")
        .and_then(|s| s.split(':').next())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("err")
}

async fn eb_fetch_transactions_query(
    creds: &EnableBankingCreds,
    account_uid: &str,
    date_from: Option<&str>,
    date_to: Option<&str>,
    status_filter: Option<&str>,
    strategy: Option<&str>,
) -> AppResult<Vec<Value>> {
    let jwt = sign_enable_banking_jwt(&creds.app_id, &creds.pem)?;
    let client = http_client()?;
    let mut all = Vec::new();
    let mut continuation: Option<String> = None;

    loop {
        let query = build_eb_tx_query_params(
            date_from,
            date_to,
            status_filter,
            strategy,
            continuation.as_deref(),
        );
        let req = client
            .get(format!("{ENABLE_BANKING_API}/accounts/{account_uid}/transactions"))
            .bearer_auth(&jwt)
            .query(&query);
        let res = req
            .send()
            .await
            .map_err(|_| AppError::bad_request("Failed fetching bank transactions"))?;
        if !res.status().is_success() {
            let status = res.status().as_u16();
            let txt = res.text().await.unwrap_or_default();
            return Err(AppError::bad_request(format!("Transactions fetch error {status}: {txt}")));
        }
        let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid transactions JSON"))?;
        if let Some(arr) = body.get("transactions").and_then(|v| v.as_array()) {
            all.extend(arr.iter().cloned());
        }
        continuation = body
            .get("continuation_key")
            .and_then(|v| v.as_str())
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string());
        if continuation.is_none() {
            break;
        }
    }
    Ok(all)
}

#[derive(Debug, Clone)]
pub struct EbFetchStats {
    pub book_count: usize,
    pub pdng_count: usize,
    pub unfiltered_count: usize,
    pub pdng_supported: bool,
    pub used_variant: Option<String>,
}

impl EbFetchStats {
    pub fn label(&self) -> String {
        let pdng = if self.pdng_supported {
            self.pdng_count.to_string()
        } else {
            "n/a".into()
        };
        let base = if self.unfiltered_count > 0 {
            format!("BOOK:{}, PDNG:{pdng}, ALL:{}", self.book_count, self.unfiltered_count)
        } else {
            format!("BOOK:{}, PDNG:{pdng}", self.book_count)
        };
        if let Some(ref v) = self.used_variant {
            format!("{base} [{v}]")
        } else {
            base
        }
    }
}

/// Fetches booked transactions plus optional pending (`PDNG`) transactions (ignored gracefully
/// when a bank does not support `PDNG`). Falls back through paired `date_from`/`date_to`
/// step-down windows, no-date calls, and Enable Banking `strategy` modes (`longest`/`default`)
/// when the initial fetch returns empty or errors with `ASPSP_ERROR`.
pub async fn eb_fetch_transactions_with_stats(
    creds: &EnableBankingCreds,
    account_uid: &str,
    date_from: Option<&str>,
) -> AppResult<(Vec<Value>, EbFetchStats)> {
    let mut stats = EbFetchStats {
        book_count: 0,
        pdng_count: 0,
        unfiltered_count: 0,
        pdng_supported: true,
        used_variant: None,
    };
    let mut first_err: Option<AppError> = None;

    let mut combined = Vec::new();
    let mut seen_ids = std::collections::HashSet::new();
    let mut push_unique = |row: Value| {
        let key = row
            .get("transaction_id")
            .or_else(|| row.get("entry_reference"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| sha256_hex(&row.to_string())[..32].to_string());
        if seen_ids.insert(key) {
            combined.push(row);
        }
    };

    match eb_fetch_transactions_query(creds, account_uid, date_from, None, Some("BOOK"), None).await {
        Ok(book_rows) => {
            stats.book_count = book_rows.len();
            for r in book_rows {
                push_unique(r);
            }
        }
        Err(e) => {
            first_err = Some(e);
        }
    }

    match eb_fetch_transactions_query(creds, account_uid, date_from, None, Some("PDNG"), None).await {
        Ok(pdng_rows) => {
            stats.pdng_count = pdng_rows.len();
            for r in pdng_rows {
                push_unique(r);
            }
        }
        Err(_) => {
            stats.pdng_supported = false;
        }
    }

    if stats.book_count == 0 && stats.pdng_count == 0 {
        match eb_fetch_transactions_query(creds, account_uid, date_from, None, None, None).await {
            Ok(raw_rows) => {
                stats.unfiltered_count = raw_rows.len();
                for r in raw_rows {
                    push_unique(r);
                }
                first_err = None;
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
        }
    }
    // Some banks transiently reject bare 90-day `date_from`; fall back to a lean 3-variant set
    // (`14d+to`, `no-date`, `longest`) and record each HTTP status when all variants fail.
    if stats.book_count == 0
        && stats.pdng_count == 0
        && stats.unfiltered_count == 0
        && (date_from.is_some() || first_err.is_some())
    {
        let today = chrono::Utc::now().date_naive();
        let mut any_ok_empty = false;
        let mut empty_variant: Option<String> = None;
        let mut failed_variants: Vec<String> = Vec::new();
        for (df, dt, status_opt, strategy, label) in eb_fallback_variants(today) {
            match eb_fetch_transactions_query(
                creds,
                account_uid,
                df.as_deref(),
                dt.as_deref(),
                status_opt,
                strategy,
            )
            .await
            {
                Ok(raw_rows) => {
                    if !raw_rows.is_empty() {
                        stats.unfiltered_count = raw_rows.len();
                        stats.used_variant = Some(label.to_string());
                        for r in raw_rows {
                            push_unique(r);
                        }
                        first_err = None;
                        break;
                    } else {
                        any_ok_empty = true;
                        if empty_variant.is_none() {
                            empty_variant = Some(label.to_string());
                        }
                    }
                }
                Err(e) => {
                    let code = extract_eb_error_status(&e.message).to_string();
                    failed_variants.push(format!("{label}:{code}"));
                    let is_rate_limited = code == "429";
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                    if is_rate_limited {
                        break;
                    }
                }
            }
        }
        if stats.unfiltered_count == 0 {
            if any_ok_empty {
                first_err = None;
                stats.used_variant = empty_variant;
            } else if !failed_variants.is_empty() {
                if let Some(ref mut err) = first_err {
                    err.message = format!("{} [tried: {}]", err.message, failed_variants.join(", "));
                }
            }
        }
    }
    drop(push_unique);
    if combined.is_empty() {
        if let Some(err) = first_err {
            return Err(err);
        }
    }
    Ok((combined, stats))
}

pub async fn eb_fetch_transactions(
    creds: &EnableBankingCreds,
    account_uid: &str,
    date_from: Option<&str>,
) -> AppResult<Vec<Value>> {
    eb_fetch_transactions_with_stats(creds, account_uid, date_from)
        .await
        .map(|(rows, _)| rows)
}

pub async fn eb_fetch_balances(creds: &EnableBankingCreds, account_uid: &str) -> AppResult<Vec<Value>> {
    let jwt = sign_enable_banking_jwt(&creds.app_id, &creds.pem)?;
    let client = http_client()?;
    let res = client
        .get(format!("{ENABLE_BANKING_API}/accounts/{account_uid}/balances"))
        .bearer_auth(jwt)
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed fetching bank balances"))?;
    if !res.status().is_success() {
        let status = res.status().as_u16();
        let txt = res.text().await.unwrap_or_default();
        return Err(AppError::bad_request(format!("Balances fetch error {status}: {txt}")));
    }
    let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid balances JSON"))?;
    Ok(body.get("balances").and_then(|v| v.as_array()).cloned().unwrap_or_default())
}

fn mask_iban(acc: &Value) -> String {
    let raw = acc
        .get("account_id")
        .and_then(|v| v.get("iban"))
        .or_else(|| acc.get("iban"))
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let clean: String = raw.chars().filter(|c| !c.is_whitespace()).collect();
    if clean.len() >= 4 {
        format!("••••{}", &clean[clean.len() - 4..])
    } else {
        String::new()
    }
}

fn suggest_local_account(conn: &Connection, bank_name: &str, account_name: &str, currency: &str) -> (Option<String>, String) {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, name, currency, provider FROM accounts WHERE is_active = 1 AND provider != 'manual_cash' AND account_type != 'broker_cash' ORDER BY CASE WHEN provider = 'manual' THEN 0 ELSE 1 END, name ASC",
    ) else {
        return (None, String::new());
    };
    let rows: Vec<(String, String, String, String)> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    let target = format!("{bank_name} {account_name}").to_lowercase();
    let mut best: Option<(i32, String, String)> = None;
    for (id, name, cur, prov) in rows {
        let mut score = 0;
        let mut reasons: Vec<&str> = Vec::new();
        if cur.eq_ignore_ascii_case(currency) {
            score += 2;
            reasons.push("same currency");
        }
        let n_low = name.to_lowercase();
        if !n_low.is_empty() && (target.contains(&n_low) || n_low.contains(&account_name.to_lowercase())) {
            score += 3;
            reasons.push("name match");
        }
        if prov == "manual" {
            score += 1;
        }
        if score >= 3 && best.as_ref().map(|b| score > b.0).unwrap_or(true) {
            best = Some((score, id, reasons.join(" + ")));
        }
    }
    match best {
        Some((_, id, reason)) => (Some(id), reason),
        None => (None, String::new()),
    }
}

/// Saves the encrypted Enable Banking session and queues newly discovered accounts for user mapping confirmation.
/// Already-linked `external_uid` values are preserved without creating duplicates.
pub fn store_eb_session_pending(conn: &Connection, keyring: &Keyring, session: &Value) -> AppResult<(String, usize, usize)> {
    let session_id = session
        .get("session_id")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::bad_request("Enable Banking session missing session_id"))?;
    let aspsp = session.get("aspsp");
    let aspsp_name = aspsp.and_then(|a| a.get("name")).and_then(|v| v.as_str()).unwrap_or("");
    let aspsp_country = aspsp.and_then(|a| a.get("country")).and_then(|v| v.as_str()).unwrap_or("");
    let accounts = session.get("accounts").and_then(|v| v.as_array()).cloned().unwrap_or_default();

    let mut acct_refs = Vec::new();
    let mut already_linked = 0usize;
    let mut pending_added = 0usize;

    for acc in &accounts {
        let uid = acc.get("uid").and_then(|v| v.as_str()).unwrap_or("");
        if uid.is_empty() {
            continue;
        }
        let name = acc
            .get("name")
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .or_else(|| acc.get("product").and_then(|v| v.as_str()))
            .unwrap_or(aspsp_name);
        let currency = acc.get("currency").and_then(|v| v.as_str()).unwrap_or("EUR").to_uppercase();
        let iban_masked = mask_iban(acc);
        acct_refs.push(json!({ "uid": uid, "name": name, "currency": currency, "iban_masked": iban_masked }));

        let linked: Option<String> = conn
            .query_row(
                "SELECT account_id FROM account_external_links WHERE provider = 'enablebanking' AND external_uid = ?1",
                [uid],
                |r| r.get(0),
            )
            .ok();
        if linked.is_some() {
            already_linked += 1;
            continue;
        }
        // Check legacy accounts created before mapping table existed.
        let legacy_id = format!("eb-{uid}");
        let has_legacy: i64 = conn
            .query_row("SELECT COUNT(*) FROM accounts WHERE id = ?1", [&legacy_id], |r| r.get(0))
            .unwrap_or(0);
        if has_legacy > 0 {
            conn.execute(
                "INSERT OR IGNORE INTO account_external_links(provider, external_uid, account_id, aspsp_name, iban_masked, is_active)
                 VALUES ('enablebanking', ?1, ?2, ?3, ?4, 1)",
                params![uid, legacy_id, aspsp_name, iban_masked],
            )?;
            already_linked += 1;
            continue;
        }

        let (suggested_id, reason) = suggest_local_account(conn, aspsp_name, name, &currency);
        conn.execute(
            "INSERT INTO pending_bank_accounts(provider, session_id, external_uid, aspsp_name, account_name, iban_masked, currency, suggested_account_id, match_reason, status)
             VALUES ('enablebanking', ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending')
             ON CONFLICT(external_uid) DO UPDATE SET
               session_id = excluded.session_id,
               aspsp_name = excluded.aspsp_name,
               account_name = excluded.account_name,
               iban_masked = excluded.iban_masked,
               currency = excluded.currency,
               suggested_account_id = excluded.suggested_account_id,
               match_reason = excluded.match_reason,
               status = 'pending'",
            params![session_id, uid, aspsp_name, name, iban_masked, currency, suggested_id, reason],
        )?;
        pending_added += 1;
    }

    let enc_accounts = keyring
        .encrypt(&json!(acct_refs).to_string(), &format!("provider_sessions:accounts_json:{session_id}"))
        .map_err(AppError::internal)?;
    conn.execute(
        "INSERT OR REPLACE INTO provider_sessions(session_id, provider, status, aspsp_name, aspsp_country, accounts_json, updated_at)
         VALUES (?1, 'enablebanking', 'active', ?2, ?3, ?4, CURRENT_TIMESTAMP)",
        params![session_id, aspsp_name, aspsp_country, enc_accounts],
    )?;
    Ok((session_id.to_string(), already_linked, pending_added))
}

/// Returns active `(local_account_id, external_uid, display_name)` targets for Enable Banking sync.
pub fn active_eb_sync_targets(conn: &Connection) -> Vec<(String, String, String)> {
    let mut targets: Vec<(String, String, String)> = conn
        .prepare(
            "SELECT l.account_id, l.external_uid, a.name
             FROM account_external_links l
             JOIN accounts a ON a.id = l.account_id
             WHERE l.provider = 'enablebanking' AND l.is_active = 1 AND a.is_active = 1",
        )
        .ok()
        .and_then(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .ok()
                .map(|rows| rows.flatten().collect())
        })
        .unwrap_or_default();
    if targets.is_empty() {
        // Fallback ONLY for legacy Enable Banking accounts that have no row in `account_external_links`.
        targets = conn
            .prepare(
                "SELECT id, external_id, name FROM accounts
                 WHERE provider = 'enablebanking' AND is_active = 1
                   AND id NOT IN (SELECT account_id FROM account_external_links WHERE provider = 'enablebanking')",
            )
            .ok()
            .and_then(|mut stmt| {
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                    .ok()
                    .map(|rows| rows.flatten().collect())
            })
            .unwrap_or_default();
    }
    targets
}

pub fn store_eb_session(conn: &Connection, keyring: &Keyring, session: &Value) -> AppResult<(String, usize)> {
    let (sid, linked, pending) = store_eb_session_pending(conn, keyring, session)?;
    Ok((sid, linked + pending))
}

fn normalized_merchant(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Checks if a transaction from another source (e.g. CSV) already matches date, amount, currency, and merchant.
pub fn has_cross_source_duplicate(
    conn: &Connection,
    account_id: &str,
    booked_at: &str,
    amount: f64,
    currency: &str,
    merchant: &str,
) -> bool {
    let norm_new = normalized_merchant(merchant);
    let Ok(mut stmt) = conn.prepare(
        "SELECT merchant_name FROM transactions
         WHERE account_id = ?1 AND booked_at = ?2 AND currency = ?3 AND abs(amount - ?4) < 0.005",
    ) else {
        return false;
    };
    let existing: Vec<String> = stmt
        .query_map(params![account_id, booked_at, currency, amount], |r| r.get(0))
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    for ex in existing {
        let norm_ex = normalized_merchant(&ex);
        if norm_new.is_empty() || norm_ex.is_empty() || norm_ex == norm_new || norm_ex.contains(&norm_new) || norm_new.contains(&norm_ex) {
            return true;
        }
    }
    false
}

pub fn store_eb_transactions(conn: &Connection, account_id: &str, rows: &[Value]) -> AppResult<(usize, usize)> {
    let mut inserted = 0usize;
    let mut skipped = 0usize;
    for row in rows {
        let amt_obj = row.get("transaction_amount");
        let raw_amt: f64 = amt_obj
            .and_then(|a| a.get("amount"))
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64()))
            .unwrap_or(0.0);
        let indicator = row.get("credit_debit_indicator").and_then(|v| v.as_str()).unwrap_or("");
        let amount = match indicator {
            "DBIT" => -raw_amt.abs(),
            "CRDT" => raw_amt.abs(),
            _ => raw_amt,
        };
        let currency = amt_obj.and_then(|a| a.get("currency")).and_then(|v| v.as_str()).unwrap_or("EUR").to_uppercase();
        let today_fallback = Utc::now().format("%Y-%m-%d").to_string();
        let booked_at = row
            .get("booking_date")
            .or_else(|| row.get("transaction_date"))
            .or_else(|| row.get("value_date"))
            .or_else(|| row.get("entry_date"))
            .and_then(|v| v.as_str())
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|| {
                if raw_amt.abs() > 0.0001 {
                    today_fallback.clone()
                } else {
                    String::new()
                }
            });
        if booked_at.is_empty() {
            continue;
        }
        let booked_at = booked_at.as_str();
        let external_id = row
            .get("transaction_id")
            .or_else(|| row.get("entry_reference"))
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .unwrap_or_else(|| sha256_hex(&row.to_string())[..32].to_string());
        let counterparty = if indicator == "DBIT" { row.get("creditor") } else { row.get("debtor") };
        let merchant = counterparty
            .and_then(|c| c.get("name"))
            .and_then(|v| v.as_str())
            .or_else(|| row.get("note").and_then(|v| v.as_str()))
            .unwrap_or("Unknown");
        let description = row
            .get("remittance_information")
            .and_then(|v| v.as_array())
            .map(|arr| arr.iter().filter_map(|x| x.as_str()).collect::<Vec<_>>().join(" | "))
            .filter(|s| !s.is_empty())
            .or_else(|| row.get("note").and_then(|v| v.as_str()).map(|s| s.to_string()))
            .unwrap_or_default();

        // Cross-source deduplication (prevents duplicate rows when linking an existing CSV/manual account)
        let exact_exists: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE account_id = ?1 AND external_id = ?2",
                params![account_id, external_id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if exact_exists > 0 || has_cross_source_duplicate(conn, account_id, booked_at, amount, &currency, merchant) {
            skipped += 1;
            continue;
        }

        // NO hardcoded rules: purely user-defined match_category!
        let cat = match_category(conn, merchant, &description)?.unwrap_or_else(|| "other".into());
        let n = conn.execute(
            "INSERT OR IGNORE INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, base_amount, base_currency, category_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?7, ?8)",
            params![account_id, external_id, booked_at, merchant, description, amount, currency, cat],
        )?;
        if n > 0 {
            let new_tx_id = conn.last_insert_rowid();
            let _ = crate::rules::apply_transfer_rules_to_tx(conn, new_tx_id);
            inserted += 1;
        } else {
            skipped += 1;
        }
    }
    Ok((inserted, skipped))
}

pub fn store_eb_balance(conn: &Connection, account_id: &str, account_name: &str, balances: &[Value]) -> AppResult<()> {
    let pick = balances
        .iter()
        .find(|b| b.get("balance_type").and_then(|v| v.as_str()) == Some("CLBD"))
        .or_else(|| balances.first());
    if let Some(b) = pick {
        let bal_obj = b.get("balance_amount");
        let amt: f64 = bal_obj
            .and_then(|a| a.get("amount"))
            .and_then(|v| v.as_str().and_then(|s| s.parse().ok()).or_else(|| v.as_f64()))
            .unwrap_or(0.0);
        let cur = bal_obj.and_then(|a| a.get("currency")).and_then(|v| v.as_str()).unwrap_or("EUR").to_uppercase();
        let today = Utc::now().format("%Y-%m-%d").to_string();
        conn.execute(
            "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
             VALUES (?1, ?2, ?3, ?4, ?5, 'enablebanking')",
            params![account_id, account_name, today, amt, cur],
        )?;
    }
    Ok(())
}

/* ================= eToro Read-Only API ================= */

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrokerPosition {
    pub symbol: String,
    pub name: String,
    pub asset_class: String,
    pub quantity: f64,
    pub avg_cost: f64,
    pub current_price: f64,
    pub currency: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct CashBalance {
    pub currency: String,
    pub amount: f64,
}

/// What a broker holds for the user. `cash` is `None` when the broker did not report it.
#[derive(Debug, Clone, Serialize)]
pub struct BrokerData {
    pub positions: Vec<BrokerPosition>,
    pub cash: Option<Vec<CashBalance>>,
}

impl BrokerData {
    /// Currencies that need an exchange rate.
    pub fn currencies(&self) -> impl Iterator<Item = &str> {
        let cash = self.cash.iter().flatten().filter(|c| c.amount != 0.0).map(|c| c.currency.as_str());
        self.positions.iter().map(|p| p.currency.as_str()).chain(cash)
    }
}

/// Adds up amounts per currency.
pub fn cash_balances(amounts: impl IntoIterator<Item = (String, f64)>) -> Vec<CashBalance> {
    let mut totals: std::collections::BTreeMap<String, f64> = Default::default();
    for (currency, amount) in amounts {
        *totals.entry(currency.to_uppercase()).or_default() += amount;
    }
    totals.into_iter().map(|(currency, amount)| CashBalance { currency, amount }).collect()
}

fn val_f64(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(|x| x.as_f64().or_else(|| x.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0.0)
}

fn pos_pnl(pos: &Value) -> f64 {
    if let Some(u) = pos.get("unrealizedPnL") {
        if let Some(v) = u.get("pnL").or_else(|| u.get("pnl")) {
            return v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())).unwrap_or(0.0);
        }
    }
    pos.get("pnL")
        .or_else(|| pos.get("pnl"))
        .and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok())))
        .unwrap_or(0.0)
}

pub fn normalize_etoro_portfolio(raw: &Value) -> Vec<BrokerPosition> {
    let portfolio = raw.get("clientPortfolio").unwrap_or(raw);
    let mut all_pos: Vec<&Value> = Vec::new();
    if let Some(arr) = portfolio.get("positions").and_then(|v| v.as_array()) {
        all_pos.extend(arr.iter());
    }
    if let Some(mirrors) = portfolio.get("mirrors").and_then(|v| v.as_array()) {
        for m in mirrors {
            if let Some(arr) = m.get("positions").and_then(|v| v.as_array()) {
                all_pos.extend(arr.iter());
            }
        }
    }

    let mut grouped: HashMap<String, (f64, f64, f64)> = HashMap::new(); // id -> (qty, invested, mkt_val)
    for pos in all_pos {
        let id = pos
            .get("instrumentID")
            .or_else(|| pos.get("instrumentId"))
            .map(|v| v.to_string().trim_matches('"').to_string())
            .unwrap_or_else(|| "unknown".into());
        let qty = val_f64(pos, "units");
        let invested = val_f64(pos, "amount");
        let mkt = (invested + pos_pnl(pos)).max(0.0);
        let entry = grouped.entry(id).or_insert((0.0, 0.0, 0.0));
        entry.0 += qty;
        entry.1 += invested;
        entry.2 += mkt;
    }

    grouped
        .into_iter()
        .map(|(id, (qty, invested, mkt))| {
            let avg_cost = if qty > 0.0 { invested / qty } else { 0.0 };
            let current_price = if qty > 0.0 { mkt / qty } else { 0.0 };
            BrokerPosition {
                symbol: format!("ETORO-{id}"),
                name: format!("eToro Instrument {id}"),
                asset_class: "Stock".into(),
                quantity: qty,
                avg_cost,
                current_price,
                currency: "USD".into(),
            }
        })
        .collect()
}

/// The account's own uninvested money plus the uninvested part of copied portfolios, in dollars.
fn etoro_cash(raw: &Value) -> Option<Vec<CashBalance>> {
    let portfolio = raw.get("clientPortfolio").unwrap_or(raw);
    let credit = portfolio["credit"].as_f64()?;
    let idle: f64 = portfolio["mirrors"].as_array().into_iter().flatten().map(|m| val_f64(m, "availableAmount")).sum();
    Some(cash_balances([("USD".to_string(), credit + idle)]))
}

async fn fetch_etoro_portfolio(creds: &BrokerCreds) -> AppResult<BrokerData> {
    let client = http_client()?;
    let res = client
        .get(format!("{}/api/v1/trading/info/{}/pnl", etoro_api(), creds.environment))
        .header("Accept", "application/json")
        .header("User-Agent", "FinanceOS/0.2")
        .header("x-request-id", Uuid::new_v4().to_string())
        .header("x-api-key", creds.public_key.as_str())
        .header("x-user-key", creds.user_key.as_str())
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching eToro public API"))?;
    if !res.status().is_success() {
        let code = res.status().as_u16();
        let txt = res.text().await.unwrap_or_default();
        return Err(AppError::bad_request(format!("eToro API error {code}: {txt}")));
    }
    let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid eToro JSON response"))?;
    let mut positions = normalize_etoro_portfolio(&body);

    // Best-effort ticker/name enrichment
    for p in &mut positions {
        if let Some(id_str) = p.symbol.strip_prefix("ETORO-") {
            if let Ok(resp) = client
                .get(format!("{}/api/v1/market-data/instruments", etoro_api()))
                .header("Accept", "application/json")
                .header("x-request-id", Uuid::new_v4().to_string())
                .header("x-api-key", creds.public_key.as_str())
                .header("x-user-key", creds.user_key.as_str())
                .query(&[("instrumentIds", id_str)])
                .send()
                .await
            {
                if let Ok(meta) = resp.json::<Value>().await {
                    if let Some(item) = meta.get("instrumentDisplayDatas").and_then(|v| v.as_array()).and_then(|a| a.first()) {
                        if let Some(sym) = item.get("symbolFull").and_then(|v| v.as_str()) {
                            p.symbol = sym.to_uppercase();
                        }
                        if let Some(name) = item.get("instrumentDisplayName").and_then(|v| v.as_str()) {
                            p.name = name.to_string();
                        }
                        if let Some(t) = item.get("instrumentTypeID").and_then(|v| v.as_i64()) {
                            p.asset_class = match t {
                                6 => "ETF".into(),
                                10 => "Crypto".into(),
                                _ => "Stock".into(),
                            };
                        }
                    }
                }
            }
        }
    }
    Ok(BrokerData { positions, cash: etoro_cash(&body) })
}

/* ================= Trading 212 Read-Only API ================= */

/// "AAPL_US_EQ" -> "AAPL", "VWCEd_EQ" -> "VWCE": drops the market and the exchange letter.
fn trading212_symbol(ticker: &str) -> String {
    let s = ticker.strip_suffix("_EQ").unwrap_or(ticker);
    let s = match s.rsplit_once('_') {
        Some((head, market)) if market.len() == 2 => head,
        _ => s,
    };
    let short = s.trim_end_matches(|c: char| c.is_ascii_lowercase());
    if short.is_empty() { s } else { short }.to_string()
}

/// Uses the account-currency amounts, so the values match the Trading 212 app and prices quoted in pence need no special case.
fn normalize_trading212_positions(raw: &Value, types: &HashMap<String, String>) -> Option<Vec<BrokerPosition>> {
    let mut out = Vec::new();
    for p in raw.as_array()? {
        let quantity = p["quantity"].as_f64()?;
        if quantity == 0.0 {
            continue;
        }
        let (ticker, wallet) = (p["instrument"]["ticker"].as_str()?, &p["walletImpact"]);
        out.push(BrokerPosition {
            symbol: trading212_symbol(ticker),
            name: p["instrument"]["name"].as_str().unwrap_or(ticker).to_string(),
            asset_class: types.get(ticker).cloned().unwrap_or_default(),
            quantity,
            avg_cost: wallet["totalCost"].as_f64()? / quantity,
            current_price: wallet["currentValue"].as_f64()? / quantity,
            currency: wallet["currency"].as_str()?.to_string(),
        });
    }
    Some(out)
}

fn trading212_cash(raw: &Value) -> Option<Vec<CashBalance>> {
    let cash = &raw["cash"];
    let amount = cash["availableToTrade"].as_f64()? + val_f64(cash, "inPies") + val_f64(cash, "reservedForOrders");
    Some(cash_balances([(raw["currency"].as_str()?.to_string(), amount)]))
}

async fn fetch_trading212_positions(creds: &BrokerCreds) -> AppResult<BrokerData> {
    let client = http_client()?;
    let get = |path: &str| {
        client
            .get(format!("{}/api/v0/equity/{path}", trading212_api(&creds.environment)))
            .basic_auth(creds.public_key.as_str(), Some(creds.user_key.as_str()))
            .send()
    };
    let res = get("positions").await.map_err(|_| AppError::bad_request("Failed reaching Trading 212 public API"))?;
    match res.status().as_u16() {
        200 => {}
        401 => return Err(AppError::bad_request("Trading 212 rejected the keys. Check both keys and the chosen environment")),
        403 => return Err(AppError::bad_request("This Trading 212 key may not read holdings. Check its Portfolio permission and IP restriction")),
        429 => return Err(AppError::bad_request("Trading 212 is receiving too many requests. Try again in a minute")),
        code => return Err(AppError::bad_request(format!("Trading 212 API error {code}"))),
    }
    let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid Trading 212 JSON response"))?;

    // Best effort: the full instrument list is the only place that tells an ETF from a stock.
    let mut types = HashMap::new();
    if body.as_array().is_some_and(|a| !a.is_empty()) {
        if let Ok(resp) = get("metadata/instruments").await {
            for item in resp.json::<Vec<Value>>().await.unwrap_or_default() {
                if let (Some(ticker), Some(kind)) = (item["ticker"].as_str(), item["type"].as_str()) {
                    let class = match kind {
                        "ETF" => "ETF",
                        "CRYPTO" | "CRYPTOCURRENCY" => "Crypto",
                        _ => "Stock",
                    };
                    types.insert(ticker.to_string(), class.to_string());
                }
            }
        }
    }
    let positions = normalize_trading212_positions(&body, &types).ok_or_else(|| AppError::bad_request("Invalid Trading 212 JSON response"))?;
    // Needs the key's account permission, which keys made for holdings only may lack.
    let cash = match get("account/summary").await {
        Ok(resp) if resp.status().is_success() => resp.json::<Value>().await.ok().and_then(|v| trading212_cash(&v)),
        _ => None,
    };
    Ok(BrokerData { positions, cash })
}

/* ================= OKX Read-Only API ================= */

/// Bank money on an exchange is cash, not a holding.
const FIAT: [&str; 12] = ["EUR", "USD", "GBP", "CHF", "PLN", "CZK", "SEK", "NOK", "DKK", "TRY", "AUD", "BRL"];

/// Adds up balances per coin and values them. Prices are per coin: (price, currency).
/// The exchanges do not report what was paid, so `avg_cost` stays 0 = unknown.
fn crypto_data(balances: Vec<(String, f64)>, price: impl Fn(&str) -> Option<(f64, &'static str)>) -> BrokerData {
    let (fiat, balances): (Vec<_>, Vec<_>) = balances.into_iter().partition(|(coin, _)| FIAT.contains(&coin.to_uppercase().as_str()));
    let mut totals: std::collections::BTreeMap<String, f64> = Default::default();
    for (coin, amount) in balances {
        *totals.entry(coin.to_uppercase()).or_default() += amount;
    }
    let positions = totals
        .into_iter()
        .filter(|(_, amount)| *amount != 0.0)
        .filter_map(|(coin, quantity)| {
            let known = price(&coin);
            // Leftovers worth less than a cent would only clutter the list. Coins without a price stay visible.
            if known.is_some_and(|(p, _)| (p * quantity).abs() < 0.01) {
                return None;
            }
            let (current_price, currency) = known.unwrap_or((0.0, "EUR"));
            Some(BrokerPosition {
                name: coin.clone(),
                symbol: coin,
                asset_class: "Crypto".into(),
                quantity,
                avg_cost: 0.0,
                current_price,
                currency: currency.into(),
            })
        })
        .collect();
    BrokerData { positions, cash: Some(cash_balances(fiat)) }
}

/// Outer error: temporary or unreadable, so the whole sync must stop. Inner error: OKX's own code.
async fn okx_get(client: &reqwest::Client, creds: &BrokerCreds, path: &str) -> AppResult<Result<Vec<Value>, String>> {
    use base64::Engine;
    use hmac::Mac;
    let timestamp = Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string();
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(creds.user_key.as_bytes()).map_err(|e| AppError::internal(e.to_string()))?;
    mac.update(format!("{timestamp}GET{path}").as_bytes());
    let res = client
        .get(format!("{}{path}", okx_api()))
        .header("OK-ACCESS-KEY", creds.public_key.as_str())
        .header("OK-ACCESS-SIGN", base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes()))
        .header("OK-ACCESS-TIMESTAMP", timestamp)
        .header("OK-ACCESS-PASSPHRASE", creds.passphrase.as_str())
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching OKX public API"))?;
    let status = res.status().as_u16();
    if status == 429 || status >= 500 {
        return Err(AppError::bad_request("OKX is busy or unavailable. Try again in a minute"));
    }
    let body: Value = res.json().await.map_err(|_| AppError::bad_request("Invalid OKX JSON response"))?;
    match body["code"].as_str() {
        Some("0") => body["data"].as_array().cloned().map(Ok).ok_or_else(|| AppError::bad_request("Invalid OKX JSON response")),
        Some(code) => Ok(Err(code.to_string())),
        None => Err(AppError::bad_request("Invalid OKX JSON response")),
    }
}

fn okx_error(code: String) -> AppError {
    AppError::bad_request(match code.as_str() {
        "50102" | "50107" | "50112" => "The clock on this computer is wrong, so OKX refused the request".to_string(),
        "50110" | "50120" | "50121" => "This OKX key may not read holdings. Check its Read permission and IP restriction".to_string(),
        "50103" | "50104" | "50105" | "50106" | "50111" | "50113" | "50114" | "50119" => {
            "OKX rejected the keys. Check the API key, secret key and passphrase".to_string()
        }
        _ => format!("OKX API error {code}"),
    })
}

async fn fetch_okx_positions(creds: &BrokerCreds) -> AppResult<BrokerData> {
    let client = http_client()?;
    let coin = |v: &Value, key: &str| (v["ccy"].as_str().unwrap_or("").to_string(), val_f64(v, key));
    let trading = okx_get(&client, creds, "/api/v5/account/balance").await?.map_err(okx_error)?;
    let funding = okx_get(&client, creds, "/api/v5/asset/balances").await?.map_err(okx_error)?;
    // Not every account has the earn products; OKX then answers with a code instead of a list.
    let savings = okx_get(&client, creds, "/api/v5/finance/savings/balance").await?.unwrap_or_default();
    let staking = okx_get(&client, creds, "/api/v5/finance/staking-defi/orders-active").await?.unwrap_or_default();
    let mut balances: Vec<(String, f64)> = Vec::new();
    balances.extend(trading.iter().filter_map(|a| a["details"].as_array()).flatten().map(|d| coin(d, "eq")));
    balances.extend(funding.iter().map(|d| coin(d, "bal")));
    balances.extend(savings.iter().map(|d| coin(d, "amt")));
    balances.extend(staking.iter().filter_map(|o| o["investData"].as_array()).flatten().map(|d| coin(d, "amt")));

    let mut prices: HashMap<String, (f64, &'static str)> = HashMap::new();
    for quote in ["USD", "EUR"] {
        // Euro prices come last, so they win.
        for t in okx_get(&client, creds, &format!("/api/v5/market/index-tickers?quoteCcy={quote}")).await?.map_err(okx_error)? {
            if let Some((base, _)) = t["instId"].as_str().and_then(|id| id.split_once('-')) {
                let price = val_f64(&t, "idxPx");
                if price > 0.0 {
                    prices.insert(base.to_string(), (price, quote));
                }
            }
        }
    }
    Ok(crypto_data(balances, |c| prices.get(c).copied()))
}

/* ================= Bitvavo Read-Only API ================= */

async fn fetch_bitvavo_positions(creds: &BrokerCreds) -> AppResult<BrokerData> {
    use hmac::Mac;
    let client = http_client()?;
    let invalid = || AppError::bad_request("Invalid Bitvavo JSON response");
    let timestamp = Utc::now().timestamp_millis().to_string();
    let mut mac = hmac::Hmac::<sha2::Sha256>::new_from_slice(creds.user_key.as_bytes()).map_err(|e| AppError::internal(e.to_string()))?;
    mac.update(format!("{timestamp}GET/v2/balance").as_bytes());
    let res = client
        .get(format!("{}/v2/balance", bitvavo_api()))
        .header("Bitvavo-Access-Key", creds.public_key.as_str())
        .header("Bitvavo-Access-Signature", hex::encode(mac.finalize().into_bytes()))
        .header("Bitvavo-Access-Timestamp", timestamp)
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching Bitvavo public API"))?;
    let status = res.status().as_u16();
    let body: Value = res.json().await.unwrap_or_default();
    if status != 200 {
        return Err(AppError::bad_request(match (status, body["errorCode"].as_i64().unwrap_or(0)) {
            (429, _) | (_, 105) => "Bitvavo is receiving too many requests. Try again in a minute".to_string(),
            (_, 304) => "The clock on this computer is wrong, so Bitvavo refused the request".to_string(),
            (_, 307 | 311) => "This Bitvavo key may not read holdings. Check its View access permission and IP restriction".to_string(),
            (_, 300..=310) => "Bitvavo rejected the keys. Check that the key is active and both keys are correct".to_string(),
            _ => format!("Bitvavo API error {status}"),
        }));
    }
    let balances = body.as_array().ok_or_else(invalid)?.iter();
    let balances = balances.map(|b| (b["symbol"].as_str().unwrap_or("").to_string(), val_f64(b, "available") + val_f64(b, "inOrder"))).collect();

    let res = client.get(format!("{}/v2/ticker/price", bitvavo_api())).send().await.map_err(|_| AppError::bad_request("Failed reaching Bitvavo public API"))?;
    let tickers: Vec<Value> = res.json().await.map_err(|_| invalid())?;
    let prices: HashMap<&str, f64> = tickers
        .iter()
        .filter_map(|t| Some((t["market"].as_str()?.strip_suffix("-EUR")?, val_f64(t, "price"))))
        .filter(|(_, price)| *price > 0.0)
        .collect();
    Ok(crypto_data(balances, |c| prices.get(c).map(|p| (*p, "EUR"))))
}

pub async fn fetch_broker_data(creds: &BrokerCreds) -> AppResult<BrokerData> {
    match creds.provider {
        "trading212" => fetch_trading212_positions(creds).await,
        "okx" => fetch_okx_positions(creds).await,
        "bitvavo" => fetch_bitvavo_positions(creds).await,
        _ => fetch_etoro_portfolio(creds).await,
    }
}

/// One account per currency, marked `broker_cash` so it can be told apart from money at a bank.
fn store_broker_cash(conn: &Connection, provider: &str, broker: &str, cash: &[CashBalance]) -> AppResult<()> {
    let today = Utc::now().format("%Y-%m-%d").to_string();
    for c in cash.iter().filter(|c| c.amount != 0.0) {
        let id = format!("broker-cash-{provider}-{}", c.currency.to_lowercase());
        conn.execute(
            "INSERT OR IGNORE INTO accounts(id, provider, external_id, name, currency, account_type) VALUES (?1, ?2, ?1, ?3, ?4, 'broker_cash')",
            params![id, provider, format!("{broker} · {}", c.currency), c.currency],
        )?;
    }
    let accounts: Vec<(String, String, String)> = conn
        .prepare("SELECT id, name, currency FROM accounts WHERE provider = ?1 AND account_type = 'broker_cash'")?
        .query_map([provider], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name, currency) in accounts {
        // A currency that is no longer listed has been spent.
        let amount = cash.iter().find(|c| c.currency == currency).map_or(0.0, |c| c.amount);
        // One balance per day, so syncing often does not pile up rows.
        conn.execute("DELETE FROM cash_balance_snapshots WHERE account_id = ?1 AND snapshot_date = ?2", params![id, today])?;
        conn.execute(
            "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![id, name, today, amount, currency, provider],
        )?;
    }
    Ok(())
}

/// An empty `asset_class` means unknown: the class from the previous sync is kept.
/// Cash the broker did not report keeps its last known balance.
pub fn replace_broker_data(conn: &Connection, provider: &str, data: &BrokerData) -> AppResult<usize> {
    let positions = &data.positions;
    let account = broker_name(provider).ok_or_else(|| AppError::bad_request(format!("Unknown provider: {provider}")))?;
    // Asset classes are the user's own list, so a crypto exchange adds "Crypto" only on its first sync.
    if matches!(provider, "okx" | "bitvavo") {
        let known: bool = conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM sync_runs WHERE provider = ?1 AND status = 'success') OR EXISTS (SELECT 1 FROM asset_classes WHERE lower(name) = 'crypto')",
            [provider],
            |r| r.get(0),
        )?;
        if !known {
            conn.execute(
                "INSERT INTO asset_classes(name, color, sort_order, is_system) SELECT 'Crypto', '#6d28d9', COALESCE(MAX(sort_order), 20) + 10, 0 FROM asset_classes",
                [],
            )?;
            conn.execute("INSERT OR IGNORE INTO allocation_targets(asset_class, target_pct) VALUES ('Crypto', 0.0)", [])?;
        }
    }
    let previous: HashMap<String, String> = conn
        .prepare("SELECT upper(symbol), asset_class FROM portfolio_positions WHERE account_name = ?1")?
        .query_map([account], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<Result<_, _>>()?;
    let mut overrides: HashMap<String, String> = HashMap::new();
    if let Ok(mut stmt) = conn.prepare("SELECT upper(symbol), asset_class FROM asset_class_overrides") {
        if let Ok(iter) = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
            for (sym, cls) in iter.flatten() {
                overrides.insert(sym, cls);
            }
        }
    }
    let mut registered_classes: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(mut stmt) = conn.prepare("SELECT lower(name) FROM asset_classes") {
        if let Ok(iter) = stmt.query_map([], |r| r.get::<_, String>(0)) {
            for n in iter.flatten() {
                registered_classes.insert(n);
            }
        }
    }

    // One transaction, so a failed refresh keeps the previous holdings and cash.
    let tx = conn.unchecked_transaction()?;
    tx.execute("DELETE FROM portfolio_positions WHERE account_name = ?1", [account])?;
    for p in positions {
        let sym_up = p.symbol.to_uppercase();
        let resolved_class = if let Some(ov) = overrides.get(&sym_up) {
            ov.clone()
        } else if p.asset_class.is_empty() {
            previous.get(&sym_up).cloned().unwrap_or_else(|| "Stock".into())
        } else if registered_classes.is_empty() || registered_classes.contains(&p.asset_class.to_lowercase()) {
            p.asset_class.clone()
        } else {
            "Stock".into()
        };
        conn.execute(
            "INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency)
             VALUES (?1, ?2, ?3, ?8, ?4, ?5, ?6, ?7)",
            params![p.symbol, p.name, resolved_class, p.quantity, p.avg_cost, p.current_price, p.currency, account],
        )?;
    }
    if let Some(cash) = &data.cash {
        store_broker_cash(&tx, provider, account, cash)?;
    }
    tx.commit()?;
    let today = Utc::now().format("%Y-%m-%d").to_string();
    let _ = record_net_worth_snapshot(conn, &today);
    conn.execute(
        "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES (?2, 'success', ?1, 'Read-only portfolio synced')",
        params![positions.len() as i64, provider],
    )?;
    Ok(positions.len())
}

/// Re-encrypts any `integration_credentials` or `provider_sessions` secrets that were
/// previously sealed with `old_kr` (e.g. legacy `.master.key`) so they are sealed strictly
/// under `new_kr` (the user's per-vault DEK). Safe & idempotent: rows already decryptable
/// with `new_kr` are left untouched.
pub fn reencrypt_legacy_vault_secrets(conn: &Connection, old_kr: &Keyring, new_kr: &Keyring) -> usize {
    if old_kr.key_fingerprint == new_kr.key_fingerprint {
        return 0;
    }
    let mut migrated = 0usize;
    let cred_rows: Vec<(String, Option<String>, Option<String>, Option<String>, Option<String>)> = conn
        .prepare("SELECT provider, application_id, private_key_pem, public_key, secret_key FROM integration_credentials")
        .ok()
        .map(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
                .ok()
                .map(|it| it.flatten().collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    for (provider, app_id, pem, pk, sk) in cred_rows {
        for (col, val_opt) in [
            ("application_id", app_id),
            ("private_key_pem", pem),
            ("public_key", pk),
            ("secret_key", sk),
        ] {
            let Some(raw) = val_opt else { continue };
            if raw.trim().is_empty() {
                continue;
            }
            let aad = format!("integration_credentials:{col}:{provider}");
            if new_kr.decrypt(&raw, &aad).is_ok() {
                continue;
            }
            if let Ok(pt) = old_kr.decrypt(&raw, &aad) {
                if let Ok(re_enc) = new_kr.encrypt(&pt, &aad) {
                    let sql = format!("UPDATE integration_credentials SET {col} = ?1 WHERE provider = ?2");
                    if conn.execute(&sql, params![re_enc, provider]).is_ok() {
                        migrated += 1;
                    }
                }
            }
        }
    }
    let sess_rows: Vec<(String, Option<String>)> = conn
        .prepare("SELECT session_id, accounts_json FROM provider_sessions")
        .ok()
        .map(|mut stmt| {
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .ok()
                .map(|it| it.flatten().collect())
                .unwrap_or_default()
        })
        .unwrap_or_default();
    for (sid, raw_opt) in sess_rows {
        let Some(raw) = raw_opt else { continue };
        if raw.trim().is_empty() {
            continue;
        }
        let aad = format!("provider_sessions:accounts_json:{sid}");
        if new_kr.decrypt(&raw, &aad).is_ok() {
            continue;
        }
        if let Ok(pt) = old_kr.decrypt(&raw, &aad) {
            if let Ok(re_enc) = new_kr.encrypt(&pt, &aad) {
                if conn
                    .execute(
                        "UPDATE provider_sessions SET accounts_json = ?1 WHERE session_id = ?2",
                        params![re_enc, sid],
                    )
                    .is_ok()
                {
                    migrated += 1;
                }
            }
        }
    }
    migrated
}

pub fn integration_overview(conn: &Connection, keyring: &Keyring) -> AppResult<Value> {
    let creds = |provider: &str| -> (bool, String, bool, String) {
        let row = conn
            .query_row(
                "SELECT application_id, private_key_pem, public_key, secret_key, environment FROM integration_credentials WHERE provider = ?1",
                [provider],
                |r| {
                    Ok((
                        r.get::<_, Option<String>>(0)?,
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                        r.get::<_, Option<String>>(3)?,
                        r.get::<_, Option<String>>(4)?,
                    ))
                },
            )
            .ok();
        let Some((app, pem, pk, sk, env)) = row else {
            return (false, String::new(), false, "real".into());
        };
        if provider == "enablebanking" {
            let masked = app
                .as_deref()
                .and_then(|s| keyring.decrypt(s, "integration_credentials:application_id:enablebanking").ok())
                .map(|p| mask_secret(&p))
                .unwrap_or_default();
            ( !masked.is_empty(), masked, pem.is_some(), "ais".into() )
        } else {
            let masked = pk
                .as_deref()
                .and_then(|s| keyring.decrypt(s, &format!("integration_credentials:public_key:{provider}")).ok())
                .map(|p| mask_secret(&p))
                .unwrap_or_default();
            ( !masked.is_empty(), masked, sk.is_some(), env.unwrap_or_else(|| "real".into()) )
        }
    };

    let (eb_has_app, eb_masked, eb_has_pem, _) = creds("enablebanking");
    let broker = |provider: &str| {
        let (has_pub, masked, has_sec, env) = creds(provider);
        json!({
            "configured": has_pub && has_sec,
            "has_public_key": has_pub,
            "public_key_masked": masked,
            "has_user_key": has_sec,
            "environment": env,
        })
    };
    let mut sess_stmt = conn.prepare(
        "SELECT aspsp_name, aspsp_country, status FROM provider_sessions
         WHERE provider = 'enablebanking' AND status = 'active'
         ORDER BY updated_at DESC",
    )?;
    let eb_session_list: Vec<Value> = sess_stmt
        .query_map([], |r| {
            Ok(json!({
                "aspsp_name": r.get::<_, String>(0)?,
                "aspsp_country": r.get::<_, String>(1)?,
                "status": r.get::<_, String>(2)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let eb_sessions = eb_session_list.len() as i64;
    let mut stmt = conn.prepare(
        "SELECT provider, status, imported_count, detail, finished_at FROM sync_runs ORDER BY id DESC LIMIT 8",
    )?;
    let runs: Vec<Value> = stmt
        .query_map([], |r| {
            Ok(json!({
                "provider": r.get::<_, String>(0)?,
                "status": r.get::<_, String>(1)?,
                "imported_count": r.get::<_, i64>(2)?,
                "detail": r.get::<_, String>(3)?,
                "finished_at": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let mut out = json!({
        "enable_banking": {
            "configured": eb_has_app && eb_has_pem,
            "has_application_id": eb_has_app,
            "application_id_masked": eb_masked,
            "has_private_key": eb_has_pem,
            "active_sessions": eb_sessions,
            "sessions": eb_session_list,
        },
        "recent_syncs": runs,
    });
    for (provider, _) in BROKERS {
        out[provider] = broker(provider);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shortens_trading212_tickers() {
        for (ticker, symbol) in [("AAPL_US_EQ", "AAPL"), ("VWCEd_EQ", "VWCE"), ("BRK_B_US_EQ", "BRK_B"), ("odd", "odd")] {
            assert_eq!(trading212_symbol(ticker), symbol);
        }
    }

    #[test]
    fn normalizes_etoro_portfolio_positions() {
        let sample = json!({
            "clientPortfolio": {
                "positions": [
                    { "instrumentID": 1001, "units": 2.5, "amount": 500.0, "unrealizedPnL": { "pnL": 75.0 } },
                    { "instrumentID": 1001, "units": 1.5, "amount": 300.0, "unrealizedPnL": { "pnL": 25.0 } }
                ]
            }
        });
        let out = normalize_etoro_portfolio(&sample);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].symbol, "ETORO-1001");
        assert!((out[0].quantity - 4.0).abs() < 0.001);
        assert!((out[0].avg_cost - 200.0).abs() < 0.001);
        assert!((out[0].current_price - 225.0).abs() < 0.001);
    }

    #[test]
    fn builds_clean_eb_query_params_for_pagination_and_strategy() {
        let p = build_eb_tx_query_params(
            Some("2026-10-01"),
            Some("2026-12-31"),
            Some("BOOK"),
            None,
            None,
        );
        assert_eq!(
            p,
            vec![
                ("transaction_status", "BOOK".into()),
                ("date_from", "2026-10-01".into()),
                ("date_to", "2026-12-31".into()),
            ]
        );

        let paged = build_eb_tx_query_params(
            Some("2026-10-01"),
            Some("2026-12-31"),
            Some("BOOK"),
            Some("longest"),
            Some("ck-123"),
        );
        assert_eq!(paged, vec![("continuation_key", "ck-123".into())]);

        let longest = build_eb_tx_query_params(
            Some("2026-10-01"),
            Some("2026-12-31"),
            None,
            Some("longest"),
            None,
        );
        assert_eq!(
            longest,
            vec![
                ("date_from", "2026-10-01".into()),
                ("strategy", "longest".into()),
            ]
        );
    }

    #[test]
    fn builds_lean_eb_fallback_variants_and_parses_status() {
        let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 31).unwrap();
        let variants = eb_fallback_variants(today);
        let labels: Vec<&str> = variants.iter().map(|v| v.4).collect();
        assert_eq!(labels, vec!["14d+to", "no-date", "longest"]);
        assert_eq!(variants[0].0.as_deref(), Some("2026-12-17"));
        assert_eq!(variants[0].1.as_deref(), Some("2026-12-31"));
        assert_eq!(
            extract_eb_error_status("Transactions fetch error 400: {\"error\":\"ASPSP_ERROR\"}"),
            "400"
        );
        assert_eq!(extract_eb_error_status("Failed fetching bank transactions"), "err");
    }
}
