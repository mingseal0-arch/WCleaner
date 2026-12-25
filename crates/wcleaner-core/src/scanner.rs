use crate::models::{
    CleanMode, CleanResult, CleanerEntry, ExcludeKeyEntry, ExcludeType, FoundFile, ScanResult,
};
use crate::path_expander::{wildcard_match, PathExpander};
use crate::registry;
use crate::{app_data_dir, quarantine};
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Protected substrings that are never deleted (e.g. browser extension storage like password managers).
const PROTECTED_PATH_FRAGMENTS: &[&str] = &[
    r"\local extension settings\",
    r"\sync extension settings\",
    r"\managed extension settings\",
    r"\indexeddb\chrome-extension_",
    r"\storage\default\moz-extension+++",
];

/// Subpaths under `%WinDir%` that built-in rules legitimately clean — Windows
/// re-downloads or recreates what these rules remove, so they are safe by design.
const WIN_SAFE_SUBPATHS: &[&str] = &[
    r"\softwaredistribution\download\",
    r"\softwaredistribution\deliveryoptimization\",
    r"\softwaredistribution\datastore\logs\",
    r"\softwaredistribution\reportingevents.log",
    r"\serviceprofiles\networkservice\appdata\local\microsoft\windows\deliveryoptimization\",
    r"\serviceprofiles\networkservice\appdata\local\temp\",
    r"\serviceprofiles\localservice\appdata\local\temp\",
    r"\serviceprofiles\localservice\appdata\local\fontcache\",
    r"\temp\",
    r"\cbstemp\",
    r"\winsxs\temp\",
    r"\logs\",
    r"\panther\",
    r"\debug\",
    r"\prefetch\",
    r"\memory.dmp",
    r"\system32\logfiles\",
    r"\system32\wdi\logfiles\",
    r"\system32\sleepstudy\",
    r"\downloaded program files\",
    r"\minidump\",
    r"\livekernelreports\",
];

