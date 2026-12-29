use crate::db::normalize_key;
use crate::error::{AppError, AppResult};
use crate::wealth::record_net_worth_snapshot;
use chrono::{NaiveDate, Utc};
use regex::Regex;
use rusqlite::{params, Connection};

/// Purely user-driven classification engine.
/// Zero hardcoded merchant names, zero regional/Dutch keywords, zero bank-specific hacks.
/// Matches BOTH positive and negative amounts (income, refunds, dividends can all use rules).
pub fn match_category(
    conn: &Connection,
    merchant: &str,
    description: &str,
) -> AppResult<Option<String>> {
    let m_key = normalize_key(merchant);
    let combined = format!("{m_key} {}", normalize_key(description));

    // 1. Exact merchant rule (user-configured)
    let exact: Option<String> = conn
        .query_row(
            "SELECT category_id FROM merchant_category_rules WHERE merchant_key = ?1 AND is_enabled = 1",
            [&m_key],
            |row| row.get(0),
        )
        .ok();
    if exact.is_some() {
        return Ok(exact);
    }

    // 2. Pattern rules (case-insensitive substring or explicit regex)
    let mut stmt = conn.prepare(
        "SELECT pattern, is_regex, category_id FROM category_pattern_rules WHERE is_enabled = 1 ORDER BY id",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, i64>(1)? != 0,
            row.get::<_, String>(2)?,
        ))
    })?;
    for row in rows {
        let (pattern, is_regex, category_id) = row?;
        if pattern_matches(&m_key, &combined, &pattern, is_regex) {
            return Ok(Some(category_id));
        }
    }

    Ok(None)
}

pub fn pattern_matches(merchant_key: &str, combined: &str, pattern: &str, is_regex: bool) -> bool {
    let pat = pattern.trim();
    if pat.is_empty() {
        return false;
    }
    if is_regex {
        let full = format!("(?i){pat}");
        return Regex::new(&full)
            .map(|re| re.is_match(merchant_key) || re.is_match(combined))
            .unwrap_or(false);
    }
    let needle = normalize_key(pat);
    merchant_key.contains(&needle) || combined.contains(&needle)
}

/// Counts how many existing transactions a candidate rule would match (for rule preview/backtesting).
pub fn count_pattern_hits(conn: &Connection, pattern: &str, is_regex: bool) -> AppResult<usize> {
    let mut stmt = conn.prepare("SELECT merchant_name, description FROM transactions")?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
    })?;
    let mut count = 0usize;
    for r in rows {
        let (merchant, desc) = r?;
        let mk = normalize_key(&merchant);
        let comb = format!("{mk} {}", normalize_key(&desc));
        if pattern_matches(&mk, &comb, pattern, is_regex) {
            count += 1;
        }
    }
    Ok(count)
}

