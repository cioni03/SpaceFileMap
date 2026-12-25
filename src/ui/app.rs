use crate::{
    i18n::Text,
    model::{
        is_hidden, names_at, node_at, path_at, path_exists, remove_nodes, resolve_names, truncate,
        visible_items, Action, Info, Message, Node, SortColumn, SortOrder, View,
    },
    platform::{
        canonical_path, context_menu_installed, delete_to_trash, disk_space, disks, home_dir,
        install_context_menu, is_protected_path, open_file, uninstall_context_menu, Disk,
        HOME_SHORTCUTS,
    },
    scanner::{scan, ScanContext},
    settings::Settings,
    ui::{
        components::{accent_button, card, indeterminate_bar, logo, place_row, PLACE_ROW_H},
        theme::{sb, ACCENT, ACCENT_2, BG, CARD, CONTROL_H, DIM, PANEL, RED, STROKE, TEXT},
        updates::{background, Updates},
        views::{
            draw_composition, draw_details, draw_folder_summary, draw_list, draw_map,
            draw_top_items, info_for, sort_items, FrameOutput, ViewOpts,
        },
    },
    updater::APP_VERSION,
};
use eframe::egui::{
    self, Button, Color32, Frame, Key, Label, Margin, Modifiers, RichText, ScrollArea, Stroke,
    TextEdit, Vec2,
};
use std::{
    collections::{BTreeSet, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc,
    },
    thread,
    time::{Duration, Instant},
};

const SIDEBAR_MIN_WIDTH: f32 = 1030.0;
const SIDEBAR_WIDTH: f32 = 320.0;
const SIDEBAR_MIN: f32 = 260.0;
const MAX_HISTORY: usize = 100;
const NAV_FADE_SECS: f32 = 0.18;
/// Poco più del tempo che egui concede per un doppio clic.
const DOUBLE_CLICK: Duration = Duration::from_millis(350);

/// Cornice dei popup: più margine interno e più spazio tra gli elementi.
fn modal_frame(ctx: &egui::Context) -> Frame {
    Frame::popup(&ctx.style()).inner_margin(Margin::same(24))
}

