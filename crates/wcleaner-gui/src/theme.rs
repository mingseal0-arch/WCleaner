use eframe::egui::{self, Color32, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2, Visuals};
use std::f32::consts::TAU;
use wcleaner_core::settings::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_page: Color32,
    pub bg_surface: Color32,
    pub bg_subtle: Color32,
    pub bg_row_selected: Color32,
    pub bg_row_hover: Color32,
    pub border: Color32,
    pub border_light: Color32,
    pub text_primary: Color32,
    pub text_secondary: Color32,
    pub text_muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub seg_active_bg: Color32,
    pub seg_active_text: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub purple: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_page: Color32::WHITE,
            bg_surface: Color32::from_rgb(248, 250, 252),
            bg_subtle: Color32::from_rgb(241, 244, 249),
            bg_row_selected: Color32::from_rgb(239, 246, 255),
            bg_row_hover: Color32::from_rgb(246, 248, 252),
            border: Color32::from_rgb(226, 232, 240),
            border_light: Color32::from_rgb(238, 242, 247),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(71, 85, 105),
            text_muted: Color32::from_rgb(148, 163, 184),
            accent: Color32::from_rgb(37, 99, 235),
            accent_soft: Color32::from_rgb(239, 246, 255),
            accent_border: Color32::from_rgb(147, 197, 253),
            seg_active_bg: Color32::from_rgb(15, 23, 42),
            seg_active_text: Color32::WHITE,
            green: Color32::from_rgb(22, 163, 74),
            orange: Color32::from_rgb(234, 88, 12),
            red: Color32::from_rgb(220, 38, 38),
            purple: Color32::from_rgb(124, 58, 237),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_page: Color32::from_rgb(18, 21, 28),
            bg_surface: Color32::from_rgb(24, 28, 38),
            bg_subtle: Color32::from_rgb(31, 36, 48),
            bg_row_selected: Color32::from_rgb(27, 42, 72),
            bg_row_hover: Color32::from_rgb(28, 33, 44),
            border: Color32::from_rgb(46, 53, 68),
            border_light: Color32::from_rgb(36, 42, 55),
            text_primary: Color32::from_rgb(241, 245, 249),
            text_secondary: Color32::from_rgb(166, 178, 198),
            text_muted: Color32::from_rgb(108, 120, 140),
            accent: Color32::from_rgb(59, 130, 246),
            accent_soft: Color32::from_rgb(29, 46, 78),
            accent_border: Color32::from_rgb(59, 130, 246),
            seg_active_bg: Color32::from_rgb(241, 245, 249),
            seg_active_text: Color32::from_rgb(15, 23, 42),
            green: Color32::from_rgb(52, 211, 153),
            orange: Color32::from_rgb(251, 146, 60),
            red: Color32::from_rgb(248, 113, 113),
            purple: Color32::from_rgb(167, 139, 250),
        }
    }

    pub fn for_ctx(ctx: &egui::Context) -> Self {
        if ctx.style().visuals.dark_mode {
            Self::dark()
        } else {
            Self::light()
        }
    }
}

pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let dark = matches!(mode, ThemeMode::Dark);
    let pal = if dark {
        Palette::dark()
    } else {
        Palette::light()
    };

    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = pal.bg_page;
    visuals.window_fill = pal.bg_page;
    visuals.extreme_bg_color = pal.bg_page;
    visuals.faint_bg_color = pal.bg_surface;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.window_rounding = Rounding::same(12.0);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    let r = Rounding::same(8.0);
    visuals.widgets.noninteractive.rounding = r;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.rounding = r;
    visuals.widgets.inactive.bg_fill = pal.bg_page;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_page;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.hovered.rounding = r;
    visuals.widgets.hovered.bg_fill = pal.bg_subtle;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent_border);
    visuals.widgets.active.rounding = r;
    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(11.0, 5.5);
    style.spacing.window_margin = Margin::same(14.0);
    ctx.set_style(style);
}

// --- Custom Vector Graphics (Zero Emoji / Zero Tofu) -------------------------

/// Draws the circular royal-blue brand logo badge (top-left, like RealVPN's 'T' circle).
pub fn draw_brand_badge(ui: &mut egui::Ui, pal: Palette) {
    let size = Vec2::splat(32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let halo = Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 36);
    p.circle_filled(c, 16.0, halo);
    p.circle_filled(c, 13.0, pal.accent);
    p.text(
        c + Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        "W",
        egui::FontId::proportional(15.5),
        Color32::WHITE,
    );
}

