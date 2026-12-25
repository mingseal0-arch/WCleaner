// Overview / Home Dashboard — refined, read-only Fluent 2 visual dashboard.
// Features soft-elevated cards, smooth area sparkline, baseline-aligned KPIs
// with stacked drive breakdown legend, anti-aliased donut with tinted pills,
// vertical-gradient history bars without noisy stripes, and ring-gauge drives.

use super::*;
use std::f32::consts::TAU;

fn tint(base: Color32, alpha: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(base.r(), base.g(), base.b(), alpha)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}

fn draw_card_surface(painter: &egui::Painter, rect: Rect, rounding: f32, pal: Palette) {
    let r = Rounding::same(rounding);
    if !pal.dark {
        // Subtle two-pass Fluent 2 ambient elevation shadow
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 2.0)).expand(0.5),
            Rounding::same(rounding + 0.5),
            Color32::from_rgba_unmultiplied(15, 23, 42, 7),
        );
        painter.rect_filled(
            rect.translate(Vec2::new(0.0, 1.0)),
            r,
            Color32::from_rgba_unmultiplied(15, 23, 42, 8),
        );
    }
    painter.rect(rect, r, pal.bg_card, Stroke::new(1.0_f32, pal.border));
}

fn draw_dashed_hline(painter: &egui::Painter, x0: f32, x1: f32, y: f32, stroke: Stroke, dash: f32, gap: f32) {
    let mut x = x0;
    while x < x1 {
        let end = (x + dash).min(x1);
        painter.line_segment([Pos2::new(x, y), Pos2::new(end, y)], stroke);
        x += dash + gap;
    }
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
    let steps = ((span / 0.025).ceil() as usize).clamp(6, 180);
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let a = start_angle + span * (i as f32 / steps as f32);
        let (sin_a, cos_a) = a.sin_cos();
        points.push(Pos2::new(center.x + cos_a * mid_r, center.y + sin_a * mid_r));
    }
    painter.add(egui::Shape::line(points, Stroke::new(thickness, color)));
}

/// Catmull-Rom smooth polyline subdivision for a silky area sparkline.
fn smooth_curve(points: &[Pos2], segs: usize) -> Vec<Pos2> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let mut out = Vec::with_capacity((points.len() - 1) * segs + 1);
    for i in 0..points.len() - 1 {
        let p0 = if i == 0 { points[0] } else { points[i - 1] };
        let p1 = points[i];
        let p2 = points[i + 1];
        let p3 = if i + 2 < points.len() {
            points[i + 2]
        } else {
            points[points.len() - 1]
        };
        for s in 0..segs {
            let t = s as f32 / segs as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1.x)
                    + (-p0.x + p2.x) * t
                    + (2.0 * p0.x - 5.0 * p1.x + 4.0 * p2.x - p3.x) * t2
                    + (-p0.x + 3.0 * p1.x - 3.0 * p2.x + p3.x) * t3);
            let y = 0.5
                * ((2.0 * p1.y)
                    + (-p0.y + p2.y) * t
                    + (2.0 * p0.y - 5.0 * p1.y + 4.0 * p2.y - p3.y) * t2
                    + (-p0.y + 3.0 * p1.y - 3.0 * p2.y + p3.y) * t3);
            out.push(Pos2::new(x, y));
        }
    }
    out.push(*points.last().unwrap());
    out
}

