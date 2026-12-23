use crate::i18n::Lang;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Count of directories whose contents could not be read during disk analysis
/// (permission-denied, long-path, or other I/O errors). Exposed via
/// `take_skipped_dir_count()` so the UI can warn about silently-skipped subtrees
/// instead of undercounting with no indication.
static SKIPPED_DIR_COUNT: AtomicU64 = AtomicU64::new(0);

/// Returns (and resets) the number of unreadable directories skipped so far.
pub fn take_skipped_dir_count() -> u64 {
    SKIPPED_DIR_COUNT.swap(0, Ordering::Relaxed)
}

/// Maximum loose files retained individually per directory to keep RAM bounded
/// even when scanning a 1,000,000-file drive; remaining tiny files are aggregated.
const MAX_LOOSE_FILES_PER_DIR: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskNode {
    pub name: String,
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: u64,
    pub file_count: u64,
    pub dir_count: u64,
    pub children: Vec<DiskNode>,
    /// MFT record topology reports hard-link-associated entries when available.
    #[serde(default)]
    pub hard_link_count: u16,
    /// Secondary path to the same MFT file record; its byte size is excluded from totals.
    #[serde(default)]
    pub is_hard_link_secondary: bool,
    /// Known namespace paths for the same MFT record when available.
    #[serde(default)]
    pub hard_link_entries: Vec<String>,
}

impl DiskNode {
    /// Returns true if this directory contains at least one subdirectory.
    pub fn has_subdirs(&self) -> bool {
        self.children.iter().any(|c| c.is_dir)
    }

    /// Resolves a nested node by walking a path of child indices from the root.
    pub fn resolve_by_indices(&self, indices: &[usize]) -> &DiskNode {
        let mut cur = self;
        for &idx in indices {
            if let Some(next) = cur.children.get(idx) {
                cur = next;
            } else {
                break;
            }
        }
        cur
    }
}

/// Lists available local drive roots on Windows (e.g. `C:\`, `D:\`), or `/` on Unix.
pub fn list_available_drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        let mut drives = Vec::new();
        for letter in b'A'..=b'Z' {
            let root = PathBuf::from(format!("{}:\\", letter as char));
            if root.exists() {
                drives.push(root);
            }
        }
        drives
    }
    #[cfg(not(windows))]
    {
        vec![PathBuf::from("/")]
    }
}

fn is_reparse_point(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if let Ok(meta) = std::fs::symlink_metadata(path) {
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            return (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0;
        }
    }
    let _ = path;
    false
}

/// Analyzes the directory tree under `root` in parallel, skipping Windows symlinks/junctions
/// so system reparse points (e.g. `Documents and Settings`, `Application Data`) are never
/// double-counted or looped. All children at every level are sorted descending by size.
pub fn analyze_disk(
    root: &Path,
    cancel: &AtomicBool,
    progress_files: &AtomicU64,
    progress_bytes: &AtomicU64,
    lang: Lang,
) -> Option<DiskNode> {
    if cancel.load(Ordering::Relaxed) || !root.is_dir() {
        return None;
    }

    SKIPPED_DIR_COUNT.store(0, Ordering::Relaxed);
    let rd = match std::fs::read_dir(root) {
        Ok(rd) => rd,
        Err(_) => {
            SKIPPED_DIR_COUNT.fetch_add(1, Ordering::Relaxed);
            return None;
        }
    };
    let top_entries: Vec<std::fs::DirEntry> = rd.flatten().collect();

    // Parallelize across top-level entries for fast multi-core scanning
    let top_children: Vec<DiskNode> = top_entries
        .par_iter()
        .filter_map(|entry| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let ft = entry.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();

            if ft.is_file() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                progress_files.fetch_add(1, Ordering::Relaxed);
                progress_bytes.fetch_add(size, Ordering::Relaxed);
                Some(DiskNode {
                    name,
                    path,
                    is_dir: false,
                    size,
                    file_count: 1,
                    dir_count: 0,
                    children: Vec::new(),
                    hard_link_count: 1,
                    is_hard_link_secondary: false,
                    hard_link_entries: Vec::new(),
                })
            } else if ft.is_dir() && !is_reparse_point(&path) {
                scan_dir_recursive(&path, name, 1, cancel, progress_files, progress_bytes, lang)
            } else {
                None
            }
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut total_size = 0u64;
    let mut total_files = 0u64;
    let mut total_dirs = 0u64;

    for child in top_children {
        total_size = total_size.saturating_add(child.size);
        total_files = total_files.saturating_add(child.file_count);
        if child.is_dir {
            total_dirs = total_dirs.saturating_add(1 + child.dir_count);
            dirs.push(child);
        } else {
            files.push(child);
        }
    }

    let children = merge_and_sort_children(dirs, files, root, lang);
    let root_name = root
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| root.to_string_lossy().to_string());

    Some(DiskNode {
        name: root_name,
        path: root.to_path_buf(),
        is_dir: true,
        size: total_size,
        file_count: total_files,
        dir_count: total_dirs,
        children,
        hard_link_count: 1,
        is_hard_link_secondary: false,
        hard_link_entries: Vec::new(),
    })
}

