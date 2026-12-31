use crate::auth::{
    build_otpauth_uri, check_lockout, clear_failed_attempts, consume_challenge_user,
    create_mfa_challenge, create_session, delete_challenge, generate_totp_secret, hash_password,
    is_session_locked, list_user_sessions, record_failed_attempt, remaining_recovery_codes,
    render_qr_svg, replace_recovery_codes, revoke_other_sessions, revoke_session,
    set_session_locked, user_count, validate_session, verify_mfa_or_recovery, verify_password,
    verify_totp_code, SESSION_COOKIE_NAME,
};
use crate::backups::{
    export_encrypted_backup, export_encrypted_backup_asymmetric, restore_encrypted_backup,
    verify_encrypted_backup,
};
use crate::config::AppConfig;
use crate::crypto::{
    backup_key_fingerprint, constant_time_eq, generate_backup_keypair, mask_secret,
    parse_backup_public_key, sha256_hex, BackupKeypair, EncryptedBackupEnvelope, Keyring,
    BACKUP_PUB_PREFIX,
};
use crate::csv_import::{commit_csv, preview_csv};
use crate::db::{has_existing_financial_data, normalize_key, open_connection, open_vault_connection, stable_slug};
use crate::error::{AppError, AppResult};
use crate::integrations::{
    active_eb_sync_targets, eb_exchange_code, eb_fetch_balances, eb_fetch_transactions,
    eb_fetch_transactions_with_stats, eb_list_aspsps, eb_start_auth, broker_name, fetch_broker_data, BrokerData, BROKERS, integration_overview,
    load_broker_creds, load_enable_banking_creds, reencrypt_legacy_vault_secrets,
    replace_broker_data, store_eb_balance,
    store_eb_session_pending, store_eb_transactions,
};
use crate::lan::{LanSettings, LanSyncManager};
use crate::mcp::McpServerManager;
use crate::rules::{count_pattern_hits, is_statistically_recurring, match_category};
use crate::cash::{self, CashEntry};
use crate::fixed_costs::{self, FixedCost};
use crate::salary_plan::{self, SalaryPlan};
use crate::scheduler::{list_integration_settings, seed_default_integration_settings};
use crate::trip_report::generate_trip_pdf;
use crate::vault::{
    keyring_to_dek_hex, load_vault_meta, migrate_vault_to_sqlcipher, provision_user_vault,
    rotate_recovery_key, rotate_user_kek, unwrap_dek_with_recovery, unwrap_user_dek,
    verify_recovery_key, VaultKeyCache,
};
use crate::wealth::{
    compute_yearly_tax_summary, fetch_ecb_xml, record_net_worth_snapshot, store_ecb_xml,
    wealth_dashboard,
};
use axum::{
    body::Body,
    extract::{Path, Query, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{delete, get, post, put},
    Json, Router,
};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tower_http::limit::RequestBodyLimitLayer;

tokio::task_local! {
    static ACTIVE_VAULT: (PathBuf, Keyring, bool);
}

#[derive(Clone)]
pub struct AppState {
    pub config: AppConfig,
    pub keyring: Keyring,
    pub vault_cache: VaultKeyCache,
    pub lan_manager: Arc<LanSyncManager>,
    pub mcp_manager: Arc<McpServerManager>,
    pub is_lan_listener: bool,
    pub is_tls_listener: bool,
}

impl AppState {
    /// Opens the system auth/metadata database (`users`, `auth_sessions`, `user_vaults`).
    fn auth_conn(&self) -> AppResult<Connection> {
        open_connection(&self.config.database_path)
    }

    /// Opens the currently authenticated user's isolated SQLite vault (SQLCipher AES-256 when encrypted).
    fn conn(&self) -> AppResult<Connection> {
        let res = ACTIVE_VAULT.try_with(|v| (v.0.clone(), v.1.clone(), v.2));
        match res {
            Ok((path, kr, enc)) => {
                if enc {
                    let dek_hex = keyring_to_dek_hex(&kr);
                    open_vault_connection(&path, Some(&dek_hex))
                } else {
                    open_vault_connection(&path, None)
                }
            }
            Err(_) => open_connection(&self.config.database_path),
        }
    }

    fn active_dek_hex(&self) -> Option<zeroize::Zeroizing<String>> {
        ACTIVE_VAULT
            .try_with(|v| if v.2 { Some(keyring_to_dek_hex(&v.1)) } else { None })
            .ok()
            .flatten()
    }

    fn active_keyring(&self) -> Keyring {
        ACTIVE_VAULT
            .try_with(|v| v.1.clone())
            .unwrap_or_else(|_| self.keyring.clone())
    }

    fn active_db_path(&self) -> PathBuf {
        ACTIVE_VAULT
            .try_with(|v| v.0.clone())
            .unwrap_or_else(|_| self.config.database_path.clone())
    }
}

pub fn build_router(state: Arc<AppState>) -> Router {
    let api = Router::new()
        .route("/health", get(health))
        .route("/security/status", get(security_status))
        .route("/dashboard", get(get_dashboard))
        .route("/analytics", get(get_analytics))
        // Categories CRUD
        .route("/categories", get(list_categories).post(create_category))
        .route("/categories/:id", put(update_category).delete(delete_category))
        // Transactions CRUD + Split Transactions
        .route("/transactions", get(list_transactions).post(create_transaction))
        .route("/transactions/:id", put(update_transaction).delete(delete_transaction))
        .route("/transactions/:id/splits", put(set_transaction_splits))
        .route("/transactions/:id/link-transfer", post(link_transaction_transfer).delete(unlink_transaction_transfer))
        .route("/transfer-rules", get(list_transfer_rules).post(create_transfer_rule))
        .route("/transfer-rules/:id", put(update_transfer_rule).delete(delete_transfer_rule))
        // Accounts management
        .route("/accounts", get(list_accounts).post(create_account))
        .route("/accounts/:id", put(rename_account))
        .route("/accounts/:id/archive", post(archive_account))
        .route("/accounts/:id/sync", post(sync_single_account))
        .route("/accounts/:id/sync-pause", put(set_account_sync_pause))
        // Transfers & Refunds (generic symmetry matching — zero bank hacks)
        .route("/transfers/candidates", get(transfer_candidates))
        .route("/transfers/confirm", post(confirm_transfer))
        .route("/refunds/candidates", get(refund_candidates))
        .route("/refunds/confirm", post(confirm_refund))
        .route("/refunds/reject", post(reject_refund))
        .route("/refunds/unlink", post(unlink_refund))
        .route("/reimbursements/purchases", get(list_reimbursement_purchases))
        // Rules (purely user-defined + preview hit count)
        .route("/rules", get(list_rules))
        .route("/rules/merchant", post(create_merchant_rule))
        .route("/rules/merchant/:key", put(toggle_merchant_rule).delete(delete_merchant_rule))
        .route("/rules/pattern", post(create_pattern_rule))
        .route("/rules/pattern/preview", post(preview_pattern_rule))
        .route("/rules/pattern/:id", put(toggle_pattern_rule).delete(delete_pattern_rule))
        // Trips / Events (allows pre-trip bookings with soft flag!)
        .route("/events", get(list_events).post(create_event))
        .route("/events/:id", get(get_event_detail).delete(delete_event))
        .route("/events/:id/complete", post(complete_event))
        .route("/events/:id/transactions", put(set_event_transactions))
        .route("/events/:id/report.pdf", get(download_event_pdf))
        // Savings Goals / Sinking Funds (小金库)
        .route("/fixed-costs", get(get_fixed_costs).post(add_fixed_cost))
        .route("/fixed-costs/:id", put(update_fixed_cost).delete(remove_fixed_cost))
        .route("/cash", get(get_cash))
        .route("/cash/entries", post(add_cash_entry))
        .route("/cash/entries/:id/match", post(match_cash_entry))
        .route("/salary-plan", get(get_salary_plan).put(update_salary_plan))
        .route("/goals", get(list_goals).post(create_goal))
        .route("/goals/:id", put(update_goal).delete(delete_goal))
        .route("/goals/:id/entries", post(add_goal_entry))
        // Money Lent / Receivables (借出 / 应收款 — excluded from gross assets & net worth)
        .route("/receivables", get(list_receivables).post(create_receivable))
        .route("/receivables/candidates", get(list_repayment_candidates))
        .route("/receivables/:id", delete(delete_receivable))
        .route("/receivables/:id/repay", post(repay_receivable))
        .route("/receivables/:id/reopen", post(reopen_receivable))
        // P0 Wealth: Holdings, Liabilities, Targets, Stacked History, FX, Tax Statements
        .route("/wealth", get(get_wealth))
        .route("/wealth/positions", post(create_position))
        .route("/wealth/positions/:id", put(update_position).delete(delete_position))
        .route("/wealth/liabilities", post(create_liability))
        .route("/wealth/liabilities/:id", delete(delete_liability))
        .route("/wealth/targets", put(save_targets))
        .route("/wealth/asset-classes", post(create_asset_class))
        .route("/wealth/asset-classes/:name", delete(delete_asset_class))
        .route("/wealth/positions/:id/class", put(update_position_class))
        .route("/wealth/cash-snapshots", post(create_cash_snapshot))
        .route("/wealth/snapshots", post(take_wealth_snapshot))
        .route("/wealth/fx-rates", put(upsert_fx_rate))
        .route("/wealth/fx-rates/sync-ecb", post(sync_ecb))
        .route("/wealth/investment-events", post(create_investment_event))
        .route("/wealth/tax-summary", get(get_tax_summary))
        .route("/investments/trends", get(get_investments_trends))
        // Local MCP Server (opt-in, loopback-only, Bearer token auth)
        .route("/mcp/status", get(get_mcp_status))
        .route("/mcp/settings", put(update_mcp_settings))
        .route("/mcp/rotate-token", post(rotate_mcp_token))
        .route("/mcp/external-assets", get(list_mcp_external_assets).delete(clear_mcp_external_assets))
        // Offline Sync & Conflict Management (Phase 1: push/pull, field-level LWW, tombstones)
        .route("/sync/status", get(get_sync_status_route))
        .route("/sync/push", post(sync_push_route))
        .route("/sync/pull", get(sync_pull_route))
        .route("/sync/conflicts", get(list_sync_conflicts_route))
        .route("/sync/conflicts/:id/resolve", post(resolve_sync_conflict_route))
        // Settings & Encrypted Integration Credentials
        .route("/settings", get(get_settings).put(update_settings))
        .route("/credentials", get(list_credentials))
        .route("/credentials/:provider", put(save_credentials))
        .route("/credentials/:provider/verify", post(verify_credentials))
        // CSV Import
        .route("/imports/csv/preview", post(csv_preview))
        .route("/imports/csv/commit", post(csv_commit))
        .route("/imports/holdings", post(import_holdings))
        // Direct Integrations (Enable Banking RS256 + read-only brokers + Scheduler)
        .route("/integrations/status", get(get_integrations_status))
        .route("/integrations/settings", get(get_integration_settings))
        .route("/integrations/key-page/:provider", get(get_key_page))
        .route("/integrations/settings/:provider", put(update_integration_settings))
        .route("/integrations/sync-all", post(sync_all_integrations))
        .route("/integrations/enable-banking/aspsps", get(eb_aspsps))
        .route("/integrations/enable-banking/authorize", post(eb_authorize))
        .route("/integrations/enable-banking/exchange", post(eb_exchange_manual))
        .route("/integrations/enable-banking/sync", post(eb_sync))
        .route("/integrations/enable-banking/pending-accounts", get(eb_pending_accounts))
        .route("/integrations/enable-banking/confirm-mapping", post(eb_confirm_mapping))
        .route("/integrations/etoro/sync", post(|State(s): State<Arc<AppState>>| broker_sync(s, "etoro")))
        .route("/integrations/trading212/sync", post(|State(s): State<Arc<AppState>>| broker_sync(s, "trading212")))
        .route("/integrations/okx/sync", post(|State(s): State<Arc<AppState>>| broker_sync(s, "okx")))
        .route("/integrations/bitvavo/sync", post(|State(s): State<Arc<AppState>>| broker_sync(s, "bitvavo")))
        // Encrypted SQLite Backups (.fosbak v1 passphrase & v2 X25519 public key)
        .route("/backups/status", get(backup_status))
        .route("/backups/keypair", post(backup_generate_keypair))
        .route("/backups/public-key", put(backup_save_public_key))
        .route("/backups/export", post(backup_export))
        .route("/backups/verify", post(backup_verify))
        .route("/backups/restore", post(backup_restore))
        // Access Audit Log & Auth / MFA
        .route("/access-log", get(list_access_log))
        .route("/sync-info", get(get_sync_info))
        .route("/sync/pairing-qr", get(get_pairing_qr))
        .route("/network/settings", get(get_network_settings).put(update_network_settings))
        .route("/discovery/servers", get(discover_lan_servers_api))
        .route("/auth/status", get(auth_status))
        .route("/auth/setup", post(auth_setup))
        .route("/auth/register", post(auth_register))
        .route("/auth/login", post(auth_login))
        .route("/auth/login/mfa", post(auth_login_mfa))
        .route("/auth/reset-with-recovery", post(auth_reset_with_recovery))
        .route("/auth/logout", post(auth_logout))
        .route("/auth/lock", post(auth_screen_lock))
        .route("/auth/unlock", post(auth_screen_unlock))
        .route("/auth/unlock-biometric", post(auth_unlock_biometric))
        .route("/auth/biometric/status", get(auth_biometric_status))
        .route("/auth/biometric/enroll", post(auth_biometric_enroll))
        .route("/auth/biometric", delete(auth_biometric_revoke))
        .route("/auth/mfa/enroll", post(auth_mfa_enroll))
        .route("/auth/mfa/confirm", post(auth_mfa_confirm))
        .route("/auth/mfa/disable", post(auth_mfa_disable))
        .route("/auth/password", post(auth_change_password))
        .route("/auth/sessions", get(auth_sessions))
        .route("/auth/sessions/:prefix", delete(auth_revoke_session))
        // Per-user SQLCipher Vault Encryption
        .route("/vault/status", get(vault_status))
        .route("/vault/unlock", post(vault_unlock))
        .route("/vault/lock", post(vault_lock))
        .route("/vault/rotate-kek", post(vault_rotate_kek))
        .route("/vault/encrypt-db", post(vault_encrypt_db))
        .route("/vault/recovery-key/rotate", post(vault_rotate_recovery_key))
        .route("/vault/recovery-key/verify", post(vault_verify_recovery_key))
        .route("/vault/settings", put(vault_update_settings))
        .route_layer(middleware::from_fn_with_state(state.clone(), optional_auth_middleware));

    Router::new()
        .route("/callback", get(eb_oauth_callback))
        .nest("/api", api)
        .fallback(get(serve_static))
        .layer(RequestBodyLimitLayer::new(12 * 1024 * 1024))
        .layer(middleware::from_fn_with_state(state.clone(), security_headers_middleware))
        .with_state(state)
}

fn origin_allowed(origin: &str, configured: &[String]) -> bool {
    if matches!(
        origin,
        "tauri://localhost" | "http://tauri.localhost" | "https://tauri.localhost"
    ) {
        return true;
    }
    if origin.starts_with("http://127.0.0.1:")
        || origin.starts_with("http://localhost:")
        || origin == "http://127.0.0.1"
        || origin == "http://localhost"
    {
        return true;
    }
    configured.iter().any(|allowed| allowed != "*" && allowed == origin)
}

async fn security_headers_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let is_api = req.uri().path().starts_with("/api/");
    let req_origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string());
    let cors_origin = req_origin
        .as_deref()
        .filter(|o| origin_allowed(o, &state.config.allowed_origins))
        .and_then(|o| HeaderValue::from_str(o).ok());

    if is_api && req.method() == axum::http::Method::OPTIONS {
        let mut res = StatusCode::NO_CONTENT.into_response();
        let headers = res.headers_mut();
        if let Some(val) = cors_origin {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Authorization, Content-Type, X-Session-Token"),
            );
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
            );
            headers.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
            headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        }
        return res;
    }

    let mut res = next.run(req).await;
    let headers = res.headers_mut();
    headers.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    if state.is_tls_listener {
        headers.insert(
            header::STRICT_TRANSPORT_SECURITY,
            HeaderValue::from_static("max-age=31536000; includeSubDomains"),
        );
    }
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data:; font-src 'self'; connect-src 'self'; frame-ancestors 'none'; base-uri 'self'",
        ),
    );
    if is_api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, max-age=0"));
        headers.insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
        if let Some(val) = cors_origin {
            headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, val);
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                HeaderValue::from_static("Authorization, Content-Type, X-Session-Token"),
            );
            headers.insert(
                header::ACCESS_CONTROL_ALLOW_METHODS,
                HeaderValue::from_static("GET, POST, PUT, DELETE, OPTIONS"),
            );
            headers.insert(header::ACCESS_CONTROL_ALLOW_CREDENTIALS, HeaderValue::from_static("true"));
            headers.insert(header::VARY, HeaderValue::from_static("Origin"));
        }
    }
    res
}

async fn get_sync_info(State(state): State<Arc<AppState>>) -> Json<Value> {
    let auth_configured = state.auth_conn().map(|c| user_count(&c) > 0).unwrap_or(false);
    let lan = state.lan_manager.status(auth_configured, state.is_lan_listener);
    Json(json!({
        "bind_host": state.config.bind_host,
        "port": state.config.port,
        "remote_exposed": !state.config.is_loopback_bind() || lan.lan_running,
        "lan_running": lan.lan_running,
        "lan_port": lan.port,
        "tls_enabled": lan.tls_enabled,
        "tls_cert_fingerprint": lan.tls_cert_fingerprint,
        "scheme": lan.scheme,
        "auth_enabled": state.config.api_token.is_some(),
        "allowed_origins": state.config.allowed_origins,
    }))
}

async fn get_network_settings(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::new(
            StatusCode::FORBIDDEN,
            "Network listener settings can only be changed locally on the host computer",
        ));
    }
    let conn = state.auth_conn()?;
    let status = state.lan_manager.status(user_count(&conn) > 0, false);
    Ok(Json(serde_json::to_value(status).map_err(|e| AppError::internal(e.to_string()))?))
}

async fn update_network_settings(
    State(state): State<Arc<AppState>>,
    Json(p): Json<LanSettings>,
) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::new(
            StatusCode::FORBIDDEN,
            "Network listener settings can only be changed locally on the host computer",
        ));
    }
    let status = state.lan_manager.apply(p, state.clone()).await?;
    Ok(Json(serde_json::to_value(status).map_err(|e| AppError::internal(e.to_string()))?))
}

async fn get_pairing_qr(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.auth_conn()?;
    let auth_configured = user_count(&conn) > 0;
    let lan = state.lan_manager.status(auth_configured, state.is_lan_listener);
    let url = if lan.lan_running {
        lan.url.clone()
    } else {
        format!("http://{}:{}", lan.lan_ip, state.config.port)
    };
    let (active_username, active_vault_fp) = match current_authenticated_user(&state, &headers) {
        Ok((u, _)) => {
            let vfp = load_vault_meta(&conn, u.id)
                .map(|m| m.dek_fingerprint)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| state.keyring.key_fingerprint.clone());
            (u.username, vfp)
        }
        Err(_) => (String::new(), state.keyring.key_fingerprint.clone()),
    };
    let want_restore = !state.is_lan_listener && q.get("restore").map(|v| v == "1").unwrap_or(false);
    let vault_is_empty = if want_restore {
        state
            .conn()
            .ok()
            .and_then(|vc| {
                vc.query_row("SELECT COUNT(*) FROM transactions WHERE deleted_at IS NULL", [], |r| {
                    r.get::<_, i64>(0)
                })
                .ok()
            })
            .unwrap_or(0)
            == 0
    } else {
        false
    };
    let restore_mode = want_restore && vault_is_empty;
    let qr_payload = if lan.lan_running && lan.tls_enabled && !lan.tls_cert_fingerprint.is_empty() {
        let mut obj = json!({
            "app": "finora",
            "url": url,
            "cert_fp": lan.tls_cert_fingerprint,
            "key_fp": state.keyring.key_fingerprint,
            "vault_fp": active_vault_fp,
            "tls": true,
        });
        if !active_username.is_empty() {
            obj["username"] = json!(active_username);
        }
        if restore_mode {
            obj["restore_mode"] = json!(true);
        }
        obj.to_string()
    } else {
        url.clone()
    };
    let qr_svg = render_qr_svg(&qr_payload)?;
    let remote_exposed = !state.config.is_loopback_bind() || lan.lan_running;
    Ok(Json(json!({
        "url": url,
        "lan_ip": lan.lan_ip,
        "port": if lan.lan_running { lan.port } else { state.config.port },
        "tls_enabled": lan.tls_enabled,
        "tls_cert_fingerprint": lan.tls_cert_fingerprint,
        "key_fingerprint": state.keyring.key_fingerprint,
        "username": active_username,
        "vault_fp": active_vault_fp,
        "restore_mode": restore_mode,
        "remote_exposed": remote_exposed,
        "lan_running": lan.lan_running,
        "auth_configured": auth_configured,
        "api_token_required": state.config.api_token.is_some(),
        "qr_svg": qr_svg,
        "host_cmd": format!("FINANCE_BIND_HOST=0.0.0.0 FINANCE_PORT={} FINANCE_API_TOKEN=\"<random-token>\" make rust-run", state.config.port),
    })))
}

async fn discover_lan_servers_api() -> AppResult<Json<Vec<crate::discovery::DiscoveredServer>>> {
    let found = tokio::task::spawn_blocking(|| crate::discovery::browse_lan_servers(2000))
        .await
        .map_err(|e| AppError::internal(format!("mDNS scan failed: {e}")))?;
    Ok(Json(found))
}

fn extract_session_token(req: &Request) -> Option<String> {
    if let Some(tok) = req
        .headers()
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
    {
        return Some(tok.to_string());
    }
    let cookie_hdr = req.headers().get(header::COOKIE)?.to_str().ok()?;
    for part in cookie_hdr.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
            if k == SESSION_COOKIE_NAME && !v.trim().is_empty() {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn build_session_cookie(token: &str, max_age: i64, secure: bool) -> HeaderValue {
    let sec_attr = if secure { "; Secure" } else { "" };
    let val = format!(
        "{SESSION_COOKIE_NAME}={token}; Path=/; HttpOnly; SameSite=Lax{sec_attr}; Max-Age={max_age}"
    );
    HeaderValue::from_str(&val).unwrap_or_else(|_| HeaderValue::from_static(""))
}

fn is_public_api_path(path: &str) -> bool {
    matches!(
        path,
        "/api/health"
            | "/api/auth/status"
            | "/api/auth/setup"
            | "/api/auth/register"
            | "/api/auth/login"
            | "/api/auth/login/mfa"
            | "/api/auth/reset-with-recovery"
            | "/api/auth/logout"
            | "/health"
            | "/auth/status"
            | "/auth/setup"
            | "/auth/register"
            | "/auth/login"
            | "/auth/login/mfa"
            | "/auth/reset-with-recovery"
            | "/auth/logout"
    )
}

fn is_vault_control_path(path: &str) -> bool {
    matches!(
        path,
        "/api/vault/status" | "/api/vault/unlock" | "/api/vault/lock" | "/vault/status" | "/vault/unlock" | "/vault/lock"
    )
}

async fn optional_auth_middleware(
    State(state): State<Arc<AppState>>,
    req: Request,
    next: Next,
) -> Response {
    let req_path = req.uri().path().to_string();
    if is_public_api_path(&req_path) {
        return next.run(req).await;
    }

    // 1. Bearer API token grants access when configured and matched (automation / primary vault).
    if let Some(expected) = &state.config.api_token {
        let supplied = req
            .headers()
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .unwrap_or("");
        if !supplied.is_empty() && constant_time_eq(supplied, expected) {
            return next.run(req).await;
        }
    }

    // 2. If user accounts are configured, require a valid login session AND scope to that user's isolated vault!
    let has_users = state.auth_conn().map(|c| user_count(&c) > 0).unwrap_or(false);
    if has_users {
        if let Some(tok) = extract_session_token(&req) {
            if let Ok(auth_conn) = state.auth_conn() {
                if let Some(user) = validate_session(&auth_conn, &tok) {
                    if is_session_locked(&auth_conn, &tok)
                        && !req_path.starts_with("/api/auth/")
                        && !req_path.starts_with("/auth/")
                    {
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({
                                "error": "Screen is locked. Enter your password to continue.",
                                "screen_locked": true,
                                "username": user.username,
                            })),
                        )
                            .into_response();
                    }
                    if let Some(meta) = load_vault_meta(&auth_conn, user.id) {
                        // Resolve unlocked DEK for this user's vault.
                        let maybe_dek = state
                            .vault_cache
                            .get(user.id, meta.auto_lock_minutes)
                            .or_else(|| {
                                if meta.kek_mode == "managed" {
                                    let kr = unwrap_user_dek(&meta, &state.keyring, None).ok()?;
                                    state.vault_cache.store(user.id, kr.clone());
                                    Some(kr)
                                } else {
                                    None
                                }
                            });
                        if let Some(dek_kr) = maybe_dek {
                            let vault_path = meta.vault_path.clone();
                            let db_enc = meta.db_encrypted;
                            return ACTIVE_VAULT
                                .scope((vault_path, dek_kr, db_enc), next.run(req))
                                .await;
                        }
                        if is_vault_control_path(&req_path) || req_path.starts_with("/api/auth/") || req_path.starts_with("/auth/") {
                            return next.run(req).await;
                        }
                        return (
                            StatusCode::UNAUTHORIZED,
                            Json(json!({
                                "error": "Vault is locked. Unlock with your password.",
                                "vault_locked": true,
                                "kek_mode": meta.kek_mode,
                            })),
                        )
                            .into_response();
                    }
                    return next.run(req).await;
                }
            }
        }
        return AppError::unauthorized("Sign in required").into_response();
    }

    // 3. Otherwise fall back to optional FINANCE_API_TOKEN lock.
    if state.config.api_token.is_some() {
        return AppError::unauthorized("Valid Bearer token required").into_response();
    }
    next.run(req).await
}

/* ================= Auth & TOTP MFA Handlers ================= */

fn current_authenticated_user(
    state: &AppState,
    headers: &axum::http::HeaderMap,
) -> AppResult<(crate::auth::AuthUser, Option<String>)> {
    let conn = state.auth_conn()?;
    let tok = headers
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .or_else(|| {
            let hdr = headers.get(header::COOKIE)?.to_str().ok()?;
            for part in hdr.split(';') {
                let mut kv = part.trim().splitn(2, '=');
                if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
                    if k == SESSION_COOKIE_NAME && !v.trim().is_empty() {
                        return Some(v.trim().to_string());
                    }
                }
            }
            None
        });
    if let Some(raw) = tok {
        if let Some(user) = validate_session(&conn, &raw) {
            return Ok((user, Some(raw)));
        }
    }
    if let Some(expected) = &state.config.api_token {
        let supplied = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .unwrap_or("");
        if !supplied.is_empty() && constant_time_eq(supplied, expected) {
            let row = conn
                .query_row(
                    "SELECT id, username, mfa_enabled FROM users ORDER BY id ASC LIMIT 1",
                    [],
                    |r| {
                        Ok(crate::auth::AuthUser {
                            id: r.get(0)?,
                            username: r.get(1)?,
                            mfa_enabled: r.get::<_, i64>(2)? != 0,
                        })
                    },
                )
                .map_err(|_| AppError::bad_request("No user account configured yet"))?;
            return Ok((row, None));
        }
    }
    Err(AppError::unauthorized("Valid login session required"))
}

