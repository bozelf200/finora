use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
struct DiscoveredLanServer {
    instance_name: String,
    host: String,
    ip: String,
    port: u16,
    url: String,
    key_fingerprint: String,
    tls_enabled: bool,
    tls_cert_fingerprint: String,
    auth_required: bool,
    version: String,
}

/// Scans the local Wi-Fi/LAN for Finora servers announcing `_financeos._tcp.local.`.
#[tauri::command]
async fn discover_lan_servers() -> Result<Vec<DiscoveredLanServer>, String> {
    let out = tauri::async_runtime::spawn_blocking(|| {
        use mdns_sd::{ServiceDaemon, ServiceEvent};
        use std::collections::HashMap;
        use std::time::{Duration, Instant};

        const SVC: &str = "_financeos._tcp.local.";
        let Ok(daemon) = ServiceDaemon::new() else {
            return Vec::new();
        };
        let Ok(rx) = daemon.browse(SVC) else {
            return Vec::new();
        };
        let deadline = Instant::now() + Duration::from_millis(2400);
        let mut found: HashMap<String, DiscoveredLanServer> = HashMap::new();
        while Instant::now() < deadline {
            let wait = deadline.saturating_duration_since(Instant::now());
            match rx.recv_timeout(wait) {
                Ok(ServiceEvent::ServiceResolved(info)) => {
                    let ip = info
                        .get_addresses_v4()
                        .iter()
                        .next()
                        .map(|a| a.to_string())
                        .or_else(|| info.get_addresses().iter().next().map(|a| a.to_string()))
                        .unwrap_or_default();
                    if ip.is_empty() {
                        continue;
                    }
                    let port = info.get_port();
                    let props = info.get_properties();
                    let fp = props.get_property_val_str("fp").unwrap_or("").to_string();
                    let ver = props.get_property_val_str("ver").unwrap_or("").to_string();
                    let auth = props.get_property_val_str("auth") == Some("1");
                    let tls = props.get_property_val_str("tls") == Some("1");
                    let cert_fp = props.get_property_val_str("cert_fp").unwrap_or("").to_string();
                    let scheme = if tls { "https" } else { "http" };
                    found.insert(
                        format!("{ip}:{port}"),
                        DiscoveredLanServer {
                            instance_name: info
                                .get_fullname()
                                .split('.')
                                .next()
                                .unwrap_or("Finora")
                                .to_string(),
                            host: info.get_hostname().trim_end_matches('.').to_string(),
                            url: format!("{scheme}://{ip}:{port}"),
                            ip,
                            port,
                            key_fingerprint: fp,
                            tls_enabled: tls,
                            tls_cert_fingerprint: cert_fp,
                            auth_required: auth,
                            version: ver,
                        },
                    );
                }
                Ok(_) => continue,
                Err(_) => break,
            }
        }
        let _ = daemon.stop_browse(SVC);
        let _ = daemon.shutdown();
        found.into_values().collect()
    })
    .await
    .map_err(|e| format!("LAN scan task failed: {e}"))?;
    Ok(out)
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn start_embedded_backend(app: &tauri::App) -> Result<String, String> {
    use finance_os_server::{config::AppConfig, run_server};
    use std::net::TcpStream;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};
    use tauri::Manager;

    let mut config = AppConfig::from_env();
    if std::env::var_os("FINANCE_DB_PATH").is_none() {
        let data_dir: PathBuf = app
            .path()
            .app_data_dir()
            .map_err(|e| format!("app_data_dir failed: {e}"))?;
        let _ = std::fs::create_dir_all(&data_dir);
        config.database_path = data_dir.join("finance-os.sqlite");
        config.master_key_file = data_dir.join(".master.key");
    }
    if std::env::var_os("FINANCE_PORT").is_none() {
        config.port = 17420;
    }
    if std::env::var_os("FINANCE_FRONTEND_DIST").is_none() {
        let dev_dist = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../frontend/static");
        if dev_dist.exists() {
            config.frontend_dist = dev_dist;
        }
    }

    let local_host = if config.bind_host == "0.0.0.0" {
        "127.0.0.1"
    } else {
        config.bind_host.as_str()
    };
    let url = format!("http://{}:{}/?mac=1", local_host, config.port);
    let addr = format!("{}:{}", local_host, config.port);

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
        .invoke_handler(tauri::generate_handler![discover_lan_servers])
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
        .expect("error while running Finora");
}
