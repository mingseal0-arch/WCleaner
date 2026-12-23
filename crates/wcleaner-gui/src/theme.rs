use eframe::egui::{self, Color32, Margin, Pos2, Rect, Rounding, Sense, Stroke, Vec2, Visuals};
use std::f32::consts::TAU;
use wcleaner_core::settings::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg_canvas: Color32,
    pub bg_card: Color32,
    pub bg_sidebar: Color32,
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
    pub accent_hover: Color32,
    pub accent_soft: Color32,
    pub accent_border: Color32,
    pub seg_active_bg: Color32,
    pub seg_active_text: Color32,
    pub seg_track_bg: Color32,
    pub seg_track_border: Color32,
    pub green: Color32,
    pub orange: Color32,
    pub red: Color32,
    pub purple: Color32,
    pub teal: Color32,
    pub amber: Color32,
}

impl Palette {
    pub fn light() -> Self {
        Self {
            dark: false,
            bg_canvas: Color32::from_rgb(244, 247, 251),
            bg_card: Color32::WHITE,
            bg_sidebar: Color32::from_rgb(239, 243, 249),
            bg_page: Color32::WHITE,
            bg_surface: Color32::from_rgb(248, 250, 252),
            bg_subtle: Color32::from_rgb(241, 244, 249),
            // Fluent-aligned palette (ref: ShiftSpaceTool FluentTheme.xaml):
            // Microsoft blue primary, Slate-700 secondary text, soft-blue
            // selection tint.
            bg_row_selected: Color32::from_rgb(235, 245, 255),
            bg_row_hover: Color32::from_rgb(246, 248, 252),
            border: Color32::from_rgb(226, 232, 240),
            border_light: Color32::from_rgb(238, 242, 247),
            text_primary: Color32::from_rgb(15, 23, 42),
            text_secondary: Color32::from_rgb(51, 65, 85),
            text_muted: Color32::from_rgb(148, 163, 184),
            accent: Color32::from_rgb(0, 120, 212),
            accent_hover: Color32::from_rgb(0, 90, 158),
            accent_soft: Color32::from_rgb(235, 245, 255),
            accent_border: Color32::from_rgb(191, 219, 254),
            seg_active_bg: Color32::from_rgb(15, 23, 42),
            seg_active_text: Color32::WHITE,
            // Visible-but-soft track so the segmented control reads as one unit
            // on the white page (bg_subtle alone is invisible there).
            seg_track_bg: Color32::from_rgb(238, 242, 246),
            seg_track_border: Color32::from_rgb(222, 228, 238),
            green: Color32::from_rgb(22, 163, 74),
            orange: Color32::from_rgb(234, 88, 12),
            red: Color32::from_rgb(220, 38, 38),
            purple: Color32::from_rgb(124, 58, 237),
            teal: Color32::from_rgb(13, 148, 136),
            amber: Color32::from_rgb(217, 119, 6),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            bg_canvas: Color32::from_rgb(16, 19, 26),
            bg_card: Color32::from_rgb(24, 28, 38),
            bg_sidebar: Color32::from_rgb(20, 24, 33),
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
            accent_hover: Color32::from_rgb(96, 165, 250),
            accent_soft: Color32::from_rgb(29, 46, 78),
            accent_border: Color32::from_rgb(59, 130, 246),
            seg_active_bg: Color32::from_rgb(241, 245, 249),
            seg_active_text: Color32::from_rgb(15, 23, 42),
            seg_track_bg: Color32::from_rgb(31, 36, 48),
            seg_track_border: Color32::from_rgb(46, 53, 68),
            green: Color32::from_rgb(52, 211, 153),
            orange: Color32::from_rgb(251, 146, 60),
            red: Color32::from_rgb(248, 113, 113),
            purple: Color32::from_rgb(167, 139, 250),
            teal: Color32::from_rgb(45, 212, 191),
            amber: Color32::from_rgb(250, 204, 21),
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
    visuals.extreme_bg_color = if dark {
        Color32::from_rgb(14, 17, 23)
    } else {
        Color32::WHITE
    };
    visuals.faint_bg_color = pal.bg_surface;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    let r = Rounding::same(8.0);
    visuals.widgets.noninteractive.rounding = r;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.rounding = r;
    visuals.widgets.inactive.bg_fill = pal.bg_page;
    visuals.widgets.inactive.weak_bg_fill = pal.bg_page;
    visuals.widgets.inactive.bg_stroke = Stroke::new(
        1.0_f32,
        if dark {
            pal.border
        } else {
            Color32::from_rgb(203, 213, 225)
        },
    );
    visuals.widgets.hovered.rounding = r;
    visuals.widgets.hovered.bg_fill = pal.bg_subtle;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent_border);
    visuals.widgets.active.rounding = r;
    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, pal.accent);

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 6.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = Margin::same(16.0);
    ctx.set_style(style);
}

