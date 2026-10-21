#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

use eframe::egui::{
    self, Align, Align2, Button, Color32, Context, CursorIcon, FontFamily, FontId, Frame, Id, Key,
    CornerRadius, Layout, Margin, Pos2, Rect, RichText, ScrollArea, Sense, Stroke, StrokeKind,
    TextEdit, TextStyle, Vec2,
};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

// ---------------------------------------------------------------- tema ---

const BG: Color32 = Color32::from_rgb(10, 15, 27);
const PANEL: Color32 = Color32::from_rgb(13, 19, 33);
const CARD: Color32 = Color32::from_rgb(19, 27, 46);
const MAP_BG: Color32 = Color32::from_rgb(11, 16, 29);
const INPUT_BG: Color32 = Color32::from_rgb(8, 13, 24);
const HOVER_ROW: Color32 = Color32::from_rgb(30, 41, 66);
const STROKE: Color32 = Color32::from_rgb(30, 37, 55);
const TEXT: Color32 = Color32::from_rgb(231, 236, 245);
const DIM: Color32 = Color32::from_rgb(139, 149, 170);
const ACCENT: Color32 = Color32::from_rgb(82, 129, 255);
const ACCENT_2: Color32 = Color32::from_rgb(43, 217, 200);
const RED: Color32 = Color32::from_rgb(255, 107, 99);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cat {
    Folder = 0,
    Image = 1,
    Video = 2,
    Audio = 3,
    Archive = 4,
    Doc = 5,
    Other = 6,
}

const CATS: [Cat; 7] = [
    Cat::Folder,
    Cat::Image,
    Cat::Video,
    Cat::Audio,
    Cat::Archive,
    Cat::Doc,
    Cat::Other,
];

impl Cat {
    fn color(self) -> Color32 {
        match self {
            Cat::Folder => Color32::from_rgb(94, 124, 230),
            Cat::Image => Color32::from_rgb(36, 199, 146),
            Cat::Video => Color32::from_rgb(158, 108, 244),
            Cat::Audio => Color32::from_rgb(242, 166, 63),
            Cat::Archive => Color32::from_rgb(239, 110, 99),
            Cat::Doc => Color32::from_rgb(66, 181, 232),
            Cat::Other => Color32::from_rgb(123, 135, 168),
        }
    }
    fn label(self) -> &'static str {
        match self {
            Cat::Folder => "Cartelle",
            Cat::Image => "Immagini",
            Cat::Video => "Video",
            Cat::Audio => "Audio",
            Cat::Archive => "Archivi",
            Cat::Doc => "Documenti",
            Cat::Other => "Altro",
        }
    }
}

fn cat_of(path: &Path) -> Cat {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "heic" | "tiff" | "svg" | "raw" | "avif" => {
            Cat::Image
        }
        "mp4" | "mov" | "mkv" | "avi" | "webm" | "m4v" | "wmv" => Cat::Video,
        "mp3" | "wav" | "flac" | "aac" | "m4a" | "ogg" | "aiff" => Cat::Audio,
        "zip" | "tar" | "gz" | "7z" | "rar" | "dmg" | "iso" | "pkg" | "bz2" | "xz" => Cat::Archive,
        "pdf" | "doc" | "docx" | "txt" | "md" | "pages" | "rtf" | "odt" | "csv" | "xls" | "xlsx"
        | "ppt" | "pptx" | "key" | "numbers" => Cat::Doc,
        _ => Cat::Other,
    }
}

// ---------------------------------------------------------------- dati ---

#[derive(Debug)]
struct Node {
    name: String,
    path: PathBuf,
    size: u64,
    dir: bool,
    children: Vec<Node>,
    cat: Cat,
    stats: Stats,
}

#[derive(Clone, Copy, Debug)]
struct Stats {
    by_cat: [u64; 7],
    files: u64,
    dirs: u64,
}

impl Default for Stats {
    fn default() -> Self {
        Self { by_cat: [0; 7], files: 0, dirs: 0 }
    }
}

enum Message {
    Progress(usize, String),
    Done(Node, usize),
    Failed(String),
}

#[derive(Clone)]
struct Info {
    name: String,
    path: String,
    size: u64,
    pct: f32,
    dir: bool,
    cat: Cat,
    idx: Vec<usize>,
}

enum Action {
    Navigate(Vec<usize>),
    OpenFile(PathBuf),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Map,
    List,
}

struct SpaceFileMap {
    root: Option<Node>,
    current: Vec<usize>,
    receiver: Option<Receiver<Message>>,
    busy: bool,
    error: Option<String>,
    path_input: String,
    mode: View,
    status: String,
    hover: Option<Info>,
    selected: Option<Info>,
    progress_count: usize,
    progress_path: String,
    scan_start: Instant,
    scan_secs: Option<f64>,
    status_at: Option<Instant>,
    pending_delete: Option<Info>,
    quick: Vec<(&'static str, PathBuf)>,
}

impl Default for SpaceFileMap {
    fn default() -> Self {
        let home = PathBuf::from(
            std::env::var("HOME")
                .or_else(|_| std::env::var("USERPROFILE"))
                .unwrap_or_else(|_| ".".into()),
        );
        let mut quick = vec![("Home", home.clone())];
        for (label, rel) in
            [("Scrivania", "Desktop"), ("Documenti", "Documents"), ("Download", "Downloads")]
        {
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
            current: vec![],
            receiver: None,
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
        }
    }
}

fn scan(path: &Path, count: &mut usize, tick: &mut dyn FnMut(usize, &Path)) -> std::io::Result<Node> {
    let metadata = fs::symlink_metadata(path)?;
    // Non seguire i symlink: evita cicli e doppi conteggi.
    if metadata.file_type().is_symlink() {
        return Ok(Node {
            name: file_name(path),
            path: path.to_path_buf(),
            size: 0,
            dir: false,
            children: vec![],
            cat: Cat::Other,
            stats: Stats::default(),
        });
    }
    if !metadata.is_dir() {
        *count += 1;
        return Ok(Node {
            name: file_name(path),
            path: path.to_path_buf(),
            size: metadata.len(),
            dir: false,
            children: vec![],
            cat: cat_of(path),
            stats: Stats::default(),
        });
    }
    let mut children = vec![];
    let mut size = 0u64;
    // Una sottocartella non leggibile non interrompe la scansione generale.
    for entry in fs::read_dir(path)? {
        let Ok(entry) = entry else { continue };
        if let Ok(item) = scan(&entry.path(), count, tick) {
            size = size.saturating_add(item.size);
            children.push(item);
        }
    }
    children.sort_unstable_by(|a, b| b.size.cmp(&a.size));
    *count += 1;
    tick(*count, path);
    Ok(Node {
        name: file_name(path),
        path: path.to_path_buf(),
        size,
        dir: true,
        children,
        cat: Cat::Folder,
        stats: Stats::default(),
    })
}

// Aggrega in ogni nodo i totali per categoria e i conteggi di file/cartelle.
fn compute_stats(node: &mut Node) {
    if !node.dir {
        let mut s = Stats::default();
        s.by_cat[node.cat as usize] = node.size;
        s.files = 1;
        node.stats = s;
        return;
    }
    let mut s = Stats::default();
    s.dirs = 1;
    for child in &mut node.children {
        compute_stats(child);
        for i in 0..7 {
            s.by_cat[i] = s.by_cat[i].saturating_add(child.stats.by_cat[i]);
        }
        s.files = s.files.saturating_add(child.stats.files);
        s.dirs = s.dirs.saturating_add(child.stats.dirs);
    }
    node.stats = s;
}

fn file_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

fn pretty_size(bytes: u64) -> String {
    let mut size = bytes as f64;
    let units = ["B", "KB", "MB", "GB", "TB", "PB"];
    let mut idx = 0;
    while size >= 1024.0 && idx < units.len() - 1 {
        size /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{bytes} B")
    } else {
        format!("{:.1} {}", size, units[idx]).replace('.', ",")
    }
}

fn pretty_count(n: u64) -> String {
    let s = n.to_string();
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, b) in bytes.iter().enumerate() {
        if i > 0 && (bytes.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(*b as char);
    }
    out
}

fn fmt_pct(pct: f64) -> String {
    format!("{pct:.1}").replace('.', ",")
}

fn truncate(s: &str, max: usize) -> String {
    if max < 4 {
        return String::new();
    }
    if s.chars().count() <= max {
        return s.into();
    }
    format!("{}…", s.chars().take(max - 1).collect::<String>())
}

fn node_at<'a>(root: &'a Node, path: &[usize]) -> &'a Node {
    let mut node = root;
    for &i in path {
        node = &node.children[i];
    }
    node
}

