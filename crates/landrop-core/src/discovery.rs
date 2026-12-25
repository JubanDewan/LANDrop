use crate::error::{LandropError, Result};
use crate::identity::{
    format_ip_short, DeviceOs, DEFAULT_DISCOVERY_PORT, MDNS_SERVICE_TYPE, MULTICAST_ADDR,
};
use crate::protocol::DeviceInfo;
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{Ipv4Addr, SocketAddr, SocketAddrV4};
use std::sync::{Arc, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::net::UdpSocket;
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub alias: String,
    pub os: DeviceOs,
    pub ip: String,
    pub ip_short: String,
    pub port: u16,
    pub fingerprint: String,
    pub room_code: String,
    pub source: String,
    pub first_seen_ms: i64,
    pub last_seen_ms: i64,
    pub is_new: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum UdpDiscoveryPacket {
    Announce {
        device: DeviceInfo,
    },
    Goodbye {
        device_id: String,
    },
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Dual-engine LAN discovery service:
/// 1. mDNS (`_dropapp._tcp.local.`) for standard zero-config LAN discovery.
/// 2. UDP Multicast (`224.0.0.167:53318`) + Broadcast fallback for networks/OSes with flaky mDNS
///    and same-machine multi-instance discovery.
pub struct DiscoveryService {
    local_info: Arc<RwLock<DeviceInfo>>,
    peers: Arc<RwLock<HashMap<String, DiscoveredPeer>>>,
    tx: broadcast::Sender<Vec<DiscoveredPeer>>,
    cancel: CancellationToken,
    discovery_port: u16,
}

impl DiscoveryService {
    pub fn start(local_info: DeviceInfo, discovery_port: Option<u16>) -> Result<Arc<Self>> {
        let port = discovery_port.unwrap_or(DEFAULT_DISCOVERY_PORT);
        let (tx, _) = broadcast::channel(64);
        let svc = Arc::new(Self {
            local_info: Arc::new(RwLock::new(local_info)),
            peers: Arc::new(RwLock::new(HashMap::new())),
            tx,
            cancel: CancellationToken::new(),
            discovery_port: port,
        });

        svc.spawn_mdns_loop();
        svc.spawn_udp_loop();
        svc.spawn_expiry_loop();

        Ok(svc)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<Vec<DiscoveredPeer>> {
        self.tx.subscribe()
    }

    pub fn peers(&self) -> Vec<DiscoveredPeer> {
        let now = now_ms();
        let Ok(guard) = self.peers.read() else {
            return Vec::new();
        };
        let mut list: Vec<DiscoveredPeer> = guard
            .values()
            .cloned()
            .map(|mut p| {
                p.is_new = now.saturating_sub(p.first_seen_ms) < 3500;
                p
            })
            .collect();
        list.sort_by(|a, b| a.alias.to_lowercase().cmp(&b.alias.to_lowercase()));
        list
    }

    pub fn update_local_alias(&self, new_alias: String) {
        if let Ok(mut guard) = self.local_info.write() {
            guard.alias = new_alias;
        }
    }

    /// Manually inserts or updates a peer discovered via QR code, IP:Port, or Room Code fallback
    /// (bypassing AP Isolation).
    pub fn upsert_manual_peer(&self, info: DeviceInfo) {
        self.upsert_peer(info, "manual");
    }

    pub fn trigger_announce(&self) {
        let Some(local) = self.local_info.read().ok().map(|d| d.clone()) else {
            return;
        };
        let port = self.discovery_port;
        tokio::spawn(async move {
            let Ok(sock) = create_reusable_udp_socket(0) else {
                return;
            };
            let pkt = UdpDiscoveryPacket::Announce {
                device: local.clone(),
            };
            let Ok(bytes) = serde_json::to_vec(&pkt) else {
                return;
            };
            let mcast = SocketAddr::V4(SocketAddrV4::new(MULTICAST_ADDR, port));
            let bcast = SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, port));
            let _ = sock.send_to(&bytes, mcast).await;
            let _ = sock.send_to(&bytes, bcast).await;
            if let Ok(ip) = local.ip.parse::<Ipv4Addr>() {
                let octets = ip.octets();
                if octets[0] != 127 {
                    let directed = SocketAddr::V4(SocketAddrV4::new(
                        Ipv4Addr::new(octets[0], octets[1], octets[2], 255),
                        port,
                    ));
                    let _ = sock.send_to(&bytes, directed).await;
                }
            }
        });
    }

    pub fn shutdown(&self) {
        self.cancel.cancel();
    }

    fn upsert_peer(&self, info: DeviceInfo, source: &str) {
        let my_id = self
            .local_info
            .read()
            .map(|d| d.device_id.clone())
            .unwrap_or_default();
        if info.device_id == my_id {
            return;
        }
        let now = now_ms();
        let changed = {
            let Ok(mut guard) = self.peers.write() else {
                return;
            };
            let first_seen = guard
                .get(&info.device_id)
                .map(|existing| existing.first_seen_ms)
                .unwrap_or(now);
            let is_new = now.saturating_sub(first_seen) < 3500;
            let peer = DiscoveredPeer {
                device_id: info.device_id.clone(),
                alias: info.alias,
                os: info.os,
                ip_short: format_ip_short(&info.ip),
                ip: info.ip,
                port: info.port,
                fingerprint: info.fingerprint,
                room_code: info.room_code,
                source: source.to_string(),
                first_seen_ms: first_seen,
                last_seen_ms: now,
                is_new,
            };
            let prev = guard.insert(info.device_id, peer.clone());
            match prev {
                None => true,
                Some(old) => {
                    old.alias != peer.alias
                        || old.ip != peer.ip
                        || old.port != peer.port
                        || old.fingerprint != peer.fingerprint
                        || old.source != peer.source
                }
            }
        };

        if changed {
            let _ = self.tx.send(self.peers());
        }
    }

    fn remove_peer(&self, device_id: &str) {
        let removed = self
            .peers
            .write()
            .map(|mut g| g.remove(device_id).is_some())
            .unwrap_or(false);
        if removed {
            let _ = self.tx.send(self.peers());
        }
    }

    fn spawn_expiry_loop(self: &Arc<Self>) {
        let svc = Arc::clone(self);
        tokio::spawn(async move {
            let mut interval = tokio::time::interval(Duration::from_secs(2));
            loop {
                tokio::select! {
                    _ = svc.cancel.cancelled() => break,
                    _ = interval.tick() => {
                        let cutoff = now_ms() - 12_000;
                        let mut changed = false;
                        if let Ok(mut guard) = svc.peers.write() {
                            let before = guard.len();
                            guard.retain(|_, p| p.source == "manual" || p.last_seen_ms >= cutoff);
                            if guard.len() != before {
                                changed = true;
                            }
                        }
                        if changed {
                            let _ = svc.tx.send(svc.peers());
                        }
                    }
                }
            }
        });
    }

    fn spawn_mdns_loop(self: &Arc<Self>) {
        let svc = Arc::clone(self);
        tokio::spawn(async move {
            let Ok(mdns) = ServiceDaemon::new() else {
                tracing::warn!("mDNS daemon unavailable; falling back to UDP discovery only");
                return;
            };

            let local = match svc.local_info.read() {
                Ok(g) => g.clone(),
                Err(_) => return,
            };

            let instance_name = format!("landrop-{}", &local.device_id[..8.min(local.device_id.len())]);
            let host_name = format!("{}.local.", instance_name);
            let props = [
                ("id", local.device_id.as_str()),
                ("name", local.alias.as_str()),
                ("os", local.os.label()),
                ("fp", local.fingerprint.as_str()),
                ("code", local.room_code.as_str()),
            ];

            if let Ok(svc_info) = ServiceInfo::new(
                MDNS_SERVICE_TYPE,
                &instance_name,
                &host_name,
                local.ip.as_str(),
                local.port,
                &props[..],
            ) {
                if let Err(e) = mdns.register(svc_info) {
                    tracing::debug!("mDNS register skipped: {}", e);
                }
            }

            let Ok(receiver) = mdns.browse(MDNS_SERVICE_TYPE) else {
                return;
            };

            loop {
                if svc.cancel.is_cancelled() {
                    let _ = mdns.shutdown();
                    break;
                }
                match receiver.recv_timeout(Duration::from_millis(500)) {
                    Ok(ServiceEvent::ServiceResolved(info)) => {
                        let Some(id) = info.get_property_val_str("id") else {
                            continue;
                        };
                        let name = info
                            .get_property_val_str("name")
                            .unwrap_or("LANDrop")
                            .to_string();
                        let fp = info
                            .get_property_val_str("fp")
                            .unwrap_or_default()
                            .to_string();
                        let code = info
                            .get_property_val_str("code")
                            .unwrap_or_default()
                            .to_string();
                        let os = match info
                            .get_property_val_str("os")
                            .unwrap_or("")
                            .to_ascii_lowercase()
                            .as_str()
                        {
                            "windows" => DeviceOs::Windows,
                            "android" => DeviceOs::Android,
                            "macos" => DeviceOs::Macos,
                            "linux" => DeviceOs::Linux,
                            "ios" => DeviceOs::Ios,
                            _ => DeviceOs::Unknown,
                        };
                        let ip = info
                            .get_addresses_v4()
                            .into_iter()
                            .next()
                            .map(|a| a.to_string())
                            .unwrap_or_default();
                        if ip.is_empty() {
                            continue;
                        }
                        let peer = DeviceInfo::new(
                            id.to_string(),
                            name,
                            os,
                            ip,
                            info.get_port(),
                            fp,
                            code,
                        );
                        svc.upsert_peer(peer, "mdns");
                    }
                    Ok(ServiceEvent::ServiceRemoved(_, fullname)) => {
                        tracing::debug!("mDNS peer removed: {}", fullname);
                    }
                    _ => {
                        tokio::task::yield_now().await;
                    }
                }
            }
        });
    }

    fn spawn_udp_loop(self: &Arc<Self>) {
        let svc = Arc::clone(self);
        tokio::spawn(async move {
            let socket = match create_reusable_udp_socket(svc.discovery_port) {
                Ok(s) => s,
                Err(e) => {
                    tracing::warn!("UDP discovery listener unavailable: {}", e);
                    return;
                }
            };
            let socket = Arc::new(socket);

            // Sender heartbeat task
            let send_sock = Arc::clone(&socket);
            let send_svc = Arc::clone(&svc);
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(Duration::from_millis(2500));
                let mcast_dest = SocketAddr::V4(SocketAddrV4::new(MULTICAST_ADDR, send_svc.discovery_port));
                let bcast_dest =
                    SocketAddr::V4(SocketAddrV4::new(Ipv4Addr::BROADCAST, send_svc.discovery_port));

                loop {
                    tokio::select! {
                        _ = send_svc.cancel.cancelled() => {
                            let bye_bytes = send_svc.local_info.read().ok().and_then(|local| {
                                let bye = UdpDiscoveryPacket::Goodbye { device_id: local.device_id.clone() };
                                serde_json::to_vec(&bye).ok()
                            });
                            if let Some(bytes) = bye_bytes {
                                let _ = send_sock.send_to(&bytes, mcast_dest).await;
                                let _ = send_sock.send_to(&bytes, bcast_dest).await;
                            }
                            break;
                        }
                        _ = tick.tick() => {
                            let packet = send_svc.local_info.read().ok().map(|d| UdpDiscoveryPacket::Announce {
                                device: d.clone(),
                            });
                            if let Some(pkt) = packet {
                                if let Ok(bytes) = serde_json::to_vec(&pkt) {
                                    let _ = send_sock.send_to(&bytes, mcast_dest).await;
                                    let _ = send_sock.send_to(&bytes, bcast_dest).await;
                                    if let UdpDiscoveryPacket::Announce { ref device } = pkt {
                                        if let Ok(ip) = device.ip.parse::<Ipv4Addr>() {
                                            let octets = ip.octets();
                                            if octets[0] != 127 {
                                                let directed = SocketAddr::V4(SocketAddrV4::new(
                                                    Ipv4Addr::new(octets[0], octets[1], octets[2], 255),
                                                    send_svc.discovery_port,
                                                ));
                                                let _ = send_sock.send_to(&bytes, directed).await;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });

            // Receiver task
            let mut buf = vec![0u8; 4096];
            loop {
                tokio::select! {
                    _ = svc.cancel.cancelled() => break,
                    res = socket.recv_from(&mut buf) => {
                        let Ok((n, src_addr)) = res else {
                            continue;
                        };
                        let Ok(pkt) = serde_json::from_slice::<UdpDiscoveryPacket>(&buf[..n]) else {
                            continue;
                        };
                        match pkt {
                            UdpDiscoveryPacket::Announce { mut device } => {
                                if device.ip.is_empty()
                                    || device.ip == "0.0.0.0"
                                    || (device.ip == "127.0.0.1" && !src_addr.ip().is_loopback())
                                {
                                    device.ip = src_addr.ip().to_string();
                                }
                                svc.upsert_peer(device, "udp");
                            }
                            UdpDiscoveryPacket::Goodbye { device_id } => {
                                svc.remove_peer(&device_id);
                            }
                        }
                    }
                }
            }
        });
    }
}

fn create_reusable_udp_socket(port: u16) -> Result<UdpSocket> {
    let sock = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| LandropError::Discovery(e.to_string()))?;
    sock.set_reuse_address(true)
        .map_err(|e| LandropError::Discovery(e.to_string()))?;
    sock.set_broadcast(true)
        .map_err(|e| LandropError::Discovery(e.to_string()))?;
    let bind_addr = SocketAddrV4::new(Ipv4Addr::UNSPECIFIED, port);
    sock.bind(&bind_addr.into())
        .map_err(|e| LandropError::Discovery(format!("UDP bind :{} failed: {}", port, e)))?;
    let _ = sock.join_multicast_v4(&MULTICAST_ADDR, &Ipv4Addr::UNSPECIFIED);
    let _ = sock.set_multicast_loop_v4(true);
    sock.set_nonblocking(true)
        .map_err(|e| LandropError::Discovery(e.to_string()))?;
    let std_sock: std::net::UdpSocket = sock.into();
    UdpSocket::from_std(std_sock).map_err(|e| LandropError::Discovery(e.to_string()))
}
