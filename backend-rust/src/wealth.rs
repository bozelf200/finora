use crate::error::{AppError, AppResult};
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Position {
    pub id: i64,
    pub symbol: String,
    pub name: String,
    pub asset_class: String,
    pub account_name: String,
    pub quantity: f64,
    pub avg_cost: f64,
    pub current_price: f64,
    pub currency: String,
    pub market_value_orig: f64,
    pub value_base: f64,
    pub cost_base: f64,
    pub unrealized_pnl_base: f64,
    pub unrealized_pnl_pct: f64,
    pub weight_pct: f64,
    pub fx_rate_used: f64,
    pub fx_missing: bool,
    pub source: String,
    pub source_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Liability {
    pub id: i64,
    pub name: String,
    pub liability_type: String,
    pub balance: f64,
    pub balance_base: f64,
    pub apr: f64,
    pub monthly_payment: f64,
    pub currency: String,
    pub source: String,
    pub source_label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetClassRow {
    pub name: String,
    pub color: String,
    pub sort_order: i64,
    pub is_system: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AllocationDrift {
    pub asset_class: String,
    pub color: String,
    pub is_system: bool,
    pub actual_value: f64,
    pub actual_pct: f64,
    pub target_pct: f64,
    pub drift_pct: f64,
    pub rebalance_amount: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StackedPoint {
    pub snapshot_date: String,
    pub cash_total: f64,
    pub etf_total: f64,
    pub stock_total: f64,
    pub crypto_total: f64,
    pub other_total: f64,
    pub liability_total: f64,
    pub net_worth: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CashAccountRow {
    pub id: i64,
    pub account_name: String,
    pub snapshot_date: String,
    pub balance: f64,
    pub balance_base: f64,
    pub currency: String,
    pub provider: String,
    /// Uninvested money at a broker, as opposed to money at a bank or in a wallet.
    pub is_broker: bool,
    pub source: String,
    pub source_label: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct FxRateRow {
    pub rate_date: String,
    pub from_currency: String,
    pub to_currency: String,
    pub rate: f64,
    pub source: String,
}

#[derive(Debug, Serialize)]
pub struct WealthDashboard {
    pub base_currency: String,
    pub gross_assets: f64,
    /// Includes `broker_cash_total`.
    pub cash_total: f64,
    pub broker_cash_total: f64,
    pub investment_total: f64,
    pub etf_total: f64,
    pub stock_total: f64,
    pub crypto_total: f64,
    pub other_total: f64,
    pub liability_total: f64,
    pub net_worth: f64,
    pub unrealized_pnl: f64,
    pub unrealized_pnl_pct: f64,
    pub cash_accounts: Vec<CashAccountRow>,
    pub positions: Vec<Position>,
    pub liabilities: Vec<Liability>,
    pub asset_classes: Vec<AssetClassRow>,
    pub allocation_drift: Vec<AllocationDrift>,
    pub target_sum: f64,
    pub history: Vec<StackedPoint>,
    pub fx_rates: Vec<FxRateRow>,
    pub missing_fx_currencies: Vec<String>,
    pub external_asset_count: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct InvestmentEventRow {
    pub id: i64,
    pub event_date: String,
    pub broker: String,
    pub event_type: String,
    pub symbol: String,
    pub quantity: f64,
    pub unit_price: f64,
    pub fee: f64,
    pub withholding_tax: f64,
    pub currency: String,
    pub fx_rate_to_base: f64,
    pub notes: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct RealizedSale {
    pub sale_date: String,
    pub broker: String,
    pub symbol: String,
    pub quantity: f64,
    pub proceeds_base: f64,
    pub cost_basis_base: f64,
    pub fees_base: f64,
    pub gain_loss_base: f64,
}

#[derive(Debug, Serialize)]
pub struct YearlyTaxSummary {
    pub year: i32,
    pub base_currency: String,
    pub method: String,
    pub realized_gain_loss: f64,
    pub gross_dividends: f64,
    pub withholding_tax: f64,
    pub total_fees: f64,
    pub year_end_net_worth: f64,
    pub year_end_gross_assets: f64,
    pub year_end_liabilities: f64,
    pub realized_sales: Vec<RealizedSale>,
    pub events: Vec<InvestmentEventRow>,
    pub disclaimer: String,
}

pub fn base_currency(conn: &Connection) -> String {
    conn.query_row("SELECT base_currency FROM user_settings WHERE id = 1", [], |r| r.get(0))
        .unwrap_or_else(|_| "EUR".into())
}

/// Looks up the latest FX rate (`from -> to`), returning `(rate, found_real_rate)`.
/// When no conversion row exists and `from != to`, returns `(1.0, false)` so callers can warn.
pub fn lookup_fx_rate(conn: &Connection, from: &str, to: &str) -> (f64, bool) {
    let f = from.trim().to_uppercase();
    let t = to.trim().to_uppercase();
    if f == t || f.is_empty() || t.is_empty() {
        return (1.0, true);
    }
    if let Ok(rate) = conn.query_row(
        "SELECT rate FROM fx_rates WHERE from_currency = ?1 AND to_currency = ?2 ORDER BY rate_date DESC LIMIT 1",
        params![f, t],
        |r| r.get::<_, f64>(0),
    ) {
        if rate > 0.0 {
            return (rate, true);
        }
    }
    if let Ok(inv) = conn.query_row(
        "SELECT rate FROM fx_rates WHERE from_currency = ?1 AND to_currency = ?2 ORDER BY rate_date DESC LIMIT 1",
        params![t, f],
        |r| r.get::<_, f64>(0),
    ) {
        if inv > 0.0 {
            return (1.0 / inv, true);
        }
    }
    // Cross via EUR
    if f != "EUR" && t != "EUR" {
        let (a, ok_a) = lookup_fx_rate(conn, &f, "EUR");
        let (b, ok_b) = lookup_fx_rate(conn, "EUR", &t);
        if ok_a && ok_b {
            return (a * b, true);
        }
    }
    (1.0, false)
}

pub fn latest_fx_rate(conn: &Connection, from: &str, to: &str) -> f64 {
    lookup_fx_rate(conn, from, to).0
}

pub fn wealth_dashboard(conn: &Connection) -> AppResult<WealthDashboard> {
    let base = base_currency(conn);
    let mut missing_fx_set = std::collections::BTreeSet::new();

    // Cash accounts (latest snapshot per stable account_id — prevents duplicates after account rename)
    let mut stmt = conn.prepare(
        "SELECT c.id, COALESCE(NULLIF(trim(a.name), ''), c.account_name), c.snapshot_date, c.balance, c.currency, c.provider,
                COALESCE(a.account_type = 'broker_cash', 0)
         FROM cash_balance_snapshots c
         LEFT JOIN accounts a ON a.id = c.account_id
         WHERE c.id IN (SELECT MAX(id) FROM cash_balance_snapshots GROUP BY account_id)
         ORDER BY COALESCE(NULLIF(trim(a.name), ''), c.account_name)",
    )?;
    let mut cash_accounts: Vec<CashAccountRow> = stmt
        .query_map([], |r| {
            let bal: f64 = r.get(3)?;
            let cur: String = r.get(4)?;
            let (fx, ok) = lookup_fx_rate(conn, &cur, &base);
            if !ok {
                missing_fx_set.insert(cur.trim().to_uppercase());
            }
            Ok(CashAccountRow {
                id: r.get(0)?,
                account_name: r.get(1)?,
                snapshot_date: r.get(2)?,
                balance: bal,
                balance_base: bal * fx,
                currency: cur,
                provider: r.get(5)?,
                is_broker: r.get(6)?,
                source: "local".into(),
                source_label: String::new(),
            })
        })?
        .collect::<Result<_, _>>()?;

    // Positions
    let mut pstmt = conn.prepare(
        "SELECT id, symbol, name, asset_class, account_name, quantity, avg_cost, current_price, currency
         FROM portfolio_positions ORDER BY symbol",
    )?;
    let mut positions: Vec<Position> = pstmt
        .query_map([], |r| {
            let qty: f64 = r.get(5)?;
            let avg: f64 = r.get(6)?;
            let price: f64 = r.get(7)?;
            let cur: String = r.get(8)?;
            let (fx, ok) = lookup_fx_rate(conn, &cur, &base);
            if !ok {
                missing_fx_set.insert(cur.trim().to_uppercase());
            }
            let mkt = qty * price;
            let value_base = mkt * fx;
            // Unknown cost (0) means no profit or loss, as for external positions below.
            let cost_base = if avg > 0.0 { qty * avg * fx } else { value_base };
            let pnl = value_base - cost_base;
            let pnl_pct = if cost_base > 0.0 { (pnl / cost_base) * 100.0 } else { 0.0 };
            Ok(Position {
                id: r.get(0)?,
                symbol: r.get(1)?,
                name: r.get(2)?,
                asset_class: r.get(3)?,
                account_name: r.get(4)?,
                quantity: qty,
                avg_cost: avg,
                current_price: price,
                currency: cur,
                market_value_orig: mkt,
                value_base,
                cost_base,
                unrealized_pnl_base: pnl,
                unrealized_pnl_pct: pnl_pct,
                weight_pct: 0.0,
                fx_rate_used: fx,
                fx_missing: !ok,
                source: "local".into(),
                source_label: String::new(),
            })
        })?
        .collect::<Result<_, _>>()?;

    // Liabilities
    let mut lstmt = conn.prepare(
        "SELECT id, name, liability_type, balance, apr, monthly_payment, currency FROM liabilities ORDER BY balance DESC",
    )?;
    let mut liabilities: Vec<Liability> = lstmt
        .query_map([], |r| {
            let bal: f64 = r.get(3)?;
            let cur: String = r.get(6)?;
            Ok(Liability {
                id: r.get(0)?,
                name: r.get(1)?,
                liability_type: r.get(2)?,
                balance: bal,
                balance_base: bal * latest_fx_rate(conn, &cur, &base),
                apr: r.get(4)?,
                monthly_payment: r.get(5)?,
                currency: cur,
                source: "local".into(),
                source_label: String::new(),
            })
        })?
        .collect::<Result<_, _>>()?;

    // Fold isolated `external_assets` rows (imported via MCP) into the wealth totals while keeping them clearly tagged.
    let mut external_asset_count = 0usize;
    if let Ok(mut estmt) = conn.prepare(
        "SELECT id, source_label, kind, asset_class, account_name, symbol, name, quantity, avg_cost, current_price, value, currency, as_of_date
         FROM external_assets ORDER BY source_label, kind, name",
    ) {
        let ext_rows = estmt.query_map([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, f64>(7)?,
                r.get::<_, f64>(8)?,
                r.get::<_, f64>(9)?,
                r.get::<_, f64>(10)?,
                r.get::<_, String>(11)?,
                r.get::<_, String>(12)?,
            ))
        })?;
        for item in ext_rows {
            let (id, label, kind, asset_class, acct, symbol, name, qty, avg, price, val, cur, as_of) = item?;
            external_asset_count += 1;
            let (fx, ok) = lookup_fx_rate(conn, &cur, &base);
            if !ok {
                missing_fx_set.insert(cur.trim().to_uppercase());
            }
            let acct_disp = if acct.is_empty() { label.clone() } else { acct };
            match kind.as_str() {
                "cash" => {
                    let bal = if val != 0.0 { val } else { qty * price };
                    cash_accounts.push(CashAccountRow {
                        id: -id,
                        account_name: if name.is_empty() { acct_disp.clone() } else { name },
                        snapshot_date: if as_of.is_empty() {
                            chrono::Utc::now().format("%Y-%m-%d").to_string()
                        } else {
                            as_of
                        },
                        balance: bal,
                        balance_base: bal * fx,
                        currency: cur,
                        provider: "external".into(),
                        is_broker: false,
                        source: "external".into(),
                        source_label: label,
                    });
                }
                "liability" => {
                    let bal = if val != 0.0 { val.abs() } else { (qty * price).abs() };
                    liabilities.push(Liability {
                        id: -id,
                        name,
                        liability_type: if asset_class.is_empty() { "External".into() } else { asset_class },
                        balance: bal,
                        balance_base: bal * fx,
                        apr: 0.0,
                        monthly_payment: 0.0,
                        currency: cur,
                        source: "external".into(),
                        source_label: label,
                    });
                }
                _ => {
                    let mkt = if price > 0.0 && qty > 0.0 { qty * price } else { val };
                    let value_base = mkt * fx;
                    let cost_base = if avg > 0.0 { qty * avg * fx } else { value_base };
                    let pnl = value_base - cost_base;
                    let pnl_pct = if cost_base > 0.0 { (pnl / cost_base) * 100.0 } else { 0.0 };
                    positions.push(Position {
                        id: -id,
                        symbol: if symbol.is_empty() { "EXT".into() } else { symbol },
                        name,
                        asset_class: if asset_class.is_empty() { "Other".into() } else { asset_class },
                        account_name: acct_disp,
                        quantity: qty,
                        avg_cost: avg,
                        current_price: if price > 0.0 { price } else { mkt },
                        currency: cur,
                        market_value_orig: mkt,
                        value_base,
                        cost_base,
                        unrealized_pnl_base: pnl,
                        unrealized_pnl_pct: pnl_pct,
                        weight_pct: 0.0,
                        fx_rate_used: fx,
                        fx_missing: !ok,
                        source: "external".into(),
                        source_label: label,
                    });
                }
            }
        }
    }

    // Recompute totals including external_assets rows
    let cash_total: f64 = cash_accounts.iter().map(|c| c.balance_base).sum();
    let broker_cash_total: f64 = cash_accounts.iter().filter(|c| c.is_broker).map(|c| c.balance_base).sum();
    let etf_total: f64 = positions.iter().filter(|p| p.asset_class == "ETF").map(|p| p.value_base).sum();
    let stock_total: f64 = positions.iter().filter(|p| p.asset_class == "Stock").map(|p| p.value_base).sum();
    let crypto_total: f64 = positions.iter().filter(|p| p.asset_class == "Crypto").map(|p| p.value_base).sum();
    let other_total: f64 = positions
        .iter()
        .filter(|p| !matches!(p.asset_class.as_str(), "ETF" | "Stock" | "Crypto"))
        .map(|p| p.value_base)
        .sum();
    let investment_total = etf_total + stock_total + crypto_total + other_total;
    let total_cost: f64 = positions.iter().map(|p| p.cost_base).sum();
    let unrealized_pnl = investment_total - total_cost;
    let unrealized_pnl_pct = if total_cost > 0.0 { (unrealized_pnl / total_cost) * 100.0 } else { 0.0 };
    let liability_total: f64 = liabilities.iter().map(|l| l.balance_base).sum();

    let gross_assets = cash_total + investment_total;
    let net_worth = gross_assets - liability_total;
    if gross_assets > 0.0 {
        for p in &mut positions {
            p.weight_pct = (p.value_base / gross_assets) * 100.0;
        }
    }

    // Asset classes (defaults: Cash, Stock + any user-defined classes)
    let mut asset_classes: Vec<AssetClassRow> = Vec::new();
    if let Ok(mut acstmt) = conn.prepare(
        "SELECT name, color, sort_order, is_system FROM asset_classes ORDER BY sort_order ASC, name ASC",
    ) {
        if let Ok(iter) = acstmt.query_map([], |r| {
            Ok(AssetClassRow {
                name: r.get(0)?,
                color: r.get(1)?,
                sort_order: r.get(2)?,
                is_system: r.get::<_, i64>(3)? != 0,
            })
        }) {
            for item in iter.flatten() {
                asset_classes.push(item);
            }
        }
    }
    if asset_classes.is_empty() {
        asset_classes.push(AssetClassRow { name: "Cash".into(), color: "#132b52".into(), sort_order: 10, is_system: true });
        asset_classes.push(AssetClassRow { name: "Stock".into(), color: "#2563eb".into(), sort_order: 20, is_system: true });
    }

    // Target allocation & rebalancing drift (dynamic over registered classes + any class actually held)
    let mut tstmt = conn.prepare("SELECT asset_class, target_pct FROM allocation_targets")?;
    let mut targets: HashMap<String, f64> = HashMap::new();
    for r in tstmt.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?)))? {
        let (k, v) = r?;
        targets.insert(k, v);
    }

    let fallback_colors = ["#0f766e", "#6d28d9", "#d97706", "#be123c", "#0284c7", "#475569"];
    let mut class_order: Vec<(String, String, bool)> = asset_classes
        .iter()
        .map(|c| (c.name.clone(), c.color.clone(), c.is_system))
        .collect();
    let mut seen_lower: std::collections::HashSet<String> = class_order.iter().map(|(n, _, _)| n.to_lowercase()).collect();
    let mut extra_idx = 0usize;
    for p in &positions {
        let low = p.asset_class.trim().to_lowercase();
        if !low.is_empty() && seen_lower.insert(low) {
            let col = fallback_colors[extra_idx % fallback_colors.len()].to_string();
            extra_idx += 1;
            class_order.push((p.asset_class.trim().to_string(), col, false));
        }
    }

    let allocation_drift: Vec<AllocationDrift> = class_order
        .into_iter()
        .map(|(cls, color, is_system)| {
            let actual = if cls.eq_ignore_ascii_case("cash") {
                cash_total
            } else {
                positions
                    .iter()
                    .filter(|p| p.asset_class.eq_ignore_ascii_case(&cls))
                    .map(|p| p.value_base)
                    .sum()
            };
            let target_pct = targets
                .iter()
                .find(|(k, _)| k.eq_ignore_ascii_case(&cls))
                .map(|(_, v)| *v)
                .unwrap_or(0.0);
            let actual_pct = if gross_assets > 0.0 { (actual / gross_assets) * 100.0 } else { 0.0 };
            let target_eur = (target_pct / 100.0) * gross_assets;
            AllocationDrift {
                asset_class: cls,
                color,
                is_system,
                actual_value: actual,
                actual_pct,
                target_pct,
                drift_pct: actual_pct - target_pct,
                rebalance_amount: target_eur - actual,
            }
        })
        .collect();
    let target_sum: f64 = allocation_drift.iter().map(|d| d.target_pct).sum();

    // Stacked history
    let mut hstmt = conn.prepare(
        "SELECT snapshot_date, cash_total, etf_total, stock_total, crypto_total, other_total, liability_total, net_worth
         FROM net_worth_history ORDER BY snapshot_date",
    )?;
    let mut history: Vec<StackedPoint> = hstmt
        .query_map([], |r| {
            Ok(StackedPoint {
                snapshot_date: r.get(0)?,
                cash_total: r.get(1)?,
                etf_total: r.get(2)?,
                stock_total: r.get(3)?,
                crypto_total: r.get(4)?,
                other_total: r.get(5)?,
                liability_total: r.get(6)?,
                net_worth: r.get(7)?,
            })
        })?
        .collect::<Result<_, _>>()?;
    if history.is_empty() && (gross_assets > 0.0 || liability_total > 0.0) {
        history.push(StackedPoint {
            snapshot_date: chrono::Utc::now().format("%Y-%m-%d").to_string(),
            cash_total,
            etf_total,
            stock_total,
            crypto_total,
            other_total,
            liability_total,
            net_worth,
        });
    }

    // FX rates
    let mut fstmt = conn.prepare(
        "SELECT rate_date, from_currency, to_currency, rate, source
         FROM fx_rates
         WHERE rowid IN (SELECT MAX(rowid) FROM fx_rates GROUP BY from_currency, to_currency)
         ORDER BY from_currency",
    )?;
    let fx_rates: Vec<FxRateRow> = fstmt
        .query_map([], |r| {
            Ok(FxRateRow {
                rate_date: r.get(0)?,
                from_currency: r.get(1)?,
                to_currency: r.get(2)?,
                rate: r.get(3)?,
                source: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    Ok(WealthDashboard {
        base_currency: base,
        gross_assets,
        cash_total,
        broker_cash_total,
        investment_total,
        etf_total,
        stock_total,
        crypto_total,
        other_total,
        liability_total,
        net_worth,
        unrealized_pnl,
        unrealized_pnl_pct,
        cash_accounts,
        positions,
        liabilities,
        asset_classes,
        allocation_drift,
        target_sum,
        history,
        fx_rates,
        missing_fx_currencies: missing_fx_set.into_iter().collect(),
        external_asset_count,
    })
}

/// Builds a stable per-position key across daily snapshots (distinguishing native vs external and accounts).
pub fn position_snapshot_key(p: &Position) -> String {
    let id_part = if !p.symbol.trim().is_empty() {
        p.symbol.trim().to_uppercase()
    } else {
        p.name.trim().to_lowercase()
    };
    format!("{}|{}|{}", p.source, p.account_name.trim().to_lowercase(), id_part)
}

/// Records today's per-position snapshot into `position_daily_snapshots` (100% local, Plan A).
pub fn record_position_daily_snapshots(conn: &Connection, snapshot_date: &str, d: &WealthDashboard) -> AppResult<usize> {
    let mut count = 0usize;
    for p in &d.positions {
        let key = position_snapshot_key(p);
        conn.execute(
            "INSERT OR REPLACE INTO position_daily_snapshots(
                snapshot_date, position_key, symbol, name, asset_class, account_name,
                source, source_label, quantity, avg_cost, current_price, currency,
                value_base, cost_base, base_currency
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
            params![
                snapshot_date,
                key,
                p.symbol,
                p.name,
                p.asset_class,
                p.account_name,
                p.source,
                p.source_label,
                p.quantity,
                p.avg_cost,
                p.current_price,
                p.currency,
                p.value_base,
                p.cost_base,
                d.base_currency,
            ],
        )?;
        count += 1;
    }
    Ok(count)
}

/// Returns daily per-position investment trends for the requested window (`1w|1m|3m|6m|ytd|1y|all`).
/// Always snapshots today's current positions first so Day 1 works immediately.
pub fn investments_trends(conn: &Connection, range: &str) -> AppResult<serde_json::Value> {
    let today = chrono::Utc::now().format("%Y-%m-%d").to_string();
    let dash = wealth_dashboard(conn)?;
    let _ = record_position_daily_snapshots(conn, &today, &dash);

    let today_nd = chrono::Utc::now().date_naive();
    let date_from = match range.to_lowercase().as_str() {
        "1w" | "7d" => (today_nd - chrono::Duration::days(6)).format("%Y-%m-%d").to_string(),
        "1m" | "30d" => (today_nd - chrono::Duration::days(29)).format("%Y-%m-%d").to_string(),
        "3m" | "90d" => (today_nd - chrono::Duration::days(89)).format("%Y-%m-%d").to_string(),
        "6m" => (today_nd - chrono::Duration::days(179)).format("%Y-%m-%d").to_string(),
        "ytd" => format!("{}-01-01", today_nd.format("%Y")),
        "1y" | "12m" => (today_nd - chrono::Duration::days(364)).format("%Y-%m-%d").to_string(),
        _ => "0000-01-01".to_string(),
    };

    let mut stmt = conn.prepare(
        "SELECT snapshot_date, position_key, symbol, name, asset_class, account_name,
                source, source_label, value_base, cost_base, currency, quantity, current_price
         FROM position_daily_snapshots
         WHERE snapshot_date >= ?1
         ORDER BY snapshot_date ASC, position_key ASC",
    )?;
    let rows: Vec<(String, String, String, String, String, String, String, String, f64, f64, String, f64, f64)> = stmt
        .query_map([&date_from], |r| {
            Ok((
                r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?,
                r.get(6)?, r.get(7)?, r.get(8)?, r.get(9)?, r.get(10)?, r.get(11)?, r.get(12)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;

    let mut dates_set = std::collections::BTreeSet::new();
    let mut series_meta: std::collections::BTreeMap<String, serde_json::Value> = std::collections::BTreeMap::new();
    let mut values_by_date: std::collections::BTreeMap<String, HashMap<String, f64>> = std::collections::BTreeMap::new();

    for (d, key, sym, name, cls, acct, src, src_lbl, val_base, cost_base, cur, qty, price) in rows {
        dates_set.insert(d.clone());
        values_by_date.entry(d).or_default().insert(key.clone(), val_base);
        let pnl = val_base - cost_base;
        let pnl_pct = if cost_base > 0.0001 { (pnl / cost_base) * 100.0 } else { 0.0 };
        series_meta.insert(
            key.clone(),
            serde_json::json!({
                "key": key,
                "symbol": sym,
                "name": name,
                "asset_class": cls,
                "account_name": acct,
                "source": src,
                "source_label": src_lbl,
                "currency": cur,
                "quantity": qty,
                "current_price": price,
                "latest_value": val_base,
                "cost_base": cost_base,
                "pnl_base": pnl,
                "pnl_pct": pnl_pct,
            }),
        );
    }

    let mut positions: Vec<serde_json::Value> = series_meta.into_values().collect();
    positions.sort_by(|a, b| {
        let av = a.get("latest_value").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let bv = b.get("latest_value").and_then(|v| v.as_f64()).unwrap_or(0.0);
        bv.partial_cmp(&av).unwrap_or(std::cmp::Ordering::Equal)
    });

    let dates: Vec<String> = dates_set.into_iter().collect();
    let points: Vec<serde_json::Value> = dates
        .iter()
        .map(|d| {
            let vals = values_by_date.get(d).cloned().unwrap_or_default();
            let total: f64 = vals.values().sum();
            serde_json::json!({
                "date": d,
                "total": total,
                "values": vals,
            })
        })
        .collect();

    let total_value: f64 = dash.positions.iter().map(|p| p.value_base).sum();
    let total_cost: f64 = dash.positions.iter().map(|p| p.cost_base).sum();
    let total_pnl = total_value - total_cost;
    let total_pnl_pct = if total_cost > 0.0001 { (total_pnl / total_cost) * 100.0 } else { 0.0 };

    let total_snapshot_days: i64 = conn
        .query_row("SELECT COUNT(DISTINCT snapshot_date) FROM position_daily_snapshots", [], |r| r.get(0))
        .unwrap_or(0);

    Ok(serde_json::json!({
        "base_currency": dash.base_currency,
        "range": range,
        "snapshot_days": total_snapshot_days,
        "summary": {
            "total_value": total_value,
            "total_cost": total_cost,
            "total_pnl": total_pnl,
            "total_pnl_pct": total_pnl_pct,
            "position_count": dash.positions.len(),
            "external_count": dash.positions.iter().filter(|p| p.source == "external").count(),
        },
        "dates": dates,
        "positions": positions,
        "points": points,
    }))
}

pub fn record_net_worth_snapshot(conn: &Connection, snapshot_date: &str) -> AppResult<StackedPoint> {
    let d = wealth_dashboard(conn)?;
    let _ = record_position_daily_snapshots(conn, snapshot_date, &d);
    conn.execute(
        "INSERT OR REPLACE INTO net_worth_history(snapshot_date, cash_total, etf_total, stock_total, crypto_total, other_total, liability_total, net_worth, currency)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        params![
            snapshot_date,
            d.cash_total,
            d.etf_total,
            d.stock_total,
            d.crypto_total,
            d.other_total,
            d.liability_total,
            d.net_worth,
            d.base_currency
        ],
    )?;
    Ok(StackedPoint {
        snapshot_date: snapshot_date.to_string(),
        cash_total: d.cash_total,
        etf_total: d.etf_total,
        stock_total: d.stock_total,
        crypto_total: d.crypto_total,
        other_total: d.other_total,
        liability_total: d.liability_total,
        net_worth: d.net_worth,
    })
}

/// Computes a FIFO yearly tax summary from `investment_events` for a given tax year.
pub fn compute_yearly_tax_summary(conn: &Connection, year: i32) -> AppResult<YearlyTaxSummary> {
    let base = base_currency(conn);
    let mut stmt = conn.prepare(
        "SELECT id, event_date, broker, event_type, symbol, quantity, unit_price, fee, withholding_tax, currency, fx_rate_to_base, notes
         FROM investment_events ORDER BY event_date ASC, id ASC",
    )?;
    let all_events: Vec<InvestmentEventRow> = stmt
        .query_map([], |r| {
            Ok(InvestmentEventRow {
                id: r.get(0)?,
                event_date: r.get(1)?,
                broker: r.get(2)?,
                event_type: r.get(3)?,
                symbol: r.get(4)?,
                quantity: r.get(5)?,
                unit_price: r.get(6)?,
                fee: r.get(7)?,
                withholding_tax: r.get(8)?,
                currency: r.get(9)?,
                fx_rate_to_base: r.get(10)?,
                notes: r.get(11)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let mut lots: HashMap<String, VecDeque<(f64, f64)>> = HashMap::new(); // symbol -> (qty, cost_per_unit_base)
    let mut realized_sales = Vec::new();
    let mut year_events = Vec::new();
    let mut gross_dividends = 0.0;
    let mut withholding_tax = 0.0;
    let mut total_fees = 0.0;
    let year_prefix = format!("{year}-");

    for ev in all_events {
        let fx = if ev.fx_rate_to_base > 0.0 {
            ev.fx_rate_to_base
        } else {
            latest_fx_rate(conn, &ev.currency, &base)
        };
        let in_year = ev.event_date.starts_with(&year_prefix);

        match ev.event_type.as_str() {
            "buy" => {
                let unit_cost_base = (ev.unit_price * fx)
                    + if ev.quantity > 0.0 { (ev.fee * fx) / ev.quantity } else { 0.0 };
                lots.entry(ev.symbol.clone()).or_default().push_back((ev.quantity, unit_cost_base));
                if in_year {
                    total_fees += ev.fee * fx;
                }
            }
            "sell" => {
                let mut remaining = ev.quantity;
                let mut cost_basis = 0.0;
                let queue = lots.entry(ev.symbol.clone()).or_default();
                while remaining > 1e-9 {
                    if let Some((lot_qty, lot_cost)) = queue.front_mut() {
                        let used = remaining.min(*lot_qty);
                        cost_basis += used * *lot_cost;
                        *lot_qty -= used;
                        remaining -= used;
                        if *lot_qty <= 1e-9 {
                            queue.pop_front();
                        }
                    } else {
                        break;
                    }
                }
                if in_year {
                    let proceeds = ev.quantity * ev.unit_price * fx;
                    let fees_base = ev.fee * fx;
                    total_fees += fees_base;
                    realized_sales.push(RealizedSale {
                        sale_date: ev.event_date.clone(),
                        broker: ev.broker.clone(),
                        symbol: ev.symbol.clone(),
                        quantity: ev.quantity,
                        proceeds_base: proceeds,
                        cost_basis_base: cost_basis,
                        fees_base,
                        gain_loss_base: proceeds - cost_basis - fees_base,
                    });
                }
            }
            "dividend" if in_year => {
                gross_dividends += (ev.quantity.max(1.0) * ev.unit_price) * fx;
                withholding_tax += ev.withholding_tax * fx;
            }
            "fee" if in_year => {
                total_fees += ev.fee.max(ev.unit_price) * fx;
            }
            _ => {}
        }
        if in_year {
            year_events.push(ev);
        }
    }

    let realized_gain_loss: f64 = realized_sales.iter().map(|s| s.gain_loss_base).sum();
    let wm = wealth_dashboard(conn)?;
    Ok(YearlyTaxSummary {
        year,
        base_currency: base,
        method: "FIFO (trade-date FX)".into(),
        realized_gain_loss,
        gross_dividends,
        withholding_tax,
        total_fees,
        year_end_net_worth: wm.net_worth,
        year_end_gross_assets: wm.gross_assets,
        year_end_liabilities: wm.liability_total,
        realized_sales,
        events: year_events,
        disclaimer: "Local reconciliation summary only — verify against your official broker tax statement before filing.".into(),
    })
}

/// Fetches daily EUR reference FX rates from ECB XML without holding a SQLite connection across `.await`.
pub async fn fetch_ecb_xml(ecb_url: &str) -> AppResult<String> {
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(12))
        .build()
        .map_err(|e| AppError::internal(format!("http client build failed: {e}")))?;
    client
        .get(ecb_url)
        .send()
        .await
        .map_err(|_| AppError::bad_request("Failed reaching ECB FX endpoint"))?
        .text()
        .await
        .map_err(|_| AppError::bad_request("Failed reading ECB FX response"))
}

pub fn store_ecb_xml(conn: &Connection, body: &str) -> AppResult<usize> {
    let date_re = regex::Regex::new(r#"time=['"](\d{4}-\d{2}-\d{2})['"]"#).ok();
    let rate_re = regex::Regex::new(r#"currency=['"]([A-Z]{3})['"]\s+rate=['"]([0-9.]+)['"]"#).ok();
    let rate_date = date_re
        .and_then(|re| re.captures(body))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .unwrap_or_else(|| chrono::Utc::now().format("%Y-%m-%d").to_string());

    let mut count = 0usize;
    if let Some(re) = rate_re {
        for cap in re.captures_iter(body) {
            let ccy = &cap[1];
            let eur_to_ccy: f64 = match cap[2].parse() {
                Ok(v) if v > 0.0 => v,
                _ => continue,
            };
            // Store foreign -> EUR so multiplying converts directly into EUR
            let ccy_to_eur = 1.0 / eur_to_ccy;
            conn.execute(
                "INSERT OR REPLACE INTO fx_rates(rate_date, from_currency, to_currency, rate, source) VALUES (?1, ?2, 'EUR', ?3, 'ecb')",
                params![rate_date, ccy, ccy_to_eur],
            )?;
            count += 1;
        }
    }
    Ok(count)
}
