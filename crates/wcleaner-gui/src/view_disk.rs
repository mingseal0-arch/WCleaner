// Disk analyzer tab view — auto-detected drives + interactive Donut/Pie Chart
// + full directory path bar + sortable list. No L0/L1/L2/L3 jargon badges.

use super::*;
use std::f32::consts::TAU;

fn slice_palette(pal: Palette) -> [Color32; 8] {
    [
        pal.accent,
        pal.teal,
        pal.purple,
        pal.orange,
        pal.green,
        pal.amber,
        pal.red,
        pal.text_muted,
    ]
}

fn draw_donut_slice(
    painter: &egui::Painter,
    center: Pos2,
    inner_r: f32,
    outer_r: f32,
    start_angle: f32,
    end_angle: f32,
    color: Color32,
) {
    let span = (end_angle - start_angle).max(0.0);
    if span < 0.002 {
        return;
    }
    let thickness = (outer_r - inner_r).max(1.0);
    let mid_r = (outer_r + inner_r) * 0.5;
    let steps = ((span / 0.025).ceil() as usize).clamp(6, 180);
    let mut points = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let a = start_angle + span * t;
        let (sin_a, cos_a) = a.sin_cos();
        points.push(Pos2::new(center.x + cos_a * mid_r, center.y + sin_a * mid_r));
    }
    // Using a stroke path lets egui's tessellator apply alpha-feathered
    // anti-aliasing along both the outer and inner circular edges.
    painter.add(egui::Shape::line(points, Stroke::new(thickness, color)));
}

