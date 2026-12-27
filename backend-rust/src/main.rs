use finance_os_server::{config::AppConfig, run_server};

#[tokio::main]
async fn main() {
    let config = AppConfig::from_env();
    if let Err(err) = run_server(config).await {
        eprintln!("[finance-os] fatal: {err}");
        std::process::exit(1);
    }
}
