use crate::crypto::{constant_time_eq, sha256_hex, Keyring};
use crate::error::{AppError, AppResult};
use argon2::{
    password_hash::{rand_core::OsRng, PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Algorithm, Argon2, Params, Version,
};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use qrcode::{render::svg, QrCode};
use rand::RngCore;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use sha1::Sha1;

type HmacSha1 = Hmac<Sha1>;

pub const SESSION_COOKIE_NAME: &str = "fos_session";
const SESSION_TTL_DAYS: i64 = 14;
const CHALLENGE_TTL_MINS: i64 = 5;
const MAX_FAILED_ATTEMPTS: i64 = 5;
const LOCKOUT_SECS: i64 = 60;
const BASE32_ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ234567";

pub struct AuthUser {
    pub id: i64,
    pub username: String,
    pub mfa_enabled: bool,
}

fn argon2_instance() -> Argon2<'static> {
    // 19 MiB, t=2, p=1 balances strong OWASP security with snappy mobile/local login (~80ms)
    let params = Params::new(19 * 1024, 2, 1, None).unwrap_or_default();
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
}

pub fn hash_password(password: &str) -> AppResult<String> {
    let trimmed = password;
    if trimmed.len() < 8 {
        return Err(AppError::bad_request("Password must be at least 8 characters"));
    }
    let salt = SaltString::generate(&mut OsRng);
    argon2_instance()
        .hash_password(trimmed.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|_| AppError::internal("Password hashing failed"))
}

pub fn verify_password(password: &str, stored_hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(stored_hash) else {
        return false;
    };
    argon2_instance()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

pub fn random_token_hex(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    OsRng.fill_bytes(&mut buf);
    hex::encode(buf)
}

pub fn base32_encode(data: &[u8]) -> String {
    let mut out = String::new();
    let mut buffer: u32 = 0;
    let mut bits_left = 0;
    for &b in data {
        buffer = (buffer << 8) | b as u32;
        bits_left += 8;
        while bits_left >= 5 {
            let idx = ((buffer >> (bits_left - 5)) & 0x1f) as usize;
            out.push(BASE32_ALPHABET[idx] as char);
            bits_left -= 5;
        }
    }
    if bits_left > 0 {
        let idx = ((buffer << (5 - bits_left)) & 0x1f) as usize;
        out.push(BASE32_ALPHABET[idx] as char);
    }
    out
}

pub fn base32_decode(encoded: &str) -> Option<Vec<u8>> {
    let mut buffer: u32 = 0;
    let mut bits_left = 0;
    let mut out = Vec::new();
    for ch in encoded.bytes() {
        if ch == b' ' || ch == b'-' || ch == b'=' {
            continue;
        }
        let val = match ch.to_ascii_uppercase() {
            b'A'..=b'Z' => (ch.to_ascii_uppercase() - b'A') as u32,
            b'2'..=b'7' => (ch - b'2' + 26) as u32,
            _ => return None,
        };
        buffer = (buffer << 5) | val;
        bits_left += 5;
        if bits_left >= 8 {
            out.push(((buffer >> (bits_left - 8)) & 0xff) as u8);
            bits_left -= 8;
        }
    }
    Some(out)
}

pub fn generate_totp_secret() -> String {
    let mut raw = [0u8; 20]; // 160-bit secret per RFC 4226/6238
    OsRng.fill_bytes(&mut raw);
    base32_encode(&raw)
}

/// Computes RFC 6238 6-digit TOTP code for a given Unix timestamp.
pub fn totp_at(secret_b32: &str, unix_secs: i64) -> Option<String> {
    let key = base32_decode(secret_b32)?;
    if key.is_empty() {
        return None;
    }
    let counter = (unix_secs.div_euclid(30)) as u64;
    let mut mac = HmacSha1::new_from_slice(&key).ok()?;
    mac.update(&counter.to_be_bytes());
    let digest = mac.finalize().into_bytes();
    let offset = (digest[19] & 0x0f) as usize;
    let bin = ((digest[offset] as u32 & 0x7f) << 24)
        | ((digest[offset + 1] as u32) << 16)
        | ((digest[offset + 2] as u32) << 8)
        | (digest[offset + 3] as u32);
    Some(format!("{:06}", bin % 1_000_000))
}

/// Verifies a 6-digit TOTP code allowing ±1 time step (30s) clock drift.
pub fn verify_totp_code(secret_b32: &str, code: &str, now_secs: i64) -> bool {
    let clean: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    if clean.len() != 6 {
        return false;
    }
    for delta in [-30i64, 0, 30] {
        if let Some(expected) = totp_at(secret_b32, now_secs + delta) {
            if constant_time_eq(&clean, &expected) {
                return true;
            }
        }
    }
    false
}

pub fn build_otpauth_uri(username: &str, secret_b32: &str) -> String {
    let issuer = "Finance%20OS";
    let account = username.replace(' ', "%20").replace(':', "%3A");
    format!(
        "otpauth://totp/{issuer}:{account}?secret={secret_b32}&issuer={issuer}&algorithm=SHA1&digits=6&period=30"
    )
}

pub fn render_qr_svg(data: &str) -> AppResult<String> {
    let code = QrCode::new(data.as_bytes()).map_err(|_| AppError::internal("QR generation failed"))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(200, 200)
        .max_dimensions(220, 220)
        .dark_color(svg::Color("#132b52"))
        .light_color(svg::Color("#ffffff"))
        .build())
}