fn session_json_response(username: &str, mfa_enabled: bool, token: String, secure: bool) -> Response {
    let mut res = Json(json!({
        "authenticated": true,
        "username": username,
        "mfa_enabled": mfa_enabled,
        "session_token": token,
    }))
    .into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, build_session_cookie(&token, 14 * 86400, secure));
    res
}

async fn auth_status(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let conn = state.auth_conn()?;
    let configured = user_count(&conn) > 0;
    if !configured {
        let legacy_data = has_existing_financial_data(&state.config.database_path);
        return Ok(Json(json!({
            "auth_configured": false,
            "authenticated": true,
            "username": Value::Null,
            "mfa_enabled": false,
            "recovery_codes_remaining": 0,
            "api_token_lock": state.config.api_token.is_some(),
            "vault_locked": false,
            "kek_mode": "managed",
            "db_encrypted": false,
            "has_recovery_key": false,
            "legacy_unlinked_data": legacy_data,
        })));
    }
    match current_authenticated_user(&state, &headers) {
        Ok((u, tok)) => {
            let screen_locked = tok.as_deref().map(|t| is_session_locked(&conn, t)).unwrap_or(false);
            let meta = load_vault_meta(&conn, u.id);
            let (vault_locked, kek_mode, auto_lock_minutes, db_encrypted, has_rk, rk_fp) = match &meta {
                Some(m) => {
                    let unlocked = m.kek_mode == "managed"
                        || state.vault_cache.get(u.id, m.auto_lock_minutes).is_some();
                    (
                        !unlocked,
                        m.kek_mode.clone(),
                        m.auto_lock_minutes,
                        m.db_encrypted,
                        !m.recovery_wrapped_dek.is_empty(),
                        m.recovery_fingerprint.clone(),
                    )
                }
                None => (false, "managed".to_string(), 0, false, false, String::new()),
            };
            Ok(Json(json!({
                "auth_configured": true,
                "authenticated": true,
                "username": u.username,
                "vault_fp": meta.as_ref().map(|m| m.dek_fingerprint.clone()).unwrap_or_default(),
                "mfa_enabled": u.mfa_enabled,
                "recovery_codes_remaining": remaining_recovery_codes(&conn, u.id),
                "api_token_lock": state.config.api_token.is_some(),
                "screen_locked": screen_locked,
                "vault_locked": vault_locked,
                "kek_mode": kek_mode,
                "auto_lock_minutes": auto_lock_minutes,
                "db_encrypted": db_encrypted,
                "has_recovery_key": has_rk,
                "recovery_fingerprint": rk_fp,
            })))
        }
        Err(_) => Ok(Json(json!({
            "auth_configured": true,
            "authenticated": false,
            "username": Value::Null,
            "mfa_enabled": false,
            "recovery_codes_remaining": 0,
            "api_token_lock": state.config.api_token.is_some(),
            "vault_locked": false,
            "kek_mode": "managed",
        }))),
    }
}

#[derive(Deserialize)]
struct AuthCredsInput {
    username: String,
    password: String,
    device_label: Option<String>,
    kek_mode: Option<String>,
}

async fn create_user_and_vault(state: &AppState, p: AuthCredsInput, require_empty: bool) -> AppResult<Response> {
    let username = p.username.trim().to_lowercase();
    if username.len() < 2 || username.len() > 48 {
        return Err(AppError::bad_request("Username must be 2–48 characters"));
    }
    let conn = state.auth_conn()?;
    let existing = user_count(&conn);
    if require_empty && existing > 0 {
        return Err(AppError::bad_request("Use Create new account to register an additional isolated vault"));
    }
    let dup: i64 = conn
        .query_row("SELECT COUNT(*) FROM users WHERE lower(username) = ?1", [&username], |r| r.get(0))
        .unwrap_or(0);
    if dup > 0 {
        return Err(AppError::bad_request("Username already exists"));
    }
    let hash = hash_password(&p.password)?;
    conn.execute(
        "INSERT INTO users(username, password_hash, mfa_enabled) VALUES (?1, ?2, 0)",
        params![username, hash],
    )?;
    let uid = conn.last_insert_rowid();
    let mode = p.kek_mode.as_deref().unwrap_or("managed");
    let is_first = existing == 0;
    let (meta, dek_kr, recovery_key) = match provision_user_vault(
        &conn,
        &state.config.database_path,
        &state.keyring,
        uid,
        is_first,
        mode,
        &p.password,
    ) {
        Ok(res) => res,
        Err(e) => {
            let _ = conn.execute("DELETE FROM users WHERE id = ?1", [uid]);
            return Err(e);
        }
    };
    state.vault_cache.store(uid, dek_kr);
    let token = create_session(&conn, uid, p.device_label.as_deref().unwrap_or("primary"))?;
    let mut res = Json(json!({
        "authenticated": true,
        "username": username,
        "mfa_enabled": false,
        "session_token": token,
        "db_encrypted": meta.db_encrypted,
        "recovery_key": recovery_key,
        "recovery_fingerprint": meta.recovery_fingerprint,
    }))
    .into_response();
    res.headers_mut().insert(
        header::SET_COOKIE,
        build_session_cookie(&token, 14 * 86400, state.is_tls_listener),
    );
    Ok(res)
}

async fn auth_setup(State(state): State<Arc<AppState>>, Json(p): Json<AuthCredsInput>) -> AppResult<Response> {
    create_user_and_vault(&state, p, true).await
}

async fn auth_register(State(state): State<Arc<AppState>>, Json(p): Json<AuthCredsInput>) -> AppResult<Response> {
    create_user_and_vault(&state, p, false).await
}

async fn auth_login(
    State(state): State<Arc<AppState>>,
    Json(p): Json<AuthCredsInput>,
) -> AppResult<Response> {
    let username = p.username.trim().to_lowercase();
    let conn = state.auth_conn()?;
    let (uid, db_user, hash, mfa_enabled): (i64, String, String, i64) = conn
        .query_row(
            "SELECT id, username, password_hash, mfa_enabled FROM users WHERE lower(username) = ?1",
            [&username],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .map_err(|_| AppError::unauthorized("Invalid username or password"))?;
    check_lockout(&conn, uid)?;
    if !verify_password(&p.password, &hash) {
        record_failed_attempt(&conn, uid);
        return Err(AppError::unauthorized("Invalid username or password"));
    }
    clear_failed_attempts(&conn, uid);

    // Unwrap per-user DEK if vault envelope metadata exists.
    let maybe_dek = if let Some(meta) = load_vault_meta(&conn, uid) {
        Some(unwrap_user_dek(&meta, &state.keyring, Some(&p.password))?)
    } else {
        None
    };

    if mfa_enabled != 0 {
        let challenge = create_mfa_challenge(&conn, uid)?;
        if let Some(kr) = maybe_dek {
            state.vault_cache.store_pending(&challenge, kr);
        }
        return Ok(Json(json!({
            "authenticated": false,
            "mfa_required": true,
            "challenge_token": challenge,
        }))
        .into_response());
    }
    if let Some(kr) = maybe_dek {
        state.vault_cache.store(uid, kr);
    }
    let token = create_session(&conn, uid, p.device_label.as_deref().unwrap_or("device"))?;
    Ok(session_json_response(&db_user, false, token, state.is_tls_listener))
}

#[derive(Deserialize)]
struct MfaLoginInput {
    challenge_token: String,
    code: String,
    device_label: Option<String>,
}

async fn auth_login_mfa(
    State(state): State<Arc<AppState>>,
    Json(p): Json<MfaLoginInput>,
) -> AppResult<Response> {
    let conn = state.auth_conn()?;
    let uid = consume_challenge_user(&conn, p.challenge_token.trim())?;
    check_lockout(&conn, uid)?;
    let ok = verify_mfa_or_recovery(&conn, &state.keyring, uid, &p.code)?;
    if !ok {
        record_failed_attempt(&conn, uid);
        return Err(AppError::unauthorized("Invalid authenticator or recovery code"));
    }
    clear_failed_attempts(&conn, uid);
    if let Some(kr) = state.vault_cache.take_pending(p.challenge_token.trim()) {
        state.vault_cache.store(uid, kr);
    }
    delete_challenge(&conn, p.challenge_token.trim());
    let username: String =
        conn.query_row("SELECT username FROM users WHERE id = ?1", [uid], |r| r.get(0))?;
    let token = create_session(&conn, uid, p.device_label.as_deref().unwrap_or("device"))?;
    Ok(session_json_response(&username, true, token, state.is_tls_listener))
}

async fn auth_logout(
    State(state): State<Arc<AppState>>,
    req: Request,
) -> Response {
    if let Some(tok) = extract_session_token(&req) {
        if let Ok(conn) = state.auth_conn() {
            if let Some(u) = validate_session(&conn, &tok) {
                state.vault_cache.evict(u.id);
            }
            revoke_session(&conn, &tok);
        }
    }
    let mut res = Json(json!({ "logged_out": true })).into_response();
    res.headers_mut()
        .insert(header::SET_COOKIE, build_session_cookie("", 0, state.is_tls_listener));
    res
}

async fn auth_screen_lock(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, tok) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    if let Some(t) = tok.as_deref() {
        set_session_locked(&conn, t, true);
    }
    state.vault_cache.evict(user.id);
    Ok(Json(json!({ "screen_locked": true })))
}

#[derive(Deserialize)]
struct ScreenUnlockInput {
    password: String,
}

async fn auth_screen_unlock(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<ScreenUnlockInput>,
) -> AppResult<Json<Value>> {
    let (user, tok) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    let pw_hash: String = conn.query_row(
        "SELECT password_hash FROM users WHERE id = ?1",
        [user.id],
        |r| r.get(0),
    )?;
    check_lockout(&conn, user.id)?;
    if !verify_password(&p.password, &pw_hash) {
        record_failed_attempt(&conn, user.id);
        return Err(AppError::unauthorized("Incorrect password"));
    }
    clear_failed_attempts(&conn, user.id);

    if let Some(meta) = load_vault_meta(&conn, user.id) {
        if meta.kek_mode == "password" {
            let kr = unwrap_user_dek(&meta, &state.keyring, Some(&p.password))?;
            state.vault_cache.store(user.id, kr);
        } else if let Ok(kr) = unwrap_user_dek(&meta, &state.keyring, None) {
            state.vault_cache.store(user.id, kr);
        }
    }

    if let Some(t) = tok.as_deref() {
        set_session_locked(&conn, t, false);
    }
    Ok(Json(json!({ "screen_locked": false, "unlocked": true })))
}

async fn auth_biometric_status(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM biometric_unlock_devices WHERE user_id = ?1",
            [user.id],
            |r| r.get(0),
        )
        .unwrap_or(0);
    let kek_mode = load_vault_meta(&conn, user.id)
        .map(|m| m.kek_mode)
        .unwrap_or_else(|| "managed".into());
    Ok(Json(json!({
        "enabled": count > 0,
        "device_count": count,
        "supported_for_mode": kek_mode == "managed",
        "kek_mode": kek_mode,
    })))
}

#[derive(Deserialize)]
struct BiometricEnrollInput {
    device_label: Option<String>,
}

async fn auth_biometric_enroll(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<BiometricEnrollInput>,
) -> AppResult<Json<Value>> {
    let (user, tok) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    if tok.as_deref().map(|t| is_session_locked(&conn, t)).unwrap_or(false) {
        return Err(AppError::unauthorized("Unlock first before enrolling Touch ID"));
    }
    if let Some(meta) = load_vault_meta(&conn, user.id) {
        if meta.kek_mode != "managed" {
            return Err(AppError::bad_request(
                "Biometric unlock currently supports Standard (managed) mode so Password-derived keys stay offline",
            ));
        }
    }
    let mut raw = [0u8; 32];
    rand::RngCore::fill_bytes(&mut rand::rngs::OsRng, &mut raw);
    let token = hex::encode(raw);
    let token_hash = sha256_hex(&token);
    let label = p.device_label.unwrap_or_else(|| "macOS Touch ID".into());

    // Replace previous enrollment for clean single-token rotation per user.
    conn.execute("DELETE FROM biometric_unlock_devices WHERE user_id = ?1", [user.id])?;
    conn.execute(
        "INSERT INTO biometric_unlock_devices(user_id, device_label, token_hash) VALUES (?1, ?2, ?3)",
        params![user.id, label, token_hash],
    )?;
    let id = conn.last_insert_rowid();
    Ok(Json(json!({
        "device_id": id,
        "unlock_token": token,
    })))
}

async fn auth_biometric_revoke(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    conn.execute("DELETE FROM biometric_unlock_devices WHERE user_id = ?1", [user.id])?;
    Ok(Json(json!({ "enabled": false })))
}

#[derive(Deserialize)]
struct BiometricUnlockInput {
    unlock_token: String,
}