fn open_file(path: &Path) -> std::io::Result<()> {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("explorer");
        c.arg(path);
        c
    };
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = {
        let mut c = Command::new("xdg-open");
        c.arg(path);
        c
    };
    command.spawn().map(|_| ())
}

const REVEAL_LABEL: &str = {
    #[cfg(target_os = "macos")]
    {
        "Mostra nel Finder"
    }
    #[cfg(all(not(target_os = "macos"), target_os = "windows"))]
    {
        "Mostra in Esplora file"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "Mostra nel gestore file"
    }
};

fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("explorer");
        c.arg(format!("/select,{}", path.display()));
        c
    };
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    let mut command = {
        let target = path.parent().unwrap_or(path);
        let mut c = Command::new("xdg-open");
        c.arg(target);
        c
    };
    let _ = command.spawn();
}

const PASTE_HINT: &str = {
    #[cfg(target_os = "macos")]
    {
        "Copiato: incolla nel Finder con Cmd+V (alt+Cmd+V per spostarlo)"
    }
    #[cfg(all(not(target_os = "macos"), target_os = "windows"))]
    {
        "Copiato: incolla con Ctrl+V"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "Copiato: incolla nel gestore file"
    }
};

/// Copia il file (o la cartella) vero negli appunti di sistema, cosi' puo'
/// essere incollato o spostato direttamente dal Finder / gestore file.
fn copy_file_to_clipboard(path: &Path) -> bool {
    let display = path.display().to_string();
    #[cfg(target_os = "macos")]
    {
        let escaped = display.replace('\\', "\\\\").replace('"', "\\\"");
        Command::new("osascript")
            .arg("-e")
            .arg(format!(
                "tell application \"Finder\" to set the clipboard to (POSIX file \"{escaped}\" as alias)"
            ))
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        let quoted = display.replace('\'', "''");
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!("Set-Clipboard -Path '{quoted}'"),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        use std::io::Write;
        use std::process::Stdio;
        let uri = format!("file://{display}\n");
        match Command::new("xclip")
            .args(["-selection", "clipboard", "-t", "text/uri-list"])
            .stdin(Stdio::piped())
            .spawn()
        {
            Ok(mut child) => {
                let ok = child
                    .stdin
                    .as_mut()
                    .map(|stdin| stdin.write_all(uri.as_bytes()).is_ok())
                    .unwrap_or(false);
                let _ = child.wait();
                ok
            }
            Err(_) => false,
        }
    }
}

/// Sposta il file o la cartella nel Cestino / cestino di sistema.
fn delete_to_trash(path: &Path, _dir: bool) -> bool {
    let display = path.display().to_string();
    #[cfg(target_os = "macos")]
    {
        let escaped = display.replace('\\', "\\\\").replace('"', "\\\"");
        Command::new("osascript")
            .arg("-e")
            .arg(format!(
                "tell application \"Finder\" to delete (POSIX file \"{escaped}\" as alias)"
            ))
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(target_os = "windows")]
    {
        let quoted = display.replace('\'', "''");
        let verb = if _dir { "DeleteDirectory" } else { "DeleteFile" };
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                &format!(
                    "Add-Type -AssemblyName Microsoft.VisualBasic; \
                     [Microsoft.VisualBasic.FileIO.FileSystem]::{verb}('{quoted}', \
                     'OnlyErrorDialogs', 'SendToRecycleBin')"
                ),
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        Command::new("gio")
            .arg("trash")
            .arg(path)
            .status()
            .or_else(|_| Command::new("trash-put").arg(path).status())
            .map(|s| s.success())
            .unwrap_or(false)
    }
}

// --------------------------------------------- integrazione menu contestuale ---

const SERVICE_NAME: &str = "Apri cartella con SpaceFileMap";

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

#[cfg(target_os = "macos")]
fn service_root() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(|home| {
        PathBuf::from(home)
            .join("Library/Services")
            .join(format!("{SERVICE_NAME}.workflow"))
    })
}

#[cfg(target_os = "macos")]
fn context_menu_installed() -> bool {
    service_root()
        .map(|root| root.join("Contents/document.wflow").is_file())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn install_context_menu() -> Result<(), String> {
    let Some(root) = service_root() else {
        return Err("Variabile HOME non disponibile.".into());
    };
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?;
    let contents = root.join("Contents");
    fs::create_dir_all(&contents)
        .map_err(|e| format!("Impossibile creare la cartella dei servizi: {e}"))?;

    let info = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>NSServices</key>\n<array><dict>\n<key>NSMenuItem</key><dict><key>default</key><string>{SERVICE_NAME}</string></dict>\n<key>NSMessage</key><string>runWorkflowAsService</string>\n<key>NSRequiredContext</key><dict><key>NSApplicationIdentifier</key><string>com.apple.finder</string></dict>\n<key>NSSendFileTypes</key><array><string>public.folder</string></array>\n</dict></array>\n</dict>\n</plist>\n"
    );

    let script = format!(
        "for folder in \"$@\"; do\n  [ -d \"$folder\" ] || continue\n  \"{}\" \"$folder\" &\ndone\n",
        exe.display()
    );
    let wflow = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>AMApplicationBuild</key><string>521.1</string>\n<key>AMApplicationVersion</key><string>2.10</string>\n<key>AMDocumentVersion</key><string>2</string>\n<key>actions</key>\n<array><dict>\n<key>action</key>\n<dict>\n<key>AMAccepts</key><dict><key>Container</key><string>List</string><key>Optional</key><true/><key>Types</key><array><string>com.apple.cocoa.path</string></array></dict>\n<key>AMActionVersion</key><string>2.0.3</string>\n<key>AMApplication</key><array><string>Automator</string></array>\n<key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string>\n<key>ActionName</key><string>Run Shell Script</string>\n<key>ActionParameters</key>\n<dict>\n<key>COMMAND_STRING</key><string>{}</string>\n<key>CheckedForUserDefaultShell</key><true/>\n<key>inputMethod</key><integer>1</integer>\n<key>shell</key><string>/bin/bash</string>\n<key>source</key><string></string>\n</dict>\n<key>BundleIdentifier</key><string>com.apple.RunShellScript</string>\n<key>CFBundleVersion</key><string>2.0.3</string>\n<key>CanShowSelectedItemsWhenRun</key><false/>\n<key>CanShowWhenRun</key><true/>\n<key>Category</key><array><string>AMCategoryUtilities</string></array>\n<key>Class Name</key><string>RunShellScriptAction</string>\n<key>InputUUID</key><string>11111111-2222-3333-4444-555555555555</string>\n<key>OutputUUID</key><string>66666666-7777-8888-9999-000000000000</string>\n<key>UUID</key><string>ABCDEF12-3456-7890-ABCD-EF1234567890</string>\n<key>UnlockPlugin</key><false/>\n<key>arguments</key><dict/>\n<key>isViewVisible</key><integer>1</integer>\n<key>location</key><string>309.500000:253.000000</string>\n<key>nibPath</key><string>/System/Library/Automator/Run Shell Script.action/Contents/Resources/English.lproj/main.nib</string>\n</dict>\n<key>isViewVisible</key><integer>1</integer>\n</dict></array>\n<key>connectors</key><dict/>\n<key>workflowMetaData</key>\n<dict>\n<key>serviceApplicationBundleID</key><string>com.apple.finder</string>\n<key>serviceApplicationPath</key><string>/System/Library/CoreServices/Finder.app</string>\n<key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject.folder</string>\n<key>serviceOutputTypeIdentifier</key><string>com.apple.Automator.nothing</string>\n<key>serviceProcessesInput</key><integer>0</integer>\n<key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string>\n</dict>\n</dict>\n</plist>\n",
        xml_escape(&script)
    );

    fs::write(contents.join("Info.plist"), info)
        .map_err(|e| format!("Scrittura Info.plist non riuscita: {e}"))?;
    fs::write(contents.join("document.wflow"), wflow)
        .map_err(|e| format!("Scrittura servizio non riuscita: {e}"))?;
    let _ = Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

