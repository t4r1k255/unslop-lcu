//! Dark obsidian + Hextech gold + teal accent theme for `unslop-lcu`.

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Vec2};

pub const BG_OBSIDIAN: Color32 = Color32::from_rgb(0x0D, 0x11, 0x17);
pub const BG_PANEL: Color32 = Color32::from_rgb(0x14, 0x19, 0x23);
pub const BG_CARD: Color32 = Color32::from_rgb(0x1B, 0x22, 0x30);
pub const BG_CARD_HOVER: Color32 = Color32::from_rgb(0x23, 0x2C, 0x3E);
pub const BORDER_SUBTLE: Color32 = Color32::from_rgb(0x2A, 0x34, 0x47);
pub const BORDER_GOLD: Color32 = Color32::from_rgb(0x78, 0x5A, 0x28);

pub const GOLD: Color32 = Color32::from_rgb(0xC8, 0xAA, 0x6E);
pub const GOLD_BRIGHT: Color32 = Color32::from_rgb(0xF0, 0xE6, 0xD2);
pub const GOLD_DIM: Color32 = Color32::from_rgb(0x78, 0x5A, 0x28);

pub const TEAL: Color32 = Color32::from_rgb(0x0A, 0xC8, 0xB9);
pub const TEAL_DIM: Color32 = Color32::from_rgb(0x06, 0x5C, 0x55);

pub const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xE6, 0xED, 0xF3);
pub const TEXT_MUTED: Color32 = Color32::from_rgb(0x8B, 0x94, 0x9E);

pub const SUCCESS: Color32 = Color32::from_rgb(0x3F, 0xB9, 0x50);
pub const WARNING: Color32 = Color32::from_rgb(0xD2, 0x99, 0x22);
pub const DANGER: Color32 = Color32::from_rgb(0xF8, 0x51, 0x49);
pub const DANGER_BG: Color32 = Color32::from_rgb(0x3A, 0x16, 0x1A);

/// Apply the obsidian + Hextech gold palette once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();

    visuals.window_fill = BG_PANEL;
    visuals.panel_fill = BG_OBSIDIAN;
    visuals.faint_bg_color = BG_CARD;
    visuals.extreme_bg_color = BG_OBSIDIAN;
    visuals.override_text_color = Some(TEXT_PRIMARY);
    visuals.hyperlink_color = TEAL;
    visuals.warn_fg_color = WARNING;
    visuals.error_fg_color = DANGER;

    visuals.selection.bg_fill = TEAL_DIM;
    visuals.selection.stroke = Stroke::new(1.0_f32, TEAL);

    visuals.window_stroke = Stroke::new(1.0_f32, BORDER_GOLD);
    visuals.window_corner_radius = CornerRadius::same(8);

    visuals.widgets.noninteractive.bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.weak_bg_fill = BG_PANEL;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    visuals.widgets.inactive.bg_fill = BG_CARD;
    visuals.widgets.inactive.weak_bg_fill = BG_CARD;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);

    visuals.widgets.hovered.bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.weak_bg_fill = BG_CARD_HOVER;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, GOLD);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);

    visuals.widgets.active.bg_fill = Color32::from_rgb(0x28, 0x33, 0x45);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(0x28, 0x33, 0x45);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, TEAL);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, GOLD_BRIGHT);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    let mut style = (*ctx.style()).clone();
    style.visuals = visuals;
    style.spacing.item_spacing = Vec2::new(6.0, 6.0);
    style.spacing.button_padding = Vec2::new(10.0, 5.0);
    style.spacing.window_margin = Margin::same(12);
    ctx.set_style(style);
}

/// Compact rounded pill badge for statuses and phases.
pub fn pill_badge(ui: &mut egui::Ui, label: &str, fg: Color32, bg: Color32) {
    egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.55)))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 3))
        .show(ui, |ui| {
            ui.label(egui::RichText::new(label).size(11.5).strong().color(fg));
        });
}

/// Standard obsidian card container with subtle border.
pub fn card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_PANEL)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(10))
}

/// Elevated card container with Hextech gold accent border.
pub fn gold_card_frame() -> egui::Frame {
    egui::Frame::NONE
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_GOLD))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::same(12))
}

/// Primary Hextech gold action button.
pub fn gold_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).strong().color(BG_OBSIDIAN))
        .fill(GOLD)
        .stroke(Stroke::new(1.0_f32, GOLD_BRIGHT))
        .corner_radius(CornerRadius::same(5))
}

/// Teal accent button for ready/confirm/queue actions.
pub fn teal_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).strong().color(BG_OBSIDIAN))
        .fill(TEAL)
        .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x6E, 0xF5, 0xEA)))
        .corner_radius(CornerRadius::same(5))
}

/// Danger button for cancel/decline/quit actions.
pub fn danger_button(label: &str) -> egui::Button<'_> {
    egui::Button::new(egui::RichText::new(label).strong().color(DANGER))
        .fill(DANGER_BG)
        .stroke(Stroke::new(1.0_f32, DANGER))
        .corner_radius(CornerRadius::same(5))
}
