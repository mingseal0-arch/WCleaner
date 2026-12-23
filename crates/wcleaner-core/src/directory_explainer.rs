//! Table-driven offline explanations for common Windows/data directories.
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::sync::OnceLock;
const DATA: &str = include_str!("../../../rules/migration/directory-explanations.json");
static EXPLANATION_CACHE: OnceLock<Result<ExplanationCatalog, String>> = OnceLock::new();
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum HintLevel {
    Info,
    Warning,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryRule {
    #[serde(default)]
    pub id: String,
    pub role_title: String,
    pub purpose: String,
    pub migration_advice: String,
    #[serde(default)]
    pub short_summary: Option<String>,
    #[serde(default)]
    pub hint_level: Option<HintLevel>,
    #[serde(default)]
    pub match_kind: String,
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    pub required_path_contains: Option<String>,
    #[serde(default)]
    pub path_anchors: Vec<String>,
    #[serde(default)]
    pub relative_paths: Vec<String>,
    #[serde(default)]
    pub subdirectories: Vec<SubdirectoryRule>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SubdirectoryRule {
    #[serde(default)]
    pub names: Vec<String>,
    #[serde(default)]
    pub prefixes: Vec<String>,
    #[serde(default)]
    pub relative_paths: Vec<String>,
    #[serde(default)]
    pub min_relative_depth: Option<usize>,
    #[serde(default)]
    pub max_relative_depth: Option<usize>,
    pub role_title: String,
    pub purpose: String,
    pub migration_advice: String,
    #[serde(default)]
    pub short_summary: Option<String>,
    #[serde(default)]
    pub hint_level: Option<HintLevel>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplanationCatalog {
    pub version: String,
    pub rules: Vec<DirectoryRule>,
    #[serde(default)]
    pub families: Vec<FamilyRule>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyRule {
    pub id: String,
    #[serde(default)]
    pub path_anchors: Vec<String>,
    #[serde(default)]
    pub min_relative_depth: Option<usize>,
    #[serde(default)]
    pub max_relative_depth: Option<usize>,
    #[serde(default)]
    pub subdirectories: Vec<SubdirectoryRule>,
    #[serde(default)]
    pub is_generic_fallback: bool,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DirectoryExplanation {
    pub role_title: String,
    pub purpose: String,
    pub migration_advice: String,
    pub hint_level: HintLevel,
    pub source_rule_id: String,
}
pub fn load_explanations() -> Result<ExplanationCatalog, String> {
    EXPLANATION_CACHE
        .get_or_init(|| {
            let c: ExplanationCatalog =
                serde_json::from_str(DATA).map_err(|e| format!("explanation catalog parse: {e}"))?;
            if c.version.is_empty() {
                return Err("missing explanation catalog version".into());
            }
            Ok(c)
        })
        .clone()
}
fn components(p: &Path) -> Vec<String> {
    p.to_string_lossy()
        .replace('/', "\\")
        .split('\\')
        .filter(|x| !x.is_empty())
        .map(str::to_lowercase)
        .collect()
}
fn within_anchor(path: &[String], anchor: &str) -> Option<usize> {
    let a: Vec<_> = anchor
        .replace('/', "\\")
        .split('\\')
        .filter(|x| !x.is_empty())
        .map(str::to_lowercase)
        .collect();
    if a.is_empty() {
        return None;
    }
    path.windows(a.len())
        .position(|w| w == a)
        .map(|i| i + a.len())
}
fn expl(
    role: &str,
    purpose: &str,
    advice: &str,
    level: Option<HintLevel>,
    id: &str,
) -> DirectoryExplanation {
    DirectoryExplanation {
        role_title: role.into(),
        purpose: purpose.into(),
        migration_advice: advice.into(),
        hint_level: level.unwrap_or(HintLevel::Info),
        source_rule_id: id.into(),
    }
}
pub fn explain(path: &Path) -> Result<Option<DirectoryExplanation>, String> {
    let c = load_explanations()?;
    let parts = components(path);
    let leaf = parts.last().cloned().unwrap_or_default();
    let full = path.to_string_lossy().replace('/', "\\").to_lowercase();
    for r in &c.rules {
        let matched = match r.match_kind.to_ascii_lowercase().as_str() {
            "volumeroot" => {
                parts.len() == 2 && r.names.iter().any(|n| n.eq_ignore_ascii_case(&leaf))
            }
            "userprofilechild" => {
                parts.len() == 4
                    && parts
                        .get(1)
                        .is_some_and(|p| p.eq_ignore_ascii_case("users"))
                    && r.names.iter().any(|n| n.eq_ignore_ascii_case(&leaf))
            }
            "appdatarelative" => {
                let is_user_appdata = parts.len() >= 5
                    && parts
                        .get(1)
                        .is_some_and(|p| p.eq_ignore_ascii_case("users"))
                    && parts
                        .get(3)
                        .is_some_and(|p| p.eq_ignore_ascii_case("appdata"));
                let rel = parts.iter().skip(4).cloned().collect::<Vec<_>>().join("\\");
                is_user_appdata
                    && r.names
                        .iter()
                        .any(|n| n.replace('/', "\\").eq_ignore_ascii_case(&rel))
            }
            "pathcontains" => r.names.iter().any(|n| full.contains(&n.to_lowercase())),
            "leaf" => r.names.iter().any(|n| n.eq_ignore_ascii_case(&leaf)),
            "leaforprefix" => {
                r.names.iter().any(|n| n.eq_ignore_ascii_case(&leaf))
                    || r.prefixes
                        .iter()
                        .any(|n| leaf.starts_with(&n.to_lowercase()))
            }
            "leafwithpathcontains" => {
                r.names.iter().any(|n| n.eq_ignore_ascii_case(&leaf))
                    && r.required_path_contains
                        .as_ref()
                        .is_some_and(|s| full.contains(&s.to_lowercase()))
            }
            _ => false,
        };
        if matched {
            return Ok(Some(expl(
                &r.role_title,
                &r.purpose,
                &r.migration_advice,
                r.hint_level,
                r.id.as_str(),
            )));
        }
    }
    for f in &c.families {
        for anchor in &f.path_anchors {
            if let Some(start) = within_anchor(&parts, anchor) {
                let tail = &parts[start..];
                let depth = tail.len();
                let tail_str = tail.join("\\");
                let tail_leaf = tail.last().map(String::as_str).unwrap_or_default();
                for s in &f.subdirectories {
                    let min_d = s.min_relative_depth.or(f.min_relative_depth);
                    let max_d = s.max_relative_depth.or(f.max_relative_depth);
                    let depth_ok = min_d.is_none_or(|m| depth >= m)
                        && max_d.is_none_or(|m| depth <= m);
                    let rel_match = s
                        .relative_paths
                        .iter()
                        .any(|p| tail_str.eq_ignore_ascii_case(&p.replace('/', "\\")));
                    let name_match = depth_ok
                        && (s
                            .names
                            .iter()
                            .any(|n| tail_leaf.eq_ignore_ascii_case(n))
                            || s.prefixes
                                .iter()
                                .any(|p| tail_leaf.starts_with(&p.to_lowercase())));
                    if rel_match || name_match {
                        return Ok(Some(expl(
                            &s.role_title,
                            &s.purpose,
                            &s.migration_advice,
                            s.hint_level,
                            &f.id,
                        )));
                    }
                }
            }
        }
    }
    Ok(None)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn explanation_catalog_loads() {
        let c = load_explanations().unwrap();
        assert_eq!(c.rules.len(), 60);
        assert_eq!(c.families.len(), 16);
        assert!(c.version.contains("explanations"));
    }
    #[test]
    fn explains_system_and_ai_model_folders() {
        let w = explain(Path::new(r"C:\Windows")).unwrap().unwrap();
        assert_eq!(w.role_title, "Windows 操作系统核心");
        let m = explain(Path::new(r"D:\ComfyUI\models")).unwrap();
        assert!(m.is_some());
    }
}