async fn auth_unlock_biometric(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<BiometricUnlockInput>,
) -> AppResult<Json<Value>> {
    let (user, tok) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    check_lockout(&conn, user.id)?;
    let supplied = p.unlock_token.trim();
    if supplied.len() < 32 {
        record_failed_attempt(&conn, user.id);
        return Err(AppError::unauthorized("Invalid biometric token"));
    }
    let supplied_hash = sha256_hex(supplied);
    let row: Option<(i64, String)> = conn
        .query_row(
            "SELECT id, token_hash FROM biometric_unlock_devices WHERE user_id = ?1 AND token_hash = ?2",
            params![user.id, supplied_hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let Some((dev_id, stored_hash)) = row else {
        record_failed_attempt(&conn, user.id);
        return Err(AppError::unauthorized("Biometric unlock token not recognized"));
    };
    if !constant_time_eq(&supplied_hash, &stored_hash) {
        record_failed_attempt(&conn, user.id);
        return Err(AppError::unauthorized("Biometric unlock failed"));
    }
    clear_failed_attempts(&conn, user.id);
    let _ = conn.execute(
        "UPDATE biometric_unlock_devices SET last_used_at = CURRENT_TIMESTAMP WHERE id = ?1",
        [dev_id],
    );
    if let Some(meta) = load_vault_meta(&conn, user.id) {
        if meta.kek_mode == "managed" {
            if let Ok(kr) = unwrap_user_dek(&meta, &state.keyring, None) {
                state.vault_cache.store(user.id, kr);
            }
        } else {
            return Err(AppError::unauthorized("Password required in this mode"));
        }
    }
    if let Some(t) = tok.as_deref() {
        set_session_locked(&conn, t, false);
    }
    Ok(Json(json!({ "screen_locked": false, "unlocked": true })))
}

async fn auth_mfa_enroll(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let secret = generate_totp_secret();
    let aad = format!("users:mfa_pending_secret:{}", user.id);
    let enc = state
        .keyring
        .encrypt(&secret, &aad)
        .map_err(AppError::internal)?;
    let conn = state.auth_conn()?;
    conn.execute(
        "UPDATE users SET mfa_pending_secret_enc = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![enc, user.id],
    )?;
    let uri = build_otpauth_uri(&user.username, &secret);
    let qr_svg = render_qr_svg(&uri)?;
    Ok(Json(json!({
        "secret": secret,
        "otpauth_uri": uri,
        "qr_svg": qr_svg,
    })))
}

#[derive(Deserialize)]
struct CodeInput {
    code: String,
}

async fn auth_mfa_confirm(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<CodeInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    let pending_enc: String = conn
        .query_row(
            "SELECT mfa_pending_secret_enc FROM users WHERE id = ?1",
            [user.id],
            |r| r.get(0),
        )
        .map_err(|_| AppError::bad_request("Start MFA enrollment first"))?;
    let secret = state
        .keyring
        .decrypt(&pending_enc, &format!("users:mfa_pending_secret:{}", user.id))
        .map_err(|_| AppError::internal("Failed decrypting pending MFA secret"))?;
    if !verify_totp_code(&secret, &p.code, chrono::Utc::now().timestamp()) {
        return Err(AppError::bad_request("Code does not match. Check your authenticator clock and retry."));
    }
    let final_enc = state
        .keyring
        .encrypt(&secret, &format!("users:mfa_secret:{}", user.id))
        .map_err(AppError::internal)?;
    conn.execute(
        "UPDATE users SET mfa_enabled = 1, mfa_secret_enc = ?1, mfa_pending_secret_enc = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![final_enc, user.id],
    )?;
    let recovery_codes = replace_recovery_codes(&conn, user.id)?;
    Ok(Json(json!({
        "mfa_enabled": true,
        "recovery_codes": recovery_codes,
    })))
}

#[derive(Deserialize)]
struct DisableMfaInput {
    password: String,
    code: String,
}

async fn auth_mfa_disable(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<DisableMfaInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    let hash: String =
        conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [user.id], |r| r.get(0))?;
    if !verify_password(&p.password, &hash) {
        return Err(AppError::unauthorized("Current password is incorrect"));
    }
    if !verify_mfa_or_recovery(&conn, &state.keyring, user.id, &p.code)? {
        return Err(AppError::unauthorized("Invalid authenticator or recovery code"));
    }
    conn.execute(
        "UPDATE users SET mfa_enabled = 0, mfa_secret_enc = NULL, mfa_pending_secret_enc = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        [user.id],
    )?;
    conn.execute("DELETE FROM mfa_recovery_codes WHERE user_id = ?1", [user.id])?;
    Ok(Json(json!({ "mfa_enabled": false })))
}

#[derive(Deserialize)]
struct ChangePasswordInput {
    current_password: String,
    new_password: String,
}

async fn auth_change_password(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<ChangePasswordInput>,
) -> AppResult<Json<Value>> {
    let (user, current_tok) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    let hash: String =
        conn.query_row("SELECT password_hash FROM users WHERE id = ?1", [user.id], |r| r.get(0))?;
    if !verify_password(&p.current_password, &hash) {
        return Err(AppError::unauthorized("Current password is incorrect"));
    }
    let new_hash = hash_password(&p.new_password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![new_hash, user.id],
    )?;
    // If vault uses password-derived KEK, transparently re-wrap the DEK under the new password!
    if let Some(meta) = load_vault_meta(&conn, user.id) {
        if meta.kek_mode == "password" {
            if let Some(unlocked) = state.vault_cache.get(user.id, meta.auto_lock_minutes) {
                let _ = rotate_user_kek(&conn, &meta, &unlocked, &state.keyring, "password", Some(&p.new_password));
            }
        }
    }
    revoke_other_sessions(&conn, user.id, current_tok.as_deref());
    Ok(Json(json!({ "password_updated": true })))
}

async fn auth_sessions(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Vec<Value>>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let conn = state.auth_conn()?;
    Ok(Json(list_user_sessions(&conn, user.id)?))
}

async fn auth_revoke_session(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Path(prefix): Path<String>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    if prefix.len() < 8 {
        return Err(AppError::bad_request("Invalid session id"));
    }
    let conn = state.auth_conn()?;
    let pattern = format!("{prefix}%");
    conn.execute(
        "DELETE FROM auth_sessions WHERE user_id = ?1 AND token_hash LIKE ?2",
        params![user.id, pattern],
    )?;
    Ok(Json(json!({ "revoked": prefix })))
}

/* ================= Per-User SQLCipher Vault Management ================= */

async fn vault_status(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let Some(meta) = load_vault_meta(&auth_conn, user.id) else {
        let sz = std::fs::metadata(&state.config.database_path).map(|m| m.len()).unwrap_or(0);
        return Ok(Json(json!({
            "vault_file": state.config.database_path.file_name().and_then(|n| n.to_str()).unwrap_or("finance-os.sqlite"),
            "kek_mode": "managed",
            "dek_fingerprint": state.keyring.key_fingerprint,
            "unlocked": true,
            "auto_lock_minutes": 0,
            "vault_bytes": sz,
        })));
    };
    let unlocked = meta.kek_mode == "managed" || state.vault_cache.get(user.id, meta.auto_lock_minutes).is_some();
    let sz = std::fs::metadata(&meta.vault_path).map(|m| m.len()).unwrap_or(0);
    let auth_has_fin = has_existing_financial_data(&state.config.database_path);
    Ok(Json(json!({
        "vault_file": meta.vault_path.file_name().and_then(|n| n.to_str()).unwrap_or("vault.sqlite"),
        "kek_mode": meta.kek_mode,
        "dek_fingerprint": meta.dek_fingerprint,
        "unlocked": unlocked,
        "auto_lock_minutes": meta.auto_lock_minutes,
        "vault_bytes": sz,
        "db_encrypted": meta.db_encrypted,
        "has_recovery_key": !meta.recovery_wrapped_dek.is_empty(),
        "recovery_fingerprint": meta.recovery_fingerprint,
        "recovery_created_at": meta.recovery_created_at,
        "auth_db_has_financial_data": auth_has_fin,
    })))
}

#[derive(Deserialize)]
struct VaultUnlockInput {
    password: Option<String>,
}

async fn vault_unlock(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<VaultUnlockInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let meta = load_vault_meta(&auth_conn, user.id)
        .ok_or_else(|| AppError::bad_request("Vault metadata not found"))?;
    let kr = unwrap_user_dek(&meta, &state.keyring, p.password.as_deref())?;
    state.vault_cache.store(user.id, kr);
    Ok(Json(json!({ "unlocked": true, "kek_mode": meta.kek_mode })))
}

async fn vault_lock(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    if let Some(meta) = load_vault_meta(&auth_conn, user.id) {
        if meta.kek_mode == "managed" {
            return Err(AppError::bad_request(
                "Vault locking requires Password mode. Switch key mode to lock your vault.",
            ));
        }
    }
    state.vault_cache.evict(user.id);
    Ok(Json(json!({ "locked": true })))
}

#[derive(Deserialize)]
struct RotateKekInput {
    new_mode: String,
    new_password: Option<String>,
}

async fn vault_rotate_kek(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<RotateKekInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let meta = load_vault_meta(&auth_conn, user.id)
        .ok_or_else(|| AppError::bad_request("Vault metadata not found"))?;
    let unlocked = state
        .vault_cache
        .get(user.id, meta.auto_lock_minutes)
        .or_else(|| {
            if meta.kek_mode == "managed" {
                unwrap_user_dek(&meta, &state.keyring, None).ok()
            } else {
                None
            }
        })
        .ok_or_else(|| AppError::unauthorized("Unlock your vault before rotating its key"))?;
    let mode = rotate_user_kek(
        &auth_conn,
        &meta,
        &unlocked,
        &state.keyring,
        &p.new_mode,
        p.new_password.as_deref(),
    )?;
    state.vault_cache.store(user.id, unlocked);
    Ok(Json(json!({ "rotated": true, "kek_mode": mode, "dek_fingerprint": meta.dek_fingerprint })))
}

#[derive(Deserialize)]
struct ResetWithRecoveryInput {
    username: String,
    recovery_key: String,
    new_password: String,
    device_label: Option<String>,
}

async fn auth_reset_with_recovery(
    State(state): State<Arc<AppState>>,
    Json(p): Json<ResetWithRecoveryInput>,
) -> AppResult<Response> {
    let username = p.username.trim().to_lowercase();
    if p.new_password.len() < 8 {
        return Err(AppError::bad_request("New password must be at least 8 characters"));
    }
    let conn = state.auth_conn()?;
    let (uid, db_user, mfa_enabled): (i64, String, i64) = conn
        .query_row(
            "SELECT id, username, mfa_enabled FROM users WHERE lower(username) = ?1",
            [&username],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|_| AppError::unauthorized("Invalid username or recovery key"))?;
    check_lockout(&conn, uid)?;
    let meta = load_vault_meta(&conn, uid)
        .ok_or_else(|| AppError::bad_request("No offline recovery key is configured for this account"))?;
    let unlocked_dek = match unwrap_dek_with_recovery(&meta, &p.recovery_key) {
        Ok(kr) => kr,
        Err(_) => {
            record_failed_attempt(&conn, uid);
            return Err(AppError::unauthorized("Invalid username or recovery key"));
        }
    };
    clear_failed_attempts(&conn, uid);

    let new_hash = hash_password(&p.new_password)?;
    conn.execute(
        "UPDATE users SET password_hash = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![new_hash, uid],
    )?;
    if meta.kek_mode == "password" {
        rotate_user_kek(
            &conn,
            &meta,
            &unlocked_dek,
            &state.keyring,
            "password",
            Some(&p.new_password),
        )?;
    }
    revoke_other_sessions(&conn, uid, None);
    state.vault_cache.store(uid, unlocked_dek);
    let token = create_session(&conn, uid, p.device_label.as_deref().unwrap_or("recovery"))?;
    Ok(session_json_response(&db_user, mfa_enabled != 0, token, state.is_tls_listener))
}

#[derive(Deserialize)]
struct EncryptDbInput {
    new_mode: Option<String>,
    password: Option<String>,
}

async fn vault_encrypt_db(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<EncryptDbInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let meta = load_vault_meta(&auth_conn, user.id)
        .ok_or_else(|| AppError::bad_request("Vault metadata not found"))?;
    let unlocked = state
        .vault_cache
        .get(user.id, meta.auto_lock_minutes)
        .or_else(|| {
            if meta.kek_mode == "managed" {
                unwrap_user_dek(&meta, &state.keyring, None).ok()
            } else {
                None
            }
        })
        .ok_or_else(|| AppError::unauthorized("Unlock your vault before encrypting the database"))?;

    let target_mode = p.new_mode.as_deref().unwrap_or(&meta.kek_mode);
    // Verify current password when switching to/confirming password mode
    if target_mode == "password" {
        let pw = p.password.as_deref().unwrap_or("");
        let hash: String = auth_conn
            .query_row("SELECT password_hash FROM users WHERE id = ?1", [user.id], |r| r.get(0))?;
        if !verify_password(pw, &hash) {
            return Err(AppError::unauthorized("Current password is incorrect"));
        }
    }

    let (report, dek_out) = migrate_vault_to_sqlcipher(
        &auth_conn,
        &state.config.database_path,
        &meta,
        &unlocked,
        &state.keyring,
        Some(target_mode),
        p.password.as_deref(),
    )?;
    state.vault_cache.store(user.id, dek_out);
    Ok(Json(json!({
        "db_encrypted": true,
        "vault_file": report.vault_path.file_name().and_then(|n| n.to_str()).unwrap_or("vault.sqlite"),
        "kek_mode": report.kek_mode,
        "dek_fingerprint": report.dek_fingerprint,
        "recovery_key": report.recovery_key,
        "recovery_fingerprint": report.recovery_fingerprint,
        "backup_file": report.backup_path.and_then(|b| b.file_name().and_then(|n| n.to_str()).map(|s| s.to_string())),
        "counts": {
            "accounts": report.accounts,
            "transactions": report.transactions,
            "categories": report.categories,
            "portfolio_positions": report.portfolio_positions,
        }
    })))
}

async fn vault_rotate_recovery_key(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let meta = load_vault_meta(&auth_conn, user.id)
        .ok_or_else(|| AppError::bad_request("Vault metadata not found"))?;
    let unlocked = state
        .vault_cache
        .get(user.id, meta.auto_lock_minutes)
        .or_else(|| {
            if meta.kek_mode == "managed" {
                unwrap_user_dek(&meta, &state.keyring, None).ok()
            } else {
                None
            }
        })
        .ok_or_else(|| AppError::unauthorized("Unlock your vault before rotating your recovery key"))?;
    let (rk, fp) = rotate_recovery_key(&auth_conn, &meta, &unlocked)?;
    Ok(Json(json!({
        "recovery_key": rk,
        "recovery_fingerprint": fp,
    })))
}

#[derive(Deserialize)]
struct VerifyRecoveryInput {
    recovery_key: String,
}

async fn vault_verify_recovery_key(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<VerifyRecoveryInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let auth_conn = state.auth_conn()?;
    let meta = load_vault_meta(&auth_conn, user.id)
        .ok_or_else(|| AppError::bad_request("Vault metadata not found"))?;
    let valid = verify_recovery_key(&meta, &p.recovery_key);
    Ok(Json(json!({
        "valid": valid,
        "recovery_fingerprint": meta.recovery_fingerprint,
    })))
}

#[derive(Deserialize)]
struct VaultSettingsInput {
    auto_lock_minutes: i64,
}

async fn vault_update_settings(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<VaultSettingsInput>,
) -> AppResult<Json<Value>> {
    let (user, _) = current_authenticated_user(&state, &headers)?;
    let mins = p.auto_lock_minutes.clamp(0, 1440);
    let auth_conn = state.auth_conn()?;
    auth_conn.execute(
        "UPDATE user_vaults SET auto_lock_minutes = ?1, updated_at = CURRENT_TIMESTAMP WHERE user_id = ?2",
        params![mins, user.id],
    )?;
    Ok(Json(json!({ "auto_lock_minutes": mins })))
}

async fn serve_static(State(state): State<Arc<AppState>>, req: Request) -> Response {
    let raw_path = req.uri().path().trim_start_matches('/');
    if raw_path == "favicon.ico" {
        return StatusCode::NO_CONTENT.into_response();
    }
    let rel = if raw_path.is_empty() { "index.html" } else { raw_path };
    // Strict path traversal guard
    let base = match std::fs::canonicalize(&state.config.frontend_dist) {
        Ok(p) => p,
        Err(_) => return (StatusCode::NOT_FOUND, "Frontend dist not found").into_response(),
    };
    let candidate: PathBuf = base.join(rel);
    let target = match std::fs::canonicalize(&candidate) {
        Ok(p) if p.starts_with(&base) && p.is_file() => p,
        _ => match std::fs::canonicalize(base.join("index.html")) {
            Ok(p) => p,
            Err(_) => return (StatusCode::NOT_FOUND, "Not found").into_response(),
        },
    };

    if target.file_name().and_then(|n| n.to_str()) == Some("index.html") {
        if let Ok(conn) = state.conn() {
            let ua = req
                .headers()
                .get(header::USER_AGENT)
                .and_then(|v| v.to_str().ok())
                .unwrap_or("")
                .chars()
                .take(180)
                .collect::<String>();
            let _ = conn.execute(
                "INSERT INTO page_access_log(visited_at, path, client_ip, user_agent) VALUES (?1, ?2, 'local', ?3)",
                params![chrono::Utc::now().to_rfc3339(), req.uri().path(), ua],
            );
        }
    }

    match std::fs::read(&target) {
        Ok(bytes) => {
            let mime = mime_guess::from_path(&target).first_or_octet_stream();
            Response::builder()
                .status(StatusCode::OK)
                .header(header::CONTENT_TYPE, mime.as_ref())
                .header(header::CACHE_CONTROL, "no-store")
                .body(Body::from(bytes))
                .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
        }
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/* ================= Handlers ================= */

async fn health(State(state): State<Arc<AppState>>) -> Json<Value> {
    Json(json!({
        "status": "ok",
        "engine": "rust-axum",
        "encryption": "aes-256-gcm+argon2id",
        "key_fingerprint": state.keyring.key_fingerprint,
        "auth_enabled": state.config.api_token.is_some(),
        "version": env!("CARGO_PKG_VERSION"),
    }))
}

async fn security_status(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let enc_creds: i64 = conn.query_row(
        "SELECT COUNT(*) FROM integration_credentials WHERE private_key_pem LIKE 'enc:v1:%' OR secret_key LIKE 'enc:v1:%' OR application_id LIKE 'enc:v1:%'",
        [],
        |r| r.get(0),
    )?;
    let active_kr = state.active_keyring();
    Ok(Json(json!({
        "cipher": "AES-256-GCM (AAD-bound)",
        "backup_kdf": "X25519 + HKDF-SHA256 (v2) / Argon2id (v1)",
        "key_source": active_kr.key_source,
        "key_fingerprint": active_kr.key_fingerprint,
        "encrypted_credential_rows": enc_creds,
        "api_token_lock": state.config.api_token.is_some(),
        "bind_host": state.config.bind_host,
        "special_rules_enabled": false,
    })))
}

/// Returns the billing cycle label (`YYYY-MM`) that contains `date` for `month_start_day` (1..=28).
/// Example: `(2026-12-29, 25)` -> `"2027-01"` (covers `2026-12-25..=2027-01-24`).
pub fn cycle_month_for_date(date: chrono::NaiveDate, month_start_day: u32) -> String {
    use chrono::Datelike;
    let day = month_start_day.clamp(1, 28);
    let (mut y, mut m) = (date.year(), date.month());
    if day > 1 && date.day() >= day {
        m += 1;
        if m > 12 {
            m = 1;
            y += 1;
        }
    }
    format!("{y:04}-{m:02}")
}

/// Computes the inclusive `[date_from, date_to]` ISO window for a `YYYY-MM` label and billing `month_start_day` (1..=28).
/// Example: `("2026-12", 25)` -> `("2026-11-25", "2026-12-24")`; `("2026-12", 1)` -> `("2026-12-01", "2026-12-31")`.
pub fn resolve_cycle_dates(month: &str, month_start_day: u32) -> AppResult<(String, String)> {
    let day = month_start_day.clamp(1, 28);
    let parts: Vec<&str> = month.trim().split('-').collect();
    if parts.len() != 2 {
        return Err(AppError::bad_request("month must be formatted as YYYY-MM"));
    }
    let year: i32 = parts[0]
        .parse()
        .map_err(|_| AppError::bad_request("Invalid year in month"))?;
    let m: u32 = parts[1]
        .parse()
        .map_err(|_| AppError::bad_request("Invalid month number"))?;
    if !(1..=12).contains(&m) {
        return Err(AppError::bad_request("Month must be between 01 and 12"));
    }
    if day == 1 {
        let start = chrono::NaiveDate::from_ymd_opt(year, m, 1)
            .ok_or_else(|| AppError::bad_request("Invalid start date"))?;
        let (next_y, next_m) = if m == 12 { (year + 1, 1) } else { (year, m + 1) };
        let next_start = chrono::NaiveDate::from_ymd_opt(next_y, next_m, 1)
            .ok_or_else(|| AppError::bad_request("Invalid end date"))?;
        let end = next_start
            .pred_opt()
            .ok_or_else(|| AppError::bad_request("Invalid end date"))?;
        return Ok((start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string()));
    }
    let (prev_y, prev_m) = if m == 1 { (year - 1, 12) } else { (year, m - 1) };
    let start = chrono::NaiveDate::from_ymd_opt(prev_y, prev_m, day)
        .ok_or_else(|| AppError::bad_request("Invalid cycle start date"))?;
    let end = chrono::NaiveDate::from_ymd_opt(year, m, day)
        .and_then(|d| d.pred_opt())
        .ok_or_else(|| AppError::bad_request("Invalid cycle end date"))?;
    Ok((start.format("%Y-%m-%d").to_string(), end.format("%Y-%m-%d").to_string()))
}

fn resolve_query_period(
    conn: &Connection,
    q: &HashMap<String, String>,
) -> AppResult<(String, String, String, String, u32)> {
    let start_day: u32 = conn
        .query_row("SELECT month_start_day FROM user_settings WHERE id = 1", [], |r| r.get::<_, i64>(0))
        .unwrap_or(1)
        .clamp(1, 28) as u32;
    let q_from = q.get("date_from").map(|s| s.trim()).filter(|s| !s.is_empty());
    let q_to = q.get("date_to").map(|s| s.trim()).filter(|s| !s.is_empty());
    if q_from.is_some() || q_to.is_some() {
        let df = q_from.unwrap_or("0000-01-01");
        let dt = q_to.unwrap_or("9999-12-31");
        if q_from.is_some() && chrono::NaiveDate::parse_from_str(df, "%Y-%m-%d").is_err() {
            return Err(AppError::bad_request("date_from must be YYYY-MM-DD"));
        }
        if q_to.is_some() && chrono::NaiveDate::parse_from_str(dt, "%Y-%m-%d").is_err() {
            return Err(AppError::bad_request("date_to must be YYYY-MM-DD"));
        }
        if df > dt {
            return Err(AppError::bad_request("date_from must be on or before date_to"));
        }
        let label = format!("{df}..{dt}");
        return Ok(("custom".into(), label, df.to_string(), dt.to_string(), start_day));
    }
    let month = q
        .get("month")
        .filter(|s| !s.trim().is_empty())
        .cloned()
        .unwrap_or_else(|| cycle_month_for_date(chrono::Local::now().date_naive(), start_day));
    if month == "all" {
        return Ok(("all".into(), "all".into(), "0000-01-01".into(), "9999-12-31".into(), start_day));
    }
    let (df, dt) = resolve_cycle_dates(&month, start_day)?;
    Ok(("cycle".into(), month, df, dt, start_day))
}

async fn get_dashboard(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let (mode, month, date_from, date_to, month_start_day) = resolve_query_period(&conn, &q)?;
    let account_id = q.get("account_id").filter(|s| !s.is_empty() && *s != "all").cloned();

    let mut stmt = conn.prepare(
        "SELECT id, amount, category_id, event_id, is_recurring, is_transfer, refund_of_transaction_id, booked_at, account_id
         FROM transactions
         WHERE deleted_at IS NULL AND booked_at >= ?1 AND booked_at <= ?2 AND (?3 IS NULL OR account_id = ?3)",
    )?;
    let tx_rows: Vec<(i64, f64, String, Option<i64>, bool, bool, Option<i64>, String, String)> = stmt
        .query_map(params![date_from, date_to, account_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "other".into()),
                r.get(3)?,
                r.get::<_, i64>(4)? != 0,
                r.get::<_, i64>(5)? != 0,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })?
        .collect::<Result<_, _>>()?;

    let mut income = 0.0;
    let mut refunds = 0.0;
    let mut regular_spend = 0.0;
    let mut fixed_floor = 0.0;
    let mut trip_spend = 0.0;
    let mut trip_count = 0usize;
    let mut uncat_count = 0usize;
    let mut cat_totals: HashMap<String, f64> = HashMap::new();
    let mut daily_map: HashMap<String, f64> = HashMap::new();

    // Load splits lookup (including is_loan so lent portions are excluded from personal spending)
    let mut sstmt = conn.prepare("SELECT transaction_id, category_id, event_id, amount, coalesce(is_loan, 0) FROM transaction_splits")?;
    let mut splits_map: HashMap<i64, Vec<(String, Option<i64>, f64, bool)>> = HashMap::new();
    for s in sstmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, f64>(3)?,
            r.get::<_, i64>(4)? != 0,
        ))
    })? {
        let (tid, cid, eid, amt, is_loan) = s?;
        splits_map.entry(tid).or_default().push((cid, eid, amt, is_loan));
    }

    // Load incoming transactions linked as loan repayments (excluded from personal income)
    let mut repaid_tx_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    if let Ok(mut rstmt) = conn.prepare(
        "SELECT DISTINCT repaid_transaction_id FROM receivables WHERE status = 'repaid' AND repaid_transaction_id IS NOT NULL",
    ) {
        if let Ok(iter) = rstmt.query_map([], |r| r.get::<_, i64>(0)) {
            for rid in iter.flatten() {
                repaid_tx_ids.insert(rid);
            }
        }
    }

    for (id, amt, cat, ev, rec, transfer, refund_of, date, _acct) in &tx_rows {
        if *transfer {
            continue;
        }
        if *amt > 0.0 && repaid_tx_ids.contains(id) {
            continue;
        }
        if *cat == "other" {
            uncat_count += 1;
        }
        if let Some(splits) = splits_map.get(id) {
            for (sc, se, sa, is_loan) in splits {
                if *is_loan && *sa < 0.0 {
                    // Lent portion is a receivable — never counted as personal spend or budget use.
                    continue;
                }
                if se.is_some() && *sa < 0.0 {
                    trip_spend += -sa;
                    trip_count += 1;
                } else if *sa < 0.0 {
                    regular_spend += -sa;
                    if *rec {
                        fixed_floor += -sa;
                    }
                    *cat_totals.entry(sc.clone()).or_insert(0.0) += -sa;
                    *daily_map.entry(date.clone()).or_insert(0.0) += *sa;
                } else {
                    income += *sa;
                    *daily_map.entry(date.clone()).or_insert(0.0) += *sa;
                }
            }
            continue;
        }

        if refund_of.is_some() && *amt > 0.0 {
            refunds += *amt;
            *cat_totals.entry(cat.clone()).or_insert(0.0) -= *amt;
            *daily_map.entry(date.clone()).or_insert(0.0) += *amt;
            continue;
        }
        if *amt > 0.0 {
            income += *amt;
            *daily_map.entry(date.clone()).or_insert(0.0) += *amt;
        } else if ev.is_some() {
            trip_spend += -amt;
            trip_count += 1;
        } else {
            regular_spend += -amt;
            if *rec {
                fixed_floor += -amt;
            }
            *cat_totals.entry(cat.clone()).or_insert(0.0) += -amt;
            *daily_map.entry(date.clone()).or_insert(0.0) += *amt;
        }
    }

    // Compute previous billing cycle spend per category for budget defaults / suggestions
    let mut prev_cat_totals: HashMap<String, f64> = HashMap::new();
    let prev_bounds: Option<(String, String)> = if mode == "cycle" && month.len() == 7 {
        let parts: Vec<&str> = month.split('-').collect();
        if let (Some(ys), Some(ms)) = (parts.first(), parts.get(1)) {
            if let (Ok(y), Ok(m)) = (ys.parse::<i32>(), ms.parse::<u32>()) {
                let (py, pm) = if m == 1 { (y - 1, 12) } else { (y, m - 1) };
                resolve_cycle_dates(&format!("{py:04}-{pm:02}"), month_start_day).ok()
            } else {
                None
            }
        } else {
            None
        }
    } else if let (Ok(d1), Ok(d2)) = (
        chrono::NaiveDate::parse_from_str(&date_from, "%Y-%m-%d"),
        chrono::NaiveDate::parse_from_str(&date_to, "%Y-%m-%d"),
    ) {
        let span = (d2 - d1).num_days().max(0) + 1;
        let pd2 = d1.pred_opt();
        let pd1 = pd2.and_then(|end| end.checked_sub_signed(chrono::Duration::days(span - 1)));
        match (pd1, pd2) {
            (Some(a), Some(b)) => Some((a.format("%Y-%m-%d").to_string(), b.format("%Y-%m-%d").to_string())),
            _ => None,
        }
    } else {
        None
    };
    if let Some((pf, pt)) = prev_bounds {
        if let Ok(mut pstmt) = conn.prepare(
            "SELECT id, amount, category_id, event_id, is_transfer, refund_of_transaction_id
             FROM transactions
             WHERE deleted_at IS NULL AND booked_at >= ?1 AND booked_at <= ?2 AND (?3 IS NULL OR account_id = ?3)",
        ) {
            if let Ok(iter) = pstmt.query_map(params![pf, pt, account_id], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, f64>(1)?,
                    r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "other".into()),
                    r.get::<_, Option<i64>>(3)?,
                    r.get::<_, i64>(4)? != 0,
                    r.get::<_, Option<i64>>(5)?,
                ))
            }) {
                for row in iter.flatten() {
                    let (pid, pamt, pcat, pevid, ptrans, prefund) = row;
                    if ptrans || pevid.is_some() {
                        continue;
                    }
                    if let Some(splits) = splits_map.get(&pid) {
                        for (sc, se, sa, is_loan) in splits {
                            if se.is_some() || (*is_loan && *sa < 0.0) {
                                continue;
                            }
                            if *sa < 0.0 {
                                *prev_cat_totals.entry(sc.clone()).or_insert(0.0) += -sa;
                            }
                        }
                        continue;
                    }
                    if prefund.is_some() && pamt > 0.0 {
                        *prev_cat_totals.entry(pcat).or_insert(0.0) -= pamt;
                        continue;
                    }
                    if pamt < 0.0 {
                        *prev_cat_totals.entry(pcat).or_insert(0.0) += -pamt;
                    }
                }
            }
        }
    }

    let mut cstmt = conn.prepare(
        "SELECT id, name, color, monthly_budget, is_system FROM categories WHERE is_active = 1 ORDER BY sort_order, name",
    )?;
    let categories: Vec<Value> = cstmt
        .query_map([], |r| {
            let id: String = r.get(0)?;
            let spent = (*cat_totals.get(&id).unwrap_or(&0.0)).max(0.0);
            let last_month_spent = (*prev_cat_totals.get(&id).unwrap_or(&0.0)).max(0.0);
            Ok(json!({
                "id": id,
                "name": r.get::<_, String>(1)?,
                "color": r.get::<_, String>(2)?,
                "monthly_budget": r.get::<_, f64>(3)?,
                "is_system": r.get::<_, i64>(4)? != 0,
                "spent": spent,
                "last_month_spent": (last_month_spent * 100.0).round() / 100.0,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let total_budget_cap: f64 = categories
        .iter()
        .filter(|c| !c["is_system"].as_bool().unwrap_or(false))
        .map(|c| c["monthly_budget"].as_f64().unwrap_or(0.0))
        .sum();

    let mut daily_dates: Vec<String> = daily_map.keys().cloned().collect();
    daily_dates.sort();
    let mut running = 0.0;
    let daily_series: Vec<Value> = daily_dates
        .into_iter()
        .map(|d| {
            let delta = *daily_map.get(&d).unwrap_or(&0.0);
            running += delta;
            json!({ "date": d, "delta": delta, "cumulative": running })
        })
        .collect();

    let mut astmt = conn.prepare("SELECT id, name, currency, provider FROM accounts WHERE is_active = 1 AND account_type != 'broker_cash' ORDER BY name")?;
    let accounts: Vec<Value> = astmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "currency": r.get::<_, String>(2)?,
                "provider": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let wm = wealth_dashboard(&conn)?;
    let net_cash_flow = (income + refunds) - regular_spend;

    // Load ALL manually flagged recurring items across all periods so Plan -> Recurring floor
    // never drops items marked in another month or hidden by Activity search filters.
    let mut rstmt_all = conn.prepare(
        "SELECT t.id, t.booked_at, t.merchant_name, t.note, t.amount, t.currency,
                coalesce(a.name, t.account_id), t.account_id
         FROM transactions t
         LEFT JOIN accounts a ON a.id = t.account_id
         WHERE t.deleted_at IS NULL AND t.is_recurring = 1 AND t.is_transfer = 0
           AND (?1 IS NULL OR t.account_id = ?1)
         ORDER BY t.booked_at DESC, t.id DESC",
    )?;
    let mut recurring_items: Vec<Value> = Vec::new();
    let mut seen_rec_keys: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut recurring_floor_all = 0.0_f64;
    for r in rstmt_all.query_map(params![account_id], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
        ))
    })? {
        let (tid, booked_at, merchant, note_opt, amt, cur, acct_name, acct_id) = r?;
        let in_period = booked_at >= date_from && booked_at <= date_to;
        let display_label = note_opt
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(&merchant);
        let key = display_label.trim().to_lowercase();
        if amt < 0.0 && seen_rec_keys.insert(key) {
            recurring_floor_all += -amt;
        }
        recurring_items.push(json!({
            "id": tid,
            "booked_at": booked_at,
            "merchant_name": merchant,
            "note": note_opt,
            "amount": amt,
            "currency": cur,
            "account_name": acct_name,
            "account_id": acct_id,
            "in_period": in_period,
        }));
    }

    Ok(Json(json!({
        "month": month,
        "period": {
            "mode": mode,
            "month": month,
            "date_from": if date_from == "0000-01-01" { "" } else { date_from.as_str() },
            "date_to": if date_to == "9999-12-31" { "" } else { date_to.as_str() },
            "month_start_day": month_start_day,
        },
        "base_currency": wm.base_currency,
        "summary": {
            "transaction_count": tx_rows.len(),
            "income": income,
            "refunds": refunds,
            "regular_spend": regular_spend,
            "fixed_floor": fixed_floor,
            "recurring_floor_all": (recurring_floor_all * 100.0).round() / 100.0,
            "flexible_spend": (regular_spend - fixed_floor).max(0.0),
            "trip_spend": trip_spend,
            "trip_count": trip_count,
            "net_cash_flow": net_cash_flow,
            "monthly_budget_cap": total_budget_cap,
            "uncategorized_count": uncat_count,
            "net_worth": wm.net_worth,
            "gross_assets": wm.gross_assets,
            "liabilities": wm.liability_total,
        },
        "recurring_items": recurring_items,
        "categories": categories,
        "daily_cashflow": daily_series,
        "accounts": accounts,
    })))
}

/* ================= Multi-Chart Analytics ================= */

async fn get_analytics(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    use chrono::Datelike;

    let conn = state.conn()?;
    let range = q.get("range").map(|s| s.as_str()).unwrap_or("period");
    let include_trips = q.get("include_trips").map(|s| s == "1" || s == "true").unwrap_or(false);
    let account_id = q.get("account_id").filter(|s| !s.is_empty() && *s != "all").cloned();
    let base_currency: String = conn
        .query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into());

    let today = chrono::Local::now().date_naive();
    let mut single_cycle_label: Option<String> = None;
    let (date_from, date_to, month_keys): (String, String, Vec<String>) = match range {
        "period" => {
            let (mode, label, df, dt, _start_day) = resolve_query_period(&conn, &q)?;
            if mode == "cycle" {
                single_cycle_label = Some(label.clone());
                (df, dt, vec![label])
            } else {
                let start_ym = if df.len() >= 7 { df[..7].to_string() } else { today.format("%Y-%m").to_string() };
                let end_ym = if dt.len() >= 7 { dt[..7].to_string() } else { today.format("%Y-%m").to_string() };
                let sp: Vec<&str> = start_ym.split('-').collect();
                let ep: Vec<&str> = end_ym.split('-').collect();
                let mut y: i32 = sp.first().and_then(|s| s.parse().ok()).unwrap_or(today.year());
                let mut m: i32 = sp.get(1).and_then(|s| s.parse().ok()).unwrap_or(today.month() as i32);
                let end_y: i32 = ep.first().and_then(|s| s.parse().ok()).unwrap_or(today.year());
                let end_m: i32 = ep.get(1).and_then(|s| s.parse().ok()).unwrap_or(today.month() as i32);
                let mut keys = Vec::new();
                for _ in 0..120 {
                    keys.push(format!("{y:04}-{m:02}"));
                    if (y, m) >= (end_y, end_m) { break; }
                    m += 1;
                    if m > 12 { m = 1; y += 1; }
                }
                if keys.is_empty() { keys.push(start_ym); }
                (df, dt, keys)
            }
        }
        "12m" => {
            let mut keys = Vec::with_capacity(12);
            let mut y = today.year();
            let mut m = today.month() as i32 - 11;
            while m <= 0 {
                m += 12;
                y -= 1;
            }
            for _ in 0..12 {
                keys.push(format!("{y:04}-{m:02}"));
                m += 1;
                if m > 12 { m = 1; y += 1; }
            }
            let from = format!("{}-01", keys[0]);
            (from, today.format("%Y-%m-%d").to_string(), keys)
        }
        "ytd" => {
            let y = today.year();
            let keys: Vec<String> = (1..=today.month()).map(|m| format!("{y:04}-{m:02}")).collect();
            (format!("{y:04}-01-01"), today.format("%Y-%m-%d").to_string(), keys)
        }
        "all" => {
            let min_date: Option<String> = conn
                .query_row("SELECT MIN(booked_at) FROM transactions WHERE deleted_at IS NULL AND is_transfer = 0", [], |r| r.get(0))
                .ok()
                .flatten();
            let start_ym = min_date
                .as_deref()
                .filter(|s| s.len() >= 7)
                .map(|s| s[..7].to_string())
                .unwrap_or_else(|| today.format("%Y-%m").to_string());
            let mut keys = Vec::new();
            let parts: Vec<&str> = start_ym.split('-').collect();
            let mut y: i32 = parts.first().and_then(|s| s.parse().ok()).unwrap_or(today.year());
            let mut m: i32 = parts.get(1).and_then(|s| s.parse().ok()).unwrap_or(today.month() as i32);
            let end_y = today.year();
            let end_m = today.month() as i32;
            for _ in 0..120 {
                keys.push(format!("{y:04}-{m:02}"));
                if (y, m) >= (end_y, end_m) { break; }
                m += 1;
                if m > 12 { m = 1; y += 1; }
            }
            (format!("{start_ym}-01"), today.format("%Y-%m-%d").to_string(), keys)
        }
        _ => {
            // Default 6m
            let mut keys = Vec::with_capacity(6);
            let mut y = today.year();
            let mut m = today.month() as i32 - 5;
            while m <= 0 {
                m += 12;
                y -= 1;
            }
            for _ in 0..6 {
                keys.push(format!("{y:04}-{m:02}"));
                m += 1;
                if m > 12 { m = 1; y += 1; }
            }
            let from = format!("{}-01", keys[0]);
            (from, today.format("%Y-%m-%d").to_string(), keys)
        }
    };

    // Categories lookup
    let mut cat_meta: HashMap<String, (String, String)> = HashMap::new();
    {
        let mut cstmt = conn.prepare("SELECT id, name, color FROM categories")?;
        for row in cstmt.query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?))
        })? {
            let (id, name, color) = row?;
            cat_meta.insert(id, (name, color));
        }
    }

    // Splits lookup (with is_loan so lent portions are excluded from spending charts)
    let mut splits_map: HashMap<i64, Vec<(String, Option<i64>, f64, bool)>> = HashMap::new();
    {
        let mut sstmt = conn.prepare("SELECT transaction_id, category_id, event_id, amount, coalesce(is_loan, 0) FROM transaction_splits")?;
        for row in sstmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)? != 0,
            ))
        })? {
            let (tid, cid, eid, amt, is_loan) = row?;
            splits_map.entry(tid).or_default().push((cid, eid, amt, is_loan));
        }
    }
    let mut repaid_tx_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();
    if let Ok(mut rstmt) = conn.prepare(
        "SELECT DISTINCT repaid_transaction_id FROM receivables WHERE status = 'repaid' AND repaid_transaction_id IS NOT NULL",
    ) {
        if let Ok(iter) = rstmt.query_map([], |r| r.get::<_, i64>(0)) {
            for rid in iter.flatten() {
                repaid_tx_ids.insert(rid);
            }
        }
    }

    let mut stmt = conn.prepare(
        "SELECT id, booked_at, merchant_name, amount, category_id, event_id, is_transfer, refund_of_transaction_id
         FROM transactions
         WHERE deleted_at IS NULL AND booked_at >= ?1 AND booked_at <= ?2 AND (?3 IS NULL OR account_id = ?3)
         ORDER BY booked_at ASC, id ASC",
    )?;
    let rows: Vec<(i64, String, String, f64, String, Option<i64>, bool, Option<i64>)> = stmt
        .query_map(params![date_from, date_to, account_id], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get::<_, Option<String>>(2)?.unwrap_or_else(|| "Unknown".into()),
                r.get(3)?,
                r.get::<_, Option<String>>(4)?.unwrap_or_else(|| "other".into()),
                r.get(5)?,
                r.get::<_, i64>(6)? != 0,
                r.get(7)?,
            ))
        })?
        .collect::<Result<_, _>>()?;

    let mut monthly: HashMap<String, (f64, f64, f64)> = HashMap::new(); // month -> (income, spend, trip_spend)
    let mut cats: HashMap<String, (f64, usize)> = HashMap::new();        // cat_id -> (amount, tx_count)
    let mut daily: HashMap<String, (f64, f64, usize)> = HashMap::new();  // date -> (spend, income, tx_count)
    let mut weekdays: [(f64, usize); 7] = [(0.0, 0); 7];                 // 0=Mon..6=Sun
    let mut merchants: HashMap<String, (f64, usize, String)> = HashMap::new(); // merchant -> (amount, tx_count, cat_id)

    let mut total_income = 0.0;
    let mut total_refunds = 0.0;
    let mut total_regular_spend = 0.0;
    let mut total_trip_spend = 0.0;
    let mut tx_count = 0usize;

    #[allow(clippy::too_many_arguments)]
    fn record_spend(
        date: &str,
        ym: &str,
        merchant: &str,
        cat_id: &str,
        spend: f64,
        is_trip: bool,
        include_trips: bool,
        total_trip_spend: &mut f64,
        total_regular_spend: &mut f64,
        monthly: &mut HashMap<String, (f64, f64, f64)>,
        cats: &mut HashMap<String, (f64, usize)>,
        daily: &mut HashMap<String, (f64, f64, usize)>,
        weekdays: &mut [(f64, usize); 7],
        merchants: &mut HashMap<String, (f64, usize, String)>,
    ) {
        if spend <= 0.0 { return; }
        if is_trip {
            *total_trip_spend += spend;
            monthly.entry(ym.to_string()).or_default().2 += spend;
            if !include_trips {
                return;
            }
        } else {
            *total_regular_spend += spend;
            monthly.entry(ym.to_string()).or_default().1 += spend;
        }
        let ce = cats.entry(cat_id.to_string()).or_default();
        ce.0 += spend;
        ce.1 += 1;

        let de = daily.entry(date.to_string()).or_default();
        de.0 += spend;
        de.2 += 1;

        if let Ok(nd) = chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d") {
            let idx = nd.weekday().num_days_from_monday() as usize;
            weekdays[idx].0 += spend;
            weekdays[idx].1 += 1;
        }

        let m_clean = if merchant.trim().is_empty() { "Unknown" } else { merchant.trim() };
        let me = merchants.entry(m_clean.to_string()).or_insert((0.0, 0, cat_id.to_string()));
        me.0 += spend;
        me.1 += 1;
    }

    for (id, date, merchant, amt, cat_id, ev_id, is_transfer, refund_of) in &rows {
        if *is_transfer { continue; }
        if *amt > 0.0 && repaid_tx_ids.contains(id) { continue; }
        let ym = if let Some(lbl) = single_cycle_label.as_deref() {
            lbl
        } else if date.len() >= 7 {
            &date[..7]
        } else {
            continue
        };
        tx_count += 1;

        if let Some(splits) = splits_map.get(id) {
            for (sc, se, sa, is_loan) in splits {
                if *is_loan && *sa < 0.0 {
                    continue;
                }
                if *sa < 0.0 {
                    record_spend(
                        date, ym, merchant, sc, -sa, se.is_some(), include_trips,
                        &mut total_trip_spend, &mut total_regular_spend,
                        &mut monthly, &mut cats, &mut daily, &mut weekdays, &mut merchants,
                    );
                } else {
                    total_income += *sa;
                    monthly.entry(ym.to_string()).or_default().0 += *sa;
                    daily.entry(date.to_string()).or_default().1 += *sa;
                }
            }
            continue;
        }

        if refund_of.is_some() && *amt > 0.0 {
            total_refunds += *amt;
            if let Some(ce) = cats.get_mut(cat_id) {
                ce.0 = (ce.0 - amt).max(0.0);
            }
            total_regular_spend = (total_regular_spend - amt).max(0.0);
            let me = monthly.entry(ym.to_string()).or_default();
            me.1 = (me.1 - amt).max(0.0);
            continue;
        }

        if *amt > 0.0 {
            total_income += *amt;
            monthly.entry(ym.to_string()).or_default().0 += *amt;
            daily.entry(date.to_string()).or_default().1 += *amt;
        } else {
            record_spend(
                date, ym, merchant, cat_id, -amt, ev_id.is_some(), include_trips,
                &mut total_trip_spend, &mut total_regular_spend,
                &mut monthly, &mut cats, &mut daily, &mut weekdays, &mut merchants,
            );
        }
    }

    let effective_spend = if include_trips { total_regular_spend + total_trip_spend } else { total_regular_spend };
    let net_cash_flow = total_income - effective_spend;
    let savings_rate_pct = if total_income > 0.0 { ((net_cash_flow / total_income) * 1000.0).round() / 10.0 } else { 0.0 };
    let months_count = month_keys.len().max(1) as f64;

    let monthly_trend: Vec<Value> = month_keys
        .iter()
        .map(|mk| {
            let (inc, reg_sp, tr_sp) = monthly.get(mk).copied().unwrap_or((0.0, 0.0, 0.0));
            let sp = if include_trips { reg_sp + tr_sp } else { reg_sp };
            json!({
                "month": mk,
                "income": (inc * 100.0).round() / 100.0,
                "spend": (sp * 100.0).round() / 100.0,
                "regular_spend": (reg_sp * 100.0).round() / 100.0,
                "trip_spend": (tr_sp * 100.0).round() / 100.0,
                "net": ((inc - sp) * 100.0).round() / 100.0,
            })
        })
        .collect();

    let mut category_breakdown: Vec<Value> = cats
        .into_iter()
        .filter(|(_, (amt, _))| *amt > 0.0)
        .map(|(cid, (amt, cnt))| {
            let (name, color) = cat_meta.get(&cid).cloned().unwrap_or_else(|| (cid.clone(), "#64748b".into()));
            let pct = if effective_spend > 0.0 { ((amt / effective_spend) * 1000.0).round() / 10.0 } else { 0.0 };
            json!({
                "id": cid,
                "name": name,
                "color": color,
                "amount": (amt * 100.0).round() / 100.0,
                "pct": pct,
                "tx_count": cnt,
            })
        })
        .collect();
    category_breakdown.sort_by(|a, b| {
        b["amount"].as_f64().unwrap_or(0.0).partial_cmp(&a["amount"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)
    });

    // Daily series: last 30 days inside window for crisp bar chart readability
    let daily_end = chrono::NaiveDate::parse_from_str(&date_to, "%Y-%m-%d").unwrap_or(today);
    let daily_series: Vec<Value> = (0..30)
        .rev()
        .map(|offset| {
            let d = daily_end - chrono::Duration::days(offset);
            let ds = d.format("%Y-%m-%d").to_string();
            let (sp, inc, cnt) = daily.get(&ds).copied().unwrap_or((0.0, 0.0, 0));
            json!({
                "date": ds,
                "spend": (sp * 100.0).round() / 100.0,
                "income": (inc * 100.0).round() / 100.0,
                "tx_count": cnt,
            })
        })
        .collect();

    let day_names = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let weekday_spend: Vec<Value> = (0..7)
        .map(|i| {
            let (sp, cnt) = weekdays[i];
            let avg = if cnt > 0 { ((sp / cnt as f64) * 100.0).round() / 100.0 } else { 0.0 };
            json!({
                "day": day_names[i],
                "idx": i,
                "spend": (sp * 100.0).round() / 100.0,
                "avg_per_tx": avg,
                "tx_count": cnt,
            })
        })
        .collect();

    let mut top_merchants: Vec<Value> = merchants
        .into_iter()
        .map(|(name, (amt, cnt, cid))| {
            let (cat_name, cat_color) = cat_meta.get(&cid).cloned().unwrap_or_else(|| ("Uncategorized".into(), "#94a3b8".into()));
            let pct = if effective_spend > 0.0 { ((amt / effective_spend) * 1000.0).round() / 10.0 } else { 0.0 };
            json!({
                "name": name,
                "amount": (amt * 100.0).round() / 100.0,
                "pct": pct,
                "tx_count": cnt,
                "category_name": cat_name,
                "category_color": cat_color,
            })
        })
        .collect();
    top_merchants.sort_by(|a, b| {
        b["amount"].as_f64().unwrap_or(0.0).partial_cmp(&a["amount"].as_f64().unwrap_or(0.0)).unwrap_or(std::cmp::Ordering::Equal)
    });
    top_merchants.truncate(10);

    Ok(Json(json!({
        "range": range,
        "include_trips": include_trips,
        "base_currency": base_currency,
        "period_from": date_from,
        "period_to": date_to,
        "summary": {
            "income": (total_income * 100.0).round() / 100.0,
            "regular_spend": (total_regular_spend * 100.0).round() / 100.0,
            "trip_spend": (total_trip_spend * 100.0).round() / 100.0,
            "effective_spend": (effective_spend * 100.0).round() / 100.0,
            "refunds": (total_refunds * 100.0).round() / 100.0,
            "net_cash_flow": (net_cash_flow * 100.0).round() / 100.0,
            "savings_rate_pct": savings_rate_pct,
            "avg_monthly_spend": ((effective_spend / months_count) * 100.0).round() / 100.0,
            "avg_monthly_income": ((total_income / months_count) * 100.0).round() / 100.0,
            "tx_count": tx_count,
            "active_days": daily.len(),
        },
        "monthly_trend": monthly_trend,
        "category_breakdown": category_breakdown,
        "daily_spend": daily_series,
        "weekday_spend": weekday_spend,
        "top_merchants": top_merchants,
    })))
}

