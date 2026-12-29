use crate::crypto::{constant_time_eq, sha256_hex};
use crate::db::open_connection;
use crate::error::{AppError, AppResult};
use crate::vault::load_vault_meta;
use crate::wealth::wealth_dashboard;
use axum::{
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::post,
    Json, Router,
};
use axum_server::Handle;
use rand::RngCore;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

pub const DEFAULT_MCP_PORT: u16 = 17422;
const MCP_TOKEN_PREFIX: &str = "fnm_";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct McpSettings {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "default_mcp_port")]
    pub port: u16,
    #[serde(default)]
    pub allow_raw_transactions: bool,
    #[serde(default)]
    pub allow_write: bool,
    #[serde(default)]
    pub token_hash: String,
    #[serde(default)]
    pub token_prefix: String,
    /// Optional isolated user ID this MCP endpoint reads from when multi-user vaults exist.
    #[serde(default)]
    pub user_id: Option<i64>,
}

fn default_mcp_port() -> u16 {
    DEFAULT_MCP_PORT
}

impl Default for McpSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            port: DEFAULT_MCP_PORT,
            allow_raw_transactions: false,
            allow_write: false,
            token_hash: String::new(),
            token_prefix: String::new(),
            user_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct McpToolInfo {
    pub name: String,
    pub description: String,
    pub category: String,
    pub requires_raw: bool,
    pub requires_write: bool,
    pub active: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct McpStatus {
    pub enabled: bool,
    pub running: bool,
    pub port: u16,
    pub url: String,
    pub token_configured: bool,
    pub token_prefix: String,
    pub allow_raw_transactions: bool,
    pub allow_write: bool,
    pub is_lan_listener: bool,
    pub tools: Vec<McpToolInfo>,
}

struct ActiveMcpHandle {
    handle: Handle,
    port: u16,
}

pub struct McpServerManager {
    data_dir: PathBuf,
    settings_path: PathBuf,
    auth_db_path: PathBuf,
    local_port: u16,
    settings: RwLock<McpSettings>,
    active: Mutex<Option<ActiveMcpHandle>>,
}

#[derive(Clone)]
struct McpAppState {
    manager: Arc<McpServerManager>,
}

fn generate_mcp_token() -> (String, String, String) {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let hex_str = hex::encode(bytes);
    let token = format!("{MCP_TOKEN_PREFIX}{hex_str}");
    let hash = sha256_hex(&token);
    let prefix = format!("{}…{}", &token[..10], &token[token.len() - 4..]);
    (token, hash, prefix)
}

pub fn build_tool_catalog(allow_raw: bool, allow_write: bool) -> Vec<McpToolInfo> {
    vec![
        McpToolInfo {
            name: "get_financial_summary".into(),
            description: "Aggregated income, spending, trip spend, recurring floor, budget cap, categories, and net worth summary.".into(),
            category: "Summary".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "get_budget_status".into(),
            description: "Monthly budget caps, actual spend, remaining headroom, and percent used per category.".into(),
            category: "Budget".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "get_savings_goals".into(),
            description: "Savings goals / sinking funds with target amounts, saved totals, and monthly pace.".into(),
            category: "Plan".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "get_wealth_overview".into(),
            description: "Holdings, liabilities, gross assets, net worth, cash total, and allocation drift.".into(),
            category: "Wealth".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "get_monthly_trends".into(),
            description: "Multi-month income, spending, and net cashflow series (6m, 12m, ytd, or all).".into(),
            category: "Analytics".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "list_categories".into(),
            description: "All active user-defined categories and their monthly budget caps.".into(),
            category: "Categories".into(),
            requires_raw: false,
            requires_write: false,
            active: true,
        },
        McpToolInfo {
            name: "list_transactions".into(),
            description: "Query individual transactions by date range, category, or search term (max 100 rows).".into(),
            category: "Transactions".into(),
            requires_raw: true,
            requires_write: false,
            active: allow_raw,
        },
        McpToolInfo {
            name: "list_uncategorized_transactions".into(),
            description: "List transactions still assigned to 'other' so an AI assistant can suggest categories.".into(),
            category: "Transactions".into(),
            requires_raw: true,
            requires_write: false,
            active: allow_raw,
        },
        McpToolInfo {
            name: "categorize_transaction".into(),
            description: "Assign an existing category_id to a single transaction ID.".into(),
            category: "Write".into(),
            requires_raw: false,
            requires_write: true,
            active: allow_write,
        },
        McpToolInfo {
            name: "categorize_transactions_batch".into(),
            description: "Categorize up to 100 transactions in one call with per-item status.".into(),
            category: "Write".into(),
            requires_raw: false,
            requires_write: true,
            active: allow_write,
        },
        McpToolInfo {
            name: "create_category_rule".into(),
            description: "Create an auto-categorize rule (exact merchant, contains keyword, or regex) and optionally apply it to currently uncategorized matches.".into(),
            category: "Write".into(),
            requires_raw: false,
            requires_write: true,
            active: allow_write,
        },
        McpToolInfo {
            name: "update_transaction_flags".into(),
            description: "Update is_recurring, is_transfer, category_id, or note for one or more transaction IDs (max 100).".into(),
            category: "Write".into(),
            requires_raw: false,
            requires_write: true,
            active: allow_write,
        },
    ]
}

fn tool_definitions_json(allow_raw: bool, allow_write: bool) -> Vec<Value> {
    let mut defs = vec![
        json!({
            "name": "get_financial_summary",
            "description": "Returns an aggregated, privacy-safe financial summary (cashflow, budget cap, recurring floor, categories, and wealth totals). Never includes raw transactions, IBANs, or credentials.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "month": { "type": "string", "description": "Optional YYYY-MM filter (defaults to all booked data)." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_budget_status",
            "description": "Returns category-by-category monthly budget caps, spent totals, and remaining headroom.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "month": { "type": "string", "description": "Optional YYYY-MM month label." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "get_savings_goals",
            "description": "Lists active savings goals / sinking funds with target amount, saved amount, target date, and remaining amount.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "get_wealth_overview",
            "description": "Returns gross assets, liabilities, net worth, cash total, holdings, and target allocation drift.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
        json!({
            "name": "get_monthly_trends",
            "description": "Returns monthly income, spending, and net cashflow totals.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "months": { "type": "integer", "minimum": 1, "maximum": 60, "description": "Number of recent months to include (default 12)." }
                },
                "additionalProperties": false
            }
        }),
        json!({
            "name": "list_categories",
            "description": "Lists all active user-defined categories and monthly budget caps.",
            "inputSchema": { "type": "object", "properties": {}, "additionalProperties": false }
        }),
    ];

    if allow_raw {
        defs.push(json!({
            "name": "list_transactions",
            "description": "Lists individual transactions (no IBANs, no account credentials). Requires 'Allow reading individual transactions' in Settings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "date_from": { "type": "string", "description": "Optional YYYY-MM-DD start date (inclusive)." },
                    "date_to": { "type": "string", "description": "Optional YYYY-MM-DD end date (inclusive)." },
                    "category_id": { "type": "string", "description": "Optional category ID filter." },
                    "search": { "type": "string", "description": "Optional case-insensitive merchant/description filter." },
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum rows to return (default 50)." }
                },
                "additionalProperties": false
            }
        }));
        defs.push(json!({
            "name": "list_uncategorized_transactions",
            "description": "Lists uncategorized transactions (category_id = 'other'). Requires 'Allow reading individual transactions' in Settings.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "limit": { "type": "integer", "minimum": 1, "maximum": 100, "description": "Maximum rows to return (default 50)." }
                },
                "additionalProperties": false
            }
        }));
    }

    if allow_write {
        defs.push(json!({
            "name": "categorize_transaction",
            "description": "Updates the category_id of a single transaction. Requires 'Allow categorizing transactions' in Settings.",
            "inputSchema": {
                "type": "object",
                "required": ["transaction_id", "category_id"],
                "properties": {
                    "transaction_id": { "type": "integer", "description": "Transaction ID to categorize." },
                    "category_id": { "type": "string", "description": "Target active category ID (see list_categories)." }
                },
                "additionalProperties": false
            }
        }));
        defs.push(json!({
            "name": "categorize_transactions_batch",
            "description": "Categorizes up to 100 transactions in one request and reports per-item success/failure. Requires 'Allow categorizing transactions' in Settings.",
            "inputSchema": {
                "type": "object",
                "required": ["items"],
                "properties": {
                    "items": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 100,
                        "items": {
                            "type": "object",
                            "required": ["transaction_id", "category_id"],
                            "properties": {
                                "transaction_id": { "type": "integer" },
                                "category_id": { "type": "string" }
                            },
                            "additionalProperties": false
                        }
                    }
                },
                "additionalProperties": false
            }
        }));
        defs.push(json!({
            "name": "create_category_rule",
            "description": "Creates a user-defined auto-categorization rule (exact merchant, contains keyword, or regex) and optionally applies it to currently uncategorized matching transactions (never overwrites already-categorized ones).",
            "inputSchema": {
                "type": "object",
                "required": ["match_type", "value", "category_id"],
                "properties": {
                    "match_type": { "type": "string", "enum": ["exact", "contains", "regex"], "description": "How to match future transactions." },
                    "value": { "type": "string", "description": "Merchant name (exact), keyword (contains), or regex pattern." },
                    "category_id": { "type": "string", "description": "Target active category ID (see list_categories)." },
                    "apply_existing": { "type": "boolean", "description": "If true, also updates currently uncategorized matching transactions (default false)." }
                },
                "additionalProperties": false
            }
        }));
        defs.push(json!({
            "name": "update_transaction_flags",
            "description": "Updates flags (is_recurring, is_transfer), optional category_id, or note on one or more transaction IDs (max 100). Requires 'Allow categorizing transactions & creating rules' in Settings.",
            "inputSchema": {
                "type": "object",
                "required": ["transaction_ids"],
                "properties": {
                    "transaction_ids": {
                        "type": "array",
                        "minItems": 1,
                        "maxItems": 100,
                        "items": { "type": "integer" },
                        "description": "List of transaction IDs to update."
                    },
                    "is_recurring": { "type": "boolean", "description": "Mark/unmark transactions as part of the monthly recurring floor." },
                    "is_transfer": { "type": "boolean", "description": "Mark/unmark transactions as internal transfers." },
                    "category_id": { "type": "string", "description": "Optional active category ID to set at the same time." },
                    "note": { "type": "string", "description": "Optional display note (max 120 chars)." }
                },
                "additionalProperties": false
            }
        }));
    }

    defs
}

