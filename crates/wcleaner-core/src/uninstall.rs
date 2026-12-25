//! Installed-software enumeration & uninstaller launching.
//!
//! Reads the standard Windows "Add/Remove Programs" registry locations and
//! resolves/launches each app's uninstall command. Registry access is
//! Windows-only; on other platforms the enumeration simply returns an empty
//! list so the crate stays buildable everywhere.

use crate::path_expander::PathExpander;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Where an installed app was registered.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum AppScope {
    /// 64-bit machine-wide install (HKLM native view)
    #[default]
    Machine64,
    /// 32-bit machine-wide install (HKLM WOW6432Node view)
    Machine32,
    /// Per-user install (HKCU)
    User,
}

impl AppScope {
    /// Short neutral badge shown in the UI (`x64` / `x86` / `CU`).
    pub fn badge(self) -> &'static str {
        match self {
            Self::Machine64 => "x64",
            Self::Machine32 => "x86",
            Self::User => "CU",
        }
    }

    pub fn badge_for(self, lang: crate::i18n::Lang) -> &'static str {
        match lang {
            crate::i18n::Lang::EnUs => self.badge(),
            crate::i18n::Lang::ZhCn => match self {
                Self::Machine64 => "64位",
                Self::Machine32 => "32位",
                Self::User => "用户",
            },
        }
    }
}

/// One entry of the installed-programs list.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstalledApp {
    /// Stable unique id (scope + registry subkey name).
    pub id: String,
    /// Registry subkey name under the Uninstall keys (empty when unknown).
    pub reg_subkey: String,
    /// The hive the entry was read from (`HKLM` / `HKCU`); used to clean up
    /// the app's own registry keys after uninstalling.
    pub scope_hive: String,
    pub name: String,
    pub version: String,
    pub publisher: String,
    /// Normalized `yyyy-MM-dd` when the registry carried a valid date, else raw/empty.
    pub install_date: String,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    /// Reported size in bytes (0 when the registry does not report one).
    pub size_bytes: u64,
    /// Installed via Windows Installer (MSI).
    pub is_msi: bool,
    /// Windows update / hotfix rather than a regular application.
    pub is_update: bool,
    pub scope: AppScope,
}

impl InstalledApp {
    /// True when any uninstall command is available.
    pub fn has_uninstall_command(&self) -> bool {
        !self.effective_uninstall_string().is_empty()
    }

    /// Prefers the interactive `UninstallString`; falls back to the quiet one
    /// (the GUI always confirms before launching).
    pub fn effective_uninstall_string(&self) -> &str {
        let interactive = self.uninstall_string.trim();
        if !interactive.is_empty() {
            return interactive;
        }
        self.quiet_uninstall_string.trim()
    }

    pub fn reported_size(&self) -> Option<u64> {
        if self.size_bytes > 0 {
            Some(self.size_bytes)
        } else {
            None
        }
    }
}

/// A resolved, ready-to-spawn uninstall command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UninstallCommand {
    pub program: String,
    pub args: Vec<String>,
    /// The original (variable-expanded) command line, for display/confirmation.
    pub display: String,
}

const UNINSTALL_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_SUBKEY_32: &str =
    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// Lists installed applications from the registry uninstall keys.
///
/// Scans the 64-bit and 32-bit machine stores plus the current-user store,
/// skips hidden system components and suppresses only duplicate registry keys
/// within the same scope, preserving distinct install instances.
#[cfg(windows)]
pub fn list_installed_apps() -> Vec<InstalledApp> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    let mut apps: Vec<InstalledApp> = Vec::new();
    let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();

    let kf64 = KEY_READ | KEY_WOW64_64KEY;
    let kf32 = KEY_READ | KEY_WOW64_32KEY;
    let sources = vec![
        (HKEY_LOCAL_MACHINE, kf64, AppScope::Machine64),
        (HKEY_LOCAL_MACHINE, kf32, AppScope::Machine32),
        (HKEY_CURRENT_USER, KEY_READ, AppScope::User),
    ];

    for (root, flags, scope) in sources {
        let root_key = RegKey::predef(root);
        let Ok(base) = root_key.open_subkey_with_flags(UNINSTALL_SUBKEY, flags) else {
            continue;
        };
        for sub_name in base.enum_keys().flatten() {
            let Ok(key) = base.open_subkey_with_flags(&sub_name, flags) else {
                continue;
            };

            let name = read_reg_string(&key, "DisplayName");
            if name.trim().is_empty() {
                continue;
            }
            // SystemComponent = 1 hides the entry from Programs & Features.
            if read_reg_dword(&key, "SystemComponent").unwrap_or(0) == 1 {
                continue;
            }

            let version = read_reg_string(&key, "DisplayVersion");
            // Keep distinct registry entries and install scopes: equal display
            // names/versions can still point to different uninstall targets.
            let dedup_key = format!("{}|{}", scope.badge(), sub_name.to_ascii_lowercase());
            if !seen.insert(dedup_key) {
                continue;
            }

            let estimated_kb = read_reg_dword(&key, "EstimatedSize").unwrap_or(0);
            let is_msi = read_reg_dword(&key, "WindowsInstaller").unwrap_or(0) == 1;
            let release_type = read_reg_string(&key, "ReleaseType");
            let raw_date = read_reg_string(&key, "InstallDate");

            apps.push(InstalledApp {
                id: format!("{}\\{}", scope.badge(), sub_name),
                reg_subkey: sub_name.to_string(),
                scope_hive: match scope {
                    AppScope::User => "HKCU",
                    _ => "HKLM",
                }
                .to_string(),
                name: name.trim().to_string(),
                version: version.trim().to_string(),
                publisher: read_reg_string(&key, "Publisher").trim().to_string(),
                install_date: normalize_install_date(&raw_date),
                install_location: read_reg_string(&key, "InstallLocation").trim().to_string(),
                uninstall_string: read_reg_string(&key, "UninstallString"),
                quiet_uninstall_string: read_reg_string(&key, "QuietUninstallString"),
                size_bytes: u64::from(estimated_kb).saturating_mul(1024),
                is_msi,
                is_update: is_update_entry(&name, &release_type),
                scope,
            });
        }
    }

    apps.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.version.cmp(&b.version))
    });
    apps
}

/// Non-Windows stub: no installed-software information available.
#[cfg(not(windows))]
pub fn list_installed_apps() -> Vec<InstalledApp> {
    Vec::new()
}

#[cfg(windows)]
fn read_reg_string(key: &winreg::RegKey, name: &str) -> String {
    use winreg::enums::RegType;
    match key.get_raw_value(name) {
        Ok(val) if matches!(val.vtype, RegType::REG_SZ | RegType::REG_EXPAND_SZ) => {
            decode_utf16(&val.bytes)
        }
        _ => String::new(),
    }
}

#[cfg(windows)]
fn read_reg_dword(key: &winreg::RegKey, name: &str) -> Option<u32> {
    key.get_value::<u32, _>(name).ok()
}

#[cfg(windows)]
fn decode_utf16(bytes: &[u8]) -> String {
    let units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    String::from_utf16_lossy(&units)
        .trim_end_matches('\0')
        .to_string()
}

// --- Pure helpers (unit-tested, platform independent) ------------------------

/// `20240115` -> `2024-01-15`; anything else is returned unchanged.
pub fn normalize_install_date(raw: &str) -> String {
    let raw = raw.trim();
    let bytes = raw.as_bytes();
    if bytes.len() == 8 && bytes.iter().all(|b| b.is_ascii_digit()) {
        format!("{}-{}-{}", &raw[0..4], &raw[4..6], &raw[6..8])
    } else {
        raw.to_string()
    }
}

/// Heuristic: registry `ReleaseType` (Update/Hotfix/...) or update-style names.
pub fn is_update_entry(name: &str, release_type: &str) -> bool {
    let rt = release_type.trim().to_ascii_lowercase();
    if rt.starts_with("update") || rt.starts_with("hotfix") || rt == "security update" {
        return true;
    }
    let n = name.trim().to_ascii_lowercase();
    n.starts_with("update for ") || n.starts_with("security update") || n.starts_with("kb")
}

/// Splits a Windows command line into (program, remainder) with quote support.
fn split_program_and_args(cmd: &str) -> (String, String) {
    let c = cmd.trim();
    if let Some(rest) = c.strip_prefix('"') {
        if let Some(end) = rest.find('"') {
            return (
                c[1..1 + end].to_string(),
                rest[end + 1..].trim().to_string(),
            );
        }
        return (c[1..].to_string(), String::new());
    }
    match c.find(char::is_whitespace) {
        Some(i) => (c[..i].to_string(), c[i..].trim().to_string()),
        None => (c.to_string(), String::new()),
    }
}

/// Splits the argument remainder of a command line into tokens using the
/// usual quote-grouping rules: whitespace outside double quotes separates
/// tokens, quoted runs are kept intact (grouping quotes removed), so
/// `/INI="C:\Program Files\a.ini"` stays one token. Backslash escape
/// sequences (`\"`) are not modelled — registry uninstall commands do not
/// use them in practice.
fn split_command_args(rest: &str) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for c in rest.chars() {
        match c {
            '"' => {
                has_token = true;
                in_quotes = !in_quotes;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut cur));
                    has_token = false;
                }
            }
            _ => {
                cur.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(cur);
    }
    args
}

/// Repairs an unquoted command line whose program path contains spaces
/// (`C:\Program Files\App\unins.exe /S`). Naive splitting truncates the
/// program at the first space, which both breaks launching and makes orphan
/// scans misreport healthy entries as stale. Tokens are therefore re-joined,
/// shortest first, until the program part names an existing file; the result
/// is re-quoted so downstream splitting keeps it intact. Commands that are
/// already quoted, MSI-based, or whose tokens match no file are returned
/// unchanged.
fn repair_unquoted_program(expanded: &str) -> String {
    let c = expanded.trim();
    if c.is_empty() || c.starts_with('"') || c.to_ascii_lowercase().contains("msiexec") {
        return expanded.to_string();
    }
    let tokens: Vec<&str> = c.split_whitespace().collect();
    // Nothing to repair: a single token, or a program that already exists.
    if tokens.len() < 2 || Path::new(tokens[0]).is_file() {
        return expanded.to_string();
    }
    let last = tokens.len().min(9);
    for end in 2..=last {
        let candidate = tokens[..end].join(" ");
        if Path::new(&candidate).is_file() {
            let mut out = format!("\"{}\"", candidate);
            if end < tokens.len() {
                out.push(' ');
                out.push_str(&tokens[end..].join(" "));
            }
            return out;
        }
    }
    expanded.to_string()
}

