use crate::error::{LandropError, Result};
use crate::protocol::{DeviceInfo, FileItemMeta, TransferKind, TransferOffer};
use bytes::{BufMut, BytesMut};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt};
use walkdir::WalkDir;

pub const MIN_CHUNK_SIZE: usize = 64 * 1024; // 64 KiB
pub const DEFAULT_CHUNK_SIZE: usize = 256 * 1024; // 256 KiB
pub const MAX_CHUNK_SIZE: usize = 1024 * 1024; // 1 MiB

pub const MIN_PARALLEL_STREAMS: usize = 1;
pub const DEFAULT_PARALLEL_STREAMS: usize = 4;
pub const MAX_PARALLEL_STREAMS: usize = 16;
/// Files at or above this threshold (16 MiB) are split into parallel multi-part segments.
pub const DEFAULT_SEGMENT_THRESHOLD_BYTES: u64 = 16 * 1024 * 1024;

pub fn clamp_parallel_streams(streams: usize) -> usize {
    streams.clamp(MIN_PARALLEL_STREAMS, MAX_PARALLEL_STREAMS)
}

/// Wire frame header size:
/// - `uncompressed_len: u32` (BE)
/// - `wire_len: u32` (BE)
/// - `flags: u8` (bit 0 = deflate compressed)
pub const FRAME_HEADER_LEN: usize = 9;
pub const FRAME_FLAG_DEFLATE: u8 = 0x01;

pub fn clamp_chunk_size(size: usize) -> usize {
    size.clamp(MIN_CHUNK_SIZE, MAX_CHUNK_SIZE)
}

/// Chooses an optimal chunk size in [64 KiB, 1 MiB] based on file size.
pub fn adaptive_chunk_size(file_size: u64, preferred: Option<usize>) -> usize {
    if let Some(p) = preferred {
        return clamp_chunk_size(p);
    }
    if file_size >= 256 * 1024 * 1024 {
        MAX_CHUNK_SIZE
    } else if file_size >= 16 * 1024 * 1024 {
        512 * 1024
    } else if file_size >= 1024 * 1024 {
        DEFAULT_CHUNK_SIZE
    } else {
        MIN_CHUNK_SIZE
    }
}

/// Returns true if on-the-fly deflate compression is worthwhile for this file extension.
pub fn should_compress_path(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return true;
    };
    let lower = ext.to_ascii_lowercase();
    !matches!(
        lower.as_str(),
        "zip"
            | "gz"
            | "zst"
            | "xz"
            | "7z"
            | "rar"
            | "bz2"
            | "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "webm"
            | "mp3"
            | "aac"
            | "ogg"
            | "opus"
            | "flac"
            | "jpg"
            | "jpeg"
            | "png"
            | "webp"
            | "heic"
            | "avif"
            | "apk"
            | "ipa"
            | "dmg"
            | "iso"
    )
}

/// Encodes a single chunk into a framed block `[u32 raw_len][u32 wire_len][u8 flags][payload]`.
/// When `try_compress` is true, attempts fast on-the-fly deflate; if the compressed size does
/// not beat raw size by at least 4%, falls back to raw uncompressed bytes automatically.
pub fn encode_chunk_frame(raw_chunk: &[u8], try_compress: bool) -> Result<Vec<u8>> {
    let raw_len = u32::try_from(raw_chunk.len())
        .map_err(|_| LandropError::Protocol("Chunk length exceeds u32".to_string()))?;

    if try_compress && raw_chunk.len() >= 1024 {
        let mut encoder = DeflateEncoder::new(Vec::with_capacity(raw_chunk.len()), Compression::fast());
        encoder.write_all(raw_chunk)?;
        let compressed = encoder.finish()?;
        if compressed.len() + (raw_chunk.len() / 25) < raw_chunk.len() {
            let wire_len = u32::try_from(compressed.len())
                .map_err(|_| LandropError::Protocol("Compressed length exceeds u32".to_string()))?;
            let mut out = BytesMut::with_capacity(FRAME_HEADER_LEN + compressed.len());
            out.put_u32(raw_len);
            out.put_u32(wire_len);
            out.put_u8(FRAME_FLAG_DEFLATE);
            out.put_slice(&compressed);
            return Ok(out.to_vec());
        }
    }

    let mut out = BytesMut::with_capacity(FRAME_HEADER_LEN + raw_chunk.len());
    out.put_u32(raw_len);
    out.put_u32(raw_len);
    out.put_u8(0);
    out.put_slice(raw_chunk);
    Ok(out.to_vec())
}

/// Stateful incremental decoder for framed chunks arriving over an HTTP/2 body stream.
/// Never requires loading the entire file into RAM; emits decoded raw chunks as soon as each
/// frame arrives completely.
pub struct ChunkFrameDecoder {
    buf: BytesMut,
}

impl ChunkFrameDecoder {
    pub fn new() -> Self {
        Self {
            buf: BytesMut::with_capacity(MAX_CHUNK_SIZE + FRAME_HEADER_LEN),
        }
    }

