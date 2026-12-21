// Disk analyzer tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_disk_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        // Row 1: Filter segmented pills (consistent with all other tabs)
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(16.0, 8.0))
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
            .inner_margin(Margin::symmetric(16.0, 8.0))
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

        let admission = wcleaner_core::safety::evaluate_path(&self.disk_target);
        egui::Frame::none()
            .fill(match admission.level {
                wcleaner_core::safety::AdmissionLevel::HardDenied => {
                    pal.orange.gamma_multiply(0.12)
                }
                wcleaner_core::safety::AdmissionLevel::VendorGuidance => pal.accent_soft,
                wcleaner_core::safety::AdmissionLevel::ManualConfirm => pal.bg_surface,
            })
            .inner_margin(Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(format!("迁移准入 · {:?}", admission.level))
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.label(egui::RichText::new(&admission.summary).color(pal.text_secondary));
                    ui.label(
                        egui::RichText::new(admission.reason_code)
                            .small()
                            .color(pal.text_muted),
                    );
                });
            });
        draw_hairline(ui, pal);

        // Report the actual backend capability; current tree scan remains a directory walk.
        if let Some(capability) = &self.disk_capability {
            egui::Frame::none()
                .fill(pal.accent_soft)
                .inner_margin(Margin::symmetric(16.0, 7.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            egui::RichText::new("目录遍历扫描")
                                .strong()
                                .color(pal.accent),
                        );
                        ui.label(egui::RichText::new(&capability.reason).color(pal.text_secondary));
                    });
                });
            draw_hairline(ui, pal);
        }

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

        if !self.migration_records.is_empty() {
            egui::CollapsingHeader::new("迁移事务与备份恢复")
                .default_open(false)
                .show(ui, |ui| {
                    for record in &self.migration_records {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(format!(
                                "{} · {:?} · {}",
                                record.id, record.stage, record.source
                            ));
                            if let Some(backup) = &record.backup {
                                ui.label(format!("备份：{}", backup));
                            }
                            if record.status == wcleaner_core::migration::RecordStatus::Active
                                && ui.button("恢复原目录…").clicked()
                            {
                                self.migration_restore_id = Some(record.id.clone());
                            }
                        });
                    }
                });
            if let Some(id) = self.migration_restore_id.clone() {
                egui::Window::new("确认恢复迁移目录")
                    .collapsible(false)
                    .resizable(false)
                    .show(ui.ctx(), |ui| {
                        ui.label("将移除当前路径的 junction，并把目标目录复制回原路径。遇到失败时会保留副本供恢复。");
                        ui.horizontal(|ui| {
                            if ui.button("确认恢复").clicked() {
                                self.start_restore_migration(id.clone());
                            }
                            if ui.button("取消").clicked() {
                                self.migration_restore_id = None;
                            }
                        });
                    });
            }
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
                            Color32::from_rgba_unmultiplied(
                                pal.accent.r(),
                                pal.accent.g(),
                                pal.accent.b(),
                                20,
                            )
                        } else {
                            Color32::from_rgba_unmultiplied(
                                pal.orange.r(),
                                pal.orange.g(),
                                pal.orange.b(),
                                18,
                            )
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
                        [
                            Pos2::new(rect.left(), rect.bottom()),
                            Pos2::new(rect.right(), rect.bottom()),
                        ],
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
                        left_ui.label(egui::RichText::new("›").size(14.0).color(pal.text_muted));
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
}
