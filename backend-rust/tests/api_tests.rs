use finance_os_server::{
    auth::{
        create_session, hash_password, replace_recovery_codes, revoke_session, totp_at,
        validate_session, verify_mfa_or_recovery, verify_password,
    },
    backups,
    config::AppConfig,
    crypto::{Keyring, ENC_PREFIX},
    db,
    integrations::{has_cross_source_duplicate, store_eb_session_pending},
    rules::{self, is_statistically_recurring, match_category},
    routes::{compute_goal_pace, resolve_cycle_dates},
    scheduler::list_integration_settings,
    trip_report::generate_trip_pdf,
    wealth::{compute_yearly_tax_summary, wealth_dashboard},
};
use rusqlite::params;
use tempfile::tempdir;

#[test]
fn no_hardcoded_special_rules_and_positive_amounts_match_user_rules() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("test.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // No personal "tian" category exists
    let tian_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM categories WHERE id = 'tian'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(tian_count, 0);

    // No duplicate "subscriptions" category alongside "recurring"
    let subs_count: i64 = conn
        .query_row("SELECT COUNT(*) FROM categories WHERE id = 'subscriptions'", [], |r| r.get(0))
        .unwrap();
    assert_eq!(subs_count, 0);

    // Revolut/Dublin/Dutch keywords do NOT trigger hardcoded rules
    assert_eq!(match_category(&conn, "REVOLUT**1234", "Dublin IRL").unwrap(), None);
    assert_eq!(match_category(&conn, "KPN", "verzekering polis").unwrap(), None);
    assert_eq!(match_category(&conn, "Tian Market", "groceries").unwrap(), None);

    // User-defined rule works cleanly on positive amounts too (income / refunds / dividends)
    conn.execute(
        "INSERT INTO merchant_category_rules(merchant_key, merchant_name, category_id) VALUES ('acme payroll', 'ACME Payroll', 'income')",
        [],
    )
    .unwrap();
    assert_eq!(
        match_category(&conn, "ACME Payroll", "monthly salary").unwrap(),
        Some("income".into())
    );

    // Percentage recurring tolerance (NO magic €5.00!)
    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('a1', 'manual', 'a1', 'Main', 'EUR')", []).unwrap();
    conn.execute("INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency) VALUES ('a1', '1', '2026-10-01', 'Utility Co', '', -120.0, 'EUR')", []).unwrap();
    conn.execute("INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency) VALUES ('a1', '2', '2026-11-01', 'Utility Co', '', -128.0, 'EUR')", []).unwrap();
    // 128 vs 120 is 6.7% difference -> detected at 10% tolerance, NOT at 5%!
    assert!(is_statistically_recurring(&conn, "a1", "Utility Co", -128.0, 10.0).unwrap());
    assert!(!is_statistically_recurring(&conn, "a1", "Utility Co", -128.0, 5.0).unwrap());
}

#[test]
fn wealth_p0_liabilities_rebalancing_and_fifo_tax() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("test.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('c1', 'manual_cash', 'c1', 'Checking', 'EUR')", []).unwrap();
    conn.execute("INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency) VALUES ('c1', 'Checking', '2026-11-25', 20000.0, 'EUR')", []).unwrap();
    conn.execute("INSERT INTO fx_rates(rate_date, from_currency, to_currency, rate, source) VALUES ('2026-11-25', 'USD', 'EUR', 0.9, 'manual')", []).unwrap();
    conn.execute("INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency) VALUES ('VWCE', 'All-World ETF', 'ETF', 'Broker', 100.0, 100.0, 130.0, 'EUR')", []).unwrap();
    conn.execute("INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency) VALUES ('MSFT', 'Microsoft', 'Stock', 'Broker', 10.0, 400.0, 500.0, 'USD')", []).unwrap();
    conn.execute("INSERT INTO liabilities(name, liability_type, balance, apr, monthly_payment, currency) VALUES ('Auto Loan', 'Loan', 5000.0, 4.5, 250.0, 'EUR')", []).unwrap();

    let wd = wealth_dashboard(&conn).unwrap();
    // Cash 20000 + ETF 13000 + MSFT (10*500*0.9=4500) = 37500 gross
    assert!((wd.gross_assets - 37500.0).abs() < 0.01);
    assert!((wd.liability_total - 5000.0).abs() < 0.01);
    assert!((wd.net_worth - 32500.0).abs() < 0.01);
    assert!(wd.allocation_drift.iter().any(|d| d.asset_class == "ETF" && d.rebalance_amount != 0.0));

    // FIFO Tax Summary
    conn.execute(
        "INSERT INTO investment_events(event_date, broker, event_type, symbol, quantity, unit_price, fee, withholding_tax, currency, fx_rate_to_base) VALUES ('2026-01-10', 'eToro', 'buy', 'AAPL', 10.0, 150.0, 5.0, 0.0, 'USD', 0.9)",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO investment_events(event_date, broker, event_type, symbol, quantity, unit_price, fee, withholding_tax, currency, fx_rate_to_base) VALUES ('2026-06-15', 'eToro', 'sell', 'AAPL', 4.0, 200.0, 2.0, 0.0, 'USD', 0.9)",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO investment_events(event_date, broker, event_type, symbol, quantity, unit_price, fee, withholding_tax, currency, fx_rate_to_base) VALUES ('2026-09-01', 'eToro', 'dividend', 'AAPL', 1.0, 100.0, 0.0, 15.0, 'EUR', 1.0)",
        [],
    ).unwrap();
    let tax = compute_yearly_tax_summary(&conn, 2026).unwrap();
    assert_eq!(tax.realized_sales.len(), 1);
    assert!(tax.realized_gain_loss > 0.0);
    assert!((tax.gross_dividends - 100.0).abs() < 0.01);
    assert!((tax.withholding_tax - 15.0).abs() < 0.01);
}

#[test]
fn credentials_encrypted_at_rest_and_backup_roundtrip() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("secure.sqlite");
    let key_path = dir.path().join(".master.key");
    db::initialize(&db_path).unwrap();
    let kr = Keyring::load_or_init(None, None, &key_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    let secret = "sk-live-very-secret-token-9876";
    let enc = kr.encrypt(secret, "integration_credentials:secret_key:etoro").unwrap();
    assert!(enc.starts_with(ENC_PREFIX));
    conn.execute(
        "INSERT INTO integration_credentials(provider, secret_key) VALUES ('etoro', ?1)",
        params![enc],
    )
    .unwrap();

    // Ensure raw SQLite file never contains plaintext secret
    let raw: String = conn
        .query_row("SELECT secret_key FROM integration_credentials WHERE provider = 'etoro'", [], |r| r.get(0))
        .unwrap();
    assert!(!raw.contains(secret));
    assert!(raw.starts_with(ENC_PREFIX));

    // Encrypted backup export & verify (v1 passphrase)
    let env = backups::export_encrypted_backup(&db_path, None, "StrongPassphrase!2026", "dekfp1234567").unwrap();
    let (accts, _txs, _sha) = backups::verify_encrypted_backup(&env, Some("StrongPassphrase!2026"), None).unwrap();
    assert_eq!(accts, 0);
    assert!(backups::verify_encrypted_backup(&env, Some("WrongPassphrase!"), None).is_err());

    // Encrypted backup export & verify (v2 X25519 asymmetric public key)
    let kp = finance_os_server::crypto::generate_backup_keypair();
    let kp_other = finance_os_server::crypto::generate_backup_keypair();
    let env_v2 = backups::export_encrypted_backup_asymmetric(&db_path, None, &kp.public_key, "dekfp1234567").unwrap();
    assert_eq!(env_v2.version, 2);
    assert_eq!(env_v2.recipient_public_key, kp.public_key);
    assert_eq!(env_v2.recipient_key_fingerprint, kp.fingerprint);
    let (accts2, _txs2, _sha2) = backups::verify_encrypted_backup(&env_v2, None, Some(&kp.private_key)).unwrap();
    assert_eq!(accts2, 0);
    assert!(backups::verify_encrypted_backup(&env_v2, None, Some(&kp_other.private_key)).is_err());
    assert!(backups::verify_encrypted_backup(&env_v2, None, Some(&kp.public_key)).is_err());

    // Sanity check AppConfig compilation
    let _cfg = AppConfig::from_env();
}

#[test]
fn trip_pdf_report_generation_and_scheduler_settings() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("features.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Scheduler defaults seeded & persisted
    let defaults = list_integration_settings(&conn);
    assert_eq!(defaults["ecb_fx"]["auto_sync_enabled"], true);
    assert_eq!(defaults["enablebanking"]["lookback_days"], 90);
    assert_eq!(defaults["etoro"]["interval_minutes"], 1440);
    conn.execute(
        "UPDATE integration_settings SET auto_sync_enabled = 1, interval_minutes = 60, lookback_days = 30 WHERE provider = 'enablebanking'",
        [],
    )
    .unwrap();
    let updated = list_integration_settings(&conn);
    assert_eq!(updated["enablebanking"]["auto_sync_enabled"], true);
    assert_eq!(updated["enablebanking"]["interval_minutes"], 60);
    assert_eq!(updated["enablebanking"]["lookback_days"], 30);

    // Trip PDF generation produces valid PDF 1.4 bytes
    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('a1', 'manual', 'a1', 'Main', 'EUR')", []).unwrap();
    conn.execute("INSERT INTO events(name, date_from, date_to, color, is_completed) VALUES ('Lisbon Escape', '2026-12-10', '2026-12-15', '#1d4ed8', 0)", []).unwrap();
    let ev_id = conn.last_insert_rowid();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id, event_id)
         VALUES ('a1', 't1', '2026-11-28', 'TAP Air Portugal', 'Flight', -240.50, 'EUR', 'travel', ?1)",
        [ev_id],
    ).unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id, event_id)
         VALUES ('a1', 't2', '2026-12-11', 'Cafe Lisboa', 'Lunch', -32.00, 'EUR', 'dining', ?1)",
        [ev_id],
    ).unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id, event_id)
         VALUES ('a1', 't3', '2026-12-12', 'TAP Air Portugal', 'Seat refund', 15.00, 'EUR', 'travel', ?1)",
        [ev_id],
    ).unwrap();

    let (filename, bytes) = generate_trip_pdf(&conn, ev_id).unwrap();
    assert_eq!(filename, "lisbon-escape-summary.pdf");
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.starts_with("%PDF-1.4"));
    assert!(text.contains("Lisbon Escape"));
    assert!(text.contains("EUR 257.50")); // net cost = 272.50 - 15.00
    assert!(text.contains("EUR 272.50")); // total expenses
    assert!(text.contains("EUR 15.00"));  // credits
    assert!(text.contains("%%EOF"));

    // Account rename/archive & refund unlink roundtrip
    let p_id: i64 = conn.query_row("SELECT id FROM transactions WHERE external_id = 't1'", [], |r| r.get(0)).unwrap();
    let r_id: i64 = conn.query_row("SELECT id FROM transactions WHERE external_id = 't3'", [], |r| r.get(0)).unwrap();
    conn.execute("UPDATE transactions SET refund_of_transaction_id = ?1 WHERE id = ?2", params![p_id, r_id]).unwrap();
    conn.execute("UPDATE transactions SET refund_of_transaction_id = NULL WHERE id = ?1", [r_id]).unwrap();
    let link: Option<i64> = conn.query_row("SELECT refund_of_transaction_id FROM transactions WHERE id = ?1", [r_id], |r| r.get(0)).unwrap();
    assert_eq!(link, None);

    conn.execute("UPDATE accounts SET name = 'Everyday Checking', is_active = 0 WHERE id = 'a1'", []).unwrap();
    let (aname, active): (String, i64) = conn.query_row("SELECT name, is_active FROM accounts WHERE id = 'a1'", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(aname, "Everyday Checking");
    assert_eq!(active, 0);
}

#[test]
fn cycle_dates_respect_month_start_day_and_rollovers() {
    // Standard calendar month (day 1)
    assert_eq!(
        resolve_cycle_dates("2026-12", 1).unwrap(),
        ("2026-12-01".into(), "2026-12-31".into())
    );
    // Leap year February
    assert_eq!(
        resolve_cycle_dates("2024-02", 1).unwrap(),
        ("2024-02-01".into(), "2024-02-29".into())
    );
    assert_eq!(
        resolve_cycle_dates("2026-02", 1).unwrap(),
        ("2026-02-01".into(), "2026-02-28".into())
    );
    // Payday cycle starting on the 25th
    assert_eq!(
        resolve_cycle_dates("2026-12", 25).unwrap(),
        ("2026-11-25".into(), "2026-12-24".into())
    );
    // Year rollover (January cycle starting Dec 25)
    assert_eq!(
        resolve_cycle_dates("2026-01", 25).unwrap(),
        ("2025-12-25".into(), "2026-01-24".into())
    );
    // Clamp day > 28 safely
    assert_eq!(
        resolve_cycle_dates("2026-03", 31).unwrap(),
        ("2026-02-28".into(), "2026-03-27".into())
    );
}

