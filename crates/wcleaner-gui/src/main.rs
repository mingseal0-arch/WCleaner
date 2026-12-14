#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;

use eframe::egui::{self, Color32, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2, ViewportCommand};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use theme::{
    action_pill_button, apply_theme, build_app_icon, compact_pill_button, draw_brand_badge,
    draw_square_tag, draw_subtle_tag, draw_vec_icon, draw_vector_checkbox, icon_button,
    primary_cta_button, section_card, segmented_pills, vector_checkbox_row, Palette, VecIcon,
};
use wcleaner_core::ai_cache::{
    clean_ai_cache_items, scan_ai_and_build_caches, AiCacheItem, AiCacheKind,
};
use wcleaner_core::category::{localize_category, resolve_category};
use wcleaner_core::detector::DetectionService;
use wcleaner_core::disk_analyzer::{analyze_disk, list_available_drives, DiskNode, take_skipped_dir_count};
use wcleaner_core::duplicates::{
    delete_paths, scan_duplicates, smart_select_duplicates, DeleteMode, DeleteSummary,
    DuplicateGroup, DuplicateReason, DuplicateScanOptions,
};
use wcleaner_core::i18n::{strings, Lang};
use wcleaner_core::models::{format_bytes, CleanerEntry, ScanResult};
use wcleaner_core::parser::Winapp2Parser;
use wcleaner_core::process_guard::{
    close_locking_apps, detect_running_locking_apps, LockingApp,
};
use wcleaner_core::recycle::{empty_recycle_bin, scan_recycle_bin, RecycleBinInfo};
use wcleaner_core::reg_cleaner::{
    clean_registry_issues, scan_registry_issues, RegCleanSummary, RegIssue, RegIssueKind,
};
use wcleaner_core::scanner::CleaningService;
use wcleaner_core::settings::{AppSettings, ThemeMode};
use wcleaner_core::tweaks::{localize_tweak_category, TweakDatabase, TweakState};
use wcleaner_core::windows_update::{
    clean_update_cache_items, scan_windows_update_caches, UpdateCacheItem,
};
use wcleaner_core::{
    custom_rules_dir, ensure_dir, is_portable_mode, resolve_data_file, EMBEDDED_WINAPP2_INI,
    EMBEDDED_WINAPP_CN_INI,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Cleaner,
    Duplicates,
    AiCache,
    WindowsUpdate,
    Disk,
    Registry,
    Tweaks,
    Custom,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanerFilter {
    DefaultClean,
    CustomSelect,
    ChineseApps,
    SystemBrowser,
    ScanResults,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DupFilter {
    All,
    SameContent,
    SameName,
    Numbered,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AiFilter {
    All,
    Tools,
    ModelsGpu,
    BuildTemp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RegFilter {
    All,
    Orphaned,
    StartupUninstall,
    History,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TweakFilter {
    All,
    Open,
    Applied,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FolderPickTarget {
    Duplicates,
    AiProject,
    DiskAnalyze,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Info,
    Success,
    Warning,
}

#[derive(Debug, Clone)]
enum ConfirmAction {
    PermanentDeleteDuplicates(Vec<PathBuf>, u64),
    PermanentDeleteAiCache(Vec<AiCacheItem>, u64),
    PermanentDeleteUpdateCache(Vec<UpdateCacheItem>, u64),
    EmptyRecycleBin(RecycleBinInfo),
    CloseLockingApps {
        apps: Vec<LockingApp>,
        scans: Vec<ScanResult>,
    },
    ElevateForClean(usize),
    CleanRegistry(Vec<RegIssue>),
}

enum WorkerEvent {
    LoadedEntries {
        detected: Vec<CleanerEntry>,
        total_parsed: usize,
    },
    ScanFinished(Vec<ScanResult>),
    CleanFinished {
        freed_bytes: u64,
        deleted_items: usize,
        skipped_files: usize,
        permission_denied_files: usize,
        skipped_entries: Vec<(String, usize)>,
        closed_apps: usize,
        sys_cleaner_ran: bool,
    },
    DuplicatesScanned(Vec<DuplicateGroup>),
    DuplicatesDeleted {
        summary: DeleteSummary,
        deleted_paths: Vec<PathBuf>,
        mode: DeleteMode,
    },
    AiCacheScanned(Vec<AiCacheItem>),
    AiCacheCleaned {
        summary: DeleteSummary,
        cleaned_ids: Vec<String>,
        mode: DeleteMode,
    },
    UpdateCacheScanned(Vec<UpdateCacheItem>),
    UpdateCacheCleaned {
        summary: DeleteSummary,
        cleaned_ids: Vec<String>,
        mode: DeleteMode,
    },
    RecycleBinEmptied {
        summary: DeleteSummary,
    },
    TweaksChecked {
        states: Vec<(String, TweakState)>,
        silent: bool,
    },
    TweaksActionDone {
        applied: usize,
        reset: usize,
        failed: usize,
        needs_explorer: bool,
        needs_reboot: bool,
    },
    RegistryScanned(Vec<RegIssue>),
    RegistryCleaned {
        summary: RegCleanSummary,
        cleaned_ids: Vec<String>,
    },
    DiskAnalyzed(Option<DiskNode>),
}

struct WCleanerApp {
    tab: ActiveTab,
    last_main_tab: ActiveTab,
    settings: AppSettings,
    search_query: String,

    // Cleaner state
    cleaner_filter: CleanerFilter,
    entries: Vec<CleanerEntry>,
    selected_entries: HashSet<String>,
    total_parsed_rules: usize,
    scan_results: Vec<ScanResult>,
    scan_selected_files: HashSet<String>,
    scan_file_limits: HashMap<String, usize>,
    expanded_scan_entry: Option<String>,
    source_modal: Option<(String, String)>,

    // Duplicates state
    dup_filter: DupFilter,
    dup_options: DuplicateScanOptions,
    dup_groups: Vec<DuplicateGroup>,
    dup_selected: HashSet<PathBuf>,
    expanded_dup_group: Option<String>,
    dup_path_input: String,

    // AI & Build Cache state
    ai_filter: AiFilter,
    ai_project_roots: Vec<PathBuf>,
    ai_items: Vec<AiCacheItem>,
    ai_selected: HashSet<String>,
    ai_scanned_once: bool,
    expanded_ai_group: Option<String>,
    ai_path_input: String,

    // Windows Update Cache state
    update_items: Vec<UpdateCacheItem>,
    update_selected: HashSet<String>,
    update_scanned_once: bool,

    // Recycle Bin state (shown on the Cleaner tab)
    recycle_info: Option<RecycleBinInfo>,

    // Registry Cleaner state
    reg_filter: RegFilter,
    reg_issues: Vec<RegIssue>,
    reg_selected: HashSet<String>,
    reg_scanned_once: bool,

    // Disk Space Analyzer state
    disk_drives: Vec<PathBuf>,
    disk_target: PathBuf,
    disk_tree: Option<DiskNode>,
    disk_nav_path: Vec<usize>,
    disk_progress_files: Arc<AtomicU64>,
    disk_progress_bytes: Arc<AtomicU64>,
    disk_only_dirs: bool,

    // Tweaks state
    tweak_filter: TweakFilter,
    tweak_db: TweakDatabase,
    tweak_states: HashMap<String, TweakState>,
    tweak_selected: HashSet<String>,

    // Custom rules editor state
    custom_files: Vec<(String, PathBuf)>,
    custom_name: String,
    custom_content: String,

    // Settings exclusions state (checkbox-based like Duplicates)
    new_exclusion_input: String,
    selected_exclusions: HashSet<String>,

    // Confirmation modal
    confirm_modal: Option<ConfirmAction>,

    // Async worker state
    egui_ctx: egui::Context,
    busy: bool,
    clean_stage: Arc<AtomicU8>,
    toast: Option<(String, ToastKind)>,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerEvent>>,
    folder_rx: Option<(FolderPickTarget, Receiver<Option<PathBuf>>)>,
}

impl WCleanerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_chinese_fonts(&cc.egui_ctx);
        let mut settings = AppSettings::load();
        if settings.theme == ThemeMode::System {
            settings.theme = ThemeMode::Light;
        }
        apply_theme(&cc.egui_ctx, settings.theme);

        let tweak_db = TweakDatabase::load_default();
        let custom_files = list_custom_files();
        let disk_drives = list_available_drives();
        let disk_target = disk_drives
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from(r"C:\"));

        let mut app = Self {
            tab: ActiveTab::Cleaner,
            last_main_tab: ActiveTab::Cleaner,
            settings,
            search_query: String::new(),
            cleaner_filter: CleanerFilter::DefaultClean,
            entries: Vec::new(),
            selected_entries: HashSet::new(),
            total_parsed_rules: 0,
            scan_results: Vec::new(),
            scan_selected_files: HashSet::new(),
            scan_file_limits: HashMap::new(),
            expanded_scan_entry: None,
            source_modal: None,
            dup_filter: DupFilter::All,
            dup_options: DuplicateScanOptions::default(),
            dup_groups: Vec::new(),
            dup_selected: HashSet::new(),
            expanded_dup_group: None,
            dup_path_input: String::new(),
            ai_filter: AiFilter::All,
            ai_project_roots: Vec::new(),
            ai_items: Vec::new(),
            ai_selected: HashSet::new(),
            ai_scanned_once: false,
            expanded_ai_group: None,
            ai_path_input: String::new(),
            update_items: Vec::new(),
            update_selected: HashSet::new(),
            update_scanned_once: false,
            recycle_info: None,
            reg_filter: RegFilter::All,
            reg_issues: Vec::new(),
            reg_selected: HashSet::new(),
            reg_scanned_once: false,
            disk_drives,
            disk_target,
            disk_tree: None,
            disk_nav_path: Vec::new(),
            disk_progress_files: Arc::new(AtomicU64::new(0)),
            disk_progress_bytes: Arc::new(AtomicU64::new(0)),
            disk_only_dirs: false,
            tweak_filter: TweakFilter::All,
            tweak_db,
            tweak_states: HashMap::new(),
            tweak_selected: HashSet::new(),
            custom_files,
            custom_name: String::new(),
            custom_content: String::new(),
            new_exclusion_input: String::new(),
            selected_exclusions: HashSet::new(),
            confirm_modal: None,
            egui_ctx: cc.egui_ctx.clone(),
            busy: false,
            clean_stage: Arc::new(AtomicU8::new(0)),
            toast: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            folder_rx: None,
        };

        app.start_load_entries();
        app
    }

    // --- Background Workers --------------------------------------------------

    fn cancel_current_task(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.clean_stage.store(0, Ordering::Relaxed);
        self.rx = None;
        self.busy = false;
        let msg = if self.settings.language == Lang::ZhCn {
            "已取消当前任务".to_string()
        } else {
            "Task cancelled.".to_string()
        };
        self.toast = Some((msg, ToastKind::Info));
    }

    fn pick_folder_sync(&mut self, target: FolderPickTarget) {
        let lang = self.settings.language;
        let title = match (lang, target) {
            (Lang::ZhCn, FolderPickTarget::Duplicates) => "选择重复文件扫描目录",
            (Lang::ZhCn, FolderPickTarget::AiProject) => "选择代码项目目录",
            (Lang::ZhCn, FolderPickTarget::DiskAnalyze) => "选择要分析空间占用的目录",
            (Lang::EnUs, FolderPickTarget::Duplicates) => "Select Folder to Scan for Duplicates",
            (Lang::EnUs, FolderPickTarget::AiProject) => "Select Project Directory",
            (Lang::EnUs, FolderPickTarget::DiskAnalyze) => "Select Directory to Analyze",
        }
        .to_string();

        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.folder_rx = Some((target, rx));
        std::thread::spawn(move || {
            let picked = pick_folder_windows_sta(&title);
            let _ = tx.send(picked);
            ctx.request_repaint();
        });
    }

    fn start_load_entries(&mut self) {
        self.busy = true;
        self.scan_results.clear();

        let settings = self.settings.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if settings.enable_winapp_cn {
                if let Some(p) = resolve_data_file("winapp_cn.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                } else {
                    raw.extend(Winapp2Parser::parse(EMBEDDED_WINAPP_CN_INI, "winapp_cn.ini"));
                }
            }
            if settings.enable_winapp2 {
                if let Some(p) = resolve_data_file("Winapp2.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                } else {
                    raw.extend(Winapp2Parser::parse(EMBEDDED_WINAPP2_INI, "Winapp2.ini"));
                }
            }
            if let Some(custom) = &settings.custom_database_path {
                let p = PathBuf::from(custom);
                if p.exists() {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                }
            }
            let cdir = custom_rules_dir();
            if cdir.is_dir() {
                if let Ok(rd) = std::fs::read_dir(cdir) {
                    for item in rd.flatten() {
                        let p = item.path();
                        if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                            if let Ok(list) = Winapp2Parser::parse_file(&p) {
                                raw.extend(list);
                            }
                        }
                    }
                }
            }

            let total_parsed = raw.len();
            let detector = DetectionService::new();
            let detected: Vec<CleanerEntry> = detector.filter_installed(raw);

            let _ = tx.send(WorkerEvent::LoadedEntries {
                detected,
                total_parsed,
            });
            ctx.request_repaint();
        });
    }

    fn start_scan(&mut self) {
        let mut picked: Vec<CleanerEntry> = self
            .entries
            .iter()
            .filter(|e| self.selected_entries.contains(&e.name))
            .cloned()
            .collect();

        if picked.is_empty() {
            picked = self
                .entries
                .iter()
                .filter(|e| e.warning.is_none())
                .cloned()
                .collect();
            for e in &picked {
                self.selected_entries.insert(e.name.clone());
            }
        }

        if picked.is_empty() {
            let msg = strings(self.settings.language).status_nothing_selected.to_string();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }

        self.busy = true;
        self.scan_results.clear();
        self.scan_selected_files.clear();
        self.expanded_scan_entry = None;
        self.toast = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let exclusions = self.settings.parsed_exclusions();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let svc = CleaningService::new(exclusions);
            let mut results = svc.scan_entries(&picked, &cancel);
            results.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
            let _ = tx.send(WorkerEvent::ScanFinished(results));
            ctx.request_repaint();
        });
    }

    fn start_clean(&mut self) {
        if self.scan_results.is_empty() {
            self.start_scan();
            return;
        }
        // Only clean files that remain checked in scan_selected_files
        let scans: Vec<ScanResult> = self
            .scan_results
            .iter()
            .filter_map(|r| {
                let files: Vec<_> = r
                    .files
                    .iter()
                    .filter(|f| self.scan_selected_files.contains(&f.path))
                    .cloned()
                    .collect();
                if files.is_empty() && r.reg_keys.is_empty() {
                    return None;
                }
                let total_bytes = files.iter().map(|f| f.size).sum();
                Some(ScanResult {
                    entry_name: r.entry_name.clone(),
                    files,
                    reg_keys: r.reg_keys.clone(),
                    total_bytes,
                    remove_self_paths: r.remove_self_paths.clone(),
                    depth_truncated_dirs: r.depth_truncated_dirs,
                })
            })
            .collect();

        if scans.is_empty() {
            self.toast = Some((
                strings(self.settings.language).status_nothing_selected.to_string(),
                ToastKind::Warning,
            ));
            return;
        }

        // Detect running apps that lock targeted caches (Chrome, Edge, WeChat, etc.)
        let locking = detect_running_locking_apps(&scans);
        if !locking.is_empty() {
            self.confirm_modal = Some(ConfirmAction::CloseLockingApps {
                apps: locking,
                scans,
            });
            return;
        }

        self.start_clean_with_scans(scans, None);
    }

    fn start_clean_with_scans(
        &mut self,
        scans: Vec<ScanResult>,
        apps_to_close: Option<Vec<LockingApp>>,
    ) {
        self.busy = true;
        self.clean_stage.store(1, Ordering::Relaxed);
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let exclusions = self.settings.parsed_exclusions();
        let cancel = self.cancel_flag.clone();
        let stage = self.clean_stage.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let closed_apps = if let Some(apps) = apps_to_close {
                close_locking_apps(&apps)
            } else {
                0
            };
            let svc = CleaningService::new(exclusions);
            let cleaned = svc.clean_scan_results(&scans, &cancel);
            let freed_bytes = cleaned.iter().map(|c| c.freed_bytes).sum();
            let deleted_items = cleaned
                .iter()
                .map(|c| c.deleted_files + c.deleted_reg_keys)
                .sum();
            let skipped_files = cleaned.iter().map(|c| c.skipped_files).sum();
            let permission_denied_files = cleaned.iter().map(|c| c.permission_denied_files).sum();
            let mut skipped_entries: Vec<(String, usize)> = cleaned
                .iter()
                .filter(|c| c.skipped_files > 0)
                .map(|c| (c.entry_name.clone(), c.skipped_files))
                .collect();
            skipped_entries.sort_by(|a, b| b.1.cmp(&a.1));

            // Phase 2: Automatically invoke Windows Disk Cleanup (cleanmgr) and monitor until done/cancelled
            let mut sys_cleaner_ran = false;
            if !cancel.load(Ordering::Relaxed) {
                stage.store(2, Ordering::Relaxed);
                ctx.request_repaint();
                sys_cleaner_ran = run_and_monitor_windows_disk_cleanup(&cancel);
            }
            stage.store(0, Ordering::Relaxed);

            let _ = tx.send(WorkerEvent::CleanFinished {
                freed_bytes,
                deleted_items,
                skipped_files,
                permission_denied_files,
                skipped_entries,
                closed_apps,
                sys_cleaner_ran,
            });
            ctx.request_repaint();
        });
    }

    fn start_scan_duplicates(&mut self) {
        if self.dup_options.roots.is_empty() {
            let msg = if self.settings.language == Lang::ZhCn {
                "请先点击“+ 目录”或下方快捷目录（下载 / 桌面 / 文档）添加扫描路径".to_string()
            } else {
                "Please add at least one folder to scan.".to_string()
            };
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.toast = None;
        self.dup_groups.clear();
        self.dup_selected.clear();
        self.expanded_dup_group = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let opts = self.dup_options.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let groups = scan_duplicates(&opts, &cancel);
            let _ = tx.send(WorkerEvent::DuplicatesScanned(groups));
            ctx.request_repaint();
        });
    }

    fn start_delete_duplicates(&mut self, paths: Vec<PathBuf>, mode: DeleteMode) {
        if paths.is_empty() {
            self.toast = Some((
                strings(self.settings.language).status_nothing_selected.to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = delete_paths(&paths, mode);
            let failed_set: HashSet<String> = summary
                .failed_paths
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let deleted_paths: Vec<PathBuf> = paths
                .into_iter()
                .filter(|p| !failed_set.contains(&p.to_string_lossy().to_ascii_lowercase()))
                .collect();
            let _ = tx.send(WorkerEvent::DuplicatesDeleted {
                summary,
                deleted_paths,
                mode,
            });
            ctx.request_repaint();
        });
    }

    fn start_scan_ai_cache(&mut self) {
        self.busy = true;
        self.ai_scanned_once = true;
        self.toast = None;
        self.ai_items.clear();
        self.ai_selected.clear();
        self.expanded_ai_group = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let roots = self.ai_project_roots.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let items = scan_ai_and_build_caches(&roots, &cancel);
            let _ = tx.send(WorkerEvent::AiCacheScanned(items));
            ctx.request_repaint();
        });
    }

    fn start_clean_ai_cache(&mut self, items: Vec<AiCacheItem>, mode: DeleteMode) {
        if items.is_empty() {
            self.toast = Some((
                strings(self.settings.language).status_nothing_selected.to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_ai_cache_items(&items, mode);
            let failed_set: HashSet<String> = summary
                .failed_paths
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let cleaned_ids: Vec<String> = items
                .iter()
                .filter(|i| !failed_set.contains(&i.path.to_string_lossy().to_ascii_lowercase()))
                .map(|i| i.id.clone())
                .collect();
            let _ = tx.send(WorkerEvent::AiCacheCleaned {
                summary,
                cleaned_ids,
                mode,
            });
            ctx.request_repaint();
        });
    }

    fn start_scan_update_cache(&mut self) {
        self.busy = true;
        self.update_scanned_once = true;
        self.toast = None;
        self.update_items.clear();
        self.update_selected.clear();
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let items = scan_windows_update_caches(&cancel);
            let _ = tx.send(WorkerEvent::UpdateCacheScanned(items));
            ctx.request_repaint();
        });
    }

    fn start_clean_update_cache(&mut self, items: Vec<UpdateCacheItem>, mode: DeleteMode) {
        if items.is_empty() {
            self.toast = Some((
                strings(self.settings.language).status_nothing_selected.to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_update_cache_items(&items, mode);
            let failed_set: HashSet<String> = summary
                .failed_paths
                .iter()
                .map(|s| s.to_ascii_lowercase())
                .collect();
            let cleaned_ids: Vec<String> = items
                .iter()
                .filter(|i| !failed_set.contains(&i.path.to_string_lossy().to_ascii_lowercase()))
                .map(|i| i.id.clone())
                .collect();
            let _ = tx.send(WorkerEvent::UpdateCacheCleaned {
                summary,
                cleaned_ids,
                mode,
            });
            ctx.request_repaint();
        });
    }

    fn start_empty_recycle_bin(&mut self) {
        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = empty_recycle_bin();
            let _ = tx.send(WorkerEvent::RecycleBinEmptied { summary });
            ctx.request_repaint();
        });
    }

    fn start_check_tweaks(&mut self, silent: bool) {
        self.busy = true;
        if !silent {
            self.toast = None;
        }
        let rules: Vec<_> = self
            .tweak_db
            .rules
            .iter()
            .filter(|r| r.applies_to_current_os())
            .cloned()
            .collect();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let states: Vec<(String, TweakState)> = rules
                .iter()
                .map(|r| (r.id.clone(), TweakDatabase::check_state(r)))
                .collect();
            let _ = tx.send(WorkerEvent::TweaksChecked { states, silent });
            ctx.request_repaint();
        });
    }

    fn start_tweak_action(&mut self, apply: bool) {
        let picked: Vec<_> = self
            .tweak_db
            .rules
            .iter()
            .filter(|r| self.tweak_selected.contains(&r.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            self.toast = Some((
                strings(self.settings.language).status_nothing_selected.to_string(),
                ToastKind::Warning,
            ));
            return;
        }

        self.busy = true;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let mut applied = 0usize;
            let mut reset = 0usize;
            let mut failed = 0usize;
            let mut needs_explorer = false;
            let mut needs_reboot = false;

            for rule in &picked {
                let res = if apply {
                    TweakDatabase::apply(rule)
                } else {
                    TweakDatabase::reset(rule)
                };
                match res {
                    Ok(()) => {
                        if apply {
                            applied += 1;
                        } else {
                            reset += 1;
                        }
                        if rule.restart.as_deref() == Some("explorer") {
                            needs_explorer = true;
                        } else if rule.restart.as_deref() == Some("system") {
                            needs_reboot = true;
                        }
                    }
                    Err(_) => failed += 1,
                }
            }
            let _ = tx.send(WorkerEvent::TweaksActionDone {
                applied,
                reset,
                failed,
                needs_explorer,
                needs_reboot,
            });
            ctx.request_repaint();
        });
    }

    fn start_scan_registry(&mut self) {
        self.busy = true;
        self.reg_scanned_once = true;
        self.toast = None;
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let issues = scan_registry_issues(&cancel);
            let _ = tx.send(WorkerEvent::RegistryScanned(issues));
            ctx.request_repaint();
        });
    }

    fn start_clean_registry(&mut self) {
        let picked: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|i| self.reg_selected.contains(&i.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            let lang = self.settings.language;
            self.toast = Some((
                if lang == Lang::ZhCn {
                    "请先勾选需要清理的注册表项".to_string()
                } else {
                    "Please select registry items to clean".to_string()
                },
                ToastKind::Warning,
            ));
            return;
        }
        let cleaned_ids: Vec<String> = picked.iter().map(|i| i.id.clone()).collect();
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_registry_issues(&picked);
            let _ = tx.send(WorkerEvent::RegistryCleaned {
                summary,
                cleaned_ids,
            });
            ctx.request_repaint();
        });
    }

    fn start_analyze_disk(&mut self) {
        if !self.disk_target.is_dir() {
            let lang = self.settings.language;
            self.toast = Some((
                if lang == Lang::ZhCn {
                    format!("目标路径不存在：{}", self.disk_target.display())
                } else {
                    format!("Target path not found: {}", self.disk_target.display())
                },
                ToastKind::Warning,
            ));
            return;
        }
        self.busy = true;
        self.toast = None;
        self.disk_nav_path.clear();
        self.disk_progress_files.store(0, Ordering::Relaxed);
        self.disk_progress_bytes.store(0, Ordering::Relaxed);
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));

        let lang = self.settings.language;
        let target = self.disk_target.clone();
        let cancel = self.cancel_flag.clone();
        let pf = self.disk_progress_files.clone();
        let pb = self.disk_progress_bytes.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let node = analyze_disk(&target, &cancel, &pf, &pb, lang);
            let _ = tx.send(WorkerEvent::DiskAnalyzed(node));
            ctx.request_repaint();
        });
    }

    fn poll_worker(&mut self) {
        // 1. Poll isolated STA native folder picker
        if let Some((target, rx)) = &self.folder_rx {
            let target = *target;
            match rx.try_recv() {
                Ok(Some(dir)) => {
                    self.folder_rx = None;
                    let lang = self.settings.language;
                    match target {
                        FolderPickTarget::Duplicates => {
                            if !self.dup_options.roots.contains(&dir) {
                                self.dup_options.roots.push(dir.clone());
                                self.toast = Some((
                                    if lang == Lang::ZhCn {
                                        format!("已添加扫描目录：{}", dir.display())
                                    } else {
                                        format!("Added folder: {}", dir.display())
                                    },
                                    ToastKind::Info,
                                ));
                            }
                        }
                        FolderPickTarget::AiProject => {
                            if !self.ai_project_roots.contains(&dir) {
                                self.ai_project_roots.push(dir.clone());
                                if !self.busy {
                                    self.start_scan_ai_cache();
                                } else {
                                    self.toast = Some((
                                        if lang == Lang::ZhCn {
                                            format!("已添加项目目录：{}", dir.display())
                                        } else {
                                            format!("Added project folder: {}", dir.display())
                                        },
                                        ToastKind::Info,
                                    ));
                                }
                            }
                        }
                        FolderPickTarget::DiskAnalyze => {
                            self.disk_target = dir;
                            if !self.busy {
                                self.start_analyze_disk();
                            }
                        }
                    }
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {
                    self.folder_rx = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        // 2. Poll background scan/clean worker
        let Some(rx) = &self.rx else { return };
        let ev = match rx.try_recv() {
            Ok(ev) => ev,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => {
                self.busy = false;
                self.rx = None;
                let msg = if self.settings.language == Lang::ZhCn {
                    "后台任务意外中断，已自动恢复就绪状态".to_string()
                } else {
                    "Background task interrupted; ready again.".to_string()
                };
                self.toast = Some((msg, ToastKind::Warning));
                return;
            }
        };
        {
            self.busy = false;
            self.rx = None;
            let lang = self.settings.language;

            match ev {
                WorkerEvent::LoadedEntries {
                    detected,
                    total_parsed,
                } => {
                    self.total_parsed_rules = total_parsed;
                    self.selected_entries = detected
                        .iter()
                        .filter(|e| e.warning.is_none())
                        .map(|e| e.name.clone())
                        .collect();
                    self.entries = detected;
                }
                WorkerEvent::ScanFinished(results) => {
                    let total_bytes: u64 = results.iter().map(|r| r.total_bytes).sum();
                    let total_files: usize = results.iter().map(|r| r.files.len()).sum();
                    self.scan_selected_files = results
                        .iter()
                        .flat_map(|r| r.files.iter().map(|f| f.path.clone()))
                        .collect();
                    self.scan_results = results;
                    if !self.scan_results.is_empty() {
                        // Auto-jump to ScanResults when hits are found
                        self.cleaner_filter = CleanerFilter::ScanResults;
                        let mut msg = if lang == Lang::ZhCn {
                            format!(
                                "扫描完成：命中 {} 项（{} 个文件），预计可释放 {}",
                                self.scan_results.len(),
                                total_files,
                                format_bytes(total_bytes)
                            )
                        } else {
                            format!(
                                "Scan complete: {} entries ({} files), {} reclaimable",
                                self.scan_results.len(),
                                total_files,
                                format_bytes(total_bytes)
                            )
                        };
                        let total_truncated: usize = self
                            .scan_results
                            .iter()
                            .map(|r| r.depth_truncated_dirs)
                            .sum();
                        if total_truncated > 0 {
                            if lang == Lang::ZhCn {
                                msg.push_str(&format!(
                                    "；{} 个目录超出扫描深度上限，其内容未计入",
                                    total_truncated
                                ));
                            } else {
                                msg.push_str(&format!(
                                    "; {} directories exceeded the scan depth cap, contents not counted",
                                    total_truncated
                                ));
                            }
                        }
                        self.toast = Some((msg, ToastKind::Info));
                    } else {
                        let msg = if lang == Lang::ZhCn {
                            "扫描完成：系统很干净，未发现需要清理的文件".to_string()
                        } else {
                            "Scan complete: no junk files found.".to_string()
                        };
                        self.toast = Some((msg, ToastKind::Success));
                    }
                }
                WorkerEvent::CleanFinished {
                    freed_bytes,
                    deleted_items,
                    skipped_files,
                    permission_denied_files,
                    skipped_entries,
                    closed_apps,
                    sys_cleaner_ran,
                } => {
                    self.scan_results.clear();
                    self.scan_selected_files.clear();
                    self.expanded_scan_entry = None;
                    self.cleaner_filter = CleanerFilter::DefaultClean;
                    self.settings.record_clean(freed_bytes, deleted_items);
                    self.recycle_info = Some(scan_recycle_bin());
                    let mut extras = Vec::new();
                    if closed_apps > 0 {
                        extras.push(if lang == Lang::ZhCn {
                            format!("已关闭 {} 个占用程序", closed_apps)
                        } else {
                            format!("closed {} app(s)", closed_apps)
                        });
                    }
                    if sys_cleaner_ran {
                        extras.push(if lang == Lang::ZhCn {
                            "已完成系统磁盘清理".to_string()
                        } else {
                            "Windows Disk Cleanup completed".to_string()
                        });
                    }
                    let extra_note = if extras.is_empty() {
                        String::new()
                    } else {
                        format!("（{}）", extras.join(" · "))
                    };
                    let msg = if lang == Lang::ZhCn {
                        if skipped_files > 0 {
                            let top: Vec<String> = skipped_entries
                                .iter()
                                .take(3)
                                .map(|(n, c)| format!("{} ({})", n, c))
                                .collect();
                            let detail = if top.is_empty() {
                                String::new()
                            } else {
                                format!("：{}", top.join("、"))
                            };
                            format!(
                                "清理完成{}：删除 {} 项，释放 {}（跳过 {} 个被占用或受保护文件{}）",
                                extra_note,
                                deleted_items,
                                format_bytes(freed_bytes),
                                skipped_files,
                                detail
                            )
                        } else {
                            format!(
                                "清理完成{}：成功删除 {} 项，共释放 {}",
                                extra_note,
                                deleted_items,
                                format_bytes(freed_bytes)
                            )
                        }
                    } else {
                        format!(
                            "Cleaned{} {} items · Freed {} ({} skipped)",
                            extra_note,
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    };
                    self.toast = Some((msg, ToastKind::Success));

                    // If any files failed due to PermissionDenied and we are not elevated, prompt UAC
                    if permission_denied_files > 0 && !is_running_as_admin() {
                        self.confirm_modal = Some(ConfirmAction::ElevateForClean(permission_denied_files));
                    }
                }
                WorkerEvent::DuplicatesScanned(groups) => {
                    let total_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
                    let count = groups.len();
                    self.dup_groups = groups;
                    self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    let msg = if count == 0 {
                        if lang == Lang::ZhCn {
                            "扫描完成：所选目录中未发现重复文件".to_string()
                        } else {
                            "No duplicate files found.".to_string()
                        }
                    } else if lang == Lang::ZhCn {
                        format!(
                            "找到 {} 组重复文件，可释放 {}（已智能勾选 {} 个冗余副本）",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} groups ({} reclaimable, {} selected)",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    };
                    self.toast = Some((
                        msg,
                        if count == 0 { ToastKind::Success } else { ToastKind::Info },
                    ));
                }
                WorkerEvent::DuplicatesDeleted {
                    summary,
                    deleted_paths,
                    mode,
                } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let removed: HashSet<String> = deleted_paths
                        .iter()
                        .map(|p| p.to_string_lossy().to_ascii_lowercase())
                        .collect();
                    self.dup_selected
                        .retain(|p| !removed.contains(&p.to_string_lossy().to_ascii_lowercase()));
                    for g in &mut self.dup_groups {
                        g.files.retain(|f| {
                            !removed.contains(&f.path.to_string_lossy().to_ascii_lowercase())
                        });
                        g.reclaimable_bytes = g.files.iter().skip(1).map(|f| f.size).sum();
                    }
                    self.dup_groups.retain(|g| g.files.len() >= 2);

                    let msg = match (lang, mode) {
                        (Lang::ZhCn, DeleteMode::RecycleBin) => format!(
                            "已移入回收站 {} 个重复文件，释放 {}（失败 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        (Lang::ZhCn, DeleteMode::Permanent) => format!(
                            "已永久删除 {} 个重复文件，释放 {}（失败 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        _ => format!(
                            "Deleted {} files · {} freed ({} failed)",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                    };
                    self.toast = Some((
                        msg,
                        if summary.failed_count > 0 { ToastKind::Warning } else { ToastKind::Success },
                    ));
                }
                WorkerEvent::AiCacheScanned(items) => {
                    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
                    self.ai_selected = items
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.ai_items = items;
                    let msg = if self.ai_items.is_empty() {
                        if lang == Lang::ZhCn {
                            "未检测到本机 AI/编译缓存，可点击“+ 项目目录”扫描代码编译产物".to_string()
                        } else {
                            "No AI/build caches found.".to_string()
                        }
                    } else if lang == Lang::ZhCn {
                        format!(
                            "发现 {} 项 AI/编译缓存，总计 {}（已默认勾选 {} 项）",
                            self.ai_items.len(),
                            format_bytes(total_bytes),
                            self.ai_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} caches totaling {} ({} selected)",
                            self.ai_items.len(),
                            format_bytes(total_bytes),
                            self.ai_selected.len()
                        )
                    };
                    self.toast = Some((msg, ToastKind::Info));
                }
                WorkerEvent::AiCacheCleaned {
                    summary,
                    cleaned_ids,
                    mode,
                } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let id_set: HashSet<String> = cleaned_ids.into_iter().collect();
                    self.ai_selected.retain(|id| !id_set.contains(id));
                    self.ai_items.retain_mut(|item| {
                        if !id_set.contains(&item.id) {
                            return true;
                        }
                        if !item.path.exists() {
                            return false;
                        }
                        item.size = wcleaner_core::duplicates::path_size(&item.path);
                        item.size > 0
                    });

                    let msg = match (lang, mode) {
                        (Lang::ZhCn, DeleteMode::RecycleBin) => format!(
                            "已移入回收站 {} 项，释放 {}（跳过占用 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        (Lang::ZhCn, DeleteMode::Permanent) => format!(
                            "已永久删除 {} 项，释放 {}（跳过占用 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        _ => format!(
                            "Cleaned {} items · {} freed ({} skipped)",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                    };
                    self.toast = Some((
                        msg,
                        if summary.deleted_count == 0 && summary.failed_count > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                }
                WorkerEvent::UpdateCacheScanned(items) => {
                    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
                    self.update_selected = items
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.update_items = items;
                    let msg = if self.update_items.is_empty() {
                        if lang == Lang::ZhCn {
                            "未检测到 Windows 更新缓存（目录为空或不存在）".to_string()
                        } else {
                            "No Windows Update caches found.".to_string()
                        }
                    } else if lang == Lang::ZhCn {
                        format!(
                            "发现 {} 项更新缓存，总计 {}（已默认勾选）",
                            self.update_items.len(),
                            format_bytes(total_bytes)
                        )
                    } else {
                        format!(
                            "Found {} update caches totaling {}",
                            self.update_items.len(),
                            format_bytes(total_bytes)
                        )
                    };
                    self.toast = Some((msg, ToastKind::Info));
                }
                WorkerEvent::UpdateCacheCleaned {
                    summary,
                    cleaned_ids,
                    mode,
                } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let id_set: HashSet<String> = cleaned_ids.into_iter().collect();
                    self.update_selected.retain(|id| !id_set.contains(id));
                    self.update_items.retain_mut(|item| {
                        if !id_set.contains(&item.id) {
                            return true;
                        }
                        if !item.path.exists() {
                            return false;
                        }
                        item.size = wcleaner_core::duplicates::path_size(&item.path);
                        item.size > 0
                    });

                    let msg = match (lang, mode) {
                        (Lang::ZhCn, DeleteMode::RecycleBin) => format!(
                            "已移入回收站 {} 项，{}（跳过占用 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        (Lang::ZhCn, DeleteMode::Permanent) => format!(
                            "已永久删除 {} 项，{}（跳过占用 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        _ => format!(
                            "Cleaned {} items · {} freed ({} skipped)",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                    };
                    self.toast = Some((
                        msg,
                        if summary.deleted_count == 0 && summary.failed_count > 0 {
                            ToastKind::Warning
                        } else {
                            ToastKind::Success
                        },
                    ));
                }
                WorkerEvent::RecycleBinEmptied { summary } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    self.recycle_info = Some(scan_recycle_bin());
                    let msg = if lang == Lang::ZhCn {
                        format!(
                            "回收站已清空：删除 {} 项，释放 {}",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes)
                        )
                    } else {
                        format!(
                            "Recycle bin emptied: {} items removed, {} freed",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes)
                        )
                    };
                    self.toast = Some((msg, ToastKind::Success));
                }
                WorkerEvent::TweaksChecked { states, silent } => {
                    self.tweak_states = states.into_iter().collect();
                    if !silent {
                        let msg = if lang == Lang::ZhCn {
                            format!("已检查 {} 项系统优化设置", self.tweak_states.len())
                        } else {
                            format!("{} tweaks checked", self.tweak_states.len())
                        };
                        self.toast = Some((msg, ToastKind::Info));
                    }
                }
                WorkerEvent::TweaksActionDone {
                    applied,
                    reset,
                    failed,
                    needs_explorer,
                    needs_reboot,
                } => {
                    let mut note = if lang == Lang::ZhCn {
                        format!("系统优化完成：应用 {} 项 · 还原 {} 项", applied, reset)
                    } else {
                        format!("Tweaks done: {} applied · {} reset", applied, reset)
                    };
                    if failed > 0 {
                        note.push_str(&if lang == Lang::ZhCn {
                            format!(" · 失败 {} 项（请以管理员身份运行）", failed)
                        } else {
                            format!(" · {} failed (run as Administrator)", failed)
                        });
                    }
                    if needs_explorer {
                        note.push_str(" · 建议点击“重启桌面”生效");
                    } else if needs_reboot {
                        note.push_str(" · 部分设置需重启电脑生效");
                    }
                    self.toast = Some((
                        note,
                        if failed > 0 { ToastKind::Warning } else { ToastKind::Success },
                    ));
                    self.tweak_selected.clear();
                    self.start_check_tweaks(true);
                }
                WorkerEvent::RegistryScanned(issues) => {
                    self.reg_selected = issues
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.reg_issues = issues;
                    let msg = if self.reg_issues.is_empty() {
                        if lang == Lang::ZhCn {
                            "未检测到失效或残留的注册表条目，系统注册表非常干净！".to_string()
                        } else {
                            "No orphaned or invalid registry entries found!".to_string()
                        }
                    } else if lang == Lang::ZhCn {
                        format!(
                            "扫描完成：发现 {} 条可清理注册表项（已默认勾选 {} 条安全项）",
                            self.reg_issues.len(),
                            self.reg_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} registry issues ({} selected)",
                            self.reg_issues.len(),
                            self.reg_selected.len()
                        )
                    };
                    self.toast = Some((
                        msg,
                        if self.reg_issues.is_empty() {
                            ToastKind::Success
                        } else {
                            ToastKind::Info
                        },
                    ));
                }
                WorkerEvent::RegistryCleaned {
                    summary,
                    cleaned_ids,
                } => {
                    let backup_failed = !cleaned_ids.is_empty()
                        && summary.backup_path.is_none()
                        && summary.deleted_count == 0;
                    if backup_failed {
                        // Core aborts when the restorable backup cannot be created, so
                        // keep the items listed and warn instead of reporting success.
                        self.toast = Some((
                            if lang == Lang::ZhCn {
                                "注册表还原备份生成失败，为安全起见已取消清理（未删除任何项）".to_string()
                            } else {
                                "Registry restore backup failed; cleaning cancelled for safety (nothing deleted)".to_string()
                            },
                            ToastKind::Warning,
                        ));
                    } else {
                        if summary.deleted_count > 0 {
                            self.settings.record_clean(0, summary.deleted_count);
                        }
                        let removed: HashSet<String> = cleaned_ids.into_iter().collect();
                        self.reg_issues.retain(|i| !removed.contains(&i.id));
                        self.reg_selected.retain(|id| !removed.contains(id));

                        let mut msg = if lang == Lang::ZhCn {
                            format!("注册表清理完成：已清理 {} 项", summary.deleted_count)
                        } else {
                            format!("Registry cleaned: {} removed", summary.deleted_count)
                        };
                        if summary.failed_count > 0 {
                            msg.push_str(&if lang == Lang::ZhCn {
                                format!(" · 跳过 {} 项（HKLM 项需以管理员身份运行）", summary.failed_count)
                            } else {
                                format!(" · {} skipped (run as Administrator for HKLM)", summary.failed_count)
                            });
                        }
                        if summary.backup_path.is_some() {
                            msg.push_str(if lang == Lang::ZhCn {
                                " · 已保存可还原备份（.reg，双击即可恢复）"
                            } else {
                                " · Restorable .reg backup saved (double-click to restore)"
                            });
                        }
                        self.toast = Some((
                            msg,
                            if summary.failed_count > 0 {
                                ToastKind::Warning
                            } else {
                                ToastKind::Success
                            },
                        ));
                    }
                }
                WorkerEvent::DiskAnalyzed(node) => {
                    self.disk_nav_path.clear();
                    if let Some(root) = node {
                        let mut msg = if lang == Lang::ZhCn {
                            format!(
                                "磁盘分析完成：{} 共占用 {}（{} 个文件 · {} 个文件夹），双击文件夹可逐级进入",
                                root.path.display(),
                                format_bytes(root.size),
                                root.file_count,
                                root.dir_count
                            )
                        } else {
                            format!(
                                "Analysis complete: {} ({} · {} files · {} folders)",
                                root.path.display(),
                                format_bytes(root.size),
                                root.file_count,
                                root.dir_count
                            )
                        };
                        self.disk_tree = Some(root);
                        let skipped = take_skipped_dir_count();
                        if skipped > 0 {
                            msg.push_str(&if lang == Lang::ZhCn {
                                format!(" · 已跳过 {} 个无法读取的目录（权限或长路径）", skipped)
                            } else {
                                format!(" · {} unreadable directories skipped (permissions or long path)", skipped)
                            });
                        }
                        self.toast = Some((
                            msg,
                            if skipped > 0 { ToastKind::Warning } else { ToastKind::Success },
                        ));
                    } else {
                        self.toast = Some((
                            if lang == Lang::ZhCn {
                                "磁盘分析已取消或无权访问该目录".to_string()
                            } else {
                                "Disk analysis cancelled or access denied.".to_string()
                            },
                            ToastKind::Warning,
                        ));
                    }
                }
            }
        }
    }

    // --- 1. Merged Frameless Titlebar (Single unified bar, Reference UI!) ----

    fn render_merged_titlebar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        egui::TopBottomPanel::top("merged_titlebar")
            .exact_height(46.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_page)
                    .rounding(Rounding {
                        nw: 12.0,
                        ne: 12.0,
                        sw: 0.0,
                        se: 0.0,
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Left: circular W badge + single WCleaner name
                    draw_brand_badge(ui, pal);
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("WCleaner")
                            .size(15.0)
                            .strong()
                            .color(pal.text_primary),
                    );

                    // Right: utility icons + window controls (— □ ×)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if icon_button(
                            ui,
                            pal,
                            VecIcon::WinClose,
                            false,
                            true,
                            if lang == Lang::ZhCn { "关闭" } else { "Close" },
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        if icon_button(
                            ui,
                            pal,
                            VecIcon::WinMax,
                            false,
                            false,
                            if lang == Lang::ZhCn { "最大化 / 还原" } else { "Maximize" },
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                        }

                        if icon_button(
                            ui,
                            pal,
                            VecIcon::WinMin,
                            false,
                            false,
                            if lang == Lang::ZhCn { "最小化" } else { "Minimize" },
                        )
                        .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }

                        // Subtle vertical divider between app tools & window buttons
                        let (div_r, _) = ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_r.center().x, div_r.top() + 2.0),
                                Pos2::new(div_r.center().x, div_r.bottom() - 2.0),
                            ],
                            Stroke::new(1.0_f32, pal.border),
                        );

                        if icon_button(
                            ui,
                            pal,
                            VecIcon::Gear,
                            self.tab == ActiveTab::Settings,
                            false,
                            if lang == Lang::ZhCn { "设置" } else { "Settings" },
                        )
                        .clicked()
                        {
                            self.toast = None;
                            self.tab = if self.tab == ActiveTab::Settings {
                                self.last_main_tab
                            } else {
                                ActiveTab::Settings
                            };
                        }

                        if icon_button(
                            ui,
                            pal,
                            VecIcon::FileDoc,
                            self.tab == ActiveTab::Custom,
                            false,
                            if lang == Lang::ZhCn { "自定义规则" } else { "Custom Rules" },
                        )
                        .clicked()
                        {
                            self.toast = None;
                            self.tab = if self.tab == ActiveTab::Custom {
                                self.last_main_tab
                            } else {
                                self.custom_files = list_custom_files();
                                ActiveTab::Custom
                            };
                        }

                        let (theme_icon, theme_tip, next_mode) = if pal.dark {
                            (
                                VecIcon::Sun,
                                if lang == Lang::ZhCn { "切换亮色主题" } else { "Light Theme" },
                                ThemeMode::Light,
                            )
                        } else {
                            (
                                VecIcon::Moon,
                                if lang == Lang::ZhCn { "切换暗色主题" } else { "Dark Theme" },
                                ThemeMode::Dark,
                            )
                        };
                        if icon_button(ui, pal, theme_icon, false, false, theme_tip).clicked() {
                            self.settings.theme = next_mode;
                            let _ = self.settings.save();
                            apply_theme(ctx, next_mode);
                        }

                        let lang_label = match lang {
                            Lang::ZhCn => "中",
                            Lang::EnUs => "EN",
                        };
                        if compact_pill_button(ui, pal, lang_label, false).clicked() {
                            self.settings.language = match lang {
                                Lang::ZhCn => Lang::EnUs,
                                Lang::EnUs => Lang::ZhCn,
                            };
                            let _ = self.settings.save();
                        }

                        // Middle draggable space: drag to move window, double-click to maximize
                        let drag_w = ui.available_width().max(16.0);
                        let (_, drag_resp) = ui.allocate_exact_size(
                            Vec2::new(drag_w, 30.0),
                            Sense::click_and_drag(),
                        );
                        if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                        }
                        if drag_resp.double_clicked() {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                        }
                    });
                });
            });
    }

    // --- 2. Purpose-Built Summary Header (Clean, No Lightning Bolt!) ---------

    fn render_summary_header(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;

        let (headline, sub_left, sub_right, cta_icon, cta_label, cta_action) = match self.tab {
            ActiveTab::Cleaner => {
                let reclaim: u64 = self
                    .scan_results
                    .iter()
                    .flat_map(|r| r.files.iter())
                    .filter(|f| self.scan_selected_files.contains(&f.path))
                    .map(|f| f.size)
                    .sum();
                let files: usize = self
                    .scan_results
                    .iter()
                    .flat_map(|r| r.files.iter())
                    .filter(|f| self.scan_selected_files.contains(&f.path))
                    .count();
                if self.busy {
                    let stage = self.clean_stage.load(Ordering::Relaxed);
                    let (hl, sub_r) = if stage == 2 {
                        (
                            if lang == Lang::ZhCn { "正在运行系统磁盘清理…" } else { "Running Disk Cleanup…" },
                            if lang == Lang::ZhCn { "完成或关闭系统清理窗口后自动继续" } else { "Waiting for cleanmgr to finish" },
                        )
                    } else {
                        (
                            if lang == Lang::ZhCn { "正在处理…" } else { "Working…" },
                            if lang == Lang::ZhCn { "请稍候" } else { "Please wait" },
                        )
                    };
                    (
                        hl.to_string(),
                        format!("已勾选 {} 项规则", self.selected_entries.len()),
                        sub_r.to_string(),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else if !self.scan_results.is_empty() {
                    (
                        format!(
                            "{} {}",
                            if lang == Lang::ZhCn { "可释放" } else { "Reclaimable" },
                            format_bytes(reclaim)
                        ),
                        format!("{} 项命中", self.scan_results.len()),
                        format!("{} 个文件", files),
                        Some(VecIcon::Trash),
                        if lang == Lang::ZhCn { "立即清理" } else { "Clean Now" }.to_string(),
                        1u8,
                    )
                } else {
                    (
                        if lang == Lang::ZhCn {
                            format!("已识别 {} 项清理规则", self.entries.len())
                        } else {
                            format!("{} rules detected", self.entries.len())
                        },
                        format!("已勾选 {} 项", self.selected_entries.len()),
                        format!("规则库共 {} 条", self.total_parsed_rules),
                        None,
                        if lang == Lang::ZhCn { "开始扫描" } else { "Scan Now" }.to_string(),
                        2u8,
                    )
                }
            }
            ActiveTab::Duplicates => {
                let reclaim: u64 = self.dup_groups.iter().map(|g| g.reclaimable_bytes).sum();
                if self.busy {
                    (
                        if lang == Lang::ZhCn { "正在查找重复文件…" } else { "Scanning…" }.to_string(),
                        format!("{} 个扫描目录", self.dup_options.roots.len()),
                        "".to_string(),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else if !self.dup_groups.is_empty() {
                    (
                        format!(
                            "{} 组重复 · {}",
                            self.dup_groups.len(),
                            format_bytes(reclaim)
                        ),
                        format!("已选 {} 个副本", self.dup_selected.len()),
                        if lang == Lang::ZhCn { "支持回收站 / 永删" } else { "Recycle / Permanent" }.to_string(),
                        None,
                        if lang == Lang::ZhCn { "重新查找" } else { "Rescan" }.to_string(),
                        3u8,
                    )
                } else {
                    (
                        if lang == Lang::ZhCn { "查找重复文件" } else { "Find Duplicates" }.to_string(),
                        format!("{} 个目录待扫描", self.dup_options.roots.len()),
                        if lang == Lang::ZhCn { "同名 · 同大小 · 多序号" } else { "Name · Size · Copies" }.to_string(),
                        None,
                        if lang == Lang::ZhCn { "开始查找" } else { "Find Now" }.to_string(),
                        3u8,
                    )
                }
            }
            ActiveTab::AiCache => {
                let total: u64 = self.ai_items.iter().map(|i| i.size).sum();
                let sel_bytes: u64 = self
                    .ai_items
                    .iter()
                    .filter(|i| self.ai_selected.contains(&i.id))
                    .map(|i| i.size)
                    .sum();
                if self.busy {
                    (
                        if lang == Lang::ZhCn { "正在扫描 AI 与编译缓存…" } else { "Scanning…" }.to_string(),
                        format!("{} 个项目目录", self.ai_project_roots.len()),
                        "".to_string(),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else {
                    (
                        format!(
                            "{} {}",
                            if lang == Lang::ZhCn { "AI 与编译缓存" } else { "AI & Build" },
                            format_bytes(total)
                        ),
                        format!("检测到 {} 项", self.ai_items.len()),
                        format!("已选 {}", format_bytes(sel_bytes)),
                        None,
                        if lang == Lang::ZhCn { "重新扫描" } else { "Rescan" }.to_string(),
                        4u8,
                    )
                }
            }
            ActiveTab::Tweaks => {
                let total = self
                    .tweak_db
                    .rules
                    .iter()
                    .filter(|r| r.applies_to_current_os())
                    .count();
                let applied = self
                    .tweak_states
                    .values()
                    .filter(|&&s| s == TweakState::Applied)
                    .count();
                (
                    format!("{} / {} {}", applied, total, if lang == Lang::ZhCn { "项已优化" } else { "applied" }),
                    format!("已勾选 {} 项", self.tweak_selected.len()),
                    if lang == Lang::ZhCn { "注册表安全可还原" } else { "Reversible" }.to_string(),
                    None,
                    if lang == Lang::ZhCn { "检查状态" } else { "Check" }.to_string(),
                    5u8,
                )
            }
            ActiveTab::Registry => {
                let total = self.reg_issues.len();
                let selected = self.reg_selected.len();
                if self.busy {
                    (
                        if lang == Lang::ZhCn { "正在扫描注册表…" } else { "Scanning Registry…" }.to_string(),
                        if lang == Lang::ZhCn { "检查失效卸载、启动项与缓存" } else { "Checking orphaned keys" }.to_string(),
                        String::new(),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else if total > 0 && selected > 0 {
                    (
                        if lang == Lang::ZhCn {
                            format!("发现 {} 项注册表问题", total)
                        } else {
                            format!("{} registry issues", total)
                        },
                        if lang == Lang::ZhCn {
                            format!("已选 {} 项", selected)
                        } else {
                            format!("{} selected", selected)
                        },
                        if lang == Lang::ZhCn { "清理前自动备份" } else { "Auto-backup before clean" }.to_string(),
                        Some(VecIcon::Trash),
                        if lang == Lang::ZhCn { "清理所选" } else { "Clean Selected" }.to_string(),
                        7u8,
                    )
                } else {
                    (
                        if lang == Lang::ZhCn { "注册表清理" } else { "Registry Cleaner" }.to_string(),
                        if lang == Lang::ZhCn { "失效卸载 · 启动项 · MUI/兼容性" } else { "Uninstall · Startup · MUI/Compat" }.to_string(),
                        if total > 0 {
                            format!("共 {} 项", total)
                        } else {
                            String::new()
                        },
                        None,
                        if lang == Lang::ZhCn { "扫描注册表" } else { "Scan Registry" }.to_string(),
                        6u8,
                    )
                }
            }
            ActiveTab::Disk => {
                if self.busy {
                    let files = self.disk_progress_files.load(Ordering::Relaxed);
                    let bytes = self.disk_progress_bytes.load(Ordering::Relaxed);
                    (
                        if lang == Lang::ZhCn {
                            format!("正在分析 {}…", self.disk_target.display())
                        } else {
                            format!("Analyzing {}…", self.disk_target.display())
                        },
                        format!("已扫描 {} 个文件", files),
                        format_bytes(bytes),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else if let Some(tree) = &self.disk_tree {
                    let cur = tree.resolve_by_indices(&self.disk_nav_path);
                    (
                        format!("{} · {}", cur.name, format_bytes(cur.size)),
                        format!("{} 个文件夹", cur.dir_count),
                        format!("{} 个文件", cur.file_count),
                        None,
                        if lang == Lang::ZhCn { "重新分析" } else { "Rescan" }.to_string(),
                        8u8,
                    )
                } else {
                    (
                        if lang == Lang::ZhCn { "磁盘结构分析" } else { "Disk Analyzer" }.to_string(),
                        self.disk_target.display().to_string(),
                        if lang == Lang::ZhCn { "按大小排序 · 双击下钻" } else { "Sorted by size" }.to_string(),
                        None,
                        if lang == Lang::ZhCn { "开始分析" } else { "Analyze" }.to_string(),
                        8u8,
                    )
                }
            }
            ActiveTab::WindowsUpdate => {
                let total: u64 = self.update_items.iter().map(|i| i.size).sum();
                if self.busy {
                    (
                        if lang == Lang::ZhCn { "正在扫描更新缓存…" } else { "Scanning…" }.to_string(),
                        "SoftwareDistribution".to_string(),
                        String::new(),
                        Some(VecIcon::Ban),
                        if lang == Lang::ZhCn { "取消" } else { "Cancel" }.to_string(),
                        0u8,
                    )
                } else {
                    (
                        format!(
                            "{} {}",
                            if lang == Lang::ZhCn { "更新缓存" } else { "Update Caches" },
                            format_bytes(total)
                        ),
                        format!("检测到 {} 项", self.update_items.len()),
                        if lang == Lang::ZhCn {
                            "可安全清除 · 会自动重新下载"
                        } else {
                            "Safe to clear · re-downloaded"
                        }
                            .to_string(),
                        None,
                        if self.update_scanned_once {
                            if lang == Lang::ZhCn { "重新扫描" } else { "Rescan" }
                        } else {
                            if lang == Lang::ZhCn { "扫描更新缓存" } else { "Scan" }
                        }
                            .to_string(),
                        9u8,
                    )
                }
            }
            _ => return,
        };

        egui::Frame::none()
            .fill(pal.bg_surface)
            .inner_margin(Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            let dot_col = if self.busy { pal.accent } else { pal.green };
                            let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.2, dot_col);
                            ui.label(
                                egui::RichText::new(&headline)
                                    .size(18.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                        });
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&sub_left).size(12.5).color(pal.green).strong());
                            if !sub_right.is_empty() {
                                ui.label(egui::RichText::new("·").color(pal.text_muted));
                                ui.label(egui::RichText::new(&sub_right).size(12.5).color(pal.text_secondary));
                            }
                        });
                    });

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.busy {
                            if action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Ban, pal.red)),
                                &cta_label,
                                false,
                                true,
                                true,
                            )
                            .clicked()
                            {
                                self.cancel_current_task();
                            }
                        } else if primary_cta_button(ui, pal, cta_icon, &cta_label, true).clicked() {
                            match cta_action {
                                1 => self.start_clean(),
                                2 => self.start_scan(),
                                3 => self.start_scan_duplicates(),
                                4 => self.start_scan_ai_cache(),
                                5 => self.start_check_tweaks(false),
                                6 => self.start_scan_registry(),
                                7 => self.start_clean_registry(),
                                8 => self.start_analyze_disk(),
                                9 => self.start_scan_update_cache(),
                                _ => {}
                            }
                        }
                    });
                });
            });
        draw_hairline(ui, pal);
    }

    // --- 3. Bottom Joined Navigation Bar + Theme Toggle ----------------------

    fn render_bottom_bar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        egui::TopBottomPanel::bottom("bottom_nav")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .rounding(Rounding {
                        nw: 0.0,
                        ne: 0.0,
                        sw: 12.0,
                        se: 12.0,
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                let tabs = [
                    (ActiveTab::Cleaner, VecIcon::Shield, if lang == Lang::ZhCn { "缓存清理" } else { "Clean" }),
                    (ActiveTab::Duplicates, VecIcon::Layers, if lang == Lang::ZhCn { "重复文件" } else { "Dups" }),
                    (ActiveTab::AiCache, VecIcon::Spark, if lang == Lang::ZhCn { "AI工具缓存" } else { "AI Cache" }),
                    (ActiveTab::WindowsUpdate, VecIcon::Sliders, if lang == Lang::ZhCn { "更新缓存" } else { "Update" }),
                    (ActiveTab::Disk, VecIcon::Folder, if lang == Lang::ZhCn { "磁盘分析" } else { "Disk" }),
                    (ActiveTab::Registry, VecIcon::FileDoc, if lang == Lang::ZhCn { "注册表清理" } else { "Registry" }),
                    (ActiveTab::Tweaks, VecIcon::Wrench, if lang == Lang::ZhCn { "系统优化" } else { "Tweaks" }),
                ];

                let full_w = ui.available_width();
                let seg_w = (full_w / tabs.len() as f32).max(60.0);

                egui::Frame::none()
                    .fill(pal.bg_page)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(9.0))
                    .inner_margin(Margin::same(0.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (idx, &(t, icon, label)) in tabs.iter().enumerate() {
                                let active = self.tab == t;
                                let col = if active { pal.accent } else { pal.text_primary };
                                let galley = ui.painter().layout_no_wrap(
                                    label.to_string(),
                                    egui::FontId::proportional(12.6),
                                    col,
                                );
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(seg_w, 34.0), Sense::click());

                                let rounding = if idx == 0 {
                                    Rounding { nw: 8.0, sw: 8.0, ne: 0.0, se: 0.0 }
                                } else if idx + 1 == tabs.len() {
                                    Rounding { nw: 0.0, sw: 0.0, ne: 8.0, se: 8.0 }
                                } else {
                                    Rounding::ZERO
                                };

                                if active {
                                    ui.painter().rect_filled(rect, rounding, pal.accent_soft);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, rounding, pal.bg_subtle);
                                }

                                if idx > 0 {
                                    ui.painter().line_segment(
                                        [Pos2::new(rect.left(), rect.top() + 6.0), Pos2::new(rect.left(), rect.bottom() - 6.0)],
                                        Stroke::new(1.0_f32, pal.border),
                                    );
                                }

                                let content_w = 13.0 + 4.0 + galley.size().x;
                                let start_x = rect.center().x - content_w * 0.5;
                                let ic_rect = Rect::from_center_size(
                                    Pos2::new(start_x + 6.5, rect.center().y),
                                    Vec2::splat(12.5),
                                );
                                draw_vec_icon(ui.painter(), ic_rect, icon, col);
                                ui.painter().galley(
                                    Pos2::new(start_x + 17.0, rect.center().y - galley.size().y * 0.5),
                                    galley,
                                    col,
                                );

                                if resp.clicked() {
                                    if self.tab != t {
                                        self.toast = None;
                                        self.search_query.clear();
                                    }
                                    self.tab = t;
                                    self.last_main_tab = t;
                                    if t == ActiveTab::Tweaks && self.tweak_states.is_empty() && !self.busy {
                                        self.start_check_tweaks(false);
                                    }
                                    if t == ActiveTab::AiCache && !self.ai_scanned_once && !self.busy {
                                        self.start_scan_ai_cache();
                                    }
                                    if t == ActiveTab::Cleaner && self.recycle_info.is_none() {
                                        self.recycle_info = Some(scan_recycle_bin());
                                    }
                                }
                            }
                        });
                    });
            });
    }

    // --- Shared Search Bar ---------------------------------------------------

    fn render_search_bar(&mut self, ui: &mut egui::Ui, pal: Palette, placeholder: &str) {
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    draw_vec_icon(ui.painter(), ic_rect.shrink(2.0), VecIcon::Search, pal.text_muted);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(ui.available_width())
                            .margin(Vec2::new(10.0, 6.0))
                            .hint_text(placeholder),
                    );
                });
            });
    }

    // --- Tab 1: Cleaner Body (默认清理 | 选择清理 | 国产软件 | 系统/浏览器 | 扫描结果) ---

    fn render_cleaner_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        if self.recycle_info.is_none() {
            self.recycle_info = Some(scan_recycle_bin());
        }

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let opts = if lang == Lang::ZhCn {
                        [
                            (CleanerFilter::DefaultClean, "默认清理"),
                            (CleanerFilter::CustomSelect, "选择清理"),
                            (CleanerFilter::ChineseApps, "国产软件"),
                            (CleanerFilter::SystemBrowser, "系统/浏览器"),
                            (CleanerFilter::ScanResults, "扫描结果"),
                        ]
                    } else {
                        [
                            (CleanerFilter::DefaultClean, "Default"),
                            (CleanerFilter::CustomSelect, "Select"),
                            (CleanerFilter::ChineseApps, "CN Apps"),
                            (CleanerFilter::SystemBrowser, "System/Web"),
                            (CleanerFilter::ScanResults, "Results"),
                        ]
                    };
                    segmented_pills(ui, pal, &mut self.cleaner_filter, &opts);
                });
            });
        draw_hairline(ui, pal);

        if let Some(info) = self.recycle_info {
            egui::Frame::none()
                .fill(pal.bg_page)
                .inner_margin(Margin::symmetric(14.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if lang == Lang::ZhCn {
                                format!("回收站 · {} 项 · {}", info.count, format_bytes(info.size))
                            } else {
                                format!(
                                    "Recycle Bin · {} items · {}",
                                    info.count,
                                    format_bytes(info.size)
                                )
                            })
                            .size(12.5)
                            .color(if info.count > 0 {
                                pal.text_secondary
                            } else {
                                pal.text_muted
                            }),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Trash, pal.red)),
                                if lang == Lang::ZhCn { "清空回收站" } else { "Empty Bin" },
                                false,
                                true,
                                !self.busy && info.count > 0,
                            )
                            .clicked()
                            {
                                self.confirm_modal = Some(ConfirmAction::EmptyRecycleBin(info));
                            }
                        });
                    });
                });
            draw_hairline(ui, pal);
        }

        let query = self.search_query.to_lowercase();
        let filtered_indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let cat = resolve_category(e);
                let mode_ok = match self.cleaner_filter {
                    CleanerFilter::DefaultClean => e.warning.is_none(),
                    CleanerFilter::CustomSelect => true,
                    CleanerFilter::ChineseApps => cat.key == "国产常用软件",
                    CleanerFilter::SystemBrowser => matches!(
                        cat.key.as_str(),
                        "Windows"
                            | "Microsoft Edge"
                            | "Google Chrome"
                            | "Mozilla Firefox"
                            | "Internet"
                            | "Brave"
                            | "Opera"
                            | "Vivaldi"
                    ),
                    CleanerFilter::ScanResults => false,
                };
                if !mode_ok {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let cat_label = localize_category(&cat.key, lang).to_lowercase();
                e.name.to_lowercase().contains(&query) || cat_label.contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        let count_shown = if self.cleaner_filter == CleanerFilter::ScanResults {
            self.scan_results.len()
        } else {
            filtered_indices.len()
        };

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 7.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let heading = if self.cleaner_filter == CleanerFilter::ScanResults {
                        format!("{} ({})", if lang == Lang::ZhCn { "扫描结果" } else { "Results" }, count_shown)
                    } else {
                        format!("{} ({})", if lang == Lang::ZhCn { "清理项目" } else { "Entries" }, count_shown)
                    };
                    ui.label(egui::RichText::new(heading).size(13.5).strong());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.cleaner_filter != CleanerFilter::ScanResults {
                            let all_selected = !filtered_indices.is_empty()
                                && filtered_indices
                                    .iter()
                                    .all(|&i| self.selected_entries.contains(&self.entries[i].name));
                            let sel_label = if all_selected { s.select_none } else { s.select_all };
                            if action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Sort, pal.text_secondary)),
                                sel_label,
                                false,
                                false,
                                !self.busy,
                            )
                            .clicked()
                            {
                                if all_selected {
                                    for &i in &filtered_indices {
                                        self.selected_entries.remove(&self.entries[i].name);
                                    }
                                } else {
                                    for &i in &filtered_indices {
                                        self.selected_entries.insert(self.entries[i].name.clone());
                                    }
                                }
                            }
                        }

                        let has_results = !self.scan_results.is_empty();
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Trash, if has_results { pal.accent } else { pal.text_muted })),
                            if lang == Lang::ZhCn { "清理" } else { "Clean" },
                            has_results,
                            false,
                            !self.busy && has_results,
                        )
                        .clicked()
                        {
                            self.start_clean();
                        }

                        if action_pill_button(
                            ui,
                            pal,
                            None,
                            if lang == Lang::ZhCn { "扫描" } else { "Scan" },
                            false,
                            false,
                            !self.busy,
                        )
                        .clicked()
                        {
                            self.start_scan();
                        }
                    });
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.cleaner_filter == CleanerFilter::ScanResults {
                if self.scan_results.is_empty() {
                    render_empty_state(
                        ui,
                        pal,
                        if lang == Lang::ZhCn {
                            "暂无扫描结果，请点击上方“开始扫描”执行分析。"
                        } else {
                            "No scan results yet. Click Scan Now."
                        },
                    );
                    return;
                }

                for r in &self.scan_results {
                    if !query.is_empty() && !r.entry_name.to_lowercase().contains(&query) {
                        continue;
                    }
                    let expanded = self.expanded_scan_entry.as_deref() == Some(r.entry_name.as_str());
                    let resp = render_flat_row(
                        ui,
                        pal,
                        expanded,
                        false,
                        "HIT",
                        pal.accent,
                        &r.entry_name,
                        &format!("{} 文件", r.files.len()),
                        &format_bytes(r.total_bytes),
                        pal.green,
                    );
                    if resp.clicked() {
                        self.expanded_scan_entry = if expanded {
                            None
                        } else {
                            Some(r.entry_name.clone())
                        };
                    }
                    if expanded {
                        egui::Frame::none()
                            .fill(pal.bg_surface)
                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                            .rounding(Rounding::same(8.0))
                            .outer_margin(Margin::symmetric(10.0, 4.0))
                            .inner_margin(Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                let limit = self
                                    .scan_file_limits
                                    .get(&r.entry_name)
                                    .copied()
                                    .unwrap_or(60);
                                let checked_count = r
                                    .files
                                    .iter()
                                    .filter(|f| self.scan_selected_files.contains(&f.path))
                                    .count();
                                ui.label(
                                    egui::RichText::new(if lang == Lang::ZhCn {
                                        format!("本项已选 {} / 共 {} 个文件", checked_count, r.files.len())
                                    } else {
                                        format!("{} of {} files selected", checked_count, r.files.len())
                                    })
                                    .small()
                                    .color(pal.text_muted),
                                );
                                for f in r.files.iter().take(limit) {
                                    let mut checked = self.scan_selected_files.contains(&f.path);
                                    let row_w = ui.available_width();
                                    let (row_rect, _) =
                                        ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::hover());

                                    let right_w = 148.0_f32.min(row_w * 0.40);
                                    let left_rect = Rect::from_min_max(
                                        row_rect.left_top(),
                                        Pos2::new(
                                            (row_rect.right() - right_w - 8.0)
                                                .max(row_rect.left() + 80.0),
                                            row_rect.bottom(),
                                        ),
                                    );
                                    let right_rect = Rect::from_min_max(
                                        Pos2::new(row_rect.right() - right_w, row_rect.top()),
                                        row_rect.right_bottom(),
                                    );

                                    let mut left_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(left_rect)
                                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                    );
                                    let short_path = truncate_middle(&f.path, 42);
                                    if vector_checkbox_row(&mut left_ui, pal, &mut checked, &short_path) {
                                        if checked {
                                            self.scan_selected_files.insert(f.path.clone());
                                        } else {
                                            self.scan_selected_files.remove(&f.path);
                                        }
                                    }

                                    let mut right_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(right_rect)
                                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                    );
                                    if compact_pill_button(
                                        &mut right_ui,
                                        pal,
                                        if lang == Lang::ZhCn { "打开目录" } else { "Open Dir" },
                                        false,
                                    )
                                    .on_hover_text(&f.path)
                                    .clicked()
                                    {
                                        open_file_in_explorer(&f.path);
                                    }
                                    right_ui.add_space(6.0);
                                    right_ui.label(
                                        egui::RichText::new(format_bytes(f.size))
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                }
                                if r.files.len() > limit {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(if lang == Lang::ZhCn {
                                                format!("… 还有 {} 个未显示（已勾选）", r.files.len() - limit)
                                            } else {
                                                format!("… {} more not shown (selected)", r.files.len() - limit)
                                            })
                                            .small()
                                            .color(pal.text_muted),
                                        );
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            if lang == Lang::ZhCn { "加载更多" } else { "Load more" },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            *self
                                                .scan_file_limits
                                                .entry(r.entry_name.clone())
                                                .or_insert(60) += 200;
                                        }
                                    });
                                }
                            });
                    }
                }
            } else {
                if filtered_indices.is_empty() {
                    render_empty_state(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "当前分类下暂无匹配条目。" } else { "No matching entries." },
                    );
                    return;
                }
                let scan_sizes: HashMap<&str, u64> = self
                    .scan_results
                    .iter()
                    .map(|r| (r.entry_name.as_str(), r.total_bytes))
                    .collect();

                for idx in filtered_indices {
                    let entry = &self.entries[idx];
                    let selected = self.selected_entries.contains(&entry.name);
                    let cat = resolve_category(entry);
                    let (tag_code, tag_col) = if cat.key == "国产常用软件" {
                        ("CN", pal.green)
                    } else if cat.key == "Windows" {
                        ("WIN", pal.accent)
                    } else {
                        ("APP", pal.purple)
                    };
                    let right_metric = if let Some(&bytes) = scan_sizes.get(entry.name.as_str()) {
                        format_bytes(bytes)
                    } else if entry.warning.is_some() {
                        if lang == Lang::ZhCn { "慎选" } else { "Warn" }.into()
                    } else if selected {
                        if lang == Lang::ZhCn { "已选" } else { "On" }.into()
                    } else {
                        "—".into()
                    };
                    let right_col = if scan_sizes.contains_key(entry.name.as_str()) || selected {
                        pal.green
                    } else if entry.warning.is_some() {
                        pal.orange
                    } else {
                        pal.text_muted
                    };

                    let resp = render_flat_row(
                        ui,
                        pal,
                        selected,
                        true,
                        tag_code,
                        tag_col,
                        &entry.name,
                        &localize_category(&cat.key, lang),
                        &right_metric,
                        right_col,
                    );
                    if resp.clicked() {
                        if selected {
                            self.selected_entries.remove(&entry.name);
                        } else {
                            self.selected_entries.insert(entry.name.clone());
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button(s.view_source).clicked() {
                            self.source_modal = Some((entry.name.clone(), entry.raw_text.clone()));
                            ui.close_menu();
                        }
                    });
                }
            }
        });
    }

    // --- Tab 2: Duplicates Body ----------------------------------------------

    fn render_duplicates_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts = if lang == Lang::ZhCn {
                    [
                        (DupFilter::All, "全部"),
                        (DupFilter::SameContent, "同大小/内容"),
                        (DupFilter::SameName, "同名文件"),
                        (DupFilter::Numbered, "多序号副本"),
                    ]
                } else {
                    [
                        (DupFilter::All, "All"),
                        (DupFilter::SameContent, "Same Size"),
                        (DupFilter::SameName, "Same Name"),
                        (DupFilter::Numbered, "Numbered"),
                    ]
                };
                segmented_pills(ui, pal, &mut self.dup_filter, &opts);
            });
        draw_hairline(ui, pal);

        let selected_paths: Vec<PathBuf> = self.dup_selected.iter().cloned().collect();
        let selected_bytes: u64 = self
            .dup_groups
            .iter()
            .flat_map(|g| g.files.iter())
            .filter(|f| self.dup_selected.contains(&f.path))
            .map(|f| f.size)
            .sum();

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Folder, pal.accent)),
                        if lang == Lang::ZhCn { "+ 目录" } else { "+ Folder" },
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        self.pick_folder_sync(FolderPickTarget::Duplicates);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        None,
                        if lang == Lang::ZhCn { "开始查找" } else { "Scan" },
                        true,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_scan_duplicates();
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Sliders, pal.accent)),
                        if lang == Lang::ZhCn { "智能选" } else { "Auto" },
                        false,
                        false,
                        !self.dup_groups.is_empty(),
                    )
                    .clicked()
                    {
                        self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    }

                    let rec_label = if selected_paths.is_empty() {
                        if lang == Lang::ZhCn { "回收站" } else { "Recycle" }.to_string()
                    } else {
                        format!(
                            "{} ({})",
                            if lang == Lang::ZhCn { "回收站" } else { "Recycle" },
                            selected_paths.len()
                        )
                    };
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.accent)),
                        &rec_label,
                        !selected_paths.is_empty(),
                        false,
                        !self.busy && !selected_paths.is_empty(),
                    )
                    .clicked()
                    {
                        self.start_delete_duplicates(selected_paths.clone(), DeleteMode::RecycleBin);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.red)),
                        if lang == Lang::ZhCn { "永删" } else { "Delete" },
                        false,
                        true,
                        !self.busy && !selected_paths.is_empty(),
                    )
                    .clicked()
                    {
                        self.confirm_modal = Some(ConfirmAction::PermanentDeleteDuplicates(
                            selected_paths,
                            selected_bytes,
                        ));
                    }
                });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.dup_path_input)
                            .desired_width(input_w)
                            .hint_text(if lang == Lang::ZhCn {
                                "也可直接粘贴目录路径（如 D:\\Downloads）..."
                            } else {
                                "Or paste folder path directly..."
                            }),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "+ 添加" } else { "+ Add" },
                        false,
                    )
                    .clicked()
                        || enter
                    {
                        let raw = self.dup_path_input.trim().trim_matches('"');
                        if !raw.is_empty() {
                            let p = PathBuf::from(raw);
                            if p.is_dir() {
                                if !self.dup_options.roots.contains(&p) {
                                    self.dup_options.roots.push(p);
                                }
                                self.dup_path_input.clear();
                            } else {
                                self.toast = Some((
                                    if lang == Lang::ZhCn {
                                        format!("目录不存在：{}", raw)
                                    } else {
                                        format!("Folder not found: {}", raw)
                                    },
                                    ToastKind::Warning,
                                ));
                            }
                        }
                    }
                });

                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, dir) in [
                        (s.dup_preset_downloads, dirs::download_dir()),
                        (s.dup_preset_desktop, dirs::desktop_dir()),
                        (s.dup_preset_documents, dirs::document_dir()),
                    ] {
                        if let Some(d) = dir {
                            let active = self.dup_options.roots.contains(&d);
                            if compact_pill_button(ui, pal, label, active).clicked() {
                                if active {
                                    self.dup_options.roots.retain(|x| x != &d);
                                } else {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                    }
                    ui.add_space(4.0);
                    vector_checkbox_row(
                        ui,
                        pal,
                        &mut self.dup_options.verify_content_hash,
                        "SHA-256",
                    );
                });

                if !self.dup_options.roots.is_empty() {
                    ui.add_space(4.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.dup_options.roots.iter().enumerate() {
                            let lbl = format!("{}  ×", truncate_middle(&r.to_string_lossy(), 36));
                            if compact_pill_button(ui, pal, &lbl, true).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.dup_options.roots.remove(i);
                    }
                }
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let visible: Vec<&DuplicateGroup> = self
                .dup_groups
                .iter()
                .filter(|g| {
                    let mode_ok = match self.dup_filter {
                        DupFilter::All => true,
                        DupFilter::SameContent => {
                            matches!(g.reason, DuplicateReason::SameContent | DuplicateReason::SameSize)
                        }
                        DupFilter::SameName => g.reason == DuplicateReason::SameName,
                        DupFilter::Numbered => g.reason == DuplicateReason::NumberedCopy,
                    };
                    mode_ok
                        && (query.is_empty()
                            || g.label.to_lowercase().contains(&query)
                            || g.files
                                .iter()
                                .any(|f| f.path.to_string_lossy().to_lowercase().contains(&query)))
                })
                .collect();

            if visible.is_empty() {
                render_empty_state(ui, pal, s.dup_empty_hint);
                return;
            }

            for g in visible {
                let expanded = self.expanded_dup_group.as_deref() == Some(g.id.as_str());
                let (code, col) = match g.reason {
                    DuplicateReason::SameContent | DuplicateReason::SameSize => ("SHA", pal.red),
                    DuplicateReason::SameName => ("NAM", pal.accent),
                    DuplicateReason::NumberedCopy => ("NUM", pal.purple),
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    expanded,
                    false,
                    code,
                    col,
                    &g.label,
                    &format!("{} 份", g.files.len()),
                    &format_bytes(g.reclaimable_bytes),
                    pal.green,
                );
                if resp.clicked() {
                    self.expanded_dup_group = if expanded { None } else { Some(g.id.clone()) };
                }

                if expanded {
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .inner_margin(Margin {
                            left: 14.0,
                            right: 16.0,
                            top: 6.0,
                            bottom: 6.0,
                        })
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for item in &g.files {
                                let mut checked = self.dup_selected.contains(&item.path);
                                let row_w = ui.available_width();
                                let (row_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::hover());

                                let right_w = 148.0_f32.min(row_w * 0.40);
                                let left_rect = Rect::from_min_max(
                                    row_rect.left_top(),
                                    Pos2::new(
                                        (row_rect.right() - right_w - 8.0)
                                            .max(row_rect.left() + 100.0),
                                        row_rect.bottom(),
                                    ),
                                );
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(row_rect.right() - right_w, row_rect.top()),
                                    row_rect.right_bottom(),
                                );

                                let mut left_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(left_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let path_str = item.path.to_string_lossy().to_string();
                                let short = truncate_middle(&path_str, 52);
                                if vector_checkbox_row(&mut left_ui, pal, &mut checked, &short) {
                                    if checked {
                                        self.dup_selected.insert(item.path.clone());
                                    } else {
                                        self.dup_selected.remove(&item.path);
                                    }
                                }

                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                if compact_pill_button(
                                    &mut right_ui,
                                    pal,
                                    if lang == Lang::ZhCn { "打开目录" } else { "Open Dir" },
                                    false,
                                )
                                .on_hover_text(&path_str)
                                .clicked()
                                {
                                    open_file_in_explorer(&path_str);
                                }
                                right_ui.add_space(6.0);
                                right_ui.label(
                                    egui::RichText::new(format_bytes(item.size))
                                        .small()
                                        .color(pal.text_muted),
                                );
                            }
                        });
                    draw_hairline(ui, pal);
                }
            }
        });
    }

    // --- Windows Update Cache Body -------------------------------------------

    fn render_update_cache_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        None,
                        if lang == Lang::ZhCn { "扫描" } else { "Scan" },
                        true,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_scan_update_cache();
                    }

                    let picked: Vec<UpdateCacheItem> = self
                        .update_items
                        .iter()
                        .filter(|i| self.update_selected.contains(&i.id))
                        .cloned()
                        .collect();
                    let picked_bytes: u64 = picked.iter().map(|i| i.size).sum();

                    let rec_label = if picked.is_empty() {
                        if lang == Lang::ZhCn { "回收站" } else { "Recycle" }.to_string()
                    } else {
                        format!(
                            "{} ({})",
                            if lang == Lang::ZhCn { "回收站" } else { "Recycle" },
                            picked.len()
                        )
                    };
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.accent)),
                        &rec_label,
                        !picked.is_empty(),
                        false,
                        !self.busy && !picked.is_empty(),
                    )
                    .clicked()
                    {
                        self.start_clean_update_cache(picked.clone(), DeleteMode::RecycleBin);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.red)),
                        if lang == Lang::ZhCn { "永删" } else { "Delete" },
                        false,
                        true,
                        !self.busy && !picked.is_empty(),
                    )
                    .clicked()
                    {
                        self.confirm_modal = Some(ConfirmAction::PermanentDeleteUpdateCache(
                            picked,
                            picked_bytes,
                        ));
                    }
                });
            });
        draw_hairline(ui, pal);

        let total_bytes: u64 = self.update_items.iter().map(|i| i.size).sum();
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 6.0))
            .show(ui, |ui| {
                ui.label(
                    egui::RichText::new(if lang == Lang::ZhCn {
                        format!(
                            "检测到 {} 项 · 共 {}",
                            self.update_items.len(),
                            format_bytes(total_bytes)
                        )
                    } else {
                        format!("{} caches · {}", self.update_items.len(), format_bytes(total_bytes))
                    })
                    .size(12.5)
                    .color(pal.text_secondary),
                );
            });

        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.update_items.is_empty() {
                let hint = if lang == Lang::ZhCn {
                    "点击“扫描”检测 Windows 更新下载缓存与传递优化缓存"
                } else {
                    "Click 'Scan' to detect Windows Update download & Delivery Optimization caches"
                };
                render_empty_state(ui, pal, &hint);
                return;
            }

            for item in &self.update_items {
                let checked = self.update_selected.contains(&item.id);
                let name = if lang == Lang::ZhCn {
                    item.name_zh.clone()
                } else {
                    item.name_en.clone()
                };
                let path_str = item.path.to_string_lossy().to_string();
                let short = truncate_middle(&path_str, 46);

                egui::Frame::none()
                    .fill(if checked { pal.accent_soft } else { pal.bg_surface })
                    .stroke(Stroke::new(
                        1.0_f32,
                        if checked { pal.accent } else { pal.border },
                    ))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(10.0, 7.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let mut checked_mut = checked;
                            if vector_checkbox_row(
                                ui,
                                pal,
                                &mut checked_mut,
                                &format!("{} · {}", name, short),
                            ) {
                                if checked_mut {
                                    self.update_selected.insert(item.id.clone());
                                } else {
                                    self.update_selected.remove(&item.id.clone());
                                }
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if compact_pill_button(
                                    ui,
                                    pal,
                                    if lang == Lang::ZhCn { "打开目录" } else { "Open Dir" },
                                    false,
                                )
                                .clicked()
                                {
                                    open_file_in_explorer(&path_str);
                                }
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(format_bytes(item.size))
                                        .small()
                                        .color(pal.text_muted),
                                );
                            });
                        });
                    });
                ui.add_space(4.0);
            }
        });
    }

    // --- Tab 3: AI & Build Cache Body ----------------------------------------

    fn render_ai_cache_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts = if lang == Lang::ZhCn {
                    [
                        (AiFilter::All, "全部"),
                        (AiFilter::Tools, "AI工具"),
                        (AiFilter::ModelsGpu, "模型/GPU"),
                        (AiFilter::BuildTemp, "编译/临时"),
                    ]
                } else {
                    [
                        (AiFilter::All, "All"),
                        (AiFilter::Tools, "AI Apps"),
                        (AiFilter::ModelsGpu, "Models/GPU"),
                        (AiFilter::BuildTemp, "Build/Temp"),
                    ]
                };
                segmented_pills(ui, pal, &mut self.ai_filter, &opts);
            });
        draw_hairline(ui, pal);

        let picked_items: Vec<AiCacheItem> = self
            .ai_items
            .iter()
            .filter(|i| self.ai_selected.contains(&i.id))
            .cloned()
            .collect();
        let picked_bytes: u64 = picked_items.iter().map(|i| i.size).sum();

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Folder, pal.accent)),
                        if lang == Lang::ZhCn { "+ 项目目录" } else { "+ Project" },
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        self.pick_folder_sync(FolderPickTarget::AiProject);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        None,
                        if lang == Lang::ZhCn { "扫描" } else { "Scan" },
                        true,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_scan_ai_cache();
                    }

                    let rec_label = if picked_items.is_empty() {
                        if lang == Lang::ZhCn { "回收站" } else { "Recycle" }.to_string()
                    } else {
                        format!(
                            "{} ({})",
                            if lang == Lang::ZhCn { "回收站" } else { "Recycle" },
                            picked_items.len()
                        )
                    };
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.accent)),
                        &rec_label,
                        !picked_items.is_empty(),
                        false,
                        !self.busy && !picked_items.is_empty(),
                    )
                    .clicked()
                    {
                        self.start_clean_ai_cache(picked_items.clone(), DeleteMode::RecycleBin);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.red)),
                        if lang == Lang::ZhCn { "永删" } else { "Delete" },
                        false,
                        true,
                        !self.busy && !picked_items.is_empty(),
                    )
                    .clicked()
                    {
                        self.confirm_modal = Some(ConfirmAction::PermanentDeleteAiCache(
                            picked_items,
                            picked_bytes,
                        ));
                    }
                });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.ai_path_input)
                            .desired_width(input_w)
                            .hint_text(if lang == Lang::ZhCn {
                                "也可直接粘贴项目目录路径（如 D:\\Projects）..."
                            } else {
                                "Or paste project directory path..."
                            }),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "+ 添加" } else { "+ Add" },
                        false,
                    )
                    .clicked()
                        || enter
                    {
                        let raw = self.ai_path_input.trim().trim_matches('"');
                        if !raw.is_empty() {
                            let p = PathBuf::from(raw);
                            if p.is_dir() {
                                if !self.ai_project_roots.contains(&p) {
                                    self.ai_project_roots.push(p);
                                    if !self.busy {
                                        self.start_scan_ai_cache();
                                    }
                                }
                                self.ai_path_input.clear();
                            } else {
                                self.toast = Some((
                                    if lang == Lang::ZhCn {
                                        format!("目录不存在：{}", raw)
                                    } else {
                                        format!("Folder not found: {}", raw)
                                    },
                                    ToastKind::Warning,
                                ));
                            }
                        }
                    }
                });

                if !self.ai_project_roots.is_empty() {
                    ui.add_space(5.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.ai_project_roots.iter().enumerate() {
                            let lbl = format!("{}  ×", truncate_middle(&r.to_string_lossy(), 36));
                            if compact_pill_button(ui, pal, &lbl, true).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.ai_project_roots.remove(i);
                    }
                }
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            let visible: Vec<&AiCacheItem> = self
                .ai_items
                .iter()
                .filter(|i| {
                    let kind_ok = match self.ai_filter {
                        AiFilter::All => true,
                        AiFilter::Tools => i.kind == AiCacheKind::AiTools,
                        AiFilter::ModelsGpu => i.kind == AiCacheKind::AiModelsAndGpu,
                        AiFilter::BuildTemp => matches!(
                            i.kind,
                            AiCacheKind::PackageManagers
                                | AiCacheKind::BuildArtifacts
                                | AiCacheKind::AiTempFiles
                        ),
                    };
                    kind_ok
                        && (query.is_empty()
                            || i.display_name(lang).to_lowercase().contains(&query)
                            || i.display_desc(lang).to_lowercase().contains(&query))
                })
                .collect();

            if visible.is_empty() {
                if !self.ai_items.is_empty() && self.ai_filter != AiFilter::All {
                    let hint = if lang == Lang::ZhCn {
                        format!(
                            "当前分类下暂无命中项（共检测到 {} 项缓存，可切换至“全部”查看）",
                            self.ai_items.len()
                        )
                    } else {
                        format!(
                            "No items in this category ({} total found — switch to 'All' to view)",
                            self.ai_items.len()
                        )
                    };
                    render_empty_state(ui, pal, &hint);
                } else {
                    render_empty_state(ui, pal, s.ai_empty_hint);
                }
                return;
            }

            // Group items by display name so multiple subdirectories of the same tool
            // collapse into one expandable row with full-width path details.
            let mut grouped: Vec<(String, AiCacheKind, Vec<AiCacheItem>)> = Vec::new();
            for item in visible {
                let name = item.display_name(lang).to_string();
                if let Some(slot) = grouped
                    .iter_mut()
                    .find(|(n, k, _)| *n == name && *k == item.kind)
                {
                    slot.2.push(item.clone());
                } else {
                    grouped.push((name, item.kind, vec![item.clone()]));
                }
            }
            grouped.sort_by(|a, b| {
                let sa: u64 = a.2.iter().map(|i| i.size).sum();
                let sb: u64 = b.2.iter().map(|i| i.size).sum();
                sb.cmp(&sa)
            });

            for (group_name, kind, items) in grouped {
                let group_key = format!("{:?}:{}", kind, group_name);
                let expanded = self.expanded_ai_group.as_deref() == Some(group_key.as_str());
                let group_bytes: u64 = items.iter().map(|i| i.size).sum();
                let sel_count = items
                    .iter()
                    .filter(|i| self.ai_selected.contains(&i.id))
                    .count();
                let (code, col) = match kind {
                    AiCacheKind::AiTools => ("AI", pal.purple),
                    AiCacheKind::AiModelsAndGpu => ("GPU", pal.accent),
                    AiCacheKind::PackageManagers => ("PKG", pal.green),
                    AiCacheKind::BuildArtifacts => ("BLD", pal.orange),
                    AiCacheKind::AiTempFiles => ("TMP", pal.red),
                };
                let count_tag = if lang == Lang::ZhCn {
                    format!("{} 项", items.len())
                } else {
                    format!("{} items", items.len())
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    expanded,
                    false,
                    code,
                    col,
                    &group_name,
                    &count_tag,
                    &format_bytes(group_bytes),
                    if sel_count > 0 { pal.green } else { pal.text_secondary },
                );
                if resp.clicked() {
                    self.expanded_ai_group = if expanded { None } else { Some(group_key) };
                }

                if expanded {
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .inner_margin(Margin {
                            left: 14.0,
                            right: 16.0,
                            top: 6.0,
                            bottom: 6.0,
                        })
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for item in &items {
                                let mut checked = self.ai_selected.contains(&item.id);
                                let row_w = ui.available_width();
                                let (row_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::hover());

                                let right_w = 148.0_f32.min(row_w * 0.40);
                                let left_rect = Rect::from_min_max(
                                    row_rect.left_top(),
                                    Pos2::new(
                                        (row_rect.right() - right_w - 8.0)
                                            .max(row_rect.left() + 100.0),
                                        row_rect.bottom(),
                                    ),
                                );
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(row_rect.right() - right_w, row_rect.top()),
                                    row_rect.right_bottom(),
                                );

                                let mut left_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(left_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let path_str = item.path.to_string_lossy().to_string();
                                let short = truncate_middle(&path_str, 46);
                                if vector_checkbox_row(&mut left_ui, pal, &mut checked, &short) {
                                    if checked {
                                        self.ai_selected.insert(item.id.clone());
                                    } else {
                                        self.ai_selected.remove(&item.id);
                                    }
                                }

                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                if compact_pill_button(
                                    &mut right_ui,
                                    pal,
                                    if lang == Lang::ZhCn { "打开目录" } else { "Open Dir" },
                                    false,
                                )
                                .on_hover_text(item.display_desc(lang))
                                .clicked()
                                {
                                    open_file_in_explorer(&path_str);
                                }
                                right_ui.add_space(6.0);
                                right_ui.label(
                                    egui::RichText::new(format_bytes(item.size))
                                        .small()
                                        .color(pal.text_muted),
                                );
                            }
                        });
                    draw_hairline(ui, pal);
                }
            }
        });
    }

    // --- Tab 4: Tweaks Body --------------------------------------------------

    fn render_tweaks_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts = if lang == Lang::ZhCn {
                    [
                        (TweakFilter::All, "全部"),
                        (TweakFilter::Open, "未应用"),
                        (TweakFilter::Applied, "已应用"),
                    ]
                } else {
                    [
                        (TweakFilter::All, "All"),
                        (TweakFilter::Open, "Open"),
                        (TweakFilter::Applied, "Applied"),
                    ]
                };
                segmented_pills(ui, pal, &mut self.tweak_filter, &opts);
            });
        draw_hairline(ui, pal);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Check, pal.accent)),
                        if lang == Lang::ZhCn { "应用所选" } else { "Apply" },
                        !self.tweak_selected.is_empty(),
                        false,
                        !self.busy && !self.tweak_selected.is_empty(),
                    )
                    .clicked()
                    {
                        self.start_tweak_action(true);
                    }
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Sort, pal.text_secondary)),
                        if lang == Lang::ZhCn { "还原所选" } else { "Reset" },
                        false,
                        false,
                        !self.busy && !self.tweak_selected.is_empty(),
                    )
                    .clicked()
                    {
                        self.start_tweak_action(false);
                    }
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Wrench, pal.text_secondary)),
                        if lang == Lang::ZhCn { "重启桌面" } else { "Explorer" },
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        let _ = TweakDatabase::restart_explorer();
                    }
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        egui::ScrollArea::vertical().show(ui, |ui| {
            for rule in &self.tweak_db.rules {
                if !rule.applies_to_current_os() {
                    continue;
                }
                let state = self
                    .tweak_states
                    .get(&rule.id)
                    .copied()
                    .unwrap_or(TweakState::Open);
                let ok_filter = match self.tweak_filter {
                    TweakFilter::All => true,
                    TweakFilter::Open => state == TweakState::Open,
                    TweakFilter::Applied => state == TweakState::Applied,
                };
                if !ok_filter {
                    continue;
                }
                let name = self.tweak_db.display_name(rule, lang);
                let detail = self.tweak_db.display_detail(rule, lang);
                if !query.is_empty()
                    && !name.to_lowercase().contains(&query)
                    && !detail.to_lowercase().contains(&query)
                {
                    continue;
                }

                let selected = self.tweak_selected.contains(&rule.id);
                let (code, col) = match rule.category.as_str() {
                    "Ads" => ("AD", pal.orange),
                    "AI" => ("AI", pal.purple),
                    "Privacy" => ("PRV", pal.green),
                    "Gaming" => ("GAM", pal.red),
                    _ => ("SYS", pal.accent),
                };
                let (right_txt, right_col) = match state {
                    TweakState::Applied => (s.tweaks_applied, pal.green),
                    TweakState::Open => (s.tweaks_open, pal.text_muted),
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    selected,
                    true,
                    code,
                    col,
                    name,
                    localize_tweak_category(&rule.category, lang),
                    right_txt,
                    right_col,
                );
                if resp.on_hover_text(detail).clicked() {
                    if selected {
                        self.tweak_selected.remove(&rule.id);
                    } else {
                        // Group mutual exclusion: only one rule per group stays selected.
                        if let Some(g) = rule.group.as_deref() {
                            let same_group: Vec<String> = self
                                .tweak_db
                                .rules
                                .iter()
                                .filter(|r| r.group.as_deref() == Some(g) && r.id != rule.id)
                                .map(|r| r.id.clone())
                                .collect();
                            for id in same_group {
                                self.tweak_selected.remove(&id);
                            }
                        }
                        self.tweak_selected.insert(rule.id.clone());
                    }
                }
            }
        });
    }

    // --- Disk Space Analyzer View --------------------------------------------

    fn render_disk_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        // Row 1: Filter segmented pills (consistent with all other tabs)
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let filter_opts = if lang == Lang::ZhCn {
                        [(false, "全部"), (true, "仅文件夹")]
                    } else {
                        [(false, "All"), (true, "Folders")]
                    };
                    segmented_pills(ui, pal, &mut self.disk_only_dirs, &filter_opts);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.disk_nav_path.is_empty()
                            && action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Back, pal.text_primary)),
                                if lang == Lang::ZhCn { "返回上级" } else { "Up" },
                                false,
                                false,
                                true,
                            )
                            .clicked()
                        {
                            self.disk_nav_path.pop();
                        }
                    });
                });
            });
        draw_hairline(ui, pal);

        // Row 2: Vertically aligned Drive selector + Custom folder button
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 7.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let drives = self.disk_drives.clone();
                    for drv in drives {
                        let active = self.disk_target == drv;
                        let lbl = drv.to_string_lossy().to_string();
                        if action_pill_button(ui, pal, None, &lbl, active, false, !self.busy).clicked() {
                            self.disk_target = drv;
                            self.start_analyze_disk();
                        }
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Folder, pal.accent)),
                        if lang == Lang::ZhCn { "+ 目录" } else { "+ Folder" },
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        self.pick_folder_sync(FolderPickTarget::DiskAnalyze);
                    }
                });
            });
        draw_hairline(ui, pal);

        // Breadcrumb trail
        if let Some(tree) = self.disk_tree.clone() {
            let mut crumbs: Vec<(String, usize)> = vec![(tree.name.clone(), 0)];
            let mut cur_walk = &tree;
            for (depth, &idx) in self.disk_nav_path.iter().enumerate() {
                if let Some(next) = cur_walk.children.get(idx) {
                    crumbs.push((next.name.clone(), depth + 1));
                    cur_walk = next;
                } else {
                    break;
                }
            }
            let cur_has_subdirs = cur_walk.has_subdirs();

            egui::Frame::none()
                .fill(pal.bg_surface)
                .inner_margin(Margin::symmetric(14.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        for (i, (label, target_len)) in crumbs.iter().enumerate() {
                            if i > 0 {
                                ui.label(egui::RichText::new("›").color(pal.text_muted));
                            }
                            let is_last = i + 1 == crumbs.len();
                            if compact_pill_button(ui, pal, label, is_last).clicked() && !is_last {
                                self.disk_nav_path.truncate(*target_len);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let hint = if cur_has_subdirs {
                                if lang == Lang::ZhCn { "双击文件夹进入下级" } else { "Double-click folder" }
                            } else if lang == Lang::ZhCn {
                                "当前目录无子文件夹"
                            } else {
                                "No subfolders"
                            };
                            ui.label(egui::RichText::new(hint).small().color(pal.text_muted));
                        });
                    });
                });
            draw_hairline(ui, pal);
        }

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        let mut drill_into: Option<usize> = None;

        egui::ScrollArea::vertical()
            .id_salt("disk_analyzer_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let Some(tree) = &self.disk_tree else {
                    let msg = if self.busy {
                        if lang == Lang::ZhCn {
                            "正在高速并行分析磁盘目录占用情况，请稍候…"
                        } else {
                            "Analyzing disk space usage in parallel…"
                        }
                    } else if lang == Lang::ZhCn {
                        "选择上方盘符（如 C:\\）或自定义目录后点击“开始分析”，将按空间占比从大到小排序，双击任意文件夹可逐级深入分析。"
                    } else {
                        "Select a drive or folder and click Analyze. Double-click any folder to drill down by size."
                    };
                    render_empty_state(ui, pal, msg);
                    return;
                };

                let cur = tree.resolve_by_indices(&self.disk_nav_path);
                let parent_size = cur.size.max(1);

                let visible: Vec<(usize, &DiskNode)> = cur
                    .children
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| {
                        let dir_ok = !self.disk_only_dirs || c.is_dir;
                        let q_ok = query.is_empty()
                            || c.name.to_lowercase().contains(&query)
                            || c.path.to_string_lossy().to_lowercase().contains(&query);
                        dir_ok && q_ok
                    })
                    .collect();

                if visible.is_empty() {
                    render_empty_state(
                        ui,
                        pal,
                        if lang == Lang::ZhCn {
                            "该目录下没有可显示的子项。"
                        } else {
                            "No items in this directory."
                        },
                    );
                    return;
                }

                for (orig_idx, child) in visible {
                    let ratio = (child.size as f64 / parent_size as f64).clamp(0.0, 1.0) as f32;
                    let pct_text = format!("{:.1}%", ratio * 100.0);
                    let row_w = ui.available_width();
                    let row_h = 44.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());

                    let bg = if resp.hovered() {
                        pal.bg_row_hover
                    } else {
                        pal.bg_page
                    };
                    ui.painter().rect_filled(rect, Rounding::ZERO, bg);

                    // Visual percentage bar along bottom edge / subtle fill
                    if ratio > 0.002 {
                        let bar_w = (rect.width() * ratio).max(3.0);
                        let fill_col = if child.is_dir {
                            Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 20)
                        } else {
                            Color32::from_rgba_unmultiplied(pal.orange.r(), pal.orange.g(), pal.orange.b(), 18)
                        };
                        ui.painter().rect_filled(
                            Rect::from_min_size(rect.left_top(), Vec2::new(bar_w, row_h)),
                            Rounding::ZERO,
                            fill_col,
                        );
                        let accent_line = if child.is_dir { pal.accent } else { pal.orange };
                        ui.painter().rect_filled(
                            Rect::from_min_size(
                                Pos2::new(rect.left(), rect.bottom() - 2.5),
                                Vec2::new(bar_w, 2.5),
                            ),
                            Rounding::ZERO,
                            accent_line,
                        );
                    }

                    ui.painter().line_segment(
                        [Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom())],
                        Stroke::new(1.0_f32, pal.border_light),
                    );

                    let inner = Rect::from_min_max(
                        Pos2::new(rect.left() + 14.0, rect.top()),
                        Pos2::new((rect.right() - 16.0).max(rect.left() + 80.0), rect.bottom()),
                    );
                    let right_w = 216.0_f32.min(inner.width() * 0.48);
                    let left_rect = Rect::from_min_max(
                        inner.left_top(),
                        Pos2::new(
                            (inner.right() - right_w - 8.0).max(inner.left() + 80.0),
                            inner.bottom(),
                        ),
                    );
                    let right_rect = Rect::from_min_max(
                        Pos2::new(inner.right() - right_w, inner.top()),
                        inner.right_bottom(),
                    );

                    let mut left_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(left_rect)
                            .layout(egui::Layout::left_to_right(egui::Align::Center)),
                    );
                    left_ui.spacing_mut().item_spacing.x = 8.0;
                    if child.is_dir {
                        draw_square_tag(&mut left_ui, "DIR", pal.accent);
                    } else {
                        draw_square_tag(&mut left_ui, "FILE", pal.text_muted);
                    }
                    left_ui.add(
                        egui::Label::new(
                            egui::RichText::new(&child.name)
                                .size(13.2)
                                .strong()
                                .color(pal.text_primary),
                        )
                        .truncate(),
                    );
                    if child.is_dir && child.has_subdirs() {
                        left_ui.label(
                            egui::RichText::new("›")
                                .size(14.0)
                                .color(pal.text_muted),
                        );
                    }

                    let mut right_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(right_rect)
                            .layout(egui::Layout::right_to_left(egui::Align::Center)),
                    );
                    let path_str = child.path.to_string_lossy().to_string();
                    if compact_pill_button(
                        &mut right_ui,
                        pal,
                        if lang == Lang::ZhCn { "打开目录" } else { "Open" },
                        false,
                    )
                    .on_hover_text(&path_str)
                    .clicked()
                    {
                        if child.is_dir {
                            open_folder_in_explorer(&child.path);
                        } else {
                            open_file_in_explorer(&path_str);
                        }
                    }
                    right_ui.add_space(6.0);
                    right_ui.label(
                        egui::RichText::new(format_bytes(child.size))
                            .size(12.5)
                            .strong()
                            .color(pal.green),
                    );
                    right_ui.add_space(6.0);
                    draw_subtle_tag(&mut right_ui, pal, &pct_text);

                    if resp.double_clicked() && child.is_dir && !child.children.is_empty() {
                        drill_into = Some(orig_idx);
                    }
                }
            });

        if let Some(idx) = drill_into {
            self.disk_nav_path.push(idx);
            self.search_query.clear();
        }
    }

    // --- Registry Cleaner View -----------------------------------------------

    fn render_registry_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts: &[(RegFilter, &str)] = if lang == Lang::ZhCn {
                    &[
                        (RegFilter::All, "全部"),
                        (RegFilter::Orphaned, "失效残留"),
                        (RegFilter::StartupUninstall, "启动与卸载"),
                        (RegFilter::History, "历史记录"),
                    ]
                } else {
                    &[
                        (RegFilter::All, "All"),
                        (RegFilter::Orphaned, "Orphaned"),
                        (RegFilter::StartupUninstall, "Startup/Uninst"),
                        (RegFilter::History, "History"),
                    ]
                };
                segmented_pills(ui, pal, &mut self.reg_filter, opts);
            });
        draw_hairline(ui, pal);

        let q = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|item| {
                let f_ok = match self.reg_filter {
                    RegFilter::All => true,
                    RegFilter::Orphaned => matches!(
                        item.kind,
                        RegIssueKind::InvalidMuiCache
                            | RegIssueKind::InvalidCompat
                            | RegIssueKind::InvalidAppPaths
                            | RegIssueKind::InvalidSharedDll
                            | RegIssueKind::InvalidFirewallRule
                    ),
                    RegFilter::StartupUninstall => matches!(
                        item.kind,
                        RegIssueKind::InvalidStartup | RegIssueKind::InvalidUninstall
                    ),
                    RegFilter::History => matches!(item.kind, RegIssueKind::HistoryMru),
                };
                let q_ok = q.is_empty()
                    || item.display_name.to_ascii_lowercase().contains(&q)
                    || item.full_reg_path().to_ascii_lowercase().contains(&q)
                    || item.target_path.to_ascii_lowercase().contains(&q)
                    || item.reason(lang).to_ascii_lowercase().contains(&q);
                f_ok && q_ok
            })
            .cloned()
            .collect();

        // Action toolbar
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if lang == Lang::ZhCn {
                            format!("扫描项 ({})", filtered.len())
                        } else {
                            format!("Items ({})", filtered.len())
                        })
                        .size(13.5)
                        .strong()
                        .color(pal.text_primary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let all_selected = !filtered.is_empty()
                            && filtered.iter().all(|i| self.reg_selected.contains(&i.id));
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Sort, pal.text_primary)),
                            if all_selected {
                                if lang == Lang::ZhCn { "取消全选" } else { "Clear" }
                            } else if lang == Lang::ZhCn {
                                "全选"
                            } else {
                                "Select All"
                            },
                            false,
                            false,
                            !filtered.is_empty() && !self.busy,
                        )
                        .clicked()
                        {
                            if all_selected {
                                for i in &filtered {
                                    self.reg_selected.remove(&i.id);
                                }
                            } else {
                                for i in &filtered {
                                    self.reg_selected.insert(i.id.clone());
                                }
                            }
                        }

                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Trash, pal.accent)),
                            if lang == Lang::ZhCn { "清理" } else { "Clean" },
                            true,
                            false,
                            !self.reg_selected.is_empty() && !self.busy,
                        )
                        .clicked()
                        {
                            let picked: Vec<RegIssue> = self
                                .reg_issues
                                .iter()
                                .filter(|i| self.reg_selected.contains(&i.id))
                                .cloned()
                                .collect();
                            if picked.is_empty() {
                                let msg = if lang == Lang::ZhCn {
                                    "请先勾选需要清理的注册表项".to_string()
                                } else {
                                    "Please select registry items to clean".to_string()
                                };
                                self.toast = Some((msg, ToastKind::Warning));
                            } else {
                                self.confirm_modal = Some(ConfirmAction::CleanRegistry(picked));
                            }
                        }

                        if action_pill_button(
                            ui,
                            pal,
                            None,
                            if lang == Lang::ZhCn { "扫描" } else { "Scan" },
                            false,
                            false,
                            !self.busy,
                        )
                        .clicked()
                        {
                            self.start_scan_registry();
                        }
                    });
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(
            ui,
            pal,
            if lang == Lang::ZhCn {
                "搜索注册表路径、名称或原因..."
            } else {
                "Search registry path, name, or reason..."
            },
        );

        egui::ScrollArea::vertical()
            .id_salt("registry_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    let msg = if self.busy {
                        if lang == Lang::ZhCn {
                            "正在扫描 Windows 注册表失效项…"
                        } else {
                            "Scanning Windows Registry…"
                        }
                    } else if self.reg_scanned_once {
                        if lang == Lang::ZhCn {
                            "当前分类下没有失效的注册表项。"
                        } else {
                            "No registry issues in this category."
                        }
                    } else if lang == Lang::ZhCn {
                        "点击“扫描注册表”检查失效卸载残留、失效启动项、MUI 缓存、兼容性记录与共享 DLL；清理前将自动保存备份记录。"
                    } else {
                        "Click 'Scan Registry' to detect orphaned uninstallers, broken startup items, MUI/Compat caches, and invalid SharedDLLs."
                    };
                    egui::Frame::none()
                        .inner_margin(Margin::symmetric(28.0, 48.0))
                        .show(ui, |ui| {
                            ui.vertical_centered(|ui| {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(msg).color(pal.text_muted),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    return;
                }

                ui.add_space(4.0);
                for item in &filtered {
                    let is_sel = self.reg_selected.contains(&item.id);
                    let tag_col = match item.kind {
                        RegIssueKind::InvalidUninstall => pal.red,
                        RegIssueKind::InvalidStartup => pal.orange,
                        RegIssueKind::InvalidAppPaths => pal.purple,
                        RegIssueKind::InvalidMuiCache => pal.accent,
                        RegIssueKind::InvalidCompat => Color32::from_rgb(13, 148, 136),
                        RegIssueKind::InvalidSharedDll => Color32::from_rgb(217, 119, 6),
                        RegIssueKind::InvalidFirewallRule => Color32::from_rgb(37, 99, 235),
                        RegIssueKind::HistoryMru => pal.text_muted,
                    };

                    egui::Frame::none()
                        .fill(if is_sel { pal.accent_soft } else { pal.bg_surface })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_sel { pal.accent } else { pal.border },
                        ))
                        .rounding(Rounding::same(10.0))
                        .outer_margin(Margin::symmetric(12.0, 4.0))
                        .inner_margin(Margin::symmetric(12.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 4.0).max(200.0));
                            let row_w = ui.available_width();
                            let (hdr_rect, _) =
                                ui.allocate_exact_size(Vec2::new(row_w, 24.0), Sense::hover());
                            let right_w = 152.0_f32.min(row_w * 0.42);
                            let left_rect = Rect::from_min_max(
                                hdr_rect.left_top(),
                                Pos2::new(
                                    (hdr_rect.right() - right_w - 6.0)
                                        .max(hdr_rect.left() + 100.0),
                                    hdr_rect.bottom(),
                                ),
                            );
                            let right_rect = Rect::from_min_max(
                                Pos2::new(hdr_rect.right() - right_w, hdr_rect.top()),
                                hdr_rect.right_bottom(),
                            );

                            let mut left_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(left_rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            let cb_resp = left_ui
                                .scope(|ui| {
                                    draw_vector_checkbox(ui, pal, is_sel);
                                })
                                .response
                                .interact(Sense::click());
                            draw_square_tag(&mut left_ui, item.kind.badge(), tag_col);
                            let title_resp = left_ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&item.display_name)
                                        .size(13.0)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate()
                                .sense(Sense::click()),
                            );
                            if cb_resp.clicked() || title_resp.clicked() {
                                if is_sel {
                                    self.reg_selected.remove(&item.id);
                                } else {
                                    self.reg_selected.insert(item.id.clone());
                                }
                            }

                            let mut right_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(right_rect)
                                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            );
                            draw_subtle_tag(&mut right_ui, pal, &item.hive);
                            draw_subtle_tag(&mut right_ui, pal, item.kind.label(lang));
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(item.reason(lang))
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                )
                                .wrap(),
                            );
                            let full_p = item.full_reg_path();
                            ui.label(
                                egui::RichText::new(truncate_middle(&full_p, 74))
                                    .size(10.8)
                                    .color(pal.text_muted),
                            )
                            .on_hover_text(format!("{}\n-> {}", full_p, item.target_path));
                        });
                }
                ui.add_space(10.0);
            });
    }

    // --- Unified Custom Rules View -------------------------------------------

    fn render_custom_view(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_page)
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Back, pal.text_secondary)),
                            if lang == Lang::ZhCn { "返回" } else { "Back" },
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            self.tab = self.last_main_tab;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_cta_button(
                                ui,
                                pal,
                                Some(VecIcon::Check),
                                s.custom_save,
                                !self.custom_name.trim().is_empty(),
                            )
                            .clicked()
                            {
                                let dir = custom_rules_dir();
                                if ensure_dir(&dir).is_ok() {
                                    let safe = self
                                        .custom_name
                                        .trim()
                                        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                                    let file = dir.join(format!("{}.ini", safe));
                                    if std::fs::write(&file, &self.custom_content).is_ok() {
                                        self.custom_files = list_custom_files();
                                        self.start_load_entries();
                                        self.toast = Some((
                                            if lang == Lang::ZhCn { "自定义规则已保存并重载" } else { "Saved & reloaded" }.into(),
                                            ToastKind::Success,
                                        ));
                                    }
                                }
                            }
                            if action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::FileDoc, pal.accent)),
                                s.custom_load_template,
                                false,
                                false,
                                true,
                            )
                            .clicked()
                            {
                                if self.custom_name.trim().is_empty() {
                                    self.custom_name = "MyCustomRule".into();
                                }
                                self.custom_content = "[示例缓存清理]\nSection=国产常用软件\nDetectFile=%LocalAppData%\\MyApp\nDefault=True\nFileKey1=%LocalAppData%\\MyApp\\Cache|*.*|RECURSE\n".into();
                            }
                        });
                    });

                    ui.add_space(10.0);

                    section_card(pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(s.custom_name_label).strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.custom_name)
                                    .desired_width(ui.available_width())
                                    .margin(Vec2::new(8.0, 5.0)),
                            );
                        });

                        if !self.custom_files.is_empty() {
                            ui.add_space(6.0);
                            let mut del = None;
                            ui.horizontal_wrapped(|ui| {
                                for (name, path) in &self.custom_files {
                                    if compact_pill_button(ui, pal, name, self.custom_name == *name).clicked() {
                                        self.custom_name = name.clone();
                                        self.custom_content =
                                            std::fs::read_to_string(path).unwrap_or_default();
                                    }
                                    if compact_pill_button(ui, pal, "×", false).clicked() {
                                        del = Some(path.clone());
                                    }
                                }
                            });
                            if let Some(p) = del {
                                let _ = std::fs::remove_file(p);
                                self.custom_files = list_custom_files();
                                self.start_load_entries();
                            }
                        }

                        ui.add_space(8.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.custom_content)
                                .code_editor()
                                .desired_rows(18)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
        });
    }

    // --- Unified Settings View (Aligned Rows + Checkbox Exclusions) ----------

    fn render_settings_view(&mut self, _ctx: &egui::Context, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_page)
                .inner_margin(Margin::same(14.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Back, pal.text_secondary)),
                            if lang == Lang::ZhCn { "返回" } else { "Back" },
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            self.tab = self.last_main_tab;
                        }
                    });
                    ui.add_space(10.0);

                    // Card 1: Databases (vertically centered label + right-aligned Browse)
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(egui::RichText::new(s.settings_databases).size(14.5).strong());
                        ui.add_space(6.0);
                        let mut db_changed = false;
                        if vector_checkbox_row(ui, pal, &mut self.settings.enable_winapp_cn, s.settings_winapp_cn) {
                            db_changed = true;
                        }
                        ui.add_space(3.0);
                        if vector_checkbox_row(ui, pal, &mut self.settings.enable_winapp2, s.settings_winapp2) {
                            db_changed = true;
                        }
                        ui.add_space(8.0);
                        draw_hairline(ui, pal);
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            let right_w = if self.settings.custom_database_path.is_some() {
                                145.0
                            } else {
                                92.0
                            };
                            let left_w = (ui.available_width() - right_w - 8.0).max(150.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 28.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(s.settings_custom_db)
                                            .size(13.0)
                                            .color(pal.text_primary),
                                    );
                                },
                            );
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, 28.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if action_pill_button(
                                        ui,
                                        pal,
                                        Some((VecIcon::Folder, pal.accent)),
                                        s.settings_browse,
                                        false,
                                        false,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        let title = if lang == Lang::ZhCn {
                                            "选择自定义 INI 规则库"
                                        } else {
                                            "Select Custom INI Database"
                                        };
                                        if let Some(p) = pick_ini_file_windows_sta(title) {
                                            self.settings.custom_database_path =
                                                Some(p.to_string_lossy().to_string());
                                            db_changed = true;
                                        }
                                    }
                                    if self.settings.custom_database_path.is_some()
                                        && compact_pill_button(ui, pal, s.settings_clear, false).clicked()
                                    {
                                        self.settings.custom_database_path = None;
                                        db_changed = true;
                                    }
                                },
                            );
                        });
                        if let Some(p) = &self.settings.custom_database_path {
                            ui.label(
                                egui::RichText::new(truncate_middle(p, 56))
                                    .small()
                                    .color(pal.text_muted),
                            );
                        }
                        if db_changed {
                            let _ = self.settings.save();
                            self.start_load_entries();
                        }
                    });

                    ui.add_space(10.0);

                    // Card 2: Global Exclusions (Checkbox list style matching Duplicates!)
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let total_ex = self.settings.global_exclusions.len();
                        let sel_ex_count = self
                            .settings
                            .global_exclusions
                            .iter()
                            .filter(|r| self.selected_exclusions.contains(*r))
                            .count();

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({})",
                                    s.settings_exclusions, total_ex
                                ))
                                .size(14.5)
                                .strong(),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if sel_ex_count > 0
                                    && action_pill_button(
                                        ui,
                                        pal,
                                        Some((VecIcon::Trash, pal.red)),
                                        &format!(
                                            "{} ({})",
                                            if lang == Lang::ZhCn { "移除所选" } else { "Remove" },
                                            sel_ex_count
                                        ),
                                        false,
                                        true,
                                        true,
                                    )
                                    .clicked()
                                {
                                    self.settings
                                        .global_exclusions
                                        .retain(|r| !self.selected_exclusions.contains(r));
                                    self.selected_exclusions.clear();
                                    let _ = self.settings.save();
                                }

                                if total_ex > 0 {
                                    let all_sel = sel_ex_count == total_ex;
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        if all_sel { s.select_none } else { s.select_all },
                                        false,
                                    )
                                    .clicked()
                                    {
                                        if all_sel {
                                            self.selected_exclusions.clear();
                                        } else {
                                            self.selected_exclusions = self
                                                .settings
                                                .global_exclusions
                                                .iter()
                                                .cloned()
                                                .collect();
                                        }
                                    }
                                }
                            });
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 72.0).max(160.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_exclusion_input)
                                    .desired_width(w)
                                    .margin(Vec2::new(8.0, 5.0))
                                    .hint_text("PATH|C:\\Temp 或 FILE|C:\\a.log"),
                            );
                            if compact_pill_button(
                                ui,
                                pal,
                                if lang == Lang::ZhCn { "+ 添加" } else { "+ Add" },
                                true,
                            )
                            .clicked()
                            {
                                let v = self.new_exclusion_input.trim().to_string();
                                if !v.is_empty() && !self.settings.global_exclusions.contains(&v) {
                                    self.settings.global_exclusions.push(v);
                                    let _ = self.settings.save();
                                    self.new_exclusion_input.clear();
                                }
                            }
                        });

                        if !self.settings.global_exclusions.is_empty() {
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("exclusions_scroll")
                                .max_height(220.0)
                                .auto_shrink([false, false])
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                                )
                                .show(ui, |ui| {
                                    let card_w = (ui.available_width() - 10.0).max(160.0);
                                    for rule in &self.settings.global_exclusions {
                                        let checked = self.selected_exclusions.contains(rule);
                                        egui::Frame::none()
                                            .fill(if checked {
                                                pal.bg_row_selected
                                            } else {
                                                pal.bg_page
                                            })
                                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(10.0, 6.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width(card_w - 20.0);
                                                ui.horizontal_top(|ui| {
                                                    let (cb_rect, cb_resp) = ui.allocate_exact_size(
                                                        Vec2::splat(16.0),
                                                        Sense::click(),
                                                    );
                                                    let p = ui.painter();
                                                    if checked {
                                                        p.rect_filled(
                                                            cb_rect,
                                                            Rounding::same(4.0),
                                                            pal.accent,
                                                        );
                                                        let c = cb_rect.center();
                                                        let st = Stroke::new(1.8_f32, Color32::WHITE);
                                                        p.line_segment(
                                                            [c + Vec2::new(-3.8, 0.2), c + Vec2::new(-1.0, 3.0)],
                                                            st,
                                                        );
                                                        p.line_segment(
                                                            [c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.2, -3.0)],
                                                            st,
                                                        );
                                                    } else {
                                                        p.rect(
                                                            cb_rect,
                                                            Rounding::same(4.0),
                                                            pal.bg_page,
                                                            Stroke::new(1.3_f32, pal.border),
                                                        );
                                                    }
                                                    let text_resp = ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(rule)
                                                                .size(12.2)
                                                                .color(pal.text_secondary),
                                                        )
                                                        .wrap()
                                                        .sense(Sense::click()),
                                                    );
                                                    if cb_resp.clicked() || text_resp.clicked() {
                                                        if checked {
                                                            self.selected_exclusions.remove(rule);
                                                        } else {
                                                            self.selected_exclusions
                                                                .insert(rule.clone());
                                                        }
                                                    }
                                                });
                                            });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    });

                    ui.add_space(10.0);

                    // Card 3: Cleaning History
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(s.settings_history).size(14.5).strong());
                            if is_portable_mode() {
                                draw_subtle_tag(ui, pal, "Portable");
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if !self.settings.clean_history.is_empty()
                                    && compact_pill_button(ui, pal, s.settings_clear_history, false).clicked()
                                {
                                    self.settings.clean_history.clear();
                                    let _ = self.settings.save();
                                }
                            });
                        });
                        ui.add_space(6.0);
                        if self.settings.clean_history.is_empty() {
                            ui.label(
                                egui::RichText::new(s.settings_no_history)
                                    .size(13.0)
                                    .color(pal.text_muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("history_scroll")
                                .max_height(220.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let card_w = (ui.available_width() - 4.0).max(180.0);
                                    for h in self.settings.clean_history.iter().rev().take(30) {
                                        egui::Frame::none()
                                            .fill(pal.bg_page)
                                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(10.0, 6.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width(card_w - 20.0);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            h.timestamp
                                                                .format("%Y-%m-%d %H:%M")
                                                                .to_string(),
                                                        )
                                                        .size(13.0)
                                                        .color(pal.text_primary),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let items_lbl = if lang == Lang::ZhCn {
                                                                format!("{} 项", h.items_removed)
                                                            } else {
                                                                format!("{} items", h.items_removed)
                                                            };
                                                            draw_subtle_tag(ui, pal, &items_lbl);
                                                            ui.add_space(6.0);
                                                            ui.label(
                                                                egui::RichText::new(format_bytes(
                                                                    h.bytes_freed,
                                                                ))
                                                                .size(13.0)
                                                                .strong()
                                                                .color(if h.bytes_freed > 0 {
                                                                    pal.green
                                                                } else {
                                                                    pal.text_muted
                                                                }),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    });
                });
        });
    }

    fn render_confirm_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(action) = self.confirm_modal.clone() else {
            return;
        };
        let lang = self.settings.language;
        let s = strings(lang);

        if let ConfirmAction::CloseLockingApps { apps, scans } = action {
            let mut open = true;
            let title = if lang == Lang::ZhCn {
                "检测到正在运行的占用程序"
            } else {
                "Running Apps Locking Caches"
            };
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if lang == Lang::ZhCn {
                                "以下程序正在运行，其缓存文件正被系统锁定（即使以管理员运行也无法直接删除）："
                            } else {
                                "The following running apps are locking cache files (even with Administrator rights):"
                            })
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(8.0);
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(336.0);
                            for app in &apps {
                                ui.label(
                                    egui::RichText::new(format!(
                                        "• {} ({})",
                                        app.display_name(lang),
                                        app.process_name
                                    ))
                                    .strong()
                                    .color(pal.text_primary),
                                );
                            }
                        });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(
                            ui,
                            pal,
                            None,
                            if lang == Lang::ZhCn {
                                "关闭以上程序并清理"
                            } else {
                                "Close Apps & Clean"
                            },
                            true,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                            self.start_clean_with_scans(scans.clone(), Some(apps.clone()));
                        }
                        if action_pill_button(
                            ui,
                            pal,
                            None,
                            if lang == Lang::ZhCn {
                                "直接清理"
                            } else {
                                "Clean Anyway"
                            },
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                            self.start_clean_with_scans(scans.clone(), None);
                        }
                        if compact_pill_button(ui, pal, s.btn_cancel, false).clicked() {
                            self.confirm_modal = None;
                        }
                    });
                });
            if !open {
                self.confirm_modal = None;
            }
            return;
        }

        if let ConfirmAction::ElevateForClean(denied_count) = action {
            let mut open = true;
            let title = if lang == Lang::ZhCn {
                "需要管理员权限"
            } else {
                "Administrator Privileges Required"
            };
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(350.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if lang == Lang::ZhCn {
                                format!(
                                    "有 {} 个文件因权限不足未能删除，是否以管理员身份重新启动 WCleaner 以继续清理？",
                                    denied_count
                                )
                            } else {
                                format!(
                                    "{} file(s) require Administrator privileges to delete. Restart WCleaner as Administrator?",
                                    denied_count
                                )
                            })
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(
                            ui,
                            pal,
                            None,
                            if lang == Lang::ZhCn {
                                "以管理员身份重启"
                            } else {
                                "Restart as Admin"
                            },
                            true,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                            if relaunch_as_admin() {
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                        }
                        if compact_pill_button(
                            ui,
                            pal,
                            if lang == Lang::ZhCn { "暂不" } else { "Later" },
                            false,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                        }
                    });
                });
            if !open {
                self.confirm_modal = None;
            }
            return;
        }

        if let ConfirmAction::CleanRegistry(issues) = action {
            let mut open = true;
            let title = if lang == Lang::ZhCn {
                "清理注册表项"
            } else {
                "Clean Registry Items"
            };
            let kinds = [
                RegIssueKind::InvalidUninstall,
                RegIssueKind::InvalidStartup,
                RegIssueKind::InvalidAppPaths,
                RegIssueKind::InvalidMuiCache,
                RegIssueKind::InvalidCompat,
                RegIssueKind::InvalidSharedDll,
                RegIssueKind::InvalidFirewallRule,
                RegIssueKind::HistoryMru,
            ];
            let mut breakdown: Vec<String> = Vec::new();
            for k in kinds {
                let n = issues.iter().filter(|i| i.kind == k).count();
                if n > 0 {
                    breakdown.push(format!("{} ×{}", k.badge(), n));
                }
            }
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    let msg = if lang == Lang::ZhCn {
                        format!(
                            "即将清理 {} 个注册表项。清理前会先保存可还原备份（.reg，双击即可恢复）。确认继续吗？",
                            issues.len()
                        )
                    } else {
                        format!(
                            "Clean {} registry item(s)? A restorable .reg backup (double-click to restore) is saved first. Continue?",
                            issues.len()
                        )
                    };
                    ui.add(egui::Label::new(msg).wrap());
                    if !breakdown.is_empty() {
                        ui.add_space(6.0);
                        ui.label(
                            egui::RichText::new(breakdown.join(" · "))
                                .small()
                                .color(pal.text_secondary),
                        );
                    }
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Trash, pal.red)),
                            if lang == Lang::ZhCn { "清理" } else { "Clean" },
                            false,
                            true,
                            true,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                            self.start_clean_registry();
                        }
                        if compact_pill_button(ui, pal, s.btn_cancel, false).clicked() {
                            self.confirm_modal = None;
                        }
                    });
                });
            if !open {
                self.confirm_modal = None;
            }
            return;
        }

        let (count, bytes) = match &action {
            ConfirmAction::PermanentDeleteDuplicates(p, b) => (p.len(), *b),
            ConfirmAction::PermanentDeleteAiCache(i, b) => (i.len(), *b),
            ConfirmAction::PermanentDeleteUpdateCache(i, b) => (i.len(), *b),
            ConfirmAction::EmptyRecycleBin(info) => (info.count, info.size),
            ConfirmAction::CloseLockingApps { .. }
            | ConfirmAction::ElevateForClean(_)
            | ConfirmAction::CleanRegistry(_) => unreachable!(),
        };

        let mut open = true;
        egui::Window::new(s.dup_confirm_perm_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(340.0);
                let msg = match &action {
                    ConfirmAction::EmptyRecycleBin(_) => {
                        if lang == Lang::ZhCn {
                            format!(
                                "即将永久清空回收站（{} 项，共 {}），删除后无法恢复，确认继续吗？",
                                count,
                                format_bytes(bytes)
                            )
                        } else {
                            format!(
                                "Permanently empty the recycle bin ({} items, {})? This cannot be undone.",
                                count,
                                format_bytes(bytes)
                            )
                        }
                    }
                    _ => {
                        if lang == Lang::ZhCn {
                            format!(
                                "即将永久删除 {} 个项目（共 {}），无法通过回收站恢复，确认继续吗？",
                                count,
                                format_bytes(bytes)
                            )
                        } else {
                            format!(
                                "Permanently delete {} items ({})? This cannot be undone.",
                                count,
                                format_bytes(bytes)
                            )
                        }
                    }
                };
                ui.add(egui::Label::new(msg).wrap());
                ui.add_space(12.0);
                let ok_label = if matches!(action, ConfirmAction::EmptyRecycleBin(_)) {
                    if lang == Lang::ZhCn { "确认清空" } else { "Empty Bin" }
                } else {
                    s.dup_confirm_perm_ok
                };
                ui.horizontal(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.red)),
                        ok_label,
                        false,
                        true,
                        true,
                    )
                    .clicked()
                    {
                        match action {
                            ConfirmAction::PermanentDeleteDuplicates(paths, _) => {
                                self.start_delete_duplicates(paths, DeleteMode::Permanent);
                            }
                            ConfirmAction::PermanentDeleteAiCache(items, _) => {
                                self.start_clean_ai_cache(items, DeleteMode::Permanent);
                            }
                            ConfirmAction::PermanentDeleteUpdateCache(items, _) => {
                                self.start_clean_update_cache(items, DeleteMode::Permanent);
                            }
                            ConfirmAction::EmptyRecycleBin(_) => {
                                self.start_empty_recycle_bin();
                            }
                            ConfirmAction::CloseLockingApps { .. }
                            | ConfirmAction::ElevateForClean(_)
                            | ConfirmAction::CleanRegistry(_) => {}
                        }
                        self.confirm_modal = None;
                    }
                    if compact_pill_button(ui, pal, s.btn_cancel, false).clicked() {
                        self.confirm_modal = None;
                    }
                });
            });
        if !open {
            self.confirm_modal = None;
        }
    }
}

