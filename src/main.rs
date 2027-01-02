#![cfg_attr(windows, windows_subsystem = "windows")]

pub use papier::{amounts, dates, duplicates, retention, i18n, model, nas, office, ocr_reread, orientation, origins, pages, paperwork_import, paperwork_worker, pdf, print, platform, report, scanner, phone, query, reception, reference, storage, store, thumbs, update, watch_import, words};
mod reminder_window;
mod ui;

use anyhow::Context;
use crate::model::{Collection, Document, OcrLanguage, ScanDevice, ScanSource, SideTab, Tag, Work};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use store::Store;
use papier::t;
/// Fenêtre « Échéance » en cours de saisie.
#[derive(Clone)]
pub struct DeadlineDraft {
    pub document: String,
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub label: String,
    pub notice_days: u32,
}

/// Fenêtre « Émetteur et montant » en cours de saisie.
#[derive(Clone)]
pub struct AmountDraft {
    pub document: String,
    pub issuer: String,
    pub amount: String,
    /// Émetteur proposé par le texte (nom, texte reconnu) : s'il est corrigé,
    /// la correction est retenue pour les documents suivants.
    pub proposed: Option<(String, String)>,
    /// Montants lus dans le texte, à choisir d'un clic.
    pub read: Vec<i64>,
}

/// Fenêtre « Totaux ».
#[derive(Default)]
pub struct TotalsView {
    pub open: bool,
    pub grouping: papier::amounts::Grouping,
    /// Lignes dépliées (détail par émetteur).
    pub expanded: HashSet<String>,
    /// Case choisie : ligne, détail (émetteur) éventuel, année.
    pub cell: Option<(String, Option<String>, i32)>,
    /// Années montrées : décalage depuis les plus récentes.
    pub year_shift: usize,
    /// Tableau calculé, gardé tant que les documents ne changent pas.
    pub cache: Option<(u64, papier::amounts::Table)>,
}

/// Une ligne de « Relire les montants de toute la base ».
#[derive(Clone)]
pub struct AmountReviewRow {
    pub document: String,
    pub issuer: Option<String>,
    pub amount: Option<i64>,
    pub checked: bool,
}

/// Import en attente : certains fichiers sont déjà dans la base.
pub struct DuplicateChoice {
    pub files: Vec<PathBuf>,
    /// Ajout de pages au document affiché (sinon : nouveaux documents).
    pub append: bool,
    pub duplicates: Vec<papier::fingerprint::Duplicate>,
    /// Déjà importés depuis cet emplacement, mais modifiés depuis : traités
    /// d'abord (mise à jour du document, ou import à part).
    pub changed: Vec<papier::origins::Changed>,
}

/// Fichiers d'origine modifiés depuis leur import (voir `origins`).
#[derive(Default)]
pub struct Originals {
    pub changed: Vec<papier::origins::Changed>,
    /// Bandeau fermé (×) jusqu'au prochain lancement ou à la vérification
    /// demandée dans les Préférences.
    pub banner_closed: bool,
    /// Vérification en cours ; `manual` : demandée dans les Préférences.
    pub checking: bool,
    manual: bool,
    checked_at: Option<std::time::Instant>,
    /// La fenêtre était au premier plan à l'image précédente.
    focused: bool,
    /// Mise à jour qui attend la confirmation.
    pub confirm: Option<papier::origins::Changed>,
    /// Recherche des fichiers d'origine dans un dossier en cours.
    pub linking: bool,
    /// Fichiers à importer une fois les mises à jour terminées.
    pending_import: Option<(Vec<PathBuf>, bool)>,
    /// Nouvelles versions importées à part : (fichier, ancien document).
    versions: Vec<(PathBuf, String)>,
    updated: usize,
    last_updated: Option<String>,
    errors: Vec<String>,
}

/// Réponse à la fenêtre « fichier modifié depuis son import ».
pub enum ChangedAction {
    Update,
    ImportSeparately,
    Cancel,
}

/// Fenêtre « Peut être jeté » : document affiché et bilan. Rien n'est
/// supprimé sans confirmation, document par document.
#[derive(Default)]
pub struct DiscardReview {
    pub modal: bool,
    /// Document affiché (sinon le premier de la liste).
    pub selected: Option<String>,
    /// Page affichée.
    pub page: usize,
    /// La suppression du document affiché attend la confirmation.
    pub confirm: bool,
    pub deleted: usize,
    pub kept: usize,
}

/// Recherche des doublons dans toute la base : avancement, paires trouvées
/// et paire affichée. Rien n'est supprimé sans l'utilisateur.
pub struct DuplicateSearch {
    pub modal: bool,
    /// (faites, total) pendant la recherche ; total 0 : comparaison des textes.
    pub progress: Option<(usize, usize)>,
    cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub pairs: Vec<duplicates::Pair>,
    /// Paire affichée.
    pub index: usize,
    /// Page affichée de chaque côté.
    pub pages: [usize; 2],
    /// Document dont la suppression attend la confirmation.
    pub confirm: Option<String>,
    /// Donner au document gardé les étiquettes et collections de l'autre.
    pub transfer: bool,
    pub summary: Option<String>,
    /// Vérification après un import : documents qui viennent d'arriver (vide :
    /// recherche dans toute la base).
    pub imported: HashSet<String>,
    /// Bilan de ce qui a été fait pendant cette recherche.
    pub deleted: usize,
    pub ignored: usize,
}

impl Default for DuplicateSearch {
    fn default() -> Self {
        Self {
            modal: false,
            progress: None,
            cancel: None,
            pairs: Vec::new(),
            index: 0,
            pages: [0, 0],
            confirm: None,
            transfer: true,
            summary: None,
            imported: HashSet::new(),
            deleted: 0,
            ignored: 0,
        }
    }
}

pub enum DuplicateAction {
    ImportAll,
    SkipDuplicates,
    Open(String),
    Cancel,
}

/// Formulaire de connexion au NAS (Préférences). Le mot de passe n'y reste que
/// le temps de la saisie.
#[derive(Default)]
pub struct NasDraft {
    pub address: String,
    pub folder: String,
    pub user: String,
    pub password: String,
    pub show_password: bool,
    /// Un mot de passe est déjà mémorisé : champ vide = le garder.
    pub known: bool,
    pub connecting: bool,
    pub error: Option<String>,
}

/// Sauvegarde sur NAS : seconde copie de la base, en plus du lieu de référence.
pub struct NasBackup {
    worker: Option<reference::Worker>,
    pub folder: Option<PathBuf>,
    pub connection: Option<nas::Connection>,
    pub status: reference::Status,
    /// Sauvegardes datées : dernier résultat, demande à la main, réglages.
    pub backup: Option<reference::BackupReport>,
    pub backup_asked: bool,
    pub backup_active: bool,
    pub backup_keep: u32,
    pub error: Option<String>,
    pub recover_confirm: bool,
    pub trash_confirm: Option<(usize, u64)>,
    pub draft: Option<NasDraft>,
}

/// Ce qu'un fil de synchronisation a signalé depuis la dernière lecture.
#[derive(Default)]
struct WorkerNews {
    latest: Option<reference::Status>,
    finished: bool,
    backups: Vec<reference::BackupReport>,
    phone: Vec<reception::Send>,
    elsewhere: Option<reference::Presence>,
}

fn worker_news(worker: &Option<reference::Worker>) -> WorkerNews {
    let mut news = WorkerNews::default();
    let Some(worker) = worker else { return news };
    loop {
        match worker.statuses.try_recv() {
            Ok(reference::Status::Finished) => news.finished = true,
            Ok(reference::Status::BackupDone(report)) => news.backups.push(report),
            Ok(reference::Status::PhoneSends(sends)) => news.phone = sends,
            Ok(status) => news.latest = Some(status),
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                news.finished = true;
                break;
            }
        }
    }
    news.elsewhere = worker.elsewhere.lock().ok().and_then(|shared| shared.clone());
    news
}

/// Codes QR de la fenêtre « Papier sur votre téléphone ».
pub struct PhoneCodes {
    pub install: Option<phone::Code>,
    /// Réglages du NAS ; None : pas de sauvegarde sur NAS.
    pub nas: Option<phone::Code>,
    pub searching: Option<Receiver<Option<phone::Code>>>,
    /// Étape affichée : connexion au NAS (sinon installation).
    pub connect: bool,
}

/// Envois du téléphone (voir `reception`).
#[derive(Default)]
struct PhoneInbox {
    waiting: Vec<reception::Send>,
    /// Illisibles ou annulés : pas de nouvel essai avant le prochain lancement.
    skipped: Vec<PathBuf>,
    importing: Vec<PathBuf>,
}

enum Event {
    /// Envois du téléphone importés.
    FromPhone(Result<reception::Outcome, String>),
    /// Imprimantes trouvées (macOS et Linux).
    #[cfg(not(windows))]
    Printers(Result<Vec<String>, String>),
    /// Document envoyé à l'imprimante : nombre de pages.
    Printed(Result<usize, String>),
    OcrProgress {
        document: String,
        page: usize,
    },
    Imported(Result<pages::ImportReport, String>),
    /// Fichiers à importer, vérifiés : ceux déjà présents dans la base.
    DuplicatesChecked {
        files: Vec<PathBuf>,
        append: bool,
        duplicates: Vec<papier::fingerprint::Duplicate>,
        changed: Vec<papier::origins::Changed>,
    },
    /// Documents ressemblant à ceux qui viennent d'être importés.
    SimilarFound { imported: HashSet<String>, pairs: Vec<duplicates::Pair> },
    OriginalsChecked(Result<Vec<papier::origins::Changed>, String>),
    /// Nouvelle version d'un fichier d'origine lue (`None` : annulé).
    OriginalRead(Box<papier::origins::Changed>, Result<Option<papier::origins::Update>, String>),
    OriginalsUpdated,
    OriginalsLinked(Result<(usize, usize), String>),
    /// Connexion au NAS essayée : dossier retenu et connexion mémorisée.
    NasConnected(Result<(PathBuf, nas::Connection), String>),
    /// Avancement d'un import (fichier, page, étape).
    ImportProgress(pages::ImportProgress),
    Appended {
        document: String,
        result: Result<(usize, usize, bool), String>,
    },
    Scanned(Result<Document, String>),
    /// Pages numérisées à ajouter au document existant `document`.
    ScannedPages {
        document: String,
        result: Result<Vec<model::Page>, String>,
    },
    OcrDone {
        document: String,
        results: Vec<(String, Result<String, String>)>,
        engine: String,
    },
    OcrOneDone {
        document: String,
        page: String,
        result: Result<String, String>,
        engine: String,
    },
    Scanners(Result<Vec<ScanDevice>, String>),
    Exported(Result<PathBuf, String>),
    /// Export de plusieurs documents : avancement, puis résultat.
    BundleProgress(usize, usize),
    Bundled(Result<(papier::bundle::Report, PathBuf), String>),
    ExportedNative(Result<(usize, PathBuf), String>),
    Paperwork(paperwork_import::Event),
    OcrReread(ocr_reread::Event),
    /// Vérification du sens des pages, puis relecture des pages redressées.
    Orientation(orientation::Event),
    /// Recherche des doublons dans toute la base (Préférences).
    Duplicates(duplicates::Event),
    /// Tesseract trouvés lors d'une vérification (Préférences, démarrage).
    OcrEngines(Vec<platform::TesseractInfo>),
    /// Dernière version de Tesseract publiée.
    TesseractLatest(Result<String, String>),
    StorageProgress(usize, usize),
    StorageMoved {
        from: PathBuf,
        result: Result<PathBuf, String>,
    },
    UpdateAvailable(update::Available),
    /// Résultat d'une vérification demandée à la main : à jour, ou erreur.
    UpdateChecked(Result<(), String>),
    PdfTextsRepaired(Result<(usize, usize, usize), String>),
    /// Positions des mots d'une page (vide si le repérage a échoué).
    Words {
        page: String,
        words: Vec<words::WordBox>,
    },
    UpdateFinished(Result<String, String>),
    /// Étiquettes à proposer, calculées hors du fil de l'interface.
    TagSuggestions {
        results: Vec<(String, papier::suggest::Outcome)>,
        manual: bool,
    },
}

/// Pages relues par « Relecture OCR ».
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RereadScope {
    /// Le document affiché.
    Selected,
    /// Les documents importés de Paperwork.
    Paperwork,
    /// Tous les documents de la base.
    All,
}

type WatchHandles = (
    Sender<watch_import::WatchCommand>,
    Receiver<watch_import::WatchEvent>,
    std::thread::JoinHandle<()>,
);

/// Lance la surveillance du dossier de numérisation pour la base `root`.
fn start_watch(root: PathBuf, folder: PathBuf, enabled: bool, language: OcrLanguage) -> WatchHandles {
    let (commands, command_rx) = std::sync::mpsc::channel();
    let (event_tx, events) = std::sync::mpsc::channel();
    let thread = std::thread::spawn(move || {
        watch_import::run(root, folder, enabled, language, command_rx, event_tx);
    });
    (commands, events, thread)
}


/// Fermeture de Papier avec un lieu de référence : la fenêtre reste ouverte le
/// temps d'envoyer les derniers changements.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Closing {
    Open,
    Finishing(std::time::Instant),
    Done,
}

/// Fenêtre « Enregistrer la recherche » (ou « Renommer ») : recherche
/// existante renommée, ou nouvelle (None), et nom saisi.
#[derive(Clone, Default)]
pub struct SearchDraft {
    pub id: Option<String>,
    pub name: String,
}

/// Fenêtre « Exporter » pour plusieurs documents (sélection, collection,
/// recherche enregistrée).
#[derive(Clone)]
pub struct BundleExport {
    /// Nom de l'ensemble : titre de la fenêtre, du sommaire et du fichier.
    pub name: String,
    /// Documents, dans l'ordre de la liste.
    pub ids: Vec<String>,
    pub format: papier::bundle::Format,
    pub order: papier::bundle::Order,
    pub summary: bool,
    pub searchable: bool,
    /// Export en cours : (faits, total).
    pub progress: Option<(usize, usize)>,
    /// Export terminé : fichier écrit, ou erreur.
    pub result: Option<Result<(papier::bundle::Report, PathBuf), String>>,
}

/// État du formulaire « Recherche avancée ».
#[derive(Clone, Default)]
pub struct AdvancedSearch {
    pub open: bool,
    /// Étiquettes choisies, dans l'ordre des clics : (nom, exclue).
    pub tags: Vec<(String, bool)>,
    /// Texte tapé pour retrouver une étiquette dans la liste.
    pub tag_filter: String,
    /// Mots et "expressions" : (mot écrit comme dans la barre, exclu).
    pub words: Vec<(String, bool)>,
    /// Mot en cours de saisie (ajouté par Entrée).
    pub word_input: String,
    /// Émetteur choisi (vide : tous).
    pub issuer: String,
    /// Montant « de » et « à », tels que tapés.
    pub amount_from: String,
    pub amount_to: String,
    /// Nombre de documents trouvés, gardé tant que la recherche ne change pas : (clé, nombre).
    pub count: Option<(u64, usize)>,
    /// Recherche enregistrée en cours de modification (son id).
    pub editing: Option<String>,
}

impl AdvancedSearch {
    /// Bornes du montant en centimes (un texte illisible ne compte pas).
    pub fn amount(&self) -> (Option<i64>, Option<i64>) {
        (papier::amounts::parse_amount(&self.amount_from), papier::amounts::parse_amount(&self.amount_to))
    }

    /// Recherche écrite comme dans la barre, avec ces mots.
    pub fn query(&self, words: &[(String, bool)]) -> String {
        self.with_expense(papier::query::compose(&self.tags, words), &self.issuer)
    }

    /// `query` complétée par l'émetteur donné et le montant choisi.
    pub fn with_expense(&self, query: String, issuer: &str) -> String {
        match papier::query::expense_text(issuer, self.amount()) {
            Some(expense) if query.is_empty() => expense,
            Some(expense) => format!("{query} {expense}"),
            None => query,
        }
    }
}

/// Fenêtre « Imprimer » de Papier (macOS et Linux ; Windows a la sienne).
#[cfg(not(windows))]
pub struct PrintDraft {
    pub document: String,
    /// Imprimantes du système ; `None` : recherche en cours.
    pub printers: Option<Result<Vec<String>, String>>,
    pub options: papier::print::cups::Options,
    pub choice: PrintPages,
    /// Pages tapées (« 1-3, 5 »).
    pub range: String,
}

#[cfg(not(windows))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrintPages {
    All,
    Current,
    Range,
}

/// Fenêtre « Corbeille » : document affiché et suppression à confirmer.
#[derive(Default)]
pub struct TrashReview {
    pub modal: bool,
    /// Document affiché (sinon le premier de la liste).
    pub selected: Option<String>,
    pub page: usize,
    pub confirm: Option<TrashConfirm>,
}

/// Suppression définitive qui attend la confirmation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrashConfirm {
    One,
    All,
}

/// Demande faite par clic droit sur une étiquette ou une collection (son identifiant).
#[derive(Clone)]
pub enum NameAsk {
    /// Nouveau nom en cours de saisie.
    Rename(String, String),
    Delete(String),
}

pub struct Papier {
    pub store: Store,
    pub documents: Vec<Document>,
    pub tags: Vec<Tag>,
    pub collections: Vec<Collection>,
    pub selected: Option<String>,
    pub page_index: usize,
    /// Coche « Filtre » des vignettes : n'afficher que les pages qui contiennent
    /// un mot recherché (l'aperçu et la navigation restent sur tout le document).
    pub rail_filter: bool,
    /// Flèches haut/bas : parcourent la liste des documents (dernier clic dans
    /// cette colonne) plutôt que les pages du document (dernier clic côté pages).
    pub arrows_on_documents: bool,
    /// Image en cours : la liste des documents a déjà pris haut/bas.
    pub arrows_used_by_list: bool,
    /// Faire défiler la liste jusqu'au document choisi au clavier.
    pub scroll_to_selected_doc: bool,
    /// Zoom de l'aperçu (1.0 = page entière) et page à laquelle il s'applique.
    pub preview_zoom: f32,
    pub preview_zoom_page: Option<(String, usize)>,
    pub search: String,
    pub search_focus: bool,
    pub tag_filter: Option<String>,
    /// Formulaire « Recherche avancée ».
    pub advanced: AdvancedSearch,
    /// Champ « Date » sous la recherche : « du » et « au » (`2023`, `03/2024`,
    /// `12/03/24`…), date du document. Vides : toutes les dates.
    pub date_from: String,
    pub date_to: String,
    pub side_tab: SideTab,
    pub sidebar_open: bool,
    pub more_menu: bool,
    pub collapsed: HashSet<String>,
    pub fullscreen: bool,
    pub editing_title: bool,
    pub title_draft: String,
    pub tag_modal: bool,
    pub tag_draft: String,
    pub tag_color: usize,
    /// Étiquette en cours de modification : (id, nom, couleur).
    pub tag_edit: Option<(String, String, String)>,
    /// Étiquette dont la suppression attend confirmation.
    pub tag_delete: Option<String>,
    /// Clic droit sur une étiquette : fenêtre « Renommer » ou « Supprimer ».
    pub tag_ask: Option<NameAsk>,
    /// Même chose pour une collection.
    pub collection_ask: Option<NameAsk>,
    pub tag_management: bool,
    /// Règles d'étiquetage (« si le texte contient… → étiquette »).
    pub tag_rules: Vec<papier::suggest::Rule>,
    /// Étiquettes proposées par document, en attente d'un clic.
    pub tag_suggestions: HashMap<String, Vec<papier::suggest::Suggestion>>,
    /// Proposer aussi les étiquettes des documents ressemblants.
    pub suggest_similar: bool,
    /// Après un import ou un scan, chercher un document ressemblant.
    pub check_similar_on_import: bool,
    /// Proposer une mise à jour quand un fichier d'origine a changé.
    pub watch_originals: bool,
    pub originals: Originals,
    /// Fenêtre « Règles d'étiquetage ».
    pub rules_window: bool,
    /// Nouvelle règle en cours de saisie : texte et étiquette choisie.
    pub rule_draft: String,
    pub rule_draft_tag: Option<String>,
    /// Règle en cours de modification.
    pub rule_edit: Option<papier::suggest::Rule>,
    /// Collection active : liste et recherche limitées à ses documents.
    pub collection_filter: Option<String>,
    /// Résultat du filtre de la liste, recalculé seulement quand il le faut.
    pub filter_cache: papier::query::FilterCache,
    /// Fenêtre « Date du document » : document, année, mois, jour.
    pub date_editor: Option<(String, i32, u32, u32)>,
    /// Recherche et filtres déjà pris en compte pour le document affiché.
    pub filter_seen: (String, Option<String>, Option<String>, papier::query::ListView),
    /// Document dont on choisit les collections (clic droit ou fiche).
    pub collection_target: Option<String>,
    pub collection_management: bool,
    pub collection_draft: String,
    pub collection_color: usize,
    /// Collection en cours de modification : (id, nom, couleur).
    pub collection_edit: Option<(String, String, String)>,
    /// Collection dont la suppression attend confirmation.
    pub collection_delete: Option<String>,
    /// Étiquette dont la conversion en collection attend confirmation.
    pub tag_convert: Option<String>,
    /// Collection dont la conversion en étiquette attend confirmation.
    pub collection_convert: Option<String>,
    /// Conversion : garder aussi l'étiquette ou la collection d'origine.
    pub convert_keep: bool,
    pub scan_modal: bool,
    pub scan_test: bool,
    pub scan_ui_test: bool,
    pub scanner_checking: bool,
    pub scanners: Vec<ScanDevice>,
    pub selected_scanner: usize,
    pub scan_source: ScanSource,
    /// Scanner choisi pendant la session (identifiant) : resélectionné à chaque ouverture.
    pub preferred_scanner: Option<String>,
    /// Nom du scanner mémorisé (repli si l'identifiant Windows a changé).
    pub preferred_scanner_name: Option<String>,
    /// Destination du prochain scan : ajouter au document actif plutôt que créer un document.
    pub scan_append: bool,
    /// Dernier document créé ou complété par un scan pendant la session.
    pub last_scanned_doc: Option<String>,
    pub scanner_error: Option<String>,
    /// Fenêtre « Signaler un problème ».
    pub report: Option<report::Draft>,
    /// Le message affiché en bas est une panne (et pas un simple refus).
    pub toast_failure: bool,
    pub settings_modal: bool,
    pub help_modal: bool,
    /// Fenêtre « Papier sur votre téléphone ».
    pub phone_codes: Option<PhoneCodes>,
    pub export_modal: bool,
    pub delete_page_modal: bool,
    pub export_searchable: bool,
    /// Dernier calcul de « Exporter format natif » utile : (document, modifié le, résultat).
    pub native_export: Option<(String, chrono::DateTime<chrono::Utc>, bool)>,
    pub delete_modal: bool,
    /// Sélection multiple (Ctrl+clic, Maj+clic) : documents choisis en plus
    /// du document affiché. Vide = un seul document sélectionné.
    pub multi: Vec<String>,
    /// Point de départ d'une plage Maj+clic.
    pub selection_anchor: Option<String>,
    /// Documents à supprimer en une fois (confirmation commune).
    pub delete_many: Vec<String>,
    /// Documents à fusionner, dans l'ordre des pages (fenêtre de confirmation
    /// ouverte tant que la liste n'est pas vide).
    pub merge_order: Vec<String>,
    pub editor: bool,
    pub editor_crop_drag: Option<egui::Pos2>,