fn search_id() -> egui::Id {
    egui::Id::new("search_field")
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum InspectorTab {
    #[default]
    Details,
    Composition,
    TopItems,
}

#[derive(Clone, Copy)]
enum ExportFormat {
    Csv,
    Json,
}

/// Condizioni da cui dipendono gli elementi mostrati.
#[derive(PartialEq)]
struct VisibleKey {
    revision: u64,
    current: Vec<usize>,
    query: String,
    show_hidden: bool,
}

/// Elementi mostrati, condivisi da mappa, elenco e tastiera e ricalcolati solo quando serve.
#[derive(Default)]
struct Visible {
    key: Option<VisibleKey>,
    /// Dal più grande al più piccolo.
    items: Vec<Vec<usize>>,
    /// Posizioni in `items` secondo l'ordinamento scelto per l'elenco.
    order: Vec<usize>,
    sorted_by: Option<(SortColumn, SortOrder)>,
}

/// Posizione dell'utente espressa in nomi, valida anche se l'albero cambia.
struct Place {
    current: Vec<String>,
    selected: Option<Vec<String>>,
    back: Vec<Vec<String>>,
    forward: Vec<Vec<String>>,
}

/// Spostamento nel Cestino in corso su un thread separato.
struct Trashing {
    result: Receiver<Vec<Result<(), String>>>,
    items: Vec<Info>,
    /// Usati se nel frattempo una nuova analisi ha sostituito l'albero.
    names: Vec<Vec<String>>,
    root_path: PathBuf,
    results_id: u64,
}

pub struct SpaceFileMap {
    pub root: Option<Node>,
    /// Risultati messi da parte mentre si guarda la schermata iniziale.
    parked: Option<Node>,
    pub root_path: PathBuf,
    pub current: Vec<usize>,
    pub receiver: Option<Receiver<Message>>,
    pub cancel_token: Option<Arc<AtomicBool>>,
    pub busy: bool,
    pub error: Option<Text>,
    pub path_input: String,
    pub mode: View,
    pub status: Text,
    pub selected: Option<Info>,
    pub progress_count: usize,
    pub progress_path: String,
    pub progress_bytes: u64,
    pub skipped_paths: Vec<String>,
    skipped_open: bool,
    back: Vec<Vec<usize>>,
    forward: Vec<Vec<usize>>,
    show_hidden: bool,
    multi: BTreeSet<Vec<usize>>,
    visible: Visible,
    /// Cambia a ogni modifica dell'albero.
    revision: u64,
    scroll_to_selected: bool,
    focused: Option<egui::Id>,
    nav_at: Option<Instant>,
    disk: Option<(u64, u64)>,
    disk_request: Option<PathBuf>,
    disk_result: Option<Receiver<Option<(u64, u64)>>>,
    /// Dischi della schermata iniziale.
    disks: Vec<Disk>,
    disks_request: bool,
    disks_result: Option<Receiver<Vec<Disk>>>,
    export_request: Option<ExportFormat>,
    exporting: Option<(String, Receiver<std::io::Result<()>>)>,
    trashing: Option<Trashing>,
    pub scan_start: Instant,
    pub scan_secs: Option<f64>,
    pub status_at: Option<Instant>,
    pub pending_delete: Vec<Info>,
    pending_protected: bool,
    pub quick: Vec<(&'static str, PathBuf)>,
    pub sort_col: SortColumn,
    pub sort_order: SortOrder,
    pub search_query: String,
    show_inspector: bool,
    inspector_tab: InspectorTab,
    /// Selezione appena fatta nel riepilogo: i dettagli attendono un eventuale doppio clic.
    summary_pick: Option<Instant>,
    results_id: u64,
    scan_workers: Vec<thread::JoinHandle<()>>,
    settings: Settings,
    settings_open: bool,
    menu_installed: Option<bool>,
    settings_message: Option<(Text, bool)>,
    pub updates: Updates,
}

impl SpaceFileMap {
    pub fn new(settings: Settings) -> Self {
        let home = home_dir().unwrap_or_else(|| ".".into());
        let quick = quick_folders(&home);
        Self {
            root: None,
            parked: None,
            root_path: home.clone(),
            current: vec![],
            receiver: None,
            cancel_token: None,
            busy: false,
            error: None,
            path_input: home.display().to_string(),
            mode: View::Map,
            status: "welcome.startHint".into(),
            selected: None,
            progress_count: 0,
            progress_path: String::new(),
            progress_bytes: 0,
            skipped_paths: Vec::new(),
            skipped_open: false,
            back: Vec::new(),
            forward: Vec::new(),
            show_hidden: true,
            multi: BTreeSet::new(),
            visible: Visible::default(),
            revision: 0,
            scroll_to_selected: false,
            focused: None,
            nav_at: None,
            disk: None,
            disk_request: Some(home.clone()),
            disk_result: None,
            disks: Vec::new(),
            disks_request: true,
            disks_result: None,
            export_request: None,
            exporting: None,
            trashing: None,
            scan_start: Instant::now(),
            scan_secs: None,
            status_at: None,
            pending_delete: Vec::new(),
            pending_protected: false,
            quick,
            sort_col: SortColumn::Size,
            sort_order: SortOrder::Descending,
            search_query: String::new(),
            show_inspector: true,
            inspector_tab: InspectorTab::default(),
            summary_pick: None,
            results_id: 0,
            scan_workers: Vec::new(),
            settings,
            settings_open: false,
            menu_installed: None,
            settings_message: None,
            updates: Updates::default(),
        }
    }
}

fn quick_folders(home: &Path) -> Vec<(&'static str, PathBuf)> {
    let mut quick = vec![("folders.home", home.to_path_buf())];
    for (label, name) in HOME_SHORTCUTS {
        let path = home.join(name);
        // On macOS even checking metadata can trigger a privacy prompt. Don't
        // touch these folders until the user explicitly asks to scan one.
        if cfg!(target_os = "macos") || path.is_dir() {
            quick.push((label, path));
        }
    }
    #[cfg(target_os = "macos")]
    quick.push(("folders.applications", PathBuf::from("/Applications")));
    quick
}

fn scan_error(error: &std::io::Error) -> Text {
    if cfg!(target_os = "macos") && error.kind() == std::io::ErrorKind::PermissionDenied {
        return "scan.permissionDeniedMac".into();
    }
    Text::value("scan.readError", "error", error)
}

impl SpaceFileMap {
    pub fn cancel_scan(&mut self) {
        if let Some(token) = self.cancel_token.take() {
            token.store(true, Ordering::Relaxed);
        }
        self.busy = false;
        self.receiver = None;
        self.status = "scan.cancelled".into();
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
        if let (Ok(rest), Some(home)) = (path.strip_prefix("~"), home_dir()) {
            path = if rest.as_os_str().is_empty() {
                home
            } else {
                home.join(rest)
            };
        }
        let personal_folders = self.settings.personal_folders;
        let cancel_token = Arc::new(AtomicBool::new(false));
        self.cancel_token = Some(cancel_token.clone());
        self.busy = true;
        self.error = None;
        self.scan_start = Instant::now();
        self.progress_count = 0;
        self.progress_bytes = 0;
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
            let target_path = match canonical_path(&path) {
                Ok(path) => path,
                Err(error) => {
                    let _ = tx.send(Message::Failed(scan_error(&error)));
                    return;
                }
            };
            let mut ctx = ScanContext::new(cancel_token.clone());
            ctx.personal_folders = personal_folders;
            if let Ok(mut current) = ctx.current_path.write() {
                *current = target_path.display().to_string();
            }
            let count = ctx.count.clone();
            let bytes = ctx.bytes.clone();
            let current_path = ctx.current_path.clone();

            // Thread reporter leggero per aggiornare periodicamente la UI
            let tx_progress = tx.clone();
            let count_reporter = count.clone();
            let bytes_reporter = bytes.clone();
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
                    let sz = bytes_reporter.load(Ordering::Relaxed);
                    if tx_progress.send(Message::Progress(cnt, sz, p)).is_err() {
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
                        skipped_paths: ctx
                            .skipped
                            .lock()
                            .map(|list| list.clone())
                            .unwrap_or_default(),
                    }
                }
                Ok(_) => Message::Failed("scan.folderRequired".into()),
                Err(e) if e.kind() == std::io::ErrorKind::Interrupted => Message::Cancelled,
                Err(e) => Message::Failed(scan_error(&e)),
            };
            let _ = tx.send(message);
        }));
    }

    fn can_go_home(&self) -> bool {
        self.root.is_some() && !self.busy && self.trashing.is_none() && self.exporting.is_none()
    }

    /// Mostra la schermata iniziale conservando i risultati.
    fn go_home(&mut self) {
        if self.can_go_home() {
            self.parked = self.root.take();
            self.disks_request = true;
            self.error = None;
            self.status = "welcome.startHint".into();
        }
    }

    fn resume_results(&mut self) {
        if let Some(root) = self.parked.take() {
            self.root = Some(root);
            self.restore_path_input();
            self.status_at = None;
        }
    }

    fn set_current(&mut self, path: Vec<usize>) {
        self.current = path;
        self.selected = None;
        self.search_query.clear();
        self.multi.clear();
        self.nav_at = Some(Instant::now());
    }

    fn navigate(&mut self, path: Vec<usize>) {
        if self.current != path {
            self.back.push(self.current.clone());
            if self.back.len() > MAX_HISTORY {
                self.back.remove(0);
            }
            self.forward.clear();
            self.set_current(path);
        }
    }

    /// Cartelle ancora esistenti: dopo un'eliminazione gli indici salvati possono non essere validi.
    fn valid_folder(&self, path: &[usize]) -> bool {
        self.root
            .as_ref()
            .is_some_and(|root| path_exists(root, path) && node_at(root, path).is_dir())
    }

    fn go_back(&mut self) {
        while let Some(path) = self.back.pop() {
            if self.valid_folder(&path) {
                self.forward.push(self.current.clone());
                self.set_current(path);
                return;
            }
        }
    }

    fn go_forward(&mut self) {
        while let Some(path) = self.forward.pop() {
            if self.valid_folder(&path) {
                self.back.push(self.current.clone());
                self.set_current(path);
                return;
            }
        }
    }

    fn place(&self) -> Option<Place> {
        let root = self.root.as_ref()?;
        let names = |paths: &[Vec<usize>]| paths.iter().map(|idx| names_at(root, idx)).collect();
        Some(Place {
            current: names_at(root, &self.current),
            selected: self.selected.as_ref().map(|info| names_at(root, &info.idx)),
            back: names(&self.back),
            forward: names(&self.forward),
        })
    }

    /// Ritrova la posizione dopo una modifica dell'albero. Se la cartella aperta non
    /// esiste più, resta sulla più vicina tra quelle che la contenevano.
    fn restore_place(&mut self, place: Option<Place>) {
        self.revision += 1;
        self.multi.clear();
        self.selected = None;
        self.current.clear();
        self.back.clear();
        self.forward.clear();
        let (Some(place), Some(root)) = (place, self.root.as_ref()) else {
            return;
        };
        let folder = |names: &[String]| {
            let mut idx = resolve_names(root, names);
            while !node_at(root, &idx).is_dir() {
                idx.pop();
            }
            idx
        };
        let history = |paths: &[Vec<String>]| -> Vec<Vec<usize>> {
            paths
                .iter()
                .map(|names| (folder(names), names.len()))
                .filter(|(idx, len)| idx.len() == *len)
                .map(|(idx, _)| idx)
                .collect()
        };
        self.current = folder(&place.current);
        self.back = history(&place.back);
        self.forward = history(&place.forward);
        if let Some(names) = place.selected {
            let idx = resolve_names(root, &names);
            if idx.len() == names.len() && idx.len() > self.current.len() {
                self.selected = self.info_at(&idx);
            }
        }
    }

    /// Modifica l'albero mantenendo cartella aperta, selezione e cronologia.
    fn update_tree(&mut self, change: impl FnOnce(&mut Node)) {
        let place = self.place();
        if let Some(root) = self.root.as_mut() {
            change(root);
        }
        self.restore_place(place);
    }

    fn set_disk_usage(&mut self, enabled: bool) {
        self.settings.disk_usage = enabled;
        self.save_settings();
        self.update_tree(Node::swap_measure);
    }

    fn save_settings(&mut self) {
        self.settings_message = self
            .settings
            .save()
            .err()
            .map(|error| (Text::value("settings.saveError", "error", error), true));
    }

    fn query(&self) -> String {
        self.search_query.trim().to_lowercase()
    }

    /// Aggiorna gli elementi mostrati. Quando cambiano, quelli usciti dalla vista
    /// vengono deselezionati: nessuna azione deve toccare elementi non visibili.
    fn refresh_visible(&mut self) {
        let Some(root) = self.root.as_ref() else {
            self.visible = Visible::default();
            return;
        };
        let key = VisibleKey {
            revision: self.revision,
            current: self.current.clone(),
            query: self.query(),
            show_hidden: self.show_hidden,
        };
        if self.visible.key.as_ref() != Some(&key) {
            let items = visible_items(root, &self.current, &key.query, self.show_hidden);
            let shown: HashSet<&[usize]> = items.iter().map(Vec::as_slice).collect();
            let depth = self.current.len();
            let is_shown = |idx: &[usize]| {
                path_exists(root, idx)
                    && (depth + 1..=idx.len()).any(|len| shown.contains(&idx[..len]))
                    && (self.show_hidden
                        || (depth + 1..=idx.len())
                            .all(|len| !is_hidden(&node_at(root, &idx[..len]).name)))
            };
            self.multi.retain(|idx| is_shown(idx));
            if self
                .selected
                .as_ref()
                .is_some_and(|info| !is_shown(&info.idx))
            {
                self.selected = None;
            }
            self.visible = Visible {
                key: Some(key),
                items,
                ..Visible::default()
            };
        }
        let sorting = (self.sort_col, self.sort_order);
        if self.visible.sorted_by != Some(sorting) {
            self.visible.order =
                sort_items(root, &self.visible.items, self.sort_col, self.sort_order);
            self.visible.sorted_by = Some(sorting);
        }
    }

    /// Elementi mostrati nell'ordine della vista attiva. La mappa non disegna quelli vuoti.
    fn navigable(&self) -> Vec<&Vec<usize>> {
        let Some(root) = self.root.as_ref() else {
            return Vec::new();
        };
        let items = &self.visible.items;
        match self.mode {
            View::List => self.visible.order.iter().map(|&i| &items[i]).collect(),
            View::Map => items
                .iter()
                .filter(|idx| node_at(root, idx).size > 0)
                .collect(),
        }
    }

    fn info_at(&self, idx: &[usize]) -> Option<Info> {
        let root = self.root.as_ref()?;
        if !path_exists(root, idx) {
            return None;
        }
        // Durante una ricerca la quota si riferisce alla cartella aperta, come nelle viste.
        let parent_len = if self.query().is_empty() {
            idx.len().saturating_sub(1)
        } else {
            self.current.len().min(idx.len())
        };
        let parent = node_at(root, &idx[..parent_len]);
        let pct = if parent.size > 0 {
            node_at(root, idx).size as f32 * 100.0 / parent.size as f32
        } else {
            0.0
        };
        Some(info_for(&self.root_path, root, pct, idx))
    }

    /// Sposta la selezione all'elemento precedente/successivo (frecce).
    fn move_selection(&mut self, step: isize) {
        self.refresh_visible();
        let items = self.navigable();
        if items.is_empty() {
            return;
        }
        let current = self
            .selected
            .as_ref()
            .and_then(|info| items.iter().position(|idx| **idx == info.idx));
        let next = match current {
            Some(pos) => (pos as isize + step).clamp(0, items.len() as isize - 1) as usize,
            None => 0,
        };
        let idx = items[next].clone();
        if let Some(info) = self.info_at(&idx) {
            self.selected = Some(info);
            self.scroll_to_selected = true;
            self.inspector_tab = InspectorTab::Details;
        }
    }

    fn select_all(&mut self) {
        self.refresh_visible();
        self.multi = self.navigable().into_iter().cloned().collect();
    }

    /// Selezione multipla senza gli elementi già compresi in una cartella selezionata.
    fn multi_roots(&self) -> Vec<&Vec<usize>> {
        let mut roots: Vec<&Vec<usize>> = Vec::new();
        // In ordine, il contenuto di una cartella segue subito la cartella.
        for idx in &self.multi {
            if !roots.last().is_some_and(|last| idx.starts_with(last)) {
                roots.push(idx);
            }
        }
        roots
    }

    /// Elementi da eliminare: la selezione multipla oppure l'elemento selezionato.
    fn trash_targets(&mut self) -> Vec<Info> {
        self.refresh_visible();
        if self.multi.is_empty() {
            self.selected.iter().cloned().collect()
        } else {
            self.multi_roots()
                .into_iter()
                .filter_map(|idx| self.info_at(idx))
                .collect()
        }
    }

    fn request_delete(&mut self, targets: Vec<Info>) {
        if self.trashing.is_some() {
            return;
        }
        self.pending_protected = targets
            .iter()
            .any(|target| is_protected_path(Path::new(&target.path)));
        self.pending_delete = targets;
    }

    fn start_trash(&mut self, ctx: &egui::Context) {
        let items = std::mem::take(&mut self.pending_delete);
        let Some(root) = self.root.as_ref() else {
            return;
        };
        let names = items.iter().map(|item| names_at(root, &item.idx)).collect();
        let paths: Vec<PathBuf> = items
            .iter()
            .map(|item| path_at(&self.root_path, root, &item.idx))
            .collect();
        self.trashing = Some(Trashing {
            result: background(ctx, move || {
                paths.iter().map(|path| delete_to_trash(path)).collect()
            }),
            items,
            names,
            root_path: self.root_path.clone(),
            results_id: self.results_id,
        });
    }

    fn poll_trash(&mut self) {
        let Some(trashing) = &self.trashing else {
            return;
        };
        let results = match trashing.result.try_recv() {
            Ok(results) => results,
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => Vec::new(),
        };
        let trashing = self.trashing.take().unwrap();
        self.finish_trash(trashing, results);
    }

    fn finish_trash(&mut self, trashing: Trashing, results: Vec<Result<(), String>>) {
        let total = trashing.items.len();
        let same_tree = trashing.results_id == self.results_id;
        let mut removed = Vec::new();
        let mut last_name = String::new();
        let mut done = 0usize;
        let mut reason = None;
        for ((item, names), result) in trashing.items.iter().zip(&trashing.names).zip(results) {
            match result {
                Ok(()) => {
                    done += 1;
                    last_name.clone_from(&item.name);
                    if same_tree {
                        removed.push(item.idx.clone());
                    } else if trashing.root_path == self.root_path {
                        // La nuova analisi può aver letto l'elemento prima che sparisse.
                        if let Some(root) = self.root.as_ref() {
                            let idx = resolve_names(root, names);
                            if idx.len() == names.len() {
                                removed.push(idx);
                            }
                        }
                    }
                }
                Err(error) => {
                    reason.get_or_insert(error);
                }
            }
        }
        if !removed.is_empty() {
            self.update_tree(|root| remove_nodes(root, removed));
        }
        if done == total && done == 1 {
            self.status = Text::value("trash.moved", "name", truncate(&last_name, 30));
        } else if done == total {
            self.status = Text::count("trash.movedMany", done as u64);
        } else {
            self.error =
                Some(Text::count("trash.partialError", (total - done) as u64).with_detail(reason));
            self.status = "trash.failed".into();
        }
        self.status_at = Some(Instant::now());
    }

    fn poll_background(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.disk_request.take() {
            self.disk_result = Some(background(ctx, move || disk_space(&path)));
        }
        if let Some(result) = &self.disk_result {
            match result.try_recv() {
                Ok(disk) => {
                    self.disk = disk;
                    self.disk_result = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.disk_result = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        // Tornando all'app si aggiornano i dischi collegati nel frattempo.
        let returned = ctx.input(|i| i.events.contains(&egui::Event::WindowFocused(true)));
        self.disks_request |= returned && self.disks_result.is_none();
        if self.root.is_none() && std::mem::take(&mut self.disks_request) {
            self.disks_result = Some(background(ctx, disks));
        }
        if let Some(result) = &self.disks_result {
            match result.try_recv() {
                Ok(disks) => {
                    self.disks = disks;
                    self.disks_result = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => self.disks_result = None,
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        self.poll_trash();
        if let Some((name, result)) = &self.exporting {
            let result = match result.try_recv() {
                Ok(result) => result,
                Err(mpsc::TryRecvError::Empty) => return,
                Err(error) => Err(std::io::Error::other(error)),
            };
            match result {
                Ok(()) => self.status = Text::value("export.done", "name", name),
                Err(error) => {
                    self.error = Some(Text::value("export.error", "error", error));
                    self.status = "common.error".into();
                }
            }
            self.exporting = None;
            self.status_at = Some(Instant::now());
        }
    }

    fn toggle_multi(&mut self, idx: Vec<usize>) {
        if !self.multi.remove(&idx) {
            self.multi.insert(idx);
        }
    }

    fn export(&mut self, ctx: &egui::Context, format: ExportFormat) {
        let lang = self.settings.language;
        let Some(root) = self.root.as_ref() else {
            return;
        };
        let node = node_at(root, &self.current);
        let base = path_at(&self.root_path, root, &self.current);
        let stem: String = node
            .name
            .chars()
            .map(|c| {
                if c.is_alphanumeric() || c == '-' || c == '_' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let (name, extension) = match format {
            ExportFormat::Csv => ("CSV", "csv"),
            ExportFormat::Json => ("JSON", "json"),
        };
        let Some(path) = rfd::FileDialog::new()
            .set_title(lang.t("export.title"))
            .set_file_name(format!("{stem}.{extension}"))
            .add_filter(name, &[extension])
            .save_file()
        else {
            return;
        };
        // Copia l'albero: si può continuare a usare l'app durante la scrittura.
        let node = node.clone();
        let name = crate::model::file_name(&path);
        let result = background(ctx, move || {
            let mut out = std::io::BufWriter::new(std::fs::File::create(&path)?);
            match format {
                ExportFormat::Csv => crate::export::write_csv(&mut out, &base, &node)?,
                ExportFormat::Json => crate::export::write_json(&mut out, &node)?,
            }
            std::io::Write::flush(&mut out)
        });
        self.exporting = Some((name, result));
    }

    fn draw_header(&mut self, ctx: &egui::Context) -> (bool, bool) {
        let lang = self.settings.language;
        let mut pick = false;
        let mut scan = false;
        let mut home = false;
        let can_go_home = self.can_go_home();
        let compact = ctx.screen_rect().width() < 820.0;
        egui::TopBottomPanel::top(if compact { "header_compact" } else { "header" })
            .default_height(if compact { 86.0 } else { 54.0 })
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 10)),
            )
            .show(ctx, |ui| {
                let brand = |ui: &mut egui::Ui| {
                    let brand = ui.scope(|ui| {
                        logo(ui, 26.0);
                        let name = RichText::new("SpaceFileMap").font(sb(15.0));
                        ui.add(Label::new(name).selectable(false));
                    });
                    if !can_go_home {
                        return false;
                    }
                    let hint = lang.t("header.home");
                    let id = ui.id().with("home");
                    let resp = ui.interact(brand.response.rect, id, egui::Sense::click());
                    resp.widget_info(|| {
                        egui::WidgetInfo::labeled(egui::WidgetType::Button, true, hint)
                    });
                    if resp.has_focus() {
                        ui.painter().rect_stroke(
                            resp.rect.expand(3.0),
                            6.0,
                            Stroke::new(1.0_f32, ACCENT),
                            egui::StrokeKind::Outside,
                        );
                    }
                    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(hint)
                        .clicked()
                };
                let settings = |ui: &mut egui::Ui| ui.button(lang.t("settings.title")).clicked();
                if compact {
                    ui.horizontal(|ui| {
                        home |= brand(ui);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            self.settings_open |= settings(ui);
                        });
                    });
                    ui.add_space(4.0);
                }
                ui.horizontal(|ui| {
                    if !compact {
                        home |= brand(ui);
                        ui.add_space(12.0);
                    }
                    if !compact {
                        self.settings_open |= settings(ui);
                        ui.add_space(8.0);
                    }
                    let browse = lang.t("header.browse");
                    let refresh =
                        self.root.is_some() && self.path_input == self.root_path.to_string_lossy();
                    let action = lang.t(if self.busy {
                        "common.cancel"
                    } else if refresh {
                        "header.refresh"
                    } else {
                        "header.scan"
                    });
                    let button_width = |label: &str, min: f32| {
                        (ui.fonts(|fonts| {
                            fonts
                                .layout_no_wrap(
                                    label.into(),
                                    egui::TextStyle::Button.resolve(ui.style()),
                                    TEXT,
                                )
                                .size()
                                .x
                        }) + 2.0 * ui.spacing().button_padding.x)
                            .ceil()
                            .max(min)
                    };
                    let browse_width = button_width(browse, 86.0);
                    let action_width = button_width(action, 100.0);
                    let field_width = ui.available_width()
                        - browse_width
                        - action_width
                        - ui.spacing().item_spacing.x * 2.0
                        - 16.0;
                    let edit = ui.add_enabled(
                        !self.busy,
                        TextEdit::singleline(&mut self.path_input)
                            .hint_text(lang.t("header.path"))
                            .desired_width(field_width.max(40.0))
                            .margin(Margin::symmetric(8, 7))
                            .min_size(Vec2::new(0.0, CONTROL_H))
                            .vertical_align(egui::Align::Center),
                    );
                    scan |= edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    pick = ui
                        .add_enabled(
                            !self.busy,
                            Button::new(browse).min_size(Vec2::new(browse_width, CONTROL_H)),
                        )
                        .clicked();

                    if self.busy {
                        if ui
                            .add(Button::new(action).min_size(Vec2::new(action_width, CONTROL_H)))
                            .clicked()
                        {
                            self.cancel_scan();
                        }
                    } else {
                        scan |= ui
                            .add_enabled(
                                !self.path_input.trim().is_empty(),
                                Button::new(RichText::new(action).color(BG))
                                    .fill(ACCENT)
                                    .min_size(Vec2::new(action_width, CONTROL_H)),
                            )
                            .clicked();
                    }
                });
            });
        if home {
            self.go_home();
        }
        (pick, scan)
    }

    fn draw_navigation(&mut self, ctx: &egui::Context, wide: bool) {
        let lang = self.settings.language;
        let Some(root) = self.root.as_ref() else {
            return;
        };
        let node = node_at(root, &self.current);
        let mut jump = None;
        let mut history = None;
        let can_go = [&self.back, &self.forward]
            .map(|paths| paths.iter().any(|path| self.valid_folder(path)));
        let mut disk_usage = self.settings.disk_usage;
        egui::TopBottomPanel::top("results_toolbar")
            .default_height(90.0)
            .frame(
                Frame::default()
                    .fill(PANEL)
                    .inner_margin(Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (forward, icon, hint) in [
                        (false, "‹", "dashboard.backHint"),
                        (true, "›", "dashboard.forwardHint"),
                    ] {
                        // Senza margini interni, per lasciare più spazio al percorso.
                        let resp = ui
                            .scope(|ui| {
                                ui.spacing_mut().button_padding.x = 0.0;
                                ui.add_enabled(
                                    can_go[usize::from(forward)],
                                    Button::new(icon).min_size(Vec2::splat(CONTROL_H)),
                                )
                            })
                            .inner
                            .on_hover_text(lang.t(hint));
                        resp.widget_info(|| {
                            egui::WidgetInfo::labeled(
                                egui::WidgetType::Button,
                                can_go[usize::from(forward)],
                                lang.t(hint),
                            )
                        });
                        if resp.clicked() {
                            history = Some(forward);
                        }
                    }
                    if ui
                        .add_enabled(
                            !self.current.is_empty(),
                            Button::new(lang.t("dashboard.up"))
                                .min_size(Vec2::new(64.0, CONTROL_H)),
                        )
                        .on_hover_text(lang.t("dashboard.upHint"))
                        .clicked()
                    {
                        jump = Some(self.current.len() - 1);
                    }
                    let size = lang.size(node.size);
                    let files = lang.plural("dashboard.files", node.file_count());
                    let folders =
                        lang.plural("dashboard.folders", node.dir_count().saturating_sub(1));
                    let stats = format!("{size}  ·  {files}  ·  {folders}");
                    let mut stats_help = format!(
                        "{}  ·  {files}  ·  {folders}",
                        lang.format("dashboard.totalSize", &[("size", &size)])
                    );
                    if let Some(secs) = self.scan_secs {
                        stats_help.push('\n');
                        stats_help.push_str(
                            &lang.format("dashboard.scanTime", &[("seconds", &lang.decimal(secs))]),
                        );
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
                    for (view, label) in
                        [(View::Map, "dashboard.map"), (View::List, "dashboard.list")]
                    {
                        if ui
                            .add(
                                Button::selectable(
                                    !compact_inspector && self.mode == view,
                                    lang.t(label),
                                )
                                .min_size(Vec2::new(76.0, CONTROL_H)),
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
                            Button::selectable(self.show_inspector, lang.t("dashboard.summary"))
                                .min_size(Vec2::new(100.0, CONTROL_H)),
                        )
                        .on_hover_text(lang.t("dashboard.summaryHint"))
                        .clicked()
                    {
                        self.show_inspector = !self.show_inspector;
                    }
                    ui.add_space(8.0);
                    ui.add_enabled_ui(wide || !self.show_inspector, |ui| {
                        let width = (ui.available_width()
                            - 2.0 * CONTROL_H
                            - 2.0 * ui.spacing().item_spacing.x
                            - 16.0)
                            .clamp(40.0, 300.0);
                        ui.add(
                            TextEdit::singleline(&mut self.search_query)
                                .id(search_id())
                                .hint_text(lang.t("dashboard.filter"))
                                .desired_width(width)
                                .margin(Margin::symmetric(8, 7))
                                .min_size(Vec2::new(0.0, CONTROL_H))
                                .vertical_align(egui::Align::Center),
                        )
                        .on_hover_text(lang.t("dashboard.filterHint"));
                        if ui
                            .add_enabled(
                                !self.search_query.is_empty(),
                                Button::new("×").min_size(Vec2::new(CONTROL_H, CONTROL_H)),
                            )
                            .on_hover_text(lang.t("dashboard.clearFilter"))
                            .clicked()
                        {
                            self.search_query.clear();
                        }
                    });
                    let more = ui.add(Button::new("").min_size(Vec2::splat(CONTROL_H)));
                    let center = more.rect.center();
                    for dx in [-5.0_f32, 0.0, 5.0] {
                        ui.painter()
                            .circle_filled(center + Vec2::new(dx, 0.0), 1.7, TEXT);
                    }
                    egui::Popup::menu(&more).show(|ui| {
                        ui.checkbox(&mut self.show_hidden, lang.t("dashboard.hidden"))
                            .on_hover_text(lang.t("dashboard.hiddenHint"));
                        if cfg!(unix) {
                            ui.add_enabled(
                                self.trashing.is_none(),
                                egui::Checkbox::new(&mut disk_usage, lang.t("dashboard.diskUsage")),
                            )
                            .on_hover_text(lang.t("dashboard.diskUsageHint"));
                        }
                        ui.separator();
                        for (label, format) in [
                            ("dashboard.exportCsv", ExportFormat::Csv),
                            ("dashboard.exportJson", ExportFormat::Json),
                        ] {
                            if ui
                                .add_enabled(self.exporting.is_none(), Button::new(lang.t(label)))
                                .on_hover_text(lang.t("dashboard.exportHint"))
                                .clicked()
                            {
                                self.export_request = Some(format);
                                ui.close();
                            }
                        }
                    });
                });
            });
        if disk_usage != self.settings.disk_usage {
            self.set_disk_usage(disk_usage);
            if let Some((message, _)) = self.settings_message.take() {
                self.error = Some(message);
            }
        }
        if let Some(k) = jump {
            self.navigate(self.current[..k].to_vec());
        }
        match history {
            Some(true) => self.go_forward(),
            Some(false) => self.go_back(),
            None => {}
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

    fn draw_multi_bar(&mut self, ctx: &egui::Context) {
        let Some(root) = self.root.as_ref().filter(|_| !self.multi.is_empty()) else {
            return;
        };
        let lang = self.settings.language;
        let size: u64 = self
            .multi_roots()
            .into_iter()
            .map(|idx| node_at(root, idx).size)
            .sum();
        let text = format!(
            "{}  ·  {}",
            lang.plural("multi.selected", self.multi.len() as u64),
            lang.size(size)
        );
        let mut trash = false;
        let mut clear = false;
        egui::TopBottomPanel::top("multi_bar")
            .frame(
                Frame::default()
                    .fill(CARD)
                    .inner_margin(Margin::symmetric(14, 6)),
            )
            .show(ctx, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(text).font(sb(12.5)).color(TEXT));
                    trash = ui
                        .add_enabled(
                            self.trashing.is_none(),
                            Button::new(
                                RichText::new(lang.t("trash.moveEllipsis"))
                                    .color(Color32::from_rgb(36, 13, 15)),
                            )
                            .fill(RED)
                            .min_size(Vec2::new(0.0, CONTROL_H)),
                        )
                        .clicked();
                    clear = ui
                        .add(Button::new(lang.t("multi.clear")).min_size(Vec2::new(0.0, CONTROL_H)))
                        .clicked();
                });
            });
        if trash {
            let targets = self.trash_targets();
            self.request_delete(targets);
        }
        if clear {
            self.multi.clear();
        }
    }

    fn draw_footer(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let fresh = self
            .status_at
            .and_then(|at| Duration::from_secs(5).checked_sub(at.elapsed()));
        if let Some(remaining) = fresh {
            ctx.request_repaint_after(remaining);
        }
        let (text, help) = if self.busy {
            (
                format!(
                    "{}  ·  {}",
                    lang.plural("scan.progress", self.progress_count as u64),
                    lang.size(self.progress_bytes)
                ),
                self.progress_path.clone(),
            )
        } else if self.trashing.is_some() || self.exporting.is_some() {
            let text = lang.t(if self.trashing.is_some() {
                "trash.moving"
            } else {
                "export.saving"
            });
            (text.to_owned(), text.to_owned())
        } else if fresh.is_some() || self.root.is_none() {
            let text = self.status.render(lang);
            (text.clone(), text)
        } else {
            (
                lang.t("dashboard.clickHint").into(),
                format!(
                    "{}\n{}",
                    lang.t("dashboard.contextHint"),
                    lang.t("dashboard.shortcutsHint")
                ),
            )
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
                    if self.busy || self.trashing.is_some() || self.exporting.is_some() {
                        ui.add(egui::Spinner::new().size(14.0));
                    }
                    if let Some(skipped) = self
                        .root
                        .as_ref()
                        .map(|root| root.stats().skipped)
                        .filter(|&count| count > 0)
                    {
                        let mut help = lang.plural("scan.skipped", skipped);
                        if cfg!(target_os = "macos") {
                            help.push('\n');
                            help.push_str(lang.t("scan.skippedMac"));
                        }
                        help.push('\n');
                        help.push_str(lang.t("scan.skippedListHint"));
                        if ui
                            .add(
                                Label::new(
                                    RichText::new(lang.t("scan.partial"))
                                        .size(11.5)
                                        .color(Color32::from_rgb(244, 190, 110)),
                                )
                                .sense(egui::Sense::click()),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .on_hover_text(help)
                            .clicked()
                        {
                            self.skipped_open = true;
                        }
                    }
                    let version = format!("v{APP_VERSION}");
                    let disk =
                        self.disk
                            .filter(|_| ui.available_width() > 460.0)
                            .map(|(total, free)| {
                                lang.format(
                                    "disk.free",
                                    &[("free", &lang.size(free)), ("total", &lang.size(total))],
                                )
                            });
                    let disk_width = disk.as_ref().map_or(0.0, |text| {
                        ui.painter()
                            .layout_no_wrap(text.clone(), egui::FontId::proportional(11.0), DIM)
                            .size()
                            .x
                            + ui.spacing().item_spacing.x
                    });
                    let version_width = ui
                        .painter()
                        .layout_no_wrap(version.clone(), egui::FontId::proportional(11.0), DIM)
                        .size()
                        .x;
                    ui.add_sized(
                        [
                            ui.available_width()
                                - version_width
                                - disk_width
                                - ui.spacing().item_spacing.x,
                            16.0,
                        ],
                        Label::new(RichText::new(text).size(11.5).color(DIM))
                            .truncate()
                            .halign(egui::Align::Min),
                    )
                    .on_hover_text(help);
                    if let Some(disk) = disk {
                        ui.label(RichText::new(disk).size(11.0).color(DIM));
                    }
                    ui.label(RichText::new(version).size(11.0).color(DIM));
                });
            });
    }

    fn draw_inspector(&mut self, ui: &mut egui::Ui, out: &mut FrameOutput) {
        let lang = self.settings.language;
        if let Some(at) = self.summary_pick {
            let elapsed = at.elapsed();
            if elapsed < DOUBLE_CLICK {
                ui.ctx().request_repaint_after(DOUBLE_CLICK - elapsed);
            } else if !egui::Popup::is_any_open(ui.ctx()) {
                self.summary_pick = None;
                if self.selected.is_some() {
                    self.inspector_tab = InspectorTab::Details;
                }
            }
        }
        let root = self.root.as_ref().unwrap();
        ui.horizontal_wrapped(|ui| {
            for (tab, label) in [
                (InspectorTab::Details, "inspector.details"),
                (InspectorTab::Composition, "inspector.types"),
                (InspectorTab::TopItems, "inspector.top"),
            ] {
                if ui
                    .add(
                        Button::selectable(self.inspector_tab == tab, lang.t(label))
                            .min_size(Vec2::new(0.0, CONTROL_H)),
                    )
                    .clicked()
                {
                    self.inspector_tab = tab;
                    self.summary_pick = None;
                }
            }
        });
        ui.add_space(8.0);
        let node = node_at(root, &self.current);
        let selected = self.selected.as_ref();
        let types = |ui: &mut egui::Ui| {
            card(ui, lang.t("inspector.typesHeading"), |ui| {
                draw_composition(ui, node)
            });
        };
        let top = |ui: &mut egui::Ui, limit: usize, out: &mut FrameOutput| {
            card(ui, lang.t("inspector.topHeading"), |ui| {
                draw_top_items(
                    ui,
                    &self.root_path,
                    root,
                    &self.current,
                    selected.map(|info| info.idx.as_slice()),
                    self.show_hidden,
                    limit,
                    out,
                );
            });
        };
        ScrollArea::vertical()
            .id_salt(("inspector", self.inspector_tab as u8))
            .auto_shrink([false, false])
            .show(ui, |ui| match self.inspector_tab {
                InspectorTab::Details => {
                    if let Some(info) = selected.filter(|_| self.summary_pick.is_none()) {
                        card(ui, lang.t("inspector.itemHeading"), |ui| {
                            draw_details(ui, info, out);
                        });
                    } else {
                        card(ui, lang.t("inspector.folderHeading"), |ui| {
                            draw_folder_summary(ui, node);
                        });
                        ui.add_space(8.0);
                        types(ui);
                        ui.add_space(8.0);
                        top(ui, 5, out);
                    }
                }
                InspectorTab::Composition => types(ui),
                InspectorTab::TopItems => top(ui, 7, out),
            });
    }

    fn draw_welcome(&mut self, ui: &mut egui::Ui) -> bool {
        let lang = self.settings.language;
        let mut pick = false;
        let mut quick_scan = None;
        let mut resume = false;
        let height = ui.available_height();
        let compact = height < 365.0;
        let padding = if compact { 14 } else { 26 };
        let rows = self.disks.len().max(self.settings.recent.len());
        // Titolo, margini e distanza dalle cartelle rapide.
        let places_height = if rows > 0 {
            rows as f32 * PLACE_ROW_H + 60.0
        } else {
            0.0
        };
        let card_height = if self.busy {
            146.0
        } else {
            places_height + if compact { 222.0 } else { 314.0 }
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
                                ui.label(RichText::new(lang.t("scan.scanning")).font(sb(22.0)));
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

                            self.draw_welcome_intro(ui, compact);
                            ui.add_space(if compact { 10.0 } else { 18.0 });
                            let button = Vec2::new(196.0, CONTROL_H);
                            let count = if self.parked.is_some() { 2.0 } else { 1.0 };
                            ui.allocate_ui_with_layout(
                                Vec2::new(count * button.x + (count - 1.0) * 8.0, button.y),
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    pick = accent_button(ui, lang.t("welcome.choose"), button);
                                    if self.parked.is_some() {
                                        resume = ui
                                            .add(
                                                Button::new(lang.t("welcome.resume"))
                                                    .min_size(button),
                                            )
                                            .on_hover_text(self.root_path.display().to_string())
                                            .clicked();
                                    }
                                },
                            );
                            ui.add_space(5.0);
                            ui.label(RichText::new(lang.t("welcome.drop")).size(12.0).color(DIM));
                            ui.add_space(if compact { 11.0 } else { 20.0 });

                            Frame::new()
                                .fill(PANEL)
                                .corner_radius(12.0)
                                .inner_margin(Margin::symmetric(10, 9))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new(lang.t("welcome.shortcuts"))
                                            .font(sb(11.0))
                                            .color(DIM),
                                    );
                                    ui.add_space(6.0);
                                    ui.horizontal(|ui| {
                                        let count = self.quick.len().max(1) as f32;
                                        let gap = 6.0;
                                        ui.spacing_mut().item_spacing.x = gap;
                                        // Celle strette: padding laterale ridotto per non troncare le etichette.
                                        ui.spacing_mut().button_padding.x = 6.0;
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
                                                    [cell, CONTROL_H],
                                                    Button::new(lang.t(label)).truncate(),
                                                )
                                                .on_hover_text(path.display().to_string())
                                                .clicked()
                                            {
                                                quick_scan = Some(path.clone());
                                            }
                                        }
                                    });
                                });
                            if rows > 0 {
                                ui.add_space(12.0);
                                if let Some(path) = self.draw_places(ui) {
                                    quick_scan = Some(path);
                                }
                            }
                        });
                });
            });
        if resume {
            self.resume_results();
        }
        if let Some(path) = quick_scan {
            self.start_scan(path);
        }
        pick
    }

    /// Dischi e cartelle recenti, affiancati quando ci sono entrambi.
    fn draw_places(&mut self, ui: &mut egui::Ui) -> Option<PathBuf> {
        let lang = self.settings.language;
        let mut picked = None;
        let mut clear = false;
        let panel = |ui: &mut egui::Ui, content: &mut dyn FnMut(&mut egui::Ui)| {
            Frame::new()
                .fill(PANEL)
                .corner_radius(12.0)
                .inner_margin(Margin::symmetric(6, 9))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    content(ui);
                });
        };
        let heading = |ui: &mut egui::Ui, key: &'static str| {
            ui.add_space(8.0);
            ui.label(RichText::new(lang.t(key)).font(sb(11.0)).color(DIM));
        };
        let title_row = Vec2::new(0.0, 22.0);
        let row = egui::Layout::left_to_right(egui::Align::Center);
        let mut disks = |ui: &mut egui::Ui| {
            let size = Vec2::new(ui.available_width(), title_row.y);
            ui.allocate_ui_with_layout(size, row, |ui| heading(ui, "welcome.disks"));
            for disk in &self.disks {
                let space = lang.format(
                    "disk.free",
                    &[
                        ("free", &lang.size(disk.free)),
                        ("total", &lang.size(disk.total)),
                    ],
                );
                let used = 1.0 - disk.free as f32 / disk.total.max(1) as f32;
                if place_row(ui, &disk.name, &space, Some(used))
                    .on_hover_text(disk.path.display().to_string())
                    .clicked()
                {
                    picked = Some(disk.path.clone());
                }
            }
        };
        let mut chosen = None;
        let mut recent = |ui: &mut egui::Ui| {
            let size = Vec2::new(ui.available_width(), title_row.y);
            ui.allocate_ui_with_layout(size, row, |ui| {
                heading(ui, "welcome.recent");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().interact_size.y = title_row.y;
                    ui.spacing_mut().button_padding = Vec2::new(8.0, 0.0);
                    let label = RichText::new(lang.t("welcome.clearRecent")).size(11.5);
                    clear = ui
                        .add(Button::new(label.color(DIM)).frame(false))
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text(lang.t("welcome.clearRecentHint"))
                        .clicked();
                });
            });
            for path in &self.settings.recent {
                let full = path.display().to_string();
                let name = path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| full.clone());
                if place_row(ui, &name, &full, None)
                    .on_hover_text(&full)
                    .clicked()
                {
                    chosen = Some(path.clone());
                }
            }
        };
        match (self.disks.is_empty(), self.settings.recent.is_empty()) {
            (false, false) => {
                ui.spacing_mut().item_spacing.x = 10.0;
                ui.columns(2, |columns| {
                    panel(&mut columns[0], &mut disks);
                    panel(&mut columns[1], &mut recent);
                });
            }
            (false, true) => panel(ui, &mut disks),
            (true, false) => panel(ui, &mut recent),
            (true, true) => {}
        }
        if clear {
            self.settings.recent.clear();
            self.save_settings();
            if let Some((message, true)) = self.settings_message.take() {
                self.error = Some(message);
            }
        }
        picked.or(chosen)
    }

    fn draw_welcome_intro(&self, ui: &mut egui::Ui, compact: bool) {
        let lang = self.settings.language;
        let title = lang.t("welcome.title");
        let description = lang.t("welcome.description");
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
                Vec2::new((width + 54.0).min(ui.available_width()), 48.0),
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

    fn draw_settings(&mut self, ctx: &egui::Context) {
        use crate::i18n::Language;

        let lang = self.settings.language;
        let installed = *self
            .menu_installed
            .get_or_insert_with(context_menu_installed);
        let modal = egui::Modal::new(egui::Id::new("settings"))
            .frame(modal_frame(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 12.0);
                ui.set_width((ctx.screen_rect().width() - 96.0).clamp(200.0, 420.0));
                ui.heading(lang.t("settings.title"));
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label(lang.t("settings.language"));
                    egui::ComboBox::from_id_salt("language")
                        .selected_text(lang.native_name())
                        .show_ui(ui, |ui| {
                            for language in Language::ALL {
                                if ui
                                    .selectable_label(lang == language, language.native_name())
                                    .clicked()
                                    && lang != language
                                {
                                    self.settings.language = language;
                                    self.save_settings();
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Title(
                                        language.t("app.title").into(),
                                    ));
                                    ctx.request_repaint();
                                }
                            }
                        });
                });
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                if cfg!(target_os = "macos")
                    && ui
                        .checkbox(
                            &mut self.settings.personal_folders,
                            lang.t("settings.personalFolders"),
                        )
                        .on_hover_text(lang.t("settings.personalFoldersHint"))
                        .changed()
                {
                    self.save_settings();
                }
                ui.label(RichText::new(lang.t("settings.contextMenu")).strong());
                ui.add(Label::new(lang.t("settings.contextDescription")).wrap());
                if ui
                    .button(lang.t(if installed {
                        "settings.removeMenu"
                    } else {
                        "settings.addMenu"
                    }))
                    .clicked()
                {
                    self.settings_message = Some(
                        match if installed {
                            uninstall_context_menu()
                        } else {
                            install_context_menu(lang.t("integration.menuLabel"))
                        } {
                            Ok(()) => {
                                self.menu_installed = Some(!installed);
                                (
                                    if installed {
                                        "settings.menuRemoved"
                                    } else {
                                        "settings.menuAdded"
                                    }
                                    .into(),
                                    false,
                                )
                            }
                            Err(error) => (error, true),
                        },
                    );
                }
                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);
                ui.hyperlink_to(
                    lang.t("settings.github"),
                    "https://github.com/cioni03/SpaceFileMap",
                );
                if let Some((message, error)) = &self.settings_message {
                    ui.colored_label(if *error { RED } else { ACCENT_2 }, message.render(lang));
                }
                ui.add_space(10.0);
                ui.button(lang.t("common.close")).clicked()
            });
        if modal.inner || modal.should_close() {
            self.settings_open = false;
            self.menu_installed = None;
            self.settings_message = None;
        }
    }
}

