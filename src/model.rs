use chrono::{DateTime, Datelike, Local, Utc};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const PALETTE: [&str; 8] = [
    "6B7C93", "7B68A6", "4C8B78", "C17E5E", "B66575", "578BAA", "B39654", "657B59",
];

#[derive(Clone, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub created_at: DateTime<Utc>,
    pub modified_at: DateTime<Utc>,
    pub pages: Vec<Page>,
    pub tags: Vec<Tag>,
    pub source_pdf: Option<String>,
    /// Collections dont le document fait partie (indépendantes des étiquettes).
    #[serde(default)]
    pub collections: Vec<Collection>,
    /// Date du document : lue dans le texte, sauf si elle a été choisie à la main.
    #[serde(default)]
    pub date_choice: DateChoice,
    /// Échéance (fin de garantie, renouvellement…) et son rappel.
    #[serde(default)]
    pub deadline: Deadline,
    /// « Le garder » dans « Peut être jeté » : ne plus le proposer.
    #[serde(default)]
    pub retention_keep: bool,
    /// Émetteur et montant (« EDF », 84,20 €), pour les totaux.
    #[serde(default)]
    pub expense: crate::amounts::Expense,
}

/// Délai de rappel par défaut avant une échéance, en jours.
pub const DEFAULT_NOTICE_DAYS: u32 = 30;

/// Délais de rappel proposés, en jours.
pub const NOTICE_CHOICES: [u32; 7] = [7, 14, 30, 60, 90, 180, 365];

/// Échéance d'un document : date qui compte (fin de garantie, expiration
/// d'une pièce d'identité, renouvellement d'un contrat…) et son rappel.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Deadline {
    /// Date de l'échéance (aucune : pas d'échéance).
    pub date: Option<chrono::NaiveDate>,
    /// Libellé facultatif (« fin de garantie », « à renouveler »).
    pub label: String,
    /// Le rappel commence ce nombre de jours avant l'échéance.
    pub notice_days: u32,
    /// Rappel repoussé : pas de bandeau au lancement avant cette date.
    pub snoozed_until: Option<chrono::NaiveDate>,
    /// L'échéance trouvée dans le texte a été écartée : ne plus la proposer.
    pub proposal_dismissed: bool,
}

impl Default for Deadline {
    fn default() -> Self {
        Self { date: None, label: String::new(), notice_days: DEFAULT_NOTICE_DAYS, snoozed_until: None, proposal_dismissed: false }
    }
}

/// Où en est une échéance par rapport à aujourd'hui.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeadlineState {
    /// Plus tard que le délai de rappel.
    Later,
    /// Dans le délai de rappel (ou le jour même).
    Soon,
    /// Dépassée.
    Passed,
}

impl Deadline {
    /// Valeur de la colonne `documents.deadline` : '' (aucune), 'none'
    /// (proposition écartée) ou 'AAAA-MM-JJ'.
    pub fn date_column(&self) -> String {
        match self.date {
            Some(date) => date.format("%Y-%m-%d").to_string(),
            None if self.proposal_dismissed => "none".into(),
            None => String::new(),
        }
    }

    pub fn from_columns(date: &str, label: &str, notice_days: i64, snoozed: &str) -> Self {
        let parse = |s: &str| chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
        Self {
            date: parse(date),
            label: label.to_string(),
            notice_days: u32::try_from(notice_days).unwrap_or(DEFAULT_NOTICE_DAYS),
            snoozed_until: parse(snoozed),
            proposal_dismissed: date == "none",
        }
    }

    /// Premier jour du rappel.
    pub fn reminder_start(&self) -> Option<chrono::NaiveDate> {
        self.date.map(|date| date - chrono::Duration::days(i64::from(self.notice_days)))
    }

    pub fn state(&self, today: chrono::NaiveDate) -> Option<DeadlineState> {
        let date = self.date?;
        Some(if date < today {
            DeadlineState::Passed
        } else if self.reminder_start().is_some_and(|start| start <= today) {
            DeadlineState::Soon
        } else {
            DeadlineState::Later
        })
    }

    /// Le rappel est en cours (échéance proche ou dépassée).
    pub fn is_due(&self, today: chrono::NaiveDate) -> bool {
        matches!(self.state(today), Some(DeadlineState::Soon | DeadlineState::Passed))
    }

