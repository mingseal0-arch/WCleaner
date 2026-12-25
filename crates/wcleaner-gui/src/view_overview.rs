// Overview / Home Dashboard — read-only Fluent 2 health & records hub.
// Displays live KPI metrics, anti-aliased module breakdown donut chart,
// clean-history trend bar chart, interactive drive space cards linked to Disk
// Analyzer, and recorded per-module status cards that jump to each module.

use super::*;
use std::f32::consts::TAU;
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

/// Draws one anti-aliased donut arc using egui's stroke tessellator.
fn draw_aa_arc(
    painter: &egui::Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    end_angle: f32,
    color: Color32,
) {
    let span = (end_angle - start_angle).max(0.0);
    if span < 0.004 {
        return;
    }
    let thickness = (outer_r - inner_r).max(1.0);
    let mid_r = (outer_r + inner_r) * 0.5;
    let steps = ((span / 0.03).ceil() as usize).clamp(6, 160);
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = start_angle + span * (i as f32 / steps as f32);
        let (sin_a, cos_a) = a.sin_cos();
        points.push(Pos2::new(center.x + cos_a * mid_r, center.y + sin_a * mid_r));
    }
    painter.add(egui::Shape::line(points, Stroke::new(thickness, color)));
}

impl WCleanerApp {
    /// Read-only system checkup: scans default caches, registry issues, and
    /// orphan leftovers purely to update dashboard records without modifying
    /// or deleting anything.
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

    pub(crate) fn render_overview_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut jump_to: Option<ActiveTab> = None;
        let mut analyze_drive: Option<PathBuf> = None;

        // --- Aggregate live recorded metrics from all modules ----------------
        let total_freed: u64 = self.settings.clean_history.iter().map(|h| h.bytes_freed).sum();
        let total_runs = self.settings.clean_history.len();

        let drives = self.disk_drives.clone();
        let drive_metrics: Vec<(PathBuf, u64, u64)> = drives
            .iter()
            .filter_map(|d| drive_free_total(d).map(|(free, total)| (d.clone(), free, total)))
            .collect();
        let agg_free: u64 = drive_metrics.iter().map(|(_, f, _)| *f).sum();
        let agg_total: u64 = drive_metrics.iter().map(|(_, _, t)| *t).sum();
        let agg_used_pct = if agg_total > 0 {
            ((agg_total.saturating_sub(agg_free)) as f64 / agg_total as f64 * 100.0) as f32
        } else {
            0.0
        };

        let (cache_count, cache_bytes, reg_count, orphan_count) =
            if let Some((cc, cb, rc, oc)) = self.overview_stats {
                let live_rc = if !self.reg_issues.is_empty() || self.reg_scanned_once {
                    self.reg_issues.len()
                } else {
                    rc
                };
                (cc, cb, live_rc, oc)
            } else {
                let cc = self.direct_results.len();
                let cb: u64 = self.direct_results.iter().map(|i| i.size).sum();
                let rc = self.reg_issues.len();
                (cc, cb, rc, 0usize)
            };

        let dup_groups = self.dup_groups.len();
        let dup_bytes: u64 = self.dup_groups.iter().map(|g| g.reclaimable_bytes).sum();
        let large_count = self.large_results.len();
        let large_bytes: u64 = self.large_results.iter().map(|i| i.size).sum();
        let empty_count = self.empty_results.len();
        let installed_apps_count = self.uninstall_apps.iter().filter(|a| !a.is_update).count();

        let tweak_total = self
            .tweak_db
            .rules
            .iter()
            .filter(|r| r.applies_to_current_os())
            .count();
        let tweak_applied = self
            .tweak_states
            .values()
            .filter(|&&st| st == TweakState::Applied)
            .count();
        let active_migs = self
            .migration_records
            .iter()
            .filter(|r| r.status == wcleaner_core::migration::RecordStatus::Active)
            .count();
        let total_migs = self.migration_records.len();

        let total_findings =
            cache_count + dup_groups + large_count + empty_count + reg_count + orphan_count;
        let has_checkup = self.overview_stats.is_some()
            || self.reg_scanned_once
            || !self.direct_results.is_empty()
            || !self.dup_groups.is_empty()
            || !self.large_results.is_empty()
            || !self.empty_results.is_empty();