/// Extracts the first `{GUID}` product code from an msiexec command line.
fn extract_product_code(cmd: &str) -> Option<String> {
    let start = cmd.find('{')?;
    let end = cmd[start..].find('}')? + start;
    let code = &cmd[start..=end];
    let inner = &code[1..code.len() - 1];
    let parts: Vec<&str> = inner.split('-').collect();
    let valid = parts.len() == 5
        && [8, 4, 4, 4, 12]
            .iter()
            .zip(parts.iter())
            .all(|(expected, part)| {
                part.len() == *expected && part.chars().all(|c| c.is_ascii_hexdigit())
            });
    valid.then(|| code.to_string())
}

/// Resolves a (variable-expanded) uninstall command line into a spawnable
/// command. Handles MSI `/I{GUID}` -> `/X{GUID}` normalization and batch
/// wrappers that need `cmd /C`.
pub fn resolve_uninstall_command(is_msi: bool, expanded_cmd: &str) -> Option<UninstallCommand> {
    let cmd = expanded_cmd.trim();
    if cmd.is_empty() {
        return None;
    }

    // MSI products: always launch `msiexec /X{GUID}` (uninstall mode), even if
    // the registry stored the install-mode `/I{GUID}` form.
    if is_msi || cmd.to_ascii_lowercase().contains("msiexec") {
        if let Some(code) = extract_product_code(cmd) {
            let (_, rest) = split_program_and_args(cmd);
            let mut args = split_command_args(&rest);
            let mut has_product_action = false;
            for arg in &mut args {
                let lower = arg.to_ascii_lowercase();
                if lower.starts_with("/i{") || lower.starts_with("-i{") {
                    arg.replace_range(1..2, "X");
                    has_product_action = true;
                } else if lower.starts_with("/x{") || lower.starts_with("-x{") {
                    has_product_action = true;
                }
            }
            if !has_product_action {
                args.insert(0, format!("/X{}", code));
            }
            return Some(UninstallCommand {
                program: "msiexec.exe".to_string(),
                args,
                display: cmd.to_string(),
            });
        }
        // Never fall through and launch an MSI install/repair command when its
        // product code is malformed or missing.
        return None;
    }

    let (program, rest) = split_program_and_args(cmd);
    if program.is_empty() {
        return None;
    }

    let lower = program.to_ascii_lowercase();
    if lower.ends_with(".bat") || lower.ends_with(".cmd") {
        return Some(UninstallCommand {
            program: "cmd.exe".to_string(),
            args: vec!["/C".to_string(), cmd.to_string()],
            display: cmd.to_string(),
        });
    }

    let mut args = split_command_args(&rest);
    // Normalize a bare msiexec `/I{GUID}` argument even without the flag.
    for a in args.iter_mut() {
        let al = a.to_ascii_lowercase();
        if al.starts_with("/i{") || al.starts_with("-i{") {
            let mut replaced = a.clone();
            replaced.replace_range(1..2, "X");
            *a = replaced;
        }
    }

    Some(UninstallCommand {
        program,
        args,
        display: cmd.to_string(),
    })
}

/// Resolves the uninstall command for an app, expanding `%VAR%` tokens first.
pub fn uninstall_command_for(app: &InstalledApp) -> Option<UninstallCommand> {
    let raw = app.effective_uninstall_string();
    if raw.is_empty() {
        return None;
    }
    let expander = PathExpander::new();
    let expanded = expander.expand_variables(raw);
    let repaired = repair_unquoted_program(&expanded);
    resolve_uninstall_command(app.is_msi, &repaired)
}

/// Outcome of resolving a command's program token to a spawnable file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedProgram {
    /// A concrete existing file.
    Found(PathBuf),
    /// Nothing matching the name could be located on disk.
    Missing(String),
}

/// Resolves the program portion of an uninstall command to an existing file.
///
/// Registry entries often store bare names (`MsiExec.exe /I{GUID}`) or
/// relative paths; handing those to `CreateProcess` as-is fails with the
/// cryptic `os error 2`. Bare names are therefore searched in the app's
/// install location, the standard system directories and PATH; absolute
/// paths are checked for existence up front so stale entries produce a
/// clear "uninstaller not found" error instead.
pub fn resolve_program(program: &str, extra_roots: &[PathBuf]) -> ResolvedProgram {
    let trimmed = program.trim().trim_matches('"');
    if trimmed.is_empty() {
        return ResolvedProgram::Missing(program.to_string());
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return if p.is_file() {
            ResolvedProgram::Found(p.to_path_buf())
        } else {
            ResolvedProgram::Missing(trimmed.to_string())
        };
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    for root in extra_roots {
        candidates.push(root.join(p));
    }
    if !trimmed.contains(|c: char| c == '/' || c == '\\') {
        // Bare executable name: standard system locations, then PATH.
        if let Some(sysroot) = std::env::var_os("SystemRoot") {
            let sr = PathBuf::from(sysroot);
            candidates.push(sr.join("System32").join(p));
            candidates.push(sr.join(p));
        }
        if let Some(path_var) = std::env::var_os("PATH") {
            for dir in std::env::split_paths(&path_var) {
                candidates.push(dir.join(p));
            }
        }
    }
    candidates.push(PathBuf::from(p)); // relative to the current directory
    for c in candidates {
        if c.is_file() {
            return ResolvedProgram::Found(c);
        }
    }
    ResolvedProgram::Missing(trimmed.to_string())
}

/// Launches the app's uninstaller and returns its child-process handle so
/// callers can watch for exit; the uninstaller runs in its own window.
/// `Err` carries a human-readable reason.
pub fn launch_uninstaller(app: &InstalledApp) -> Result<std::process::Child, String> {
    let raw = app.effective_uninstall_string();
    if raw.is_empty() {
        return Err("no uninstall command".to_string());
    }
    // Resolve through the same path used by orphan scans and residual
    // collection (variable expansion + unquoted-path repair) so all three
    // agree on which program an entry points at.
    let cmd =
        uninstall_command_for(app).ok_or_else(|| "unparseable uninstall command".to_string())?;

    // Resolve the program to a concrete file first (see `resolve_program`).
    let extra_roots: Vec<PathBuf> = {
        let loc = app.install_location.trim();
        if loc.is_empty() {
            Vec::new()
        } else {
            vec![PathBuf::from(loc)]
        }
    };
    let program = match resolve_program(&cmd.program, &extra_roots) {
        ResolvedProgram::Found(p) => p,
        ResolvedProgram::Missing(_) => {
            // Show the full registered command, not the (possibly
            // truncated) program token, so the error stays actionable.
            return Err(format!("uninstaller not found: {}", cmd.display));
        }
    };

    let mut command = std::process::Command::new(&program);
    #[cfg(windows)]
    {
        // Batch wrappers (`cmd.exe /C <raw>`) must use `raw_arg` because
        // Rust's `Command::args` escapes inner quotes as `\"`, which cmd.exe
        // does not unescape.
        let is_cmd_c = cmd.program.eq_ignore_ascii_case("cmd.exe")
            && cmd.args.len() == 2
            && cmd.args[0].eq_ignore_ascii_case("/C");
        if is_cmd_c {
            use std::os::windows::process::CommandExt;
            command.arg("/C").raw_arg(&cmd.args[1]);
        } else {
            command.args(&cmd.args);
        }
    }
    #[cfg(not(windows))]
    {
        command.args(&cmd.args);
    }

    // Prefer a sensible working directory: the registered install location,
    // else the uninstaller's own folder (helps uninstallers using relative paths).
    let loc = app.install_location.trim();
    if !loc.is_empty() && Path::new(loc).is_dir() {
        command.current_dir(loc);
    } else if let Some(parent) = program.parent() {
        if parent.is_dir() {
            command.current_dir(parent);
        }
    }

    command.spawn().map_err(|e| match e.raw_os_error() {
        // ERROR_ELEVATION_REQUIRED (740) / ERROR_ACCESS_DENIED (5): the
        // uninstaller needs rights this process lacks (it declares
        // requireAdministrator and WCleaner runs unelevated).
        Some(740) | Some(5) => "this uninstaller requires administrator rights; \
             run WCleaner as administrator and retry"
            .to_string(),
        _ => e.to_string(),
    })
}

// --- Residual cleanup after uninstalling --------------------------------------

/// How deep the cache-root candidate scan recurses (e.g. `%LOCALAPPDATA%` ->
/// `Packages` -> `Family.Name` is two levels).
const CANDIDATE_SCAN_DEPTH: usize = 2;

/// One directory, stray file, registry key, or registry value left behind
/// after uninstalling, with the action that will remove it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ResidualKind {
    /// A leftover directory (install location or a per-app cache folder).
    Directory(PathBuf),
    /// A leftover shortcut (`.lnk`) or startup file pointing to the app.
    File(PathBuf),
    /// A leftover registry key (shown as `HKLM\...` / `HKCU\...`).
    RegistryKey(String),
    /// A leftover registry value (e.g. `Run` / `RunOnce` entry).
    RegistryValue {
        key_path: String,
        value_name: String,
    },
}

/// A scanned leftover plus the outcome of cleaning it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResidualCleanupItem {
    pub kind: ResidualKind,
    /// Short human-readable reason, e.g. `"install directory"` or `"缓存"`.
    pub reason: String,
    /// True when the item was removed successfully.
    pub ok: bool,
}

