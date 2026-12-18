use crate::i18n::Lang;
use crate::models::{CleanMode, ExcludeKeyEntry};
use crate::{app_data_dir, ensure_dir};
use anyhow::Result;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl Default for ThemeMode {
    fn default() -> Self {
        Self::System
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanHistoryItem {
    pub timestamp: DateTime<Local>,
    pub bytes_freed: u64,
    pub items_removed: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub language: Lang,
    pub theme: ThemeMode,
    pub enable_winapp2: bool,
    pub enable_winapp_cn: bool,
    pub custom_database_path: Option<String>,
    pub global_exclusions_enabled: bool,
    pub global_exclusions: Vec<String>,
    pub clean_history_enabled: bool,
    pub clean_history: Vec<CleanHistoryItem>,
    /// How rule-based cleaning removes files: quarantine (default, reversible)
    /// or immediate deletion. Older settings files fall back to the default.
    #[serde(default)]
    pub clean_mode: CleanMode,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            language: Lang::ZhCn,
            theme: ThemeMode::System,
            enable_winapp2: true,
            enable_winapp_cn: true,
            custom_database_path: None,
            global_exclusions_enabled: true,
            global_exclusions: Vec::new(),
            clean_history_enabled: true,
            clean_history: Vec::new(),
            clean_mode: CleanMode::default(),
        }
    }
}

impl AppSettings {
    pub fn settings_path() -> PathBuf {
        app_data_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::settings_path();
        if let Ok(text) = std::fs::read_to_string(&path) {
            if let Ok(s) = serde_json::from_str::<Self>(&text) {
                return s;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<()> {
        let dir = app_data_dir();
        ensure_dir(&dir)?;
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(Self::settings_path(), json)?;
        Ok(())
    }

    pub fn export_to(&self, path: &Path) -> Result<()> {
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }

    pub fn import_from(path: &Path) -> Result<Self> {
        let text = std::fs::read_to_string(path)?;
        let loaded: Self = serde_json::from_str(&text)?;
        loaded.save()?;
        Ok(loaded)
    }

    pub fn parsed_exclusions(&self) -> Vec<ExcludeKeyEntry> {
        if !self.global_exclusions_enabled {
            return Vec::new();
        }
        self.global_exclusions
            .iter()
            .map(|line| {
                let t = line.trim();
                if t.contains('|') {
                    ExcludeKeyEntry::parse(t)
                } else {
                    ExcludeKeyEntry::parse(&format!("PATH|{}", t))
                }
            })
            .collect()
    }

    pub fn record_clean(&mut self, bytes_freed: u64, items_removed: usize) {
        if !self.clean_history_enabled || (bytes_freed == 0 && items_removed == 0) {
            return;
        }
        self.clean_history.push(CleanHistoryItem {
            timestamp: Local::now(),
            bytes_freed,
            items_removed,
        });
        if self.clean_history.len() > 200 {
            let drain = self.clean_history.len() - 200;
            self.clean_history.drain(0..drain);
        }
        let _ = self.save();
    }
}
