use std::{fs, io, path::Path};
use tempfile::TempDir;

// Both paths are on the same filesystem. The stage already holds a link to the
// old inode, so renaming the new one over it never leaves the install path empty.
fn replace(
    target: &Path,
    stage: TempDir,
    launch: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    let backup = stage.path().join("previous.AppImage");
    fs::rename(stage.path().join("next.AppImage"), target)?;
    if let Err(error) = launch(target) {
        if let Err(rollback) = fs::rename(&backup, target) {
            let kept = stage.keep().join("previous.AppImage");
            return Err(io::Error::other(format!(
                "{error}; ripristino non riuscito: {rollback}. Copia precedente: {}",
                kept.display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
mod linux {
    use super::*;
    use crate::updater::{agent, parse_digest, verify_download, Update};
    use std::{
        env,
        fs::File,
        io::{Read, Seek},
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::PathBuf,
        process::{Child, Command},
        sync::Arc,
        thread,
        time::Duration,
    };

    const INVALID_IMAGE: &str = "Il file non è un AppImage x86_64 di tipo 2";

    fn image_header(file: &mut File) -> io::Result<()> {
        let mut header = [0; 20];
        file.rewind()?;
        file.read_exact(&mut header)?;
        // ELF64 little-endian, AppImage type 2, EM_X86_64.
        if &header[..6] != b"\x7fELF\x02\x01"
            || &header[8..11] != b"AI\x02"
            || header[18..20] != [62, 0]
        {
            return Err(io::Error::new(io::ErrorKind::InvalidData, INVALID_IMAGE));
        }
        Ok(())
    }

    #[derive(Clone)]
    pub struct Target {
        path: PathBuf,
        original: Arc<File>,
    }

    impl Target {
        pub fn running_appimage() -> Option<Self> {
            let mount = PathBuf::from(env::var_os("APPDIR")?).canonicalize().ok()?;
            let exe = env::current_exe().ok()?;
            if exe != mount.join("usr/bin/spacefilemap") {
                return None;
            }
            let path = PathBuf::from(env::var_os("APPIMAGE")?);
            if !path.is_absolute() || !path.symlink_metadata().ok()?.is_file() {
                return None;
            }
            let path = path.canonicalize().ok()?;
            let mut original = File::open(&path).ok()?;
            image_header(&mut original).ok()?;
            Some(Self {
                path,
                original: Arc::new(original),
            })
        }

        fn check_identity(&self) -> io::Result<fs::Metadata> {
            let original = self.original.metadata()?;
            let current = fs::symlink_metadata(&self.path)?;
            if !current.is_file()
                || (current.dev(), current.ino()) != (original.dev(), original.ino())
            {
                return Err(io::Error::other("L’AppImage in uso è cambiata"));
            }
            Ok(current)
        }
    }

    pub struct Prepared {
        target: Target,
        stage: TempDir,
    }

    impl Update {
        pub fn digest_available(&self) -> bool {
            self.asset
                .digest
                .as_deref()
                .and_then(parse_digest)
                .is_some()
        }

        pub fn prepare(&self, target: Target) -> Result<Prepared, String> {
            self.prepare_inner(target).map_err(|e| e.to_string())
        }

        fn prepare_inner(&self, target: Target) -> Result<Prepared, Box<dyn std::error::Error>> {
            let digest = self
                .asset
                .digest
                .as_deref()
                .and_then(parse_digest)
                .ok_or("SHA-256 non disponibile")?;
            let metadata = target.check_identity()?;
            let parent = target
                .path
                .parent()
                .ok_or("Percorso dell’AppImage non valido")?;
            let stage = tempfile::Builder::new()
                .prefix(".spacefilemap-update-")
                .tempdir_in(parent)?;
            let uid = stage.path().metadata()?.uid();
            if uid == 0 || metadata.uid() != uid || metadata.mode() & 0o200 == 0 {
                return Err("L’AppImage deve appartenere all’utente ed essere scrivibile".into());
            }
            // Fail while the UI is still open if the filesystem does not support backup links.
            let previous = stage.path().join("previous.AppImage");
            fs::hard_link(&target.path, &previous)?;
            let backup = fs::symlink_metadata(previous)?;
            if (backup.dev(), backup.ino()) != (metadata.dev(), metadata.ino()) {
                return Err("L’AppImage in uso è cambiata".into());
            }

            let agent = agent(Duration::from_secs(180));
            let mut response = agent.get(&self.asset.browser_download_url).call()?;
            if response.status().is_redirection() {
                let location = response
                    .headers()
                    .get("Location")
                    .ok_or("Redirect senza destinazione")?
                    .to_str()?;
                // GitHub's public release storage; don't follow arbitrary redirects.
                if !location.starts_with("https://release-assets.githubusercontent.com/")
                    && !location.starts_with("https://objects.githubusercontent.com/")
                {
                    return Err("Destinazione di download inattesa".into());
                }
                response = agent.get(location).call()?;
            }
            if response.status().as_u16() != 200 {
                return Err("Risposta di download inattesa".into());
            }

            let path = stage.path().join("next.AppImage");
            let mut file = fs::OpenOptions::new()
                .read(true)
                .write(true)
                .create_new(true)
                .open(&path)?;
            verify_download(
                response.body_mut().as_reader(),
                &mut file,
                self.asset.size,
                digest,
            )?;
            image_header(&mut file)?;
            file.set_permissions(fs::Permissions::from_mode(metadata.mode() & 0o755))?;
            file.sync_all()?;
            Ok(Prepared { target, stage })
        }
    }

    fn launch(path: &Path) -> io::Result<Child> {
        // Let the AppImage runtime set its own mount variables.
        Command::new(path)
            .env_remove("APPIMAGE")
            .env_remove("APPDIR")
            .env_remove("OWD")
            .env_remove("ARGV0")
            .spawn()
    }

    impl Prepared {
        pub fn install(self, language: crate::i18n::Language) {
            let Self { target, stage } = self;
            // Serialize updates from copies of the app running from this inode.
            let changed = || io::Error::other("Un altro aggiornamento è in corso");
            let result = (|| {
                target.original.try_lock().map_err(|_| changed())?;
                target.check_identity()?;
                replace(&target.path, stage, |path| {
                    let mut child = launch(path)?;
                    // Also catch immediate errors from the runtime (e.g. missing FUSE).
                    for _ in 0..30 {
                        thread::sleep(Duration::from_millis(100));
                        if let Some(status) = child.try_wait()? {
                            return Err(io::Error::other(format!("Avvio non riuscito: {status}")));
                        }
                    }
                    Ok(())
                })
            })();
            if let Err(error) = result {
                // If another instance installed a new inode, don't overwrite it.
                rfd::MessageDialog::new()
                    .set_level(rfd::MessageLevel::Error)
                    .set_title(language.t("update.failed"))
                    .set_description(error.to_string())
                    .show();
                if target.check_identity().is_ok() {
                    let _ = launch(&target.path);
                }
            }
        }
    }
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub use linux::{Prepared, Target};

#[cfg(test)]
mod tests {
    use super::*;

    fn stage(target: &Path) -> TempDir {
        let stage = tempfile::tempdir_in(target.parent().unwrap()).unwrap();
        fs::hard_link(target, stage.path().join("previous.AppImage")).unwrap();
        stage
    }

    #[test]
    fn rollback_restores_previous_image_after_launch_failure() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("current.AppImage");
        fs::write(&target, b"old image").unwrap();
        let stage = stage(&target);
        fs::write(stage.path().join("next.AppImage"), b"new image").unwrap();
        let result = replace(&target, stage, |path| {
            assert_eq!(fs::read(path).unwrap(), b"new image");
            Err(io::Error::other("launch failed"))
        });
        assert!(result.is_err());
        assert_eq!(fs::read(target).unwrap(), b"old image");
    }

    #[test]
    fn failed_replacement_never_removes_previous_image() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("current.AppImage");
        fs::write(&target, b"old image").unwrap();
        let stage = stage(&target);
        let result = replace(&target, stage, |_| panic!("unexpected launch"));
        assert!(result.is_err());
        assert_eq!(fs::read(target).unwrap(), b"old image");
    }

    #[test]
    fn failed_rollback_keeps_backup_for_manual_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("current.AppImage");
        fs::write(&target, b"old image").unwrap();
        let stage = stage(&target);
        let backup = stage.path().join("previous.AppImage");
        fs::write(stage.path().join("next.AppImage"), b"new image").unwrap();
        let error = replace(&target, stage, |path| {
            fs::remove_file(path)?;
            fs::create_dir(path)?; // A rename over a directory must fail.
            Err(io::Error::other("launch failed"))
        })
        .unwrap_err();
        assert!(error.to_string().contains(backup.to_str().unwrap()));
        assert_eq!(fs::read(backup).unwrap(), b"old image");
    }
}
