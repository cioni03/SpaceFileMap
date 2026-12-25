use crate::i18n::Text;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

pub const HOME_SHORTCUTS: [(&str, &str); 3] = [
    ("folders.desktop", "Desktop"),
    ("folders.documents", "Documents"),
    ("folders.downloads", "Downloads"),
];

/// Toglie il prefisso `\\?\` che `canonicalize` aggiunge su Windows: Explorer e gli
/// altri programmi non lo accettano, e i confronti con altri percorsi fallirebbero.
#[cfg(any(windows, test))]
fn strip_verbatim(path: &str) -> String {
    if let Some(share) = path.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}");
    }
    match path.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => rest.to_owned(),
        _ => path.to_owned(),
    }
}

/// Percorso assoluto senza link simbolici, nella forma accettata dal sistema.
pub fn canonical_path(path: &Path) -> std::io::Result<PathBuf> {
    let path = path.canonicalize()?;
    #[cfg(windows)]
    if let Some(text) = path.to_str() {
        return Ok(PathBuf::from(strip_verbatim(text)));
    }
    Ok(path)
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Esegue uno script fisso: il percorso arriva da una variabile d'ambiente, mai
/// dal testo del comando, perché PowerShell interpreterebbe un nome come codice.
#[cfg(windows)]
fn powershell(script: &str, path: &Path) -> Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = Command::new("powershell");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("SPACEFILEMAP_PATH", path)
        .creation_flags(CREATE_NO_WINDOW);
    command
}

/// Codifica un percorso come URI `file://` (spazi, `%`, `#`, a capo…).
#[cfg(any(all(unix, not(target_os = "macos")), all(unix, test)))]
fn file_uri(path: &Path) -> String {
    use std::{fmt::Write, os::unix::ffi::OsStrExt};
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            let _ = write!(uri, "%{byte:02X}");
        }
    }
    uri
}

/// Apre il file o la cartella con l'applicazione predefinita di sistema in background.
pub fn open_file(path: &Path) -> std::io::Result<()> {
    open::that_detached(path)
}

pub const REVEAL_KEY: &str = {
    #[cfg(target_os = "macos")]
    {
        "actions.revealMac"
    }
    #[cfg(all(not(target_os = "macos"), target_os = "windows"))]
    {
        "actions.revealWindows"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "actions.revealOther"
    }
};

