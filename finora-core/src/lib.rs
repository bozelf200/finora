//! Lightweight offline-first core for Finora mobile (Option B, trimmed).
//!
//! Deliberately excludes desktop-only modules:
//! - MCP server (`mcp.rs`)
//! - LAN/TLS HTTP listener (`lan.rs`, `tls.rs`, `axum-server`, `rcgen`)
//! - Bank/broker OAuth & keys (`integrations.rs`, `jsonwebtoken`)
//! - Background scheduler (`scheduler.rs`) & CSV import (`csv_import.rs`)

use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose::STANDARD as B64, Engine as _};
use chrono::{DateTime, Datelike, NaiveDate, Utc};
use rand::RngCore;
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use uuid::Uuid;

pub const DEFAULT_CATEGORIES: &[(&str, &str, &str, i64, bool)] = &[
    ("housing", "Housing", "#132b52", 10, false),
    ("groceries", "Groceries", "#0e7c5a", 20, false),
    ("dining", "Dining", "#b93242", 30, false),
    ("transport", "Transport", "#1d4ed8", 40, false),
    ("utilities", "Utilities", "#8a5a12", 50, false),
    ("household", "Household", "#5b6b82", 60, false),
    ("recurring", "Recurring", "#4338ca", 70, false),
    ("health", "Health", "#0f766e", 80, false),
    ("travel", "Travel", "#2563eb", 90, false),
    ("income", "Income", "#15803d", 100, true),
    ("transfer", "Transfer", "#64748b", 110, true),
    ("other", "Uncategorized", "#94a3b8", 120, true),
];

pub fn now_rfc3339_ms() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

pub fn sha256_hex(input: &str) -> String {
    let mut h = Sha256::new();
    h.update(input.as_bytes());
    hex::encode(h.finalize())
}

pub fn normalize_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn compute_tx_content_hash(
    account_id: &str,
    booked_at: &str,
    amount: f64,
    currency: &str,
    merchant_name: &str,
    description: &str,
) -> String {
    let payload = format!(
        "{}|{}|{:.2}|{}|{}|{}",
        account_id.trim(),
        booked_at.trim(),
        amount,
        currency.trim().to_uppercase(),
        normalize_key(merchant_name),
        normalize_key(description),
    );
    sha256_hex(&payload)
}

/// Verifies a remote server's TLS certificate SHA-256 fingerprint (pinning).
pub fn verify_cert_pin(expected_pin: &str, actual_pin: &str) -> bool {
    let norm = |s: &str| {
        s.chars()
            .filter(|c| c.is_ascii_hexdigit())
            .collect::<String>()
            .to_lowercase()
    };
    let e = norm(expected_pin);
    let a = norm(actual_pin);
    !e.is_empty() && e.len() == a.len() && e == a
}

/// Lightweight AES-256-GCM helper for encrypting sensitive local cache fields.
pub fn seal_text(key_32: &[u8; 32], plaintext: &str) -> Result<String, String> {
    let cipher = Aes256Gcm::new_from_slice(key_32).map_err(|e| format!("key err: {e}"))?;
    let mut nonce_bytes = [0u8; 12];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let ct = cipher
        .encrypt(Nonce::from_slice(&nonce_bytes), plaintext.as_bytes())
        .map_err(|e| format!("encrypt err: {e}"))?;
    Ok(format!(
        "enc:v1:{}:{}",
        B64.encode(nonce_bytes),
        B64.encode(ct)
    ))
}

pub fn open_text(key_32: &[u8; 32], sealed: &str) -> Result<String, String> {
    let rest = sealed
        .strip_prefix("enc:v1:")
        .ok_or_else(|| "invalid sealed format".to_string())?;
    let (nb64, cb64) = rest
        .split_once(':')
        .ok_or_else(|| "invalid sealed payload".to_string())?;
    let nonce_bytes = B64.decode(nb64).map_err(|e| format!("b64 nonce: {e}"))?;
    let ct = B64.decode(cb64).map_err(|e| format!("b64 ct: {e}"))?;
    let cipher = Aes256Gcm::new_from_slice(key_32).map_err(|e| format!("key err: {e}"))?;
    let pt = cipher
        .decrypt(Nonce::from_slice(&nonce_bytes), ct.as_ref())
        .map_err(|_| "decrypt failed".to_string())?;
    String::from_utf8(pt).map_err(|e| format!("utf8 err: {e}"))
}

pub fn open_connection(path: &Path) -> Result<Connection, String> {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let conn = Connection::open(path).map_err(|e| format!("sqlite open: {e}"))?;
    let _ = conn.pragma_update(None, "journal_mode", "WAL");
    let _ = conn.pragma_update(None, "foreign_keys", "ON");
    let _ = conn.busy_timeout(std::time::Duration::from_secs(5));
    Ok(conn)
}

pub fn init_mobile_db(path: &Path) -> Result<(), String> {
    let conn = open_connection(path)?;
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS sync_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            sync_id TEXT UNIQUE,
            provider TEXT NOT NULL DEFAULT 'manual',
            external_id TEXT NOT NULL,
            name TEXT NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            account_type TEXT NOT NULL DEFAULT 'current',
            is_active INTEGER NOT NULL DEFAULT 1,
            updated_at TEXT NOT NULL DEFAULT '',
            deleted_at TEXT
        );
        CREATE TABLE IF NOT EXISTS categories (
            id TEXT PRIMARY KEY,
            sync_id TEXT UNIQUE,
            name TEXT NOT NULL UNIQUE,
            color TEXT NOT NULL DEFAULT '#64748b',
            sort_order INTEGER NOT NULL DEFAULT 100,
            monthly_budget REAL NOT NULL DEFAULT 0,
            is_system INTEGER NOT NULL DEFAULT 0,
            is_active INTEGER NOT NULL DEFAULT 1,
            updated_at TEXT NOT NULL DEFAULT '',
            deleted_at TEXT
        );
        CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            sync_id TEXT UNIQUE,
            name TEXT NOT NULL,
            date_from TEXT NOT NULL,
            date_to TEXT NOT NULL,
            color TEXT NOT NULL DEFAULT '#1d4ed8',
            is_completed INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL DEFAULT '',
            deleted_at TEXT
        );
        CREATE TABLE IF NOT EXISTS transactions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            sync_id TEXT NOT NULL UNIQUE,
            account_id TEXT NOT NULL REFERENCES accounts(id),
            external_id TEXT NOT NULL,
            booked_at TEXT NOT NULL,
            merchant_name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '',
            amount REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            category_id TEXT DEFAULT 'other',
            event_id INTEGER,
            is_recurring INTEGER NOT NULL DEFAULT 0,
            is_transfer INTEGER NOT NULL DEFAULT 0,
            is_hidden INTEGER NOT NULL DEFAULT 0,
            content_hash TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL,
            deleted_at TEXT,
            origin_device_id TEXT NOT NULL DEFAULT '',
            field_updated_at TEXT NOT NULL DEFAULT '{}',
            sync_state TEXT NOT NULL DEFAULT 'pending',
            UNIQUE(account_id, external_id)
        );
        CREATE TABLE IF NOT EXISTS merchant_category_rules (
            merchant_key TEXT PRIMARY KEY,
            merchant_name TEXT NOT NULL,
            category_id TEXT NOT NULL,
            is_enabled INTEGER NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS category_pattern_rules (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pattern TEXT NOT NULL,
            pattern_key TEXT NOT NULL UNIQUE,
            is_regex INTEGER NOT NULL DEFAULT 0,
            category_id TEXT NOT NULL,
            is_enabled INTEGER NOT NULL DEFAULT 1
        );
        CREATE TABLE IF NOT EXISTS sync_conflicts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            entity_type TEXT NOT NULL DEFAULT 'transaction',
            entity_sync_id TEXT NOT NULL,
            conflict_kind TEXT NOT NULL,
            peer_device_id TEXT NOT NULL DEFAULT '',
            peer_device_name TEXT NOT NULL DEFAULT '',
            local_snapshot_json TEXT NOT NULL,
            remote_snapshot_json TEXT NOT NULL,
            diff_fields_json TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'pending',
            resolution TEXT,
            created_at TEXT NOT NULL,
            resolved_at TEXT
        );
        CREATE TABLE IF NOT EXISTS tx_splits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            tx_sync_id TEXT NOT NULL,
            category_id TEXT NOT NULL DEFAULT 'other',
            amount REAL NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            is_loan INTEGER NOT NULL DEFAULT 0,
            borrower_name TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS repaid_tx_links (
            tx_sync_id TEXT PRIMARY KEY
        );
        CREATE INDEX IF NOT EXISTS idx_mob_tx_updated ON transactions(updated_at);
        CREATE INDEX IF NOT EXISTS idx_mob_tx_sync_state ON transactions(sync_state);
        CREATE INDEX IF NOT EXISTS idx_mob_splits_tx ON tx_splits(tx_sync_id);
        "#,
    )
    .map_err(|e| format!("schema init: {e}"))?;

    let _ = ensure_device_id(&conn)?;
    // Idempotent column migration for existing mobile DBs
    let _ = conn.execute("ALTER TABLE transactions ADD COLUMN is_hidden INTEGER NOT NULL DEFAULT 0", []);
    let now = now_rfc3339_ms();
    // Clean up legacy auto-seeded empty placeholder account if it has no transactions
    let _ = conn.execute(
        "DELETE FROM accounts WHERE id = 'manual-main' AND NOT EXISTS (SELECT 1 FROM transactions WHERE account_id = 'manual-main')",
        [],
    );

    for (id, name, color, order, is_sys) in DEFAULT_CATEGORIES {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO categories(id, sync_id, name, color, sort_order, is_system, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, Uuid::new_v4().to_string(), name, color, order, if *is_sys { 1 } else { 0 }, now],
        );
    }
    Ok(())
}

