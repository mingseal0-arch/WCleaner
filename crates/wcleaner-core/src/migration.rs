//! Seamless folder migration: copy a directory to another volume, then leave a
//! junction at the original path so every app keeps seeing the same location.
//!
//! Design reference: ShiftSpace (MIT License)
//! https://github.com/zhao-wuyan/ShiftSpaceTool — `MigrationCore/Services/MigrationService.cs`
//!
//! Transaction model (simplified but rollback-safe):
//! 1. pre-check (volume, space, collisions, locking processes)
//! 2. copy source → `<target>\<name>` and verify file/byte counts
//! 3. atomically rename the source aside (`<name>~wcmigrating`)
//! 4. create the junction at the original path and verify it resolves
//! 5. delete the renamed original
//!
//! Any failure after step 3 renames everything back, so the disk is never left
//! in a state where the user's folder is unreachable.
//!
//! Junctions (not symlinks) are used because they require no administrator
//! rights or Developer Mode and are followed transparently by all Windows APIs.

use crate::{app_data_dir, ensure_dir, extended_path, quarantine::volume_root};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

const RECORDS_FILE: &str = "migration_records.json";
const SWAP_SUFFIX: &str = "~wcmigrating";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MigPhase {
    Precheck,
    Measure,
    Copy,
    Verify,
    Swap,
    Link,
    Cleanup,
    Done,
}

