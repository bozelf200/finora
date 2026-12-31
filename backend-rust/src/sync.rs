use crate::crypto::sha256_hex;
use crate::error::{AppError, AppResult};
use chrono::{DateTime, NaiveDate, Utc};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use uuid::Uuid;

pub const SYNC_ENTITIES: &[&str] = &[
    "accounts",
    "categories",
    "events",
    "transactions",
    "savings_goals",
    "savings_goal_entries",
];

/// Returns current UTC timestamp in RFC 3339 millisecond precision (sortable lexicographically).
pub fn now_rfc3339_ms() -> String {
    Utc::now().format("%Y-%m-%dT%H:%M:%S%.3fZ").to_string()
}

/// Normalizes a merchant string for fuzzy cross-source / manual-vs-bank matching.
pub fn normalize_merchant_key(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

/// Computes a deterministic SHA-256 fingerprint for a transaction's factual fields.
/// Two records with identical factual fields produce the exact same hash.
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
        normalize_merchant_key(merchant_name),
        normalize_merchant_key(description),
    );
    sha256_hex(&payload)
}

/// Generates or reads the persistent device ID for this Finora database instance.
pub fn ensure_device_id(conn: &Connection) -> AppResult<String> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT value FROM sync_meta WHERE key = 'device_id'",
            [],
            |r| r.get(0),
        )
        .ok();
    if let Some(id) = existing.filter(|s| !s.trim().is_empty()) {
        return Ok(id);
    }
    let id = format!("dev_{}", Uuid::new_v4().simple());
    conn.execute(
        "INSERT OR REPLACE INTO sync_meta(key, value) VALUES ('device_id', ?1)",
        params![id],
    )?;
    Ok(id)
}

/// Backfills missing `sync_id` and `content_hash` on existing databases idempotently.
pub fn backfill_sync_metadata(conn: &Connection) -> AppResult<()> {
    let device_id = ensure_device_id(conn)?;
    for table in SYNC_ENTITIES {
        let sql_sel = format!(
            "SELECT rowid FROM {table} WHERE sync_id IS NULL OR sync_id = ''"
        );
        let Ok(mut stmt) = conn.prepare(&sql_sel) else {
            continue;
        };
        let rowids: Vec<i64> = stmt
            .query_map([], |r| r.get(0))
            .ok()
            .map(|it| it.flatten().collect())
            .unwrap_or_default();
        drop(stmt);
        for rid in rowids {
            let sid = Uuid::new_v4().to_string();
            let sql_upd = format!(
                "UPDATE {table} SET sync_id = ?1, origin_device_id = CASE WHEN origin_device_id = '' THEN ?2 ELSE origin_device_id END WHERE rowid = ?3"
            );
            let _ = conn.execute(&sql_upd, params![sid, device_id, rid]);
        }
    }

    // Backfill content_hash on transactions
    if let Ok(mut stmt) = conn.prepare(
        "SELECT id, account_id, booked_at, amount, currency, merchant_name, description
         FROM transactions WHERE content_hash IS NULL OR content_hash = ''",
    ) {
        let rows: Vec<(i64, String, String, f64, String, String, String)> = stmt
            .query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                ))
            })
            .ok()
            .map(|it| it.flatten().collect())
            .unwrap_or_default();
        drop(stmt);
        for (id, acc, dt, amt, cur, merch, desc) in rows {
            let h = compute_tx_content_hash(&acc, &dt, amt, &cur, &merch, &desc);
            let _ = conn.execute(
                "UPDATE transactions SET content_hash = ?1 WHERE id = ?2",
                params![h, id],
            );
        }
    }

    Ok(())
}

/// Parses a field-level timestamp map (`{"category_id": "2026-...", "note": "..."}`).
pub fn parse_field_timestamps(raw: &str) -> BTreeMap<String, String> {
    serde_json::from_str::<BTreeMap<String, String>>(raw).unwrap_or_default()
}

