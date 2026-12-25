// Registry cleaner tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_registry_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);

        let q = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<RegIssue> = self
            .reg_issues
            .iter()
            .filter(|item| {
                let f_ok = match self.reg_filter {
                    RegFilter::All => true,
                    RegFilter::Orphaned => matches!(
                        item.kind,
                        RegIssueKind::InvalidMuiCache
                            | RegIssueKind::InvalidCompat
                            | RegIssueKind::InvalidAppPaths
                            | RegIssueKind::InvalidSharedDll
                            | RegIssueKind::InvalidFirewallRule
                            | RegIssueKind::InvalidFileAssoc
                            | RegIssueKind::InvalidContextMenu
                    ),
                    RegFilter::StartupUninstall => matches!(
                        item.kind,
                        RegIssueKind::InvalidStartup | RegIssueKind::InvalidUninstall
                    ),
                    RegFilter::History => matches!(item.kind, RegIssueKind::HistoryMru),
                };
                let q_ok = q.is_empty()
                    || item.display_name.to_ascii_lowercase().contains(&q)
                    || item.full_reg_path().to_ascii_lowercase().contains(&q)
                    || item.target_path.to_ascii_lowercase().contains(&q)
                    || item.reason(lang).to_ascii_lowercase().contains(&q);
                f_ok && q_ok
            })
            .cloned()
            .collect();

        // Unified single Fluent 2 toolbar card (tabs left, count + Select All right)
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.allocate_ui_with_layout(
                            Vec2::new(ui.available_width(), 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                let opts: &[(RegFilter, &str)] = &[
                                    (RegFilter::All, s.reg_filter_all),
                                    (RegFilter::Orphaned, s.reg_filter_orphaned),
                                    (RegFilter::StartupUninstall, s.reg_filter_startup),
                                    (RegFilter::History, s.reg_filter_history),
                                ];
                                segmented_pills_inline(ui, pal, &mut self.reg_filter, opts);

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let all_selected = !filtered.is_empty()
                                            && filtered
                                                .iter()
                                                .all(|i| self.reg_selected.contains(&i.id));
                                        if compact_pill_button(
                                            ui,
                                            pal,
                                            if all_selected {
                                                s.select_none
                                            } else {
                                                s.select_all
                                            },
                                            false,
                                        )
                                        .clicked()
                                        {
                                            if all_selected {
                                                for i in &filtered {
                                                    self.reg_selected.remove(&i.id);
                                                }
                                            } else {
                                                for i in &filtered {
                                                    self.reg_selected.insert(i.id.clone());
                                                }
                                            }
                                        }
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ({})",
                                                s.reg_items_heading,
                                                filtered.len()
                                            ))
                                            .size(12.2)
                                            .color(pal.text_muted),
                                        );
                                    },
                                );
                            },
                        );
                    });
            });

        self.render_search_bar(ui, pal, s.reg_search_placeholder);

        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical()
            .id_salt("registry_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if filtered.is_empty() {
                    let msg = if self.busy {
                        s.reg_empty_scanning
                    } else if self.reg_scanned_once {
                        s.reg_empty_none
                    } else {
                        s.reg_empty_hint
                    };
                    render_empty_state(ui, pal, &msg);
                    return;
                }

                ui.add_space(4.0);
                for item in &filtered {
                    let is_sel = self.reg_selected.contains(&item.id);
                    let tag_col = match item.kind {
                        RegIssueKind::InvalidUninstall => pal.red,
                        RegIssueKind::InvalidStartup => pal.orange,
                        RegIssueKind::InvalidAppPaths => pal.purple,
                        RegIssueKind::InvalidMuiCache => pal.accent,
                        RegIssueKind::InvalidCompat => pal.teal,
                        RegIssueKind::InvalidSharedDll => pal.amber,
                        RegIssueKind::InvalidFirewallRule => pal.accent,
                        RegIssueKind::InvalidFileAssoc => pal.teal,
                        RegIssueKind::InvalidContextMenu => pal.purple,
                        RegIssueKind::HistoryMru => pal.text_muted,
                    };

                    egui::Frame::none()
                        .fill(if is_sel {
                            pal.accent_soft
                        } else {
                            pal.bg_surface
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if is_sel { pal.accent } else { pal.border },
                        ))
                        .rounding(Rounding::same(6.0))
                        .outer_margin(Margin::symmetric(12.0, 4.0))
                        .inner_margin(Margin::symmetric(12.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_min_width((ui.available_width() - 4.0).max(200.0));
                            let row_w = ui.available_width();
                            let (hdr_rect, _) =
                                ui.allocate_exact_size(Vec2::new(row_w, 24.0), Sense::hover());
                            let right_w = 152.0_f32.min(row_w * 0.42);
                            let left_rect = Rect::from_min_max(
                                hdr_rect.left_top(),
                                Pos2::new(
                                    (hdr_rect.right() - right_w - 6.0).max(hdr_rect.left() + 100.0),
                                    hdr_rect.bottom(),
                                ),
                            );
                            let right_rect = Rect::from_min_max(
                                Pos2::new(hdr_rect.right() - right_w, hdr_rect.top()),
                                hdr_rect.right_bottom(),
                            );

                            let mut left_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(left_rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            let cb_resp = left_ui
                                .scope(|ui| {
                                    draw_vector_checkbox(ui, pal, is_sel);
                                })
                                .response
                                .interact(Sense::click());
                            draw_square_tag(&mut left_ui, item.kind.badge(), tag_col);
                            let title_resp = left_ui.add(
                                egui::Label::new(
                                    egui::RichText::new(&item.display_name)
                                        .size(13.0)
                                        .strong()
                                        .color(pal.text_primary),
                                )
                                .truncate()
                                .sense(Sense::click()),
                            );
                            if cb_resp.clicked() || title_resp.clicked() {
                                if is_sel {
                                    self.reg_selected.remove(&item.id);
                                } else {
                                    self.reg_selected.insert(item.id.clone());
                                }
                            }

                            let mut right_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(right_rect)
                                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            );
                            draw_subtle_tag(&mut right_ui, pal, &item.hive);
                            draw_subtle_tag(&mut right_ui, pal, item.kind.label(lang));
                            ui.add_space(3.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(item.reason(lang))
                                        .size(11.5)
                                        .color(pal.text_secondary),
                                )
                                .wrap(),
                            );
                            let full_p = item.full_reg_path();
                            ui.label(
                                egui::RichText::new(truncate_middle(&full_p, 74))
                                    .size(10.8)
                                    .color(pal.text_muted),
                            )
                            .on_hover_text(format!("{}\n-> {}", full_p, item.target_path));
                        });
                }
                ui.add_space(10.0);
            });
        });
    }
}