pub fn ensure_device_id(conn: &Connection) -> Result<String, String> {
    if let Ok(id) = conn.query_row("SELECT value FROM sync_meta WHERE key='device_id'", [], |r| {
        r.get::<_, String>(0)
    }) {
        if !id.is_empty() {
            return Ok(id);
        }
    }
    let id = format!("mob_{}", Uuid::new_v4().simple());
    conn.execute(
        "INSERT OR REPLACE INTO sync_meta(key, value) VALUES ('device_id', ?1)",
        params![id],
    )
    .map_err(|e| format!("device_id save: {e}"))?;
    Ok(id)
}

pub fn get_meta(conn: &Connection, key: &str) -> String {
    conn.query_row("SELECT value FROM sync_meta WHERE key = ?1", params![key], |r| {
        r.get::<_, String>(0)
    })
    .unwrap_or_default()
}

pub fn set_meta(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT OR REPLACE INTO sync_meta(key, value) VALUES (?1, ?2)",
        params![key, value],
    )
    .map_err(|e| format!("meta save: {e}"))?;
    Ok(())
}

pub fn get_last_cursor(conn: &Connection) -> String {
    get_meta(conn, "last_pull_cursor")
}

pub fn set_last_cursor(conn: &Connection, cursor: &str) -> Result<(), String> {
    set_meta(conn, "last_pull_cursor", cursor)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileAccount {
    pub id: String,
    pub sync_id: Option<String>,
    pub provider: String,
    pub name: String,
    pub currency: String,
    pub account_type: String,
    pub is_active: bool,
    pub tx_count: i64,
    pub balance: f64,
}

pub fn list_accounts(conn: &Connection) -> Result<Vec<MobileAccount>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.sync_id, a.provider, a.name, a.currency, a.account_type, a.is_active,
                    COUNT(CASE WHEN t.deleted_at IS NULL THEN 1 END) AS tx_count,
                    COALESCE(SUM(CASE WHEN t.deleted_at IS NULL AND t.is_transfer = 0 THEN t.amount ELSE 0 END), 0) AS bal
             FROM accounts a
             LEFT JOIN transactions t ON t.account_id = a.id
             WHERE a.deleted_at IS NULL
             GROUP BY a.id
             ORDER BY CASE WHEN a.provider='manual' THEN 0 ELSE 1 END, a.name ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(MobileAccount {
                id: r.get(0)?,
                sync_id: r.get(1)?,
                provider: r.get(2)?,
                name: r.get(3)?,
                currency: r.get(4)?,
                account_type: r.get(5)?,
                is_active: r.get::<_, i64>(6)? != 0,
                tx_count: r.get(7)?,
                balance: r.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn delete_account(conn: &Connection, id: &str) -> Result<(), String> {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        return Err("Account ID is required".into());
    }
    let provider: String = conn
        .query_row(
            "SELECT provider FROM accounts WHERE id = ?1 AND deleted_at IS NULL",
            [trimmed],
            |r| r.get(0),
        )
        .map_err(|_| "Account not found".to_string())?;
    if provider != "manual" {
        return Err("Synced bank accounts must be managed on desktop".into());
    }
    let tx_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions WHERE account_id = ?1 AND deleted_at IS NULL",
            [trimmed],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if tx_count > 0 {
        return Err("Delete or move transactions in this account first".into());
    }
    conn.execute(
        "DELETE FROM accounts WHERE id = ?1 AND provider = 'manual'",
        [trimmed],
    )
    .map_err(|e| format!("delete account: {e}"))?;
    Ok(())
}

pub fn create_account(
    conn: &Connection,
    name: &str,
    account_type: &str,
    currency: &str,
) -> Result<MobileAccount, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Account name is required".into());
    }
    let id = format!("manual-{}", Uuid::new_v4().simple());
    let sync_id = Uuid::new_v4().to_string();
    let cur = if currency.trim().is_empty() {
        "EUR".to_string()
    } else {
        currency.trim().to_uppercase()
    };
    let atype = match account_type.trim().to_lowercase().as_str() {
        "cash" | "current" | "savings" | "credit" => account_type.trim().to_lowercase(),
        _ => "cash".to_string(),
    };
    let now = now_rfc3339_ms();
    conn.execute(
        "INSERT INTO accounts(id, sync_id, provider, external_id, name, currency, account_type, is_active, updated_at)
         VALUES (?1, ?2, 'manual', ?1, ?3, ?4, ?5, 1, ?6)",
        params![id, sync_id, trimmed, cur, atype, now],
    )
    .map_err(|e| format!("create account: {e}"))?;
    Ok(MobileAccount {
        id,
        sync_id: Some(sync_id),
        provider: "manual".into(),
        name: trimmed.to_string(),
        currency: cur,
        account_type: atype,
        is_active: true,
        tx_count: 0,
        balance: 0.0,
    })
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MobileCategory {
    pub id: String,
    pub name: String,
    pub color: String,
    pub sort_order: i64,
    pub monthly_budget: f64,
    pub is_system: bool,
}

pub fn list_categories(conn: &Connection) -> Result<Vec<MobileCategory>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, color, sort_order, monthly_budget, is_system
             FROM categories WHERE deleted_at IS NULL AND is_active = 1
             ORDER BY sort_order ASC, name ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(MobileCategory {
                id: r.get(0)?,
                name: r.get(1)?,
                color: r.get(2)?,
                sort_order: r.get(3)?,
                monthly_budget: r.get(4)?,
                is_system: r.get::<_, i64>(5)? != 0,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
pub struct MobileConflict {
    pub id: i64,
    pub entity_type: String,
    pub entity_sync_id: String,
    pub conflict_kind: String,
    pub peer_device_id: String,
    pub peer_device_name: String,
    pub local_snapshot: Value,
    pub remote_snapshot: Value,
    pub diff_fields: Vec<String>,
    pub status: String,
    pub resolution: Option<String>,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

pub fn list_conflicts(conn: &Connection, include_resolved: bool) -> Result<Vec<MobileConflict>, String> {
    let sql = if include_resolved {
        "SELECT id, entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name,
                local_snapshot_json, remote_snapshot_json, diff_fields_json, status, resolution,
                created_at, resolved_at
         FROM sync_conflicts ORDER BY CASE WHEN status='pending' THEN 0 ELSE 1 END, id DESC LIMIT 100"
    } else {
        "SELECT id, entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name,
                local_snapshot_json, remote_snapshot_json, diff_fields_json, status, resolution,
                created_at, resolved_at
         FROM sync_conflicts WHERE status = 'pending' ORDER BY id DESC LIMIT 100"
    };
    let mut stmt = conn.prepare(sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            let loc_raw: String = r.get(6)?;
            let rem_raw: String = r.get(7)?;
            let diff_raw: String = r.get(8)?;
            Ok(MobileConflict {
                id: r.get(0)?,
                entity_type: r.get(1)?,
                entity_sync_id: r.get(2)?,
                conflict_kind: r.get(3)?,
                peer_device_id: r.get(4)?,
                peer_device_name: r.get(5)?,
                local_snapshot: serde_json::from_str(&loc_raw).unwrap_or(Value::Null),
                remote_snapshot: serde_json::from_str(&rem_raw).unwrap_or(Value::Null),
                diff_fields: serde_json::from_str(&diff_raw).unwrap_or_default(),
                status: r.get(9)?,
                resolution: r.get(10)?,
                created_at: r.get(11)?,
                resolved_at: r.get(12)?,
            })
        })
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn resolve_conflict(conn: &Connection, conflict_id: i64, resolution: &str) -> Result<Value, String> {
    let dev_id = ensure_device_id(conn)?;
    let (entity_sync_id, _kind, loc_raw, rem_raw): (String, String, String, String) = conn
        .query_row(
            "SELECT entity_sync_id, conflict_kind, local_snapshot_json, remote_snapshot_json
             FROM sync_conflicts WHERE id = ?1",
            params![conflict_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| "conflict not found".to_string())?;
    let local: SyncTransactionPayload =
        serde_json::from_str(&loc_raw).map_err(|e| format!("bad local snapshot: {e}"))?;
    let remote: SyncTransactionPayload =
        serde_json::from_str(&rem_raw).map_err(|e| format!("bad remote snapshot: {e}"))?;
    let now = now_rfc3339_ms();

    match resolution {
        "keep_local" => {
            conn.execute(
                "UPDATE transactions SET deleted_at=NULL, updated_at=?1, origin_device_id=?2, sync_state='pending' WHERE sync_id=?3",
                params![now, dev_id, local.sync_id],
            )
            .map_err(|e| e.to_string())?;
        }
        "keep_remote" => {
            let acc_id = if remote.account_id.trim().is_empty() { "manual-main" } else { remote.account_id.trim() };
            let _ = conn.execute(
                "INSERT OR IGNORE INTO accounts(id, sync_id, provider, external_id, name, currency, updated_at)
                 VALUES (?1, ?2, 'synced', ?1, ?1, ?3, ?4)",
                params![acc_id, Uuid::new_v4().to_string(), remote.currency, now],
            );
            let exists: i64 = conn
                .query_row("SELECT COUNT(*) FROM transactions WHERE sync_id=?1", params![remote.sync_id], |r| r.get(0))
                .unwrap_or(0);
            let ft_json = serde_json::to_string(&remote.field_updated_at).unwrap_or_else(|_| "{}".into());
            let hash = if remote.content_hash.is_empty() {
                compute_tx_content_hash(acc_id, &remote.booked_at, remote.amount, &remote.currency, &remote.merchant_name, &remote.description)
            } else {
                remote.content_hash.clone()
            };
            if exists > 0 {
                conn.execute(
                    "UPDATE transactions SET account_id=?1, booked_at=?2, merchant_name=?3, description=?4, note=?5,
                                             amount=?6, currency=?7, category_id=?8, is_recurring=?9, is_transfer=?10,
                                             content_hash=?11, deleted_at=?12, field_updated_at=?13, updated_at=?14, sync_state='synced'
                     WHERE sync_id=?15",
                    params![
                        acc_id, remote.booked_at, remote.merchant_name, remote.description, remote.note,
                        remote.amount, remote.currency, remote.category_id.clone().unwrap_or_else(|| "other".into()),
                        if remote.is_recurring { 1 } else { 0 }, if remote.is_transfer { 1 } else { 0 },
                        hash, remote.deleted_at, ft_json, now, remote.sync_id
                    ],
                )
                .map_err(|e| e.to_string())?;
            } else {
                let ext = if remote.external_id.is_empty() { format!("remote-{}", remote.sync_id) } else { remote.external_id.clone() };
                conn.execute(
                    "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                                              amount, currency, category_id, is_recurring, is_transfer, content_hash,
                                              updated_at, deleted_at, origin_device_id, field_updated_at, sync_state)
                     VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,'synced')",
                    params![
                        remote.sync_id, acc_id, ext, remote.booked_at, remote.merchant_name, remote.description, remote.note,
                        remote.amount, remote.currency, remote.category_id.clone().unwrap_or_else(|| "other".into()),
                        if remote.is_recurring { 1 } else { 0 }, if remote.is_transfer { 1 } else { 0 },
                        hash, now, remote.deleted_at, remote.origin_device_id, ft_json
                    ],
                )
                .map_err(|e| e.to_string())?;
            }
        }
        "confirm_delete" => {
            conn.execute(
                "UPDATE transactions SET deleted_at=?1, updated_at=?1, origin_device_id=?2, sync_state='pending' WHERE sync_id=?3",
                params![now, dev_id, local.sync_id],
            )
            .map_err(|e| e.to_string())?;
        }
        "keep_both" => {
            let new_sid = Uuid::new_v4().to_string();
            let acc_id = if remote.account_id.trim().is_empty() { "manual-main" } else { remote.account_id.trim() };
            let _ = conn.execute(
                "INSERT OR IGNORE INTO accounts(id, sync_id, provider, external_id, name, currency, updated_at)
                 VALUES (?1, ?2, 'synced', ?1, ?1, ?3, ?4)",
                params![acc_id, Uuid::new_v4().to_string(), remote.currency, now],
            );
            let ext = format!("dup-resolved-{new_sid}");
            let hash = compute_tx_content_hash(acc_id, &remote.booked_at, remote.amount, &remote.currency, &remote.merchant_name, &remote.description);
            let ft_json = serde_json::to_string(&remote.field_updated_at).unwrap_or_else(|_| "{}".into());
            conn.execute(
                "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                                          amount, currency, category_id, is_recurring, is_transfer, content_hash,
                                          updated_at, deleted_at, origin_device_id, field_updated_at, sync_state)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,NULL,?15,?16,'pending')",
                params![
                    new_sid, acc_id, ext, remote.booked_at, remote.merchant_name, remote.description, remote.note,
                    remote.amount, remote.currency, remote.category_id.clone().unwrap_or_else(|| "other".into()),
                    if remote.is_recurring { 1 } else { 0 }, if remote.is_transfer { 1 } else { 0 },
                    hash, now, dev_id, ft_json
                ],
            )
            .map_err(|e| e.to_string())?;
            let _ = conn.execute(
                "UPDATE transactions SET sync_state='pending' WHERE sync_id=?1",
                params![local.sync_id],
            );
        }
        "merge_bank" => {
            let note = if !local.note.trim().is_empty() { local.note.clone() } else { remote.note.clone() };
            let cat = local.category_id.clone().filter(|c| !c.is_empty() && c != "other")
                .or_else(|| remote.category_id.clone())
                .unwrap_or_else(|| "other".into());
            let hash = compute_tx_content_hash(&local.account_id, &remote.booked_at, remote.amount, &remote.currency, &remote.merchant_name, &remote.description);
            conn.execute(
                "UPDATE transactions SET booked_at=?1, merchant_name=?2, description=?3, note=?4, category_id=?5,
                                         content_hash=?6, updated_at=?7, origin_device_id=?8, sync_state='pending'
                 WHERE sync_id=?9",
                params![remote.booked_at, remote.merchant_name, remote.description, note, cat, hash, now, dev_id, local.sync_id],
            )
            .map_err(|e| e.to_string())?;
        }
        other => return Err(format!("unknown resolution: {other}")),
    }

    conn.execute(
        "UPDATE sync_conflicts SET status='resolved', resolution=?1, resolved_at=?2 WHERE id=?3",
        params![resolution, now, conflict_id],
    )
    .map_err(|e| e.to_string())?;
    let _ = entity_sync_id;
    Ok(json!({ "ok": true, "conflict_id": conflict_id, "resolution": resolution }))
}

pub fn upsert_accounts(conn: &Connection, rows: &[Value]) -> Result<usize, String> {
    let now = now_rfc3339_ms();
    let mut n = 0usize;
    for a in rows {
        let Some(id) = a.get("id").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let name = a.get("name").and_then(|v| v.as_str()).unwrap_or(id).trim();
        let provider = a.get("provider").and_then(|v| v.as_str()).unwrap_or("synced");
        let currency = a.get("currency").and_then(|v| v.as_str()).unwrap_or("EUR").to_uppercase();
        let atype = a.get("account_type").and_then(|v| v.as_str()).unwrap_or("current");
        let ext = a.get("external_id").and_then(|v| v.as_str()).unwrap_or(id);
        let active = if a.get("is_active").and_then(|v| v.as_bool()).unwrap_or(true) { 1 } else { 0 };
        conn.execute(
            "INSERT INTO accounts(id, sync_id, provider, external_id, name, currency, account_type, is_active, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               provider = excluded.provider,
               currency = excluded.currency,
               account_type = excluded.account_type,
               is_active = excluded.is_active,
               updated_at = excluded.updated_at",
            params![id, Uuid::new_v4().to_string(), provider, ext, name, currency, atype, active, now],
        )
        .map_err(|e| format!("upsert account: {e}"))?;
        n += 1;
    }
    Ok(n)
}

pub fn upsert_categories(conn: &Connection, rows: &[Value]) -> Result<usize, String> {
    let now = now_rfc3339_ms();
    let mut n = 0usize;
    for c in rows {
        let Some(id) = c.get("id").and_then(|v| v.as_str()).map(|s| s.trim()).filter(|s| !s.is_empty()) else {
            continue;
        };
        let name = c.get("name").and_then(|v| v.as_str()).unwrap_or(id).trim();
        let color = c.get("color").and_then(|v| v.as_str()).unwrap_or("#64748b");
        let order = c.get("sort_order").and_then(|v| v.as_i64()).unwrap_or(100);
        let budget = c.get("monthly_budget").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let is_sys = if c.get("is_system").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
        let _ = conn.execute(
            "DELETE FROM categories WHERE name = ?1 AND id != ?2",
            params![name, id],
        );
        conn.execute(
            "INSERT INTO categories(id, sync_id, name, color, sort_order, monthly_budget, is_system, is_active, updated_at, deleted_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, NULL)
             ON CONFLICT(id) DO UPDATE SET
               name = excluded.name,
               color = excluded.color,
               sort_order = excluded.sort_order,
               monthly_budget = excluded.monthly_budget,
               updated_at = excluded.updated_at",
            params![id, Uuid::new_v4().to_string(), name, color, order, budget, is_sys, now],
        )
        .map_err(|e| format!("upsert category: {e}"))?;
        n += 1;
    }
    Ok(n)
}

pub fn cycle_bounds_for_month(month: &str, start_day: u32) -> (String, String, String) {
    let sd = start_day.clamp(1, 28);
    let parsed = NaiveDate::parse_from_str(&format!("{}-01", month.trim().get(..7).unwrap_or("2026-12")), "%Y-%m-%d")
        .unwrap_or_else(|_| Utc::now().date_naive());
    let ym = parsed.format("%Y-%m").to_string();
    if sd == 1 {
        let from = format!("{ym}-01");
        let next = if parsed.month() == 12 {
            NaiveDate::from_ymd_opt(parsed.year() + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(parsed.year(), parsed.month() + 1, 1).unwrap()
        };
        let to = next.format("%Y-%m-%d").to_string();
        return (ym, from, to);
    }
    let prev = if parsed.month() == 1 {
        NaiveDate::from_ymd_opt(parsed.year() - 1, 12, sd).unwrap()
    } else {
        NaiveDate::from_ymd_opt(parsed.year(), parsed.month() - 1, sd).unwrap()
    };
    let end = NaiveDate::from_ymd_opt(parsed.year(), parsed.month(), sd).unwrap();
    (ym, prev.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string())
}

pub fn active_cycle_month(conn: &Connection) -> String {
    let sd: u32 = get_meta(conn, "month_start_day").parse().unwrap_or(1).clamp(1, 28);
    let today = Utc::now().date_naive();
    if sd > 1 && today.day() >= sd {
        let next = if today.month() == 12 {
            NaiveDate::from_ymd_opt(today.year() + 1, 1, 1).unwrap()
        } else {
            NaiveDate::from_ymd_opt(today.year(), today.month() + 1, 1).unwrap()
        };
        next.format("%Y-%m").to_string()
    } else {
        today.format("%Y-%m").to_string()
    }
}

pub fn sync_splits_and_repayments(conn: &Connection, desktop_txs: &[Value]) -> Result<Value, String> {
    conn.execute("DELETE FROM tx_splits", []).map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM repaid_tx_links", []).map_err(|e| e.to_string())?;
    let mut split_count = 0usize;
    let mut repaid_count = 0usize;

    for tx in desktop_txs {
        let splits = tx.get("splits").and_then(|v| v.as_array());
        let repaid = tx.get("repaid_receivables").and_then(|v| v.as_array());
        let has_splits = splits.map(|a| !a.is_empty()).unwrap_or(false);
        let has_repaid = repaid.map(|a| !a.is_empty()).unwrap_or(false);
        if !has_splits && !has_repaid {
            continue;
        }
        let acc = tx.get("account_id").and_then(|v| v.as_str()).unwrap_or("");
        let booked = tx.get("booked_at").and_then(|v| v.as_str()).unwrap_or("");
        let merch = tx.get("merchant_name").and_then(|v| v.as_str()).unwrap_or("");
        let amt = tx.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);

        let sid_opt: Option<String> = conn
            .query_row(
                "SELECT sync_id FROM transactions
                 WHERE deleted_at IS NULL AND account_id = ?1 AND booked_at = ?2
                   AND merchant_name = ?3 AND abs(amount - ?4) < 0.005
                 LIMIT 1",
                params![acc, booked, merch, amt],
                |r| r.get(0),
            )
            .ok();
        let Some(sync_id) = sid_opt else { continue };

        if let Some(arr) = splits {
            for s in arr {
                let cid = s.get("category_id").and_then(|v| v.as_str()).unwrap_or("other");
                let samt = s.get("amount").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let snote = s.get("note").and_then(|v| v.as_str()).unwrap_or("");
                let is_loan = if s.get("is_loan").and_then(|v| v.as_bool()).unwrap_or(false) { 1 } else { 0 };
                let borrower = s.get("borrower_name").and_then(|v| v.as_str()).unwrap_or("");
                conn.execute(
                    "INSERT INTO tx_splits(tx_sync_id, category_id, amount, note, is_loan, borrower_name)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![sync_id, cid, samt, snote, is_loan, borrower],
                )
                .map_err(|e| e.to_string())?;
                split_count += 1;
            }
        }
        if has_repaid {
            let _ = conn.execute(
                "INSERT OR IGNORE INTO repaid_tx_links(tx_sync_id) VALUES (?1)",
                params![sync_id],
            );
            repaid_count += 1;
        }
    }
    Ok(json!({ "splits": split_count, "repaid_links": repaid_count }))
}

pub fn mobile_dashboard_snapshot(conn: &Connection, month: &str) -> Result<Value, String> {
    let sd: u32 = get_meta(conn, "month_start_day").parse().unwrap_or(1).clamp(1, 28);
    let target_month = if month.trim().len() >= 7 {
        month.trim()[..7].to_string()
    } else {
        active_cycle_month(conn)
    };
    let (ym, date_from, date_to) = cycle_bounds_for_month(&target_month, sd);

    // Load splits map (including is_loan so lent portions are excluded from spending!)
    let mut splits_map: std::collections::HashMap<String, Vec<(String, f64, bool)>> = std::collections::HashMap::new();
    if let Ok(mut sstmt) = conn.prepare("SELECT tx_sync_id, category_id, amount, is_loan FROM tx_splits") {
        if let Ok(rows) = sstmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)? != 0,
            ))
        }) {
            for row in rows.flatten() {
                splits_map.entry(row.0).or_default().push((row.1, row.2, row.3));
            }
        }
    }
    let mut repaid_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(mut rstmt) = conn.prepare("SELECT tx_sync_id FROM repaid_tx_links") {
        if let Ok(rows) = rstmt.query_map([], |r| r.get::<_, String>(0)) {
            for sid in rows.flatten() {
                repaid_set.insert(sid);
            }
        }
    }
    let mut cat_meta: std::collections::HashMap<String, (String, String)> = std::collections::HashMap::new();
    if let Ok(mut cstmt) = conn.prepare("SELECT id, name, color FROM categories") {
        if let Ok(rows) = cstmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        }) {
            for (cid, name, color) in rows.flatten() {
                cat_meta.insert(cid, (name, color));
            }
        }
    }

    let mut income = 0.0f64;
    let mut spend = 0.0f64;
    let mut tx_count = 0i64;
    let mut uncat = 0i64;
    let mut cat_spend: std::collections::HashMap<String, (f64, i64)> = std::collections::HashMap::new();

    let mut stmt = conn
        .prepare(
            "SELECT sync_id, amount, COALESCE(category_id, 'other'), is_transfer, coalesce(is_hidden, 0)
             FROM transactions
             WHERE deleted_at IS NULL
               AND substr(booked_at, 1, 10) >= ?1 AND substr(booked_at, 1, 10) < ?2",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![date_from, date_to], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, f64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)? != 0,
                r.get::<_, i64>(4)? != 0,
            ))
        })
        .map_err(|e| e.to_string())?;

    for row in rows.flatten() {
        let (sid, amt, cat_id, is_transfer, is_hidden) = row;
        if is_hidden {
            continue;
        }
        tx_count += 1;
        if is_transfer {
            continue;
        }
        // Skip repaid loan inflows from income (matches desktop backend-rust)
        if amt > 0.0 && repaid_set.contains(&sid) {
            continue;
        }
        if let Some(splits) = splits_map.get(&sid) {
            for (sc, sa, is_loan) in splits {
                if *is_loan && *sa < 0.0 {
                    // Lent portion is a receivable, NOT personal spending
                    continue;
                }
                if *sa > 0.0 {
                    income += *sa;
                } else if *sa < 0.0 {
                    let v = -*sa;
                    spend += v;
                    let entry = cat_spend.entry(sc.clone()).or_insert((0.0, 0));
                    entry.0 += v;
                    entry.1 += 1;
                    if sc == "other" {
                        uncat += 1;
                    }
                }
            }
            continue;
        }
        if amt > 0.0 {
            income += amt;
        } else if amt < 0.0 {
            let v = -amt;
            spend += v;
            let entry = cat_spend.entry(cat_id.clone()).or_insert((0.0, 0));
            entry.0 += v;
            entry.1 += 1;
            if cat_id == "other" {
                uncat += 1;
            }
        }
    }

    let mut cat_vec: Vec<Value> = cat_spend
        .into_iter()
        .map(|(cid, (spent, cnt))| {
            let (name, color) = cat_meta
                .get(&cid)
                .cloned()
                .unwrap_or_else(|| (cid.clone(), "#94a3b8".into()));
            json!({ "id": cid, "name": name, "color": color, "spent": spent, "count": cnt })
        })
        .collect();
    cat_vec.sort_by(|a, b| {
        b["spent"]
            .as_f64()
            .unwrap_or(0.0)
            .partial_cmp(&a["spent"].as_f64().unwrap_or(0.0))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    cat_vec.truncate(10);

    Ok(json!({
        "month": ym,
        "date_from": date_from,
        "date_to": date_to,
        "month_start_day": sd,
        "income": income,
        "spending": spend,
        "net_cashflow": income - spend,
        "tx_count": tx_count,
        "uncategorized_count": uncat,
        "categories": cat_vec,
    }))
}

/// Purely user-defined offline category matcher (zero hardcoded rules).
pub fn match_category(conn: &Connection, merchant: &str, description: &str) -> Option<String> {
    let mkey = normalize_key(merchant);
    if !mkey.is_empty() {
        if let Ok(cat) = conn.query_row(
            "SELECT category_id FROM merchant_category_rules WHERE merchant_key = ?1 AND is_enabled = 1",
            params![mkey],
            |r| r.get::<_, String>(0),
        ) {
            return Some(cat);
        }
    }
    let hay = format!("{} {}", merchant, description);
    let hay_l = hay.to_lowercase();
    let mut stmt = conn
        .prepare("SELECT pattern, is_regex, category_id FROM category_pattern_rules WHERE is_enabled = 1 ORDER BY id ASC")
        .ok()?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? != 0,
                r.get::<_, String>(2)?,
            ))
        })
        .ok()?;
    for row in rows.flatten() {
        let (pat, is_rx, cat) = row;
        if is_rx {
            if let Ok(re) = Regex::new(&format!("(?i){pat}")) {
                if re.is_match(&hay) {
                    return Some(cat);
                }
            }
        } else if !pat.trim().is_empty() && hay_l.contains(&pat.trim().to_lowercase()) {
            return Some(cat);
        }
    }
    None
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncTransactionPayload {
    pub sync_id: String,
    #[serde(default)]
    pub account_id: String,
    #[serde(default)]
    pub external_id: String,
    pub booked_at: String,
    pub merchant_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub note: String,
    pub amount: f64,
    #[serde(default = "default_eur")]
    pub currency: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub event_id: Option<i64>,
    #[serde(default)]
    pub is_recurring: bool,
    #[serde(default)]
    pub is_transfer: bool,
    #[serde(default)]
    pub is_hidden: bool,
    #[serde(default)]
    pub content_hash: String,
    #[serde(default)]
    pub updated_at: String,
    #[serde(default)]
    pub deleted_at: Option<String>,
    #[serde(default)]
    pub origin_device_id: String,
    #[serde(default)]
    pub field_updated_at: BTreeMap<String, String>,
    #[serde(default)]
    pub sync_state: String,
}

