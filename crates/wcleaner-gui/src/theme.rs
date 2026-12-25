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
            // Modern Windows 11 Fluent 2 Light Ramp with cool Mica separation:
            bg_canvas: Color32::from_rgb(244, 246, 250),
            bg_card: Color32::WHITE,
            bg_sidebar: Color32::from_rgb(236, 240, 246),
            bg_page: Color32::WHITE,
            bg_surface: Color32::from_rgb(249, 250, 252),
            bg_subtle: Color32::from_rgb(232, 236, 242),
            bg_row_selected: Color32::from_rgb(234, 243, 253),
            bg_row_hover: Color32::from_rgb(242, 245, 250),
            border: Color32::from_rgb(220, 226, 235),
            border_light: Color32::from_rgb(235, 239, 245),
            text_primary: Color32::from_rgb(30, 34, 41),
            text_secondary: Color32::from_rgb(86, 94, 108),
            text_muted: Color32::from_rgb(122, 130, 143),
            accent: Color32::from_rgb(15, 108, 189),         // Fluent #0F6CBD
            accent_hover: Color32::from_rgb(17, 94, 163),    // #115EA3
            accent_soft: Color32::from_rgb(232, 242, 252),
            accent_border: Color32::from_rgb(176, 210, 246),
            seg_active_bg: Color32::from_rgb(15, 108, 189),
            seg_active_text: Color32::WHITE,
            seg_track_bg: Color32::TRANSPARENT,
            seg_track_border: Color32::from_rgb(220, 226, 235),
            green: Color32::from_rgb(16, 124, 16),
            orange: Color32::from_rgb(214, 72, 18),
            red: Color32::from_rgb(196, 43, 28),
            purple: Color32::from_rgb(124, 92, 184),
            teal: Color32::from_rgb(6, 128, 134),
            amber: Color32::from_rgb(164, 98, 6),
        }
    }

    pub fn dark() -> Self {
        Self {
            dark: true,
            // Modern Windows 11 Fluent 2 Dark Slate Ramp:
            bg_canvas: Color32::from_rgb(30, 32, 37),
            bg_card: Color32::from_rgb(39, 42, 48),
            bg_sidebar: Color32::from_rgb(24, 26, 31),
            bg_page: Color32::from_rgb(39, 42, 48),
            bg_surface: Color32::from_rgb(34, 36, 42),
            bg_subtle: Color32::from_rgb(52, 56, 64),
            bg_row_selected: Color32::from_rgb(24, 48, 74),
            bg_row_hover: Color32::from_rgb(47, 50, 58),
            border: Color32::from_rgb(58, 62, 72),
            border_light: Color32::from_rgb(48, 51, 59),
            text_primary: Color32::from_rgb(245, 247, 250),
            text_secondary: Color32::from_rgb(202, 208, 218),
            text_muted: Color32::from_rgb(154, 162, 176),
            accent: Color32::from_rgb(76, 162, 245),
            accent_hover: Color32::from_rgb(104, 178, 248),
            accent_soft: Color32::from_rgb(24, 48, 74),
            accent_border: Color32::from_rgb(46, 98, 148),
            seg_active_bg: Color32::from_rgb(76, 162, 245),
            seg_active_text: Color32::WHITE,
            seg_track_bg: Color32::TRANSPARENT,
            seg_track_border: Color32::from_rgb(58, 62, 72),
            green: Color32::from_rgb(88, 184, 92),
            orange: Color32::from_rgb(245, 114, 40),
            red: Color32::from_rgb(246, 134, 146),
            purple: Color32::from_rgb(178, 156, 250),
            teal: Color32::from_rgb(78, 194, 232),
            amber: Color32::from_rgb(245, 198, 62),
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

    visuals.panel_fill = pal.bg_canvas;
    visuals.window_fill = pal.bg_card;
    visuals.extreme_bg_color = if dark {
        Color32::from_rgb(14, 17, 23)
    } else {
        Color32::from_rgb(248, 250, 252)
    };
    visuals.faint_bg_color = pal.bg_surface;
    visuals.override_text_color = Some(pal.text_primary);
    visuals.window_rounding = Rounding::same(8.0);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    // Fluent 2 control radius: crisp 4px
    let r = Rounding::same(4.0);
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

/// Shared Fluent 2 rounded card container wrapping scrollable list views on `bg_canvas`
/// so every tab aligns with the exact same 16px horizontal gutter.
pub fn render_list_panel(
    ui: &mut egui::Ui,
    pal: Palette,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::none()
        .fill(pal.bg_canvas)
        .inner_margin(Margin {
            left: 16.0,
            right: 16.0,
            top: 4.0,
            bottom: 12.0,
        })
        .show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_card)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::same(1.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    add_contents(ui);
                });
        });
}