impl eframe::App for WCleanerApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::TRANSPARENT.to_array()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();
        if self.busy || self.folder_rx.is_some() {
            ctx.request_repaint();
        }

        // Drag-and-drop folders directly onto Duplicates or AI Cache tabs
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .filter(|p| p.is_dir())
                .collect()
        });
        if !dropped.is_empty() {
            let lang = self.settings.language;
            match self.tab {
                ActiveTab::Duplicates => {
                    let mut added = 0usize;
                    for dir in dropped {
                        if !self.dup_options.roots.contains(&dir) {
                            self.dup_options.roots.push(dir);
                            added += 1;
                        }
                    }
                    if added > 0 {
                        self.toast = Some((
                            if lang == Lang::ZhCn {
                                format!("已拖入添加 {} 个扫描目录", added)
                            } else {
                                format!("Added {} dropped folder(s)", added)
                            },
                            ToastKind::Info,
                        ));
                    }
                }
                ActiveTab::AiCache => {
                    let mut added = 0usize;
                    for dir in dropped {
                        if !self.ai_project_roots.contains(&dir) {
                            self.ai_project_roots.push(dir);
                            added += 1;
                        }
                    }
                    if added > 0 && !self.busy {
                        self.start_scan_ai_cache();
                    }
                }
                _ => {}
            }
        }

        let pal = Palette::for_ctx(ctx);
        handle_frameless_resize(ctx);
        self.render_merged_titlebar(ctx, pal);
        self.render_bottom_bar(ctx, pal);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_page).inner_margin(Margin::same(0.0)))
            .show(ctx, |ui| {
                if !matches!(self.tab, ActiveTab::Settings | ActiveTab::Custom) {
                    self.render_summary_header(ui, pal);
                }

                if let Some((msg, kind)) = self.toast.clone() {
                    let accent = match kind {
                        ToastKind::Info => pal.accent,
                        ToastKind::Success => pal.green,
                        ToastKind::Warning => pal.orange,
                    };
                    let bg = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 20);
                    egui::Frame::none()
                        .fill(bg)
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 65),
                        ))
                        .inner_margin(Margin::symmetric(14.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let text_w = (ui.available_width() - 32.0).max(160.0);
                                ui.allocate_ui(Vec2::new(text_w, 0.0), |ui| {
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(msg)
                                                .size(12.2)
                                                .color(accent)
                                                .strong(),
                                        )
                                        .wrap(),
                                    );
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if compact_pill_button(ui, pal, "×", false).clicked() {
                                        self.toast = None;
                                    }
                                });
                            });
                        });
                }

                match self.tab {
                    ActiveTab::Cleaner => self.render_cleaner_body(ui, pal),
                    ActiveTab::Duplicates => self.render_duplicates_body(ui, pal),
                    ActiveTab::AiCache => self.render_ai_cache_body(ui, pal),
                    ActiveTab::WindowsUpdate => self.render_update_cache_body(ui, pal),
                    ActiveTab::Disk => self.render_disk_body(ui, pal),
                    ActiveTab::Registry => self.render_registry_body(ui, pal),
                    ActiveTab::Tweaks => self.render_tweaks_body(ui, pal),
                    ActiveTab::Custom => self.render_custom_view(ui, pal),
                    ActiveTab::Settings => self.render_settings_view(ctx, ui, pal),
                }
            });

        self.render_confirm_modal(ctx, pal);

        if let Some((title, src)) = self.source_modal.clone() {
            let mut open = true;
            egui::Window::new(title)
                .open(&mut open)
                .default_width(460.0)
                .show(ctx, |ui| {
                    let mut text = src;
                    egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .code_editor()
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
            if !open {
                self.source_modal = None;
            }
        }

        // Crisp rounded outer frame border for the frameless window
        let screen = ctx.screen_rect();
        let border_col = if pal.dark {
            Color32::from_rgb(64, 74, 94)
        } else {
            Color32::from_rgb(203, 213, 225)
        };
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("window_border"),
        ))
        .rect_stroke(
            screen.shrink(0.5),
            Rounding::same(12.0),
            Stroke::new(1.2_f32, border_col),
        );
    }
}

