use serde::Serialize;

#[cfg(any(target_os = "android", target_os = "ios"))]
mod mobile_net;

#[cfg(target_os = "macos")]
extern "C" {
    fn finora_touchid_available() -> std::os::raw::c_int;
    fn finora_touchid_save(
        account_c: *const std::os::raw::c_char,
        token_c: *const std::os::raw::c_char,
        err_buf: *mut std::os::raw::c_char,
        err_cap: usize,
    ) -> std::os::raw::c_int;
    fn finora_touchid_read(
        account_c: *const std::os::raw::c_char,
        out_buf: *mut std::os::raw::c_char,
        out_cap: usize,
        err_buf: *mut std::os::raw::c_char,
        err_cap: usize,
    ) -> std::os::raw::c_int;
    fn finora_touchid_delete(account_c: *const std::os::raw::c_char) -> std::os::raw::c_int;
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn handle_bank_auth_callback(app: &tauri::AppHandle, nav_url: &tauri::Url) -> bool {
    use tauri::{Emitter, Manager};
    let path = nav_url.path();
    let is_callback = path.ends_with("/callback") || path.ends_with("/callback.html");
    if !is_callback {
        return true;
    }
    let mut code: Option<String> = None;
    let mut err: Option<String> = None;
    for (k, v) in nav_url.query_pairs() {
        if k == "code" && !v.trim().is_empty() {
            code = Some(v.trim().to_string());
        } else if (k == "error" || k == "error_description") && !v.trim().is_empty() && err.is_none() {
            err = Some(v.trim().to_string());
        }
    }
    if code.is_none() && err.is_none() {
        return true;
    }
    let _ = app.emit(
        "bank-auth-result",
        serde_json::json!({
            "code": code,
            "error": err,
            "url": nav_url.as_str(),
        }),
    );
    let app_close = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(120));
        for (label, w) in app_close.webview_windows() {
            if label == "bank-auth" || label.starts_with("bank-auth-popup-") {
                let _ = w.close();
            }
        }
    });
    false
}

#[tauri::command]
fn open_bank_auth_window(app: tauri::AppHandle, url: String) -> Result<(), String> {
    let trimmed = url.trim().to_string();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Only http/https authorization URLs are allowed".into());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        use std::sync::atomic::{AtomicUsize, Ordering};
        use tauri::{webview::NewWindowResponse, Manager, WebviewUrl, WebviewWindowBuilder};
        static POPUP_SEQ: AtomicUsize = AtomicUsize::new(1);

        let parsed: tauri::Url = trimmed.parse().map_err(|_| "Invalid authorization URL")?;
        for (label, w) in app.webview_windows() {
            if label == "bank-auth" || label.starts_with("bank-auth-popup-") {
                let _ = w.close();
            }
        }
        let app_for_nav = app.clone();
        let app_for_popup = app.clone();
        let builder = WebviewWindowBuilder::new(&app, "bank-auth", WebviewUrl::External(parsed))
            .title("Bank Authorization · Finora")
            // Wide enough that banks like Revolut serve desktop flows (QR / push approval)
            // instead of cramped mobile-redirect layouts.
            .inner_size(860.0, 760.0)
            .min_inner_size(480.0, 600.0)
            .center()
            .on_navigation(move |nav_url| handle_bank_auth_callback(&app_for_nav, nav_url))
            .on_new_window(move |popup_url, features| {
                // Revolut and several EU banks call window.open() for the actual approval step.
                // Preserve window_features so WKWebView keeps window.opener and session cookies.
                if !(popup_url.scheme() == "https" || popup_url.scheme() == "http") {
                    return NewWindowResponse::Deny;
                }
                let seq = POPUP_SEQ.fetch_add(1, Ordering::Relaxed);
                let label = format!("bank-auth-popup-{seq}");
                let app_popup_nav = app_for_popup.clone();
                let Ok(blank) = "about:blank".parse() else {
                    return NewWindowResponse::Deny;
                };
                match WebviewWindowBuilder::new(&app_for_popup, &label, WebviewUrl::External(blank))
                    .window_features(features)
                    .title("Bank Authorization · Finora")
                    .inner_size(560.0, 740.0)
                    .center()
                    .on_navigation(move |nav_url| handle_bank_auth_callback(&app_popup_nav, nav_url))
                    .on_document_title_changed(|win, title| {
                        let t = title.trim();
                        if !t.is_empty() {
                            let _ = win.set_title(&format!("{t} · Finora"));
                        }
                    })
                    .build()
                {
                    Ok(window) => NewWindowResponse::Create { window },
                    Err(_) => {
                        let _ = open_external_url(popup_url.to_string());
                        NewWindowResponse::Deny
                    }
                }
            });
        builder
            .build()
            .map_err(|e| format!("Failed opening bank authorization window: {e}"))?;
        return Ok(());
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = app;
        Err("In-app bank authorization window is desktop-only".into())
    }
}

