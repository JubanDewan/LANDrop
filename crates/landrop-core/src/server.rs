use crate::error::{LandropError, Result};
use crate::identity::DeviceOs;
use crate::protocol::{
    covered_bytes, extract_urls, is_fully_covered, merge_ranges, CompletedRange, ConflictPolicy,
    DeviceInfo, FileProgressSnapshot, HistoryEntry, IncomingOfferEvent, OfferDecision,
    ReceivedTextEvent, ResumeFileStatus, ResumeStateResponse, TextTransferRequest,
    TextTransferResponse, TransferDirection, TransferKind, TransferOffer, TransferPhase,
    TransferProgressEvent, VerifyFileRequest, VerifyFileResponse,
};
use crate::security::{compute_verification_code, EphemeralTlsIdentity};
use crate::storage::{
    default_disk_space_probe, detect_conflicts, resolve_conflict_path, sanitize_relative_path,
    ConflictOutcome, DiskSpaceProbe, HistoryStore, ResumeFileCheckpoint, ResumeStore,
    ResumeTransferCheckpoint,
};
use crate::streaming::{
    compute_file_sha256_streaming, hash_file_prefix_streaming, ChunkFrameDecoder, SpeedTracker,
    DEFAULT_CHUNK_SIZE,
};
use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto;
use sha2::Digest;
use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::{broadcast, oneshot, Mutex as AsyncMutex};
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone)]
pub struct UserApprovalDecision {
    pub accepted: bool,
    pub conflict_policy: ConflictPolicy,
    pub per_file_policy: HashMap<String, ConflictPolicy>,
    pub reject_reason: Option<String>,
}

impl UserApprovalDecision {
    pub fn accept(conflict_policy: ConflictPolicy) -> Self {
        Self {
            accepted: true,
            conflict_policy,
            per_file_policy: HashMap::new(),
            reject_reason: None,
        }
    }

    pub fn reject(reason: impl Into<String>) -> Self {
        Self {
            accepted: false,
            conflict_policy: ConflictPolicy::KeepBoth,
            per_file_policy: HashMap::new(),
            reject_reason: Some(reason.into()),
        }
    }
}

pub type ApprovalCallback = Arc<
    dyn Fn(IncomingOfferEvent, oneshot::Sender<UserApprovalDecision>) + Send + Sync,
>;

#[derive(Clone)]
pub struct ServerConfigOptions {
    pub bind_addr: SocketAddr,
    pub save_dir: PathBuf,
    pub history_path: Option<PathBuf>,
    pub default_conflict_policy: ConflictPolicy,
    pub approval_timeout_secs: u64,
    pub disk_space_probe: Option<DiskSpaceProbe>,
}

struct ActiveReceiveSession {
    _session_id: String,
    offer: TransferOffer,
    verification_code: String,
    conflict_policy: ConflictPolicy,
    per_file_policy: HashMap<String, ConflictPolicy>,
    cancel: CancellationToken,
    file_progress: HashMap<String, FileProgressSnapshot>,
    completed_ranges: HashMap<String, Vec<CompletedRange>>,
    preallocated_files: HashSet<String>,
    computed_hashes: HashMap<String, String>,
    checkpoint: ResumeTransferCheckpoint,
    active_upload_streams: usize,
    peak_parallel_streams: usize,
    completed_files: usize,
    total_regular_files: usize,
    speed: SpeedTracker,
    last_emit: Instant,
}

pub struct TransferServer {
    pub local_addr: SocketAddr,
    pub tls_identity: EphemeralTlsIdentity,
    local_info: Arc<RwLock<DeviceInfo>>,
    save_dir: Arc<RwLock<PathBuf>>,
    default_conflict_policy: Arc<RwLock<ConflictPolicy>>,
    approval_timeout_secs: u64,
    disk_space_probe: DiskSpaceProbe,
    history_store: Option<Arc<HistoryStore>>,
    sessions: Arc<AsyncMutex<HashMap<String, Arc<AsyncMutex<ActiveReceiveSession>>>>>,
    transfer_to_session: Arc<AsyncMutex<HashMap<String, String>>>,
    approval_cb: Arc<RwLock<ApprovalCallback>>,
    progress_tx: broadcast::Sender<TransferProgressEvent>,
    text_tx: broadcast::Sender<ReceivedTextEvent>,
    shutdown: CancellationToken,
}