    pub ocr_view: bool,
    pub ocr_language: OcrLanguage,
    pub scan_folder: PathBuf,
    pub scan_folder_draft: String,
    pub auto_import: bool,
    pub paperwork_folder: PathBuf,
    pub paperwork_progress: Option<(usize, usize)>,
    pub paperwork_current: Option<String>,
    pub paperwork_summary: Option<String>,
    paperwork_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Import en cours (fichiers ajoutés ou déposés) : où il en est.
    pub import_progress: Option<pages::ImportProgress>,
    import_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    pub ocr_reread_progress: Option<(usize, usize)>,
    pub ocr_reread_current: Option<String>,
    pub ocr_reread_summary: Option<String>,
    pub ocr_reread_modal: bool,
    ocr_reread_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Fenêtre « Pages à l'envers » (vérification du sens de toute la base).
    pub orientation_modal: bool,
    pub orientation_progress: Option<(usize, usize)>,
    pub orientation_current: Option<String>,
    /// Pages à redresser trouvées, avec la case « à redresser ».
    pub orientation_found: Vec<(orientation::Proposal, bool)>,
    /// Bilan de la dernière vérification (rempli à la fin).
    pub orientation_summary: Option<String>,
    orientation_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    /// Relecture des pages redressées : (faites, total).
    pub orientation_rereading: Option<(usize, usize)>,
    /// Fenêtre « Doublons » (recherche dans toute la base).
    pub duplicates: DuplicateSearch,
    /// Fenêtre « Peut être jeté » (durées de conservation dépassées).
    pub discard: DiscardReview,
    /// Documents de la corbeille (le dernier supprimé en tête) et leur fenêtre.
    pub trash: Vec<papier::store::Trashed>,
    pub trash_review: TrashReview,
    #[cfg(not(windows))]
    pub print_draft: Option<PrintDraft>,
    /// Fenêtre Windows de Papier, à qui appartient la fenêtre d'impression.
    #[cfg(windows)]
    window: isize,
    /// Le ménage de la corbeille est fait pour cette session.
    trash_purged: bool,
    /// Documents dont la durée de conservation est dépassée (calcul en cache).
    pub discard_cache: papier::retention::CandidateCache,
    /// Durée de conservation de l'étiquette en cours de modification.
    pub tag_edit_retention: papier::retention::Retention,
    /// Durées habituelles décochées dans « Gérer les étiquettes » (id d'étiquette).
    pub usual_retention_unchecked: HashSet<String>,
    /// « Mes recherches » : recherches enregistrées.
    pub saved_searches: Vec<model::SavedSearch>,
    /// Dernière recherche enregistrée appliquée (cliquée) : c'est elle qui est
    /// mise en évidence, même si une autre a exactement les mêmes critères.
    pub applied_search: Option<String>,
    /// Fenêtre « Enregistrer la recherche » / « Renommer ».
    pub search_draft: Option<SearchDraft>,
    /// Fenêtre « Exporter » pour plusieurs documents.
    pub bundle: Option<BundleExport>,
    /// Nombre de documents de chaque recherche enregistrée : (clé, nombres).
    saved_counts: Option<(u64, Vec<usize>)>,
    bundle_cancel: Option<Arc<std::sync::atomic::AtomicBool>>,
    egui_context: egui::Context,
    watch_commands: Sender<watch_import::WatchCommand>,
    watch_events: Receiver<watch_import::WatchEvent>,
    watch_thread: Option<std::thread::JoinHandle<()>>,
    pub new_document_name: String,
    pub new_document_modal: bool,
    pub work: Work,
    pub toast: Option<(String, bool, std::time::Instant)>,
    pub textures: HashMap<String, egui::TextureHandle>,
    /// Vignettes impossibles à décoder : on ne réessaie pas à chaque image.
    pub thumb_failed: HashSet<String>,
    /// Vignettes demandées aux fils d'arrière-plan, pas encore reçues.
    pub thumb_pending: HashSet<String>,
    /// Décodage des vignettes hors du fil de l'interface (cache disque `thumbs`).
    pub thumbnailer: thumbs::Thumbnailer,
    events_tx: Sender<Event>,
    events_rx: Receiver<Event>,
    pub started: std::time::Instant,
    pub screenshot: Option<PathBuf>,
    pub screenshot_saved: bool,
    /// Fichiers en cours de survol (glisser-déposer) : leur nombre.
    pub drop_hover: usize,
    /// Fichiers déposés alors qu'un document est ouvert : en attente du choix
    /// « nouveaux documents » ou « ajouter comme pages ».
    pub drop_choice: Option<Vec<PathBuf>>,
    /// Fichiers à importer dont certains sont déjà dans la base : en attente
    /// du choix « importer quand même », « seulement les nouveaux », « annuler ».
    pub duplicate_choice: Option<DuplicateChoice>,
    /// Liste limitée aux documents « à classer » ou aux échéances.
    pub list_view: papier::query::ListView,
    /// Fenêtre « Échéance » : document, date (jour, mois, année), libellé, délai.
    pub deadline_editor: Option<DeadlineDraft>,
    /// Fenêtre « Émetteur et montant ».
    pub amount_editor: Option<AmountDraft>,
    /// Fenêtre « Totaux ».
    pub totals: TotalsView,
    /// « Relire les montants de toute la base » : propositions à cocher.
    pub amount_review: Option<Vec<AmountReviewRow>>,
    /// Corrections d'émetteur retenues (texte reconnu → nom).
    pub issuer_aliases: Vec<(String, String)>,
    /// Bandeau des rappels d'échéance fermé pour cette session.
    pub deadline_banner_closed: bool,
    /// Rappels affichés à l'ouverture de session (réglage de ce PC).
    pub startup_reminders: bool,
    /// Dernière lecture des demandes de la fenêtre de rappels.
    reminders_checked: Option<std::time::Instant>,
    /// Fenêtres de choix des étiquettes / collections : premières lettres tapées.
    pub choice_filter: String,
    /// Étiquette ou collection renommée sur place (double-clic) : identifiant, nouveau nom.
    pub choice_rename: Option<(String, String)>,
    /// Onglets Étiquettes / Collections du panneau de gauche : filtre tapé.
    pub side_list_filter: String,
    /// Déplacement de la base : destination à confirmer, progression, erreur.
    pub storage_move_target: Option<PathBuf>,
    pub storage_switch_target: Option<PathBuf>,
    pub storage_progress: Option<(usize, usize)>,
    pub storage_error: Option<String>,
    /// Lieu de référence (NAS, disque externe) : fil de synchronisation et état.
    reference_worker: Option<reference::Worker>,
    pub reference_folder: Option<PathBuf>,
    pub reference_status: reference::Status,
    /// Dernière sauvegarde datée de la référence (résultat du contrôle).
    pub reference_backup: Option<reference::BackupReport>,
    /// Sauvegarde demandée à la main : son résultat est toujours annoncé.
    pub reference_backup_asked: bool,
    /// Réglages des sauvegardes (copie de `reference.json`).
    pub backup_active: bool,
    pub backup_keep: u32,
    pub reference_error: Option<String>,
    /// Remplacement de la base locale par la référence en attente de
    /// confirmation (`true` : la référence appartient à une autre base).
    pub reference_recover_confirm: Option<bool>,
    /// Corbeille de la référence à vider : (fichiers, octets) à confirmer.
    pub reference_trash_confirm: Option<(usize, u64)>,
    /// Papier est aussi ouvert sur un autre PC relié à la même référence.
    pub reference_elsewhere: Option<reference::Presence>,
    /// Dernier envoi terminé à la fermeture (référence, NAS).
    reference_finished: bool,
    nas_finished: bool,
    pub nas: NasBackup,
    phone: PhoneInbox,
    /// Ouvert en lecture seule parce que Papier est ouvert sur cet autre PC.
    pub read_only: Option<reference::Presence>,
    /// Fermeture : dernier envoi vers la référence avant de fermer la fenêtre.
    pub closing: Closing,
    pub check_updates: bool,
    /// Langue de l'interface choisie dans les Préférences (`None` : langue du système).
    pub ui_language: Option<i18n::Lang>,
    /// Apparence choisie dans les Préférences (`None` : thème du bureau).
    pub appearance: Option<egui::Theme>,
    pub skipped_version: Option<String>,
    /// Exécutable Tesseract choisi à la main dans les Préférences.
    pub tesseract_program: Option<PathBuf>,
    /// Tesseract utilisable à la dernière vérification (mémorisé entre les sessions).
    tesseract_ready: Option<bool>,
    /// Résultat de la dernière vérification des Tesseract présents.
    pub ocr_engines: Option<Vec<platform::TesseractInfo>>,
    pub ocr_engines_checking: bool,
    ocr_engines_checked_at: Option<std::time::Instant>,
    /// Le lien de téléchargement a été ouvert : on guette l'installation.
    pub tesseract_watch: bool,
    /// Tesseract vient d'apparaître : proposer de relire tous les documents.
    pub tesseract_new_modal: bool,
    /// Version plus récente de Tesseract disponible (installé à la main).
    pub tesseract_newer: Option<String>,
    /// Dernière version de Tesseract publiée, une fois connue.
    pub tesseract_latest: Option<String>,
    pub tesseract_skipped_version: Option<String>,
    /// Dernière version déjà demandée à GitHub pendant cette session.
    tesseract_latest_asked: bool,
    tesseract_latest_manual: bool,
    /// Nouvelle version proposée dans le bandeau.
    pub update_available: Option<update::Available>,
    pub update_installing: bool,
    /// Écran de la fenêtre au dernier affichage (Windows).
    #[cfg(windows)]
    last_monitor: Option<isize>,
    /// Positions des mots par page, pour encadrer les résultats de recherche.
    pub page_words: HashMap<String, Arc<Vec<words::WordBox>>>,
    words_pending: HashSet<String>,
    /// Pages dont le repérage a déjà été refait une fois pendant cette session.
    words_retried: HashSet<String>,
    /// (document, recherche) pour lesquels on a déjà sauté à la première page trouvée.
    pub search_jump: Option<(String, String)>,
}

impl Papier {
    /// Recherche appliquée à la liste : la barre de recherche, plus la période
    /// du champ « Date » (ignorée tant qu'elle est illisible).
    pub fn full_search(&self) -> String {
        match papier::query::period_text(&self.date_from, &self.date_to) {
            Some(period) if self.search.trim().is_empty() => period,
            Some(period) => format!("({}) {period}", self.search),
            None => self.search.clone(),
        }
    }

    pub fn new(
        cc: &eframe::CreationContext<'_>,
        screenshot: Option<PathBuf>,
        read_only: Option<reference::Presence>,
    ) -> Self {
        ui::setup(&cc.egui_ctx);
        let root = storage::resolve_root();
        // Une base choisie par l'utilisateur doit exister : si le disque ou le
        // dossier est absent, on ne crée pas une base vide à sa place.
        let chosen_missing = root != storage::default_root()
            && !storage::forced_by_environment()
            && !storage::contains_database(&root);
        let opened = if chosen_missing {
            Err(anyhow::anyhow!(t!("database not found")))
        } else {
            Store::open(root.clone())
        };
        let (store, startup_error) = match opened {
            Ok(store) => (store, None),
            Err(error) => (
                Store::open(std::env::temp_dir().join("Papier")).expect("Stockage local indisponible"),
                Some(t!(
                    "Document database unreachable in {folder} ({error}). Papier is using a temporary database: check that the drive is connected, or choose the database in the Preferences.",
                    folder = root.display(),
                    error = error
                )),
            ),
        };
        // Étiquettes Paperwork mal nommées par les anciennes versions (« nom,rgb(… »).
        let repaired_tags = if read_only.is_some() { 0 } else { store.repair_tag_names().unwrap_or(0) };
        if read_only.is_some() {
            // Lecture seule : SQLite refuse toute écriture dans la base.
            let _ = store.conn.execute_batch("PRAGMA query_only=ON;");
        }
        let mut documents = store.documents().unwrap_or_default();
        let trash = store.trashed().unwrap_or_default();
        // Base neuve : quelques exemples (pas si tout est à la corbeille).
        if documents.is_empty() && trash.is_empty() && read_only.is_none() {
            for (title, tag_name, color, pages) in [
                (t!("Filing receipt"), t!("Administrative"), "6B7C93", 3u32),
                (t!("Tidying notes"), t!("Personal"), "4C8B78", 1u32),
                (t!("Folder to archive"), t!("Work"), "B39654", 2u32),
            ] {
                let mut doc = Document::new(title);
                for n in 1..=pages {
                    let id = uuid::Uuid::new_v4().to_string();
                    let name = format!("{}/{}.png", doc.id, id);
                    if let Ok(bytes) = pdf::sample_png(n) {
                        if let Ok(path) =
                            store.save_page_image(&doc, &format!("{}.png", id), &bytes)
                        {
                            let _ = path;
                        }
                    }
                    doc.pages.push(model::Page { id,image:name,ocr:t!("Filing receipt. Example of a scanned document. Filing and keeping your documents. You can add tags and export as PDF. Page {number}.", number = n),rotation:0,crop:[0.0,0.0,1.0,1.0],width:1240,height:1754 });
                }
                if let Ok(tag) = store.create_tag(tag_name, color) {
                    doc.tags.push(tag);
                }
                let _ = store.save_document(&doc);
                documents.push(doc);
            }
        }
        let settings = model::AppSettings::load(&store.root);
        ui::set_appearance(&cc.egui_ctx, match settings.appearance.as_deref() {
            Some("light") => Some(egui::Theme::Light),
            Some("dark") => Some(egui::Theme::Dark),
            _ => None,
        });
        platform::set_tesseract_program(settings.tesseract_program.clone());
        platform::set_auto_orientation(settings.auto_orientation);
        let tags = store.all_tags().unwrap_or_default();
        let collections = store.all_collections().unwrap_or_default();
        let tag_rules = store.tag_rules().unwrap_or_default();
        let saved_searches = store.saved_searches().unwrap_or_default();
        let issuer_aliases = store.issuer_aliases().unwrap_or_default();
        {
            // Vignettes de pages supprimées : ménage discret en arrière-plan.
            let ids: HashSet<String> = documents
                .iter()
                .flat_map(|doc| doc.pages.iter().map(|page| page.id.clone()))
                .collect();
            let cache = store.root.join(thumbs::FOLDER);
            std::thread::spawn(move || thumbs::prune(&cache, &ids));
        }
        if read_only.is_none() && screenshot.is_none() {
            // Empreintes des fichiers d'origine (repérage des doublons à l'import) :
            // calculées une fois en arrière-plan, puis seulement pour les nouveaux.
            let root = store.root.clone();
            std::thread::spawn(move || {
                if let Ok(store) = papier::store::Store::open(root) {
                    if let Err(error) = store.index_fingerprints() {
                        report::background("fingerprints", &error);
                    }
                }
            });
        }
        let selected = documents.first().map(|d| d.id.clone());
        let (events_tx, events_rx) = std::sync::mpsc::channel();
        let (watch_commands, watch_events, watch_thread) = start_watch(
            store.root.clone(),
            settings.scan_folder.clone(),
            false, // dossier surveillé retiré des Préférences (0.7.3)
            settings.ocr_language,
        );
        // Lieu de référence : pas de synchronisation d'une base temporaire.
        let reference_settings = reference::Settings::load(&reference::settings_file());
        let synchronize = startup_error.is_none()
            && read_only.is_none()
            && screenshot.is_none()
            && !storage::forced_by_environment();
        let start_worker = |settings_path: PathBuf| {
            let repaint = cc.egui_ctx.clone();
            synchronize.then(|| {
                reference::start(store.root.clone(), settings_path, move || repaint.request_repaint())
            })
        };
        let first_status = |folder: &Option<PathBuf>| match folder {
            None => reference::Status::Off,
            Some(_) if read_only.is_some() => reference::Status::Off,
            Some(_) if synchronize => reference::Status::Checking,
            Some(_) => reference::Status::Error(t!("temporary database, synchronization paused").into()),
        };
        let reference_worker = start_worker(reference::settings_file());
        let reference_status = first_status(&reference_settings.dossier);
        // Sauvegarde sur NAS : même mécanique, sur sa propre destination.
        let nas_settings = reference::Settings::load(&reference::nas_settings_file());
        let nas = NasBackup {
            worker: start_worker(reference::nas_settings_file()),
            status: first_status(&nas_settings.dossier),
            folder: nas_settings.dossier,
            connection: nas_settings.connexion,
            backup: nas_settings.sauvegarde.dernier,
            backup_asked: false,
            backup_active: nas_settings.sauvegarde.active,
            backup_keep: nas_settings.sauvegarde.garder,
            error: None,
            recover_confirm: false,
            trash_confirm: None,
            draft: None,
        };
        let mut app = Self {
            store,
            documents,
            tags,
            collections,
            selected,
            page_index: 0,
            rail_filter: false,
            arrows_on_documents: false,
            arrows_used_by_list: false,
            scroll_to_selected_doc: false,
            preview_zoom: 1.0,
            preview_zoom_page: None,
            search: String::new(),
            search_focus: false,
            tag_filter: None,
            advanced: AdvancedSearch::default(),
            date_from: String::new(),
            date_to: String::new(),
            side_tab: SideTab::Documents,
            sidebar_open: true,
            more_menu: false,
            collapsed: HashSet::new(),
            fullscreen: false,
            editing_title: false,
            title_draft: String::new(),
            tag_modal: false,
            tag_draft: String::new(),
            tag_color: 0,
            tag_edit: None,
            tag_delete: None,
            tag_ask: None,
            collection_ask: None,
            tag_management: false,
            tag_rules,
            tag_suggestions: HashMap::new(),
            suggest_similar: settings.suggest_similar,
            check_similar_on_import: settings.check_similar_on_import,
            watch_originals: settings.watch_originals,
            originals: Originals::default(),
            rules_window: false,
            rule_draft: String::new(),
            rule_draft_tag: None,
            rule_edit: None,
            collection_filter: None,
            filter_cache: Default::default(),
            date_editor: None,
            filter_seen: Default::default(),
            collection_target: None,
            collection_management: false,
            collection_draft: String::new(),
            collection_color: 0,
            collection_edit: None,
            collection_delete: None,
            tag_convert: None,
            collection_convert: None,
            convert_keep: false,
            scan_modal: false,
            scan_test: false,
            scan_ui_test: false,
            scanner_checking: false,
            scanners: Vec::new(),
            selected_scanner: 0,
            scan_source: settings.scan_source.unwrap_or(ScanSource::Flatbed),
            preferred_scanner: settings.scanner_id.clone(),
            preferred_scanner_name: settings.scanner_name.clone(),
            scan_append: false,
            last_scanned_doc: None,
            scanner_error: None,
            report: None,
            toast_failure: false,
            settings_modal: false,
            help_modal: false,
            phone_codes: None,
            export_modal: false,
            delete_page_modal: false,
            export_searchable: true,
            native_export: None,
            delete_modal: false,
            multi: Vec::new(),
            selection_anchor: None,
            delete_many: Vec::new(),
            merge_order: Vec::new(),
            editor: false,
            editor_crop_drag: None,
            ocr_view: false,
            ocr_language: settings.ocr_language,
            scan_folder_draft: settings.scan_folder.to_string_lossy().into_owned(),
            scan_folder: settings.scan_folder,
            auto_import: settings.auto_import,
            paperwork_folder: settings.paperwork_folder,
            paperwork_progress: None,
            import_progress: None,
            import_cancel: None,
            paperwork_current: None,
            paperwork_summary: None,
            paperwork_cancel: None,
            ocr_reread_progress: None,
            ocr_reread_current: None,
            ocr_reread_summary: None,
            ocr_reread_modal: false,
            ocr_reread_cancel: None,
            orientation_modal: false,
            orientation_progress: None,
            orientation_current: None,
            orientation_found: Vec::new(),
            orientation_summary: None,
            orientation_cancel: None,
            orientation_rereading: None,
            duplicates: DuplicateSearch::default(),
            discard: DiscardReview::default(),
            trash,
            trash_review: TrashReview::default(),
            #[cfg(not(windows))]
            print_draft: None,
            #[cfg(windows)]
            window: 0,
            trash_purged: false,
            discard_cache: Default::default(),
            tag_edit_retention: Default::default(),
            usual_retention_unchecked: HashSet::new(),
            saved_searches,
            applied_search: None,
            search_draft: None,
            bundle: None,
            saved_counts: None,
            bundle_cancel: None,
            egui_context: cc.egui_ctx.clone(),
            watch_commands,
            watch_events,
            watch_thread: Some(watch_thread),
            new_document_name: String::new(),
            new_document_modal: false,
            work: Work::Idle,
            toast: None,
            textures: HashMap::new(),
            thumb_failed: HashSet::new(),
            thumb_pending: HashSet::new(),
            thumbnailer: {
                let repaint = cc.egui_ctx.clone();
                thumbs::Thumbnailer::start(Arc::new(move || repaint.request_repaint()))
            },
            events_tx,
            events_rx,
            started: std::time::Instant::now(),
            screenshot: screenshot.clone(),
            screenshot_saved: false,
            drop_hover: 0,
            drop_choice: None,
            reference_backup: reference_settings.sauvegarde.dernier.clone(),
            reference_backup_asked: false,
            backup_active: reference_settings.sauvegarde.active,
            backup_keep: reference_settings.sauvegarde.garder,
            duplicate_choice: None,
            list_view: papier::query::ListView::All,
            deadline_editor: None,
            amount_editor: None,
            totals: TotalsView::default(),
            amount_review: None,
            issuer_aliases,
            deadline_banner_closed: false,
            startup_reminders: papier::reminders::enabled(),
            reminders_checked: None,
            choice_filter: String::new(),
            choice_rename: None,
            side_list_filter: String::new(),
            storage_move_target: None,
            storage_switch_target: None,
            storage_progress: None,
            storage_error: None,
            reference_worker,
            reference_folder: reference_settings.dossier,
            reference_status,
            reference_error: None,
            reference_recover_confirm: None,
            reference_trash_confirm: None,
            reference_elsewhere: None,
            reference_finished: false,
            nas_finished: false,
            nas,
            phone: PhoneInbox::default(),
            read_only,
            closing: Closing::Open,
            check_updates: settings.check_updates,
            ui_language: settings.language.as_deref().and_then(i18n::Lang::from_tag),
            appearance: match settings.appearance.as_deref() {
                Some("light") => Some(egui::Theme::Light),
                Some("dark") => Some(egui::Theme::Dark),
                _ => None,
            },
            skipped_version: settings.skipped_version.clone(),
            tesseract_program: settings.tesseract_program.clone(),
            tesseract_ready: settings.tesseract_ready,
            ocr_engines: None,
            ocr_engines_checking: false,
            ocr_engines_checked_at: None,
            tesseract_watch: false,
            tesseract_new_modal: false,
            tesseract_newer: None,
            tesseract_latest: None,
            tesseract_skipped_version: settings.tesseract_skipped_version.clone(),
            tesseract_latest_asked: false,
            tesseract_latest_manual: false,
            update_available: None,
            update_installing: false,
            #[cfg(windows)]
            last_monitor: None,
            page_words: HashMap::new(),
            words_pending: HashSet::new(),
            words_retried: HashSet::new(),
            search_jump: None,
        };
        if screenshot.is_some() {
            app.search_focus = false;
        }
        if app.check_updates && screenshot.is_none() {
            app.start_update_check(false);
        }
        if repaired_tags > 0 {
            app.notify(t!("{count} badly named Paperwork tag(s) fixed (“,rgb(…” removed).", count = repaired_tags), false);
        }
        if let Some(error) = startup_error {
            app.storage_error = Some(error.clone());
            app.notify(error, true);
        }
        // Tesseract installé depuis la dernière session ? Vérifié sans bloquer l'ouverture.
        app.check_ocr_engines();
        app
    }

    fn persist_preferences(&self) {
        if self.read_only.is_some() {
            return;
        }
        model::AppSettings {
            data_dir: self.store.root.clone(),
            ocr_language: self.ocr_language,
            scan_folder: self.scan_folder.clone(),
            paperwork_folder: self.paperwork_folder.clone(),
            auto_import: self.auto_import,
            scanner_id: self.preferred_scanner.clone(),
            scanner_name: self.preferred_scanner_name.clone(),
            scan_source: Some(self.scan_source),
            check_updates: self.check_updates,
            language: self.ui_language.map(|lang| lang.code().to_string()),
            appearance: self.appearance.map(|theme| match theme {
                egui::Theme::Light => "light".to_string(),
                egui::Theme::Dark => "dark".to_string(),
            }),
            skipped_version: self.skipped_version.clone(),
            tesseract_program: self.tesseract_program.clone(),
            // En mode test (sans Tesseract), l'état réel du PC n'est pas modifié :
            // sinon le lancement normal suivant croirait à une nouvelle installation.
            tesseract_ready: if platform::tesseract_ignored() {
                model::AppSettings::load(&self.store.root).tesseract_ready
            } else {
                self.tesseract_ready
            },
            tesseract_skipped_version: self.tesseract_skipped_version.clone(),
            suggest_similar: self.suggest_similar,
            check_similar_on_import: self.check_similar_on_import,
            watch_originals: self.watch_originals,
            auto_orientation: platform::auto_orientation(),
        }
        .save();
    }

    /// Mémorise le scanner sélectionné et la source, pour la session et les suivantes.
    pub fn remember_scanner(&mut self) {
        let Some(device) = self.scanners.get(self.selected_scanner) else {
            return;
        };
        self.preferred_scanner = Some(device.id.clone());
        self.preferred_scanner_name = Some(device.name.clone());
        self.persist_preferences();
    }

    pub fn start_paperwork_import(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        if self.paperwork_progress.is_some() {
            self.notify(t!("The Paperwork import is already running."), true);
            return;
        }
        let folder = match rfd::FileDialog::new().set_directory(&self.paperwork_folder).pick_folder() {
            Some(folder) => folder,
            None => return,
        };
        self.paperwork_folder = folder.clone();
        self.persist_preferences();
        self.paperwork_summary = None;
        self.paperwork_current = None;
        self.paperwork_progress = Some((0, 0));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.paperwork_cancel = Some(cancel.clone());
        let tx = self.events_tx.clone();
        let root = self.store.root.clone();
        let language = self.ocr_language;
        std::thread::spawn(move || {
            let (paperwork_tx, paperwork_rx) = std::sync::mpsc::channel::<paperwork_import::Event>();
            let relay = std::thread::spawn(move || {
                while let Ok(event) = paperwork_rx.recv() {
                    if tx.send(Event::Paperwork(event)).is_err() { break; }
                }
            });
            paperwork_import::run(folder, root, language, paperwork_tx, cancel);
            let _ = relay.join();
        });
    }

