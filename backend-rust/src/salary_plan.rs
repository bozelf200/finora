//! FIN-008: suggests how to spread the monthly salary over accounts, and tracks the emergency fund.
//! Advice only: nothing here moves money.
use crate::error::{AppError, AppResult};
use crate::routes::{cycle_month_for_date, resolve_cycle_dates};
use crate::wealth::{base_currency, lookup_fx_rate};
use chrono::{Duration, NaiveDate};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Serialize, Deserialize)]
pub struct SalaryPlan {
    pub need: f64,
    pub want: f64,
    pub saving: f64,
    #[serde(default)]
    pub need_account_id: Option<String>,
    #[serde(default)]
    pub want_account_id: Option<String>,
    #[serde(default)]
    pub saving_account_id: Option<String>,
    /// Empty means: work out the most likely payer.
    #[serde(default)]
    pub salary_payer: String,
    #[serde(default)]
    pub emergency_target: f64,
    #[serde(default)]
    pub emergency_account_id: Option<String>,
}

/// Incoming money that counts as income: no own transfers, refunds or repaid loans.
const INCOMING: &str = "deleted_at IS NULL AND amount > 0 AND is_transfer = 0 AND refund_of_transaction_id IS NULL
     AND id NOT IN (SELECT repaid_transaction_id FROM receivables WHERE status = 'repaid' AND repaid_transaction_id IS NOT NULL)";

/// Splits an amount over three weights in whole cents; the parts always add up to the total.
pub fn split_cents(total: f64, parts: [f64; 3]) -> [f64; 3] {
    let sum: f64 = parts.iter().sum();
    if sum <= 0.0 {
        return [0.0; 3];
    }
    let cents = (total * 100.0).round() as i64;
    let exact = parts.map(|p| cents as f64 * p / sum);
    let mut out = exact.map(|v| v.floor() as i64);
    // Hand leftover cents to the parts that lost most to rounding down.
    let mut order = [0usize, 1, 2];
    order.sort_by(|a, b| (exact[*b] - exact[*b].floor()).total_cmp(&(exact[*a] - exact[*a].floor())));
    let left = (cents - out.iter().sum::<i64>()).max(0) as usize;
    for i in order.into_iter().filter(|i| parts[*i] > 0.0).cycle().take(left) {
        out[i] += 1;
    }
    out.map(|c| c as f64 / 100.0)
}

pub const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS salary_plan (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        need REAL NOT NULL DEFAULT 3,
        want REAL NOT NULL DEFAULT 5,
        saving REAL NOT NULL DEFAULT 2,
        need_account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
        want_account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
        saving_account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
        salary_payer TEXT NOT NULL DEFAULT '',
        emergency_target REAL NOT NULL DEFAULT 0,
        emergency_account_id TEXT REFERENCES accounts(id) ON DELETE SET NULL,
        updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
    );
    INSERT OR IGNORE INTO salary_plan(id) VALUES (1);
";

pub fn load(conn: &Connection) -> AppResult<SalaryPlan> {
    // Encrypted vaults only get their tables when created, so older ones need this one added.
    let exists: bool =
        conn.query_row("SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'salary_plan')", [], |r| r.get(0))?;
    if !exists {
        conn.execute_batch(SCHEMA)?;
    }
    Ok(conn.query_row(
        "SELECT need, want, saving, need_account_id, want_account_id, saving_account_id, salary_payer, emergency_target, emergency_account_id
         FROM salary_plan WHERE id = 1",
        [],
        |r| {
            Ok(SalaryPlan {
                need: r.get(0)?,
                want: r.get(1)?,
                saving: r.get(2)?,
                need_account_id: r.get(3)?,
                want_account_id: r.get(4)?,
                saving_account_id: r.get(5)?,
                salary_payer: r.get(6)?,
                emergency_target: r.get(7)?,
                emergency_account_id: r.get(8)?,
            })
        },
    )?)
}