#[tauri::command]
fn open_external_url(url: String) -> Result<(), String> {
    let trimmed = url.trim();
    if !(trimmed.starts_with("https://") || trimmed.starts_with("http://")) {
        return Err("Only http/https URLs can be opened externally".into());
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("/usr/bin/open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("Failed opening browser: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(trimmed)
            .spawn()
            .map_err(|e| format!("Failed opening browser: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("rundll32.exe")
            .args(["url.dll,FileProtocolHandler", trimmed])
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("Failed opening browser: {e}"))?;
        return Ok(());
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
    {
        Err("External browser launch unsupported on this platform".into())
    }
}

#[tauri::command]
fn touchid_status() -> bool {
    #[cfg(target_os = "macos")]
    unsafe {
        return finora_touchid_available() == 1;
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

#[tauri::command]
fn touchid_save(account: String, token: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{CStr, CString};
        let acc = CString::new(account).map_err(|_| "Invalid account")?;
        let tok = CString::new(token).map_err(|_| "Invalid token")?;
        let mut err_buf = [0i8; 256];
        let rc = unsafe { finora_touchid_save(acc.as_ptr(), tok.as_ptr(), err_buf.as_mut_ptr(), err_buf.len()) };
        if rc == 0 {
            return Ok(());
        }
        let msg = unsafe { CStr::from_ptr(err_buf.as_ptr()) }.to_string_lossy().into_owned();
        return Err(if msg.is_empty() { format!("Keychain save failed ({rc})") } else { msg });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (account, token);
        Err("Touch ID is only available on macOS".into())
    }
}

#[tauri::command]
async fn touchid_unlock(account: String) -> Result<String, String> {
    #[cfg(target_os = "macos")]
    {
        return tauri::async_runtime::spawn_blocking(move || {
            use std::ffi::{CStr, CString};
            let acc = CString::new(account).map_err(|_| "Invalid account")?;
            let mut out_buf = [0i8; 512];
            let mut err_buf = [0i8; 256];
            let rc = unsafe {
                finora_touchid_read(
                    acc.as_ptr(),
                    out_buf.as_mut_ptr(),
                    out_buf.len(),
                    err_buf.as_mut_ptr(),
                    err_buf.len(),
                )
            };
            if rc == 0 {
                let tok = unsafe { CStr::from_ptr(out_buf.as_ptr()) }.to_string_lossy().into_owned();
                return Ok(tok);
            }
            let msg = unsafe { CStr::from_ptr(err_buf.as_ptr()) }.to_string_lossy().into_owned();
            Err(if msg.is_empty() { format!("Touch ID failed ({rc})") } else { msg })
        })
        .await
        .map_err(|e| format!("Touch ID task failed: {e}"))?;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = account;
        Err("Touch ID is only available on macOS".into())
    }
}

#[tauri::command]
fn touchid_delete(account: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        let acc = CString::new(account).map_err(|_| "Invalid account")?;
        unsafe { finora_touchid_delete(acc.as_ptr()); }
        return Ok(());
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = account;
        Ok(())
    }
}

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

#[cfg(any(target_os = "android", target_os = "ios"))]
fn mobile_db_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, String> {
    use tauri::Manager;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| format!("app_data_dir failed: {e}"))?;
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("finora-mobile.sqlite");
    finora_core::init_mobile_db(&path)?;
    Ok(path)
}

#[tauri::command]
fn mobile_sync_summary(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::mobile_sync_summary(&conn);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        Err("mobile_sync_summary is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_list_txs(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let rows = finora_core::list_offline_txs(&conn)?;
        return serde_json::to_value(rows).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        Err("mobile_list_txs is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_create_tx(app: tauri::AppHandle, input: serde_json::Value) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let parsed: finora_core::NewMobileTx =
            serde_json::from_value(input).map_err(|e| format!("invalid tx input: {e}"))?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let row = finora_core::create_offline_tx(&conn, &parsed)?;
        return serde_json::to_value(row).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, input);
        Err("mobile_create_tx is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_update_tx(app: tauri::AppHandle, sync_id: String, patch: serde_json::Value) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let parsed: finora_core::UpdateMobileTx =
            serde_json::from_value(patch).map_err(|e| format!("invalid patch: {e}"))?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::update_offline_tx(&conn, &sync_id, &parsed);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, sync_id, patch);
        Err("mobile_update_tx is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_delete_tx(app: tauri::AppHandle, sync_id: String) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::soft_delete_offline_tx(&conn, &sync_id);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, sync_id);
        Err("mobile_delete_tx is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_pending_outbox(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let rows = finora_core::list_pending_outbox(&conn)?;
        return serde_json::to_value(rows).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        Err("mobile_pending_outbox is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_mark_synced(
    app: tauri::AppHandle,
    sync_ids: Vec<String>,
    conflict_sync_ids: Vec<String>,
) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::mark_synced_except(&conn, &sync_ids, &conflict_sync_ids);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, sync_ids, conflict_sync_ids);
        Err("mobile_mark_synced is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_apply_pull(
    app: tauri::AppHandle,
    peer_device_id: String,
    peer_name: String,
    transactions: serde_json::Value,
) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let rows: Vec<finora_core::SyncTransactionPayload> =
            serde_json::from_value(transactions).map_err(|e| format!("invalid pull payload: {e}"))?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::apply_remote_pull(&conn, &peer_device_id, &peer_name, &rows);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, peer_device_id, peer_name, transactions);
        Err("mobile_apply_pull is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_set_cursor(app: tauri::AppHandle, cursor: String) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::set_last_cursor(&conn, &cursor);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, cursor);
        Err("mobile_set_cursor is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_verify_cert_pin(expected: String, actual: String) -> bool {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        return finora_core::verify_cert_pin(&expected, &actual);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let norm = |s: &str| s.chars().filter(|c| c.is_ascii_hexdigit()).collect::<String>().to_lowercase();
        let e = norm(&expected);
        let a = norm(&actual);
        !e.is_empty() && e.len() == a.len() && e == a
    }
}

#[tauri::command]
fn mobile_list_accounts(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let rows = finora_core::list_accounts(&conn)?;
        return serde_json::to_value(rows).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        Err("mobile_list_accounts is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_delete_account(app: tauri::AppHandle, id: String) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::delete_account(&conn, &id);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, id);
        Err("mobile_delete_account is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_create_account(
    app: tauri::AppHandle,
    name: String,
    account_type: String,
    currency: String,
) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let row = finora_core::create_account(&conn, &name, &account_type, &currency)?;
        return serde_json::to_value(row).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, name, account_type, currency);
        Err("mobile_create_account is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_list_categories(app: tauri::AppHandle) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let rows = finora_core::list_categories(&conn)?;
        return serde_json::to_value(rows).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        Err("mobile_list_categories is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_list_conflicts(
    app: tauri::AppHandle,
    include_resolved: Option<bool>,
) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        let rows = finora_core::list_conflicts(&conn, include_resolved.unwrap_or(false))?;
        return serde_json::to_value(rows).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, include_resolved);
        Err("mobile_list_conflicts is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_resolve_conflict(
    app: tauri::AppHandle,
    conflict_id: i64,
    resolution: String,
) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::resolve_conflict(&conn, conflict_id, &resolution);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, conflict_id, resolution);
        Err("mobile_resolve_conflict is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_dashboard(app: tauri::AppHandle, month: String) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::mobile_dashboard_snapshot(&conn, &month);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, month);
        Err("mobile_dashboard is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_get_config(app: tauri::AppHandle, key: String) -> Result<String, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return Ok(finora_core::get_meta(&conn, &key));
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, key);
        Err("mobile_get_config is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_set_config(app: tauri::AppHandle, key: String, value: String) -> Result<(), String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::set_meta(&conn, &key, &value);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, key, value);
        Err("mobile_set_config is only available on mobile".into())
    }
}

#[tauri::command]
async fn mobile_http_request(
    method: String,
    url: String,
    token: Option<String>,
    session_token: Option<String>,
    expected_cert_fp: Option<String>,
    body: Option<String>,
) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let res = mobile_net::http_request(
            &method,
            &url,
            token.as_deref(),
            session_token.as_deref(),
            expected_cert_fp.as_deref(),
            body.as_deref(),
            10_000,
        )
        .await?;
        return serde_json::to_value(res).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (method, url, token, session_token, expected_cert_fp, body);
        Err("mobile_http_request is only available on mobile".into())
    }
}

#[tauri::command]
async fn mobile_probe_lan(port: Option<u16>) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let list = mobile_net::probe_lan_subnet(port.unwrap_or(17421)).await;
        return serde_json::to_value(list).map_err(|e| e.to_string());
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = port;
        Err("mobile_probe_lan is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_upsert_accounts(app: tauri::AppHandle, accounts: serde_json::Value) -> Result<usize, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let arr = accounts.as_array().ok_or("accounts must be an array")?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::upsert_accounts(&conn, arr);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, accounts);
        Err("mobile_upsert_accounts is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_upsert_categories(app: tauri::AppHandle, categories: serde_json::Value) -> Result<usize, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let arr = categories.as_array().ok_or("categories must be an array")?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::upsert_categories(&conn, arr);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, categories);
        Err("mobile_upsert_categories is only available on mobile".into())
    }
}

#[tauri::command]
fn mobile_sync_splits(app: tauri::AppHandle, transactions: serde_json::Value) -> Result<serde_json::Value, String> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let arr = transactions.as_array().ok_or("transactions must be an array")?;
        let conn = finora_core::open_connection(&mobile_db_path(&app)?)?;
        return finora_core::sync_splits_and_repayments(&conn, arr);
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = (app, transactions);
        Err("mobile_sync_splits is only available on mobile".into())
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            discover_lan_servers,
            touchid_status,
            touchid_save,
            touchid_unlock,
            touchid_delete,
            open_external_url,
            open_bank_auth_window,
            mobile_sync_summary,
            mobile_list_txs,
            mobile_create_tx,
            mobile_update_tx,
            mobile_delete_tx,
            mobile_pending_outbox,
            mobile_mark_synced,
            mobile_apply_pull,
            mobile_set_cursor,
            mobile_verify_cert_pin,
            mobile_list_accounts,
            mobile_create_account,
            mobile_delete_account,
            mobile_list_categories,
            mobile_list_conflicts,
            mobile_resolve_conflict,
            mobile_dashboard,
            mobile_get_config,
            mobile_set_config,
            mobile_http_request,
            mobile_probe_lan,
            mobile_upsert_accounts,
            mobile_upsert_categories,
            mobile_sync_splits,
        ])
        .setup(|app| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            {
                use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
                use tauri::{Emitter, Manager};

                let settings_item = MenuItem::with_id(app, "settings", "Settings…", true, Some("CmdOrCtrl+,"))?;
                #[cfg(target_os = "macos")]
                let lock_accel = Some("Ctrl+Cmd+L");
                #[cfg(not(target_os = "macos"))]
                let lock_accel = Some("Ctrl+Shift+L");
                let lock_item = MenuItem::with_id(app, "lock", "Lock Screen", true, lock_accel)?;
                let sep1 = PredefinedMenuItem::separator(app)?;
                let quit_item = PredefinedMenuItem::quit(app, Some("Quit Finora"))?;
                let app_menu = Submenu::with_items(
                    app,
                    "Finora",
                    true,
                    &[&settings_item, &lock_item, &sep1, &quit_item],
                )?;

                let new_tx_item = MenuItem::with_id(app, "new-tx", "New Transaction", true, Some("CmdOrCtrl+N"))?;
                let sync_item = MenuItem::with_id(app, "sync-all", "Sync All", true, Some("CmdOrCtrl+R"))?;
                let file_menu = Submenu::with_items(app, "File", true, &[&new_tx_item, &sync_item])?;

                let edit_menu = Submenu::with_items(
                    app,
                    "Edit",
                    true,
                    &[
                        &PredefinedMenuItem::undo(app, None)?,
                        &PredefinedMenuItem::redo(app, None)?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::cut(app, None)?,
                        &PredefinedMenuItem::copy(app, None)?,
                        &PredefinedMenuItem::paste(app, None)?,
                        &PredefinedMenuItem::select_all(app, None)?,
                    ],
                )?;

                let window_menu = Submenu::with_items(
                    app,
                    "Window",
                    true,
                    &[
                        &PredefinedMenuItem::minimize(app, None)?,
                        &PredefinedMenuItem::maximize(app, None)?,
                        &PredefinedMenuItem::separator(app)?,
                        &PredefinedMenuItem::close_window(app, None)?,
                    ],
                )?;

                let menu = Menu::with_items(app, &[&app_menu, &file_menu, &edit_menu, &window_menu])?;
                app.set_menu(menu)?;
                app.on_menu_event(|app_handle, event| {
                    let id = event.id().as_ref();
                    if matches!(id, "settings" | "lock" | "new-tx" | "sync-all") {
                        let _ = app_handle.emit("menu-action", id);
                    }
                });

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
