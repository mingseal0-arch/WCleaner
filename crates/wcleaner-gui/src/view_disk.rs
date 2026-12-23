// Disk analyzer tab view — unified Fluent card layout.
// Rule matching, precheck, execution, and restore live in `view_migration.rs`
// (single source of truth); this view provides direct one-click jumps to migrate.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_disk_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let mut migrate_path: Option<PathBuf> = None;

        // 1. Unified Top Toolbar Card: Drives on left, Filter + Up on right
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let drives = self.disk_drives.clone();
                            for drv in drives {
                                let active = self.disk_target == drv;
                                let lbl = drv.to_string_lossy().to_string();
                                if compact_pill_button(ui, pal, &lbl, active).clicked()
                                    && !self.busy
                                {
                                    self.disk_target = drv;
                                    self.start_analyze_disk();
                                }
                            }

                            if compact_pill_button(ui, pal, s.btn_add_folder, false).clicked() {
                                self.pick_folder_sync(FolderPickTarget::DiskAnalyze);
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let filter_opts =
                                        [(false, s.disk_filter_all), (true, s.disk_filter_dirs)];
                                    segmented_pills(ui, pal, &mut self.disk_only_dirs, &filter_opts);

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
                                },
                            );
                        });
                    });
            });

        // Compute current path and cached metadata
        let current_path = if let Some(tree) = &self.disk_tree {
            tree.resolve_by_indices(&self.disk_nav_path).path.clone()
        } else {
            self.disk_target.clone()
        };
        let admission = wcleaner_core::safety::evaluate_path(&current_path);
        let explanation = wcleaner_core::directory_explainer::explain(&current_path)
            .ok()
            .flatten();

        // 2. Context Card: engine + admission + inline explanation + direct links to Migration
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 6.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 10.0))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;

                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;

                                if let Some(cap) = &self.disk_capability {
                                    if cap.supports_raw_mft {
                                        status_badge(ui, "MFT 极速扫描", pal.accent);
                                    } else {
                                        status_badge(ui, "目录遍历扫描", pal.text_secondary);
                                    }
                                }

                                let (adm_label, adm_col) = match admission.level {
                                    wcleaner_core::safety::AdmissionLevel::HardDenied => {
                                        ("L0 禁止迁移", pal.red)
                                    }
                                    wcleaner_core::safety::AdmissionLevel::VendorGuidance => {
                                        ("L2 厂商原生", pal.orange)
                                    }
                                    wcleaner_core::safety::AdmissionLevel::ManualConfirm => {
                                        if admission.application_match.is_some() {
                                            ("L1 规则匹配", pal.green)
                                        } else {
                                            ("L3 人工确认", pal.teal)
                                        }
                                    }
                                };
                                status_badge(ui, adm_label, adm_col);

                                ui.label(
                                    egui::RichText::new(&admission.summary)
                                        .size(12.2)
                                        .color(pal.text_secondary),
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if !self.disk_nav_path.is_empty()
                                            && admission.allowed_for_new_migration
                                            && compact_pill_button(ui, pal, "迁移当前目录 ›", true)
                                                .clicked()
                                        {
                                            migrate_path = Some(current_path.clone());
                                        }
                                        if !self.migration_records.is_empty() {
                                            let rec_label = format!(
                                                "迁移记录 ({}) ›",
                                                self.migration_records.len()
                                            );
                                            if compact_pill_button(ui, pal, &rec_label, false)
                                                .clicked()
                                            {
                                                self.tab = ActiveTab::Migration;
                                                self.last_main_tab = ActiveTab::Migration;
                                            }
                                        }
                                    },
                                );
                            });

                            if let Some(expl) = &explanation {
                                let is_warn = expl.hint_level
                                    == wcleaner_core::directory_explainer::HintLevel::Warning;
                                let bar_col = if is_warn { pal.orange } else { pal.accent };
                                let strip_bg = if is_warn {
                                    pal.orange.gamma_multiply(0.08)
                                } else {
                                    pal.bg_surface
                                };
                                egui::Frame::none()
                                    .fill(strip_bg)
                                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::symmetric(12.0, 7.0))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            let (dot_r, _) = ui.allocate_exact_size(
                                                Vec2::new(4.0, 14.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                dot_r,
                                                Rounding::same(2.0),
                                                bar_col,
                                            );
                                            ui.label(
                                                egui::RichText::new(&expl.role_title)
                                                    .size(12.3)
                                                    .strong()
                                                    .color(if is_warn {
                                                        pal.orange
                                                    } else {
                                                        pal.text_primary
                                                    }),
                                            );
                                            ui.label(
                                                egui::RichText::new(&expl.purpose)
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                            );
                                        });
                                        ui.add_space(2.0);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "建议：{}",
                                                expl.migration_advice
                                            ))
                                            .size(11.6)
                                            .color(pal.text_muted),
                                        );
                                    });
                            }
                        });
                    });
            });

        // 3. Breadcrumb Trail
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
                .fill(pal.bg_canvas)
                .inner_margin(Margin::symmetric(16.0, 4.0))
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
                            ui.label(egui::RichText::new(hint).size(11.5).color(pal.text_muted));
                        });
                    });
                });
        }

        self.render_search_bar(ui, pal, s.search_placeholder);

        // 4. Modern Tree List inside Card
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

                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .fill(pal.bg_card)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::same(0.0))
                            .show(ui, |ui| {
                                for (orig_idx, child) in visible {
                                    let ratio =
                                        (child.size as f64 / parent_size as f64).clamp(0.0, 1.0)
                                            as f32;
                                    let pct_text = format!("{:.1}%", ratio * 100.0);
                                    let row_w = ui.available_width();
                                    let row_h = 46.0;
                                    let (rect, resp) = ui
                                        .allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());

                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            Rounding::ZERO,
                                            pal.bg_row_hover,
                                        );
                                    }

                                    let bar_margin = 14.0;
                                    let track_w = (rect.width() - bar_margin * 2.0).max(40.0);
                                    let track_rect = Rect::from_min_size(
                                        Pos2::new(rect.left() + bar_margin, rect.bottom() - 4.0),
                                        Vec2::new(track_w, 2.5),
                                    );
                                    ui.painter().rect_filled(
                                        track_rect,
                                        Rounding::same(1.5),
                                        pal.border_light,
                                    );
                                    if ratio > 0.002 {
                                        let fill_w = (track_w * ratio).max(4.0);
                                        let accent_line =
                                            if child.is_dir { pal.accent } else { pal.orange };
                                        ui.painter().rect_filled(
                                            Rect::from_min_size(
                                                track_rect.left_top(),
                                                Vec2::new(fill_w, 2.5),
                                            ),
                                            Rounding::same(1.5),
                                            accent_line,
                                        );
                                    }

                                    let inner = Rect::from_min_max(
                                        Pos2::new(rect.left() + 14.0, rect.top()),
                                        Pos2::new(
                                            (rect.right() - 14.0).max(rect.left() + 80.0),
                                            rect.bottom() - 3.0,
                                        ),
                                    );
                                    let right_w = 278.0_f32.min(inner.width() * 0.52);
                                    let left_rect = Rect::from_min_max(
                                        inner.left_top(),
                                        Pos2::new(
                                            (inner.right() - right_w - 8.0)
                                                .max(inner.left() + 80.0),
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
                                            .layout(egui::Layout::left_to_right(
                                                egui::Align::Center,
                                            )),
                                    );
                                    left_ui.spacing_mut().item_spacing.x = 8.0;
                                    if child.is_dir {
                                        draw_square_tag(&mut left_ui, "DIR", pal.accent);
                                    } else {
                                        draw_square_tag(&mut left_ui, "FILE", pal.text_muted);
                                    }

                                    let row_label = egui::Label::new(
                                        egui::RichText::new(&child.name)
                                            .size(13.2)
                                            .strong()
                                            .color(pal.text_primary),
                                    )
                                    .truncate();
                                    let label_resp = left_ui.add(row_label);
                                    if !child.hard_link_entries.is_empty() {
                                        label_resp
                                            .on_hover_text(child.hard_link_entries.join("\n"));
                                    }

                                    if child.is_hard_link_secondary {
                                        status_badge(&mut left_ui, "次级硬链接", pal.amber);
                                    } else if child.hard_link_count > 1 {
                                        status_badge(
                                            &mut left_ui,
                                            &format!("硬链接 ×{}", child.hard_link_count),
                                            pal.purple,
                                        );
                                    }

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
                                            .layout(egui::Layout::right_to_left(
                                                egui::Align::Center,
                                            )),
                                    );
                                    let path_str = child.path.to_string_lossy().to_string();
                                    if compact_pill_button(
                                        &mut right_ui,
                                        pal,
                                        s.btn_open_dir,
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
                                    let is_protected_root = self.disk_nav_path.is_empty()
                                        && matches!(
                                            child.name.to_ascii_lowercase().as_str(),
                                            "windows"
                                                | "program files"
                                                | "program files (x86)"
                                                | "$recycle.bin"
                                                | "system volume information"
                                                | "recovery"
                                                | "boot"
                                                | "efi"
                                        );
                                    if child.is_dir && !is_protected_root {
                                        let mig_lbl = if matches!(lang, Lang::EnUs) {
                                            "Migrate"
                                        } else {
                                            "迁移"
                                        };
                                        right_ui.add_space(4.0);
                                        if compact_pill_button(&mut right_ui, pal, mig_lbl, false)
                                            .on_hover_text("跳转到目录迁移并评估此目录")
                                            .clicked()
                                        {
                                            migrate_path = Some(child.path.clone());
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

                                    if resp.double_clicked()
                                        && child.is_dir
                                        && !child.children.is_empty()
                                    {
                                        drill_into = Some(orig_idx);
                                    }
                                }
                            });
                    });
            });

        if let Some(idx) = drill_into {
            self.disk_nav_path.push(idx);
            self.search_query.clear();
        }
        if let Some(path) = migrate_path {
            self.mig_source_input = path.to_string_lossy().into_owned();
            self.mig_precheck = None;
            self.tab = ActiveTab::Migration;
            self.last_main_tab = ActiveTab::Migration;
            if !self.mig_target_input.trim().is_empty() && !self.busy {
                self.start_migration_precheck();
            }
        }
    }
}
