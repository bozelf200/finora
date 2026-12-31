use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection};
use std::fs;
use std::io::Read;
use std::path::Path;
use zeroize::Zeroizing;

const SQLITE_PLAIN_HEADER: &[u8; 16] = b"SQLite format 3\0";

pub const AUTH_ONLY_TABLES: &[&str] = &[
    "users",
    "auth_sessions",
    "biometric_unlock_devices",
    "auth_challenges",
    "mfa_recovery_codes",
    "user_vaults",
];

pub const FINANCIAL_TABLES: &[&str] = &[
    "receivables",
    "sync_conflicts",
    "sync_peers",
    "sync_meta",
    "external_assets",
    "savings_goal_entries",
    "savings_goals",
    "salary_plan",
    "fixed_costs",
    "pending_bank_accounts",
    "account_external_links",
    "integration_settings",
    "sync_runs",
    "provider_sessions",
    "rejected_refund_pairs",
    "page_access_log",
    "net_worth_history",
    "position_daily_snapshots",
    "investment_events",
    "allocation_targets",
    "asset_class_overrides",
    "asset_classes",
    "liabilities",
    "portfolio_positions",
    "cash_balance_snapshots",
    "fx_rates",
    "integration_credentials",
    "user_settings",
    "category_pattern_rules",
    "merchant_category_rules",
    "transfer_rules",
    "transaction_splits",
    "transactions",
    "events",
    "categories",
    "accounts",
];

/// Returns `true` if `path` exists, is non-empty, and does NOT begin with the plaintext SQLite header.
pub fn is_sqlite_encrypted(path: &Path) -> bool {
    let Ok(meta) = fs::metadata(path) else {
        return false;
    };
    if meta.len() < 100 {
        return false;
    }
    let Ok(mut f) = fs::File::open(path) else {
        return false;
    };
    let mut header = [0u8; 16];
    if f.read_exact(&mut header).is_err() {
        return false;
    }
    &header != SQLITE_PLAIN_HEADER
}

/// Validates and normalizes a 64-character hex raw DEK for SQLCipher `PRAGMA key = "x'...'"`.
fn validate_dek_hex(dek_hex: &str) -> AppResult<Zeroizing<String>> {
    let clean = Zeroizing::new(dek_hex.trim().to_ascii_lowercase());
    if clean.len() != 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::internal("Invalid SQLCipher DEK format"));
    }
    Ok(clean)
}

pub const DEFAULT_CATEGORIES: &[(&str, &str, &str, i64, bool)] = &[
    ("housing", "Housing", "#132b52", 10, false),
    ("groceries", "Groceries", "#0e7c5a", 20, false),
    ("dining", "Dining", "#b93242", 30, false),
    ("transport", "Transport", "#1d4ed8", 40, false),
    ("utilities", "Utilities", "#8a5a12", 50, false),
    ("household", "Household", "#5b6b82", 60, false),
    ("recurring", "Recurring", "#4338ca", 70, false),
    ("health", "Health", "#0f766e", 80, false),
    ("travel", "Travel", "#2563eb", 90, false),
    ("income", "Income", "#15803d", 100, true),
    ("transfer", "Transfer", "#64748b", 110, true),
    ("other", "Uncategorized", "#94a3b8", 120, true),
];

pub fn open_connection(path: &Path) -> AppResult<Connection> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("mkdir failed: {e}")))?;
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// Opens a SQLCipher-encrypted database using a raw 256-bit hex DEK (`PRAGMA key = "x'...'"`).
/// Immediately verifies decryption by reading `sqlite_master`.
pub fn open_encrypted_connection(path: &Path, dek_hex: &str) -> AppResult<Connection> {
    let key = validate_dek_hex(dek_hex)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("mkdir failed: {e}")))?;
        harden_dir_permissions(parent);
    }
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "key", format!("x'{}'", key.as_str()))
        .map_err(|e| AppError::internal(format!("SQLCipher key setup failed: {e}")))?;
    conn.pragma_update(None, "cipher_memory_security", "ON")?;
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
        .map_err(|_| AppError::unauthorized("Unable to decrypt vault database — invalid key"))?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    conn.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(conn)
}