fn default_eur() -> String {
    "EUR".into()
}

#[derive(Debug, Clone, Deserialize)]
pub struct NewMobileTx {
    #[serde(default)]
    pub account_id: String,
    pub booked_at: String,
    pub merchant_name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub note: String,
    pub amount: f64,
    #[serde(default = "default_eur")]
    pub currency: String,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub is_recurring: bool,
}

#[derive(Debug, Clone, Deserialize)]
pub struct UpdateMobileTx {
    #[serde(default)]
    pub note: Option<String>,
    #[serde(default)]
    pub category_id: Option<String>,
    #[serde(default)]
    pub event_id: Option<Option<i64>>,
    #[serde(default)]
    pub is_recurring: Option<bool>,
    #[serde(default)]
    pub is_transfer: Option<bool>,
    #[serde(default)]
    pub is_hidden: Option<bool>,
    #[serde(default)]
    pub amount: Option<f64>,
    #[serde(default)]
    pub booked_at: Option<String>,
}

fn parse_ts_ms(s: &str) -> i64 {
    DateTime::parse_from_rfc3339(s)
        .map(|d| d.timestamp_millis())
        .unwrap_or(0)
}

fn field_ts(map: &BTreeMap<String, String>, field: &str, fallback: &str) -> i64 {
    map.get(field)
        .map(|s| parse_ts_ms(s))
        .unwrap_or_else(|| parse_ts_ms(fallback))
}

