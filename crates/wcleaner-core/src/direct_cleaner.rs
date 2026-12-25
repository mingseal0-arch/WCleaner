//! Modern direct multi-category junk & cache scanner (no Winapp2 INI parsing).
//!
//! Discovers real, safe-to-clean caches across 4 structured categories:
//! - Windows system caches
//! - Browser caches (auto-discovers all Chromium & Firefox profiles)
//! - Desktop application & GPU shader caches
//! - AI & development caches (delegates to `ai_cache::scan_ai_and_build_caches`)
//!
//! Every deletion path is guarded by `scanner::is_system_critical_path` and
//! supports both recoverable same-volume quarantine (`CleanMode::Quarantine`)
//! and immediate removal (`CleanMode::Delete`).

use crate::ai_cache::{scan_ai_and_build_caches, AiCacheItem};
use crate::i18n::Lang;
use crate::models::CleanMode;
use crate::quarantine;
use crate::scanner::is_system_critical_path;
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CleanCategory {
    Windows,
    Browser,
    App,
    AiDev,
}

impl CleanCategory {
    pub const ALL: [CleanCategory; 4] = [
        CleanCategory::Windows,
        CleanCategory::Browser,
        CleanCategory::App,
        CleanCategory::AiDev,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match (lang, self) {
            (Lang::ZhCn, Self::Windows) => "Windows 系统缓存",
            (Lang::ZhCn, Self::Browser) => "浏览器缓存",
            (Lang::ZhCn, Self::App) => "应用程序与 GPU 缓存",
            (Lang::ZhCn, Self::AiDev) => "AI 与开发缓存",
            (Lang::EnUs, Self::Windows) => "Windows System Caches",
            (Lang::EnUs, Self::Browser) => "Browser Caches",
            (Lang::EnUs, Self::App) => "Application & GPU Caches",
            (Lang::EnUs, Self::AiDev) => "AI & Dev Caches",
        }
    }

    pub fn badge(self) -> &'static str {
        match self {
            Self::Windows => "WIN",
            Self::Browser => "WEB",
            Self::App => "APP",
            Self::AiDev => "AI",
        }
    }

    pub fn badge_for(self, lang: Lang) -> &'static str {
        match lang {
            Lang::EnUs => self.badge(),
            Lang::ZhCn => match self {
                Self::Windows => "系统",
                Self::Browser => "浏览",
                Self::App => "应用",
                Self::AiDev => "AI",
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct DirectCleanItem {
    pub id: String,
    pub category: CleanCategory,
    pub name_zh: String,
    pub name_en: String,
    pub desc_zh: String,
    pub desc_en: String,
    /// Actual existing paths on disk discovered during scan.
    pub paths: Vec<PathBuf>,
    pub size: u64,
    pub file_count: u64,
    pub default_selected: bool,
    pub ai_item: Option<AiCacheItem>,
}

impl DirectCleanItem {
    pub fn display_name(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.name_zh,
            Lang::EnUs => &self.name_en,
        }
    }

    pub fn display_desc(&self, lang: Lang) -> &str {
        match lang {
            Lang::ZhCn => &self.desc_zh,
            Lang::EnUs => &self.desc_en,
        }
    }
}

#[derive(Debug, Clone)]
pub struct DirectCleanFailItem {
    pub id: String,
    pub name_zh: String,
    pub name_en: String,
    pub locked: usize,
    pub denied: usize,
    pub other: usize,
}

#[derive(Debug, Clone, Default)]
pub struct DirectCleanSummary {
    pub deleted_files: usize,
    pub freed_bytes: u64,
    pub quarantined_files: usize,
    pub quarantined_bytes: u64,
    pub failed_files: usize,
    /// Files actively locked by running apps or Windows services (os error 32/33).
    pub locked_files: usize,
    /// Files denied by ACL / TrustedInstaller / Tamper Protection (os error 5/740).
    pub denied_files: usize,
    /// Files skipped safely (critical paths or reparse points) — not counted as failures.
    pub skipped_files: usize,
    pub needs_elevation: bool,
    pub cleaned_ids: Vec<String>,
    pub failed_items: Vec<DirectCleanFailItem>,
}

struct TargetSpec {
    id: &'static str,
    category: CleanCategory,
    name_zh: &'static str,
    name_en: &'static str,
    desc_zh: &'static str,
    desc_en: &'static str,
    default_selected: bool,
    /// Paths relative to resolved env vars (expanded with `expand_env`).
    paths: &'static [&'static str],
}

