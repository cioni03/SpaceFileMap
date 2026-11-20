use crate::{
    model::{
        node_at, pretty_count, pretty_size, remove_child, truncate, Action, Info, Message, Node,
        SortColumn, SortOrder, View,
    },
    platform::{
        context_menu_installed, delete_to_trash, install_context_menu, open_file,
        uninstall_context_menu,
    },
    scanner::{scan, ScanContext},
    ui::{
        components::{accent_button, card, indeterminate_bar, logo},
        theme::{sb, ACCENT_2, BG, CARD, DIM, HOVER_ROW, PANEL, RED, STROKE, TEXT},
        views::{draw_composition, draw_details, draw_list, draw_map, draw_top_items, FrameOutput},
    },
};
use eframe::egui::{
    self, Align, Align2, Button, Color32, FontId, Frame, Key, Layout, Margin, RichText, ScrollArea,
    Stroke, TextEdit, Vec2,
};
use std::{
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, RwLock,
    },
    thread,
    time::{Duration, Instant},
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub struct SpaceFileMap {
    pub root: Option<Node>,
    pub root_path: PathBuf,
    pub current: Vec<usize>,
    pub receiver: Option<Receiver<Message>>,
    pub cancel_token: Option<Arc<AtomicBool>>,
    pub busy: bool,
    pub error: Option<String>,
    pub path_input: String,
    pub mode: View,
    pub status: String,
    pub hover: Option<Info>,
    pub selected: Option<Info>,
    pub progress_count: usize,
    pub progress_path: String,
    pub scan_start: Instant,
    pub scan_secs: Option<f64>,
    pub status_at: Option<Instant>,
    pub pending_delete: Option<Info>,
    pub quick: Vec<(&'static str, PathBuf)>,
    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub search_query: String,
}

impl Default for SpaceFileMap {
    fn default() -> Self {
        let home = PathBuf::from(
            std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .unwrap_or_else(|_| ".".into()),
        );
        let mut quick = vec![("Home", home.clone())];
        for (label, rel) in [
            ("Scrivania", "Desktop"),
            ("Documenti", "Documents"),
            ("Download", "Downloads"),
        ] {
            let p = home.join(rel);
            if p.is_dir() {
                quick.push((label, p));
            }
        }
        #[cfg(target_os = "macos")]
        {
            let apps = PathBuf::from("/Applications");
            if apps.is_dir() {
                quick.push(("Applicazioni", apps));
            }
        }
        Self {
            root: None,
            root_path: home.clone(),
            current: vec![],
            receiver: None,
            cancel_token: None,
            busy: false,
            error: None,
            path_input: home.display().to_string(),
            mode: View::Map,
            status: "Scegli una cartella per iniziare".into(),
            hover: None,
            selected: None,
            progress_count: 0,
            progress_path: String::new(),
            scan_start: Instant::now(),
            scan_secs: None,
            status_at: None,
            pending_delete: None,
            quick,
            sort_col: SortColumn::Size,
            sort_order: SortOrder::Descending,
            search_query: String::new(),
        }
    }
}

impl SpaceFileMap {
    pub fn cancel_scan(&mut self) {
        if let Some(token) = &self.cancel_token {
            token.store(true, Ordering::Relaxed);
        }
        self.busy = false;
        self.receiver = None;
        self.status = "Analisi annullata".into();
        self.status_at = Some(Instant::now());
    }

    pub fn start_scan(&mut self, path: PathBuf) {
        // Annulla qualsiasi scansione attiva precedente
        if let Some(token) = &self.cancel_token {
            token.store(true, Ordering::Relaxed);
        }

        // Espande "~" e rende il percorso assoluto, cosi' breadcrumb,
        // Finder e copia-incolla funzionano sempre.
        let mut path = path;
        if let Some(rest) = path.display().to_string().strip_prefix("~/") {
            if let Ok(home) = std::env::var("HOME") {
                path = Path::new(&home).join(rest);
            }
        }
        path = path.canonicalize().unwrap_or(path);

        let cancel_token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel_token.clone());
        self.root_path = path.clone();
        self.busy = true;
        self.error = None;
        self.scan_start = Instant::now();
        self.scan_secs = None;
        self.progress_count = 0;
        self.progress_path.clear();
        self.path_input = path.display().to_string();

        let (tx, rx): (Sender<Message>, Receiver<Message>) = mpsc::channel();
        self.receiver = Some(rx);

        let target_path = path.clone();
        thread::spawn(move || {
            let count = Arc::new(AtomicUsize::new(0));
            let current_path = Arc::new(RwLock::new(target_path.display().to_string()));

            let ctx = ScanContext {
                cancel_token: cancel_token.clone(),
                count: count.clone(),
                current_path: current_path.clone(),
            };

            // Thread reporter leggero per aggiornare periodicamente la UI
            let tx_progress = tx.clone();
            let count_reporter = count.clone();
            let current_path_reporter = current_path.clone();
            let cancel_reporter = cancel_token.clone();
            let reporter_handle = thread::spawn(move || {
                while !cancel_reporter.load(Ordering::Relaxed) {
                    thread::sleep(Duration::from_millis(80));
                    let cnt = count_reporter.load(Ordering::Relaxed);
                    let p = current_path_reporter
                        .read()
                        .map(|g| g.clone())
                        .unwrap_or_default();
                    if tx_progress.send(Message::Progress(cnt, p)).is_err() {
                        break;
                    }
                }
            });

            let result = scan(&target_path, &ctx);

            // Segnala al thread reporter di terminare
            cancel_token.store(true, Ordering::Relaxed);
            let _ = reporter_handle.join();

            let message = match result {
                Ok(node) if node.is_dir() => {
                    let total = count.load(Ordering::Relaxed);
                    Message::Done {
                        root: node,
                        count: total,
                        root_path: target_path,
                    }
                }
                Ok(_) => Message::Failed("Inserisci una cartella, non un file.".into()),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Message::Cancelled,
                Err(e) => Message::Failed(format!("Impossibile leggere la cartella: {e}")),
            };
            let _ = tx.send(message);
        });
    }
}

