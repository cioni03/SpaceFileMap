use std::{path::Path, process::Command};

pub const HOME_SHORTCUTS: [(&str, &str); 3] = [
    ("Scrivania", "Desktop"),
    ("Documenti", "Documents"),
    ("Download", "Downloads"),
];

/// Apre il file o la cartella con l'applicazione predefinita di sistema in background.
pub fn open_file(path: &Path) -> std::io::Result<()> {
    open::that_detached(path)
}

pub const REVEAL_LABEL: &str = {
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

pub const PASTE_HINT: &str = {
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
        // Usa -LiteralPath per evitare problemi con parentesi quadre e caratteri speciali.
        Command::new("powershell")
            .args([
                "-NoProfile",
                "-Command",
                "param($p) Set-Clipboard -LiteralPath $p",
                "-p",
            ])
            .arg(path)
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
    {
        use std::io::Write;
        use std::process::Stdio;
        let display = path.display().to_string();
        let uri = format!("file://{display}\n");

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

/// Sposta il file o la cartella nel Cestino di sistema tramite API native (Cocoa, Win32 COM, FreeDesktop).
pub fn delete_to_trash(path: &Path) -> bool {
    trash::delete(path).is_ok()
}

// --------------------------------------------- integrazione menu contestuale ---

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
fn finder_service_script(exe: &Path) -> Result<String, String> {
    let quote = |path: &Path| {
        path.to_str()
            .map(|path| format!("'{}'", path.replace('\'', "'\\''")))
            .ok_or_else(|| "Percorso dell'app non valido.".to_owned())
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
pub fn install_context_menu() -> Result<(), String> {
    let Some(root) = service_root() else {
        return Err("Variabile HOME non disponibile.".into());
    };
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?;
    let contents = root.join("Contents");
    std::fs::create_dir_all(&contents)
        .map_err(|e| format!("Impossibile creare la cartella dei servizi: {e}"))?;

    let info = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>NSServices</key>\n<array><dict>\n<key>NSMenuItem</key><dict><key>default</key><string>{SERVICE_NAME}</string></dict>\n<key>NSMessage</key><string>runWorkflowAsService</string>\n<key>NSRequiredContext</key><dict><key>NSApplicationIdentifier</key><string>com.apple.finder</string></dict>\n<key>NSSendFileTypes</key><array><string>public.folder</string></array>\n</dict></array>\n</dict>\n</plist>\n"
    );

    let script = finder_service_script(&exe)?;
    let wflow = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n<plist version=\"1.0\">\n<dict>\n<key>AMApplicationBuild</key><string>521.1</string>\n<key>AMApplicationVersion</key><string>2.10</string>\n<key>AMDocumentVersion</key><string>2</string>\n<key>actions</key>\n<array><dict>\n<key>action</key>\n<dict>\n<key>AMAccepts</key><dict><key>Container</key><string>List</string><key>Optional</key><true/><key>Types</key><array><string>com.apple.cocoa.path</string></array></dict>\n<key>AMActionVersion</key><string>2.0.3</string>\n<key>AMApplication</key><array><string>Automator</string></array>\n<key>ActionBundlePath</key><string>/System/Library/Automator/Run Shell Script.action</string>\n<key>ActionName</key><string>Run Shell Script</string>\n<key>ActionParameters</key>\n<dict>\n<key>COMMAND_STRING</key><string>{}</string>\n<key>CheckedForUserDefaultShell</key><true/>\n<key>inputMethod</key><integer>1</integer>\n<key>shell</key><string>/bin/bash</string>\n<key>source</key><string></string>\n</dict>\n<key>BundleIdentifier</key><string>com.apple.RunShellScript</string>\n<key>CFBundleVersion</key><string>2.0.3</string>\n<key>CanShowSelectedItemsWhenRun</key><false/>\n<key>CanShowWhenRun</key><true/>\n<key>Category</key><array><string>AMCategoryUtilities</string></array>\n<key>Class Name</key><string>RunShellScriptAction</string>\n<key>InputUUID</key><string>11111111-2222-3333-4444-555555555555</string>\n<key>OutputUUID</key><string>66666666-7777-8888-9999-000000000000</string>\n<key>UUID</key><string>ABCDEF12-3456-7890-ABCD-EF1234567890</string>\n<key>UnlockPlugin</key><false/>\n<key>arguments</key><dict/>\n<key>isViewVisible</key><integer>1</integer>\n<key>location</key><string>309.500000:253.000000</string>\n<key>nibPath</key><string>/System/Library/Automator/Run Shell Script.action/Contents/Resources/English.lproj/main.nib</string>\n</dict>\n<key>isViewVisible</key><integer>1</integer>\n</dict></array>\n<key>connectors</key><dict/>\n<key>workflowMetaData</key>\n<dict>\n<key>serviceApplicationBundleID</key><string>com.apple.finder</string>\n<key>serviceApplicationPath</key><string>/System/Library/CoreServices/Finder.app</string>\n<key>serviceInputTypeIdentifier</key><string>com.apple.Automator.fileSystemObject.folder</string>\n<key>serviceOutputTypeIdentifier</key><string>com.apple.Automator.nothing</string>\n<key>serviceProcessesInput</key><integer>0</integer>\n<key>workflowTypeIdentifier</key><string>com.apple.Automator.servicesMenu</string>\n</dict>\n</dict>\n</plist>\n",
        xml_escape(&script)
    );

    std::fs::write(contents.join("Info.plist"), info)
        .map_err(|e| format!("Scrittura Info.plist non riuscita: {e}"))?;
    std::fs::write(contents.join("document.wflow"), wflow)
        .map_err(|e| format!("Scrittura servizio non riuscita: {e}"))?;
    let _ = Command::new("/System/Library/CoreServices/pbs")
        .arg("-update")
        .status();
    Ok(())
}

#[cfg(target_os = "macos")]
pub fn uninstall_context_menu() -> Result<(), String> {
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
pub fn install_context_menu() -> Result<(), String> {
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?
        .display()
        .to_string();
    let ok = Command::new("reg")
        .args([
            "add",
            r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
            "/ve",
            "/d",
            SERVICE_NAME,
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
        Err("Scrittura nel registro non riuscita.".into())
    }
}

#[cfg(target_os = "windows")]
pub fn uninstall_context_menu() -> Result<(), String> {
    let _ = Command::new("reg")
        .args([
            "delete",
            r"HKCU\Software\Classes\Directory\shell\SpaceFileMap",
            "/f",
        ])
        .status();
    Ok(())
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
pub fn install_context_menu() -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let Some(script) = nautilus_script_path() else {
        return Err("Variabile HOME non disponibile.".into());
    };
    let exe = std::env::current_exe()
        .map_err(|e| format!("Impossibile determinare il percorso dell'app: {e}"))?
        .display()
        .to_string();
    if let Some(parent) = script.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Impossibile creare la cartella script: {e}"))?;
    }
    std::fs::write(
        &script,
        format!(
            "#!/bin/sh\nexec \"{exe}\" \"$(head -n1 <<< \"$NAUTILUS_SCRIPT_SELECTED_FILE_PATHS\")\"\n"
        ),
    )
    .map_err(|e| format!("Scrittura script non riuscita: {e}"))?;
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
        .map_err(|e| format!("Permessi script non impostati: {e}"))?;
    Ok(())
}

#[cfg(all(not(target_os = "macos"), not(target_os = "windows")))]
pub fn uninstall_context_menu() -> Result<(), String> {
    if let Some(script) = nautilus_script_path() {
        let _ = std::fs::remove_file(script);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_reveal_label_non_empty() {
        assert!(!REVEAL_LABEL.is_empty());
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
    fn test_delete_to_trash() {
        let temp_file = std::env::temp_dir().join("spacefilemap_test_trash_file.tmp");
        std::fs::write(&temp_file, b"test trash content").unwrap();
        assert!(temp_file.exists());
        let res = delete_to_trash(&temp_file);
        assert!(res);
        assert!(!temp_file.exists());
    }
}