const WINDOWS_SPECS: &[TargetSpec] = &[
    TargetSpec {
        id: "win_temp",
        category: CleanCategory::Windows,
        name_zh: "用户与系统临时文件",
        name_en: "User & System Temp Files",
        desc_zh: "清理 %Temp% 与 Windows\\Temp 中的临时文件",
        desc_en: "Removes temporary files from %Temp% and Windows\\Temp",
        default_selected: true,
        paths: &["%TEMP%", "%LOCALAPPDATA%\\Temp", "%SYSTEMROOT%\\Temp"],
    },
    TargetSpec {
        id: "win_update",
        category: CleanCategory::Windows,
        name_zh: "Windows 更新下载缓存",
        name_en: "Windows Update Download Cache",
        desc_zh: "SoftwareDistribution\\Download 已下载安装包缓存",
        desc_en: "Cached installer payloads in SoftwareDistribution\\Download",
        default_selected: true,
        paths: &["%SYSTEMROOT%\\SoftwareDistribution\\Download"],
    },
    TargetSpec {
        id: "win_do",
        category: CleanCategory::Windows,
        name_zh: "Windows 传递优化缓存",
        name_en: "Delivery Optimization Cache",
        desc_zh: "Windows 更新 P2P 分发缓存目录",
        desc_en: "Windows Update peer-to-peer delivery optimization cache",
        default_selected: true,
        paths: &[
            "%SYSTEMROOT%\\ServiceProfiles\\NetworkService\\AppData\\Local\\Microsoft\\Windows\\DeliveryOptimization",
        ],
    },
    TargetSpec {
        id: "win_d3d_shader",
        category: CleanCategory::Windows,
        name_zh: "DirectX 着色器缓存",
        name_en: "DirectX Shader Cache",
        desc_zh: "D3DSCache 图形着色器缓存（可自动重建）",
        desc_en: "D3DSCache compiled shader cache (auto-rebuilt)",
        default_selected: true,
        paths: &["%LOCALAPPDATA%\\D3DSCache"],
    },
    TargetSpec {
        id: "win_crash_wer",
        category: CleanCategory::Windows,
        name_zh: "崩溃转储与错误报告 (CrashDumps / WER)",
        name_en: "Crash Dumps & Error Reports",
        desc_zh: "程序崩溃产生的 dump 与 Windows 错误报告队列",
        desc_en: "Application crash dumps and Windows Error Reporting archives",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\CrashDumps",
            "%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportArchive",
            "%PROGRAMDATA%\\Microsoft\\Windows\\WER\\ReportQueue",
            "%SYSTEMROOT%\\Minidump",
            "%SYSTEMROOT%\\LiveKernelReports",
        ],
    },
    TargetSpec {
        id: "win_inetcache",
        category: CleanCategory::Windows,
        name_zh: "Windows INetCache 与 WebView2 缓存",
        name_en: "Windows INetCache & WebView2 Cache",
        desc_zh: "系统组件与内嵌浏览器网页缓存",
        desc_en: "System and embedded WebView2 browser caches",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Microsoft\\Windows\\INetCache\\IE",
            "%LOCALAPPDATA%\\Microsoft\\EdgeWebView\\User Data\\Default\\Cache",
            "%LOCALAPPDATA%\\Microsoft\\EdgeWebView\\User Data\\Default\\Code Cache",
            "%LOCALAPPDATA%\\Microsoft\\EdgeWebView\\User Data\\Default\\GPUCache",
        ],
    },
    TargetSpec {
        id: "win_pkg_temp",
        category: CleanCategory::Windows,
        name_zh: "Winget / Chocolatey / Squirrel 安装临时缓存",
        name_en: "Winget / Chocolatey / Squirrel Temp",
        desc_zh: "软件安装与升级残留的下载包和临时目录",
        desc_en: "Temporary installer downloads from Winget, Chocolatey, Squirrel",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Temp\\WinGet",
            "%LOCALAPPDATA%\\Temp\\chocolatey",
            "%LOCALAPPDATA%\\SquirrelTemp",
        ],
    },
    TargetSpec {
        id: "win_memory_dmp",
        category: CleanCategory::Windows,
        name_zh: "系统内存转储文件 (MEMORY.DMP)",
        name_en: "System Memory Dump (MEMORY.DMP)",
        desc_zh: "蓝屏或系统崩溃生成的完整内存转储，通常占用数 GB",
        desc_en: "Full kernel memory dump from system crashes (often several GB)",
        default_selected: true,
        paths: &["%SYSTEMROOT%\\MEMORY.DMP"],
    },
    TargetSpec {
        id: "win_prefetch",
        category: CleanCategory::Windows,
        name_zh: "Windows 预读文件 (Prefetch)",
        name_en: "Windows Prefetch Files",
        desc_zh: "系统应用预读缓存（可安全重建）",
        desc_en: "Windows application prefetch cache (safely rebuilt)",
        default_selected: true,
        paths: &["%SYSTEMROOT%\\Prefetch"],
    },
    TargetSpec {
        id: "win_defender_backup",
        category: CleanCategory::Windows,
        name_zh: "Windows Defender 病毒库备份与扫描历史",
        name_en: "Windows Defender Backup & Scan History",
        desc_zh: "旧版病毒定义备份与历史扫描记录（不影响实时防护）",
        desc_en: "Old definition backups and scan history logs",
        default_selected: true,
        paths: &[
            "%PROGRAMDATA%\\Microsoft\\Windows Defender\\Definition Updates\\Backup",
            "%PROGRAMDATA%\\Microsoft\\Windows Defender\\Scans\\History",
        ],
    },
    TargetSpec {
        id: "win_iis_logs",
        category: CleanCategory::Windows,
        name_zh: "IIS 日志文件缓存",
        name_en: "IIS Log Files",
        desc_zh: "本地 IIS Web 服务生成的访问日志（inetpub\\logs\\LogFiles）",
        desc_en: "Local IIS web server log files",
        default_selected: true,
        paths: &["C:\\inetpub\\logs\\LogFiles"],
    },
    TargetSpec {
        id: "win_logs",
        category: CleanCategory::Windows,
        name_zh: "Windows 系统日志与安装日志",
        name_en: "Windows System & Setup Logs",
        desc_zh: "Windows\\Logs、Panther、Debug、System32\\LogFiles 与更新日志",
        desc_en: "Windows\\Logs, Panther, Debug, System32\\LogFiles and Update logs",
        default_selected: true,
        paths: &[
            "%SYSTEMROOT%\\Logs",
            "%SYSTEMROOT%\\Panther",
            "%SYSTEMROOT%\\Debug",
            "%SYSTEMROOT%\\System32\\LogFiles",
            "%SYSTEMROOT%\\SoftwareDistribution\\DataStore\\Logs",
        ],
    },
    TargetSpec {
        id: "win_explorer_thumbs",
        category: CleanCategory::Windows,
        name_zh: "资源管理器缩略图与图标缓存",
        name_en: "Explorer Thumbnail & Icon Cache",
        desc_zh: "Explorer 目录中的 thumbcache 与 iconcache 缓存文件",
        desc_en: "Explorer thumbcache and iconcache database files",
        default_selected: true,
        paths: &["%LOCALAPPDATA%\\Microsoft\\Windows\\Explorer"],
    },
    TargetSpec {
        id: "win_winsxs_temp",
        category: CleanCategory::Windows,
        name_zh: "Windows 组件临时文件 (WinSxS\\Temp)",
        name_en: "Windows Component Store Temp (WinSxS\\Temp)",
        desc_zh: "系统更新后遗留的 WinSxS 临时文件，可安全重建（通常数百 MB 至数 GB）",
        desc_en: "Temporary WinSxS staging files left by Windows updates",
        default_selected: true,
        paths: &["%SYSTEMROOT%\\WinSxS\\Temp"],
    },
    TargetSpec {
        id: "win_office_powerquery",
        category: CleanCategory::Windows,
        name_zh: "Microsoft Office PowerQuery 数据缓存",
        name_en: "Microsoft Office PowerQuery Cache",
        desc_zh: "Excel / Office PowerQuery 本地查询缓存（可自动重建，不影响原文档）",
        desc_en: "Excel / Office PowerQuery local cache (rebuilt automatically, keeps docs safe)",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\PowerQuery",
            "%LOCALAPPDATA%\\Microsoft\\Office\\15.0\\PowerQuery",
        ],
    },
    TargetSpec {
        id: "win_ms_office_onedrive",
        category: CleanCategory::Windows,
        name_zh: "微软产品缓存 (Office / OneDrive / Store)",
        name_en: "Microsoft Product Caches (Office / OneDrive)",
        desc_zh: "Office 插件/Web 缓存、SolutionPackages、OneDrive 日志与微软组件临时文件",
        desc_en: "Office Wef/SolutionPackages cache, OneDrive logs and Microsoft component temp",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\OfficeFileCache",
            "%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\BackstageInAppNavCache",
            "%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\Wef",
            "%LOCALAPPDATA%\\Microsoft\\Office\\16.0\\WebServiceCache",
            "%LOCALAPPDATA%\\Microsoft\\Office\\SolutionPackages",
            "%LOCALAPPDATA%\\Microsoft\\Office\\OTele",
            "%LOCALAPPDATA%\\Microsoft\\OneDrive\\logs",
            "%LOCALAPPDATA%\\Microsoft\\Windows\\WebCache",
            "%LOCALAPPDATA%\\Microsoft\\Windows\\ActionCenterCache",
            "%LOCALAPPDATA%\\Microsoft\\CLR_v4.0\\UsageLogs",
            "%LOCALAPPDATA%\\Microsoft\\CLR_v4.0_32\\UsageLogs",
            "%PROGRAMDATA%\\Microsoft\\Diagnosis\\ETLLogs",
            "%PROGRAMDATA%\\Microsoft\\Windows Defender\\Scans\\History\\Store",
            "%SYSTEMROOT%\\Downloaded Program Files",
        ],
    },
    TargetSpec {
        id: "win_pkg_cache_opt",
        category: CleanCategory::Windows,
        name_zh: "安装程序缓存 (ProgramData\\Package Cache)",
        name_en: "Installer Package Cache (Optional)",
        desc_zh: "部分 MSI/VC++ 运行库维修用缓存，删除不影响已装软件（修复/卸载时可能需联网，默认不勾选）",
        desc_en: "Installer repair cache (optional, unchecked by default)",
        default_selected: false,
        paths: &["%PROGRAMDATA%\\Package Cache"],
    },
    TargetSpec {
        id: "win_fontcache",
        category: CleanCategory::Windows,
        name_zh: "Windows 字体缓存",
        name_en: "Windows Font Cache",
        desc_zh: "系统字体渲染缓存（重建安全，默认不勾选）",
        desc_en: "System font rendering cache (optional)",
        default_selected: false,
        paths: &[
            "%SYSTEMROOT%\\ServiceProfiles\\LocalService\\AppData\\Local\\FontCache",
        ],
    },
];

