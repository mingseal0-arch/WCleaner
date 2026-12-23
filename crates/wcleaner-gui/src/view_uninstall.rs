// Uninstall tab view — unified Fluent 2 layout.
// System updates are hidden; residual scanning targets already-uninstalled
// leftover entries/folders directly (no need to select installed apps first).

use super::*;

impl WCleanerApp {
    pub(crate) fn render_uninstall_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        // Compute visible non-update installed apps once
        let apps_only_count = self.uninstall_apps.iter().filter(|a| !a.is_update).count();
        let visible: Vec<InstalledApp> = self
            .uninstall_apps
            .iter()
            .filter(|a| !a.is_update && self.uninstall_query_matches(a))
            .cloned()
            .collect();
        let visible_ids: Vec<String> = visible.iter().map(|a| a.id.clone()).collect();

        // Single sleek Fluent 2 toolbar card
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
                            ui.label(
                                egui::RichText::new(fill(
                                    s.uninstall_heading,
                                    &[&apps_only_count.to_string()],
                                ))
                                .size(13.2)
                                .strong()
                                .color(pal.text_primary),
                            );

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    // Single accurate residual button: scans already-uninstalled leftovers
                                    let res_lbl = if en {
                                        "Scan Leftovers"
                                    } else {
                                        "扫描已卸载残留"
                                    };
                                    if action_pill_button(
                                        ui,
                                        pal,
                                        Some((VecIcon::Search, pal.accent)),
                                        res_lbl,
                                        false,
                                        false,
                                        !self.busy,
                                    )
                                    .clicked()
                                        && !self.busy
                                    {
                                        self.start_orphan_scan();
                                    }

                                    let refresh_lbl = if self.uninstall_loaded {
                                        s.btn_uninstall_refresh
                                    } else {
                                        s.btn_uninstall_scan
                                    };
                                    if compact_pill_button(ui, pal, refresh_lbl, false).clicked()
                                        && !self.busy
                                    {
                                        self.load_installed_apps();
                                    }

                                    if !visible_ids.is_empty() {
                                        let all_selected = visible_ids
                                            .iter()
                                            .all(|id| self.uninstall_selected.contains(id));
                                        let sel_label = if all_selected {
                                            s.select_none
                                        } else {
                                            s.select_all
                                        };
                                        if compact_pill_button(ui, pal, sel_label, false).clicked()
                                        {
                                            if all_selected {
                                                for id in &visible_ids {
                                                    self.uninstall_selected.remove(id);
                                                }
                                            } else {
                                                for id in &visible_ids {
                                                    self.uninstall_selected.insert(id.clone());
                                                }
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    });
            });

        self.render_search_bar(ui, pal, s.uninstall_search_placeholder);

        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("uninstall_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if visible.is_empty() {
                        if self.uninstall_apps.is_empty() {
                            render_empty_state(ui, pal, s.uninstall_empty_hint);
                        } else {
                            render_empty_state(ui, pal, s.uninstall_empty_none);
                        }
                        return;
                    }

                    for app in &visible {
                        let selected = self.uninstall_selected.contains(&app.id);
                        let row_w = ui.available_width();
                        let row_h = 54.0;
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());

                        let bg = if selected {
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

                        // Right metadata area: scope badge + size
                        let right_w = 148.0_f32.min(row_w * 0.35);
                        let left_rect = Rect::from_min_max(
                            Pos2::new(rect.left() + 14.0, rect.top() + 4.0),
                            Pos2::new(
                                (rect.right() - right_w - 10.0).max(rect.left() + 120.0),
                                rect.bottom() - 4.0,
                            ),
                        );
                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - right_w, rect.top()),
                            Pos2::new(rect.right() - 14.0, rect.bottom()),
                        );

                        // Left: checkbox + APP badge + unified 2-line title / publisher+version
                        let mut left_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(left_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        left_ui.spacing_mut().item_spacing.x = 10.0;
                        draw_vector_checkbox(&mut left_ui, pal, selected);
                        draw_square_tag(&mut left_ui, "APP", pal.accent);

                        left_ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.5;
                            // Avoid duplicating version when name already contains it
                            let title = if app.version.is_empty()
                                || app.name.contains(app.version.as_str())
                            {
                                app.name.clone()
                            } else {
                                format!("{}  {}", app.name, app.version)
                            };
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(title)
                                        .size(13.2)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate(),
                            );
                            let mut sub_parts = Vec::new();
                            if !app.publisher.is_empty() {
                                sub_parts.push(app.publisher.as_str());
                            }
                            if !app.has_uninstall_command() {
                                sub_parts.push(s.uninstall_no_command);
                            }
                            if !sub_parts.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(sub_parts.join(" · "))
                                            .size(11.4)
                                            .color(pal.text_muted),
                                    )
                                    .truncate(),
                                );
                            }
                        });

                        // Right: size + scope badge
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        right_ui.spacing_mut().item_spacing.x = 8.0;
                        let (metric, metric_col) = match app.reported_size() {
                            Some(b) => (format_bytes(b), pal.text_primary),
                            None => ("\u{2014}".to_string(), pal.text_muted),
                        };
                        right_ui.label(
                            egui::RichText::new(metric)
                                .size(12.5)
                                .strong()
                                .color(metric_col),
                        );
                        draw_subtle_tag(&mut right_ui, pal, app.scope.badge());

                        if resp.clicked() {
                            if selected {
                                self.uninstall_selected.remove(&app.id);
                            } else {
                                self.uninstall_selected.insert(app.id.clone());
                            }
                        }
                    }
                });
        });
    }

    pub(crate) fn uninstall_query_matches(&self, app: &InstalledApp) -> bool {
        let query = self.search_query.to_lowercase();
        query.is_empty()
            || app.name.to_lowercase().contains(&query)
            || app.publisher.to_lowercase().contains(&query)
            || app.version.to_lowercase().contains(&query)
    }
}
