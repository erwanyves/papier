//! Durées de conservation par étiquette (« Impôts : garder 3 ans ») et
//! documents qui peuvent être jetés. Rien n'est jamais supprimé ici : on
//! calcule seulement ce qui est proposé dans la fenêtre « Peut être jeté ».

use chrono::{Months, NaiveDate};
use serde::{Deserialize, Serialize};

use crate::model::{Document, Tag};

/// Durée de conservation d'une étiquette. `months: None` : pour toujours
/// (valeur par défaut). Sinon : `months` mois après la date du document
/// (date d'import à défaut), ou après l'échéance si `after_deadline`
/// (`months: Some(0)` + `after_deadline` : jusqu'à l'échéance).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Retention {
    pub months: Option<u32>,
    pub after_deadline: bool,
    /// Durée choisie (même « pour toujours ») : plus de durée habituelle proposée.
    #[serde(default)]
    pub chosen: bool,
}

/// Durées proposées, en mois.
pub const CHOICES: [u32; 9] = [6, 12, 24, 36, 60, 72, 120, 360, 0];

impl Retention {
    pub const FOREVER: Retention = Retention { months: None, after_deadline: false, chosen: false };
    /// « Pour toujours » choisi exprès.
    pub const ALWAYS: Retention = Retention { months: None, after_deadline: false, chosen: true };

    pub fn new(months: u32, after_deadline: bool) -> Self {
        Self { months: Some(months), after_deadline: after_deadline || months == 0, chosen: true }
    }

    pub fn is_forever(&self) -> bool {
        self.months.is_none()
    }

    /// Colonne `tags.retention` : '' (toujours, jamais réglée), « always »
    /// (toujours, choisi), « 36 », « 24@deadline ».
    pub fn from_column(text: &str) -> Self {
        let text = text.trim();
        if text == "always" {
            return Self::ALWAYS;
        }
        let (number, after_deadline) = match text.strip_suffix("@deadline") {
            Some(number) => (number, true),
            None => (text, false),
        };
        match number.parse::<u32>() {
            Ok(months) if months > 0 || after_deadline => Self::new(months, after_deadline),
            _ => Self::FOREVER,
        }
    }

    pub fn to_column(&self) -> String {
        match (self.months, self.after_deadline) {
            (None, _) if self.chosen => "always".into(),
            (None, _) => String::new(),
            (Some(months), true) => format!("{months}@deadline"),
            (Some(months), false) => months.to_string(),
        }
    }

    /// Date à partir de laquelle un document peut être jeté pour cette
    /// étiquette ; None : à garder (pour toujours, ou sans échéance quand la
    /// durée part de l'échéance). `date` : date de référence du document.
    pub fn until(&self, doc: &Document, date: impl FnOnce() -> NaiveDate) -> Option<NaiveDate> {
        let months = self.months?;
        let start = if self.after_deadline { doc.deadline.date? } else { date() };
        start.checked_add_months(Months::new(months))
    }

    /// « garder 3 ans », « garder 2 ans après l'échéance »…
    pub fn describe(&self) -> String {
        match (self.months, self.after_deadline) {
            (None, _) => crate::t!("keep forever").to_string(),
            (Some(0), _) => crate::t!("keep until the deadline").to_string(),
            (Some(months), true) => crate::t!("keep {duration} after the deadline", duration = duration(months)),
            (Some(months), false) => crate::t!("keep {duration}", duration = duration(months)),
        }
    }
}

/// « 6 mois », « 1 an », « 3 ans ».
pub fn duration(months: u32) -> String {
    if months % 12 == 0 && months >= 12 {
        if months == 12 {
            crate::t!("1 year").to_string()
        } else {
            crate::t!("{count} years", count = months / 12)
        }
    } else {
        crate::t!("{count} months", count = months)
    }
}

/// Pourquoi un document peut être jeté : à partir de quand, et l'étiquette
/// qui le garde le plus longtemps.
#[derive(Clone, Debug, PartialEq)]
pub struct Expiry {
    pub date: NaiveDate,
    pub tag: Tag,
}