const APP_SPECS: &[TargetSpec] = &[
    TargetSpec {
        id: "gpu_nvidia",
        category: CleanCategory::App,
        name_zh: "NVIDIA GPU 着色器缓存",
        name_en: "NVIDIA GPU Shader Cache",
        desc_zh: "DXCache / GLCache / ComputeCache（游戏与渲染启动时自动重建）",
        desc_en: "DXCache, GLCache and ComputeCache (auto-rebuilt)",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\NVIDIA\\DXCache",
            "%LOCALAPPDATA%\\NVIDIA\\GLCache",
            "%APPDATA%\\NVIDIA\\ComputeCache",
            "%LOCALAPPDATA%\\NVIDIA Corporation\\NV_Cache",
        ],
    },
    TargetSpec {
        id: "gpu_amd",
        category: CleanCategory::App,
        name_zh: "AMD GPU 着色器缓存",
        name_en: "AMD GPU Shader Cache",
        desc_zh: "DxCache / GLCache / DxcCache",
        desc_en: "DxCache, GLCache and DxcCache",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\AMD\\DxCache",
            "%LOCALAPPDATA%\\AMD\\GLCache",
            "%LOCALAPPDATA%\\AMD\\DxcCache",
        ],
    },
    TargetSpec {
        id: "gpu_intel",
        category: CleanCategory::App,
        name_zh: "Intel GPU 着色器缓存",
        name_en: "Intel GPU Shader Cache",
        desc_zh: "Intel ShaderCache",
        desc_en: "Intel ShaderCache",
        default_selected: true,
        paths: &["%USERPROFILE%\\AppData\\LocalLow\\Intel\\ShaderCache"],
    },
    TargetSpec {
        id: "app_vscode",
        category: CleanCategory::App,
        name_zh: "VS Code 缓存与日志",
        name_en: "VS Code Cache & Logs",
        desc_zh: "Cache / CachedData / GPUCache / Code Cache / logs",
        desc_en: "Cache, CachedData, GPUCache, Code Cache and logs",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Code\\Cache",
            "%APPDATA%\\Code\\CachedData",
            "%APPDATA%\\Code\\GPUCache",
            "%APPDATA%\\Code\\Code Cache",
            "%APPDATA%\\Code\\logs",
        ],
    },
    TargetSpec {
        id: "app_cursor",
        category: CleanCategory::App,
        name_zh: "Cursor IDE 缓存与日志",
        name_en: "Cursor IDE Cache & Logs",
        desc_zh: "Cache / CachedData / GPUCache / Code Cache / logs",
        desc_en: "Cache, CachedData, GPUCache, Code Cache and logs",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Cursor\\Cache",
            "%APPDATA%\\Cursor\\CachedData",
            "%APPDATA%\\Cursor\\GPUCache",
            "%APPDATA%\\Cursor\\Code Cache",
            "%APPDATA%\\Cursor\\logs",
        ],
    },
    TargetSpec {
        id: "app_discord",
        category: CleanCategory::App,
        name_zh: "Discord 缓存与崩溃报告",
        name_en: "Discord Cache & Crash Reports",
        desc_zh: "Cache / Code Cache / GPUCache / Crashpad",
        desc_en: "Cache, Code Cache, GPUCache and Crashpad reports",
        default_selected: true,
        paths: &[
            "%APPDATA%\\discord\\Cache",
            "%APPDATA%\\discord\\Code Cache",
            "%APPDATA%\\discord\\GPUCache",
            "%APPDATA%\\discord\\Crashpad\\reports",
        ],
    },
    TargetSpec {
        id: "app_telegram",
        category: CleanCategory::App,
        name_zh: "Telegram 媒体与临时缓存",
        name_en: "Telegram Media Cache",
        desc_zh: "cache / media_cache（不影响聊天记录与登录状态）",
        desc_en: "cache and media_cache (keeps chats and login)",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Telegram Desktop\\tdata\\user_data\\cache",
            "%APPDATA%\\Telegram Desktop\\tdata\\user_data\\media_cache",
        ],
    },
    TargetSpec {
        id: "app_slack_teams",
        category: CleanCategory::App,
        name_zh: "Slack & Microsoft Teams 缓存",
        name_en: "Slack & Microsoft Teams Cache",
        desc_zh: "网页与 GPU 渲染缓存及日志",
        desc_en: "Web, GPU caches and logs",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Slack\\Cache",
            "%APPDATA%\\Slack\\Code Cache",
            "%APPDATA%\\Slack\\GPUCache",
            "%APPDATA%\\Slack\\logs",
            "%APPDATA%\\Microsoft\\Teams\\Cache",
            "%APPDATA%\\Microsoft\\Teams\\Code Cache",
            "%APPDATA%\\Microsoft\\Teams\\GPUCache",
        ],
    },
    TargetSpec {
        id: "app_spotify_figma",
        category: CleanCategory::App,
        name_zh: "Spotify & Figma 缓存",
        name_en: "Spotify & Figma Cache",
        desc_zh: "音频离线缓存与设计软件渲染缓存",
        desc_en: "Streaming cache and Figma web/GPU cache",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Spotify\\Data",
            "%LOCALAPPDATA%\\Spotify\\Browser\\Cache",
            "%LOCALAPPDATA%\\Spotify\\Browser\\Code Cache",
            "%APPDATA%\\Figma\\Cache",
            "%APPDATA%\\Figma\\Code Cache",
            "%APPDATA%\\Figma\\GPUCache",
        ],
    },
    TargetSpec {
        id: "app_games",
        category: CleanCategory::App,
        name_zh: "Steam / Epic / Battle.net / Riot 网页缓存",
        name_en: "Game Launchers Web & Log Cache",
        desc_zh: "游戏启动器内置浏览器缓存与日志（不影响游戏本体）",
        desc_en: "Launcher browser caches and logs (never touches games)",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\Steam\\htmlcache",
            "%LOCALAPPDATA%\\EpicGamesLauncher\\Saved\\Logs",
            "%LOCALAPPDATA%\\Battle.net\\BrowserCache",
            "%LOCALAPPDATA%\\Battle.net\\Cache",
            "%LOCALAPPDATA%\\Riot Games\\Riot Client\\Logs",
        ],
    },
    TargetSpec {
        id: "app_adobe_media",
        category: CleanCategory::App,
        name_zh: "Adobe Media Cache 媒体缓存",
        name_en: "Adobe Media Cache",
        desc_zh: "Premiere / After Effects 媒体预览缓存",
        desc_en: "Premiere / After Effects media cache files",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Adobe\\Common\\Media Cache Files",
            "%APPDATA%\\Adobe\\Common\\Media Cache",
        ],
    },
    TargetSpec {
        id: "app_cn_comms",
        category: CleanCategory::App,
        name_zh: "国产办公通信缓存 (钉钉 / 飞书 / 腾讯会议 / 企业微信)",
        name_en: "Office & Chat App Caches (DingTalk / Feishu / WeCom)",
        desc_zh: "网页缓存、日志与临时文件（不影响聊天记录）",
        desc_en: "Web caches, logs and temp files",
        default_selected: true,
        paths: &[
            "%APPDATA%\\DingTalk\\globalStorage",
            "%APPDATA%\\LarkShell\\Cache",
            "%APPDATA%\\LarkShell\\Code Cache",
            "%APPDATA%\\LarkShell\\GPUCache",
            "%APPDATA%\\Tencent\\WeMeet\\Logs",
            "%APPDATA%\\Tencent\\WXWork\\Temp",
            "%APPDATA%\\Tencent\\WXWork\\Log",
        ],
    },
    TargetSpec {
        id: "app_cn_media",
        category: CleanCategory::App,
        name_zh: "国产影音与网盘缓存 (网易云 / QQ音乐 / B站 / 抖音 / 剪映)",
        name_en: "Media & Cloud App Caches",
        desc_zh: "播放缓存、渲染缓存与日志",
        desc_en: "Media streaming caches and logs",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\NetEase\\CloudMusic\\Cache",
            "%APPDATA%\\Tencent\\QQMusic\\Cache",
            "%APPDATA%\\bilibili\\Cache",
            "%APPDATA%\\bilibili\\Code Cache",
            "%APPDATA%\\bilibili\\GPUCache",
            "%APPDATA%\\douyin\\Cache",
            "%LOCALAPPDATA%\\JianyingPro\\User Data\\Cache",
            "%LOCALAPPDATA%\\Baidu\\BaiduNetdisk\\cache",
        ],
    },
    TargetSpec {
        id: "ai_modern_desktop",
        category: CleanCategory::AiDev,
        name_zh: "AI 桌面客户端与编程助手缓存 (Claude / Windsurf / Trae / Kiro / Cherry Studio)",
        name_en: "AI Desktop & Coding Assistant Caches",
        desc_zh: "网页、GPU、代码缓存与调试日志（不影响登录、对话与配置）",
        desc_en: "Web, GPU, code caches and debug logs (keeps chats and settings)",
        default_selected: true,
        paths: &[
            "%APPDATA%\\Claude\\Cache",
            "%APPDATA%\\Claude\\Code Cache",
            "%APPDATA%\\Claude\\GPUCache",
            "%APPDATA%\\Claude\\logs",
            "%USERPROFILE%\\.claude\\debug",
            "%USERPROFILE%\\.claude\\telemetry",
            "%APPDATA%\\Windsurf\\Cache",
            "%APPDATA%\\Windsurf\\CachedData",
            "%APPDATA%\\Windsurf\\Code Cache",
            "%APPDATA%\\Windsurf\\GPUCache",
            "%APPDATA%\\Windsurf\\logs",
            "%APPDATA%\\Trae\\Cache",
            "%APPDATA%\\Trae\\CachedData",
            "%APPDATA%\\Trae\\Code Cache",
            "%APPDATA%\\Trae\\GPUCache",
            "%APPDATA%\\Trae\\logs",
            "%APPDATA%\\Kiro\\Cache",
            "%APPDATA%\\Kiro\\CachedData",
            "%APPDATA%\\Kiro\\Code Cache",
            "%APPDATA%\\Kiro\\GPUCache",
            "%APPDATA%\\Kiro\\logs",
            "%APPDATA%\\CherryStudio\\Cache",
            "%APPDATA%\\CherryStudio\\Code Cache",
            "%APPDATA%\\CherryStudio\\GPUCache",
            "%APPDATA%\\CherryStudio\\logs",
            "%APPDATA%\\Jan\\logs",
            "%LOCALAPPDATA%\\Zed\\logs",
        ],
    },
    TargetSpec {
        id: "ai_runtime_pkg_extra",
        category: CleanCategory::AiDev,
        name_zh: "AI 运行时与自动化缓存 (uv / pip / Playwright / Puppeteer / Triton / Gradio)",
        name_en: "AI Runtime & Browser Automation Caches",
        desc_zh: "可重新下载或自动重建的运行时与包下载缓存",
        desc_en: "Re-downloadable runtime, compiler and package caches",
        default_selected: true,
        paths: &[
            "%LOCALAPPDATA%\\uv\\cache",
            "%LOCALAPPDATA%\\pip\\cache",
            "%USERPROFILE%\\.cache\\uv",
            "%USERPROFILE%\\.cache\\torch",
            "%USERPROFILE%\\.cache\\triton",
            "%USERPROFILE%\\.cache\\puppeteer",
            "%USERPROFILE%\\.cache\\ms-playwright",
            "%LOCALAPPDATA%\\ms-playwright",
            "%LOCALAPPDATA%\\Temp\\gradio",
            "%LOCALAPPDATA%\\pnpm\\store",
            "%LOCALAPPDATA%\\Yarn\\Cache",
        ],
    },
    TargetSpec {
        id: "app_wps",
        category: CleanCategory::App,
        name_zh: "WPS Office 缓存与日志",
        name_en: "WPS Office Cache & Logs",
        desc_zh: "WPS 临时缓存与日志文件",
        desc_en: "WPS temporary cache and log files",
        default_selected: true,
        paths: &[
            "%APPDATA%\\kingsoft\\office6\\cachedata",
            "%APPDATA%\\kingsoft\\office6\\logs",
            "%LOCALAPPDATA%\\kingsoft\\WPS Cloud Files\\userdata\\temp",
        ],
    },
];

