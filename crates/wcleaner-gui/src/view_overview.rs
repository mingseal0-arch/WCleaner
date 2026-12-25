// Overview / Home Dashboard — clean, read-only Fluent 2 records dashboard.
// Strictly no cleaning or checkup execution buttons: displays historical
// clean metrics, module detection donut chart (clickable legend jumps to each
// module), clean-history bar chart, and drive space cards linked to Disk
// Analyzer.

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
    pub(crate) fn render_overview_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut jump_to: Option<ActiveTab> = None;
        let mut analyze_drive: Option<PathBuf> = None;

        // --- Aggregate live recorded metrics ---------------------------------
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

        let live_orphan_count = self
            .orphan_scan
            .as_ref()
            .map(|s| s.items.len())
            .unwrap_or_else(|| self.overview_stats.map(|s| s.3).unwrap_or(0));
        let (cache_count, reg_count, orphan_count) =
            if let Some((cc, _cb, rc, _oc)) = self.overview_stats {
                let live_rc = if !self.reg_issues.is_empty() || self.reg_scanned_once {
                    self.reg_issues.len()
                } else {
                    rc
                };
                (cc, live_rc, live_orphan_count)
            } else {
                (
                    self.direct_results.len(),
                    self.reg_issues.len(),
                    live_orphan_count,
                )
            };

        let dup_groups = self.dup_groups.len();
        let large_count = self.large_results.len();
        let empty_count = self.empty_results.len();

        let has_records = self.overview_stats.is_some()
            || self.reg_scanned_once
            || self.orphan_scan.is_some()
            || !self.direct_results.is_empty()
            || !self.dup_groups.is_empty()
            || !self.large_results.is_empty()
            || !self.empty_results.is_empty();

        // Compute outer content width consistently with 16px side margins so
        // no card ever clips against the right window edge.
        let panel_w = (ui.available_width() - 32.0 - 2.0).max(320.0);

        egui::ScrollArea::vertical()
            .id_salt("overview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // =============================================================
                // 1. Top KPI Row (2 clean balanced summary cards)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        let gap = 12.0_f32;
                        let card_w = ((panel_w - gap) * 0.5).max(150.0);
                        let kpis = [
                            (
                                VecIcon::Shield,
                                pal.green,
                                if en { "Total Freed" } else { "累计已释放" },
                                format_bytes(total_freed),
                                if en {
                                    format!("{total_runs} clean runs recorded")
                                } else {
                                    format!("共记录 {total_runs} 次清理")
                                },
                                if total_runs > 0 { 1.0 } else { 0.0 },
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
                        ];

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;
                            for (icon, accent, title, value, sub, bar_ratio) in kpis {
                                let (rect, _) =
                                    ui.allocate_exact_size(Vec2::new(card_w, 88.0), Sense::hover());
                                ui.painter().rect(
                                    rect,
                                    Rounding::same(8.0),
                                    pal.bg_card,
                                    Stroke::new(1.0_f32, pal.border),
                                );
                                let ic_bg = Rect::from_center_size(
                                    Pos2::new(rect.right() - 28.0, rect.top() + 28.0),
                                    Vec2::splat(32.0),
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
                                draw_vec_icon(ui.painter(), ic_bg.shrink(7.0), icon, accent);

                                ui.painter().text(
                                    Pos2::new(rect.left() + 16.0, rect.top() + 21.0),
                                    egui::Align2::LEFT_CENTER,
                                    title,
                                    egui::FontId::proportional(12.2),
                                    pal.text_muted,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.left() + 16.0, rect.top() + 47.0),
                                    egui::Align2::LEFT_CENTER,
                                    value,
                                    egui::FontId::proportional(21.0),
                                    pal.text_primary,
                                );
                                if !sub.is_empty() {
                                    ui.painter().text(
                                        Pos2::new(rect.left() + 16.0, rect.bottom() - 17.0),
                                        egui::Align2::LEFT_CENTER,
                                        sub,
                                        egui::FontId::proportional(11.4),
                                        pal.text_secondary,
                                    );
                                }
                                let strip_rect = Rect::from_min_max(
                                    Pos2::new(rect.left() + 12.0, rect.bottom() - 4.0),
                                    Pos2::new(rect.right() - 12.0, rect.bottom() - 1.5),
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
                // 2. Charts Row: Module Detection Donut + Clean History Bars
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 6.0))
                    .show(ui, |ui| {
                        let gap = 12.0_f32;
                        let card_outer_w = ((panel_w - gap) * 0.5).max(200.0);
                        let card_outer_h = 228.0_f32;
                        let pad = 16.0_f32;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Card: Module Detection Donut Chart -----
                            let (left_rect, _) = ui.allocate_exact_size(
                                Vec2::new(card_outer_w, card_outer_h),
                                Sense::hover(),
                            );
                            ui.painter().rect(
                                left_rect,
                                Rounding::same(8.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(left_rect.left() + pad, left_rect.top() + 20.0),
                                egui::Align2::LEFT_CENTER,
                                if en {
                                    "Module Records (click to open)"
                                } else {
                                    "各模块检测统计（点击跳转）"
                                },
                                egui::FontId::proportional(13.0),
                                pal.text_primary,
                            );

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

                            let donut_sz = 148.0_f32.min(card_outer_w * 0.42);
                            let donut_rect = Rect::from_center_size(
                                Pos2::new(
                                    left_rect.left() + pad + donut_sz * 0.5,
                                    left_rect.top() + 44.0 + (card_outer_h - 56.0) * 0.5,
                                ),
                                Vec2::splat(donut_sz),
                            );
                            let dresp = ui.interact(
                                donut_rect,
                                ui.id().with("overview_donut"),
                                Sense::click(),
                            );
                            let center = donut_rect.center();
                            let outer_r = donut_sz * 0.45;
                            let inner_r = donut_sz * 0.29;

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
                                    if has_records { "0" } else { "—" },
                                    egui::FontId::proportional(16.0),
                                    if has_records {
                                        pal.green
                                    } else {
                                        pal.text_muted
                                    },
                                );
                                ui.painter().text(
                                    Pos2::new(center.x, center.y + 11.0),
                                    egui::Align2::CENTER_CENTER,
                                    if has_records {
                                        if en { "Healthy" } else { "无记录项" }
                                    } else if en {
                                        "No data"
                                    } else {
                                        "暂无记录"
                                    },
                                    egui::FontId::proportional(10.5),
                                    pal.text_muted,
                                );
                            } else {
                                let mut start = -std::f32::consts::FRAC_PI_2;
                                let mut hovered_tip: Option<String> = None;
                                let active_slices: Vec<_> =
                                    slices.iter().filter(|s| s.2 > 0).collect();
                                let gap_rad = if active_slices.len() > 1 { 0.025 } else { 0.0 };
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
                                                let pct = count as f32 / sum_all as f32 * 100.0;
                                                hovered_tip =
                                                    Some(format!("{label}: {count} ({pct:.1}%)"));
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
                                    if en { "Items" } else { "记录项" },
                                    egui::FontId::proportional(10.5),
                                    pal.text_muted,
                                );
                                if let Some(tip) = hovered_tip {
                                    dresp.on_hover_text(tip);
                                }
                            }

                            // Legend positioned strictly inside the right half of left_rect
                            let leg_left = donut_rect.right() + 18.0;
                            let leg_right = left_rect.right() - pad;
                            let leg_top = left_rect.top() + 48.0;
                            let row_h = 26.0_f32;
                            for (idx, (tab, label, count, col)) in slices.into_iter().enumerate() {
                                let rr = Rect::from_min_max(
                                    Pos2::new(leg_left, leg_top + idx as f32 * row_h),
                                    Pos2::new(leg_right.max(leg_left + 80.0), leg_top + (idx as f32 + 1.0) * row_h - 3.0),
                                );
                                let rresp = ui.interact(
                                    rr,
                                    ui.id().with(("overview_legend", idx)),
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
                                ui.painter().rect_filled(dot, Rounding::same(2.0), col);
                                ui.painter().text(
                                    Pos2::new(rr.left() + 20.0, rr.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    label,
                                    egui::FontId::proportional(12.0),
                                    pal.text_secondary,
                                );
                                let count_str = if count == 0 && !has_records {
                                    "—".into()
                                } else {
                                    format!("{count}")
                                };
                                ui.painter().text(
                                    Pos2::new(rr.right() - 8.0, rr.center().y),
                                    egui::Align2::RIGHT_CENTER,
                                    count_str,
                                    egui::FontId::proportional(12.0),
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

                            // --- Right Card: Clean History Bar Chart ---------
                            let (right_rect, _) = ui.allocate_exact_size(
                                Vec2::new(card_outer_w, card_outer_h),
                                Sense::hover(),
                            );
                            ui.painter().rect(
                                right_rect,
                                Rounding::same(8.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 20.0),
                                egui::Align2::LEFT_CENTER,
                                if en {
                                    "Clean History Trend (Last 10)"
                                } else {
                                    "清理历史趋势（最近 10 次）"
                                },
                                egui::FontId::proportional(13.0),
                                pal.text_primary,
                            );

                            let crect = Rect::from_min_max(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 48.0),
                                Pos2::new(right_rect.right() - pad, right_rect.bottom() - 16.0),
                            );
                            let cresp = ui.interact(
                                crect,
                                ui.id().with("overview_hist_chart"),
                                Sense::hover(),
                            );
                            let base_y = crect.bottom() - 22.0;
                            let plot_top = crect.top() + 14.0;
                            let plot_h = (base_y - plot_top).max(40.0);

                            for frac in [0.0_f32, 0.5, 1.0] {
                                let y = base_y - plot_h * frac;
                                ui.painter().line_segment(
                                    [Pos2::new(crect.left(), y), Pos2::new(crect.right(), y)],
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
                                let bar_w = (slot_w * 0.56).clamp(8.0, 28.0);
                                let mut hover_tip: Option<String> = None;

                                ui.painter().text(
                                    Pos2::new(crect.left(), plot_top - 8.0),
                                    egui::Align2::LEFT_CENTER,
                                    format_bytes(max_bytes),
                                    egui::FontId::proportional(10.5),
                                    pal.text_muted,
                                );

                                // Skip alternate x-axis labels if narrow so dates never overlap
                                let label_step = if slot_w >= 36.0 { 1 } else { 2 };

                                for (i, item) in slice.iter().enumerate() {
                                    let cx = crect.left() + slot_w * (i as f32 + 0.5);
                                    let ratio =
                                        (item.bytes_freed as f64 / max_bytes as f64) as f32;
                                    let bh = (plot_h * ratio).max(4.0);
                                    let brect = Rect::from_min_max(
                                        Pos2::new(cx - bar_w * 0.5, base_y - bh),
                                        Pos2::new(cx + bar_w * 0.5, base_y),
                                    );
                                    let hovered = cresp.hover_pos().is_some_and(|p| {
                                        p.x >= cx - slot_w * 0.5
                                            && p.x <= cx + slot_w * 0.5
                                            && p.y >= plot_top
                                            && p.y <= base_y
                                    });
                                    ui.painter().rect_filled(
                                        brect,
                                        Rounding {
                                            nw: 3.0,
                                            ne: 3.0,
                                            sw: 0.0,
                                            se: 0.0,
                                        },
                                        if hovered {
                                            pal.accent_hover
                                        } else {
                                            pal.accent
                                        },
                                    );
                                    if i % label_step == 0 || i + 1 == slice.len() {
                                        let date_lbl = item.timestamp.format("%m-%d").to_string();
                                        ui.painter().text(
                                            Pos2::new(cx, crect.bottom() - 10.0),
                                            egui::Align2::CENTER_CENTER,
                                            date_lbl,
                                            egui::FontId::proportional(10.0),
                                            pal.text_muted,
                                        );
                                    }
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

                // =============================================================
                // 3. Drive Space Cards (strictly fit inside panel_w; click -> Disk)
                // =============================================================
                if !drive_metrics.is_empty() {
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 6.0))
                        .show(ui, |ui| {
                            let pad = 16.0_f32;
                            let cols = drive_metrics.len().clamp(1, 3);
                            let rows = (drive_metrics.len() + cols - 1) / cols;
                            let gap = 10.0_f32;
                            let row_h = 74.0_f32;
                            let outer_h = 44.0 + rows as f32 * row_h + (rows.saturating_sub(1)) as f32 * gap + pad;

                            let (outer_rect, _) = ui.allocate_exact_size(
                                Vec2::new(panel_w, outer_h),
                                Sense::hover(),
                            );
                            ui.painter().rect(
                                outer_rect,
                                Rounding::same(8.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(outer_rect.left() + pad, outer_rect.top() + 22.0),
                                egui::Align2::LEFT_CENTER,
                                if en {
                                    "Disk Space (click any drive to analyze)"
                                } else {
                                    "磁盘空间（点击任意盘符直达磁盘分析）"
                                },
                                egui::FontId::proportional(13.0),
                                pal.text_primary,
                            );

                            let inner_w = outer_rect.width() - pad * 2.0;
                            let card_w = (inner_w - gap * (cols as f32 - 1.0)) / cols as f32;

                            for (idx, (drv, free, total)) in drive_metrics.iter().enumerate() {
                                let r = idx / cols;
                                let c = idx % cols;
                                let x0 = outer_rect.left() + pad + c as f32 * (card_w + gap);
                                let y0 = outer_rect.top() + 44.0 + r as f32 * (row_h + gap);
                                let rect = Rect::from_min_size(Pos2::new(x0, y0), Vec2::new(card_w, row_h));
                                let resp = ui.interact(
                                    rect,
                                    ui.id().with(("overview_drive", idx)),
                                    Sense::click(),
                                );

                                let used = total.saturating_sub(*free);
                                let ratio = (used as f64 / (*total).max(1) as f64) as f32;
                                let drv_name = drv.to_string_lossy().to_string();
                                let bar_color = if ratio > 0.88 {
                                    pal.red
                                } else if ratio > 0.72 {
                                    pal.orange
                                } else {
                                    pal.accent
                                };

                                ui.painter().rect(
                                    rect,
                                    Rounding::same(6.0),
                                    if resp.hovered() {
                                        pal.bg_row_hover
                                    } else {
                                        pal.bg_surface
                                    },
                                    Stroke::new(
                                        1.0_f32,
                                        if resp.hovered() {
                                            pal.accent_border
                                        } else {
                                            pal.border_light
                                        },
                                    ),
                                );
                                ui.painter().text(
                                    Pos2::new(rect.left() + 12.0, rect.top() + 19.0),
                                    egui::Align2::LEFT_CENTER,
                                    &drv_name,
                                    egui::FontId::proportional(14.0),
                                    pal.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.right() - 12.0, rect.top() + 19.0),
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
                                let bar = Rect::from_min_max(
                                    Pos2::new(rect.left() + 12.0, rect.top() + 36.0),
                                    Pos2::new(rect.right() - 12.0, rect.top() + 44.0),
                                );
                                ui.painter().rect_filled(bar, Rounding::same(4.0), pal.border_light);
                                let fw = (bar.width() * ratio).max(4.0);
                                ui.painter().rect_filled(
                                    Rect::from_min_size(bar.left_top(), Vec2::new(fw, bar.height())),
                                    Rounding::same(4.0),
                                    bar_color,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.left() + 12.0, rect.bottom() - 13.0),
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
                                    egui::FontId::proportional(10.6),
                                    pal.text_muted,
                                );
                                ui.painter().text(
                                    Pos2::new(rect.right() - 12.0, rect.bottom() - 13.0),
                                    egui::Align2::RIGHT_CENTER,
                                    format_bytes(*total),
                                    egui::FontId::proportional(10.6),
                                    pal.text_secondary,
                                );
                                let tip = if en {
                                    format!(
                                        "{drv_name}\nUsed: {}\nFree: {}\nTotal: {} ({:.1}%)",
                                        format_bytes(used),
                                        format_bytes(*free),
                                        format_bytes(*total),
                                        ratio * 100.0
                                    )
                                } else {
                                    format!(
                                        "{drv_name}\n已用：{}\n可用：{}\n总容量：{}（已用 {:.1}%）",
                                        format_bytes(used),
                                        format_bytes(*free),
                                        format_bytes(*total),
                                        ratio * 100.0
                                    )
                                };
                                if resp.on_hover_text(tip).clicked() {
                                    analyze_drive = Some(drv.clone());
                                }
                            }
                        });
                }
                ui.add_space(10.0);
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
