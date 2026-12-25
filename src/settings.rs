use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const MAX_RECENT: usize = 5;

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Settings {
    pub language: Language,
    /// Mostra lo spazio occupato su disco invece della dimensione logica.
    #[serde(default)]
    pub disk_usage: bool,
    /// macOS: include Scrivania, Documenti e Download nelle analisi più ampie.
    #[serde(default)]
    pub personal_folders: bool,
    /// Ultime cartelle analizzate, dalla più recente.
    #[serde(default)]
    pub recent: Vec<PathBuf>,
    /// Larghezza scelta per il riepilogo laterale.
    #[serde(default)]
    pub sidebar_width: Option<f32>,
    #[serde(skip)]
    file: Option<PathBuf>,
}

pub fn config_dir() -> Option<PathBuf> {
    let base = match env::consts::OS {
        "windows" => PathBuf::from(env::var_os("LOCALAPPDATA")?),
        "macos" => PathBuf::from(env::var_os("HOME")?).join("Library/Application Support"),
        _ => env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?,
    };
    base.is_absolute().then(|| base.join("SpaceFileMap"))
}

impl Settings {
    pub fn load() -> Self {
        Self::load_from(
            config_dir().map(|dir| dir.join("settings.json")),
            Language::system,
        )
    }

    pub fn load_from(file: Option<PathBuf>, fallback: impl FnOnce() -> Language) -> Self {
        let mut settings = file
            .as_deref()
            .and_then(Self::read)
            .unwrap_or_else(|| Self {
                language: fallback(),
                ..Self::default()
            });
        settings.file = file;
        settings
    }

    fn read(path: &Path) -> Option<Self> {
        serde_json::from_slice(&fs::read(path).ok()?).ok()
    }

    /// Porta la cartella in cima alle recenti, senza ripetizioni.
    pub fn add_recent(&mut self, path: &Path) {
        // Un percorso non Unicode non si può scrivere in JSON.
        if path.to_str().is_none() {
            return;
        }
        self.recent.retain(|recent| recent != path);
        self.recent.insert(0, path.to_path_buf());
        self.recent.truncate(MAX_RECENT);
    }

    pub fn save(&self) -> io::Result<()> {
        self.write(self.file.as_deref().ok_or(io::ErrorKind::NotFound)?)
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let dir = path.parent().ok_or(io::ErrorKind::NotFound)?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)?;
        file.as_file().sync_all()?;
        file.persist(path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saves_and_restores_language() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config/settings.json");
        assert!(Settings::read(&path).is_none());
        for language in Language::ALL {
            let mut settings = Settings::load_from(Some(path.clone()), || Language::En);
            settings.language = language;
            settings.save().unwrap();
            assert_eq!(
                Settings::load_from(Some(path.clone()), || panic!("saved preference ignored"))
                    .language,
                language
            );
        }
        // I file delle versioni precedenti non hanno le opzioni più recenti.
        fs::write(&path, r#"{"language":"de"}"#).unwrap();
        let old = Settings::load_from(Some(path.clone()), || Language::Fr);
        assert_eq!(old.language, Language::De);
        assert!(!old.disk_usage && !old.personal_folders);
        assert!(old.recent.is_empty() && old.sidebar_width.is_none());
        fs::write(&path, r#"{"language":"ja"}"#).unwrap();
        assert_eq!(
            Settings::load_from(Some(path), || Language::Fr).language,
            Language::Fr
        );
    }
    #[test]
    fn recent_folders_are_unique_limited_and_saved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let mut settings = Settings::load_from(Some(path.clone()), || Language::En);
        for name in ["/a", "/b", "/c", "/d", "/e", "/f", "/c"] {
            settings.add_recent(Path::new(name));
        }
        settings.save().unwrap();
        let saved = Settings::load_from(Some(path), || Language::En);
        let expected = ["/c", "/f", "/e", "/d", "/b"].map(PathBuf::from);
        assert_eq!(saved.recent, expected);
    }
}