/// Mostra ed evidenzia l'elemento all'interno del file manager di sistema (Finder/Explorer).
pub fn reveal_in_file_manager(path: &Path) {
    #[cfg(target_os = "macos")]
    let mut command = {
        let mut c = Command::new("open");
        c.arg("-R").arg(path);
        c
    };
    #[cfg(target_os = "windows")]
    let mut command = {
        let mut c = Command::new("explorer");
        // Explorer interpreta la riga di comando da sé: le virgolette vanno solo sul percorso.
        std::os::windows::process::CommandExt::raw_arg(
            &mut c,
            format!("/select,\"{}\"", path.display()),
        );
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

pub const PASTE_KEY: &str = {
    #[cfg(target_os = "macos")]
    {
        "actions.pasteMac"
    }
    #[cfg(all(not(target_os = "macos"), target_os = "windows"))]
    {
        "actions.pasteWindows"
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        "actions.pasteOther"
    }
};

/// Copia il file (o la cartella) vero negli appunti di sistema, cosi' puo'
/// essere incollato o spostato direttamente dal Finder / gestore file.
pub fn copy_file_to_clipboard(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    {
        // Scrive un URL file in NSPasteboard senza inviare Apple Events a Finder.
        arboard::Clipboard::new()
            .and_then(|mut clipboard| clipboard.set().file_list(&[path]))
            .is_ok()
    }
    #[cfg(target_os = "windows")]
    {
        powershell(
            "Set-Clipboard -LiteralPath $env:SPACEFILEMAP_PATH -ErrorAction Stop",
            path,
        )
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        use std::io::Write;
        use std::process::Stdio;
        let uri = format!("{}\n", file_uri(path));

        // Prova prima con wl-copy (Wayland predefinito sui Linux moderni)
        let wl_ok = match Command::new("wl-copy")
            .args(["-t", "text/uri-list"])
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
        };

        if wl_ok {
            return true;
        }

        // Fallback su xclip (X11)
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

/// Spazio totale e libero (in byte) del volume che contiene `path`.
pub fn disk_space(path: &Path) -> Option<(u64, u64)> {
    #[cfg(unix)]
    {
        let output = Command::new("df")
            .args(["-k", "-P"])
            .arg(path)
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let line = text.lines().nth(1)?;
        let fields: Vec<&str> = line.split_whitespace().collect();
        let total: u64 = fields.get(1)?.parse().ok()?;
        let free: u64 = fields.get(3)?.parse().ok()?;
        (total > 0).then_some((total.saturating_mul(1024), free.saturating_mul(1024)))
    }
    #[cfg(windows)]
    {
        let output = powershell(
            "$d=(Get-Item -LiteralPath $env:SPACEFILEMAP_PATH -Force).PSDrive; \"$($d.Used + $d.Free) $($d.Free)\"",
            path,
        )
            .output()
            .ok()?;
        let text = String::from_utf8(output.stdout).ok()?;
        let mut parts = text.split_whitespace();
        let total: u64 = parts.next()?.parse().ok()?;
        let free: u64 = parts.next()?.parse().ok()?;
        (total > 0).then_some((total, free))
    }
}

/// Volume mostrato nella schermata iniziale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Disk {
    pub name: String,
    pub path: PathBuf,
    pub total: u64,
    pub free: u64,
}

/// Volumi in cui ha senso cercare spazio, dall'output di `mount` su macOS.
#[cfg(any(target_os = "macos", test))]
fn parse_macos_mounts(text: &str) -> Vec<PathBuf> {
    text.lines()
        .filter_map(|line| {
            let start = line.find(" on /")? + 4;
            let end = line.rfind(" (")?;
            let path = line.get(start..end)?;
            let options: Vec<&str> = line[end + 2..].trim_end_matches(')').split(", ").collect();
            // Un volume Apple in sola lettura è quasi sempre l'immagine di un installer;
            // un disco NTFS esterno invece lo è sempre e va mostrato.
            let image = options.contains(&"read-only")
                && matches!(options.first(), Some(&("apfs" | "hfs")));
            let volume = path.starts_with("/Volumes/") && !options.contains(&"nobrowse") && !image;
            (path == "/" || volume).then(|| PathBuf::from(path))
        })
        .collect()
}

/// Volumi in cui ha senso cercare spazio, da `/proc/mounts` su Linux.
#[cfg(any(all(unix, not(target_os = "macos")), test))]
fn parse_linux_mounts(text: &str) -> Vec<PathBuf> {
    const SYSTEM: [&str; 6] = ["/boot", "/snap", "/var", "/etc", "/usr", "/efi"];
    const NETWORK: [&str; 5] = ["nfs", "nfs4", "cifs", "smb3", "fuse.sshfs"];
    let mut mounts: Vec<(&str, PathBuf)> = text
        .lines()
        .filter_map(|line| {
            let mut fields = line.split(' ');
            let (device, path, kind) = (fields.next()?, fields.next()?, fields.next()?);
            // Il kernel scrive spazi e simili in ottale.
            let path = path
                .replace("\\040", " ")
                .replace("\\011", "\t")
                .replace("\\012", "\n")
                .replace("\\134", "\\");
            let path = PathBuf::from(path);
            let real = (device.starts_with("/dev/") && !device.starts_with("/dev/loop"))
                || NETWORK.contains(&kind);
            let system = SYSTEM.iter().any(|dir| path.starts_with(dir));
            (path == Path::new("/") || (real && !system)).then_some((device, path))
        })
        .collect();
    // Lo stesso dispositivo può comparire più volte (sottovolumi, bind mount).
    mounts.sort_by_key(|(_, path)| path.components().count());
    let mut devices = std::collections::HashSet::new();
    mounts.retain(|(device, _)| devices.insert(*device));
    mounts.into_iter().map(|(_, path)| path).collect()
}

/// Righe `percorso<TAB>etichetta<TAB>totale<TAB>libero` prodotte su Windows.
#[cfg(any(windows, test))]
fn parse_windows_drives(text: &str) -> Vec<Disk> {
    text.lines()
        .filter_map(|line| {
            let mut fields = line.trim_end_matches('\r').split('\t');
            let (root, label) = (fields.next()?, fields.next()?);
            let total: u64 = fields.next()?.parse().ok()?;
            let free: u64 = fields.next()?.parse().ok()?;
            let letter = root.trim_end_matches('\\');
            Some(Disk {
                name: if label.is_empty() {
                    letter.to_owned()
                } else {
                    format!("{label} ({letter})")
                },
                path: root.into(),
                total,
                free,
            })
            .filter(|disk| disk.total > 0)
        })
        .collect()
}

#[cfg(unix)]
fn disk_name(path: &Path) -> String {
    // Su macOS il disco di avvio compare in /Volumes come link a "/".
    #[cfg(target_os = "macos")]
    if path == Path::new("/") {
        let startup = std::fs::read_dir("/Volumes")
            .into_iter()
            .flatten()
            .flatten()
            .find(|entry| std::fs::read_link(entry.path()).is_ok_and(|to| to == path));
        if let Some(entry) = startup {
            return entry.file_name().to_string_lossy().into_owned();
        }
    }
    path.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.display().to_string())
}

/// Dischi collegati con spazio totale e libero. Può richiedere qualche secondo.
pub fn disks() -> Vec<Disk> {
    #[cfg(unix)]
    {
        #[cfg(target_os = "macos")]
        let paths = Command::new("/sbin/mount")
            .output()
            .map(|output| parse_macos_mounts(&String::from_utf8_lossy(&output.stdout)))
            .unwrap_or_default();
        #[cfg(not(target_os = "macos"))]
        let paths = std::fs::read("/proc/mounts")
            .map(|text| parse_linux_mounts(&String::from_utf8_lossy(&text)))
            .unwrap_or_default();

        // Un disco di rete irraggiungibile può bloccare `df`: non deve nascondere gli altri.
        let (tx, rx) = std::sync::mpsc::channel();
        for (i, path) in paths.into_iter().enumerate() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let disk = disk_space(&path).map(|(total, free)| Disk {
                    name: disk_name(&path),
                    path,
                    total,
                    free,
                });
                let _ = tx.send((i, disk));
            });
        }
        drop(tx);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        let mut found = Vec::new();
        while let Ok((i, disk)) =
            rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
        {
            found.extend(disk.map(|disk| (i, disk)));
        }
        found.sort_by_key(|(i, _)| *i);
        found.into_iter().map(|(_, disk)| disk).collect()
    }
    #[cfg(windows)]
    {
        let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8; \
            [IO.DriveInfo]::GetDrives() | Where-Object { $_.IsReady } | ForEach-Object { \
            \"$($_.Name)`t$($_.VolumeLabel)`t$($_.TotalSize)`t$($_.AvailableFreeSpace)\" }";
        powershell(script, Path::new("."))
            .output()
            .map(|output| {
                let text = String::from_utf8_lossy(&output.stdout);
                parse_windows_drives(text.trim_start_matches('\u{feff}'))
            })
            .unwrap_or_default()
    }
}

