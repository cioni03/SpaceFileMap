use serde::{Deserialize, Serialize};
use std::{collections::HashMap, sync::OnceLock};

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    #[default]
    En,
    It,
    Fr,
    Es,
    De,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Entry {
    Text(String),
    Plural { one: String, other: String },
}

type Catalog = HashMap<String, Entry>;

impl Language {
    pub const ALL: [Self; 5] = [Self::It, Self::En, Self::Fr, Self::Es, Self::De];

    pub fn native_name(self) -> &'static str {
        match self {
            Self::En => "English",
            Self::It => "Italiano",
            Self::Fr => "Français",
            Self::Es => "Español",
            Self::De => "Deutsch",
        }
    }

    fn from_locale(locale: &str) -> Self {
        match locale
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or("")
            .to_ascii_lowercase()
            .as_str()
        {
            "it" => Self::It,
            "fr" => Self::Fr,
            "es" => Self::Es,
            "de" => Self::De,
            _ => Self::En,
        }
    }

    pub fn system() -> Self {
        sys_locale::get_locale()
            .as_deref()
            .map(Self::from_locale)
            .unwrap_or_default()
    }

    fn catalog(self) -> &'static Catalog {
        static CATALOGS: [OnceLock<Catalog>; 5] = [const { OnceLock::new() }; 5];
        CATALOGS[self as usize].get_or_init(|| {
            let json = match self {
                Self::En => include_str!("../locales/en.json"),
                Self::It => include_str!("../locales/it.json"),
                Self::Fr => include_str!("../locales/fr.json"),
                Self::Es => include_str!("../locales/es.json"),
                Self::De => include_str!("../locales/de.json"),
            };
            serde_json::from_str(json).expect("invalid embedded translation catalog")
        })
    }

    pub fn t(self, key: &'static str) -> &'static str {
        self.template(key, None)
    }

    pub fn format(self, key: &'static str, args: &[(&str, &str)]) -> String {
        interpolate(self.t(key), args)
    }

    pub fn plural(self, key: &'static str, count: u64) -> String {
        interpolate(
            self.template(key, Some(count)),
            &[("count", &self.count(count))],
        )
    }

    fn template(self, key: &'static str, count: Option<u64>) -> &'static str {
        lookup(self, self.catalog(), Language::En.catalog(), key, count)
    }

    pub fn decimal(self, value: f64) -> String {
        let number = format!("{value:.1}");
        if self == Self::En {
            number
        } else {
            number.replace('.', ",")
        }
    }

    pub fn count(self, count: u64) -> String {
        let separator = match self {
            Self::En => ',',
            Self::Fr => '\u{202f}',
            _ => '.',
        };
        let digits = count.to_string();
        let mut text = String::new();
        for (i, digit) in digits.bytes().enumerate() {
            if i > 0 && (digits.len() - i).is_multiple_of(3) {
                text.push(separator);
            }
            text.push(char::from(digit));
        }
        text
    }

    pub fn size(self, bytes: u64) -> String {
        let mut size = bytes as f64;
        let units = ["B", "KB", "MB", "GB", "TB", "PB"];
        let mut unit = 0;
        while size >= 1024.0 && unit < units.len() - 1 {
            size /= 1024.0;
            unit += 1;
        }
        if unit == 0 {
            format!("{bytes} B")
        } else {
            format!("{} {}", self.decimal(size), units[unit])
        }
    }
}

fn lookup<'a>(
    lang: Language,
    selected: &'a Catalog,
    english: &'a Catalog,
    key: &'static str,
    count: Option<u64>,
) -> &'a str {
    let resolve = |catalog: &'a Catalog, lang: Language| match (catalog.get(key)?, count) {
        (Entry::Text(text), _) => Some(text.as_str()),
        (Entry::Plural { one, other }, Some(n)) => Some(
            if n == 1 || (lang == Language::Fr && n == 0) {
                one
            } else {
                other
            }
            .as_str(),
        ),
        _ => None,
    };
    resolve(selected, lang)
        .or_else(|| resolve(english, Language::En))
        .unwrap_or(key)
}

// Substitute in one pass so file names and other values containing braces stay literal.
fn interpolate(mut template: &str, args: &[(&str, &str)]) -> String {
    let mut output = String::new();
    while let Some((prefix, rest)) = template.split_once('{') {
        output.push_str(prefix);
        let Some((name, remaining)) = rest.split_once('}') else {
            output.push('{');
            template = rest;
            break;
        };
        if let Some((_, value)) = args.iter().find(|(key, _)| *key == name) {
            output.push_str(value);
        } else {
            output.push('{');
            output.push_str(name);
            output.push('}');
        }
        template = remaining;
    }
    output.push_str(template);
    output
}

