pub mod ai;
pub mod auth;
pub mod backups;
pub mod config;
pub mod crypto;
pub mod csv_import;
pub mod db;
pub mod discovery;
pub mod error;
pub mod integrations;
pub mod routes;
pub mod rules;
pub mod scheduler;
pub mod trip_report;
pub mod vault;
pub mod wealth;

use std::net::SocketAddr;
use std::sync::Arc;

/// Starts the embedded 财序 · Finora HTTP API server (reused by CLI binary and Tauri desktop app).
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
            "[finance-os] WARNING: bound to non-loopback {} without FINANCE_API_TOKEN set! Set FINANCE_API_TOKEN before exposing on LAN/Tailscale.",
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
    // Keep mDNS advertiser handle alive for server lifetime (only advertise when reachable or opted-in).
    let _mdns = if !config.is_loopback_bind() || std::env::var("FINANCE_MDNS_FORCE").ok().as_deref() == Some("1") {
        discovery::start_mdns_advertiser(
            config.port,
            &keyring.key_fingerprint,
            has_auth,
            &config.bind_host,
        )
    } else {
        None
    };

    let state = Arc::new(routes::AppState {
        config,
        keyring,
        vault_cache: vault::VaultKeyCache::default(),
    });
    scheduler::spawn_scheduler(state.clone());
    let app = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("bind failed on {addr}: {e}"))?;
    axum::serve(listener, app)
        .await
        .map_err(|e| format!("server error: {e}"))
}
