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
            _ => return,
        };

        egui::Frame::none()
            .fill(pal.bg_surface)
            .stroke(Stroke::new(1.0_f32, pal.border_light))
            .rounding(Rounding::same(8.0))
            .inner_margin(Margin::symmetric(16.0, 12.0))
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
                                    .size(18.0)
                                    .strong()
                                    .color(pal.text_primary),
                            );
                        });
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&sub_left)
                                    .size(12.5)
                                    .color(pal.green)
                                    .strong(),
                            );
                            if !sub_right.is_empty() {
                                ui.label(egui::RichText::new("·").color(pal.text_muted));
                                ui.label(
                                    egui::RichText::new(&sub_right)
                                        .size(12.5)
                                        .color(pal.text_secondary),
                                );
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
                        } else if primary_cta_button(ui, pal, cta_icon, &cta_label, true).clicked()
                        {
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

    pub(crate) fn render_bottom_bar(&mut self, ctx: &egui::Context, pal: Palette) {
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
                    .rounding(Rounding::same(8.0))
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
                                    Rounding {
                                        nw: 8.0,
                                        sw: 8.0,
                                        ne: 0.0,
                                        se: 0.0,
                                    }
                                } else if idx + 1 == tabs.len() {
                                    Rounding {
                                        nw: 0.0,
                                        sw: 0.0,
                                        ne: 8.0,
                                        se: 8.0,
                                    }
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
                                        [
                                            Pos2::new(rect.left(), rect.top() + 6.0),
                                            Pos2::new(rect.left(), rect.bottom() - 6.0),
                                        ],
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
                                    Pos2::new(
                                        start_x + 17.0,
                                        rect.center().y - galley.size().y * 0.5,
                                    ),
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
                                    if t == ActiveTab::Tweaks
                                        && self.tweak_states.is_empty()
                                        && !self.busy
                                    {
                                        self.start_check_tweaks(false);
                                    }
                                    if t == ActiveTab::Uninstall
                                        && !self.uninstall_loaded
                                        && !self.busy
                                    {
                                        self.load_installed_apps();
                                    }
                                }
                            }
                        });
                    });
            });
    }

    pub(crate) fn render_search_bar(&mut self, ui: &mut egui::Ui, pal: Palette, placeholder: &str) {
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(14.0, 6.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                    draw_vec_icon(
                        ui.painter(),
                        ic_rect.shrink(2.0),
                        VecIcon::Search,
                        pal.text_muted,
                    );
                    ui.add(
                        egui::TextEdit::singleline(&mut self.search_query)
                            .desired_width(ui.available_width())
                            .margin(Vec2::new(10.0, 6.0))
                            .hint_text(placeholder),
                    );
                });
            });
    }
}