/* ================= Categories CRUD ================= */

async fn list_categories(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, name, color, sort_order, monthly_budget, is_system FROM categories WHERE is_active = 1 ORDER BY sort_order, name",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "color": r.get::<_, String>(2)?,
                "sort_order": r.get::<_, i64>(3)?,
                "monthly_budget": r.get::<_, f64>(4)?,
                "is_system": r.get::<_, i64>(5)? != 0,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CategoryInput {
    name: String,
    color: Option<String>,
    monthly_budget: Option<f64>,
}

async fn create_category(
    State(state): State<Arc<AppState>>,
    Json(p): Json<CategoryInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Category name is required"));
    }
    let id = stable_slug(name, "cat");
    let color = p.color.unwrap_or_else(|| "#1d4ed8".into());
    let budget = p.monthly_budget.unwrap_or(0.0).max(0.0);
    let conn = state.conn()?;
    let exists: i64 = conn
        .query_row("SELECT COUNT(1) FROM categories WHERE id = ?1", [&id], |r| r.get(0))
        .unwrap_or(0);
    if exists > 0 {
        return Err(AppError::bad_request("Category already exists"));
    }
    conn.execute(
        "INSERT INTO categories(id, name, color, sort_order, monthly_budget, is_system) VALUES (?1, ?2, ?3, 95, ?4, 0)",
        params![id, name, color, budget],
    )?;
    Ok((
        StatusCode::CREATED,
        Json(json!({ "id": id, "name": name, "color": color, "monthly_budget": budget, "is_system": false })),
    ))
}

async fn update_category(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(p): Json<CategoryInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let color = p.color.unwrap_or_else(|| "#1d4ed8".into());
    let budget = p.monthly_budget.unwrap_or(0.0).max(0.0);
    let updated = conn.execute(
        "UPDATE categories SET name = ?1, color = ?2, monthly_budget = ?3 WHERE id = ?4",
        params![p.name.trim(), color, budget, id],
    )?;
    if updated == 0 {
        return Err(AppError::not_found("Category not found"));
    }
    Ok(Json(json!({ "id": id, "name": p.name.trim(), "color": color, "monthly_budget": budget })))
}

async fn delete_category(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let is_sys: i64 = conn.query_row("SELECT is_system FROM categories WHERE id = ?1", [&id], |r| r.get(0))?;
    if is_sys != 0 {
        return Err(AppError::bad_request("System categories cannot be deleted"));
    }
    let target = q
        .get("reassign_to")
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .unwrap_or("other");
    if target == id {
        return Err(AppError::bad_request("Target category must differ from the deleted category"));
    }
    let target_exists: i64 = conn
        .query_row("SELECT COUNT(*) FROM categories WHERE id = ?1", [target], |r| r.get(0))
        .unwrap_or(0);
    if target_exists == 0 {
        return Err(AppError::bad_request("Target category not found"));
    }

    let reassigned_txs = conn.execute(
        "UPDATE transactions SET category_id = ?1, updated_at = CURRENT_TIMESTAMP WHERE category_id = ?2",
        params![target, id],
    )?;
    let reassigned_splits = conn.execute(
        "UPDATE transaction_splits SET category_id = ?1 WHERE category_id = ?2",
        params![target, id],
    )?;
    let (updated_rules, deleted_rules) = if target == "other" {
        let d1 = conn.execute("DELETE FROM merchant_category_rules WHERE category_id = ?1", [&id])?;
        let d2 = conn.execute("DELETE FROM category_pattern_rules WHERE category_id = ?1", [&id])?;
        (0usize, d1 + d2)
    } else {
        let u1 = conn.execute(
            "UPDATE merchant_category_rules SET category_id = ?1 WHERE category_id = ?2",
            params![target, id],
        )?;
        let u2 = conn.execute(
            "UPDATE category_pattern_rules SET category_id = ?1 WHERE category_id = ?2",
            params![target, id],
        )?;
        (u1 + u2, 0usize)
    };
    conn.execute("DELETE FROM categories WHERE id = ?1", [&id])?;
    Ok(Json(json!({
        "deleted": id,
        "reassign_to": target,
        "reassigned_transactions": reassigned_txs,
        "reassigned_splits": reassigned_splits,
        "updated_rules": updated_rules,
        "deleted_rules": deleted_rules,
    })))
}

/* ================= Transactions CRUD + Split Transactions ================= */

async fn list_transactions(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let search = q.get("search").map(|s| format!("%{}%", s.trim().to_lowercase()));
    let category = q.get("category_id").filter(|s| !s.is_empty() && *s != "all").cloned();
    let account = q.get("account_id").filter(|s| !s.is_empty() && *s != "all").cloned();
    let (mode, _month_label, date_from, date_to, month_start_day) = resolve_query_period(&conn, &q)?;

    // Load receivables keyed by source_split_id and by repaid_transaction_id for bidirectional UI links
    let mut loan_by_split: HashMap<i64, Value> = HashMap::new();
    let mut repaid_by_tx: HashMap<i64, Vec<Value>> = HashMap::new();
    if let Ok(mut rstmt) = conn.prepare(
        "SELECT r.id, r.source_transaction_id, r.source_split_id, r.borrower_name, r.amount, r.currency,
                r.lent_date, r.status, r.repaid_at, r.repaid_transaction_id, r.repaid_note,
                rt.booked_at, rt.merchant_name, rt.note, rt.amount, rt.currency,
                st.booked_at, st.merchant_name, st.note, st.amount, st.currency
         FROM receivables r
         LEFT JOIN transactions rt ON rt.id = r.repaid_transaction_id
         LEFT JOIN transactions st ON st.id = r.source_transaction_id",
    ) {
        if let Ok(iter) = rstmt.query_map([], |r| {
            let rid: i64 = r.get(0)?;
            let src_tx: Option<i64> = r.get(1)?;
            let src_sp: Option<i64> = r.get(2)?;
            let borrower: String = r.get(3)?;
            let amt: f64 = r.get(4)?;
            let cur: String = r.get(5)?;
            let lent_date: String = r.get(6)?;
            let status: String = r.get(7)?;
            let repaid_at: Option<String> = r.get(8)?;
            let repaid_tx: Option<i64> = r.get(9)?;
            let repaid_note: String = r.get(10)?;
            let rt_date: Option<String> = r.get(11)?;
            let rt_merch: Option<String> = r.get(12)?;
            let rt_note: Option<String> = r.get(13)?;
            let rt_amt: Option<f64> = r.get(14)?;
            let rt_cur: Option<String> = r.get(15)?;
            let st_date: Option<String> = r.get(16)?;
            let st_merch: Option<String> = r.get(17)?;
            let st_note: Option<String> = r.get(18)?;
            let st_amt: Option<f64> = r.get(19)?;
            let st_cur: Option<String> = r.get(20)?;
            Ok((
                src_sp,
                repaid_tx,
                json!({
                    "id": rid,
                    "source_transaction_id": src_tx,
                    "source_split_id": src_sp,
                    "borrower_name": borrower,
                    "amount": amt,
                    "currency": cur,
                    "lent_date": lent_date,
                    "status": status,
                    "repaid_at": repaid_at,
                    "repaid_transaction_id": repaid_tx,
                    "repaid_note": repaid_note,
                    "repaid_tx_date": rt_date,
                    "repaid_tx_merchant": rt_note.filter(|s| !s.is_empty()).or(rt_merch),
                    "repaid_tx_amount": rt_amt,
                    "repaid_tx_currency": rt_cur,
                    "source_tx_date": st_date,
                    "source_tx_merchant": st_note.filter(|s| !s.is_empty()).or(st_merch),
                    "source_tx_amount": st_amt,
                    "source_tx_currency": st_cur,
                }),
            ))
        }) {
            for item in iter.flatten() {
                let (src_sp, repaid_tx, v) = item;
                if let Some(sp_id) = src_sp {
                    loan_by_split.insert(sp_id, v.clone());
                }
                if let Some(rtx_id) = repaid_tx {
                    repaid_by_tx.entry(rtx_id).or_default().push(v);
                }
            }
        }
    }

    let mut sstmt = conn.prepare("SELECT id, transaction_id, category_id, event_id, amount, note, coalesce(is_loan, 0), coalesce(borrower_name, '') FROM transaction_splits")?;
    let mut splits_map: HashMap<i64, Vec<Value>> = HashMap::new();
    for s in sstmt.query_map([], |r| {
        let sp_id: i64 = r.get(0)?;
        let loan = loan_by_split.get(&sp_id).cloned().unwrap_or(Value::Null);
        Ok((
            r.get::<_, i64>(1)?,
            json!({
                "id": sp_id,
                "category_id": r.get::<_, String>(2)?,
                "event_id": r.get::<_, Option<i64>>(3)?,
                "amount": r.get::<_, f64>(4)?,
                "note": r.get::<_, String>(5)?,
                "is_loan": r.get::<_, i64>(6)? != 0,
                "borrower_name": r.get::<_, String>(7)?,
                "loan": loan,
            }),
        ))
    })? {
        let (tid, v) = s?;
        splits_map.entry(tid).or_default().push(v);
    }

    let mut stmt = conn.prepare(
        "SELECT t.id, t.account_id, a.name, t.booked_at, t.merchant_name, t.description, t.note,
                t.amount, t.currency, t.category_id, t.event_id, e.name, t.is_recurring,
                t.is_transfer, t.refund_of_transaction_id,
                t.linked_transfer_tx_id, lt.account_id, la.name
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         LEFT JOIN events e ON e.id = t.event_id
         LEFT JOIN transactions lt ON lt.id = t.linked_transfer_tx_id AND lt.deleted_at IS NULL
         LEFT JOIN accounts la ON la.id = lt.account_id
         WHERE t.deleted_at IS NULL AND t.booked_at >= ?1 AND t.booked_at <= ?2
           AND (?3 IS NULL OR t.account_id = ?3)
           AND (?4 IS NULL OR coalesce(t.category_id, 'other') = ?4)
           AND (?5 IS NULL OR lower(t.merchant_name || ' ' || t.note || ' ' || t.description) LIKE ?5)
         ORDER BY t.booked_at DESC, t.id DESC LIMIT 300",
    )?;
    let rows: Vec<Value> = stmt
        .query_map(params![date_from, date_to, account, category, search], |r| {
            let id: i64 = r.get(0)?;
            Ok(json!({
                "id": id,
                "account_id": r.get::<_, String>(1)?,
                "account_name": r.get::<_, String>(2)?,
                "booked_at": r.get::<_, String>(3)?,
                "merchant_name": r.get::<_, String>(4)?,
                "description": r.get::<_, String>(5)?,
                "note": r.get::<_, String>(6)?,
                "amount": r.get::<_, f64>(7)?,
                "currency": r.get::<_, String>(8)?,
                "category_id": r.get::<_, Option<String>>(9)?.unwrap_or_else(|| "other".into()),
                "event_id": r.get::<_, Option<i64>>(10)?,
                "event_name": r.get::<_, Option<String>>(11)?,
                "is_recurring": r.get::<_, i64>(12)? != 0,
                "is_transfer": r.get::<_, i64>(13)? != 0,
                "refund_of_transaction_id": r.get::<_, Option<i64>>(14)?,
                "linked_transfer_tx_id": r.get::<_, Option<i64>>(15)?,
                "linked_transfer_account_id": r.get::<_, Option<String>>(16)?,
                "linked_transfer_account_name": r.get::<_, Option<String>>(17)?,
                "splits": splits_map.get(&id).cloned().unwrap_or_default(),
                "repaid_receivables": repaid_by_tx.get(&id).cloned().unwrap_or_default(),
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({
        "transactions": rows,
        "total": rows.len(),
        "period": {
            "mode": mode,
            "date_from": if date_from == "0000-01-01" { "" } else { date_from.as_str() },
            "date_to": if date_to == "9999-12-31" { "" } else { date_to.as_str() },
            "month_start_day": month_start_day,
        },
    })))
}

#[derive(Deserialize)]
struct CreateTxInput {
    account_id: Option<String>,
    account_name: Option<String>,
    account_type: Option<String>,
    booked_at: String,
    merchant_name: String,
    description: Option<String>,
    note: Option<String>,
    amount: f64,
    currency: Option<String>,
    category_id: Option<String>,
    event_id: Option<i64>,
    is_recurring: Option<bool>,
}

async fn create_transaction(
    State(state): State<Arc<AppState>>,
    Json(p): Json<CreateTxInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let requested_acct_id = p.account_id.as_deref().map(str::trim).filter(|s| !s.is_empty());
    let (acct_id, currency) = if let Some(eid) = requested_acct_id {
        let existing: Option<String> = conn
            .query_row(
                "SELECT currency FROM accounts WHERE id = ?1",
                params![eid],
                |r| r.get(0),
            )
            .ok();
        if let Some(ex_cur) = existing {
            let cur = p
                .currency
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|s| s.to_uppercase())
                .unwrap_or(ex_cur);
            (eid.to_string(), cur)
        } else {
            return Err(AppError::not_found("Selected account not found"));
        }
    } else {
        let acct_name = p
            .account_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("Cash Wallet");
        let acct_type = p
            .account_type
            .as_deref()
            .map(|s| s.trim().to_lowercase())
            .filter(|s| matches!(s.as_str(), "cash" | "current" | "savings"))
            .unwrap_or_else(|| "cash".into());
        let id = format!("manual-{}", stable_slug(acct_name, "acct"));
        let cur = p
            .currency
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_uppercase())
            .unwrap_or_else(|| "EUR".into());
        conn.execute(
            "INSERT OR IGNORE INTO accounts(id, provider, external_id, name, currency, account_type)
             VALUES (?1, 'manual', ?2, ?3, ?4, ?5)",
            params![id, id, acct_name, cur, acct_type],
        )?;
        (id, cur)
    };

    let desc = p.description.unwrap_or_default();
    let tol_pct: f64 = conn
        .query_row("SELECT recurring_tolerance_pct FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or(10.0);
    let auto_cat = p
        .category_id
        .filter(|s| !s.is_empty())
        .or(match_category(&conn, &p.merchant_name, &desc)?)
        .unwrap_or_else(|| "other".into());
    let rec = p
        .is_recurring
        .unwrap_or(is_statistically_recurring(&conn, &acct_id, &p.merchant_name, p.amount, tol_pct)?);

    let sync_id = uuid::Uuid::new_v4().to_string();
    let ext_id = format!("manual-{sync_id}");
    let note_val = p.note.unwrap_or_default();
    let now_ts = crate::sync::now_rfc3339_ms();
    let dev_id = crate::sync::ensure_device_id(&conn)?;
    let chash = crate::sync::compute_tx_content_hash(
        &acct_id,
        &p.booked_at,
        p.amount,
        &currency,
        p.merchant_name.trim(),
        &desc,
    );
    conn.execute(
        "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, description, note, amount, currency, base_amount, base_currency, category_id, event_id, is_recurring, content_hash, updated_at, origin_device_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        params![
            sync_id,
            acct_id,
            ext_id,
            p.booked_at,
            p.merchant_name.trim(),
            desc,
            note_val,
            p.amount,
            currency,
            auto_cat,
            p.event_id,
            if rec { 1 } else { 0 },
            chash,
            now_ts,
            dev_id,
        ],
    )?;
    let id = conn.last_insert_rowid();
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "sync_id": sync_id, "category_id": auto_cat, "is_recurring": rec }))))
}

#[derive(Deserialize)]
struct UpdateTxInput {
    note: Option<String>,
    category_id: Option<String>,
    event_id: Option<Option<i64>>,
    is_recurring: Option<bool>,
    refund_of_transaction_id: Option<Option<i64>>,
}

async fn update_transaction(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<UpdateTxInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let dev_id = crate::sync::ensure_device_id(&conn)?;
    let mut touched: Vec<&str> = Vec::new();
    let mut outside_trip_dates = false;
    if let Some(note) = p.note {
        conn.execute("UPDATE transactions SET note = ?1 WHERE id = ?2", params![note.trim(), id])?;
        touched.push("note");
    }
    if let Some(cat) = p.category_id {
        conn.execute("UPDATE transactions SET category_id = ?1 WHERE id = ?2", params![cat, id])?;
        touched.push("category_id");
    }
    if let Some(ev_opt) = p.event_id {
        // NO hard date lock: allow pre-trip flight/hotel bookings, only return soft indicator!
        if let Some(eid) = ev_opt {
            if let Ok((from, to)) = conn.query_row("SELECT date_from, date_to FROM events WHERE id = ?1", [eid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))) {
                if let Ok(booked) = conn.query_row("SELECT booked_at FROM transactions WHERE id = ?1", [id], |r| r.get::<_, String>(0)) {
                    outside_trip_dates = booked < from || booked > to;
                }
            }
        }
        conn.execute("UPDATE transactions SET event_id = ?1 WHERE id = ?2", params![ev_opt, id])?;
        touched.push("event_id");
    }
    if let Some(rec) = p.is_recurring {
        conn.execute("UPDATE transactions SET is_recurring = ?1 WHERE id = ?2", params![if rec { 1 } else { 0 }, id])?;
        touched.push("is_recurring");
    }
    if let Some(refund_opt) = p.refund_of_transaction_id {
        if let Some(pid) = refund_opt {
            if pid == id {
                return Err(AppError::bad_request("A transaction cannot be linked as a refund of itself"));
            }
            let exists: i64 = conn.query_row("SELECT COUNT(*) FROM transactions WHERE id = ?1 AND deleted_at IS NULL", [pid], |r| r.get(0))?;
            if exists == 0 {
                return Err(AppError::not_found("Target purchase transaction not found"));
            }
        }
        conn.execute(
            "UPDATE transactions SET refund_of_transaction_id = ?1 WHERE id = ?2",
            params![refund_opt, id],
        )?;
        touched.push("refund_of_transaction_id");
    }
    if !touched.is_empty() {
        let _ = crate::sync::stamp_tx_fields(&conn, id, &touched, &dev_id);
    }
    Ok(Json(json!({ "id": id, "updated": true, "outside_trip_dates": outside_trip_dates })))
}