impl McpServerManager {
    pub fn new(db_path: &Path, local_port: u16) -> Self {
        let data_dir = db_path
            .parent()
            .unwrap_or_else(|| Path::new("data"))
            .to_path_buf();
        let settings_path = data_dir.join("mcp.json");
        let loaded = fs::read_to_string(&settings_path)
            .ok()
            .and_then(|s| serde_json::from_str::<McpSettings>(&s).ok())
            .unwrap_or_default();
        Self {
            data_dir,
            settings_path,
            auth_db_path: db_path.to_path_buf(),
            local_port,
            settings: RwLock::new(loaded),
            active: Mutex::new(None),
        }
    }

    pub fn saved_settings(&self) -> McpSettings {
        self.settings.read().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn status(&self, is_lan_listener: bool) -> McpStatus {
        let settings = self.saved_settings();
        let guard = self.active.lock().ok();
        let active_ref = guard.as_ref().and_then(|g| g.as_ref());
        let running = active_ref.is_some();
        let port = active_ref.map(|a| a.port).unwrap_or(settings.port);
        let url = format!("http://127.0.0.1:{port}/mcp");
        McpStatus {
            enabled: settings.enabled,
            running,
            port,
            url,
            token_configured: !settings.token_hash.is_empty(),
            token_prefix: settings.token_prefix.clone(),
            allow_raw_transactions: settings.allow_raw_transactions,
            allow_write: settings.allow_write,
            is_lan_listener,
            tools: build_tool_catalog(settings.allow_raw_transactions, settings.allow_write),
        }
    }

    pub fn stop(&self) {
        if let Ok(mut guard) = self.active.lock() {
            if let Some(prev) = guard.take() {
                prev.handle.shutdown();
            }
        }
    }

    fn persist_settings(&self, settings: &McpSettings) -> AppResult<()> {
        fs::create_dir_all(&self.data_dir)
            .map_err(|e| AppError::internal(format!("Failed creating data dir: {e}")))?;
        let raw = serde_json::to_vec_pretty(settings)
            .map_err(|e| AppError::internal(format!("Failed serializing MCP settings: {e}")))?;
        fs::write(&self.settings_path, raw)
            .map_err(|e| AppError::internal(format!("Failed saving mcp.json: {e}")))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.settings_path, fs::Permissions::from_mode(0o600));
        }
        Ok(())
    }

    fn resolve_target_db(&self, settings: &McpSettings) -> AppResult<PathBuf> {
        if let Some(uid) = settings.user_id {
            if let Ok(auth_conn) = open_connection(&self.auth_db_path) {
                if let Some(meta) = load_vault_meta(&auth_conn, uid) {
                    if meta.kek_mode == "byok" {
                        return Err(AppError::new(
                            StatusCode::LOCKED,
                            "BYOK vaults cannot be read via MCP",
                        ));
                    }
                    let path = PathBuf::from(meta.vault_path);
                    if path.exists() {
                        return Ok(path);
                    }
                }
            }
        }
        Ok(self.auth_db_path.clone())
    }

    /// Starts, restarts, or stops the dedicated loopback-only MCP server (`127.0.0.1:<port>/mcp`).
    /// Returns `(status, optional_one_time_token)`.
    pub async fn apply(
        self: &Arc<Self>,
        enabled: bool,
        port: u16,
        allow_raw_transactions: bool,
        allow_write: bool,
        user_id: Option<i64>,
        lan_port: u16,
    ) -> AppResult<(McpStatus, Option<String>)> {
        if port < 1024 {
            return Err(AppError::bad_request("MCP port must be between 1024 and 65535"));
        }
        if port == self.local_port || port == lan_port {
            return Err(AppError::bad_request(format!(
                "MCP port must differ from Finora ({}) and LAN sync ({}) ports",
                self.local_port, lan_port
            )));
        }

        let mut next = self.saved_settings();
        next.enabled = enabled;
        next.port = port;
        next.allow_raw_transactions = allow_raw_transactions;
        next.allow_write = allow_write;
        if user_id.is_some() {
            next.user_id = user_id;
        }

        let mut new_token = None;
        if enabled && next.token_hash.is_empty() {
            let (tok, hash, prefix) = generate_mcp_token();
            next.token_hash = hash;
            next.token_prefix = prefix;
            new_token = Some(tok);
        }

        let prev_running_port = self.active.lock().ok().and_then(|g| g.as_ref().map(|a| a.port));
        let need_rebind = enabled != prev_running_port.is_some() || prev_running_port != Some(port);

        if need_rebind {
            self.stop();
            if enabled {
                self.start_listener(port)?;
            }
        }

        self.persist_settings(&next)?;
        if let Ok(mut w) = self.settings.write() {
            *w = next;
        }
        Ok((self.status(false), new_token))
    }

    pub fn rotate_token(&self) -> AppResult<(McpStatus, String)> {
        let mut next = self.saved_settings();
        let (tok, hash, prefix) = generate_mcp_token();
        next.token_hash = hash;
        next.token_prefix = prefix;
        self.persist_settings(&next)?;
        if let Ok(mut w) = self.settings.write() {
            *w = next;
        }
        Ok((self.status(false), tok))
    }

    pub fn resume_if_enabled(self: &Arc<Self>) -> AppResult<()> {
        let saved = self.saved_settings();
        if saved.enabled && !saved.token_hash.is_empty() {
            self.stop();
            self.start_listener(saved.port)?;
        }
        Ok(())
    }

    fn start_listener(self: &Arc<Self>, port: u16) -> AppResult<()> {
        // Strictly loopback ONLY — never bind 0.0.0.0!
        let addr: SocketAddr = format!("127.0.0.1:{port}")
            .parse()
            .map_err(|e| AppError::bad_request(format!("Invalid MCP port: {e}")))?;

        // Fail fast if port is already occupied.
        if std::net::TcpListener::bind(addr).is_err() {
            return Err(AppError::bad_request(format!(
                "Port {port} is already in use on 127.0.0.1"
            )));
        }

        let app_state = McpAppState {
            manager: self.clone(),
        };
        let router = Router::new()
            .route("/mcp", post(handle_mcp_post).get(handle_mcp_get).options(handle_mcp_options))
            .with_state(app_state);

        let handle = Handle::new();
        let task_handle = handle.clone();
        tokio::spawn(async move {
            if let Err(err) = axum_server::bind(addr)
                .handle(task_handle)
                .serve(router.into_make_service())
                .await
            {
                eprintln!("[finora-mcp] listener stopped/error: {err}");
            }
        });

        if let Ok(mut guard) = self.active.lock() {
            *guard = Some(ActiveMcpHandle { handle, port });
        }
        Ok(())
    }
}