#[cfg(target_os = "macos")]
fn uninstall_context_menu() -> Result<(), String> {
    if let Some(root) = service_root() {
        let _ = fs::remove_dir_all(root);
    }
    let _ = Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

#[cfg(target_os = "windows")]
fn context_menu_installed() -> bool {
    Command::new("reg")
        .args(["query", r"HKCU\Software\Classes\Directory\shell\SpaceFileMap"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
fn install_context_menu() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?
        .display()
        .to_string();
    let ok = Command::new("reg")
        .args([
            "add", r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
            "/ve", "/d", SERVICE_NAME, "/f",
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        && Command::new("reg")
            .args([
                "add", r"HKCU\Software\Classes\Directory\shell\SpaceFileMap\command",
                "/ve", "/d", &format!("\"{exe}\" \"%1\""), "/f",
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if ok { Ok(()) } else { Err("Scrittura nel registro non riuscita.".into()) }
}

#[cfg(target_os = "windows")]
fn uninstall_context_menu() -> Result<(), String> {
    let _ = Command::new("reg")
        .args(["delete", r"HKCU\Software\Classes\Directory\shell\SpaceFileMap", "/f"])
        .status();
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn nautilus_script_path() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(|home| {
        PathBuf::from(home)
            .join(".local/share/nautilus/scripts")
            .join(SERVICE_NAME)
    })
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn context_menu_installed() -> bool {
    nautilus_script_path().map(|p| p.is_file()).unwrap_or(false)
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn install_context_menu() -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let Some(script) = nautilus_script_path() else {
        return Err("Variabile HOME non disponibile.".into());
    };
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?
        .display()
        .to_string();
    if let Some(parent) = script.parent() {
        fs::create_dir_all(parent)
            .map_err(|e| format!("Impossibile creare la cartella script: {e}"))?;
    }
    fs::write(&script, format!("#!/bin/sh\nexec \"{exe}\" \"$(head -n1 <<< \"$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\")\"\n"))
        .map_err(|e| format!("Scrittura script non riuscita: {e}"))?;
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Permessi script non impostati: {e}"))?;
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn uninstall_context_menu() -> Result<(), String> {
    if let Some(script) = nautilus_script_path() {
        let _ = fs::remove_file(script);
    }
    Ok(())
}

fn subtract_stats(stats: &mut Stats, other: &Stats) {
    stats.files = stats.files.saturating_sub(other.files);
    stats.dirs = stats.dirs.saturating_sub(other.dirs);
    for c in 0..7 {
        stats.by_cat[c] = stats.by_cat[c].saturating_sub(other.by_cat[c]);
    }
}

/// Rimuove il nodo indicato dall'albero aggiornando dimensioni e statistiche
/// di tutti gli antenati, cosi' la mappa resta coerente senza riscansionare.
fn remove_child(root: &mut Node, idx: &[usize]) {
    if idx.is_empty() {
        return;
    }
    let last = *idx.last().unwrap();
    let (size, stats) = {
        let mut node: Option<&Node> = Some(root);
        for &i in &idx[..idx.len() - 1] {
            let Some(n) = node else { return };
            node = n.children.get(i);
        }
        let Some(node) = node else { return };
        let Some(child) = node.children.get(last) else {
            return;
        };
        (child.size, child.stats)
    };
    let mut node = root;
    for &i in &idx[..idx.len() - 1] {
        node.size = node.size.saturating_sub(size);
        subtract_stats(&mut node.stats, &stats);
        node = &mut node.children[i];
    }
    node.size = node.size.saturating_sub(size);
    subtract_stats(&mut node.stats, &stats);
    node.children.remove(last);
}

// ------------------------------------------------------- squarified treemap ---

fn worst_ratio(row: &[f64], extra: f64, sum: f64, side: f64) -> f64 {
    let mut worst = 0.0f64;
    for &s in row.iter().chain(std::iter::once(&extra)) {
        if s <= 0.0 {
            continue;
        }
        let ratio = (s * side * side) / (sum * sum);
        worst = worst.max(ratio.max(1.0 / ratio));
    }
    worst
}

/// Layout squarified: ogni area e' proporzionale ai byte e i riquadri restano
/// il piu' possibile quadrati, cosi' la mappa resta leggibile. Le frazioni
/// vengono rinormalizzate sul rettangolo residuo a ogni riga.
fn squarify(rect: Rect, items: &[(usize, u64)]) -> Vec<(usize, Rect)> {
    let total: u64 = items.iter().map(|(_, s)| *s).sum();
    if items.is_empty() || total == 0 || rect.width() < 1.0 || rect.height() < 1.0 {
        return vec![];
    }
    let fracs: Vec<f64> = items
        .iter()
        .map(|(_, s)| *s as f64 / total as f64)
        .collect();
    let mut out = Vec::with_capacity(items.len());
    let mut rest = rect;
    let mut i = 0;
    while i < items.len() {
        let horizontal_band = rest.width() >= rest.height();
        let side = (if horizontal_band { rest.height() } else { rest.width() }) as f64;
        if side < 1.0 {
            break;
        }
        let free = (rest.width() * rest.height()) as f64;
        let remaining: f64 = fracs[i..].iter().sum();
        if remaining <= 0.0 {
            break;
        }
        // Scala da frazione a pixel quadrati dello spazio ancora libero.
        let scale = free / remaining;
        let mut row_areas: Vec<f64> = Vec::new();
        let mut row_sum = 0.0f64;
        while i + row_areas.len() < items.len() {
            let k = i + row_areas.len();
            let cand = fracs[k] * scale;
            let cand_sum = row_sum + cand;
            let better = row_areas.is_empty()
                || worst_ratio(&row_areas, cand, cand_sum, side)
                    <= worst_ratio(&row_areas, 0.0, row_sum, side);
            if better {
                row_areas.push(cand);
                row_sum = cand_sum;
            } else {
                break;
            }
        }
        let thickness = (row_sum / side) as f32;
        // Lo spessore della fila corre lungo il lato lungo, gli elementi si
        // impilano lungo il lato corto.
        let (band, tail) = if horizontal_band {
            (
                Rect::from_min_max(rest.min, Pos2::new(rest.min.x + thickness, rest.max.y)),
                Rect::from_min_max(
                    Pos2::new(rest.min.x + thickness, rest.min.y),
                    rest.max,
                ),
            )
        } else {
            (
                Rect::from_min_max(rest.min, Pos2::new(rest.max.x, rest.min.y + thickness)),
                Rect::from_min_max(
                    Pos2::new(rest.min.x, rest.min.y + thickness),
                    rest.max,
                ),
            )
        };
        let short = if horizontal_band { band.height() } else { band.width() };
        let mut offset = 0.0f32;
        for (k, &area) in row_areas.iter().enumerate() {
            let len = (area / row_sum * short as f64) as f32;
            let seg = if horizontal_band {
                Rect::from_min_max(
                    Pos2::new(band.min.x, band.min.y + offset),
                    Pos2::new(band.max.x, band.min.y + offset + len),
                )
            } else {
                Rect::from_min_max(
                    Pos2::new(band.min.x + offset, band.min.y),
                    Pos2::new(band.min.x + offset + len, band.max.y),
                )
            };
            out.push((items[i + k].0, seg));
            offset += len.max(0.0);
        }
        i += row_areas.len();
        rest = tail;
    }
    out
}

// ------------------------------------------------------------- tipografia ---

fn semi() -> FontFamily {
    FontFamily::Name("semi".into())
}

fn sb(size: f32) -> FontId {
    FontId::new(size, semi())
}

fn install_fonts(ctx: &Context) {
    let mut defs = egui::FontDefinitions::default();
    // I font sono incorporati nel binario: l'app funziona anche da sola,
    // senza la cartella assets accanto.
    let regular = include_bytes!("../assets/fonts/Inter-Regular.ttf").to_vec();
    let semibold = include_bytes!("../assets/fonts/Inter-SemiBold.ttf").to_vec();
    let mut proportional = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    defs.font_data
        .insert("app".into(), std::sync::Arc::new(egui::FontData::from_owned(regular)));
    proportional.insert(0, "app".into());
    defs.families
        .insert(FontFamily::Proportional, proportional.clone());
    defs.font_data
        .insert("app-semi".into(), std::sync::Arc::new(egui::FontData::from_owned(semibold)));
    let mut semi_list = vec!["app-semi".to_string()];
    semi_list.extend(proportional);
    defs.families.insert(semi(), semi_list);
    ctx.set_fonts(defs);
}

fn install_theme(ctx: &Context) {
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
        s.text_styles.insert(TextStyle::Body, FontId::proportional(14.0));
        s.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
        s.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
        s.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
        s.visuals.button_frame = true;
    });
}

// ------------------------------------------------------------ componente UI ---

fn logo(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let p = ui.painter();
    let radius = size * 0.28;
    p.rect_filled(rect, radius, ACCENT);
    p.circle_filled(rect.right_bottom() - Vec2::new(size * 0.18, size * 0.18), size * 0.11, ACCENT_2);
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        "S",
        FontId::new(size * 0.52, semi()),
        Color32::WHITE,
    );
}

fn accent_button(ui: &mut egui::Ui, label: &str, min_size: Vec2) -> bool {
    ui.add_enabled(
        true,
        Button::new(RichText::new(label).color(Color32::WHITE).size(13.0))
            .fill(ACCENT)
            .min_size(min_size),
    )
    .clicked()
}

fn card(ui: &mut egui::Ui, title: &str, content: impl FnOnce(&mut egui::Ui)) {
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

#[allow(clippy::too_many_arguments)]
fn item_context_menu(
    _ui: &mut egui::Ui,
    resp: &egui::Response,
    child: &Node,
    idx: &[usize],
    action: &mut Option<Action>,
    copy: &mut Option<String>,
    status: &mut Option<String>,
    delete: &mut Option<Info>,
) {
    resp.context_menu(|ui| {
        ui.style_mut().visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
        if ui.button(if child.dir { "Entra" } else { "Apri" }).clicked() {
            *action = Some(if child.dir {
                Action::Navigate(idx.to_vec())
            } else {
                Action::OpenFile(child.path.clone())
            });
            ui.close();
        }
        if ui
            .button(if child.dir { "Copia cartella" } else { "Copia file" })
            .clicked()
        {
            if copy_file_to_clipboard(&child.path) {
                *status = Some(PASTE_HINT.to_string());
            } else {
                // Ripiego: si copia almeno il percorso come testo.
                *copy = Some(child.path.display().to_string());
            }
            ui.close();
        }
        if ui.button(REVEAL_LABEL).clicked() {
            reveal_in_file_manager(&child.path);
            ui.close();
        }
        if ui.button("Copia percorso").clicked() {
            *copy = Some(child.path.display().to_string());
            ui.close();
        }
        ui.separator();
        if ui
            .button(
                RichText::new(if child.dir {
                    "Elimina cartella…"
                } else {
                    "Elimina file…"
                })
                .color(RED),
            )
            .clicked()
        {
            *delete = Some(info_for(child, 0.0, idx));
            ui.close();
        }
    });
}

fn info_for(child: &Node, pct: f32, idx: &[usize]) -> Info {
    Info {
        name: child.name.clone(),
        path: child.path.display().to_string(),
        size: child.size,
        pct,
        dir: child.dir,
        cat: child.cat,
        idx: idx.to_vec(),
    }
}

fn fit_chars(width: f32, font_size: f32) -> usize {
    (((width - 10.0) / (font_size * 0.56)).max(3.0)) as usize
}

fn tile_text(
    p: &egui::Painter,
    pos: Pos2,
    align: Align2,
    text: &str,
    font: FontId,
    color: Color32,
) {
    p.text(pos + Vec2::new(0.0, 1.0), align, text, font.clone(), Color32::from_black_alpha(130));
    p.text(pos, align, text, font, color);
}

// ------------------------------------------------------------- treemap UI ---

struct MapCtx<'a> {
    ui: &'a mut egui::Ui,
    hover: &'a mut Option<Info>,
    selected: &'a mut Option<Info>,
    action: &'a mut Option<Action>,
    copy: &'a mut Option<String>,
    status: &'a mut Option<String>,
    delete: &'a mut Option<Info>,
}

fn draw_map(ui: &mut egui::Ui, node: &Node, base: &[usize], out: &mut FrameOutput) {
    let size = ui.available_size();
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(size.x.max(120.0), size.y.max(160.0)),
        Sense::hover(),
    );
    let p = ui.painter();
    p.rect_filled(rect, 12.0f32, MAP_BG);
    p.rect_stroke(rect, 12.0f32, Stroke::new(1.0_f32, STROKE), StrokeKind::Inside);

    let items: Vec<(usize, u64)> = node
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.size > 0)
        .map(|(i, c)| (i, c.size))
        .collect();
    if items.is_empty() {
        p.text(
            rect.center(),
            Align2::CENTER_CENTER,
            "Cartella vuota oppure senza file leggibili",
            FontId::proportional(13.0),
            DIM,
        );
        return;
    }
    let mut ctx = MapCtx {
        ui,
        hover: &mut out.hover,
        selected: &mut out.selected,
        action: &mut out.action,
        copy: &mut out.copy,
        status: &mut out.status,
        delete: &mut out.delete,
    };
    let inner = rect.shrink(5.0);
    for (child_idx, seg) in squarify(inner, &items) {
        let mut path = base.to_vec();
        path.push(child_idx);
        draw_tile(&mut ctx, node, child_idx, seg.shrink(0.8), path, 0);
    }
}

struct FrameOutput {
    hover: Option<Info>,
    selected: Option<Info>,
    action: Option<Action>,
    copy: Option<String>,
    status: Option<String>,
    delete: Option<Info>,
}

#[allow(clippy::too_many_arguments)]
fn draw_tile(
    ctx: &mut MapCtx,
    parent: &Node,
    child_idx: usize,
    tile: Rect,
    path: Vec<usize>,
    depth: u32,
) {
    if depth > 6 || tile.width() < 2.0 || tile.height() < 2.0 {
        return;
    }
    let child = &parent.children[child_idx];
    let pct = if parent.size > 0 {
        child.size as f32 * 100.0 / parent.size as f32
    } else {
        0.0
    };
    let id = Id::new(("tile", &path));
    let mut color = child.cat.color();
    if depth > 0 {
        color = color.gamma_multiply((1.0 - 0.07 * depth as f32).max(0.62));
    }

    let kids: Vec<(usize, u64)> = child
        .children
        .iter()
        .enumerate()
        .filter(|(_, c)| c.size > 0)
        .map(|(i, c)| (i, c.size))
        .collect();
    let can_subdivide = child.dir
        && !kids.is_empty()
        && tile.width() >= 26.0
        && tile.height() >= 34.0;

    if can_subdivide {
        let strip_h = if tile.height() > 56.0 { 17.0 } else { 15.0 };
        let strip = Rect::from_min_max(tile.min, Pos2::new(tile.max.x, tile.min.y + strip_h));
        let content = Rect::from_min_max(
            Pos2::new(tile.min.x, tile.min.y + strip_h + 1.0),
            tile.max,
        );

        let resp = ctx.ui.interact(tile, id, Sense::click());
        ctx.ui.painter().rect_filled(tile, 3.5f32, color.gamma_multiply(0.34));
        ctx.ui.painter().rect_filled(strip, 3.5f32, color.gamma_multiply(0.95));
        if resp.hovered() {
            ctx.ui.painter().rect_stroke(
                tile,
                3.5,
                Stroke::new(1.4_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
            *ctx.hover = Some(info_for(child, pct, &path));
        }
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone().on_hover_text(format!(
                "{}\n{} · {}% della cartella\n{}",
                child.name,
                pretty_size(child.size),
                fmt_pct(pct as f64),
                child.path.display()
            ));
        }
        if resp.clicked() {
            *ctx.selected = Some(info_for(child, pct, &path));
            *ctx.action = Some(Action::Navigate(path.clone()));
        }
        item_context_menu(ctx.ui, &resp, child, &path, ctx.action, ctx.copy, ctx.status, ctx.delete);

        if strip.width() > 34.0 {
            tile_text(
                ctx.ui.painter(),
                strip.min + Vec2::new(6.0, strip_h * 0.5),
                Align2::LEFT_CENTER,
                &truncate(&child.name, fit_chars(strip.width(), 11.0)),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        for (grand_idx, seg) in squarify(content, &kids) {
            let mut sub = path.clone();
            sub.push(grand_idx);
            draw_tile(ctx, child, grand_idx, seg.shrink(0.7), sub, depth + 1);
        }
    } else {
        let resp = ctx.ui.interact(tile, id, Sense::click());
        let fill = if resp.hovered() {
            color.gamma_multiply(1.28)
        } else {
            color
        };
        ctx.ui.painter().rect_filled(tile, 3.5f32, fill);
        if resp.hovered() {
            ctx.ui.painter().rect_stroke(
                tile,
                3.5,
                Stroke::new(1.4_f32, Color32::WHITE),
                StrokeKind::Inside,
            );
            *ctx.hover = Some(info_for(child, pct, &path));
        }
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            resp.clone().on_hover_text(format!(
                "{}\n{} · {}% della cartella\n{}",
                child.name,
                pretty_size(child.size),
                fmt_pct(pct as f64),
                child.path.display()
            ));
        }
        if resp.clicked() {
            *ctx.selected = Some(info_for(child, pct, &path));
            *ctx.action = Some(if child.dir {
                Action::Navigate(path.clone())
            } else {
                Action::OpenFile(child.path.clone())
            });
        }
        item_context_menu(ctx.ui, &resp, child, &path, ctx.action, ctx.copy, ctx.status, ctx.delete);

        if tile.width() > 46.0 && tile.height() > 24.0 {
            tile_text(
                ctx.ui.painter(),
                tile.min + Vec2::new(6.0, 5.0),
                Align2::LEFT_TOP,
                &truncate(&child.name, fit_chars(tile.width(), 11.0)),
                FontId::proportional(11.0),
                Color32::WHITE,
            );
        }
        if tile.width() > 60.0 && tile.height() > 42.0 {
            tile_text(
                ctx.ui.painter(),
                tile.min + Vec2::new(6.0, 20.0),
                Align2::LEFT_TOP,
                &format!("{} · {}%", pretty_size(child.size), fmt_pct(pct as f64)),
                FontId::proportional(10.0),
                Color32::from_white_alpha(215),
            );
        }
    }
}

// -------------------------------------------------------------- viste UI ---

/// Icona cartellina dipinta (per rendere le cartelle subito riconoscibili).
fn paint_folder_icon(p: &egui::Painter, center: Pos2, color: Color32) {
    let body = Rect::from_center_size(center + Vec2::new(0.0, 1.5), Vec2::new(11.0, 7.5));
    let tab = Rect::from_center_size(center + Vec2::new(-2.5, -2.0), Vec2::new(5.0, 2.2));
    p.rect_filled(tab, 1.0f32, color);
    p.rect_filled(body, 2.0f32, color);
}

fn draw_list(ui: &mut egui::Ui, node: &Node, base: &[usize], out: &mut FrameOutput) {
    ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            // Colonne allineate a destra; la zona nome prende il resto.
            let col_pct = 52.0f32;
            let col_size = 92.0f32;
            let col_files = 58.0f32;
            let gap = 12.0f32;
            let right = width - 12.0;
            let x_pct = right;
            let x_size = right - col_pct - gap;
            let x_files = x_size - col_size - gap;
            let x_ext = x_files - col_files - gap;
            let x_name = 30.0f32;
            let name_zone = (x_ext - gap - x_name).max(60.0);

            // Intestazioni allineate con le colonne delle righe.
            let (hr, _) = ui.allocate_exact_size(Vec2::new(width, 16.0), Sense::hover());
            let p = ui.painter();
            let dim = FontId::proportional(11.0);
            p.text(
                hr.left_center() + Vec2::new(x_name, 0.0),
                Align2::LEFT_CENTER,
                "Nome",
                dim.clone(),
                DIM,
            );
            p.text(
                hr.right_center() + Vec2::new(-(width - x_ext), 0.0),
                Align2::RIGHT_CENTER,
                "Est",
                dim.clone(),
                DIM,
            );
            p.text(
                hr.right_center() + Vec2::new(-(width - x_files), 0.0),
                Align2::RIGHT_CENTER,
                "File",
                dim.clone(),
                DIM,
            );
            p.text(
                hr.right_center() + Vec2::new(-(width - x_size), 0.0),
                Align2::RIGHT_CENTER,
                "Dimensione",
                dim.clone(),
                DIM,
            );
            p.text(
                hr.right_center() + Vec2::new(-(width - x_pct), 0.0),
                Align2::RIGHT_CENTER,
                "%",
                dim,
                DIM,
            );
            ui.add_space(4.0);

            let max_size = node
                .children
                .first()
                .map(|c| c.size.max(1))
                .unwrap_or(1);
            for (i, child) in node.children.iter().enumerate() {
                let pct = if node.size > 0 {
                    child.size as f64 * 100.0 / node.size as f64
                } else {
                    0.0
                };
                let resp = ui.add_sized(
                    [width, 30.0],
                    Button::new(RichText::new(" ").size(12.0))
                        .fill(Color32::TRANSPARENT)
                        .stroke(Stroke::NONE),
                );
                let r = resp.rect;
                let p = ui.painter();

                // Barra proporzionale al peso: chi occupa di piu' si vede subito.
                let frac = child.size as f32 / max_size as f32;
                let bar_w = (name_zone * frac).max(if child.size > 0 { 2.0 } else { 0.0 });
                if bar_w > 0.0 {
                    let bar = Rect::from_min_size(
                        r.left_top() + Vec2::new(8.0, 3.0),
                        Vec2::new(bar_w, r.height() - 6.0),
                    );
                    let strength = if child.dir { 0.42 } else { 0.26 };
                    p.rect_filled(bar, 5.0f32, child.cat.color().gamma_multiply(strength));
                }

                if child.dir {
                    paint_folder_icon(
                        p,
                        r.left_center() + Vec2::new(15.0, 0.0),
                        child.cat.color().gamma_multiply(1.25),
                    );
                } else {
                    p.circle_filled(r.left_center() + Vec2::new(15.0, 0.0), 4.0, child.cat.color());
                }
                p.text(
                    r.left_center() + Vec2::new(x_name, 0.0),
                    Align2::LEFT_CENTER,
                    truncate(
                        &format!("{}{}", child.name, if child.dir { "  ›" } else { "" }),
                        fit_chars(name_zone, 12.5),
                    ),
                    if child.dir { sb(12.5) } else { FontId::proportional(12.5) },
                    TEXT,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_ext), 0.0),
                    Align2::RIGHT_CENTER,
                    if child.dir {
                        "—".to_string()
                    } else {
                        child
                            .path
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(|e| truncate(&e.to_uppercase(), 4))
                            .unwrap_or_else(|| "—".into())
                    },
                    FontId::proportional(11.0),
                    DIM,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_files), 0.0),
                    Align2::RIGHT_CENTER,
                    if child.dir {
                        pretty_count(child.stats.files)
                    } else {
                        "—".into()
                    },
                    FontId::proportional(11.0),
                    DIM,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_size), 0.0),
                    Align2::RIGHT_CENTER,
                    pretty_size(child.size),
                    FontId::proportional(12.0),
                    TEXT,
                );
                p.text(
                    r.right_center() + Vec2::new(-(width - x_pct), 0.0),
                    Align2::RIGHT_CENTER,
                    format!("{}%", fmt_pct(pct)),
                    FontId::proportional(11.5),
                    DIM,
                );
                if resp.hovered() {
                    resp.clone().on_hover_cursor(CursorIcon::PointingHand);
                    out.hover = Some(info_for(child, pct as f32, &{
                        let mut v = base.to_vec();
                        v.push(i);
                        v
                    }));
                }
                if resp.clicked() {
                    out.selected = Some(info_for(child, pct as f32, &{
                        let mut v = base.to_vec();
                        v.push(i);
                        v
                    }));
                    out.action = Some(if child.dir {
                        Action::Navigate({
                            let mut v = base.to_vec();
                            v.push(i);
                            v
                        })
                    } else {
                        Action::OpenFile(child.path.clone())
                    });
                }
                let mut action_local = out.action.take();
                let mut copy_local = out.copy.take();
                let mut status_local = out.status.take();
                let mut delete_local = out.delete.take();
                item_context_menu(ui, &resp, child, &{
                    let mut v = base.to_vec();
                    v.push(i);
                    v
                }, &mut action_local, &mut copy_local, &mut status_local, &mut delete_local);
                out.action = action_local;
                out.copy = copy_local;
                out.status = status_local;
                out.delete = delete_local;
            }
        });
}

