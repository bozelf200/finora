//! Pure-Rust mobile networking with real TLS SHA-256 certificate pinning
//! and fast parallel `/24` LAN fallback discovery (zero OpenSSL, no WebView CORS/cert blocks).

use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error as RustlsError, SignatureScheme};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;

fn norm_hex(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect::<String>()
        .to_lowercase()
}

fn cert_sha256_hex(der: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(der);
    hex::encode(h.finalize())
}

#[derive(Debug)]
struct PinningVerifier {
    expected_pin: String,
    seen_pin: Arc<Mutex<String>>,
    crypto: Arc<rustls::crypto::CryptoProvider>,
}

impl ServerCertVerifier for PinningVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, RustlsError> {
        let actual = cert_sha256_hex(end_entity.as_ref());
        if let Ok(mut g) = self.seen_pin.lock() {
            *g = actual.clone();
        }
        if !self.expected_pin.is_empty() && actual != self.expected_pin {
            return Err(RustlsError::General(format!(
                "TLS certificate pin mismatch (expected {}…, got {}…)",
                &self.expected_pin[..self.expected_pin.len().min(8)],
                &actual[..actual.len().min(8)]
            )));
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.crypto.signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, RustlsError> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.crypto.signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.crypto.signature_verification_algorithms.supported_schemes()
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct MobileHttpResponse {
    pub status: u16,
    pub body: String,
    pub peer_cert_fp: String,
}

fn parse_url(raw: &str) -> Result<(bool, String, u16, String), String> {
    let s = raw.trim();
    let (is_tls, rest) = if let Some(r) = s.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = s.strip_prefix("http://") {
        (false, r)
    } else {
        return Err("URL must start with http:// or https://".into());
    };
    let (host_port, path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, "/"),
    };
    let (host, port) = if let Some((h, p)) = host_port.rsplit_once(':') {
        if !h.contains(']') || h.ends_with(']') {
            let parsed_port: u16 = p.parse().map_err(|_| "Invalid port")?;
            (h.trim_matches(['[', ']']).to_string(), parsed_port)
        } else {
            (host_port.to_string(), if is_tls { 443 } else { 80 })
        }
    } else {
        (host_port.to_string(), if is_tls { 443 } else { 80 })
    };
    if host.is_empty() {
        return Err("Missing host in URL".into());
    }
    Ok((is_tls, host, port, path.to_string()))
}

fn decode_chunked(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        let Some(crlf) = data[i..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let line = std::str::from_utf8(&data[i..i + crlf]).unwrap_or("").trim();
        let hex_part = line.split(';').next().unwrap_or("").trim();
        let Ok(size) = usize::from_str_radix(hex_part, 16) else {
            break;
        };
        i += crlf + 2;
        if size == 0 {
            break;
        }
        let end = (i + size).min(data.len());
        out.extend_from_slice(&data[i..end]);
        i = end;
        if data.get(i..i + 2) == Some(b"\r\n") {
            i += 2;
        }
    }
    out
}

async fn read_http_response<S: AsyncReadExt + Unpin>(stream: &mut S) -> Result<(u16, String), String> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let sep = loop {
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        let n = stream
            .read(&mut tmp)
            .await
            .map_err(|e| format!("Read failed: {e}"))?;
        if n == 0 {
            return Err("Server closed connection before headers".into());
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.len() > 65_536 {
            return Err("Response headers too large".into());
        }
    };

    let head = std::str::from_utf8(&buf[..sep]).map_err(|_| "Invalid HTTP headers")?;
    let mut lines = head.split("\r\n");
    let status_line = lines.next().ok_or("Missing status line")?;
    let status: u16 = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .ok_or("Invalid HTTP status code")?;

    let mut content_len: Option<usize> = None;
    let mut is_chunked = false;
    for l in lines {
        let low = l.to_lowercase();
        if let Some(val) = low.strip_prefix("content-length:") {
            content_len = val.trim().parse::<usize>().ok();
        } else if low.starts_with("transfer-encoding:") && low.contains("chunked") {
            is_chunked = true;
        }
    }

    let body_start = sep + 4;
    if let Some(cl) = content_len {
        while buf.len() < body_start + cl {
            let n = stream
                .read(&mut tmp)
                .await
                .map_err(|e| format!("Read body failed: {e}"))?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        let end = (body_start + cl).min(buf.len());
        return Ok((status, String::from_utf8_lossy(&buf[body_start..end]).to_string()));
    }

    if is_chunked {
        loop {
            if buf[body_start..].windows(5).any(|w| w == b"0\r\n\r\n") {
                break;
            }
            let n = stream
                .read(&mut tmp)
                .await
                .map_err(|e| format!("Read chunk failed: {e}"))?;
            if n == 0 {
                break;
            }
            buf.extend_from_slice(&tmp[..n]);
        }
        let decoded = decode_chunked(&buf[body_start..]);
        return Ok((status, String::from_utf8_lossy(&decoded).to_string()));
    }

    let _ = stream.read_to_end(&mut buf).await;
    Ok((status, String::from_utf8_lossy(&buf[body_start..]).to_string()))
}

pub async fn http_request(
    method: &str,
    url: &str,
    token: Option<&str>,
    session_token: Option<&str>,
    expected_cert_fp: Option<&str>,
    body: Option<&str>,
    timeout_ms: u64,
) -> Result<MobileHttpResponse, String> {
    let (is_tls, host, port, path) = parse_url(url)?;
    let addr = format!("{host}:{port}");
    let body_str = body.unwrap_or("");
    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\nAccept: application/json\r\n"
    );
    if !body_str.is_empty() {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n", body_str.as_bytes().len()));
    }
    if let Some(t) = token.filter(|s| !s.trim().is_empty()) {
        req.push_str(&format!("Authorization: Bearer {}\r\n", t.trim()));
    }
    if let Some(s) = session_token.filter(|s| !s.trim().is_empty()) {
        req.push_str(&format!("X-Session-Token: {}\r\n", s.trim()));
    }
    req.push_str("\r\n");
    req.push_str(body_str);

    let dur = Duration::from_millis(timeout_ms.clamp(250, 20000));
    let fut = async {
        let tcp = TcpStream::connect(&addr)
            .await
            .map_err(|e| format!("Cannot reach {addr}: {e}"))?;
        let mut peer_cert_fp = String::new();

        let (status, text) = if is_tls {
            #[allow(deprecated)]
            let crypto = Arc::new(rustls::crypto::ring::default_provider());
            let seen_pin = Arc::new(Mutex::new(String::new()));
            let verifier = Arc::new(PinningVerifier {
                expected_pin: norm_hex(expected_cert_fp.unwrap_or("")),
                seen_pin: seen_pin.clone(),
                crypto: crypto.clone(),
            });
            let mut cfg = ClientConfig::builder_with_provider(crypto)
                .with_safe_default_protocol_versions()
                .map_err(|e| format!("TLS config error: {e}"))?
                .dangerous()
                .with_custom_certificate_verifier(verifier)
                .with_no_client_auth();
            cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
            let server_name = match host.parse::<IpAddr>() {
                Ok(ip) => ServerName::IpAddress(ip.into()),
                Err(_) => ServerName::try_from(host.clone())
                    .map_err(|_| "Invalid TLS server name")?,
            };
            let connector = TlsConnector::from(Arc::new(cfg));
            let mut tls = connector
                .connect(server_name, tcp)
                .await
                .map_err(|e| format!("TLS error: {e}"))?;
            if let Ok(g) = seen_pin.lock() {
                peer_cert_fp = g.clone();
            }
            tls.write_all(req.as_bytes())
                .await
                .map_err(|e| format!("Write failed: {e}"))?;
            tls.flush().await.ok();
            read_http_response(&mut tls).await?
        } else {
            let mut tcp = tcp;
            tcp.write_all(req.as_bytes())
                .await
                .map_err(|e| format!("Write failed: {e}"))?;
            tcp.flush().await.ok();
            read_http_response(&mut tcp).await?
        };
        Ok::<MobileHttpResponse, String>(MobileHttpResponse {
            status,
            body: text,
            peer_cert_fp,
        })
    };

    tokio::time::timeout(dur, fut)
        .await
        .map_err(|_| format!("Connection timed out ({addr})"))?
}

fn detect_local_ipv4() -> Option<Ipv4Addr> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() => Some(v4),
        _ => None,
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbedServer {
    pub instance_name: String,
    pub host: String,
    pub ip: String,
    pub port: u16,
    pub url: String,
    pub key_fingerprint: String,
    pub tls_enabled: bool,
    pub tls_cert_fingerprint: String,
    pub auth_required: bool,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProbeReport {
    pub local_ip: String,
    pub open_hosts: Vec<String>,
    pub errors: Vec<String>,
    pub servers: Vec<ProbedServer>,
}

/// Fast parallel `/24` LAN scan on port 17421 (HTTPS/HTTP) with full diagnostics.
pub async fn probe_lan_subnet(port: u16) -> ProbeReport {
    let Some(my_ip) = detect_local_ipv4() else {
        return ProbeReport {
            local_ip: String::new(),
            open_hosts: Vec::new(),
            errors: vec!["Could not detect local Wi-Fi IPv4".into()],
            servers: Vec::new(),
        };
    };
    let [a, b, c, _] = my_ip.octets();
    let sem = Arc::new(tokio::sync::Semaphore::new(64));
    let mut handles = Vec::with_capacity(254);
    for last in 1u8..=254u8 {
        let ip = Ipv4Addr::new(a, b, c, last);
        if ip == my_ip {
            continue;
        }
        let sem_c = sem.clone();
        handles.push(tokio::spawn(async move {
            let _permit = sem_c.acquire().await.ok()?;
            let sock_addr = SocketAddr::new(IpAddr::V4(ip), port);
            let conn = tokio::time::timeout(Duration::from_millis(600), TcpStream::connect(sock_addr)).await;
            if !matches!(conn, Ok(Ok(_))) {
                return None;
            }
            let mut host_errs = Vec::new();
            for is_tls in [true, false] {
                let scheme = if is_tls { "https" } else { "http" };
                let base = format!("{scheme}://{ip}:{port}");
                match http_request("GET", &format!("{base}/api/health"), None, None, None, None, 2500).await {
                    Ok(r) if r.status == 200 => {
                        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&r.body) {
                            if v.get("status").and_then(|x| x.as_str()) == Some("ok") {
                                let fp = v.get("key_fingerprint").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                let ver = v.get("version").and_then(|x| x.as_str()).unwrap_or("").to_string();
                                let auth = v.get("auth_enabled").and_then(|x| x.as_bool()).unwrap_or(false);
                                return Some((
                                    ip.to_string(),
                                    host_errs,
                                    Some(ProbedServer {
                                        instance_name: format!("Finora ({})", &fp[..fp.len().min(6)]),
                                        host: format!("{ip}:{port}"),
                                        ip: ip.to_string(),
                                        port,
                                        url: base,
                                        key_fingerprint: fp,
                                        tls_enabled: is_tls,
                                        tls_cert_fingerprint: r.peer_cert_fp,
                                        auth_required: auth,
                                        version: ver,
                                    }),
                                ));
                            }
                        }
                        host_errs.push(format!("{base}: unexpected body"));
                    }
                    Ok(r) => host_errs.push(format!("{base}: HTTP {}", r.status)),
                    Err(e) => host_errs.push(format!("{base}: {e}")),
                }
            }
            Some((ip.to_string(), host_errs, None))
        }));
    }
    let mut open_hosts = Vec::new();
    let mut errors = Vec::new();
    let mut servers = Vec::new();
    for h in handles {
        if let Ok(Some((ip, errs, srv))) = h.await {
            open_hosts.push(ip);
            errors.extend(errs);
            if let Some(s) = srv {
                servers.push(s);
            }
        }
    }
    ProbeReport {
        local_ip: my_ip.to_string(),
        open_hosts,
        errors,
        servers,
    }
}
