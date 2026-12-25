#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod helpers;
mod modals;
mod shell;
mod theme;
mod types;
mod view_ai_cache;
mod view_cleaner;
mod view_disk;
mod view_empty_folders;
mod view_large_files;
mod view_migration;
mod view_duplicates;
mod view_overview;
mod view_registry;
mod view_tweaks;
mod view_uninstall;
mod worker;

use eframe::egui::{
    self, Color32, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2, ViewportCommand,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use theme::{
    action_pill_button, apply_theme, build_app_icon, compact_pill_button, draw_brand_badge,
    draw_square_tag, draw_subtle_tag, draw_vec_icon, draw_vector_checkbox, icon_button,
    modal_frame, primary_cta_button, render_list_panel, segmented_pills_inline,
    status_badge, vector_checkbox_row, Palette, VecIcon,
};
use wcleaner_core::ai_cache::{
    clean_ai_cache_items, scan_ai_and_build_caches, AiCacheItem, AiCacheKind,
};
use wcleaner_core::detector::DetectionService;
use wcleaner_core::disk_analyzer::{
    analyze_disk, list_available_drives, take_skipped_dir_count, DiskNode,
};
use wcleaner_core::duplicates::{
    delete_paths, scan_duplicates, smart_select_duplicates, DeleteMode, DeleteSummary,
    DuplicateGroup, DuplicateReason, DuplicateScanOptions,
};
use wcleaner_core::i18n::{fill, strings, Lang};
use wcleaner_core::mft_scan::VolumeScanCapability;
use wcleaner_core::models::{format_bytes, CleanMode, CleanerEntry, ScanResult};
use wcleaner_core::parser::Winapp2Parser;
use wcleaner_core::process_guard::{
    close_locking_apps, close_uninstall_processes, detect_running_locking_apps,
    detect_uninstall_processes, LockingApp, UninstallProcess,
};
use wcleaner_core::quarantine::QuarantineBatchSummary;
use wcleaner_core::reg_cleaner::{
    clean_registry_issues, scan_registry_issues, RegCleanSummary, RegIssue, RegIssueKind,
};
use wcleaner_core::scanner::CleaningService;
use wcleaner_core::settings::{AppSettings, ThemeMode};
use wcleaner_core::tweaks::{localize_tweak_category, TweakDatabase, TweakState};
use wcleaner_core::uninstall::{
    clean_orphans, clean_residuals, launch_uninstaller, list_installed_apps, scan_orphans,
    scan_residuals, InstalledApp, OrphanCleanSummary, OrphanItem, OrphanKind, ResidualCleanupItem,
    ResidualKind,
};
use wcleaner_core::{
    custom_rules_dir, resolve_data_file, EMBEDDED_WINAPP2_INI,
    EMBEDDED_WINAPP_CN_INI,
};

use helpers::*;
use types::*;

pub(crate) struct WCleanerApp {
    tab: ActiveTab,
    last_main_tab: ActiveTab,
    settings: AppSettings,
    search_query: String,

    // Direct multi-category cleaner state (Windows / Browser / App / AI)
    direct_catalog: Vec<wcleaner_core::direct_cleaner::DirectCleanItem>,
    direct_catalog_selected: HashSet<String>,
    direct_results: Vec<wcleaner_core::direct_cleaner::DirectCleanItem>,
    direct_selected_results: HashSet<String>,
    direct_showing_results: bool,
    direct_expanded_id: Option<String>,

    // Cleaner state (legacy fields retained for worker compatibility)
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
    disk_chart_expanded: bool,
    disk_capability: Option<VolumeScanCapability>,
    migration_records: Vec<wcleaner_core::migration::MigrationRecord>,
    migration_restore_id: Option<String>,

    // Migration state
    mig_source_input: String,
    mig_target_input: String,
    mig_precheck: Option<wcleaner_core::migration::PrecheckReport>,
    mig_confirm_open: bool,

    // Tweaks state
    tweak_sub_tab: TweakSubTab,
    tweak_filter: TweakFilter,
    tweak_db: TweakDatabase,
    tweak_states: HashMap<String, TweakState>,
    tweak_selected: HashSet<String>,
    startup_entries: Vec<wcleaner_core::tweaks::StartupEntry>,
    startup_loaded: bool,
    context_menu_entries: Vec<wcleaner_core::tweaks::ContextMenuEntry>,
    context_menu_loaded: bool,
    active_power_high_perf: Option<bool>,
    ssd_trim_enabled: Option<bool>,
    tweak_quick_status_loaded: bool,
    // Network Diagnostics & Repair modal state
    net_modal_open: bool,
    net_busy: bool,
    net_checks: Vec<wcleaner_core::tweaks::NetworkCheckItem>,
    net_rx: Option<Receiver<NetWorkerEvent>>,
    net_disable_proxy: bool,
    net_refresh_arp: bool,
    net_reset_winsock: bool,
    net_repair_msg: Option<(String, ToastKind)>,
    // Overview dashboard checkup summary: (cache_count, cache_bytes, reg_count, orphan_count)
    overview_stats: Option<(usize, u64, usize, usize)>,
    // Large files finder
    large_all_drives: bool,
    large_target: PathBuf,
    large_min_mb: u64,
    large_category: wcleaner_core::large_files::LargeFileCategory,
    large_results: Vec<wcleaner_core::large_files::LargeFileEntry>,
    large_selected: HashSet<PathBuf>,
    // Empty folders cleaner
    empty_target: PathBuf,
    empty_results: Vec<PathBuf>,
    empty_selected: HashSet<PathBuf>,

    // Confirmation modal
    confirm_modal: Option<ConfirmAction>,

    // Quarantine manager modal state
    quarantine_modal_open: bool,
    /// Batch summaries loaded when the modal opens / after restore/purge ops.
    quarantine_batches: Vec<QuarantineBatchSummary>,
    /// Batch id armed for the two-step purge confirmation, if any.
    quarantine_purge_armed: Option<String>,

    // Async worker state
    egui_ctx: egui::Context,
    busy: bool,
    clean_stage: Arc<AtomicU8>,
    /// Items finished / items total of the running scan or clean task, driving the
    /// header progress bar (`progress_total == 0` hides it).
    progress_done: Arc<AtomicU64>,
    progress_total: Arc<AtomicU64>,
    progress_complete_tab: Option<ActiveTab>,
    progress_complete_hint: Option<String>,
    hero_status: Option<(ActiveTab, String, ToastKind)>,
    pending_elevated_task: Option<PendingElevatedTask>,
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
        let direct_catalog = wcleaner_core::direct_cleaner::catalog_items();
        let direct_catalog_selected: HashSet<String> = direct_catalog
            .iter()
            .filter(|i| i.default_selected)
            .map(|i| i.id.clone())
            .collect();
        let disk_drives = list_available_drives();
        let disk_target = disk_drives
            .first()
            .cloned()
            .unwrap_or_else(|| PathBuf::from(r"C:\"));

        let mut app = Self {
            tab: ActiveTab::Overview,
            last_main_tab: ActiveTab::Overview,
            settings,
            search_query: String::new(),
            cleaner_filter: CleanerFilter::DefaultClean,
            direct_catalog,
            direct_catalog_selected,
            direct_results: Vec::new(),
            direct_selected_results: HashSet::new(),
            direct_showing_results: false,
            direct_expanded_id: None,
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
            disk_chart_expanded: true,
            disk_capability: None,
            migration_records: wcleaner_core::migration::list_records(),
            migration_restore_id: None,
            mig_source_input: String::new(),
            mig_target_input: String::new(),
            mig_precheck: None,
            mig_confirm_open: false,
            tweak_sub_tab: TweakSubTab::Rules,
            tweak_filter: TweakFilter::All,
            tweak_db,
            tweak_states: HashMap::new(),
            tweak_selected: HashSet::new(),
            startup_entries: Vec::new(),
            startup_loaded: false,
            context_menu_entries: Vec::new(),
            context_menu_loaded: false,
            active_power_high_perf: None,
            ssd_trim_enabled: None,
            tweak_quick_status_loaded: false,
            net_modal_open: false,
            net_busy: false,
            net_checks: Vec::new(),
            net_rx: None,
            net_disable_proxy: false,
            net_refresh_arp: false,
            net_reset_winsock: false,
            net_repair_msg: None,
            overview_stats: None,
            large_all_drives: false,
            large_target: PathBuf::from(r"C:\"),
            large_min_mb: 100,
            large_category: wcleaner_core::large_files::LargeFileCategory::All,
            large_results: Vec::new(),
            large_selected: HashSet::new(),
            empty_target: PathBuf::from(r"C:\"),
            empty_results: Vec::new(),
            empty_selected: HashSet::new(),
            confirm_modal: None,
            quarantine_modal_open: false,
            quarantine_batches: Vec::new(),
            quarantine_purge_armed: None,
            egui_ctx: cc.egui_ctx.clone(),
            busy: false,
            clean_stage: Arc::new(AtomicU8::new(0)),
            progress_done: Arc::new(AtomicU64::new(0)),
            progress_total: Arc::new(AtomicU64::new(0)),
            progress_complete_tab: None,
            progress_complete_hint: None,
            hero_status: None,
            pending_elevated_task: None,
            toast: None,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
            folder_rx: None,
            uninstall_watch_rx: None,
        };

        if let Some(pending) = take_pending_elevated() {
            let elevated = is_running_as_admin();
            match pending {
                PendingElevatedTask::Residuals(items) if !items.is_empty() => {
                    app.tab = ActiveTab::Uninstall;
                    app.last_main_tab = ActiveTab::Uninstall;
                    let cnt = items.len();
                    if elevated {
                        app.hero_status = Some((
                            ActiveTab::Uninstall,
                            format!("已提权，继续清理 {} 项残留…", cnt),
                            ToastKind::Info,
                        ));
                        app.start_clean_residuals_items(items);
                    } else {
                        let selected = (0..items.len()).collect();
                        app.residual_scan = Some(ResidualScan { items, selected });
                        app.toast = Some((
                            "当前仍非管理员权限，请手动确认后重试".into(),
                            ToastKind::Warning,
                        ));
                    }
                }
                PendingElevatedTask::Orphans(items) if !items.is_empty() => {
                    app.tab = ActiveTab::Uninstall;
                    app.last_main_tab = ActiveTab::Uninstall;
                    let cnt = items.len();
                    if elevated {
                        app.hero_status = Some((
                            ActiveTab::Uninstall,
                            format!("已提权，继续清理 {} 项孤立残留…", cnt),
                            ToastKind::Info,
                        ));
                        app.start_clean_orphans_items(items);
                    } else {
                        let selected = (0..items.len()).collect();
                        app.orphan_scan = Some(OrphanScanState { items, selected });
                    }
                }
                PendingElevatedTask::Registry(items) if !items.is_empty() => {
                    app.tab = ActiveTab::Registry;
                    app.last_main_tab = ActiveTab::Registry;
                    let cnt = items.len();
                    if elevated {
                        app.hero_status = Some((
                            ActiveTab::Registry,
                            format!("已提权，继续清理 {} 项注册表…", cnt),
                            ToastKind::Info,
                        ));
                        app.start_clean_registry_items(items);
                    } else {
                        app.reg_selected = items.iter().map(|i| i.id.clone()).collect();
                        app.reg_issues = items;
                        app.reg_scanned_once = true;
                    }
                }
                PendingElevatedTask::RescanCleaner => {
                    app.tab = ActiveTab::Cleaner;
                    app.last_main_tab = ActiveTab::Cleaner;
                    if elevated {
                        app.hero_status = Some((
                            ActiveTab::Cleaner,
                            "已以管理员权限重启".into(),
                            ToastKind::Info,
                        ));
                        app.start_direct_scan();
                    }
                }
                _ => {}
            }
        } else {
            app.start_load_entries();
        }
        app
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
                ActiveTab::Cleaner if false => {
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
        self.render_sidebar_nav(ctx, pal);

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::same(0.0)),
            )
            .show(ctx, |ui| {
                self.render_summary_header(ui, pal);

                if let Some((msg, kind)) = self.toast.clone() {
                    let accent = match kind {
                        ToastKind::Info => pal.accent,
                        ToastKind::Success => pal.green,
                        ToastKind::Warning => pal.orange,
                    };
                    let bg =
                        Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 20);
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 2.0))
                        .show(ui, |ui| {
                            egui::Frame::none()
                                .fill(bg)
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    Color32::from_rgba_unmultiplied(
                                        accent.r(),
                                        accent.g(),
                                        accent.b(),
                                        75,
                                    ),
                                ))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::symmetric(14.0, 8.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let text_w = (ui.available_width() - 36.0).max(160.0);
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
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                if compact_pill_button(ui, pal, "×", false)
                                                    .clicked()
                                                {
                                                    self.toast = None;
                                                }
                                            },
                                        );
                                    });
                                });
                        });
                }

                match self.tab {
                    ActiveTab::Overview => self.render_overview_body(ui, pal),
                    ActiveTab::Cleaner => self.render_cleaner_body(ui, pal),
                    ActiveTab::Duplicates => self.render_duplicates_body(ui, pal),
                    ActiveTab::LargeFiles => self.render_large_files_body(ui, pal),
                    ActiveTab::EmptyFolders => self.render_empty_folders_body(ui, pal),
                    ActiveTab::Uninstall => self.render_uninstall_body(ui, pal),
                    ActiveTab::Disk => self.render_disk_body(ui, pal),
                    ActiveTab::Migration => self.render_migration_body(ui, pal),
                    ActiveTab::Registry => self.render_registry_body(ui, pal),
                    ActiveTab::Tweaks => self.render_tweaks_body(ui, pal),
                }
            });

        self.render_confirm_modal(ctx, pal);
        self.render_residual_modal(ctx, pal);
        self.render_orphan_modal(ctx, pal);
        self.render_quarantine_modal(ctx, pal);

        if let Some((title, src)) = self.source_modal.clone() {
            let mut open = true;
            let s = strings(self.settings.language);
            egui::Window::new(title)
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_frame(ctx, pal))
                .default_width(460.0)
                .show(ctx, |ui| {
                    let mut text = src;
                    egui::ScrollArea::vertical()
                        .max_height(340.0)
                        .show(ui, |ui| {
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
            Rounding::same(8.0),
            Stroke::new(1.0_f32, border_col),
        );
    }
}

fn main() -> eframe::Result<()> {
    // Single-instance guard. The admin-relaunch flow passes
    // --admin-relaunch and skips it, because the outgoing instance may not
    // have fully exited (and released the mutex) when the elevated one starts.
    let admin_relaunch = std::env::args().any(|a| a == "--admin-relaunch");
    if !admin_relaunch && !ensure_single_instance() {
        return Ok(());
    }

    let native_options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("WCleaner")
            .with_decorations(false)
            .with_transparent(true)
            .with_icon(Arc::new(build_app_icon()))
            .with_inner_size([1080.0, 760.0])
            .with_min_inner_size([920.0, 640.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WCleaner",
        native_options,
        Box::new(|cc| Ok(Box::new(WCleanerApp::new(cc)))),
    )
}
