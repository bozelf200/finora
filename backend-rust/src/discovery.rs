use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::Serialize;
use std::collections::HashMap;
use std::net::UdpSocket;
use std::time::{Duration, Instant};

pub const MDNS_SERVICE_TYPE: &str = "_financeos._tcp.local.";

#[derive(Debug, Clone, Serialize)]
pub struct DiscoveredServer {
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

/// Best-effort local LAN IPv4 discovery without sending any network packets.
pub fn detect_lan_ipv4() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let addr = sock.local_addr().ok()?;
    if addr.ip().is_ipv4() && !addr.ip().is_loopback() {
        Some(addr.ip().to_string())
    } else {
        None
    }
}

/// Advertises this Finora backend via mDNS (`_financeos._tcp.local.`).
/// Returns the daemon handle (keep alive for the lifetime of the server).
pub fn start_mdns_advertiser(
    port: u16,
    key_fingerprint: &str,
    auth_required: bool,
    bind_host: &str,
    tls_enabled: bool,
    tls_cert_fingerprint: &str,
) -> Option<ServiceDaemon> {
    if std::env::var("FINANCE_MDNS_ENABLED").ok().as_deref() == Some("0") {
        return None;
    }
    let daemon = ServiceDaemon::new().ok()?;
    let raw_host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("HOST"))
        .unwrap_or_else(|_| "Finora".into());
    let clean_label: String = raw_host
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '-' })
        .collect::<String>()
        .trim_matches('-')
        .to_string();
    let label = if clean_label.is_empty() {
        "Finora".to_string()
    } else {
        clean_label.chars().take(32).collect()
    };
    let host_fqdn = format!("{label}.local.");
    let ip = if bind_host != "127.0.0.1" && bind_host != "0.0.0.0" && !bind_host.contains(':') {
        bind_host.to_string()
    } else {
        detect_lan_ipv4().unwrap_or_else(|| "127.0.0.1".into())
    };
    let mut props = HashMap::new();
    props.insert("fp".to_string(), key_fingerprint.to_string());
    props.insert("ver".to_string(), env!("CARGO_PKG_VERSION").to_string());
    props.insert("auth".to_string(), if auth_required { "1" } else { "0" }.to_string());
    props.insert("port".to_string(), port.to_string());
    props.insert("tls".to_string(), if tls_enabled { "1" } else { "0" }.to_string());
    if !tls_cert_fingerprint.is_empty() {
        props.insert("cert_fp".to_string(), tls_cert_fingerprint.to_string());
    }

    let instance_name = format!("Finora ({})", &key_fingerprint[..key_fingerprint.len().min(6)]);
    let info = ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance_name,
        &host_fqdn,
        ip.as_str(),
        port,
        props,
    )
    .ok()?;
    if daemon.register(info).is_ok() {
        println!("[finance-os] mDNS advertising {MDNS_SERVICE_TYPE} at http://{ip}:{port}");
        Some(daemon)
    } else {
        None
    }
}

/// Scans the local network for Finora servers announcing `_financeos._tcp.local.`.
pub fn browse_lan_servers(timeout_ms: u64) -> Vec<DiscoveredServer> {
    let Ok(daemon) = ServiceDaemon::new() else {
        return Vec::new();
    };
    let Ok(rx) = daemon.browse(MDNS_SERVICE_TYPE) else {
        return Vec::new();
    };
    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(500, 6000));
    let mut found: HashMap<String, DiscoveredServer> = HashMap::new();
    while Instant::now() < deadline {
        let wait = deadline.saturating_duration_since(Instant::now());
        match rx.recv_timeout(wait) {
            Ok(ServiceEvent::ServiceResolved(info)) => {
                let ip = info
                    .get_addresses_v4()
                    .iter()
                    .next()
                    .map(|a| a.to_string())
                    .or_else(|| info.get_addresses().iter().next().map(|a| a.to_string()))
                    .unwrap_or_default();
                if ip.is_empty() {
                    continue;
                }
                let port = info.get_port();
                let props = info.get_properties();
                let fp = props.get_property_val_str("fp").unwrap_or("").to_string();
                let ver = props.get_property_val_str("ver").unwrap_or("").to_string();
                let auth = props.get_property_val_str("auth") == Some("1");
                let tls = props.get_property_val_str("tls") == Some("1");
                let cert_fp = props.get_property_val_str("cert_fp").unwrap_or("").to_string();
                let scheme = if tls { "https" } else { "http" };
                let key = format!("{ip}:{port}");
                found.insert(
                    key,
                    DiscoveredServer {
                        instance_name: info.get_fullname().split('.').next().unwrap_or("Finora").to_string(),
                        host: info.get_hostname().trim_end_matches('.').to_string(),
                        url: format!("{scheme}://{ip}:{port}"),
                        ip,
                        port,
                        key_fingerprint: fp,
                        tls_enabled: tls,
                        tls_cert_fingerprint: cert_fp,
                        auth_required: auth,
                        version: ver,
                    },
                );
            }
            Ok(_) => continue,
            Err(_) => break,
        }
    }
    let _ = daemon.stop_browse(MDNS_SERVICE_TYPE);
    let _ = daemon.shutdown();
    found.into_values().collect()
}
