#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn start_embedded_backend(app: &tauri::App) -> Result<String, String> {
    use finance_os_server::{config::AppConfig, run_server};
    use std::net::TcpStream;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use tauri::Manager;

    let mut config = AppConfig::from_env();
    // Use persistent macOS/desktop app data dir when FINANCE_DB_PATH is not overridden.
    if std::env::var_os("FINANCE_DB_PATH").is_none() {
        let data_dir: PathBuf = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("app_data_dir failed: {e}"))?;
        let _ = std::fs::create_dir_all(&data_dir);
        config.database_path = data_dir.join("finance-os.sqlite");
        config.master_key_file = data_dir.join(".master.key");
    }
    // Use dedicated desktop port by default (avoids colliding with dev port 3000).
    if std::env::var_os("FINANCE_PORT").is_none() {
        config.port = 17420;
    }
    // Resolve bundled static directory when running from .app or dev checkout.
    if std::env::var_os("FINANCE_FRONTEND_DIST").is_none() {
        let dev_dist = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/static");
        if dev_dist.exists() {
            config.frontend_dist = dev_dist;
        }
    }

    let url = format!("http://{}:{}/?mac=1", if config.bind_host == "0.0.0.0" { "127.0.0.1" } else { &config.bind_host }, config.port);
    let addr = format!(
        "{}:{}",
        if config.bind_host == "0.0.0.0" { "127.0.0.1" } else { &config.bind_host },
        config.port
    );

    // Spawn embedded Axum + SQLite + Tokio scheduler thread.
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");
        rt.block_on(async move {
            if let Err(err) = run_server(config).await {
                eprintln!("[finance-os-desktop] embedded server error: {err}");
            }
        });
    });

    // Wait briefly until the embedded server is listening so the WebView loads cleanly.
    let deadline = Instant::now() + Duration::from_secs(4);
    while Instant::now() < deadline {
        if TcpStream::connect(&addr).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    Ok(url)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri::Manager;
                match start_embedded_backend(app) {
                    Ok(url) => {
                        if let Some(win) = app.get_webview_window("main") {
                            if let Ok(parsed) = url.parse() {
                                let _ = win.navigate(parsed);
                            }
                        }
                    }
                    Err(err) => {
                        eprintln!("[finance-os-desktop] backend init failed: {err}");
                    }
                }
            }
            let _ = app;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running Finance OS");
}
