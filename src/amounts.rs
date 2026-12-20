//! Émetteur et montant d'un document (EDF, 84,20 €), trouvés dans son texte,
//! et totaux par étiquette (ou par émetteur) et par année.
//!
//! - Montant : le nombre en euros qui suit « Montant total à payer », « Total
//!   TTC », « Net à payer », « Montant prélevé »… Sans formule claire, rien
//!   n'est proposé (mieux vaut rien qu'un montant faux).
//! - Émetteur : le premier nom connu du texte (début de la première page
//!   d'abord) : noms déjà saisis dans la base, corrections retenues, puis une
//!   liste de noms courants (EDF, Engie, Orange, MAAF, CPAM…).
//!
//! Les montants sont gardés en centimes (`i64`).
use crate::model::Document;
use crate::query::normalize;
use chrono::Datelike;
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// Émetteur et montant d'un document.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct Expense {
    /// Émetteur (« EDF ») ; vide : aucun.
    pub issuer: String,
    /// Montant en centimes.
    pub amount: Option<i64>,
    /// La proposition trouvée dans le texte a été écartée : ne plus la proposer.
    pub proposal_dismissed: bool,
}

impl Expense {
    pub fn is_empty(&self) -> bool {
        self.issuer.trim().is_empty() && self.amount.is_none()
    }

    /// Valeur de la colonne `documents.amount` : '' (aucun), 'none'
    /// (proposition écartée) ou le montant en centimes.
    pub fn amount_column(&self) -> String {
        match self.amount {
            Some(cents) => cents.to_string(),
            None if self.proposal_dismissed => "none".into(),
            None => String::new(),
        }
    }

    pub fn from_columns(issuer: &str, amount: &str) -> Self {
        Self {
            issuer: issuer.to_string(),
            amount: amount.parse().ok(),
            proposal_dismissed: amount == "none",
        }
    }
}

/// Ce que Papier a trouvé dans le texte.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Found {
    /// Émetteur proposé, et le texte qui l'a fait reconnaître (normalisé).
    pub issuer: Option<(String, String)>,
    /// Montant proposé, en centimes.
    pub amount: Option<i64>,
}

impl Found {
    pub fn is_empty(&self) -> bool {
        self.issuer.is_none() && self.amount.is_none()
    }
}

/// Formules qui annoncent le montant à retenir (sans accents, minuscules).
const STRONG_WORDS: &[&str] = &[
    "montant total a payer", "total a payer", "net a payer", "montant a payer", "somme a payer",
    "reste a payer", "solde a payer", "montant total ttc", "total ttc", "montant ttc", "montant preleve",
    "montant qui sera preleve", "sera preleve", "montant du", "montant a regler", "total a regler",
    "montant de votre facture", "total de votre facture", "total facture", "montant de la facture",
    "montant de l'echeance", "montant de la cotisation", "cotisation annuelle", "montant rembourse",
    "net paye", "votre impot", "impot net", "reste a payer", "a payer",
    "amount due", "total due", "balance due", "total to pay", "amount to pay", "total amount due",
    "zu zahlen", "zahlbetrag", "gesamtbetrag", "rechnungsbetrag", "endbetrag",
    "total a pagar", "importe total", "importe a pagar",
    "totale da pagare", "importo totale", "importo da pagare",
];

/// Formules plus vagues : le plus grand montant qui les suit.
const WEAK_WORDS: &[&str] = &["montant total", "total", "montant", "amount", "betrag", "importe", "importo", "totale"];

/// Distance maximale (en caractères) entre la formule et le montant.
const WINDOW: usize = 70;

