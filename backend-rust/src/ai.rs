use crate::crypto::{mask_secret, Keyring};
use crate::error::AppResult;
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::{json, Value};

#[derive(Debug, Serialize)]
pub struct AiProviderStatus {
    pub id: String,
    pub model: String,
    pub endpoint: String,
    pub has_saved_key: bool,
    pub masked_key: String,
    pub requires_api_key: bool,
    pub is_enabled: bool,
    pub advisor_enabled: bool,
    pub category_enabled: bool,
}

pub fn list_ai_providers(conn: &Connection, keyring: &Keyring) -> AppResult<Vec<AiProviderStatus>> {
    let mut stmt = conn.prepare(
        "SELECT provider, model, api_key, endpoint, is_enabled, advisor_enabled, category_enabled
         FROM ai_provider_settings ORDER BY provider",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<String>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, i64>(4)? != 0,
            r.get::<_, i64>(5)? != 0,
            r.get::<_, i64>(6)? != 0,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        let (provider, model, enc_key, endpoint, is_enabled, advisor_enabled, category_enabled) = r?;
        let (has_key, masked) = match enc_key.as_deref() {
            Some(s) if !s.trim().is_empty() => {
                let aad = format!("ai_provider_settings:api_key:{provider}");
                match keyring.decrypt(s, &aad) {
                    Ok(pt) => (!pt.trim().is_empty(), mask_secret(&pt)),
                    Err(_) => (true, "••••(locked)".into()),
                }
            }
            _ => (false, String::new()),
        };
        out.push(AiProviderStatus {
            requires_api_key: provider != "local",
            id: provider,
            model,
            endpoint,
            has_saved_key: has_key,
            masked_key: masked,
            is_enabled,
            advisor_enabled,
            category_enabled,
        });
    }
    Ok(out)
}

pub fn save_ai_provider(
    conn: &Connection,
    keyring: &Keyring,
    provider: &str,
    model: &str,
    endpoint: &str,
    is_enabled: bool,
    advisor_enabled: bool,
    category_enabled: bool,
    new_api_key: Option<&str>,
) -> AppResult<()> {
    let existing_key: Option<String> = conn
        .query_row(
            "SELECT api_key FROM ai_provider_settings WHERE provider = ?1",
            [provider],
            |r| r.get(0),
        )
        .ok()
        .flatten();

    let stored_key = match new_api_key {
        Some(k) if !k.trim().is_empty() => {
            let aad = format!("ai_provider_settings:api_key:{provider}");
            let enc = keyring
                .encrypt(k.trim(), &aad)
                .map_err(crate::error::AppError::internal)?;
            Some(enc)
        }
        _ => existing_key,
    };

    conn.execute(
        "INSERT INTO ai_provider_settings(provider, model, api_key, endpoint, is_enabled, advisor_enabled, category_enabled, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CURRENT_TIMESTAMP)
         ON CONFLICT(provider) DO UPDATE SET
           model=excluded.model, api_key=excluded.api_key, endpoint=excluded.endpoint,
           is_enabled=excluded.is_enabled, advisor_enabled=excluded.advisor_enabled,
           category_enabled=excluded.category_enabled, updated_at=CURRENT_TIMESTAMP",
        params![
            provider,
            model.trim(),
            stored_key,
            endpoint.trim(),
            if is_enabled { 1 } else { 0 },
            if advisor_enabled { 1 } else { 0 },
            if category_enabled { 1 } else { 0 }
        ],
    )?;
    Ok(())
}

/// Builds a strictly aggregated, privacy-safe financial summary.
/// NEVER includes raw transactions, merchant personal names, account numbers, or credentials.
/// Contains ZERO personal/regional hardcoded category guidance (no "tian", no Dutch brands).
pub fn aggregated_summary(conn: &Connection) -> AppResult<Value> {
    let base: String = conn
        .query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into());
    let total_tx: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
    let uncat_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM transactions WHERE coalesce(category_id, 'other') = 'other'",
        [],
        |r| r.get(0),
    )?;
    let income: f64 = conn.query_row(
        "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE amount > 0 AND is_transfer = 0 AND refund_of_transaction_id IS NULL",
        [],
        |r| r.get(0),
    )?;
    let regular_spend: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND is_transfer = 0 AND event_id IS NULL",
        [],
        |r| r.get(0),
    )?;
    let trip_spend: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND event_id IS NOT NULL",
        [],
        |r| r.get(0),
    )?;
    let recurring_floor: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND is_recurring = 1 AND is_transfer = 0",
        [],
        |r| r.get(0),
    )?;
    let budget_cap: f64 = conn.query_row(
        "SELECT COALESCE(SUM(monthly_budget), 0) FROM categories WHERE is_system = 0 AND is_active = 1",
        [],
        |r| r.get(0),
    )?;

    let mut cstmt = conn.prepare(
        "SELECT c.name, c.monthly_budget,
                COALESCE(SUM(CASE WHEN t.amount < 0 AND t.is_transfer = 0 AND t.event_id IS NULL THEN -t.amount ELSE 0 END), 0) AS spent
         FROM categories c
         LEFT JOIN transactions t ON t.category_id = c.id
         WHERE c.is_system = 0 AND c.is_active = 1
         GROUP BY c.id ORDER BY spent DESC",
    )?;
    let categories: Vec<Value> = cstmt
        .query_map([], |r| {
            Ok(json!({
                "category": r.get::<_, String>(0)?,
                "budget": r.get::<_, f64>(1)?,
                "spent": r.get::<_, f64>(2)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let wm = crate::wealth::wealth_dashboard(conn)?;

    Ok(json!({
        "base_currency": base,
        "privacy_mode": "aggregated_only",
        "transaction_count": total_tx,
        "uncategorized_count": uncat_count,
        "income_total": income,
        "regular_spend": regular_spend,
        "trip_spend_isolated": trip_spend,
        "net_regular_cashflow": income - regular_spend,
        "recurring_floor": recurring_floor,
        "monthly_budget_cap": budget_cap,
        "categories": categories,
        "wealth": {
            "gross_assets": wm.gross_assets,
            "liabilities": wm.liability_total,
            "net_worth": wm.net_worth,
            "cash_total": wm.cash_total,
            "investment_total": wm.investment_total,
            "unrealized_pnl": wm.unrealized_pnl,
            "holding_count": wm.positions.len(),
            "allocation_drift": wm.allocation_drift,
        }
    }))
}
