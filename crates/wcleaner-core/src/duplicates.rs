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
        for candidate in [
            dirs::download_dir(),
            dirs::desktop_dir(),
            dirs::document_dir(),
            dirs::picture_dir(),
            dirs::video_dir(),
        ]
        .into_iter()
        .flatten()
        {
            if candidate.is_dir() && !roots.contains(&candidate) {
                roots.push(candidate);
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
    /// True only when the group was formed by SHA-256 content verification (files
    /// are byte-identical). False for size-only groups, whose contents may differ.
    pub content_verified: bool,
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

    // Group strictly by identical file size (and SHA-256 hex hash when enabled),
    // never by filename similarity alone.
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, f) in all_files.iter().enumerate() {
        by_size.entry(f.size).or_default().push(idx);
    }

    let candidates: Vec<(u64, Vec<usize>)> = by_size
        .into_iter()
        .filter(|(_, idxs)| idxs.len() >= 2)
        .collect();

    let classify_group = |list: &[DuplicateFileItem], verified_hash: bool| -> DuplicateReason {
        let first_name = list[0].file_name.to_lowercase();
        let all_same_name = list
            .iter()
            .all(|f| f.file_name.to_lowercase() == first_name);
        if all_same_name && options.match_same_name && !verified_hash {
            return DuplicateReason::SameName;
        }
        let (first_base, _) = normalize_numbered_filename(&list[0].file_name);
        let all_same_base = list
            .iter()
            .all(|f| normalize_numbered_filename(&f.file_name).0 == first_base);
        let any_numbered = list.iter().any(|f| f.is_numbered_copy);
        if all_same_base && any_numbered && options.match_numbered_copies && !verified_hash {
            return DuplicateReason::NumberedCopy;
        }
        if verified_hash {
            DuplicateReason::SameContent
        } else {
            DuplicateReason::SameSize
        }
    };

    if options.verify_content_hash {
        let hashed_groups: Vec<DuplicateGroup> = candidates
            .par_iter()
            .flat_map(|(size, idxs)| {
                if cancel.load(Ordering::Relaxed) {
                    return Vec::new();
                }
                let mut by_hash: HashMap<(String, String), Vec<DuplicateFileItem>> = HashMap::new();
                for &i in idxs {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if let Ok(h) = hash_file(&all_files[i].path, cancel) {
                        let (base_name, _) = normalize_numbered_filename(&all_files[i].file_name);
                        by_hash
                            .entry((h, base_name))
                            .or_default()
                            .push(all_files[i].clone());
                    }
                }
                by_hash
                    .into_iter()
                    .filter(|(_, list)| list.len() >= 2)
                    .map(|((hash, base), mut list)| {
                        sort_group_files(&mut list);
                        let reason = classify_group(&list, true);
                        let reclaimable = size.saturating_mul((list.len() - 1) as u64);
                        let label = list[0].file_name.clone();
                        DuplicateGroup {
                            id: format!("content:{}:{}", &hash[..12.min(hash.len())], base),
                            reason,
                            label,
                            files: list,
                            reclaimable_bytes: reclaimable,
                            content_verified: true,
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
    } else if options.match_same_size || options.match_same_name || options.match_numbered_copies {
        for (size, idxs) in candidates {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let mut list: Vec<DuplicateFileItem> =
                idxs.into_iter().map(|i| all_files[i].clone()).collect();
            sort_group_files(&mut list);
            let reason = classify_group(&list, false);
            let sig = group_signature(&list);
            if seen_group_keys.insert(sig) {
                let reclaimable = size.saturating_mul((list.len() - 1) as u64);
                let label = list[0].file_name.clone();
                groups.push(DuplicateGroup {
                    id: format!("size:{}:{}", size, groups.len()),
                    reason,
                    label,
                    files: list,
                    reclaimable_bytes: reclaimable,
                    content_verified: false,
                });
            }
        }
    }

    groups.sort_by_key(|a| std::cmp::Reverse(a.reclaimable_bytes));
    groups
}

/// Smart selection: in every *content-verified* group whose files share the
/// same normalized name and do NOT all live inside a program/runtime directory,
/// keeps the newest version (`modified_secs` descending, tie-breaking by
/// non-numbered name then shorter path) and selects all others.
pub fn smart_select_duplicates(groups: &[DuplicateGroup]) -> HashSet<PathBuf> {
    let mut selected = HashSet::new();
    for g in groups {
        if !g.content_verified || g.files.len() <= 1 {
            continue;
        }
        // Never auto-select files with different normalized names.
        let (first_base, _) = normalize_numbered_filename(&g.files[0].file_name);
        if !g
            .files
            .iter()
            .all(|f| normalize_numbered_filename(&f.file_name).0 == first_base)
        {
            continue;
        }
        // Never auto-select copies inside the same app/portable folder
        // (detected when a sibling executable/DLL exists alongside them).
        if is_inside_same_app_dir(&g.files) {
            continue;
        }
        let keep_idx = g
            .files
            .iter()
            .enumerate()
            .min_by(|(_, a), (_, b)| compare_keep_priority(a, b))
            .map(|(i, _)| i)
            .unwrap_or(0);
        for (i, item) in g.files.iter().enumerate() {
            if i != keep_idx {
                selected.insert(item.path.clone());
            }
        }
    }
    selected
}

fn compare_keep_priority(a: &DuplicateFileItem, b: &DuplicateFileItem) -> std::cmp::Ordering {
    // Always keep the latest modification timestamp first, then prefer
    // non-numbered original name, then shorter path, then lexicographical order.
    b.modified_secs
        .cmp(&a.modified_secs)
        .then_with(|| a.is_numbered_copy.cmp(&b.is_numbered_copy))
        .then_with(|| {
            a.path
                .to_string_lossy()
                .len()
                .cmp(&b.path.to_string_lossy().len())
        })
        .then_with(|| a.path.cmp(&b.path))
}

fn is_runtime_library_file(file_name: &str) -> bool {
    let ext = Path::new(file_name)
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "dll"
            | "sys"
            | "ocx"
            | "drv"
            | "so"
            | "dylib"
            | "pyd"
            | "node"
            | "mui"
            | "cat"
            | "nls"
            | "manifest"
            | "pak"
            | "asar"
            | "ldb"
            | "sst"
            | "wal"
            | "shm"
            | "journal"
    )
}

fn is_excluded_dir_name(lower: &str) -> bool {
    matches!(
        lower,
        "$recycle.bin"
            | "system volume information"
            | ".git"
            | "windows"
            | "program files"
            | "program files (x86)"
            | "programdata"
            | "appdata"
            | "node_modules"
            | ".venv"
            | "venv"
            | "site-packages"
            | "winsxs"
            | "system32"
            | "syswow64"
            | "runtimes"
            | "__pycache__"
            | ".cargo"
            | ".rustup"
            | ".gradle"
            | ".m2"
            | ".nuget"
            // Browser / Electron / WebView2 / GPU caches & profiles
            | "cache"
            | "caches"
            | ".cache"
            | "cache_data"
            | "code cache"
            | "gpucache"
            | "grshadercache"
            | "shadercache"
            | "dawnwebgpucache"
            | "dawngraphitecache"
            | "dawncache"
            | "dawn_cache"
            | "d3dscache"
            | "dxccache"
            | "glcache"
            | "computecache"
            | "scriptcache"
            | "fontcache"
            | "indexeddb"
            | "local storage"
            | "session storage"
            | "service worker"
            | "webstorage"
            | "blob_storage"
            | "shared dictionary"
            | "crashpad"
            | "crashdumps"
            | "ebwebview"
            | "webview2"
            | "cacheddata"
            | "cachedextensions"
            | "extensions_crx_cache"
            | "component_crx_cache"
            // Framework / compiler build caches
            | "target"
            | ".next"
            | ".nuxt"
            | ".svelte-kit"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".turbo"
            | ".parcel-cache"
    )
}

/// Detects Chromium/Electron block-file disk cache folders regardless of folder name
/// (they contain `index` alongside `data_0` / `data_1`).
fn is_chromium_block_cache_dir(dir: &Path) -> bool {
    dir.join("index").is_file() && (dir.join("data_0").is_file() || dir.join("data_1").is_file())
}

/// Detects Chromium/Electron user-data roots (`Local State` + `Default`).
fn is_browser_profile_root(dir: &Path) -> bool {
    dir.join("Local State").is_file() && dir.join("Default").is_dir()
}

fn is_user_top_folder(dir: &Path) -> bool {
    for candidate in [
        dirs::download_dir(),
        dirs::desktop_dir(),
        dirs::document_dir(),
        dirs::picture_dir(),
        dirs::video_dir(),
        dirs::audio_dir(),
        dirs::home_dir(),
    ]
    .into_iter()
    .flatten()
    {
        if candidate == dir {
            return true;
        }
    }
    false
}

/// Returns true if a file appears to live inside a software/program directory
/// (up to 3 ancestor levels below drive/user root folders contain a `.dll`/`.sys`/`.pak`,
/// `app.asar`, `Local State`, or `unins*.exe`). Never inspects drive roots (`C:\`, `D:\`)
/// or user top folders (`Downloads`, `Documents`, etc.).
fn is_inside_program_dir(path: &Path) -> bool {
    let mut cur = path.parent();
    for _ in 0..3 {
        let Some(dir) = cur else {
            break;
        };
        if dir.parent().is_none() || is_user_top_folder(dir) {
            break;
        }
        if dir.join("Local State").is_file() || dir.join("resources").join("app.asar").is_file() {
            return true;
        }
        if let Ok(rd) = std::fs::read_dir(dir) {
            let mut has_dll_or_sys = false;
            let mut has_exe = false;
            for e in rd.flatten().take(120) {
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name.starts_with("unins") && name.ends_with(".exe") {
                    return true;
                }
                if name.ends_with(".dll") || name.ends_with(".sys") || name.ends_with(".pak") {
                    has_dll_or_sys = true;
                } else if name.ends_with(".exe") {
                    has_exe = true;
                }
                if has_dll_or_sys && has_exe {
                    return true;
                }
            }
            if has_dll_or_sys {
                return true;
            }
        }
        cur = dir.parent();
    }
    false
}

fn is_inside_same_app_dir(files: &[DuplicateFileItem]) -> bool {
    if files.iter().any(|f| is_inside_program_dir(&f.path)) {
        return true;
    }
    let parents: HashSet<&Path> = files.iter().filter_map(|f| f.path.parent()).collect();
    if parents.len() != 1 {
        return false;
    }
    let Some(dir) = parents.into_iter().next() else {
        return false;
    };
    if is_user_top_folder(dir) {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(dir) else {
        return false;
    };
    rd.flatten().any(|e| {
        e.path()
            .extension()
            .and_then(|s| s.to_str())
            .is_some_and(|ext| matches!(ext.to_ascii_lowercase().as_str(), "exe" | "dll" | "sys"))
    })
}

/// Deletes files or directories either to the OS Recycle Bin or permanently.
pub fn delete_paths(paths: &[PathBuf], mode: DeleteMode) -> DeleteSummary {
    let mut summary = DeleteSummary::default();

    for p in paths {
        if !p.exists() {
            continue;
        }
        if crate::scanner::is_system_critical_path(p) || is_reparse_point(p) {
            summary.failed_count += 1;
            summary.failed_paths.push(p.to_string_lossy().to_string());
            continue;
        }
        let size = path_size(p);
        let ext = crate::extended_path(p);
        let res = match mode {
            DeleteMode::RecycleBin => trash::delete(p).map_err(|e| e.to_string()),
            DeleteMode::Permanent => {
                if ext.is_dir() {
                    std::fs::remove_dir_all(&ext).map_err(|e| e.to_string())
                } else {
                    match std::fs::remove_file(&ext) {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
                            if let Ok(meta) = std::fs::symlink_metadata(&ext) {
                                let mut perms = meta.permissions();
                                if perms.readonly() {
                                    #[allow(clippy::permissions_set_readonly_false)]
                                    perms.set_readonly(false);
                                    let _ = std::fs::set_permissions(&ext, perms);
                                }
                            }
                            std::fs::remove_file(&ext).map_err(|e2| e2.to_string())
                        }
                        Err(e) => Err(e.to_string()),
                    }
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
    // 64 levels: deeper than any real directory tree, so the reported size
    // is not silently undercounted; the deletion itself is uncapped.
    path_size_cancellable(path, &never, 64).0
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

/// Returns (measured bytes, number of directories whose contents were NOT
/// measured because the depth cap was reached), so an undercount is never silent.
pub fn path_size_cancellable(path: &Path, cancel: &AtomicBool, max_depth: usize) -> (u64, usize) {
    if cancel.load(Ordering::Relaxed) || is_reparse_point(path) {
        return (0, 0);
    }
    if path.is_file() {
        return (path.metadata().map(|m| m.len()).unwrap_or(0), 0);
    }
    if path.is_dir() {
        if max_depth == 0 {
            let truncated = match std::fs::read_dir(path) {
                Ok(mut rd) => usize::from(rd.next().is_some()),
                Err(_) => 0,
            };
            return (0, truncated);
        }
        let mut total = 0u64;
        let mut truncated_dirs = 0usize;
        if let Ok(rd) = std::fs::read_dir(path) {
            for entry in rd.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    return (total, truncated_dirs);
                }
                let p = entry.path();
                if let Ok(ft) = entry.file_type() {
                    if ft.is_file() {
                        total =
                            total.saturating_add(entry.metadata().map(|m| m.len()).unwrap_or(0));
                    } else if ft.is_dir() && !ft.is_symlink() && !is_reparse_point(&p) {
                        let (sub, skipped) = path_size_cancellable(&p, cancel, max_depth - 1);
                        total = total.saturating_add(sub);
                        truncated_dirs += skipped;
                    }
                }
            }
        }
        return (total, truncated_dirs);
    }
    (0, 0)
}

fn collect_files(
    dir: &Path,
    min_size: u64,
    cancel: &AtomicBool,
    visited_dirs: &mut HashSet<String>,
    out: &mut Vec<DuplicateFileItem>,
) {
    collect_files_depth(dir, min_size, 0, cancel, visited_dirs, out);
}

fn collect_files_depth(
    dir: &Path,
    min_size: u64,
    depth: usize,
    cancel: &AtomicBool,
    visited_dirs: &mut HashSet<String>,
    out: &mut Vec<DuplicateFileItem>,
) {
    const MAX_SCAN_DEPTH: usize = 48;
    if depth > MAX_SCAN_DEPTH || cancel.load(Ordering::Relaxed) || is_reparse_point(dir) {
        return;
    }
    let dir_key = dir.to_string_lossy().to_ascii_lowercase();
    if !visited_dirs.insert(dir_key) {
        return;
    }

    // Skip system, runtime, dependency, browser profile/cache, and build metadata folders
    if let Some(name) = dir.file_name().and_then(|s| s.to_str()) {
        let lower = name.to_ascii_lowercase();
        if is_excluded_dir_name(&lower) {
            return;
        }
    }
    if is_chromium_block_cache_dir(dir) || is_browser_profile_root(dir) {
        return;
    }
    // Also skip self-contained app/portable install folders nested inside user directories
    // (never skip drive roots or top-level user folders like Downloads/Documents).
    if dir.parent().is_some()
        && !is_user_top_folder(dir)
        && dir.join("resources").join("app.asar").is_file()
    {
        return;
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
        if ft.is_dir() && !ft.is_symlink() && !is_reparse_point(&path) {
            collect_files_depth(&path, min_size, depth + 1, cancel, visited_dirs, out);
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
            if is_runtime_library_file(&file_name) {
                continue;
            }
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

fn hash_file(path: &Path, cancel: &AtomicBool) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 65536];
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::Interrupted,
                "cancelled",
            ));
        }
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
    list.sort_by(compare_keep_priority);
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

    #[test]
    fn different_size_similar_names_are_not_duplicates() {
        let dir = std::env::temp_dir().join(format!("wcleaner_dup_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Different sizes, numbered names -> MUST NOT match
        std::fs::write(dir.join("8月巡查-1.jpg"), vec![1u8; 2048]).unwrap();
        std::fs::write(dir.join("8月巡查-2.jpg"), vec![2u8; 4096]).unwrap();

        // Same size & same content, numbered copy -> MUST match as NumberedCopy
        std::fs::write(dir.join("report.pdf"), vec![9u8; 3000]).unwrap();
        std::fs::write(dir.join("report (1).pdf"), vec![9u8; 3000]).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let groups = scan_duplicates(&opts, &cancel);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].reason, DuplicateReason::SameContent);
        assert_eq!(groups[0].files.len(), 2);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn size_only_groups_are_not_auto_selected() {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_dup_sizeonly_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Same size, DIFFERENT content -> grouped by size, but NOT content-verified.
        std::fs::write(dir.join("a.txt"), vec![1u8; 2048]).unwrap();
        std::fs::write(dir.join("b.txt"), vec![2u8; 2048]).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            verify_content_hash: false,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let groups = scan_duplicates(&opts, &cancel);
        assert_eq!(groups.len(), 1);
        assert!(!groups[0].content_verified);
        assert_eq!(groups[0].reason, DuplicateReason::SameSize);

        let selected = smart_select_duplicates(&groups);
        assert!(selected.is_empty(), "size-only mode must not auto-select");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hash_verified_groups_auto_select_copies() {
        let dir = std::env::temp_dir().join(format!("wcleaner_dup_hashok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Same size, SAME content, numbered copy -> verified duplicate.
        std::fs::write(dir.join("report.pdf"), vec![9u8; 3000]).unwrap();
        std::fs::write(dir.join("report (1).pdf"), vec![9u8; 3000]).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            verify_content_hash: true,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let groups = scan_duplicates(&opts, &cancel);
        assert_eq!(groups.len(), 1);
        assert!(groups[0].content_verified);

        let selected = smart_select_duplicates(&groups);
        assert_eq!(selected.len(), 1, "verified copy should be auto-selected");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn smart_select_keeps_newest_modified_time() {
        let older = DuplicateFileItem {
            path: PathBuf::from(r"C:\tmp\report.pdf"),
            file_name: "report.pdf".into(),
            size: 1024,
            modified_secs: 1_700_000_000,
            is_numbered_copy: false,
        };
        let newer = DuplicateFileItem {
            path: PathBuf::from(r"C:\tmp\report (1).pdf"),
            file_name: "report (1).pdf".into(),
            size: 1024,
            modified_secs: 1_700_010_000,
            is_numbered_copy: true,
        };
        let group = DuplicateGroup {
            id: "g1".into(),
            label: "report.pdf".into(),
            reason: DuplicateReason::SameContent,
            reclaimable_bytes: 1024,
            content_verified: true,
            files: vec![older.clone(), newer.clone()],
        };
        let selected = smart_select_duplicates(&[group]);
        assert!(selected.contains(&older.path), "older file should be selected for removal");
        assert!(!selected.contains(&newer.path), "newest file must be kept");
    }

    #[test]
    fn browser_caches_and_chromium_profiles_are_excluded() {
        let dir = std::env::temp_dir().join(format!("wcleaner_dup_bcache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);

        let gpu_a = dir.join("TestBrowser").join("Default").join("GPUCache");
        let gpu_b = dir.join("ChromeTest").join("Default").join("DawnWebGPUCache");
        let custom_cache = dir.join("MyApp").join("CustomBlockCache");
        let profile_root = dir.join("EmbeddedProfile");
        let prof_sub = profile_root.join("Default");
        std::fs::create_dir_all(&gpu_a).unwrap();
        std::fs::create_dir_all(&gpu_b).unwrap();
        std::fs::create_dir_all(&custom_cache).unwrap();
        std::fs::create_dir_all(&prof_sub).unwrap();

        let blob = vec![0u8; 4096];
        std::fs::write(gpu_a.join("data_1"), &blob).unwrap();
        std::fs::write(gpu_b.join("data_1"), &blob).unwrap();
        std::fs::write(custom_cache.join("index"), &blob).unwrap();
        std::fs::write(custom_cache.join("data_1"), &blob).unwrap();
        std::fs::write(profile_root.join("Local State"), b"{}").unwrap();
        std::fs::write(prof_sub.join("data_1"), &blob).unwrap();

        // Also place a real user duplicate right under root to make sure it IS still detected.
        let docs_a = dir.join("FolderA");
        let docs_b = dir.join("FolderB");
        std::fs::create_dir_all(&docs_a).unwrap();
        std::fs::create_dir_all(&docs_b).unwrap();
        std::fs::write(docs_a.join("photo.jpg"), &blob).unwrap();
        std::fs::write(docs_b.join("photo.jpg"), &blob).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            verify_content_hash: true,
            ..Default::default()
        };
        let cancel = AtomicBool::new(false);
        let groups = scan_duplicates(&opts, &cancel);
        assert_eq!(groups.len(), 1, "only real user duplicate should be reported");
        assert_eq!(groups[0].label, "photo.jpg");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn same_name_hash_verified_group_is_classified_as_identical_content() {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_dup_same_name_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let a = dir.join("Program A");
        let b = dir.join("Program B");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        std::fs::write(a.join("data.bin"), b"same bytes").unwrap();
        std::fs::write(b.join("data.bin"), b"same bytes").unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            ..Default::default()
        };
        let groups = scan_duplicates(&opts, &AtomicBool::new(false));
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].reason, DuplicateReason::SameContent);
        assert!(groups[0].content_verified);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn different_names_same_content_are_not_grouped_as_duplicates() {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_dup_diffname_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        std::fs::write(dir.join("alpha.dat"), vec![7u8; 4096]).unwrap();
        std::fs::write(dir.join("beta_runtime_v2.dat"), vec![7u8; 4096]).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            verify_content_hash: true,
            ..Default::default()
        };
        let groups = scan_duplicates(&opts, &AtomicBool::new(false));
        assert!(
            groups.is_empty(),
            "files with different names must not be grouped as duplicates"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn runtime_dll_files_and_app_dirs_are_skipped() {
        let dir = std::env::temp_dir().join(format!("wcleaner_dup_dll_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app_a = dir.join("app_a");
        let app_b = dir.join("app_b");
        let nm = dir.join("node_modules").join("pkg");
        std::fs::create_dir_all(&app_a).unwrap();
        std::fs::create_dir_all(&app_b).unwrap();
        std::fs::create_dir_all(&nm).unwrap();

        std::fs::write(app_a.join("mscordaccore.dll"), vec![5u8; 4096]).unwrap();
        std::fs::write(app_b.join("mscordaccore.dll"), vec![5u8; 4096]).unwrap();
        std::fs::write(nm.join("index.js"), vec![5u8; 4096]).unwrap();
        std::fs::write(dir.join("index.js"), vec![5u8; 4096]).unwrap();

        let opts = DuplicateScanOptions {
            roots: vec![dir.clone()],
            min_size_bytes: 1,
            verify_content_hash: true,
            ..Default::default()
        };
        let groups = scan_duplicates(&opts, &AtomicBool::new(false));
        assert!(
            groups.is_empty(),
            "runtime DLLs and node_modules must never be flagged as duplicates"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
