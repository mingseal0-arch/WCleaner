// Empty Folders cleaner tab — safe bottom-up scan & non-recursive removal.

use super::*;

impl WCleanerApp {
    pub(crate) fn start_scan_empty_folders(&mut self) {
        if self.busy {
            return;
        }
        let target = self.empty_target.clone();
        self.busy = true;
        self.toast = None;
        self.empty_results.clear();
        self.empty_selected.clear();
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let dirs = wcleaner_core::empty_folders::scan_empty_folders(&target, &cancel, 800);
            let _ = tx.send(WorkerEvent::EmptyFoldersScanned(dirs));
            ctx.request_repaint();
        });
    }

    pub(crate) fn render_empty_folders_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut do_clean = false;

        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let drives = self.disk_drives.clone();
                            for drv in drives {
                                let active = self.empty_target == drv;
                                let lbl = drv.to_string_lossy().to_string();
                                if compact_pill_button(ui, pal, &lbl, active).clicked() {
                                    self.empty_target = drv;
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if !self.empty_selected.is_empty()
                                        && compact_pill_button(
                                            ui,
                                            pal,
                                            &format!(
                                                "{} ({})",
                                                if en { "Clean" } else { "清理所选" },
                                                self.empty_selected.len()
                                            ),
                                            true,
                                        )
                                        .clicked()
                                    {
                                        do_clean = true;
                                    }
                                    if !self.empty_results.is_empty() {
                                        let all_sel =
                                            self.empty_selected.len() == self.empty_results.len();
                                        let lbl = if all_sel {
                                            if en { "Deselect All" } else { "取消全选" }
                                        } else if en {
                                            "Select All"
                                        } else {
                                            "全选"
                                        };
                                        if compact_pill_button(ui, pal, lbl, false).clicked() {
                                            if all_sel {
                                                self.empty_selected.clear();
                                            } else {
                                                self.empty_selected =
                                                    self.empty_results.iter().cloned().collect();
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    });
            });

        self.render_search_bar(
            ui,
            pal,
            if en {
                "Search empty folder path…"
            } else {
                "搜索空文件夹路径…"
            },
        );
        let q = self.search_query.to_lowercase();

        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("empty_folders_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    for dir in &self.empty_results {
                        let path_str = dir.to_string_lossy().to_string();
                        if !q.is_empty() && !path_str.to_lowercase().contains(&q) {
                            continue;
                        }
                        shown += 1;
                        let checked = self.empty_selected.contains(dir);
                        let name = dir
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path_str.clone());
                        let row_w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 48.0), Sense::click());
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
                                Pos2::new(rect.left() + 12.0, rect.bottom()),
                                Pos2::new(rect.right() - 12.0, rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, pal.border_light),
                        );

                        let left_rect = Rect::from_min_max(
                            Pos2::new(rect.left() + 12.0, rect.top() + 3.0),
                            Pos2::new(
                                (rect.right() - 96.0).max(rect.left() + 120.0),
                                rect.bottom() - 3.0,
                            ),
                        );
                        let mut left_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(left_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        left_ui.spacing_mut().item_spacing.x = 8.0;
                        draw_vector_checkbox(&mut left_ui, pal, checked);
                        draw_square_tag(&mut left_ui, "DIR", pal.teal);
                        left_ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(name)
                                        .size(12.8)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(truncate_middle(&path_str, 76))
                                        .size(11.2)
                                        .color(pal.text_muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&path_str);
                        });

                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 90.0, rect.top()),
                            Pos2::new(rect.right() - 12.0, rect.bottom()),
                        );
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        if compact_pill_button(
                            &mut right_ui,
                            pal,
                            if en { "Open" } else { "打开目录" },
                            false,
                        )
                        .clicked()
                        {
                            open_folder_in_explorer(dir);
                        }

                        if resp.clicked() {
                            if checked {
                                self.empty_selected.remove(dir);
                            } else {
                                self.empty_selected.insert(dir.clone());
                            }
                        }
                    }
                    if shown == 0 {
                        render_empty_state(
                            ui,
                            pal,
                            if self.busy {
                                if en {
                                    "Scanning empty folders…"
                                } else {
                                    "正在扫描空文件夹…"
                                }
                            } else if en {
                                "Select a drive and click Scan to find empty folders."
                            } else {
                                "选择盘符后点击「开始扫描」查找空文件夹（自动跳过系统与开发目录）。"
                            },
                        );
                    }
                });
        });

        if do_clean {
            let list: Vec<PathBuf> = self.empty_selected.iter().cloned().collect();
            let (cleaned, failed) = wcleaner_core::empty_folders::remove_empty_folders(&list);
            self.empty_results.retain(|p| p.exists());
            self.empty_selected.retain(|p| p.exists());
            self.toast = Some((
                format!("空文件夹清理完成：删除 {cleaned} 项，失败 {failed} 项"),
                if failed > 0 {
                    ToastKind::Warning
                } else {
                    ToastKind::Success
                },
            ));
        }
    }
}
