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
        save_rule_snapshot(rule);
        for op in &rule.ops {
            execute_action(&op.path, &op.value_name, &op.recommended)?;
        }
        #[cfg(windows)]
        if rule.id.eq_ignore_ascii_case("Disable Hibernation") {
            let _ = run_powercfg_hibernate(false);
        }
        Ok(())
    }

    pub fn reset(rule: &TweakRule) -> Result<()> {
        if let Some(snapshot) = take_rule_snapshot(&rule.id) {
            for (op, prev) in rule.ops.iter().zip(snapshot) {
                match prev {
                    Some(RegValueData::Dword(v)) => {
                        execute_action(&op.path, &op.value_name, &TweakActionValue::Dword(v))?;
                    }
                    Some(RegValueData::Qword(v)) => {
                        execute_action(&op.path, &op.value_name, &TweakActionValue::Qword(v))?;
                    }
                    Some(RegValueData::String(s)) => {
                        execute_action(&op.path, &op.value_name, &TweakActionValue::String(s))?;
                    }
                    Some(RegValueData::ExpandString(s)) => {
                        execute_action(
                            &op.path,
                            &op.value_name,
                            &TweakActionValue::ExpandString(s),
                        )?;
                    }
                    Some(RegValueData::Binary(b)) => {
                        execute_action(&op.path, &op.value_name, &TweakActionValue::Binary(b))?;
                    }
                    None => {
                        execute_action(&op.path, &op.value_name, &TweakActionValue::DeleteValue)?;
                    }
                }
            }
        } else {
            // Fallback to embedded defaults when no snapshot was recorded.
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
        }
        #[cfg(windows)]
        if rule.id.eq_ignore_ascii_case("Disable Hibernation") {
            let _ = run_powercfg_hibernate(true);
        }
        Ok(())
    }

    /// Flushes the Windows DNS resolver cache (`ipconfig /flushdns`).
    pub fn flush_dns_cache() -> Result<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let status = std::process::Command::new("ipconfig")
                .args(["/flushdns"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()?;
            if status.success() {
                Ok("已刷新 DNS 缓存".into())
            } else {
                Err(anyhow!("ipconfig /flushdns failed: {status}"))
            }
        }
        #[cfg(not(windows))]
        Ok("non-windows".into())
    }

    /// Switches the active Windows power plan (`balanced` or `high_perf`).
    pub fn set_power_plan(high_perf: bool) -> Result<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let (guid, label) = if high_perf {
                ("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c", "高性能")
            } else {
                ("381b4222-f694-41f0-9685-ff5bb260df2e", "平衡")
            };
            let status = std::process::Command::new("powercfg")
                .args(["/setactive", guid])
                .creation_flags(CREATE_NO_WINDOW)
                .status()?;
            if status.success() {
                Ok(format!("已切换至「{label}」电源计划"))
            } else {
                Err(anyhow!("powercfg /setactive failed: {status}"))
            }
        }
        #[cfg(not(windows))]
        {
            let _ = high_perf;
            Ok("non-windows".into())
        }
    }

    /// Returns the active Windows power plan: `Some(true)` for High Performance,
    /// `Some(false)` for Balanced, `None` for any other/custom plan.
    pub fn get_active_power_plan() -> Option<bool> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let out = std::process::Command::new("powercfg")
                .args(["/getactivescheme"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let text = String::from_utf8_lossy(&out.stdout).to_ascii_lowercase();
            if text.contains("8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c") {
                Some(true)
            } else if text.contains("381b4222-f694-41f0-9685-ff5bb260df2e") {
                Some(false)
            } else {
                None
            }
        }
        #[cfg(not(windows))]
        None
    }

    /// Queries SSD TRIM (`DisableDeleteNotify`) state: `Some(true)` enabled, `Some(false)` disabled.
    pub fn query_ssd_trim_state() -> Option<bool> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let out = std::process::Command::new("fsutil")
                .args(["behavior", "query", "DisableDeleteNotify"])
                .creation_flags(CREATE_NO_WINDOW)
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout);
            if text.contains("= 0") {
                Some(true)
            } else if text.contains("= 1") {
                Some(false)
            } else {
                None
            }
        }
        #[cfg(not(windows))]
        None
    }

    /// Enables or disables SSD TRIM (`fsutil behavior set DisableDeleteNotify 0|1`).
    pub fn set_ssd_trim(enable: bool) -> Result<String> {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let val = if enable { "0" } else { "1" };
            let out = std::process::Command::new("fsutil")
                .args(["behavior", "set", "DisableDeleteNotify", val])
                .creation_flags(CREATE_NO_WINDOW)
                .output()?;
            if out.status.success() {
                Ok(if enable {
                    "已开启 SSD TRIM".into()
                } else {
                    "已关闭 SSD TRIM".into()
                })
            } else {
                Err(anyhow!("需以管理员权限运行才能修改 SSD TRIM 状态"))
            }
        }
        #[cfg(not(windows))]
        {
            let _ = enable;
            Ok("non-windows".into())
        }
    }

    /// Checks whether SSD TRIM (`DisableDeleteNotify`) is enabled.
    pub fn query_ssd_trim() -> Result<String> {
        match Self::query_ssd_trim_state() {
            Some(true) => Ok("SSD TRIM 当前已开启".into()),
            Some(false) => Ok("SSD TRIM 当前已关闭".into()),
            None => Ok("已完成 TRIM 状态查询".into()),
        }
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

fn snapshot_file_path() -> std::path::PathBuf {
    crate::app_data_dir().join("tweak_snapshots.json")
}

fn load_snapshots() -> HashMap<String, Vec<Option<RegValueData>>> {
    let path = snapshot_file_path();
    let Ok(raw) = std::fs::read_to_string(path) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_snapshots(map: &HashMap<String, Vec<Option<RegValueData>>>) {
    let path = snapshot_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = std::fs::write(path, json);
    }
}

fn save_rule_snapshot(rule: &TweakRule) {
    let mut map = load_snapshots();
    if map.contains_key(&rule.id) {
        // Keep the very first pre-tweak state intact across repeated applies.
        return;
    }
    let values: Vec<Option<RegValueData>> = rule
        .ops
        .iter()
        .map(|op| registry::read_value(&op.path, &op.value_name))
        .collect();
    map.insert(rule.id.clone(), values);
    save_snapshots(&map);
}

fn take_rule_snapshot(rule_id: &str) -> Option<Vec<Option<RegValueData>>> {
    let mut map = load_snapshots();
    let prev = map.remove(rule_id)?;
    save_snapshots(&map);
    Some(prev)
}

#[cfg(windows)]
fn run_powercfg_hibernate(enable: bool) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let arg = if enable { "on" } else { "off" };
    std::process::Command::new("powercfg")
        .args(["/h", arg])
        .creation_flags(CREATE_NO_WINDOW)
        .status()?;
    Ok(())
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

/// An entry discovered in `HKCU/HKLM\Software\Microsoft\Windows\CurrentVersion\Run`
/// or safely parked in `HKCU\Software\WCleaner\DisabledRun`.
#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    /// `"HKCU"` or `"HKLM"`
    pub scope: &'static str,
    pub enabled: bool,
}

