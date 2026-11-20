use crate::updater::{self, Update};
use eframe::egui;
use std::{
    sync::mpsc::{self, Receiver},
    thread,
};

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
use std::sync::mpsc::Sender;

#[derive(Default)]
pub struct Updates {
    checking: Option<Receiver<Option<Update>>>,
    available: Option<Update>,
    error: Option<String>,
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    automatic: Option<Automatic>,
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
struct Automatic {
    target: updater::Target,
    restart: Sender<updater::Prepared>,
    download: Option<Receiver<Result<updater::Prepared, String>>>,
    prepared: Option<updater::Prepared>,
    restarting: bool,
}

fn background<T: Send + 'static>(
    ctx: &egui::Context,
    work: impl FnOnce() -> T + Send + 'static,
) -> Receiver<T> {
    let (tx, rx) = mpsc::channel();
    let ctx = ctx.clone();
    thread::spawn(move || {
        let _ = tx.send(work());
        ctx.request_repaint();
    });
    rx
}

impl Updates {
    pub fn start(&mut self, ctx: &egui::Context) {
        self.checking = Some(background(ctx, updater::check));
    }

    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    pub fn enable_install(&mut self, restart: Sender<updater::Prepared>) {
        if let Some(target) = updater::Target::running_appimage() {
            self.automatic = Some(Automatic {
                target,
                restart,
                download: None,
                prepared: None,
                restarting: false,
            });
        }
    }

    pub fn restarting(&self) -> bool {
        #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
        {
            self.automatic.as_ref().is_some_and(|a| a.restarting)
        }
        #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
        false
    }

    pub fn draw(&mut self, ctx: &egui::Context, idle: bool) {
        if let Some(rx) = &self.checking {
            match rx.try_recv() {
                Ok(update) => {
                    self.available = update;
                    self.checking = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.checking = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        let Some(update) = self.available.take() else {
            return;
        };
        let mut skip = false;
        egui::Window::new("Aggiornamento disponibile")
            .collapsible(false)
            .resizable(false)
            .default_width(340.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                ui.label(format!("SpaceFileMap {} è disponibile.", update.tag));
                #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
                let downloading = if let Some(automatic) = self.automatic.as_mut() {
                    automatic.draw(ui, &update, idle, &mut self.error)
                } else {
                    manual(ui, &update, &mut self.error);
                    false
                };
                #[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
                let downloading = {
                    let _ = idle;
                    manual(ui, &update, &mut self.error);
                    false
                };
                skip = ui
                    .add_enabled(!downloading, egui::Button::new("Salta questa versione"))
                    .clicked();
                if let Some(error) = &self.error {
                    ui.label(error);
                }
            });
        if skip {
            match update.skip() {
                Ok(()) => {
                    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
                    if let Some(automatic) = &mut self.automatic {
                        automatic.prepared = None;
                    }
                    return;
                }
                Err(e) => self.error = Some(format!("Impossibile salvare la preferenza: {e}")),
            }
        }
        self.available = Some(update);
    }
}

fn manual(ui: &mut egui::Ui, update: &Update, error: &mut Option<String>) {
    ui.label("L’installazione automatica non è disponibile qui.");
    if ui.button("Aggiorna (apri la release)").clicked() {
        if let Err(e) = open::that_detached(&update.release_url) {
            *error = Some(format!("Impossibile aprire la release: {e}"));
        }
    }
    ui.hyperlink_to("Pagina della release", &update.release_url);
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
impl Automatic {
    fn draw(
        &mut self,
        ui: &mut egui::Ui,
        update: &Update,
        idle: bool,
        error: &mut Option<String>,
    ) -> bool {
        if !update.digest_available() {
            manual(ui, update, error);
            return false;
        }
        if let Some(rx) = &self.download {
            match rx.try_recv() {
                Ok(Ok(prepared)) => self.prepared = Some(prepared),
                Ok(Err(e)) => *error = Some(format!("Download o verifica non riusciti: {e}")),
                Err(mpsc::TryRecvError::Disconnected) => {
                    *error = Some("Download interrotto.".into());
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.spinner();
                    ui.label("Scaricamento e verifica in corso…");
                    return true;
                }
            }
            self.download = None;
        }
        if self.prepared.is_some() {
            if idle {
                ui.label("Pacchetto verificato. Il riavvio chiuderà la sessione corrente.");
            } else {
                ui.label("Pacchetto verificato. Attendi la fine delle operazioni in corso.");
            }
            if ui
                .add_enabled(idle, egui::Button::new("Installa e riavvia"))
                .clicked()
            {
                if self.restart.send(self.prepared.take().unwrap()).is_ok() {
                    self.restarting = true;
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    *error = Some("Impossibile avviare l’installazione.".into());
                }
            }
        } else if ui.button("Aggiorna").clicked() {
            let target = self.target.clone();
            let update = update.clone();
            *error = None;
            self.download = Some(background(ui.ctx(), move || update.prepare(target)));
        }
        ui.hyperlink_to("Pagina della release", &update.release_url);
        self.download.is_some() || self.restarting
    }
}