#[test]
fn auth_sessions_mfa_secret_encryption_and_recovery_codes() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("auth.sqlite");
    let key_path = dir.path().join(".master.key");
    db::initialize(&db_path).unwrap();
    let kr = Keyring::load_or_init(None, None, &key_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Create user with Argon2id hash
    let hash = hash_password("MyStrongPass#2026").unwrap();
    assert!(!hash.contains("MyStrongPass#2026"));
    assert!(verify_password("MyStrongPass#2026", &hash));
    conn.execute(
        "INSERT INTO users(username, password_hash, mfa_enabled) VALUES ('owner', ?1, 0)",
        params![hash],
    )
    .unwrap();
    let uid = conn.last_insert_rowid();

    // Session token stored hashed & revocable
    let tok = create_session(&conn, uid, "macOS app").unwrap();
    let stored_hash: String = conn.query_row("SELECT token_hash FROM auth_sessions LIMIT 1", [], |r| r.get(0)).unwrap();
    assert_ne!(stored_hash, tok);
    assert_eq!(validate_session(&conn, &tok).unwrap().username, "owner");
    revoke_session(&conn, &tok);
    assert!(validate_session(&conn, &tok).is_none());

    // Encrypt TOTP secret at rest & verify TOTP + single-use recovery code
    let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
    let enc = kr.encrypt(secret, &format!("users:mfa_secret:{uid}")).unwrap();
    conn.execute(
        "UPDATE users SET mfa_enabled = 1, mfa_secret_enc = ?1 WHERE id = ?2",
        params![enc, uid],
    )
    .unwrap();
    let now = chrono::Utc::now().timestamp();
    let live_code = totp_at(secret, now).unwrap();
    assert!(verify_mfa_or_recovery(&conn, &kr, uid, &live_code).unwrap());

    let recovery = replace_recovery_codes(&conn, uid).unwrap();
    assert_eq!(recovery.len(), 8);
    // First use succeeds, second use fails (single-use!)
    assert!(verify_mfa_or_recovery(&conn, &kr, uid, &recovery[0]).unwrap());
    assert!(!verify_mfa_or_recovery(&conn, &kr, uid, &recovery[0]).unwrap());
}

#[test]
fn enable_banking_pending_mapping_and_cross_source_dedup() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("mapping.sqlite");
    let key_path = dir.path().join(".master.key");
    db::initialize(&db_path).unwrap();
    let kr = Keyring::load_or_init(None, None, &key_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Seed an existing CSV/manual account with a booked transaction
    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('manual-main', 'manual', 'manual-main', 'Main Checking', 'EUR')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency)
         VALUES ('manual-main', 'csv-1', '2026-12-14', 'Supermarket 1482', '', -114.50, 'EUR')",
        [],
    )
    .unwrap();

    // OAuth callback payload queues account for confirmation instead of duplicating accounts silently
    let session = serde_json::json!({
        "session_id": "sess-test-1",
        "aspsp": { "name": "ING", "country": "NL" },
        "accounts": [
            { "uid": "uid-ing-1", "name": "Main Checking", "currency": "EUR", "account_id": { "iban": "NL91ABNA0417164300" } }
        ]
    });
    let (_sid, linked, pending) = store_eb_session_pending(&conn, &kr, &session).unwrap();
    assert_eq!(linked, 0);
    assert_eq!(pending, 1);

    let (suggested, iban_masked): (Option<String>, String) = conn
        .query_row(
            "SELECT suggested_account_id, iban_masked FROM pending_bank_accounts WHERE external_uid = 'uid-ing-1'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(suggested.as_deref(), Some("manual-main"));
    assert_eq!(iban_masked, "••••4300");

    // Cross-source deduplication catches matching CSV transaction!
    assert!(has_cross_source_duplicate(
        &conn,
        "manual-main",
        "2026-12-14",
        -114.50,
        "EUR",
        "SUPERMARKET 1482 NL"
    ));
    assert!(!has_cross_source_duplicate(
        &conn,
        "manual-main",
        "2026-12-14",
        -25.00,
        "EUR",
        "Other Shop"
    ));
}

#[test]
fn savings_goal_pace_calculation() {
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 27).unwrap();
    let (months, pace) = compute_goal_pace(1200.0, "2027-06-27", today);
    assert_eq!(months, Some(6));
    assert_eq!(pace, Some(200.0));
    assert_eq!(compute_goal_pace(0.0, "2027-06-27", today), (None, None));
    assert_eq!(compute_goal_pace(500.0, "", today), (None, None));
}

#[tokio::test]
async fn lan_sync_defaults_auth_gate_and_tls_cert() {
    use finance_os_server::lan::{LanSettings, LanSyncManager};
    use finance_os_server::routes::AppState;
    use finance_os_server::tls::ensure_lan_tls_cert;
    use finance_os_server::vault::VaultKeyCache;
    use std::sync::Arc;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("finora.sqlite");
    let key_path = dir.path().join(".master.key");
    db::initialize(&db_path).unwrap();
    let kr = Keyring::load_or_init(None, None, &key_path).unwrap();
    let mgr = Arc::new(LanSyncManager::new(&db_path, 17420));

    // 1. Safe default: LAN sync OFF, TLS ON
    let st = mgr.status(false, false);
    assert!(!st.lan_enabled);
    assert!(!st.lan_running);
    assert!(st.tls_enabled);

    let mut cfg = AppConfig::from_env();
    cfg.database_path = db_path.clone();
    cfg.master_key_file = key_path;
    cfg.bind_host = "127.0.0.1".into();
    cfg.port = 17420;
    let mcp_mgr = Arc::new(finance_os_server::mcp::McpServerManager::new(&db_path, 17420));
    let state = Arc::new(AppState {
        config: cfg,
        keyring: kr,
        vault_cache: VaultKeyCache::default(),
        lan_manager: mgr.clone(),
        mcp_manager: mcp_mgr,
        is_lan_listener: false,
        is_tls_listener: false,
    });

    // 2. Hard guardrail: refusing to open LAN port when no account exists
    let err = mgr
        .apply(
            LanSettings {
                lan_enabled: true,
                port: 17499,
                tls_enabled: true,
            },
            state.clone(),
        )
        .await;
    assert!(err.is_err());

    // 3. Same port as loopback must be rejected
    let same_port_err = mgr
        .apply(
            LanSettings {
                lan_enabled: false,
                port: 17420,
                tls_enabled: true,
            },
            state,
        )
        .await;
    assert!(same_port_err.is_err());

    // 4. ECDSA P-256 self-signed TLS cert generated with 0600 private key and 64-hex SHA-256 fp
    let tls_id = ensure_lan_tls_cert(dir.path(), "192.168.1.42").await.unwrap();
    assert_eq!(tls_id.fingerprint_sha256.len(), 64);
    assert!(tls_id.cert_path.exists());
    assert!(tls_id.key_path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&tls_id.key_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }
    // Calling again for same IP reuses exact same cert fingerprint
    let tls_id2 = ensure_lan_tls_cert(dir.path(), "192.168.1.42").await.unwrap();
    assert_eq!(tls_id.fingerprint_sha256, tls_id2.fingerprint_sha256);
    // Must stay stable across Wi-Fi/Ethernet/DHCP IP changes so pinned mobile clients keep working.
    let tls_id3 = ensure_lan_tls_cert(dir.path(), "192.168.1.99").await.unwrap();
    assert_eq!(tls_id.fingerprint_sha256, tls_id3.fingerprint_sha256);
}