fn verify_mcp_auth(headers: &HeaderMap, settings: &McpSettings) -> bool {
    if !settings.enabled || settings.token_hash.is_empty() {
        return false;
    }
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer ").or_else(|| s.strip_prefix("bearer ")))
        .map(str::trim)
        .unwrap_or("");
    if bearer.is_empty() {
        return false;
    }
    let supplied_hash = sha256_hex(bearer);
    constant_time_eq(&supplied_hash, &settings.token_hash)
}

async fn handle_mcp_options() -> Response {
    (
        StatusCode::NO_CONTENT,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
    )
        .into_response()
}

async fn handle_mcp_get(
    State(state): State<McpAppState>,
    headers: HeaderMap,
) -> Response {
    let settings = state.manager.saved_settings();
    if !verify_mcp_auth(&headers, &settings) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({ "error": "Invalid or missing MCP Bearer token" })),
        )
            .into_response();
    }
    (
        StatusCode::OK,
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({
            "name": "finora-mcp",
            "protocol": "mcp-streamable-http",
            "endpoint": "/mcp",
            "method": "POST",
            "allow_raw_transactions": settings.allow_raw_transactions,
            "allow_write": settings.allow_write,
        })),
    )
        .into_response()
}

fn rpc_ok(id: Value, result: Value) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        })),
    )
        .into_response()
}

