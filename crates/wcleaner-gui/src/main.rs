#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;

use eframe::egui::{self, Color32, Margin, Rounding, Stroke};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use theme::{apply_fluent_theme, card_frame, danger_button, metric_card, nav_button, pill_badge, primary_button, Palette};
use wcleaner_core::ai_cache::{clean_ai_cache_items, scan_ai_and_build_caches, AiCacheItem, AiCacheKind};
use wcleaner_core::category::{localize_category, resolve_category};
use wcleaner_core::detector::DetectionService;
use wcleaner_core::duplicates::{
    delete_paths, scan_duplicates, smart_select_duplicates, DeleteMode, DeleteSummary,
    DuplicateGroup, DuplicateReason, DuplicateScanOptions,
};
use wcleaner_core::i18n::{strings, Lang};
use wcleaner_core::models::{format_bytes, CleanerEntry, ScanResult};
use wcleaner_core::parser::Winapp2Parser;
use wcleaner_core::scanner::CleaningService;
use wcleaner_core::settings::{AppSettings, ThemeMode};
use wcleaner_core::tweaks::{localize_tweak_category, TweakDatabase, TweakState};
use wcleaner_core::{custom_rules_dir, ensure_dir, is_portable_mode, resolve_data_file};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Cleaner,
    Duplicates,
    AiCache,
    Tweaks,
    Custom,
    Settings,
}

#[derive(Debug, Clone)]
enum ConfirmAction {
    PermanentDeleteDuplicates(Vec<PathBuf>, u64),
    PermanentDeleteAiCache(Vec<AiCacheItem>, u64),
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
    },
    DuplicatesScanned(Vec<DuplicateGroup>),
    DuplicatesDeleted {
        summary: DeleteSummary,
        mode: DeleteMode,
    },
    AiCacheScanned(Vec<AiCacheItem>),
    AiCacheCleaned {
        summary: DeleteSummary,
        mode: DeleteMode,
    },
    TweaksChecked(Vec<(String, TweakState)>),
    TweaksActionDone {
        applied: usize,
        reset: usize,
        failed: usize,
        needs_explorer: bool,
        needs_reboot: bool,
    },
}

struct WCleanerApp {
    tab: ActiveTab,
    settings: AppSettings,
    search_query: String,

    // Cleaner state
    entries: Vec<CleanerEntry>,
    selected_entries: HashSet<String>,
    total_parsed_rules: usize,
    scan_results: Vec<ScanResult>,
    source_modal: Option<(String, String)>,

    // Duplicates state
    dup_options: DuplicateScanOptions,
    dup_groups: Vec<DuplicateGroup>,
    dup_selected: HashSet<PathBuf>,

    // AI & Build Cache state
    ai_project_roots: Vec<PathBuf>,
    ai_items: Vec<AiCacheItem>,
    ai_selected: HashSet<String>,

    // Tweaks state
    tweak_db: Option<TweakDatabase>,
    tweak_states: HashMap<String, TweakState>,
    tweak_selected: HashSet<String>,
    tweak_category_filter: String,
    tweak_only_open: bool,

    // Custom rules editor state
    custom_files: Vec<(String, PathBuf)>,
    custom_name: String,
    custom_content: String,

    // Settings editor buffer
    exclusions_buf: String,

    // Confirmation modal
    confirm_modal: Option<ConfirmAction>,

    // Async worker state
    busy: bool,
    status_text: String,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerEvent>>,
}