/// Normalizes a directory path for case-insensitive deduplication, stripping
/// trailing path separators so `C:\Program Files\App\` and
/// `C:\Program Files\App` map to the same key. Drive roots (`c:\`) keep their
/// separator.
pub fn normalize_dir_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let trimmed = raw.trim().trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.ends_with(':') {
        format!("{}\\", trimmed.to_ascii_lowercase())
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Removes a directory recursively, clearing read-only attributes on files and
/// nested directories first so Windows doesn't reject read-only program files.
fn remove_dir_all_clearing_readonly(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => {
            clear_readonly_recursive(path);
        }
        Err(e) => return Err(e),
    }
    match std::fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

fn clear_readonly_recursive(path: &Path) {
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.permissions().readonly() {
        let mut perms = meta.permissions();
        perms.set_readonly(false);
        let _ = std::fs::set_permissions(path, perms);
    }
    if meta.is_dir() {
        if let Ok(rd) = std::fs::read_dir(path) {
            for entry in rd.flatten() {
                clear_readonly_recursive(&entry.path());
            }
        }
    }
}

/// Aggregated outcome of a residual cleanup run.
#[derive(Debug, Clone, Default)]
pub struct ResidualCleanSummary {
    pub cleaned: usize,
    pub failed: usize,
    /// Restorable `.reg` backup written before registry keys were removed.
    pub backup_path: Option<PathBuf>,
    pub items: Vec<ResidualCleanupItem>,
    /// Human-readable error snippets for failed items (bounded).
    pub errors: Vec<String>,
    /// True when at least one failure was caused by missing admin rights.
    pub needs_elevation: bool,
}

/// Returns true if `path` is a drive root, contains `..` traversal, is a reparse point,
/// or points directly to a protected system / user-profile / container directory that
/// must never be recursively wiped as an app residual.
fn is_unsafe_residual_dir(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    if path
        .components()
        .any(|c| matches!(c, std::path::Component::ParentDir))
    {
        return true;
    }
    if let Ok(meta) = std::fs::symlink_metadata(path) {
        if meta.file_type().is_symlink() {
            return true;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
            if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                return true;
            }
        }
    }
    let parts: Vec<String> = path
        .components()
        .filter_map(|c| match c {
            std::path::Component::Normal(n) => Some(n.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        return true;
    }
    let first = parts[0].as_str();
    // Never delete anything inside Windows or system roots, nor container roots themselves.
    if matches!(
        first,
        "windows"
            | "winnt"
            | "$recycle.bin"
            | "system volume information"
            | "recovery"
            | "boot"
            | "efi"
    ) {
        return true;
    }
    // Container roots (`C:\Program Files`, `C:\Program Files (x86)`, `C:\ProgramData`)
    if parts.len() == 1
        && matches!(
            first,
            "program files" | "program files (x86)" | "programdata" | "users"
        )
    {
        return true;
    }
    // User profile root (`C:\Users\<name>`) or primary user folders (`Desktop`, `Documents`, `Downloads`, `AppData`, `AppData\Local|Roaming|LocalLow`).
    if first == "users" {
        if parts.len() <= 2 {
            return true;
        }
        if parts.len() == 3
            && matches!(
                parts[2].as_str(),
                "desktop"
                    | "documents"
                    | "downloads"
                    | "pictures"
                    | "videos"
                    | "music"
                    | "appdata"
                    | "onedrive"
            )
        {
            return true;
        }
        if parts.len() == 4
            && parts[2] == "appdata"
            && matches!(parts[3].as_str(), "local" | "roaming" | "locallow")
        {
            return true;
        }
        if parts.len() == 5
            && parts[2] == "appdata"
            && parts[3] == "local"
            && matches!(parts[4].as_str(), "temp" | "programs" | "packages")
        {
            return true;
        }
    }
    // Also protect WCleaner's own data directory.
    crate::scanner::is_system_critical_path(path)
}

fn is_elevation_error_msg(msg: &str) -> bool {
    let lower = msg.to_ascii_lowercase();
    lower.contains("os error 5")
        || lower.contains("os error 740")
        || lower.contains("access is denied")
        || lower.contains("permission denied")
        || msg.contains("拒绝访问")
}

/// Scans for leftovers belonging to an app after its uninstaller finished.
///
/// Looks at three places, in order:
/// 1. the registered install location and the uninstaller's own folder;
/// 2. per-app cache/config folders under `%LOCALAPPDATA%`, `%APPDATA%`,
///    `%PROGRAMDATA%` and `%TEMP%` whose names look like the app/publisher;
/// 3. the registry uninstall key plus a few known app-specific locations.
///
/// Purely heuristic: results are shown to the user for confirmation before
/// anything is deleted, so over-matching only costs a click.
#[cfg(windows)]
pub fn scan_residuals(app: &InstalledApp) -> Vec<ResidualCleanupItem> {
    let mut seen_dirs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut seen_regs: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut out: Vec<ResidualCleanupItem> = Vec::new();

    let mut push_dir = |p: PathBuf, reason: &str, out: &mut Vec<ResidualCleanupItem>| {
        if is_unsafe_residual_dir(&p) {
            return;
        }
        let norm = normalize_dir_key(&p);
        if p.is_dir() && seen_dirs.insert(norm) {
            out.push(ResidualCleanupItem {
                kind: ResidualKind::Directory(p),
                reason: reason.to_string(),
                ok: false,
            });
        }
    };

    // 1. Directories: install location, then the uninstaller's own folder.
    let loc = app.install_location.trim();
    if !loc.is_empty() {
        push_dir(PathBuf::from(loc), "install", &mut out);
    }
    let expander = PathExpander::new();
    let expanded = expander.expand_variables(app.effective_uninstall_string());
    if !expanded.trim().is_empty() {
        let repaired = repair_unquoted_program(&expanded);
        let (program, _) = split_program_and_args(&repaired);
        let program = program.trim_matches('"');
        if Path::new(program).is_absolute() {
            if let Some(parent) = Path::new(program).parent() {
                if !is_unsafe_residual_dir(parent) {
                    push_dir(parent.to_path_buf(), "install", &mut out);
                }
            }
        }
    }

    // 2. Cache/config/data folders keyed by app or publisher name (incl. LocalLow).
    let candidates = cache_candidate_names(app);
    for root in cache_root_dirs() {
        collect_matching_dirs(
            &root,
            &candidates,
            CANDIDATE_SCAN_DEPTH,
            &mut out,
            &mut seen_dirs,
        );
    }

    // Also collect known install-dir roots so we can cross-check registry values,
    // services, App Paths, and shortcuts accurately.
    let mut install_roots: Vec<String> = Vec::new();
    for item in &out {
        if let ResidualKind::Directory(p) = &item.kind {
            if item.reason == "install" {
                install_roots.push(normalize_dir_key(p));
            }
        }
    }
    if !loc.is_empty() {
        let loc_norm = normalize_dir_key(Path::new(&expander.expand_variables(loc)));
        if !loc_norm.is_empty() && !install_roots.contains(&loc_norm) {
            install_roots.push(loc_norm);
        }
    }

    // 3. Registry: Uninstall keys (correct WOW6432Node path, checking both 64/32-bit
    //    views + HKCU), app-specific Software keys, App Paths, Run/RunOnce values,
    //    and leftover Services pointing into the uninstalled install directory.
    let mut seen_reg_vals: std::collections::HashSet<String> = std::collections::HashSet::new();
    if !app.reg_subkey.is_empty() {
        let primary_base = match app.scope {
            AppScope::Machine64 => format!("HKLM\\{}", UNINSTALL_SUBKEY),
            AppScope::Machine32 => format!("HKLM\\{}", UNINSTALL_SUBKEY_32),
            AppScope::User => format!("HKCU\\{}", UNINSTALL_SUBKEY),
        };
        let alt_bases = [
            format!("HKLM\\{}", UNINSTALL_SUBKEY),
            format!("HKLM\\{}", UNINSTALL_SUBKEY_32),
            format!("HKCU\\{}", UNINSTALL_SUBKEY),
        ];
        for base in std::iter::once(primary_base).chain(alt_bases) {
            let path = format!("{}\\{}", base, app.reg_subkey);
            if seen_regs.insert(path.to_ascii_lowercase()) && crate::registry::key_exists(&path) {
                out.push(ResidualCleanupItem {
                    kind: ResidualKind::RegistryKey(path),
                    reason: "registry".to_string(),
                    ok: false,
                });
            }
        }
    }

    scan_app_registry_leftovers(app, &install_roots, &mut seen_regs, &mut seen_reg_vals, &mut out);

    // 4. Stray Start Menu / Desktop / Startup shortcuts pointing to the app.
    scan_shortcut_leftovers(app, &install_roots, &mut out);

    out
}

/// Scans app-owned `Software\<Vendor>\<App>` / `Software\<App>` keys,
/// `App Paths`, `Run`/`RunOnce` startup values, and leftover Windows Services
/// pointing inside the uninstalled app's install directory.
#[cfg(windows)]
fn scan_app_registry_leftovers(
    app: &InstalledApp,
    install_roots: &[String],
    seen_regs: &mut std::collections::HashSet<String>,
    seen_reg_vals: &mut std::collections::HashSet<String>,
    out: &mut Vec<ResidualCleanupItem>,
) {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    let mut pending_vals: Vec<ResidualCleanupItem> = Vec::new();
    let mut push_reg_key = |path: String, reason: &str| {
        if seen_regs.insert(path.to_ascii_lowercase()) && crate::registry::key_exists(&path) {
            out.push(ResidualCleanupItem {
                kind: ResidualKind::RegistryKey(path),
                reason: reason.to_string(),
                ok: false,
            });
        }
    };

    // (a) Software\<Publisher>\<App> and exact Software\<App> (never wiping shared vendor keys).
    let app_clean = app
        .name
        .split(['(', '['])
        .next()
        .unwrap_or(&app.name)
        .trim();
    let app_safe = app_clean.len() >= 4
        && !matches!(
            app_clean.to_ascii_lowercase().as_str(),
            "microsoft" | "windows" | "google" | "apple" | "adobe" | "tencent" | "system" | "software"
        )
        && !app_clean.contains('\\');
    let pub_clean = app.publisher.split(',').next().unwrap_or(&app.publisher).trim();
    let pub_safe = pub_clean.len() >= 3
        && !matches!(pub_clean.to_ascii_lowercase().as_str(), "microsoft" | "microsoft corporation")
        && !pub_clean.contains('\\');

    if app_safe && !app.is_update {
        for base in [
            "HKCU\\Software",
            "HKLM\\SOFTWARE",
            "HKLM\\SOFTWARE\\WOW6432Node",
        ] {
            if pub_safe {
                push_reg_key(format!("{}\\{}\\{}", base, pub_clean, app_clean), "registry");
            }
            push_reg_key(format!("{}\\{}", base, app_clean), "registry");
        }
    }

    if install_roots.is_empty() {
        return;
    }

    let expander = PathExpander::new();
    let points_to_app = |raw: &str| -> bool {
        let Some(p) = orphan::extract_reg_exe_path(raw, &expander) else {
            return false;
        };
        install_roots.iter().any(|root| path_within(&p, root))
    };

    let kf64 = KEY_READ | KEY_WOW64_64KEY;
    let kf32 = KEY_READ | KEY_WOW64_32KEY;

    // (b) App Paths keys pointing into install directory.
    const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    for (root, flags, prefix) in [
        (HKEY_CURRENT_USER, KEY_READ, format!("HKCU\\{}", APP_PATHS)),
        (HKEY_LOCAL_MACHINE, kf64, format!("HKLM\\{}", APP_PATHS)),
        (
            HKEY_LOCAL_MACHINE,
            kf32,
            format!("HKLM\\SOFTWARE\\WOW6432Node\\Microsoft\\Windows\\CurrentVersion\\App Paths"),
        ),
    ] {
        let Ok(base) = RegKey::predef(root).open_subkey_with_flags(APP_PATHS, flags) else {
            continue;
        };
        for sub_name in base.enum_keys().flatten() {
            let Ok(k) = base.open_subkey_with_flags(&sub_name, flags) else {
                continue;
            };
            let exe = read_reg_string(&k, "");
            let pval = read_reg_string(&k, "Path");
            if points_to_app(&exe) || points_to_app(&pval) {
                push_reg_key(format!("{}\\{}", prefix, sub_name), "registry");
            }
        }
    }

    // (c) Run / RunOnce auto-start values pointing into install directory.
    for sub in [
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
    ] {
        for (root, flags, hive_lbl, reg_sub) in [
            (HKEY_CURRENT_USER, KEY_READ, "HKCU", sub),
            (HKEY_LOCAL_MACHINE, kf64, "HKLM", sub),
            (
                HKEY_LOCAL_MACHINE,
                kf32,
                "HKLM",
                if sub.ends_with("Run") {
                    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"
                } else {
                    r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce"
                },
            ),
        ] {
            let Ok(k) = RegKey::predef(root).open_subkey_with_flags(sub, flags) else {
                continue;
            };
            let key_path = format!("{}\\{}", hive_lbl, reg_sub);
            for (val_name, val) in k.enum_values().flatten() {
                if val.vtype == winreg::enums::RegType::REG_SZ
                    || val.vtype == winreg::enums::RegType::REG_EXPAND_SZ
                {
                    let cmd = decode_utf16(&val.bytes);
                    if points_to_app(&cmd) {
                        let dedup = format!("{}|{}", key_path, val_name).to_ascii_lowercase();
                        if seen_reg_vals.insert(dedup) {
                            pending_vals.push(ResidualCleanupItem {
                                kind: ResidualKind::RegistryValue {
                                    key_path: key_path.clone(),
                                    value_name: val_name,
                                },
                                reason: "startup".to_string(),
                                ok: false,
                            });
                        }
                    }
                }
            }
        }
    }

    // (d) Leftover Windows Services whose ImagePath points into install directory.
    if let Ok(services) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ)
    {
        for svc_name in services.enum_keys().flatten() {
            let Ok(sk) = services.open_subkey_with_flags(&svc_name, KEY_READ) else {
                continue;
            };
            let image = read_reg_string(&sk, "ImagePath");
            if points_to_app(&image) {
                push_reg_key(
                    format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{}", svc_name),
                    "service",
                );
            }
        }
    }
    out.extend(pending_vals);
}

/// Scans Desktop, Start Menu, and Startup folders for `.lnk` shortcuts whose
/// name matches the uninstalled app (or target lives inside `install_roots`).
#[cfg(windows)]
fn scan_shortcut_leftovers(
    app: &InstalledApp,
    install_roots: &[String],
    out: &mut Vec<ResidualCleanupItem>,
) {
    let mut dirs_to_check: Vec<PathBuf> = Vec::new();
    if let Some(d) = dirs::desktop_dir() {
        dirs_to_check.push(d);
    }
    if let Some(p) = std::env::var_os("PUBLIC") {
        dirs_to_check.push(PathBuf::from(p).join("Desktop"));
    }
    if let Some(appdata) = dirs::config_dir() {
        dirs_to_check.push(
            appdata
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        dirs_to_check.push(
            PathBuf::from(pd)
                .join("Microsoft")
                .join("Windows")
                .join("Start Menu")
                .join("Programs"),
        );
    }

    let app_lower = app
        .name
        .split(['(', '['])
        .next()
        .unwrap_or(&app.name)
        .trim()
        .to_ascii_lowercase();
    if app_lower.len() < 4 && install_roots.is_empty() {
        return;
    }

    let mut seen_files: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut stack: Vec<(PathBuf, usize)> = dirs_to_check.into_iter().map(|d| (d, 0)).collect();
    while let Some((cur, depth)) = stack.pop() {
        if depth > 2 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let is_lnk = p
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));
            if !is_lnk {
                continue;
            }
            let stem = p
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let name_match = app_lower.len() >= 4 && stem == app_lower;
            if name_match {
                let key = normalize_dir_key(&p);
                if seen_files.insert(key) {
                    out.push(ResidualCleanupItem {
                        kind: ResidualKind::File(p),
                        reason: "shortcut".to_string(),
                        ok: false,
                    });
                }
            }
        }
    }
}