/// Draws the subtle dot-matrix background pattern behind the Hero card (matching Screenshot 2).
pub fn draw_hero_dot_matrix(painter: &egui::Painter, rect: Rect, pal: Palette) {
    let dot_color = if pal.dark {
        Color32::from_rgba_unmultiplied(147, 197, 253, 24)
    } else {
        Color32::from_rgba_unmultiplied(59, 130, 246, 30)
    };
    let step = 8.0;
    let start_x = rect.left() + 62.0;
    let end_x = (rect.right() - 130.0).max(start_x);
    let start_y = rect.top() + 10.0;
    let end_y = rect.bottom() - 8.0;

    let mut y = start_y;
    let mut row = 0usize;
    while y < end_y {
        let mut x = start_x;
        let mut col = 0usize;
        while x < end_x {
            // Organic soft cluster mask (world-map-like dotted feel)
            let wave = ((col as f32 * 0.28).sin() + (row as f32 * 0.45).cos()) * 0.5;
            if wave > -0.18 {
                painter.circle_filled(Pos2::new(x, y), 1.35, dot_color);
            }
            x += step;
            col += 1;
        }
        y += step;
        row += 1;
    }
}

/// Draws the signature circular radar/globe orb on the right of the Hero card.
/// Clicking it triggers the primary action (Scan / Clean).
pub fn draw_hero_orb(ui: &mut egui::Ui, pal: Palette, busy: bool, time: f64) -> egui::Response {
    let size = Vec2::splat(98.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let c = rect.center();

    let outer_r = 44.0;
    let mid_r = 35.0;
    let inner_r = 25.0;

    // Soft outer tint
    let ring_tint = Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 22);
    p.circle_filled(c, outer_r, ring_tint);
    p.circle_stroke(c, outer_r, Stroke::new(1.0_f32, pal.accent_border));

    // Tick marks around outer ring
    let spin = if busy { (time * 1.8) as f32 } else { 0.0 };
    for i in 0..16 {
        let ang = (i as f32 / 16.0) * TAU + spin * 0.25;
        let len = if i % 4 == 0 { 5.0 } else { 2.5 };
        let a = c + Vec2::angled(ang) * (outer_r - len);
        let b = c + Vec2::angled(ang) * outer_r;
        p.line_segment([a, b], Stroke::new(1.2_f32, pal.accent_border));
    }

    // Middle ring
    p.circle_stroke(
        c,
        mid_r,
        Stroke::new(
            1.2_f32,
            Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 90),
        ),
    );

    // Core glowing blue globe
    let core_fill = if resp.hovered() {
        Color32::from_rgb(29, 78, 216)
    } else {
        pal.accent
    };
    p.circle_filled(c, inner_r, core_fill);

    // Latitude / longitude arcs inside globe (stylized clean vector)
    let line_c = Color32::from_rgba_unmultiplied(255, 255, 255, 195);
    p.circle_stroke(c, inner_r - 1.0, Stroke::new(1.2_f32, line_c));
    p.line_segment(
        [c + Vec2::new(-inner_r + 3.0, 0.0), c + Vec2::new(inner_r - 3.0, 0.0)],
        Stroke::new(1.1_f32, line_c),
    );
    p.line_segment(
        [c + Vec2::new(0.0, -inner_r + 3.0), c + Vec2::new(0.0, inner_r - 3.0)],
        Stroke::new(1.1_f32, line_c),
    );
    // Curved meridian hint
    let mut pts_l = Vec::with_capacity(13);
    let mut pts_r = Vec::with_capacity(13);
    for i in 0..=12 {
        let t = (i as f32 / 12.0) * std::f32::consts::PI - std::f32::consts::FRAC_PI_2;
        let y = t.sin() * (inner_r - 2.0);
        let x = t.cos() * (inner_r * 0.48);
        pts_l.push(c + Vec2::new(-x, y));
        pts_r.push(c + Vec2::new(x, y));
    }
    p.add(egui::Shape::line(pts_l, Stroke::new(1.1_f32, line_c)));
    p.add(egui::Shape::line(pts_r, Stroke::new(1.1_f32, line_c)));

    // Orbiting satellite dot (rotates while busy, rests on bottom-right when idle)
    let orb_ang = if busy { spin } else { 0.35 };
    let sat = c + Vec2::angled(orb_ang) * mid_r;
    p.circle_filled(sat, 4.0, pal.accent);
    p.circle_stroke(sat, 6.0, Stroke::new(1.2_f32, pal.accent_border));

    resp
}

