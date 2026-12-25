use landrop_core::{
    clamp_parallel_streams, default_config_dir, default_device_alias, default_download_dir,
    detect_local_ipv4, detect_network_status, encode_room_code, parse_manual_target, probe_peer,
    render_qr_svg, send_paths, send_text, ApprovalCallback, ConflictPolicy, DeviceInfo, DeviceOs,
    DiscoveredPeer, DiscoveryService, EphemeralTlsIdentity, FileProgressSnapshot, HistoryEntry,
    HistoryStore, IncomingOfferEvent, NetworkStatus, PeerEndpoint, QrConnectionPayload,
    SendOptions, ServerConfigOptions, TransferDirection, TransferKind, TransferPhase,
    TransferProgressEvent, TransferServer, UserApprovalDecision, DEFAULT_PARALLEL_STREAMS,
    DEFAULT_SEGMENT_THRESHOLD_BYTES, DEFAULT_TRANSFER_PORT,
};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_fs::{FilePath, FsExt, OpenOptions};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

#[cfg(target_os = "android")]
const ANDROID_PUBLIC_DOWNLOAD_DIR: &str = "/storage/emulated/0/Download/LAN-Drop";

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn default_parallel_streams_setting() -> usize {
    DEFAULT_PARALLEL_STREAMS
}

fn is_dir_writable(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".landrop_probe_{}", uuid::Uuid::new_v4()));
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&probe)
    {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn detect_default_save_dir(app: &AppHandle, config_dir: &Path) -> PathBuf {
    #[cfg(target_os = "android")]
    {
        let public_dir = PathBuf::from(ANDROID_PUBLIC_DOWNLOAD_DIR);
        if is_dir_writable(&public_dir) {
            return public_dir;
        }
        let staging = config_dir.join("LAN-Drop-Staging");
        let _ = std::fs::create_dir_all(&staging);
        return staging;
    }

    #[cfg(not(target_os = "android"))]
    {
        if let Ok(dl) = app.path().download_dir() {
            let candidate = dl.join("LAN-Drop");
            if is_dir_writable(&candidate) {
                return candidate;
            }
        }
        let core_default = default_download_dir();
        if is_dir_writable(&core_default) {
            return core_default;
        }
        let fallback = config_dir.join("LAN-Drop");
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    }
}

fn sanitize_filename(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            _ => c,
        })
        .collect();
    let trimmed = cleaned.trim().trim_matches('.');
    if trimmed.is_empty() {
        format!("file_{}", now_ms())
    } else {
        trimmed.to_string()
    }
}

fn percent_decode_lossy(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn derive_name_from_uri(uri_str: &str) -> String {
    let decoded = percent_decode_lossy(uri_str);
    let tail = decoded
        .rsplit(['/', ':'])
        .find(|seg| !seg.trim().is_empty())
        .unwrap_or("file");
    let without_query = tail.split('?').next().unwrap_or(tail);
    sanitize_filename(without_query)
}

fn unique_file_in_dir(dir: &Path, filename: &str) -> PathBuf {
    let base = Path::new(filename);
    let initial = dir.join(filename);
    if !initial.exists() {
        return initial;
    }
    let stem = base
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    let ext = base.extension().map(|e| e.to_string_lossy().to_string());
    for idx in 1u32..=10_000 {
        let name = match &ext {
            Some(e) if !e.is_empty() => format!("{} ({}).{}", stem, idx, e),
            _ => format!("{} ({})", stem, idx),
        };
        let cand = dir.join(name);
        if !cand.exists() {
            return cand;
        }
    }
    dir.join(format!("{}_{}", stem, uuid::Uuid::new_v4()))
}

fn dir_stats_recursive(dir: &Path) -> (usize, u64) {
    let mut count = 0usize;
    let mut total = 0u64;
    let mut stack = vec![dir.to_path_buf()];
    while let Some(cur) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() {
                count += 1;
                total = total.saturating_add(meta.len());
            }
        }
    }
    (count, total)
}