fn indeterminate_bar(ui: &mut egui::Ui, width: f32) {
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

// --------------------------------------------------------------- pannelli ---

impl SpaceFileMap {
    fn start_scan(&mut self, path: PathBuf) {
        // Espande "~" e rende il percorso assoluto, cosi' breadcrumb,
        // Finder e copia-incolla funzionano sempre.
        let mut path = path;
        if let Some(rest) = path.display().to_string().strip_prefix("~/") {
            if let Ok(home) = std::env::var("HOME") {
                path = Path::new(&home).join(rest);
            }
        }
        path = path.canonicalize().unwrap_or(path);
        self.busy = true;
        self.error = None;
        self.scan_start = Instant::now();
        self.scan_secs = None;
        self.progress_count = 0;
        self.progress_path.clear();
        self.path_input = path.display().to_string();
        let (tx, rx): (Sender<Message>, Receiver<Message>) = mpsc::channel();
        self.receiver = Some(rx);
        thread::spawn(move || {
            let mut count = 0;
            let mut last = Instant::now() - Duration::from_millis(1000);
            let reporter = &tx;
            let mut tick = |count: usize, path: &Path| {
                if last.elapsed() >= Duration::from_millis(120) {
                    last = Instant::now();
                    let _ = reporter.send(Message::Progress(count, path.display().to_string()));
                }
            };
            let message = match scan(&path, &mut count, &mut tick) {
                Ok(mut node) if node.dir => {
                    compute_stats(&mut node);
                    Message::Done(node, count)
                }
                Ok(_) => Message::Failed("Inserisci una cartella, non un file.".into()),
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
                            Message::Done(root, count) => {
                                self.status = format!("{} elementi analizzati", count);
                                self.status_at = Some(Instant::now());
                                self.root = Some(root);
                                self.current.clear();
                                self.selected = None;
                                self.scan_secs = Some(self.scan_start.elapsed().as_secs_f64());
                            }
                            Message::Failed(e) => {
                                self.error = Some(e);
                                self.status = "Errore".into();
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
            ctx.request_repaint_after(Duration::from_millis(100));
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
                    // Larghezza finita: con INFINITY il campo spingerebbe
                    // fuori finestra i pulsanti che seguono.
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
                    if ui.add_enabled(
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
                                Button::new(
                                    RichText::new(label)
                                        .size(12.5)
                                        .color(if active { TEXT } else { DIM }),
                                )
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
                    }
                });
            });

        if let Some(root) = self.root.as_ref() {
            let node = node_at(root, &self.current);
            egui::TopBottomPanel::top("navbar")
                .frame(
                    Frame::default()
                        .fill(PANEL)
                        .inner_margin(Margin { left: 14, right: 22, top: 4, bottom: 4 }),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        if !self.current.is_empty()
                            && ui.add(
                                Button::new(RichText::new("\u{2039}  Su").size(12.5).color(TEXT))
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
                                pretty_count(node.stats.files),
                                pretty_count(node.stats.dirs.saturating_sub(1))
                            );
                            if let Some(secs) = self.scan_secs {
                                stats.push_str(&format!(" · {:.1} s", secs));
                            }
                            ui.label(RichText::new(stats).size(12.0).color(DIM));
                        });
                    });
                });
        }

        let wide = ctx.screen_rect().width() >= 980.0;
        if self.root.is_some() && wide {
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
                        if let Some(root) = self.root.as_ref() {
                            let node = node_at(root, &self.current);
                            card(ui, "COMPOSIZIONE", |ui| {
                                draw_composition(ui, node);
                            });
                            ui.add_space(10.0);
                            card(ui, "PIÙ PESANTI", |ui| {
                                draw_top_items(ui, node, &self.current, &mut out);
                            });
                            ui.add_space(10.0);
                            card(ui, "DETTAGLI", |ui| {
                                let info = self.hover.as_ref().or_else(|| out.selected.as_ref()).cloned();
                                draw_details(ui, info.as_ref(), &mut out);
                            });
                        }
                    });
                });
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
                        ui.label(
                            RichText::new(format!("v{APP_VERSION}")).size(11.0).color(DIM),
                        );
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(
                Frame::default()
                    .fill(BG)
                    .inner_margin(Margin::same(14)),
            )
            .show(ctx, |ui| {
                if let Some(message) = self.error.clone() {
                    egui::Frame::default()
                        .fill(Color32::from_rgb(44, 20, 24))
                        .corner_radius(10.0)
                        .stroke(Stroke::new(1.0_f32, Color32::from_rgba_unmultiplied(255, 107, 99, 60)))
                        .inner_margin(Margin::same(12))
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.label(
                                    RichText::new("Errore")
                                        .font(sb(12.5))
                                        .color(RED),
                                );
                                ui.label(RichText::new(message).size(12.5).color(TEXT));
                                if ui
                                    .add(Button::new(RichText::new("Chiudi").size(12.0).color(DIM)).fill(Color32::TRANSPARENT).stroke(Stroke::NONE))
                                    .clicked()
                                {
                                    self.error = None;
                                }
                            });
                        });
                    ui.add_space(10.0);
                }
                if self.root.is_some() {
                    let root = self.root.as_ref().unwrap();
                    let node = node_at(root, &self.current);
                    let mode = self.mode;
                    let current = self.current.clone();
                    if mode == View::Map {
                        draw_map(ui, node, &current, &mut out);
                    } else {
                        draw_list(ui, node, &current, &mut out);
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
                                ui.label(
                                    RichText::new("SpaceFileMap").font(sb(22.0)).color(TEXT),
                                );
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
                                // Chip centrati: larghezze misurate e righe
                                // impacchettate a mano entro la larghezza card.
                                let quick = self.quick.clone();
                                let chip_font = FontId::proportional(13.0);
                                let chip_w = |ui: &egui::Ui, t: &str| {
                                    ui.painter()
                                        .layout(t.to_string(), chip_font.clone(), TEXT, f32::INFINITY)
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
                                    let total: f32 =
                                        row.iter().map(|(_, _, w)| *w).sum::<f32>()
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
                                    RichText::new(format!("v{APP_VERSION}")).size(10.5).color(DIM),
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
                if delete_to_trash(Path::new(&req.path), req.dir) {
                    if let Some(root) = self.root.as_mut() {
                        remove_child(root, &req.idx);
                    }
                    self.selected = None;
                    self.status =
                        format!("«{}» spostato nel Cestino", truncate(&req.name, 30));
                } else {
                    self.error =
                        Some(format!("Impossibile eliminare «{}»", truncate(&req.name, 30)));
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
            && (ctx.input(|i| i.key_pressed(Key::Backspace)) || ctx.input(|i| i.key_pressed(Key::Escape)))
            && !self.current.is_empty()
        {
            self.current.pop();
        }
    }
}

// --------------------------------------------------------------- sidebar ---

fn draw_composition(ui: &mut egui::Ui, node: &Node) {
    let mut rows: Vec<(Cat, u64)> = CATS
        .iter()
        .map(|&c| (c, node.stats.by_cat[c as usize]))
        .filter(|(_, size)| *size > 0)
        .collect();
    rows.sort_unstable_by(|a, b| b.1.cmp(&a.1));
    if rows.is_empty() {
        ui.label(RichText::new("Nessun contenuto.").size(12.5).color(DIM));
        return;
    }
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 10.0), Sense::hover());
    let p = ui.painter();
    p.rect_filled(rect, 5.0f32, Color32::from_rgb(24, 33, 54));
    let total = node.size.max(1) as f32;
    let mut x = rect.left();
    for &(cat, size) in &rows {
        let w = rect.width() * (size as f32 / total);
        p.rect_filled(
            Rect::from_min_max(
                Pos2::new(x, rect.min.y),
                Pos2::new((x + w).min(rect.right()), rect.max.y),
            ),
            3.0,
            cat.color(),
        );
        x += w;
    }
    ui.add_space(10.0);
    for &(cat, size) in &rows {
        let pct = size as f64 * 100.0 / total as f64;
        ui.horizontal(|ui| {
            let (dot, _) = ui.allocate_exact_size(Vec2::new(10.0, 16.0), Sense::hover());
            ui.painter().circle_filled(dot.left_center() + Vec2::new(5.0, 0.0), 4.2, cat.color());
            ui.label(RichText::new(cat.label()).size(12.5).color(TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(RichText::new(format!("{}%", fmt_pct(pct))).size(11.5).color(DIM));
                ui.add_space(10.0);
                ui.label(
                    RichText::new(pretty_size(size))
                        .font(sb(12.0))
                        .color(TEXT),
                );
            });
        });
    }
}