/// Draws the tiny blue sparkline wave used in the Hero metrics row.
pub fn draw_mini_sparkline(ui: &mut egui::Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(44.0, 14.0), Sense::hover());
    let p = ui.painter();
    let heights = [0.2, 0.22, 0.25, 0.2, 0.85, 0.35, 0.55, 0.25, 0.22, 0.2];
    let n = heights.len() - 1;
    let pts: Vec<Pos2> = heights
        .iter()
        .enumerate()
        .map(|(i, &h)| {
            let x = rect.left() + (i as f32 / n as f32) * rect.width();
            let y = rect.bottom() - h * rect.height();
            Pos2::new(x, y)
        })
        .collect();
    p.add(egui::Shape::line(pts, Stroke::new(1.6_f32, pal.accent)));
}

/// Draws the tiny blue ring gauge used in the Hero metrics row.
pub fn draw_mini_ring(ui: &mut egui::Ui, pal: Palette) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(14.0), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    p.circle_stroke(c, 5.2, Stroke::new(2.2_f32, pal.accent_border));
    let mut arc = Vec::with_capacity(14);
    for i in 0..=13 {
        let a = -1.2 + (i as f32 / 13.0) * 4.4;
        arc.push(c + Vec2::angled(a) * 5.2);
    }
    p.add(egui::Shape::line(arc, Stroke::new(2.2_f32, pal.accent)));
}

#[derive(Clone, Copy)]
pub enum VecIcon {
    Gear,
    Code,
    Search,
    Bolt,
    Sliders,
    Sort,
    Globe,
    Layers,
    Spark,
    Wrench,
    Moon,
    Sun,
    Trash,
    Folder,
}