struct BrowserRoot {
    id: &'static str,
    name_zh: &'static str,
    name_en: &'static str,
    user_data_env: &'static str,
    is_firefox: bool,
}

const BROWSER_ROOTS: &[BrowserRoot] = &[
    BrowserRoot {
        id: "br_chrome",
        name_zh: "Google Chrome 缓存",
        name_en: "Google Chrome Cache",
        user_data_env: "%LOCALAPPDATA%\\Google\\Chrome\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_edge",
        name_zh: "Microsoft Edge 缓存",
        name_en: "Microsoft Edge Cache",
        user_data_env: "%LOCALAPPDATA%\\Microsoft\\Edge\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_brave",
        name_zh: "Brave 浏览器缓存",
        name_en: "Brave Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\BraveSoftware\\Brave-Browser\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_vivaldi",
        name_zh: "Vivaldi 浏览器缓存",
        name_en: "Vivaldi Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\Vivaldi\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_opera",
        name_zh: "Opera 浏览器缓存",
        name_en: "Opera Browser Cache",
        user_data_env: "%APPDATA%\\Opera Software\\Opera Stable",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_opera_gx",
        name_zh: "Opera GX 浏览器缓存",
        name_en: "Opera GX Browser Cache",
        user_data_env: "%APPDATA%\\Opera Software\\Opera GX Stable",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_arc",
        name_zh: "Arc 浏览器缓存",
        name_en: "Arc Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\Packages\\TheBrowserCompany.Arc_ttt1ap7aakyb4\\LocalCache\\Local\\Arc\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_chromium",
        name_zh: "Chromium 浏览器缓存",
        name_en: "Chromium Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\Chromium\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_sogou",
        name_zh: "搜狗浏览器缓存",
        name_en: "Sogou Browser Cache",
        user_data_env: "%APPDATA%\\SogouExplorer\\Webkit\\Default",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_2345",
        name_zh: "2345 加速浏览器缓存",
        name_en: "2345 Explorer Cache",
        user_data_env: "%LOCALAPPDATA%\\2345Explorer\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_cent",
        name_zh: "CentBrowser 百分浏览器缓存",
        name_en: "CentBrowser Cache",
        user_data_env: "%LOCALAPPDATA%\\CentBrowser\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_floorp",
        name_zh: "Floorp / Zen / Waterfox 缓存",
        name_en: "Floorp / Zen / Waterfox Cache",
        user_data_env: "%LOCALAPPDATA%\\zen\\Profiles",
        is_firefox: true,
    },
    BrowserRoot {
        id: "br_360",
        name_zh: "360 极速/安全浏览器缓存",
        name_en: "360 Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\360Chrome\\Chrome\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_qq",
        name_zh: "QQ 浏览器缓存",
        name_en: "QQ Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\Tencent\\QQBrowser\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_quark",
        name_zh: "夸克浏览器缓存",
        name_en: "Quark Browser Cache",
        user_data_env: "%LOCALAPPDATA%\\Quark\\User Data",
        is_firefox: false,
    },
    BrowserRoot {
        id: "br_firefox",
        name_zh: "Mozilla Firefox 缓存",
        name_en: "Mozilla Firefox Cache",
        user_data_env: "%LOCALAPPDATA%\\Mozilla\\Firefox\\Profiles",
        is_firefox: true,
    },
];

const CHROMIUM_CACHE_SUBS: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "DawnCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GraphiteDawnCache",
    "GrShaderCache",
    "ShaderCache",
    "Service Worker\\CacheStorage",
    "Service Worker\\ScriptCache",
    "Shared Dictionary",
    "Crashpad\\reports",
    "component_crx_cache",
    "extensions_crx_cache",
    "DeferredBrowserMetrics",
];