/// Cartelle di sistema o personali la cui eliminazione può danneggiare il sistema.
pub fn is_protected_path(path: &Path) -> bool {
    if path.parent().is_none() {
        return true;
    }
    if home_dir().is_some_and(|home| path == home) {
        return true;
    }
    #[cfg(unix)]
    {
        const SYSTEM: [&str; 18] = [
            "/System",
            "/Library",
            "/usr",
            "/bin",
            "/sbin",
            "/etc",
            "/var",
            "/opt",
            "/Applications",
            "/Users",
            "/private",
            "/boot",
            "/lib",
            "/lib64",
            "/dev",
            "/proc",
            "/sys",
            "/home",
        ];
        SYSTEM.iter().any(|dir| path == Path::new(dir))
    }
    #[cfg(windows)]
    {
        let lower = path.to_string_lossy().to_lowercase();
        let depth = path.components().count();
        depth <= 2
            || lower.contains("\\windows") && depth <= 3
            || lower.contains("\\program files") && depth <= 3
    }
}

/// Apre le impostazioni di privacy di macOS (Accesso completo al disco).
#[cfg(target_os = "macos")]
pub fn open_privacy_settings() {
    let _ = Command::new("open")
        .arg("x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles")
        .spawn();
}

/// Sposta il file o la cartella nel Cestino di sistema tramite API native (Cocoa, Win32 COM, FreeDesktop).
pub fn delete_to_trash(path: &Path) -> Result<(), String> {
    #[allow(unused_mut)]
    let mut context = trash::TrashContext::new();
    // Il metodo predefinito comanda Finder e fallisce senza il permesso Automazione.
    #[cfg(target_os = "macos")]
    {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        context.set_delete_method(DeleteMethod::NsFileManager);
    }
    context.delete(path).map_err(|error| match error {
        trash::Error::Unknown { description } => description,
        error => error.to_string(),
    })
}