#[derive(Debug)]
pub struct Text {
    key: &'static str,
    value: Option<(&'static str, String)>,
    count: Option<u64>,
    detail: Option<String>,
}

impl Text {
    /// Aggiunge sotto al messaggio un dettaglio tecnico, come l'errore di sistema.
    pub fn with_detail(mut self, detail: Option<String>) -> Self {
        self.detail = detail;
        self
    }

    pub fn value(key: &'static str, arg: &'static str, value: impl ToString) -> Self {
        Self {
            key,
            value: Some((arg, value.to_string())),
            count: None,
            detail: None,
        }
    }

    pub fn count(key: &'static str, count: u64) -> Self {
        Self {
            key,
            value: None,
            count: Some(count),
            detail: None,
        }
    }

    pub fn render(&self, lang: Language) -> String {
        let mut text = if let Some((arg, value)) = &self.value {
            lang.format(self.key, &[(arg, value)])
        } else if let Some(count) = self.count {
            lang.plural(self.key, count)
        } else {
            lang.t(self.key).into()
        };
        if let Some(detail) = &self.detail {
            text.push('\n');
            text.push_str(detail);
        }
        text
    }
}

impl From<&'static str> for Text {
    fn from(key: &'static str) -> Self {
        Self {
            key,
            value: None,
            count: None,
            detail: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_regional_locales_and_falls_back_to_english() {
        for (locale, expected) in [
            ("it_IT.UTF-8", Language::It),
            ("fr-CA", Language::Fr),
            ("es-419", Language::Es),
            ("DE_de", Language::De),
            ("en-GB", Language::En),
            ("nl-NL", Language::En),
            ("C", Language::En),
        ] {
            assert_eq!(Language::from_locale(locale), expected);
        }
    }

    #[test]
    fn falls_back_per_key_using_english_plural_rules() {
        let empty = Catalog::new();
        let english = Language::En.catalog();
        let get = |key, count| lookup(Language::Fr, &empty, english, key, count);
        assert_eq!(get("settings.title", None), "Settings");
        assert_eq!(get("dashboard.files", Some(0)), "{count} files");
        assert_eq!(get("missing.key", None), "missing.key");
    }

    #[test]
    fn renders_plurals_and_preserves_dynamic_values_literally() {
        assert_eq!(Language::En.plural("dashboard.files", 1), "1 file");
        assert_eq!(Language::En.plural("dashboard.files", 2000), "2,000 files");
        assert_eq!(Language::Fr.plural("dashboard.files", 0), "0 fichier");
        assert_eq!(
            Language::De.format("dashboard.totalSize", &[("size", "1,0 KB")]),
            "Gesamtgröße: 1,0 KB"
        );
        assert_eq!(
            interpolate("{name} · {size}", &[("name", "{size}"), ("size", "1 KB")]),
            "{size} · 1 KB"
        );
    }

    #[test]
    fn catalogs_have_matching_keys_and_placeholders() {
        fn placeholders(text: &str) -> std::collections::BTreeSet<&str> {
            text.split('{')
                .skip(1)
                .filter_map(|rest| rest.split_once('}').map(|(name, _)| name))
                .collect()
        }

        let english = Language::En.catalog();
        for language in Language::ALL {
            let catalog = language.catalog();
            assert_eq!(catalog.len(), english.len(), "{language:?}");
            for (key, source) in english {
                let translated = catalog
                    .get(key)
                    .unwrap_or_else(|| panic!("{language:?}: missing {key}"));
                match (source, translated) {
                    (Entry::Text(source), Entry::Text(text)) => {
                        assert!(!text.is_empty(), "{language:?}: {key}");
                        assert_eq!(
                            placeholders(source),
                            placeholders(text),
                            "{language:?}: {key}"
                        );
                    }
                    (
                        Entry::Plural { one, other },
                        Entry::Plural {
                            one: translated_one,
                            other: translated_other,
                        },
                    ) => {
                        assert_eq!(
                            placeholders(one),
                            placeholders(translated_one),
                            "{language:?}: {key}"
                        );
                        assert_eq!(
                            placeholders(other),
                            placeholders(translated_other),
                            "{language:?}: {key}"
                        );
                    }
                    _ => panic!("{language:?}: wrong entry type for {key}"),
                }
            }
        }
    }
}
