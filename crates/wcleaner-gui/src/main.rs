#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use wcleaner_core::category::{localize_category, resolve_category};
use wcleaner_core::detector::DetectionService;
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
    Tweaks,
    Custom,
    Settings,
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
        apply_theme(&cc.egui_ctx, settings.theme);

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
            tweak_db,
            tweak_states: HashMap::new(),
            tweak_selected: HashSet::new(),
            tweak_category_filter: String::new(),
            tweak_only_open: false,
            custom_files,
            custom_name: String::new(),
            custom_content: String::new(),
            exclusions_buf,
            busy: false,
            status_text: String::new(),
            cancel_flag: Arc::new(AtomicBool::new(false)),
            rx: None,
        };

        app.start_load_entries();
        app
    }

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
                            "就绪 — 从 {} 条规则中识别到 {} 个本机条目（已默认勾选 {} 项）。",
                            total_parsed,
                            count,
                            self.selected_entries.len()
                        )
                    } else {
                        format!(
                            "Ready — {} entries detected from {} rules ({} selected).",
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
                            "扫描完成：预计可释放 {}，共 {} 个文件、{} 条注册表项（尚未删除）。",
                            format_bytes(total_bytes),
                            total_files,
                            total_reg
                        )
                    } else {
                        format!(
                            "Analysis complete: {} reclaimable ({} files, {} registry items).",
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
                            "清理完成：删除 {} 个项目，释放 {}（{} 个占用文件已跳过）。",
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    } else {
                        format!(
                            "Clean complete: {} items removed, {} freed ({} skipped).",
                            deleted_items,
                            format_bytes(freed_bytes),
                            skipped_files
                        )
                    };
                }
                WorkerEvent::TweaksChecked(states) => {
                    let count = states.len();
                    self.tweak_states = states.into_iter().collect();
                    self.status_text = if lang == Lang::ZhCn {
                        format!("已检查 {} 项系统优化设置。", count)
                    } else {
                        format!("Checked {} system tweaks.", count)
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

    fn render_top_bar(&mut self, ctx: &egui::Context) {
        let s = strings(self.settings.language);
        egui::TopBottomPanel::top("top_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.heading("WCleaner");
                ui.separator();

                if ui
                    .selectable_label(self.tab == ActiveTab::Cleaner, s.nav_cleaner)
                    .clicked()
                {
                    self.tab = ActiveTab::Cleaner;
                }
                if ui
                    .selectable_label(self.tab == ActiveTab::Tweaks, s.nav_tweaks)
                    .clicked()
                {
                    self.tab = ActiveTab::Tweaks;
                    if self.tweak_states.is_empty() && !self.busy {
                        self.start_check_tweaks();
                    }
                }
                if ui
                    .selectable_label(self.tab == ActiveTab::Custom, s.nav_custom)
                    .clicked()
                {
                    self.tab = ActiveTab::Custom;
                    self.custom_files = list_custom_files();
                }
                if ui
                    .selectable_label(self.tab == ActiveTab::Settings, s.nav_settings)
                    .clicked()
                {
                    self.tab = ActiveTab::Settings;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // Quick language toggle
                    let next_lang = match self.settings.language {
                        Lang::ZhCn => Lang::EnUs,
                        Lang::EnUs => Lang::ZhCn,
                    };
                    if ui.button(self.settings.language.display_name()).clicked() {
                        self.settings.language = next_lang;
                        let _ = self.settings.save();
                    }

                    // Search box
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(200.0)
                            .hint_text(s.search_placeholder),
                    );
                });
            });
            ui.add_space(4.0);
        });
    }

    fn render_status_bar(&mut self, ctx: &egui::Context) {
        let s = strings(self.settings.language);
        egui::TopBottomPanel::bottom("status_bar").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if self.busy {
                    ui.spinner();
                }
                ui.label(&self.status_text);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.tab == ActiveTab::Cleaner {
                        if self.busy {
                            if ui.button(s.btn_cancel).clicked() {
                                self.cancel_flag.store(true, Ordering::Relaxed);
                            }
                        } else {
                            let clean_enabled = !self.scan_results.is_empty();
                            if ui
                                .add_enabled(clean_enabled, egui::Button::new(s.btn_clean))
                                .clicked()
                            {
                                self.start_clean();
                            }
                            if ui.button(s.btn_analyze).clicked() {
                                self.start_scan();
                            }
                        }
                    }
                });
            });
            ui.add_space(4.0);
        });
    }

    fn render_cleaner_tab(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::SidePanel::left("cleaner_tree")
            .resizable(true)
            .default_width(320.0)
            .min_width(240.0)
            .show(ctx, |ui| {
                ui.add_space(4.0);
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
                ui.separator();

                // Group entries by (order, category_key)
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
                        let header = format!("{} ({}/{})", cat_label, checked_count, indices.len());
                        egui::CollapsingHeader::new(header)
                            .default_open(cat_key == "Windows" || cat_key == "国产常用软件")
                            .show(ui, |ui| {
                                for i in indices {
                                    let entry = &self.entries[i];
                                    let mut checked = self.selected_entries.contains(&entry.name);
                                    ui.horizontal(|ui| {
                                        if ui.checkbox(&mut checked, &entry.name).changed() {
                                            if checked {
                                                self.selected_entries.insert(entry.name.clone());
                                            } else {
                                                self.selected_entries.remove(&entry.name);
                                            }
                                        }
                                        if ui.small_button("?").on_hover_text(s.view_source).clicked() {
                                            self.source_modal =
                                                Some((entry.name.clone(), entry.raw_text.clone()));
                                        }
                                    });
                                    if let Some(warn) = &entry.warning {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "  {}{}",
                                                s.warning_prefix, warn
                                            ))
                                            .small()
                                            .color(egui::Color32::from_rgb(220, 150, 40)),
                                        );
                                    }
                                }
                            });
                    }
                });
            });

        egui::CentralPanel::default().show(ctx, |ui| {
            if self.scan_results.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(60.0);
                    ui.label(egui::RichText::new(s.no_results_hint).weak().size(15.0));
                });
                return;
            }

            let total_bytes: u64 = self.scan_results.iter().map(|r| r.total_bytes).sum();
            let total_files: usize = self.scan_results.iter().map(|r| r.files.len()).sum();
            let total_reg: usize = self.scan_results.iter().map(|r| r.reg_keys.len()).sum();

            ui.horizontal(|ui| {
                ui.heading(format_bytes(total_bytes));
                ui.separator();
                ui.label(format!("{}: {}", s.col_files, total_files));
                ui.separator();
                ui.label(format!("{}: {}", s.col_reg, total_reg));
            });
            ui.separator();

            let mut new_exclusion: Option<String> = None;
            egui::ScrollArea::vertical().show(ui, |ui| {
                for r in &self.scan_results {
                    let title = format!(
                        "{} — {} ({} {}, {} {})",
                        r.entry_name,
                        format_bytes(r.total_bytes),
                        r.files.len(),
                        s.col_files,
                        r.reg_keys.len(),
                        s.col_reg
                    );
                    egui::CollapsingHeader::new(title).show(ui, |ui| {
                        for f in r.files.iter().take(200) {
                            ui.horizontal(|ui| {
                                ui.label(format!("{}  ({})", f.path, format_bytes(f.size)));
                                if ui.small_button(s.exclude_file).clicked() {
                                    new_exclusion = Some(format!("FILE|{}", f.path));
                                }
                                if let Some(parent) = std::path::Path::new(&f.path).parent() {
                                    if ui.small_button(s.exclude_folder).clicked() {
                                        new_exclusion =
                                            Some(format!("PATH|{}", parent.to_string_lossy()));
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

    fn render_tweaks_tab(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let s = strings(lang);
        let query = self.search_query.to_lowercase();

        egui::CentralPanel::default().show(ctx, |ui| {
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
                    .add_enabled(!self.busy, egui::Button::new(s.tweaks_apply))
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
            ui.separator();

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
                    ui.group(|ui| {
                        ui.horizontal(|ui| {
                            if ui.checkbox(&mut checked, egui::RichText::new(name).strong()).changed() {
                                if checked {
                                    self.tweak_selected.insert(rule.id.clone());
                                } else {
                                    self.tweak_selected.remove(&rule.id);
                                }
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "[{}]",
                                    localize_tweak_category(&rule.category, lang)
                                ))
                                .weak()
                                .small(),
                            );
                            if rule.needs_admin {
                                ui.label(
                                    egui::RichText::new(s.tweaks_admin_badge)
                                        .small()
                                        .color(egui::Color32::from_rgb(220, 150, 40)),
                                );
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (badge, color) = match state {
                                        TweakState::Applied => {
                                            (s.tweaks_applied, egui::Color32::from_rgb(60, 175, 95))
                                        }
                                        TweakState::Open => {
                                            (s.tweaks_open, egui::Color32::from_rgb(140, 140, 150))
                                        }
                                    };
                                    ui.label(egui::RichText::new(badge).color(color).strong());
                                },
                            );
                        });
                        if !detail.is_empty() {
                            ui.label(egui::RichText::new(detail).weak().small());
                        }
                    });
                }
            });
        });
    }

    fn render_custom_tab(&mut self, ctx: &egui::Context) {
        let s = strings(self.settings.language);
        egui::SidePanel::left("custom_list")
            .default_width(240.0)
            .show(ctx, |ui| {
                ui.heading(s.custom_title);
                ui.separator();
                if self.custom_files.is_empty() {
                    ui.label(egui::RichText::new(s.custom_empty).weak());
                } else {
                    let mut delete_path: Option<PathBuf> = None;
                    for (name, path) in &self.custom_files {
                        ui.horizontal(|ui| {
                            if ui.selectable_label(self.custom_name == *name, name).clicked() {
                                self.custom_name = name.clone();
                                self.custom_content =
                                    std::fs::read_to_string(path).unwrap_or_default();
                            }
                            if ui.small_button(s.custom_delete).clicked() {
                                delete_path = Some(path.clone());
                            }
                        });
                    }
                    if let Some(p) = delete_path {
                        let _ = std::fs::remove_file(p);
                        self.custom_files = list_custom_files();
                        self.start_load_entries();
                    }
                }
            });

        egui::CentralPanel::default().show(ctx, |ui| {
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
            ui.separator();
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.custom_content)
                        .code_editor()
                        .desired_rows(22)
                        .desired_width(f32::INFINITY),
                );
            });
        });
    }

    fn render_settings_tab(&mut self, ctx: &egui::Context) {
        let s = strings(self.settings.language);
        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                // Appearance & Language
                ui.heading(s.settings_appearance);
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
                        apply_theme(ctx, theme);
                    }
                });

                ui.add_space(12.0);
                ui.separator();

                // Databases
                ui.heading(s.settings_databases);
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

                ui.add_space(12.0);
                ui.separator();

                // Global Exclusions
                ui.heading(s.settings_exclusions);
                ui.label(egui::RichText::new(s.settings_exclusions_hint).weak().small());
                if ui
                    .add(
                        egui::TextEdit::multiline(&mut self.exclusions_buf)
                            .code_editor()
                            .desired_rows(5)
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

                ui.add_space(12.0);
                ui.separator();

                // Clean History
                ui.horizontal(|ui| {
                    ui.heading(s.settings_history);
                    if ui.button(s.settings_clear_history).clicked() {
                        self.settings.clean_history.clear();
                        let _ = self.settings.save();
                    }
                });
                if self.settings.clean_history.is_empty() {
                    ui.label(egui::RichText::new(s.settings_no_history).weak());
                } else {
                    for h in self.settings.clean_history.iter().rev().take(20) {
                        ui.label(format!(
                            "{}  ·  {}  ·  {} items",
                            h.timestamp.format("%Y-%m-%d %H:%M"),
                            format_bytes(h.bytes_freed),
                            h.items_removed
                        ));
                    }
                }

                ui.add_space(12.0);
                ui.separator();

                // Backup & About
                ui.heading(s.settings_backup);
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
                                self.exclusions_buf = self.settings.global_exclusions.join("\n");
                                apply_theme(ctx, self.settings.theme);
                                self.start_load_entries();
                            }
                        }
                    }
                    if is_portable_mode() {
                        ui.label("📦 Portable Mode");
                    }
                });

                ui.add_space(12.0);
                ui.separator();
                ui.heading(s.settings_about);
                ui.label(format!("WCleaner v{}", env!("CARGO_PKG_VERSION")));
                ui.label(egui::RichText::new(s.about_desc).weak());
            });
        });
    }
}

impl eframe::App for WCleanerApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll_worker();
        if self.busy {
            ctx.request_repaint();
        }

        self.render_top_bar(ctx);
        self.render_status_bar(ctx);

        match self.tab {
            ActiveTab::Cleaner => self.render_cleaner_tab(ctx),
            ActiveTab::Tweaks => self.render_tweaks_tab(ctx),
            ActiveTab::Custom => self.render_custom_tab(ctx),
            ActiveTab::Settings => self.render_settings_tab(ctx),
        }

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

fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    match mode {
        ThemeMode::Light => ctx.set_theme(egui::ThemePreference::Light),
        ThemeMode::Dark => ctx.set_theme(egui::ThemePreference::Dark),
        ThemeMode::System => ctx.set_theme(egui::ThemePreference::System),
    }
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
            .with_inner_size([1120.0, 720.0])
            .with_min_inner_size([840.0, 560.0]),
        ..Default::default()
    };

    eframe::run_native(
        "WCleaner",
        native_options,
        Box::new(|cc| Ok(Box::new(WCleanerApp::new(cc)))),
    )
}