/// Date à partir de laquelle le document peut être jeté. None : à garder
/// (gardé à la main, sans étiquette, une étiquette sans durée, ou une durée
/// qui part d'une échéance absente). Plusieurs étiquettes : la plus longue.
pub fn expiry(doc: &Document, date: impl FnOnce() -> NaiveDate) -> Option<Expiry> {
    if doc.retention_keep || doc.tags.is_empty() {
        return None;
    }
    let mut reference: Option<NaiveDate> = None;
    let mut date = Some(date);
    let mut latest: Option<Expiry> = None;
    for tag in &doc.tags {
        let until = tag.retention.until(doc, || {
            *reference.get_or_insert_with(|| (date.take().expect("date calculée une fois"))())
        })?;
        if latest.as_ref().is_none_or(|e| until > e.date) {
            latest = Some(Expiry { date: until, tag: tag.clone() });
        }
    }
    latest
}

/// Le document peut être jeté aujourd'hui (`today`) : sa durée est dépassée.
pub fn discardable(doc: &Document, today: NaiveDate, date: impl FnOnce() -> NaiveDate) -> Option<Expiry> {
    expiry(doc, date).filter(|e| e.date <= today)
}

/// Document proposé dans la fenêtre « Peut être jeté ».
#[derive(Clone, Debug, PartialEq)]
pub struct Candidate {
    pub id: String,
    pub expiry: Expiry,
}

/// Documents dont la durée est dépassée, groupés par étiquette (dans l'ordre
/// des noms), du plus ancien au plus récent dans chaque groupe.
pub fn candidates(docs: &[Document], today: NaiveDate) -> Vec<Candidate> {
    let mut found: Vec<Candidate> = docs
        .iter()
        .filter_map(|doc| {
            discardable(doc, today, || doc.reference_date()).map(|expiry| Candidate { id: doc.id.clone(), expiry })
        })
        .collect();
    found.sort_by(|a, b| {
        crate::query::tag_key(&a.expiry.tag.name)
            .cmp(&crate::query::tag_key(&b.expiry.tag.name))
            .then(a.expiry.date.cmp(&b.expiry.date))
    });
    found
}

/// Calcul gardé en mémoire : refait seulement quand un document, une
/// étiquette ou le jour change (la date lue dans le texte coûte cher).
#[derive(Default)]
pub struct CandidateCache {
    key: u64,
    candidates: Vec<Candidate>,
}

impl CandidateCache {
    pub fn get(&mut self, docs: &[Document], today: NaiveDate) -> &[Candidate] {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        today.hash(&mut h);
        docs.len().hash(&mut h);
        for doc in docs {
            doc.id.hash(&mut h);
            doc.retention_keep.hash(&mut h);
            if doc.retention_keep || doc.tags.iter().all(|t| t.retention.is_forever()) {
                continue;
            }
            doc.title.hash(&mut h);
            doc.date_choice.hash(&mut h);
            doc.deadline.date.hash(&mut h);
            doc.created_at.hash(&mut h);
            for tag in &doc.tags {
                tag.id.hash(&mut h);
                tag.name.hash(&mut h);
                tag.retention.hash(&mut h);
            }
            for page in &doc.pages {
                page.id.hash(&mut h);
                page.ocr.len().hash(&mut h);
            }
        }
        let key = h.finish();
        if key != self.key || (self.key == 0 && self.candidates.is_empty()) {
            self.key = key;
            self.candidates = candidates(docs, today);
        }
        &self.candidates
    }
}

/// Durées habituelles (règles françaises courantes), proposées d'après le nom
/// de l'étiquette ; elles restent modifiables. Le premier mot qui commence par
/// une des racines l'emporte.
const USUAL: [(&[&str], u32, bool); 8] = [
    (&["impot", "fiscal", "tax", "steuer", "impuest", "impost", "tribut"], 36, false),
    (&["banque", "bancaire", "releve", "bank", "banca", "banco", "kontoausz"], 60, false),
    (&["energie", "electricite", "gaz", "edf", "engie", "eau", "eaux", "energy", "electricity", "water", "strom", "energia", "luce", "agua", "acqua"], 60, false),
    (&["telephone", "internet", "mobile", "portable", "phone", "telefon", "handy", "telefono"], 12, false),
    (&["loyer", "quittance", "rent", "miete", "alquiler", "affitto"], 36, false),
    (&["sante", "mutuelle", "remboursement", "health", "gesundheit", "krankenkasse", "salud", "salute"], 24, false),
    (&["assurance", "insurance", "versicherung", "seguro", "assicurazion"], 24, true),
    (&["garantie", "warranty", "guarantee", "garantia", "garanzia"], 0, true),
];

