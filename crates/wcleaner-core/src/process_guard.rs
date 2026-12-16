use crate::i18n::Lang;
use crate::models::ScanResult;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LockingApp {
    pub process_name: String,
    pub display_name_zh: String,
    pub display_name_en: String,
}

/// A running process confidently associated with an uninstall target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UninstallProcess {
    pub process_name: String,
    pub executable_path: String,
    pub pid: u32,
    pub app_name: String,
}

/// Detects running executables whose path is contained by an app's registered
/// install location. Windows process command-line/path data is queried through
/// PowerShell; uncertain name-only matches are deliberately excluded.
#[cfg(windows)]
pub fn detect_uninstall_processes(
    apps: &[crate::uninstall::InstalledApp],
) -> Vec<UninstallProcess> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut out = Vec::new();
    for app in apps {
        let root = app.install_location.trim();
        if root.is_empty() {
            continue;
        }
        // `powershell -Command` appends trailing arguments to the command text
        // instead of populating $args, and backtick escapes are inert inside
        // single quotes, so the path is inlined as a single-quoted PowerShell
        // literal (embedded quotes doubled) and the format string is
        // double-quoted so `t expands to a real tab.
        let root_literal = root.replace('\'', "''");
        let script = "$root=[IO.Path]::GetFullPath('".to_owned()
            + &root_literal
            + "').TrimEnd('\\')+'\\'; Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -and $_.ExecutablePath.StartsWith($root,[StringComparison]::OrdinalIgnoreCase) } | ForEach-Object { \"{0}`t{1}`t{2}\" -f $_.ProcessId,$_.Name,$_.ExecutablePath }";
        let output = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(CREATE_NO_WINDOW)
            .output();
        let Ok(output) = output else { continue };
        if !output.status.success() {
            continue;
        }
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(pid), Some(name), Some(path)) = (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let Ok(pid) = pid.trim().parse::<u32>() else {
                continue;
            };
            if pid == std::process::id() || name.eq_ignore_ascii_case("wcleaner.exe") {
                continue;
            }
            let path = path.trim();
            if !path.is_empty() && !out.iter().any(|p: &UninstallProcess| p.pid == pid) {
                out.push(UninstallProcess {
                    process_name: name.trim().into(),
                    executable_path: path.into(),
                    pid,
                    app_name: app.name.clone(),
                });
            }
        }
    }
    out
}

#[cfg(not(windows))]
pub fn detect_uninstall_processes(
    _apps: &[crate::uninstall::InstalledApp],
) -> Vec<UninstallProcess> {
    Vec::new()
}

/// Gracefully requests closure for explicitly confirmed PIDs; never force-kills.
#[cfg(windows)]
pub fn close_uninstall_processes(processes: &[UninstallProcess]) -> Vec<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut failed = Vec::new();
    for process in processes {
        let status = std::process::Command::new("taskkill")
            .args(["/PID", &process.pid.to_string(), "/T"])
            .creation_flags(CREATE_NO_WINDOW)
            .status();
        if !matches!(status, Ok(s) if s.success()) {
            failed.push(format!("{} (PID {})", process.process_name, process.pid));
        }
    }
    failed
}

#[cfg(not(windows))]
pub fn close_uninstall_processes(_processes: &[UninstallProcess]) -> Vec<String> {
    Vec::new()
}

impl LockingApp {
    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.display_name_zh,
            Lang::EnUs => &self.display_name_en,
        }
    }
}

struct AppSignature {
    process_name: &'static str,
    display_name_zh: &'static str,
    display_name_en: &'static str,
    keywords: &'static [&'static str],
}