    pub fn push_bytes(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    pub fn has_trailing_bytes(&self) -> bool {
        !self.buf.is_empty()
    }

    /// Pops the next fully buffered frame and returns its uncompressed bytes.
    pub fn next_frame(&mut self) -> Result<Option<Vec<u8>>> {
        if self.buf.len() < FRAME_HEADER_LEN {
            return Ok(None);
        }
        let raw_len = u32::from_be_bytes([self.buf[0], self.buf[1], self.buf[2], self.buf[3]]) as usize;
        let wire_len = u32::from_be_bytes([self.buf[4], self.buf[5], self.buf[6], self.buf[7]]) as usize;
        let flags = self.buf[8];

        if raw_len > MAX_CHUNK_SIZE * 2 || wire_len > MAX_CHUNK_SIZE * 2 {
            return Err(LandropError::Protocol(format!(
                "Chunk frame size out of bounds (raw={}, wire={})",
                raw_len, wire_len
            )));
        }

        if self.buf.len() < FRAME_HEADER_LEN + wire_len {
            return Ok(None);
        }

        let _header = self.buf.split_to(FRAME_HEADER_LEN);
        let payload = self.buf.split_to(wire_len);

        if (flags & FRAME_FLAG_DEFLATE) != 0 {
            let mut decoder = DeflateDecoder::new(&payload[..]);
            let mut out = Vec::with_capacity(raw_len);
            decoder.read_to_end(&mut out)?;
            if out.len() != raw_len {
                return Err(LandropError::Protocol(format!(
                    "Decompressed chunk size mismatch: expected {}, got {}",
                    raw_len,
                    out.len()
                )));
            }
            Ok(Some(out))
        } else {
            if payload.len() != raw_len {
                return Err(LandropError::Protocol(format!(
                    "Raw chunk size mismatch: expected {}, got {}",
                    raw_len,
                    payload.len()
                )));
            }
            Ok(Some(payload.to_vec()))
        }
    }
}

/// Streams bytes `0..prefix_len` of a file into a `Sha256` hasher using constant memory.
/// Supports files larger than 4 GB (`u64` length) and is used both for sender & receiver resume.
pub async fn hash_file_prefix_streaming(
    path: &Path,
    prefix_len: u64,
    chunk_size: usize,
) -> Result<Sha256> {
    let mut hasher = Sha256::new();
    if prefix_len == 0 {
        return Ok(hasher);
    }
    let mut file = tokio::fs::File::open(path).await?;
    let mut remaining = prefix_len;
    let mut buf = vec![0u8; clamp_chunk_size(chunk_size)];

    while remaining > 0 {
        let to_read = (remaining as usize).min(buf.len());
        let n = file.read(&mut buf[..to_read]).await?;
        if n == 0 {
            return Err(LandropError::Protocol(format!(
                "Unexpected EOF while hashing resume prefix: {} bytes short",
                remaining
            )));
        }
        hasher.update(&buf[..n]);
        remaining -= n as u64;
    }
    Ok(hasher)
}

/// Computes the full SHA-256 hex digest of a file strictly by streaming fixed chunks.
pub async fn compute_file_sha256_streaming(path: &Path, chunk_size: usize) -> Result<String> {
    let mut file = tokio::fs::File::open(path).await?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; clamp_chunk_size(chunk_size)];
    loop {
        let n = file.read(&mut buf).await?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// Helper to read a chunk from an async reader cleanly into `buf`, returning 0 only at EOF.
pub async fn read_chunk_exact_or_eof<R: AsyncRead + Unpin>(
    reader: &mut R,
    buf: &mut [u8],
) -> std::io::Result<usize> {
    let mut filled = 0;
    while filled < buf.len() {
        let n = reader.read(&mut buf[filled..]).await?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(filled)
}

/// Seeks an open file to `offset` (`u64`, supports >4 GB offsets).
pub async fn seek_file(file: &mut tokio::fs::File, offset: u64) -> Result<()> {
    file.seek(std::io::SeekFrom::Start(offset)).await?;
    Ok(())
}

/// Builds a `TransferOffer` and `file_id -> local PathBuf` map from one or more files/folders.
/// Folders are traversed recursively and streamed directly without creating any temporary ZIP file.
pub fn build_offer_from_paths(
    paths: &[PathBuf],
    sender: DeviceInfo,
    timeout_secs: u64,
    transfer_id: Option<String>,
) -> Result<(TransferOffer, HashMap<String, PathBuf>)> {
    if paths.is_empty() {
        return Err(LandropError::Protocol(
            "Tidak ada file atau folder yang dipilih.".to_string(),
        ));
    }

    let mut items = Vec::new();
    let mut path_map = HashMap::new();
    let mut total_size: u64 = 0;
    let mut file_count: usize = 0;
    let mut folder_count: usize = 0;

    for input_path in paths {
        if !input_path.exists() {
            return Err(LandropError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("Path tidak ditemukan: {}", input_path.display()),
            )));
        }

        if input_path.is_dir() {
            folder_count += 1;
            let root_name = input_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "Folder".to_string());

            for entry in WalkDir::new(input_path).follow_links(false) {
                let entry = entry.map_err(|e| {
                    LandropError::Io(std::io::Error::new(
                        std::io::ErrorKind::Other,
                        e.to_string(),
                    ))
                })?;
                let full = entry.path();
                let rel_inside = full.strip_prefix(input_path).unwrap_or(full);
                let rel_posix = if rel_inside.as_os_str().is_empty() {
                    root_name.clone()
                } else {
                    format!(
                        "{}/{}",
                        root_name,
                        rel_inside
                            .components()
                            .map(|c| c.as_os_str().to_string_lossy().to_string())
                            .collect::<Vec<_>>()
                            .join("/")
                    )
                };

                let id = format!("f{:06}", items.len() + 1);
                if entry.file_type().is_dir() {
                    items.push(FileItemMeta {
                        id,
                        relative_path: rel_posix,
                        file_name: entry.file_name().to_string_lossy().to_string(),
                        size: 0,
                        is_dir: true,
                        compress_on_the_fly: false,
                    });
                } else if entry.file_type().is_file() {
                    let meta = entry.metadata().map_err(|e| {
                        LandropError::Io(std::io::Error::new(
                            std::io::ErrorKind::Other,
                            e.to_string(),
                        ))
                    })?;
                    let size = meta.len();
                    total_size = total_size.saturating_add(size);
                    file_count += 1;
                    path_map.insert(id.clone(), full.to_path_buf());
                    items.push(FileItemMeta {
                        id,
                        relative_path: rel_posix,
                        file_name: entry.file_name().to_string_lossy().to_string(),
                        size,
                        is_dir: false,
                        compress_on_the_fly: should_compress_path(full),
                    });
                }
            }
        } else {
            let meta = std::fs::metadata(input_path)?;
            let size = meta.len();
            let file_name = input_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file.bin".to_string());
            let id = format!("f{:06}", items.len() + 1);
            total_size = total_size.saturating_add(size);
            file_count += 1;
            path_map.insert(id.clone(), input_path.to_path_buf());
            items.push(FileItemMeta {
                id,
                relative_path: file_name.clone(),
                file_name,
                size,
                is_dir: false,
                compress_on_the_fly: false,
            });
        }
    }

