use crate::db::open_connection;
use crate::integrations::{
    eb_fetch_balances, eb_fetch_transactions, fetch_etoro_portfolio, load_enable_banking_creds,
    load_etoro_creds, replace_etoro_positions, store_eb_balance, store_eb_transactions,
};
use crate::routes::AppState;
use crate::wealth::{fetch_ecb_xml, record_net_worth_snapshot, store_ecb_xml};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn seed_default_integration_settings(conn: &Connection) {
    for (provider, auto, interval, lookback) in [
        ("ecb_fx", 1, 1440, 0),
        ("enablebanking", 0, 1440, 90),
        ("etoro", 0, 1440, 0),
    ] {
        let _ = conn.execute(
            "INSERT OR IGNORE INTO integration_settings(provider, auto_sync_enabled, interval_minutes, lookback_days)
             VALUES (?1, ?2, ?3, ?4)",
            params![provider, auto, interval, lookback],
        );
    }
}

pub fn list_integration_settings(conn: &Connection) -> Value {
    seed_default_integration_settings(conn);
    let mut map = serde_json::Map::new();
    if let Ok(mut stmt) = conn.prepare(
        "SELECT provider, auto_sync_enabled, interval_minutes, lookback_days FROM integration_settings",
    ) {
        if let Ok(rows) = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)? != 0,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        }) {
            for r in rows.flatten() {
                map.insert(
                    r.0,
                    json!({
                        "auto_sync_enabled": r.1,
                        "interval_minutes": r.2,
                        "lookback_days": r.3,
                    }),
                );
            }
        }
    }
    Value::Object(map)
}

fn is_due(conn: &Connection, provider: &str) -> Option<i64> {
    let (enabled, interval, lookback): (i64, i64, i64) = conn
        .query_row(
            "SELECT auto_sync_enabled, interval_minutes, lookback_days FROM integration_settings WHERE provider = ?1",
            [provider],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .ok()?;
    if enabled == 0 {
        return None;
    }
    let last: Option<String> = conn
        .query_row(
            "SELECT finished_at FROM sync_runs WHERE provider = ?1 ORDER BY id DESC LIMIT 1",
            [provider],
            |r| r.get(0),
        )
        .ok();
    if let Some(ts) = last {
        let parsed = DateTime::parse_from_rfc3339(&ts)
            .map(|d| d.with_timezone(&Utc))
            .or_else(|_| {
                chrono::NaiveDateTime::parse_from_str(&ts, "%Y-%m-%d %H:%M:%S")
                    .map(|n| DateTime::<Utc>::from_naive_utc_and_offset(n, Utc))
            });
        if let Ok(last_dt) = parsed {
            if Utc::now() - last_dt < Duration::minutes(interval.max(5)) {
                return None;
            }
        }
    }
    Some(lookback)
}

/// Runs a single scheduler tick checking ECB FX, Enable Banking, and eToro independently.
pub async fn run_scheduler_cycle(state: &Arc<AppState>) {
    let (ecb_due, eb_due, et_due) = match open_connection(&state.config.database_path) {
        Ok(conn) => {
            seed_default_integration_settings(&conn);
            (
                is_due(&conn, "ecb_fx"),
                is_due(&conn, "enablebanking"),
                is_due(&conn, "etoro"),
            )
        }
        Err(_) => return,
    };

    if ecb_due.is_some() {
        match fetch_ecb_xml(&state.config.ecb_fx_url).await {
            Ok(xml) => {
                if let Ok(conn) = open_connection(&state.config.database_path) {
                    if let Ok(n) = store_ecb_xml(&conn, &xml) {
                        let _ = conn.execute(
                            "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('ecb_fx', 'success', ?1, 'Scheduled FX refresh')",
                            params![n as i64],
                        );
                    }
                }
            }
            Err(e) => eprintln!("[scheduler] ECB FX failed: {}", e.message),
        }
    }

    if let Some(lookback_days) = eb_due {
        let eb_creds_and_accts = open_connection(&state.config.database_path).ok().and_then(|conn| {
            let creds = load_enable_banking_creds(&conn, &state.keyring).ok()?;
            let mut stmt = conn
                .prepare("SELECT id, external_id, name FROM accounts WHERE provider = 'enablebanking' AND is_active = 1")
                .ok()?;
            let accts: Vec<(String, String, String)> = stmt
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .ok()?
                .flatten()
                .collect();
            if accts.is_empty() { None } else { Some((creds, accts)) }
        });
        if let Some((creds, accts)) = eb_creds_and_accts {
            let date_from = (Utc::now() - Duration::days(lookback_days.clamp(7, 365)))
                .format("%Y-%m-%d")
                .to_string();
            let mut ins_total = 0usize;
            for (aid, uid, name) in accts {
                if let Ok(txs) = eb_fetch_transactions(&creds, &uid, Some(&date_from)).await {
                    let bals = eb_fetch_balances(&creds, &uid).await.unwrap_or_default();
                    if let Ok(conn) = open_connection(&state.config.database_path) {
                        if let Ok((ins, _)) = store_eb_transactions(&conn, &aid, &txs) {
                            ins_total += ins;
                        }
                        let _ = store_eb_balance(&conn, &aid, &name, &bals);
                    }
                }
            }
            if let Ok(conn) = open_connection(&state.config.database_path) {
                let _ = record_net_worth_snapshot(&conn, &Utc::now().format("%Y-%m-%d").to_string());
                let _ = conn.execute(
                    "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, 'Scheduled bank sync')",
                    params![ins_total as i64],
                );
            }
        }
    }

    if et_due.is_some() {
        let creds = open_connection(&state.config.database_path)
            .ok()
            .and_then(|conn| load_etoro_creds(&conn, &state.keyring).ok());
        if let Some(creds) = creds {
            match fetch_etoro_portfolio(&creds).await {
                Ok(pos) => {
                    if let Ok(conn) = open_connection(&state.config.database_path) {
                        let _ = replace_etoro_positions(&conn, &pos);
                    }
                }
                Err(e) => eprintln!("[scheduler] eToro failed: {}", e.message),
            }
        }
    }
}

/// Spawns a lightweight Tokio background loop that checks due sync jobs every 5 minutes.
pub fn spawn_scheduler(state: Arc<AppState>) {
    tokio::spawn(async move {
        let mut ticker = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            ticker.tick().await;
            run_scheduler_cycle(&state).await;
        }
    });
}