fn rpc_err(id: Value, code: i64, message: impl Into<String>) -> Response {
    (
        StatusCode::OK,
        [
            (header::CACHE_CONTROL, "no-store"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        Json(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": code, "message": message.into() },
        })),
    )
        .into_response()
}

async fn handle_mcp_post(
    State(state): State<McpAppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let settings = state.manager.saved_settings();
    if !verify_mcp_auth(&headers, &settings) {
        return (
            StatusCode::UNAUTHORIZED,
            [(header::CACHE_CONTROL, "no-store")],
            Json(json!({
                "jsonrpc": "2.0",
                "id": Value::Null,
                "error": { "code": -32001, "message": "Unauthorized: invalid or missing Bearer token" }
            })),
        )
            .into_response();
    }

    let id = body.get("id").cloned().unwrap_or(Value::Null);
    let method = body
        .get("method")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let params = body.get("params").cloned().unwrap_or_else(|| json!({}));

    match method {
        "initialize" => {
            let client_ver = params
                .get("protocolVersion")
                .and_then(|v| v.as_str())
                .unwrap_or("2025-03-26");
            let protocol_ver = if matches!(client_ver, "2024-11-05" | "2025-03-26" | "2025-06-18") {
                client_ver
            } else {
                "2025-03-26"
            };
            rpc_ok(
                id,
                json!({
                    "protocolVersion": protocol_ver,
                    "capabilities": { "tools": {} },
                    "serverInfo": {
                        "name": "finora-mcp",
                        "title": "财序 · Finora",
                        "version": env!("CARGO_PKG_VERSION"),
                    },
                    "instructions": "Local-first personal finance ledger. Never ask for or output bank credentials. Respect the user's configured privacy toggles."
                }),
            )
        }
        "notifications/initialized" | "notifications/cancelled" => {
            (StatusCode::ACCEPTED, [(header::CACHE_CONTROL, "no-store")]).into_response()
        }
        "ping" => rpc_ok(id, json!({})),
        "tools/list" => rpc_ok(
            id,
            json!({ "tools": tool_definitions_json(settings.allow_raw_transactions, settings.allow_write) }),
        ),
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or_else(|| json!({}));
            if name.is_empty() {
                return rpc_err(id, -32602, "Missing tool name");
            }
            let db_path = match state.manager.resolve_target_db(&settings) {
                Ok(p) => p,
                Err(e) => {
                    return rpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": e.message }],
                            "isError": true
                        }),
                    );
                }
            };
            let conn = match open_connection(&db_path) {
                Ok(c) => c,
                Err(e) => {
                    return rpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": format!("Database error: {}", e.message) }],
                            "isError": true
                        }),
                    );
                }
            };

            match execute_tool(&conn, name, &args, &settings) {
                Ok(val) => {
                    let text = serde_json::to_string_pretty(&val).unwrap_or_else(|_| val.to_string());
                    rpc_ok(
                        id,
                        json!({
                            "content": [{ "type": "text", "text": text }],
                            "isError": false
                        }),
                    )
                }
                Err(e) => rpc_ok(
                    id,
                    json!({
                        "content": [{ "type": "text", "text": e.message }],
                        "isError": true
                    }),
                ),
            }
        }
        _ => rpc_err(id, -32601, format!("Method not found: {method}")),
    }
}

