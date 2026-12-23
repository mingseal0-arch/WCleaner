// AI-cache view (Cleaner > AI caches filter).

use super::*;

impl WCleanerApp {
    pub(crate) fn render_ai_cache_view(&mut self, ui: &mut egui::Ui, pal: Palette) {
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
                    if compact_pill_button(ui, pal, s.ai_add_project, false).clicked() {
                        self.pick_folder_sync(FolderPickTarget::AiProject);
                    }

                    if !self.ai_items.is_empty()
                        && compact_pill_button(ui, pal, s.ai_btn_rescan, false).clicked()
                        && !self.busy
                    {
                        self.start_scan_ai_cache();
                    }
                });

                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    let input_w = (ui.available_width() - 68.0).max(140.0);
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.ai_path_input)
                            .desired_width(input_w)
                            .hint_text(s.ai_path_hint),
                    );
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if compact_pill_button(ui, pal, s.btn_add, false).clicked() || enter {
                        let raw = self.ai_path_input.trim().trim_matches('"');
                        if !raw.is_empty() {
                            let p = PathBuf::from(raw);
                            if p.is_dir() {
                                if !self.ai_project_roots.contains(&p) {
                                    self.ai_project_roots.push(p);
                                    if !self.busy {
                                        self.start_scan_ai_cache();
                                    }
                                }
                                self.ai_path_input.clear();
                            } else {
                                self.toast =
                                    Some((fill(s.path_not_found, &[raw]), ToastKind::Warning));
                            }
                        }
                    }
                });

                if !self.ai_project_roots.is_empty() {
                    ui.add_space(5.0);
                    let mut remove_idx = None;
                    ui.horizontal_wrapped(|ui| {
                        for (i, r) in self.ai_project_roots.iter().enumerate() {
                            let lbl = format!("{}  ×", truncate_middle(&r.to_string_lossy(), 36));
                            if compact_pill_button(ui, pal, &lbl, true).clicked() {
                                remove_idx = Some(i);
                            }
                        }
                    });
                    if let Some(i) = remove_idx {
                        self.ai_project_roots.remove(i);
                    }
                }
                    });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
            let visible: Vec<&AiCacheItem> = self
                .ai_items
                .iter()
                .filter(|i| {
                    query.is_empty()
                        || i.display_name(lang).to_lowercase().contains(&query)
                        || i.display_desc(lang).to_lowercase().contains(&query)
                })
                .collect();

            if visible.is_empty() {
                render_empty_state(ui, pal, s.ai_empty_hint);
                return;
            }

            // Group items by display name so multiple subdirectories of the same tool
            // collapse into one expandable row with full-width path details.
            let mut grouped: Vec<(String, AiCacheKind, Vec<AiCacheItem>)> = Vec::new();
            for item in visible {
                let name = item.display_name(lang).to_string();
                if let Some(slot) = grouped
                    .iter_mut()
                    .find(|(n, k, _)| *n == name && *k == item.kind)
                {
                    slot.2.push(item.clone());
                } else {
                    grouped.push((name, item.kind, vec![item.clone()]));
                }
            }
            grouped.sort_by(|a, b| {
                let sa: u64 = a.2.iter().map(|i| i.size).sum();
                let sb: u64 = b.2.iter().map(|i| i.size).sum();
                sb.cmp(&sa)
            });

            for (group_name, kind, items) in grouped {
                let group_key = format!("{:?}:{}", kind, group_name);
                let expanded = self.expanded_ai_group.as_deref() == Some(group_key.as_str());
                let group_bytes: u64 = items.iter().map(|i| i.size).sum();
                let sel_count = items
                    .iter()
                    .filter(|i| self.ai_selected.contains(&i.id))
                    .count();
                let (code, col) = match kind {
                    AiCacheKind::AiTools => ("AI", pal.purple),
                    AiCacheKind::AiModelsAndGpu => ("GPU", pal.accent),
                    AiCacheKind::PackageManagers => ("PKG", pal.green),
                    AiCacheKind::BuildArtifacts => ("BLD", pal.orange),
                    AiCacheKind::AiTempFiles => ("TMP", pal.red),
                };
                let count_tag = fill(s.count_items, &[&items.len().to_string()]);
                let resp = render_flat_row(
                    ui,
                    pal,
                    expanded,
                    false,
                    code,
                    col,
                    &group_name,
                    &count_tag,
                    &format_bytes(group_bytes),
                    if sel_count > 0 {
                        pal.green
                    } else {
                        pal.text_secondary
                    },
                );
                if resp.clicked() {
                    self.expanded_ai_group = if expanded { None } else { Some(group_key) };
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
                            for item in &items {
                                let mut checked = self.ai_selected.contains(&item.id);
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
                                let short = truncate_middle(&path_str, 46);
                                if vector_checkbox_row(&mut left_ui, pal, &mut checked, &short) {
                                    if checked {
                                        self.ai_selected.insert(item.id.clone());
                                    } else {
                                        self.ai_selected.remove(&item.id);
                                    }
                                }

                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
                                    .on_hover_text(item.display_desc(lang))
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
