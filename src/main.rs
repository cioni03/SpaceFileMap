#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod export;
mod i18n;
mod model;
mod platform;
mod scanner;
mod settings;
mod treemap;
mod ui;
mod updater;

use eframe::egui;
use platform::{install_context_menu, uninstall_context_menu};
use std::path::PathBuf;
use ui::{
    theme::{install_fonts, install_theme},
    SpaceFileMap,
};

fn window_icon() -> egui::IconData {
    // Primi 8 byte del blob: larghezza e altezza little-endian.
    let blob = include_bytes!("../assets/icon.rgba");
    let w = u32::from_le_bytes([blob[0], blob[1], blob[2], blob[3]]);
    let h = u32::from_le_bytes([blob[4], blob[5], blob[6], blob[7]]);
    egui::IconData {
        rgba: blob[8..].to_vec(),
        width: w,
        height: h,
    }
}

fn main() -> eframe::Result {
    // `spacefilemap --install-menu` / `--uninstall-menu` gestiscono l'integrazione
    // nel menu contestuale anche da terminale.
    let arg = std::env::args().nth(1);
    if arg.as_deref() == Some("--version") {
        println!("SpaceFileMap {}", updater::APP_VERSION);
        return Ok(());
    }
    let settings = settings::Settings::load();
    let lang = settings.language;
    if arg.as_deref() == Some("--install-menu") {
        match install_context_menu(lang.t("integration.menuLabel")) {
            Ok(()) => println!("{}", lang.t("settings.menuAdded")),
            Err(e) => println!("{}: {}", lang.t("common.error"), e.render(lang)),
        }
        return Ok(());
    }
    if arg.as_deref() == Some("--uninstall-menu") {
        match uninstall_context_menu() {
            Ok(()) => println!("{}", lang.t("settings.menuRemoved")),
            Err(e) => println!("{}: {}", lang.t("common.error"), e.render(lang)),
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(settings.language.t("app.title"))
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([560.0, 480.0])
            .with_icon(window_icon()),
        ..Default::default()
    };

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    let (restart, prepared) = std::sync::mpsc::channel();
    eframe::run_native(
        "SpaceFileMap",
        options,
        Box::new(move |cc| {
            install_fonts(&cc.egui_ctx);
            install_theme(&cc.egui_ctx);
            let mut app = SpaceFileMap::new(settings);
            app.updates.start(&cc.egui_ctx);
            #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
            app.updates.enable_install(restart);
            // `spacefilemap <cartella>` avvia subito l'analisi dell'argomento.
            if let Some(path) = arg {
                app.start_scan(PathBuf::from(path));
            }
            Ok(Box::new(app))
        }),
    )?;
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    if let Ok(update) = prepared.try_recv() {
        update.install(settings::Settings::load().language);
    }
    Ok(())
}
