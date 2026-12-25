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
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 10.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;

                        // Row 1: Filter TabList (left) + Action buttons (right), locked to 28px height
                        let row_w = ui.available_width();
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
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
                                            && compact_pill_button(
                                                ui,
                                                pal,
                                                s.dup_btn_rescan,
                                                false,
                                            )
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
                            },
                        );

                        // Row 2: Fluent 2 path input + Add button, flush right-aligned at 28px height
                        let add_galley = ui.painter().layout_no_wrap(
                            s.btn_add.to_string(),
                            egui::FontId::proportional(12.0),
                            pal.text_primary,
                        );
                        let add_btn_w = add_galley.size().x + 18.0;
                        let gap = 8.0_f32;
                        let input_w = (row_w - add_btn_w - gap).max(160.0);
                        let mut enter = false;
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                let (box_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(input_w, 28.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect(
                                    box_rect,
                                    Rounding::same(4.0),
                                    pal.bg_surface,
                                    Stroke::new(1.0_f32, pal.border),
                                );
                                let inner_rect = box_rect.shrink2(Vec2::new(10.0, 2.0));
                                let mut te_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let resp = te_ui.add(
                                    egui::TextEdit::singleline(&mut self.dup_path_input)
                                        .frame(false)
                                        .desired_width(inner_rect.width())
                                        .margin(Vec2::new(0.0, 3.0))
                                        .hint_text(s.dup_path_hint),
                                );
                                enter = resp.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));

                                if compact_pill_button(ui, pal, s.btn_add, false).clicked() || enter
                                {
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
                            },
                        );

                        // Row 3: Quick preset dirs + vertically-centered SHA-256 checkbox
                        let en = matches!(lang, Lang::EnUs);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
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
                            let cb_lbl = "SHA-256";
                            let cb_gal = ui.painter().layout_no_wrap(
                                cb_lbl.to_string(),
                                egui::FontId::proportional(12.2),
                                pal.text_primary,
                            );
                            let cb_w = 16.0 + 6.0 + cb_gal.size().x + 4.0;
                            let (cb_rect, cb_resp) =
                                ui.allocate_exact_size(Vec2::new(cb_w, 28.0), Sense::click());
                            let box_r = Rect::from_center_size(
                                Pos2::new(cb_rect.left() + 8.0, cb_rect.center().y),
                                Vec2::splat(16.0),
                            );
                            theme::draw_vector_checkbox_in_rect(
                                ui.painter(),
                                box_r,
                                pal,
                                self.dup_options.verify_content_hash,
                            );
                            ui.painter().galley(
                                Pos2::new(
                                    box_r.right() + 6.0,
                                    cb_rect.center().y - cb_gal.size().y * 0.5,
                                ),
                                cb_gal,
                                pal.text_primary,
                            );
                            if cb_resp.clicked() {
                                self.dup_options.verify_content_hash =
                                    !self.dup_options.verify_content_hash;
                            }
                        });

                        // Row 4: Selected root chips
                        if !self.dup_options.roots.is_empty() {
                            let mut remove_idx = None;
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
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
                        let en_tag = matches!(lang, Lang::EnUs);
                        let (code, col) = match g.reason {
                            DuplicateReason::SameContent => (if en_tag { "SHA" } else { "内容" }, pal.red),
                            DuplicateReason::SameSize => (if en_tag { "SIZE" } else { "大小" }, pal.orange),
                            DuplicateReason::SameName => (if en_tag { "NAM" } else { "同名" }, pal.accent),
                            DuplicateReason::NumberedCopy => (if en_tag { "NUM" } else { "副本" }, pal.purple),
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
                                    let newest_idx = g
                                        .files
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, f)| f.modified_secs > 0)
                                        .max_by_key(|(_, f)| f.modified_secs)
                                        .map(|(idx, _)| idx);
                                    let en_row = matches!(lang, Lang::EnUs);
                                    for (fi, item) in g.files.iter().enumerate() {
                                        let mut checked = self.dup_selected.contains(&item.path);
                                        let is_newest = newest_idx == Some(fi);
                                        let row_w = ui.available_width();
                                        let (row_rect, _) = ui.allocate_exact_size(
                                            Vec2::new(row_w, 32.0),
                                            Sense::hover(),
                                        );

                                        let right_w = 270.0_f32.min(row_w * 0.45);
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
                                        let short = truncate_middle(&path_str, 52);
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
                                        if is_newest {
                                            left_ui.add_space(6.0);
                                            status_badge(
                                                &mut left_ui,
                                                if en_row { "Newest" } else { "最新" },
                                                pal.green,
                                            );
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
                                        if item.modified_secs > 0 {
                                            if let Some(dt) =
                                                chrono::DateTime::<chrono::Utc>::from_timestamp(
                                                    item.modified_secs as i64,
                                                    0,
                                                )
                                            {
                                                let local_dt = dt.with_timezone(&chrono::Local);
                                                right_ui.add_space(10.0);
                                                right_ui.label(
                                                    egui::RichText::new(
                                                        local_dt.format("%Y-%m-%d %H:%M").to_string(),
                                                    )
                                                    .size(11.3)
                                                    .color(if is_newest {
                                                        pal.green
                                                    } else {
                                                        pal.text_muted
                                                    }),
                                                );
                                            }
                                        }
                                    }
                                });
                        }
                    }
                });
        });
    }
}