/// Noms courants : (nom affiché, textes qui le font reconnaître, sans accents).
const KNOWN_ISSUERS: &[(&str, &[&str])] = &[
    ("EDF", &["edf", "electricite de france"]),
    ("Engie", &["engie", "gaz de france"]),
    ("TotalEnergies", &["totalenergies", "total energies", "total direct energie"]),
    ("Ekwateur", &["ekwateur"]),
    ("Eni", &["eni gas", "eni plenitude"]),
    ("Vattenfall", &["vattenfall"]),
    ("Mint Énergie", &["mint energie"]),
    ("GRDF", &["grdf"]),
    ("Enedis", &["enedis"]),
    ("Veolia", &["veolia"]),
    ("Suez", &["suez", "eau du grand lyon"]),
    ("Saur", &["saur"]),
    ("Eau de Paris", &["eau de paris"]),
    ("Orange", &["orange sa", "orange.fr", "service client orange", "orange"]),
    ("Sosh", &["sosh"]),
    ("Free", &["free mobile", "freebox", "free telecom", "free sas"]),
    ("SFR", &["sfr"]),
    ("RED by SFR", &["red by sfr"]),
    ("Bouygues Telecom", &["bouygues telecom", "bbox"]),
    ("B&You", &["b&you"]),
    ("Canal+", &["canal+", "groupe canal"]),
    ("MAAF", &["maaf"]),
    ("MACIF", &["macif"]),
    ("MAIF", &["maif"]),
    ("MMA", &["mma iard", "mma"]),
    ("AXA", &["axa"]),
    ("Allianz", &["allianz"]),
    ("Groupama", &["groupama"]),
    ("Matmut", &["matmut"]),
    ("GMF", &["gmf"]),
    ("Generali", &["generali"]),
    ("April", &["april sante", "april assurances"]),
    ("Direct Assurance", &["direct assurance"]),
    ("Harmonie Mutuelle", &["harmonie mutuelle"]),
    ("MGEN", &["mgen"]),
    ("Malakoff Humanis", &["malakoff humanis", "malakoff mederic"]),
    ("AG2R La Mondiale", &["ag2r"]),
    ("Assurance Maladie", &["cpam", "assurance maladie", "ameli"]),
    ("CAF", &["caisse d'allocations familiales", "caf.fr"]),
    ("Impôts (DGFiP)", &["impots.gouv", "finances publiques", "dgfip", "direction generale des finances"]),
    ("URSSAF", &["urssaf"]),
    ("France Travail", &["france travail", "pole emploi"]),
    ("Retraite (CNAV)", &["cnav", "assurance retraite"]),
    ("BNP Paribas", &["bnp paribas", "bnp"]),
    ("Société Générale", &["societe generale"]),
    ("Crédit Agricole", &["credit agricole"]),
    ("Crédit Mutuel", &["credit mutuel"]),
    ("CIC", &["cic"]),
    ("LCL", &["lcl", "credit lyonnais"]),
    ("Caisse d'Épargne", &["caisse d'epargne"]),
    ("Banque Populaire", &["banque populaire"]),
    ("La Banque Postale", &["banque postale"]),
    ("Boursorama", &["boursorama", "boursobank"]),
    ("ING", &["ing direct", "ing bank"]),
    ("Fortuneo", &["fortuneo"]),
    ("Hello bank!", &["hello bank"]),
    ("Cofidis", &["cofidis"]),
    ("Cetelem", &["cetelem"]),
    ("Amazon", &["amazon"]),
    ("Fnac", &["fnac"]),
    ("Darty", &["darty"]),
    ("Boulanger", &["boulanger"]),
    ("Leroy Merlin", &["leroy merlin"]),
    ("Castorama", &["castorama"]),
    ("IKEA", &["ikea"]),
    ("Ixina", &["ixina"]),
    ("SNCF", &["sncf"]),
    ("Air France", &["air france"]),
    ("Netflix", &["netflix"]),
    ("Doctolib", &["doctolib"]),
    ("La Poste", &["la poste", "colissimo"]),
];

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
}

/// Positions (en octets) où `needle` apparaît dans `text` comme mot entier.
fn word_positions<'a>(text: &'a str, needle: &'a str) -> impl Iterator<Item = usize> + 'a {
    text.match_indices(needle).map(|(i, _)| i).filter(move |&i| {
        let before = text[..i].chars().next_back();
        let after = text[i + needle.len()..].chars().next();
        before.is_none_or(|c| !is_word_char(c)) && after.is_none_or(|c| !is_word_char(c))
    })
}