#[derive(Debug, Clone, Copy)]
pub struct MigProgress {
    pub phase: MigPhase,
    pub files_done: u64,
    pub bytes_done: u64,
    pub files_total: u64,
    pub bytes_total: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrecheckIssue {
    SourceMissing,
    SourceNotDirectory,
    SourceIsReparsePoint,
    TargetMissing,
    TargetNotDirectory,
    SameVolume,
    /// Target root is an ancestor or descendant of the source folder.
    PathsOverlap,
    /// Source contains hard links. Migration currently cannot prove or rebuild their topology.
    HardLinksUnsupported,
    AdmissionDenied(&'static str),
    /// `<target>\<name>` already exists — migration never overwrites.
    TargetAlreadyExists,
    InsufficientSpace {
        needed: u64,
        available: u64,
    },
    LockedByProcesses(Vec<String>),
}

#[derive(Debug, Clone)]
pub struct PrecheckReport {
    pub source_size: u64,
    pub source_files: u64,
    pub target_free: Option<u64>,
    pub issues: Vec<PrecheckIssue>,
}

impl PrecheckReport {
    pub fn ok(&self) -> bool {
        self.issues.is_empty()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RecordStatus {
    #[default]
    Active,
    Restored,
    /// Junction or target no longer matches the record (manual interference).
    Invalid,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MigrationRecord {
    pub id: String,
    pub source: String,
    pub target: String,
    /// Unix seconds.
    pub created_at: i64,
    pub size_bytes: u64,
    pub file_count: u64,
    pub status: RecordStatus,
    /// Non-fatal warnings (e.g. a leftover directory the swap could not delete).
    pub note: Option<String>,
    /// Durable transaction stage. Missing in legacy records means `Committed`.
    #[serde(default = "legacy_transaction_stage")]
    pub stage: TransactionStage,
    /// The original source renamed aside after swap; retained until explicit verification.
    #[serde(default)]
    pub backup: Option<String>,
    /// Whether recovery must be inspected manually; no automatic deletion is allowed.
    #[serde(default)]
    pub recovery_required: bool,
    /// Stable migration schema for the next restore/repair action.
    #[serde(default)]
    pub original_bytes: u64,
}

fn legacy_transaction_stage() -> TransactionStage {
    TransactionStage::Committed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TransactionStage {
    #[default]
    Prepared,
    Copying,
    CopyVerified,
    SourceRenamed,
    LinkCreated,
    AwaitingVerification,
    Committed,
    Restored,
    RecoveryRequired,
}

#[derive(Debug)]
pub enum MigrationError {
    Precheck(Vec<PrecheckIssue>),
    Cancelled,
    CopyFailed(String),
    VerifyMismatch {
        expected_files: u64,
        got_files: u64,
        expected_bytes: u64,
        got_bytes: u64,
    },
    /// The atomic rename-aside failed (files open without share-delete).
    SourceLocked(String),
    /// A journal snapshot could not be durably written before mutating the source.
    JournalFailed(String),
    LinkFailed(String),
    RecordNotFound,
    RestoreLinkMissing,
    RestoreFailed(String),
}

// ---------------------------------------------------------------------------
// Win32 FFI (kept minimal; no external crate needed)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod ffi {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;

    pub fn wide(s: &str) -> Vec<u16> {
        std::ffi::OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    #[repr(C)]
    struct FileStandardInfo {
        allocation_size: i64,
        end_of_file: i64,
        number_of_links: u32,
        delete_pending: i32,
        directory: i32,
    }

    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const FILE_SHARE_ALL: u32 = 0x7;
    const OPEN_EXISTING: u32 = 3;
    const FILE_INFO_BY_HANDLE_CLASS_STANDARD: u32 = 1;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn GetDiskFreeSpaceExW(
            lpDirectoryName: *const u16,
            lpFreeBytesAvailableToCaller: *mut u64,
            lpTotalNumberOfBytes: *mut u64,
            lpTotalNumberOfFreeBytes: *mut u64,
        ) -> i32;
        pub fn SetFileAttributesW(lpFileName: *const u16, dwFileAttributes: u32) -> i32;
        fn CreateFileW(
            name: *const u16,
            access: u32,
            share: u32,
            security: *const std::ffi::c_void,
            disposition: u32,
            flags: u32,
            template: *const std::ffi::c_void,
        ) -> *mut std::ffi::c_void;
        fn GetFileInformationByHandleEx(
            handle: *mut std::ffi::c_void,
            class: u32,
            info: *mut std::ffi::c_void,
            size: u32,
        ) -> i32;
        fn CloseHandle(handle: *mut std::ffi::c_void) -> i32;
    }

    pub fn hard_link_count(path: &Path) -> Option<u32> {
        let name = wide(&path.to_string_lossy());
        let handle = unsafe {
            CreateFileW(
                name.as_ptr(),
                FILE_READ_ATTRIBUTES,
                FILE_SHARE_ALL,
                std::ptr::null(),
                OPEN_EXISTING,
                0,
                std::ptr::null(),
            )
        };
        if handle == (-1isize) as *mut std::ffi::c_void || handle.is_null() {
            return None;
        }
        let mut info = FileStandardInfo {
            allocation_size: 0,
            end_of_file: 0,
            number_of_links: 0,
            delete_pending: 0,
            directory: 0,
        };
        let ok = unsafe {
            GetFileInformationByHandleEx(
                handle,
                FILE_INFO_BY_HANDLE_CLASS_STANDARD,
                (&mut info as *mut FileStandardInfo).cast(),
                std::mem::size_of::<FileStandardInfo>() as u32,
            )
        } != 0;
        unsafe {
            CloseHandle(handle);
        }
        ok.then_some(info.number_of_links)
    }

    /// Free bytes available to the current user on the volume containing `root`.
    pub fn free_space(root: &Path) -> Option<u64> {
        let path = wide(&root.to_string_lossy());
        let mut free = 0u64;
        let mut total = 0u64;
        let mut total_free = 0u64;
        let ok =
            unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, &mut total_free) };
        if ok != 0 {
            Some(free)
        } else {
            None
        }
    }

    /// Best-effort attribute preservation; ignores FILE_ATTRIBUTE_REPARSE_POINT
    /// and FILE_ATTRIBUTE_DIRECTORY (the latter is derived for directories).
    pub fn copy_attributes(dst: &Path, attrs: u32) {
        const STRIP: u32 = 0x0400 | 0x0010; // REPARSE_POINT | DIRECTORY
        let clean = attrs & !STRIP;
        if clean == 0 {
            return;
        }
        let name = wide(&dst.to_string_lossy());
        unsafe {
            SetFileAttributesW(name.as_ptr(), clean);
        }
    }

    pub fn file_attributes(path: &Path) -> Option<u32> {
        use std::os::windows::fs::MetadataExt;
        std::fs::symlink_metadata(path)
            .ok()
            .map(|m| m.file_attributes())
    }
}

// ---------------------------------------------------------------------------
// Walking & copying
// ---------------------------------------------------------------------------

fn is_reparse(meta: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
    }
    #[cfg(not(windows))]
    {
        let _ = meta;
        false
    }
}

/// Iteratively counts files and bytes under `root`, skipping reparse points so
/// counts stay consistent with [`copy_tree`] (which skips them too).
pub fn measure(root: &Path) -> (u64, u64) {
    let mut files = 0u64;
    let mut bytes = 0u64;
    let mut stack = vec![extended_path(root)];
    while let Some(dir) = stack.pop() {
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let Ok(ft) = entry.file_type() else { continue };
            let path = entry.path();
            if ft.is_dir() {
                if let Ok(m) = std::fs::symlink_metadata(&path) {
                    if !is_reparse(&m) {
                        stack.push(extended_path(&path));
                    }
                }
            } else if ft.is_file() {
                files += 1;
                bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
            }
        }
    }
    (files, bytes)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct CopyStats {
    pub files: u64,
    pub bytes: u64,
    /// Symlinks/junctions found inside the source; left behind on purpose.
    pub skipped_reparse: u64,
}

/// Copies `src` into `dst` iteratively (deep trees cannot overflow the stack),
/// preserving file attributes and skipping reparse points. Reports progress per
/// file and aborts early when `cancel` is set.
pub fn copy_tree(
    src: &Path,
    dst: &Path,
    cancel: &AtomicBool,
    mut on_file: impl FnMut(u64 /*files_done*/, u64 /*bytes_done*/),
) -> Result<CopyStats, (CopyStats, std::io::Error)> {
    let mut stats = CopyStats::default();
    ensure_dir(dst).map_err(|e| (stats, e))?;
    copy_attrs(src, dst);

    let mut stack: Vec<(PathBuf, PathBuf)> = vec![(extended_path(src), extended_path(dst))];
    while let Some((sdir, ddir)) = stack.pop() {
        if cancel.load(Ordering::Relaxed) {
            return Err((
                stats,
                std::io::Error::new(std::io::ErrorKind::Interrupted, "cancelled"),
            ));
        }
        let rd = std::fs::read_dir(&sdir).map_err(|e| (stats, e))?;
        for entry in rd.flatten() {
            let path = entry.path();
            let meta = match std::fs::symlink_metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            let name = ddir.join(path.file_name().unwrap_or(std::ffi::OsStr::new("_")));
            if meta.is_dir() {
                if is_reparse(&meta) {
                    stats.skipped_reparse += 1;
                    continue;
                }
                ensure_dir(&name).map_err(|e| (stats, e))?;
                copy_attrs(&path, &name);
                stack.push((extended_path(&path), extended_path(&name)));
            } else if meta.is_file() {
                std::fs::copy(extended_path(&path), extended_path(&name))
                    .map_err(|e| (stats, e))?;
                copy_attrs(&path, &name);
                stats.files += 1;
                stats.bytes = stats.bytes.saturating_add(meta.len());
                on_file(stats.files, stats.bytes);
            }
        }
    }
    Ok(stats)
}

/// Best-effort attribute preservation (hidden / read-only flags).
#[cfg(windows)]
fn copy_attrs(src: &Path, dst: &Path) {
    if let Some(attrs) = ffi::file_attributes(src) {
        ffi::copy_attributes(dst, attrs);
    }
}

#[cfg(not(windows))]
fn copy_attrs(_src: &Path, _dst: &Path) {}

// ---------------------------------------------------------------------------
// Junctions
// ---------------------------------------------------------------------------

/// Creates a directory junction `link -> target` via native Win32
/// `DeviceIoControl(FSCTL_SET_REPARSE_POINT)` (`IO_REPARSE_TAG_MOUNT_POINT`),
/// which requires no administrator rights and no PowerShell.
#[cfg(windows)]
pub fn create_junction(link: &Path, target: &Path) -> Result<(), String> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const GENERIC_WRITE: u32 = 0x4000_0000;
    const FILE_SHARE_ALL: u32 = 0x0000_0007;
    const OPEN_EXISTING: u32 = 3;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const INVALID_HANDLE_VALUE: *mut c_void = -1isize as *mut c_void;

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateFileW(
            lp_file_name: *const u16,
            dw_desired_access: u32,
            dw_share_mode: u32,
            lp_security_attributes: *const c_void,
            dw_creation_disposition: u32,
            dw_flags_and_attributes: u32,
            h_template_file: *const c_void,
        ) -> *mut c_void;
        fn DeviceIoControl(
            h_device: *mut c_void,
            dw_io_control_code: u32,
            lp_in_buffer: *mut c_void,
            n_in_buffer_size: u32,
            lp_out_buffer: *mut c_void,
            n_out_buffer_size: u32,
            lp_bytes_returned: *mut u32,
            lp_overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    let abs_target = std::fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let raw = abs_target.to_string_lossy();
    let (sub_name, print_name) = if let Some(rest) = raw.strip_prefix(r"\\?\UNC\") {
        (format!(r"\??\UNC\{rest}"), format!(r"\\{rest}"))
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        (format!(r"\??\{rest}"), rest.to_string())
    } else if let Some(rest) = raw.strip_prefix(r"\\") {
        (format!(r"\??\UNC\{rest}"), raw.to_string())
    } else {
        (format!(r"\??\{raw}"), raw.to_string())
    };

    let sub_u16: Vec<u16> = sub_name.encode_utf16().collect();
    let print_u16: Vec<u16> = print_name.encode_utf16().collect();
    let sub_bytes = sub_u16.len() * 2;
    let print_bytes = print_u16.len() * 2;
    let path_buf_bytes = sub_bytes + 2 + print_bytes + 2;
    let reparse_data_len = 8 + path_buf_bytes;
    if reparse_data_len > 16384 {
        return Err("target path too long for NTFS junction".into());
    }

    let mut buf = Vec::with_capacity(8 + reparse_data_len);
    buf.extend_from_slice(&IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    buf.extend_from_slice(&(reparse_data_len as u16).to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes()); // Reserved
    buf.extend_from_slice(&0u16.to_le_bytes()); // SubstituteNameOffset
    buf.extend_from_slice(&(sub_bytes as u16).to_le_bytes());
    buf.extend_from_slice(&((sub_bytes + 2) as u16).to_le_bytes()); // PrintNameOffset
    buf.extend_from_slice(&(print_bytes as u16).to_le_bytes());
    for u in &sub_u16 {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());
    for u in &print_u16 {
        buf.extend_from_slice(&u.to_le_bytes());
    }
    buf.extend_from_slice(&0u16.to_le_bytes());

    let link_ext = extended_path(link);
    std::fs::create_dir(&link_ext).map_err(|e| format!("create junction dir: {e}"))?;

    let link_w: Vec<u16> = link_ext
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let handle = unsafe {
        CreateFileW(
            link_w.as_ptr(),
            GENERIC_WRITE,
            FILE_SHARE_ALL,
            std::ptr::null(),
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT,
            std::ptr::null(),
        )
    };
    if handle == INVALID_HANDLE_VALUE || handle.is_null() {
        let err = std::io::Error::last_os_error();
        let _ = std::fs::remove_dir(&link_ext);
        return Err(format!("open junction dir: {err}"));
    }

    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            handle,
            FSCTL_SET_REPARSE_POINT,
            buf.as_mut_ptr().cast(),
            buf.len() as u32,
            std::ptr::null_mut(),
            0,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    let last_err = std::io::Error::last_os_error();
    unsafe {
        CloseHandle(handle);
    }
    if ok == 0 {
        let _ = std::fs::remove_dir(&link_ext);
        return Err(format!("FSCTL_SET_REPARSE_POINT failed: {last_err}"));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn create_junction(_link: &Path, _target: &Path) -> Result<(), String> {
    Err("junctions are only supported on Windows".into())
}

/// Verifies `link` is a reparse point that resolves to `target`.
fn verify_junction(link: &Path, target: &Path) -> Result<(), String> {
    let meta = std::fs::symlink_metadata(link).map_err(|e| format!("link metadata: {e}"))?;
    if !is_reparse(&meta) {
        return Err("link is not a reparse point".into());
    }
    let a = std::fs::canonicalize(link).map_err(|e| format!("canonicalize link: {e}"))?;
    let b = std::fs::canonicalize(target).map_err(|e| format!("canonicalize target: {e}"))?;
    if !a
        .to_string_lossy()
        .eq_ignore_ascii_case(&b.to_string_lossy())
    {
        return Err(format!("link resolves to {} instead of {b:?}", a.display()));
    }
    // The link must actually serve directory listings.
    std::fs::read_dir(link)
        .map(|_| ())
        .map_err(|e| format!("link not readable: {e}"))?;
    Ok(())
}

/// Removes the junction itself (never the target contents) and double-checks
/// the target survived, because a junction gone wrong must be reported loudly.
fn remove_junction(link: &Path, target: &Path) -> Result<(), String> {
    std::fs::remove_dir(extended_path(link)).map_err(|e| format!("remove junction: {e}"))?;
    if !target.is_dir() {
        return Err("target directory disappeared after unlink".into());
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Locking-process pre-check
// ---------------------------------------------------------------------------

/// Returns process names whose executable lives under `source` via native Win32 Toolhelp32.
#[cfg(windows)]
fn detect_locking_processes(source: &Path) -> Vec<String> {
    let root = {
        let s = source.to_string_lossy().replace('/', "\\");
        format!("{}\\", s.trim_end_matches('\\').to_ascii_lowercase())
    };
    let mut names: Vec<String> = crate::process_guard::enumerate_running_processes()
        .into_iter()
        .filter(|p| {
            !p.exe_path.is_empty()
                && p.exe_path
                    .replace('/', "\\")
                    .to_ascii_lowercase()
                    .starts_with(&root)
        })
        .map(|p| p.name)
        .filter(|n| !n.is_empty())
        .collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    names
}

#[cfg(not(windows))]
fn detect_locking_processes(_source: &Path) -> Vec<String> {
    Vec::new()
}

// ---------------------------------------------------------------------------
// Pre-check
// ---------------------------------------------------------------------------

/// Conservative hard-link detector. NTFS link count > 1 is enough to reject;
/// identity correlation is unnecessary when the migration implementation cannot
/// preserve any link topology. Metadata errors fail closed for Windows sources.
fn contains_hardlinks(root: &Path) -> bool {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(_) => return cfg!(windows),
        };
        for item in entries {
            let entry = match item {
                Ok(entry) => entry,
                Err(_) => return cfg!(windows),
            };
            let kind = match entry.file_type() {
                Ok(kind) => kind,
                Err(_) => return cfg!(windows),
            };
            if kind.is_symlink() {
                continue;
            }
            if kind.is_dir() {
                stack.push(entry.path());
                continue;
            }
            if !kind.is_file() {
                continue;
            }
            #[cfg(windows)]
            {
                match ffi::hard_link_count(&entry.path()) {
                    Some(count) if count > 1 => return true,
                    Some(_) => {}
                    None => return true,
                }
            }
            #[cfg(not(windows))]
            {
                use std::os::unix::fs::MetadataExt;
                match entry.metadata() {
                    Ok(meta) if meta.nlink() > 1 => return true,
                    Ok(_) => {}
                    Err(_) => return true,
                }
            }
        }
    }
    false
}

pub fn precheck(source: &Path, target_root: &Path) -> PrecheckReport {
    let mut issues = Vec::new();
    let admission = crate::safety::evaluate_path(source);
    if !admission.allowed_for_new_migration {
        issues.push(PrecheckIssue::AdmissionDenied(admission.reason_code));
    }
    let (source_files, source_size) = if source.is_dir() {
        measure(source)
    } else {
        (0, 0)
    };

    if !source.exists() {
        issues.push(PrecheckIssue::SourceMissing);
    } else if !source.is_dir() {
        issues.push(PrecheckIssue::SourceNotDirectory);
    } else if let Ok(m) = std::fs::symlink_metadata(source) {
        if is_reparse(&m) {
            issues.push(PrecheckIssue::SourceIsReparsePoint);
        }
    }

    if !target_root.exists() {
        issues.push(PrecheckIssue::TargetMissing);
    } else if !target_root.is_dir() {
        issues.push(PrecheckIssue::TargetNotDirectory);
    }

    let same_vol = match (volume_root(source), volume_root(target_root)) {
        (Some(a), Some(b)) => a
            .to_string_lossy()
            .eq_ignore_ascii_case(&b.to_string_lossy()),
        _ => false,
    };
    if source.exists() && target_root.exists() && same_vol {
        issues.push(PrecheckIssue::SameVolume);
    }

    // Overlap: moving a folder into its own subtree would recurse forever.
    // Normalize separators and `..` components so mixed slashes cannot bypass detection.
    if source.exists() {
        let norm = |p: &Path| -> String {
            let mut out = PathBuf::new();
            for c in p.components() {
                match c {
                    std::path::Component::CurDir => {}
                    std::path::Component::ParentDir => {
                        out.pop();
                    }
                    other => out.push(other.as_os_str()),
                }
            }
            out.to_string_lossy()
                .replace('/', "\\")
                .trim_end_matches('\\')
                .to_lowercase()
        };
        let s = norm(source);
        let t = norm(target_root);
        let t_prefix = format!("{t}\\");
        let s_prefix = format!("{s}\\");
        if s == t || s.starts_with(&t_prefix) || t.starts_with(&s_prefix) {
            issues.push(PrecheckIssue::PathsOverlap);
        }
    }

    let target_dir = target_root.join(
        source
            .file_name()
            .unwrap_or(std::ffi::OsStr::new("migrated")),
    );
    if target_dir.exists() {
        issues.push(PrecheckIssue::TargetAlreadyExists);
    }

    let target_free = if target_root.exists() {
        cfg_free_space(target_root)
    } else {
        None
    };
    if let Some(free) = target_free {
        let needed = source_size
            .saturating_add(source_size / 10)
            .saturating_add(1 << 30);
        if free < needed {
            issues.push(PrecheckIssue::InsufficientSpace {
                needed,
                available: free,
            });
        }
    }

    if source.is_dir() && !same_vol {
        // Copying breaks hard-link topology: internal links get duplicated and
        // external links lose their relationship to paths outside this tree.
        // Until we can enumerate/recreate NTFS links safely, fail closed.
        if contains_hardlinks(source) {
            issues.push(PrecheckIssue::HardLinksUnsupported);
        }
        let lockers = detect_locking_processes(source);
        if !lockers.is_empty() {
            issues.push(PrecheckIssue::LockedByProcesses(lockers));
        }
    }

    PrecheckReport {
        source_size,
        source_files,
        target_free,
        issues,
    }
}

#[cfg(windows)]
fn cfg_free_space(root: &Path) -> Option<u64> {
    ffi::free_space(root)
}

#[cfg(not(windows))]
fn cfg_free_space(_root: &Path) -> Option<u64> {
    None
}

// ---------------------------------------------------------------------------
// Execute (migrate)
// ---------------------------------------------------------------------------

fn records_path() -> PathBuf {
    app_data_dir().join(RECORDS_FILE)
}

fn load_records() -> Vec<MigrationRecord> {
    std::fs::read(records_path())
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<MigrationRecord>>(&b).ok())
        .unwrap_or_default()
}

fn save_records(records: &[MigrationRecord]) {
    let _ = save_records_checked(records);
}

fn save_records_checked(records: &[MigrationRecord]) -> Result<(), String> {
    let path = records_path();
    ensure_dir(path.parent().unwrap_or(Path::new("."))).map_err(|e| e.to_string())?;
    let tmp = path.with_extension(format!("{}.tmp", uuid_v4_simple()));
    let bytes = serde_json::to_vec_pretty(records).map_err(|e| e.to_string())?;
    use std::io::Write;
    {
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)
            .map_err(|e| e.to_string())?;
        file.write_all(&bytes)
            .and_then(|_| file.sync_all())
            .map_err(|e| e.to_string())?;
    } // Close handle before ReplaceFileW / rename on Windows.
    #[cfg(windows)]
    if path.exists() {
        replace_file_atomic(&tmp, &path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp);
            e.to_string()
        })?;
        return Ok(());
    }
    std::fs::rename(&tmp, &path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

#[cfg(windows)]
fn replace_file_atomic(temp: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut std::ffi::c_void,
            reserved: *mut std::ffi::c_void,
        ) -> i32;
    }
    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str()
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    let destination_w = wide(destination);
    let temp_w = wide(temp);
    let ok = unsafe {
        ReplaceFileW(
            destination_w.as_ptr(),
            temp_w.as_ptr(),
            std::ptr::null(),
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if ok == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn uuid_v4_simple() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    )
}

/// Runs the full migration transaction. Returns the persisted record on success.
pub fn execute(
    source: &Path,
    target_root: &Path,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(MigProgress),
) -> Result<MigrationRecord, MigrationError> {
    let mut emit = |phase: MigPhase, fd: u64, bd: u64, ft: u64, bt: u64| {
        on_progress(MigProgress {
            phase,
            files_done: fd,
            bytes_done: bd,
            files_total: ft,
            bytes_total: bt,
        });
    };

    emit(MigPhase::Precheck, 0, 0, 0, 0);
    let pre = precheck(source, target_root);
    if !pre.ok() {
        return Err(MigrationError::Precheck(pre.issues));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(MigrationError::Cancelled);
    }

    let (total_files, total_bytes) = (pre.source_files, pre.source_size);
    emit(
        MigPhase::Measure,
        total_files,
        total_bytes,
        total_files,
        total_bytes,
    );

    let name = source
        .file_name()
        .unwrap_or(std::ffi::OsStr::new("migrated"));
    let target_dir = target_root.join(name);
    let target_ext = extended_path(&target_dir);

    let tx_id = format!(
        "m-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default()
    );
    let mut journal = MigrationRecord {
        id: tx_id,
        source: source.to_string_lossy().to_string(),
        target: target_dir.to_string_lossy().to_string(),
        created_at: chrono::Utc::now().timestamp(),
        size_bytes: total_bytes,
        file_count: total_files,
        status: RecordStatus::Active,
        note: Some("migration transaction in progress".into()),
        stage: TransactionStage::Prepared,
        backup: None,
        recovery_required: false,
        original_bytes: total_bytes,
    };
    let mut records = load_records();
    records.push(journal.clone());
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;

    // --- copy + verify -------------------------------------------------------
    journal.stage = TransactionStage::Copying;
    records.pop();
    records.push(journal.clone());
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;
    emit(MigPhase::Copy, 0, 0, total_files, total_bytes);
    let stats = match copy_tree(source, &target_dir, cancel, |fd, bd| {
        emit(MigPhase::Copy, fd, bd, total_files, total_bytes);
    }) {
        Ok(s) => s,
        Err((_, e)) if e.kind() == std::io::ErrorKind::Interrupted => {
            let _ = std::fs::remove_dir_all(&target_ext);
            journal.stage = TransactionStage::Restored;
            journal.status = RecordStatus::Restored;
            records.pop();
            records.push(journal.clone());
            let _ = save_records_checked(&records);
            return Err(MigrationError::Cancelled);
        }
        Err((_, e)) => {
            let _ = std::fs::remove_dir_all(&target_ext);
            journal.stage = TransactionStage::RecoveryRequired;
            journal.recovery_required = true;
            journal.note = Some(format!("copy failed: {e}"));
            records.pop();
            records.push(journal.clone());
            let _ = save_records_checked(&records);
            return Err(MigrationError::CopyFailed(e.to_string()));
        }
    };

    emit(
        MigPhase::Verify,
        stats.files,
        stats.bytes,
        total_files,
        total_bytes,
    );
    let (v_files, v_bytes) = measure(&target_dir);
    if v_files != stats.files || v_bytes != stats.bytes {
        let _ = std::fs::remove_dir_all(&target_ext);
        journal.stage = TransactionStage::RecoveryRequired;
        journal.recovery_required = true;
        journal.note = Some("copy verification mismatch; inspect journal".into());
        records.pop();
        records.push(journal.clone());
        let _ = save_records_checked(&records);
        return Err(MigrationError::VerifyMismatch {
            expected_files: stats.files,
            got_files: v_files,
            expected_bytes: stats.bytes,
            got_bytes: v_bytes,
        });
    }

    journal.stage = TransactionStage::CopyVerified;
    records.pop();
    records.push(journal.clone());
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;

    // --- atomic swap ----------------------------------------------------------
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(&target_ext);
        journal.stage = TransactionStage::Restored;
        journal.status = RecordStatus::Restored;
        journal.note = Some("cancelled before swap".into());
        records.pop();
        records.push(journal);
        let _ = save_records_checked(&records);
        return Err(MigrationError::Cancelled);
    }
    emit(
        MigPhase::Swap,
        stats.files,
        stats.bytes,
        total_files,
        total_bytes,
    );
    let swap_path = PathBuf::from(format!("{}{SWAP_SUFFIX}", source.to_string_lossy()));
    let swap_ext = extended_path(&swap_path);
    if let Err(e) = std::fs::rename(extended_path(source), &swap_ext) {
        let _ = std::fs::remove_dir_all(&target_ext);
        journal.stage = TransactionStage::Restored;
        journal.status = RecordStatus::Restored;
        journal.note = Some(format!("source locked before swap: {e}"));
        records.pop();
        records.push(journal);
        let _ = save_records_checked(&records);
        return Err(MigrationError::SourceLocked(e.to_string()));
    }

    journal.stage = TransactionStage::SourceRenamed;
    journal.backup = Some(swap_path.to_string_lossy().to_string());
    records.pop();
    records.push(journal.clone());
    if let Err(e) = save_records_checked(&records) {
        // Source is already safe at swap_path; keep the copied target, do not
        // delete either copy when a durable stage update fails.
        return Err(MigrationError::JournalFailed(e));
    }

    // --- link -----------------------------------------------------------------
    emit(
        MigPhase::Link,
        stats.files,
        stats.bytes,
        total_files,
        total_bytes,
    );
    if let Err(e) = create_junction(source, &target_dir) {
        let restored = std::fs::rename(&swap_ext, extended_path(source)).is_ok();
        if restored {
            let _ = std::fs::remove_dir_all(&target_ext);
            journal.stage = TransactionStage::Restored;
            journal.status = RecordStatus::Restored;
        } else {
            journal.stage = TransactionStage::RecoveryRequired;
            journal.recovery_required = true;
            journal.note = Some(format!(
                "link creation and source rollback failed; backup: {}",
                swap_path.display()
            ));
        }
        records.pop();
        records.push(journal.clone());
        let _ = save_records_checked(&records);
        return Err(MigrationError::LinkFailed(e));
    }
    if let Err(e) = verify_junction(source, &target_dir) {
        let unlinked = remove_junction(source, &target_dir).is_ok();
        let restored = unlinked && std::fs::rename(&swap_ext, extended_path(source)).is_ok();
        if restored {
            let _ = std::fs::remove_dir_all(&target_ext);
            journal.stage = TransactionStage::Restored;
            journal.status = RecordStatus::Restored;
        } else {
            journal.stage = TransactionStage::RecoveryRequired;
            journal.recovery_required = true;
            journal.note = Some(format!(
                "junction verification/rollback failed: {e}; backup: {}",
                swap_path.display()
            ));
        }
        records.pop();
        records.push(journal.clone());
        let _ = save_records_checked(&records);
        return Err(MigrationError::LinkFailed(e));
    }

    // --- preserve backup ------------------------------------------------------
    emit(
        MigPhase::Cleanup,
        stats.files,
        stats.bytes,
        total_files,
        total_bytes,
    );
    let mut note = Some(format!(
        "原始数据备份保留于 {}；验证迁移结果后方可手动处理。",
        swap_path.display()
    ));
    journal.stage = TransactionStage::AwaitingVerification;
    journal.backup = Some(swap_path.to_string_lossy().to_string());
    journal.note = note.clone();
    records.pop();
    records.push(journal.clone());
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;
    /* Source backup intentionally remains until explicit user verification. */
    if !swap_path.exists() {
        note = Some("迁移已完成，但原始目录备份未找到；需要检查现场。".into());
        journal.recovery_required = true;
        journal.stage = TransactionStage::RecoveryRequired;
    }
    if stats.skipped_reparse > 0 {
        let extra = format!(
            "{} skipped reparse point(s) inside the source",
            stats.skipped_reparse
        );
        note = Some(match note {
            Some(n) => format!("{n}; {extra}"),
            None => extra,
        });
    }

    let record = MigrationRecord {
        id: journal.id.clone(),
        source: source.to_string_lossy().to_string(),
        target: target_dir.to_string_lossy().to_string(),
        created_at: journal.created_at,
        size_bytes: stats.bytes,
        file_count: stats.files,
        status: RecordStatus::Active,
        note,
        stage: if journal.recovery_required {
            TransactionStage::RecoveryRequired
        } else if swap_path.exists() {
            TransactionStage::AwaitingVerification
        } else {
            TransactionStage::Committed
        },
        backup: swap_path
            .exists()
            .then(|| swap_path.to_string_lossy().to_string()),
        recovery_required: journal.recovery_required,
        original_bytes: total_bytes,
    };
    let mut records = load_records();
    if let Some(existing) = records.iter_mut().find(|r| r.id == journal.id) {
        *existing = record.clone();
    } else {
        records.push(record.clone());
    }
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;

    emit(
        MigPhase::Done,
        stats.files,
        stats.bytes,
        total_files,
        total_bytes,
    );
    Ok(record)
}

// ---------------------------------------------------------------------------
// Records & restore
// ---------------------------------------------------------------------------

/// Loads records, refreshing `Active` ones whose junction/target vanished.
/// Records that stopped during a transaction remain visible and are never auto-deleted.
pub fn list_records() -> Vec<MigrationRecord> {
    let mut records = load_records();
    let mut changed = false;
    for r in records.iter_mut() {
        if r.status != RecordStatus::Active {
            continue;
        }
        let source = Path::new(&r.source);
        let target = Path::new(&r.target);
        let healthy = std::fs::symlink_metadata(source)
            .map(|m| is_reparse(&m))
            .unwrap_or(false)
            && target.is_dir()
            && match (std::fs::canonicalize(source), std::fs::canonicalize(target)) {
                (Ok(a), Ok(b)) => a
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&b.to_string_lossy()),
                _ => false,
            };
        if !healthy {
            r.status = RecordStatus::Invalid;
            changed = true;
        }
    }
    if changed {
        save_records(&records);
    }
    records.sort_by_key(|r| std::cmp::Reverse(r.created_at));
    records
}