/// Updates `field_updated_at` for specific edited fields on a transaction row.
pub fn stamp_tx_fields(conn: &Connection, tx_id: i64, fields: &[&str], device_id: &str) -> AppResult<()> {
    let now = now_rfc3339_ms();
    let raw: String = conn
        .query_row(
            "SELECT coalesce(field_updated_at, '{}') FROM transactions WHERE id = ?1",
            params![tx_id],
            |r| r.get(0),
        )
        .unwrap_or_else(|_| "{}".into());
    let mut map = parse_field_timestamps(&raw);
    for f in fields {
        map.insert((*f).to_string(), now.clone());
    }
    let next_json = serde_json::to_string(&map).unwrap_or_else(|_| "{}".into());
    conn.execute(
        "UPDATE transactions SET field_updated_at = ?1, updated_at = ?2, origin_device_id = ?3 WHERE id = ?4",
        params![next_json, now, device_id, tx_id],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncSplitPayload {
    pub category_id: String,
    #[serde(default)]
    pub event_id: Option<i64>,
    pub amount: f64,
    #[serde(default)]
    pub note: String,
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
    #[serde(default = "default_currency")]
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
    pub splits: Vec<SyncSplitPayload>,
}

fn default_currency() -> String {
    "EUR".into()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncPushRequest {
    pub device_id: String,
    #[serde(default)]
    pub device_name: String,
    #[serde(default)]
    pub transactions: Vec<SyncTransactionPayload>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPushResult {
    pub server_device_id: String,
    pub cursor: String,
    pub inserted_count: usize,
    pub skipped_count: usize,
    pub auto_merged_count: usize,
    pub conflict_count: usize,
    pub conflict_ids: Vec<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncPullResponse {
    pub server_device_id: String,
    pub since: String,
    pub next_cursor: String,
    pub has_more: bool,
    pub transactions: Vec<SyncTransactionPayload>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncConflictRow {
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
    pub resolution: String,
    pub created_at: String,
    pub resolved_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SyncStatus {
    pub device_id: String,
    pub latest_cursor: String,
    pub transaction_count: i64,
    pub pending_conflicts: i64,
    pub tombstone_count: i64,
    pub peers: Vec<Value>,
}

fn parse_ts_ms(s: &str) -> i64 {
    if let Ok(dt) = DateTime::parse_from_rfc3339(s) {
        return dt.timestamp_millis();
    }
    if let Ok(dt) = chrono::NaiveDateTime::parse_from_str(s, "%Y-%m-%d %H:%M:%S") {
        return dt.and_utc().timestamp_millis();
    }
    0
}

fn date_diff_days(a: &str, b: &str) -> Option<i64> {
    let da = NaiveDate::parse_from_str(a.get(..10)?, "%Y-%m-%d").ok()?;
    let db = NaiveDate::parse_from_str(b.get(..10)?, "%Y-%m-%d").ok()?;
    Some((da - db).num_days().abs())
}

fn normalize_splits_sig(splits: &[SyncSplitPayload]) -> String {
    let mut parts: Vec<String> = splits
        .iter()
        .map(|s| format!("{}:{:?}:{:.2}:{}", s.category_id, s.event_id, s.amount, s.note.trim()))
        .collect();
    parts.sort();
    parts.join("|")
}

fn load_tx_splits(conn: &Connection, tx_id: i64) -> Vec<SyncSplitPayload> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT category_id, event_id, amount, note FROM transaction_splits WHERE transaction_id = ?1 ORDER BY id ASC",
    ) else {
        return vec![];
    };
    stmt.query_map(params![tx_id], |r| {
        Ok(SyncSplitPayload {
            category_id: r.get(0)?,
            event_id: r.get(1)?,
            amount: r.get(2)?,
            note: r.get(3)?,
        })
    })
    .ok()
    .map(|it| it.flatten().collect())
    .unwrap_or_default()
}

struct LocalTxRow {
    id: i64,
    sync_id: String,
    account_id: String,
    external_id: String,
    booked_at: String,
    merchant_name: String,
    description: String,
    note: String,
    amount: f64,
    currency: String,
    category_id: Option<String>,
    event_id: Option<i64>,
    is_recurring: bool,
    is_transfer: bool,
    content_hash: String,
    updated_at: String,
    deleted_at: Option<String>,
    origin_device_id: String,
    field_updated_at: BTreeMap<String, String>,
    splits: Vec<SyncSplitPayload>,
}

impl LocalTxRow {
    fn to_payload(&self) -> SyncTransactionPayload {
        SyncTransactionPayload {
            sync_id: self.sync_id.clone(),
            account_id: self.account_id.clone(),
            external_id: self.external_id.clone(),
            booked_at: self.booked_at.clone(),
            merchant_name: self.merchant_name.clone(),
            description: self.description.clone(),
            note: self.note.clone(),
            amount: self.amount,
            currency: self.currency.clone(),
            category_id: self.category_id.clone(),
            event_id: self.event_id,
            is_recurring: self.is_recurring,
            is_transfer: self.is_transfer,
            content_hash: self.content_hash.clone(),
            updated_at: self.updated_at.clone(),
            deleted_at: self.deleted_at.clone(),
            origin_device_id: self.origin_device_id.clone(),
            field_updated_at: self.field_updated_at.clone(),
            splits: self.splits.clone(),
        }
    }
}

fn load_local_tx_by_sync_id(conn: &Connection, sync_id: &str) -> Option<LocalTxRow> {
    let mut row = conn
        .query_row(
            "SELECT id, sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                    amount, currency, category_id, event_id, is_recurring, is_transfer,
                    content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at, '{}')
             FROM transactions WHERE sync_id = ?1 LIMIT 1",
            params![sync_id],
            |r| {
                let fraw: String = r.get(18)?;
                Ok(LocalTxRow {
                    id: r.get(0)?,
                    sync_id: r.get(1)?,
                    account_id: r.get(2)?,
                    external_id: r.get(3)?,
                    booked_at: r.get(4)?,
                    merchant_name: r.get(5)?,
                    description: r.get(6)?,
                    note: r.get(7)?,
                    amount: r.get(8)?,
                    currency: r.get(9)?,
                    category_id: r.get(10)?,
                    event_id: r.get(11)?,
                    is_recurring: r.get::<_, i64>(12)? != 0,
                    is_transfer: r.get::<_, i64>(13)? != 0,
                    content_hash: r.get(14)?,
                    updated_at: r.get(15)?,
                    deleted_at: r.get(16)?,
                    origin_device_id: r.get(17)?,
                    field_updated_at: parse_field_timestamps(&fraw),
                    splits: vec![],
                })
            },
        )
        .ok()?;
    row.splits = load_tx_splits(conn, row.id);
    Some(row)
}

fn find_fuzzy_duplicate_tx(
    conn: &Connection,
    account_id: &str,
    booked_at: &str,
    amount: f64,
    currency: &str,
) -> Vec<LocalTxRow> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                amount, currency, category_id, event_id, is_recurring, is_transfer,
                content_hash, updated_at, deleted_at, origin_device_id, coalesce(field_updated_at, '{}')
         FROM transactions
         WHERE account_id = ?1 AND currency = ?2 AND abs(amount - ?3) < 0.005 AND deleted_at IS NULL",
    ) else {
        return vec![];
    };
    let rows: Vec<LocalTxRow> = stmt
        .query_map(params![account_id, currency, amount], |r| {
            let fraw: String = r.get(18)?;
            Ok(LocalTxRow {
                id: r.get(0)?,
                sync_id: r.get(1)?,
                account_id: r.get(2)?,
                external_id: r.get(3)?,
                booked_at: r.get(4)?,
                merchant_name: r.get(5)?,
                description: r.get(6)?,
                note: r.get(7)?,
                amount: r.get(8)?,
                currency: r.get(9)?,
                category_id: r.get(10)?,
                event_id: r.get(11)?,
                is_recurring: r.get::<_, i64>(12)? != 0,
                is_transfer: r.get::<_, i64>(13)? != 0,
                content_hash: r.get(14)?,
                updated_at: r.get(15)?,
                deleted_at: r.get(16)?,
                origin_device_id: r.get(17)?,
                field_updated_at: parse_field_timestamps(&fraw),
                splits: vec![],
            })
        })
        .ok()
        .map(|it| it.flatten().collect())
        .unwrap_or_default();
    rows.into_iter()
        .filter(|r| date_diff_days(&r.booked_at, booked_at).map(|d| d <= 3).unwrap_or(false))
        .collect()
}

fn insert_conflict(
    conn: &Connection,
    entity_type: &str,
    entity_sync_id: &str,
    conflict_kind: &str,
    peer_device_id: &str,
    peer_device_name: &str,
    local_snapshot: &Value,
    remote_snapshot: &Value,
    diff_fields: &[String],
) -> AppResult<i64> {
    let now = now_rfc3339_ms();
    conn.execute(
        "INSERT INTO sync_conflicts(
            entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name,
            local_snapshot_json, remote_snapshot_json, diff_fields_json, status, created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'pending', ?9)",
        params![
            entity_type,
            entity_sync_id,
            conflict_kind,
            peer_device_id,
            peer_device_name,
            local_snapshot.to_string(),
            remote_snapshot.to_string(),
            serde_json::to_string(diff_fields).unwrap_or_else(|_| "[]".into()),
            now,
        ],
    )?;
    Ok(conn.last_insert_rowid())
}

fn field_ts(map: &BTreeMap<String, String>, field: &str, fallback: &str) -> i64 {
    map.get(field)
        .map(|s| parse_ts_ms(s))
        .unwrap_or_else(|| parse_ts_ms(fallback))
}

fn is_manual_external_id(ext: &str) -> bool {
    ext.starts_with("manual-") || ext.starts_with("conflict-")
}

/// Applies a remote batch of transactions using the approved conflict rules:
/// - Identical `sync_id` + hash + metadata -> skip
/// - `category_id`, `note`, `event_id`, `is_recurring`, `is_transfer` -> complementary merge + field-level LWW
/// - `amount` / `booked_at` dual-edit -> `sync_conflicts` (`amount_date`)
/// - `transaction_splits` dual-edit -> `sync_conflicts` (`splits`)
/// - Delete vs Edit -> `sync_conflicts` (`delete_vs_edit`)
/// - Uncertain manual-vs-bank duplicate within ±3 days -> `sync_conflicts` (`bank_duplicate`)
pub fn apply_sync_push(conn: &Connection, req: &SyncPushRequest) -> AppResult<SyncPushResult> {
    let device_id = req.device_id.trim();
    if device_id.is_empty() {
        return Err(AppError::bad_request("Missing device_id"));
    }
    let device_name = if req.device_name.trim().is_empty() {
        device_id.to_string()
    } else {
        req.device_name.trim().to_string()
    };
    let server_device_id = ensure_device_id(conn)?;
    let now = now_rfc3339_ms();

    let mut inserted_count = 0usize;
    let mut skipped_count = 0usize;
    let mut auto_merged_count = 0usize;
    let mut conflict_ids = Vec::new();

    for raw in &req.transactions {
        let sync_id = raw.sync_id.trim();
        if sync_id.is_empty() {
            return Err(AppError::bad_request("Transaction missing sync_id"));
        }
        let account_id = if raw.account_id.trim().is_empty() {
            // Fallback to first active account if omitted
            conn.query_row(
                "SELECT id FROM accounts WHERE is_active = 1 AND account_type != 'broker_cash' ORDER BY created_at ASC LIMIT 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .map_err(|_| AppError::bad_request("No active account found for synced transaction"))?
        } else {
            raw.account_id.trim().to_string()
        };
        let currency = if raw.currency.trim().is_empty() {
            "EUR".into()
        } else {
            raw.currency.trim().to_uppercase()
        };
        let remote_hash = if raw.content_hash.trim().is_empty() {
            compute_tx_content_hash(
                &account_id,
                &raw.booked_at,
                raw.amount,
                &currency,
                &raw.merchant_name,
                &raw.description,
            )
        } else {
            raw.content_hash.trim().to_string()
        };
        let remote_updated = if raw.updated_at.trim().is_empty() {
            now.clone()
        } else {
            raw.updated_at.trim().to_string()
        };
        let remote_origin = if raw.origin_device_id.trim().is_empty() {
            device_id.to_string()
        } else {
            raw.origin_device_id.trim().to_string()
        };
        let ext_id = if raw.external_id.trim().is_empty() {
            format!("manual-{sync_id}")
        } else {
            raw.external_id.trim().to_string()
        };

        let mut normalized_remote = raw.clone();
        normalized_remote.account_id = account_id.clone();
        normalized_remote.currency = currency.clone();
        normalized_remote.external_id = ext_id.clone();
        normalized_remote.content_hash = remote_hash.clone();
        normalized_remote.updated_at = remote_updated.clone();
        normalized_remote.origin_device_id = remote_origin.clone();

        if let Some(local) = load_local_tx_by_sync_id(conn, sync_id) {
            // Case 1: Both soft-deleted -> skip
            if local.deleted_at.is_some() && normalized_remote.deleted_at.is_some() {
                skipped_count += 1;
                continue;
            }

            // Case 2: Delete vs Edit conflict (always requires user choice)
            if local.deleted_at.is_some() != normalized_remote.deleted_at.is_some() {
                let cid = insert_conflict(
                    conn,
                    "transaction",
                    sync_id,
                    "delete_vs_edit",
                    device_id,
                    &device_name,
                    &serde_json::to_value(local.to_payload())?,
                    &serde_json::to_value(&normalized_remote)?,
                    &vec!["deleted_at".into()],
                )?;
                conflict_ids.push(cid);
                continue;
            }

            // Case 3: Check exact equality -> skip
            let same_lww = local.category_id == normalized_remote.category_id
                && local.note == normalized_remote.note
                && local.event_id == normalized_remote.event_id
                && local.is_recurring == normalized_remote.is_recurring
                && local.is_transfer == normalized_remote.is_transfer;
            let same_splits =
                normalize_splits_sig(&local.splits) == normalize_splits_sig(&normalized_remote.splits);
            let same_amount = (local.amount - normalized_remote.amount).abs() < 0.005;
            let same_date = local.booked_at == normalized_remote.booked_at;

            if local.content_hash == remote_hash && same_lww && same_splits {
                skipped_count += 1;
                continue;
            }

            // Case 4: High-stakes conflicts -> amount/booked_at or splits dual-edit
            let mut high_diffs = Vec::new();
            if !same_amount {
                high_diffs.push("amount".into());
            }
            if !same_date {
                high_diffs.push("booked_at".into());
            }
            if !high_diffs.is_empty() {
                let cid = insert_conflict(
                    conn,
                    "transaction",
                    sync_id,
                    "amount_date",
                    device_id,
                    &device_name,
                    &serde_json::to_value(local.to_payload())?,
                    &serde_json::to_value(&normalized_remote)?,
                    &high_diffs,
                )?;
                conflict_ids.push(cid);
                continue;
            }

            if !same_splits {
                let cid = insert_conflict(
                    conn,
                    "transaction",
                    sync_id,
                    "splits",
                    device_id,
                    &device_name,
                    &serde_json::to_value(local.to_payload())?,
                    &serde_json::to_value(&normalized_remote)?,
                    &vec!["splits".into()],
                )?;
                conflict_ids.push(cid);
                continue;
            }

            // Case 5: Auto-merge / Field-level LWW for category_id, note, event_id, is_recurring, is_transfer
            let mut merged_ft = local.field_updated_at.clone();
            let mut next_cat = local.category_id.clone();
            let mut next_note = local.note.clone();
            let mut next_event = local.event_id;
            let mut next_rec = local.is_recurring;
            let mut next_tr = local.is_transfer;
            let mut changed = false;

            if local.category_id != normalized_remote.category_id {
                let lt = field_ts(&local.field_updated_at, "category_id", &local.updated_at);
                let rt = field_ts(&normalized_remote.field_updated_at, "category_id", &remote_updated);
                if rt > lt {
                    next_cat = normalized_remote.category_id.clone();
                    merged_ft.insert("category_id".into(), normalized_remote.field_updated_at.get("category_id").cloned().unwrap_or_else(|| remote_updated.clone()));
                    changed = true;
                }
            }
            if local.note != normalized_remote.note {
                let lt = field_ts(&local.field_updated_at, "note", &local.updated_at);
                let rt = field_ts(&normalized_remote.field_updated_at, "note", &remote_updated);
                if rt > lt {
                    next_note = normalized_remote.note.clone();
                    merged_ft.insert("note".into(), normalized_remote.field_updated_at.get("note").cloned().unwrap_or_else(|| remote_updated.clone()));
                    changed = true;
                }
            }
            if local.event_id != normalized_remote.event_id {
                let lt = field_ts(&local.field_updated_at, "event_id", &local.updated_at);
                let rt = field_ts(&normalized_remote.field_updated_at, "event_id", &remote_updated);
                if rt > lt {
                    next_event = normalized_remote.event_id;
                    merged_ft.insert("event_id".into(), normalized_remote.field_updated_at.get("event_id").cloned().unwrap_or_else(|| remote_updated.clone()));
                    changed = true;
                }
            }
            if local.is_recurring != normalized_remote.is_recurring {
                let lt = field_ts(&local.field_updated_at, "is_recurring", &local.updated_at);
                let rt = field_ts(&normalized_remote.field_updated_at, "is_recurring", &remote_updated);
                if rt > lt {
                    next_rec = normalized_remote.is_recurring;
                    merged_ft.insert("is_recurring".into(), normalized_remote.field_updated_at.get("is_recurring").cloned().unwrap_or_else(|| remote_updated.clone()));
                    changed = true;
                }
            }
            if local.is_transfer != normalized_remote.is_transfer {
                let lt = field_ts(&local.field_updated_at, "is_transfer", &local.updated_at);
                let rt = field_ts(&normalized_remote.field_updated_at, "is_transfer", &remote_updated);
                if rt > lt {
                    next_tr = normalized_remote.is_transfer;
                    merged_ft.insert("is_transfer".into(), normalized_remote.field_updated_at.get("is_transfer").cloned().unwrap_or_else(|| remote_updated.clone()));
                    changed = true;
                }
            }

            if changed {
                let ft_json = serde_json::to_string(&merged_ft).unwrap_or_else(|_| "{}".into());
                conn.execute(
                    "UPDATE transactions
                     SET category_id = ?1, note = ?2, event_id = ?3, is_recurring = ?4, is_transfer = ?5,
                         field_updated_at = ?6, updated_at = ?7, origin_device_id = ?8
                     WHERE id = ?9",
                    params![
                        next_cat,
                        next_note,
                        next_event,
                        if next_rec { 1 } else { 0 },
                        if next_tr { 1 } else { 0 },
                        ft_json,
                        now,
                        remote_origin,
                        local.id,
                    ],
                )?;
                auto_merged_count += 1;
            } else {
                skipped_count += 1;
            }
            continue;
        }

        // New sync_id: check if it matches a fuzzy local duplicate (±3 days, same amount/currency/account)
        if normalized_remote.deleted_at.is_none() {
            let candidates = find_fuzzy_duplicate_tx(
                conn,
                &account_id,
                &normalized_remote.booked_at,
                normalized_remote.amount,
                &currency,
            );
            if let Some(local_dup) = candidates.into_iter().next() {
                let norm_l = normalize_merchant_key(&local_dup.merchant_name);
                let norm_r = normalize_merchant_key(&normalized_remote.merchant_name);
                let merchant_matches = !norm_l.is_empty()
                    && !norm_r.is_empty()
                    && (norm_l == norm_r || norm_l.contains(&norm_r) || norm_r.contains(&norm_l));
                let cross_source =
                    is_manual_external_id(&local_dup.external_id) != is_manual_external_id(&ext_id);

                if merchant_matches && cross_source {
                    // Clean auto-merge: preserve bank facts, carry over non-empty user category/note/flags!
                    let mut merged_cat = local_dup.category_id.clone();
                    if merged_cat.as_deref().unwrap_or("other") == "other"
                        && normalized_remote.category_id.as_deref().unwrap_or("other") != "other"
                    {
                        merged_cat = normalized_remote.category_id.clone();
                    }
                    let merged_note = if local_dup.note.trim().is_empty() {
                        normalized_remote.note.clone()
                    } else {
                        local_dup.note.clone()
                    };
                    let merged_event = local_dup.event_id.or(normalized_remote.event_id);
                    let merged_rec = local_dup.is_recurring || normalized_remote.is_recurring;
                    let merged_tr = local_dup.is_transfer || normalized_remote.is_transfer;
                    conn.execute(
                        "UPDATE transactions
                         SET category_id = ?1, note = ?2, event_id = ?3, is_recurring = ?4, is_transfer = ?5, updated_at = ?6
                         WHERE id = ?7",
                        params![
                            merged_cat,
                            merged_note,
                            merged_event,
                            if merged_rec { 1 } else { 0 },
                            if merged_tr { 1 } else { 0 },
                            now,
                            local_dup.id,
                        ],
                    )?;
                    auto_merged_count += 1;
                    continue;
                }

                // Uncertain duplicate -> push into sync_conflicts for human decision
                let cid = insert_conflict(
                    conn,
                    "transaction",
                    sync_id,
                    "bank_duplicate",
                    device_id,
                    &device_name,
                    &serde_json::to_value(local_dup.to_payload())?,
                    &serde_json::to_value(&normalized_remote)?,
                    &vec!["merchant_name".into(), "booked_at".into()],
                )?;
                conflict_ids.push(cid);
                continue;
            }
        }

        // Clean insert (new record or new tombstone)
        let ft_json = serde_json::to_string(&normalized_remote.field_updated_at)
            .unwrap_or_else(|_| "{}".into());
        let cat = normalized_remote
            .category_id
            .clone()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "other".into());
        conn.execute(
            "INSERT INTO transactions(
                sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                amount, currency, base_amount, base_currency, category_id, event_id,
                is_recurring, is_transfer, content_hash, updated_at, deleted_at,
                origin_device_id, field_updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)",
            params![
                sync_id,
                account_id,
                ext_id,
                normalized_remote.booked_at,
                normalized_remote.merchant_name,
                normalized_remote.description,
                normalized_remote.note,
                normalized_remote.amount,
                currency,
                cat,
                normalized_remote.event_id,
                if normalized_remote.is_recurring { 1 } else { 0 },
                if normalized_remote.is_transfer { 1 } else { 0 },
                remote_hash,
                now,
                normalized_remote.deleted_at,
                remote_origin,
                ft_json,
            ],
        )?;
        let tx_id = conn.last_insert_rowid();
        for sp in &normalized_remote.splits {
            let _ = conn.execute(
                "INSERT INTO transaction_splits(transaction_id, category_id, event_id, amount, note)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![tx_id, sp.category_id, sp.event_id, sp.amount, sp.note],
            );
        }
        inserted_count += 1;
    }

    conn.execute(
        "INSERT INTO sync_peers(device_id, device_name, last_cursor, last_pushed_at, updated_at)
         VALUES (?1, ?2, ?3, ?3, ?3)
         ON CONFLICT(device_id) DO UPDATE SET
           device_name = excluded.device_name,
           last_pushed_at = excluded.last_pushed_at,
           updated_at = excluded.updated_at",
        params![device_id, device_name, now],
    )?;

    Ok(SyncPushResult {
        server_device_id,
        cursor: now,
        inserted_count,
        skipped_count,
        auto_merged_count,
        conflict_count: conflict_ids.len(),
        conflict_ids,
    })
}