fn scan_dir_recursive(
    dir: &Path,
    name: String,
    depth: usize,
    cancel: &AtomicBool,
    progress_files: &AtomicU64,
    progress_bytes: &AtomicU64,
    lang: Lang,
) -> Option<DiskNode> {
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    if depth > 32 {
        // The subtree is deliberately omitted to bound recursion, but surface it
        // through the same incomplete-scan warning as unreadable directories.
        SKIPPED_DIR_COUNT.fetch_add(1, Ordering::Relaxed);
        return None;
    }

    let entries: Vec<std::fs::DirEntry> = match std::fs::read_dir(dir) {
        Ok(rd) => rd.flatten().collect(),
        Err(_) => {
            SKIPPED_DIR_COUNT.fetch_add(1, Ordering::Relaxed);
            Vec::new()
        }
    };

    // Parallelize within each directory so deep subtrees (Windows, Users) are not
    // traversed serially on a single thread.
    let children: Vec<DiskNode> = entries
        .par_iter()
        .filter_map(|entry| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let ft = entry.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            let path = entry.path();
            let child_name = entry.file_name().to_string_lossy().to_string();

            if ft.is_file() {
                let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
                progress_files.fetch_add(1, Ordering::Relaxed);
                progress_bytes.fetch_add(size, Ordering::Relaxed);
                Some(DiskNode {
                    name: child_name,
                    path,
                    is_dir: false,
                    size,
                    file_count: 1,
                    dir_count: 0,
                    children: Vec::new(),
                    hard_link_count: 1,
                    is_hard_link_secondary: false,
                    hard_link_entries: Vec::new(),
                })
            } else if ft.is_dir() && !is_reparse_point(&path) {
                scan_dir_recursive(
                    &path,
                    child_name,
                    depth + 1,
                    cancel,
                    progress_files,
                    progress_bytes,
                    lang,
                )
            } else {
                None
            }
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return None;
    }

    let mut dirs = Vec::new();
    let mut files = Vec::new();
    let mut total_size = 0u64;
    let mut total_files = 0u64;
    let mut total_dirs = 0u64;

    for child in children {
        total_size = total_size.saturating_add(child.size);
        total_files = total_files.saturating_add(child.file_count);
        if child.is_dir {
            total_dirs = total_dirs.saturating_add(1 + child.dir_count);
            dirs.push(child);
        } else {
            files.push(child);
        }
    }

    let merged = merge_and_sort_children(dirs, files, dir, lang);
    Some(DiskNode {
        name,
        path: dir.to_path_buf(),
        is_dir: true,
        size: total_size,
        file_count: total_files,
        dir_count: total_dirs,
        children: merged,
        hard_link_count: 1,
        is_hard_link_secondary: false,
        hard_link_entries: Vec::new(),
    })
}

