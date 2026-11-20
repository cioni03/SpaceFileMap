#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod model;
mod platform;
mod scanner;
mod treemap;
mod ui;
mod updater;

use eframe::egui;
use platform::{install_context_menu, uninstall_context_menu, SERVICE_NAME};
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
    if arg.as_deref() == Some("--install-menu") {
        match install_context_menu() {
            Ok(()) => println!("Integrazione \"{SERVICE_NAME}\" installata."),
            Err(e) => println!("Errore: {e}"),
        }
        return Ok(());
    }
    if arg.as_deref() == Some("--uninstall-menu") {
        match uninstall_context_menu() {
            Ok(()) => println!("Integrazione rimossa."),
            Err(e) => println!("Errore: {e}"),
        }
        return Ok(());
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("SpaceFileMap — spazio disco")
            .with_inner_size([1180.0, 760.0])
            .with_min_inner_size([560.0, 420.0])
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
            let mut app = SpaceFileMap::default();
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
        update.install();
    }
    Ok(())
}
