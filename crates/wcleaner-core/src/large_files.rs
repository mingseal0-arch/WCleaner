//! Fast large-file finder across drives or folders, with type classification.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LargeFileCategory {
    All,
    Video,
    Archive,
    Installer,
    DiskImage,
    Other,
}

impl LargeFileCategory {
    pub fn from_path(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match ext.as_str() {
            "mp4" | "mkv" | "avi" | "mov" | "wmv" | "flv" | "webm" | "m4v" | "mpg" | "mpeg"
            | "ts" => Self::Video,
            "zip" | "7z" | "rar" | "tar" | "gz" | "bz2" | "xz" | "zst" => Self::Archive,
            "exe" | "msi" | "msix" | "appx" | "dmg" | "pkg" => Self::Installer,
            "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "wim" | "esd" => Self::DiskImage,
            _ => Self::Other,
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::All => "ALL",
            Self::Video => "VID",
            Self::Archive => "ZIP",
            Self::Installer => "APP",
            Self::DiskImage => "ISO",
            Self::Other => "FILE",
        }
    }

    pub fn badge_for(self, lang: crate::i18n::Lang) -> &'static str {
        match lang {
            crate::i18n::Lang::EnUs => self.badge(),
            crate::i18n::Lang::ZhCn => match self {
                Self::All => "全部",
                Self::Video => "视频",
                Self::Archive => "压缩",
                Self::Installer => "安装",
                Self::DiskImage => "镜像",
                Self::Other => "文件",
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct LargeFileEntry {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub category: LargeFileCategory,
    pub modified: String,
}

/// Top-level system directories skipped to keep scans fast and safe.
const SKIP_TOP_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "winsxs",
    "recovery",
];

fn should_skip_dir(path: &Path, is_root_child: bool) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if is_root_child && SKIP_TOP_DIRS.contains(&lower.as_str()) {
        return true;
    }
    matches!(
        lower.as_str(),
        "$recycle.bin" | "system volume information" | "winsxs" | ".git" | "node_modules"
    )
}

fn format_modified(meta: &std::fs::Metadata) -> String {
    let Ok(mtime) = meta.modified() else {
        return String::new();
    };
    let dt: chrono::DateTime<chrono::Local> = mtime.into();
    dt.format("%Y-%m-%d").to_string()
}

/// Scans `roots` for files with size >= `min_bytes`. Results are sorted
/// descending by size and capped at `max_results`.
pub fn scan_large_files(
    roots: &[PathBuf],
    min_bytes: u64,
    max_results: usize,
    cancel: &AtomicBool,
) -> Vec<LargeFileEntry> {
    let mut found: Vec<LargeFileEntry> = Vec::new();
    let cap = max_results.max(1);

    for root in roots {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if !root.is_dir() {
            continue;
        }
        let mut stack: Vec<(PathBuf, bool)> = vec![(root.clone(), true)];
        while let Some((dir, is_root)) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(rd) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in rd.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let path = entry.path();
                let Ok(meta) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if meta.file_type().is_symlink() {
                    continue;
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::MetadataExt;
                    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                    if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                        continue;
                    }
                }
                if meta.is_dir() {
                    if !should_skip_dir(&path, is_root) {
                        stack.push((path, false));
                    }
                } else if meta.is_file() && meta.len() >= min_bytes {
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    found.push(LargeFileEntry {
                        category: LargeFileCategory::from_path(&path),
                        modified: format_modified(&meta),
                        size: meta.len(),
                        name,
                        path,
                    });
                }
            }
        }
    }

    found.sort_by_key(|a| std::cmp::Reverse(a.size));
    found.truncate(cap);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_extensions() {
        assert_eq!(
            LargeFileCategory::from_path(Path::new("movie.MKV")),
            LargeFileCategory::Video
        );
        assert_eq!(
            LargeFileCategory::from_path(Path::new("backup.7z")),
            LargeFileCategory::Archive
        );
        assert_eq!(
            LargeFileCategory::from_path(Path::new("setup.msi")),
            LargeFileCategory::Installer
        );
        assert_eq!(
            LargeFileCategory::from_path(Path::new("win11.iso")),
            LargeFileCategory::DiskImage
        );
        assert_eq!(
            LargeFileCategory::from_path(Path::new("data.bin")),
            LargeFileCategory::Other
        );
    }

    #[test]
    fn finds_files_above_threshold_sorted_desc() {
        let base = std::env::temp_dir().join("wcleaner_test_large_files");
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        std::fs::write(base.join("small.bin"), vec![0u8; 10]).unwrap();
        std::fs::write(base.join("mid.mp4"), vec![0u8; 100]).unwrap();
        std::fs::write(base.join("big.iso"), vec![0u8; 200]).unwrap();

        let cancel = AtomicBool::new(false);
        let hits = scan_large_files(std::slice::from_ref(&base), 50, 100, &cancel);
        assert_eq!(hits.len(), 2);
        assert_eq!(hits[0].name, "big.iso");
        assert_eq!(hits[1].name, "mid.mp4");

        let _ = std::fs::remove_dir_all(&base);
    }
}
