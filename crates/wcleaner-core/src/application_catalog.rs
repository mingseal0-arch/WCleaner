//! Offline application migration compatibility catalog inspired by ShiftSpaceTool.
use serde::{Deserialize, Serialize};
use std::path::{Component, Path, PathBuf};
use std::sync::OnceLock;
const RULES_JSON: &str = include_str!("../../../rules/migration/application-rules.json");
static CATALOG_CACHE: OnceLock<Result<RuleCatalog, String>> = OnceLock::new();
static INSTALLED_CACHE: OnceLock<Vec<InstalledSoftwareEvidence>> = OnceLock::new();

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub enum CatalogAdmission {
    VerifiedEligible,
    VendorNativeRecommended,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplicationRule {
    pub application_id: String,
    pub display_name: String,
    pub level: CatalogAdmission,
    #[serde(default)]
    pub install_detection_names: Vec<String>,
    #[serde(default)]
    pub publisher_hints: Vec<String>,
    #[serde(default)]
    pub relative_allowed_data_paths: Vec<String>,
    #[serde(default)]
    pub relative_forbidden_subpaths: Vec<String>,
    #[serde(default)]
    pub path_contains_markers: Vec<String>,
    #[serde(default)]
    pub required_stopped_process_names: Vec<String>,
    #[serde(default)]
    pub native_guidance: Option<String>,
    #[serde(default)]
    pub verification_notes: Option<String>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleCatalog {
    pub version: String,
    pub rules: Vec<ApplicationRule>,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledSoftwareEvidence {
    pub display_name: String,
    pub publisher: Option<String>,
    pub install_root: PathBuf,
    pub source: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogMatch {
    pub rule_id: String,
    pub display_name: String,
    pub level: CatalogAdmission,
    pub matched_path: PathBuf,
    pub allowed_relative_path: Option<String>,
    pub evidence: Vec<String>,
    pub required_stopped_processes: Vec<String>,
    pub native_guidance: Option<String>,
    pub verification_notes: Option<String>,
}

pub fn load_catalog() -> Result<RuleCatalog, String> {
    CATALOG_CACHE
        .get_or_init(|| {
            let c: RuleCatalog = serde_json::from_str(RULES_JSON)
                .map_err(|e| format!("invalid embedded migration catalog: {e}"))?;
            if c.version.trim().is_empty() {
                return Err("migration catalog version is missing".into());
            }
            let mut ids = std::collections::HashSet::new();
            for r in &c.rules {
                if r.application_id.trim().is_empty()
                    || !ids.insert(r.application_id.to_lowercase())
                {
                    return Err(format!("invalid/duplicate rule id {}", r.application_id));
                }
                for p in r
                    .relative_allowed_data_paths
                    .iter()
                    .chain(&r.relative_forbidden_subpaths)
                {
                    if unsafe_relative(p) {
                        return Err(format!("unsafe relative path in {}: {p}", r.application_id));
                    }
                }
            }
            Ok(c)
        })
        .clone()
}

pub fn cached_installed_software() -> &'static [InstalledSoftwareEvidence] {
    INSTALLED_CACHE.get_or_init(discover_installed_software)
}
fn unsafe_relative(s: &str) -> bool {
    let p = Path::new(s);
    p.is_absolute()
        || p.components().any(|c| {
            matches!(
                c,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
}
fn normalize(p: &Path) -> Result<PathBuf, String> {
    let raw = p.to_string_lossy().replace('/', "\\");
    if raw.trim().is_empty() {
        return Err("empty path".into());
    }
    let mut o = PathBuf::new();
    for c in PathBuf::from(raw).components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                if matches!(o.components().next_back(), Some(Component::Normal(_))) {
                    o.pop();
                }
            }
            x => o.push(x.as_os_str()),
        }
    }
    Ok(o)
}
fn rel_within(path: &str, base: &str) -> bool {
    let path = path.replace('/', "\\").to_lowercase();
    let base = base.replace('/', "\\").to_lowercase();
    path == base
        || path
            .strip_prefix(&base)
            .is_some_and(|s| s.starts_with('\\'))
}
fn within(p: &Path, r: &Path) -> bool {
    let ps = p
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    let rs = r
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    ps == rs
        || ps
            .strip_prefix(&rs)
            .is_some_and(|rest| rest.starts_with('\\'))
}

fn strip_prefix_ci(p: &Path, r: &Path) -> Option<String> {
    let ps = p
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    let rs = r
        .to_string_lossy()
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase();
    let rest = ps.strip_prefix(&rs)?;
    if rest.is_empty() {
        Some(String::new())
    } else {
        rest.strip_prefix('\\').map(str::to_string)
    }
}
fn component_marker(path: &Path, marker: &str) -> bool {
    let p: Vec<_> = path
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_lowercase()),
            _ => None,
        })
        .collect();
    let m: Vec<_> = marker
        .replace('/', "\\")
        .split('\\')
        .filter(|x| !x.is_empty())
        .map(str::to_lowercase)
        .collect();
    !m.is_empty() && p.windows(m.len()).any(|w| w == m)
}

