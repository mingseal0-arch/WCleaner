// Overview / Home Dashboard — Fluent 2 drive health cards, quick-jump grid,
// and one-click full system check (Cache + Registry + Orphan leftovers).

use super::*;
use std::path::Path;

#[cfg(windows)]
fn drive_free_total(root: &Path) -> Option<(u64, u64)> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn GetDiskFreeSpaceExW(
            lp_directory_name: *const u16,
            lp_free_bytes_available_to_caller: *mut u64,
            lp_total_number_of_bytes: *mut u64,
            lp_total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }
    let wide: Vec<u16> = root
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    let mut avail = 0u64;
    let mut total = 0u64;
    let mut free = 0u64;
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut avail, &mut total, &mut free) };
    if ok != 0 && total > 0 {
        Some((avail, total))
    } else {
        None
    }
}

#[cfg(not(windows))]
fn drive_free_total(_root: &Path) -> Option<(u64, u64)> {
    None
}

impl WCleanerApp {
    pub(crate) fn start_overview_check(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.toast = None;
        let cancel = self.cancel_flag.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let catalog = wcleaner_core::direct_cleaner::catalog_items();
            let ids: HashSet<String> = catalog
                .iter()
                .filter(|c| c.default_selected)
                .map(|c| c.id.clone())
                .collect();
            let cache_hits = wcleaner_core::direct_cleaner::scan_all(&cancel, Some(&ids));
            let cache_bytes: u64 = cache_hits.iter().map(|i| i.size).sum();
            let cache_count = cache_hits.len();

            let reg_issues = wcleaner_core::reg_cleaner::scan_registry_issues(&cancel);
            let reg_count = reg_issues.len();

            let orphans = wcleaner_core::uninstall::scan_orphans();
            let orphan_count = orphans.len();

            let _ = tx.send(WorkerEvent::OverviewChecked {
                cache_count,
                cache_bytes,
                reg_count,
                orphan_count,
            });
            ctx.request_repaint();
        });
    }

    pub(crate) fn start_overview_quick_clean(&mut self) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.toast = None;
        let cancel = self.cancel_flag.clone();
        let mode = self.settings.clean_mode;
        let pd = self.progress_done.clone();
        let (tx, rx) = mpsc::channel();
        let ctx = self.egui_ctx.clone();
        self.rx = Some(rx);
        std::thread::spawn(move || {
            let catalog = wcleaner_core::direct_cleaner::catalog_items();
            let ids: HashSet<String> = catalog
                .iter()
                .filter(|c| c.default_selected)
                .map(|c| c.id.clone())
                .collect();
            let hits = wcleaner_core::direct_cleaner::scan_all(&cancel, Some(&ids));
            let summary = wcleaner_core::direct_cleaner::clean_items(&hits, mode, &cancel, &pd);
            let _ = tx.send(WorkerEvent::DirectCleanDone(summary));
            ctx.request_repaint();
        });
    }

    pub(crate) fn render_overview_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut jump_to: Option<ActiveTab> = None;
        let mut run_quick_clean = false;

        let total_freed: u64 = self.settings.clean_history.iter().map(|h| h.bytes_freed).sum();
        let total_runs = self.settings.clean_history.len();

        egui::ScrollArea::vertical()
            .id_salt("overview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 1. Live Health & Historical Summary Card
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .fill(pal.bg_card)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .rounding(Rounding::same(8.0))
                            .inner_margin(Margin::symmetric(16.0, 12.0))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 24.0;
                                    ui.vertical(|ui| {
                                        ui.label(
                                            egui::RichText::new(if en {
                                                "Total Freed"
                                            } else {
                                                "累计已释放"
                                            })
                                            .size(11.6)
                                            .color(pal.text_muted),
                                        );
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{} · {} {}",
                                                format_bytes(total_freed),
                                                total_runs,
                                                if en { "runs" } else { "次" }
                                            ))
                                            .size(15.5)
                                            .strong()
                                            .color(pal.green),
                                        );
                                    });
                                    if let Some((cc, cb, rc, oc)) = self.overview_stats {
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(if en {
                                                    "Cache Reclaimable"
                                                } else {
                                                    "可清理缓存"
                                                })
                                                .size(11.6)
                                                .color(pal.text_muted),
                                            );
                                            ui.label(
                                                egui::RichText::new(if cc == 0 {
                                                    if en {
                                                        "Clean".into()
                                                    } else {
                                                        "已清理".into()
                                                    }
                                                } else {
                                                    format!("{} ({cc})", format_bytes(cb))
                                                })
                                                .size(15.5)
                                                .strong()
                                                .color(if cc == 0 {
                                                    pal.green
                                                } else {
                                                    pal.accent
                                                }),
                                            );
                                        });
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(if en {
                                                    "Registry Issues"
                                                } else {
                                                    "注册表问题"
                                                })
                                                .size(11.6)
                                                .color(pal.text_muted),
                                            );
                                            ui.label(
                                                egui::RichText::new(if rc == 0 {
                                                    if en { "Healthy".into() } else { "健康".into() }
                                                } else {
                                                    format!("{rc}")
                                                })
                                                .size(15.5)
                                                .strong()
                                                .color(if rc > 0 {
                                                    pal.orange
                                                } else {
                                                    pal.green
                                                }),
                                            );
                                        });
                                        ui.vertical(|ui| {
                                            ui.label(
                                                egui::RichText::new(if en {
                                                    "Orphan Leftovers"
                                                } else {
                                                    "孤立残留"
                                                })
                                                .size(11.6)
                                                .color(pal.text_muted),
                                            );
                                            ui.label(
                                                egui::RichText::new(if oc == 0 {
                                                    if en { "Healthy".into() } else { "健康".into() }
                                                } else {
                                                    format!("{oc}")
                                                })
                                                .size(15.5)
                                                .strong()
                                                .color(if oc > 0 {
                                                    pal.purple
                                                } else {
                                                    pal.green
                                                }),
                                            );
                                        });
                                        if cc > 0 && !self.busy {
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if compact_pill_button(
                                                        ui,
                                                        pal,
                                                        if en { "Quick Clean" } else { "一键清理缓存" },
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        run_quick_clean = true;
                                                    }
                                                },
                                            );
                                        }
                                    }
                                });
                            });
                    });

                // 2. Drive Space Cards
                let drives = self.disk_drives.clone();
                if !drives.is_empty() {
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 6.0))
                        .show(ui, |ui| {
                            egui::Frame::none()
                                .fill(pal.bg_card)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::symmetric(16.0, 14.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "Disk Space"
                                        } else {
                                            "磁盘空间"
                                        })
                                        .size(13.0)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    ui.add_space(8.0);
                                    for drv in &drives {
                                        if let Some((free, total)) = drive_free_total(drv) {
                                            let used = total.saturating_sub(free);
                                            let ratio = (used as f64 / total.max(1) as f64) as f32;
                                            let drv_name = drv.to_string_lossy().to_string();
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(&drv_name)
                                                        .size(13.0)
                                                        .strong()
                                                        .color(pal.text_primary),
                                                );
                                                ui.add_space(8.0);
                                                let bar_color = if ratio > 0.88 {
                                                    pal.red
                                                } else if ratio > 0.72 {
                                                    pal.orange
                                                } else {
                                                    pal.accent
                                                };
                                                let bar_w = (ui.available_width() - 180.0).max(120.0);
                                                let (br, _) = ui.allocate_exact_size(
                                                    Vec2::new(bar_w, 8.0),
                                                    Sense::hover(),
                                                );
                                                ui.painter().rect_filled(
                                                    br,
                                                    Rounding::same(4.0),
                                                    pal.border_light,
                                                );
                                                let fill_rect = Rect::from_min_size(
                                                    br.left_top(),
                                                    Vec2::new(
                                                        (br.width() * ratio).max(4.0),
                                                        br.height(),
                                                    ),
                                                );
                                                ui.painter().rect_filled(
                                                    fill_rect,
                                                    Rounding::same(4.0),
                                                    bar_color,
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.label(
                                                            egui::RichText::new(format!(
                                                                "{} / {}",
                                                                format_bytes(free),
                                                                format_bytes(total)
                                                            ))
                                                            .size(11.8)
                                                            .color(pal.text_secondary),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.add_space(6.0);
                                        }
                                    }
                                });
                        });
                }

                // 3. Quick-Jump Feature Grid (icons match sidebar 1:1)
                let cards: Vec<(ActiveTab, VecIcon, Color32, &str)> = vec![
                    (
                        ActiveTab::Cleaner,
                        VecIcon::Shield,
                        pal.accent,
                        if en { "Cache Cleaner" } else { "缓存清理" },
                    ),
                    (
                        ActiveTab::Duplicates,
                        VecIcon::Layers,
                        pal.purple,
                        if en { "Duplicates" } else { "重复文件" },
                    ),
                    (
                        ActiveTab::LargeFiles,
                        VecIcon::Search,
                        pal.orange,
                        if en { "Large Files" } else { "大文件查找" },
                    ),
                    (
                        ActiveTab::EmptyFolders,
                        VecIcon::Trash,
                        pal.teal,
                        if en { "Empty Folders" } else { "空文件夹清理" },
                    ),
                    (
                        ActiveTab::Uninstall,
                        VecIcon::AppRemove,
                        pal.red,
                        if en { "Uninstall" } else { "软件卸载" },
                    ),
                    (
                        ActiveTab::Disk,
                        VecIcon::Folder,
                        pal.accent,
                        if en { "Disk Analyzer" } else { "磁盘分析" },
                    ),
                    (
                        ActiveTab::Migration,
                        VecIcon::Export,
                        pal.green,
                        if en { "Migration" } else { "目录迁移" },
                    ),
                    (
                        ActiveTab::Registry,
                        VecIcon::FileDoc,
                        pal.amber,
                        if en { "Registry" } else { "注册表清理" },
                    ),
                ];

                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 6.0))
                    .show(ui, |ui| {
                        let cols = 4usize;
                        let gap = 10.0_f32;
                        let total_w = ui.available_width();
                        let card_w = ((total_w - gap * (cols as f32 - 1.0)) / cols as f32).max(120.0);
                        for chunk in cards.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for &(tab, icon, col, label) in chunk {
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(card_w, 68.0),
                                        Sense::click(),
                                    );
                                    let bg = if resp.hovered() {
                                        pal.bg_row_hover
                                    } else {
                                        pal.bg_card
                                    };
                                    ui.painter().rect(
                                        rect,
                                        Rounding::same(8.0),
                                        bg,
                                        Stroke::new(
                                            1.0_f32,
                                            if resp.hovered() {
                                                pal.accent_border
                                            } else {
                                                pal.border
                                            },
                                        ),
                                    );
                                    let ic_rect = Rect::from_center_size(
                                        Pos2::new(rect.left() + 26.0, rect.center().y),
                                        Vec2::splat(20.0),
                                    );
                                    draw_vec_icon(ui.painter(), ic_rect, icon, col);
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 48.0, rect.center().y),
                                        egui::Align2::LEFT_CENTER,
                                        label,
                                        egui::FontId::proportional(13.2),
                                        pal.text_primary,
                                    );
                                    if resp.clicked() {
                                        jump_to = Some(tab);
                                    }
                                }
                            });
                            ui.add_space(gap);
                        }
                    });
            });

        if run_quick_clean {
            self.start_overview_quick_clean();
        }
        if let Some(t) = jump_to {
            self.tab = t;
            self.last_main_tab = t;
            self.toast = None;
            self.search_query.clear();
            if t == ActiveTab::Uninstall && !self.uninstall_loaded && !self.busy {
                self.load_installed_apps();
            }
            if t == ActiveTab::Tweaks && self.tweak_states.is_empty() && !self.busy {
                self.start_check_tweaks(false);
            }
        }
    }
}
