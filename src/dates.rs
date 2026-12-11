//! Date d'un document trouvée dans son texte (OCR), et périodes de recherche.
//!
//! La date proposée est la plus récente des dates du texte qui ne dépassent
//! pas l'import : les plus anciennes sont en général des dates de naissance,
//! de début de contrat ou de courriers cités. Une date postérieure à l'import
//! (échéance, fin de garantie…) est écartée, comme une date annoncée par
//! « né le ». Sans date
//! complète, un mois écrit en toutes lettres (« relevé de mars 2024 ») donne
//! le premier jour de ce mois.
use chrono::{Datelike, NaiveDate};

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Num(String),
    Word(String),
    Sep(char),
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut digits = false;
    let flush = |current: &mut String, digits: bool, out: &mut Vec<Token>| {
        if !current.is_empty() {
            let value = std::mem::take(current);
            out.push(if digits { Token::Num(value) } else { Token::Word(value) });
        }
    };
    for c in text.chars() {
        if c.is_ascii_digit() || c.is_alphabetic() {
            let is_digit = c.is_ascii_digit();
            if !current.is_empty() && is_digit != digits {
                flush(&mut current, digits, &mut out);
            }
            digits = is_digit;
            current.push(c);
        } else {
            flush(&mut current, digits, &mut out);
            if matches!(c, '/' | '.' | '-' | ',') {
                out.push(Token::Sep(c));
            } else if !c.is_whitespace() {
                out.push(Token::Sep(' '));
            }
        }
    }
    flush(&mut current, digits, &mut out);
    out
}

/// Mois écrit en toutes lettres (texte déjà sans accents ni majuscules),
/// dans les cinq langues de Papier, abréviations comprises.
fn month(word: &str) -> Option<u32> {
    let m = match word {
        "janvier" | "janv" | "january" | "jan" | "januar" | "enero" | "ene" | "gennaio" | "gen" => 1,
        "fevrier" | "fevr" | "fev" | "february" | "feb" | "februar" | "febrero" | "febbraio" | "febb" => 2,
        "mars" | "march" | "mar" | "marz" | "marzo" => 3,
        "avril" | "avr" | "april" | "apr" | "abril" | "abr" | "aprile" => 4,
        "mai" | "may" | "mayo" | "maggio" | "mag" => 5,
        "juin" | "june" | "jun" | "juni" | "junio" | "giugno" | "giu" => 6,
        "juillet" | "juil" | "july" | "jul" | "juli" | "julio" | "luglio" | "lug" => 7,
        "aout" | "august" | "aug" | "agosto" | "ago" => 8,
        "septembre" | "sept" | "september" | "sep" | "septiembre" | "setiembre" | "settembre" | "set" => 9,
        "octobre" | "oct" | "october" | "oktober" | "okt" | "octubre" | "ottobre" | "ott" => 10,
        "novembre" | "nov" | "november" | "noviembre" => 11,
        "decembre" | "dec" | "december" | "dezember" | "dez" | "diciembre" | "dic" | "dicembre" => 12,
        _ => return None,
    };
    Some(m)
}

fn number(token: Option<&Token>, lengths: &[usize]) -> Option<u32> {
    match token {
        Some(Token::Num(n)) if lengths.contains(&n.len()) => n.parse().ok(),
        _ => None,
    }
}

fn full_year(value: u32, digits: usize) -> u32 {
    if digits == 4 {
        value
    } else if value <= 69 {
        2000 + value
    } else {
        1900 + value
    }
}

