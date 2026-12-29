use crate::crypto::{sha256_hex, Keyring};
use crate::db::{
    drop_auth_tables, export_plaintext_to_sqlcipher, harden_db_permissions, harden_dir_permissions,
    has_existing_financial_data, initialize_encrypted, is_sqlite_encrypted, open_connection,
    open_encrypted_connection, scrub_financial_tables,
};
use crate::error::{AppError, AppResult};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::RngCore;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, RwLock};
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

pub const RECOVERY_KEY_PREFIX: &str = "finora-rk-";

#[derive(Clone, Default)]
pub struct VaultKeyCache {
    // user_id -> (unlocked DEK Keyring, last_used_instant)
    keys: Arc<RwLock<HashMap<i64, (Keyring, Instant)>>>,
    // challenge_token_hash -> (unlocked DEK Keyring, created_instant) during 2FA step
    pending: Arc<RwLock<HashMap<String, (Keyring, Instant)>>>,
}

impl VaultKeyCache {
    pub fn store(&self, user_id: i64, kr: Keyring) {
        if let Ok(mut map) = self.keys.write() {
            map.insert(user_id, (kr, Instant::now()));
        }
    }

    pub fn get(&self, user_id: i64, auto_lock_minutes: i64) -> Option<Keyring> {
        let mut map = self.keys.write().ok()?;
        let (kr, last_used) = map.get_mut(&user_id)?;
        if auto_lock_minutes > 0
            && last_used.elapsed() > Duration::from_secs((auto_lock_minutes as u64) * 60)
        {
            map.remove(&user_id);
            return None;
        }
        *last_used = Instant::now();
        Some(kr.clone())
    }

    pub fn evict(&self, user_id: i64) {
        if let Ok(mut map) = self.keys.write() {
            map.remove(&user_id);
        }
    }

    pub fn store_pending(&self, challenge_token: &str, kr: Keyring) {
        let h = sha256_hex(challenge_token);
        if let Ok(mut map) = self.pending.write() {
            // Prune expired entries older than 6 minutes
            map.retain(|_, (_, ts)| ts.elapsed() < Duration::from_secs(360));
            map.insert(h, (kr, Instant::now()));
        }
    }

    pub fn take_pending(&self, challenge_token: &str) -> Option<Keyring> {
        let h = sha256_hex(challenge_token);
        let mut map = self.pending.write().ok()?;
        let (kr, ts) = map.remove(&h)?;
        if ts.elapsed() < Duration::from_secs(360) {
            Some(kr)
        } else {
            None
        }
    }
}

pub struct VaultMeta {
    pub user_id: i64,
    pub vault_path: PathBuf,
    pub kek_mode: String,
    pub wrapped_dek: String,
    pub kek_salt: String,
    pub dek_fingerprint: String,
    pub auto_lock_minutes: i64,
    pub db_encrypted: bool,
    pub recovery_wrapped_dek: String,
    pub recovery_salt: String,
    pub recovery_fingerprint: String,
    pub recovery_created_at: String,
}

pub struct MigrationReport {
    pub vault_path: PathBuf,
    pub kek_mode: String,
    pub dek_fingerprint: String,
    pub recovery_key: String,
    pub recovery_fingerprint: String,
    pub backup_path: Option<PathBuf>,
    pub accounts: i64,
    pub transactions: i64,
    pub categories: i64,
    pub portfolio_positions: i64,
}

pub fn keyring_to_dek_hex(kr: &Keyring) -> Zeroizing<String> {
    let raw = kr.raw_bytes();
    Zeroizing::new(hex::encode(&*raw))
}

pub fn generate_random_dek_hex() -> String {
    let mut raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    hex::encode(raw)
}

/// Generates a human-friendly 256-bit offline Recovery Key:
/// `finora-rk-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX`
pub fn generate_recovery_key() -> String {
    let mut raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    let h = hex::encode_upper(raw);
    let groups: Vec<&str> = (0..8).map(|i| &h[i * 8..(i + 1) * 8]).collect();
    format!("{RECOVERY_KEY_PREFIX}{}", groups.join("-"))
}