/// Montant écrit à la position `i` (début d'un nombre) : (centimes, fin,
/// avec centimes, devise collée). `1 234,56`, `1.234,56`, `1,234.56`, `84,20`, `84 €`.
fn amount_at(chars: &[char], i: usize) -> Option<(i64, usize, bool, bool)> {
    let digit = |k: usize| chars.get(k).is_some_and(|c| c.is_ascii_digit());
    if !digit(i) || (i > 0 && (chars[i - 1].is_ascii_digit() || chars[i - 1] == ',' || chars[i - 1] == '.')) {
        return None;
    }
    let mut k = i;
    let mut units: i64 = 0;
    let mut first = 0;
    while digit(k) {
        units = units.checked_mul(10)?.checked_add(i64::from(chars[k].to_digit(10)?))?;
        k += 1;
        first += 1;
    }
    if first > 9 {
        return None;
    }
    // Milliers : groupes de 3 chiffres, seulement après un premier groupe de 1 à 3.
    let mut thousands_sep: Option<char> = None;
    if first <= 3 {
        loop {
            let Some(&sep) = chars.get(k) else { break };
            if !matches!(sep, ' ' | '.' | ',' | '\'' | '\u{a0}' | '\u{202f}') || thousands_sep.is_some_and(|s| s != sep) {
                break;
            }
            if !(digit(k + 1) && digit(k + 2) && digit(k + 3) && !digit(k + 4)) {
                break;
            }
            // « 1.234,56 » ou « 1 234 » : groupe de milliers ; « 84.200 » seul reste ambigu, accepté.
            // Mais « 12,345 » suivi de rien : en français, 3 décimales n'existent pas pour un montant.
            thousands_sep = Some(sep);
            units = units * 1000 + chars[k + 1..k + 4].iter().map(|c| i64::from(c.to_digit(10).unwrap_or(0))).fold(0, |a, d| a * 10 + d);
            k += 4;
        }
    }
    let mut cents = units.checked_mul(100)?;
    let mut decimals = false;
    if let Some(&sep) = chars.get(k) {
        if matches!(sep, ',' | '.')
            && Some(sep) != thousands_sep
            && digit(k + 1)
            && digit(k + 2)
            && !digit(k + 3)
            && !(matches!(chars.get(k + 3), Some('.' | ',' | '/')) && digit(k + 4))
        {
            cents += i64::from(chars[k + 1].to_digit(10)?) * 10 + i64::from(chars[k + 2].to_digit(10)?);
            decimals = true;
            k += 3;
        }
    }
    // Une date (« 15/03 », « 15.03.2024 ») ou un nombre collé à une lettre n'est pas un montant.
    if matches!(chars.get(k), Some('/')) || chars.get(k).is_some_and(|c| c.is_alphanumeric() && *c != 'e') {
        return None;
    }
    let after: String = chars[k..chars.len().min(k + 6)].iter().collect();
    let after = after.trim_start();
    let currency_after = after.starts_with('€')
        || after.starts_with("eur") // eur, euro, euros
        || (k < chars.len() && chars[k] == 'e' && !chars.get(k + 1).is_some_and(|c| c.is_alphanumeric()));
    let before: String = chars[i.saturating_sub(5)..i].iter().collect();
    let before = before.trim_end();
    let currency_before = before.ends_with('€') || before.ends_with("eur");
    // Un nombre collé à une lettre autre que « e » (euro mal lu) : écarté plus haut.
    if !decimals && thousands_sep == Some('.') && !currency_after && !currency_before {
        return None;
    }
    Some((cents, k, decimals, currency_after || currency_before))
}

/// Tous les montants du texte normalisé : (position en caractères, centimes, devise collée).
fn amounts_in(chars: &[char]) -> Vec<(usize, i64, bool)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match amount_at(chars, i) {
            Some((cents, end, decimals, currency)) if decimals || currency => {
                out.push((i, cents, currency));
                i = end;
            }
            Some((_, end, ..)) => i = end.max(i + 1),
            None => i += 1,
        }
    }
    out
}

/// Montant annoncé par une formule (« Montant total à payer : 84,20 € »).
pub fn detect_amount(text: &str) -> Option<i64> {
    let normalized = normalize(text);
    let chars: Vec<char> = normalized.chars().collect();
    // Index octet → caractère (les formules sont trouvées par octets).
    let char_index: HashMap<usize, usize> = normalized.char_indices().enumerate().map(|(ci, (bi, _))| (bi, ci)).collect();
    let amounts = amounts_in(&chars);
    let after = |word: &str| -> Vec<i64> {
        let mut out = Vec::new();
        for byte in word_positions(&normalized, word) {
            let Some(&start) = char_index.get(&byte) else { continue };
            let start = start + word.chars().count();
            if let Some(&(_, cents, _)) = amounts.iter().find(|(pos, cents, _)| *pos >= start && *pos <= start + WINDOW && *cents > 0) {
                out.push(cents);
            }
        }
        out
    };
    for word in STRONG_WORDS {
        if let Some(&cents) = after(word).first() {
            return Some(cents);
        }
    }
    WEAK_WORDS.iter().flat_map(|word| after(word)).max()
}