impl SpaceFileMap {
    fn draw_skipped(&mut self, ctx: &egui::Context) {
        let lang = self.settings.language;
        let skipped = self.root.as_ref().map_or(0, |root| root.stats().skipped);
        let modal = egui::Modal::new(egui::Id::new("skipped"))
            .frame(modal_frame(ctx))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                ui.set_width((ctx.screen_rect().width() - 64.0).clamp(220.0, 460.0));
                ui.heading(lang.t("scan.skippedTitle"));
                ui.add(
                    Label::new(RichText::new(lang.plural("scan.skipped", skipped)).color(DIM))
                        .wrap(),
                );
                ui.add_space(6.0);
                ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                    for path in &self.skipped_paths {
                        ui.add(Label::new(RichText::new(path).size(12.0)).truncate())
                            .on_hover_text(path);
                    }
                    let hidden = skipped.saturating_sub(self.skipped_paths.len() as u64);
                    if hidden > 0 {
                        ui.label(RichText::new(lang.plural("scan.skippedMore", hidden)).color(DIM));
                    }
                });
                ui.add_space(8.0);
                let mut close = false;
                ui.horizontal_wrapped(|ui| {
                    #[cfg(target_os = "macos")]
                    if ui.button(lang.t("scan.grantAccess")).clicked() {
                        crate::platform::open_privacy_settings();
                    }
                    close = ui.button(lang.t("common.close")).clicked();
                });
                close
            });
        if modal.inner || modal.should_close() {
            self.skipped_open = false;
        }
    }

    /// Scorciatoie da tastiera. Restituisce `true` se l'utente ha chiesto di scegliere una cartella.
    fn handle_shortcuts(&mut self, ctx: &egui::Context) -> bool {
        let mut pick = false;
        let typing = ctx.wants_keyboard_input();
        // Con Esc egui toglie il focus prima di questo punto: conta quello del fotogramma scorso.
        let focused = self.focused;
        let consume = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));

        if consume(Modifiers::COMMAND, Key::O) {
            pick = true;
        }
        if self.root.is_none() {
            return pick;
        }
        if consume(Modifiers::COMMAND, Key::F) {
            ctx.memory_mut(|m| m.request_focus(search_id()));
        }
        if consume(Modifiers::ALT, Key::ArrowLeft) || consume(Modifiers::COMMAND, Key::OpenBracket)
        {
            self.go_back();
        }
        if consume(Modifiers::ALT, Key::ArrowRight)
            || consume(Modifiers::COMMAND, Key::CloseBracket)
        {
            self.go_forward();
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            if focused == Some(search_id()) {
                self.search_query.clear();
            } else if focused.is_some() {
                // Esc esce soltanto dal campo o dal controllo attivo.
            } else if !self.multi.is_empty() {
                self.multi.clear();
            } else if self.selected.is_some() {
                self.selected = None;
            } else {
                self.search_query.clear();
            }
        }
        if typing {
            return pick;
        }
        if consume(Modifiers::COMMAND, Key::A) {
            self.select_all();
        }
        if consume(Modifiers::NONE, Key::Delete) || consume(Modifiers::COMMAND, Key::Backspace) {
            let targets = self.trash_targets();
            if !targets.is_empty() {
                self.request_delete(targets);
            }
        }
        for (key, step) in [
            (Key::ArrowUp, -1),
            (Key::ArrowLeft, -1),
            (Key::ArrowDown, 1),
            (Key::ArrowRight, 1),
        ] {
            if consume(Modifiers::NONE, key) {
                self.move_selection(step);
            }
        }
        // Un controllo attivo gestisce Invio da sé.
        if focused.is_none() && consume(Modifiers::NONE, Key::Enter) {
            if let Some(info) = self.selected.clone() {
                if info.dir {
                    self.navigate(info.idx);
                } else if let Err(e) = open_file(Path::new(&info.path)) {
                    self.error = Some(Text::value("actions.openError", "error", e));
                }
            }
        }
        pick
    }
}