fn stage_outgoing_inputs(
    app: &AppHandle,
    transfer_id: &str,
    items: &[OutgoingPathInput],
) -> Result<(Vec<PathBuf>, Option<PathBuf>), String> {
    let mut resolved = Vec::with_capacity(items.len());
    let mut staging_dir: Option<PathBuf> = None;

    for item in items {
        let raw = item.path.trim();
        if raw.is_empty() {
            continue;
        }
        if raw.starts_with("content://") {
            let url = url::Url::parse(raw)
                .map_err(|e| format!("URI file Android tidak valid: {}", e))?;

            let dir = match &staging_dir {
                Some(d) => d.clone(),
                None => {
                    let cache_base = app
                        .path()
                        .app_cache_dir()
                        .unwrap_or_else(|_| std::env::temp_dir());
                    let d = cache_base.join("landrop_outgoing").join(transfer_id);
                    std::fs::create_dir_all(&d)
                        .map_err(|e| format!("Gagal menyiapkan folder sementara: {}", e))?;
                    staging_dir = Some(d.clone());
                    d
                }
            };

            let preferred_name = item
                .display_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(sanitize_filename)
                .unwrap_or_else(|| derive_name_from_uri(raw));
            let dest_path = unique_file_in_dir(&dir, &preferred_name);

            let mut opts = OpenOptions::new();
            opts.read(true);
            let mut reader = app
                .fs()
                .open(FilePath::Url(url), opts)
                .map_err(|e| format!("Tidak dapat membaca file \"{}\": {}", preferred_name, e))?;

            let mut writer = std::fs::File::create(&dest_path)
                .map_err(|e| format!("Gagal membuat cache untuk \"{}\": {}", preferred_name, e))?;
            let mut buf = vec![0u8; 256 * 1024];
            loop {
                let n = reader.read(&mut buf).map_err(|e| {
                    format!("Gagal membaca data file \"{}\": {}", preferred_name, e)
                })?;
                if n == 0 {
                    break;
                }
                writer.write_all(&buf[..n]).map_err(|e| {
                    format!("Gagal menulis cache untuk \"{}\": {}", preferred_name, e)
                })?;
            }
            writer
                .flush()
                .map_err(|e| format!("Gagal menyelesaikan cache \"{}\": {}", preferred_name, e))?;

            resolved.push(dest_path);
        } else if raw.starts_with("file://") {
            let url = url::Url::parse(raw)
                .map_err(|e| format!("URL file tidak valid: {}", e))?;
            let p = url
                .to_file_path()
                .map_err(|_| format!("Path file tidak valid: {}", raw))?;
            if !p.exists() {
                return Err(format!("File tidak ditemukan: {}", p.display()));
            }
            resolved.push(p);
        } else {
            let p = PathBuf::from(raw);
            if !p.exists() {
                return Err(format!("File atau folder tidak ditemukan: {}", p.display()));
            }
            resolved.push(p);
        }
    }

    if resolved.is_empty() {
        return Err("Tidak ada file valid yang siap dikirim.".to_string());
    }
    Ok((resolved, staging_dir))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OutgoingPathInput {
    pub path: String,
    #[serde(default)]
    pub display_name: Option<String>,
    #[serde(default)]
    pub size_hint: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct SelectedItemSummary {
    pub id: String,
    pub path: String,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub file_count: usize,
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
    items: Vec<OutgoingPathInput>,
    resolved_paths: Option<Vec<PathBuf>>,
    staging_dir: Option<PathBuf>,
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
                #[cfg(target_os = "android")]
                {
                    let pub_dir = PathBuf::from(ANDROID_PUBLIC_DOWNLOAD_DIR);
                    if s.save_dir.contains("/Android/data/") && is_dir_writable(&pub_dir) {
                        s.save_dir = ANDROID_PUBLIC_DOWNLOAD_DIR.to_string();
                    }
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
    state.discovery.trigger_announce();
    state.snapshot()
}

#[tauri::command]
fn sync_android_storage_dir(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<AppSnapshot, String> {
    #[cfg(target_os = "android")]
    {
        let pub_dir = PathBuf::from(ANDROID_PUBLIC_DOWNLOAD_DIR);
        if is_dir_writable(&pub_dir) {
            state
                .server
                .set_save_dir(pub_dir.clone())
                .map_err(|e| e.to_string())?;
            let updated_settings = {
                let mut guard = state.settings.lock().unwrap();
                guard.save_dir = ANDROID_PUBLIC_DOWNLOAD_DIR.to_string();
                guard.clone()
            };
            let _ = state.save_settings_disk(&updated_settings);
        }
    }
    let snap = state.snapshot();
    let _ = app.emit("snapshot-updated", &snap);
    Ok(snap)
}

#[tauri::command]
fn update_history_save_path(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
    save_path: String,
) -> Result<(), String> {
    if let Ok(mut map) = state.active_transfers.lock() {
        if let Some(evt) = map.get_mut(&transfer_id) {
            evt.save_dir = Some(save_path.clone());
            let _ = app.emit("transfer-progress", evt.clone());
        }
    }
    if let Ok(updated) = state.history_store.update_save_path(&transfer_id, save_path) {
        let _ = app.emit("history-updated", &updated);
    }
    Ok(())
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
    state.discovery.trigger_announce();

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
async fn inspect_selected_paths(
    app: AppHandle,
    items: Vec<OutgoingPathInput>,
) -> Result<Vec<SelectedItemSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let mut results = Vec::with_capacity(items.len());
        for item in items {
            let raw = item.path.trim();
            if raw.is_empty() {
                continue;
            }
            if raw.starts_with("content://") {
                let name = item
                    .display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(sanitize_filename)
                    .unwrap_or_else(|| derive_name_from_uri(raw));
                let mut size = item.size_hint.unwrap_or(0);
                if size == 0 {
                    if let Ok(url) = url::Url::parse(raw) {
                        let mut opts = OpenOptions::new();
                        opts.read(true);
                        if let Ok(file) = app.fs().open(FilePath::Url(url), opts) {
                            if let Ok(meta) = file.metadata() {
                                size = meta.len();
                            }
                        }
                    }
                }
                results.push(SelectedItemSummary {
                    id: uuid::Uuid::new_v4().to_string(),
                    path: raw.to_string(),
                    name,
                    size,
                    is_dir: false,
                    file_count: 1,
                });
            } else {
                let p = if raw.starts_with("file://") {
                    url::Url::parse(raw)
                        .ok()
                        .and_then(|u| u.to_file_path().ok())
                        .ok_or_else(|| format!("URL file tidak valid: {}", raw))?
                } else {
                    PathBuf::from(raw)
                };
                let meta = std::fs::metadata(&p)
                    .map_err(|_| format!("File atau folder tidak dapat diakses: {}", p.display()))?;
                let name = item
                    .display_name
                    .as_deref()
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| p.to_string_lossy().to_string())
                    });
                if meta.is_dir() {
                    let (file_count, total_size) = dir_stats_recursive(&p);
                    results.push(SelectedItemSummary {
                        id: uuid::Uuid::new_v4().to_string(),
                        path: p.to_string_lossy().to_string(),
                        name,
                        size: total_size,
                        is_dir: true,
                        file_count,
                    });
                } else {
                    results.push(SelectedItemSummary {
                        id: uuid::Uuid::new_v4().to_string(),
                        path: p.to_string_lossy().to_string(),
                        name,
                        size: meta.len(),
                        is_dir: false,
                        file_count: 1,
                    });
                }
            }
        }
        Ok(results)
    })
    .await
    .map_err(|e| format!("Gagal memeriksa file terpilih: {}", e))?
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
    items: Vec<OutgoingPathInput>,
) -> Result<String, String> {
    if items.is_empty() {
        return Err("Pilih minimal satu file atau folder untuk dikirim.".to_string());
    }
    let peer = state
        .discovery
        .peers()
        .into_iter()
        .find(|p| p.device_id == peer_id)
        .ok_or_else(|| "Perangkat tujuan tidak lagi ditemukan di jaringan lokal.".to_string())?;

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

    let parallel_streams = {
        let s = state.settings.lock().unwrap();
        clamp_parallel_streams(s.parallel_streams)
    };
    let title = if items.len() == 1 {
        items[0]
            .display_name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| derive_name_from_uri(&items[0].path))
    } else {
        format!("{} file terpilih", items.len())
    };
    let total_hint: u64 = items.iter().filter_map(|i| i.size_hint).sum();
    let initial_files: Vec<FileProgressSnapshot> = items
        .iter()
        .enumerate()
        .map(|(idx, it)| FileProgressSnapshot {
            file_id: format!("prep-{}", idx),
            relative_path: it
                .display_name
                .clone()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| derive_name_from_uri(&it.path)),
            size: it.size_hint.unwrap_or(0),
            bytes_transferred: 0,
            sha256_verified: false,
            sha256: None,
            skipped: false,
            saved_path: None,
        })
        .collect();

    let initial_evt = TransferProgressEvent {
        transfer_id: transfer_id.clone(),
        direction: TransferDirection::Send,
        peer_name: peer.alias.clone(),
        peer_os: peer.os,
        peer_ip: peer.ip.clone(),
        kind: TransferKind::Files,
        title,
        phase: TransferPhase::PendingApproval,
        bytes_transferred: 0,
        total_bytes: total_hint,
        percent: 0.0,
        speed_bytes_per_sec: 0.0,
        eta_seconds: None,
        current_file: None,
        files: initial_files,
        verification_code: None,
        error_message: None,
        resumable: false,
        save_dir: None,
        on_the_fly_folder: false,
        parallel_streams,
    };

    if let Ok(mut map) = state.active_transfers.lock() {
        map.insert(transfer_id.clone(), initial_evt.clone());
    }
    let _ = app.emit("transfer-progress", &initial_evt);

    spawn_outgoing_transfer(
        app,
        Arc::clone(&state),
        transfer_id.clone(),
        endpoint,
        items,
        None,
        None,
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
        ctx.items,
        ctx.resolved_paths,
        ctx.staging_dir,
    );
    Ok(())
}

