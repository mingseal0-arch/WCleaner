use crate::i18n::Lang;
use crate::registry::{self, RegValueData};
use anyhow::{anyhow, Result};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TweakActionValue {
    Dword(u32),
    Qword(u64),
    String(String),
    ExpandString(String),
    Binary(Vec<u8>),
    DeleteValue,
    DeleteKey,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakRegOp {
    pub path: String,
    pub value_name: String,
    pub recommended: TweakActionValue,
    pub default_value: Option<TweakActionValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TweakRule {
    pub id: String,
    pub category: String,
    pub description: String,
    pub restart: Option<String>,
    pub requires_keys: Vec<String>,
    pub default_selected: bool,
    pub ops: Vec<TweakRegOp>,
    pub needs_admin: bool,
    /// Allowed Windows major versions (10/11); None = applies to all versions.
    #[serde(default)]
    pub os_versions: Option<Vec<u8>>,
    /// Mutually exclusive group; only one rule per group may be selected.
    #[serde(default)]
    pub group: Option<String>,
}

impl TweakRule {
    /// Whether this rule applies to the running Windows version.
    pub fn applies_to_current_os(&self) -> bool {
        match &self.os_versions {
            None => true,
            Some(versions) => match current_os_version() {
                Some(v) => versions.contains(&v),
                None => true,
            },
        }
    }
}

/// Running Windows major version (10/11) from the registry build number;
/// Win11 starts at build 22000. Cached; None when undetectable (no filtering).
fn current_os_version() -> Option<u8> {
    static CACHE: OnceLock<Option<u8>> = OnceLock::new();
    *CACHE.get_or_init(|| {
        let raw = registry::read_value(
            "HKLM\\SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion",
            "CurrentBuildNumber",
        );
        let build = match raw {
            Some(RegValueData::String(s)) => s.trim().parse::<u32>().ok(),
            Some(RegValueData::Dword(v)) => Some(v),
            _ => None,
        };
        build.map(|b| if b >= 22000 { 11 } else { 10 })
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TweakState {
    Applied,
    Open,
}

pub struct TweakDatabase {
    pub rules: Vec<TweakRule>,
    translations: HashMap<String, (Option<String>, Option<String>)>,
}

impl TweakDatabase {
    pub fn load(rules_path: &Path, lang_path: Option<&Path>) -> Result<Self> {
        let content = std::fs::read_to_string(rules_path)?;
        let lang_content = lang_path.and_then(|p| std::fs::read_to_string(p).ok());
        Ok(Self::from_str(&content, lang_content.as_deref()))
    }

    /// Loads from embedded or in-memory INI strings (used in standalone single-EXE mode).
    pub fn from_str(rules_ini: &str, lang_ini: Option<&str>) -> Self {
        let rules = parse_win_rules(rules_ini);
        let translations = lang_ini.map(parse_rule_translations).unwrap_or_default();
        Self {
            rules,
            translations,
        }
    }

    /// Loads external override files if present, otherwise uses built-in embedded rules.
    pub fn load_default() -> Self {
        if let Some(rules_path) = crate::resolve_data_file("tweaks/WinRules.ini")
            .or_else(|| crate::resolve_data_file("WinRules.ini"))
        {
            let lang_path = crate::resolve_data_file("tweaks/Lang/zh-CN.ini");
            if let Ok(db) = Self::load(&rules_path, lang_path.as_deref()) {
                return db;
            }
        }
        Self::from_str(
            crate::EMBEDDED_WIN_RULES_INI,
            Some(crate::EMBEDDED_WIN_RULES_ZH_CN_INI),
        )
    }

    pub fn display_name<'a>(&'a self, rule: &'a TweakRule, lang: Lang) -> &'a str {
        if lang == Lang::ZhCn {
            if let Some((Some(name), _)) = self.translations.get(&rule.id.to_ascii_lowercase()) {
                return name.as_str();
            }
        }
        &rule.id
    }

    pub fn display_detail<'a>(&'a self, rule: &'a TweakRule, lang: Lang) -> &'a str {
        if lang == Lang::ZhCn {
            if let Some((_, Some(detail))) = self.translations.get(&rule.id.to_ascii_lowercase()) {
                return detail.as_str();
            }
        }
        &rule.description
    }

    pub fn check_state(rule: &TweakRule) -> TweakState {
        if rule.ops.is_empty() {
            return TweakState::Open;
        }
        let all_match = rule.ops.iter().all(check_op_applied);
        if all_match {
            TweakState::Applied
        } else {
            TweakState::Open
        }
    }

    pub fn apply(rule: &TweakRule) -> Result<()> {
        for op in &rule.ops {
            execute_action(&op.path, &op.value_name, &op.recommended)?;
        }
        Ok(())
    }

    pub fn reset(rule: &TweakRule) -> Result<()> {
        // Validate the complete rule before the first registry mutation so a
        // missing default cannot leave a multi-operation rule half-reset.
        let defaults: Vec<&TweakActionValue> = rule
            .ops
            .iter()
            .map(|op| {
                op.default_value
                    .as_ref()
                    .ok_or_else(|| anyhow!("Rule {} has no default value", rule.id))
            })
            .collect::<Result<_>>()?;

        for (op, default) in rule.ops.iter().zip(defaults) {
            execute_action(&op.path, &op.value_name, default)?;
        }
        Ok(())
    }

    pub fn restart_explorer() -> Result<()> {
        #[cfg(windows)]
        {
            use std::process::Command;
            let _ = Command::new("taskkill")
                .args(["/F", "/IM", "explorer.exe"])
                .status();
            Command::new("explorer.exe").spawn()?;
        }
        Ok(())
    }
}

fn check_op_applied(op: &TweakRegOp) -> bool {
    match &op.recommended {
        TweakActionValue::DeleteKey => !registry::key_exists(&op.path),
        TweakActionValue::DeleteValue => registry::read_value(&op.path, &op.value_name).is_none(),
        TweakActionValue::Dword(v) => {
            registry::read_value(&op.path, &op.value_name) == Some(RegValueData::Dword(*v))
        }
        TweakActionValue::Qword(v) => {
            registry::read_value(&op.path, &op.value_name) == Some(RegValueData::Qword(*v))
        }
        TweakActionValue::String(s) => {
            registry::read_value(&op.path, &op.value_name) == Some(RegValueData::String(s.clone()))
        }
        TweakActionValue::ExpandString(s) => {
            registry::read_value(&op.path, &op.value_name)
                == Some(RegValueData::ExpandString(s.clone()))
        }
        TweakActionValue::Binary(b) => {
            registry::read_value(&op.path, &op.value_name) == Some(RegValueData::Binary(b.clone()))
        }
    }
}

fn execute_action(path: &str, value_name: &str, action: &TweakActionValue) -> Result<()> {
    match action {
        TweakActionValue::DeleteKey => registry::delete_key_tree(path),
        TweakActionValue::DeleteValue => registry::delete_value(path, value_name),
        TweakActionValue::Dword(v) => {
            registry::write_value(path, value_name, &RegValueData::Dword(*v))
        }
        TweakActionValue::Qword(v) => {
            registry::write_value(path, value_name, &RegValueData::Qword(*v))
        }
        TweakActionValue::String(s) => {
            registry::write_value(path, value_name, &RegValueData::String(s.clone()))
        }
        TweakActionValue::ExpandString(s) => {
            registry::write_value(path, value_name, &RegValueData::ExpandString(s.clone()))
        }
        TweakActionValue::Binary(b) => {
            registry::write_value(path, value_name, &RegValueData::Binary(b.clone()))
        }
    }
}

fn parse_action_value(val_type: &str, raw: &str) -> Option<TweakActionValue> {
    let trimmed = raw.trim();
    if trimmed.eq_ignore_ascii_case("<delete>") {
        return Some(TweakActionValue::DeleteKey);
    }
    if trimmed.eq_ignore_ascii_case("<deletevalue>") {
        return Some(TweakActionValue::DeleteValue);
    }
    match val_type.to_ascii_lowercase().as_str() {
        "qword" => parse_u64(trimmed).map(TweakActionValue::Qword),
        "string" => Some(TweakActionValue::String(trimmed.to_string())),
        "expandstring" => Some(TweakActionValue::ExpandString(trimmed.to_string())),
        "binary" => {
            let bytes: Option<Vec<u8>> = trimmed
                .split_whitespace()
                .map(|hex| u8::from_str_radix(hex, 16).ok())
                .collect();
            bytes.map(TweakActionValue::Binary)
        }
        _ => parse_u64(trimmed).map(|v| TweakActionValue::Dword(v as u32)),
    }
}

fn parse_u64(s: &str) -> Option<u64> {
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        s.parse::<u64>().ok()
    }
}

fn strip_inline_comment(val: &str) -> &str {
    // A comment may follow a value when a space comes before ';'
    if let Some(idx) = val.find(" ;") {
        val[..idx].trim()
    } else if let Some(idx) = val.find("\t;") {
        val[..idx].trim()
    } else {
        val.trim()
    }
}

fn parse_win_rules(content: &str) -> Vec<TweakRule> {
    let mut rules = Vec::new();
    let mut current_name: Option<String> = None;
    let mut kv: HashMap<String, String> = HashMap::new();

    let flush =
        |name: Option<String>, kv: &mut HashMap<String, String>, out: &mut Vec<TweakRule>| {
            let Some(id) = name else { return };
            if let Some(rule) = build_rule(id, kv) {
                out.push(rule);
            }
            kv.clear();
        };

    for raw_line in content.split(|c| c == '\r' || c == '\n') {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            flush(current_name.take(), &mut kv, &mut rules);
            current_name = Some(line[1..line.len() - 1].trim().to_string());
            continue;
        }
        if let Some(eq) = line.find('=') {
            let k = line[..eq].trim().to_ascii_lowercase();
            let v = strip_inline_comment(&line[eq + 1..]).to_string();
            kv.insert(k, v);
        }
    }
    flush(current_name.take(), &mut kv, &mut rules);
    rules
}

fn build_rule(id: String, kv: &HashMap<String, String>) -> Option<TweakRule> {
    let base_path = kv.get("path")?.clone();
    let base_type = kv
        .get("valuetype")
        .cloned()
        .unwrap_or_else(|| "DWORD".to_string());

    let mut ops = Vec::new();
    let mut idx = 1usize;
    loop {
        let suffix = if idx == 1 {
            String::new()
        } else {
            idx.to_string()
        };
        let Some(val_name) = kv.get(&format!("valuename{}", suffix)) else {
            break;
        };
        let path = kv
            .get(&format!("path{}", suffix))
            .cloned()
            .unwrap_or_else(|| base_path.clone());
        let vtype = kv
            .get(&format!("valuetype{}", suffix))
            .cloned()
            .unwrap_or_else(|| base_type.clone());
        let rec_raw = kv
            .get(&format!("recommendedvalue{}", suffix))
            .map(|s| s.as_str())
            .unwrap_or("");
        let Some(recommended) = parse_action_value(&vtype, rec_raw) else {
            break;
        };
        let default_value = kv
            .get(&format!("defaultvalue{}", suffix))
            .and_then(|s| parse_action_value(&vtype, s));

        ops.push(TweakRegOp {
            path,
            value_name: val_name.clone(),
            recommended,
            default_value,
        });
        idx += 1;
    }

    if ops.is_empty() {
        return None;
    }

    let needs_admin = ops.iter().any(|op| {
        let u = op.path.to_ascii_uppercase();
        u.starts_with("HKLM\\")
            || u.starts_with("HKEY_LOCAL_MACHINE\\")
            || u.starts_with("HKCR\\")
            || u.starts_with("HKEY_CLASSES_ROOT\\")
            || u.contains("\\POLICIES\\")
    });

    let requires_keys = kv
        .get("requireskey")
        .map(|s| s.split('|').map(|k| k.trim().to_string()).collect())
        .unwrap_or_default();

    let os_versions = kv.get("osversion").and_then(|s| {
        let mut versions = Vec::new();
        for part in s.split('|') {
            if let Ok(n) = part.trim().parse::<u8>() {
                versions.push(n);
            }
        }
        if versions.is_empty() {
            None
        } else {
            Some(versions)
        }
    });
    let group = kv.get("group").cloned();

    Some(TweakRule {
        id,
        category: kv
            .get("category")
            .cloned()
            .unwrap_or_else(|| "System".into()),
        description: kv.get("description").cloned().unwrap_or_default(),
        restart: kv.get("restart").cloned(),
        requires_keys,
        default_selected: kv
            .get("defaultselected")
            .map(|s| s.eq_ignore_ascii_case("true"))
            .unwrap_or(false),
        ops,
        needs_admin,
        os_versions,
        group,
    })
}

fn parse_rule_translations(content: &str) -> HashMap<String, (Option<String>, Option<String>)> {
    let mut map: HashMap<String, (Option<String>, Option<String>)> = HashMap::new();
    let mut current: Option<String> = None;

    for raw_line in content.split(|c| c == '\r' || c == '\n') {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if line.starts_with('[') && line.ends_with(']') && line.len() > 2 {
            current = Some(line[1..line.len() - 1].trim().to_ascii_lowercase());
            continue;
        }
        let Some(key_name) = &current else { continue };
        if let Some(eq) = line.find('=') {
            let k = line[..eq].trim();
            let v = line[eq + 1..].trim().to_string();
            let entry = map.entry(key_name.clone()).or_insert((None, None));
            if k.eq_ignore_ascii_case("name") {
                entry.0 = Some(v);
            } else if k.eq_ignore_ascii_case("detail") {
                entry.1 = Some(v);
            }
        }
    }
    map
}

pub fn localize_tweak_category<'a>(cat: &'a str, lang: Lang) -> &'a str {
    if lang != Lang::ZhCn {
        return cat;
    }
    match cat {
        "Ads" => "广告",
        "AI" => "AI",
        "Appearance" => "外观",
        "Edge" => "Edge",
        "Explorer" => "文件资源管理器",
        "Gaming" => "游戏",
        "Privacy" => "隐私",
        "System" => "系统",
        "Taskbar" => "任务栏",
        "Updates" => "更新",
        other => other,
    }
}
