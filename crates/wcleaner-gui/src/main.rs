#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod theme;

use eframe::egui::{self, Color32, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use theme::{
    action_pill_button, apply_theme, draw_brand_badge, draw_hero_dot_matrix, draw_hero_orb,
    draw_mini_ring, draw_mini_sparkline, draw_square_tag, draw_subtle_tag, draw_vec_icon,
    draw_vector_checkbox, icon_button, segmented_pills, Palette, VecIcon,
};
use wcleaner_core::ai_cache::{
    clean_ai_cache_items, scan_ai_and_build_caches, AiCacheItem, AiCacheKind,
};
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
use wcleaner_core::{
    custom_rules_dir, ensure_dir, is_portable_mode, resolve_data_file, EMBEDDED_WINAPP2_INI,
    EMBEDDED_WINAPP_CN_INI,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Cleaner,
    Duplicates,
    AiCache,
    Tweaks,
    Custom,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CleanerFilter {
    DefaultSafe,
    ChineseApps,
    AllRules,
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
enum TweakFilter {
    All,
    Open,
    Applied,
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
        deleted_paths: Vec<PathBuf>,
        mode: DeleteMode,
    },
    AiCacheScanned(Vec<AiCacheItem>),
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
    expanded_scan_entry: Option<String>,
    source_modal: Option<(String, String)>,

    // Duplicates state
    dup_filter: DupFilter,
    dup_options: DuplicateScanOptions,
    dup_groups: Vec<DuplicateGroup>,
    dup_selected: HashSet<PathBuf>,
    expanded_dup_group: Option<String>,

    // AI & Build Cache state
    ai_filter: AiFilter,
    ai_project_roots: Vec<PathBuf>,
    ai_items: Vec<AiCacheItem>,
    ai_selected: HashSet<String>,

    // Tweaks state
    tweak_filter: TweakFilter,
    tweak_db: Option<TweakDatabase>,
    tweak_states: HashMap<String, TweakState>,
    tweak_selected: HashSet<String>,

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
    toast: Option<(String, ToastKind)>,
    ai_scanned_once: bool,
    cancel_flag: Arc<AtomicBool>,
    rx: Option<Receiver<WorkerEvent>>,
}

impl WCleanerApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        install_chinese_fonts(&cc.egui_ctx);
        let mut settings = AppSettings::load();
        // Default to crisp Light mode (matching reference design) unless user explicitly picked Dark
        if settings.theme == ThemeMode::System {
            settings.theme = ThemeMode::Light;
        }
        apply_theme(&cc.egui_ctx, settings.theme);

        let exclusions_buf = settings.global_exclusions.join("\n");
        let tweak_db = Some(TweakDatabase::load_default());
        let custom_files = list_custom_files();

        let mut app = Self {
            tab: ActiveTab::Cleaner,
            last_main_tab: ActiveTab::Cleaner,
            settings,
            search_query: String::new(),
            cleaner_filter: CleanerFilter::DefaultSafe,
            entries: Vec::new(),
            selected_entries: HashSet::new(),
            total_parsed_rules: 0,
            scan_results: Vec::new(),
            expanded_scan_entry: None,
            source_modal: None,
            dup_filter: DupFilter::All,
            dup_options: DuplicateScanOptions::default(),
            dup_groups: Vec::new(),
            dup_selected: HashSet::new(),
            expanded_dup_group: None,
            ai_filter: AiFilter::All,
            ai_project_roots: Vec::new(),
            ai_items: Vec::new(),
            ai_selected: HashSet::new(),
            tweak_filter: TweakFilter::All,
            tweak_db,
            tweak_states: HashMap::new(),
            tweak_selected: HashSet::new(),
            custom_files,
            custom_name: String::new(),
            custom_content: String::new(),
            exclusions_buf,
            confirm_modal: None,
            busy: false,
            status_text: String::new(),
            toast: None,
            ai_scanned_once: false,
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
        };

        app.start_load_entries();
        app
    }

    // --- Background Workers --------------------------------------------------

    fn start_load_entries(&mut self) {
        self.busy = true;
        self.scan_results.clear();
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在加载规则库…".into()
        } else {
            "Loading rules…".into()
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
            let detected: Vec<CleanerEntry> =
                raw.into_iter().filter(|e| detector.is_installed(e)).collect();

            let _ = tx.send(WorkerEvent::LoadedEntries {
                detected,
                total_parsed,
            });
        });
    }

    fn start_scan(&mut self) {
        let mut picked: Vec<CleanerEntry> = self
            .entries
            .iter()
            .filter(|e| self.selected_entries.contains(&e.name))
            .cloned()
            .collect();

        // If user clicked Scan without manually ticking items, automatically scan visible entries
        if picked.is_empty() {
            picked = self
                .entries
                .iter()
                .filter(|e| match self.cleaner_filter {
                    CleanerFilter::ChineseApps => {
                        resolve_category(e).key == "国产常用软件"
                            || e.source_file.eq_ignore_ascii_case("winapp_cn.ini")
                    }
                    CleanerFilter::DefaultSafe => e.default_selected,
                    _ => true,
                })
                .cloned()
                .collect();
            for e in &picked {
                self.selected_entries.insert(e.name.clone());
            }
        }

        if picked.is_empty() {
            let msg = strings(self.settings.language).status_nothing_selected.to_string();
            self.status_text = msg.clone();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }

        self.busy = true;
        self.scan_results.clear();
        self.toast = None;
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
            let msg = if self.settings.language == Lang::ZhCn {
                "请先点击“+ 目录”或下方快捷目录（下载/桌面/文档）添加扫描路径".to_string()
            } else {
                "Please add at least one folder to scan.".to_string()
            };
            self.status_text = msg.clone();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.toast = None;
        self.dup_groups.clear();
        self.dup_selected.clear();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在扫描重复文件…".into()
        } else {
            "Scanning duplicates…".into()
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
            let msg = strings(self.settings.language).status_nothing_selected.to_string();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.status_text = strings(self.settings.language).status_cleaning.into();
        let (tx, rx) = mpsc::channel();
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
        });
    }

    fn start_scan_ai_cache(&mut self) {
        self.busy = true;
        self.ai_scanned_once = true;
        self.toast = None;
        self.ai_items.clear();
        self.ai_selected.clear();
        self.cancel_flag.store(false, Ordering::Relaxed);
        self.status_text = if self.settings.language == Lang::ZhCn {
            "正在扫描 AI 与编译缓存…".into()
        } else {
            "Scanning AI & build caches…".into()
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
            let msg = strings(self.settings.language).status_nothing_selected.to_string();
            self.toast = Some((msg, ToastKind::Warning));
            return;
        }
        self.busy = true;
        self.status_text = strings(self.settings.language).status_cleaning.into();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let cleaned_ids: Vec<String> = items.iter().map(|i| i.id.clone()).collect();
            let summary = clean_ai_cache_items(&items, mode);
            let _ = tx.send(WorkerEvent::AiCacheCleaned {
                summary,
                cleaned_ids,
                mode,
            });
        });
    }

    fn start_check_tweaks(&mut self, silent: bool) {
        let Some(db) = &self.tweak_db else { return };
        self.busy = true;
        if !silent {
            self.toast = None;
            self.status_text = if self.settings.language == Lang::ZhCn {
                "正在检查系统优化项…".into()
            } else {
                "Checking tweaks…".into()
            };
        }

        let rules = db.rules.clone();
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);

        std::thread::spawn(move || {
            let states: Vec<(String, TweakState)> = rules
                .iter()
                .map(|r| (r.id.clone(), TweakDatabase::check_state(r)))
                .collect();
            let _ = tx.send(WorkerEvent::TweaksChecked { states, silent });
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
                        format!("已就绪 · 识别 {} 项", count)
                    } else {
                        format!("Ready · {} detected", count)
                    };
                }
                WorkerEvent::ScanFinished(results) => {
                    let total_bytes: u64 = results.iter().map(|r| r.total_bytes).sum();
                    let total_files: usize = results.iter().map(|r| r.files.len()).sum();
                    self.scan_results = results;
                    if !self.scan_results.is_empty() {
                        self.cleaner_filter = CleanerFilter::ScanResults;
                        let msg = if lang == Lang::ZhCn {
                            format!(
                                "扫描完成：发现 {} 个可清理条目（{} 文件），预计可释放 {}，点击“清理”执行删除",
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
                        self.status_text = format!("可释放 {}", format_bytes(total_bytes));
                        self.toast = Some((msg, ToastKind::Info));
                    } else {
                        let msg = if lang == Lang::ZhCn {
                            "扫描完成：所选条目非常干净，未发现需要清理的文件".to_string()
                        } else {
                            "Scan complete: no junk files found.".to_string()
                        };
                        self.status_text = msg.clone();
                        self.toast = Some((msg, ToastKind::Success));
                    }
                }
                WorkerEvent::CleanFinished {
                    freed_bytes,
                    deleted_items,
                    skipped_files,
                } => {
                    self.scan_results.clear();
                    self.settings.record_clean(freed_bytes, deleted_items);
                    let msg = if lang == Lang::ZhCn {
                        if skipped_files > 0 {
                            format!(
                                "清理完成：删除 {} 项，释放 {}（跳过 {} 个正在占用的文件）",
                                deleted_items,
                                format_bytes(freed_bytes),
                                skipped_files
                            )
                        } else {
                            format!(
                                "清理完成：成功删除 {} 项，共释放 {}",
                                deleted_items,
                                format_bytes(freed_bytes)
                            )
                        }
                    } else {
                        format!(
                            "Cleaned {} items · Freed {} ({} skipped)",
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    };
                    self.status_text = msg.clone();
                    self.toast = Some((msg, ToastKind::Success));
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
                            "找到 {} 组重复文件，可释放 {}（已智能勾选 {} 个冗余副本，点击分组可展开调整）",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    } else {
                        format!(
                            "Found {} groups ({} reclaimable, {} auto-selected)",
                            count,
                            format_bytes(total_reclaim),
                            self.dup_selected.len()
                        )
                    };
                    self.status_text = msg.clone();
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
                        g.files
                            .retain(|f| !removed.contains(&f.path.to_string_lossy().to_ascii_lowercase()));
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
                    self.status_text = msg.clone();
                    let kind = if summary.failed_count > 0 {
                        ToastKind::Warning
                    } else {
                        ToastKind::Success
                    };
                    self.toast = Some((msg, kind));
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
                            "未检测到可清理的 AI/编译缓存（可点击“+ 项目目录”扫描代码编译产物）".to_string()
                        } else {
                            "No AI/build caches found.".to_string()
                        }
                    } else if lang == Lang::ZhCn {
                        format!(
                            "发现 {} 项 AI/编译缓存，总计 {}（已默认勾选 {} 项安全缓存）",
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
                    self.status_text = msg.clone();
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
                    // Refresh remaining items in-memory (drop deleted paths, recompute size for partial folders)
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
                            "AI 与编译缓存已移入回收站 {} 项，释放 {}（跳过占用 {}）",
                            summary.deleted_count,
                            format_bytes(summary.freed_bytes),
                            summary.failed_count
                        ),
                        (Lang::ZhCn, DeleteMode::Permanent) => format!(
                            "AI 与编译缓存已永久删除 {} 项，释放 {}（跳过占用 {}）",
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
                    self.status_text = msg.clone();
                    let kind = if summary.deleted_count == 0 && summary.failed_count > 0 {
                        ToastKind::Warning
                    } else {
                        ToastKind::Success
                    };
                    self.toast = Some((msg, kind));
                }
                WorkerEvent::TweaksChecked { states, silent } => {
                    let count = states.len();
                    self.tweak_states = states.into_iter().collect();
                    if !silent {
                        let msg = if lang == Lang::ZhCn {
                            format!("已检查 {} 项系统优化设置", count)
                        } else {
                            format!("{} tweaks checked", count)
                        };
                        self.status_text = msg;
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
                            format!(" · 失败 {} 项（请以管理员身份运行 WCleaner）", failed)
                        } else {
                            format!(" · {} failed (run as Administrator)", failed)
                        });
                    }
                    if needs_explorer {
                        note.push_str(" · 建议点击“重启桌面”生效");
                    } else if needs_reboot {
                        note.push_str(" · 部分设置需重启电脑生效");
                    }
                    self.status_text = note.clone();
                    let kind = if failed > 0 {
                        ToastKind::Warning
                    } else {
                        ToastKind::Success
                    };
                    self.toast = Some((note, kind));
                    self.tweak_selected.clear();
                    self.start_check_tweaks(true);
                }
            }
        }
    }

    // --- 1. Top Bar (Matching Screenshot 2) ----------------------------------

    fn render_top_bar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_page)
                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                    .inner_margin(Margin::symmetric(14.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    draw_brand_badge(ui, pal);
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new("WCleaner")
                            .size(15.5)
                            .strong()
                            .color(pal.text_primary),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let settings_tip = if lang == Lang::ZhCn { "设置" } else { "Settings" };
                        if icon_button(
                            ui,
                            pal,
                            VecIcon::Gear,
                            self.tab == ActiveTab::Settings,
                            settings_tip,
                        )
                        .clicked()
                        {
                            self.tab = if self.tab == ActiveTab::Settings {
                                self.last_main_tab
                            } else {
                                ActiveTab::Settings
                            };
                        }

                        let custom_tip = if lang == Lang::ZhCn {
                            "自定义规则"
                        } else {
                            "Custom Rules"
                        };
                        if icon_button(
                            ui,
                            pal,
                            VecIcon::Code,
                            self.tab == ActiveTab::Custom,
                            custom_tip,
                        )
                        .clicked()
                        {
                            self.tab = if self.tab == ActiveTab::Custom {
                                self.last_main_tab
                            } else {
                                self.custom_files = list_custom_files();
                                ActiveTab::Custom
                            };
                        }

                        let lang_label = match lang {
                            Lang::ZhCn => "中",
                            Lang::EnUs => "EN",
                        };
                        let lang_btn = egui::Button::new(
                            egui::RichText::new(lang_label)
                                .size(12.0)
                                .strong()
                                .color(pal.text_secondary),
                        )
                        .fill(pal.bg_subtle)
                        .stroke(Stroke::NONE)
                        .rounding(Rounding::same(6.0))
                        .min_size(Vec2::new(28.0, 26.0));
                        if ui.add(lang_btn).clicked() {
                            self.settings.language = match lang {
                                Lang::ZhCn => Lang::EnUs,
                                Lang::EnUs => Lang::ZhCn,
                            };
                            let _ = self.settings.save();
                        }
                    });
                });
            });
    }

    // --- 2. Hero Card (Dot-Matrix + Metrics + Interactive Radar Orb) ---------

    fn render_hero_card(&mut self, ui: &mut egui::Ui, pal: Palette, time: f64) {
        let lang = self.settings.language;

        let (hero_title, sub_metric, sub_tag, sub_state, stat1_a, stat1_b) = match self.tab {
            ActiveTab::Cleaner => {
                let reclaim: u64 = self.scan_results.iter().map(|r| r.total_bytes).sum();
                let files: usize = self.scan_results.iter().map(|r| r.files.len()).sum();
                let state = if self.busy {
                    if lang == Lang::ZhCn { "扫描中" } else { "Scanning" }
                } else if !self.scan_results.is_empty() {
                    if lang == Lang::ZhCn { "待清理" } else { "Ready to clean" }
                } else if lang == Lang::ZhCn {
                    "已就绪"
                } else {
                    "Ready"
                };
                (
                    "WCleaner".to_string(),
                    format!("{} 项", self.entries.len()),
                    format!("{} 规则", self.total_parsed_rules),
                    state.to_string(),
                    format_bytes(reclaim),
                    format!("{} 文件", files),
                )
            }
            ActiveTab::Duplicates => {
                let reclaim: u64 = self.dup_groups.iter().map(|g| g.reclaimable_bytes).sum();
                let sel_count = self.dup_selected.len();
                (
                    if lang == Lang::ZhCn { "重复文件" } else { "Duplicates" }.to_string(),
                    format!("{} 组", self.dup_groups.len()),
                    format!("{} 目录", self.dup_options.roots.len()),
                    if self.busy {
                        if lang == Lang::ZhCn { "查找中" } else { "Scanning" }
                    } else if lang == Lang::ZhCn {
                        "安全回收站"
                    } else {
                        "Recycle Bin"
                    }
                    .to_string(),
                    format_bytes(reclaim),
                    format!("已选 {} 项", sel_count),
                )
            }
            ActiveTab::AiCache => {
                let total: u64 = self.ai_items.iter().map(|i| i.size).sum();
                let sel_bytes: u64 = self
                    .ai_items
                    .iter()
                    .filter(|i| self.ai_selected.contains(&i.id))
                    .map(|i| i.size)
                    .sum();
                (
                    if lang == Lang::ZhCn { "AI 与编译缓存" } else { "AI & Build Cache" }
                        .to_string(),
                    format!("{} 项", self.ai_items.len()),
                    format!("{} 项目", self.ai_project_roots.len()),
                    if self.busy {
                        if lang == Lang::ZhCn { "分析中" } else { "Scanning" }
                    } else if lang == Lang::ZhCn {
                        "智能识别"
                    } else {
                        "Smart Detect"
                    }
                    .to_string(),
                    format_bytes(total),
                    format!("已选 {}", format_bytes(sel_bytes)),
                )
            }
            ActiveTab::Tweaks => {
                let total = self.tweak_db.as_ref().map(|d| d.rules.len()).unwrap_or(0);
                let applied = self
                    .tweak_states
                    .values()
                    .filter(|&&s| s == TweakState::Applied)
                    .count();
                (
                    if lang == Lang::ZhCn { "系统优化" } else { "System Tweaks" }.to_string(),
                    format!("{} 已应用", applied),
                    format!("{} 规则", total),
                    if self.busy {
                        if lang == Lang::ZhCn { "检查中" } else { "Checking" }
                    } else if lang == Lang::ZhCn {
                        "注册表安全"
                    } else {
                        "Safe Registry"
                    }
                    .to_string(),
                    format!("{} 未应用", total.saturating_sub(applied)),
                    format!("已选 {} 项", self.tweak_selected.len()),
                )
            }
            _ => (
                "WCleaner".to_string(),
                "".to_string(),
                "".to_string(),
                "".to_string(),
                "".to_string(),
                "".to_string(),
            ),
        };

        let lifetime_bytes: u64 = self
            .settings
            .clean_history
            .iter()
            .map(|h| h.bytes_freed)
            .sum();
        let lifetime_runs = self.settings.clean_history.len();

        let frame_resp = egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(16.0, 12.0))
            .show(ui, |ui| {
                let bg_rect = ui.max_rect();
                draw_hero_dot_matrix(ui.painter(), bg_rect, pal);

                ui.horizontal(|ui| {
                    // Left metrics block
                    ui.vertical(|ui| {
                        ui.set_min_width((ui.available_width() - 114.0).max(200.0));

                        // Status dot + Large Title
                        ui.horizontal(|ui| {
                            let dot_col = if self.busy { pal.accent } else { pal.green };
                            let (dot_rect, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.5, dot_col);
                            ui.label(
                                egui::RichText::new(&hero_title)
                                    .size(21.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                        });

                        ui.add_space(2.0);

                        // Colored sub-info line (like `152ms · VLESS · 已连接`)
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&sub_metric).size(13.5).strong().color(pal.green));
                            ui.label(egui::RichText::new("·").color(pal.text_muted));
                            ui.label(egui::RichText::new(&sub_tag).size(13.5).color(pal.text_secondary));
                            ui.label(egui::RichText::new("·").color(pal.text_muted));
                            ui.label(egui::RichText::new(&sub_state).size(13.5).strong().color(pal.green));
                        });

                        ui.add_space(6.0);
                        // Thin divider under subtitle
                        let (sep_rect, _) = ui.allocate_exact_size(
                            Vec2::new((ui.available_width() - 12.0).max(160.0), 1.0),
                            Sense::hover(),
                        );
                        ui.painter().line_segment(
                            [sep_rect.left_center(), sep_rect.right_center()],
                            Stroke::new(1.0_f32, pal.border_light),
                        );
                        ui.add_space(6.0);

                        // Live metrics row 1 (mini sparkline + current scan metrics)
                        ui.horizontal(|ui| {
                            draw_mini_sparkline(ui, pal);
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new("↓").color(pal.green).strong());
                            ui.label(egui::RichText::new(&stat1_a).strong().size(13.5));
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new("↑").color(pal.accent).strong());
                            ui.label(egui::RichText::new(&stat1_b).strong().size(13.5));
                        });

                        ui.add_space(3.0);

                        // Live metrics row 2 (mini ring + cumulative freed stats)
                        ui.horizontal(|ui| {
                            draw_mini_ring(ui, pal);
                            ui.label(
                                egui::RichText::new(if lang == Lang::ZhCn { "累计" } else { "Total" })
                                    .size(12.5)
                                    .color(pal.text_secondary),
                            );
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new("↓").color(pal.green).strong());
                            ui.label(
                                egui::RichText::new(format_bytes(lifetime_bytes))
                                    .strong()
                                    .size(13.5),
                            );
                            ui.add_space(10.0);
                            ui.label(egui::RichText::new("↑").color(pal.accent).strong());
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} {}",
                                    lifetime_runs,
                                    if lang == Lang::ZhCn { "次" } else { "runs" }
                                ))
                                .strong()
                                .size(13.5),
                            );
                        });
                    });

                    // Right interactive radar orb
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let orb_tip = if self.busy {
                            if lang == Lang::ZhCn { "点击取消" } else { "Click to cancel" }
                        } else if lang == Lang::ZhCn {
                            "点击一键扫描"
                        } else {
                            "Click to scan"
                        };
                        if draw_hero_orb(ui, pal, self.busy, time)
                            .on_hover_text(orb_tip)
                            .clicked()
                        {
                            if self.busy {
                                self.cancel_flag.store(true, Ordering::Relaxed);
                            } else {
                                match self.tab {
                                    ActiveTab::Cleaner => self.start_scan(),
                                    ActiveTab::Duplicates => self.start_scan_duplicates(),
                                    ActiveTab::AiCache => self.start_scan_ai_cache(),
                                    ActiveTab::Tweaks => self.start_check_tweaks(false),
                                    _ => {}
                                }
                            }
                        }
                    });
                });
            });

        // Bottom hairline of hero card
        let rect = frame_resp.response.rect;
        ui.painter().line_segment(
            [Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom())],
            Stroke::new(1.0_f32, pal.border_light),
        );
    }

    // --- 3. Bottom Joined Navigation Bar + Theme Toggle (Screenshot 2) -------

    fn render_bottom_bar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        egui::TopBottomPanel::bottom("bottom_nav")
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Joined segmented navigation container (matches `节点 | 连接 | 订阅`)
                    let tabs = [
                        (ActiveTab::Cleaner, VecIcon::Globe, if lang == Lang::ZhCn { "清理" } else { "Clean" }),
                        (ActiveTab::Duplicates, VecIcon::Layers, if lang == Lang::ZhCn { "重复" } else { "Dups" }),
                        (ActiveTab::AiCache, VecIcon::Spark, if lang == Lang::ZhCn { "AI缓存" } else { "AI" }),
                        (ActiveTab::Tweaks, VecIcon::Wrench, if lang == Lang::ZhCn { "优化" } else { "Tweaks" }),
                    ];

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
                                        egui::FontId::proportional(13.0),
                                        col,
                                    );
                                    let w = galley.size().x + 38.0;
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), Sense::click());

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
                                            [Pos2::new(rect.left(), rect.top() + 5.0), Pos2::new(rect.left(), rect.bottom() - 5.0)],
                                            Stroke::new(1.0_f32, pal.border),
                                        );
                                    }

                                    let ic_rect = Rect::from_center_size(
                                        Pos2::new(rect.left() + 16.0, rect.center().y),
                                        Vec2::splat(13.0),
                                    );
                                    draw_vec_icon(ui.painter(), ic_rect, icon, col);
                                    ui.painter().galley(
                                        Pos2::new(rect.left() + 27.0, rect.center().y - galley.size().y * 0.5),
                                        galley,
                                        col,
                                    );

                                    if resp.clicked() {
                                        self.tab = t;
                                        self.last_main_tab = t;
                                        if t == ActiveTab::Tweaks && self.tweak_states.is_empty() && !self.busy {
                                            self.start_check_tweaks(false);
                                        }
                                        if t == ActiveTab::AiCache && !self.ai_scanned_once && !self.busy {
                                            self.start_scan_ai_cache();
                                        }
                                    }
                                }
                            });
                        });

                    // Right standalone Theme toggle button (matches `🌙 暗色`)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let (icon, label, next_mode) = if pal.dark {
                            (
                                VecIcon::Sun,
                                if lang == Lang::ZhCn { "亮色" } else { "Light" },
                                ThemeMode::Light,
                            )
                        } else {
                            (
                                VecIcon::Moon,
                                if lang == Lang::ZhCn { "暗色" } else { "Dark" },
                                ThemeMode::Dark,
                            )
                        };
                        let ic_col = if pal.dark { pal.orange } else { pal.purple };
                        if action_pill_button(ui, pal, icon, ic_col, label, false, false, true).clicked() {
                            self.settings.theme = next_mode;
                            let _ = self.settings.save();
                            apply_theme(ctx, next_mode);
                        }
                    });
                });
            });
    }

    // --- Shared Search Input Row (Exact Match to Screenshot 2) ---------------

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

    // --- Tab 1: Cleaner Body -------------------------------------------------

    fn render_cleaner_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        // Mode segmented pills
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let opts = if lang == Lang::ZhCn {
                        [
                            (CleanerFilter::DefaultSafe, "默认安全"),
                            (CleanerFilter::ChineseApps, "国产软件"),
                            (CleanerFilter::AllRules, "全部规则"),
                            (CleanerFilter::ScanResults, "扫描结果"),
                        ]
                    } else {
                        [
                            (CleanerFilter::DefaultSafe, "Safe"),
                            (CleanerFilter::ChineseApps, "CN Apps"),
                            (CleanerFilter::AllRules, "All"),
                            (CleanerFilter::ScanResults, "Results"),
                        ]
                    };
                    segmented_pills(ui, pal, &mut self.cleaner_filter, &opts);
                });
            });
        draw_hairline(ui, pal);

        // Action row (left title + right pill buttons)
        let query = self.search_query.to_lowercase();
        let filtered_indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let cat = resolve_category(e);
                let mode_ok = match self.cleaner_filter {
                    CleanerFilter::DefaultSafe => e.default_selected,
                    CleanerFilter::ChineseApps => {
                        cat.key == "国产常用软件" || e.source_file.eq_ignore_ascii_case("winapp_cn.ini")
                    }
                    CleanerFilter::AllRules => true,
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
                        format!("{} ({})", if lang == Lang::ZhCn { "扫描结果" } else { "Results" }, count_shown)
                    } else {
                        format!("{} ({})", if lang == Lang::ZhCn { "清理项目" } else { "Entries" }, count_shown)
                    };
                    ui.label(egui::RichText::new(heading).size(14.0).strong());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let all_selected = !filtered_indices.is_empty()
                            && filtered_indices
                                .iter()
                                .all(|&i| self.selected_entries.contains(&self.entries[i].name));
                        let sel_label = if all_selected { s.select_none } else { s.select_all };
                        if action_pill_button(ui, pal, VecIcon::Sort, pal.text_secondary, sel_label, false, false, !self.busy).clicked() {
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

                        let has_results = !self.scan_results.is_empty();
                        if action_pill_button(
                            ui,
                            pal,
                            VecIcon::Trash,
                            if has_results { pal.accent } else { pal.text_muted },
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
                            VecIcon::Bolt,
                            pal.orange,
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

        // Search input
        self.render_search_bar(ui, pal, s.search_placeholder);

        // Flat list body
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.cleaner_filter == CleanerFilter::ScanResults {
                if self.scan_results.is_empty() {
                    render_empty_state(ui, pal, s.no_results_hint);
                    return;
                }
                let mut new_exclusion: Option<String> = None;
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
                            .inner_margin(Margin::symmetric(18.0, 8.0))
                            .show(ui, |ui| {
                                for f in r.files.iter().take(60) {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(format!("{} ({})", f.path, format_bytes(f.size)))
                                                .small()
                                                .color(pal.text_secondary),
                                        );
                                        if ui.small_button(s.exclude_file).clicked() {
                                            new_exclusion = Some(format!("FILE|{}", f.path));
                                        }
                                    });
                                }
                                if r.files.len() > 60 {
                                    ui.label(
                                        egui::RichText::new(format!("… 其余 {} 个文件", r.files.len() - 60))
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                }
                            });
                    }
                }
                if let Some(ex) = new_exclusion {
                    if !self.settings.global_exclusions.contains(&ex) {
                        self.settings.global_exclusions.push(ex);
                        self.exclusions_buf = self.settings.global_exclusions.join("\n");
                        let _ = self.settings.save();
                    }
                }
            } else {
                if filtered_indices.is_empty() {
                    render_empty_state(
                        ui,
                        pal,
                        if lang == Lang::ZhCn { "无匹配条目" } else { "No matching entries" },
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
                    } else if selected {
                        if lang == Lang::ZhCn { "已选" } else { "On" }.into()
                    } else {
                        "—".into()
                    };
                    let right_col = if scan_sizes.contains_key(entry.name.as_str()) || selected {
                        pal.green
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

        // Mode segmented pills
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

        // Action bar
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Folder,
                        pal.accent,
                        if lang == Lang::ZhCn { "+ 目录" } else { "+ Folder" },
                        false,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            if !self.dup_options.roots.contains(&dir) {
                                self.dup_options.roots.push(dir);
                            }
                        }
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Bolt,
                        pal.orange,
                        if lang == Lang::ZhCn { "查找" } else { "Scan" },
                        false,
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
                        VecIcon::Sliders,
                        pal.accent,
                        if lang == Lang::ZhCn { "智能选" } else { "Auto" },
                        false,
                        false,
                        !self.dup_groups.is_empty(),
                    )
                    .clicked()
                    {
                        self.dup_selected = smart_select_duplicates(&self.dup_groups);
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Trash,
                        pal.accent,
                        if lang == Lang::ZhCn { "回收站" } else { "Recycle" },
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
                        VecIcon::Trash,
                        pal.red,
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

                // Compact folder preset & active chips strip
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, dir) in [
                        (s.dup_preset_downloads, dirs::download_dir()),
                        (s.dup_preset_desktop, dirs::desktop_dir()),
                        (s.dup_preset_documents, dirs::document_dir()),
                    ] {
                        if let Some(d) = dir {
                            let active = self.dup_options.roots.contains(&d);
                            if ui.selectable_label(active, format!("+ {}", label)).clicked() {
                                if active {
                                    self.dup_options.roots.retain(|x| x != &d);
                                } else {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                    }
                    ui.separator();
                    ui.checkbox(&mut self.dup_options.verify_content_hash, "SHA-256");
                });

                if !self.dup_options.roots.is_empty() {
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.dup_options.roots.iter().enumerate() {
                            if ui
                                .small_button(format!("{}  ×", r.to_string_lossy()))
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
                    DuplicateReason::SameContent | DuplicateReason::SameSize => ("MD5", pal.red),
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
                        .inner_margin(Margin::symmetric(16.0, 6.0))
                        .show(ui, |ui| {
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
                                        draw_subtle_tag(ui, pal, s.dup_keep_badge);
                                    }
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            ui.label(
                                                egui::RichText::new(format_bytes(item.size))
                                                    .small()
                                                    .color(pal.text_muted),
                                            );
                                        },
                                    );
                                });
                            }
                        });
                    draw_hairline(ui, pal);
                }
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
                        VecIcon::Folder,
                        pal.accent,
                        if lang == Lang::ZhCn { "+ 项目目录" } else { "+ Project" },
                        false,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                            if !self.ai_project_roots.contains(&dir) {
                                self.ai_project_roots.push(dir);
                            }
                        }
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Bolt,
                        pal.orange,
                        if lang == Lang::ZhCn { "扫描" } else { "Scan" },
                        false,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_scan_ai_cache();
                    }

                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Trash,
                        pal.accent,
                        if lang == Lang::ZhCn { "回收站" } else { "Recycle" },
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
                        VecIcon::Trash,
                        pal.red,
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

                if !self.ai_project_roots.is_empty() {
                    ui.add_space(4.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.ai_project_roots.iter().enumerate() {
                            if ui.small_button(format!("{}  ×", r.to_string_lossy())).clicked() {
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
                render_empty_state(ui, pal, s.ai_empty_hint);
                return;
            }

            for item in visible {
                let selected = self.ai_selected.contains(&item.id);
                let (code, col, tag) = match item.kind {
                    AiCacheKind::AiTools => ("AI", pal.purple, "AI工具"),
                    AiCacheKind::AiModelsAndGpu => ("GPU", pal.accent, "模型/GPU"),
                    AiCacheKind::PackageManagers => ("PKG", pal.green, "包缓存"),
                    AiCacheKind::BuildArtifacts => ("BLD", pal.orange, "编译产物"),
                    AiCacheKind::AiTempFiles => ("TMP", pal.red, "临时文件"),
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    selected,
                    true,
                    code,
                    col,
                    item.display_name(lang),
                    tag,
                    &format_bytes(item.size),
                    if selected { pal.green } else { pal.text_secondary },
                );
                if resp.on_hover_text(item.display_desc(lang)).clicked() {
                    if selected {
                        self.ai_selected.remove(&item.id);
                    } else {
                        self.ai_selected.insert(item.id.clone());
                    }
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
                        VecIcon::Bolt,
                        pal.orange,
                        if lang == Lang::ZhCn { "检查" } else { "Check" },
                        false,
                        false,
                        !self.busy,
                    )
                    .clicked()
                    {
                        self.start_check_tweaks(false);
                    }
                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Sliders,
                        pal.accent,
                        if lang == Lang::ZhCn { "应用" } else { "Apply" },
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
                        VecIcon::Sort,
                        pal.text_secondary,
                        if lang == Lang::ZhCn { "还原" } else { "Reset" },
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
                        VecIcon::Wrench,
                        pal.text_secondary,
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
        let Some(db) = &self.tweak_db else {
            render_empty_state(ui, pal, "WinRules.ini not found.");
            return;
        };

        egui::ScrollArea::vertical().show(ui, |ui| {
            for rule in &db.rules {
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
                let name = db.display_name(rule, lang);
                let detail = db.display_detail(rule, lang);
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
                        self.tweak_selected.insert(rule.id.clone());
                    }
                }
            }
        });
    }

    // --- Overlay Views: Custom Rules & Settings ------------------------------

    fn render_custom_view(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let s = strings(self.settings.language);
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::same(14.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .small_button(if self.settings.language == Lang::ZhCn {
                            "← 返回"
                        } else {
                            "← Back"
                        })
                        .clicked()
                    {
                        self.tab = self.last_main_tab;
                    }
                    ui.label(egui::RichText::new(s.custom_title).size(16.0).strong());
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(s.custom_name_label);
                    ui.text_edit_singleline(&mut self.custom_name);
                    if ui.button(s.custom_load_template).clicked() {
                        if self.custom_name.trim().is_empty() {
                            self.custom_name = "MyCustomRule".into();
                        }
                        self.custom_content = "[示例缓存清理]\nSection=国产常用软件\nDetectFile=%LocalAppData%\\MyApp\nDefault=True\nFileKey1=%LocalAppData%\\MyApp\\Cache|*.*|RECURSE\n".into();
                    }
                    if ui.button(s.custom_save).clicked() && !self.custom_name.trim().is_empty() {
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
                ui.add_space(6.0);
                if !self.custom_files.is_empty() {
                    let mut del = None;
                    ui.horizontal_wrapped(|ui| {
                        for (name, path) in &self.custom_files {
                            if ui.selectable_label(self.custom_name == *name, name).clicked() {
                                self.custom_name = name.clone();
                                self.custom_content =
                                    std::fs::read_to_string(path).unwrap_or_default();
                            }
                            if ui.small_button("×").clicked() {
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
                ui.add_space(6.0);
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut self.custom_content)
                            .code_editor()
                            .desired_rows(20)
                            .desired_width(f32::INFINITY),
                    );
                });
            });
    }

    fn render_settings_view(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, pal: Palette) {
        let s = strings(self.settings.language);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_page)
                .inner_margin(Margin::same(16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if ui
                            .small_button(if self.settings.language == Lang::ZhCn {
                                "← 返回"
                            } else {
                                "← Back"
                            })
                            .clicked()
                        {
                            self.tab = self.last_main_tab;
                        }
                        ui.label(egui::RichText::new(s.nav_settings).size(16.0).strong());
                    });
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(s.settings_databases).size(15.0).strong());
                    ui.add_space(4.0);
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

                    ui.add_space(10.0);
                    draw_hairline(ui, pal);
                    ui.add_space(10.0);

                    ui.label(egui::RichText::new(s.settings_exclusions).size(15.0).strong());
                    ui.label(egui::RichText::new(s.settings_exclusions_hint).small().color(pal.text_muted));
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

                    ui.add_space(10.0);
                    draw_hairline(ui, pal);
                    ui.add_space(10.0);

                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(s.settings_history).size(15.0).strong());
                        if ui.small_button(s.settings_clear_history).clicked() {
                            self.settings.clean_history.clear();
                            let _ = self.settings.save();
                        }
                    });
                    if self.settings.clean_history.is_empty() {
                        ui.label(egui::RichText::new(s.settings_no_history).color(pal.text_muted));
                    } else {
                        for h in self.settings.clean_history.iter().rev().take(10) {
                            ui.label(format!(
                                "{}  ·  {}  ·  {} 项",
                                h.timestamp.format("%Y-%m-%d %H:%M"),
                                format_bytes(h.bytes_freed),
                                h.items_removed
                            ));
                        }
                    }

                    ui.add_space(10.0);
                    draw_hairline(ui, pal);
                    ui.add_space(10.0);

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
                                    apply_theme(ctx, self.settings.theme);
                                    self.start_load_entries();
                                }
                            }
                        }
                        if is_portable_mode() {
                            draw_subtle_tag(ui, pal, "Portable");
                        }
                    });

                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(format!(
                            "WCleaner v{} — {}",
                            env!("CARGO_PKG_VERSION"),
                            s.about_desc
                        ))
                        .small()
                        .color(pal.text_muted),
                    );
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
                ui.set_min_width(340.0);
                let msg = if lang == Lang::ZhCn {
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
                };
                ui.label(msg);
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if action_pill_button(
                        ui,
                        pal,
                        VecIcon::Trash,
                        pal.red,
                        s.dup_confirm_perm_ok,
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
        let time = ctx.input(|i| i.time);

        self.render_top_bar(ctx, pal);
        self.render_bottom_bar(ctx, pal);

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(pal.bg_page).inner_margin(Margin::same(0.0)))
            .show(ctx, |ui| {
                if !matches!(self.tab, ActiveTab::Settings | ActiveTab::Custom) {
                    self.render_hero_card(ui, pal, time);
                }

                // Inline status / result toast banner (never hidden or swallowed)
                if let Some((msg, kind)) = self.toast.clone() {
                    let accent = match kind {
                        ToastKind::Info => pal.accent,
                        ToastKind::Success => pal.green,
                        ToastKind::Warning => pal.orange,
                    };
                    let bg = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 22);
                    egui::Frame::none()
                        .fill(bg)
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 70),
                        ))
                        .inner_margin(Margin::symmetric(14.0, 6.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new(msg).size(12.5).color(accent).strong());
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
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
    }
}