    pub fn cancel_paperwork_import(&mut self) {
        if let Some(cancel) = &self.paperwork_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.notify(t!("Cancellation requested, finishing the current document…"), false);
        }
    }

    /// Vérifie en arrière-plan quels Tesseract sont présents (et leurs langues).
    pub fn check_ocr_engines(&mut self) {
        if self.ocr_engines_checking {
            return;
        }
        self.ocr_engines_checking = true;
        self.ocr_engines_checked_at = Some(std::time::Instant::now());
        let (tx, ctx, language) = (self.events_tx.clone(), self.egui_context.clone(), self.ocr_language);
        std::thread::spawn(move || {
            let _ = tx.send(Event::OcrEngines(platform::tesseract_report(language)));
            ctx.request_repaint();
        });
    }

    /// Tesseract utilisable avec les langues choisies (dernière vérification).
    pub fn tesseract_usable(&self) -> bool {
        self.ocr_engines.as_ref().is_some_and(|engines| engines.iter().any(|engine| engine.usable))
    }

    fn ocr_engines_found(&mut self, engines: Vec<platform::TesseractInfo>) {
        self.ocr_engines_checking = false;
        self.ocr_engines_checked_at = Some(std::time::Instant::now());
        let usable = engines.iter().any(|engine| engine.usable);
        self.ocr_engines = Some(engines);
        if usable {
            self.tesseract_watch = false;
        }
        // Absent (ou sans les langues) à la vérification précédente, présent maintenant.
        if self.tesseract_ready == Some(false) && usable {
            self.notify(t!("Tesseract is ready: the next recognitions will use it."), false);
            if self.documents.iter().any(|document| !document.pages.is_empty()) && self.read_only.is_none() {
                self.tesseract_new_modal = true;
            }
        }
        if self.tesseract_ready != Some(usable) {
            self.tesseract_ready = Some(usable);
            self.persist_preferences();
        }
        self.check_tesseract_latest();
    }

    /// Version du Tesseract utilisé (Windows seulement : ailleurs, le gestionnaire
    /// de paquets s'occupe des mises à jour).
    pub fn updatable_tesseract(&self) -> Option<String> {
        let engine = self.ocr_engines.as_ref()?.iter().find(|engine| engine.usable)?;
        cfg!(windows).then(|| engine.version.clone()).flatten()
    }

    /// « Vérifier à nouveau » : Tesseract présents et dernière version publiée.
    pub fn recheck_ocr(&mut self) {
        self.tesseract_latest_asked = false;
        self.tesseract_latest_manual = true;
        self.check_ocr_engines();
    }

    /// Une fois par session, si « Vérifier au démarrage » est coché : Tesseract
    /// a-t-il une version plus récente ? Ceux de NAPS2 et Paperwork suivent leur logiciel.
    fn check_tesseract_latest(&mut self) {
        if self.tesseract_latest_asked
            || !(self.check_updates || self.tesseract_latest_manual)
            || self.updatable_tesseract().is_none()
        {
            return;
        }
        self.tesseract_latest_asked = true;
        let (tx, ctx) = (self.events_tx.clone(), self.egui_context.clone());
        std::thread::spawn(move || {
            let _ = tx.send(Event::TesseractLatest(update::latest_tesseract().map_err(|error| format!("{error:#}"))));
            ctx.request_repaint();
        });
    }

    fn tesseract_latest_found(&mut self, latest: Result<String, String>) {
        let manual = std::mem::take(&mut self.tesseract_latest_manual);
        let latest = match latest {
            Ok(latest) => latest,
            Err(error) => {
                report::background("latest Tesseract version", &error);
                if manual {
                    self.notify(t!("Latest version of Tesseract unknown: {error}", error = error), true);
                }
                return;
            }
        };
        self.tesseract_latest = Some(latest.clone());
        let Some(installed) = self.updatable_tesseract() else {
            return;
        };
        if update::is_newer(&latest, &installed) && self.tesseract_skipped_version.as_deref() != Some(latest.as_str()) {
            if self.tesseract_newer.is_none() {
                self.notify(
                    t!("New version of Tesseract available: {latest} (installed: {installed}). See Preferences › Text recognition.", latest = latest, installed = installed),
                    false,
                );
            }
            self.tesseract_newer = Some(latest);
        } else {
            self.tesseract_newer = None;
        }
    }

    /// Ne plus signaler cette version de Tesseract.
    pub fn skip_tesseract_version(&mut self) {
        self.tesseract_skipped_version = self.tesseract_newer.take();
        self.persist_preferences();
    }

    /// Ouvre la page de téléchargement officielle et guette l'installation.
    pub fn open_tesseract_download(&mut self) {
        if let Err(error) = open::that_detached(platform::tesseract_download_page()) {
            self.notify(t!("Could not open the browser: {error}", error = error), true);
            return;
        }
        self.tesseract_watch = true;
    }

    /// Désigne à la main l'exécutable Tesseract.
    pub fn choose_tesseract_program(&mut self) {
        let mut dialog = rfd::FileDialog::new().set_title(t!("Where is Tesseract?"));
        if cfg!(windows) {
            dialog = dialog.add_filter("tesseract.exe", &["exe"]);
        }
        if let Some(folder) = self.tesseract_program.as_ref().and_then(|path| path.parent()) {
            dialog = dialog.set_directory(folder);
        }
        let Some(mut program) = dialog.pick_file() else {
            return;
        };
        // Un dossier choisi par erreur à la place du programme : on cherche dedans.
        if program.is_dir() {
            program = program.join(if cfg!(windows) { "tesseract.exe" } else { "tesseract" });
        }
        let name = program.file_stem().map(|stem| stem.to_string_lossy().to_lowercase()).unwrap_or_default();
        if name != "tesseract" {
            self.notify(t!("Choose the tesseract program (tesseract.exe on Windows)."), true);
            return;
        }
        self.tesseract_program = Some(program.clone());
        platform::set_tesseract_program(Some(program));
        self.persist_preferences();
        self.check_ocr_engines();
    }

    /// Revient à la recherche automatique.
    pub fn forget_tesseract_program(&mut self) {
        self.tesseract_program = None;
        platform::set_tesseract_program(None);
        self.persist_preferences();
        self.check_ocr_engines();
    }

    pub fn start_ocr_reread(&mut self, scope: RereadScope) {
        let paperwork_only = scope == RereadScope::Paperwork;
        if self.refuse_in_read_only() {
            return;
        }
        if self.ocr_reread_progress.is_some() {
            self.notify(t!("An OCR re-reading is already running."), true);
            self.ocr_reread_modal = true;
            return;
        }
        let documents = if paperwork_only {
            match self.store.paperwork_documents() {
                Ok(ids) => self.documents.iter().filter(|document| ids.contains(&document.id)).cloned().collect::<Vec<_>>(),
                Err(error) => {
                    self.notify(t!("Could not find the Paperwork documents: {error}", error = error), true);
                    return;
                }
            }
        } else if scope == RereadScope::All {
            self.documents.clone()
        } else {
            self.selected_doc().cloned().into_iter().collect::<Vec<_>>()
        };
        let total = documents.iter().map(|document| document.pages.len()).sum::<usize>();
        if total == 0 {
            let message = if scope == RereadScope::All {
                t!("No page to re-read.")
            } else if paperwork_only {
                t!("No page imported from Paperwork to re-read.")
            } else {
                t!("This document has no page to re-read.")
            };
            self.notify(message, false);
            if scope != RereadScope::Selected {
                self.ocr_reread_summary = Some(message.to_string());
            }
            return;
        }
        self.ocr_reread_summary = None;
        self.ocr_reread_current = None;
        self.ocr_reread_progress = Some((0, total));
        self.ocr_reread_modal = true;
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.ocr_reread_cancel = Some(cancel.clone());
        let tx = self.events_tx.clone();
        let root = self.store.root.clone();
        let language = self.ocr_language;
        let context = self.egui_context.clone();
        std::thread::spawn(move || {
            let (reread_tx, reread_rx) = std::sync::mpsc::channel::<ocr_reread::Event>();
            let relay = std::thread::spawn(move || {
                while let Ok(event) = reread_rx.recv() {
                    if tx.send(Event::OcrReread(event)).is_err() {
                        break;
                    }
                    // Wake egui for every page, rather than waiting for the batch.
                    context.request_repaint();
                }
            });
            ocr_reread::run(documents, root, language, reread_tx, cancel);
            let _ = relay.join();
        });
    }

    pub fn regenerate_paperwork_titles(&mut self) {
        let mut updated = 0;
        let mut errors = Vec::new();
        for document in &mut self.documents {
            match self.store.regenerate_paperwork_title(document) {
                Ok(Some(title)) => {
                    document.title = title;
                    document.modified_at = chrono::Utc::now();
                    updated += 1;
                }
                Ok(None) => {}
                Err(error) => errors.push(error.to_string()),
            }
        }
        self.notify(
            if errors.is_empty() {
                t!("{count} title(s) regenerated. Custom titles are kept.", count = updated)
            } else {
                t!("{count} title(s) regenerated, {errors} error(s): {first}", count = updated, errors = errors.len(), first = errors[0])
            },
            !errors.is_empty(),
        );
    }

    /// Répartit à nouveau, page par page, le texte des PDF importés avant la correction.
    pub fn repair_pdf_texts(&mut self) {
        if !matches!(self.work, Work::Idle) {
            self.notify(t!("A task is running: try again when it is finished."), true);
            return;
        }
        self.work = Work::Saving;
        self.notify(t!("Repairing the text of PDFs…"), false);
        let (tx, ctx, root) = (self.events_tx.clone(), self.egui_context.clone(), self.store.root.clone());
        std::thread::spawn(move || {
            let result = pages::repair_pdf_texts(&root).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Event::PdfTextsRepaired(result));
            ctx.request_repaint();
        });
    }

    /// Préférences › OCR : redresser les pages au scan et à l'import.
    pub fn set_auto_orientation(&mut self, enabled: bool) {
        platform::set_auto_orientation(enabled);
        self.persist_preferences();
    }

    /// Vérifie le sens de toutes les pages de la base, en arrière-plan.
    /// Rien n'est tourné sans l'accord de l'utilisateur (`apply_orientation`).
    /// `document` : un seul document (menu Actions), sinon toute la base.
    pub fn start_orientation_check(&mut self, document: Option<String>) {
        self.orientation_modal = true;
        if self.orientation_progress.is_some() || self.orientation_rereading.is_some() {
            return;
        }
        if platform::orientation_method() == platform::OrientationMethod::None {
            self.orientation_summary = Some(t!("No text recognition engine: install Tesseract to check the direction of the pages.").to_string());
            return;
        }
        let documents: Vec<Document> = match &document {
            Some(id) => self.documents.iter().filter(|doc| &doc.id == id).cloned().collect(),
            None => self.documents.clone(),
        };
        let total = documents.iter().map(|document| document.pages.len()).sum::<usize>();
        self.orientation_found.clear();
        self.orientation_summary = None;
        self.orientation_current = None;
        if total == 0 {
            self.orientation_summary = Some(t!("No page to check.").to_string());
            return;
        }
        self.orientation_progress = Some((0, total));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.orientation_cancel = Some(cancel.clone());
        let (tx, root, language, context) = (self.events_tx.clone(), self.store.root.clone(), self.ocr_language, self.egui_context.clone());
        std::thread::spawn(move || {
            let (check_tx, check_rx) = std::sync::mpsc::channel::<orientation::Event>();
            let relay = std::thread::spawn(move || {
                while let Ok(event) = check_rx.recv() {
                    if tx.send(Event::Orientation(event)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            });
            orientation::check(documents, root, language, check_tx, cancel);
            let _ = relay.join();
        });
    }

    /// Préférences › Doublons : compare tous les documents en arrière-plan.
    pub fn start_duplicate_search(&mut self) {
        self.duplicates.modal = true;
        if self.duplicates.progress.is_some() {
            return;
        }
        let search = &mut self.duplicates;
        search.pairs.clear();
        search.index = 0;
        search.pages = [0, 0];
        search.confirm = None;
        search.summary = None;
        search.imported.clear();
        search.deleted = 0;
        search.ignored = 0;
        if self.documents.len() < 2 {
            search.summary = Some(t!("No duplicates found.").to_string());
            return;
        }
        search.progress = Some((0, 0));
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        search.cancel = Some(cancel.clone());
        let (tx, root, documents, context) =
            (self.events_tx.clone(), self.store.root.clone(), self.documents.clone(), self.egui_context.clone());
        std::thread::spawn(move || {
            let (search_tx, search_rx) = std::sync::mpsc::channel::<duplicates::Event>();
            let relay = std::thread::spawn(move || {
                while let Ok(event) = search_rx.recv() {
                    if tx.send(Event::Duplicates(event)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            });
            duplicates::search(root, documents, search_tx, cancel);
            let _ = relay.join();
        });
    }

    pub fn cancel_duplicate_search(&mut self) {
        if let Some(cancel) = &self.duplicates.cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    fn duplicates_event(&mut self, event: duplicates::Event) {
        let search = &mut self.duplicates;
        match event {
            duplicates::Event::Progress { done, total } => search.progress = Some((done, total)),
            duplicates::Event::Done(report) => {
                search.progress = None;
                search.cancel = None;
                // Documents supprimés pendant la recherche : leurs paires sont écartées.
                let known: HashSet<&str> = self.documents.iter().map(|doc| doc.id.as_str()).collect();
                search.pairs = report
                    .pairs
                    .into_iter()
                    .filter(|pair| known.contains(pair.first.as_str()) && known.contains(pair.second.as_str()))
                    .collect();
                search.index = 0;
                search.pages = [0, 0];
                search.summary = Some(if let Some(error) = report.error {
                    t!("The search failed: {error}", error = error)
                } else if report.cancelled {
                    t!("Search interrupted.").to_string()
                } else if search.pairs.is_empty() {
                    t!("{count} documents compared: no duplicates found.", count = report.compared)
                } else {
                    t!(
                        "{count} documents compared: {pairs} pair(s) of documents look alike.",
                        count = report.compared,
                        pairs = search.pairs.len()
                    )
                });
            }
        }
    }

    /// Paire suivante (la paire affichée reste dans la liste : « Plus tard »).
    pub fn next_duplicate(&mut self, step: isize, later: bool) {
        let search = &mut self.duplicates;
        let count = search.pairs.len();
        if count == 0 {
            return;
        }
        // Après un import, « Décider plus tard » sur la dernière paire ferme la fenêtre.
        if later && !search.imported.is_empty() && search.index + 1 == count {
            search.modal = false;
            return;
        }
        search.index = (search.index as isize + step).rem_euclid(count as isize) as usize;
        search.pages = [0, 0];
        search.confirm = None;
    }

    /// Paire dont un document a disparu (supprimé ailleurs) : retirée.
    pub fn drop_missing_duplicate(&mut self) {
        self.drop_current_duplicate();
    }

    /// Retire la paire affichée de la liste.
    fn drop_current_duplicate(&mut self) {
        let search = &mut self.duplicates;
        if search.index < search.pairs.len() {
            search.pairs.remove(search.index);
        }
        if search.index >= search.pairs.len() {
            search.index = 0;
        }
        search.pages = [0, 0];
        search.confirm = None;
        self.close_reviewed_import();
    }

    /// Vérification après un import : tout est vu, la fenêtre se ferme.
    fn close_reviewed_import(&mut self) {
        if self.duplicates.pairs.is_empty() && !self.duplicates.imported.is_empty() {
            self.duplicates.modal = false;
        }
    }

    /// Après un import ou un scan : cherche en arrière-plan si un document déjà
    /// dans la base ressemble aux nouveaux.
    fn check_similar(&mut self, ids: &[String]) {
        let versions = std::mem::take(&mut self.originals.versions);
        if !self.check_similar_on_import || ids.is_empty() || self.documents.len() < 2 {
            return;
        }
        let imported: HashSet<String> = ids.iter().cloned().collect();
        let documents = self.documents.clone();
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            let pairs = papier::store::Store::open(root)
                .and_then(|store| duplicates::similar_to_new(&store, &documents, &imported, &versions))
                .unwrap_or_else(|error| {
                    report::background("duplicates at import", &error);
                    Vec::new()
                });
            if !pairs.is_empty() {
                let _ = tx.send(Event::SimilarFound { imported, pairs });
                repaint.request_repaint();
            }
        });
    }

    /// Résultat de `check_similar` : la fenêtre des doublons s'ouvre sur ces paires.
    fn similar_found(&mut self, imported: HashSet<String>, pairs: Vec<duplicates::Pair>) {
        let known: HashSet<&str> = self.documents.iter().map(|doc| doc.id.as_str()).collect();
        let mut pairs: Vec<_> = pairs
            .into_iter()
            .filter(|pair| known.contains(pair.first.as_str()) && known.contains(pair.second.as_str()))
            .collect();
        if pairs.is_empty() {
            return;
        }
        // Le document qui vient d'arriver à gauche.
        for pair in &mut pairs {
            if !imported.contains(&pair.first) {
                std::mem::swap(&mut pair.first, &mut pair.second);
            }
        }
        if self.duplicates.modal || self.duplicates.progress.is_some() {
            // Une recherche est déjà ouverte : ne pas la remplacer.
            self.notify(t!("The import looks like a document already in the database: see Preferences › Duplicates."), false);
            return;
        }
        self.duplicates = DuplicateSearch {
            modal: true,
            summary: Some(if imported.len() > 1 {
                t!("Some of the documents just added look like documents already in the database.").to_string()
            } else {
                t!("The document just added looks like one already in the database.").to_string()
            }),
            pairs,
            imported,
            ..DuplicateSearch::default()
        };
    }

    /// Cherche en arrière-plan les fichiers d'origine modifiés depuis l'import.
    pub fn check_originals(&mut self, manual: bool) {
        if self.originals.checking
            || self.read_only.is_some()
            || self.storage_progress.is_some()
            || !matches!(self.work, Work::Idle)
            || !matches!(self.closing, Closing::Open)
        {
            return;
        }
        self.originals.checking = true;
        self.originals.manual = manual;
        self.originals.checked_at = Some(std::time::Instant::now());
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            let result = papier::store::Store::open(root)
                .and_then(|store| store.changed_originals())
                .map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::OriginalsChecked(result));
            repaint.request_repaint();
        });
    }

    /// Au lancement, puis quand on revient dans Papier (après avoir modifié un
    /// fichier dans Word, par exemple), au plus une fois par minute.
    fn watch_originals_tick(&mut self, ctx: &egui::Context) {
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(true));
        let back = focused && !self.originals.focused;
        self.originals.focused = focused;
        if !self.watch_originals || self.screenshot.is_some() {
            return;
        }
        let due = match self.originals.checked_at {
            None => true,
            Some(when) => back && when.elapsed() > std::time::Duration::from_secs(60),
        };
        if due {
            self.check_originals(false);
        }
    }

    fn originals_checked(&mut self, result: Result<Vec<papier::origins::Changed>, String>) {
        self.originals.checking = false;
        let manual = std::mem::take(&mut self.originals.manual);
        match result {
            Ok(changed) => {
                if manual {
                    self.originals.banner_closed = false;
                    self.notify(
                        if changed.is_empty() {
                            t!("No original file has changed since its import.").to_string()
                        } else {
                            t!("{count} original file(s) changed since the import: see the banner at the top of the window.", count = changed.len())
                        },
                        false,
                    );
                }
                self.originals.changed = changed;
            }
            Err(error) if manual => self.notify(error, true),
            Err(error) => report::background("originals", &error),
        }
    }

    /// « Ignorer cette version ».
    pub fn ignore_original(&mut self, changed: &papier::origins::Changed) {
        if self.refuse_in_read_only() {
            return;
        }
        match self.store.ignore_version(changed) {
            Ok(()) => self.originals.changed.retain(|c| c.origin.path != changed.origin.path),
            Err(error) => self.notify(error.to_string(), true),
        }
    }

    /// Importe la nouvelle version comme un document à part.
    pub fn import_version(&mut self, changed: &papier::origins::Changed) {
        if self.refuse_in_read_only() || !matches!(self.work, Work::Idle) {
            return;
        }
        self.originals.changed.retain(|c| c.origin.path != changed.origin.path);
        self.originals.versions.push((changed.origin.path.clone(), changed.origin.document_id.clone()));
        self.import_now(vec![changed.origin.path.clone()]);
    }

    /// Relit ces fichiers d'origine et remplace leurs pages dans les documents.
    /// Faux si rien n'a démarré.
    pub fn update_originals(&mut self, list: Vec<papier::origins::Changed>) -> bool {
        if self.refuse_in_read_only() || !matches!(self.work, Work::Idle) || list.is_empty() {
            return false;
        }
        self.work = Work::Importing;
        self.originals.updated = 0;
        self.originals.errors.clear();
        let jobs: Vec<_> = list
            .into_iter()
            .filter_map(|changed| {
                let document = self.documents.iter().find(|doc| doc.id == changed.origin.document_id)?.clone();
                Some((changed, document))
            })
            .collect();
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let language = self.ocr_language;
        let mut progress = self.import_tracking();
        std::thread::spawn(move || {
            let total = jobs.len();
            for (index, (changed, document)) in jobs.into_iter().enumerate() {
                let result =
                    papier::origins::prepare_update(&root, &changed, &document, language, (index + 1, total), &mut progress)
                        .map_err(|error| format!("{error:#}"));
                let cancelled = matches!(result, Ok(None));
                let _ = tx.send(Event::OriginalRead(Box::new(changed), result));
                if cancelled {
                    break;
                }
            }
            let _ = tx.send(Event::OriginalsUpdated);
        });
        true
    }

    /// Nouvelle version lue : posée dans le document tel qu'il est maintenant.
    fn original_read(&mut self, changed: &papier::origins::Changed, result: Result<Option<papier::origins::Update>, String>) {
        let update = match result {
            Ok(Some(update)) => update,
            Ok(None) => return,
            Err(error) => {
                self.originals.errors.push(format!("{} : {error}", changed.title));
                return;
            }
        };
        let id = &changed.origin.document_id;
        let Some(index) = self.documents.iter().position(|doc| &doc.id == id) else {
            update.discard(&self.store.root);
            return;
        };
        let mut document = self.documents[index].clone();
        let old: Vec<String> = document.pages.iter().map(|page| page.id.clone()).collect();
        let result = self.store.apply_update(&mut document, &update);
        // Une erreur tardive (nom du fichier) laisse quand même la mise à jour faite.
        let applied = document.pages.iter().any(|page| !old.contains(&page.id));
        if let Err(error) = result {
            self.originals.errors.push(format!("{} : {error:#}", changed.title));
            if !applied {
                update.discard(&self.store.root);
                return;
            }
        }
        for page in old.iter().filter(|page| !document.pages.iter().any(|p| &p.id == *page)) {
            self.invalidate(page);
        }
        if self.selected.as_deref() == Some(id.as_str()) {
            self.page_index = self.page_index.min(document.pages.len().saturating_sub(1));
            self.editor = false;
            self.ocr_view = false;
        }
        self.documents[index] = document;
        self.originals.updated += 1;
        self.originals.last_updated = Some(id.clone());
        self.originals.changed.retain(|c| c.origin.path != changed.origin.path);
    }

    fn originals_updated(&mut self) {
        self.work = Work::Idle;
        self.import_progress = None;
        let cancelled = self.import_cancel.take().is_some_and(|c| c.load(std::sync::atomic::Ordering::Relaxed));
        let errors = std::mem::take(&mut self.originals.errors);
        let updated = self.originals.updated;
        if let Some(id) = self.originals.last_updated.take().filter(|_| updated == 1) {
            self.show_document(&id);
        }
        let mut message = Vec::new();
        if updated > 0 {
            message.push(t!("{count} document(s) updated from the original file.", count = updated));
        }
        if cancelled {
            message.push(t!("Update cancelled.").to_string());
        }
        message.extend(errors.first().cloned());
        if !message.is_empty() {
            self.notify(message.join(" "), !errors.is_empty());
        }
        if let Some((files, append)) = self.originals.pending_import.take().filter(|_| !cancelled) {
            self.start_import(files, append);
        }
    }

    /// Préférences : retrouver dans un dossier les fichiers des documents
    /// importés avant que leur emplacement soit retenu.
    pub fn link_originals(&mut self) {
        if self.refuse_in_read_only() || self.originals.linking {
            return;
        }
        let Some(folder) = rfd::FileDialog::new().set_title(t!("Folder that contains your original files")).pick_folder() else {
            return;
        };
        self.originals.linking = true;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            let result = papier::store::Store::open(root)
                .and_then(|store| store.link_originals(&[folder]))
                .map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::OriginalsLinked(result));
            repaint.request_repaint();
        });
    }

    /// « Garder les deux » : la paire n'est plus jamais proposée.
    pub fn ignore_duplicate(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        let Some(pair) = self.duplicates.pairs.get(self.duplicates.index).cloned() else { return };
        if let Err(error) = self.store.ignore_duplicate(&pair.first, &pair.second) {
            self.notify(error.to_string(), true);
            return;
        }
        self.duplicates.ignored += 1;
        self.drop_current_duplicate();
    }

    /// Oublie les paires écartées (« Garder les deux ») : la prochaine
    /// recherche les proposera de nouveau.
    pub fn forget_ignored_duplicates(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        match self.store.forget_ignored_duplicates() {
            Ok(count) => self.notify(t!("{count} pair(s) will be proposed again.", count = count), false),
            Err(error) => self.notify(error.to_string(), true),
        }
    }

    /// Supprime `doomed`, doublon de `kept`, après confirmation dans la fenêtre.
    /// Si demandé, `kept` reçoit d'abord ses étiquettes, ses collections et son
    /// échéance (s'il n'en a pas).
    pub fn delete_duplicate(&mut self, doomed: &str, kept: &str) {
        if self.refuse_in_read_only() {
            return;
        }
        let (Some(gone), Some(mut keep)) = (
            self.documents.iter().find(|doc| doc.id == doomed).cloned(),
            self.documents.iter().find(|doc| doc.id == kept).cloned(),
        ) else {
            self.drop_current_duplicate();
            return;
        };
        if self.duplicates.transfer {
            let mut changed = false;
            for tag in &gone.tags {
                if !keep.tags.iter().any(|t| t.id == tag.id) {
                    keep.tags.push(tag.clone());
                    changed = true;
                }
            }
            if keep.deadline.date.is_none() && gone.deadline.date.is_some() {
                keep.deadline = gone.deadline.clone();
                changed = true;
            }
            if changed {
                keep.modified_at = chrono::Utc::now();
                if let Err(error) = self.store.save_document(&keep) {
                    self.notify(error.to_string(), true);
                    return;
                }
            }
            for collection in &gone.collections {
                if keep.collections.iter().any(|c| c.id == collection.id) {
                    continue;
                }
                if let Err(error) = self.store.add_to_collection(&collection.id, std::slice::from_ref(&keep.id)) {
                    self.notify(error.to_string(), true);
                    return;
                }
                keep.collections.push(collection.clone());
            }
            if let Some(doc) = self.documents.iter_mut().find(|doc| doc.id == kept) {
                *doc = keep;
            }
        }
        let was_selected = self.selected.as_deref() == Some(doomed);
        if !self.trash_documents(std::slice::from_ref(&gone.id)) {
            return;
        }
        if was_selected {
            self.selected = Some(kept.to_string());
        }
        self.duplicates.deleted += 1;
        // Les autres paires qui citaient le document supprimé n'ont plus lieu d'être.
        let current = self.duplicates.index;
        let mut index = 0;
        let mut new_index = 0;
        self.duplicates.pairs.retain(|pair| {
            let keep_pair = pair.first != doomed && pair.second != doomed;
            if keep_pair && index < current {
                new_index += 1;
            }
            index += 1;
            keep_pair
        });
        self.duplicates.index = if new_index < self.duplicates.pairs.len() { new_index } else { 0 };
        self.duplicates.pages = [0, 0];
        self.duplicates.confirm = None;
        self.close_reviewed_import();
    }

    /// Met des documents à la corbeille et le dit. Ils y gardent tout (pages,
    /// fichiers d'origine, étiquettes, collections) pendant 30 jours.
    pub fn trash_documents(&mut self, ids: &[String]) -> bool {
        if self.refuse_in_read_only() {
            return false;
        }
        if let Err(error) = self.store.trash_documents(ids) {
            self.notify(t!("The document could not be deleted: {error}", error = error), true);
            return false;
        }
        let message = match self.documents.iter().find(|doc| ids.len() == 1 && doc.id == ids[0]) {
            Some(doc) => t!("“{title}” moved to the trash.", title = doc.title),
            None => t!("{count} documents moved to the trash.", count = ids.len()),
        };
        self.documents.retain(|doc| !ids.contains(&doc.id));
        self.multi.retain(|id| !ids.contains(id));
        self.originals.changed.retain(|c| !ids.contains(&c.origin.document_id));
        if self.selected.as_ref().is_none_or(|id| ids.contains(id)) {
            self.selected = self.documents.first().map(|doc| doc.id.clone());
            self.page_index = 0;
            self.editor = false;
        }
        self.trash = self.store.trashed().unwrap_or_default();
        self.notify(message, false);
        true
    }

    /// Sort des documents de la corbeille ; un seul : il est montré.
    pub fn restore_documents(&mut self, ids: &[String]) {
        if self.refuse_in_read_only() {
            return;
        }
        let next = self.trash_neighbour(ids);
        if let Err(error) = self.store.restore_documents(ids) {
            self.notify(t!("Could not restore: {error}", error = error), true);
            return;
        }
        self.documents = self.store.documents().unwrap_or_default();
        self.trash = self.store.trashed().unwrap_or_default();
        self.trash_review.selected = next;
        self.trash_review.page = 0;
        self.trash_review.confirm = None;
        let title = self.documents.iter().find(|doc| ids.len() == 1 && doc.id == ids[0]).map(|doc| doc.title.clone());
        if let Some(first) = ids.first() {
            self.selected = Some(first.clone());
            self.page_index = 0;
            self.editor = false;
            self.scroll_to_selected_doc = true;
        }
        self.notify(
            match title {
                Some(title) => t!("“{title}” restored.", title = title),
                None => t!("{count} documents restored.", count = ids.len()),
            },
            false,
        );
    }

    /// Supprime définitivement des documents de la corbeille, après confirmation.
    pub fn delete_from_trash(&mut self, ids: &[String]) {
        if self.refuse_in_read_only() {
            return;
        }
        let next = self.trash_neighbour(ids);
        let mut failed = 0;
        for id in ids {
            let Some(document) = self.trash.iter().map(|t| &t.document).find(|doc| &doc.id == id).cloned() else { continue };
            if self.store.delete_document(&document).is_err() {
                failed += 1;
                continue;
            }
            for page in &document.pages {
                self.invalidate(&page.id);
            }
        }
        self.trash = self.store.trashed().unwrap_or_default();
        self.trash_review.selected = next;
        self.trash_review.page = 0;
        self.trash_review.confirm = None;
        if failed > 0 {
            self.notify(t!("{count} document(s) could not be deleted.", count = failed), true);
        } else {
            self.notify(t!("{count} document(s) deleted permanently.", count = ids.len()), false);
        }
    }

    /// Document de la corbeille à montrer une fois `ids` partis.
    fn trash_neighbour(&self, ids: &[String]) -> Option<String> {
        let shown = self.trash_review.selected.as_ref().filter(|id| ids.contains(id)).or(ids.first())?;
        let index = self.trash.iter().position(|t| &t.document.id == shown)?;
        let left = |t: &&papier::store::Trashed| !ids.contains(&t.document.id);
        self.trash[index..].iter().find(left).or_else(|| self.trash[..index].iter().rfind(left)).map(|t| t.document.id.clone())
    }

    /// Ménage de la corbeille (plus de 30 jours), une fois par session et
    /// seulement quand la base est la plus récente : sinon ce ménage passerait
    /// pour une modification et l'emporterait sur celles d'un autre PC.
    fn purge_trash_once(&mut self) {
        let settled = |status: &reference::Status| matches!(status, reference::Status::Off | reference::Status::UpToDate { .. });
        if self.trash_purged
            || self.read_only.is_some()
            || self.screenshot.is_some()
            || self.trash_review.modal
            || !settled(&self.reference_status)
            || !settled(&self.nas.status)
        {
            return;
        }
        self.trash_purged = true;
        let now = chrono::Utc::now();
        if self.trash.iter().all(|t| t.days_left(now) > 0) {
            return;
        }
        if let Err(error) = self.store.purge_trash(now) {
            report::background("trash", &error);
        }
        self.trash = self.store.trashed().unwrap_or_default();
    }

    /// Ouvre « Papier sur votre téléphone ». L'adresse IP du NAS est cherchée à part.
    pub fn open_phone_codes(&mut self) {
        self.help_modal = false;
        self.settings_modal = false;
        let searching = self.nas.connection.clone().zip(self.nas.folder.clone()).map(|(connection, folder)| {
            let (tx, rx) = std::sync::mpsc::channel();
            let repaint = self.egui_context.clone();
            std::thread::spawn(move || {
                let ip = papier::nas::ipv4(&connection);
                let _ = tx.send(phone::code(&phone::nas_link(&connection, &folder, ip.as_deref())));
                repaint.request_repaint();
            });
            rx
        });
        self.phone_codes = Some(PhoneCodes { install: phone::code(phone::DOWNLOAD), nas: None, searching, connect: false });
    }

    /// Importe les envois du téléphone, quand rien d'autre n'est en cours et que
    /// la base est la plus récente (même précaution que `purge_trash_once`,
    /// mais un disque externe débranché n'empêche pas l'import).
    fn import_from_phone(&mut self) {
        let settled = |status: &reference::Status| matches!(status, reference::Status::Off | reference::Status::UpToDate { .. });
        if self.phone.waiting.is_empty()
            || !matches!(self.work, Work::Idle)
            || self.read_only.is_some()
            || self.screenshot.is_some()
            || self.duplicate_choice.is_some()
            || self.reference_elsewhere.is_some()
            || !matches!(self.closing, Closing::Open)
            || self.storage_progress.is_some()
            || !(settled(&self.reference_status) || matches!(self.reference_status, reference::Status::Offline { .. }))
            || !settled(&self.nas.status)
        {
            return;
        }
        let mut sends = std::mem::take(&mut self.phone.waiting);
        sends.retain(|send| !self.phone.skipped.contains(&send.folder));
        if sends.is_empty() {
            return;
        }
        self.phone.importing = sends.iter().map(|send| send.folder.clone()).collect();
        self.work = Work::Importing;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        let language = self.ocr_language;
        let mut progress = self.import_tracking();
        std::thread::spawn(move || {
            let result = reception::import(&root, &sends, language, &mut progress).map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::FromPhone(result));
            repaint.request_repaint();
        });
    }

    /// Envois importés : ajoutés à la liste sans changer le document affiché.
    fn phone_imported(&mut self, result: Result<reception::Outcome, String>) {
        self.work = Work::Idle;
        self.import_progress = None;
        self.import_cancel = None;
        let importing = std::mem::take(&mut self.phone.importing);
        let outcome = match result {
            Ok(outcome) => outcome,
            Err(error) => {
                self.phone.skipped.extend(importing);
                self.notify(error, true);
                return;
            }
        };
        if outcome.report.cancelled {
            self.phone.skipped.extend(importing);
        }
        self.tags = self.store.all_tags().unwrap_or_default();
        for change in &outcome.tagged {
            let id = std::slice::from_ref(&change.document);
            for (list, on) in [(&change.removed, false), (&change.added, true)] {
                for tag in list {
                    self.set_tag_on(id, tag, on);
                }
            }
        }
        if !outcome.tagged.is_empty() {
            self.notify(t!("Tags changed from the phone on {count} document(s).", count = outcome.tagged.len()), false);
        }
        for title in &outcome.missing {
            self.notify(t!("The tags chosen on the phone for “{title}” were not applied: this document is no longer in the database.", title = title), true);
        }
        let ids: Vec<String> = outcome.report.documents.iter().map(|d| d.id.clone()).collect();
        self.documents.splice(0..0, outcome.report.documents);
        if self.selected.is_none() {
            self.selected = ids.first().cloned();
        }
        for (send, error) in outcome.failed {
            self.phone.skipped.push(send.folder);
            self.notify(t!("“{title}”, sent from the phone, could not be imported: {error}. It stays on the NAS.", title = send.title, error = error), true);
        }
        for title in &outcome.known {
            self.notify(t!("A document sent from the phone was already in the database: “{title}”.", title = title), false);
        }
        if !ids.is_empty() {
            self.notify(t!("{count} document(s) received from the phone.", count = ids.len()), false);
            self.suggest_tags(&ids, false);
            self.check_similar(&ids);
        }
    }

    /// Documents dont la durée de conservation est dépassée aujourd'hui.
    pub fn discard_candidates(&mut self) -> Vec<papier::retention::Candidate> {
        let today = chrono::Local::now().date_naive();
        self.discard_cache.get(&self.documents, today).to_vec()
    }

    /// Nombre de documents qui peuvent être jetés (lien sous MES DOCUMENTS).
    pub fn discard_count(&mut self) -> usize {
        let today = chrono::Local::now().date_naive();
        self.discard_cache.get(&self.documents, today).len()
    }

    /// Ce qui aide à reconnaître l'émetteur : corrections retenues et
    /// émetteurs déjà saisis.
    pub fn issuer_hints(&self) -> papier::amounts::IssuerHints {
        papier::amounts::IssuerHints { aliases: self.issuer_aliases.clone(), known: self.known_issuers().into_iter().map(|(name, _)| name).collect() }
    }

    /// Émetteurs déjà saisis, du plus fréquent au plus rare (une écriture par émetteur).
    pub fn known_issuers(&self) -> Vec<(String, usize)> {
        let mut counts: HashMap<String, (String, usize)> = HashMap::new();
        for doc in &self.documents {
            let issuer = doc.expense.issuer.trim();
            if !issuer.is_empty() {
                counts.entry(papier::query::tag_key(issuer)).or_insert_with(|| (issuer.to_string(), 0)).1 += 1;
            }
        }
        let mut list: Vec<(String, usize)> = counts.into_values().collect();
        list.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        list
    }

    /// Ouvre la fenêtre « Émetteur et montant », remplie avec ce qui est
    /// saisi, sinon avec ce que le texte propose.
    pub fn edit_expense(&mut self, id: &str) {
        let hints = self.issuer_hints();
        let Some(doc) = self.documents.iter().find(|d| d.id == id) else { return };
        let found = papier::amounts::detect(doc.pages.iter().map(|p| p.ocr.as_str()), &hints);
        let text = doc.ocr_text();
        let (issuer, amount) = if doc.expense.is_empty() {
            (found.issuer.as_ref().map(|f| f.0.clone()).unwrap_or_default(), found.amount)
        } else {
            (doc.expense.issuer.clone(), doc.expense.amount)
        };
        self.amount_editor = Some(AmountDraft {
            document: id.to_string(),
            issuer,
            amount: amount.map(|cents| papier::amounts::plain_amount(cents, if papier::i18n::current() == papier::i18n::Lang::En { '.' } else { ',' })).unwrap_or_default(),
            proposed: found.issuer,
            read: papier::amounts::amounts_read(&text, 8),
        });
    }

    /// Enregistre l'émetteur et le montant d'un document. `proposed` :
    /// émetteur proposé par le texte ; s'il a été corrigé, la correction est retenue.
    pub fn set_expense(&mut self, id: &str, issuer: &str, amount: Option<i64>, proposed: Option<(String, String)>) {
        if self.refuse_in_read_only() {
            return;
        }
        let issuer = issuer.trim().to_string();
        if let Some((name, found)) = proposed {
            if !issuer.is_empty() && papier::query::tag_key(&name) != papier::query::tag_key(&issuer) {
                if let Err(e) = self.store.save_issuer_alias(&found, &issuer) {
                    self.notify(e.to_string(), true);
                }
                self.issuer_aliases = self.store.issuer_aliases().unwrap_or_default();
            }
        }
        let Some(doc) = self.documents.iter_mut().find(|d| d.id == id) else { return };
        // Tout effacé : la proposition du texte n'est plus faite.
        let dismissed = issuer.is_empty() && amount.is_none();
        doc.expense = papier::amounts::Expense { issuer, amount, proposal_dismissed: dismissed };
        doc.modified_at = chrono::Utc::now();
        let result = self.store.save_document(doc).map_err(|e| e.to_string());
        if let Err(e) = result {
            self.notify(e, true);
        }
    }

    /// « Ignorer » : la proposition trouvée dans le texte n'est plus faite.
    pub fn dismiss_expense_proposal(&mut self, id: &str) {
        self.set_expense(id, "", None, None);
    }

    /// « Relire les montants de toute la base… » : propositions pour les
    /// documents qui n'ont encore ni émetteur ni montant.
    pub fn open_amount_review(&mut self) {
        let hints = self.issuer_hints();
        let mut rows: Vec<(chrono::NaiveDate, AmountReviewRow)> = self
            .documents
            .iter()
            .filter_map(|doc| {
                let found = doc.expense_proposal(&hints)?;
                Some((
                    doc.reference_date(),
                    AmountReviewRow {
                        document: doc.id.clone(),
                        issuer: found.issuer.map(|f| f.0),
                        // Cochée d'office seulement si le montant a été trouvé.
                        checked: found.amount.is_some(),
                        amount: found.amount,
                    },
                ))
            })
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0));
        self.amount_review = Some(rows.into_iter().map(|(_, row)| row).collect());
    }

    /// Ajoute les propositions cochées ; les autres restent proposées.
    pub fn apply_amount_review(&mut self) {
        let Some(rows) = self.amount_review.take() else { return };
        let mut added = 0;
        for row in rows.iter().filter(|r| r.checked) {
            self.set_expense(&row.document, row.issuer.as_deref().unwrap_or(""), row.amount, None);
            added += 1;
        }
        self.notify(t!("{count} document(s) completed", count = added), false);
    }

    /// Enregistre un tableur (CSV) : une ligne par document qui a un montant.
    pub fn export_amounts_csv(&mut self) {
        let text = papier::amounts::csv(&self.documents, |d| d.reference_date(), [
            t!("Date"),
            t!("Title"),
            t!("Issuer"),
            t!("Amount"),
            t!("Tags"),
        ]);
        let name = format!("{}.csv", t!("Papier amounts"));
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(&name)
            .add_filter(t!("Spreadsheet (CSV)"), &["csv"])
            .save_file()
        else {
            return;
        };
        match std::fs::write(&path, text) {
            Ok(()) => self.notify(t!("Saved: {path}", path = path.display()), false),
            Err(e) => self.notify(e.to_string(), true),
        }
    }

    pub fn open_discard_review(&mut self) {
        self.discard = DiscardReview { modal: true, ..Default::default() };
    }

    /// Document suivant de la liste « Peut être jeté » après `id` (ou le précédent
    /// s'il était le dernier), pour garder la place après une décision.
    fn discard_neighbour(&mut self, id: &str) -> Option<String> {
        let list = self.discard_candidates();
        let index = list.iter().position(|c| c.id == id)?;
        list.get(index + 1).or_else(|| index.checked_sub(1).and_then(|i| list.get(i))).map(|c| c.id.clone())
    }

    /// Supprime un document dont la durée est dépassée, après confirmation.
    pub fn delete_expired(&mut self, id: &str) {
        if self.refuse_in_read_only() {
            return;
        }
        let next = self.discard_neighbour(id);
        if !self.trash_documents(&[id.to_string()]) {
            return;
        }
        self.discard.deleted += 1;
        self.discard.selected = next;
        self.discard.page = 0;
        self.discard.confirm = false;
    }

    /// « Le garder » : ce document ne sera plus proposé (`keep`), ou l'inverse.
    pub fn keep_expired(&mut self, id: &str, keep: bool) {
        if self.refuse_in_read_only() {
            return;
        }
        let next = if keep { self.discard_neighbour(id) } else { None };
        if let Err(error) = self.store.set_retention_keep(id, keep) {
            self.notify(error.to_string(), true);
            return;
        }
        if let Some(doc) = self.documents.iter_mut().find(|doc| doc.id == id) {
            doc.retention_keep = keep;
        }
        if keep {
            self.discard.kept += 1;
            self.discard.selected = next;
            self.discard.page = 0;
            self.discard.confirm = false;
        }
    }

    /// Documents gardés à la main : de nouveau proposés.
    pub fn forget_retention_keeps(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        match self.store.forget_retention_keeps() {
            Ok(count) => {
                for doc in &mut self.documents {
                    doc.retention_keep = false;
                }
                self.notify(t!("{count} document(s) will be proposed again.", count = count), false);
            }
            Err(error) => self.notify(error.to_string(), true),
        }
    }

    /// Durée de conservation d'une étiquette (et de ses documents affichés).
    pub fn set_tag_retention(&mut self, id: &str, retention: papier::retention::Retention) -> bool {
        if let Err(error) = self.store.set_tag_retention(id, &retention) {
            self.notify(t!("Could not change: {error}", error = error), true);
            return false;
        }
        for tag in self.tags.iter_mut().filter(|t| t.id == id) {
            tag.retention = retention;
        }
        for doc in &mut self.documents {
            for tag in doc.tags.iter_mut().filter(|t| t.id == id) {
                tag.retention = retention;
            }
        }
        true
    }

    pub fn cancel_orientation_check(&mut self) {
        if let Some(cancel) = &self.orientation_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Tourne les pages cochées dans la fenêtre « Pages à l'envers », puis relit
    /// leur texte dans le bon sens, en arrière-plan.
    pub fn apply_orientation(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        let chosen: Vec<orientation::Proposal> = self
            .orientation_found
            .iter()
            .filter(|(_, checked)| *checked)
            .map(|(proposal, _)| proposal.clone())
            .collect();
        if chosen.is_empty() {
            return;
        }
        let root = self.store.root.clone();
        let mut reread = Vec::new();
        let mut touched: Vec<String> = Vec::new();
        let mut stale = Vec::new();
        for proposal in &chosen {
            let Some(doc) = self.documents.iter_mut().find(|doc| doc.id == proposal.document) else { continue };
            let Some(page) = doc.pages.iter_mut().find(|page| page.id == proposal.page) else { continue };
            // Page tournée à la main entre-temps : on n'y touche pas.
            if page.rotation.rem_euclid(360) != 0 {
                continue;
            }
            page.rotation = proposal.rotation;
            page.crop = [0.0, 0.0, 1.0, 1.0];
            reread.push((doc.id.clone(), page.id.clone(), root.join("pages").join(&page.image), page.rotation, page.ocr.clone()));
            stale.push(page.clone());
            doc.modified_at = chrono::Utc::now();
            if !touched.contains(&doc.id) {
                touched.push(doc.id.clone());
            }
        }
        for id in &touched {
            if let Some(doc) = self.documents.iter().find(|doc| &doc.id == id) {
                if let Err(error) = self.store.save_document(doc) {
                    self.notify(error.to_string(), true);
                }
            }
        }
        for page in &stale {
            self.invalidate(&page.id);
            self.forget_words(page);
        }
        self.orientation_found.retain(|(_, checked)| !*checked);
        let count = reread.len();
        self.notify(t!("{count} page(s) straightened. Re-reading their text…", count = count), false);
        self.orientation_summary = Some(t!("{count} page(s) straightened. Re-reading their text…", count = count));
        self.orientation_rereading = Some((0, count));
        let (tx, language, context) = (self.events_tx.clone(), self.ocr_language, self.egui_context.clone());
        std::thread::spawn(move || {
            let (reread_tx, reread_rx) = std::sync::mpsc::channel::<orientation::Event>();
            let relay = std::thread::spawn(move || {
                while let Ok(event) = reread_rx.recv() {
                    if tx.send(Event::Orientation(event)).is_err() {
                        break;
                    }
                    context.request_repaint();
                }
            });
            orientation::reread(reread, language, reread_tx);
            let _ = relay.join();
        });
    }

    pub fn cancel_ocr_reread(&mut self) {
        if let Some(cancel) = &self.ocr_reread_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.notify(t!("Cancellation requested, finishing the current page…"), false);
        }
    }

    pub fn selected_doc(&self) -> Option<&Document> {
        self.selected
            .as_ref()
            .and_then(|id| self.documents.iter().find(|d| &d.id == id))
    }
    pub fn selected_doc_mut(&mut self) -> Option<&mut Document> {
        let id = self.selected.clone()?;
        self.documents.iter_mut().find(|d| d.id == id)
    }
    pub fn root(&self) -> &Path {
        &self.store.root
    }
    /// Positions des mots d'une page : lues dans `pages/…words.json`, sinon
    /// repérées en arrière-plan par l'OCR (elles apparaissent dès qu'elles sont prêtes).
    pub fn page_words(&mut self, page: &model::Page) -> Option<Arc<Vec<words::WordBox>>> {
        if let Some(found) = self.page_words.get(&page.id) {
            return Some(found.clone());
        }
        let root = self.store.root.clone();
        if let Some(saved) = words::load(&root, page) {
            let saved = Arc::new(saved);
            self.page_words.insert(page.id.clone(), saved.clone());
            return Some(saved);
        }
        if self.words_pending.insert(page.id.clone()) {
            let (tx, ctx, page, language) = (self.events_tx.clone(), self.egui_context.clone(), page.clone(), self.ocr_language);
            std::thread::spawn(move || {
                let image = root.join("pages").join(&page.image);
                let found = match platform::ocr_words_turned(&image, page.rotation, language) {
                    Ok(found) => {
                        let _ = words::save(&root, &page, &found);
                        found
                    }
                    Err(error) => {
                        report::background("word positions", &error);
                        Vec::new()
                    }
                };
                let _ = tx.send(Event::Words { page: page.id.clone(), words: found });
                ctx.request_repaint();
            });
        }
        None
    }

    /// Oublie les positions des mots d'une page (son texte vient d'être relu) :
    /// elles seront repérées à nouveau à partir de l'image au prochain affichage.
    pub fn forget_words(&mut self, page: &model::Page) {
        let _ = std::fs::remove_file(words::path(&self.store.root, page));
        self.page_words.remove(&page.id);
    }

    /// Le texte de la page contient un mot cherché que les positions ne contiennent
    /// pas (positions anciennes ou issues d'une autre lecture) : on refait le
    /// repérage, une seule fois par page et par session. Vrai si relancé.
    pub fn retry_words(&mut self, page: &model::Page) -> bool {
        if self.words_pending.contains(&page.id) || !self.words_retried.insert(page.id.clone()) {
            return false;
        }
        self.forget_words(page);
        self.page_words(page);
        true
    }

    /// Repérage en cours pour cette page ?
    pub fn words_pending(&self, page_id: &str) -> bool {
        self.words_pending.contains(page_id)
    }

    /// Fenêtre déplacée sur un autre écran : une fois le déplacement terminé
    /// (bouton de la souris relâché), elle s'agrandit sur ce nouvel écran.
    #[cfg(windows)]
    fn follow_monitor(&mut self, ctx: &egui::Context, frame: &eframe::Frame) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let Ok(handle) = frame.window_handle() else { return };
        let RawWindowHandle::Win32(win32) = handle.as_raw() else { return };
        platform::ensure_keyboard_focus(win32.hwnd.get());
        if self.window != win32.hwnd.get() && papier::instance::mark_running() {
            self.window = win32.hwnd.get();
            papier::instance::remember_window(self.window);
        }
        let (monitor, maximized, minimized) = platform::window_monitor_state(win32.hwnd.get());
        if minimized || self.fullscreen {
            return;
        }
        match self.last_monitor {
            Some(previous) if previous != monitor => {
                if platform::left_button_down() {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    return; // déplacement en cours : on attend qu'il se termine
                }
                if !maximized {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                }
                self.last_monitor = Some(monitor);
            }
            None => self.last_monitor = Some(monitor),
            _ => {}
        }
    }

    /// Après une modification des étiquettes : listes et documents relus.
    pub fn reload_tags(&mut self) {
        self.tags = self.store.all_tags().unwrap_or_default();
        self.issuer_aliases = self.store.issuer_aliases().unwrap_or_default();
        self.reload_tag_rules();
        if let Ok(documents) = self.store.documents() {
            self.documents = documents;
        }
        if let Some(filter) = &self.tag_filter {
            if !self.tags.iter().any(|t| &t.id == filter) {
                self.tag_filter = None;
            }
        }
    }

    /// Après une modification des collections : listes et documents relus.
    pub fn reload_collections(&mut self) {
        self.collections = self.store.all_collections().unwrap_or_default();
        if let Ok(documents) = self.store.documents() {
            self.documents = documents;
        }
        if let Some(filter) = &self.collection_filter {
            if !self.collections.iter().any(|c| &c.id == filter) {
                self.collection_filter = None;
            }
        }
    }

    /// Transforme une étiquette en collection. Si la liste était filtrée sur
    /// cette étiquette et qu'elle disparaît, elle est limitée à la collection.
    pub fn convert_tag(&mut self, tag_id: &str, keep: bool) {
        let name = self.tags.iter().find(|t| t.id == tag_id).map(|t| t.name.clone()).unwrap_or_default();
        match self.store.convert_tag_to_collection(tag_id, keep) {
            Ok((collection, added)) => {
                let filtered = self.tag_filter.as_deref() == Some(tag_id);
                self.reload_collections();
                self.reload_tags();
                if filtered && !keep {
                    self.collection_filter = Some(collection.id.clone());
                }
                self.notify(
                    t!("Tag “{name}” converted into the collection “{collection}” ({count} document(s) added).", name = name, collection = collection.name, count = added),
                    false,
                );
            }
            Err(error) => self.notify(t!("Could not convert: {error}", error = error), true),
        }
    }

    /// Transforme une collection en étiquette. Si la liste était limitée à
    /// cette collection et qu'elle disparaît, elle est filtrée sur l'étiquette.
    pub fn convert_collection(&mut self, collection_id: &str, keep: bool) {
        let name = self
            .collections
            .iter()
            .find(|c| c.id == collection_id)
            .map(|c| c.name.clone())
            .unwrap_or_default();
        match self.store.convert_collection_to_tag(collection_id, keep) {
            Ok((tag, added)) => {
                let filtered = self.collection_filter.as_deref() == Some(collection_id);
                self.reload_tags();
                self.reload_collections();
                if filtered && !keep {
                    self.tag_filter = Some(tag.id.clone());
                }
                self.notify(
                    t!("Collection “{name}” converted into the tag “{tag}” (put on {count} document(s)).", name = name, tag = tag.name, count = added),
                    false,
                );
            }
            Err(error) => self.notify(t!("Could not convert: {error}", error = error), true),
        }
    }

    /// Ajoute un document à une collection ou l'en retire.
    pub fn set_in_collection(&mut self, document_id: &str, collection: &Collection, inside: bool) {
        let result = if inside {
            self.store
                .add_to_collection(&collection.id, &[document_id.to_string()])
                .map(|_| ())
        } else {
            self.store.remove_from_collection(&collection.id, document_id)
        };
        match result {
            Ok(()) => {
                if let Some(doc) = self.documents.iter_mut().find(|d| d.id == document_id) {
                    doc.collections.retain(|c| c.id != collection.id);
                    if inside {
                        doc.collections.push(collection.clone());
                        let order: Vec<&str> = self.collections.iter().map(|c| c.id.as_str()).collect();
                        doc.collections
                            .sort_by_key(|c| order.iter().position(|id| *id == c.id).unwrap_or(usize::MAX));
                    }
                }
            }
            Err(error) => self.notify(t!("Collection not changed: {error}", error = error), true),
        }
    }

    /// Pose ou retire une étiquette sur plusieurs documents.
    /// Calcule les étiquettes à proposer pour ces documents (après un import,
    /// un scan ou une reconnaissance du texte). Les règles « sans demander »
    /// ajoutent leur étiquette tout de suite ; le reste attend un clic.
    /// `manual` : demandé par l'utilisateur (message même s'il n'y a rien).
    pub fn suggest_tags(&mut self, ids: &[String], manual: bool) {
        if ids.is_empty() || (self.tag_rules.is_empty() && !self.suggest_similar && !manual) {
            return;
        }
        // Comparer à toute la base prend du temps sur une grosse base : calcul
        // dans un fil à part, sur une copie des documents.
        let documents = self.documents.clone();
        let tags = self.tags.clone();
        let rules = self.tag_rules.clone();
        let learn = self.suggest_similar;
        let ids = ids.to_vec();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            let suggester = papier::suggest::Suggester::new(&documents, &tags, &rules, learn);
            let results = ids
                .into_iter()
                .filter_map(|id| documents.iter().find(|d| d.id == id).map(|doc| (id, suggester.suggest(doc))))
                .collect();
            let _ = tx.send(Event::TagSuggestions { results, manual });
            repaint.request_repaint();
        });
    }

    /// Résultat de `suggest_tags` : règles « sans demander » appliquées, le
    /// reste proposé au-dessus du document.
    fn tag_suggestions_ready(&mut self, results: Vec<(String, papier::suggest::Outcome)>, manual: bool) {
        let mut added: Vec<String> = Vec::new();
        let mut proposed = 0;
        for (id, outcome) in results {
            // Document supprimé pendant le calcul.
            let Some(doc) = self.documents.iter().find(|d| d.id == id) else { continue };
            let current: Vec<String> = doc.tags.iter().map(|t| t.id.clone()).collect();
            let fresh = |s: &papier::suggest::Suggestion| !current.contains(&s.tag.id);
            if self.read_only.is_none() {
                for suggestion in outcome.automatic.iter().filter(|s| fresh(s)) {
                    if self.tags.iter().any(|t| t.id == suggestion.tag.id) {
                        self.set_tag_on(std::slice::from_ref(&id), &suggestion.tag, true);
                        if !added.contains(&suggestion.tag.name) {
                            added.push(suggestion.tag.name.clone());
                        }
                    }
                }
            }
            let list: Vec<_> = outcome.proposed.into_iter().filter(|s| fresh(s)).collect();
            proposed += list.len();
            if list.is_empty() {
                self.tag_suggestions.remove(&id);
            } else {
                self.tag_suggestions.insert(id, list);
            }
        }
        if !added.is_empty() {
            self.notify(t!("Tag(s) added by your rules: {names}", names = added.join(", ")), false);
        } else if manual && proposed == 0 {
            self.notify(t!("No tag to suggest for this document."), false);
        }
    }

    /// Ajoute une étiquette proposée (ou toutes si `tag_id` est `None`).
    pub fn accept_suggestion(&mut self, document_id: &str, tag_id: Option<&str>) {
        if self.refuse_in_read_only() {
            return;
        }
        let Some(list) = self.tag_suggestions.get_mut(document_id) else { return };
        let chosen: Vec<Tag> = list
            .iter()
            .filter(|s| tag_id.is_none_or(|id| s.tag.id == id))
            .map(|s| s.tag.clone())
            .collect();
        list.retain(|s| !chosen.iter().any(|t| t.id == s.tag.id));
        if list.is_empty() {
            self.tag_suggestions.remove(document_id);
        }
        let ids = [document_id.to_string()];
        for tag in chosen {
            // L'étiquette a pu être supprimée entre-temps.
            if self.tags.iter().any(|t| t.id == tag.id) {
                self.set_tag_on(&ids, &tag, true);
            }
        }
    }

    pub fn save_suggestion_preference(&mut self) {
        // Les propositions déjà affichées restent ; seules les prochaines changent.
        self.persist_preferences();
    }

    pub fn reload_tag_rules(&mut self) {
        self.tag_rules = self.store.tag_rules().unwrap_or_default();
        self.saved_searches = self.store.saved_searches().unwrap_or_default();
    }

    // -----------------------------------------------------------------------
    // Recherches enregistrées
    // -----------------------------------------------------------------------

    /// Critères en cours (barre, dates, étiquette, collection, vue), sans nom.
    pub fn current_criteria(&self) -> model::SavedSearch {
        model::SavedSearch {
            id: String::new(),
            name: String::new(),
            search: self.search.trim().to_string(),
            date_from: self.date_from.trim().to_string(),
            date_to: self.date_to.trim().to_string(),
            tag_id: self.tag_filter.clone(),
            collection_id: self.collection_filter.clone(),
            view: match self.list_view {
                papier::query::ListView::All => String::new(),
                papier::query::ListView::Unfiled => "unfiled".into(),
                papier::query::ListView::Deadlines => "deadlines".into(),
            },
        }
    }

    /// Une recherche, une date, une étiquette, une collection ou une vue est active.
    pub fn has_criteria(&self) -> bool {
        self.current_criteria() != model::SavedSearch::default()
    }

    /// Mêmes critères (le nom et l'identifiant ne comptent pas).
    pub fn same_criteria(a: &model::SavedSearch, b: &model::SavedSearch) -> bool {
        a.search == b.search
            && a.date_from == b.date_from
            && a.date_to == b.date_to
            && a.tag_id == b.tag_id
            && a.collection_id == b.collection_id
            && a.view == b.view
    }

    /// Recherche enregistrée qui correspond aux critères en cours.
    pub fn active_saved_search(&self) -> Option<String> {
        let current = self.current_criteria();
        // Une étiquette ou une collection supprimée depuis est ignorée, comme
        // quand on applique la recherche (sinon elle ne serait jamais en évidence).
        let matching = |s: &&model::SavedSearch| {
            let mut effective = (*s).clone();
            effective.tag_id = effective.tag_id.filter(|id| self.tags.iter().any(|t| &t.id == id));
            effective.collection_id = effective.collection_id.filter(|id| self.collections.iter().any(|c| &c.id == id));
            Self::same_criteria(&effective, &current)
        };
        self.applied_search
            .as_ref()
            .and_then(|id| self.saved_searches.iter().filter(matching).find(|s| &s.id == id))
            .or_else(|| self.saved_searches.iter().find(matching))
            .map(|s| s.id.clone())
    }

    /// Applique une recherche enregistrée (une étiquette ou une collection
    /// supprimée depuis est ignorée).
    pub fn apply_saved_search(&mut self, saved: &model::SavedSearch) {
        self.search = saved.search.clone();
        self.date_from = saved.date_from.clone();
        self.date_to = saved.date_to.clone();
        self.tag_filter = saved.tag_id.clone().filter(|id| self.tags.iter().any(|t| &t.id == id));
        self.collection_filter = saved.collection_id.clone().filter(|id| self.collections.iter().any(|c| &c.id == id));
        self.list_view = match saved.view.as_str() {
            "unfiled" => papier::query::ListView::Unfiled,
            "deadlines" => papier::query::ListView::Deadlines,
            _ => papier::query::ListView::All,
        };
        self.side_tab = model::SideTab::Documents;
        self.page_index = 0;
        self.applied_search = Some(saved.id.clone());
    }

    /// Revient à tous les documents (aucun critère).
    pub fn clear_criteria(&mut self) {
        self.search.clear();
        self.date_from.clear();
        self.date_to.clear();
        self.tag_filter = None;
        self.collection_filter = None;
        self.list_view = papier::query::ListView::All;
        self.page_index = 0;
        self.applied_search = None;
    }

    /// Recherche enregistrée appliquée puis changée (critères différents) :
    /// on peut la mettre à jour.
    pub fn modified_saved_search(&self) -> Option<model::SavedSearch> {
        if !self.has_criteria() || self.active_saved_search().is_some() {
            return None;
        }
        let id = self.applied_search.as_ref()?;
        self.saved_searches.iter().find(|s| &s.id == id).cloned()
    }

    /// Ouvre une recherche enregistrée dans la recherche avancée pour la
    /// modifier. Une recherche écrite avec OU ou des parenthèses ne peut pas
    /// y être montrée : elle est seulement appliquée, à modifier dans la barre.
    pub fn edit_saved_search(&mut self, saved: &model::SavedSearch) {
        self.apply_saved_search(saved);
        match papier::query::decompose(&saved.search) {
            Some(form) => {
                let tags = form
                    .tags
                    .into_iter()
                    .map(|(name, ex)| {
                        let folded = papier::query::tag_key(&name);
                        let real = self.tags.iter().find(|t| papier::query::tag_key(&t.name) == folded).map(|t| t.name.clone());
                        (real.unwrap_or(name), ex)
                    })
                    .collect();
                // L'écriture de l'émetteur dans la base, s'il y est.
                let key = papier::query::tag_key(&form.issuer);
                let issuer = self
                    .known_issuers()
                    .into_iter()
                    .map(|(name, _)| name)
                    .find(|name| papier::query::tag_key(name) == key)
                    .unwrap_or(form.issuer);
                let decimal = if papier::i18n::current() == papier::i18n::Lang::En { '.' } else { ',' };
                let amount = |cents: Option<i64>| cents.map(|c| papier::amounts::plain_amount(c, decimal)).unwrap_or_default();
                self.advanced = AdvancedSearch {
                    open: true,
                    tags,
                    words: form.words,
                    issuer,
                    amount_from: amount(form.amount.0),
                    amount_to: amount(form.amount.1),
                    editing: Some(saved.id.clone()),
                    ..AdvancedSearch::default()
                };
            }
            None => self.notify(
                t!("This search uses OR or parentheses: change it in the search bar, then click Update above the list."),
                false,
            ),
        }
    }

    /// Critères en cours en une ligne : « facture · 2024 – 2025 · #Impôts · @Maison ».
    pub fn criteria_summary(&self) -> String {
        let criteria = self.current_criteria();
        let mut parts: Vec<String> = Vec::new();
        if !criteria.search.is_empty() {
            parts.push(criteria.search.clone());
        }
        if !criteria.date_from.is_empty() || !criteria.date_to.is_empty() {
            parts.push(format!("{} – {}", criteria.date_from, criteria.date_to).trim_matches([' ', '–']).to_string());
        }
        if let Some(tag) = criteria.tag_id.as_ref().and_then(|id| self.tags.iter().find(|t| &t.id == id)) {
            parts.push(format!("#{}", tag.name));
        }
        if let Some(c) = criteria.collection_id.as_ref().and_then(|id| self.collections.iter().find(|c| &c.id == id)) {
            parts.push(format!("@{}", c.name));
        }
        match self.list_view {
            papier::query::ListView::Unfiled => parts.push(t!("To file").to_string()),
            papier::query::ListView::Deadlines => parts.push(t!("Deadlines").to_string()),
            papier::query::ListView::All => {}
        }
        parts.join("  ·  ")
    }

    /// Nom proposé pour la recherche en cours : « #impôts 2024-2025 », « Santé »…
    pub fn suggested_search_name(&self) -> String {
        let mut parts: Vec<String> = Vec::new();
        if let Some(tag) = self.tag_filter.as_ref().and_then(|id| self.tags.iter().find(|t| &t.id == id)) {
            parts.push(tag.name.clone());
        }
        if let Some(c) = self.collection_filter.as_ref().and_then(|id| self.collections.iter().find(|c| &c.id == id)) {
            parts.push(c.name.clone());
        }
        let words = self.search.trim();
        if !words.is_empty() {
            parts.push(words.chars().take(40).collect());
        }
        match (self.date_from.trim(), self.date_to.trim()) {
            ("", "") => {}
            (from, "") => parts.push(from.to_string()),
            ("", to) => parts.push(to.to_string()),
            (from, to) if from == to => parts.push(from.to_string()),
            (from, to) => parts.push(format!("{from}-{to}")),
        }
        match self.list_view {
            papier::query::ListView::Unfiled => parts.push(t!("To file").to_string()),
            papier::query::ListView::Deadlines => parts.push(t!("Deadlines").to_string()),
            papier::query::ListView::All => {}
        }
        let name = parts.join(" ");
        let mut name = name.trim().to_string();
        if let Some(first) = name.chars().next() {
            if first.is_lowercase() {
                name = first.to_uppercase().chain(name.chars().skip(1)).collect();
            }
        }
        name
    }

    /// Enregistre la recherche en cours sous `name`.
    pub fn save_current_search(&mut self, name: &str) -> bool {
        if self.refuse_in_read_only() {
            return false;
        }
        let mut saved = self.current_criteria();
        saved.id = uuid::Uuid::new_v4().to_string();
        saved.name = name.trim().to_string();
        let done = self.store_saved_search(&saved, t!("Search saved: {name}", name = saved.name));
        if done {
            self.applied_search = Some(saved.id);
        }
        done
    }

    /// Renomme une recherche enregistrée.
    pub fn rename_saved_search(&mut self, id: &str, name: &str) -> bool {
        if self.refuse_in_read_only() {
            return false;
        }
        let Some(mut saved) = self.saved_searches.iter().find(|s| s.id == id).cloned() else {
            return false;
        };
        saved.name = name.trim().to_string();
        self.store_saved_search(&saved, t!("Search renamed: {name}", name = saved.name))
    }

    /// Remplace les critères d'une recherche enregistrée par ceux en cours.
    pub fn replace_saved_search(&mut self, id: &str) {
        if self.refuse_in_read_only() {
            return;
        }
        let Some(old) = self.saved_searches.iter().find(|s| s.id == id).cloned() else {
            return;
        };
        let mut saved = self.current_criteria();
        saved.id = old.id;
        saved.name = old.name;
        if self.store_saved_search(&saved, t!("Search updated: {name}", name = saved.name)) {
            self.applied_search = Some(saved.id);
        }
    }

    fn store_saved_search(&mut self, saved: &model::SavedSearch, message: String) -> bool {
        match self.store.save_search(saved) {
            Ok(()) => {
                self.saved_searches = self.store.saved_searches().unwrap_or_default();
                self.notify(message, false);
                true
            }
            Err(error) => {
                self.notify(t!("Search not saved: {error}", error = error), true);
                false
            }
        }
    }

    /// Supprime une recherche enregistrée (jamais les documents).
    pub fn delete_saved_search(&mut self, id: &str) {
        if self.refuse_in_read_only() {
            return;
        }
        let name = self.saved_searches.iter().find(|s| s.id == id).map(|s| s.name.clone()).unwrap_or_default();
        match self.store.delete_saved_search(id) {
            Ok(()) => self.notify(t!("Search deleted: {name}. No document was deleted.", name = name), false),
            Err(error) => self.notify(t!("Could not delete: {error}", error = error), true),
        }
        self.saved_searches = self.store.saved_searches().unwrap_or_default();
    }

    /// Documents trouvés par une recherche enregistrée, dans l'ordre de la liste.
    pub fn saved_search_documents(&mut self, saved: &model::SavedSearch) -> Vec<String> {
        let search = match papier::query::period_text(&saved.date_from, &saved.date_to) {
            Some(period) if saved.search.trim().is_empty() => period,
            Some(period) => format!("({}) {period}", saved.search),
            None => saved.search.clone(),
        };
        let view = match saved.view.as_str() {
            "unfiled" => papier::query::ListView::Unfiled,
            "deadlines" => papier::query::ListView::Deadlines,
            _ => papier::query::ListView::All,
        };
        let tag = saved.tag_id.clone().filter(|id| self.tags.iter().any(|t| &t.id == id));
        let collection = saved.collection_id.clone().filter(|id| self.collections.iter().any(|c| &c.id == id));
        // Le cache garde plusieurs résultats : la liste affichée n'est pas recalculée.
        self.filter_cache
            .filter(&self.documents, &search, tag.as_deref(), collection.as_deref(), view)
            .iter()
            .map(|&i| self.documents[i].id.clone())
            .collect()
    }

    /// Nombre de documents de chaque recherche enregistrée (onglet
    /// « Recherches »), recalculé seulement quand les documents, les
    /// étiquettes, les collections ou les recherches changent.
    pub fn saved_search_counts(&mut self) -> Vec<usize> {
        use std::hash::{Hash, Hasher};
        let mut h = std::collections::hash_map::DefaultHasher::new();
        self.documents.len().hash(&mut h);
        for doc in &self.documents {
            doc.id.hash(&mut h);
            doc.modified_at.hash(&mut h);
            doc.tags.len().hash(&mut h);
            doc.collections.len().hash(&mut h);
        }
        self.tags.len().hash(&mut h);
        self.collections.len().hash(&mut h);
        format!("{:?}", self.saved_searches).hash(&mut h);
        chrono::Local::now().date_naive().hash(&mut h);
        let key = h.finish();
        if let Some((cached, counts)) = &self.saved_counts {
            if *cached == key {
                return counts.clone();
            }
        }
        let searches = self.saved_searches.clone();
        let counts: Vec<usize> = searches.iter().map(|s| self.saved_search_documents(s).len()).collect();
        self.saved_counts = Some((key, counts.clone()));
        counts
    }

    // -----------------------------------------------------------------------
    // Export de plusieurs documents
    // -----------------------------------------------------------------------

    /// Ouvre la fenêtre « Exporter » pour ces documents.
    pub fn open_bundle_export(&mut self, name: impl Into<String>, ids: Vec<String>) {
        if ids.is_empty() {
            self.notify(t!("No document to export."), true);
            return;
        }
        let previous = self.bundle.take();
        self.bundle = Some(BundleExport {
            name: name.into(),
            ids,
            format: previous.as_ref().map(|b| b.format).unwrap_or_default(),
            order: previous.as_ref().map(|b| b.order).unwrap_or_default(),
            summary: previous.as_ref().map(|b| b.summary).unwrap_or(true),
            // Texte reconnu toujours ajouté (invisible) : on peut chercher dans le PDF.
            searchable: true,
            progress: None,
            result: None,
        });
    }

    /// Demande où écrire, puis exporte en arrière-plan.
    pub fn run_bundle_export(&mut self) {
        let Some(bundle) = self.bundle.clone() else {
            return;
        };
        let docs: Vec<Document> = bundle
            .ids
            .iter()
            .filter_map(|id| self.documents.iter().find(|d| &d.id == id).cloned())
            .collect();
        let docs = papier::bundle::ordered(docs, bundle.order);
        let file_name = papier::bundle::suggested_name(&bundle.name, bundle.format);
        let dialog = rfd::FileDialog::new().set_file_name(&file_name);
        let dialog = match bundle.format {
            papier::bundle::Format::SinglePdf => dialog.add_filter(t!("PDF document"), &["pdf"]),
            _ => dialog.add_filter(t!("Zip archive"), &["zip"]),
        };
        let Some(path) = dialog.save_file() else {
            return;
        };
        let options = papier::bundle::Options {
            format: bundle.format,
            order: bundle.order,
            summary: bundle.summary,
            searchable: bundle.searchable,
            name: bundle.name.clone(),
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.bundle_cancel = Some(cancel.clone());
        if let Some(b) = &mut self.bundle {
            b.progress = Some((0, docs.len()));
            b.result = None;
        }
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let ctx = self.egui_context.clone();
        std::thread::spawn(move || {
            let progress_tx = tx.clone();
            let progress_ctx = ctx.clone();
            let result = papier::bundle::export(
                &root,
                &docs,
                &options,
                &path,
                &move |done, total| {
                    let _ = progress_tx.send(Event::BundleProgress(done, total));
                    progress_ctx.request_repaint();
                },
                &cancel,
            );
            let _ = tx.send(Event::Bundled(result.map(|report| (report, path)).map_err(|e| e.to_string())));
            ctx.request_repaint();
        });
    }

    pub fn cancel_bundle_export(&mut self) {
        if let Some(cancel) = &self.bundle_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    /// Enregistre une règle (nouvelle ou modifiée).
    pub fn save_tag_rule(&mut self, rule: &papier::suggest::Rule) -> bool {
        if self.refuse_in_read_only() {
            return false;
        }
        match self.store.save_tag_rule(rule) {
            Ok(()) => {
                self.reload_tag_rules();
                true
            }
            Err(error) => {
                self.notify(t!("Rule not saved: {error}", error = error), true);
                false
            }
        }
    }

    pub fn delete_tag_rule(&mut self, id: &str) {
        if self.refuse_in_read_only() {
            return;
        }
        if let Err(error) = self.store.delete_tag_rule(id) {
            self.notify(t!("Rule not deleted: {error}", error = error), true);
        }
        self.reload_tag_rules();
    }

    pub fn set_tag_on(&mut self, document_ids: &[String], tag: &Tag, on: bool) {
        match self.store.set_tag_on_documents(tag, document_ids, on) {
            Ok(()) => {
                for doc in self.documents.iter_mut().filter(|d| document_ids.contains(&d.id)) {
                    doc.tags.retain(|t| t.id != tag.id);
                    if on {
                        doc.tags.push(tag.clone());
                        doc.tags.sort_by_key(|t| t.name.to_lowercase());
                    }
                }
            }
            Err(error) => self.notify(t!("Tag not changed: {error}", error = error), true),
        }
    }

    /// Fusionne les documents de `order` dans le premier : pages à la suite,
    /// dans cet ordre ; les autres documents disparaissent.
    pub fn merge_documents(&mut self, order: &[String]) {
        if self.refuse_in_read_only() {
            return;
        }
        if !matches!(self.work, Work::Idle) || self.ocr_reread_progress.is_some() || self.paperwork_progress.is_some() {
            self.notify(t!("A task is running: merge when it is finished."), true);
            return;
        }
        let Some(first) = order.first() else { return };
        match self.store.merge_documents(first, &order[1..]) {
            Ok(merged) => {
                if let Ok(documents) = self.store.documents() {
                    self.documents = documents;
                }
                self.multi.clear();
                self.selection_anchor = Some(merged.id.clone());
                self.selected = Some(merged.id.clone());
                self.page_index = 0;
                self.editor = false;
                self.ocr_view = false;
                self.scroll_to_selected_doc = true;
                self.notify(
                    t!("{count} documents merged into “{title}” ({pages} pages).", count = order.len(), title = merged.title, pages = merged.pages.len()),
                    false,
                );
            }
            Err(error) => self.notify(t!("Could not merge: {error}", error = format!("{error:#}")), true),
        }
    }

    /// Nouveaux documents (import, numérisation) : ajoutés à la collection
    /// active, pour qu'ils ne disparaissent pas de la liste affichée.
    fn add_new_to_active_collection(&mut self, ids: &[String]) {
        let Some(active) = self.collection_filter.clone() else { return };
        let Some(collection) = self.collections.iter().find(|c| c.id == active).cloned() else { return };
        for id in ids {
            self.set_in_collection(id, &collection, true);
        }
    }

    /// Contrôle en arrière-plan. Au démarrage (`manual` faux) il est discret :
    /// sans réseau, rien ne s'affiche. Demandé à la main, il dit toujours ce
    /// qu'il a trouvé : nouvelle version, « à jour » ou la raison de l'échec.
    pub fn start_update_check(&self, manual: bool) {
        let tx = self.events_tx.clone();
        let ctx = self.egui_context.clone();
        std::thread::spawn(move || {
            match update::check() {
                Ok(Some(found)) => {
                    let _ = tx.send(Event::UpdateAvailable(found));
                }
                Ok(None) if manual => {
                    let _ = tx.send(Event::UpdateChecked(Ok(())));
                }
                Ok(None) => {}
                Err(error) => {
                    report::background("update check", &error);
                    if manual {
                        let _ = tx.send(Event::UpdateChecked(Err(format!("{error:#}"))));
                    }
                }
            }
            ctx.request_repaint();
        });
    }

    /// Installe la version proposée, ou ouvre la page de téléchargement quand
    /// Papier ne peut pas se remplacer lui-même (.deb, compilation locale).
    pub fn install_update(&mut self) {
        let Some(found) = self.update_available.clone() else {
            return;
        };
        if !found.can_install() {
            let _ = open::that(update::RELEASES_PAGE);
            self.update_available = None;
            return;
        }
        if !matches!(self.work, Work::Idle)
            || self.paperwork_progress.is_some()
            || self.ocr_reread_progress.is_some()
            || self.storage_progress.is_some()
        {
            self.notify(t!("A task is running: install the update when it is finished."), true);
            return;
        }
        self.persist_preferences();
        self.update_installing = true;
        let tx = self.events_tx.clone();
        let ctx = self.egui_context.clone();
        std::thread::spawn(move || {
            // Sous Windows, l'installeur démarre et Papier se ferme ici.
            let result = found
                .install()
                .map(|()| t!("Papier {version} is installed: restart Papier to use it.", version = found.version))
                .map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::UpdateFinished(result));
            ctx.request_repaint();
        });
    }

    pub fn skip_update(&mut self) {
        if let Some(found) = self.update_available.take() {
            self.skipped_version = Some(found.version);
            self.persist_preferences();
        }
    }

    /// Change la langue de l'interface (`None` : langue du système) et la mémorise.
    pub fn set_ui_language(&mut self, choice: Option<i18n::Lang>) {
        self.ui_language = choice;
        i18n::set_language(choice);
        self.persist_preferences();
    }

    /// Change l'apparence (`None` : suivre le thème du bureau) et la mémorise.
    pub fn set_appearance(&mut self, choice: Option<egui::Theme>) {
        self.appearance = choice;
        ui::set_appearance(&self.egui_context, choice);
        self.persist_preferences();
    }

    pub fn toggle_check_updates(&mut self) {
        self.check_updates = !self.check_updates;
        self.persist_preferences();
    }

    pub fn notify(&mut self, message: impl Into<String>, error: bool) {
        let mut message = message.into();
        if error && self.read_only.is_some() && message.contains("readonly") {
            message = t!("Read-only: this change is not saved.").into();
        }
        self.toast_failure = error && {
            let private = self
                .documents
                .iter()
                .flat_map(|doc| [doc.title.as_str(), doc.expense.issuer.as_str()])
                .chain(self.tags.iter().map(|tag| tag.name.as_str()))
                .chain(self.collections.iter().map(|collection| collection.name.as_str()));
            report::displayed(&message, private)
        };
        self.toast = Some((message, error, std::time::Instant::now()));
    }

    /// Échec d'une numérisation : gardé dans le journal avec ses étapes.
    fn scan_error(&mut self, error: String) {
        report::scan_failed(&error);
        self.scanner_error = Some(error.clone());
        self.toast = Some((error, true, std::time::Instant::now()));
        self.toast_failure = true;
    }

    /// Ouvre « Signaler un problème » (les autres fenêtres se ferment).
    pub fn open_report(&mut self, after_crash: bool) {
        self.help_modal = false;
        self.scan_modal = false;
        self.settings_modal = false;
        self.toast = None;
        self.report = Some(report::Draft::new(after_crash));
    }

    /// Une fois le scanner ouvert, ses sources (vitre, chargeur) sont connues.
    fn refresh_scan_sources(&mut self) {
        for device in &mut self.scanners {
            if let Some((flatbed, feeder)) = scanner::known_sources(&device.id) {
                (device.flatbed, device.feeder) = (flatbed, feeder);
            }
        }
        self.match_scan_source();
    }

    /// Lecture seule : refuse une action qui ajouterait des pages ou du texte.
    fn refuse_in_read_only(&mut self) -> bool {
        let Some(other) = &self.read_only else { return false };
        let message = t!(
            "Read-only: Papier is open on {computer}. Close it there, then “Reopen normally”.",
            computer = other.poste
        );
        self.notify(message, true);
        true
    }
    /// Transforme en textures les vignettes terminées par les fils d'arrière-plan.
    fn thumb_results(&mut self, ctx: &egui::Context) {
        for thumb in self.thumbnailer.finished() {
            self.thumb_pending.remove(&thumb.key);
            match thumb.image {
                Some(image) => {
                    let size = [image.width() as usize, image.height() as usize];
                    let texture = ctx.load_texture(
                        thumb.key.clone(),
                        egui::ColorImage::from_rgba_unmultiplied(size, image.as_raw()),
                        egui::TextureOptions::LINEAR,
                    );
                    self.textures.insert(thumb.key, texture);
                }
                None => {
                    self.thumb_failed.insert(thumb.key);
                }
            }
        }
    }
    pub fn invalidate(&mut self, id: &str) {
        self.textures.retain(|key, _| !key.starts_with(id));
    }
    /// Renomme une étiquette (même nom qu'une autre : les deux sont fusionnées).
    pub fn rename_tag(&mut self, id: &str, name: &str) {
        let Some(tag) = self.tags.iter().find(|t| t.id == id).cloned() else { return };
        let name = name.trim();
        if name.is_empty() || name == tag.name {
            return;
        }
        let merging = self.tags.iter().any(|t| t.id != id && t.name.to_lowercase() == name.to_lowercase());
        match self.store.update_tag(id, name, &tag.color) {
            Ok(_) => {
                self.notify(
                    if merging {
                        t!("Tag merged with the existing “{name}”.", name = name)
                    } else {
                        t!("Tag “{name}” changed.", name = name)
                    },
                    false,
                );
                self.reload_tags();
            }
            Err(error) => self.notify(t!("Could not change: {error}", error = error), true),
        }
    }

    /// Supprime une étiquette ; ses documents sont conservés.
    pub fn delete_tag(&mut self, id: &str) {
        let Some(tag) = self.tags.iter().find(|t| t.id == id).cloned() else { return };
        match self.store.delete_tag(id) {
            Ok(()) => {
                self.notify(t!("Tag “{name}” deleted.", name = tag.name), false);
                self.reload_tags();
                // Les documents de la corbeille l'ont perdue aussi.
                self.trash = self.store.trashed().unwrap_or_default();
            }
            Err(error) => self.notify(t!("Could not delete: {error}", error = error), true),
        }
    }

    /// Renomme une collection (un nom déjà pris est refusé).
    pub fn rename_collection(&mut self, id: &str, name: &str) {
        let Some(collection) = self.collections.iter().find(|c| c.id == id).cloned() else { return };
        let name = name.trim();
        if name.is_empty() || name == collection.name {
            return;
        }
        match self.store.update_collection(id, name, &collection.color) {
            Ok(()) => {
                self.notify(t!("Collection “{name}” changed.", name = name), false);
                self.reload_collections();
            }
            Err(error) => self.notify(t!("Could not change: {error}", error = error), true),
        }
    }

    /// Supprime une collection ; ses documents et leurs étiquettes sont conservés.
    pub fn delete_collection(&mut self, id: &str) {
        let Some(collection) = self.collections.iter().find(|c| c.id == id).cloned() else { return };
        match self.store.delete_collection(id) {
            Ok(()) => {
                self.notify(t!("Collection “{name}” deleted.", name = collection.name), false);
                self.reload_collections();
                self.trash = self.store.trashed().unwrap_or_default();
            }
            Err(error) => self.notify(t!("Could not delete: {error}", error = error), true),
        }
    }

    /// Change l'échéance d'un document et l'enregistre.
    pub fn update_deadline(&mut self, id: &str, change: impl FnOnce(&mut model::Deadline)) {
        let Some(doc) = self.documents.iter_mut().find(|d| d.id == id) else {
            return;
        };
        change(&mut doc.deadline);
        doc.modified_at = chrono::Utc::now();
        let result = self.store.save_document(doc).map_err(|e| e.to_string());
        if let Err(e) = result {
            self.notify(e, true);
        }
    }

    /// Liste des documents qui ont une échéance, la plus proche en tête.
    pub fn show_deadlines(&mut self) {
        self.search.clear();
        self.date_from.clear();
        self.date_to.clear();
        self.tag_filter = None;
        self.collection_filter = None;
        self.side_tab = SideTab::Documents;
        self.list_view = papier::query::ListView::Deadlines;
    }

    pub fn set_startup_reminders(&mut self, enabled: bool) {
        match papier::reminders::set_enabled(enabled) {
            Ok(()) => self.startup_reminders = enabled,
            Err(error) => self.notify(
                t!("Could not change the reminders at startup: {error}", error = format!("{error:#}")),
                true,
            ),
        }
    }

    /// Ce qui a été choisi dans la fenêtre de rappels du démarrage (voir
    /// papier::reminders) : rappels repoussés, document à montrer.
    fn reminder_requests(&mut self, ctx: &egui::Context) {
        let recent = self.reminders_checked.is_some_and(|when| when.elapsed() < std::time::Duration::from_millis(900));
        if recent || self.screenshot.is_some() {
            return;
        }
        self.reminders_checked = Some(std::time::Instant::now());
        if !storage::forced_by_environment() {
            papier::instance::mark_running();
        }
        papier::instance::opened();
        // En lecture seule, ils attendent la prochaine ouverture normale.
        if self.read_only.is_none() && self.storage_error.is_none() {
            for snooze in papier::reminders::take_snoozes() {
                if self.documents.iter().any(|doc| snooze.concerns(&doc.id, &doc.deadline)) {
                    self.update_deadline(&snooze.document, |deadline| deadline.snoozed_until = Some(snooze.until));
                }
            }
        }
        let Some(request) = papier::reminders::take_request() else { return };
        match request {
            papier::reminders::Request::Document(id) if self.documents.iter().any(|doc| doc.id == id) => self.show_document(&id),
            papier::reminders::Request::Show => {}
            _ => self.show_deadlines(),
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    pub fn persist_selected(&mut self) {
        if let Some(doc) = self.selected_doc() {
            let result = self.store.save_document(doc).map_err(|e| e.to_string());
            if let Err(e) = result {
                self.notify(e, true);
            }
        }
    }

    /// Importe chaque fichier comme un nouveau document, après avoir vérifié
    /// qu'il n'est pas déjà dans la base (voir `check_duplicates`).
    pub fn spawn_import(&mut self, paths: Vec<PathBuf>) {
        self.check_duplicates(paths, false);
    }

    /// Avant un import : recherche, en arrière-plan, des fichiers dont le
    /// contenu est déjà dans la base. Sans doublon, l'import démarre aussitôt ;
    /// sinon une fenêtre demande quoi faire (`duplicate_choice`).
    fn check_duplicates(&mut self, paths: Vec<PathBuf>, append: bool) {
        if paths.is_empty() {
            return;
        }
        if self.refuse_in_read_only() {
            return;
        }
        self.work = Work::Importing;
        self.import_progress = None;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            // Vérification impossible : l'import se fait normalement.
            let (duplicates, changed) = papier::store::Store::open(root)
                .and_then(|store| {
                    let duplicates = store.find_duplicates(&paths)?;
                    let mut changed = store.changed_among(&paths)?;
                    // Nouvelle version déjà importée ailleurs : c'est un doublon.
                    changed.retain(|c| !duplicates.iter().any(|d| d.path == c.origin.path));
                    Ok((duplicates, changed))
                })
                .unwrap_or_else(|error| {
                    report::background("duplicates", &error);
                    (Vec::new(), Vec::new())
                });
            let _ = tx.send(Event::DuplicatesChecked { files: paths, append, duplicates, changed });
            repaint.request_repaint();
        });
    }

    /// Réponse à la fenêtre des doublons.
    pub fn resolve_duplicates(&mut self, action: DuplicateAction) {
        let Some(choice) = self.duplicate_choice.take() else { return };
        let files = match action {
            DuplicateAction::ImportAll => choice.files,
            DuplicateAction::SkipDuplicates => {
                let new: Vec<PathBuf> = choice
                    .files
                    .into_iter()
                    .filter(|file| !choice.duplicates.iter().any(|d| &d.path == file))
                    .collect();
                if new.is_empty() {
                    // Rien de nouveau : on montre le document existant.
                    if let Some(first) = choice.duplicates.first() {
                        self.show_document(&first.document_id);
                    }
                }
                new
            }
            DuplicateAction::Open(id) => {
                self.show_document(&id);
                Vec::new()
            }
            DuplicateAction::Cancel => Vec::new(),
        };
        self.start_import(files, choice.append);
    }

    fn start_import(&mut self, files: Vec<PathBuf>, append: bool) {
        if files.is_empty() {
            return;
        }
        if let Some((waiting, _)) = &mut self.originals.pending_import {
            // Mises à jour en cours : l'import suit.
            *waiting = files;
        } else if append {
            self.append_now(files);
        } else {
            self.import_now(files);
        }
    }

    /// Réponse pour les fichiers déjà importés mais modifiés depuis. Les autres
    /// fichiers suivent leur chemin : question des doublons, puis import.
    pub fn resolve_changed(&mut self, action: ChangedAction) {
        let Some(mut choice) = self.duplicate_choice.take() else { return };
        let changed = std::mem::take(&mut choice.changed);
        match action {
            ChangedAction::Cancel => return,
            ChangedAction::ImportSeparately => {
                self.originals
                    .versions
                    .extend(changed.iter().map(|c| (c.origin.path.clone(), c.origin.document_id.clone())));
            }
            ChangedAction::Update => {
                choice.files.retain(|file| !changed.iter().any(|c| same_file(&c.origin.path, file)));
                if self.update_originals(changed) {
                    self.originals.pending_import = Some((Vec::new(), choice.append));
                }
            }
        }
        if choice.duplicates.is_empty() {
            self.start_import(choice.files, choice.append);
        } else {
            self.duplicate_choice = Some(choice);
        }
    }

    /// Affiche un document dans la liste (filtres retirés s'il en est caché).
    pub fn show_document(&mut self, id: &str) {
        if !self.documents.iter().any(|doc| doc.id == id) {
            return;
        }
        let visible = self
            .filter_cache
            .filter(
                &self.documents,
                &self.full_search(),
                self.tag_filter.as_deref(),
                self.collection_filter.as_deref(),
                self.list_view,
            )
            .iter()
            .any(|&i| self.documents[i].id == id);
        if !visible {
            self.search.clear();
            self.date_from.clear();
            self.date_to.clear();
            self.tag_filter = None;
            self.collection_filter = None;
            self.list_view = papier::query::ListView::All;
        }
        self.side_tab = SideTab::Documents;
        self.selected = Some(id.to_string());
        self.multi.clear();
        self.page_index = 0;
        self.editor = false;
        self.ocr_view = false;
        self.scroll_to_selected_doc = true;
    }

    fn import_now(&mut self, paths: Vec<PathBuf>) {
        self.work = Work::Importing;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let language = self.ocr_language;
        let mut progress = self.import_tracking();
        std::thread::spawn(move || {
            let result = pages::import_files_with_progress(&paths, &root, None, language, &mut progress)
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Imported(result));
        });
    }

    /// Prépare le suivi d'un import : drapeau d'annulation et rappel de
    /// progression qui transmet l'avancement à l'interface.
    fn import_tracking(&mut self) -> impl FnMut(&pages::ImportProgress) -> bool + Send + 'static {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.import_cancel = Some(cancel.clone());
        self.import_progress = None;
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        move |state: &pages::ImportProgress| {
            let _ = tx.send(Event::ImportProgress(state.clone()));
            repaint.request_repaint();
            !cancel.load(std::sync::atomic::Ordering::Relaxed)
        }
    }

    pub fn import_cancel_available(&self) -> bool {
        self.import_cancel
            .as_ref()
            .is_some_and(|c| !c.load(std::sync::atomic::Ordering::Relaxed))
    }

    /// Bouton « Annuler » du bandeau d'import : s'arrête avant la page suivante.
    pub fn cancel_import(&mut self) {
        if let Some(cancel) = &self.import_cancel {
            cancel.store(true, std::sync::atomic::Ordering::Relaxed);
            self.notify(t!("Cancellation requested, finishing the current page…"), false);
        }
    }

    /// Ajoute les fichiers comme pages du document affiché, après la
    /// vérification des doublons.
    pub fn append_import(&mut self, paths: Vec<PathBuf>) {
        if self.selected_doc().is_none() {
            self.spawn_import(paths);
            return;
        }
        self.check_duplicates(paths, true);
    }

    fn append_now(&mut self, paths: Vec<PathBuf>) {
        let Some(mut document) = self.selected_doc().cloned() else {
            self.import_now(paths);
            return;
        };
        self.work = Work::Importing;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let language = self.ocr_language;
        let mut progress = self.import_tracking();
        std::thread::spawn(move || {
            let result = pages::append_files_with_progress(&paths, &root, &mut document, language, &mut progress)
                .map_err(|e| e.to_string());
            let _ = tx.send(Event::Appended {
                document: document.id,
                result,
            });
        });
    }

    /// Fichiers lâchés sur la fenêtre. Avec un document ouvert, on demande s'il
    /// faut créer de nouveaux documents ou ajouter des pages ; sinon chaque
    /// fichier devient un nouveau document. Dans les deux cas les fichiers sont
    /// copiés dans la base (pages, texte et fichier d'origine) ; les fichiers
    /// déposés ne sont ni déplacés ni modifiés.
    pub fn receive_dropped(&mut self, paths: Vec<PathBuf>) {
        if self.refuse_in_read_only() {
            return;
        }
        if self.storage_progress.is_some() {
            self.notify(t!("The database is being moved: try again once it is finished."), true);
            return;
        }
        let (files, ignored) = pages::importable_files(&paths);
        if files.is_empty() {
            self.notify(
                t!("No supported file (PDF, images, Word, OpenDocument, text)."),
                true,
            );
            return;
        }
        if ignored > 0 {
            self.notify(t!("{count} file(s) ignored: format not supported.", count = ignored), false);
        }
        if self.selected_doc().is_some() {
            self.more_menu = false;
            self.drop_choice = Some(files);
        } else {
            self.spawn_import(files);
        }
    }

    fn storage_busy(&self) -> Option<&'static str> {
        if storage::forced_by_environment() {
            Some(t!("The location is set by the PAPIER_DATA_DIR variable."))
        } else if !matches!(self.work, Work::Idle)
            || self.paperwork_progress.is_some()
            || self.ocr_reread_progress.is_some()
        {
            Some(t!("Wait for the current operation to finish (import, OCR…)."))
        } else {
            None
        }
    }

    /// « Déplacer vers… » : choix du dossier de destination (confirmé ensuite).
    pub fn choose_storage_move(&mut self) {
        self.storage_error = None;
        self.storage_switch_target = None;
        if let Some(reason) = self.storage_busy() {
            self.storage_error = Some(reason.to_string());
            return;
        }
        let Some(chosen) = rfd::FileDialog::new()
            .set_title(t!("New storage folder for Papier"))
            .pick_folder()
        else {
            return;
        };
        match storage::move_target(&self.store.root, &chosen) {
            Ok(target) => self.storage_move_target = Some(target),
            Err(error) => self.storage_error = Some(error.to_string()),
        }
    }

    /// Copie la base vers le dossier confirmé, la vérifie, bascule dessus puis
    /// redémarre Papier. L'ancien dossier n'est ni modifié ni supprimé.
    pub fn start_storage_move(&mut self) {
        let Some(target) = self.storage_move_target.take() else {
            return;
        };
        if let Some(reason) = self.storage_busy() {
            self.storage_error = Some(reason.to_string());
            return;
        }
        // Plus aucune écriture dans l'ancienne base pendant la copie.
        let _ = self.watch_commands.send(watch_import::WatchCommand::Stop);
        let watch_thread = self.watch_thread.take();
        self.settings_modal = false;
        self.storage_error = None;
        self.storage_progress = Some((0, 0));
        let from = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            if let Some(thread) = watch_thread {
                let _ = thread.join();
            }
            let progress_tx = tx.clone();
            let progress_repaint = repaint.clone();
            let result = storage::copy_library(&from, &target, |done, total| {
                let _ = progress_tx.send(Event::StorageProgress(done, total));
                progress_repaint.request_repaint();
            })
            .and_then(|()| storage::set_root(&target))
            .map(|()| target)
            .map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::StorageMoved { from, result });
            repaint.request_repaint();
        });
    }

    /// « Ouvrir une autre base… » : choisir un dossier contenant déjà une base Papier.
    pub fn choose_existing_library(&mut self) {
        self.storage_error = None;
        self.storage_move_target = None;
        if let Some(reason) = self.storage_busy() {
            self.storage_error = Some(reason.to_string());
            return;
        }
        let Some(chosen) = rfd::FileDialog::new()
            .set_title(t!("Folder of an existing Papier database"))
            .pick_folder()
        else {
            return;
        };
        let chosen = if storage::contains_database(&chosen) {
            chosen
        } else if storage::contains_database(&chosen.join("Papier")) {
            chosen.join("Papier")
        } else {
            self.storage_error = Some(t!(
                "No Papier database (papier.sqlite3) in {folder}. To put the database in a new folder, use “Move to…”.",
                folder = chosen.display()
            ));
            return;
        };
        if chosen == self.store.root {
            self.storage_error = Some(t!("This is already the database in use.").into());
            return;
        }
        self.storage_switch_target = Some(chosen);
    }

    pub fn switch_library(&mut self) {
        let Some(target) = self.storage_switch_target.take() else {
            return;
        };
        match storage::set_root(&target) {
            Ok(()) => self.restart(None),
            Err(error) => self.storage_error = Some(format!("{error:#}")),
        }
    }

    pub fn open_storage_folder(&mut self) {
        if let Err(error) = open::that_detached(&self.store.root) {
            self.notify(t!("Could not open the folder: {error}", error = error), true);
        }
    }

    /// Nouvel état du fil de synchronisation avec le lieu de référence.
    fn reference_events(&mut self) {
        let news = worker_news(&self.reference_worker);
        let nas_news = worker_news(&self.nas.worker);
        self.reference_finished |= news.finished || self.reference_worker.is_none();
        self.nas_finished |= nas_news.finished || self.nas.worker.is_none();
        let (latest, backups) = (news.latest, news.backups);
        for sends in [news.phone, nas_news.phone] {
            if !sends.is_empty() {
                self.phone.waiting = sends;
            }
        }
        let elsewhere = news.elsewhere.or(nas_news.elsewhere);
        if elsewhere.is_some() && self.reference_elsewhere.is_none() {
            if let Some(other) = &elsewhere {
                self.notify(t!("Papier is also open on {computer}.", computer = other.poste), true);
            }
        }
        self.reference_elsewhere = elsewhere;
        self.nas_events(nas_news.latest, nas_news.backups);
        for report in backups {
            // Un problème est signalé ; une sauvegarde normale reste discrète
            // (sauf si elle a été demandée à la main).
            if !report.healthy() {
                self.notify(report.text(), true);
            } else if self.reference_backup_asked {
                self.notify(report.text(), false);
            }
            self.reference_backup_asked = false;
            self.reference_backup = Some(report);
        }
        if self.reference_finished && self.nas_finished && matches!(self.closing, Closing::Finishing(_)) {
            self.close_now();
        }
        let Some(status) = latest else {
            return;
        };
        if status != self.reference_status {
            match &status {
                reference::Status::NewerOnReference => self.notify(
                    t!("The reference location holds a more recent version of the database: close and reopen Papier to retrieve it."),
                    false,
                ),
                reference::Status::NeedsConfirmation { .. }
                | reference::Status::Foreign
                | reference::Status::Unrecognized => self.notify(status.text(), true),
                _ => {}
            }
        }
        self.reference_status = status;
    }

    /// Nouvel état de la sauvegarde sur NAS.
    fn nas_events(&mut self, latest: Option<reference::Status>, backups: Vec<reference::BackupReport>) {
        for report in backups {
            if !report.healthy() || self.nas.backup_asked {
                self.notify(t!("NAS: {message}", message = report.text()), !report.healthy());
            }
            self.nas.backup_asked = false;
            self.nas.backup = Some(report);
        }
        let Some(status) = latest else { return };
        if status != self.nas.status {
            match &status {
                reference::Status::NewerOnReference => self.notify(
                    t!("The NAS holds a more recent version of the database: close and reopen Papier to retrieve it."),
                    false,
                ),
                reference::Status::Refused(reason) => self.notify(
                    t!("Backup on the NAS stopped: {reason}", reason = reason),
                    true,
                ),
                reference::Status::NeedsConfirmation { .. }
                | reference::Status::Foreign
                | reference::Status::Unrecognized => self.notify(status.nas_text(), true),
                _ => {}
            }
        }
        self.nas.status = status;
    }

    pub fn nas_command(&self, command: reference::Command) {
        if let Some(worker) = &self.nas.worker {
            let _ = worker.commands.send(command);
        }
    }

    /// Arrête les deux fils de synchronisation (redémarrage, fermeture sans attendre).
    fn stop_synchronization(&self) {
        self.reference_command(reference::Command::Stop);
        self.nas_command(reference::Command::Stop);
    }

    /// Ouvre le formulaire de connexion, prérempli avec la connexion actuelle.
    pub fn edit_nas(&mut self) {
        let mut draft = NasDraft::default();
        if let (Some(folder), Some(connection)) = (&self.nas.folder, &self.nas.connection) {
            (draft.address, draft.folder) = nas::split_location(folder);
            draft.user = connection.utilisateur.clone();
            draft.known = true;
        }
        self.nas.error = None;
        self.nas.draft = Some(draft);
    }

    /// « Se connecter » : essai en arrière-plan, puis mémorisation si tout va bien.
    pub fn connect_nas(&mut self) {
        let Some(draft) = self.nas.draft.as_mut().filter(|draft| !draft.connecting) else { return };
        draft.connecting = true;
        draft.error = None;
        let (address, folder) = (draft.address.clone(), draft.folder.clone());
        let (user, password) = (draft.user.clone(), draft.password.clone());
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let repaint = self.egui_context.clone();
        std::thread::spawn(move || {
            let result = reference::connect_nas(&root, &address, &folder, &user, &password)
                .map_err(|error| format!("{error:#}"));
            let _ = tx.send(Event::NasConnected(result));
            repaint.request_repaint();
        });
    }

    fn nas_connected(&mut self, result: Result<(PathBuf, nas::Connection), String>) {
        match result {
            Ok((folder, connection)) => {
                self.notify(t!("Connected to the NAS: {folder}", folder = nas::display(&folder)), false);
                let settings = reference::Settings::load(&reference::nas_settings_file());
                self.nas.backup = settings.sauvegarde.dernier;
                self.nas.folder = Some(folder);
                self.nas.connection = Some(connection);
                self.nas.draft = None;
                self.nas.error = None;
                self.nas.status = reference::Status::Checking;
                self.nas_command(reference::Command::Reload);
            }
            Err(error) => match self.nas.draft.as_mut() {
                Some(draft) => {
                    draft.connecting = false;
                    draft.error = Some(error);
                }
                None => self.nas.error = Some(error),
            },
        }
    }

    /// « Ne plus utiliser » : la copie reste sur le NAS, la connexion est oubliée.
    pub fn disable_nas(&mut self) {
        self.nas.error = None;
        self.nas.recover_confirm = false;
        self.nas.trash_confirm = None;
        match reference::configure(&reference::nas_settings_file(), None) {
            Ok(()) => {
                self.nas.folder = None;
                self.nas.connection = None;
                self.nas.backup = None;
                self.nas.status = reference::Status::Off;
                self.nas_command(reference::Command::Reload);
            }
            Err(error) => self.nas.error = Some(format!("{error:#}")),
        }
    }

    /// Corbeille du NAS : mesure, puis suppression confirmée.
    pub fn empty_nas_trash(&mut self, confirmed: bool) {
        self.nas.error = None;
        self.nas.trash_confirm = None;
        let Some(folder) = self.nas.folder.clone() else { return };
        if confirmed {
            match reference::empty_trash(&folder) {
                Ok((files, bytes)) => self.notify(
                    t!("Trash of the NAS emptied: {files} file(s), {size}.", files = files, size = reference::size_text(bytes)),
                    false,
                ),
                Err(error) => self.nas.error = Some(t!("Trash not emptied: {error}", error = format!("{error:#}"))),
            }
            return;
        }
        match reference::trash_contents(&folder) {
            Ok((0, _)) => self.notify(t!("The trash of the NAS is already empty."), false),
            Ok(contents) => self.nas.trash_confirm = Some(contents),
            Err(error) => self.nas.error = Some(format!("{error:#}")),
        }
    }

    pub fn reference_command(&self, command: reference::Command) {
        if let Some(worker) = &self.reference_worker {
            let _ = worker.commands.send(command);
        }
    }

    /// « Choisir un lieu de référence… » / « Changer… ».
    pub fn choose_reference(&mut self) {
        self.reference_error = None;
        self.reference_recover_confirm = None;
        let Some(chosen) = rfd::FileDialog::new()
            .set_title(t!("Papier reference location (NAS, external drive)"))
            .pick_folder()
        else {
            return;
        };
        let root = self.store.root.clone();
        let result = reference::local_identity(&root)
            .and_then(|identity| reference::reference_target(&root, &chosen, &identity))
            .and_then(|target| {
                reference::configure(&reference::settings_file(), Some(&target)).map(|()| target)
            });
        match result {
            Ok(target) => {
                self.notify(t!("Reference location: {folder}", folder = target.display()), false);
                self.reference_folder = Some(target);
                self.reference_status = reference::Status::Checking;
                self.reference_command(reference::Command::Reload);
            }
            Err(error) => self.reference_error = Some(format!("{error:#}")),
        }
    }

    /// « Vider la corbeille de la référence… » : mesure son contenu et demande confirmation.
    pub fn ask_empty_reference_trash(&mut self) {
        self.reference_error = None;
        self.reference_trash_confirm = None;
        let Some(folder) = self.reference_folder.clone() else { return };
        match reference::trash_contents(&folder) {
            Ok((0, _)) => self.notify(t!("The trash of the reference location is already empty."), false),
            Ok(contents) => self.reference_trash_confirm = Some(contents),
            Err(error) => self.reference_error = Some(format!("{error:#}")),
        }
    }

    /// Supprime définitivement la corbeille du lieu de référence.
    pub fn empty_reference_trash(&mut self) {
        self.reference_trash_confirm = None;
        let Some(folder) = self.reference_folder.clone() else { return };
        match reference::empty_trash(&folder) {
            Ok((files, bytes)) => self.notify(
                t!("Trash of the reference location emptied: {files} file(s), {size}.", files = files, size = reference::size_text(bytes)),
                false,
            ),
            Err(error) => self.reference_error = Some(t!("Trash not emptied: {error}", error = format!("{error:#}"))),
        }
    }

    /// « Ne plus utiliser » : le dossier de référence est laissé tel quel.
    pub fn disable_reference(&mut self) {
        self.reference_error = None;
        self.reference_recover_confirm = None;
        match reference::configure(&reference::settings_file(), None) {
            Ok(()) => {
                self.reference_folder = None;
                self.reference_status = reference::Status::Off;
                self.reference_command(reference::Command::Reload);
            }
            Err(error) => self.reference_error = Some(format!("{error:#}")),
        }
    }

    /// Remplace la base locale par celle du lieu de référence : Papier
    /// redémarre et fait la copie avant d'ouvrir la base.
    /// `from_nas` : depuis la copie du NAS au lieu du lieu de référence.
    pub fn recover_reference(&mut self, other_library: bool, from_nas: bool) {
        self.reference_recover_confirm = None;
        self.nas.recover_confirm = false;
        if let Some(reason) = self.storage_busy() {
            let error = if from_nas { &mut self.nas.error } else { &mut self.reference_error };
            *error = Some(reason.to_string());
            return;
        }
        let _ = self.watch_commands.send(watch_import::WatchCommand::Stop);
        self.stop_synchronization();
        let mut arguments = vec![std::ffi::OsString::from("--recuperer-reference")];
        if from_nas {
            arguments.push("--depuis-nas".into());
        }
        if other_library {
            arguments.push("--autre-base".into());
        }
        self.restart_with(arguments);
    }

    /// Demande de fermeture de la fenêtre. Avec un lieu de référence, Papier
    /// envoie d'abord les derniers changements : renvoie `true` si la fermeture
    /// doit attendre.
    fn begin_closing(&mut self) -> bool {
        match self.closing {
            Closing::Done => false,
            Closing::Finishing(_) => true,
            Closing::Open => {
                let reference = self.reference_worker.is_some() && self.reference_folder.is_some();
                let nas = self.nas.worker.is_some() && self.nas.folder.is_some();
                if !reference && !nas {
                    self.closing = Closing::Done;
                    return false;
                }
                // Plus d'import automatique pendant le dernier envoi.
                let _ = self.watch_commands.send(watch_import::WatchCommand::Stop);
                self.reference_command(reference::Command::Finish);
                self.nas_command(reference::Command::Finish);
                self.closing = Closing::Finishing(std::time::Instant::now());
                true
            }
        }
    }

    /// Ferme la fenêtre sans attendre (ou une fois l'envoi terminé).
    pub fn close_now(&mut self) {
        if matches!(self.closing, Closing::Finishing(_)) {
            self.stop_synchronization();
        }
        self.closing = Closing::Done;
        self.egui_context.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Lecture seule : relance Papier, qui vérifie à nouveau si l'autre PC l'a fermé.
    pub fn reopen(&mut self) {
        self.restart_with(Vec::new());
    }

    /// Relance Papier (nouvel emplacement de base) et ferme cette fenêtre.
    fn restart(&mut self, moved_from: Option<&Path>) {
        let mut arguments = Vec::new();
        if let Some(old) = moved_from {
            arguments.push(std::ffi::OsString::from("--moved-from"));
            arguments.push(old.as_os_str().to_os_string());
        }
        self.restart_with(arguments);
    }

    /// Relance Papier avec `arguments` et ferme cette fenêtre.
    fn restart_with(&mut self, arguments: Vec<std::ffi::OsString>) {
        let mut command = match std::env::current_exe() {
            Ok(exe) => std::process::Command::new(exe),
            Err(error) => {
                self.notify(t!("Could not restart ({error}): start Papier again.", error = error), true);
                return;
            }
        };
        command.args(arguments).arg(papier::instance::RELAUNCHED);
        if let Err(error) = command.spawn() {
            self.notify(t!("Could not restart ({error}): start Papier again.", error = error), true);
            return;
        }
        self.stop_synchronization();
        self.closing = Closing::Done;
        self.egui_context.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    pub fn spawn_ocr(&mut self, only_page: bool) {
        if self.refuse_in_read_only() {
            return;
        }
        let Some(doc) = self.selected_doc().cloned() else {
            return;
        };
        if doc.pages.is_empty() {
            self.notify(
                t!("Add an image or a page before running the recognition."),
                true,
            );
            return;
        }
        let pages = if only_page {
            doc.pages
                .get(self.page_index)
                .cloned()
                .into_iter()
                .collect()
        } else {
            doc.pages.clone()
        };
        self.work = Work::Ocr {
            document: doc.id.clone(),
            page: 0,
            total: pages.len(),
        };
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let lang = self.ocr_language;
        std::thread::spawn(move || {
            let mut engine = "Windows OCR".to_string();
            if only_page {
                let page = &pages[0];
                let result = platform::ocr_turned(&root.join("pages").join(&page.image), page.rotation, lang)
                    .map(|(text, name)| {
                        engine = name;
                        text
                    })
                    .map_err(|e| e.to_string());
                let _ = tx.send(Event::OcrOneDone {
                    document: doc.id,
                    page: page.id.clone(),
                    result,
                    engine,
                });
            } else {
                let results = pages
                    .iter()
                    .enumerate()
                    .map(|(index, page)| {
                        let _ = tx.send(Event::OcrProgress {
                            document: doc.id.clone(),
                            page: index,
                        });
                        let result = platform::ocr_turned(&root.join("pages").join(&page.image), page.rotation, lang)
                            .map(|(text, name)| {
                                engine = name.clone();
                                text
                            })
                            .map_err(|e| e.to_string());
                        (page.id.clone(), result)
                    })
                    .collect();
                let _ = tx.send(Event::OcrDone {
                    document: doc.id,
                    results,
                    engine,
                });
            }
        });
    }

    /// Ouvre la fenêtre de numérisation. Si un document est actif, la fenêtre propose
    /// « Nouveau document » ou « Ajouter au document actif » ; par défaut on ajoute
    /// quand le document actif vient lui-même d'être numérisé (scan suivant).
    pub fn open_scan_modal(&mut self) {
        self.scan_modal = true;
        self.scan_append = self.selected.is_some()
            && self.selected_doc().is_some()
            && self.selected == self.last_scanned_doc;
        self.discover_scanners();
    }

    /// Resélectionne le scanner choisi pendant la session, s'il est toujours présent.
    fn restore_preferred_scanner(&mut self) {
        let by_id = self
            .preferred_scanner
            .as_ref()
            .and_then(|id| self.scanners.iter().position(|d| &d.id == id));
        let by_name = || {
            self.preferred_scanner_name
                .as_ref()
                .and_then(|name| self.scanners.iter().position(|d| &d.name == name))
        };
        if let Some(index) = by_id.or_else(by_name) {
            self.selected_scanner = index;
        }
        if self.selected_scanner >= self.scanners.len() {
            self.selected_scanner = 0;
        }
        self.match_scan_source();
    }

    /// Une source que le scanner n'a pas est remplacée par l'autre.
    pub fn match_scan_source(&mut self) {
        if let Some(device) = self.scanners.get(self.selected_scanner) {
            if !device.feeder && self.scan_source == ScanSource::Feeder {
                self.scan_source = ScanSource::Flatbed;
            }
            if !device.flatbed && device.feeder && self.scan_source == ScanSource::Flatbed {
                self.scan_source = ScanSource::Feeder;
            }
        }
    }

    pub fn discover_scanners(&mut self) {
        if self.scanner_checking {
            return;
        }
        self.scanner_checking = true;
        self.scanners.clear();
        self.selected_scanner = 0;
        let tx = self.events_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::Scanners(
                scanner::discover().map_err(|e| format!("{e:#}")),
            ));
        });
    }

    pub fn start_scan(&mut self) {
        if self.refuse_in_read_only() {
            return;
        }
        let Some(device) = self.scanners.get(self.selected_scanner).cloned() else {
            return;
        };
        self.remember_scanner();
        report::scan_started();
        self.scanner_error = None;
        self.work = Work::Scanning(device.name.clone());
        let tx = self.events_tx.clone();
        let root = self.store.root.clone();
        let source = self.scan_source;
        let language = self.ocr_language;
        if self.scan_append {
            if let Some(document) = self.selected_doc().map(|d| d.id.clone()) {
                std::thread::spawn(move || {
                    let result = pages::scan_pages(&root, &document, &device, source, language)
                        .map_err(|e| format!("{e:#}"));
                    let _ = tx.send(Event::ScannedPages { document, result });
                });
                return;
            }
        }
        std::thread::spawn(move || {
            let _ = tx.send(Event::Scanned(
                pages::create_scanned(&root, &device, source, language).map_err(|e| format!("{e:#}")),
            ));
        });
    }

    pub fn open_source_pdf(&self) {
        if let Some(path) = self.selected_doc().and_then(|doc| doc.source_pdf.as_ref()) {
            let path = self.store.root.join("pages").join(path);
            if let Err(error) = open::that_detached(&path) {
                report::background("PDF opening", &error);
            }
        }
    }

    /// Le bouton « Exporter format natif » est-il utile pour le document affiché ?
    /// (Non pour un document importé en PDF.) Résultat gardé tant que le
    /// document ne change pas, pour ne pas relire le disque à chaque image.
    pub fn native_export_useful(&mut self) -> bool {
        let Some(doc) = self.selected_doc() else {
            return false;
        };
        if let Some((id, modified, useful)) = &self.native_export {
            if *id == doc.id && *modified == doc.modified_at {
                return *useful;
            }
        }
        let useful = pages::native_export_useful(&self.store.root, doc);
        self.native_export = Some((doc.id.clone(), doc.modified_at, useful));
        useful
    }

    /// « Exporter format natif » : copie à l'identique des fichiers importés
    /// (PDF, Word, ODT, images…), ou des images des pages pour un scan.
    pub fn export_native(&mut self) {
        let Some(doc) = self.selected_doc().cloned() else {
            return;
        };
        let files = pages::native_files(&self.store.root, &doc);
        let destination = match files.as_slice() {
            [] => {
                self.notify(t!("This document has no file to export."), true);
                return;
            }
            [(_, name)] => {
                let name = name.to_string_lossy().into_owned();
                let mut dialog = rfd::FileDialog::new().set_file_name(&name);
                if let Some(extension) = std::path::Path::new(&name).extension().and_then(|e| e.to_str()) {
                    dialog = dialog.add_filter(extension.to_uppercase(), &[extension]);
                }
                dialog.save_file()
            }
            _ => rfd::FileDialog::new()
                .set_title(t!("Folder where the {count} original files are copied", count = files.len()))
                .pick_folder(),
        };
        let Some(destination) = destination else {
            return;
        };
        self.work = Work::Saving;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(Event::ExportedNative(
                pages::export_native(&root, &doc, &destination)
                    .map(|count| (count, destination))
                    .map_err(|e| e.to_string()),
            ));
        });
    }

    /// « Imprimer » : fenêtre d'impression pour le document affiché.
    pub fn open_print(&mut self) {
        let Some(doc) = self.selected_doc().filter(|doc| !doc.pages.is_empty()).cloned() else {
            return;
        };
        if !matches!(self.work, Work::Idle) {
            self.notify(t!("A task is running: try again when it is finished."), true);
            return;
        }
        #[cfg(windows)]
        {
            use papier::print::gdi;
            let current = self.page_index.min(doc.pages.len() - 1);
            match gdi::choose(self.window, doc.pages.len(), current) {
                Ok(Some((printer, pages))) => {
                    self.work = Work::Printing;
                    let root = self.store.root.clone();
                    let tx = self.events_tx.clone();
                    std::thread::spawn(move || {
                        let result = gdi::print(printer, &root, &doc, &pages);
                        let _ = tx.send(Event::Printed(result.map_err(|e| format!("{e:#}"))));
                    });
                }
                Ok(None) => {}
                Err(error) => self.notify(t!("Could not print: {error}", error = format!("{error:#}")), true),
            }
        }
        #[cfg(not(windows))]
        {
            self.print_draft = Some(PrintDraft {
                document: doc.id,
                printers: None,
                options: papier::print::cups::Options { copies: 1, ..Default::default() },
                choice: PrintPages::All,
                range: String::new(),
            });
            // Une imprimante du réseau peut mettre du temps à répondre.
            let tx = self.events_tx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(Event::Printers(papier::print::cups::printers().map_err(|e| format!("{e:#}"))));
            });
        }
    }

    /// Imprime les pages choisies dans la fenêtre « Imprimer ».
    #[cfg(not(windows))]
    pub fn print_draft_pages(&mut self, pages: Vec<usize>) {
        let Some(draft) = self.print_draft.take() else { return };
        let Some(doc) = self.documents.iter().find(|doc| doc.id == draft.document).cloned() else { return };
        self.work = Work::Printing;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        std::thread::spawn(move || {
            let result = papier::print::cups::print(&root, &doc, &pages, &draft.options);
            let _ = tx.send(Event::Printed(result.map_err(|e| format!("{e:#}"))));
        });
    }

    pub fn export_pdf(&mut self) {
        let Some(doc) = self.selected_doc().cloned() else {
            return;
        };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(platform::export_filename(&doc.title))
            .add_filter(t!("PDF document"), &["pdf"])
            .save_file()
        else {
            return;
        };
        self.work = Work::Saving;
        let root = self.store.root.clone();
        let tx = self.events_tx.clone();
        let searchable = self.export_searchable;
        std::thread::spawn(move || {
            let _ = tx.send(Event::Exported(
                pages::export_document(&root, &doc, &path, searchable)
                    .map(|_| path)
                    .map_err(|e| e.to_string()),
            ));
        });
    }

    fn watch_events(&mut self) {
        while let Ok(event) = self.watch_events.try_recv() {
            match event {
                watch_import::WatchEvent::Imported(Ok(report)) => {
                    let names = report
                        .documents
                        .iter()
                        .map(|doc| doc.title.clone())
                        .collect::<Vec<_>>();
                    let ids: Vec<String> = report.documents.iter().map(|d| d.id.clone()).collect();
                    self.documents.splice(0..0, report.documents);
                    if let Some(name) = names.first() {
                        self.notify(t!("New scan imported: {name}", name = name), false);
                    }
                    self.suggest_tags(&ids, false);
                }
                watch_import::WatchEvent::Imported(Err(error)) => self.notify(error, true),
                watch_import::WatchEvent::Failed(path, error) => self.notify(
                    t!(
                        "Automatic import failed ({file}): {error}",
                        file = path.display(),
                        error = error
                    ),
                    true,
                ),
            }
        }
    }

    fn events(&mut self, ctx: &egui::Context) {
        self.watch_events();
        let mut received_event = false;
        // Pages dont le texte a été relu : leurs positions de mots sont à refaire.
        let mut stale_words: Vec<model::Page> = Vec::new();
        while let Ok(event) = self.events_rx.try_recv() {
            received_event = true;
            match event {
                Event::OcrEngines(engines) => self.ocr_engines_found(engines),
                Event::TesseractLatest(latest) => self.tesseract_latest_found(latest),
                Event::Duplicates(event) => self.duplicates_event(event),
                Event::Orientation(event) => match event {
                    orientation::Event::Started { total } => {
                        self.orientation_progress = Some((0, total));
                    }
                    orientation::Event::Progress { done, total, current } => {
                        self.orientation_progress = Some((done, total));
                        self.orientation_current = (!current.is_empty()).then_some(current);
                    }
                    orientation::Event::Found(proposal) => self.orientation_found.push((proposal, true)),
                    orientation::Event::Done(report) => {
                        self.orientation_progress = None;
                        self.orientation_current = None;
                        self.orientation_cancel = None;
                        let mut summary = t!(
                            "{checked} page(s) checked, {found} to straighten.",
                            checked = report.checked,
                            found = report.proposals.len()
                        );
                        if report.manual > 0 {
                            summary = format!("{summary} {}", t!("{count} page(s) already turned were left as they are.", count = report.manual));
                        }
                        if report.cancelled {
                            summary = format!("{summary} {}", t!("Check interrupted."));
                        }
                        self.orientation_summary = Some(summary);
                    }
                    orientation::Event::Reread { document, page, previous, text } => {
                        if let Some((done, total)) = self.orientation_rereading {
                            self.orientation_rereading = Some((done + 1, total));
                        }
                        if let Some(text) = text {
                            if let Some(doc) = self.documents.iter_mut().find(|doc| doc.id == document) {
                                if let Some(page) = doc.pages.iter_mut().find(|item| item.id == page) {
                                    // Un texte modifié pendant la relecture est laissé tel quel.
                                    if page.ocr == previous {
                                        page.ocr = text;
                                        doc.modified_at = chrono::Utc::now();
                                        stale_words.push(page.clone());
                                    }
                                }
                                let saved = self.store.save_document(doc).map_err(|e| e.to_string());
                                if let Err(error) = saved {
                                    self.notify(error, true);
                                }
                            }
                        }
                    }
                    orientation::Event::RereadDone { pages, improved } => {
                        self.orientation_rereading = None;
                        let summary = t!("{pages} page(s) straightened, {improved} text(s) re-read in the right direction.", pages = pages, improved = improved);
                        self.notify(summary.clone(), false);
                        self.orientation_summary = Some(summary);
                    }
                },
                Event::OcrReread(event) => match event {
                    ocr_reread::Event::Started { total } => {
                        self.ocr_reread_progress = Some((0, total));
                        self.ocr_reread_current = None;
                    }
                    ocr_reread::Event::Progress { done, total, current, document, page, previous, text } => {
                        if let Some(doc) = self.documents.iter_mut().find(|doc| doc.id == document) {
                            if let Some(page) = doc.pages.iter_mut().find(|item| item.id == page) {
                                if page.ocr == previous {
                                    if let Some(text) = text.clone() {
                                        page.ocr = text;
                                        doc.modified_at = chrono::Utc::now();
                                        stale_words.push(page.clone());
                                    }
                                }
                                // A text edited during OCR is intentionally left untouched.
                            }
                            if text.is_some() {
                                if let Ok(Some(title)) = self.store.regenerate_paperwork_title(doc) {
                                    doc.title = title;
                                    doc.modified_at = chrono::Utc::now();
                                }
                            }
                        }
                        self.ocr_reread_progress = Some((done, total));
                        self.ocr_reread_current = Some(current);
                    }
                    ocr_reread::Event::Done(report) => {
                        self.ocr_reread_progress = None;
                        self.ocr_reread_current = None;
                        self.ocr_reread_cancel = None;
                        let mut summary = t!(
                            "Re-reading finished: {processed} page(s) processed, {updated} text(s) improved, {kept} kept, {errors} error(s).",
                            processed = report.processed,
                            updated = report.updated,
                            kept = report.kept,
                            errors = report.errors.len()
                        );
                        if report.cancelled {
                            summary = format!("{summary} {}", t!("Cancelled: the saved pages are kept."));
                        }
                        self.ocr_reread_summary = Some(if let Some(error) = report.errors.first() {
                            format!("{summary} {error}")
                        } else {
                            summary.clone()
                        });
                        self.notify(summary, !report.errors.is_empty());
                    }
                },
                Event::Paperwork(event) => match event {
                    paperwork_import::Event::Started { total } => {
                        self.paperwork_progress = Some((0, total));
                        self.paperwork_current = None;
                    }
                    paperwork_import::Event::Progress { done, total, current, documents } => {
                        self.documents.splice(0..0, documents);
                        self.paperwork_progress = Some((done, total));
                        self.paperwork_current = Some(current);
                    }
                    paperwork_import::Event::Done(report) => {
                        self.paperwork_progress = None;
                        self.paperwork_current = None;
                        self.paperwork_cancel = None;
                        self.tags = self.store.all_tags().unwrap_or_default();
                        let mut summary = t!(
                            "Paperwork import finished: {imported} imported, {skipped} already imported, {empty} empty folder(s), {unrecognized} unrecognized name(s), {errors} error message(s) (details: import-paperwork.log).",
                            imported = report.imported,
                            skipped = report.skipped,
                            empty = report.empty.len(),
                            unrecognized = report.unrecognized.len(),
                            errors = report.errors.len()
                        );
                        if report.cancelled {
                            summary = format!("{summary} {}", t!("Cancelled."));
                        }
                        self.paperwork_summary = Some(summary.clone());
                        self.notify(summary, report.errors.len() > 0);
                        let mut details = Vec::new();
                        if !report.unrecognized.is_empty() {
                            details.push(t!("Unrecognized names: {names}.", names = report.unrecognized.join(", ")));
                        }
                        if let Some(error) = report.errors.first() {
                            details.push(t!("First error: {error}", error = error));
                        }
                        if !details.is_empty() {
                            self.paperwork_summary = Some(format!(
                                "{} {}",
                                self.paperwork_summary.as_deref().unwrap_or(""),
                                details.join(" ")
                            ));
                        }
                    }
                },
                Event::OcrProgress { document, page } => {
                    if let Work::Ocr {
                        document: current,
                        total,
                        ..
                    } = &self.work
                    {
                        if current == &document {
                            self.work = Work::Ocr {
                                document,
                                page: page + 1,
                                total: *total,
                            };
                        }
                    }
                }
                Event::StorageProgress(done, total) => {
                    self.storage_progress = Some((done, total));
                }
                Event::UpdateAvailable(found) => {
                    if self.skipped_version.as_deref() != Some(found.version.as_str()) {
                        self.update_available = Some(found);
                    }
                }
                Event::UpdateChecked(result) => match result {
                    Ok(()) => self.notify(
                        t!("Papier {version} is the latest version.", version = update::current_version()),
                        false,
                    ),
                    Err(error) => self.notify(t!("Could not check for updates: {error}", error = error), true),
                },
                Event::PdfTextsRepaired(result) => {
                    self.work = Work::Idle;
                    match result {
                        Ok((documents, pages, skipped)) => {
                            self.documents = self.store.documents().unwrap_or_default();
                            self.search_jump = None;
                            self.notify(
                                if skipped > 0 {
                                    t!(
                                        "{documents} PDF document(s) fixed, {pages} page(s) updated · {skipped} skipped (pages added or deleted since the import).",
                                        documents = documents,
                                        pages = pages,
                                        skipped = skipped
                                    )
                                } else {
                                    t!("{documents} PDF document(s) fixed, {pages} page(s) updated.", documents = documents, pages = pages)
                                },
                                false,
                            );
                        }
                        Err(error) => self.notify(t!("Could not repair: {error}", error = error), true),
                    }
                }
                Event::Words { page, words } => {
                    self.words_pending.remove(&page);
                    self.page_words.insert(page, Arc::new(words));
                }
                Event::TagSuggestions { results, manual } => self.tag_suggestions_ready(results, manual),
                Event::UpdateFinished(result) => {
                    self.update_installing = false;
                    match result {
                        Ok(message) => {
                            self.update_available = None;
                            self.notify(message, false);
                        }
                        Err(error) => self.notify(error, true),
                    }
                }
                Event::StorageMoved { from, result } => {
                    self.storage_progress = None;
                    match result {
                        Ok(_) => self.restart(Some(&from)),
                        Err(error) => {
                            // La base actuelle reste utilisée : on relance la surveillance.
                            let (commands, events, thread) = start_watch(
                                self.store.root.clone(),
                                self.scan_folder.clone(),
                                false,
                                self.ocr_language,
                            );
                            self.watch_commands = commands;
                            self.watch_events = events;
                            self.watch_thread = Some(thread);
                            let message = t!("Move cancelled, the current database is still used: {error}", error = error);
                            self.storage_error = Some(message.clone());
                            self.notify(message, true);
                        }
                    }
                }
                Event::ImportProgress(state) => {
                    if matches!(self.work, Work::Importing) {
                        self.import_progress = Some(state);
                    }
                }
                Event::DuplicatesChecked { files, append, duplicates, changed } => {
                    self.work = Work::Idle;
                    if duplicates.is_empty() && changed.is_empty() {
                        self.start_import(files, append);
                    } else {
                        self.duplicate_choice = Some(DuplicateChoice { files, append, duplicates, changed });
                    }
                }
                Event::SimilarFound { imported, pairs } => self.similar_found(imported, pairs),
                Event::OriginalsChecked(result) => self.originals_checked(result),
                Event::OriginalRead(changed, result) => self.original_read(&changed, result),
                Event::OriginalsUpdated => self.originals_updated(),
                Event::NasConnected(result) => self.nas_connected(result),
                Event::OriginalsLinked(result) => {
                    self.originals.linking = false;
                    match result {
                        Ok((linked, examined)) => self.notify(
                            t!("{examined} file(s) examined, {linked} original file(s) found.", examined = examined, linked = linked),
                            false,
                        ),
                        Err(error) => self.notify(error, true),
                    }
                }
                Event::FromPhone(result) => self.phone_imported(result),
                Event::Imported(result) => {
                    self.work = Work::Idle;
                    self.import_progress = None;
                    self.import_cancel = None;
                    match result {
                        Ok(report) => {
                            let cancelled = report.cancelled;
                            let done = report.ocr_done;
                            let failed = report.ocr_failed;
                            let docs = report.documents;
                            let count = docs.len();
                            if let Some(doc) = docs.first() {
                                self.selected = Some(doc.id.clone());
                                self.page_index = 0;
                            }
                            let ids: Vec<String> = docs.iter().map(|d| d.id.clone()).collect();
                            self.documents.splice(0..0, docs);
                            self.add_new_to_active_collection(&ids);
                            self.tags = self.store.all_tags().unwrap_or_default();
                            let suggest_ids = ids.clone();
                            self.notify(
                                {
                                    let mut message = if failed > 0 {
                                        t!(
                                            "{count} document(s) imported · {done} page(s) recognized, {failed} OCR to redo.",
                                            count = count,
                                            done = done,
                                            failed = failed
                                        )
                                    } else {
                                        t!("{count} document(s) imported · {done} page(s) recognized.", count = count, done = done)
                                    };
                                    if cancelled {
                                        message = format!("{} {message}", t!("Import cancelled:"));
                                    }
                                    message
                                },
                                false,
                            );
                            // Après le message d'import : celui des règles reste visible.
                            self.suggest_tags(&suggest_ids, false);
                            self.check_similar(&suggest_ids);
                        }
                        Err(e) => self.notify(e, true),
                    }
                }
                Event::Appended { document, result } => {
                    self.work = Work::Idle;
                    self.import_progress = None;
                    self.import_cancel = None;
                    match result {
                        Ok((done, failed, cancelled)) => {
                            if let Some(doc) = self.documents.iter_mut().find(|d| d.id == document)
                            {
                                if let Ok(updated) = self.store.documents() {
                                    if let Some(updated) =
                                        updated.into_iter().find(|d| d.id == document)
                                    {
                                        *doc = updated;
                                    }
                                }
                            }
                            self.notify(
                                format!(
                                    "{} · {}",
                                    if cancelled { t!("Adding cancelled, pages already done are kept") } else { t!("Pages added") },
                                    t!("{done} text(s) recognized, {failed} OCR to redo.", done = done, failed = failed)
                                ),
                                failed > 0,
                            );
                            self.suggest_tags(&[document], false);
                        }
                        Err(e) => self.notify(e, true),
                    }
                }
                Event::Scanned(result) => {
                    self.work = Work::Idle;
                    self.refresh_scan_sources();
                    match result {
                        Ok(doc) => {
                            println!("SCAN_RÉUSSI : {} page(s)", doc.pages.len());
                            self.selected = Some(doc.id.clone());
                            self.last_scanned_doc = Some(doc.id.clone());
                            let id = doc.id.clone();
                            self.documents.insert(0, doc);
                            self.add_new_to_active_collection(&[id.clone()]);
                            self.scan_modal = false;
                            self.notify(t!("Document scanned and added to your documents."), false);
                            self.suggest_tags(std::slice::from_ref(&id), false);
                            self.check_similar(&[id]);
                            if std::env::args().any(|arg| arg == "--scan-test") {
                                std::process::exit(0);
                            }
                        }
                        Err(e) => {
                            self.scan_error(e);
                            if std::env::args().any(|arg| arg == "--scan-test") {
                                std::process::exit(2);
                            }
                        }
                    }
                }
                Event::ScannedPages { document, result } => {
                    self.work = Work::Idle;
                    self.refresh_scan_sources();
                    match result {
                        Ok(pages) => {
                            let count = pages.len();
                            let saved = match self.documents.iter_mut().find(|d| d.id == document) {
                                Some(doc) => {
                                    doc.pages.extend(pages);
                                    doc.modified_at = chrono::Utc::now();
                                    self.store.save_document(doc).map_err(|e| e.to_string())
                                }
                                None => Err(t!("The active document no longer exists.").to_string()),
                            };
                            match saved {
                                Ok(()) => {
                                    println!("SCAN_RÉUSSI : {} page(s) ajoutée(s)", count);
                                    self.selected = Some(document.clone());
                                    self.last_scanned_doc = Some(document.clone());
                                    self.scan_modal = false;
                                    self.notify(
                                        t!("{count} scanned page(s) added to the document.", count = count),
                                        false,
                                    );
                                    self.suggest_tags(std::slice::from_ref(&document), false);
                                }
                                Err(e) => {
                                    self.scanner_error = Some(e.clone());
                                    self.notify(e, true);
                                }
                            }
                        }
                        Err(e) => {
                            self.scan_error(e);
                        }
                    }
                }
                Event::Scanners(result) => {
                    self.scanner_checking = false;
                    match result {
                        Ok(scanners) => {
                            self.scanners = scanners;
                            self.restore_preferred_scanner();
                            self.scanner_error = None;
                            if self.scan_ui_test && self.scanners.is_empty() {
                                eprintln!(
                                    "Fenêtre scanner validée ; aucun scanner actuellement détecté."
                                );
                            }
                        }
                        Err(e) => {
                            if self.scan_test || self.scan_ui_test {
                                eprintln!("ÉCHEC: {}", e);
                                std::process::exit(2);
                            }
                            report::scan_failed(&e);
                            self.scanner_error = Some(e)
                        }
                    }
                }
                Event::OcrDone {
                    document,
                    results,
                    engine,
                } => {
                    self.work = Work::Idle;
                    let mut success = 0;
                    let mut failure = None;
                    if let Some(doc) = self.documents.iter_mut().find(|d| d.id == document) {
                        for (id, result) in results {
                            if let Some(page) = doc.pages.iter_mut().find(|p| p.id == id) {
                                match result {
                                    Ok(text) => {
                                        page.ocr = text;
                                        stale_words.push(page.clone());
                                        success += 1
                                    }
                                    Err(e) => failure = Some(e),
                                }
                            }
                        }
                        doc.modified_at = chrono::Utc::now();
                        let _ = self.store.save_document(doc);
                    }
                    self.notify(
                        if let Some(ref e) = failure {
                            t!("OCR finished for {count} page(s). {error}", count = success, error = e)
                        } else {
                            t!("Text recognized on {count} page(s) with {engine}.", count = success, engine = engine)
                        },
                        failure.is_some(),
                    );
                    if success > 0 {
                        self.suggest_tags(&[document], false);
                    }
                }
                Event::OcrOneDone {
                    document,
                    page,
                    result,
                    engine,
                } => {
                    self.work = Work::Idle;
                    match result {
                        Ok(text) => {
                            if let Some(doc) = self.documents.iter_mut().find(|d| d.id == document)
                            {
                                if let Some(p) = doc.pages.iter_mut().find(|p| p.id == page) {
                                    p.ocr = text;
                                    stale_words.push(p.clone());
                                    let _ = self.store.save_document(doc);
                                }
                            }
                            self.notify(t!("Text of the page recognized with {engine}.", engine = engine), false)
                        }
                        Err(e) => self.notify(e, true),
                    }
                }
                Event::ExportedNative(result) => {
                    self.work = Work::Idle;
                    match result {
                        Ok((1, path)) => self.notify(t!("Original file saved: {file}", file = path.display()), false),
                        Ok((count, path)) => self.notify(t!("{count} original files copied to {folder}", count = count, folder = path.display()), false),
                        Err(e) => self.notify(e, true),
                    }
                }
                Event::BundleProgress(done, total) => {
                    if let Some(bundle) = &mut self.bundle {
                        bundle.progress = Some((done, total));
                    }
                }
                Event::Bundled(result) => {
                    self.bundle_cancel = None;
                    match &mut self.bundle {
                        Some(bundle) => {
                            bundle.progress = None;
                            bundle.result = Some(result);
                        }
                        None => match result {
                            Ok((_, path)) => self.notify(t!("Export finished: {file}", file = path.display()), false),
                            Err(error) => self.notify(error, true),
                        },
                    }
                }
                #[cfg(not(windows))]
                Event::Printers(result) => {
                    if let Some(draft) = &mut self.print_draft {
                        if let Ok(names) = &result {
                            draft.options.printer = names.first().cloned().unwrap_or_default();
                        }
                        draft.printers = Some(result);
                    }
                }
                Event::Printed(result) => {
                    self.work = Work::Idle;
                    match result {
                        Ok(pages) => self.notify(t!("{pages} page(s) sent to the printer.", pages = pages), false),
                        Err(e) => self.notify(t!("Could not print: {error}", error = e), true),
                    }
                }
                Event::Exported(result) => {
                    self.work = Work::Idle;
                    match result {
                        Ok(path) => {
                            self.notify(t!("PDF saved: {file}", file = path.display()), false)
                        }
                        Err(e) => self.notify(e, true),
                    }
                }
            }
        }
        for page in stale_words {
            self.forget_words(&page);
        }
        if received_event {
            ctx.request_repaint();
        }
    }
}

