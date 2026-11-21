use crate::{
    model::{
        node_at, path_at, pretty_count, pretty_size, remove_child, truncate, Action, Info, Message,
        Node, SortColumn, SortOrder, View,
    },
    platform::{
        context_menu_installed, delete_to_trash, install_context_menu, open_file,
        uninstall_context_menu, HOME_SHORTCUTS,
    },
    scanner::{scan, ScanContext},
    ui::{
        components::{accent_button, card, indeterminate_bar, logo},
        theme::{sb, ACCENT, ACCENT_2, BG, CARD, DIM, PANEL, RED, STROKE, TEXT},
        updates::Updates,
        views::{draw_composition, draw_details, draw_list, draw_map, draw_top_items, FrameOutput},
    },
    updater::APP_VERSION,
};
use eframe::egui::{
    self, Button, Color32, Frame, Key, Label, Margin, RichText, ScrollArea, Stroke, TextEdit, Vec2,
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

const SIDEBAR_MIN_WIDTH: f32 = 1030.0;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InspectorTab {
    #[default]
    Details,
    Composition,
    TopItems,
}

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
    show_inspector: bool,
    inspector_tab: InspectorTab,
    results_id: u64,
    scan_workers: Vec<thread::JoinHandle<()>>,
    pub updates: Updates,
}

impl Default for SpaceFileMap {
    fn default() -> Self {
        let home = PathBuf::from(
            std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .unwrap_or_else(|_| ".".into()),
        );
        let quick = quick_folders(&home);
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
            show_inspector: true,
            inspector_tab: InspectorTab::default(),
            results_id: 0,
            scan_workers: Vec::new(),
            updates: Updates::default(),
        }
    }
}

fn quick_folders(home: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut quick = vec![("Home", home.to_path_buf())];
    for (label, name) in HOME_SHORTCUTS {
        let path = home.join(name);
        // On macOS even checking metadata can trigger a privacy prompt. Don't
        // touch these folders until the user explicitly asks to scan one.
        if cfg!(target_os = "macos") || path.is_dir() {
            quick.push((label, path));
        }
    }
    #[cfg(target_os = "macos")]
    quick.push(("Applicazioni", PathBuf::from("/Applications")));
    quick
}

fn scan_error(error: &std::io::Error) -> String {
    if cfg!(target_os = "macos") && error.kind() == std::io::ErrorKind::PermissionDenied {
        return "Accesso negato. Riprova selezionando la cartella con «Sfoglia…». Se il problema continua, verifica i permessi di SpaceFileMap in Impostazioni di Sistema → Privacy e Sicurezza → File e cartelle.".into();
    }
    format!("Impossibile leggere la cartella: {error}")
}

impl SpaceFileMap {
    pub fn cancel_scan(&mut self) {
        if let Some(token) = self.cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        self.busy = false;
        self.receiver = None;
        self.status = "Analisi annullata".into();
        self.status_at = Some(Instant::now());
        self.restore_path_input();
    }

    fn restore_path_input(&mut self) {
        if self.root.is_some() {
            self.path_input = self.root_path.display().to_string();
        }
    }

    pub fn start_scan(&mut self, path: PathBuf) {
        // Annulla qualsiasi scansione attiva precedente
        if let Some(token) = &self.cancel_token {
            token.store(true, Ordering::Relaxed);
        }

        // Espande "~" senza leggere la cartella dal thread della UI.
        let mut path = path;
        if let Some(rest) = path.display().to_string().strip_prefix("~/") {
            if let Ok(home) = std::env::var("HOME") {
                path = Path::new(&home).join(rest);
            }
        }
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel_token.clone());
        self.busy = true;
        self.error = None;
        self.scan_start = Instant::now();
        self.progress_count = 0;
        self.path_input = path.display().to_string();
        self.progress_path = self.path_input.clone();

        let (tx, rx): (Sender<Message>, Receiver<Message>) = mpsc::channel();
        self.receiver = Some(rx);