/// Shared Fluent semantic status badge pill used across all views.
pub fn status_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    egui::Frame::none()
        .fill(color.gamma_multiply(0.11))
        .stroke(Stroke::new(1.0_f32, color.gamma_multiply(0.32)))
        .rounding(Rounding::same(6.0))
        .inner_margin(Margin::symmetric(8.0, 2.5))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).size(11.0).strong().color(color));
        });
}

/// Generates a crisp 32x32 royal-blue circular app icon for the Windows taskbar.
pub fn build_app_icon() -> egui::IconData {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];
    let center = (size as f32 - 1.0) * 0.5;
    let outer_r = 15.0_f32;
    let inner_r = 12.2_f32;

    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - center;
            let dy = y as f32 - center;
            let dist = (dx * dx + dy * dy).sqrt();
            let idx = (y * size + x) * 4;

            if dist <= inner_r {
                rgba[idx] = 37;
                rgba[idx + 1] = 99;
                rgba[idx + 2] = 235;
                rgba[idx + 3] = 255;
            } else if dist <= outer_r {
                let alpha =
                    ((outer_r - dist) / (outer_r - inner_r) * 140.0).clamp(0.0, 255.0) as u8;
                rgba[idx] = 96;
                rgba[idx + 1] = 165;
                rgba[idx + 2] = 250;
                rgba[idx + 3] = alpha;
            }
        }
    }

    let mut plot = |px: f32, py: f32| {
        for oy in -1..=1 {
            for ox in -1..=1 {
                let ix = (px.round() as i32 + ox).clamp(0, size as i32 - 1) as usize;
                let iy = (py.round() as i32 + oy).clamp(0, size as i32 - 1) as usize;
                let idx = (iy * size + ix) * 4;
                rgba[idx] = 255;
                rgba[idx + 1] = 255;
                rgba[idx + 2] = 255;
                rgba[idx + 3] = 255;
            }
        }
    };
    let segs = [
        ((9.0, 11.0), (12.0, 21.0)),
        ((12.0, 21.0), (15.5, 14.0)),
        ((15.5, 14.0), (19.0, 21.0)),
        ((19.0, 21.0), (22.0, 11.0)),
    ];
    for ((x0, y0), (x1, y1)) in segs {
        for step in 0..=20 {
            let t = step as f32 / 20.0;
            plot(x0 + (x1 - x0) * t, y0 + (y1 - y0) * t);
        }
    }

    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

/// Draws the circular royal-blue brand logo badge (merged top bar left).
pub fn draw_brand_badge(ui: &mut egui::Ui, pal: Palette) {
    let size = Vec2::splat(30.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let halo = Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 36);
    p.circle_filled(c, 15.0, halo);
    p.circle_filled(c, 12.0, pal.accent);
    p.text(
        c + Vec2::new(0.0, 0.5),
        egui::Align2::CENTER_CENTER,
        "W",
        egui::FontId::proportional(14.5),
        Color32::WHITE,
    );
}

#[derive(Clone, Copy)]
pub enum VecIcon {
    Gear,
    FileDoc,
    Search,
    Sliders,
    Sort,
    Shield,
    Layers,
    Wrench,
    Moon,
    Sun,
    Trash,
    AppRemove,
    Folder,
    Back,
    Ban,
    Check,
    Export,
    Import,
    WinMin,
    WinMax,
    WinClose,
}