impl eframe::App for SpaceFileMap {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.receiver {
            loop {
                match rx.try_recv() {
                    Ok(Message::Progress(count, path)) => {
                        self.progress_count = count;
                        self.progress_path = path;
                    }
                    Ok(message) => {
                        self.busy = false;
                        self.receiver = None;
                        match message {
                            Message::Done {
                                root,
                                count,
                                root_path,
                            } => {
                                self.status = format!("{} elementi analizzati", count);
                                self.status_at = Some(Instant::now());
                                self.root = Some(root);
                                self.root_path = root_path;
                                self.current.clear();
                                self.selected = None;
                                self.scan_secs = Some(self.scan_start.elapsed().as_secs_f64());
                            }
                            Message::Failed(e) => {
                                self.error = Some(e);
                                self.status = "Errore".into();
                                self.status_at = Some(Instant::now());
                            }
                            Message::Cancelled => {
                                self.status = "Analisi annullata".into();
                                self.status_at = Some(Instant::now());
                            }
                            Message::Progress(..) => unreachable!(),
                        }
                        break;
                    }
                    Err(_) => break,
                }
            }
        }
        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(80));
        }

        // Drag & drop di una cartella.
        if !self.busy {
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .find(|p| p.is_dir())
            });
            if let Some(path) = dropped {
                self.start_scan(path);
            }
        }

        let mut pick_folder = false;
        let mut scan_now = false;
        let mut out = FrameOutput {
            hover: None,
            selected: self.selected.clone(),
            action: None,
            copy: None,
            status: None,
            delete: None,
        };
        let mut jump: Option<usize> = None;

        egui::TopBottomPanel::top("header")
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    logo(ui, 27.0);
                    ui.add_space(9.0);
                    ui.label(RichText::new("SpaceFileMap").font(sb(16.0)).color(TEXT));
                    ui.add_space(16.0);
                    let edit_w = (ui.available_width() - 440.0).max(220.0);
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.path_input)
                            .hint_text("Percorso della cartella da analizzare…")
                            .desired_width(edit_w)
                            .margin(Margin::symmetric(9, 5)),
                    );
                    if edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                        scan_now = true;
                    }
                    ui.add_space(8.0);
                    if accent_button(ui, "Sfoglia…", Vec2::new(112.0, 30.0)) && !self.busy {
                        pick_folder = true;
                    }
                    ui.add_space(6.0);
                    if ui
                        .add_enabled(
                            !self.busy && self.root.is_some(),
                            Button::new(RichText::new("Aggiorna").color(TEXT).size(12.5))
                                .min_size(Vec2::new(0.0, 30.0)),
                        )
                        .clicked()
                    {
                        scan_now = true;
                    }
                    ui.add_space(6.0);
                    for (view, label) in [(View::Map, "Mappa"), (View::List, "Elenco")] {
                        let active = self.mode == view;
                        if ui
                            .add(
                                Button::new(RichText::new(label).size(12.5).color(if active {
                                    TEXT
                                } else {
                                    DIM
                                }))
                                .fill(if active {
                                    HOVER_ROW
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if active { STROKE } else { Color32::TRANSPARENT },
                                ))
                                .min_size(Vec2::new(84.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.mode = view;
                        }
                        ui.add_space(4.0);
                    }
                    if self.busy {
                        ui.add_space(8.0);
                        ui.add(egui::Spinner::new().size(18.0));
                        ui.add_space(6.0);
                        if ui
                            .add(
                                Button::new(
                                    RichText::new("Annulla").size(12.0).color(Color32::WHITE),
                                )
                                .fill(RED)
                                .min_size(Vec2::new(64.0, 26.0)),
                            )
                            .clicked()
                        {
                            self.cancel_scan();
                        }
                    }
                });
            });

        if let Some(root) = self.root.as_ref() {
            let node = node_at(root, &self.current);
            egui::TopBottomPanel::top("navbar")
                .frame(Frame::default().fill(PANEL).inner_margin(Margin {
                    left: 14,
                    right: 22,
                    top: 4,
                    bottom: 4,
                }))
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if !self.current.is_empty()
                            && ui
                                .add(
                                    Button::new(
                                        RichText::new("\u{2039}  Su").size(12.5).color(TEXT),
                                    )
                                    .fill(Color32::TRANSPARENT)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(46.0, 22.0)),
                                )
                                .clicked()
                        {
                            jump = Some(self.current.len() - 1);
                        }
                        ScrollArea::horizontal()
                            .id_salt("crumbs")
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    for k in 0..=self.current.len() {
                                        if k > 0 {
                                            ui.label(RichText::new("›").size(12.0).color(DIM));
                                        }
                                        let crumb = node_at(root, &self.current[..k]);
                                        let is_last = k == self.current.len();
                                        if is_last {
                                            ui.label(
                                                RichText::new(truncate(&crumb.name, 28))
                                                    .font(sb(12.5))
                                                    .color(TEXT),
                                            );
                                        } else if ui
                                            .add(
                                                Button::new(
                                                    RichText::new(truncate(&crumb.name, 20))
                                                        .size(12.5)
                                                        .color(DIM),
                                                )
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                            )
                                            .clicked()
                                        {
                                            jump = Some(k);
                                        }
                                    }
                                })
                            });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let mut stats = format!(
                                "{} · {} file · {} cartelle",
                                pretty_size(node.size),
                                pretty_count(node.file_count()),
                                pretty_count(node.dir_count().saturating_sub(1))
                            );
                            if let Some(secs) = self.scan_secs {
                                stats.push_str(&format!(" · {:.1} s", secs));
                            }
                            ui.label(RichText::new(stats).size(12.0).color(DIM));

                            ui.add_space(10.0);
                            if !self.search_query.is_empty()
                                && ui
                                    .add(
                                        Button::new(RichText::new("✕").size(11.0).color(DIM))
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                            {
                                self.search_query.clear();
                            }
                            ui.add(
                                TextEdit::singleline(&mut self.search_query)
                                    .hint_text("🔍 Filtra…")
                                    .desired_width(110.0)
                                    .margin(Margin::symmetric(6, 2)),
                            );
                        });
                    });
                });
        }

        let wide = ctx.screen_rect().width() >= 980.0;
        if wide {
            if let Some(root_ref) = self.root.as_ref() {
                let current = self.current.clone();
                let root_path_ref = self.root_path.clone();

                egui::SidePanel::right("sidebar")
                    .resizable(false)
                    .exact_width(306.0)
                    .frame(
                        Frame::default()
                            .fill(PANEL)
                            .inner_margin(Margin::symmetric(10, 12)),
                    )
                    .show(ctx, |ui| {
                        ScrollArea::vertical().show(ui, |ui| {
                            let node = node_at(root_ref, &current);
                            card(ui, "COMPOSIZIONE", |ui| {
                                draw_composition(ui, node);
                            });
                            ui.add_space(10.0);
                            card(ui, "PIÙ PESANTI", |ui| {
                                draw_top_items(ui, &root_path_ref, root_ref, &current, &mut out);
                            });
                            ui.add_space(10.0);
                            card(ui, "DETTAGLI", |ui| {
                                let info = self.hover.as_ref().or(out.selected.as_ref()).cloned();
                                draw_details(ui, info.as_ref(), &mut out);
                            });
                        });
                    });
            }
        }

        egui::TopBottomPanel::bottom("footer")
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let fresh = self
                        .status_at
                        .map(|at| at.elapsed() < Duration::from_secs(5))
                        .unwrap_or(false);
                    let left = if fresh {
                        self.status.clone()
                    } else if self.busy {
                        format!(
                            "Analisi di {} · {} elementi finora",
                            truncate(&self.progress_path, 64),
                            pretty_count(self.progress_count as u64)
                        )
                    } else {
                        "Click: entra nelle cartelle, apre i file · Tasto destro: copia, mostra e altro · Backspace: indietro".into()
                    };
                    ui.label(RichText::new(left).size(11.5).color(DIM));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(format!("v{APP_VERSION}")).size(11.0).color(DIM));
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(Frame::default().fill(BG).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                if let Some(message) = self.error.clone() {
                    egui::Frame::default()
                        .fill(Color32::from_rgb(44, 20, 24))
                        .corner_radius(10.0)
                        .stroke(Stroke::new(
                            1.0_f32,
                            Color32::from_rgba_unmultiplied(255, 107, 99, 60),
                        ))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.label(RichText::new("Errore").font(sb(12.5)).color(RED));
                                ui.label(RichText::new(message).size(12.5).color(TEXT));
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new("Chiudi").size(12.0).color(DIM),
                                        )
                                        .fill(Color32::TRANSPARENT)
                                        .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                                {
                                    self.error = None;
                                }
                            });
                        });
                    ui.add_space(10.0);
                }
                if let Some(root) = self.root.as_ref() {
                    let mode = self.mode;
                    let current = self.current.clone();
                    let root_path = self.root_path.clone();
                    if mode == View::Map {
                        draw_map(ui, &root_path, root, &current, &self.search_query, &mut out);
                    } else {
                        draw_list(
                            ui,
                            &root_path,
                            root,
                            &current,
                            &self.search_query,
                            &mut self.sort_col,
                            &mut self.sort_order,
                            &mut out,
                        );
                    }
                } else if self.busy {
                    ui.vertical_centered(|ui| {
                        ui.add_space(ui.available_height() * 0.28);
                        egui::Frame::default()
                            .fill(CARD)
                            .corner_radius(16.0)
                            .stroke(Stroke::new(1.0_f32, STROKE))
                            .inner_margin(Margin::same(30))
                            .show(ui, |ui| {
                                ui.set_width(420.0);
                                ui.add(egui::Spinner::new().size(30.0));
                                ui.add_space(12.0);
                                ui.label(
                                    RichText::new("Analisi in corso…")
                                        .font(sb(17.0))
                                        .color(TEXT),
                                );
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(truncate(&self.path_input, 60))
                                        .size(12.5)
                                        .color(DIM),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} elementi analizzati",
                                        pretty_count(self.progress_count as u64)
                                    ))
                                    .size(13.0)
                                    .color(TEXT),
                                );
                                ui.add_space(12.0);
                                indeterminate_bar(ui, 300.0);
                                ui.add_space(16.0);
                                if ui
                                    .add(
                                        Button::new(
                                            RichText::new("Annulla analisi")
                                                .size(13.0)
                                                .color(Color32::WHITE),
                                        )
                                        .fill(RED)
                                        .min_size(Vec2::new(140.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    self.cancel_scan();
                                }
                            });
                    });
                } else {
                    ui.vertical_centered(|ui| {
                        ui.add_space((ui.available_height() * 0.08).max(12.0));
                        egui::Frame::default()
                            .fill(CARD)
                            .corner_radius(16.0)
                            .stroke(Stroke::new(1.0_f32, STROKE))
                            .inner_margin(Margin::same(28))
                            .show(ui, |ui| {
                                ui.set_min_width(500.0);
                                logo(ui, 48.0);
                                ui.add_space(14.0);
                                ui.label(RichText::new("SpaceFileMap").font(sb(22.0)).color(TEXT));
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        "Vedi in un colpo d'occhio cosa occupa spazio sul disco.",
                                    )
                                    .size(13.5)
                                    .color(DIM),
                                );
                                ui.add_space(16.0);
                                if accent_button(ui, "Scegli cartella…", Vec2::new(210.0, 36.0)) {
                                    pick_folder = true;
                                }
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new("oppure trascina una cartella in questa finestra")
                                        .size(11.5)
                                        .color(DIM),
                                );
                                ui.add_space(18.0);
                                ui.separator();
                                ui.add_space(4.0);
                                ui.label(RichText::new("Scorciatoie").font(sb(11.0)).color(DIM));
                                ui.add_space(8.0);
                                let quick = self.quick.clone();
                                let chip_font = FontId::proportional(13.0);
                                let chip_w = |ui: &egui::Ui, t: &str| {
                                    ui.painter()
                                        .layout(
                                            t.to_string(),
                                            chip_font.clone(),
                                            TEXT,
                                            f32::INFINITY,
                                        )
                                        .size()
                                        .x
                                        + 28.0
                                };
                                let max_row = 420.0f32;
                                let mut rows: Vec<Vec<(&'static str, PathBuf, f32)>> = vec![];
                                let mut cur: Vec<(&'static str, PathBuf, f32)> = vec![];
                                let mut cur_w = 0.0f32;
                                for (label, path) in &quick {
                                    let cw = chip_w(ui, label);
                                    if cur_w + cw > max_row && !cur.is_empty() {
                                        rows.push(std::mem::take(&mut cur));
                                        cur_w = 0.0;
                                    }
                                    cur.push((label, path.clone(), cw));
                                    cur_w += cw + 6.0;
                                }
                                if !cur.is_empty() {
                                    rows.push(cur);
                                }
                                for row in &rows {
                                    let total: f32 = row.iter().map(|(_, _, w)| *w).sum::<f32>()
                                        + 6.0 * row.len().saturating_sub(1) as f32;
                                    ui.horizontal(|ui| {
                                        ui.add_space(((max_row - total) / 2.0).max(0.0) / 1.0);
                                        for (label, path, cw) in row {
                                            if ui
                                                .add(
                                                    Button::new(
                                                        RichText::new(*label)
                                                            .size(13.0)
                                                            .color(TEXT),
                                                    )
                                                    .fill(PANEL)
                                                    .stroke(Stroke::new(1.0_f32, STROKE))
                                                    .min_size(Vec2::new(*cw, 32.0)),
                                                )
                                                .clicked()
                                                && !self.busy
                                            {
                                                self.start_scan(path.clone());
                                            }
                                            ui.add_space(6.0);
                                        }
                                    });
                                    ui.add_space(6.0);
                                }
                                ui.add_space(10.0);
                                let installed = context_menu_installed();
                                let label = if installed {
                                    "Rimuovi \"Apri cartella con SpaceFileMap\" dal menu tasto destro"
                                } else {
                                    "Aggiungi \"Apri cartella con SpaceFileMap\" al menu tasto destro"
                                };
                                if ui
                                    .add(
                                        Button::new(RichText::new(label).size(11.5).color(ACCENT_2))
                                            .fill(Color32::TRANSPARENT)
                                            .stroke(Stroke::NONE),
                                    )
                                    .clicked()
                                {
                                    let result = if installed {
                                        uninstall_context_menu()
                                    } else {
                                        install_context_menu()
                                    };
                                    match result {
                                        Ok(()) => {
                                            self.status = if installed {
                                                "Integrazione rimossa dal menu contestuale".into()
                                            } else {
                                                "Aggiunto al menu contestuale: tasto destro su una cartella".into()
                                            };
                                            self.status_at = Some(Instant::now());
                                        }
                                        Err(e) => self.error = Some(e),
                                    }
                                }
                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new(format!("v{APP_VERSION}"))
                                        .size(10.5)
                                        .color(DIM),
                                );
                            });
                    });
                }
            });

        self.hover = out.hover;
        if let Some(info) = out.selected {
            self.selected = Some(info);
        }
        if let Some(info) = out.delete {
            self.pending_delete = Some(info);
        }

        // Finestra di conferma per l'eliminazione (centrata, sopra tutto).
        let mut confirm_delete = false;
        if self.pending_delete.is_some() {
            let mut close = false;
            egui::Window::new("Elimina elemento")
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    let req = self.pending_delete.as_ref().unwrap();
                    ui.set_min_width(400.0);
                    ui.label(
                        RichText::new(format!("«{}»", truncate(&req.name, 40)))
                            .font(sb(14.5))
                            .color(TEXT),
                    );
                    ui.label(
                        RichText::new(format!(
                            "{} · {}",
                            pretty_size(req.size),
                            if req.dir { "cartella" } else { "file" }
                        ))
                        .size(12.5)
                        .color(DIM),
                    );
                    ui.add_space(2.0);
                    ui.label(RichText::new(req.path.clone()).size(11.0).color(DIM));
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("L'elemento verra' spostato nel Cestino.")
                            .size(12.5)
                            .color(TEXT),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(
                                Button::new(
                                    RichText::new("Sposta nel Cestino").color(Color32::WHITE),
                                )
                                .fill(RED),
                            )
                            .clicked()
                        {
                            confirm_delete = true;
                            close = true;
                        }
                        if ui.button("Annulla").clicked() {
                            close = true;
                        }
                    });
                });
            if close {
                self.pending_delete = None;
            }
        }
        if confirm_delete {
            if let Some(req) = self.pending_delete.take() {
                if delete_to_trash(Path::new(&req.path)) {
                    if let Some(root) = self.root.as_mut() {
                        remove_child(root, &req.idx);
                    }
                    self.selected = None;
                    self.status = format!("«{}» spostato nel Cestino", truncate(&req.name, 30));
                } else {
                    self.error = Some(format!(
                        "Impossibile eliminare «{}»",
                        truncate(&req.name, 30)
                    ));
                    self.status = "Eliminazione non riuscita".into();
                }
                self.status_at = Some(Instant::now());
            }
        }

        if pick_folder && !self.busy {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Scegli la cartella da analizzare")
                .pick_folder()
            {
                self.start_scan(path);
            }
        } else if scan_now && !self.busy {
            self.start_scan(PathBuf::from(self.path_input.trim()));
        }
        if let Some(action) = out.action {
            match action {
                Action::Navigate(path) if !path.is_empty() => self.current = path,
                Action::OpenFile(path) => {
                    if let Err(e) = open_file(&path) {
                        self.error = Some(format!("Apertura fallita: {e}"));
                    }
                }
                Action::Navigate(_) => {}
            }
        }
        if let Some(text) = out.copy {
            ctx.copy_text(text);
            self.status = "Percorso copiato negli appunti".into();
            self.status_at = Some(Instant::now());
        }
        if let Some(message) = out.status {
            self.status = message;
            self.status_at = Some(Instant::now());
        }
        if let Some(k) = jump {
            self.current.truncate(k);
        }
        let wants_kb = ctx.wants_keyboard_input();
        if !wants_kb
            && (ctx.input(|i| i.key_pressed(Key::Backspace))
                || ctx.input(|i| i.key_pressed(Key::Escape)))
            && !self.current.is_empty()
        {
            self.current.pop();
        }
    }
}
