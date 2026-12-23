// Custom rules tab view.

use super::*;

impl WCleanerApp {
    pub(crate) fn render_custom_view(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        egui::ScrollArea::vertical().show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_canvas)
                .inner_margin(Margin::same(16.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        if action_pill_button(
                            ui,
                            pal,
                            Some((VecIcon::Back, pal.text_secondary)),
                            s.btn_back,
                            false,
                            false,
                            true,
                        )
                        .clicked()
                        {
                            self.tab = self.last_main_tab;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primary_cta_button(
                                ui,
                                pal,
                                Some(VecIcon::Check),
                                s.custom_save,
                                !self.custom_name.trim().is_empty(),
                            )
                            .clicked()
                            {
                                let dir = custom_rules_dir();
                                if ensure_dir(&dir).is_ok() {
                                    let safe = self
                                        .custom_name
                                        .trim()
                                        .replace(['\\', '/', ':', '*', '?', '"', '<', '>', '|'], "_");
                                    let file = dir.join(format!("{}.ini", safe));
                                    if std::fs::write(&file, &self.custom_content).is_ok() {
                                        self.custom_files = list_custom_files();
                                        self.start_load_entries();
                                        self.toast = Some((s.custom_saved.to_string(), ToastKind::Success));
                                    }
                                }
                            }
                            if action_pill_button(
                                ui,
                                pal,
                                Some((VecIcon::FileDoc, pal.accent)),
                                s.custom_load_template,
                                false,
                                false,
                                true,
                            )
                            .clicked()
                            {
                                if self.custom_name.trim().is_empty() {
                                    self.custom_name = "MyCustomRule".into();
                                }
                                self.custom_content = "[示例缓存清理]\nSection=国产常用软件\nDetectFile=%LocalAppData%\\MyApp\nDefault=True\nFileKey1=%LocalAppData%\\MyApp\\Cache|*.*|RECURSE\n".into();
                            }
                        });
                    });

                    ui.add_space(10.0);

                    section_card(pal).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(s.custom_name_label).strong());
                            ui.add(
                                egui::TextEdit::singleline(&mut self.custom_name)
                                    .desired_width(ui.available_width())
                                    .margin(Vec2::new(8.0, 5.0)),
                            );
                        });

                        if !self.custom_files.is_empty() {
                            ui.add_space(6.0);
                            let mut del = None;
                            ui.horizontal_wrapped(|ui| {
                                for (name, path) in &self.custom_files {
                                    if compact_pill_button(ui, pal, name, self.custom_name == *name).clicked() {
                                        self.custom_name = name.clone();
                                        self.custom_content =
                                            std::fs::read_to_string(path).unwrap_or_default();
                                    }
                                    if compact_pill_button(ui, pal, "×", false).clicked() {
                                        del = Some(path.clone());
                                    }
                                }
                            });
                            if let Some(p) = del {
                                let _ = std::fs::remove_file(p);
                                self.custom_files = list_custom_files();
                                self.start_load_entries();
                            }
                        }

                        ui.add_space(8.0);
                        ui.add(
                            egui::TextEdit::multiline(&mut self.custom_content)
                                .code_editor()
                                .desired_rows(18)
                                .desired_width(f32::INFINITY),
                        );
                    });
                });
        });
    }
}