fn date_diff_days(a: &str, b: &str) -> Option<i64> {
    let da = NaiveDate::parse_from_str(a.get(..10)?, "%Y-%m-%d").ok()?;
    let db = NaiveDate::parse_from_str(b.get(..10)?, "%Y-%m-%d").ok()?;
    Some((da - db).num_days().abs())
}

pub fn create_offline_tx(conn: &Connection, input: &NewMobileTx) -> Result<SyncTransactionPayload, String> {
    let dev_id = ensure_device_id(conn)?;
    let sync_id = Uuid::new_v4().to_string();
    let ext_id = format!("manual-{sync_id}");
    let account_id = input.account_id.trim().to_string();
    if account_id.is_empty() {
        return Err("Please create a manual account first".into());
    }
    let provider: String = conn
        .query_row(
            "SELECT provider FROM accounts WHERE id = ?1 AND deleted_at IS NULL",
            [&account_id],
            |r| r.get(0),
        )
        .map_err(|_| "Account not found".to_string())?;
    if provider != "manual" {
        return Err("Cannot manually record transactions into an auto-synced account".into());
    }
    let currency = input.currency.trim().to_uppercase();
    let cat = input
        .category_id
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| match_category(conn, &input.merchant_name, &input.description))
        .unwrap_or_else(|| "other".into());
    let now = now_rfc3339_ms();
    let hash = compute_tx_content_hash(
        &account_id,
        &input.booked_at,
        input.amount,
        &currency,
        &input.merchant_name,
        &input.description,
    );
    let mut ft = BTreeMap::new();
    ft.insert("category_id".into(), now.clone());
    ft.insert("note".into(), now.clone());
    ft.insert("is_recurring".into(), now.clone());
    let ft_json = serde_json::to_string(&ft).unwrap_or_else(|_| "{}".into());

    conn.execute(
        "INSERT INTO transactions(
            sync_id, account_id, external_id, booked_at, merchant_name, description, note,
            amount, currency, category_id, is_recurring, content_hash, updated_at,
            origin_device_id, field_updated_at, sync_state
         ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,'pending')",
        params![
            sync_id,
            account_id,
            ext_id,
            input.booked_at,
            input.merchant_name.trim(),
            input.description,
            input.note.trim(),
            input.amount,
            currency,
            cat,
            if input.is_recurring { 1 } else { 0 },
            hash,
            now,
            dev_id,
            ft_json,
        ],
    )
    .map_err(|e| format!("insert tx: {e}"))?;

    Ok(SyncTransactionPayload {
        sync_id,
        account_id,
        external_id: ext_id,
        booked_at: input.booked_at.clone(),
        merchant_name: input.merchant_name.trim().to_string(),
        description: input.description.clone(),
        note: input.note.trim().to_string(),
        amount: input.amount,
        currency,
        category_id: Some(cat),
        event_id: None,
        is_recurring: input.is_recurring,
        is_transfer: false,
        is_hidden: false,
        content_hash: hash,
        updated_at: now,
        deleted_at: None,
        origin_device_id: dev_id,
        field_updated_at: ft,
        sync_state: "pending".into(),
    })
}

