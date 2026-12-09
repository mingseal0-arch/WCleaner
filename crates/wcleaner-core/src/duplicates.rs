use crate::i18n::Lang;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::UNIX_EPOCH;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeleteMode {
    RecycleBin,
    Permanent,
}

impl Default for DeleteMode {
    fn default() -> Self {
        Self::RecycleBin
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DuplicateReason {
    SameContent,
    SameSize,
    SameName,
    NumberedCopy,
}

impl DuplicateReason {
    pub fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::ZhCn, Self::SameContent) => "同大小 · 内容完全相同",
            (Lang::ZhCn, Self::SameSize) => "同大小文件",
            (Lang::ZhCn, Self::SameName) => "同名文件",
            (Lang::ZhCn, Self::NumberedCopy) => "多序号副本",
            (Lang::EnUs, Self::SameContent) => "Same size & identical content",
            (Lang::EnUs, Self::SameSize) => "Same size",
            (Lang::EnUs, Self::SameName) => "Same filename",
            (Lang::EnUs, Self::NumberedCopy) => "Numbered copies",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateScanOptions {
    pub roots: Vec<PathBuf>,
    pub min_size_bytes: u64,
    pub match_same_size: bool,
    pub verify_content_hash: bool,
    pub match_same_name: bool,
    pub match_numbered_copies: bool,
}

impl Default for DuplicateScanOptions {
    fn default() -> Self {
        let mut roots = Vec::new();
        if let Some(dl) = dirs::download_dir() {
            if dl.is_dir() {
                roots.push(dl);
            }
        }
        Self {
            roots,
            min_size_bytes: 1024, // 1 KB default to skip empty/tiny files
            match_same_size: true,
            verify_content_hash: true,
            match_same_name: true,
            match_numbered_copies: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateFileItem {
    pub path: PathBuf,
    pub file_name: String,
    pub size: u64,
    pub modified_secs: u64,
    pub is_numbered_copy: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: String,
    pub reason: DuplicateReason,
    pub label: String,
    pub files: Vec<DuplicateFileItem>,
    pub reclaimable_bytes: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DeleteSummary {
    pub deleted_count: usize,
    pub freed_bytes: u64,
    pub failed_count: usize,
    pub failed_paths: Vec<String>,
}

/// Scans the given roots for duplicate files across same-size/content, same-name, and numbered copies.
pub fn scan_duplicates(options: &DuplicateScanOptions, cancel: &AtomicBool) -> Vec<DuplicateGroup> {
    let mut all_files = Vec::new();
    let mut visited_dirs: HashSet<String> = HashSet::new();

    for root in &options.roots {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        if root.is_dir() {
            collect_files(
                root,
                options.min_size_bytes,
                cancel,
                &mut visited_dirs,
                &mut all_files,
            );
        }
    }

    if cancel.load(Ordering::Relaxed) || all_files.is_empty() {
        return Vec::new();
    }

    let mut groups: Vec<DuplicateGroup> = Vec::new();
    let mut seen_group_keys: HashSet<String> = HashSet::new();

    // 1. Same size (optionally verified with fast partial + full SHA-256 hash)
    if options.match_same_size {
        let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
        for (idx, f) in all_files.iter().enumerate() {
            by_size.entry(f.size).or_default().push(idx);
        }

        let candidates: Vec<(u64, Vec<usize>)> = by_size
            .into_iter()
            .filter(|(_, idxs)| idxs.len() >= 2)
            .collect();

        if options.verify_content_hash {
            let hashed_groups: Vec<DuplicateGroup> = candidates
                .par_iter()
                .flat_map(|(size, idxs)| {
                    if cancel.load(Ordering::Relaxed) {
                        return Vec::new();
                    }
                    let mut by_hash: HashMap<String, Vec<DuplicateFileItem>> = HashMap::new();
                    for &i in idxs {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        if let Ok(h) = hash_file(&all_files[i].path) {
                            by_hash.entry(h).or_default().push(all_files[i].clone());
                        }
                    }
                    by_hash
                        .into_iter()
                        .filter(|(_, list)| list.len() >= 2)
                        .map(|(hash, mut list)| {
                            sort_group_files(&mut list);
                            let reclaimable = size.saturating_mul((list.len() - 1) as u64);
                            let label = list[0].file_name.clone();
                            DuplicateGroup {
                                id: format!("content:{}", &hash[..12.min(hash.len())]),
                                reason: DuplicateReason::SameContent,
                                label,
                                files: list,
                                reclaimable_bytes: reclaimable,
                            }
                        })
                        .collect::<Vec<_>>()
                })
                .collect();

            for g in hashed_groups {
                if seen_group_keys.insert(group_signature(&g.files)) {
                    groups.push(g);
                }
            }
        } else {
            for (size, idxs) in candidates {
                let mut list: Vec<DuplicateFileItem> =
                    idxs.into_iter().map(|i| all_files[i].clone()).collect();
                sort_group_files(&mut list);
                let sig = group_signature(&list);
                if seen_group_keys.insert(sig) {
                    let reclaimable = size.saturating_mul((list.len() - 1) as u64);
                    let label = list[0].file_name.clone();
                    groups.push(DuplicateGroup {
                        id: format!("size:{}:{}", size, groups.len()),
                        reason: DuplicateReason::SameSize,
                        label,
                        files: list,
                        reclaimable_bytes: reclaimable,
                    });
                }
            }
        }
    }

    // 2. Same filename (case-insensitive)
    if options.match_same_name && !cancel.load(Ordering::Relaxed) {
        let mut by_name: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, f) in all_files.iter().enumerate() {
            by_name
                .entry(f.file_name.to_lowercase())
                .or_default()
                .push(idx);
        }
        for (name_lower, idxs) in by_name {
            if idxs.len() < 2 {
                continue;
            }
            let mut list: Vec<DuplicateFileItem> =
                idxs.into_iter().map(|i| all_files[i].clone()).collect();
            sort_group_files(&mut list);
            let sig = group_signature(&list);
            if seen_group_keys.insert(sig) {
                let reclaimable: u64 = list.iter().skip(1).map(|f| f.size).sum();
                let label = list[0].file_name.clone();
                groups.push(DuplicateGroup {
                    id: format!("name:{}", name_lower),
                    reason: DuplicateReason::SameName,
                    label,
                    files: list,
                    reclaimable_bytes: reclaimable,
                });
            }
        }
    }

    // 3. Numbered copies (e.g. report.pdf + report (1).pdf + report - 副本.pdf + report_2.pdf)
    if options.match_numbered_copies && !cancel.load(Ordering::Relaxed) {
        let mut by_base: HashMap<String, Vec<usize>> = HashMap::new();
        for (idx, f) in all_files.iter().enumerate() {
            let (base_key, _) = normalize_numbered_filename(&f.file_name);
            by_base.entry(base_key).or_default().push(idx);
        }

        for (base_key, idxs) in by_base {
            if idxs.len() < 2 {
                continue;
            }
            // Only treat as a numbered-copy group if at least one file has a copy/index suffix
            let has_numbered = idxs.iter().any(|&i| all_files[i].is_numbered_copy);
            if !has_numbered {
                continue;
            }
            let mut list: Vec<DuplicateFileItem> =
                idxs.into_iter().map(|i| all_files[i].clone()).collect();
            sort_group_files(&mut list);
            let sig = group_signature(&list);
            if seen_group_keys.insert(sig) {
                let reclaimable: u64 = list.iter().skip(1).map(|f| f.size).sum();
                groups.push(DuplicateGroup {
                    id: format!("numbered:{}", base_key),
                    reason: DuplicateReason::NumberedCopy,
                    label: base_key,
                    files: list,
                    reclaimable_bytes: reclaimable,
                });
            }
        }
    }

    groups.sort_by(|a, b| b.reclaimable_bytes.cmp(&a.reclaimable_bytes));
    groups
}

/// Smart selection: in every group, keeps the first item (original / newest) and selects all others.
pub fn smart_select_duplicates(groups: &[DuplicateGroup]) -> HashSet<PathBuf> {
    let mut selected = HashSet::new();
    for g in groups {
        for item in g.files.iter().skip(1) {
            selected.insert(item.path.clone());
        }
    }
    selected
}

/// Deletes files or directories either to the OS Recycle Bin or permanently.
pub fn delete_paths(paths: &[PathBuf], mode: DeleteMode) -> DeleteSummary {
    let mut summary = DeleteSummary::default();

    for p in paths {
        if !p.exists() {
            continue;
        }
        let size = path_size(p);
        let res = match mode {
            DeleteMode::RecycleBin => trash::delete(p).map_err(|e| e.to_string()),
            DeleteMode::Permanent => {
                if p.is_dir() {
                    std::fs::remove_dir_all(p).map_err(|e| e.to_string())
                } else {
                    std::fs::remove_file(p).map_err(|e| e.to_string())
                }
            }
        };

        match res {
            Ok(()) => {
                summary.deleted_count += 1;
                summary.freed_bytes = summary.freed_bytes.saturating_add(size);
            }
            Err(_) => {
                summary.failed_count += 1;
                summary.failed_paths.push(p.to_string_lossy().to_string());
            }
        }
    }

    summary
}

pub fn path_size(path: &Path) -> u64 {
    let never = AtomicBool::new(false);
    path_size_cancellable(path, &never, 16)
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

pub fn path_size_cancellable(path: &Path, cancel: &AtomicBool, max_depth: usize) -> u64 {
    if cancel.load(Ordering::Relaxed) || is_reparse_point(path) {
        return 0;
    }
    if path.is_file() {
        return path.metadata().map(|m| m.len()).unwrap_or(0);
    }
    if path.is_dir() && max_depth > 0 {
        let mut total = 0u64;
        if let Ok(rd) = std::fs::read_dir(path) {
            for entry in rd.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    return total;
                }
                let p = entry.path();
                if let Ok(ft) = entry.file_type() {
                    if ft.is_file() {
                        total = total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
                    } else if ft.is_dir() && !ft.is_symlink() && !is_reparse_point(&p) {
                        total = total.saturating_add(path_size_cancellable(&p, cancel, max_depth - 1));
                    }
                }
            }
        }
        return total;
    }
    0
}

fn collect_files(
    dir: &Path,
    min_size: u64,
    cancel: &AtomicBool,
    visited_dirs: &mut HashSet<String>,
    out: &mut Vec<DuplicateFileItem>,
) {
    if cancel.load(Ordering::Relaxed) {
        return;
    }
    let dir_key = dir.to_string_lossy().to_ascii_lowercase();
    if !visited_dirs.insert(dir_key) {
        return;
    }

    // Skip system/git metadata folders
    if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "$recycle.bin" | "system volume information" | ".git" | "windows"
        ) {
            return;
        }
    }

    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };

    for entry in rd.flatten() {
        if cancel.load(Ordering::Relaxed) {
            return;
        }
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if ft.is_dir() && !ft.is_symlink() {
            collect_files(&path, min_size, cancel, visited_dirs, out);
        } else if ft.is_file() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let size = meta.len();
            if size < min_size {
                continue;
            }
            let modified_secs = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let file_name = entry.file_name().to_string_lossy().to_string();
            let (_, is_numbered) = normalize_numbered_filename(&file_name);

            out.push(DuplicateFileItem {
                path,
                file_name,
                size,
                modified_secs,
                is_numbered_copy: is_numbered,
            });
        }
    }
}

