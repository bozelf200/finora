use axum_server::tls_rustls::RustlsConfig;
use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct TlsIdentity {
    pub cert_path: PathBuf,
    pub key_path: PathBuf,
    pub fingerprint_sha256: String,
    pub rustls_config: RustlsConfig,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TlsMeta {
    lan_ip: String,
    fingerprint_sha256: String,
}

fn write_file_mode(path: &Path, data: &[u8], _mode: u32) -> Result<(), String> {
    fs::write(path, data).map_err(|e| format!("failed writing {}: {e}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(path, fs::Permissions::from_mode(_mode));
    }
    Ok(())
}

/// Ensures a persistent self-signed ECDSA P-256 TLS certificate exists for LAN HTTPS sync.
/// Reuses the existing certificate across LAN IP changes (Wi-Fi / Ethernet / DHCP flips) so
/// mobile clients pinned via SHA-256 `cert_fp` do not hit spurious pin mismatches.
pub async fn ensure_lan_tls_cert(data_dir: &Path, lan_ip: &str) -> Result<TlsIdentity, String> {
    // Install aws-lc-rs unambiguously (TLS 1.3 with post-quantum key exchange support, zero warnings).
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

    let tls_dir = data_dir.join("tls");
    fs::create_dir_all(&tls_dir).map_err(|e| format!("failed creating tls dir: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(&tls_dir, fs::Permissions::from_mode(0o700));
    }

    let cert_path = tls_dir.join("lan-cert.pem");
    let key_path = tls_dir.join("lan-key.pem");
    let meta_path = tls_dir.join("lan-meta.json");

    let reuse_fp = if cert_path.exists() && key_path.exists() && meta_path.exists() {
        fs::read_to_string(&meta_path)
            .ok()
            .and_then(|s| serde_json::from_str::<TlsMeta>(&s).ok())
            .filter(|m| m.fingerprint_sha256.len() == 64)
            .map(|m| m.fingerprint_sha256)
    } else {
        None
    };

    let fingerprint_sha256 = if let Some(fp) = reuse_fp {
        fp
    } else {
        let mut sans = vec![
            SanType::DnsName("localhost".try_into().map_err(|e| format!("SAN error: {e}"))?),
            SanType::DnsName("finora.local".try_into().map_err(|e| format!("SAN error: {e}"))?),
            SanType::IpAddress("127.0.0.1".parse::<IpAddr>().unwrap()),
        ];
        if let Ok(ip) = lan_ip.parse::<IpAddr>() {
            if !sans.iter().any(|s| matches!(s, SanType::IpAddress(existing) if *existing == ip)) {
                sans.push(SanType::IpAddress(ip));
            }
        }
        let mut params = CertificateParams::default();
        params.subject_alt_names = sans;
        params
            .distinguished_name
            .push(DnType::CommonName, "Finora LAN Sync");
        params
            .distinguished_name
            .push(DnType::OrganizationName, "Finora Local-First");

        // ECDSA P-256 self-signed keypair (fast, standard, compatible with all modern clients).
        let key_pair = KeyPair::generate_for(&rcgen::PKCS_ECDSA_P256_SHA256)
            .map_err(|e| format!("TLS key generation failed: {e}"))?;
        let cert = params
            .self_signed(&key_pair)
            .map_err(|e| format!("TLS cert signing failed: {e}"))?;

        let der = cert.der();
        let mut hasher = Sha256::new();
        hasher.update(der.as_ref());
        let fp = hex::encode(hasher.finalize());

        write_file_mode(&cert_path, cert.pem().as_bytes(), 0o644)?;
        write_file_mode(&key_path, key_pair.serialize_pem().as_bytes(), 0o600)?;
        let meta = TlsMeta {
            lan_ip: lan_ip.to_string(),
            fingerprint_sha256: fp.clone(),
        };
        let meta_json = serde_json::to_vec_pretty(&meta)
            .map_err(|e| format!("TLS metadata serialize failed: {e}"))?;
        write_file_mode(&meta_path, &meta_json, 0o600)?;
        fp
    };

    let rustls_config = RustlsConfig::from_pem_file(&cert_path, &key_path)
        .await
        .map_err(|e| format!("Failed loading rustls config: {e}"))?;

    Ok(TlsIdentity {
        cert_path,
        key_path,
        fingerprint_sha256,
        rustls_config,
    })
}