const DISABLED_RUN_KEY: &str = r"Software\WCleaner\DisabledRun";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

pub fn list_startup_entries() -> Vec<StartupEntry> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let mut out = Vec::new();
        for (scope, root) in [("HKCU", RegKey::predef(HKEY_CURRENT_USER)), ("HKLM", RegKey::predef(HKEY_LOCAL_MACHINE))] {
            if let Ok(key) = root.open_subkey_with_flags(RUN_KEY, KEY_READ) {
                for (name, _) in key.enum_values().flatten() {
                    if let Ok(cmd) = key.get_value::<String, _>(&name) {
                        out.push(StartupEntry {
                            name,
                            command: cmd,
                            scope,
                            enabled: true,
                        });
                    }
                }
            }
        }
        // Disabled items saved safely under HKCU\Software\WCleaner\DisabledRun
        if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(DISABLED_RUN_KEY, KEY_READ) {
            for (name, _) in key.enum_values().flatten() {
                if let Ok(raw) = key.get_value::<String, _>(&name) {
                    let (scope, cmd) = if let Some(rest) = raw.strip_prefix("HKLM|") {
                        ("HKLM", rest.to_string())
                    } else if let Some(rest) = raw.strip_prefix("HKCU|") {
                        ("HKCU", rest.to_string())
                    } else {
                        ("HKCU", raw)
                    };
                    out.push(StartupEntry {
                        name,
                        command: cmd,
                        scope,
                        enabled: false,
                    });
                }
            }
        }
        // Windows Startup folders (per-user + all-users)
        for (scope, dir) in startup_folder_roots() {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let ext = p
                        .extension()
                        .and_then(|e| e.to_str())
                        .unwrap_or("")
                        .to_ascii_lowercase();
                    if !matches!(ext.as_str(), "lnk" | "url" | "exe" | "bat" | "cmd") {
                        continue;
                    }
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    out.push(StartupEntry {
                        name,
                        command: p.to_string_lossy().to_string(),
                        scope,
                        enabled: true,
                    });
                }
            }
        }
        // Disabled Startup-folder items saved under %LOCALAPPDATA%\WCleaner\DisabledStartup
        if let Some(dis_dir) = disabled_startup_folder() {
            if let Ok(rd) = std::fs::read_dir(&dis_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_file() {
                        continue;
                    }
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    out.push(StartupEntry {
                        name,
                        command: p.to_string_lossy().to_string(),
                        scope: "DIR",
                        enabled: false,
                    });
                }
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }
    #[cfg(not(windows))]
    Vec::new()
}