        // Una scansione annullata può essere ancora bloccata da un prompt
        // di macOS. Non iniziare un secondo accesso finché non è terminata.
        let previous_workers = std::mem::take(&mut self.scan_workers);
        self.scan_workers.push(thread::spawn(move || {
            for worker in previous_workers {
                let _ = worker.join();
            }
            if cancel_token.load(Ordering::Relaxed) {
                return;
            }
            let target_path = match path.canonicalize() {
                Ok(path) => path,
                Err(error) => {
                    let _ = tx.send(Message::Failed(scan_error(&error)));
                    return;
                }
            };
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
                Err(e) => Message::Failed(scan_error(&e)),
            };
            let _ = tx.send(message);
        }));
    }

    fn navigate(&mut self, path: Vec<usize>) {
        if self.current != path {
            self.current = path;
            self.selected = None;
            self.hover = None;
            self.search_query.clear();
        }
    }

    fn draw_header(&mut self, ctx: &egui::Context) -> (bool, bool) {
        let mut pick = false;
        let mut scan = false;
        let compact = ctx.screen_rect().width() < 678.0;
        egui::TopBottomPanel::top(if compact { "header_compact" } else { "header" })
            .default_height(if compact { 86.0 } else { 54.0 })
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                let brand = |ui: &mut egui::Ui| {
                    logo(ui, 26.0);
                    ui.label(RichText::new("SpaceFileMap").font(sb(15.0)));
                };
                if compact {
                    ui.horizontal(brand);
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    if !compact {
                        brand(ui);
                        ui.add_space(12.0);
                    }
                    let field_width =
                        ui.available_width() - 186.0 - ui.spacing().item_spacing.x * 2.0 - 16.0;
                    let edit = ui.add_enabled(
                        !self.busy,
                        TextEdit::singleline(&mut self.path_input)
                            .hint_text("Percorso da analizzare")
                            .desired_width(field_width.max(40.0))
                            .margin(Margin::symmetric(8, 7)),
                    );
                    scan |= edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    pick = ui
                        .add_enabled(
                            !self.busy,
                            Button::new("Sfoglia…").min_size(Vec2::new(86.0, 32.0)),
                        )
                        .clicked();

                    if self.busy {
                        if ui
                            .add(Button::new("Annulla").min_size(Vec2::new(100.0, 32.0)))
                            .clicked()
                        {
                            self.cancel_scan();
                        }
                    } else {
                        let refresh = self.root.is_some()
                            && self.path_input == self.root_path.to_string_lossy();
                        scan |= ui
                            .add_enabled(
                                !self.path_input.trim().is_empty(),
                                Button::new(
                                    RichText::new(if refresh { "Aggiorna" } else { "Analizza" })
                                        .color(BG),
                                )
                                .fill(ACCENT)
                                .min_size(Vec2::new(100.0, 32.0)),
                            )
                            .clicked();
                    }
                });
            });
        (pick, scan)
    }

    fn draw_navigation(&mut self, ctx: &egui::Context, wide: bool) {
        let Some(root) = self.root.as_ref() else {
            return;
        };
        let node = node_at(root, &self.current);
        let mut jump = None;
        egui::TopBottomPanel::top("results_toolbar")
            .default_height(90.0)
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.current.is_empty(),
                            Button::new("‹  Su").min_size(Vec2::new(54.0, 28.0)),
                        )
                        .on_hover_text("Torna alla cartella superiore (Backspace)")
                        .clicked()
                    {
                        jump = Some(self.current.len() - 1);
                    }
                    let stats = format!(
                        "{}  ·  {} file  ·  {} cartelle",
                        pretty_size(node.size),
                        pretty_count(node.file_count()),
                        pretty_count(node.dir_count().saturating_sub(1)),
                    );
                    let mut stats_help = stats.clone();
                    if let Some(secs) = self.scan_secs {
                        stats_help.push_str(&format!("\nTempo di analisi: {secs:.1} s"));
                    }
                    let stat_width = ui
                        .painter()
                        .layout_no_wrap(stats.clone(), egui::FontId::proportional(12.0), DIM)
                        .size()
                        .x;
                    let path_width =
                        (ui.available_width() - stat_width - ui.spacing().item_spacing.x - 2.0)
                            .max(40.0);
                    if let Some(level) = Self::draw_breadcrumb(
                        ui,
                        root,
                        &self.root_path,
                        &self.current,
                        self.results_id,
                        path_width,
                    ) {
                        jump = Some(level);
                    }
                    ui.add(Label::new(RichText::new(stats).size(12.0).color(DIM)).truncate())
                        .on_hover_text(stats_help);
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let compact_inspector = !wide && self.show_inspector;
                    for (view, label) in [(View::Map, "Mappa"), (View::List, "Elenco")] {
                        if ui
                            .add(
                                Button::selectable(!compact_inspector && self.mode == view, label)
                                    .min_size(Vec2::new(66.0, 30.0)),
                            )
                            .clicked()
                        {
                            self.mode = view;
                            if !wide {
                                self.show_inspector = false;
                            }
                        }
                    }
                    if ui
                        .add(
                            Button::selectable(self.show_inspector, "Riepilogo")
                                .min_size(Vec2::new(88.0, 30.0)),
                        )
                        .on_hover_text("Dettagli, tipi di file ed elementi più pesanti")
                        .clicked()
                    {
                        self.show_inspector = !self.show_inspector;
                    }
                    ui.add_space(8.0);
                    ui.add_enabled_ui(wide || !self.show_inspector, |ui| {
                        let width =
                            (ui.available_width() - 32.0 - ui.spacing().item_spacing.x - 16.0)
                                .clamp(40.0, 300.0);
                        ui.add(
                            TextEdit::singleline(&mut self.search_query)
                                .hint_text("Filtra per nome…")
                                .desired_width(width)
                                .margin(Margin::symmetric(8, 6)),
                        )
                        .on_hover_text(
                            "Filtra gli elementi della cartella aperta nella mappa e nell’elenco",
                        );
                        if ui
                            .add_enabled(
                                !self.search_query.is_empty(),
                                Button::new("×").min_size(Vec2::new(32.0, 30.0)),
                            )
                            .on_hover_text("Azzera il filtro")
                            .clicked()
                        {
                            self.search_query.clear();
                        }
                    });
                });
            });
        if let Some(k) = jump {
            self.navigate(self.current[..k].to_vec());
        }
    }

    fn draw_breadcrumb(
        ui: &mut egui::Ui,
        root: &Node,
        root_path: &Path,
        current_path: &[usize],
        results_id: u64,
        width: f32,
    ) -> Option<usize> {
        let depth = current_path.len();
        let mut nodes = vec![root];
        for &index in current_path {
            nodes.push(&nodes.last().unwrap().children()[index]);
        }
        let full_path = |level| {
            path_at(root_path, root, &current_path[..level])
                .display()
                .to_string()
        };
        let current = ui
            .painter()
            .layout_no_wrap(nodes[depth].name.clone(), sb(14.0), TEXT);
        let current_width = current.size().x.ceil();
        let button_font = egui::TextStyle::Button.resolve(ui.style());
        let separator = 8.0;
        let gap = separator + 2.0 * ui.spacing().item_spacing.x;
        let padding = 2.0 * ui.spacing().button_padding.x;
        let widths: Vec<_> = nodes[..depth]
            .iter()
            .map(|node| {
                let text =
                    ui.painter()
                        .layout_no_wrap(node.name.clone(), button_font.clone(), TEXT);
                (text.size().x + padding).ceil().max(28.0)
            })
            .collect();
        let content_width = widths.iter().map(|w| w + gap).sum::<f32>() + current_width;
        let end_offset = (content_width - width).max(0.0);
        let draw_row = |ui: &mut egui::Ui| {
            let mut jump = None;
            for (level, &button_width) in widths.iter().enumerate() {
                if ui
                    .add_sized(
                        [button_width, 28.0],
                        Button::new(&nodes[level].name)
                            .wrap_mode(egui::TextWrapMode::Extend)
                            .frame(false),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .on_hover_ui(|ui| {
                        ui.label(full_path(level));
                    })
                    .clicked()
                {
                    jump = Some(level);
                }
                ui.add_sized([separator, 28.0], Label::new(RichText::new("›").color(DIM)));
            }
            ui.add_sized([current_width, 28.0], Label::new(current))
                .on_hover_ui(|ui| {
                    ui.label(full_path(depth));
                });
            jump
        };

        let row = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(
            Vec2::new(width, 36.0),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_min_width(width);
                ui.set_min_height(36.0);
                // Riallinea il finale quando cambia cartella o larghezza, senza annullare lo scroll manuale.
                let anchor_id = ui.make_persistent_id("breadcrumb_anchor");
                let anchor = (egui::Id::new((results_id, current_path)), width, end_offset);
                let reset = ui.data_mut(|data| {
                    let previous = data.get_temp::<(egui::Id, f32, f32)>(anchor_id);
                    data.insert_temp(anchor_id, anchor);
                    previous != Some(anchor)
                });
                if end_offset == 0.0 {
                    return ui
                        .allocate_ui_with_layout(Vec2::new(width, 28.0), row, draw_row)
                        .inner;
                }
                ui.style_mut().always_scroll_the_only_direction = true;
                ui.visuals_mut().clip_rect_margin = 0.0;
                let mut bar = egui::style::ScrollStyle::solid();
                bar.bar_width = 5.0;
                bar.bar_inner_margin = 1.0;
                bar.bar_outer_margin = 1.0;
                ui.spacing_mut().scroll = bar;
                let salt = "breadcrumb_scroll";
                let mut scroll = ScrollArea::horizontal()
                    .id_salt(salt)
                    .max_width(width)
                    .min_scrolled_width(0.0)
                    .max_height(36.0)
                    .auto_shrink([false, true])
                    .stick_to_right(true)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible);
                if reset {
                    egui::scroll_area::State::default()
                        .store(ui.ctx(), ui.make_persistent_id(salt));
                    scroll = scroll.horizontal_scroll_offset(end_offset);
                }
                scroll
                    .show(ui, |ui| {
                        ui.allocate_ui_with_layout(Vec2::new(content_width, 28.0), row, draw_row)
                            .inner
                    })
                    .inner
            },
        )
        .inner
    }

    fn draw_footer(&self, ctx: &egui::Context) {
        let fresh = self
            .status_at
            .and_then(|at| Duration::from_secs(5).checked_sub(at.elapsed()));
        if let Some(remaining) = fresh {
            ctx.request_repaint_after(remaining);
        }
        let (text, help) = if self.busy {
            (
                format!(
                    "Analisi in corso · {} elementi",
                    pretty_count(self.progress_count as u64)
                ),
                self.progress_path.as_str(),
            )
        } else if fresh.is_some() || self.root.is_none() {
            (self.status.clone(), self.status.as_str())
        } else {
            let hint = "Clic: entra nelle cartelle o seleziona un file · Doppio clic: apre i file";
            (hint.into(), "Usa il tasto destro per aprire, copiare, mostrare o spostare un elemento nel Cestino.")
        };
        egui::TopBottomPanel::bottom("footer")
            .default_height(30.0)
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.add(egui::Spinner::new().size(14.0));
                    }
                    if let Some(skipped) = self
                        .root
                        .as_ref()
                        .map(|root| root.stats().skipped)
                        .filter(|&count| count > 0)
                    {
                        let mut help = format!(
                            "Elementi non analizzati: {}. Le dimensioni si riferiscono solo agli elementi letti.",
                            pretty_count(skipped),
                        );
                        if cfg!(target_os = "macos") {
                            help.push_str("\nPer analizzare Scrivania, Documenti o Download, seleziona la cartella direttamente.");
                        }
                        ui.label(
                            RichText::new("Analisi parziale")
                                .size(11.5)
                                .color(Color32::from_rgb(244, 190, 110)),
                        )
                        .on_hover_text(help);
                    }
                    let version = format!("v{APP_VERSION}");
                    let version_width = ui
                        .painter()
                        .layout_no_wrap(version.clone(), egui::FontId::proportional(11.0), DIM)
                        .size()
                        .x;
                    ui.add_sized(
                        [
                            ui.available_width() - version_width - ui.spacing().item_spacing.x,
                            16.0,
                        ],
                        Label::new(RichText::new(text).size(11.5).color(DIM))
                            .truncate()
                            .halign(egui::Align::Min),
                    )
                    .on_hover_text(help);
                    ui.label(RichText::new(version).size(11.0).color(DIM));
                });
            });
    }

    fn draw_inspector(&mut self, ui: &mut egui::Ui, wide: bool, out: &mut FrameOutput) {
        let root = self.root.as_ref().unwrap();
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (InspectorTab::Details, "Dettagli"),
                (InspectorTab::Composition, "Tipi di file"),
                (InspectorTab::TopItems, "Più pesanti"),
            ] {
                if ui
                    .add(
                        Button::selectable(self.inspector_tab == tab, label)
                            .min_size(Vec2::new(0.0, 28.0)),
                    )
                    .clicked()
                {
                    self.inspector_tab = tab;
                }
            }
        });
        ui.add_space(8.0);
        ScrollArea::vertical()
            .id_salt(("inspector", self.inspector_tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.inspector_tab {
                InspectorTab::Details => card(ui, "ELEMENTO", |ui| {
                    let preview = if wide { self.hover.as_ref() } else { None };
                    let info = self.selected.as_ref().or(preview);
                    draw_details(ui, info, self.selected.is_some(), out);
                }),
                InspectorTab::Composition => card(ui, "SPAZIO PER TIPO", |ui| {
                    draw_composition(ui, node_at(root, &self.current));
                }),
                InspectorTab::TopItems => card(ui, "PIÙ PESANTI IN QUESTA CARTELLA", |ui| {
                    draw_top_items(
                        ui,
                        &self.root_path,
                        root,
                        &self.current,
                        self.selected.as_ref().map(|info| info.idx.as_slice()),
                        out,
                    );
                }),
            });
    }

    fn draw_welcome(&mut self, ui: &mut egui::Ui) -> bool {
        let mut pick = false;
        let mut quick_scan = None;
        let height = ui.available_height();
        let compact = height < 365.0;
        let padding = if compact { 14 } else { 26 };
        let card_height = if self.busy {
            146.0
        } else if compact {
            246.0
        } else {
            344.0
        };
        let top_space = ((height - card_height) / 2.0).clamp(0.0, 132.0);

        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space(top_space);
                let width = ui.available_width().min(590.0);
                ui.vertical_centered(|ui| {
                    Frame::new()
                        .fill(CARD)
                        .corner_radius(18.0)
                        .stroke(Stroke::new(1.0_f32, STROKE))
                        .inner_margin(Margin::same(padding))
                        .shadow(egui::epaint::Shadow {
                            offset: [0, 8],
                            blur: 20,
                            spread: 0,
                            color: Color32::from_black_alpha(52),
                        })
                        .show(ui, |ui| {
                            ui.set_width((width - 2.0 * f32::from(padding) - 2.0).max(0.0));
                            if self.busy {
                                ui.add(egui::Spinner::new().size(26.0));
                                ui.add_space(7.0);
                                ui.label(RichText::new("Analisi in corso…").font(sb(22.0)));
                                ui.add_space(4.0);
                                ui.add(
                                    Label::new(RichText::new(&self.path_input).color(DIM))
                                        .truncate(),
                                )
                                .on_hover_text(&self.path_input);
                                ui.add_space(12.0);
                                indeterminate_bar(ui, ui.available_width().min(280.0));
                                return;
                            }

                            Self::draw_welcome_intro(ui, compact);
                            ui.add_space(if compact { 10.0 } else { 18.0 });
                            pick =
                                accent_button(ui, "Scegli una cartella…", Vec2::new(196.0, 36.0));
                            ui.add_space(5.0);
                            ui.label(
                                RichText::new("Oppure trascina qui una cartella")
                                    .size(12.0)
                                    .color(DIM),
                            );
                            ui.add_space(if compact { 11.0 } else { 20.0 });

                            Frame::new()
                                .fill(PANEL)
                                .corner_radius(12.0)
                                .inner_margin(Margin::symmetric(10, 9))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("CARTELLE RAPIDE").font(sb(11.0)).color(DIM),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let count = self.quick.len().max(1) as f32;
                                        let gap = 6.0;
                                        ui.spacing_mut().item_spacing.x = gap;
                                        let cell = ((ui.available_width() - (count - 1.0) * gap)
                                            / count)
                                            .min(156.0)
                                            .floor();
                                        let inset = (ui.available_width()
                                            - (count * cell + (count - 1.0) * gap))
                                            / 2.0;
                                        ui.add_space(inset);
                                        for (label, path) in &self.quick {
                                            if ui
                                                .add_sized(
                                                    [cell, 30.0],
                                                    Button::new(*label).truncate(),
                                                )
                                                .on_hover_text(path.display().to_string())
                                                .clicked()
                                            {
                                                quick_scan = Some(path.clone());
                                            }
                                        }
                                    });
                                });
                            ui.add_space(if compact { 4.0 } else { 9.0 });
                            self.draw_context_menu_toggle(ui);
                        });
                });
            });
        if let Some(path) = quick_scan {
            self.start_scan(path);
        }
        pick
    }

    fn draw_welcome_intro(ui: &mut egui::Ui, compact: bool) {
        let title = "Scopri cosa occupa spazio";
        let description = "Analizza una cartella e trova subito i file più pesanti.";
        let typography = |ui: &mut egui::Ui| {
            ui.label(RichText::new(title).font(sb(if compact { 22.0 } else { 27.0 })));
            ui.add_space(3.0);
            ui.label(RichText::new(description).size(13.0).color(DIM));
        };
        if compact {
            let width = ui
                .painter()
                .layout_no_wrap(description.into(), egui::FontId::proportional(13.0), DIM)
                .size()
                .x
                .ceil();
            ui.allocate_ui_with_layout(
                Vec2::new(width + 54.0, 48.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    logo(ui, 42.0);
                    ui.vertical(typography);
                },
            );
        } else {
            logo(ui, 64.0);
            ui.add_space(9.0);
            typography(ui);
        }
    }

    fn draw_context_menu_toggle(&mut self, ui: &mut egui::Ui) {
        let installed = context_menu_installed();
        let label = if installed {
            "Rimuovi dal menu contestuale"
        } else {
            "Integra nel menu contestuale"
        };
        if ui
            .add(
                Button::new(
                    RichText::new(label)
                        .size(12.0)
                        .color(ACCENT_2.gamma_multiply(0.75)),
                )
                .frame(false),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Gestisci la voce «Apri cartella con SpaceFileMap» nel file manager.")
            .clicked()
        {
            match if installed {
                uninstall_context_menu()
            } else {
                install_context_menu()
            } {
                Ok(()) => {
                    self.status = if installed {
                        "Integrazione rimossa"
                    } else {
                        "Integrazione attivata"
                    }
                    .into();
                    self.status_at = Some(Instant::now());
                }
                Err(e) => self.error = Some(e),
            }
        }
    }
}