pub fn update_offline_tx(conn: &Connection, sync_id: &str, patch: &UpdateMobileTx) -> Result<(), String> {
    let dev_id = ensure_device_id(conn)?;
    let now = now_rfc3339_ms();
    let (acc, booked, merch, desc, amt, cur, ft_raw, ext_id): (String, String, String, String, f64, String, String, String) = conn
        .query_row(
            "SELECT account_id, booked_at, merchant_name, description, amount, currency, coalesce(field_updated_at,'{}'), external_id
             FROM transactions WHERE sync_id = ?1",
            params![sync_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?)),
        )
        .map_err(|_| "transaction not found".to_string())?;
    let is_auto_synced = !ext_id.starts_with("manual-");
    if is_auto_synced {
        if let Some(new_amt) = patch.amount {
            if (new_amt - amt).abs() > 0.005 {
                return Err("Auto-synced transaction amount cannot be edited".into());
            }
        }
    }
    let mut ft: BTreeMap<String, String> = serde_json::from_str(&ft_raw).unwrap_or_default();

    if let Some(ref n) = patch.note {
        conn.execute("UPDATE transactions SET note=?1 WHERE sync_id=?2", params![n.trim(), sync_id]).map_err(|e| e.to_string())?;
        ft.insert("note".into(), now.clone());
    }
    if let Some(ref c) = patch.category_id {
        conn.execute("UPDATE transactions SET category_id=?1 WHERE sync_id=?2", params![c, sync_id]).map_err(|e| e.to_string())?;
        ft.insert("category_id".into(), now.clone());
    }
    if let Some(ev) = patch.event_id {
        conn.execute("UPDATE transactions SET event_id=?1 WHERE sync_id=?2", params![ev, sync_id]).map_err(|e| e.to_string())?;
        ft.insert("event_id".into(), now.clone());
    }
    if let Some(r) = patch.is_recurring {
        conn.execute("UPDATE transactions SET is_recurring=?1 WHERE sync_id=?2", params![if r { 1 } else { 0 }, sync_id]).map_err(|e| e.to_string())?;
        ft.insert("is_recurring".into(), now.clone());
    }
    if let Some(tr) = patch.is_transfer {
        conn.execute("UPDATE transactions SET is_transfer=?1 WHERE sync_id=?2", params![if tr { 1 } else { 0 }, sync_id]).map_err(|e| e.to_string())?;
        ft.insert("is_transfer".into(), now.clone());
    }
    if let Some(h) = patch.is_hidden {
        conn.execute("UPDATE transactions SET is_hidden=?1 WHERE sync_id=?2", params![if h { 1 } else { 0 }, sync_id]).map_err(|e| e.to_string())?;
        ft.insert("is_hidden".into(), now.clone());
    }
    let next_amt = if is_auto_synced { amt } else { patch.amount.unwrap_or(amt) };
    let next_date = patch.booked_at.clone().unwrap_or(booked);
    let next_hash = compute_tx_content_hash(&acc, &next_date, next_amt, &cur, &merch, &desc);
    let ft_json = serde_json::to_string(&ft).unwrap_or_else(|_| "{}".into());

    conn.execute(
        "UPDATE transactions SET amount=?1, booked_at=?2, content_hash=?3, field_updated_at=?4, updated_at=?5, origin_device_id=?6, sync_state='pending' WHERE sync_id=?7",
        params![next_amt, next_date, next_hash, ft_json, now, dev_id, sync_id],
    )
    .map_err(|e| format!("update tx: {e}"))?;
    Ok(())
}

