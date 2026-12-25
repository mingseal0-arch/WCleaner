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

/// Snapshot of a running process queried directly via Win32 Toolhelp32 API.
#[derive(Debug, Clone)]
pub struct RunningProcess {
    pub pid: u32,
    pub name: String,
    pub exe_path: String,
}

/// Enumerates running processes via `CreateToolhelp32Snapshot` +
/// `QueryFullProcessImageNameW` (fast, zero PowerShell/WMI dependency).
#[cfg(windows)]
pub fn enumerate_running_processes() -> Vec<RunningProcess> {
    use std::ffi::c_void;

    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const INVALID_HANDLE_VALUE: isize = -1;

    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn CreateToolhelp32Snapshot(dw_flags: u32, th32_process_id: u32) -> isize;
        fn Process32FirstW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(h_snapshot: isize, lppe: *mut ProcessEntry32W) -> i32;
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
        fn QueryFullProcessImageNameW(
            h_process: *mut c_void,
            dw_flags: u32,
            lp_exe_name: *mut u16,
            lpdw_size: *mut u32,
        ) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }

    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE || snap == 0 {
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut entry = ProcessEntry32W {
        dw_size: std::mem::size_of::<ProcessEntry32W>() as u32,
        cnt_usage: 0,
        th32_process_id: 0,
        th32_default_heap_id: 0,
        th32_module_id: 0,
        cnt_threads: 0,
        th32_parent_process_id: 0,
        pc_pri_class_base: 0,
        dw_flags: 0,
        sz_exe_file: [0u16; 260],
    };

    let mut ok = unsafe { Process32FirstW(snap, &mut entry) };
    while ok != 0 {
        let end = entry
            .sz_exe_file
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(entry.sz_exe_file.len());
        let name = String::from_utf16_lossy(&entry.sz_exe_file[..end]);
        let mut exe_path = String::new();
        let pid = entry.th32_process_id;
        if pid > 4 {
            let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
            if !h.is_null() {
                let mut buf = vec![0u16; 1024];
                let mut size = buf.len() as u32;
                let got = unsafe { QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size) };
                if got != 0 && size > 0 {
                    exe_path = String::from_utf16_lossy(&buf[..size as usize]);
                }
                unsafe {
                    CloseHandle(h);
                }
            }
        }
        out.push(RunningProcess {
            pid,
            name,
            exe_path,
        });
        ok = unsafe { Process32NextW(snap, &mut entry) };
    }
    unsafe {
        CloseHandle(snap as *mut c_void);
    }
    out
}

#[cfg(not(windows))]
pub fn enumerate_running_processes() -> Vec<RunningProcess> {
    Vec::new()
}

/// Sends `WM_CLOSE` to all top-level windows belonging to `pid`.
/// Returns `true` if at least one window received the close request.
#[cfg(windows)]
pub fn request_close_pid(pid: u32) -> bool {
    const WM_CLOSE: u32 = 0x0010;
    struct Ctx {
        pid: u32,
        sent: bool,
    }
    #[link(name = "user32")]
    extern "system" {
        fn EnumWindows(lp_enum_func: extern "system" fn(isize, isize) -> i32, l_param: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: isize, lpdw_process_id: *mut u32) -> u32;
        fn PostMessageW(hwnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
    }
    extern "system" fn callback(hwnd: isize, l_param: isize) -> i32 {
        let ctx = unsafe { &mut *(l_param as *mut Ctx) };
        let mut win_pid = 0u32;
        unsafe {
            GetWindowThreadProcessId(hwnd, &mut win_pid);
        }
        if win_pid == ctx.pid {
            unsafe {
                if PostMessageW(hwnd, WM_CLOSE, 0, 0) != 0 {
                    ctx.sent = true;
                }
            }
        }
        1
    }
    let mut ctx = Ctx { pid, sent: false };
    unsafe {
        EnumWindows(callback, &mut ctx as *mut Ctx as isize);
    }
    ctx.sent
}

/// Force-terminates a process by PID via Win32 `TerminateProcess` (used only for
/// explicit actions such as restarting Explorer).
#[cfg(windows)]
pub fn terminate_pid(pid: u32) -> bool {
    use std::ffi::c_void;
    const PROCESS_TERMINATE: u32 = 0x0001;
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> *mut c_void;
        fn TerminateProcess(h_process: *mut c_void, u_exit_code: u32) -> i32;
        fn CloseHandle(h_object: *mut c_void) -> i32;
    }
    let h = unsafe { OpenProcess(PROCESS_TERMINATE, 0, pid) };
    if h.is_null() {
        return false;
    }
    let ok = unsafe { TerminateProcess(h, 1) } != 0;
    unsafe {
        CloseHandle(h);
    }
    ok
}

/// Detects running executables whose path is contained by an app's registered
/// install location via native Win32 Toolhelp32 API (no PowerShell/WMI).
#[cfg(windows)]
pub fn detect_uninstall_processes(
    apps: &[crate::uninstall::InstalledApp],
) -> Vec<UninstallProcess> {
    let running = enumerate_running_processes();
    let self_pid = std::process::id();
    let mut out = Vec::new();
    for app in apps {
        let root = app.install_location.trim();
        if root.is_empty() {
            continue;
        }
        let Ok(full_root) = std::fs::canonicalize(root) else {
            continue;
        };
        let norm_root = full_root
            .to_string_lossy()
            .trim_start_matches(r"\\?\")
            .trim_end_matches('\\')
            .to_ascii_lowercase()
            + "\\";
        for proc in &running {
            if proc.pid == self_pid
                || proc.exe_path.is_empty()
                || proc.name.eq_ignore_ascii_case("wcleaner.exe")
            {
                continue;
            }
            let norm_exe = proc.exe_path.replace('/', "\\").to_ascii_lowercase();
            if norm_exe.starts_with(&norm_root)
                && !out.iter().any(|p: &UninstallProcess| p.pid == proc.pid)
            {
                out.push(UninstallProcess {
                    process_name: proc.name.clone(),
                    executable_path: proc.exe_path.clone(),
                    pid: proc.pid,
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

/// Gracefully requests closure for explicitly confirmed PIDs via `WM_CLOSE`; never force-kills.
#[cfg(windows)]
pub fn close_uninstall_processes(processes: &[UninstallProcess]) -> Vec<String> {
    let mut failed = Vec::new();
    for process in processes {
        if !request_close_pid(process.pid) {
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

/// Requests graceful closure of the specified apps before cleaning via `WM_CLOSE`.
/// The caller must explicitly confirm this action; no force-kill is performed.
#[cfg(windows)]
pub fn close_locking_apps(apps: &[LockingApp]) -> usize {
    let running = enumerate_running_processes();
    let targets: HashSet<String> = apps
        .iter()
        .map(|a| a.process_name.to_ascii_lowercase())
        .collect();
    let mut closed = 0usize;
    for proc in running {
        if targets.contains(&proc.name.to_ascii_lowercase()) && request_close_pid(proc.pid) {
            closed += 1;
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
