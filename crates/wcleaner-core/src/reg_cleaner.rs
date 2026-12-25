use crate::i18n::Lang;
use crate::path_expander::PathExpander;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum RegIssueKind {
    InvalidUninstall,
    InvalidStartup,
    InvalidAppPaths,
    InvalidMuiCache,
    InvalidCompat,
    InvalidSharedDll,
    InvalidFirewallRule,
    InvalidFileAssoc,
    InvalidContextMenu,
    HistoryMru,
}

impl RegIssueKind {
    pub fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::ZhCn, Self::InvalidUninstall) => "无效卸载残留",
            (Lang::ZhCn, Self::InvalidStartup) => "失效启动项",
            (Lang::ZhCn, Self::InvalidAppPaths) => "失效应用路径",
            (Lang::ZhCn, Self::InvalidMuiCache) => "失效 MUI 缓存",
            (Lang::ZhCn, Self::InvalidCompat) => "失效兼容性记录",
            (Lang::ZhCn, Self::InvalidSharedDll) => "失效共享 DLL",
            (Lang::ZhCn, Self::InvalidFirewallRule) => "失效防火墙规则",
            (Lang::ZhCn, Self::InvalidFileAssoc) => "无关联文件扩展名",
            (Lang::ZhCn, Self::InvalidContextMenu) => "失效右键菜单项",
            (Lang::ZhCn, Self::HistoryMru) => "历史记录与 MRU",
            (Lang::EnUs, Self::InvalidUninstall) => "Invalid Uninstall",
            (Lang::EnUs, Self::InvalidStartup) => "Invalid Startup",
            (Lang::EnUs, Self::InvalidAppPaths) => "Invalid App Paths",
            (Lang::EnUs, Self::InvalidMuiCache) => "Invalid MUI Cache",
            (Lang::EnUs, Self::InvalidCompat) => "Invalid Compat Flags",
            (Lang::EnUs, Self::InvalidSharedDll) => "Invalid Shared DLLs",
            (Lang::EnUs, Self::InvalidFirewallRule) => "Invalid Firewall Rule",
            (Lang::EnUs, Self::InvalidFileAssoc) => "Broken File Association",
            (Lang::EnUs, Self::InvalidContextMenu) => "Broken Context Menu",
            (Lang::EnUs, Self::HistoryMru) => "History & MRU",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::InvalidUninstall => "UNIN",
            Self::InvalidStartup => "RUN",
            Self::InvalidAppPaths => "APP",
            Self::InvalidMuiCache => "MUI",
            Self::InvalidCompat => "CMP",
            Self::InvalidSharedDll => "DLL",
            Self::InvalidFirewallRule => "FW",
            Self::InvalidFileAssoc => "EXT",
            Self::InvalidContextMenu => "MENU",
            Self::HistoryMru => "MRU",
        }
    }

    pub fn badge_for(self, lang: Lang) -> &'static str {
        match lang {
            Lang::EnUs => self.badge(),
            Lang::ZhCn => match self {
                Self::InvalidUninstall => "卸载",
                Self::InvalidStartup => "启动",
                Self::InvalidAppPaths => "路径",
                Self::InvalidMuiCache => "缓存",
                Self::InvalidCompat => "兼容",
                Self::InvalidSharedDll => "组件",
                Self::InvalidFirewallRule => "防火",
                Self::InvalidFileAssoc => "关联",
                Self::InvalidContextMenu => "菜单",
                Self::HistoryMru => "历史",
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegIssue {
    pub id: String,
    pub kind: RegIssueKind,
    pub hive: String,
    pub sub_key: String,
    /// `None` deletes the whole subkey; `Some(name)` deletes only that value.
    pub value_name: Option<String>,
    pub display_name: String,
    pub target_path: String,
    pub reason_zh: String,
    pub reason_en: String,
    pub default_selected: bool,
}

impl RegIssue {
    pub fn full_reg_path(&self) -> String {
        match &self.value_name {
            Some(v) => format!("{}\\{}|{}", self.hive, self.sub_key, v),
            None => format!("{}\\{}", self.hive, self.sub_key),
        }
    }

    pub fn reason(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.reason_zh,
            Lang::EnUs => &self.reason_en,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RegCleanSummary {
    pub deleted_count: usize,
    pub failed_count: usize,
    pub needs_elevation: bool,
    pub backup_path: Option<PathBuf>,
    pub errors: Vec<String>,
    pub failed_items: Vec<RegIssue>,
}

/// Returns `true` only when the local drive letter exists (is currently mounted).
/// Prevents falsely flagging valid registry entries pointing to unplugged USB/external drives.
fn is_drive_mounted(path: &str) -> bool {
    let bytes = path.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'\\' {
        let root = format!("{}:\\", (bytes[0] as char).to_ascii_uppercase());
        Path::new(&root).exists()
    } else {
        true
    }
}

/// Returns `true` when `path` is definitely missing on a mounted local drive.
fn is_missing_on_mounted_drive(path: &str) -> bool {
    is_drive_mounted(path) && !Path::new(path).exists()
}

/// Returns `true` if `path` sits inside Windows' core system folders (respecting `%SystemRoot%`).
fn is_windows_core_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let sys_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".to_string())
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    lower.starts_with(&format!(r"{}\system32\", sys_root))
        || lower.starts_with(&format!(r"{}\syswow64\", sys_root))
        || lower.starts_with(r"c:\windows\system32\")
        || lower.starts_with(r"c:\windows\syswow64\")
}

/// Extracts an explicit local Windows file/directory path (`X:\...`) from a command line or value.
/// Returns `None` for system tools (`msiexec`, `rundll32`, `cmd`, `powershell`) or non-local paths
/// so we never flag legitimate system entries.
pub fn extract_local_exe_path(raw: &str, expander: &PathExpander) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }

    let expanded = expander.expand_variables(trimmed);
    let candidate = if let Some(rest) = expanded.strip_prefix('"') {
        rest.split('"').next().unwrap_or("").trim().to_string()
    } else {
        // Unquoted: try cutting at known executable extensions, or take first token
        let lower = expanded.to_ascii_lowercase();
        let mut found = None;
        for ext in [".exe", ".dll", ".bat", ".cmd", ".vbs", ".msc", ".cpl"] {
            if let Some(pos) = lower.find(ext) {
                let end = pos + ext.len();
                let next_ch = expanded[end..].chars().next();
                if next_ch.is_none() || matches!(next_ch, Some(' ' | ',' | '\t')) {
                    found = Some(expanded[..end].trim().to_string());
                    break;
                }
            }
        }
        found.unwrap_or_else(|| {
            expanded
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_end_matches(',')
                .to_string()
        })
    };

    // Strip optional icon index suffix like `,0` or `,-1`
    let candidate = match candidate.rfind(',') {
        Some(idx)
            if candidate[idx + 1..]
                .trim()
                .trim_start_matches('-')
                .chars()
                .all(|c| c.is_ascii_digit()) =>
        {
            candidate[..idx].trim().to_string()
        }
        _ => candidate,
    };

    // Must be an explicit local drive path like C:\...
    let bytes = candidate.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }

    // Never flag system/Windows installer wrappers or Windows core folders
    let lower = candidate.to_ascii_lowercase();
    if lower.contains("msiexec")
        || lower.contains("rundll32")
        || lower.contains("regsvr32")
        || lower.contains("cmd.exe")
        || lower.contains("powershell")
        || is_windows_core_path(&candidate)
    {
        return None;
    }

    Some(candidate)
}

/// Extracts the executable/DLL path from a MuiCache value name such as
/// `C:\Program Files\App\app.exe.FriendlyAppName`.
pub fn extract_mui_path(value_name: &str) -> Option<String> {
    let trimmed = value_name.trim();
    if trimmed.starts_with('@') || trimmed.eq_ignore_ascii_case("LangID") {
        return None;
    }
    let clean = trimmed
        .strip_suffix(".FriendlyAppName")
        .or_else(|| trimmed.strip_suffix(".ApplicationCompany"))
        .unwrap_or(trimmed);

    let bytes = clean.as_bytes();
    if bytes.len() < 4 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' || bytes[2] != b'\\' {
        return None;
    }
    let lower = clean.to_ascii_lowercase();
    if lower.starts_with(r"c:\windows\") {
        return None;
    }
    Some(clean.to_string())
}

#[cfg(windows)]
pub fn scan_registry_issues(cancel: &AtomicBool) -> Vec<RegIssue> {
    use winreg::enums::*;
    use winreg::{RegKey, HKEY};

    let expander = PathExpander::new();
    let mut out: Vec<RegIssue> = Vec::new();
    let mut seq = 0usize;

    let mut push_issue = |kind: RegIssueKind,
                          hive: &str,
                          sub_key: String,
                          value_name: Option<String>,
                          display_name: String,
                          target_path: String,
                          reason_zh: String,
                          reason_en: String,
                          default_selected: bool| {
        seq += 1;
        out.push(RegIssue {
            id: format!("reg_{}", seq),
            kind,
            hive: hive.to_string(),
            sub_key,
            value_name,
            display_name,
            target_path,
            reason_zh,
            reason_en,
            default_selected,
        });
    };

    // 1. Invalid MUI Cache (HKCU)
    if !cancel.load(Ordering::Relaxed) {
        let mui_key = r"Software\Classes\Local Settings\Software\Microsoft\Windows\Shell\MuiCache";
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(mui_key, KEY_READ)
        {
            for item in key.enum_values().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (val_name, _) = item;
                if let Some(exe_path) = extract_mui_path(&val_name) {
                    if is_missing_on_mounted_drive(&exe_path) {
                        let fname = Path::new(&exe_path)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&exe_path)
                            .to_string();
                        push_issue(
                            RegIssueKind::InvalidMuiCache,
                            "HKCU",
                            mui_key.to_string(),
                            Some(val_name),
                            format!("MUI: {}", fname),
                            exe_path,
                            "对应的应用程序文件已不存在".to_string(),
                            "Referenced executable no longer exists".to_string(),
                            true,
                        );
                    }
                }
            }
        }
    }

    // 2. Invalid Compatibility Store & Layers
    let compat_keys: &[(&str, HKEY, &str)] = &[
        (
            "HKCU",
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
        ),
        (
            "HKCU",
            HKEY_CURRENT_USER,
            r"Software\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Compatibility Assistant\Store",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\AppCompatFlags\Layers",
        ),
    ];
    for &(hive_name, hive, sub_key) in compat_keys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(sub_key, KEY_READ) {
            for item in key.enum_values().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (val_name, _) = item;
                let bytes = val_name.as_bytes();
                if bytes.len() >= 4
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && bytes[2] == b'\\'
                {
                    let lower = val_name.to_ascii_lowercase();
                    if !lower.starts_with(r"c:\windows\") && is_missing_on_mounted_drive(&val_name) {
                        let fname = Path::new(&val_name)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&val_name)
                            .to_string();
                        push_issue(
                            RegIssueKind::InvalidCompat,
                            hive_name,
                            sub_key.to_string(),
                            Some(val_name.clone()),
                            format!("兼容性记录: {}", fname),
                            val_name,
                            "程序已卸载或移动，兼容性记录已失效".to_string(),
                            "Program missing; compatibility entry is orphaned".to_string(),
                            true,
                        );
                    }
                }
            }
        }
    }

    // 3. Invalid Startup Entries (Run / RunOnce, 64-bit & 32-bit views)
    let kf64 = KEY_READ | KEY_WOW64_64KEY;
    let kf32 = KEY_READ | KEY_WOW64_32KEY;
    let run_keys: &[(&str, HKEY, u32, &str)] = &[
        (
            "HKCU",
            HKEY_CURRENT_USER,
            KEY_READ,
            r"Software\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            "HKCU",
            HKEY_CURRENT_USER,
            KEY_READ,
            r"Software\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf64,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf64,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf32,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf32,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\RunOnce",
        ),
    ];
    for &(hive_name, hive, flags, sub_key) in run_keys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(key) = RegKey::predef(hive).open_subkey_with_flags(sub_key, flags) {
            for item in key.enum_values().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (val_name, _) = item;
                if let Ok(cmd) = key.get_value::<String, _>(&val_name) {
                    if let Some(exe_path) = extract_local_exe_path(&cmd, &expander) {
                        if is_missing_on_mounted_drive(&exe_path) {
                            push_issue(
                                RegIssueKind::InvalidStartup,
                                hive_name,
                                sub_key.to_string(),
                                Some(val_name.clone()),
                                format!("启动项: {}", val_name),
                                exe_path,
                                "自启动指向的可执行文件已不存在".to_string(),
                                "Startup target executable does not exist".to_string(),
                                true,
                            );
                        }
                    }
                }
            }
        }
    }

    // 4. Invalid App Paths (64-bit & 32-bit views)
    let app_paths_keys: &[(&str, HKEY, u32, &str)] = &[
        (
            "HKCU",
            HKEY_CURRENT_USER,
            KEY_READ,
            r"Software\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf64,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf32,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\App Paths",
        ),
    ];
    for &(hive_name, hive, flags, base_key) in app_paths_keys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(base_key, flags) {
            for sub_name in root.enum_keys().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if let Ok(sub) = root.open_subkey_with_flags(&sub_name, flags) {
                    if let Ok(default_val) = sub.get_value::<String, _>("") {
                        if let Some(exe_path) = extract_local_exe_path(&default_val, &expander) {
                            if is_missing_on_mounted_drive(&exe_path) {
                                push_issue(
                                    RegIssueKind::InvalidAppPaths,
                                    hive_name,
                                    format!("{}\\{}", base_key, sub_name),
                                    None,
                                    format!("应用路径: {}", sub_name),
                                    exe_path,
                                    "App Paths 注册的程序路径已不存在".to_string(),
                                    "Registered App Path executable is missing".to_string(),
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 5. Invalid Uninstall Entries (64-bit & 32-bit views, plus QuietUninstallString)
    let uninstall_keys: &[(&str, HKEY, u32, &str)] = &[
        (
            "HKCU",
            HKEY_CURRENT_USER,
            KEY_READ,
            r"Software\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf64,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            "HKLM",
            HKEY_LOCAL_MACHINE,
            kf32,
            r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];
    for &(hive_name, hive, flags, base_key) in uninstall_keys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(root) = RegKey::predef(hive).open_subkey_with_flags(base_key, flags) {
            for sub_name in root.enum_keys().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let Ok(sub) = root.open_subkey_with_flags(&sub_name, flags) else {
                    continue;
                };
                // Skip Windows system components
                if sub.get_value::<u32, _>("SystemComponent").unwrap_or(0) == 1 {
                    continue;
                }
                let display_name: String = sub
                    .get_value::<String, _>("DisplayName")
                    .unwrap_or_else(|_| sub_name.clone());
                let uninstall_str: String = sub.get_value("UninstallString").unwrap_or_default();
                let quiet_str: String = sub
                    .get_value("QuietUninstallString")
                    .unwrap_or_default();
                let install_loc: String = sub.get_value("InstallLocation").unwrap_or_default();
                let effective_uninst = if !uninstall_str.trim().is_empty() {
                    &uninstall_str
                } else {
                    &quiet_str
                };

                // Check UninstallString/QuietUninstallString first (skip MSI wrappers)
                if let Some(uninst_exe) = extract_local_exe_path(effective_uninst, &expander) {
                    let loc_exists = !install_loc.trim().is_empty()
                        && Path::new(install_loc.trim().trim_matches('"')).exists();
                    if is_missing_on_mounted_drive(&uninst_exe) && !loc_exists {
                        push_issue(
                            RegIssueKind::InvalidUninstall,
                            hive_name,
                            format!("{}\\{}", base_key, sub_name),
                            None,
                            display_name,
                            uninst_exe,
                            "卸载程序与安装目录均已不存在".to_string(),
                            "Uninstaller and install directory no longer exist".to_string(),
                            true,
                        );
                    }
                }
            }
        }
    }

    // 6. Invalid SharedDLLs (HKLM)
    if !cancel.load(Ordering::Relaxed) {
        let dll_key = r"SOFTWARE\Microsoft\Windows\CurrentVersion\SharedDLLs";
        if let Ok(key) =
            RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(dll_key, KEY_READ)
        {
            for item in key.enum_values().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (val_name, _) = item;
                let bytes = val_name.as_bytes();
                if bytes.len() >= 4
                    && bytes[0].is_ascii_alphabetic()
                    && bytes[1] == b':'
                    && bytes[2] == b'\\'
                {
                    let lower = val_name.to_ascii_lowercase();
                    if !lower.starts_with(r"c:\windows\") && is_missing_on_mounted_drive(&val_name) {
                        let fname = Path::new(&val_name)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&val_name)
                            .to_string();
                        push_issue(
                            RegIssueKind::InvalidSharedDll,
                            "HKLM",
                            dll_key.to_string(),
                            Some(val_name.clone()),
                            format!("共享 DLL: {}", fname),
                            val_name,
                            "共享 DLL 文件已从磁盘移除".to_string(),
                            "Shared DLL file no longer exists on disk".to_string(),
                            true,
                        );
                    }
                }
            }
        }
    }

    // 7. Explorer RunMRU & TypedPaths (Optional history cleanup, unchecked by default)
    let mru_keys: &[(&str, &str, &str)] = &[
        (
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\RunMRU",
            "Win+R 运行历史记录",
            "Win+R Run Dialog History",
        ),
        (
            r"Software\Microsoft\Windows\CurrentVersion\Explorer\TypedPaths",
            "资源管理器地址栏历史",
            "Explorer Typed Paths History",
        ),
    ];
    for &(sub_key, label_zh, label_en) in mru_keys {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(sub_key, KEY_READ)
        {
            for item in key.enum_values().flatten() {
                let (val_name, _) = item;
                if val_name.eq_ignore_ascii_case("MRUList") {
                    continue;
                }
                let preview = key.get_value::<String, _>(&val_name).unwrap_or_default();
                push_issue(
                    RegIssueKind::HistoryMru,
                    "HKCU",
                    sub_key.to_string(),
                    Some(val_name.clone()),
                    format!("{}: {}", label_zh, val_name),
                    preview,
                    format!("可选清理：{}", label_zh),
                    format!("Optional privacy cleanup: {}", label_en),
                    false,
                );
            }
        }
    }

    // 8. Invalid Registered Applications (HKCR\Applications\*\shell\open\command)
    if !cancel.load(Ordering::Relaxed) {
        if let Ok(apps_root) =
            RegKey::predef(HKEY_CLASSES_ROOT).open_subkey_with_flags("Applications", KEY_READ)
        {
            for app_name in apps_root.enum_keys().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let cmd_sub = format!("{}\\shell\\open\\command", app_name);
                if let Ok(cmd_key) = apps_root.open_subkey_with_flags(&cmd_sub, KEY_READ) {
                    if let Ok(cmd) = cmd_key.get_value::<String, _>("") {
                        if let Some(exe_path) = extract_local_exe_path(&cmd, &expander) {
                            if is_missing_on_mounted_drive(&exe_path) {
                                push_issue(
                                    RegIssueKind::InvalidAppPaths,
                                    "HKCR",
                                    format!("Applications\\{}", app_name),
                                    None,
                                    format!("打开方式残留: {}", app_name),
                                    exe_path,
                                    "文件“打开方式”关联的程序已不存在".to_string(),
                                    "Open-With application executable is missing".to_string(),
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 9. Invalid Windows Firewall Rules pointing to deleted executables
    if !cancel.load(Ordering::Relaxed) {
        let fw_key = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy\FirewallRules";
        if let Ok(key) = RegKey::predef(HKEY_LOCAL_MACHINE).open_subkey_with_flags(fw_key, KEY_READ)
        {
            for item in key.enum_values().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let (val_name, _) = item;
                if let Ok(rule_str) = key.get_value::<String, _>(&val_name) {
                    if let Some(app_part) = rule_str
                        .split('|')
                        .find(|seg| seg.len() > 4 && seg[..4].eq_ignore_ascii_case("App="))
                    {
                        let raw_app = &app_part[4..];
                        if let Some(exe_path) = extract_local_exe_path(raw_app, &expander) {
                            if is_missing_on_mounted_drive(&exe_path) {
                                let fname = Path::new(&exe_path)
                                    .file_name()
                                    .and_then(|n| n.to_str())
                                    .unwrap_or(&exe_path)
                                    .to_string();
                                push_issue(
                                    RegIssueKind::InvalidFirewallRule,
                                    "HKLM",
                                    fw_key.to_string(),
                                    Some(val_name),
                                    format!("失效防火墙规则: {}", fname),
                                    exe_path,
                                    "防火墙放行规则对应的程序已不存在".to_string(),
                                    "Firewall rule points to a missing executable".to_string(),
                                    true,
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    // 10. Broken user-level file extension associations (HKCU\Software\Classes\.* -> missing ProgID)
    if !cancel.load(Ordering::Relaxed) {
        let hkcu_classes = RegKey::predef(HKEY_CURRENT_USER)
            .open_subkey_with_flags(r"Software\Classes", KEY_READ);
        let hklm_classes = RegKey::predef(HKEY_LOCAL_MACHINE)
            .open_subkey_with_flags(r"Software\Classes", KEY_READ);
        if let Ok(classes) = hkcu_classes {
            for name in classes.enum_keys().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                if !name.starts_with('.') || name.len() < 2 {
                    continue;
                }
                let Ok(ext_key) = classes.open_subkey_with_flags(&name, KEY_READ) else {
                    continue;
                };
                let Ok(prog_id) = ext_key.get_value::<String, _>("") else {
                    continue;
                };
                let prog_id = prog_id.trim();
                if prog_id.is_empty() || prog_id.contains('\\') || prog_id.contains('/') {
                    continue;
                }
                let exists_cu = classes.open_subkey_with_flags(prog_id, KEY_READ).is_ok();
                let exists_lm = hklm_classes
                    .as_ref()
                    .ok()
                    .is_some_and(|lm| lm.open_subkey_with_flags(prog_id, KEY_READ).is_ok());
                if !exists_cu && !exists_lm {
                    push_issue(
                        RegIssueKind::InvalidFileAssoc,
                        "HKCU",
                        format!(r"Software\Classes\{}", name),
                        None,
                        format!("无关联扩展名: {}", name),
                        prog_id.to_string(),
                        format!("指向的程序标识（{prog_id}）已不存在"),
                        format!("Referenced ProgID ({prog_id}) no longer exists"),
                        false,
                    );
                }
            }
        }
    }

    // 11. Broken context menu commands (HKCU default checked; HKLM unchecked by default for safety)
    if !cancel.load(Ordering::Relaxed) {
        let roots: &[(&str, HKEY, &str, bool)] = &[
            ("HKCU", HKEY_CURRENT_USER, r"Software\Classes\*\shell", true),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                r"Software\Classes\Directory\shell",
                true,
            ),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                r"Software\Classes\Directory\Background\shell",
                true,
            ),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                r"Software\Classes\Folder\shell",
                true,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Classes\*\shell",
                false,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Classes\Directory\shell",
                false,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Classes\Directory\Background\shell",
                false,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Classes\Folder\shell",
                false,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                r"SOFTWARE\Classes\Drive\shell",
                false,
            ),
        ];
        for &(hive_name, hkey, shell_root, default_sel) in roots {
            let Ok(root_key) = RegKey::predef(hkey).open_subkey_with_flags(shell_root, KEY_READ)
            else {
                continue;
            };
            for menu_name in root_key.enum_keys().flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let cmd_path = format!(r"{shell_root}\{menu_name}\command");
                let Ok(cmd_key) =
                    RegKey::predef(hkey).open_subkey_with_flags(&cmd_path, KEY_READ)
                else {
                    continue;
                };
                let Ok(cmd_val) = cmd_key.get_value::<String, _>("") else {
                    continue;
                };
                if let Some(exe_path) = extract_local_exe_path(&cmd_val, &expander) {
                    if is_missing_on_mounted_drive(&exe_path) {
                        push_issue(
                            RegIssueKind::InvalidContextMenu,
                            hive_name,
                            format!(r"{shell_root}\{menu_name}"),
                            None,
                            format!("失效右键菜单: {}", menu_name),
                            exe_path,
                            "右键菜单指向的程序文件已不存在".to_string(),
                            "Context menu command points to a missing executable".to_string(),
                            default_sel,
                        );
                    }
                }
            }
        }
    }

    out
}

#[cfg(not(windows))]
pub fn scan_registry_issues(_cancel: &AtomicBool) -> Vec<RegIssue> {
    Vec::new()
}

/// Escape a string for a .reg file value/name (backslash and double quote).
#[cfg(windows)]
fn escape_reg_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            _ => out.push(ch),
        }
    }
    out
}

/// Decode a UTF-16LE, null-terminated registry string (REG_SZ / REG_EXPAND_SZ).
#[cfg(windows)]
fn decode_wide_string(bytes: &[u8]) -> String {
    let mut units: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    while units.last() == Some(&0) {
        units.pop();
    }
    String::from_utf16_lossy(&units)
}

/// Comma-separated lowercase hex bytes for .reg `hex:` literals.
#[cfg(windows)]
fn hex_bytes(bytes: &[u8]) -> String {
    let mut out = String::new();
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        out.push_str(&format!("{:02x}", b));
    }
    out
}

/// Maps a hive alias to its (HKEY, .reg root label).
#[cfg(windows)]
pub(crate) fn hive_to_reg(hive: &str) -> Option<(winreg::HKEY, &'static str)> {
    use winreg::enums::*;
    match hive.trim().to_ascii_uppercase().as_str() {
        "HKCU" | "HKEY_CURRENT_USER" => Some((HKEY_CURRENT_USER, "HKEY_CURRENT_USER")),
        "HKLM" | "HKEY_LOCAL_MACHINE" => Some((HKEY_LOCAL_MACHINE, "HKEY_LOCAL_MACHINE")),
        "HKCR" | "HKEY_CLASSES_ROOT" => Some((HKEY_CLASSES_ROOT, "HKEY_CLASSES_ROOT")),
        "HKU" | "HKEY_USERS" => Some((HKEY_USERS, "HKEY_USERS")),
        "HKCC" | "HKEY_CURRENT_CONFIG" => Some((HKEY_CURRENT_CONFIG, "HKEY_CURRENT_CONFIG")),
        _ => None,
    }
}

/// Format one registry value as a .reg line. `None` when it cannot be represented.
#[cfg(windows)]
fn format_reg_value(name: &str, value: &winreg::RegValue) -> Option<String> {
    use winreg::enums::*;
    let key = if name.is_empty() {
        "@".to_string()
    } else {
        format!("\"{}\"", escape_reg_text(name))
    };
    match value.vtype {
        REG_SZ => {
            let text = decode_wide_string(&value.bytes);
            // Control characters cannot live inside a .reg quoted string without
            // corrupting the file; fall back to byte-exact hex(1) instead.
            if text.chars().any(|c| c.is_control()) {
                return Some(format!("{}=hex(1):{}", key, hex_bytes(&value.bytes)));
            }
            Some(format!("{}=\"{}\"", key, escape_reg_text(&text)))
        }
        // Standard Windows Registry Editor Version 5.00 typed hex forms restore
        // the exact original registry value type losslessly.
        REG_EXPAND_SZ => Some(format!("{}=hex(2):{}", key, hex_bytes(&value.bytes))),
        REG_DWORD if value.bytes.len() >= 4 => {
            let val = u32::from_le_bytes([
                value.bytes[0],
                value.bytes[1],
                value.bytes[2],
                value.bytes[3],
            ]);
            Some(format!("{}=dword:{:08x}", key, val))
        }
        REG_MULTI_SZ => Some(format!("{}=hex(7):{}", key, hex_bytes(&value.bytes))),
        REG_QWORD => Some(format!("{}=hex(b):{}", key, hex_bytes(&value.bytes))),
        _ => Some(format!("{}=hex:{}", key, hex_bytes(&value.bytes))),
    }
}

/// Recursively emit a subkey (its values and nested subkeys) as .reg sections.
#[cfg(windows)]
pub(crate) fn export_subkey_tree(
    label: &str,
    full_sub_key: &str,
    root: winreg::HKEY,
    out: &mut String,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    use winreg::enums::*;
    let Ok(key) = winreg::RegKey::predef(root).open_subkey_with_flags(full_sub_key, KEY_READ)
    else {
        return;
    };
    out.push_str(&format!("[{}\\{}]\n", label, full_sub_key));
    for entry in key.enum_values().flatten() {
        let (name, value) = entry;
        if let Some(line) = format_reg_value(&name, &value) {
            out.push_str(&line);
            out.push('\n');
        }
    }
    for sub in key.enum_keys().flatten() {
        export_subkey_tree(
            label,
            &format!("{}\\{}", full_sub_key, sub),
            root,
            out,
            depth + 1,
        );
    }
    out.push('\n');
}

/// Builds a restorable .reg backup of every issue before deletion.
#[cfg(windows)]
fn build_reg_backup(issues: &[RegIssue]) -> Option<PathBuf> {
    use winreg::enums::*;
    let backup_dir = crate::app_data_dir().join("reg_backups");
    if std::fs::create_dir_all(&backup_dir).is_err() {
        return None;
    }
    let ts = chrono::Local::now().format("%Y%m%d_%H%M%S");
    let reg_file = backup_dir.join(format!("reg_restore_{}.reg", ts));
    let mut content = String::from("Windows Registry Editor Version 5.00\n\n");
    content.push_str(&format!(
        "; WCleaner registry clean backup\n; Generated: {}\n; Items: {}\n\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        issues.len()
    ));
    for item in issues {
        let Some((root, label)) = hive_to_reg(&item.hive) else {
            continue;
        };
        let Ok(key) = winreg::RegKey::predef(root).open_subkey_with_flags(&item.sub_key, KEY_READ)
        else {
            continue;
        };
        match &item.value_name {
            Some(val) => {
                if let Ok(value) = key.get_raw_value(val) {
                    if let Some(line) = format_reg_value(val, &value) {
                        content.push_str(&format!("[{}\\{}]\n", label, item.sub_key));
                        content.push_str(&line);
                        content.push_str("\n\n");
                    }
                }
            }
            None => export_subkey_tree(label, &item.sub_key, root, &mut content, 0),
        }
    }
    // Write UTF-16LE with BOM so Windows regedit.exe restores Chinese paths/names losslessly.
    let mut bytes: Vec<u8> = Vec::with_capacity(2 + content.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]);
    let normalized = content.replace("\r\n", "\n").replace('\n', "\r\n");
    for unit in normalized.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    if std::fs::write(&reg_file, bytes).is_ok() {
        Some(reg_file)
    } else {
        None
    }
}

/// Cleans the selected registry issues, writing a restorable `.reg` backup first.
pub fn clean_registry_issues(issues: &[RegIssue]) -> RegCleanSummary {
    let mut summary = RegCleanSummary::default();
    if issues.is_empty() {
        return summary;
    }

    // Write a restorable .reg backup (double-click to restore) before deleting anything.
    // If the backup cannot be created, abort — never delete registry items that
    // cannot be restored afterwards.
    #[cfg(windows)]
    {
        match build_reg_backup(issues) {
            Some(path) => summary.backup_path = Some(path),
            None => {
                summary.errors.push(
                    "Registry restore backup could not be created; cleaning was cancelled."
                        .to_string(),
                );
                return summary;
            }
        }
    }

    for item in issues {
        let full_key = format!("{}\\{}", item.hive, item.sub_key);
        let res = match &item.value_name {
            Some(val) => crate::registry::delete_value(&full_key, val),
            None => crate::registry::delete_key_tree(&full_key),
        };
        match res {
            Ok(()) => summary.deleted_count += 1,
            Err(e) => {
                let msg = e.to_string();
                let lower = msg.to_ascii_lowercase();
                let elev = lower.contains("os error 5")
                    || lower.contains("os error 740")
                    || lower.contains("access is denied")
                    || lower.contains("permission denied")
                    || msg.contains("拒绝访问");
                if elev {
                    summary.needs_elevation = true;
                }
                summary.failed_count += 1;
                summary.failed_items.push(item.clone());
                summary
                    .errors
                    .push(format!("{}: {}", item.full_reg_path(), msg));
            }
        }
    }

    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_quoted_and_unquoted_paths() {
        let exp = PathExpander::new();
        assert_eq!(
            extract_local_exe_path(r#""C:\Program Files\Demo\app.exe" --silent"#, &exp),
            Some(r"C:\Program Files\Demo\app.exe".to_string())
        );
        assert_eq!(
            extract_local_exe_path(r"D:\Tools\helper.exe /minimized", &exp),
            Some(r"D:\Tools\helper.exe".to_string())
        );
        assert_eq!(
            extract_local_exe_path(r"C:\Windows\System32\msiexec.exe /X {1234}", &exp),
            None
        );
    }

    #[test]
    fn extracts_mui_paths_safely() {
        assert_eq!(
            extract_mui_path(r"D:\Apps\OldApp\old.exe.FriendlyAppName"),
            Some(r"D:\Apps\OldApp\old.exe".to_string())
        );
        assert_eq!(
            extract_mui_path(r"C:\Windows\explorer.exe.FriendlyAppName"),
            None
        );
        assert_eq!(extract_mui_path("LangID"), None);
    }

    #[cfg(windows)]
    #[test]
    fn reg_backup_formatting() {
        assert_eq!(escape_reg_text(r#"C:\foo"bar"#), r#"C:\\foo\"bar"#);
        assert_eq!(
            decode_wide_string(&[0x61, 0, 0x62, 0, 0x63, 0, 0, 0]),
            "abc"
        );
        assert_eq!(hex_bytes(&[0x01, 0xAB]), "01,ab");
    }

    #[cfg(windows)]
    #[test]
    fn format_reg_value_dword_and_string() {
        use winreg::enums::*;
        let dword = winreg::RegValue {
            bytes: vec![1, 0, 0, 0],
            vtype: REG_DWORD,
        };
        assert_eq!(
            format_reg_value("Count", &dword).unwrap(),
            "\"Count\"=dword:00000001"
        );
        let sz = winreg::RegValue {
            bytes: vec![0x61, 0, 0x62, 0, 0, 0],
            vtype: REG_SZ,
        };
        assert_eq!(format_reg_value("Cmd", &sz).unwrap(), "\"Cmd\"=\"ab\"");
    }

    #[cfg(windows)]
    #[test]
    fn format_reg_value_keeps_qword_multi_sz_and_control_char_strings() {
        use winreg::enums::*;
        let qword = winreg::RegValue {
            bytes: vec![1, 0, 0, 0, 0, 0, 0, 0],
            vtype: REG_QWORD,
        };
        assert_eq!(
            format_reg_value("Big", &qword).unwrap(),
            "\"Big\"=hex(b):01,00,00,00,00,00,00,00"
        );

        let multi = winreg::RegValue {
            bytes: vec![0x61, 0, 0, 0],
            vtype: REG_MULTI_SZ,
        };
        assert_eq!(
            format_reg_value("List", &multi).unwrap(),
            "\"List\"=hex(7):61,00,00,00"
        );

        let expand = winreg::RegValue {
            bytes: vec![0x25, 0, 0x58, 0, 0x25, 0, 0, 0],
            vtype: REG_EXPAND_SZ,
        };
        assert_eq!(
            format_reg_value("Path", &expand).unwrap(),
            "\"Path\"=hex(2):25,00,58,00,25,00,00,00"
        );

        // REG_SZ containing a newline falls back to hex(1) instead of corrupting the .reg file
        let sz_nl = winreg::RegValue {
            bytes: vec![0x61, 0, 0x0a, 0, 0, 0],
            vtype: REG_SZ,
        };
        assert_eq!(
            format_reg_value("Odd", &sz_nl).unwrap(),
            "\"Odd\"=hex(1):61,00,0a,00,00,00"
        );
    }
}