/// Shared Fluent 2 ContentDialog frame used across all modals.
pub fn modal_frame(ctx: &egui::Context, pal: Palette) -> egui::Frame {
    egui::Frame::window(&ctx.style())
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .rounding(Rounding::same(10.0))
        .shadow(egui::epaint::Shadow {
            offset: Vec2::new(0.0, 12.0),
            blur: 32.0,
            spread: 0.0,
            color: Color32::from_black_alpha(if pal.dark { 135 } else { 52 }),
        })
        .inner_margin(Margin::same(22.0))
}

/// Unified Fluent 2 ContentDialog with translucent backdrop, crisp left-aligned
/// header (no default egui oversized title bar), subtle close button, and auto-sized height.
/// Returns `false` if the user closed the dialog via × or Escape.
pub fn show_content_dialog(
    ctx: &egui::Context,
    pal: Palette,
    id: &str,
    title: &str,
    width: f32,
    body: impl FnOnce(&mut egui::Ui),
) -> bool {
    let mut keep_open = true;
    let screen = ctx.screen_rect();
    egui::Area::new(egui::Id::new(id).with("backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(
                rect,
                Rounding::ZERO,
                Color32::from_black_alpha(if pal.dark { 118 } else { 54 }),
            );
        });

    egui::Window::new(title)
        .id(egui::Id::new(id))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .auto_sized()
        .order(egui::Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(modal_frame(ctx, pal))
        .show(ctx, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.allocate_ui_with_layout(
                Vec2::new(width, 28.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.label(
                        egui::RichText::new(title)
                            .size(16.0)
                            .strong()
                            .color(pal.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if icon_button(ui, pal, VecIcon::WinClose, false, true, "×").clicked() {
                            keep_open = false;
                        }
                    });
                },
            );
            ui.add_space(12.0);
            ui.spacing_mut().item_spacing.y = 6.0;
            body(ui);
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        keep_open = false;
    }
    keep_open
}

/// Consistent Fluent 2 ContentDialog footer: subtle hairline divider + right-aligned 32px row.
pub fn dialog_footer(ui: &mut egui::Ui, pal: Palette, add_buttons: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(14.0);
    let (line_rect, _) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 1.0), Sense::hover());
    ui.painter().line_segment(
        [line_rect.left_center(), line_rect.right_center()],
        Stroke::new(1.0_f32, pal.border_light),
    );
    ui.add_space(12.0);
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), 32.0),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            add_buttons(ui);
        },
    );
}

/// Clipped variant of `status_badge` for tight header rows: truncates with `…`
/// when wider than `max_width` and shows full text on hover.
pub fn status_badge_clipped(
    ui: &mut egui::Ui,
    text: &str,
    color: Color32,
    max_width: f32,
) -> egui::Response {
    let font = egui::FontId::proportional(11.0);
    let full_galley = ui.painter().layout_no_wrap(text.to_string(), font.clone(), color);
    let text_budget = (max_width - 16.0).max(24.0);
    let (galley, was_clipped) = if full_galley.size().x <= text_budget {
        (full_galley, false)
    } else {
        let chars: Vec<char> = text.chars().collect();
        let mut lo = 0usize;
        let mut hi = chars.len();
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let cand: String = chars[..mid].iter().collect::<String>() + "…";
            let g = ui.painter().layout_no_wrap(cand, font.clone(), color);
            if g.size().x <= text_budget {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        let clipped: String = chars[..lo].iter().collect::<String>() + "…";
        (ui.painter().layout_no_wrap(clipped, font, color), true)
    };
    let desired = Vec2::new((galley.size().x + 16.0).min(max_width.max(40.0)), 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(5.0),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 72),
        ),
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    if was_clipped {
        resp.on_hover_text(text)
    } else {
        resp
    }
}

/// Shared Fluent 2 semantic status badge (fixed 22px height so it never
/// stretches vertically inside `right_to_left(Align::Center)` child UIs).
pub fn status_badge(ui: &mut egui::Ui, text: &str, color: Color32) -> egui::Response {
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), egui::FontId::proportional(11.0), color);
    let desired = Vec2::new(galley.size().x + 16.0, 22.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(5.0),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 26),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 72),
        ),
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
    );
    resp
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

/// Top-bar icon-only button (Fluent 2 subtle 4px radius).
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
            .rect_filled(rect, Rounding::same(4.0), pal.accent_soft);
    } else if hovered {
        let bg = if danger_hover {
            Color32::from_rgb(196, 43, 28)
        } else {
            pal.bg_subtle
        };
        ui.painter().rect_filled(rect, Rounding::same(4.0), bg);
    }
    let col = if active {
        pal.accent
    } else if hovered && danger_hover {
        Color32::WHITE
    } else {
        pal.text_secondary
    };
    draw_vec_icon(ui.painter(), rect.shrink(7.0), icon, col);
    resp.on_hover_text(tooltip)
}