/// Dates trouvées à partir de la position `i` : (date, jour connu, tokens lus).
fn date_at(t: &[Token], i: usize) -> Option<(NaiveDate, bool, usize)> {
    let get = |k: usize| t.get(i + k);
    // 12/03/2024, 12.03.24, 12-03-2024 (et 03/12/2024 quand le jour est > 12).
    if let (Some(a), Some(Token::Sep(s)), Some(b), Some(Token::Sep(s2))) =
        (number(get(0), &[1, 2]), get(1), number(get(2), &[1, 2]), get(3))
    {
        if s == s2 && matches!(s, '/' | '.' | '-') {
            if let Some(Token::Num(y)) = get(4) {
                // Numéro de téléphone (01.23.45.67.89) : la suite continue.
                let continues = matches!(get(5), Some(Token::Sep(s3)) if s3 == s) && matches!(get(6), Some(Token::Num(_)));
                if (y.len() == 4 || y.len() == 2) && !continues {
                    let year = full_year(y.parse().ok()?, y.len()) as i32;
                    let date = NaiveDate::from_ymd_opt(year, b, a).or_else(|| NaiveDate::from_ymd_opt(year, a, b));
                    return date.map(|d| (d, true, 5));
                }
            }
        }
    }
    // 2024-03-12
    if let (Some(y), Some(Token::Sep(s)), Some(m), Some(Token::Sep(s2)), Some(d)) =
        (number(get(0), &[4]), get(1), number(get(2), &[1, 2]), get(3), number(get(4), &[1, 2]))
    {
        if s == s2 && matches!(s, '-' | '/' | '.') {
            return NaiveDate::from_ymd_opt(y as i32, m, d).map(|date| (date, true, 5));
        }
    }
    // 12 mars 2024, 1er mars 2024, 12. März 2024, 12 de marzo de 2024
    if let Some(day) = number(get(0), &[1, 2]) {
        let mut k = 1;
        if matches!(get(k), Some(Token::Word(w)) if matches!(w.as_str(), "er" | "st" | "nd" | "rd" | "th" | "o"))
            || matches!(get(k), Some(Token::Sep('.')))
        {
            k += 1;
        }
        if matches!(get(k), Some(Token::Word(w)) if w == "de") {
            k += 1;
        }
        if let Some(Token::Word(w)) = get(k) {
            if let Some(m) = month(w) {
                k += 1;
                if matches!(get(k), Some(Token::Sep('.'))) {
                    k += 1;
                }
                if matches!(get(k), Some(Token::Word(w)) if w == "de" || w == "del") {
                    k += 1;
                }
                if let Some(y) = number(get(k), &[4]) {
                    return NaiveDate::from_ymd_opt(y as i32, m, day).map(|d| (d, true, k + 1));
                }
            }
        }
    }
    // March 12, 2024 / mars 2024 (mois seul)
    if let Some(Token::Word(w)) = get(0) {
        if let Some(m) = month(w) {
            let mut k = 1;
            if matches!(get(k), Some(Token::Sep('.'))) {
                k += 1;
            }
            if let (Some(day), Some(Token::Sep(',')), Some(y)) = (number(get(k), &[1, 2]), get(k + 1), number(get(k + 2), &[4])) {
                return NaiveDate::from_ymd_opt(y as i32, m, day).map(|d| (d, true, k + 3));
            }
            if let (Some(day), Some(y)) = (number(get(k), &[1, 2]), number(get(k + 1), &[4])) {
                return NaiveDate::from_ymd_opt(y as i32, m, day).map(|d| (d, true, k + 2));
            }
            if matches!(get(k), Some(Token::Word(w)) if w == "de" || w == "del") {
                k += 1;
            }
            if let Some(y) = number(get(k), &[4]) {
                // « mai » est aussi un mot courant : seul compte un mois suivi d'une année.
                return NaiveDate::from_ymd_opt(y as i32, m, 1).map(|d| (d, false, k + 1));
            }
        }
    }
    None
}

/// Mots qui annoncent une date de naissance (texte sans accents) : ces dates
/// ne sont jamais celle du document.
const BIRTH_WORDS: [&str; 14] = [
    "ne", "nee", "naissance", "born", "birth", "dob", "geboren", "geburtsdatum", "geb",
    "nacimiento", "nacido", "nacida", "nascita", "nato",
];

fn after_birth_word(t: &[Token], i: usize) -> bool {
    t[i.saturating_sub(4)..i]
        .iter()
        .any(|token| matches!(token, Token::Word(w) if BIRTH_WORDS.contains(&w.as_str()) || w == "nata"))
}

