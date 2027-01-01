//! Traduction de l'interface : anglais (langue de référence), français,
//! allemand, espagnol, italien.
//!
//! Règle pour tout nouveau texte affiché :
//!
//! 1. Écrire le texte **en anglais** dans le code avec la macro `t!` :
//!    `ui.label(t!("Close"))`, ou avec des valeurs nommées :
//!    `t!("{count} documents selected", count = n)`.
//! 2. Ajouter dans `src/i18n/translations.txt` un bloc avec les 5 langues :
//!
//!    ```text
//!    en: {count} documents selected
//!    fr: {count} documents sélectionnés
//!    de: {count} Dokumente ausgewählt
//!    es: {count} documentos seleccionados
//!    it: {count} documenti selezionati
//!    ```
//!
//! 3. `cargo test i18n` vérifie que chaque `t!` du code a son bloc, que les 5
//!    langues sont présentes et que les `{noms}` sont les mêmes partout.
//!
//! La langue suit celle du système (anglais si elle n'est pas prise en charge),
//! sauf si un autre choix est fait dans les Préférences ou par `PAPIER_LANG`.

use std::collections::HashMap;
use std::fmt::Display;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// Langues de l'interface. L'anglais est la langue de référence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Lang {
    En,
    Fr,
    De,
    Es,
    It,
}

impl Lang {
    pub const ALL: [Lang; 5] = [Lang::En, Lang::Fr, Lang::De, Lang::Es, Lang::It];

    /// Code ISO 639-1 (« en », « fr »…), aussi utilisé dans les préférences.
    pub fn code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Fr => "fr",
            Lang::De => "de",
            Lang::Es => "es",
            Lang::It => "it",
        }
    }

    /// Nom de la langue dans cette langue (liste des Préférences).
    pub fn native_name(self) -> &'static str {
        match self {
            Lang::En => "English",
            Lang::Fr => "Français",
            Lang::De => "Deutsch",
            Lang::Es => "Español",
            Lang::It => "Italiano",
        }
    }

    /// « fr-BE », « de_CH.UTF-8 », « FR »… → langue prise en charge, sinon `None`.
    pub fn from_tag(tag: &str) -> Option<Lang> {
        let prefix: String = tag
            .trim()
            .chars()
            .take_while(|c| c.is_ascii_alphabetic())
            .collect::<String>()
            .to_ascii_lowercase();
        Lang::ALL.into_iter().find(|lang| lang.code() == prefix)
    }

    fn index(self) -> usize {
        self as usize
    }
}

static CURRENT: AtomicU8 = AtomicU8::new(u8::MAX);

/// Langue du système (variable `PAPIER_LANG` d'abord), anglais si inconnue.
pub fn system_language() -> Lang {
    if let Some(lang) = std::env::var("PAPIER_LANG").ok().as_deref().and_then(Lang::from_tag) {
        return lang;
    }
    sys_locale::get_locales()
        .find_map(|tag| Lang::from_tag(&tag))
        .unwrap_or(Lang::En)
}

/// Choisit la langue de l'interface : `Some` = choix des Préférences,
/// `None` = langue du système.
pub fn set_language(choice: Option<Lang>) {
    let lang = choice.unwrap_or_else(system_language);
    CURRENT.store(lang.index() as u8, Ordering::Relaxed);
}

/// Langue actuelle de l'interface.
pub fn current() -> Lang {
    match CURRENT.load(Ordering::Relaxed) {
        // Tests unitaires : français fixe, quelle que soit la langue du PC
        // (les tests existants vérifient des textes français).
        #[cfg(test)]
        u8::MAX => Lang::Fr,
        #[cfg(not(test))]
        u8::MAX => {
            set_language(None);
            current()
        }
        n => Lang::ALL.get(n as usize).copied().unwrap_or(Lang::En),
    }
}

const CATALOGUE_TEXT: &str = include_str!("translations.txt");

type Catalogue = HashMap<&'static str, [&'static str; 5]>;

fn catalogue() -> &'static Catalogue {
    static CATALOGUE: OnceLock<Catalogue> = OnceLock::new();
    CATALOGUE.get_or_init(|| {
        parse(CATALOGUE_TEXT)
            .into_iter()
            .map(|entry| (entry[0], entry))
            .collect()
    })
}