// --- Flat Row Helper (Exact Match to Screenshot 2's `GL | RealVPN | VLESS | 152ms`) ---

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

    // Left 3px blue accent bar when selected
    if selected {
        let bar = Rect::from_min_size(rect.left_top(), Vec2::new(3.0, rect.height()));
        ui.painter().rect_filled(bar, Rounding::ZERO, pal.accent);
    }

    // Bottom 1px hairline
    ui.painter().line_segment(
        [Pos2::new(rect.left(), rect.bottom()), Pos2::new(rect.right(), rect.bottom())],
        Stroke::new(1.0_f32, pal.border_light),
    );

    let inner = rect.shrink2(Vec2::new(14.0, 0.0));
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(inner)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 9.0;

    if show_checkbox {
        draw_vector_checkbox(&mut child, pal, selected);
    }
    draw_square_tag(&mut child, tag_code, tag_color);
    child.label(
        egui::RichText::new(title)
            .size(13.5)
            .strong()
            .color(pal.text_primary),
    );

    child.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
        ui.label(
            egui::RichText::new(right_metric)
                .size(13.0)
                .strong()
                .color(metric_color),
        );
        ui.add_space(6.0);
        draw_subtle_tag(ui, pal, subtle_pill);
    });

    resp
}

fn draw_hairline(ui: &mut egui::Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [rect.left_center(), rect.right_center()],
        Stroke::new(1.0_f32, pal.border_light),
    );
}

fn render_empty_state(ui: &mut egui::Ui, pal: Palette, text: &str) {
    ui.add_space(48.0);
    ui.vertical_centered(|ui| {
        ui.label(egui::RichText::new(text).color(pal.text_muted).size(13.5));
    });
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
            .with_inner_size([560.0, 780.0])
            .with_min_inner_size([460.0, 620.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WCleaner",
        native_options,
        Box::new(|cc| Ok(Box::new(WCleanerApp::new(cc)))),
    )
}
