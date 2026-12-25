use crate::error::{LandropError, Result};
use crate::protocol::{covered_bytes, merge_ranges, CompletedRange, ConflictPolicy, FileItemMeta, HistoryEntry};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use sysinfo::Disks;

/// Optional override hook used in automated tests to simulate low disk space deterministically.
pub type DiskSpaceProbe = std::sync::Arc<dyn Fn(&Path) -> u64 + Send + Sync>;

pub fn default_disk_space_probe() -> DiskSpaceProbe {
    std::sync::Arc::new(|path: &Path| available_disk_space(path))
}

/// Returns available disk bytes for the filesystem containing `path`.
pub fn available_disk_space(path: &Path) -> u64 {
    let probe_path = if path.exists() {
        std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
    } else if let Some(parent) = path.parent() {
        std::fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf())
    } else {
        path.to_path_buf()
    };

    // Strip Windows verbatim prefix `\\?\` so mount points match sysinfo output.
    let probe_str = probe_path.to_string_lossy();
    let normalized = probe_str.strip_prefix(r"\\?\").unwrap_or(&probe_str);
    let normalized_lower = normalized.to_ascii_lowercase();

    let disks = Disks::new_with_refreshed_list();
    let mut best_len = 0usize;
    let mut best_avail: Option<u64> = None;

    for disk in disks.list() {
        let mount = disk.mount_point().to_string_lossy().to_ascii_lowercase();
        if normalized_lower.starts_with(&mount) && mount.len() >= best_len {
            best_len = mount.len();
            best_avail = Some(disk.available_space());
        }
    }

    best_avail.unwrap_or_else(|| {
        disks
            .list()
            .first()
            .map(|d| d.available_space())
            .unwrap_or(u64::MAX)
    })
}

/// Validates and sanitizes an untrusted relative path received over the network.
/// Rejects path traversal (`..`), absolute paths, Windows drive prefixes, and NUL bytes.
pub fn sanitize_relative_path(raw: &str) -> Result<PathBuf> {
    if raw.is_empty() || raw.contains('\0') {
        return Err(LandropError::InvalidPath(raw.to_string()));
    }
    let normalized = raw.replace('\\', "/");
    let path = Path::new(&normalized);
    let mut clean = PathBuf::new();

    for comp in path.components() {
        match comp {
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.is_empty() || s == "." || s == ".." || s.contains(':') {
                    return Err(LandropError::InvalidPath(raw.to_string()));
                }
                clean.push(seg);
            }
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(LandropError::InvalidPath(raw.to_string()));
            }
        }
    }

    if clean.as_os_str().is_empty() {
        return Err(LandropError::InvalidPath(raw.to_string()));
    }
    Ok(clean)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConflictOutcome {
    WriteTo(PathBuf),
    Skip,
}

/// Resolves file name collisions according to `ConflictPolicy`.
/// - `KeepBoth` (safe default): appends ` (1)`, ` (2)`, etc. before extension.
/// - `Overwrite`: writes directly to the existing target path.
/// - `Skip`: skips writing this file.
pub fn resolve_conflict_path(target: &Path, policy: ConflictPolicy) -> ConflictOutcome {
    if !target.exists() {
        return ConflictOutcome::WriteTo(target.to_path_buf());
    }
    match policy {
        ConflictPolicy::Overwrite => ConflictOutcome::WriteTo(target.to_path_buf()),
        ConflictPolicy::Skip => ConflictOutcome::Skip,
        ConflictPolicy::KeepBoth => {
            let parent = target.parent().unwrap_or_else(|| Path::new("."));
            let stem = target
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".to_string());
            let ext = target.extension().map(|e| e.to_string_lossy().to_string());

            for idx in 1u32..=10_000 {
                let candidate_name = match &ext {
                    Some(e) if !e.is_empty() => format!("{} ({}).{}", stem, idx, e),
                    _ => format!("{} ({})", stem, idx),
                };
                let candidate = parent.join(candidate_name);
                if !candidate.exists() {
                    return ConflictOutcome::WriteTo(candidate);
                }
            }
            ConflictOutcome::WriteTo(parent.join(format!("{}_{}", stem, uuid::Uuid::new_v4())))
        }
    }
}

