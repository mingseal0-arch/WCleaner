// Tweaks tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_tweaks_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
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
                                (TweakFilter::All, s.tweaks_filter_all),
                                (TweakFilter::Open, s.tweaks_open),
                                (TweakFilter::Applied, s.tweaks_applied),
                            ];
                            segmented_pills(ui, pal, &mut self.tweak_filter, &opts);

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if compact_pill_button(ui, pal, s.tweaks_btn_explorer, false)
                                        .clicked()
                                    {
                                        let _ = TweakDatabase::restart_explorer();
                                    }
                                    if compact_pill_button(ui, pal, s.tweaks_btn_reset, false)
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
                                },
                            );
                        });
                    });
            });

        self.render_search_bar(ui, pal, s.search_placeholder);

        let query = self.search_query.to_lowercase();
        let mut shown = 0usize;
        render_list_panel(ui, pal, |ui| {
        egui::ScrollArea::vertical().show(ui, |ui| {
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
                let resp = render_flat_row(
                    ui,
                    pal,
                    selected,
                    true,
                    code,
                    col,
                    name,
                    localize_tweak_category(&rule.category, lang),
                    right_txt,
                    right_col,
                );
                if resp.on_hover_text(detail).clicked() {
                    if selected {
                        self.tweak_selected.remove(&rule.id);
                    } else {
                        // Group mutual exclusion: only one rule per group stays selected.
                        if let Some(g) = rule.group.as_deref() {
                            let same_group: Vec<String> = self
                                .tweak_db
                                .rules
                                .iter()
                                .filter(|r| r.group.as_deref() == Some(g) && r.id != rule.id)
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
}