fn hash_file(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(digest.iter().map(|b| format!("{:02x}", b)).collect())
}

fn sort_group_files(list: &mut [DuplicateFileItem]) {
    // Prefer keeping non-numbered original first, then newest modified time, then shorter path
    list.sort_by(|a, b| {
        a.is_numbered_copy
            .cmp(&b.is_numbered_copy)
            .then_with(|| b.modified_secs.cmp(&a.modified_secs))
            .then_with(|| a.path.to_string_lossy().len().cmp(&b.path.to_string_lossy().len()))
    });
}

fn group_signature(files: &[DuplicateFileItem]) -> String {
    let mut paths: Vec<String> = files
        .iter()
        .map(|f| f.path.to_string_lossy().to_ascii_lowercase())
        .collect();
    paths.sort();
    paths.join("|")
}

/// Normalizes filenames that have duplicate/copy numbering suffixes:
/// - `report (1).pdf`, `report(2).pdf`, `report（3）.pdf`
/// - `photo - Copy.jpg`, `photo - Copy (2).jpg`, `photo - 副本.jpg`, `photo - 副本 (2).jpg`
/// - `archive_1.zip`, `archive-2.zip` (only 1-3 digit suffix after `_` or `-` when base is non-empty)
/// Returns `(normalized_key_lowercase, had_copy_suffix)`.
pub fn normalize_numbered_filename(file_name: &str) -> (String, bool) {
    let (stem, ext) = match file_name.rfind('.') {
        Some(idx) if idx > 0 => (&file_name[..idx], &file_name[idx..]),
        _ => (file_name, ""),
    };

    let mut cur = stem.trim().to_string();
    let mut stripped = false;

    loop {
        let before = cur.clone();

        // Strip trailing " (123)" or "(123)" or "（123）"
        if let Some(s) = strip_paren_number(&cur) {
            cur = s.trim_end().to_string();
            stripped = true;
            continue;
        }

        // Strip trailing copy words: " - Copy", " - 副本", " 副本", "_copy", "-copy"
        let lower = cur.to_lowercase();
        for suffix in [
            " - copy",
            " - 副本",
            "-副本",
            "_副本",
            " 副本",
            "_copy",
            "-copy",
            " copy",
        ] {
            if lower.ends_with(suffix) && cur.len() > suffix.len() {
                let new_len = cur.len() - suffix.len();
                if cur.is_char_boundary(new_len) {
                    cur.truncate(new_len);
                    cur = cur.trim_end().to_string();
                    stripped = true;
                    break;
                }
            }
        }
        if cur != before {
            continue;
        }

        // Strip trailing `_1`..`_99` or `-1`..`-99` (short sequence numbers)
        if let Some(s) = strip_delimited_short_number(&cur) {
            cur = s.trim_end().to_string();
            stripped = true;
            continue;
        }

        break;
    }

    let key = format!("{}{}", cur.to_lowercase(), ext.to_lowercase());
    (key, stripped)
}