/// Primary filled Fluent 2 Brand button (`#0F6CBD`, 4px radius, 32px standard height).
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
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(13.0), fg);
    let extra_w = if icon.is_some() { 40.0 } else { 30.0 };
    let desired = Vec2::new(galley.size().x + extra_w, 32.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let fill = if enabled && resp.is_pointer_button_down_on() {
        Color32::from_rgb(12, 59, 94)
    } else if enabled && resp.hovered() {
        pal.accent_hover
    } else {
        bg
    };
    ui.painter().rect_filled(rect, Rounding::same(4.0), fill);
    if enabled {
        // Subtle WinUI 3 bottom depth edge
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + 3.0, rect.bottom() - 0.5),
                Pos2::new(rect.right() - 3.0, rect.bottom() - 0.5),
            ],
            Stroke::new(1.0_f32, Color32::from_black_alpha(55)),
        );
    }

    if let Some(ic) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::splat(13.5),
        );
        draw_vec_icon(ui.painter(), icon_rect, ic, fg);
        ui.painter().galley(
            Pos2::new(rect.left() + 29.0, rect.center().y - galley.size().y * 0.5),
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

/// Fluent 2 standard secondary button (4px radius, subtle bottom bevel stroke).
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
        pal.red.gamma_multiply(0.08)
    } else if highlighted {
        pal.accent_soft
    } else {
        pal.bg_card
    };
    let border = if !enabled {
        pal.border_light
    } else if danger {
        pal.red.gamma_multiply(0.45)
    } else if highlighted {
        pal.accent_border
    } else {
        pal.border
    };

    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(12.0),
        text_color,
    );
    let extra_w = if icon.is_some() { 32.0 } else { 18.0 };
    let desired = Vec2::new(galley.size().x + extra_w, 28.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);

    let fill = if enabled && resp.hovered() && !highlighted && !danger {
        pal.bg_surface
    } else {
        bg
    };
    ui.painter().rect(
        rect,
        Rounding::same(4.0),
        fill,
        Stroke::new(1.0_f32, border),
    );
    if enabled && !highlighted && !danger {
        let bevel = if pal.dark {
            Color32::from_rgb(78, 78, 78)
        } else {
            Color32::from_rgb(209, 209, 209)
        };
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + 4.0, rect.bottom() - 1.0),
                Pos2::new(rect.right() - 4.0, rect.bottom() - 1.0),
            ],
            Stroke::new(1.0_f32, bevel),
        );
    }

    if let Some((ic, ic_col)) = icon {
        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 14.0, rect.center().y),
            Vec2::splat(12.5),
        );
        draw_vec_icon(
            ui.painter(),
            icon_rect,
            ic,
            if enabled { ic_col } else { pal.text_muted },
        );
        ui.painter().galley(
            Pos2::new(rect.left() + 24.0, rect.center().y - galley.size().y * 0.5),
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

/// Compact Fluent 2 button (4px radius, subtle border + bottom bevel).
pub fn compact_pill_button(
    ui: &mut egui::Ui,
    pal: Palette,
    label: &str,
    active: bool,
) -> egui::Response {
    let fg = if active {
        pal.accent
    } else {
        pal.text_primary
    };
    let bg = if active { pal.accent_soft } else { pal.bg_card };
    let border = if active {
        pal.accent_border
    } else {
        pal.border
    };

    let galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), egui::FontId::proportional(12.0), fg);
    let desired = Vec2::new(galley.size().x + 18.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let fill = if resp.hovered() && !active {
        pal.bg_subtle
    } else {
        bg
    };
    ui.painter().rect(
        rect,
        Rounding::same(4.0),
        fill,
        Stroke::new(1.0_f32, border),
    );
    if !active {
        let bevel = if pal.dark {
            Color32::from_rgb(78, 78, 78)
        } else {
            Color32::from_rgb(209, 209, 209)
        };
        ui.painter().line_segment(
            [
                Pos2::new(rect.left() + 4.0, rect.bottom() - 1.0),
                Pos2::new(rect.right() - 4.0, rect.bottom() - 1.0),
            ],
            Stroke::new(1.0_f32, bevel),
        );
    }
    ui.painter().galley(
        Pos2::new(rect.left() + 9.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
    resp
}

/// Fluent 2 TabList / Pivot control — clean horizontal tabs with 2px Brand bottom indicator.
/// Fixed height (28px) matches `compact_pill_button` so toolbars align cleanly.
pub fn segmented_pills<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for &(val, label) in options {
            if draw_tab_item(ui, pal, val, label, current) {
                changed = true;
            }
        }
    });
    changed
}

