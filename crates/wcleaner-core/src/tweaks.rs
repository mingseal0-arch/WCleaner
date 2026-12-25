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
        let mut applied_count = 0usize;
        for op in &rule.ops {
            if let Err(err) = execute_action(&op.path, &op.value_name, &op.recommended) {
                // Roll back any ops that already ran so no rule is left half-applied.
                if applied_count > 0 {
                    if let Some(prev_vals) = peek_rule_snapshot(&rule.id) {
                        for (prev_op, prev_val) in
                            rule.ops[..applied_count].iter().zip(prev_vals.into_iter())
                        {
                            let _ = restore_single_op(prev_op, prev_val);
                        }
                    }
                }
                return Err(err);
            }
            applied_count += 1;
        }
        #[cfg(windows)]
        if rule.id.eq_ignore_ascii_case("Disable Hibernation") {
            let _ = run_powercfg_hibernate(false);
        }
        Ok(())
    }

    pub fn reset(rule: &TweakRule) -> Result<()> {
        if let Some(snapshot) = peek_rule_snapshot(&rule.id) {
            for (op, prev) in rule.ops.iter().zip(snapshot) {
                restore_single_op(op, prev)?;
            }
            // Only remove the snapshot once ALL ops restored successfully.
            remove_rule_snapshot(&rule.id);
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
            for proc in crate::process_guard::enumerate_running_processes() {
                if proc.name.eq_ignore_ascii_case("explorer.exe") {
                    let _ = crate::process_guard::terminate_pid(proc.pid);
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
            std::process::Command::new("explorer.exe").spawn()?;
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

fn restore_single_op(op: &TweakRegOp, prev: Option<RegValueData>) -> Result<()> {
    match prev {
        Some(RegValueData::Dword(v)) => {
            execute_action(&op.path, &op.value_name, &TweakActionValue::Dword(v))
        }
        Some(RegValueData::Qword(v)) => {
            execute_action(&op.path, &op.value_name, &TweakActionValue::Qword(v))
        }
        Some(RegValueData::String(s)) => {
            execute_action(&op.path, &op.value_name, &TweakActionValue::String(s))
        }
        Some(RegValueData::ExpandString(s)) => {
            execute_action(&op.path, &op.value_name, &TweakActionValue::ExpandString(s))
        }
        Some(RegValueData::Binary(b)) => {
            execute_action(&op.path, &op.value_name, &TweakActionValue::Binary(b))
        }
        None => execute_action(&op.path, &op.value_name, &TweakActionValue::DeleteValue),
    }
}

fn peek_rule_snapshot(rule_id: &str) -> Option<Vec<Option<RegValueData>>> {
    let map = load_snapshots();
    map.get(rule_id).cloned()
}

fn remove_rule_snapshot(rule_id: &str) {
    let mut map = load_snapshots();
    if map.remove(rule_id).is_some() {
        save_snapshots(&map);
    }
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

/// An entry discovered in `HKCU/HKLM (64/32-bit)\...\Run`, Startup folders,
/// or safely parked in `HKCU\Software\WCleaner\DisabledRun` / `DisabledStartup`.
#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub name: String,
    pub command: String,
    /// `"HKCU"`, `"HKLM"`, or `"DIR"`
    pub scope: &'static str,
    /// True when read from `HKLM\SOFTWARE\WOW6432Node\...\Run`
    pub is_wow64: bool,
    pub enabled: bool,
    /// True when disabled via Windows Task Manager (`StartupApproved`)
    pub disabled_by_taskmgr: bool,
    /// True when the referenced executable/shortcut exists (or cannot be verified as missing)
    pub target_exists: bool,
}

const DISABLED_RUN_KEY: &str = r"Software\WCleaner\DisabledRun";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_KEY_WOW64: &str = r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Run";
const APPROVED_RUN_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const APPROVED_RUN32_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32";
const APPROVED_FOLDER_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";

#[cfg(windows)]
fn is_startup_approved_disabled(root: winreg::HKEY, approved_sub: &str, name: &str) -> bool {
    use winreg::enums::*;
    let Ok(key) = winreg::RegKey::predef(root).open_subkey_with_flags(approved_sub, KEY_READ)
    else {
        return false;
    };
    let Ok(val) = key.get_raw_value(name) else {
        return false;
    };
    // Windows stores a 12-byte struct where byte[0] even = enabled (0x02/0x06), odd = disabled (0x03/0x01).
    val.bytes.first().is_some_and(|b| (b & 1) == 1)
}

#[cfg(windows)]
fn set_startup_approved(
    root: winreg::HKEY,
    approved_sub: &str,
    name: &str,
    enable: bool,
) -> Result<()> {
    use winreg::enums::*;
    use winreg::{RegKey, RegValue};
    let key = RegKey::predef(root).create_subkey(approved_sub)?.0;
    let mut bytes = [0u8; 12];
    bytes[0] = if enable { 0x02 } else { 0x03 };
    key.set_raw_value(
        name,
        &RegValue {
            bytes: bytes.to_vec(),
            vtype: REG_BINARY,
        },
    )?;
    Ok(())
}

fn startup_target_exists(command: &str, is_folder_item: bool) -> bool {
    if is_folder_item {
        return std::path::Path::new(command).exists();
    }
    let expander = crate::path_expander::PathExpander::new();
    match crate::reg_cleaner::extract_local_exe_path(command, &expander) {
        Some(exe) => std::path::Path::new(&exe).exists(),
        None => true,
    }
}

fn is_valid_startup_file(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "lnk" | "url" | "exe" | "bat" | "cmd"
            )
        })
}

pub fn list_startup_entries() -> Vec<StartupEntry> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();

        let reg_sources: &[(&str, winreg::HKEY, &str, u32, bool, &str)] = &[
            ("HKCU", HKEY_CURRENT_USER, RUN_KEY, KEY_READ, false, APPROVED_RUN_KEY),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                RUN_KEY,
                KEY_READ | KEY_WOW64_64KEY,
                false,
                APPROVED_RUN_KEY,
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                RUN_KEY_WOW64,
                KEY_READ | KEY_WOW64_64KEY,
                true,
                APPROVED_RUN32_KEY,
            ),
        ];
        for &(scope, hkey, run_sub, flags, is_wow64, approved_sub) in reg_sources {
            if let Ok(key) = RegKey::predef(hkey).open_subkey_with_flags(run_sub, flags) {
                for (name, _) in key.enum_values().flatten() {
                    if let Ok(cmd) = key.get_value::<String, _>(&name) {
                        let dedup = format!(
                            "{}|{}|{}",
                            scope,
                            is_wow64,
                            name.to_ascii_lowercase()
                        );
                        if !seen.insert(dedup) {
                            continue;
                        }
                        let tm_disabled = is_startup_approved_disabled(hkey, approved_sub, &name);
                        let target_exists = startup_target_exists(&cmd, false);
                        out.push(StartupEntry {
                            name,
                            command: cmd,
                            scope,
                            is_wow64,
                            enabled: !tm_disabled,
                            disabled_by_taskmgr: tm_disabled,
                            target_exists,
                        });
                    }
                }
            }
        }
        // Disabled items saved safely under HKCU\Software\WCleaner\DisabledRun
        if let Ok(key) =
            RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(DISABLED_RUN_KEY, KEY_READ)
        {
            for (name, _) in key.enum_values().flatten() {
                if let Ok(raw) = key.get_value::<String, _>(&name) {
                    let (scope, is_wow64, cmd) = if let Some(rest) = raw.strip_prefix("LM32|") {
                        ("HKLM", true, rest.to_string())
                    } else if let Some(rest) = raw.strip_prefix("HKLM|") {
                        ("HKLM", false, rest.to_string())
                    } else if let Some(rest) = raw.strip_prefix("HKCU|") {
                        ("HKCU", false, rest.to_string())
                    } else {
                        ("HKCU", false, raw)
                    };
                    let target_exists = startup_target_exists(&cmd, false);
                    out.push(StartupEntry {
                        name,
                        command: cmd,
                        scope,
                        is_wow64,
                        enabled: false,
                        disabled_by_taskmgr: false,
                        target_exists,
                    });
                }
            }
        }
        // Windows Startup folders (per-user + all-users)
        for (scope, root_hkey, dir) in startup_folder_roots_with_hive() {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_file() || !is_valid_startup_file(&p) {
                        continue;
                    }
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("")
                        .to_string();
                    let tm_disabled =
                        is_startup_approved_disabled(root_hkey, APPROVED_FOLDER_KEY, &name);
                    let cmd = p.to_string_lossy().to_string();
                    out.push(StartupEntry {
                        name,
                        command: cmd,
                        scope,
                        is_wow64: false,
                        enabled: !tm_disabled,
                        disabled_by_taskmgr: tm_disabled,
                        target_exists: true,
                    });
                }
            }
        }
        // Disabled Startup-folder items saved under %LOCALAPPDATA%\WCleaner\DisabledStartup
        // (strictly filter by executable/shortcut extensions so `origins.json` is never listed!)
        if let Some(dis_dir) = disabled_startup_folder() {
            if let Ok(rd) = std::fs::read_dir(&dis_dir) {
                for entry in rd.flatten() {
                    let p = entry.path();
                    if !p.is_file() || !is_valid_startup_file(&p) {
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
                        is_wow64: false,
                        enabled: false,
                        disabled_by_taskmgr: false,
                        target_exists: true,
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
fn startup_folder_roots_with_hive() -> Vec<(&'static str, winreg::HKEY, std::path::PathBuf)> {
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    let mut roots = Vec::new();
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let p = std::path::PathBuf::from(appdata)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if p.is_dir() {
            roots.push(("DIR", HKEY_CURRENT_USER, p));
        }
    }
    if let Some(pd) = std::env::var_os("ProgramData") {
        let p = std::path::PathBuf::from(pd)
            .join(r"Microsoft\Windows\Start Menu\Programs\Startup");
        if p.is_dir() {
            roots.push(("DIR", HKEY_LOCAL_MACHINE, p));
        }
    }
    roots
}

#[cfg(windows)]
fn startup_folder_roots() -> Vec<(&'static str, std::path::PathBuf)> {
    startup_folder_roots_with_hive()
        .into_iter()
        .map(|(s, _, p)| (s, p))
        .collect()
}

#[cfg(windows)]
fn disabled_startup_folder() -> Option<std::path::PathBuf> {
    dirs::data_local_dir().map(|d| d.join("WCleaner").join("DisabledStartup"))
}

#[cfg(windows)]
fn disabled_startup_origins_path() -> Option<std::path::PathBuf> {
    disabled_startup_folder().map(|d| d.join("origins.json"))
}

#[cfg(windows)]
fn load_startup_origins() -> HashMap<String, String> {
    let Some(p) = disabled_startup_origins_path() else {
        return HashMap::new();
    };
    let Ok(raw) = std::fs::read_to_string(p) else {
        return HashMap::new();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

#[cfg(windows)]
fn save_startup_origins(map: &HashMap<String, String>) {
    let Some(p) = disabled_startup_origins_path() else {
        return;
    };
    if let Some(parent) = p.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(map) {
        let _ = std::fs::write(p, json);
    }
}

/// Safely enables or disables a startup entry without losing its original command or location.
/// Respects Windows Task Manager `StartupApproved` state and 32/64-bit `Run` keys.
pub fn set_startup_enabled(entry: &StartupEntry, enable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;

        if entry.scope == "DIR" {
            if entry.disabled_by_taskmgr && enable {
                let is_common = std::env::var_os("ProgramData").is_some_and(|pd| {
                    entry
                        .command
                        .to_ascii_lowercase()
                        .starts_with(&pd.to_string_lossy().to_ascii_lowercase())
                });
                let root = if is_common {
                    HKEY_LOCAL_MACHINE
                } else {
                    HKEY_CURRENT_USER
                };
                return set_startup_approved(root, APPROVED_FOLDER_KEY, &entry.name, true);
            }
            let src = std::path::PathBuf::from(&entry.command);
            if enable {
                let mut origins = load_startup_origins();
                let dst_dir = origins
                    .get(&entry.name)
                    .map(std::path::PathBuf::from)
                    .filter(|p| p.is_dir())
                    .or_else(|| startup_folder_roots().into_iter().next().map(|(_, p)| p))
                    .ok_or_else(|| anyhow!("找不到 Startup 目录"))?;
                let dst = dst_dir.join(&entry.name);
                std::fs::rename(&src, &dst)?;
                if origins.remove(&entry.name).is_some() {
                    save_startup_origins(&origins);
                }
            } else {
                let dis_dir =
                    disabled_startup_folder().ok_or_else(|| anyhow!("无法定位禁用缓存目录"))?;
                std::fs::create_dir_all(&dis_dir)?;
                let origin_dir = src.parent().map(|p| p.to_string_lossy().to_string());
                let dst = dis_dir.join(&entry.name);
                std::fs::rename(&src, &dst)?;
                if let Some(orig) = origin_dir {
                    let mut origins = load_startup_origins();
                    origins.insert(entry.name.clone(), orig);
                    save_startup_origins(&origins);
                }
            }
            return Ok(());
        }

        let (hkey, run_sub, approved_sub, tag) = if entry.scope == "HKLM" {
            if entry.is_wow64 {
                (HKEY_LOCAL_MACHINE, RUN_KEY_WOW64, APPROVED_RUN32_KEY, "LM32")
            } else {
                (HKEY_LOCAL_MACHINE, RUN_KEY, APPROVED_RUN_KEY, "HKLM")
            }
        } else {
            (HKEY_CURRENT_USER, RUN_KEY, APPROVED_RUN_KEY, "HKCU")
        };

        // If the entry was disabled via Windows Task Manager, re-enable it right in StartupApproved.
        if entry.disabled_by_taskmgr && enable {
            return set_startup_approved(hkey, approved_sub, &entry.name, true);
        }

        let hive = RegKey::predef(hkey);
        let cu = RegKey::predef(HKEY_CURRENT_USER);
        if enable {
            // Restore into the exact original Run key FIRST; only delete the disabled backup after success.
            let run = hive.create_subkey(run_sub)?.0;
            run.set_value(&entry.name, &entry.command)?;
            if let Ok(dis) = cu.open_subkey_with_flags(DISABLED_RUN_KEY, KEY_SET_VALUE) {
                let _ = dis.delete_value(&entry.name);
            }
            let _ = set_startup_approved(hkey, approved_sub, &entry.name, true);
        } else {
            // Delete from the real Run key FIRST so unelevated HKLM calls fail cleanly
            // instead of leaving a ghost duplicate in DisabledRun.
            let flags = if entry.scope == "HKLM" {
                KEY_SET_VALUE | KEY_WOW64_64KEY
            } else {
                KEY_SET_VALUE
            };
            let run = hive.open_subkey_with_flags(run_sub, flags)?;
            run.delete_value(&entry.name)?;
            let dis = cu.create_subkey(DISABLED_RUN_KEY)?.0;
            let encoded = format!("{}|{}", tag, entry.command);
            if let Err(err) = dis.set_value(&entry.name, &encoded) {
                let _ = run.set_value(&entry.name, &entry.command);
                return Err(err.into());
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
    /// True when the command target exists (or cannot be checked as a local executable).
    pub target_exists: bool,
}

pub fn list_context_menu_entries() -> Vec<ContextMenuEntry> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let expander = crate::path_expander::PathExpander::new();
        let roots = [
            ("HKCU", HKEY_CURRENT_USER, KEY_READ, r"Software\Classes\*\shell", "文件右键"),
            ("HKCU", HKEY_CURRENT_USER, KEY_READ, r"Software\Classes\Directory\shell", "文件夹右键"),
            ("HKCU", HKEY_CURRENT_USER, KEY_READ, r"Software\Classes\Folder\shell", "文件夹右键"),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                KEY_READ,
                r"Software\Classes\Directory\Background\shell",
                "目录空白处",
            ),
            ("HKCU", HKEY_CURRENT_USER, KEY_READ, r"Software\Classes\Drive\shell", "磁盘驱动器"),
            (
                "HKCU",
                HKEY_CURRENT_USER,
                KEY_READ,
                r"Software\Classes\DesktopBackground\shell",
                "桌面空白处",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\*\shell",
                "文件右键",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\Directory\shell",
                "文件夹右键",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\Folder\shell",
                "文件夹右键",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\Directory\Background\shell",
                "目录空白处",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\Drive\shell",
                "磁盘驱动器",
            ),
            (
                "HKLM",
                HKEY_LOCAL_MACHINE,
                KEY_READ | KEY_WOW64_64KEY,
                r"SOFTWARE\Classes\DesktopBackground\shell",
                "桌面空白处",
            ),
        ];
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (hive_name, hkey, flags, root_path, location) in roots {
            let root = RegKey::predef(hkey);
            let Ok(root_key) = root.open_subkey_with_flags(root_path, flags) else {
                continue;
            };
            for raw_name in root_key.enum_keys().flatten() {
                let sub_key = format!(r"{root_path}\{raw_name}");
                let dedup = format!("{hive_name}|{}", sub_key.to_ascii_lowercase());
                if !seen.insert(dedup) {
                    continue;
                }
                let Ok(item_key) = root.open_subkey_with_flags(&sub_key, flags) else {
                    continue;
                };
                let command = root
                    .open_subkey_with_flags(format!(r"{sub_key}\command"), flags)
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
                // Use raw lookup so non-string LegacyDisable values are also recognized.
                let enabled = item_key.get_raw_value("LegacyDisable").is_err();
                let target_exists = match crate::reg_cleaner::extract_local_exe_path(&command, &expander)
                {
                    Some(exe) => std::path::Path::new(&exe).exists(),
                    None => true,
                };
                out.push(ContextMenuEntry {
                    hive: hive_name,
                    name,
                    sub_key,
                    location,
                    command,
                    enabled,
                    target_exists,
                });
            }
        }
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Status of one network diagnostic check.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NetworkCheckStatus {
    Ok,
    Warning,
    Failed,
}

/// One diagnostic row shown in the Network Diagnostics & Repair dialog.
#[derive(Debug, Clone)]
pub struct NetworkCheckItem {
    pub id: &'static str,
    pub title: &'static str,
    pub status: NetworkCheckStatus,
    pub detail: String,
    pub suggestion: String,
}

/// Optional repair actions chosen by the user.
#[derive(Debug, Clone, Default)]
pub struct NetworkRepairOptions {
    pub flush_dns: bool,
    pub disable_proxy: bool,
    pub refresh_arp_and_dns: bool,
    pub reset_winsock: bool,
}

/// Outcome of a network repair run.
#[derive(Debug, Clone, Default)]
pub struct NetworkRepairSummary {
    pub succeeded: Vec<String>,
    pub failed: Vec<String>,
    pub needs_reboot: bool,
}

/// Runs fast, read-only Windows network health checks.
pub fn diagnose_network() -> Vec<NetworkCheckItem> {
    #[cfg(windows)]
    {
        use std::net::{TcpStream, ToSocketAddrs};
        use std::os::windows::process::CommandExt;
        use std::time::{Duration, Instant};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        let mut out = Vec::new();

        // 1. Local IPv4 adapter address check via `ipconfig`
        let ip_out = std::process::Command::new("ipconfig")
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let (has_ipv4, ipv4_sample) = match ip_out {
            Ok(o) => {
                let text = String::from_utf8_lossy(&o.stdout);
                let mut found: Option<String> = None;
                for line in text.lines() {
                    let lower = line.to_ascii_lowercase();
                    if lower.contains("ipv4") || line.contains("IPv4") {
                        if let Some((_, rhs)) = line.split_once(':').or_else(|| line.split_once('：'))
                        {
                            let ip = rhs.trim().trim_end_matches("(首选)").trim();
                            if !ip.starts_with("127.") && !ip.starts_with("169.254.") && !ip.is_empty()
                            {
                                found = Some(ip.to_string());
                                break;
                            }
                        }
                    }
                }
                (found.is_some(), found.unwrap_or_default())
            }
            Err(_) => (false, String::new()),
        };
        out.push(NetworkCheckItem {
            id: "adapter",
            title: "本地网卡与 IP",
            status: if has_ipv4 {
                NetworkCheckStatus::Ok
            } else {
                NetworkCheckStatus::Failed
            },
            detail: if has_ipv4 {
                format!("已获取有效局域网 IP：{ipv4_sample}")
            } else {
                "未检测到有效的 IPv4 地址（可能未连网或 DHCP 异常）".into()
            },
            suggestion: if has_ipv4 {
                String::new()
            } else {
                "请检查网线 / Wi-Fi 连接，或重启路由器后重试".into()
            },
        });

        // 2. System HTTP proxy status check
        let proxy_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
        let proxy_enabled = matches!(
            registry::read_value(proxy_key, "ProxyEnable"),
            Some(RegValueData::Dword(1))
        );
        let proxy_server = match registry::read_value(proxy_key, "ProxyServer") {
            Some(RegValueData::String(s)) => s.trim().to_string(),
            _ => String::new(),
        };
        if proxy_enabled && !proxy_server.is_empty() {
            let probe_addr = proxy_server
                .split(';')
                .next()
                .unwrap_or(&proxy_server)
                .split('=')
                .next_back()
                .unwrap_or(&proxy_server)
                .trim()
                .trim_start_matches("http://")
                .trim_start_matches("https://");
            let reachable = probe_addr
                .to_socket_addrs()
                .ok()
                .and_then(|mut it| it.next())
                .is_some_and(|addr| {
                    TcpStream::connect_timeout(&addr, Duration::from_millis(800)).is_ok()
                });
            out.push(NetworkCheckItem {
                id: "proxy",
                title: "系统代理配置",
                status: if reachable {
                    NetworkCheckStatus::Ok
                } else {
                    NetworkCheckStatus::Warning
                },
                detail: if reachable {
                    format!("已启用代理且端口正常监听：{proxy_server}")
                } else {
                    format!("系统代理已开启但无法连接：{proxy_server}")
                },
                suggestion: if reachable {
                    String::new()
                } else {
                    "代理工具关闭后若未恢复直连会导致无法上网，可勾选关闭异常代理".into()
                },
            });
        } else {
            out.push(NetworkCheckItem {
                id: "proxy",
                title: "系统代理配置",
                status: NetworkCheckStatus::Ok,
                detail: "未启用系统代理（当前为直连模式）".into(),
                suggestion: String::new(),
            });
        }

        // 3. DNS resolution check
        let t0 = Instant::now();
        let dns_ok = ("www.msftconnecttest.com", 80u16)
            .to_socket_addrs()
            .ok()
            .and_then(|mut it| it.next())
            .is_some()
            || ("www.baidu.com", 80u16)
                .to_socket_addrs()
                .ok()
                .and_then(|mut it| it.next())
                .is_some();
        let dns_ms = t0.elapsed().as_millis();
        out.push(NetworkCheckItem {
            id: "dns",
            title: "DNS 域名解析",
            status: if dns_ok {
                NetworkCheckStatus::Ok
            } else {
                NetworkCheckStatus::Failed
            },
            detail: if dns_ok {
                format!("域名解析正常（耗时 {dns_ms} ms）")
            } else {
                "DNS 解析失败，可能导致网页无法打开".into()
            },
            suggestion: if dns_ok {
                String::new()
            } else {
                "建议勾选「刷新 DNS 缓存」与「重新注册 DNS / 清理 ARP」".into()
            },
        });

        // 4. External TCP connectivity check
        let t1 = Instant::now();
        let net_ok = ["223.5.5.5:53", "114.114.114.114:53", "1.1.1.1:53"]
            .iter()
            .any(|addr_s| {
                addr_s
                    .parse()
                    .ok()
                    .is_some_and(|addr| {
                        TcpStream::connect_timeout(&addr, Duration::from_millis(1200)).is_ok()
                    })
            });
        let net_ms = t1.elapsed().as_millis();
        out.push(NetworkCheckItem {
            id: "internet",
            title: "外网连通性",
            status: if net_ok {
                NetworkCheckStatus::Ok
            } else {
                NetworkCheckStatus::Failed
            },
            detail: if net_ok {
                format!("公网连接正常（延迟约 {net_ms} ms）")
            } else {
                "无法连接到公网节点（可能断网、防火墙拦截或网关异常）".into()
            },
            suggestion: if net_ok {
                String::new()
            } else {
                "可尝试刷新 DNS / 清理 ARP，必要时勾选重置 Winsock 后重启电脑".into()
            },
        });

        // 5. Hosts file readability & custom entry count
        let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
        let hosts_path = std::path::PathBuf::from(sys_root)
            .join("System32")
            .join("drivers")
            .join("etc")
            .join("hosts");
        match std::fs::read_to_string(&hosts_path) {
            Ok(content) => {
                let custom_lines = content
                    .lines()
                    .map(str::trim)
                    .filter(|l| !l.is_empty() && !l.starts_with('#'))
                    .count();
                out.push(NetworkCheckItem {
                    id: "hosts",
                    title: "Hosts 文件",
                    status: if custom_lines > 20 {
                        NetworkCheckStatus::Warning
                    } else {
                        NetworkCheckStatus::Ok
                    },
                    detail: format!("可读，包含 {custom_lines} 条自定义映射记录"),
                    suggestion: if custom_lines > 20 {
                        "自定义条目较多，如遇特定网站打不开建议核查 hosts 文件".into()
                    } else {
                        String::new()
                    },
                });
            }
            Err(_) => {
                out.push(NetworkCheckItem {
                    id: "hosts",
                    title: "Hosts 文件",
                    status: NetworkCheckStatus::Warning,
                    detail: "无法读取 hosts 文件".into(),
                    suggestion: "请检查文件权限或安全软件拦截".into(),
                });
            }
        }

        out
    }
    #[cfg(not(windows))]
    Vec::new()
}

/// Applies the user-selected safe Windows network repair steps.
pub fn repair_network(opts: &NetworkRepairOptions) -> NetworkRepairSummary {
    let mut summary = NetworkRepairSummary::default();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;

        if opts.flush_dns {
            match TweakDatabase::flush_dns_cache() {
                Ok(msg) => summary.succeeded.push(msg),
                Err(e) => summary.failed.push(format!("刷新 DNS 失败：{e}")),
            }
        }

        if opts.disable_proxy {
            let proxy_key = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings";
            match registry::write_value(proxy_key, "ProxyEnable", &RegValueData::Dword(0)) {
                Ok(()) => summary.succeeded.push("已关闭异常系统代理".into()),
                Err(e) => summary.failed.push(format!("关闭系统代理失败：{e}")),
            }
        }

        if opts.refresh_arp_and_dns {
            let r_dns = std::process::Command::new("ipconfig")
                .args(["/registerdns"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            let r_arp = std::process::Command::new("netsh")
                .args(["interface", "ip", "delete", "arpcache"])
                .creation_flags(CREATE_NO_WINDOW)
                .status();
            if r_dns.is_ok_and(|s| s.success()) {
                summary.succeeded.push("已重新注册 DNS".into());
            } else {
                summary
                    .failed
                    .push("重新注册 DNS 失败（需管理员权限）".into());
            }
            if r_arp.is_ok_and(|s| s.success()) {
                summary.succeeded.push("已清理 ARP 缓存".into());
            } else {
                summary
                    .failed
                    .push("清理 ARP 缓存失败（需管理员权限）".into());
            }
        }

        if opts.reset_winsock {
            match std::process::Command::new("netsh")
                .args(["winsock", "reset"])
                .creation_flags(CREATE_NO_WINDOW)
                .status()
            {
                Ok(s) if s.success() => {
                    summary
                        .succeeded
                        .push("已重置 Winsock 网络协议栈（重启电脑后生效）".into());
                    summary.needs_reboot = true;
                }
                _ => {
                    summary
                        .failed
                        .push("重置 Winsock 失败（需管理员权限）".into());
                }
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = opts;
    }
    summary
}

/// Losslessly enables or disables a context menu entry using Windows' native `LegacyDisable` value.
pub fn set_context_menu_enabled(entry: &ContextMenuEntry, enable: bool) -> Result<()> {
    #[cfg(windows)]
    {
        use winreg::enums::*;
        use winreg::RegKey;
        let (root, flags) = if entry.hive == "HKLM" {
            (RegKey::predef(HKEY_LOCAL_MACHINE), KEY_SET_VALUE | KEY_WOW64_64KEY)
        } else {
            (RegKey::predef(HKEY_CURRENT_USER), KEY_SET_VALUE)
        };
        let key = root.open_subkey_with_flags(&entry.sub_key, flags)?;
        if enable {
            match key.delete_value("LegacyDisable") {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.into()),
            }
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
