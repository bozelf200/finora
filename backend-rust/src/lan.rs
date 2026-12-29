use crate::auth::user_count;
use crate::db::open_connection;
use crate::discovery::{detect_lan_ipv4, start_mdns_advertiser};
use crate::error::{AppError, AppResult};
use crate::routes::{build_router, AppState};
use crate::tls::ensure_lan_tls_cert;
use axum_server::Handle;
use mdns_sd::ServiceDaemon;
use serde::{Deserialize, Serialize};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub const DEFAULT_LAN_PORT: u16 = 17421;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LanSettings {
    pub lan_enabled: bool,
    pub port: u16,
    pub tls_enabled: bool,
}

impl Default for LanSettings {
    fn default() -> Self {
        Self {
            lan_enabled: false,
            port: DEFAULT_LAN_PORT,
            tls_enabled: true,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct LanStatus {
    pub lan_enabled: bool,
    pub lan_running: bool,
    pub port: u16,
    pub local_port: u16,
    pub tls_enabled: bool,
    pub scheme: String,
    pub lan_ip: String,
    pub url: String,
    pub tls_cert_fingerprint: String,
    pub mdns_active: bool,
    pub auth_configured: bool,
    pub is_lan_listener: bool,
}

struct ActiveLanHandle {
    handle: Handle,
    mdns: Option<ServiceDaemon>,
    port: u16,
    tls_enabled: bool,
    lan_ip: String,
    tls_cert_fingerprint: String,
}

pub struct LanSyncManager {
    data_dir: PathBuf,
    settings_path: PathBuf,
    local_port: u16,
    settings: RwLock<LanSettings>,
    active: Mutex<Option<ActiveLanHandle>>,
}

impl LanSyncManager {
    pub fn new(db_path: &Path, local_port: u16) -> Self {
        let data_dir = db_path
            .parent()
            .unwrap_or_else(|| Path::new("data"))
            .to_path_buf();
        let settings_path = data_dir.join("network.json");
        let loaded = fs::read_to_string(&settings_path)
            .ok()
            .and_then(|s| serde_json::from_str::<LanSettings>(&s).ok())
            .unwrap_or_default();
        Self {
            data_dir,
            settings_path,
            local_port,
            settings: RwLock::new(loaded),
            active: Mutex::new(None),
        }
    }

    pub fn saved_settings(&self) -> LanSettings {
        self.settings.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn status(&self, auth_configured: bool, is_lan_listener: bool) -> LanStatus {
        let settings = self.saved_settings();
        let guard = self.active.lock().ok();
        let active_ref = guard.as_ref().and_then(|g| g.as_ref());
        let lan_ip = active_ref
            .map(|a| a.lan_ip.clone())
            .or_else(detect_lan_ipv4)
            .unwrap_or_else(|| "127.0.0.1".into());
        let running = active_ref.is_some();
        let port = active_ref.map(|a| a.port).unwrap_or(settings.port);
        let tls_enabled = active_ref.map(|a| a.tls_enabled).unwrap_or(settings.tls_enabled);
        let scheme = if tls_enabled { "https" } else { "http" }.to_string();
        let cert_fp = active_ref
            .map(|a| a.tls_cert_fingerprint.clone())
            .unwrap_or_default();
        let mdns_active = active_ref.map(|a| a.mdns.is_some()).unwrap_or(false);
        let url = format!("{scheme}://{lan_ip}:{port}");
        LanStatus {
            lan_enabled: settings.lan_enabled,
            lan_running: running,
            port,
            local_port: self.local_port,
            tls_enabled,
            scheme,
            lan_ip,
            url,
            tls_cert_fingerprint: cert_fp,
            mdns_active,
            auth_configured,
            is_lan_listener,
        }
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.active.lock() {
            if let Some(prev) = guard.take() {
                prev.handle.shutdown();
                if let Some(daemon) = prev.mdns {
                    let _ = daemon.shutdown();
                }
            }
        }
    }

    fn persist_settings(&self, settings: &LanSettings) -> AppResult<()> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| AppError::internal(format!("Failed creating data dir: {e}")))?;
        let raw = serde_json::to_vec_pretty(settings)
            .map_err(|e| AppError::internal(format!("Failed serializing network settings: {e}")))?;
        fs::write(&self.settings_path, raw)
            .map_err(|e| AppError::internal(format!("Failed saving network.json: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.settings_path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    /// Starts or stops the dedicated LAN sync listener (`0.0.0.0:<port>`).
    /// Enforces that user authentication MUST be configured before exposing any LAN port.
    pub async fn apply(
        &self,
        new_settings: LanSettings,
        base_state: Arc<AppState>,
    ) -> AppResult<LanStatus> {
        if new_settings.port < 1024 {
            return Err(AppError::bad_request("LAN sync port must be between 1024 and 65535"));
        }
        if new_settings.port == self.local_port {
            return Err(AppError::bad_request(format!(
                "LAN sync port must differ from local loopback port ({})",
                self.local_port
            )));
        }

        let auth_configured = open_connection(&base_state.config.database_path)
            .map(|c| user_count(&c) > 0)
            .unwrap_or(false);

        if new_settings.lan_enabled && !auth_configured {
            return Err(AppError::bad_request(
                "Create an account (Argon2id login) before enabling LAN sync",
            ));
        }

        // Stop previous LAN listener cleanly before rebinding.
        self.stop();

        if new_settings.lan_enabled {
            let lan_ip = detect_lan_ipv4().unwrap_or_else(|| "127.0.0.1".into());
            let addr: SocketAddr = format!("0.0.0.0:{}", new_settings.port)
                .parse()
                .map_err(|e| AppError::bad_request(format!("Invalid LAN port: {e}")))?;

            let mut lan_cfg = base_state.config.clone();
            lan_cfg.bind_host = "0.0.0.0".into();
            lan_cfg.port = new_settings.port;

            let lan_state = Arc::new(AppState {
                config: lan_cfg,
                keyring: base_state.keyring.clone(),
                vault_cache: base_state.vault_cache.clone(),
                lan_manager: base_state.lan_manager.clone(),
                mcp_manager: base_state.mcp_manager.clone(),
                is_lan_listener: true,
                is_tls_listener: new_settings.tls_enabled,
            });
            let router = build_router(lan_state);
            let handle = Handle::new();
            let task_handle = handle.clone();

            let cert_fp = if new_settings.tls_enabled {
                let tls_id = ensure_lan_tls_cert(&self.data_dir, &lan_ip)
                    .await
                    .map_err(AppError::internal)?;
                let fp = tls_id.fingerprint_sha256.clone();
                let rustls_cfg = tls_id.rustls_config;
                tokio::spawn(async move {
                    if let Err(err) = axum_server::bind_rustls(addr, rustls_cfg)
                        .handle(task_handle)
                        .serve(router.into_make_service())
                        .await
                    {
                        eprintln!("[finora-lan] TLS listener stopped/error: {err}");
                    }
                });
                fp
            } else {
                tokio::spawn(async move {
                    if let Err(err) = axum_server::bind(addr)
                        .handle(task_handle)
                        .serve(router.into_make_service())
                        .await
                    {
                        eprintln!("[finora-lan] HTTP listener stopped/error: {err}");
                    }
                });
                String::new()
            };

            let mdns = start_mdns_advertiser(
                new_settings.port,
                &base_state.keyring.key_fingerprint,
                true,
                "0.0.0.0",
                new_settings.tls_enabled,
                &cert_fp,
            );

            if let Ok(mut guard) = self.active.lock() {
                *guard = Some(ActiveLanHandle {
                    handle,
                    mdns,
                    port: new_settings.port,
                    tls_enabled: new_settings.tls_enabled,
                    lan_ip,
                    tls_cert_fingerprint: cert_fp,
                });
            }
        }

        self.persist_settings(&new_settings)?;
        if let Ok(mut w) = self.settings.write() {
            *w = new_settings;
        }
        Ok(self.status(auth_configured, false))
    }
}
