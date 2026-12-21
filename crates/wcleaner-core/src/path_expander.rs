use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct PathExpander {
    /// Lowercased variable name (without surrounding `%`) -> expanded value.
    vars: HashMap<String, String>,
}

impl Default for PathExpander {
    fn default() -> Self {
        Self::new()
    }
}

impl PathExpander {
    pub fn new() -> Self {
        let mut map: HashMap<String, String> = HashMap::new();
        let mut add = |name: &str, val: Option<PathBuf>| {
            if let Some(p) = val {
                let s = p
                    .to_string_lossy()
                    .trim_end_matches(['\\', '/'])
                    .to_string();
                if !s.is_empty() {
                    map.insert(name.to_ascii_lowercase(), s);
                }
            }
        };

        add("AppData", dirs::config_dir());
        add("LocalAppData", dirs::data_local_dir());
        if let Some(local) = dirs::data_local_dir() {
            if let Some(parent) = local.parent() {
                add("LocalLowAppData", Some(parent.join("LocalLow")));
            }
        }
        add("UserProfile", dirs::home_dir());
        add("Documents", dirs::document_dir());
        add("Desktop", dirs::desktop_dir());
        add("Music", dirs::audio_dir());
        add("Pictures", dirs::picture_dir());
        add("Videos", dirs::video_dir());
        add("Temp", Some(std::env::temp_dir()));
        add("Tmp", Some(std::env::temp_dir()));

        for (k, v) in std::env::vars() {
            let clean = v.trim_end_matches(['\\', '/']).to_string();
            if !clean.is_empty() {
                map.entry(k.to_ascii_lowercase()).or_insert(clean);
            }
        }

        // Common Winapp2 aliases
        if let Some(pf86) = map.get("programfiles(x86)").cloned() {
            map.entry("programfilesx86".to_string()).or_insert(pf86);
        }
        if let Some(pd) = map.get("programdata").cloned() {
            map.entry("commonappdata".to_string()).or_insert(pd);
        }
        if let Some(sr) = map.get("systemroot").or_else(|| map.get("windir")).cloned() {
            map.entry("windir".to_string()).or_insert(sr.clone());
            map.entry("systemroot".to_string()).or_insert(sr.clone());
            map.entry("system".to_string())
                .or_insert(format!("{}\\System32", sr));
            map.entry("systemx86".to_string())
                .or_insert(format!("{}\\SysWOW64", sr));
        }

        Self { vars: map }
    }

    /// Expands `%var%` tokens in one pass with an O(1) lookup per token, instead of
    /// rescanning the whole string once per known variable (~60 full scans + allocs).
    pub fn expand_variables(&self, raw: &str) -> String {
        let mut out = String::with_capacity(raw.len());
        let mut rest = raw;
        while let Some(open) = rest.find('%') {
            out.push_str(&rest[..open]);
            let after = &rest[open + 1..];
            match after.find('%') {
                Some(close) => match self.vars.get(&after[..close].to_ascii_lowercase()) {
                    Some(val) => {
                        out.push_str(val);
                        rest = &after[close + 1..];
                    }
                    None => {
                        out.push('%');
                        rest = after;
                    }
                },
                None => {
                    out.push('%');
                    rest = after;
                }
            }
        }
        out.push_str(rest);

        // Bare drive like "C:" -> "C:\"
        let bytes = out.as_bytes();
        if bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
            out.push('\\');
        }
        out
    }

    pub fn resolve_paths(&self, raw_path: &str) -> Vec<PathBuf> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        self.resolve_recursive(&self.expand_variables(raw_path), &mut seen, &mut out);

        // Winapp2 uses %ProgramFiles% for both 64-bit and 32-bit installs
        if raw_path.to_ascii_lowercase().contains("%programfiles%") {
            let alt = replace_ignore_ascii_case(raw_path, "%programfiles%", "%programfiles(x86)%");
            self.resolve_recursive(&self.expand_variables(&alt), &mut seen, &mut out);
        }

        out
    }

    fn resolve_recursive(&self, path: &str, seen: &mut HashSet<String>, out: &mut Vec<PathBuf>) {
        let normalized = path.replace('/', "\\");
        let parts: Vec<&str> = normalized.split('\\').collect();
        let wc_idx = parts
            .iter()
            .position(|p| p.contains('*') || p.contains('?'));

        let Some(idx) = wc_idx else {
            let key = normalized.to_ascii_lowercase();
            if seen.insert(key) {
                out.push(PathBuf::from(normalized));
            }
            return;
        };

        let base_str = if idx == 0 {
            "\\".to_string()
        } else {
            let mut s = parts[..idx].join("\\");
            if s.len() == 2 && s.ends_with(':') {
                s.push('\\');
            }
            s
        };

        let base = Path::new(&base_str);
        if !base.is_dir() {
            return;
        }

        let pattern = parts[idx];
        let remaining = &parts[idx + 1..];

        let Ok(read_dir) = std::fs::read_dir(base) else {
            return;
        };

        for entry in read_dir.flatten() {
            let name = entry.file_name();
            let name_str = name.to_string_lossy();
            if !wildcard_match(&name_str, pattern) {
                continue;
            }
            let entry_path = entry.path();
            if remaining.is_empty() {
                let s = entry_path.to_string_lossy().to_string();
                let key = s.to_ascii_lowercase();
                if seen.insert(key) {
                    out.push(entry_path);
                }
            } else if entry_path.is_dir() {
                let next = format!("{}\\{}", entry_path.to_string_lossy(), remaining.join("\\"));
                self.resolve_recursive(&next, seen, out);
            }
        }
    }
}

pub fn replace_ignore_ascii_case(source: &str, needle_lower: &str, replacement: &str) -> String {
    if needle_lower.is_empty() {
        return source.to_string();
    }
    let src_lower = source.to_ascii_lowercase();
    let mut out = String::with_capacity(source.len());
    let mut last = 0;
    while let Some(pos) = src_lower[last..].find(needle_lower) {
        let abs = last + pos;
        out.push_str(&source[last..abs]);
        out.push_str(replacement);
        last = abs + needle_lower.len();
    }
    out.push_str(&source[last..]);
    out
}

/// Case-insensitive glob matcher supporting `*` and `?`.
pub fn wildcard_match(text: &str, pattern: &str) -> bool {
    if pattern == "*" || pattern == "*.*" {
        return true;
    }
    let t: Vec<char> = text.to_lowercase().chars().collect();
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star_idx {
            pi = si + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }

    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_known_variables_case_insensitively() {
        let exp = PathExpander::new();
        let temp = std::env::temp_dir()
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_string();
        assert_eq!(
            exp.expand_variables("%TEMP%\\logs"),
            format!("{temp}\\logs")
        );
        assert_eq!(
            exp.expand_variables("%temp%\\logs"),
            format!("{temp}\\logs")
        );
        // Unknown variables and unpaired percent signs stay literal
        assert_eq!(
            exp.expand_variables(r"%nosuchvar_xyz%\file"),
            r"%nosuchvar_xyz%\file"
        );
        assert_eq!(exp.expand_variables("100% done"), "100% done");
        // Bare drive normalization still applies
        assert_eq!(exp.expand_variables("C:"), "C:\\".to_string());
    }

    #[test]
    fn wildcard_matching_works() {
        assert!(wildcard_match("debug.log", "*.log"));
        assert!(wildcard_match("DEBUG.LOG", "*.log"));
        assert!(wildcard_match("cache_01.tmp", "cache_??.tmp"));
        assert!(!wildcard_match("cache_123.tmp", "cache_??.tmp"));
        assert!(wildcard_match("anything", "*.*"));
    }
}
