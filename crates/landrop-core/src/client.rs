use crate::error::{LandropError, Result};
use crate::identity::DeviceOs;
use crate::protocol::{
    DeviceInfo, FileProgressSnapshot, OfferDecision, ResumeStateResponse, TextTransferRequest,
    TextTransferResponse, TransferDirection, TransferKind, TransferPhase, TransferProgressEvent,
    VerifyFileRequest, VerifyFileResponse,
};
use crate::security::{build_tls_client_config, compute_verification_code};
use crate::streaming::{
    adaptive_chunk_size, build_offer_from_paths, encode_chunk_frame, hash_file_prefix_streaming,
    read_chunk_exact_or_eof, seek_file, SpeedTracker,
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
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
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
    pub approval_timeout_secs: u64,
    pub auto_reconnect_attempts: u32,
    pub cancel: CancellationToken,
    /// Test-only fault injection: intentionally aborts the stream mid-file after sending N bytes
    /// so Fase 4 automated tests can verify exact offset saving & resume behavior.
    #[doc(hidden)]
    pub fault_abort_after_bytes: Option<u64>,
}

impl Default for SendOptions {
    fn default() -> Self {
        Self {
            transfer_id: None,
            chunk_size: None,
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

/// Queries the receiver for saved byte offsets of an interrupted transfer.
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

/// Sends one or more files or folders to a peer over TLS HTTP/2 with chunked streaming,
/// on-the-fly folder compression (zero temp ZIPs), incremental SHA-256 verification,
/// and offset-preserving disconnect resume.
pub async fn send_paths(
    endpoint: PeerEndpoint,
    sender_info: DeviceInfo,
    paths: &[PathBuf],
    options: SendOptions,
    progress_cb: Option<Arc<dyn Fn(TransferProgressEvent) + Send + Sync>>,
) -> Result<SendReport> {
    let (offer, path_map) = build_offer_from_paths(
        paths,
        sender_info.clone(),
        options.approval_timeout_secs,
        options.transfer_id.clone(),
    )?;

    // Step 1: Probe peer TLS certificate first so we can pin it and display the exact 6-digit
    // verification code on the sender side immediately while awaiting approval.
    let peer_info = probe_peer(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
    )
    .await?;
    let pinned_fp = peer_info.fingerprint.clone();
    let verification_code = compute_verification_code(
        &sender_info.fingerprint,
        &pinned_fp,
        &offer.transfer_id,
    );

    let title = offer
        .root_name
        .clone()
        .unwrap_or_else(|| format!("{} file", offer.file_count));

    let mut snapshots: Vec<FileProgressSnapshot> = offer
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

    let emit = |phase: TransferPhase,
                snaps: &[FileProgressSnapshot],
                speed: f64,
                eta: Option<u64>,
                cur_file: Option<String>,
                err: Option<String>,
                resumable: bool| {
        if let Some(cb) = &progress_cb {
            let done: u64 = snaps.iter().map(|s| s.bytes_transferred).sum();
            let pct = if offer.total_size == 0 {
                100.0
            } else {
                ((done as f64 / offer.total_size as f64) * 100.0).clamp(0.0, 100.0)
            };
            cb(TransferProgressEvent {
                transfer_id: offer.transfer_id.clone(),
                direction: TransferDirection::Send,
                peer_name: peer_info.alias.clone(),
                peer_os: peer_info.os,
                peer_ip: endpoint.ip.clone(),
                kind: offer.kind,
                title: title.clone(),
                phase,
                bytes_transferred: done,
                total_bytes: offer.total_size,
                percent: pct,
                speed_bytes_per_sec: speed,
                eta_seconds: eta,
                current_file: cur_file,
                files: snaps.to_vec(),
                verification_code: Some(verification_code.clone()),
                error_message: err,
                resumable,
                save_dir: None,
                on_the_fly_folder: offer.kind == TransferKind::Folder,
            });
        }
    };

    emit(
        TransferPhase::PendingApproval,
        &snapshots,
        0.0,
        None,
        None,
        None,
        false,
    );

    // Step 2: Send offer handshake and wait for receiver approval (up to timeout + network grace).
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

    let decision: OfferDecision = serde_json::from_slice(&resp_bytes).map_err(|e| {
        LandropError::Protocol(format!(
            "Invalid offer response ({}): {}",
            status, e
        ))
    })?;

    if status == StatusCode::REQUEST_TIMEOUT {
        let msg = decision
            .reject_reason
            .unwrap_or_else(|| "Permintaan persetujuan kedaluwarsa".to_string());
        emit(
            TransferPhase::Failed,
            &snapshots,
            0.0,
            None,
            None,
            Some(msg),
            false,
        );
        return Err(LandropError::ApprovalTimeout(options.approval_timeout_secs));
    }

    if status == StatusCode::INSUFFICIENT_STORAGE {
        let avail = decision.available_disk_bytes.unwrap_or(0);
        let msg = decision
            .reject_reason
            .unwrap_or_else(|| "Ruang penyimpanan penerima tidak cukup".to_string());
        emit(
            TransferPhase::Failed,
            &snapshots,
            0.0,
            None,
            None,
            Some(msg),
            false,
        );
        return Err(LandropError::InsufficientDiskSpace {
            available_bytes: avail,
            required_bytes: offer.total_size,
        });
    }

    if !status.is_success() || !decision.accepted {
        let reason = decision
            .reject_reason
            .unwrap_or_else(|| "Ditolak penerima".to_string());
        emit(
            TransferPhase::Failed,
            &snapshots,
            0.0,
            None,
            None,
            Some(reason.clone()),
            false,
        );
        return Err(LandropError::Rejected(reason));
    }

    let session_id = decision
        .session_id
        .ok_or_else(|| LandropError::Protocol("Missing session_id in offer decision".to_string()))?;

    let mut resume_offsets = decision.resume_offsets;
    for snap in &mut snapshots {
        if let Some(&off) = resume_offsets.get(&snap.file_id) {
            snap.bytes_transferred = off.min(snap.size);
            if snap.bytes_transferred == snap.size && snap.size > 0 {
                snap.sha256_verified = true;
            }
        }
    }

    let mut speed_tracker = SpeedTracker::new();
    let initial_done: u64 = snapshots.iter().map(|s| s.bytes_transferred).sum();
    speed_tracker.record(initial_done);

    emit(
        TransferPhase::Transferring,
        &snapshots,
        0.0,
        None,
        None,
        None,
        true,
    );

    // Step 3: Stream every file sequentially in chunks [64 KiB .. 1 MiB] without ever buffering
    // whole files in RAM. Supports automatic reconnect & resume from exact receiver offset.
    let mut verified_files = HashMap::new();
    let pinned_endpoint = PeerEndpoint {
        expected_fingerprint: Some(pinned_fp.clone()),
        ..endpoint.clone()
    };

    for item in offer.items.iter().filter(|i| !i.is_dir) {
        if options.cancel.is_cancelled() {
            let _ = send_cancel(&pinned_endpoint, &session_id).await;
            emit(
                TransferPhase::Cancelled,
                &snapshots,
                0.0,
                None,
                None,
                Some("Transfer dibatalkan".to_string()),
                false,
            );
            return Err(LandropError::Cancelled);
        }

        let local_path = path_map
            .get(&item.id)
            .ok_or_else(|| LandropError::Protocol(format!("Missing local path for {}", item.id)))?;

        let mut start_offset = resume_offsets.get(&item.id).copied().unwrap_or(0);
        if start_offset >= item.size && item.size > 0 {
            continue;
        }

        let chunk_size = adaptive_chunk_size(item.size, options.chunk_size);
        let mut attempts_left = options.auto_reconnect_attempts;

        let final_sha256: String = loop {
            if options.cancel.is_cancelled() {
                let _ = send_cancel(&pinned_endpoint, &session_id).await;
                emit(
                    TransferPhase::Cancelled,
                    &snapshots,
                    0.0,
                    None,
                    None,
                    Some("Transfer dibatalkan".to_string()),
                    false,
                );
                return Err(LandropError::Cancelled);
            }

            let stream_res = stream_single_file(
                &pinned_endpoint,
                &session_id,
                &item.id,
                &item.file_name,
                local_path,
                item.size,
                start_offset,
                chunk_size,
                item.compress_on_the_fly,
                options.cancel.clone(),
                options.fault_abort_after_bytes,
                &mut snapshots,
                &mut speed_tracker,
                &emit,
            )
            .await;

            match stream_res {
                Ok(sha) => break sha,
                Err(LandropError::Cancelled) => {
                    let _ = send_cancel(&pinned_endpoint, &session_id).await;
                    emit(
                        TransferPhase::Cancelled,
                        &snapshots,
                        0.0,
                        None,
                        None,
                        Some("Transfer dibatalkan".to_string()),
                        false,
                    );
                    return Err(LandropError::Cancelled);
                }
                Err(e) => {
                    let cur_offset = snapshots
                        .iter()
                        .find(|s| s.file_id == item.id)
                        .map(|s| s.bytes_transferred)
                        .unwrap_or(start_offset);

                    emit(
                        TransferPhase::PausedDisconnected,
                        &snapshots,
                        0.0,
                        None,
                        Some(item.file_name.clone()),
                        Some(e.to_string()),
                        true,
                    );

                    // If fault injection triggered or no auto-reconnect left, surface resumable error cleanly.
                    if options.fault_abort_after_bytes.is_some() || attempts_left == 0 {
                        return Err(LandropError::Interrupted {
                            offset: cur_offset,
                            resumable: true,
                            reason: e.to_string(),
                        });
                    }

                    attempts_left -= 1;
                    emit(
                        TransferPhase::Reconnecting,
                        &snapshots,
                        0.0,
                        None,
                        Some(item.file_name.clone()),
                        Some("Mencoba menyambung ulang...".to_string()),
                        true,
                    );
                    tokio::time::sleep(Duration::from_millis(800)).await;

                    if let Ok(Some(state)) =
                        query_resume_state(&pinned_endpoint, &offer.transfer_id).await
                    {
                        if let Some(fs) = state.files.get(&item.id) {
                            start_offset = fs.bytes_received;
                            resume_offsets.insert(item.id.clone(), start_offset);
                            if let Some(s) = snapshots.iter_mut().find(|s| s.file_id == item.id) {
                                s.bytes_transferred = start_offset;
                            }
                        }
                    }
                }
            }
        };

        // Step 4: Trigger SHA-256 verification on receiver.
        emit(
            TransferPhase::VerifyingSha256,
            &snapshots,
            speed_tracker.speed_bytes_per_sec(),
            Some(0),
            Some(item.file_name.clone()),
            None,
            true,
        );

        let verify_req = VerifyFileRequest {
            expected_sha256: final_sha256.clone(),
            total_bytes: item.size,
        };
        let (v_status, v_bytes, _) = send_json_request(
            &pinned_endpoint.ip,
            pinned_endpoint.port,
            pinned_endpoint.expected_fingerprint.clone(),
            Method::POST,
            &format!("/v1/verify/{}/{}", session_id, item.id),
            Some(&verify_req),
            Duration::from_secs(60),
        )
        .await?;

        if v_status == StatusCode::UNPROCESSABLE_ENTITY {
            emit(
                TransferPhase::Failed,
                &snapshots,
                0.0,
                None,
                Some(item.file_name.clone()),
                Some("Verifikasi SHA-256 gagal".to_string()),
                false,
            );
            return Err(LandropError::ChecksumMismatch {
                expected: final_sha256,
                actual: String::from_utf8_lossy(&v_bytes).to_string(),
            });
        }
        if !v_status.is_success() {
            return Err(LandropError::Protocol(format!(
                "Verify endpoint returned {}",
                v_status
            )));
        }

        let v_resp: VerifyFileResponse = serde_json::from_slice(&v_bytes)?;
        if let Some(snap) = snapshots.iter_mut().find(|s| s.file_id == item.id) {
            snap.bytes_transferred = item.size;
            snap.sha256_verified = v_resp.verified;
            snap.sha256 = Some(v_resp.actual_sha256.clone());
            snap.saved_path = Some(v_resp.saved_path.clone());
        }
        verified_files.insert(item.id.clone(), v_resp);
    }

    emit(
        TransferPhase::Completed,
        &snapshots,
        speed_tracker.speed_bytes_per_sec(),
        Some(0),
        None,
        None,
        false,
    );

    Ok(SendReport {
        transfer_id: offer.transfer_id,
        session_id,
        verification_code,
        total_bytes: offer.total_size,
        file_count: offer.file_count,
        verified_files,
    })
}

#[allow(clippy::too_many_arguments)]
async fn stream_single_file<F>(
    endpoint: &PeerEndpoint,
    session_id: &str,
    file_id: &str,
    file_name: &str,
    local_path: &PathBuf,
    total_size: u64,
    start_offset: u64,
    chunk_size: usize,
    compress_on_the_fly: bool,
    cancel: CancellationToken,
    fault_abort_after_bytes: Option<u64>,
    snapshots: &mut [FileProgressSnapshot],
    speed_tracker: &mut SpeedTracker,
    emit: &F,
) -> Result<String>
where
    F: Fn(
        TransferPhase,
        &[FileProgressSnapshot],
        f64,
        Option<u64>,
        Option<String>,
        Option<String>,
        bool,
    ),
{
    // Hash `0..start_offset` streaming if resuming, so full-file SHA-256 remains exact.
    let mut hasher: Sha256 = if start_offset > 0 {
        hash_file_prefix_streaming(local_path, start_offset, chunk_size).await?
    } else {
        Sha256::new()
    };

    let (tls, _, is_h2) = connect_tls_raw(
        &endpoint.ip,
        endpoint.port,
        endpoint.expected_fingerprint.clone(),
    )
    .await?;
    let io = TokioIo::new(tls);

    // Bounded backpressure channel (capacity 4 chunks) keeps peak RAM strictly bounded.
    let (chunk_tx, chunk_rx) = mpsc::channel::<std::result::Result<Frame<Bytes>, std::io::Error>>(4);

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

    let stream_body = StreamBody::new(ChunkRxStream(chunk_rx));

    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!(
            "https://{}:{}/v1/upload/{}/{}",
            endpoint.ip, endpoint.port, session_id, file_id
        ))
        .header("host", format!("{}:{}", endpoint.ip, endpoint.port))
        .header("content-type", "application/octet-stream")
        .header("x-landrop-offset", start_offset.to_string())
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

    let mut file = tokio::fs::File::open(local_path).await?;
    if start_offset > 0 {
        seek_file(&mut file, start_offset).await?;
    }

    let mut sent_in_file = start_offset;
    let mut sent_this_attempt: u64 = 0;
    let mut buf = vec![0u8; chunk_size];
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let total_all_files: u64 = snapshots.iter().map(|s| s.size).sum();

    while sent_in_file < total_size {
        if cancel.is_cancelled() {
            drop(chunk_tx);
            return Err(LandropError::Cancelled);
        }

        let remaining = (total_size - sent_in_file) as usize;
        let max_read = if let Some(limit) = fault_abort_after_bytes {
            let left_before_fault = limit.saturating_sub(sent_this_attempt) as usize;
            if left_before_fault == 0 {
                // Forcefully drop the stream mid-flight to simulate an abrupt Wi-Fi drop.
                let _ = chunk_tx
                    .send(Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "Simulated network drop",
                    )))
                    .await;
                drop(chunk_tx);
                let _ = resp_fut.await;
                return Err(LandropError::Interrupted {
                    offset: sent_in_file,
                    resumable: true,
                    reason: "Simulasi koneksi terputus".to_string(),
                });
            }
            remaining.min(buf.len()).min(left_before_fault)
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
                offset: sent_in_file,
                resumable: true,
                reason: "Penerima memutus saluran upload".to_string(),
            });
        }

        sent_in_file += n as u64;
        sent_this_attempt += n as u64;

        if let Some(snap) = snapshots.iter_mut().find(|s| s.file_id == file_id) {
            snap.bytes_transferred = sent_in_file;
        }
        let total_done: u64 = snapshots.iter().map(|s| s.bytes_transferred).sum();
        speed_tracker.record(total_done);

        if last_emit.elapsed() >= Duration::from_millis(90) || sent_in_file == total_size {
            last_emit = Instant::now();
            emit(
                TransferPhase::Transferring,
                snapshots,
                speed_tracker.speed_bytes_per_sec(),
                speed_tracker.eta_seconds(total_done, total_all_files),
                Some(file_name.to_string()),
                None,
                true,
            );
        }
    }

    // Signal EOF to the streaming HTTP/2 request body.
    drop(chunk_tx);

    let resp = resp_fut
        .await
        .map_err(|e| LandropError::Protocol(format!("Upload task join error: {}", e)))?
        .map_err(|e| LandropError::Interrupted {
            offset: sent_in_file,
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
            offset: sent_in_file,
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
