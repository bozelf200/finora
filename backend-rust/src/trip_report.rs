use crate::error::AppResult;
use rusqlite::{params, Connection};

pub struct TripTxRow {
    pub booked_at: String,
    pub merchant_name: String,
    pub category_name: String,
    pub amount: f64,
    pub currency: String,
}

/// Generates a clean, dependency-free PDF 1.4 trip summary report with Cobalt Studio styling.
pub fn generate_trip_pdf(conn: &Connection, event_id: i64) -> AppResult<(String, Vec<u8>)> {
    let (name, date_from, date_to, is_completed): (String, String, String, i64) = conn.query_row(
        "SELECT name, date_from, date_to, is_completed FROM events WHERE id = ?1",
        [event_id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;

    let mut stmt = conn.prepare(
        "SELECT t.booked_at, t.merchant_name, COALESCE(c.name, 'Uncategorized'), t.amount, t.currency
         FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.event_id = ?1
         ORDER BY t.booked_at ASC, t.id ASC",
    )?;
    let rows: Vec<TripTxRow> = stmt
        .query_map(params![event_id], |r| {
            Ok(TripTxRow {
                booked_at: r.get(0)?,
                merchant_name: r.get(1)?,
                category_name: r.get(2)?,
                amount: r.get(3)?,
                currency: r.get(4)?,
            })
        })?
        .collect::<Result<_, _>>()?;

    let total_spend: f64 = rows.iter().filter(|r| r.amount < 0.0).map(|r| -r.amount).sum();
    let total_credits: f64 = rows.iter().filter(|r| r.amount > 0.0).map(|r| r.amount).sum();
    let net_cost = total_spend - total_credits;

    // Build category breakdown
    let mut cat_map: std::collections::BTreeMap<String, f64> = std::collections::BTreeMap::new();
    for r in &rows {
        *cat_map.entry(r.category_name.clone()).or_insert(0.0) += -r.amount;
    }

    let mut pages: Vec<String> = Vec::new();

    // Page 1: Cobalt Header Summary + Category Breakdown + First batch of rows
    let mut p1 = String::new();
    // Cobalt top band
    p1.push_str("0.075 0.169 0.322 rg 0 732 595 110 re f\n");
    p1.push_str("1 1 1 rg\n");
    p1.push_str(&pdf_text(44, 798, 22, true, &format!("Trip Report: {name}")));
    p1.push_str("0.76 0.82 0.92 rg\n");
    p1.push_str(&pdf_text(
        44,
        772,
        11,
        false,
        &format!(
            "{date_from} to {date_to}  |  Status: {}  |  {} transactions",
            if is_completed != 0 { "Completed" } else { "Active" },
            rows.len()
        ),
    ));
    p1.push_str(&pdf_text(44, 750, 9, false, "Generated locally by Finance OS (Rust)"));

    // KPI summary strip
    p1.push_str("0.96 0.97 0.98 rg 44 654 507 58 re f\n");
    p1.push_str("0.06 0.11 0.18 rg\n");
    p1.push_str(&pdf_text(60, 690, 9, false, "NET TRIP COST"));
    p1.push_str(&pdf_text(60, 668, 18, true, &format!("EUR {net_cost:.2}")));
    p1.push_str(&pdf_text(240, 690, 9, false, "TOTAL EXPENSES"));
    p1.push_str(&pdf_text(240, 668, 14, true, &format!("EUR {total_spend:.2}")));
    p1.push_str(&pdf_text(405, 690, 9, false, "REFUNDS / CREDITS"));
    p1.push_str(&pdf_text(405, 668, 14, true, &format!("EUR {total_credits:.2}")));

    // Category summary
    let mut y = 626;
    p1.push_str("0.06 0.11 0.18 rg\n");
    p1.push_str(&pdf_text(44, y, 12, true, "Category breakdown"));
    y -= 18;
    for (cat, amt) in cat_map.iter().take(6) {
        p1.push_str("0.30 0.36 0.46 rg\n");
        p1.push_str(&pdf_text(48, y, 10, false, cat));
        p1.push_str(&pdf_text(460, y, 10, true, &format!("EUR {amt:.2}")));
        y -= 15;
    }

    // Transactions table on page 1
    y -= 14;
    p1.push_str("0.06 0.11 0.18 rg\n");
    p1.push_str(&pdf_text(44, y, 12, true, "Included transactions"));
    y -= 16;
    p1.push_str("0.38 0.44 0.53 rg\n");
    p1.push_str(&pdf_text(44, y, 9, true, "DATE"));
    p1.push_str(&pdf_text(118, y, 9, true, "MERCHANT"));
    p1.push_str(&pdf_text(350, y, 9, true, "CATEGORY"));
    p1.push_str(&pdf_text(468, y, 9, true, "AMOUNT"));
    y -= 6;
    p1.push_str("0.85 0.88 0.92 RG 0.6 w 44 ");
    p1.push_str(&format!("{y} m 551 {y} l S\n"));
    y -= 14;

    let mut idx = 0usize;
    while idx < rows.len() && y >= 56 {
        let r = &rows[idx];
        let merch: String = r.merchant_name.chars().take(34).collect();
        let cat: String = r.category_name.chars().take(18).collect();
        p1.push_str("0.09 0.13 0.20 rg\n");
        p1.push_str(&pdf_text(44, y, 9, false, &r.booked_at));
        p1.push_str(&pdf_text(118, y, 9, false, &merch));
        p1.push_str("0.38 0.44 0.53 rg\n");
        p1.push_str(&pdf_text(350, y, 9, false, &cat));
        p1.push_str("0.09 0.13 0.20 rg\n");
        p1.push_str(&pdf_text(468, y, 9, true, &format!("{} {:.2}", r.currency, r.amount)));
        y -= 16;
        idx += 1;
    }
    pages.push(p1);

    // Overflow pages (if > ~24 transactions)
    while idx < rows.len() {
        let mut pg = String::new();
        pg.push_str("0.075 0.169 0.322 rg 0 792 595 50 re f\n");
        pg.push_str("1 1 1 rg\n");
        pg.push_str(&pdf_text(44, 811, 13, true, &format!("{name} (continued)")));
        let mut py = 758;
        pg.push_str("0.38 0.44 0.53 rg\n");
        pg.push_str(&pdf_text(44, py, 9, true, "DATE"));
        pg.push_str(&pdf_text(118, py, 9, true, "MERCHANT"));
        pg.push_str(&pdf_text(350, py, 9, true, "CATEGORY"));
        pg.push_str(&pdf_text(468, py, 9, true, "AMOUNT"));
        py -= 18;
        while idx < rows.len() && py >= 56 {
            let r = &rows[idx];
            let merch: String = r.merchant_name.chars().take(34).collect();
            let cat: String = r.category_name.chars().take(18).collect();
            pg.push_str("0.09 0.13 0.20 rg\n");
            pg.push_str(&pdf_text(44, py, 9, false, &r.booked_at));
            pg.push_str(&pdf_text(118, py, 9, false, &merch));
            pg.push_str("0.38 0.44 0.53 rg\n");
            pg.push_str(&pdf_text(350, py, 9, false, &cat));
            pg.push_str("0.09 0.13 0.20 rg\n");
            pg.push_str(&pdf_text(468, py, 9, true, &format!("{} {:.2}", r.currency, r.amount)));
            py -= 16;
            idx += 1;
        }
        pages.push(pg);
    }

    let safe_name = name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let filename = format!(
        "{}-summary.pdf",
        if safe_name.is_empty() { "trip".into() } else { safe_name.to_lowercase() }
    );
    Ok((filename, assemble_pdf(&pages)))
}

fn pdf_escape(text: &str) -> String {
    // Convert to safe ASCII PDF literal string
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\u{2013}' | '\u{2014}' | '\u{2212}' => out.push('-'),
            '\u{20ac}' => out.push_str("EUR "),
            c if c.is_ascii() && (c as u8) >= 32 => out.push(c),
            _ => out.push(' '),
        }
    }
    out
}

