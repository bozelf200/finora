use crate::crypto::{
    decrypt_backup_bytes, decrypt_backup_bytes_asymmetric, encrypt_backup_bytes,
    encrypt_backup_bytes_asymmetric, EncryptedBackupEnvelope,
};
use crate::db::{harden_db_permissions, open_connection};
use crate::error::{AppError, AppResult};
use rusqlite::{backup::Backup, Connection};
use std::fs;
use std::path::Path;
use std::time::Duration;
use zeroize::Zeroizing;

fn snapshot_sqlite_bytes(db_path: &Path) -> AppResult<Vec<u8>> {
    let src = open_connection(db_path)?;
    let tmp = db_path.with_extension("bak.tmp");
    let mut dst = Connection::open(&tmp)
        .map_err(|e| AppError::internal(format!("backup open dst failed: {e}")))?;
    {
        let backup = Backup::new(&src, &mut dst)
            .map_err(|e| AppError::internal(format!("backup init failed: {e}")))?;
        backup
            .run_to_completion(32, Duration::from_millis(10), None)
            .map_err(|e| AppError::internal(format!("backup copy failed: {e}")))?;
    }
    drop(dst);

    let bytes = fs::read(&tmp)
        .map_err(|e| AppError::internal(format!("backup read failed: {e}")))?;
    let _ = fs::remove_file(&tmp);
    Ok(bytes)
}

/// Creates an atomic SQLite snapshot encrypted with Argon2id + AES-256-GCM passphrase (v1).
pub fn export_encrypted_backup(
    db_path: &Path,
    passphrase: &str,
    dek_fingerprint: &str,
) -> AppResult<EncryptedBackupEnvelope> {
    let bytes = snapshot_sqlite_bytes(db_path)?;
    encrypt_backup_bytes(&bytes, passphrase, dek_fingerprint).map_err(AppError::bad_request)
}

/// Creates an atomic SQLite snapshot encrypted with recipient's X25519 public key (v2).
/// Embeds the recipient public key and fingerprint in the envelope header; only the private key decrypts.
pub fn export_encrypted_backup_asymmetric(
    db_path: &Path,
    recipient_public_key: &str,
    dek_fingerprint: &str,
) -> AppResult<EncryptedBackupEnvelope> {
    let bytes = snapshot_sqlite_bytes(db_path)?;
    encrypt_backup_bytes_asymmetric(&bytes, recipient_public_key, dek_fingerprint)
        .map_err(AppError::bad_request)
}

fn decrypt_any_version(
    envelope: &EncryptedBackupEnvelope,
    passphrase: Option<&str>,
    private_key: Option<&str>,
) -> AppResult<Zeroizing<Vec<u8>>> {
    match envelope.version {
        2 => {
            let sk = private_key
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::bad_request("Private key (finora-sec:...) is required to decrypt this v2 backup"))?;
            decrypt_backup_bytes_asymmetric(envelope, sk).map_err(AppError::bad_request)
        }
        1 => {
            let pw = passphrase
                .filter(|s| !s.is_empty())
                .ok_or_else(|| AppError::bad_request("Backup passphrase is required to decrypt this v1 backup"))?;
            decrypt_backup_bytes(envelope, pw).map_err(AppError::bad_request)
        }
        _ => Err(AppError::bad_request(format!("Unsupported backup version: {}", envelope.version))),
    }
}

/// Validates key/passphrase, AES-256-GCM tag, SHA-256 integrity, and SQLite tables without touching live DB.
pub fn verify_encrypted_backup(
    envelope: &EncryptedBackupEnvelope,
    passphrase: Option<&str>,
    private_key: Option<&str>,
) -> AppResult<(i64, i64, String)> {
    let bytes = decrypt_any_version(envelope, passphrase, private_key)?;
    let tmp = std::env::temp_dir().join(format!("finora-verify-{}.sqlite", uuid::Uuid::new_v4()));
    fs::write(&tmp, &*bytes)
        .map_err(|e| AppError::internal(format!("verify write failed: {e}")))?;

    let result = (|| -> AppResult<(i64, i64, String)> {
        let conn = Connection::open(&tmp)?;
        let tx_count: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
        let acct_count: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
        Ok((acct_count, tx_count, envelope.sha256_plaintext.clone()))
    })();

    let _ = fs::remove_file(&tmp);
    result
}

/// Verifies and atomically swaps the live SQLite database with the decrypted backup payload.
pub fn restore_encrypted_backup(
    db_path: &Path,
    envelope: &EncryptedBackupEnvelope,
    passphrase: Option<&str>,
    private_key: Option<&str>,
    confirm: &str,
) -> AppResult<(i64, i64)> {
    if confirm != "RESTORE" {
        return Err(AppError::bad_request("Type RESTORE to confirm database replacement"));
    }
    let bytes = decrypt_any_version(envelope, passphrase, private_key)?;
    let staged = db_path.with_extension("restore.tmp");
    fs::write(&staged, &*bytes)
        .map_err(|e| AppError::internal(format!("restore stage write failed: {e}")))?;

    // Verify SQLite schema opens cleanly before replacing live DB
    let (accts, txs) = {
        let conn = Connection::open(&staged)?;
        let a: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0))?;
        let t: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))?;
        (a, t)
    };

    // Keep safety copy of previous database
    if db_path.exists() {
        let safety = db_path.with_extension("pre-restore.bak");
        let _ = fs::copy(db_path, &safety);
    }
    fs::rename(&staged, db_path)
        .map_err(|e| AppError::internal(format!("atomic db replace failed: {e}")))?;
    harden_db_permissions(db_path);
    Ok((accts, txs))
}