/// Draws a smooth vertical-gradient rounded-top bar using egui's Mesh.
fn draw_gradient_bar(
    painter: &egui::Painter,
    rect: Rect,
    top_col: Color32,
    bot_col: Color32,
    radius: f32,
) {
    if rect.height() <= 0.5 || rect.width() <= 0.5 {
        return;
    }
    let r = radius.min(rect.width() * 0.5).min(rect.height() * 0.5);
    let steps = 6usize;
    let mut mesh = egui::Mesh::default();

    // Sample rounded-top corners + flat bottom in vertical gradient strips
    let band_h = rect.height();
    let sample_col = |y: f32| {
        let t = ((y - rect.top()) / band_h).clamp(0.0, 1.0);
        lerp_color(top_col, bot_col, t)
    };

    // Build rounded top cap via triangle strips sharing center column
    let top_y = rect.top();
    let cap_bot = (top_y + r).min(rect.bottom());
    let cap_strips = steps;
    for s in 0..cap_strips {
        let f0 = s as f32 / cap_strips as f32;
        let f1 = (s + 1) as f32 / cap_strips as f32;
        let a0 = std::f32::consts::FRAC_PI_2 * (1.0 - f0);
        let a1 = std::f32::consts::FRAC_PI_2 * (1.0 - f1);
        let y0 = top_y + r - r * a0.sin();
        let y1 = top_y + r - r * a1.sin();
        let dx0 = r - r * a0.cos();
        let dx1 = r - r * a1.cos();
        let c0 = sample_col(y0);
        let c1 = sample_col(y1);
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(rect.left() + dx0, y0), c0);
        mesh.colored_vertex(Pos2::new(rect.right() - dx0, y0), c0);
        mesh.colored_vertex(Pos2::new(rect.right() - dx1, y1), c1);
        mesh.colored_vertex(Pos2::new(rect.left() + dx1, y1), c1);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }

    if rect.bottom() > cap_bot + 0.2 {
        let c_top = sample_col(cap_bot);
        let c_bot = bot_col;
        let base = mesh.vertices.len() as u32;
        mesh.colored_vertex(Pos2::new(rect.left(), cap_bot), c_top);
        mesh.colored_vertex(Pos2::new(rect.right(), cap_bot), c_top);
        mesh.colored_vertex(Pos2::new(rect.right(), rect.bottom()), c_bot);
        mesh.colored_vertex(Pos2::new(rect.left(), rect.bottom()), c_bot);
        mesh.add_triangle(base, base + 1, base + 2);
        mesh.add_triangle(base, base + 2, base + 3);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn format_compact_bytes(bytes: u64) -> String {
    let gb = bytes as f64 / (1024.0 * 1024.0 * 1024.0);
    if gb >= 100.0 {
        format!("{gb:.0}G")
    } else if gb >= 1.0 {
        format!("{gb:.1}G")
    } else {
        let mb = bytes as f64 / (1024.0 * 1024.0);
        format!("{mb:.0}M")
    }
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
        let peak_freed: u64 = hist.iter().map(|h| h.bytes_freed).max().unwrap_or(0);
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
        let hero_h = 132.0_f32;
        let drive_row_h = 86.0_f32;
        let drive_gap = 12.0_f32;
        let avail_h = ui.available_height();
        let drive_block_h = if drive_rows > 0 {
            46.0 + drive_rows as f32 * drive_row_h
                + (drive_rows.saturating_sub(1)) as f32 * drive_gap
                + 16.0
        } else {
            0.0
        };
        let chart_h = (avail_h - hero_h - drive_block_h - 62.0).clamp(256.0, 360.0);

        let drv_palette = [pal.accent, pal.teal, pal.purple, pal.orange];

        egui::ScrollArea::vertical()
            .id_salt("overview_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(10.0);

                // =============================================================
                // 1. Hero KPI Row (elevated soft-tinted Fluent 2 stat cards)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 2.0))
                    .show(ui, |ui| {
                        let gap = 14.0_f32;
                        let card_w = ((panel_w - gap) * 0.5).max(180.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Hero: Total Freed + Smooth Area Sparkline ---
                            let (lr, lresp) =
                                ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::hover());
                            draw_card_surface(ui.painter(), lr, 10.0, pal);

                            // Soft top-corner glow inside rounded card
                            let icon_box = Rect::from_center_size(
                                Pos2::new(lr.left() + 34.0, lr.top() + 30.0),
                                Vec2::splat(32.0),
                            );
                            ui.painter().rect_filled(
                                icon_box,
                                Rounding::same(9.0),
                                tint(pal.green, if pal.dark { 48 } else { 24 }),
                            );
                            draw_vec_icon(
                                ui.painter(),
                                icon_box.shrink(7.5),
                                VecIcon::Shield,
                                pal.green,
                            );

                            ui.painter().text(
                                Pos2::new(lr.left() + 58.0, lr.top() + 30.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Total Space Freed" } else { "累计已释放空间" },
                                egui::FontId::proportional(13.0),
                                pal.text_secondary,
                            );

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
                                Pos2::new(lr.right() - pgal.size().x - 34.0, lr.top() + 19.0),
                                Vec2::new(pgal.size().x + 16.0, 22.0),
                            );
                            ui.painter().rect_filled(
                                pill_rect,
                                Rounding::same(11.0),
                                tint(pal.green, if pal.dark { 46 } else { 22 }),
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
                                Pos2::new(lr.left() + 18.0, lr.top() + 74.0),
                                egui::Align2::LEFT_CENTER,
                                format_bytes(total_freed),
                                egui::FontId::proportional(29.0),
                                pal.text_primary,
                            );

                            let sub_left = if peak_freed > 0 {
                                if en {
                                    format!("Last: {last_date} · Peak {}", format_bytes(peak_freed))
                                } else {
                                    format!("最近：{last_date} · 峰值 {}", format_bytes(peak_freed))
                                }
                            } else if en {
                                format!("Last cleanup: {last_date}")
                            } else {
                                format!("最近清理：{last_date}")
                            };
                            ui.painter().text(
                                Pos2::new(lr.left() + 18.0, lr.bottom() - 20.0),
                                egui::Align2::LEFT_CENTER,
                                sub_left,
                                egui::FontId::proportional(11.2),
                                pal.text_muted,
                            );

                            // Smooth area sparkline with glowing latest dot
                            let spark_rect = Rect::from_min_max(
                                Pos2::new(
                                    (lr.right() - 168.0).max(lr.center().x + 10.0),
                                    lr.top() + 56.0,
                                ),
                                Pos2::new(lr.right() - 20.0, lr.bottom() - 24.0),
                            );
                            if hist.len() >= 2 && spark_rect.width() > 48.0 {
                                let s0 = hist.len().saturating_sub(10);
                                let slice = &hist[s0..];
                                let max_b = slice
                                    .iter()
                                    .map(|h| h.bytes_freed)
                                    .max()
                                    .unwrap_or(1)
                                    .max(1) as f32;
                                let step_x =
                                    spark_rect.width() / (slice.len() - 1).max(1) as f32;
                                let raw_pts: Vec<Pos2> = slice
                                    .iter()
                                    .enumerate()
                                    .map(|(i, h)| {
                                        let ratio = (h.bytes_freed as f32 / max_b).clamp(0.02, 1.0);
                                        let y = spark_rect.bottom() - ratio * spark_rect.height();
                                        Pos2::new(spark_rect.left() + i as f32 * step_x, y)
                                    })
                                    .collect();
                                let curve = smooth_curve(&raw_pts, 6);
                                // Clamp curve inside spark_rect vertical bounds
                                let curve: Vec<Pos2> = curve
                                    .into_iter()
                                    .map(|p| {
                                        Pos2::new(
                                            p.x,
                                            p.y.clamp(spark_rect.top(), spark_rect.bottom()),
                                        )
                                    })
                                    .collect();

                                // Soft vertical gradient fill under the sparkline
                                let mut area = egui::Mesh::default();
                                let top_fill = tint(pal.green, if pal.dark { 72 } else { 42 });
                                let bot_fill = tint(pal.green, 4);
                                for w in curve.windows(2) {
                                    let (p0, p1) = (w[0], w[1]);
                                    let t0 = ((spark_rect.bottom() - p0.y) / spark_rect.height())
                                        .clamp(0.0, 1.0);
                                    let t1 = ((spark_rect.bottom() - p1.y) / spark_rect.height())
                                        .clamp(0.0, 1.0);
                                    let c0 = lerp_color(bot_fill, top_fill, t0);
                                    let c1 = lerp_color(bot_fill, top_fill, t1);
                                    let base = area.vertices.len() as u32;
                                    area.colored_vertex(p0, c0);
                                    area.colored_vertex(p1, c1);
                                    area.colored_vertex(Pos2::new(p1.x, spark_rect.bottom()), bot_fill);
                                    area.colored_vertex(Pos2::new(p0.x, spark_rect.bottom()), bot_fill);
                                    area.add_triangle(base, base + 1, base + 2);
                                    area.add_triangle(base, base + 2, base + 3);
                                }
                                ui.painter().add(egui::Shape::mesh(area));
                                ui.painter().add(egui::Shape::line(
                                    curve.clone(),
                                    Stroke::new(2.1_f32, pal.green),
                                ));
                                if let Some(&last_pt) = curve.last() {
                                    ui.painter().circle_filled(
                                        last_pt,
                                        7.0,
                                        tint(pal.green, if pal.dark { 70 } else { 42 }),
                                    );
                                    ui.painter().circle_filled(last_pt, 3.8, pal.green);
                                    ui.painter().circle_filled(last_pt, 1.5, pal.bg_card);
                                }
                                if lresp.hovered() {
                                    let tip = if en {
                                        format!("Last {} cleanups trend", slice.len())
                                    } else {
                                        format!("最近 {} 次释放空间走势", slice.len())
                                    };
                                    lresp.on_hover_text(tip);
                                }
                            }

                            // --- Right Hero: Total Available + Inline Total + Drive Legend ---
                            let (rr, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, hero_h), Sense::hover());
                            draw_card_surface(ui.painter(), rr, 10.0, pal);

                            let ic2 = Rect::from_center_size(
                                Pos2::new(rr.left() + 34.0, rr.top() + 30.0),
                                Vec2::splat(32.0),
                            );
                            ui.painter().rect_filled(
                                ic2,
                                Rounding::same(9.0),
                                tint(pal.accent, if pal.dark { 48 } else { 24 }),
                            );
                            draw_vec_icon(
                                ui.painter(),
                                ic2.shrink(7.5),
                                VecIcon::Folder,
                                pal.accent,
                            );

                            ui.painter().text(
                                Pos2::new(rr.left() + 58.0, rr.top() + 30.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Total Disk Available" } else { "磁盘总可用空间" },
                                egui::FontId::proportional(13.0),
                                pal.text_secondary,
                            );

                            let pct_txt = format!(
                                "{:.0}% {}",
                                agg_used_pct,
                                if en { "used" } else { "已用" }
                            );
                            let pct_col = if agg_used_pct > 85.0 {
                                pal.red
                            } else if agg_used_pct > 70.0 {
                                pal.orange
                            } else {
                                pal.accent
                            };
                            let dgal = ui.painter().layout_no_wrap(
                                pct_txt,
                                egui::FontId::proportional(11.0),
                                pct_col,
                            );
                            let dp_rect = Rect::from_min_size(
                                Pos2::new(rr.right() - dgal.size().x - 34.0, rr.top() + 19.0),
                                Vec2::new(dgal.size().x + 16.0, 22.0),
                            );
                            ui.painter().rect_filled(
                                dp_rect,
                                Rounding::same(11.0),
                                tint(pct_col, if pal.dark { 46 } else { 22 }),
                            );
                            ui.painter().galley(
                                Pos2::new(
                                    dp_rect.center().x - dgal.size().x * 0.5,
                                    dp_rect.center().y - dgal.size().y * 0.5,
                                ),
                                dgal,
                                pct_col,
                            );

                            // Primary metric + inline total right next to it (no empty canyon!)
                            let free_str = if agg_total > 0 {
                                format_bytes(agg_free)
                            } else {
                                "—".into()
                            };
                            let free_gal = ui.painter().layout_no_wrap(
                                free_str,
                                egui::FontId::proportional(29.0),
                                pal.text_primary,
                            );
                            let free_w = free_gal.size().x;
                            ui.painter().galley(
                                Pos2::new(rr.left() + 18.0, rr.top() + 74.0 - free_gal.size().y * 0.5),
                                free_gal,
                                pal.text_primary,
                            );
                            if agg_total > 0 {
                                ui.painter().text(
                                    Pos2::new(rr.left() + 26.0 + free_w, rr.top() + 79.0),
                                    egui::Align2::LEFT_CENTER,
                                    format!(
                                        "{} {}",
                                        if en { "of" } else { "/" },
                                        format_bytes(agg_total)
                                    ),
                                    egui::FontId::proportional(13.0),
                                    pal.text_muted,
                                );
                            }

                            // Stacked drive capacity bar
                            let bar = Rect::from_min_max(
                                Pos2::new(rr.left() + 18.0, rr.bottom() - 36.0),
                                Pos2::new(rr.right() - 18.0, rr.bottom() - 28.0),
                            );
                            ui.painter()
                                .rect_filled(bar, Rounding::same(4.0), pal.border_light);
                            if agg_total > 0 {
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
                                            Rounding::same(3.5),
                                            drv_palette[i % drv_palette.len()],
                                        );
                                        cur_x += w;
                                    }
                                }
                            }

                            // Compact inline legend directly under the stacked bar
                            let mut lx = rr.left() + 18.0;
                            let ly = rr.bottom() - 15.0;
                            for (i, (drv, free, total)) in
                                drive_metrics.iter().take(4).enumerate()
                            {
                                let col = drv_palette[i % drv_palette.len()];
                                let used_d = total.saturating_sub(*free);
                                let d_name = drv.to_string_lossy().replace('\\', "");
                                let txt = format!("{d_name} {}", format_compact_bytes(used_d));
                                let gal = ui.painter().layout_no_wrap(
                                    txt,
                                    egui::FontId::proportional(10.8),
                                    pal.text_muted,
                                );
                                if lx + gal.size().x + 16.0 > rr.right() - 16.0 {
                                    break;
                                }
                                ui.painter().circle_filled(Pos2::new(lx + 3.5, ly), 3.0, col);
                                ui.painter().galley(
                                    Pos2::new(lx + 10.0, ly - gal.size().y * 0.5),
                                    gal.clone(),
                                    pal.text_muted,
                                );
                                lx += gal.size().x + 22.0;
                            }
                        });
                    });

                ui.add_space(10.0);

                // =============================================================
                // 2. Charts Row (Donut + Tinted Legend | Gradient History Bars)
                // =============================================================
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin::symmetric(16.0, 2.0))
                    .show(ui, |ui| {
                        let gap = 14.0_f32;
                        let card_w = ((panel_w - gap) * 0.5).max(220.0);
                        let pad = 18.0_f32;

                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = gap;

                            // --- Left Card: Module Detection Donut + Bars ----
                            let (left_rect, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, chart_h), Sense::hover());
                            draw_card_surface(ui.painter(), left_rect, 10.0, pal);

                            ui.painter().text(
                                Pos2::new(left_rect.left() + pad, left_rect.top() + 24.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Detection Records" } else { "检测记录" },
                                egui::FontId::proportional(14.0),
                                pal.text_primary,
                            );
                            ui.painter().text(
                                Pos2::new(left_rect.right() - pad, left_rect.top() + 24.0),
                                egui::Align2::RIGHT_CENTER,
                                if en { "Click row to open" } else { "点击条目跳转" },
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
                            let max_cnt: usize =
                                slices.iter().map(|s| s.2).max().unwrap_or(1).max(1);

                            let donut_sz = 166.0_f32.min(card_w * 0.39).min(chart_h - 68.0);
                            let donut_rect = Rect::from_center_size(
                                Pos2::new(
                                    left_rect.left() + pad + donut_sz * 0.5 + 2.0,
                                    left_rect.top() + 46.0 + (chart_h - 60.0) * 0.5,
                                ),
                                Vec2::splat(donut_sz),
                            );
                            let dresp = ui.interact(
                                donut_rect,
                                ui.id().with("overview_donut"),
                                Sense::click(),
                            );
                            let center = donut_rect.center();
                            let outer_r = donut_sz * 0.455;
                            let inner_r = donut_sz * 0.30;

                            // Subtle soft background halo circle inside donut
                            ui.painter().circle_filled(
                                center,
                                inner_r - 3.0,
                                tint(pal.bg_surface, if pal.dark { 180 } else { 200 }),
                            );
                            draw_aa_arc(
                                ui.painter(),
                                center,
                                inner_r,
                                outer_r,
                                0.0,
                                TAU,
                                pal.border_light,
                            );

                            if sum_all == 0 {
                                ui.painter().text(
                                    Pos2::new(center.x, center.y - 8.0),
                                    egui::Align2::CENTER_CENTER,
                                    if has_records { "0" } else { "—" },
                                    egui::FontId::proportional(24.0),
                                    if has_records {
                                        pal.green
                                    } else {
                                        pal.text_muted
                                    },
                                );
                                ui.painter().text(
                                    Pos2::new(center.x, center.y + 15.0),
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
                                let gap_rad = if active_slices.len() > 1 { 0.03 } else { 0.0 };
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
                                                r_out += 4.5;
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
                                    Pos2::new(center.x, center.y - 9.0),
                                    egui::Align2::CENTER_CENTER,
                                    format!("{sum_all}"),
                                    egui::FontId::proportional(25.0),
                                    pal.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(center.x, center.y + 15.0),
                                    egui::Align2::CENTER_CENTER,
                                    if en { "Items" } else { "已记录项" },
                                    egui::FontId::proportional(11.0),
                                    pal.text_muted,
                                );
                                if let Some(tip) = hovered_tip {
                                    dresp.on_hover_text(tip);
                                }
                            }

                            // Interactive legend with tinted count pills & clean mini bars
                            let leg_left = donut_rect.right() + 20.0;
                            let leg_right = left_rect.right() - pad;
                            let body_h = (chart_h - 60.0).max(156.0);
                            let row_h = (body_h / 6.0).clamp(25.0, 34.0);
                            let leg_top = left_rect.top() + 48.0 + (body_h - row_h * 6.0) * 0.5;
                            for (idx, (tab, label, count, col)) in slices.into_iter().enumerate() {
                                let rr = Rect::from_min_max(
                                    Pos2::new(leg_left, leg_top + idx as f32 * row_h),
                                    Pos2::new(
                                        leg_right.max(leg_left + 90.0),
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
                                        Rounding::same(6.0),
                                        pal.bg_row_hover,
                                    );
                                }
                                let mid_y = rr.center().y - 3.0;
                                ui.painter().circle_filled(Pos2::new(rr.left() + 9.0, mid_y), 3.8, col);
                                ui.painter().text(
                                    Pos2::new(rr.left() + 21.0, mid_y),
                                    egui::Align2::LEFT_CENTER,
                                    label,
                                    egui::FontId::proportional(12.2),
                                    if rresp.hovered() || count > 0 {
                                        pal.text_primary
                                    } else {
                                        pal.text_secondary
                                    },
                                );

                                // Right-aligned tinted badge when count > 0, muted text when 0
                                let right_x = rr.right() - if rresp.hovered() { 18.0 } else { 8.0 };
                                let count_str = if count == 0 && !has_records {
                                    "—".into()
                                } else {
                                    format!("{count}")
                                };
                                if count > 0 {
                                    let cg = ui.painter().layout_no_wrap(
                                        count_str,
                                        egui::FontId::proportional(11.0),
                                        col,
                                    );
                                    let bw = (cg.size().x + 12.0).max(24.0);
                                    let br = Rect::from_center_size(
                                        Pos2::new(right_x - bw * 0.5, mid_y),
                                        Vec2::new(bw, 17.5),
                                    );
                                    ui.painter().rect_filled(
                                        br,
                                        Rounding::same(9.0),
                                        tint(col, if pal.dark { 48 } else { 26 }),
                                    );
                                    ui.painter().galley(
                                        Pos2::new(
                                            br.center().x - cg.size().x * 0.5,
                                            br.center().y - cg.size().y * 0.5,
                                        ),
                                        cg,
                                        col,
                                    );
                                } else {
                                    ui.painter().text(
                                        Pos2::new(right_x, mid_y),
                                        egui::Align2::RIGHT_CENTER,
                                        count_str,
                                        egui::FontId::proportional(11.6),
                                        pal.text_muted,
                                    );
                                }
                                if rresp.hovered() {
                                    ui.painter().text(
                                        Pos2::new(rr.right() - 7.0, mid_y),
                                        egui::Align2::RIGHT_CENTER,
                                        "›",
                                        egui::FontId::proportional(13.0),
                                        pal.text_muted,
                                    );
                                }

                                // Clean thin proportional track underneath
                                let tr = Rect::from_min_max(
                                    Pos2::new(rr.left() + 21.0, rr.bottom() - 4.0),
                                    Pos2::new(rr.right() - 8.0, rr.bottom() - 1.5),
                                );
                                ui.painter()
                                    .rect_filled(tr, Rounding::same(1.5), tint(pal.border_light, 170));
                                if count > 0 {
                                    let fw =
                                        (tr.width() * (count as f32 / max_cnt as f32)).max(6.0);
                                    ui.painter().rect_filled(
                                        Rect::from_min_size(
                                            tr.left_top(),
                                            Vec2::new(fw, tr.height()),
                                        ),
                                        Rounding::same(1.5),
                                        col,
                                    );
                                }
                                if rresp.clicked() {
                                    jump_to = Some(tab);
                                }
                            }

                            // --- Right Card: Clean History Gradient Bar Chart ---
                            let (right_rect, _) =
                                ui.allocate_exact_size(Vec2::new(card_w, chart_h), Sense::hover());
                            draw_card_surface(ui.painter(), right_rect, 10.0, pal);

                            ui.painter().text(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 24.0),
                                egui::Align2::LEFT_CENTER,
                                if en { "Cleanup Records" } else { "清理记录" },
                                egui::FontId::proportional(14.0),
                                pal.text_primary,
                            );

                            let start_idx = hist.len().saturating_sub(10);
                            let slice = &hist[start_idx..];
                            let avg_bytes = if !slice.is_empty() {
                                slice.iter().map(|h| h.bytes_freed).sum::<u64>()
                                    / slice.len() as u64
                            } else {
                                0
                            };
                            if avg_bytes > 0 {
                                let avg_lbl = if en {
                                    format!("Avg {}", format_bytes(avg_bytes))
                                } else {
                                    format!("均值 {}", format_bytes(avg_bytes))
                                };
                                let ag = ui.painter().layout_no_wrap(
                                    avg_lbl,
                                    egui::FontId::proportional(10.8),
                                    pal.green,
                                );
                                let ar = Rect::from_min_size(
                                    Pos2::new(
                                        right_rect.right() - pad - ag.size().x - 14.0,
                                        right_rect.top() + 14.0,
                                    ),
                                    Vec2::new(ag.size().x + 14.0, 20.0),
                                );
                                ui.painter().rect_filled(
                                    ar,
                                    Rounding::same(10.0),
                                    tint(pal.green, if pal.dark { 42 } else { 20 }),
                                );
                                ui.painter().galley(
                                    Pos2::new(
                                        ar.center().x - ag.size().x * 0.5,
                                        ar.center().y - ag.size().y * 0.5,
                                    ),
                                    ag,
                                    pal.green,
                                );
                            }

                            let crect = Rect::from_min_max(
                                Pos2::new(right_rect.left() + pad, right_rect.top() + 50.0),
                                Pos2::new(right_rect.right() - pad, right_rect.bottom() - 14.0),
                            );
                            let cresp = ui.interact(
                                crect,
                                ui.id().with("overview_hist_chart"),
                                Sense::hover(),
                            );
                            let base_y = crect.bottom() - 22.0;
                            let plot_top = crect.top() + 28.0;
                            let plot_h = (base_y - plot_top).max(60.0);

                            // Clean dashed horizontal gridlines (no zebra vertical stripes!)
                            let grid_stroke = Stroke::new(
                                1.0_f32,
                                tint(pal.border, if pal.dark { 90 } else { 115 }),
                            );
                            for (i, frac) in [0.0_f32, 0.5, 1.0].iter().enumerate() {
                                let y = base_y - plot_h * frac;
                                if i == 0 {
                                    ui.painter().line_segment(
                                        [Pos2::new(crect.left(), y), Pos2::new(crect.right(), y)],
                                        Stroke::new(1.0_f32, pal.border),
                                    );
                                } else {
                                    draw_dashed_hline(
                                        ui.painter(),
                                        crect.left(),
                                        crect.right(),
                                        y,
                                        grid_stroke,
                                        4.0,
                                        4.0,
                                    );
                                }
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
                                let bar_w = (slot_w * 0.56).clamp(12.0, 30.0);
                                let mut hover_tip: Option<String> = None;

                                // Subtle dashed average line
                                let avg_y = base_y
                                    - (avg_bytes as f64 / max_bytes as f64) as f32 * plot_h;
                                draw_dashed_hline(
                                    ui.painter(),
                                    crect.left(),
                                    crect.right(),
                                    avg_y,
                                    Stroke::new(1.1_f32, tint(pal.green, 145)),
                                    5.0,
                                    4.0,
                                );

                                // Build deduplicated date labels so consecutive same-day bars don't repeat dates awkwardly
                                let dates: Vec<String> = slice
                                    .iter()
                                    .map(|h| h.timestamp.format("%m-%d").to_string())
                                    .collect();
                                let mut last_shown_date = String::new();

                                for (i, item) in slice.iter().enumerate() {
                                    let cx = crect.left() + slot_w * (i as f32 + 0.5);
                                    let ratio =
                                        (item.bytes_freed as f64 / max_bytes as f64) as f32;
                                    let bh = (plot_h * ratio).max(6.0);
                                    let brect = Rect::from_min_max(
                                        Pos2::new(cx - bar_w * 0.5, base_y - bh),
                                        Pos2::new(cx + bar_w * 0.5, base_y),
                                    );
                                    let hovered = cresp.hover_pos().is_some_and(|p| {
                                        p.x >= cx - slot_w * 0.5
                                            && p.x <= cx + slot_w * 0.5
                                            && p.y >= plot_top - 10.0
                                            && p.y <= base_y
                                    });
                                    if hovered {
                                        ui.painter().rect_filled(
                                            Rect::from_min_max(
                                                Pos2::new(cx - slot_w * 0.44, plot_top - 6.0),
                                                Pos2::new(cx + slot_w * 0.44, base_y),
                                            ),
                                            Rounding::same(6.0),
                                            tint(pal.accent, if pal.dark { 22 } else { 14 }),
                                        );
                                    }

                                    let is_latest = i + 1 == slice.len();
                                    let (top_c, bot_c) = if is_latest {
                                        (
                                            lerp_color(pal.green, Color32::WHITE, if pal.dark { 0.10 } else { 0.24 }),
                                            pal.green,
                                        )
                                    } else if hovered {
                                        (
                                            lerp_color(pal.accent, Color32::WHITE, 0.28),
                                            pal.accent_hover,
                                        )
                                    } else {
                                        (
                                            lerp_color(pal.accent, Color32::WHITE, if pal.dark { 0.12 } else { 0.28 }),
                                            tint(pal.accent, 235),
                                        )
                                    };
                                    draw_gradient_bar(ui.painter(), brect, top_c, bot_c, 5.0);

                                    // Clean value pill above tallest bar
                                    if item.bytes_freed == max_bytes {
                                        let vg = ui.painter().layout_no_wrap(
                                            format_bytes(max_bytes),
                                            egui::FontId::proportional(10.2),
                                            if is_latest { pal.green } else { pal.accent },
                                        );
                                        let vr = Rect::from_center_size(
                                            Pos2::new(cx, (brect.top() - 12.0).max(crect.top() + 8.0)),
                                            Vec2::new(vg.size().x + 10.0, 16.0),
                                        );
                                        let vc = if is_latest { pal.green } else { pal.accent };
                                        ui.painter().rect_filled(
                                            vr,
                                            Rounding::same(8.0),
                                            tint(vc, if pal.dark { 45 } else { 22 }),
                                        );
                                        ui.painter().galley(
                                            Pos2::new(
                                                vr.center().x - vg.size().x * 0.5,
                                                vr.center().y - vg.size().y * 0.5,
                                            ),
                                            vg,
                                            vc,
                                        );
                                    }

                                    // Deduplicate adjacent identical dates (and avoid repeating latest date right before the last bar).
                                    let d_str = &dates[i];
                                    let latest_date = &dates[slice.len() - 1];
                                    let show_lbl = if is_latest {
                                        slice.len() == 1 || d_str != &last_shown_date
                                    } else if i == 0 {
                                        true
                                    } else {
                                        d_str != &last_shown_date && d_str != latest_date
                                    };
                                    if show_lbl
                                        && (slot_w >= 34.0 || i == 0 || is_latest || i % 2 == 0)
                                    {
                                        ui.painter().text(
                                            Pos2::new(cx, crect.bottom() - 8.0),
                                            egui::Align2::CENTER_CENTER,
                                            d_str,
                                            egui::FontId::proportional(10.2),
                                            if is_latest {
                                                pal.text_primary
                                            } else {
                                                pal.text_muted
                                            },
                                        );
                                        last_shown_date = d_str.clone();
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

                ui.add_space(10.0);

                // =============================================================
                // 3. Drive Space Cards with Soft Tinted Surfaces & Ring Gauges
                // =============================================================
                if !drive_metrics.is_empty() {
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 2.0))
                        .show(ui, |ui| {
                            let pad = 18.0_f32;
                            let outer_h = drive_block_h;
                            let (outer_rect, _) = ui.allocate_exact_size(
                                Vec2::new(panel_w, outer_h),
                                Sense::hover(),
                            );
                            draw_card_surface(ui.painter(), outer_rect, 10.0, pal);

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
                                let y0 = outer_rect.top()
                                    + 46.0
                                    + r as f32 * (drive_row_h + drive_gap);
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
                                    drv_palette[idx % drv_palette.len()]
                                };

                                ui.painter().rect(
                                    rect,
                                    Rounding::same(9.0),
                                    if resp.hovered() {
                                        tint(ring_col, if pal.dark { 28 } else { 12 })
                                    } else {
                                        pal.bg_surface
                                    },
                                    Stroke::new(
                                        1.0_f32,
                                        if resp.hovered() {
                                            tint(ring_col, 140)
                                        } else {
                                            tint(pal.border_light, 200)
                                        },
                                    ),
                                );

                                // Soft circular ring gauge
                                let rc = Pos2::new(rect.left() + 42.0, rect.center().y);
                                ui.painter().circle_filled(
                                    rc,
                                    21.0,
                                    tint(ring_col, if pal.dark { 28 } else { 16 }),
                                );
                                draw_aa_arc(
                                    ui.painter(),
                                    rc,
                                    21.0,
                                    28.0,
                                    0.0,
                                    TAU,
                                    tint(ring_col, if pal.dark { 45 } else { 30 }),
                                );
                                draw_aa_arc(
                                    ui.painter(),
                                    rc,
                                    21.0,
                                    28.0,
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

                                let tx = rect.left() + 82.0;
                                ui.painter().text(
                                    Pos2::new(tx, rect.center().y - 16.0),
                                    egui::Align2::LEFT_CENTER,
                                    &drv_name,
                                    egui::FontId::proportional(15.0),
                                    pal.text_primary,
                                );
                                ui.painter().text(
                                    Pos2::new(tx, rect.center().y + 4.0),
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
                                            "已用 {} / {}",
                                            format_bytes(used),
                                            format_bytes(*total)
                                        )
                                    },
                                    egui::FontId::proportional(10.8),
                                    pal.text_muted,
                                );

                                ui.painter().text(
                                    Pos2::new(rect.right() - 14.0, rect.top() + 20.0),
                                    egui::Align2::RIGHT_CENTER,
                                    if resp.hovered() {
                                        if en { "Analyze ›" } else { "分析 ›" }
                                    } else {
                                        "›"
                                    },
                                    egui::FontId::proportional(12.0),
                                    if resp.hovered() {
                                        ring_col
                                    } else {
                                        pal.text_muted
                                    },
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
                ui.add_space(12.0);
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
