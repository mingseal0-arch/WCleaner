// Tweaks tab view — Fluent 2 sub-tabs: System Tweaks, Startup Manager, Context Menu Manager.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_tweaks_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);

        // Top Fluent 2 Sub-Tab Bar (unified 28px centered row)
        theme::render_toolbar_card(ui, pal, |ui| {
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

        match self.tweak_sub_tab {
            TweakSubTab::Rules => self.render_tweak_rules_subtab(ui, pal),
            TweakSubTab::Startup => self.render_startup_subtab(ui, pal),
            TweakSubTab::ContextMenu => self.render_context_menu_subtab(ui, pal),
        }
        self.render_network_repair_modal(ui.ctx(), pal);
    }

    fn open_network_repair_modal(&mut self) {
        self.net_modal_open = true;
        self.net_repair_msg = None;
        self.start_network_diagnose();
    }

    fn start_network_diagnose(&mut self) {
        if self.net_busy {
            return;
        }
        self.net_busy = true;
        self.net_checks.clear();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.net_rx = Some(rx);
        std::thread::spawn(move || {
            let checks = wcleaner_core::tweaks::diagnose_network();
            let _ = tx.send(NetWorkerEvent::Diagnosed(checks));
            ctx.request_repaint();
        });
    }

    fn start_network_repair(&mut self) {
        if self.net_busy {
            return;
        }
        let opts = wcleaner_core::tweaks::NetworkRepairOptions {
            flush_dns: true,
            disable_proxy: self.net_disable_proxy,
            refresh_arp_and_dns: self.net_refresh_arp,
            reset_winsock: self.net_reset_winsock,
        };
        self.net_busy = true;
        self.net_repair_msg = None;
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.net_rx = Some(rx);
        std::thread::spawn(move || {
            let summary = wcleaner_core::tweaks::repair_network(&opts);
            let checks = wcleaner_core::tweaks::diagnose_network();
            let _ = tx.send(NetWorkerEvent::Repaired { summary, checks });
            ctx.request_repaint();
        });
    }

    fn render_network_repair_modal(&mut self, ctx: &egui::Context, pal: Palette) {
        use wcleaner_core::tweaks::NetworkCheckStatus;

        if !self.net_modal_open {
            return;
        }
        let en = matches!(self.settings.language, Lang::EnUs);
        let mut open = true;
        let mut close_clicked = false;
        let mut run_diagnose = false;
        let mut run_repair = false;
        let proxy_abnormal = self
            .net_checks
            .iter()
            .any(|c| c.id == "proxy" && c.status != NetworkCheckStatus::Ok);

        let net_title = if en {
            "Network Diagnostics & Repair"
        } else {
            "网络诊断与修复"
        };
        let keep = theme::show_content_dialog(ctx, pal, "net_repair_dialog", net_title, 540.0, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;

            if self.net_busy && self.net_checks.is_empty() {
                ui.label(
                    egui::RichText::new(if en {
                        "Checking network adapters, proxy, DNS and connectivity…"
                    } else {
                        "正在检查本地网卡、代理设置、DNS 解析与外网连通性…"
                    })
                    .size(12.6)
                    .color(pal.text_secondary),
                );
            } else {
                egui::Frame::none()
                    .fill(pal.bg_surface)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(Margin::symmetric(12.0, 8.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 6.0;
                        for item in &self.net_checks {
                            let (badge_lbl, badge_col) = match item.status {
                                NetworkCheckStatus::Ok => {
                                    (if en { "OK" } else { "正常" }, pal.green)
                                }
                                NetworkCheckStatus::Warning => {
                                    (if en { "Warn" } else { "警告" }, pal.orange)
                                }
                                NetworkCheckStatus::Failed => {
                                    (if en { "Fail" } else { "故障" }, pal.red)
                                }
                            };
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                status_badge(ui, badge_lbl, badge_col);
                                ui.label(
                                    egui::RichText::new(item.title)
                                        .size(12.6)
                                        .strong()
                                        .color(pal.text_primary),
                                );
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&item.detail)
                                            .size(11.8)
                                            .color(pal.text_secondary),
                                    )
                                    .wrap(),
                                );
                            });
                            if !item.suggestion.is_empty() {
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(format!("    {}", item.suggestion))
                                            .size(11.2)
                                            .color(pal.text_muted),
                                    )
                                    .wrap(),
                                );
                            }
                        }
                    });
            }

            // Repair options (using unified Fluent 2 vector checkboxes)
            egui::Frame::none()
                .fill(pal.bg_card)
                .stroke(Stroke::new(1.0_f32, pal.border_light))
                .rounding(Rounding::same(8.0))
                .inner_margin(Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 6.0;
                    ui.label(
                        egui::RichText::new(if en {
                            "Repair Options (safe & reversible; only low-risk items enabled by default)"
                        } else {
                            "修复选项（均安全可控，默认仅执行无风险项）"
                        })
                        .size(12.0)
                        .strong()
                        .color(pal.text_primary),
                    );
                    let mut always_dns = true;
                    ui.add_enabled_ui(false, |ui| {
                        vector_checkbox_row(
                            ui,
                            pal,
                            &mut always_dns,
                            if en {
                                "Flush DNS cache (recommended, no admin needed)"
                            } else {
                                "刷新 DNS 缓存（推荐，无需管理员权限）"
                            },
                        );
                    });
                    if proxy_abnormal {
                        vector_checkbox_row(
                            ui,
                            pal,
                            &mut self.net_disable_proxy,
                            if en {
                                "Disable unreachable system proxy (restore direct connection)"
                            } else {
                                "关闭异常系统代理（恢复直连）"
                            },
                        );
                    }
                    vector_checkbox_row(
                        ui,
                        pal,
                        &mut self.net_refresh_arp,
                        if en {
                            "Re-register DNS & clear ARP cache (admin required)"
                        } else {
                            "重新注册 DNS 与清理 ARP 缓存（需管理员权限）"
                        },
                    );
                    vector_checkbox_row(
                        ui,
                        pal,
                        &mut self.net_reset_winsock,
                        if en {
                            "Reset Winsock catalog (admin required, reboot needed)"
                        } else {
                            "重置 Winsock 网络协议栈（需管理员权限，重启后生效）"
                        },
                    );
                });

            if let Some((msg, kind)) = &self.net_repair_msg {
                let col = match kind {
                    ToastKind::Success => pal.green,
                    ToastKind::Warning => pal.orange,
                    ToastKind::Info => pal.accent,
                };
                ui.add(
                    egui::Label::new(egui::RichText::new(msg).size(12.0).color(col).strong())
                        .wrap(),
                );
            }

            theme::dialog_footer(ui, pal, |ui| {
                if primary_cta_button(
                    ui,
                    pal,
                    None,
                    if self.net_busy {
                        if en { "Working…" } else { "处理中…" }
                    } else if en {
                        "Repair Now"
                    } else {
                        "执行修复"
                    },
                    !self.net_busy,
                )
                .clicked()
                    && !self.net_busy
                {
                    run_repair = true;
                }
                if compact_pill_button(
                    ui,
                    pal,
                    if en { "Recheck" } else { "重新检测" },
                    false,
                )
                .clicked()
                    && !self.net_busy
                {
                    run_diagnose = true;
                }
                if compact_pill_button(ui, pal, if en { "Close" } else { "关闭" }, false).clicked()
                {
                    close_clicked = true;
                }
            });
        });

        if !keep {
            open = false;
        }

        if run_diagnose {
            self.start_network_diagnose();
        } else if run_repair {
            self.start_network_repair();
        }
        if !open || close_clicked {
            self.net_modal_open = false;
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
                            segmented_pills_inline(ui, pal, &mut self.tweak_filter, &opts);
                            ui.add_space(10.0);
                            if compact_pill_button(
                                ui,
                                pal,
                                if en { "Flush DNS" } else { "刷新 DNS 缓存" },
                                false,
                            )
                            .clicked()
                            {
                                match TweakDatabase::flush_dns_cache() {
                                    Ok(msg) => self.toast = Some((msg, ToastKind::Success)),
                                    Err(e) => {
                                        self.toast = Some((
                                            if en {
                                                format!("Operation failed: {e}")
                                            } else {
                                                format!("操作失败：{e}")
                                            },
                                            ToastKind::Warning,
                                        ));
                                    }
                                }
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
                                    let msg = TweakDatabase::query_ssd_trim().unwrap_or_else(|e| {
                                        if en {
                                            format!("Query failed: {e}")
                                        } else {
                                            format!("查询失败：{e}")
                                        }
                                    });
                                    self.toast = Some((msg, ToastKind::Info));
                                }
                            }
                            let power_lbl = match (en, self.active_power_high_perf) {
                                (true, Some(true)) => "Power: High Perf",
                                (true, Some(false)) => "Power: Balanced",
                                (true, None) => "Power: Custom",
                                (false, Some(true)) => "电源：高性能",
                                (false, Some(false)) => "电源：平衡",
                                (false, None) => "电源：自定义",
                            };
                            if compact_pill_button(
                                ui,
                                pal,
                                power_lbl,
                                self.active_power_high_perf == Some(true),
                            )
                            .on_hover_text(if en {
                                "Click to toggle between Balanced and High Performance power plans"
                            } else {
                                "点击在「平衡」与「高性能」电源计划之间切换"
                            })
                            .clicked()
                            {
                                let target_high = self.active_power_high_perf != Some(true);
                                match TweakDatabase::set_power_plan(target_high) {
                                    Ok(msg) => {
                                        self.active_power_high_perf = Some(target_high);
                                        self.toast = Some((msg, ToastKind::Success));
                                    }
                                    Err(e) => {
                                        self.toast = Some((
                                            if en {
                                                format!("Switch failed: {e}")
                                            } else {
                                                format!("切换失败：{e}")
                                            },
                                            ToastKind::Warning,
                                        ));
                                    }
                                }
                            }
                            if compact_pill_button(
                                ui,
                                pal,
                                if en { "Network Repair" } else { "网络诊断与修复" },
                                self.net_modal_open,
                            )
                            .clicked()
                            {
                                self.open_network_repair_modal();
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
                            "Ads" => (if en { "AD" } else { "广告" }, pal.orange),
                            "AI" => ("AI", pal.purple),
                            "Privacy" => (if en { "PRV" } else { "隐私" }, pal.green),
                            "Gaming" => (if en { "GAM" } else { "游戏" }, pal.red),
                            _ => (if en { "SYS" } else { "系统" }, pal.accent),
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
                        let (src_badge, src_col) = match (item.scope, item.is_wow64) {
                            ("HKLM", true) => (if en { "32" } else { "32位" }, pal.purple),
                            ("HKLM", false) => (if en { "LM" } else { "全局" }, pal.accent),
                            ("DIR", _) => (if en { "DIR" } else { "目录" }, pal.teal),
                            _ => (if en { "CU" } else { "用户" }, pal.accent),
                        };
                        draw_square_tag(
                            &mut badge_ui,
                            src_badge,
                            if item.enabled { src_col } else { pal.text_muted },
                        );
                        let text_x = rect.left() + 56.0;
                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 196.0, rect.top()),
                            Pos2::new(rect.right() - 14.0, rect.bottom()),
                        );
                        let text_max_right = (right_rect.left() - 12.0).max(text_x + 40.0);
                        let title_col = if item.enabled {
                            pal.text_primary
                        } else {
                            pal.text_muted
                        };
                        if item.command.trim().is_empty() {
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y),
                                text_max_right,
                                &item.name,
                                egui::FontId::proportional(13.0),
                                title_col,
                            );
                        } else {
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y - 8.5),
                                text_max_right,
                                &item.name,
                                egui::FontId::proportional(13.0),
                                title_col,
                            );
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y + 8.5),
                                text_max_right,
                                &item.command,
                                egui::FontId::proportional(11.2),
                                pal.text_muted,
                            );
                        }
                        if resp.hovered() && !item.command.is_empty() {
                            resp.on_hover_text(&item.command);
                        }
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        right_ui.spacing_mut().item_spacing.x = 6.0;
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
                        status_badge(
                            &mut right_ui,
                            if item.enabled {
                                if en { "Enabled" } else { "已启用" }
                            } else if en {
                                "Disabled"
                            } else {
                                "已禁用"
                            },
                            if item.enabled { pal.green } else { pal.text_muted },
                        );
                        if !item.target_exists {
                            status_badge(
                                &mut right_ui,
                                if en { "Missing" } else { "失效" },
                                pal.orange,
                            );
                        }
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
                        if en {
                            format!(
                                "{} startup item: {}",
                                if !item.enabled { "Enabled" } else { "Disabled" },
                                item.name
                            )
                        } else {
                            format!(
                                "已{}启动项：{}",
                                if !item.enabled { "启用" } else { "禁用" },
                                item.name
                            )
                        },
                        ToastKind::Success,
                    ));
                }
                Err(e) => {
                    self.toast = Some((
                        if en {
                            format!("Failed (HKLM requires Administrator): {e}")
                        } else {
                            format!("操作失败（HKLM 项需管理员权限）：{e}")
                        },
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
                            && !item.location.to_lowercase().contains(&query)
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
                            if item.hive == "HKLM" {
                                if en { "LM" } else { "全局" }
                            } else if en {
                                "CU"
                            } else {
                                "用户"
                            },
                            if item.enabled { pal.purple } else { pal.text_muted },
                        );
                        let text_x = rect.left() + 56.0;
                        let title_text = format!("{}  ·  {}", item.name, item.location);
                        let right_rect = Rect::from_min_max(
                            Pos2::new(rect.right() - 196.0, rect.top()),
                            Pos2::new(rect.right() - 14.0, rect.bottom()),
                        );
                        let text_max_right = (right_rect.left() - 12.0).max(text_x + 40.0);
                        let title_col = if item.enabled {
                            pal.text_primary
                        } else {
                            pal.text_muted
                        };
                        if item.command.trim().is_empty() {
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y),
                                text_max_right,
                                &title_text,
                                egui::FontId::proportional(13.0),
                                title_col,
                            );
                        } else {
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y - 8.5),
                                text_max_right,
                                &title_text,
                                egui::FontId::proportional(13.0),
                                title_col,
                            );
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y + 8.5),
                                text_max_right,
                                &item.command,
                                egui::FontId::proportional(11.2),
                                pal.text_muted,
                            );
                        }
                        if resp.hovered() && !item.command.is_empty() {
                            resp.on_hover_text(&item.command);
                        }
                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        right_ui.spacing_mut().item_spacing.x = 6.0;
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
                        status_badge(
                            &mut right_ui,
                            if item.enabled {
                                if en { "Enabled" } else { "已启用" }
                            } else if en {
                                "Disabled"
                            } else {
                                "已禁用"
                            },
                            if item.enabled { pal.green } else { pal.text_muted },
                        );
                        if !item.target_exists {
                            status_badge(
                                &mut right_ui,
                                if en { "Missing" } else { "失效" },
                                pal.orange,
                            );
                        }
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
                        if en {
                            format!(
                                "{} context menu item: {}",
                                if !item.enabled { "Enabled" } else { "Disabled" },
                                item.name
                            )
                        } else {
                            format!(
                                "已{}右键菜单项：{}",
                                if !item.enabled { "启用" } else { "禁用" },
                                item.name
                            )
                        },
                        ToastKind::Success,
                    ));
                }
                Err(e) => {
                    self.toast = Some((
                        if en {
                            format!("Failed (HKLM requires Administrator): {e}")
                        } else {
                            format!("操作失败（LM 系统级项需管理员权限）：{e}")
                        },
                        ToastKind::Warning,
                    ));
                }
            }
        }
    }
}
