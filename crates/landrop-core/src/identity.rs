use crate::error::{LandropError, Result};
use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};

pub const DEFAULT_TRANSFER_PORT: u16 = 53317;
pub const DEFAULT_DISCOVERY_PORT: u16 = 53318;
pub const MULTICAST_ADDR: Ipv4Addr = Ipv4Addr::new(224, 0, 0, 167);
pub const MDNS_SERVICE_TYPE: &str = "_dropapp._tcp.local.";
pub const PROTOCOL_VERSION: &str = "1.0";

const CROCKFORD: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceOs {
    Windows,
    Android,
    Macos,
    Linux,
    Ios,
    Unknown,
}

impl DeviceOs {
    pub fn current() -> Self {
        match std::env::consts::OS {
            "windows" => Self::Windows,
            "android" => Self::Android,
            "macos" => Self::Macos,
            "linux" => Self::Linux,
            "ios" => Self::Ios,
            _ => Self::Unknown,
        }
    }

    pub fn label(&self) -> &'static str {
        match self {
            Self::Windows => "Windows",
            Self::Android => "Android",
            Self::Macos => "macOS",
            Self::Linux => "Linux",
            Self::Ios => "iOS",
            Self::Unknown => "Perangkat",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NetworkStatus {
    pub online: bool,
    pub local_ip: Option<String>,
    pub network_name: Option<String>,
    pub ip_short: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QrConnectionPayload {
    pub v: u8,
    pub ip: String,
    pub port: u16,
    pub fp: String,
    pub name: String,
    pub os: DeviceOs,
    pub code: String,
}

pub fn default_device_alias() -> String {
    if let Ok(name) = std::env::var("COMPUTERNAME") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    if let Ok(name) = std::env::var("HOSTNAME") {
        let trimmed = name.trim();
        if !trimmed.is_empty() {
            return trimmed.to_string();
        }
    }
    format!("{}-Device", DeviceOs::current().label())
}

pub fn detect_local_ipv4() -> Option<Ipv4Addr> {
    if let Ok(IpAddr::V4(ip)) = local_ip_address::local_ip() {
        if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
            return Some(ip);
        }
    }
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (_name, addr) in ifaces {
            if let IpAddr::V4(ip) = addr {
                if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                    return Some(ip);
                }
            }
        }
    }
    None
}