/// Pure statistical recurring detection using percentage tolerance (NO hardcoded keywords, NO magic €5.00!).
/// Detects monthly (25–35 day) or annual (350–380 day) cadence within `tolerance_pct`.
pub fn is_statistically_recurring(
    conn: &Connection,
    account_id: &str,
    merchant: &str,
    amount: f64,
    tolerance_pct: f64,
) -> AppResult<bool> {
    let key = normalize_key(merchant);
    let abs_target = amount.abs();
    if abs_target <= 0.0 {
        return Ok(false);
    }
    let tol = abs_target * (tolerance_pct.clamp(0.0, 50.0) / 100.0);

    let mut stmt = conn.prepare(
        "SELECT booked_at, amount FROM transactions WHERE account_id = ?1 AND lower(trim(merchant_name)) = ?2 AND is_transfer = 0 ORDER BY booked_at",
    )?;
    let rows = stmt.query_map(rusqlite::params![account_id, key], |r| {
        Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
    })?;

    let mut dates = Vec::new();
    for r in rows {
        let (d, a) = r?;
        if (a.abs() - abs_target).abs() <= tol {
            if let Ok(parsed) = NaiveDate::parse_from_str(&d[..d.len().min(10)], "%Y-%m-%d") {
                dates.push(parsed);
            }
        }
    }
    dates.sort();
    dates.dedup();
    if dates.len() < 2 {
        return Ok(false);
    }
    for win in dates.windows(2) {
        let diff = (win[1] - win[0]).num_days();
        if (25..=35).contains(&diff) || (350..=380).contains(&diff) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Adjusts a manual/csv account's latest `cash_balance_snapshots` row by `delta` and records
/// a net-worth snapshot. Never overwrites auto-synced bank snapshots (`provider='enablebanking'`).
fn adjust_manual_cash_snapshot(conn: &Connection, account_id: &str, delta: f64, tx_date: &str) -> AppResult<()> {
    if delta.abs() < 0.0001 {
        return Ok(());
    }
    let acct_row: Option<(String, String, String)> = conn
        .query_row(
            "SELECT name, currency, provider FROM accounts WHERE id = ?1",
            [account_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok();
    let Some((acct_name, acct_cur, provider)) = acct_row else {
        return Ok(());
    };
    if provider != "manual" && provider != "csv" {
        return Ok(());
    }
    let prev_bal: f64 = conn
        .query_row(
            "SELECT balance FROM cash_balance_snapshots WHERE account_id = ?1 OR account_name = ?2 ORDER BY id DESC LIMIT 1",
            params![account_id, acct_name],
            |r| r.get(0),
        )
        .unwrap_or(0.0);
    let next_bal = ((prev_bal + delta) * 100.0).round() / 100.0;
    let snap_date = if tx_date.len() >= 10 {
        tx_date[..10].to_string()
    } else {
        Utc::now().format("%Y-%m-%d").to_string()
    };
    let existing_same_day: Option<i64> = conn
        .query_row(
            "SELECT id FROM cash_balance_snapshots WHERE (account_id = ?1 OR account_name = ?2) AND snapshot_date = ?3 ORDER BY id DESC LIMIT 1",
            params![account_id, acct_name, snap_date],
            |r| r.get(0),
        )
        .ok();
    if let Some(sid) = existing_same_day {
        conn.execute(
            "UPDATE cash_balance_snapshots SET account_id = ?1, account_name = ?2, balance = ?3, currency = ?4 WHERE id = ?5",
            params![account_id, acct_name, next_bal, acct_cur, sid],
        )?;
    } else {
        conn.execute(
            "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![account_id, acct_name, snap_date, next_bal, acct_cur, provider],
        )?;
    }
    let _ = record_net_worth_snapshot(conn, &snap_date);
    Ok(())
}

/// Finds the first enabled user-defined `transfer_rules` target account ID matching a transaction.
/// Excludes rules pointing back to `source_account_id` to prevent self-mirroring loops.
pub fn match_transfer_rule(
    conn: &Connection,
    source_account_id: &str,
    merchant: &str,
    description: &str,
) -> AppResult<Option<String>> {
    let m_key = normalize_key(merchant);
    let combined = format!("{m_key} {}", normalize_key(description));
    let mut stmt = conn.prepare(
        "SELECT pattern, is_regex, target_account_id FROM transfer_rules WHERE is_enabled = 1 ORDER BY id",
    )?;
    let rows: Vec<(String, bool, String)> = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)? != 0, r.get::<_, String>(2)?))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    for (pat, is_regex, target_id) in rows {
        if target_id == source_account_id {
            continue;
        }
        if pattern_matches(&m_key, &combined, &pat, is_regex) {
            return Ok(Some(target_id));
        }
    }
    Ok(None)
}

/// Marks `source_tx_id` as `is_transfer = 1` and creates an idempotent opposite-sign mirrored
/// transaction in `target_account_id`, updating its `cash_balance_snapshots` if manual/csv.
pub fn link_transfer_mirror(
    conn: &Connection,
    source_tx_id: i64,
    target_account_id: &str,
) -> AppResult<i64> {
    let (src_acct_id, src_acct_name, booked_at, merchant, description, amount, currency, base_amount, base_currency, existing_link): (
        String, String, String, String, String, f64, String, Option<f64>, String, Option<i64>,
    ) = conn
        .query_row(
            "SELECT t.account_id, a.name, t.booked_at, t.merchant_name, t.description,
                    t.amount, t.currency, t.base_amount, t.base_currency, t.linked_transfer_tx_id
             FROM transactions t
             JOIN accounts a ON a.id = t.account_id
             WHERE t.id = ?1 AND t.deleted_at IS NULL",
            [source_tx_id],
            |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            },
        )
        .map_err(|_| AppError::not_found("Transaction not found"))?;

    if src_acct_id == target_account_id {
        return Err(AppError::bad_request("Target account must differ from source account"));
    }
    let target_exists: i64 = conn
        .query_row("SELECT COUNT(*) FROM accounts WHERE id = ?1", [target_account_id], |r| r.get(0))
        .unwrap_or(0);
    if target_exists == 0 {
        return Err(AppError::not_found("Target account not found"));
    }

    if let Some(mid) = existing_link {
        let mid_acct: Option<String> = conn
            .query_row(
                "SELECT account_id FROM transactions WHERE id = ?1 AND deleted_at IS NULL",
                [mid],
                |r| r.get(0),
            )
            .ok();
        if mid_acct.as_deref() == Some(target_account_id) {
            return Ok(mid);
        }
        // Unlink previous target cleanly before linking to the new one.
        unlink_transfer_mirror(conn, source_tx_id)?;
    }

    let mirror_ext_id = format!("mirror-tx-{source_tx_id}");
    let mirror_amount = -amount;
    let mirror_base = base_amount.map(|b| -b);
    let mirror_desc = if description.trim().is_empty() {
        format!("Transfer · {merchant}")
    } else {
        format!("Transfer · {merchant} ({description})")
    };

    // Ensure source tx is marked as an internal transfer.
    conn.execute(
        "UPDATE transactions SET is_transfer = 1, category_id = 'transfer', updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        [source_tx_id],
    )?;

    // Idempotent insert: if mirror row already exists (e.g. re-sync), reuse it.
    let existing_mirror: Option<i64> = conn
        .query_row(
            "SELECT id FROM transactions WHERE account_id = ?1 AND external_id = ?2",
            params![target_account_id, mirror_ext_id],
            |r| r.get(0),
        )
        .ok();
    let mirror_id = if let Some(mid) = existing_mirror {
        conn.execute(
            "UPDATE transactions
             SET amount = ?1, base_amount = ?2, is_transfer = 1, category_id = 'transfer',
                 deleted_at = NULL, linked_transfer_tx_id = ?3, updated_at = CURRENT_TIMESTAMP
             WHERE id = ?4",
            params![mirror_amount, mirror_base, source_tx_id, mid],
        )?;
        mid
    } else {
        conn.execute(
            "INSERT INTO transactions(
                account_id, external_id, booked_at, merchant_name, description, note,
                amount, currency, base_amount, base_currency, category_id,
                is_transfer, linked_transfer_tx_id
             ) VALUES (?1, ?2, ?3, ?4, ?5, '', ?6, ?7, ?8, ?9, 'transfer', 1, ?10)",
            params![
                target_account_id,
                mirror_ext_id,
                booked_at,
                src_acct_name,
                mirror_desc,
                mirror_amount,
                currency,
                mirror_base,
                base_currency,
                source_tx_id,
            ],
        )?;
        let mid = conn.last_insert_rowid();
        adjust_manual_cash_snapshot(conn, target_account_id, mirror_amount, &booked_at)?;
        mid
    };

    conn.execute(
        "UPDATE transactions SET linked_transfer_tx_id = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![mirror_id, source_tx_id],
    )?;
    Ok(mirror_id)
}