/// Returns relative paths of files in `items` that already exist inside `save_dir`.
pub fn detect_conflicts(save_dir: &Path, items: &[FileItemMeta]) -> Vec<String> {
    let mut conflicts = Vec::new();
    for item in items {
        if item.is_dir {
            continue;
        }
        if let Ok(rel) = sanitize_relative_path(&item.relative_path) {
            if save_dir.join(&rel).exists() {
                conflicts.push(item.relative_path.clone());
            }
        }
    }
    conflicts
}

/// Persisted checkpoint for an active or interrupted incoming transfer so disconnects can resume.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeFileCheckpoint {
    pub file_id: String,
    pub relative_path: String,
    pub total_size: u64,
    pub bytes_received: u64,
    #[serde(default)]
    pub completed_ranges: Vec<CompletedRange>,
    pub completed: bool,
    pub final_sha256: Option<String>,
    pub saved_path: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResumeTransferCheckpoint {
    pub transfer_id: String,
    pub session_id: String,
    pub sender_fingerprint: String,
    pub files: HashMap<String, ResumeFileCheckpoint>,
    pub updated_at_ms: i64,
}

pub struct ResumeStore {
    root: PathBuf,
}

impl ResumeStore {
    pub fn new(save_dir: &Path) -> Self {
        Self {
            root: save_dir.join(".landrop_resume"),
        }
    }

    pub fn transfer_dir(&self, transfer_id: &str) -> PathBuf {
        self.root.join(transfer_id)
    }

    pub fn part_file_path(&self, transfer_id: &str, file_id: &str) -> PathBuf {
        self.transfer_dir(transfer_id)
            .join(format!("{}.part", file_id))
    }

    fn meta_path(&self, transfer_id: &str) -> PathBuf {
        self.transfer_dir(transfer_id).join("checkpoint.json")
    }

    pub fn load(&self, transfer_id: &str) -> Option<ResumeTransferCheckpoint> {
        let data = std::fs::read(self.meta_path(transfer_id)).ok()?;
        let mut cp: ResumeTransferCheckpoint = serde_json::from_slice(&data).ok()?;
        // Reconcile recorded bytes_received / completed_ranges with actual `.part` file on disk.
        for (fid, file_cp) in cp.files.iter_mut() {
            if !file_cp.completed {
                let p = self.part_file_path(transfer_id, fid);
                if let Ok(meta) = std::fs::metadata(&p) {
                    let disk_len = meta.len().min(file_cp.total_size);
                    if !file_cp.completed_ranges.is_empty() {
                        let clipped: Vec<CompletedRange> = file_cp
                            .completed_ranges
                            .iter()
                            .filter_map(|r| {
                                let s = r.start.min(disk_len);
                                let e = r.end.min(disk_len);
                                (e > s).then_some(CompletedRange { start: s, end: e })
                            })
                            .collect();
                        file_cp.completed_ranges = merge_ranges(clipped);
                        file_cp.bytes_received = covered_bytes(&file_cp.completed_ranges);
                    } else {
                        file_cp.bytes_received = disk_len;
                        if disk_len > 0 {
                            file_cp.completed_ranges = vec![CompletedRange {
                                start: 0,
                                end: disk_len,
                            }];
                        }
                    }
                } else {
                    file_cp.bytes_received = 0;
                    file_cp.completed_ranges.clear();
                }
            }
        }
        Some(cp)
    }

    pub fn save(&self, cp: &ResumeTransferCheckpoint) -> Result<()> {
        let dir = self.transfer_dir(&cp.transfer_id);
        std::fs::create_dir_all(&dir)?;
        let tmp = dir.join("checkpoint.json.tmp");
        let target = self.meta_path(&cp.transfer_id);
        let bytes = serde_json::to_vec_pretty(cp)?;
        std::fs::write(&tmp, bytes)?;
        let _ = std::fs::rename(&tmp, &target).or_else(|_| {
            std::fs::copy(&tmp, &target)?;
            let _ = std::fs::remove_file(&tmp);
            Ok::<(), std::io::Error>(())
        });
        Ok(())
    }

