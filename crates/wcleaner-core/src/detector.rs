use crate::models::CleanerEntry;
use crate::path_expander::PathExpander;
use crate::registry;
use std::collections::HashMap;
use std::sync::Mutex;

pub struct DetectionService {
    expander: PathExpander,
    reg_cache: Mutex<HashMap<String, bool>>,
    file_cache: Mutex<HashMap<String, bool>>,
}

impl Default for DetectionService {
    fn default() -> Self {
        Self::new()
    }
}

impl DetectionService {
    pub fn new() -> Self {
        Self {
            expander: PathExpander::new(),
            reg_cache: Mutex::new(HashMap::new()),
            file_cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_installed(&self, entry: &CleanerEntry) -> bool {
        if let Some(code) = &entry.special_detect {
            if self.check_special_detect(code) == Some(true) {
                return true;
            }
        }

        for reg in &entry.detect_keys {
            if self.check_reg_cached(reg) {
                return true;
            }
        }
        for file in &entry.detect_files {
            if self.check_file_cached(file) {
                return true;
            }
        }

        // Fallback: portable, Store, or relocated apps often miss legacy
        // Detect/DetectFile keys even when their FileKey cache directory exists.
        // Only match rules that actually point at an existing directory.
        for fk in &entry.file_keys {
            if self.check_dir_cached(&fk.path) {
                return true;
            }
        }
        false
    }

    /// Filters entries to those detected as installed, checking entries in
    /// parallel (each check is independent; the caches are mutex-guarded).
    /// Preserves the original entry order.
    pub fn filter_installed(&self, entries: Vec<CleanerEntry>) -> Vec<CleanerEntry> {
        use rayon::prelude::*;
        entries
            .into_par_iter()
            .filter(|e| self.is_installed(e))
            .collect()
    }

    fn check_reg_cached(&self, reg_path: &str) -> bool {
        let key = reg_path.to_ascii_lowercase();
        if let Ok(cache) = self.reg_cache.lock() {
            if let Some(&v) = cache.get(&key) {
                return v;
            }
        }
        let exists = registry::key_or_value_exists(reg_path);
        if let Ok(mut cache) = self.reg_cache.lock() {
            cache.insert(key, exists);
        }
        exists
    }

    fn check_file_cached(&self, raw_path: &str) -> bool {
        let key = raw_path.to_ascii_lowercase();
        if let Ok(cache) = self.file_cache.lock() {
            if let Some(&v) = cache.get(&key) {
                return v;
            }
        }
        let exists = self
            .expander
            .resolve_paths(raw_path)
            .into_iter()
            .any(|p| p.exists());
        if let Ok(mut cache) = self.file_cache.lock() {
            cache.insert(key, exists);
        }
        exists
    }

    fn check_dir_cached(&self, raw_path: &str) -> bool {
        let key = format!("dir:{}", raw_path.to_ascii_lowercase());
        if let Ok(cache) = self.file_cache.lock() {
            if let Some(&v) = cache.get(&key) {
                return v;
            }
        }
        let exists = self
            .expander
            .resolve_paths(raw_path)
            .into_iter()
            .any(|p| p.is_dir());
        if let Ok(mut cache) = self.file_cache.lock() {
            cache.insert(key, exists);
        }
        exists
    }

    fn check_special_detect(&self, code: &str) -> Option<bool> {
        match code.to_ascii_uppercase().as_str() {
            "DET_CHROME" | "DET_CHROME_BETA" | "DET_CHROME_CANARY" => {
                Some(self.check_file_cached(r"%LocalAppData%\Google\Chrome\User Data")
                    || self.check_file_cached(r"%LocalAppData%\Google\Chrome Beta\User Data")
                    || self.check_file_cached(r"%LocalAppData%\Google\Chrome SxS\User Data"))
            }
            "DET_FIREFOX" | "DET_MOZILLA" => {
                Some(self.check_file_cached(r"%AppData%\Mozilla\Firefox")
                    || self.check_file_cached(r"%LocalAppData%\Mozilla\Firefox"))
            }
            "DET_IE" => Some(self.check_reg_cached(
                r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths\IEXPLORE.EXE",
            )),
            "DET_THUNDERBIRD" => Some(self.check_file_cached(r"%AppData%\Thunderbird")),
            "DET_OPERA" => Some(
                self.check_file_cached(r"%AppData%\Opera Software\Opera Stable")
                    || self.check_file_cached(r"%AppData%\Opera Software\Opera GX Stable"),
            ),
            "DET_EDGE" | "DET_EDGE_BETA" | "DET_EDGE_DEV" | "DET_EDGE_CANARY" => {
                Some(self.check_file_cached(r"%LocalAppData%\Microsoft\Edge\User Data")
                    || self.check_file_cached(r"%LocalAppData%\Microsoft\Edge Beta\User Data")
                    || self.check_file_cached(r"%LocalAppData%\Microsoft\Edge Dev\User Data")
                    || self.check_file_cached(r"%LocalAppData%\Microsoft\Edge SxS\User Data"))
            }
            "DET_BRAVE" => Some(self.check_file_cached(r"%LocalAppData%\BraveSoftware\Brave-Browser\User Data")),
            "DET_VIVALDI" => Some(self.check_file_cached(r"%LocalAppData%\Vivaldi\User Data")),
            "DET_WINSTORE" => Some(self.check_file_cached(r"%LocalAppData%\Packages")),
            "DET_WINDOWS" | "DET_WIN10" | "DET_WIN11" => Some(true),
            _ => None,
        }
    }
}
