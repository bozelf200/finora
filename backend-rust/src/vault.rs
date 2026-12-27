use crate::crypto::{sha256_hex, Keyring};
use crate::db::{harden_db_permissions, initialize};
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
}

pub fn generate_random_dek_hex() -> String {
    let mut raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut raw);
    hex::encode(raw)
}

pub fn parse_byok_hex(input: &str) -> AppResult<[u8; 32]> {
    let clean: String = input.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if clean.len() != 64 {
        return Err(AppError::bad_request(
            "BYOK key must be a 64-character hex string (256-bit key)",
        ));
    }
    let bytes = hex::decode(&clean).map_err(|_| AppError::bad_request("BYOK key must contain valid hex characters"))?;
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Ok(arr)
}

fn derive_kek_from_password(password: &str, salt_b64: &str) -> AppResult<[u8; 32]> {
    let salt = B64
        .decode(salt_b64)
        .map_err(|_| AppError::internal("Invalid KEK salt"))?;
    let params = Params::new(32 * 1024, 2, 1, Some(32))
        .map_err(|_| AppError::internal("Argon2 params error"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; 32]);
    argon2
        .hash_password_into(password.as_bytes(), &salt, &mut *out)
        .map_err(|_| AppError::internal("KEK derivation failed"))?;
    Ok(*out)
}

fn generate_salt_b64() -> String {
    let mut salt = [0u8; 16];
    rand::rngs::OsRng.fill_bytes(&mut salt);
    B64.encode(salt)
}

fn wrap_dek_with_kek(dek_bytes: &[u8; 32], kek_kr: &Keyring, user_id: i64) -> AppResult<String> {
    let dek_hex = Zeroizing::new(hex::encode(dek_bytes));
    let aad = format!("user_vaults:dek:{user_id}");
    kek_kr.encrypt(&dek_hex, &aad).map_err(AppError::internal)
}

fn unwrap_dek_with_kek(wrapped: &str, kek_kr: &Keyring, user_id: i64) -> AppResult<Keyring> {
    let aad = format!("user_vaults:dek:{user_id}");
    let dek_hex = kek_kr
        .decrypt(wrapped, &aad)
        .map_err(|_| AppError::unauthorized("Invalid vault key or password"))?;
    let bytes = hex::decode(dek_hex.trim()).map_err(|_| AppError::internal("Corrupted DEK payload"))?;
    if bytes.len() != 32 {
        return Err(AppError::internal("Invalid DEK length"));
    }
    let mut arr = [0u8; 32];
    arr.copy_from_slice(&bytes);
    Ok(Keyring::from_raw(arr, "envelope-dek"))
}

pub fn load_vault_meta(auth_conn: &Connection, user_id: i64) -> Option<VaultMeta> {
    auth_conn
        .query_row(
            "SELECT user_id, vault_path, kek_mode, wrapped_dek, kek_salt, dek_fingerprint, auto_lock_minutes
             FROM user_vaults WHERE user_id = ?1",
            [user_id],
            |r| {
                Ok(VaultMeta {
                    user_id: r.get(0)?,
                    vault_path: PathBuf::from(r.get::<_, String>(1)?),
                    kek_mode: r.get(2)?,
                    wrapped_dek: r.get(3)?,
                    kek_salt: r.get(4)?,
                    dek_fingerprint: r.get(5)?,
                    auto_lock_minutes: r.get(6)?,
                })
            },
        )
        .ok()
}

