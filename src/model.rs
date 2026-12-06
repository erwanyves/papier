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

#[derive(Clone, Serialize, Deserialize)]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub color: String,
}

/// Collection : groupe de documents choisi à la main, indépendant des
/// étiquettes (un document peut appartenir à plusieurs collections).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Collection {
    pub id: String,
    pub name: String,
    pub color: String,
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
        }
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

pub fn french_month(month: u32) -> &'static str {
    [
        "Janvier",
        "Février",
        "Mars",
        "Avril",
        "Mai",
        "Juin",
        "Juillet",
        "Août",
        "Septembre",
        "Octobre",
        "Novembre",
        "Décembre",
    ][(month.saturating_sub(1).min(11)) as usize]
}

pub fn french_date(date: DateTime<Utc>) -> String {
    let local = date.with_timezone(&Local);
    format!(
        "{} {} {}",
        local.day(),
        french_month(local.month()).to_lowercase(),
        local.year()
    )
}

pub fn month_key(date: DateTime<Utc>) -> String {
    let local = date.with_timezone(&Local);
    format!("{} {:02}", local.year(), local.month())
}

pub fn month_title(key: &str) -> String {
    let mut p = key.split(' ');
    let year = p.next().unwrap_or("");
    let month = p.next().unwrap_or("1").parse::<u32>().unwrap_or(1);
    format!("{} {}", french_month(month), year)
}