// --------------------------------------------- integrazione menu contestuale ---

// Keep the existing OS registration name so previously installed entries are still found.
#[cfg_attr(windows, allow(dead_code))]
pub const SERVICE_NAME: &str = "Apri cartella con SpaceFileMap";

#[cfg(target_os = "macos")]
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(target_os = "macos")]
fn service_root() -> Option<std::path::PathBuf> {
    std::env::var("HOME").ok().map(|home| {
        std::path::PathBuf::from(home)
            .join("Library/Services")
            .join(format!("{SERVICE_NAME}.workflow"))
    })
}

#[cfg(target_os = "macos")]
pub fn context_menu_installed() -> bool {
    service_root()
        .map(|root| root.join("Contents/document.wflow").is_file())
        .unwrap_or(false)
}

#[cfg(target_os = "macos")]
fn finder_service_script(exe: &Path) -> Result<String, Text> {
    let quote = |path: &Path| {
        path.to_str()
            .map(|path| format!("'{}'", path.replace('\'', "'\\''")))
            .ok_or_else(|| Text::from("integration.invalidPath"))
    };
    let bundle = exe.parent().and_then(|parent| {
        let contents = parent.parent()?;
        let app = contents.parent()?;
        (parent.ends_with("MacOS")
            && contents.ends_with("Contents")
            && app.extension().is_some_and(|ext| ext == "app"))
        .then_some(app)
    });
    // Non sondare la cartella da Automator: l'accesso spetta all'app.
    // -n consegna --args anche quando una finestra di SpaceFileMap è già aperta.
    let script = match bundle {
        Some(app) => format!("/usr/bin/open -n -a {} --args \"$folder\"", quote(app)?),
        None => format!("{} \"$folder\" &", quote(exe)?),
    };
    Ok(format!("for folder in \"$@\"; do\n  {script}\ndone\n"))
}

