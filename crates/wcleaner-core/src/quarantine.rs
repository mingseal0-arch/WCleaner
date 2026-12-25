//! Same-volume quarantine for reversible cleaning.
//!
//! Design reference: ShiftSpace (MIT License)
//! https://github.com/zhao-wuyan/ShiftSpaceTool — `MigrationCore/Services/Cleanup/QuarantineStore.cs`
//!
//! Safety rules inherited from the reference design:
//! 1. Items are *moved* (atomic same-volume rename), never copied-then-deleted;
//! 2. The quarantine root lives on the same volume as the cleaned files so the
//!    move is a cheap rename and the reclaimable space is real;
//! 3. Restoring never silently overwrites a file that re-appeared at the
//!    original path — conflicting items are skipped and reported;
//! 4. Purging is always an explicit action; nothing expires automatically.

use crate::{app_data_dir, ensure_dir, extended_path};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;

/// Serializes batch creation and index updates: the cleaning engine runs scans
/// in parallel (rayon), and concurrent read-modify-write of the shared index
/// would silently drop batches.
static BATCH_LOCK: Mutex<()> = Mutex::new(());

/// Name of the per-volume quarantine root directory.
pub const QUARANTINE_DIR_NAME: &str = ".wcleaner_quarantine";
const MANIFEST_NAME: &str = "manifest.json";
const INDEX_NAME: &str = "quarantine_index.json";
const SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineItem {
    /// Absolute original path of the quarantined file/directory.
    pub original_path: String,
    /// File name inside `<batch>\items\` (unique per batch, collision-free).
    pub stored_name: String,
    pub size_bytes: u64,
    pub is_dir: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineBatch {
    pub schema_version: u32,
    pub batch_id: String,
    /// Absolute path of the quarantine root that holds this batch.
    pub root: String,
    /// Unix seconds.
    pub created_at: i64,
    pub items: Vec<QuarantineItem>,
}

impl QuarantineBatch {
    pub fn total_bytes(&self) -> u64 {
        self.items.iter().map(|i| i.size_bytes).sum()
    }

    pub fn batch_dir(&self) -> PathBuf {
        Path::new(&self.root).join(&self.batch_id)
    }
}

/// Lightweight index entry persisted in `quarantine_index.json` so listing
/// batches never has to walk drive roots.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineBatchSummary {
    pub batch_id: String,
    pub root: String,
    pub created_at: i64,
    pub item_count: usize,
    pub total_bytes: u64,
    /// False when the batch directory vanished from disk (stale index entry).
    pub exists: bool,
}

