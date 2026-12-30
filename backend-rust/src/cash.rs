//! FIN-017: one cash wallet. Its balance is simply the sum of its transactions, so nothing can drift.
//! Withdrawals and deposits are transfers: they never count as income or spending.
use crate::error::{AppError, AppResult};
use crate::routes::{cycle_month_for_date, resolve_cycle_dates};
use crate::wealth::{base_currency, record_net_worth_snapshot};
use chrono::NaiveDate;
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::{json, Value};

/// Same account the "Cash Wallet" default in the transaction form uses.
pub const WALLET_ID: &str = "manual-cash-wallet";
const OPENING: &str = "cash-opening-";

#[derive(Deserialize)]
pub struct CashEntry {
    kind: String,
    amount: f64,
    booked_at: String,
    #[serde(default)]
    label: String,
    #[serde(default)]
    category_id: Option<String>,
}

fn balance(conn: &Connection) -> AppResult<f64> {
    let sum: f64 = conn.query_row(
        "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE account_id = ?1 AND deleted_at IS NULL",
        [WALLET_ID],
        |r| r.get(0),
    )?;
    Ok((sum * 100.0).round() / 100.0)
}

/// The balance is only trusted (and added to net worth) once the wallet has been counted.
fn is_opened(conn: &Connection) -> AppResult<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM transactions WHERE account_id = ?1 AND deleted_at IS NULL AND external_id LIKE ?2 || '%')",
        [WALLET_ID, OPENING],
        |r| r.get(0),
    )?)
}

/// Keeps the wallet's balance in net worth equal to the sum of its transactions.
fn sync_snapshot(conn: &Connection, today: NaiveDate) -> AppResult<()> {
    if !is_opened(conn)? {
        return Ok(());
    }
    let (now, date) = (balance(conn)?, today.format("%Y-%m-%d").to_string());
    let last: Option<(i64, String, f64)> = conn
        .query_row(
            "SELECT id, snapshot_date, balance FROM cash_balance_snapshots WHERE account_id = ?1 ORDER BY id DESC LIMIT 1",
            [WALLET_ID],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    match last {
        Some((_, _, b)) if (b - now).abs() < 0.005 => return Ok(()),
        Some((id, d, _)) if d == date => {
            conn.execute("UPDATE cash_balance_snapshots SET balance = ?1 WHERE id = ?2", params![now, id])?;
        }
        _ => {
            conn.execute(
                "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
                 SELECT id, name, ?1, ?2, currency, 'manual' FROM accounts WHERE id = ?3",
                params![date, now, WALLET_ID],
            )?;
        }
    }
    record_net_worth_snapshot(conn, &date)?;
    Ok(())
}

pub fn add_entry(conn: &Connection, e: &CashEntry, today: NaiveDate) -> AppResult<()> {
    let counting = e.kind == "count";
    if !e.amount.is_finite() || e.amount < 0.0 || (e.amount == 0.0 && !counting) {
        return Err(AppError::bad_request("Amount must be greater than 0"));
    }
    if NaiveDate::parse_from_str(&e.booked_at, "%Y-%m-%d").is_err() {
        return Err(AppError::bad_request("Date must be formatted as YYYY-MM-DD"));
    }
    let given = (e.amount * 100.0).round() / 100.0;
    let first_count = counting && !is_opened(conn)?;
    let (amount, transfer) = match e.kind.as_str() {
        "income" => (given, false),
        "expense" => (-given, false),
        "withdraw" => (given, true),
        "deposit" => (-given, true),
        // The first count sets the starting balance; later ones book the difference.
        "count" => (((given - balance(conn)?) * 100.0).round() / 100.0, first_count),
        _ => return Err(AppError::bad_request("Unknown cash entry type")),
    };
    if counting && !first_count && amount == 0.0 {
        return Ok(());
    }
    let category = match (transfer, amount > 0.0) {
        (true, _) => "transfer".to_string(),
        (false, true) => "income".to_string(),
        (false, false) => e.category_id.clone().filter(|c| !c.is_empty()).unwrap_or_else(|| "other".into()),
    };
    let label = if e.label.trim().is_empty() { "Cash" } else { e.label.trim() };
    let base = base_currency(conn);
    let sync_id = uuid::Uuid::new_v4().to_string();
    let external_id = if first_count { format!("{OPENING}{sync_id}") } else { format!("manual-{sync_id}") };
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency, account_type) VALUES (?1, 'manual', ?1, 'Cash Wallet', ?2, 'cash')
         ON CONFLICT(id) DO UPDATE SET is_active = 1",
        [WALLET_ID, &base],
    )?;
    tx.execute(
        "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, amount, currency, base_amount, base_currency, category_id, is_transfer, content_hash, updated_at, origin_device_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
        params![
            sync_id, WALLET_ID, external_id, e.booked_at, label, amount, base, category, transfer as i64,
            crate::sync::compute_tx_content_hash(WALLET_ID, &e.booked_at, amount, &base, label, ""),
            crate::sync::now_rfc3339_ms(),
            crate::sync::ensure_device_id(&tx)?,
        ],
    )?;
    tx.commit()?;
    sync_snapshot(conn, today)
}