fn pdf_text(x: i32, y: i32, size: i32, bold: bool, text: &str) -> String {
    let font = if bold { "F2" } else { "F1" };
    format!("BT /{font} {size} Tf {x} {y} Td ({}) Tj ET\n", pdf_escape(text))
}

fn assemble_pdf(page_streams: &[String]) -> Vec<u8> {
    let mut objects: Vec<String> = Vec::new();
    // 1: Catalog, 2: Pages, 3: F1 Helvetica, 4: F2 Helvetica-Bold
    let page_count = page_streams.len();
    let kids: Vec<String> = (0..page_count).map(|i| format!("{} 0 R", 5 + i * 2)).collect();
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".into());
    objects.push(format!("<< /Type /Pages /Kids [{}] /Count {} >>", kids.join(" "), page_count));
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into());
    objects.push("<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold >>".into());

    for (i, stream) in page_streams.iter().enumerate() {
        let content_id = 6 + i * 2;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_id} 0 R >>"
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}endstream",
            stream.len(),
            stream
        ));
    }

    let mut out = Vec::from(&b"%PDF-1.4\n"[..]);
    let mut offsets: Vec<usize> = vec![0];
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", idx + 1, body).as_bytes());
    }
    let xref_start = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n", objects.len() + 1).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );
    out
}