/// Montants en euros lus dans le texte (devise ou centimes), sans doublon,
/// dans l'ordre du texte : choix proposés lors d'une correction.
pub fn amounts_read(text: &str, limit: usize) -> Vec<i64> {
    let chars: Vec<char> = normalize(text).chars().collect();
    let mut out: Vec<i64> = Vec::new();
    for (_, cents, currency) in amounts_in(&chars) {
        if currency && cents > 0 && !out.contains(&cents) {
            out.push(cents);
        }
    }
    if out.len() < limit {
        for (_, cents, _) in amounts_in(&chars) {
            if cents > 0 && !out.contains(&cents) {
                out.push(cents);
            }
        }
    }
    out.truncate(limit);
    out
}

/// Ce qui fait reconnaître un émetteur : corrections retenues (texte → nom),
/// émetteurs déjà saisis dans la base.
#[derive(Clone, Debug, Default)]
pub struct IssuerHints {
    pub aliases: Vec<(String, String)>,
    pub known: Vec<String>,
}

/// Émetteur trouvé dans le texte : (nom, texte reconnu normalisé).
pub fn detect_issuer<'a>(texts: impl IntoIterator<Item = &'a str>, hints: &IssuerHints) -> Option<(String, String)> {
    // Candidats : (texte cherché, nom, rang) ; rang 0 = correction, 1 = base, 2 = liste.
    let mut candidates: Vec<(String, String, u8)> = Vec::new();
    for (found, issuer) in &hints.aliases {
        let key = normalize(found);
        if key.chars().count() >= 2 {
            candidates.push((key, issuer.clone(), 0));
        }
    }
    for issuer in &hints.known {
        let key = normalize(issuer);
        if key.chars().count() >= 2 {
            candidates.push((key, issuer.clone(), 1));
        }
    }
    for (name, patterns) in KNOWN_ISSUERS {
        // Un nom déjà saisi autrement dans la base (« Edf ») garde son écriture.
        let shown = hints
            .known
            .iter()
            .find(|k| normalize(k) == normalize(name))
            .cloned()
            .unwrap_or_else(|| name.to_string());
        for pattern in *patterns {
            candidates.push((pattern.to_string(), shown.clone(), 2));
        }
    }
    for text in texts {
        let normalized = normalize(text);
        let best = candidates
            .iter()
            .filter_map(|(key, name, rank)| word_positions(&normalized, key).next().map(|pos| (pos, *rank, std::cmp::Reverse(key.len()), key, name)))
            .min();
        if let Some((_, _, _, key, name)) = best {
            return Some((name.clone(), key.clone()));
        }
    }
    None
}

/// Émetteur et montant trouvés dans le texte des pages.
pub fn detect<'a>(pages: impl IntoIterator<Item = &'a str> + Clone, hints: &IssuerHints) -> Found {
    let text = pages.clone().into_iter().collect::<Vec<_>>().join("\n");
    Found { issuer: detect_issuer(pages, hints), amount: detect_amount(&text) }
}

/// Montant écrit selon la langue de l'interface (« 1 234,56 € », « €1,234.56 »).
pub fn format_amount(cents: i64) -> String {
    format_amount_in(crate::i18n::current(), cents)
}

pub fn format_amount_in(lang: crate::i18n::Lang, cents: i64) -> String {
    use crate::i18n::Lang;
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    let (units, rest) = (cents / 100, cents % 100);
    let (group, decimal) = match lang {
        Lang::En => (',', '.'),
        Lang::Fr => ('\u{202f}', ','),
        Lang::De | Lang::Es | Lang::It => ('.', ','),
    };
    let digits = units.to_string();
    let mut grouped = String::new();
    for (n, c) in digits.chars().enumerate() {
        if n > 0 && (digits.len() - n) % 3 == 0 {
            grouped.push(group);
        }
        grouped.push(c);
    }
    match lang {
        Lang::En => format!("{sign}€{grouped}{decimal}{rest:02}"),
        _ => format!("{sign}{grouped}{decimal}{rest:02}\u{a0}€"),
    }
}