/// Lit le catalogue : blocs « en: … / fr: … / de: … / es: … / it: … »
/// séparés par une ligne vide, `#` pour un commentaire, `\n` pour un retour à
/// la ligne. Une langue absente reprend l'anglais (le test le signale).
fn parse(text: &'static str) -> Vec<[&'static str; 5]> {
    let mut entries = Vec::new();
    let mut current: [Option<&'static str>; 5] = [None; 5];
    let flush = |current: &mut [Option<&'static str>; 5], entries: &mut Vec<[&'static str; 5]>| {
        if let Some(en) = current[0] {
            let mut entry = [en; 5];
            for (slot, value) in entry.iter_mut().zip(current.iter()) {
                if let Some(value) = value {
                    *slot = value;
                }
            }
            entries.push(entry);
        }
        *current = [None; 5];
    };
    for line in text.lines() {
        let line = line.strip_suffix('\r').unwrap_or(line);
        if line.trim().is_empty() {
            flush(&mut current, &mut entries);
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        let Some((code, value)) = line.split_once(": ") else {
            continue;
        };
        if let Some(lang) = Lang::ALL.into_iter().find(|lang| lang.code() == code) {
            current[lang.index()] = Some(unescape(value));
        }
    }
    flush(&mut current, &mut entries);
    entries
}

fn unescape(value: &'static str) -> &'static str {
    if !value.contains('\\') {
        return value;
    }
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    // Catalogue lu une seule fois par exécution.
    Box::leak(out.into_boxed_str())
}

/// Texte anglais `en` traduit dans la langue actuelle.
pub fn tr(en: &'static str) -> &'static str {
    tr_in(current(), en)
}

/// Texte anglais `en` traduit dans `lang`.
pub fn tr_in(lang: Lang, en: &'static str) -> &'static str {
    if lang == Lang::En {
        return en;
    }
    catalogue().get(en).map(|entry| entry[lang.index()]).unwrap_or(en)
}

/// Retrouve l'entrée du catalogue dont `text` est le texte affiché, dans la
/// langue actuelle ou en anglais : texte anglais et valeurs des `{noms}`.
/// Sert au rapport d'erreur (`report.rs`), pas à l'affichage.
pub fn recognize(text: &str) -> Option<(&'static str, Vec<(&'static str, &str)>)> {
    let text = text.trim();
    let mut best: Option<(usize, &'static str, Vec<(&'static str, &str)>)> = None;
    for entry in catalogue().values() {
        for template in [entry[current().index()], entry[0]] {
            let Some((letters, values)) = match_template(template.trim(), text) else { continue };
            // Un modèle presque vide (« {a} : {b} ») reconnaîtrait tout.
            if !values.is_empty() && letters < 8 {
                continue;
            }
            if best.as_ref().is_none_or(|(score, _, _)| letters > *score) {
                best = Some((letters, entry[0], values));
            }
        }
    }
    best.map(|(_, en, values)| (en, values))
}

/// Nombre de lettres fixes et valeurs, si `text` suit le modèle.
fn match_template<'a>(template: &'static str, text: &'a str) -> Option<(usize, Vec<(&'static str, &'a str)>)> {
    let Some((first, mut pattern)) = template.split_once('{') else {
        return (template == text).then(|| (template.chars().filter(|c| c.is_alphabetic()).count(), Vec::new()));
    };
    let mut rest = text.strip_prefix(first)?;
    let mut letters = first.chars().filter(|c| c.is_alphabetic()).count();
    let mut values = Vec::new();
    loop {
        let (name, after) = pattern.split_once('}')?;
        let (literal, next) = match after.split_once('{') {
            Some((literal, next)) => (literal, Some(next)),
            None => (after, None),
        };
        letters += literal.chars().filter(|c| c.is_alphabetic()).count();
        let Some(next) = next else {
            values.push((name, rest.strip_suffix(literal)?));
            return Some((letters, values));
        };
        let at = rest.find(literal)?;
        values.push((name, &rest[..at]));
        rest = &rest[at + literal.len()..];
        pattern = next;
    }
}

/// Remplace chaque `{nom}` de `text` par la valeur de même nom.
pub fn fill(text: &str, values: &[(&str, &dyn Display)]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                match values.iter().find(|(key, _)| *key == name) {
                    Some((_, value)) => out.push_str(&value.to_string()),
                    None => {
                        out.push('{');
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    out
}

/// Texte traduit. `t!("Close")` donne un `&'static str` ;
/// `t!("{count} pages", count = n)` donne un `String` avec les valeurs.
#[macro_export]
macro_rules! t {
    ($en:literal $(,)?) => {
        $crate::i18n::tr($en)
    };
    ($en:literal, $($name:ident = $value:expr),+ $(,)?) => {
        $crate::i18n::fill(
            $crate::i18n::tr($en),
            &[$((stringify!($name), &$value as &dyn ::std::fmt::Display)),+],
        )
    };
}

#[cfg(test)]
mod tests;
