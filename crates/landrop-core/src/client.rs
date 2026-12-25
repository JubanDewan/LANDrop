use crate::error::{LandropError, Result};
use crate::identity::DeviceOs;
use crate::protocol::{
    covered_bytes, is_fully_covered, merge_ranges, missing_ranges, split_ranges_into_segments,
    CompletedRange, DeviceInfo, FileItemMeta, FileProgressSnapshot, OfferDecision,
    ResumeStateResponse, TextTransferRequest, TextTransferResponse, TransferDirection,
    TransferKind, TransferPhase, TransferProgressEvent, VerifyFileRequest, VerifyFileResponse,
};
use crate::security::{build_tls_client_config, compute_verification_code};
use crate::streaming::{
    adaptive_chunk_size, build_offer_from_paths, clamp_parallel_streams,
    compute_file_sha256_streaming, encode_chunk_frame, hash_file_prefix_streaming,
    read_chunk_exact_or_eof, seek_file, SpeedTracker, DEFAULT_PARALLEL_STREAMS,
    DEFAULT_SEGMENT_THRESHOLD_BYTES,
};
use bytes::Bytes;
use futures_util::Stream;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::Frame;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls_pki_types::ServerName;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, Mutex as AsyncMutex, Semaphore};
use tokio::task::JoinSet;
use tokio_rustls::TlsConnector;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone)]
pub struct PeerEndpoint {
    pub ip: String,
    pub port: u16,
    pub expected_fingerprint: Option<String>,
    pub alias_hint: Option<String>,
    pub os_hint: Option<DeviceOs>,
}

#[derive(Debug, Clone)]
pub struct SendOptions {
    pub transfer_id: Option<String>,
    pub chunk_size: Option<usize>,
    /// Number of parallel TLS streams (1..=16) used for both multi-part large file segmentation
    /// and concurrent small-file folder transfers.
    pub parallel_streams: usize,
    /// Minimum file size in bytes before splitting a single file into parallel segments (default 16 MiB).
    pub segment_threshold_bytes: u64,
    pub approval_timeout_secs: u64,
    pub auto_reconnect_attempts: u32,
    pub cancel: CancellationToken,
    /// Test-only fault injection: intentionally aborts active upload streams after sending N bytes
    /// across the transfer so automated tests can verify exact offset/range persistence & resume.
    #[doc(hidden)]
    pub fault_abort_after_bytes: Option<u64>,
}

