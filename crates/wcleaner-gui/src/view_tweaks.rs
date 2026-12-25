// Tweaks tab view — Fluent 2 sub-tabs: System Tweaks, Startup Manager, Context Menu Manager.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_tweaks_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        // Top Fluent 2 Sub-Tab Bar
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
                        ui.horizontal(|ui| {
                            let sub_opts = [
                                (
                                    TweakSubTab::Rules,
                                    if en { "System Tweaks" } else { "系统调整" },
                                ),
                                (
                                    TweakSubTab::Startup,
                                    if en { "Startup Items" } else { "开机启动项" },
                                ),
                                (
                                    TweakSubTab::ContextMenu,
                                    if en { "Context Menu" } else { "右键菜单" },
                                ),
                            ];
                            if segmented_pills_inline(ui, pal, &mut self.tweak_sub_tab, &sub_opts) {
                                if self.tweak_sub_tab == TweakSubTab::Startup && !self.startup_loaded
                                {
                                    self.startup_entries =
                                        wcleaner_core::tweaks::list_startup_entries();
                                    self.startup_loaded = true;
                                }
                                if self.tweak_sub_tab == TweakSubTab::ContextMenu
                                    && !self.context_menu_loaded
                                {
                                    self.context_menu_entries =
                                        wcleaner_core::tweaks::list_context_menu_entries();
                                    self.context_menu_loaded = true;
                                }
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    match self.tweak_sub_tab {
                                        TweakSubTab::Rules => {
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                s.tweaks_btn_explorer,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                let _ = TweakDatabase::restart_explorer();
                                            }
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                s.tweaks_btn_reset,
                                                false,
                                            )
                                            .clicked()
                                                && !self.busy
                                            {
                                                self.start_tweak_action(false);
                                            }
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                s.tweaks_btn_apply,
                                                !self.tweak_selected.is_empty(),
                                            )
                                            .clicked()
                                                && !self.busy
                                            {
                                                self.start_tweak_action(true);
                                            }
                                        }
                                        TweakSubTab::Startup => {
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                if en { "Refresh" } else { "刷新" },
                                                false,
                                            )
                                            .clicked()
                                            {
                                                self.startup_entries =
                                                    wcleaner_core::tweaks::list_startup_entries();
                                                self.startup_loaded = true;
                                            }
                                        }
                                        TweakSubTab::ContextMenu => {
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                s.tweaks_btn_explorer,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                let _ = TweakDatabase::restart_explorer();
                                            }
                                            if compact_pill_button(
                                                ui,
                                                pal,
                                                if en { "Refresh" } else { "刷新" },
                                                false,
                                            )
                                            .clicked()
                                            {
                                                self.context_menu_entries =
                                                    wcleaner_core::tweaks::list_context_menu_entries();
                                                self.context_menu_loaded = true;
                                            }
                                        }
                                    }
                                },
                            );
                        });
                    });
            });

        match self.tweak_sub_tab {
            TweakSubTab::Rules => self.render_tweak_rules_subtab(ui, pal),
            TweakSubTab::Startup => self.render_startup_subtab(ui, pal),
            TweakSubTab::ContextMenu => self.render_context_menu_subtab(ui, pal),
        }
    }

    fn render_tweak_rules_subtab(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);
        if !self.tweak_quick_status_loaded {
            self.active_power_high_perf = TweakDatabase::get_active_power_plan();
            self.ssd_trim_enabled = TweakDatabase::query_ssd_trim_state();
            self.tweak_quick_status_loaded = true;
        }

        // Quick safe system optimization actions + filter row
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 2.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(pal.bg_card)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let opts = [
                                (TweakFilter::All, s.tweaks_filter_all),
                                (TweakFilter::Open, s.tweaks_open),
                                (TweakFilter::Applied, s.tweaks_applied),
                            ];
                            for (val, lbl) in opts {
                                let active = self.tweak_filter == val;
                                if compact_pill_button(ui, pal, lbl, active).clicked() {
                                    self.tweak_filter = val;
                                }
                            }
                            ui.add_space(10.0);
                            if compact_pill_button(
                                ui,
                                pal,
                                if en { "Flush DNS" } else { "刷新 DNS 缓存" },
                                false,
                            )
                            .clicked()
                            {
                                let msg = TweakDatabase::flush_dns_cache()
                                    .unwrap_or_else(|e| format!("操作失败：{e}"));
                                self.toast = Some((msg, ToastKind::Success));
                            }
                            let trim_lbl = match (en, self.ssd_trim_enabled) {
                                (true, Some(true)) => "SSD TRIM: On",
                                (true, Some(false)) => "SSD TRIM: Off",
                                (true, None) => "Check SSD TRIM",
                                (false, Some(true)) => "SSD TRIM: 已开启",
                                (false, Some(false)) => "SSD TRIM: 已关闭",
                                (false, None) => "检查 SSD TRIM",
                            };
                            if compact_pill_button(
                                ui,
                                pal,
                                trim_lbl,
                                self.ssd_trim_enabled == Some(true),
                            )
                            .clicked()
                            {
                                if let Some(cur) = self.ssd_trim_enabled {
                                    let target = !cur;
                                    match TweakDatabase::set_ssd_trim(target) {
                                        Ok(msg) => {
                                            self.ssd_trim_enabled = Some(target);
                                            self.toast = Some((msg, ToastKind::Success));
                                        }
                                        Err(e) => {
                                            self.toast = Some((format!("{e}"), ToastKind::Warning));
                                        }
                                    }
                                } else {
                                    self.ssd_trim_enabled = TweakDatabase::query_ssd_trim_state();
                                    let msg = TweakDatabase::query_ssd_trim()
                                        .unwrap_or_else(|e| format!("查询失败：{e}"));
                                    self.toast = Some((msg, ToastKind::Info));
                                }
                            }
                            let is_balanced = self.active_power_high_perf == Some(false);
                            let is_high_perf = self.active_power_high_perf == Some(true);
                            if compact_pill_button(
                                ui,
                                pal,
                                if en { "Balanced" } else { "平衡电源" },
                                is_balanced,
                            )
                            .clicked()
                            {
                                match TweakDatabase::set_power_plan(false) {
                                    Ok(msg) => {
                                        self.active_power_high_perf = Some(false);
                                        self.toast = Some((msg, ToastKind::Success));
                                    }
                                    Err(e) => {
                                        self.toast = Some((
                                            format!("切换失败：{e}"),
                                            ToastKind::Warning,
                                        ));
                                    }
                                }
                            }
                            if compact_pill_button(
                                ui,
                                pal,
                                if en { "High Perf" } else { "高性能电源" },
                                is_high_perf,
                            )
                            .clicked()
                            {
                                match TweakDatabase::set_power_plan(true) {
                                    Ok(msg) => {
                                        self.active_power_high_perf = Some(true);
                                        self.toast = Some((msg, ToastKind::Success));
                                    }
                                    Err(e) => {
                                        self.toast = Some((
                                            format!("切换失败：{e}"),
                                            ToastKind::Warning,
                                        ));
                                    }
                                }
                            }
                        });
                    });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        let mut shown = 0usize;
        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("tweaks_rules_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for rule in &self.tweak_db.rules {
                        if !rule.applies_to_current_os() {
                            continue;
                        }
                        let state = self
                            .tweak_states
                            .get(&rule.id)
                            .copied()
                            .unwrap_or(TweakState::Open);
                        let ok_filter = match self.tweak_filter {
                            TweakFilter::All => true,
                            TweakFilter::Open => state == TweakState::Open,
                            TweakFilter::Applied => state == TweakState::Applied,
                        };
                        if !ok_filter {
                            continue;
                        }
                        let name = self.tweak_db.display_name(rule, lang);
                        let detail = self.tweak_db.display_detail(rule, lang);
                        if !query.is_empty()
                            && !name.to_lowercase().contains(&query)
                            && !detail.to_lowercase().contains(&query)
                        {
                            continue;
                        }

                        let selected = self.tweak_selected.contains(&rule.id);
                        let (code, col) = match rule.category.as_str() {
                            "Ads" => ("AD", pal.orange),
                            "AI" => ("AI", pal.purple),
                            "Privacy" => ("PRV", pal.green),
                            "Gaming" => ("GAM", pal.red),
                            _ => ("SYS", pal.accent),
                        };
                        let (right_txt, right_col) = match state {
                            TweakState::Applied => (s.tweaks_applied, pal.green),
                            TweakState::Open => (s.tweaks_open, pal.text_muted),
                        };
                        shown += 1;
                        let mut meta_parts: Vec<&str> =
                            vec![localize_tweak_category(&rule.category, lang)];
                        if rule.needs_admin {
                            meta_parts.push(if en { "Admin" } else { "需管理员" });
                        }
                        if let Some(restart) = &rule.restart {
                            match restart.to_ascii_lowercase().as_str() {
                                "explorer" => meta_parts.push(if en {
                                    "Restart Explorer"
                                } else {
                                    "重启资源管理器生效"
                                }),
                                "system" => meta_parts.push(if en {
                                    "Reboot Required"
                                } else {
                                    "需重启系统生效"
                                }),
                                _ => {}
                            }
                        }
                        let subtitle = meta_parts.join(" · ");
                        let resp = render_flat_row(
                            ui, pal, selected, true, code, col, name, &subtitle, right_txt,
                            right_col,
                        );
                        if resp.on_hover_text(detail).clicked() {
                            if selected {
                                self.tweak_selected.remove(&rule.id);
                            } else {
                                if let Some(g) = &rule.group {
                                    let same_group: Vec<String> = self
                                        .tweak_db
                                        .rules
                                        .iter()
                                        .filter(|r| {
                                            r.group.as_deref() == Some(g) && r.id != rule.id
                                        })
                                        .map(|r| r.id.clone())
                                        .collect();
                                    for id in same_group {
                                        self.tweak_selected.remove(&id);
                                    }
                                }
                                self.tweak_selected.insert(rule.id.clone());
                            }
                        }
                    }
                    if shown == 0 {
                        render_empty_state(ui, pal, s.tweaks_empty_hint);
                    }
                });
        });
    }

    fn render_startup_subtab(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        self.render_search_bar(
            ui,
            pal,
            if en {
                "Search startup items…"
            } else {
                "搜索开机启动项或路径…"
            },
        );
        let query = self.search_query.to_lowercase();
        let mut toggle_idx: Option<usize> = None;

        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("startup_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let entries = &self.startup_entries;
                    let mut shown = 0usize;
                    for (idx, item) in entries.iter().enumerate() {
                        if !query.is_empty()
                            && !item.name.to_lowercase().contains(&query)
                            && !item.command.to_lowercase().contains(&query)
                        {
                            continue;
                        }
                        shown += 1;
                        let row_w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 52.0), Sense::hover());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, Rounding::ZERO, pal.bg_row_hover);
                        }
                        ui.painter().line_segment(
                            [
                                Pos2::new(rect.left() + 12.0, rect.bottom()),
                                Pos2::new(rect.right() - 12.0, rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, pal.border_light),
                        );
                        let badge_rect = Rect::from_min_max(
                            Pos2::new(rect.left() + 14.0, rect.top()),
                            Pos2::new(rect.left() + 48.0, rect.bottom()),
                        );
                        let mut badge_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(badge_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        draw_square_tag(
                            &mut badge_ui,
                            if item.scope == "HKLM" { "LM" } else { "CU" },
                            if item.enabled { pal.accent } else { pal.text_muted },
                        );
                        let text_x = rect.left() + 56.0;
                        let max_chars = ((rect.width() - 210.0) / 7.2).max(24.0) as usize;
                        if item.command.trim().is_empty() {
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&item.name, max_chars),
                                egui::FontId::proportional(13.0),
                                if item.enabled {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                },
                            );
                        } else {
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y - 8.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&item.name, max_chars),
                                egui::FontId::proportional(13.0),
                                if item.enabled {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                },
                            );
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y + 8.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&item.command, max_chars + 16),
                                egui::FontId::proportional(11.2),
                                pal.text_muted,
                            );
                        }
                        if resp.hovered() && !item.command.is_empty() {
                            resp.on_hover_text(&item.command);
                        }
                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 144.0, rect.top()),
                            Pos2::new(rect.right() - 14.0, rect.bottom()),
                        );
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        let btn_lbl = if item.enabled {
                            if en { "Disable" } else { "禁用" }
                        } else if en {
                            "Enable"
                        } else {
                            "启用"
                        };
                        if compact_pill_button(&mut right_ui, pal, btn_lbl, !item.enabled).clicked()
                        {
                            toggle_idx = Some(idx);
                        }
                        right_ui.add_space(10.0);
                        right_ui.label(
                            egui::RichText::new(if item.enabled {
                                if en { "Enabled" } else { "已启用" }
                            } else if en {
                                "Disabled"
                            } else {
                                "已禁用"
                            })
                            .size(12.0)
                            .color(if item.enabled { pal.green } else { pal.text_muted }),
                        );
                    }
                    if shown == 0 {
                        render_empty_state(
                            ui,
                            pal,
                            if en {
                                "No startup entries found."
                            } else {
                                "未检测到启动项。"
                            },
                        );
                    }
                });
        });

        if let Some(idx) = toggle_idx {
            let item = self.startup_entries[idx].clone();
            match wcleaner_core::tweaks::set_startup_enabled(&item, !item.enabled) {
                Ok(()) => {
                    self.startup_entries = wcleaner_core::tweaks::list_startup_entries();
                    self.toast = Some((
                        format!(
                            "已{}启动项：{}",
                            if !item.enabled { "启用" } else { "禁用" },
                            item.name
                        ),
                        ToastKind::Success,
                    ));
                }
                Err(e) => {
                    self.toast = Some((
                        format!("操作失败（HKLM 项需管理员权限）：{e}"),
                        ToastKind::Warning,
                    ));
                }
            }
        }
    }

    fn render_context_menu_subtab(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        self.render_search_bar(
            ui,
            pal,
            if en {
                "Search context menu items…"
            } else {
                "搜索右键菜单项或命令…"
            },
        );
        let query = self.search_query.to_lowercase();
        let mut toggle_idx: Option<usize> = None;

        render_list_panel(ui, pal, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("context_menu_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let entries = &self.context_menu_entries;
                    let mut shown = 0usize;
                    for (idx, item) in entries.iter().enumerate() {
                        if !query.is_empty()
                            && !item.name.to_lowercase().contains(&query)
                            && !item.command.to_lowercase().contains(&query)
                        {
                            continue;
                        }
                        shown += 1;
                        let row_w = ui.available_width();
                        let (rect, resp) =
                            ui.allocate_exact_size(Vec2::new(row_w, 52.0), Sense::hover());
                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, Rounding::ZERO, pal.bg_row_hover);
                        }
                        ui.painter().line_segment(
                            [
                                Pos2::new(rect.left() + 12.0, rect.bottom()),
                                Pos2::new(rect.right() - 12.0, rect.bottom()),
                            ],
                            Stroke::new(1.0_f32, pal.border_light),
                        );
                        let badge_rect = Rect::from_min_max(
                            Pos2::new(rect.left() + 14.0, rect.top()),
                            Pos2::new(rect.left() + 48.0, rect.bottom()),
                        );
                        let mut badge_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(badge_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        draw_square_tag(
                            &mut badge_ui,
                            if item.hive == "HKLM" { "LM" } else { "CU" },
                            if item.enabled { pal.purple } else { pal.text_muted },
                        );
                        let text_x = rect.left() + 56.0;
                        let title_text = format!("{}  ·  {}", item.name, item.location);
                        let max_chars = ((rect.width() - 210.0) / 7.2).max(24.0) as usize;
                        if item.command.trim().is_empty() {
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&title_text, max_chars),
                                egui::FontId::proportional(13.0),
                                if item.enabled {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                },
                            );
                        } else {
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y - 8.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&title_text, max_chars),
                                egui::FontId::proportional(13.0),
                                if item.enabled {
                                    pal.text_primary
                                } else {
                                    pal.text_muted
                                },
                            );
                            ui.painter().text(
                                Pos2::new(text_x, rect.center().y + 8.5),
                                egui::Align2::LEFT_CENTER,
                                truncate_middle(&item.command, max_chars + 16),
                                egui::FontId::proportional(11.2),
                                pal.text_muted,
                            );
                        }
                        if resp.hovered() && !item.command.is_empty() {
                            resp.on_hover_text(&item.command);
                        }
                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 144.0, rect.top()),
                            Pos2::new(rect.right() - 14.0, rect.bottom()),
                        );
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        let btn_lbl = if item.enabled {
                            if en { "Disable" } else { "禁用" }
                        } else if en {
                            "Enable"
                        } else {
                            "启用"
                        };
                        if compact_pill_button(&mut right_ui, pal, btn_lbl, !item.enabled).clicked()
                        {
                            toggle_idx = Some(idx);
                        }
                        right_ui.add_space(10.0);
                        right_ui.label(
                            egui::RichText::new(if item.enabled {
                                if en { "Enabled" } else { "已启用" }
                            } else if en {
                                "Disabled"
                            } else {
                                "已禁用"
                            })
                            .size(12.0)
                            .color(if item.enabled { pal.green } else { pal.text_muted }),
                        );
                    }
                    if shown == 0 {
                        render_empty_state(
                            ui,
                            pal,
                            if en {
                                "No context menu entries found."
                            } else {
                                "未检测到右键菜单项。"
                            },
                        );
                    }
                });
        });

        if let Some(idx) = toggle_idx {
            let item = self.context_menu_entries[idx].clone();
            match wcleaner_core::tweaks::set_context_menu_enabled(&item, !item.enabled) {
                Ok(()) => {
                    self.context_menu_entries = wcleaner_core::tweaks::list_context_menu_entries();
                    self.toast = Some((
                        format!(
                            "已{}右键菜单项：{}",
                            if !item.enabled { "启用" } else { "禁用" },
                            item.name
                        ),
                        ToastKind::Success,
                    ));
                }
                Err(e) => {
                    self.toast = Some((
                        format!("操作失败（LM 系统级项需管理员权限）：{e}"),
                        ToastKind::Warning,
                    ));
                }
            }
        }
    }
}
