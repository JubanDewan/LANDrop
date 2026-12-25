use landrop_core::{
    clamp_parallel_streams, default_config_dir, default_device_alias, default_download_dir,
    detect_local_ipv4, detect_network_status, encode_room_code, parse_manual_target, probe_peer,
    render_qr_svg, send_paths, send_text, ApprovalCallback, ConflictPolicy, DeviceInfo, DeviceOs,
    DiscoveredPeer, DiscoveryService, EphemeralTlsIdentity, HistoryEntry, HistoryStore,
    IncomingOfferEvent, NetworkStatus, PeerEndpoint, QrConnectionPayload, SendOptions,
    ServerConfigOptions, TransferDirection, TransferKind, TransferPhase, TransferProgressEvent,
    TransferServer, UserApprovalDecision, DEFAULT_PARALLEL_STREAMS,
    DEFAULT_SEGMENT_THRESHOLD_BYTES, DEFAULT_TRANSFER_PORT,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn default_parallel_streams_setting() -> usize {
    DEFAULT_PARALLEL_STREAMS
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub alias: String,
    pub theme_mode: String, // "system" | "light" | "dark"
    pub save_dir: String,
    pub default_conflict_policy: ConflictPolicy,
    pub chunk_size_kb: usize,
    #[serde(default = "default_parallel_streams_setting")]
    pub parallel_streams: usize,
    pub port: u16,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            alias: default_device_alias(),
            theme_mode: "system".to_string(),
            save_dir: default_download_dir().to_string_lossy().to_string(),
            default_conflict_policy: ConflictPolicy::KeepBoth,
            chunk_size_kb: 256,
            parallel_streams: DEFAULT_PARALLEL_STREAMS,
            port: DEFAULT_TRANSFER_PORT,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct AppSnapshot {
    pub self_info: DeviceInfo,
    pub network: NetworkStatus,
    pub peers: Vec<DiscoveredPeer>,
    pub history: Vec<HistoryEntry>,
    pub settings: AppSettings,
    pub active_transfers: Vec<TransferProgressEvent>,
    pub pending_offers: Vec<IncomingOfferEvent>,
    pub qr_svg: String,
    pub qr_payload: String,
}

struct PendingOfferEntry {
    event: IncomingOfferEvent,
    reply: oneshot::Sender<UserApprovalDecision>,
}

#[derive(Clone)]
struct ResumableSendContext {
    endpoint: PeerEndpoint,
    paths: Vec<PathBuf>,
    cancel: CancellationToken,
}

pub struct AppState {
    settings: Mutex<AppSettings>,
    settings_path: PathBuf,
    history_store: Arc<HistoryStore>,
    server: Arc<TransferServer>,
    discovery: Arc<DiscoveryService>,
    pending_offers: Arc<Mutex<HashMap<String, PendingOfferEntry>>>,
    active_transfers: Arc<Mutex<HashMap<String, TransferProgressEvent>>>,
    outgoing_contexts: Arc<Mutex<HashMap<String, ResumableSendContext>>>,
}

impl AppState {
    fn load_settings(path: &PathBuf, fallback_save_dir: &PathBuf) -> AppSettings {
        if let Ok(bytes) = std::fs::read(path) {
            if let Ok(mut s) = serde_json::from_slice::<AppSettings>(&bytes) {
                if s.save_dir.trim().is_empty() {
                    s.save_dir = fallback_save_dir.to_string_lossy().to_string();
                }
                return s;
            }
        }
        AppSettings {
            save_dir: fallback_save_dir.to_string_lossy().to_string(),
            ..AppSettings::default()
        }
    }

    fn save_settings_disk(&self, settings: &AppSettings) -> Result<(), String> {
        if let Some(parent) = self.settings_path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(settings).map_err(|e| e.to_string())?;
        std::fs::write(&self.settings_path, bytes).map_err(|e| e.to_string())
    }

    fn build_qr(&self) -> (String, String) {
        let info = self.server.local_info();
        let payload = QrConnectionPayload {
            v: 1,
            ip: info.ip.clone(),
            port: info.port,
            fp: info.fingerprint.clone(),
            name: info.alias.clone(),
            os: info.os,
            code: info.room_code.clone(),
        };
        let json = serde_json::to_string(&payload).unwrap_or_default();
        let svg = render_qr_svg(&json).unwrap_or_default();
        (svg, json)
    }

    fn snapshot(&self) -> AppSnapshot {
        let self_info = self.server.local_info();
        let network = detect_network_status();
        let peers = self.discovery.peers();
        let history = self.history_store.load();
        let settings = self.settings.lock().unwrap().clone();
        let active_transfers = self
            .active_transfers
            .lock()
            .unwrap()
            .values()
            .cloned()
            .collect();
        let pending_offers = self
            .pending_offers
            .lock()
            .unwrap()
            .values()
            .map(|p| p.event.clone())
            .collect();
        let (qr_svg, qr_payload) = self.build_qr();

        AppSnapshot {
            self_info,
            network,
            peers,
            history,
            settings,
            active_transfers,
            pending_offers,
            qr_svg,
            qr_payload,
        }
    }
}

#[tauri::command]
fn get_app_snapshot(state: State<'_, Arc<AppState>>) -> AppSnapshot {
    state.snapshot()
}

#[tauri::command]
fn refresh_network_and_peers(state: State<'_, Arc<AppState>>) -> AppSnapshot {
    state.snapshot()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    settings: AppSettings,
) -> Result<AppSnapshot, String> {
    let trimmed_alias = settings.alias.trim();
    if trimmed_alias.is_empty() {
        return Err("Nama perangkat tidak boleh kosong.".to_string());
    }
    let mut clean = settings.clone();
    clean.alias = trimmed_alias.to_string();
    clean.chunk_size_kb = clean.chunk_size_kb.clamp(64, 1024);
    clean.parallel_streams = clamp_parallel_streams(clean.parallel_streams);

    let save_path = PathBuf::from(&clean.save_dir);
    state
        .server
        .set_save_dir(save_path)
        .map_err(|e| format!("Folder tujuan tidak dapat dibuat: {}", e))?;
    state.server.set_alias(clean.alias.clone());
    state
        .server
        .set_default_conflict_policy(clean.default_conflict_policy);
    state.discovery.update_local_alias(clean.alias.clone());

    {
        let mut guard = state.settings.lock().unwrap();
        *guard = clean.clone();
    }
    state.save_settings_disk(&clean)?;

    let snap = state.snapshot();
    let _ = app.emit("snapshot-updated", &snap);
    Ok(snap)
}

#[tauri::command]
async fn connect_manual_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    input: String,
) -> Result<DiscoveredPeer, String> {
    let local_ip = detect_local_ipv4();
    let target = parse_manual_target(&input, local_ip).map_err(|e| e.to_string())?;
    let info = probe_peer(&target.ip, target.port, target.expected_fingerprint)
        .await
        .map_err(|e| format!("Gagal terhubung ke {}:{}: {}", target.ip, target.port, e))?;

    state.discovery.upsert_manual_peer(info.clone());
    let peers = state.discovery.peers();
    let _ = app.emit("peers-updated", &peers);

    peers
        .into_iter()
        .find(|p| p.device_id == info.device_id)
        .ok_or_else(|| "Perangkat berhasil dihubungi tetapi gagal didaftarkan.".to_string())
}

#[tauri::command]
async fn send_files_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    peer_id: String,
    paths: Vec<String>,
) -> Result<String, String> {
    if paths.is_empty() {
        return Err("Pilih minimal satu file atau folder untuk dikirim.".to_string());
    }
    let peer = state
        .discovery
        .peers()
        .into_iter()
        .find(|p| p.device_id == peer_id)
        .ok_or_else(|| "Perangkat tujuan tidak lagi ditemukan.".to_string())?;

    let path_bufs: Vec<PathBuf> = paths.into_iter().map(PathBuf::from).collect();
    let transfer_id = uuid::Uuid::new_v4().to_string();
    let endpoint = PeerEndpoint {
        ip: peer.ip.clone(),
        port: peer.port,
        expected_fingerprint: if peer.fingerprint.is_empty() {
            None
        } else {
            Some(peer.fingerprint.clone())
        },
        alias_hint: Some(peer.alias.clone()),
        os_hint: Some(peer.os),
    };

    spawn_outgoing_transfer(
        app,
        Arc::clone(&state),
        transfer_id.clone(),
        endpoint,
        path_bufs,
    );

    Ok(transfer_id)
}