/// Draws a crisp vector icon using `egui::Painter`.
pub fn draw_vec_icon(painter: &egui::Painter, rect: Rect, icon: VecIcon, color: Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44;
    let st = Stroke::new(1.5_f32, color);

    match icon {
        VecIcon::Gear => {
            painter.circle_stroke(c, r * 0.62, st);
            painter.circle_stroke(c, r * 0.24, st);
            for i in 0..6 {
                let a = (i as f32 / 6.0) * TAU;
                painter.line_segment(
                    [
                        c + Vec2::angled(a) * (r * 0.70),
                        c + Vec2::angled(a) * (r * 1.05),
                    ],
                    Stroke::new(1.6_f32, color),
                );
            }
        }
        VecIcon::FileDoc => {
            let doc = Rect::from_center_size(c, Vec2::new(r * 1.45, r * 1.75));
            painter.rect_stroke(doc, Rounding::same(2.0), st);
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.42, -r * 0.32),
                    c + Vec2::new(r * 0.42, -r * 0.32),
                ],
                Stroke::new(1.3_f32, color),
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.42, 0.05),
                    c + Vec2::new(r * 0.42, 0.05),
                ],
                Stroke::new(1.3_f32, color),
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.42, r * 0.42),
                    c + Vec2::new(r * 0.15, r * 0.42),
                ],
                Stroke::new(1.3_f32, color),
            );
        }
        VecIcon::Search => {
            let gc = c + Vec2::new(-r * 0.18, -r * 0.18);
            painter.circle_stroke(gc, r * 0.62, st);
            painter.line_segment(
                [
                    gc + Vec2::new(r * 0.45, r * 0.45),
                    c + Vec2::new(r * 0.95, r * 0.95),
                ],
                Stroke::new(1.7_f32, color),
            );
        }
        VecIcon::Sliders => {
            for (y_off, dot_x) in [(-r * 0.46, -r * 0.25), (r * 0.46, r * 0.3)] {
                painter.line_segment(
                    [
                        c + Vec2::new(-r * 0.85, y_off),
                        c + Vec2::new(r * 0.85, y_off),
                    ],
                    st,
                );
                painter.circle_filled(c + Vec2::new(dot_x, y_off), 2.3, color);
            }
        }
        VecIcon::Sort => {
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.75, -r * 0.5),
                    c + Vec2::new(r * 0.75, -r * 0.5),
                ],
                st,
            );
            painter.line_segment(
                [c + Vec2::new(-r * 0.75, 0.0), c + Vec2::new(r * 0.35, 0.0)],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.75, r * 0.5),
                    c + Vec2::new(0.0, r * 0.5),
                ],
                st,
            );
        }
        VecIcon::Shield => {
            let pts = vec![
                c + Vec2::new(0.0, -r * 0.95),
                c + Vec2::new(r * 0.82, -r * 0.55),
                c + Vec2::new(r * 0.68, r * 0.35),
                c + Vec2::new(0.0, r * 0.95),
                c + Vec2::new(-r * 0.68, r * 0.35),
                c + Vec2::new(-r * 0.82, -r * 0.55),
            ];
            painter.add(egui::Shape::closed_line(pts, st));
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.28, r * 0.02),
                    c + Vec2::new(-r * 0.04, r * 0.28),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.04, r * 0.28),
                    c + Vec2::new(r * 0.36, -r * 0.24),
                ],
                st,
            );
        }
        VecIcon::Layers => {
            let w = r * 0.82;
            let h = r * 0.45;
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(-1.5, -1.5), Vec2::new(w * 1.35, h * 2.1)),
                Rounding::same(2.0),
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-w * 0.25, h * 1.4),
                    c + Vec2::new(w * 0.88, h * 1.4),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(w * 0.88, h * 1.4),
                    c + Vec2::new(w * 0.88, -h * 0.35),
                ],
                st,
            );
        }
        VecIcon::Wrench => {
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.72, r * 0.72),
                    c + Vec2::new(r * 0.38, -r * 0.38),
                ],
                Stroke::new(2.0_f32, color),
            );
            painter.circle_stroke(c + Vec2::new(r * 0.46, -r * 0.46), r * 0.36, st);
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
                    [
                        c + Vec2::angled(a) * (r * 0.68),
                        c + Vec2::angled(a) * (r * 0.98),
                    ],
                    Stroke::new(1.3_f32, color),
                );
            }
        }
        VecIcon::Trash => {
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.75, -r * 0.55),
                    c + Vec2::new(r * 0.75, -r * 0.55),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.28, -r * 0.85),
                    c + Vec2::new(r * 0.28, -r * 0.85),
                ],
                st,
            );
            painter.rect_stroke(
                Rect::from_center_size(c + Vec2::new(0.0, r * 0.16), Vec2::new(r * 1.15, r * 1.28)),
                Rounding::same(2.0),
                st,
            );
        }
        VecIcon::AppRemove => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::new(r * 1.6, r * 1.45)),
                Rounding::same(2.5),
                st,
            );
            painter.line_segment(
                [c + Vec2::new(-r * 0.42, 0.0), c + Vec2::new(r * 0.42, 0.0)],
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
                [
                    c + Vec2::new(-r * 0.8, -r * 0.42),
                    c + Vec2::new(-r * 0.12, -r * 0.42),
                ],
                Stroke::new(2.0_f32, color),
            );
        }
        VecIcon::Back => {
            painter.line_segment(
                [c + Vec2::new(r * 0.75, 0.0), c + Vec2::new(-r * 0.65, 0.0)],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.65, 0.0),
                    c + Vec2::new(-r * 0.05, -r * 0.58),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.65, 0.0),
                    c + Vec2::new(-r * 0.05, r * 0.58),
                ],
                st,
            );
        }
        VecIcon::Ban => {
            painter.circle_stroke(c, r * 0.82, st);
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.55, -r * 0.55),
                    c + Vec2::new(r * 0.55, r * 0.55),
                ],
                st,
            );
        }
        VecIcon::Check => {
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.6, 0.0),
                    c + Vec2::new(-r * 0.12, r * 0.5),
                ],
                Stroke::new(1.8_f32, color),
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.12, r * 0.5),
                    c + Vec2::new(r * 0.65, -r * 0.48),
                ],
                Stroke::new(1.8_f32, color),
            );
        }
        VecIcon::Export => {
            painter.line_segment(
                [c + Vec2::new(0.0, r * 0.45), c + Vec2::new(0.0, -r * 0.75)],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(0.0, -r * 0.75),
                    c + Vec2::new(-r * 0.45, -r * 0.25),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(0.0, -r * 0.75),
                    c + Vec2::new(r * 0.45, -r * 0.25),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.7, r * 0.72),
                    c + Vec2::new(r * 0.7, r * 0.72),
                ],
                st,
            );
        }
        VecIcon::Import => {
            painter.line_segment(
                [c + Vec2::new(0.0, -r * 0.75), c + Vec2::new(0.0, r * 0.45)],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(0.0, r * 0.45),
                    c + Vec2::new(-r * 0.45, -r * 0.05),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(0.0, r * 0.45),
                    c + Vec2::new(r * 0.45, -r * 0.05),
                ],
                st,
            );
            painter.line_segment(
                [
                    c + Vec2::new(-r * 0.7, r * 0.72),
                    c + Vec2::new(r * 0.7, r * 0.72),
                ],
                st,
            );
        }
        VecIcon::WinMin => {
            painter.line_segment(
                [c + Vec2::new(-r * 0.72, 0.0), c + Vec2::new(r * 0.72, 0.0)],
                Stroke::new(1.4_f32, color),
            );
        }
        VecIcon::WinMax => {
            painter.rect_stroke(
                Rect::from_center_size(c, Vec2::splat(r * 1.35)),
                Rounding::same(1.5),
                Stroke::new(1.3_f32, color),
            );
        }
        VecIcon::WinClose => {
            let d = r * 0.65;
            let s = Stroke::new(1.45_f32, color);
            painter.line_segment([c + Vec2::new(-d, -d), c + Vec2::new(d, d)], s);
            painter.line_segment([c + Vec2::new(d, -d), c + Vec2::new(-d, d)], s);
        }
    }
}

