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
    pub allowed_for_new_migration: bool,
    pub reason_code: &'static str,
    pub summary: String,
    pub policy_version: &'static str,
}

const POLICY_VERSION: &str = "wcleaner-path-admission-1";

/// Classify a candidate path for display and a conservative preflight gate.
/// Unknown third-party folders require confirmation; system roots are hard denied.
pub fn evaluate_path(path: &Path) -> AdmissionDecision {
    let normalized = path.components().collect::<Vec<_>>();
    let parts: Vec<String> = normalized
        .iter()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().to_ascii_lowercase()),
            _ => None,
        })
        .collect();
    let denied = parts.is_empty()
        || parts.iter().any(|p| {
            matches!(
                p.as_str(),
                "windows"
                    | "system32"
                    | "syswow64"
                    | "$recycle.bin"
                    | "system volume information"
                    | "program files"
                    | "program files (x86)"
            )
        });
    if denied {
        return AdmissionDecision {
            level: AdmissionLevel::HardDenied,
            allowed_for_new_migration: false,
            reason_code: "L0_PROTECTED_SYSTEM_PATH",
            summary: "系统、卷根或程序安装保护路径，禁止迁移。".into(),
            policy_version: POLICY_VERSION,
        };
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
        };
    }
    AdmissionDecision {
        level: AdmissionLevel::ManualConfirm,
        allowed_for_new_migration: true,
        reason_code: "L3_MANUAL_COMPATIBILITY_CONFIRM",
        summary: "未命中已验证的应用兼容规则；迁移前请确认应用已关闭且目录可安全迁移。".into(),
        policy_version: POLICY_VERSION,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
    }
}
