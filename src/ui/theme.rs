use eframe::egui::{self, Color32, Context, CornerRadius, FontFamily, FontId, Stroke, TextStyle};

pub const BG: Color32 = Color32::from_rgb(10, 15, 27);
pub const PANEL: Color32 = Color32::from_rgb(13, 19, 33);
pub const CARD: Color32 = Color32::from_rgb(19, 27, 46);
pub const MAP_BG: Color32 = Color32::from_rgb(11, 16, 29);
pub const INPUT_BG: Color32 = Color32::from_rgb(8, 13, 24);
pub const HOVER_ROW: Color32 = Color32::from_rgb(30, 41, 66);
pub const STROKE: Color32 = Color32::from_rgb(30, 37, 55);
pub const TEXT: Color32 = Color32::from_rgb(231, 236, 245);
pub const DIM: Color32 = Color32::from_rgb(139, 149, 170);
pub const ACCENT: Color32 = Color32::from_rgb(82, 129, 255);
pub const ACCENT_2: Color32 = Color32::from_rgb(43, 217, 200);
pub const RED: Color32 = Color32::from_rgb(255, 107, 99);

/// Altezza comune di pulsanti e campi di testo.
pub const CONTROL_H: f32 = 32.0;

pub fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}

pub fn sb(size: f32) -> FontId {
    FontId::new(size, semi())
}

pub fn install_fonts(ctx: &Context) {
    let mut defs = egui::FontDefinitions::default();
    // I font sono incorporati nel binario: l'app funziona anche da sola,
    // senza la cartella assets accanto.
    let regular = include_bytes!("../../assets/fonts/Inter-Regular.ttf").to_vec();
    let semibold = include_bytes!("../../assets/fonts/Inter-SemiBold.ttf").to_vec();
    let mut proportional = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.font_data.insert(
        "app".into(),
        std::sync::Arc::new(egui::FontData::from_owned(regular)),
    );
    proportional.insert(0, "app".into());
    defs.families
        .insert(FontFamily::Proportional, proportional.clone());
    defs.font_data.insert(
        "app-semi".into(),
        std::sync::Arc::new(egui::FontData::from_owned(semibold)),
    );
    let mut semi_list = vec!["app-semi".to_string()];
    semi_list.extend(proportional);
    defs.families.insert(semi(), semi_list);
    ctx.set_fonts(defs);
}

pub fn install_theme(ctx: &Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = PANEL;
    v.window_fill = PANEL;
    v.extreme_bg_color = INPUT_BG;
    v.faint_bg_color = Color32::from_rgb(18, 26, 43);
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = Color32::from_rgb(38, 52, 88);
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);

    v.widgets.noninteractive.bg_fill = Color32::TRANSPARENT;
    v.widgets.noninteractive.bg_stroke = Stroke::NONE;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT);

    v.widgets.inactive.bg_fill = CARD;
    v.widgets.inactive.weak_bg_fill = CARD;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, STROKE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT);

    v.widgets.hovered.bg_fill = HOVER_ROW;
    v.widgets.hovered.weak_bg_fill = HOVER_ROW;
    v.widgets.hovered.bg_stroke = Stroke::NONE;
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT);

    v.widgets.active.bg_fill = Color32::from_rgb(36, 50, 82);
    v.widgets.active.weak_bg_fill = Color32::from_rgb(36, 50, 82);
    v.widgets.active.bg_stroke = Stroke::NONE;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, TEXT);

    v.widgets.open.bg_fill = HOVER_ROW;
    v.widgets.open.bg_stroke = Stroke::NONE;
    v.widgets.open.fg_stroke = Stroke::new(1.0_f32, TEXT);

    for w in [
        &mut v.widgets.noninteractive,
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.corner_radius = CornerRadius::same(8);
    }
    ctx.set_visuals(v);

    ctx.style_mut(|s| {
        s.text_styles
            .insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles
            .insert(TextStyle::Button, FontId::proportional(13.0));
        s.text_styles
            .insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles
            .insert(TextStyle::Monospace, FontId::monospace(12.5));
        s.visuals.button_frame = true;
        s.spacing.interact_size.y = CONTROL_H;
        s.spacing.button_padding = egui::vec2(14.0, 6.0);
    });
}