#[cfg(windows)]
fn startup_folder_roots() -> Vec<(&'static str, std::path::PathBuf)> {
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let p = std::path::PathBuf::from(appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if p.is_dir() {
            roots.push(("DIR", p));
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        let p = std::path::PathBuf::from(pd)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if p.is_dir() {
            roots.push(("DIR", p));
        }
    }
    roots
}

#[cfg(windows)]
fn disabled_startup_folder() -> Option<std::path::PathBuf> {
    dirs::data_local_dir().map(|d| d.join("WCleaner").join("DisabledStartup"))
}

/// Safely enables or disables a startup entry without losing its original command.
pub fn set_startup_enabled(entry: &StartupEntry, enable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        if entry.scope == "DIR" {
            let src = std::path::PathBuf::from(&entry.command);
            let dst_dir = if enable {
                startup_folder_roots()
                    .into_iter()
                    .next()
                    .map(|(_, p)| p)
                    .ok_or_else(|| anyhow!("找不到用户 Startup 目录"))?
            } else {
                disabled_startup_folder().ok_or_else(|| anyhow!("无法定位禁用缓存目录"))?
            };
            std::fs::create_dir_all(&dst_dir)?;
            let dst = dst_dir.join(&entry.name);
            std::fs::rename(&src, &dst)?;
            return Ok(());
        }
        use winreg::enums::*;
        use winreg::RegKey;
        let hive = if entry.scope == "HKLM" {
            RegKey::predef(HKEY_LOCAL_MACHINE)
        } else {
            RegKey::predef(HKEY_CURRENT_USER)
        };
        let cu = RegKey::predef(HKEY_CURRENT_USER);
        if enable {
            let run = hive.create_subkey(RUN_KEY)?.0;
            run.set_value(&entry.name, &entry.command)?;
            if let Ok(dis) = cu.open_subkey_with_flags(DISABLED_RUN_KEY, KEY_SET_VALUE) {
                let _ = dis.delete_value(&entry.name);
            }
        } else {
            let dis = cu.create_subkey(DISABLED_RUN_KEY)?.0;
            let encoded = format!("{}|{}", entry.scope, entry.command);
            dis.set_value(&entry.name, &encoded)?;
            if let Ok(run) = hive.open_subkey_with_flags(RUN_KEY, KEY_SET_VALUE) {
                let _ = run.delete_value(&entry.name);
            }
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (entry, enable);
        Ok(())
    }
}

/// A shell context menu entry under `HKCU`/`HKLM\Software\Classes\...\shell\*`.
#[derive(Debug, Clone)]
pub struct ContextMenuEntry {
    pub hive: &'static str,
    pub name: String,
    pub sub_key: String,
    pub location: &'static str,
    pub command: String,
    pub enabled: bool,
}

pub fn list_context_menu_entries() -> Vec<ContextMenuEntry> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let roots = [
            ("HKCU", HKEY_CURRENT_USER, r"Software\Classes\*\shell", "文件右键"),
            ("HKCU", HKEY_CURRENT_USER, r"Software\Classes\Directory\shell", "文件夹右键"),
            ("HKCU", HKEY_CURRENT_USER, r"Software\Classes\Directory\Background\shell", "目录空白处"),
            ("HKLM", HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\*\shell", "文件右键"),
            ("HKLM", HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\Directory\shell", "文件夹右键"),
            ("HKLM", HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\Directory\Background\shell", "目录空白处"),
            ("HKLM", HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\Drive\shell", "磁盘驱动器"),
            ("HKLM", HKEY_LOCAL_MACHINE, r"SOFTWARE\Classes\DesktopBackground\shell", "桌面空白处"),
        ];
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (hive_name, hkey, root_path, location) in roots {
            let root = RegKey::predef(hkey);
            let Ok(root_key) = root.open_subkey_with_flags(root_path, KEY_READ) else {
                continue;
            };
            for raw_name in root_key.enum_keys().flatten() {
                let sub_key = format!(r"{root_path}\{raw_name}");
                let dedup = format!("{hive_name}|{}", sub_key.to_ascii_lowercase());
                if !seen.insert(dedup) {
                    continue;
                }
                let Ok(item_key) = root.open_subkey_with_flags(&sub_key, KEY_READ) else {
                    continue;
                };
                let command = root
                    .open_subkey_with_flags(format!(r"{sub_key}\command"), KEY_READ)
                    .ok()
                    .and_then(|k| k.get_value::<String, _>("").ok())
                    .unwrap_or_default();
                let mui_verb: String = item_key.get_value("MUIVerb").unwrap_or_default();
                let default_label: String = item_key.get_value("").unwrap_or_default();
                // Prefer readable label over internal registry key name.
                let name = if !default_label.trim().is_empty() && !default_label.starts_with('@') {
                    default_label.trim().replace('&', "")
                } else if !mui_verb.trim().is_empty() && !mui_verb.starts_with('@') {
                    mui_verb.trim().replace('&', "")
                } else {
                    raw_name.clone()
                };
                let enabled = item_key.get_value::<String, _>("LegacyDisable").is_err();
                out.push(ContextMenuEntry {
                    hive: hive_name,
                    name,
                    sub_key,
                    location,
                    command,
                    enabled,
                });
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Losslessly enables or disables a context menu entry using Windows' native `LegacyDisable` value.
pub fn set_context_menu_enabled(entry: &ContextMenuEntry, enable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let root = if entry.hive == "HKLM" {
            RegKey::predef(HKEY_LOCAL_MACHINE)
        } else {
            RegKey::predef(HKEY_CURRENT_USER)
        };
        let key = root.open_subkey_with_flags(&entry.sub_key, KEY_SET_VALUE)?;
        if enable {
            let _ = key.delete_value("LegacyDisable");
        } else {
            key.set_value("LegacyDisable", &"")?;
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (entry, enable);
        Ok(())
    }
}
