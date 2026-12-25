// Confirmation and result modals.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_residual_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(scan) = self.residual_scan.as_mut() else {
            return;
        };
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        let mut close = false;
        let mut clean = false;

        let keep = theme::show_content_dialog(
            ctx,
            pal,
            "residual_modal",
            s.uninstall_residual_title,
            660.0,
            |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.uninstall_watch_note)
                            .size(12.2)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);

                // Unified summary + select-all bar
                let total = scan.items.len();
                let selected_cnt = scan.selected.len();
                let all_sel = total > 0 && selected_cnt == total;
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if en {
                            format!("{total} leftovers found · {selected_cnt} selected")
                        } else {
                            format!("检测到 {total} 项未清理残留 · 已选 {selected_cnt} 项")
                        })
                        .size(12.4)
                        .strong()
                        .color(pal.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = if all_sel { s.select_none } else { s.select_all };
                        if compact_pill_button(ui, pal, lbl, false).clicked() {
                            if all_sel {
                                scan.selected.clear();
                            } else {
                                scan.selected = (0..total).collect();
                            }
                        }
                    });
                });
                ui.add_space(6.0);

                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(1.0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("residual_modal_scroll")
                            .max_height(340.0)
                            .show(ui, |ui| {
                                for (i, item) in scan.items.iter().enumerate() {
                                    let mut checked = scan.selected.contains(&i);
                                    let (badge, badge_col, full_path, reason, open_dir) =
                                        match &item.kind {
                                            ResidualKind::Directory(p) => {
                                                let en_m = matches!(self.settings.language, Lang::EnUs);
                                                let (b, c, r) = match item.reason.as_str() {
                                                    "install" => (
                                                        if en_m { "DIR" } else { "目录" },
                                                        pal.accent,
                                                        s.uninstall_reason_dir,
                                                    ),
                                                    "cache" => (
                                                        if en_m { "CACHE" } else { "缓存" },
                                                        pal.teal,
                                                        s.uninstall_reason_cache,
                                                    ),
                                                    _ => (
                                                        if en_m { "DIR" } else { "目录" },
                                                        pal.accent,
                                                        "",
                                                    ),
                                                };
                                                (
                                                    b,
                                                    c,
                                                    p.to_string_lossy().to_string(),
                                                    r,
                                                    Some(p.clone()),
                                                )
                                            }
                                            ResidualKind::File(p) => {
                                                let en_m = matches!(self.settings.language, Lang::EnUs);
                                                (
                                                    if en_m { "FILE" } else { "文件" },
                                                    pal.purple,
                                                    p.to_string_lossy().to_string(),
                                                    if item.reason == "shortcut" {
                                                        if en_m { "Shortcut" } else { "快捷方式" }
                                                    } else if en_m {
                                                        "Leftover file"
                                                    } else {
                                                        "残留文件"
                                                    },
                                                    p.parent().map(|d| d.to_path_buf()),
                                                )
                                            }
                                            ResidualKind::RegistryKey(k) => {
                                                let en_m = matches!(self.settings.language, Lang::EnUs);
                                                (
                                                    if en_m { "REG" } else { "注册" },
                                                    pal.orange,
                                                    k.clone(),
                                                    match item.reason.as_str() {
                                                        "service" => {
                                                            if en_m {
                                                                "Leftover service registry"
                                                            } else {
                                                                "残留服务注册表"
                                                            }
                                                        }
                                                        _ => s.uninstall_reason_registry,
                                                    },
                                                    None,
                                                )
                                            }
                                            ResidualKind::RegistryValue {
                                                key_path,
                                                value_name,
                                            } => {
                                                let en_m = matches!(self.settings.language, Lang::EnUs);
                                                (
                                                    if en_m { "REG" } else { "注册" },
                                                    pal.orange,
                                                    format!("{}\\{}", key_path, value_name),
                                                    if en_m {
                                                        "Leftover startup entry"
                                                    } else {
                                                        "残留启动项"
                                                    },
                                                    None,
                                                )
                                            }
                                        };
                                    let row_w = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, 46.0),
                                        Sense::click(),
                                    );
                                    let bg = if checked {
                                        pal.bg_row_selected
                                    } else if resp.hovered() {
                                        pal.bg_row_hover
                                    } else {
                                        pal.bg_card
                                    };
                                    ui.painter().rect_filled(rect, Rounding::ZERO, bg);
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(rect.left() + 10.0, rect.bottom()),
                                            Pos2::new(rect.right() - 10.0, rect.bottom()),
                                        ],
                                        Stroke::new(1.0_f32, pal.border_light),
                                    );
                                    let right_w = if open_dir.is_some() { 82.0 } else { 12.0 };
                                    let badge_rect = Rect::from_min_max(
                                        Pos2::new(rect.left() + 12.0, rect.top()),
                                        Pos2::new(rect.left() + 100.0, rect.bottom()),
                                    );
                                    let mut left_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(badge_rect)
                                            .layout(egui::Layout::left_to_right(
                                                egui::Align::Center,
                                            )),
                                    );
                                    left_ui.spacing_mut().item_spacing.x = 8.0;
                                    draw_vector_checkbox(&mut left_ui, pal, checked);
                                    status_badge(&mut left_ui, badge, badge_col);
                                    let text_x = rect.left() + 104.0;
                                    let text_max_right =
                                        (rect.right() - right_w - 8.0).max(text_x + 40.0);
                                    if reason.is_empty() {
                                        paint_clipped_middle(
                                            ui.painter(),
                                            Pos2::new(text_x, rect.center().y),
                                            text_max_right,
                                            &full_path,
                                            egui::FontId::proportional(12.2),
                                            pal.text_primary,
                                        );
                                    } else {
                                        paint_clipped_middle(
                                            ui.painter(),
                                            Pos2::new(text_x, rect.center().y - 8.0),
                                            text_max_right,
                                            &full_path,
                                            egui::FontId::proportional(12.2),
                                            pal.text_primary,
                                        );
                                        paint_clipped_middle(
                                            ui.painter(),
                                            Pos2::new(text_x, rect.center().y + 8.5),
                                            text_max_right,
                                            reason,
                                            egui::FontId::proportional(11.0),
                                            pal.text_muted,
                                        );
                                    }
                                    if resp.hovered() {
                                        resp.clone().on_hover_text(&full_path);
                                    }
                                    let mut open_clicked = false;
                                    if let Some(p) = open_dir {
                                        let right_rect = Rect::from_min_max(
                                            Pos2::new(rect.right() - right_w, rect.top()),
                                            Pos2::new(rect.right() - 10.0, rect.bottom()),
                                        );
                                        let mut right_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(right_rect)
                                                .layout(egui::Layout::right_to_left(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        if compact_pill_button(
                                            &mut right_ui,
                                            pal,
                                            if en { "Open" } else { "打开" },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            open_clicked = true;
                                            open_folder_in_explorer(&p);
                                        }
                                    }
                                    if !open_clicked && resp.clicked() {
                                        checked = !checked;
                                        if checked {
                                            scan.selected.insert(i);
                                        } else {
                                            scan.selected.remove(&i);
                                        }
                                    }
                                }
                            });
                    });

                theme::dialog_footer(ui, pal, |ui| {
                    if primary_cta_button(
                        ui,
                        pal,
                        Some(VecIcon::Trash),
                        &format!("{} ({})", s.uninstall_residual_clean, scan.selected.len()),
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
            },
        );

        if clean {
            self.start_clean_residuals();
        } else if !keep || close {
            self.residual_scan = None;
        }
    }

    pub(crate) fn render_orphan_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(scan) = self.orphan_scan.as_mut() else {
            return;
        };
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        let mut close = false;
        let mut clean = false;

        let keep = theme::show_content_dialog(
            ctx,
            pal,
            "orphan_modal",
            s.orphan_modal_title,
            660.0,
            |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.orphan_modal_note)
                            .size(12.2)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);

                let total = scan.items.len();
                let stale_count = scan
                    .items
                    .iter()
                    .filter(|i| i.kind == OrphanKind::StaleEntry)
                    .count();
                let dir_count = total - stale_count;
                let selected_cnt = scan.selected.len();
                let all_sel = total > 0 && selected_cnt == total;

                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if en {
                            format!(
                                "{stale_count} stale registry · {dir_count} orphan folders · {selected_cnt} selected"
                            )
                        } else {
                            format!(
                                "失效注册表 {stale_count} 项 · 孤立目录 {dir_count} 项 · 已选 {selected_cnt} 项"
                            )
                        })
                        .size(12.4)
                        .strong()
                        .color(pal.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let lbl = if all_sel { s.select_none } else { s.select_all };
                        if compact_pill_button(ui, pal, lbl, false).clicked() {
                            if all_sel {
                                scan.selected.clear();
                            } else {
                                scan.selected = (0..total).collect();
                            }
                        }
                    });
                });
                ui.add_space(6.0);

                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::same(1.0))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("orphan_modal_scroll")
                            .max_height(360.0)
                            .show(ui, |ui| {
                                for (i, item) in scan.items.iter().enumerate() {
                                    let mut checked = scan.selected.contains(&i);
                                    let is_stale = item.kind == OrphanKind::StaleEntry;
                                    let (badge, badge_col, title, subtitle, open_dir) = if is_stale
                                    {
                                        (
                                            if matches!(self.settings.language, Lang::EnUs) {
                                                "REG"
                                            } else {
                                                "注册"
                                            },
                                            pal.orange,
                                            item.label.clone(),
                                            format!("{} · {}", item.detail, s.orphan_missing_note),
                                            None,
                                        )
                                    } else {
                                        let p = PathBuf::from(&item.detail);
                                        let name = p
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_else(|| item.detail.clone());
                                        let mut meta_parts = vec![item.detail.clone()];
                                        if item.size_bytes > 0 {
                                            meta_parts.push(format_bytes(item.size_bytes));
                                        }
                                        if !item.modified.is_empty() {
                                            meta_parts.push(item.modified.clone());
                                        }
                                        (
                                            if matches!(self.settings.language, Lang::EnUs) {
                                                "DIR"
                                            } else {
                                                "目录"
                                            },
                                            pal.accent,
                                            name,
                                            meta_parts.join("  ·  "),
                                            Some(p),
                                        )
                                    };
                                    let row_w = ui.available_width();
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, 46.0),
                                        Sense::click(),
                                    );
                                    let bg = if checked {
                                        pal.bg_row_selected
                                    } else if resp.hovered() {
                                        pal.bg_row_hover
                                    } else {
                                        pal.bg_card
                                    };
                                    ui.painter().rect_filled(rect, Rounding::ZERO, bg);
                                    ui.painter().line_segment(
                                        [
                                            Pos2::new(rect.left() + 10.0, rect.bottom()),
                                            Pos2::new(rect.right() - 10.0, rect.bottom()),
                                        ],
                                        Stroke::new(1.0_f32, pal.border_light),
                                    );
                                    let right_w = if open_dir.is_some() { 82.0 } else { 12.0 };
                                    let badge_rect = Rect::from_min_max(
                                        Pos2::new(rect.left() + 12.0, rect.top()),
                                        Pos2::new(rect.left() + 92.0, rect.bottom()),
                                    );
                                    let mut left_ui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(badge_rect)
                                            .layout(egui::Layout::left_to_right(
                                                egui::Align::Center,
                                            )),
                                    );
                                    left_ui.spacing_mut().item_spacing.x = 8.0;
                                    draw_vector_checkbox(&mut left_ui, pal, checked);
                                    status_badge(&mut left_ui, badge, badge_col);
                                    let text_x = rect.left() + 96.0;
                                    let text_max_right =
                                        (rect.right() - right_w - 8.0).max(text_x + 40.0);
                                    paint_clipped_middle(
                                        ui.painter(),
                                        Pos2::new(text_x, rect.center().y - 8.0),
                                        text_max_right,
                                        &title,
                                        egui::FontId::proportional(12.6),
                                        pal.text_primary,
                                    );
                                    paint_clipped_middle(
                                        ui.painter(),
                                        Pos2::new(text_x, rect.center().y + 8.5),
                                        text_max_right,
                                        &subtitle,
                                        egui::FontId::proportional(11.2),
                                        pal.text_muted,
                                    );
                                    if resp.hovered() {
                                        resp.clone().on_hover_text(&subtitle);
                                    }
                                    let mut open_clicked = false;
                                    if let Some(p) = open_dir {
                                        let right_rect = Rect::from_min_max(
                                            Pos2::new(rect.right() - right_w, rect.top()),
                                            Pos2::new(rect.right() - 10.0, rect.bottom()),
                                        );
                                        let mut right_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(right_rect)
                                                .layout(egui::Layout::right_to_left(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        if compact_pill_button(
                                            &mut right_ui,
                                            pal,
                                            if en { "Open" } else { "打开" },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            open_clicked = true;
                                            open_folder_in_explorer(&p);
                                        }
                                    }
                                    if !open_clicked && resp.clicked() {
                                        checked = !checked;
                                        if checked {
                                            scan.selected.insert(i);
                                        } else {
                                            scan.selected.remove(&i);
                                        }
                                    }
                                }
                            });
                    });

                theme::dialog_footer(ui, pal, |ui| {
                    if primary_cta_button(
                        ui,
                        pal,
                        Some(VecIcon::Trash),
                        &format!("{} ({})", s.orphan_clean_btn, scan.selected.len()),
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
            },
        );

        if clean {
            self.start_clean_orphans();
        } else if !keep || close {
            self.orphan_scan = None;
        }
    }

    pub(crate) fn render_confirm_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        let Some(action) = self.confirm_modal.clone() else {
            return;
        };
        let lang = self.settings.language;
        let s = strings(lang);

        if let ConfirmAction::CloseUninstallProcesses { apps, processes } = action {
            let keep = theme::show_content_dialog(
                ctx,
                pal,
                "uninstall_procs_modal",
                s.modal_uninstall_proc_title,
                520.0,
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(s.modal_uninstall_proc_body)
                                .size(12.6)
                                .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::symmetric(12.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            egui::ScrollArea::vertical()
                                .max_height(220.0)
                                .show(ui, |ui| {
                                    for p in &processes {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}  (PID {}) · {}",
                                                p.process_name, p.pid, p.app_name
                                            ))
                                            .strong()
                                            .color(pal.text_primary),
                                        );
                                        ui.label(
                                            egui::RichText::new(&p.executable_path)
                                                .size(11.0)
                                                .color(pal.text_muted),
                                        );
                                        ui.add_space(4.0);
                                    }
                                });
                        });
                    theme::dialog_footer(ui, pal, |ui| {
                        if primary_cta_button(ui, pal, None, s.modal_uninstall_proc_close, true)
                            .clicked()
                        {
                            self.confirm_modal = None;
                            let apps = apps.clone();
                            let processes = processes.clone();
                            let ctx = self.egui_ctx.clone();
                            let (tx, rx) = mpsc::channel();
                            self.uninstall_watch_rx = Some(rx);
                            self.busy = true;
                            std::thread::spawn(move || {
                                let failed = close_uninstall_processes(&processes);
                                std::thread::sleep(std::time::Duration::from_millis(600));
                                let remaining = detect_uninstall_processes(&apps);
                                let _ = tx.send(WorkerEvent::UninstallProcessesClosed {
                                    apps,
                                    failed,
                                    remaining,
                                });
                                ctx.request_repaint();
                            });
                        }
                        if compact_pill_button(ui, pal, s.modal_uninstall_proc_skip, false)
                            .clicked()
                        {
                            self.confirm_modal = None;
                            let apps = apps.clone();
                            let ctx = self.egui_ctx.clone();
                            let (tx, rx) = mpsc::channel();
                            self.uninstall_watch_rx = Some(rx);
                            self.busy = true;
                            std::thread::spawn(move || {
                                let refreshed = list_installed_apps();
                                let still_present: HashSet<String> =
                                    refreshed.iter().map(|a| a.id.clone()).collect();
                                let mut residuals = Vec::new();
                                let mut seen = HashSet::new();
                                for app in &apps {
                                    if !still_present.contains(&app.id) {
                                        collect_residuals(app, &mut residuals, &mut seen);
                                    }
                                }
                                let _ = tx.send(WorkerEvent::UninstallWatched {
                                    apps: refreshed,
                                    residuals,
                                });
                                ctx.request_repaint();
                            });
                        }
                        if compact_pill_button(ui, pal, s.btn_cancel, false).clicked() {
                            self.confirm_modal = None;
                        }
                    });
                },
            );
            if !keep {
                self.confirm_modal = None;
            }
            return;
        }

        if let ConfirmAction::ElevateForClean(denied_count) = action {
            let title = s.modal_elevate_title;
            let keep = theme::show_content_dialog(ctx, pal, "elevate_modal", title, 400.0, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(fill(
                            s.modal_elevate_body,
                            &[&denied_count.to_string()],
                        ))
                        .size(12.8)
                        .color(pal.text_secondary),
                    )
                    .wrap(),
                );
                theme::dialog_footer(ui, pal, |ui| {
                    if primary_cta_button(ui, pal, None, s.modal_elevate_cta, true).clicked() {
                        self.confirm_modal = None;
                        if let Some(task) = self.pending_elevated_task.take() {
                            save_pending_elevated(&task);
                        }
                        if relaunch_as_admin() {
                            ctx.send_viewport_cmd(ViewportCommand::Close);
                        }
                    }
                    if compact_pill_button(ui, pal, s.btn_later, false).clicked() {
                        self.pending_elevated_task = None;
                        self.confirm_modal = None;
                    }
                });
            });
            if !keep {
                self.pending_elevated_task = None;
                self.confirm_modal = None;
            }
            return;
        }

        if let ConfirmAction::CleanRegistry(issues) = action {
            let title = s.modal_reg_title;
            let kinds = [
                RegIssueKind::InvalidUninstall,
                RegIssueKind::InvalidStartup,
                RegIssueKind::InvalidAppPaths,
                RegIssueKind::InvalidMuiCache,
                RegIssueKind::InvalidCompat,
                RegIssueKind::InvalidSharedDll,
                RegIssueKind::InvalidFirewallRule,
                RegIssueKind::InvalidFileAssoc,
                RegIssueKind::InvalidContextMenu,
                RegIssueKind::HistoryMru,
            ];
            let mut breakdown: Vec<(String, usize)> = Vec::new();
            for k in kinds {
                let n = issues.iter().filter(|i| i.kind == k).count();
                if n > 0 {
                    breakdown.push((k.badge_for(lang).to_string(), n));
                }
            }
            let keep = theme::show_content_dialog(ctx, pal, "clean_reg_modal", title, 420.0, |ui| {
                let msg = fill(s.modal_reg_body, &[&issues.len().to_string()]);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(msg)
                            .size(12.8)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
                if !breakdown.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                        for (lbl, n) in &breakdown {
                            status_badge(ui, &format!("{lbl} ×{n}"), pal.accent);
                        }
                    });
                }
                theme::dialog_footer(ui, pal, |ui| {
                    if primary_cta_button(ui, pal, Some(VecIcon::Trash), s.btn_clean, true)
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
            if !keep {
                self.confirm_modal = None;
            }
            return;
        }

        if let ConfirmAction::Uninstall(apps) = action {
            let title = s.modal_uninstall_title;
            let en = matches!(lang, Lang::EnUs);
            let keep = theme::show_content_dialog(ctx, pal, "uninstall_confirm_modal", title, 520.0, |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(if en {
                            format!(
                                "The official uninstaller will be launched for {} app(s):",
                                apps.len()
                                )
                            } else {
                                format!("即将启动以下 {} 个软件的官方卸载向导：", apps.len())
                            })
                            .size(12.4)
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    ui.add_space(10.0);

                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .rounding(Rounding::same(8.0))
                        .inner_margin(Margin::same(1.0))
                        .show(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("uninstall_confirm_scroll")
                                .max_height(240.0)
                                .show(ui, |ui| {
                                    for (idx, app) in apps.iter().enumerate() {
                                        let row_w = ui.available_width();
                                        let (rect, _) = ui.allocate_exact_size(
                                            Vec2::new(row_w, 46.0),
                                            Sense::hover(),
                                        );
                                        ui.painter().rect_filled(rect, Rounding::ZERO, pal.bg_card);
                                        if idx + 1 < apps.len() {
                                            ui.painter().line_segment(
                                                [
                                                    Pos2::new(rect.left() + 10.0, rect.bottom()),
                                                    Pos2::new(rect.right() - 10.0, rect.bottom()),
                                                ],
                                                Stroke::new(1.0_f32, pal.border_light),
                                            );
                                        }
                                        let inner = Rect::from_min_max(
                                            Pos2::new(rect.left() + 12.0, rect.top() + 4.0),
                                            Pos2::new(rect.right() - 12.0, rect.bottom() - 4.0),
                                        );
                                        let mut row_ui = ui.new_child(
                                            egui::UiBuilder::new()
                                                .max_rect(inner)
                                                .layout(egui::Layout::left_to_right(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        row_ui.spacing_mut().item_spacing.x = 8.0;
                                        status_badge(
                                            &mut row_ui,
                                            if matches!(self.settings.language, Lang::EnUs) {
                                                "APP"
                                            } else {
                                                "应用"
                                            },
                                            pal.accent,
                                        );
                                        row_ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 1.0;
                                            let title_line = if app.version.trim().is_empty() {
                                                app.name.clone()
                                            } else {
                                                format!("{}  {}", app.name, app.version)
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(title_line)
                                                        .size(12.6)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                )
                                                .truncate(),
                                            );
                                            if !app.publisher.trim().is_empty() {
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&app.publisher)
                                                            .size(11.2)
                                                            .color(pal.text_muted),
                                                    )
                                                    .truncate(),
                                                );
                                            }
                                        });
                                    }
                                });
                        });

                    ui.add_space(10.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if en {
                                "WCleaner only launches the uninstaller and waits for it to finish, then scans leftover directories, caches & registry keys."
                            } else {
                                "卸载向导弹出后请按其提示完成操作；WCleaner 会在卸载结束后自动扫描未清理的安装目录、缓存与注册表残留。"
                            })
                            .size(11.6)
                            .color(pal.text_muted),
                        )
                        .wrap(),
                    );
                theme::dialog_footer(ui, pal, |ui| {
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
            if !keep {
                self.confirm_modal = None;
            }
            return;
        }

        let (count, bytes) = match &action {
            ConfirmAction::DeleteDuplicates(p, b) | ConfirmAction::DeleteLargeFiles(p, b) => {
                (p.len(), *b)
            }
            ConfirmAction::CloseUninstallProcesses { .. }
            | ConfirmAction::ElevateForClean(_)
            | ConfirmAction::CleanRegistry(_)
            | ConfirmAction::Uninstall(_) => unreachable!(),
        };

        let title = s.modal_delete_title.to_string();

        let keep = theme::show_content_dialog(ctx, pal, "delete_confirm_modal", &title, 420.0, |ui| {
            let msg = fill(
                s.modal_delete_body,
                &[&count.to_string(), &format_bytes(bytes)],
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(msg)
                        .size(12.8)
                        .color(pal.text_secondary),
                )
                .wrap(),
            );
            let (recycle_label, perm_label) = (s.dup_btn_recycle, s.dup_btn_permanent);
            theme::dialog_footer(ui, pal, |ui| {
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
                        ConfirmAction::DeleteLargeFiles(ref paths, _) => {
                            self.start_delete_large_files(paths.clone(), DeleteMode::Permanent);
                        }
                        _ => {}
                    }
                    self.confirm_modal = None;
                }
                if primary_cta_button(ui, pal, Some(VecIcon::Trash), recycle_label, true).clicked()
                {
                    match action {
                        ConfirmAction::DeleteDuplicates(ref paths, _) => {
                            self.start_delete_duplicates(paths.clone(), DeleteMode::RecycleBin);
                        }
                        ConfirmAction::DeleteLargeFiles(ref paths, _) => {
                            self.start_delete_large_files(paths.clone(), DeleteMode::RecycleBin);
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
        if !keep {
            self.confirm_modal = None;
        }
    }

    /// Quarantine manager: lists same-volume quarantine batches with one-click
    /// restore and a two-step (arm → confirm) purge. Purging is destructive,
    /// so nothing is deleted without an explicit second click.
    pub(crate) fn render_quarantine_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        if !self.quarantine_modal_open {
            return;
        }
        use chrono::TimeZone;
        let s = strings(self.settings.language);

        let mut close = false;
        let mut restore_req: Option<String> = None;
        let mut purge_req: Option<String> = None;
        let mut arm_req: Option<String> = None;
        let mut purge_all_req = false;
        let mut arm_all_req = false;

        // Snapshot so the window closure only touches local variables.
        let batches = self.quarantine_batches.clone();
        let armed = self.quarantine_purge_armed.clone();

        let keep = theme::show_content_dialog(
            ctx,
            pal,
            "quarantine_modal",
            s.quarantine_title,
            580.0,
            |ui| {
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.quarantine_hint)
                            .size(12.0)
                            .color(pal.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);

                if batches.is_empty() {
                    let (rect, _) = ui.allocate_exact_size(
                        Vec2::new(ui.available_width(), 96.0),
                        Sense::hover(),
                    );
                    let galley = ui.painter().layout(
                        s.quarantine_empty.to_string(),
                        egui::FontId::proportional(13.0),
                        pal.text_muted,
                        (rect.width() - 32.0).max(160.0),
                    );
                    ui.painter().galley(
                        Pos2::new(
                            rect.center().x - galley.size().x * 0.5,
                            rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        pal.text_muted,
                    );
                } else {
                    egui::ScrollArea::vertical()
                        .max_height(300.0)
                        .show(ui, |ui| {
                            for b in &batches {
                                let when = chrono::Local
                                    .timestamp_opt(b.created_at, 0)
                                    .single()
                                    .map(|d| d.format("%Y-%m-%d %H:%M").to_string())
                                    .unwrap_or_default();
                                let mut meta = format!(
                                    "{} · {} · {}",
                                    b.item_count,
                                    format_bytes(b.total_bytes),
                                    when
                                );
                                if !b.exists {
                                    meta.push_str(&format!(" · {}", s.quarantine_batch_missing));
                                }
                                let is_armed = armed.as_deref() == Some(b.batch_id.as_str());

                                egui::Frame::none()
                                    .fill(pal.bg_surface)
                                    .stroke(Stroke::new(
                                        1.0_f32,
                                        if is_armed { pal.red } else { pal.border_light },
                                    ))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(Margin::symmetric(10.0, 6.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(&meta)
                                                        .size(12.0)
                                                        .color(pal.text_primary),
                                                )
                                                .wrap(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    let purge_clicked = if is_armed {
                                                        action_pill_button(
                                                            ui,
                                                            pal,
                                                            Some((VecIcon::Trash, pal.red)),
                                                            s.quarantine_purge,
                                                            false,
                                                            true,
                                                            true,
                                                        )
                                                        .clicked()
                                                    } else {
                                                        compact_pill_button(
                                                            ui,
                                                            pal,
                                                            s.quarantine_purge,
                                                            false,
                                                        )
                                                        .clicked()
                                                    };
                                                    if purge_clicked {
                                                        if is_armed {
                                                            purge_req = Some(b.batch_id.clone());
                                                        } else {
                                                            arm_req = Some(b.batch_id.clone());
                                                        }
                                                    }
                                                    if compact_pill_button(
                                                        ui,
                                                        pal,
                                                        s.quarantine_restore,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        restore_req = Some(b.batch_id.clone());
                                                    }
                                                },
                                            );
                                        });
                                        if is_armed {
                                            ui.add_space(2.0);
                                            ui.label(
                                                egui::RichText::new(s.quarantine_purge_confirm)
                                                    .size(11.0)
                                                    .color(pal.red),
                                            );
                                        }
                                    });
                                ui.add_space(4.0);
                            }
                        });
                }

                theme::dialog_footer(ui, pal, |ui| {
                    if compact_pill_button(ui, pal, s.btn_close, false).clicked() {
                        close = true;
                    }
                    if !batches.is_empty() {
                        let all_armed = armed.as_deref() == Some(PURGE_ALL_ARMED);
                        if all_armed {
                            ui.label(
                                egui::RichText::new(s.quarantine_purge_all_confirm)
                                    .size(11.0)
                                    .color(pal.red),
                            );
                        }
                        let all_clicked = if all_armed {
                            action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::Trash, pal.red)),
                                s.quarantine_purge_all,
                                false,
                                true,
                                true,
                            )
                            .clicked()
                        } else {
                            compact_pill_button(ui, pal, s.quarantine_purge_all, false).clicked()
                        };
                        if all_clicked {
                            if all_armed {
                                purge_all_req = true;
                            } else {
                                arm_all_req = true;
                            }
                        }
                    }
                });
            },
        );

        if !keep || close {
            self.quarantine_modal_open = false;
            self.quarantine_purge_armed = None;
        }
        if let Some(id) = arm_req {
            self.quarantine_purge_armed = Some(id);
        }
        if arm_all_req {
            self.quarantine_purge_armed = Some(PURGE_ALL_ARMED.to_string());
        }
        if let Some(id) = restore_req {
            self.start_restore_batch(id);
        }
        if let Some(id) = purge_req {
            self.start_purge_batch(id);
        }
        if purge_all_req {
            self.start_purge_all();
        }
    }
}

/// Sentinel stored in `quarantine_purge_armed` when the "purge all" button is
/// armed (a real batch id can never equal this string).
const PURGE_ALL_ARMED: &str = "__purge_all__";