/// Date du document proposée d'après son texte. `not_after` : date d'import
/// (une date plus tardive est une échéance, pas la date du document).
///
/// Parmi les dates du texte, la plus récente qui ne dépasse pas l'import :
/// les autres sont en général des dates de naissance, de début de contrat ou
/// de courriers cités. Les dates de naissance annoncées (« né le ») sont écartées.
pub fn detect<'a>(texts: impl IntoIterator<Item = &'a str>, not_after: NaiveDate) -> Option<NaiveDate> {
    let mut best: Option<NaiveDate> = None;
    let mut month_only: Option<NaiveDate> = None;
    for text in texts {
        let normalized = crate::query::normalize(text);
        let t = tokens(&normalized);
        let mut i = 0;
        while i < t.len() {
            if let Some((date, full, used)) = date_at(&t, i) {
                if date.year() >= 1900 && date <= not_after && !after_birth_word(&t, i) {
                    let slot = if full { &mut best } else { &mut month_only };
                    if slot.is_none_or(|current| date > current) {
                        *slot = Some(date);
                    }
                }
                i += used;
            } else {
                i += 1;
            }
        }
    }
    best.or(month_only)
}

/// Mots qui annoncent une échéance (texte sans accents), dans les langues de
/// Papier : « valable jusqu'au », « date d'expiration », « échéance »,
/// « valid until », « gültig bis », « fecha de caducidad », « scadenza »…
const DEADLINE_WORDS: &[&str] = &[
    // français
    "jusqu", "expire", "expiration", "echeance", "validite", "valable", "renouveler",
    "renouvellement", "limite", "garantie",
    // anglais
    "until", "till", "expires", "expiry", "exp", "valid", "due", "renewal", "renew", "warranty",
    // allemand
    "gultig", "bis", "ablauf", "ablaufdatum", "fallig", "falligkeit", "verlangerung",
    // espagnol
    "hasta", "caducidad", "caduca", "vencimiento", "vence", "validez", "renovacion", "garantia",
    // italien
    "scadenza", "scade", "fino", "valido", "validita", "rinnovo", "garanzia",
];

fn after_deadline_word(t: &[Token], i: usize) -> bool {
    t[i.saturating_sub(8)..i]
        .iter()
        .any(|token| matches!(token, Token::Word(w) if DEADLINE_WORDS.contains(&w.as_str())))
}

/// Dernier jour du mois d'une date.
fn end_of_month(date: NaiveDate) -> NaiveDate {
    let (year, month) = if date.month() == 12 { (date.year() + 1, 1) } else { (date.year(), date.month() + 1) };
    NaiveDate::from_ymd_opt(year, month, 1).and_then(|d| d.pred_opt()).unwrap_or(date)
}

/// Échéance proposée d'après le texte : la première date annoncée par un mot
/// d'échéance (« valable jusqu'au… », « date d'expiration »…) qui tombe après
/// `after` (aujourd'hui, ou la date du document si elle est plus tardive).
/// Une échéance déjà passée n'est pas proposée : les vieux papiers (factures
/// payées, garanties finies) ne réclament rien. Un mois sans jour
/// (« valable jusqu'en mars 2027 ») donne le dernier jour du mois.
pub fn detect_deadline<'a>(texts: impl IntoIterator<Item = &'a str>, after: NaiveDate) -> Option<NaiveDate> {
    let mut best: Option<NaiveDate> = None;
    for text in texts {
        let normalized = crate::query::normalize(text);
        let t = tokens(&normalized);
        let mut i = 0;
        while i < t.len() {
            if let Some((date, full, used)) = date_at(&t, i) {
                let date = if full { date } else { end_of_month(date) };
                if date > after && date.year() <= 2200 && after_deadline_word(&t, i) && best.is_none_or(|current| date < current) {
                    best = Some(date);
                }
                i += used;
            } else {
                i += 1;
            }
        }
    }
    best
}