const KNOWN_APPS: &[AppSignature] = &[
    AppSignature {
        process_name: "chrome.exe",
        display_name_zh: "Google Chrome 浏览器",
        display_name_en: "Google Chrome",
        keywords: &["google chrome", r"\google\chrome\"],
    },
    AppSignature {
        process_name: "msedge.exe",
        display_name_zh: "Microsoft Edge 浏览器",
        display_name_en: "Microsoft Edge",
        keywords: &["microsoft edge", r"\microsoft\edge\"],
    },
    AppSignature {
        process_name: "msedgewebview2.exe",
        display_name_zh: "Edge WebView2 渲染进程",
        display_name_en: "Edge WebView2 Runtime",
        keywords: &["webview", "ebwebview", "microsoft edge"],
    },
    AppSignature {
        process_name: "firefox.exe",
        display_name_zh: "Mozilla Firefox 浏览器",
        display_name_en: "Mozilla Firefox",
        keywords: &["firefox", r"\mozilla\firefox\"],
    },
    AppSignature {
        process_name: "brave.exe",
        display_name_zh: "Brave 浏览器",
        display_name_en: "Brave Browser",
        keywords: &["brave", r"\bravesoftware\"],
    },
    AppSignature {
        process_name: "opera.exe",
        display_name_zh: "Opera 浏览器",
        display_name_en: "Opera Browser",
        keywords: &["opera", r"\opera software\"],
    },
    AppSignature {
        process_name: "vivaldi.exe",
        display_name_zh: "Vivaldi 浏览器",
        display_name_en: "Vivaldi Browser",
        keywords: &["vivaldi", r"\vivaldi\"],
    },
    AppSignature {
        process_name: "360se.exe",
        display_name_zh: "360 安全浏览器",
        display_name_en: "360 Secure Browser",
        keywords: &["360se", "360 安全浏览器", "360安全浏览器"],
    },
    AppSignature {
        process_name: "360chrome.exe",
        display_name_zh: "360 极速浏览器",
        display_name_en: "360 Extreme Browser",
        keywords: &["360chrome", "360 极速浏览器"],
    },
    AppSignature {
        process_name: "QQBrowser.exe",
        display_name_zh: "QQ 浏览器",
        display_name_en: "QQ Browser",
        keywords: &["qqbrowser", "qq 浏览器", "qq浏览器"],
    },
    AppSignature {
        process_name: "WeChat.exe",
        display_name_zh: "微信 (WeChat)",
        display_name_en: "WeChat",
        keywords: &["wechat", "微信"],
    },
    AppSignature {
        process_name: "Weixin.exe",
        display_name_zh: "微信 (Weixin 4.0)",
        display_name_en: "Weixin",
        keywords: &["xwechat", "wechat", "微信"],
    },
    AppSignature {
        process_name: "WeChatAppEx.exe",
        display_name_zh: "微信小程序/内置浏览器进程",
        display_name_en: "WeChat Web Engine",
        keywords: &["xwechat", "wechat", "微信"],
    },
    AppSignature {
        process_name: "baidunetdisk.exe",
        display_name_zh: "百度网盘",
        display_name_en: "Baidu Netdisk",
        keywords: &["baidunetdisk", "百度网盘"],
    },
    AppSignature {
        process_name: "bilibili.exe",
        display_name_zh: "哔哩哔哩客户端",
        display_name_en: "Bilibili Desktop",
        keywords: &["bilibili", "哔哩哔哩"],
    },
    AppSignature {
        process_name: "QQ.exe",
        display_name_zh: "QQ",
        display_name_en: "QQ",
        keywords: &[r"\tencent\qq\", "qq", "qq nt"],
    },
    AppSignature {
        process_name: "DingTalk.exe",
        display_name_zh: "钉钉 (DingTalk)",
        display_name_en: "DingTalk",
        keywords: &["dingtalk", "钉钉"],
    },
    AppSignature {
        process_name: "Feishu.exe",
        display_name_zh: "飞书 (Feishu)",
        display_name_en: "Feishu",
        keywords: &["feishu", "lark", "飞书"],
    },
    AppSignature {
        process_name: "wps.exe",
        display_name_zh: "WPS Office",
        display_name_en: "WPS Office",
        keywords: &["wps", "kingsoft"],
    },
    AppSignature {
        process_name: "cloudmusic.exe",
        display_name_zh: "网易云音乐",
        display_name_en: "NetEase Cloud Music",
        keywords: &["cloudmusic", "网易云音乐"],
    },
    AppSignature {
        process_name: "steam.exe",
        display_name_zh: "Steam",
        display_name_en: "Steam",
        keywords: &[r"\steam\", "steam "],
    },
    AppSignature {
        process_name: "Cursor.exe",
        display_name_zh: "Cursor 编辑器",
        display_name_en: "Cursor IDE",
        keywords: &[r"\cursor\"],
    },
    AppSignature {
        process_name: "Code.exe",
        display_name_zh: "VS Code",
        display_name_en: "VS Code",
        keywords: &[r"\code\cache", "vs code", "visual studio code"],
    },
    AppSignature {
        process_name: "Trae.exe",
        display_name_zh: "Trae 编辑器",
        display_name_en: "Trae IDE",
        keywords: &[r"\trae\", r"\trae cn\"],
    },
];

#[cfg(windows)]
fn running_process_names() -> HashSet<String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut set = HashSet::new();
    let Ok(output) = std::process::Command::new("tasklist")
        .args(["/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    else {
        return set;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    for line in text.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix('"') {
            if let Some(name) = rest.split('"').next() {
                if !name.is_empty() {
                    set.insert(name.to_ascii_lowercase());
                }
            }
        }
    }
    set
}

#[cfg(not(windows))]
fn running_process_names() -> HashSet<String> {
    HashSet::new()
}

/// Checks which known apps are both targeted by `scans` AND currently running.
pub fn detect_running_locking_apps(scans: &[ScanResult]) -> Vec<LockingApp> {
    if scans.is_empty() {
        return Vec::new();
    }
    let running = running_process_names();
    if running.is_empty() {
        return Vec::new();
    }

    // Build a quick searchable list of lowercase entry names & sample file paths.
    // Sample several paths per scan, not just the first: the first file may not
    // live in the locking app's directory, which would miss the match.
    let mut haystacks: Vec<String> = Vec::with_capacity(scans.len() * 6);
    for s in scans {
        haystacks.push(s.entry_name.to_ascii_lowercase());
        for f in s.files.iter().take(5) {
            haystacks.push(f.path.to_ascii_lowercase());
        }
    }

    let mut matched = Vec::new();
    let mut seen = HashSet::new();
    for app in KNOWN_APPS {
        let proc_lower = app.process_name.to_ascii_lowercase();
        if !running.contains(&proc_lower) {
            continue;
        }
        let relevant = app
            .keywords
            .iter()
            .any(|kw| haystacks.iter().any(|h| h.contains(kw)));
        if relevant && seen.insert(proc_lower) {
            matched.push(LockingApp {
                process_name: app.process_name.to_string(),
                display_name_zh: app.display_name_zh.to_string(),
                display_name_en: app.display_name_en.to_string(),
            });
        }
    }
    matched
}

/// Requests graceful closure of the specified apps before cleaning.
/// The caller must explicitly confirm this action; no force-kill is performed.
#[cfg(windows)]
pub fn close_locking_apps(apps: &[LockingApp]) -> usize {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let mut closed = 0usize;
    for app in apps {
        if let Ok(status) = std::process::Command::new("taskkill")
            .args(["/IM", &app.process_name, "/T"])
            .creation_flags(CREATE_NO_WINDOW)
            .status()
        {
            if status.success() {
                closed += 1;
            }
        }
    }
    if closed > 0 {
        std::thread::sleep(std::time::Duration::from_millis(400));
    }
    closed
}

#[cfg(not(windows))]
pub fn close_locking_apps(_apps: &[LockingApp]) -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_are_non_empty() {
        assert!(KNOWN_APPS.len() >= 15);
    }
}
