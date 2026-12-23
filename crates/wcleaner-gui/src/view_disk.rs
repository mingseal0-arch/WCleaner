// Disk analyzer tab view — modern Fluent card layout inspired by ShiftSpaceTool.

use super::*;

fn render_badge_pill(
    ui: &mut egui::Ui,
    text: &str,
    fg: Color32,
    bg: Color32,
    border: Color32,
) {
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, border))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(text)
                    .size(11.0)
                    .strong()
                    .color(fg),
            );
        });
}

impl WCleanerApp {
    pub(crate) fn render_disk_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        // 1. Unified Top Toolbar: Drives on left, Filter + Up on right
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(16.0, 10.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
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

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let filter_opts = [(false, s.disk_filter_all), (true, s.disk_filter_dirs)];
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
                    });
                });
            });
        draw_hairline(ui, pal);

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

        // 2. Unified Status & Context Card (scan engine + admission + explanation + drawer toggles)
        egui::Frame::none()
            .fill(pal.bg_page)
            .inner_margin(Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 10.0))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;

                            // Card header row: engine badge + admission badge + summary + drawer toggles
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;

                                // Scan engine badge (truthful to probe_volume)
                                if let Some(cap) = &self.disk_capability {
                                    let (eng_label, eng_fg, eng_bg, eng_bd) = if cap.supports_raw_mft {
                                        (
                                            "MFT 极速扫描",
                                            pal.accent,
                                            pal.accent_soft,
                                            pal.accent_border,
                                        )
                                    } else {
                                        (
                                            "目录遍历扫描",
                                            pal.text_secondary,
                                            pal.bg_subtle,
                                            pal.border,
                                        )
                                    };
                                    render_badge_pill(ui, eng_label, eng_fg, eng_bg, eng_bd);
                                }

                                // Admission level badge
                                let (adm_label, adm_fg, adm_bg, adm_bd) = match admission.level {
                                    wcleaner_core::safety::AdmissionLevel::HardDenied => (
                                        "L0 禁止迁移",
                                        pal.red,
                                        pal.red.gamma_multiply(0.10),
                                        pal.red.gamma_multiply(0.32),
                                    ),
                                    wcleaner_core::safety::AdmissionLevel::VendorGuidance => (
                                        "L2 厂商原生",
                                        pal.orange,
                                        pal.orange.gamma_multiply(0.10),
                                        pal.orange.gamma_multiply(0.32),
                                    ),
                                    wcleaner_core::safety::AdmissionLevel::ManualConfirm => (
                                        "L3 人工确认",
                                        pal.teal,
                                        pal.teal.gamma_multiply(0.10),
                                        pal.teal.gamma_multiply(0.32),
                                    ),
                                };
                                render_badge_pill(ui, adm_label, adm_fg, adm_bg, adm_bd);

                                ui.label(
                                    egui::RichText::new(&admission.summary)
                                        .size(12.2)
                                        .color(pal.text_secondary),
                                );

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            "兼容规则",
                                            self.disk_rules_open,
                                        )
                                        .clicked()
                                        {
                                            self.disk_rules_open = !self.disk_rules_open;
                                            if self.disk_rules_open
                                                && self.application_catalog_path.is_empty()
                                            {
                                                self.application_catalog_path =
                                                    current_path.to_string_lossy().into_owned();
                                            }
                                        }
                                        if !self.migration_records.is_empty() {
                                            let rec_label = format!(
                                                "迁移记录 ({})",
                                                self.migration_records.len()
                                            );
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                &rec_label,
                                                self.disk_records_open,
                                            )
                                            .clicked()
                                            {
                                                self.disk_records_open = !self.disk_records_open;
                                            }
                                        }
                                    },
                                );
                            });

                            // Inline directory explanation strip inside the card
                            if let Some(expl) = &explanation {
                                let is_warn = expl.hint_level
                                    == wcleaner_core::directory_explainer::HintLevel::Warning;
                                let bar_col = if is_warn { pal.orange } else { pal.accent };
                                let strip_bg = if is_warn {
                                    pal.orange.gamma_multiply(0.08)
                                } else {
                                    pal.bg_page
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

                            // Expandable drawer: Application compatibility rules
                            if self.disk_rules_open {
                                let catalog_version =
                                    wcleaner_core::application_catalog::load_catalog()
                                        .map(|c| c.version)
                                        .unwrap_or_else(|_| "目录加载失败".into());
                                egui::Frame::none()
                                    .fill(pal.bg_page)
                                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::symmetric(12.0, 10.0))
                                    .show(ui, |ui| {
                                        ui.horizontal_wrapped(|ui| {
                                            ui.label(
                                                egui::RichText::new("应用迁移兼容规则")
                                                    .size(12.5)
                                                    .strong()
                                                    .color(pal.text_primary),
                                            );
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "目录版本 {catalog_version} · 软件证据 {} 项",
                                                    self.application_catalog_installed.len()
                                                ))
                                                .size(11.5)
                                                .color(pal.text_muted),
                                            );
                                        });
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                egui::RichText::new("源路径")
                                                    .size(12.0)
                                                    .color(pal.text_secondary),
                                            );
                                            ui.add(
                                                egui::TextEdit::singleline(
                                                    &mut self.application_catalog_path,
                                                )
                                                .desired_width((ui.available_width() - 96.0).max(120.0))
                                                .hint_text("输入需要评估的目录路径…"),
                                            );
                                            if compact_pill_button(ui, pal, "匹配规则", true)
                                                .clicked()
                                            {
                                                if self.application_catalog_installed.is_empty() {
                                                    self.application_catalog_installed =
                                                        wcleaner_core::application_catalog::cached_installed_software()
                                                            .to_vec();
                                                }
                                                self.application_catalog_match =
                                                    wcleaner_core::application_catalog::match_path(
                                                        std::path::Path::new(
                                                            &self.application_catalog_path,
                                                        ),
                                                        &self.application_catalog_installed,
                                                    )
                                                    .ok()
                                                    .flatten();
                                                self.application_catalog_checked = true;
                                            }
                                        });
                                        if self.application_catalog_checked {
                                            ui.add_space(6.0);
                                            if let Some(rule) = &self.application_catalog_match {
                                                let is_vendor = rule.level
                                                    == wcleaner_core::application_catalog::CatalogAdmission::VendorNativeRecommended;
                                                let (fg, bg, bd) = if is_vendor {
                                                    (
                                                        pal.orange,
                                                        pal.orange.gamma_multiply(0.10),
                                                        pal.orange.gamma_multiply(0.32),
                                                    )
                                                } else {
                                                    (
                                                        pal.green,
                                                        pal.green.gamma_multiply(0.10),
                                                        pal.green.gamma_multiply(0.32),
                                                    )
                                                };
                                                ui.horizontal_wrapped(|ui| {
                                                    render_badge_pill(
                                                        ui,
                                                        if is_vendor {
                                                            "L2 厂商原生"
                                                        } else {
                                                            "L1 已验证数据目录"
                                                        },
                                                        fg,
                                                        bg,
                                                        bd,
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(&rule.display_name)
                                                            .strong()
                                                            .color(pal.text_primary),
                                                    );
                                                });
                                                if let Some(rel) = &rule.allowed_relative_path {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "允许数据范围：{rel}"
                                                        ))
                                                        .size(11.8)
                                                        .color(pal.text_secondary),
                                                    );
                                                }
                                                if !rule.required_stopped_processes.is_empty() {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "迁移前退出：{}",
                                                            rule.required_stopped_processes
                                                                .join("、")
                                                        ))
                                                        .size(11.8)
                                                        .color(pal.text_secondary),
                                                    );
                                                }
                                                if let Some(guidance) = &rule.native_guidance {
                                                    ui.label(
                                                        egui::RichText::new(guidance)
                                                            .size(11.8)
                                                            .color(pal.orange),
                                                    );
                                                }
                                                if let Some(note) = &rule.verification_notes {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "迁移后核验：{note}"
                                                        ))
                                                        .size(11.8)
                                                        .color(pal.text_muted),
                                                    );
                                                }
                                            } else {
                                                ui.label(
                                                    egui::RichText::new(
                                                        "未匹配已验证规则：维持 L3 人工确认；请勿迁移程序本体或系统服务目录。",
                                                    )
                                                    .size(11.8)
                                                    .color(pal.text_secondary),
                                                );
                                            }
                                        }
                                    });
                            }

                            // Expandable drawer: Migration records & restore
                            if self.disk_records_open && !self.migration_records.is_empty() {
                                egui::Frame::none()
                                    .fill(pal.bg_page)
                                    .stroke(Stroke::new(1.0_f32, pal.border_light))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::symmetric(12.0, 8.0))
                                    .show(ui, |ui| {
                                        for record in &self.migration_records {
                                            ui.horizontal_wrapped(|ui| {
                                                ui.label(
                                                    egui::RichText::new(format!(
                                                        "{} · {:?}",
                                                        record.id, record.stage
                                                    ))
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.text_primary),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&record.source)
                                                        .size(11.8)
                                                        .color(pal.text_secondary),
                                                );
                                                if let Some(backup) = &record.backup {
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "备份：{backup}"
                                                        ))
                                                        .size(11.5)
                                                        .color(pal.text_muted),
                                                    );
                                                }
                                                if record.status
                                                    == wcleaner_core::migration::RecordStatus::Active
                                                    && compact_pill_button(
                                                        ui,
                                                        pal,
                                                        "恢复原目录…",
                                                        false,
                                                    )
                                                    .clicked()
                                                {
                                                    self.migration_restore_id =
                                                        Some(record.id.clone());
                                                }
                                            });
                                        }
                                    });
                            }
                        });
                    });
            });

        // Restore confirmation modal
        if let Some(id) = self.migration_restore_id.clone() {
            egui::Window::new("确认恢复迁移目录")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label("将移除当前路径的 junction，并把目标目录复制回原路径。遇到失败时会保留副本供恢复。");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if compact_pill_button(ui, pal, "确认恢复", true).clicked() {
                            self.start_restore_migration(id.clone());
                        }
                        if compact_pill_button(ui, pal, "取消", false).clicked() {
                            self.migration_restore_id = None;
                        }
                    });
                });
        }

        // 3. Breadcrumb Trail + Inline Search Row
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
                .fill(pal.bg_page)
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

        // 4. Modern Tree List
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
                    let row_h = 46.0;
                    let (rect, resp) =
                        ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());

                    let bg = if resp.hovered() {
                        pal.bg_row_hover
                    } else {
                        pal.bg_page
                    };
                    ui.painter().rect_filled(rect, Rounding::ZERO, bg);

                    // Subtle bottom progress track + rounded fill bar
                    let bar_margin = 16.0;
                    let track_w = (rect.width() - bar_margin * 2.0).max(40.0);
                    let track_rect = Rect::from_min_size(
                        Pos2::new(rect.left() + bar_margin, rect.bottom() - 4.0),
                        Vec2::new(track_w, 2.5),
                    );
                    ui.painter()
                        .rect_filled(track_rect, Rounding::same(1.5), pal.border_light);
                    if ratio > 0.002 {
                        let fill_w = (track_w * ratio).max(4.0);
                        let accent_line = if child.is_dir { pal.accent } else { pal.orange };
                        ui.painter().rect_filled(
                            Rect::from_min_size(track_rect.left_top(), Vec2::new(fill_w, 2.5)),
                            Rounding::same(1.5),
                            accent_line,
                        );
                    }

                    let inner = Rect::from_min_max(
                        Pos2::new(rect.left() + 16.0, rect.top()),
                        Pos2::new((rect.right() - 16.0).max(rect.left() + 80.0), rect.bottom() - 3.0),
                    );
                    let right_w = 228.0_f32.min(inner.width() * 0.48);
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

                    let row_label = egui::Label::new(
                        egui::RichText::new(&child.name)
                            .size(13.2)
                            .strong()
                            .color(pal.text_primary),
                    )
                    .truncate();
                    let label_resp = left_ui.add(row_label);
                    if !child.hard_link_entries.is_empty() {
                        label_resp.on_hover_text(child.hard_link_entries.join("\n"));
                    }

                    if child.is_hard_link_secondary {
                        render_badge_pill(
                            &mut left_ui,
                            "次级硬链接",
                            pal.amber,
                            pal.amber.gamma_multiply(0.12),
                            pal.amber.gamma_multiply(0.32),
                        );
                    } else if child.hard_link_count > 1 {
                        render_badge_pill(
                            &mut left_ui,
                            &format!("硬链接 ×{}", child.hard_link_count),
                            pal.purple,
                            pal.purple.gamma_multiply(0.10),
                            pal.purple.gamma_multiply(0.30),
                        );
                    }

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