/// Draws a crisp 14x14 vector icon using `egui::Painter`.
pub fn draw_vec_icon(painter: &egui::Painter, rect: Rect, icon: VecIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let st = Stroke::new(1.5_f32, color);

    match icon {
        VecIcon::Gear => {
            painter.circle_stroke(c, r * 0.65, st);
            painter.circle_stroke(c, r * 0.25, st);
            for i in 0..6 {
                let a = (i as f32 / 6.0) * TAU;
                painter.line_segment(
                    [c + Vec2::angled(a) * (r * 0.72), c + Vec2::angled(a) * (r * 1.08)],
                    Stroke::new(1.6_f32, color),
                );
            }
        }
        VecIcon::Code => {
            let dx = r * 0.55;
            let dy = r * 0.45;
            painter.line_segment([c + Vec2::new(-dx, 0.0), c + Vec2::new(-dx * 0.2, -dy)], st);
            painter.line_segment([c + Vec2::new(-dx, 0.0), c + Vec2::new(-dx * 0.2, dy)], st);
            painter.line_segment([c + Vec2::new(dx, 0.0), c + Vec2::new(dx * 0.2, -dy)], st);
            painter.line_segment([c + Vec2::new(dx, 0.0), c + Vec2::new(dx * 0.2, dy)], st);
        }
        VecIcon::Search => {
            let gc = c + Vec2::new(-r * 0.18, -r * 0.18);
            painter.circle_stroke(gc, r * 0.62, st);
            painter.line_segment(
                [gc + Vec2::new(r * 0.45, r * 0.45), c + Vec2::new(r * 0.95, r * 0.95)],
                Stroke::new(1.7_f32, color),
            );
        }
        VecIcon::Bolt => {
            let pts = vec![
                c + Vec2::new(r * 0.15, -r * 0.95),
                c + Vec2::new(-r * 0.55, r * 0.05),
                c + Vec2::new(r * 0.05, r * 0.05),
                c + Vec2::new(-r * 0.15, r * 0.95),
                c + Vec2::new(r * 0.55, -r * 0.05),
                c + Vec2::new(-r * 0.05, -r * 0.05),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        VecIcon::Sliders => {
            for (y_off, dot_x) in [(-r * 0.48, -r * 0.25), (r * 0.48, r * 0.3)] {
                painter.line_segment(
                    [c + Vec2::new(-r * 0.85, y_off), c + Vec2::new(r * 0.85, y_off)],
                    st,
                );
                painter.circle_filled(c + Vec2::new(dot_x, y_off), 2.3, color);
            }
        }
        VecIcon::Sort => {
            painter.line_segment([c + Vec2::new(-r * 0.75, -r * 0.5), c + Vec2::new(r * 0.75, -r * 0.5)], st);
            painter.line_segment([c + Vec2::new(-r * 0.75, 0.0), c + Vec2::new(r * 0.35, 0.0)], st);
            painter.line_segment([c + Vec2::new(-r * 0.75, r * 0.5), c + Vec2::new(0.0, r * 0.5)], st);
        }
        VecIcon::Globe => {
            painter.circle_stroke(c, r * 0.85, st);
            painter.line_segment([c + Vec2::new(-r * 0.82, 0.0), c + Vec2::new(r * 0.82, 0.0)], Stroke::new(1.1_f32, color));
            painter.line_segment([c + Vec2::new(0.0, -r * 0.82), c + Vec2::new(0.0, r * 0.82)], Stroke::new(1.1_f32, color));
        }
        VecIcon::Layers => {
            let w = r * 0.85;
            let h = r * 0.45;
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(-1.5, -1.5), Vec2::new(w * 1.4, h * 2.2)),
                Rounding::same(2.0),
                st,
            );
            painter.line_segment(
                [c + Vec2::new(-w * 0.3, h * 1.4), c + Vec2::new(w * 0.9, h * 1.4)],
                st,
            );
            painter.line_segment(
                [c + Vec2::new(w * 0.9, h * 1.4), c + Vec2::new(w * 0.9, -h * 0.4)],
                st,
            );
        }
        VecIcon::Spark => {
            painter.line_segment([c + Vec2::new(0.0, -r), c + Vec2::new(0.0, r)], st);
            painter.line_segment([c + Vec2::new(-r, 0.0), c + Vec2::new(r, 0.0)], st);
            let d = r * 0.58;
            painter.line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], Stroke::new(1.2_f32, color));
            painter.line_segment([c + Vec2::new(d, -d), c + Vec2::new(-d, d)], Stroke::new(1.2_f32, color));
        }
        VecIcon::Wrench => {
            painter.line_segment(
                [c + Vec2::new(-r * 0.7, r * 0.7), c + Vec2::new(r * 0.45, -r * 0.45)],
                Stroke::new(2.0_f32, color),
            );
            painter.circle_stroke(c + Vec2::new(r * 0.5, -r * 0.5), r * 0.38, st);
        }
        VecIcon::Moon => {
            let mut pts = Vec::with_capacity(14);
            for i in 0..=13 {
                let a = 0.6 + (i as f32 / 13.0) * 4.5;
                pts.push(c + Vec2::angled(a) * (r * 0.8));
            }
            painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, color)));
        }
        VecIcon::Sun => {
            painter.circle_stroke(c, r * 0.45, st);
            for i in 0..8 {
                let a = (i as f32 / 8.0) * TAU;
                painter.line_segment(
                    [c + Vec2::angled(a) * (r * 0.68), c + Vec2::angled(a) * (r * 0.98)],
                    Stroke::new(1.3_f32, color),
                );
            }
        }
        VecIcon::Trash => {
            painter.line_segment([c + Vec2::new(-r * 0.75, -r * 0.55), c + Vec2::new(r * 0.75, -r * 0.55)], st);
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(0.0, r * 0.15), Vec2::new(r * 1.15, r * 1.25)),
                Rounding::same(2.0),
                st,
            );
        }
        VecIcon::Folder => {
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(0.0, r * 0.15), Vec2::new(r * 1.65, r * 1.15)),
                Rounding::same(2.0),
                st,
            );
            painter.line_segment(
                [c + Vec2::new(-r * 0.8, -r * 0.42), c + Vec2::new(-r * 0.15, -r * 0.42)],
                Stroke::new(2.0_f32, color),
            );
        }
    }
}

/// Top-bar icon-only button (clean hover background).
pub fn icon_button(ui: &mut egui::Ui, pal: Palette, icon: VecIcon, active: bool, tooltip: &str) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    if active {
        ui.painter().rect_filled(rect, Rounding::same(7.0), pal.accent_soft);
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, Rounding::same(7.0), pal.bg_subtle);
    }
    let col = if active { pal.accent } else { pal.text_secondary };
    draw_vec_icon(ui.painter(), rect.shrink(6.0), icon, col);
    resp.on_hover_text(tooltip)
}