pub fn soft_delete_offline_tx(conn: &Connection, sync_id: &str) -> Result<(), String> {
    let dev_id = ensure_device_id(conn)?;
    let now = now_rfc3339_ms();
    conn.execute(
        "UPDATE transactions SET deleted_at=?1, updated_at=?1, origin_device_id=?2, sync_state='pending' WHERE sync_id=?3",
        params![now, dev_id, sync_id],
    )
    .map_err(|e| format!("delete tx: {e}"))?;
    Ok(())
}

pub fn list_offline_txs(conn: &Connection) -> Result<Vec<SyncTransactionPayload>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                    amount, currency, category_id, event_id, is_recurring, is_transfer,
                    content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at,'{}'), sync_state, coalesce(is_hidden,0)
             FROM transactions WHERE deleted_at IS NULL ORDER BY booked_at DESC, id DESC LIMIT 300",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_tx_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn list_pending_outbox(conn: &Connection) -> Result<Vec<SyncTransactionPayload>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                    amount, currency, category_id, event_id, is_recurring, is_transfer,
                    content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at,'{}'), sync_state, coalesce(is_hidden,0)
             FROM transactions WHERE sync_state = 'pending' ORDER BY updated_at ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], map_tx_row)
        .map_err(|e| e.to_string())?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    Ok(rows)
}

pub fn mark_synced_except(conn: &Connection, sync_ids: &[String], conflict_sync_ids: &[String]) -> Result<(), String> {
    for sid in sync_ids {
        if conflict_sync_ids.contains(sid) {
            let _ = conn.execute("UPDATE transactions SET sync_state='conflict' WHERE sync_id=?1", params![sid]);
        } else {
            let _ = conn.execute("UPDATE transactions SET sync_state='synced' WHERE sync_id=?1", params![sid]);
        }
    }
    Ok(())
}