#[tokio::test]
async fn mcp_server_auth_privacy_toggles_and_tools() {
    use finance_os_server::mcp::McpServerManager;
    use std::sync::Arc;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("mcp.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Seed sample account, transaction, native portfolio position, sensitive provider session, and savings goal
    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('a1', 'enablebanking', 'SECRET_EXT_UID_NL91ABNA0417164300', 'Main Checking', 'EUR')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO provider_sessions(session_id, provider, status, aspsp_name, aspsp_country, accounts_json)
         VALUES ('SECRET_SESSION_999', 'enablebanking', 'active', 'ABN AMRO', 'NL', '[{\"iban\":\"NL91ABNA0417164300\"}]')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
         VALUES ('a1', 'Main Checking', '2026-12-01', 1200.0, 'EUR', 'enablebanking')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency)
         VALUES ('VWCE', 'Vanguard FTSE All-World', 'ETF', 'eToro', 10.0, 100.0, 120.0, 'EUR')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO liabilities(name, liability_type, balance, apr, monthly_payment, currency)
         VALUES ('Bike Loan', 'Loan', 500.0, 2.5, 50.0, 'EUR')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id)
         VALUES ('a1', 't1', '2026-12-05', 'Local Grocery', 'Weekly food', -82.5, 'EUR', 'other')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO savings_goals(name, target_amount, current_amount, target_date) VALUES ('Emergency Fund', 10000.0, 2500.0, '2027-12-31')",
        [],
    )
    .unwrap();
    drop(conn);

    let mgr = Arc::new(McpServerManager::new(&db_path, 17420));
    let init_status = mgr.status(false);
    assert!(!init_status.enabled);
    assert!(!init_status.running);
    assert!(!init_status.allow_raw_transactions);
    assert!(!init_status.allow_write);
    assert!(!init_status.allow_external_assets);

    // Pick a high test port unlikely to collide
    let port = 18422;
    let (st, tok_opt) = mgr.apply(true, port, false, false, false, None, 17421).await.unwrap();
    assert!(st.running);
    let token = tok_opt.expect("first enable should emit one-time token");
    assert!(token.starts_with("fnm_"));
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let client = reqwest::Client::new();
    let url = format!("http://127.0.0.1:{port}/mcp");

    // 1. Unauthorized without Bearer token
    let r_unauth = client
        .post(&url)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_unauth.status(), 401);

    // 2. Initialize & tools/list (only aggregated tools active)
    let r_init = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-03-26" } }))
        .send()
        .await
        .unwrap();
    let init_json: serde_json::Value = r_init.json().await.unwrap();
    assert_eq!(init_json["result"]["serverInfo"]["name"], "finora-mcp");
    let instr = init_json["result"]["instructions"].as_str().unwrap();
    assert!(instr.contains("get_usage_guide"));
    assert!(instr.contains("list_accounts"));

    let r_list = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" }))
        .send()
        .await
        .unwrap();
    let list_json: serde_json::Value = r_list.json().await.unwrap();
    let names: Vec<&str> = list_json["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"get_usage_guide"));
    assert!(names.contains(&"get_financial_summary"));
    assert!(names.contains(&"get_savings_goals"));
    assert!(names.contains(&"list_accounts"));
    assert!(names.contains(&"list_external_assets"));
    assert!(!names.contains(&"list_transactions"));
    assert!(!names.contains(&"categorize_transaction"));
    assert!(!names.contains(&"import_external_assets"));
    assert!(!names.contains(&"clear_external_assets"));

    // 2a. get_usage_guide dynamically reflects active permissions
    let r_guide = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 20, "method": "tools/call", "params": { "name": "get_usage_guide", "arguments": {} } }))
        .send()
        .await
        .unwrap();
    let guide_res: serde_json::Value = r_guide.json().await.unwrap();
    assert_eq!(guide_res["result"]["isError"], false);
    let guide_payload: serde_json::Value =
        serde_json::from_str(guide_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(guide_payload["permissions"]["allow_external_assets"], false);
    assert!(guide_payload["safety_rules"].as_array().unwrap().len() >= 3);

    // 2b. list_accounts exposes safe metadata only (zero IBANs / external_id / session_id)
    let r_accts = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 21, "method": "tools/call", "params": { "name": "list_accounts", "arguments": {} } }))
        .send()
        .await
        .unwrap();
    let accts_res: serde_json::Value = r_accts.json().await.unwrap();
    assert_eq!(accts_res["result"]["isError"], false);
    let accts_text = accts_res["result"]["content"][0]["text"].as_str().unwrap();
    assert!(!accts_text.contains("NL91ABNA0417164300"));
    assert!(!accts_text.contains("SECRET_EXT_UID"));
    assert!(!accts_text.contains("SECRET_SESSION_999"));
    let accts_payload: serde_json::Value = serde_json::from_str(accts_text).unwrap();
    assert_eq!(accts_payload["configured_accounts"][0]["name"], "Main Checking");
    assert_eq!(accts_payload["portfolio_accounts"][0]["account_name"], "eToro");
    assert_eq!(accts_payload["connected_providers"][0]["institution"], "ABN AMRO");

    // 2c. import_external_assets blocked when allow_external_assets is OFF
    let r_ext_denied = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 22, "method": "tools/call", "params": { "name": "import_external_assets", "arguments": { "source_label": "IBKR", "items": [{ "external_key": "k1", "kind": "cash", "name": "Cash", "value": 100.0 }] } } }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_ext_denied.json::<serde_json::Value>().await.unwrap()["result"]["isError"], true);

    // 3. Raw & write calls blocked when toggles are OFF
    let r_raw_denied = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "list_transactions", "arguments": {} } }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_raw_denied.json::<serde_json::Value>().await.unwrap()["result"]["isError"], true);

    // 4. Enable raw + write + external_assets tools and verify end-to-end
    let (st2, no_new_tok) = mgr.apply(true, port, true, true, true, None, 17421).await.unwrap();
    assert!(st2.allow_raw_transactions && st2.allow_write && st2.allow_external_assets);
    assert!(no_new_tok.is_none());

    let r_tx = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 4, "method": "tools/call", "params": { "name": "list_uncategorized_transactions", "arguments": {} } }))
        .send()
        .await
        .unwrap();
    let tx_res: serde_json::Value = r_tx.json().await.unwrap();
    assert_eq!(tx_res["result"]["isError"], false);
    let tx_payload: serde_json::Value =
        serde_json::from_str(tx_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let tx_id = tx_payload["transactions"][0]["id"].as_i64().unwrap();

    let r_cat = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": { "name": "categorize_transaction", "arguments": { "transaction_id": tx_id, "category_id": "groceries" } } }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_cat.json::<serde_json::Value>().await.unwrap()["result"]["isError"], false);

    // 4b. Test batch categorization + rule creation (including apply_existing on uncategorized row)
    {
        let c = db::open_connection(&db_path).unwrap();
        c.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id)
             VALUES ('a1', 't2', '2026-12-06', 'FreshMart Express', 'Milk & bread', -18.0, 'EUR', 'other')",
            [],
        ).unwrap();
        c.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id)
             VALUES ('a1', 't3', '2026-12-07', 'City Coffee', 'Latte', -4.5, 'EUR', 'other')",
            [],
        ).unwrap();
    }
    let r_rule = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 51,
            "method": "tools/call",
            "params": {
                "name": "create_category_rule",
                "arguments": { "match_type": "contains", "value": "FreshMart", "category_id": "groceries", "apply_existing": true }
            }
        }))
        .send()
        .await
        .unwrap();
    let rule_res: serde_json::Value = r_rule.json().await.unwrap();
    assert_eq!(rule_res["result"]["isError"], false);
    let rule_payload: serde_json::Value =
        serde_json::from_str(rule_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(rule_payload["applied_existing_count"], 1);

    let r_batch = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 52,
            "method": "tools/call",
            "params": {
                "name": "categorize_transactions_batch",
                "arguments": {
                    "items": [
                        { "transaction_id": tx_id + 2, "category_id": "dining" },
                        { "transaction_id": 99999, "category_id": "dining" }
                    ]
                }
            }
        }))
        .send()
        .await
        .unwrap();
    let batch_res: serde_json::Value = r_batch.json().await.unwrap();
    assert_eq!(batch_res["result"]["isError"], false);
    let batch_payload: serde_json::Value =
        serde_json::from_str(batch_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(batch_payload["updated_count"], 1);
    assert_eq!(batch_payload["failed_count"], 1);

    // 4c. Test update_transaction_flags (is_recurring)
    let r_flags = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({
            "jsonrpc": "2.0",
            "id": 53,
            "method": "tools/call",
            "params": {
                "name": "update_transaction_flags",
                "arguments": {
                    "transaction_ids": [tx_id, 99999],
                    "is_recurring": true
                }
            }
        }))
        .send()
        .await
        .unwrap();
    let flags_res: serde_json::Value = r_flags.json().await.unwrap();
    assert_eq!(flags_res["result"]["isError"], false);
    let flags_payload: serde_json::Value =
        serde_json::from_str(flags_res["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(flags_payload["updated_count"], 1);
    assert_eq!(flags_payload["missing_ids"][0], 99999);
    let rec_flag: i64 = db::open_connection(&db_path)
        .unwrap()
        .query_row("SELECT is_recurring FROM transactions WHERE id = ?1", params![tx_id], |r| r.get(0))
        .unwrap();
    assert_eq!(rec_flag, 1);

    // 4d. External assets: dry_run -> upsert -> idempotent re-import -> wealth rollup -> scoped clear -> full clear
    let ext_items = serde_json::json!([
        { "external_key": "ibkr-cash", "kind": "cash", "name": "IBKR EUR Cash", "value": 1500.0, "currency": "EUR", "as_of_date": "2026-12-28" },
        { "external_key": "ibkr-cspx", "kind": "position", "asset_class": "ETF", "symbol": "CSPX", "name": "iShares Core S&P 500", "quantity": 5.0, "avg_cost": 400.0, "current_price": 500.0, "currency": "EUR", "as_of_date": "2026-12-28" },
        { "external_key": "ibkr-margin", "kind": "liability", "asset_class": "Margin", "name": "IBKR Margin", "value": 300.0, "currency": "EUR", "as_of_date": "2026-12-28" }
    ]);

    let r_dry = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 54, "method": "tools/call", "params": { "name": "import_external_assets", "arguments": { "source_label": "IBKR", "dry_run": true, "items": ext_items } } }))
        .send()
        .await
        .unwrap();
    let dry_payload: serde_json::Value = serde_json::from_str(r_dry.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(dry_payload["dry_run"], true);
    assert_eq!(dry_payload["created_count"], 3);
    let ext_count_after_dry: i64 = db::open_connection(&db_path)
        .unwrap()
        .query_row("SELECT COUNT(*) FROM external_assets", [], |r| r.get(0))
        .unwrap();
    assert_eq!(ext_count_after_dry, 0);

    let r_imp1 = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 55, "method": "tools/call", "params": { "name": "import_external_assets", "arguments": { "source_label": "IBKR", "items": ext_items } } }))
        .send()
        .await
        .unwrap();
    let imp1_payload: serde_json::Value = serde_json::from_str(r_imp1.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(imp1_payload["created_count"], 3);
    assert_eq!(imp1_payload["updated_count"], 0);

    // Second run is idempotent (all updates, zero duplicates)
    let r_imp2 = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 56, "method": "tools/call", "params": { "name": "import_external_assets", "arguments": { "source_label": "IBKR", "items": ext_items } } }))
        .send()
        .await
        .unwrap();
    let imp2_payload: serde_json::Value = serde_json::from_str(r_imp2.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(imp2_payload["created_count"], 0);
    assert_eq!(imp2_payload["updated_count"], 3);

    // Add a second external source so we can test scoped clearing
    client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 57, "method": "tools/call", "params": { "name": "import_external_assets", "arguments": { "source_label": "ColdWallet", "items": [{ "external_key": "btc-1", "kind": "position", "asset_class": "Crypto", "symbol": "BTC", "name": "Bitcoin", "quantity": 0.1, "current_price": 80000.0, "currency": "EUR" }] } } }))
        .send()
        .await
        .unwrap();

    // Check wealth rollup includes native + external and tags source='external'
    let wd = finance_os_server::wealth::wealth_dashboard(&db::open_connection(&db_path).unwrap()).unwrap();
    assert_eq!(wd.external_asset_count, 4);
    assert_eq!(wd.cash_total, 1200.0 + 1500.0);
    assert_eq!(wd.investment_total, 1200.0 + 2500.0 + 8000.0);
    assert_eq!(wd.liability_total, 500.0 + 300.0);
    assert!(wd.positions.iter().any(|p| p.symbol == "CSPX" && p.source == "external" && p.source_label == "IBKR"));
    assert!(wd.positions.iter().any(|p| p.symbol == "VWCE" && p.source == "local"));

    // Clear dry_run deletes nothing
    let r_clr_dry = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 58, "method": "tools/call", "params": { "name": "clear_external_assets", "arguments": { "dry_run": true } } }))
        .send()
        .await
        .unwrap();
    let clr_dry: serde_json::Value = serde_json::from_str(r_clr_dry.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(clr_dry["matched_count"], 4);
    assert_eq!(clr_dry["cleared_count"], 0);

    // Clear only ColdWallet
    let r_clr_cw = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 59, "method": "tools/call", "params": { "name": "clear_external_assets", "arguments": { "source_label": "ColdWallet" } } }))
        .send()
        .await
        .unwrap();
    let clr_cw: serde_json::Value = serde_json::from_str(r_clr_cw.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(clr_cw["cleared_count"], 1);

    // Clear remaining external assets -> native tables untouched!
    let r_clr_all = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 60, "method": "tools/call", "params": { "name": "clear_external_assets", "arguments": {} } }))
        .send()
        .await
        .unwrap();
    let clr_all: serde_json::Value = serde_json::from_str(r_clr_all.json::<serde_json::Value>().await.unwrap()["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(clr_all["cleared_count"], 3);

    let wd_after = finance_os_server::wealth::wealth_dashboard(&db::open_connection(&db_path).unwrap()).unwrap();
    assert_eq!(wd_after.external_asset_count, 0);
    assert_eq!(wd_after.cash_total, 1200.0);
    assert_eq!(wd_after.investment_total, 1200.0);
    assert_eq!(wd_after.liability_total, 500.0);

    // 5. Rotate token -> old token rejected, new token accepted
    let (_st3, rotated) = mgr.rotate_token().unwrap();
    let r_old = client
        .post(&url)
        .bearer_auth(&token)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 6, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_old.status(), 401);
    let r_new = client
        .post(&url)
        .bearer_auth(&rotated)
        .json(&serde_json::json!({ "jsonrpc": "2.0", "id": 7, "method": "ping" }))
        .send()
        .await
        .unwrap();
    assert_eq!(r_new.status(), 200);

    // 6. Clean stop closes listener
    mgr.apply(false, port, true, true, true, None, 17421).await.unwrap();
    assert!(!mgr.status(false).running);
    // Token hash persisted, never plaintext
    let cfg_raw = std::fs::read_to_string(dir.path().join("mcp.json")).unwrap();
    assert!(!cfg_raw.contains(&rotated));
}

#[test]
fn extract_enable_banking_code_handles_raw_and_full_url() {
    use finance_os_server::routes::extract_eb_code;

    assert_eq!(extract_eb_code(Some("  abc-123  "), None), Some("abc-123".into()));
    assert_eq!(
        extract_eb_code(
            None,
            Some("https://bozelf200.github.io/finora/callback.html?state=xyz&code=tok_999#done")
        ),
        Some("tok_999".into())
    );
    assert_eq!(
        extract_eb_code(
            Some("https://example.com/cb?code=from_code_field"),
            None
        ),
        Some("from_code_field".into())
    );
    assert_eq!(extract_eb_code(Some(""), Some("https://example.com/cb?error=denied")), None);
    assert_eq!(extract_eb_code(None, None), None);
}