// --- Frameless Window Edge Resize Support ------------------------------------

fn handle_frameless_resize(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let edge = 5.0;
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let left = pos.x <= screen.left() + edge;
    let right = pos.x >= screen.right() - edge;
    let top = pos.y <= screen.top() + edge;
    let bottom = pos.y >= screen.bottom() - edge;

    let dir = match (left, right, top, bottom) {
        (true, _, true, _) => Some((egui::ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe)),
        (_, true, true, _) => Some((egui::ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw)),
        (true, _, _, true) => Some((egui::ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((egui::ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe)),
        (true, _, _, _) => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
        (_, true, _, _) => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
        (_, _, true, _) => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
        (_, _, _, true) => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
        _ => None,
    };

    if let Some((resize_dir, cursor)) = dir {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(resize_dir));
        }
    }
}

// --- Helpers -----------------------------------------------------------------

#[allow(clippy::too_many_arguments)]
fn render_flat_row(
    ui: &mut egui::Ui,
    pal: Palette,
    selected: bool,
    show_checkbox: bool,
    tag_code: &str,
    tag_color: Color32,
    title: &str,
    subtle_pill: &str,
    right_metric: &str,
    metric_color: Color32,
) -> egui::Response {
    let row_height = 42.0;
    let width = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(width, row_height), Sense::click());

    let bg = if selected {
        pal.bg_row_selected
    } else if resp.hovered() {
        pal.bg_row_hover
    } else {
        pal.bg_page
    };
    ui.painter().rect_filled(rect, Rounding::ZERO, bg);

    if selected {
        let bar = Rect::from_min_size(rect.left_top(), Vec2::new(3.0, rect.height()));
        ui.painter().rect_filled(bar, Rounding::ZERO, pal.accent);
    }

    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom())],
        Stroke::new(1.0_f32, pal.border_light),
    );

    let inner = Rect::from_min_max(
        Pos2::new(rect.left() + 14.0, rect.top()),
        Pos2::new((rect.right() - 20.0).max(rect.left() + 60.0), rect.bottom()),
    );

    let right_reserve = 175.0_f32.min(inner.width() * 0.42);
    let left_rect = Rect::from_min_max(
        inner.left_top(),
        Pos2::new((inner.right() - right_reserve - 6.0).max(inner.left() + 60.0), inner.bottom()),
    );
    let right_rect = Rect::from_min_max(
        Pos2::new(inner.right() - right_reserve, inner.top()),
        inner.right_bottom(),
    );

    let mut left_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    left_ui.spacing_mut().item_spacing.x = 9.0;
    if show_checkbox {
        draw_vector_checkbox(&mut left_ui, pal, selected);
    }
    draw_square_tag(&mut left_ui, tag_code, tag_color);
    left_ui.add(
        egui::Label::new(
            egui::RichText::new(title)
                .size(13.2)
                .strong()
                .color(pal.text_primary),
        )
        .truncate(),
    );

    let mut right_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui.label(
        egui::RichText::new(right_metric)
            .size(12.8)
            .strong()
            .color(metric_color),
    );
    right_ui.add_space(6.0);
    draw_subtle_tag(&mut right_ui, pal, subtle_pill);

    resp
}