/// Top-bar icon-only button.
pub fn icon_button(
    ui: &mut egui::Ui,
    pal: Palette,
    icon: VecIcon,
    active: bool,
    danger_hover: bool,
    tooltip: &str,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::click());
    let hovered = resp.hovered();
    if active {
        ui.painter()
            .rect_filled(rect, Rounding::same(7.0), pal.accent_soft);
    } else if hovered {
        let bg = if danger_hover {
            Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 28)
        } else {
            pal.bg_subtle
        };
        ui.painter().rect_filled(rect, Rounding::same(7.0), bg);
    }
    let col = if active {
        pal.accent
    } else if hovered && danger_hover {
        pal.red
    } else {
        pal.text_secondary
    };
    draw_vec_icon(ui.painter(), rect.shrink(6.5), icon, col);
    resp.on_hover_text(tooltip)
}

/// Primary filled royal-blue button (optional leading vector icon; `None` = crisp text-only).
pub fn primary_cta_button(
    ui: &mut egui::Ui,
    pal: Palette,
    icon: Option<VecIcon>,
    label: &str,
    enabled: bool,
) -> egui::Response {
    let bg = if !enabled { pal.bg_subtle } else { pal.accent };
    let fg = if !enabled {
        pal.text_muted
    } else {
        Color32::WHITE
    };
    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(13.5), fg);
    let extra_w = if icon.is_some() { 38.0 } else { 28.0 };
    let desired = Vec2::new(galley.size().x + extra_w, 28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let fill = if enabled && resp.hovered() {
        pal.accent_hover
    } else {
        bg
    };
    ui.painter().rect_filled(rect, Rounding::same(8.0), fill);

    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::splat(13.5),
        );
        draw_vec_icon(ui.painter(), icon_rect, ic, fg);
        ui.painter().galley(
            Pos2::new(rect.left() + 28.0, rect.center().y - galley.size().y * 0.5),
            galley,
            fg,
        );
    } else {
        ui.painter().galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            fg,
        );
    }
    resp
}

