pub mod auth;
pub mod backups;
pub mod cash;
pub mod config;
pub mod crypto;
pub mod csv_import;
pub mod holdings_csv;
pub mod db;
pub mod discovery;
pub mod error;
pub mod fixed_costs;
pub mod integrations;
pub mod lan;
pub mod mcp;
pub mod routes;
pub mod rules;
pub mod salary_plan;
pub mod scheduler;
pub mod sync;
pub mod tls;
pub mod trip_report;
pub mod vault;
pub mod wealth;

use std::net::SocketAddr;
use std::sync::Arc;

/// Starts the embedded 财序 · Finora HTTP API server (reused by CLI binary and Tauri desktop app).
/// The primary listener always obeys `config.bind_host` (default `127.0.0.1` loopback).
/// Optional LAN HTTPS sync is managed separately via `LanSyncManager` (`network.json`, default OFF).
pub async fn run_server(config: config::AppConfig) -> Result<(), String> {
    let keyring = crypto::Keyring::load_or_init(
        config.master_key_env.as_deref(),
        config.passphrase_env.as_deref(),
        &config.master_key_file,
    )?;
    db::initialize(&config.database_path).map_err(|e| e.message)?;
    db::harden_db_permissions(&config.database_path);

    if !config.is_loopback_bind() && config.api_token.is_none() {
        eprintln!(
            "[finora] WARNING: bound to non-loopback {} without FINANCE_API_TOKEN set! Prefer keeping loopback + enabling LAN HTTPS sync in Settings.",
            config.bind_host
        );
    }

    let addr: SocketAddr = format!("{}:{}", config.bind_host, config.port)
        .parse()
        .map_err(|e| format!("invalid bind address: {e}"))?;

    println!(
        "财序 · Finora (Rust) listening on http://{} | db={} | key={} ({}) | auth={}",
        addr,
        config.database_path.display(),
        keyring.key_source,
        keyring.key_fingerprint,
        config.api_token.is_some()
    );

    let has_auth = config.api_token.is_some()
        || db::open_connection(&config.database_path)
            .map(|c| auth::user_count(&c) > 0)
            .unwrap_or(false);

    // Keep mDNS advertiser handle alive ONLY if explicitly bound non-loopback (CLI server mode).
    let _mdns = if !config.is_loopback_bind() || std::env::var("FINANCE_MDNS_FORCE").ok().as_deref() == Some("1") {
        discovery::start_mdns_advertiser(
            config.port,
            &keyring.key_fingerprint,
            has_auth,
            &config.bind_host,
            false,
            "",
        )
    } else {
        None
    };

    let lan_manager = Arc::new(lan::LanSyncManager::new(&config.database_path, config.port));
    let mcp_manager = Arc::new(mcp::McpServerManager::new(&config.database_path, config.port));
    let vault_cache = vault::VaultKeyCache::default();
    mcp_manager.attach_vault_context(keyring.clone(), vault_cache.clone());
    let is_lan_listener = !config.is_loopback_bind();
    let state = Arc::new(routes::AppState {
        config,
        keyring,
        vault_cache,
        lan_manager: lan_manager.clone(),
        mcp_manager: mcp_manager.clone(),
        is_lan_listener,
        is_tls_listener: false,
    });

    // Resume opt-in LAN sync and loopback MCP server ONLY on primary listener.
    if !is_lan_listener {
        let saved = lan_manager.saved_settings();
        if saved.lan_enabled {
            let user_exists = db::open_connection(&state.config.database_path)
                .map(|c| auth::user_count(&c) > 0)
                .unwrap_or(false);
            if user_exists {
                if let Err(err) = lan_manager.apply(saved, state.clone()).await {
                    eprintln!("[finora-lan] failed resuming saved LAN listener: {}", err.message);
                }
            } else {
                eprintln!("[finora-lan] refusing to resume LAN listener without an account configured");
            }
        }
        if let Err(err) = mcp_manager.resume_if_enabled() {
            eprintln!("[finora-mcp] failed resuming saved MCP listener: {}", err.message);
        }
    }

    scheduler::spawn_scheduler(state.clone());
    let app = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("bind failed on {addr}: {e}"))?;
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("server error: {e}"))
}