/// Unlinks a mirrored transfer pair, reverts the manual/csv cash balance adjustment,
/// deletes the auto-generated `mirror-tx-*` entry, and clears `is_transfer` on the source row.
pub fn unlink_transfer_mirror(conn: &Connection, tx_id: i64) -> AppResult<()> {
    let row: Option<(String, String, f64, String, Option<i64>)> = conn
        .query_row(
            "SELECT account_id, external_id, amount, booked_at, linked_transfer_tx_id
             FROM transactions WHERE id = ?1",
            [tx_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();
    let Some((acct_id, ext_id, amt, booked_at, linked_opt)) = row else {
        return Ok(());
    };
    let Some(other_id) = linked_opt else {
        return Ok(());
    };
    let other_row: Option<(String, String, f64, String)> = conn
        .query_row(
            "SELECT account_id, external_id, amount, booked_at FROM transactions WHERE id = ?1",
            [other_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok();

    let (src_id, mirror_opt) = if ext_id.starts_with("mirror-tx-") {
        (other_id, Some((tx_id, acct_id, amt, booked_at)))
    } else if let Some((oa, oe, oamt, odate)) = other_row {
        if oe.starts_with("mirror-tx-") {
            (tx_id, Some((other_id, oa, oamt, odate)))
        } else {
            // Two real transactions paired together — just unlink both without deleting.
            let _ = conn.execute(
                "UPDATE transactions SET linked_transfer_tx_id = NULL, is_transfer = 0, updated_at = CURRENT_TIMESTAMP WHERE id IN (?1, ?2)",
                params![tx_id, other_id],
            );
            return Ok(());
        }
    } else {
        (tx_id, None)
    };

    conn.execute(
        "UPDATE transactions SET linked_transfer_tx_id = NULL, is_transfer = 0, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        [src_id],
    )?;
    if let Some((mid, macct, mamt, mdate)) = mirror_opt {
        adjust_manual_cash_snapshot(conn, &macct, -mamt, &mdate)?;
        conn.execute("DELETE FROM transactions WHERE id = ?1", [mid])?;
    }
    Ok(())
}

/// Checks user-defined `transfer_rules` against `tx_id` and creates its mirror if matched.
pub fn apply_transfer_rules_to_tx(conn: &Connection, tx_id: i64) -> AppResult<bool> {
    let row: Option<(String, String, String, String, Option<i64>)> = conn
        .query_row(
            "SELECT account_id, external_id, merchant_name, description, linked_transfer_tx_id
             FROM transactions WHERE id = ?1 AND deleted_at IS NULL",
            [tx_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
        )
        .ok();
    let Some((acct_id, ext_id, merchant, desc, linked)) = row else {
        return Ok(false);
    };
    if ext_id.starts_with("mirror-tx-") || linked.is_some() {
        return Ok(false);
    }
    if let Some(target_id) = match_transfer_rule(conn, &acct_id, &merchant, &desc)? {
        link_transfer_mirror(conn, tx_id, &target_id)?;
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generic_pattern_matching() {
        assert!(pattern_matches("coffee shop", "coffee shop card", "coffee", false));
        assert!(pattern_matches("uber trip", "uber trip amsterdam", "uber|bolt", true));
        assert!(!pattern_matches("bakery", "bakery local", "uber|bolt", true));
        // Invalid regex fails safely without panic
        assert!(!pattern_matches("test", "test", "[unclosed", true));
    }
}
