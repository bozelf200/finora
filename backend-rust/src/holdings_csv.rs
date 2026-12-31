//! Holdings files of brokers without an official API. Anything that cannot be read with
//! certainty is an error, because an import replaces the holdings already stored.
use crate::error::{AppError, AppResult};
use crate::integrations::{cash_balances, BrokerData, BrokerPosition};
use std::collections::{BTreeMap, HashMap};

/// Returns the provider id and its holdings and cash.
pub fn parse_holdings(content: &str) -> AppResult<(&'static str, BrokerData)> {
    if content.len() > 10 * 1024 * 1024 {
        return Err(AppError::bad_request("CSV exceeds 10 MB limit"));
    }
    let rows: Vec<Vec<String>> = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .trim(csv::Trim::All)
        .from_reader(content.trim_start_matches('\u{feff}').as_bytes())
        .records()
        .map(|r| r.map(|r| r.iter().map(str::to_string).collect()))
        .collect::<Result<_, _>>()
        .map_err(|_| AppError::bad_request("This CSV file cannot be read"))?;
    let head = rows.first().cloned().unwrap_or_default();
    let col = |i: usize| head.get(i).map(String::as_str).unwrap_or("");
    let (provider, positions, cash) = if col(0).starts_with("Transaction Time") && head.iter().any(|h| h == "Asset Quantity") {
        ("bux", parse_bux(&head, &rows[1..])?, bux_cash(&head, &rows[1..])?)
    } else if head.len() == 7 && col(1).ends_with("ISIN") && col(5).is_empty() {
        ("degiro", parse_degiro(&rows[1..])?, degiro_cash(&rows[1..])?)
    } else if head.iter().any(|h| h == "ISIN") {
        return Err(AppError::bad_request("For DEGIRO, export Portfolio.csv from the Portfolio page, not the transactions or account file"));
    } else {
        return Err(AppError::bad_request("This is not a DEGIRO or BUX file"));
    };
    if positions.is_empty() && cash.is_empty() {
        return Err(AppError::bad_request("There are no holdings in this file"));
    }
    // A file without any cash amount does not say that there is no cash.
    let cash = (!cash.is_empty()).then(|| cash_balances(cash));
    Ok((provider, BrokerData { positions, cash }))
}

fn bad_row(i: usize) -> AppError {
    AppError::bad_request(format!("The numbers in row {} cannot be read, so nothing was imported", i + 1))
}

/// Accepts 1.234,56 and 1,234.56: with both signs, the last one is the decimal sign.
fn number(raw: &str) -> Option<f64> {
    let decimal_comma = match (raw.rfind(','), raw.rfind('.')) {
        (Some(c), Some(d)) => c > d,
        (Some(_), None) => true,
        _ => false,
    };
    let plain = if decimal_comma { raw.replace('.', "").replace(',', ".") } else { raw.replace(',', "") };
    plain.parse::<f64>().ok().filter(|n| n.is_finite())
}

fn is_degiro_cash(row: &[String]) -> bool {
    [1, 2].iter().all(|i| row.get(*i).is_none_or(|c| c.is_empty()))
}

fn degiro_cash(rows: &[Vec<String>]) -> AppResult<Vec<(String, f64)>> {
    let read = |r: &Vec<String>| {
        let currency = r.get(4).filter(|c| c.len() == 3)?;
        Some((currency.clone(), number(r.get(5)?)?))
    };
    rows.iter().enumerate().filter(|(_, r)| is_degiro_cash(r)).map(|(i, r)| read(r).ok_or_else(|| bad_row(i))).collect()
}

/// DEGIRO translates the header and shifts it against the data, so columns are read by position:
/// product, ISIN, quantity, closing price, currency, local value, value in the account currency.
fn parse_degiro(rows: &[Vec<String>]) -> AppResult<Vec<BrokerPosition>> {
    let mut out = Vec::new();
    for (i, r) in rows.iter().enumerate() {
        let cell = |c: usize| r.get(c).map(String::as_str).unwrap_or("");
        if is_degiro_cash(r) {
            continue;
        }
        let (Some(quantity), Some(close), Some(value)) = (number(cell(2)), number(cell(3)), number(cell(5))) else {
            return Err(bad_row(i));
        };
        if quantity == 0.0 {
            continue;
        }
        // The file checks itself: quantity × price is the value, or 1/100 of it for bonds (percent)
        // and 100 times for options. Anything else means a number was misread.
        let product = quantity * close;
        let fits = [1.0, 0.01, 100.0].iter().any(|f| (product * f - value).abs() <= 0.02 * value.abs() + 0.01);
        if !fits || cell(4).len() != 3 || cell(1).is_empty() {
            return Err(bad_row(i));
        }
        let pence = cell(4) == "GBX";
        out.push(BrokerPosition {
            symbol: cell(1).to_string(),
            name: cell(0).to_string(),
            asset_class: String::new(),
            quantity,
            avg_cost: 0.0,
            current_price: value / quantity / if pence { 100.0 } else { 1.0 },
            currency: if pence { "GBP".into() } else { cell(4).to_string() },
        });
    }
    Ok(out)
}

#[derive(Default)]
struct Held {
    name: String,
    quantity: f64,
    /// Total paid; `None` when unknown.
    cost: Option<f64>,
    price: f64,
    currency: String,
}