/// Normalizes a user-entered Recovery Key (case-insensitive, ignores spaces/dashes/prefix).
pub fn normalize_recovery_key(input: &str) -> AppResult<Zeroizing<String>> {
    let mut s = input.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix(RECOVERY_KEY_PREFIX) {
        s = rest.to_string();
    }
    let clean = Zeroizing::new(
        s.chars()
            .filter(|c| !c.is_whitespace() && *c != '-')
            .collect::<String>(),
    );
    if clean.len() != 64 || !clean.chars().all(|c| c.is_ascii_hexdigit()) {
        return Err(AppError::bad_request(
            "Recovery key must contain 64 hex characters (e.g. finora-rk-XXXX-...)",
        ));
    }
    Ok(clean)
}

pub fn parse_byok_hex(input: &str) -> AppResult<[u8; 32]> {
    let clean: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if clean.len() != 64 {
        return Err(AppError::bad_request(
            "BYOK key must be a 64-character hex string (256-bit key)",
        ));
    }
    let bytes = hex::decode(&clean)
        .map_err(|_| AppError::bad_request("BYOK key must contain valid hex characters"))?;
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Ok(arr)
}

fn derive_kek_from_secret(secret: &str, salt_b64: &str) -> AppResult<[u8; 32]> {
    let salt = B64
        .decode(salt_b64)
        .map_err(|_| AppError::internal("Invalid KEK salt"))?;
    let params = Params::new(32 * 1024, 2, 1, Some(32))
        .map_err(|_| AppError::internal("Argon2 params error"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(secret.as_bytes(), &salt, &mut *out)
        .map_err(|_| AppError::internal("KEK derivation failed"))?;
    Ok(*out)
}

fn generate_salt_b64() -> String {
    let mut salt = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    B64.encode(salt)
}

fn wrap_dek_with_aad(dek_bytes: &[u8; 32], kek_kr: &Keyring, aad: &str) -> AppResult<String> {
    let dek_hex = Zeroizing::new(hex::encode(dek_bytes));
    kek_kr.encrypt(&dek_hex, aad).map_err(AppError::internal)
}

fn unwrap_dek_with_aad(wrapped: &str, kek_kr: &Keyring, aad: &str) -> AppResult<Keyring> {
    let dek_hex = kek_kr
        .decrypt(wrapped, aad)
        .map_err(|_| AppError::unauthorized("Invalid vault key, password, or recovery key"))?;
    let bytes = hex::decode(dek_hex.trim()).map_err(|_| AppError::internal("Corrupted DEK payload"))?;
    if bytes.len() != 32 {
        return Err(AppError::internal("Invalid DEK length"));
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Ok(Keyring::from_raw(arr, "envelope-dek"))
}

fn wrap_dek_with_kek(dek_bytes: &[u8; 32], kek_kr: &Keyring, user_id: i64) -> AppResult<String> {
    wrap_dek_with_aad(dek_bytes, kek_kr, &format!("user_vaults:dek:{user_id}"))
}

fn unwrap_dek_with_kek(wrapped: &str, kek_kr: &Keyring, user_id: i64) -> AppResult<Keyring> {
    unwrap_dek_with_aad(wrapped, kek_kr, &format!("user_vaults:dek:{user_id}"))
}

fn wrap_dek_with_recovery(
    dek_bytes: &[u8; 32],
    user_id: i64,
) -> AppResult<(String, String, String, String)> {
    let rk = generate_recovery_key();
    let norm = normalize_recovery_key(&rk)?;
    let salt = generate_salt_b64();
    let kek = derive_kek_from_secret(&norm, &salt)?;
    let kek_kr = Keyring::from_raw(kek, "kek-recovery");
    let wrapped = wrap_dek_with_aad(
        dek_bytes,
        &kek_kr,
        &format!("user_vaults:recovery-dek:{user_id}"),
    )?;
    let fp = sha256_hex(&norm)[..12].to_string();
    Ok((rk, salt, wrapped, fp))
}

pub fn unwrap_dek_with_recovery(meta: &VaultMeta, recovery_key_input: &str) -> AppResult<Keyring> {
    if meta.recovery_wrapped_dek.is_empty() || meta.recovery_salt.is_empty() {
        return Err(AppError::bad_request(
            "No offline recovery key is configured for this account",
        ));
    }
    let norm = normalize_recovery_key(recovery_key_input)?;
    let kek = derive_kek_from_secret(&norm, &meta.recovery_salt)?;
    let kek_kr = Keyring::from_raw(kek, "kek-recovery");
    unwrap_dek_with_aad(
        &meta.recovery_wrapped_dek,
        &kek_kr,
        &format!("user_vaults:recovery-dek:{}", meta.user_id),
    )
}

pub fn verify_recovery_key(meta: &VaultMeta, recovery_key_input: &str) -> bool {
    unwrap_dek_with_recovery(meta, recovery_key_input).is_ok()
}

/// Generates and persists a fresh offline Recovery Key wrapping the same DEK (invalidating any previous one).
pub fn rotate_recovery_key(
    auth_conn: &Connection,
    meta: &VaultMeta,
    unlocked_dek: &Keyring,
) -> AppResult<(String, String)> {
    let dek_bytes = unlocked_dek.raw_bytes();
    let (rk, salt, wrapped, fp) = wrap_dek_with_recovery(&dek_bytes, meta.user_id)?;
    let now = chrono::Utc::now().to_rfc3339();
    auth_conn.execute(
        "UPDATE user_vaults
         SET recovery_wrapped_dek = ?1, recovery_salt = ?2, recovery_fingerprint = ?3, recovery_created_at = ?4, updated_at = CURRENT_TIMESTAMP
         WHERE user_id = ?5",
        params![wrapped, salt, fp, now, meta.user_id],
    )?;
    Ok((rk, fp))
}

pub fn load_vault_meta(auth_conn: &Connection, user_id: i64) -> Option<VaultMeta> {
    auth_conn
        .query_row(
            "SELECT user_id, vault_path, kek_mode, wrapped_dek, kek_salt, dek_fingerprint, auto_lock_minutes,
                    COALESCE(db_encrypted, 0),
                    COALESCE(recovery_wrapped_dek, ''),
                    COALESCE(recovery_salt, ''),
                    COALESCE(recovery_fingerprint, ''),
                    COALESCE(recovery_created_at, '')
             FROM user_vaults WHERE user_id = ?1",
            [user_id],
            |r| {
                let path = PathBuf::from(r.get::<_, String>(1)?);
                let flag: i64 = r.get(7)?;
                let enc = flag != 0 || is_sqlite_encrypted(&path);
                Ok(VaultMeta {
                    user_id: r.get(0)?,
                    vault_path: path,
                    kek_mode: r.get(2)?,
                    wrapped_dek: r.get(3)?,
                    kek_salt: r.get(4)?,
                    dek_fingerprint: r.get(5)?,
                    auto_lock_minutes: r.get(6)?,
                    db_encrypted: enc,
                    recovery_wrapped_dek: r.get(8)?,
                    recovery_salt: r.get(9)?,
                    recovery_fingerprint: r.get(10)?,
                    recovery_created_at: r.get(11)?,
                })
            },
        )
        .ok()
}

fn new_vault_file_path(primary_db: &Path, user_id: i64) -> AppResult<PathBuf> {
    let base_dir = primary_db
        .parent()
        .unwrap_or_else(|| Path::new("data"))
        .join("vaults");
    fs::create_dir_all(&base_dir)
        .map_err(|e| AppError::internal(format!("Failed creating vaults directory: {e}")))?;
    harden_dir_permissions(&base_dir);
    let mut r = [0u8; 4];
    rand::rngs::OsRng.fill_bytes(&mut r);
    Ok(base_dir.join(format!("user-{user_id}-{}.sqlite", hex::encode(r))))
}

/// Allocates and initializes a **SQLCipher-encrypted** isolated vault file for a new user.
/// Refuses silent takeover if `is_first_user` is true but `primary_db` already contains unlinked financial data.
/// Returns `(VaultMeta, unlocked DEK Keyring, one-time offline recovery_key)`.
pub fn provision_user_vault(
    auth_conn: &Connection,
    primary_db: &Path,
    system_kr: &Keyring,
    user_id: i64,
    is_first_user: bool,
    kek_mode: &str,
    password: &str,
    byok_key: Option<&str>,
) -> AppResult<(VaultMeta, Keyring, String)> {
    let mode = match kek_mode {
        "password" | "byok" | "managed" => kek_mode,
        _ => return Err(AppError::bad_request("kek_mode must be managed, password, or byok")),
    };

    if is_first_user && has_existing_financial_data(primary_db) {
        return Err(AppError::new(
            axum::http::StatusCode::CONFLICT,
            "Existing unlinked ledger data was detected in the database. Refusing silent takeover — restore your original account backup or remove the old database first.",
        ));
    }

    // Random 256-bit DEK used BOTH as the SQLCipher page key and envelope DEK.
    let mut dek_raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut dek_raw);
    let dek_kr = Keyring::from_raw(dek_raw, &format!("vault-{mode}"));
    let dek_hex = Zeroizing::new(hex::encode(dek_raw));

    let vault_path = new_vault_file_path(primary_db, user_id)?;
    initialize_encrypted(&vault_path, &dek_hex)?;

    let (kek_salt, wrapped_dek) = match mode {
        "managed" => (String::new(), wrap_dek_with_kek(&dek_raw, system_kr, user_id)?),
        "password" => {
            let salt = generate_salt_b64();
            let kek = derive_kek_from_secret(password, &salt)?;
            let kek_kr = Keyring::from_raw(kek, "kek-password");
            (salt, wrap_dek_with_kek(&dek_raw, &kek_kr, user_id)?)
        }
        "byok" => {
            let raw_key = byok_key
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::bad_request("A 64-character hex BYOK key is required"))?;
            let kek = parse_byok_hex(raw_key)?;
            let kek_kr = Keyring::from_raw(kek, "kek-byok");
            (String::new(), wrap_dek_with_kek(&dek_raw, &kek_kr, user_id)?)
        }
        _ => unreachable!(),
    };

    let (recovery_key, rec_salt, rec_wrapped, rec_fp) =
        wrap_dek_with_recovery(&dek_raw, user_id)?;
    let rec_created = chrono::Utc::now().to_rfc3339();
    let fp = dek_kr.key_fingerprint.clone();

    auth_conn.execute(
        "INSERT OR REPLACE INTO user_vaults(
            user_id, vault_path, kek_mode, wrapped_dek, kek_salt, dek_fingerprint, auto_lock_minutes,
            db_encrypted, recovery_wrapped_dek, recovery_salt, recovery_fingerprint, recovery_created_at
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0, 1, ?7, ?8, ?9, ?10)",
        params![
            user_id,
            vault_path.display().to_string(),
            mode,
            wrapped_dek,
            kek_salt,
            fp,
            rec_wrapped,
            rec_salt,
            rec_fp,
            rec_created
        ],
    )?;

    Ok((
        VaultMeta {
            user_id,
            vault_path,
            kek_mode: mode.to_string(),
            wrapped_dek,
            kek_salt,
            dek_fingerprint: fp,
            auto_lock_minutes: 0,
            db_encrypted: true,
            recovery_wrapped_dek: rec_wrapped,
            recovery_salt: rec_salt,
            recovery_fingerprint: rec_fp,
            recovery_created_at: rec_created,
        },
        dek_kr,
        recovery_key,
    ))
}