impl TransferServer {
    pub async fn start(
        mut local_info: DeviceInfo,
        tls_identity: EphemeralTlsIdentity,
        options: ServerConfigOptions,
        approval_cb: ApprovalCallback,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(&options.save_dir)?;
        let listener = TcpListener::bind(options.bind_addr).await?;
        let local_addr = listener.local_addr()?;
        local_info.port = local_addr.port();

        let (progress_tx, _) = broadcast::channel(256);
        let (text_tx, _) = broadcast::channel(64);

        let history_store = options
            .history_path
            .map(|p| Arc::new(HistoryStore::new(p)));

        let server = Arc::new(Self {
            local_addr,
            tls_identity: tls_identity.clone(),
            local_info: Arc::new(RwLock::new(local_info)),
            save_dir: Arc::new(RwLock::new(options.save_dir)),
            default_conflict_policy: Arc::new(RwLock::new(options.default_conflict_policy)),
            approval_timeout_secs: options.approval_timeout_secs,
            disk_space_probe: options
                .disk_space_probe
                .unwrap_or_else(default_disk_space_probe),
            history_store,
            sessions: Arc::new(AsyncMutex::new(HashMap::new())),
            transfer_to_session: Arc::new(AsyncMutex::new(HashMap::new())),
            approval_cb: Arc::new(RwLock::new(approval_cb)),
            progress_tx,
            text_tx,
            shutdown: CancellationToken::new(),
        });

        let acceptor = TlsAcceptor::from(tls_identity.server_config.clone());
        let srv = Arc::clone(&server);

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = srv.shutdown.cancelled() => break,
                    accept_res = listener.accept() => {
                        let Ok((tcp_stream, _remote_addr)) = accept_res else {
                            continue;
                        };
                        let _ = tcp_stream.set_nodelay(true);
                        let acceptor = acceptor.clone();
                        let srv_conn = Arc::clone(&srv);
                        tokio::spawn(async move {
                            let Ok(tls_stream) = acceptor.accept(tcp_stream).await else {
                                return;
                            };
                            let io = TokioIo::new(tls_stream);
                            let service = service_fn(move |req| {
                                let srv_req = Arc::clone(&srv_conn);
                                async move { Ok::<_, std::convert::Infallible>(srv_req.handle_request(req).await) }
                            });
                            let builder = auto::Builder::new(TokioExecutor::new());
                            if let Err(e) = builder.serve_connection(io, service).await {
                                tracing::debug!("TLS HTTP connection closed: {}", e);
                            }
                        });
                    }
                }
            }
        });

        Ok(server)
    }

    pub fn subscribe_progress(&self) -> broadcast::Receiver<TransferProgressEvent> {
        self.progress_tx.subscribe()
    }

    pub fn subscribe_text(&self) -> broadcast::Receiver<ReceivedTextEvent> {
        self.text_tx.subscribe()
    }

    pub fn local_info(&self) -> DeviceInfo {
        self.local_info.read().unwrap().clone()
    }

    pub fn set_alias(&self, alias: String) {
        if let Ok(mut g) = self.local_info.write() {
            g.alias = alias;
        }
    }

    pub fn set_save_dir(&self, dir: PathBuf) -> Result<()> {
        std::fs::create_dir_all(&dir)?;
        if let Ok(mut g) = self.save_dir.write() {
            *g = dir;
        }
        Ok(())
    }

    pub fn save_dir(&self) -> PathBuf {
        self.save_dir.read().unwrap().clone()
    }

    pub fn set_default_conflict_policy(&self, policy: ConflictPolicy) {
        if let Ok(mut g) = self.default_conflict_policy.write() {
            *g = policy;
        }
    }

    pub fn set_approval_callback(&self, cb: ApprovalCallback) {
        if let Ok(mut g) = self.approval_cb.write() {
            *g = cb;
        }
    }

    pub async fn cancel_session_by_transfer_id(&self, transfer_id: &str) {
        let session_id = {
            let map = self.transfer_to_session.lock().await;
            map.get(transfer_id).cloned()
        };
        if let Some(sid) = session_id {
            self.cancel_session_internal(&sid).await;
        }
    }

    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }

    async fn handle_request(&self, req: Request<Incoming>) -> Response<Full<Bytes>> {
        let method = req.method().clone();
        let path = req.uri().path().to_string();

        let res = match (method, path.as_str()) {
            (Method::GET, "/v1/info") => self.handle_info(),
            (Method::POST, "/v1/offer") => self.handle_offer(req).await,
            (Method::POST, "/v1/text") => self.handle_text(req).await,
            (Method::GET, p) if p.starts_with("/v1/resume/") => {
                let tid = p.trim_start_matches("/v1/resume/");
                self.handle_resume_query(tid).await
            }
            (Method::PUT, p) if p.starts_with("/v1/upload/") => {
                let rest = p.trim_start_matches("/v1/upload/");
                match rest.split_once('/') {
                    Some((sid, fid)) => self.handle_upload(sid, fid, req).await,
                    None => Err(LandropError::Protocol("Invalid upload path".to_string())),
                }
            }
            (Method::POST, p) if p.starts_with("/v1/verify/") => {
                let rest = p.trim_start_matches("/v1/verify/");
                match rest.split_once('/') {
                    Some((sid, fid)) => self.handle_verify(sid, fid, req).await,
                    None => Err(LandropError::Protocol("Invalid verify path".to_string())),
                }
            }
            (Method::POST, p) if p.starts_with("/v1/cancel/") => {
                let sid = p.trim_start_matches("/v1/cancel/");
                self.cancel_session_internal(sid).await;
                Ok(json_response(
                    StatusCode::OK,
                    &serde_json::json!({ "cancelled": true }),
                ))
            }
            _ => Ok(json_response(
                StatusCode::NOT_FOUND,
                &serde_json::json!({ "error": "not_found" }),
            )),
        };

        match res {
            Ok(resp) => resp,
            Err(e) => {
                let status = match &e {
                    LandropError::Rejected(_) => StatusCode::FORBIDDEN,
                    LandropError::ApprovalTimeout(_) => StatusCode::REQUEST_TIMEOUT,
                    LandropError::InsufficientDiskSpace { .. } => StatusCode::INSUFFICIENT_STORAGE,
                    LandropError::ChecksumMismatch { .. } => StatusCode::UNPROCESSABLE_ENTITY,
                    LandropError::InvalidPath(_) | LandropError::Protocol(_) => {
                        StatusCode::BAD_REQUEST
                    }
                    LandropError::Cancelled => StatusCode::GONE,
                    _ => StatusCode::INTERNAL_SERVER_ERROR,
                };
                json_response(status, &serde_json::json!({ "error": e.to_string() }))
            }
        }
    }

    fn handle_info(&self) -> Result<Response<Full<Bytes>>> {
        let info = self.local_info();
        Ok(json_response(StatusCode::OK, &info))
    }

    async fn handle_offer(&self, req: Request<Incoming>) -> Result<Response<Full<Bytes>>> {
        let body = req
            .collect()
            .await
            .map_err(|e| LandropError::Protocol(format!("Read offer body failed: {}", e)))?
            .to_bytes();
        let offer: TransferOffer = serde_json::from_slice(&body)?;

        // Validate all relative paths upfront before prompting the user.
        for item in &offer.items {
            sanitize_relative_path(&item.relative_path)?;
        }

        let save_dir = self.save_dir();
        let local_info = self.local_info();
        let verification_code = compute_verification_code(
            &local_info.fingerprint,
            &offer.sender.fingerprint,
            &offer.transfer_id,
        );

        let resume_store = ResumeStore::new(&save_dir);
        let existing_checkpoint = resume_store.load(&offer.transfer_id);

        // Compute remaining bytes needed (accounting for already-received ranges/offsets).
        let mut already_received: u64 = 0;
        let mut resume_offsets: HashMap<String, u64> = HashMap::new();
        let mut resume_ranges: HashMap<String, Vec<CompletedRange>> = HashMap::new();
        let mut is_valid_resume = false;

        if let Some(cp) = &existing_checkpoint {
            if cp.sender_fingerprint == offer.sender.fingerprint {
                is_valid_resume = true;
                for (fid, fcp) in &cp.files {
                    if fcp.completed {
                        resume_offsets.insert(fid.clone(), fcp.total_size);
                        if fcp.total_size > 0 {
                            resume_ranges.insert(
                                fid.clone(),
                                vec![CompletedRange {
                                    start: 0,
                                    end: fcp.total_size,
                                }],
                            );
                        }
                        already_received = already_received.saturating_add(fcp.total_size);
                    } else if !fcp.completed_ranges.is_empty() {
                        let merged = merge_ranges(fcp.completed_ranges.clone());
                        let cov = covered_bytes(&merged);
                        resume_offsets.insert(fid.clone(), cov);
                        resume_ranges.insert(fid.clone(), merged);
                        already_received = already_received.saturating_add(cov);
                    } else if fcp.bytes_received > 0 {
                        resume_offsets.insert(fid.clone(), fcp.bytes_received);
                        resume_ranges.insert(
                            fid.clone(),
                            vec![CompletedRange {
                                start: 0,
                                end: fcp.bytes_received,
                            }],
                        );
                        already_received = already_received.saturating_add(fcp.bytes_received);
                    }
                }
            }
        }

        let remaining_required = offer.total_size.saturating_sub(already_received);
        let available_disk_bytes = (self.disk_space_probe)(&save_dir);
        let insufficient_space = remaining_required > available_disk_bytes;
        let conflicting_files = detect_conflicts(&save_dir, &offer.items);

        // If this is a trusted resume of an already-accepted transfer with matching sender cert,
        // skip re-prompting the user unless disk space is now exhausted.
        let decision = if is_valid_resume && !insufficient_space {
            let default_policy = *self.default_conflict_policy.read().unwrap();
            UserApprovalDecision::accept(default_policy)
        } else {
            let timeout_secs = if offer.timeout_secs > 0 {
                offer.timeout_secs.min(120)
            } else {
                self.approval_timeout_secs
            };
            let expires_at_ms = now_ms() + (timeout_secs as i64 * 1000);
            let event = IncomingOfferEvent {
                offer: offer.clone(),
                verification_code: verification_code.clone(),
                available_disk_bytes,
                insufficient_space,
                conflicting_files,
                expires_at_ms,
            };

            let (tx, rx) = oneshot::channel();
            {
                let cb = self.approval_cb.read().unwrap().clone();
                cb(event, tx);
            }

            match tokio::time::timeout(Duration::from_secs(timeout_secs), rx).await {
                Ok(Ok(d)) => d,
                Ok(Err(_)) => UserApprovalDecision::reject("Dibatalkan oleh penerima"),
                Err(_) => {
                    let resp = OfferDecision {
                        accepted: false,
                        session_id: None,
                        verification_code,
                        conflict_policy: ConflictPolicy::KeepBoth,
                        per_file_policy: HashMap::new(),
                        resume_offsets: HashMap::new(),
                        resume_ranges: HashMap::new(),
                        reject_reason: Some(format!(
                            "Permintaan kedaluwarsa setelah {} detik",
                            timeout_secs
                        )),
                        available_disk_bytes: Some(available_disk_bytes),
                    };
                    return Ok(json_response(StatusCode::REQUEST_TIMEOUT, &resp));
                }
            }
        };

        if !decision.accepted {
            let resp = OfferDecision {
                accepted: false,
                session_id: None,
                verification_code,
                conflict_policy: decision.conflict_policy,
                per_file_policy: decision.per_file_policy,
                resume_offsets: HashMap::new(),
                resume_ranges: HashMap::new(),
                reject_reason: decision
                    .reject_reason
                    .or_else(|| Some("Transfer ditolak penerima".to_string())),
                available_disk_bytes: Some(available_disk_bytes),
            };
            return Ok(json_response(StatusCode::FORBIDDEN, &resp));
        }

        // Enforce disk space even if a buggy client or handler tried to accept.
        if insufficient_space {
            let resp = OfferDecision {
                accepted: false,
                session_id: None,
                verification_code,
                conflict_policy: decision.conflict_policy,
                per_file_policy: HashMap::new(),
                resume_offsets: HashMap::new(),
                resume_ranges: HashMap::new(),
                reject_reason: Some(format!(
                    "Ruang penyimpanan tidak cukup: tersisa {} byte, dibutuhkan {} byte",
                    available_disk_bytes, remaining_required
                )),
                available_disk_bytes: Some(available_disk_bytes),
            };
            return Ok(json_response(StatusCode::INSUFFICIENT_STORAGE, &resp));
        }

        // Create directory tree (including empty directories) upfront.
        for item in &offer.items {
            if item.is_dir {
                let rel = sanitize_relative_path(&item.relative_path)?;
                std::fs::create_dir_all(save_dir.join(rel))?;
            }
        }

        let session_id = existing_checkpoint
            .as_ref()
            .filter(|_| is_valid_resume)
            .map(|c| c.session_id.clone())
            .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

        let mut file_progress = HashMap::new();
        let mut completed_ranges_map = HashMap::new();
        let mut checkpoint_files = HashMap::new();
        let mut completed_files = 0usize;
        let mut total_regular_files = 0usize;

        for item in &offer.items {
            if item.is_dir {
                continue;
            }
            total_regular_files += 1;
            let prev_cp = existing_checkpoint
                .as_ref()
                .filter(|_| is_valid_resume)
                .and_then(|cp| cp.files.get(&item.id));

            let completed = prev_cp.map(|c| c.completed).unwrap_or(false);
            let ranges = if completed && item.size > 0 {
                vec![CompletedRange {
                    start: 0,
                    end: item.size,
                }]
            } else {
                resume_ranges.get(&item.id).cloned().unwrap_or_default()
            };
            let bytes_received = if completed {
                item.size
            } else {
                covered_bytes(&ranges)
            };
            let final_sha = prev_cp.and_then(|c| c.final_sha256.clone());
            let saved_path = prev_cp.and_then(|c| c.saved_path.clone());

            if completed {
                completed_files += 1;
            }

            file_progress.insert(
                item.id.clone(),
                FileProgressSnapshot {
                    file_id: item.id.clone(),
                    relative_path: item.relative_path.clone(),
                    size: item.size,
                    bytes_transferred: bytes_received,
                    sha256_verified: completed,
                    sha256: final_sha.clone(),
                    skipped: false,
                    saved_path: saved_path.clone(),
                },
            );

            completed_ranges_map.insert(item.id.clone(), ranges.clone());

            checkpoint_files.insert(
                item.id.clone(),
                ResumeFileCheckpoint {
                    file_id: item.id.clone(),
                    relative_path: item.relative_path.clone(),
                    total_size: item.size,
                    bytes_received,
                    completed_ranges: ranges,
                    completed,
                    final_sha256: final_sha,
                    saved_path,
                },
            );
        }

        let cp = ResumeTransferCheckpoint {
            transfer_id: offer.transfer_id.clone(),
            session_id: session_id.clone(),
            sender_fingerprint: offer.sender.fingerprint.clone(),
            files: checkpoint_files,
            updated_at_ms: now_ms(),
        };
        resume_store.save(&cp)?;

        let session = Arc::new(AsyncMutex::new(ActiveReceiveSession {
            _session_id: session_id.clone(),
            offer: offer.clone(),
            verification_code: verification_code.clone(),
            conflict_policy: decision.conflict_policy,
            per_file_policy: decision.per_file_policy.clone(),
            cancel: CancellationToken::new(),
            file_progress,
            completed_ranges: completed_ranges_map,
            preallocated_files: HashSet::new(),
            computed_hashes: HashMap::new(),
            checkpoint: cp,
            active_upload_streams: 0,
            peak_parallel_streams: 1,
            completed_files,
            total_regular_files,
            speed: SpeedTracker::new(),
            last_emit: Instant::now() - Duration::from_secs(1),
        }));

        {
            let mut sessions = self.sessions.lock().await;
            sessions.insert(session_id.clone(), Arc::clone(&session));
        }
        {
            let mut map = self.transfer_to_session.lock().await;
            map.insert(offer.transfer_id.clone(), session_id.clone());
        }

        // Emit initial Transferring event (or Completed if folder had only empty dirs)
        {
            let sess = session.lock().await;
            let phase = if total_regular_files == 0 || completed_files >= total_regular_files {
                TransferPhase::Completed
            } else {
                TransferPhase::Transferring
            };
            self.emit_session_progress(&sess, phase, None, None, true);
            if phase == TransferPhase::Completed {
                resume_store.cleanup_transfer(&offer.transfer_id);
                self.record_history(&sess, TransferPhase::Completed, true);
            }
        }

        let resp = OfferDecision {
            accepted: true,
            session_id: Some(session_id),
            verification_code,
            conflict_policy: decision.conflict_policy,
            per_file_policy: decision.per_file_policy,
            resume_offsets,
            resume_ranges,
            reject_reason: None,
            available_disk_bytes: Some(available_disk_bytes),
        };
        Ok(json_response(StatusCode::OK, &resp))
    }

    async fn handle_resume_query(&self, transfer_id: &str) -> Result<Response<Full<Bytes>>> {
        let save_dir = self.save_dir();
        let store = ResumeStore::new(&save_dir);
        let Some(cp) = store.load(transfer_id) else {
            return Ok(json_response(
                StatusCode::NOT_FOUND,
                &serde_json::json!({ "error": "no_resume_state" }),
            ));
        };
        let files = cp
            .files
            .into_iter()
            .map(|(k, v)| {
                (
                    k,
                    ResumeFileStatus {
                        file_id: v.file_id,
                        bytes_received: v.bytes_received,
                        completed_ranges: v.completed_ranges,
                        completed: v.completed,
                        final_sha256: v.final_sha256,
                    },
                )
            })
            .collect();
        let resp = ResumeStateResponse {
            transfer_id: cp.transfer_id,
            session_id: Some(cp.session_id),
            files,
        };
        Ok(json_response(StatusCode::OK, &resp))
    }

    async fn handle_upload(
        &self,
        session_id: &str,
        file_id: &str,
        req: Request<Incoming>,
    ) -> Result<Response<Full<Bytes>>> {
        let session = {
            let map = self.sessions.lock().await;
            map.get(session_id).cloned()
        }
        .ok_or_else(|| LandropError::Protocol(format!("Unknown session {}", session_id)))?;

        let offset: u64 = req
            .headers()
            .get("x-landrop-offset")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(0);

        let segment_len_hdr: Option<u64> = req
            .headers()
            .get("x-landrop-length")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok());

        let streams_hint: usize = req
            .headers()
            .get("x-landrop-streams")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(1);

        let is_segmented = segment_len_hdr.is_some();

        let (transfer_id, item, cancel, policy) = {
            let sess = session.lock().await;
            let item = sess
                .offer
                .items
                .iter()
                .find(|i| i.id == file_id && !i.is_dir)
                .cloned()
                .ok_or_else(|| LandropError::Protocol(format!("Unknown file_id {}", file_id)))?;
            let policy = sess
                .per_file_policy
                .get(file_id)
                .copied()
                .unwrap_or(sess.conflict_policy);
            (
                sess.offer.transfer_id.clone(),
                item,
                sess.cancel.clone(),
                policy,
            )
        };

        let seg_len = segment_len_hdr.unwrap_or_else(|| item.size.saturating_sub(offset));
        let seg_end = offset
            .checked_add(seg_len)
            .ok_or_else(|| LandropError::Protocol("Segment offset+length overflow".to_string()))?;
        if offset > item.size || seg_end > item.size {
            return Err(LandropError::Protocol(format!(
                "Segment [{}, {}) out of bounds for file size {}",
                offset, seg_end, item.size
            )));
        }

        let save_dir = self.save_dir();
        let rel_path = sanitize_relative_path(&item.relative_path)?;
        let target_path = save_dir.join(&rel_path);

        // If Skip policy applies and file exists, drain stream quickly and mark skipped.
        if matches!(
            resolve_conflict_path(&target_path, policy),
            ConflictOutcome::Skip
        ) {
            let mut body = req.into_body();
            while let Some(frame_res) = body.frame().await {
                if frame_res.is_err() {
                    break;
                }
            }
            let mut sess = session.lock().await;
            if let Some(fp) = sess.file_progress.get_mut(file_id) {
                fp.skipped = true;
                fp.bytes_transferred = item.size;
                fp.sha256_verified = true;
            }
            if item.size > 0 {
                sess.completed_ranges.insert(
                    file_id.to_string(),
                    vec![CompletedRange {
                        start: 0,
                        end: item.size,
                    }],
                );
            }
            return Ok(json_response(
                StatusCode::OK,
                &serde_json::json!({ "skipped": true, "bytes_received": item.size }),
            ));
        }

        let resume_store = ResumeStore::new(&save_dir);
        let part_path = resume_store.part_file_path(&transfer_id, file_id);
        if let Some(parent) = part_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        // Preallocate `.part` once under session lock so concurrent segments never truncate
        // each other's byte ranges on Windows or POSIX filesystems.
        {
            let mut sess = session.lock().await;
            sess.active_upload_streams += 1;
            sess.peak_parallel_streams = sess
                .peak_parallel_streams
                .max(sess.active_upload_streams)
                .max(streams_hint);

            if !sess.preallocated_files.contains(file_id) {
                let existing_len = std::fs::metadata(&part_path).map(|m| m.len()).unwrap_or(0);
                if !is_segmented && offset > existing_len {
                    sess.active_upload_streams = sess.active_upload_streams.saturating_sub(1);
                    return Err(LandropError::Protocol(format!(
                        "Requested resume offset {} exceeds on-disk bytes {}",
                        offset, existing_len
                    )));
                }
                let f = std::fs::OpenOptions::new()
                    .create(true)
                    .write(true)
                    .open(&part_path)?;
                if is_segmented {
                    if existing_len < item.size {
                        f.set_len(item.size)?;
                    }
                } else {
                    f.set_len(offset)?;
                }
                sess.preallocated_files.insert(file_id.to_string());
            }
        }

        // Fast-path linear SHA-256 only when doing a single unsegmented stream covering up to EOF.
        let mut linear_hasher = if !is_segmented && seg_end == item.size {
            let h = if offset > 0 {
                hash_file_prefix_streaming(&part_path, offset, DEFAULT_CHUNK_SIZE).await?
            } else {
                sha2::Sha256::new()
            };
            Some(h)
        } else {
            None
        };

        // Each stream opens its own file handle and writes strictly inside [offset, seg_end).
        let mut file = tokio::fs::OpenOptions::new()
            .write(true)
            .open(&part_path)
            .await?;
        file.seek(std::io::SeekFrom::Start(offset)).await?;

        let mut cursor = offset;
        let mut flushed_start = offset;
        let mut decoder = ChunkFrameDecoder::new();
        let mut body = req.into_body();
        let mut stream_interrupted: Option<String> = None;
        let mut aborted_cancelled = false;
        let mut protocol_err: Option<LandropError> = None;

        while let Some(frame_res) = body.frame().await {
            if cancel.is_cancelled() {
                aborted_cancelled = true;
                break;
            }
            match frame_res {
                Ok(frame) => {
                    if let Ok(data) = frame.into_data() {
                        decoder.push_bytes(&data);
                        loop {
                            match decoder.next_frame() {
                                Ok(Some(raw_chunk)) => {
                                    let next_cursor = cursor.saturating_add(raw_chunk.len() as u64);
                                    if next_cursor > seg_end {
                                        protocol_err = Some(LandropError::Protocol(format!(
                                            "Received bytes past segment boundary ({} > {})",
                                            next_cursor, seg_end
                                        )));
                                        break;
                                    }
                                    if let Some(h) = &mut linear_hasher {
                                        h.update(&raw_chunk);
                                    }
                                    file.write_all(&raw_chunk).await?;
                                    cursor = next_cursor;

                                    if cursor - flushed_start >= 1024 * 1024 {
                                        file.flush().await?;
                                        let mut sess = session.lock().await;
                                        self.record_range_locked(
                                            &mut sess,
                                            &resume_store,
                                            file_id,
                                            flushed_start,
                                            cursor,
                                            true,
                                        );
                                        flushed_start = cursor;
                                        if sess.last_emit.elapsed() >= Duration::from_millis(90)
                                            || cursor == seg_end
                                        {
                                            sess.last_emit = Instant::now();
                                            self.emit_session_progress(
                                                &sess,
                                                TransferPhase::Transferring,
                                                Some(item.file_name.clone()),
                                                None,
                                                true,
                                            );
                                        }
                                    } else {
                                        let mut sess = session.lock().await;
                                        self.record_range_locked(
                                            &mut sess,
                                            &resume_store,
                                            file_id,
                                            flushed_start,
                                            cursor,
                                            false,
                                        );
                                        flushed_start = cursor;
                                        if sess.last_emit.elapsed() >= Duration::from_millis(90)
                                            || cursor == seg_end
                                        {
                                            sess.last_emit = Instant::now();
                                            self.emit_session_progress(
                                                &sess,
                                                TransferPhase::Transferring,
                                                Some(item.file_name.clone()),
                                                None,
                                                true,
                                            );
                                        }
                                    }
                                }
                                Ok(None) => break,
                                Err(e) => {
                                    protocol_err = Some(e);
                                    break;
                                }
                            }
                        }
                        if protocol_err.is_some() {
                            break;
                        }
                    }
                }
                Err(e) => {
                    stream_interrupted = Some(e.to_string());
                    break;
                }
            }
        }

        let _ = file.flush().await;
        drop(file);

        // Atomically persist flushed byte range and release active stream slot.
        let (total_file_bytes, remaining_active) = {
            let mut sess = session.lock().await;
            sess.active_upload_streams = sess.active_upload_streams.saturating_sub(1);
            let total = self.record_range_locked(
                &mut sess,
                &resume_store,
                file_id,
                flushed_start,
                cursor,
                true,
            );
            (total, sess.active_upload_streams)
        };

        if aborted_cancelled {
            return Err(LandropError::Cancelled);
        }
        if let Some(err) = protocol_err {
            return Err(err);
        }

        if cursor < seg_end || stream_interrupted.is_some() || decoder.has_trailing_bytes() {
            let reason = stream_interrupted
                .unwrap_or_else(|| "Koneksi terputus sebelum segmen selesai".to_string());
            if remaining_active == 0 {
                let sess = session.lock().await;
                self.emit_session_progress(
                    &sess,
                    TransferPhase::PausedDisconnected,
                    Some(item.file_name.clone()),
                    Some(reason.clone()),
                    true,
                );
            }
            return Err(LandropError::Interrupted {
                offset: total_file_bytes,
                resumable: true,
                reason,
            });
        }

        if let Some(hasher) = linear_hasher {
            if cursor == item.size {
                let computed_hex = hex::encode(hasher.finalize());
                let mut sess = session.lock().await;
                sess.computed_hashes
                    .insert(file_id.to_string(), computed_hex);
            }
        }

        Ok(json_response(
            StatusCode::OK,
            &serde_json::json!({
                "segment_start": offset,
                "segment_end": cursor,
                "bytes_received": total_file_bytes,
                "ready_to_verify": total_file_bytes == item.size
            }),
        ))
    }

    async fn handle_verify(
        &self,
        session_id: &str,
        file_id: &str,
        req: Request<Incoming>,
    ) -> Result<Response<Full<Bytes>>> {
        let body = req
            .collect()
            .await
            .map_err(|e| LandropError::Protocol(format!("Read verify body failed: {}", e)))?
            .to_bytes();
        let verify_req: VerifyFileRequest = serde_json::from_slice(&body)?;

        let session = {
            let map = self.sessions.lock().await;
            map.get(session_id).cloned()
        }
        .ok_or_else(|| LandropError::Protocol(format!("Unknown session {}", session_id)))?;

        let (transfer_id, item, policy, cached_hash, was_skipped, ranges_complete) = {
            let sess = session.lock().await;
            let item = sess
                .offer
                .items
                .iter()
                .find(|i| i.id == file_id && !i.is_dir)
                .cloned()
                .ok_or_else(|| LandropError::Protocol(format!("Unknown file_id {}", file_id)))?;
            let policy = sess
                .per_file_policy
                .get(file_id)
                .copied()
                .unwrap_or(sess.conflict_policy);
            let cached = sess.computed_hashes.get(file_id).cloned();
            let skipped = sess
                .file_progress
                .get(file_id)
                .map(|f| f.skipped)
                .unwrap_or(false);
            let complete = sess
                .completed_ranges
                .get(file_id)
                .map(|r| is_fully_covered(r, item.size))
                .unwrap_or(item.size == 0);
            self.emit_session_progress(
                &sess,
                TransferPhase::VerifyingSha256,
                Some(item.file_name.clone()),
                None,
                true,
            );
            (
                sess.offer.transfer_id.clone(),
                item,
                policy,
                cached,
                skipped,
                complete,
            )
        };

        let save_dir = self.save_dir();
        let rel_path = sanitize_relative_path(&item.relative_path)?;
        let desired_target = save_dir.join(&rel_path);
        let resume_store = ResumeStore::new(&save_dir);

        if was_skipped {
            let mut sess = session.lock().await;
            sess.completed_files += 1;
            let all_done = sess.completed_files >= sess.total_regular_files;
            if all_done {
                resume_store.cleanup_transfer(&transfer_id);
                self.emit_session_progress(&sess, TransferPhase::Completed, None, None, false);
                self.record_history(&sess, TransferPhase::Completed, true);
            }
            return Ok(json_response(
                StatusCode::OK,
                &VerifyFileResponse {
                    verified: true,
                    actual_sha256: verify_req.expected_sha256,
                    saved_path: desired_target.to_string_lossy().to_string(),
                },
            ));
        }

        if !ranges_complete {
            return Err(LandropError::Protocol(format!(
                "Segmen file '{}' belum lengkap sebelum verifikasi SHA-256",
                item.file_name
            )));
        }

        let part_path = resume_store.part_file_path(&transfer_id, file_id);
        let actual_sha256 = match cached_hash {
            Some(h) => h,
            None => compute_file_sha256_streaming(&part_path, DEFAULT_CHUNK_SIZE).await?,
        };

        if !actual_sha256.eq_ignore_ascii_case(&verify_req.expected_sha256) {
            return Err(LandropError::ChecksumMismatch {
                expected: verify_req.expected_sha256,
                actual: actual_sha256,
            });
        }

        let final_path = match resolve_conflict_path(&desired_target, policy) {
            ConflictOutcome::WriteTo(p) => p,
            ConflictOutcome::Skip => {
                let _ = std::fs::remove_file(&part_path);
                desired_target
            }
        };

        if let Some(parent) = final_path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        if part_path.exists() {
            if final_path.exists() && policy == ConflictPolicy::Overwrite {
                let _ = std::fs::remove_file(&final_path);
            }
            std::fs::rename(&part_path, &final_path).or_else(|_| {
                std::fs::copy(&part_path, &final_path)?;
                let _ = std::fs::remove_file(&part_path);
                Ok::<(), std::io::Error>(())
            })?;
        }

        let saved_str = final_path.to_string_lossy().to_string();

        let mut sess = session.lock().await;
        if let Some(fp) = sess.file_progress.get_mut(file_id) {
            fp.bytes_transferred = item.size;
            fp.sha256_verified = true;
            fp.sha256 = Some(actual_sha256.clone());
            fp.saved_path = Some(saved_str.clone());
        }
        if let Some(fcp) = sess.checkpoint.files.get_mut(file_id) {
            fcp.bytes_received = item.size;
            fcp.completed = true;
            fcp.final_sha256 = Some(actual_sha256.clone());
            fcp.saved_path = Some(saved_str.clone());
            if item.size > 0 {
                fcp.completed_ranges = vec![CompletedRange {
                    start: 0,
                    end: item.size,
                }];
            }
        }
        sess.checkpoint.updated_at_ms = now_ms();
        let _ = resume_store.save(&sess.checkpoint);

        sess.completed_files += 1;
        let all_done = sess.completed_files >= sess.total_regular_files;

        if all_done {
            resume_store.cleanup_transfer(&transfer_id);
            self.emit_session_progress(&sess, TransferPhase::Completed, None, None, false);
            self.record_history(&sess, TransferPhase::Completed, true);
        } else {
            self.emit_session_progress(
                &sess,
                TransferPhase::Transferring,
                Some(item.file_name.clone()),
                None,
                true,
            );
        }

        Ok(json_response(
            StatusCode::OK,
            &VerifyFileResponse {
                verified: true,
                actual_sha256,
                saved_path: saved_str,
            },
        ))
    }

    async fn handle_text(&self, req: Request<Incoming>) -> Result<Response<Full<Bytes>>> {
        let body = req
            .collect()
            .await
            .map_err(|e| LandropError::Protocol(format!("Read text body failed: {}", e)))?
            .to_bytes();
        let text_req: TextTransferRequest = serde_json::from_slice(&body)?;
        let urls = extract_urls(&text_req.text);
        let ts = now_ms();

        let evt = ReceivedTextEvent {
            id: text_req.transfer_id.clone(),
            sender_name: text_req.sender.alias.clone(),
            sender_os: text_req.sender.os,
            sender_ip: text_req.sender.ip.clone(),
            text: text_req.text.clone(),
            urls,
            timestamp_ms: ts,
        };
        let _ = self.text_tx.send(evt);

        if let Some(store) = &self.history_store {
            let preview: String = text_req.text.chars().take(80).collect();
            let entry = HistoryEntry {
                id: text_req.transfer_id.clone(),
                direction: TransferDirection::Receive,
                kind: TransferKind::Text,
                title: preview,
                total_size: text_req.text.len() as u64,
                file_count: 1,
                peer_name: text_req.sender.alias,
                peer_os: text_req.sender.os,
                peer_ip: text_req.sender.ip,
                timestamp_ms: ts,
                status: TransferPhase::Completed,
                sha256_verified: true,
                save_path: None,
                text_content: Some(text_req.text),
            };
            let _ = store.append(entry);
        }

        Ok(json_response(
            StatusCode::OK,
            &TextTransferResponse {
                accepted: true,
                received_id: text_req.transfer_id,
                reject_reason: None,
            },
        ))
    }

    async fn cancel_session_internal(&self, session_id: &str) {
        let session = {
            let mut map = self.sessions.lock().await;
            map.remove(session_id)
        };
        if let Some(sess_arc) = session {
            let sess = sess_arc.lock().await;
            sess.cancel.cancel();
            let save_dir = self.save_dir();
            ResumeStore::new(&save_dir).cleanup_transfer(&sess.offer.transfer_id);
            self.emit_session_progress(
                &sess,
                TransferPhase::Cancelled,
                None,
                Some("Transfer dibatalkan".to_string()),
                false,
            );
            self.record_history(&sess, TransferPhase::Cancelled, false);
        }
    }

    /// Merges `[start, end)` into `sess.completed_ranges[file_id]`, updates speed tracker,
    /// and optionally persists `checkpoint.json` atomically while holding the session lock.
    fn record_range_locked(
        &self,
        sess: &mut ActiveReceiveSession,
        store: &ResumeStore,
        file_id: &str,
        start: u64,
        end: u64,
        persist_disk: bool,
    ) -> u64 {
        let entry = sess
            .completed_ranges
            .entry(file_id.to_string())
            .or_default();
        if end > start {
            entry.push(CompletedRange { start, end });
            *entry = merge_ranges(std::mem::take(entry));
        }
        let file_done = covered_bytes(entry);
        let merged_clone = entry.clone();

        if let Some(fp) = sess.file_progress.get_mut(file_id) {
            fp.bytes_transferred = file_done;
        }
        let total_done: u64 = sess
            .file_progress
            .values()
            .map(|f| f.bytes_transferred)
            .sum();
        sess.speed.record(total_done);

        if let Some(fcp) = sess.checkpoint.files.get_mut(file_id) {
            fcp.bytes_received = file_done;
            fcp.completed_ranges = merged_clone;
        }
        if persist_disk {
            sess.checkpoint.updated_at_ms = now_ms();
            let _ = store.save(&sess.checkpoint);
        }
        file_done
    }

    fn emit_session_progress(
        &self,
        sess: &ActiveReceiveSession,
        phase: TransferPhase,
        current_file: Option<String>,
        error_message: Option<String>,
        resumable: bool,
    ) {
        let mut files: Vec<FileProgressSnapshot> = sess.file_progress.values().cloned().collect();
        files.sort_by(|a, b| a.file_id.cmp(&b.file_id));
        let bytes_transferred: u64 = files.iter().map(|f| f.bytes_transferred).sum();
        let total_bytes = sess.offer.total_size;
        let percent = if total_bytes == 0 {
            100.0
        } else {
            ((bytes_transferred as f64 / total_bytes as f64) * 100.0).clamp(0.0, 100.0)
        };
        let speed = sess.speed.speed_bytes_per_sec();
        let eta = sess.speed.eta_seconds(bytes_transferred, total_bytes);
        let title = sess
            .offer
            .root_name
            .clone()
            .unwrap_or_else(|| format!("{} file", sess.offer.file_count));

        let evt = TransferProgressEvent {
            transfer_id: sess.offer.transfer_id.clone(),
            direction: TransferDirection::Receive,
            peer_name: sess.offer.sender.alias.clone(),
            peer_os: sess.offer.sender.os,
            peer_ip: sess.offer.sender.ip.clone(),
            kind: sess.offer.kind,
            title,
            phase,
            bytes_transferred,
            total_bytes,
            percent,
            speed_bytes_per_sec: speed,
            eta_seconds: eta,
            current_file,
            files,
            verification_code: Some(sess.verification_code.clone()),
            error_message,
            resumable,
            save_dir: Some(self.save_dir().to_string_lossy().to_string()),
            on_the_fly_folder: sess.offer.kind == TransferKind::Folder,
            parallel_streams: sess.peak_parallel_streams.max(1),
        };
        let _ = self.progress_tx.send(evt);
    }

    fn record_history(&self, sess: &ActiveReceiveSession, status: TransferPhase, verified: bool) {
        let Some(store) = &self.history_store else {
            return;
        };
        let title = sess
            .offer
            .root_name
            .clone()
            .unwrap_or_else(|| format!("{} file", sess.offer.file_count));
        let save_path = if sess.file_progress.len() == 1 {
            sess.file_progress
                .values()
                .next()
                .and_then(|f| f.saved_path.clone())
                .or_else(|| Some(self.save_dir().to_string_lossy().to_string()))
        } else {
            Some(self.save_dir().to_string_lossy().to_string())
        };

        let entry = HistoryEntry {
            id: sess.offer.transfer_id.clone(),
            direction: TransferDirection::Receive,
            kind: sess.offer.kind,
            title,
            total_size: sess.offer.total_size,
            file_count: sess.offer.file_count,
            peer_name: sess.offer.sender.alias.clone(),
            peer_os: sess.offer.sender.os,
            peer_ip: sess.offer.sender.ip.clone(),
            timestamp_ms: now_ms(),
            status,
            sha256_verified: verified,
            save_path,
            text_content: None,
        };
        let _ = store.append(entry);
    }
}