        egui::ScrollArea::vertical()
            .id_salt("overview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // =============================================================
                // 1. Top KPI Row (4 balanced Fluent 2 summary cards)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        let gap = 10.0_f32;
                        let cols = 4usize;
                        let card_w = ((ui.available_width() - gap * (cols as f32 - 1.0))
                            / cols as f32)
                            .max(150.0);
                        let kpis = [
                            (
                                VecIcon::Shield,
                                pal.green,
                                if en { "Total Freed" } else { "累计已释放" },
                                format_bytes(total_freed),
                                if en {
                                    format!("{total_runs} clean runs")
                                } else {
                                    format!("共记录 {total_runs} 次清理")
                                },
                                (total_runs > 0) as u8 as f32,
                            ),
                            (
                                VecIcon::Folder,
                                pal.accent,
                                if en { "Disk Available" } else { "磁盘总可用空间" },
                                if agg_total > 0 {
                                    format_bytes(agg_free)
                                } else {
                                    "—".into()
                                },
                                if agg_total > 0 {
                                    format!(
                                        "{} · {} {:.0}%",
                                        format_bytes(agg_total),
                                        if en { "Used" } else { "已用" },
                                        agg_used_pct
                                    )
                                } else {
                                    String::new()
                                },
                                (agg_used_pct / 100.0).clamp(0.0, 1.0),
                            ),
                            (
                                VecIcon::Search,
                                if total_findings > 0 {
                                    pal.orange
                                } else {
                                    pal.green
                                },
                                if en { "Recorded Findings" } else { "待处理检测项" },
                                if has_checkup {
                                    format!("{total_findings}")
                                } else {
                                    "—".into()
                                },
                                if !has_checkup {
                                    if en {
                                        "Click Checkup to scan".into()
                                    } else {
                                        "点击右上角开始体检".into()
                                    }
                                } else if total_findings == 0 {
                                    if en {
                                        "All modules healthy".into()
                                    } else {
                                        "全部检测项健康".into()
                                    }
                                } else if en {
                                    format!("Cache {}", format_bytes(cache_bytes))
                                } else {
                                    format!("含缓存 {}", format_bytes(cache_bytes))
                                },
                                if total_findings > 0 { 1.0 } else { 0.0 },
                            ),
                            (
                                VecIcon::Wrench,
                                pal.purple,
                                if en { "System Tweaks" } else { "系统优化进度" },
                                format!("{tweak_applied} / {tweak_total}"),
                                if tweak_total > 0 {
                                    let pct = (tweak_applied as f32 / tweak_total as f32) * 100.0;
                                    if en {
                                        format!("{pct:.0}% applied")
                                    } else {
                                        format!("已优化 {pct:.0}%")
                                    }
                                } else {
                                    String::new()
                                },
                                if tweak_total > 0 {
                                    tweak_applied as f32 / tweak_total as f32
                                } else {
                                    0.0
                                },
                            ),
                        ];

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (icon, accent, title, value, sub, bar_ratio) in kpis {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(card_w, 84.0), Sense::hover());
                                ui.painter().rect(
                                    rect,
                                    Rounding::same(8.0),
                                    pal.bg_card,
                                    Stroke::new(1.0_f32, pal.border),
                                );
                                // Soft icon badge at top-right
                                let ic_bg = Rect::from_center_size(
                                    Pos2::new(rect.right() - 24.0, rect.top() + 24.0),
                                    Vec2::splat(28.0),
                                );
                                ui.painter().rect_filled(
                                    ic_bg,
                                    Rounding::same(6.0),
                                    Color32::from_rgba_unmultiplied(
                                        accent.r(),
                                        accent.g(),
                                        accent.b(),
                                        26,
                                    ),
                                );
                                draw_vec_icon(ui.painter(), ic_bg.shrink(6.0), icon, accent);

                                ui.painter().text(
                                    Pos2::new(rect.left() + 14.0, rect.top() + 20.0),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    egui::FontId::proportional(11.8),
                                    pal.text_muted,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.left() + 14.0, rect.top() + 45.0),
                                    egui::Align2::LEFT_CENTER,
                                    value,
                                    egui::FontId::proportional(20.0),
                                    pal.text_primary,
                                );
                                if !sub.is_empty() {
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 14.0, rect.bottom() - 16.0),
                                        egui::Align2::LEFT_CENTER,
                                        sub,
                                        egui::FontId::proportional(11.0),
                                        pal.text_secondary,
                                    );
                                }
                                // Thin accent progress strip along bottom edge
                                let strip_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 10.0, rect.bottom() - 4.0),
                                    Pos2::new(rect.right() - 10.0, rect.bottom() - 1.5),
                                );
                                ui.painter().rect_filled(
                                    strip_rect,
                                    Rounding::same(1.5),
                                    pal.border_light,
                                );
                                if bar_ratio > 0.01 {
                                    let fw = (strip_rect.width() * bar_ratio).max(6.0);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            strip_rect.left_top(),
                                            Vec2::new(fw, strip_rect.height()),
                                        ),
                                        Rounding::same(1.5),
                                        accent,
                                    );
                                }
                            }
                        });
                    });

                // =============================================================
                // 2. Charts Row: Module Breakdown Donut + Clean History Bars
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 6.0))
                    .show(ui, |ui| {
                        let gap = 10.0_f32;
                        let total_w = ui.available_width();
                        let left_w = (total_w * 0.52 - gap * 0.5).max(260.0);
                        let right_w = (total_w - left_w - gap).max(220.0);
                        let chart_card_h = 204.0_f32;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Card: Module Detection Donut Chart -----
                            egui::Frame::none()
                                .fill(pal.bg_card)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::same(14.0))
                                .show(ui, |ui| {
                                    ui.set_min_size(Vec2::new(left_w - 28.0, chart_card_h - 28.0));
                                    ui.set_max_size(Vec2::new(left_w - 28.0, chart_card_h - 28.0));
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "Module Findings Breakdown"
                                        } else {
                                            "各模块检测统计（点击图例跳转）"
                                        })
                                        .size(12.8)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    ui.add_space(6.0);

                                    let slices: Vec<(ActiveTab, &str, usize, Color32)> = vec![
                                        (
                                            ActiveTab::Cleaner,
                                            if en { "Cache" } else { "缓存清理" },
                                            cache_count,
                                            pal.accent,
                                        ),
                                        (
                                            ActiveTab::Duplicates,
                                            if en { "Duplicates" } else { "重复文件" },
                                            dup_groups,
                                            pal.purple,
                                        ),
                                        (
                                            ActiveTab::LargeFiles,
                                            if en { "Large Files" } else { "大文件" },
                                            large_count,
                                            pal.orange,
                                        ),
                                        (
                                            ActiveTab::EmptyFolders,
                                            if en { "Empty Dirs" } else { "空文件夹" },
                                            empty_count,
                                            pal.teal,
                                        ),
                                        (
                                            ActiveTab::Registry,
                                            if en { "Registry" } else { "注册表" },
                                            reg_count,
                                            pal.amber,
                                        ),
                                        (
                                            ActiveTab::Uninstall,
                                            if en { "Orphans" } else { "孤立残留" },
                                            orphan_count,
                                            pal.red,
                                        ),
                                    ];
                                    let sum_all: usize = slices.iter().map(|s| s.2).sum();

                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 16.0;
                                        let donut_sz = 142.0_f32;
                                        let (drect, dresp) = ui.allocate_exact_size(
                                            Vec2::splat(donut_sz),
                                            Sense::hover(),
                                        );
                                        let center = drect.center();
                                        let outer_r = donut_sz * 0.44;
                                        let inner_r = donut_sz * 0.28;

                                        if sum_all == 0 {
                                            draw_aa_arc(
                                                ui.painter(),
                                                center,
                                                inner_r,
                                                outer_r,
                                                0.0,
                                                TAU,
                                                pal.border_light,
                                            );
                                            ui.painter().text(
                                                Pos2::new(center.x, center.y - 7.0),
                                                egui::Align2::CENTER_CENTER,
                                                if has_checkup { "0" } else { "—" },
                                                egui::FontId::proportional(16.0),
                                                if has_checkup {
                                                    pal.green
                                                } else {
                                                    pal.text_muted
                                                },
                                            );
                                            ui.painter().text(
                                                Pos2::new(center.x, center.y + 11.0),
                                                egui::Align2::CENTER_CENTER,
                                                if has_checkup {
                                                    if en { "Healthy" } else { "全部健康" }
                                                } else if en {
                                                    "Unchecked"
                                                } else {
                                                    "待体检"
                                                },
                                                egui::FontId::proportional(10.5),
                                                pal.text_muted,
                                            );
                                        } else {
                                            let mut start = -std::f32::consts::FRAC_PI_2;
                                            let mut hovered_tip: Option<String> = None;
                                            let active_slices: Vec<_> =
                                                slices.iter().filter(|s| s.2 > 0).collect();
                                            let gap_rad = if active_slices.len() > 1 {
                                                0.025
                                            } else {
                                                0.0
                                            };
                                            for &&(tab, label, count, col) in &active_slices {
                                                let span = (count as f32 / sum_all as f32) * TAU;
                                                let end = start + (span - gap_rad).max(0.01);
                                                let mut r_out = outer_r;
                                                if let Some(m) = dresp.hover_pos() {
                                                    let dx = m.x - center.x;
                                                    let dy = m.y - center.y;
                                                    let dist = (dx * dx + dy * dy).sqrt();
                                                    if dist >= inner_r && dist <= outer_r + 6.0 {
                                                        let mut a =
                                                            dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
                                                        if a < 0.0 {
                                                            a += TAU;
                                                        }
                                                        let s0 = start + std::f32::consts::FRAC_PI_2;
                                                        let s1 = s0 + span;
                                                        if a >= s0 && a <= s1 {
                                                            r_out += 4.0;
                                                            let pct = count as f32 / sum_all as f32
                                                                * 100.0;
                                                            hovered_tip = Some(format!(
                                                                "{label}: {count} ({pct:.1}%)"
                                                            ));
                                                            if dresp.clicked() {
                                                                jump_to = Some(tab);
                                                            }
                                                        }
                                                    }
                                                }
                                                draw_aa_arc(
                                                    ui.painter(),
                                                    center,
                                                    inner_r,
                                                    r_out,
                                                    start,
                                                    end,
                                                    col,
                                                );
                                                start += span;
                                            }
                                            ui.painter().text(
                                                Pos2::new(center.x, center.y - 7.0),
                                                egui::Align2::CENTER_CENTER,
                                                format!("{sum_all}"),
                                                egui::FontId::proportional(17.0),
                                                pal.text_primary,
                                            );
                                            ui.painter().text(
                                                Pos2::new(center.x, center.y + 11.0),
                                                egui::Align2::CENTER_CENTER,
                                                if en { "Items" } else { "检测项" },
                                                egui::FontId::proportional(10.5),
                                                pal.text_muted,
                                            );
                                            if let Some(tip) = hovered_tip {
                                                dresp.on_hover_text(tip);
                                            }
                                        }

                                        // Right interactive legend
                                        ui.vertical(|ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            let lw = ui.available_width().max(110.0);
                                            for (tab, label, count, col) in slices {
                                                let (rr, rresp) = ui.allocate_exact_size(
                                                    Vec2::new(lw, 21.0),
                                                    Sense::click(),
                                                );
                                                if rresp.hovered() {
                                                    ui.painter().rect_filled(
                                                        rr,
                                                        Rounding::same(4.0),
                                                        pal.bg_row_hover,
                                                    );
                                                }
                                                let dot = Rect::from_center_size(
                                                    Pos2::new(rr.left() + 8.0, rr.center().y),
                                                    Vec2::splat(8.0),
                                                );
                                                ui.painter().rect_filled(
                                                    dot,
                                                    Rounding::same(2.0),
                                                    col,
                                                );
                                                ui.painter().text(
                                                    Pos2::new(rr.left() + 20.0, rr.center().y),
                                                    egui::Align2::LEFT_CENTER,
                                                    label,
                                                    egui::FontId::proportional(11.8),
                                                    pal.text_secondary,
                                                );
                                                let count_str = if count == 0 && !has_checkup {
                                                    "—".into()
                                                } else {
                                                    format!("{count}")
                                                };
                                                ui.painter().text(
                                                    Pos2::new(rr.right() - 6.0, rr.center().y),
                                                    egui::Align2::RIGHT_CENTER,
                                                    count_str,
                                                    egui::FontId::proportional(11.8),
                                                    if count > 0 {
                                                        pal.text_primary
                                                    } else {
                                                        pal.text_muted
                                                    },
                                                );
                                                if rresp.clicked() {
                                                    jump_to = Some(tab);
                                                }
                                            }
                                        });
                                    });
                                });

                            // --- Right Card: Clean History Bar Chart ---------
                            egui::Frame::none()
                                .fill(pal.bg_card)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::same(14.0))
                                .show(ui, |ui| {
                                    ui.set_min_size(Vec2::new(right_w - 28.0, chart_card_h - 28.0));
                                    ui.set_max_size(Vec2::new(right_w - 28.0, chart_card_h - 28.0));
                                    ui.label(
                                        egui::RichText::new(if en {
                                            "Clean History Trend (Last 10)"
                                        } else {
                                            "清理历史趋势（最近 10 次）"
                                        })
                                        .size(12.8)
                                        .strong()
                                        .color(pal.text_primary),
                                    );
                                    ui.add_space(6.0);

                                    let chart_w = ui.available_width().max(160.0);
                                    let chart_h = 138.0_f32;
                                    let (crect, cresp) = ui.allocate_exact_size(
                                        Vec2::new(chart_w, chart_h),
                                        Sense::hover(),
                                    );
                                    let base_y = crect.bottom() - 22.0;
                                    let plot_top = crect.top() + 12.0;
                                    let plot_h = (base_y - plot_top).max(40.0);

                                    // Horizontal guide lines
                                    for frac in [0.0_f32, 0.5, 1.0] {
                                        let y = base_y - plot_h * frac;
                                        ui.painter().line_segment(
                                            [
                                                Pos2::new(crect.left(), y),
                                                Pos2::new(crect.right(), y),
                                            ],
                                            Stroke::new(1.0_f32, pal.border_light),
                                        );
                                    }

                                    let hist = &self.settings.clean_history;
                                    let start_idx = hist.len().saturating_sub(10);
                                    let slice = &hist[start_idx..];

                                    if slice.is_empty() {
                                        ui.painter().text(
                                            crect.center(),
                                            egui::Align2::CENTER_CENTER,
                                            if en {
                                                "No cleanup records yet"
                                            } else {
                                                "暂无清理历史记录"
                                            },
                                            egui::FontId::proportional(12.0),
                                            pal.text_muted,
                                        );
                                    } else {
                                        let max_bytes = slice
                                            .iter()
                                            .map(|h| h.bytes_freed)
                                            .max()
                                            .unwrap_or(1)
                                            .max(1);
                                        let n = slice.len() as f32;
                                        let slot_w = crect.width() / n.max(1.0);
                                        let bar_w = (slot_w * 0.56).clamp(8.0, 32.0);
                                        let mut hover_tip: Option<String> = None;

                                        // Peak label
                                        ui.painter().text(
                                            Pos2::new(crect.left() + 2.0, plot_top - 7.0),
                                            egui::Align2::LEFT_CENTER,
                                            format_bytes(max_bytes),
                                            egui::FontId::proportional(10.0),
                                            pal.text_muted,
                                        );

                                        for (i, item) in slice.iter().enumerate() {
                                            let cx = crect.left() + slot_w * (i as f32 + 0.5);
                                            let ratio = (item.bytes_freed as f64
                                                / max_bytes as f64)
                                                as f32;
                                            let bh = (plot_h * ratio).max(4.0);
                                            let brect = Rect::from_min_max(
                                                Pos2::new(cx - bar_w * 0.5, base_y - bh),
                                                Pos2::new(cx + bar_w * 0.5, base_y),
                                            );
                                            let hovered = cresp
                                                .hover_pos()
                                                .is_some_and(|p| {
                                                    p.x >= cx - slot_w * 0.5
                                                        && p.x <= cx + slot_w * 0.5
                                                        && p.y >= plot_top
                                                        && p.y <= base_y
                                                });
                                            let fill = if hovered {
                                                pal.accent_hover
                                            } else {
                                                pal.accent
                                            };
                                            ui.painter().rect_filled(
                                                brect,
                                                Rounding {
                                                    nw: 3.0,
                                                    ne: 3.0,
                                                    sw: 0.0,
                                                    se: 0.0,
                                                },
                                                fill,
                                            );
                                            let date_lbl =
                                                item.timestamp.format("%m-%d").to_string();
                                            ui.painter().text(
                                                Pos2::new(cx, crect.bottom() - 10.0),
                                                egui::Align2::CENTER_CENTER,
                                                date_lbl,
                                                egui::FontId::proportional(9.8),
                                                pal.text_muted,
                                            );
                                            if hovered {
                                                hover_tip = Some(format!(
                                                    "{}\n{}: {}\n{}: {}",
                                                    item.timestamp.format("%Y-%m-%d %H:%M"),
                                                    if en { "Freed" } else { "释放空间" },
                                                    format_bytes(item.bytes_freed),
                                                    if en { "Items" } else { "清理项数" },
                                                    item.items_removed
                                                ));
                                            }
                                        }
                                        if let Some(tip) = hover_tip {
                                            cresp.on_hover_text(tip);
                                        }
                                    }
                                });
                        });
                    });

                // =============================================================
                // 3. Drive Space Cards (linked directly to Disk Analyzer)
                // =============================================================
                if !drive_metrics.is_empty() {
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 6.0))
                        .show(ui, |ui| {
                            egui::Frame::none()
                                .fill(pal.bg_card)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(8.0))
                                .inner_margin(Margin::symmetric(14.0, 12.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            egui::RichText::new(if en {
                                                "Disk Space (click any drive to analyze)"
                                            } else {
                                                "磁盘空间（点击任意盘符直达磁盘分析）"
                                            })
                                            .size(12.8)
                                            .strong()
                                            .color(pal.text_primary),
                                        );
                                    });
                                    ui.add_space(8.0);
                                    let cols = drive_metrics.len().clamp(1, 3);
                                    let gap = 10.0_f32;
                                    let card_w = ((ui.available_width()
                                        - gap * (cols as f32 - 1.0))
                                        / cols as f32)
                                        .max(180.0);
                                    for chunk in drive_metrics.chunks(cols) {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = gap;
                                            for (drv, free, total) in chunk {
                                                let used = total.saturating_sub(*free);
                                                let ratio =
                                                    (used as f64 / (*total).max(1) as f64) as f32;
                                                let drv_name = drv.to_string_lossy().to_string();
                                                let bar_color = if ratio > 0.88 {
                                                    pal.red
                                                } else if ratio > 0.72 {
                                                    pal.orange
                                                } else {
                                                    pal.accent
                                                };
                                                let (rect, resp) = ui.allocate_exact_size(
                                                    Vec2::new(card_w, 72.0),
                                                    Sense::click(),
                                                );
                                                let bg = if resp.hovered() {
                                                    pal.bg_row_hover
                                                } else {
                                                    pal.bg_surface
                                                };
                                                ui.painter().rect(
                                                    rect,
                                                    Rounding::same(6.0),
                                                    bg,
                                                    Stroke::new(
                                                        1.0_f32,
                                                        if resp.hovered() {
                                                            pal.accent_border
                                                        } else {
                                                            pal.border_light
                                                        },
                                                    ),
                                                );
                                                // Top line: Drive name + pct + action hint
                                                ui.painter().text(
                                                    Pos2::new(rect.left() + 12.0, rect.top() + 19.0),
                                                    egui::Align2::LEFT_CENTER,
                                                    &drv_name,
                                                    egui::FontId::proportional(14.0),
                                                    pal.text_primary,
                                                );
                                                ui.painter().text(
                                                    Pos2::new(
                                                        rect.right() - 12.0,
                                                        rect.top() + 19.0,
                                                    ),
                                                    egui::Align2::RIGHT_CENTER,
                                                    if resp.hovered() {
                                                        if en {
                                                            "Analyze ›".to_string()
                                                        } else {
                                                            "分析此盘 ›".to_string()
                                                        }
                                                    } else {
                                                        format!("{:.1}%", ratio * 100.0)
                                                    },
                                                    egui::FontId::proportional(11.6),
                                                    if resp.hovered() {
                                                        pal.accent
                                                    } else {
                                                        bar_color
                                                    },
                                                );
                                                // Middle progress bar
                                                let bar = Rect::from_min_max(
                                                    Pos2::new(
                                                        rect.left() + 12.0,
                                                        rect.top() + 36.0,
                                                    ),
                                                    Pos2::new(
                                                        rect.right() - 12.0,
                                                        rect.top() + 44.0,
                                                    ),
                                                );
                                                ui.painter().rect_filled(
                                                    bar,
                                                    Rounding::same(4.0),
                                                    pal.border_light,
                                                );
                                                let fw = (bar.width() * ratio).max(4.0);
                                                ui.painter().rect_filled(
                                                    Rect::from_min_size(
                                                        bar.left_top(),
                                                        Vec2::new(fw, bar.height()),
                                                    ),
                                                    Rounding::same(4.0),
                                                    bar_color,
                                                );
                                                // Bottom detail line
                                                ui.painter().text(
                                                    Pos2::new(
                                                        rect.left() + 12.0,
                                                        rect.bottom() - 13.0,
                                                    ),
                                                    egui::Align2::LEFT_CENTER,
                                                    if en {
                                                        format!(
                                                            "Used {} · Free {}",
                                                            format_bytes(used),
                                                            format_bytes(*free)
                                                        )
                                                    } else {
                                                        format!(
                                                            "已用 {} · 可用 {}",
                                                            format_bytes(used),
                                                            format_bytes(*free)
                                                        )
                                                    },
                                                    egui::FontId::proportional(10.8),
                                                    pal.text_muted,
                                                );
                                                ui.painter().text(
                                                    Pos2::new(
                                                        rect.right() - 12.0,
                                                        rect.bottom() - 13.0,
                                                    ),
                                                    egui::Align2::RIGHT_CENTER,
                                                    format_bytes(*total),
                                                    egui::FontId::proportional(10.8),
                                                    pal.text_secondary,
                                                );
                                                if resp.clicked() {
                                                    analyze_drive = Some(drv.clone());
                                                }
                                            }
                                        });
                                        ui.add_space(6.0);
                                    }
                                });
                        });
                }

                // =============================================================
                // 4. Module Records & Jump Buttons (read-only on Home)
                // =============================================================
                let modules: Vec<(ActiveTab, VecIcon, Color32, &str, String, &str)> = vec![
                    (
                        ActiveTab::Cleaner,
                        VecIcon::Shield,
                        pal.accent,
                        if en { "Cache Cleaner" } else { "缓存清理" },
                        if cache_count > 0 {
                            format!("{cache_count} · {}", format_bytes(cache_bytes))
                        } else if self.overview_stats.is_some() {
                            if en { "Clean".into() } else { "已清理".into() }
                        } else {
                            if en { "Not scanned".into() } else { "待检测".into() }
                        },
                        if en { "Open" } else { "前往清理" },
                    ),
                    (
                        ActiveTab::Duplicates,
                        VecIcon::Layers,
                        pal.purple,
                        if en { "Duplicates" } else { "重复文件" },
                        if dup_groups > 0 {
                            format!("{dup_groups} · {}", format_bytes(dup_bytes))
                        } else {
                            if en { "Not scanned".into() } else { "待扫描".into() }
                        },
                        if en { "Open" } else { "前往查找" },
                    ),
                    (
                        ActiveTab::LargeFiles,
                        VecIcon::Search,
                        pal.orange,
                        if en { "Large Files" } else { "大文件查找" },
                        if large_count > 0 {
                            format!("{large_count} · {}", format_bytes(large_bytes))
                        } else {
                            if en { "Not scanned".into() } else { "待扫描".into() }
                        },
                        if en { "Open" } else { "前往查找" },
                    ),
                    (
                        ActiveTab::EmptyFolders,
                        VecIcon::Trash,
                        pal.teal,
                        if en { "Empty Folders" } else { "空文件夹清理" },
                        if empty_count > 0 {
                            if en {
                                format!("{empty_count} folders")
                            } else {
                                format!("发现 {empty_count} 个")
                            }
                        } else {
                            if en { "Not scanned".into() } else { "待扫描".into() }
                        },
                        if en { "Open" } else { "前往清理" },
                    ),
                    (
                        ActiveTab::Uninstall,
                        VecIcon::AppRemove,
                        pal.red,
                        if en { "Uninstall & Orphans" } else { "软件卸载与残留" },
                        if orphan_count > 0 || self.uninstall_loaded {
                            if en {
                                format!("{installed_apps_count} apps · {orphan_count} orphans")
                            } else {
                                format!("{installed_apps_count} 款软件 · {orphan_count} 项残留")
                            }
                        } else {
                            if en { "Ready".into() } else { "待检测".into() }
                        },
                        if en { "Open" } else { "前往管理" },
                    ),
                    (
                        ActiveTab::Registry,
                        VecIcon::FileDoc,
                        pal.amber,
                        if en { "Registry Cleaner" } else { "注册表清理" },
                        if reg_count > 0 {
                            if en {
                                format!("{reg_count} issues")
                            } else {
                                format!("发现 {reg_count} 项问题")
                            }
                        } else if has_checkup {
                            if en { "Healthy".into() } else { "健康".into() }
                        } else {
                            if en { "Not scanned".into() } else { "待检测".into() }
                        },
                        if en { "Open" } else { "前往清理" },
                    ),
                    (
                        ActiveTab::Tweaks,
                        VecIcon::Wrench,
                        pal.accent,
                        if en { "System Tweaks" } else { "系统优化" },
                        if en {
                            format!("{tweak_applied}/{tweak_total} applied")
                        } else {
                            format!("已优化 {tweak_applied}/{tweak_total} 项")
                        },
                        if en { "Open" } else { "前往调整" },
                    ),
                    (
                        ActiveTab::Migration,
                        VecIcon::Export,
                        pal.green,
                        if en { "Migration" } else { "目录迁移" },
                        if en {
                            format!("{active_migs} active · {total_migs} history")
                        } else {
                            format!("生效 {active_migs} 项 · 历史 {total_migs} 项")
                        },
                        if en { "Open" } else { "前往迁移" },
                    ),
                ];

                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 6.0))
                    .show(ui, |ui| {
                        let cols = 2usize;
                        let gap = 10.0_f32;
                        let card_w = ((ui.available_width() - gap) / cols as f32).max(200.0);
                        for chunk in modules.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for (tab, icon, col, label, status_text, btn_lbl) in chunk {
                                    let (rect, _) = ui.allocate_exact_size(
                                        Vec2::new(card_w, 58.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().rect(
                                        rect,
                                        Rounding::same(8.0),
                                        pal.bg_card,
                                        Stroke::new(1.0_f32, pal.border),
                                    );
                                    let ic_bg = Rect::from_center_size(
                                        Pos2::new(rect.left() + 28.0, rect.center().y),
                                        Vec2::splat(32.0),
                                    );
                                    ui.painter().rect_filled(
                                        ic_bg,
                                        Rounding::same(6.0),
                                        Color32::from_rgba_unmultiplied(
                                            col.r(),
                                            col.g(),
                                            col.b(),
                                            26,
                                        ),
                                    );
                                    draw_vec_icon(ui.painter(), ic_bg.shrink(7.0), *icon, *col);

                                    ui.painter().text(
                                        Pos2::new(rect.left() + 54.0, rect.center().y - 8.5),
                                        egui::Align2::LEFT_CENTER,
                                        *label,
                                        egui::FontId::proportional(13.0),
                                        pal.text_primary,
                                    );
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 54.0, rect.center().y + 9.0),
                                        egui::Align2::LEFT_CENTER,
                                        status_text,
                                        egui::FontId::proportional(11.4),
                                        pal.text_muted,
                                    );

                                    let btn_area = Rect::from_min_max(
                                        Pos2::new(rect.right() - 102.0, rect.top()),
                                        Pos2::new(rect.right() - 12.0, rect.bottom()),
                                    );
                                    let mut bui = ui.new_child(
                                        egui::UiBuilder::new()
                                            .max_rect(btn_area)
                                            .layout(egui::Layout::right_to_left(
                                                egui::Align::Center,
                                            )),
                                    );
                                    if compact_pill_button(&mut bui, pal, btn_lbl, false).clicked() {
                                        jump_to = Some(*tab);
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    });
                ui.add_space(8.0);
            });

        if let Some(drv) = analyze_drive {
            self.disk_target = drv;
            self.disk_nav_path.clear();
            self.tab = ActiveTab::Disk;
            self.last_main_tab = ActiveTab::Disk;
            self.toast = None;
            self.search_query.clear();
            if !self.busy {
                self.start_analyze_disk();
            }
        } else if let Some(t) = jump_to {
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