async fn delete_transaction(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    // Revert any mirrored transfer & manual cash balance snapshot before deleting.
    let _ = crate::rules::unlink_transfer_mirror(&conn, id);
    let now = crate::sync::now_rfc3339_ms();
    let dev_id = crate::sync::ensure_device_id(&conn)?;
    // Soft-delete tombstone so synced devices don't resurrect deleted transactions.
    conn.execute(
        "UPDATE transactions SET deleted_at = ?1, updated_at = ?1, origin_device_id = ?2 WHERE id = ?3",
        params![now, dev_id, id],
    )?;
    Ok(Json(json!({ "deleted": id, "deleted_at": now })))
}

/* ================= Generic User-Defined Transfer Rules & Mirroring ================= */

async fn list_transfer_rules(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT r.id, r.pattern, r.is_regex, r.target_account_id, a.name, a.currency, r.is_enabled, r.created_at
         FROM transfer_rules r
         JOIN accounts a ON a.id = r.target_account_id
         ORDER BY r.id DESC",
    )?;
    let rows: Vec<Value> = stmt
        .query_map([], |r| {
            let pat: String = r.get(1)?;
            let is_re: bool = r.get::<_, i64>(2)? != 0;
            Ok((
                r.get::<_, i64>(0)?,
                pat,
                is_re,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, i64>(6)? != 0,
                r.get::<_, String>(7)?,
            ))
        })?
        .filter_map(|r| r.ok())
        .map(|(id, pat, is_re, target_id, target_name, target_cur, enabled, created_at)| {
            let hits = count_pattern_hits(&conn, &pat, is_re).unwrap_or(0);
            json!({
                "id": id,
                "pattern": pat,
                "is_regex": is_re,
                "target_account_id": target_id,
                "target_account_name": target_name,
                "target_currency": target_cur,
                "is_enabled": enabled,
                "hit_count": hits,
                "created_at": created_at,
            })
        })
        .collect();
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateTransferRuleInput {
    pattern: String,
    #[serde(default)]
    is_regex: bool,
    target_account_id: String,
    #[serde(default)]
    apply_existing: bool,
}

async fn create_transfer_rule(
    State(state): State<Arc<AppState>>,
    Json(p): Json<CreateTransferRuleInput>,
) -> AppResult<Json<Value>> {
    let pat = p.pattern.trim();
    if pat.is_empty() {
        return Err(AppError::bad_request("Pattern is required"));
    }
    if p.is_regex {
        regex::Regex::new(&format!("(?i){pat}"))
            .map_err(|e| AppError::bad_request(format!("Invalid regex: {e}")))?;
    }
    let conn = state.conn()?;
    let exists: i64 = conn
        .query_row("SELECT COUNT(*) FROM accounts WHERE id = ?1", [&p.target_account_id], |r| r.get(0))
        .unwrap_or(0);
    if exists == 0 {
        return Err(AppError::not_found("Target account not found"));
    }
    let key = normalize_key(pat);
    conn.execute(
        "INSERT INTO transfer_rules(pattern, pattern_key, is_regex, target_account_id, is_enabled)
         VALUES (?1, ?2, ?3, ?4, 1)
         ON CONFLICT(pattern_key) DO UPDATE SET
           pattern = excluded.pattern,
           is_regex = excluded.is_regex,
           target_account_id = excluded.target_account_id,
           is_enabled = 1",
        params![pat, key, if p.is_regex { 1 } else { 0 }, p.target_account_id],
    )?;
    let rule_id: i64 = conn
        .query_row("SELECT id FROM transfer_rules WHERE pattern_key = ?1", [&key], |r| r.get(0))?;

    let mut applied = 0usize;
    if p.apply_existing {
        let candidates: Vec<i64> = conn
            .prepare(
                "SELECT id, account_id, external_id, merchant_name, description
                 FROM transactions
                 WHERE deleted_at IS NULL AND linked_transfer_tx_id IS NULL",
            )?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, String>(4)?,
                ))
            })?
            .filter_map(|r| r.ok())
            .filter(|(_, acct_id, ext_id, merch, desc)| {
                if acct_id == &p.target_account_id || ext_id.starts_with("mirror-tx-") {
                    return false;
                }
                let mk = normalize_key(merch);
                let comb = format!("{mk} {}", normalize_key(desc));
                crate::rules::pattern_matches(&mk, &comb, pat, p.is_regex)
            })
            .map(|(id, _, _, _, _)| id)
            .collect();
        for tid in candidates {
            if crate::rules::link_transfer_mirror(&conn, tid, &p.target_account_id).is_ok() {
                applied += 1;
            }
        }
    }
    Ok(Json(json!({ "id": rule_id, "applied_count": applied })))
}

#[derive(Deserialize)]
struct ToggleTransferRuleInput {
    is_enabled: bool,
}

async fn update_transfer_rule(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<ToggleTransferRuleInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let n = conn.execute(
        "UPDATE transfer_rules SET is_enabled = ?1 WHERE id = ?2",
        params![if p.is_enabled { 1 } else { 0 }, id],
    )?;
    if n == 0 {
        return Err(AppError::not_found("Transfer rule not found"));
    }
    Ok(Json(json!({ "id": id, "is_enabled": p.is_enabled })))
}

async fn delete_transfer_rule(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM transfer_rules WHERE id = ?1", [id])?;
    Ok(Json(json!({ "deleted": id })))
}

#[derive(Deserialize)]
struct LinkTransferInput {
    target_account_id: String,
    #[serde(default)]
    save_rule: bool,
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    is_regex: bool,
}

async fn link_transaction_transfer(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<LinkTransferInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let mirror_id = crate::rules::link_transfer_mirror(&conn, id, &p.target_account_id)?;
    let mut rule_saved = false;
    if p.save_rule {
        let pat = p
            .pattern
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_string())
            .unwrap_or_else(|| {
                conn.query_row("SELECT merchant_name FROM transactions WHERE id = ?1", [id], |r| r.get::<_, String>(0))
                    .unwrap_or_default()
            });
        if !pat.trim().is_empty() {
            let key = normalize_key(&pat);
            conn.execute(
                "INSERT INTO transfer_rules(pattern, pattern_key, is_regex, target_account_id, is_enabled)
                 VALUES (?1, ?2, ?3, ?4, 1)
                 ON CONFLICT(pattern_key) DO UPDATE SET
                   pattern = excluded.pattern,
                   is_regex = excluded.is_regex,
                   target_account_id = excluded.target_account_id,
                   is_enabled = 1",
                params![pat.trim(), key, if p.is_regex { 1 } else { 0 }, p.target_account_id],
            )?;
            rule_saved = true;
        }
    }
    Ok(Json(json!({
        "source_tx_id": id,
        "mirror_tx_id": mirror_id,
        "target_account_id": p.target_account_id,
        "rule_saved": rule_saved,
    })))
}

async fn unlink_transaction_transfer(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    crate::rules::unlink_transfer_mirror(&conn, id)?;
    Ok(Json(json!({ "unlinked": id })))
}

#[derive(Deserialize)]
struct SplitLineInput {
    category_id: String,
    event_id: Option<i64>,
    amount: f64,
    note: Option<String>,
    #[serde(default)]
    is_loan: Option<bool>,
    #[serde(default)]
    borrower_name: Option<String>,
    #[serde(default)]
    receivable_id: Option<i64>,
}

#[derive(Deserialize)]
struct SetSplitsInput {
    splits: Vec<SplitLineInput>,
}

async fn set_transaction_splits(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<SetSplitsInput>,
) -> AppResult<Json<Value>> {
    let mut conn = state.conn()?;
    let (parent_amount, parent_date, parent_currency, parent_merchant): (f64, String, String, String) = conn.query_row(
        "SELECT amount, booked_at, currency, merchant_name FROM transactions WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    if !p.splits.is_empty() {
        let sum: f64 = p.splits.iter().map(|s| s.amount).sum();
        if (sum - parent_amount).abs() >= 0.01 {
            return Err(AppError::bad_request(format!(
                "Split amounts ({sum:.2}) must equal parent transaction ({parent_amount:.2})"
            )));
        }
    }
    let tx = conn.transaction()?;

    // Capture existing receivables linked to this transaction so editing splits preserves repaid status/links!
    let existing_loans: Vec<(i64, String, f64, String)> = {
        let mut stmt = tx.prepare(
            "SELECT id, borrower_name, amount, status FROM receivables WHERE source_transaction_id = ?1",
        )?;
        let rows = stmt
            .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        rows
    };
    let mut kept_loan_ids: std::collections::HashSet<i64> = std::collections::HashSet::new();

    tx.execute("DELETE FROM transaction_splits WHERE transaction_id = ?1", [id])?;
    let now = crate::sync::now_rfc3339_ms();
    for s in &p.splits {
        let is_loan = s.is_loan.unwrap_or(false) && s.amount < 0.0;
        let borrower = s.borrower_name.as_deref().unwrap_or("").trim();
        if is_loan && borrower.is_empty() {
            return Err(AppError::bad_request("Please enter a borrower name for loan split lines"));
        }
        tx.execute(
            "INSERT INTO transaction_splits(transaction_id, category_id, event_id, amount, note, is_loan, borrower_name)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id,
                s.category_id,
                s.event_id,
                s.amount,
                s.note.as_deref().unwrap_or(""),
                if is_loan { 1 } else { 0 },
                if is_loan { borrower } else { "" },
            ],
        )?;
        let sp_id = tx.last_insert_rowid();
        if is_loan {
            let loan_amt = s.amount.abs();
            let note_val = s.note.as_deref().filter(|n| !n.trim().is_empty()).unwrap_or(&parent_merchant);
            let matched = s
                .receivable_id
                .and_then(|rid| existing_loans.iter().find(|(eid, _, _, _)| *eid == rid))
                .or_else(|| {
                    existing_loans.iter().find(|(eid, b, a, _)| {
                        !kept_loan_ids.contains(eid)
                            && b.eq_ignore_ascii_case(borrower)
                            && (*a - loan_amt).abs() < 0.01
                    })
                });
            if let Some((eid, _, _, _)) = matched {
                kept_loan_ids.insert(*eid);
                tx.execute(
                    "UPDATE receivables SET source_split_id = ?1, borrower_name = ?2, amount = ?3, currency = ?4, lent_date = ?5, note = ?6, updated_at = ?7 WHERE id = ?8",
                    params![sp_id, borrower, loan_amt, parent_currency, parent_date, note_val, now, eid],
                )?;
            } else {
                let sid = uuid::Uuid::new_v4().to_string();
                tx.execute(
                    "INSERT INTO receivables(sync_id, source_transaction_id, source_split_id, borrower_name, amount, currency, lent_date, note, status, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'open', ?9)",
                    params![sid, id, sp_id, borrower, loan_amt, parent_currency, parent_date, note_val, now],
                )?;
            }
        }
    }

    // Remove open receivables that were dropped from splits; detach already-repaid ones so repayment history is preserved.
    for (eid, _, _, status) in existing_loans {
        if !kept_loan_ids.contains(&eid) {
            if status == "open" {
                tx.execute("DELETE FROM receivables WHERE id = ?1", [eid])?;
            } else {
                tx.execute("UPDATE receivables SET source_split_id = NULL, updated_at = ?1 WHERE id = ?2", params![now, eid])?;
            }
        }
    }

    if let Some(first) = p.splits.iter().find(|s| !s.is_loan.unwrap_or(false)).or_else(|| p.splits.first()) {
        tx.execute("UPDATE transactions SET category_id = ?1 WHERE id = ?2", params![first.category_id, id])?;
    }
    tx.commit()?;
    Ok(Json(json!({ "transaction_id": id, "split_count": p.splits.len() })))
}

/* ================= Generic Transfers & Refunds ================= */

async fn transfer_candidates(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT a.id, a.account_id, a.booked_at, a.amount, a.currency,
                b.id, b.account_id, b.booked_at, b.amount
         FROM transactions a
         JOIN transactions b ON a.account_id != b.account_id
           AND a.currency = b.currency
           AND abs(a.amount + b.amount) < 0.01
           AND a.amount < 0 AND b.amount > 0
           AND abs(julianday(a.booked_at) - julianday(b.booked_at)) <= 3
         WHERE a.is_transfer = 0 AND b.is_transfer = 0
         LIMIT 25",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "debit_id": r.get::<_, i64>(0)?,
                "debit_account": r.get::<_, String>(1)?,
                "debit_date": r.get::<_, String>(2)?,
                "amount": r.get::<_, f64>(3)?,
                "currency": r.get::<_, String>(4)?,
                "credit_id": r.get::<_, i64>(5)?,
                "credit_account": r.get::<_, String>(6)?,
                "credit_date": r.get::<_, String>(7)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct PairInput {
    debit_id: i64,
    credit_id: i64,
}

async fn confirm_transfer(State(state): State<Arc<AppState>>, Json(p): Json<PairInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("UPDATE transactions SET is_transfer = 1, category_id = 'transfer' WHERE id IN (?1, ?2)", params![p.debit_id, p.credit_id])?;
    Ok(Json(json!({ "confirmed": true })))
}

async fn refund_candidates(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT r.id, r.merchant_name, r.booked_at, r.amount,
                p.id, p.merchant_name, p.booked_at, p.amount
         FROM transactions r
         JOIN transactions p ON p.account_id = r.account_id
           AND lower(trim(p.merchant_name)) = lower(trim(r.merchant_name))
           AND p.amount < 0 AND r.amount > 0
           AND r.amount <= abs(p.amount) + 0.01
           AND r.booked_at >= p.booked_at
           AND julianday(r.booked_at) - julianday(p.booked_at) <= 60
         LEFT JOIN rejected_refund_pairs rej ON rej.refund_id = r.id AND rej.purchase_id = p.id
         WHERE r.refund_of_transaction_id IS NULL AND r.is_transfer = 0 AND rej.refund_id IS NULL
         LIMIT 25",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "refund_id": r.get::<_, i64>(0)?,
                "merchant": r.get::<_, String>(1)?,
                "refund_date": r.get::<_, String>(2)?,
                "refund_amount": r.get::<_, f64>(3)?,
                "purchase_id": r.get::<_, i64>(4)?,
                "purchase_date": r.get::<_, String>(6)?,
                "purchase_amount": r.get::<_, f64>(7)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct RefundPairInput {
    refund_id: i64,
    purchase_id: i64,
}

async fn confirm_refund(State(state): State<Arc<AppState>>, Json(p): Json<RefundPairInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let cat: String = conn.query_row("SELECT coalesce(category_id, 'other') FROM transactions WHERE id = ?1", [p.purchase_id], |r| r.get(0))?;
    conn.execute("UPDATE transactions SET refund_of_transaction_id = ?1, category_id = ?2 WHERE id = ?3", params![p.purchase_id, cat, p.refund_id])?;
    Ok(Json(json!({ "linked": true, "category_id": cat })))
}

async fn reject_refund(State(state): State<Arc<AppState>>, Json(p): Json<RefundPairInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("INSERT OR IGNORE INTO rejected_refund_pairs(refund_id, purchase_id) VALUES (?1, ?2)", params![p.refund_id, p.purchase_id])?;
    Ok(Json(json!({ "rejected": true })))
}

#[derive(Deserialize)]
struct RefundUnlinkInput {
    refund_id: i64,
}

async fn unlink_refund(State(state): State<Arc<AppState>>, Json(p): Json<RefundUnlinkInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let updated = conn.execute(
        "UPDATE transactions SET refund_of_transaction_id = NULL, updated_at = CURRENT_TIMESTAMP WHERE id = ?1",
        params![p.refund_id],
    )?;
    if updated == 0 {
        return Err(AppError::not_found("Transaction not found"));
    }
    Ok(Json(json!({ "unlinked": true, "refund_id": p.refund_id })))
}

async fn list_reimbursement_purchases(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let search = q
        .get("search")
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty())
        .map(|s| format!("%{s}%"));
    let account_id = q
        .get("account_id")
        .filter(|s| !s.is_empty() && *s != "all")
        .cloned();
    let mut stmt = conn.prepare(
        "SELECT t.id, t.booked_at, t.merchant_name, t.note, t.amount, t.currency, t.account_id, a.name, COALESCE(t.category_id, 'other')
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         WHERE t.amount < 0 AND t.is_transfer = 0
           AND (?1 IS NULL OR t.account_id = ?1)
           AND (?2 IS NULL OR lower(t.merchant_name || ' ' || t.note || ' ' || t.description) LIKE ?2)
         ORDER BY t.booked_at DESC, t.id DESC
         LIMIT 100",
    )?;
    let rows = stmt
        .query_map(params![account_id, search], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "booked_at": r.get::<_, String>(1)?,
                "merchant_name": r.get::<_, String>(2)?,
                "note": r.get::<_, String>(3)?,
                "amount": r.get::<_, f64>(4)?,
                "currency": r.get::<_, String>(5)?,
                "account_id": r.get::<_, String>(6)?,
                "account_name": r.get::<_, String>(7)?,
                "category_id": r.get::<_, String>(8)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

/* ================= Accounts Management ================= */

/// Accounts to book on or link. Broker cash has no transactions, so it only shows under wealth.
async fn list_accounts(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT a.id, a.provider, a.external_id, a.name, a.currency, a.account_type, a.is_active, COUNT(t.id) AS tx_count,
                EXISTS (
                    SELECT 1 FROM account_external_links l
                    WHERE l.account_id = a.id AND l.provider = 'enablebanking' AND l.is_active = 0
                ) AS sync_paused
         FROM accounts a
         LEFT JOIN transactions t ON t.account_id = a.id
         WHERE a.account_type != 'broker_cash'
         GROUP BY a.id
         ORDER BY a.is_active DESC, a.provider ASC, a.name ASC",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "provider": r.get::<_, String>(1)?,
                "external_id": r.get::<_, String>(2)?,
                "name": r.get::<_, String>(3)?,
                "currency": r.get::<_, String>(4)?,
                "account_type": r.get::<_, String>(5)?,
                "is_active": r.get::<_, i64>(6)? != 0,
                "transaction_count": r.get::<_, i64>(7)?,
                "sync_paused": r.get::<_, i64>(8)? != 0,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CreateAccountInput {
    name: String,
    #[serde(default)]
    account_type: Option<String>,
    #[serde(default)]
    currency: Option<String>,
}

async fn create_account(
    State(state): State<Arc<AppState>>,
    Json(p): Json<CreateAccountInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Account name is required"));
    }
    let slug = stable_slug(name, "acct");
    let id = format!("manual-{slug}");
    let account_type = p
        .account_type
        .as_deref()
        .map(|s| s.trim().to_lowercase())
        .filter(|s| matches!(s.as_str(), "cash" | "current" | "savings"))
        .unwrap_or_else(|| "cash".into());
    let currency = p
        .currency
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| s.len() == 3 && s.chars().all(|c| c.is_ascii_alphabetic()))
        .unwrap_or_else(|| "EUR".into());

    let conn = state.conn()?;
    let now = crate::sync::now_rfc3339_ms();
    let sync_id = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO accounts(id, sync_id, provider, external_id, name, currency, account_type, is_active, updated_at)
         VALUES (?1, ?2, 'manual', ?1, ?3, ?4, ?5, 1, ?6)
         ON CONFLICT(id) DO UPDATE SET name = excluded.name, currency = excluded.currency, account_type = excluded.account_type, is_active = 1, updated_at = excluded.updated_at",
        params![id, sync_id, name, currency, account_type, now],
    )?;
    Ok((
        StatusCode::CREATED,
        Json(json!({
            "id": id,
            "name": name,
            "provider": "manual",
            "account_type": account_type,
            "currency": currency,
            "is_active": true,
        })),
    ))
}

#[derive(Deserialize)]
struct RenameAccountInput {
    name: String,
}

async fn rename_account(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(p): Json<RenameAccountInput>,
) -> AppResult<Json<Value>> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Account name cannot be empty"));
    }
    let conn = state.conn()?;
    let updated = conn.execute("UPDATE accounts SET name = ?1 WHERE id = ?2", params![name, id])?;
    if updated == 0 {
        return Err(AppError::not_found("Account not found"));
    }
    let _ = conn.execute(
        "UPDATE cash_balance_snapshots SET account_name = ?1 WHERE account_id = ?2",
        params![name, id],
    );
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let _ = record_net_worth_snapshot(&conn, &today);
    Ok(Json(json!({ "id": id, "name": name })))
}

#[derive(Deserialize, Default)]
struct ArchiveAccountInput {
    is_active: Option<bool>,
}

async fn archive_account(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Option<Json<ArchiveAccountInput>>,
) -> AppResult<Json<Value>> {
    let active = payload.and_then(|p| p.is_active).unwrap_or(false);
    let conn = state.conn()?;
    let updated = conn.execute(
        "UPDATE accounts SET is_active = ?1 WHERE id = ?2",
        params![if active { 1 } else { 0 }, id],
    )?;
    if updated == 0 {
        return Err(AppError::not_found("Account not found"));
    }
    Ok(Json(json!({ "id": id, "is_active": active })))
}

#[derive(Deserialize)]
struct SyncPauseInput {
    paused: bool,
}

async fn set_account_sync_pause(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    Json(p): Json<SyncPauseInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let acct: Option<(String, String)> = conn
        .query_row(
            "SELECT provider, external_id FROM accounts WHERE id = ?1",
            [&id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .ok();
    let Some((provider, ext_id)) = acct else {
        return Err(AppError::not_found("Account not found"));
    };
    if provider != "enablebanking" {
        return Err(AppError::bad_request("Only synced Enable Banking accounts support pausing sync"));
    }
    let next_active = if p.paused { 0_i64 } else { 1_i64 };
    let updated = conn.execute(
        "UPDATE account_external_links SET is_active = ?1 WHERE provider = 'enablebanking' AND account_id = ?2",
        params![next_active, id],
    )?;
    if updated == 0 {
        conn.execute(
            "INSERT INTO account_external_links(provider, external_uid, account_id, is_active)
             VALUES ('enablebanking', ?1, ?2, ?3)",
            params![ext_id, id, next_active],
        )?;
    }
    Ok(Json(json!({ "id": id, "sync_paused": p.paused })))
}

async fn sync_single_account(
    State(state): State<Arc<AppState>>,
    Path(id): Path<String>,
    payload: Option<Json<EbSyncInput>>,
) -> AppResult<Json<Value>> {
    let (provider, uid, name, creds) = {
        let conn = state.conn()?;
        let is_paused: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM account_external_links WHERE provider = 'enablebanking' AND account_id = ?1 AND is_active = 0",
                [&id],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if is_paused > 0 {
            return Err(AppError::bad_request("Sync is paused for this account. Resume it in Connections to sync."));
        }
        // Resolve mapped Enable Banking UID first, falling back to legacy account row.
        let linked: Option<(String, String)> = conn
            .query_row(
                "SELECT l.external_uid, a.name FROM account_external_links l JOIN accounts a ON a.id = l.account_id WHERE l.provider = 'enablebanking' AND l.account_id = ?1 AND l.is_active = 1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .ok();
        let (provider, uid, name) = if let Some((ext_uid, nm)) = linked {
            ("enablebanking".to_string(), ext_uid, nm)
        } else {
            conn.query_row(
                "SELECT provider, external_id, name FROM accounts WHERE id = ?1",
                [&id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .map_err(|_| AppError::not_found("Account not found"))?
        };
        if provider != "enablebanking" {
            return Err(AppError::bad_request("Single-account sync is only supported for linked Enable Banking accounts"));
        }
        let active_kr = state.active_keyring();
        let _ = reencrypt_legacy_vault_secrets(&conn, &state.keyring, &active_kr);
        let creds = load_enable_banking_creds(&conn, &active_kr)?;
        (provider, uid, name, creds)
    };
    let date_from = payload
        .and_then(|p| p.date_from.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| (chrono::Utc::now() - chrono::Duration::days(90)).format("%Y-%m-%d").to_string());
    let (txs, stats) = match eb_fetch_transactions_with_stats(&creds, &uid, Some(&date_from)).await {
        Ok(res) => res,
        Err(e) => {
            if let Ok(conn) = state.conn() {
                let _ = conn.execute(
                    "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES (?1, 'error', 0, ?2)",
                    params![provider, format!("{name}: {}", e.message)],
                );
            }
            return Err(e);
        }
    };
    let bals = eb_fetch_balances(&creds, &uid).await.unwrap_or_default();
    let (inserted, skipped) = {
        let conn = state.conn()?;
        let (ins, sk) = store_eb_transactions(&conn, &id, &txs)?;
        store_eb_balance(&conn, &id, &name, &bals)?;
        let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
        let _ = conn.execute(
            "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES (?1, 'success', ?2, ?3)",
            params![provider, ins as i64, format!("{name}: +{ins}/{sk} skipped ({})", stats.label())],
        );
        (ins, sk)
    };
    Ok(Json(json!({
        "status": "ok",
        "account_id": id,
        "account_name": name,
        "inserted": inserted,
        "skipped": skipped,
        "date_from": date_from,
    })))
}

/* ================= Rules CRUD + Preview ================= */

async fn list_rules(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let mut mstmt = conn.prepare("SELECT merchant_key, merchant_name, category_id, is_enabled FROM merchant_category_rules ORDER BY merchant_name")?;
    let merchant_rules: Vec<Value> = mstmt.query_map([], |r| {
        Ok(json!({
            "merchant_key": r.get::<_, String>(0)?,
            "merchant_name": r.get::<_, String>(1)?,
            "category_id": r.get::<_, String>(2)?,
            "is_enabled": r.get::<_, i64>(3)? != 0,
        }))
    })?.collect::<Result<_, _>>()?;

    let mut pstmt = conn.prepare("SELECT id, pattern, is_regex, category_id, is_enabled FROM category_pattern_rules ORDER BY id")?;
    let pattern_rules: Vec<Value> = pstmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "pattern": r.get::<_, String>(1)?,
            "is_regex": r.get::<_, i64>(2)? != 0,
            "category_id": r.get::<_, String>(3)?,
            "is_enabled": r.get::<_, i64>(4)? != 0,
        }))
    })?.collect::<Result<_, _>>()?;

    Ok(Json(json!({ "merchant_rules": merchant_rules, "pattern_rules": pattern_rules })))
}

