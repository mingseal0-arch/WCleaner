// Settings tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_settings_view(
        &mut self,
        _ctx: &egui::Context,
        ui: &mut egui::Ui,
        pal: Palette,
    ) {
        let lang = self.settings.language;
        let s = strings(lang);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_canvas)
                .inner_margin(Margin::same(16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Back, pal.text_secondary)),
                            s.btn_back,
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            self.tab = self.last_main_tab;
                        }
                    });
                    ui.add_space(10.0);

                    // Card 1: Databases (vertically centered label + right-aligned Browse)
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.label(
                            egui::RichText::new(s.settings_databases)
                                .size(14.5)
                                .strong(),
                        );
                        ui.add_space(6.0);
                        let mut db_changed = false;
                        if vector_checkbox_row(
                            ui,
                            pal,
                            &mut self.settings.enable_winapp_cn,
                            s.settings_winapp_cn,
                        ) {
                            db_changed = true;
                        }
                        ui.add_space(3.0);
                        if vector_checkbox_row(
                            ui,
                            pal,
                            &mut self.settings.enable_winapp2,
                            s.settings_winapp2,
                        ) {
                            db_changed = true;
                        }
                        ui.add_space(8.0);
                        draw_hairline(ui, pal);
                        ui.add_space(8.0);

                        ui.horizontal(|ui| {
                            let right_w = if self.settings.custom_database_path.is_some() {
                                145.0
                            } else {
                                92.0
                            };
                            let left_w = (ui.available_width() - right_w - 8.0).max(150.0);
                            ui.allocate_ui_with_layout(
                                Vec2::new(left_w, 28.0),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(s.settings_custom_db)
                                            .size(13.0)
                                            .color(pal.text_primary),
                                    );
                                },
                            );
                            ui.allocate_ui_with_layout(
                                Vec2::new(right_w, 28.0),
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if action_pill_button(
                                        ui,
                                        pal,
                                        Some((VecIcon::Folder, pal.accent)),
                                        s.settings_browse,
                                        false,
                                        false,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        if let Some(p) =
                                            pick_ini_file_windows_sta(s.settings_pick_db)
                                        {
                                            self.settings.custom_database_path =
                                                Some(p.to_string_lossy().to_string());
                                            db_changed = true;
                                        }
                                    }
                                    if self.settings.custom_database_path.is_some()
                                        && compact_pill_button(ui, pal, s.settings_clear, false)
                                            .clicked()
                                    {
                                        self.settings.custom_database_path = None;
                                        db_changed = true;
                                    }
                                },
                            );
                        });
                        if let Some(p) = &self.settings.custom_database_path {
                            ui.label(
                                egui::RichText::new(truncate_middle(p, 56))
                                    .small()
                                    .color(pal.text_muted),
                            );
                        }
                        if db_changed {
                            let _ = self.settings.save();
                            self.start_load_entries();
                        }
                    });

                    ui.add_space(10.0);

                    // Card 2: Global Exclusions (Checkbox list style matching Duplicates!)
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        let total_ex = self.settings.global_exclusions.len();
                        let sel_ex_count = self
                            .settings
                            .global_exclusions
                            .iter()
                            .filter(|r| self.selected_exclusions.contains(*r))
                            .count();

                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{} ({})",
                                    s.settings_exclusions, total_ex
                                ))
                                .size(14.5)
                                .strong(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if sel_ex_count > 0
                                        && action_pill_button(
                                            ui,
                                            pal,
                                            Some((VecIcon::Trash, pal.red)),
                                            &format!(
                                                "{} ({})",
                                                s.settings_remove_selected, sel_ex_count
                                            ),
                                            false,
                                            true,
                                            true,
                                        )
                                        .clicked()
                                    {
                                        self.settings
                                            .global_exclusions
                                            .retain(|r| !self.selected_exclusions.contains(r));
                                        self.selected_exclusions.clear();
                                        let _ = self.settings.save();
                                    }

                                    if total_ex > 0 {
                                        let all_sel = sel_ex_count == total_ex;
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            if all_sel { s.select_none } else { s.select_all },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            if all_sel {
                                                self.selected_exclusions.clear();
                                            } else {
                                                self.selected_exclusions = self
                                                    .settings
                                                    .global_exclusions
                                                    .iter()
                                                    .cloned()
                                                    .collect();
                                            }
                                        }
                                    }
                                },
                            );
                        });

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 72.0).max(160.0);
                            ui.add(
                                egui::TextEdit::singleline(&mut self.new_exclusion_input)
                                    .desired_width(w)
                                    .margin(Vec2::new(8.0, 5.0))
                                    .hint_text(s.settings_exclusion_hint),
                            );
                            if compact_pill_button(ui, pal, s.btn_add, true).clicked() {
                                let v = self.new_exclusion_input.trim().to_string();
                                if !v.is_empty() && !self.settings.global_exclusions.contains(&v) {
                                    self.settings.global_exclusions.push(v);
                                    let _ = self.settings.save();
                                    self.new_exclusion_input.clear();
                                }
                            }
                        });

                        if !self.settings.global_exclusions.is_empty() {
                            ui.add_space(6.0);
                            egui::ScrollArea::vertical()
                                .id_salt("exclusions_scroll")
                                .max_height(220.0)
                                .auto_shrink([false, false])
                                .scroll_bar_visibility(
                                    egui::scroll_area::ScrollBarVisibility::AlwaysVisible,
                                )
                                .show(ui, |ui| {
                                    let card_w = (ui.available_width() - 10.0).max(160.0);
                                    for rule in &self.settings.global_exclusions {
                                        let checked = self.selected_exclusions.contains(rule);
                                        egui::Frame::none()
                                            .fill(if checked {
                                                pal.bg_row_selected
                                            } else {
                                                pal.bg_page
                                            })
                                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(12.0, 8.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width(card_w - 20.0);
                                                ui.horizontal_top(|ui| {
                                                    let (cb_rect, cb_resp) = ui
                                                        .allocate_exact_size(
                                                            Vec2::splat(16.0),
                                                            Sense::click(),
                                                        );
                                                    let p = ui.painter();
                                                    if checked {
                                                        p.rect_filled(
                                                            cb_rect,
                                                            Rounding::same(4.0),
                                                            pal.accent,
                                                        );
                                                        let c = cb_rect.center();
                                                        let st =
                                                            Stroke::new(1.8_f32, Color32::WHITE);
                                                        p.line_segment(
                                                            [
                                                                c + Vec2::new(-3.8, 0.2),
                                                                c + Vec2::new(-1.0, 3.0),
                                                            ],
                                                            st,
                                                        );
                                                        p.line_segment(
                                                            [
                                                                c + Vec2::new(-1.0, 3.0),
                                                                c + Vec2::new(4.2, -3.0),
                                                            ],
                                                            st,
                                                        );
                                                    } else {
                                                        p.rect(
                                                            cb_rect,
                                                            Rounding::same(4.0),
                                                            pal.bg_page,
                                                            Stroke::new(1.3_f32, pal.border),
                                                        );
                                                    }
                                                    let text_resp = ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(rule)
                                                                .size(12.2)
                                                                .color(pal.text_secondary),
                                                        )
                                                        .wrap()
                                                        .sense(Sense::click()),
                                                    );
                                                    if cb_resp.clicked() || text_resp.clicked() {
                                                        if checked {
                                                            self.selected_exclusions.remove(rule);
                                                        } else {
                                                            self.selected_exclusions
                                                                .insert(rule.clone());
                                                        }
                                                    }
                                                });
                                            });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    });

                    ui.add_space(10.0);

                    // Card 3: Cleaning History
                    section_card(pal).show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(s.settings_history).size(14.5).strong());
                            if is_portable_mode() {
                                draw_subtle_tag(ui, pal, "Portable");
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if !self.settings.clean_history.is_empty()
                                        && compact_pill_button(
                                            ui,
                                            pal,
                                            s.settings_clear_history,
                                            false,
                                        )
                                        .clicked()
                                    {
                                        self.settings.clean_history.clear();
                                        let _ = self.settings.save();
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        if self.settings.clean_history.is_empty() {
                            ui.label(
                                egui::RichText::new(s.settings_no_history)
                                    .size(13.0)
                                    .color(pal.text_muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("history_scroll")
                                .max_height(220.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    let card_w = (ui.available_width() - 4.0).max(180.0);
                                    for h in self.settings.clean_history.iter().rev().take(30) {
                                        egui::Frame::none()
                                            .fill(pal.bg_page)
                                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(Margin::symmetric(12.0, 8.0))
                                            .show(ui, |ui| {
                                                ui.set_min_width(card_w - 20.0);
                                                ui.horizontal(|ui| {
                                                    ui.label(
                                                        egui::RichText::new(
                                                            h.timestamp
                                                                .format("%Y-%m-%d %H:%M")
                                                                .to_string(),
                                                        )
                                                        .size(13.0)
                                                        .color(pal.text_primary),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            let items_lbl = fill(
                                                                s.count_items,
                                                                &[&h.items_removed.to_string()],
                                                            );
                                                            draw_subtle_tag(ui, pal, &items_lbl);
                                                            ui.add_space(6.0);
                                                            ui.label(
                                                                egui::RichText::new(format_bytes(
                                                                    h.bytes_freed,
                                                                ))
                                                                .size(13.0)
                                                                .strong()
                                                                .color(if h.bytes_freed > 0 {
                                                                    pal.green
                                                                } else {
                                                                    pal.text_muted
                                                                }),
                                                            );
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(4.0);
                                    }
                                });
                        }
                    });
                });
        });
    }
}