pub fn pull_since(conn: &Connection, since: &str, limit: usize) -> AppResult<SyncPullResponse> {
    let server_device_id = ensure_device_id(conn)?;
    let lim = limit.clamp(1, 500) as i64;
    let since_clean = since.trim();

    let mut stmt = conn.prepare(
        "SELECT id, coalesce(sync_id, ''), account_id, coalesce(external_id, ''), booked_at,
                coalesce(merchant_name, ''), coalesce(description, ''), coalesce(note, ''),
                amount, coalesce(currency, 'EUR'), category_id, event_id, is_recurring, is_transfer,
                coalesce(content_hash, ''), coalesce(updated_at, ''), deleted_at,
                coalesce(origin_device_id, ''), coalesce(field_updated_at, '{}')
         FROM transactions
         WHERE updated_at > ?1
         ORDER BY updated_at ASC, id ASC
         LIMIT ?2",
    )?;
    let mut rows: Vec<LocalTxRow> = stmt
        .query_map(params![since_clean, lim + 1], |r| {
            let fraw: String = r.get(18)?;
            Ok(LocalTxRow {
                id: r.get(0)?,
                sync_id: r.get(1)?,
                account_id: r.get(2)?,
                external_id: r.get(3)?,
                booked_at: r.get(4)?,
                merchant_name: r.get(5)?,
                description: r.get(6)?,
                note: r.get(7)?,
                amount: r.get(8)?,
                currency: r.get(9)?,
                category_id: r.get(10)?,
                event_id: r.get(11)?,
                is_recurring: r.get::<_, i64>(12)? != 0,
                is_transfer: r.get::<_, i64>(13)? != 0,
                content_hash: r.get(14)?,
                updated_at: r.get(15)?,
                deleted_at: r.get(16)?,
                origin_device_id: r.get(17)?,
                field_updated_at: parse_field_timestamps(&fraw),
                splits: vec![],
            })
        })?
        .collect::<Result<_, _>>()?;
    let has_more = rows.len() > lim as usize;
    if has_more {
        rows.truncate(lim as usize);
    }
    for row in &mut rows {
        row.splits = load_tx_splits(conn, row.id);
    }
    let next_cursor = rows
        .last()
        .map(|r| r.updated_at.clone())
        .unwrap_or_else(|| {
            if since_clean.is_empty() {
                now_rfc3339_ms()
            } else {
                since_clean.to_string()
            }
        });
    let transactions = rows.into_iter().map(|r| r.to_payload()).collect();

    Ok(SyncPullResponse {
        server_device_id,
        since: since_clean.to_string(),
        next_cursor,
        has_more,
        transactions,
    })
}