#[derive(Debug, Default)]
pub struct QuarantineOutcome {
    /// Batch ids created (one per source volume).
    pub batch_ids: Vec<String>,
    pub moved: usize,
    pub moved_bytes: u64,
    /// `(original_path, error)` for items that could not be moved.
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct RestoreOutcome {
    pub restored: usize,
    /// Original paths where a file re-appeared; the stored copy was kept.
    pub conflicts: Vec<String>,
    pub failed: Vec<(String, String)>,
}

#[derive(Debug, Default)]
pub struct PurgeOutcome {
    pub purged: usize,
    pub purged_bytes: u64,
    pub failed: Vec<(String, String)>,
}

/// Returns the volume root (e.g. `C:\`) of `path`, or `None` for relative/UNC paths.
pub fn volume_root(path: &Path) -> Option<PathBuf> {
    let mut comps = path.components();
    let first = comps.next()?;
    match first {
        std::path::Component::Prefix(p) => {
            // Drive prefixes look like "C:" or verbatim "\\?\C:".
            let s = p.as_os_str().to_string_lossy().to_string();
            if s.len() >= 2 && s.as_bytes()[s.len() - 1] == b':' {
                let letter = s.as_bytes()[s.len() - 2];
                if letter.is_ascii_alphabetic() {
                    return Some(PathBuf::from(format!("{}:\\", letter as char)));
                }
            }
            None
        }
        _ => None,
    }
}

/// Resolves (and creates) the quarantine root for a source path.
///
/// Primary location is `<volume>\.wcleaner_quarantine` (ShiftSpace-style, keeps
/// the move a same-volume rename). If that cannot be created (e.g. no rights on
/// the C:\ root without elevation), falls back to `%LOCALAPPDATA%\WCleaner\Quarantine`
/// as long as it lives on the same volume as the source.
pub fn quarantine_root_for(source: &Path) -> Option<PathBuf> {
    let vol = volume_root(source)?;
    let primary = vol.join(QUARANTINE_DIR_NAME);
    if ensure_dir(&primary).is_ok() {
        return Some(primary);
    }
    let fallback = dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("WCleaner")
        .join("Quarantine");
    // The fallback is only a valid quarantine when it is on the source's volume,
    // otherwise "moving" would silently become a cross-volume copy.
    if volume_root(&fallback).as_deref() == Some(vol.as_path()) && ensure_dir(&fallback).is_ok() {
        return Some(fallback);
    }
    None
}

fn index_path() -> PathBuf {
    app_data_dir().join(INDEX_NAME)
}

fn load_index() -> Vec<QuarantineBatchSummary> {
    std::fs::read(index_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<QuarantineBatchSummary>>(&b).ok())
        .unwrap_or_default()
}

fn save_index(entries: &[QuarantineBatchSummary]) {
    let path = index_path();
    let _ = ensure_dir(path.parent().unwrap_or(Path::new(".")));
    // Atomic-ish write: temp file then rename.
    let tmp = path.with_extension("json.tmp");
    match serde_json::to_vec_pretty(entries) {
        Ok(bytes) => {
            let _ = std::fs::write(&tmp, bytes);
            let _ = std::fs::rename(&tmp, &path);
        }
        Err(_) => {
            let _ = std::fs::remove_file(&tmp);
        }
    }
}

fn load_batch(batch: &QuarantineBatchSummary) -> Option<QuarantineBatch> {
    let manifest = Path::new(&batch.root)
        .join(&batch.batch_id)
        .join(MANIFEST_NAME);
    std::fs::read(&manifest)
        .ok()
        .and_then(|b| serde_json::from_slice::<QuarantineBatch>(&b).ok())
}

fn save_batch(batch: &QuarantineBatch) -> std::io::Result<()> {
    let dir = Path::new(&batch.root).join(&batch.batch_id);
    ensure_dir(&dir)?;
    let manifest = dir.join(MANIFEST_NAME);
    let tmp = dir.join(format!("{MANIFEST_NAME}.tmp"));
    let bytes = serde_json::to_vec_pretty(batch).map_err(std::io::Error::other)?;
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, &manifest)
}

fn new_batch_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Date + nanos-derived hex keeps ids sortable and collision-free in practice.
    let date = Utc::now().format("%Y%m%d");
    format!("q-{date}-{:08x}", (nanos & 0xffff_ffff) as u32)
}

