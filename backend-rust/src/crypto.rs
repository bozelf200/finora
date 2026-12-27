use aes_gcm::{
    aead::{Aead, KeyInit, Payload},
    Aes256Gcm, Nonce,
};
use argon2::{Algorithm, Argon2, Params, Version};
use base64::{engine::general_purpose::STANDARD as B64, Engine};
use hkdf::Hkdf;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;
use x25519_dalek::{PublicKey, StaticSecret};
use zeroize::Zeroizing;

pub const ENC_PREFIX: &str = "enc:v1:";
pub const BACKUP_PUB_PREFIX: &str = "finora-pub:";
pub const BACKUP_SEC_PREFIX: &str = "finora-sec:";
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
/// - v1: symmetric Argon2id passphrase + AES-256-GCM
/// - v2: asymmetric X25519 ephemeral ECDH + HKDF-SHA256 + AES-256-GCM
///   (embeds recipient public key for identification; only private key decrypts)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EncryptedBackupEnvelope {
    pub magic: String,
    pub version: u32,
    pub kdf: String,
    pub cipher: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub salt_b64: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recipient_public_key: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub recipient_key_fingerprint: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ephemeral_public_key_b64: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub dek_fingerprint: String,
    pub nonce_b64: String,
    pub ciphertext_b64: String,
    pub sha256_plaintext: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupKeypair {
    pub public_key: String,
    pub private_key: String,
    pub fingerprint: String,
}

pub fn generate_backup_keypair() -> BackupKeypair {
    let secret = StaticSecret::random_from_rng(OsRng);
    let public = PublicKey::from(&secret);
    let pub_bytes = public.to_bytes();
    let sec_bytes = Zeroizing::new(secret.to_bytes());
    let fp = backup_key_fingerprint(&pub_bytes);
    BackupKeypair {
        public_key: format!("{BACKUP_PUB_PREFIX}{}", hex::encode(pub_bytes)),
        private_key: format!("{BACKUP_SEC_PREFIX}{}", hex::encode(*sec_bytes)),
        fingerprint: fp,
    }
}

pub fn backup_key_fingerprint(pub_bytes: &[u8; KEY_LEN]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(pub_bytes);
    hex::encode(hasher.finalize())[..12].to_string()
}

pub fn parse_backup_public_key(input: &str) -> Result<[u8; KEY_LEN], String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Public key is required".into());
    }
    if trimmed.starts_with(BACKUP_SEC_PREFIX) {
        return Err("You pasted a private key (finora-sec:...). Please provide the public key (finora-pub:...).".into());
    }
    let body = trimmed.strip_prefix(BACKUP_PUB_PREFIX).unwrap_or(trimmed);
    let bytes = decode_32_byte_key(body).map_err(|_| {
        "Invalid backup public key (expected finora-pub:<64 hex chars> or 32-byte base64)".to_string()
    })?;
    Ok(*bytes)
}

pub fn parse_backup_private_key(input: &str) -> Result<Zeroizing<[u8; KEY_LEN]>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Private key is required to decrypt this backup".into());
    }
    if trimmed.starts_with(BACKUP_PUB_PREFIX) {
        return Err("You pasted a public key (finora-pub:...). Decryption requires the private key (finora-sec:...).".into());
    }
    let body = trimmed.strip_prefix(BACKUP_SEC_PREFIX).unwrap_or(trimmed);
    decode_32_byte_key(body).map_err(|_| {
        "Invalid backup private key (expected finora-sec:<64 hex chars> or 32-byte base64)".to_string()
    })
}

fn is_supported_backup_magic(magic: &str) -> bool {
    magic == "FINORA_BACKUP" || magic == "FINANCE_OS_BACKUP"
}

fn backup_v2_aad(recipient_pub: &[u8; KEY_LEN], ephemeral_pub: &[u8; KEY_LEN]) -> Vec<u8> {
    let mut aad = Vec::with_capacity(17 + KEY_LEN * 2);
    aad.extend_from_slice(b"finora-backup-v2|");
    aad.extend_from_slice(recipient_pub);
    aad.extend_from_slice(ephemeral_pub);
    aad
}