/// True for paths the cleaner must never touch: everything under the Windows
/// directory except known-safe cache subpaths, plus WCleaner's own settings,
/// migration records and quarantine directories.
///
/// Design reference: ShiftSpace (MIT) L0–L3 admission policy
/// (https://github.com/zhao-wuyan/ShiftSpaceTool).
pub fn is_system_critical_path(path: &Path) -> bool {
    #[cfg(windows)]
    {
        let lower = path.to_string_lossy().replace('/', "\\").to_lowercase();
        let windir = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let win = windir.to_lowercase().trim_end_matches('\\').to_string();
        if let Some(rest) = lower.strip_prefix(&win) {
            // Match only at a path boundary (`C:\WindowsX` is not `C:\Windows`).
            if rest.is_empty() || rest.starts_with('\\') {
                let rest = if rest.is_empty() {
                    "\\".to_string()
                } else {
                    rest.to_string()
                };
                let rest_dir = if rest.ends_with('\\') {
                    rest.clone()
                } else {
                    format!("{rest}\\")
                };
                return !WIN_SAFE_SUBPATHS
                    .iter()
                    .any(|p| rest.starts_with(p) || rest_dir.starts_with(p));
            }
        }
        // Never let a rule sweep WCleaner's own data directory.
        let own = app_data_dir().to_string_lossy().to_lowercase();
        if lower.starts_with(&own) {
            return true;
        }
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let q = format!("{}\\WCleaner\\", local.to_lowercase());
            if lower.starts_with(&q) {
                return true;
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        false
    }
}

pub struct CleaningService {
    expander: PathExpander,
    global_exclusions: Vec<ExcludeKeyEntry>,
}

impl CleaningService {
    pub fn new(global_exclusions: Vec<ExcludeKeyEntry>) -> Self {
        Self {
            expander: PathExpander::new(),
            global_exclusions,
        }
    }

    pub fn scan_entries(&self, entries: &[CleanerEntry], cancel: &AtomicBool) -> Vec<ScanResult> {
        let never = AtomicU64::new(0);
        self.scan_entries_with_progress(entries, cancel, &never)
    }

    /// Same as [`Self::scan_entries`] but bumps `done` once per finished entry so
    /// the UI can render a live progress bar.
    pub fn scan_entries_with_progress(
        &self,
        entries: &[CleanerEntry],
        cancel: &AtomicBool,
        done: &AtomicU64,
    ) -> Vec<ScanResult> {
        entries
            .par_iter()
            .filter_map(|entry| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let res = self.scan_entry(entry, cancel);
                done.fetch_add(1, Ordering::Relaxed);
                if res.is_empty() {
                    None
                } else {
                    Some(res)
                }
            })
            .collect()
    }

    pub fn scan_entry(&self, entry: &CleanerEntry, cancel: &AtomicBool) -> ScanResult {
        let mut result = ScanResult {
            entry_name: entry.name.clone(),
            ..Default::default()
        };

        let all_exclusions = self.resolve_exclusions(&entry.exclude_keys);
        let mut seen_files: HashSet<String> = HashSet::new();
        let mut depth_truncated = 0usize;

        for fk in &entry.file_keys {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let patterns: Vec<&str> = fk
                .pattern
                .split(';')
                .map(|s| s.trim())
                .filter(|s| !s.is_empty())
                .collect();

            for dir in self.expander.resolve_paths(&fk.path) {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if !dir.is_dir() {
                    continue;
                }

                let recursive = fk.flags.recurse || fk.flags.remove_self;
                visit_files(
                    &dir,
                    recursive,
                    24,
                    cancel,
                    &mut depth_truncated,
                    &mut |path, size| {
                        let file_name = path
                            .file_name()
                            .map(|s| s.to_string_lossy().to_string())
                            .unwrap_or_default();
                        if !patterns.iter().any(|p| wildcard_match(&file_name, p)) {
                            return;
                        }
                        let path_str = path.to_string_lossy().to_string();
                        if is_protected_path(&path_str)
                            || is_system_critical_path(path)
                            || is_file_excluded(path, &path_str, &all_exclusions)
                        {
                            return;
                        }
                        // Note: We no longer filter out locked files during scanning.
                        // This matches the behavior of other cleaning tools (CCleaner, Wise Clean)
                        // and shows users the theoretical reclaimable space. Files that cannot
                        // be deleted will be skipped during cleanup with a count reported.
                        let key = path_str.to_ascii_lowercase();
                        if seen_files.insert(key) {
                            result.total_bytes = result.total_bytes.saturating_add(size);
                            result.files.push(FoundFile {
                                path: path_str,
                                size,
                            });
                        }
                    },
                );
            }
        }

        for rk in &entry.reg_keys {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            if is_reg_excluded(&rk.raw, &all_exclusions) {
                continue;
            }
            if registry::reg_entry_exists(rk) {
                result.reg_keys.push(rk.clone());
            }
        }

        result.remove_self_paths = entry
            .file_keys
            .iter()
            .filter(|fk| fk.flags.remove_self)
            .map(|fk| fk.path.clone())
            .collect();
        result.depth_truncated_dirs = depth_truncated;

        result
    }

    pub fn clean_scan_results(
        &self,
        scans: &[ScanResult],
        cancel: &AtomicBool,
    ) -> Vec<CleanResult> {
        let never = AtomicU64::new(0);
        self.clean_scan_results_with_progress(scans, cancel, &never)
    }

    /// Same as [`Self::clean_scan_results`] but bumps `done` for every file whose
    /// cleanup finished, so the UI can render a live progress bar.
    pub fn clean_scan_results_with_progress(
        &self,
        scans: &[ScanResult],
        cancel: &AtomicBool,
        done: &AtomicU64,
    ) -> Vec<CleanResult> {
        self.clean_scan_results_with_mode(scans, cancel, done, CleanMode::Delete)
    }

    /// Cleans scan results in the requested mode. [`CleanMode::Quarantine`]
    /// moves files into the same-volume quarantine (reversible) instead of
    /// deleting them; registry keys are always deleted because they cannot be
    /// quarantined.
    pub fn clean_scan_results_with_mode(
        &self,
        scans: &[ScanResult],
        cancel: &AtomicBool,
        done: &AtomicU64,
        mode: CleanMode,
    ) -> Vec<CleanResult> {
        use std::sync::Mutex;

        // Deduplicate file paths across multiple ScanResults so a file deleted by one rule
        // isn't falsely counted as "skipped" by another rule.
        let claimed: Mutex<HashSet<String>> = Mutex::new(HashSet::new());

        let global_exclusions = self.global_exclusions.clone();
        scans
            .par_iter()
            .map(|scan| {
                let mut res = CleanResult {
                    entry_name: scan.entry_name.clone(),
                    ..Default::default()
                };
                if cancel.load(Ordering::Relaxed) {
                    return res;
                }

                // Quarantine mode collects movable files first, then moves them
                // in a single batch call per scan result.
                let mut quarantine_pending: Vec<&FoundFile> = Vec::new();

                for file in &scan.files {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let key = file.path.to_ascii_lowercase();
                    {
                        let mut guard = claimed.lock().unwrap_or_else(|e| e.into_inner());
                        if !guard.insert(key) {
                            done.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                    }

                    if mode == CleanMode::Quarantine {
                        // Admission policy: system-critical paths are never moved.
                        if is_system_critical_path(Path::new(&file.path)) {
                            res.protected_files += 1;
                            done.fetch_add(1, Ordering::Relaxed);
                            continue;
                        }
                        quarantine_pending.push(file);
                        continue;
                    }

                    let outcome = force_remove_file(Path::new(&file.path));
                    done.fetch_add(1, Ordering::Relaxed);
                    match outcome {
                        Ok(true) => {
                            res.deleted_files += 1;
                            res.freed_bytes = res.freed_bytes.saturating_add(file.size);
                        }
                        Ok(false) => {
                            // Already gone (NotFound) — do not count as skipped
                        }
                        Err(e) => {
                            res.skipped_files += 1;
                            res.skipped_bytes = res.skipped_bytes.saturating_add(file.size);
                            if e.kind() == std::io::ErrorKind::PermissionDenied {
                                res.permission_denied_files += 1;
                            }
                        }
                    }
                }

                // Quarantine mode: move all claimed files in one batch call
                // (the store groups them by volume and writes one manifest).
                if mode == CleanMode::Quarantine && !quarantine_pending.is_empty() {
                    let paths: Vec<PathBuf> = quarantine_pending
                        .iter()
                        .map(|f| PathBuf::from(&f.path))
                        .collect();
                    let size_of: std::collections::HashMap<&str, u64> = quarantine_pending
                        .iter()
                        .map(|f| (f.path.as_str(), f.size))
                        .collect();
                    let outcome = quarantine::quarantine_paths(&paths, cancel, done);
                    res.quarantined_files = outcome.moved;
                    res.quarantined_bytes = outcome.moved_bytes;
                    res.skipped_files += outcome.failed.len();
                    res.skipped_bytes += outcome
                        .failed
                        .iter()
                        .filter_map(|(p, _)| size_of.get(p.as_str()).copied())
                        .sum::<u64>();
                }

                let all_exclusions = self.resolve_exclusions(&global_exclusions);

                // Safely prune empty directories for REMOVESELF FileKeys (skipping symlinks/junctions).
                // Paths were captured at scan time, avoiding an O(n) per-result entry lookup
                // (and the ambiguity when two rules share the same name).
                if !cancel.load(Ordering::Relaxed) {
                    for raw in &scan.remove_self_paths {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        for dir in self.expander.resolve_paths(raw) {
                            prune_empty_dirs(&dir, 12, cancel, &all_exclusions);
                        }
                    }
                }

                for rk in &scan.reg_keys {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if registry::delete_reg_entry(rk).unwrap_or(false) {
                        res.deleted_reg_keys += 1;
                    }
                }

                res
            })
            .collect()
    }

    fn resolve_exclusions(&self, entry_excludes: &[ExcludeKeyEntry]) -> Vec<ResolvedExclude> {
        let mut out = Vec::new();
        for ex in entry_excludes.iter().chain(self.global_exclusions.iter()) {
            match ex.kind {
                ExcludeType::Reg => out.push(ResolvedExclude {
                    kind: ExcludeType::Reg,
                    path_lower: ex.path.to_ascii_lowercase(),
                    pattern: ex.pattern.clone(),
                }),
                ExcludeType::Path | ExcludeType::File => {
                    for p in self.expander.resolve_paths(&ex.path) {
                        let s = p
                            .to_string_lossy()
                            .trim_end_matches(['\\', '/'])
                            .to_ascii_lowercase();
                        out.push(ResolvedExclude {
                            kind: ex.kind,
                            path_lower: s,
                            pattern: ex.pattern.clone(),
                        });
                    }
                }
            }
        }
        out
    }
}

struct ResolvedExclude {
    kind: ExcludeType,
    path_lower: String,
    pattern: Option<String>,
}

fn is_protected_path(path_str: &str) -> bool {
    let lower = path_str.to_ascii_lowercase();
    PROTECTED_PATH_FRAGMENTS
        .iter()
        .any(|frag| lower.contains(frag))
}

fn is_path_excluded(path: &Path, excludes: &[ResolvedExclude]) -> bool {
    let path_str = path.to_string_lossy().replace('/', "\\");
    let lower = path_str.to_ascii_lowercase();
    excludes.iter().any(|ex| {
        ex.kind == ExcludeType::Path
            && (lower == ex.path_lower || lower.starts_with(&format!("{}\\", ex.path_lower)))
    })
}

fn is_file_excluded(path: &Path, path_str: &str, excludes: &[ResolvedExclude]) -> bool {
    let lower = path_str.to_ascii_lowercase();
    let file_name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();

    for ex in excludes {
        match ex.kind {
            ExcludeType::Path => {
                if lower == ex.path_lower || lower.starts_with(&format!("{}\\", ex.path_lower)) {
                    return true;
                }
            }
            ExcludeType::File => {
                if let Some(pat) = &ex.pattern {
                    let in_dir = lower.starts_with(&format!("{}\\", ex.path_lower));
                    if in_dir && wildcard_match(&file_name, pat) {
                        return true;
                    }
                } else if lower == ex.path_lower {
                    return true;
                }
            }
            ExcludeType::Reg => {}
        }
    }
    false
}

fn is_reg_excluded(raw_reg: &str, excludes: &[ResolvedExclude]) -> bool {
    let lower = raw_reg.to_ascii_lowercase();
    excludes.iter().any(|ex| {
        if ex.kind != ExcludeType::Reg {
            return false;
        }
        // Require a path boundary after the prefix so excluding HKCU\Software
        // does not also exclude HKCU\SoftwareXxx.
        let prefix = ex.path_lower.trim_end_matches('\\');
        if !lower.starts_with(prefix) {
            return false;
        }
        let rest = match lower.get(prefix.len()..) {
            Some(r) => r,
            None => return false,
        };
        match rest.chars().next() {
            None => true,
            Some('\\') | Some('|') => true,
            _ => false,
        }
    })
}

/// Tests whether a file can currently be opened with Windows `DELETE` access
/// (does not modify the file or its timestamps). Returns `false` for files locked
/// by Windows services/drivers (`ERROR_SHARING_VIOLATION`) or protected by TrustedInstaller.
fn can_delete_file_now(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const DELETE: u32 = 0x0001_0000;
        const FILE_SHARE_ALL: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004;
        std::fs::OpenOptions::new()
            .access_mode(DELETE)
            .share_mode(FILE_SHARE_ALL)
            .open(path)
            .is_ok()
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        true
    }
}

