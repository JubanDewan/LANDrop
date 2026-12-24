use thiserror::Error;

pub type Result<T> = std::result::Result<T, LandropError>;

#[derive(Debug, Error)]
pub enum LandropError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("TLS/Security error: {0}")]
    Security(String),

    #[error("Protocol error: {0}")]
    Protocol(String),

    #[error("Discovery error: {0}")]
    Discovery(String),

    #[error("Transfer rejected by receiver: {0}")]
    Rejected(String),

    #[error("Approval timed out after {0} seconds")]
    ApprovalTimeout(u64),

    #[error("Insufficient disk space: available {available_bytes} bytes, required {required_bytes} bytes")]
    InsufficientDiskSpace {
        available_bytes: u64,
        required_bytes: u64,
    },

    #[error("SHA-256 verification failed: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("Connection interrupted at offset {offset} (resumable: {resumable}): {reason}")]
    Interrupted {
        offset: u64,
        resumable: bool,
        reason: String,
    },

    #[error("Transfer cancelled")]
    Cancelled,

    #[error("Invalid path (rejected for security): {0}")]
    InvalidPath(String),

    #[error("Invalid room code or peer address: {0}")]
    InvalidAddress(String),

    #[error("Peer unreachable at {0}: {1}")]
    Unreachable(String, String),
}