#[derive(Deserialize)]
struct MerchantRuleInput { merchant_name: String, category_id: String }

async fn create_merchant_rule(State(state): State<Arc<AppState>>, Json(p): Json<MerchantRuleInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let key = normalize_key(&p.merchant_name);
    conn.execute(
        "INSERT OR REPLACE INTO merchant_category_rules(merchant_key, merchant_name, category_id, is_enabled) VALUES (?1, ?2, ?3, 1)",
        params![key, p.merchant_name.trim(), p.category_id],
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "merchant_key": key }))))
}

#[derive(Deserialize)]
struct ToggleInput { is_enabled: bool }

async fn toggle_merchant_rule(State(state): State<Arc<AppState>>, Path(key): Path<String>, Json(p): Json<ToggleInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("UPDATE merchant_category_rules SET is_enabled = ?1 WHERE merchant_key = ?2", params![if p.is_enabled { 1 } else { 0 }, key])?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_merchant_rule(State(state): State<Arc<AppState>>, Path(key): Path<String>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM merchant_category_rules WHERE merchant_key = ?1", [&key])?;
    Ok(Json(json!({ "deleted": key })))
}

#[derive(Deserialize)]
struct PatternRuleInput { pattern: String, is_regex: Option<bool>, category_id: String }

async fn create_pattern_rule(State(state): State<Arc<AppState>>, Json(p): Json<PatternRuleInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let key = normalize_key(&p.pattern);
    let is_re = p.is_regex.unwrap_or(false);
    conn.execute(
        "INSERT INTO category_pattern_rules(pattern, pattern_key, is_regex, category_id, is_enabled) VALUES (?1, ?2, ?3, ?4, 1)",
        params![p.pattern.trim(), key, if is_re { 1 } else { 0 }, p.category_id],
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "id": conn.last_insert_rowid() }))))
}

#[derive(Deserialize)]
struct PreviewPatternInput { pattern: String, is_regex: Option<bool> }

async fn preview_pattern_rule(State(state): State<Arc<AppState>>, Json(p): Json<PreviewPatternInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let hits = count_pattern_hits(&conn, &p.pattern, p.is_regex.unwrap_or(false))?;
    Ok(Json(json!({ "pattern": p.pattern, "match_count": hits })))
}

async fn toggle_pattern_rule(State(state): State<Arc<AppState>>, Path(id): Path<i64>, Json(p): Json<ToggleInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("UPDATE category_pattern_rules SET is_enabled = ?1 WHERE id = ?2", params![if p.is_enabled { 1 } else { 0 }, id])?;
    Ok(Json(json!({ "ok": true })))
}

async fn delete_pattern_rule(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM category_pattern_rules WHERE id = ?1", [id])?;
    Ok(Json(json!({ "deleted": id })))
}

/* ================= Events / Trips ================= */

async fn list_events(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT e.id, e.name, e.date_from, e.date_to, e.color, e.is_completed,
                COUNT(t.id) AS tx_count,
                COALESCE(SUM(CASE WHEN t.amount < 0 THEN -t.amount ELSE 0 END), 0) AS total_spend
         FROM events e
         LEFT JOIN transactions t ON t.event_id = e.id
         GROUP BY e.id ORDER BY e.date_from DESC",
    )?;
    let rows = stmt.query_map([], |r| {
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "name": r.get::<_, String>(1)?,
            "date_from": r.get::<_, String>(2)?,
            "date_to": r.get::<_, String>(3)?,
            "color": r.get::<_, String>(4)?,
            "is_completed": r.get::<_, i64>(5)? != 0,
            "transaction_count": r.get::<_, i64>(6)?,
            "total_spend": r.get::<_, f64>(7)?,
        }))
    })?.collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct EventInput { name: String, date_from: String, date_to: String, color: Option<String> }

async fn create_event(State(state): State<Arc<AppState>>, Json(p): Json<EventInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let color = p.color.unwrap_or_else(|| "#1d4ed8".into());
    conn.execute("INSERT INTO events(name, date_from, date_to, color) VALUES (?1, ?2, ?3, ?4)", params![p.name.trim(), p.date_from, p.date_to, color])?;
    Ok((StatusCode::CREATED, Json(json!({ "id": conn.last_insert_rowid(), "name": p.name.trim() }))))
}

async fn get_event_detail(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let (name, from, to, color, done): (String, String, String, String, i64) = conn.query_row(
        "SELECT name, date_from, date_to, color, is_completed FROM events WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
    )?;
    let mut stmt = conn.prepare(
        "SELECT id, booked_at, merchant_name, amount, currency, event_id FROM transactions WHERE amount < 0 ORDER BY booked_at DESC LIMIT 200",
    )?;
    let txs: Vec<Value> = stmt.query_map([], |r| {
        let ev_id: Option<i64> = r.get(5)?;
        let booked: String = r.get(1)?;
        Ok(json!({
            "id": r.get::<_, i64>(0)?,
            "booked_at": booked,
            "merchant_name": r.get::<_, String>(2)?,
            "amount": r.get::<_, f64>(3)?,
            "currency": r.get::<_, String>(4)?,
            "selected": ev_id == Some(id),
            "in_trip_dates": booked >= from && booked <= to,
        }))
    })?.collect::<Result<_, _>>()?;
    Ok(Json(json!({
        "event": { "id": id, "name": name, "date_from": from, "date_to": to, "color": color, "is_completed": done != 0 },
        "transactions": txs,
    })))
}

async fn complete_event(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("UPDATE events SET is_completed = 1 WHERE id = ?1", [id])?;
    Ok(Json(json!({ "completed": true })))
}

async fn delete_event(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM events WHERE id = ?1", [id])?;
    Ok(Json(json!({ "deleted": id })))
}

#[derive(Deserialize)]
struct SetEventTxInput { transaction_ids: Vec<i64> }

async fn set_event_transactions(State(state): State<Arc<AppState>>, Path(id): Path<i64>, Json(p): Json<SetEventTxInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("UPDATE transactions SET event_id = NULL WHERE event_id = ?1", [id])?;
    for tid in &p.transaction_ids {
        conn.execute("UPDATE transactions SET event_id = ?1 WHERE id = ?2", params![id, tid])?;
    }
    Ok(Json(json!({ "event_id": id, "assigned": p.transaction_ids.len() })))
}

async fn download_event_pdf(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Response> {
    let conn = state.conn()?;
    let (filename, pdf_bytes) = generate_trip_pdf(&conn, id)?;
    let disp = format!("attachment; filename=\"{filename}\"");
    let res = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "application/pdf")
        .header(header::CONTENT_DISPOSITION, disp)
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(pdf_bytes))
        .map_err(|e| AppError::internal(format!("pdf response error: {e}")))?;
    Ok(res)
}

/* ================= Savings Goals / Sinking Funds (小金库) ================= */

pub fn compute_goal_pace(remaining: f64, target_date: &str, today: chrono::NaiveDate) -> (Option<i64>, Option<f64>) {
    if remaining <= 0.0 || target_date.trim().is_empty() {
        return (None, None);
    }
    let Ok(due) = chrono::NaiveDate::parse_from_str(target_date.trim(), "%Y-%m-%d") else {
        return (None, None);
    };
    let days = (due - today).num_days();
    if days <= 0 {
        return (Some(0), Some(remaining));
    }
    let months = ((days as f64) / 30.4375).ceil().max(1.0) as i64;
    let monthly = ((remaining / months as f64) * 100.0).ceil() / 100.0;
    (Some(months), Some(monthly))
}

fn fixed_costs_today(conn: &Connection) -> AppResult<Json<Value>> {
    Ok(Json(fixed_costs::overview(conn, chrono::Local::now().date_naive())?))
}

async fn get_fixed_costs(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    fixed_costs_today(&state.conn()?)
}

async fn add_fixed_cost(State(state): State<Arc<AppState>>, Json(p): Json<FixedCost>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    fixed_costs::save(&conn, None, &p)?;
    fixed_costs_today(&conn)
}

async fn update_fixed_cost(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<FixedCost>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    fixed_costs::save(&conn, Some(id), &p)?;
    fixed_costs_today(&conn)
}

async fn remove_fixed_cost(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    fixed_costs::remove(&conn, id)?;
    fixed_costs_today(&conn)
}

async fn get_cash(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    Ok(Json(cash::overview(&state.conn()?, chrono::Local::now().date_naive())?))
}

async fn add_cash_entry(State(state): State<Arc<AppState>>, Json(p): Json<CashEntry>) -> AppResult<Json<Value>> {
    let (conn, today) = (state.conn()?, chrono::Local::now().date_naive());
    cash::add_entry(&conn, &p, today)?;
    Ok(Json(cash::overview(&conn, today)?))
}

#[derive(Deserialize)]
struct CashMatchInput {
    transaction_id: i64,
}

async fn match_cash_entry(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<CashMatchInput>,
) -> AppResult<Json<Value>> {
    let (conn, today) = (state.conn()?, chrono::Local::now().date_naive());
    cash::confirm_match(&conn, id, p.transaction_id, today)?;
    Ok(Json(cash::overview(&conn, today)?))
}

async fn get_salary_plan(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    Ok(Json(salary_plan::overview(&state.conn()?, chrono::Local::now().date_naive())?))
}

async fn update_salary_plan(
    State(state): State<Arc<AppState>>,
    Json(p): Json<SalaryPlan>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    salary_plan::save(&conn, &p)?;
    Ok(Json(salary_plan::overview(&conn, chrono::Local::now().date_naive())?))
}

async fn list_goals(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let today = chrono::Utc::now().date_naive();

    let mut estmt = conn.prepare(
        "SELECT id, goal_id, entry_date, amount, note FROM savings_goal_entries ORDER BY entry_date DESC, id DESC LIMIT 200",
    )?;
    let mut entries_map: HashMap<i64, Vec<Value>> = HashMap::new();
    for e in estmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(1)?,
            json!({
                "id": r.get::<_, i64>(0)?,
                "entry_date": r.get::<_, String>(2)?,
                "amount": r.get::<_, f64>(3)?,
                "note": r.get::<_, String>(4)?,
            }),
        ))
    })? {
        let (gid, v) = e?;
        entries_map.entry(gid).or_default().push(v);
    }

    let mut stmt = conn.prepare(
        "SELECT id, name, target_amount, current_amount, target_date, color, note, is_archived
         FROM savings_goals
         ORDER BY is_archived ASC, CASE WHEN target_date = '' THEN 1 ELSE 0 END, target_date ASC, id DESC",
    )?;
    let mut total_saved = 0.0;
    let mut total_target = 0.0;
    let mut monthly_pace_total = 0.0;

    let goals: Vec<Value> = stmt
        .query_map([], |r| {
            let id: i64 = r.get(0)?;
            let name: String = r.get(1)?;
            let target: f64 = r.get(2)?;
            let current: f64 = r.get(3)?;
            let target_date: String = r.get(4)?;
            let color: String = r.get(5)?;
            let note: String = r.get(6)?;
            let archived = r.get::<_, i64>(7)? != 0;
            Ok((id, name, target, current, target_date, color, note, archived))
        })?
        .collect::<Result<Vec<_>, _>>()?
        .into_iter()
        .map(|(id, name, target, current, target_date, color, note, archived)| {
            let remaining = (target - current).max(0.0);
            let progress_pct = if target > 0.0 {
                ((current / target) * 100.0).min(100.0)
            } else {
                0.0
            };
            let (months_left, suggested_monthly) = compute_goal_pace(remaining, &target_date, today);
            if !archived {
                total_saved += current;
                total_target += target;
                if let Some(m) = suggested_monthly {
                    monthly_pace_total += m;
                }
            }
            json!({
                "id": id,
                "name": name,
                "target_amount": target,
                "current_amount": current,
                "remaining_amount": remaining,
                "progress_pct": progress_pct,
                "target_date": target_date,
                "months_left": months_left,
                "suggested_monthly": suggested_monthly,
                "color": color,
                "note": note,
                "is_archived": archived,
                "entries": entries_map.get(&id).cloned().unwrap_or_default().into_iter().take(10).collect::<Vec<_>>(),
            })
        })
        .collect();

    Ok(Json(json!({
        "goals": goals,
        "summary": {
            "total_saved": total_saved,
            "total_target": total_target,
            "monthly_pace_total": monthly_pace_total,
            "goal_count": goals.iter().filter(|g| !g["is_archived"].as_bool().unwrap_or(false)).count(),
        }
    })))
}

#[derive(Deserialize)]
struct GoalInput {
    name: String,
    target_amount: f64,
    initial_amount: Option<f64>,
    target_date: Option<String>,
    color: Option<String>,
    note: Option<String>,
    is_archived: Option<bool>,
}

async fn create_goal(
    State(state): State<Arc<AppState>>,
    Json(p): Json<GoalInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Goal name is required"));
    }
    if p.target_amount <= 0.0 {
        return Err(AppError::bad_request("Target amount must be positive"));
    }
    let initial = p.initial_amount.unwrap_or(0.0).max(0.0);
    let target_date = p.target_date.unwrap_or_default().trim().to_string();
    if !target_date.is_empty() && chrono::NaiveDate::parse_from_str(&target_date, "%Y-%m-%d").is_err() {
        return Err(AppError::bad_request("target_date must be YYYY-MM-DD"));
    }
    let color = p.color.unwrap_or_else(|| "#1d4ed8".into());
    let note = p.note.unwrap_or_default().trim().to_string();

    let mut conn = state.conn()?;
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO savings_goals(name, target_amount, current_amount, target_date, color, note)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![name, p.target_amount, initial, target_date, color, note],
    )?;
    let id = tx.last_insert_rowid();
    if initial > 0.0 {
        let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
        tx.execute(
            "INSERT INTO savings_goal_entries(goal_id, entry_date, amount, note) VALUES (?1, ?2, ?3, 'Initial deposit')",
            params![id, today, initial],
        )?;
    }
    tx.commit()?;
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "name": name }))))
}

async fn update_goal(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<GoalInput>,
) -> AppResult<Json<Value>> {
    if p.target_amount <= 0.0 {
        return Err(AppError::bad_request("Target amount must be positive"));
    }
    let target_date = p.target_date.unwrap_or_default().trim().to_string();
    if !target_date.is_empty() && chrono::NaiveDate::parse_from_str(&target_date, "%Y-%m-%d").is_err() {
        return Err(AppError::bad_request("target_date must be YYYY-MM-DD"));
    }
    let conn = state.conn()?;
    let updated = conn.execute(
        "UPDATE savings_goals SET name = ?1, target_amount = ?2, target_date = ?3, color = ?4, note = ?5, is_archived = ?6, updated_at = CURRENT_TIMESTAMP WHERE id = ?7",
        params![
            p.name.trim(),
            p.target_amount,
            target_date,
            p.color.unwrap_or_else(|| "#1d4ed8".into()),
            p.note.unwrap_or_default().trim(),
            if p.is_archived.unwrap_or(false) { 1 } else { 0 },
            id
        ],
    )?;
    if updated == 0 {
        return Err(AppError::not_found("Savings goal not found"));
    }
    Ok(Json(json!({ "updated": id })))
}

async fn delete_goal(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM savings_goals WHERE id = ?1", [id])?;
    Ok(Json(json!({ "deleted": id })))
}

#[derive(Deserialize)]
struct GoalEntryInput {
    amount: f64,
    entry_date: Option<String>,
    note: Option<String>,
}

async fn add_goal_entry(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<GoalEntryInput>,
) -> AppResult<Json<Value>> {
    if p.amount.abs() < 0.01 {
        return Err(AppError::bad_request("Amount must be non-zero"));
    }
    let date = p
        .entry_date
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    let mut conn = state.conn()?;
    let tx = conn.transaction()?;
    let current: f64 = tx
        .query_row("SELECT current_amount FROM savings_goals WHERE id = ?1", [id], |r| r.get(0))
        .map_err(|_| AppError::not_found("Savings goal not found"))?;
    let next_amount = current + p.amount;
    if next_amount < -0.005 {
        return Err(AppError::bad_request(format!(
            "Cannot withdraw more than current balance ({current:.2})"
        )));
    }
    let clamped = next_amount.max(0.0);
    tx.execute(
        "UPDATE savings_goals SET current_amount = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![clamped, id],
    )?;
    tx.execute(
        "INSERT INTO savings_goal_entries(goal_id, entry_date, amount, note) VALUES (?1, ?2, ?3, ?4)",
        params![id, date, p.amount, p.note.unwrap_or_default().trim()],
    )?;
    tx.commit()?;
    Ok(Json(json!({ "goal_id": id, "current_amount": clamped })))
}

/* ================= P0 Wealth Routes ================= */

async fn get_wealth(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let d = wealth_dashboard(&conn)?;
    Ok(Json(serde_json::to_value(d)?))
}

#[derive(Deserialize)]
struct PositionInput {
    symbol: String,
    name: String,
    asset_class: String,
    account_name: String,
    quantity: f64,
    avg_cost: f64,
    current_price: f64,
    currency: Option<String>,
}

async fn create_position(State(state): State<Arc<AppState>>, Json(p): Json<PositionInput>) -> AppResult<(StatusCode, Json<Value>)> {
    if p.quantity < 0.0 || p.current_price < 0.0 {
        return Err(AppError::bad_request("Quantity and price cannot be negative"));
    }
    let conn = state.conn()?;
    let sym = p.symbol.trim().to_uppercase();
    let cur = p.currency.unwrap_or_else(|| "EUR".into()).to_uppercase();
    conn.execute(
        "INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![sym, p.name.trim(), p.asset_class, p.account_name.trim(), p.quantity, p.avg_cost, p.current_price, cur],
    )?;
    let id = conn.last_insert_rowid();
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "symbol": sym }))))
}

async fn update_position(State(state): State<Arc<AppState>>, Path(id): Path<i64>, Json(p): Json<PositionInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute(
        "UPDATE portfolio_positions SET symbol=?1, name=?2, asset_class=?3, account_name=?4, quantity=?5, avg_cost=?6, current_price=?7, currency=?8, updated_at=CURRENT_TIMESTAMP WHERE id=?9",
        params![p.symbol.trim().to_uppercase(), p.name.trim(), p.asset_class, p.account_name.trim(), p.quantity, p.avg_cost, p.current_price, p.currency.unwrap_or_else(|| "EUR".into()).to_uppercase(), id],
    )?;
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok(Json(json!({ "updated": id })))
}

async fn delete_position(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM portfolio_positions WHERE id = ?1", [id])?;
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok(Json(json!({ "deleted": id })))
}

#[derive(Deserialize)]
struct LiabilityInput {
    name: String,
    liability_type: String,
    balance: f64,
    apr: Option<f64>,
    monthly_payment: Option<f64>,
    currency: Option<String>,
}

async fn create_liability(State(state): State<Arc<AppState>>, Json(p): Json<LiabilityInput>) -> AppResult<(StatusCode, Json<Value>)> {
    if p.balance < 0.0 {
        return Err(AppError::bad_request("Liability balance must be non-negative"));
    }
    let conn = state.conn()?;
    let cur = p.currency.unwrap_or_else(|| "EUR".into()).to_uppercase();
    conn.execute(
        "INSERT INTO liabilities(name, liability_type, balance, apr, monthly_payment, currency) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![p.name.trim(), p.liability_type, p.balance, p.apr.unwrap_or(0.0), p.monthly_payment.unwrap_or(0.0), cur],
    )?;
    let id = conn.last_insert_rowid();
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok((StatusCode::CREATED, Json(json!({ "id": id }))))
}

async fn delete_liability(State(state): State<Arc<AppState>>, Path(id): Path<i64>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM liabilities WHERE id = ?1", [id])?;
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok(Json(json!({ "deleted": id })))
}

async fn save_targets(State(state): State<Arc<AppState>>, Json(targets): Json<HashMap<String, f64>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    for (cls, pct) in targets {
        conn.execute(
            "INSERT OR REPLACE INTO allocation_targets(asset_class, target_pct) VALUES (?1, ?2)",
            params![cls, pct.clamp(0.0, 100.0)],
        )?;
    }
    Ok(Json(json!({ "saved": true })))
}

#[derive(Deserialize)]
struct AssetClassInput {
    name: String,
    color: Option<String>,
}

async fn create_asset_class(State(state): State<Arc<AppState>>, Json(p): Json<AssetClassInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let name = p.name.trim();
    if name.is_empty() {
        return Err(AppError::bad_request("Asset class name is required"));
    }
    if name.len() > 32 {
        return Err(AppError::bad_request("Asset class name must be 32 characters or fewer"));
    }
    let color = p.color.as_deref().map(str::trim).filter(|s| !s.is_empty()).unwrap_or("#0f766e");
    let conn = state.conn()?;
    let exists: i64 = conn
        .query_row("SELECT COUNT(1) FROM asset_classes WHERE lower(name) = lower(?1)", [name], |r| r.get(0))
        .unwrap_or(0);
    if exists > 0 {
        return Err(AppError::bad_request("Asset class already exists"));
    }
    let max_order: i64 = conn
        .query_row("SELECT COALESCE(MAX(sort_order), 20) FROM asset_classes", [], |r| r.get(0))
        .unwrap_or(20);
    conn.execute(
        "INSERT INTO asset_classes(name, color, sort_order, is_system) VALUES (?1, ?2, ?3, 0)",
        params![name, color, max_order + 10],
    )?;
    let _ = conn.execute(
        "INSERT OR IGNORE INTO allocation_targets(asset_class, target_pct) VALUES (?1, 0.0)",
        [name],
    );
    Ok((StatusCode::CREATED, Json(json!({ "name": name, "color": color, "is_system": false }))))
}

async fn delete_asset_class(State(state): State<Arc<AppState>>, Path(name): Path<String>) -> AppResult<Json<Value>> {
    let trimmed = name.trim();
    if trimmed.eq_ignore_ascii_case("cash") || trimmed.eq_ignore_ascii_case("stock") {
        return Err(AppError::bad_request("Default asset classes (Cash, Stock) cannot be deleted"));
    }
    let conn = state.conn()?;
    conn.execute("UPDATE portfolio_positions SET asset_class = 'Stock' WHERE lower(asset_class) = lower(?1)", [trimmed])?;
    conn.execute("DELETE FROM asset_class_overrides WHERE lower(asset_class) = lower(?1)", [trimmed])?;
    conn.execute("DELETE FROM allocation_targets WHERE lower(asset_class) = lower(?1)", [trimmed])?;
    conn.execute("DELETE FROM asset_classes WHERE lower(name) = lower(?1) AND is_system = 0", [trimmed])?;
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok(Json(json!({ "deleted": trimmed })))
}

#[derive(Deserialize)]
struct PositionClassInput {
    asset_class: String,
}

async fn update_position_class(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<PositionClassInput>,
) -> AppResult<Json<Value>> {
    let cls = p.asset_class.trim();
    if cls.is_empty() || cls.eq_ignore_ascii_case("cash") {
        return Err(AppError::bad_request("Choose a valid investment asset class"));
    }
    let conn = state.conn()?;
    let symbol: String = conn.query_row("SELECT symbol FROM portfolio_positions WHERE id = ?1", [id], |r| r.get(0))?;
    conn.execute(
        "UPDATE portfolio_positions SET asset_class = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
        params![cls, id],
    )?;
    conn.execute(
        "INSERT OR REPLACE INTO asset_class_overrides(symbol, asset_class) VALUES (?1, ?2)",
        params![symbol.to_uppercase(), cls],
    )?;
    let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
    Ok(Json(json!({ "id": id, "symbol": symbol, "asset_class": cls })))
}

#[derive(Deserialize)]
struct CashSnapshotInput { account_name: String, snapshot_date: String, balance: f64, currency: Option<String> }

async fn create_cash_snapshot(State(state): State<Arc<AppState>>, Json(p): Json<CashSnapshotInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let cur = p.currency.unwrap_or_else(|| "EUR".into()).to_uppercase();
    let acct_id = format!("cash-{}", stable_slug(&p.account_name, "acct"));
    conn.execute(
        "INSERT OR IGNORE INTO accounts(id, provider, external_id, name, currency, account_type) VALUES (?1, 'manual_cash', ?2, ?3, ?4, 'cash')",
        params![acct_id, acct_id, p.account_name.trim(), cur],
    )?;
    conn.execute(
        "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider) VALUES (?1, ?2, ?3, ?4, ?5, 'manual_cash')",
        params![acct_id, p.account_name.trim(), p.snapshot_date, p.balance, cur],
    )?;
    let _ = record_net_worth_snapshot(&conn, &p.snapshot_date);
    Ok((StatusCode::CREATED, Json(json!({ "id": conn.last_insert_rowid() }))))
}

async fn take_wealth_snapshot(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let snap = record_net_worth_snapshot(&conn, &today)?;
    Ok(Json(serde_json::to_value(snap)?))
}

#[derive(Deserialize)]
struct FxInput { rate_date: Option<String>, from_currency: String, to_currency: Option<String>, rate: f64 }

async fn upsert_fx_rate(State(state): State<Arc<AppState>>, Json(p): Json<FxInput>) -> AppResult<Json<Value>> {
    if p.rate <= 0.0 {
        return Err(AppError::bad_request("FX rate must be positive"));
    }
    let conn = state.conn()?;
    let d = p.rate_date.unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    conn.execute(
        "INSERT OR REPLACE INTO fx_rates(rate_date, from_currency, to_currency, rate, source) VALUES (?1, ?2, ?3, ?4, 'manual')",
        params![d, p.from_currency.to_uppercase(), p.to_currency.unwrap_or_else(|| "EUR".into()).to_uppercase(), p.rate],
    )?;
    Ok(Json(json!({ "saved": true })))
}

async fn sync_ecb(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let xml = fetch_ecb_xml(&state.config.ecb_fx_url).await?;
    let conn = state.conn()?;
    let count = store_ecb_xml(&conn, &xml)?;
    let _ = conn.execute(
        "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('ecb_fx', 'success', ?1, 'Manual FX refresh')",
        params![count as i64],
    );
    Ok(Json(json!({ "synced": count })))
}

#[derive(Deserialize)]
struct InvEventInput {
    event_date: String,
    broker: String,
    event_type: String,
    symbol: String,
    quantity: f64,
    unit_price: f64,
    fee: Option<f64>,
    withholding_tax: Option<f64>,
    currency: Option<String>,
    fx_rate_to_base: Option<f64>,
    notes: Option<String>,
}

async fn create_investment_event(State(state): State<Arc<AppState>>, Json(p): Json<InvEventInput>) -> AppResult<(StatusCode, Json<Value>)> {
    let conn = state.conn()?;
    let cur = p.currency.unwrap_or_else(|| "EUR".into()).to_uppercase();
    let fx = p.fx_rate_to_base.unwrap_or_else(|| crate::wealth::latest_fx_rate(&conn, &cur, "EUR"));
    conn.execute(
        "INSERT INTO investment_events(event_date, broker, event_type, symbol, quantity, unit_price, fee, withholding_tax, currency, fx_rate_to_base, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            p.event_date, p.broker.trim(), p.event_type, p.symbol.trim().to_uppercase(),
            p.quantity, p.unit_price, p.fee.unwrap_or(0.0), p.withholding_tax.unwrap_or(0.0),
            cur, fx, p.notes.unwrap_or_default()
        ],
    )?;
    Ok((StatusCode::CREATED, Json(json!({ "id": conn.last_insert_rowid() }))))
}