pub fn save(conn: &Connection, p: &SalaryPlan) -> AppResult<()> {
    let parts = [p.need, p.want, p.saving];
    if parts.iter().any(|v| !v.is_finite() || !(0.0..=1000.0).contains(v)) || parts.iter().sum::<f64>() <= 0.0 {
        return Err(AppError::bad_request("Each share must be between 0 and 1000, and at least one must be above 0"));
    }
    if !p.emergency_target.is_finite() || p.emergency_target < 0.0 {
        return Err(AppError::bad_request("Emergency fund target cannot be negative"));
    }
    for id in [&p.need_account_id, &p.want_account_id, &p.saving_account_id, &p.emergency_account_id].into_iter().flatten() {
        if account_name(conn, id)?.is_none() {
            return Err(AppError::bad_request("Account not found"));
        }
    }
    load(conn)?; // makes sure the row exists
    conn.execute(
        "UPDATE salary_plan SET need = ?1, want = ?2, saving = ?3, need_account_id = ?4, want_account_id = ?5, saving_account_id = ?6,
            salary_payer = ?7, emergency_target = ?8, emergency_account_id = ?9, updated_at = CURRENT_TIMESTAMP WHERE id = 1",
        params![
            p.need, p.want, p.saving, p.need_account_id, p.want_account_id, p.saving_account_id,
            p.salary_payer.trim(), p.emergency_target, p.emergency_account_id
        ],
    )?;
    Ok(())
}

fn account_name(conn: &Connection, id: &str) -> AppResult<Option<String>> {
    Ok(conn.query_row("SELECT name FROM accounts WHERE id = ?1", [id], |r| r.get(0)).optional()?)
}

