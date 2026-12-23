// Cleaner tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_cleaner_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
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
                                (CleanerFilter::DefaultClean, s.clean_filter_default),
                                (CleanerFilter::AiCaches, s.clean_filter_ai),
                                (CleanerFilter::CustomSelect, s.clean_filter_select),
                                (CleanerFilter::ChineseApps, s.clean_filter_cn),
                                (CleanerFilter::SystemBrowser, s.clean_filter_system),
                                (CleanerFilter::ScanResults, s.clean_filter_results),
                            ];
                            segmented_pills(ui, pal, &mut self.cleaner_filter, &opts);
                        });
                        if self.cleaner_filter != CleanerFilter::AiCaches {
                            ui.add_space(6.0);
                            draw_hairline(ui, pal);
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(s.clean_mode_label)
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                );
                                let mode_opts = [
                                    (CleanMode::Quarantine, s.clean_mode_quarantine),
                                    (CleanMode::Delete, s.clean_mode_delete),
                                ];
                                let mut mode = self.settings.clean_mode;
                                if segmented_pills(ui, pal, &mut mode, &mode_opts) {
                                    self.settings.clean_mode = mode;
                                    let _ = self.settings.save();
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if compact_pill_button(ui, pal, s.btn_quarantine, false)
                                            .clicked()
                                        {
                                            self.open_quarantine_manager();
                                        }
                                    },
                                );
                            });
                        }
                    });
            });

        // The AI & Dev cache filter shows a dedicated view (merged from the old
        // standalone AI Cache tab); the regular entry list is not used there.
        if self.cleaner_filter == CleanerFilter::AiCaches {
            self.render_ai_cache_view(ui, pal);
            return;
        }

        let query = self.search_query.to_lowercase();
        let filtered_indices: Vec<usize> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                let cat = resolve_category(e);
                let mode_ok = match self.cleaner_filter {
                    CleanerFilter::DefaultClean => e.warning.is_none(),
                    CleanerFilter::AiCaches => false,
                    CleanerFilter::CustomSelect => true,
                    CleanerFilter::ChineseApps => cat.key == "国产常用软件",
                    CleanerFilter::SystemBrowser => matches!(
                        cat.key.as_str(),
                        "Windows"
                            | "Microsoft Edge"
                            | "Google Chrome"
                            | "Mozilla Firefox"
                            | "Internet"
                            | "Brave"
                            | "Opera"
                            | "Vivaldi"
                    ),
                    CleanerFilter::ScanResults => false,
                };
                if !mode_ok {
                    return false;
                }
                if query.is_empty() {
                    return true;
                }
                let cat_label = localize_category(&cat.key, lang).to_lowercase();
                e.name.to_lowercase().contains(&query) || cat_label.contains(&query)
            })
            .map(|(i, _)| i)
            .collect();

        let count_shown = if self.cleaner_filter == CleanerFilter::ScanResults {
            self.scan_results.len()
        } else {
            filtered_indices.len()
        };

        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let heading = if self.cleaner_filter == CleanerFilter::ScanResults {
                        format!("{} ({})", s.cleaner_heading_results, count_shown)
                    } else {
                        format!("{} ({})", s.cleaner_heading_entries, count_shown)
                    };
                    ui.label(egui::RichText::new(heading).size(13.5).strong());

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.cleaner_filter != CleanerFilter::ScanResults {
                            let all_selected = !filtered_indices.is_empty()
                                && filtered_indices.iter().all(|&i| {
                                    self.selected_entries.contains(&self.entries[i].name)
                                });
                            let sel_label = if all_selected {
                                s.select_none
                            } else {
                                s.select_all
                            };
                            if compact_pill_button(ui, pal, sel_label, false).clicked() {
                                if all_selected {
                                    for &i in &filtered_indices {
                                        self.selected_entries.remove(&self.entries[i].name);
                                    }
                                } else {
                                    for &i in &filtered_indices {
                                        self.selected_entries.insert(self.entries[i].name.clone());
                                    }
                                }
                            }
                        }
                    });
                });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);

        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            if self.cleaner_filter == CleanerFilter::ScanResults {
                if self.scan_results.is_empty() {
                    render_empty_state(ui, pal, s.cleaner_empty_scan);
                    return;
                }

                for r in &self.scan_results {
                    if !query.is_empty() && !r.entry_name.to_lowercase().contains(&query) {
                        continue;
                    }
                    let expanded =
                        self.expanded_scan_entry.as_deref() == Some(r.entry_name.as_str());
                    let resp = render_flat_row(
                        ui,
                        pal,
                        expanded,
                        false,
                        "HIT",
                        pal.accent,
                        &r.entry_name,
                        &fill(s.clean_hit_files, &[&r.files.len().to_string()]),
                        &format_bytes(r.total_bytes),
                        pal.green,
                    );
                    if resp.clicked() {
                        self.expanded_scan_entry = if expanded {
                            None
                        } else {
                            Some(r.entry_name.clone())
                        };
                    }
                    if expanded {
                        egui::Frame::none()
                            .fill(pal.bg_surface)
                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                            .rounding(Rounding::same(6.0))
                            .outer_margin(Margin::symmetric(10.0, 4.0))
                            .inner_margin(Margin::symmetric(12.0, 6.0))
                            .show(ui, |ui| {
                                let limit = self
                                    .scan_file_limits
                                    .get(&r.entry_name)
                                    .copied()
                                    .unwrap_or(60);
                                let checked_count = r
                                    .files
                                    .iter()
                                    .filter(|f| self.scan_selected_files.contains(&f.path))
                                    .count();
                                ui.label(
                                    egui::RichText::new(fill(
                                        s.clean_entry_selected,
                                        &[&checked_count.to_string(), &r.files.len().to_string()],
                                    ))
                                    .small()
                                    .color(pal.text_muted),
                                );
                                for f in r.files.iter().take(limit) {
                                    let mut checked = self.scan_selected_files.contains(&f.path);
                                    let row_w = ui.available_width();
                                    let (row_rect, _) = ui.allocate_exact_size(
                                        Vec2::new(row_w, 28.0),
                                        Sense::hover(),
                                    );

                                    let right_w = 148.0_f32.min(row_w * 0.40);
                                    let left_rect = Rect::from_min_max(
                                        row_rect.left_top(),
                                        Pos2::new(
                                            (row_rect.right() - right_w - 8.0)
                                                .max(row_rect.left() + 80.0),
                                            row_rect.bottom(),
                                        ),
                                    );
                                    let right_rect = Rect::from_min_max(
                                        Pos2::new(row_rect.right() - right_w, row_rect.top()),
                                        row_rect.right_bottom(),
                                    );

                                    let mut left_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(left_rect).layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                        ),
                                    );
                                    let short_path = truncate_middle(&f.path, 42);
                                    if vector_checkbox_row(
                                        &mut left_ui,
                                        pal,
                                        &mut checked,
                                        &short_path,
                                    ) {
                                        if checked {
                                            self.scan_selected_files.insert(f.path.clone());
                                        } else {
                                            self.scan_selected_files.remove(&f.path);
                                        }
                                    }

                                    let mut right_ui = ui.new_child(
                                        egui::UiBuilder::new().max_rect(right_rect).layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                        ),
                                    );
                                    if compact_pill_button(
                                        &mut right_ui,
                                        pal,
                                        s.btn_open_dir,
                                        false,
                                    )
                                    .on_hover_text(&f.path)
                                    .clicked()
                                    {
                                        open_file_in_explorer(&f.path);
                                    }
                                    right_ui.add_space(6.0);
                                    right_ui.label(
                                        egui::RichText::new(format_bytes(f.size))
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                }
                                if r.files.len() > limit {
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(fill(
                                                s.clean_more_hidden,
                                                &[&(r.files.len() - limit).to_string()],
                                            ))
                                            .small()
                                            .color(pal.text_muted),
                                        );
                                        if compact_pill_button(ui, pal, s.btn_load_more, false)
                                            .clicked()
                                        {
                                            *self
                                                .scan_file_limits
                                                .entry(r.entry_name.clone())
                                                .or_insert(60) += 200;
                                        }
                                    });
                                }
                            });
                    }
                }
            } else {
                if filtered_indices.is_empty() {
                    render_empty_state(ui, pal, s.cleaner_empty_filter);
                    return;
                }
                let scan_sizes: HashMap<&str, u64> = self
                    .scan_results
                    .iter()
                    .map(|r| (r.entry_name.as_str(), r.total_bytes))
                    .collect();

                for idx in filtered_indices {
                    let entry = &self.entries[idx];
                    let selected = self.selected_entries.contains(&entry.name);
                    let cat = resolve_category(entry);
                    let (tag_code, tag_col) = if cat.key == "国产常用软件" {
                        ("CN", pal.green)
                    } else if cat.key == "Windows" {
                        ("WIN", pal.accent)
                    } else {
                        ("APP", pal.purple)
                    };
                    let right_metric = if let Some(&bytes) = scan_sizes.get(entry.name.as_str()) {
                        format_bytes(bytes)
                    } else if entry.warning.is_some() {
                        s.tag_warn.into()
                    } else if selected {
                        s.tag_selected.into()
                    } else {
                        "—".into()
                    };
                    let right_col = if scan_sizes.contains_key(entry.name.as_str()) || selected {
                        pal.green
                    } else if entry.warning.is_some() {
                        pal.orange
                    } else {
                        pal.text_muted
                    };

                    let mut resp = render_flat_row(
                        ui,
                        pal,
                        selected,
                        true,
                        tag_code,
                        tag_col,
                        &entry.name,
                        &localize_category(&cat.key, lang),
                        &right_metric,
                        right_col,
                    );
                    if let Some(warning) = entry.warning.as_deref() {
                        let warning_text =
                            if lang == Lang::ZhCn && warning.chars().all(|c| c.is_ascii()) {
                                s.generic_rule_warning
                            } else {
                                warning
                            };
                        resp = resp.on_hover_text(warning_text);
                    }
                    if resp.clicked() {
                        if selected {
                            self.selected_entries.remove(&entry.name);
                        } else {
                            self.selected_entries.insert(entry.name.clone());
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button(s.view_source).clicked() {
                            self.source_modal = Some((entry.name.clone(), entry.raw_text.clone()));
                            ui.close_menu();
                        }
                    });
                }
            }
        });
        });
    }
}