/// Montant pour un tableur (sans séparateur de milliers ni devise).
pub fn plain_amount(cents: i64, decimal: char) -> String {
    let sign = if cents < 0 { "-" } else { "" };
    let cents = cents.unsigned_abs();
    format!("{sign}{}{decimal}{:02}", cents / 100, cents % 100)
}

/// Montant tapé à la main : « 84,20 », « 84.2 », « 1 234,56 € », « 1.234,56 ».
pub fn parse_amount(input: &str) -> Option<i64> {
    let cleaned: String = input
        .trim()
        .trim_end_matches(['€', ' '])
        .trim_start_matches('€')
        .trim_end_matches("EUR")
        .trim_end_matches("eur")
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '\'')
        .collect();
    if cleaned.is_empty() {
        return None;
    }
    let (negative, cleaned) = match cleaned.strip_prefix('-') {
        Some(rest) => (true, rest.to_string()),
        None => (false, cleaned),
    };
    // Le dernier séparateur suivi de 1 ou 2 chiffres est la virgule décimale ;
    // les autres sont des séparateurs de milliers.
    let last = cleaned.rfind([',', '.']);
    let (whole, fraction) = match last {
        Some(i) if cleaned.len() - i - 1 <= 2 => (&cleaned[..i], &cleaned[i + 1..]),
        _ => (cleaned.as_str(), ""),
    };
    let whole: String = whole.chars().filter(|c| *c != '.' && *c != ',').collect();
    if whole.is_empty() && fraction.is_empty() {
        return None;
    }
    if !whole.chars().all(|c| c.is_ascii_digit()) || !fraction.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let units: i64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    let fraction: i64 = match fraction.len() {
        0 => 0,
        1 => fraction.parse::<i64>().ok()? * 10,
        _ => fraction.parse().ok()?,
    };
    let cents = units.checked_mul(100)?.checked_add(fraction)?;
    Some(if negative { -cents } else { cents })
}

/// Comment regrouper les totaux.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Grouping {
    #[default]
    Tag,
    Issuer,
}

/// Une case du tableau : documents d'un groupe pour une année.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cell {
    pub total: i64,
    /// Positions (dans la liste des documents) de ceux qui ont un montant.
    pub documents: Vec<usize>,
    /// Ceux du même groupe et de la même année qui n'ont pas de montant.
    pub missing: Vec<usize>,
}

/// Une ligne : étiquette (ou émetteur), avec le détail par émetteur.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    /// Identifiant de l'étiquette ('' : sans étiquette), ou nom de l'émetteur.
    pub key: String,
    pub name: String,
    pub color: Option<String>,
    pub cells: BTreeMap<i32, Cell>,
    pub details: Vec<Row>,
}