fn derive_backup_v2_key(
    shared_secret: &[u8; KEY_LEN],
    ephemeral_pub: &[u8; KEY_LEN],
    recipient_pub: &[u8; KEY_LEN],
) -> Result<Zeroizing<[u8; KEY_LEN]>, String> {
    let mut salt = Vec::with_capacity(KEY_LEN * 2);
    salt.extend_from_slice(ephemeral_pub);
    salt.extend_from_slice(recipient_pub);
    let hk = Hkdf::<Sha256>::new(Some(&salt), shared_secret);
    let mut okm = Zeroizing::new([0u8; KEY_LEN]);
    hk.expand(b"finora-backup-v2-aes-256-gcm", &mut *okm)
        .map_err(|_| "HKDF expansion failed")?;
    Ok(okm)
}

pub fn encrypt_backup_bytes_asymmetric(
    plaintext: &[u8],
    recipient_public_key_str: &str,
    dek_fingerprint: &str,
) -> Result<EncryptedBackupEnvelope, String> {
    let recipient_bytes = parse_backup_public_key(recipient_public_key_str)?;
    let recipient_pub = PublicKey::from(recipient_bytes);
    let ephem_secret = StaticSecret::random_from_rng(OsRng);
    let ephem_pub = PublicKey::from(&ephem_secret);
    let ephem_bytes = ephem_pub.to_bytes();

    let shared = ephem_secret.diffie_hellman(&recipient_pub);
    let key = derive_backup_v2_key(shared.as_bytes(), &ephem_bytes, &recipient_bytes)?;

    let mut nonce_bytes = [0u8; NONCE_LEN];
    OsRng.fill_bytes(&mut nonce_bytes);
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| "cipher init error")?;
    let aad = backup_v2_aad(&recipient_bytes, &ephem_bytes);
    let ct = cipher
        .encrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload { msg: plaintext, aad: &aad },
        )
        .map_err(|_| "backup encryption failed")?;

    let mut hasher = Sha256::new();
    hasher.update(plaintext);
    Ok(EncryptedBackupEnvelope {
        magic: "FINORA_BACKUP".into(),
        version: 2,
        kdf: "x25519+hkdf-sha256".into(),
        cipher: "aes-256-gcm".into(),
        salt_b64: String::new(),
        recipient_public_key: format!("{BACKUP_PUB_PREFIX}{}", hex::encode(recipient_bytes)),
        recipient_key_fingerprint: backup_key_fingerprint(&recipient_bytes),
        ephemeral_public_key_b64: B64.encode(ephem_bytes),
        dek_fingerprint: dek_fingerprint.to_string(),
        nonce_b64: B64.encode(nonce_bytes),
        ciphertext_b64: B64.encode(ct),
        sha256_plaintext: hex::encode(hasher.finalize()),
        created_at: chrono::Utc::now().to_rfc3339(),
    })
}

pub fn decrypt_backup_bytes_asymmetric(
    env: &EncryptedBackupEnvelope,
    private_key_str: &str,
) -> Result<Zeroizing<Vec<u8>>, String> {
    if !is_supported_backup_magic(&env.magic) || env.version != 2 {
        return Err("Backup is not a v2 asymmetric X25519 backup".into());
    }
    let sec_bytes = parse_backup_private_key(private_key_str)?;
    let secret = StaticSecret::from(*sec_bytes);
    let derived_pub = PublicKey::from(&secret).to_bytes();

    // Verify embedded recipient public key matches provided private key for clear error messages.
    let recipient_bytes = if !env.recipient_public_key.is_empty() {
        let embedded = parse_backup_public_key(&env.recipient_public_key)?;
        if embedded != derived_pub {
            return Err(format!(
                "Private key does not match this backup (expected recipient fingerprint {}, got {})",
                backup_key_fingerprint(&embedded),
                backup_key_fingerprint(&derived_pub)
            ));
        }
        embedded
    } else {
        derived_pub
    };

    let ephem_vec = B64
        .decode(&env.ephemeral_public_key_b64)
        .map_err(|_| "Invalid ephemeral public key encoding")?;
    if ephem_vec.len() != KEY_LEN {
        return Err("Invalid ephemeral public key length".into());
    }
    let mut ephem_bytes = [0u8; KEY_LEN];
    ephem_bytes.copy_from_slice(&ephem_vec);
    let ephem_pub = PublicKey::from(ephem_bytes);

    let nonce_bytes = B64.decode(&env.nonce_b64).map_err(|_| "Invalid backup nonce")?;
    if nonce_bytes.len() != NONCE_LEN {
        return Err("Invalid backup nonce length".into());
    }
    let ct = B64
        .decode(&env.ciphertext_b64)
        .map_err(|_| "Invalid backup ciphertext")?;

    let shared = secret.diffie_hellman(&ephem_pub);
    let key = derive_backup_v2_key(shared.as_bytes(), &ephem_bytes, &recipient_bytes)?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| "cipher init error")?;
    let aad = backup_v2_aad(&recipient_bytes, &ephem_bytes);
    let plaintext = cipher
        .decrypt(
            Nonce::from_slice(&nonce_bytes),
            Payload { msg: &ct, aad: &aad },
        )
        .map_err(|_| "Wrong private key or backup file has been tampered with")?;

    let mut hasher = Sha256::new();
    hasher.update(&plaintext);
    let actual_hash = hex::encode(hasher.finalize());
    if actual_hash != env.sha256_plaintext {
        return Err("Backup checksum verification failed".into());
    }
    Ok(Zeroizing::new(plaintext))
}

