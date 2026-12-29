use crate::crypto::sha256_hex;
use crate::db::slugify;
use crate::error::{AppError, AppResult};
use crate::rules::match_category;
use rusqlite::{params, Connection};
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct ParsedCsvRow {
    pub external_id: String,
    pub booked_at: String,
    pub merchant_name: String,
    pub description: String,
    pub amount: f64,
    pub currency: String,
}

#[derive(Debug, Serialize)]
pub struct CsvPreview {
    pub filename: String,
    pub transaction_count: usize,
    pub date_from: Option<String>,
    pub date_to: Option<String>,
    pub total_inflow: f64,
    pub total_outflow: f64,
    pub sample: Vec<ParsedCsvRow>,
}

const DATE_COLS: &[&str] = &["booked_at", "booking_date", "completed_date", "date", "started_date", "transaction_date"];
const MERCHANT_COLS: &[&str] = &["merchant", "merchant_name", "description", "payee", "counterparty", "name"];
const DESC_COLS: &[&str] = &["description", "details", "memo", "reference", "note"];
const AMOUNT_COLS: &[&str] = &["amount", "signed_amount", "value"];
const CURRENCY_COLS: &[&str] = &["currency", "ccy"];
const ID_COLS: &[&str] = &["transaction_id", "id", "reference", "external_id"];

pub fn parse_csv_rows(content: &str) -> AppResult<Vec<ParsedCsvRow>> {
    if content.len() > 10 * 1024 * 1024 {
        return Err(AppError::bad_request("CSV exceeds 10 MB limit"));
    }
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(content.as_bytes());
    let headers = reader
        .headers()
        .map_err(|_| AppError::bad_request("Invalid CSV header"))?
        .iter()
        .map(|h| h.trim().to_lowercase().replace(' ', "_"))
        .collect::<Vec<_>>();

    let find = |candidates: &[&str]| candidates.iter().find_map(|c| headers.iter().position(|h| h == c));

    let date_idx = find(DATE_COLS).ok_or_else(|| AppError::bad_request("CSV missing date column"))?;
    let amount_idx = find(AMOUNT_COLS).ok_or_else(|| AppError::bad_request("CSV missing amount column"))?;
    let merchant_idx = find(MERCHANT_COLS);
    let desc_idx = find(DESC_COLS);
    let cur_idx = find(CURRENCY_COLS);
    let id_idx = find(ID_COLS);

    let mut out = Vec::new();
    for (row_num, rec) in reader.records().enumerate() {
        let rec = rec.map_err(|_| AppError::bad_request(format!("Malformed CSV row {}", row_num + 1)))?;
        let raw_date = rec.get(date_idx).unwrap_or("").trim();
        let booked_at = if raw_date.len() >= 10 { &raw_date[..10] } else { raw_date };
        if booked_at.is_empty() {
            continue;
        }
        let raw_amt = rec.get(amount_idx).unwrap_or("").trim().replace(',', ".");
        let amount: f64 = match raw_amt.parse() {
            Ok(v) => v,
            Err(_) => continue,
        };
        let merchant = merchant_idx
            .and_then(|i| rec.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "Unknown".into());
        let description = desc_idx
            .and_then(|i| rec.get(i))
            .map(|s| s.trim().to_string())
            .unwrap_or_default();
        let currency = cur_idx
            .and_then(|i| rec.get(i))
            .map(|s| s.trim().to_uppercase())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "EUR".into());

        // Deterministic idempotent ID (deduplicates repeat imports cleanly)
        let ext_id = id_idx
            .and_then(|i| rec.get(i))
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| {
                sha256_hex(&format!("{booked_at}|{merchant}|{description}|{amount:.2}|{currency}"))[..24].to_string()
            });

        out.push(ParsedCsvRow {
            external_id: ext_id,
            booked_at: booked_at.to_string(),
            merchant_name: merchant,
            description,
            amount,
            currency,
        });
    }
    if out.is_empty() {
        return Err(AppError::bad_request("CSV contains no importable transactions"));
    }
    Ok(out)
}

pub fn preview_csv(content: &str, filename: &str) -> AppResult<CsvPreview> {
    let rows = parse_csv_rows(content)?;
    let mut dates: Vec<&str> = rows.iter().map(|r| r.booked_at.as_str()).collect();
    dates.sort();
    let inflow: f64 = rows.iter().filter(|r| r.amount > 0.0).map(|r| r.amount).sum();
    let outflow: f64 = rows.iter().filter(|r| r.amount < 0.0).map(|r| r.amount).sum();
    Ok(CsvPreview {
        filename: filename.to_string(),
        transaction_count: rows.len(),
        date_from: dates.first().map(|s| s.to_string()),
        date_to: dates.last().map(|s| s.to_string()),
        total_inflow: inflow,
        total_outflow: outflow,
        sample: rows.into_iter().take(8).collect(),
    })
}

pub fn commit_csv(
    conn: &Connection,
    account_name: &str,
    content: &str,
) -> AppResult<(usize, usize)> {
    let acct_name = account_name.trim();
    if acct_name.is_empty() {
        return Err(AppError::bad_request("Account name is required"));
    }
    let rows = parse_csv_rows(content)?;
    let acct_id = format!("csv-{}", slugify(acct_name));
    conn.execute(
        "INSERT OR IGNORE INTO accounts(id, provider, external_id, name, currency) VALUES (?1, 'csv', ?2, ?3, ?4)",
        params![acct_id, acct_id, acct_name, rows[0].currency],
    )?;

    let mut imported = 0usize;
    let mut skipped = 0usize;
    for r in rows {
        let cat = match_category(conn, &r.merchant_name, &r.description)?
            .unwrap_or_else(|| "other".into());
        let inserted = conn.execute(
            "INSERT OR IGNORE INTO transactions(account_id, external_id, booked_at, merchant_name, description, amount, currency, base_amount, base_currency, category_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?6, ?7, ?8)",
            params![acct_id, r.external_id, r.booked_at, r.merchant_name, r.description, r.amount, r.currency, cat],
        )?;
        if inserted > 0 {
            let new_tx_id = conn.last_insert_rowid();
            let _ = crate::rules::apply_transfer_rules_to_tx(conn, new_tx_id);
            imported += 1;
        } else {
            skipped += 1;
        }
    }
    Ok((imported, skipped))
}