/// Applies pulled remote rows from desktop `/api/sync/pull` into mobile SQLite
/// using the exact same approved rules (skip identical, auto-merge LWW fields, conflict on amount/date/delete_vs_edit).
pub fn apply_remote_pull(
    conn: &Connection,
    peer_device_id: &str,
    peer_name: &str,
    rows: &[SyncTransactionPayload],
) -> Result<Value, String> {
    let mut inserted = 0usize;
    let mut skipped = 0usize;
    let mut merged = 0usize;
    let mut conflicts = 0usize;
    let now = now_rfc3339_ms();

    for rem in rows {
        if let Ok(local) = conn.query_row(
            "SELECT sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                    amount, currency, category_id, event_id, is_recurring, is_transfer,
                    content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at,'{}'), sync_state, coalesce(is_hidden,0)
             FROM transactions WHERE sync_id = ?1",
            params![rem.sync_id],
            map_tx_row,
        ) {
            if local.deleted_at.is_some() && rem.deleted_at.is_some() {
                skipped += 1;
                continue;
            }
            if local.deleted_at.is_some() != rem.deleted_at.is_some() {
                insert_conflict(conn, &rem.sync_id, "delete_vs_edit", peer_device_id, peer_name, &local, rem, &["deleted_at"])?;
                conflicts += 1;
                continue;
            }
            let same_amt = (local.amount - rem.amount).abs() < 0.005;
            let same_dt = local.booked_at == rem.booked_at;
            if !same_amt || !same_dt {
                let mut d = Vec::new();
                if !same_amt { d.push("amount"); }
                if !same_dt { d.push("booked_at"); }
                insert_conflict(conn, &rem.sync_id, "amount_date", peer_device_id, peer_name, &local, rem, &d)?;
                conflicts += 1;
                continue;
            }
            let mut next_ft = local.field_updated_at.clone();
            let mut cat = local.category_id.clone();
            let mut note = local.note.clone();
            let mut ev = local.event_id;
            let mut rec = local.is_recurring;
            let mut tr = local.is_transfer;
            let mut changed = false;

            if cat != rem.category_id && field_ts(&rem.field_updated_at, "category_id", &rem.updated_at) > field_ts(&local.field_updated_at, "category_id", &local.updated_at) {
                cat = rem.category_id.clone();
                next_ft.insert("category_id".into(), rem.updated_at.clone());
                changed = true;
            }
            if note != rem.note && field_ts(&rem.field_updated_at, "note", &rem.updated_at) > field_ts(&local.field_updated_at, "note", &local.updated_at) {
                note = rem.note.clone();
                next_ft.insert("note".into(), rem.updated_at.clone());
                changed = true;
            }
            if ev != rem.event_id && field_ts(&rem.field_updated_at, "event_id", &rem.updated_at) > field_ts(&local.field_updated_at, "event_id", &local.updated_at) {
                ev = rem.event_id;
                next_ft.insert("event_id".into(), rem.updated_at.clone());
                changed = true;
            }
            if rec != rem.is_recurring && field_ts(&rem.field_updated_at, "is_recurring", &rem.updated_at) > field_ts(&local.field_updated_at, "is_recurring", &local.updated_at) {
                rec = rem.is_recurring;
                next_ft.insert("is_recurring".into(), rem.updated_at.clone());
                changed = true;
            }
            if tr != rem.is_transfer && field_ts(&rem.field_updated_at, "is_transfer", &rem.updated_at) > field_ts(&local.field_updated_at, "is_transfer", &local.updated_at) {
                tr = rem.is_transfer;
                next_ft.insert("is_transfer".into(), rem.updated_at.clone());
                changed = true;
            }

            if changed {
                let ft_json = serde_json::to_string(&next_ft).unwrap_or_else(|_| "{}".into());
                conn.execute(
                    "UPDATE transactions SET category_id=?1, note=?2, event_id=?3, is_recurring=?4, is_transfer=?5, field_updated_at=?6, updated_at=?7, sync_state='synced' WHERE sync_id=?8",
                    params![cat, note, ev, if rec { 1 } else { 0 }, if tr { 1 } else { 0 }, ft_json, now, rem.sync_id],
                ).map_err(|e| e.to_string())?;
                merged += 1;
            } else {
                let _ = conn.execute("UPDATE transactions SET sync_state='synced' WHERE sync_id=?1", params![rem.sync_id]);
                skipped += 1;
            }
            continue;
        }

        // Ensure referenced account exists locally
        let acc_id = if rem.account_id.trim().is_empty() { "manual-main" } else { rem.account_id.trim() };
        let _ = conn.execute(
            "INSERT OR IGNORE INTO accounts(id, sync_id, provider, external_id, name, currency, updated_at)
             VALUES (?1, ?2, 'synced', ?1, ?1, ?3, ?4)",
            params![acc_id, Uuid::new_v4().to_string(), rem.currency, now],
        );

        // Fuzzy duplicate check ONLY between a manual offline entry and a bank/synced record
        // (never flag two distinct synced bank transactions from the same desktop server!).
        let rem_is_manual = rem.external_id.starts_with("manual-");
        let dup_found = if rem.deleted_at.is_none() {
            conn.prepare(
                "SELECT sync_id, booked_at, external_id FROM transactions WHERE account_id=?1 AND currency=?2 AND abs(amount - ?3) < 0.005 AND deleted_at IS NULL",
            )
            .ok()
            .and_then(|mut s| {
                s.query_map(params![acc_id, rem.currency, rem.amount], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
                })
                .ok()
                .map(|it| it.flatten().collect::<Vec<_>>())
            })
            .unwrap_or_default()
            .into_iter()
            .find(|(_, dt, ext)| {
                let loc_is_manual = ext.starts_with("manual-");
                loc_is_manual != rem_is_manual
                    && date_diff_days(dt, &rem.booked_at).map(|d| d <= 3).unwrap_or(false)
            })
        } else {
            None
        };
        if let Some((dup_sid, _, _)) = dup_found {
            if let Ok(loc) = conn.query_row(
                "SELECT sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                        amount, currency, category_id, event_id, is_recurring, is_transfer,
                        content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at,'{}'), sync_state, coalesce(is_hidden,0)
                 FROM transactions WHERE sync_id = ?1",
                params![dup_sid],
                map_tx_row,
            ) {
                insert_conflict(conn, &rem.sync_id, "bank_duplicate", peer_device_id, peer_name, &loc, rem, &["merchant_name", "booked_at"])?;
                conflicts += 1;
                continue;
            }
        }

        let ext = if rem.external_id.is_empty() { format!("remote-{}", rem.sync_id) } else { rem.external_id.clone() };
        let hash = if rem.content_hash.is_empty() {
            compute_tx_content_hash(acc_id, &rem.booked_at, rem.amount, &rem.currency, &rem.merchant_name, &rem.description)
        } else {
            rem.content_hash.clone()
        };
        let ft_json = serde_json::to_string(&rem.field_updated_at).unwrap_or_else(|_| "{}".into());
        conn.execute(
            "INSERT OR IGNORE INTO transactions(
                sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                amount, currency, category_id, event_id, is_recurring, is_transfer,
                content_hash, updated_at, deleted_at, origin_device_id, field_updated_at, sync_state
             ) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16,?17,?18,'synced')",
            params![
                rem.sync_id,
                acc_id,
                ext,
                rem.booked_at,
                rem.merchant_name,
                rem.description,
                rem.note,
                rem.amount,
                rem.currency,
                rem.category_id.clone().unwrap_or_else(|| "other".into()),
                rem.event_id,
                if rem.is_recurring { 1 } else { 0 },
                if rem.is_transfer { 1 } else { 0 },
                hash,
                if rem.updated_at.is_empty() { now.clone() } else { rem.updated_at.clone() },
                rem.deleted_at,
                rem.origin_device_id,
                ft_json,
            ],
        )
        .map_err(|e| format!("insert pulled tx: {e}"))?;
        inserted += 1;
    }

    Ok(json!({
        "inserted": inserted,
        "skipped": skipped,
        "merged": merged,
        "conflicts": conflicts,
    }))
}

pub fn mobile_sync_summary(conn: &Connection) -> Result<Value, String> {
    let device_id = ensure_device_id(conn)?;
    let pending_uploads: i64 = conn
        .query_row("SELECT COUNT(*) FROM transactions WHERE sync_state='pending'", [], |r| r.get(0))
        .unwrap_or(0);
    let pending_conflicts: i64 = conn
        .query_row("SELECT COUNT(*) FROM sync_conflicts WHERE status='pending'", [], |r| r.get(0))
        .unwrap_or(0);
    let total_tx: i64 = conn
        .query_row("SELECT COUNT(*) FROM transactions WHERE deleted_at IS NULL", [], |r| r.get(0))
        .unwrap_or(0);
    Ok(json!({
        "device_id": device_id,
        "last_cursor": get_last_cursor(conn),
        "pending_uploads": pending_uploads,
        "pending_conflicts": pending_conflicts,
        "total_transactions": total_tx,
        "last_sync_at": get_meta(conn, "last_sync_at"),
        "paired_url": get_meta(conn, "paired_url"),
        "paired_host": get_meta(conn, "paired_host"),
        "paired_cert_fp": get_meta(conn, "paired_cert_fp"),
        "paired_username": get_meta(conn, "paired_username"),
        "paired_vault_fp": get_meta(conn, "paired_vault_fp"),
        "device_name": get_meta(conn, "device_name"),
    }))
}

fn map_tx_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<SyncTransactionPayload> {
    let fraw: String = r.get(17)?;
    Ok(SyncTransactionPayload {
        sync_id: r.get(0)?,
        account_id: r.get(1)?,
        external_id: r.get(2)?,
        booked_at: r.get(3)?,
        merchant_name: r.get(4)?,
        description: r.get(5)?,
        note: r.get(6)?,
        amount: r.get(7)?,
        currency: r.get(8)?,
        category_id: r.get(9)?,
        event_id: r.get(10)?,
        is_recurring: r.get::<_, i64>(11)? != 0,
        is_transfer: r.get::<_, i64>(12)? != 0,
        content_hash: r.get(13)?,
        updated_at: r.get(14)?,
        deleted_at: r.get(15)?,
        origin_device_id: r.get(16)?,
        field_updated_at: serde_json::from_str(&fraw).unwrap_or_default(),
        sync_state: r.get(18)?,
        is_hidden: r.get::<_, i64>(19).unwrap_or(0) != 0,
    })
}