/// Durée habituelle pour une étiquette de ce nom, s'il y en a une.
/// Durée habituelle à proposer pour cette étiquette : seulement si aucune
/// durée n'a encore été choisie.
pub fn usual_for(tag: &Tag) -> Option<Retention> {
    if tag.retention.chosen {
        return None;
    }
    usual(&tag.name)
}

pub fn usual(name: &str) -> Option<Retention> {
    let normal = crate::query::normalize(name);
    let words: Vec<&str> = normal.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    USUAL.iter().find_map(|(roots, months, after_deadline)| {
        let short = |root: &&str| root.len() <= 3;
        let hit = words.iter().any(|word| {
            roots.iter().any(|root| if short(root) { word == root } else { word.starts_with(root) })
        });
        hit.then(|| Retention::new(*months, *after_deadline))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(name: &str, retention: Retention) -> Tag {
        Tag { id: name.into(), name: name.into(), color: "000".into(), retention }
    }

    fn day(y: i32, m: u32, d: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, d).unwrap()
    }

    #[test]
    fn colonne_aller_retour() {
        for retention in [Retention::FOREVER, Retention::ALWAYS, Retention::new(36, false), Retention::new(24, true), Retention::new(0, true)] {
            assert_eq!(Retention::from_column(&retention.to_column()), retention);
        }
        assert_eq!(Retention::from_column(""), Retention::FOREVER);
        assert_eq!(Retention::from_column("0"), Retention::FOREVER);
        assert_eq!(Retention::from_column("n'importe"), Retention::FOREVER);
    }

    #[test]
    fn la_plus_longue_l_emporte_et_toujours_garde() {
        let mut doc = Document::new("Avis");
        doc.date_choice = crate::model::DateChoice::Set(day(2021, 9, 14));
        assert_eq!(expiry(&doc, || doc.reference_date()), None, "sans étiquette : gardé");
        doc.tags.push(tag("Impôts", Retention::new(36, false)));
        assert_eq!(expiry(&doc, || doc.reference_date()).unwrap().date, day(2024, 9, 14));
        doc.tags.push(tag("Banque", Retention::new(60, false)));
        let e = expiry(&doc, || doc.reference_date()).unwrap();
        assert_eq!((e.date, e.tag.name.as_str()), (day(2026, 9, 14), "Banque"));
        assert!(discardable(&doc, day(2026, 12, 12), || doc.reference_date()).is_some());
        assert!(discardable(&doc, day(2026, 9, 13), || doc.reference_date()).is_none());
        doc.tags.push(tag("Diplômes", Retention::FOREVER));
        assert_eq!(expiry(&doc, || doc.reference_date()), None, "une étiquette sans durée garde");
        doc.tags.pop();
        doc.retention_keep = true;
        assert_eq!(expiry(&doc, || doc.reference_date()), None, "gardé à la main");
    }

    #[test]
    fn apres_l_echeance() {
        let mut doc = Document::new("Contrat");
        doc.tags.push(tag("Assurance", Retention::new(24, true)));
        assert_eq!(expiry(&doc, || day(2020, 1, 1)), None, "sans échéance : gardé");
        doc.deadline.date = Some(day(2023, 6, 30));
        assert_eq!(expiry(&doc, || day(2020, 1, 1)).unwrap().date, day(2025, 6, 30));
        doc.tags[0].retention = Retention::new(0, true);
        assert_eq!(expiry(&doc, || day(2020, 1, 1)).unwrap().date, day(2023, 6, 30));
    }

    #[test]
    fn durees_habituelles() {
        assert_eq!(usual("Impôts"), Some(Retention::new(36, false)));
        assert_eq!(usual("Relevés de compte"), Some(Retention::new(60, false)));
        assert_eq!(usual("Assurance habitation"), Some(Retention::new(24, true)));
        assert_eq!(usual("Garanties"), Some(Retention::new(0, true)));
        assert_eq!(usual("Eau"), Some(Retention::new(60, false)));
        assert_eq!(usual("Bureau"), None);
        assert_eq!(usual("Diplômes"), None);
    }

    #[test]
    fn textes() {
        assert_eq!(Retention::new(36, false).describe(), "garder 3 ans");
        assert_eq!(Retention::new(6, false).describe(), "garder 6 mois");
        assert_eq!(Retention::new(12, true).describe(), "garder 1 an après l'échéance");
        assert_eq!(Retention::new(0, true).describe(), "garder jusqu'à l'échéance");
    }
}