fn draw_top_items(ui: &mut egui::Ui, node: &Node, base: &[usize], out: &mut FrameOutput) {
    for (i, child) in node.children.iter().take(7).enumerate() {
        let pct = if node.size > 0 {
            child.size as f32 * 100.0 / node.size as f32
        } else {
            0.0
        };
        let width = ui.available_width();
        let resp = ui.add_sized(
            [width, 26.0],
            Button::new(RichText::new(" ").size(12.0))
                .fill(Color32::TRANSPARENT)
                .stroke(Stroke::NONE),
        );
        let r = resp.rect;
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, 6.0f32, HOVER_ROW);
        }
        p.circle_filled(r.left_center() + Vec2::new(6.0, 0.0), 4.0, child.cat.color());
        p.text(
            r.left_center() + Vec2::new(18.0, 0.0),
            Align2::LEFT_CENTER,
            &truncate(&child.name, 26),
            FontId::proportional(12.0),
            TEXT,
        );
        p.text(
            r.right_center(),
            Align2::RIGHT_CENTER,
            &pretty_size(child.size),
            FontId::proportional(11.5),
            DIM,
        );
        let mut idx = base.to_vec();
        idx.push(i);
        if resp.hovered() {
            resp.clone().on_hover_cursor(CursorIcon::PointingHand);
            out.hover = Some(info_for(child, pct, &idx));
        }
        if resp.clicked() {
            out.selected = Some(info_for(child, pct, &idx));
            out.action = Some(if child.dir {
                Action::Navigate(idx.clone())
            } else {
                Action::OpenFile(child.path.clone())
            });
        }
        item_context_menu(ui, &resp, child, &idx, &mut out.action, &mut out.copy, &mut out.status, &mut out.delete);
    }
}

