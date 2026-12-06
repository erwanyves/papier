//! Contrôles du catalogue : `cargo test i18n`.

use super::*;
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

fn placeholders(text: &str) -> BTreeSet<String> {
    let mut names = BTreeSet::new();
    let mut rest = text;
    while let Some(start) = rest.find('{') {
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else { break };
        names.insert(after[..end].to_string());
        rest = &after[end + 1..];
    }
    names
}

/// Textes anglais passés à `t!("…")` dans tout `src/`.
fn keys_in_sources() -> Vec<(String, String)> {
    fn walk(dir: &Path, found: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, found);
            } else if path.extension().is_some_and(|e| e == "rs") && !path.ends_with("i18n/tests.rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                let mut rest = text.as_str();
                while let Some(start) = rest.find("t!(") {
                    // `t!(` précédé d'une lettre (ex. `format!(`) : autre macro.
                    let before = &rest[..start];
                    let after = rest[start + 3..].trim_start();
                    let Some(body) = after.strip_prefix('"') else {
                        rest = &rest[start + 3..];
                        continue;
                    };
                    let is_t = !before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                    let mut value = String::new();
                    let mut chars = body.char_indices();
                    let mut end = body.len();
                    while let Some((i, c)) = chars.next() {
                        match c {
                            '\\' => match chars.next().map(|(_, c)| c) {
                                Some('n') => value.push('\n'),
                                Some('t') => value.push('\t'),
                                Some('\n') => {
                                    // Continuation de ligne : espaces suivants ignorés.
                                    let mut peek = chars.clone();
                                    while let Some((_, c)) = peek.next() {
                                        if c.is_whitespace() {
                                            chars.next();
                                        } else {
                                            break;
                                        }
                                    }
                                }
                                Some(other) => value.push(other),
                                None => {}
                            },
                            '"' => {
                                end = i;
                                break;
                            }
                            _ => value.push(c),
                        }
                    }
                    if is_t {
                        found.push((path.display().to_string(), value));
                    }
                    rest = &body[end..];
                }
            }
        }
    }
    let mut found = Vec::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut found);
    found
}

#[test]
fn i18n_every_block_has_five_languages() {
    let mut missing = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut check = |block: &mut Vec<&str>| {
        if !block.is_empty() {
            let codes: Vec<&str> = block.iter().filter_map(|l| l.split_once(": ").map(|(c, _)| c)).collect();
            if codes != ["en", "fr", "de", "es", "it"] {
                missing.push(block.join(" | "));
            }
        }
        block.clear();
    };
    for line in CATALOGUE_TEXT.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            check(&mut block);
        } else if !line.starts_with('#') {
            block.push(line);
        }
    }
    check(&mut block);
    assert!(missing.is_empty(), "blocs incomplets ou dans le mauvais ordre (en, fr, de, es, it) :\n{}", missing.join("\n"));
}

#[test]
fn i18n_no_duplicate_and_same_placeholders() {
    let mut seen = HashSet::new();
    let mut problems = Vec::new();
    for entry in parse(CATALOGUE_TEXT) {
        if !seen.insert(entry[0]) {
            problems.push(format!("doublon : {}", entry[0]));
        }
        let reference = placeholders(entry[0]);
        for (lang, text) in Lang::ALL.iter().zip(entry.iter()) {
            if placeholders(text) != reference {
                problems.push(format!("{{…}} différents en {} : {}", lang.code(), entry[0]));
            }
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));
}

#[test]
fn i18n_every_key_in_code_is_translated() {
    let catalogue = catalogue();
    let missing: BTreeSet<String> = keys_in_sources()
        .into_iter()
        .filter(|(_, key)| !catalogue.contains_key(key.as_str()))
        .map(|(file, key)| format!("{file} : {key:?}"))
        .collect();
    assert!(
        missing.is_empty(),
        "textes t!(…) sans traduction dans src/i18n/translations.txt :\n{}",
        missing.into_iter().collect::<Vec<_>>().join("\n")
    );
}

#[test]
fn i18n_no_unused_entry() {
    let used: HashSet<String> = keys_in_sources().into_iter().map(|(_, key)| key).collect();
    let unused: Vec<&str> = parse(CATALOGUE_TEXT)
        .into_iter()
        .map(|entry| entry[0])
        .filter(|en| !used.contains(*en))
        .collect();
    assert!(unused.is_empty(), "entrées inutilisées dans translations.txt :\n{}", unused.join("\n"));
}

#[test]
fn i18n_detects_language_tags() {
    assert_eq!(Lang::from_tag("fr-BE"), Some(Lang::Fr));
    assert_eq!(Lang::from_tag("de_CH.UTF-8"), Some(Lang::De));
    assert_eq!(Lang::from_tag("ES"), Some(Lang::Es));
    assert_eq!(Lang::from_tag("it"), Some(Lang::It));
    assert_eq!(Lang::from_tag("en-US"), Some(Lang::En));
    assert_eq!(Lang::from_tag("nl-BE"), None);
    assert_eq!(Lang::from_tag("frisian"), None);
}

#[test]
fn i18n_fill_replaces_named_values() {
    assert_eq!(fill("{count} sur {total}", &[("count", &3), ("total", &"7")]), "3 sur 7");
    assert_eq!(fill("{unknown} x", &[]), "{unknown} x");
    assert_eq!(tr_in(Lang::En, "anything"), "anything");
}