/// Outlined pill action button with leading vector icon (matches `⚡ 测速`, `标准`, `排序` in Screenshot 2).
pub fn action_pill_button(
    ui: &mut egui::Ui,
    pal: Palette,
    icon: VecIcon,
    icon_color: Color32,
    label: &str,
    highlighted: bool,
    danger: bool,
    enabled: bool,
) -> egui::Response {
    let text_color = if !enabled {
        pal.text_muted
    } else if danger {
        pal.red
    } else if highlighted {
        pal.accent
    } else {
        pal.text_primary
    };
    let bg = if !enabled {
        pal.bg_surface
    } else if danger {
        Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 20)
    } else if highlighted {
        pal.accent_soft
    } else {
        pal.bg_page
    };
    let border = if !enabled {
        pal.border_light
    } else if danger {
        Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 120)
    } else if highlighted {
        pal.accent
    } else {
        pal.border
    };

    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(13.0),
        text_color,
    );
    let desired = Vec2::new(galley.size().x + 34.0, 29.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let fill = if enabled && resp.hovered() && !highlighted && !danger {
        pal.bg_subtle
    } else {
        bg
    };
    ui.painter()
        .rect(rect, Rounding::same(8.0), fill, Stroke::new(1.0_f32, border));

    let icon_rect = Rect::from_center_size(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Vec2::splat(13.0),
    );
    let ic = if enabled { icon_color } else { pal.text_muted };
    draw_vec_icon(ui.painter(), icon_rect, icon, ic);
    ui.painter().galley(
        Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
        galley,
        text_color,
    );
    resp
}

/// Segmented pill control (exact match to `规则 | 全局 | 直连` with solid dark active pill!).
pub fn segmented_pills<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::none()
        .fill(pal.bg_subtle)
        .rounding(Rounding::same(9.0))
        .inner_margin(Margin::same(3.0))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for &(val, label) in options {
                    let active = *current == val;
                    let text_col = if active {
                        pal.seg_active_text
                    } else {
                        pal.text_secondary
                    };
                    let galley = ui.painter().layout_no_wrap(
                        label.to_string(),
                        egui::FontId::proportional(13.0),
                        text_col,
                    );
                    let desired = Vec2::new(galley.size().x + 22.0, 26.0);
                    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
                    if active {
                        ui.painter()
                            .rect_filled(rect, Rounding::same(7.0), pal.seg_active_bg);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            Rounding::same(7.0),
                            Color32::from_rgba_unmultiplied(128, 128, 128, 22),
                        );
                    }
                    ui.painter().galley(
                        Pos2::new(
                            rect.center().x - galley.size().x * 0.5,
                            rect.center().y - galley.size().y * 0.5,
                        ),
                        galley,
                        text_col,
                    );
                    if resp.clicked() && !active {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Draws a crisp 16x16 vector checkbox (blue filled + white check when ticked).
pub fn draw_vector_checkbox(ui: &mut egui::Ui, pal: Palette, checked: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    let p = ui.painter();
    if checked {
        p.rect_filled(rect, Rounding::same(4.0), pal.accent);
        let c = rect.center();
        let st = Stroke::new(1.8_f32, Color32::WHITE);
        p.line_segment([c + Vec2::new(-3.8, 0.2), c + Vec2::new(-1.0, 3.0)], st);
        p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.2, -3.0)], st);
    } else {
        p.rect(
            rect,
            Rounding::same(4.0),
            pal.bg_page,
            Stroke::new(1.3_f32, pal.border),
        );
    }
}

/// Draws a rounded colored square badge (`WIN`, `CN`, `AI`, `DUP`) like `GL` in Screenshot 2.
pub fn draw_square_tag(ui: &mut egui::Ui, text: &str, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(32.0, 22.0), Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(5.0), color);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::FontId::proportional(11.0),
        Color32::WHITE,
    );
}

/// Draws a subtle grey pill tag (like `VLESS` in Screenshot 2).
pub fn draw_subtle_tag(ui: &mut egui::Ui, pal: Palette, text: &str) {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(11.5),
        pal.text_secondary,
    );
    let desired = Vec2::new(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect_filled(rect, Rounding::same(5.0), pal.bg_subtle);
    ui.painter().galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5),
        galley,
        pal.text_secondary,
    );
}
