//! Conservative migration admission decisions shared by GUI and CLI.
//! This is a local path policy, not an application compatibility database.
use serde::Serialize;
use std::path::{Component, Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AdmissionLevel {
    HardDenied,
    VendorGuidance,
    ManualConfirm,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AdmissionDecision {
    pub level: AdmissionLevel,
    pub application_match: Option<crate::application_catalog::CatalogMatch>,
    pub allowed_for_new_migration: bool,
    pub reason_code: &'static str,
    pub summary: String,
    pub policy_version: &'static str,
}

const POLICY_VERSION: &str = "wcleaner-path-admission-1";

/// Classify a candidate path for display and a conservative preflight gate.
/// Unknown third-party folders require confirmation; system roots are hard denied.
pub fn evaluate_path(path: &Path) -> AdmissionDecision {
    // Resolve `..` logically so paths like `C:\Users\..\Windows` cannot bypass HardDenied.
    let mut parts: Vec<String> = Vec::new();
    for c in path.components() {
        match c {
            Component::Normal(s) => parts.push(s.to_string_lossy().to_ascii_lowercase()),
            Component::ParentDir => {
                parts.pop();
            }
            Component::CurDir | Component::Prefix(_) | Component::RootDir => {}
        }
    }
    let first = parts.first().map(String::as_str).unwrap_or("");
    let denied = parts.is_empty()
        || matches!(
            first,
            "windows"
                | "$recycle.bin"
                | "system volume information"
                | "program files"
                | "program files (x86)"
                | "programdata"
                | "recovery"
                | "boot"
                | "efi"
        )
        || (first == "users" && parts.len() <= 2);
    if denied {
        return AdmissionDecision {
            level: AdmissionLevel::HardDenied,
            allowed_for_new_migration: false,
            reason_code: "L0_PROTECTED_SYSTEM_PATH",
            summary: "系统、卷根或程序安装保护路径，禁止迁移。".into(),
            policy_version: POLICY_VERSION,
            application_match: None,
        };
    }
    let installed = crate::application_catalog::cached_installed_software();
    let catalog_match = crate::application_catalog::match_path(path, installed)
        .ok()
        .flatten();
    if let Some(matched) = catalog_match.as_ref() {
        if matched.level == crate::application_catalog::CatalogAdmission::VendorNativeRecommended {
            return AdmissionDecision {
                level: AdmissionLevel::VendorGuidance,
                allowed_for_new_migration: false,
                reason_code: "L2_VENDOR_NATIVE_GUIDANCE",
                summary: matched.native_guidance.clone().unwrap_or_else(|| {
                    format!("{} 建议采用厂商原生迁移方案。", matched.display_name)
                }),
                policy_version: POLICY_VERSION,
                application_match: catalog_match,
            };
        }
        if matched.level == crate::application_catalog::CatalogAdmission::VerifiedEligible {
            return AdmissionDecision {
                level: AdmissionLevel::ManualConfirm,
                allowed_for_new_migration: true,
                reason_code: "L1_VERIFIED_APP_DATA_RULE",
                summary: format!(
                    "命中已验证业务数据目录：{}。{}",
                    matched.display_name,
                    matched.verification_notes.as_deref().unwrap_or("")
                ),
                policy_version: POLICY_VERSION,
                application_match: catalog_match,
            };
        }
    }
    let cloud = parts.iter().any(|p| {
        matches!(
            p.as_str(),
            "onedrive" | "dropbox" | "google drive" | "icloud drive"
        )
    });
    if cloud {
        return AdmissionDecision {
            level: AdmissionLevel::VendorGuidance,
            allowed_for_new_migration: false,
            reason_code: "L2_VENDOR_NATIVE_GUIDANCE",
            summary: "疑似云同步目录；请优先使用同步客户端自带的位置迁移功能。".into(),
            policy_version: POLICY_VERSION,
            application_match: None,
        };
    }
    AdmissionDecision {
        level: AdmissionLevel::ManualConfirm,
        allowed_for_new_migration: true,
        reason_code: "L3_MANUAL_COMPATIBILITY_CONFIRM",
        summary: "未命中已验证的应用兼容规则；迁移前请确认应用已关闭且目录可安全迁移。".into(),
        policy_version: POLICY_VERSION,
        application_match: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_l1_never_becomes_automatic_delete_or_copy_approval() {
        let d = evaluate_path(Path::new(r"C:\Apps\Steam\steamapps\common\Game"));
        assert!(d.allowed_for_new_migration);
        assert_eq!(d.reason_code, "L3_MANUAL_COMPATIBILITY_CONFIRM");
        assert!(d.application_match.is_none()); // install-root evidence is required before L1.
        let matched = crate::application_catalog::match_path(
            Path::new(r"C:\Apps\Steam\steamapps\common\Game"),
            &[crate::application_catalog::InstalledSoftwareEvidence {
                display_name: "Steam".into(),
                publisher: Some("Valve".into()),
                install_root: Path::new(r"C:\Apps\Steam").into(),
                source: "test".into(),
            }],
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            matched.level,
            crate::application_catalog::CatalogAdmission::VerifiedEligible
        );
    }
    #[test]
    fn system_and_cloud_paths_are_not_admitted() {
        assert_eq!(
            evaluate_path(Path::new("C:\\Windows\\Temp")).level,
            AdmissionLevel::HardDenied
        );
        assert_eq!(
            evaluate_path(Path::new("C:\\Users\\A\\OneDrive\\Docs")).level,
            AdmissionLevel::VendorGuidance
        );
        assert_eq!(
            evaluate_path(Path::new("D:\\Data\\Photos")).level,
            AdmissionLevel::ManualConfirm
        );
        // `..` traversal must not bypass HardDenied
        assert_eq!(
            evaluate_path(Path::new(r"C:\Users\A\..\..\Windows\System32")).level,
            AdmissionLevel::HardDenied
        );
        assert_eq!(
            evaluate_path(Path::new(r"C:\ProgramData")).level,
            AdmissionLevel::HardDenied
        );
        assert_eq!(
            evaluate_path(Path::new(r"C:\Users\Alice")).level,
            AdmissionLevel::HardDenied
        );
    }
}
