// Duplicates tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_duplicates_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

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
                        ui.horizontal_wrapped(|ui| {
                            let opts = [
                                (DupFilter::All, s.dup_filter_all),
                                (DupFilter::SameContent, s.dup_filter_same_content),
                                (DupFilter::SameName, s.dup_filter_same_name),
                                (DupFilter::Numbered, s.dup_filter_numbered),
                            ];
                            segmented_pills(ui, pal, &mut self.dup_filter, &opts);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if compact_pill_button(ui, pal, s.dup_smart_select, false)
                                        .clicked()
                                    {
                                        self.dup_selected =
                                            smart_select_duplicates(&self.dup_groups);
                                    }
                                    if !self.dup_groups.is_empty()
                                        && compact_pill_button(ui, pal, s.dup_btn_rescan, false)
                                            .clicked()
                                        && !self.busy
                                    {
                                        self.start_scan_duplicates();
                                    }
                                    if compact_pill_button(ui, pal, s.btn_add_folder, false)
                                        .clicked()
                                    {
                                        self.pick_folder_sync(FolderPickTarget::Duplicates);
                                    }
                                },
                            );
                        });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.dup_path_input)
                            .desired_width(input_w)
                            .hint_text(s.dup_path_hint),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(ui, pal, s.btn_add, false).clicked() || enter {
                        let raw = self.dup_path_input.trim().trim_matches('"');
                        if !raw.is_empty() {
                            let p = PathBuf::from(raw);
                            if p.is_dir() {
                                if !self.dup_options.roots.contains(&p) {
                                    self.dup_options.roots.push(p);
                                }
                                self.dup_path_input.clear();
                            } else {
                                self.toast =
                                    Some((fill(s.path_not_found, &[raw]), ToastKind::Warning));
                            }
                        }
                    }
                });

                ui.add_space(5.0);
                ui.horizontal_wrapped(|ui| {
                    for (label, dir) in [
                        (s.dup_preset_downloads, dirs::download_dir()),
                        (s.dup_preset_desktop, dirs::desktop_dir()),
                        (s.dup_preset_documents, dirs::document_dir()),
                    ] {
                        if let Some(d) = dir {
                            let active = self.dup_options.roots.contains(&d);
                            if compact_pill_button(ui, pal, label, active).clicked() {
                                if active {
                                    self.dup_options.roots.retain(|x| x != &d);
                                } else {
                                    self.dup_options.roots.push(d);
                                }
                            }
                        }
                    }
                    ui.add_space(4.0);
                    vector_checkbox_row(
                        ui,
                        pal,
                        &mut self.dup_options.verify_content_hash,
                        "SHA-256",
                    );
                });

                if !self.dup_options.roots.is_empty() {
                    ui.add_space(4.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.dup_options.roots.iter().enumerate() {
                            let lbl = format!("{}  ×", truncate_middle(&r.to_string_lossy(), 36));
                            if compact_pill_button(ui, pal, &lbl, true).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.dup_options.roots.remove(i);
                    }
                }
                    });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let visible: Vec<&DuplicateGroup> = self
                .dup_groups
                .iter()
                .filter(|g| {
                    let mode_ok = match self.dup_filter {
                        DupFilter::All => true,
                        DupFilter::SameContent => {
                            matches!(
                                g.reason,
                                DuplicateReason::SameContent | DuplicateReason::SameSize
                            )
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
                    DuplicateReason::SameContent => ("SHA", pal.red),
                    // Size-only grouping (hash verification off) is NOT a content
                    // match; showing "SHA" there would be misleading.
                    DuplicateReason::SameSize => ("SIZE", pal.orange),
                    DuplicateReason::SameName => ("NAM", pal.accent),
                    DuplicateReason::NumberedCopy => ("NUM", pal.purple),
                };
                // When a content-verified group mixes different file names (e.g.
                // runtime DLLs shipped under both generic and versioned names),
                // surface the reason inline so the grouping is self-explanatory.
                let mut names: Vec<&str> = g.files.iter().map(|f| f.file_name.as_str()).collect();
                names.sort();
                names.dedup();
                let title = if names.len() > 1 {
                    format!("{} · {}", g.label, g.reason.label(lang))
                } else {
                    g.label.clone()
                };
                let resp = render_flat_row(
                    ui,
                    pal,
                    expanded,
                    false,
                    code,
                    col,
                    &title,
                    &fill(s.dup_copies, &[&g.files.len().to_string()]),
                    &format_bytes(g.reclaimable_bytes),
                    pal.green,
                )
                .on_hover_text(g.reason.label(lang));
                if resp.clicked() {
                    self.expanded_dup_group = if expanded { None } else { Some(g.id.clone()) };
                }

                if expanded {
                    egui::Frame::none()
                        .fill(pal.bg_surface)
                        .stroke(Stroke::new(1.0_f32, pal.border_light))
                        .rounding(Rounding::same(6.0))
                        .outer_margin(Margin::symmetric(10.0, 4.0))
                        .inner_margin(Margin::symmetric(12.0, 6.0))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            for item in &g.files {
                                let mut checked = self.dup_selected.contains(&item.path);
                                let row_w = ui.available_width();
                                let (row_rect, _) =
                                    ui.allocate_exact_size(Vec2::new(row_w, 28.0), Sense::hover());

                                let right_w = 148.0_f32.min(row_w * 0.40);
                                let left_rect = Rect::from_min_max(
                                    row_rect.left_top(),
                                    Pos2::new(
                                        (row_rect.right() - right_w - 8.0)
                                            .max(row_rect.left() + 100.0),
                                        row_rect.bottom(),
                                    ),
                                );
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(row_rect.right() - right_w, row_rect.top()),
                                    row_rect.right_bottom(),
                                );

                                let mut left_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(left_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let path_str = item.path.to_string_lossy().to_string();
                                let short = truncate_middle(&path_str, 52);
                                if vector_checkbox_row(&mut left_ui, pal, &mut checked, &short) {
                                    if checked {
                                        self.dup_selected.insert(item.path.clone());
                                    } else {
                                        self.dup_selected.remove(&item.path);
                                    }
                                }

                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
                                    .on_hover_text(&path_str)
                                    .clicked()
                                {
                                    open_file_in_explorer(&path_str);
                                }
                                right_ui.add_space(6.0);
                                right_ui.label(
                                    egui::RichText::new(format_bytes(item.size))
                                        .small()
                                        .color(pal.text_muted),
                                );
                            }
                        });
                    draw_hairline(ui, pal);
                }
            }
        });
        });
    }
}