impl Default for SendOptions {
    fn default() -> Self {
        Self {
            transfer_id: None,
            chunk_size: None,
            parallel_streams: DEFAULT_PARALLEL_STREAMS,
            segment_threshold_bytes: DEFAULT_SEGMENT_THRESHOLD_BYTES,
            approval_timeout_secs: 30,
            auto_reconnect_attempts: 2,
            cancel: CancellationToken::new(),
            fault_abort_after_bytes: None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SendReport {
    pub transfer_id: String,
    pub session_id: String,
    pub verification_code: String,
    pub total_bytes: u64,
    pub file_count: usize,
    pub parallel_streams: usize,
    pub verified_files: HashMap<String, VerifyFileResponse>,
}

enum H2OrH1Sender {
    H2(hyper::client::conn::http2::SendRequest<Full<Bytes>>),
    H1(hyper::client::conn::http1::SendRequest<Full<Bytes>>),
}

async fn connect_tls_raw(
    ip: &str,
    port: u16,
    expected_fp: Option<String>,
) -> Result<(
    tokio_rustls::client::TlsStream<TcpStream>,
    Option<String>,
    bool,
)> {
    let addr = format!("{}:{}", ip, port);
    let tcp = tokio::time::timeout(Duration::from_secs(6), TcpStream::connect(&addr))
        .await
        .map_err(|_| LandropError::Unreachable(addr.clone(), "Koneksi timeout".to_string()))?
        .map_err(|e| LandropError::Unreachable(addr.clone(), e.to_string()))?;
    let _ = tcp.set_nodelay(true);

    let (tls_cfg, observed_fp) = build_tls_client_config(expected_fp)?;
    let connector = TlsConnector::from(tls_cfg);

    let server_name = if let Ok(ip_addr) = ip.parse::<IpAddr>() {
        ServerName::IpAddress(ip_addr.into())
    } else {
        ServerName::try_from("localhost".to_string())
            .map_err(|e| LandropError::Security(e.to_string()))?
    };

    let tls = connector
        .connect(server_name, tcp)
        .await
        .map_err(|e| LandropError::Security(format!("TLS handshake gagal: {}", e)))?;

    let is_h2 = tls
        .get_ref()
        .1
        .alpn_protocol()
        .map(|p| p == b"h2")
        .unwrap_or(false);
    let fp = observed_fp.lock().ok().and_then(|g| g.clone());
    Ok((tls, fp, is_h2))
}

async fn send_json_request<Req: serde::Serialize>(
    ip: &str,
    port: u16,
    expected_fp: Option<String>,
    method: Method,
    path: &str,
    payload: Option<&Req>,
    timeout: Duration,
) -> Result<(StatusCode, Bytes, Option<String>)> {
    let (tls, observed_fp, is_h2) = connect_tls_raw(ip, port, expected_fp).await?;
    let io = TokioIo::new(tls);

    let body_bytes = match payload {
        Some(p) => Bytes::from(serde_json::to_vec(p)?),
        None => Bytes::new(),
    };

    let req = Request::builder()
        .method(method)
        .uri(format!("https://{}:{}{}", ip, port, path))
        .header("host", format!("{}:{}", ip, port))
        .header("content-type", "application/json")
        .body(Full::new(body_bytes))
        .map_err(|e| LandropError::Protocol(e.to_string()))?;

    let mut sender = if is_h2 {
        let (s, conn) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .handshake(io)
            .await
            .map_err(|e| LandropError::Protocol(format!("HTTP/2 handshake failed: {}", e)))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        H2OrH1Sender::H2(s)
    } else {
        let (s, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|e| LandropError::Protocol(format!("HTTP/1.1 handshake failed: {}", e)))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        H2OrH1Sender::H1(s)
    };

    let resp = tokio::time::timeout(timeout, async {
        match &mut sender {
            H2OrH1Sender::H2(s) => s.send_request(req).await,
            H2OrH1Sender::H1(s) => s.send_request(req).await,
        }
    })
    .await
    .map_err(|_| LandropError::ApprovalTimeout(timeout.as_secs()))?
    .map_err(|e| LandropError::Protocol(format!("HTTP request failed: {}", e)))?;

    let status = resp.status();
    let bytes = resp
        .collect()
        .await
        .map_err(|e| LandropError::Protocol(format!("HTTP read response failed: {}", e)))?
        .to_bytes();

    Ok((status, bytes, observed_fp))
}

/// Probes a peer directly via TLS `GET /v1/info` (used for AP Isolation fallback via IP/Room Code/QR).
pub async fn probe_peer(
    ip: &str,
    port: u16,
    expected_fp: Option<String>,
) -> Result<DeviceInfo> {
    let (status, bytes, observed_fp) = send_json_request::<()>(
        ip,
        port,
        expected_fp,
        Method::GET,
        "/v1/info",
        None,
        Duration::from_secs(6),
    )
    .await?;

    if !status.is_success() {
        return Err(LandropError::Protocol(format!(
            "Peer info returned status {}",
            status
        )));
    }
    let mut info: DeviceInfo = serde_json::from_slice(&bytes)?;
    info.ip = ip.to_string();
    info.port = port;
    if let Some(fp) = observed_fp {
        info.fingerprint = fp;
    }
    Ok(info)
}

/// Queries the receiver for saved byte offsets and completed ranges of an interrupted transfer.
pub async fn query_resume_state(
    endpoint: &PeerEndpoint,
    transfer_id: &str,
) -> Result<Option<ResumeStateResponse>> {
    let (status, bytes, _) = send_json_request::<()>(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
        Method::GET,
        &format!("/v1/resume/{}", transfer_id),
        None,
        Duration::from_secs(6),
    )
    .await?;

    if status == StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !status.is_success() {
        return Err(LandropError::Protocol(format!(
            "Resume query failed with status {}",
            status
        )));
    }
    let state: ResumeStateResponse = serde_json::from_slice(&bytes)?;
    Ok(Some(state))
}

/// Sends an instant text / clipboard message to a peer over TLS HTTP/2.
pub async fn send_text(
    endpoint: &PeerEndpoint,
    sender_info: DeviceInfo,
    text: String,
) -> Result<TextTransferResponse> {
    let req = TextTransferRequest {
        transfer_id: uuid::Uuid::new_v4().to_string(),
        sender: sender_info,
        text,
    };
    let (status, bytes, _) = send_json_request(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
        Method::POST,
        "/v1/text",
        Some(&req),
        Duration::from_secs(10),
    )
    .await?;

    if !status.is_success() {
        return Err(LandropError::Protocol(format!(
            "Kirim teks gagal ({}): {}",
            status,
            String::from_utf8_lossy(&bytes)
        )));
    }
    let resp: TextTransferResponse = serde_json::from_slice(&bytes)?;
    Ok(resp)
}

/// Requests cancellation of an active session on the receiver.
pub async fn send_cancel(endpoint: &PeerEndpoint, session_id: &str) -> Result<()> {
    let _ = send_json_request::<()>(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
        Method::POST,
        &format!("/v1/cancel/{}", session_id),
        None,
        Duration::from_secs(4),
    )
    .await;
    Ok(())
}

struct SharedProgress {
    transfer_id: String,
    peer_name: String,
    peer_os: DeviceOs,
    peer_ip: String,
    kind: TransferKind,
    title: String,
    total_bytes: u64,
    verification_code: String,
    parallel_streams: usize,
    snapshots: Vec<FileProgressSnapshot>,
    file_ranges: HashMap<String, Vec<CompletedRange>>,
    speed_tracker: SpeedTracker,
    last_emit: Instant,
    cb: Option<Arc<dyn Fn(TransferProgressEvent) + Send + Sync>>,
}

impl SharedProgress {
    fn total_done(&self) -> u64 {
        self.snapshots.iter().map(|s| s.bytes_transferred).sum()
    }

    fn emit(
        &mut self,
        phase: TransferPhase,
        cur_file: Option<String>,
        err: Option<String>,
        resumable: bool,
        force: bool,
    ) {
        if !force && self.last_emit.elapsed() < Duration::from_millis(90) {
            return;
        }
        self.last_emit = Instant::now();
        let Some(cb) = &self.cb else {
            return;
        };
        let done = self.total_done();
        let pct = if self.total_bytes == 0 {
            100.0
        } else {
            ((done as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0)
        };
        let speed = if matches!(phase, TransferPhase::Transferring | TransferPhase::VerifyingSha256 | TransferPhase::Completed) {
            self.speed_tracker.speed_bytes_per_sec()
        } else {
            0.0
        };
        let eta = match phase {
            TransferPhase::Transferring => self.speed_tracker.eta_seconds(done, self.total_bytes),
            TransferPhase::VerifyingSha256 | TransferPhase::Completed => Some(0),
            _ => None,
        };
        cb(TransferProgressEvent {
            transfer_id: self.transfer_id.clone(),
            direction: TransferDirection::Send,
            peer_name: self.peer_name.clone(),
            peer_os: self.peer_os,
            peer_ip: self.peer_ip.clone(),
            kind: self.kind,
            title: self.title.clone(),
            phase,
            bytes_transferred: done,
            total_bytes: self.total_bytes,
            percent: pct,
            speed_bytes_per_sec: speed,
            eta_seconds: eta,
            current_file: cur_file,
            files: self.snapshots.clone(),
            verification_code: Some(self.verification_code.clone()),
            error_message: err,
            resumable,
            save_dir: None,
            on_the_fly_folder: self.kind == TransferKind::Folder,
            parallel_streams: self.parallel_streams,
        });
    }

    fn record_sent_range(&mut self, file_id: &str, start: u64, end: u64, file_name: &str) {
        if end > start {
            let ranges = self.file_ranges.entry(file_id.to_string()).or_default();
            ranges.push(CompletedRange { start, end });
            *ranges = merge_ranges(std::mem::take(ranges));
            let cov = covered_bytes(ranges);
            if let Some(snap) = self.snapshots.iter_mut().find(|s| s.file_id == file_id) {
                snap.bytes_transferred = cov.min(snap.size);
            }
            let total_done = self.total_done();
            self.speed_tracker.record(total_done);
            let at_end = total_done >= self.total_bytes;
            self.emit(
                TransferPhase::Transferring,
                Some(file_name.to_string()),
                None,
                true,
                at_end,
            );
        }
    }

    fn sync_file_ranges(&mut self, file_id: &str, ranges: Vec<CompletedRange>) {
        let merged = merge_ranges(ranges);
        let cov = covered_bytes(&merged);
        self.file_ranges.insert(file_id.to_string(), merged);
        if let Some(snap) = self.snapshots.iter_mut().find(|s| s.file_id == file_id) {
            snap.bytes_transferred = cov.min(snap.size);
        }
    }

    fn mark_file_verified(&mut self, file_id: &str, resp: &VerifyFileResponse) {
        if let Some(snap) = self.snapshots.iter_mut().find(|s| s.file_id == file_id) {
            snap.bytes_transferred = snap.size;
            snap.sha256_verified = resp.verified;
            snap.sha256 = Some(resp.actual_sha256.clone());
            snap.saved_path = Some(resp.saved_path.clone());
        }
    }
}

/// Sends one or more files or folders to a peer over TLS HTTP/2 with:
/// - Parallel multi-part segmentation for large files (>= `segment_threshold_bytes`, default 16 MiB)
/// - Parallel file queue for folders with many small files (up to `parallel_streams` concurrent files)
/// - Bounded chunk streaming (64 KiB .. 1 MiB) with on-the-fly folder deflate (zero temp ZIPs)
/// - Exact range-level resume across disconnects and full-file SHA-256 verification.
pub async fn send_paths(
    endpoint: PeerEndpoint,
    sender_info: DeviceInfo,
    paths: &[PathBuf],
    options: SendOptions,
    progress_cb: Option<Arc<dyn Fn(TransferProgressEvent) + Send + Sync>>,
) -> Result<SendReport> {
    let parallel_streams = clamp_parallel_streams(options.parallel_streams);
    let (offer, path_map) = build_offer_from_paths(
        paths,
        sender_info.clone(),
        options.approval_timeout_secs,
        options.transfer_id.clone(),
    )?;

    // Step 1: Probe peer TLS certificate first to pin it and derive the 6-digit SAS code.
    let peer_info = probe_peer(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
    )
    .await?;
    let pinned_fp = peer_info.fingerprint.clone();
    let verification_code =
        compute_verification_code(&sender_info.fingerprint, &pinned_fp, &offer.transfer_id);

    let title = offer
        .root_name
        .clone()
        .unwrap_or_else(|| format!("{} file", offer.file_count));

    let snapshots: Vec<FileProgressSnapshot> = offer
        .items
        .iter()
        .filter(|i| !i.is_dir)
        .map(|i| FileProgressSnapshot {
            file_id: i.id.clone(),
            relative_path: i.relative_path.clone(),
            size: i.size,
            bytes_transferred: 0,
            sha256_verified: false,
            sha256: None,
            skipped: false,
            saved_path: None,
        })
        .collect();

    let progress = Arc::new(AsyncMutex::new(SharedProgress {
        transfer_id: offer.transfer_id.clone(),
        peer_name: peer_info.alias.clone(),
        peer_os: peer_info.os,
        peer_ip: endpoint.ip.clone(),
        kind: offer.kind,
        title,
        total_bytes: offer.total_size,
        verification_code: verification_code.clone(),
        parallel_streams,
        snapshots,
        file_ranges: HashMap::new(),
        speed_tracker: SpeedTracker::new(),
        last_emit: Instant::now() - Duration::from_secs(1),
        cb: progress_cb,
    }));

    progress
        .lock()
        .await
        .emit(TransferPhase::PendingApproval, None, None, false, true);

    // Step 2: Send offer handshake and wait for receiver approval (with 30s timeout).
    let offer_timeout = Duration::from_secs(options.approval_timeout_secs + 10);
    let (status, resp_bytes, _) = send_json_request(
        &endpoint.ip,
        endpoint.port,
        Some(pinned_fp.clone()),
        Method::POST,
        "/v1/offer",
        Some(&offer),
        offer_timeout,
    )
    .await?;

    let decision: OfferDecision = serde_json::from_slice(&resp_bytes)
        .map_err(|e| LandropError::Protocol(format!("Invalid offer response ({}): {}", status, e)))?;

    if status == StatusCode::REQUEST_TIMEOUT {
        let msg = decision
            .reject_reason
            .unwrap_or_else(|| "Permintaan persetujuan kedaluwarsa".to_string());
        progress
            .lock()
            .await
            .emit(TransferPhase::Failed, None, Some(msg), false, true);
        return Err(LandropError::ApprovalTimeout(options.approval_timeout_secs));
    }

    if status == StatusCode::INSUFFICIENT_STORAGE {
        let avail = decision.available_disk_bytes.unwrap_or(0);
        let msg = decision
            .reject_reason
            .unwrap_or_else(|| "Ruang penyimpanan penerima tidak cukup".to_string());
        progress
            .lock()
            .await
            .emit(TransferPhase::Failed, None, Some(msg), false, true);
        return Err(LandropError::InsufficientDiskSpace {
            available_bytes: avail,
            required_bytes: offer.total_size,
        });
    }

    if !status.is_success() || !decision.accepted {
        let reason = decision
            .reject_reason
            .unwrap_or_else(|| "Ditolak penerima".to_string());
        progress.lock().await.emit(
            TransferPhase::Failed,
            None,
            Some(reason.clone()),
            false,
            true,
        );
        return Err(LandropError::Rejected(reason));
    }

    let session_id = decision
        .session_id
        .ok_or_else(|| LandropError::Protocol("Missing session_id in offer decision".to_string()))?;

    // Hydrate resume state from receiver's `resume_ranges` (falling back to `resume_offsets`).
    let mut initial_ranges_map: HashMap<String, Vec<CompletedRange>> = HashMap::new();
    {
        let mut guard = progress.lock().await;
        let p = &mut *guard;
        for snap in &mut p.snapshots {
            let ranges = if let Some(r) = decision.resume_ranges.get(&snap.file_id) {
                merge_ranges(r.clone())
            } else if let Some(&off) = decision.resume_offsets.get(&snap.file_id) {
                if off > 0 {
                    vec![CompletedRange {
                        start: 0,
                        end: off.min(snap.size),
                    }]
                } else {
                    Vec::new()
                }
            } else {
                Vec::new()
            };
            let cov = covered_bytes(&ranges).min(snap.size);
            snap.bytes_transferred = cov;
            if is_fully_covered(&ranges, snap.size) && snap.size > 0 {
                snap.sha256_verified = true;
            }
            initial_ranges_map.insert(snap.file_id.clone(), ranges.clone());
            p.file_ranges.insert(snap.file_id.clone(), ranges);
        }
        let initial_done = p.total_done();
        p.speed_tracker.record(initial_done);
        p.emit(TransferPhase::Transferring, None, None, true, true);
    }

    let pinned_endpoint = Arc::new(PeerEndpoint {
        expected_fingerprint: Some(pinned_fp),
        ..endpoint
    });

    // Global concurrency budget shared across both parallel file queue and multi-part segments.
    let semaphore = Arc::new(Semaphore::new(parallel_streams));
    let verified_files: Arc<AsyncMutex<HashMap<String, VerifyFileResponse>>> =
        Arc::new(AsyncMutex::new(HashMap::new()));
    let fault_counter = Arc::new(AtomicU64::new(0));
    let abort_signal = CancellationToken::new();

    let regular_items: Vec<FileItemMeta> = offer
        .items
        .iter()
        .filter(|i| !i.is_dir)
        .cloned()
        .collect();

    // Run files concurrently (capped by `parallel_streams`). Large files (>= threshold)
    // automatically subdivide their missing byte gaps across multiple parallel TLS connections.
    let mut file_tasks = JoinSet::new();

    for item in regular_items {
        let initial_ranges = initial_ranges_map.remove(&item.id).unwrap_or_default();
        if is_fully_covered(&initial_ranges, item.size) && item.size > 0 {
            continue;
        }
        let local_path = path_map
            .get(&item.id)
            .cloned()
            .ok_or_else(|| LandropError::Protocol(format!("Missing local path for {}", item.id)))?;

        let ep = Arc::clone(&pinned_endpoint);
        let sid = session_id.clone();
        let tid = offer.transfer_id.clone();
        let sem = Arc::clone(&semaphore);
        let prog = Arc::clone(&progress);
        let ver_map = Arc::clone(&verified_files);
        let opts = options.clone();
        let fc = Arc::clone(&fault_counter);
        let abort_tok = abort_signal.clone();

        file_tasks.spawn(async move {
            let res = transfer_single_file_parallel(
                ep,
                sid,
                tid,
                item,
                local_path,
                initial_ranges,
                parallel_streams,
                opts,
                sem,
                prog,
                fc,
                abort_tok,
            )
            .await?;
            ver_map.lock().await.insert(res.0, res.1);
            Ok::<(), LandropError>(())
        });
    }

    let mut first_err: Option<LandropError> = None;
    while let Some(join_res) = file_tasks.join_next().await {
        match join_res {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                abort_signal.cancel();
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
            Err(join_err) => {
                abort_signal.cancel();
                if first_err.is_none() {
                    first_err = Some(LandropError::Protocol(format!(
                        "File transfer task panicked: {}",
                        join_err
                    )));
                }
            }
        }
    }

    if let Some(err) = first_err {
        match &err {
            LandropError::Cancelled => {
                let _ = send_cancel(&pinned_endpoint, &session_id).await;
                progress.lock().await.emit(
                    TransferPhase::Cancelled,
                    None,
                    Some("Transfer dibatalkan".to_string()),
                    false,
                    true,
                );
            }
            LandropError::Interrupted { .. } => {
                progress.lock().await.emit(
                    TransferPhase::PausedDisconnected,
                    None,
                    Some(err.to_string()),
                    true,
                    true,
                );
            }
            _ => {
                progress.lock().await.emit(
                    TransferPhase::Failed,
                    None,
                    Some(err.to_string()),
                    false,
                    true,
                );
            }
        }
        return Err(err);
    }

    progress
        .lock()
        .await
        .emit(TransferPhase::Completed, None, None, false, true);

    let final_verified = verified_files.lock().await.clone();
    Ok(SendReport {
        transfer_id: offer.transfer_id,
        session_id,
        verification_code,
        total_bytes: offer.total_size,
        file_count: offer.file_count,
        parallel_streams,
        verified_files: final_verified,
    })
}

#[allow(clippy::too_many_arguments)]
async fn transfer_single_file_parallel(
    endpoint: Arc<PeerEndpoint>,
    session_id: String,
    transfer_id: String,
    item: FileItemMeta,
    local_path: PathBuf,
    mut known_ranges: Vec<CompletedRange>,
    parallel_streams: usize,
    options: SendOptions,
    semaphore: Arc<Semaphore>,
    progress: Arc<AsyncMutex<SharedProgress>>,
    fault_counter: Arc<AtomicU64>,
    abort_signal: CancellationToken,
) -> Result<(String, VerifyFileResponse)> {
    let chunk_size = adaptive_chunk_size(item.size, options.chunk_size);
    let use_segmented = parallel_streams > 1 && item.size >= options.segment_threshold_bytes;

    // For segmented uploads, compute the full-file SHA-256 concurrently with network transfer
    // so there is zero extra wall-clock delay once the final segment completes.
    let bg_sha_handle = if use_segmented {
        let p = local_path.clone();
        Some(tokio::spawn(async move {
            compute_file_sha256_streaming(&p, chunk_size).await
        }))
    } else {
        None
    };

    let mut attempts_left = options.auto_reconnect_attempts;

    let final_sha256: String = loop {
        if options.cancel.is_cancelled() {
            return Err(LandropError::Cancelled);
        }
        if abort_signal.is_cancelled() {
            let done = progress.lock().await.total_done();
            return Err(LandropError::Interrupted {
                offset: done,
                resumable: true,
                reason: "Transfer terhenti pada jalur lain".to_string(),
            });
        }

        let attempt_res: Result<Option<String>> = if use_segmented {
            let missing = missing_ranges(item.size, &known_ranges);
            if missing.is_empty() {
                Ok(None)
            } else {
                let min_seg = (chunk_size as u64).max(256 * 1024);
                let segments = split_ranges_into_segments(&missing, parallel_streams, min_seg);
                let mut seg_tasks = JoinSet::new();
                let seg_abort = CancellationToken::new();

                for seg in segments {
                    let ep = Arc::clone(&endpoint);
                    let sid = session_id.clone();
                    let fid = item.id.clone();
                    let fname = item.file_name.clone();
                    let path = local_path.clone();
                    let sem = Arc::clone(&semaphore);
                    let prog = Arc::clone(&progress);
                    let cancel = options.cancel.clone();
                    let s_abort = seg_abort.clone();
                    let g_abort = abort_signal.clone();
                    let fc = Arc::clone(&fault_counter);
                    let fault_limit = options.fault_abort_after_bytes;
                    let compress = item.compress_on_the_fly;

                    seg_tasks.spawn(async move {
                        let _permit = sem
                            .acquire_owned()
                            .await
                            .map_err(|_| LandropError::Cancelled)?;
                        if cancel.is_cancelled() {
                            return Err(LandropError::Cancelled);
                        }
                        if s_abort.is_cancelled() || g_abort.is_cancelled() {
                            return Err(LandropError::Interrupted {
                                offset: seg.start,
                                resumable: true,
                                reason: "Segmen dihentikan sementara".to_string(),
                            });
                        }
                        stream_file_range(
                            &ep,
                            &sid,
                            &fid,
                            &fname,
                            &path,
                            seg.start,
                            seg.end,
                            true,
                            parallel_streams,
                            chunk_size,
                            compress,
                            cancel,
                            s_abort,
                            g_abort,
                            fault_limit,
                            fc,
                            prog,
                        )
                        .await
                    });
                }

                let mut seg_err: Option<LandropError> = None;
                while let Some(res) = seg_tasks.join_next().await {
                    match res {
                        Ok(Ok(())) => {}
                        Ok(Err(e)) => {
                            seg_abort.cancel();
                            if seg_err.is_none() {
                                seg_err = Some(e);
                            }
                        }
                        Err(je) => {
                            seg_abort.cancel();
                            if seg_err.is_none() {
                                seg_err = Some(LandropError::Protocol(format!(
                                    "Segment task error: {}",
                                    je
                                )));
                            }
                        }
                    }
                }

                match seg_err {
                    None => Ok(None),
                    Some(e) => Err(e),
                }
            }
        } else {
            // Regular / small file: acquires 1 permit from the parallel file queue semaphore.
            let _permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|_| LandropError::Cancelled)?;
            if options.cancel.is_cancelled() {
                return Err(LandropError::Cancelled);
            }
            if abort_signal.is_cancelled() {
                let done = progress.lock().await.total_done();
                return Err(LandropError::Interrupted {
                    offset: done,
                    resumable: true,
                    reason: "Transfer terhenti pada jalur lain".to_string(),
                });
            }

            let start_offset = if known_ranges.len() == 1 && known_ranges[0].start == 0 {
                known_ranges[0].end
            } else {
                0
            };

            let sha = stream_single_file_linear(
                &endpoint,
                &session_id,
                &item.id,
                &item.file_name,
                &local_path,
                item.size,
                start_offset,
                parallel_streams,
                chunk_size,
                item.compress_on_the_fly,
                options.cancel.clone(),
                abort_signal.clone(),
                options.fault_abort_after_bytes,
                Arc::clone(&fault_counter),
                Arc::clone(&progress),
            )
            .await?;
            Ok(Some(sha))
        };

        match attempt_res {
            Ok(Some(linear_sha)) => break linear_sha,
            Ok(None) => {
                // Segmented mode finished all missing segments -> collect streaming SHA-256.
                let sha = match bg_sha_handle {
                    Some(handle) => handle
                        .await
                        .map_err(|e| LandropError::Protocol(format!("SHA task error: {}", e)))??,
                    None => compute_file_sha256_streaming(&local_path, chunk_size).await?,
                };
                break sha;
            }
            Err(LandropError::Cancelled) => return Err(LandropError::Cancelled),
            Err(e) => {
                let cur_done = progress.lock().await.total_done();
                if options.fault_abort_after_bytes.is_some() || attempts_left == 0 {
                    return Err(LandropError::Interrupted {
                        offset: cur_done,
                        resumable: true,
                        reason: e.to_string(),
                    });
                }

                attempts_left -= 1;
                progress.lock().await.emit(
                    TransferPhase::Reconnecting,
                    Some(item.file_name.clone()),
                    Some("Mencoba menyambung ulang...".to_string()),
                    true,
                    true,
                );
                tokio::time::sleep(Duration::from_millis(700)).await;

                if let Ok(Some(state)) = query_resume_state(&endpoint, &transfer_id).await {
                    if let Some(fs) = state.files.get(&item.id) {
                        if !fs.completed_ranges.is_empty() {
                            known_ranges = merge_ranges(fs.completed_ranges.clone());
                        } else if fs.bytes_received > 0 {
                            known_ranges = vec![CompletedRange {
                                start: 0,
                                end: fs.bytes_received,
                            }];
                        } else {
                            known_ranges.clear();
                        }
                        progress
                            .lock()
                            .await
                            .sync_file_ranges(&item.id, known_ranges.clone());
                    }
                }
            }
        }
    };

    // Trigger full-file SHA-256 verification on receiver.
    progress.lock().await.emit(
        TransferPhase::VerifyingSha256,
        Some(item.file_name.clone()),
        None,
        true,
        true,
    );

    let verify_req = VerifyFileRequest {
        expected_sha256: final_sha256.clone(),
        total_bytes: item.size,
    };
    let (v_status, v_bytes, _) = send_json_request(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
        Method::POST,
        &format!("/v1/verify/{}/{}", session_id, item.id),
        Some(&verify_req),
        Duration::from_secs(120),
    )
    .await?;

    if v_status == StatusCode::UNPROCESSABLE_ENTITY {
        return Err(LandropError::ChecksumMismatch {
            expected: final_sha256,
            actual: String::from_utf8_lossy(&v_bytes).to_string(),
        });
    }
    if !v_status.is_success() {
        return Err(LandropError::Protocol(format!(
            "Verify endpoint returned {}: {}",
            v_status,
            String::from_utf8_lossy(&v_bytes)
        )));
    }

    let v_resp: VerifyFileResponse = serde_json::from_slice(&v_bytes)?;
    progress.lock().await.mark_file_verified(&item.id, &v_resp);
    Ok((item.id, v_resp))
}

struct ChunkRxStream(mpsc::Receiver<std::result::Result<Frame<Bytes>, std::io::Error>>);

impl Stream for ChunkRxStream {
    type Item = std::result::Result<Frame<Bytes>, std::io::Error>;
    fn poll_next(
        mut self: std::pin::Pin<&mut Self>,
        cx: &mut std::task::Context<'_>,
    ) -> std::task::Poll<Option<Self::Item>> {
        self.0.poll_recv(cx)
    }
}

async fn open_upload_stream(
    endpoint: &PeerEndpoint,
    session_id: &str,
    file_id: &str,
    offset: u64,
    segment_length: Option<u64>,
    parallel_streams: usize,
) -> Result<(
    mpsc::Sender<std::result::Result<Frame<Bytes>, std::io::Error>>,
    tokio::task::JoinHandle<std::result::Result<hyper::Response<hyper::body::Incoming>, hyper::Error>>,
)> {
    let (tls, _, is_h2) = connect_tls_raw(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
    )
    .await?;
    let io = TokioIo::new(tls);

    // Bounded backpressure channel (capacity 4 chunks) keeps peak RAM bounded per stream.
    let (chunk_tx, chunk_rx) = mpsc::channel::<std::result::Result<Frame<Bytes>, std::io::Error>>(4);
    let stream_body = StreamBody::new(ChunkRxStream(chunk_rx));

    let mut req_builder = Request::builder()
        .method(Method::PUT)
        .uri(format!(
            "https://{}:{}/v1/upload/{}/{}",
            endpoint.ip, endpoint.port, session_id, file_id
        ))
        .header("host", format!("{}:{}", endpoint.ip, endpoint.port))
        .header("content-type", "application/octet-stream")
        .header("x-landrop-offset", offset.to_string())
        .header("x-landrop-streams", parallel_streams.to_string());

    if let Some(len) = segment_length {
        req_builder = req_builder.header("x-landrop-length", len.to_string());
    }

    let req = req_builder
        .body(stream_body)
        .map_err(|e| LandropError::Protocol(e.to_string()))?;

    let resp_fut = if is_h2 {
        let (mut sender, conn) = hyper::client::conn::http2::Builder::new(TokioExecutor::new())
            .handshake(io)
            .await
            .map_err(|e| LandropError::Protocol(format!("HTTP/2 upload handshake failed: {}", e)))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        tokio::spawn(async move { sender.send_request(req).await })
    } else {
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|e| LandropError::Protocol(format!("HTTP/1.1 upload handshake failed: {}", e)))?;
        tokio::spawn(async move {
            let _ = conn.await;
        });
        tokio::spawn(async move { sender.send_request(req).await })
    };

    Ok((chunk_tx, resp_fut))
}

#[allow(clippy::too_many_arguments)]
async fn stream_file_range(
    endpoint: &PeerEndpoint,
    session_id: &str,
    file_id: &str,
    file_name: &str,
    local_path: &PathBuf,
    seg_start: u64,
    seg_end: u64,
    segmented_header: bool,
    parallel_streams: usize,
    chunk_size: usize,
    compress_on_the_fly: bool,
    cancel: CancellationToken,
    seg_abort: CancellationToken,
    global_abort: CancellationToken,
    fault_limit: Option<u64>,
    fault_counter: Arc<AtomicU64>,
    progress: Arc<AsyncMutex<SharedProgress>>,
) -> Result<()> {
    let seg_len = seg_end.saturating_sub(seg_start);
    let (chunk_tx, resp_fut) = open_upload_stream(
        endpoint,
        session_id,
        file_id,
        seg_start,
        segmented_header.then_some(seg_len),
        parallel_streams,
    )
    .await?;

    let mut file = tokio::fs::File::open(local_path).await?;
    if seg_start > 0 {
        seek_file(&mut file, seg_start).await?;
    }

    let mut cursor = seg_start;
    let mut buf = vec![0u8; chunk_size];

    while cursor < seg_end {
        if cancel.is_cancelled() {
            drop(chunk_tx);
            return Err(LandropError::Cancelled);
        }
        if seg_abort.is_cancelled() || global_abort.is_cancelled() {
            drop(chunk_tx);
            let _ = resp_fut.await;
            return Err(LandropError::Interrupted {
                offset: cursor,
                resumable: true,
                reason: "Saluran paralel berhenti sementara".to_string(),
            });
        }

        let remaining = (seg_end - cursor) as usize;
        let max_read = if let Some(limit) = fault_limit {
            let already = fault_counter.load(Ordering::Relaxed);
            if already >= limit {
                let _ = chunk_tx
                    .send(Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "Simulated network drop",
                    )))
                    .await;
                drop(chunk_tx);
                let _ = resp_fut.await;
                return Err(LandropError::Interrupted {
                    offset: cursor,
                    resumable: true,
                    reason: "Simulasi koneksi terputus".to_string(),
                });
            }
            let budget = (limit - already) as usize;
            remaining.min(buf.len()).min(budget)
        } else {
            remaining.min(buf.len())
        };

        let n = read_chunk_exact_or_eof(&mut file, &mut buf[..max_read]).await?;
        if n == 0 {
            break;
        }

        let frame_bytes = encode_chunk_frame(&buf[..n], compress_on_the_fly)?;
        if chunk_tx
            .send(Ok(Frame::data(Bytes::from(frame_bytes))))
            .await
            .is_err()
        {
            return Err(LandropError::Interrupted {
                offset: cursor,
                resumable: true,
                reason: "Penerima memutus saluran upload".to_string(),
            });
        }

        let prev = cursor;
        cursor += n as u64;
        if fault_limit.is_some() {
            fault_counter.fetch_add(n as u64, Ordering::Relaxed);
        }
        progress
            .lock()
            .await
            .record_sent_range(file_id, prev, cursor, file_name);
    }