#[test]
fn sync_engine_push_pull_lww_and_conflicts() {
    use finance_os_server::sync::{
        apply_sync_push, compute_tx_content_hash, list_conflicts, pull_since, resolve_conflict,
        SyncPushRequest, SyncTransactionPayload,
    };
    use std::collections::BTreeMap;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("sync.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('a1', 'enablebanking', 'ext-a1', 'Main', 'EUR')",
        [],
    )
    .unwrap();
    let base_hash = compute_tx_content_hash("a1", "2026-12-28", -42.50, "EUR", "Fresh Market", "Groceries");
    conn.execute(
        "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, description, note, amount, currency, base_amount, base_currency, category_id, content_hash, updated_at, field_updated_at)
         VALUES ('sid-1', 'a1', 'bank-1', '2026-12-28', 'Fresh Market', 'Groceries', 'Local note', -42.50, 'EUR', -42.50, 'EUR', 'other', ?1, '2026-12-28T10:00:00.000Z', '{\"note\":\"2026-12-28T12:00:00.000Z\",\"category_id\":\"2026-12-28T10:00:00.000Z\"}')",
        params![base_hash],
    )
    .unwrap();

    // 1. Complementary + LWW merge: remote updates category_id (newer) and note (older) -> BOTH win!
    let mut remote_ft = BTreeMap::new();
    remote_ft.insert("category_id".to_string(), "2026-12-28T13:00:00.000Z".to_string());
    remote_ft.insert("note".to_string(), "2026-12-28T10:05:00.000Z".to_string());
    let res1 = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "android-1".into(),
            device_name: "Pixel 9".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-1".into(),
                account_id: "a1".into(),
                external_id: "bank-1".into(),
                booked_at: "2026-12-28".into(),
                merchant_name: "Fresh Market".into(),
                description: "Groceries".into(),
                note: "Older phone note".into(),
                amount: -42.50,
                currency: "EUR".into(),
                category_id: Some("groceries".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: base_hash.clone(),
                updated_at: "2026-12-28T13:00:00.000Z".into(),
                deleted_at: None,
                origin_device_id: "android-1".into(),
                field_updated_at: remote_ft,
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res1.auto_merged_count, 1);
    assert_eq!(res1.conflict_count, 0);
    let (cat, note): (String, String) = conn
        .query_row("SELECT category_id, note FROM transactions WHERE sync_id = 'sid-1'", [], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap();
    assert_eq!(cat, "groceries");
    assert_eq!(note, "Local note");

    // 2. Identical push -> skipped
    let res_skip = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "android-1".into(),
            device_name: "Pixel 9".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-1".into(),
                account_id: "a1".into(),
                external_id: "bank-1".into(),
                booked_at: "2026-12-28".into(),
                merchant_name: "Fresh Market".into(),
                description: "Groceries".into(),
                note: "Local note".into(),
                amount: -42.50,
                currency: "EUR".into(),
                category_id: Some("groceries".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: base_hash.clone(),
                updated_at: "2026-12-28T13:05:00.000Z".into(),
                deleted_at: None,
                origin_device_id: "android-1".into(),
                field_updated_at: BTreeMap::new(),
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res_skip.skipped_count, 1);

    // 3. Amount dual-edit -> recorded in sync_conflicts (amount_date), resolved with keep_both
    let res_amt = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "android-1".into(),
            device_name: "Pixel 9".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-1".into(),
                account_id: "a1".into(),
                external_id: "bank-1".into(),
                booked_at: "2026-12-28".into(),
                merchant_name: "Fresh Market".into(),
                description: "Groceries".into(),
                note: "Local note".into(),
                amount: -45.20,
                currency: "EUR".into(),
                category_id: Some("groceries".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: String::new(),
                updated_at: "2026-12-28T14:35:00.000Z".into(),
                deleted_at: None,
                origin_device_id: "android-1".into(),
                field_updated_at: BTreeMap::new(),
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res_amt.conflict_count, 1);
    let cid = res_amt.conflict_ids[0];
    assert_eq!(list_conflicts(&conn, false).unwrap()[0].conflict_kind, "amount_date");
    resolve_conflict(&conn, cid, "keep_both").unwrap();
    let total_tx: i64 = conn.query_row("SELECT COUNT(*) FROM transactions WHERE deleted_at IS NULL", [], |r| r.get(0)).unwrap();
    assert_eq!(total_tx, 2);

    // 4. Delete vs Edit -> recorded in sync_conflicts (delete_vs_edit), use_remote applies tombstone
    let res_del = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "android-1".into(),
            device_name: "Pixel 9".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-1".into(),
                account_id: "a1".into(),
                external_id: "bank-1".into(),
                booked_at: "2026-12-28".into(),
                merchant_name: "Fresh Market".into(),
                description: "Groceries".into(),
                note: "Local note".into(),
                amount: -42.50,
                currency: "EUR".into(),
                category_id: Some("groceries".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: base_hash,
                updated_at: "2026-12-28T15:00:00.000Z".into(),
                deleted_at: Some("2026-12-28T15:00:00.000Z".into()),
                origin_device_id: "android-1".into(),
                field_updated_at: BTreeMap::new(),
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res_del.conflict_count, 1);
    assert_eq!(list_conflicts(&conn, false).unwrap()[0].conflict_kind, "delete_vs_edit");
    resolve_conflict(&conn, res_del.conflict_ids[0], "use_remote").unwrap();

    // 5. pull_since returns tombstone so peer learns about deletion
    let pulled = pull_since(&conn, "2026-12-28T00:00:00.000Z", 50).unwrap();
    assert!(pulled.transactions.iter().any(|t| t.sync_id == "sid-1" && t.deleted_at.is_some()));

    // 6. Cross-source manual vs bank auto-merge within ±3 days
    let res_dup = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "android-1".into(),
            device_name: "Pixel 9".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-manual-cafe".into(),
                account_id: "a1".into(),
                external_id: "manual-cafe-1".into(),
                booked_at: "2026-12-26".into(),
                merchant_name: "Corner Cafe".into(),
                description: "".into(),
                note: "Offline coffee".into(),
                amount: -8.40,
                currency: "EUR".into(),
                category_id: Some("dining".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: String::new(),
                updated_at: "2026-12-26T10:00:00.000Z".into(),
                deleted_at: None,
                origin_device_id: "android-1".into(),
                field_updated_at: BTreeMap::new(),
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res_dup.inserted_count, 1);
    let res_bank = apply_sync_push(
        &conn,
        &SyncPushRequest {
            device_id: "mac-1".into(),
            device_name: "Mac".into(),
            transactions: vec![SyncTransactionPayload {
                sync_id: "sid-bank-cafe".into(),
                account_id: "a1".into(),
                external_id: "eb-cafe-99".into(),
                booked_at: "2026-12-28".into(),
                merchant_name: "Corner Cafe NL".into(),
                description: "POS".into(),
                note: "".into(),
                amount: -8.40,
                currency: "EUR".into(),
                category_id: Some("other".into()),
                event_id: None,
                is_recurring: false,
                is_transfer: false,
                content_hash: String::new(),
                updated_at: "2026-12-28T09:00:00.000Z".into(),
                deleted_at: None,
                origin_device_id: "mac-1".into(),
                field_updated_at: BTreeMap::new(),
                splits: vec![],
            }],
        },
    )
    .unwrap();
    assert_eq!(res_bank.auto_merged_count, 1);
    assert_eq!(res_bank.conflict_count, 0);
}

#[tokio::test]
async fn receivables_split_loan_exclusion_and_repayment_link() {
    use finance_os_server::routes::{build_router, AppState};
    use std::sync::Arc;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rec.sqlite");
    let mut cfg = finance_os_server::config::AppConfig::from_env();
    cfg.database_path = db_path.clone();
    cfg.master_key_file = dir.path().join(".master.key");
    cfg.frontend_dist = dir.path().join("static");
    std::fs::create_dir_all(&cfg.frontend_dist).unwrap();
    let keyring = finance_os_server::crypto::Keyring::load_or_init(None, None, &cfg.master_key_file).unwrap();
    db::initialize(&db_path).unwrap();

    {
        let c = db::open_connection(&db_path).unwrap();
        c.execute(
            "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('a1', 'manual', 'a1', 'Main', 'EUR')",
            [],
        ).unwrap();
        c.execute(
            "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, amount, currency, base_amount, base_currency, category_id, updated_at)
             VALUES ('s-din', 'a1', 't-din', '2026-12-20', 'Group Dinner', -100.0, 'EUR', -100.0, 'EUR', 'dining', '2026-12-20T12:00:00.000Z')",
            [],
        ).unwrap();
        c.execute(
            "INSERT INTO transactions(sync_id, account_id, external_id, booked_at, merchant_name, amount, currency, base_amount, base_currency, category_id, updated_at)
             VALUES ('s-rep', 'a1', 't-rep', '2026-12-22', 'Alice transfer', 60.0, 'EUR', 60.0, 'EUR', 'income', '2026-12-22T12:00:00.000Z')",
            [],
        ).unwrap();
    }

    let state = Arc::new(AppState {
        lan_manager: Arc::new(finance_os_server::lan::LanSyncManager::new(&db_path, 17420)),
        mcp_manager: Arc::new(finance_os_server::mcp::McpServerManager::new(&db_path, 17420)),
        config: cfg,
        keyring,
        vault_cache: finance_os_server::vault::VaultKeyCache::default(),
        is_lan_listener: false,
        is_tls_listener: false,
    });
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let base = format!("http://{addr}");
    let client = reqwest::Client::new();

    let txs_val: serde_json::Value = client.get(format!("{base}/api/transactions?month=2026-12")).send().await.unwrap().json().await.unwrap();
    let txs = txs_val["transactions"].as_array().unwrap();
    let dinner_id = txs.iter().find(|t| t["merchant_name"] == "Group Dinner").unwrap()["id"].as_i64().unwrap();
    let repay_id = txs.iter().find(|t| t["merchant_name"] == "Alice transfer").unwrap()["id"].as_i64().unwrap();

    // Split dinner: -40 dining + -60 loan to Alice
    let r_sp = client.put(format!("{base}/api/transactions/{dinner_id}/splits"))
        .json(&serde_json::json!({
            "splits": [
                { "category_id": "dining", "amount": -40.0 },
                { "category_id": "other", "amount": -60.0, "is_loan": true, "borrower_name": "Alice" }
            ]
        }))
        .send().await.unwrap();
    assert_eq!(r_sp.status(), 200);

    // Dashboard spend = 40 (60 loan excluded!), income = 60 (not linked yet)
    let dash1: serde_json::Value = client.get(format!("{base}/api/dashboard?month=2026-12")).send().await.unwrap().json().await.unwrap();
    assert!((dash1["summary"]["regular_spend"].as_f64().unwrap() - 40.0).abs() < 0.01);
    assert!((dash1["summary"]["income"].as_f64().unwrap() - 60.0).abs() < 0.01);

    // Wealth gross_assets & net_worth MUST stay 0 (unpaid loan NOT in total assets!)
    let wealth: serde_json::Value = client.get(format!("{base}/api/wealth")).send().await.unwrap().json().await.unwrap();
    assert_eq!(wealth["gross_assets"].as_f64().unwrap(), 0.0);
    assert_eq!(wealth["net_worth"].as_f64().unwrap(), 0.0);

    // Receivables has 1 open loan for Alice (60)
    let recs: serde_json::Value = client.get(format!("{base}/api/receivables")).send().await.unwrap().json().await.unwrap();
    assert_eq!(recs["summary"]["open_total"].as_f64().unwrap(), 60.0);
    let rec_id = recs["receivables"][0]["id"].as_i64().unwrap();

    // Link incoming +60 repayment
    let r_rep = client.post(format!("{base}/api/receivables/{rec_id}/repay"))
        .json(&serde_json::json!({ "repaid_transaction_id": repay_id }))
        .send().await.unwrap();
    assert_eq!(r_rep.status(), 200);

    // Now income MUST be 0 (repayment excluded from personal income!)
    let dash2: serde_json::Value = client.get(format!("{base}/api/dashboard?month=2026-12")).send().await.unwrap().json().await.unwrap();
    assert!((dash2["summary"]["income"].as_f64().unwrap() - 0.0).abs() < 0.01);

    // Both directions carry link metadata in /api/transactions
    let txs2: serde_json::Value = client.get(format!("{base}/api/transactions?month=2026-12")).send().await.unwrap().json().await.unwrap();
    let arr2 = txs2["transactions"].as_array().unwrap();
    let d_row = arr2.iter().find(|t| t["id"] == dinner_id).unwrap();
    let loan_sp = d_row["splits"].as_array().unwrap().iter().find(|s| s["is_loan"] == true).unwrap();
    assert_eq!(loan_sp["loan"]["status"], "repaid");
    assert_eq!(loan_sp["loan"]["repaid_transaction_id"], repay_id);
    let r_row = arr2.iter().find(|t| t["id"] == repay_id).unwrap();
    assert_eq!(r_row["repaid_receivables"][0]["source_transaction_id"], dinner_id);

    // Re-saving splits preserves repaid status/link!
    client.put(format!("{base}/api/transactions/{dinner_id}/splits"))
        .json(&serde_json::json!({
            "splits": [
                { "category_id": "dining", "amount": -40.0, "note": "My meal" },
                { "category_id": "other", "amount": -60.0, "is_loan": true, "borrower_name": "Alice", "receivable_id": rec_id }
            ]
        }))
        .send().await.unwrap();
    let recs_after: serde_json::Value = client.get(format!("{base}/api/receivables")).send().await.unwrap().json().await.unwrap();
    assert_eq!(recs_after["receivables"][0]["status"], "repaid");
    assert_eq!(recs_after["receivables"][0]["repaid_transaction_id"], repay_id);
}

#[test]
fn generic_transfer_rules_mirror_and_conserve_balance() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("xfer.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Synced bank account + generic manual wallet account (zero bank hardcoding)
    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('bank-a', 'enablebanking', 'uid-a', 'Bank A', 'EUR')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('wallet-b', 'manual', 'w-b', 'Wallet B', 'EUR')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider) VALUES ('wallet-b', 'Wallet B', '2026-12-01', 100.0, 'EUR', 'manual')",
        [],
    ).unwrap();

    // First transfer linked manually: -50 from Bank A -> +50 mirrored into Wallet B (balance 100 -> 150)
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id)
         VALUES ('bank-a', 'tx-1', '2026-12-10', 'Wallet Topup', 'Card top-up', -50.0, 'EUR', 'other')",
        [],
    ).unwrap();
    let tx1 = conn.last_insert_rowid();
    let mid1 = rules::link_transfer_mirror(&conn, tx1, "wallet-b").unwrap();

    let (is_t, link1): (i64, i64) = conn.query_row("SELECT is_transfer, linked_transfer_tx_id FROM transactions WHERE id = ?1", [tx1], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(is_t, 1);
    assert_eq!(link1, mid1);

    let (m_amt, m_t): (f64, i64) = conn.query_row("SELECT amount, is_transfer FROM transactions WHERE id = ?1", [mid1], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert!((m_amt - 50.0).abs() < 0.001);
    assert_eq!(m_t, 1);

    let bal1: f64 = conn.query_row("SELECT balance FROM cash_balance_snapshots WHERE account_name = 'Wallet B' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!((bal1 - 150.0).abs() < 0.001);

    // Idempotent re-link does NOT double-count balance!
    assert_eq!(rules::link_transfer_mirror(&conn, tx1, "wallet-b").unwrap(), mid1);
    let bal_idem: f64 = conn.query_row("SELECT balance FROM cash_balance_snapshots WHERE account_name = 'Wallet B' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!((bal_idem - 150.0).abs() < 0.001);

    // Save generic transfer rule -> auto-applies on future imports (balance 150 -> 175)
    conn.execute(
        "INSERT INTO transfer_rules(pattern, pattern_key, is_regex, target_account_id, is_enabled) VALUES ('Wallet Topup', 'wallet topup', 0, 'wallet-b', 1)",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, category_id)
         VALUES ('bank-a', 'tx-2', '2026-12-12', 'Wallet Topup', 'Second top-up', -25.0, 'EUR', 'other')",
        [],
    ).unwrap();
    let tx2 = conn.last_insert_rowid();
    assert!(rules::apply_transfer_rules_to_tx(&conn, tx2).unwrap());
    let bal2: f64 = conn.query_row("SELECT balance FROM cash_balance_snapshots WHERE account_name = 'Wallet B' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!((bal2 - 175.0).abs() < 0.001);

    // Unlink cleanly reverts mirror row & balance (175 -> 150)
    rules::unlink_transfer_mirror(&conn, tx2).unwrap();
    let bal3: f64 = conn.query_row("SELECT balance FROM cash_balance_snapshots WHERE account_name = 'Wallet B' ORDER BY id DESC LIMIT 1", [], |r| r.get(0)).unwrap();
    assert!((bal3 - 150.0).abs() < 0.001);
    let (is_t2, link2): (i64, Option<i64>) = conn.query_row("SELECT is_transfer, linked_transfer_tx_id FROM transactions WHERE id = ?1", [tx2], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
    assert_eq!(is_t2, 0);
    assert!(link2.is_none());
}

#[test]
fn investments_daily_snapshots_include_native_and_external_positions_only() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("inv.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    // Native stock position
    conn.execute(
        "INSERT INTO portfolio_positions(symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency)
         VALUES ('MSFT', 'Microsoft', 'Stock', 'eToro', 2.0, 300.0, 400.0, 'EUR')",
        [],
    ).unwrap();
    // External investment (kind='position') -> MUST be included!
    conn.execute(
        "INSERT INTO external_assets(source_label, external_key, kind, asset_class, account_name, symbol, name, quantity, avg_cost, current_price, value, currency, as_of_date)
         VALUES ('IBKR', 'vusa', 'position', 'ETF', 'IBKR Account', 'VUSA', 'Vanguard S&P 500', 10.0, 80.0, 100.0, 1000.0, 'EUR', '2026-12-29')",
        [],
    ).unwrap();
    // External cash deposit (kind='cash') -> MUST NOT be included in investments!
    conn.execute(
        "INSERT INTO external_assets(source_label, external_key, kind, asset_class, account_name, symbol, name, quantity, value, currency, as_of_date)
         VALUES ('Savings', 'sav1', 'cash', 'Cash', 'High Yield', '', 'Deposit EUR', 1.0, 5000.0, 'EUR', '2026-12-29')",
        [],
    ).unwrap();

    let res = finance_os_server::wealth::investments_trends(&conn, "1m").unwrap();
    let pos = res["positions"].as_array().unwrap();
    assert_eq!(pos.len(), 2);
    assert_eq!(res["summary"]["external_count"].as_i64().unwrap(), 1);
    assert!((res["summary"]["total_value"].as_f64().unwrap() - 1800.0).abs() < 0.01);
    assert!(res["snapshot_days"].as_i64().unwrap() >= 1);

    // Seed a previous day snapshot and verify multi-day trend returns 2 sorted dates
    conn.execute(
        "INSERT INTO position_daily_snapshots(snapshot_date, position_key, symbol, name, asset_class, account_name, source, source_label, quantity, avg_cost, current_price, currency, value_base, cost_base, base_currency)
         VALUES ('2026-12-20', 'native|etoro|MSFT', 'MSFT', 'Microsoft', 'Stock', 'eToro', 'native', '', 2.0, 300.0, 380.0, 'EUR', 760.0, 600.0, 'EUR')",
        [],
    ).unwrap();
    let res2 = finance_os_server::wealth::investments_trends(&conn, "1m").unwrap();
    assert_eq!(res2["dates"].as_array().unwrap().len(), 2);
    assert_eq!(res2["dates"][0].as_str().unwrap(), "2026-12-20");
}

#[test]
fn renamed_account_does_not_duplicate_cash_snapshots_in_wealth() {
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("rename_cash.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();

    conn.execute(
        "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('acc-1', 'enablebanking', 'u1', 'Old Name', 'EUR')",
        [],
    ).unwrap();
    conn.execute(
        "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
         VALUES ('acc-1', 'Old Name', '2026-12-28', 1000.0, 'EUR', 'enablebanking')",
        [],
    ).unwrap();
    // Rename account and record a newer snapshot with the new name
    conn.execute("UPDATE accounts SET name = 'New Name' WHERE id = 'acc-1'", []).unwrap();
    conn.execute(
        "INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency, provider)
         VALUES ('acc-1', 'New Name', '2026-12-29', 1200.0, 'EUR', 'enablebanking')",
        [],
    ).unwrap();

    let dash = finance_os_server::wealth::wealth_dashboard(&conn).unwrap();
    assert_eq!(dash.cash_accounts.len(), 1);
    assert_eq!(dash.cash_accounts[0].account_name, "New Name");
    assert!((dash.cash_total - 1200.0).abs() < 0.001);
}

// FIN-006: verifying eToro keys imports the holdings right away.
#[tokio::test]
async fn saving_etoro_keys_syncs_holdings_immediately() {
    use axum::{body::Body, http::Request, routing::get, Json, Router};
    use finance_os_server::lan::LanSyncManager;
    use finance_os_server::routes::{build_router, AppState};
    use finance_os_server::vault::VaultKeyCache;
    use serde_json::{json, Value};
    use std::sync::Arc;
    use tower::ServiceExt;

    // Uninvested money, as (credit, idle money in a copied portfolio); `None` = eToro leaves it out.
    let money = Arc::new(std::sync::Mutex::new(Some((100.0, 20.0))));
    let shown = money.clone();
    let fake = Router::new()
        .route(
            "/api/v1/trading/info/demo/pnl",
            get(move || async move {
                let mut portfolio = json!({ "positions": [
                    { "instrumentID": 1, "units": 2.0, "amount": 200.0 },
                    { "instrumentID": 2, "units": 1.0, "amount": 50.0 }
                ]});
                if let Some((credit, idle)) = *shown.lock().unwrap() {
                    portfolio["credit"] = json!(credit);
                    portfolio["mirrors"] = json!([{ "availableAmount": idle, "positions": [] }]);
                }
                Json(json!({ "clientPortfolio": portfolio }))
            }),
        )
        .route(
            "/ecb.xml",
            get(|| async { "<Cube><Cube time='2026-12-30'><Cube currency='USD' rate='1.25'/></Cube></Cube>" }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });
    std::env::set_var("ETORO_API_URL", &base);

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("etoro.sqlite");
    db::initialize(&db_path).unwrap();
    let mut cfg = AppConfig::from_env();
    cfg.database_path = db_path.clone();
    cfg.master_key_file = dir.path().join(".master.key");
    cfg.bind_host = "127.0.0.1".into();
    cfg.ecb_fx_url = format!("{base}/ecb.xml");
    let app = build_router(Arc::new(AppState {
        keyring: Keyring::load_or_init(None, None, &cfg.master_key_file).unwrap(),
        config: cfg,
        vault_cache: VaultKeyCache::default(),
        lan_manager: Arc::new(LanSyncManager::new(&db_path, 17420)),
        mcp_manager: Arc::new(finance_os_server::mcp::McpServerManager::new(&db_path, 17420)),
        is_lan_listener: false,
        is_tls_listener: false,
    }));
    let put = |body: Value| {
        let app = app.clone();
        async move {
            let res = app
                .oneshot(
                    Request::put("/api/credentials/etoro")
                        .header("content-type", "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = res.status();
            let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
            (status, serde_json::from_slice::<Value>(&bytes).unwrap())
        }
    };
    let count = |sql: &str| -> i64 {
        db::open_connection(&db_path).unwrap().query_row(sql, [], |r| r.get(0)).unwrap()
    };
    let keys = json!({ "public_key": "p", "secret_key": "s", "environment": "demo", "auto_sync": true });

    let (status, body) = put(keys.clone()).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(body["sync"]["position_count"], 2, "{body}");
    assert_eq!(body["sync"]["fx_missing"], false, "{body}");
    assert_eq!(count("SELECT COUNT(*) FROM portfolio_positions WHERE account_name = 'eToro'"), 2);
    // FIN-025
    assert_eq!(body["sync"]["cash"], json!([{ "currency": "USD", "amount": 120.0 }]), "{body}");
    assert_eq!(count("SELECT auto_sync_enabled FROM integration_settings WHERE provider = 'etoro'"), 1);

    // Saving again never duplicates holdings, and leaves the daily setting alone unless told otherwise.
    let (_, body) = put(json!({ "public_key": "p2" })).await;
    assert_eq!(body["sync"]["position_count"], 2, "{body}");
    assert_eq!(count("SELECT COUNT(*) FROM portfolio_positions WHERE account_name = 'eToro'"), 2);
    assert_eq!(count("SELECT auto_sync_enabled FROM integration_settings WHERE provider = 'etoro'"), 1);

    // FIN-025: cash eToro leaves out keeps its last known value; cash that is spent becomes 0.
    *money.lock().unwrap() = None;
    let (_, body) = put(json!({ "public_key": "p3" })).await;
    assert_eq!((&body["sync"]["position_count"], &body["sync"]["cash"]), (&json!(2), &Value::Null), "{body}");
    let wealth = || finance_os_server::wealth::wealth_dashboard(&db::open_connection(&db_path).unwrap()).unwrap();
    assert_eq!(wealth().cash_accounts.iter().map(|c| c.balance).collect::<Vec<_>>(), [120.0]);
    *money.lock().unwrap() = Some((0.0, 0.0));
    put(json!({ "public_key": "p4" })).await;
    assert_eq!(wealth().cash_accounts.iter().map(|c| c.balance).collect::<Vec<_>>(), [0.0]);

    // If storing the holdings fails, the verified keys are still saved and the reason is reported.
    db::open_connection(&db_path)
        .unwrap()
        .execute_batch("CREATE TRIGGER block BEFORE INSERT ON portfolio_positions BEGIN SELECT RAISE(ABORT, 'blocked'); END;")
        .unwrap();
    let (status, body) = put(json!({ "public_key": "p3" })).await;
    assert!(status.is_success(), "{body}");
    assert_eq!(body["saved"], true);
    assert!(body["sync_error"].is_string(), "{body}");
    assert_eq!(count("SELECT COUNT(*) FROM integration_credentials WHERE provider = 'etoro'"), 1);
    // A failed refresh keeps the previous holdings instead of leaving the list empty.
    assert_eq!(count("SELECT COUNT(*) FROM portfolio_positions WHERE account_name = 'eToro'"), 2);
}

// FIN-007: the QR code and the button lead to the same official page; nothing secret or user-supplied is encoded.
#[tokio::test]
async fn key_page_links_are_fixed_official_urls_with_local_qr() {
    use axum::{body::Body, http::Request};
    use finance_os_server::auth::render_qr_svg;
    use finance_os_server::routes::{build_router, AppState};
    use finance_os_server::vault::VaultKeyCache;
    use std::sync::Arc;
    use tower::ServiceExt;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("keys.sqlite");
    db::initialize(&db_path).unwrap();
    let mut cfg = AppConfig::from_env();
    cfg.database_path = db_path.clone();
    cfg.master_key_file = dir.path().join(".master.key");
    cfg.bind_host = "127.0.0.1".into();
    let app = build_router(Arc::new(AppState {
        keyring: Keyring::load_or_init(None, None, &cfg.master_key_file).unwrap(),
        config: cfg,
        vault_cache: VaultKeyCache::default(),
        lan_manager: Arc::new(finance_os_server::lan::LanSyncManager::new(&db_path, 17420)),
        mcp_manager: Arc::new(finance_os_server::mcp::McpServerManager::new(&db_path, 17420)),
        is_lan_listener: false,
        is_tls_listener: false,
    }));
    for (provider, url) in [
        ("etoro", Some("https://www.etoro.com/settings/trade")),
        ("trading212", Some("https://app.trading212.com/")),
        ("okx", Some("https://my.okx.com/account/my-api")),
        ("bitvavo", Some("https://account.bitvavo.com/user/api")),
        ("enablebanking", Some("https://enablebanking.com/cp/applications")),
        ("unknown", None),
    ] {
        let res = app
            .clone()
            .oneshot(Request::get(format!("/api/integrations/key-page/{provider}")).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(res.status().is_success(), url.is_some(), "{provider}");
        if let Some(url) = url {
            let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
            let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["url"], url);
            assert_eq!(body["qr_svg"], render_qr_svg(url).unwrap());
        }
    }
}

// FIN-008: the three parts always add up to the salary, to the cent.
#[test]
fn salary_split_adds_up_exactly() {
    use finance_os_server::salary_plan::split_cents;
    assert_eq!(split_cents(3000.0, [3.0, 5.0, 2.0]), [900.0, 1500.0, 600.0]);
    for total in [2847.33, 0.01, 1999.99, 3210.07] {
        for parts in [[3.0, 5.0, 2.0], [1.0, 1.0, 1.0], [50.0, 30.0, 20.0], [0.0, 1.0, 0.0]] {
            let out = split_cents(total, parts);
            let cents: i64 = out.iter().map(|v| (v * 100.0).round() as i64).sum();
            assert_eq!(cents, (total * 100.0_f64).round() as i64, "{total} {parts:?} {out:?}");
            assert!(out.iter().zip(parts).all(|(v, p)| *v >= 0.0 && (p > 0.0 || *v == 0.0)));
        }
    }
}

// FIN-008: finds the salary, splits it over the chosen accounts and tracks the emergency fund.
#[tokio::test]
async fn salary_plan_detects_salary_and_saves_choices() {
    use axum::{body::Body, http::Request};
    use finance_os_server::routes::{build_router, AppState};
    use finance_os_server::salary_plan::overview;
    use finance_os_server::vault::VaultKeyCache;
    use serde_json::{json, Value};
    use std::sync::Arc;
    use tower::ServiceExt;

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("salary.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    for (id, name) in [("pay", "ING"), ("fun", "Revolut"), ("save", "Savings")] {
        conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES (?1, 'manual', ?1, ?2, 'EUR')", [id, name]).unwrap();
    }
    let tx = |ext: &str, date: &str, who: &str, amount: f64, cat: &str, transfer: i64| {
        conn.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, amount, currency, category_id, is_transfer) VALUES ('pay', ?1, ?2, ?3, ?4, 'EUR', ?5, ?6)",
            params![ext, date, who, amount, cat, transfer],
        )
        .unwrap();
    };

    // Default ratio is 3:5:2 and nothing is invented without a salary.
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["plan"]["need"], 3.0);
    assert_eq!(v["plan"]["want"], 5.0);
    assert_eq!(v["plan"]["saving"], 2.0);
    assert!(v["salary"].is_null());
    assert!(v["emergency"]["monthly_cost"].is_null());

    for (m, spend) in [("2026-09", 900.0), ("2026-10", 1000.0), ("2026-11", 1100.0)] {
        tx(&format!("rent{m}"), &format!("{m}-03"), "Rent", -spend, "other", 0);
    }
    tx("moved", "2026-11-05", "Own savings", -5000.0, "other", 1);
    tx("nov", "2026-11-25", "ACME Payroll", 2900.0, "income", 0);
    tx("own", "2026-12-24", "From savings", 9000.0, "income", 1);
    tx("tikkie", "2026-12-26", "Friend", 40.0, "income", 0);

    // December salary is not in yet: show November's and say so.
    let v = overview(&conn, day("2026-12-24")).unwrap();
    assert_eq!(v["salary"]["merchant_name"], "ACME Payroll");
    assert_eq!(v["salary"]["arrived"], false);

    // Small income in the current month must not pass for the salary.
    let v = overview(&conn, day("2026-12-26")).unwrap();
    assert_eq!(v["salary"]["merchant_name"], "ACME Payroll");
    assert_eq!(v["salary"]["arrived"], false);
    tx("dec", "2026-12-28", "ACME Payroll", 3000.0, "income", 0);

    // Living costs: average of the last three full months, own transfers left out.
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["salary"]["amount"], 3000.0);
    assert_eq!(v["salary"]["arrived"], true);
    assert_eq!(v["emergency"]["monthly_cost"], 1000.0);

    let mut cfg = AppConfig::from_env();
    cfg.database_path = db_path.clone();
    cfg.master_key_file = dir.path().join(".master.key");
    cfg.bind_host = "127.0.0.1".into();
    let app = build_router(Arc::new(AppState {
        keyring: Keyring::load_or_init(None, None, &cfg.master_key_file).unwrap(),
        config: cfg,
        vault_cache: VaultKeyCache::default(),
        lan_manager: Arc::new(finance_os_server::lan::LanSyncManager::new(&db_path, 17420)),
        mcp_manager: Arc::new(finance_os_server::mcp::McpServerManager::new(&db_path, 17420)),
        is_lan_listener: false,
        is_tls_listener: false,
    }));
    let put = |body: Value| {
        let app = app.clone();
        async move {
            app.oneshot(
                Request::put("/api/salary-plan")
                    .header("content-type", "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
            .status()
        }
    };
    let good = json!({
        "need": 50, "want": 30, "saving": 20,
        "need_account_id": "pay", "want_account_id": "fun", "saving_account_id": "save",
        "salary_payer": "ACME Payroll", "emergency_target": 6000, "emergency_account_id": "save"
    });
    assert!(put(good.clone()).await.is_success());
    for (field, bad) in [("need", json!(-1)), ("saving_account_id", json!("nope")), ("emergency_target", json!(-5))] {
        let mut body = good.clone();
        body[field] = bad;
        assert_eq!(put(body).await.as_u16(), 400, "{field}");
    }
    assert_eq!(put(json!({ "need": 0, "want": 0, "saving": 0 })).await.as_u16(), 400);

    conn.execute("INSERT INTO cash_balance_snapshots(account_id, account_name, snapshot_date, balance, currency) VALUES ('save', 'Savings', '2026-12-01', 2500.0, 'EUR')", []).unwrap();
    let v = overview(&conn, day("2026-12-30")).unwrap();
    let parts: Vec<(f64, &str, bool)> = v["allocation"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| (a["amount"].as_f64().unwrap(), a["account_id"].as_str().unwrap(), a["stays"].as_bool().unwrap()))
        .collect();
    assert_eq!(parts, vec![(1500.0, "pay", true), (900.0, "fun", false), (600.0, "save", false)]);
    assert_eq!(v["emergency"]["target"], 6000.0);
    assert_eq!(v["emergency"]["saved"], 2500.0);
    assert_eq!(v["emergency"]["gap"], 3500.0);

    // Choosing another payer overrides the guess.
    let mut other = good.clone();
    other["salary_payer"] = json!("Friend");
    assert!(put(other).await.is_success());
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["salary"]["amount"], 40.0);
}

// FIN-008: encrypted vaults made by an older version have no salary table; it is added on first use.
#[test]
fn salary_plan_works_on_vaults_from_older_versions() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("old.sqlite");
    let key = "ab".repeat(32);
    db::initialize_encrypted(&path, &key).unwrap();
    let conn = db::open_vault_connection(&path, Some(&key)).unwrap();
    conn.execute_batch("DROP TABLE salary_plan").unwrap();
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    let v = finance_os_server::salary_plan::overview(&conn, today).unwrap();
    assert_eq!(v["plan"]["want"], 5.0);

    let mut plan = finance_os_server::salary_plan::load(&conn).unwrap();
    plan.want = 4.0;
    finance_os_server::salary_plan::save(&conn, &plan).unwrap();
    assert_eq!(finance_os_server::salary_plan::load(&conn).unwrap().want, 4.0);
}

/// Router over a fresh database, plus a helper that sends one JSON request.
fn test_app(db_path: &std::path::Path) -> axum::Router {
    use finance_os_server::routes::{build_router, AppState};
    let mut cfg = AppConfig::from_env();
    cfg.database_path = db_path.to_path_buf();
    cfg.master_key_file = db_path.with_extension("key");
    cfg.bind_host = "127.0.0.1".into();
    build_router(std::sync::Arc::new(AppState {
        keyring: Keyring::load_or_init(None, None, &cfg.master_key_file).unwrap(),
        config: cfg,
        vault_cache: Default::default(),
        lan_manager: std::sync::Arc::new(finance_os_server::lan::LanSyncManager::new(db_path, 17420)),
        mcp_manager: std::sync::Arc::new(finance_os_server::mcp::McpServerManager::new(db_path, 17420)),
        is_lan_listener: false,
        is_tls_listener: false,
    }))
}

async fn send(app: &axum::Router, method: &str, uri: &str, body: serde_json::Value) -> (u16, serde_json::Value) {
    use tower::ServiceExt;
    let req = axum::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("content-type", "application/json")
        .body(axum::body::Body::from(body.to_string()))
        .unwrap();
    let res = app.clone().oneshot(req).await.unwrap();
    let status = res.status().as_u16();
    let bytes = axum::body::to_bytes(res.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null))
}

// FIN-017: moving money between bank and wallet is neither income nor spending; counting finds the rest.
#[tokio::test]
async fn cash_wallet_tracks_balance_and_unrecorded_spending() {
    use serde_json::json;
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("cash.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    let app = test_app(&db_path);
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('bank', 'enablebanking', 'bank', 'ING', 'EUR')", []).unwrap();
    conn.execute(
        "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, amount, currency, category_id) VALUES ('bank', 'atm', ?1, 'Geldmaat', -100.0, 'EUR', 'other')",
        [&today],
    )
    .unwrap();
    let entry = |kind: &str, amount: f64| json!({ "kind": kind, "amount": amount, "booked_at": today, "label": kind });

    let (_, v) = send(&app, "GET", "/api/cash", json!(null)).await;
    assert_eq!(v["opened"], false);

    // Opening balance is not income.
    let (s, v) = send(&app, "POST", "/api/cash/entries", entry("count", 50.0)).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(v["opened"], true);
    assert_eq!(v["balance"], 50.0);
    assert_eq!(v["month"]["income"], 0.0);

    send(&app, "POST", "/api/cash/entries", entry("income", 200.0)).await;
    let (_, v) = send(&app, "POST", "/api/cash/entries", entry("withdraw", 100.0)).await;
    assert_eq!(v["balance"], 350.0);
    assert_eq!(v["month"]["income"], 200.0);
    assert_eq!(v["month"]["withdrawn"], 100.0);
    assert_eq!(v["month"]["spent"], 0.0);

    // The bank side is only offered; it changes after the user confirms it, and nothing is counted twice.
    let pending = v["entries"].as_array().unwrap().iter().find(|e| e["kind"] == "withdraw").unwrap().clone();
    assert_eq!(pending["matches"][0]["merchant_name"], "Geldmaat");
    let is_transfer = || -> i64 { conn.query_row("SELECT is_transfer FROM transactions WHERE external_id = 'atm'", [], |r| r.get(0)).unwrap() };
    assert_eq!(is_transfer(), 0);
    let uri = format!("/api/cash/entries/{}/match", pending["id"]);
    let (s, v) = send(&app, "POST", &uri, json!({ "transaction_id": pending["matches"][0]["id"] })).await;
    assert_eq!(s, 200, "{v}");
    assert_eq!(is_transfer(), 1);
    assert_eq!(v["balance"], 350.0);
    assert_eq!(v["month"]["withdrawn"], 100.0);

    send(&app, "POST", "/api/cash/entries", entry("deposit", 60.0)).await;
    let mut lunch = entry("expense", 20.0);
    lunch["category_id"] = json!("dining");
    send(&app, "POST", "/api/cash/entries", lunch).await;
    // 270 should be left; counting 80 shows 190 of spending that was not written down.
    let (_, v) = send(&app, "POST", "/api/cash/entries", entry("count", 80.0)).await;
    assert_eq!(v["balance"], 80.0);
    assert_eq!(v["month"]["spent"], 210.0);
    assert_eq!(v["month"]["income"], 200.0);
    assert_eq!(v["month"]["deposited"], 60.0);

    // Net worth holds the wallet once, with the counted amount.
    let wd = wealth_dashboard(&conn).unwrap();
    assert_eq!(wd.cash_accounts.len(), 1);
    assert!((wd.cash_accounts[0].balance - 80.0).abs() < 0.001);

    for bad in [entry("income", -5.0), entry("income", 0.0), entry("steal", 5.0), entry("count", -1.0)] {
        assert_eq!(send(&app, "POST", "/api/cash/entries", bad).await.0, 400);
    }
    let mut undated = entry("income", 5.0);
    undated["booked_at"] = json!("soon");
    assert_eq!(send(&app, "POST", "/api/cash/entries", undated).await.0, 400);
}

// FIN-017: the ratio applies to salary plus cash, cash is spent first, savings always come from the bank.
#[tokio::test]
async fn salary_split_includes_cash_only_when_enabled() {
    use finance_os_server::salary_plan::{load, overview, save};
    use serde_json::json;
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("mix.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    let app = test_app(&db_path);
    let day = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('bank', 'manual', 'bank', 'ING', 'EUR')", []).unwrap();
    for (ext, date) in [("nov", "2026-11-25"), ("dec", "2026-12-24")] {
        conn.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, amount, currency, category_id) VALUES ('bank', ?1, ?2, 'ACME', 3000.0, 'EUR', 'income')",
            [ext, date],
        )
        .unwrap();
    }
    // Before the last salary, in the window, and after this salary: only the middle one counts.
    for (date, amount) in [("2026-11-20", 70.0), ("2026-12-10", 200.0), ("2026-12-28", 40.0)] {
        let body = json!({ "kind": "income", "amount": amount, "booked_at": date, "label": "Tutoring" });
        assert_eq!(send(&app, "POST", "/api/cash/entries", body).await.0, 200);
    }
    let amounts = |v: &serde_json::Value, key: &str| -> Vec<f64> { v["allocation"].as_array().unwrap().iter().map(|a| a[key].as_f64().unwrap()).collect() };

    // Off by default: exactly the salary-only result.
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["plan"]["has_cash"], false);
    assert!(v["cash"].is_null());
    assert_eq!(amounts(&v, "amount"), [900.0, 1500.0, 600.0]);

    let mut plan = load(&conn).unwrap();
    plan.has_cash = true;
    save(&conn, &plan).unwrap();
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["cash"]["received"], 200.0);
    assert_eq!(amounts(&v, "total"), [960.0, 1600.0, 640.0]);
    assert_eq!(amounts(&v, "cash"), [0.0, 200.0, 0.0]);
    assert_eq!(amounts(&v, "amount"), [960.0, 1400.0, 640.0]);
    assert_eq!(v["cash"]["withdraw"], 0.0);
    assert_eq!(v["cash"]["deposit"], 0.0);

    // 25% of the 2560 spending money in cash: 440 more has to be withdrawn.
    plan.cash_share_pct = Some(25.0);
    save(&conn, &plan).unwrap();
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["cash"]["withdraw"], 440.0);
    assert_eq!(v["cash"]["share_pct"], 25.0);
    assert_eq!(amounts(&v, "amount").iter().sum::<f64>() + 440.0, 3000.0);

    // 5% is 128: the other 72 goes to the bank.
    plan.cash_share_pct = Some(5.0);
    save(&conn, &plan).unwrap();
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["cash"]["deposit"], 72.0);
    assert_eq!(amounts(&v, "amount").iter().sum::<f64>() - 72.0, 3000.0);

    plan.cash_share_pct = Some(120.0);
    assert!(save(&conn, &plan).is_err());

    // More cash than spending money: savings are still fully covered and the rest is deposited.
    plan.cash_share_pct = None;
    save(&conn, &plan).unwrap();
    let body = json!({ "kind": "income", "amount": 14800.0, "booked_at": "2026-12-11", "label": "Car" });
    send(&app, "POST", "/api/cash/entries", body).await;
    let v = overview(&conn, day("2026-12-30")).unwrap();
    assert_eq!(v["salary"]["merchant_name"], "ACME", "cash is never taken for the salary");
    assert_eq!(amounts(&v, "amount"), [0.0, 0.0, 3600.0]);
    assert_eq!(v["cash"]["deposit"], 600.0);
}