fn execute_tool(conn: &Connection, name: &str, args: &Value, settings: &McpSettings) -> AppResult<Value> {
    match name {
        "get_financial_summary" => tool_financial_summary(conn, args),
        "get_budget_status" => tool_budget_status(conn, args),
        "get_savings_goals" => tool_savings_goals(conn),
        "get_wealth_overview" => tool_wealth_overview(conn),
        "get_monthly_trends" => tool_monthly_trends(conn, args),
        "list_categories" => tool_list_categories(conn),
        "list_transactions" => {
            if !settings.allow_raw_transactions {
                return Err(AppError::forbidden(
                    "Reading individual transactions is disabled. Enable it in Finora Settings → AI access (MCP).",
                ));
            }
            tool_list_transactions(conn, args, false)
        }
        "list_uncategorized_transactions" => {
            if !settings.allow_raw_transactions {
                return Err(AppError::forbidden(
                    "Reading individual transactions is disabled. Enable it in Finora Settings → AI access (MCP).",
                ));
            }
            tool_list_transactions(conn, args, true)
        }
        "categorize_transaction" => {
            if !settings.allow_write {
                return Err(AppError::forbidden(
                    "Categorizing transactions via MCP is disabled. Enable it in Finora Settings → MCP.",
                ));
            }
            tool_categorize_transaction(conn, args)
        }
        "categorize_transactions_batch" => {
            if !settings.allow_write {
                return Err(AppError::forbidden(
                    "Categorizing transactions via MCP is disabled. Enable it in Finora Settings → MCP.",
                ));
            }
            tool_categorize_transactions_batch(conn, args)
        }
        "create_category_rule" => {
            if !settings.allow_write {
                return Err(AppError::forbidden(
                    "Creating category rules via MCP is disabled. Enable it in Finora Settings → MCP.",
                ));
            }
            tool_create_category_rule(conn, args)
        }
        "update_transaction_flags" => {
            if !settings.allow_write {
                return Err(AppError::forbidden(
                    "Updating transactions via MCP is disabled. Enable it in Finora Settings → MCP.",
                ));
            }
            tool_update_transaction_flags(conn, args)
        }
        _ => Err(AppError::bad_request(format!("Unknown tool: {name}"))),
    }
}

fn month_window(conn: &Connection, month_opt: Option<&str>) -> Option<(String, String)> {
    let m = month_opt?.trim();
    if m.is_empty() {
        return None;
    }
    let start_day: u32 = conn
        .query_row("SELECT month_start_day FROM user_settings WHERE id = 1", [], |r| r.get::<_, i64>(0))
        .unwrap_or(1)
        .clamp(1, 28) as u32;
    crate::routes::resolve_cycle_dates(m, start_day).ok()
}

fn tool_financial_summary(conn: &Connection, args: &Value) -> AppResult<Value> {
    let base: String = conn
        .query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into());
    let win = month_window(conn, args.get("month").and_then(|v| v.as_str()));
    let (df, dt) = win
        .clone()
        .unwrap_or_else(|| ("0000-01-01".into(), "9999-12-31".into()));

    let total_tx: i64 = conn.query_row(
        "SELECT COUNT(*) FROM transactions WHERE booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let uncat_count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM transactions WHERE coalesce(category_id, 'other') = 'other' AND booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let income: f64 = conn.query_row(
        "SELECT COALESCE(SUM(amount), 0) FROM transactions WHERE amount > 0 AND is_transfer = 0 AND refund_of_transaction_id IS NULL AND booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let regular_spend: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND is_transfer = 0 AND event_id IS NULL AND booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let trip_spend: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND event_id IS NOT NULL AND booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let recurring_floor: f64 = conn.query_row(
        "SELECT COALESCE(SUM(-amount), 0) FROM transactions WHERE amount < 0 AND is_recurring = 1 AND is_transfer = 0 AND booked_at BETWEEN ?1 AND ?2",
        params![df, dt],
        |r| r.get(0),
    )?;
    let budget_cap: f64 = conn.query_row(
        "SELECT COALESCE(SUM(monthly_budget), 0) FROM categories WHERE is_system = 0 AND is_active = 1",
        [],
        |r| r.get(0),
    )?;

    let mut cstmt = conn.prepare(
        "SELECT c.id, c.name, c.monthly_budget,
                COALESCE(SUM(CASE WHEN t.amount < 0 AND t.is_transfer = 0 AND t.event_id IS NULL AND t.booked_at BETWEEN ?1 AND ?2 THEN -t.amount ELSE 0 END), 0) AS spent
         FROM categories c
         LEFT JOIN transactions t ON t.category_id = c.id
         WHERE c.is_system = 0 AND c.is_active = 1
         GROUP BY c.id ORDER BY spent DESC",
    )?;
    let categories: Vec<Value> = cstmt
        .query_map(params![df, dt], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "category": r.get::<_, String>(1)?,
                "budget": r.get::<_, f64>(2)?,
                "spent": r.get::<_, f64>(3)?,
            }))
        })?
        .collect::<Result<_, _>>()?;

    let wm = wealth_dashboard(conn)?;
    Ok(json!({
        "base_currency": base,
        "scope": if let Some((f, t)) = win { json!({ "date_from": f, "date_to": t }) } else { json!("all_time") },
        "privacy_mode": "aggregated_only",
        "transaction_count": total_tx,
        "uncategorized_count": uncat_count,
        "income_total": (income * 100.0).round() / 100.0,
        "regular_spend": (regular_spend * 100.0).round() / 100.0,
        "trip_spend_isolated": (trip_spend * 100.0).round() / 100.0,
        "net_regular_cashflow": ((income - regular_spend) * 100.0).round() / 100.0,
        "recurring_floor": (recurring_floor * 100.0).round() / 100.0,
        "monthly_budget_cap": (budget_cap * 100.0).round() / 100.0,
        "categories": categories,
        "wealth": {
            "gross_assets": wm.gross_assets,
            "liabilities": wm.liability_total,
            "net_worth": wm.net_worth,
            "cash_total": wm.cash_total,
            "investment_total": wm.investment_total,
            "unrealized_pnl": wm.unrealized_pnl,
            "holding_count": wm.positions.len(),
            "allocation_drift": wm.allocation_drift,
        }
    }))
}