/// Outlined pill action button (optional leading vector icon).
pub fn action_pill_button(
    ui: &mut egui::Ui,
    pal: Palette,
    icon: Option<(VecIcon, Color32)>,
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
        Color32::from_rgba_unmultiplied(pal.red.r(), pal.red.g(), pal.red.b(), 18)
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
        egui::FontId::proportional(12.8),
        text_color,
    );
    let extra_w = if icon.is_some() { 32.0 } else { 22.0 };
    let desired = Vec2::new(galley.size().x + extra_w, 28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let fill = if enabled && resp.hovered() && !highlighted && !danger {
        pal.bg_subtle
    } else {
        bg
    };
    let border = if enabled && resp.hovered() && !highlighted && !danger {
        pal.accent_border
    } else {
        border
    };
    ui.painter().rect(
        rect,
        Rounding::same(8.0),
        fill,
        Stroke::new(1.0_f32, border),
    );

    if let Some((ic, ic_col)) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 13.0, rect.center().y),
            Vec2::splat(12.5),
        );
        draw_vec_icon(
            ui.painter(),
            icon_rect,
            ic,
            if enabled { ic_col } else { pal.text_muted },
        );
        ui.painter().galley(
            Pos2::new(rect.left() + 23.0, rect.center().y - galley.size().y * 0.5),
            galley,
            text_color,
        );
    } else {
        ui.painter().galley(
            Pos2::new(
                rect.center().x - galley.size().x * 0.5,
                rect.center().y - galley.size().y * 0.5,
            ),
            galley,
            text_color,
        );
    }
    resp
}

/// Compact outlined text pill button.
pub fn compact_pill_button(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    active: bool,
) -> egui::Response {
    let fg = if active {
        pal.accent
    } else {
        pal.text_secondary
    };
    let bg = if active { pal.accent_soft } else { pal.bg_page };
    let border = if active {
        pal.accent_border
    } else {
        pal.border
    };

    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(11.8), fg);
    let desired = Vec2::new(galley.size().x + 16.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let fill = if resp.hovered() && !active {
        pal.bg_subtle
    } else {
        bg
    };
    let border = if resp.hovered() && !active {
        pal.accent_border
    } else {
        border
    };
    ui.painter().rect(
        rect,
        Rounding::same(8.0),
        fill,
        Stroke::new(1.0_f32, border),
    );
    ui.painter().galley(
        Pos2::new(rect.left() + 8.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp
}

/// Segmented pill control (solid dark active pill on soft track).
pub fn segmented_pills<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    egui::Frame::none()
        .fill(pal.seg_track_bg)
        .stroke(Stroke::new(1.0_f32, pal.seg_track_border))
        .rounding(Rounding::same(8.0))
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
                        egui::FontId::proportional(12.4),
                        text_col,
                    );
                    let desired = Vec2::new(galley.size().x + 16.0, 24.0);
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

/// Clean card container for Settings / Custom sections.
pub fn section_card(pal: Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(16.0, 12.0))
}

/// Clickable row with crisp vector checkbox + truncated label.
pub fn vector_checkbox_row(
    ui: &mut egui::Ui,
    pal: Palette,
    checked: &mut bool,
    label: &str,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::click());
        draw_vector_checkbox_in_rect(ui.painter(), rect, pal, *checked);
        let text_resp = ui.add(
            egui::Label::new(
                egui::RichText::new(label)
                    .size(13.0)
                    .color(pal.text_primary),
            )
            .truncate()
            .sense(Sense::click()),
        );
        if resp.clicked() || text_resp.clicked() {
            *checked = !*checked;
            changed = true;
        }
    });
    changed
}

/// Draws a crisp 16x16 vector checkbox.
pub fn draw_vector_checkbox(ui: &mut egui::Ui, pal: Palette, checked: bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
    draw_vector_checkbox_in_rect(ui.painter(), rect, pal, checked);
}

fn draw_vector_checkbox_in_rect(p: &egui::Painter, rect: Rect, pal: Palette, checked: bool) {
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

/// Draws a rounded colored square badge (`WIN`, `CN`, `AI`, `DUP`).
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

/// Draws a subtle grey pill tag.
pub fn draw_subtle_tag(ui: &mut egui::Ui, pal: Palette, text: &str) {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(11.5),
        pal.text_secondary,
    );
    let desired = Vec2::new(galley.size().x + 12.0, 20.0);
    let (rect, _) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter()
        .rect_filled(rect, Rounding::same(5.0), pal.bg_subtle);
    ui.painter().galley(
        Pos2::new(rect.left() + 6.0, rect.center().y - galley.size().y * 0.5),
        galley,
        pal.text_secondary,
    );
}