/// Returns `true` for paths belonging to closeable desktop apps (browsers, WeChat, QQ, IDEs)
/// whose locks can be released by our pre-clean "Close Apps & Clean" prompt.
fn is_closeable_app_path(path_str: &str) -> bool {
    let lower = path_str.to_ascii_lowercase();
    const APP_HINTS: &[&str] = &[
        r"\google\chrome\",
        r"\microsoft\edge\",
        r"\mozilla\firefox\",
        r"\bravesoftware\",
        r"\opera software\",
        r"\vivaldi\",
        r"\360se\",
        r"\360chrome\",
        r"\qqbrowser\",
        r"\tencent\wechat\",
        r"\tencent\xwechat\",
        r"\tencent\qq\",
        r"\dingtalk\",
        r"\feishu\",
        r"\kingsoft\",
        r"\netease\cloudmusic\",
        r"\steam\",
        r"\cursor\",
        r"\trae\",
        r"\baidunetdisk\",
        r"\bilibili\",
    ];
    APP_HINTS.iter().any(|h| lower.contains(h))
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

/// Removes a file on Windows even if it has the Read-Only attribute or a path longer than MAX_PATH (260).
/// Returns `Ok(true)` if deleted, `Ok(false)` if already absent (`NotFound`), or `Err` if locked/denied.
fn force_remove_file(path: &Path) -> std::io::Result<bool> {
    let target: PathBuf = {
        #[cfg(windows)]
        {
            let s = path.to_string_lossy();
            if s.len() >= 240 && !s.starts_with(r"\\?\") {
                if let Some(unc) = s.strip_prefix(r"\\") {
                    PathBuf::from(format!(r"\\?\UNC\{}", unc))
                } else {
                    PathBuf::from(format!(r"\\?\{}", s))
                }
            } else {
                path.to_path_buf()
            }
        }
        #[cfg(not(windows))]
        {
            path.to_path_buf()
        }
    };

    match std::fs::remove_file(&target) {
        Ok(()) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            if let Ok(meta) = std::fs::metadata(&target) {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&target, perms);
                    return match std::fs::remove_file(&target) {
                        Ok(()) => Ok(true),
                        Err(e2) if e2.kind() == std::io::ErrorKind::NotFound => Ok(false),
                        Err(e2) => Err(e2),
                    };
                }
            }
            Err(e)
        }
        Err(e) => Err(e),
    }
}