/// L2 vendor guidance wins. L1 requires a detected install root and an exact, component-bounded allowed data subtree.
pub fn match_path(
    path: &Path,
    installed: &[InstalledSoftwareEvidence],
) -> Result<Option<CatalogMatch>, String> {
    let c = load_catalog()?;
    let target = normalize(path)?;
    let mut roots: Vec<(&ApplicationRule, &InstalledSoftwareEvidence)> = Vec::new();
    for r in &c.rules {
        for e in installed {
            let n = r
                .install_detection_names
                .iter()
                .any(|s| e.display_name.to_lowercase().contains(&s.to_lowercase()));
            let p = r.publisher_hints.is_empty()
                || e.publisher.as_ref().is_none_or(|v| {
                    v.is_empty()
                        || r.publisher_hints
                            .iter()
                            .any(|h| v.to_lowercase().contains(&h.to_lowercase()))
                });
            if n && p && within(&target, &normalize(&e.install_root)?) {
                roots.push((r, e));
            }
        }
    }
    for r in c
        .rules
        .iter()
        .filter(|r| r.level == CatalogAdmission::VendorNativeRecommended)
    {
        let e = roots
            .iter()
            .find(|(x, _)| x.application_id == r.application_id)
            .map(|(_, e)| *e);
        if e.is_none()
            && !r
                .path_contains_markers
                .iter()
                .any(|m| component_marker(&target, m))
        {
            continue;
        }
        return Ok(Some(CatalogMatch {
            rule_id: r.application_id.clone(),
            display_name: r.display_name.clone(),
            level: r.level,
            matched_path: target,
            allowed_relative_path: None,
            evidence: e
                .map(|x| {
                    vec![format!(
                        "installed-software evidence: {} at {}",
                        x.display_name,
                        x.install_root.display()
                    )]
                })
                .unwrap_or_default(),
            required_stopped_processes: r.required_stopped_process_names.clone(),
            native_guidance: r.native_guidance.clone(),
            verification_notes: r.verification_notes.clone(),
        }));
    }
    for r in c
        .rules
        .iter()
        .filter(|r| r.level == CatalogAdmission::VerifiedEligible)
    {
        for (_, e) in roots
            .iter()
            .filter(|(x, _)| x.application_id == r.application_id)
        {
            let root = normalize(&e.install_root)?;
            let Some(relative) = strip_prefix_ci(&target, &root) else {
                continue;
            };
            if relative.is_empty() {
                continue;
            }
            if r.relative_forbidden_subpaths
                .iter()
                .any(|f| rel_within(&relative, &f.to_lowercase()))
            {
                continue;
            }
            if let Some(a) = r
                .relative_allowed_data_paths
                .iter()
                .find(|a| rel_within(&relative, &a.to_lowercase()))
            {
                return Ok(Some(CatalogMatch {
                    rule_id: r.application_id.clone(),
                    display_name: r.display_name.clone(),
                    level: r.level,
                    matched_path: target,
                    allowed_relative_path: Some(a.clone()),
                    evidence: vec![format!("rule catalog {} matched {a}", c.version)],
                    required_stopped_processes: r.required_stopped_process_names.clone(),
                    native_guidance: None,
                    verification_notes: r.verification_notes.clone(),
                }));
            }
        }
    }
    Ok(None)
}
#[cfg(windows)]
pub fn discover_installed_software() -> Vec<InstalledSoftwareEvidence> {
    use winreg::enums::{
        HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY,
    };
    use winreg::RegKey;

    let roots = [
        (
            HKEY_LOCAL_MACHINE,
            KEY_READ | KEY_WOW64_64KEY,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_LOCAL_MACHINE,
            KEY_READ | KEY_WOW64_32KEY,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
        (
            HKEY_CURRENT_USER,
            KEY_READ,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall",
        ),
    ];

    let mut out = Vec::new();
    for (hive, flags, sub) in roots {
        let Ok(base) = RegKey::predef(hive).open_subkey_with_flags(sub, flags) else {
            continue;
        };
        for name in base.enum_keys().flatten() {
            let Ok(k) = base.open_subkey_with_flags(&name, flags) else {
                continue;
            };
            let display_name: String = k.get_value("DisplayName").unwrap_or_default();
            let install_loc: String = k.get_value("InstallLocation").unwrap_or_default();
            if display_name.trim().is_empty() || install_loc.trim().is_empty() {
                continue;
            }
            let publisher: String = k.get_value("Publisher").unwrap_or_default();
            out.push(InstalledSoftwareEvidence {
                display_name: display_name.trim().into(),
                publisher: Some(publisher.trim().into()),
                install_root: PathBuf::from(install_loc.trim()),
                source: "registry-uninstall-readonly".into(),
            });
        }
    }
    out
}
#[cfg(not(windows))]
pub fn discover_installed_software() -> Vec<InstalledSoftwareEvidence> {
    vec![]
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_loads() {
        let c = load_catalog().unwrap();
        assert!(!c.rules.is_empty());
        assert!(c.version.contains("rules"));
    }
    #[test]
    fn only_allowed_data_subtree_is_l1() {
        let x = vec![InstalledSoftwareEvidence {
            display_name: "Steam".into(),
            publisher: Some("Valve".into()),
            install_root: PathBuf::from(r"C:\Apps\Steam"),
            source: "test".into(),
        }];
        let matched = match_path(Path::new(r"C:\Apps\Steam\steamapps\common\Game"), &x)
            .unwrap()
            .unwrap();
        assert_eq!(matched.level, CatalogAdmission::VerifiedEligible);
        assert_eq!(
            matched.allowed_relative_path.as_deref(),
            Some("steamapps/common")
        );
        assert!(match_path(Path::new(r"C:\Apps\Steam\config"), &x)
            .unwrap()
            .is_none());
        assert!(match_path(Path::new(r"C:\Apps\Steam"), &x)
            .unwrap()
            .is_none());
    }
    #[test]
    fn vendor_rules_get_guidance() {
        assert_eq!(
            match_path(Path::new(r"C:\Users\A\OneDrive\Docs"), &[])
                .unwrap()
                .unwrap()
                .level,
            CatalogAdmission::VendorNativeRecommended
        );
        let x = match_path(Path::new(r"C:\Users\A\AppData\Local\Docker\wsl"), &[])
            .unwrap()
            .unwrap();
        assert!(x.native_guidance.unwrap().contains("Docker Desktop"));
    }
}
