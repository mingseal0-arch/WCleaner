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
use wcleaner_core::i18n::{fill, strings, Lang};
use wcleaner_core::models::{format_bytes, CleanerEntry, ScanResult};
use wcleaner_core::parser::Winapp2Parser;
use wcleaner_core::process_guard::{
    close_locking_apps, detect_running_locking_apps, LockingApp,
};
use wcleaner_core::reg_cleaner::{
    clean_registry_issues, scan_registry_issues, RegCleanSummary, RegIssue, RegIssueKind,
};
use wcleaner_core::scanner::CleaningService;
use wcleaner_core::uninstall::{
    clean_orphans, clean_residuals, launch_uninstaller, list_installed_apps, scan_orphans,
    scan_residuals, InstalledApp, OrphanCleanSummary, OrphanItem, OrphanKind, ResidualCleanupItem,
    ResidualKind,
};
use wcleaner_core::settings::{AppSettings, ThemeMode};
use wcleaner_core::tweaks::{localize_tweak_category, TweakDatabase, TweakState};
use wcleaner_core::{
    custom_rules_dir, ensure_dir, is_portable_mode, resolve_data_file, EMBEDDED_WINAPP2_INI,
    EMBEDDED_WINAPP_CN_INI,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Cleaner,
    Duplicates,
    Uninstall,
    Disk,
    Registry,
    Tweaks,
    Custom,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanerFilter {
    DefaultClean,
    AiCaches,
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
enum UninstallFilter {
    All,
    Apps,
    Updates,
}

/// Leftover items found after uninstalling, awaiting cleanup confirmation.
#[derive(Debug, Clone)]
struct ResidualScan {
    items: Vec<ResidualCleanupItem>,
    /// Indices into `items` that are checked for cleanup.
    selected: HashSet<usize>,
}

/// Orphan leftovers from the system-wide scan, awaiting confirmation.
#[derive(Debug, Clone)]
struct OrphanScanState {
    items: Vec<OrphanItem>,
    /// Indices into `items` that are checked for cleanup.
    selected: HashSet<usize>,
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
    DeleteDuplicates(Vec<PathBuf>, u64),
    DeleteAiCache(Vec<AiCacheItem>, u64),
    CloseLockingApps {
        apps: Vec<LockingApp>,
        scans: Vec<ScanResult>,
    },
    ElevateForClean(usize),
    CleanRegistry(Vec<RegIssue>),
    Uninstall(Vec<InstalledApp>),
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
    AppsLoaded(Vec<InstalledApp>),
    /// Emitted when the launched uninstallers all exit: `apps` is the refreshed
    /// installed list (empty when the scan was triggered manually), `residuals`
    /// are the leftover items found for the uninstalled apps.
    UninstallWatched {
        apps: Vec<InstalledApp>,
        residuals: Vec<ResidualCleanupItem>,
    },
    ResidualsCleaned { cleaned: usize, failed: usize },
    OrphansScanned(Vec<OrphanItem>),
    OrphansCleaned(OrphanCleanSummary),
    AiCacheCleaned {
        summary: DeleteSummary,
        cleaned_ids: Vec<String>,
        mode: DeleteMode,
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

    // AI & Build Cache state (merged into the Cleaner tab as a filter view)
    ai_project_roots: Vec<PathBuf>,
    ai_items: Vec<AiCacheItem>,
    ai_selected: HashSet<String>,
    expanded_ai_group: Option<String>,
    ai_path_input: String,

    // Software uninstaller state
    uninstall_filter: UninstallFilter,
    uninstall_apps: Vec<InstalledApp>,
    uninstall_selected: HashSet<String>,
    uninstall_loaded: bool,
    /// Leftovers found after uninstalling, shown in the residual cleanup modal.
    residual_scan: Option<ResidualScan>,
    /// Orphan leftovers from the system-wide scan, shown in their own modal.
    orphan_scan: Option<OrphanScanState>,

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
    /// Items finished / items total of the running scan or clean task, driving the
    /// header progress bar (`progress_total == 0` hides it).
    progress_done: Arc<AtomicU64>,
    progress_total: Arc<AtomicU64>,
    toast: Option<(String, ToastKind)>,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerEvent>>,
    folder_rx: Option<(FolderPickTarget, Receiver<Option<PathBuf>>)>,
    /// Watches launched uninstallers; kept separate from `rx` so waiting for
    /// the uninstaller to exit never blocks or is clobbered by other tasks.
    uninstall_watch_rx: Option<Receiver<WorkerEvent>>,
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
            ai_project_roots: Vec::new(),
            ai_items: Vec::new(),
            ai_selected: HashSet::new(),
            expanded_ai_group: None,
            ai_path_input: String::new(),
            uninstall_filter: UninstallFilter::All,
            uninstall_apps: Vec::new(),
            uninstall_selected: HashSet::new(),
            uninstall_loaded: false,
            residual_scan: None,
            orphan_scan: None,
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
            progress_done: Arc::new(AtomicU64::new(0)),
            progress_total: Arc::new(AtomicU64::new(0)),
            toast: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            folder_rx: None,
            uninstall_watch_rx: None,
        };

        app.start_load_entries();
        app
    }

    // --- Background Workers --------------------------------------------------

    fn cancel_current_task(&mut self) {
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        self.clean_stage.store(0, Ordering::Relaxed);
        self.progress_total.store(0, Ordering::Relaxed);
        self.rx = None;
        self.busy = false;
        let s = strings(self.settings.language);
        self.toast = Some((s.status_task_cancelled.to_string(), ToastKind::Info));
    }

    fn pick_folder_sync(&mut self, target: FolderPickTarget) {
        let s = strings(self.settings.language);
        let title = match target {
            FolderPickTarget::Duplicates => s.pick_title_dups,
            FolderPickTarget::AiProject => s.pick_title_ai,
            FolderPickTarget::DiskAnalyze => s.pick_title_disk,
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

        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(picked.len() as u64, Ordering::Relaxed);
        let progress_done = self.progress_done.clone();

        std::thread::spawn(move || {
            let svc = CleaningService::new(exclusions);
            let mut results = svc.scan_entries_with_progress(&picked, &cancel, &progress_done);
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

        self.progress_done.store(0, Ordering::Relaxed);
        self.progress_total.store(
            scans
                .iter()
                .map(|s| s.files.len() + s.reg_keys.len())
                .sum::<usize>() as u64,
            Ordering::Relaxed,
        );
        let progress_done = self.progress_done.clone();

        std::thread::spawn(move || {
            let closed_apps = if let Some(apps) = apps_to_close {
                close_locking_apps(&apps)
            } else {
                0
            };
            let svc = CleaningService::new(exclusions);
            let cleaned = svc.clean_scan_results_with_progress(&scans, &cancel, &progress_done);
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
            let s = strings(self.settings.language);
            self.toast = Some((s.dup_need_folder.to_string(), ToastKind::Warning));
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

    fn load_installed_apps(&mut self) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let apps = list_installed_apps();
            let _ = tx.send(WorkerEvent::AppsLoaded(apps));
            ctx.request_repaint();
        });
    }

    fn launch_uninstallers(&mut self, apps: &[InstalledApp]) {
        let s = strings(self.settings.language);
        let mut launched = 0usize;
        let mut failed: Vec<String> = Vec::new();
        let mut children: Vec<std::process::Child> = Vec::new();
        for app in apps {
            match launch_uninstaller(app) {
                Ok(child) => {
                    launched += 1;
                    children.push(child);
                }
                Err(e) => failed.push(format!("{}: {}", app.name, e)),
            }
        }
        if failed.is_empty() {
            self.toast = Some((
                fill(s.uninstall_launched, &[&launched.to_string()]),
                ToastKind::Success,
            ));
        } else {
            self.toast = Some((
                fill(
                    s.uninstall_launch_failed,
                    &[&failed.len().to_string(), &failed.join("; ")],
                ),
                ToastKind::Warning,
            ));
        }
        for app in apps {
            self.uninstall_selected.remove(&app.id);
        }

        // Watch the uninstallers: once they all exit, refresh the installed
        // apps list and scan the uninstalled apps for leftovers (install dir,
        // cache folders, registry keys).
        if !children.is_empty() {
            let watched: Vec<InstalledApp> = apps.to_vec();
            let (tx, rx) = mpsc::channel();
            let ctx = self.egui_ctx.clone();
            self.uninstall_watch_rx = Some(rx);
            std::thread::spawn(move || {
                for mut child in children {
                    let _ = child.wait();
                }
                let refreshed = list_installed_apps();
                let still_present: HashSet<String> =
                    refreshed.iter().map(|a| a.id.clone()).collect();
                let mut residuals: Vec<ResidualCleanupItem> = Vec::new();
                let mut seen: HashSet<String> = HashSet::new();
                for app in &watched {
                    // Still registered => the uninstaller was cancelled or
                    // failed; leave that app's files alone.
                    if still_present.contains(&app.id) {
                        continue;
                    }
                    collect_residuals(app, &mut residuals, &mut seen);
                }
                let _ = tx.send(WorkerEvent::UninstallWatched {
                    apps: refreshed,
                    residuals,
                });
                ctx.request_repaint();
            });
        }
    }

    /// Scans the given (user-selected) apps for leftovers on demand, from the
    /// uninstall toolbar. Uses the same residual modal flow as the automatic
    /// post-uninstall scan.
    fn scan_residuals_for(&mut self, apps: Vec<InstalledApp>) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.uninstall_watch_rx = Some(rx);
        std::thread::spawn(move || {
            let mut residuals: Vec<ResidualCleanupItem> = Vec::new();
            let mut seen: HashSet<String> = HashSet::new();
            for app in &apps {
                collect_residuals(app, &mut residuals, &mut seen);
            }
            let _ = tx.send(WorkerEvent::UninstallWatched {
                apps: Vec::new(),
                residuals,
            });
            ctx.request_repaint();
        });
    }

    /// Deletes the checked leftovers from the residual modal.
    fn start_clean_residuals(&mut self) {
        let scan = match self.residual_scan.take() {
            Some(s) => s,
            None => return,
        };
        let ResidualScan { items, selected } = scan;
        let picked: Vec<ResidualCleanupItem> = items
            .into_iter()
            .enumerate()
            .filter(|(i, _)| selected.contains(i))
            .map(|(_, item)| item)
            .collect();
        if picked.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let mut items = picked;
            let summary = clean_residuals(&mut items);
            let _ = tx.send(WorkerEvent::ResidualsCleaned {
                cleaned: summary.cleaned,
                failed: summary.failed,
            });
            ctx.request_repaint();
        });
    }

    /// Runs the system-wide orphan scan (stale uninstall entries + orphan
    /// program folders) on a worker thread.
    fn start_orphan_scan(&mut self) {
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let items = scan_orphans();
            let _ = tx.send(WorkerEvent::OrphansScanned(items));
            ctx.request_repaint();
        });
    }

    /// Deletes the checked orphan leftovers from the orphan modal.
    fn start_clean_orphans(&mut self) {
        let scan = match self.orphan_scan.take() {
            Some(s) => s,
            None => return,
        };
        let OrphanScanState { items, selected } = scan;
        let picked: Vec<OrphanItem> = items
            .into_iter()
            .enumerate()
            .filter(|(i, _)| selected.contains(i))
            .map(|(_, item)| item)
            .collect();
        if picked.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let summary = clean_orphans(&picked);
            let _ = tx.send(WorkerEvent::OrphansCleaned(summary));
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

    /// Opens the confirmation dialog for the currently selected registry issues.
    fn request_clean_registry(&mut self) {
        let picked: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|i| self.reg_selected.contains(&i.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            self.toast = Some((
                strings(self.settings.language)
                    .status_nothing_selected
                    .to_string(),
                ToastKind::Warning,
            ));
            return;
        }
        self.confirm_modal = Some(ConfirmAction::CleanRegistry(picked));
    }

    fn start_clean_registry(&mut self) {
        let picked: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|i| self.reg_selected.contains(&i.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            let s = strings(self.settings.language);
            self.toast = Some((s.reg_need_selection.to_string(), ToastKind::Warning));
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
            let s = strings(self.settings.language);
            let path = self.disk_target.display().to_string();
            self.toast = Some((
                fill(s.disk_target_missing, &[&path]),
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
                    match target {
                        FolderPickTarget::Duplicates => {
                            if !self.dup_options.roots.contains(&dir) {
                                self.dup_options.roots.push(dir.clone());
                                let s = strings(self.settings.language);
                                let shown = dir.display().to_string();
                                self.toast = Some((
                                    fill(s.dup_added_folder, &[&shown]),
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
                                    let s = strings(self.settings.language);
                                    let shown = dir.display().to_string();
                                    self.toast = Some((
                                        fill(s.ai_added_project, &[&shown]),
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

        // 1.5. Poll the uninstall watcher: when the launched uninstallers
        // exit, refresh the list and open the residual cleanup modal.
        if let Some(rx) = &self.uninstall_watch_rx {
            match rx.try_recv() {
                Ok(WorkerEvent::UninstallWatched { apps, residuals }) => {
                    self.uninstall_watch_rx = None;
                    self.busy = false;
                    if !apps.is_empty() {
                        self.uninstall_apps = apps;
                        self.uninstall_loaded = true;
                        let live: HashSet<String> = self
                            .uninstall_apps
                            .iter()
                            .map(|a| a.id.clone())
                            .collect();
                        self.uninstall_selected.retain(|id| live.contains(id));
                    }
                    let s = strings(self.settings.language);
                    if residuals.is_empty() {
                        self.toast = Some((
                            s.uninstall_residual_none.to_string(),
                            ToastKind::Success,
                        ));
                    } else {
                        let selected: HashSet<usize> = (0..residuals.len()).collect();
                        self.residual_scan = Some(ResidualScan {
                            items: residuals,
                            selected,
                        });
                    }
                }
                Ok(_) => {}
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.uninstall_watch_rx = None;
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
                self.progress_total.store(0, Ordering::Relaxed);
                self.rx = None;
                let s = strings(self.settings.language);
                self.toast = Some((s.status_worker_interrupted.to_string(), ToastKind::Warning));
                return;
            }
        };
        {
            self.busy = false;
            self.progress_total.store(0, Ordering::Relaxed);
            self.rx = None;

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
                    let s = strings(self.settings.language);
                    if !self.scan_results.is_empty() {
                        // Auto-jump to ScanResults when hits are found
                        self.cleaner_filter = CleanerFilter::ScanResults;
                        let mut msg = fill(
                            s.scan_summary,
                            &[
                                &self.scan_results.len().to_string(),
                                &total_files.to_string(),
                                &format_bytes(total_bytes),
                            ],
                        );
                        let total_truncated: usize = self
                            .scan_results
                            .iter()
                            .map(|r| r.depth_truncated_dirs)
                            .sum();
                        if total_truncated > 0 {
                            msg.push_str(&fill(
                                s.scan_depth_cap,
                                &[&total_truncated.to_string()],
                            ));
                        }
                        self.toast = Some((msg, ToastKind::Info));
                    } else {
                        self.toast = Some((s.scan_clean.to_string(), ToastKind::Success));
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
                    let s = strings(self.settings.language);
                    let mut extras = Vec::new();
                    if closed_apps > 0 {
                        extras.push(fill(s.clean_closed_apps, &[&closed_apps.to_string()]));
                    }
                    if sys_cleaner_ran {
                        extras.push(s.clean_sys_done.to_string());
                    }
                    let extra_note = if extras.is_empty() {
                        String::new()
                    } else {
                        format!("（{}）", extras.join(" · "))
                    };
                    let detail = if skipped_files > 0 && !skipped_entries.is_empty() {
                        let top: Vec<String> = skipped_entries
                            .iter()
                            .take(3)
                            .map(|(n, c)| format!("{} ({})", n, c))
                            .collect();
                        let joined = top.join(s.clean_list_sep);
                        fill(s.clean_detail, &[&joined])
                    } else {
                        String::new()
                    };
                    let msg = if skipped_files > 0 {
                        fill(
                            s.clean_skipped,
                            &[
                                &extra_note,
                                &deleted_items.to_string(),
                                &format_bytes(freed_bytes),
                                &skipped_files.to_string(),
                                &detail,
                            ],
                        )
                    } else {
                        fill(
                            s.clean_done,
                            &[
                                &extra_note,
                                &deleted_items.to_string(),
                                &format_bytes(freed_bytes),
                            ],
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
                    let s = strings(self.settings.language);
                    let msg = if count == 0 {
                        s.dup_scan_none.to_string()
                    } else {
                        fill(
                            s.dup_scan_found,
                            &[
                                &count.to_string(),
                                &format_bytes(total_reclaim),
                                &self.dup_selected.len().to_string(),
                            ],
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

                    let s = strings(self.settings.language);
                    let msg = match mode {
                        DeleteMode::RecycleBin => fill(
                            s.dup_deleted_recycle,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                        DeleteMode::Permanent => fill(
                            s.dup_deleted_permanent,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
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
                    let s = strings(self.settings.language);
                    let msg = if self.ai_items.is_empty() {
                        s.ai_scan_none.to_string()
                    } else {
                        fill(
                            s.ai_scan_found,
                            &[
                                &self.ai_items.len().to_string(),
                                &format_bytes(total_bytes),
                                &self.ai_selected.len().to_string(),
                            ],
                        )
                    };
                    self.toast = Some((msg, ToastKind::Info));
                }
                WorkerEvent::AppsLoaded(apps) => {
                    self.busy = false;
                    self.uninstall_apps = apps;
                    self.uninstall_loaded = true;
                    let s = strings(self.settings.language);
                    self.toast = Some((
                        fill(
                            s.uninstall_loaded,
                            &[&self.uninstall_apps.len().to_string()],
                        ),
                        ToastKind::Info,
                    ));
                }
                WorkerEvent::ResidualsCleaned { cleaned, failed } => {
                    let s = strings(self.settings.language);
                    let kind = if failed > 0 {
                        ToastKind::Warning
                    } else {
                        ToastKind::Success
                    };
                    self.toast = Some((
                        fill(
                            s.uninstall_residual_done,
                            &[&cleaned.to_string(), &failed.to_string()],
                        ),
                        kind,
                    ));
                }
                WorkerEvent::UninstallWatched { .. } => {
                    // Routed through the dedicated watch channel; ignore here.
                }
                WorkerEvent::OrphansScanned(items) => {
                    self.busy = false;
                    let s = strings(self.settings.language);
                    if items.is_empty() {
                        self.toast = Some((s.orphan_none.to_string(), ToastKind::Success));
                    } else {
                        let stale = items
                            .iter()
                            .filter(|i| i.kind == OrphanKind::StaleEntry)
                            .count();
                        let dirs = items.len() - stale;
                        self.toast = Some((
                            fill(
                                s.orphan_loaded,
                                &[&stale.to_string(), &dirs.to_string()],
                            ),
                            ToastKind::Info,
                        ));
                        // Stale entries are definitely gone -> pre-checked;
                        // heuristic folder matches stay unchecked by default.
                        let selected: HashSet<usize> = items
                            .iter()
                            .enumerate()
                            .filter(|(_, i)| i.kind == OrphanKind::StaleEntry)
                            .map(|(idx, _)| idx)
                            .collect();
                        self.orphan_scan = Some(OrphanScanState { items, selected });
                    }
                }
                WorkerEvent::OrphansCleaned(summary) => {
                    self.busy = false;
                    let s = strings(self.settings.language);
                    let bad = summary.dirs_failed + summary.reg_failed;
                    self.toast = Some((
                        fill(
                            s.orphan_clean_done,
                            &[
                                &summary.dirs_cleaned.to_string(),
                                &summary.dirs_failed.to_string(),
                                &summary.reg_cleaned.to_string(),
                                &summary.reg_failed.to_string(),
                            ],
                        ),
                        if bad > 0 { ToastKind::Warning } else { ToastKind::Success },
                    ));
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

                    let s = strings(self.settings.language);
                    let msg = match mode {
                        DeleteMode::RecycleBin => fill(
                            s.ai_cleaned_recycle,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
                        ),
                        DeleteMode::Permanent => fill(
                            s.ai_cleaned_permanent,
                            &[
                                &summary.deleted_count.to_string(),
                                &format_bytes(summary.freed_bytes),
                                &summary.failed_count.to_string(),
                            ],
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
                WorkerEvent::TweaksChecked { states, silent } => {
                    self.tweak_states = states.into_iter().collect();
                    if !silent {
                        let s = strings(self.settings.language);
                        let msg = fill(
                            s.tweaks_checked,
                            &[&self.tweak_states.len().to_string()],
                        );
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
                    let s = strings(self.settings.language);
                    let mut note = fill(
                        s.tweaks_done,
                        &[&applied.to_string(), &reset.to_string()],
                    );
                    if failed > 0 {
                        note.push_str(&fill(s.tweaks_failed, &[&failed.to_string()]));
                    }
                    if needs_explorer {
                        note.push_str(s.tweaks_explorer);
                    } else if needs_reboot {
                        note.push_str(s.tweaks_reboot);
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
                    let s = strings(self.settings.language);
                    let msg = if self.reg_issues.is_empty() {
                        s.reg_scan_none.to_string()
                    } else {
                        fill(
                            s.reg_scan_found,
                            &[
                                &self.reg_issues.len().to_string(),
                                &self.reg_selected.len().to_string(),
                            ],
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
                        let s = strings(self.settings.language);
                        self.toast = Some((s.reg_backup_failed.to_string(), ToastKind::Warning));
                    } else {
                        if summary.deleted_count > 0 {
                            self.settings.record_clean(0, summary.deleted_count);
                        }
                        let removed: HashSet<String> = cleaned_ids.into_iter().collect();
                        self.reg_issues.retain(|i| !removed.contains(&i.id));
                        self.reg_selected.retain(|id| !removed.contains(id));

                        let s = strings(self.settings.language);
                        let mut msg = fill(s.reg_clean_done, &[&summary.deleted_count.to_string()]);
                        if summary.failed_count > 0 {
                            msg.push_str(&fill(
                                s.reg_clean_failed,
                                &[&summary.failed_count.to_string()],
                            ));
                        }
                        if summary.backup_path.is_some() {
                            msg.push_str(s.reg_backup_saved);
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
                        let s = strings(self.settings.language);
                        let mut msg = fill(
                            s.disk_done,
                            &[
                                &root.path.display().to_string(),
                                &format_bytes(root.size),
                                &root.file_count.to_string(),
                                &root.dir_count.to_string(),
                            ],
                        );
                        self.disk_tree = Some(root);
                        let skipped = take_skipped_dir_count();
                        if skipped > 0 {
                            msg.push_str(&fill(s.disk_skipped, &[&skipped.to_string()]));
                        }
                        self.toast = Some((
                            msg,
                            if skipped > 0 { ToastKind::Warning } else { ToastKind::Success },
                        ));
                    } else {
                        let s = strings(self.settings.language);
                        self.toast = Some((s.disk_cancelled.to_string(), ToastKind::Warning));
                    }
                }
            }
        }
    }

    // --- 1. Merged Frameless Titlebar (Single unified bar, Reference UI!) ----

    fn render_merged_titlebar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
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
                            s.btn_close,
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
                            s.win_maximize,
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
                            s.win_minimize,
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
                            s.nav_settings,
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
                            s.nav_custom,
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
                            (VecIcon::Sun, s.theme_light, ThemeMode::Light)
                        } else {
                            (VecIcon::Moon, s.theme_dark, ThemeMode::Dark)
                        };
                        if icon_button(ui, pal, theme_icon, false, false, theme_tip).clicked() {
                            self.settings.theme = next_mode;
                            let _ = self.settings.save();
                            apply_theme(ctx, next_mode);
                        }

                        if compact_pill_button(ui, pal, s.lang_label, false).clicked() {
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
        let s = strings(self.settings.language);

        let (headline, sub_left, sub_right, cta_icon, cta_label, cta_action) = match self.tab {
            ActiveTab::Cleaner => {
                if self.cleaner_filter == CleanerFilter::AiCaches {
                    let total: u64 = self.ai_items.iter().map(|i| i.size).sum();
                    let sel_bytes: u64 = self
                        .ai_items
                        .iter()
                        .filter(|i| self.ai_selected.contains(&i.id))
                        .map(|i| i.size)
                        .sum();
                    if self.busy {
                        (
                            s.hdr_ai_busy.to_string(),
                            fill(s.hdr_ai_dirs, &[&self.ai_project_roots.len().to_string()]),
                            String::new(),
                            Some(VecIcon::Ban),
                            s.btn_cancel.to_string(),
                            0u8,
                        )
                    } else if !self.ai_selected.is_empty() {
                        (
                            format!("{} {}", s.hdr_ai_label, format_bytes(total)),
                            fill(s.hdr_ai_detected, &[&self.ai_items.len().to_string()]),
                            fill(s.hdr_ai_selected, &[&format_bytes(sel_bytes)]),
                            Some(VecIcon::Trash),
                            fill(s.cta_delete_count, &[&self.ai_selected.len().to_string()]),
                            11u8,
                        )
                    } else {
                        (
                            format!("{} {}", s.hdr_ai_label, format_bytes(total)),
                            fill(s.hdr_ai_detected, &[&self.ai_items.len().to_string()]),
                            fill(s.hdr_ai_selected, &[&format_bytes(sel_bytes)]),
                            None,
                            s.ai_btn_rescan.to_string(),
                            4u8,
                        )
                    }
                } else {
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
                        (s.hdr_clean_busy_sys, s.hdr_clean_busy_sys_sub)
                    } else {
                        (s.hdr_clean_busy, s.hdr_clean_busy_sub)
                    };
                    (
                        hl.to_string(),
                        fill(s.hdr_selected_rules, &[&self.selected_entries.len().to_string()]),
                        sub_r.to_string(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if !self.scan_results.is_empty() {
                    (
                        format!("{} {}", s.hdr_reclaimable, format_bytes(reclaim)),
                        fill(s.hdr_hits, &[&self.scan_results.len().to_string()]),
                        fill(s.hdr_files, &[&files.to_string()]),
                        Some(VecIcon::Trash),
                        s.btn_clean_now.to_string(),
                        1u8,
                    )
                } else {
                    (
                        fill(s.hdr_rules_detected, &[&self.entries.len().to_string()]),
                        fill(s.hdr_selected_count, &[&self.selected_entries.len().to_string()]),
                        fill(s.hdr_rules_total, &[&self.total_parsed_rules.to_string()]),
                        None,
                        s.btn_scan_now.to_string(),
                        2u8,
                    )
                }
                }
            }
            ActiveTab::Duplicates => {
                let reclaim: u64 = self.dup_groups.iter().map(|g| g.reclaimable_bytes).sum();
                if self.busy {
                    (
                        s.hdr_dup_busy.to_string(),
                        fill(s.hdr_dup_dirs, &[&self.dup_options.roots.len().to_string()]),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if !self.dup_groups.is_empty() && !self.dup_selected.is_empty() {
                    (
                        fill(
                            s.hdr_dup_groups,
                            &[&self.dup_groups.len().to_string(), &format_bytes(reclaim)],
                        ),
                        fill(s.hdr_dup_selected, &[&self.dup_selected.len().to_string()]),
                        s.hdr_dup_delete_hint.to_string(),
                        Some(VecIcon::Trash),
                        fill(s.cta_delete_count, &[&self.dup_selected.len().to_string()]),
                        10u8,
                    )
                } else if !self.dup_groups.is_empty() {
                    (
                        fill(
                            s.hdr_dup_groups,
                            &[&self.dup_groups.len().to_string(), &format_bytes(reclaim)],
                        ),
                        s.hdr_dup_nothing_selected.to_string(),
                        s.hdr_dup_select_hint.to_string(),
                        None,
                        s.dup_btn_rescan.to_string(),
                        3u8,
                    )
                } else {
                    (
                        s.hdr_dup_find.to_string(),
                        fill(s.hdr_dup_dirs_pending, &[&self.dup_options.roots.len().to_string()]),
                        s.hdr_dup_match.to_string(),
                        None,
                        s.btn_find_now.to_string(),
                        3u8,
                    )
                }
            }
            ActiveTab::Uninstall => {
                if self.busy {
                    (
                        s.hdr_uninstall_busy.to_string(),
                        String::new(),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if !self.uninstall_selected.is_empty() {
                    (
                        fill(
                            s.hdr_uninstall_count,
                            &[&self.uninstall_apps.len().to_string()],
                        ),
                        fill(
                            s.hdr_uninstall_selected,
                            &[&self.uninstall_selected.len().to_string()],
                        ),
                        s.hdr_uninstall_scope.to_string(),
                        Some(VecIcon::AppRemove),
                        fill(
                            s.cta_uninstall_count,
                            &[&self.uninstall_selected.len().to_string()],
                        ),
                        12u8,
                    )
                } else if self.uninstall_loaded {
                    (
                        fill(
                            s.hdr_uninstall_count,
                            &[&self.uninstall_apps.len().to_string()],
                        ),
                        s.uninstall_need_selection.to_string(),
                        s.hdr_uninstall_scope.to_string(),
                        None,
                        s.btn_uninstall_refresh.to_string(),
                        4u8,
                    )
                } else {
                    (
                        s.hdr_uninstall_title.to_string(),
                        s.hdr_uninstall_scope.to_string(),
                        String::new(),
                        None,
                        s.btn_uninstall_scan.to_string(),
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
                if self.busy {
                    (
                        s.hdr_tweaks_busy.to_string(),
                        fill(s.hdr_selected_count, &[&self.tweak_selected.len().to_string()]),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else {
                    (
                        fill(s.hdr_tweaks_applied, &[&applied.to_string(), &total.to_string()]),
                        fill(s.hdr_selected_count, &[&self.tweak_selected.len().to_string()]),
                        s.hdr_tweaks_reversible.to_string(),
                        None,
                        s.btn_check.to_string(),
                        5u8,
                    )
                }
            }
            ActiveTab::Registry => {
                let total = self.reg_issues.len();
                let selected = self.reg_selected.len();
                if self.busy {
                    (
                        s.hdr_reg_busy.to_string(),
                        s.hdr_reg_busy_sub.to_string(),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if total > 0 && selected > 0 {
                    (
                        fill(s.hdr_reg_found, &[&total.to_string()]),
                        fill(s.hdr_reg_selected, &[&selected.to_string()]),
                        s.hdr_reg_backup_hint.to_string(),
                        Some(VecIcon::Trash),
                        s.btn_clean_selected.to_string(),
                        7u8,
                    )
                } else {
                    (
                        s.hdr_reg_title.to_string(),
                        s.hdr_reg_scope.to_string(),
                        if total > 0 {
                            fill(s.hdr_reg_total, &[&total.to_string()])
                        } else {
                            String::new()
                        },
                        None,
                        s.btn_scan_registry.to_string(),
                        6u8,
                    )
                }
            }
            ActiveTab::Disk => {
                if self.busy {
                    let files = self.disk_progress_files.load(Ordering::Relaxed);
                    let bytes = self.disk_progress_bytes.load(Ordering::Relaxed);
                    (
                        fill(s.hdr_disk_busy, &[&self.disk_target.display().to_string()]),
                        fill(s.hdr_disk_scanned, &[&files.to_string()]),
                        format_bytes(bytes),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if let Some(tree) = &self.disk_tree {
                    let cur = tree.resolve_by_indices(&self.disk_nav_path);
                    (
                        format!("{} · {}", cur.name, format_bytes(cur.size)),
                        fill(s.hdr_disk_dirs, &[&cur.dir_count.to_string()]),
                        fill(s.hdr_files, &[&cur.file_count.to_string()]),
                        None,
                        s.disk_btn_rescan.to_string(),
                        8u8,
                    )
                } else {
                    (
                        s.hdr_disk_title.to_string(),
                        self.disk_target.display().to_string(),
                        s.hdr_disk_sort.to_string(),
                        None,
                        s.btn_analyze.to_string(),
                        8u8,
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

                        let total = self.progress_total.load(Ordering::Relaxed);
                        if self.busy && total > 0 {
                            let done = self.progress_done.load(Ordering::Relaxed).min(total);
                            ui.add_space(3.0);
                            ui.add(
                                egui::ProgressBar::new(done as f32 / total as f32)
                                    .desired_width(240.0)
                                    .desired_height(10.0)
                                    .text(
                                        egui::RichText::new(format!("{done} / {total}")).size(10.5),
                                    ),
                            );
                        }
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
                                7 => self.request_clean_registry(),
                                8 => self.start_analyze_disk(),
                                10 => {
                                    let paths: Vec<PathBuf> =
                                        self.dup_selected.iter().cloned().collect();
                                    let bytes: u64 = self
                                        .dup_groups
                                        .iter()
                                        .flat_map(|g| g.files.iter())
                                        .filter(|f| self.dup_selected.contains(&f.path))
                                        .map(|f| f.size)
                                        .sum();
                                    self.confirm_modal =
                                        Some(ConfirmAction::DeleteDuplicates(paths, bytes));
                                }
                                11 => {
                                    let items: Vec<AiCacheItem> = self
                                        .ai_items
                                        .iter()
                                        .filter(|i| self.ai_selected.contains(&i.id))
                                        .cloned()
                                        .collect();
                                    let bytes: u64 = items.iter().map(|i| i.size).sum();
                                    self.confirm_modal =
                                        Some(ConfirmAction::DeleteAiCache(items, bytes));
                                }
                                12 => {
                                    let apps: Vec<InstalledApp> = self
                                        .uninstall_apps
                                        .iter()
                                        .filter(|a| self.uninstall_selected.contains(&a.id))
                                        .cloned()
                                        .collect();
                                    self.confirm_modal = Some(ConfirmAction::Uninstall(apps));
                                }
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
        let s = strings(self.settings.language);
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
                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                let tabs = [
                    (ActiveTab::Cleaner, VecIcon::Shield, s.nav_clean),
                    (ActiveTab::Duplicates, VecIcon::Layers, s.nav_dups),
                    (ActiveTab::Uninstall, VecIcon::AppRemove, s.nav_uninstall),
                    (ActiveTab::Disk, VecIcon::Folder, s.nav_disk),
                    (ActiveTab::Registry, VecIcon::FileDoc, s.nav_registry),
                    (ActiveTab::Tweaks, VecIcon::Wrench, s.nav_tweaks),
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
                                    if t == ActiveTab::Uninstall && !self.uninstall_loaded && !self.busy {
                                        self.load_installed_apps();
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

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let opts = [
                        (CleanerFilter::DefaultClean, s.clean_filter_default),
                        (CleanerFilter::AiCaches, s.clean_filter_ai),
                        (CleanerFilter::CustomSelect, s.clean_filter_select),
                        (CleanerFilter::ChineseApps, s.clean_filter_cn),
                        (CleanerFilter::SystemBrowser, s.clean_filter_system),
                        (CleanerFilter::ScanResults, s.clean_filter_results),
                    ];
                    segmented_pills(ui, pal, &mut self.cleaner_filter, &opts);
                });
            });
        draw_hairline(ui, pal);

        // The AI & Dev cache filter shows a dedicated view (merged from the old
        // standalone AI Cache tab); the regular entry list is not used there.
        if self.cleaner_filter == CleanerFilter::AiCaches {
            self.render_ai_cache_view(ui, pal);
            return;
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
                    CleanerFilter::AiCaches => false,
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
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let heading = if self.cleaner_filter == CleanerFilter::ScanResults {
                        format!("{} ({})", s.cleaner_heading_results, count_shown)
                    } else {
                        format!("{} ({})", s.cleaner_heading_entries, count_shown)
                    };
                    ui.label(egui::RichText::new(heading).size(13.5).strong());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.cleaner_filter != CleanerFilter::ScanResults {
                            let all_selected = !filtered_indices.is_empty()
                                && filtered_indices
                                    .iter()
                                    .all(|&i| self.selected_entries.contains(&self.entries[i].name));
                            let sel_label = if all_selected { s.select_none } else { s.select_all };
                            if compact_pill_button(ui, pal, sel_label, false).clicked()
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

                    });
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.cleaner_filter == CleanerFilter::ScanResults {
                if self.scan_results.is_empty() {
                    render_empty_state(ui, pal, s.cleaner_empty_scan);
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
                        &fill(s.clean_hit_files, &[&r.files.len().to_string()]),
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
                                    egui::RichText::new(fill(
                                        s.clean_entry_selected,
                                        &[&checked_count.to_string(), &r.files.len().to_string()],
                                    ))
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
                                    if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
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
                                            egui::RichText::new(fill(
                                                s.clean_more_hidden,
                                                &[&(r.files.len() - limit).to_string()],
                                            ))
                                            .small()
                                            .color(pal.text_muted),
                                        );
                                        if compact_pill_button(ui, pal, s.btn_load_more, false)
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
                    render_empty_state(ui, pal, s.cleaner_empty_filter);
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
                        s.tag_warn.into()
                    } else if selected {
                        s.tag_selected.into()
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
                let opts = [
                    (DupFilter::All, s.dup_filter_all),
                    (DupFilter::SameContent, s.dup_filter_same_content),
                    (DupFilter::SameName, s.dup_filter_same_name),
                    (DupFilter::Numbered, s.dup_filter_numbered),
                ];
                segmented_pills(ui, pal, &mut self.dup_filter, &opts);
            });
        draw_hairline(ui, pal);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if compact_pill_button(ui, pal, s.btn_add_folder, false).clicked() {
                        self.pick_folder_sync(FolderPickTarget::Duplicates);
                    }

                    if compact_pill_button(ui, pal, s.dup_smart_select, false).clicked() {
                        self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    }

                    if !self.dup_groups.is_empty()
                        && compact_pill_button(ui, pal, s.dup_btn_rescan, false).clicked()
                        && !self.busy
                    {
                        self.start_scan_duplicates();
                    }
                });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.dup_path_input)
                            .desired_width(input_w)
                            .hint_text(s.dup_path_hint),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(ui, pal, s.btn_add, false).clicked() || enter {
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
                                    fill(s.path_not_found, &[raw]),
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
                    &fill(s.dup_copies, &[&g.files.len().to_string()]),
                    &format_bytes(g.reclaimable_bytes),
                    pal.green,
                );
                if resp.clicked() {
                    self.expanded_dup_group = if expanded { None } else { Some(g.id.clone()) };
                }

                if expanded {
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .stroke(Stroke::new(1.0_f32, pal.border_light))
                        .rounding(Rounding::same(8.0))
                        .outer_margin(Margin::symmetric(10.0, 4.0))
                        .inner_margin(Margin::symmetric(12.0, 6.0))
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
                                if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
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

    // --- Tab 3: AI & Build Cache Body ----------------------------------------

    fn render_ai_cache_view(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if compact_pill_button(ui, pal, s.ai_add_project, false).clicked() {
                        self.pick_folder_sync(FolderPickTarget::AiProject);
                    }

                    if !self.ai_items.is_empty()
                        && compact_pill_button(ui, pal, s.ai_btn_rescan, false).clicked()
                        && !self.busy
                    {
                        self.start_scan_ai_cache();
                    }
                });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.ai_path_input)
                            .desired_width(input_w)
                            .hint_text(s.ai_path_hint),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(ui, pal, s.btn_add, false).clicked() || enter {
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
                                    fill(s.path_not_found, &[raw]),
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
                    query.is_empty()
                        || i.display_name(lang).to_lowercase().contains(&query)
                        || i.display_desc(lang).to_lowercase().contains(&query)
                })
                .collect();

            if visible.is_empty() {
                render_empty_state(ui, pal, s.ai_empty_hint);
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
                let count_tag = fill(s.count_items, &[&items.len().to_string()]);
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
                        .stroke(Stroke::new(1.0_f32, pal.border_light))
                        .rounding(Rounding::same(8.0))
                        .outer_margin(Margin::symmetric(10.0, 4.0))
                        .inner_margin(Margin::symmetric(12.0, 6.0))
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
                                if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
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

    // --- Software Uninstaller Body -------------------------------------------

    fn render_uninstall_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let s = strings(self.settings.language);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let opts = [
                        (UninstallFilter::All, s.uninstall_filter_all),
                        (UninstallFilter::Apps, s.uninstall_filter_apps),
                        (UninstallFilter::Updates, s.uninstall_filter_updates),
                    ];
                    segmented_pills(ui, pal, &mut self.uninstall_filter, &opts);
                });

                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    let label = if self.uninstall_loaded {
                        s.btn_uninstall_refresh
                    } else {
                        s.btn_uninstall_scan
                    };
                    if compact_pill_button(ui, pal, label, false).clicked() && !self.busy {
                        self.load_installed_apps();
                    }
                    if self.uninstall_loaded
                        && compact_pill_button(ui, pal, s.uninstall_residual_scan, false)
                            .clicked()
                        && !self.busy
                    {
                        let picked: Vec<InstalledApp> = self
                            .uninstall_apps
                            .iter()
                            .filter(|a| self.uninstall_selected.contains(&a.id))
                            .cloned()
                            .collect();
                        if picked.is_empty() {
                            self.toast = Some((
                                s.uninstall_need_selection.to_string(),
                                ToastKind::Info,
                            ));
                        } else {
                            self.scan_residuals_for(picked);
                        }
                    }
                    if compact_pill_button(ui, pal, s.orphan_scan_btn, false).clicked()
                        && !self.busy
                    {
                        self.start_orphan_scan();
                    }
                });
            });
        draw_hairline(ui, pal);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let count = self.uninstall_apps.len();
                    ui.label(
                        egui::RichText::new(fill(
                            s.uninstall_heading,
                            &[&count.to_string()],
                        ))
                        .size(13.5)
                        .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let visible_ids: Vec<String> = self
                            .uninstall_apps
                            .iter()
                            .filter(|a| self.uninstall_filter_matches(a))
                            .filter(|a| self.uninstall_query_matches(a))
                            .map(|a| a.id.clone())
                            .collect();
                        let all_selected = !visible_ids.is_empty()
                            && visible_ids
                                .iter()
                                .all(|id| self.uninstall_selected.contains(id));
                        let sel_label = if all_selected { s.select_none } else { s.select_all };
                        if compact_pill_button(ui, pal, sel_label, false).clicked() {
                            if all_selected {
                                for id in &visible_ids {
                                    self.uninstall_selected.remove(id);
                                }
                            } else {
                                for id in visible_ids {
                                    self.uninstall_selected.insert(id);
                                }
                            }
                        }
                    });
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.uninstall_search_placeholder);

        let visible: Vec<&InstalledApp> = self
            .uninstall_apps
            .iter()
            .filter(|a| self.uninstall_filter_matches(a) && self.uninstall_query_matches(a))
            .collect();

        egui::ScrollArea::vertical().show(ui, |ui| {
            if visible.is_empty() {
                if self.uninstall_apps.is_empty() {
                    render_empty_state(ui, pal, s.uninstall_empty_hint);
                } else {
                    render_empty_state(ui, pal, s.uninstall_empty_none);
                }
                return;
            }

            for app in visible {
                let selected = self.uninstall_selected.contains(&app.id);
                let (tag_code, tag_col) = if app.is_update {
                    ("UPD", pal.orange)
                } else {
                    ("APP", pal.purple)
                };
                let pill = if app.has_uninstall_command() {
                    app.scope.badge().to_string()
                } else {
                    s.uninstall_no_command.to_string()
                };
                let (metric, metric_col) = match app.reported_size() {
                    Some(b) => (format_bytes(b), pal.text_secondary),
                    None if app.has_uninstall_command() => ("\u{2014}".to_string(), pal.text_muted),
                    None => (s.uninstall_no_command.to_string(), pal.text_muted),
                };
                let title = if app.version.is_empty() {
                    app.name.clone()
                } else {
                    format!("{}  {}", app.name, app.version)
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    selected,
                    true,
                    tag_code,
                    tag_col,
                    &title,
                    &pill,
                    &metric,
                    metric_col,
                );
                if resp.clicked() {
                    if selected {
                        self.uninstall_selected.remove(&app.id);
                    } else {
                        self.uninstall_selected.insert(app.id.clone());
                    }
                }
                if !app.publisher.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(58.0);
                        ui.label(
                            egui::RichText::new(&app.publisher)
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                }
            }
        });
    }

    fn uninstall_filter_matches(&self, app: &InstalledApp) -> bool {
        match self.uninstall_filter {
            UninstallFilter::All => true,
            UninstallFilter::Apps => !app.is_update,
            UninstallFilter::Updates => app.is_update,
        }
    }

    fn uninstall_query_matches(&self, app: &InstalledApp) -> bool {
        let query = self.search_query.to_lowercase();
        query.is_empty()
            || app.name.to_lowercase().contains(&query)
            || app.publisher.to_lowercase().contains(&query)
            || app.version.to_lowercase().contains(&query)
    }

    // --- Tab 4: Tweaks Body --------------------------------------------------

    fn render_tweaks_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts = [
                    (TweakFilter::All, s.tweaks_filter_all),
                    (TweakFilter::Open, s.tweaks_open),
                    (TweakFilter::Applied, s.tweaks_applied),
                ];
                segmented_pills(ui, pal, &mut self.tweak_filter, &opts);
            });
        draw_hairline(ui, pal);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if compact_pill_button(
                        ui,
                        pal,
                        s.tweaks_btn_apply,
                        !self.tweak_selected.is_empty(),
                    )
                    .clicked() && !self.busy
                    {
                        self.start_tweak_action(true);
                    }
                    if compact_pill_button(ui, pal, s.tweaks_btn_reset, false).clicked()
                        && !self.busy
                    {
                        self.start_tweak_action(false);
                    }
                    if compact_pill_button(ui, pal, s.tweaks_btn_explorer, false).clicked() {
                        let _ = TweakDatabase::restart_explorer();
                    }
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        let mut shown = 0usize;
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
                shown += 1;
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
            if shown == 0 {
                render_empty_state(ui, pal, s.tweaks_empty_hint);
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
                    let filter_opts = [(false, s.disk_filter_all), (true, s.disk_filter_dirs)];
                    segmented_pills(ui, pal, &mut self.disk_only_dirs, &filter_opts);

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if !self.disk_nav_path.is_empty()
                            && action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Back, pal.text_primary)),
                                s.btn_up,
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
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let drives = self.disk_drives.clone();
                    for drv in drives {
                        let active = self.disk_target == drv;
                        let lbl = drv.to_string_lossy().to_string();
                        if compact_pill_button(ui, pal, &lbl, active).clicked() && !self.busy {
                            self.disk_target = drv;
                            self.start_analyze_disk();
                        }
                    }

                    if compact_pill_button(ui, pal, s.btn_add_folder, false).clicked() {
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
                                s.disk_hint_subdirs
                            } else {
                                s.disk_hint_nosub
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
                        s.disk_empty_busy
                    } else {
                        s.disk_empty_hint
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
                    render_empty_state(ui, pal, s.disk_empty_dir);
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
                    if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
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
                            .size(12.8)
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
        let s = strings(lang);

        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                let opts: &[(RegFilter, &str)] = &[
                    (RegFilter::All, s.reg_filter_all),
                    (RegFilter::Orphaned, s.reg_filter_orphaned),
                    (RegFilter::StartupUninstall, s.reg_filter_startup),
                    (RegFilter::History, s.reg_filter_history),
                ];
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
                        egui::RichText::new(format!("{} ({})", s.reg_items_heading, filtered.len()))
                            .size(13.5)
                        .strong()
                        .color(pal.text_primary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let all_selected = !filtered.is_empty()
                            && filtered.iter().all(|i| self.reg_selected.contains(&i.id));
                        if compact_pill_button(
                            ui,
                            pal,
                            if all_selected { s.select_none } else { s.select_all },
                            false,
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

                    });
                });
            });
        draw_hairline(ui, pal);

        self.render_search_bar(ui, pal, s.reg_search_placeholder);

        egui::ScrollArea::vertical()
            .id_salt("registry_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    let msg = if self.busy {
                        s.reg_empty_scanning
                    } else if self.reg_scanned_once {
                        s.reg_empty_none
                    } else {
                        s.reg_empty_hint
                    };
                    render_empty_state(ui, pal, &msg);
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
                        RegIssueKind::InvalidCompat => pal.teal,
                        RegIssueKind::InvalidSharedDll => pal.amber,
                        RegIssueKind::InvalidFirewallRule => pal.accent,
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
                            s.btn_back,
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
                                        self.toast = Some((s.custom_saved.to_string(), ToastKind::Success));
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
                            s.btn_back,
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
                                        if let Some(p) = pick_ini_file_windows_sta(s.settings_pick_db) {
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
                                        &format!("{} ({})", s.settings_remove_selected, sel_ex_count),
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
                                    .hint_text(s.settings_exclusion_hint),
                            );
                            if compact_pill_button(ui, pal, s.btn_add, true).clicked() {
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
                                                            let items_lbl =
                                                                fill(s.count_items, &[&h.items_removed.to_string()]);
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

    // --- Residual Cleanup Modal (after uninstalling) --------------------------

    fn render_residual_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(scan) = self.residual_scan.as_mut() else {
            return;
        };
        let s = strings(self.settings.language);

        let mut open = true;
        let mut close = false;
        let mut clean = false;

        egui::Window::new(s.uninstall_residual_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(480.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.uninstall_watch_note).color(pal.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (i, item) in scan.items.iter().enumerate() {
                            let mut checked = scan.selected.contains(&i);
                            let (path_label, reason) = match &item.kind {
                                ResidualKind::Directory(p) => {
                                    let reason = match item.reason.as_str() {
                                        "install" => s.uninstall_reason_dir,
                                        "cache" => s.uninstall_reason_cache,
                                        _ => "",
                                    };
                                    (truncate_middle(&p.to_string_lossy(), 52), reason)
                                }
                                ResidualKind::RegistryKey(k) => {
                                    (k.clone(), s.uninstall_reason_registry)
                                }
                            };
                            let row = if reason.is_empty() {
                                path_label
                            } else {
                                format!("{}  ·  {}", path_label, reason)
                            };
                            if vector_checkbox_row(ui, pal, &mut checked, &row) {
                                if checked {
                                    scan.selected.insert(i);
                                } else {
                                    scan.selected.remove(&i);
                                }
                            }
                        }
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if primary_cta_button(
                        ui,
                        pal,
                        Some(VecIcon::Trash),
                        s.uninstall_residual_clean,
                        !scan.selected.is_empty(),
                    )
                    .clicked()
                    {
                        clean = true;
                    }
                    if compact_pill_button(ui, pal, s.uninstall_back_to_list, false).clicked() {
                        close = true;
                    }
                });
            });

        if clean {
            self.start_clean_residuals();
        } else if !open || close {
            self.residual_scan = None;
        }
    }

    // --- Orphan Scan Modal (system-wide leftover detection) -------------------

    fn render_orphan_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(scan) = self.orphan_scan.as_mut() else {
            return;
        };
        let s = strings(self.settings.language);

        let mut open = true;
        let mut close = false;
        let mut clean = false;

        egui::Window::new(s.orphan_modal_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(520.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.orphan_modal_note).color(pal.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                egui::ScrollArea::vertical()
                    .max_height(340.0)
                    .show(ui, |ui| {
                        let stale_count = scan
                            .items
                            .iter()
                            .filter(|i| i.kind == OrphanKind::StaleEntry)
                            .count();
                        let dir_count = scan.items.len() - stale_count;

                        if stale_count > 0 {
                            ui.add_space(2.0);
                            ui.label(
                                egui::RichText::new(fill(
                                    s.orphan_section_stale,
                                    &[&stale_count.to_string()],
                                ))
                                .size(13.0)
                                .strong(),
                            );
                        }
                        for (i, item) in scan.items.iter().enumerate() {
                            if item.kind != OrphanKind::StaleEntry {
                                continue;
                            }
                            let mut checked = scan.selected.contains(&i);
                            let row = format!(
                                "{}  ·  {} ({})",
                                item.label,
                                truncate_middle(&item.detail, 56),
                                s.orphan_missing_note
                            );
                            if vector_checkbox_row(ui, pal, &mut checked, &row) {
                                if checked {
                                    scan.selected.insert(i);
                                } else {
                                    scan.selected.remove(&i);
                                }
                            }
                        }

                        if dir_count > 0 {
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(fill(
                                    s.orphan_section_dirs,
                                    &[&dir_count.to_string()],
                                ))
                                .size(13.0)
                                .strong(),
                            );
                        }
                        for (i, item) in scan.items.iter().enumerate() {
                            if item.kind != OrphanKind::OrphanDir {
                                continue;
                            }
                            let mut checked = scan.selected.contains(&i);
                            let row = truncate_middle(&item.detail, 64);
                            if vector_checkbox_row(ui, pal, &mut checked, &row) {
                                if checked {
                                    scan.selected.insert(i);
                                } else {
                                    scan.selected.remove(&i);
                                }
                            }
                        }
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if primary_cta_button(
                        ui,
                        pal,
                        Some(VecIcon::Trash),
                        s.orphan_clean_btn,
                        !scan.selected.is_empty(),
                    )
                    .clicked()
                    {
                        clean = true;
                    }
                    if compact_pill_button(ui, pal, s.orphan_close_btn, false).clicked() {
                        close = true;
                    }
                });
            });

        if clean {
            self.start_clean_orphans();
        } else if !open || close {
            self.orphan_scan = None;
        }
    }

    fn render_confirm_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(action) = self.confirm_modal.clone() else {
            return;
        };
        let lang = self.settings.language;
        let s = strings(lang);

        if let ConfirmAction::CloseLockingApps { apps, scans } = action {
            let mut open = true;
            let title = s.modal_locking_title;
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(s.modal_locking_body).color(pal.text_secondary),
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
                        if primary_cta_button(ui, pal, None, s.modal_close_apps, true).clicked() {
                            self.confirm_modal = None;
                            self.start_clean_with_scans(scans.clone(), Some(apps.clone()));
                        }
                        if action_pill_button(
                            ui,
                            pal,
                            None,
                            s.modal_clean_anyway,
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
            let title = s.modal_elevate_title;
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(360.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(fill(
                                s.modal_elevate_body,
                                &[&denied_count.to_string()],
                            ))
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(ui, pal, None, s.modal_elevate_cta, true).clicked() {
                            self.confirm_modal = None;
                            if relaunch_as_admin() {
                                ctx.send_viewport_cmd(ViewportCommand::Close);
                            }
                        }
                        if compact_pill_button(ui, pal, s.btn_later, false).clicked() {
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
            let title = s.modal_reg_title;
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
                    let msg = fill(s.modal_reg_body, &[&issues.len().to_string()]);
                    ui.add(egui::Label::new(egui::RichText::new(msg).color(pal.text_secondary)).wrap());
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
                            s.btn_clean,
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

        if let ConfirmAction::Uninstall(apps) = action {
            let mut open = true;
            let title = s.modal_uninstall_title;
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_min_width(420.0);
                    let names: Vec<&str> = apps.iter().map(|a| a.name.as_str()).collect();
                    let msg = fill(
                        s.modal_uninstall_body,
                        &[&apps.len().to_string(), &names.join("\n")],
                    );
                    ui.add(egui::Label::new(egui::RichText::new(msg).color(pal.text_secondary)).wrap());
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(s.uninstall_watch_note)
                                .small()
                                .color(pal.text_muted),
                        )
                        .wrap(),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(
                            ui,
                            pal,
                            Some(VecIcon::AppRemove),
                            s.btn_uninstall_launch,
                            true,
                        )
                        .clicked()
                        {
                            self.confirm_modal = None;
                            self.launch_uninstallers(&apps);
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
            ConfirmAction::DeleteDuplicates(p, b) => (p.len(), *b),
            ConfirmAction::DeleteAiCache(i, b) => (i.len(), *b),
            ConfirmAction::CloseLockingApps { .. }
            | ConfirmAction::ElevateForClean(_)
            | ConfirmAction::CleanRegistry(_)
            | ConfirmAction::Uninstall(_) => unreachable!(),
        };

        let title = s.modal_delete_title.to_string();

        let mut open = true;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                let msg = fill(
                    s.modal_delete_body,
                    &[&count.to_string(), &format_bytes(bytes)],
                );
                ui.add(egui::Label::new(egui::RichText::new(msg).color(pal.text_secondary)).wrap());
                ui.add_space(12.0);
                let (recycle_label, perm_label) = match &action {
                    ConfirmAction::DeleteAiCache(..) => (s.ai_btn_recycle, s.ai_btn_permanent),
                    _ => (s.dup_btn_recycle, s.dup_btn_permanent),
                };
                ui.horizontal(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.accent)),
                        recycle_label,
                        false,
                        false,
                        true,
                    )
                    .clicked()
                    {
                        match action {
                            ConfirmAction::DeleteDuplicates(ref paths, _) => {
                                self.start_delete_duplicates(paths.clone(), DeleteMode::RecycleBin);
                            }
                            ConfirmAction::DeleteAiCache(ref items, _) => {
                                self.start_clean_ai_cache(items.clone(), DeleteMode::RecycleBin);
                            }
                            _ => {}
                        }
                        self.confirm_modal = None;
                    }
                    if action_pill_button(
                        ui,
                        pal,
                        Some((VecIcon::Trash, pal.red)),
                        perm_label,
                        false,
                        true,
                        true,
                    )
                    .clicked()
                    {
                        match action {
                            ConfirmAction::DeleteDuplicates(ref paths, _) => {
                                self.start_delete_duplicates(paths.clone(), DeleteMode::Permanent);
                            }
                            ConfirmAction::DeleteAiCache(ref items, _) => {
                                self.start_clean_ai_cache(items.clone(), DeleteMode::Permanent);
                            }
                            _ => {}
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
                        let s = strings(self.settings.language);
                        self.toast = Some((
                            fill(s.dup_dropped_added, &[&added.to_string()]),
                            ToastKind::Info,
                        ));
                    }
                }
                ActiveTab::Cleaner if self.cleaner_filter == CleanerFilter::AiCaches => {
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
                    ActiveTab::Cleaner => {
                        if self.cleaner_filter == CleanerFilter::AiCaches {
                            self.render_ai_cache_view(ui, pal);
                        } else {
                            self.render_cleaner_body(ui, pal);
                        }
                    }
                    ActiveTab::Duplicates => self.render_duplicates_body(ui, pal),
                    ActiveTab::Uninstall => self.render_uninstall_body(ui, pal),
                    ActiveTab::Disk => self.render_disk_body(ui, pal),
                    ActiveTab::Registry => self.render_registry_body(ui, pal),
                    ActiveTab::Tweaks => self.render_tweaks_body(ui, pal),
                    ActiveTab::Custom => self.render_custom_view(ui, pal),
                    ActiveTab::Settings => self.render_settings_view(ctx, ui, pal),
                }
            });

        self.render_confirm_modal(ctx, pal);
        self.render_residual_modal(ctx, pal);
        self.render_orphan_modal(ctx, pal);

        if let Some((title, src)) = self.source_modal.clone() {
            let mut open = true;
            let s = strings(self.settings.language);
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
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
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if compact_pill_button(ui, pal, s.btn_close, false).clicked() {
                                self.source_modal = None;
                            }
                        });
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

/// Scans one app's residuals, appending deduplicated items to `out`.
fn collect_residuals(
    app: &InstalledApp,
    out: &mut Vec<ResidualCleanupItem>,
    seen: &mut HashSet<String>,
) {
    for item in scan_residuals(app) {
        let key = match &item.kind {
            ResidualKind::Directory(p) => {
                format!("dir:{}", p.to_string_lossy().to_ascii_lowercase())
            }
            ResidualKind::RegistryKey(k) => format!("reg:{}", k.to_ascii_lowercase()),
        };
        if seen.insert(key) {
            out.push(item);
        }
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
