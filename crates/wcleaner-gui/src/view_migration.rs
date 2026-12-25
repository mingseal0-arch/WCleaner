// Dedicated folder migration view — modern Fluent card layout.
// Wires directly to wcleaner_core::migration::{precheck, execute, restore_record, list_records}.

use super::*;
use std::path::Path;
use wcleaner_core::migration::{PrecheckIssue, RecordStatus};

fn describe_issue(issue: &PrecheckIssue) -> String {
    match issue {
        PrecheckIssue::SourceMissing => "源目录不存在".into(),
        PrecheckIssue::SourceNotDirectory => "源路径不是目录".into(),
        PrecheckIssue::SourceIsReparsePoint => "源目录本身已是符号链接/Junction，禁止重复迁移".into(),
        PrecheckIssue::TargetMissing => "目标根目录不存在".into(),
        PrecheckIssue::TargetNotDirectory => "目标路径不是目录".into(),
        PrecheckIssue::SameVolume => "源目录与目标目录位于同一磁盘分区，请跨盘迁移".into(),
        PrecheckIssue::PathsOverlap => "源目录与目标目录存在包含/重叠关系".into(),
        PrecheckIssue::HardLinksUnsupported => "源目录包含硬链接文件；当前迁移事务暂不支持安全重建硬链接拓扑".into(),
        PrecheckIssue::AdmissionDenied(code) => format!("准入策略阻止迁移（{code}）"),
        PrecheckIssue::TargetAlreadyExists => "目标位置已存在同名目录（拒绝覆盖）".into(),
        PrecheckIssue::InsufficientSpace { needed, available } => format!(
            "目标磁盘空间不足：需要 {}，可用 {}",
            format_bytes(*needed),
            format_bytes(*available)
        ),
        PrecheckIssue::LockedByProcesses(procs) => {
            format!("以下进程正在占用目录，请先退出：{}", procs.join("、"))
        }
    }
}

impl WCleanerApp {
    pub(crate) fn render_migration_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let card_bg = pal.bg_card;