fn merge_and_sort_children(
    mut dirs: Vec<DiskNode>,
    mut files: Vec<DiskNode>,
    parent_dir: &Path,
    lang: Lang,
) -> Vec<DiskNode> {
    files.sort_by(|a, b| b.size.cmp(&a.size));
    if files.len() > MAX_LOOSE_FILES_PER_DIR {
        let rest = files.split_off(MAX_LOOSE_FILES_PER_DIR);
        let rest_count = rest.len() as u64;
        let rest_size: u64 = rest.iter().map(|f| f.size).sum();
        let label = if lang == Lang::ZhCn {
            format!("其他 {} 个较小文件", rest_count)
        } else {
            format!("{} smaller files", rest_count)
        };
        files.push(DiskNode {
            name: label,
            path: parent_dir.to_path_buf(),
            is_dir: false,
            size: rest_size,
            file_count: rest_count,
            dir_count: 0,
            children: Vec::new(),
            hard_link_count: 1,
            is_hard_link_secondary: false,
            hard_link_entries: Vec::new(),
        });
    }
    dirs.extend(files);
    dirs.sort_by(|a, b| b.size.cmp(&a.size));
    dirs
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Lang;
    use std::sync::Mutex;

    /// `analyze_disk` resets the global `SKIPPED_DIR_COUNT` on entry, so tests
    /// that call it must not run in parallel or one test's reset can clobber
    /// the counter another test is about to read. This lock serializes them.
    static ANALYZE_DISK_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn lock_analyze_disk_tests() -> std::sync::MutexGuard<'static, ()> {
        ANALYZE_DISK_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    #[test]
    fn depth_limit_is_counted_as_skipped_directory() {
        let _guard = lock_analyze_disk_tests();
        let root =
            std::env::temp_dir().join(format!("wcleaner_disk_depth_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mut deepest = root.clone();
        for _ in 0..33 {
            deepest.push("nested");
        }
        std::fs::create_dir_all(&deepest).unwrap();

        let cancel = AtomicBool::new(false);
        let files = AtomicU64::new(0);
        let bytes = AtomicU64::new(0);
        let _ = analyze_disk(&root, &cancel, &files, &bytes, Lang::EnUs).expect("tree");
        assert!(take_skipped_dir_count() > 0);

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn analyzes_nested_directory_tree_sorted_by_size() {
        let _guard = lock_analyze_disk_tests();
        let root = std::env::temp_dir().join(format!("wcleaner_disk_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let small_dir = root.join("small");
        let big_dir = root.join("big");
        let nested_dir = big_dir.join("deep");
        std::fs::create_dir_all(&small_dir).unwrap();
        std::fs::create_dir_all(&nested_dir).unwrap();

        std::fs::write(small_dir.join("a.bin"), vec![1u8; 100]).unwrap();
        std::fs::write(big_dir.join("b.bin"), vec![2u8; 500]).unwrap();
        std::fs::write(nested_dir.join("c.bin"), vec![3u8; 2000]).unwrap();

        let cancel = AtomicBool::new(false);
        let pf = AtomicU64::new(0);
        let pb = AtomicU64::new(0);
        let tree = analyze_disk(&root, &cancel, &pf, &pb, Lang::ZhCn).expect("tree");

        assert_eq!(tree.size, 2600);
        assert_eq!(tree.file_count, 3);
        assert_eq!(tree.children[0].name, "big");
        assert_eq!(tree.children[0].size, 2500);
        assert_eq!(tree.children[1].name, "small");
        assert_eq!(tree.children[1].size, 100);

        // Drill down into "big" -> "deep"
        let big = tree.resolve_by_indices(&[0]);
        assert!(big.has_subdirs());
        assert_eq!(big.children[0].name, "deep");
        assert_eq!(big.children[0].size, 2000);

        let deep = tree.resolve_by_indices(&[0, 0]);
        assert!(!deep.has_subdirs());
        assert_eq!(deep.children[0].name, "c.bin");

        let _ = std::fs::remove_dir_all(&root);
    }
}