impl eframe::App for SpaceFileMap {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.updates.restarting() {
            return;
        }
        let lang = self.settings.language;
        super::set_language(ctx, lang);
        self.poll_background(ctx);
        if let Some(rx) = &self.receiver {
            loop {
                match rx.try_recv() {
                    Ok(Message::Progress(count, bytes, path)) => {
                        self.progress_count = count;
                        self.progress_bytes = bytes;
                        self.progress_path = path;
                    }
                    Ok(message) => {
                        self.busy = false;
                        self.receiver = None;
                        self.cancel_token = None;
                        match message {
                            Message::Done {
                                mut root,
                                count,
                                root_path,
                                skipped_paths,
                            } => {
                                self.skipped_paths = skipped_paths;
                                self.skipped_open = false;
                                self.disk_request = Some(root_path.clone());
                                self.settings.add_recent(&root_path);
                                // Un elenco di recenti non salvato non merita un errore.
                                let _ = self.settings.save();
                                self.nav_at = None;
                                self.status = Text::count("scan.complete", count as u64);
                                self.status_at = Some(Instant::now());
                                self.path_input = root_path.display().to_string();
                                // Aggiornando la stessa cartella si resta dove si era.
                                let place = if self.root_path == root_path {
                                    self.place()
                                } else {
                                    None
                                };
                                if place.is_none() {
                                    self.search_query.clear();
                                }
                                if self.settings.disk_usage {
                                    root.swap_measure();
                                }
                                self.root = Some(root);
                                self.parked = None;
                                self.root_path = root_path;
                                self.restore_place(place);
                                self.pending_delete.clear();
                                self.results_id = self.results_id.wrapping_add(1);
                                self.scan_secs = Some(self.scan_start.elapsed().as_secs_f64());
                            }
                            Message::Failed(e) => {
                                self.restore_path_input();
                                self.error = Some(e);
                                self.status = "common.error".into();
                                self.status_at = Some(Instant::now());
                            }
                            Message::Cancelled => {
                                self.restore_path_input();
                                self.status = "scan.cancelled".into();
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
        if !self.busy && self.pending_delete.is_empty() {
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
        self.refresh_visible();
        self.draw_multi_bar(ctx);
        self.draw_footer(ctx);

        let mut out = FrameOutput::default();
        if wide && self.show_inspector && self.root.is_some() {
            let max = (ctx.screen_rect().width() * 0.5).min(640.0);
            let id = egui::Id::new("sidebar");
            let panel = egui::SidePanel::right(id)
                .resizable(true)
                .default_width(self.settings.sidebar_width.unwrap_or(SIDEBAR_WIDTH))
                .width_range(SIDEBAR_MIN..=max)
                .frame(
                    Frame::default()
                        .fill(PANEL)
                        .inner_margin(Margin::symmetric(12, 10)),
                )
                .show(ctx, |ui| self.draw_inspector(ui, &mut out));
            // Solo alla fine del trascinamento: una finestra stretta non cambia la preferenza.
            let edge = ctx.read_response(id.with("__resize"));
            if edge.is_some_and(|edge| edge.drag_stopped()) {
                self.settings.sidebar_width = Some(panel.response.rect.width());
                let _ = self.settings.save();
            }
        }

        let mut from_summary = out.selected.is_some();
        egui::CentralPanel::default()
            .frame(Frame::default().fill(BG).inner_margin(Margin::same(14)))
            .show(ctx, |ui| {
                if let Some(message) = self.error.as_ref().map(|text| text.render(lang)) {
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
                                ui.label(
                                    RichText::new(lang.t("common.error"))
                                        .font(sb(12.5))
                                        .color(RED),
                                );
                                if ui.button(lang.t("common.close")).clicked() {
                                    self.error = None;
                                }
                            });
                            ui.add(Label::new(RichText::new(&message).size(12.5)).wrap());
                        });
                    ui.add_space(10.0);
                }
                if self.root.is_some() && !wide && self.show_inspector {
                    self.draw_inspector(ui, &mut out);
                    from_summary = out.selected.is_some();
                } else if let Some(root) = self.root.as_ref() {
                    let opts = ViewOpts {
                        show_hidden: self.show_hidden,
                        multi: &self.multi,
                    };
                    // Breve dissolvenza quando si cambia cartella, per non perdere l'orientamento.
                    let fade = self.nav_at.map_or(1.0, |at| {
                        (at.elapsed().as_secs_f32() / NAV_FADE_SECS).min(1.0)
                    });
                    if fade < 1.0 {
                        ctx.request_repaint();
                    } else {
                        self.nav_at = None;
                    }
                    ui.scope(|ui| {
                        ui.set_opacity(0.3 + 0.7 * fade);
                        if self.mode == View::Map {
                            draw_map(
                                ui,
                                &self.root_path,
                                root,
                                &self.current,
                                &self.visible.items,
                                !self.search_query.trim().is_empty(),
                                self.selected.as_ref().map(|info| info.idx.as_slice()),
                                opts,
                                &mut out,
                            );
                        } else {
                            ui.push_id(
                                (self.results_id, &self.current, &self.search_query),
                                |ui| {
                                    draw_list(
                                        ui,
                                        &self.root_path,
                                        root,
                                        &self.current,
                                        &self.visible.items,
                                        &self.visible.order,
                                        !self.search_query.trim().is_empty(),
                                        &mut self.sort_col,
                                        &mut self.sort_order,
                                        self.selected.as_ref().map(|info| info.idx.as_slice()),
                                        opts,
                                        std::mem::take(&mut self.scroll_to_selected),
                                        &mut out,
                                    );
                                },
                            );
                        }
                    });
                } else {
                    pick_folder |= self.draw_welcome(ui);
                }
            });

        if out.deselect {
            self.selected = None;
        }
        if let Some(info) = out.selected {
            self.selected = Some(info);
            if from_summary {
                self.summary_pick = Some(Instant::now());
            } else {
                self.summary_pick = None;
                self.inspector_tab = InspectorTab::Details;
            }
        }
        if out.show_list {
            self.mode = View::List;
        }
        if let Some(idx) = out.toggle.take() {
            self.toggle_multi(idx);
        }
        if let Some(info) = out.delete {
            self.request_delete(vec![info]);
        }

        let modal_open = !self.pending_delete.is_empty() || self.settings_open || self.skipped_open;
        if !modal_open {
            pick_folder |= self.handle_shortcuts(ctx) && !self.busy;
        }
        let modal_open = modal_open || !self.pending_delete.is_empty();
        if !self.pending_delete.is_empty() {
            let total: u64 = self.pending_delete.iter().map(|req| req.size).sum();
            let protected = self.pending_protected;
            let modal = egui::Modal::new(egui::Id::new("confirm_trash"))
                .frame(modal_frame(ctx))
                .show(ctx, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(10.0, 10.0);
                    ui.set_width((ctx.screen_rect().width() - 64.0).clamp(220.0, 420.0));
                    let many = self.pending_delete.len() > 1;
                    ui.heading(if many {
                        lang.plural("trash.confirmMany", self.pending_delete.len() as u64)
                    } else {
                        lang.t("trash.confirm").to_owned()
                    });
                    // Tutti i nomi, non solo i primi: si deve poter controllare cosa si elimina.
                    ScrollArea::vertical()
                        .max_height(150.0)
                        .auto_shrink([false, true])
                        .show_rows(ui, 20.0, self.pending_delete.len(), |ui, rows| {
                            for req in &self.pending_delete[rows] {
                                ui.add_sized(
                                    [ui.available_width(), 20.0],
                                    Label::new(RichText::new(&req.name).font(sb(14.5)))
                                        .truncate()
                                        .halign(egui::Align::Min),
                                )
                                .on_hover_text(&req.path);
                            }
                        });
                    if many {
                        ui.label(RichText::new(lang.size(total)).color(DIM));
                    } else {
                        let req = &self.pending_delete[0];
                        ui.label(RichText::new(lang.size(req.size)).color(DIM));
                        ui.add(Label::new(RichText::new(&req.path).color(DIM)).truncate())
                            .on_hover_text(&req.path);
                    }
                    if protected {
                        ui.add_space(6.0);
                        ui.add(
                            Label::new(RichText::new(lang.t("trash.protected")).color(RED)).wrap(),
                        );
                    }
                    ui.add_space(12.0);
                    ui.horizontal_wrapped(|ui| {
                        let cancel = ui
                            .add(
                                Button::new(lang.t("common.cancel"))
                                    .min_size(Vec2::new(0.0, CONTROL_H)),
                            )
                            .clicked();
                        let confirm = ui
                            .add(
                                Button::new(
                                    RichText::new(lang.t("trash.move"))
                                        .color(Color32::from_rgb(36, 13, 15)),
                                )
                                .fill(RED)
                                .min_size(Vec2::new(0.0, CONTROL_H)),
                            )
                            .clicked();
                        (confirm, cancel)
                    })
                    .inner
                });
            let (confirm, cancel) = modal.inner;
            if confirm {
                self.start_trash(ctx);
            } else if cancel || modal.should_close() {
                self.pending_delete.clear();
            }
        }

        if self.skipped_open {
            self.draw_skipped(ctx);
        }

        if let Some(format) = self.export_request.take() {
            self.export(ctx, format);
        }

        if pick_folder && !self.busy {
            if let Some(path) = rfd::FileDialog::new()
                .set_title(lang.t("welcome.dialogTitle"))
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
                        self.error = Some(Text::value("actions.openError", "error", e));
                    }
                }
            }
        }
        if let Some(text) = out.copy {
            ctx.copy_text(text);
            self.status = "actions.pathCopied".into();
            self.status_at = Some(Instant::now());
        }
        if let Some(message) = out.status {
            self.status = message;
            self.status_at = Some(Instant::now());
        }
        if !modal_open
            && !ctx.wants_keyboard_input()
            && self.root.is_some()
            && ctx.input(|i| i.key_pressed(Key::Backspace))
            && !self.current.is_empty()
        {
            self.navigate(self.current[..self.current.len() - 1].to_vec());
        }
        self.scan_workers.retain(|worker| !worker.is_finished());
        if !self.scan_workers.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
        if self.settings_open {
            self.draw_settings(ctx);
        } else if self.pending_delete.is_empty() && !self.skipped_open {
            let idle = !self.busy
                && self.scan_workers.is_empty()
                && self.trashing.is_none()
                && self.exporting.is_none();
            self.updates.draw(ctx, idle);
        }
        self.focused = ctx.memory(|memory| memory.focused());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::Language;
    use crate::model::{Cat, Stats};

    impl Default for SpaceFileMap {
        fn default() -> Self {
            let mut app = Self::new(Settings::load_from(None, || Language::It));
            // I dischi veri arrivano quando capita e sposterebbero la schermata.
            app.disks_request = false;
            app
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn denied_scan_explains_how_to_select_the_folder_or_check_permissions() {
        let message = scan_error(&std::io::ErrorKind::PermissionDenied.into()).render(Language::It);
        assert!(message.contains("Sfoglia…"));
        assert!(message.contains("File e cartelle"));
        assert!(!scan_error(&std::io::ErrorKind::NotFound.into())
            .render(Language::It)
            .contains("File e cartelle"));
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
        draw_sized(app, ctx, Vec2::new(width, 480.0), events)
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

    fn tree() -> SpaceFileMap {
        let file = |name: &str, size| Node::new_file(name.into(), size, Cat::Doc);
        let sub = Node::new_dir(
            "sub".into(),
            30,
            vec![file("b.txt", 20), file(".hidden", 10)],
            Stats::default(),
        );
        SpaceFileMap {
            root: Some(Node::new_dir(
                "root".into(),
                130,
                vec![sub, file("a.txt", 100)],
                Stats::default(),
            )),
            root_path: PathBuf::from("/root"),
            ..Default::default()
        }
    }

    #[test]
    fn history_goes_back_and_forward_and_skips_deleted_folders() {
        let mut app = tree();
        app.navigate(vec![0]);
        assert_eq!(app.back, vec![Vec::<usize>::new()]);
        app.go_back();
        assert!(app.current.is_empty());
        app.go_forward();
        assert_eq!(app.current, vec![0]);
        app.back.push(vec![9, 9]);
        app.go_back();
        assert!(app.current.is_empty(), "stale history entries are ignored");
    }

    #[test]
    fn arrows_move_selection_between_visible_siblings() {
        let mut app = tree();
        app.move_selection(1);
        assert_eq!(app.selected.as_ref().unwrap().idx, vec![0]);
        app.move_selection(1);
        assert_eq!(app.selected.as_ref().unwrap().idx, vec![1]);
        app.move_selection(1);
        assert_eq!(app.selected.as_ref().unwrap().idx, vec![1]);
        app.show_hidden = false;
        app.navigate(vec![0]);
        app.refresh_visible();
        assert_eq!(app.visible.items, vec![vec![0, 0]]);
    }

    #[test]
    fn folders_are_selected_with_a_click_and_opened_with_a_double_click() {
        for mode in [View::Map, View::List] {
            let ctx = themed();
            let mut app = app_with(vec![folder("Cartella", vec![file("dentro.txt", 100)])]);
            app.mode = mode;
            let output = draw(&mut app, &ctx, 1180.0, vec![]);
            let pos = visible_label(&output, "Cartella");
            click(&mut app, &ctx, 1180.0, pos);
            assert_eq!(app.selected.as_ref().unwrap().idx, vec![0]);
            assert!(app.current.is_empty(), "un clic non entra nella cartella");
            click(&mut app, &ctx, 1180.0, pos);
            assert_eq!(app.current, vec![0]);
        }
    }

    #[test]
    fn map_folders_show_their_size() {
        let ctx = themed();
        let mut app = app_with(vec![
            folder("Cartella", vec![file("dentro.txt", 2048)]),
            file("altro.txt", 1024),
        ]);
        let output = draw(&mut app, &ctx, 1180.0, vec![]);
        visible_label(&output, "Cartella");
        visible_label(&output, "2,0 KB");
    }

    #[test]
    fn every_interface_symbol_exists_in_the_bundled_fonts() {
        let ctx = themed();
        let _ = ctx.run(Default::default(), |_| {});
        let texts = [
            include_str!("../../locales/it.json"),
            include_str!("../../locales/en.json"),
            include_str!("../../locales/fr.json"),
            include_str!("../../locales/es.json"),
            include_str!("../../locales/de.json"),
            "‹›↑↓×—…·",
        ];
        let font = egui::FontId::proportional(12.0);
        let missing: BTreeSet<char> = texts
            .iter()
            .flat_map(|text| text.chars())
            .filter(|c| !c.is_whitespace())
            .filter(|&c| !ctx.fonts(|fonts| fonts.has_glyph(&font, c)))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn toolbar_buttons_follow_the_history() {
        let ctx = themed();
        let width = 560.0;
        let mut app = app_with(vec![folder("Cartella", vec![file("dentro.txt", 100)])]);
        app.navigate(vec![0]);
        let output = draw(&mut app, &ctx, width, vec![]);
        let (back, forward) = (visible_label(&output, "‹"), visible_label(&output, "›"));
        click(&mut app, &ctx, width, forward);
        assert_eq!(app.current, vec![0], "niente da ripristinare");
        click(&mut app, &ctx, width, back);
        assert!(app.current.is_empty());
        click(&mut app, &ctx, width, forward);
        assert_eq!(app.current, vec![0]);
    }

    #[test]
    fn summary_describes_the_open_folder_and_its_items_can_be_opened() {
        let ctx = themed();
        let width = 560.0;
        let mut app = app_with(vec![folder("Cartella", vec![file("dentro.txt", 100)])]);
        app.show_inspector = true;
        let output = draw_sized(&mut app, &ctx, Vec2::new(width, 760.0), vec![]);
        for label in [
            "CARTELLA APERTA",
            "SPAZIO PER TIPO",
            "PIÙ PESANTI IN QUESTA CARTELLA",
        ] {
            visible_label(&output, label);
        }
        let item = visible_label(&output, "Cartella");
        let pointer = |app: &mut SpaceFileMap, pressed| {
            draw_sized(
                app,
                &ctx,
                Vec2::new(width, 760.0),
                vec![
                    egui::Event::PointerMoved(item),
                    egui::Event::PointerButton {
                        pos: item,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ],
            )
        };
        pointer(&mut app, true);
        pointer(&mut app, false);
        assert!(app.selected.is_some());
        // Passato il tempo del doppio clic compaiono i dettagli.
        app.summary_pick = Instant::now().checked_sub(DOUBLE_CLICK);
        let output = draw_sized(&mut app, &ctx, Vec2::new(width, 760.0), vec![]);
        visible_label(&output, "ELEMENTO");
        app.selected = None;
        draw_sized(&mut app, &ctx, Vec2::new(width, 760.0), vec![]);

        pointer(&mut app, true);
        pointer(&mut app, false);
        // Il primo clic di una nuova coppia, poi il secondo sullo stesso elemento.
        pointer(&mut app, true);
        pointer(&mut app, false);
        assert_eq!(app.current, vec![0]);
    }

    #[test]
    fn trash_targets_drop_items_inside_selected_folders() {
        let mut app = tree();
        app.multi = BTreeSet::from([vec![0], vec![0, 0], vec![1]]);
        let targets: Vec<_> = app.trash_targets().into_iter().map(|t| t.idx).collect();
        assert_eq!(targets, vec![vec![0], vec![1]]);
        app.toggle_multi(vec![1]);
        assert_eq!(app.multi.len(), 2);
    }

    fn folder(name: &str, children: Vec<Node>) -> Node {
        let mut stats = Stats {
            dirs: 1,
            ..Stats::default()
        };
        children.iter().for_each(|child| stats.add(&child.stats()));
        let size = children.iter().map(|child| child.size).sum();
        Node::new_dir(name.into(), size, children, stats)
    }

    fn file(name: &str, size: u64) -> Node {
        Node::new_file(name.into(), size, Cat::Doc)
    }

    fn app_with(children: Vec<Node>) -> SpaceFileMap {
        SpaceFileMap {
            root: Some(folder("root", children)),
            root_path: PathBuf::from("/root"),
            show_inspector: false,
            ..Default::default()
        }
    }

    fn open_name(app: &SpaceFileMap) -> &str {
        &node_at(app.root.as_ref().unwrap(), &app.current).name
    }

    fn themed() -> egui::Context {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        ctx
    }

    fn key(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    #[test]
    fn history_follows_folders_after_a_deletion() {
        let mut app = app_with(vec![
            folder("A", vec![file("a", 30)]),
            folder("B", vec![file("b", 20)]),
            folder("C", vec![file("c", 10)]),
        ]);
        for idx in [vec![0], vec![1], vec![]] {
            app.navigate(idx);
        }
        app.update_tree(|root| remove_nodes(root, vec![vec![0]]));
        app.go_back();
        assert_eq!(open_name(&app), "B");
        app.go_back();
        assert_eq!(open_name(&app), "root", "the deleted folder is skipped");
    }

    #[test]
    fn filtering_deselects_items_that_are_no_longer_shown() {
        let mut app = app_with(vec![
            folder("docs", vec![file("junk.txt", 9), file("keep.txt", 1)]),
            file("photo.jpg", 5),
            file(".secret", 3),
        ]);
        app.select_all();
        assert_eq!(app.multi.len(), 3);
        app.selected = app.info_at(&[1]);
        app.show_hidden = false;
        assert_eq!(app.trash_targets().len(), 2);
        app.search_query = "junk".into();
        app.refresh_visible();
        assert!(app.multi.is_empty() && app.selected.is_none());
        assert!(app.trash_targets().is_empty());
        app.select_all();
        let targets = app.trash_targets();
        assert_eq!(targets.len(), 1);
        assert_eq!(targets[0].name, "junk.txt");
        assert!((targets[0].pct - 50.0).abs() < 0.1, "{}", targets[0].pct);
    }

    #[test]
    fn keyboard_follows_the_sorted_list_and_includes_empty_files() {
        let mut app = app_with(vec![file("z", 3), file("a", 2), file("m", 0)]);
        app.select_all();
        assert_eq!(app.multi.len(), 2, "the map does not draw empty files");
        app.mode = View::List;
        app.sort_col = SortColumn::Name;
        app.sort_order = SortOrder::Ascending;
        app.select_all();
        assert_eq!(app.multi.len(), 3);
        let mut names = Vec::new();
        for _ in 0..3 {
            app.move_selection(1);
            names.push(app.selected.as_ref().unwrap().name.clone());
        }
        assert_eq!(names, ["a", "m", "z"]);
    }

    #[test]
    fn keyboard_selection_scrolls_the_list() {
        let ctx = themed();
        let mut app = app_with(
            (0..200)
                .map(|i| file(&format!("f{i:03}"), 200 - i))
                .collect(),
        );
        app.mode = View::List;
        let mut output = draw(&mut app, &ctx, 560.0, vec![]);
        assert!(find_visible_label(&output, "f060").is_none());
        for _ in 0..61 {
            app.move_selection(1);
        }
        for _ in 0..40 {
            output = draw(&mut app, &ctx, 560.0, vec![]);
        }
        visible_label(&output, "f060");
    }

    #[test]
    fn map_hides_nested_hidden_files_and_finds_nested_matches() {
        let ctx = themed();
        let mut app = app_with(vec![folder(
            "outer",
            vec![file("plain.txt", 60), file(".secret", 40)],
        )]);
        let output = draw(&mut app, &ctx, 900.0, vec![]);
        visible_label(&output, ".secret");
        app.show_hidden = false;
        let output = draw(&mut app, &ctx, 900.0, vec![]);
        visible_label(&output, "plain.txt");
        assert!(find_visible_label(&output, ".secret").is_none());
        app.search_query = "plain".into();
        let output = draw(&mut app, &ctx, 900.0, vec![]);
        visible_label(&output, "plain.txt");
        assert!(find_visible_label(&output, "outer").is_none());
        app.mode = View::List;
        let output = draw(&mut app, &ctx, 900.0, vec![]);
        visible_label(&output, "plain.txt  ·  outer");
    }

    #[test]
    fn escape_clears_the_filter_only_from_its_own_field() {
        let ctx = themed();
        let mut app = app_with(vec![file("abc.txt", 5)]);
        app.search_query = "abc".into();
        app.path_input = "/percorso".into();
        let output = draw(&mut app, &ctx, 900.0, vec![]);
        let path = visible_label(&output, "/percorso");
        click(&mut app, &ctx, 900.0, path);
        assert!(app.focused.is_some());
        draw(
            &mut app,
            &ctx,
            900.0,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert_eq!(app.search_query, "abc");
        ctx.memory_mut(|memory| memory.request_focus(search_id()));
        draw(&mut app, &ctx, 900.0, vec![]);
        draw(
            &mut app,
            &ctx,
            900.0,
            vec![key(Key::Escape, Modifiers::NONE)],
        );
        assert!(app.search_query.is_empty());
    }

    #[test]
    fn refreshing_the_same_folder_keeps_the_open_one() {
        let ctx = themed();
        let temp = tempfile::tempdir().unwrap();
        let sub = temp.path().join("sub");
        std::fs::create_dir_all(sub.join("inner")).unwrap();
        std::fs::write(sub.join("inner/a.txt"), b"1234").unwrap();
        let mut app = SpaceFileMap::default();
        let scan = |app: &mut SpaceFileMap| {
            app.start_scan(temp.path().to_path_buf());
            // L'analisi può essere già finita, e il suo thread già rimosso.
            for worker in app.scan_workers.drain(..) {
                worker.join().unwrap();
            }
            draw(app, &ctx, 900.0, vec![]);
        };
        scan(&mut app);
        app.navigate(vec![0]);
        app.navigate(vec![0, 0]);
        std::fs::write(temp.path().join("bigger.bin"), vec![1; 5000]).unwrap();
        scan(&mut app);
        assert_eq!(
            (open_name(&app), app.current.clone()),
            ("inner", vec![1, 0])
        );
        std::fs::remove_dir_all(sub.join("inner")).unwrap();
        scan(&mut app);
        assert_eq!(open_name(&app), "sub");
    }

    #[test]
    fn finished_deletion_updates_the_tree_and_reports_the_reason_of_failures() {
        let mut app = app_with(vec![
            file("a", 30),
            folder("B", vec![file("b", 20)]),
            file("c", 10),
        ]);
        app.navigate(vec![1]);
        let trashing = |app: &SpaceFileMap, results_id| Trashing {
            result: mpsc::channel().1,
            items: vec![app.info_at(&[0]).unwrap(), app.info_at(&[2]).unwrap()],
            names: vec![vec!["a".into()], vec!["c".into()]],
            root_path: app.root_path.clone(),
            results_id,
        };
        let job = trashing(&app, app.results_id);
        app.finish_trash(job, vec![Ok(()), Err("permesso negato".into())]);
        assert_eq!(app.root.as_ref().unwrap().size, 30);
        assert_eq!(open_name(&app), "B");
        let error = app.error.take().unwrap().render(Language::It);
        assert!(error.contains("permesso negato"), "{error}");

        // Un'analisi conclusa nel frattempo: gli indici salvati non valgono più.
        let mut app = app_with(vec![file("a", 30), file("b", 20), file("c", 10)]);
        let job = trashing(&app, app.results_id);
        app.results_id += 1;
        app.root = Some(folder("root", vec![file("new", 90), file("c", 10)]));
        app.finish_trash(job, vec![Ok(()), Ok(())]);
        let root = app.root.as_ref().unwrap();
        assert_eq!((root.children().len(), root.size), (1, 90));
    }

    #[test]
    fn confirmation_moves_the_item_to_the_trash_in_background() {
        let ctx = themed();
        let temp = tempfile::tempdir().unwrap();
        let name = "spacefilemap_test_confirm.tmp";
        std::fs::write(temp.path().join(name), b"test trash content").unwrap();
        let mut app = SpaceFileMap {
            root_path: temp.path().to_path_buf(),
            ..app_with(vec![file(name, 18)])
        };
        app.select_all();
        let targets = app.trash_targets();
        app.request_delete(targets);
        draw(&mut app, &ctx, 560.0, vec![]);
        let output = draw(&mut app, &ctx, 560.0, vec![]);
        visible_label(&output, name);
        let confirm = visible_label(&output, "Sposta nel Cestino");
        click(&mut app, &ctx, 560.0, confirm);
        for _ in 0..500 {
            if app.trashing.is_none() {
                break;
            }
            thread::sleep(Duration::from_millis(20));
            draw(&mut app, &ctx, 560.0, vec![]);
        }
        assert!(app.error.is_none());
        assert!(!temp.path().join(name).exists());
        assert!(app.root.as_ref().unwrap().children().is_empty());
    }

    #[test]
    fn large_selections_stay_responsive() {
        let count = 50_000;
        let mut app = app_with(
            (0..count)
                .map(|i| file(&format!("f{i}"), count - i))
                .collect(),
        );
        app.select_all();
        let start = Instant::now();
        assert_eq!(app.multi_roots().len() as u64, count);
        assert_eq!(app.trash_targets().len() as u64, count);
        // Prima il confronto era quadratico: minuti, non frazioni di secondo.
        assert!(start.elapsed() < Duration::from_secs(5));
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

            let up = visible_label(&output, "↑  Su");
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
        // Il riepilogo ripete il nome della cartella aperta: qui conta solo il percorso.
        app.show_inspector = false;

        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        let current = visible_label(&output, "Destinazione");
        assert!(visible_label(&output, "Archivi annuali").x < current.x);
        assert!(find_visible_label(&output, "Radice").is_none());
        visible_label(&output, "↑  Su");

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
    fn settings_controls_and_localized_results_fit_at_minimum_width() {
        let ctx = egui::Context::default();
        crate::ui::theme::install_fonts(&ctx);
        crate::ui::theme::install_theme(&ctx);
        let width = 560.0;
        let mut app = results();
        let temp = tempfile::tempdir().unwrap();
        let settings_file = temp.path().join("settings.json");
        app.settings = Settings::load_from(Some(settings_file.clone()), || Language::It);
        app.show_inspector = false;

        for language in Language::ALL {
            app.settings.language = language;
            let output = draw(&mut app, &ctx, width, vec![]);
            let settings_button = visible_label(&output, language.t("settings.title"));
            for key in [
                "header.browse",
                "header.scan",
                "dashboard.map",
                "dashboard.list",
                "dashboard.filter",
            ] {
                visible_label(&output, language.t(key));
            }
            // Avoid probing the actual OS integration, particularly the Windows registry.
            app.menu_installed = Some(false);
            click(&mut app, &ctx, width, settings_button);
            assert!(app.settings_open);
            let output = draw(&mut app, &ctx, width, vec![]);
            let picker = visible_label(&output, language.native_name());
            for key in [
                "settings.language",
                "settings.addMenu",
                "settings.github",
                "common.close",
            ] {
                visible_label(&output, language.t(key));
            }
            let language = if language == Language::It {
                click(&mut app, &ctx, width, picker);
                let output = draw(&mut app, &ctx, width, vec![]);
                for option in Language::ALL {
                    visible_label(&output, option.native_name());
                }
                let german = visible_label(&output, Language::De.native_name());
                click(&mut app, &ctx, width, german);
                assert_eq!(app.settings.language, Language::De);
                assert_eq!(
                    Settings::load_from(Some(settings_file.clone()), || Language::En).language,
                    Language::De
                );
                Language::De
            } else {
                language
            };
            let output = draw(&mut app, &ctx, width, vec![]);
            let close = visible_label(&output, language.t("common.close"));
            click(&mut app, &ctx, width, close);
            assert!(!app.settings_open);
            assert_eq!(app.current, vec![0]);
        }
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
                ("folders.home", temp.path().to_path_buf()),
                ("folders.desktop", desktop.clone()),
            ],
            ..Default::default()
        };
        let width = 560.0;
        let output = draw(&mut app, &ctx, width, vec![]);
        let shortcut = visible_label(&output, "Scrivania");
        click(&mut app, &ctx, width, shortcut);
        assert!(app.busy);
        // L'analisi può essere già finita, e il suo thread già rimosso.
        for worker in app.scan_workers.drain(..) {
            worker.join().unwrap();
        }
        draw(&mut app, &ctx, width, vec![]);
        assert_eq!(app.root_path, canonical_path(&desktop).unwrap());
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
                ("folders.home", home.clone()),
                ("folders.desktop", home.join("Desktop")),
                ("folders.documents", home.join("Documents")),
                ("folders.downloads", home.join("Downloads")),
                ("folders.applications", PathBuf::from("/Applications")),
            ]
        );
    }

    #[test]
    fn welcome_keeps_actions_visible_and_centered_at_both_sizes() {
        let labels = [
            "folders.home",
            "folders.desktop",
            "folders.documents",
            "folders.downloads",
            "folders.applications",
        ];
        for size in [Vec2::new(560.0, 480.0), Vec2::new(1180.0, 760.0)] {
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
            ] {
                let position = visible_label(&output, label);
                assert!((position.x - center).abs() < 3.0, "{label}: {position:?}");
            }
            let shortcuts = labels.map(|label| visible_label(&output, Language::It.t(label)));
            let step = shortcuts[1].x - shortcuts[0].x;
            for pair in shortcuts.windows(2) {
                assert!((pair[1].x - pair[0].x - step).abs() < 2.0);
                assert!((pair[1].y - pair[0].y).abs() < 1.0);
            }
            assert!(((shortcuts[0].x + shortcuts[4].x) / 2.0 - center).abs() < 3.0);
        }
    }

    #[test]
    fn welcome_lists_disks_and_recent_folders() {
        for size in [Vec2::new(560.0, 900.0), Vec2::new(1180.0, 760.0)] {
            for language in Language::ALL {
                let ctx = themed();
                let mut app = SpaceFileMap {
                    disks: vec![Disk {
                        name: "Disco".into(),
                        path: "/disco".into(),
                        total: 1024,
                        free: 512,
                    }],
                    ..Default::default()
                };
                app.settings.language = language;
                for i in 0..5 {
                    app.settings
                        .add_recent(Path::new(&format!("/prove/recente{i}")));
                }
                let output = draw_sized(&mut app, &ctx, size, vec![]);
                for key in ["welcome.disks", "welcome.recent", "welcome.clearRecent"] {
                    visible_label(&output, language.t(key));
                }
                visible_label(&output, "Disco");
                visible_label(&output, "recente0");
                visible_label(&output, "/prove/recente4");
            }
        }
    }

    #[test]
    fn recent_folders_can_be_scanned_and_cleared() {
        let ctx = themed();
        let temp = tempfile::tempdir().unwrap();
        let folder = canonical_path(temp.path()).unwrap().join("progetto");
        std::fs::create_dir(&folder).unwrap();
        let mut app = SpaceFileMap::default();
        app.settings.add_recent(Path::new("/altra"));
        app.settings.add_recent(&folder);
        let size = Vec2::new(1180.0, 760.0);
        let click = |app: &mut SpaceFileMap, pos| {
            for pressed in [None, Some(true), Some(false)] {
                let event = match pressed {
                    None => egui::Event::PointerMoved(pos),
                    Some(pressed) => egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                };
                draw_sized(app, &ctx, size, vec![event]);
            }
        };
        let output = draw_sized(&mut app, &ctx, size, vec![]);
        click(&mut app, visible_label(&output, "progetto"));
        assert!(app.busy);
        // L'analisi può essere già finita, e il suo thread già rimosso.
        for worker in app.scan_workers.drain(..) {
            worker.join().unwrap();
        }
        draw_sized(&mut app, &ctx, size, vec![]);
        assert_eq!(app.root_path, folder);
        assert_eq!(app.settings.recent, [folder, "/altra".into()]);

        app.root = None;
        draw_sized(&mut app, &ctx, size, vec![]);
        let output = draw_sized(&mut app, &ctx, size, vec![]);
        click(&mut app, visible_label(&output, "Svuota"));
        assert!(app.settings.recent.is_empty());
    }

    #[test]
    fn logo_returns_to_the_welcome_screen_without_losing_the_results() {
        for width in [560.0, 1180.0] {
            let ctx = themed();
            let mut app = results();
            app.status_at = Some(Instant::now());
            let output = draw(&mut app, &ctx, width, vec![]);
            let logo = visible_label(&output, "SpaceFileMap");

            app.busy = true;
            click(&mut app, &ctx, width, logo);
            assert!(app.root.is_some(), "non durante un'analisi");
            app.busy = false;
            draw(&mut app, &ctx, width, vec![]);

            click(&mut app, &ctx, width, logo);
            assert!(app.root.is_none());
            app.disks_request = false;
            draw(
                &mut app,
                &ctx,
                width,
                vec![key(Key::Backspace, Modifiers::NONE)],
            );
            let output = draw(&mut app, &ctx, width, vec![]);
            visible_label(&output, "Scegli una cartella…");
            let resume = visible_label(&output, "Torna ai risultati");
            click(&mut app, &ctx, width, resume);
            assert!(app.root.is_some() && app.parked.is_none());
            assert_eq!(app.current, vec![0], "si resta nella cartella aperta");
            assert_eq!(app.path_input, "/cartella");
        }
    }

    #[test]
    fn sidebar_width_is_dragged_limited_and_remembered() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("settings.json");
        let size = Vec2::new(1180.0, 760.0);
        let load = || SpaceFileMap {
            settings: Settings::load_from(Some(file.clone()), || Language::It),
            ..results()
        };
        let width = |ctx: &egui::Context| {
            egui::containers::panel::PanelState::load(ctx, egui::Id::new("sidebar"))
                .unwrap()
                .rect
                .width()
        };
        let ctx = themed();
        let mut app = load();
        draw_sized(&mut app, &ctx, size, vec![]);
        assert_eq!(width(&ctx), SIDEBAR_WIDTH);
        let mut drag = |from: f32, to: f32| {
            let at = |x| egui::Pos2::new(x, 500.0);
            let button = |x, pressed| egui::Event::PointerButton {
                pos: at(x),
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for event in [
                egui::Event::PointerMoved(at(from)),
                button(from, true),
                egui::Event::PointerMoved(at((from + to) / 2.0)),
                egui::Event::PointerMoved(at(to)),
                button(to, false),
            ] {
                draw_sized(&mut app, &ctx, size, vec![event]);
            }
            draw_sized(&mut app, &ctx, size, vec![]);
            width(&ctx)
        };
        assert_eq!(drag(860.0, 740.0), 440.0);
        assert_eq!(drag(740.0, 100.0), 590.0, "metà finestra al massimo");
        assert_eq!(drag(590.0, 1150.0), SIDEBAR_MIN);
        assert_eq!(drag(1180.0 - SIDEBAR_MIN, 780.0), 400.0);

        // Alla riapertura si ritrova; una finestra più stretta non la modifica.
        let ctx = themed();
        let mut app = load();
        draw_sized(&mut app, &ctx, size, vec![]);
        assert_eq!(width(&ctx), 400.0);
        assert_eq!(app.settings.sidebar_width, Some(400.0));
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