/// Période d'une recherche `date:…` : `2024`, `2024-03`, `2023..2024`,
/// `2024-01..2024-06`, `..2020`, `2023..`, `2023-2024`. Bornes incluses.
/// Chaque borne s'écrit aussi jour d'abord : `03/2024`, `12/03/2024`.
pub fn parse_period(text: &str) -> Option<(NaiveDate, NaiveDate)> {
    let text = text.trim();
    let years = text.split_once('-').filter(|(a, b)| {
        let year = |s: &str| s.trim().len() == 4 && s.trim().chars().all(|c| c.is_ascii_digit());
        year(a) && year(b)
    });
    let (from, to) = match (text.split_once(".."), years) {
        (Some((a, b)), _) => (a.trim(), b.trim()),
        (None, Some((a, b))) => (a.trim(), b.trim()),
        (None, None) => (text, text),
    };
    if from.is_empty() && to.is_empty() {
        return None;
    }
    let start = if from.is_empty() { NaiveDate::MIN } else { bound(from, false)? };
    let end = if to.is_empty() { NaiveDate::MAX } else { bound(to, true)? };
    (start <= end).then_some((start, end))
}

/// Année écrite sur deux ou quatre chiffres. Sur deux chiffres : le siècle
/// qui ne la place pas après l'an prochain (« 24 » → 2024, « 85 » → 1985).
fn year_of(text: &str) -> Option<i32> {
    if !text.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let value: i32 = text.parse().ok()?;
    match text.len() {
        4 if (1000..=9999).contains(&value) => Some(value),
        2 => {
            let next = chrono::Local::now().year() + 1;
            let year = 2000 + value;
            Some(if year <= next { year } else { year - 100 })
        }
        _ => None,
    }
}