/// Row numbers from old to new.
fn bux_order(rows: &[Vec<String>]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..rows.len()).collect();
    let time = |i: usize| rows[i].first().map(String::as_str).unwrap_or("");
    if rows.len() > 1 && time(0) > time(rows.len() - 1) {
        order.reverse(); // newest first; keeps rows with the same time in the right order
    }
    order.sort_by_key(|i| time(*i));
    order
}

/// Every BUX row that moves money shows the balance after it, so the last one is what is left.
fn bux_cash(head: &[String], rows: &[Vec<String>]) -> AppResult<Vec<(String, f64)>> {
    let col = |name: &str| head.iter().position(|h| h == name);
    let (Some(balance), Some(currency)) = (col("Cash Balance Amount"), col("Transaction Currency")) else {
        return Ok(Vec::new());
    };
    let mut last = BTreeMap::new();
    for i in bux_order(rows) {
        let cell = |c: usize| rows[i].get(c).map(String::as_str).unwrap_or("");
        if cell(balance).is_empty() {
            continue;
        }
        let amount = number(cell(balance)).filter(|_| cell(currency).len() == 3).ok_or_else(|| bad_row(i))?;
        last.insert(cell(currency).to_string(), amount);
    }
    Ok(last.into_iter().collect())
}

/// BUX only exports transactions, so holdings are bought minus sold and the price is the last one traded.
fn parse_bux(head: &[String], rows: &[Vec<String>]) -> AppResult<Vec<BrokerPosition>> {
    let mut columns = HashMap::new();
    for name in ["Transaction Type", "Transfer Type", "Transaction Category", "Asset Id", "Asset Name", "Asset Quantity", "Asset Price", "Asset Currency"] {
        let i = head.iter().position(|h| h == name).ok_or_else(|| AppError::bad_request("This is not a DEGIRO or BUX file"))?;
        columns.insert(name, i);
    }
    let time = |i: usize| rows[i].first().map(String::as_str).unwrap_or("");
    let mut held: BTreeMap<String, Held> = BTreeMap::new();
    // A split takes shares out and puts others back the same day: what was paid moves along.
    let mut moved: HashMap<String, (String, Option<f64>)> = HashMap::new();
    for i in bux_order(rows) {
        let cell = |name: &str| rows[i].get(columns[name]).map(String::as_str).unwrap_or("");
        let (kind, transfer) = (cell("Transaction Type"), cell("Transfer Type"));
        let trade = cell("Transaction Category") == "trades";
        let asset_move = matches!(transfer, "ASSET_DEPOSIT" | "ASSET_REDEEM");
        if !trade && !asset_move {
            if number(cell("Asset Quantity")).is_some_and(|q| q != 0.0) {
                return Err(unknown_kind(kind));
            }
            continue;
        }
        let incoming = match (trade, kind, transfer) {
            (true, "Buy Trade", _) | (false, _, "ASSET_DEPOSIT") => true,
            (true, "Sell Trade", _) | (false, _, "ASSET_REDEEM") => false,
            _ => return Err(unknown_kind(kind)),
        };
        let (Some(quantity), Some(price)) = (number(cell("Asset Quantity")).map(f64::abs), number(cell("Asset Price"))) else {
            return Err(bad_row(i));
        };
        let (id, currency) = (cell("Asset Id"), cell("Asset Currency"));
        if id.is_empty() || currency.len() != 3 || quantity == 0.0 {
            return Err(bad_row(i));
        }
        let day = time(i).get(..10).unwrap_or("").to_string();
        let h = held.entry(id.to_string()).or_insert_with(|| Held { cost: Some(0.0), currency: currency.to_string(), ..Held::default() });
        if h.currency != currency {
            h.cost = None;
        }
        h.name = cell("Asset Name").to_string();
        h.price = price;
        h.currency = currency.to_string();
        if incoming {
            let paid = if trade { Some(quantity * price) } else { moved.remove(id).filter(|m| m.0 == day).and_then(|m| m.1) };
            h.cost = h.cost.zip(paid).map(|(a, b)| a + b);
            h.quantity += quantity;
        } else {
            if quantity > h.quantity + 1e-6 {
                return Err(AppError::bad_request(format!("{} was sold more often than bought, so this history is not complete. Export it from the first day", h.name)));
            }
            let out = h.cost.map(|c| c * (quantity / h.quantity).min(1.0));
            h.cost = h.cost.zip(out).map(|(a, b)| a - b);
            h.quantity -= quantity;
            if !trade {
                moved.insert(id.to_string(), (day, out));
            }
            if h.quantity < 1e-6 {
                held.remove(id);
            }
        }
    }
    Ok(held
        .into_iter()
        .map(|(symbol, h)| BrokerPosition {
            symbol,
            name: h.name,
            asset_class: String::new(),
            quantity: h.quantity,
            avg_cost: h.cost.unwrap_or(0.0) / h.quantity,
            current_price: h.price,
            currency: h.currency,
        })
        .collect())
}

fn unknown_kind(kind: &str) -> AppError {
    AppError::bad_request(format!("Finora does not know the BUX transaction \"{kind}\", so nothing was imported"))
}
