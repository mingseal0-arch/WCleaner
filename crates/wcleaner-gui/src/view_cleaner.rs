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
                        ui.horizontal_wrapped(|ui| {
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
                                segmented_pills(ui, pal, &mut self.cleaner_filter, &opts);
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
                                let subtitle = format!(
                                    "{} · {} {}",
                                    item.display_desc(lang),
                                    item.file_count,
                                    if en { "files" } else { "个文件" }
                                );
                                let resp = render_flat_row(
                                    ui,
                                    pal,
                                    selected,
                                    true,
                                    item.category.badge(),
                                    tag_col,
                                    item.display_name(lang),
                                    &subtitle,
                                    &format_bytes(item.size),
                                    pal.green,
                                );
                                if resp.clicked() {
                                    if selected {
                                        self.direct_selected_results.remove(&item.id);
                                    } else {
                                        self.direct_selected_results.insert(item.id.clone());
                                    }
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
                                let resp = render_flat_row(
                                    ui,
                                    pal,
                                    selected,
                                    !is_default,
                                    item.category.badge(),
                                    tag_col,
                                    item.display_name(lang),
                                    item.display_desc(lang),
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
