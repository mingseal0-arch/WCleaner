pub mod ai_cache;
pub mod application_catalog;
pub mod category;
pub mod detector;
pub mod direct_cleaner;
pub mod directory_explainer;
pub mod disk_analyzer;
pub mod duplicates;
pub mod empty_folders;
pub mod i18n;
pub mod large_files;
pub mod mft_scan;
pub mod migration;
pub mod models;
pub mod parser;
pub mod path_expander;
pub mod process_guard;
pub mod quarantine;
pub mod reg_cleaner;
pub mod registry;
pub mod safety;
pub mod scanner;
pub mod settings;
pub mod tweaks;
pub mod uninstall;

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

/// Converts a path to its `\\?\` extended-length form on Windows so file
/// operations survive the 260-char MAX_PATH limit. UNC paths become `\\?\UNC\`.
/// No-op on other platforms.
pub fn extended_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if s.len() >= 240 && !s.starts_with(r"\\?\") {
            if let Some(unc) = s.strip_prefix(r"\\") {
                return PathBuf::from(format!(r"\\?\UNC\{unc}"));
            }
            return PathBuf::from(format!(r"\\?\{s}"));
        }
        path.to_path_buf()
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        path.to_path_buf()
    }
}

#[cfg(test)]
mod integration_tests {
    use super::*;
    use crate::category::resolve_category;
    use crate::parser::Winapp2Parser;
    use crate::tweaks::TweakDatabase;

    #[test]
    fn embedded_winapp_cn_parses_all_rules_and_temp_defaults() {
        let entries = Winapp2Parser::parse(EMBEDDED_WINAPP_CN_INI, "winapp_cn.ini");
        assert!(
            entries.len() >= 55,
            "Expected at least 55 rules in winapp_cn.ini, got {}",
            entries.len()
        );
        let has_temp_default = entries
            .iter()
            .any(|e| e.name.contains("%Temp%") && e.default_selected);
        let has_appdata_default = entries
            .iter()
            .any(|e| e.name.contains("AppData") && e.default_selected);
        assert!(has_temp_default, "Missing default %Temp% rule");
        assert!(has_appdata_default, "Missing default AppData rule");

        // Ensure Windows Temp rules resolve to Windows, NOT 国产常用软件
        for e in entries.iter().filter(|e| e.name.contains("%Temp%")) {
            assert_eq!(resolve_category(e).key, "Windows");
        }
    }

    #[test]
    fn windows_update_cache_rules_are_present_safe_and_default_on() {
        let entries = Winapp2Parser::parse(EMBEDDED_WINAPP_CN_INI, "winapp_cn.ini");
        for needle in ["SoftwareDistribution\\Download", "DeliveryOptimization"] {
            let entry = entries
                .iter()
                .find(|e| e.name.contains(needle))
                .unwrap_or_else(|| panic!("missing update cache rule for {needle}"));
            assert!(
                entry.default_selected,
                "{needle} should be default-selected"
            );
            assert_eq!(resolve_category(entry).key, "Windows");
            assert!(!entry.file_keys.is_empty());
            assert!(entry.file_keys.iter().all(|fk| fk.flags.recurse));
        }
    }

    #[test]
    fn embedded_winapp2_and_tweaks_load_cleanly() {
        let winapp2 = Winapp2Parser::parse(EMBEDDED_WINAPP2_INI, "Winapp2.ini");
        assert!(
            winapp2.len() >= 3500,
            "Expected 3500+ Winapp2 rules, got {}",
            winapp2.len()
        );

        let tweaks = TweakDatabase::load_default();
        assert!(
            tweaks.rules.len() >= 90,
            "Expected 90+ tweak rules, got {}",
            tweaks.rules.len()
        );
    }
}
