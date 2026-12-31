//! FIN-018: fixed monthly and yearly costs. Repeated payments are only suggested; the user decides what is on the list.
use crate::error::{AppError, AppResult};
use crate::wealth::{base_currency, lookup_fx_rate};
use chrono::{Datelike, Duration, NaiveDate};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

/// `name_key` is what a payment is recognised by, so renaming an item does not bring its suggestion back.
/// Removed items stay as `is_ignored` for the same reason.
const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS fixed_costs (
        id INTEGER PRIMARY KEY AUTOINCREMENT,
        name TEXT NOT NULL,
        name_key TEXT NOT NULL UNIQUE,
        amount REAL NOT NULL,
        period TEXT NOT NULL CHECK (period IN ('month', 'year')),
        due_month INTEGER,
        is_ignored INTEGER NOT NULL DEFAULT 0,
        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );
";

#[derive(Deserialize)]
pub struct FixedCost {
    name: String,
    amount: f64,
    period: String,
    #[serde(default)]
    due_month: Option<i64>,
    #[serde(default)]
    ignored: bool,
}

/// Created on first use: encrypted vaults from older versions do not get new tables otherwise.
fn ensure_table(conn: &Connection) -> AppResult<()> {
    let exists: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'fixed_costs')", [], |r| r.get(0))?;
    if !exists {
        conn.execute_batch(SCHEMA)?;
    }
    Ok(())
}

fn key(name: &str) -> String {
    name.trim().to_lowercase()
}

fn round2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

pub fn save(conn: &Connection, id: Option<i64>, c: &FixedCost) -> AppResult<()> {
    ensure_table(conn)?;
    let name = c.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Name is required"));
    }
    if !c.amount.is_finite() || c.amount <= 0.0 {
        return Err(AppError::bad_request("Amount must be greater than 0"));
    }
    if !matches!(c.period.as_str(), "month" | "year") {
        return Err(AppError::bad_request("Choose monthly or yearly"));
    }
    if c.due_month.is_some_and(|m| !(1..=12).contains(&m)) {
        return Err(AppError::bad_request("Month must be between 01 and 12"));
    }
    let due = c.due_month.filter(|_| c.period == "year");
    if let Some(id) = id {
        let n = conn.execute(
            "UPDATE fixed_costs SET name = ?1, amount = ?2, period = ?3, due_month = ?4, updated_at = CURRENT_TIMESTAMP WHERE id = ?5 AND is_ignored = 0",
            params![name, round2(c.amount), c.period, due, id],
        )?;
        if n == 0 {
            return Err(AppError::not_found("Fixed cost not found"));
        }
    } else {
        conn.execute(
            "INSERT INTO fixed_costs(name, name_key, amount, period, due_month, is_ignored) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(name_key) DO UPDATE SET name = excluded.name, amount = excluded.amount, period = excluded.period,
                due_month = excluded.due_month, is_ignored = excluded.is_ignored, updated_at = CURRENT_TIMESTAMP",
            params![name, key(name), round2(c.amount), c.period, due, c.ignored],
        )?;
    }
    Ok(())
}

pub fn remove(conn: &Connection, id: i64) -> AppResult<()> {
    ensure_table(conn)?;
    conn.execute("UPDATE fixed_costs SET is_ignored = 1, updated_at = CURRENT_TIMESTAMP WHERE id = ?1", [id])?;
    Ok(())
}

/// Payments to the same name, of about the same amount, about a month or a year apart and still running.
fn suggestions(conn: &Connection, today: NaiveDate, known: &HashSet<String>) -> AppResult<Vec<Value>> {
    let tolerance = conn
        .query_row("SELECT recurring_tolerance_pct FROM user_settings WHERE id = 1", [], |r| r.get::<_, f64>(0))
        .unwrap_or(10.0)
        / 100.0;
    let base = base_currency(conn);
    let mut stmt = conn.prepare(
        "SELECT merchant_name, substr(booked_at, 1, 10), -amount, currency FROM transactions
         WHERE deleted_at IS NULL AND amount < 0 AND is_transfer = 0 AND booked_at BETWEEN ?1 AND ?2 ORDER BY booked_at",
    )?;
    let rows = stmt
        .query_map([(today - Duration::days(800)).to_string(), format!("{today}T99")], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, f64>(2)?, r.get::<_, String>(3)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    let mut by_name: BTreeMap<String, Vec<(String, NaiveDate, f64, String)>> = BTreeMap::new();
    for (name, date, amount, currency) in rows {
        if let Ok(date) = NaiveDate::parse_from_str(&date, "%Y-%m-%d") {
            by_name.entry(key(&name)).or_default().push((name, date, amount, currency));
        }
    }
    let mut out = Vec::new();
    for (name_key, list) in by_name {
        let Some((name, last, amount, currency)) = list.last().cloned() else { continue };
        if name_key.is_empty() || known.contains(&name_key) {
            continue;
        }
        let mut dates: Vec<NaiveDate> =
            list.iter().filter(|t| t.3 == currency && (t.2 - amount).abs() <= amount * tolerance).map(|t| t.1).collect();
        dates.dedup();
        let gaps: Vec<i64> = dates.windows(2).map(|w| (w[1] - w[0]).num_days()).rev().take(3).collect();
        let every = |low: i64, high: i64| !gaps.is_empty() && gaps.iter().all(|g| (low..=high).contains(g)) && (today - last).num_days() <= high + 5;
        let period = if every(25, 35) {
            "month"
        } else if every(350, 380) {
            "year"
        } else {
            continue;
        };
        out.push(json!({
            "name": name.trim(),
            "amount": round2(amount * lookup_fx_rate(conn, &currency, &base).0),
            "period": period,
            "due_month": (period == "year").then(|| last.month()),
        }));
    }
    Ok(out)
}

pub fn overview(conn: &Connection, today: NaiveDate) -> AppResult<Value> {
    ensure_table(conn)?;
    let known = conn
        .prepare("SELECT name_key FROM fixed_costs")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<Result<HashSet<_>, _>>()?;
    let mut total = 0.0;
    let items = conn
        .prepare("SELECT id, name, amount, period, due_month FROM fixed_costs WHERE is_ignored = 0 ORDER BY period, amount DESC")?
        .query_map([], |r| {
            let (amount, period): (f64, String) = (r.get(2)?, r.get(3)?);
            let monthly = if period == "year" { amount / 12.0 } else { amount };
            total += monthly;
            Ok(json!({
                "id": r.get::<_, i64>(0)?, "name": r.get::<_, String>(1)?, "amount": amount, "period": period,
                "due_month": r.get::<_, Option<i64>>(4)?, "monthly": round2(monthly),
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(json!({ "items": items, "suggestions": suggestions(conn, today, &known)?, "monthly_total": round2(total) }))
}
