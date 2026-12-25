// Dedicated folder migration view — modern Fluent card layout.
// Wires directly to wcleaner_core::migration::{precheck, execute, restore_record, list_records}.

use super::*;
use std::path::Path;
use wcleaner_core::migration::{PrecheckIssue, RecordStatus};

fn describe_issue(issue: &PrecheckIssue, en: bool) -> String {
    match issue {
        PrecheckIssue::SourceMissing => {
            if en { "Source directory does not exist" } else { "源目录不存在" }.into()
        }
        PrecheckIssue::SourceNotDirectory => {
            if en { "Source path is not a directory" } else { "源路径不是目录" }.into()
        }
        PrecheckIssue::SourceIsReparsePoint => {
            if en {
                "Source is already a migrated junction/reparse point"
            } else {
                "源目录已是迁移后的关联目录，无需重复迁移"
            }
            .into()
        }
        PrecheckIssue::TargetMissing => {
            if en { "Destination root directory does not exist" } else { "目标根目录不存在" }.into()
        }
        PrecheckIssue::TargetNotDirectory => {
            if en { "Destination path is not a directory" } else { "目标路径不是目录" }.into()
        }
        PrecheckIssue::SameVolume => {
            if en {
                "Source and destination are on the same drive; choose another volume"
            } else {
                "源目录与目标目录位于同一磁盘分区，请跨盘迁移"
            }
            .into()
        }
        PrecheckIssue::PathsOverlap => {
            if en {
                "Source and destination paths overlap"
            } else {
                "源目录与目标目录存在包含/重叠关系"
            }
            .into()
        }
        PrecheckIssue::HardLinksUnsupported => {
            if en {
                "Source contains NTFS hard links (not safely supported)"
            } else {
                "源目录包含特殊关联文件，暂不支持安全迁移"
            }
            .into()
        }
        PrecheckIssue::AdmissionDenied(code) => {
            if en {
                format!("Protected system path ({code})")
            } else {
                format!("系统保护限制，暂不支持迁移（{code}）")
            }
        }
        PrecheckIssue::TargetAlreadyExists => {
            if en {
                "A folder with the same name already exists at destination"
            } else {
                "目标位置已存在同名目录（拒绝覆盖）"
            }
            .into()
        }
        PrecheckIssue::InsufficientSpace { needed, available } => {
            if en {
                format!(
                    "Insufficient free space: need {}, available {}",
                    format_bytes(*needed),
                    format_bytes(*available)
                )
            } else {
                format!(
                    "目标磁盘空间不足：需要 {}，可用 {}",
                    format_bytes(*needed),
                    format_bytes(*available)
                )
            }
        }
        PrecheckIssue::LockedByProcesses(procs) => {
            if en {
                format!("Close running process(es) first: {}", procs.join(", "))
            } else {
                format!("以下进程正在占用目录，请先退出：{}", procs.join("、"))
            }
        }
    }
}

impl WCleanerApp {
    pub(crate) fn render_migration_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let en = matches!(self.settings.language, Lang::EnUs);
        let card_bg = pal.bg_card;
        let browse_lbl = if en { "Browse…" } else { "浏览…" };