    /// À signaler au lancement : rappel en cours et pas repoussé.
    pub fn should_remind(&self, today: chrono::NaiveDate) -> bool {
        self.is_due(today) && self.snoozed_until.is_none_or(|until| until <= today)
    }
}

/// Date d'un document (celle du papier, pas celle de l'import).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DateChoice {
    /// Proposée d'après le texte reconnu (voir `dates::detect`).
    #[default]
    Auto,
    /// Choisie à la main.
    Set(chrono::NaiveDate),
    /// Le document n'a pas de date (choix de l'utilisateur).
    Without,
}

impl DateChoice {
    /// Valeur de la colonne `documents.document_date` : '' (automatique),
    /// 'none' (sans date) ou 'AAAA-MM-JJ'.
    pub fn to_column(self) -> String {
        match self {
            DateChoice::Auto => String::new(),
            DateChoice::Without => "none".into(),
            DateChoice::Set(date) => date.format("%Y-%m-%d").to_string(),
        }
    }

    pub fn from_column(value: &str) -> Self {
        match value {
            "none" => DateChoice::Without,
            _ => chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").map(DateChoice::Set).unwrap_or_default(),
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Page {
    pub id: String,
    pub image: String,
    pub ocr: String,
    pub rotation: i32,
    pub crop: [f32; 4],
    pub width: u32,
    pub height: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
    /// Durée de conservation des documents qui portent cette étiquette.
    #[serde(default)]
    pub retention: crate::retention::Retention,
}

/// Collection : groupe de documents choisi à la main, indépendant des
/// étiquettes (un document peut appartenir à plusieurs collections).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// Recherche enregistrée (« Mes recherches ») : on garde les critères, pas la
/// liste des documents trouvés.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedSearch {
    pub id: String,
    pub name: String,
    /// Texte de la barre de recherche (mots, #étiquettes, @collections…).
    pub search: String,
    /// Champ « Date » : du / au (vides = toutes les dates).
    pub date_from: String,
    pub date_to: String,
    /// Étiquette ou collection choisie dans les onglets.
    pub tag_id: Option<String>,
    pub collection_id: Option<String>,
    /// Vue de la liste : '' (tous), 'unfiled' ou 'deadlines'.
    pub view: String,
}

impl Document {
    pub fn new(title: impl Into<String>) -> Self {
        let now = Utc::now();
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            title: title.into(),
            created_at: now,
            modified_at: now,
            pages: Vec::new(),
            tags: Vec::new(),
            source_pdf: None,
            collections: Vec::new(),
            date_choice: DateChoice::Auto,
            deadline: Deadline::default(),
            retention_keep: false,
            expense: crate::amounts::Expense::default(),
        }
    }

    /// Échéance trouvée dans le texte, à proposer : seulement si le document
    /// n'en a pas et que la proposition n'a pas été écartée.
    pub fn deadline_proposal(&self) -> Option<chrono::NaiveDate> {
        if self.deadline.date.is_some() || self.deadline.proposal_dismissed {
            return None;
        }
        let today = Local::now().date_naive();
        let after = self.document_date().map_or(today, |date| date.max(today));
        crate::dates::detect_deadline(self.pages.iter().map(|p| p.ocr.as_str()), after)
    }

    /// Émetteur et montant trouvés dans le texte, à proposer : seulement si
    /// le document n'en a pas et que la proposition n'a pas été écartée.
    pub fn expense_proposal(&self, hints: &crate::amounts::IssuerHints) -> Option<crate::amounts::Found> {
        if !self.expense.is_empty() || self.expense.proposal_dismissed {
            return None;
        }
        let found = crate::amounts::detect(self.pages.iter().map(|p| p.ocr.as_str()), hints);
        (!found.is_empty()).then_some(found)
    }

    /// Date du document : choisie à la main, ou trouvée dans le texte.
    pub fn document_date(&self) -> Option<chrono::NaiveDate> {
        match self.date_choice {
            DateChoice::Set(date) => Some(date),
            DateChoice::Without => None,
            DateChoice::Auto => crate::dates::detect(
                self.pages.iter().map(|p| p.ocr.as_str()),
                self.created_at.with_timezone(&Local).date_naive(),
            ),
        }
    }

    /// Date retenue pour les recherches par période : celle du document,
    /// à défaut celle de l'import.
    pub fn reference_date(&self) -> chrono::NaiveDate {
        self.document_date().unwrap_or_else(|| self.created_at.with_timezone(&Local).date_naive())
    }

    pub fn ocr_text(&self) -> String {
        self.pages
            .iter()
            .map(|p| p.ocr.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum SideTab {
    Documents,
    Tags,
    Collections,
    /// Recherches enregistrées.
    Searches,
}

/// Recherche (voir `query` : ET, OU, "expressions", #étiquettes, -exclusions).
pub fn matches_search(doc: &Document, search: &str, tag_filter: Option<&str>) -> bool {
    crate::query::parse(search).matches(doc)
        && tag_filter
            .map(|id| doc.tags.iter().any(|t| t.id == id))
            .unwrap_or(true)
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ScanSource {
    Flatbed,
    Feeder,
}

#[derive(Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum OcrLanguage {
    FrenchAndEnglish,
    French,
    English,
}

impl OcrLanguage {
    pub fn from_windows(value: &str) -> Self {
        match value {
            "fr-FR" => Self::French,
            "en-US" => Self::English,
            _ => Self::FrenchAndEnglish,
        }
    }

    pub fn as_windows(self) -> &'static str {
        match self {
            Self::French => "fr-FR",
            Self::English => "en-US",
            Self::FrenchAndEnglish => "fra+eng",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Self::FrenchAndEnglish => "fra+eng",
            Self::French => "fra",
            Self::English => "eng",
        }
    }
}

#[derive(Clone)]
pub struct ScanDevice {
    pub id: String,
    pub name: String,
    pub flatbed: bool,
    pub feeder: bool,
}

#[derive(Clone)]
pub enum Work {
    Idle,
    Importing,
    Scanning(String),
    Ocr {
        document: String,
        page: usize,
        total: usize,
    },
    Saving,
    Printing,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(skip)]
    pub data_dir: PathBuf,
    pub ocr_language: OcrLanguage,
    #[serde(default = "default_scan_folder")]
    pub scan_folder: PathBuf,
    #[serde(default = "crate::paperwork_import::default_folder")]
    pub paperwork_folder: PathBuf,
    #[serde(default = "default_auto_import")]
    pub auto_import: bool,
    /// Dernier scanner utilisé (identifiant Windows), resélectionné au démarrage.
    #[serde(default)]
    pub scanner_id: Option<String>,
    /// Nom du dernier scanner, pour le retrouver si son identifiant a changé.
    #[serde(default)]
    pub scanner_name: Option<String>,
    /// Dernière source utilisée (plateau ou chargeur).
    #[serde(default)]
    pub scan_source: Option<ScanSource>,
    /// Vérifier au démarrage si une nouvelle version existe sur GitHub.
    #[serde(default = "default_check_updates")]
    pub check_updates: bool,
    /// Version que l'utilisateur a choisi d'ignorer.
    #[serde(default)]
    pub skipped_version: Option<String>,
    /// Exécutable Tesseract choisi à la main (sinon recherche automatique).
    #[serde(default)]
    pub tesseract_program: Option<PathBuf>,
    /// Tesseract utilisable lors de la dernière vérification : permet de proposer
    /// une relecture de tous les documents quand il vient d'être installé.
    #[serde(default)]
    pub tesseract_ready: Option<bool>,
    /// Version de Tesseract que l'utilisateur a choisi d'ignorer.
    #[serde(default)]
    pub tesseract_skipped_version: Option<String>,
    /// Langue de l'interface choisie dans les Préférences (« en », « fr »…) ;
    /// absente = langue du système.
    #[serde(default)]
    pub language: Option<String>,
    /// Apparence choisie dans les Préférences (« light », « dark ») ;
    /// absente = thème du bureau.
    #[serde(default)]
    pub appearance: Option<String>,
    /// Proposer aussi les étiquettes des documents ressemblants (en plus des règles).
    #[serde(default = "default_suggest_similar")]
    pub suggest_similar: bool,
    /// Redresser les pages à l'envers ou couchées au scan et à l'import.
    #[serde(default = "default_auto_orientation")]
    pub auto_orientation: bool,
    /// Après un import ou un scan, chercher un document ressemblant dans la base.
    #[serde(default = "enabled")]
    pub check_similar_on_import: bool,
    /// Proposer une mise à jour quand un fichier d'origine a changé.
    #[serde(default = "enabled")]
    pub watch_originals: bool,
}

fn enabled() -> bool {
    true
}

fn default_auto_orientation() -> bool {
    true
}

fn default_suggest_similar() -> bool {
    true
}

pub fn default_scan_folder() -> PathBuf {
    dirs::picture_dir()
        .unwrap_or_else(|| dirs::home_dir().unwrap_or_else(|| PathBuf::from(".")))
        .join("Scans")
}

fn default_auto_import() -> bool {
    true
}

fn default_check_updates() -> bool {
    true
}

impl AppSettings {
    pub fn load(root: &Path) -> Self {
        let mut settings = std::fs::read_to_string(root.join("preferences.json"))
            .ok()
            .and_then(|s| {
                serde_json::from_str::<Self>(&s).ok().or_else(|| {
                    let old = serde_json::from_str::<serde_json::Value>(&s).ok()?;
                    let ocr_language = match old.get("ocr_language").and_then(|v| v.as_str()) {
                        Some("fra") => OcrLanguage::French,
                        Some("eng") => OcrLanguage::English,
                        _ => OcrLanguage::FrenchAndEnglish,
                    };
                    Some(Self {
                        data_dir: root.to_path_buf(),
                        ocr_language,
                        scan_folder: default_scan_folder(),
                        paperwork_folder: crate::paperwork_import::default_folder(),
                        auto_import: true,
                        scanner_id: None,
                        scanner_name: None,
                        scan_source: None,
                        check_updates: true,
                        skipped_version: None,
                        tesseract_program: None,
                        tesseract_ready: None,
                        tesseract_skipped_version: None,
                        language: None,
                        appearance: None,
                        suggest_similar: true,
                        auto_orientation: true, check_similar_on_import: true, watch_originals: true,
                    })
                })
            })
            .unwrap_or(Self {
                data_dir: root.to_path_buf(),
                ocr_language: OcrLanguage::FrenchAndEnglish,
                scan_folder: default_scan_folder(),
                paperwork_folder: crate::paperwork_import::default_folder(),
                auto_import: true,
                scanner_id: None,
                scanner_name: None,
                scan_source: None,
                check_updates: true,
                skipped_version: None,
                tesseract_program: None,
                tesseract_ready: None,
                tesseract_skipped_version: None,
                language: None,
                appearance: None,
                suggest_similar: true,
                auto_orientation: true, check_similar_on_import: true, watch_originals: true,
            });
        settings.data_dir = root.to_path_buf();
        settings
    }
    pub fn save(&self) {
        let _ = std::fs::create_dir_all(&self.data_dir);
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(self.data_dir.join("preferences.json"), json);
        }
    }
}

/// Nom du mois (1 à 12) dans la langue de l'interface, tel qu'il s'écrit dans une date.
pub fn month_name(month: u32) -> &'static str {
    use crate::t;
    [
        t!("January"),
        t!("February"),
        t!("March"),
        t!("April"),
        t!("May"),
        t!("June"),
        t!("July"),
        t!("August"),
        t!("September"),
        t!("October"),
        t!("November"),
        t!("December"),
    ][(month.saturating_sub(1).min(11)) as usize]
}

/// Date longue dans la langue de l'interface (« 6 December 2026 », « 6 décembre 2026 »…).
pub fn long_date(date: DateTime<Utc>) -> String {
    let local = date.with_timezone(&Local);
    crate::t!(
        "{day} {month} {year}",
        day = local.day(),
        month = month_name(local.month()),
        year = local.year()
    )
}

/// Date courte dans la langue de l'interface (« 2026-12-06 », « 06/12/2026 »…).
pub fn short_date(date: DateTime<Local>) -> String {
    date.format(crate::t!("%Y-%m-%d")).to_string()
}

pub fn month_key(date: DateTime<Utc>) -> String {
    let local = date.with_timezone(&Local);
    format!("{} {:02}", local.year(), local.month())
}

pub fn month_title(key: &str) -> String {
    let mut p = key.split(' ');
    let year = p.next().unwrap_or("");
    let month = p.next().unwrap_or("1").parse::<u32>().unwrap_or(1);
    let name = month_name(month);
    let mut chars = name.chars();
    let capitalized: String = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default();
    format!("{capitalized} {year}")
}