impl eframe::App for SpaceFileMap {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.updates.restarting() {
            return;
        }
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
                        self.cancel_token = None;
                        match message {
                            Message::Done {
                                root,
                                count,
                                root_path,
                            } => {
                                self.status =
                                    format!("{} elementi analizzati", pretty_count(count as u64));
                                self.status_at = Some(Instant::now());
                                self.path_input = root_path.display().to_string();
                                self.root = Some(root);
                                self.root_path = root_path;
                                self.current.clear();
                                self.selected = None;
                                self.hover = None;
                                self.pending_delete = None;
                                self.search_query.clear();
                                self.results_id = self.results_id.wrapping_add(1);
                                self.scan_secs = Some(self.scan_start.elapsed().as_secs_f64());
                            }
                            Message::Failed(e) => {
                                self.restore_path_input();
                                self.error = Some(e);
                                self.status = "Errore".into();
                                self.status_at = Some(Instant::now());
                            }
                            Message::Cancelled => {
                                self.restore_path_input();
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
        if !self.busy && self.pending_delete.is_none() {
            let dropped = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .find(|p| cfg!(target_os = "macos") || p.is_dir())
            });
            if let Some(path) = dropped {
                self.start_scan(path);
            }
        }

        let wide = ctx.screen_rect().width() >= SIDEBAR_MIN_WIDTH;
        let (mut pick_folder, scan_now) = self.draw_header(ctx);
        self.draw_navigation(ctx, wide);
        self.draw_footer(ctx);