/// Non-Windows stub: no residuals detectable.
#[cfg(not(windows))]
pub fn scan_residuals(_app: &InstalledApp) -> Vec<ResidualCleanupItem> {
    Vec::new()
}

/// Removes scanned residuals. Directories are deleted recursively; registry
/// keys are removed with a restorable `.reg` backup written first (the same
/// safety rule as the registry cleaner). Returns the per-item outcome.
pub fn clean_residuals(items: &mut [ResidualCleanupItem]) -> ResidualCleanSummary {
    let mut summary = ResidualCleanSummary::default();
    if items.is_empty() {
        return summary;
    }

    // Write a restorable .reg backup before deleting any registry key. If the
    // backup cannot be created, registry keys are NOT deleted (same safety
    // rule as the registry cleaner: never delete what cannot be restored).
    #[cfg(windows)]
    let backup_path = {
        let reg_items: Vec<String> = items
            .iter()
            .filter_map(|i| match &i.kind {
                ResidualKind::RegistryKey(p) => Some(p.clone()),
                ResidualKind::RegistryValue { key_path, .. } => Some(key_path.clone()),
                _ => None,
            })
            .collect();
        let refs: Vec<&String> = reg_items.iter().collect();
        write_residual_reg_backup(&refs)
    };

    for item in items.iter_mut() {
        let (label, result) = match &item.kind {
            ResidualKind::Directory(path) => {
                // Safety: never wipe drive roots, Windows, Program Files, user roots, or reparse points.
                let protected = is_unsafe_residual_dir(path);
                let res = if protected {
                    Err((false, "受保护的系统路径".to_string()))
                } else {
                    remove_dir_all_clearing_readonly(path)
                        .map(|_| ())
                        .map_err(|e| {
                            let elev = e.kind() == std::io::ErrorKind::PermissionDenied
                                || matches!(e.raw_os_error(), Some(5) | Some(740));
                            (elev, e.to_string())
                        })
                };
                (path.to_string_lossy().to_string(), res)
            }
            ResidualKind::File(path) => {
                let protected = path.parent().is_none()
                    || path
                        .components()
                        .any(|c| matches!(c, std::path::Component::ParentDir))
                    || crate::scanner::is_system_critical_path(path);
                let res = if protected {
                    Err((false, "受保护的系统路径".to_string()))
                } else {
                    let remove_res = std::fs::remove_file(path).or_else(|e| {
                        if e.kind() == std::io::ErrorKind::PermissionDenied {
                            clear_readonly_recursive(path);
                            std::fs::remove_file(path)
                        } else {
                            Err(e)
                        }
                    });
                    match remove_res {
                        Ok(()) => Ok(()),
                        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                        Err(e) => {
                            let elev = e.kind() == std::io::ErrorKind::PermissionDenied
                                || matches!(e.raw_os_error(), Some(5) | Some(740));
                            Err((elev, e.to_string()))
                        }
                    }
                };
                (path.to_string_lossy().to_string(), res)
            }
            ResidualKind::RegistryKey(path) => {
                #[cfg(windows)]
                let res = {
                    if backup_path.is_none() {
                        Err((false, "注册表备份失败，已跳过删除".to_string()))
                    } else {
                        crate::registry::delete_key_tree(path)
                            .map(|_| ())
                            .map_err(|e| {
                                let msg = e.to_string();
                                let elev = is_elevation_error_msg(&msg);
                                (elev, msg)
                            })
                    }
                };
                #[cfg(not(windows))]
                let res: Result<(), (bool, String)> = {
                    let _ = path;
                    Ok(())
                };
                (path.clone(), res)
            }
            ResidualKind::RegistryValue {
                key_path,
                value_name,
            } => {
                #[cfg(windows)]
                let res = {
                    if backup_path.is_none() {
                        Err((false, "注册表备份失败，已跳过删除".to_string()))
                    } else {
                        crate::registry::delete_value(key_path, value_name)
                            .map(|_| ())
                            .map_err(|e| {
                                let msg = e.to_string();
                                let elev = is_elevation_error_msg(&msg);
                                (elev, msg)
                            })
                    }
                };
                #[cfg(not(windows))]
                let res: Result<(), (bool, String)> = {
                    let _ = (key_path, value_name);
                    Ok(())
                };
                (format!("{}\\{}", key_path, value_name), res)
            }
        };
        match result {
            Ok(()) => {
                item.ok = true;
                summary.cleaned += 1;
            }
            Err((elev, msg)) => {
                summary.failed += 1;
                if elev {
                    summary.needs_elevation = true;
                }
                if summary.errors.len() < 4 {
                    summary.errors.push(format!("{label}: {msg}"));
                }
            }
        }
        summary.items.push(item.clone());
    }

    #[cfg(windows)]
    {
        summary.backup_path = backup_path;
    }

    summary
}