/// Opens a user's vault DB transparently: uses SQLCipher when the file is encrypted (or `force_encrypt` is requested),
/// or falls back to standard SQLite for legacy unmigrated vaults.
pub fn open_vault_connection(path: &Path, dek_hex: Option<&str>) -> AppResult<Connection> {
    if is_sqlite_encrypted(path) {
        let key = dek_hex
            .ok_or_else(|| AppError::unauthorized("Vault is locked. Unlock with your password or key."))?;
        open_encrypted_connection(path, key)
    } else {
        open_connection(path)
    }
}

/// Atomically exports a plaintext SQLite database into a brand-new SQLCipher-encrypted file.
pub fn export_plaintext_to_sqlcipher(src_path: &Path, dst_path: &Path, dek_hex: &str) -> AppResult<()> {
    let key = validate_dek_hex(dek_hex)?;
    if let Some(parent) = dst_path.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| AppError::internal(format!("mkdir failed: {e}")))?;
        harden_dir_permissions(parent);
    }
    if dst_path.exists() {
        let _ = fs::remove_file(dst_path);
    }
    let src = open_connection(src_path)?;
    let _ = src.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let dst_escaped = dst_path.to_string_lossy().replace('\'', "''");
    let sql = format!(
        "ATTACH DATABASE '{dst_escaped}' AS encrypted KEY \"x'{}'\";
         SELECT sqlcipher_export('encrypted');
         DETACH DATABASE encrypted;",
        key.as_str()
    );
    src.execute_batch(&sql)
        .map_err(|e| AppError::internal(format!("SQLCipher export failed: {e}")))?;
    harden_db_permissions(dst_path);
    Ok(())
}

/// Exports a SQLCipher-encrypted database to a temporary plaintext SQLite file (e.g. for portable `.fosbak` export).
/// Caller MUST remove `dst_path` immediately after reading!
pub fn export_sqlcipher_to_plaintext(src_path: &Path, dek_hex: &str, dst_path: &Path) -> AppResult<()> {
    if dst_path.exists() {
        let _ = fs::remove_file(dst_path);
    }
    let src = open_encrypted_connection(src_path, dek_hex)?;
    let _ = src.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let dst_escaped = dst_path.to_string_lossy().replace('\'', "''");
    let sql = format!(
        "ATTACH DATABASE '{dst_escaped}' AS plaintext KEY '';
         SELECT sqlcipher_export('plaintext');
         DETACH DATABASE plaintext;"
    );
    src.execute_batch(&sql)
        .map_err(|e| AppError::internal(format!("SQLCipher plaintext export failed: {e}")))?;
    harden_db_permissions(dst_path);
    Ok(())
}

/// Drops auth-only tables from an encrypted financial vault copy.
pub fn drop_auth_tables(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    for tbl in AUTH_ONLY_TABLES {
        let _ = conn.execute(&format!("DROP TABLE IF EXISTS {tbl}"), []);
    }
    conn.execute_batch("PRAGMA foreign_keys = ON; VACUUM;")?;
    Ok(())
}

/// Drops financial tables from the auth index DB after verified migration into SQLCipher, then VACUUMs.
pub fn scrub_financial_tables(conn: &Connection) -> AppResult<()> {
    conn.execute_batch("PRAGMA foreign_keys = OFF;")?;
    for tbl in FINANCIAL_TABLES {
        let _ = conn.execute(&format!("DROP TABLE IF EXISTS {tbl}"), []);
    }
    conn.execute_batch("PRAGMA foreign_keys = ON; VACUUM;")?;
    Ok(())
}

/// Checks whether a plaintext DB already contains user financial data (used to prevent silent adoption on `users == 0`).
pub fn has_existing_financial_data(path: &Path) -> bool {
    let Ok(conn) = open_connection(path) else {
        return false;
    };
    let tx_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
        .unwrap_or(0);
    let acct_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))
        .unwrap_or(0);
    let pos_cnt: i64 = conn
        .query_row("SELECT COUNT(*) FROM portfolio_positions", [], |r| r.get(0))
        .unwrap_or(0);
    tx_cnt > 0 || acct_cnt > 0 || pos_cnt > 0
}