// FIN-017: the salary table of the previous release gets the cash columns on first use.
#[test]
fn salary_plan_adds_cash_columns_to_existing_table() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("prev.sqlite");
    db::initialize(&path).unwrap();
    let conn = db::open_connection(&path).unwrap();
    conn.execute_batch(
        "DROP TABLE salary_plan;
         CREATE TABLE salary_plan (id INTEGER PRIMARY KEY CHECK (id = 1), need REAL NOT NULL DEFAULT 3, want REAL NOT NULL DEFAULT 5, saving REAL NOT NULL DEFAULT 2,
            need_account_id TEXT, want_account_id TEXT, saving_account_id TEXT, salary_payer TEXT NOT NULL DEFAULT '', emergency_target REAL NOT NULL DEFAULT 0,
            emergency_account_id TEXT, updated_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP);
         INSERT INTO salary_plan(id, want, emergency_target) VALUES (1, 4, 6000);",
    )
    .unwrap();
    let plan = finance_os_server::salary_plan::load(&conn).unwrap();
    assert_eq!((plan.want, plan.emergency_target, plan.has_cash), (4.0, 6000.0, false));
}

// FIN-018: repeated payments are suggested, and only count once the user accepts them.
#[tokio::test]
async fn fixed_costs_are_suggested_and_managed_by_the_user() {
    use finance_os_server::fixed_costs::overview;
    use serde_json::json;
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("fixed.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    conn.execute_batch("DROP TABLE IF EXISTS fixed_costs").unwrap(); // vaults from older versions
    let app = test_app(&db_path);
    let today = chrono::NaiveDate::from_ymd_opt(2026, 12, 30).unwrap();
    conn.execute("INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('bank', 'manual', 'bank', 'ING', 'EUR')", []).unwrap();
    let tx = |date: &str, who: &str, amount: f64, transfer: i64| {
        conn.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, amount, currency, category_id, is_transfer) VALUES ('bank', ?1, ?2, ?3, ?4, 'EUR', 'other', ?5)",
            params![format!("{who}{date}"), date, who, amount, transfer],
        )
        .unwrap();
    };
    for m in ["10", "11", "12"] {
        tx(&format!("2026-{m}-01"), "Landlord", -600.0, 0);
        tx(&format!("2026-{m}-05"), "Own savings", -300.0, 1);
        // Weekly shopping at a similar price is not a fixed cost.
        for d in ["02", "09", "16", "23"] {
            tx(&format!("2026-{m}-{d}"), "Supermarket", -50.0, 0);
        }
    }
    tx("2025-03-10", "Insurer", -230.0, 0);
    tx("2026-03-10", "Insurer", -240.0, 0);
    for m in ["05", "06", "07"] {
        tx(&format!("2026-{m}-15"), "Old gym", -30.0, 0); // cancelled long ago
    }

    let v = overview(&conn, today).unwrap();
    let mut found: Vec<(String, f64, String)> = v["suggestions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["name"].as_str().unwrap().into(), s["amount"].as_f64().unwrap(), s["period"].as_str().unwrap().into()))
        .collect();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    assert_eq!(found, vec![("Insurer".to_string(), 240.0, "year".to_string()), ("Landlord".to_string(), 600.0, "month".to_string())]);
    assert_eq!(v["monthly_total"], 0.0, "suggestions do not count yet");

    for s in v["suggestions"].as_array().unwrap() {
        assert_eq!(send(&app, "POST", "/api/fixed-costs", s.clone()).await.0, 200);
    }
    let (_, v) = send(&app, "POST", "/api/fixed-costs", json!({ "name": "Phone", "amount": 20, "period": "month" })).await;
    assert_eq!(v["items"].as_array().unwrap().len(), 3);
    assert_eq!(v["monthly_total"], 640.0); // 600 + 240 / 12 + 20
    let insurer = v["items"].as_array().unwrap().iter().find(|i| i["name"] == "Insurer").unwrap();
    assert_eq!((insurer["monthly"].as_f64(), insurer["due_month"].as_i64()), (Some(20.0), Some(3)));
    assert!(overview(&conn, today).unwrap()["suggestions"].as_array().unwrap().is_empty(), "nothing is listed twice");

    // Adding the same payment again updates it instead of doubling it.
    send(&app, "POST", "/api/fixed-costs", json!({ "name": "landlord", "amount": 620, "period": "month" })).await;
    let v = overview(&conn, today).unwrap();
    assert_eq!(v["items"].as_array().unwrap().len(), 3);
    assert_eq!(v["monthly_total"], 660.0);

    let id = |v: &serde_json::Value, name: &str| v["items"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().eq_ignore_ascii_case(name)).unwrap()["id"].to_string();
    let (s, v2) = send(&app, "PUT", &format!("/api/fixed-costs/{}", id(&v, "Phone")), json!({ "name": "Phone", "amount": 25, "period": "month" })).await;
    assert_eq!((s, v2["monthly_total"].as_f64()), (200, Some(665.0)));

    // A removed item stays away and is not suggested again.
    send(&app, "DELETE", &format!("/api/fixed-costs/{}", id(&v, "Landlord")), json!(null)).await;
    let v = overview(&conn, today).unwrap();
    assert_eq!(v["monthly_total"], 45.0);
    assert!(v["suggestions"].as_array().unwrap().is_empty());

    for bad in [
        json!({ "name": " ", "amount": 5, "period": "month" }),
        json!({ "name": "x", "amount": 0, "period": "month" }),
        json!({ "name": "x", "amount": 5, "period": "week" }),
        json!({ "name": "x", "amount": 5, "period": "year", "due_month": 13 }),
    ] {
        assert_eq!(send(&app, "POST", "/api/fixed-costs", bad).await.0, 400);
    }
}