/// Reverses a migration: removes the junction, copies the data back to the
/// original path, verifies, then deletes the migrated copy.
pub fn restore_record(
    id: &str,
    cancel: &AtomicBool,
    mut on_progress: impl FnMut(MigProgress),
) -> Result<(), MigrationError> {
    let mut records = load_records();
    let Some(idx) = records.iter().position(|r| r.id == id) else {
        return Err(MigrationError::RecordNotFound);
    };
    if records[idx].status != RecordStatus::Active {
        return Err(MigrationError::RestoreLinkMissing);
    }
    let record = records[idx].clone();
    let source = PathBuf::from(&record.source);
    let target = PathBuf::from(&record.target);

    // Validate the active junction before touching either copy.
    let meta_ok = std::fs::symlink_metadata(&source)
        .map(|m| is_reparse(&m))
        .unwrap_or(false);
    if !meta_ok {
        return Err(MigrationError::RestoreLinkMissing);
    }
    if let Err(e) = verify_junction(&source, &target) {
        return Err(MigrationError::RestoreFailed(format!(
            "junction no longer matches: {e}"
        )));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err(MigrationError::Cancelled);
    }

    // Prefer the retained original backup. It is the only exact source snapshot
    // and can be atomically renamed back without copying or deleting target data.
    if let Some(backup_text) = record.backup.as_deref() {
        let backup = PathBuf::from(backup_text);
        if backup.is_dir() && record.stage == TransactionStage::AwaitingVerification {
            let backup_meta = std::fs::symlink_metadata(&backup)
                .map_err(|e| MigrationError::RestoreFailed(format!("backup inaccessible: {e}")))?;
            if is_reparse(&backup_meta) || !backup_meta.is_dir() {
                return Err(MigrationError::RestoreFailed(
                    "backup identity is not an ordinary directory; kept untouched".into(),
                ));
            }
            remove_junction(&source, &target).map_err(|e| {
                MigrationError::RestoreFailed(format!("could not remove verified junction: {e}"))
            })?;
            match std::fs::rename(extended_path(&backup), extended_path(&source)) {
                Ok(()) => {
                    records[idx].status = RecordStatus::Restored;
                    records[idx].stage = TransactionStage::Restored;
                    records[idx].backup = None;
                    records[idx].recovery_required = false;
                    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;
                    on_progress(MigProgress {
                        phase: MigPhase::Done,
                        files_done: record.file_count,
                        bytes_done: record.original_bytes,
                        files_total: record.file_count,
                        bytes_total: record.original_bytes,
                    });
                    return Ok(());
                }
                Err(e) => {
                    records[idx].stage = TransactionStage::RecoveryRequired;
                    records[idx].recovery_required = true;
                    records[idx].note = Some(format!(
                        "junction removed, backup rename failed; backup retained at {}: {e}",
                        backup.display()
                    ));
                    let _ = save_records_checked(&records);
                    return Err(MigrationError::RestoreFailed(format!(
                        "backup retained at {}: {e}",
                        backup.display()
                    )));
                }
            }
        }
    }

    // No retained backup: copy to a sibling staging directory while the junction
    // and target stay live. Only after count/byte verification do we unlink and
    // atomically rename staging into place. Any failure leaves target reachable.
    let stage = PathBuf::from(format!(
        "{}~wcrestore-{}",
        source.to_string_lossy(),
        uuid_v4_simple()
    ));
    if stage.exists() {
        return Err(MigrationError::RestoreFailed(
            "restore staging path already exists".into(),
        ));
    }
    let (t_files, t_bytes) = measure(&target);
    let stats = match copy_tree(&target, &stage, cancel, |fd, bd| {
        on_progress(MigProgress {
            phase: MigPhase::Copy,
            files_done: fd,
            bytes_done: bd,
            files_total: t_files,
            bytes_total: t_bytes,
        });
    }) {
        Ok(s) => s,
        Err((_, e)) => {
            let _ = std::fs::remove_dir_all(extended_path(&stage));
            return Err(MigrationError::RestoreFailed(format!(
                "staging copy failed; junction/target kept: {e}"
            )));
        }
    };
    let (b_files, b_bytes) = measure(&stage);
    if b_files != stats.files || b_bytes != stats.bytes {
        let _ = std::fs::remove_dir_all(extended_path(&stage));
        return Err(MigrationError::RestoreFailed(
            "staging verification mismatch; junction/target kept".into(),
        ));
    }
    if cancel.load(Ordering::Relaxed) {
        let _ = std::fs::remove_dir_all(extended_path(&stage));
        return Err(MigrationError::Cancelled);
    }
    remove_junction(&source, &target).map_err(|e| {
        MigrationError::RestoreFailed(format!(
            "staging verified but junction removal failed; target kept: {e}"
        ))
    })?;
    if let Err(e) = std::fs::rename(extended_path(&stage), extended_path(&source)) {
        records[idx].stage = TransactionStage::RecoveryRequired;
        records[idx].recovery_required = true;
        records[idx].note = Some(format!(
            "verified restore staging retained at {}: {e}",
            stage.display()
        ));
        let _ = save_records_checked(&records);
        return Err(MigrationError::RestoreFailed(format!(
            "verified staging retained at {}: {e}",
            stage.display()
        )));
    }

    if let Err(e) = std::fs::remove_dir_all(extended_path(&target)) {
        records[idx].stage = TransactionStage::RecoveryRequired;
        records[idx].recovery_required = true;
        records[idx].note = Some(format!(
            "source restored; target copy retained because cleanup failed: {e}"
        ));
        let _ = save_records_checked(&records);
        return Err(MigrationError::RestoreFailed(format!(
            "source restored; target retained: {e}"
        )));
    }
    records[idx].status = RecordStatus::Restored;
    records[idx].stage = TransactionStage::Restored;
    records[idx].recovery_required = false;
    save_records_checked(&records).map_err(MigrationError::JournalFailed)?;
    on_progress(MigProgress {
        phase: MigPhase::Done,
        files_done: stats.files,
        bytes_done: stats.bytes,
        files_total: t_files,
        bytes_total: t_bytes,
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_tree(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("wcleaner_mig_test_{label}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn build_sample(root: &Path) {
        std::fs::create_dir_all(root.join("sub\\deep")).unwrap();
        std::fs::write(root.join("a.txt"), b"alpha").unwrap();
        std::fs::write(root.join("sub\\b.txt"), b"beta!").unwrap();
        std::fs::write(root.join("sub\\deep\\c.bin"), vec![7u8; 1024]).unwrap();
    }

    #[test]
    fn measure_and_copy_round_trip() {
        let dir = temp_tree("copy");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        build_sample(&src);

        let (files, bytes) = measure(&src);
        assert_eq!(files, 3);
        assert_eq!(bytes, 5 + 5 + 1024);

        let report = precheck(&src, &dir);
        assert_eq!(report.source_files, 3);
        assert_eq!(report.source_size, 5 + 5 + 1024);

        let dst = dir.join("dst");
        let cancel = AtomicBool::new(false);
        let stats = copy_tree(&src, &dst, &cancel, |_, _| {}).unwrap();
        assert_eq!(stats.files, 3);
        assert_eq!(stats.bytes, bytes);
        let (vf, vb) = measure(&dst);
        assert_eq!((vf, vb), (files, bytes));
        assert_eq!(
            std::fs::read(dst.join("sub\\deep\\c.bin")).unwrap(),
            vec![7u8; 1024]
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[cfg(windows)]
    #[test]
    fn junction_lifecycle() {
        let dir = temp_tree("junction");
        let target = dir.join("moved");
        std::fs::create_dir_all(&target).unwrap();
        std::fs::write(target.join("x.txt"), b"data").unwrap();

        let link = dir.join("link");
        create_junction(&link, &target).expect("create junction");
        verify_junction(&link, &target).expect("verify junction");
        assert_eq!(std::fs::read(link.join("x.txt")).unwrap(), b"data");

        remove_junction(&link, &target).expect("remove junction");
        assert!(target.is_dir(), "target must survive junction removal");
        assert!(!link.exists());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn legacy_record_defaults_to_committed_stage() {
        let json = r#"{"id":"old","source":"C:\\old","target":"D:\\old","created_at":1,"size_bytes":1,"file_count":1,"status":"Active","note":null}"#;
        let record: MigrationRecord =
            serde_json::from_str(json).expect("legacy format should load");
        assert_eq!(record.stage, TransactionStage::Committed);
        assert!(!record.recovery_required);
    }

    #[cfg(unix)]
    #[test]
    fn hardlink_detector_rejects_external_or_internal_links() {
        let dir = temp_tree("hardlink");
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        let original = src.join("original");
        std::fs::write(&original, b"linked data").unwrap();
        let link = src.join("link");
        std::fs::hard_link(&original, &link).unwrap();
        assert!(contains_hardlinks(&src));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn precheck_flags_missing_inputs() {
        let dir = temp_tree("precheck");
        let report = precheck(&dir.join("nope"), &dir.join("alsonope"));
        assert!(report.issues.contains(&PrecheckIssue::SourceMissing));
        assert!(report.issues.contains(&PrecheckIssue::TargetMissing));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn precheck_flags_same_volume_and_overlap() {
        let dir = temp_tree("overlap");
        let a = dir.join("a");
        let b = dir.join("b");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::create_dir_all(&b).unwrap();
        // Same volume by construction; overlap when target is under source.
        let report = precheck(&a, &a.join("inner"));
        assert!(report.issues.contains(&PrecheckIssue::PathsOverlap));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