fn table_count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap_or(0)
}

/// Losslessly migrates an existing unencrypted vault (including legacy single-DB `finance-os.sqlite`)
/// into a dedicated **SQLCipher AES-256** vault file, verifies row counts and unkeyed-open failure,
/// generates a fresh offline Recovery Key, and scrubs financial tables from the auth DB.
pub fn migrate_vault_to_sqlcipher(
    auth_conn: &Connection,
    primary_db: &Path,
    meta: &VaultMeta,
    unlocked_dek: &Keyring,
    system_kr: &Keyring,
    new_mode: Option<&str>,
    new_password: Option<&str>,
    new_byok_key: Option<&str>,
) -> AppResult<(MigrationReport, Keyring)> {
    if meta.db_encrypted && is_sqlite_encrypted(&meta.vault_path) {
        return Err(AppError::bad_request("Vault database is already SQLCipher-encrypted"));
    }
    let target_mode = new_mode.unwrap_or(&meta.kek_mode);
    match target_mode {
        "managed" | "password" | "byok" => {}
        _ => return Err(AppError::bad_request("kek_mode must be managed, password, or byok")),
    }
    if target_mode == "password" && new_password.map(|s| s.len() < 8).unwrap_or(true) {
        return Err(AppError::bad_request(
            "Enter your password (min 8 chars) to protect the encrypted vault",
        ));
    }
    if target_mode == "byok" && new_byok_key.map(|s| s.trim().is_empty()).unwrap_or(true) {
        return Err(AppError::bad_request("A 64-character hex BYOK key is required"));
    }

    let src_path = meta.vault_path.clone();
    // 1. Write restrictive safety backup BEFORE touching anything.
    let ts = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let backup_path = src_path.with_extension(format!("sqlite.pre-sqlcipher-{ts}.bak"));
    fs::copy(&src_path, &backup_path)
        .map_err(|e| AppError::internal(format!("Failed creating pre-encryption backup: {e}")))?;
    harden_db_permissions(&backup_path);

    // 2. Capture source counts.
    let (src_accts, src_txs, src_cats, src_pos) = {
        let sc = open_connection(&src_path)?;
        (
            table_count(&sc, "accounts"),
            table_count(&sc, "transactions"),
            table_count(&sc, "categories"),
            table_count(&sc, "portfolio_positions"),
        )
    };

    // 3. Export plaintext DB -> SQLCipher vault encrypted with the user's DEK.
    let dek_bytes = unlocked_dek.raw_bytes();
    let dek_hex = Zeroizing::new(hex::encode(&*dek_bytes));
    let new_path = new_vault_file_path(primary_db, meta.user_id)?;
    export_plaintext_to_sqlcipher(&src_path, &new_path, &dek_hex)?;

    // 4. Drop auth-only tables inside the encrypted vault, re-seal any legacy `.master.key`
    //    integration credentials under the user's DEK, and verify counts.
    let (dst_accts, dst_txs, dst_cats, dst_pos) = {
        let dc = open_encrypted_connection(&new_path, &dek_hex)?;
        drop_auth_tables(&dc)?;
        let _ = crate::integrations::reencrypt_legacy_vault_secrets(&dc, system_kr, unlocked_dek);
        (
            table_count(&dc, "accounts"),
            table_count(&dc, "transactions"),
            table_count(&dc, "categories"),
            table_count(&dc, "portfolio_positions"),
        )
    };
    if (src_accts, src_txs, src_cats, src_pos) != (dst_accts, dst_txs, dst_cats, dst_pos) {
        let _ = fs::remove_file(&new_path);
        return Err(AppError::internal(format!(
            "Migration count mismatch: src=({src_accts},{src_txs},{src_cats},{src_pos}) dst=({dst_accts},{dst_txs},{dst_cats},{dst_pos})"
        )));
    }

    // 5. Sanity-check that opening WITHOUT the key fails!
    if !is_sqlite_encrypted(&new_path) {
        let _ = fs::remove_file(&new_path);
        return Err(AppError::internal("Encrypted vault header check failed"));
    }
    if let Ok(unkeyed) = Connection::open(&new_path) {
        if unkeyed
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .is_ok()
        {
            let _ = fs::remove_file(&new_path);
            return Err(AppError::internal("SQLCipher verification failed — file readable without key"));
        }
    }

    // 6. Re-wrap DEK under target KEK mode + generate fresh offline Recovery Key.
    let (kek_salt, wrapped_dek) = match target_mode {
        "managed" => (String::new(), wrap_dek_with_kek(&dek_bytes, system_kr, meta.user_id)?),
        "password" => {
            let pw = new_password.unwrap();
            let salt = generate_salt_b64();
            let kek = derive_kek_from_secret(pw, &salt)?;
            let kek_kr = Keyring::from_raw(kek, "kek-password");
            (salt, wrap_dek_with_kek(&dek_bytes, &kek_kr, meta.user_id)?)
        }
        "byok" => {
            let kek = parse_byok_hex(new_byok_key.unwrap())?;
            let kek_kr = Keyring::from_raw(kek, "kek-byok");
            (String::new(), wrap_dek_with_kek(&dek_bytes, &kek_kr, meta.user_id)?)
        }
        _ => unreachable!(),
    };
    let (recovery_key, rec_salt, rec_wrapped, rec_fp) =
        wrap_dek_with_recovery(&dek_bytes, meta.user_id)?;
    let rec_created = chrono::Utc::now().to_rfc3339();

    auth_conn.execute(
        "UPDATE user_vaults
         SET vault_path = ?1, kek_mode = ?2, wrapped_dek = ?3, kek_salt = ?4,
             db_encrypted = 1,
             recovery_wrapped_dek = ?5, recovery_salt = ?6, recovery_fingerprint = ?7, recovery_created_at = ?8,
             updated_at = CURRENT_TIMESTAMP
         WHERE user_id = ?9",
        params![
            new_path.display().to_string(),
            target_mode,
            wrapped_dek,
            kek_salt,
            rec_wrapped,
            rec_salt,
            rec_fp,
            rec_created,
            meta.user_id
        ],
    )?;

    // 7. Scrub plaintext financial tables from auth DB if migrating out of primary_db!
    if src_path == primary_db {
        scrub_financial_tables(auth_conn)?;
        harden_db_permissions(primary_db);
    }

    Ok((
        MigrationReport {
            vault_path: new_path,
            kek_mode: target_mode.to_string(),
            dek_fingerprint: meta.dek_fingerprint.clone(),
            recovery_key,
            recovery_fingerprint: rec_fp,
            backup_path: Some(backup_path),
            accounts: dst_accts,
            transactions: dst_txs,
            categories: dst_cats,
            portfolio_positions: dst_pos,
        },
        unlocked_dek.clone(),
    ))
}