#[tauri::command]
async fn resume_transfer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<(), String> {
    let ctx = {
        let guard = state.outgoing_contexts.lock().unwrap();
        guard.get(&transfer_id).cloned()
    }
    .ok_or_else(|| "Sesi transfer untuk dilanjutkan tidak ditemukan.".to_string())?;

    spawn_outgoing_transfer(
        app,
        Arc::clone(&state),
        transfer_id,
        ctx.endpoint,
        ctx.paths,
    );
    Ok(())
}

fn spawn_outgoing_transfer(
    app: AppHandle,
    state: Arc<AppState>,
    transfer_id: String,
    endpoint: PeerEndpoint,
    paths: Vec<PathBuf>,
) {
    let cancel = CancellationToken::new();
    {
        let mut map = state.outgoing_contexts.lock().unwrap();
        map.insert(
            transfer_id.clone(),
            ResumableSendContext {
                endpoint: endpoint.clone(),
                paths: paths.clone(),
                cancel: cancel.clone(),
            },
        );
    }

    let sender_info = state.server.local_info();
    let (chunk_size, parallel_streams) = {
        let s = state.settings.lock().unwrap();
        (s.chunk_size_kb * 1024, clamp_parallel_streams(s.parallel_streams))
    };
    let state_cb = Arc::clone(&state);
    let app_cb = app.clone();

    let progress_cb = Arc::new(move |evt: TransferProgressEvent| {
        if let Ok(mut map) = state_cb.active_transfers.lock() {
            map.insert(evt.transfer_id.clone(), evt.clone());
        }
        let _ = app_cb.emit("transfer-progress", &evt);
    });

    let options = SendOptions {
        transfer_id: Some(transfer_id.clone()),
        chunk_size: Some(chunk_size),
        parallel_streams,
        segment_threshold_bytes: DEFAULT_SEGMENT_THRESHOLD_BYTES,
        approval_timeout_secs: 30,
        auto_reconnect_attempts: 2,
        cancel,
        fault_abort_after_bytes: None,
    };

    tauri::async_runtime::spawn(async move {
        let res = send_paths(
            endpoint.clone(),
            sender_info,
            &paths,
            options,
            Some(progress_cb),
        )
        .await;

        let last_evt = state
            .active_transfers
            .lock()
            .unwrap()
            .get(&transfer_id)
            .cloned();

        match res {
            Ok(report) => {
                if let Some(evt) = last_evt {
                    let entry = HistoryEntry {
                        id: report.transfer_id.clone(),
                        direction: TransferDirection::Send,
                        kind: evt.kind,
                        title: evt.title,
                        total_size: report.total_bytes,
                        file_count: report.file_count,
                        peer_name: evt.peer_name,
                        peer_os: evt.peer_os,
                        peer_ip: evt.peer_ip,
                        timestamp_ms: now_ms(),
                        status: TransferPhase::Completed,
                        sha256_verified: true,
                        save_path: paths.first().map(|p| p.to_string_lossy().to_string()),
                        text_content: None,
                    };
                    if let Ok(updated) = state.history_store.append(entry) {
                        let _ = app.emit("history-updated", &updated);
                    }
                }
                state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
            }
            Err(err) => {
                tracing::warn!("Outgoing transfer {} ended: {}", transfer_id, err);
                let is_resumable = matches!(
                    err,
                    landrop_core::LandropError::Interrupted {
                        resumable: true,
                        ..
                    }
                );
                if !is_resumable {
                    state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
                }
            }
        }
    });
}

