use crate::db::normalize_key;
use crate::error::AppResult;
use chrono::NaiveDate;
use regex::Regex;
use rusqlite::Connection;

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