pub fn generate_recovery_codes(count: usize) -> Vec<String> {
    (0..count)
        .map(|_| {
            let mut b = [0u8; 4];
            OsRng.fill_bytes(&mut b);
            let h = hex::encode(b).to_uppercase();
            format!("{}-{}", &h[0..4], &h[4..8])
        })
        .collect()
}

fn normalize_recovery_code(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect::<String>()
        .to_uppercase()
}

/* ================= DB Session & User Helpers ================= */

pub fn user_count(conn: &Connection) -> i64 {
    conn.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))
        .unwrap_or(0)
}

pub fn create_session(conn: &Connection, user_id: i64, label: &str) -> AppResult<String> {
    let raw = random_token_hex(32); // 256-bit random session token
    let hash = sha256_hex(&raw);
    let expires = (Utc::now() + Duration::days(SESSION_TTL_DAYS)).to_rfc3339();
    let short_label: String = label.chars().take(60).collect();
    conn.execute(
        "INSERT INTO auth_sessions(token_hash, user_id, label, expires_at) VALUES (?1, ?2, ?3, ?4)",
        params![hash, user_id, short_label, expires],
    )?;
    Ok(raw)
}

pub fn validate_session(conn: &Connection, raw_token: &str) -> Option<AuthUser> {
    if raw_token.len() < 32 {
        return None;
    }
    let hash = sha256_hex(raw_token);
    let (user_id, username, mfa_enabled, expires_at): (i64, String, i64, String) = conn
        .query_row(
            "SELECT u.id, u.username, u.mfa_enabled, s.expires_at
             FROM auth_sessions s
             JOIN users u ON u.id = s.user_id
             WHERE s.token_hash = ?1",
            [&hash],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .ok()?;
    let exp = DateTime::parse_from_rfc3339(&expires_at).ok()?;
    if exp.with_timezone(&Utc) <= Utc::now() {
        let _ = conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [&hash]);
        return None;
    }
    let _ = conn.execute(
        "UPDATE auth_sessions SET last_seen_at = CURRENT_TIMESTAMP WHERE token_hash = ?1",
        [&hash],
    );
    Some(AuthUser {
        id: user_id,
        username,
        mfa_enabled: mfa_enabled != 0,
    })
}

pub fn revoke_session(conn: &Connection, raw_token: &str) {
    let hash = sha256_hex(raw_token);
    let _ = conn.execute("DELETE FROM auth_sessions WHERE token_hash = ?1", [hash]);
}

pub fn is_session_locked(conn: &Connection, raw_token: &str) -> bool {
    let hash = sha256_hex(raw_token);
    conn.query_row(
        "SELECT COALESCE(is_locked, 0) FROM auth_sessions WHERE token_hash = ?1",
        [&hash],
        |r| r.get::<_, i64>(0),
    )
    .map(|v| v != 0)
    .unwrap_or(false)
}

