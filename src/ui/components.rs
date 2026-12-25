use crate::ui::theme::{sb, ACCENT, BG, CARD, DIM, STROKE};
use eframe::egui::{
    self, Align2, Button, Color32, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};

pub fn logo(ui: &mut egui::Ui, size: f32) {
    let id = egui::Id::new("spacefilemap-logo");
    let texture = ui
        .ctx()
        .data(|data| data.get_temp::<egui::TextureHandle>(id));
    let texture = texture.unwrap_or_else(|| {
        let icon = crate::window_icon();
        let image = egui::ColorImage::from_rgba_unmultiplied(
            [icon.width as usize, icon.height as usize],
            &icon.rgba,
        );
        let texture = ui
            .ctx()
            .load_texture("SpaceFileMap", image, egui::TextureOptions::LINEAR);
        ui.ctx()
            .data_mut(|data| data.insert_temp(id, texture.clone()));
        texture
    });
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    ui.painter().image(
        texture.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
}

pub fn accent_button(ui: &mut egui::Ui, label: &str, min_size: Vec2) -> bool {
    ui.add(
        Button::new(RichText::new(label).color(BG).size(13.0))
            .fill(ACCENT)
            .min_size(min_size),
    )
    .clicked()
}

pub fn card(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::default()
        .fill(CARD)
        .corner_radius(12.0)
        .stroke(Stroke::new(1.0_f32, STROKE))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).font(sb(11.0)).color(DIM));
            ui.add_space(8.0);
            content(ui);
        });
}

pub fn indeterminate_bar(ui: &mut egui::Ui, width: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 6.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 4.0f32, Color32::from_rgb(24, 33, 54));
    let t = (ui.ctx().input(|i| i.time) * 0.9) % 1.4;
    let span = 0.45;
    let start = ((t - span) / 1.4).clamp(0.0, 1.0);
    let end = (t / 1.4).clamp(0.0, 1.0);
    if end > start {
        let x0 = rect.left() + rect.width() * start as f32;
        let x1 = rect.left() + rect.width() * end as f32;
        p.rect_filled(
            Rect::from_min_max(Pos2::new(x0, rect.min.y), Pos2::new(x1, rect.max.y)),
            4.0,
            ACCENT,
        );
    }
}

/// Icona cartellina dipinta (per rendere le cartelle subito riconoscibili).
pub fn paint_folder_icon(p: &egui::Painter, center: Pos2, color: Color32) {
    let body = Rect::from_center_size(center + Vec2::new(0.0, 1.5), Vec2::new(11.0, 7.5));
    let tab = Rect::from_center_size(center + Vec2::new(-2.5, -2.0), Vec2::new(5.0, 2.2));
    p.rect_filled(tab, 1.0f32, color);
    p.rect_filled(body, 2.0f32, color);
}

pub fn line_galley(
    p: &egui::Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::simple(text.to_owned(), font, color, width.max(0.0));
    job.break_on_newline = false;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    p.layout_job(job)
}

pub fn cell_text(
    p: &egui::Painter,
    rect: Rect,
    right_aligned: bool,
    text: &str,
    font: FontId,
    color: Color32,
) {
    if rect.width() <= 0.0 {
        return;
    }
    let galley = line_galley(p, text, font, color, rect.width());
    let x = if right_aligned {
        rect.right() - galley.size().x
    } else {
        rect.left()
    };
    let y = rect.center().y - galley.size().y * 0.5;
    p.with_clip_rect(rect)
        .galley(Pos2::new(x, y), galley, color);
}

pub fn tile_text(
    p: &egui::Painter,
    bounds: Rect,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    let p = p.with_clip_rect(bounds);
    let width = bounds.right() - pos.x - 4.0;
    let galley = line_galley(&p, text, font.clone(), color, width);
    let position = align.anchor_size(pos, galley.size()).min;
    // L'ombra aiuta solo il testo chiaro.
    if color != Color32::BLACK {
        let shadow = line_galley(&p, text, font, Color32::from_black_alpha(180), width);
        p.galley(position + Vec2::new(0.0, 1.0), shadow, Color32::BLACK);
    }
    p.galley(position, galley, color);
}
