use finance_os_server::{
    backups,
    config::AppConfig,
    crypto::{Keyring, ENC_PREFIX},
    db,
    rules::{is_statistically_recurring, match_category},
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
    let enc = kr.encrypt(secret, "ai_provider_settings:api_key:openai").unwrap();
    assert!(enc.starts_with(ENC_PREFIX));
    conn.execute(
        "UPDATE ai_provider_settings SET api_key = ?1 WHERE provider = 'openai'",
        params![enc],
    )
    .unwrap();

    // Ensure raw SQLite file never contains plaintext secret
    let raw: String = conn
        .query_row("SELECT api_key FROM ai_provider_settings WHERE provider = 'openai'", [], |r| r.get(0))
        .unwrap();
    assert!(!raw.contains(secret));
    assert!(raw.starts_with(ENC_PREFIX));

    // Encrypted backup export & verify
    let env = backups::export_encrypted_backup(&db_path, "StrongPassphrase!2026").unwrap();
    let (accts, _txs, _sha) = backups::verify_encrypted_backup(&env, "StrongPassphrase!2026").unwrap();
    assert_eq!(accts, 0);
    assert!(backups::verify_encrypted_backup(&env, "WrongPassphrase!").is_err());

    // Sanity check AppConfig compilation
    let _cfg = AppConfig::from_env();
}