#[tauri::command]
async fn cancel_transfer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
) -> Result<(), String> {
    if let Some(ctx) = state.outgoing_contexts.lock().unwrap().remove(&transfer_id) {
        ctx.cancel.cancel();
    }
    state
        .server
        .cancel_session_by_transfer_id(&transfer_id)
        .await;
    if let Ok(mut map) = state.active_transfers.lock() {
        if let Some(evt) = map.get_mut(&transfer_id) {
            evt.phase = TransferPhase::Cancelled;
            evt.resumable = false;
            evt.error_message = Some("Transfer dibatalkan".to_string());
            let _ = app.emit("transfer-progress", evt.clone());
        }
    }
    Ok(())
}

#[tauri::command]
fn dismiss_transfer(state: State<'_, Arc<AppState>>, transfer_id: String) {
    if let Ok(mut map) = state.active_transfers.lock() {
        map.remove(&transfer_id);
    }
}

#[tauri::command]
fn respond_to_offer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
    accepted: bool,
    conflict_policy: ConflictPolicy,
    per_file_policy: HashMap<String, ConflictPolicy>,
) -> Result<(), String> {
    let entry = state
        .pending_offers
        .lock()
        .unwrap()
        .remove(&transfer_id)
        .ok_or_else(|| "Permintaan transfer sudah tidak aktif atau kedaluwarsa.".to_string())?;

    let decision = UserApprovalDecision {
        accepted,
        conflict_policy,
        per_file_policy,
        reject_reason: if accepted {
            None
        } else {
            Some("Ditolak oleh penerima".to_string())
        },
    };
    let _ = entry.reply.send(decision);
    let _ = app.emit("offer-resolved", &transfer_id);
    Ok(())
}

