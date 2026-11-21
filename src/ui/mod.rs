pub mod app;
pub mod components;
pub mod theme;
mod updates;
pub mod views;

pub use app::SpaceFileMap;

use crate::i18n::Language;
use eframe::egui::{Context, Id};

fn language(ctx: &Context) -> Language {
    ctx.data(|data| data.get_temp(Id::new("app_language")).unwrap_or_default())
}

fn set_language(ctx: &Context, language: Language) {
    ctx.data_mut(|data| data.insert_temp(Id::new("app_language"), language));
}