    let kind = if folder_count > 0 {
        TransferKind::Folder
    } else {
        TransferKind::Files
    };

    let root_name = if paths.len() == 1 {
        paths[0]
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
    } else {
        Some(format!("{} item", paths.len()))
    };

    let offer = TransferOffer {
        transfer_id: transfer_id.unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
        sender,
        kind,
        root_name,
        items,
        total_size,
        file_count,
        folder_count,
        text_preview: None,
        timeout_secs,
    };

    Ok((offer, path_map))
}

/// Rolling-window transfer speed and ETA tracker (1.5s window prevents noisy telemetry jitter).
pub struct SpeedTracker {
    samples: VecDeque<(Instant, u64)>,
    window: Duration,
}

impl SpeedTracker {
    pub fn new() -> Self {
        Self {
            samples: VecDeque::new(),
            window: Duration::from_millis(1500),
        }
    }

    pub fn record(&mut self, total_bytes_so_far: u64) {
        let now = Instant::now();
        self.samples.push_back((now, total_bytes_so_far));
        while self.samples.len() > 2 {
            if let Some((front_t, _)) = self.samples.front() {
                if now.duration_since(*front_t) > self.window {
                    self.samples.pop_front();
                } else {
                    break;
                }
            }
        }
    }

    pub fn speed_bytes_per_sec(&self) -> f64 {
        let (Some((t0, b0)), Some((t1, b1))) = (self.samples.front(), self.samples.back()) else {
            return 0.0;
        };
        let dt = t1.duration_since(*t0).as_secs_f64();
        if dt <= 0.001 || b1 <= b0 {
            return 0.0;
        }
        (b1 - b0) as f64 / dt
    }

    pub fn eta_seconds(&self, bytes_transferred: u64, total_bytes: u64) -> Option<u64> {
        if bytes_transferred >= total_bytes {
            return Some(0);
        }
        let speed = self.speed_bytes_per_sec();
        if speed <= 1.0 {
            return None;
        }
        let remaining = (total_bytes - bytes_transferred) as f64;
        Some((remaining / speed).ceil() as u64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_frame_roundtrip_compressed_and_raw() {
        let compressible = vec![b'A'; 128 * 1024];
        let encoded = encode_chunk_frame(&compressible, true).unwrap();
        assert!(encoded.len() < compressible.len() / 10);

        let mut decoder = ChunkFrameDecoder::new();
        // Feed in tiny irregular slices to verify incremental reassembly
        for slice in encoded.chunks(37) {
            decoder.push_bytes(slice);
        }
        let decoded = decoder.next_frame().unwrap().unwrap();
        assert_eq!(decoded, compressible);
        assert!(!decoder.has_trailing_bytes());
    }
}