fn draw_hairline(ui: &mut egui::Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, pal.border_light),
    );
}

/// Centered empty-state hint with generous horizontal padding so text never hugs window edges.
fn render_empty_state(ui: &mut egui::Ui, pal: Palette, text: &str) {
    egui::Frame::none()
        .inner_margin(Margin::symmetric(38.0, 52.0))
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(text)
                            .color(pal.text_muted)
                            .size(13.2),
                    )
                    .wrap(),
                );
            });
        });
}

/// Opens a native Windows folder picker in an isolated STA PowerShell host so it is 100%
/// immune to COM concurrency mode (`RPC_E_CHANGED_MODE`) conflicts with `eframe`/`winit`.
#[cfg(windows)]
fn pick_folder_windows_sta(title: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let safe_title = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Windows.Forms; \
         $f = New-Object System.Windows.Forms.Form; \
         $f.TopMost = $true; \
         $d = New-Object System.Windows.Forms.FolderBrowserDialog; \
         $d.Description = '{}'; \
         $d.ShowNewFolderButton = $false; \
         if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.SelectedPath }}; \
         $f.Dispose()",
        safe_title
    );

    if let Ok(output) = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                let p = PathBuf::from(text);
                if p.is_dir() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn pick_folder_windows_sta(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new().set_title(title).pick_folder()
}