impl Row {
    pub fn count(&self) -> usize {
        self.cells.values().map(|c| c.documents.len()).sum()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Table {
    pub years: Vec<i32>,
    pub rows: Vec<Row>,
    /// Total de chaque année (chaque document compté une fois).
    pub totals: BTreeMap<i32, i64>,
    pub with_amount: usize,
    /// Documents sans montant comptés dans les lignes (voir `Cell::missing`).
    pub without_amount: usize,
}

/// Clé d'un émetteur (« EDF » et « edf » vont ensemble).
fn issuer_key(issuer: &str) -> String {
    crate::query::tag_key(issuer)
}

/// Tableau des totaux. `year_of` donne l'année d'un document (date du
/// document, à défaut d'import). Sans étiquette : `no_tag` ; sans émetteur : `no_issuer`.
pub fn table(docs: &[Document], grouping: Grouping, year_of: impl Fn(&Document) -> i32, no_tag: &str, no_issuer: &str) -> Table {
    let years_of: Vec<i32> = docs.iter().map(&year_of).collect();
    let issuer_name = |doc: &Document| {
        let issuer = doc.expense.issuer.trim();
        if issuer.is_empty() { no_issuer.to_string() } else { issuer.to_string() }
    };
    // Lignes : clé → (nom, couleur, documents).
    let mut groups: BTreeMap<String, (String, Option<String>, Vec<usize>)> = BTreeMap::new();
    for (i, doc) in docs.iter().enumerate() {
        match grouping {
            Grouping::Tag => {
                if doc.tags.is_empty() {
                    if doc.expense.amount.is_some() {
                        groups.entry(String::new()).or_insert_with(|| (no_tag.to_string(), None, Vec::new())).2.push(i);
                    }
                }
                for tag in &doc.tags {
                    groups.entry(tag.id.clone()).or_insert_with(|| (tag.name.clone(), Some(tag.color.clone()), Vec::new())).2.push(i);
                }
            }
            Grouping::Issuer => {
                // Sans émetteur ni montant : rien à compter.
                if doc.expense.amount.is_none() && doc.expense.issuer.trim().is_empty() {
                    continue;
                }
                let name = issuer_name(doc);
                let key = if doc.expense.issuer.trim().is_empty() { String::new() } else { issuer_key(&name) };
                groups.entry(key).or_insert_with(|| (name, None, Vec::new())).2.push(i);
            }
        }
    }
    let fill = |members: &[usize]| -> BTreeMap<i32, Cell> {
        let mut cells: BTreeMap<i32, Cell> = BTreeMap::new();
        for &i in members {
            let cell = cells.entry(years_of[i]).or_default();
            match docs[i].expense.amount {
                Some(cents) => {
                    cell.total += cents;
                    cell.documents.push(i);
                }
                None => cell.missing.push(i),
            }
        }
        cells
    };
    let mut rows = Vec::new();
    let mut counted_missing = BTreeSet::new();
    for (key, (name, color, members)) in groups {
        // Une ligne n'apparaît que si au moins un de ses documents a un montant.
        if !members.iter().any(|&i| docs[i].expense.amount.is_some()) {
            continue;
        }
        let mut cells = fill(&members);
        // Une année sans aucun montant n'a pas de case.
        cells.retain(|_, cell| !cell.documents.is_empty());
        for cell in cells.values() {
            counted_missing.extend(cell.missing.iter().copied());
        }
        let mut details = Vec::new();
        if grouping == Grouping::Tag {
            let mut by_issuer: BTreeMap<String, (String, Vec<usize>)> = BTreeMap::new();
            for &i in members.iter().filter(|&&i| docs[i].expense.amount.is_some()) {
                let name = issuer_name(&docs[i]);
                let key = if docs[i].expense.issuer.trim().is_empty() { String::new() } else { issuer_key(&name) };
                by_issuer.entry(key).or_insert_with(|| (name, Vec::new())).1.push(i);
            }
            for (key, (name, members)) in by_issuer {
                details.push(Row { key, name, color: None, cells: fill(&members), details: Vec::new() });
            }
            details.sort_by(|a, b| b.cells.values().map(|c| c.total).sum::<i64>().cmp(&a.cells.values().map(|c| c.total).sum::<i64>()).then(a.name.cmp(&b.name)));
        }
        rows.push(Row { key, name, color, cells, details });
    }
    // Lignes : par nom, « sans étiquette » (ou « sans émetteur ») à la fin.
    rows.sort_by(|a, b| a.key.is_empty().cmp(&b.key.is_empty()).then_with(|| normalize(&a.name).cmp(&normalize(&b.name))));
    let mut totals: BTreeMap<i32, i64> = BTreeMap::new();
    let mut with_amount = 0;
    for (i, doc) in docs.iter().enumerate() {
        if let Some(cents) = doc.expense.amount {
            *totals.entry(years_of[i]).or_default() += cents;
            with_amount += 1;
        }
    }
    let years = totals.keys().copied().collect();
    Table { years, rows, totals, with_amount, without_amount: counted_missing.len() }
}

/// Fichier CSV (tableur) : une ligne par document qui a un montant, du plus
/// ancien au plus récent. Séparateur « ; » et virgule décimale, sauf en anglais.
pub fn csv(docs: &[Document], date_of: impl Fn(&Document) -> chrono::NaiveDate, headers: [&str; 5]) -> String {
    let english = crate::i18n::current() == crate::i18n::Lang::En;
    let (separator, decimal) = if english { (',', '.') } else { (';', ',') };
    let quote = |value: &str| {
        if value.contains([separator, '"', '\n', '\r']) {
            format!("\"{}\"", value.replace('"', "\"\""))
        } else {
            value.to_string()
        }
    };
    let mut rows: Vec<(chrono::NaiveDate, &Document)> = docs.iter().filter(|d| d.expense.amount.is_some()).map(|d| (date_of(d), d)).collect();
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.title.cmp(&b.1.title)));
    // BOM : Excel reconnaît l'UTF-8 (accents).
    let mut out = String::from("\u{feff}");
    out.push_str(&headers.iter().map(|h| quote(h)).collect::<Vec<_>>().join(&separator.to_string()));
    out.push_str("\r\n");
    for (date, doc) in rows {
        let tags = doc.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(", ");
        let fields = [
            date.format("%Y-%m-%d").to_string(),
            quote(&doc.title),
            quote(doc.expense.issuer.trim()),
            plain_amount(doc.expense.amount.unwrap_or(0), decimal),
            quote(&tags),
        ];
        out.push_str(&fields.join(&separator.to_string()));
        out.push_str("\r\n");
    }
    out
}