fn insert_conflict(
    conn: &Connection,
    entity_sync_id: &str,
    kind: &str,
    peer_id: &str,
    peer_name: &str,
    local: &SyncTransactionPayload,
    remote: &SyncTransactionPayload,
    diff_fields: &[&str],
) -> Result<(), String> {
    let now = now_rfc3339_ms();
    conn.execute(
        "INSERT INTO sync_conflicts(entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name, local_snapshot_json, remote_snapshot_json, diff_fields_json, status, created_at)
         VALUES ('transaction', ?1, ?2, ?3, ?4, ?5, ?6, ?7, 'pending', ?8)",
        params![
            entity_sync_id,
            kind,
            peer_id,
            peer_name,
            serde_json::to_string(local).unwrap_or_default(),
            serde_json::to_string(remote).unwrap_or_default(),
            serde_json::to_string(diff_fields).unwrap_or_else(|_| "[]".into()),
            now,
        ],
    )
    .map_err(|e| format!("insert conflict: {e}"))?;
    let _ = conn.execute(
        "UPDATE transactions SET sync_state='conflict' WHERE sync_id=?1",
        params![entity_sync_id],
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn mobile_offline_create_lww_merge_and_tombstone() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("mob.sqlite");
        init_mobile_db(&db).unwrap();
        let conn = open_connection(&db).unwrap();
        assert_eq!(list_accounts(&conn).unwrap().len(), 0);
        let acct = create_account(&conn, "Wallet", "cash", "EUR").unwrap();

        let tx = create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: acct.id.clone(),
                booked_at: "2026-12-29".into(),
                merchant_name: "Corner Bakery".into(),
                description: "".into(),
                note: "Morning coffee".into(),
                amount: -8.40,
                currency: "EUR".into(),
                category_id: Some("dining".into()),
                is_recurring: false,
            },
        )
        .unwrap();
        assert_eq!(list_pending_outbox(&conn).unwrap().len(), 1);

        // Remote updates category_id with newer timestamp -> auto-merged!
        let mut rem = tx.clone();
        rem.category_id = Some("groceries".into());
        rem.updated_at = "2099-01-01T00:00:00.000Z".into();
        rem.field_updated_at.insert("category_id".into(), rem.updated_at.clone());
        let r = apply_remote_pull(&conn, "mac-1", "MacBook Pro", &[rem]).unwrap();
        assert_eq!(r["merged"], 1);
        assert_eq!(r["conflicts"], 0);
        assert_eq!(list_offline_txs(&conn).unwrap()[0].category_id.as_deref(), Some("groceries"));

        // Soft delete creates pending tombstone
        soft_delete_offline_tx(&conn, &tx.sync_id).unwrap();
        assert_eq!(list_offline_txs(&conn).unwrap().len(), 0);
        assert_eq!(list_pending_outbox(&conn).unwrap().len(), 1);
    }

    #[test]
    fn mobile_accounts_dashboard_and_conflict_resolution() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("mob2.sqlite");
        init_mobile_db(&db).unwrap();
        let conn = open_connection(&db).unwrap();

        let acct = create_account(&conn, "Wallet Cash", "cash", "EUR").unwrap();
        assert_eq!(list_accounts(&conn).unwrap().len(), 1);
        assert!(list_categories(&conn).unwrap().len() >= 10);

        let empty_acct = create_account(&conn, "Temp", "cash", "EUR").unwrap();
        assert_eq!(list_accounts(&conn).unwrap().len(), 2);
        delete_account(&conn, &empty_acct.id).unwrap();
        assert_eq!(list_accounts(&conn).unwrap().len(), 1);

        let tx = create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: acct.id.clone(),
                booked_at: "2026-12-29".into(),
                merchant_name: "City Metro".into(),
                description: "".into(),
                note: "Day pass".into(),
                amount: -12.00,
                currency: "EUR".into(),
                category_id: Some("transport".into()),
                is_recurring: false,
            },
        )
        .unwrap();

        let dash = mobile_dashboard_snapshot(&conn, "2026-12").unwrap();
        assert_eq!(dash["spending"], 12.0);
        assert_eq!(dash["tx_count"], 1);

        // Remote changes amount -> creates amount_date conflict
        let mut rem = tx.clone();
        rem.amount = -15.50;
        let r = apply_remote_pull(&conn, "mac-1", "MacBook", &[rem]).unwrap();
        assert_eq!(r["conflicts"], 1);
        let conflicts = list_conflicts(&conn, false).unwrap();
        assert_eq!(conflicts.len(), 1);

        let res = create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: "".into(),
                booked_at: "2026-12-29".into(),
                merchant_name: "Test".into(),
                description: "".into(),
                note: "".into(),
                amount: -1.0,
                currency: "EUR".into(),
                category_id: None,
                is_recurring: false,
            },
        );
        assert!(res.is_err());

        // Cannot manually record transactions into an auto-synced bank account
        upsert_accounts(
            &conn,
            &[json!({ "id": "eb-bank-1", "provider": "enablebanking", "name": "ING", "currency": "EUR", "account_type": "current" })],
        )
        .unwrap();
        assert!(create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: "eb-bank-1".into(),
                booked_at: "2026-12-29".into(),
                merchant_name: "Manual test".into(),
                description: "".into(),
                note: "".into(),
                amount: -5.0,
                currency: "EUR".into(),
                category_id: None,
                is_recurring: false,
            },
        )
        .is_err());

        // Cannot delete account that holds transactions
        assert!(delete_account(&conn, &acct.id).is_err());
        // Keep remote updates local row and clears pending conflict
        resolve_conflict(&conn, conflicts[0].id, "keep_remote").unwrap();
        assert_eq!(list_conflicts(&conn, false).unwrap().len(), 0);
        assert!((list_offline_txs(&conn).unwrap()[0].amount - (-15.50)).abs() < 0.001);
        assert_eq!(list_offline_txs(&conn).unwrap()[0].sync_state, "synced");
    }

    #[test]
    fn split_loan_and_repayment_excluded_from_dashboard() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("mob3.sqlite");
        init_mobile_db(&db).unwrap();
        let conn = open_connection(&db).unwrap();
        set_meta(&conn, "month_start_day", "25").unwrap();
        let acct = create_account(&conn, "Checking", "current", "EUR").unwrap();

        let _tx_split = create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: acct.id.clone(),
                booked_at: "2026-12-29".into(),
                merchant_name: "J. Wei".into(),
                description: "".into(),
                note: "".into(),
                amount: -1010.0,
                currency: "EUR".into(),
                category_id: Some("other".into()),
                is_recurring: false,
            },
        )
        .unwrap();
        let _tx_repay = create_offline_tx(
            &conn,
            &NewMobileTx {
                account_id: acct.id.clone(),
                booked_at: "2026-12-29".into(),
                merchant_name: "Hr J Wei".into(),
                description: "".into(),
                note: "".into(),
                amount: 889.0,
                currency: "EUR".into(),
                category_id: Some("income".into()),
                is_recurring: false,
            },
        )
        .unwrap();

        sync_splits_and_repayments(
            &conn,
            &[
                json!({
                    "account_id": acct.id,
                    "booked_at": "2026-12-29",
                    "merchant_name": "J. Wei",
                    "amount": -1010.0,
                    "splits": [
                        { "category_id": "other", "amount": -889.0, "is_loan": true, "borrower_name": "J. Wei" },
                        { "category_id": "dining", "amount": -121.0, "is_loan": false }
                    ],
                    "repaid_receivables": []
                }),
                json!({
                    "account_id": acct.id,
                    "booked_at": "2026-12-29",
                    "merchant_name": "Hr J Wei",
                    "amount": 889.0,
                    "splits": [],
                    "repaid_receivables": [{ "id": 1 }]
                }),
            ],
        )
        .unwrap();

        let dash = mobile_dashboard_snapshot(&conn, "2027-01").unwrap();
        assert!((dash["spending"].as_f64().unwrap() - 121.0).abs() < 0.001);
        assert!((dash["income"].as_f64().unwrap() - 0.0).abs() < 0.001);
        assert!((dash["net_cashflow"].as_f64().unwrap() - (-121.0)).abs() < 0.001);
    }

    #[test]
    fn cert_pin_and_aes_gcm_roundtrip() {
        assert!(verify_cert_pin("8A:4F:C9:12", "8a4fc912"));
        assert!(!verify_cert_pin("8a4f", "beef"));
        let key = [7u8; 32];
        let sealed = seal_text(&key, "hello finora").unwrap();
        assert!(sealed.starts_with("enc:v1:"));
        assert_eq!(open_text(&key, &sealed).unwrap(), "hello finora");
    }
}