pub fn list_conflicts(conn: &Connection, include_resolved: bool) -> AppResult<Vec<SyncConflictRow>> {
    let sql = if include_resolved {
        "SELECT id, entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name,
                local_snapshot_json, remote_snapshot_json, diff_fields_json, status, coalesce(resolution, ''),
                created_at, resolved_at
         FROM sync_conflicts ORDER BY CASE WHEN status='pending' THEN 0 ELSE 1 END, id DESC"
    } else {
        "SELECT id, entity_type, entity_sync_id, conflict_kind, peer_device_id, peer_device_name,
                local_snapshot_json, remote_snapshot_json, diff_fields_json, status, coalesce(resolution, ''),
                created_at, resolved_at
         FROM sync_conflicts WHERE status = 'pending' ORDER BY id ASC"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt
        .query_map([], |r| {
            let local_raw: String = r.get(6)?;
            let remote_raw: String = r.get(7)?;
            let diff_raw: String = r.get(8)?;
            Ok(SyncConflictRow {
                id: r.get(0)?,
                entity_type: r.get(1)?,
                entity_sync_id: r.get(2)?,
                conflict_kind: r.get(3)?,
                peer_device_id: r.get(4)?,
                peer_device_name: r.get(5)?,
                local_snapshot: serde_json::from_str(&local_raw).unwrap_or(Value::Null),
                remote_snapshot: serde_json::from_str(&remote_raw).unwrap_or(Value::Null),
                diff_fields: serde_json::from_str(&diff_raw).unwrap_or_default(),
                status: r.get(9)?,
                resolution: r.get(10)?,
                created_at: r.get(11)?,
                resolved_at: r.get(12)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    Ok(rows)
}

pub fn resolve_conflict(conn: &Connection, conflict_id: i64, resolution: &str) -> AppResult<Value> {
    let resolution = resolution.trim();
    if !matches!(resolution, "keep_local" | "use_remote" | "keep_both") {
        return Err(AppError::bad_request(
            "resolution must be 'keep_local', 'use_remote', or 'keep_both'",
        ));
    }
    let (entity_sync_id, conflict_kind, remote_raw): (String, String, String) = conn
        .query_row(
            "SELECT entity_sync_id, conflict_kind, remote_snapshot_json
             FROM sync_conflicts WHERE id = ?1 AND status = 'pending'",
            params![conflict_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| AppError::not_found("Pending sync conflict not found"))?;
    let remote: SyncTransactionPayload = serde_json::from_str(&remote_raw)
        .map_err(|e| AppError::internal(format!("Invalid remote snapshot: {e}")))?;
    let now = now_rfc3339_ms();
    let server_id = ensure_device_id(conn)?;

    match resolution {
        "keep_local" => {
            conn.execute(
                "UPDATE transactions SET updated_at = ?1, origin_device_id = ?2 WHERE sync_id = ?3",
                params![now, server_id, entity_sync_id],
            )?;
        }
        "use_remote" => {
            if let Some(local) = load_local_tx_by_sync_id(conn, &entity_sync_id) {
                let hash = compute_tx_content_hash(
                    &local.account_id,
                    &remote.booked_at,
                    remote.amount,
                    &remote.currency,
                    &remote.merchant_name,
                    &remote.description,
                );
                conn.execute(
                    "UPDATE transactions
                     SET booked_at = ?1, merchant_name = ?2, description = ?3, note = ?4,
                         amount = ?5, base_amount = ?5, currency = ?6, base_currency = ?6,
                         category_id = ?7, event_id = ?8, is_recurring = ?9, is_transfer = ?10,
                         content_hash = ?11, deleted_at = ?12, updated_at = ?13, origin_device_id = ?14
                     WHERE id = ?15",
                    params![
                        remote.booked_at,
                        remote.merchant_name,
                        remote.description,
                        remote.note,
                        remote.amount,
                        remote.currency,
                        remote.category_id.clone().unwrap_or_else(|| "other".into()),
                        remote.event_id,
                        if remote.is_recurring { 1 } else { 0 },
                        if remote.is_transfer { 1 } else { 0 },
                        hash,
                        remote.deleted_at,
                        now,
                        server_id,
                        local.id,
                    ],
                )?;
                if conflict_kind == "splits" || !remote.splits.is_empty() {
                    conn.execute(
                        "DELETE FROM transaction_splits WHERE transaction_id = ?1",
                        params![local.id],
                    )?;
                    for sp in &remote.splits {
                        conn.execute(
                            "INSERT INTO transaction_splits(transaction_id, category_id, event_id, amount, note)
                             VALUES (?1, ?2, ?3, ?4, ?5)",
                            params![local.id, sp.category_id, sp.event_id, sp.amount, sp.note],
                        )?;
                    }
                }
            } else {
                // Insert remote snapshot if no matching sync_id existed (e.g. bank_duplicate)
                let new_ext = if remote.external_id.is_empty() {
                    format!("manual-{entity_sync_id}")
                } else {
                    remote.external_id.clone()
                };
                let hash = compute_tx_content_hash(
                    &remote.account_id,
                    &remote.booked_at,
                    remote.amount,
                    &remote.currency,
                    &remote.merchant_name,
                    &remote.description,
                );
                conn.execute(
                    "INSERT INTO transactions(
                        sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                        amount, currency, base_amount, base_currency, category_id, event_id,
                        is_recurring, is_transfer, content_hash, updated_at, deleted_at, origin_device_id
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
                    params![
                        entity_sync_id,
                        remote.account_id,
                        new_ext,
                        remote.booked_at,
                        remote.merchant_name,
                        remote.description,
                        remote.note,
                        remote.amount,
                        remote.currency,
                        remote.category_id.unwrap_or_else(|| "other".into()),
                        remote.event_id,
                        if remote.is_recurring { 1 } else { 0 },
                        if remote.is_transfer { 1 } else { 0 },
                        hash,
                        now,
                        remote.deleted_at,
                        server_id,
                    ],
                )?;
            }
        }
        "keep_both" => {
            if conflict_kind == "delete_vs_edit" {
                return Err(AppError::bad_request(
                    "Use 'keep_local' or 'use_remote' for delete_vs_edit conflicts",
                ));
            }
            let fresh_sync_id = Uuid::new_v4().to_string();
            let fresh_ext = format!("conflict-{fresh_sync_id}");
            let hash = compute_tx_content_hash(
                &remote.account_id,
                &remote.booked_at,
                remote.amount,
                &remote.currency,
                &remote.merchant_name,
                &remote.description,
            );
            conn.execute(
                "INSERT INTO transactions(
                    sync_id, account_id, external_id, booked_at, merchant_name, description, note,
                    amount, currency, base_amount, base_currency, category_id, event_id,
                    is_recurring, is_transfer, content_hash, updated_at, deleted_at, origin_device_id
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, NULL, ?16)",
                params![
                    fresh_sync_id,
                    remote.account_id,
                    fresh_ext,
                    remote.booked_at,
                    remote.merchant_name,
                    remote.description,
                    remote.note,
                    remote.amount,
                    remote.currency,
                    remote.category_id.unwrap_or_else(|| "other".into()),
                    remote.event_id,
                    if remote.is_recurring { 1 } else { 0 },
                    if remote.is_transfer { 1 } else { 0 },
                    hash,
                    now,
                    server_id,
                ],
            )?;
        }
        _ => unreachable!(),
    }

    conn.execute(
        "UPDATE sync_conflicts SET status = 'resolved', resolution = ?1, resolved_at = ?2 WHERE id = ?3",
        params![resolution, now, conflict_id],
    )?;

    Ok(json!({
        "resolved": true,
        "id": conflict_id,
        "resolution": resolution,
        "resolved_at": now,
    }))
}

pub fn get_sync_status(conn: &Connection) -> AppResult<SyncStatus> {
    let device_id = ensure_device_id(conn)?;
    let latest_cursor: String = conn
        .query_row(
            "SELECT coalesce(MAX(updated_at), '') FROM transactions",
            [],
            |r| r.get(0),
        )
        .unwrap_or_default();
    let pending_conflicts: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM sync_conflicts WHERE status = 'pending'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let transaction_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions WHERE deleted_at IS NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let tombstone_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions WHERE deleted_at IS NOT NULL",
            [],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let mut stmt = conn.prepare(
        "SELECT device_id, device_name, last_cursor, last_pushed_at, last_pulled_at, updated_at
         FROM sync_peers ORDER BY updated_at DESC",
    )?;
    let peers: Vec<Value> = stmt
        .query_map([], |r| {
            Ok(json!({
                "device_id": r.get::<_, String>(0)?,
                "device_name": r.get::<_, String>(1)?,
                "last_cursor": r.get::<_, String>(2)?,
                "last_pushed_at": r.get::<_, Option<String>>(3)?,
                "last_pulled_at": r.get::<_, Option<String>>(4)?,
                "updated_at": r.get::<_, String>(5)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(SyncStatus {
        device_id,
        latest_cursor,
        transaction_count,
        pending_conflicts,
        tombstone_count,
        peers,
    })
}