fn visit_files(
    dir: &Path,
    recursive: bool,
    max_depth: usize,
    cancel: &AtomicBool,
    truncated: &mut usize,
    on_file: &mut impl FnMut(&Path, u64),
) {
    if cancel.load(Ordering::Relaxed) || is_reparse_point(dir) {
        return;
    }
    if max_depth == 0 {
        // Depth cap reached: record the subtree as unmeasured instead of
        // silently dropping its contents from the size report.
        if let Ok(mut rd) = std::fs::read_dir(dir) {
            if rd.next().is_some() {
                *truncated += 1;
            }
        }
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
        if ft.is_file() {
            let size = entry.metadata().map(|m| m.len()).unwrap_or(0);
            on_file(&path, size);
        } else if recursive && ft.is_dir() && !ft.is_symlink() && !is_reparse_point(&path) {
            visit_files(&path, true, max_depth - 1, cancel, truncated, on_file);
        }
    }
}

fn prune_empty_dirs(
    root: &Path,
    max_depth: usize,
    cancel: &AtomicBool,
    excludes: &[ResolvedExclude],
) {
    if cancel.load(Ordering::Relaxed)
        || max_depth == 0
        || is_reparse_point(root)
        || is_path_excluded(root, excludes)
    {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(root) {
        for entry in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_dir() && !ft.is_symlink() {
                let p = entry.path();
                if !is_reparse_point(&p) {
                    prune_empty_dirs(&p, max_depth - 1, cancel, excludes);
                }
            }
        }
    }
    let _ = std::fs::remove_dir(root);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::FoundFile;

    fn make_temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_test_{}_{}", label, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn force_remove_handles_readonly_and_not_found() {
        let dir = make_temp_dir("force_rm");
        let file = dir.join("readonly.tmp");
        std::fs::write(&file, b"hello").unwrap();

        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_readonly(true);
        std::fs::set_permissions(&file, perms).unwrap();

        assert_eq!(force_remove_file(&file).unwrap(), true);
        assert!(!file.exists());
        // Deleting again should return Ok(false), not Err
        assert_eq!(force_remove_file(&file).unwrap(), false);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_self_scan_is_kept_when_no_files_match() {
        let dir = make_temp_dir("remove_self_empty_scan");
        let entry = CleanerEntry {
            file_keys: vec![crate::models::FileKeyEntry {
                path: dir.to_string_lossy().to_string(),
                pattern: "*.log".into(),
                flags: crate::models::FileKeyFlags {
                    recurse: false,
                    remove_self: true,
                },
            }],
            ..Default::default()
        };
        let svc = CleaningService::new(Vec::new());
        let scan = svc.scan_entry(&entry, &AtomicBool::new(false));
        assert!(scan.files.is_empty());
        assert!(!scan.is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn remove_self_pruning_respects_excluded_directories() {
        let dir = make_temp_dir("remove_self_exclude");
        let excluded = dir.join("keep");
        std::fs::create_dir_all(&excluded).unwrap();
        let excluded_str = excluded.to_string_lossy().to_string();
        let scans = vec![ScanResult {
            entry_name: "Rule".into(),
            remove_self_paths: vec![dir.to_string_lossy().to_string()],
            ..Default::default()
        }];
        let exclusion = ExcludeKeyEntry {
            kind: ExcludeType::Path,
            path: excluded_str,
            pattern: None,
        };

        CleaningService::new(vec![exclusion]).clean_scan_results(&scans, &AtomicBool::new(false));
        assert!(excluded.is_dir());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clean_deduplicates_overlapping_scans_and_prunes_empty_dirs() {
        let dir = make_temp_dir("dedup_clean");
        let sub = dir.join("nested");
        std::fs::create_dir_all(&sub).unwrap();
        let f = sub.join("cache.tmp");
        std::fs::write(&f, b"123456").unwrap();

        let f_str = f.to_string_lossy().to_string();
        let sub_str = sub.to_string_lossy().to_string();
        let scans = vec![
            ScanResult {
                entry_name: "RuleA".into(),
                files: vec![FoundFile {
                    path: f_str.clone(),
                    size: 6,
                }],
                reg_keys: Vec::new(),
                total_bytes: 6,
                remove_self_paths: vec![sub_str],
                depth_truncated_dirs: 0,
            },
            ScanResult {
                entry_name: "RuleB".into(),
                files: vec![FoundFile {
                    path: f_str,
                    size: 6,
                }],
                reg_keys: Vec::new(),
                total_bytes: 6,
                remove_self_paths: Vec::new(),
                depth_truncated_dirs: 0,
            },
        ];

        let svc = CleaningService::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let results = svc.clean_scan_results(&scans, &cancel);
        let total_deleted: usize = results.iter().map(|r| r.deleted_files).sum();
        let total_skipped: usize = results.iter().map(|r| r.skipped_files).sum();

        assert_eq!(total_deleted, 1);
        assert_eq!(total_skipped, 0);
        assert!(!f.exists());
        assert!(!sub.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn protected_paths_are_never_scanned() {
        assert!(is_protected_path(
            r"C:\Users\X\AppData\Local\Google\Chrome\User Data\Default\Local Extension Settings\abc\0001.ldb"
        ));
        assert!(!is_protected_path(
            r"C:\Users\X\AppData\Local\Google\Chrome\User Data\Default\Cache\f_0001"
        ));
    }

    #[cfg(windows)]
    #[test]
    fn safe_windows_cache_dirs_match_without_trailing_slash() {
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\Temp")));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\Logs")));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\Panther")));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\Prefetch")));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\CbsTemp")));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\WinSxS\Temp")));
        assert!(!is_system_critical_path(Path::new(
            r"C:\Windows\SoftwareDistribution\Download"
        )));
        assert!(!is_system_critical_path(Path::new(r"C:\Windows\Minidump")));
        assert!(!is_system_critical_path(Path::new(
            r"C:\Windows\System32\LogFiles"
        )));
        assert!(is_system_critical_path(Path::new(r"C:\Windows")));
        assert!(is_system_critical_path(Path::new(r"C:\Windows\System32")));
    }

    #[test]
    fn reg_exclude_requires_path_boundary() {
        let excludes = [ResolvedExclude {
            kind: ExcludeType::Reg,
            path_lower: r"hkcu\software".into(),
            pattern: None,
        }];
        assert!(is_reg_excluded(r"HKCU\Software\Microsoft\Run|x", &excludes));
        assert!(is_reg_excluded(r"HKCU\Software", &excludes));
        assert!(!is_reg_excluded(r"HKCU\SoftwareXxx\Run", &excludes));
        assert!(!is_reg_excluded(r"HKCU\Softwarefoo|bar", &excludes));
    }

    #[test]
    fn visit_files_counts_depth_truncation() {
        let dir = make_temp_dir("depth_trunc");
        let sub = dir.join("deep");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join("x.tmp"), b"123").unwrap();

        let mut found: Vec<String> = Vec::new();
        let mut truncated = 0usize;
        let cancel = AtomicBool::new(false);
        visit_files(&dir, true, 1, &cancel, &mut truncated, &mut |p, _| {
            found.push(p.to_string_lossy().to_string())
        });
        assert_eq!(truncated, 1);
        assert!(found.is_empty()); // file below the cap is not reported

        let _ = std::fs::remove_dir_all(&dir);
    }
}