// FIN-019: Trading 212 works like eToro: verified keys import the holdings right away.
#[tokio::test]
async fn trading212_keys_import_holdings_in_account_currency() {
    use axum::{extract::Path, http::{HeaderMap, StatusCode}, response::IntoResponse, routing::get, Json, Router};
    use serde_json::json;
    use std::sync::atomic::{AtomicBool, Ordering};
    static METADATA_DOWN: AtomicBool = AtomicBool::new(false);
    static POSITIONS_DOWN: AtomicBool = AtomicBool::new(false);
    static SUMMARY_DENIED: AtomicBool = AtomicBool::new(false);

    let fake = Router::new().route(
        "/api/v0/equity/*path",
        get(|Path(path): Path<String>, headers: HeaderMap| async move {
            // Basic base64("key:secret")
            if headers.get("authorization").and_then(|v| v.to_str().ok()) != Some("Basic a2V5OnNlY3JldA==") {
                return StatusCode::UNAUTHORIZED.into_response();
            }
            if path == "metadata/instruments" {
                if METADATA_DOWN.load(Ordering::SeqCst) {
                    return StatusCode::TOO_MANY_REQUESTS.into_response();
                }
                return Json(json!([
                    { "ticker": "AAPL_US_EQ", "type": "STOCK" }, { "ticker": "VWCEd_EQ", "type": "ETF" }, { "ticker": "VODl_EQ", "type": "STOCK" }
                ])).into_response();
            }
            if path == "account/summary" {
                if SUMMARY_DENIED.load(Ordering::SeqCst) {
                    return StatusCode::FORBIDDEN.into_response();
                }
                return Json(json!({ "currency": "EUR", "totalValue": 1060.0, "cash": { "availableToTrade": 50.0, "inPies": 10.0, "reservedForOrders": 5.0 } })).into_response();
            }
            if POSITIONS_DOWN.load(Ordering::SeqCst) {
                return StatusCode::INTERNAL_SERVER_ERROR.into_response();
            }
            let pos = |ticker: &str, name: &str, cur: &str, qty: f64, price: f64, cost: f64, value: f64| json!({
                "instrument": { "ticker": ticker, "name": name, "currency": cur }, "quantity": qty, "currentPrice": price, "averagePricePaid": price,
                "walletImpact": { "currency": "EUR", "totalCost": cost, "currentValue": value }
            });
            Json(json!([
                pos("AAPL_US_EQ", "Apple", "USD", 2.0, 250.0, 300.0, 400.0),
                pos("VWCEd_EQ", "Vanguard FTSE All-World", "EUR", 4.0, 125.0, 440.0, 500.0),
                pos("VODl_EQ", "Vodafone", "GBX", 100.0, 80.0, 90.0, 95.0), // quoted in pence
            ])).into_response()
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    std::env::set_var("TRADING212_API_URL", format!("http://{}", listener.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("t212.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    conn.execute("INSERT INTO portfolio_positions(symbol, name, account_name, quantity) VALUES ('TSLA', 'Tesla', 'eToro', 1)", []).unwrap();
    conn.execute("INSERT INTO asset_classes(name) VALUES ('ETF')", []).unwrap(); // only classes the user has are used
    let app = test_app(&db_path);

    // Wrong keys are never saved.
    let (s, v) = send(&app, "PUT", "/api/credentials/trading212", json!({ "public_key": "key", "secret_key": "wrong", "environment": "real" })).await;
    assert_eq!(s, 400);
    assert!(v.to_string().contains("rejected the keys"), "{v}");
    let (_, v) = send(&app, "GET", "/api/integrations/status", json!(null)).await;
    assert_eq!(v["trading212"]["configured"], false);

    let keys = json!({ "public_key": "key", "secret_key": "secret", "environment": "real", "auto_sync": true });
    let (s, v) = send(&app, "PUT", "/api/credentials/trading212", keys).await;
    assert_eq!((s, v["sync"]["position_count"].as_i64(), v["sync"]["fx_missing"].as_bool()), (200, Some(3), Some(false)), "{v}");
    assert_eq!(v["sync"]["cash"], json!([{ "currency": "EUR", "amount": 65.0 }]), "{v}");
    let (_, v) = send(&app, "GET", "/api/integrations/status", json!(null)).await;
    assert_eq!(v["trading212"]["configured"], true);
    assert_eq!(v["settings"]["trading212"]["auto_sync_enabled"], true);
    assert_eq!(v["etoro"]["configured"], false);

    let rows = || -> Vec<(String, String, f64, f64, String)> {
        conn.prepare("SELECT symbol, asset_class, ROUND(quantity * avg_cost, 2), ROUND(quantity * current_price, 2), currency FROM portfolio_positions WHERE account_name = 'Trading 212' ORDER BY symbol")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let row = |s: &str, c: &str, cost: f64, value: f64| (s.to_string(), c.to_string(), cost, value, "EUR".to_string());
    let expected = vec![row("AAPL", "Stock", 300.0, 400.0), row("VOD", "Stock", 90.0, 95.0), row("VWCE", "ETF", 440.0, 500.0)];
    assert_eq!(rows(), expected);

    // FIN-025: broker cash counts once in the net worth, and apart from money at the bank.
    let (s, _) = send(&app, "POST", "/api/wealth/cash-snapshots", json!({ "account_name": "ING", "snapshot_date": "2026-12-31", "balance": 1000.0 })).await;
    assert!(s < 300, "{s}");
    let wealth = || finance_os_server::wealth::wealth_dashboard(&conn).unwrap();
    let check_cash = || {
        let w = wealth();
        assert_eq!((w.cash_total, w.broker_cash_total, w.net_worth), (1065.0, 65.0, 1065.0 + 995.0));
        let kinds: Vec<_> = w.cash_accounts.iter().map(|c| (c.account_name.clone(), c.is_broker)).collect();
        assert_eq!(kinds, [("ING".to_string(), false), ("Trading 212 · EUR".to_string(), true)]);
    };
    check_cash();
    // It has no transactions, so it is not offered as an account to book on or to link a bank to.
    let (_, v) = send(&app, "GET", "/api/accounts", json!(null)).await;
    assert!(!v.to_string().contains("Trading 212"), "{v}");
    let (s, v) = send(&app, "GET", "/api/integrations/enable-banking/pending-accounts", json!(null)).await;
    assert!(s == 200 && !v.to_string().contains("Trading 212"), "{s} {v}");

    // Without instrument details an ETF stays an ETF, and syncing again adds nothing twice.
    METADATA_DOWN.store(true, Ordering::SeqCst);
    assert_eq!(send(&app, "POST", "/api/integrations/trading212/sync", json!(null)).await.0, 200);
    assert_eq!(rows(), expected);
    check_cash();

    // A key without account access still updates the holdings and keeps the last known cash.
    SUMMARY_DENIED.store(true, Ordering::SeqCst);
    let (s, v) = send(&app, "POST", "/api/integrations/trading212/sync", json!(null)).await;
    assert_eq!((s, v["position_count"].as_i64(), v["cash"].is_null()), (200, Some(3), true), "{v}");
    check_cash();

    // A failed refresh keeps the holdings, and eToro is never touched.
    POSITIONS_DOWN.store(true, Ordering::SeqCst);
    assert_eq!(send(&app, "POST", "/api/integrations/trading212/sync", json!(null)).await.0, 400);
    assert_eq!(rows(), expected);
    let etoro: i64 = conn.query_row("SELECT COUNT(*) FROM portfolio_positions WHERE account_name = 'eToro'", [], |r| r.get(0)).unwrap();
    assert_eq!(etoro, 1);
}

// FIN-020: OKX holdings are the sum of the trading, funding and earn accounts, valued in euros where possible.
#[tokio::test]
async fn okx_adds_up_all_accounts() {
    use axum::{extract::{OriginalUri, State}, http::{HeaderMap, StatusCode}, response::IntoResponse, routing::get, Json, Router};
    use base64::Engine;
    use hmac::{Hmac, Mac};
    use serde_json::json;
    use std::sync::{Arc, Mutex};

    // Which path currently fails, and how.
    let broken: Arc<Mutex<Option<(&'static str, u16, &'static str)>>> = Arc::default();
    let fake = Router::new()
        .route(
            "/api/v5/*path",
            get(|State(broken): State<Arc<Mutex<Option<(&'static str, u16, &'static str)>>>>, OriginalUri(uri): OriginalUri, headers: HeaderMap| async move {
                let path = uri.path_and_query().unwrap().as_str().to_string();
                let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                if !path.contains("/market/") {
                    let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"secret").unwrap();
                    mac.update(format!("{}GET{path}", h("OK-ACCESS-TIMESTAMP")).as_bytes());
                    let sign = base64::engine::general_purpose::STANDARD.encode(mac.finalize().into_bytes());
                    if h("OK-ACCESS-KEY") != "key" || h("OK-ACCESS-SIGN") != sign {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "code": "50113", "msg": "Invalid signature" }))).into_response();
                    }
                    if h("OK-ACCESS-PASSPHRASE") != "pass" {
                        return (StatusCode::UNAUTHORIZED, Json(json!({ "code": "50105", "msg": "incorrect" }))).into_response();
                    }
                }
                if let Some((p, status, code)) = *broken.lock().unwrap() {
                    if path.contains(p) {
                        return (StatusCode::from_u16(status).unwrap(), Json(json!({ "code": code, "msg": "", "data": [] }))).into_response();
                    }
                }
                let data = match path.as_str() {
                    "/api/v5/account/balance" => json!([{ "details": [{ "ccy": "BTC", "eq": "0.1" }, { "ccy": "EUR", "eq": "50" }, { "ccy": "SHIB", "eq": "1" }] }]),
                    "/api/v5/asset/balances" => json!([{ "ccy": "BTC", "bal": "0.2" }, { "ccy": "NEW", "bal": "10" }]),
                    "/api/v5/finance/savings/balance" => json!([{ "ccy": "BTC", "amt": "0.3" }]),
                    "/api/v5/finance/staking-defi/orders-active" => json!([{ "investData": [{ "ccy": "DOT", "amt": "2" }] }]),
                    "/api/v5/market/index-tickers?quoteCcy=EUR" => json!([{ "instId": "BTC-EUR", "idxPx": "50000" }, { "instId": "DOT-EUR", "idxPx": "4" }, { "instId": "SHIB-EUR", "idxPx": "0.00001" }]),
                    "/api/v5/market/index-tickers?quoteCcy=USD" => json!([{ "instId": "BTC-USD", "idxPx": "60000" }, { "instId": "NEW-USD", "idxPx": "2" }]),
                    _ => return StatusCode::NOT_FOUND.into_response(),
                };
                Json(json!({ "code": "0", "msg": "", "data": data })).into_response()
            }),
        )
        .with_state(broken.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    std::env::set_var("OKX_API_URL", format!("http://{}", listener.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("okx.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    conn.execute("INSERT INTO fx_rates(rate_date, from_currency, to_currency, rate, source) VALUES ('2026-12-30', 'USD', 'EUR', 0.5, 'test')", []).unwrap();
    let app = test_app(&db_path);

    let keys = |pass: &str| json!({ "public_key": "key", "secret_key": "secret", "passphrase": pass, "auto_sync": true });
    let (s, v) = send(&app, "PUT", "/api/credentials/okx", keys("wrong")).await;
    assert!(s == 400 && v.to_string().contains("passphrase"), "{v}");
    let (s, v) = send(&app, "PUT", "/api/credentials/okx", json!({ "public_key": "key", "secret_key": "secret" })).await;
    assert!(s == 400 && v.to_string().contains("passphrase is required"), "{v}");
    let (s, v) = send(&app, "PUT", "/api/credentials/okx", keys("pass")).await;
    assert_eq!((s, v["sync"]["position_count"].as_i64()), (200, Some(3)), "{v}");
    assert_eq!(v["sync"]["cash"], json!([{ "currency": "EUR", "amount": 50.0 }]), "{v}");
    let stored: String = conn.query_row("SELECT private_key_pem FROM integration_credentials WHERE provider = 'okx'", [], |r| r.get(0)).unwrap();
    assert!(stored.starts_with("enc:"), "the passphrase is stored encrypted");

    let rows = || -> Vec<(String, String, f64, f64, String)> {
        conn.prepare("SELECT symbol, asset_class, ROUND(quantity, 6), current_price, currency FROM portfolio_positions WHERE account_name = 'OKX' ORDER BY symbol")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let row = |s: &str, q: f64, p: f64, c: &str| (s.to_string(), "Crypto".to_string(), q, p, c.to_string());
    // Euros are cash (FIN-025), not a holding, and dust under one cent is left out.
    let expected = vec![row("BTC", 0.6, 50000.0, "EUR"), row("DOT", 2.0, 4.0, "EUR"), row("NEW", 10.0, 2.0, "USD")];
    assert_eq!(rows(), expected);

    // The cost is unknown, so there is no made-up profit.
    let w = finance_os_server::wealth::wealth_dashboard(&conn).unwrap();
    assert_eq!((w.investment_total.round(), w.unrealized_pnl.round()), (30018.0, 0.0));

    // Any temporary failure keeps the holdings, also in the earn accounts.
    for path in ["/account/balance", "/asset/balances", "/savings/", "/staking-defi/"] {
        *broken.lock().unwrap() = Some((path, 429, "50011"));
        assert_eq!(send(&app, "POST", "/api/integrations/okx/sync", json!(null)).await.0, 400, "{path}");
        assert_eq!(rows(), expected);
    }
    // An account without the earn product still works.
    *broken.lock().unwrap() = Some(("/staking-defi/", 200, "50120"));
    assert_eq!(send(&app, "POST", "/api/integrations/okx/sync", json!(null)).await.0, 200);
    assert_eq!(rows().len(), 2);

    // The Crypto class is only added on the first sync, so deleting it is respected.
    conn.execute("DELETE FROM asset_classes WHERE name = 'Crypto'", []).unwrap();
    *broken.lock().unwrap() = None;
    assert_eq!(send(&app, "POST", "/api/integrations/okx/sync", json!(null)).await.0, 200);
    let n: i64 = conn.query_row("SELECT COUNT(*) FROM asset_classes WHERE name = 'Crypto'", [], |r| r.get(0)).unwrap();
    assert_eq!(n, 0);
}

// FIN-021
#[tokio::test]
async fn bitvavo_balances_become_euro_holdings() {
    use axum::{http::{HeaderMap, StatusCode}, response::IntoResponse, routing::get, Json, Router};
    use hmac::{Hmac, Mac};
    use serde_json::json;

    let fake = Router::new()
        .route(
            "/v2/balance",
            get(|headers: HeaderMap| async move {
                let h = |k: &str| headers.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string();
                let mut mac = Hmac::<sha2::Sha256>::new_from_slice(b"secret").unwrap();
                mac.update(format!("{}GET/v2/balance", h("Bitvavo-Access-Timestamp")).as_bytes());
                if h("Bitvavo-Access-Key") == "noview" {
                    return (StatusCode::FORBIDDEN, Json(json!({ "errorCode": 311, "error": "" }))).into_response();
                }
                if h("Bitvavo-Access-Key") == "busy" {
                    return (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "errorCode": 105, "error": "" }))).into_response();
                }
                if h("Bitvavo-Access-Signature") != hex::encode(mac.finalize().into_bytes()) {
                    return (StatusCode::FORBIDDEN, Json(json!({ "errorCode": 309, "error": "" }))).into_response();
                }
                Json(json!([
                    { "symbol": "EUR", "available": "100", "inOrder": "0" },
                    { "symbol": "BTC", "available": "0.1", "inOrder": "0.2" },
                    { "symbol": "ODD", "available": "3", "inOrder": "0" }
                ]))
                .into_response()
            }),
        )
        .route("/v2/ticker/price", get(|| async { Json(json!([{ "market": "BTC-EUR", "price": "50000" }, { "market": "BTC-USDC", "price": "1" }, { "market": "NOPRICE-EUR" }])) }));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    std::env::set_var("BITVAVO_API_URL", format!("http://{}", listener.local_addr().unwrap()));
    tokio::spawn(async move { axum::serve(listener, fake).await.unwrap() });

    let dir = tempdir().unwrap();
    let db_path = dir.path().join("bitvavo.sqlite");
    db::initialize(&db_path).unwrap();
    let app = test_app(&db_path);
    let keys = |key: &str, secret: &str| json!({ "public_key": key, "secret_key": secret });
    for (key, secret, msg) in [("key", "wrong", "rejected the keys"), ("noview", "secret", "View access"), ("busy", "secret", "too many requests")] {
        let (s, v) = send(&app, "PUT", "/api/credentials/bitvavo", keys(key, secret)).await;
        assert!(s == 400 && v.to_string().contains(msg), "{v}");
    }
    let (s, v) = send(&app, "PUT", "/api/credentials/bitvavo", keys("key", "secret")).await;
    assert_eq!((s, v["sync"]["position_count"].as_i64()), (200, Some(2)), "{v}");
    assert_eq!(v["sync"]["cash"], json!([{ "currency": "EUR", "amount": 100.0 }]), "{v}");
    let conn = db::open_connection(&db_path).unwrap();
    let rows: Vec<(String, String, f64, f64)> = conn
        .prepare("SELECT symbol, asset_class, ROUND(quantity, 6), current_price FROM portfolio_positions WHERE account_name = 'Bitvavo' AND currency = 'EUR' ORDER BY symbol")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    // A coin without a euro market stays visible with price 0.
    assert_eq!(rows, [("BTC".into(), "Crypto".into(), 0.3, 50000.0), ("ODD".into(), "Crypto".into(), 3.0, 0.0)]);
}

// FIN-022: holdings files of brokers without an API.
#[tokio::test]
async fn degiro_and_bux_files_replace_holdings() {
    use serde_json::json;
    let dir = tempdir().unwrap();
    let db_path = dir.path().join("holdings.sqlite");
    db::initialize(&db_path).unwrap();
    let conn = db::open_connection(&db_path).unwrap();
    for (cur, rate) in [("USD", 0.5), ("GBP", 1.2)] {
        conn.execute("INSERT INTO fx_rates(rate_date, from_currency, to_currency, rate, source) VALUES ('2026-12-30', ?1, 'EUR', ?2, 'test')", rusqlite::params![cur, rate]).unwrap();
    }
    let app = test_app(&db_path);
    let rows = |account: &str| -> Vec<(String, f64, f64, f64, String)> {
        conn.prepare("SELECT symbol, ROUND(quantity, 6), ROUND(avg_cost, 4), ROUND(current_price, 4), currency FROM portfolio_positions WHERE account_name = ?1 ORDER BY symbol")
            .unwrap()
            .query_map([account], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };

    // Decimal commas, a cash row, a share in pence and a bond priced in percent.
    let degiro = "Product,Symbol/ISIN,Amount,Closing,Local value,,Value in EUR\n\
        CASH & CASH FUND & FTX CASH (EUR),,,,EUR,\"500,00\",\"500,00\"\n\
        APPLE INC,US0378331005,10,\"195,00\",USD,\"1950,00\",\"975,00\"\n\
        UK SHARE,GB0000000001,100,\"250,00\",GBX,\"25.000,00\",\"300,00\"\n\
        BOND,NL0000000002,1000,\"98,50\",EUR,\"985,00\",\"985,00\"\n";
    let (s, v) = send(&app, "POST", "/api/imports/holdings", json!({ "content": degiro })).await;
    assert_eq!((s, v["broker"].as_str(), v["positions"].as_array().map(Vec::len), v["committed"].as_bool()), (200, Some("DEGIRO"), Some(3), Some(false)), "{v}");
    assert!(rows("DEGIRO").is_empty(), "a preview writes nothing");
    // FIN-025
    assert_eq!(v["cash"], json!([{ "currency": "EUR", "amount": 500.0 }]), "{v}");
    let cash = || -> Vec<(String, f64)> {
        let w = finance_os_server::wealth::wealth_dashboard(&conn).unwrap();
        w.cash_accounts.into_iter().filter(|c| c.is_broker).map(|c| (c.account_name, c.balance)).collect()
    };
    assert!(cash().is_empty(), "a preview writes nothing");
    let expected = vec![
        ("GB0000000001".to_string(), 100.0, 0.0, 2.5, "GBP".to_string()),
        ("NL0000000002".to_string(), 1000.0, 0.0, 0.985, "EUR".to_string()),
        ("US0378331005".to_string(), 10.0, 0.0, 195.0, "USD".to_string()),
    ];
    for _ in 0..2 {
        let (s, v) = send(&app, "POST", "/api/imports/holdings", json!({ "content": degiro, "commit": true })).await;
        assert_eq!((s, v["committed"].as_bool()), (200, Some(true)), "{v}");
        assert_eq!(rows("DEGIRO"), expected, "importing again replaces");
        assert_eq!(cash(), [("DEGIRO · EUR".to_string(), 500.0)]);
    }

    let head = "Transaction Time (CET),Transaction Category,Transaction Type,Transfer Type,Transaction Amount,Transaction Currency,Cash Balance Amount,Asset Id,Asset Name,Asset Quantity,Asset Price,Asset Currency\n";
    let bux = |lines: &str| format!("{head}{lines}");
    // Newest first, with a sale, a 4-for-1 split, a closed position and rows without shares.
    let good = bux("\
        2026-03-02 10:00:00,corporate_actions,General Corporate Action,ASSET_DEPOSIT,1000,USD,,US0378331005,Apple,8,125,USD\n\
        2026-03-02 09:59:00,corporate_actions,General Corporate Action,ASSET_REDEEM,-1000,USD,,US0378331005,Apple,2,500,USD\n\
        2026-02-01 10:00:00,dividends,Cash Dividend,,3,EUR,12.5,NL0011821202,ING,,,\n\
        2026-01-05 10:00:00,trades,Sell Trade,,40,EUR,10,NL0011821202,ING,2,20,EUR\n\
        2026-01-04 10:00:00,trades,Buy Trade,CASH_DEBIT,-5,EUR,10,IE0000000001,Gone,1,5,EUR\n\
        2026-01-04 11:00:00,trades,Sell Trade,CASH_CREDIT,5,EUR,10,IE0000000001,Gone,1,5,EUR\n\
        2026-01-03 10:00:00,trades,Buy Trade,,-800,EUR,10,US0378331005,Apple,2,400,USD\n\
        2026-01-02 10:00:00,trades,Buy Trade,,-20,EUR,10,NL0011821202,ING,2,14,EUR\n\
        2026-01-01 10:00:00,trades,Buy Trade,,-20,EUR,10,NL0011821202,ING,2,10,EUR\n");
    let (s, v) = send(&app, "POST", "/api/imports/holdings", json!({ "content": good, "commit": true })).await;
    assert_eq!((s, v["broker"].as_str()), (200, Some("BUX")), "{v}");
    let held = vec![("NL0011821202".to_string(), 2.0, 12.0, 20.0, "EUR".to_string()), ("US0378331005".to_string(), 8.0, 100.0, 125.0, "USD".to_string())];
    assert_eq!(rows("BUX"), held);
    assert_eq!(rows("DEGIRO"), expected, "other brokers are left alone");
    // The balance after the last transaction that shows one.
    let both = [("BUX · EUR".to_string(), 12.5), ("DEGIRO · EUR".to_string(), 500.0)];
    assert_eq!(cash(), both);

    // Anything that cannot be read with certainty is refused and changes nothing.
    let t = "2026-01-01 10:00:00";
    for (content, msg) in [
        (bux(&format!("{t},trades,Sell Trade,,5,EUR,1,NL1,ING,1,5,EUR\n")), "complete"),
        (bux(&format!("{t},trades,Swap Trade,,5,EUR,1,NL1,ING,1,5,EUR\n")), "Swap Trade"),
        (bux(&format!("{t},trades,Buy Trade,,5,EUR,1,NL1,ING,abc,5,EUR\n")), "row 1"),
        ("Product,Symbol/ISIN,Amount,Closing,Local value,,Value in EUR\nX,US1,10,\"1,234\",EUR,\"12,340.00\",1\n".into(), "row 1"),
        ("Product,Symbol/ISIN,Amount,Closing,Local value,,Value in EUR\nCASH,,,,EUR,abc,1\n".into(), "row 1"),
        ("Date,Time,Product,ISIN,Reference exchange,Venue,Quantity,Price\n".into(), "Portfolio.csv"),
        ("date,amount\n2026-01-01,5\n".into(), "not a DEGIRO or BUX"),
        (bux(""), "no holdings"),
    ] {
        let (s, v) = send(&app, "POST", "/api/imports/holdings", json!({ "content": content, "commit": true })).await;
        assert!(s == 400 && v.to_string().contains(msg), "{msg}: {v}");
    }
    assert_eq!((rows("BUX"), rows("DEGIRO")), (held, expected));
    assert_eq!(cash(), both);

    // Everything sold: only cash is left, and the holdings go.
    let sold = "Product,Symbol/ISIN,Amount,Closing,Local value,,Value in EUR\nCASH,,,,EUR,\"700,00\",\"700,00\"\n";
    let (s, v) = send(&app, "POST", "/api/imports/holdings", json!({ "content": sold, "commit": true })).await;
    assert_eq!(s, 200, "{v}");
    assert!(rows("DEGIRO").is_empty());
    assert_eq!(cash()[1].1, 700.0);
}