#[tauri::command]
async fn send_text_to_peer(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    peer_id: String,
    text: String,
) -> Result<(), String> {
    if text.trim().is_empty() {
        return Err("Teks tidak boleh kosong.".to_string());
    }
    let peer = state
        .discovery
        .peers()
        .into_iter()
        .find(|p| p.device_id == peer_id)
        .ok_or_else(|| "Perangkat tujuan tidak ditemukan.".to_string())?;

    let endpoint = PeerEndpoint {
        ip: peer.ip.clone(),
        port: peer.port,
        expected_fingerprint: if peer.fingerprint.is_empty() {
            None
        } else {
            Some(peer.fingerprint.clone())
        },
        alias_hint: Some(peer.alias.clone()),
        os_hint: Some(peer.os),
    };

    let sender_info = state.server.local_info();
    let resp = send_text(&endpoint, sender_info, text.clone())
        .await
        .map_err(|e| e.to_string())?;

    let preview: String = text.chars().take(80).collect();
    let entry = HistoryEntry {
        id: resp.received_id,
        direction: TransferDirection::Send,
        kind: TransferKind::Text,
        title: preview,
        total_size: text.len() as u64,
        file_count: 1,
        peer_name: peer.alias,
        peer_os: peer.os,
        peer_ip: peer.ip,
        timestamp_ms: now_ms(),
        status: TransferPhase::Completed,
        sha256_verified: true,
        save_path: None,
        text_content: Some(text),
    };
    if let Ok(updated) = state.history_store.append(entry) {
        let _ = app.emit("history-updated", &updated);
    }

    Ok(())
}

#[tauri::command]
fn clear_history(app: AppHandle, state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.history_store.clear().map_err(|e| e.to_string())?;
    let empty: Vec<HistoryEntry> = Vec::new();
    let _ = app.emit("history-updated", &empty);
    Ok(())
}