/// Bank transactions that look like the other side of a withdrawal or deposit.
const MATCHES: &str = "FROM transactions b JOIN transactions w ON w.id = ?1
     WHERE w.account_id = ?2 AND w.deleted_at IS NULL AND w.is_transfer = 1 AND w.linked_transfer_tx_id IS NULL
       AND w.external_id NOT LIKE 'cash-opening-%'
       AND b.account_id != w.account_id AND b.deleted_at IS NULL AND b.is_transfer = 0 AND b.currency = w.currency
       AND ABS(b.amount + w.amount) < 0.005 AND ABS(julianday(substr(b.booked_at, 1, 10)) - julianday(w.booked_at)) <= 4";

/// Confirms the bank side: it becomes a transfer, and its mirror replaces the hand-written entry.
pub fn confirm_match(conn: &Connection, entry_id: i64, bank_tx_id: i64, today: NaiveDate) -> AppResult<()> {
    let ok: bool = conn.query_row(
        &format!("SELECT EXISTS (SELECT 1 {MATCHES} AND b.id = ?3)"),
        params![entry_id, WALLET_ID, bank_tx_id],
        |r| r.get(0),
    )?;
    if !ok {
        return Err(AppError::bad_request("These two transactions do not match"));
    }
    let tx = conn.unchecked_transaction()?;
    tx.execute(
        "UPDATE transactions SET deleted_at = ?1, updated_at = ?1 WHERE id = ?2",
        params![crate::sync::now_rfc3339_ms(), entry_id],
    )?;
    crate::rules::link_transfer_mirror(&tx, bank_tx_id, WALLET_ID)?;
    tx.commit()?;
    sync_snapshot(conn, today)
}

pub fn overview(conn: &Connection, today: NaiveDate) -> AppResult<Value> {
    sync_snapshot(conn, today)?; // picks up edits made on other pages
    let start_day = conn
        .query_row("SELECT month_start_day FROM user_settings WHERE id = 1", [], |r| r.get::<_, i64>(0))
        .unwrap_or(1)
        .clamp(1, 28) as u32;
    let (from, to) = resolve_cycle_dates(&cycle_month_for_date(today, start_day), start_day)?;
    let sum = |filter: &str| -> AppResult<f64> {
        let v: f64 = conn.query_row(
            &format!(
                "SELECT COALESCE(SUM(ABS(amount)), 0) FROM transactions WHERE account_id = ?1 AND deleted_at IS NULL
                 AND external_id NOT LIKE 'cash-opening-%' AND substr(booked_at, 1, 10) BETWEEN ?2 AND ?3 AND {filter}"
            ),
            [WALLET_ID, &from, &to],
            |r| r.get(0),
        )?;
        Ok((v * 100.0).round() / 100.0)
    };
    let mut stmt = conn.prepare(
        "SELECT id, amount, booked_at, merchant_name, category_id, is_transfer, external_id LIKE 'cash-opening-%'
         FROM transactions WHERE account_id = ?1 AND deleted_at IS NULL ORDER BY booked_at DESC, id DESC LIMIT 50",
    )?;
    let mut entries = stmt
        .query_map([WALLET_ID], |r| {
            let (amount, transfer, opening): (f64, bool, bool) = (r.get(1)?, r.get(5)?, r.get(6)?);
            let kind = match (opening, transfer, amount > 0.0) {
                (true, ..) => "opening",
                (_, true, true) => "withdraw",
                (_, true, false) => "deposit",
                (_, false, true) => "income",
                (_, false, false) => "expense",
            };
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "kind": kind, "amount": amount.abs(), "booked_at": r.get::<_, String>(2)?,
                "label": r.get::<_, String>(3)?, "category_id": r.get::<_, Option<String>>(4)?, "matches": [],
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut find = conn.prepare(&format!("SELECT b.id, b.merchant_name, b.booked_at {MATCHES} LIMIT 3"))?;
    for e in entries.iter_mut().filter(|e| e["kind"] == "withdraw" || e["kind"] == "deposit") {
        let found = find
            .query_map(params![e["id"].as_i64(), WALLET_ID], |r| {
                Ok(json!({ "id": r.get::<_, i64>(0)?, "merchant_name": r.get::<_, String>(1)?, "booked_at": r.get::<_, String>(2)? }))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        e["matches"] = Value::Array(found);
    }
    Ok(json!({
        "opened": is_opened(conn)?,
        "balance": balance(conn)?,
        "month": {
            "income": sum("is_transfer = 0 AND amount > 0")?,
            "spent": sum("is_transfer = 0 AND amount < 0")?,
            "withdrawn": sum("is_transfer = 1 AND amount > 0")?,
            "deposited": sum("is_transfer = 1 AND amount < 0")?,
        },
        "entries": entries,
    }))
}