pub fn initialize_encrypted(path: &Path, dek_hex: &str) -> AppResult<()> {
    let conn = open_encrypted_connection(path, dek_hex)?;
    initialize_conn(&conn)?;
    drop_auth_tables(&conn)?;
    harden_db_permissions(path);
    Ok(())
}

pub fn initialize(path: &Path) -> AppResult<()> {
    let conn = open_connection(path)?;
    initialize_conn(&conn)
}

pub fn initialize_conn(conn: &Connection) -> AppResult<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            provider TEXT NOT NULL DEFAULT 'manual',
            external_id TEXT NOT NULL,
            name TEXT NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            account_type TEXT NOT NULL DEFAULT 'current',
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS categories (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            color TEXT NOT NULL DEFAULT '#64748b',
            sort_order INTEGER NOT NULL DEFAULT 100,
            monthly_budget REAL NOT NULL DEFAULT 0,
            is_system INTEGER NOT NULL DEFAULT 0,
            is_active INTEGER NOT NULL DEFAULT 1
        );

        CREATE TABLE IF NOT EXISTS events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            date_from TEXT NOT NULL,
            date_to TEXT NOT NULL,
            color TEXT NOT NULL DEFAULT '#1d4ed8',
            is_completed INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS transactions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL REFERENCES accounts(id),
            external_id TEXT NOT NULL,
            booked_at TEXT NOT NULL,
            merchant_name TEXT NOT NULL,
            description TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '',
            amount REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            base_amount REAL,
            base_currency TEXT NOT NULL DEFAULT 'EUR',
            category_id TEXT REFERENCES categories(id),
            event_id INTEGER REFERENCES events(id) ON DELETE SET NULL,
            is_recurring INTEGER NOT NULL DEFAULT 0,
            is_transfer INTEGER NOT NULL DEFAULT 0,
            refund_of_transaction_id INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(account_id, external_id)
        );

        CREATE INDEX IF NOT EXISTS idx_tx_booked_at ON transactions(booked_at);
        CREATE INDEX IF NOT EXISTS idx_tx_category ON transactions(category_id);
        CREATE INDEX IF NOT EXISTS idx_tx_event ON transactions(event_id);

        -- P0: Split Transactions (exact sum verified atomically on write)
        CREATE TABLE IF NOT EXISTS transaction_splits (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            transaction_id INTEGER NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
            category_id TEXT NOT NULL REFERENCES categories(id),
            event_id INTEGER REFERENCES events(id) ON DELETE SET NULL,
            amount REAL NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Generic user-defined rules (NO hardcoded personal/regional rules)
        CREATE TABLE IF NOT EXISTS merchant_category_rules (
            merchant_key TEXT PRIMARY KEY,
            merchant_name TEXT NOT NULL,
            category_id TEXT NOT NULL REFERENCES categories(id),
            is_enabled INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS category_pattern_rules (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pattern TEXT NOT NULL,
            pattern_key TEXT NOT NULL UNIQUE,
            is_regex INTEGER NOT NULL DEFAULT 0,
            category_id TEXT NOT NULL REFERENCES categories(id),
            is_enabled INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Generic user-defined transfer rules (zero bank/merchant hardcoding).
        -- When a synced/imported tx matches, marks it is_transfer=1 and mirrors an opposite-sign
        -- entry into target_account_id (updating cash_balance_snapshots for manual/csv accounts).
        CREATE TABLE IF NOT EXISTS transfer_rules (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            pattern TEXT NOT NULL,
            pattern_key TEXT NOT NULL UNIQUE,
            is_regex INTEGER NOT NULL DEFAULT 0,
            target_account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            is_enabled INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS user_settings (
            id INTEGER PRIMARY KEY CHECK (id = 1),
            base_currency TEXT NOT NULL DEFAULT 'EUR',
            month_start_day INTEGER NOT NULL DEFAULT 1,
            recurring_tolerance_pct REAL NOT NULL DEFAULT 10.0,
            backup_public_key TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Encrypted credentials store (AES-256-GCM enc:v1:...)
        CREATE TABLE IF NOT EXISTS integration_credentials (
            provider TEXT PRIMARY KEY,
            application_id TEXT,
            private_key_pem TEXT,
            public_key TEXT,
            secret_key TEXT,
            environment TEXT DEFAULT 'production',
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS fx_rates (
            rate_date TEXT NOT NULL,
            from_currency TEXT NOT NULL,
            to_currency TEXT NOT NULL,
            rate REAL NOT NULL,
            source TEXT NOT NULL DEFAULT 'manual',
            PRIMARY KEY(rate_date, from_currency, to_currency)
        );

        CREATE TABLE IF NOT EXISTS cash_balance_snapshots (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            account_id TEXT NOT NULL REFERENCES accounts(id),
            account_name TEXT NOT NULL,
            snapshot_date TEXT NOT NULL,
            balance REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            provider TEXT NOT NULL DEFAULT 'manual_cash',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- P0: Full Holdings & Portfolio Positions (ETF / Stock / Crypto / Other)
        CREATE TABLE IF NOT EXISTS portfolio_positions (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            symbol TEXT NOT NULL,
            name TEXT NOT NULL,
            asset_class TEXT NOT NULL DEFAULT 'Stock',
            account_name TEXT NOT NULL DEFAULT 'Manual',
            quantity REAL NOT NULL,
            avg_cost REAL NOT NULL DEFAULT 0,
            current_price REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'EUR',
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- P0: Liabilities & Debt Tracking
        CREATE TABLE IF NOT EXISTS liabilities (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            liability_type TEXT NOT NULL DEFAULT 'Loan',
            balance REAL NOT NULL,
            apr REAL NOT NULL DEFAULT 0,
            monthly_payment REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'EUR',
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- User-defined Wealth Asset Classes (defaults: Cash, Stock)
        CREATE TABLE IF NOT EXISTS asset_classes (
            name TEXT PRIMARY KEY,
            color TEXT NOT NULL DEFAULT '#2563eb',
            sort_order INTEGER NOT NULL DEFAULT 50,
            is_system INTEGER NOT NULL DEFAULT 0
        );

        -- Per-symbol asset class overrides (preserved across eToro re-syncs)
        CREATE TABLE IF NOT EXISTS asset_class_overrides (
            symbol TEXT PRIMARY KEY,
            asset_class TEXT NOT NULL
        );

        -- P0: Target Allocation & Rebalancing Drift
        CREATE TABLE IF NOT EXISTS allocation_targets (
            asset_class TEXT PRIMARY KEY,
            target_pct REAL NOT NULL
        );

        -- Foundation for Yearly Tax Statement Pack (FIFO / dividends / withholding tax)
        CREATE TABLE IF NOT EXISTS investment_events (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            event_date TEXT NOT NULL,
            broker TEXT NOT NULL,
            event_type TEXT NOT NULL,
            symbol TEXT NOT NULL,
            quantity REAL NOT NULL DEFAULT 0,
            unit_price REAL NOT NULL DEFAULT 0,
            fee REAL NOT NULL DEFAULT 0,
            withholding_tax REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'EUR',
            fx_rate_to_base REAL NOT NULL DEFAULT 1.0,
            notes TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS net_worth_history (
            snapshot_date TEXT PRIMARY KEY,
            cash_total REAL NOT NULL,
            etf_total REAL NOT NULL,
            stock_total REAL NOT NULL,
            crypto_total REAL NOT NULL,
            other_total REAL NOT NULL DEFAULT 0,
            liability_total REAL NOT NULL DEFAULT 0,
            net_worth REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR'
        );

        -- Per-position daily snapshots (Plan A: 100% local, zero external market API calls).
        -- Captures both native portfolio_positions and external_assets where kind = 'position'.
        CREATE TABLE IF NOT EXISTS position_daily_snapshots (
            snapshot_date TEXT NOT NULL,
            position_key TEXT NOT NULL,
            symbol TEXT NOT NULL DEFAULT '',
            name TEXT NOT NULL DEFAULT '',
            asset_class TEXT NOT NULL DEFAULT 'Stock',
            account_name TEXT NOT NULL DEFAULT '',
            source TEXT NOT NULL DEFAULT 'native',
            source_label TEXT NOT NULL DEFAULT '',
            quantity REAL NOT NULL DEFAULT 0,
            avg_cost REAL NOT NULL DEFAULT 0,
            current_price REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'EUR',
            value_base REAL NOT NULL DEFAULT 0,
            cost_base REAL NOT NULL DEFAULT 0,
            base_currency TEXT NOT NULL DEFAULT 'EUR',
            PRIMARY KEY (snapshot_date, position_key)
        );
        CREATE INDEX IF NOT EXISTS idx_pos_snap_date ON position_daily_snapshots(snapshot_date);

        CREATE TABLE IF NOT EXISTS page_access_log (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            visited_at TEXT NOT NULL,
            path TEXT NOT NULL,
            client_ip TEXT NOT NULL DEFAULT '',
            user_agent TEXT NOT NULL DEFAULT ''
        );

        CREATE TABLE IF NOT EXISTS rejected_refund_pairs (
            refund_id INTEGER NOT NULL,
            purchase_id INTEGER NOT NULL,
            PRIMARY KEY(refund_id, purchase_id)
        );

        -- Encrypted provider sessions & sync audit trail
        CREATE TABLE IF NOT EXISTS provider_sessions (
            session_id TEXT PRIMARY KEY,
            provider TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'active',
            aspsp_name TEXT NOT NULL DEFAULT '',
            aspsp_country TEXT NOT NULL DEFAULT '',
            accounts_json TEXT NOT NULL DEFAULT '[]',
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS sync_runs (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            provider TEXT NOT NULL,
            status TEXT NOT NULL,
            imported_count INTEGER NOT NULL DEFAULT 0,
            detail TEXT NOT NULL DEFAULT '',
            finished_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS integration_settings (
            provider TEXT PRIMARY KEY,
            auto_sync_enabled INTEGER NOT NULL DEFAULT 0,
            interval_minutes INTEGER NOT NULL DEFAULT 1440,
            lookback_days INTEGER NOT NULL DEFAULT 90,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Optional user authentication & RFC 6238 TOTP MFA
        CREATE TABLE IF NOT EXISTS users (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            username TEXT NOT NULL UNIQUE,
            password_hash TEXT NOT NULL,
            mfa_enabled INTEGER NOT NULL DEFAULT 0,
            mfa_secret_enc TEXT,
            mfa_pending_secret_enc TEXT,
            failed_attempts INTEGER NOT NULL DEFAULT 0,
            locked_until TEXT,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS auth_sessions (
            token_hash TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            label TEXT NOT NULL DEFAULT 'web',
            is_locked INTEGER NOT NULL DEFAULT 0,
            expires_at TEXT NOT NULL,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            last_seen_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Biometric device unlock tokens (SHA-256 hash only; plaintext sealed in OS Keychain)
        CREATE TABLE IF NOT EXISTS biometric_unlock_devices (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            device_label TEXT NOT NULL DEFAULT 'macOS Touch ID',
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            last_used_at TEXT
        );

        CREATE TABLE IF NOT EXISTS auth_challenges (
            token_hash TEXT PRIMARY KEY,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            expires_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS mfa_recovery_codes (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            user_id INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            code_hash TEXT NOT NULL,
            used_at TEXT
        );

        -- Enable Banking account mapping confirmation & cross-source linking
        CREATE TABLE IF NOT EXISTS account_external_links (
            provider TEXT NOT NULL,
            external_uid TEXT NOT NULL,
            account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
            aspsp_name TEXT NOT NULL DEFAULT '',
            iban_masked TEXT NOT NULL DEFAULT '',
            is_active INTEGER NOT NULL DEFAULT 1,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            PRIMARY KEY(provider, external_uid)
        );

        CREATE TABLE IF NOT EXISTS pending_bank_accounts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            provider TEXT NOT NULL DEFAULT 'enablebanking',
            session_id TEXT NOT NULL,
            external_uid TEXT NOT NULL UNIQUE,
            aspsp_name TEXT NOT NULL DEFAULT '',
            account_name TEXT NOT NULL DEFAULT '',
            iban_masked TEXT NOT NULL DEFAULT '',
            currency TEXT NOT NULL DEFAULT 'EUR',
            suggested_account_id TEXT,
            match_reason TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'pending',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Database-per-user SQLCipher vault & envelope encryption metadata
        CREATE TABLE IF NOT EXISTS user_vaults (
            user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            vault_path TEXT NOT NULL UNIQUE,
            kek_mode TEXT NOT NULL DEFAULT 'managed',
            wrapped_dek TEXT NOT NULL,
            kek_salt TEXT NOT NULL DEFAULT '',
            dek_fingerprint TEXT NOT NULL,
            auto_lock_minutes INTEGER NOT NULL DEFAULT 0,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Savings goals / sinking funds (小金库)
        CREATE TABLE IF NOT EXISTS savings_goals (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL,
            target_amount REAL NOT NULL,
            current_amount REAL NOT NULL DEFAULT 0,
            target_date TEXT NOT NULL DEFAULT '',
            color TEXT NOT NULL DEFAULT '#1d4ed8',
            note TEXT NOT NULL DEFAULT '',
            is_archived INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS savings_goal_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            goal_id INTEGER NOT NULL REFERENCES savings_goals(id) ON DELETE CASCADE,
            entry_date TEXT NOT NULL,
            amount REAL NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        -- Isolated table for assets/cash/liabilities imported by external AI tools via MCP.
        -- Always tagged source = 'external' so they can be inspected and cleared without touching native bank/broker tables.
        CREATE TABLE IF NOT EXISTS external_assets (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            source TEXT NOT NULL DEFAULT 'external',
            source_label TEXT NOT NULL DEFAULT 'External AI',
            external_key TEXT NOT NULL,
            kind TEXT NOT NULL DEFAULT 'position',
            asset_class TEXT NOT NULL DEFAULT 'Other',
            account_name TEXT NOT NULL DEFAULT '',
            symbol TEXT NOT NULL DEFAULT '',
            name TEXT NOT NULL,
            quantity REAL NOT NULL DEFAULT 1,
            avg_cost REAL NOT NULL DEFAULT 0,
            current_price REAL NOT NULL DEFAULT 0,
            value REAL NOT NULL DEFAULT 0,
            currency TEXT NOT NULL DEFAULT 'EUR',
            as_of_date TEXT NOT NULL DEFAULT '',
            note TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            UNIQUE(source_label, external_key)
        );

        -- Phase 1 offline sync & conflict management metadata
        CREATE TABLE IF NOT EXISTS sync_meta (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS sync_peers (
            device_id TEXT PRIMARY KEY,
            device_name TEXT NOT NULL DEFAULT '',
            last_cursor TEXT NOT NULL DEFAULT '',
            last_pushed_at TEXT,
            last_pulled_at TEXT,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );

        CREATE TABLE IF NOT EXISTS sync_conflicts (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            entity_type TEXT NOT NULL DEFAULT 'transaction',
            entity_sync_id TEXT NOT NULL,
            conflict_kind TEXT NOT NULL,
            peer_device_id TEXT NOT NULL DEFAULT '',
            peer_device_name TEXT NOT NULL DEFAULT '',
            local_snapshot_json TEXT NOT NULL,
            remote_snapshot_json TEXT NOT NULL,
            diff_fields_json TEXT NOT NULL DEFAULT '[]',
            status TEXT NOT NULL DEFAULT 'pending',
            resolution TEXT,
            created_at TEXT NOT NULL,
            resolved_at TEXT
        );

        -- Money lent to others (receivables / 借出款) — intentionally NOT included in gross assets or net worth.
        CREATE TABLE IF NOT EXISTS receivables (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            sync_id TEXT,
            source_transaction_id INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
            source_split_id INTEGER,
            borrower_name TEXT NOT NULL,
            amount REAL NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            lent_date TEXT NOT NULL,
            note TEXT NOT NULL DEFAULT '',
            status TEXT NOT NULL DEFAULT 'open',
            repaid_at TEXT,
            repaid_transaction_id INTEGER REFERENCES transactions(id) ON DELETE SET NULL,
            repaid_note TEXT NOT NULL DEFAULT '',
            created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP,
            updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
        );
        CREATE INDEX IF NOT EXISTS idx_receivables_status ON receivables(status);
        CREATE INDEX IF NOT EXISTS idx_receivables_src_tx ON receivables(source_transaction_id);
        CREATE INDEX IF NOT EXISTS idx_receivables_repaid_tx ON receivables(repaid_transaction_id);
        "#,
    )?;

    // Idempotent migrations for existing databases
    let _ = conn.execute(
        "ALTER TABLE user_settings ADD COLUMN backup_public_key TEXT NOT NULL DEFAULT ''",
        [],
    );
    for ddl in [
        "ALTER TABLE user_vaults ADD COLUMN db_encrypted INTEGER NOT NULL DEFAULT 0",
        "ALTER TABLE user_vaults ADD COLUMN recovery_wrapped_dek TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_vaults ADD COLUMN recovery_salt TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_vaults ADD COLUMN recovery_fingerprint TEXT NOT NULL DEFAULT ''",
        "ALTER TABLE user_vaults ADD COLUMN recovery_created_at TEXT NOT NULL DEFAULT ''",
    ] {
        let _ = conn.execute(ddl, []);
    }
    let _ = conn.execute(
        "ALTER TABLE auth_sessions ADD COLUMN is_locked INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE transaction_splits ADD COLUMN is_loan INTEGER NOT NULL DEFAULT 0",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE transaction_splits ADD COLUMN borrower_name TEXT NOT NULL DEFAULT ''",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE transactions ADD COLUMN linked_transfer_tx_id INTEGER REFERENCES transactions(id) ON DELETE SET NULL",
        [],
    );
    for table in crate::sync::SYNC_ENTITIES {
        let _ = conn.execute(&format!("ALTER TABLE {table} ADD COLUMN sync_id TEXT"), []);
        let _ = conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN content_hash TEXT NOT NULL DEFAULT ''"),
            [],
        );
        let _ = conn.execute(&format!("ALTER TABLE {table} ADD COLUMN deleted_at TEXT"), []);
        let _ = conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN origin_device_id TEXT NOT NULL DEFAULT ''"),
            [],
        );
        let _ = conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN field_updated_at TEXT NOT NULL DEFAULT '{{}}'"),
            [],
        );
        let _ = conn.execute(
            &format!(
                "CREATE UNIQUE INDEX IF NOT EXISTS idx_{table}_sync_id ON {table}(sync_id) WHERE sync_id IS NOT NULL AND sync_id != ''"
            ),
            [],
        );
    }
    let _ = conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_tx_updated_at ON transactions(updated_at)",
        [],
    );
    let _ = conn.execute(
        "CREATE INDEX IF NOT EXISTS idx_tx_deleted_at ON transactions(deleted_at)",
        [],
    );
    crate::sync::backfill_sync_metadata(&conn)?;
    conn.execute_batch(crate::salary_plan::SCHEMA)?;

    // Seed clean user settings
    conn.execute(
        "INSERT OR IGNORE INTO user_settings(id, base_currency, month_start_day, recurring_tolerance_pct) VALUES (1, 'EUR', 1, 10.0)",
        [],
    )?;

    // Seed neutral generic categories (NO personal categories like "tian"!)
    for (id, name, color, order, is_sys) in DEFAULT_CATEGORIES {
        conn.execute(
            "INSERT OR IGNORE INTO categories(id, name, color, sort_order, is_system) VALUES (?, ?, ?, ?, ?)",
            params![id, name, color, order, if *is_sys { 1 } else { 0 }],
        )?;
    }

    // Seed minimal default asset classes: Cash & Stock only
    for (name, color, order, is_sys) in [("Cash", "#132b52", 10_i64, 1_i64), ("Stock", "#2563eb", 20_i64, 1_i64)] {
        conn.execute(
            "INSERT OR IGNORE INTO asset_classes(name, color, sort_order, is_system) VALUES (?1, ?2, ?3, ?4)",
            params![name, color, order, is_sys],
        )?;
    }

    // Seed default allocation targets ONLY on fresh installs (Cash + Stock).
    // Also migrate the old untouched 4-row default seed (25/45/20/10) when no ETF/Crypto holdings exist.
    let tgt_rows: Vec<(String, f64)> = conn
        .prepare("SELECT asset_class, target_pct FROM allocation_targets ORDER BY asset_class")
        .and_then(|mut s| {
            let iter = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))?;
            Ok(iter.flatten().collect())
        })
        .unwrap_or_default();
    if tgt_rows.is_empty() {
        for (cls, pct) in [("Cash", 25.0), ("Stock", 75.0)] {
            conn.execute(
                "INSERT OR IGNORE INTO allocation_targets(asset_class, target_pct) VALUES (?, ?)",
                params![cls, pct],
            )?;
        }
    } else if tgt_rows.len() == 4 {
        let is_old_seed = tgt_rows
            .iter()
            .zip([("Cash", 25.0), ("Crypto", 10.0), ("ETF", 45.0), ("Stock", 20.0)].iter())
            .all(|((k, v), (ek, ev))| k == ek && (*v - *ev).abs() < 0.01);
        let has_etf_crypto: i64 = conn
            .query_row(
                "SELECT COUNT(1) FROM portfolio_positions WHERE lower(asset_class) IN ('etf', 'crypto')",
                [],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if is_old_seed && has_etf_crypto == 0 {
            let _ = conn.execute("DELETE FROM allocation_targets WHERE asset_class IN ('ETF', 'Crypto')", []);
            let _ = conn.execute("INSERT OR REPLACE INTO allocation_targets(asset_class, target_pct) VALUES ('Cash', 25.0)", []);
            let _ = conn.execute("INSERT OR REPLACE INTO allocation_targets(asset_class, target_pct) VALUES ('Stock', 75.0)", []);
        }
    }

    // Remove deprecated built-in AI provider table on existing installations.
    let _ = conn.execute("DROP TABLE IF EXISTS ai_provider_settings", []);

    Ok(())
}

pub fn normalize_key(value: &str) -> String {
    value
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

pub fn slugify(value: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = false;
    for ch in value.trim().to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            prev_dash = false;
        } else if !prev_dash && !out.is_empty() {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_string()
}

/// ASCII URL-safe slug that also supports non-ASCII names (e.g. Chinese/Japanese/Korean)
/// by falling back to (or suffixing with) a deterministic SHA-256 hex digest.
pub fn stable_slug(value: &str, fallback_prefix: &str) -> String {
    let trimmed = value.trim();
    let s = slugify(trimmed);
    let has_non_ascii_alnum = trimmed.chars().any(|c| !c.is_ascii() && c.is_alphanumeric());
    if !s.is_empty() && !has_non_ascii_alnum {
        return s;
    }
    use sha2::{Digest, Sha256};
    let digest = Sha256::digest(trimmed.to_lowercase().as_bytes());
    let h = hex::encode(digest);
    if s.is_empty() {
        format!("{fallback_prefix}-{}", &h[..8])
    } else {
        format!("{s}-{}", &h[..4])
    }
}

/// Set restrictive permissions on SQLite database file (0600 on Unix).
pub fn harden_dir_permissions(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if dir.is_dir() {
            let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
        }
    }
}

pub fn harden_db_permissions(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for ext in ["", "-wal", "-shm"] {
            let p = if ext.is_empty() {
                path.to_path_buf()
            } else {
                std::path::PathBuf::from(format!("{}{}", path.display(), ext))
            };
            if p.exists() {
                let _ = fs::set_permissions(&p, fs::Permissions::from_mode(0o600));
            }
        }
    }
}
