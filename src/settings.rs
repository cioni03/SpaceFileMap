use crate::i18n::Language;
use serde::{Deserialize, Serialize};
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Settings {
    pub language: Language,
    /// Mostra lo spazio occupato su disco invece della dimensione logica.
    #[serde(default)]
    pub disk_usage: bool,
    /// macOS: include Scrivania, Documenti e Download nelle analisi più ampie.
    #[serde(default)]
    pub personal_folders: bool,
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
        fs::write(&path, r#"{"language":"ja"}"#).unwrap();
        assert_eq!(
            Settings::load_from(Some(path), || Language::Fr).language,
            Language::Fr
        );
    }
}
