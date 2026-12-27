use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use zeroize::Zeroizing;

pub const ENC_PREFIX: &str = "enc:v1:";
const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const SALT_LEN: usize = 16;

/// Holds the 256-bit master encryption key in zeroizing memory.
#[derive(Clone)]
pub struct Keyring {
    master: Zeroizing<[u8; KEY_LEN]>,
    pub key_source: String,
    pub key_fingerprint: String,
}

impl Keyring {
    pub fn from_raw(key: [u8; KEY_LEN], source: &str) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(key);
        let fp = hex::encode(hasher.finalize());
        Self {
            master: Zeroizing::new(key),
            key_source: source.to_string(),
            key_fingerprint: fp[..12].to_string(),
        }
    }

    pub fn raw_bytes(&self) -> Zeroizing<[u8; KEY_LEN]> {
        self.master.clone()
    }

    /// Loads the master key using strict priority:
    /// 1) `FINANCE_MASTER_KEY` (hex or base64, 32 bytes)
    /// 2) `FINANCE_PASSPHRASE` + salt persisted beside master key file (Argon2id)
    /// 3) Existing key file on disk (`0600`)
    /// 4) Auto-generated CSPRNG key persisted with `0600` POSIX permissions
    pub fn load_or_init(
        master_key_env: Option<&str>,
        passphrase_env: Option<&str>,
        key_file: &Path,
    ) -> Result<Self, String> {
        if let Some(raw) = master_key_env {
            let key = decode_32_byte_key(raw.trim())?;
            return Ok(Self::from_raw(*key, "env:FINANCE_MASTER_KEY"));
        }

        if let Some(pass) = passphrase_env {
            let salt_path = key_file.with_extension("salt");
            let salt = if salt_path.exists() {
                let s = fs::read_to_string(&salt_path)
                    .map_err(|e| format!("failed reading salt file: {e}"))?;
                let bytes = hex::decode(s.trim()).map_err(|_| "invalid salt file encoding")?;
                if bytes.len() != SALT_LEN {
                    return Err("salt file has unexpected length".into());
                }
                bytes
            } else {
                let mut salt = vec![0u8; SALT_LEN];
                OsRng.fill_bytes(&mut salt);
                write_secret_file(&salt_path, hex::encode(&salt).as_bytes())?;
                salt
            };
            let key = derive_key_argon2id(pass.as_bytes(), &salt)?;
            return Ok(Self::from_raw(*key, "env:FINANCE_PASSPHRASE+argon2id"));
        }

        if key_file.exists() {
            let content = fs::read_to_string(key_file)
                .map_err(|e| format!("failed reading master key file: {e}"))?;
            let key = decode_32_byte_key(content.trim())?;
            return Ok(Self::from_raw(*key, "file"));
        }

        let mut key = Zeroizing::new([0u8; KEY_LEN]);
        OsRng.fill_bytes(&mut *key);
        write_secret_file(key_file, hex::encode(*key).as_bytes())?;
        Ok(Self::from_raw(*key, "file:generated"))
    }

    /// Encrypts plaintext using AES-256-GCM bound to Associated Data (AAD = `table:column:row_id`).
    pub fn encrypt(&self, plaintext: &str, aad: &str) -> Result<String, String> {
        let cipher = Aes256Gcm::new_from_slice(&*self.master)
            .map_err(|_| "failed initializing AES-256-GCM cipher")?;
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = cipher
            .encrypt(
                nonce,
                Payload {
                    msg: plaintext.as_bytes(),
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "encryption failed")?;
        let mut combined = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        combined.extend_from_slice(&nonce_bytes);
        combined.extend_from_slice(&ciphertext);
        Ok(format!("{ENC_PREFIX}{}", B64.encode(combined)))
    }

    /// Decrypts `enc:v1:...` values verifying AAD. Returns plaintext directly for legacy unencrypted rows.
    pub fn decrypt(&self, stored: &str, aad: &str) -> Result<Zeroizing<String>, String> {
        if !stored.starts_with(ENC_PREFIX) {
            return Ok(Zeroizing::new(stored.to_string()));
        }
        let encoded = &stored[ENC_PREFIX.len()..];
        let combined = B64
            .decode(encoded)
            .map_err(|_| "corrupt encrypted field encoding")?;
        if combined.len() <= NONCE_LEN {
            return Err("encrypted field truncated".into());
        }
        let (nonce_bytes, ct) = combined.split_at(NONCE_LEN);
        let cipher = Aes256Gcm::new_from_slice(&*self.master)
            .map_err(|_| "failed initializing AES-256-GCM cipher")?;
        let plaintext = cipher
            .decrypt(
                Nonce::from_slice(nonce_bytes),
                Payload {
                    msg: ct,
                    aad: aad.as_bytes(),
                },
            )
            .map_err(|_| "decryption failed (wrong master key or tampered data)")?;
        String::from_utf8(plaintext)
            .map(Zeroizing::new)
            .map_err(|_| "decrypted payload is not valid UTF-8".into())
    }
}

/// Encrypted portable backup envelope (`.fosbak`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedBackupEnvelope {
    pub magic: String,
    pub version: u32,
    pub kdf: String,
    pub cipher: String,
    pub salt_b64: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub sha256_plaintext: String,
    pub created_at: String,
}

