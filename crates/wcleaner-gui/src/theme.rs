use eframe::egui::{self, Color32, Margin, Rounding, Stroke, Vec2, Visuals};
use wcleaner_core::settings::ThemeMode;

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg_canvas: Color32,
    pub bg_sidebar: Color32,
    pub bg_card: Color32,
    pub border: Color32,
    pub accent: Color32,
    pub accent_text: Color32,
    pub success: Color32,
    pub warning: Color32,
    pub danger: Color32,
    pub muted_text: Color32,
}

impl Palette {
    pub fn for_ctx(ctx: &egui::Context) -> Self {
        if ctx.style().visuals.dark_mode {
            Self {
                bg_canvas: Color32::from_rgb(20, 22, 27),
                bg_sidebar: Color32::from_rgb(26, 29, 36),
                bg_card: Color32::from_rgb(32, 36, 45),
                border: Color32::from_rgb(52, 57, 70),
                accent: Color32::from_rgb(56, 152, 240),
                accent_text: Color32::WHITE,
                success: Color32::from_rgb(68, 196, 118),
                warning: Color32::from_rgb(240, 178, 60),
                danger: Color32::from_rgb(225, 76, 86),
                muted_text: Color32::from_rgb(154, 162, 178),
            }
        } else {
            Self {
                bg_canvas: Color32::from_rgb(243, 246, 250),
                bg_sidebar: Color32::from_rgb(235, 240, 247),
                bg_card: Color32::WHITE,
                border: Color32::from_rgb(218, 224, 234),
                accent: Color32::from_rgb(0, 103, 192),
                accent_text: Color32::WHITE,
                success: Color32::from_rgb(22, 148, 76),
                warning: Color32::from_rgb(196, 122, 16),
                danger: Color32::from_rgb(198, 46, 56),
                muted_text: Color32::from_rgb(98, 108, 124),
            }
        }
    }
}

pub fn apply_fluent_theme(ctx: &egui::Context, mode: ThemeMode) {
    let dark = match mode {
        ThemeMode::Light => false,
        ThemeMode::Dark => true,
        ThemeMode::System => true, // Crisp dark default on Windows 11
    };

    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    let pal = if dark {
        Palette {
            bg_canvas: Color32::from_rgb(20, 22, 27),
            bg_sidebar: Color32::from_rgb(26, 29, 36),
            bg_card: Color32::from_rgb(32, 36, 45),
            border: Color32::from_rgb(52, 57, 70),
            accent: Color32::from_rgb(56, 152, 240),
            accent_text: Color32::WHITE,
            success: Color32::from_rgb(68, 196, 118),
            warning: Color32::from_rgb(240, 178, 60),
            danger: Color32::from_rgb(225, 76, 86),
            muted_text: Color32::from_rgb(154, 162, 178),
        }
    } else {
        Palette {
            bg_canvas: Color32::from_rgb(243, 246, 250),
            bg_sidebar: Color32::from_rgb(235, 240, 247),
            bg_card: Color32::WHITE,
            border: Color32::from_rgb(218, 224, 234),
            accent: Color32::from_rgb(0, 103, 192),
            accent_text: Color32::WHITE,
            success: Color32::from_rgb(22, 148, 76),
            warning: Color32::from_rgb(196, 122, 16),
            danger: Color32::from_rgb(198, 46, 56),
            muted_text: Color32::from_rgb(98, 108, 124),
        }
    };

    visuals.panel_fill = pal.bg_canvas;
    visuals.window_fill = pal.bg_card;
    visuals.extreme_bg_color = if dark {
        Color32::from_rgb(15, 17, 22)
    } else {
        Color32::from_rgb(248, 250, 253)
    };
    visuals.faint_bg_color = pal.bg_card;
    visuals.window_rounding = Rounding::same(10.0);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.selection.bg_fill = pal.accent;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);

    let r = Rounding::same(6.0);
    visuals.widgets.noninteractive.rounding = r;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.inactive.rounding = r;
    visuals.widgets.inactive.bg_fill = if dark {
        Color32::from_rgb(42, 47, 58)
    } else {
        Color32::from_rgb(245, 247, 251)
    };
    visuals.widgets.inactive.weak_bg_fill = visuals.widgets.inactive.bg_fill;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.hovered.rounding = r;
    visuals.widgets.hovered.bg_fill = if dark {
        Color32::from_rgb(54, 60, 74)
    } else {
        Color32::from_rgb(232, 238, 248)
    };
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.widgets.active.rounding = r;

    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.window_margin = Margin::same(14.0);
    style.spacing.indent = 18.0;
    ctx.set_style(style);
}

pub fn card_frame(pal: Palette) -> egui::Frame {
    egui::Frame::none()
        .fill(pal.bg_card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(14.0, 12.0))
}

pub fn primary_button(text: &str, pal: Palette) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(pal.accent_text).strong())
        .fill(pal.accent)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(6.0))
}

pub fn danger_button(text: &str, pal: Palette) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(text).color(Color32::WHITE).strong())
        .fill(pal.danger)
        .stroke(Stroke::NONE)
        .rounding(Rounding::same(6.0))
}

pub fn pill_badge(ui: &mut egui::Ui, text: &str, color: Color32) {
    let bg = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 32);
    egui::Frame::none()
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 90)))
        .rounding(Rounding::same(10.0))
        .inner_margin(Margin::symmetric(8.0, 2.0))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(text).color(color).small().strong());
        });
}

pub fn metric_card(ui: &mut egui::Ui, pal: Palette, label: &str, value: &str, accent: Color32) {
    card_frame(pal).show(ui, |ui| {
        ui.set_min_width(150.0);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(label).color(pal.muted_text).small());
            ui.add_space(2.0);
            ui.label(egui::RichText::new(value).color(accent).size(20.0).strong());
        });
    });
}

pub fn nav_button(
    ui: &mut egui::Ui,
    pal: Palette,
    selected: bool,
    icon: &str,
    label: &str,
) -> egui::Response {
    let fill = if selected {
        Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 34)
    } else {
        Color32::TRANSPARENT
    };
    let text_color = if selected {
        pal.accent
    } else {
        ui.visuals().text_color()
    };

    let btn = egui::Button::new(
        egui::RichText::new(format!("{}  {}", icon, label))
            .size(14.0)
            .color(text_color)
            .strong(),
    )
    .fill(fill)
    .stroke(if selected {
        Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 90))
    } else {
        Stroke::NONE
    })
    .rounding(Rounding::same(8.0))
    .min_size(Vec2::new(ui.available_width(), 36.0));

    ui.add(btn)
}