/// Année d'un document pour les totaux.
pub fn year_of(doc: &Document) -> i32 {
    doc.reference_date().year()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Page, Tag};

    fn hints() -> IssuerHints {
        IssuerHints::default()
    }

    #[test]
    fn montant_d_une_facture() {
        let edf = "EDF\nFacture du 12/12/2026\nConsommation 70,17 €\nTVA 14,03 €\nMontant total à payer : 84,20 € TTC\nPrélevé le 28/12/2026";
        assert_eq!(detect_amount(edf), Some(8420));
        assert_eq!(detect_amount("Total HT 1 000,00 €  Total TTC 1 200,00 €"), Some(120000));
        assert_eq!(detect_amount("Net à payer avant impôt sur le revenu 2 145,32"), Some(214532));
        assert_eq!(detect_amount("Gesamtbetrag 1.234,56 EUR"), Some(123456));
        assert_eq!(detect_amount("Amount due: €1,234.56"), Some(123456));
        assert_eq!(detect_amount("Montant prélevé le 05/01/2027 : 61,30 €"), Some(6130));
        assert_eq!(detect_amount("Montant TTC 45 €"), Some(4500));
    }

    #[test]
    fn pas_de_montant_sans_formule_claire() {
        assert_eq!(detect_amount("Relevé de compte du 01/03/2024 au 31/03/2024"), None);
        assert_eq!(detect_amount("Contrat n° 12345 signé le 15.03.2024"), None);
        assert_eq!(detect_amount("Montant : voir au verso, référence 2024"), None);
        // Les formules vagues gardent le plus grand montant.
        assert_eq!(detect_amount("Total 12,00 € Montant 30,50 €"), Some(3050));
    }

    #[test]
    fn une_date_n_est_pas_un_montant() {
        assert_eq!(detect_amount("Total à payer le 15.03.2024 : 99,90 €"), Some(9990));
        assert_eq!(detect_amount("Montant dû au 15/03 : 12,30 €"), Some(1230));
    }

    #[test]
    fn emetteur() {
        let found = detect_issuer(["Électricité de France\nVotre facture"], &hints());
        assert_eq!(found.map(|f| f.0), Some("EDF".to_string()));
        // Le premier nom du texte gagne (la banque, pas le prélèvement cité).
        let bank = "BNP PARIBAS\nRelevé de compte\nPrélèvement EDF 84,20";
        assert_eq!(detect_issuer([bank], &hints()).map(|f| f.0), Some("BNP Paribas".to_string()));
        // « total » seul n'est pas « TotalEnergies ».
        assert_eq!(detect_issuer(["Total à payer 50,00 €\nTotalEnergies"], &hints()).map(|f| f.0), Some("TotalEnergies".to_string()));
        assert_eq!(detect_issuer(["Rien de connu ici"], &hints()), None);
        // Un émetteur déjà saisi dans la base est reconnu, avec son écriture.
        let hints = IssuerHints { aliases: vec![], known: vec!["Cuisines Dupont".into(), "Edf".into()] };
        assert_eq!(detect_issuer(["CUISINES DUPONT SARL"], &hints).map(|f| f.0), Some("Cuisines Dupont".to_string()));
        assert_eq!(detect_issuer(["edf"], &hints).map(|f| f.0), Some("Edf".to_string()));
        // Une correction retenue passe avant la liste.
        let hints = IssuerHints { aliases: vec![("electricite de france".into(), "EDF Pro".into())], known: vec![] };
        assert_eq!(detect_issuer(["Electricité de France"], &hints).map(|f| f.0), Some("EDF Pro".to_string()));
    }

    #[test]
    fn saisie_et_affichage() {
        assert_eq!(parse_amount("84,20"), Some(8420));
        assert_eq!(parse_amount("84.2"), Some(8420));
        assert_eq!(parse_amount("1 234,56 €"), Some(123456));
        assert_eq!(parse_amount("1.234,56"), Some(123456));
        assert_eq!(parse_amount("1,234.56"), Some(123456));
        assert_eq!(parse_amount("1234"), Some(123400));
        assert_eq!(parse_amount("abc"), None);
        assert_eq!(parse_amount(""), None);
        use crate::i18n::Lang;
        assert_eq!(format_amount_in(Lang::Fr, 181260), "1\u{202f}812,60\u{a0}€");
        assert_eq!(format_amount_in(Lang::En, 181260), "€1,812.60");
        assert_eq!(format_amount_in(Lang::De, 8420), "84,20\u{a0}€");
        assert_eq!(plain_amount(181260, ','), "1812,60");
    }

    fn doc(title: &str, tag: Option<&str>, issuer: &str, amount: Option<i64>, year: i32) -> Document {
        let mut doc = Document::new(title);
        doc.date_choice = crate::model::DateChoice::Set(chrono::NaiveDate::from_ymd_opt(year, 6, 1).unwrap());
        doc.pages.push(Page { id: title.into(), image: String::new(), ocr: String::new(), rotation: 0, crop: [0.0, 0.0, 1.0, 1.0], width: 1, height: 1 });
        if let Some(tag) = tag {
            doc.tags.push(Tag { id: tag.into(), name: tag.into(), color: "#000".into(), retention: Default::default() });
        }
        doc.expense = Expense { issuer: issuer.into(), amount, proposal_dismissed: false };
        doc
    }

    #[test]
    fn totaux_par_etiquette_et_par_annee() {
        let docs = vec![
            doc("a", Some("Énergie"), "EDF", Some(8420), 2026),
            doc("b", Some("Énergie"), "Engie", Some(6130), 2026),
            doc("c", Some("Énergie"), "edf", Some(10000), 2025),
            doc("d", Some("Énergie"), "Engie", None, 2026),
            doc("e", Some("Diplômes"), "", None, 2020),
            doc("f", None, "Amazon", Some(2999), 2026),
        ];
        let t = table(&docs, Grouping::Tag, year_of, "Sans étiquette", "Sans émetteur");
        assert_eq!(t.years, vec![2025, 2026]);
        assert_eq!(t.rows.len(), 2, "Diplômes n'a aucun montant : pas de ligne");
        let energy = &t.rows[0];
        assert_eq!(energy.name, "Énergie");
        assert_eq!(energy.cells[&2026].total, 14550);
        assert_eq!(energy.cells[&2026].missing, vec![3]);
        assert_eq!(energy.cells[&2025].total, 10000);
        // EDF et « edf » vont ensemble.
        assert_eq!(energy.details.len(), 2);
        assert_eq!(energy.details[0].name, "EDF");
        assert_eq!(energy.details[0].cells.values().map(|c| c.total).sum::<i64>(), 18420);
        assert_eq!(t.rows[1].name, "Sans étiquette");
        assert_eq!(t.totals[&2026], 8420 + 6130 + 2999);
        assert_eq!(t.with_amount, 4);
        assert_eq!(t.without_amount, 1);
        let t = table(&docs, Grouping::Issuer, year_of, "Sans étiquette", "Sans émetteur");
        let names: Vec<&str> = t.rows.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, vec!["Amazon", "EDF", "Engie"]);
        assert_eq!(t.rows[2].cells[&2026].missing, vec![3]);
    }

    #[test]
    fn tableur() {
        let docs = vec![doc("Facture; EDF", Some("Énergie"), "EDF", Some(8420), 2026), doc("x", None, "", None, 2026)];
        let text = csv(&docs, |d| d.reference_date(), ["Date", "Titre", "Émetteur", "Montant", "Étiquettes"]);
        assert_eq!(text, "\u{feff}Date;Titre;Émetteur;Montant;Étiquettes\r\n2026-06-01;\"Facture; EDF\";EDF;84,20;Énergie\r\n");
    }
}