    drop(chunk_tx);

    let resp = resp_fut
        .await
        .map_err(|e| LandropError::Protocol(format!("Upload task join error: {}", e)))?
        .map_err(|e| LandropError::Interrupted {
            offset: cursor,
            resumable: true,
            reason: format!("Koneksi upload terputus: {}", e),
        })?;

    let status = resp.status();
    let resp_bytes = resp
        .collect()
        .await
        .map_err(|e| LandropError::Protocol(format!("Failed reading upload response: {}", e)))?
        .to_bytes();

    if status == StatusCode::GONE {
        return Err(LandropError::Cancelled);
    }
    if !status.is_success() {
        return Err(LandropError::Interrupted {
            offset: cursor,
            resumable: true,
            reason: format!(
                "Server returned {}: {}",
                status,
                String::from_utf8_lossy(&resp_bytes)
            ),
        });
    }

    Ok(())
}

#[allow(clippy::too_many_arguments)]
async fn stream_single_file_linear(
    endpoint: &PeerEndpoint,
    session_id: &str,
    file_id: &str,
    file_name: &str,
    local_path: &PathBuf,
    total_size: u64,
    start_offset: u64,
    parallel_streams: usize,
    chunk_size: usize,
    compress_on_the_fly: bool,
    cancel: CancellationToken,
    global_abort: CancellationToken,
    fault_limit: Option<u64>,
    fault_counter: Arc<AtomicU64>,
    progress: Arc<AsyncMutex<SharedProgress>>,
) -> Result<String> {
    let mut hasher: Sha256 = if start_offset > 0 {
        hash_file_prefix_streaming(local_path, start_offset, chunk_size).await?
    } else {
        Sha256::new()
    };

    let (chunk_tx, resp_fut) = open_upload_stream(
        endpoint,
        session_id,
        file_id,
        start_offset,
        None,
        parallel_streams,
    )
    .await?;

    let mut file = tokio::fs::File::open(local_path).await?;
    if start_offset > 0 {
        seek_file(&mut file, start_offset).await?;
    }

    let mut cursor = start_offset;
    let mut buf = vec![0u8; chunk_size];

    while cursor < total_size {
        if cancel.is_cancelled() {
            drop(chunk_tx);
            return Err(LandropError::Cancelled);
        }
        if global_abort.is_cancelled() {
            drop(chunk_tx);
            let _ = resp_fut.await;
            return Err(LandropError::Interrupted {
                offset: cursor,
                resumable: true,
                reason: "Transfer terhenti pada jalur lain".to_string(),
            });
        }

        let remaining = (total_size - cursor) as usize;
        let max_read = if let Some(limit) = fault_limit {
            let already = fault_counter.load(Ordering::Relaxed);
            if already >= limit {
                let _ = chunk_tx
                    .send(Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "Simulated network drop",
                    )))
                    .await;
                drop(chunk_tx);
                let _ = resp_fut.await;
                return Err(LandropError::Interrupted {
                    offset: cursor,
                    resumable: true,
                    reason: "Simulasi koneksi terputus".to_string(),
                });
            }
            let budget = (limit - already) as usize;
            remaining.min(buf.len()).min(budget)
        } else {
            remaining.min(buf.len())
        };

        let n = read_chunk_exact_or_eof(&mut file, &mut buf[..max_read]).await?;
        if n == 0 {
            break;
        }

        hasher.update(&buf[..n]);
        let frame_bytes = encode_chunk_frame(&buf[..n], compress_on_the_fly)?;

        if chunk_tx
            .send(Ok(Frame::data(Bytes::from(frame_bytes))))
            .await
            .is_err()
        {
            return Err(LandropError::Interrupted {
                offset: cursor,
                resumable: true,
                reason: "Penerima memutus saluran upload".to_string(),
            });
        }

        let prev = cursor;
        cursor += n as u64;
        if fault_limit.is_some() {
            fault_counter.fetch_add(n as u64, Ordering::Relaxed);
        }
        progress
            .lock()
            .await
            .record_sent_range(file_id, prev, cursor, file_name);
    }

    drop(chunk_tx);

    let resp = resp_fut
        .await
        .map_err(|e| LandropError::Protocol(format!("Upload task join error: {}", e)))?
        .map_err(|e| LandropError::Interrupted {
            offset: cursor,
            resumable: true,
            reason: format!("Koneksi upload terputus: {}", e),
        })?;

    let status = resp.status();
    let resp_bytes = resp
        .collect()
        .await
        .map_err(|e| LandropError::Protocol(format!("Failed reading upload response: {}", e)))?
        .to_bytes();

    if status == StatusCode::GONE {
        return Err(LandropError::Cancelled);
    }
    if !status.is_success() {
        return Err(LandropError::Interrupted {
            offset: cursor,
            resumable: true,
            reason: format!(
                "Server returned {}: {}",
                status,
                String::from_utf8_lossy(&resp_bytes)
            ),
        });
    }

    Ok(hex::encode(hasher.finalize()))
}