fn expand_env(raw: &str) -> Option<PathBuf> {
    let mut out = String::new();
    let mut rest = raw;
    while let Some(start) = rest.find('%') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('%') else {
            return None;
        };
        let var = &after[..end];
        let val = std::env::var(var)
            .or_else(|_| {
                if var.eq_ignore_ascii_case("SYSTEMROOT") {
                    std::env::var("WinDir").or_else(|_| Ok::<_, std::env::VarError>("C:\\Windows".into()))
                } else {
                    Err(std::env::VarError::NotPresent)
                }
            })
            .ok()?;
        out.push_str(&val);
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    if out.is_empty() {
        None
    } else {
        Some(PathBuf::from(out))
    }
}

fn measure_path(path: &Path, cancel: &AtomicBool) -> (u64, u64) {
    if cancel.load(Ordering::Relaxed) || is_system_critical_path(path) {
        return (0, 0);
    }
    let Ok(meta) = std::fs::symlink_metadata(path) else {
        return (0, 0);
    };
    if meta.file_type().is_symlink() {
        return (0, 0);
    }
    if meta.is_file() {
        return (meta.len(), 1);
    }
    let mut bytes = 0u64;
    let mut files = 0u64;
    let mut stack = vec![(path.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 18 || cancel.load(Ordering::Relaxed) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            if cancel.load(Ordering::Relaxed) {
                break;
            }
            let p = entry.path();
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_file() {
                if let Ok(m) = entry.metadata() {
                    bytes = bytes.saturating_add(m.len());
                    files = files.saturating_add(1);
                }
            } else if ft.is_dir() {
                stack.push((p, depth + 1));
            }
        }
    }
    (bytes, files)
}

fn discover_browser_paths(root: &BrowserRoot) -> Vec<PathBuf> {
    let Some(base) = expand_env(root.user_data_env) else {
        return Vec::new();
    };
    if !base.is_dir() {
        return Vec::new();
    }
    let mut found = Vec::new();
    if root.is_firefox {
        if let Ok(rd) = std::fs::read_dir(&base) {
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    for sub in ["cache2\\entries", "startupCache", "thumbnails"] {
                        let c = p.join(sub);
                        if c.is_dir() {
                            found.push(c);
                        }
                    }
                }
            }
        }
        return found;
    }
    // Single-dir Opera Stable vs multi-profile Chromium User Data
    let mut profiles = vec![base.clone()];
    if let Ok(rd) = std::fs::read_dir(&base) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name == "Default"
                || name.starts_with("Profile ")
                || name == "Guest Profile"
                || name == "System Profile"
            {
                let p = entry.path();
                if p.is_dir() {
                    profiles.push(p);
                }
            }
        }
    }
    let mut seen = HashSet::new();
    for prof in profiles {
        for sub in CHROMIUM_CACHE_SUBS {
            let c = prof.join(sub);
            if c.is_dir() {
                let key = c.to_string_lossy().to_lowercase();
                if seen.insert(key) {
                    found.push(c);
                }
            }
        }
    }
    found
}

/// Lists all discoverable target catalog entries (without measuring sizes) so
/// the UI can display selectable items immediately before scanning.
pub fn catalog_items() -> Vec<DirectCleanItem> {
    let mut out = Vec::new();
    for spec in WINDOWS_SPECS.iter().chain(APP_SPECS.iter()) {
        out.push(DirectCleanItem {
            id: spec.id.into(),
            category: spec.category,
            name_zh: spec.name_zh.into(),
            name_en: spec.name_en.into(),
            desc_zh: spec.desc_zh.into(),
            desc_en: spec.desc_en.into(),
            paths: Vec::new(),
            size: 0,
            file_count: 0,
            default_selected: spec.default_selected,
            ai_item: None,
        });
    }
    for br in BROWSER_ROOTS {
        out.push(DirectCleanItem {
            id: br.id.into(),
            category: CleanCategory::Browser,
            name_zh: br.name_zh.into(),
            name_en: br.name_en.into(),
            desc_zh: "自动扫描全部配置档案的网页/着色器/代码缓存（保留密码、Cookie、书签）".into(),
            desc_en: "All profile web/GPU/code caches (keeps passwords, cookies, bookmarks)".into(),
            paths: Vec::new(),
            size: 0,
            file_count: 0,
            default_selected: true,
            ai_item: None,
        });
    }
    out.push(DirectCleanItem {
        id: "ai_dev_all".into(),
        category: CleanCategory::AiDev,
        name_zh: "AI 与开发缓存（含国产 AI 工具过程文件）".into(),
        name_en: "AI & Dev Caches (incl. Chinese AI process files)".into(),
        desc_zh: "扫描 CodeBuddy / Trae / Qoder / 剪映 / 豆包 / 元宝 / ima / Claude / Gemini 等过程文件与开发缓存".into(),
        desc_en: "Scans CodeBuddy, Trae, Qoder, Jianying, Doubao, Yuanbao, Claude, Gemini and dev caches".into(),
        paths: Vec::new(),
        size: 0,
        file_count: 0,
        default_selected: true,
        ai_item: None,
    });
    out
}