#[cfg(windows)]
fn pick_ini_file_windows_sta(title: &str) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let safe_title = title.replace('\'', "''");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.Encoding]::UTF8; \
         Add-Type -AssemblyName System.Windows.Forms; \
         $f = New-Object System.Windows.Forms.Form; \
         $f.TopMost = $true; \
         $d = New-Object System.Windows.Forms.OpenFileDialog; \
         $d.Title = '{}'; \
         $d.Filter = 'INI Files (*.ini)|*.ini|All Files (*.*)|*.*'; \
         if ($d.ShowDialog($f) -eq [System.Windows.Forms.DialogResult]::OK) {{ Write-Output $d.FileName }}; \
         $f.Dispose()",
        safe_title
    );

    if let Ok(output) = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-STA", "-WindowStyle", "Hidden", "-Command", &script])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
    {
        if output.status.success() {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            if !text.is_empty() {
                let p = PathBuf::from(text);
                if p.is_file() {
                    return Some(p);
                }
            }
        }
    }
    None
}

#[cfg(not(windows))]
fn pick_ini_file_windows_sta(title: &str) -> Option<PathBuf> {
    rfd::FileDialog::new()
        .set_title(title)
        .add_filter("INI", &["ini"])
        .pick_file()
}

fn open_file_in_explorer(path: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(format!("/select,{}", path))
            .spawn();
    }
}