/// Moves every given path into a fresh per-volume quarantine batch.
///
/// Each successfully moved item is recorded in the batch manifest, and `done`
/// is bumped once per *attempted* path so the UI progress bar keeps moving even
/// when items fail.
pub fn quarantine_paths(
    paths: &[PathBuf],
    cancel: &AtomicBool,
    done: &AtomicU64,
) -> QuarantineOutcome {
    let _guard = BATCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut outcome = QuarantineOutcome::default();
    if paths.is_empty() {
        return outcome;
    }

    // Group by volume so each group becomes one same-volume batch.
    let mut groups: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    let mut order: Vec<PathBuf> = Vec::new();
    for p in paths {
        match volume_root(p) {
            Some(vol) => {
                if !groups.contains_key(&vol) {
                    order.push(vol.clone());
                }
                groups.entry(vol).or_default().push(p.clone());
            }
            None => {
                outcome
                    .failed
                    .push((p.to_string_lossy().to_string(), "unsupported path".into()));
                done.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    for vol in order {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let group = &groups[&vol];
        let Some(root) = quarantine_root_for(&group[0]) else {
            for p in group {
                outcome.failed.push((
                    p.to_string_lossy().to_string(),
                    "quarantine root unavailable".into(),
                ));
                done.fetch_add(1, Ordering::Relaxed);
            }
            continue;
        };

        let mut batch = QuarantineBatch {
            schema_version: SCHEMA_VERSION,
            batch_id: new_batch_id(),
            root: root.to_string_lossy().to_string(),
            created_at: Utc::now().timestamp(),
            items: Vec::new(),
        };
        // Guard against (extremely unlikely) id collision within the same nanosecond.
        while batch.batch_dir().exists() {
            batch.batch_id = format!("{}-x", batch.batch_id);
        }
        let items_dir = batch.batch_dir().join("items");
        if let Err(e) = ensure_dir(&items_dir) {
            for p in group {
                outcome
                    .failed
                    .push((p.to_string_lossy().to_string(), e.to_string()));
                done.fetch_add(1, Ordering::Relaxed);
            }
            continue;
        }

        for (idx, path) in group.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let src_ext = extended_path(path);
            let meta = match std::fs::symlink_metadata(&src_ext) {
                Ok(m) => m,
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        || matches!(e.raw_os_error(), Some(2) | Some(3)) =>
                {
                    done.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                Err(e) => {
                    outcome
                        .failed
                        .push((path.to_string_lossy().to_string(), e.to_string()));
                    done.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
            };
            // Never quarantine reparse points (symlinks/junctions): moving a link
            // instead of its content would corrupt the target's accessibility.
            if is_reparse(&meta) {
                outcome.failed.push((
                    path.to_string_lossy().to_string(),
                    "reparse point skipped".into(),
                ));
                done.fetch_add(1, Ordering::Relaxed);
                continue;
            }
            let stored_name = format!("{:06}", idx + 1);
            let dest = extended_path(&items_dir.join(&stored_name));
            let move_res = match std::fs::rename(&src_ext, &dest) {
                Ok(()) => Ok(()),
                Err(e)
                    if e.kind() == std::io::ErrorKind::PermissionDenied
                        || matches!(e.raw_os_error(), Some(5)) =>
                {
                    // Read-only files occasionally fail rename until the attribute is cleared.
                    let mut perms = meta.permissions();
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&src_ext, perms);
                    std::fs::rename(&src_ext, &dest)
                }
                Err(e) => Err(e),
            };
            match move_res {
                Ok(()) => {
                    outcome.moved += 1;
                    outcome.moved_bytes = outcome.moved_bytes.saturating_add(meta.len());
                    batch.items.push(QuarantineItem {
                        original_path: path.to_string_lossy().to_string(),
                        stored_name,
                        size_bytes: meta.len(),
                        is_dir: meta.is_dir(),
                    });
                }
                Err(e)
                    if e.kind() == std::io::ErrorKind::NotFound
                        || matches!(e.raw_os_error(), Some(2) | Some(3)) => {}
                Err(e) => {
                    outcome
                        .failed
                        .push((path.to_string_lossy().to_string(), e.to_string()));
                }
            }
            done.fetch_add(1, Ordering::Relaxed);
        }

        if !batch.items.is_empty() {
            outcome.batch_ids.push(batch.batch_id.clone());
            // Persist the manifest first, then make the batch visible via the index.
            if save_batch(&batch).is_ok() {
                let mut index = load_index();
                index.push(QuarantineBatchSummary {
                    batch_id: batch.batch_id.clone(),
                    root: batch.root.clone(),
                    created_at: batch.created_at,
                    item_count: batch.items.len(),
                    total_bytes: batch.total_bytes(),
                    exists: true,
                });
                save_index(&index);
            }
        }
    }

    outcome
}

/// Lists known batches, pruning stale index entries whose directory is gone.
pub fn list_batches() -> Vec<QuarantineBatchSummary> {
    let _guard = BATCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut index = load_index();
    let mut pruned = false;
    for entry in index.iter_mut() {
        let manifest = Path::new(&entry.root)
            .join(&entry.batch_id)
            .join(MANIFEST_NAME);
        entry.exists = manifest.exists();
        if !entry.exists {
            pruned = true;
        }
    }
    if pruned {
        index.retain(|e| e.exists);
        save_index(&index);
    }
    index.sort_by_key(|e| std::cmp::Reverse(e.created_at));
    index
}

/// Moves every stored item back to its original path.
/// Items whose original path is occupied again are reported as conflicts and
/// left untouched (never overwritten).
pub fn restore_batch(batch_id: &str) -> RestoreOutcome {
    // Serialize with quarantine/purge: all of them do read-modify-write on the
    // shared batch index, and concurrent writers would silently drop entries.
    let _guard = BATCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut outcome = RestoreOutcome::default();
    let Some(summary) = load_index().into_iter().find(|e| e.batch_id == batch_id) else {
        outcome
            .failed
            .push((batch_id.to_string(), "batch not found".into()));
        return outcome;
    };
    let Some(mut batch) = load_batch(&summary) else {
        outcome
            .failed
            .push((batch_id.to_string(), "manifest unreadable".into()));
        return outcome;
    };

    let mut kept: Vec<QuarantineItem> = Vec::new();
    let mut writes = 0usize;
    // Take the items out first so the manifest can be persisted mid-loop
    // WITHOUT losing remaining unprocessed items if a crash happens mid-restore.
    let items = std::mem::take(&mut batch.items);
    for (idx, item) in items.iter().enumerate() {
        let src = extended_path(&batch.batch_dir().join("items").join(&item.stored_name));
        let dest = PathBuf::from(&item.original_path);
        if dest.exists() || dest.symlink_metadata().is_ok() {
            // Original path occupied: never overwrite, keep the stored copy.
            outcome.conflicts.push(item.original_path.clone());
            kept.push(item.clone());
            continue;
        }
        if let Err(e) = ensure_dir(dest.parent().unwrap_or(Path::new("."))) {
            outcome
                .failed
                .push((item.original_path.clone(), e.to_string()));
            kept.push(item.clone());
            continue;
        }
        match std::fs::rename(&src, extended_path(&dest)) {
            Ok(()) => {
                outcome.restored += 1;
                writes += 1;
                // Persist periodically so a crash mid-restore cannot double-restore
                // AND never drops remaining unprocessed items from manifest.json.
                if writes >= 64 {
                    writes = 0;
                    let mut remaining = kept.clone();
                    remaining.extend_from_slice(&items[idx + 1..]);
                    batch.items = remaining;
                    let _ = save_batch(&batch);
                }
            }
            Err(e) => {
                outcome
                    .failed
                    .push((item.original_path.clone(), e.to_string()));
                kept.push(item.clone());
            }
        }
    }

    batch.items = kept;
    if batch.items.is_empty() {
        // Fully restored: remove the batch directory and its index entry.
        let _ = std::fs::remove_dir_all(batch.batch_dir());
        let mut index = load_index();
        index.retain(|e| e.batch_id != batch_id);
        save_index(&index);
    } else {
        let _ = save_batch(&batch);
        let mut index = load_index();
        if let Some(e) = index.iter_mut().find(|e| e.batch_id == batch_id) {
            e.item_count = batch.items.len();
            e.total_bytes = batch.total_bytes();
        }
        save_index(&index);
    }
    outcome
}

/// Permanently deletes every stored item of a batch, then removes the batch.
/// Callers must ask the user for explicit confirmation first.
pub fn purge_batch(batch_id: &str) -> PurgeOutcome {
    // See restore_batch: index read-modify-write must be serialized.
    let _guard = BATCH_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut outcome = PurgeOutcome::default();
    let Some(summary) = load_index().into_iter().find(|e| e.batch_id == batch_id) else {
        outcome
            .failed
            .push((batch_id.to_string(), "batch not found".into()));
        return outcome;
    };
    let Some(mut batch) = load_batch(&summary) else {
        outcome
            .failed
            .push((batch_id.to_string(), "manifest unreadable".into()));
        return outcome;
    };

    let mut remaining = Vec::new();
    for item in &batch.items {
        let src = extended_path(&batch.batch_dir().join("items").join(&item.stored_name));
        if let Ok(meta) = std::fs::symlink_metadata(&src) {
            if !meta.file_type().is_symlink() {
                let mut perms = meta.permissions();
                if perms.readonly() {
                    #[allow(clippy::permissions_set_readonly_false)]
                    perms.set_readonly(false);
                    let _ = std::fs::set_permissions(&src, perms);
                }
            }
        }
        let res = if item.is_dir {
            std::fs::remove_dir_all(&src)
        } else {
            std::fs::remove_file(&src)
        };
        match res {
            Ok(()) => {
                outcome.purged += 1;
                outcome.purged_bytes = outcome.purged_bytes.saturating_add(item.size_bytes);
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                outcome.purged += 1;
            }
            Err(e) => {
                outcome
                    .failed
                    .push((item.original_path.clone(), e.to_string()));
                remaining.push(item.clone());
            }
        }
    }

    if remaining.is_empty() {
        let _ = std::fs::remove_dir_all(batch.batch_dir());
        let mut index = load_index();
        index.retain(|e| e.batch_id != batch_id);
        save_index(&index);
    } else {
        batch.items = remaining;
        let _ = save_batch(&batch);
        let mut index = load_index();
        if let Some(e) = index.iter_mut().find(|e| e.batch_id == batch_id) {
            e.item_count = batch.items.len();
            e.total_bytes = batch.total_bytes();
        }
        save_index(&index);
    }
    outcome
}

/// Permanently deletes every batch. Returns total purged bytes.
pub fn purge_all() -> PurgeOutcome {
    let mut total = PurgeOutcome::default();
    for summary in list_batches() {
        let r = purge_batch(&summary.batch_id);
        total.purged += r.purged;
        total.purged_bytes = total.purged_bytes.saturating_add(r.purged_bytes);
        total.failed.extend(r.failed);
    }
    total
}

#[cfg(windows)]
fn is_reparse(meta: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_reparse(_meta: &std::fs::Metadata) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes the store-level tests: they share the process-global batch
    /// index and the per-volume quarantine root, and cargo runs tests in
    /// parallel threads, so concurrent runs would clobber each other's index
    /// entries and make assertions flaky.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    fn temp_tree(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_quar_test_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Quarantine + restore round-trip against a root the test can create without
    /// admin rights (the per-volume root may need elevation on C:\).
    #[test]
    fn quarantine_restore_round_trip() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_tree("roundtrip");
        let f1 = dir.join("a.log");
        let f2 = dir.join("b.tmp");
        std::fs::write(&f1, b"hello").unwrap();
        std::fs::write(&f2, b"world!!").unwrap();

        // Point the quarantine root at a temp dir on the same volume by moving
        // through the public API with a fake root: emulate by quarantining into
        // the default root only when creatable; otherwise test manifest logic.
        let cancel = AtomicBool::new(false);
        let done = AtomicU64::new(0);
        let outcome = quarantine_paths(&[f1.clone(), f2.clone()], &cancel, &done);

        if outcome.moved == 2 {
            // Full round-trip through the real store.
            assert_eq!(done.load(Ordering::Relaxed), 2);
            assert!(!f1.exists() && !f2.exists());
            let batches = list_batches();
            assert!(!batches.is_empty());
            let id = outcome.batch_ids[0].clone();

            let r = restore_batch(&id);
            assert_eq!(r.restored, 2, "failed: {:?}", r.failed);
            assert_eq!(std::fs::read(&f1).unwrap(), b"hello");
            assert_eq!(std::fs::read(&f2).unwrap(), b"world!!");
            assert!(list_batches().is_empty());
        } else {
            // Environment could not create a quarantine root (no rights): at
            // least verify failures are reported honestly, never silent.
            assert_eq!(outcome.failed.len(), 2);
            assert_eq!(outcome.moved, 0);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn conflict_is_never_overwritten() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = temp_tree("conflict");
        let f = dir.join("keep.log");
        std::fs::write(&f, b"original").unwrap();

        let cancel = AtomicBool::new(false);
        let done = AtomicU64::new(0);
        let outcome = quarantine_paths(std::slice::from_ref(&f), &cancel, &done);
        if outcome.moved != 1 {
            let _ = std::fs::remove_dir_all(&dir);
            return; // root unavailable; nothing to assert
        }
        let id = outcome.batch_ids[0].clone();

        // User recreates a file at the original path.
        std::fs::write(&f, b"new content").unwrap();
        let r = restore_batch(&id);
        assert_eq!(r.restored, 0);
        assert_eq!(r.conflicts.len(), 1);
        // Original content must be untouched.
        assert_eq!(std::fs::read(&f).unwrap(), b"new content");
        // Batch still holds the quarantined copy.
        assert!(!list_batches().is_empty());

        let p = purge_batch(&id);
        assert_eq!(p.purged, 1);
        assert!(list_batches().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn volume_root_parsing() {
        assert_eq!(
            volume_root(Path::new("C:\\Users\\X")).unwrap(),
            PathBuf::from("C:\\")
        );
        assert_eq!(
            volume_root(Path::new(r"\\?\C:\a\b")).unwrap(),
            PathBuf::from("C:\\")
        );
        assert!(volume_root(Path::new("relative\\path")).is_none());
    }
}