pub fn encrypt_backup_bytes(plaintext: &[u8], passphrase: &str) -> Result<EncryptedBackupEnvelope, String> {
    if passphrase.len() < 8 {
        return Err("Backup passphrase must be at least 8 characters".into());
    }
    let mut salt = [0u8; SALT_LEN];
    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut salt);
    OsRng.fill_bytes(&mut nonce_bytes);

    let key = derive_key_argon2id(passphrase.as_bytes(), &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| "cipher init error")?;
    let aad = b"finance-os-backup-v1";
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload { msg: plaintext, aad },
        )
        .map_err(|_| "backup encryption failed")?;

    let mut hasher = Sha256::new();
    hasher.update(plaintext);
    Ok(EncryptedBackupEnvelope {
        magic: "FINANCE_OS_BACKUP".into(),
        version: 1,
        kdf: "argon2id(m=65536,t=3,p=1)".into(),
        cipher: "aes-256-gcm".into(),
        salt_b64: B64.encode(salt),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ct),
        sha256_plaintext: hex::encode(hasher.finalize()),
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

pub fn decrypt_backup_bytes(
    env: &EncryptedBackupEnvelope,
    passphrase: &str,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if env.magic != "FINANCE_OS_BACKUP" || env.version != 1 {
        return Err("Unsupported backup envelope format".into());
    }
    let salt = B64.decode(&env.salt_b64).map_err(|_| "Invalid backup salt")?;
    let nonce_bytes = B64.decode(&env.nonce_b64).map_err(|_| "Invalid backup nonce")?;
    let ct = B64
        .decode(&env.ciphertext_b64)
        .map_err(|_| "Invalid backup ciphertext")?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err("Invalid backup nonce length".into());
    }
    let key = derive_key_argon2id(passphrase.as_bytes(), &salt)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| "cipher init error")?;
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload {
                msg: &ct,
                aad: b"finance-os-backup-v1",
            },
        )
        .map_err(|_| "Wrong passphrase or backup file has been tampered with")?;
    let mut hasher = Sha256::new();
    hasher.update(&plaintext);
    let actual_hash = hex::encode(hasher.finalize());
    if actual_hash != env.sha256_plaintext {
        return Err("Backup checksum verification failed".into());
    }
    Ok(Zeroizing::new(plaintext))
}

pub fn derive_key_argon2id(password: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; KEY_LEN]>, String> {
    let params = Params::new(65536, 3, 1, Some(KEY_LEN))
        .map_err(|e| format!("argon2 params error: {e}"))?;
    let argon2 = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    argon2
        .hash_password_into(password, salt, &mut *out)
        .map_err(|e| format!("argon2 derivation failed: {e}"))?;
    Ok(out)
}

pub fn mask_secret(value: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 4 {
        return "••••".into();
    }
    let tail: String = chars[chars.len() - 4..].iter().collect();
    format!("••••••{tail}")
}

/// Constant-time byte comparison for API tokens to prevent timing attacks.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub fn sha256_hex(input: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(input.as_bytes());
    hex::encode(hasher.finalize())
}

fn decode_32_byte_key(raw: &str) -> Result<Zeroizing<[u8; KEY_LEN]>, String> {
    let bytes = if raw.len() == 64 {
        hex::decode(raw).map_err(|_| "FINANCE_MASTER_KEY hex is invalid")?
    } else {
        B64.decode(raw)
            .map_err(|_| "FINANCE_MASTER_KEY must be 64 hex chars or base64 encoding 32 bytes")?
    };
    if bytes.len() != KEY_LEN {
        return Err(format!("Master key must be exactly {KEY_LEN} bytes"));
    }
    let mut out = Zeroizing::new([0u8; KEY_LEN]);
    out.copy_from_slice(&bytes);
    Ok(out)
}

fn write_secret_file(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("failed creating key dir: {e}"))?;
    }
    fs::write(path, data).map_err(|e| format!("failed writing secret file: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let perms = fs::Permissions::from_mode(0o600);
        let _ = fs::set_permissions(path, perms);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aead_roundtrip_and_aad_binding() {
        let kr = Keyring::from_raw([7u8; 32], "test");
        let ct = kr.encrypt("super-secret-api-key", "ai:api_key:openai").unwrap();
        assert!(ct.starts_with(ENC_PREFIX));
        assert!(!ct.contains("super-secret"));
        let pt = kr.decrypt(&ct, "ai:api_key:openai").unwrap();
        assert_eq!(pt.as_str(), "super-secret-api-key");
        // Tampered AAD must fail decryption!
        assert!(kr.decrypt(&ct, "ai:api_key:gemini").is_err());
    }

    #[test]
    fn backup_envelope_roundtrip_and_wrong_passphrase() {
        let data = b"sqlite-binary-payload-example";
        let env = encrypt_backup_bytes(data, "correct-horse-battery").unwrap();
        let dec = decrypt_backup_bytes(&env, "correct-horse-battery").unwrap();
        assert_eq!(&dec[..], data);
        assert!(decrypt_backup_bytes(&env, "wrong-password").is_err());
    }

    #[test]
    fn mask_and_constant_time() {
        assert_eq!(mask_secret("sk-proj-1234569f2a"), "••••••9f2a");
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
    }
}
