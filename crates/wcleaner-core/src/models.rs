use serde::{Deserialize, Serialize};

/// Winapp2 FileKey flags. A single FileKey may carry both flags at once,
/// e.g. `path|*.*|RECURSE|REMOVESELF`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileKeyFlags {
    pub recurse: bool,
    pub remove_self: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FileKeyEntry {
    pub path: String,
    pub pattern: String,
    pub flags: FileKeyFlags,
}

impl FileKeyEntry {
    pub fn parse(value: &str) -> Self {
        let parts: Vec<&str> = value.split('|').collect();
        let path = parts.first().map(|s| s.trim()).unwrap_or("").to_string();
        let mut pattern: Option<String> = None;
        let mut flags = FileKeyFlags::default();

        for part in parts.iter().skip(1) {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            match p.to_ascii_uppercase().as_str() {
                "RECURSE" => flags.recurse = true,
                "REMOVESELF" => flags.remove_self = true,
                _ => {
                    if pattern.is_none() {
                        pattern = Some(p.to_string());
                    }
                }
            }
        }

        Self {
            path,
            pattern: pattern.unwrap_or_else(|| "*.*".to_string()),
            flags,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegKeyEntry {
    pub hive: String,
    pub sub_key: String,
    pub value_name: Option<String>,
    pub raw: String,
}

impl RegKeyEntry {
    pub fn parse(value: &str) -> Self {
        let raw = value.trim().to_string();
        let (reg_path, value_name) = match raw.rfind('|') {
            Some(idx) => (
                raw[..idx].trim(),
                Some(raw[idx + 1..].trim().to_string()).filter(|s| !s.is_empty()),
            ),
            None => (raw.as_str(), None),
        };
        let (hive, sub_key) = match reg_path.find('\\') {
            Some(idx) => (
                reg_path[..idx].to_ascii_uppercase(),
                reg_path[idx + 1..].to_string(),
            ),
            None => (reg_path.to_ascii_uppercase(), String::new()),
        };
        Self {
            hive,
            sub_key,
            value_name,
            raw,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExcludeType {
    File,
    Path,
    Reg,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExcludeKeyEntry {
    pub kind: ExcludeType,
    pub path: String,
    pub pattern: Option<String>,
}

impl ExcludeKeyEntry {
    pub fn parse(value: &str) -> Self {
        let parts: Vec<&str> = value.split('|').collect();
        let kind = match parts
            .first()
            .map(|s| s.trim().to_ascii_uppercase())
            .as_deref()
        {
            Some("PATH") => ExcludeType::Path,
            Some("REG") => ExcludeType::Reg,
            _ => ExcludeType::File,
        };
        let path = parts.get(1).map(|s| s.trim()).unwrap_or("").to_string();
        let pattern = parts
            .get(2)
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());

        Self {
            kind,
            path,
            pattern,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CleanerEntry {
    pub name: String,
    pub lang_sec_ref: Option<i32>,
    pub section: Option<String>,
    pub special_detect: Option<String>,
    pub warning: Option<String>,
    pub default_selected: bool,
    pub detect_keys: Vec<String>,
    pub detect_files: Vec<String>,
    pub file_keys: Vec<FileKeyEntry>,
    pub reg_keys: Vec<RegKeyEntry>,
    pub exclude_keys: Vec<ExcludeKeyEntry>,
    pub source_file: String,
    pub raw_text: String,
}

impl CleanerEntry {
    pub fn new(name: String, source_file: String) -> Self {
        Self {
            name,
            lang_sec_ref: None,
            section: None,
            special_detect: None,
            warning: None,
            default_selected: false,
            detect_keys: Vec::new(),
            detect_files: Vec::new(),
            file_keys: Vec::new(),
            reg_keys: Vec::new(),
            exclude_keys: Vec::new(),
            source_file,
            raw_text: String::new(),
        }
    }

    pub fn is_valid(&self) -> bool {
        (!self.detect_keys.is_empty()
            || !self.detect_files.is_empty()
            || self.special_detect.is_some())
            && (!self.file_keys.is_empty() || !self.reg_keys.is_empty())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FoundFile {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ScanResult {
    pub entry_name: String,
    pub files: Vec<FoundFile>,
    pub reg_keys: Vec<RegKeyEntry>,
    pub total_bytes: u64,
    /// Raw paths of FileKeys flagged REMOVESELF, captured at scan time so the
    /// clean phase can prune empty dirs without re-looking-up the entry by name
    /// (which is O(n) per result and ambiguous when two rules share a name).
    pub remove_self_paths: Vec<String>,
    /// Directories whose contents were NOT measured because the scan depth cap
    /// was reached. Surfaced to the user so the size undercount is not silent.
    pub depth_truncated_dirs: usize,
}

impl ScanResult {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
            && self.reg_keys.is_empty()
            && self.remove_self_paths.is_empty()
            && self.depth_truncated_dirs == 0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum CleanMode {
    /// Move cleaned items into the same-volume quarantine (reversible).
    #[default]
    Quarantine,
    /// Delete immediately (current legacy behavior).
    Delete,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CleanResult {
    pub entry_name: String,
    pub deleted_files: usize,
    pub deleted_reg_keys: usize,
    pub freed_bytes: u64,
    pub skipped_files: usize,
    pub skipped_bytes: u64,
    pub permission_denied_files: usize,
    /// Items moved into the quarantine instead of deleted (Quarantine mode).
    pub quarantined_files: usize,
    pub quarantined_bytes: u64,
    /// Items refused by the system-path admission policy (never cleaned).
    pub protected_files: usize,
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;

    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.2} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{} B", bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_self_only_scan_is_not_empty() {
        let scan = ScanResult {
            remove_self_paths: vec![r"C:\\Temp\\Cache".into()],
            ..Default::default()
        };
        assert!(!scan.is_empty());
    }

    #[test]
    fn file_key_parses_pattern_and_multiple_flags() {
        let e = FileKeyEntry::parse(r"%AppData%\App\Logs|*.*|RECURSE|REMOVESELF");
        assert_eq!(e.path, r"%AppData%\App\Logs");
        assert_eq!(e.pattern, "*.*");
        assert!(e.flags.recurse);
        assert!(e.flags.remove_self);

        let e2 = FileKeyEntry::parse(r"%AppData%\App\Cache|*.tmp");
        assert_eq!(e2.pattern, "*.tmp");
        assert!(!e2.flags.recurse && !e2.flags.remove_self);

        let e3 = FileKeyEntry::parse(r"%AppData%\App\Tmp|REMOVESELF");
        assert_eq!(e3.pattern, "*.*");
        assert!(e3.flags.remove_self && !e3.flags.recurse);
    }
}