impl WCleanerApp {
    pub(crate) fn render_disk_body(&mut self, ui: &mut egui::Ui, pal: Palette) {
        let lang = self.settings.language;
        let s = strings(lang);
        let en = matches!(lang, Lang::EnUs);
        let mut migrate_path: Option<PathBuf> = None;
        let mut drill_into: Option<usize> = None;

        // 1. Unified Fluent 2 Drive Switcher Toolbar (auto-detected drives, 28px centered row)
        theme::render_toolbar_card(ui, pal, |ui| {
                            let drives = self.disk_drives.clone();
                            for drv in drives {
                                let active = self.disk_target == drv;
                                let lbl = drv.to_string_lossy().to_string();
                                if compact_pill_button(ui, pal, &lbl, active).clicked()
                                    && !self.busy
                                {
                                    self.disk_target = drv;
                                    self.start_analyze_disk();
                                }
                            }

                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    // Consistent bordered pill buttons matching toolbar style
                                    // (`right_to_left` places `仅文件夹` on the right, `全部` on the left).
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        s.disk_filter_dirs,
                                        self.disk_only_dirs,
                                    )
                                    .clicked()
                                    {
                                        self.disk_only_dirs = true;
                                    }
                                    if compact_pill_button(
                                        ui,
                                        pal,
                                        s.disk_filter_all,
                                        !self.disk_only_dirs,
                                    )
                                    .clicked()
                                    {
                                        self.disk_only_dirs = false;
                                    }

                                    let chart_lbl = if en {
                                        if self.disk_chart_expanded {
                                            "Hide Chart"
                                        } else {
                                            "Show Chart"
                                        }
                                    } else if self.disk_chart_expanded {
                                        "收起图表"
                                    } else {
                                        "展开图表"
                                    };
                                    if self.disk_tree.is_some()
                                        && compact_pill_button(
                                            ui,
                                            pal,
                                            chart_lbl,
                                            !self.disk_chart_expanded,
                                        )
                                        .clicked()
                                    {
                                        self.disk_chart_expanded = !self.disk_chart_expanded;
                                    }

                                    if !self.disk_nav_path.is_empty()
                                        && action_pill_button(
                                            ui,
                                            pal,
                                            Some((VecIcon::Back, pal.text_primary)),
                                            s.btn_up,
                                            false,
                                            false,
                                            true,
                                        )
                                        .clicked()
                                    {
                                        self.disk_nav_path.pop();
                                    }
                                },
                            );
        });

        // 2-4. When no analysis result exists yet, use the standard full-height
        // search bar + `render_list_panel` empty state (matching every other tab).
        let query = self.search_query.to_lowercase();
        if self.disk_tree.is_none() {
            self.render_search_bar(ui, pal, s.search_placeholder);
            let msg = if self.busy {
                s.disk_empty_busy
            } else if en {
                "Select a drive above and click Analyze to build the space pie chart."
            } else {
                "选择上方盘符并点击「开始分析」，将自动生成空间占用饼图与目录结构。"
            };
            render_list_panel(ui, pal, |ui| {
                render_empty_state(ui, pal, msg);
            });
            return;
        }

        // Single unified vertical ScrollArea so the file browser list is NEVER
        // trapped beneath a tall fixed chart card.
        egui::ScrollArea::vertical()
            .id_salt("disk_analyzer_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                // 2. Interactive Donut / Pie Chart Card + Legend (collapsible, scrolls with page)
                if self.disk_chart_expanded {
                    if let Some(tree) = self.disk_tree.clone() {
                        let cur = tree.resolve_by_indices(&self.disk_nav_path);
                        let total_size = cur.size.max(1);
                        let slice_colors = slice_palette(pal);
                        let mut chart_items: Vec<(Option<usize>, String, u64, bool, Color32)> =
                            Vec::new();
                        let mut top_sum = 0u64;
                        for (idx, child) in cur.children.iter().enumerate().take(7) {
                            if child.size == 0 {
                                continue;
                            }
                            let col = slice_colors[chart_items.len() % 7];
                            chart_items.push((
                                Some(idx),
                                child.name.clone(),
                                child.size,
                                child.is_dir,
                                col,
                            ));
                            top_sum = top_sum.saturating_add(child.size);
                        }
                        if cur.size > top_sum {
                            chart_items.push((
                                None,
                                if en { "Others".into() } else { "其他".into() },
                                cur.size - top_sum,
                                false,
                                slice_colors[7],
                            ));
                        }

                        egui::Frame::none()
                            .fill(pal.bg_canvas)
                            .inner_margin(Margin::symmetric(16.0, 4.0))
                            .show(ui, |ui| {
                                egui::Frame::none()
                                    .fill(pal.bg_card)
                                    .stroke(Stroke::new(1.0_f32, pal.border))
                                    .rounding(Rounding::same(10.0))
                                    .inner_margin(Margin::symmetric(14.0, 10.0))
                                    .show(ui, |ui| {
                                        ui.set_min_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 20.0;

                                            // Left: compact anti-aliased Donut Chart
                                            let chart_size = 148.0;
                                            let (chart_rect, chart_resp) = ui.allocate_exact_size(
                                                Vec2::splat(chart_size),
                                                Sense::click(),
                                            );
                                            let center = chart_rect.center();
                                            let outer_r = chart_size * 0.44;
                                            let inner_r = chart_size * 0.26;

                                            let sum_chart: u64 = chart_items
                                                .iter()
                                                .map(|(_, _, sz, _, _)| *sz)
                                                .sum::<u64>()
                                                .max(1);
                                            let mut hovered_idx: Option<usize> = None;
                                            if let Some(mouse) = chart_resp.hover_pos() {
                                                let dx = mouse.x - center.x;
                                                let dy = mouse.y - center.y;
                                                let dist = (dx * dx + dy * dy).sqrt();
                                                if dist >= inner_r && dist <= outer_r + 6.0 {
                                                    let mut angle =
                                                        dy.atan2(dx) + std::f32::consts::FRAC_PI_2;
                                                    if angle < 0.0 {
                                                        angle += TAU;
                                                    }
                                                    let mut acc = 0.0_f32;
                                                    for (i, (_, _, sz, _, _)) in
                                                        chart_items.iter().enumerate()
                                                    {
                                                        let span =
                                                            (*sz as f64 / sum_chart as f64) as f32
                                                                * TAU;
                                                        if angle >= acc && angle <= acc + span {
                                                            hovered_idx = Some(i);
                                                            break;
                                                        }
                                                        acc += span;
                                                    }
                                                }
                                            }

                                            let mut start = -std::f32::consts::FRAC_PI_2;
                                            for (i, (orig_opt, _name, sz, is_dir, col)) in
                                                chart_items.iter().enumerate()
                                            {
                                                let span =
                                                    (*sz as f64 / sum_chart as f64) as f32 * TAU;
                                                let is_hov = hovered_idx == Some(i);
                                                let r_out = if is_hov {
                                                    outer_r + 4.0
                                                } else {
                                                    outer_r
                                                };
                                                draw_donut_slice(
                                                    ui.painter(),
                                                    center,
                                                    inner_r,
                                                    r_out,
                                                    start,
                                                    start + span - 0.015,
                                                    *col,
                                                );
                                                if is_hov && chart_resp.clicked() && *is_dir {
                                                    if let Some(orig) = orig_opt {
                                                        drill_into = Some(*orig);
                                                    }
                                                }
                                                start += span;
                                            }

                                            ui.painter().text(
                                                Pos2::new(center.x, center.y - 7.0),
                                                egui::Align2::CENTER_CENTER,
                                                format_bytes(cur.size),
                                                egui::FontId::proportional(13.0),
                                                pal.text_primary,
                                            );
                                            ui.painter().text(
                                                Pos2::new(center.x, center.y + 10.0),
                                                egui::Align2::CENTER_CENTER,
                                                truncate_middle(&cur.name, 12),
                                                egui::FontId::proportional(10.5),
                                                pal.text_muted,
                                            );

                                            if let Some(hi) = hovered_idx {
                                                let (_, name, sz, is_dir, _) = &chart_items[hi];
                                                let pct = (*sz as f64 / total_size as f64) * 100.0;
                                                let tip = if *is_dir {
                                                    let open_hint = if en {
                                                        "Click to open folder"
                                                    } else {
                                                        "点击展开此目录"
                                                    };
                                                    format!(
                                                        "{name}\n{} ({pct:.1}%)\n{open_hint}",
                                                        format_bytes(*sz)
                                                    )
                                                } else {
                                                    format!(
                                                        "{name}\n{} ({pct:.1}%)",
                                                        format_bytes(*sz)
                                                    )
                                                };
                                                chart_resp.on_hover_text(tip);
                                            }

                                            // Right: compact interactive legend
                                            ui.vertical(|ui| {
                                                ui.spacing_mut().item_spacing.y = 2.0;
                                                ui.label(
                                                    egui::RichText::new(if en {
                                                        "Space Breakdown (click slice or item to open)"
                                                    } else {
                                                        "空间占用分布（点击饼图扇区或图例展开）"
                                                    })
                                                    .size(12.0)
                                                    .strong()
                                                    .color(pal.text_secondary),
                                                );
                                                for (orig_opt, name, sz, is_dir, col) in
                                                    &chart_items
                                                {
                                                    let pct =
                                                        (*sz as f64 / total_size as f64) * 100.0;
                                                    let row_w = ui.available_width().max(220.0);
                                                    let (rr, rresp) = ui.allocate_exact_size(
                                                        Vec2::new(row_w, 19.0),
                                                        if *is_dir {
                                                            Sense::click()
                                                        } else {
                                                            Sense::hover()
                                                        },
                                                    );
                                                    if rresp.hovered() && *is_dir {
                                                        ui.painter().rect_filled(
                                                            rr,
                                                            Rounding::same(4.0),
                                                            pal.bg_row_hover,
                                                        );
                                                    }
                                                    let dot = Rect::from_center_size(
                                                        Pos2::new(rr.left() + 7.0, rr.center().y),
                                                        Vec2::splat(8.5),
                                                    );
                                                    ui.painter().rect_filled(
                                                        dot,
                                                        Rounding::same(2.0),
                                                        *col,
                                                    );
                                                    let right_txt = format!(
                                                        "{}  ({pct:.1}%)",
                                                        format_bytes(*sz)
                                                    );
                                                    let right_gal = ui.painter().layout_no_wrap(
                                                        right_txt.clone(),
                                                        egui::FontId::proportional(11.4),
                                                        pal.text_muted,
                                                    );
                                                    let right_w = right_gal.size().x + 12.0;
                                                    paint_clipped_middle(
                                                        ui.painter(),
                                                        Pos2::new(rr.left() + 18.0, rr.center().y),
                                                        (rr.right() - right_w).max(rr.left() + 60.0),
                                                        name,
                                                        egui::FontId::proportional(11.9),
                                                        if *is_dir {
                                                            pal.text_primary
                                                        } else {
                                                            pal.text_secondary
                                                        },
                                                    );
                                                    ui.painter().galley(
                                                        Pos2::new(
                                                            rr.right() - 6.0 - right_gal.size().x,
                                                            rr.center().y - right_gal.size().y * 0.5,
                                                        ),
                                                        right_gal,
                                                        pal.text_muted,
                                                    );
                                                    if *is_dir && rresp.clicked() {
                                                        if let Some(orig) = orig_opt {
                                                            drill_into = Some(*orig);
                                                        }
                                                    }
                                                }
                                            });
                                        });
                                    });
                            });
                    }
                }

                // 3. Full Directory Path Bar (always visible above search & list)
                if let Some(tree) = self.disk_tree.clone() {
                    let cur = tree.resolve_by_indices(&self.disk_nav_path);
                    let current_path = cur.path.clone();
                    let full_path_str = current_path.to_string_lossy().to_string();
                    let mut crumbs: Vec<(String, usize)> = vec![(tree.name.clone(), 0)];
                    let mut cur_walk = &tree;
                    for (depth, &idx) in self.disk_nav_path.iter().enumerate() {
                        if let Some(next) = cur_walk.children.get(idx) {
                            crumbs.push((next.name.clone(), depth + 1));
                            cur_walk = next;
                        } else {
                            break;
                        }
                    }
                    egui::Frame::none()
                        .fill(pal.bg_canvas)
                        .inner_margin(Margin::symmetric(16.0, 2.0))
                        .show(ui, |ui| {
                            egui::Frame::none()
                                .fill(pal.bg_card)
                                .stroke(Stroke::new(1.0_f32, pal.border))
                                .rounding(Rounding::same(10.0))
                                .inner_margin(Margin::symmetric(12.0, 5.0))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing.x = 4.0;
                                        for (i, (label, target_len)) in crumbs.iter().enumerate() {
                                            if i > 0 {
                                                ui.label(
                                                    egui::RichText::new("›").color(pal.text_muted),
                                                );
                                            }
                                            let is_last = i + 1 == crumbs.len();
                                            if compact_pill_button(ui, pal, label, is_last)
                                                .clicked()
                                                && !is_last
                                            {
                                                self.disk_nav_path.truncate(*target_len);
                                            }
                                        }
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(&full_path_str)
                                                .size(11.4)
                                                .color(pal.text_muted),
                                        );
                                    });
                                });
                        });
                }

                self.render_search_bar(ui, pal, s.search_placeholder);

                // 4. Sortable Directory/File List Card (expands freely inside page ScrollArea)
                egui::Frame::none()
                    .fill(pal.bg_canvas)
                    .inner_margin(Margin {
                        left: 16.0,
                        right: 16.0,
                        top: 2.0,
                        bottom: 14.0,
                    })
                    .show(ui, |ui| {
                        egui::Frame::none()
                            .fill(pal.bg_card)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .rounding(Rounding::same(10.0))
                            .inner_margin(Margin::same(1.0))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                let Some(tree) = &self.disk_tree else {
                                    let msg = if self.busy {
                                        s.disk_empty_busy
                                    } else if en {
                                        "Select a drive above and click Analyze to build the space pie chart."
                                    } else {
                                        "选择上方盘符并点击「开始分析」，将自动生成空间占用饼图与目录结构。"
                                    };
                                    render_empty_state(ui, pal, msg);
                                    return;
                                };

                                let cur = tree.resolve_by_indices(&self.disk_nav_path);
                                let parent_size = cur.size.max(1);

                                let visible: Vec<(usize, &DiskNode)> = cur
                                    .children
                                    .iter()
                                    .enumerate()
                                    .filter(|(_, c)| {
                                        let dir_ok = !self.disk_only_dirs || c.is_dir;
                                        let q_ok = query.is_empty()
                                            || c.name.to_lowercase().contains(&query)
                                            || c.path.to_string_lossy().to_lowercase().contains(&query);
                                        dir_ok && q_ok
                                    })
                                    .collect();

                                if visible.is_empty() {
                                    render_empty_state(ui, pal, s.disk_empty_dir);
                                    return;
                                }

                                for (orig_idx, child) in visible {
                                    let ratio =
                                        (child.size as f64 / parent_size as f64).clamp(0.0, 1.0)
                                            as f32;
                                    let pct_text = format!("{:.1}%", ratio * 100.0);
                                    let row_w = ui.available_width();
                                    let row_h = 42.0;
                                    let (rect, resp) = ui.allocate_exact_size(
                                        Vec2::new(row_w, row_h),
                                        Sense::click(),
                                    );

                        if resp.hovered() {
                            ui.painter()
                                .rect_filled(rect, Rounding::ZERO, pal.bg_row_hover);
                        }

                        let bar_margin = 14.0;
                        let track_w = (rect.width() - bar_margin * 2.0).max(40.0);
                        let track_rect = Rect::from_min_size(
                            Pos2::new(rect.left() + bar_margin, rect.bottom() - 4.0),
                            Vec2::new(track_w, 2.5),
                        );
                        ui.painter()
                            .rect_filled(track_rect, Rounding::same(1.5), pal.border_light);
                        if ratio > 0.002 {
                            let fill_w = (track_w * ratio).max(4.0);
                            let accent_line = if child.is_dir { pal.accent } else { pal.orange };
                            ui.painter().rect_filled(
                                Rect::from_min_size(track_rect.left_top(), Vec2::new(fill_w, 2.5)),
                                Rounding::same(1.5),
                                accent_line,
                            );
                        }

                        let inner = Rect::from_min_max(
                            Pos2::new(rect.left() + 14.0, rect.top()),
                            Pos2::new(
                                (rect.right() - 14.0).max(rect.left() + 80.0),
                                rect.bottom() - 3.0,
                            ),
                        );
                        let right_w = 330.0_f32.min(inner.width() * 0.56);
                        let left_rect = Rect::from_min_max(
                            inner.left_top(),
                            Pos2::new(
                                (inner.right() - right_w - 8.0).max(inner.left() + 80.0),
                                inner.bottom(),
                            ),
                        );
                        let right_rect = Rect::from_min_max(
                            Pos2::new(inner.right() - right_w, inner.top()),
                            inner.right_bottom(),
                        );

                        let mut left_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(left_rect)
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        left_ui.spacing_mut().item_spacing.x = 8.0;
                        if child.is_dir {
                            draw_square_tag(&mut left_ui, if en { "DIR" } else { "目录" }, pal.accent);
                        } else {
                            draw_square_tag(
                                &mut left_ui,
                                if en { "FILE" } else { "文件" },
                                pal.text_muted,
                            );
                        }

                        let row_label = egui::Label::new(
                            egui::RichText::new(&child.name)
                                .size(13.2)
                                .strong()
                                .color(pal.text_primary),
                        )
                        .truncate();
                        let label_resp = left_ui.add(row_label);
                        if !child.hard_link_entries.is_empty() {
                            label_resp.on_hover_text(child.hard_link_entries.join("\n"));
                        }

                        if child.is_hard_link_secondary {
                            status_badge(
                                &mut left_ui,
                                if en { "Shared Link" } else { "共享引用" },
                                pal.amber,
                            );
                        } else if child.hard_link_count > 1 {
                            status_badge(
                                &mut left_ui,
                                &if en {
                                    format!("Hard Links ×{}", child.hard_link_count)
                                } else {
                                    format!("多处引用 ×{}", child.hard_link_count)
                                },
                                pal.purple,
                            );
                        }

                        if child.is_dir && child.has_subdirs() {
                            left_ui.label(
                                egui::RichText::new("›").size(14.0).color(pal.text_muted),
                            );
                        }

                        let mut right_ui = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(right_rect)
                                .layout(egui::Layout::right_to_left(egui::Align::Center)),
                        );
                        let path_str = child.path.to_string_lossy().to_string();
                        if compact_pill_button(&mut right_ui, pal, s.btn_open_dir, false)
                            .on_hover_text(&path_str)
                            .clicked()
                        {
                            if child.is_dir {
                                open_folder_in_explorer(&child.path);
                            } else {
                                open_file_in_explorer(&path_str);
                            }
                        }
                        right_ui.add_space(4.0);
                        if compact_pill_button(
                            &mut right_ui,
                            pal,
                            if en { "Copy" } else { "复制" },
                            false,
                        )
                        .clicked()
                        {
                            ui.ctx().copy_text(path_str.clone());
                            self.toast = Some((
                                if en {
                                    format!("Copied path: {path_str}")
                                } else {
                                    format!("已复制路径：{path_str}")
                                },
                                ToastKind::Info,
                            ));
                        }
                        let is_protected_root = self.disk_nav_path.is_empty()
                            && matches!(
                                child.name.to_ascii_lowercase().as_str(),
                                "windows"
                                    | "program files"
                                    | "program files (x86)"
                                    | "$recycle.bin"
                                    | "system volume information"
                                    | "recovery"
                                    | "boot"
                                    | "efi"
                            );
                        if child.is_dir && !is_protected_root {
                            right_ui.add_space(4.0);
                            if compact_pill_button(
                                &mut right_ui,
                                pal,
                                if en { "Migrate" } else { "迁移" },
                                false,
                            )
                            .clicked()
                            {
                                migrate_path = Some(child.path.clone());
                            }
                        }
                        right_ui.add_space(6.0);
                        right_ui.label(
                            egui::RichText::new(format_bytes(child.size))
                                .size(12.8)
                                .strong()
                                .color(pal.green),
                        );
                        right_ui.add_space(6.0);
                        draw_subtle_tag(&mut right_ui, pal, &pct_text);

                                    if resp.double_clicked()
                                        && child.is_dir
                                        && !child.children.is_empty()
                                    {
                                        drill_into = Some(orig_idx);
                                    }
                                }
                            });
                    });
            });

        if let Some(idx) = drill_into {
            self.disk_nav_path.push(idx);
            self.search_query.clear();
        }
        if let Some(path) = migrate_path {
            self.mig_source_input = path.to_string_lossy().into_owned();
            self.mig_precheck = None;
            self.tab = ActiveTab::Migration;
            self.toast = None;
            self.hero_status = None;
            self.hero_status_hint = None;
            self.search_query.clear();
            if !self.mig_target_input.trim().is_empty() && !self.busy {
                self.start_migration_precheck();
            }
        }
    }
}
