use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Lang {
    #[serde(rename = "zh-CN")]
    ZhCn,
    #[serde(rename = "en-US")]
    EnUs,
}

impl Default for Lang {
    fn default() -> Self {
        Self::ZhCn
    }
}

impl Lang {
    pub fn from_code(code: &str) -> Self {
        if code.to_ascii_lowercase().starts_with("en") {
            Self::EnUs
        } else {
            Self::ZhCn
        }
    }

    pub fn display_name(self) -> &'static str {
        match self {
            Self::ZhCn => "简体中文",
            Self::EnUs => "English",
        }
    }
}

pub struct Strings {
    pub nav_custom: &'static str,
    pub nav_settings: &'static str,
    pub search_placeholder: &'static str,
    pub select_all: &'static str,
    pub select_none: &'static str,
    pub btn_cancel: &'static str,
    pub btn_close: &'static str,
    pub status_nothing_selected: &'static str,
    pub view_source: &'static str,

    // Duplicates page
    pub dup_preset_downloads: &'static str,
    pub dup_preset_desktop: &'static str,
    pub dup_preset_documents: &'static str,
    pub dup_btn_recycle: &'static str,
    pub dup_btn_permanent: &'static str,
    pub dup_empty_hint: &'static str,

    // AI & Build Cache page
    pub ai_btn_recycle: &'static str,
    pub ai_btn_permanent: &'static str,
    pub ai_empty_hint: &'static str,

    // Registry page
    pub reg_filter_all: &'static str,
    pub reg_filter_orphaned: &'static str,
    pub reg_filter_startup: &'static str,
    pub reg_filter_history: &'static str,
    pub reg_items_heading: &'static str,
    pub reg_search_placeholder: &'static str,
    pub reg_empty_scanning: &'static str,
    pub reg_empty_none: &'static str,
    pub reg_empty_hint: &'static str,

    // Tweaks page
    pub tweaks_applied: &'static str,
    pub tweaks_open: &'static str,
    pub tweaks_empty_hint: &'static str,

    // Custom page
    pub custom_name_label: &'static str,
    pub custom_save: &'static str,
    pub custom_load_template: &'static str,

    // Settings page
    pub settings_databases: &'static str,
    pub settings_winapp2: &'static str,
    pub settings_winapp_cn: &'static str,
    pub settings_custom_db: &'static str,
    pub settings_browse: &'static str,
    pub settings_clear: &'static str,
    pub settings_exclusions: &'static str,
    pub settings_history: &'static str,
    pub settings_clear_history: &'static str,
    pub settings_no_history: &'static str,
}

pub fn strings(lang: Lang) -> Strings {
    match lang {
        Lang::ZhCn => Strings {
            nav_custom: "自定义规则",
            nav_settings: "设置",
            search_placeholder: "搜索应用、规则或文件名…",
            select_all: "全选",
            select_none: "取消全选",
            btn_cancel: "取消",
            btn_close: "关闭",
            status_nothing_selected: "请先勾选至少一个项目。",
            view_source: "查看规则源码",

            dup_preset_downloads: "下载",
            dup_preset_desktop: "桌面",
            dup_preset_documents: "文档",
            dup_btn_recycle: "删除到回收站",
            dup_btn_permanent: "永久删除",
            dup_empty_hint: "选择扫描目录与匹配规则后，点击“查找重复文件”开始分析。",

            ai_btn_recycle: "移入回收站",
            ai_btn_permanent: "永久删除",
            ai_empty_hint: "点击“扫描 AI 与编译缓存”自动检测本机 AI 工具与 GPU 缓存；添加代码目录可同时深度扫描 target / .next / __pycache__ / *.tmp 等编译临时文件。",

            reg_filter_all: "全部",
            reg_filter_orphaned: "失效残留",
            reg_filter_startup: "启动与卸载",
            reg_filter_history: "历史记录",
            reg_items_heading: "扫描项",
            reg_search_placeholder: "搜索注册表路径、名称或原因…",
            reg_empty_scanning: "正在扫描 Windows 注册表失效项…",
            reg_empty_none: "当前分类下没有失效的注册表项。",
            reg_empty_hint: "点击“扫描注册表”检查失效卸载残留、失效启动项、MUI 缓存、兼容性记录与共享 DLL；清理前将自动保存备份记录。",

            tweaks_applied: "已应用",
            tweaks_open: "未应用",
            tweaks_empty_hint: "当前筛选或搜索下没有匹配的优化项。",

            custom_name_label: "规则名称：",
            custom_save: "保存并重载",
            custom_load_template: "加载模板",

            settings_databases: "清理规则库",
            settings_winapp2: "启用 Winapp2.ini（社区通用规则）",
            settings_winapp_cn: "启用 winapp_cn.ini（国产常用软件规则）",
            settings_custom_db: "外部自定义数据库 (.ini)",
            settings_browse: "浏览…",
            settings_clear: "清除",
            settings_exclusions: "全局排除项",
            settings_history: "清理历史记录",
            settings_clear_history: "清空历史",
            settings_no_history: "尚无清理记录。",
        },
        Lang::EnUs => Strings {
            nav_custom: "Custom Rules",
            nav_settings: "Settings",
            search_placeholder: "Search apps, rules, or filenames…",
            select_all: "Select all",
            select_none: "Select none",
            btn_cancel: "Cancel",
            btn_close: "Close",
            status_nothing_selected: "Please select at least one item first.",
            view_source: "Show source",

            dup_preset_downloads: "Downloads",
            dup_preset_desktop: "Desktop",
            dup_preset_documents: "Documents",
            dup_btn_recycle: "Move to Recycle Bin",
            dup_btn_permanent: "Delete Permanently",
            dup_empty_hint: "Pick folders and match modes above, then click Find Duplicates.",

            ai_btn_recycle: "Move to Recycle Bin",
            ai_btn_permanent: "Delete Permanently",
            ai_empty_hint: "Click Scan to inspect system AI/GPU/package caches. Add project folders to also scan build artifacts and temp files.",

            reg_filter_all: "All",
            reg_filter_orphaned: "Orphaned",
            reg_filter_startup: "Startup/Uninst",
            reg_filter_history: "History",
            reg_items_heading: "Items",
            reg_search_placeholder: "Search registry path, name, or reason…",
            reg_empty_scanning: "Scanning Windows Registry…",
            reg_empty_none: "No registry issues in this category.",
            reg_empty_hint: "Click 'Scan Registry' to detect orphaned uninstallers, broken startup items, MUI/Compat caches, and invalid SharedDLLs.",

            tweaks_applied: "Applied",
            tweaks_open: "Open",
            tweaks_empty_hint: "No tweaks match the current filter or search.",

            custom_name_label: "Rule name:",
            custom_save: "Save & Reload",
            custom_load_template: "Load template",

            settings_databases: "Cleaner Databases",
            settings_winapp2: "Enable Winapp2.ini (Community rules)",
            settings_winapp_cn: "Enable winapp_cn.ini (Chinese domestic apps)",
            settings_custom_db: "External custom database (.ini)",
            settings_browse: "Browse…",
            settings_clear: "Clear",
            settings_exclusions: "Global Exclusions",
            settings_history: "Clean History",
            settings_clear_history: "Clear history",
            settings_no_history: "No clean runs recorded yet.",
        },
    }
}
