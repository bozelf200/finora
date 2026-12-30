use crate::db::{open_connection, open_vault_connection};
use crate::integrations::{
    eb_fetch_balances, eb_fetch_transactions, fetch_broker_positions, load_broker_creds, load_enable_banking_creds,
    replace_broker_positions, store_eb_balance, store_eb_transactions, BROKERS,
};
use crate::routes::AppState;
use crate::vault::{keyring_to_dek_hex, load_vault_meta, unwrap_user_dek};
use crate::wealth::{fetch_ecb_xml, record_net_worth_snapshot, store_ecb_xml};
use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::sync::Arc;

pub fn seed_default_integration_settings(conn: &Connection) {
    for (provider, auto, interval, lookback) in [
        ("ecb_fx", 1, 1440, 0),
        ("enablebanking", 0, 1440, 90),
    ]
    .into_iter()
    .chain(BROKERS.map(|(provider, _)| (provider, 0, 1440, 0)))
    {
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

/// Resolves the target vault connection & keyring for background sync jobs.
/// For SQLCipher-encrypted vaults in `password` mode, returns `None` while locked (true zero-trust).
fn open_scheduler_vault(state: &Arc<AppState>) -> Option<(rusqlite::Connection, crate::crypto::Keyring)> {
    let auth_conn = open_connection(&state.config.database_path).ok()?;
    let uid_opt: Option<i64> = auth_conn
        .query_row("SELECT user_id FROM user_vaults ORDER BY user_id ASC LIMIT 1", [], |r| r.get(0))
        .ok();
    if let Some(uid) = uid_opt {
        if let Some(meta) = load_vault_meta(&auth_conn, uid) {
            let kr = state.vault_cache.get(uid, meta.auto_lock_minutes).or_else(|| {
                if meta.kek_mode == "managed" {
                    unwrap_user_dek(&meta, &state.keyring, None).ok()
                } else {
                    None
                }
            })?;
            let dek_hex = keyring_to_dek_hex(&kr);
            let conn = open_vault_connection(&meta.vault_path, Some(&dek_hex)).ok()?;
            return Some((conn, kr));
        }
    }
    if crate::db::has_existing_financial_data(&state.config.database_path) {
        let conn = open_connection(&state.config.database_path).ok()?;
        return Some((conn, state.keyring.clone()));
    }
    None
}

/// Runs a single scheduler tick checking ECB FX, Enable Banking, and the brokers independently.
pub async fn run_scheduler_cycle(state: &Arc<AppState>) {
    let (ecb_due, eb_due, brokers_due) = match open_scheduler_vault(state) {
        Some((conn, _)) => {
            seed_default_integration_settings(&conn);
            (
                is_due(&conn, "ecb_fx"),
                is_due(&conn, "enablebanking"),
                BROKERS.map(|(provider, name)| (provider, name, is_due(&conn, provider).is_some())),
            )
        }
        None => return,
    };

    if ecb_due.is_some() {
        match fetch_ecb_xml(&state.config.ecb_fx_url).await {
            Ok(xml) => {
                if let Some((conn, _)) = open_scheduler_vault(state) {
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
        let eb_creds_and_accts = open_scheduler_vault(state).and_then(|(conn, kr)| {
            let creds = load_enable_banking_creds(&conn, &kr)
                .or_else(|_| load_enable_banking_creds(&conn, &state.keyring))
                .ok()?;
            let accts = crate::integrations::active_eb_sync_targets(&conn);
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
                    if let Some((conn, _)) = open_scheduler_vault(state) {
                        if let Ok((ins, _)) = store_eb_transactions(&conn, &aid, &txs) {
                            ins_total += ins;
                        }
                        let _ = store_eb_balance(&conn, &aid, &name, &bals);
                    }
                }
            }
            if let Some((conn, _)) = open_scheduler_vault(state) {
                let _ = record_net_worth_snapshot(&conn, &Utc::now().format("%Y-%m-%d").to_string());
                let _ = conn.execute(
                    "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, 'Scheduled bank sync')",
                    params![ins_total as i64],
                );
            }
        }
    }

    for (provider, name, due) in brokers_due {
        if !due {
            continue;
        }
        let creds = open_scheduler_vault(state).and_then(|(conn, kr)| {
            load_broker_creds(&conn, &kr, provider)
                .or_else(|_| load_broker_creds(&conn, &state.keyring, provider))
                .ok()
        });
        if let Some(creds) = creds {
            match fetch_broker_positions(&creds).await {
                Ok(pos) => {
                    if let Some((conn, _)) = open_scheduler_vault(state) {
                        let _ = replace_broker_positions(&conn, provider, &pos);
                    }
                }
                Err(e) => eprintln!("[scheduler] {name} failed: {}", e.message),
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