async fn get_investments_trends(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let range = q.get("range").map(|s| s.as_str()).unwrap_or("1m");
    Ok(Json(crate::wealth::investments_trends(&conn, range)?))
}

async fn get_tax_summary(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let year: i32 = q
        .get("year")
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y").to_string().parse().unwrap_or(2026));
    let summary = compute_yearly_tax_summary(&conn, year)?;
    Ok(Json(serde_json::to_value(summary)?))
}

/* ================= MCP Server Control & Encrypted Credentials ================= */

async fn get_mcp_status(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::forbidden(
            "MCP server settings can only be viewed and changed locally on the host computer",
        ));
    }
    let status = state.mcp_manager.status(false);
    Ok(Json(serde_json::to_value(status)?))
}

#[derive(Deserialize)]
struct McpSettingsInput {
    enabled: bool,
    port: Option<u16>,
    allow_raw_transactions: Option<bool>,
    allow_write: Option<bool>,
    allow_external_assets: Option<bool>,
    enabled_tools: Option<Vec<String>>,
}

async fn update_mcp_settings(
    State(state): State<Arc<AppState>>,
    headers: axum::http::HeaderMap,
    Json(p): Json<McpSettingsInput>,
) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::forbidden(
            "MCP server settings can only be changed locally on the host computer",
        ));
    }
    let active_user_id = current_session_token_from_headers(&headers)
        .and_then(|tok| {
            let conn = state.auth_conn().ok()?;
            validate_session(&conn, &tok).map(|s| s.id)
        });
    let current = state.mcp_manager.saved_settings();
    let lan_port = state.lan_manager.saved_settings().port;
    let tools_arg = p.enabled_tools.or_else(|| current.enabled_tools.clone());
    let (status, new_token) = state
        .mcp_manager
        .apply_with_tools(
            p.enabled,
            p.port.unwrap_or(current.port),
            p.allow_raw_transactions.unwrap_or(current.allow_raw_transactions),
            p.allow_write.unwrap_or(current.allow_write),
            p.allow_external_assets.unwrap_or(current.allow_external_assets),
            tools_arg,
            active_user_id,
            lan_port,
        )
        .await?;
    let mut val = serde_json::to_value(status)?;
    if let Some(tok) = new_token {
        val["new_token"] = json!(tok);
    }
    Ok(Json(val))
}

async fn list_mcp_external_assets(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::forbidden(
            "External assets management is only available locally on the host computer",
        ));
    }
    let conn = state.conn()?;
    let label = q.get("source_label").map(|s| s.trim()).filter(|s| !s.is_empty());
    let acct = q.get("account_name").map(|s| s.trim()).filter(|s| !s.is_empty());
    let res = crate::mcp::query_external_assets_filtered(&conn, label, acct)?;
    Ok(Json(res))
}

async fn clear_mcp_external_assets(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::forbidden(
            "External assets management is only available locally on the host computer",
        ));
    }
    let conn = state.conn()?;
    let label = q.get("source_label").map(|s| s.trim()).filter(|s| !s.is_empty());
    let acct = q.get("account_name").map(|s| s.trim()).filter(|s| !s.is_empty());
    let deleted = crate::mcp::delete_external_assets_filtered(&conn, label, acct)?;
    Ok(Json(json!({ "cleared": deleted, "source_label": label, "account_name": acct })))
}

async fn rotate_mcp_token(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    if state.is_lan_listener {
        return Err(AppError::forbidden(
            "MCP access tokens can only be rotated locally on the host computer",
        ));
    }
    let (status, new_token) = state.mcp_manager.rotate_token()?;
    let mut val = serde_json::to_value(status)?;
    val["new_token"] = json!(new_token);
    Ok(Json(val))
}

fn current_session_token_from_headers(headers: &axum::http::HeaderMap) -> Option<String> {
    if let Some(tok) = headers.get("x-session-token").and_then(|v| v.to_str().ok()) {
        if !tok.trim().is_empty() {
            return Some(tok.trim().to_string());
        }
    }
    let cookie_hdr = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in cookie_hdr.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        if kv.next()? == SESSION_COOKIE_NAME {
            let v = kv.next()?.trim();
            if !v.is_empty() {
                return Some(v.to_string());
            }
        }
    }
    None
}

