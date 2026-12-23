// Unified Cleaner tab view — direct multi-category engine (Windows / Browser / App / AI).
// Idle view has ONLY 2 modes: Default Clean and Select Clean.
// When scan completes, automatically switches to grouped Scan Results.

use super::*;
use wcleaner_core::direct_cleaner::CleanCategory;

impl WCleanerApp {
    pub(crate) fn render_cleaner_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        // Top control card: ONLY 2 options when idle; Back/Rescan when viewing results.
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal_centered(|ui| {
                            if self.direct_showing_results {
                                if action_pill_button(
                                    ui,
                                    pal,
                                    Some((VecIcon::Back, pal.text_primary)),
                                    if en { "Back to options" } else { "返回选择" },
                                    false,
                                    false,
                                    !self.busy,
                                )
                                .clicked()
                                {
                                    self.direct_showing_results = false;
                                }
                                if compact_pill_button(
                                    ui,
                                    pal,
                                    if en { "Rescan" } else { "重新扫描" },
                                    false,
                                )
                                .clicked()
                                    && !self.busy
                                {
                                    self.start_direct_scan();
                                }
                            } else {
                                let opts = [
                                    (CleanerFilter::DefaultClean, s.clean_filter_default),
                                    (
                                        CleanerFilter::CustomSelect,
                                        if en { "Select Clean" } else { "选择清理" },
                                    ),
                                ];
                                segmented_pills_inline(ui, pal, &mut self.cleaner_filter, &opts);
                            }

                            // Right side: Cleaning mode + Quarantine manager
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    if compact_pill_button(ui, pal, s.btn_quarantine, false)
                                        .clicked()
                                    {
                                        self.open_quarantine_manager();
                                    }
                                    let mut mode = self.settings.clean_mode;
                                    let del_lbl = if en { "Delete" } else { "直接删除" };
                                    let qua_lbl = if en {
                                        "Quarantine"
                                    } else {
                                        "隔离区（可恢复）"
                                    };
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        del_lbl,
                                        mode == CleanMode::Delete,
                                    )
                                    .clicked()
                                        && mode != CleanMode::Delete
                                    {
                                        mode = CleanMode::Delete;
                                        self.settings.clean_mode = mode;
                                        let _ = self.settings.save();
                                    }
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        qua_lbl,
                                        mode == CleanMode::Quarantine,
                                    )
                                    .clicked()
                                        && mode != CleanMode::Quarantine
                                    {
                                        mode = CleanMode::Quarantine;
                                        self.settings.clean_mode = mode;
                                        let _ = self.settings.save();
                                    }
                                    ui.label(
                                        egui::RichText::new(s.clean_mode_label)
                                            .size(11.8)
                                            .color(pal.text_muted),
                                    );
                                },
                            );
                        });
                    });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);
        let query = self.search_query.to_lowercase();

        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("direct_cleaner_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.direct_showing_results {
                        if self.direct_results.is_empty() {
                            render_empty_state(
                                ui,
                                pal,
                                if en {
                                    "Your PC is clean! No reclaimable cache files found."
                                } else {
                                    "非常干净，未发现可清理的垃圾或缓存文件。"
                                },
                            );
                            return;
                        }

                        for cat in CleanCategory::ALL {
                            let group: Vec<&wcleaner_core::direct_cleaner::DirectCleanItem> = self
                                .direct_results
                                .iter()
                                .filter(|i| {
                                    i.category == cat
                                        && (query.is_empty()
                                            || i.display_name(lang).to_lowercase().contains(&query)
                                            || i.display_desc(lang).to_lowercase().contains(&query))
                                })
                                .collect();
                            if group.is_empty() {
                                continue;
                            }
                            let group_bytes: u64 = group.iter().map(|i| i.size).sum();
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .inner_margin(Margin::symmetric(14.0, 6.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        status_badge(ui, cat.badge(), pal.accent);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ({})",
                                                cat.label(lang),
                                                group.len()
                                            ))
                                            .size(12.5)
                                            .strong()
                                            .color(pal.text_primary),
                                        );
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new(format_bytes(group_bytes))
                                                        .size(12.5)
                                                        .strong()
                                                        .color(pal.green),
                                                );
                                            },
                                        );
                                    });
                                });

                            for item in group {
                                let selected = self.direct_selected_results.contains(&item.id);
                                let tag_col = match item.category {
                                    CleanCategory::Windows => pal.accent,
                                    CleanCategory::Browser => pal.teal,
                                    CleanCategory::App => pal.purple,
                                    CleanCategory::AiDev => pal.orange,
                                };
                                let row_w = ui.available_width();
                                let row_h = 54.0;
                                let (rect, resp) = ui
                                    .allocate_exact_size(Vec2::new(row_w, row_h), Sense::click());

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

                                let right_w = 158.0;
                                let left_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 14.0, rect.top() + 4.0),
                                    Pos2::new(
                                        (rect.right() - right_w - 10.0).max(rect.left() + 140.0),
                                        rect.bottom() - 4.0,
                                    ),
                                );
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(rect.right() - right_w, rect.top()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                );

                                let mut left_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(left_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                left_ui.spacing_mut().item_spacing.x = 10.0;
                                draw_vector_checkbox(&mut left_ui, pal, selected);
                                draw_square_tag(&mut left_ui, item.category.badge(), tag_col);

                                let full_desc = item.display_desc(lang);
                                let sub_text = if item.file_count > 0 {
                                    format!(
                                        "{full_desc} · {} {}",
                                        item.file_count,
                                        if en { "files" } else { "个文件" }
                                    )
                                } else {
                                    full_desc.to_string()
                                };
                                left_ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(item.display_name(lang))
                                                .size(13.2)
                                                .strong()
                                                .color(pal.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&sub_text)
                                                .size(11.4)
                                                .color(pal.text_muted),
                                        )
                                        .truncate(),
                                    )
                                    .on_hover_text(&sub_text);
                                });

                                let expanded =
                                    self.direct_expanded_id.as_deref() == Some(item.id.as_str());
                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                right_ui.spacing_mut().item_spacing.x = 6.0;
                                let view_lbl = if expanded {
                                    if en { "Hide" } else { "收起" }
                                } else if en {
                                    "View"
                                } else {
                                    "查看"
                                };
                                let view_clicked =
                                    compact_pill_button(&mut right_ui, pal, view_lbl, expanded)
                                        .clicked();
                                right_ui.label(
                                    egui::RichText::new(format_bytes(item.size))
                                        .size(13.0)
                                        .strong()
                                        .color(pal.green),
                                );

                                if view_clicked {
                                    self.direct_expanded_id = if expanded {
                                        None
                                    } else {
                                        Some(item.id.clone())
                                    };
                                } else if resp.clicked() {
                                    if selected {
                                        self.direct_selected_results.remove(&item.id);
                                    } else {
                                        self.direct_selected_results.insert(item.id.clone());
                                    }
                                }

                                if self.direct_expanded_id.as_deref() == Some(item.id.as_str()) {
                                    egui::Frame::none()
                                        .fill(pal.bg_surface)
                                        .stroke(Stroke::new(1.0_f32, pal.border_light))
                                        .rounding(Rounding::same(6.0))
                                        .outer_margin(Margin::symmetric(14.0, 4.0))
                                        .inner_margin(Margin::symmetric(12.0, 8.0))
                                        .show(ui, |ui| {
                                            ui.set_min_width(ui.available_width());
                                            ui.spacing_mut().item_spacing.y = 4.0;
                                            for p in &item.paths {
                                                let p_str = p.to_string_lossy().to_string();
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(truncate_middle(
                                                                &p_str, 76,
                                                            ))
                                                            .size(11.6)
                                                            .color(pal.text_secondary),
                                                        )
                                                        .truncate(),
                                                    )
                                                    .on_hover_text(&p_str);
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if compact_pill_button(
                                                                ui,
                                                                pal,
                                                                if en { "Open" } else { "打开" },
                                                                false,
                                                            )
                                                            .clicked()
                                                            {
                                                                if p.is_dir() {
                                                                    open_folder_in_explorer(p);
                                                                } else {
                                                                    open_file_in_explorer(&p_str);
                                                                }
                                                            }
                                                        },
                                                    );
                                                });
                                            }
                                        });
                                }
                            }
                        }
                    } else {
                        // Idle mode: show Default Clean summary or Select Clean checkboxes
                        let is_default = self.cleaner_filter == CleanerFilter::DefaultClean;
                        if is_default {
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .inner_margin(Margin::symmetric(14.0, 10.0))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "One-click safe scan covering Windows, all browser profiles, desktop/GPU apps, and AI/dev caches. Results appear automatically after scanning."
                                        } else {
                                            "默认清理会安全扫描 Windows 系统缓存、全部浏览器配置、桌面与 GPU 缓存，以及 AI 与开发缓存。扫描完成后自动展示扫描结果。"
                                        })
                                        .size(12.2)
                                        .color(pal.text_secondary),
                                    );
                                });
                        }

                        for cat in [
                            CleanCategory::Windows,
                            CleanCategory::Browser,
                            CleanCategory::App,
                        ] {
                            let group: Vec<&wcleaner_core::direct_cleaner::DirectCleanItem> = self
                                .direct_catalog
                                .iter()
                                .filter(|i| {
                                    i.category == cat
                                        && (!is_default || i.default_selected)
                                        && (query.is_empty()
                                            || i.display_name(lang).to_lowercase().contains(&query)
                                            || i.display_desc(lang).to_lowercase().contains(&query))
                                })
                                .collect();
                            if group.is_empty() {
                                continue;
                            }
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .inner_margin(Margin::symmetric(14.0, 6.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        status_badge(ui, cat.badge(), pal.accent);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} ({})",
                                                cat.label(lang),
                                                group.len()
                                            ))
                                            .size(12.5)
                                            .strong()
                                            .color(pal.text_primary),
                                        );
                                    });
                                });

                            for item in group {
                                let selected = self.direct_catalog_selected.contains(&item.id);
                                let tag_col = match item.category {
                                    CleanCategory::Windows => pal.accent,
                                    CleanCategory::Browser => pal.teal,
                                    CleanCategory::App => pal.purple,
                                    CleanCategory::AiDev => pal.orange,
                                };
                                let row_w = ui.available_width();
                                let row_h = 52.0;
                                let sense = if is_default {
                                    Sense::hover()
                                } else {
                                    Sense::click()
                                };
                                let (rect, resp) =
                                    ui.allocate_exact_size(Vec2::new(row_w, row_h), sense);
                                let bg = if !is_default && selected {
                                    pal.bg_row_selected
                                } else if resp.hovered() && !is_default {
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
                                let right_w = 72.0;
                                let left_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 14.0, rect.top() + 4.0),
                                    Pos2::new(
                                        (rect.right() - right_w - 8.0).max(rect.left() + 140.0),
                                        rect.bottom() - 4.0,
                                    ),
                                );
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(rect.right() - right_w, rect.top()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                );
                                let mut left_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(left_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                left_ui.spacing_mut().item_spacing.x = 10.0;
                                if !is_default {
                                    draw_vector_checkbox(&mut left_ui, pal, selected);
                                }
                                draw_square_tag(&mut left_ui, item.category.badge(), tag_col);
                                left_ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 1.5;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(item.display_name(lang))
                                                .size(13.0)
                                                .strong()
                                                .color(pal.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(item.display_desc(lang))
                                                .size(11.3)
                                                .color(pal.text_muted),
                                        )
                                        .truncate(),
                                    );
                                });
                                let mut right_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(right_rect)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                status_badge(
                                    &mut right_ui,
                                    if item.default_selected {
                                        if en { "Safe" } else { "安全" }
                                    } else if en {
                                        "Optional"
                                    } else {
                                        "可选"
                                    },
                                    if item.default_selected {
                                        pal.green
                                    } else {
                                        pal.amber
                                    },
                                );
                                if !is_default && resp.clicked() {
                                    if selected {
                                        self.direct_catalog_selected.remove(&item.id);
                                    } else {
                                        self.direct_catalog_selected.insert(item.id.clone());
                                    }
                                }
                            }
                        }

                        // Mention merged AI & Dev cache scan at bottom
                        egui::Frame::none()
                            .fill(pal.bg_surface)
                            .inner_margin(Margin::symmetric(14.0, 8.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    status_badge(ui, "AI", pal.orange);
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "AI & Dev caches (Ollama / HuggingFace / pip / npm / cargo / Cursor) are scanned automatically."
                                        } else {
                                            "AI 与开发缓存（Ollama / HuggingFace / pip / npm / cargo / Cursor 等）将在扫描时自动合并检查。"
                                        })
                                        .size(12.0)
                                        .color(pal.text_secondary),
                                    );
                                });
                            });
                    }
                });
        });
    }
}