        // Top config card — same 16px horizontal gutter & 10px rounding as every other tab
        egui::Frame::none()
            .fill(pal.bg_canvas)
            .inner_margin(Margin::symmetric(16.0, 4.0))
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(card_bg)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(Margin::symmetric(14.0, 12.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 8.0;

                        let row_w = ui.available_width();
                        let browse_gal = ui.painter().layout_no_wrap(
                            browse_lbl.to_string(),
                            egui::FontId::proportional(12.0),
                            pal.text_primary,
                        );
                        let browse_w = browse_gal.size().x + 18.0;
                        let lbl_w = if en { 76.0_f32 } else { 56.0_f32 };
                        let gap = 8.0_f32;
                        let input_w = (row_w - lbl_w - browse_w - gap * 2.0).max(140.0);

                        // Source row — locked to 28px height, flush right with card padding
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                let (lbl_r, _) =
                                    ui.allocate_exact_size(Vec2::new(lbl_w, 28.0), Sense::hover());
                                ui.painter().text(
                                    Pos2::new(lbl_r.left(), lbl_r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    if en { "Source" } else { "源目录" },
                                    egui::FontId::proportional(12.6),
                                    pal.text_secondary,
                                );
                                let (box_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(input_w, 28.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect(
                                    box_rect,
                                    Rounding::same(4.0),
                                    pal.bg_surface,
                                    Stroke::new(1.0_f32, pal.border),
                                );
                                let inner_rect = box_rect.shrink2(Vec2::new(10.0, 2.0));
                                let mut te_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let changed = te_ui
                                    .add_enabled(
                                        !self.busy,
                                        egui::TextEdit::singleline(&mut self.mig_source_input)
                                            .frame(false)
                                            .desired_width(inner_rect.width())
                                            .margin(Vec2::new(0.0, 3.0))
                                            .hint_text(if en {
                                                "e.g. C:\\Users\\Name\\AppData\\Local\\..."
                                            } else {
                                                "例如：C:\\Users\\Name\\AppData\\Local\\..."
                                            }),
                                    )
                                    .changed();
                                if changed {
                                    self.mig_precheck = None;
                                }
                                if ui
                                    .add_enabled_ui(!self.busy, |ui| {
                                        compact_pill_button(ui, pal, browse_lbl, false)
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.pick_folder_sync(FolderPickTarget::MigrationSource);
                                }
                            },
                        );

                        // Target row — locked to 28px height, flush right with card padding
                        ui.allocate_ui_with_layout(
                            Vec2::new(row_w, 28.0),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                let (lbl_r, _) =
                                    ui.allocate_exact_size(Vec2::new(lbl_w, 28.0), Sense::hover());
                                ui.painter().text(
                                    Pos2::new(lbl_r.left(), lbl_r.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    if en { "Destination" } else { "目标位置" },
                                    egui::FontId::proportional(12.6),
                                    pal.text_secondary,
                                );
                                let (box_rect, _) = ui.allocate_exact_size(
                                    Vec2::new(input_w, 28.0),
                                    Sense::hover(),
                                );
                                ui.painter().rect(
                                    box_rect,
                                    Rounding::same(4.0),
                                    pal.bg_surface,
                                    Stroke::new(1.0_f32, pal.border),
                                );
                                let inner_rect = box_rect.shrink2(Vec2::new(10.0, 2.0));
                                let mut te_ui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(inner_rect)
                                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                                );
                                let changed = te_ui
                                    .add_enabled(
                                        !self.busy,
                                        egui::TextEdit::singleline(&mut self.mig_target_input)
                                            .frame(false)
                                            .desired_width(inner_rect.width())
                                            .margin(Vec2::new(0.0, 3.0))
                                            .hint_text(if en {
                                                "e.g. D:\\Migrated"
                                            } else {
                                                "例如：D:\\Migrated"
                                            }),
                                    )
                                    .changed();
                                if changed {
                                    self.mig_precheck = None;
                                }
                                if ui
                                    .add_enabled_ui(!self.busy, |ui| {
                                        compact_pill_button(ui, pal, browse_lbl, false)
                                    })
                                    .inner
                                    .clicked()
                                {
                                    self.pick_folder_sync(FolderPickTarget::MigrationTarget);
                                }
                            },
                        );

                        // Inline safety evaluation (only when source path is entered)
                        let src_trimmed = self.mig_source_input.trim().trim_matches('"');
                        if !src_trimmed.is_empty() {
                            let src_path = Path::new(src_trimmed);
                            let decision = wcleaner_core::safety::evaluate_path(src_path);
                            let expl = wcleaner_core::directory_explainer::explain(src_path)
                                .ok()
                                .flatten();

                            egui::Frame::none()
                                .fill(pal.bg_surface)
                                .stroke(Stroke::new(1.0_f32, pal.border_light))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::symmetric(12.0, 8.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        let (lbl, col) = match decision.level {
                                            wcleaner_core::safety::AdmissionLevel::HardDenied => (
                                                if en { "Blocked" } else { "禁止迁移" },
                                                pal.red,
                                            ),
                                            wcleaner_core::safety::AdmissionLevel::VendorGuidance => (
                                                if en { "Native Move" } else { "厂商原生" },
                                                pal.orange,
                                            ),
                                            wcleaner_core::safety::AdmissionLevel::ManualConfirm => {
                                                if decision.application_match.is_some() {
                                                    (
                                                        if en { "Verified" } else { "规则匹配" },
                                                        pal.green,
                                                    )
                                                } else {
                                                    (
                                                        if en { "Manual Confirm" } else { "人工确认" },
                                                        pal.teal,
                                                    )
                                                }
                                            }
                                        };
                                        status_badge(ui, lbl, col);
                                        ui.label(
                                            egui::RichText::new(&decision.summary)
                                                .size(12.0)
                                                .color(pal.text_secondary),
                                        );
                                    });
                                    if let Some(m) = &decision.application_match {
                                        if !m.required_stopped_processes.is_empty() {
                                            ui.label(
                                                egui::RichText::new(if en {
                                                    format!(
                                                        "Close before migrating: {}",
                                                        m.required_stopped_processes.join(", ")
                                                    )
                                                } else {
                                                    format!(
                                                        "迁移前需退出：{}",
                                                        m.required_stopped_processes.join("、")
                                                    )
                                                })
                                                .size(11.6)
                                                .color(pal.orange),
                                            );
                                        }
                                    }
                                    if let Some(e) = expl {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}：{}",
                                                e.role_title, e.migration_advice
                                            ))
                                            .size(11.5)
                                            .color(pal.text_muted),
                                        );
                                    }
                                });
                        }
                    });
            });

        // Optional precheck report card
        if let Some(report) = &self.mig_precheck {
            egui::Frame::none()
                .fill(pal.bg_canvas)
                .inner_margin(Margin::symmetric(16.0, 2.0))
                .show(ui, |ui| {
                    egui::Frame::none()
                        .fill(card_bg)
                        .stroke(Stroke::new(
                            1.0_f32,
                            if report.ok() {
                                pal.green.gamma_multiply(0.45)
                            } else {
                                pal.orange.gamma_multiply(0.45)
                            },
                        ))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(Margin::symmetric(14.0, 10.0))
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.0;
                            ui.horizontal_wrapped(|ui| {
                                if report.ok() {
                                    status_badge(
                                        ui,
                                        if en { "Precheck Passed" } else { "预检通过" },
                                        pal.green,
                                    );
                                } else {
                                    status_badge(
                                        ui,
                                        &if en {
                                            format!("{} Blocker(s)", report.issues.len())
                                        } else {
                                            format!("{} 项阻断", report.issues.len())
                                        },
                                        pal.red,
                                    );
                                }
                                ui.label(
                                    egui::RichText::new(if en {
                                        format!(
                                            "Source: {} ({} files)",
                                            format_bytes(report.source_size),
                                            report.source_files
                                        )
                                    } else {
                                        format!(
                                            "源数据：{}（{} 个文件）",
                                            format_bytes(report.source_size),
                                            report.source_files
                                        )
                                    })
                                    .size(12.4)
                                    .color(pal.text_primary),
                                );
                                if let Some(free) = report.target_free {
                                    ui.label(
                                        egui::RichText::new(if en {
                                            format!("· Destination free: {}", format_bytes(free))
                                        } else {
                                            format!("· 目标可用：{}", format_bytes(free))
                                        })
                                        .size(12.4)
                                        .color(pal.text_secondary),
                                    );
                                }
                            });
                            for issue in &report.issues {
                                ui.label(
                                    egui::RichText::new(format!("• {}", describe_issue(issue, en)))
                                        .size(12.0)
                                        .color(pal.red),
                                );
                            }
                        });
                });
        }

        // Standard full-height list panel for migration history records
        render_list_panel(ui, pal, |ui| {
            egui::Frame::none()
                .fill(pal.bg_surface)
                .inner_margin(Margin::symmetric(14.0, 8.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    ui.allocate_ui_with_layout(
                        Vec2::new(ui.available_width(), 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.label(
                                egui::RichText::new(if en {
                                    format!("Migration Records ({})", self.migration_records.len())
                                } else {
                                    format!("迁移记录（{}）", self.migration_records.len())
                                })
                                .size(13.0)
                                .strong()
                                .color(pal.text_primary),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        if en { "Refresh" } else { "刷新" },
                                        false,
                                    )
                                    .clicked()
                                    {
                                        self.migration_records =
                                            wcleaner_core::migration::list_records();
                                    }
                                },
                            );
                        },
                    );
                });

            egui::ScrollArea::vertical()
                .id_salt("migration_records_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    if self.migration_records.is_empty() {
                        render_empty_state(
                            ui,
                            pal,
                            if en {
                                "No migration records yet. Completed migrations can be restored back here with one click."
                            } else {
                                "暂无迁移记录。完成迁移后可在此一键还原回原路径。"
                            },
                        );
                    } else {
                        for rec in &self.migration_records {
                            let row_w = ui.available_width();
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::new(row_w, 50.0), Sense::hover());
                            ui.painter().rect_filled(rect, Rounding::ZERO, pal.bg_card);
                            ui.painter().line_segment(
                                [
                                    Pos2::new(rect.left() + 14.0, rect.bottom()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                ],
                                Stroke::new(1.0_f32, pal.border_light),
                            );
                            let (st_lbl, st_col) = match rec.status {
                                RecordStatus::Active => {
                                    (if en { "Active" } else { "生效中" }, pal.green)
                                }
                                RecordStatus::Restored => {
                                    (if en { "Restored" } else { "已还原" }, pal.text_secondary)
                                }
                                RecordStatus::Invalid => {
                                    (if en { "Verify" } else { "需核查" }, pal.orange)
                                }
                            };
                            let b_rect = Rect::from_min_max(
                                Pos2::new(rect.left() + 14.0, rect.top()),
                                Pos2::new(rect.left() + 86.0, rect.bottom()),
                            );
                            let mut bui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(b_rect)
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            status_badge(&mut bui, st_lbl, st_col);

                            let text_x = rect.left() + 92.0;
                            let right_w = if rec.status == RecordStatus::Active {
                                116.0
                            } else {
                                16.0
                            };
                            let text_max_right = (rect.right() - right_w - 12.0).max(text_x + 40.0);
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y - 8.5),
                                text_max_right,
                                &rec.source,
                                egui::FontId::proportional(12.6),
                                pal.text_primary,
                            );
                            paint_clipped_middle(
                                ui.painter(),
                                Pos2::new(text_x, rect.center().y + 8.5),
                                text_max_right,
                                &format!("→  {}", rec.target),
                                egui::FontId::proportional(11.3),
                                pal.text_muted,
                            );

                            if rec.status == RecordStatus::Active && !self.busy {
                                let rr = Rect::from_min_max(
                                    Pos2::new(rect.right() - right_w, rect.top()),
                                    Pos2::new(rect.right() - 14.0, rect.bottom()),
                                );
                                let mut rui = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(rr)
                                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                                );
                                if compact_pill_button(
                                    &mut rui,
                                    pal,
                                    if en { "Restore…" } else { "还原原目录…" },
                                    false,
                                )
                                .clicked()
                                {
                                    self.migration_restore_id = Some(rec.id.clone());
                                }
                            }
                        }
                    }
                });
        });

        // Execute migration confirmation modal
        if self.mig_confirm_open {
            let keep = theme::show_content_dialog(
                ui.ctx(),
                pal,
                "mig_confirm_dialog",
                if en { "Confirm Folder Migration" } else { "确认执行目录迁移" },
                460.0,
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if en {
                                format!("Source: {}", self.mig_source_input.trim())
                            } else {
                                format!("源目录：{}", self.mig_source_input.trim())
                            })
                            .size(12.6)
                            .color(pal.text_primary),
                        )
                        .wrap(),
                    );
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if en {
                                format!("Destination: {}", self.mig_target_input.trim())
                            } else {
                                format!("目标位置：{}", self.mig_target_input.trim())
                            })
                            .size(12.6)
                            .color(pal.text_primary),
                        )
                        .wrap(),
                    );
                    ui.add_space(6.0);
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if en {
                                "Steps: Copy & verify data → Keep backup → Create junction at original path → Verify access. Automatically rolls back on failure."
                            } else {
                                "流程：复制并校验数据 → 保留备份 → 关联原路径 → 确认可用。任一步失败将自动恢复。"
                            })
                            .size(12.0)
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    theme::dialog_footer(ui, pal, |ui| {
                        if primary_cta_button(
                            ui,
                            pal,
                            None,
                            if en { "Confirm Migrate" } else { "确认迁移" },
                            true,
                        )
                        .clicked()
                        {
                            self.start_execute_migration();
                        }
                        if compact_pill_button(
                            ui,
                            pal,
                            if en { "Cancel" } else { "取消" },
                            false,
                        )
                        .clicked()
                        {
                            self.mig_confirm_open = false;
                        }
                    });
                },
            );
            if !keep {
                self.mig_confirm_open = false;
            }
        }

        // Restore confirmation modal
        if let Some(id) = self.migration_restore_id.clone() {
            let keep = theme::show_content_dialog(
                ui.ctx(),
                pal,
                "mig_restore_dialog",
                if en { "Confirm Restore Migration" } else { "确认还原迁移目录" },
                440.0,
                |ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(if en {
                                "This removes the junction at the original path and copies data back from the destination. The destination copy is kept if any step fails."
                            } else {
                                "将解除原路径关联，并将目标位置数据复制回原路径。失败时会保留目标副本。"
                            })
                            .size(12.6)
                            .color(pal.text_secondary),
                        )
                        .wrap(),
                    );
                    theme::dialog_footer(ui, pal, |ui| {
                        if primary_cta_button(
                            ui,
                            pal,
                            None,
                            if en { "Confirm Restore" } else { "确认还原" },
                            true,
                        )
                        .clicked()
                        {
                            self.start_restore_migration(id.clone());
                        }
                        if compact_pill_button(
                            ui,
                            pal,
                            if en { "Cancel" } else { "取消" },
                            false,
                        )
                        .clicked()
                        {
                            self.migration_restore_id = None;
                        }
                    });
                },
            );
            if !keep {
                self.migration_restore_id = None;
            }
        }
    }
}