/// Writes a restorable `.reg` backup of the given keys; returns the file path.
#[cfg(windows)]
fn write_residual_reg_backup(paths: &[&String]) -> Option<PathBuf> {
    use winreg::enums::*;

    if paths.is_empty() {
        return None;
    }
    let backup_dir = crate::app_data_dir().join("reg_backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let reg_file = backup_dir.join(format!("uninstall_residuals_{}.reg", ts));

    let mut content = String::from("Windows Registry Editor Version 5.00\n\n");
    content.push_str(&format!(
        "; WCleaner uninstall residual backup\n; Generated: {}\n; Items: {}\n\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        paths.len()
    ));

    let mut any = false;
    for path in paths {
        let Some(hive) = hive_alias(path) else {
            continue;
        };
        // Strip either short (`HKLM\`) or full (`HKEY_LOCAL_MACHINE\`) hive prefix case-insensitively.
        let Some((_, sub)) = path.split_once('\\') else {
            continue;
        };
        if sub.is_empty() {
            continue;
        }
        let Some((root, label)) = crate::reg_cleaner::hive_to_reg(hive) else {
            continue;
        };
        let root_key = winreg::RegKey::predef(root);
        if root_key.open_subkey_with_flags(sub, KEY_READ).is_err() {
            continue;
        }
        let mut section = String::new();
        crate::reg_cleaner::export_subkey_tree(label, sub, root, &mut section, 0);
        if !section.is_empty() {
            content.push_str(&section);
            content.push('\n');
            any = true;
        }
    }
    if !any {
        return None;
    }
    // Write UTF-16LE with BOM + CRLF so Windows regedit.exe restores non-ASCII paths losslessly.
    let mut bytes: Vec<u8> = Vec::with_capacity(2 + content.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    let normalized = content.replace("\r\n", "\n").replace('\n', "\r\n");
    for unit in normalized.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    match std::fs::write(&reg_file, bytes) {
        Ok(()) => Some(reg_file),
        Err(_) => None,
    }
}

/// `"HKLM\\..."` / `"HKCU\\..."` -> the alias portion.
fn hive_alias(path: &str) -> Option<&'static str> {
    let upper = path.to_ascii_uppercase();
    if upper.starts_with("HKLM\\") || upper.starts_with("HKEY_LOCAL_MACHINE\\") {
        Some("HKLM")
    } else if upper.starts_with("HKCU\\") || upper.starts_with("HKEY_CURRENT_USER\\") {
        Some("HKCU")
    } else {
        None
    }
}

/// Root folders per-app leftovers live in (cache/config locations).
#[cfg(windows)]
fn cache_root_dirs() -> Vec<PathBuf> {
    let mut roots: Vec<PathBuf> = Vec::new();
    if let Some(d) = dirs::data_local_dir() {
        if let Some(parent) = d.parent() {
            let local_low = parent.join("LocalLow");
            if local_low.is_dir() {
                roots.push(local_low);
            }
        }
        roots.push(d);
    }
    if let Some(d) = dirs::config_dir() {
        roots.push(d);
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        roots.push(PathBuf::from(pd));
    }
    let temp = std::env::temp_dir();
    if temp.is_dir() {
        roots.push(temp);
    }
    roots
}

/// Names (lowercased) that identify app-specific cache/config folders:
/// the product name, its publisher, and a few normalized variants.
fn cache_candidate_names(app: &InstalledApp) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let mut push = |s: &str| {
        let t = s.trim().to_ascii_lowercase();
        if t.len() >= 3 && !names.contains(&t) {
            names.push(t);
        }
    };
    push(&app.name);
    push(&app.publisher);
    // Publisher without legal suffixes ("Google, Inc." -> "google")
    if let Some(comma) = app.publisher.find(',') {
        push(&app.publisher[..comma]);
    }
    // Product name without version-ish or parenthesized suffixes.
    let base = app
        .name
        .split(['(', '['])
        .next()
        .unwrap_or(&app.name)
        .trim();
    push(base);
    // Significant words of multi-word names ("Mozilla Firefox" -> "mozilla")
    // and of the publisher ("Google LLC" -> "google"). Skipped for updates,
    // whose names share generic words, and for legal/stop words that would
    // over-match unrelated folders.
    if !app.is_update {
        for w in app
            .name
            .split_whitespace()
            .chain(app.publisher.split_whitespace())
        {
            let lw = w.to_ascii_lowercase();
            if w.chars().any(|c| c.is_alphabetic())
                && lw.len() >= 4
                && !CANDIDATE_STOPWORDS.contains(&lw.as_str())
            {
                push(w);
            }
        }
    }
    names
}

/// Words that must never become folder-matching candidates on their own.
const CANDIDATE_STOPWORDS: &[&str] = &[
    "inc",
    "llc",
    "ltd",
    "corp",
    "corporation",
    "company",
    "gmbh",
    "ag",
    "software",
    "technologies",
    "technology",
    "systems",
    "system",
    "international",
    "update",
    "security",
    "version",
    "the",
    "and",
    "for",
];

/// Recursively (bounded depth) collects directories whose name contains one of
/// the candidate tokens. Never descends into unrelated deep trees once a match
/// is found deeper down: matched dirs are recorded but traversal continues so
/// nested per-user folders (e.g. `%LOCALAPPDATA%\Packages\Vendor\App`) match.
#[cfg(windows)]
fn collect_matching_dirs(
    root: &Path,
    candidates: &[String],
    depth: usize,
    out: &mut Vec<ResidualCleanupItem>,
    seen: &mut std::collections::HashSet<String>,
) {
    let Ok(entries) = std::fs::read_dir(root) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let lower = name.to_ascii_lowercase();
        // Vendor containers: never report and never descend — a publisher
        // match here would sweep up every other product of that vendor.
        if matches!(lower.as_str(), "microsoft" | "publishers") {
            continue;
        }
        // `Temp` and `Packages` are containers, not leftovers: descend into
        // them, but never report the container directory itself.
        if matches!(lower.as_str(), "temp" | "packages") {
            if depth > 0 {
                collect_matching_dirs(&path, candidates, depth - 1, out, seen);
            }
            continue;
        }
        let matched = candidates.iter().any(|c| lower.contains(c.as_str()));
        if matched {
            let norm = normalize_dir_key(&path);
            if seen.insert(norm) {
                out.push(ResidualCleanupItem {
                    kind: ResidualKind::Directory(path),
                    reason: "cache".to_string(),
                    ok: false,
                });
            }
            // A matched folder is reported whole; do not delete-scan inside.
            continue;
        }
        if depth > 0 {
            collect_matching_dirs(&path, candidates, depth - 1, out, seen);
        }
    }
}

// --- Orphaned leftover detection (system-wide) --------------------------------

/// Which kind of orphan a detected leftover is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OrphanKind {
    /// A registry uninstall entry whose program files no longer exist.
    StaleEntry,
    /// A program folder on disk that belongs to no installed app.
    OrphanDir,
}

/// One orphan leftover found by the system-wide scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrphanItem {
    pub kind: OrphanKind,
    /// Display name: the app name (stale entry) or the folder name.
    pub label: String,
    /// Detail: the missing path (stale entry) or the full folder path.
    pub detail: String,
    /// `"HKLM\..."` / `"HKCU\..."` registry path of a stale entry.
    pub reg_path: Option<String>,
    /// Filesystem path of an orphan directory.
    pub dir_path: Option<PathBuf>,
    /// Approximate size in bytes (for `OrphanDir`).
    pub size_bytes: u64,
    /// Last modified date `yyyy-MM-dd` (for `OrphanDir`).
    pub modified: String,
}

#[cfg(windows)]
fn dir_size_and_modified(dir: &Path) -> (u64, String) {
    let mut size = 0u64;
    let mut latest: Option<std::time::SystemTime> = None;
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    while let Some((cur, depth)) = stack.pop() {
        if depth > 4 {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&cur) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&p) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if let Ok(mt) = meta.modified() {
                if latest.is_none_or(|prev| mt > prev) {
                    latest = Some(mt);
                }
            }
            if meta.is_dir() {
                stack.push((p, depth + 1));
            } else if meta.is_file() {
                size = size.saturating_add(meta.len());
            }
        }
    }
    let modified = latest
        .map(|t| {
            let dt: chrono::DateTime<chrono::Local> = t.into();
            dt.format("%Y-%m-%d").to_string()
        })
        .unwrap_or_default();
    (size, modified)
}

/// Aggregated outcome of an orphan cleanup run.
#[derive(Debug, Clone, Default)]
pub struct OrphanCleanSummary {
    pub dirs_cleaned: usize,
    pub dirs_failed: usize,
    pub reg_cleaned: usize,
    pub reg_failed: usize,
    /// True when at least one failure was caused by missing admin rights.
    pub needs_elevation: bool,
    /// Items that failed to delete (e.g. so an elevated relaunch can retry them).
    pub failed_items: Vec<OrphanItem>,
    /// Restorable `.reg` backup written before registry keys were removed.
    pub backup_path: Option<PathBuf>,
}

/// True when `path` is `parent` itself or sits inside it (string-wise,
/// separator-aware, so `App` does not match `Apple`). Trailing separators are
/// ignored on both sides.
fn path_within(path: &str, parent: &str) -> bool {
    let p = path.trim_end_matches(['\\', '/']);
    let par = parent.trim_end_matches(['\\', '/']);
    if p.is_empty() || par.is_empty() {
        return false;
    }
    if p == par {
        return true;
    }
    if let Some(rest) = p.strip_prefix(par) {
        return rest.starts_with('\\') || rest.starts_with('/');
    }
    false
}

#[cfg(windows)]
mod orphan {
    use super::*;

    /// Builds the `"HKLM\..."` / `"HKCU\..."` path of an app's uninstall key.
    pub fn reg_path(app: &InstalledApp) -> Option<String> {
        if app.reg_subkey.is_empty() {
            return None;
        }
        let base = match app.scope {
            AppScope::Machine32 => format!("HKLM\\{}", UNINSTALL_SUBKEY_32),
            AppScope::Machine64 => format!("HKLM\\{}", UNINSTALL_SUBKEY),
            AppScope::User => format!("HKCU\\{}", UNINSTALL_SUBKEY),
        };
        Some(format!("{}\\{}", base, app.reg_subkey))
    }

    /// True when an entry's registered files are all missing: it has at
    /// least one absolute path to check (install location or uninstaller)
    /// and none of them exists any more.
    pub fn entry_is_stale(app: &InstalledApp, exists: &dyn Fn(&Path) -> bool) -> bool {
        let mut checked = false;
        let loc = app.install_location.trim();
        if !loc.is_empty() && Path::new(loc).is_absolute() {
            checked = true;
            if exists(Path::new(loc)) {
                return false;
            }
        }
        if let Some(cmd) = uninstall_command_for(app) {
            let prog = cmd.program.trim_matches('"');
            if Path::new(prog).is_absolute() {
                checked = true;
                if exists(Path::new(prog)) {
                    return false;
                }
            }
        }
        checked
    }

    /// Folders that are never orphans: shared components and vendor
    /// containers whose contents belong to many products.
    pub const CONTAINER_DIRS: &[&str] = &[
        "common files",
        "internet explorer",
        "modifiablewindowsapps",
        "windowspowershell",
        "windows defender",
        "windows defender advanced threat protection",
        "windows mail",
        "windows media player",
        "windows nt",
        "windows photo viewer",
        "windows security",
        "windows sidebar",
        "windowsapps",
        "uninstall information",
        "msbuild",
        "reference assemblies",
        "difx",
        "microsoft.net",
        "package cache",
        "dotnet",
        "microsoft",
    ];

    /// Lowercased alphanumeric-only form used for fuzzy folder/app matching.
    fn normalize_name(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .collect::<String>()
            .to_ascii_lowercase()
    }

    /// Evidence collected from the system that proves a program directory is
    /// still registered, installed as a service/driver, or currently running.
    pub struct KnownActivePaths {
        /// Normalized absolute file or directory paths (lowercased, `/` -> `\`).
        pub paths: Vec<String>,
        /// Normalized alphanumeric display/publisher names (`len >= 4`).
        pub names: Vec<String>,
    }

