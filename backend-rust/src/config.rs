use std::env;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct AppConfig {
    pub bind_host: String,
    pub port: u16,
    pub database_path: PathBuf,
    pub frontend_dist: PathBuf,
    pub master_key_file: PathBuf,
    pub master_key_env: Option<String>,
    pub passphrase_env: Option<String>,
    pub api_token: Option<String>,
    pub allowed_origins: Vec<String>,
    pub ecb_fx_url: String,
}

impl AppConfig {
    pub fn from_env() -> Self {
        let database_path = PathBuf::from(
            env::var("FINANCE_DB_PATH").unwrap_or_else(|_| "data/finance-os.sqlite".into()),
        );
        let master_key_file = env::var("FINANCE_MASTER_KEY_FILE")
            .map(PathBuf::from)
            .unwrap_or_else(|_| {
                database_path
                    .parent()
                    .unwrap_or_else(|| std::path::Path::new("data"))
                    .join(".master.key")
            });
        let allowed_origins = env::var("FINANCE_ALLOWED_ORIGINS")
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();

        Self {
            bind_host: env::var("FINANCE_BIND_HOST").unwrap_or_else(|_| "127.0.0.1".into()),
            port: env::var("FINANCE_PORT")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(3000),
            database_path,
            frontend_dist: PathBuf::from(
                env::var("FINANCE_FRONTEND_DIST").unwrap_or_else(|_| "frontend/static".into()),
            ),
            master_key_file,
            master_key_env: env::var("FINANCE_MASTER_KEY").ok().filter(|s| !s.trim().is_empty()),
            passphrase_env: env::var("FINANCE_PASSPHRASE").ok().filter(|s| !s.trim().is_empty()),
            api_token: env::var("FINANCE_API_TOKEN").ok().filter(|s| !s.trim().is_empty()),
            allowed_origins,
            ecb_fx_url: env::var("ECB_FX_URL").unwrap_or_else(|_| {
                "https://www.ecb.europa.eu/stats/eurofxref/eurofxref-daily.xml".into()
            }),
        }
    }

    pub fn is_loopback_bind(&self) -> bool {
        matches!(self.bind_host.as_str(), "127.0.0.1" | "localhost" | "::1")
    }
}