        egui::ScrollArea::vertical()
            .id_salt("migration_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Frame::none()
                    .fill(Color32::TRANSPARENT)
                    .inner_margin(Margin::symmetric(16.0, 6.0))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.spacing_mut().item_spacing.y = 12.0;

                        // Card 1: Source & Target Configuration
                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::same(16.0))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 10.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new("1. 选择源目录与目标分区")
                                            .size(14.0)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.label(
                                        egui::RichText::new("通过 NTFS Junction 实现跨盘无感搬家")
                                            .size(12.0)
                                            .color(pal.text_muted),
                                    );
                                });

                                // Source row
                                ui.horizontal(|ui| {
                                    ui.allocate_ui(Vec2::new(68.0, 28.0), |ui| {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new("源目录")
                                                        .size(12.5)
                                                        .color(pal.text_secondary),
                                                );
                                            },
                                        );
                                    });
                                    let w = (ui.available_width() - 92.0).max(160.0);
                                    let mut changed = false;
                                    egui::Frame::none()
                                        .fill(pal.bg_surface)
                                        .stroke(Stroke::new(1.0_f32, pal.border))
                                        .rounding(Rounding::same(4.0))
                                        .inner_margin(Margin::symmetric(10.0, 2.0))
                                        .show(ui, |ui| {
                                            changed = ui
                                                .add_enabled(
                                                    !self.busy,
                                                    egui::TextEdit::singleline(
                                                        &mut self.mig_source_input,
                                                    )
                                                    .frame(false)
                                                    .desired_width((w - 20.0).max(120.0))
                                                    .margin(Vec2::new(2.0, 5.0))
                                                    .hint_text(
                                                        "例如：C:\\Users\\Name\\AppData\\Local\\...",
                                                    ),
                                                )
                                                .changed();
                                        });
                                    if changed {
                                        self.mig_precheck = None;
                                    }
                                    if ui
                                        .add_enabled_ui(!self.busy, |ui| {
                                            compact_pill_button(ui, pal, "浏览…", false)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        self.pick_folder_sync(FolderPickTarget::MigrationSource);
                                    }
                                });

                                // Target row
                                ui.horizontal(|ui| {
                                    ui.allocate_ui(Vec2::new(68.0, 28.0), |ui| {
                                        ui.with_layout(
                                            egui::Layout::left_to_right(egui::Align::Center),
                                            |ui| {
                                                ui.label(
                                                    egui::RichText::new("目标位置")
                                                        .size(12.5)
                                                        .color(pal.text_secondary),
                                                );
                                            },
                                        );
                                    });
                                    let w = (ui.available_width() - 92.0).max(160.0);
                                    let mut changed = false;
                                    egui::Frame::none()
                                        .fill(pal.bg_surface)
                                        .stroke(Stroke::new(1.0_f32, pal.border))
                                        .rounding(Rounding::same(4.0))
                                        .inner_margin(Margin::symmetric(10.0, 2.0))
                                        .show(ui, |ui| {
                                            changed = ui
                                                .add_enabled(
                                                    !self.busy,
                                                    egui::TextEdit::singleline(
                                                        &mut self.mig_target_input,
                                                    )
                                                    .frame(false)
                                                    .desired_width((w - 20.0).max(120.0))
                                                    .margin(Vec2::new(2.0, 5.0))
                                                    .hint_text("例如：D:\\Migrated"),
                                                )
                                                .changed();
                                        });
                                    if changed {
                                        self.mig_precheck = None;
                                    }
                                    if ui
                                        .add_enabled_ui(!self.busy, |ui| {
                                            compact_pill_button(ui, pal, "浏览…", false)
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        self.pick_folder_sync(FolderPickTarget::MigrationTarget);
                                    }
                                });

                                // Inline admission & rule evaluation for source path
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
                                        .rounding(Rounding::same(10.0))
                                        .inner_margin(Margin::symmetric(12.0, 8.0))
                                        .show(ui, |ui| {
                                            ui.horizontal_wrapped(|ui| {
                                                let (lbl, col) = match decision.level {
                                                    wcleaner_core::safety::AdmissionLevel::HardDenied => {
                                                        ("L0 禁止迁移", pal.red)
                                                    }
                                                    wcleaner_core::safety::AdmissionLevel::VendorGuidance => {
                                                        ("L2 厂商原生", pal.orange)
                                                    }
                                                    wcleaner_core::safety::AdmissionLevel::ManualConfirm => {
                                                        if decision.application_match.is_some() {
                                                            ("L1 规则匹配", pal.green)
                                                        } else {
                                                            ("L3 人工确认", pal.teal)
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
                                                        egui::RichText::new(format!(
                                                            "迁移前需退出：{}",
                                                            m.required_stopped_processes.join("、")
                                                        ))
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

                                // Actions row
                                ui.horizontal(|ui| {
                                    let can_check = !self.busy
                                        && !self.mig_source_input.trim().is_empty()
                                        && !self.mig_target_input.trim().is_empty();
                                    if action_pill_button(
                                        ui,
                                        pal,
                                        Some((VecIcon::Search, pal.accent)),
                                        "运行迁移预检",
                                        false,
                                        false,
                                        can_check,
                                    )
                                    .clicked()
                                        && can_check
                                    {
                                        self.start_migration_precheck();
                                    }

                                    let pre_ok = self
                                        .mig_precheck
                                        .as_ref()
                                        .is_some_and(|r| r.ok())
                                        && !self.busy;
                                    if primary_cta_button(
                                        ui,
                                        pal,
                                        Some(VecIcon::Folder),
                                        "执行无感迁移…",
                                        pre_ok,
                                    )
                                    .clicked()
                                        && pre_ok
                                    {
                                        self.mig_confirm_open = true;
                                    }
                                });
                            });

                        // Card 2: Precheck report
                        if let Some(report) = &self.mig_precheck {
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
                                .inner_margin(Margin::same(16.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.spacing_mut().item_spacing.y = 8.0;
                                    ui.horizontal_wrapped(|ui| {
                                        if report.ok() {
                                            status_badge(ui, "预检通过", pal.green);
                                        } else {
                                            status_badge(
                                                ui,
                                                &format!("{} 项阻断", report.issues.len()),
                                                pal.red,
                                            );
                                        }
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "源数据：{}（{} 个文件）",
                                                format_bytes(report.source_size),
                                                report.source_files
                                            ))
                                            .size(12.5)
                                            .color(pal.text_primary),
                                        );
                                        if let Some(free) = report.target_free {
                                            ui.label(
                                                egui::RichText::new(format!(
                                                    "· 目标可用：{}",
                                                    format_bytes(free)
                                                ))
                                                .size(12.5)
                                                .color(pal.text_secondary),
                                            );
                                        }
                                    });
                                    for issue in &report.issues {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "• {}",
                                                describe_issue(issue)
                                            ))
                                            .size(12.2)
                                            .color(pal.red),
                                        );
                                    }
                                });
                        }

                        // Card 3: Migration records & restore
                        egui::Frame::none()
                            .fill(card_bg)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::same(16.0))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "2. 迁移事务记录（{}）",
                                            self.migration_records.len()
                                        ))
                                        .size(14.0)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if compact_pill_button(ui, pal, "刷新", false).clicked()
                                            {
                                                self.migration_records =
                                                    wcleaner_core::migration::list_records();
                                            }
                                        },
                                    );
                                });

                                if self.migration_records.is_empty() {
                                    ui.label(
                                        egui::RichText::new(
                                            "暂无迁移记录。完成迁移后可在此一键还原回原路径。",
                                        )
                                        .size(12.2)
                                        .color(pal.text_muted),
                                    );
                                } else {
                                    for rec in &self.migration_records {
                                        egui::Frame::none()
                                            .fill(pal.bg_surface)
                                            .stroke(Stroke::new(1.0_f32, pal.border_light))
                                            .rounding(Rounding::same(10.0))
                                            .inner_margin(Margin::symmetric(12.0, 9.0))
                                            .show(ui, |ui| {
                                                ui.horizontal_wrapped(|ui| {
                                                    let (st_lbl, st_col) = match rec.status {
                                                        RecordStatus::Active => {
                                                            ("生效中", pal.green)
                                                        }
                                                        RecordStatus::Restored => {
                                                            ("已还原", pal.text_secondary)
                                                        }
                                                        RecordStatus::Invalid => {
                                                            ("需核查", pal.orange)
                                                        }
                                                    };
                                                    status_badge(ui, st_lbl, st_col);
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "{}  →  {}",
                                                            rec.source, rec.target
                                                        ))
                                                        .size(12.3)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if rec.status == RecordStatus::Active
                                                                && !self.busy
                                                                && compact_pill_button(
                                                                    ui,
                                                                    pal,
                                                                    "还原原目录…",
                                                                    false,
                                                                )
                                                                .clicked()
                                                            {
                                                                self.migration_restore_id =
                                                                    Some(rec.id.clone());
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                    }
                                }
                            });
                    });
            });

        // Execute migration confirmation modal
        if self.mig_confirm_open {
            egui::Window::new("确认执行目录迁移")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_frame(ui.ctx(), pal))
                .show(ui.ctx(), |ui| {
                    ui.label(format!("源目录：{}", self.mig_source_input.trim()));
                    ui.label(format!("目标位置：{}", self.mig_target_input.trim()));
                    ui.add_space(6.0);
                    ui.label(
                        egui::RichText::new(
                            "流程：复制校验 → 原子改名备份 → 原路径创建 Junction → 确认可用。任一步失败将自动回滚。",
                        )
                        .size(12.0)
                        .color(pal.text_secondary),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(ui, pal, None, "确认迁移", true).clicked() {
                            self.start_execute_migration();
                        }
                        if compact_pill_button(ui, pal, "取消", false).clicked() {
                            self.mig_confirm_open = false;
                        }
                    });
                });
        }

        // Restore confirmation modal
        if let Some(id) = self.migration_restore_id.clone() {
            egui::Window::new("确认还原迁移目录")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .frame(modal_frame(ui.ctx(), pal))
                .show(ui.ctx(), |ui| {
                    ui.label("将移除原路径的 Junction，并将目标数据复制回原路径。失败时会保留目标副本。");
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if primary_cta_button(ui, pal, None, "确认还原", true).clicked() {
                            self.start_restore_migration(id.clone());
                        }
                        if compact_pill_button(ui, pal, "取消", false).clicked() {
                            self.migration_restore_id = None;
                        }
                    });
                });
        }
    }
}