fn strip_paren_number(s: &str) -> Option<&str> {
    if let Some(inner) = s.strip_suffix(')') {
        if let Some(open) = inner.rfind('(') {
            let digits = inner[open + 1..].trim();
            if !digits.is_empty() && digits.len() <= 4 && digits.chars().all(|c| c.is_ascii_digit())
            {
                let base = inner[..open].trim_end();
                if !base.is_empty() {
                    return Some(base);
                }
            }
        }
    }
    if let Some(inner) = s.strip_suffix('）') {
        if let Some(open) = inner.rfind('（') {
            let digits = inner[open + '（'.len_utf8()..].trim();
            if !digits.is_empty() && digits.len() <= 4 && digits.chars().all(|c| c.is_ascii_digit())
            {
                let base = inner[..open].trim_end();
                if !base.is_empty() {
                    return Some(base);
                }
            }
        }
    }
    None
}

fn strip_delimited_short_number(s: &str) -> Option<&str> {
    let bytes = s.as_bytes();
    let mut end = bytes.len();
    while end > 0 && bytes[end - 1].is_ascii_digit() {
        end -= 1;
    }
    let num_len = bytes.len() - end;
    if num_len == 0 || num_len > 2 || end < 2 {
        return None;
    }
    let sep = bytes[end - 1];
    if sep == b'_' || sep == b'-' {
        let base = &s[..end - 1];
        // Avoid stripping dates like 2026-01
        if base.ends_with(|c: char| c.is_ascii_digit()) {
            return None;
        }
        if !base.is_empty() {
            return Some(base);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_numbered_copies_correctly() {
        assert_eq!(
            normalize_numbered_filename("report (1).pdf"),
            ("report.pdf".into(), true)
        );
        assert_eq!(
            normalize_numbered_filename("报告（2）.docx"),
            ("报告.docx".into(), true)
        );
        assert_eq!(
            normalize_numbered_filename("photo - 副本 (3).jpg"),
            ("photo.jpg".into(), true)
        );
        assert_eq!(
            normalize_numbered_filename("setup - Copy.exe"),
            ("setup.exe".into(), true)
        );
        assert_eq!(
            normalize_numbered_filename("archive_2.zip"),
            ("archive.zip".into(), true)
        );
        assert_eq!(
            normalize_numbered_filename("2026-12-09.log"),
            ("2026-12-09.log".into(), false)
        );
    }
}
