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
        theme::render_toolbar_card(ui, pal, |ui| {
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
                                if self.cleaner_filter == CleanerFilter::CustomSelect {
                                    ui.add_space(6.0);
                                    let all_sel = !self.direct_catalog.is_empty()
                                        && self.direct_catalog_selected.len()
                                            == self.direct_catalog.len();
                                    let sel_lbl = if all_sel {
                                        s.select_none
                                    } else {
                                        s.select_all
                                    };
                                    if compact_pill_button(ui, pal, sel_lbl, false).clicked() {
                                        if all_sel {
                                            self.direct_catalog_selected.clear();
                                        } else {
                                            self.direct_catalog_selected = self
                                                .direct_catalog
                                                .iter()
                                                .map(|i| i.id.clone())
                                                .collect();
                                        }
                                    }
                                }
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
                                    ui.set_min_width(ui.available_width());
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(ui.available_width(), 24.0),
                                        egui::Layout::left_to_right(egui::Align::Center),
                                        |ui| {
                                            ui.spacing_mut().item_spacing.x = 8.0;
                                            status_badge(ui, cat.badge_for(lang), pal.accent);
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
                                                        egui::RichText::new(format_bytes(
                                                            group_bytes,
                                                        ))
                                                        .size(12.5)
                                                        .strong()
                                                        .color(pal.green),
                                                    );
                                                },
                                            );
                                        },
                                    );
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
                                let right_rect = Rect::from_min_max(
                                    Pos2::new(rect.right() - right_w, rect.top()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                );

                                let badge_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 14.0, rect.top()),
                                    Pos2::new(rect.left() + 86.0, rect.bottom()),
                                );
                                let mut badge_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(badge_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                badge_ui.spacing_mut().item_spacing.x = 10.0;
                                draw_vector_checkbox(&mut badge_ui, pal, selected);
                                draw_square_tag(&mut badge_ui, item.category.badge_for(lang), tag_col);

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
                                let text_x = rect.left() + 92.0;
                                let text_max_right = (right_rect.left() - 12.0).max(text_x + 40.0);
                                paint_clipped_middle(
                                    ui.painter(),
                                    Pos2::new(text_x, rect.center().y - 9.0),
                                    text_max_right,
                                    item.display_name(lang),
                                    egui::FontId::proportional(13.2),
                                    pal.text_primary,
                                );
                                paint_clipped_middle(
                                    ui.painter(),
                                    Pos2::new(text_x, rect.center().y + 9.0),
                                    text_max_right,
                                    &sub_text,
                                    egui::FontId::proportional(11.3),
                                    pal.text_muted,
                                );
                                if resp.hovered() {
                                    resp.clone().on_hover_text(&sub_text);
                                }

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
                        // Idle mode: consolidated major categories (not 40+ apps that
                        // may not even be installed on this machine). Full per-item
                        // breakdown appears automatically after scanning.
                        let is_default = self.cleaner_filter == CleanerFilter::DefaultClean;
                        if is_default {
                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .inner_margin(Margin::symmetric(14.0, 10.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "One-click safe scan covering installed Windows, Browser, App/GPU, and AI/Dev caches. Only caches actually present on this PC appear after scanning."
                                        } else {
                                            "默认清理会按大类自动检测本机实际存在的系统、浏览器、应用与 AI 工具缓存；扫描完成后仅展示命中的具体明细。"
                                        })
                                        .size(12.2)
                                        .color(pal.text_secondary),
                                    );
                                });
                        }

                        // Build 5 clean consolidated category groups from `direct_catalog`.
                        let win_safe_ids: Vec<String> = self
                            .direct_catalog
                            .iter()
                            .filter(|i| i.category == CleanCategory::Windows && i.default_selected)
                            .map(|i| i.id.clone())
                            .collect();
                        let browser_ids: Vec<String> = self
                            .direct_catalog
                            .iter()
                            .filter(|i| i.category == CleanCategory::Browser && i.default_selected)
                            .map(|i| i.id.clone())
                            .collect();
                        let app_safe_ids: Vec<String> = self
                            .direct_catalog
                            .iter()
                            .filter(|i| i.category == CleanCategory::App && i.default_selected)
                            .map(|i| i.id.clone())
                            .collect();
                        let ai_safe_ids: Vec<String> = self
                            .direct_catalog
                            .iter()
                            .filter(|i| i.category == CleanCategory::AiDev && i.default_selected)
                            .map(|i| i.id.clone())
                            .collect();
                        let optional_ids: Vec<String> = self
                            .direct_catalog
                            .iter()
                            .filter(|i| !i.default_selected)
                            .map(|i| i.id.clone())
                            .collect();

                        type CategoryGroup<'a> = (&'a str, Color32, &'a str, &'a str, bool, Vec<String>);
                        let groups: Vec<CategoryGroup<'_>> = vec![
                            (
                                if en { "WIN" } else { "系统" },
                                pal.accent,
                                if en { "Windows System Caches" } else { "Windows 系统缓存" },
                                if en {
                                    "Temp files, Update downloads, component temp files, system logs, dumps, Explorer thumbnails, Office/OneDrive"
                                } else {
                                    "临时文件、更新下载、系统组件临时文件、系统日志、崩溃转储、缩略图与 Office/OneDrive 缓存"
                                },
                                true,
                                win_safe_ids,
                            ),
                            (
                                if en { "WEB" } else { "浏览" },
                                pal.teal,
                                if en { "Browser Caches" } else { "浏览器缓存" },
                                if en {
                                    "Auto-detects installed browsers & all profiles (keeps passwords, cookies, bookmarks & extensions)"
                                } else {
                                    "自动检测已安装浏览器及全部配置档案（保留密码、Cookie、书签与扩展）"
                                },
                                true,
                                browser_ids,
                            ),
                            (
                                if en { "APP" } else { "应用" },
                                pal.purple,
                                if en { "Application & GPU Caches" } else { "应用程序与 GPU 缓存" },
                                if en {
                                    "Auto-detects installed GPU shaders, office/chat apps, media, Electron/WebView2 & leftover updaters"
                                } else {
                                    "自动检测本机已安装的 GPU 着色器、办公通信、影音游戏、通用桌面缓存与历史更新包"
                                },
                                true,
                                app_safe_ids,
                            ),
                            (
                                "AI",
                                pal.orange,
                                if en { "AI Tools & Dev Caches" } else { "AI 工具与开发缓存" },
                                if en {
                                    "Auto-detects Chinese & global AI clients, coding agent process files, and package/runtime caches"
                                } else {
                                    "自动检测本机国产及主流 AI 客户端、编程代理过程文件与开发运行时缓存"
                                },
                                true,
                                ai_safe_ids,
                            ),
                            (
                                if en { "OPT" } else { "可选" },
                                pal.amber,
                                if en { "Optional Deep Caches" } else { "可选深度缓存" },
                                if en {
                                    "Font cache, ProgramData\\Package Cache, and optional items (unchecked by default)"
                                } else {
                                    "字体缓存、安装维修缓存（Package Cache）等可选项，默认不勾选"
                                },
                                false,
                                optional_ids,
                            ),
                        ];

                        for (badge, tag_col, name, desc, is_safe, ids) in groups {
                            if is_default && !is_safe {
                                continue;
                            }
                            if ids.is_empty() {
                                continue;
                            }
                            if !query.is_empty()
                                && !name.to_lowercase().contains(&query)
                                && !desc.to_lowercase().contains(&query)
                            {
                                continue;
                            }
                            let selected = ids
                                .iter()
                                .any(|id| self.direct_catalog_selected.contains(id));
                            let row_w = ui.available_width();
                            let row_h = 58.0;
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
                                    Pos2::new(rect.left() + 14.0, rect.bottom()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                ],
                                Stroke::new(1.0_f32, pal.border_light),
                            );
                            let right_w = 78.0;
                            let right_rect = Rect::from_min_max(
                                Pos2::new(rect.right() - right_w, rect.top()),
                                Pos2::new(rect.right() - 14.0, rect.bottom()),
                            );
                            let badge_w = if is_default { 56.0 } else { 88.0 };
                            let badge_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + 14.0, rect.top()),
                                Pos2::new(rect.left() + badge_w, rect.bottom()),
                            );
                            let mut badge_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(badge_rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            badge_ui.spacing_mut().item_spacing.x = 10.0;
                            if !is_default {
                                draw_vector_checkbox(&mut badge_ui, pal, selected);
                            }
                            draw_square_tag(&mut badge_ui, badge, tag_col);

                            let text_x = rect.left() + badge_w + 8.0;
                            let text_max_right = (right_rect.left() - 12.0).max(text_x + 40.0);
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y - 9.0),
                                text_max_right,
                                name,
                                egui::FontId::proportional(13.2),
                                pal.text_primary,
                            );
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y + 9.0),
                                text_max_right,
                                desc,
                                egui::FontId::proportional(11.3),
                                pal.text_muted,
                            );
                            let mut right_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(right_rect)
                                    .layout(egui::Layout::right_to_left(egui::Align::Center)),
                            );
                            status_badge(
                                &mut right_ui,
                                if is_safe {
                                    if en { "Safe" } else { "安全" }
                                } else if en {
                                    "Optional"
                                } else {
                                    "可选"
                                },
                                if is_safe { pal.green } else { pal.amber },
                            );
                            if !is_default && resp.clicked() {
                                if selected {
                                    for id in &ids {
                                        self.direct_catalog_selected.remove(id);
                                    }
                                } else {
                                    for id in &ids {
                                        self.direct_catalog_selected.insert(id.clone());
                                    }
                                }
                            }
                        }

                    }
                });
        });
    }
}