/// Allocates and initializes an isolated SQLite vault file for a new user.
/// For the very first user on an existing populated DB, links to `primary_db` to preserve all existing data.
pub fn provision_user_vault(
    auth_conn: &Connection,
    primary_db: &Path,
    system_kr: &Keyring,
    user_id: i64,
    is_first_user: bool,
    kek_mode: &str,
    password: &str,
    byok_key: Option<&str>,
) -> AppResult<(VaultMeta, Keyring)> {
    let mode = match kek_mode {
        "password" | "byok" | "managed" => kek_mode,
        _ => return Err(AppError::bad_request("kek_mode must be managed, password, or byok")),
    };

    let vault_path = if is_first_user {
        primary_db.to_path_buf()
    } else {
        let base_dir = primary_db
            .parent()
            .unwrap_or_else(|| Path::new("data"))
            .join("vaults");
        fs::create_dir_all(&base_dir)
            .map_err(|e| AppError::internal(format!("Failed creating vaults directory: {e}")))?;
        let mut r = [0u8; 4];
        rand::rngs::OsRng.fill_bytes(&mut r);
        let p = base_dir.join(format!("user-{user_id}-{}.sqlite", hex::encode(r)));
        initialize(&p)?;
        harden_db_permissions(&p);
        p
    };

    // Random 256-bit DEK for this user's vault.
    let mut dek_raw = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut dek_raw);
    let dek_kr = Keyring::from_raw(dek_raw, &format!("vault-{mode}"));

    let (kek_salt, wrapped_dek) = match mode {
        "managed" => (String::new(), wrap_dek_with_kek(&dek_raw, system_kr, user_id)?),
        "password" => {
            let salt = generate_salt_b64();
            let kek = derive_kek_from_password(password, &salt)?;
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

    let fp = dek_kr.key_fingerprint.clone();
    auth_conn.execute(
        "INSERT OR REPLACE INTO user_vaults(user_id, vault_path, kek_mode, wrapped_dek, kek_salt, dek_fingerprint, auto_lock_minutes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
        params![user_id, vault_path.display().to_string(), mode, wrapped_dek, kek_salt, fp],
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
        },
        dek_kr,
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
            let kek = derive_kek_from_password(pw, &meta.kek_salt)?;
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
            let kek = derive_kek_from_password(pw, &salt)?;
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
    use tempfile::tempdir;

    #[test]
    fn envelope_byok_wrap_unwrap_and_zero_rewrite_rotate() {
        let dir = tempdir().unwrap();
        let db_path = dir.path().join("auth.sqlite");
        let key_path = dir.path().join(".master.key");
        initialize(&db_path).unwrap();
        let sys_kr = Keyring::load_or_init(None, None, &key_path).unwrap();
        let conn = crate::db::open_connection(&db_path).unwrap();

        conn.execute(
            "INSERT INTO users(username, password_hash) VALUES ('alice', '$argon2id$stub')",
            [],
        )
        .unwrap();
        let uid = conn.last_insert_rowid();
        let byok_a = generate_random_dek_hex();
        let byok_b = generate_random_dek_hex();

        let (meta, dek) = provision_user_vault(&conn, &db_path, &sys_kr, uid, false, "byok", "", Some(&byok_a)).unwrap();
        assert!(meta.vault_path.exists());
        assert_ne!(meta.vault_path, db_path);

        // Encrypt a secret with the user's DEK
        let ct = dek.encrypt("bank-secret-123", "test:col:1").unwrap();

        // Wrong BYOK key fails
        assert!(unwrap_user_dek(&meta, &sys_kr, None, Some(&byok_b)).is_err());
        // Correct BYOK key unlocks exact same DEK
        let unlocked = unwrap_user_dek(&meta, &sys_kr, None, Some(&byok_a)).unwrap();
        assert_eq!(unlocked.decrypt(&ct, "test:col:1").unwrap().as_str(), "bank-secret-123");

        // Rotate BYOK A -> BYOK B without re-encrypting the secret!
        rotate_user_kek(&conn, &meta, &unlocked, &sys_kr, "byok", None, Some(&byok_b)).unwrap();
        let meta2 = load_vault_meta(&conn, uid).unwrap();
        assert!(unwrap_user_dek(&meta2, &sys_kr, None, Some(&byok_a)).is_err());
        let unlocked_b = unwrap_user_dek(&meta2, &sys_kr, None, Some(&byok_b)).unwrap();
        assert_eq!(unlocked_b.decrypt(&ct, "test:col:1").unwrap().as_str(), "bank-secret-123");
    }
}