fn draw_details(ui: &mut egui::Ui, info: Option<&Info>, out: &mut FrameOutput) {
    let Some(info) = info else {
        ui.label(
            RichText::new("Passa il mouse sulla mappa o seleziona un elemento per vedere i dettagli.")
                .size(12.0)
                .color(DIM),
        );
        return;
    };
    let w = ui.available_width();

    // Riga 1: pallino della categoria + nome (dipinti: altezza fissa).
    let (r1, _) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::hover());
    ui.painter()
        .circle_filled(r1.left_center() + Vec2::new(6.0, 0.0), 5.0, info.cat.color());
    ui.painter().text(
        r1.left_center() + Vec2::new(18.0, 0.0),
        Align2::LEFT_CENTER,
        truncate(&info.name, fit_chars(w - 24.0, 13.0)),
        sb(13.0),
        TEXT,
    );

    // Riga 2: tipo e percentuale a sinistra, dimensione a destra.
    let (r2, _) = ui.allocate_exact_size(Vec2::new(w, 15.0), Sense::hover());
    ui.painter().text(
        r2.left_center(),
        Align2::LEFT_CENTER,
        &format!(
            "{} · {} · {}%",
            if info.dir { "Cartella" } else { "File" },
            info.cat.label().to_lowercase(),
            fmt_pct(info.pct as f64)
        ),
        FontId::proportional(11.5),
        DIM,
    );
    ui.painter().text(
        r2.right_center(),
        Align2::RIGHT_CENTER,
        pretty_size(info.size),
        sb(12.5),
        TEXT,
    );
    ui.add_space(2.0);

    // Percorso su piu' righe: il galley dice l'altezza esatta del testo.
    let galley = ui
        .painter()
        .layout(info.path.clone(), FontId::proportional(11.0), DIM, w - 2.0);
    let gh = galley.size().y;
    let (r3, _) = ui.allocate_exact_size(Vec2::new(w, gh + 1.0), Sense::hover());
    ui.painter().galley(r3.min, galley, Color32::WHITE);

    ui.add_space(8.0);

    // Pulsanti con larghezza misurata, impacchettati su piu' righe.
    let labels = [
        if info.dir { "Entra" } else { "Apri" },
        if info.dir { "Copia cartella" } else { "Copia file" },
        "Mostra",
        "Copia percorso",
    ];
    let widths: Vec<f32> = labels
        .iter()
        .map(|t| {
            ui.painter()
                .layout(
                    t.to_string(),
                    FontId::proportional(12.0),
                    TEXT,
                    f32::INFINITY,
                )
                .size()
                .x
                + 22.0
        })
        .collect();
    let mut rows: Vec<Vec<usize>> = vec![];
    let mut cur: Vec<usize> = vec![];
    let mut cur_w = 0.0f32;
    for (i, bw) in widths.iter().enumerate() {
        if cur_w + bw > w - 4.0 && !cur.is_empty() {
            rows.push(std::mem::take(&mut cur));
            cur_w = 0.0;
        }
        cur.push(i);
        cur_w += bw + 6.0;
    }
    if !cur.is_empty() {
        rows.push(cur);
    }
    let mut clicked: Option<usize> = None;
    for row in rows {
        ui.horizontal(|ui| {
            for i in row {
                let resp = ui.add(
                    Button::new(RichText::new(labels[i]).size(12.0).color(TEXT))
                        .fill(PANEL)
                        .stroke(Stroke::new(1.0_f32, STROKE))
                        .min_size(Vec2::new(widths[i], 26.0)),
                );
                if resp.clicked() {
                    clicked = Some(i);
                }
            }
        });
    }
    match clicked {
        Some(0) => {
            out.action = Some(if info.dir {
                Action::Navigate(info.idx.clone())
            } else {
                Action::OpenFile(PathBuf::from(&info.path))
            });
        }
        Some(1) => {
            if copy_file_to_clipboard(Path::new(&info.path)) {
                out.status = Some(PASTE_HINT.to_string());
            } else {
                out.copy = Some(info.path.clone());
            }
        }
        Some(2) => reveal_in_file_manager(Path::new(&info.path)),
        Some(3) => out.copy = Some(info.path.clone()),
        _ => {}
    }
}