/// Unified parallel scan across Windows, Browser, App/GPU, and AI & Dev caches.
/// Only returns items with `size > 0`.
pub fn scan_all(cancel: &AtomicBool, enabled_ids: Option<&HashSet<String>>) -> Vec<DirectCleanItem> {
    let mut results: Vec<DirectCleanItem> = Vec::new();

    // 1. Windows & App/GPU specs in parallel
    let specs: Vec<&TargetSpec> = WINDOWS_SPECS
        .iter()
        .chain(APP_SPECS.iter())
        .filter(|s| enabled_ids.is_none_or(|set| set.contains(s.id)))
        .collect();

    let spec_hits: Vec<DirectCleanItem> = specs
        .into_par_iter()
        .filter_map(|spec| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let mut paths = Vec::new();
            let mut total_size = 0u64;
            let mut total_files = 0u64;
            let mut seen = HashSet::new();
            for raw in spec.paths {
                let Some(p) = expand_env(raw) else {
                    continue;
                };
                let key = p.to_string_lossy().to_lowercase();
                if !seen.insert(key) || !p.exists() || is_system_critical_path(&p) {
                    continue;
                }
                let (b, f) = measure_path(&p, cancel);
                if b > 0 {
                    total_size = total_size.saturating_add(b);
                    total_files = total_files.saturating_add(f);
                    paths.push(p);
                }
            }
            if total_size == 0 {
                None
            } else {
                Some(DirectCleanItem {
                    id: spec.id.into(),
                    category: spec.category,
                    name_zh: spec.name_zh.into(),
                    name_en: spec.name_en.into(),
                    desc_zh: spec.desc_zh.into(),
                    desc_en: spec.desc_en.into(),
                    paths,
                    size: total_size,
                    file_count: total_files,
                    default_selected: spec.default_selected,
                    ai_item: None,
                })
            }
        })
        .collect();
    results.extend(spec_hits);

    // 2. Multi-profile browsers in parallel
    let browsers: Vec<&BrowserRoot> = BROWSER_ROOTS
        .iter()
        .filter(|b| enabled_ids.is_none_or(|set| set.contains(b.id)))
        .collect();

    let browser_hits: Vec<DirectCleanItem> = browsers
        .into_par_iter()
        .filter_map(|br| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let candidates = discover_browser_paths(br);
            let mut paths = Vec::new();
            let mut total_size = 0u64;
            let mut total_files = 0u64;
            for p in candidates {
                let (b, f) = measure_path(&p, cancel);
                if b > 0 {
                    total_size = total_size.saturating_add(b);
                    total_files = total_files.saturating_add(f);
                    paths.push(p);
                }
            }
            if total_size == 0 {
                None
            } else {
                Some(DirectCleanItem {
                    id: br.id.into(),
                    category: CleanCategory::Browser,
                    name_zh: br.name_zh.into(),
                    name_en: br.name_en.into(),
                    desc_zh: format!(
                        "命中 {} 个缓存目录（保留密码、Cookie、书签与扩展）",
                        paths.len()
                    ),
                    desc_en: format!(
                        "{} cache folders (keeps passwords, cookies, bookmarks)",
                        paths.len()
                    ),
                    paths,
                    size: total_size,
                    file_count: total_files,
                    default_selected: true,
                    ai_item: None,
                })
            }
        })
        .collect();
    results.extend(browser_hits);

    // 2.5 Auto-discover UWP / Microsoft Store package TempState & INetCache
    if !cancel.load(Ordering::Relaxed)
        && enabled_ids.is_none_or(|set| set.contains("win_ms_office_onedrive"))
    {
        if let Some(pkgs) = expand_env("%LOCALAPPDATA%\\Packages") {
            if let Ok(rd) = std::fs::read_dir(&pkgs) {
                let mut uwp_paths = Vec::new();
                let mut total_size = 0u64;
                let mut total_files = 0u64;
                for entry in rd.flatten() {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let base = entry.path();
                    if !base.is_dir() {
                        continue;
                    }
                    for sub in ["TempState", "AC\\INetCache", "AC\\Temp", "AC\\INetHistory"] {
                        let c = base.join(sub);
                        if c.is_dir() {
                            let (b, f) = measure_path(&c, cancel);
                            if b > 0 {
                                total_size = total_size.saturating_add(b);
                                total_files = total_files.saturating_add(f);
                                uwp_paths.push(c);
                            }
                        }
                    }
                }
                if total_size > 0 {
                    results.push(DirectCleanItem {
                        id: "win_uwp_temp".into(),
                        category: CleanCategory::Windows,
                        name_zh: "UWP 应用商店临时缓存 (Packages)".into(),
                        name_en: "Microsoft Store App Temp Caches".into(),
                        desc_zh: format!(
                            "命中 {} 个 UWP 应用 TempState / INetCache 缓存目录",
                            uwp_paths.len()
                        ),
                        desc_en: format!(
                            "{} UWP TempState / INetCache folders",
                            uwp_paths.len()
                        ),
                        paths: uwp_paths,
                        size: total_size,
                        file_count: total_files,
                        default_selected: true,
                        ai_item: None,
                    });
                }
            }
        }
    }

    // 2b. Individual Windows system temp / crash / CBS / WDI / SleepStudy caches
    // (now allowed properly by is_system_critical_path trailing-slash fix).
    if !cancel.load(Ordering::Relaxed)
        && enabled_ids.is_none_or(|s| s.contains("win_crash_wer") || s.contains("win_logs"))
    {
        let already: HashSet<String> = results
            .iter()
            .flat_map(|r| r.paths.iter().map(|p| p.to_string_lossy().to_ascii_lowercase()))
            .collect();
        let extra_sys: &[(&str, &str, &str, &str)] = &[
            (
                "win_cbstemp",
                r"C:\Windows\CbsTemp",
                "Windows 组件服务临时缓存 (CbsTemp)",
                "Windows CBS Temp",
            ),
            (
                "win_wdi_logs",
                r"C:\Windows\System32\WDI\LogFiles",
                "Windows 诊断日志 (WDI\\LogFiles)",
                "Windows Diagnostic Logs",
            ),
            (
                "win_sleepstudy",
                r"C:\Windows\System32\SleepStudy",
                "Windows 电源睡眠报告 (SleepStudy)",
                "Windows SleepStudy Reports",
            ),
            (
                "win_net_temp",
                r"C:\Windows\ServiceProfiles\NetworkService\AppData\Local\Temp",
                "NetworkService 系统服务临时文件",
                "NetworkService Temp",
            ),
            (
                "win_local_temp",
                r"C:\Windows\ServiceProfiles\LocalService\AppData\Local\Temp",
                "LocalService 系统服务临时文件",
                "LocalService Temp",
            ),
            (
                "win_update_report_log",
                r"C:\Windows\SoftwareDistribution\ReportingEvents.log",
                "Windows 更新事件日志 (ReportingEvents.log)",
                "Windows Update Reporting Log",
            ),
            (
                "win_user_wer",
                r"%LOCALAPPDATA%\Microsoft\Windows\WER",
                "用户级 Windows 错误报告",
                "User Windows Error Reports",
            ),
        ];
        for &(id, raw_p, name_zh, name_en) in extra_sys {
            let Some(p) = expand_env(raw_p) else {
                continue;
            };
            if !p.exists() || is_system_critical_path(&p) {
                continue;
            }
            let key = p.to_string_lossy().to_ascii_lowercase();
            if already.contains(&key) {
                continue;
            }
            let (b, f) = measure_path(&p, cancel);
            if b > 0 {
                results.push(DirectCleanItem {
                    id: id.into(),
                    category: CleanCategory::Windows,
                    name_zh: name_zh.into(),
                    name_en: name_en.into(),
                    desc_zh: p.to_string_lossy().to_string(),
                    desc_en: p.to_string_lossy().to_string(),
                    paths: vec![p],
                    size: b,
                    file_count: f,
                    default_selected: true,
                    ai_item: None,
                });
            }
        }
    }

    // 2c. Per-app Electron/Chromium/WebView2, vendor depth-2, updater pending
    // installers, and ~/.cache/* discovery (each app reported as its own clear row!).
    let app_discovery_enabled =
        enabled_ids.is_none_or(|s| APP_SPECS.iter().any(|spec| s.contains(spec.id)));
    if !cancel.load(Ordering::Relaxed) && app_discovery_enabled {
        let mut already: HashSet<String> = results
            .iter()
            .flat_map(|r| r.paths.iter().map(|p| p.to_string_lossy().to_ascii_lowercase()))
            .collect();
        let is_already_covered = |already: &HashSet<String>, p: &Path| -> bool {
            let low = p.to_string_lossy().to_ascii_lowercase();
            already.iter().any(|existing| {
                low == *existing
                    || low.starts_with(&format!(r"{existing}\"))
                    || existing.starts_with(&format!(r"{low}\"))
            })
        };

        let safe_cache_subs = [
            "Cache",
            "Code Cache",
            "GPUCache",
            "DawnCache",
            "DawnGraphiteCache",
            "DawnWebGPUCache",
            "CachedData",
            "CachedExtensionVSIXs",
            "CrashDumps",
            "Crashpad",
            "CrashReports",
            "ShaderCache",
            "logs",
            r"Service Worker\CacheStorage",
            r"EBWebView\Default\Cache",
            r"EBWebView\Default\Code Cache",
            r"EBWebView\Default\GPUCache",
        ];

        const MIN_APP_CACHE_BYTES: u64 = 128 * 1024; // 128 KB for crisp detail
        let mut per_app: std::collections::BTreeMap<String, (Vec<PathBuf>, u64, u64)> =
            std::collections::BTreeMap::new();
        let mut updaters: Vec<(String, PathBuf, u64, u64)> = Vec::new();

        let vendor_containers = [
            "tencent",
            "jetbrains",
            "adobe",
            "netease",
            "kingsoft",
            "bytedance",
            "baidu",
            "alibaba",
            "unity",
        ];

        for root_opt in [dirs::config_dir(), dirs::data_local_dir()] {
            let Some(root) = root_opt else {
                continue;
            };
            let Ok(rd) = std::fs::read_dir(&root) else {
                continue;
            };
            for entry in rd.flatten() {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let app_dir = entry.path();
                if !app_dir.is_dir() {
                    continue;
                }
                let raw_name = entry.file_name().to_string_lossy().to_string();
                let app_lower = raw_name.to_ascii_lowercase();
                if matches!(
                    app_lower.as_str(),
                    "temp" | "packages" | "microsoft" | "google" | "mozilla" | "wcleaner"
                ) {
                    continue;
                }
                // Electron auto-updater leftover installers (`*-updater\pending`)
                if app_lower.ends_with("-updater") {
                    let pending = app_dir.join("pending");
                    if pending.is_dir()
                        && !is_system_critical_path(&pending)
                        && !is_already_covered(&already, &pending)
                    {
                        let (b, f) = measure_path(&pending, cancel);
                        if b >= MIN_APP_CACHE_BYTES {
                            already.insert(pending.to_string_lossy().to_ascii_lowercase());
                            updaters.push((raw_name, pending, b, f));
                        }
                    }
                    continue;
                }

                // Collect candidate app directories (depth 1 + depth 2 for vendor folders)
                let mut targets: Vec<(String, PathBuf)> = vec![(raw_name.clone(), app_dir.clone())];
                if vendor_containers.contains(&app_lower.as_str()) {
                    if let Ok(sub_rd) = std::fs::read_dir(&app_dir) {
                        for sub_entry in sub_rd.flatten() {
                            let sp = sub_entry.path();
                            if sp.is_dir() {
                                let sn = sub_entry.file_name().to_string_lossy().to_string();
                                targets.push((format!("{raw_name} / {sn}"), sp));
                            }
                        }
                    }
                }

                for (label, target_dir) in targets {
                    for sub in safe_cache_subs {
                        let c = target_dir.join(sub);
                        if !c.is_dir()
                            || is_system_critical_path(&c)
                            || is_already_covered(&already, &c)
                        {
                            continue;
                        }
                        let (b, f) = measure_path(&c, cancel);
                        if b >= MIN_APP_CACHE_BYTES {
                            already.insert(c.to_string_lossy().to_ascii_lowercase());
                            let slot = per_app
                                .entry(label.clone())
                                .or_insert_with(|| (Vec::new(), 0, 0));
                            slot.0.push(c);
                            slot.1 = slot.1.saturating_add(b);
                            slot.2 = slot.2.saturating_add(f);
                        }
                    }
                }
            }
        }

        for (app_label, (paths, size, files)) in per_app {
            let safe_id = app_label
                .to_ascii_lowercase()
                .replace([' ', '/', '\\'], "_");
            results.push(DirectCleanItem {
                id: format!("app_auto_{safe_id}"),
                category: CleanCategory::App,
                name_zh: format!("{app_label} 缓存"),
                name_en: format!("{app_label} Cache"),
                desc_zh: format!(
                    "命中 {} 个缓存目录（不删账号、配置与聊天记录）",
                    paths.len()
                ),
                desc_en: format!("{} cache folders (keeps settings & user data)", paths.len()),
                paths,
                size,
                file_count: files,
                default_selected: true,
                ai_item: None,
            });
        }

        for (upd_name, pending, size, files) in updaters {
            let app_clean = upd_name
                .strip_suffix("-updater")
                .unwrap_or(&upd_name)
                .to_string();
            let safe_id = upd_name.to_ascii_lowercase().replace([' ', '-'], "_");
            results.push(DirectCleanItem {
                id: format!("upd_auto_{safe_id}"),
                category: CleanCategory::App,
                name_zh: format!("{app_clean} 更新残留安装包"),
                name_en: format!("{app_clean} Updater Installers"),
                desc_zh: "应用历史更新残留安装包缓存（点击「查看」展开路径）".into(),
                desc_en: "Leftover updater installer cache (click View for path)".into(),
                paths: vec![pending],
                size,
                file_count: files,
                default_selected: true,
                ai_item: None,
            });
        }

        // Per-subdirectory discovery inside %USERPROFILE%\.cache\*
        if enabled_ids.is_none_or(|s| s.contains("ai_dev_all")) {
            if let Some(cache_home) = expand_env("%USERPROFILE%\\.cache") {
                if let Ok(rd) = std::fs::read_dir(&cache_home) {
                    for entry in rd.flatten() {
                        if cancel.load(Ordering::Relaxed) {
                            break;
                        }
                        let p = entry.path();
                        if !p.is_dir()
                            || is_system_critical_path(&p)
                            || is_already_covered(&already, &p)
                        {
                            continue;
                        }
                        let (b, f) = measure_path(&p, cancel);
                        if b >= MIN_APP_CACHE_BYTES {
                            already.insert(p.to_string_lossy().to_ascii_lowercase());
                            let cname = entry.file_name().to_string_lossy().to_string();
                            let safe_id = cname.to_ascii_lowercase().replace([' ', '-'], "_");
                            results.push(DirectCleanItem {
                                id: format!("dotcache_{safe_id}"),
                                category: CleanCategory::AiDev,
                                name_zh: format!(".cache / {cname} 缓存"),
                                name_en: format!(".cache / {cname}"),
                                desc_zh: "用户 .cache 目录下可重建缓存（点击「查看」展开路径）".into(),
                                desc_en: "Rebuildable user .cache directory (click View for path)".into(),
                                paths: vec![p],
                                size: b,
                                file_count: f,
                                default_selected: true,
                                ai_item: None,
                            });
                        }
                    }
                }
            }
        }
    }

    // 3. AI & development caches + AI agent process files merged cleanly (deduplicated)
    if !cancel.load(Ordering::Relaxed)
        && enabled_ids.is_none_or(|s| s.contains("ai_dev_all"))
    {
        let already_ai: HashSet<String> = results
            .iter()
            .flat_map(|r| r.paths.iter().map(|p| p.to_string_lossy().to_ascii_lowercase()))
            .collect();
        let is_dup = |p: &Path| -> bool {
            let low = p.to_string_lossy().to_ascii_lowercase();
            already_ai.iter().any(|existing| {
                low == *existing
                    || low.starts_with(&format!(r"{existing}\"))
                    || existing.starts_with(&format!(r"{low}\"))
            })
        };
        let ai_items = scan_ai_and_build_caches(&[], cancel);
        for ai in ai_items {
            if ai.size == 0 || is_system_critical_path(&ai.path) || is_dup(&ai.path) {
                continue;
            }
            let fc = if ai.path.is_dir() { 0 } else { 1 };
            results.push(DirectCleanItem {
                id: format!("ai::{}", ai.id),
                category: CleanCategory::AiDev,
                name_zh: ai.name_zh.clone(),
                name_en: ai.name_en.clone(),
                desc_zh: ai.desc_zh.clone(),
                desc_en: ai.desc_en.clone(),
                paths: vec![ai.path.clone()],
                size: ai.size,
                file_count: fc,
                default_selected: ai.default_selected,
                ai_item: Some(ai),
            });
        }
    }

    results.sort_by_key(|a| std::cmp::Reverse(a.size));
    results
}

fn collect_files_to_clean(root: &Path, cancel: &AtomicBool, out: &mut Vec<(PathBuf, u64)>) {
    if cancel.load(Ordering::Relaxed) || is_system_critical_path(root) {
        return;
    }
    let Ok(meta) = std::fs::symlink_metadata(root) else {
        return;
    };
    if meta.file_type().is_symlink() {
        return;
    }
    if meta.is_file() {
        out.push((root.to_path_buf(), meta.len()));
        return;
    }
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, depth)) = stack.pop() {
        if depth > 18 || cancel.load(Ordering::Relaxed) {
            continue;
        }
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in rd.flatten() {
            let p = entry.path();
            if is_system_critical_path(&p) {
                continue;
            }
            let Ok(ft) = entry.file_type() else {
                continue;
            };
            if ft.is_symlink() {
                continue;
            }
            if ft.is_file() {
                let sz = entry.metadata().map(|m| m.len()).unwrap_or(0);
                out.push((p, sz));
            } else if ft.is_dir() {
                stack.push((p, depth + 1));
            }
        }
    }
}

enum RemoveStatus {
    Ok,
    Locked,
    Denied,
    Other,
}

fn classify_io_error(e: &std::io::Error) -> RemoveStatus {
    if e.kind() == std::io::ErrorKind::NotFound || matches!(e.raw_os_error(), Some(2) | Some(3)) {
        return RemoveStatus::Ok;
    }
    match e.raw_os_error() {
        Some(32) | Some(33) => RemoveStatus::Locked,
        Some(5) | Some(740) => RemoveStatus::Denied,
        _ if e.kind() == std::io::ErrorKind::PermissionDenied => RemoveStatus::Denied,
        _ => RemoveStatus::Other,
    }
}

fn classify_error_text(err: &str) -> RemoveStatus {
    let el = err.to_ascii_lowercase();
    if el.contains("os error 32")
        || el.contains("os error 33")
        || el.contains("being used by another process")
        || el.contains("另一个程序正在使用")
        || el.contains("共享")
    {
        return RemoveStatus::Locked;
    }
    if el.contains("os error 5")
        || el.contains("os error 740")
        || el.contains("denied")
        || el.contains("拒绝")
        || el.contains("permission")
    {
        return RemoveStatus::Denied;
    }
    RemoveStatus::Other
}

fn remove_file_best_effort(path: &Path) -> RemoveStatus {
    let target = crate::extended_path(path);
    match std::fs::remove_file(&target) {
        Ok(()) => return RemoveStatus::Ok,
        Err(e)
            if e.kind() == std::io::ErrorKind::NotFound
                || matches!(e.raw_os_error(), Some(2) | Some(3)) =>
        {
            return RemoveStatus::Ok;
        }
        Err(e) if matches!(e.raw_os_error(), Some(32) | Some(33)) => {
            return RemoveStatus::Locked;
        }
        Err(_) => {}
    }
    if let Ok(meta) = std::fs::symlink_metadata(&target) {
        if !meta.file_type().is_symlink() {
            let mut perms = meta.permissions();
            #[allow(clippy::permissions_set_readonly_false)]
            perms.set_readonly(false);
            let _ = std::fs::set_permissions(&target, perms);
        }
    }
    match std::fs::remove_file(&target) {
        Ok(()) => RemoveStatus::Ok,
        Err(e) => classify_io_error(&e),
    }
}

/// Cleans the selected `DirectCleanItem`s using either same-volume quarantine
/// (`CleanMode::Quarantine`) or direct removal (`CleanMode::Delete`).
pub fn clean_items(
    items: &[DirectCleanItem],
    mode: CleanMode,
    cancel: &AtomicBool,
    done: &std::sync::atomic::AtomicU64,
) -> DirectCleanSummary {
    let mut summary = DirectCleanSummary::default();
    let mut seen_files: HashSet<String> = HashSet::new();
    let mut all_paths: Vec<PathBuf> = Vec::new();
    let mut item_sizes: Vec<(DirectCleanItem, Vec<(PathBuf, u64)>)> = Vec::new();

    for item in items {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let mut raw_files = Vec::new();
        for p in &item.paths {
            collect_files_to_clean(p, cancel, &mut raw_files);
        }
        // Deduplicate overlapping file paths across specs so neither size nor counts double-count.
        let mut files = Vec::new();
        for (p, sz) in raw_files {
            let key = p.to_string_lossy().to_ascii_lowercase();
            if seen_files.insert(key) {
                all_paths.push(p.clone());
                files.push((p, sz));
            }
        }
        item_sizes.push((item.clone(), files));
    }

    match mode {
        CleanMode::Quarantine => {
            let outcome = quarantine::quarantine_paths(&all_paths, cancel, done);
            summary.quarantined_files = outcome.moved;
            summary.quarantined_bytes = outcome.moved_bytes;
            let was_cancelled = cancel.load(Ordering::Relaxed);
            let mut failed_map: std::collections::HashMap<String, &str> =
                std::collections::HashMap::new();
            for (fp, err) in &outcome.failed {
                let key = fp.to_ascii_lowercase();
                if err == "reparse point skipped" {
                    summary.skipped_files += 1;
                    failed_map.insert(key, err.as_str());
                    continue;
                }
                failed_map.insert(key, err.as_str());
            }
            for (item, files) in item_sizes {
                let mut any_ok = false;
                let mut locked = 0usize;
                let mut denied = 0usize;
                let mut other = 0usize;
                for (p, _) in &files {
                    let key = p.to_string_lossy().to_ascii_lowercase();
                    if let Some(err) = failed_map.get(&key) {
                        if *err == "reparse point skipped" {
                            continue;
                        }
                        match classify_error_text(err) {
                            RemoveStatus::Ok => any_ok = true,
                            RemoveStatus::Locked => locked += 1,
                            RemoveStatus::Denied => denied += 1,
                            RemoveStatus::Other => other += 1,
                        }
                    } else if !was_cancelled || !p.exists() {
                        any_ok = true;
                    }
                }
                let item_failed = locked + denied + other;
                summary.locked_files += locked;
                summary.denied_files += denied;
                summary.failed_files += item_failed;
                if denied > 0 {
                    summary.needs_elevation = true;
                }
                if item_failed > 0 {
                    summary.failed_items.push(DirectCleanFailItem {
                        id: item.id.clone(),
                        name_zh: item.name_zh.clone(),
                        name_en: item.name_en.clone(),
                        locked,
                        denied,
                        other,
                    });
                }
                if any_ok {
                    summary.cleaned_ids.push(item.id);
                }
            }
        }
        CleanMode::Delete => {
            for (item, files) in item_sizes {
                if cancel.load(Ordering::Relaxed) {
                    break;
                }
                let mut item_any_ok = false;
                let mut locked = 0usize;
                let mut denied = 0usize;
                let mut other = 0usize;
                for (path, size) in files {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    if is_system_critical_path(&path) {
                        summary.skipped_files += 1;
                    } else {
                        match remove_file_best_effort(&path) {
                            RemoveStatus::Ok => {
                                summary.deleted_files += 1;
                                summary.freed_bytes = summary.freed_bytes.saturating_add(size);
                                item_any_ok = true;
                            }
                            RemoveStatus::Locked => {
                                locked += 1;
                            }
                            RemoveStatus::Denied => {
                                denied += 1;
                            }
                            RemoveStatus::Other => {
                                other += 1;
                            }
                        }
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
                let item_failed = locked + denied + other;
                summary.locked_files += locked;
                summary.denied_files += denied;
                summary.failed_files += item_failed;
                if denied > 0 {
                    summary.needs_elevation = true;
                }
                if item_failed > 0 {
                    summary.failed_items.push(DirectCleanFailItem {
                        id: item.id.clone(),
                        name_zh: item.name_zh.clone(),
                        name_en: item.name_en.clone(),
                        locked,
                        denied,
                        other,
                    });
                }
                if item_any_ok {
                    summary.cleaned_ids.push(item.id);
                }
            }
        }
    }
    summary
        .failed_items
        .sort_by_key(|f| std::cmp::Reverse(f.locked + f.denied + f.other));
    summary
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_covers_windows_browser_and_app() {
        let items = catalog_items();
        assert!(items.iter().any(|i| i.category == CleanCategory::Windows));
        assert!(items.iter().any(|i| i.category == CleanCategory::Browser));
        assert!(items.iter().any(|i| i.category == CleanCategory::App));
    }

    #[test]
    fn expands_windows_temp_var() {
        let p = expand_env("%SYSTEMROOT%\\Temp");
        assert!(p.is_some());
    }

    #[test]
    fn classifies_locked_denied_and_not_found_separately() {
        assert!(matches!(
            classify_io_error(&std::io::Error::from_raw_os_error(32)),
            RemoveStatus::Locked
        ));
        assert!(matches!(
            classify_io_error(&std::io::Error::from_raw_os_error(33)),
            RemoveStatus::Locked
        ));
        assert!(matches!(
            classify_io_error(&std::io::Error::from_raw_os_error(5)),
            RemoveStatus::Denied
        ));
        assert!(matches!(
            classify_io_error(&std::io::Error::from_raw_os_error(740)),
            RemoveStatus::Denied
        ));
        assert!(matches!(
            classify_io_error(&std::io::Error::from_raw_os_error(2)),
            RemoveStatus::Ok
        ));
        assert!(matches!(
            classify_error_text("The process cannot access the file (os error 32)"),
            RemoveStatus::Locked
        ));
        assert!(matches!(
            classify_error_text("Access is denied. (os error 5)"),
            RemoveStatus::Denied
        ));
    }
}