        let mut out = FrameOutput::default();
        if wide && self.show_inspector && self.root.is_some() {
            egui::SidePanel::right("sidebar")
                .resizable(false)
                .exact_width(320.0)
                .frame(
                    Frame::default()
                        .fill(PANEL)
                        .inner_margin(Margin::symmetric(12, 10)),
                )
                .show(ctx, |ui| self.draw_inspector(ui, true, &mut out));
        }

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
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Errore").font(sb(12.5)).color(RED));
                                if ui.button("Chiudi").clicked() {
                                    self.error = None;
                                }
                            });
                            ui.add(Label::new(RichText::new(&message).size(12.5)).wrap());
                        });
                    ui.add_space(10.0);
                }
                if self.root.is_some() && !wide && self.show_inspector {
                    self.draw_inspector(ui, false, &mut out);
                } else if let Some(root) = self.root.as_ref() {
                    if self.mode == View::Map {
                        draw_map(
                            ui,
                            &self.root_path,
                            root,
                            &self.current,
                            &self.search_query,
                            self.selected.as_ref().map(|info| info.idx.as_slice()),
                            &mut out,
                        );
                    } else {
                        ui.push_id((self.results_id, &self.current, &self.search_query), |ui| {
                            draw_list(
                                ui,
                                &self.root_path,
                                root,
                                &self.current,
                                &self.search_query,
                                &mut self.sort_col,
                                &mut self.sort_order,
                                self.selected.as_ref().map(|info| info.idx.as_slice()),
                                &mut out,
                            );
                        });
                    }
                } else {
                    pick_folder |= self.draw_welcome(ui);
                }
            });

        self.hover = out.hover;
        if let Some(info) = out.selected {
            self.selected = Some(info);
            self.inspector_tab = InspectorTab::Details;
        }
        if out.show_list {
            self.mode = View::List;
        }
        if let Some(info) = out.delete {
            self.pending_delete = Some(info);
        }

        let modal_open = self.pending_delete.is_some();
        if let Some(req) = self.pending_delete.as_ref() {
            let modal = egui::Modal::new(egui::Id::new("confirm_trash")).show(ctx, |ui| {
                ui.set_width((ctx.screen_rect().width() - 64.0).clamp(220.0, 420.0));
                ui.heading("Spostare nel Cestino?");
                ui.add(Label::new(RichText::new(&req.name).font(sb(14.5))).truncate())
                    .on_hover_text(&req.name);
                ui.label(RichText::new(pretty_size(req.size)).color(DIM));
                ui.add(Label::new(RichText::new(&req.path).color(DIM)).truncate())
                    .on_hover_text(&req.path);
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    let cancel = ui
                        .add(Button::new("Annulla").min_size(Vec2::new(0.0, 30.0)))
                        .clicked();
                    let confirm = ui
                        .add(
                            Button::new(
                                RichText::new("Sposta nel Cestino")
                                    .color(Color32::from_rgb(36, 13, 15)),
                            )
                            .fill(RED)
                            .min_size(Vec2::new(0.0, 30.0)),
                        )
                        .clicked();
                    (confirm, cancel)
                })
                .inner
            });
            let (confirm, cancel) = modal.inner;
            if confirm {
                let req = self.pending_delete.take().unwrap();
                // Il risultato può essere sostituito solo da una nuova scansione.
                if delete_to_trash(Path::new(&req.path)) {
                    if let Some(root) = self.root.as_mut() {
                        remove_child(root, &req.idx);
                    }
                    self.selected = None;
                    self.hover = None;
                    self.status = format!("«{}» spostato nel Cestino", truncate(&req.name, 30));
                } else {
                    self.error = Some(format!(
                        "Impossibile eliminare «{}»",
                        truncate(&req.name, 30)
                    ));
                    self.status = "Eliminazione non riuscita".into();
                }
                self.status_at = Some(Instant::now());
            } else if cancel || modal.should_close() {
                self.pending_delete = None;
            }
        }

        if pick_folder && !self.busy {
            if let Some(path) = rfd::FileDialog::new()
                .set_title("Scegli la cartella da analizzare")
                .pick_folder()
            {
                self.start_scan(path);
            }
        } else if scan_now && !self.busy && !self.path_input.trim().is_empty() {
            self.start_scan(PathBuf::from(self.path_input.trim()));
        }
        if let Some(action) = out.action {
            match action {
                Action::Navigate(path) => {
                    if !wide && self.show_inspector {
                        self.show_inspector = false;
                    }
                    self.navigate(path);
                }
                Action::OpenFile(path) => {
                    if let Err(e) = open_file(&path) {
                        self.error = Some(format!("Apertura fallita: {e}"));
                    }
                }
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
        if !modal_open
            && !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(Key::Backspace))
            && !self.current.is_empty()
        {
            self.navigate(self.current[..self.current.len() - 1].to_vec());
        }
        self.scan_workers.retain(|worker| !worker.is_finished());
        if !self.scan_workers.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if self.pending_delete.is_none() {
            self.updates
                .draw(ctx, !self.busy && self.scan_workers.is_empty());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Cat, Stats};

    #[cfg(target_os = "macos")]
    #[test]
    fn denied_scan_explains_how_to_select_the_folder_or_check_permissions() {
        let message = scan_error(&std::io::ErrorKind::PermissionDenied.into());
        assert!(message.contains("Sfoglia…"));
        assert!(message.contains("File e cartelle"));
        assert!(!scan_error(&std::io::ErrorKind::NotFound.into()).contains("File e cartelle"));
    }

    fn results() -> SpaceFileMap {
        let folder = Node::new_dir(
            "Cartella con un nome molto lungo ".repeat(8),
            1024,
            vec![Node::new_file("esempio.txt".into(), 1024, Cat::Doc)],
            Stats {
                files: 1,
                dirs: 1,
                ..Stats::default()
            },
        );
        SpaceFileMap {
            root: Some(Node::new_dir(
                "Radice".into(),
                1024,
                vec![folder],
                Stats::default(),
            )),
            root_path: PathBuf::from("/cartella"),
            current: vec![0],
            ..Default::default()
        }
    }

    fn draw(
        app: &mut SpaceFileMap,
        ctx: &egui::Context,
        width: f32,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        draw_sized(app, ctx, Vec2::new(width, 420.0), events)
    }

    fn draw_sized(
        app: &mut SpaceFileMap,
        ctx: &egui::Context,
        size: Vec2,
        events: Vec<egui::Event>,
    ) -> egui::FullOutput {
        use eframe::App as _;
        ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, size)),
                events,
                ..Default::default()
            },
            |ctx| app.update(ctx, &mut eframe::Frame::_new_kittest()),
        )
    }

    fn find_visible_label(output: &egui::FullOutput, label: &str) -> Option<egui::Pos2> {
        output.shapes.iter().find_map(|item| match &item.shape {
            egui::Shape::Text(text) if text.galley.job.text == label && !text.galley.elided => {
                let rect = text.galley.rect.translate(text.pos.to_vec2());
                item.clip_rect
                    .expand(0.5)
                    .contains_rect(rect)
                    .then(|| rect.center())
            }
            _ => None,
        })
    }

    fn visible_label(output: &egui::FullOutput, label: &str) -> egui::Pos2 {
        find_visible_label(output, label).unwrap_or_else(|| {
            let shapes: Vec<_> = output
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Text(text) => Some((
                        &text.galley.job.text,
                        text.pos,
                        text.galley.elided,
                        item.clip_rect,
                    )),
                    _ => None,
                })
                .collect();
            panic!("Etichetta assente o tagliata: {label}. {shapes:?}");
        })
    }

    fn click(
        app: &mut SpaceFileMap,
        ctx: &egui::Context,
        width: f32,
        pos: egui::Pos2,
    ) -> egui::FullOutput {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        draw(app, ctx, width, vec![egui::Event::PointerMoved(pos)]);
        draw(app, ctx, width, vec![button(true)]);
        draw(app, ctx, width, vec![button(false)])
    }

    #[test]
    fn toolbar_and_inspector_fit_in_small_and_large_windows() {
        for width in [560.0, 720.0, SIDEBAR_MIN_WIDTH, 1180.0] {
            let ctx = egui::Context::default();
            crate::ui::theme::install_fonts(&ctx);
            crate::ui::theme::install_theme(&ctx);
            let mut app = results();
            app.show_inspector = false;
            let output = draw(&mut app, &ctx, width, vec![]);
            visible_label(&output, &format!("v{APP_VERSION}"));
            for label in [
                "Sfoglia…",
                "Analizza",
                "Mappa",
                "Elenco",
                "Filtra per nome…",
                "×",
                "1,0 KB  ·  1 file  ·  0 cartelle",
            ] {
                visible_label(&output, label);
            }

            let list = visible_label(&output, "Elenco");
            let output = click(&mut app, &ctx, width, list);
            assert_eq!(app.mode, View::List);
            let sort = visible_label(&output, "Nome");
            let output = click(&mut app, &ctx, width, sort);
            assert_eq!(app.sort_col, SortColumn::Name);
            assert_eq!(app.sort_order, SortOrder::Ascending);
            let file = visible_label(&output, "esempio.txt");
            let output = click(&mut app, &ctx, width, file);
            assert!(app.selected.is_some());
            assert!(app.error.is_none());

            let toggle = visible_label(&output, "Riepilogo");
            let output = click(&mut app, &ctx, width, toggle);
            assert!(app.show_inspector);
            for label in [
                "Dettagli",
                "Tipi di file",
                "Più pesanti",
                "Copia percorso",
                "Sposta nel Cestino…",
            ] {
                visible_label(&output, label);
            }
            let summary_on_right = visible_label(&output, "Dettagli").x > width * 0.5;
            assert_eq!(summary_on_right, width >= SIDEBAR_MIN_WIDTH);

            let up = visible_label(&output, "‹  Su");
            click(&mut app, &ctx, width, up);
            assert!(app.current.is_empty());
            assert!(app.selected.is_none());
        }
    }

    #[test]
    fn list_filter_and_reset_work_at_minimum_width() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let mut app = results();
        app.show_inspector = false;
        app.mode = View::List;
        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        let field = visible_label(&output, "Filtra per nome…");
        click(&mut app, &ctx, width, field);
        let output = draw(
            &mut app,
            &ctx,
            width,
            vec![egui::Event::Text("assente".into())],
        );
        assert_eq!(app.search_query, "assente");
        visible_label(&output, "Nessun elemento corrispondente al filtro.");
        let reset = visible_label(&output, "×");
        let output = click(&mut app, &ctx, width, reset);
        assert!(app.search_query.is_empty());
        visible_label(&output, "esempio.txt");
    }

    #[test]
    fn breadcrumb_starts_at_the_end_and_scrolls_back_to_earlier_folders() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let mut app = results();
        let folder =
            |name: &str, children| Node::new_dir(name.into(), 0, children, Stats::default());
        let mut node = folder("Destinazione", vec![]);
        for name in [
            "Archivi annuali",
            "Nuovi materiali",
            "Risorse condivise",
            "Produzione",
            "Radice",
        ] {
            node = folder(name, vec![node]);
        }
        app.root = Some(node);
        app.current = vec![0; 5];

        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        let current = visible_label(&output, "Destinazione");
        assert!(visible_label(&output, "Archivi annuali").x < current.x);
        assert!(find_visible_label(&output, "Radice").is_none());
        visible_label(&output, "‹  Su");

        draw(
            &mut app,
            &ctx,
            width,
            vec![
                egui::Event::PointerMoved(current),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta: Vec2::new(0.0, 1000.0),
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        let mut output = draw(&mut app, &ctx, width, vec![]);
        for _ in 0..12 {
            if find_visible_label(&output, "Radice").is_some() {
                break;
            }
            output = draw(&mut app, &ctx, width, vec![]);
        }
        assert!(find_visible_label(&output, "Destinazione").is_none());
        let root = visible_label(&output, "Radice");
        click(&mut app, &ctx, width, root);
        assert!(app.current.is_empty());
        draw(&mut app, &ctx, width, vec![]);

        app.navigate(vec![0; 5]);
        let output = draw(&mut app, &ctx, width, vec![]);
        assert_eq!(visible_label(&output, "Destinazione").x, current.x);
        let output = draw(&mut app, &ctx, 1180.0, vec![]);
        let wider_root = visible_label(&output, "Radice");
        assert!((wider_root.x - root.x).abs() <= 2.0);
        visible_label(&output, "Destinazione");
        let output = draw(
            &mut app,
            &ctx,
            1180.0,
            vec![egui::Event::PointerMoved(wider_root)],
        );
        assert_eq!(
            output.platform_output.cursor_icon,
            egui::CursorIcon::PointingHand
        );
    }

    #[test]
    fn inspector_is_open_by_default_in_both_layouts() {
        for width in [560.0, 1180.0] {
            let ctx = egui::Context::default();
            crate::ui::theme::install_fonts(&ctx);
            crate::ui::theme::install_theme(&ctx);
            let mut app = results();
            let output = draw(&mut app, &ctx, width, vec![]);
            let details = visible_label(&output, "Dettagli");
            assert_eq!(details.x > width / 2.0, width >= SIDEBAR_MIN_WIDTH);
        }
    }

    #[test]
    fn welcome_and_cancel_remain_reachable_in_small_window() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let mut app = SpaceFileMap::default();
        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        visible_label(&output, "Scegli una cartella…");
        visible_label(&output, "Home");

        app.busy = true;
        let output = draw(&mut app, &ctx, width, vec![]);
        let cancel = visible_label(&output, "Annulla");
        click(&mut app, &ctx, width, cancel);
        assert!(!app.busy);
    }

    #[test]
    fn quick_folder_click_scans_directly() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let temp = tempfile::tempdir().unwrap();
        let desktop = temp.path().join("Desktop");
        std::fs::create_dir(&desktop).unwrap();
        std::fs::write(desktop.join("esempio.txt"), b"esempio").unwrap();
        let mut app = SpaceFileMap {
            quick: vec![
                ("Home", temp.path().to_path_buf()),
                ("Scrivania", desktop.clone()),
            ],
            ..Default::default()
        };
        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        let shortcut = visible_label(&output, "Scrivania");
        click(&mut app, &ctx, width, shortcut);
        assert!(app.busy);
        app.scan_workers.pop().unwrap().join().unwrap();
        draw(&mut app, &ctx, width, vec![]);
        assert_eq!(app.root_path, desktop.canonicalize().unwrap());
        assert_eq!(app.root.as_ref().unwrap().file_count(), 1);
    }

    #[test]
    fn partial_scan_warning_remains_visible_after_status_expires() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let mut app = SpaceFileMap {
            root: Some(Node::new_dir(
                "Radice".into(),
                0,
                vec![],
                Stats {
                    skipped: 2,
                    ..Default::default()
                },
            )),
            ..Default::default()
        };
        let output = draw(&mut app, &ctx, 560.0, vec![]);
        visible_label(&output, "Analisi parziale");
        visible_label(&output, &format!("v{APP_VERSION}"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_quick_folders_do_not_require_filesystem_access() {
        let sandbox = tempfile::tempdir().unwrap();
        let home = sandbox.path().join("missing-home");
        let quick = quick_folders(&home);
        assert_eq!(
            quick,
            vec![
                ("Home", home.clone()),
                ("Scrivania", home.join("Desktop")),
                ("Documenti", home.join("Documents")),
                ("Download", home.join("Downloads")),
                ("Applicazioni", PathBuf::from("/Applications")),
            ]
        );
    }

    #[test]
    fn welcome_keeps_actions_visible_and_centered_at_both_sizes() {
        let labels = ["Home", "Scrivania", "Documenti", "Download", "Applicazioni"];
        let integration = if context_menu_installed() {
            "Rimuovi dal menu contestuale"
        } else {
            "Integra nel menu contestuale"
        };
        for size in [Vec2::new(560.0, 420.0), Vec2::new(1180.0, 760.0)] {
            let ctx = egui::Context::default();
            crate::ui::theme::install_fonts(&ctx);
            crate::ui::theme::install_theme(&ctx);
            let mut app = SpaceFileMap {
                quick: labels
                    .into_iter()
                    .map(|label| (label, PathBuf::from(label)))
                    .collect(),
                ..Default::default()
            };
            let output = draw_sized(&mut app, &ctx, size, vec![]);
            let center = size.x / 2.0;
            for label in [
                "Scegli una cartella…",
                "Oppure trascina qui una cartella",
                "CARTELLE RAPIDE",
                integration,
            ] {
                let position = visible_label(&output, label);
                assert!((position.x - center).abs() < 3.0, "{label}: {position:?}");
            }
            let shortcuts = labels.map(|label| visible_label(&output, label));
            let step = shortcuts[1].x - shortcuts[0].x;
            for pair in shortcuts.windows(2) {
                assert!((pair[1].x - pair[0].x - step).abs() < 2.0);
                assert!((pair[1].y - pair[0].y).abs() < 1.0);
            }
            assert!(((shortcuts[0].x + shortcuts[4].x) / 2.0 - center).abs() < 3.0);
        }
    }

    #[test]
    fn cancelled_scan_keeps_previous_results_path() {
        let mut app = results();
        let old_root = app.root_path.clone();
        app.path_input = "/altra-cartella".into();
        app.busy = true;
        app.cancel_scan();
        assert_eq!(app.root_path, old_root);
        assert_eq!(app.path_input, old_root.display().to_string());
        assert_eq!(app.current, vec![0]);
    }
}