fn open_folder_in_explorer(dir: &std::path::Path) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("explorer.exe")
            .arg(dir)
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = dir;
    }
}

/// Runs Windows native Disk Cleanup (`cleanmgr.exe /d C:`) and monitors its process
/// until it completes, is closed by the user, or cancelled from WCleaner.
fn run_and_monitor_windows_disk_cleanup(cancel: &AtomicBool) -> bool {
    #[cfg(windows)]
    {
        if let Ok(mut child) = std::process::Command::new("cleanmgr.exe")
            .args(["/d", "C:"])
            .spawn()
        {
            loop {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return false;
                }
                match child.try_wait() {
                    Ok(Some(_status)) => return true,
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(180)),
                    Err(_) => return false,
                }
            }
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = cancel;
        false
    }
}

fn is_running_as_admin() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        std::process::Command::new("fltmc.exe")
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn relaunch_as_admin() -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if let Ok(exe) = std::env::current_exe() {
            let exe_str = exe.to_string_lossy().replace('\'', "''");
            let script = format!("Start-Process -FilePath '{}' -Verb RunAs", exe_str);
            return std::process::Command::new("powershell.exe")
                .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .is_ok();
        }
        false
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 10 {
        return s.to_string();
    }
    let head = max_chars / 3;
    let tail = max_chars - head - 1;
    let left: String = chars[..head].iter().collect();
    let right: String = chars[chars.len() - tail..].iter().collect();
    format!("{}…{}", left, right)
}

fn list_custom_files() -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let dir = custom_rules_dir();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for item in rd.flatten() {
            let p = item.path();
            if p.extension().and_then(|s| s.to_str()) == Some("ini") {
                let name = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("custom")
                    .to_string();
                out.push((name, p));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

fn install_chinese_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        r"C:\Windows\Fonts\msyh.ttc",
        r"C:\Windows\Fonts\msyh.ttf",
        r"C:\Windows\Fonts\simhei.ttf",
        r"C:\Windows\Fonts\simsun.ttc",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert("cn_font".into(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cn_font".into());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cn_font".into());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

fn main() -> eframe::Result<()> {
    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WCleaner")
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(Arc::new(build_app_icon()))
            .with_inner_size([640.0, 780.0])
            .with_min_inner_size([580.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WCleaner",
        native_options,
        Box::new(|cc| Ok(Box::new(WCleanerApp::new(cc)))),
    )
}