pub fn overview(conn: &Connection, today: NaiveDate) -> AppResult<Value> {
    let plan = load(conn)?;
    let base = base_currency(conn);
    let start_day = conn
        .query_row("SELECT month_start_day FROM user_settings WHERE id = 1", [], |r| r.get::<_, i64>(0))
        .unwrap_or(1)
        .clamp(1, 28) as u32;

    // The current month plus the three full ones before it, newest first.
    let mut cycles = vec![resolve_cycle_dates(&cycle_month_for_date(today, start_day), start_day)?];
    for _ in 0..3 {
        let start = NaiveDate::parse_from_str(&cycles[cycles.len() - 1].0, "%Y-%m-%d").map_err(|e| AppError::internal(e.to_string()))?;
        cycles.push(resolve_cycle_dates(&cycle_month_for_date(start - Duration::days(1), start_day), start_day)?);
    }
    let oldest = cycles[3].0.clone();
    let today = today.format("%Y-%m-%d").to_string();

    let mut stmt = conn.prepare(&format!(
        "SELECT merchant_name FROM transactions WHERE {INCOMING} AND booked_at BETWEEN ?1 AND ?2
         GROUP BY merchant_name ORDER BY MAX(category_id = 'income') DESC, MAX(amount) DESC LIMIT 20"
    ))?;
    let payers = stmt
        .query_map([&oldest, &today], |r| r.get::<_, String>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    let payer = if plan.salary_payer.is_empty() { payers.first().cloned().unwrap_or_default() } else { plan.salary_payer.clone() };

    let mut salary = None;
    for (i, (from, to)) in cycles.iter().enumerate() {
        salary = conn
            .query_row(
                &format!(
                    "SELECT t.amount, t.currency, t.booked_at, t.account_id, a.name FROM (SELECT * FROM transactions WHERE {INCOMING}) t
                     JOIN accounts a ON a.id = t.account_id
                     WHERE t.merchant_name = ?1 AND t.booked_at BETWEEN ?2 AND ?3 AND t.booked_at <= ?4
                     ORDER BY t.amount DESC LIMIT 1"
                ),
                params![payer, from, to, today],
                |r| {
                    let currency: String = r.get(1)?;
                    let (rate, fx_ok) = lookup_fx_rate(conn, &currency, &base);
                    let amount = (r.get::<_, f64>(0)? * rate * 100.0).round() / 100.0;
                    Ok((amount, r.get::<_, String>(2)?, r.get::<_, String>(3)?, r.get::<_, String>(4)?, i == 0, !fx_ok))
                },
            )
            .optional()?;
        if salary.is_some() {
            break;
        }
    }

    let parts = [plan.need, plan.want, plan.saving];
    let sum: f64 = parts.iter().sum();
    let buckets = ["need", "want", "saving"];
    let mut allocation = Vec::new();
    if let Some((amount, _, received_on, ..)) = &salary {
        let targets = [&plan.need_account_id, &plan.want_account_id, &plan.saving_account_id];
        for (i, bucket_amount) in split_cents(*amount, parts).into_iter().enumerate() {
            let name = match targets[i] {
                Some(id) => account_name(conn, id)?,
                None => None,
            };
            allocation.push(json!({
                "bucket": buckets[i],
                "percent": (parts[i] / sum * 1000.0).round() / 10.0,
                "amount": bucket_amount,
                "account_id": targets[i],
                "account_name": name,
                "stays": targets[i].as_ref() == Some(received_on),
            }));
        }
    }

    // Living costs: average over the full months that have spending. Trips and lent money are left out.
    let mut months = Vec::new();
    for (from, to) in &cycles[1..] {
        let spent: f64 = conn.query_row(
            "SELECT COALESCE((SELECT SUM(-t.amount) FROM transactions t
                 WHERE t.deleted_at IS NULL AND t.is_transfer = 0 AND t.event_id IS NULL AND t.booked_at BETWEEN ?1 AND ?2
                   AND (t.amount < 0 OR t.refund_of_transaction_id IS NOT NULL)
                   AND NOT EXISTS (SELECT 1 FROM transaction_splits s WHERE s.transaction_id = t.id)), 0)
             + COALESCE((SELECT SUM(-s.amount) FROM transaction_splits s JOIN transactions t ON t.id = s.transaction_id
                 WHERE t.deleted_at IS NULL AND t.is_transfer = 0 AND t.booked_at BETWEEN ?1 AND ?2
                   AND s.amount < 0 AND s.event_id IS NULL AND COALESCE(s.is_loan, 0) = 0), 0)",
            [from, to],
            |r| r.get(0),
        )?;
        if spent > 0.0 {
            months.push(spent);
        }
    }
    let monthly_cost = (!months.is_empty())
        .then(|| (months.iter().sum::<f64>() / months.len() as f64 * 100.0).round() / 100.0);

    let saved = match &plan.emergency_account_id {
        Some(id) => conn
            .query_row(
                "SELECT balance, currency FROM cash_balance_snapshots WHERE account_id = ?1 ORDER BY id DESC LIMIT 1",
                [id],
                |r| Ok(r.get::<_, f64>(0)? * lookup_fx_rate(conn, &r.get::<_, String>(1)?, &base).0),
            )
            .optional()?,
        None => None,
    };
    let target = plan.emergency_target;
    Ok(json!({
        "base_currency": base,
        "plan": plan,
        "payers": payers,
        "salary": salary.map(|(amount, booked_at, account_id, account_name, arrived, fx_missing)| json!({
            "amount": amount, "booked_at": booked_at, "merchant_name": payer, "account_id": account_id,
            "account_name": account_name, "arrived": arrived, "fx_missing": fx_missing,
        })),
        "allocation": allocation,
        "emergency": {
            "target": target,
            "saved": saved,
            "gap": saved.map(|s| ((target - s).max(0.0) * 100.0).round() / 100.0),
            "progress_pct": match saved {
                Some(s) if target > 0.0 => (s / target * 100.0).clamp(0.0, 100.0),
                _ => 0.0,
            },
            "monthly_cost": monthly_cost,
            "months_used": months.len(),
        },
    }))
}