async fn get_settings(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let (base, start_day, tol): (String, i64, f64) = conn.query_row(
        "SELECT base_currency, month_start_day, recurring_tolerance_pct FROM user_settings WHERE id = 1",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    Ok(Json(json!({
        "base_currency": base,
        "month_start_day": start_day,
        "recurring_tolerance_pct": tol,
    })))
}

#[derive(Deserialize)]
struct SettingsInput {
    base_currency: Option<String>,
    month_start_day: Option<i64>,
    recurring_tolerance_pct: Option<f64>,
}

async fn update_settings(State(state): State<Arc<AppState>>, Json(p): Json<SettingsInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    if let Some(c) = p.base_currency {
        conn.execute("UPDATE user_settings SET base_currency = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1", [c.to_uppercase()])?;
    }
    if let Some(d) = p.month_start_day {
        conn.execute("UPDATE user_settings SET month_start_day = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1", [d.clamp(1, 28)])?;
    }
    if let Some(t) = p.recurring_tolerance_pct {
        conn.execute("UPDATE user_settings SET recurring_tolerance_pct = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1", [t.clamp(1.0, 50.0)])?;
    }
    Ok(Json(json!({ "saved": true })))
}

async fn list_credentials(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT provider, application_id, private_key_pem, public_key, secret_key, environment FROM integration_credentials",
    )?;
    let rows = stmt
        .query_map([], |r| {
            let provider: String = r.get(0)?;
            let mask_col = |col: &str, val: Option<String>| -> (bool, String) {
                match val.as_deref() {
                    Some(s) if !s.is_empty() => {
                        let aad = format!("integration_credentials:{col}:{provider}");
                        match state.active_keyring().decrypt(s, &aad) {
                            Ok(pt) => (!pt.is_empty(), mask_secret(&pt)),
                            Err(_) => (true, "••••(locked)".into()),
                        }
                    }
                    _ => (false, String::new()),
                }
            };
            let (has_app, app_masked) = mask_col("application_id", r.get(1)?);
            let (has_pem, _) = mask_col("private_key_pem", r.get(2)?);
            let (has_pub, pub_masked) = mask_col("public_key", r.get(3)?);
            let (has_sec, _) = mask_col("secret_key", r.get(4)?);
            Ok(json!({
                "provider": provider,
                "has_application_id": has_app,
                "application_id_masked": app_masked,
                "has_private_key": has_pem,
                "has_public_key": has_pub,
                "public_key_masked": pub_masked,
                "has_secret_key": has_sec,
                "environment": r.get::<_, Option<String>>(5)?.unwrap_or_default(),
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

#[derive(Deserialize)]
struct CredentialsInput {
    application_id: Option<String>,
    #[serde(alias = "passphrase")]
    private_key_pem: Option<String>,
    public_key: Option<String>,
    #[serde(alias = "user_key")]
    secret_key: Option<String>,
    environment: Option<String>,
    verify: Option<bool>,
    /// Turns the daily background refresh on or off while connecting (brokers).
    auto_sync: Option<bool>,
}

/// Checks credentials against the provider. For brokers the holdings read along the way are returned too.
async fn verify_provider_live(
    provider: &str,
    app_id: Option<&str>,
    pem: Option<&str>,
    pub_k: Option<&str>,
    sec_k: Option<&str>,
    env: Option<&str>,
) -> AppResult<(String, Option<BrokerData>)> {
    match provider {
        "enablebanking" => {
            let aid = app_id
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::bad_request("Enable Banking Application ID is required"))?;
            let pk = pem
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::bad_request("Enable Banking RSA private key (PEM) is required"))?;
            let creds = crate::integrations::EnableBankingCreds {
                app_id: aid.to_string().into(),
                pem: pk.to_string().into(),
            };
            let list = eb_list_aspsps(&creds, "NL", "personal").await?;
            let count = list.as_array().map(|a| a.len()).unwrap_or(0);
            Ok((format!("Verified with Enable Banking ({count} NL banks reachable)"), None))
        }
        _ => {
            let (id, name) = BROKERS
                .into_iter()
                .find(|b| b.0 == provider)
                .ok_or_else(|| AppError::bad_request(format!("Unknown provider: {provider}")))?;
            let (pub_label, sec_label) = match id {
                "etoro" => ("Public API key", "User key"),
                "okx" => ("API key", "secret key"),
                "bitvavo" => ("API key", "API secret"),
                _ => ("API key", "API secret key"),
            };
            let need = |v: Option<&str>, label: &str| {
                v.map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string().into())
                    .ok_or_else(|| AppError::bad_request(format!("{name} {label} is required")))
            };
            let environment = env.unwrap_or("real").trim().to_lowercase();
            if environment != "real" && environment != "demo" {
                return Err(AppError::bad_request(format!("{name} environment must be real or demo")));
            }
            let creds = crate::integrations::BrokerCreds {
                provider: id,
                public_key: need(pub_k, pub_label)?,
                user_key: need(sec_k, sec_label)?,
                passphrase: if id == "okx" { need(pem, "passphrase")? } else { String::new().into() },
                environment,
            };
            let data = fetch_broker_data(&creds).await?;
            Ok((format!("Verified with {name} ({} position(s) readable)", data.positions.len()), Some(data)))
        }
    }
}

async fn save_credentials(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    Json(p): Json<CredentialsInput>,
) -> AppResult<Json<Value>> {
    let should_verify = p.verify.unwrap_or(true);
    let keyring = state.active_keyring();

    // Load any existing decrypted credentials so editing a single field still verifies cleanly.
    let existing = {
        let conn = state.conn()?;
        let row: Option<(Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)> = conn
            .query_row(
                "SELECT application_id, private_key_pem, public_key, secret_key, environment
                 FROM integration_credentials WHERE provider = ?1",
                [&provider],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .ok();
        let dec = |col: &str, v: Option<String>| -> Option<String> {
            let s = v?;
            if s.trim().is_empty() {
                return None;
            }
            let aad = format!("integration_credentials:{col}:{provider}");
            keyring.decrypt(&s, &aad).ok().map(|z| z.to_string())
        };
        row.map(|(a, b, c, d, e)| (dec("application_id", a), dec("private_key_pem", b), dec("public_key", c), dec("secret_key", d), e))
    };

    let (ex_app, ex_pem, ex_pub, ex_sec, ex_env) = existing.unwrap_or((None, None, None, None, None));
    let pick = |new_v: &Option<String>, old_v: Option<String>| -> Option<String> {
        match new_v.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(s) => Some(s.to_string()),
            None => old_v,
        }
    };
    let eff_app = pick(&p.application_id, ex_app);
    let eff_pem = pick(&p.private_key_pem, ex_pem);
    let eff_pub = pick(&p.public_key, ex_pub);
    let eff_sec = pick(&p.secret_key, ex_sec);
    let eff_env = pick(&p.environment, ex_env);

    // Verify BEFORE writing to SQLite so broken credentials are never saved as connected!
    let verified = if should_verify && (provider == "enablebanking" || broker_name(&provider).is_some()) {
        Some(
            verify_provider_live(
                &provider,
                eff_app.as_deref(),
                eff_pem.as_deref(),
                eff_pub.as_deref(),
                eff_sec.as_deref(),
                eff_env.as_deref(),
            )
            .await?,
        )
    } else {
        None
    };
    let (verify_detail, data) = match verified {
        Some((detail, data)) => (Some(detail), data),
        None => (None, None),
    };
    if let Some(data) = &data {
        ensure_fx(&state, data).await;
    }

    let conn = state.conn()?;
    let enc = |col: &str, v: Option<&str>| -> AppResult<Option<String>> {
        match v {
            Some(s) if !s.trim().is_empty() => {
                let aad = format!("integration_credentials:{col}:{provider}");
                keyring.encrypt(s.trim(), &aad).map(Some).map_err(AppError::internal)
            }
            _ => Ok(None),
        }
    };
    let app_id = enc("application_id", p.application_id.as_deref())?;
    let pem = enc("private_key_pem", p.private_key_pem.as_deref())?;
    let pub_k = enc("public_key", p.public_key.as_deref())?;
    let sec_k = enc("secret_key", p.secret_key.as_deref())?;
    conn.execute(
        "INSERT INTO integration_credentials(provider, application_id, private_key_pem, public_key, secret_key, environment, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, CURRENT_TIMESTAMP)
         ON CONFLICT(provider) DO UPDATE SET
           application_id = coalesce(excluded.application_id, integration_credentials.application_id),
           private_key_pem = coalesce(excluded.private_key_pem, integration_credentials.private_key_pem),
           public_key = coalesce(excluded.public_key, integration_credentials.public_key),
           secret_key = coalesce(excluded.secret_key, integration_credentials.secret_key),
           environment = coalesce(excluded.environment, integration_credentials.environment),
           updated_at = CURRENT_TIMESTAMP",
        params![provider, app_id, pem, pub_k, sec_k, p.environment],
    )?;
    if let (Some(auto), Some(_)) = (p.auto_sync, broker_name(&provider)) {
        seed_default_integration_settings(&conn);
        conn.execute(
            "UPDATE integration_settings SET auto_sync_enabled = ?1, updated_at = CURRENT_TIMESTAMP WHERE provider = ?2",
            params![auto as i64, provider],
        )?;
    }
    // The keys are already saved, so a failure here is reported instead of undoing the connection.
    let (sync, sync_error) = match data.map(|data| store_broker_holdings(&conn, &provider, &data)) {
        Some(Ok(summary)) => (Some(summary), None),
        Some(Err(e)) => (None, Some(e.message)),
        None => (None, None),
    };
    Ok(Json(json!({
        "sync": sync,
        "sync_error": sync_error,
        "saved": true,
        "verified": verify_detail.is_some(),
        "detail": verify_detail.unwrap_or_default(),
        "provider": provider,
        "encrypted": "aes-256-gcm",
    })))
}

async fn verify_credentials(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
) -> AppResult<Json<Value>> {
    let keyring = state.active_keyring();
    let (detail, _) = match provider.as_str() {
        "enablebanking" => {
            let creds = {
                let conn = state.conn()?;
                load_enable_banking_creds(&conn, &keyring)?
            };
            verify_provider_live("enablebanking", Some(&creds.app_id), Some(&creds.pem), None, None, None).await?
        }
        other => {
            let (id, _) = BROKERS
                .into_iter()
                .find(|b| b.0 == other)
                .ok_or_else(|| AppError::bad_request(format!("Unknown provider: {other}")))?;
            let creds = {
                let conn = state.conn()?;
                load_broker_creds(&conn, &keyring, id)?
            };
            verify_provider_live(id, None, Some(&creds.passphrase), Some(&creds.public_key), Some(&creds.user_key), Some(&creds.environment)).await?
        }
    };
    Ok(Json(json!({ "verified": true, "provider": provider, "detail": detail })))
}

/* ================= CSV Import ================= */

#[derive(Deserialize)]
struct CsvPreviewInput { content: String, filename: Option<String> }

async fn csv_preview(Json(p): Json<CsvPreviewInput>) -> AppResult<Json<Value>> {
    let preview = preview_csv(&p.content, p.filename.as_deref().unwrap_or("import.csv"))?;
    Ok(Json(serde_json::to_value(preview)?))
}

#[derive(Deserialize)]
struct CsvCommitInput { account_name: String, content: String }

async fn csv_commit(State(state): State<Arc<AppState>>, Json(p): Json<CsvCommitInput>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let (imported, skipped) = commit_csv(&conn, &p.account_name, &p.content)?;
    Ok(Json(json!({ "imported": imported, "skipped_duplicates": skipped })))
}

#[derive(Deserialize)]
struct HoldingsImportInput {
    content: String,
    #[serde(default)]
    commit: bool,
}

/// Without `commit` this only shows what is in the file.
async fn import_holdings(State(state): State<Arc<AppState>>, Json(p): Json<HoldingsImportInput>) -> AppResult<Json<Value>> {
    let (provider, data) = crate::holdings_csv::parse_holdings(&p.content)?;
    let mut fx_missing = false;
    if p.commit {
        ensure_fx(&state, &data).await;
        fx_missing = store_broker_holdings(&state.conn()?, provider, &data)?["fx_missing"] == true;
    }
    Ok(Json(json!({ "broker": broker_name(provider), "positions": data.positions, "cash": data.cash, "committed": p.commit, "fx_missing": fx_missing })))
}

/* ================= Direct Integrations: Enable Banking & brokers ================= */

async fn get_integrations_status(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let active_kr = state.active_keyring();
    let _ = reencrypt_legacy_vault_secrets(&conn, &state.keyring, &active_kr);
    let mut overview = integration_overview(&conn, &active_kr)?;
    if let Some(obj) = overview.as_object_mut() {
        obj.insert("settings".into(), list_integration_settings(&conn));
    }
    Ok(Json(overview))
}

async fn get_integration_settings(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    Ok(Json(list_integration_settings(&conn)))
}

#[derive(Deserialize)]
struct IntegrationSettingInput {
    auto_sync_enabled: bool,
    interval_minutes: i64,
    lookback_days: Option<i64>,
}

/// Where the user creates API keys, as a link and a locally drawn QR code. Fixed public URLs only.
async fn get_key_page(Path(provider): Path<String>) -> AppResult<Json<Value>> {
    let url = match provider.as_str() {
        "etoro" => "https://www.etoro.com/settings/trade",
        "trading212" => "https://app.trading212.com/",
        "okx" => "https://my.okx.com/account/my-api",
        "bitvavo" => "https://account.bitvavo.com/user/api",
        "enablebanking" => "https://enablebanking.com/cp/applications",
        _ => return Err(AppError::not_found("Unsupported integration provider")),
    };
    Ok(Json(json!({ "url": url, "qr_svg": render_qr_svg(url)? })))
}

async fn update_integration_settings(
    State(state): State<Arc<AppState>>,
    Path(provider): Path<String>,
    Json(p): Json<IntegrationSettingInput>,
) -> AppResult<Json<Value>> {
    if !matches!(provider.as_str(), "ecb_fx" | "enablebanking") && broker_name(&provider).is_none() {
        return Err(AppError::bad_request("Unsupported integration provider"));
    }
    let conn = state.conn()?;
    seed_default_integration_settings(&conn);
    let interval = p.interval_minutes.clamp(5, 10080);
    let lookback = p.lookback_days.unwrap_or(if provider == "enablebanking" { 90 } else { 0 });
    let lookback = if provider == "enablebanking" { lookback.clamp(7, 365) } else { 0 };
    conn.execute(
        "INSERT INTO integration_settings(provider, auto_sync_enabled, interval_minutes, lookback_days, updated_at)
         VALUES (?1, ?2, ?3, ?4, CURRENT_TIMESTAMP)
         ON CONFLICT(provider) DO UPDATE SET
           auto_sync_enabled = excluded.auto_sync_enabled,
           interval_minutes = excluded.interval_minutes,
           lookback_days = excluded.lookback_days,
           updated_at = CURRENT_TIMESTAMP",
        params![provider, if p.auto_sync_enabled { 1 } else { 0 }, interval, lookback],
    )?;
    Ok(Json(json!({
        "provider": provider,
        "auto_sync_enabled": p.auto_sync_enabled,
        "interval_minutes": interval,
        "lookback_days": lookback,
    })))
}

async fn sync_all_integrations(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    if let Ok(conn) = state.conn() {
        let _ = reencrypt_legacy_vault_secrets(&conn, &state.keyring, &state.active_keyring());
    }
    // 1. ECB FX
    let ecb_result = match fetch_ecb_xml(&state.config.ecb_fx_url).await {
        Ok(xml) => match state.conn().and_then(|c| {
            let n = store_ecb_xml(&c, &xml)?;
            let _ = c.execute(
                "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('ecb_fx', 'success', ?1, 'Unified sync-all')",
                params![n as i64],
            );
            Ok(n)
        }) {
            Ok(n) => json!({ "status": "ok", "synced": n }),
            Err(e) => json!({ "status": "error", "error": e.message }),
        },
        Err(e) => json!({ "status": "error", "error": e.message }),
    };

    // 2. Enable Banking (only if configured & has active accounts)
    let eb_setup = state.conn().ok().and_then(|conn| {
        let creds = load_enable_banking_creds(&conn, &state.active_keyring()).ok()?;
        let lookback: i64 = conn
            .query_row(
                "SELECT lookback_days FROM integration_settings WHERE provider = 'enablebanking'",
                [],
                |r| r.get(0),
            )
            .unwrap_or(90);
        let accts = active_eb_sync_targets(&conn);
        if accts.is_empty() {
            None
        } else {
            Some((creds, accts, lookback.clamp(7, 365)))
        }
    });
    let eb_result = if let Some((creds, accts, lookback)) = eb_setup {
        let date_from = (chrono::Utc::now() - chrono::Duration::days(lookback))
            .format("%Y-%m-%d")
            .to_string();
        let mut ins_total = 0usize;
        let mut sk_total = 0usize;
        let mut errors: Vec<String> = Vec::new();
        let mut acct_summaries: Vec<String> = Vec::new();
        for (aid, uid, name) in accts {
            match eb_fetch_transactions_with_stats(&creds, &uid, Some(&date_from)).await {
                Ok((txs, stats)) => {
                    let bals = eb_fetch_balances(&creds, &uid).await.unwrap_or_default();
                    if let Ok(conn) = state.conn() {
                        match store_eb_transactions(&conn, &aid, &txs) {
                            Ok((ins, sk)) => {
                                ins_total += ins;
                                sk_total += sk;
                                acct_summaries.push(format!("{name}: +{ins}/{sk} skipped ({})", stats.label()));
                            }
                            Err(e) => errors.push(format!("{name}: {}", e.message)),
                        }
                        let _ = store_eb_balance(&conn, &aid, &name, &bals);
                    }
                }
                Err(e) => errors.push(format!("{name}: {}", e.message)),
            }
        }
        let mut detail = if acct_summaries.is_empty() {
            format!("sync-all from {date_from}, {sk_total} duplicates skipped")
        } else {
            format!("from {date_from} · {}", acct_summaries.join(" · "))
        };
        if !errors.is_empty() {
            detail = format!("{detail} · ERR: {}", errors.join("; "));
        }
        if let Ok(conn) = state.conn() {
            let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
            let _ = conn.execute(
                "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', ?1, ?2, ?3)",
                params![
                    if errors.is_empty() { "success" } else { "partial" },
                    ins_total as i64,
                    detail
                ],
            );
        }
        if errors.is_empty() {
            json!({ "status": "ok", "inserted": ins_total, "skipped": sk_total, "accounts": acct_summaries })
        } else {
            json!({ "status": "partial", "inserted": ins_total, "skipped": sk_total, "accounts": acct_summaries, "errors": errors })
        }
    } else {
        json!({ "status": "skipped", "reason": "not configured or no connected accounts" })
    };

    let mut results = json!({ "ecb_fx": ecb_result, "enablebanking": eb_result });
    // 3. Brokers (only if configured)
    for (provider, _) in BROKERS {
        let creds = state
            .conn()
            .ok()
            .and_then(|conn| load_broker_creds(&conn, &state.active_keyring(), provider).ok());
        results[provider] = if let Some(creds) = creds {
            match fetch_broker_data(&creds).await {
                Ok(data) => match state.conn().and_then(|c| replace_broker_data(&c, provider, &data)) {
                    Ok(n) => json!({ "status": "ok", "position_count": n }),
                    Err(e) => json!({ "status": "error", "error": e.message }),
                },
                Err(e) => json!({ "status": "error", "error": e.message }),
            }
        } else {
            json!({ "status": "skipped", "reason": "not configured" })
        };
    }

    Ok(Json(results))
}

async fn eb_aspsps(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let creds = {
        let conn = state.conn()?;
        load_enable_banking_creds(&conn, &state.active_keyring())?
    };
    let country = q.get("country").map(|s| s.as_str()).unwrap_or("NL");
    let psu = q.get("psu_type").map(|s| s.as_str()).unwrap_or("personal");
    let list = eb_list_aspsps(&creds, country, psu).await?;
    Ok(Json(list))
}

#[derive(Deserialize)]
struct EbAuthInput {
    aspsp_name: String,
    country: String,
    redirect_url: Option<String>,
    psu_type: Option<String>,
    valid_days: Option<i64>,
}

async fn eb_authorize(
    State(state): State<Arc<AppState>>,
    Json(p): Json<EbAuthInput>,
) -> AppResult<Json<Value>> {
    let creds = {
        let conn = state.conn()?;
        load_enable_banking_creds(&conn, &state.active_keyring())?
    };
    let redirect = p
        .redirect_url
        .unwrap_or_else(|| format!("http://{}:{}/callback", state.config.bind_host, state.config.port));
    let body = eb_start_auth(
        &creds,
        &p.aspsp_name,
        &p.country,
        &redirect,
        p.psu_type.as_deref().unwrap_or("personal"),
        p.valid_days.unwrap_or(89),
    )
    .await?;
    Ok(Json(body))
}

async fn eb_oauth_callback(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> Response {
    let Some(code) = q.get("code").filter(|s| !s.is_empty()) else {
        return axum::response::Redirect::temporary("/?cb=missing_code").into_response();
    };
    let keyring = state.active_keyring();
    let creds = match state.conn().and_then(|c| load_enable_banking_creds(&c, &keyring)) {
        Ok(c) => c,
        Err(_) => return axum::response::Redirect::temporary("/?cb=not_configured").into_response(),
    };
    let session = match eb_exchange_code(&creds, code).await {
        Ok(s) => s,
        Err(_) => return axum::response::Redirect::temporary("/?cb=exchange_failed").into_response(),
    };
    let mut pending_added = 0usize;
    if let Ok(conn) = state.conn() {
        if let Ok((_sid, linked, pending)) = store_eb_session_pending(&conn, &keyring, &session) {
            pending_added = pending;
            let _ = conn.execute(
                "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, ?2)",
                params![
                    (linked + pending) as i64,
                    format!("{linked} linked, {pending} awaiting account mapping")
                ],
            );
        }
    }
    if pending_added > 0 {
        return axum::response::Redirect::temporary("/?cb=review_accounts").into_response();
    }
    axum::response::Redirect::temporary("/?cb=connected").into_response()
}

#[derive(Deserialize)]
struct EbExchangeInput {
    code: Option<String>,
    callback_url: Option<String>,
}

/// Extracts an OAuth `code` from either a raw code string or a full callback URL.
pub fn extract_eb_code(raw_code: Option<&str>, raw_url: Option<&str>) -> Option<String> {
    if let Some(c) = raw_code.map(str::trim).filter(|s| !s.is_empty()) {
        if c.starts_with("http://") || c.starts_with("https://") {
            return extract_eb_code(None, Some(c));
        }
        return Some(c.to_string());
    }
    let url_str = raw_url.map(str::trim).filter(|s| !s.is_empty())?;
    let parsed = reqwest::Url::parse(url_str).ok()?;
    for (k, v) in parsed.query_pairs() {
        if k == "code" && !v.trim().is_empty() {
            return Some(v.trim().to_string());
        }
    }
    None
}

async fn eb_exchange_manual(
    State(state): State<Arc<AppState>>,
    Json(p): Json<EbExchangeInput>,
) -> AppResult<Json<Value>> {
    let code = extract_eb_code(p.code.as_deref(), p.callback_url.as_deref())
        .ok_or_else(|| AppError::bad_request("Missing authorization code (paste the code or full callback URL containing ?code=...)"))?;
    let keyring = state.active_keyring();
    let creds = {
        let conn = state.conn()?;
        load_enable_banking_creds(&conn, &keyring)?
    };
    let session = eb_exchange_code(&creds, &code).await?;
    let conn = state.conn()?;
    let (session_id, linked, pending) = store_eb_session_pending(&conn, &keyring, &session)?;
    let _ = conn.execute(
        "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, ?2)",
        params![
            (linked + pending) as i64,
            format!("{linked} linked, {pending} awaiting account mapping")
        ],
    );
    Ok(Json(json!({
        "connected": true,
        "session_id": session_id,
        "linked": linked,
        "pending": pending,
        "review_required": pending > 0,
        "zero_accounts": linked == 0 && pending == 0,
    })))
}

async fn eb_pending_accounts(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT external_uid, aspsp_name, account_name, iban_masked, currency, suggested_account_id, match_reason
         FROM pending_bank_accounts WHERE status = 'pending' ORDER BY id ASC",
    )?;
    let pending: Vec<Value> = stmt
        .query_map([], |r| {
            Ok(json!({
                "external_uid": r.get::<_, String>(0)?,
                "aspsp_name": r.get::<_, String>(1)?,
                "account_name": r.get::<_, String>(2)?,
                "iban_masked": r.get::<_, String>(3)?,
                "currency": r.get::<_, String>(4)?,
                "suggested_account_id": r.get::<_, Option<String>>(5)?,
                "match_reason": r.get::<_, String>(6)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    let mut astmt = conn.prepare(
        "SELECT id, name, currency, provider FROM accounts WHERE is_active = 1 AND provider != 'manual_cash' AND account_type != 'broker_cash' ORDER BY name ASC",
    )?;
    let local_accounts: Vec<Value> = astmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "currency": r.get::<_, String>(2)?,
                "provider": r.get::<_, String>(3)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(Json(json!({ "pending": pending, "local_accounts": local_accounts })))
}

#[derive(Deserialize)]
struct AccountMappingChoice {
    external_uid: String,
    action: String, // "link" | "create" | "skip"
    target_account_id: Option<String>,
    new_name: Option<String>,
}

#[derive(Deserialize)]
struct ConfirmMappingInput {
    mappings: Vec<AccountMappingChoice>,
    date_from: Option<String>,
}

async fn eb_confirm_mapping(
    State(state): State<Arc<AppState>>,
    Json(p): Json<ConfirmMappingInput>,
) -> AppResult<Json<Value>> {
    let mut to_sync: Vec<(String, String, String)> = Vec::new();
    let mut skipped_accounts = 0usize;
    {
        let conn = state.conn()?;
        for m in &p.mappings {
            let row: Option<(String, String, String, String)> = conn
                .query_row(
                    "SELECT aspsp_name, account_name, iban_masked, currency FROM pending_bank_accounts WHERE external_uid = ?1",
                    [&m.external_uid],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )
                .ok();
            let Some((aspsp, acc_name, iban_masked, currency)) = row else {
                continue;
            };
            match m.action.as_str() {
                "skip" => {
                    conn.execute(
                        "UPDATE pending_bank_accounts SET status = 'skipped' WHERE external_uid = ?1",
                        [&m.external_uid],
                    )?;
                    skipped_accounts += 1;
                }
                "link" => {
                    let target_id = m
                        .target_account_id
                        .as_deref()
                        .filter(|s| !s.trim().is_empty())
                        .ok_or_else(|| AppError::bad_request("target_account_id is required when linking"))?;
                    let target_name: String = conn
                        .query_row("SELECT name FROM accounts WHERE id = ?1", [target_id], |r| r.get(0))
                        .map_err(|_| AppError::not_found("Target local account not found"))?;
                    conn.execute(
                        "INSERT OR REPLACE INTO account_external_links(provider, external_uid, account_id, aspsp_name, iban_masked, is_active, updated_at)
                         VALUES ('enablebanking', ?1, ?2, ?3, ?4, 1, CURRENT_TIMESTAMP)",
                        params![m.external_uid, target_id, aspsp, iban_masked],
                    )?;
                    conn.execute(
                        "UPDATE pending_bank_accounts SET status = 'linked' WHERE external_uid = ?1",
                        [&m.external_uid],
                    )?;
                    to_sync.push((target_id.to_string(), m.external_uid.clone(), target_name));
                }
                "create" => {
                    let new_id = format!("eb-{}", m.external_uid);
                    let display = m
                        .new_name
                        .as_deref()
                        .map(|s| s.trim())
                        .filter(|s| !s.is_empty())
                        .unwrap_or(if acc_name.is_empty() { aspsp.as_str() } else { acc_name.as_str() });
                    conn.execute(
                        "INSERT INTO accounts(id, provider, external_id, name, currency, account_type, is_active)
                         VALUES (?1, 'enablebanking', ?2, ?3, ?4, 'current', 1)
                         ON CONFLICT(id) DO UPDATE SET name = excluded.name, currency = excluded.currency, is_active = 1",
                        params![new_id, m.external_uid, display, currency],
                    )?;
                    conn.execute(
                        "INSERT OR REPLACE INTO account_external_links(provider, external_uid, account_id, aspsp_name, iban_masked, is_active, updated_at)
                         VALUES ('enablebanking', ?1, ?2, ?3, ?4, 1, CURRENT_TIMESTAMP)",
                        params![m.external_uid, new_id, aspsp, iban_masked],
                    )?;
                    conn.execute(
                        "UPDATE pending_bank_accounts SET status = 'created' WHERE external_uid = ?1",
                        [&m.external_uid],
                    )?;
                    to_sync.push((new_id, m.external_uid.clone(), display.to_string()));
                }
                _ => return Err(AppError::bad_request("action must be link, create, or skip")),
            }
        }
    }

    let mut inserted_total = 0usize;
    let mut skipped_dups = 0usize;
    if !to_sync.is_empty() {
        let creds = {
            let conn = state.conn()?;
            load_enable_banking_creds(&conn, &state.active_keyring())?
        };
        let date_from = p
            .date_from
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| (chrono::Utc::now() - chrono::Duration::days(90)).format("%Y-%m-%d").to_string());
        for (aid, uid, name) in &to_sync {
            if let Ok(txs) = eb_fetch_transactions(&creds, uid, Some(&date_from)).await {
                let bals = eb_fetch_balances(&creds, uid).await.unwrap_or_default();
                if let Ok(conn) = state.conn() {
                    if let Ok((ins, sk)) = store_eb_transactions(&conn, aid, &txs) {
                        inserted_total += ins;
                        skipped_dups += sk;
                    }
                    let _ = store_eb_balance(&conn, aid, name, &bals);
                }
            }
        }
        if let Ok(conn) = state.conn() {
            let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
            let _ = conn.execute(
                "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, ?2)",
                params![inserted_total as i64, format!("Confirmed {} accounts ({skipped_dups} cross-source dups skipped)", to_sync.len())],
            );
        }
    }
    Ok(Json(json!({
        "confirmed_accounts": to_sync.len(),
        "skipped_accounts": skipped_accounts,
        "inserted": inserted_total,
        "skipped_duplicates": skipped_dups,
    })))
}

#[derive(Deserialize, Default)]
struct EbSyncInput {
    date_from: Option<String>,
}

async fn eb_sync(
    State(state): State<Arc<AppState>>,
    payload: Option<Json<EbSyncInput>>,
) -> AppResult<Json<Value>> {
    let creds = {
        let conn = state.conn()?;
        load_enable_banking_creds(&conn, &state.active_keyring())?
    };
    let accounts: Vec<(String, String, String)> = {
        let conn = state.conn()?;
        active_eb_sync_targets(&conn)
    };
    if accounts.is_empty() {
        return Err(AppError::bad_request("No connected Enable Banking accounts yet. Authorize a bank first."));
    }
    let date_from = payload
        .and_then(|p| p.date_from.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| (chrono::Utc::now() - chrono::Duration::days(90)).format("%Y-%m-%d").to_string());

    let mut total_inserted = 0usize;
    let mut total_skipped = 0usize;
    for (acct_id, uid, name) in accounts {
        let txs = eb_fetch_transactions(&creds, &uid, Some(&date_from)).await?;
        let bals = eb_fetch_balances(&creds, &uid).await.unwrap_or_default();
        let conn = state.conn()?;
        let (ins, sk) = store_eb_transactions(&conn, &acct_id, &txs)?;
        store_eb_balance(&conn, &acct_id, &name, &bals)?;
        total_inserted += ins;
        total_skipped += sk;
    }
    {
        let conn = state.conn()?;
        let _ = record_net_worth_snapshot(&conn, &chrono::Utc::now().format("%Y-%m-%d").to_string());
        let _ = conn.execute(
            "INSERT INTO sync_runs(provider, status, imported_count, detail) VALUES ('enablebanking', 'success', ?1, ?2)",
            params![total_inserted as i64, format!("from {date_from}, {total_skipped} duplicates skipped")],
        );
    }
    Ok(Json(json!({ "status": "ok", "inserted": total_inserted, "skipped": total_skipped, "date_from": date_from })))
}

fn missing_fx(conn: &rusqlite::Connection, data: &BrokerData) -> bool {
    let base = crate::wealth::base_currency(conn);
    data.currencies().any(|c| !crate::wealth::lookup_fx_rate(conn, c, &base).1)
}

/// Fetches ECB rates when one is missing for the holdings' or cash currency. Best effort.
async fn ensure_fx(state: &AppState, data: &BrokerData) {
    if state.conn().is_ok_and(|conn| missing_fx(&conn, data)) {
        if let Ok(xml) = fetch_ecb_xml(&state.config.ecb_fx_url).await {
            if let Ok(conn) = state.conn() {
                let _ = store_ecb_xml(&conn, &xml);
            }
        }
    }
}

fn store_broker_holdings(conn: &rusqlite::Connection, provider: &str, data: &BrokerData) -> AppResult<Value> {
    let count = replace_broker_data(conn, provider, data)?;
    Ok(json!({
        "status": "ok",
        "position_count": count,
        "cash": data.cash,
        "base_currency": crate::wealth::base_currency(conn),
        "fx_missing": missing_fx(conn, data),
    }))
}

async fn broker_sync(state: Arc<AppState>, provider: &'static str) -> AppResult<Json<Value>> {
    let creds = load_broker_creds(&state.conn()?, &state.active_keyring(), provider)?;
    let data = fetch_broker_data(&creds).await?;
    ensure_fx(&state, &data).await;
    Ok(Json(store_broker_holdings(&state.conn()?, provider, &data)?))
}

/* ================= Encrypted Backups (.fosbak v1 & v2 X25519) ================= */

async fn backup_status(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let db_path = state.active_db_path();
    let size = std::fs::metadata(&db_path).map(|m| m.len()).unwrap_or(0);
    let conn = state.conn()?;
    let pub_key: String = conn
        .query_row("SELECT COALESCE(backup_public_key, '') FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_default();
    let key_fp = if pub_key.trim().is_empty() {
        String::new()
    } else {
        parse_backup_public_key(&pub_key)
            .map(|b| backup_key_fingerprint(&b))
            .unwrap_or_default()
    };
    let dek_fp = state.active_keyring().key_fingerprint;
    Ok(Json(json!({
        "database_path": db_path.display().to_string(),
        "database_bytes": size,
        "format": "Encrypted .fosbak v2 (X25519 + AES-256-GCM) / v1 (Argon2id)",
        "backup_public_key": pub_key,
        "backup_key_fingerprint": key_fp,
        "dek_fingerprint": dek_fp,
    })))
}

async fn backup_generate_keypair() -> AppResult<Json<BackupKeypair>> {
    // Generated ephemerally in RAM; private key is NEVER saved on the server.
    Ok(Json(generate_backup_keypair()))
}

#[derive(Deserialize)]
struct BackupPublicKeyInput {
    public_key: String,
}

async fn backup_save_public_key(
    State(state): State<Arc<AppState>>,
    Json(p): Json<BackupPublicKeyInput>,
) -> AppResult<Json<Value>> {
    let raw = p.public_key.trim();
    let (canonical, fp) = if raw.is_empty() {
        (String::new(), String::new())
    } else {
        let bytes = parse_backup_public_key(raw).map_err(AppError::bad_request)?;
        (
            format!("{BACKUP_PUB_PREFIX}{}", hex::encode(bytes)),
            backup_key_fingerprint(&bytes),
        )
    };
    let conn = state.conn()?;
    conn.execute(
        "UPDATE user_settings SET backup_public_key = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = 1",
        [&canonical],
    )?;
    Ok(Json(json!({
        "backup_public_key": canonical,
        "backup_key_fingerprint": fp,
    })))
}

#[derive(Deserialize)]
struct BackupExportInput {
    #[serde(default)]
    mode: String,
    #[serde(default)]
    passphrase: String,
    #[serde(default)]
    public_key: String,
}

async fn backup_export(
    State(state): State<Arc<AppState>>,
    Json(p): Json<BackupExportInput>,
) -> AppResult<Json<EncryptedBackupEnvelope>> {
    let dek_fp = state.active_keyring().key_fingerprint;
    let use_asymmetric = p.mode == "public_key"
        || (p.mode.is_empty() && p.passphrase.trim().is_empty());
    let env = if use_asymmetric {
        let pub_key = if !p.public_key.trim().is_empty() {
            p.public_key.trim().to_string()
        } else {
            let conn = state.conn()?;
            conn.query_row(
                "SELECT COALESCE(backup_public_key, '') FROM user_settings WHERE id = 1",
                [],
                |r| r.get::<_, String>(0),
            )
            .unwrap_or_default()
        };
        if pub_key.trim().is_empty() {
            return Err(AppError::bad_request(
                "No backup public key configured. Generate or paste an X25519 public key first.",
            ));
        }
        export_encrypted_backup_asymmetric(&state.active_db_path(), state.active_dek_hex().as_deref().map(|z| z.as_str()), &pub_key, &dek_fp)?
    } else {
        export_encrypted_backup(&state.active_db_path(), state.active_dek_hex().as_deref().map(|z| z.as_str()), &p.passphrase, &dek_fp)?
    };
    Ok(Json(env))
}

#[derive(Deserialize)]
struct BackupVerifyInput {
    envelope: EncryptedBackupEnvelope,
    #[serde(default)]
    passphrase: Option<String>,
    #[serde(default)]
    private_key: Option<String>,
}

async fn backup_verify(Json(p): Json<BackupVerifyInput>) -> AppResult<Json<Value>> {
    let (accts, txs, hash) = verify_encrypted_backup(
        &p.envelope,
        p.passphrase.as_deref(),
        p.private_key.as_deref(),
    )?;
    Ok(Json(json!({
        "valid": true,
        "version": p.envelope.version,
        "account_count": accts,
        "transaction_count": txs,
        "sha256": hash,
        "recipient_key_fingerprint": p.envelope.recipient_key_fingerprint,
        "recipient_public_key": p.envelope.recipient_public_key,
        "dek_fingerprint": p.envelope.dek_fingerprint,
    })))
}

#[derive(Deserialize)]
struct BackupRestoreInput {
    envelope: EncryptedBackupEnvelope,
    #[serde(default)]
    passphrase: Option<String>,
    #[serde(default)]
    private_key: Option<String>,
    confirm: String,
}

async fn backup_restore(
    State(state): State<Arc<AppState>>,
    Json(p): Json<BackupRestoreInput>,
) -> AppResult<Json<Value>> {
    let (accts, txs) = restore_encrypted_backup(
        &state.active_db_path(),
        state.active_dek_hex().as_deref().map(|z| z.as_str()),
        &p.envelope,
        p.passphrase.as_deref(),
        p.private_key.as_deref(),
        &p.confirm,
    )?;
    Ok(Json(json!({ "restored": true, "account_count": accts, "transaction_count": txs })))
}

async fn list_access_log(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT id, visited_at, path, client_ip, user_agent FROM page_access_log ORDER BY id DESC LIMIT 50",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "visited_at": r.get::<_, String>(1)?,
                "path": r.get::<_, String>(2)?,
                "client_ip": r.get::<_, String>(3)?,
                "user_agent": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}

/* ================= Phase 1 Offline Sync & Conflict Routes ================= */

async fn get_sync_status_route(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let st = crate::sync::get_sync_status(&conn)?;
    Ok(Json(serde_json::to_value(st)?))
}

async fn sync_push_route(
    State(state): State<Arc<AppState>>,
    Json(p): Json<crate::sync::SyncPushRequest>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let res = crate::sync::apply_sync_push(&conn, &p)?;
    Ok(Json(serde_json::to_value(res)?))
}

async fn sync_pull_route(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let since = q.get("since").map(|s| s.as_str()).unwrap_or("");
    let limit = q
        .get("limit")
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(200);
    let res = crate::sync::pull_since(&conn, since, limit)?;
    Ok(Json(serde_json::to_value(res)?))
}

async fn list_sync_conflicts_route(
    State(state): State<Arc<AppState>>,
    Query(q): Query<HashMap<String, String>>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let include_resolved = q.get("status").map(|s| s.as_str()) == Some("all");
    let rows = crate::sync::list_conflicts(&conn, include_resolved)?;
    Ok(Json(json!({ "conflicts": rows, "count": rows.len() })))
}

#[derive(Deserialize)]
struct ResolveConflictInput {
    resolution: String,
}

async fn resolve_sync_conflict_route(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<ResolveConflictInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let res = crate::sync::resolve_conflict(&conn, id, &p.resolution)?;
    Ok(Json(res))
}

/* ================= Receivables (Money Lent — excluded from gross assets & net worth) ================= */

async fn list_receivables(State(state): State<Arc<AppState>>) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let base: String = conn
        .query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into());

    let mut stmt = conn.prepare(
        "SELECT r.id, r.source_transaction_id, r.source_split_id, r.borrower_name, r.amount, r.currency,
                r.lent_date, r.note, r.status, r.repaid_at, r.repaid_transaction_id, r.repaid_note,
                st.booked_at, st.merchant_name, st.note, st.amount, st.currency,
                rt.booked_at, rt.merchant_name, rt.note, rt.amount, rt.currency
         FROM receivables r
         LEFT JOIN transactions st ON st.id = r.source_transaction_id
         LEFT JOIN transactions rt ON rt.id = r.repaid_transaction_id
         ORDER BY CASE WHEN r.status = 'open' THEN 0 ELSE 1 END, r.lent_date DESC, r.id DESC",
    )?;
    let mut rows = Vec::new();
    let mut by_person: std::collections::BTreeMap<String, (f64, f64, usize, usize)> = std::collections::BTreeMap::new();
    let mut open_total = 0.0;
    let mut repaid_total = 0.0;
    let mut open_count = 0usize;
    let mut repaid_count = 0usize;

    let iter = stmt.query_map([], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, Option<i64>>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, String>(7)?,
            r.get::<_, String>(8)?,
            r.get::<_, Option<String>>(9)?,
            r.get::<_, Option<i64>>(10)?,
            r.get::<_, String>(11)?,
            r.get::<_, Option<String>>(12)?,
            r.get::<_, Option<String>>(13)?,
            r.get::<_, Option<String>>(14)?,
            r.get::<_, Option<f64>>(15)?,
            r.get::<_, Option<String>>(16)?,
            r.get::<_, Option<String>>(17)?,
            r.get::<_, Option<String>>(18)?,
            r.get::<_, Option<String>>(19)?,
            r.get::<_, Option<f64>>(20)?,
            r.get::<_, Option<String>>(21)?,
        ))
    })?;

    for item in iter {
        let (
            id, src_tx, src_sp, borrower, amount, currency, lent_date, note, status,
            repaid_at, repaid_tx, repaid_note,
            st_date, st_merch, st_note, st_amt, st_cur,
            rt_date, rt_merch, rt_note, rt_amt, rt_cur,
        ) = item?;
        let fx = crate::wealth::latest_fx_rate(&conn, &currency, &base);
        let amt_base = amount * fx;
        let entry = by_person.entry(borrower.clone()).or_default();
        if status == "repaid" {
            repaid_total += amt_base;
            repaid_count += 1;
            entry.1 += amt_base;
            entry.3 += 1;
        } else {
            open_total += amt_base;
            open_count += 1;
            entry.0 += amt_base;
            entry.2 += 1;
        }
        rows.push(json!({
            "id": id,
            "source_transaction_id": src_tx,
            "source_split_id": src_sp,
            "borrower_name": borrower,
            "amount": amount,
            "amount_base": (amt_base * 100.0).round() / 100.0,
            "currency": currency,
            "lent_date": lent_date,
            "note": note,
            "status": status,
            "repaid_at": repaid_at,
            "repaid_transaction_id": repaid_tx,
            "repaid_note": repaid_note,
            "source_tx_date": st_date,
            "source_tx_merchant": st_note.filter(|s| !s.is_empty()).or(st_merch),
            "source_tx_amount": st_amt,
            "source_tx_currency": st_cur,
            "repaid_tx_date": rt_date,
            "repaid_tx_merchant": rt_note.filter(|s| !s.is_empty()).or(rt_merch),
            "repaid_tx_amount": rt_amt,
            "repaid_tx_currency": rt_cur,
        }));
    }

    let people: Vec<Value> = by_person
        .into_iter()
        .map(|(name, (open_b, repaid_b, oc, rc))| {
            json!({
                "name": name,
                "open_base": (open_b * 100.0).round() / 100.0,
                "repaid_base": (repaid_b * 100.0).round() / 100.0,
                "open_count": oc,
                "repaid_count": rc,
            })
        })
        .collect();

    Ok(Json(json!({
        "base_currency": base,
        "receivables": rows,
        "by_person": people,
        "summary": {
            "open_total": (open_total * 100.0).round() / 100.0,
            "repaid_total": (repaid_total * 100.0).round() / 100.0,
            "open_count": open_count,
            "repaid_count": repaid_count,
            "people_count": people.len(),
        },
    })))
}

#[derive(Deserialize)]
struct CreateReceivableInput {
    borrower_name: String,
    amount: f64,
    #[serde(default)]
    currency: Option<String>,
    lent_date: String,
    #[serde(default)]
    note: Option<String>,
}

async fn create_receivable(
    State(state): State<Arc<AppState>>,
    Json(p): Json<CreateReceivableInput>,
) -> AppResult<(StatusCode, Json<Value>)> {
    let borrower = p.borrower_name.trim();
    if borrower.is_empty() {
        return Err(AppError::bad_request("Borrower name is required"));
    }
    if !p.amount.is_finite() || p.amount <= 0.0 {
        return Err(AppError::bad_request("Amount must be greater than 0"));
    }
    let currency = p
        .currency
        .as_deref()
        .map(|s| s.trim().to_uppercase())
        .filter(|s| s.len() == 3)
        .unwrap_or_else(|| "EUR".into());
    let conn = state.conn()?;
    let now = crate::sync::now_rfc3339_ms();
    let sid = uuid::Uuid::new_v4().to_string();
    conn.execute(
        "INSERT INTO receivables(sync_id, borrower_name, amount, currency, lent_date, note, status, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'open', ?7)",
        params![sid, borrower, p.amount, currency, p.lent_date, p.note.as_deref().unwrap_or("").trim(), now],
    )?;
    let id = conn.last_insert_rowid();
    Ok((StatusCode::CREATED, Json(json!({ "id": id, "status": "open" }))))
}

#[derive(Deserialize)]
struct RepayReceivableInput {
    #[serde(default)]
    repaid_transaction_id: Option<i64>,
    #[serde(default)]
    repaid_at: Option<String>,
    #[serde(default)]
    repaid_note: Option<String>,
}

async fn repay_receivable(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
    Json(p): Json<RepayReceivableInput>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let exists: i64 = conn.query_row("SELECT COUNT(*) FROM receivables WHERE id = ?1", [id], |r| r.get(0))?;
    if exists == 0 {
        return Err(AppError::not_found("Receivable not found"));
    }
    let mut repaid_date = p
        .repaid_at
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());
    if let Some(tx_id) = p.repaid_transaction_id {
        let (tx_date, tx_amt): (String, f64) = conn
            .query_row(
                "SELECT booked_at, amount FROM transactions WHERE id = ?1 AND deleted_at IS NULL",
                [tx_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(|_| AppError::not_found("Repayment transaction not found"))?;
        if tx_amt <= 0.0 {
            return Err(AppError::bad_request("Repayment must be linked to an incoming (+) transaction"));
        }
        repaid_date = tx_date;
    }
    let now = crate::sync::now_rfc3339_ms();
    conn.execute(
        "UPDATE receivables SET status = 'repaid', repaid_at = ?1, repaid_transaction_id = ?2, repaid_note = ?3, updated_at = ?4 WHERE id = ?5",
        params![
            repaid_date,
            p.repaid_transaction_id,
            p.repaid_note.as_deref().unwrap_or("").trim(),
            now,
            id,
        ],
    )?;
    Ok(Json(json!({ "id": id, "status": "repaid", "repaid_at": repaid_date, "repaid_transaction_id": p.repaid_transaction_id })))
}

async fn reopen_receivable(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    let now = crate::sync::now_rfc3339_ms();
    conn.execute(
        "UPDATE receivables SET status = 'open', repaid_at = NULL, repaid_transaction_id = NULL, repaid_note = '', updated_at = ?1 WHERE id = ?2",
        params![now, id],
    )?;
    Ok(Json(json!({ "id": id, "status": "open" })))
}

async fn delete_receivable(
    State(state): State<Arc<AppState>>,
    Path(id): Path<i64>,
) -> AppResult<Json<Value>> {
    let conn = state.conn()?;
    conn.execute("DELETE FROM receivables WHERE id = ?1", [id])?;
    Ok(Json(json!({ "deleted": id })))
}

async fn list_repayment_candidates(State(state): State<Arc<AppState>>) -> AppResult<Json<Vec<Value>>> {
    let conn = state.conn()?;
    let mut stmt = conn.prepare(
        "SELECT t.id, t.booked_at, t.merchant_name, t.note, t.amount, t.currency, a.name
         FROM transactions t
         JOIN accounts a ON a.id = t.account_id
         WHERE t.deleted_at IS NULL AND t.amount > 0 AND t.is_transfer = 0 AND t.refund_of_transaction_id IS NULL
         ORDER BY t.booked_at DESC, t.id DESC
         LIMIT 120",
    )?;
    let rows = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "booked_at": r.get::<_, String>(1)?,
                "merchant_name": r.get::<_, String>(2)?,
                "note": r.get::<_, String>(3)?,
                "amount": r.get::<_, f64>(4)?,
                "currency": r.get::<_, String>(5)?,
                "account_name": r.get::<_, String>(6)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Json(rows))
}
