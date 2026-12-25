pub mod client;
pub mod discovery;
pub mod error;
pub mod identity;
pub mod protocol;
pub mod security;
pub mod server;
pub mod storage;
pub mod streaming;

pub use client::{
    probe_peer, query_resume_state, send_cancel, send_paths, send_text, PeerEndpoint, SendOptions,
    SendReport,
};
pub use discovery::{DiscoveredPeer, DiscoveryService};
pub use error::{LandropError, Result};
pub use identity::{
    decode_room_code, default_device_alias, detect_local_ipv4, detect_network_name,
    detect_network_status, encode_room_code, format_ip_short, parse_manual_target, render_qr_svg,
    DeviceOs, NetworkStatus, QrConnectionPayload, ResolvedTarget, DEFAULT_DISCOVERY_PORT,
    DEFAULT_TRANSFER_PORT, MDNS_SERVICE_TYPE, MULTICAST_ADDR, PROTOCOL_VERSION,
};
pub use protocol::{
    covered_bytes, extract_urls, is_fully_covered, merge_ranges, missing_ranges,
    split_ranges_into_segments, CompletedRange, ConflictPolicy, DeviceInfo, FileItemMeta,
    FileProgressSnapshot, HistoryEntry, IncomingOfferEvent, OfferDecision, ReceivedTextEvent,
    ResumeFileStatus, ResumeStateResponse, TextTransferRequest, TextTransferResponse,
    TransferDirection, TransferKind, TransferOffer, TransferPhase, TransferProgressEvent,
    VerifyFileRequest, VerifyFileResponse,
};
pub use security::{build_tls_client_config, cert_sha256_hex, compute_verification_code, EphemeralTlsIdentity};
pub use server::{
    auto_accept_handler, auto_reject_handler, silent_timeout_handler, ApprovalCallback,
    ServerConfigOptions, TransferServer, UserApprovalDecision,
};
pub use storage::{
    available_disk_space, default_config_dir, default_disk_space_probe, default_download_dir,
    detect_conflicts, resolve_conflict_path, sanitize_relative_path, ConflictOutcome,
    DiskSpaceProbe, HistoryStore, ResumeFileCheckpoint, ResumeStore, ResumeTransferCheckpoint,
};
pub use streaming::{
    adaptive_chunk_size, build_offer_from_paths, clamp_chunk_size, clamp_parallel_streams,
    compute_file_sha256_streaming, encode_chunk_frame, hash_file_prefix_streaming,
    should_compress_path, ChunkFrameDecoder, SpeedTracker, DEFAULT_CHUNK_SIZE,
    DEFAULT_PARALLEL_STREAMS, DEFAULT_SEGMENT_THRESHOLD_BYTES, MAX_CHUNK_SIZE,
    MAX_PARALLEL_STREAMS, MIN_CHUNK_SIZE, MIN_PARALLEL_STREAMS,
};
