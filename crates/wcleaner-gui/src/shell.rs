// Window chrome: titlebar, summary header, bottom bar, search bar.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_merged_titlebar(&mut self, ctx: &egui::Context, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));

        egui::TopBottomPanel::top("merged_titlebar")
            .exact_height(46.0)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_sidebar)
                    .rounding(Rounding {
                        nw: 8.0,
                        ne: 8.0,
                        sw: 0.0,
                        se: 0.0,
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                    .inner_margin(Margin::symmetric(14.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    // Left: circular W badge + single WCleaner name
                    draw_brand_badge(ui, pal);
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new("WCleaner")
                            .size(14.5)
                            .strong()
                            .color(pal.text_primary),
                    );
                    let section_label = match self.tab {
                        ActiveTab::Cleaner => s.nav_clean,
                        ActiveTab::Duplicates => s.nav_dups,
                        ActiveTab::Uninstall => s.nav_uninstall,
                        ActiveTab::Disk => s.nav_disk,
                        ActiveTab::Migration => {
                            if matches!(lang, Lang::EnUs) {
                                "Migration"
                            } else {
                                "目录迁移"
                            }
                        }
                        ActiveTab::Registry => s.nav_registry,
                        ActiveTab::Tweaks => s.nav_tweaks,
                        ActiveTab::Custom => s.nav_custom,
                        ActiveTab::Settings => s.nav_settings,
                    };
                    ui.label(egui::RichText::new("/").size(13.0).color(pal.text_muted));
                    ui.label(
                        egui::RichText::new(section_label)
                            .size(13.0)
                            .color(pal.text_secondary),
                    );

                    // Right: utility icons + window controls (— □ ×)
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        if icon_button(ui, pal, VecIcon::WinClose, false, true, s.btn_close)
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }

                        if icon_button(ui, pal, VecIcon::WinMax, false, false, s.win_maximize)
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_maximized));
                        }

                        if icon_button(ui, pal, VecIcon::WinMin, false, false, s.win_minimize)
                            .clicked()
                        {
                            ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
                        }

                        // Subtle vertical divider between app tools & window buttons
                        let (div_r, _) =
                            ui.allocate_exact_size(Vec2::new(8.0, 18.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_r.center().x, div_r.top() + 2.0),
                                Pos2::new(div_r.center().x, div_r.bottom() - 2.0),
                            ],
                            Stroke::new(1.0_f32, pal.border),
                        );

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
                        let (_, drag_resp) = ui
                            .allocate_exact_size(Vec2::new(drag_w, 30.0), Sense::click_and_drag());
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

    pub(crate) fn render_summary_header(&mut self, ui: &mut egui::Ui, pal: Palette) {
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
                            fill(
                                s.hdr_selected_rules,
                                &[&self.selected_entries.len().to_string()],
                            ),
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
                            fill(
                                s.hdr_selected_count,
                                &[&self.selected_entries.len().to_string()],
                            ),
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
                        fill(
                            s.hdr_dup_dirs_pending,
                            &[&self.dup_options.roots.len().to_string()],
                        ),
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
                        fill(
                            s.hdr_selected_count,
                            &[&self.tweak_selected.len().to_string()],
                        ),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else {
                    (
                        fill(
                            s.hdr_tweaks_applied,
                            &[&applied.to_string(), &total.to_string()],
                        ),
                        fill(
                            s.hdr_selected_count,
                            &[&self.tweak_selected.len().to_string()],
                        ),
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
            ActiveTab::Migration => {
                let active_count = self
                    .migration_records
                    .iter()
                    .filter(|r| r.status == wcleaner_core::migration::RecordStatus::Active)
                    .count();
                if self.busy {
                    (
                        "正在执行目录迁移事务…".to_string(),
                        self.mig_source_input.clone(),
                        String::new(),
                        Some(VecIcon::Ban),
                        s.btn_cancel.to_string(),
                        0u8,
                    )
                } else if self.mig_precheck.as_ref().is_some_and(|r| r.ok()) {
                    (
                        "目录无感迁移".to_string(),
                        "预检已通过，可执行迁移".to_string(),
                        format!("生效中的迁移：{active_count}"),
                        Some(VecIcon::Export),
                        "执行无感迁移…".to_string(),
                        14u8,
                    )
                } else {
                    (
                        "目录无感迁移".to_string(),
                        format!("生效中的迁移：{active_count}"),
                        format!("历史记录：{}", self.migration_records.len()),
                        Some(VecIcon::Search),
                        "运行预检".to_string(),
                        13u8,
                    )
                }
            }
            _ => return,
        };

        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 10.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(18.0, 14.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    let dot_col = if self.busy { pal.accent } else { pal.green };
                                    let (dot_rect, _) =
                                        ui.allocate_exact_size(Vec2::splat(9.0), Sense::hover());
                                    ui.painter().circle_filled(dot_rect.center(), 4.2, dot_col);
                                    ui.label(
                                        egui::RichText::new(&headline)
                                            .size(19.5)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                });
                                ui.add_space(3.0);
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(&sub_left)
                                            .size(12.4)
                                            .color(pal.green)
                                            .strong(),
                                    );
                                    if !sub_right.is_empty() {
                                        ui.label(egui::RichText::new("·").color(pal.text_muted));
                                        ui.label(
                                            egui::RichText::new(&sub_right)
                                                .size(12.4)
                                                .color(pal.text_secondary),
                                        );
                                    }
                                });

                                let total = self.progress_total.load(Ordering::Relaxed);
                                if self.busy && total > 0 {
                                    let done =
                                        self.progress_done.load(Ordering::Relaxed).min(total);
                                    ui.add_space(4.0);
                                    ui.add(
                                        egui::ProgressBar::new(done as f32 / total as f32)
                                            .desired_width(240.0)
                                            .desired_height(8.0)
                                            .rounding(Rounding::same(4.0))
                                            .text(
                                                egui::RichText::new(format!("{done} / {total}"))
                                                    .size(10.5),
                                            ),
                                    );
                                }
                            });

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
                                    } else if {
                                        let cta_enabled = if cta_action == 13 {
                                            !self.mig_source_input.trim().is_empty()
                                                && !self.mig_target_input.trim().is_empty()
                                        } else {
                                            true
                                        };
                                        primary_cta_button(
                                            ui,
                                            pal,
                                            cta_icon,
                                            &cta_label,
                                            cta_enabled,
                                        )
                                        .clicked()
                                            && cta_enabled
                                    } {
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
                                                    .filter(|f| {
                                                        self.dup_selected.contains(&f.path)
                                                    })
                                                    .map(|f| f.size)
                                                    .sum();
                                                self.confirm_modal = Some(
                                                    ConfirmAction::DeleteDuplicates(paths, bytes),
                                                );
                                            }
                                            11 => {
                                                let items: Vec<AiCacheItem> = self
                                                    .ai_items
                                                    .iter()
                                                    .filter(|i| self.ai_selected.contains(&i.id))
                                                    .cloned()
                                                    .collect();
                                                let bytes: u64 =
                                                    items.iter().map(|i| i.size).sum();
                                                self.confirm_modal = Some(
                                                    ConfirmAction::DeleteAiCache(items, bytes),
                                                );
                                            }
                                            12 => {
                                                let apps: Vec<InstalledApp> = self
                                                    .uninstall_apps
                                                    .iter()
                                                    .filter(|a| {
                                                        self.uninstall_selected.contains(&a.id)
                                                    })
                                                    .cloned()
                                                    .collect();
                                                self.confirm_modal =
                                                    Some(ConfirmAction::Uninstall(apps));
                                            }
                                            13 => self.start_migration_precheck(),
                                            14 => self.mig_confirm_open = true,
                                            _ => {}
                                        }
                                    }
                                },
                            );
                        });
                    });
            });
    }

    pub(crate) fn render_sidebar_nav(&mut self, ctx: &egui::Context, pal: Palette) {
        let s = strings(self.settings.language);
        egui::SidePanel::left("sidebar_nav")
            .exact_width(208.0)
            .resizable(false)
            .frame(
                egui::Frame::none()
                    .fill(pal.bg_sidebar)
                    .rounding(Rounding {
                        nw: 0.0,
                        ne: 0.0,
                        sw: 8.0,
                        se: 0.0,
                    })
                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                    .inner_margin(Margin::symmetric(10.0, 12.0)),
            )
            .show(ctx, |ui| {
                let mig_label = if matches!(self.settings.language, Lang::EnUs) {
                    "Migration"
                } else {
                    "目录迁移"
                };
                let primary_tabs = [
                    (ActiveTab::Cleaner, VecIcon::Shield, s.nav_clean),
                    (ActiveTab::Duplicates, VecIcon::Layers, s.nav_dups),
                    (ActiveTab::Uninstall, VecIcon::AppRemove, s.nav_uninstall),
                    (ActiveTab::Disk, VecIcon::Folder, s.nav_disk),
                    (ActiveTab::Migration, VecIcon::Export, mig_label),
                    (ActiveTab::Registry, VecIcon::FileDoc, s.nav_registry),
                    (ActiveTab::Tweaks, VecIcon::Wrench, s.nav_tweaks),
                ];

                ui.spacing_mut().item_spacing.y = 4.0;

                for (t, icon, label) in primary_tabs {
                    if self.render_nav_item(ui, pal, t, icon, label) {
                        if self.tab != t {
                            self.toast = None;
                            self.search_query.clear();
                            self.mig_confirm_open = false;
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

                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if self.render_nav_item(
                        ui,
                        pal,
                        ActiveTab::Settings,
                        VecIcon::Gear,
                        s.nav_settings,
                    ) {
                        self.toast = None;
                        self.tab = if self.tab == ActiveTab::Settings {
                            self.last_main_tab
                        } else {
                            ActiveTab::Settings
                        };
                    }
                    if self.render_nav_item(
                        ui,
                        pal,
                        ActiveTab::Custom,
                        VecIcon::FileDoc,
                        s.nav_custom,
                    ) {
                        self.toast = None;
                        self.tab = if self.tab == ActiveTab::Custom {
                            self.last_main_tab
                        } else {
                            self.custom_files = list_custom_files();
                            ActiveTab::Custom
                        };
                    }
                    ui.add_space(4.0);
                    draw_hairline(ui, pal);
                    ui.add_space(4.0);
                });
            });
    }

    fn render_nav_item(
        &self,
        ui: &mut egui::Ui,
        pal: Palette,
        tab: ActiveTab,
        icon: VecIcon,
        label: &str,
    ) -> bool {
        let active = self.tab == tab;
        let w = ui.available_width();
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 36.0), Sense::click());

        let bg = if active {
            if pal.dark {
                Color32::from_rgb(45, 45, 45)
            } else {
                Color32::from_rgb(229, 229, 229)
            }
        } else if resp.hovered() {
            if pal.dark {
                Color32::from_rgb(38, 38, 38)
            } else {
                Color32::from_rgb(233, 233, 233)
            }
        } else {
            Color32::TRANSPARENT
        };

        if bg != Color32::TRANSPARENT {
            ui.painter().rect_filled(rect, Rounding::same(4.0), bg);
        }

        // Signature Windows 11 NavigationView left accent pill (3px × 16px)
        if active {
            let pill = Rect::from_min_size(
                Pos2::new(rect.left() + 1.5, rect.center().y - 8.0),
                Vec2::new(3.0, 16.0),
            );
            ui.painter()
                .rect_filled(pill, Rounding::same(1.5), pal.accent);
        }

        let col = if active {
            pal.accent
        } else if resp.hovered() {
            pal.text_primary
        } else {
            pal.text_secondary
        };

        let ic_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 22.0, rect.center().y),
            Vec2::splat(14.5),
        );
        draw_vec_icon(ui.painter(), ic_rect, icon, col);

        let galley = ui.painter().layout_no_wrap(
            label.to_string(),
            egui::FontId::proportional(13.0),
            if active {
                pal.text_primary
            } else {
                col
            },
        );
        ui.painter().galley(
            Pos2::new(rect.left() + 38.0, rect.center().y - galley.size().y * 0.5),
            galley,
            if active {
                pal.text_primary
            } else {
                col
            },
        );

        resp.clicked()
    }

    pub(crate) fn render_search_bar(&mut self, ui: &mut egui::Ui, pal: Palette, placeholder: &str) {
        // Signature Fluent 2 TextBox SearchBox (4px radius + bottom emphasis line)
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 6.0))
            .show(ui, |ui| {
                let box_resp = egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(4.0))
                    .inner_margin(Margin::symmetric(10.0, 2.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (ic_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                            draw_vec_icon(
                                ui.painter(),
                                ic_rect.shrink(1.0),
                                VecIcon::Search,
                                pal.text_muted,
                            );
                            let clear_w = if self.search_query.is_empty() {
                                0.0
                            } else {
                                28.0
                            };
                            let te_resp = ui.add(
                                egui::TextEdit::singleline(&mut self.search_query)
                                    .frame(false)
                                    .desired_width((ui.available_width() - clear_w).max(80.0))
                                    .margin(Vec2::new(4.0, 6.0))
                                    .hint_text(placeholder),
                            );
                            if !self.search_query.is_empty()
                                && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("×")
                                                .size(14.0)
                                                .color(pal.text_muted),
                                        )
                                        .frame(false),
                                    )
                                    .clicked()
                            {
                                self.search_query.clear();
                            }
                            te_resp.has_focus()
                        })
                        .inner
                    });
                let r = box_resp.response.rect;
                let focused = box_resp.inner;
                let line_col = if focused {
                    pal.accent
                } else if pal.dark {
                    Color32::from_rgb(138, 138, 138)
                } else {
                    Color32::from_rgb(138, 138, 138)
                };
                let line_h = if focused { 2.0 } else { 1.0 };
                ui.painter().rect_filled(
                    Rect::from_min_max(
                        Pos2::new(r.left() + 1.0, r.bottom() - line_h),
                        Pos2::new(r.right() - 1.0, r.bottom()),
                    ),
                    Rounding::same(1.0),
                    line_col,
                );
            });
    }
}
