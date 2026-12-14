use crate::duplicates::{delete_paths, path_size_cancellable, DeleteMode, DeleteSummary};
use crate::path_expander::PathExpander;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpdateCacheItem {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub path: PathBuf,
    pub size: u64,
    pub default_selected: bool,
}

/// Safe, re-downloadable Windows Update cache locations. Clearing them never
/// breaks installed updates; Windows re-downloads whatever it needs again.
const UPDATE_CACHE_TARGETS: &[(&str, &str, &str)] = &[
    (
        r"%SystemRoot%\SoftwareDistribution\Download",
        "Windows 更新下载缓存",
        "Windows Update Download Cache",
    ),
    (
        r"%SystemRoot%\SoftwareDistribution\DeliveryOptimization",
        "传递优化缓存",
        "Delivery Optimization Cache",
    ),
];

pub fn scan_windows_update_caches(cancel: &AtomicBool) -> Vec<UpdateCacheItem> {
    let expander = PathExpander::new();
    let mut out: Vec<UpdateCacheItem> = Vec::new();

    for (raw, name_zh, name_en) in UPDATE_CACHE_TARGETS {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        for p in expander.resolve_paths(raw) {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if !p.is_dir() {
                continue;
            }
            let (size, _truncated) = path_size_cancellable(&p, cancel, 24);
            if size == 0 {
                continue;
            }
            out.push(UpdateCacheItem {
                id: format!("upd:{}", p.to_string_lossy().to_ascii_lowercase()),
                name_zh: name_zh.to_string(),
                name_en: name_en.to_string(),
                path: p,
                size,
                default_selected: true,
            });
        }
    }

    out.sort_by(|a, b| b.size.cmp(&a.size));
    out
}

/// Clears the CONTENTS of each cache directory while keeping the directory itself
/// (Windows Update recreates it on demand). Locked files are reported as failures.
pub fn clean_update_cache_items(items: &[UpdateCacheItem], mode: DeleteMode) -> DeleteSummary {
    let mut summary = DeleteSummary::default();

    for item in items {
        if !item.path.is_dir() {
            let sub = delete_paths(std::slice::from_ref(&item.path), mode);
            merge_summary(&mut summary, sub);
            continue;
        }

        let mut contents: Vec<PathBuf> = Vec::new();
        if let Ok(rd) = std::fs::read_dir(&item.path) {
            for e in rd.flatten() {
                contents.push(e.path());
            }
        }
        let sub = delete_paths(&contents, mode);
        merge_summary(&mut summary, sub);
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("wcleaner-upd-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("nested")).unwrap();
        dir
    }

    fn item_at(path: PathBuf) -> UpdateCacheItem {
        let size = path_size_cancellable(&path, &AtomicBool::new(false), 8).0;
        UpdateCacheItem {
            id: "test".into(),
            name_zh: "测试缓存".into(),
            name_en: "Test Cache".into(),
            path,
            size,
            default_selected: true,
        }
    }

    #[test]
    fn clean_keeps_cache_dir_and_empties_its_contents() {
        let dir = temp_dir("keepdir");
        std::fs::write(dir.join("a.bin"), [0u8; 16]).unwrap();
        std::fs::write(dir.join("nested").join("b.bin"), [0u8; 16]).unwrap();

        let summary = clean_update_cache_items(&[item_at(dir.clone())], DeleteMode::Permanent);

        assert!(dir.is_dir(), "the cache directory itself must survive");
        assert_eq!(
            std::fs::read_dir(&dir).unwrap().count(),
            0,
            "contents should be removed"
        );
        assert!(summary.deleted_count >= 2);
        assert!(summary.freed_bytes >= 32);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clean_skips_missing_dirs_without_counting_them_as_failures() {
        let missing = std::env::temp_dir().join("wcleaner-upd-missing-dir");
        let _ = std::fs::remove_dir_all(&missing);
        let summary = clean_update_cache_items(
            &[UpdateCacheItem {
                id: "test".into(),
                name_zh: "测试".into(),
                name_en: "Test".into(),
                path: missing,
                size: 0,
                default_selected: true,
            }],
            DeleteMode::Permanent,
        );
        assert_eq!(summary.deleted_count, 0);
        assert_eq!(summary.failed_count, 0);
    }
}

fn merge_summary(dst: &mut DeleteSummary, src: DeleteSummary) {
    dst.deleted_count += src.deleted_count;
    dst.freed_bytes = dst.freed_bytes.saturating_add(src.freed_bytes);
    dst.failed_count += src.failed_count;
    dst.failed_paths.extend(src.failed_paths);
}