#[tauri::command]
fn open_in_file_manager(path: String) -> Result<(), String> {
    let p = PathBuf::from(&path);
    let target = if p.is_file() {
        p.parent().map(|d| d.to_path_buf()).unwrap_or(p)
    } else {
        p
    };
    if !target.exists() {
        return Err(format!("Lokasi tidak ditemukan: {}", target.display()));
    }
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("explorer")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(target_os = "linux")]
    {
        std::process::Command::new("xdg-open")
            .arg(&target)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .init();

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let config_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| default_config_dir());
            let _ = std::fs::create_dir_all(&config_dir);

            let fallback_save_dir = app
                .path()
                .download_dir()
                .map(|d| d.join("LANDrop"))
                .ok()
                .filter(|d| std::fs::create_dir_all(d).is_ok())
                .unwrap_or_else(|| {
                    let local_dl = config_dir.join("Downloads");
                    let _ = std::fs::create_dir_all(&local_dl);
                    local_dl
                });

            let settings_path = config_dir.join("settings.json");
            let history_path = config_dir.join("history.json");
            let mut settings = AppState::load_settings(&settings_path, &fallback_save_dir);
            if std::fs::create_dir_all(&settings.save_dir).is_err() {
                settings.save_dir = fallback_save_dir.to_string_lossy().to_string();
            }
            let history_store = Arc::new(HistoryStore::new(history_path.clone()));

            let local_ip = detect_local_ipv4().unwrap_or(Ipv4Addr::LOCALHOST);
            let tls_identity = EphemeralTlsIdentity::generate(
                &settings.alias,
                Some(IpAddr::V4(local_ip)),
            )
            .expect("Failed to generate ephemeral TLS certificate");

            let device_id = uuid::Uuid::new_v4().to_string();
            let room_code = encode_room_code(local_ip, settings.port);
            let local_info = DeviceInfo::new(
                device_id,
                settings.alias.clone(),
                DeviceOs::current(),
                local_ip.to_string(),
                settings.port,
                tls_identity.fingerprint.clone(),
                room_code,
            );

            let pending_offers: Arc<Mutex<HashMap<String, PendingOfferEntry>>> =
                Arc::new(Mutex::new(HashMap::new()));
            let active_transfers: Arc<Mutex<HashMap<String, TransferProgressEvent>>> =
                Arc::new(Mutex::new(HashMap::new()));

            let app_handle_offer = app.handle().clone();
            let pending_cb = Arc::clone(&pending_offers);
            let approval_cb: ApprovalCallback = Arc::new(move |evt, reply| {
                let tid = evt.offer.transfer_id.clone();
                if let Ok(mut map) = pending_cb.lock() {
                    map.insert(
                        tid,
                        PendingOfferEntry {
                            event: evt.clone(),
                            reply,
                        },
                    );
                }
                let _ = app_handle_offer.emit("incoming-offer", &evt);
            });

            let bind_port = settings.port;
            let save_dir = PathBuf::from(&settings.save_dir);
            let conflict_policy = settings.default_conflict_policy;

            let (server, discovery) = tauri::async_runtime::block_on(async {
                let primary = TransferServer::start(
                    local_info.clone(),
                    tls_identity.clone(),
                    ServerConfigOptions {
                        bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), bind_port),
                        save_dir: save_dir.clone(),
                        history_path: Some(history_path.clone()),
                        default_conflict_policy: conflict_policy,
                        approval_timeout_secs: 30,
                        disk_space_probe: None,
                    },
                    approval_cb.clone(),
                )
                .await;
                let server = match primary {
                    Ok(s) => s,
                    Err(_) => {
                        // If default port 53317 is already occupied (e.g. second local instance),
                        // bind cleanly to an ephemeral port.
                        TransferServer::start(
                            local_info.clone(),
                            tls_identity.clone(),
                            ServerConfigOptions {
                                bind_addr: SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
                                save_dir,
                                history_path: Some(history_path.clone()),
                                default_conflict_policy: conflict_policy,
                                approval_timeout_secs: 30,
                                disk_space_probe: None,
                            },
                            approval_cb,
                        )
                        .await
                        .expect("Failed to start LANDrop TLS server")
                    }
                };

                let actual_port = server.local_addr.port();
                let mut disc_info = server.local_info();
                disc_info.room_code = encode_room_code(local_ip, actual_port);
                let discovery = DiscoveryService::start(disc_info, None)
                    .expect("Failed to start LAN discovery service");

                (server, discovery)
            });

            // Forward discovery updates to WebView
            let mut rx_peers = discovery.subscribe();
            let app_peers = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                while let Ok(peers) = rx_peers.recv().await {
                    let _ = app_peers.emit("peers-updated", &peers);
                }
            });

            // Forward incoming transfer progress & history updates to WebView
            let mut rx_prog = server.subscribe_progress();
            let app_prog = app.handle().clone();
            let active_prog = Arc::clone(&active_transfers);
            let hist_prog = Arc::clone(&history_store);
            tauri::async_runtime::spawn(async move {
                while let Ok(evt) = rx_prog.recv().await {
                    if let Ok(mut map) = active_prog.lock() {
                        map.insert(evt.transfer_id.clone(), evt.clone());
                    }
                    let _ = app_prog.emit("transfer-progress", &evt);
                    if matches!(evt.phase, TransferPhase::Completed | TransferPhase::Cancelled) {
                        let _ = app_prog.emit("history-updated", &hist_prog.load());
                    }
                }
            });

            // Forward received text/clipboard messages to WebView
            let mut rx_text = server.subscribe_text();
            let app_text = app.handle().clone();
            let hist_text = Arc::clone(&history_store);
            tauri::async_runtime::spawn(async move {
                while let Ok(evt) = rx_text.recv().await {
                    let _ = app_text.emit("text-received", &evt);
                    let _ = app_text.emit("history-updated", &hist_text.load());
                }
            });

            let state = Arc::new(AppState {
                settings: Mutex::new(settings),
                settings_path,
                history_store,
                server,
                discovery,
                pending_offers,
                active_transfers,
                outgoing_contexts: Arc::new(Mutex::new(HashMap::new())),
            });

            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_app_snapshot,
            refresh_network_and_peers,
            update_settings,
            connect_manual_peer,
            send_files_to_peer,
            resume_transfer,
            cancel_transfer,
            dismiss_transfer,
            respond_to_offer,
            send_text_to_peer,
            clear_history,
            open_in_file_manager,
        ])
        .run(tauri::generate_context!())
        .expect("error while running LANDrop Tauri application");
}