pub fn set_session_locked(conn: &Connection, raw_token: &str, locked: bool) {
    let hash = sha256_hex(raw_token);
    let _ = conn.execute(
        "UPDATE auth_sessions SET is_locked = ?1, last_seen_at = CURRENT_TIMESTAMP WHERE token_hash = ?2",
        params![if locked { 1 } else { 0 }, &hash],
    );
}

pub fn revoke_other_sessions(conn: &Connection, user_id: i64, keep_raw_token: Option<&str>) {
    if let Some(tok) = keep_raw_token {
        let keep_hash = sha256_hex(tok);
        let _ = conn.execute(
            "DELETE FROM auth_sessions WHERE user_id = ?1 AND token_hash != ?2",
            params![user_id, keep_hash],
        );
    } else {
        let _ = conn.execute("DELETE FROM auth_sessions WHERE user_id = ?1", [user_id]);
    }
}

pub fn list_user_sessions(conn: &Connection, user_id: i64) -> AppResult<Vec<Value>> {
    let mut stmt = conn.prepare(
        "SELECT substr(token_hash, 1, 12), label, created_at, last_seen_at, expires_at
         FROM auth_sessions WHERE user_id = ?1 ORDER BY last_seen_at DESC",
    )?;
    let rows = stmt
        .query_map([user_id], |r| {
            Ok(json!({
                "id": r.get::<_, String>(0)?,
                "label": r.get::<_, String>(1)?,
                "created_at": r.get::<_, String>(2)?,
                "last_seen_at": r.get::<_, String>(3)?,
                "expires_at": r.get::<_, String>(4)?,
            }))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(rows)
}

pub fn create_mfa_challenge(conn: &Connection, user_id: i64) -> AppResult<String> {
    let _ = conn.execute("DELETE FROM auth_challenges WHERE user_id = ?1", [user_id]);
    let raw = random_token_hex(24);
    let hash = sha256_hex(&raw);
    let exp = (Utc::now() + Duration::minutes(CHALLENGE_TTL_MINS)).to_rfc3339();
    conn.execute(
        "INSERT INTO auth_challenges(token_hash, user_id, expires_at) VALUES (?1, ?2, ?3)",
        params![hash, user_id, exp],
    )?;
    Ok(raw)
}

pub fn consume_challenge_user(conn: &Connection, raw_challenge: &str) -> AppResult<i64> {
    let hash = sha256_hex(raw_challenge);
    let (user_id, expires_at): (i64, String) = conn
        .query_row(
            "SELECT user_id, expires_at FROM auth_challenges WHERE token_hash = ?1",
            [&hash],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| AppError::unauthorized("MFA challenge expired or invalid"))?;
    let exp = DateTime::parse_from_rfc3339(&expires_at)
        .map_err(|_| AppError::unauthorized("MFA challenge invalid"))?;
    if exp.with_timezone(&Utc) <= Utc::now() {
        let _ = conn.execute("DELETE FROM auth_challenges WHERE token_hash = ?1", [&hash]);
        return Err(AppError::unauthorized("MFA challenge expired, sign in again"));
    }
    Ok(user_id)
}

pub fn delete_challenge(conn: &Connection, raw_challenge: &str) {
    let hash = sha256_hex(raw_challenge);
    let _ = conn.execute("DELETE FROM auth_challenges WHERE token_hash = ?1", [hash]);
}

pub fn check_lockout(conn: &Connection, user_id: i64) -> AppResult<()> {
    let locked_until: Option<String> = conn
        .query_row("SELECT locked_until FROM users WHERE id = ?1", [user_id], |r| r.get(0))
        .unwrap_or(None);
    if let Some(ts) = locked_until {
        if let Ok(dt) = DateTime::parse_from_rfc3339(&ts) {
            if dt.with_timezone(&Utc) > Utc::now() {
                return Err(AppError::bad_request(
                    "Too many failed attempts. Wait 60 seconds and try again.",
                ));
            }
        }
    }
    Ok(())
}

pub fn record_failed_attempt(conn: &Connection, user_id: i64) {
    let attempts: i64 = conn
        .query_row("SELECT failed_attempts FROM users WHERE id = ?1", [user_id], |r| r.get(0))
        .unwrap_or(0)
        + 1;
    if attempts >= MAX_FAILED_ATTEMPTS {
        let lock_ts = (Utc::now() + Duration::seconds(LOCKOUT_SECS)).to_rfc3339();
        let _ = conn.execute(
            "UPDATE users SET failed_attempts = 0, locked_until = ?1 WHERE id = ?2",
            params![lock_ts, user_id],
        );
    } else {
        let _ = conn.execute(
            "UPDATE users SET failed_attempts = ?1 WHERE id = ?2",
            params![attempts, user_id],
        );
    }
}

pub fn clear_failed_attempts(conn: &Connection, user_id: i64) {
    let _ = conn.execute(
        "UPDATE users SET failed_attempts = 0, locked_until = NULL WHERE id = ?1",
        [user_id],
    );
}

pub fn replace_recovery_codes(conn: &Connection, user_id: i64) -> AppResult<Vec<String>> {
    conn.execute("DELETE FROM mfa_recovery_codes WHERE user_id = ?1", [user_id])?;
    let codes = generate_recovery_codes(8);
    for c in &codes {
        let h = sha256_hex(&normalize_recovery_code(c));
        conn.execute(
            "INSERT INTO mfa_recovery_codes(user_id, code_hash) VALUES (?1, ?2)",
            params![user_id, h],
        )?;
    }
    Ok(codes)
}

pub fn verify_mfa_or_recovery(
    conn: &Connection,
    keyring: &Keyring,
    user_id: i64,
    code: &str,
) -> AppResult<bool> {
    let enc: Option<String> = conn
        .query_row("SELECT mfa_secret_enc FROM users WHERE id = ?1", [user_id], |r| r.get(0))
        .ok()
        .flatten();
    if let Some(enc_val) = enc {
        let aad = format!("users:mfa_secret:{user_id}");
        if let Ok(secret) = keyring.decrypt(&enc_val, &aad) {
            if verify_totp_code(&secret, code, Utc::now().timestamp()) {
                return Ok(true);
            }
        }
    }
    // Fall back to single-use recovery code
    let norm = normalize_recovery_code(code);
    if norm.len() == 8 {
        let h = sha256_hex(&norm);
        let updated = conn.execute(
            "UPDATE mfa_recovery_codes SET used_at = CURRENT_TIMESTAMP
             WHERE user_id = ?1 AND code_hash = ?2 AND used_at IS NULL",
            params![user_id, h],
        )?;
        if updated > 0 {
            return Ok(true);
        }
    }
    Ok(false)
}

pub fn remaining_recovery_codes(conn: &Connection, user_id: i64) -> i64 {
    conn.query_row(
        "SELECT COUNT(*) FROM mfa_recovery_codes WHERE user_id = ?1 AND used_at IS NULL",
        [user_id],
        |r| r.get(0),
    )
    .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base32_roundtrip_and_rfc6238_vector() {
        let raw = b"12345678901234567890";
        let enc = base32_encode(raw);
        assert_eq!(enc, "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ");
        assert_eq!(base32_decode(&enc).unwrap(), raw);
        // Official RFC 6238 test vector (SHA-1, t=59 => 287082)
        assert_eq!(totp_at(&enc, 59).unwrap(), "94287082"[2..]);
        assert!(verify_totp_code(&enc, "287082", 59));
        assert!(verify_totp_code(&enc, "287082", 89)); // +1 step skew OK
        assert!(!verify_totp_code(&enc, "000000", 59));
    }

    #[test]
    fn argon2id_password_roundtrip() {
        let hash = hash_password("StrongPass!2026").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("StrongPass!2026", &hash));
        assert!(!verify_password("WrongPass!", &hash));
        assert!(hash_password("short").is_err());
    }

    #[test]
    fn recovery_codes_format_and_qr_svg() {
        let codes = generate_recovery_codes(8);
        assert_eq!(codes.len(), 8);
        assert_eq!(codes[0].len(), 9);
        assert_eq!(codes[0].as_bytes()[4], b'-');
        let svg = render_qr_svg(&build_otpauth_uri("alice", "JBSWY3DPEHPK3PXP")).unwrap();
        assert!(svg.contains("<svg"));
    }
}