    impl KnownActivePaths {
        pub fn from_apps(apps: &[InstalledApp]) -> Self {
            let mut paths = Vec::new();
            let mut names = Vec::new();
            let expander = PathExpander::new();
            for app in apps {
                let loc = app.install_location.trim();
                if !loc.is_empty() {
                    let expanded = expander.expand_variables(loc);
                    paths.push(normalize_dir_key(Path::new(&expanded)));
                }
                for cmd_raw in [
                    app.uninstall_string.trim(),
                    app.quiet_uninstall_string.trim(),
                ] {
                    if let Some(p) = extract_reg_exe_path(cmd_raw, &expander) {
                        paths.push(p);
                    }
                }
                let app_norm = normalize_name(&app.name);
                if app_norm.len() >= 4 {
                    names.push(app_norm);
                }
                let pub_norm = normalize_name(&app.publisher);
                if pub_norm.len() >= 4 {
                    names.push(pub_norm);
                }
                // Significant vendor/product tokens (e.g. "Sangfor Technologies" -> "sangfor").
                for tok in app
                    .publisher
                    .split(|c: char| !c.is_alphanumeric())
                    .chain(app.name.split(|c: char| !c.is_alphanumeric()))
                {
                    let lt = tok.to_ascii_lowercase();
                    if lt.len() >= 4 && !CANDIDATE_STOPWORDS.contains(&lt.as_str()) {
                        names.push(lt);
                    }
                }
            }
            paths.sort();
            paths.dedup();
            names.sort();
            names.dedup();
            Self { paths, names }
        }
    }

    /// Extracts an absolute Windows path from a registry command, icon path,
    /// or service `ImagePath` string (handling quotes, `\??\`, `,0`, args).
    pub fn extract_reg_exe_path(raw: &str, expander: &PathExpander) -> Option<String> {
        let mut s = raw.trim();
        if s.is_empty() {
            return None;
        }
        if let Some(stripped) = s.strip_prefix(r"\??\") {
            s = stripped;
        }
        let expanded = expander.expand_variables(s);
        let mut candidate = if let Some(rest) = expanded.strip_prefix('"') {
            rest.split('"').next().unwrap_or(rest).trim().to_string()
        } else {
            let trimmed = expanded.trim();
            // Strip icon index like `foo.exe,0`
            let no_icon = match trimmed.rfind(',') {
                Some(idx) if trimmed[idx + 1..].trim().chars().all(|c| c.is_ascii_digit() || c == '-') => {
                    trimmed[..idx].trim()
                }
                _ => trimmed,
            };
            // Truncate after `.exe`/`.sys`/`.dll` if arguments follow unquoted.
            let lower = no_icon.to_ascii_lowercase();
            let mut cut = no_icon.len();
            for ext in [".exe ", ".sys ", ".dll ", ".bat ", ".cmd "] {
                if let Some(pos) = lower.find(ext) {
                    cut = cut.min(pos + 4);
                }
            }
            no_icon[..cut].trim().to_string()
        };
        if candidate.starts_with(r"\SystemRoot\") {
            if let Ok(sr) = std::env::var("SystemRoot") {
                candidate = format!(r"{}\{}", sr.trim_end_matches('\\'), &candidate[12..]);
            }
        }
        let p = Path::new(&candidate);
        if p.is_absolute() {
            Some(normalize_dir_key(p))
        } else {
            None
        }
    }

    /// Collects all registered active paths from:
    /// - Uninstall keys (including hidden `SystemComponent=1` entries & `DisplayIcon`)
    /// - `App Paths` registry keys (HKLM 64/32 + HKCU)
    /// - `Services` & driver `ImagePath` entries (catches `Npcap`, `QCMUDiskSvr`, `Sangfor`, etc.)
    /// - Running process executable paths
    pub fn collect_known_active_paths(apps: &[InstalledApp]) -> KnownActivePaths {
        use winreg::enums::{
            HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
        };
        use winreg::RegKey;

        let mut known = KnownActivePaths::from_apps(apps);
        let expander = PathExpander::new();

        let kf64 = KEY_READ | KEY_WOW64_64KEY;
        let kf32 = KEY_READ | KEY_WOW64_32KEY;

        // 1. All Uninstall entries (including SystemComponent=1) & DisplayIcon.
        for (root, flags) in [
            (HKEY_LOCAL_MACHINE, kf64),
            (HKEY_LOCAL_MACHINE, kf32),
            (HKEY_CURRENT_USER, KEY_READ),
        ] {
            let root_key = RegKey::predef(root);
            let Ok(base) = root_key.open_subkey_with_flags(UNINSTALL_SUBKEY, flags) else {
                continue;
            };
            for sub_name in base.enum_keys().flatten() {
                let Ok(key) = base.open_subkey_with_flags(&sub_name, flags) else {
                    continue;
                };
                for val in ["InstallLocation", "DisplayIcon", "UninstallString", "QuietUninstallString"] {
                    let s = read_reg_string(&key, val);
                    if let Some(p) = extract_reg_exe_path(&s, &expander) {
                        known.paths.push(p);
                    }
                }
                let disp = read_reg_string(&key, "DisplayName");
                let disp_norm = normalize_name(&disp);
                if disp_norm.len() >= 4 {
                    known.names.push(disp_norm);
                }
                let pub_str = read_reg_string(&key, "Publisher");
                let pub_norm = normalize_name(&pub_str);
                if pub_norm.len() >= 4 {
                    known.names.push(pub_norm);
                }
            }
        }

        // 2. App Paths (registered executables).
        const APP_PATHS: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
        for (root, flags) in [
            (HKEY_LOCAL_MACHINE, kf64),
            (HKEY_LOCAL_MACHINE, kf32),
            (HKEY_CURRENT_USER, KEY_READ),
        ] {
            let root_key = RegKey::predef(root);
            let Ok(base) = root_key.open_subkey_with_flags(APP_PATHS, flags) else {
                continue;
            };
            for sub_name in base.enum_keys().flatten() {
                let Ok(key) = base.open_subkey_with_flags(&sub_name, flags) else {
                    continue;
                };
                for val in ["", "Path"] {
                    let s = read_reg_string(&key, val);
                    if let Some(p) = extract_reg_exe_path(&s, &expander) {
                        known.paths.push(p);
                    }
                }
            }
        }

        // 3. Windows Services & kernel drivers (ImagePath).
        if let Ok(services) = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"SYSTEM\CurrentControlSet\Services", KEY_READ)
        {
            for svc_name in services.enum_keys().flatten() {
                let Ok(svc_key) = services.open_subkey_with_flags(&svc_name, KEY_READ) else {
                    continue;
                };
                let image = read_reg_string(&svc_key, "ImagePath");
                if let Some(p) = extract_reg_exe_path(&image, &expander) {
                    known.paths.push(p);
                }
            }
        }

        // 4. Currently running process executable paths (best-effort single query).
        for p in running_process_paths() {
            known.paths.push(p);
        }

        known.paths.sort();
        known.paths.dedup();
        known.names.sort();
        known.names.dedup();
        known
    }

    /// Fast list of normalized executable paths of running processes (native Win32 Toolhelp32).
    fn running_process_paths() -> Vec<String> {
        crate::process_guard::enumerate_running_processes()
            .into_iter()
            .filter(|p| !p.exe_path.is_empty())
            .map(|p| normalize_dir_key(Path::new(&p.exe_path)))
            .collect()
    }

    /// True when a top-level program folder matches any registered app path,
    /// service/driver image path, running process, or display/publisher name.
    /// Any ambiguity counts as "in use" — over-reporting an orphan folder
    /// risks deleting live programs.
    pub fn folder_matches_known(dir: &Path, known: &KnownActivePaths) -> bool {
        let dir_norm = normalize_dir_key(dir);
        for p in &known.paths {
            if path_within(p, &dir_norm) || path_within(&dir_norm, p) {
                return true;
            }
        }
        let name_norm = normalize_name(
            dir.file_name()
                .map(|n| n.to_string_lossy())
                .unwrap_or_default()
                .as_ref(),
        );
        if name_norm.len() >= 4 {
            for kn in &known.names {
                if kn == &name_norm
                    || (name_norm.len() >= 5 && kn.contains(&name_norm))
                    || (kn.len() >= 5 && name_norm.contains(kn))
                {
                    return true;
                }
            }
        }
        false
    }

    /// True when a top-level program folder plausibly belongs to one of the
    /// installed apps (path containment in either direction, or a fuzzy name
    /// match). Any ambiguity counts as "installed" — over-reporting an
    /// orphan folder would risk deleting live data.
    #[cfg(test)]
    pub fn folder_matches_apps(dir: &Path, apps: &[InstalledApp]) -> bool {
        let known = KnownActivePaths::from_apps(apps);
        folder_matches_known(dir, &known)
    }

    /// True when the folder looks like a program location OR a leftover shell
    /// left behind after an uninstaller deleted `.exe` files:
    /// - contains an `.exe` / `.dll` / `.sys` / `.pak` / `.asar` / `.log` / `.ini` / `.cfg` / `.dat` / `.db`, OR
    /// - is completely empty (empty folder shell inside Program Files / Programs).
    /// Bounded depth; never follows junctions/symlinks.
    pub fn folder_looks_like_program(dir: &Path) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        let mut count = 0usize;
        for entry in entries.flatten() {
            count += 1;
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                if is_program_or_leftover_ext(&path) {
                    return true;
                }
            } else if meta.is_dir() && has_leftover_within(&path, 2) {
                return true;
            }
        }
        // Completely empty folder under Program Files / LocalAppData\Programs.
        count == 0
    }

    fn is_program_or_leftover_ext(path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .is_some_and(|ext| {
                matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "exe" | "dll" | "sys" | "pak" | "asar" | "log" | "ini" | "cfg" | "dat" | "db"
                )
            })
    }

    fn has_leftover_within(dir: &Path, depth: usize) -> bool {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return false;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_file() {
                if is_program_or_leftover_ext(&path) {
                    return true;
                }
            } else if meta.is_dir() && depth > 0 && has_leftover_within(&path, depth - 1) {
                return true;
            }
        }
        false
    }

    /// Top-level program folders scanned for orphan directories.
    pub fn scan_roots() -> Vec<PathBuf> {
        let mut roots = Vec::new();
        for var in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Some(d) = std::env::var_os(var) {
                let p = PathBuf::from(d);
                if p.is_dir() {
                    roots.push(p);
                }
            }
        }
        if let Some(local) = dirs::data_local_dir() {
            let p = local.join("Programs");
            if p.is_dir() {
                roots.push(p);
            }
        }
        roots
    }
}