pub fn unwrap_user_dek(
    meta: &VaultMeta,
    system_kr: &Keyring,
    password: Option<&str>,
    byok_key: Option<&str>,
) -> AppResult<Keyring> {
    match meta.kek_mode.as_str() {
        "managed" => unwrap_dek_with_kek(&meta.wrapped_dek, system_kr, meta.user_id),
        "password" => {
            let pw = password
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::unauthorized("Password required to unlock vault"))?;
            let kek = derive_kek_from_secret(pw, &meta.kek_salt)?;
            let kek_kr = Keyring::from_raw(kek, "kek-password");
            unwrap_dek_with_kek(&meta.wrapped_dek, &kek_kr, meta.user_id)
        }
        "byok" => {
            let key = byok_key
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::unauthorized("BYOK 256-bit key required to unlock vault"))?;
            let kek = parse_byok_hex(key)?;
            let kek_kr = Keyring::from_raw(kek, "kek-byok");
            unwrap_dek_with_kek(&meta.wrapped_dek, &kek_kr, meta.user_id)
        }
        _ => Err(AppError::internal("Unsupported vault KEK mode")),
    }
}

/// Re-wraps the existing DEK under a new KEK without re-encrypting any database rows.
pub fn rotate_user_kek(
    auth_conn: &Connection,
    meta: &VaultMeta,
    unlocked_dek: &Keyring,
    system_kr: &Keyring,
    new_mode: &str,
    new_password: Option<&str>,
    new_byok_key: Option<&str>,
) -> AppResult<String> {
    let dek_bytes = unlocked_dek.raw_bytes();
    let (kek_salt, wrapped_dek) = match new_mode {
        "managed" => (String::new(), wrap_dek_with_kek(&dek_bytes, system_kr, meta.user_id)?),
        "password" => {
            let pw = new_password
                .filter(|s| s.len() >= 8)
                .ok_or_else(|| AppError::bad_request("Password (min 8 chars) is required"))?;
            let salt = generate_salt_b64();
            let kek = derive_kek_from_secret(pw, &salt)?;
            let kek_kr = Keyring::from_raw(kek, "kek-password");
            (salt, wrap_dek_with_kek(&dek_bytes, &kek_kr, meta.user_id)?)
        }
        "byok" => {
            let k = new_byok_key
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::bad_request("A 64-character hex BYOK key is required"))?;
            let kek = parse_byok_hex(k)?;
            let kek_kr = Keyring::from_raw(kek, "kek-byok");
            (String::new(), wrap_dek_with_kek(&dek_bytes, &kek_kr, meta.user_id)?)
        }
        _ => return Err(AppError::bad_request("kek_mode must be managed, password, or byok")),
    };
    auth_conn.execute(
        "UPDATE user_vaults SET kek_mode = ?1, wrapped_dek = ?2, kek_salt = ?3, updated_at = CURRENT_TIMESTAMP WHERE user_id = ?4",
        params![new_mode, wrapped_dek, kek_salt, meta.user_id],
    )?;
    Ok(new_mode.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::initialize;
    use tempfile::tempdir;

    #[test]
    fn envelope_byok_wrap_unwrap_and_zero_rewrite_rotate() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("auth.sqlite");
        let key_path = dir.path().join(".master.key");
        initialize(&db_path).unwrap();
        let sys_kr = Keyring::load_or_init(None, None, &key_path).unwrap();
        let conn = open_connection(&db_path).unwrap();

        conn.execute(
            "INSERT INTO users(username, password_hash) VALUES ('alice', '$argon2id$stub')",
            [],
        )
        .unwrap();
        let uid = conn.last_insert_rowid();
        let byok_a = generate_random_dek_hex();
        let byok_b = generate_random_dek_hex();

        let (meta, dek, rk) =
            provision_user_vault(&conn, &db_path, &sys_kr, uid, false, "byok", "", Some(&byok_a))
                .unwrap();
        assert!(meta.vault_path.exists());
        assert_ne!(meta.vault_path, db_path);
        assert!(meta.db_encrypted);
        assert!(is_sqlite_encrypted(&meta.vault_path));
        assert!(rk.starts_with(RECOVERY_KEY_PREFIX));

        // Opening SQLCipher vault without key MUST fail!
        let unkeyed = Connection::open(&meta.vault_path).unwrap();
        assert!(unkeyed
            .query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get::<_, i64>(0))
            .is_err());

        // Encrypt a secret with the user's DEK
        let ct = dek.encrypt("bank-secret-123", "test:col:1").unwrap();

        // Wrong BYOK key fails
        assert!(unwrap_user_dek(&meta, &sys_kr, None, Some(&byok_b)).is_err());
        // Correct BYOK key unlocks exact same DEK
        let unlocked = unwrap_user_dek(&meta, &sys_kr, None, Some(&byok_a)).unwrap();
        assert_eq!(unlocked.decrypt(&ct, "test:col:1").unwrap().as_str(), "bank-secret-123");

        // Recovery key unlocks the exact same DEK and works even with whitespace/lowercase!
        let unlocked_rk = unwrap_dek_with_recovery(&meta, &rk.to_lowercase()).unwrap();
        assert_eq!(unlocked_rk.decrypt(&ct, "test:col:1").unwrap().as_str(), "bank-secret-123");
        assert!(!verify_recovery_key(&meta, &generate_recovery_key()));

        // Rotate Recovery Key: old stops working, new works!
        let (rk2, fp2) = rotate_recovery_key(&conn, &meta, &unlocked).unwrap();
        let meta_rk = load_vault_meta(&conn, uid).unwrap();
        assert_eq!(meta_rk.recovery_fingerprint, fp2);
        assert!(unwrap_dek_with_recovery(&meta_rk, &rk).is_err());
        assert!(unwrap_dek_with_recovery(&meta_rk, &rk2).is_ok());

        // Rotate BYOK A -> BYOK B without re-encrypting the secret!
        rotate_user_kek(&conn, &meta_rk, &unlocked, &sys_kr, "byok", None, Some(&byok_b)).unwrap();
        let meta2 = load_vault_meta(&conn, uid).unwrap();
        assert!(unwrap_user_dek(&meta2, &sys_kr, None, Some(&byok_a)).is_err());
        let unlocked_b = unwrap_user_dek(&meta2, &sys_kr, None, Some(&byok_b)).unwrap();
        assert_eq!(unlocked_b.decrypt(&ct, "test:col:1").unwrap().as_str(), "bank-secret-123");
    }

    #[test]
    fn migrate_plaintext_to_sqlcipher_preserves_data_and_blocks_takeover() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("finance-os.sqlite");
        let key_path = dir.path().join(".master.key");
        initialize(&db_path).unwrap();
        let sys_kr = Keyring::load_or_init(None, None, &key_path).unwrap();
        let conn = open_connection(&db_path).unwrap();

        conn.execute(
            "INSERT INTO accounts(id, provider, external_id, name, currency) VALUES ('acc1', 'manual', 'm1', 'Checking', 'EUR')",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO transactions(account_id, external_id, booked_at, merchant_name, amount, currency) VALUES ('acc1', 't1', '2026-12-01', 'Albert Heijn', -42.5, 'EUR')",
            [],
        )
        .unwrap();
        // Legacy integration credentials encrypted with `.master.key` (sys_kr)
        let leg_app = sys_kr.encrypt("eb-app-id-123", "integration_credentials:application_id:enablebanking").unwrap();
        let leg_pem = sys_kr.encrypt("-----BEGIN PRIVATE KEY-----\nTEST\n-----END PRIVATE KEY-----", "integration_credentials:private_key_pem:enablebanking").unwrap();
        conn.execute(
            "INSERT INTO integration_credentials(provider, application_id, private_key_pem) VALUES ('enablebanking', ?1, ?2)",
            params![leg_app, leg_pem],
        )
        .unwrap();

        // Silent first-user takeover on populated plaintext DB MUST be rejected!
        conn.execute(
            "INSERT INTO users(username, password_hash) VALUES ('bob', '$argon2id$stub')",
            [],
        )
        .unwrap();
        let uid = conn.last_insert_rowid();
        assert!(provision_user_vault(&conn, &db_path, &sys_kr, uid, true, "password", "StrongPass!1", None).is_err());

        // Simulate legacy user_vaults row pointing at plaintext finance-os.sqlite
        let mut dek_raw = [0u8; 32];
        rand::rngs::OsRng.fill_bytes(&mut dek_raw);
        let dek = Keyring::from_raw(dek_raw, "legacy-dek");
        let wrapped = wrap_dek_with_kek(&dek_raw, &sys_kr, uid).unwrap();
        conn.execute(
            "INSERT INTO user_vaults(user_id, vault_path, kek_mode, wrapped_dek, kek_salt, dek_fingerprint, db_encrypted)
             VALUES (?1, ?2, 'managed', ?3, '', ?4, 0)",
            params![uid, db_path.display().to_string(), wrapped, dek.key_fingerprint],
        )
        .unwrap();

        let meta = load_vault_meta(&conn, uid).unwrap();
        assert!(!meta.db_encrypted);

        let (report, _dek_out) = migrate_vault_to_sqlcipher(
            &conn,
            &db_path,
            &meta,
            &dek,
            &sys_kr,
            Some("password"),
            Some("NewStrongPass!9"),
            None,
        )
        .unwrap();
        assert_eq!(report.transactions, 1);
        assert_eq!(report.accounts, 1);
        assert!(is_sqlite_encrypted(&report.vault_path));
        assert!(report.backup_path.unwrap().exists());

        // Auth DB financial tables MUST be scrubbed!
        assert!(!has_existing_financial_data(&db_path));

        // Encrypted vault MUST NOT open without key, MUST open with DEK!
        let unkeyed = Connection::open(&report.vault_path).unwrap();
        assert!(unkeyed.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get::<_, i64>(0)).is_err());
        let enc_conn = open_encrypted_connection(&report.vault_path, &keyring_to_dek_hex(&dek)).unwrap();
        let merchant: String = enc_conn.query_row("SELECT merchant_name FROM transactions LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(merchant, "Albert Heijn");
        // Legacy integration credentials MUST now decrypt cleanly under the user's DEK (no longer requiring `.master.key`)!
        let eb_creds = crate::integrations::load_enable_banking_creds(&enc_conn, &dek).unwrap();
        assert_eq!(eb_creds.app_id.as_str(), "eb-app-id-123");

        // Recovery key unlocks the migrated vault DEK!
        let meta_after = load_vault_meta(&conn, uid).unwrap();
        assert!(meta_after.db_encrypted);
        assert!(unwrap_user_dek(&meta_after, &sys_kr, Some("NewStrongPass!9"), None).is_ok());
        assert!(unwrap_dek_with_recovery(&meta_after, &report.recovery_key).is_ok());
    }
}
