pub mod ai_cache;
pub mod category;
pub mod detector;
pub mod duplicates;
pub mod i18n;
pub mod models;
pub mod parser;
pub mod path_expander;
pub mod reg_cleaner;
pub mod registry;
pub mod scanner;
pub mod settings;
pub mod tweaks;

use std::path::{Path, PathBuf};

/// Built-in rule databases embedded directly into the binary so `WCleaner.exe`
/// runs as a 100% standalone single-file executable with zero external files required.
pub const EMBEDDED_WINAPP2_INI: &str = include_str!("../../../Winapp2.ini");
pub const EMBEDDED_WINAPP_CN_INI: &str = include_str!("../../../rules/winapp_cn.ini");
pub const EMBEDDED_WIN_RULES_INI: &str = include_str!("../../../rules/tweaks/WinRules.ini");
pub const EMBEDDED_WIN_RULES_ZH_CN_INI: &str = include_str!("../../../rules/tweaks/Lang/zh-CN.ini");

/// Resolves an optional external override file next to the executable, `./rules/`, or `%AppData%/WCleaner/`.
pub fn resolve_data_file(name: &str) -> Option<PathBuf> {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("rules").join(name));
            candidates.push(dir.join(name));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("rules").join(name));
        candidates.push(cwd.join(name));
    }
    candidates.push(app_data_dir().join(name));

    candidates.into_iter().find(|p| p.exists())
}

/// Returns the writable config/data directory.
/// Uses executable directory if `settings.json` exists next to exe (portable mode),
/// otherwise `%AppData%\WCleaner`.
pub fn app_data_dir() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("settings.json").exists() {
                return dir.to_path_buf();
            }
        }
    }
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("WCleaner")
}

/// Directory storing user-created custom `.ini` cleaner rules.
pub fn custom_rules_dir() -> PathBuf {
    app_data_dir().join("Custom")
}

/// Checks whether a given path is located in portable mode (next to exe).
pub fn is_portable_mode() -> bool {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("settings.json").exists()))
        .unwrap_or(false)
}

/// Ensures a directory exists on disk.
pub fn ensure_dir(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        std::fs::create_dir_all(path)?;
    }
    Ok(())
}