fn emit_send_failure(
    app: &AppHandle,
    state: &Arc<AppState>,
    transfer_id: &str,
    endpoint: &PeerEndpoint,
    err_msg: String,
    resumable: bool,
) {
    let evt = {
        let mut map = state.active_transfers.lock().unwrap();
        let entry = map
            .entry(transfer_id.to_string())
            .or_insert_with(|| TransferProgressEvent {
                transfer_id: transfer_id.to_string(),
                direction: TransferDirection::Send,
                peer_name: endpoint
                    .alias_hint
                    .clone()
                    .unwrap_or_else(|| endpoint.ip.clone()),
                peer_os: endpoint.os_hint.unwrap_or(DeviceOs::Unknown),
                peer_ip: endpoint.ip.clone(),
                kind: TransferKind::Files,
                title: "Pengiriman File".to_string(),
                phase: TransferPhase::Failed,
                bytes_transferred: 0,
                total_bytes: 0,
                percent: 0.0,
                speed_bytes_per_sec: 0.0,
                eta_seconds: None,
                current_file: None,
                files: Vec::new(),
                verification_code: None,
                error_message: None,
                resumable: false,
                save_dir: None,
                on_the_fly_folder: false,
                parallel_streams: 1,
            });
        if matches!(entry.phase, TransferPhase::Cancelled) {
            return;
        }
        entry.phase = if resumable {
            TransferPhase::PausedDisconnected
        } else {
            TransferPhase::Failed
        };
        entry.resumable = resumable;
        entry.speed_bytes_per_sec = 0.0;
        entry.eta_seconds = None;
        entry.error_message = Some(err_msg);
        entry.clone()
    };
    let _ = app.emit("transfer-progress", &evt);
}