fn json_response<T: serde::Serialize>(status: StatusCode, body: &T) -> Response<Full<Bytes>> {
    let data = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    Response::builder()
        .status(status)
        .header("content-type", "application/json")
        .body(Full::new(Bytes::from(data)))
        .unwrap()
}

/// Convenience helper for CLI / automated tests that want an auto-accepting handler.
pub fn auto_accept_handler(policy: ConflictPolicy) -> ApprovalCallback {
    Arc::new(move |_evt, reply| {
        let _ = reply.send(UserApprovalDecision::accept(policy));
    })
}

/// Convenience helper for automated tests that want an auto-rejecting handler.
pub fn auto_reject_handler(reason: impl Into<String>) -> ApprovalCallback {
    let reason = reason.into();
    Arc::new(move |_evt, reply| {
        let _ = reply.send(UserApprovalDecision::reject(reason.clone()));
    })
}

/// Convenience helper for automated tests that never replies (to verify approval timeout).
pub fn silent_timeout_handler() -> ApprovalCallback {
    let hold: Arc<Mutex<Vec<oneshot::Sender<UserApprovalDecision>>>> =
        Arc::new(Mutex::new(Vec::new()));
    Arc::new(move |_evt, reply| {
        if let Ok(mut g) = hold.lock() {
            g.push(reply);
        }
    })
}

#[allow(dead_code)]
fn _os_label_unused(_: DeviceOs) {}