#[cfg(target_os = "macos")]
pub fn install_context_menu(label: &str) -> Result<(), Text> {
    let Some(root) = service_root() else {
        return Err("integration.noHome".into());
    };
    let exe =
        std::env::current_exe().map_err(|e| Text::value("integration.appPathError", "error", e))?;
    let contents = root.join("Contents");
    std::fs::create_dir_all(&contents)
        .map_err(|e| Text::value("integration.serviceDirError", "error", e))?;

    let info = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>NSServices</key>\n<array><dict>\n<key>NSMenuItem</key><dict><key>default</key><string>{}</string></dict>\n<key>NSMessage</key><string>runWorkflowAsService</string>\n<key>NSRequiredContext</key><dict><key>NSApplicationIdentifier</key><string>com.apple.finder</string></dict>\n<key>NSSendFileTypes</key><array><string>public.folder</string></array>\n</dict></array>\n</dict>\n</plist>\n",
        xml_escape(label)
    );

    let script = finder_service_script(&exe)?;
    let wflow = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>AMApplicationBuild</key><string>521.1</string>\n<key>AMApplicationVersion</key><string>2.10</string>\n<key>AMDocumentVersion</key><string>2</string>\n<key>actions</key>\n<array><dict>\n<key>action</key>\n<dict>\n<key>AMAccepts</key><dict><key>Container</key><string>List</string><key>Optional</key><true/><key>Types</key><array><string>com.apple.cocoa.path</string></array></dict>\n<key>AMActionVersion</key><string>2.0.3</string>\n<key>AMApplication</key><array><string>Automator</string></array>\n<key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string>\n<key>ActionName</key><string>Run Shell Script</string>\n<key>ActionParameters</key>\n<dict>\n<key>COMMAND_STRING</key><string>{}</string>\n<key>CheckedForUserDefaultShell</key><true/>\n<key>inputMethod</key><integer>1</integer>\n<key>shell</key><string>/bin/bash</string>\n<key>source</key><string></string>\n</dict>\n<key>BundleIdentifier</key><string>com.apple.RunShellScript</string>\n<key>CFBundleVersion</key><string>2.0.3</string>\n<key>CanShowSelectedItemsWhenRun</key><false/>\n<key>CanShowWhenRun</key><true/>\n<key>Category</key><array><string>AMCategoryUtilities</string></array>\n<key>Class Name</key><string>RunShellScriptAction</string>\n<key>InputUUID</key><string>11111111-2222-3333-4444-555555555555</string>\n<key>OutputUUID</key><string>66666666-7777-8888-9999-000000000000</string>\n<key>UUID</key><string>ABCDEF12-3456-7890-ABCD-EF1234567890</string>\n<key>UnlockPlugin</key><false/>\n<key>arguments</key><dict/>\n<key>isViewVisible</key><integer>1</integer>\n<key>location</key><string>309.500000:253.000000</string>\n<key>nibPath</key><string>/System/Library/Automator/Run Shell Script.action/Contents/Resources/English.lproj/main.nib</string>\n</dict>\n<key>isViewVisible</key><integer>1</integer>\n</dict></array>\n<key>connectors</key><dict/>\n<key>workflowMetaData</key>\n<dict>\n<key>serviceApplicationBundleID</key><string>com.apple.finder</string>\n<key>serviceApplicationPath</key><string>/System/Library/CoreServices/Finder.app</string>\n<key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject.folder</string>\n<key>serviceOutputTypeIdentifier</key><string>com.apple.Automator.nothing</string>\n<key>serviceProcessesInput</key><integer>0</integer>\n<key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string>\n</dict>\n</dict>\n</plist>\n",
        xml_escape(&script)
    );

    std::fs::write(contents.join("Info.plist"), info)
        .map_err(|e| Text::value("integration.plistError", "error", e))?;
    std::fs::write(contents.join("document.wflow"), wflow)
        .map_err(|e| Text::value("integration.serviceError", "error", e))?;
    let _ = Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn uninstall_context_menu() -> Result<(), Text> {
    if let Some(root) = service_root() {
        let _ = std::fs::remove_dir_all(root);
    }
    let _ = Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn context_menu_installed() -> bool {
    Command::new("reg")
        .args([
            r"query",
            r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
        ])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

#[cfg(target_os = "windows")]
pub fn install_context_menu(label: &str) -> Result<(), Text> {
    let exe = std::env::current_exe()
        .map_err(|e| Text::value("integration.appPathError", "error", e))?
        .display()
        .to_string();
    let ok = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
            "/ve",
            "/d",
            label,
            "/f",
        ])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
        && Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Classes\Directory\shell\SpaceFileMap\command",
                "/ve",
                "/d",
                &format!("\"{exe}\" \"%1\""),
                "/f",
            ])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
    if ok {
        Ok(())
    } else {
        Err("integration.registryError".into())
    }
}

