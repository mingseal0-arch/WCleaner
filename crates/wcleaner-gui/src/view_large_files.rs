// Large Files finder tab — cross-drive threshold & category filter.

use super::*;
use wcleaner_core::large_files::LargeFileCategory;

impl WCleanerApp {
    pub(crate) fn start_scan_large_files(&mut self) {
        if self.busy {
            return;
        }
        let roots: Vec<PathBuf> = if self.large_all_drives {
            self.disk_drives.clone()
        } else {
            vec![self.large_target.clone()]
        };
        if roots.is_empty() {
            return;
        }
        self.busy = true;
        self.toast = None;
        self.large_results.clear();
        self.large_selected.clear();
        self.cancel_flag.store(true, Ordering::Relaxed);
        self.cancel_flag = Arc::new(AtomicBool::new(false));
        let cancel = self.cancel_flag.clone();
        let min_bytes = self.large_min_mb.saturating_mul(1024 * 1024);
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let items =
                wcleaner_core::large_files::scan_large_files(&roots, min_bytes, 400, &cancel);
            let _ = tx.send(WorkerEvent::LargeFilesScanned(items));
            ctx.request_repaint();
        });
    }

    pub(crate) fn render_large_files_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut to_recycle: Option<Vec<PathBuf>> = None;

        // Toolbar 1: Drive selector + size threshold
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
                            let all_lbl = if en { "All Drives" } else { "全部盘符" };
                            if compact_pill_button(ui, pal, all_lbl, self.large_all_drives)
                                .clicked()
                            {
                                self.large_all_drives = true;
                            }
                            let drives = self.disk_drives.clone();
                            for drv in drives {
                                let active = !self.large_all_drives && self.large_target == drv;
                                let lbl = drv.to_string_lossy().to_string();
                                if compact_pill_button(ui, pal, &lbl, active).clicked() {
                                    self.large_all_drives = false;
                                    self.large_target = drv;
                                }
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    for (mb, lbl) in [
                                        (1024u64, "≥ 1 GB"),
                                        (500, "≥ 500 MB"),
                                        (100, "≥ 100 MB"),
                                        (50, "≥ 50 MB"),
                                    ] {
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            lbl,
                                            self.large_min_mb == mb,
                                        )
                                        .clicked()
                                        {
                                            self.large_min_mb = mb;
                                        }
                                    }
                                },
                            );
                        });
                    });
            });

        // Toolbar 2: Category filter + batch recycle
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 2.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_centered(|ui| {
                            let opts = [
                                (LargeFileCategory::All, if en { "All" } else { "全部" }),
                                (LargeFileCategory::Video, if en { "Video" } else { "视频" }),
                                (
                                    LargeFileCategory::Archive,
                                    if en { "Archive" } else { "压缩包" },
                                ),
                                (
                                    LargeFileCategory::Installer,
                                    if en { "Installer" } else { "安装包" },
                                ),
                                (
                                    LargeFileCategory::DiskImage,
                                    if en { "Image" } else { "镜像" },
                                ),
                                (LargeFileCategory::Other, if en { "Other" } else { "其他" }),
                            ];
                            segmented_pills_inline(ui, pal, &mut self.large_category, &opts);

                            if !self.large_selected.is_empty() {
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            &format!(
                                                "{} ({})",
                                                if en { "Recycle" } else { "移至回收站" },
                                                self.large_selected.len()
                                            ),
                                            true,
                                        )
                                        .clicked()
                                        {
                                            to_recycle =
                                                Some(self.large_selected.iter().cloned().collect());
                                        }
                                    },
                                );
                            }
                        });
                    });
            });

        self.render_search_bar(
            ui,
            pal,
            if en {
                "Search file name or path…"
            } else {
                "搜索大文件名或路径…"
            },
        );

        let q = self.search_query.to_lowercase();
        let cat = self.large_category;
        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("large_files_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let mut shown = 0usize;
                    for item in &self.large_results {
                        if cat != LargeFileCategory::All && item.category != cat {
                            continue;
                        }
                        let path_str = item.path.to_string_lossy().to_string();
                        if !q.is_empty()
                            && !item.name.to_lowercase().contains(&q)
                            && !path_str.to_lowercase().contains(&q)
                        {
                            continue;
                        }
                        shown += 1;
                        let checked = self.large_selected.contains(&item.path);
                        let row_w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 52.0), Sense::click());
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
                            Pos2::new(rect.left() + 12.0, rect.top() + 4.0),
                            Pos2::new(
                                (rect.right() - 180.0).max(rect.left() + 120.0),
                                rect.bottom() - 4.0,
                            ),
                        );
                        let mut left_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(left_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        left_ui.spacing_mut().item_spacing.x = 8.0;
                        draw_vector_checkbox(&mut left_ui, pal, checked);
                        let bcol = match item.category {
                            LargeFileCategory::Video => pal.purple,
                            LargeFileCategory::Archive => pal.orange,
                            LargeFileCategory::Installer => pal.accent,
                            LargeFileCategory::DiskImage => pal.teal,
                            _ => pal.text_muted,
                        };
                        draw_square_tag(&mut left_ui, item.category.badge(), bcol);
                        left_ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.5;
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&item.name)
                                        .size(13.0)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate(),
                            );
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(truncate_middle(&path_str, 72))
                                        .size(11.2)
                                        .color(pal.text_muted),
                                )
                                .truncate(),
                            )
                            .on_hover_text(&path_str);
                        });

                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 174.0, rect.top()),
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
                            open_file_in_explorer(&path_str);
                        }
                        right_ui.add_space(8.0);
                        right_ui.label(
                            egui::RichText::new(format_bytes(item.size))
                                .size(12.6)
                                .strong()
                                .color(pal.green),
                        );

                        if resp.clicked() {
                            if checked {
                                self.large_selected.remove(&item.path);
                            } else {
                                self.large_selected.insert(item.path.clone());
                            }
                        }
                    }
                    if shown == 0 {
                        render_empty_state(
                            ui,
                            pal,
                            if self.busy {
                                if en {
                                    "Scanning large files…"
                                } else {
                                    "正在扫描大文件…"
                                }
                            } else if en {
                                "Select a drive and click Scan to find large files."
                            } else {
                                "选择盘符与体积阈值后点击「开始扫描」查找大文件。"
                            },
                        );
                    }
                });
        });

        if let Some(paths) = to_recycle {
            let summary =
                wcleaner_core::duplicates::delete_paths(&paths, DeleteMode::RecycleBin);
            let ok = summary.deleted_count;
            let fail = summary.failed_count;
            for p in &paths {
                if !p.exists() {
                    self.large_selected.remove(p);
                }
            }
            let removed: HashSet<PathBuf> = paths.into_iter().filter(|p| !p.exists()).collect();
            self.large_results.retain(|i| !removed.contains(&i.path));
            self.toast = Some((
                format!("已移至回收站 {ok} 项，失败 {fail} 项"),
                if fail > 0 {
                    ToastKind::Warning
                } else {
                    ToastKind::Success
                },
            ));
        }
    }
}