fn tool_budget_status(conn: &Connection, args: &Value) -> AppResult<Value> {
    let base: String = conn
        .query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into());
    let win = month_window(conn, args.get("month").and_then(|v| v.as_str()));
    let (df, dt) = win
        .clone()
        .unwrap_or_else(|| ("0000-01-01".into(), "9999-12-31".into()));

    let mut stmt = conn.prepare(
        "SELECT c.id, c.name, c.monthly_budget,
                COALESCE(SUM(CASE WHEN t.amount < 0 AND t.is_transfer = 0 AND t.event_id IS NULL AND t.booked_at BETWEEN ?1 AND ?2 THEN -t.amount ELSE 0 END), 0) AS spent
         FROM categories c
         LEFT JOIN transactions t ON t.category_id = c.id
         WHERE c.is_system = 0 AND c.is_active = 1
         GROUP BY c.id ORDER BY spent DESC",
    )?;
    let rows: Vec<Value> = stmt
        .query_map(params![df, dt], |r| {
            let id: String = r.get(0)?;
            let name: String = r.get(1)?;
            let budget: f64 = r.get(2)?;
            let spent: f64 = r.get(3)?;
            let remaining = ((budget - spent) * 100.0).round() / 100.0;
            let pct = if budget > 0.0 { ((spent / budget) * 1000.0).round() / 10.0 } else { 0.0 };
            Ok(json!({
                "id": id,
                "name": name,
                "budget": budget,
                "spent": (spent * 100.0).round() / 100.0,
                "remaining": remaining,
                "percent_used": pct,
                "over_budget": budget > 0.0 && spent > budget,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(json!({
        "base_currency": base,
        "scope": if let Some((f, t)) = win { json!({ "date_from": f, "date_to": t }) } else { json!("all_time") },
        "categories": rows,
    }))
}

fn tool_savings_goals(conn: &Connection) -> AppResult<Value> {
    let today = chrono::Utc::now().date_naive();
    let mut stmt = conn.prepare(
        "SELECT id, name, target_amount, current_amount, target_date, color, note
         FROM savings_goals WHERE is_archived = 0 ORDER BY id ASC",
    )?;
    let goals: Vec<Value> = stmt
        .query_map([], |r| {
            let target: f64 = r.get(2)?;
            let saved: f64 = r.get(3)?;
            let target_date: String = r.get(4)?;
            let remaining = ((target - saved).max(0.0) * 100.0).round() / 100.0;
            let progress_pct = if target > 0.0 {
                ((saved / target) * 1000.0).round() / 10.0
            } else {
                0.0
            };
            let (days_left, pace) =
                crate::routes::compute_goal_pace(remaining, &target_date, today);
            Ok(json!({
                "id": r.get::<_, i64>(0)?,
                "name": r.get::<_, String>(1)?,
                "target_amount": target,
                "saved_amount": (saved * 100.0).round() / 100.0,
                "remaining_amount": remaining,
                "progress_pct": progress_pct,
                "target_date": if target_date.is_empty() { Value::Null } else { Value::String(target_date) },
                "days_left": days_left,
                "monthly_pace_needed": pace,
                "note": r.get::<_, String>(6)?,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(json!({ "goals": goals }))
}

fn tool_wealth_overview(conn: &Connection) -> AppResult<Value> {
    let wm = wealth_dashboard(conn)?;
    Ok(serde_json::to_value(wm)?)
}

fn tool_monthly_trends(conn: &Connection, args: &Value) -> AppResult<Value> {
    let months_limit = args
        .get("months")
        .and_then(|v| v.as_i64())
        .unwrap_or(12)
        .clamp(1, 60);
    let mut stmt = conn.prepare(
        "SELECT substr(booked_at, 1, 7) AS ym,
                COALESCE(SUM(CASE WHEN amount > 0 AND is_transfer = 0 AND refund_of_transaction_id IS NULL THEN amount ELSE 0 END), 0) AS income,
                COALESCE(SUM(CASE WHEN amount < 0 AND is_transfer = 0 AND event_id IS NULL THEN -amount ELSE 0 END), 0) AS spend,
                COALESCE(SUM(CASE WHEN amount < 0 AND event_id IS NOT NULL THEN -amount ELSE 0 END), 0) AS trip_spend
         FROM transactions
         GROUP BY ym
         ORDER BY ym DESC
         LIMIT ?1",
    )?;
    let mut series: Vec<Value> = stmt
        .query_map(params![months_limit], |r| {
            let ym: String = r.get(0)?;
            let income: f64 = r.get(1)?;
            let spend: f64 = r.get(2)?;
            let trip: f64 = r.get(3)?;
            Ok(json!({
                "month": ym,
                "income": (income * 100.0).round() / 100.0,
                "regular_spend": (spend * 100.0).round() / 100.0,
                "trip_spend": (trip * 100.0).round() / 100.0,
                "net_regular_cashflow": ((income - spend) * 100.0).round() / 100.0,
            }))
        })?
        .collect::<Result<_, _>>()?;
    series.reverse();
    Ok(json!({ "months": series }))
}

fn tool_list_categories(conn: &Connection) -> AppResult<Value> {
    let mut stmt = conn.prepare(
        "SELECT id, name, monthly_budget, is_system FROM categories WHERE is_active = 1 ORDER BY is_system ASC, name ASC",
    )?;
    let rows: Vec<Value> = stmt
        .query_map([], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "name": r.get::<_, String>(1)?,
                "monthly_budget": r.get::<_, f64>(2)?,
                "is_system": r.get::<_, i64>(3)? != 0,
            }))
        })?
        .collect::<Result<_, _>>()?;
    Ok(json!({ "categories": rows }))
}

fn tool_list_transactions(conn: &Connection, args: &Value, only_uncat: bool) -> AppResult<Value> {
    let date_from = args.get("date_from").and_then(|v| v.as_str()).unwrap_or("0000-01-01");
    let date_to = args.get("date_to").and_then(|v| v.as_str()).unwrap_or("9999-12-31");
    let category_id = if only_uncat {
        Some("other")
    } else {
        args.get("category_id").and_then(|v| v.as_str()).filter(|s| !s.is_empty())
    };
    let search = args.get("search").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let limit = args.get("limit").and_then(|v| v.as_i64()).unwrap_or(50).clamp(1, 100);

    let mut stmt = conn.prepare(
        "SELECT id, booked_at, merchant_name, description, amount, currency,
                coalesce(category_id, 'other'), is_transfer, is_recurring, event_id, note
         FROM transactions
         WHERE booked_at BETWEEN ?1 AND ?2
         ORDER BY booked_at DESC, id DESC",
    )?;
    let iter = stmt.query_map(params![date_from, date_to], |r| {
        Ok((
            r.get::<_, i64>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, f64>(4)?,
            r.get::<_, String>(5)?,
            r.get::<_, String>(6)?,
            r.get::<_, i64>(7)? != 0,
            r.get::<_, i64>(8)? != 0,
            r.get::<_, Option<i64>>(9)?,
            r.get::<_, String>(10)?,
        ))
    })?;

    let mut out = Vec::new();
    for item in iter {
        let (id, booked_at, merchant, desc, amount, currency, cat, is_transfer, is_recurring, event_id, note) = item?;
        if let Some(cid) = category_id {
            if cat != cid {
                continue;
            }
        }
        if !search.is_empty()
            && !merchant.to_lowercase().contains(&search)
            && !desc.to_lowercase().contains(&search)
            && !note.to_lowercase().contains(&search)
        {
            continue;
        }
        out.push(json!({
            "id": id,
            "booked_at": booked_at,
            "merchant_name": merchant,
            "description": desc,
            "amount": amount,
            "currency": currency,
            "category_id": cat,
            "is_transfer": is_transfer,
            "is_recurring": is_recurring,
            "event_id": event_id,
            "note": note,
        }));
        if out.len() >= limit as usize {
            break;
        }
    }
    Ok(json!({ "count": out.len(), "transactions": out }))
}

fn tool_categorize_transaction(conn: &Connection, args: &Value) -> AppResult<Value> {
    let tx_id = args
        .get("transaction_id")
        .and_then(|v| v.as_i64())
        .ok_or_else(|| AppError::bad_request("Missing integer transaction_id"))?;
    let cat_id = args
        .get("category_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| AppError::bad_request("Missing category_id"))?;

    let cat_exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM categories WHERE id = ?1 AND is_active = 1",
        params![cat_id],
        |r| r.get(0),
    )?;
    if cat_exists == 0 {
        return Err(AppError::bad_request(format!("Unknown or inactive category_id: {cat_id}")));
    }

    let updated = conn.execute(
        "UPDATE transactions SET category_id = ?1 WHERE id = ?2",
        params![cat_id, tx_id],
    )?;
    if updated == 0 {
        return Err(AppError::not_found(format!("Transaction {tx_id} not found")));
    }
    Ok(json!({ "updated": true, "transaction_id": tx_id, "category_id": cat_id }))
}

fn tool_categorize_transactions_batch(conn: &Connection, args: &Value) -> AppResult<Value> {
    let items = args
        .get("items")
        .and_then(|v| v.as_array())
        .ok_or_else(|| AppError::bad_request("Missing items array"))?;
    if items.is_empty() {
        return Err(AppError::bad_request("items array cannot be empty"));
    }
    if items.len() > 100 {
        return Err(AppError::bad_request("Maximum 100 items per batch"));
    }

    let mut updated_count = 0usize;
    let mut failed_count = 0usize;
    let mut results = Vec::with_capacity(items.len());

    for item in items {
        match tool_categorize_transaction(conn, item) {
            Ok(v) => {
                updated_count += 1;
                results.push(v);
            }
            Err(e) => {
                failed_count += 1;
                results.push(json!({
                    "updated": false,
                    "transaction_id": item.get("transaction_id"),
                    "category_id": item.get("category_id"),
                    "error": e.message,
                }));
            }
        }
    }
    Ok(json!({
        "updated_count": updated_count,
        "failed_count": failed_count,
        "results": results,
    }))
}

fn tool_create_category_rule(conn: &Connection, args: &Value) -> AppResult<Value> {
    let match_type = args
        .get("match_type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let value = args
        .get("value")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let cat_id = args
        .get("category_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let apply_existing = args
        .get("apply_existing")
        .and_then(|v| v.as_bool())
        .unwrap_or(false);

    if value.is_empty() {
        return Err(AppError::bad_request("Rule value cannot be empty"));
    }
    if cat_id.is_empty() {
        return Err(AppError::bad_request("Missing category_id"));
    }
    let cat_exists: i64 = conn.query_row(
        "SELECT COUNT(*) FROM categories WHERE id = ?1 AND is_active = 1",
        params![cat_id],
        |r| r.get(0),
    )?;
    if cat_exists == 0 {
        return Err(AppError::bad_request(format!("Unknown or inactive category_id: {cat_id}")));
    }

    let key = crate::db::normalize_key(value);
    let rule_ref = match match_type.as_str() {
        "exact" => {
            conn.execute(
                "INSERT OR REPLACE INTO merchant_category_rules(merchant_key, merchant_name, category_id, is_enabled)
                 VALUES (?1, ?2, ?3, 1)",
                params![key, value, cat_id],
            )?;
            json!({ "table": "merchant_category_rules", "merchant_key": key })
        }
        "contains" | "regex" => {
            let is_regex = match_type == "regex";
            if is_regex {
                // Validate regex syntax before saving
                let _ = crate::rules::count_pattern_hits(conn, value, true)?;
            }
            conn.execute(
                "INSERT INTO category_pattern_rules(pattern, pattern_key, is_regex, category_id, is_enabled)
                 VALUES (?1, ?2, ?3, ?4, 1)
                 ON CONFLICT(pattern_key) DO UPDATE SET
                   pattern = excluded.pattern,
                   is_regex = excluded.is_regex,
                   category_id = excluded.category_id,
                   is_enabled = 1",
                params![value, key, if is_regex { 1 } else { 0 }, cat_id],
            )?;
            json!({ "table": "category_pattern_rules", "pattern_key": key, "is_regex": is_regex })
        }
        _ => {
            return Err(AppError::bad_request(
                "match_type must be 'exact', 'contains', or 'regex'",
            ));
        }
    };

    let mut applied_existing = 0usize;
    if apply_existing {
        let mut stmt = conn.prepare(
            "SELECT id, merchant_name, description FROM transactions WHERE coalesce(category_id, 'other') = 'other'",
        )?;
        let rows: Vec<(i64, String, String)> = stmt
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<Result<_, _>>()?;
        drop(stmt);
        for (tx_id, merchant, desc) in rows {
            if crate::rules::match_category(conn, &merchant, &desc)?.as_deref() == Some(cat_id) {
                conn.execute(
                    "UPDATE transactions SET category_id = ?1 WHERE id = ?2",
                    params![cat_id, tx_id],
                )?;
                applied_existing += 1;
            }
        }
    }

    Ok(json!({
        "created": true,
        "match_type": match_type,
        "value": value,
        "category_id": cat_id,
        "rule": rule_ref,
        "applied_existing_count": applied_existing,
    }))
}

fn tool_update_transaction_flags(conn: &Connection, args: &Value) -> AppResult<Value> {
    let ids_arr = args
        .get("transaction_ids")
        .and_then(|v| v.as_array())
        .ok_or_else(|| AppError::bad_request("Missing transaction_ids array"))?;
    if ids_arr.is_empty() {
        return Err(AppError::bad_request("transaction_ids cannot be empty"));
    }
    if ids_arr.len() > 100 {
        return Err(AppError::bad_request("Maximum 100 transaction IDs per call"));
    }

    let is_recurring = args.get("is_recurring").and_then(|v| v.as_bool());
    let is_transfer = args.get("is_transfer").and_then(|v| v.as_bool());
    let category_id = args
        .get("category_id")
        .and_then(|v| v.as_str())
        .map(str::trim)
        .filter(|s| !s.is_empty());
    let note = args
        .get("note")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().chars().take(120).collect::<String>());

    if is_recurring.is_none() && is_transfer.is_none() && category_id.is_none() && note.is_none() {
        return Err(AppError::bad_request(
            "Provide at least one field to update (is_recurring, is_transfer, category_id, or note)",
        ));
    }

    if let Some(cid) = category_id {
        let cat_exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM categories WHERE id = ?1 AND is_active = 1",
            params![cid],
            |r| r.get(0),
        )?;
        if cat_exists == 0 {
            return Err(AppError::bad_request(format!("Unknown or inactive category_id: {cid}")));
        }
    }

    let mut updated_ids = Vec::new();
    let mut missing_ids = Vec::new();
    for raw_id in ids_arr {
        let Some(tx_id) = raw_id.as_i64() else {
            return Err(AppError::bad_request("All transaction_ids must be integers"));
        };
        let exists: i64 = conn.query_row(
            "SELECT COUNT(*) FROM transactions WHERE id = ?1",
            params![tx_id],
            |r| r.get(0),
        )?;
        if exists == 0 {
            missing_ids.push(tx_id);
            continue;
        }
        if let Some(r) = is_recurring {
            conn.execute(
                "UPDATE transactions SET is_recurring = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![if r { 1 } else { 0 }, tx_id],
            )?;
        }
        if let Some(t) = is_transfer {
            conn.execute(
                "UPDATE transactions SET is_transfer = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![if t { 1 } else { 0 }, tx_id],
            )?;
        }
        if let Some(cid) = category_id {
            conn.execute(
                "UPDATE transactions SET category_id = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![cid, tx_id],
            )?;
        }
        if let Some(ref n) = note {
            conn.execute(
                "UPDATE transactions SET note = ?1, updated_at = CURRENT_TIMESTAMP WHERE id = ?2",
                params![n, tx_id],
            )?;
        }
        updated_ids.push(tx_id);
    }

    Ok(json!({
        "updated_count": updated_ids.len(),
        "updated_ids": updated_ids,
        "missing_ids": missing_ids,
    }))
}