/// Renders Fluent 2 TabList items directly into the caller's layout (useful
/// inside `right_to_left(Align::Center)` toolbars to avoid nested-horizontal
/// vertical drift).
pub fn segmented_pills_inline<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: Palette,
    current: &mut T,
    options: &[(T, &str)],
) -> bool {
    let mut changed = false;
    for &(val, label) in options {
        if draw_tab_item(ui, pal, val, label, current) {
            changed = true;
        }
    }
    changed
}

fn draw_tab_item<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    pal: Palette,
    val: T,
    label: &str,
    current: &mut T,
) -> bool {
    let active = *current == val;
    let text_col = if active {
        pal.text_primary
    } else {
        pal.text_secondary
    };
    let galley = ui.painter().layout_no_wrap(
        label.to_string(),
        egui::FontId::proportional(12.5),
        text_col,
    );
    let desired = Vec2::new(galley.size().x + 18.0, 28.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    if resp.hovered() && !active {
        ui.painter()
            .rect_filled(rect, Rounding::same(4.0), pal.bg_subtle);
    }
    if active {
        // Signature Fluent 2 TabList bottom indicator bar
        let ind = Rect::from_min_max(
            Pos2::new(rect.left() + 8.0, rect.bottom() - 2.0),
            Pos2::new(rect.right() - 8.0, rect.bottom()),
        );
        ui.painter()
            .rect_filled(ind, Rounding::same(1.0), pal.accent);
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
        true
    } else {
        false
    }
}

/// Clean card container for Settings / Custom sections.
pub fn section_card(pal: Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_surface)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .rounding(Rounding::same(8.0))
        .inner_margin(Margin::symmetric(16.0, 12.0))
}

/// Standard unified Fluent 2 toolbar card across every tab:
/// 16px outer horizontal gutter, 10px card rounding, 12x8 inner padding,
/// and a strictly vertically-centered 28px row so text labels, tab pivots,
/// and action buttons always share the exact same Y axis.
pub fn render_toolbar_card(
    ui: &mut egui::Ui,
    pal: Palette,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    egui::Frame::none()
        .fill(pal.bg_canvas)
        .inner_margin(Margin::symmetric(16.0, 4.0))
        .show(ui, |ui| {
            egui::Frame::none()
                .fill(pal.bg_card)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .rounding(Rounding::same(10.0))
                .inner_margin(Margin::symmetric(12.0, 8.0))
                .show(ui, |ui| {
                    let row_w = ui.available_width();
                    ui.allocate_ui_with_layout(
                        Vec2::new(row_w, 28.0),
                        egui::Layout::left_to_right(egui::Align::Center),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            add_contents(ui);
                        },
                    );
                });
        });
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

pub fn draw_vector_checkbox_in_rect(p: &egui::Painter, rect: Rect, pal: Palette, checked: bool) {
    if checked {
        p.rect_filled(rect, Rounding::same(4.0), pal.accent);
        let c = rect.center();
        let st = Stroke::new(1.8_f32, Color32::WHITE);
        p.line_segment([c + Vec2::new(-3.8, 0.2), c + Vec2::new(-1.0, 3.0)], st);
        p.line_segment([c + Vec2::new(-1.0, 3.0), c + Vec2::new(4.2, -3.0)], st);
    } else {
        let cb_border = if pal.dark {
            Color32::from_rgb(100, 116, 139)
        } else {
            Color32::from_rgb(148, 163, 184)
        };
        p.rect(
            rect,
            Rounding::same(4.0),
            pal.bg_card,
            Stroke::new(1.5_f32, cb_border),
        );
    }
}

/// Draws a clean soft-tinted rounded category badge (`系统`/`WIN`, `应用`/`APP`, `AI`, ...).
/// Auto-sizes width cleanly to fit both compact Chinese labels and English abbreviations.
pub fn draw_square_tag(ui: &mut egui::Ui, text: &str, color: Color32) {
    let galley = ui.painter().layout_no_wrap(
        text.to_string(),
        egui::FontId::proportional(10.8),
        color,
    );
    let w = (galley.size().x + 12.0).max(36.0);
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 22.0), Sense::hover());
    ui.painter().rect(
        rect,
        Rounding::same(5.0),
        Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 30),
        Stroke::new(
            1.0_f32,
            Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 72),
        ),
    );
    ui.painter().galley(
        Pos2::new(
            rect.center().x - galley.size().x * 0.5,
            rect.center().y - galley.size().y * 0.5,
        ),
        galley,
        color,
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