impl eframe::App for Papier {
    /// Après un glisser vers une autre application (voir drag_out).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        let pointer = ctx.input(|i| i.pointer.latest_pos());
        papier::drag_out::after_drag(raw_input, pointer);
        // Tab : bascule le clavier entre la liste des documents et les pages
        // (hors saisie de texte, et seulement si la liste est affichée).
        let list_shown = self.sidebar_open
            && self.side_tab == SideTab::Documents
            && !(self.fullscreen && !self.editor && !self.ocr_view);
        if list_shown && !ctx.wants_keyboard_input() {
            let before = raw_input.events.len();
            raw_input.events.retain(|event| !matches!(
                event,
                egui::Event::Key { key: egui::Key::Tab, pressed: true, modifiers, .. }
                    if !modifiers.ctrl && !modifiers.alt && !modifiers.command
            ));
            // Vers les pages seulement si le document en a plusieurs.
            let several_pages = self
                .selected
                .as_ref()
                .and_then(|id| self.documents.iter().find(|doc| &doc.id == id))
                .is_some_and(|doc| doc.pages.len() > 1);
            if raw_input.events.len() != before && (!self.arrows_on_documents || several_pages) {
                self.arrows_on_documents = !self.arrows_on_documents;
                self.scroll_to_selected_doc = self.arrows_on_documents;
            }
        }
    }

    /// Fond de la fenêtre entre les panneaux : celui du thème (au lieu du gris
    /// presque noir d'eframe, visible en bande sous la barre du haut).
    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Couleurs du thème affiché (clair ou sombre, selon le bureau ou les Préférences).
        ui::colors::set_dark(ctx.style().visuals.dark_mode);
        fit_window_to_monitor(ctx);
        #[cfg(windows)]
        self.follow_monitor(ctx, _frame);
        self.events(ctx);
        self.watch_events();
        self.reference_events();
        if ctx.input(|input| input.viewport().close_requested()) && self.begin_closing() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }
        if matches!(self.closing, Closing::Finishing(_)) {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        self.thumb_results(ctx);
        self.watch_originals_tick(ctx);
        self.reminder_requests(ctx);
        self.purge_trash_once();
        self.import_from_phone();
        ctx.request_repaint_after(std::time::Duration::from_secs(1));
        // Installation de Tesseract pendant que Papier tourne : nouvelle vérification
        // toutes les 5 s tant que les Préférences sont ouvertes ou après le lien de téléchargement.
        if (self.settings_modal || self.tesseract_watch)
            && !self.tesseract_usable()
            && self.ocr_engines_checked_at.map_or(true, |when| when.elapsed() > std::time::Duration::from_secs(5))
        {
            self.check_ocr_engines();
        }
        if self.paperwork_progress.is_some() || self.ocr_reread_progress.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Escape) && self.fullscreen) {
            self.fullscreen = false;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::F11)) {
            self.fullscreen = !self.fullscreen;
        }
        if ctx.input(|input| input.modifiers.ctrl && input.key_pressed(egui::Key::F)) {
            self.search_focus = true;
        }
        // Ctrl+P (Cmd+P sous macOS).
        if ctx.input(|input| input.modifiers.command && input.key_pressed(egui::Key::P)) {
            self.open_print();
        }
        if let Some((_, _, when)) = &self.toast {
            if when.elapsed().as_secs() > if self.toast_failure { 15 } else { 6 } {
                self.toast = None;
            }
        }
        if !matches!(self.work, Work::Idle) {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        let (hovered, dropped) = ctx.input(|input| {
            (
                input.raw.hovered_files.len(),
                input
                    .raw
                    .dropped_files
                    .iter()
                    .filter_map(|file| file.path.clone())
                    .collect::<Vec<_>>(),
            )
        });
        self.drop_hover = hovered;
        if !dropped.is_empty() {
            self.receive_dropped(dropped);
        }
        if self.storage_progress.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
        ui::draw(self, ctx);
        if self.screenshot.is_some()
            && !self.screenshot_saved
            && self.started.elapsed() > std::time::Duration::from_millis(3500)
        {
            self.screenshot_saved = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
        }
        if self.screenshot.is_some() && !self.screenshot_saved && !self.scanner_checking {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
        if self.scan_test
            && !self.scanner_checking
            && !self.scanners.is_empty()
            && matches!(self.work, Work::Idle)
        {
            self.scan_source = ScanSource::Flatbed;
            self.scan_test = false;
            self.start_scan();
        }
        if self.screenshot.is_some() && self.started.elapsed() > std::time::Duration::from_secs(20)
        {
            eprintln!("Délai dépassé pour la capture de test");
            std::process::exit(3);
        }
        if self.scan_ui_test
            && self.scanner_checking
            && self.started.elapsed() > std::time::Duration::from_secs(15)
        {
            eprintln!("Délai dépassé pour la détection du scanner");
            std::process::exit(3);
        }
        if self.screenshot_saved {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|event| {
                    if let egui::Event::Screenshot { image, .. } = event {
                        Some(image.clone())
                    } else {
                        None
                    }
                })
            });
            if let Some(image) = shot {
                if let Some(path) = self.screenshot.clone() {
                    let path = if path.is_relative() {
                        dirs::data_local_dir()
                            .unwrap_or_else(|| PathBuf::from("."))
                            .join("Papier")
                            .join(path)
                    } else {
                        path
                    };
                    if let Some(parent) = path.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let data = image.as_raw();
                    let size = [image.width() as u32, image.height() as u32];
                    if let Err(error) =
                        image::save_buffer(&path, data, size[0], size[1], image::ColorType::Rgba8)
                    {
                        eprintln!("Capture impossible ({}): {}", path.display(), error);
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
}

/// Deux écritures du même emplacement (casse, chemin relatif).
fn same_file(a: &std::path::Path, b: &std::path::Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn real_scan_test() -> eframe::Result {
    let result = (|| -> anyhow::Result<()> {
        let root = std::env::var_os("PAPIER_DATA_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                dirs::data_local_dir()
                    .unwrap_or_else(|| PathBuf::from("."))
                    .join("Papier")
            });
        let store = Store::open(root.clone())?;
        let devices = scanner::discover()?;
        let device = devices
            .iter()
            .next()
            .context("Aucun scanner détecté")?;
        eprintln!("TEST RÉEL: acquisition depuis {}", device.name);
        let document = pages::create_scanned(
            &root,
            device,
            ScanSource::Flatbed,
            OcrLanguage::FrenchAndEnglish,
        )?;
        let page = document
            .pages
            .first()
            .context("Aucune page dans le document numérisé")?;
        let image = store.page_path(page);
        anyhow::ensure!(
            image.is_file() && std::fs::metadata(&image)?.len() > 0,
            "Image numérisée absente ou vide : {}",
            image.display()
        );
        let (title, count): (String, i64) = store.conn.query_row(
            "SELECT title, COUNT(pages.id) FROM documents LEFT JOIN pages ON pages.document_id=documents.id WHERE documents.id=? GROUP BY documents.id",
            [&document.id], |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        anyhow::ensure!(count > 0, "Aucune page enregistrée en base");
        println!("SCAN_RÉUSSI: {title} ({}), {count} page(s)", document.id);
        println!(
            "IMAGE_ENREGISTRÉE: {} ({} octets)",
            image.display(),
            std::fs::metadata(&image)?.len()
        );
        println!("OCR: {} caractère(s)", page.ocr.len());
        Ok(())
    })();
    match result {
        Ok(()) => Ok(()),
        Err(error) => {
            eprintln!("ÉCHEC NUMÉRISATION : {error:#}");
            std::process::exit(2);
        }
    }
}

fn run_self_test() -> eframe::Result {
    let folder = std::env::temp_dir().join(format!("papier-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(&folder).expect("Création du dossier de test");
    let sample = folder.join("exemple.png");
    pdf::sample_page(1).save(&sample).expect("Image de test");
    let text = platform::ocr(&sample, OcrLanguage::FrenchAndEnglish).expect("OCR Windows");
    assert!(
        text.0.contains("PAPIER") && text.0.contains("CLASSEMENT"),
        "Le texte essentiel de l'image doit être reconnu"
    );
    println!("OCR: {} caractères reconnus avec {}", text.0.len(), text.1);
    // Aucune détection de matériel au lancement ni dans le test local : l'appareil
    // est recherché seulement à l'ouverture de la fenêtre Numériser.
    let source = folder.join("test.pdf");
    let image = image::DynamicImage::ImageRgb8(pdf::sample_page(1));
    let spec = pdf::page_spec(&image).expect("Page PDF");
    pdf::write_pdf(&source, &[spec.clone(), spec], "Test Papier", None).expect("Création du PDF");
    let report = pages::import_files(
        &[source],
        &folder.join("store"),
        None,
        OcrLanguage::FrenchAndEnglish,
    )
    .expect("Import du PDF");
    println!(
        "PDF_IMPORT: {} document(s), {} page(s)",
        report.documents.len(),
        report.documents.first().map(|d| d.pages.len()).unwrap_or(0)
    );
    let output = folder.join("export.pdf");
    pages::export_document(&folder.join("store"), &report.documents[0], &output, true)
        .expect("Export du PDF");
    let reopened = pages::render_pdf_pages(&output).expect("Réouverture du PDF exporté");
    println!(
        "PDF_ROUNDTRIP: {} page(s), {} octets",
        reopened.len(),
        std::fs::metadata(&output).map(|m| m.len()).unwrap_or(0)
    );
    println!("SELF_TEST_DATA: {}", folder.display());
    Ok(())
}

fn panic_log_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Papier")
        .join("crash.log")
}

/// « src/main.rs:12 » ou « egui-0.32.3/src/ui.rs:8 » : sans le dossier du PC
/// qui a compilé Papier.
fn place_in_source(file: &str, line: u32) -> String {
    let parts: Vec<&str> = file.split(['/', '\\']).collect();
    let from = parts.iter().rposition(|part| *part == "src").unwrap_or(parts.len().saturating_sub(1));
    let from = if from > 0 && parts.iter().any(|part| *part == "registry") { from - 1 } else { from };
    format!("{}:{line}", parts[from..].join("/"))
}

fn install_panic_hook() {
    std::panic::set_hook(Box::new(|info| {
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| text.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let place = info.location().map(|at| place_in_source(at.file(), at.line())).unwrap_or_default();
        report::crashed(&message, &place);
        let path = panic_log_path();
        let Some(folder) = path.parent() else { return };
        if std::fs::create_dir_all(folder).is_err() {
            return;
        }
        let log = format!(
            "\n--- {} ---\n{}\n{:?}\n",
            chrono::Local::now().to_rfc3339(),
            info,
            std::backtrace::Backtrace::force_capture()
        );
        use std::io::Write;
        if let Ok(mut file) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            let _ = file.write_all(log.as_bytes());
        }
        eprintln!("{}", log);
    }));
}

impl Drop for Papier {
    fn drop(&mut self) {
        let _ = self.watch_commands.send(watch_import::WatchCommand::Stop);
        if let Some(thread) = self.watch_thread.take() {
            let _ = thread.join();
        }
    }
}

/// Icône de la fenêtre et de la barre des tâches (la même que celle de l'exe).
fn window_icon() -> egui::IconData {
    let decoded = image::load_from_memory(include_bytes!("../assets/papier.png"))
        .map(|image| image.to_rgba8());
    match decoded {
        Ok(image) => egui::IconData {
            width: image.width(),
            height: image.height(),
            rgba: image.into_raw(),
        },
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    let loading = papier::platform::process_age();
    let started = std::time::Instant::now();
    install_panic_hook();
    // Langue de l'interface : choix des Préférences, sinon celle du système.
    i18n::set_language(
        model::AppSettings::load(&storage::resolve_root())
            .language
            .as_deref()
            .and_then(i18n::Lang::from_tag),
    );
    let arguments = std::env::args().skip(1).collect::<Vec<_>>();
    if arguments.iter().any(|arg| arg == "--sans-tesseract") {
        // Transmis aussi aux processus d'OCR lancés par Papier.
        std::env::set_var("PAPIER_SANS_TESSERACT", "1");
    }
    if matches!(arguments.first().map(String::as_str), Some("--render-pdf") | Some("--ocr-page")) {
        let error_output = arguments.get(2).map(PathBuf::from);
        let result = (|| -> anyhow::Result<()> {
            let source = PathBuf::from(arguments.get(1).context("Fichier source manquant")?);
            let output = PathBuf::from(arguments.get(2).context("Dossier temporaire manquant")?);
            let language = OcrLanguage::from_windows(arguments.get(3).map(String::as_str).unwrap_or("fr-FR"));
            if arguments[0] == "--render-pdf" {
                paperwork_worker::run_pdf(&source, &output, language)
            } else {
                paperwork_worker::run_ocr_page(&source, &output, language)
            }
        })();
        return match result {
            Ok(()) => Ok(()),
            Err(error) => {
                eprintln!("{error:#}");
                if let Some(folder) = error_output {
                    let _ = std::fs::write(folder.join("error.txt"), format!("{error:#}"));
                }
                std::process::exit(2);
            }
        };
    }
    if arguments.iter().any(|arg| arg == papier::autostart::ARGUMENT) {
        return reminder_window::run();
    }
    let mut args = arguments.into_iter();
    let mut screenshot = None;
    let mut self_test = false;
    let mut scan_test = false;
    let mut scan_ui_test = false;
    let mut moved_from: Option<PathBuf> = None;
    let mut recover = false;
    let mut other_library = false;
    let mut from_nas = false;
    let mut relaunched = false;
    while let Some(arg) = args.next() {
        if arg == "--moved-from" {
            moved_from = args.next().map(PathBuf::from);
            continue;
        }
        if arg == "--recuperer-reference" {
            recover = true;
        } else if arg == "--autre-base" {
            other_library = true;
        } else if arg == "--depuis-nas" {
            from_nas = true;
        } else if arg == papier::instance::RELAUNCHED {
            relaunched = true;
        }
        if arg == "--screenshot" {
            screenshot = args.next().map(PathBuf::from);
        } else if arg == "--self-test" {
            self_test = true;
        } else if arg == "--scan-ui-test" {
            scan_ui_test = true;
        } else if arg == "--scan-test" {
            scan_test = true;
        }
    }
    if self_test {
        return run_self_test();
    }
    if scan_test {
        return real_scan_test();
    }
    let automatic = screenshot.is_some() || scan_ui_test;
    if !automatic {
        if let Some(loading) = loading {
            papier::instance::step("loading", loading);
        }
        if !relaunched && !storage::forced_by_environment() && !only_instance() {
            return Ok(());
        }
        papier::reminders::refresh_registration();
    }
    // Lieu de référence : avant toute ouverture de la base, récupération
    // (demandée, ou automatique si la référence est plus récente) et
    // vérification qu'aucun autre PC n'utilise Papier.
    let mut read_only = None;
    let recovery = if recover {
        let settings_path = if from_nas { reference::nas_settings_file() } else { reference::settings_file() };
        Some(recover_from_reference(settings_path, other_library, None))
    } else if !automatic && !storage::forced_by_environment() {
        match startup_with_reference() {
            Some(Startup { recovery, read_only: presence }) => {
                read_only = presence;
                recovery
            }
            None => return Ok(()),
        }
    } else {
        None
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title(t!("Papier — My documents"))
        // Taille « restaurée » modeste : avec la mise à l'échelle Windows (125–175 %),
        // 1440×960 dépassait un écran 1920×1080 et cachait la barre de titre.
        .with_inner_size([1200.0, 760.0])
        .with_min_inner_size([760.0, 480.0])
        // Ouverture maximisée sur l'écran où Windows place la fenêtre.
        .with_maximized(!automatic)
        .with_active(!automatic)
        .with_icon(window_icon());
    // Ouverture sur l'écran où se trouve la souris.
    let viewport = match platform::cursor_monitor_origin() {
        Some((x, y)) if !automatic => viewport.with_position([x, y]),
        _ => viewport,
    };
    #[cfg(target_os = "windows")]
    let viewport = if automatic {
        viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom)
    } else {
        viewport
    };
    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Glow,
        run_and_return: true,
        ..Default::default()
    };
    let crashed = !automatic && report::opened();
    let outcome = eframe::run_native(
        "Papier",
        options,
        Box::new(move |cc| {
            papier::instance::step("before window", started.elapsed());
            let opening = std::time::Instant::now();
            let mut app = Papier::new(cc, screenshot.clone(), read_only.clone());
            papier::instance::step("database", opening.elapsed());
            if crashed {
                app.open_report(true);
            }
            match &recovery {
                Some(Ok(message)) => app.notify(message.clone(), false),
                Some(Err(error)) => {
                    app.reference_error = Some(error.clone());
                    app.notify(error.clone(), true);
                }
                None => {}
            }
            if let Some(old) = &moved_from {
                if app.storage_error.is_none() {
                    app.notify(
                        t!(
                            "Database moved to {folder}. The old folder {old} is kept: delete it once you have checked your documents.",
                            folder = app.root().display(),
                            old = old.display()
                        ),
                        false,
                    );
                }
            }
            if scan_ui_test {
                app.scan_modal = true;
                app.discover_scanners();
                app.scan_ui_test = true;
                app.screenshot = Some(PathBuf::from("shots/scan-test.png"));
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(error) = &outcome {
        // Sans fenêtre (carte graphique, pilote…), Papier se fermait sans rien dire.
        report::background("window", error);
        if !automatic {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Error)
                .set_title("Papier")
                .set_description(t!(
                    "Papier could not open its window: {error}\n\nThe details are in {file}. You can report the problem on {page}",
                    error = error,
                    file = report::log_path().display(),
                    page = report::ISSUES_PAGE
                ))
                .show();
        }
    }
    if !automatic {
        report::closed();
    }
    outcome
}


/// Ce qui précède l'ouverture de Papier quand un lieu de référence est configuré.
struct Startup {
    recovery: Option<Result<String, String>>,
    read_only: Option<reference::Presence>,
}

/// Faux quand Papier est déjà ouvert sur ce PC : sa fenêtre vient d'être
/// ramenée au premier plan, et ce lancement s'arrête.
fn only_instance() -> bool {
    match papier::instance::launch() {
        papier::instance::Launch::First => true,
        papier::instance::Launch::Shown => false,
        papier::instance::Launch::NoAnswer => {
            rfd::MessageDialog::new()
                .set_level(rfd::MessageLevel::Warning)
                .set_title("Papier")
                .set_description(t!("Papier is already open on this computer but does not answer: one of its windows may be waiting for you. Open it a second time anyway?"))
                .set_buttons(rfd::MessageButtons::YesNo)
                .show()
                == rfd::MessageDialogResult::Yes
        }
    }
}

/// Résultat de la vérification faite avant l'ouverture.
enum Checked {
    /// Un lieu qui n'a pas répondu à temps compte comme injoignable (`None`) : la
    /// synchronisation le vérifie de nouveau une fois Papier ouvert.
    Done { checks: Vec<Option<reference::StartupCheck>>, late: bool },
    Quit,
}

/// Attente maximale des lieux de référence avant d'ouvrir sur la base locale :
/// avec un réseau en panne, Windows peut mettre plus d'une minute à renoncer.
const OPENING_PATIENCE: std::time::Duration = std::time::Duration::from_secs(10);

/// Interroge les lieux `paths` en même temps : un disque en veille ou un NAS
/// lent peut prendre de longues secondes. Au-delà d'un instant, une petite
/// fenêtre montre que Papier s'ouvre.
fn check_locations(root: &Path, paths: &[PathBuf]) -> Checked {
    let workers: Vec<_> = paths
        .iter()
        .map(|path| {
            let (root, path) = (root.to_path_buf(), path.clone());
            std::thread::spawn(move || {
                let start = std::time::Instant::now();
                let check = reference::startup_check(&root, &path);
                let name = if path == reference::nas_settings_file() { "NAS" } else { "reference" };
                papier::instance::step(name, start.elapsed());
                check
            })
        })
        .collect();
    let start = std::time::Instant::now();
    let finished = |workers: &[std::thread::JoinHandle<_>]| workers.iter().all(|worker| worker.is_finished());
    while !finished(&workers) && start.elapsed() < std::time::Duration::from_millis(300) {
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let shared = Arc::new(Mutex::new((workers, None)));
    if !shared.lock().is_ok_and(|state| finished(&state.0)) {
        let window = shared.clone();
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Papier")
                .with_inner_size([460.0, 150.0])
                .with_resizable(false)
                .with_icon(window_icon()),
            renderer: eframe::Renderer::Glow,
            run_and_return: true,
            centered: true,
            ..Default::default()
        };
        let _ = eframe::run_native(
            "Papier — ouverture",
            options,
            Box::new(move |cc| {
                ui::setup(&cc.egui_ctx);
                Ok(Box::new(OpeningWindow { shared: window, start }))
            }),
        );
    }
    let Ok(mut state) = shared.lock() else { return Checked::Quit };
    let skipped = state.1.take();
    if skipped.is_none() && !finished(&state.0) {
        return Checked::Quit;
    }
    let late = skipped == Some(Skip::TooLong);
    let checks = state
        .0
        .drain(..)
        .map(|worker| if worker.is_finished() { worker.join().ok().flatten() } else { None })
        .collect();
    Checked::Done { checks, late }
}

/// Pourquoi Papier s'ouvre sans attendre la fin des vérifications.
#[derive(Clone, Copy, PartialEq)]
enum Skip {
    Asked,
    TooLong,
}

/// Vérifications en cours, et l'abandon éventuel de l'attente.
type Opening = Arc<Mutex<(Vec<std::thread::JoinHandle<Option<reference::StartupCheck>>>, Option<Skip>)>>;

/// Petite fenêtre « Papier s'ouvre » (voir `check_locations`).
struct OpeningWindow {
    shared: Opening,
    start: std::time::Instant,
}

impl eframe::App for OpeningWindow {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        show_if_asked(ctx);
        let mut skip = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading(t!("Papier is opening…"));
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(t!("Checking the reference location and the NAS"));
            });
            ui.add_space(12.0);
            skip = ui
                .button(t!("Open without waiting"))
                .on_hover_text(t!("Papier opens on the local database, and checks again once open."))
                .clicked();
        });
        if let Ok(mut state) = self.shared.lock() {
            if skip {
                state.1 = Some(Skip::Asked);
            } else if self.start.elapsed() > OPENING_PATIENCE {
                state.1 = Some(Skip::TooLong);
            }
            if state.1.is_some() || state.0.iter().all(|worker| worker.is_finished()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
}

/// Second clic pendant l'ouverture : cette petite fenêtre passe devant.
fn show_if_asked(ctx: &egui::Context) {
    if papier::instance::asked_to_show() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
}

/// Vérifie le lieu de référence avant d'ouvrir la base locale. `None` :
/// l'utilisateur a choisi de quitter.
fn startup_with_reference() -> Option<Startup> {
    let nothing = Startup { recovery: None, read_only: None };
    let root = storage::resolve_root();
    if !storage::contains_database(&root) {
        return Some(nothing);
    }
    let mut startup = nothing;
    let mut asked = false;
    // Le lieu de référence d'abord, puis la copie du NAS (si elle est encore plus récente).
    let paths = [reference::settings_file(), reference::nas_settings_file()];
    let (mut checks, mut late) = match check_locations(&root, &paths) {
        Checked::Done { checks, late } => (checks, late),
        Checked::Quit => return None,
    };
    for (index, settings_path) in paths.iter().cloned().enumerate() {
        // La base vient d'être mise à jour depuis la référence : comparer de nouveau.
        if index > 0 && startup.recovery.is_some() && checks[index].is_some() {
            match check_locations(&root, &paths[index..=index]) {
                Checked::Done { checks: mut again, late: again_late } => {
                    checks[index] = again.pop().flatten();
                    late |= again_late;
                }
                Checked::Quit => return None,
            }
        }
        let Some(check) = checks[index].take() else {
            continue;
        };
        if let Some(other) = &check.elsewhere {
            let choice = match (&startup.read_only, asked) {
                (Some(_), _) => ElsewhereChoice::ReadOnly,
                (None, true) => ElsewhereChoice::OpenAnyway,
                (None, false) => ask_open_elsewhere(other),
            };
            asked = true;
            match choice {
                ElsewhereChoice::Quit => return None,
                ElsewhereChoice::ReadOnly => startup.read_only = Some(other.clone()),
                ElsewhereChoice::OpenAnyway => {
                    let _ = reference::claim_presence(&check.reference);
                }
            }
        }
        if let Some(conflict) = check.pull {
            startup.recovery = Some(recover_from_reference(settings_path, false, Some(conflict)));
        }
    }
    if late && startup.recovery.is_none() {
        startup.recovery = Some(Ok(t!("The reference location or the NAS is slow to answer: Papier opened on the local database and keeps trying in the background.").into()));
    }
    Some(startup)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum ElsewhereChoice {
    ReadOnly,
    OpenAnyway,
    Quit,
}

/// Petite fenêtre « Papier est ouvert sur un autre PC ».
struct ElsewhereWindow {
    presence: reference::Presence,
    choice: Arc<Mutex<Option<ElsewhereChoice>>>,
}

impl eframe::App for ElsewhereWindow {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let mut chosen = None;
        show_if_asked(ctx);
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading(t!("Papier is open on {computer}", computer = self.presence.poste));
            ui.add_space(10.0);
            ui.label(t!(
                "Papier is open on {computer} since {since}. Only one PC should use the database at a time: otherwise the changes made on one will replace those made on the other.",
                computer = self.presence.poste,
                since = self.presence.since_text()
            ));
            ui.add_space(6.0);
            ui.label(t!("In read-only mode, you view your documents without changing anything. “Open anyway” is for when Papier was not closed properly on the other PC (crash, power cut)."));
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                if ui.button(t!("Open read-only")).clicked() {
                    chosen = Some(ElsewhereChoice::ReadOnly);
                }
                if ui.button(t!("Open anyway")).clicked() {
                    chosen = Some(ElsewhereChoice::OpenAnyway);
                }
                if ui.button(t!("Quit")).clicked() {
                    chosen = Some(ElsewhereChoice::Quit);
                }
            });
        });
        if let Some(choice) = chosen {
            if let Ok(mut shared) = self.choice.lock() {
                *shared = Some(choice);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

/// Demande quoi faire quand Papier est ouvert sur un autre PC (fenêtre
/// fermée sans choisir : on quitte).
fn ask_open_elsewhere(presence: &reference::Presence) -> ElsewhereChoice {
    let choice = Arc::new(Mutex::new(None));
    let shared = choice.clone();
    let presence = presence.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(t!("Papier — Database in use"))
            .with_inner_size([560.0, 230.0])
            .with_resizable(false)
            .with_icon(window_icon()),
        renderer: eframe::Renderer::Glow,
        run_and_return: true,
        ..Default::default()
    };
    let _ = eframe::run_native(
        "Papier — base en cours d'utilisation",
        options,
        Box::new(move |cc| {
            ui::setup(&cc.egui_ctx);
            Ok(Box::new(ElsewhereWindow { presence, choice: shared }))
        }),
    );
    let result = choice.lock().ok().and_then(|c| *c);
    result.unwrap_or(ElsewhereChoice::Quit)
}

/// Progression partagée de la récupération : fait, total, résultat final.
type RecoveryProgress = Arc<Mutex<(reference::Progress, Option<Result<String, String>>)>>;

/// Petite fenêtre affichée pendant la récupération depuis le lieu de référence.
struct RecoveryWindow {
    progress: RecoveryProgress,
    title: &'static str,
}

impl eframe::App for RecoveryWindow {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let (state, finished) = self
            .progress
            .lock()
            .map(|p| (p.0, p.1.is_some()))
            .unwrap_or((reference::Progress::default(), true));
        let (done, total) = (state.done, state.total());
        show_if_asked(ctx);
        if finished {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.add_space(8.0);
            ui.heading(self.title);
            ui.add_space(10.0);
            if total > 0 {
                ui.add(
                    egui::ProgressBar::new(done as f32 / total as f32)
                        .text(format!("{done} / {total} {}", t!("files"))),
                );
                ui.label(state.detail());
            } else {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(t!("Copying the database from the reference location…"));
                });
            }
            ui.add_space(10.0);
            ui.label(t!("Papier will open once the copy is verified."));
        });
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }
}