/// Une borne de période : année d'abord (`2024`, `2024-03`, `2024-03-12`) ou
/// jour d'abord (`12/03/2024`, `03/2024`, `12/03/24`, `03/24`, `24`).
/// Donne le premier (ou, avec `last`, le dernier) jour couvert.
fn bound(text: &str, last: bool) -> Option<NaiveDate> {
    let mut parts: Vec<&str> = text.split(['-', '/', '.']).map(str::trim).collect();
    if parts.len() > 3 || parts.iter().any(|p| p.is_empty()) {
        return None;
    }
    // Jour d'abord : l'année est à la fin.
    if parts[0].len() <= 2 && parts.len() > 1 {
        parts.reverse();
    }
    let year = year_of(parts[0])?;
    let number = |s: &str| -> Option<u32> { (s.len() <= 2).then(|| s.parse().ok()).flatten() };
    match parts.len() {
        1 => NaiveDate::from_ymd_opt(year, if last { 12 } else { 1 }, if last { 31 } else { 1 }),
        2 => {
            let month = number(parts[1])?;
            let first = NaiveDate::from_ymd_opt(year, month, 1)?;
            if last {
                let next = if month == 12 { NaiveDate::from_ymd_opt(year + 1, 1, 1)? } else { NaiveDate::from_ymd_opt(year, month + 1, 1)? };
                next.pred_opt()
            } else {
                Some(first)
            }
        }
        _ => NaiveDate::from_ymd_opt(year, number(parts[1])?, number(parts[2])?),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn echeance_trouvee_dans_le_texte() {
        let today = NaiveDate::from_ymd_opt(2026, 12, 11).unwrap();
        let found = |text: &str| detect_deadline([text], today);
        assert_eq!(found("Carte valable jusqu'au 12/05/2031"), NaiveDate::from_ymd_opt(2031, 5, 12));
        assert_eq!(found("Date d'expiration : 3 mars 2029"), NaiveDate::from_ymd_opt(2029, 3, 3));
        assert_eq!(found("Valid until March 2028"), NaiveDate::from_ymd_opt(2028, 3, 31));
        assert_eq!(found("Gültig bis 31.12.2027"), NaiveDate::from_ymd_opt(2027, 12, 31));
        assert_eq!(found("Fecha de caducidad: 01/02/2030"), NaiveDate::from_ymd_opt(2030, 2, 1));
        assert_eq!(found("Scadenza 15/06/2027"), NaiveDate::from_ymd_opt(2027, 6, 15));
        // Une date sans mot d'échéance, ou déjà passée, n'est pas proposée.
        assert_eq!(found("Facture du 12/05/2031"), None);
        assert_eq!(found("Valable jusqu'au 12/05/2020"), None);
        // Plusieurs échéances : la plus proche.
        assert_eq!(
            found("Échéance : 01/01/2028. Garantie jusqu'au 01/06/2027"),
            NaiveDate::from_ymd_opt(2027, 6, 1)
        );
    }

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    fn found(text: &str) -> Option<NaiveDate> {
        detect([text], d(2026, 12, 10))
    }

    #[test]
    fn formats_numeriques() {
        assert_eq!(found("Facture n° 123 du 12/03/2024"), Some(d(2024, 3, 12)));
        assert_eq!(found("Le 5.4.24, à Paris"), Some(d(2024, 4, 5)));
        assert_eq!(found("Date : 2023-11-30"), Some(d(2023, 11, 30)));
        assert_eq!(found("Invoice 03/25/2024"), Some(d(2024, 3, 25)), "format américain sans ambiguïté");
    }

    #[test]
    fn formats_en_lettres() {
        assert_eq!(found("Paris, le 1er mars 2024"), Some(d(2024, 3, 1)));
        assert_eq!(found("Fait le 12 Février 2025"), Some(d(2025, 2, 12)));
        assert_eq!(found("Berlin, 3. März 2022"), Some(d(2022, 3, 3)));
        assert_eq!(found("Madrid, 12 de marzo de 2024"), Some(d(2024, 3, 12)));
        assert_eq!(found("Roma, 7 settembre 2021"), Some(d(2021, 9, 7)));
        assert_eq!(found("London, March 12, 2024"), Some(d(2024, 3, 12)));
    }

    #[test]
    fn mois_seul_et_cas_a_ecarter() {
        assert_eq!(found("Relevé de mars 2024"), Some(d(2024, 3, 1)));
        assert_eq!(found("Relevé de mars 2024, émis le 05/04/2024"), Some(d(2024, 4, 5)), "une date complète l'emporte");
        assert_eq!(found("Né le 26/09/1961. Courrier du 12/03/2024"), Some(d(2024, 3, 12)));
        assert_eq!(found("Le 15/02/2025, suite à votre courrier du 12/01/2025"), Some(d(2025, 2, 15)), "la plus récente");
        assert_eq!(found("Date de naissance : 26/09/1961"), None);
        assert_eq!(found("Tél. 01.23.45.67.89"), None, "numéro de téléphone");
        assert_eq!(found("Échéance 15/01/2030, émise le 15/12/2025"), Some(d(2025, 12, 15)), "date future écartée");
        assert_eq!(found("Il mai pas de date ici"), None);
        assert_eq!(found("Rien du tout"), None);
    }

    #[test]
    fn periodes() {
        assert_eq!(parse_period("2024"), Some((d(2024, 1, 1), d(2024, 12, 31))));
        assert_eq!(parse_period("2024-02"), Some((d(2024, 2, 1), d(2024, 2, 29))));
        assert_eq!(parse_period("2023..2024-06"), Some((d(2023, 1, 1), d(2024, 6, 30))));
        assert_eq!(parse_period("..2020").unwrap().1, d(2020, 12, 31));
        assert_eq!(parse_period("2023..").unwrap().0, d(2023, 1, 1));
        assert_eq!(parse_period("2025..2024"), None);
        assert_eq!(parse_period("abc"), None);
        assert_eq!(parse_period("2023-2024"), Some((d(2023, 1, 1), d(2024, 12, 31))));
        assert_eq!(parse_period("03/2024"), Some((d(2024, 3, 1), d(2024, 3, 31))));
        assert_eq!(parse_period("12/03/2024..2024"), Some((d(2024, 3, 12), d(2024, 12, 31))));
        // Année sur deux chiffres : jj/mm/aa, mm/aa, aa.
        assert_eq!(parse_period("15/01/23..03/24"), Some((d(2023, 1, 15), d(2024, 3, 31))));
        assert_eq!(parse_period("24"), Some((d(2024, 1, 1), d(2024, 12, 31))));
        assert_eq!(parse_period("85").unwrap().0, d(1985, 1, 1));
        assert_eq!(parse_period("13/24"), None, "mois 13");
    }
}