#[cfg(target_os = "windows")]
pub fn uninstall_context_menu() -> Result<(), Text> {
    let _ = Command::new("reg")
        .args([
            "delete",
            r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
            "/f",
        ])
        .status();
    Ok(())
}

/// Script per Nautilus in sintassi POSIX: `sh` può essere `dash`, senza `<<<`.
#[cfg(any(all(unix, not(target_os = "macos")), all(unix, test)))]
fn nautilus_script(exe: &str) -> String {
    let exe = exe.replace('\'', "'\\''");
    format!(
        "#!/bin/sh\nfolder=$(printf '%s\\n' \"$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\" | head -n 1)\nexec '{exe}' \"$folder\"\n"
    )
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
fn nautilus_script_path() -> Option<std::path::PathBuf> {
    std::env::var("HOME").ok().map(|home| {
        std::path::PathBuf::from(home)
            .join(".local/share/nautilus/scripts")
            .join(SERVICE_NAME)
    })
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub fn context_menu_installed() -> bool {
    nautilus_script_path().map(|p| p.is_file()).unwrap_or(false)
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub fn install_context_menu(_label: &str) -> Result<(), Text> {
    use std::os::unix::fs::PermissionsExt;
    let Some(script) = nautilus_script_path() else {
        return Err("integration.noHome".into());
    };
    // In un AppImage l'eseguibile sta in un mount temporaneo: serve il file originale.
    let exe = match std::env::var_os("APPIMAGE").filter(|_| std::env::var_os("APPDIR").is_some()) {
        Some(image) => PathBuf::from(image),
        None => std::env::current_exe()
            .map_err(|e| Text::value("integration.appPathError", "error", e))?,
    };
    let exe = exe
        .to_str()
        .ok_or_else(|| Text::from("integration.invalidPath"))?;
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| Text::value("integration.scriptDirError", "error", e))?;
    }
    std::fs::write(&script, nautilus_script(exe))
        .map_err(|e| Text::value("integration.scriptError", "error", e))?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| Text::value("integration.permissionsError", "error", e))?;
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub fn uninstall_context_menu() -> Result<(), Text> {
    if let Some(script) = nautilus_script_path() {
        let _ = std::fs::remove_file(script);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macos_volumes_exclude_system_mounts_and_disk_images() {
        let text = "\
/dev/disk3s1s1 on / (apfs, sealed, local, read-only, journaled)
devfs on /dev (devfs, local, nobrowse)
/dev/disk3s5 on /System/Volumes/Data (apfs, local, journaled, nobrowse)
/dev/disk3s3 on /Volumes/Recovery (apfs, local, journaled, nobrowse)
/dev/disk8s1 on /Volumes/Installer 1.0 (apfs, local, nodev, read-only, quarantine)
/dev/disk6s1 on /Volumes/Foto (2024) (exfat, local, nodev, nosuid, noowners)
/dev/disk7s1 on /Volumes/Windows (ntfs, local, read-only, noowners)
//u@nas/dati on /Volumes/dati (smbfs, nodev, nosuid, mounted by u)
";
        let expected = [
            "/",
            "/Volumes/Foto (2024)",
            "/Volumes/Windows",
            "/Volumes/dati",
        ];
        assert_eq!(parse_macos_mounts(text), expected.map(PathBuf::from));
    }

    #[test]
    fn linux_volumes_exclude_system_mounts_and_repeated_devices() {
        let text = r"proc /proc proc rw 0 0
/dev/nvme0n1p2 /home btrfs rw,subvol=/home 0 0
/dev/nvme0n1p2 / btrfs rw,subvol=/ 0 0
/dev/nvme0n1p1 /boot/efi vfat rw 0 0
/dev/loop3 /snap/core/1 squashfs ro 0 0
/dev/sda1 /media/u/Disco\040esterno ext4 rw 0 0
nas:/dati /mnt/dati nfs4 rw 0 0
tmpfs /run tmpfs rw 0 0
";
        let expected = ["/", "/mnt/dati", "/media/u/Disco esterno"];
        assert_eq!(parse_linux_mounts(text), expected.map(PathBuf::from));
    }

    #[test]
    fn windows_drives_show_label_and_letter() {
        let text = "C:\\\tSistema\t1000\t250\r\nD:\\\t\t500\t100\r\nE:\\\tVuoto\t0\t0\r\n";
        let drives = parse_windows_drives(text);
        let names: Vec<_> = drives.iter().map(|disk| disk.name.as_str()).collect();
        assert_eq!(names, ["Sistema (C:)", "D:"]);
        assert_eq!(drives[0].path, PathBuf::from("C:\\"));
        assert_eq!((drives[0].total, drives[0].free), (1000, 250));
    }

    #[cfg(unix)]
    #[test]
    fn startup_disk_is_listed_with_its_space() {
        let disks = disks();
        let root = disks.iter().find(|disk| disk.path == Path::new("/"));
        let root = root.expect("disco di avvio");
        assert!(!root.name.is_empty() && root.total > 0 && root.free <= root.total);
    }

    #[test]
    fn test_reveal_label_non_empty() {
        let label = crate::i18n::Language::En.t(REVEAL_KEY);
        assert!(!label.is_empty() && label != REVEAL_KEY);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn finder_service_launches_bundle_without_probing_selected_folder() {
        let exe = Path::new("/Applications/Sam's SpaceFileMap.app/Contents/MacOS/SpaceFileMap");
        let script = finder_service_script(exe).unwrap();
        assert_eq!(
            script,
            "for folder in \"$@\"; do\n  /usr/bin/open -n -a '/Applications/Sam'\\''s SpaceFileMap.app' --args \"$folder\"\ndone\n"
        );
    }

    #[test]
    fn verbatim_prefix_is_removed_only_from_ordinary_paths() {
        for (input, expected) in [
            (r"\\?\C:\Users\me", r"C:\Users\me"),
            (r"\\?\UNC\host\share\dir", r"\\host\share\dir"),
            (r"\\?\Volume{1}\dir", r"\\?\Volume{1}\dir"),
            (r"C:\dir", r"C:\dir"),
        ] {
            assert_eq!(strip_verbatim(input), expected);
        }
    }

    #[cfg(unix)]
    #[test]
    fn file_uris_escape_reserved_characters() {
        assert_eq!(
            file_uri(Path::new("/a b/50%#\n.txt")),
            "file:///a%20b/50%25%23%0A.txt"
        );
    }

    #[cfg(unix)]
    #[test]
    fn nautilus_script_runs_in_a_posix_shell() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("it's $HOME app");
        std::fs::write(&exe, "#!/bin/sh\nprintf '%s' \"$1\"\n").unwrap();
        std::fs::set_permissions(&exe, std::fs::Permissions::from_mode(0o755)).unwrap();
        let script = dir.path().join("script");
        std::fs::write(&script, nautilus_script(exe.to_str().unwrap())).unwrap();
        let shell = if Path::new("/bin/dash").exists() {
            "/bin/dash"
        } else {
            "/bin/sh"
        };
        let output = Command::new(shell)
            .arg(&script)
            .env(
                "NAUTILUS_SCRIPT_SELECTED_FILE_PATHS",
                "/tmp/first dir\n/tmp/second\n",
            )
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(output.stdout, b"/tmp/first dir");
    }

    #[test]
    fn test_delete_to_trash() {
        let temp_file = std::env::temp_dir().join("spacefilemap_test_trash_file.tmp");
        std::fs::write(&temp_file, b"test trash content").unwrap();
        assert!(temp_file.exists());
        delete_to_trash(&temp_file).unwrap();
        assert!(!temp_file.exists());
    }
}