fn spawn_outgoing_transfer(
    app: AppHandle,
    state: Arc<AppState>,
    transfer_id: String,
    endpoint: PeerEndpoint,
    items: Vec<OutgoingPathInput>,
    existing_resolved: Option<Vec<PathBuf>>,
    existing_staging_dir: Option<PathBuf>,
) {
    let cancel = CancellationToken::new();
    {
        let mut map = state.outgoing_contexts.lock().unwrap();
        map.insert(
            transfer_id.clone(),
            ResumableSendContext {
                endpoint: endpoint.clone(),
                items: items.clone(),
                resolved_paths: existing_resolved.clone(),
                staging_dir: existing_staging_dir.clone(),
                cancel: cancel.clone(),
            },
        );
    }

    let sender_info = state.server.local_info();
    let (chunk_size, parallel_streams) = {
        let s = state.settings.lock().unwrap();
        (
            s.chunk_size_kb * 1024,
            clamp_parallel_streams(s.parallel_streams),
        )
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
        cancel: cancel.clone(),
        fault_abort_after_bytes: None,
    };

    tauri::async_runtime::spawn(async move {
        let (paths, staging_dir) = if let Some(prev) = existing_resolved {
            if prev.iter().all(|p| p.exists()) {
                (prev, existing_staging_dir)
            } else {
                let app_stage = app.clone();
                let tid_stage = transfer_id.clone();
                let items_stage = items.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    stage_outgoing_inputs(&app_stage, &tid_stage, &items_stage)
                })
                .await
                {
                    Ok(Ok(res)) => res,
                    Ok(Err(msg)) => {
                        emit_send_failure(&app, &state, &transfer_id, &endpoint, msg, false);
                        state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
                        return;
                    }
                    Err(e) => {
                        emit_send_failure(
                            &app,
                            &state,
                            &transfer_id,
                            &endpoint,
                            format!("Gagal menyiapkan file: {}", e),
                            false,
                        );
                        state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
                        return;
                    }
                }
            }
        } else {
            let app_stage = app.clone();
            let tid_stage = transfer_id.clone();
            let items_stage = items.clone();
            match tauri::async_runtime::spawn_blocking(move || {
                stage_outgoing_inputs(&app_stage, &tid_stage, &items_stage)
            })
            .await
            {
                Ok(Ok(res)) => res,
                Ok(Err(msg)) => {
                    emit_send_failure(&app, &state, &transfer_id, &endpoint, msg, false);
                    state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
                    return;
                }
                Err(e) => {
                    emit_send_failure(
                        &app,
                        &state,
                        &transfer_id,
                        &endpoint,
                        format!("Gagal menyiapkan file: {}", e),
                        false,
                    );
                    state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
                    return;
                }
            }
        };

        if let Ok(mut map) = state.outgoing_contexts.lock() {
            if let Some(ctx) = map.get_mut(&transfer_id) {
                ctx.resolved_paths = Some(paths.clone());
                ctx.staging_dir = staging_dir.clone();
            }
        }

        if cancel.is_cancelled() {
            if let Some(dir) = staging_dir {
                let _ = std::fs::remove_dir_all(dir);
            }
            return;
        }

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
                if let Some(dir) = staging_dir {
                    let _ = std::fs::remove_dir_all(dir);
                }
                state.outgoing_contexts.lock().unwrap().remove(&transfer_id);
            }
            Err(err) => {
                tracing::warn!("Outgoing transfer {} ended: {}", transfer_id, err);
                let is_cancelled = matches!(err, landrop_core::LandropError::Cancelled);
                let is_resumable = matches!(
                    err,
                    landrop_core::LandropError::Interrupted {
                        resumable: true,
                        ..
                    }
                );
                if !is_cancelled {
                    emit_send_failure(
                        &app,
                        &state,
                        &transfer_id,
                        &endpoint,
                        err.to_string(),
                        is_resumable,
                    );
                }
                if !is_resumable {
                    if let Some(dir) = staging_dir {
                        let _ = std::fs::remove_dir_all(dir);
                    }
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
        if let Some(dir) = ctx.staging_dir {
            let _ = std::fs::remove_dir_all(dir);
        }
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
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            // Clear leftover temporary staging caches from previous sessions
            if let Ok(cache_dir) = app.path().app_cache_dir() {
                let _ = std::fs::remove_dir_all(cache_dir.join("landrop_outgoing"));
                let _ = std::fs::remove_dir_all(cache_dir.join("landrop_kt_stage"));
            }

            let config_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| default_config_dir());
            let _ = std::fs::create_dir_all(&config_dir);

            let fallback_save_dir = detect_default_save_dir(app.handle(), &config_dir);

            let settings_path = config_dir.join("settings.json");
            let history_path = config_dir.join("history.json");
            let mut settings = AppState::load_settings(&settings_path, &fallback_save_dir);
            if !is_dir_writable(Path::new(&settings.save_dir)) {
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
            sync_android_storage_dir,
            update_history_save_path,
            update_settings,
            inspect_selected_paths,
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