pub fn detect_network_name() -> Option<String> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        if let Ok(out) = std::process::Command::new("netsh")
            .args(["wlan", "show", "interfaces"])
            .creation_flags(CREATE_NO_WINDOW)
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    let trimmed = line.trim();
                    if trimmed.starts_with("SSID") && !trimmed.starts_with("SSID BSSID") {
                        if let Some((_, val)) = trimmed.split_once(':') {
                            let ssid = val.trim();
                            if !ssid.is_empty() {
                                return Some(ssid.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    if let Ok(ifaces) = local_ip_address::list_afinet_netifas() {
        for (name, addr) in ifaces {
            if let IpAddr::V4(ip) = addr {
                if !ip.is_loopback() && !ip.is_unspecified() && !ip.is_link_local() {
                    return Some(name);
                }
            }
        }
    }
    None
}

pub fn detect_network_status() -> NetworkStatus {
    let ip = detect_local_ipv4();
    let online = ip.is_some();
    let local_ip = ip.map(|v| v.to_string());
    let network_name = if online { detect_network_name() } else { None };
    let ip_short = local_ip
        .as_deref()
        .map(format_ip_short)
        .unwrap_or_else(|| "Offline".to_string());

    NetworkStatus {
        online,
        local_ip,
        network_name,
        ip_short,
    }
}

/// Formats the last two segments of an IPv4 address (e.g. `192.168.1.18` -> `.1.18`).
pub fn format_ip_short(ip: &str) -> String {
    let parts: Vec<&str> = ip.split('.').collect();
    if parts.len() == 4 {
        format!(".{}.{}", parts[2], parts[3])
    } else {
        ip.to_string()
    }
}

/// Encodes the last two IPv4 octets + port offset from `DEFAULT_TRANSFER_PORT` + 4-bit checksum
/// into a compact 6-character Crockford Base32 room code (28 bits total -> 6 chars).
pub fn encode_room_code(ip: Ipv4Addr, port: u16) -> String {
    let octets = ip.octets();
    let port_offset = port.wrapping_sub(DEFAULT_TRANSFER_PORT) as u8;
    let payload24: u32 = ((octets[2] as u32) << 16) | ((octets[3] as u32) << 8) | (port_offset as u32);
    let checksum: u32 = ((octets[2] ^ octets[3] ^ port_offset ^ 0x5A) & 0x0F) as u32;
    let packed: u32 = (payload24 << 4) | checksum; // 28 bits -> fits in 6 base32 chars (30 bits)

    let mut chars = [b'0'; 6];
    for i in 0..6 {
        let shift = (5 - i) * 5;
        let idx = ((packed >> shift) & 0x1F) as usize;
        chars[i] = CROCKFORD[idx];
    }
    String::from_utf8_lossy(&chars).to_string()
}

fn crockford_val(c: char) -> Option<u32> {
    let u = match c.to_ascii_uppercase() {
        'O' => '0',
        'I' | 'L' => '1',
        other => other,
    };
    CROCKFORD.iter().position(|&b| b as char == u).map(|p| p as u32)
}

/// Decodes a 6-character room code using the caller's `/16` LAN prefix (e.g. `192.168.x.y`).
pub fn decode_room_code(code: &str, local_ip: Ipv4Addr) -> Result<(Ipv4Addr, u16)> {
    let cleaned: String = code
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    if cleaned.len() != 6 {
        return Err(LandropError::InvalidAddress(format!(
            "Kode ruang harus 6 karakter, diterima '{}'",
            code
        )));
    }
    let mut packed: u32 = 0;
    for ch in cleaned.chars() {
        let val = crockford_val(ch).ok_or_else(|| {
            LandropError::InvalidAddress(format!("Karakter tidak valid '{}' pada kode ruang", ch))
        })?;
        packed = (packed << 5) | val;
    }

    let checksum = (packed & 0x0F) as u8;
    let payload24 = packed >> 4;
    let o2 = ((payload24 >> 16) & 0xFF) as u8;
    let o3 = ((payload24 >> 8) & 0xFF) as u8;
    let port_offset = (payload24 & 0xFF) as u8;

    let expected_checksum = (o2 ^ o3 ^ port_offset ^ 0x5A) & 0x0F;
    if checksum != expected_checksum {
        return Err(LandropError::InvalidAddress(
            "Checksum kode ruang tidak cocok. Periksa kembali kode.".to_string(),
        ));
    }

    let prefix = local_ip.octets();
    let target_ip = Ipv4Addr::new(prefix[0], prefix[1], o2, o3);
    let target_port = DEFAULT_TRANSFER_PORT.wrapping_add(port_offset as u16);
    Ok((target_ip, target_port))
}

#[derive(Debug, Clone)]
pub struct ResolvedTarget {
    pub ip: String,
    pub port: u16,
    pub expected_fingerprint: Option<String>,
    pub alias_hint: Option<String>,
}

/// Parses manual user input from the AP Isolation fallback modal or CLI:
/// - Full JSON QR payload (`{"v":1,"ip":...}`)
/// - `landrop://ip:port?fp=...`
/// - `ip:port` or bare `ip` (defaults to port 53317)
/// - 6-character Room Code (reconstructs target IP on same /16 subnet)
pub fn parse_manual_target(input: &str, local_ip_hint: Option<Ipv4Addr>) -> Result<ResolvedTarget> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(LandropError::InvalidAddress(
            "Masukkan IP:Port, kode ruang, atau data QR.".to_string(),
        ));
    }

    // 1. JSON QR payload
    if trimmed.starts_with('{') {
        let qr: QrConnectionPayload = serde_json::from_str(trimmed).map_err(|e| {
            LandropError::InvalidAddress(format!("Format QR tidak valid: {}", e))
        })?;
        return Ok(ResolvedTarget {
            ip: qr.ip,
            port: qr.port,
            expected_fingerprint: if qr.fp.is_empty() { None } else { Some(qr.fp) },
            alias_hint: if qr.name.is_empty() { None } else { Some(qr.name) },
        });
    }

    // 2. landrop:// URI
    if let Some(rest) = trimmed.strip_prefix("landrop://") {
        let (host_port, query) = match rest.split_once('?') {
            Some((hp, q)) => (hp, Some(q)),
            None => (rest, None),
        };
        let (ip, port) = parse_host_port(host_port)?;
        let mut fp = None;
        let mut name = None;
        if let Some(q) = query {
            for pair in q.split('&') {
                if let Some((k, v)) = pair.split_once('=') {
                    let decoded = urlencoding::decode(v).unwrap_or_else(|_| v.into()).to_string();
                    match k {
                        "fp" => fp = Some(decoded),
                        "name" => name = Some(decoded),
                        _ => {}
                    }
                }
            }
        }
        return Ok(ResolvedTarget {
            ip,
            port,
            expected_fingerprint: fp,
            alias_hint: name,
        });
    }

    // 3. SocketAddr or bare IPv4 (including localhost)
    if trimmed.contains('.') || trimmed.contains(':') || trimmed.eq_ignore_ascii_case("localhost") {
        let (ip, port) = parse_host_port(trimmed)?;
        return Ok(ResolvedTarget {
            ip,
            port,
            expected_fingerprint: None,
            alias_hint: None,
        });
    }

    // 4. 6-char room code
    let base_ip = local_ip_hint
        .or_else(detect_local_ipv4)
        .unwrap_or(Ipv4Addr::new(192, 168, 1, 1));
    let (ip, port) = decode_room_code(trimmed, base_ip)?;
    Ok(ResolvedTarget {
        ip: ip.to_string(),
        port,
        expected_fingerprint: None,
        alias_hint: None,
    })
}

fn parse_host_port(raw: &str) -> Result<(String, u16)> {
    let trimmed = raw.trim().trim_end_matches('/');
    if let Ok(sock) = trimmed.parse::<SocketAddr>() {
        return Ok((sock.ip().to_string(), sock.port()));
    }
    if let Some((host, port_str)) = trimmed.rsplit_once(':') {
        let port: u16 = port_str.parse().map_err(|_| {
            LandropError::InvalidAddress(format!("Port tidak valid pada '{}'", raw))
        })?;
        let ip = if host.eq_ignore_ascii_case("localhost") {
            "127.0.0.1".to_string()
        } else {
            host.to_string()
        };
        return Ok((ip, port));
    }
    if trimmed.eq_ignore_ascii_case("localhost") {
        return Ok(("127.0.0.1".to_string(), DEFAULT_TRANSFER_PORT));
    }
    if trimmed.parse::<IpAddr>().is_ok() {
        return Ok((trimmed.to_string(), DEFAULT_TRANSFER_PORT));
    }
    Err(LandropError::InvalidAddress(format!(
        "Alamat tidak dikenali: '{}'",
        raw
    )))
}

/// Generates a clean SVG QR code with crisp square modules (no external image assets).
pub fn render_qr_svg(data: &str) -> Result<String> {
    let code = QrCode::new(data.as_bytes())
        .map_err(|e| LandropError::Protocol(format!("Gagal membuat QR: {}", e)))?;
    let svg_str = code
        .render::<svg::Color>()
        .min_dimensions(180, 180)
        .quiet_zone(true)
        .dark_color(svg::Color("#18181B"))
        .light_color(svg::Color("#FFFFFF"))
        .build();
    Ok(svg_str)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn room_code_roundtrip() {
        let ip = Ipv4Addr::new(192, 168, 18, 42);
        let port = DEFAULT_TRANSFER_PORT + 5;
        let code = encode_room_code(ip, port);
        assert_eq!(code.len(), 6);
        let (decoded_ip, decoded_port) =
            decode_room_code(&code, Ipv4Addr::new(192, 168, 1, 99)).unwrap();
        assert_eq!(decoded_ip, ip);
        assert_eq!(decoded_port, port);
    }

    #[test]
    fn parse_manual_variants() {
        let t1 = parse_manual_target("192.168.1.25:53317", None).unwrap();
        assert_eq!(t1.ip, "192.168.1.25");
        assert_eq!(t1.port, 53317);

        let t2 = parse_manual_target("localhost:55000", None).unwrap();
        assert_eq!(t2.ip, "127.0.0.1");
        assert_eq!(t2.port, 55000);

        let qr = QrConnectionPayload {
            v: 1,
            ip: "10.0.0.7".to_string(),
            port: 53317,
            fp: "deadbeef".to_string(),
            name: "Pixel-8".to_string(),
            os: DeviceOs::Android,
            code: encode_room_code(Ipv4Addr::new(10, 0, 0, 7), 53317),
        };
        let json = serde_json::to_string(&qr).unwrap();
        let t3 = parse_manual_target(&json, None).unwrap();
        assert_eq!(t3.ip, "10.0.0.7");
        assert_eq!(t3.expected_fingerprint.as_deref(), Some("deadbeef"));
    }
}
