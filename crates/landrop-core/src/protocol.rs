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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompletedRange {
    pub start: u64,
    /// Exclusive end byte offset (`start < end`).
    pub end: u64,
}

/// Sorts and merges overlapping or adjacent byte ranges into a canonical minimal set.
pub fn merge_ranges(mut ranges: Vec<CompletedRange>) -> Vec<CompletedRange> {
    ranges.retain(|r| r.end > r.start);
    if ranges.is_empty() {
        return ranges;
    }
    ranges.sort_by_key(|r| (r.start, r.end));
    let mut merged: Vec<CompletedRange> = Vec::with_capacity(ranges.len());
    for r in ranges {
        if let Some(last) = merged.last_mut() {
            if r.start <= last.end {
                if r.end > last.end {
                    last.end = r.end;
                }
                continue;
            }
        }
        merged.push(r);
    }
    merged
}

/// Total unique bytes covered by a set of ranges.
pub fn covered_bytes(ranges: &[CompletedRange]) -> u64 {
    let merged = merge_ranges(ranges.to_vec());
    merged.iter().map(|r| r.end - r.start).sum()
}

/// Returns true if `ranges` completely covers `[0, total_size)`.
pub fn is_fully_covered(ranges: &[CompletedRange], total_size: u64) -> bool {
    if total_size == 0 {
        return true;
    }
    let merged = merge_ranges(ranges.to_vec());
    merged.len() == 1 && merged[0].start == 0 && merged[0].end >= total_size
}

/// Computes the exact missing byte intervals within `[0, total_size)` not present in `completed`.
pub fn missing_ranges(total_size: u64, completed: &[CompletedRange]) -> Vec<CompletedRange> {
    if total_size == 0 {
        return Vec::new();
    }
    let merged = merge_ranges(completed.to_vec());
    let mut missing = Vec::new();
    let mut cursor: u64 = 0;
    for r in merged {
        let start = r.start.min(total_size);
        let end = r.end.min(total_size);
        if start > cursor {
            missing.push(CompletedRange {
                start: cursor,
                end: start,
            });
        }
        if end > cursor {
            cursor = end;
        }
    }
    if cursor < total_size {
        missing.push(CompletedRange {
            start: cursor,
            end: total_size,
        });
    }
    missing
}

/// Splits missing byte ranges into up to `max_segments` balanced work segments (minimum
/// `min_segment_bytes` each unless a single missing gap is smaller) for parallel multi-stream upload.
pub fn split_ranges_into_segments(
    missing: &[CompletedRange],
    max_segments: usize,
    min_segment_bytes: u64,
) -> Vec<CompletedRange> {
    if missing.is_empty() || max_segments <= 1 {
        return missing.to_vec();
    }
    let total_missing: u64 = missing.iter().map(|r| r.end - r.start).sum();
    if total_missing == 0 {
        return Vec::new();
    }
    let min_seg = min_segment_bytes.max(64 * 1024);
    let target_segments = max_segments.min(((total_missing + min_seg - 1) / min_seg) as usize).max(1);
    if target_segments <= 1 {
        return missing.to_vec();
    }
    let seg_len = ((total_missing + target_segments as u64 - 1) / target_segments as u64).max(min_seg);

    let mut out = Vec::new();
    for gap in missing {
        let mut cur = gap.start;
        while cur < gap.end {
            let next = (cur + seg_len).min(gap.end);
            out.push(CompletedRange {
                start: cur,
                end: next,
            });
            cur = next;
        }
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfferDecision {
    pub accepted: bool,
    pub session_id: Option<String>,
    pub verification_code: String,
    pub conflict_policy: ConflictPolicy,
    pub per_file_policy: HashMap<String, ConflictPolicy>,
    pub resume_offsets: HashMap<String, u64>,
    #[serde(default)]
    pub resume_ranges: HashMap<String, Vec<CompletedRange>>,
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
    #[serde(default)]
    pub completed_ranges: Vec<CompletedRange>,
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
    #[serde(default)]
    pub parallel_streams: usize,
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
