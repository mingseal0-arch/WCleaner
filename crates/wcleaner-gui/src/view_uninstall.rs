// Uninstall tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_uninstall_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let s = strings(self.settings.language);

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
                                (UninstallFilter::All, s.uninstall_filter_all),
                                (UninstallFilter::Apps, s.uninstall_filter_apps),
                                (UninstallFilter::Updates, s.uninstall_filter_updates),
                            ];
                            segmented_pills(ui, pal, &mut self.uninstall_filter, &opts);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if compact_pill_button(ui, pal, s.orphan_scan_btn, false)
                                        .clicked()
                                        && !self.busy
                                    {
                                        self.start_orphan_scan();
                                    }
                                    if self.uninstall_loaded
                                        && compact_pill_button(
                                            ui,
                                            pal,
                                            s.uninstall_residual_scan,
                                            false,
                                        )
                                        .clicked()
                                        && !self.busy
                                    {
                                        let picked: Vec<InstalledApp> = self
                                            .uninstall_apps
                                            .iter()
                                            .filter(|a| self.uninstall_selected.contains(&a.id))
                                            .cloned()
                                            .collect();
                                        if picked.is_empty() {
                                            self.toast = Some((
                                                s.uninstall_need_selection.to_string(),
                                                ToastKind::Info,
                                            ));
                                        } else {
                                            self.scan_residuals_for(picked);
                                        }
                                    }
                                    let label = if self.uninstall_loaded {
                                        s.btn_uninstall_refresh
                                    } else {
                                        s.btn_uninstall_scan
                                    };
                                    if compact_pill_button(ui, pal, label, false).clicked()
                                        && !self.busy
                                    {
                                        self.load_installed_apps();
                                    }
                                },
                            );
                        });
                    });
            });

        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let count = self.uninstall_apps.len();
                    ui.label(
                        egui::RichText::new(fill(s.uninstall_heading, &[&count.to_string()]))
                            .size(13.5)
                            .strong(),
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let visible_ids: Vec<String> = self
                            .uninstall_apps
                            .iter()
                            .filter(|a| self.uninstall_filter_matches(a))
                            .filter(|a| self.uninstall_query_matches(a))
                            .map(|a| a.id.clone())
                            .collect();
                        let all_selected = !visible_ids.is_empty()
                            && visible_ids
                                .iter()
                                .all(|id| self.uninstall_selected.contains(id));
                        let sel_label = if all_selected {
                            s.select_none
                        } else {
                            s.select_all
                        };
                        if compact_pill_button(ui, pal, sel_label, false).clicked() {
                            if all_selected {
                                for id in &visible_ids {
                                    self.uninstall_selected.remove(id);
                                }
                            } else {
                                for id in visible_ids {
                                    self.uninstall_selected.insert(id);
                                }
                            }
                        }
                    });
                });
            });

        self.render_search_bar(ui, pal, s.uninstall_search_placeholder);

        let visible: Vec<&InstalledApp> = self
            .uninstall_apps
            .iter()
            .filter(|a| self.uninstall_filter_matches(a) && self.uninstall_query_matches(a))
            .collect();

        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if visible.is_empty() {
                if self.uninstall_apps.is_empty() {
                    render_empty_state(ui, pal, s.uninstall_empty_hint);
                } else {
                    render_empty_state(ui, pal, s.uninstall_empty_none);
                }
                return;
            }

            for app in visible {
                let selected = self.uninstall_selected.contains(&app.id);
                let (tag_code, tag_col) = if app.is_update {
                    ("UPD", pal.orange)
                } else {
                    ("APP", pal.purple)
                };
                let pill = if app.has_uninstall_command() {
                    app.scope.badge().to_string()
                } else {
                    s.uninstall_no_command.to_string()
                };
                let (metric, metric_col) = match app.reported_size() {
                    Some(b) => (format_bytes(b), pal.text_secondary),
                    None if app.has_uninstall_command() => ("\u{2014}".to_string(), pal.text_muted),
                    None => (s.uninstall_no_command.to_string(), pal.text_muted),
                };
                let title = if app.version.is_empty() {
                    app.name.clone()
                } else {
                    format!("{}  {}", app.name, app.version)
                };
                let resp = render_flat_row(
                    ui, pal, selected, true, tag_code, tag_col, &title, &pill, &metric, metric_col,
                );
                if resp.clicked() {
                    if selected {
                        self.uninstall_selected.remove(&app.id);
                    } else {
                        self.uninstall_selected.insert(app.id.clone());
                    }
                }
                if !app.publisher.is_empty() {
                    ui.horizontal(|ui| {
                        ui.add_space(58.0);
                        ui.label(
                            egui::RichText::new(&app.publisher)
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                }
            }
        });
        });
    }

    pub(crate) fn uninstall_filter_matches(&self, app: &InstalledApp) -> bool {
        match self.uninstall_filter {
            UninstallFilter::All => true,
            UninstallFilter::Apps => !app.is_update,
            UninstallFilter::Updates => app.is_update,
        }
    }

    pub(crate) fn uninstall_query_matches(&self, app: &InstalledApp) -> bool {
        let query = self.search_query.to_lowercase();
        query.is_empty()
            || app.name.to_lowercase().contains(&query)
            || app.publisher.to_lowercase().contains(&query)
            || app.version.to_lowercase().contains(&query)
    }
}