/// Scans the whole system for orphaned leftovers:
///
/// 1. **Stale uninstall entries** — registry entries whose registered files
///    (install location / uninstaller) are all gone;
/// 2. **Orphan program folders** — top-level folders under Program Files
///    (both views) and `%LOCALAPPDATA%\Programs` that match no installed
///    app, are not shared-component containers, and look like program
///    locations (contain an executable).
///
/// Both results are heuristic and shown to the user for confirmation before
/// anything is deleted.
#[cfg(windows)]
pub fn scan_orphans() -> Vec<OrphanItem> {
    let apps = list_installed_apps();
    let mut out: Vec<OrphanItem> = Vec::new();

    // 1. Stale uninstall entries.
    for app in &apps {
        if !orphan::entry_is_stale(app, &|p: &Path| p.exists()) {
            continue;
        }
        let Some(reg) = orphan::reg_path(app) else {
            continue;
        };
        let detail = {
            let loc = app.install_location.trim();
            if !loc.is_empty() {
                loc.to_string()
            } else if let Some(cmd) = uninstall_command_for(app) {
                cmd.program.clone()
            } else {
                String::new()
            }
        };
        let label = if app.version.trim().is_empty() {
            app.name.clone()
        } else {
            format!("{} {}", app.name, app.version)
        };
        out.push(OrphanItem {
            kind: OrphanKind::StaleEntry,
            label,
            detail,
            reg_path: Some(reg),
            dir_path: None,
            size_bytes: 0,
            modified: String::new(),
        });
    }

    // 2. Orphan program folders (cross-checked against all Uninstall entries,
    // hidden SystemComponent entries, DisplayIcon, App Paths, Services/Drivers,
    // and currently running processes).
    let known = orphan::collect_known_active_paths(&apps);
    for root in orphan::scan_roots() {
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::symlink_metadata(&path) else {
                continue;
            };
            if !meta.is_dir() || meta.file_type().is_symlink() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            if orphan::CONTAINER_DIRS.contains(&name.to_ascii_lowercase().as_str()) {
                continue;
            }
            if orphan::folder_matches_known(&path, &known) {
                continue;
            }
            if !orphan::folder_looks_like_program(&path) {
                continue;
            }
            let (size_bytes, modified) = dir_size_and_modified(&path);
            out.push(OrphanItem {
                kind: OrphanKind::OrphanDir,
                label: name,
                detail: path.to_string_lossy().to_string(),
                reg_path: None,
                dir_path: Some(path),
                size_bytes,
                modified,
            });
        }
    }

    out.sort_by(|a, b| {
        let ka = if a.kind == OrphanKind::StaleEntry {
            0
        } else {
            1
        };
        let kb = if b.kind == OrphanKind::StaleEntry {
            0
        } else {
            1
        };
        ka.cmp(&kb).then_with(|| {
            a.label
                .to_ascii_lowercase()
                .cmp(&b.label.to_ascii_lowercase())
        })
    });
    out
}

/// Non-Windows stub: no orphan detection possible.
#[cfg(not(windows))]
pub fn scan_orphans() -> Vec<OrphanItem> {
    Vec::new()
}

/// Removes the selected orphan leftovers. Directories are deleted
/// recursively — re-verifying they sit under a scanned root and are not
/// protected — and stale registry entries are deleted only after a
/// restorable `.reg` backup is written (same safety rule as the residual
/// cleaner: never delete what cannot be restored).
pub fn clean_orphans(items: &[OrphanItem]) -> OrphanCleanSummary {
    let mut summary = OrphanCleanSummary::default();
    if items.is_empty() {
        return summary;
    }

    let roots = orphan_scan_roots();

    // Registry keys first: one restorable backup covering all of them.
    #[cfg(windows)]
    let reg_paths: Vec<String> = items.iter().filter_map(|i| i.reg_path.clone()).collect();
    #[cfg(windows)]
    let backup_path = {
        let refs: Vec<&String> = reg_paths.iter().collect();
        write_residual_reg_backup(&refs)
    };

    for item in items {
        let is_dir = item.dir_path.is_some();
        let result = match (&item.dir_path, &item.reg_path) {
            (Some(dir), None) => {
                let dir_norm = normalize_dir_key(dir);
                let strictly_under_root = roots.iter().any(|r| {
                    let r_norm = normalize_dir_key(r);
                    dir_norm != r_norm
                        && dir_norm
                            .strip_prefix(&r_norm)
                            .is_some_and(|rest| rest.starts_with('\\'))
                });
                let protected = is_unsafe_residual_dir(dir) || !strictly_under_root;
                if protected {
                    Err((false, "protected path".to_string()))
                } else {
                    remove_dir_all_clearing_readonly(dir)
                        .map(|_| ())
                        .map_err(|e| {
                            let elev = e.kind() == std::io::ErrorKind::PermissionDenied
                                || matches!(e.raw_os_error(), Some(5) | Some(740));
                            (elev, e.to_string())
                        })
                }
            }
            (None, Some(reg)) => {
                #[cfg(windows)]
                {
                    if backup_path.is_none() {
                        Err((false, "registry backup unavailable".to_string()))
                    } else {
                        crate::registry::delete_key_tree(reg)
                            .map(|_| ())
                            .map_err(|e| {
                                let msg = e.to_string();
                                let elev = is_elevation_error_msg(&msg);
                                (elev, msg)
                            })
                    }
                }
                #[cfg(not(windows))]
                {
                    let _ = reg;
                    Ok(())
                }
            }
            _ => Err((false, "unsupported item".to_string())),
        };
        match result {
            Ok(()) => {
                if is_dir {
                    summary.dirs_cleaned += 1;
                } else {
                    summary.reg_cleaned += 1;
                }
            }
            Err((elev, _)) => {
                if elev {
                    summary.needs_elevation = true;
                }
                summary.failed_items.push(item.clone());
                if is_dir {
                    summary.dirs_failed += 1;
                } else {
                    summary.reg_failed += 1;
                }
            }
        }
    }

    #[cfg(windows)]
    {
        summary.backup_path = backup_path;
    }

    summary
}

/// Scan roots for orphan directories (shared by scan and clean so cleanup
/// can re-verify locations).
#[cfg(windows)]
fn orphan_scan_roots() -> Vec<PathBuf> {
    orphan::scan_roots()
}