impl WCleanerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_chinese_fonts(&cc.egui_ctx);
        let settings = AppSettings::load();
        apply_fluent_theme(&cc.egui_ctx, settings.theme);

        let exclusions_buf = settings.global_exclusions.join("\n");
        let tweak_db = load_tweak_db();
        let custom_files = list_custom_files();

        let mut app = Self {
            tab: ActiveTab::Cleaner,
            settings,
            search_query: String::new(),
            entries: Vec::new(),
            selected_entries: HashSet::new(),
            total_parsed_rules: 0,
            scan_results: Vec::new(),
            source_modal: None,
            dup_options: DuplicateScanOptions::default(),
            dup_groups: Vec::new(),
            dup_selected: HashSet::new(),
            ai_project_roots: Vec::new(),
            ai_items: Vec::new(),
            ai_selected: HashSet::new(),
            tweak_db,
            tweak_states: HashMap::new(),
            tweak_selected: HashSet::new(),
            tweak_category_filter: String::new(),
            tweak_only_open: false,
            custom_files,
            custom_name: String::new(),
            custom_content: String::new(),
            exclusions_buf,
            confirm_modal: None,
            busy: false,
            status_text: String::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
        };

        app.start_load_entries();
        app
    }

    // --- Background tasks ----------------------------------------------------

    fn start_load_entries(&mut self) {
        self.busy = true;
        self.scan_results.clear();
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在加载规则库并检测本机已安装应用…".into()
        } else {
            "Loading rule databases and detecting installed apps…".into()
        };

        let settings = self.settings.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let mut raw = Vec::new();
            if settings.enable_winapp_cn {
                if let Some(p) = resolve_data_file("winapp_cn.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
                }
            }
            if settings.enable_winapp2 {
                if let Some(p) = resolve_data_file("Winapp2.ini") {
                    if let Ok(list) = Winapp2Parser::parse_file(&p) {
                        raw.extend(list);
                    }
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
            let detected: Vec<CleanerEntry> =
                raw.into_iter().filter(|e| detector.is_installed(e)).collect();

            let _ = tx.send(WorkerEvent::LoadedEntries {
                detected,
                total_parsed,
            });
        });
    }

    fn start_scan(&mut self) {
        let picked: Vec<CleanerEntry> = self
            .entries
            .iter()
            .filter(|e| self.selected_entries.contains(&e.name))
            .cloned()
            .collect();

        if picked.is_empty() {
            self.status_text = strings(self.settings.language).status_nothing_selected.into();
            return;
        }

        self.busy = true;
        self.scan_results.clear();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = strings(self.settings.language).status_scanning.into();

        let exclusions = self.settings.parsed_exclusions();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let svc = CleaningService::new(exclusions);
            let mut results = svc.scan_entries(&picked, &cancel);
            results.sort_by(|a, b| b.total_bytes.cmp(&a.total_bytes));
            let _ = tx.send(WorkerEvent::ScanFinished(results));
        });
    }

    fn start_clean(&mut self) {
        if self.scan_results.is_empty() {
            self.start_scan();
            return;
        }
        self.busy = true;
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = strings(self.settings.language).status_cleaning.into();

        let scans = self.scan_results.clone();
        let entries = self.entries.clone();
        let exclusions = self.settings.parsed_exclusions();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let svc = CleaningService::new(exclusions);
            let cleaned = svc.clean_scan_results(&scans, &entries, &cancel);
            let freed_bytes = cleaned.iter().map(|c| c.freed_bytes).sum();
            let deleted_items = cleaned
                .iter()
                .map(|c| c.deleted_files + c.deleted_reg_keys)
                .sum();
            let skipped_files = cleaned.iter().map(|c| c.skipped_files).sum();
            let _ = tx.send(WorkerEvent::CleanFinished {
                freed_bytes,
                deleted_items,
                skipped_files,
            });
        });
    }

    fn start_scan_duplicates(&mut self) {
        if self.dup_options.roots.is_empty() {
            self.status_text = if self.settings.language == Lang::ZhCn {
                "请先添加至少一个需要扫描的目录。".into()
            } else {
                "Please add at least one folder to scan.".into()
            };
            return;
        }
        self.busy = true;
        self.dup_groups.clear();
        self.dup_selected.clear();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在扫描重复文件（同名 / 同大小 / 多序号副本）…".into()
        } else {
            "Scanning for duplicate files…".into()
        };

        let opts = self.dup_options.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let groups = scan_duplicates(&opts, &cancel);
            let _ = tx.send(WorkerEvent::DuplicatesScanned(groups));
        });
    }

    fn start_delete_duplicates(&mut self, paths: Vec<PathBuf>, mode: DeleteMode) {
        if paths.is_empty() {
            self.status_text = strings(self.settings.language).status_nothing_selected.into();
            return;
        }
        self.busy = true;
        self.status_text = strings(self.settings.language).status_cleaning.into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = delete_paths(&paths, mode);
            let _ = tx.send(WorkerEvent::DuplicatesDeleted { summary, mode });
        });
    }

    fn start_scan_ai_cache(&mut self) {
        self.busy = true;
        self.ai_items.clear();
        self.ai_selected.clear();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在扫描 AI 工具、模型/GPU 缓存及项目编译临时产物…".into()
        } else {
            "Scanning AI tools, model/GPU caches, and project build caches…".into()
        };

        let roots = self.ai_project_roots.clone();
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let items = scan_ai_and_build_caches(&roots, &cancel);
            let _ = tx.send(WorkerEvent::AiCacheScanned(items));
        });
    }

    fn start_clean_ai_cache(&mut self, items: Vec<AiCacheItem>, mode: DeleteMode) {
        if items.is_empty() {
            self.status_text = strings(self.settings.language).status_nothing_selected.into();
            return;
        }
        self.busy = true;
        self.status_text = strings(self.settings.language).status_cleaning.into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let summary = clean_ai_cache_items(&items, mode);
            let _ = tx.send(WorkerEvent::AiCacheCleaned { summary, mode });
        });
    }

    fn start_check_tweaks(&mut self) {
        let Some(db) = &self.tweak_db else { return };
        self.busy = true;
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在检查系统优化项状态…".into()
        } else {
            "Checking system tweaks…".into()
        };

        let rules = db.rules.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let states: Vec<(String, TweakState)> = rules
                .iter()
                .map(|r| (r.id.clone(), TweakDatabase::check_state(r)))
                .collect();
            let _ = tx.send(WorkerEvent::TweaksChecked(states));
        });
    }

    fn start_tweak_action(&mut self, apply: bool) {
        let Some(db) = &self.tweak_db else { return };
        let picked: Vec<_> = db
            .rules
            .iter()
            .filter(|r| self.tweak_selected.contains(&r.id))
            .cloned()
            .collect();
        if picked.is_empty() {
            self.status_text = strings(self.settings.language).status_nothing_selected.into();
            return;
        }

        self.busy = true;
        let (tx, rx) = mpsc::channel();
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
        });
    }

    fn poll_worker(&mut self) {
        let Some(rx) = &self.rx else { return };
        if let Ok(ev) = rx.try_recv() {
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
                        .filter(|e| e.default_selected)
                        .map(|e| e.name.clone())
                        .collect();
                    let count = detected.len();
                    self.entries = detected;
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "就绪 — 从 {} 条规则中识别到 {} 个本机条目（默认勾选 {} 项）",
                            total_parsed,
                            count,
                            self.selected_entries.len()
                        )
                    } else {
                        format!(
                            "Ready — {} entries detected from {} rules ({} selected)",
                            count,
                            total_parsed,
                            self.selected_entries.len()
                        )
                    };
                }
                WorkerEvent::ScanFinished(results) => {
                    let total_bytes: u64 = results.iter().map(|r| r.total_bytes).sum();
                    let total_files: usize = results.iter().map(|r| r.files.len()).sum();
                    let total_reg: usize = results.iter().map(|r| r.reg_keys.len()).sum();
                    self.scan_results = results;
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "扫描完成：预计可释放 {}，共 {} 个文件、{} 条注册表项（尚未删除）",
                            format_bytes(total_bytes),
                            total_files,
                            total_reg
                        )
                    } else {
                        format!(
                            "Analysis complete: {} reclaimable ({} files, {} registry items)",
                            format_bytes(total_bytes),
                            total_files,
                            total_reg
                        )
                    };
                }
                WorkerEvent::CleanFinished {
                    freed_bytes,
                    deleted_items,
                    skipped_files,
                } => {
                    self.scan_results.clear();
                    self.settings.record_clean(freed_bytes, deleted_items);
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "清理完成：删除 {} 项，释放 {}（跳过 {} 个占用文件）",
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    } else {
                        format!(
                            "Clean complete: {} items removed, {} freed ({} skipped)",
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    };
                }
                WorkerEvent::DuplicatesScanned(groups) => {
                    let total_reclaim: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
                    let count = groups.len();
                    self.dup_groups = groups;
                    self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "找到 {} 组重复文件，预计可释放 {}（已智能勾选 {} 个冗余副本）",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} duplicate groups, {} reclaimable ({} redundant auto-selected)",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    };
                }
                WorkerEvent::DuplicatesDeleted { summary, mode } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let action_zh = match mode {
                        DeleteMode::RecycleBin => "已移入回收站",
                        DeleteMode::Permanent => "已永久删除",
                    };
                    let action_en = match mode {
                        DeleteMode::RecycleBin => "Moved to Recycle Bin",
                        DeleteMode::Permanent => "Permanently deleted",
                    };
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "{}：{} 个文件，释放 {}（失败 {} 项）",
                            action_zh,
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        )
                    } else {
                        format!(
                            "{}: {} files, {} freed ({} failed)",
                            action_en,
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        )
                    };
                    // Refresh list after deletion
                    self.start_scan_duplicates();
                }
                WorkerEvent::AiCacheScanned(items) => {
                    let total_bytes: u64 = items.iter().map(|i| i.size).sum();
                    let count = items.len();
                    self.ai_selected = items
                        .iter()
                        .filter(|i| i.default_selected)
                        .map(|i| i.id.clone())
                        .collect();
                    self.ai_items = items;
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "检测到 {} 项 AI/编译缓存，总计 {}（默认勾选 {} 项安全缓存）",
                            count,
                            format_bytes(total_bytes),
                            self.ai_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} AI/build cache targets totaling {} ({} safe items selected)",
                            count,
                            format_bytes(total_bytes),
                            self.ai_selected.len()
                        )
                    };
                }
                WorkerEvent::AiCacheCleaned { summary, mode } => {
                    self.settings
                        .record_clean(summary.freed_bytes, summary.deleted_count);
                    let action_zh = match mode {
                        DeleteMode::RecycleBin => "已移入回收站",
                        DeleteMode::Permanent => "已永久删除",
                    };
                    self.status_text = if lang == Lang::ZhCn {
                        format!(
                            "AI 与编译缓存{}：{} 项，释放 {}（失败 {} 项）",
                            action_zh,
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        )
                    } else {
                        format!(
                            "AI/Build cache cleaned: {} items, {} freed ({} failed)",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        )
                    };
                    self.start_scan_ai_cache();
                }
                WorkerEvent::TweaksChecked(states) => {
                    let count = states.len();
                    self.tweak_states = states.into_iter().collect();
                    self.status_text = if lang == Lang::ZhCn {
                        format!("已检查 {} 项系统优化设置", count)
                    } else {
                        format!("Checked {} system tweaks", count)
                    };
                }
                WorkerEvent::TweaksActionDone {
                    applied,
                    reset,
                    failed,
                    needs_explorer,
                    needs_reboot,
                } => {
                    let mut note = if lang == Lang::ZhCn {
                        format!("已应用 {} 项，已还原 {} 项", applied, reset)
                    } else {
                        format!("{} applied, {} reset", applied, reset)
                    };
                    if failed > 0 {
                        note.push_str(&if lang == Lang::ZhCn {
                            format!("，失败 {} 项（可能需要管理员权限）", failed)
                        } else {
                            format!(", {} failed (admin rights may be required)", failed)
                        });
                    }
                    if needs_explorer {
                        note.push_str(if lang == Lang::ZhCn {
                            " · 建议重启资源管理器生效"
                        } else {
                            " · Restart Explorer to apply"
                        });
                    }
                    if needs_reboot {
                        note.push_str(if lang == Lang::ZhCn {
                            " · 部分设置需重启电脑生效"
                        } else {
                            " · Reboot required for some changes"
                        });
                    }
                    self.status_text = note;
                    self.start_check_tweaks();
                }
            }
        }
    }

    // --- Layout Chrome (Fluent Sidebar + Header + Status Bar) ----------------

    fn render_sidebar(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        egui::SidePanel::left("nav_sidebar")
            .resizable(false)
            .exact_width(196.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(12.0, 14.0)),
            )
            .show(ctx, |ui| {
                // Brand Header
                ui.horizontal(|ui| {
                    egui::Frame::none()
                        .fill(pal.accent)
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(8.0, 4.0))
                        .show(ui, |ui| {
                            ui.label(egui::RichText::new("W").color(Color32::WHITE).strong().size(16.0));
                        });
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new("WCleaner").size(16.0).strong());
                        ui.label(
                            egui::RichText::new(format!("v{} · Rust", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(pal.muted_text),
                        );
                    });
                });

                ui.add_space(16.0);

                if nav_button(ui, pal, self.tab == ActiveTab::Cleaner, "🧹", s.nav_cleaner).clicked() {
                    self.tab = ActiveTab::Cleaner;
                }
                if nav_button(ui, pal, self.tab == ActiveTab::Duplicates, "📑", s.nav_duplicates).clicked() {
                    self.tab = ActiveTab::Duplicates;
                }
                if nav_button(ui, pal, self.tab == ActiveTab::AiCache, "⚡", s.nav_ai_cache).clicked() {
                    self.tab = ActiveTab::AiCache;
                }
                if nav_button(ui, pal, self.tab == ActiveTab::Tweaks, "🛠", s.nav_tweaks).clicked() {
                    self.tab = ActiveTab::Tweaks;
                    if self.tweak_states.is_empty() && !self.busy {
                        self.start_check_tweaks();
                    }
                }
                if nav_button(ui, pal, self.tab == ActiveTab::Custom, "📝", s.nav_custom).clicked() {
                    self.tab = ActiveTab::Custom;
                    self.custom_files = list_custom_files();
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let next_lang = match self.settings.language {
                            Lang::ZhCn => Lang::EnUs,
                            Lang::EnUs => Lang::ZhCn,
                        };
                        if ui.button(self.settings.language.display_name()).clicked() {
                            self.settings.language = next_lang;
                            let _ = self.settings.save();
                        }
                        let theme_icon = if ctx.style().visuals.dark_mode { "☀" } else { "🌙" };
                        if ui.button(theme_icon).clicked() {
                            self.settings.theme = if ctx.style().visuals.dark_mode {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            };
                            let _ = self.settings.save();
                            apply_fluent_theme(ctx, self.settings.theme);
                        }
                    });
                    ui.add_space(4.0);
                    if nav_button(ui, pal, self.tab == ActiveTab::Settings, "⚙", s.nav_settings).clicked() {
                        self.tab = ActiveTab::Settings;
                    }
                    ui.separator();
                });
            });
    }

    fn render_top_header(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        let page_title = match self.tab {
            ActiveTab::Cleaner => s.nav_cleaner,
            ActiveTab::Duplicates => s.dup_title,
            ActiveTab::AiCache => s.ai_title,
            ActiveTab::Tweaks => s.nav_tweaks,
            ActiveTab::Custom => s.custom_title,
            ActiveTab::Settings => s.nav_settings,
        };

        egui::TopBottomPanel::top("page_header")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(18.0, 10.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(page_title).size(19.0).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.search_query)
                                .desired_width(240.0)
                                .margin(egui::vec2(10.0, 6.0))
                                .hint_text(s.search_placeholder),
                        );
                    });
                });
            });
    }

    fn render_status_bar(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_sidebar)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(16.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.spinner();
                    }
                    ui.label(egui::RichText::new(&self.status_text).color(pal.muted_text));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.busy {
                            if ui.add(danger_button(s.btn_cancel, pal)).clicked() {
                                self.cancel_flag.store(true, Ordering::Relaxed);
                            }
                        } else if self.tab == ActiveTab::Cleaner {
                            let clean_enabled = !self.scan_results.is_empty();
                            if ui
                                .add_enabled(clean_enabled, primary_button(s.btn_clean, pal))
                                .clicked()
                            {
                                self.start_clean();
                            }
                            if ui.button(s.btn_analyze).clicked() {
                                self.start_scan();
                            }
                        }
                    });
                });
            });
    }

    // --- Page 1: Cleaner -----------------------------------------------------

    fn render_cleaner_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::SidePanel::left("cleaner_tree")
            .resizable(true)
            .default_width(310.0)
            .min_width(240.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(12.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if ui.small_button(s.select_all).clicked() {
                        self.selected_entries =
                            self.entries.iter().map(|e| e.name.clone()).collect();
                    }
                    if ui.small_button(s.select_none).clicked() {
                        self.selected_entries.clear();
                    }
                    if ui.small_button(s.select_defaults).clicked() {
                        self.selected_entries = self
                            .entries
                            .iter()
                            .filter(|e| e.default_selected)
                            .map(|e| e.name.clone())
                            .collect();
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new(s.reload).small())
                        .clicked()
                    {
                        self.start_load_entries();
                    }
                });
                ui.add_space(6.0);

                let mut groups: BTreeMap<(i32, String), Vec<usize>> = BTreeMap::new();
                for (idx, e) in self.entries.iter().enumerate() {
                    let cat = resolve_category(e);
                    let cat_label = localize_category(&cat.key, lang);
                    if !query.is_empty()
                        && !e.name.to_lowercase().contains(&query)
                        && !cat_label.to_lowercase().contains(&query)
                    {
                        continue;
                    }
                    groups.entry((cat.order, cat.key)).or_default().push(idx);
                }

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for ((_, cat_key), indices) in groups {
                        let cat_label = localize_category(&cat_key, lang);
                        let checked_count = indices
                            .iter()
                            .filter(|&&i| self.selected_entries.contains(&self.entries[i].name))
                            .count();
                        let header = format!("{}  ({}/{})", cat_label, checked_count, indices.len());
                        card_frame(pal).show(ui, |ui| {
                            egui::CollapsingHeader::new(egui::RichText::new(header).strong())
                                .default_open(cat_key == "Windows" || cat_key == "国产常用软件")
                                .show(ui, |ui| {
                                    for i in indices {
                                        let entry = &self.entries[i];
                                        let mut checked =
                                            self.selected_entries.contains(&entry.name);
                                        ui.horizontal(|ui| {
                                            if ui.checkbox(&mut checked, &entry.name).changed() {
                                                if checked {
                                                    self.selected_entries.insert(entry.name.clone());
                                                } else {
                                                    self.selected_entries.remove(&entry.name);
                                                }
                                            }
                                            if ui
                                                .small_button("?")
                                                .on_hover_text(s.view_source)
                                                .clicked()
                                            {
                                                self.source_modal = Some((
                                                    entry.name.clone(),
                                                    entry.raw_text.clone(),
                                                ));
                                            }
                                        });
                                        if let Some(warn) = &entry.warning {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "  {}{}",
                                                    s.warning_prefix, warn
                                                ))
                                                .small()
                                                .color(pal.warning),
                                            );
                                        }
                                    }
                                });
                        });
                        ui.add_space(6.0);
                    }
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                let total_bytes: u64 = self.scan_results.iter().map(|r| r.total_bytes).sum();
                let total_files: usize = self.scan_results.iter().map(|r| r.files.len()).sum();
                let total_reg: usize = self.scan_results.iter().map(|r| r.reg_keys.len()).sum();

                ui.horizontal_wrapped(|ui| {
                    metric_card(ui, pal, s.col_size, &format_bytes(total_bytes), pal.accent);
                    metric_card(ui, pal, s.col_files, &total_files.to_string(), pal.success);
                    metric_card(ui, pal, s.col_reg, &total_reg.to_string(), pal.warning);
                });
                ui.add_space(12.0);

                if self.scan_results.is_empty() {
                    card_frame(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(36.0);
                            ui.label(egui::RichText::new(s.no_results_hint).color(pal.muted_text).size(14.5));
                            ui.add_space(12.0);
                            if ui.add_enabled(!self.busy, primary_button(s.btn_analyze, pal)).clicked() {
                                self.start_scan();
                            }
                            ui.add_space(36.0);
                        });
                    });
                    return;
                }

                let mut new_exclusion: Option<String> = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for r in &self.scan_results {
                        card_frame(pal).show(ui, |ui| {
                            let title = format!(
                                "{}  —  {} ({} {}, {} {})",
                                r.entry_name,
                                format_bytes(r.total_bytes),
                                r.files.len(),
                                s.col_files,
                                r.reg_keys.len(),
                                s.col_reg
                            );
                            egui::CollapsingHeader::new(egui::RichText::new(title).strong())
                                .show(ui, |ui| {
                                    for f in r.files.iter().take(200) {
                                        ui.horizontal(|ui| {
                                            ui.label(format!("{}  ({})", f.path, format_bytes(f.size)));
                                            if ui.small_button(s.exclude_file).clicked() {
                                                new_exclusion = Some(format!("FILE|{}", f.path));
                                            }
                                            if let Some(parent) = std::path::Path::new(&f.path).parent() {
                                                if ui.small_button(s.exclude_folder).clicked() {
                                                    new_exclusion = Some(format!(
                                                        "PATH|{}",
                                                        parent.to_string_lossy()
                                                    ));
                                                }
                                            }
                                        });
                                    }
                                    if r.files.len() > 200 {
                                        ui.label(format!("… +{}", r.files.len() - 200));
                                    }
                                    for rk in r.reg_keys.iter().take(100) {
                                        ui.label(format!("[REG] {}", rk.raw));
                                    }
                                });
                        });
                        ui.add_space(6.0);
                    }
                });

                if let Some(ex) = new_exclusion {
                    if !self.settings.global_exclusions.contains(&ex) {
                        self.settings.global_exclusions.push(ex.clone());
                        self.exclusions_buf = self.settings.global_exclusions.join("\n");
                        let _ = self.settings.save();
                        self.status_text = format!("+ {}", ex);
                    }
                }
            });
    }

    // --- Page 2: Duplicate File Finder ---------------------------------------

    fn render_duplicates_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(s.dup_subtitle).color(pal.muted_text));
                ui.add_space(10.0);

                // Folder picker & match options card
                card_frame(pal).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(s.dup_add_folder).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                if !self.dup_options.roots.contains(&dir) {
                                    self.dup_options.roots.push(dir);
                                }
                            }
                        }
                        if ui.small_button(s.dup_preset_downloads).clicked() {
                            if let Some(d) = dirs::download_dir() {
                                if !self.dup_options.roots.contains(&d) {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                        if ui.small_button(s.dup_preset_desktop).clicked() {
                            if let Some(d) = dirs::desktop_dir() {
                                if !self.dup_options.roots.contains(&d) {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                        if ui.small_button(s.dup_preset_documents).clicked() {
                            if let Some(d) = dirs::document_dir() {
                                if !self.dup_options.roots.contains(&d) {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                        if !self.dup_options.roots.is_empty() && ui.small_button(s.dup_clear_folders).clicked() {
                            self.dup_options.roots.clear();
                        }
                    });

                    if !self.dup_options.roots.is_empty() {
                        ui.add_space(4.0);
                        let mut remove_idx: Option<usize> = None;
                        ui.horizontal_wrapped(|ui| {
                            for (i, r) in self.dup_options.roots.iter().enumerate() {
                                if ui
                                    .small_button(format!("📁 {}  ×", r.to_string_lossy()))
                                    .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                            }
                        });
                        if let Some(i) = remove_idx {
                            self.dup_options.roots.remove(i);
                        }
                    }

                    ui.separator();
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut self.dup_options.match_same_size, s.dup_opt_same_size);
                        if self.dup_options.match_same_size {
                            ui.checkbox(
                                &mut self.dup_options.verify_content_hash,
                                s.dup_opt_verify_hash,
                            );
                        }
                        ui.checkbox(&mut self.dup_options.match_same_name, s.dup_opt_same_name);
                        ui.checkbox(
                            &mut self.dup_options.match_numbered_copies,
                            s.dup_opt_numbered,
                        );
                    });

                    ui.add_space(4.0);
                    let selected_paths: Vec<PathBuf> = self.dup_selected.iter().cloned().collect();
                    let selected_bytes: u64 = self
                        .dup_groups
                        .iter()
                        .flat_map(|g| g.files.iter())
                        .filter(|f| self.dup_selected.contains(&f.path))
                        .map(|f| f.size)
                        .sum();

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!self.busy, primary_button(s.dup_btn_scan, pal))
                            .clicked()
                        {
                            self.start_scan_duplicates();
                        }
                        if ui
                            .add_enabled(!self.dup_groups.is_empty(), egui::Button::new(s.dup_btn_smart_select))
                            .clicked()
                        {
                            self.dup_selected = smart_select_duplicates(&self.dup_groups);
                        }
                        if ui
                            .add_enabled(
                                !self.busy && !selected_paths.is_empty(),
                                egui::Button::new(format!(
                                    "🗑 {} ({} · {})",
                                    s.dup_btn_recycle,
                                    selected_paths.len(),
                                    format_bytes(selected_bytes)
                                )),
                            )
                            .clicked()
                        {
                            self.start_delete_duplicates(selected_paths.clone(), DeleteMode::RecycleBin);
                        }
                        if ui
                            .add_enabled(
                                !self.busy && !selected_paths.is_empty(),
                                danger_button(s.dup_btn_permanent, pal),
                            )
                            .clicked()
                        {
                            self.confirm_modal = Some(ConfirmAction::PermanentDeleteDuplicates(
                                selected_paths,
                                selected_bytes,
                            ));
                        }
                    });
                });

                ui.add_space(10.0);

                // KPI Metrics
                let total_reclaim: u64 = self.dup_groups.iter().map(|g| g.reclaimable_bytes).sum();
                let total_files: usize = self.dup_groups.iter().map(|g| g.files.len()).sum();
                ui.horizontal_wrapped(|ui| {
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "重复分组" } else { "Groups" },
                        &self.dup_groups.len().to_string(),
                        pal.accent,
                    );
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "涉及文件数" } else { "Files" },
                        &total_files.to_string(),
                        pal.warning,
                    );
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "预计可释放" } else { "Reclaimable" },
                        &format_bytes(total_reclaim),
                        pal.success,
                    );
                });

                ui.add_space(10.0);

                if self.dup_groups.is_empty() {
                    card_frame(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.0);
                            ui.label(egui::RichText::new(s.dup_empty_hint).color(pal.muted_text));
                            ui.add_space(32.0);
                        });
                    });
                    return;
                }

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for g in &self.dup_groups {
                        if !query.is_empty()
                            && !g.label.to_lowercase().contains(&query)
                            && !g
                                .files
                                .iter()
                                .any(|f| f.path.to_string_lossy().to_lowercase().contains(&query))
                        {
                            continue;
                        }
                        card_frame(pal).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let badge_color = match g.reason {
                                    DuplicateReason::SameContent => pal.danger,
                                    DuplicateReason::SameSize => pal.warning,
                                    DuplicateReason::SameName => pal.accent,
                                    DuplicateReason::NumberedCopy => Color32::from_rgb(168, 118, 240),
                                };
                                pill_badge(ui, g.reason.label(lang), badge_color);
                                ui.label(egui::RichText::new(&g.label).strong());
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} files · {}",
                                                g.files.len(),
                                                format_bytes(g.reclaimable_bytes)
                                            ))
                                            .color(pal.muted_text)
                                            .small(),
                                        );
                                    },
                                );
                            });
                            ui.add_space(4.0);
                            for (idx, item) in g.files.iter().enumerate() {
                                let mut checked = self.dup_selected.contains(&item.path);
                                ui.horizontal(|ui| {
                                    if ui
                                        .checkbox(&mut checked, item.path.to_string_lossy().as_ref())
                                        .changed()
                                    {
                                        if checked {
                                            self.dup_selected.insert(item.path.clone());
                                        } else {
                                            self.dup_selected.remove(&item.path);
                                        }
                                    }
                                    if idx == 0 {
                                        pill_badge(ui, s.dup_keep_badge, pal.success);
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format_bytes(item.size))
                                                    .color(pal.muted_text)
                                                    .small(),
                                            );
                                        },
                                    );
                                });
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            });
    }

    // --- Page 3: AI & Build Cache Cleaner ------------------------------------

    fn render_ai_cache_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(s.ai_subtitle).color(pal.muted_text));
                ui.add_space(10.0);

                card_frame(pal).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        if ui.button(s.ai_add_project).clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                if !self.ai_project_roots.contains(&dir) {
                                    self.ai_project_roots.push(dir);
                                }
                            }
                        }
                        if !self.ai_project_roots.is_empty() && ui.small_button(s.ai_clear_projects).clicked() {
                            self.ai_project_roots.clear();
                        }
                    });

                    if !self.ai_project_roots.is_empty() {
                        ui.add_space(4.0);
                        ui.label(egui::RichText::new(s.ai_projects_label).small().color(pal.muted_text));
                        let mut remove_idx: Option<usize> = None;
                        ui.horizontal_wrapped(|ui| {
                            for (i, r) in self.ai_project_roots.iter().enumerate() {
                                if ui
                                    .small_button(format!("📂 {}  ×", r.to_string_lossy()))
                                    .clicked()
                                {
                                    remove_idx = Some(i);
                                }
                            }
                        });
                        if let Some(i) = remove_idx {
                            self.ai_project_roots.remove(i);
                        }
                    }

                    ui.separator();
                    let picked_items: Vec<AiCacheItem> = self
                        .ai_items
                        .iter()
                        .filter(|i| self.ai_selected.contains(&i.id))
                        .cloned()
                        .collect();
                    let picked_bytes: u64 = picked_items.iter().map(|i| i.size).sum();

                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(!self.busy, primary_button(s.ai_btn_scan, pal))
                            .clicked()
                        {
                            self.start_scan_ai_cache();
                        }
                        if ui.small_button(s.select_all).clicked() {
                            self.ai_selected = self.ai_items.iter().map(|i| i.id.clone()).collect();
                        }
                        if ui.small_button(s.select_none).clicked() {
                            self.ai_selected.clear();
                        }
                        if ui.small_button(s.select_defaults).clicked() {
                            self.ai_selected = self
                                .ai_items
                                .iter()
                                .filter(|i| i.default_selected)
                                .map(|i| i.id.clone())
                                .collect();
                        }
                        if ui
                            .add_enabled(
                                !self.busy && !picked_items.is_empty(),
                                egui::Button::new(format!(
                                    "🗑 {} ({} · {})",
                                    s.ai_btn_recycle,
                                    picked_items.len(),
                                    format_bytes(picked_bytes)
                                )),
                            )
                            .clicked()
                        {
                            self.start_clean_ai_cache(picked_items.clone(), DeleteMode::RecycleBin);
                        }
                        if ui
                            .add_enabled(
                                !self.busy && !picked_items.is_empty(),
                                danger_button(s.ai_btn_permanent, pal),
                            )
                            .clicked()
                        {
                            self.confirm_modal = Some(ConfirmAction::PermanentDeleteAiCache(
                                picked_items,
                                picked_bytes,
                            ));
                        }
                    });
                });

                ui.add_space(10.0);

                let total_bytes: u64 = self.ai_items.iter().map(|i| i.size).sum();
                let selected_bytes: u64 = self
                    .ai_items
                    .iter()
                    .filter(|i| self.ai_selected.contains(&i.id))
                    .map(|i| i.size)
                    .sum();
                ui.horizontal_wrapped(|ui| {
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "检测到缓存项" } else { "Targets" },
                        &self.ai_items.len().to_string(),
                        pal.accent,
                    );
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "缓存总占用" } else { "Total Cache" },
                        &format_bytes(total_bytes),
                        pal.warning,
                    );
                    metric_card(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "已选释放" } else { "Selected" },
                        &format_bytes(selected_bytes),
                        pal.success,
                    );
                });

                ui.add_space(10.0);

                if self.ai_items.is_empty() {
                    card_frame(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.vertical_centered(|ui| {
                            ui.add_space(32.0);
                            ui.label(egui::RichText::new(s.ai_empty_hint).color(pal.muted_text));
                            ui.add_space(12.0);
                            if ui
                                .add_enabled(!self.busy, primary_button(s.ai_btn_scan, pal))
                                .clicked()
                            {
                                self.start_scan_ai_cache();
                            }
                            ui.add_space(32.0);
                        });
                    });
                    return;
                }

                let kinds = [
                    AiCacheKind::AiTools,
                    AiCacheKind::AiModelsAndGpu,
                    AiCacheKind::PackageManagers,
                    AiCacheKind::BuildArtifacts,
                    AiCacheKind::AiTempFiles,
                ];

                egui::ScrollArea::vertical().show(ui, |ui| {
                    for kind in kinds {
                        let matching: Vec<&AiCacheItem> = self
                            .ai_items
                            .iter()
                            .filter(|i| {
                                i.kind == kind
                                    && (query.is_empty()
                                        || i.display_name(lang).to_lowercase().contains(&query)
                                        || i.display_desc(lang).to_lowercase().contains(&query))
                            })
                            .collect();
                        if matching.is_empty() {
                            continue;
                        }
                        let kind_bytes: u64 = matching.iter().map(|i| i.size).sum();
                        card_frame(pal).show(ui, |ui| {
                            let header = format!(
                                "{}  ({} · {})",
                                kind.label(lang),
                                matching.len(),
                                format_bytes(kind_bytes)
                            );
                            egui::CollapsingHeader::new(egui::RichText::new(header).strong())
                                .default_open(true)
                                .show(ui, |ui| {
                                    for item in matching {
                                        let mut checked = self.ai_selected.contains(&item.id);
                                        ui.horizontal(|ui| {
                                            if ui
                                                .checkbox(
                                                    &mut checked,
                                                    egui::RichText::new(item.display_name(lang))
                                                        .strong(),
                                                )
                                                .changed()
                                            {
                                                if checked {
                                                    self.ai_selected.insert(item.id.clone());
                                                } else {
                                                    self.ai_selected.remove(&item.id);
                                                }
                                            }
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    pill_badge(
                                                        ui,
                                                        &format_bytes(item.size),
                                                        pal.accent,
                                                    );
                                                },
                                            );
                                        });
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "   {}",
                                                item.display_desc(lang)
                                            ))
                                            .color(pal.muted_text)
                                            .small(),
                                        );
                                    }
                                });
                        });
                        ui.add_space(6.0);
                    }
                });
            });
    }

    // --- Page 4: Tweaks ------------------------------------------------------

    fn render_tweaks_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                let Some(db) = &self.tweak_db else {
                    ui.label("WinRules.ini not found.");
                    return;
                };

                let mut categories: Vec<String> = db
                    .rules
                    .iter()
                    .map(|r| r.category.clone())
                    .collect::<HashSet<_>>()
                    .into_iter()
                    .collect();
                categories.sort();

                card_frame(pal).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        egui::ComboBox::from_id_salt("tweak_cat")
                            .selected_text(if self.tweak_category_filter.is_empty() {
                                s.tweaks_all_categories
                            } else {
                                localize_tweak_category(&self.tweak_category_filter, lang)
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut self.tweak_category_filter,
                                    String::new(),
                                    s.tweaks_all_categories,
                                );
                                for c in &categories {
                                    ui.selectable_value(
                                        &mut self.tweak_category_filter,
                                        c.clone(),
                                        localize_tweak_category(c, lang),
                                    );
                                }
                            });

                        ui.checkbox(&mut self.tweak_only_open, s.tweaks_only_open);
                        ui.separator();

                        if ui
                            .add_enabled(!self.busy, egui::Button::new(s.tweaks_scan))
                            .clicked()
                        {
                            self.start_check_tweaks();
                        }
                        if ui
                            .add_enabled(!self.busy, primary_button(s.tweaks_apply, pal))
                            .clicked()
                        {
                            self.start_tweak_action(true);
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new(s.tweaks_reset))
                            .clicked()
                        {
                            self.start_tweak_action(false);
                        }
                        if ui.button(s.tweaks_restart_explorer).clicked() {
                            let _ = TweakDatabase::restart_explorer();
                        }
                    });
                });
                ui.add_space(10.0);

                let Some(db) = &self.tweak_db else { return };
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for rule in &db.rules {
                        if !self.tweak_category_filter.is_empty()
                            && rule.category != self.tweak_category_filter
                        {
                            continue;
                        }
                        let state = self
                            .tweak_states
                            .get(&rule.id)
                            .copied()
                            .unwrap_or(TweakState::Open);
                        if self.tweak_only_open && state == TweakState::Applied {
                            continue;
                        }
                        let name = db.display_name(rule, lang);
                        let detail = db.display_detail(rule, lang);
                        if !query.is_empty()
                            && !name.to_lowercase().contains(&query)
                            && !detail.to_lowercase().contains(&query)
                        {
                            continue;
                        }

                        let mut checked = self.tweak_selected.contains(&rule.id);
                        card_frame(pal).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui
                                    .checkbox(&mut checked, egui::RichText::new(name).strong())
                                    .changed()
                                {
                                    if checked {
                                        self.tweak_selected.insert(rule.id.clone());
                                    } else {
                                        self.tweak_selected.remove(&rule.id);
                                    }
                                }
                                pill_badge(
                                    ui,
                                    localize_tweak_category(&rule.category, lang),
                                    pal.muted_text,
                                );
                                if rule.needs_admin {
                                    pill_badge(ui, s.tweaks_admin_badge, pal.warning);
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| match state {
                                        TweakState::Applied => {
                                            pill_badge(ui, s.tweaks_applied, pal.success)
                                        }
                                        TweakState::Open => {
                                            pill_badge(ui, s.tweaks_open, pal.muted_text)
                                        }
                                    },
                                );
                            });
                            if !detail.is_empty() {
                                ui.add_space(2.0);
                                ui.label(egui::RichText::new(detail).color(pal.muted_text).small());
                            }
                        });
                        ui.add_space(6.0);
                    }
                });
            });
    }

    // --- Page 5: Custom Rules ------------------------------------------------

    fn render_custom_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        egui::SidePanel::left("custom_list")
            .default_width(240.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::same(12.0)),
            )
            .show(ctx, |ui| {
                ui.label(egui::RichText::new(s.custom_title).strong());
                ui.add_space(6.0);
                if self.custom_files.is_empty() {
                    ui.label(egui::RichText::new(s.custom_empty).color(pal.muted_text));
                } else {
                    let mut delete_path: Option<PathBuf> = None;
                    for (name, path) in &self.custom_files {
                        card_frame(pal).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.selectable_label(self.custom_name == *name, name).clicked() {
                                    self.custom_name = name.clone();
                                    self.custom_content =
                                        std::fs::read_to_string(path).unwrap_or_default();
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button(s.custom_delete).clicked() {
                                            delete_path = Some(path.clone());
                                        }
                                    },
                                );
                            });
                        });
                        ui.add_space(4.0);
                    }
                    if let Some(p) = delete_path {
                        let _ = std::fs::remove_file(p);
                        self.custom_files = list_custom_files();
                        self.start_load_entries();
                    }
                }
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                card_frame(pal).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.label(s.custom_name_label);
                        ui.text_edit_singleline(&mut self.custom_name);
                        if ui.button(s.custom_load_template).clicked() {
                            if self.custom_name.trim().is_empty() {
                                self.custom_name = "MyCustomRule".into();
                            }
                            self.custom_content =
                                "[示例缓存清理]\nSection=国产常用软件\nDetectFile=%LocalAppData%\\MyApp\nDefault=True\nFileKey1=%LocalAppData%\\MyApp\\Cache|*.*|RECURSE\n"
                                    .into();
                        }
                        if ui.add(primary_button(s.custom_save, pal)).clicked()
                            && !self.custom_name.trim().is_empty()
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
                                }
                            }
                        }
                    });
                });
                ui.add_space(10.0);
                card_frame(pal).show(ui, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut self.custom_content)
                                .code_editor()
                                .desired_rows(22)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
            });
    }

    // --- Page 6: Settings ----------------------------------------------------

    fn render_settings_tab(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_canvas).inner_margin(Margin::same(16.0)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    card_frame(pal).show(ui, |ui| {
                        ui.label(egui::RichText::new(s.settings_appearance).size(15.0).strong());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(s.settings_language);
                            let mut lang = self.settings.language;
                            egui::ComboBox::from_id_salt("lang_picker")
                                .selected_text(lang.display_name())
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut lang, Lang::ZhCn, "简体中文");
                                    ui.selectable_value(&mut lang, Lang::EnUs, "English");
                                });
                            if lang != self.settings.language {
                                self.settings.language = lang;
                                let _ = self.settings.save();
                            }

                            ui.separator();
                            ui.label(s.settings_theme);
                            let mut theme = self.settings.theme;
                            let theme_text = match theme {
                                ThemeMode::System => s.theme_system,
                                ThemeMode::Light => s.theme_light,
                                ThemeMode::Dark => s.theme_dark,
                            };
                            egui::ComboBox::from_id_salt("theme_picker")
                                .selected_text(theme_text)
                                .show_ui(ui, |ui| {
                                    ui.selectable_value(&mut theme, ThemeMode::System, s.theme_system);
                                    ui.selectable_value(&mut theme, ThemeMode::Light, s.theme_light);
                                    ui.selectable_value(&mut theme, ThemeMode::Dark, s.theme_dark);
                                });
                            if theme != self.settings.theme {
                                self.settings.theme = theme;
                                let _ = self.settings.save();
                                apply_fluent_theme(ctx, theme);
                            }
                        });
                    });

                    ui.add_space(10.0);

                    card_frame(pal).show(ui, |ui| {
                        ui.label(egui::RichText::new(s.settings_databases).size(15.0).strong());
                        ui.add_space(6.0);
                        let mut db_changed = false;
                        if ui
                            .checkbox(&mut self.settings.enable_winapp_cn, s.settings_winapp_cn)
                            .changed()
                        {
                            db_changed = true;
                        }
                        if ui
                            .checkbox(&mut self.settings.enable_winapp2, s.settings_winapp2)
                            .changed()
                        {
                            db_changed = true;
                        }
                        ui.horizontal(|ui| {
                            ui.label(s.settings_custom_db);
                            let cur = self
                                .settings
                                .custom_database_path
                                .as_deref()
                                .unwrap_or("-");
                            ui.monospace(cur);
                            if ui.button(s.settings_browse).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("INI", &["ini"])
                                    .pick_file()
                                {
                                    self.settings.custom_database_path =
                                        Some(p.to_string_lossy().to_string());
                                    db_changed = true;
                                }
                            }
                            if self.settings.custom_database_path.is_some()
                                && ui.button(s.settings_clear).clicked()
                            {
                                self.settings.custom_database_path = None;
                                db_changed = true;
                            }
                        });
                        if db_changed {
                            let _ = self.settings.save();
                            self.start_load_entries();
                        }
                    });

                    ui.add_space(10.0);

                    card_frame(pal).show(ui, |ui| {
                        ui.label(egui::RichText::new(s.settings_exclusions).size(15.0).strong());
                        ui.label(egui::RichText::new(s.settings_exclusions_hint).color(pal.muted_text).small());
                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::TextEdit::multiline(&mut self.exclusions_buf)
                                    .code_editor()
                                    .desired_rows(4)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed()
                        {
                            self.settings.global_exclusions = self
                                .exclusions_buf
                                .lines()
                                .map(|l| l.trim().to_string())
                                .filter(|l| !l.is_empty())
                                .collect();
                            let _ = self.settings.save();
                        }
                    });

                    ui.add_space(10.0);

                    card_frame(pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(s.settings_history).size(15.0).strong());
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(s.settings_clear_history).clicked() {
                                    self.settings.clean_history.clear();
                                    let _ = self.settings.save();
                                }
                            });
                        });
                        ui.add_space(4.0);
                        if self.settings.clean_history.is_empty() {
                            ui.label(egui::RichText::new(s.settings_no_history).color(pal.muted_text));
                        } else {
                            for h in self.settings.clean_history.iter().rev().take(15) {
                                ui.label(format!(
                                    "{}  ·  {}  ·  {} items",
                                    h.timestamp.format("%Y-%m-%d %H:%M"),
                                    format_bytes(h.bytes_freed),
                                    h.items_removed
                                ));
                            }
                        }
                    });

                    ui.add_space(10.0);

                    card_frame(pal).show(ui, |ui| {
                        ui.label(egui::RichText::new(s.settings_backup).size(15.0).strong());
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            if ui.button(s.settings_export).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .set_file_name("wcleaner-settings.json")
                                    .save_file()
                                {
                                    let _ = self.settings.export_to(&p);
                                }
                            }
                            if ui.button(s.settings_import).clicked() {
                                if let Some(p) = rfd::FileDialog::new()
                                    .add_filter("JSON", &["json"])
                                    .pick_file()
                                {
                                    if let Ok(loaded) = AppSettings::import_from(&p) {
                                        self.settings = loaded;
                                        self.exclusions_buf =
                                            self.settings.global_exclusions.join("\n");
                                        apply_fluent_theme(ctx, self.settings.theme);
                                        self.start_load_entries();
                                    }
                                }
                            }
                            if is_portable_mode() {
                                pill_badge(ui, "Portable Mode", pal.success);
                            }
                        });
                        ui.separator();
                        ui.label(egui::RichText::new(s.settings_about).size(15.0).strong());
                        ui.label(format!("WCleaner v{}", env!("CARGO_PKG_VERSION")));
                        ui.label(egui::RichText::new(s.about_desc).color(pal.muted_text));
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

        let (count, bytes) = match &action {
            ConfirmAction::PermanentDeleteDuplicates(p, b) => (p.len(), *b),
            ConfirmAction::PermanentDeleteAiCache(i, b) => (i.len(), *b),
        };

        let mut open = true;
        egui::Window::new(s.dup_confirm_perm_title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_min_width(360.0);
                let msg = if lang == Lang::ZhCn {
                    format!(
                        "即将永久删除 {} 个项目（共 {}），此操作无法通过回收站恢复，确认继续吗？",
                        count,
                        format_bytes(bytes)
                    )
                } else {
                    format!(
                        "Permanently delete {} items ({})? This bypasses the Recycle Bin and cannot be undone.",
                        count,
                        format_bytes(bytes)
                    )
                };
                ui.label(msg);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui.add(danger_button(s.dup_confirm_perm_ok, pal)).clicked() {
                        match action {
                            ConfirmAction::PermanentDeleteDuplicates(paths, _) => {
                                self.start_delete_duplicates(paths, DeleteMode::Permanent);
                            }
                            ConfirmAction::PermanentDeleteAiCache(items, _) => {
                                self.start_clean_ai_cache(items, DeleteMode::Permanent);
                            }
                        }
                        self.confirm_modal = None;
                    }
                    if ui.button(s.btn_cancel).clicked() {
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
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();
        if self.busy {
            ctx.request_repaint();
        }

        let pal = Palette::for_ctx(ctx);
        self.render_sidebar(ctx, pal);
        self.render_top_header(ctx, pal);
        self.render_status_bar(ctx, pal);

        match self.tab {
            ActiveTab::Cleaner => self.render_cleaner_tab(ctx, pal),
            ActiveTab::Duplicates => self.render_duplicates_tab(ctx, pal),
            ActiveTab::AiCache => self.render_ai_cache_tab(ctx, pal),
            ActiveTab::Tweaks => self.render_tweaks_tab(ctx, pal),
            ActiveTab::Custom => self.render_custom_tab(ctx, pal),
            ActiveTab::Settings => self.render_settings_tab(ctx, pal),
        }

        self.render_confirm_modal(ctx, pal);

        if let Some((title, src)) = self.source_modal.clone() {
            let mut open = true;
            egui::Window::new(title)
                .open(&mut open)
                .default_width(520.0)
                .show(ctx, |ui| {
                    let mut text = src;
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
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
    }
}

fn load_tweak_db() -> Option<TweakDatabase> {
    let rules = resolve_data_file("tweaks/WinRules.ini")
        .or_else(|| resolve_data_file("WinRules.ini"))?;
    let lang = resolve_data_file("tweaks/Lang/zh-CN.ini");
    TweakDatabase::load(&rules, lang.as_deref()).ok()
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
            .with_title("WCleaner — Windows 清理与系统优化")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([900.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WCleaner",
        native_options,
        Box::new(|cc| Ok(Box::new(WCleanerApp::new(cc)))),
    )
}
