//! Safe empty-directory scanner and cleaner.
//! Uses bottom-up detection so nested chains of empty folders are caught cleanly,
//! while skipping system/protected directories, symlinks, and VCS folders.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const SKIP_DIRS: &[&str] = &[
    "$recycle.bin",
    "system volume information",
    "windows",
    "program files",
    "program files (x86)",
    "programdata",
    "recovery",
    "boot",
    "efi",
    ".git",
    ".hg",
    ".svn",
    "node_modules",
];

fn is_protected_dir(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return true; // drive root
    };
    let lower = name.to_ascii_lowercase();
    SKIP_DIRS.contains(&lower.as_str())
}

fn is_reparse(meta: &std::fs::Metadata) -> bool {
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Scans `root` for empty directories (including directories that only contain
/// other empty directories). Returns paths deepest-first so deleting in order
/// removes nested empty chains cleanly.
pub fn scan_empty_folders(root: &Path, cancel: &AtomicBool, max_results: usize) -> Vec<PathBuf> {
    if !root.is_dir() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let cap = max_results.max(1);
    visit(root, true, 0, cancel, &mut out, cap);
    out
}

/// Returns `true` if `dir` is effectively empty (zero files and all child dirs
/// are themselves empty).
fn visit(
    dir: &Path,
    is_root: bool,
    depth: usize,
    cancel: &AtomicBool,
    out: &mut Vec<PathBuf>,
    cap: usize,
) -> bool {
    const MAX_DEPTH: usize = 64;
    if depth > MAX_DEPTH || cancel.load(Ordering::Relaxed) || out.len() >= cap {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    let mut has_any_non_empty = false;
    let mut child_count = 0usize;
    for entry in rd.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        child_count += 1;
        let path = entry.path();
        let Ok(meta) = std::fs::symlink_metadata(&path) else {
            has_any_non_empty = true;
            continue;
        };
        if is_reparse(&meta) {
            has_any_non_empty = true;
            continue;
        }
        if meta.is_dir() {
            if is_protected_dir(&path)
                || crate::scanner::is_system_critical_path(&path)
                || !visit(&path, false, depth + 1, cancel, out, cap)
            {
                has_any_non_empty = true;
            }
        } else {
            has_any_non_empty = true;
        }
    }

    let is_empty = !is_root && !has_any_non_empty;
    if is_empty && out.len() < cap {
        out.push(dir.to_path_buf());
    }
    // Note: even a 0-child non-root dir is empty.
    !has_any_non_empty && (child_count == 0 || !is_root)
}

/// Removes the given empty directories (non-recursive `remove_dir` for safety:
/// if a folder gained a file after scanning, it will safely fail instead of
/// deleting data). Returns `(cleaned, failed)`.
pub fn remove_empty_folders(paths: &[PathBuf]) -> (usize, usize) {
    // Sort deepest-first so nested children are removed before parents.
    let mut ordered = paths.to_vec();
    ordered.sort_by_key(|a| std::cmp::Reverse(a.components().count()));

    let mut cleaned = 0usize;
    let mut failed = 0usize;
    for p in ordered {
        if is_protected_dir(&p) || crate::scanner::is_system_critical_path(&p) {
            failed += 1;
            continue;
        }
        // Never remove NTFS junctions or symlinks via `remove_dir`.
        if let Ok(meta) = std::fs::symlink_metadata(&p) {
            if is_reparse(&meta) {
                failed += 1;
                continue;
            }
        }
        let target = crate::extended_path(&p);
        match std::fs::remove_dir(&target) {
            Ok(()) => cleaned += 1,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => cleaned += 1,
            Err(_) => failed += 1,
        }
    }
    (cleaned, failed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_and_removes_nested_empty_dirs_safely() {
        let base = std::env::temp_dir().join("wcleaner_test_empty_folders");
        let _ = std::fs::remove_dir_all(&base);
        let nested = base.join("a").join("b");
        let non_empty = base.join("keep");
        std::fs::create_dir_all(&nested).unwrap();
        std::fs::create_dir_all(&non_empty).unwrap();
        std::fs::write(non_empty.join("file.txt"), b"hello").unwrap();

        let cancel = AtomicBool::new(false);
        let empties = scan_empty_folders(&base, &cancel, 100);
        assert!(empties.contains(&nested));
        assert!(empties.contains(&base.join("a")));
        assert!(!empties.contains(&non_empty));

        let (cleaned, failed) = remove_empty_folders(&empties);
        assert_eq!(cleaned, 2);
        assert_eq!(failed, 0);
        assert!(non_empty.join("file.txt").exists());

        let _ = std::fs::remove_dir_all(&base);
    }
}
