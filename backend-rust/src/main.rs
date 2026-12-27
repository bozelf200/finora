use finance_os_server::{config::AppConfig, crypto::Keyring, db, routes};
use std::net::SocketAddr;
use std::sync::Arc;

#[tokio::main]
async fn main() {
    let config = AppConfig::from_env();
    let keyring = Keyring::load_or_init(
        config.master_key_env.as_deref(),
        config.passphrase_env.as_deref(),
        &config.master_key_file,
    )
    .unwrap_or_else(|e| {
        eprintln!("[finance-os] fatal key initialization error: {e}");
        std::process::exit(1);
    });

    if let Err(e) = db::initialize(&config.database_path) {
        eprintln!("[finance-os] fatal database initialization error: {}", e.message);
        std::process::exit(1);
    }
    db::harden_db_permissions(&config.database_path);

    let addr: SocketAddr = format!("{}:{}", config.bind_host, config.port)
        .parse()
        .unwrap_or_else(|e| {
            eprintln!("[finance-os] invalid bind address: {e}");
            std::process::exit(1);
        });

    println!(
        "Finance OS (Rust) listening on http://{} | db={} | key={} ({})",
        addr,
        config.database_path.display(),
        keyring.key_source,
        keyring.key_fingerprint
    );

    let state = Arc::new(routes::AppState { config, keyring });
    finance_os_server::scheduler::spawn_scheduler(state.clone());
    let app = routes::build_router(state);

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .unwrap_or_else(|e| {
            eprintln!("[finance-os] bind failed on {addr}: {e}");
            std::process::exit(1);
        });

    axum::serve(listener, app)
        .await
        .unwrap_or_else(|e| {
            eprintln!("[finance-os] server error: {e}");
            std::process::exit(1);
        });
}
