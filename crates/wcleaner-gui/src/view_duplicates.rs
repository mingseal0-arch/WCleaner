// Duplicates tab view — unified Fluent 2 layout with working filter tabs.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_duplicates_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        // Top control card (full-width, aligned with Hero, SearchBar & List Card)
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;

                        // Row 1: Filter TabList (left) + Action buttons (right)
                        ui.horizontal_centered(|ui| {
                            let opts = [
                                (DupFilter::All, s.dup_filter_all),
                                (DupFilter::SameContent, s.dup_filter_same_content),
                                (DupFilter::SameName, s.dup_filter_same_name),
                                (DupFilter::Numbered, s.dup_filter_numbered),
                            ];
                            segmented_pills_inline(ui, pal, &mut self.dup_filter, &opts);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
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

                        // Row 2: Fluent 2 path input + Add button
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let input_w = (ui.available_width() - 78.0).max(160.0);
                            let mut enter = false;
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(4.0))
                                .inner_margin(Margin::symmetric(10.0, 2.0))
                                .show(ui, |ui| {
                                    let resp = ui.add(
                                        egui::TextEdit::singleline(&mut self.dup_path_input)
                                            .frame(false)
                                            .desired_width((input_w - 20.0).max(120.0))
                                            .margin(Vec2::new(2.0, 5.0))
                                            .hint_text(s.dup_path_hint),
                                    );
                                    enter = resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                });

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
                                        self.toast = Some((
                                            fill(s.path_not_found, &[raw]),
                                            ToastKind::Warning,
                                        ));
                                    }
                                }
                            }
                        });

                        // Row 3: Quick preset dirs + SHA-256 checkbox
                        let en = matches!(lang, Lang::EnUs);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            for (label, dir) in [
                                (s.dup_preset_downloads, dirs::download_dir()),
                                (s.dup_preset_desktop, dirs::desktop_dir()),
                                (s.dup_preset_documents, dirs::document_dir()),
                                (if en { "Pictures" } else { "图片" }, dirs::picture_dir()),
                                (if en { "Videos" } else { "视频" }, dirs::video_dir()),
                                (if en { "Music" } else { "音乐" }, dirs::audio_dir()),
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
                            ui.add_space(6.0);
                            vector_checkbox_row(
                                ui,
                                pal,
                                &mut self.dup_options.verify_content_hash,
                                "SHA-256",
                            );
                        });

                        // Row 4: Selected root chips
                        if !self.dup_options.roots.is_empty() {
                            let mut remove_idx = None;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for (i, r) in self.dup_options.roots.iter().enumerate() {
                                    let lbl =
                                        format!("{}  ×", truncate_middle(&r.to_string_lossy(), 36));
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
            egui::ScrollArea::vertical()
                .id_salt("duplicates_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let visible: Vec<&DuplicateGroup> = self
                        .dup_groups
                        .iter()
                        .filter(|g| {
                            // Evaluate filter against actual group properties so all 4
                            // tabs work accurately regardless of SHA-256 toggle.
                            let all_same_name = g.files.first().is_some_and(|first| {
                                let name = first.file_name.to_lowercase();
                                g.files.iter().all(|f| f.file_name.to_lowercase() == name)
                            });
                            let any_numbered = g.files.iter().any(|f| f.is_numbered_copy);
                            let mode_ok = match self.dup_filter {
                                DupFilter::All => true,
                                DupFilter::SameContent => {
                                    g.content_verified || g.reason == DuplicateReason::SameSize
                                }
                                DupFilter::SameName => {
                                    all_same_name || g.reason == DuplicateReason::SameName
                                }
                                DupFilter::Numbered => {
                                    any_numbered || g.reason == DuplicateReason::NumberedCopy
                                }
                            };
                            mode_ok
                                && (query.is_empty()
                                    || g.label.to_lowercase().contains(&query)
                                    || g.files.iter().any(|f| {
                                        f.path.to_string_lossy().to_lowercase().contains(&query)
                                    }))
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
                            DuplicateReason::SameSize => ("SIZE", pal.orange),
                            DuplicateReason::SameName => ("NAM", pal.accent),
                            DuplicateReason::NumberedCopy => ("NUM", pal.purple),
                        };
                        let resp = render_flat_row(
                            ui,
                            pal,
                            expanded,
                            false,
                            code,
                            col,
                            &g.label,
                            &fill(s.dup_copies, &[&g.files.len().to_string()]),
                            &format_bytes(g.reclaimable_bytes),
                            pal.green,
                        )
                        .on_hover_text(g.reason.label(lang));
                        if resp.clicked() {
                            self.expanded_dup_group =
                                if expanded { None } else { Some(g.id.clone()) };
                        }

                        if expanded {
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .stroke(Stroke::new(1.0_f32, pal.border_light))
                                .rounding(Rounding::same(6.0))
                                .outer_margin(Margin::symmetric(12.0, 4.0))
                                .inner_margin(Margin::symmetric(12.0, 6.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 4.0;
                                    for item in &g.files {
                                        let mut checked = self.dup_selected.contains(&item.path);
                                        let row_w = ui.available_width();
                                        let (row_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(row_w, 32.0),
                                            Sense::hover(),
                                        );

                                        let right_w = 160.0_f32.min(row_w * 0.40);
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
                                                .layout(egui::Layout::left_to_right(
                                                    egui::Align::Center,
                                                )),
                                        );
                                        let path_str = item.path.to_string_lossy().to_string();
                                        let short = truncate_middle(&path_str, 58);
                                        if vector_checkbox_row(
                                            &mut left_ui,
                                            pal,
                                            &mut checked,
                                            &short,
                                        ) {
                                            if checked {
                                                self.dup_selected.insert(item.path.clone());
                                            } else {
                                                self.dup_selected.remove(&item.path);
                                            }
                                        }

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
                                            s.btn_open_dir,
                                            false,
                                        )
                                        .on_hover_text(&path_str)
                                        .clicked()
                                        {
                                            open_file_in_explorer(&path_str);
                                        }
                                        right_ui.add_space(8.0);
                                        right_ui.label(
                                            egui::RichText::new(format_bytes(item.size))
                                                .size(12.0)
                                                .color(pal.text_muted),
                                        );
                                    }
                                });
                        }
                    }
                });
        });
    }
}
