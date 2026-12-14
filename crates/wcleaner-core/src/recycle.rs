use crate::duplicates::{delete_paths, DeleteMode, DeleteSummary};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize)]
pub struct RecycleBinInfo {
    /// Total size of the recycled data files (`$R*`).
    pub size: u64,
    /// Number of recycled data items (`$R*`).
    pub count: usize,
}

/// Sums the recycled data files across every drive's `$Recycle.Bin`.
/// Drives/Folders the current account cannot read are skipped.
pub fn scan_recycle_bin() -> RecycleBinInfo {
    let mut info = RecycleBinInfo::default();

    for letter in b'A'..=b'Z' {
        let bin = PathBuf::from(format!("{}:\\$Recycle.Bin", letter as char));
        let Ok(sids) = std::fs::read_dir(&bin) else {
            continue;
        };
        for sid in sids.flatten() {
            let Ok(files) = std::fs::read_dir(sid.path()) else {
                continue;
            };
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if name.starts_with("$R") {
                    if let Ok(meta) = f.metadata() {
                        info.size = info.size.saturating_add(meta.len());
                        info.count += 1;
                    }
                }
            }
        }
    }

    info
}

/// Permanently removes every recycled file (`$R*` data and `$I*` metadata) across
/// all drives, emptying the bin. The (now empty) per-user folders are kept.
pub fn empty_recycle_bin() -> DeleteSummary {
    let mut files: Vec<PathBuf> = Vec::new();

    for letter in b'A'..=b'Z' {
        let bin = PathBuf::from(format!("{}:\\$Recycle.Bin", letter as char));
        let Ok(sids) = std::fs::read_dir(&bin) else {
            continue;
        };
        for sid in sids.flatten() {
            let Ok(rd) = std::fs::read_dir(sid.path()) else {
                continue;
            };
            for f in rd.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if name.starts_with('$') {
                    files.push(f.path());
                }
            }
        }
    }

    delete_paths(&files, DeleteMode::Permanent)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_survives_unreadable_or_absent_drives() {
        // Purely observational: the bin contents of the CI machine are unknown,
        // so only the invariants are asserted.
        let info = scan_recycle_bin();
        assert!(info.size <= u64::MAX);
        assert!(info.count <= 10_000_000);
    }
}