// ------------------------------------------------------------------ main ---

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
    // `spacemap --install-menu` / `--uninstall-menu` gestiscono l'integrazione
    // nel menu contestuale anche da terminale.
    let arg = std::env::args().nth(1);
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
            .with_min_inner_size([720.0, 480.0])
            .with_icon(window_icon()),
        ..Default::default()
    };
    eframe::run_native("SpaceFileMap", options, Box::new(|cc| {
        install_fonts(&cc.egui_ctx);
        install_theme(&cc.egui_ctx);
        let mut app = SpaceFileMap::default();
        // `spacefilemap <cartella>` avvia subito l'analisi dell'argomento.
        if let Some(path) = arg {
            app.start_scan(PathBuf::from(path));
        }
        Ok(Box::new(app))
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pretty_sizes() {
        assert_eq!(pretty_size(0), "0 B");
        assert_eq!(pretty_size(1024), "1,0 KB");
    }

    #[test]
    fn pretty_counts() {
        assert_eq!(pretty_count(0), "0");
        assert_eq!(pretty_count(1234567), "1.234.567");
    }

    #[test]
    fn remove_child_updates_ancestors() {
        let file = |name: &str, size: u64| Node {
            name: name.into(),
            path: PathBuf::from(format!("/{name}")),
            size,
            dir: false,
            children: vec![],
            cat: Cat::Other,
            stats: {
                let mut s = Stats::default();
                s.by_cat[Cat::Other as usize] = size;
                s.files = 1;
                s
            },
        };
        let mut big = file("big", 70);
        big.cat = Cat::Video;
        big.stats = Stats { by_cat: [0,0,70,0,0,0,0], files: 1, dirs: 0 };
        let small = file("small", 30);
        let mut root = Node {
            name: "root".into(),
            path: PathBuf::from("/root"),
            size: 100,
            dir: true,
            children: vec![big, small],
            cat: Cat::Folder,
            stats: Stats { by_cat: [0,0,70,0,0,0,30], files: 2, dirs: 1 },
        };
        remove_child(&mut root, &[0]);
        assert_eq!(root.size, 30);
        assert_eq!(root.stats.files, 1);
        assert_eq!(root.stats.by_cat[Cat::Video as usize], 0);
        assert_eq!(root.stats.by_cat[Cat::Other as usize], 30);
        assert_eq!(root.children.len(), 1);
        assert_eq!(root.children[0].name, "small");
    }

    #[test]
    fn squarified_areas_cover_rect() {
        let mock = |size| Node {
            name: "x".into(),
            path: PathBuf::new(),
            size,
            dir: false,
            children: vec![],
            cat: Cat::Other,
            stats: Stats::default(),
        };
        let nodes = vec![mock(70), mock(20), mock(10), mock(5), mock(5)];
        let items: Vec<(usize, u64)> = nodes.iter().enumerate().map(|(i, n)| (i, n.size)).collect();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(100.0, 100.0));
        let parts = squarify(rect, &items);
        assert_eq!(parts.len(), items.len());
        let sum: f32 = parts.iter().map(|(_, r)| r.area()).sum();
        assert!((sum - rect.area()).abs() < 0.2);
        for (_, r) in &parts {
            assert!(rect.contains_rect(*r));
            assert!(r.width() > 0.0 && r.height() > 0.0);
        }
    }
}