    pub fn cleanup_transfer(&self, transfer_id: &str) {
        let dir = self.transfer_dir(transfer_id);
        let _ = std::fs::remove_dir_all(dir);
    }
}

pub fn default_download_dir() -> PathBuf {
    if let Some(user_dirs) = directories::UserDirs::new() {
        if let Some(dl) = user_dirs.download_dir() {
            return dl.join("LAN-Drop");
        }
        return user_dirs.home_dir().join("LAN-Drop");
    }
    std::env::temp_dir().join("LAN-Drop")
}

pub fn default_config_dir() -> PathBuf {
    if let Some(proj) = directories::ProjectDirs::from("io", "landrop", "LANDrop") {
        return proj.data_local_dir().to_path_buf();
    }
    std::env::temp_dir().join("landrop_data")
}

/// JSON-backed transfer history log.
pub struct HistoryStore {
    path: PathBuf,
}

impl HistoryStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn load(&self) -> Vec<HistoryEntry> {
        let Ok(bytes) = std::fs::read(&self.path) else {
            return Vec::new();
        };
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn append(&self, entry: HistoryEntry) -> Result<Vec<HistoryEntry>> {
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut items = self.load();
        items.retain(|e| e.id != entry.id);
        items.insert(0, entry);
        items.truncate(500);
        let data = serde_json::to_vec_pretty(&items)?;
        std::fs::write(&self.path, data)?;
        Ok(items)
    }

    pub fn update_save_path(&self, id: &str, save_path: String) -> Result<Vec<HistoryEntry>> {
        let mut items = self.load();
        let mut changed = false;
        for item in items.iter_mut() {
            if item.id == id {
                item.save_path = Some(save_path.clone());
                changed = true;
            }
        }
        if changed {
            if let Some(parent) = self.path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let data = serde_json::to_vec_pretty(&items)?;
            std::fs::write(&self.path, data)?;
        }
        Ok(items)
    }

    pub fn clear(&self) -> Result<()> {
        if self.path.exists() {
            std::fs::remove_file(&self.path)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn rejects_path_traversal() {
        assert!(sanitize_relative_path("../secret.txt").is_err());
        assert!(sanitize_relative_path("foo/../../bar.txt").is_err());
        assert!(sanitize_relative_path("/etc/passwd").is_err());
        assert!(sanitize_relative_path("C:\\Windows\\system32").is_err());
        assert!(sanitize_relative_path("a\0b.txt").is_err());
        assert_eq!(
            sanitize_relative_path("folder/sub/file.bin").unwrap(),
            PathBuf::from("folder").join("sub").join("file.bin")
        );
    }

    #[test]
    fn resolves_keep_both_numbering() {
        let dir = tempdir().unwrap();
        let orig = dir.path().join("photo.jpg");
        std::fs::write(&orig, b"v1").unwrap();
        let first = resolve_conflict_path(&orig, ConflictPolicy::KeepBoth);
        assert_eq!(
            first,
            ConflictOutcome::WriteTo(dir.path().join("photo (1).jpg"))
        );
        std::fs::write(dir.path().join("photo (1).jpg"), b"v2").unwrap();
        let second = resolve_conflict_path(&orig, ConflictPolicy::KeepBoth);
        assert_eq!(
            second,
            ConflictOutcome::WriteTo(dir.path().join("photo (2).jpg"))
        );
        assert_eq!(
            resolve_conflict_path(&orig, ConflictPolicy::Overwrite),
            ConflictOutcome::WriteTo(orig.clone())
        );
        assert_eq!(
            resolve_conflict_path(&orig, ConflictPolicy::Skip),
            ConflictOutcome::Skip
        );
    }
}
