use crate::models::{
    CleanResult, CleanerEntry, ExcludeKeyEntry, ExcludeType, FileKeyFlag, FoundFile, ScanResult,
};
use crate::path_expander::{wildcard_match, PathExpander};
use crate::registry;
use rayon::prelude::*;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Protected substrings that are never deleted (e.g. browser extension storage like password managers).
const PROTECTED_PATH_FRAGMENTS: &[&str] = &[
    r"\local extension settings\",
    r"\sync extension settings\",
    r"\managed extension settings\",
    r"\indexeddb\chrome-extension_",
    r"\storage\default\moz-extension+++",
];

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

    pub fn scan_entries(
        &self,
        entries: &[CleanerEntry],
        cancel: &AtomicBool,
    ) -> Vec<ScanResult> {
        entries
            .par_iter()
            .filter_map(|entry| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let res = self.scan_entry(entry, cancel);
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

                let recursive = matches!(fk.flag, FileKeyFlag::Recurse | FileKeyFlag::RemoveSelf);
                visit_files(&dir, recursive, cancel, &mut |path, size| {
                    let file_name = path
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    if !patterns.iter().any(|p| wildcard_match(&file_name, p)) {
                        return;
                    }
                    let path_str = path.to_string_lossy().to_string();
                    if is_protected_path(&path_str)
                        || is_file_excluded(path, &path_str, &all_exclusions)
                    {
                        return;
                    }
                    let key = path_str.to_ascii_lowercase();
                    if seen_files.insert(key) {
                        result.total_bytes = result.total_bytes.saturating_add(size);
                        result.files.push(FoundFile {
                            path: path_str,
                            size,
                        });
                    }
                });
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

        result
    }

    pub fn clean_scan_results(
        &self,
        scans: &[ScanResult],
        entries: &[CleanerEntry],
        cancel: &AtomicBool,
    ) -> Vec<CleanResult> {
        scans
            .iter()
            .map(|scan| {
                let mut res = CleanResult {
                    entry_name: scan.entry_name.clone(),
                    ..Default::default()
                };
                if cancel.load(Ordering::Relaxed) {
                    return res;
                }

                for file in &scan.files {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    match std::fs::remove_file(&file.path) {
                        Ok(()) => {
                            res.deleted_files += 1;
                            res.freed_bytes = res.freed_bytes.saturating_add(file.size);
                        }
                        Err(_) => {
                            res.skipped_files += 1;
                            res.skipped_bytes = res.skipped_bytes.saturating_add(file.size);
                        }
                    }
                }

                // Prune empty directories for REMOVESELF FileKeys
                if let Some(entry) = entries.iter().find(|e| e.name == scan.entry_name) {
                    for fk in &entry.file_keys {
                        if fk.flag == FileKeyFlag::RemoveSelf {
                            for dir in self.expander.resolve_paths(&fk.path) {
                                prune_empty_dirs(&dir);
                            }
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
    excludes
        .iter()
        .any(|ex| ex.kind == ExcludeType::Reg && lower.starts_with(&ex.path_lower))
}

fn visit_files(
    dir: &Path,
    recursive: bool,
    cancel: &AtomicBool,
    on_file: &mut impl FnMut(&Path, u64),
) {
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
        } else if recursive && ft.is_dir() && !ft.is_symlink() {
            visit_files(&path, true, cancel, on_file);
        }
    }
}

fn prune_empty_dirs(root: &PathBuf) {
    if !root.is_dir() {
        return;
    }
    if let Ok(rd) = std::fs::read_dir(root) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                prune_empty_dirs(&p);
            }
        }
    }
    let _ = std::fs::remove_dir(root);
}