pub fn encrypt_backup_bytes(
    plaintext: &[u8],
    passphrase: &str,
    dek_fingerprint: &str,
) -> Result<EncryptedBackupEnvelope, String> {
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
        magic: "FINORA_BACKUP".into(),
        version: 1,
        kdf: "argon2id(m=65536,t=3,p=1)".into(),
        cipher: "aes-256-gcm".into(),
        salt_b64: B64.encode(salt),
        recipient_public_key: String::new(),
        recipient_key_fingerprint: String::new(),
        ephemeral_public_key_b64: String::new(),
        dek_fingerprint: dek_fingerprint.to_string(),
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
    if !is_supported_backup_magic(&env.magic) || env.version != 1 {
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
        let env = encrypt_backup_bytes(data, "correct-horse-battery", "abc123def456").unwrap();
        let dec = decrypt_backup_bytes(&env, "correct-horse-battery").unwrap();
        assert_eq!(&dec[..], data);
        assert!(decrypt_backup_bytes(&env, "wrong-password").is_err());
    }

    #[test]
    fn backup_v2_x25519_roundtrip_embedded_pubkey_and_wrong_key() {
        let kp_a = generate_backup_keypair();
        let kp_b = generate_backup_keypair();
        let data = b"finora-sqlite-snapshot-v2";

        let env = encrypt_backup_bytes_asymmetric(data, &kp_a.public_key, "dekfp0001112").unwrap();
        assert_eq!(env.version, 2);
        assert_eq!(env.magic, "FINORA_BACKUP");
        assert_eq!(env.recipient_public_key, kp_a.public_key);
        assert_eq!(env.recipient_key_fingerprint, kp_a.fingerprint);
        assert_eq!(env.dek_fingerprint, "dekfp0001112");

        // Private key A decrypts cleanly without needing public key uploaded
        let dec = decrypt_backup_bytes_asymmetric(&env, &kp_a.private_key).unwrap();
        assert_eq!(&dec[..], data);

        // Wrong private key B is rejected with fingerprint mismatch
        assert!(decrypt_backup_bytes_asymmetric(&env, &kp_b.private_key).is_err());

        // Passing public key instead of private key is rejected clearly
        assert!(decrypt_backup_bytes_asymmetric(&env, &kp_a.public_key).is_err());

        // Tampering with embedded recipient public key fails authentication
        let mut tampered = env.clone();
        tampered.recipient_public_key = kp_b.public_key.clone();
        assert!(decrypt_backup_bytes_asymmetric(&tampered, &kp_a.private_key).is_err());
        assert!(decrypt_backup_bytes_asymmetric(&tampered, &kp_b.private_key).is_err());
    }

    #[test]
    fn mask_and_constant_time() {
        assert_eq!(mask_secret("sk-proj-1234569f2a"), "••••••9f2a");
        assert!(constant_time_eq("abc123", "abc123"));
        assert!(!constant_time_eq("abc123", "abc124"));
    }
}
