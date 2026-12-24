use crate::identity::{DeviceOs, PROTOCOL_VERSION};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceInfo {
    pub device_id: String,
    pub alias: String,
    pub os: DeviceOs,
    pub ip: String,
    pub port: u16,
    pub fingerprint: String,
    pub room_code: String,
    pub protocol_version: String,
}

impl DeviceInfo {
    pub fn new(
        device_id: String,
        alias: String,
        os: DeviceOs,
        ip: String,
        port: u16,
        fingerprint: String,
        room_code: String,
    ) -> Self {
        Self {
            device_id,
            alias,
            os,
            ip,
            port,
            fingerprint,
            room_code,
            protocol_version: PROTOCOL_VERSION.to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferKind {
    Files,
    Folder,
    Text,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TransferDirection {
    Send,
    Receive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictPolicy {
    KeepBoth,
    Overwrite,
    Skip,
}

impl Default for ConflictPolicy {
    fn default() -> Self {
        Self::KeepBoth
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileItemMeta {
    pub id: String,
    /// Relative POSIX path (e.g. `report.pdf` or `Photos/2026/img1.jpg`).
    pub relative_path: String,
    pub file_name: String,
    pub size: u64,
    pub is_dir: bool,
    /// When true, stream body uses on-the-fly deflate compression without temp archives.
    pub compress_on_the_fly: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferOffer {
    pub transfer_id: String,
    pub sender: DeviceInfo,
    pub kind: TransferKind,
    pub root_name: Option<String>,
    pub items: Vec<FileItemMeta>,
    pub total_size: u64,
    pub file_count: usize,
    pub folder_count: usize,
    pub text_preview: Option<String>,
    pub timeout_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfferDecision {
    pub accepted: bool,
    pub session_id: Option<String>,
    pub verification_code: String,
    pub conflict_policy: ConflictPolicy,
    pub per_file_policy: HashMap<String, ConflictPolicy>,
    pub resume_offsets: HashMap<String, u64>,
    pub reject_reason: Option<String>,
    pub available_disk_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyFileRequest {
    pub expected_sha256: String,
    pub total_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyFileResponse {
    pub verified: bool,
    pub actual_sha256: String,
    pub saved_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeFileStatus {
    pub file_id: String,
    pub bytes_received: u64,
    pub completed: bool,
    pub final_sha256: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeStateResponse {
    pub transfer_id: String,
    pub session_id: Option<String>,
    pub files: HashMap<String, ResumeFileStatus>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextTransferRequest {
    pub transfer_id: String,
    pub sender: DeviceInfo,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextTransferResponse {
    pub accepted: bool,
    pub received_id: String,
    pub reject_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ReceivedTextEvent {
    pub id: String,
    pub sender_name: String,
    pub sender_os: DeviceOs,
    pub sender_ip: String,
    pub text: String,
    pub urls: Vec<String>,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransferPhase {
    PendingApproval,
    Transferring,
    VerifyingSha256,
    PausedDisconnected,
    Reconnecting,
    Completed,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileProgressSnapshot {
    pub file_id: String,
    pub relative_path: String,
    pub size: u64,
    pub bytes_transferred: u64,
    pub sha256_verified: bool,
    pub sha256: Option<String>,
    pub skipped: bool,
    pub saved_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgressEvent {
    pub transfer_id: String,
    pub direction: TransferDirection,
    pub peer_name: String,
    pub peer_os: DeviceOs,
    pub peer_ip: String,
    pub kind: TransferKind,
    pub title: String,
    pub phase: TransferPhase,
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_bytes_per_sec: f64,
    pub eta_seconds: Option<u64>,
    pub current_file: Option<String>,
    pub files: Vec<FileProgressSnapshot>,
    pub verification_code: Option<String>,
    pub error_message: Option<String>,
    pub resumable: bool,
    pub save_dir: Option<String>,
    pub on_the_fly_folder: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingOfferEvent {
    pub offer: TransferOffer,
    pub verification_code: String,
    pub available_disk_bytes: u64,
    pub insufficient_space: bool,
    pub conflicting_files: Vec<String>,
    pub expires_at_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub direction: TransferDirection,
    pub kind: TransferKind,
    pub title: String,
    pub total_size: u64,
    pub file_count: usize,
    pub peer_name: String,
    pub peer_os: DeviceOs,
    pub peer_ip: String,
    pub timestamp_ms: i64,
    pub status: TransferPhase,
    pub sha256_verified: bool,
    pub save_path: Option<String>,
    pub text_content: Option<String>,
}

pub fn extract_urls(text: &str) -> Vec<String> {
    let mut urls = Vec::new();
    for token in text.split_whitespace() {
        let trimmed = token.trim_matches(|c: char| {
            matches!(c, '(' | ')' | '[' | ']' | '<' | '>' | '"' | '\'' | ',' | ';')
        });
        let trimmed = trimmed.trim_end_matches('.');
        if trimmed.starts_with("https://") || trimmed.starts_with("http://") {
            if !urls.iter().any(|u| u == trimmed) {
                urls.push(trimmed.to_string());
            }
        }
    }
    urls
}