#[cfg(not(windows))]
fn orphan_scan_roots() -> Vec<PathBuf> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_install_date() {
        assert_eq!(normalize_install_date("20240115"), "2024-01-15");
        assert_eq!(normalize_install_date(" 20241231 "), "2024-12-31");
        assert_eq!(normalize_install_date("unknown"), "unknown");
        assert_eq!(normalize_install_date(""), "");
    }

    #[test]
    fn detects_update_entries() {
        assert!(is_update_entry("Anything", "Update"));
        assert!(is_update_entry("Anything", "Hotfix"));
        assert!(is_update_entry("Update for Microsoft .NET", ""));
        assert!(is_update_entry("Security Update for Windows", ""));
        assert!(!is_update_entry("Google Chrome", ""));
        assert!(!is_update_entry("Visual Studio Code", "System"));
    }

    #[test]
    fn splits_quoted_program() {
        let (p, a) = split_program_and_args(r#""C:\Program Files\App\unins.exe" /S"#);
        assert_eq!(p, r"C:\Program Files\App\unins.exe");
        assert_eq!(a, "/S");
    }

    #[test]
    fn splits_bare_program() {
        let (p, a) = split_program_and_args("MsiExec.exe /I{GUID}");
        assert_eq!(p, "MsiExec.exe");
        assert_eq!(a, "/I{GUID}");
    }

    #[test]
    fn extracts_product_code() {
        let code = extract_product_code("MsiExec.exe /I{12345678-1234-1234-1234-123456789ABC}");
        assert_eq!(code.unwrap(), "{12345678-1234-1234-1234-123456789ABC}");
        assert_eq!(extract_product_code("unins.exe"), None);
        assert_eq!(
            extract_product_code("MsiExec.exe /I{xxxxxxxx-1234-1234-1234-123456789ABC}"),
            None
        );
    }

    #[test]
    fn msi_install_mode_becomes_uninstall() {
        let cmd = resolve_uninstall_command(
            true,
            "MsiExec.exe /I{12345678-1234-1234-1234-123456789ABC} /QB",
        )
        .unwrap();
        assert_eq!(cmd.program, "msiexec.exe");
        assert_eq!(
            cmd.args,
            vec!["/X{12345678-1234-1234-1234-123456789ABC}", "/QB"]
        );
    }

    #[test]
    fn msi_keeps_original_options_and_rejects_invalid_product_code() {
        let cmd = resolve_uninstall_command(
            true,
            "MsiExec.exe /I{12345678-1234-1234-1234-123456789ABC} /QB! REBOOT=ReallySuppress",
        )
        .unwrap();
        assert_eq!(
            cmd.args,
            vec![
                "/X{12345678-1234-1234-1234-123456789ABC}",
                "/QB!",
                "REBOOT=ReallySuppress"
            ]
        );
        assert!(resolve_uninstall_command(true, "MsiExec.exe /I{bad-guid}").is_none());
    }

    #[test]
    fn bare_msiexec_i_argument_is_normalized() {
        let cmd = resolve_uninstall_command(
            false,
            "MsiExec.exe /I{12345678-1234-1234-1234-123456789ABC}",
        )
        .unwrap();
        assert_eq!(cmd.program, "msiexec.exe");
        assert_eq!(cmd.args, vec!["/X{12345678-1234-1234-1234-123456789ABC}"]);
    }

    #[test]
    fn batch_wrappers_use_cmd_c() {
        let cmd = resolve_uninstall_command(false, r#""C:\tools\remove.bat" --force"#).unwrap();
        assert_eq!(cmd.program, "cmd.exe");
        assert_eq!(cmd.args[0], "/C");
        assert!(cmd.args[1].contains("remove.bat"));
    }

    #[test]
    fn effective_string_prefers_interactive() {
        let mut app = InstalledApp::default();
        app.uninstall_string = "  ".into();
        app.quiet_uninstall_string = "app.exe /S".into();
        assert_eq!(app.effective_uninstall_string(), "app.exe /S");
        app.uninstall_string = "app.exe".into();
        assert_eq!(app.effective_uninstall_string(), "app.exe");
        app.uninstall_string = String::new();
        app.quiet_uninstall_string = String::new();
        assert!(!app.has_uninstall_command());
    }

    #[test]
    fn same_name_version_in_distinct_scopes_remains_distinct() {
        let machine = format!("{}|{}", AppScope::Machine64.badge(), "same-product");
        let user = format!("{}|{}", AppScope::User.badge(), "same-product");
        assert_ne!(machine, user);
        let x86 = format!("{}|{}", AppScope::Machine32.badge(), "same-product");
        assert_ne!(machine, x86);
    }

    #[test]
    fn cache_candidates_from_name_and_publisher() {
        let app = InstalledApp {
            name: "Mozilla Firefox".into(),
            publisher: "Mozilla Corporation".into(),
            ..Default::default()
        };
        let names = cache_candidate_names(&app);
        assert!(names.contains(&"mozilla firefox".to_string()));
        assert!(names.contains(&"mozilla".to_string()));
        assert!(names.contains(&"mozilla corporation".to_string()));
        // Legal suffixes never become standalone candidates.
        assert!(!names.contains(&"corporation".to_string()));
    }

    #[test]
    fn cache_candidates_skip_generic_words_for_updates() {
        let app = InstalledApp {
            name: "Update for Microsoft .NET".into(),
            publisher: "Microsoft".into(),
            is_update: true,
            ..Default::default()
        };
        let names = cache_candidate_names(&app);
        assert!(!names.contains(&"update".to_string()));
        // The full, very specific name is still a candidate.
        assert!(names.contains(&"update for microsoft .net".to_string()));
    }

    #[test]
    fn hive_alias_parsing() {
        assert_eq!(hive_alias("HKLM\\SOFTWARE\\Foo"), Some("HKLM"));
        assert_eq!(hive_alias("HKCU\\SOFTWARE\\Foo"), Some("HKCU"));
        assert_eq!(hive_alias("HKCR\\Foo"), None);
        assert_eq!(hive_alias("not a path"), None);
    }

    #[test]
    fn resolves_without_expansion_needed() {
        let app = InstalledApp {
            uninstall_string: r#""C:\Apps\Foo\unins000.exe" /VERYSILENT"#.into(),
            ..Default::default()
        };
        let cmd = uninstall_command_for(&app).unwrap();
        assert_eq!(cmd.program, r"C:\Apps\Foo\unins000.exe");
        assert_eq!(cmd.args, vec!["/VERYSILENT"]);
    }

    #[test]
    fn resolves_program_in_extra_roots() {
        let dir = std::env::temp_dir().join("wcleaner_test_resolve_roots");
        std::fs::create_dir_all(&dir).unwrap();
        let fake = dir.join("fakeunins.exe");
        std::fs::write(&fake, b"").unwrap();
        assert_eq!(
            resolve_program("fakeunins.exe", &[dir.clone()]),
            ResolvedProgram::Found(fake.clone())
        );
        // Padded/quoted forms resolve the same way.
        assert_eq!(
            resolve_program("  fakeunins.exe  ", &[dir.clone()]),
            ResolvedProgram::Found(fake)
        );
        std::fs::remove_file(&dir.join("fakeunins.exe")).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn missing_program_is_reported_not_os_error() {
        let r = resolve_program("definitely_missing_wcleaner.exe", &[]);
        assert_eq!(
            r,
            ResolvedProgram::Missing("definitely_missing_wcleaner.exe".to_string())
        );
        let r = resolve_program(r"C:\Absolutely\Missing\unins000.exe", &[]);
        assert!(matches!(r, ResolvedProgram::Missing(_)));
    }

    #[cfg(windows)]
    #[test]
    fn orphan_reg_path_includes_wow_view() {
        let mut app = InstalledApp::default();
        app.reg_subkey = "Foo".to_string();
        app.scope = AppScope::Machine64;
        assert_eq!(
            orphan::reg_path(&app).unwrap(),
            format!("HKLM\\{}\\Foo", UNINSTALL_SUBKEY)
        );
        app.scope = AppScope::Machine32;
        assert_eq!(
            orphan::reg_path(&app).unwrap(),
            format!("HKLM\\{}\\Foo", UNINSTALL_SUBKEY_32)
        );
        app.scope = AppScope::User;
        assert_eq!(
            orphan::reg_path(&app).unwrap(),
            format!("HKCU\\{}\\Foo", UNINSTALL_SUBKEY)
        );
        app.reg_subkey = String::new();
        assert_eq!(orphan::reg_path(&app), None);
    }

    #[cfg(windows)]
    #[test]
    fn stale_entry_needs_all_registered_paths_missing() {
        let mut app = InstalledApp::default();
        app.install_location = r"C:\nope\app".to_string();
        app.uninstall_string = r#""C:\nope\app\unins.exe" /S"#.to_string();
        assert!(orphan::entry_is_stale(&app, &|_| false));
        // Uninstaller still present => not stale.
        assert!(!orphan::entry_is_stale(&app, &|p| p
            .to_string_lossy()
            .contains("unins")));
        // Nothing absolute to check => never flagged.
        let bare = InstalledApp {
            uninstall_string: "unins.exe".to_string(),
            ..Default::default()
        };
        assert!(!orphan::entry_is_stale(&bare, &|_| false));
    }

    #[cfg(windows)]
    #[test]
    fn folder_matching_skips_installed_apps() {
        let apps = vec![InstalledApp {
            name: "Google Chrome".to_string(),
            install_location: r"C:\Program Files\Google\Chrome".to_string(),
            ..Default::default()
        }];
        // Vendor folder containing the app, and the app folder by name.
        assert!(orphan::folder_matches_apps(
            Path::new(r"C:\Program Files\Google"),
            &apps
        ));
        assert!(orphan::folder_matches_apps(
            Path::new(r"C:\Program Files\Chrome"),
            &apps
        ));
        // Unrelated folder stays a candidate.
        assert!(!orphan::folder_matches_apps(
            Path::new(r"C:\Program Files\SomeOldApp"),
            &apps
        ));
        // Prefix look-alikes do not count as containment.
        let apps2 = vec![InstalledApp {
            name: "App".to_string(),
            install_location: r"C:\Program Files\Apple".to_string(),
            ..Default::default()
        }];
        assert!(!orphan::folder_matches_apps(
            Path::new(r"C:\Program Files\App"),
            &apps2
        ));
    }

    #[test]
    fn splits_quoted_args_intact() {
        let args = split_command_args(r#"/INI="C:\Program Files\a.ini" /S"#);
        assert_eq!(
            args,
            vec![
                "/INI=C:\\Program Files\\a.ini".to_string(),
                "/S".to_string()
            ]
        );
        assert!(split_command_args("").is_empty());
        assert!(split_command_args("   ").is_empty());
        let args = split_command_args(r#""C:\a.exe"  /x"#);
        assert_eq!(args, vec!["C:\\a.exe".to_string(), "/x".to_string()]);
    }

    #[test]
    fn repairs_unquoted_program_with_spaces() {
        let dir = std::env::temp_dir().join("wcleaner_test_repair");
        let app_dir = dir.join("My App");
        std::fs::create_dir_all(&app_dir).unwrap();
        let unins = app_dir.join("unins.exe");
        std::fs::write(&unins, b"").unwrap();
        // An unquoted path containing a space is re-joined and re-quoted.
        let raw = format!("{} /S", unins.display());
        let expected = format!("\"{}\" /S", unins.display());
        assert_eq!(repair_unquoted_program(&raw), expected);
        // Already-quoted, MSI, and unresolvable commands stay unchanged.
        let quoted = format!("\"{}\" /S", unins.display());
        assert_eq!(repair_unquoted_program(&quoted), quoted);
        let msi = r"MsiExec.exe /I{12345678-1234-1234-1234-123456789ABC}".to_string();
        assert_eq!(repair_unquoted_program(&msi), msi);
        let junk = r"C:\no\such place\unins.exe /S".to_string();
        assert_eq!(repair_unquoted_program(&junk), junk);
        std::fs::remove_file(&unins).ok();
        std::fs::remove_dir(&app_dir).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn unquoted_app_entry_resolves_full_program() {
        let dir = std::env::temp_dir().join("wcleaner_test_unquoted_entry");
        let app_dir = dir.join("My App");
        std::fs::create_dir_all(&app_dir).unwrap();
        let unins = app_dir.join("unins.exe");
        std::fs::write(&unins, b"").unwrap();
        // An entry stored without quotes still yields the full program path.
        let app = InstalledApp {
            uninstall_string: format!("{} /S", unins.display()),
            ..Default::default()
        };
        let cmd = uninstall_command_for(&app).unwrap();
        assert_eq!(cmd.program, unins.to_string_lossy());
        assert_eq!(cmd.args, vec!["/S".to_string()]);
        std::fs::remove_file(&unins).ok();
        std::fs::remove_dir(&app_dir).ok();
        std::fs::remove_dir(&dir).ok();
    }

    #[test]
    fn normalize_dir_key_deduplicates_trailing_slash_and_case() {
        assert_eq!(
            normalize_dir_key(Path::new(r"C:\Program Files\QCMUDiskSvr\")),
            normalize_dir_key(Path::new(r"c:\program files\qcmudisksvr"))
        );
        assert_eq!(
            normalize_dir_key(Path::new("C:/Program Files/App/")),
            r"c:\program files\app"
        );
        assert_eq!(normalize_dir_key(Path::new(r"C:\")), r"c:\");
    }

    #[cfg(windows)]
    #[test]
    fn orphan_extract_reg_exe_path_handles_common_formats() {
        let exp = PathExpander::new();
        assert_eq!(
            orphan::extract_reg_exe_path(r#""C:\Program Files\WXWork\WXWork.exe",0"#, &exp),
            Some(r"c:\program files\wxwork\wxwork.exe".to_string())
        );
        assert_eq!(
            orphan::extract_reg_exe_path(r"C:\Program Files\Npcap\NPF.sys", &exp),
            Some(r"c:\program files\npcap\npf.sys".to_string())
        );
        assert_eq!(
            orphan::extract_reg_exe_path(r"\??\C:\Program Files\Sangfor\drv.sys", &exp),
            Some(r"c:\program files\sangfor\drv.sys".to_string())
        );
        assert_eq!(
            orphan::extract_reg_exe_path(r"C:\Program Files\App\unins.exe /S", &exp),
            Some(r"c:\program files\app\unins.exe".to_string())
        );
    }

    #[cfg(windows)]
    #[test]
    fn orphan_matches_uninstall_string_publisher_and_active_paths() {
        let apps = vec![InstalledApp {
            name: "EasyConnect".to_string(),
            publisher: "Sangfor Technologies Inc.".to_string(),
            uninstall_string: r#""C:\Program Files (x86)\WXWork\uninst.exe" /S"#.to_string(),
            ..Default::default()
        }];
        let mut known = orphan::KnownActivePaths::from_apps(&apps);
        known.paths.push(r"c:\program files\npcap\npf.sys".to_string());
        // Matched via uninstall_string even when install_location is empty.
        assert!(orphan::folder_matches_known(
            Path::new(r"C:\Program Files (x86)\WXWork"),
            &known
        ));
        // Matched via publisher token ("Sangfor Technologies Inc." -> "sangfor").
        assert!(orphan::folder_matches_known(
            Path::new(r"C:\Program Files\sangfor"),
            &known
        ));
        // Matched via service/driver/process path.
        assert!(orphan::folder_matches_known(
            Path::new(r"C:\Program Files\Npcap"),
            &known
        ));
        // Unrelated folder stays a candidate.
        assert!(!orphan::folder_matches_known(
            Path::new(r"C:\Program Files\TrulyRemovedApp"),
            &known
        ));
    }
}
