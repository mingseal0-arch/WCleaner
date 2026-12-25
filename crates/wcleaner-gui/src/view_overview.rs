// Overview / Home Dashboard — polished, read-only Fluent 2 visual dashboard.
// Uses tinted hero stat cards with sparkline/stacked bar, anti-aliased donut +
// horizontal breakdown bars, clean-history bar chart with average line, and
// circular ring-gauge drive cards linked straight to Disk Analyzer.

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

fn tint(base: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
}

impl WCleanerApp {
    pub(crate) fn render_overview_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let en = matches!(lang, Lang::EnUs);
        let mut jump_to: Option<ActiveTab> = None;
        let mut analyze_drive: Option<PathBuf> = None;

        let hist = &self.settings.clean_history;
        let total_freed: u64 = hist.iter().map(|h| h.bytes_freed).sum();
        let total_runs = hist.len();
        let last_date = hist
            .last()
            .map(|h| h.timestamp.format("%Y-%m-%d").to_string())
            .unwrap_or_else(|| if en { "None".into() } else { "暂无".into() });

        let drives = self.disk_drives.clone();
        let drive_metrics: Vec<(PathBuf, u64, u64)> = drives
            .iter()
            .filter_map(|d| drive_free_total(d).map(|(free, total)| (d.clone(), free, total)))
            .collect();
        let agg_free: u64 = drive_metrics.iter().map(|(_, f, _)| *f).sum();
        let agg_total: u64 = drive_metrics.iter().map(|(_, _, t)| *t).sum();
        let agg_used = agg_total.saturating_sub(agg_free);
        let agg_used_pct = if agg_total > 0 {
            (agg_used as f64 / agg_total as f64 * 100.0) as f32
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

        let panel_w = (ui.available_width() - 32.0 - 2.0).max(360.0);
        let drive_cols = drive_metrics.len().clamp(1, 3);
        let drive_rows = if drive_metrics.is_empty() {
            0
        } else {
            (drive_metrics.len() + drive_cols - 1) / drive_cols
        };
        let drive_row_h = 92.0_f32;
        let drive_gap = 12.0_f32;
        let hero_h = 128.0_f32;
        let avail_h = ui.available_height();
        let drive_block_h = if drive_rows > 0 {
            46.0 + drive_rows as f32 * drive_row_h + (drive_rows.saturating_sub(1)) as f32 * drive_gap + 16.0
        } else {
            0.0
        };
        // Dynamically size chart row so the dashboard fills the window harmoniously.
        let chart_h = (avail_h - hero_h - drive_block_h - 68.0).clamp(248.0, 340.0);

        egui::ScrollArea::vertical()
            .id_salt("overview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(10.0);

                // =============================================================
                // 1. Hero KPI Row (2 tinted Fluent 2 accent cards)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        let gap = 14.0_f32;
                        let card_w = ((panel_w - gap) * 0.5).max(180.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Hero: Total Freed + Mini Sparkline -----
                            let (lr, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::hover());
                            ui.painter().rect(
                                lr,
                                Rounding::same(10.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            // Soft tinted left accent strip & ambient top-right glow
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(lr.left(), lr.top() + 14.0),
                                    Vec2::new(4.0, lr.height() - 28.0),
                                ),
                                Rounding::same(2.0),
                                pal.green,
                            );
                            let icon_box = Rect::from_center_size(
                                Pos2::new(lr.left() + 34.0, lr.top() + 30.0),
                                Vec2::splat(30.0),
                            );
                            ui.painter().rect_filled(
                                icon_box,
                                Rounding::same(8.0),
                                tint(pal.green, if pal.dark { 45 } else { 26 }),
                            );
                            draw_vec_icon(ui.painter(), icon_box.shrink(7.0), VecIcon::Shield, pal.green);

                            ui.painter().text(
                                Pos2::new(lr.left() + 58.0, lr.top() + 30.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Total Space Freed" } else { "累计已释放空间" },
                                egui::FontId::proportional(13.0),
                                pal.text_secondary,
                            );
                            // Run count pill top-right
                            let pill_txt = if en {
                                format!("{total_runs} runs")
                            } else {
                                format!("共 {total_runs} 次")
                            };
                            let pgal = ui.painter().layout_no_wrap(
                                pill_txt,
                                egui::FontId::proportional(11.0),
                                pal.green,
                            );
                            let pill_rect = Rect::from_min_size(
                                Pos2::new(lr.right() - pgal.size().x - 32.0, lr.top() + 19.0),
                                Vec2::new(pgal.size().x + 16.0, 22.0),
                            );
                            ui.painter().rect_filled(
                                pill_rect,
                                Rounding::same(11.0),
                                tint(pal.green, if pal.dark { 45 } else { 24 }),
                            );
                            ui.painter().galley(
                                Pos2::new(
                                    pill_rect.center().x - pgal.size().x * 0.5,
                                    pill_rect.center().y - pgal.size().y * 0.5,
                                ),
                                pgal,
                                pal.green,
                            );

                            ui.painter().text(
                                Pos2::new(lr.left() + 20.0, lr.top() + 72.0),
                                egui::Align2::LEFT_CENTER,
                                format_bytes(total_freed),
                                egui::FontId::proportional(28.0),
                                pal.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(lr.left() + 20.0, lr.bottom() - 20.0),
                                egui::Align2::LEFT_CENTER,
                                if en {
                                    format!("Last cleanup: {last_date}")
                                } else {
                                    format!("最近清理：{last_date}")
                                },
                                egui::FontId::proportional(11.4),
                                pal.text_muted,
                            );

                            // Mini sparkline on right side of hero card
                            let spark_rect = Rect::from_min_max(
                                Pos2::new((lr.right() - 150.0).max(lr.center().x + 20.0), lr.top() + 58.0),
                                Pos2::new(lr.right() - 18.0, lr.bottom() - 22.0),
                            );
                            if hist.len() >= 2 && spark_rect.width() > 40.0 {
                                let s0 = hist.len().saturating_sub(10);
                                let slice = &hist[s0..];
                                let max_b = slice
                                    .iter()
                                    .map(|h| h.bytes_freed)
                                    .max()
                                    .unwrap_or(1)
                                    .max(1) as f32;
                                let step_x = spark_rect.width() / (slice.len() - 1).max(1) as f32;
                                let pts: Vec<Pos2> = slice
                                    .iter()
                                    .enumerate()
                                    .map(|(i, h)| {
                                        let y = spark_rect.bottom()
                                            - (h.bytes_freed as f32 / max_b) * spark_rect.height();
                                        Pos2::new(spark_rect.left() + i as f32 * step_x, y)
                                    })
                                    .collect();
                                ui.painter().add(egui::Shape::line(
                                    pts.clone(),
                                    Stroke::new(2.0_f32, pal.green),
                                ));
                                if let Some(&last_pt) = pts.last() {
                                    ui.painter().circle_filled(last_pt, 3.5, pal.green);
                                }
                            }

                            // --- Right Hero: Disk Free + Stacked Capacity Bar -
                            let (rr, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::hover());
                            ui.painter().rect(
                                rr,
                                Rounding::same(10.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().rect_filled(
                                Rect::from_min_size(
                                    Pos2::new(rr.left(), rr.top() + 14.0),
                                    Vec2::new(4.0, rr.height() - 28.0),
                                ),
                                Rounding::same(2.0),
                                pal.accent,
                            );
                            let ic2 = Rect::from_center_size(
                                Pos2::new(rr.left() + 34.0, rr.top() + 30.0),
                                Vec2::splat(30.0),
                            );
                            ui.painter().rect_filled(
                                ic2,
                                Rounding::same(8.0),
                                tint(pal.accent, if pal.dark { 45 } else { 26 }),
                            );
                            draw_vec_icon(ui.painter(), ic2.shrink(7.0), VecIcon::Folder, pal.accent);

                            ui.painter().text(
                                Pos2::new(rr.left() + 58.0, rr.top() + 30.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Total Disk Available" } else { "磁盘总可用空间" },
                                egui::FontId::proportional(13.0),
                                pal.text_secondary,
                            );
                            let pct_txt = format!("{:.0}% {}", agg_used_pct, if en { "used" } else { "已用" });
                            let dgal = ui.painter().layout_no_wrap(
                                pct_txt,
                                egui::FontId::proportional(11.0),
                                pal.accent,
                            );
                            let dp_rect = Rect::from_min_size(
                                Pos2::new(rr.right() - dgal.size().x - 32.0, rr.top() + 19.0),
                                Vec2::new(dgal.size().x + 16.0, 22.0),
                            );
                            ui.painter().rect_filled(
                                dp_rect,
                                Rounding::same(11.0),
                                tint(pal.accent, if pal.dark { 45 } else { 24 }),
                            );
                            ui.painter().galley(
                                Pos2::new(
                                    dp_rect.center().x - dgal.size().x * 0.5,
                                    dp_rect.center().y - dgal.size().y * 0.5,
                                ),
                                dgal,
                                pal.accent,
                            );

                            ui.painter().text(
                                Pos2::new(rr.left() + 20.0, rr.top() + 72.0),
                                egui::Align2::LEFT_CENTER,
                                if agg_total > 0 {
                                    format_bytes(agg_free)
                                } else {
                                    "—".into()
                                },
                                egui::FontId::proportional(28.0),
                                pal.text_primary,
                            );

                            // Segmented stacked drive bar across bottom of right hero card
                            let bar = Rect::from_min_max(
                                Pos2::new(rr.left() + 20.0, rr.bottom() - 25.0),
                                Pos2::new(rr.right() - 18.0, rr.bottom() - 17.0),
                            );
                            ui.painter().rect_filled(bar, Rounding::same(4.0), pal.border_light);
                            if agg_total > 0 {
                                let drv_cols = [pal.accent, pal.teal, pal.purple, pal.orange];
                                let mut cur_x = bar.left();
                                for (i, (_d, free, total)) in drive_metrics.iter().enumerate() {
                                    let used_d = total.saturating_sub(*free);
                                    let w = (used_d as f64 / agg_total as f64) as f32 * bar.width();
                                    if w > 2.0 {
                                        let seg = Rect::from_min_size(
                                            Pos2::new(cur_x, bar.top()),
                                            Vec2::new((w - 2.0).max(2.0), bar.height()),
                                        );
                                        ui.painter().rect_filled(
                                            seg,
                                            Rounding::same(3.0),
                                            drv_cols[i % drv_cols.len()],
                                        );
                                        cur_x += w;
                                    }
                                }
                            }
                            ui.painter().text(
                                Pos2::new(rr.right() - 18.0, rr.top() + 72.0),
                                egui::Align2::RIGHT_CENTER,
                                if agg_total > 0 {
                                    format!(
                                        "{} {}",
                                        if en { "of" } else { "/" },
                                        format_bytes(agg_total)
                                    )
                                } else {
                                    String::new()
                                },
                                egui::FontId::proportional(12.5),
                                pal.text_muted,
                            );
                        });
                    });

                ui.add_space(6.0);

                // =============================================================
                // 2. Charts Row (Donut + Horizontal Bars | History Bar Chart)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 4.0))
                    .show(ui, |ui| {
                        let gap = 14.0_f32;
                        let card_w = ((panel_w - gap) * 0.5).max(220.0);
                        let pad = 18.0_f32;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Card: Module Detection Donut + Bars ----
                            let (left_rect, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, chart_h), Sense::hover());
                            ui.painter().rect(
                                left_rect,
                                Rounding::same(10.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(left_rect.left() + pad, left_rect.top() + 24.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Module Records" } else { "各模块检测分布" },
                                egui::FontId::proportional(14.0),
                                pal.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(left_rect.right() - pad, left_rect.top() + 24.0),
                                egui::Align2::RIGHT_CENTER,
                                if en { "Click row to open" } else { "点击条目跳转模块" },
                                egui::FontId::proportional(11.0),
                                pal.text_muted,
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
                            let max_cnt: usize = slices.iter().map(|s| s.2).max().unwrap_or(1).max(1);

                            let donut_sz = 156.0_f32.min(card_w * 0.38).min(chart_h - 76.0);
                            let donut_rect = Rect::from_center_size(
                                Pos2::new(
                                    left_rect.left() + pad + donut_sz * 0.5 + 4.0,
                                    left_rect.top() + 48.0 + (chart_h - 62.0) * 0.5,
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
                            let inner_r = donut_sz * 0.31;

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
                                    egui::FontId::proportional(19.0),
                                    if has_records { pal.green } else { pal.text_muted },
                                );
                                ui.painter().text(
                                    Pos2::new(center.x, center.y + 13.0),
                                    egui::Align2::CENTER_CENTER,
                                    if has_records {
                                        if en { "Clean" } else { "全部健康" }
                                    } else if en {
                                        "No data"
                                    } else {
                                        "暂无记录"
                                    },
                                    egui::FontId::proportional(11.0),
                                    pal.text_muted,
                                );
                            } else {
                                let mut start = -std::f32::consts::FRAC_PI_2;
                                let mut hovered_tip: Option<String> = None;
                                let active_slices: Vec<_> =
                                    slices.iter().filter(|s| s.2 > 0).collect();
                                let gap_rad = if active_slices.len() > 1 { 0.028 } else { 0.0 };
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
                                            if a >= s0 && a <= s0 + span {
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
                                    draw_aa_arc(ui.painter(), center, inner_r, r_out, start, end, col);
                                    start += span;
                                }
                                ui.painter().text(
                                    Pos2::new(center.x, center.y - 8.0),
                                    egui::Align2::CENTER_CENTER,
                                    format!("{sum_all}"),
                                    egui::FontId::proportional(20.0),
                                    pal.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(center.x, center.y + 13.0),
                                    egui::Align2::CENTER_CENTER,
                                    if en { "Items" } else { "已记录项" },
                                    egui::FontId::proportional(10.8),
                                    pal.text_muted,
                                );
                                if let Some(tip) = hovered_tip {
                                    dresp.on_hover_text(tip);
                                }
                            }

                            // Proportional bar legend
                            let leg_left = donut_rect.right() + 22.0;
                            let leg_right = left_rect.right() - pad;
                            let body_h = (chart_h - 62.0).max(150.0);
                            let row_h = (body_h / 6.0).clamp(24.0, 32.0);
                            let leg_top = left_rect.top() + 50.0 + (body_h - row_h * 6.0) * 0.5;
                            for (idx, (tab, label, count, col)) in slices.into_iter().enumerate() {
                                let rr = Rect::from_min_max(
                                    Pos2::new(leg_left, leg_top + idx as f32 * row_h),
                                    Pos2::new(
                                        leg_right.max(leg_left + 80.0),
                                        leg_top + (idx as f32 + 1.0) * row_h - 3.0,
                                    ),
                                );
                                let rresp = ui.interact(
                                    rr,
                                    ui.id().with(("overview_legend", idx)),
                                    Sense::click(),
                                );
                                if rresp.hovered() {
                                    ui.painter().rect_filled(
                                        rr,
                                        Rounding::same(5.0),
                                        pal.bg_row_hover,
                                    );
                                }
                                let dot = Rect::from_center_size(
                                    Pos2::new(rr.left() + 9.0, rr.center().y - 3.0),
                                    Vec2::splat(8.0),
                                );
                                ui.painter().rect_filled(dot, Rounding::same(2.0), col);
                                ui.painter().text(
                                    Pos2::new(rr.left() + 22.0, rr.center().y - 3.0),
                                    egui::Align2::LEFT_CENTER,
                                    label,
                                    egui::FontId::proportional(12.0),
                                    if rresp.hovered() {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    },
                                );
                                let count_str = if count == 0 && !has_records {
                                    "—".into()
                                } else {
                                    format!("{count}")
                                };
                                ui.painter().text(
                                    Pos2::new(rr.right() - 8.0, rr.center().y - 3.0),
                                    egui::Align2::RIGHT_CENTER,
                                    count_str,
                                    egui::FontId::proportional(12.0),
                                    if count > 0 {
                                        pal.text_primary
                                    } else {
                                        pal.text_muted
                                    },
                                );
                                // Subtle proportional mini bar below each row
                                let tr = Rect::from_min_max(
                                    Pos2::new(rr.left() + 22.0, rr.bottom() - 4.0),
                                    Pos2::new(rr.right() - 8.0, rr.bottom() - 1.5),
                                );
                                ui.painter().rect_filled(tr, Rounding::same(1.5), pal.border_light);
                                if count > 0 {
                                    let fw = (tr.width() * (count as f32 / max_cnt as f32)).max(6.0);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(tr.left_top(), Vec2::new(fw, tr.height())),
                                        Rounding::same(1.5),
                                        col,
                                    );
                                }
                                if rresp.clicked() {
                                    jump_to = Some(tab);
                                }
                            }

                            // --- Right Card: Clean History Bar Chart ---------
                            let (right_rect, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, chart_h), Sense::hover());
                            ui.painter().rect(
                                right_rect,
                                Rounding::same(10.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 24.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Clean History Trend" } else { "清理历史趋势" },
                                egui::FontId::proportional(14.0),
                                pal.text_primary,
                            );

                            let start_idx = hist.len().saturating_sub(10);
                            let slice = &hist[start_idx..];
                            let avg_bytes = if !slice.is_empty() {
                                slice.iter().map(|h| h.bytes_freed).sum::<u64>() / slice.len() as u64
                            } else {
                                0
                            };
                            if avg_bytes > 0 {
                                ui.painter().text(
                                    Pos2::new(right_rect.right() - pad, right_rect.top() + 24.0),
                                    egui::Align2::RIGHT_CENTER,
                                    if en {
                                        format!("Avg {}", format_bytes(avg_bytes))
                                    } else {
                                        format!("均值 {}", format_bytes(avg_bytes))
                                    },
                                    egui::FontId::proportional(11.2),
                                    pal.text_muted,
                                );
                            }

                            let crect = Rect::from_min_max(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 52.0),
                                Pos2::new(right_rect.right() - pad, right_rect.bottom() - 16.0),
                            );
                            let cresp = ui.interact(
                                crect,
                                ui.id().with("overview_hist_chart"),
                                Sense::hover(),
                            );
                            let base_y = crect.bottom() - 24.0;
                            let plot_top = crect.top() + 18.0;
                            let plot_h = (base_y - plot_top).max(60.0);

                            for frac in [0.0_f32, 0.5, 1.0] {
                                let y = base_y - plot_h * frac;
                                ui.painter().line_segment(
                                    [Pos2::new(crect.left(), y), Pos2::new(crect.right(), y)],
                                    Stroke::new(1.0_f32, pal.border_light),
                                );
                            }

                            if slice.is_empty() {
                                ui.painter().text(
                                    crect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    if en {
                                        "No cleanup records yet"
                                    } else {
                                        "暂无清理历史记录"
                                    },
                                    egui::FontId::proportional(12.2),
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
                                let bar_w = (slot_w * 0.52).clamp(10.0, 28.0);
                                let mut hover_tip: Option<String> = None;

                                // Subtle dashed average line
                                let avg_y = base_y
                                    - (avg_bytes as f64 / max_bytes as f64) as f32 * plot_h;
                                let mut dx = crect.left();
                                while dx < crect.right() {
                                    let end_x = (dx + 6.0).min(crect.right());
                                    ui.painter().line_segment(
                                        [Pos2::new(dx, avg_y), Pos2::new(end_x, avg_y)],
                                        Stroke::new(1.0_f32, tint(pal.green, 120)),
                                    );
                                    dx += 11.0;
                                }

                                let label_step = if slot_w >= 38.0 { 1 } else { 2 };
                                for (i, item) in slice.iter().enumerate() {
                                    let cx = crect.left() + slot_w * (i as f32 + 0.5);
                                    let ratio = (item.bytes_freed as f64 / max_bytes as f64) as f32;
                                    let bh = (plot_h * ratio).max(5.0);
                                    // Faint background track
                                    let track = Rect::from_min_max(
                                        Pos2::new(cx - bar_w * 0.5, plot_top),
                                        Pos2::new(cx + bar_w * 0.5, base_y),
                                    );
                                    ui.painter().rect_filled(
                                        track,
                                        Rounding::same(4.0),
                                        tint(pal.accent, if pal.dark { 22 } else { 14 }),
                                    );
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
                                    let fill_col = if hovered {
                                        pal.accent_hover
                                    } else if i + 1 == slice.len() {
                                        pal.green
                                    } else {
                                        pal.accent
                                    };
                                    ui.painter().rect_filled(
                                        brect,
                                        Rounding {
                                            nw: 4.0,
                                            ne: 4.0,
                                            sw: 2.0,
                                            se: 2.0,
                                        },
                                        fill_col,
                                    );
                                    // Peak value label above tallest bar
                                    if item.bytes_freed == max_bytes {
                                        ui.painter().text(
                                            Pos2::new(cx, brect.top() - 9.0),
                                            egui::Align2::CENTER_CENTER,
                                            format_bytes(max_bytes),
                                            egui::FontId::proportional(10.0),
                                            pal.text_secondary,
                                        );
                                    }
                                    if i % label_step == 0 || i + 1 == slice.len() {
                                        ui.painter().text(
                                            Pos2::new(cx, crect.bottom() - 10.0),
                                            egui::Align2::CENTER_CENTER,
                                            item.timestamp.format("%m-%d").to_string(),
                                            egui::FontId::proportional(10.2),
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

                ui.add_space(6.0);

                // =============================================================
                // 3. Drive Space Cards with Anti-Aliased Ring Gauges
                // =============================================================
                if !drive_metrics.is_empty() {
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 4.0))
                        .show(ui, |ui| {
                            let pad = 18.0_f32;
                            let outer_h = drive_block_h;
                            let (outer_rect, _) = ui.allocate_exact_size(
                                Vec2::new(panel_w, outer_h),
                                Sense::hover(),
                            );
                            ui.painter().rect(
                                outer_rect,
                                Rounding::same(10.0),
                                pal.bg_card,
                                Stroke::new(1.0_f32, pal.border),
                            );
                            ui.painter().text(
                                Pos2::new(outer_rect.left() + pad, outer_rect.top() + 24.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Disk Space" } else { "磁盘空间" },
                                egui::FontId::proportional(14.0),
                                pal.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(outer_rect.right() - pad, outer_rect.top() + 24.0),
                                egui::Align2::RIGHT_CENTER,
                                if en {
                                    "Click any drive to analyze"
                                } else {
                                    "点击盘符直达磁盘分析"
                                },
                                egui::FontId::proportional(11.0),
                                pal.text_muted,
                            );

                            let inner_w = outer_rect.width() - pad * 2.0;
                            let card_w = (inner_w - drive_gap * (drive_cols as f32 - 1.0))
                                / drive_cols as f32;

                            for (idx, (drv, free, total)) in drive_metrics.iter().enumerate() {
                                let r = idx / drive_cols;
                                let c = idx % drive_cols;
                                let x0 = outer_rect.left() + pad + c as f32 * (card_w + drive_gap);
                                let y0 = outer_rect.top() + 46.0 + r as f32 * (drive_row_h + drive_gap);
                                let rect = Rect::from_min_size(
                                    Pos2::new(x0, y0),
                                    Vec2::new(card_w, drive_row_h),
                                );
                                let resp = ui.interact(
                                    rect,
                                    ui.id().with(("overview_drive", idx)),
                                    Sense::click(),
                                );

                                let used = total.saturating_sub(*free);
                                let ratio = (used as f64 / (*total).max(1) as f64) as f32;
                                let drv_name = drv.to_string_lossy().to_string();
                                let ring_col = if ratio > 0.88 {
                                    pal.red
                                } else if ratio > 0.72 {
                                    pal.orange
                                } else {
                                    pal.accent
                                };

                                ui.painter().rect(
                                    rect,
                                    Rounding::same(8.0),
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

                                // Mini AA circular ring gauge
                                let rc = Pos2::new(rect.left() + 40.0, rect.center().y);
                                draw_aa_arc(ui.painter(), rc, 21.0, 27.0, 0.0, TAU, pal.border_light);
                                draw_aa_arc(
                                    ui.painter(),
                                    rc,
                                    21.0,
                                    27.0,
                                    -std::f32::consts::FRAC_PI_2,
                                    -std::f32::consts::FRAC_PI_2 + TAU * ratio.max(0.01),
                                    ring_col,
                                );
                                ui.painter().text(
                                    rc,
                                    egui::Align2::CENTER_CENTER,
                                    format!("{:.0}%", ratio * 100.0),
                                    egui::FontId::proportional(11.8),
                                    pal.text_primary,
                                );

                                let tx = rect.left() + 80.0;
                                ui.painter().text(
                                    Pos2::new(tx, rect.center().y - 17.0),
                                    egui::Align2::LEFT_CENTER,
                                    &drv_name,
                                    egui::FontId::proportional(15.0),
                                    pal.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(tx, rect.center().y + 3.0),
                                    egui::Align2::LEFT_CENTER,
                                    if en {
                                        format!("Free {}", format_bytes(*free))
                                    } else {
                                        format!("可用 {}", format_bytes(*free))
                                    },
                                    egui::FontId::proportional(12.2),
                                    pal.green,
                                );
                                ui.painter().text(
                                    Pos2::new(tx, rect.center().y + 21.0),
                                    egui::Align2::LEFT_CENTER,
                                    if en {
                                        format!(
                                            "{} / {}",
                                            format_bytes(used),
                                            format_bytes(*total)
                                        )
                                    } else {
                                        format!(
                                            "已用 {} · 共 {}",
                                            format_bytes(used),
                                            format_bytes(*total)
                                        )
                                    },
                                    egui::FontId::proportional(10.8),
                                    pal.text_muted,
                                );

                                if resp.hovered() {
                                    ui.painter().text(
                                        Pos2::new(rect.right() - 12.0, rect.top() + 20.0),
                                        egui::Align2::RIGHT_CENTER,
                                        if en { "Analyze ›" } else { "分析 ›" },
                                        egui::FontId::proportional(11.4),
                                        pal.accent,
                                    );
                                }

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