/// Remplace la base locale par celle du lieu de référence (base locale fermée),
/// avec une fenêtre de progression. Renvoie le message à afficher ensuite.
/// `automatic` : mise à jour faite à l'ouverture parce que la référence est
/// plus récente (`Some(true)` : la base locale avait aussi changé).
fn recover_from_reference(settings_path: PathBuf, other_library: bool, automatic: Option<bool>) -> Result<String, String> {
    let settings = reference::Settings::load(&settings_path);
    let Some(folder) = settings.dossier.clone() else {
        return Err(t!("Could not retrieve: no reference location is set up.").into());
    };
    let root = storage::resolve_root();
    let progress: RecoveryProgress = Arc::new(Mutex::new((reference::Progress::default(), None)));
    let shared = progress.clone();
    let worker = std::thread::spawn(move || {
        let access = match settings.open_access() {
            nas::Access::Refused(reason) => Err(anyhow::anyhow!(reason)),
            // Injoignable : la copie l'explique elle-même.
            nas::Access::Ready | nas::Access::Unreachable => Ok(()),
        };
        let result = access.and_then(|()| reference::pull(&root, &folder, &settings_path, other_library, &mut |state| {
            if let Ok(mut p) = shared.lock() {
                p.0 = state;
            }
        }))
        .map(|report| match (automatic, report.kept) {
            (Some(true), Some(kept)) => t!(
                "Database updated from the more recent reference location. The changes made here while offline are kept in {folder}.",
                folder = kept.display()
            ),
            (Some(_), _) => t!("Database updated from the reference location.").to_string(),
            (None, Some(kept)) => t!(
                "Database retrieved from the reference location. The old local database is kept in {folder}.",
                folder = kept.display()
            ),
            (None, None) => t!("Database retrieved from the reference location.").to_string(),
        })
        .map_err(|error| match automatic {
            Some(_) => t!("Could not update from the reference location: {error}. Papier opens on the local database.", error = format!("{error:#}")),
            None => t!("Could not retrieve: {error}. The local database was not replaced.", error = format!("{error:#}")),
        });
        if let Ok(mut p) = shared.lock() {
            p.1 = Some(result);
        }
    });
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(if automatic.is_some() { t!("Papier — Update") } else { t!("Papier — Retrieval") })
            .with_inner_size([480.0, 190.0])
            .with_resizable(false)
            .with_icon(window_icon()),
        renderer: eframe::Renderer::Glow,
        run_and_return: true,
        ..Default::default()
    };
    let window_progress = progress.clone();
    let title = if automatic.is_some() { t!("Updating the database") } else { t!("Retrieving the database") };
    let _ = eframe::run_native(
        "Papier — récupération",
        options,
        Box::new(move |cc| {
            ui::setup(&cc.egui_ctx);
            Ok(Box::new(RecoveryWindow { progress: window_progress, title }))
        }),
    );
    // Fenêtre fermée avant la fin : on attend tout de même la copie.
    let _ = worker.join();
    let result = progress.lock().ok().and_then(|p| p.1.clone());
    result.unwrap_or_else(|| Err(t!("Retrieval interrupted.").into()))
}

/// Si la fenêtre (non maximisée) est plus grande que l'écran qui la contient,
/// la ramène à 92 % de cet écran pour que la barre de titre reste accessible.
fn fit_window_to_monitor(ctx: &egui::Context) {
    let (monitor, outer, inner, maximized, fullscreen) = ctx.input(|input| {
        let vp = input.viewport();
        (
            vp.monitor_size,
            vp.outer_rect,
            vp.inner_rect,
            vp.maximized.unwrap_or(false),
            vp.fullscreen.unwrap_or(false),
        )
    });
    if maximized || fullscreen {
        return;
    }
    let (Some(monitor), Some(outer), Some(inner)) = (monitor, outer, inner) else {
        return;
    };
    // Marge pour la barre des tâches.
    let usable = egui::vec2(monitor.x, monitor.y - 48.0);
    if outer.width() <= usable.x + 1.0 && outer.height() <= usable.y + 1.0 {
        return;
    }
    let chrome = outer.size() - inner.size();
    let target = egui::vec2(
        (usable.x * 0.92 - chrome.x).max(400.0),
        (usable.y * 0.92 - chrome.y).max(300.0),
    );
    ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(target));
}
