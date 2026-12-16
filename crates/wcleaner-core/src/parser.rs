use crate::models::{CleanerEntry, ExcludeKeyEntry, FileKeyEntry, RegKeyEntry};
use anyhow::Result;
use std::path::Path;

pub struct Winapp2Parser;

impl Winapp2Parser {
    pub fn parse_file(path: &Path) -> Result<Vec<CleanerEntry>> {
        let content = std::fs::read_to_string(path)?;
        let file_name = path
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("unknown.ini")
            .to_string();
        let mut entries = Self::parse(&content, &file_name);

        // Winapp3 is aggressive; never auto-tick entries from Winapp3.ini
        if file_name.eq_ignore_ascii_case("Winapp3.ini") {
            for e in &mut entries {
                e.default_selected = false;
            }
        }
        Ok(entries)
    }

    pub fn parse(content: &str, source_file: &str) -> Vec<CleanerEntry> {
        let mut entries = Vec::new();
        let mut current: Option<CleanerEntry> = None;
        let mut raw = String::new();

        for raw_line in content.split(|c| c == '\r' || c == '\n') {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }

            if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
                if let Some(mut entry) = current.take() {
                    if entry.is_valid() {
                        entry.raw_text = raw.trim_end().to_string();
                        entries.push(entry);
                    }
                }
                raw.clear();
                raw.push_str(line);
                raw.push('\n');

                let header = line[1..line.len() - 1].trim();
                let lower = header.to_ascii_lowercase();
                if lower.starts_with("winapp2") || lower.starts_with("version") {
                    current = None;
                    continue;
                }

                let clean_name = header.trim_end_matches('*').trim_end().to_string();
                current = Some(CleanerEntry::new(clean_name, source_file.to_string()));
                continue;
            }

            let Some(entry) = current.as_mut() else {
                continue;
            };

            raw.push_str(line);
            raw.push('\n');

            let Some(eq_idx) = line.find('=') else {
                continue;
            };
            let key = line[..eq_idx].trim();
            let value = line[eq_idx + 1..].trim();
            if value.is_empty() {
                continue;
            }

            let key_lower = key.to_ascii_lowercase();
            match key_lower.as_str() {
                "langsecref" => {
                    if let Ok(n) = value.parse::<i32>() {
                        entry.lang_sec_ref = Some(n);
                    }
                }
                "section" => entry.section = Some(value.to_string()),
                "specialdetect" => entry.special_detect = Some(value.to_string()),
                "warning" => entry.warning = Some(value.to_string()),
                "default" => entry.default_selected = value.eq_ignore_ascii_case("true"),
                _ if is_numbered_key(&key_lower, "filekey", true) => {
                    entry.file_keys.push(FileKeyEntry::parse(value));
                }
                _ if is_numbered_key(&key_lower, "regkey", true) => {
                    entry.reg_keys.push(RegKeyEntry::parse(value));
                }
                _ if is_numbered_key(&key_lower, "excludekey", true) => {
                    entry.exclude_keys.push(ExcludeKeyEntry::parse(value));
                }
                _ if is_numbered_key(&key_lower, "detectfile", false) => {
                    entry.detect_files.push(value.to_string());
                }
                _ if is_numbered_key(&key_lower, "detect", false) => {
                    entry.detect_keys.push(value.to_string());
                }
                _ => {}
            }
        }

        if let Some(mut entry) = current.take() {
            if entry.is_valid() {
                entry.raw_text = raw.trim_end().to_string();
                entries.push(entry);
            }
        }

        entries
    }
}

fn is_numbered_key(key_lower: &str, prefix: &str, require_digits: bool) -> bool {
    if let Some(rest) = key_lower.strip_prefix(prefix) {
        if rest.is_empty() {
            !require_digits
        } else {
            rest.chars().all(|c| c.is_ascii_digit())
        }
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_basic_winapp2_entry() {
        let sample = r#"
[Demo App *]
LangSecRef=3021
DetectFile=%LocalAppData%\DemoApp
Default=True
FileKey1=%LocalAppData%\DemoApp\Cache|*.*|RECURSE
ExcludeKey1=FILE|%LocalAppData%\DemoApp\Cache|keep.dat
"#;
        let entries = Winapp2Parser::parse(sample, "test.ini");
        assert_eq!(entries.len(), 1);
        let e = &entries[0];
        assert_eq!(e.name, "Demo App");
        assert_eq!(e.lang_sec_ref, Some(3021));
        assert!(e.default_selected);
        assert_eq!(e.file_keys.len(), 1);
        assert!(e.file_keys[0].flags.recurse);
        assert!(!e.file_keys[0].flags.remove_self);
        assert_eq!(e.exclude_keys.len(), 1);
    }

    #[test]
    fn warning_text_is_preserved_for_gui_localization() {
        let entries = Winapp2Parser::parse(
            "[Demo]\nWarning=Close the browser first.\nDetectFile=%Temp%\\Demo\nFileKey1=%Temp%\\Demo|*",
            "test.ini",
        );
        assert_eq!(
            entries[0].warning.as_deref(),
            Some("Close the browser first.")
        );
    }
}
