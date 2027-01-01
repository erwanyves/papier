//! Lieu de référence (NAS, disque externe) : copie maîtresse de la base, tenue
//! à jour depuis ce PC.
//!
//! Papier travaille toujours sur la base locale : une base SQLite ouverte à
//! travers le réseau peut se corrompre si la connexion coupe. Quand le lieu de
//! référence est joignable, les modifications locales y sont recopiées (les
//! pages d'abord, puis la base). Hors réseau, rien ne change : l'envoi se fait
//! à la connexion suivante.
//!
//! Si la référence et la base locale ont toutes deux changé depuis la dernière
//! synchronisation, la plus récente gagne et l'autre version est conservée
//! (dossier `_conflits` de la référence, ou `_avant-recuperation` en local).
//! Récupérer la référence remplace la base locale : cela se fait au démarrage
//! de Papier, avant l'ouverture de la base.
//!
//! Rien n'est jamais effacé : les fichiers retirés d'un côté sont déplacés
//! dans un dossier `_corbeille` daté.
//!
//! Plusieurs PC peuvent être reliés à la même référence, mais un seul utilise
//! Papier à la fois : chacun pose un témoin « en cours d'utilisation » sur la
//! référence pendant qu'il travaille, récupère la référence à l'ouverture si
//! elle est plus récente et envoie ses derniers changements à la fermeture.
//!
//! La sauvegarde sur NAS (depuis la 0.24.0) est une seconde copie, en plus du
//! lieu de référence : même mécanique, avec ses propres réglages (`nas.json`),
//! son propre fil, et la connexion au partage ouverte par Papier (voir `nas`).
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use crate::nas;
use crate::t;

/// Fichier posé à la racine du lieu de référence : identité de la base et
/// jeton du dernier envoi.
pub const MARKER: &str = "papier-reference.json";
/// Sous-dossier proposé quand le dossier choisi contient déjà autre chose.
pub const SUBFOLDER: &str = "Papier référence";
const DATABASE: &str = "papier.sqlite3";
const PAGES: &str = "pages";
const PREFERENCES: &str = "preferences.json";
const LOCK: &str = ".papier-verrou";
/// Témoin « Papier est ouvert sur tel PC » (voir [`Presence`]).
const PRESENCE: &str = "papier-en-cours.json";
/// Un témoin qui n'a pas été rafraîchi depuis ce délai est abandonné
/// (plantage, coupure de courant ou de réseau).
pub const STALE_PRESENCE: Duration = Duration::from_secs(5 * 60);
/// Rafraîchissement du témoin pendant un long envoi.
const PRESENCE_REFRESH: Duration = Duration::from_secs(60);
const TEMPORARY: &str = ".papier-tmp";
/// Un verrou plus ancien est celui d'une synchronisation interrompue
/// (une synchronisation en cours le rafraîchit toutes les 30 secondes).
const STALE_LOCK: Duration = Duration::from_secs(2 * 60);
const LOCK_REFRESH: Duration = Duration::from_secs(30);
/// Tolérance sur les dates de fichiers (FAT/exFAT : 2 secondes).
const MTIME_TOLERANCE_MS: i64 = 2_000;
/// Tables dont toute modification rend la base « à envoyer ».
const TRACKED_TABLES: [&str; 13] = [
    "documents",
    "pages",
    "tags",
    "document_tags",
    "watched_imports",
    "paperwork_imports",
    "collections",
    "collection_documents",
    "tag_rules",
    "ignored_duplicates",
    "saved_searches",
    "issuer_aliases",
    "file_origins",
];

fn now_text() -> String {
    Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn stamp() -> String {
    chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string()
}

fn parse_time(text: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(text).ok().map(|d| d.with_timezone(&Utc))
}

fn computer_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .unwrap_or_else(|_| t!("this PC").into())
}

// ---------------------------------------------------------------------------
// Identité et compteur de modifications de la base
// ---------------------------------------------------------------------------

/// Ajoute à la base son identité et un compteur de modifications tenu par des
/// déclencheurs SQLite : toute écriture dans les tables suivies l'incrémente.
/// Appelé à chaque ouverture (sans effet si c'est déjà fait).
pub fn prepare_database(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS synchro(
            id INTEGER PRIMARY KEY CHECK(id=1),
            bibliotheque TEXT NOT NULL,
            compteur INTEGER NOT NULL DEFAULT 0,
            modifie_le TEXT NOT NULL);",
    )?;
    conn.execute(
        "INSERT OR IGNORE INTO synchro(id,bibliotheque,compteur,modifie_le) VALUES(1,?1,0,?2)",
        params![uuid::Uuid::new_v4().to_string(), now_text()],
    )?;
    for table in TRACKED_TABLES {
        // Table absente (base d'une version plus ancienne) : rien à suivre.
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
            [table],
            |row| row.get(0),
        )?;
        if !exists {
            continue;
        }
        for (event, suffix) in [("INSERT", "ajout"), ("UPDATE", "modif"), ("DELETE", "suppr")] {
            conn.execute_batch(&format!(
                "CREATE TRIGGER IF NOT EXISTS synchro_{table}_{suffix} AFTER {event} ON {table}
                BEGIN
                    UPDATE synchro SET compteur=compteur+1,
                        modifie_le=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1;
                END;"
            ))?;
        }
    }
    Ok(())
}

/// Identité et état de modification d'une base.
#[derive(Clone, Debug, PartialEq)]
pub struct DatabaseInfo {
    pub bibliotheque: String,
    pub compteur: i64,
    pub modifie_le: String,
    pub documents: i64,
}

fn database_info(conn: &Connection) -> Result<DatabaseInfo> {
    let (bibliotheque, compteur, modifie_le) = conn
        .query_row("SELECT bibliotheque,compteur,modifie_le FROM synchro WHERE id=1", [], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?))
        })
        .context(t!("Database without synchronization identity"))?;
    let documents = conn
        .query_row("SELECT COUNT(*) FROM documents", [], |row| row.get(0))
        .unwrap_or(0);
    Ok(DatabaseInfo { bibliotheque, compteur, modifie_le, documents })
}

/// Lecture seule d'une base (locale ou distante) sans la modifier.
fn read_database_info(path: &Path) -> Result<DatabaseInfo> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| t!("Could not open {file}", file = path.display()))?;
    database_info(&conn)
}

// ---------------------------------------------------------------------------
// Réglages et état mémorisés sur ce PC
// ---------------------------------------------------------------------------

/// Ce que ce PC retient de la dernière synchronisation réussie.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct SyncedState {
    pub bibliotheque: String,
    /// Compteur de la base locale au moment de la synchronisation.
    pub compteur: i64,
    /// Jeton écrit dans le marqueur de la référence.
    pub jeton: String,
    /// Taille et date de la base de la référence juste après la synchronisation :
    /// si elles changent, la référence a été modifiée ailleurs.
    pub base_taille: u64,
    pub base_date_ms: i64,
    /// Date des préférences locales envoyées.
    #[serde(default)]
    pub preferences_date_ms: Option<i64>,
    pub le: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Settings {
    /// Dossier du lieu de référence (aucun : fonction désactivée).
    pub dossier: Option<PathBuf>,
    #[serde(default)]
    pub etat: Option<SyncedState>,
    /// Sauvegardes datées de la référence (voir `backup`).
    #[serde(default)]
    pub sauvegarde: BackupSettings,
    /// Connexion au NAS à ouvrir avant d'utiliser le dossier (sauvegarde sur NAS).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub connexion: Option<nas::Connection>,
}

/// Réglages des sauvegardes datées, et résultat de la dernière.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct BackupSettings {
    /// Une sauvegarde par jour, après une synchronisation réussie.
    #[serde(default = "default_backup_active")]
    pub active: bool,
    /// Nombre de sauvegardes récentes gardées (en plus d'une par mois sur un an).
    #[serde(default = "default_backup_keep")]
    pub garder: u32,
    #[serde(default)]
    pub dernier: Option<BackupReport>,
}

fn default_backup_active() -> bool {
    true
}

fn default_backup_keep() -> u32 {
    DEFAULT_BACKUP_KEEP
}

impl Default for BackupSettings {
    fn default() -> Self {
        Self { active: true, garder: DEFAULT_BACKUP_KEEP, dernier: None }
    }
}

/// `%APPDATA%\Papier\reference.json`.
pub fn settings_file() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Papier")
        .join("reference.json")
}

/// Réglages de la sauvegarde sur NAS : `%APPDATA%\Papier\nas.json`.
pub fn nas_settings_file() -> PathBuf {
    settings_file().with_file_name("nas.json")
}

impl Settings {
    /// Rend le dossier accessible : ouvre la connexion au NAS si elle est mémorisée.
    pub fn open_access(&self) -> nas::Access {
        match (&self.connexion, &self.dossier) {
            (Some(connection), Some(folder)) => nas::open(connection, folder),
            _ => nas::Access::Ready,
        }
    }

    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, serde_json::to_string_pretty(self)?.as_bytes())
            .context(t!("Could not save the settings of the reference location"))
    }
}

/// Marqueur posé à la racine du lieu de référence.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Marker {
    pub format: u32,
    pub bibliotheque: String,
    /// Change à chaque envoi.
    pub jeton: String,
    /// Dernière modification de la base envoyée.
    pub modifie_le: String,
    pub envoye_le: String,
    pub poste: String,
}

pub fn read_marker(reference: &Path) -> Option<Marker> {
    let text = std::fs::read_to_string(reference.join(MARKER)).ok()?;
    serde_json::from_str(&text).ok()
}

// ---------------------------------------------------------------------------
// Petits outils de fichiers
// ---------------------------------------------------------------------------

/// Écrit un fichier en entier puis le met en place par renommage : jamais de
/// fichier à moitié écrit, même si la connexion coupe.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = temporary_name(path);
    std::fs::write(&temporary, bytes)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

fn temporary_name(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(TEMPORARY);
    path.with_file_name(name)
}

fn mtime_ms(metadata: &std::fs::Metadata) -> i64 {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn file_signature(path: &Path) -> Option<(u64, i64)> {
    let metadata = std::fs::metadata(path).ok()?;
    metadata.is_file().then(|| (metadata.len(), mtime_ms(&metadata)))
}

/// Copie le contenu d'un fichier. Hors de Windows, `std::fs::copy` recopie aussi
/// les droits, ce qu'un partage réseau peut refuser (GVfs : « Operation not
/// supported »).
pub(crate) fn copy_content(from: &Path, to: &Path) -> std::io::Result<u64> {
    if cfg!(windows) {
        return std::fs::copy(from, to);
    }
    let mut source = std::fs::File::open(from)?;
    let mut target = std::fs::File::create(to)?;
    std::io::copy(&mut source, &mut target)
}

/// Copie `from` vers `to` via un fichier temporaire, en gardant la date de
/// modification de l'original, puis vérifie la taille.
fn copy_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = temporary_name(to);
    copy_content(from, &temporary)
        .with_context(|| t!("Could not copy {file}", file = from.display()))?;
    let source = std::fs::metadata(from)?;
    if let Ok(modified) = source.modified() {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&temporary) {
            let _ = file.set_modified(modified);
        }
    }
    if std::fs::metadata(&temporary)?.len() != source.len() {
        let _ = std::fs::remove_file(&temporary);
        bail!(t!("Incomplete copy of {file}", file = from.display()));
    }
    std::fs::rename(&temporary, to)
        .with_context(|| t!("Could not put {file} in place", file = to.display()))?;
    Ok(())
}

/// Range `path` dans la corbeille `trash` (même chemin relatif `relative`).
fn move_to_trash(path: &Path, trash: &Path, relative: &Path) -> Result<()> {
    let target = trash.join(relative);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(path, &target).is_err() {
        copy_content(path, &target)
            .with_context(|| t!("Could not move {file} to the trash", file = path.display()))?;
        std::fs::remove_file(path)?;
    }
    Ok(())
}

fn is_empty_dir(folder: &Path) -> bool {
    std::fs::read_dir(folder)
        .map(|mut entries| entries.next().is_none())
        .unwrap_or(true)
}

/// `true` si `inner` est `outer` ou se trouve à l'intérieur.
fn is_inside(inner: &Path, outer: &Path) -> bool {
    let normalize = |path: &Path| {
        let text = path.to_string_lossy().replace('/', "\\");
        let text = text.strip_prefix("\\\\?\\").unwrap_or(&text);
        text.trim_end_matches('\\').to_lowercase()
    };
    let inner = normalize(inner);
    let outer = normalize(outer);
    inner == outer || inner.starts_with(&format!("{outer}\\"))
}

/// Fichiers d'un dossier, par chemin relatif : (taille, date en ms).
fn list_files(base: &Path) -> Result<HashMap<PathBuf, (u64, i64)>> {
    fn walk(base: &Path, folder: &Path, files: &mut HashMap<PathBuf, (u64, i64)>) -> Result<()> {
        for entry in std::fs::read_dir(folder)
            .with_context(|| t!("Could not read {file}", file = folder.display()))?
        {
            let entry = entry?;
            let path = entry.path();
            let metadata = entry.metadata()?;
            if metadata.is_dir() {
                walk(base, &path, files)?;
            } else if metadata.is_file()
                && !path.to_string_lossy().ends_with(TEMPORARY)
            {
                let relative = path.strip_prefix(base).unwrap_or(&path).to_path_buf();
                files.insert(relative, (metadata.len(), mtime_ms(&metadata)));
            }
        }
        Ok(())
    }
    let mut files = HashMap::new();
    if base.is_dir() {
        walk(base, base, &mut files)?;
    }
    Ok(files)
}

fn remove_empty_dirs(folder: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            remove_empty_dirs(&path);
            if is_empty_dir(&path) {
                let _ = std::fs::remove_dir(&path);
            }
        }
    }
}

/// Avancement d'une synchronisation des pages : fichiers traités sur
/// `copy` à copier et `trash` à mettre à la corbeille.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Progress {
    pub done: usize,
    pub copy: usize,
    pub trash: usize,
}

impl Progress {
    pub fn total(&self) -> usize {
        self.copy + self.trash
    }

    /// « 12 à copier · 3 à mettre à la corbeille » (seulement les parts non nulles).
    pub fn detail(&self) -> String {
        let mut parts = Vec::new();
        if self.copy > 0 {
            parts.push(t!("{count} to copy", count = self.copy));
        }
        if self.trash > 0 {
            parts.push(t!("{count} to move to the trash", count = self.trash));
        }
        parts.join(" · ")
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MirrorReport {
    pub copied: usize,
    pub trashed: usize,
}

/// Rend `to` identique à `from` : fichiers absents ou différents copiés,
/// fichiers en trop rangés dans `trash`.
fn mirror(from: &Path, to: &Path, trash: &Path, progress: &mut dyn FnMut(Progress)) -> Result<MirrorReport> {
    let source = list_files(from)?;
    let target = list_files(to)?;
    let to_copy: Vec<&PathBuf> = source
        .iter()
        .filter(|(relative, (size, date))| match target.get(*relative) {
            None => true,
            Some((other_size, other_date)) => {
                other_size != size || (date - other_date).abs() > MTIME_TOLERANCE_MS
            }
        })
        .map(|(relative, _)| relative)
        .collect();
    let to_trash: Vec<&PathBuf> = target.keys().filter(|relative| !source.contains_key(*relative)).collect();
    let mut state = Progress { done: 0, copy: to_copy.len(), trash: to_trash.len() };
    progress(state);
    for relative in &to_copy {
        copy_file(&from.join(relative), &to.join(relative))?;
        state.done += 1;
        progress(state);
    }
    for relative in &to_trash {
        move_to_trash(&to.join(relative), trash, relative)?;
        state.done += 1;
        progress(state);
    }
    if !to_trash.is_empty() {
        remove_empty_dirs(to);
    }
    Ok(MirrorReport { copied: to_copy.len(), trashed: to_trash.len() })
}

/// Dossier où la synchronisation range les fichiers retirés de la référence.
pub const TRASH: &str = "_corbeille";

/// Contenu de la corbeille de la référence : nombre de fichiers et taille totale.
pub fn trash_contents(reference: &Path) -> Result<(usize, u64)> {
    let files = list_files(&reference.join(TRASH))?;
    Ok((files.len(), files.values().map(|(size, _)| size).sum()))
}

/// Taille lisible : « 850 Ko », « 12,4 Mo », « 1,2 Go ».
pub fn size_text(bytes: u64) -> String {
    let value = bytes as f64;
    let text = if value >= 1e9 {
        t!("{size} GB", size = format!("{:.1}", value / 1e9))
    } else if value >= 1e6 {
        t!("{size} MB", size = format!("{:.1}", value / 1e6))
    } else {
        t!("{size} KB", size = format!("{:.0}", (value / 1e3).ceil()))
    };
    if crate::i18n::current() == crate::i18n::Lang::En {
        text
    } else {
        text.replace('.', ",")
    }
}

/// Supprime définitivement la corbeille de la référence, verrou posé pour ne
/// pas croiser une synchronisation. Renvoie ce qui a été supprimé.
pub fn empty_trash(reference: &Path) -> Result<(usize, u64)> {
    if !reference.is_dir() {
        bail!(t!("Reference location unreachable: {folder}", folder = reference.display()));
    }
    let _lock = Lock::acquire(reference)?;
    let folder = reference.join(TRASH);
    let contents = trash_contents(reference)?;
    if folder.exists() {
        std::fs::remove_dir_all(&folder)
            .with_context(|| t!("Could not delete {file}", file = folder.display()))?;
    }
    Ok(contents)
}

/// Verrou posé sur la référence pendant une synchronisation.
struct Lock(PathBuf);

impl Lock {
    fn acquire(reference: &Path) -> Result<Self> {
        let path = reference.join(LOCK);
        for attempt in 0..2 {
            match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
                Ok(mut file) => {
                    use std::io::Write;
                    let _ = writeln!(file, "{} {}", computer_name(), now_text());
                    return Ok(Self(path));
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists && attempt == 0 => {
                    let stale = std::fs::metadata(&path)
                        .and_then(|m| m.modified())
                        .ok()
                        .and_then(|time| time.elapsed().ok())
                        .map(|age| age > STALE_LOCK)
                        .unwrap_or(false);
                    if stale {
                        let _ = std::fs::remove_file(&path);
                    } else {
                        bail!(t!("A synchronization is already running on the reference location."));
                    }
                }
                Err(error) => {
                    return Err(error).context(t!("The reference location does not accept writing"));
                }
            }
        }
        bail!(t!("A synchronization is already running on the reference location."))
    }
}

impl Lock {
    /// Montre que la synchronisation est toujours en cours.
    fn touch(&self) {
        let _ = std::fs::write(&self.0, format!("{} {}\n", computer_name(), now_text()));
    }

    /// Attend la fin d'une synchronisation en cours (Papier qui se ferme).
    fn acquire_waiting(reference: &Path, wait: Duration) -> Result<Self> {
        let start = Instant::now();
        loop {
            match Self::acquire(reference) {
                Ok(lock) => return Ok(lock),
                Err(error) if start.elapsed() > wait => return Err(error),
                Err(_) => std::thread::sleep(Duration::from_millis(500)),
            }
        }
    }
}

/// Réessaie `action` pendant `wait` (fichier encore ouvert par l'instance de
/// Papier qui se ferme).
fn retry<T>(wait: Duration, mut action: impl FnMut() -> Result<T>) -> Result<T> {
    let start = Instant::now();
    loop {
        match action() {
            Ok(value) => return Ok(value),
            Err(error) if start.elapsed() > wait => return Err(error),
            Err(_) => std::thread::sleep(Duration::from_millis(500)),
        }
    }
}

impl Drop for Lock {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

// ---------------------------------------------------------------------------
// Témoin « en cours d'utilisation »
// ---------------------------------------------------------------------------

/// Témoin posé sur la référence par le PC qui utilise Papier : nom du PC,
/// heure d'ouverture et dernier signe de vie (rafraîchi à chaque vérification).
/// Retiré à la fermeture ; s'il n'est plus rafraîchi (plantage, coupure), il
/// est considéré comme abandonné au bout de [`STALE_PRESENCE`].
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Presence {
    pub poste: String,
    pub depuis: String,
    pub vu_le: String,
}

impl Presence {
    fn new(depuis: &str) -> Self {
        Self { poste: computer_name(), depuis: depuis.to_string(), vu_le: now_text() }
    }

    /// Témoin de ce PC (une instance précédente qui a planté, ou celle-ci).
    pub fn is_mine(&self) -> bool {
        self.poste.eq_ignore_ascii_case(&computer_name())
    }

    /// Rafraîchi depuis moins de [`STALE_PRESENCE`].
    pub fn is_fresh(&self) -> bool {
        let Some(seen) = parse_time(&self.vu_le) else { return false };
        Utc::now().signed_duration_since(seen).to_std().map(|age| age < STALE_PRESENCE).unwrap_or(true)
    }

    /// « 14 h 32 », ou « le 01/12 à 14 h 32 » si ce n'est pas aujourd'hui.
    pub fn since_text(&self) -> String {
        let Some(time) = parse_time(&self.depuis) else { return t!("a while").into() };
        let local = time.with_timezone(&chrono::Local);
        if local.date_naive() == chrono::Local::now().date_naive() {
            local.format(t!("%H:%M")).to_string()
        } else {
            local.format(t!("%m/%d at %H:%M")).to_string()
        }
    }
}

pub fn read_presence(reference: &Path) -> Option<Presence> {
    let text = std::fs::read_to_string(reference.join(PRESENCE)).ok()?;
    serde_json::from_str(&text).ok()
}

/// Témoin actif d'un autre PC, s'il y en a un.
pub fn presence_elsewhere(reference: &Path) -> Option<Presence> {
    read_presence(reference).filter(|presence| !presence.is_mine() && presence.is_fresh())
}

/// Pose le témoin de ce PC, en remplaçant celui d'un autre PC (« Ouvrir quand même »).
pub fn claim_presence(reference: &Path) -> Result<()> {
    let presence = Presence::new(&now_text());
    write_atomic(&reference.join(PRESENCE), serde_json::to_string_pretty(&presence)?.as_bytes())
}

/// Rafraîchit le témoin de ce PC. Le témoin actif d'un autre PC n'est pas
/// écrasé : il est renvoyé pour prévenir l'utilisateur.
fn refresh_presence(reference: &Path, since: &str) -> Option<Presence> {
    let current = read_presence(reference);
    if let Some(other) = current.as_ref().filter(|p| !p.is_mine() && p.is_fresh()) {
        return Some(other.clone());
    }
    let depuis = current.filter(Presence::is_mine).map(|p| p.depuis).unwrap_or_else(|| since.to_string());
    if let Ok(text) = serde_json::to_string_pretty(&Presence::new(&depuis)) {
        let _ = write_atomic(&reference.join(PRESENCE), text.as_bytes());
    }
    None
}

/// Retire le témoin de ce PC (fermeture de Papier).
pub fn release_presence(reference: &Path) {
    if read_presence(reference).is_some_and(|presence| presence.is_mine()) {
        let _ = std::fs::remove_file(reference.join(PRESENCE));
    }
}

// ---------------------------------------------------------------------------
// Vérification à l'ouverture de Papier
// ---------------------------------------------------------------------------

/// Ce que Papier doit faire avant d'ouvrir la base locale.
#[derive(Clone, Debug, PartialEq)]
pub struct StartupCheck {
    pub reference: PathBuf,
    /// Papier est ouvert sur un autre PC.
    pub elsewhere: Option<Presence>,
    /// La référence est plus récente : à récupérer (`true` : la base locale
    /// avait aussi changé, elle sera conservée dans `_avant-recuperation`).
    pub pull: Option<bool>,
}

/// Diagnostic d'ouverture (aucune écriture). `None` : pas de lieu de
/// référence, référence injoignable ou base locale illisible.
pub fn startup_check(root: &Path, settings_path: &Path) -> Option<StartupCheck> {
    let settings = Settings::load(settings_path);
    if settings.open_access() != nas::Access::Ready {
        return None;
    }
    let reference = settings.dossier?;
    if !reference.is_dir() {
        return None;
    }
    let inspection = inspect(root, &reference, settings.etat.as_ref()).ok()?;
    let pull = match inspection.plan {
        Plan::Pull { conflict } => Some(conflict),
        _ => None,
    };
    Some(StartupCheck { elsewhere: presence_elsewhere(&reference), pull, reference })
}

// ---------------------------------------------------------------------------
// Choix du dossier de référence
// ---------------------------------------------------------------------------

/// Dossier à utiliser comme référence pour `chosen` : le dossier lui-même s'il
/// est vide ou contient déjà la référence de cette base, sinon un sous-dossier
/// « Papier référence ».
pub fn reference_target(root: &Path, chosen: &Path, bibliotheque: &str) -> Result<PathBuf> {
    if is_inside(chosen, root) || is_inside(root, chosen) {
        bail!(t!("Choose a folder outside the local database (a NAS or an external drive)."));
    }
    for candidate in [chosen.to_path_buf(), chosen.join(SUBFOLDER)] {
        if let Some(marker) = read_marker(&candidate) {
            if marker.bibliotheque == bibliotheque {
                return Ok(candidate);
            }
            bail!(t!(
                "{folder} contains the reference of another Papier database. Choose another folder.",
                folder = candidate.display()
            ));
        }
    }
    if !chosen.exists() || is_empty_dir(chosen) {
        return Ok(chosen.to_path_buf());
    }
    let sub = chosen.join(SUBFOLDER);
    if !sub.exists() || is_empty_dir(&sub) {
        return Ok(sub);
    }
    bail!(t!("The folder {folder} is not empty. Choose an empty folder.", folder = sub.display()))
}

// ---------------------------------------------------------------------------
// Diagnostic : que faut-il faire ?
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Le lieu de référence n'est pas joignable (réseau, disque débranché).
    Unreachable { pending: bool },
    /// Déjà à jour.
    UpToDate,
    /// Référence vide : premier envoi.
    Initialize,
    /// Base locale plus récente : envoi. `conflict` : la référence avait aussi
    /// changé, sa version sera conservée dans `_conflits`.
    Push { conflict: bool },
    /// Envoi suspect (beaucoup moins de documents en local) : demande confirmation.
    PushNeedsConfirmation { local: i64, remote: i64 },
    /// Référence plus récente : à récupérer (au redémarrage).
    Pull { conflict: bool },
    /// La référence appartient à une autre base.
    Foreign,
    /// Dossier contenant une base Papier sans marqueur : on n'y touche pas.
    Unrecognized,
}

/// Diagnostic complet : plan et informations utiles à l'interface.
#[derive(Clone, Debug)]
pub struct Inspection {
    pub plan: Plan,
    pub local: DatabaseInfo,
    pub remote: Option<DatabaseInfo>,
}

/// Seuil de prudence : en dessous de la moitié des documents de la référence
/// (à partir de 10), l'envoi automatique est suspendu.
fn suspicious_push(local: &DatabaseInfo, remote: Option<&DatabaseInfo>) -> Option<Plan> {
    let remote = remote?;
    (remote.documents >= 10 && local.documents * 2 < remote.documents).then_some(Plan::PushNeedsConfirmation {
        local: local.documents,
        remote: remote.documents,
    })
}

/// La base locale ou ses préférences ont-elles changé depuis `state` ?
fn changed_since(root: &Path, local: &DatabaseInfo, state: Option<&SyncedState>) -> bool {
    let local_preferences = file_signature(&root.join(PREFERENCES)).map(|(_, date)| date);
    match state {
        Some(state) if state.bibliotheque == local.bibliotheque => {
            state.compteur != local.compteur || state.preferences_date_ms != local_preferences
        }
        _ => true,
    }
}

/// Des modifications attendent-elles ? (sans toucher au lieu de référence)
fn pending_changes(root: &Path, state: Option<&SyncedState>) -> bool {
    read_database_info(&root.join(DATABASE)).map(|local| changed_since(root, &local, state)).unwrap_or(false)
}

pub fn inspect(root: &Path, reference: &Path, state: Option<&SyncedState>) -> Result<Inspection> {
    let local = read_database_info(&root.join(DATABASE))?;
    let local_preferences = file_signature(&root.join(PREFERENCES)).map(|(_, date)| date);
    let local_changed = changed_since(root, &local, state);
    if !reference.is_dir() {
        return Ok(Inspection { plan: Plan::Unreachable { pending: local_changed }, local, remote: None });
    }
    let remote_db = reference.join(DATABASE);
    let Some(marker) = read_marker(reference) else {
        let plan = if remote_db.exists() { Plan::Unrecognized } else { Plan::Initialize };
        return Ok(Inspection { plan, local, remote: None });
    };
    if marker.bibliotheque != local.bibliotheque {
        let remote = read_database_info(&remote_db).ok();
        return Ok(Inspection { plan: Plan::Foreign, local, remote });
    }
    if !remote_db.exists() {
        return Ok(Inspection { plan: Plan::Initialize, local, remote: None });
    }
    let remote = read_database_info(&remote_db).ok();
    let remote_signature = file_signature(&remote_db);
    let wal_in_use = file_signature(&reference.join(format!("{DATABASE}-wal")))
        .map(|(size, _)| size > 0)
        .unwrap_or(false);
    let remote_changed = match state {
        Some(state) if state.bibliotheque == local.bibliotheque => {
            state.jeton != marker.jeton
                || remote_signature != Some((state.base_taille, state.base_date_ms))
                || wal_in_use
        }
        _ => true,
    };
    // Même contenu des deux côtés (par exemple après une réinstallation).
    if let Some(remote) = &remote {
        if remote.compteur == local.compteur && remote.modifie_le == local.modifie_le && !wal_in_use {
            let plan = if local_changed && state.is_some_and(|s| s.preferences_date_ms != local_preferences) {
                Plan::Push { conflict: false }
            } else {
                Plan::UpToDate
            };
            return Ok(Inspection { plan, local, remote: Some(remote.clone()) });
        }
    }
    let plan = match (local_changed, remote_changed) {
        (false, false) => Plan::UpToDate,
        (true, false) => {
            suspicious_push(&local, remote.as_ref()).unwrap_or(Plan::Push { conflict: false })
        }
        (false, true) => Plan::Pull { conflict: false },
        (true, true) => {
            // La plus récente gagne.
            let local_time = parse_time(&local.modifie_le);
            let remote_time = remote
                .as_ref()
                .and_then(|remote| parse_time(&remote.modifie_le))
                .or_else(|| parse_time(&marker.modifie_le));
            if local_time >= remote_time {
                suspicious_push(&local, remote.as_ref()).unwrap_or(Plan::Push { conflict: true })
            } else {
                Plan::Pull { conflict: true }
            }
        }
    };
    Ok(Inspection { plan, local, remote })
}

// ---------------------------------------------------------------------------
// Envoi vers la référence
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub pages: MirrorReport,
    /// Version écartée et conservée (conflit), le cas échéant.
    pub kept: Option<PathBuf>,
}

fn record_state(
    settings_path: &Path,
    reference: &Path,
    info: &DatabaseInfo,
    jeton: &str,
    root: &Path,
) -> Result<()> {
    let mut settings = Settings::load(settings_path);
    let (base_taille, base_date_ms) = file_signature(&reference.join(DATABASE)).unwrap_or((0, 0));
    settings.etat = Some(SyncedState {
        bibliotheque: info.bibliotheque.clone(),
        compteur: info.compteur,
        jeton: jeton.to_string(),
        base_taille,
        base_date_ms,
        preferences_date_ms: file_signature(&root.join(PREFERENCES)).map(|(_, date)| date),
        le: now_text(),
    });
    settings.save(settings_path)
}

/// Envoie la base locale `root` vers `reference`. Peut tourner pendant que
/// Papier utilise la base (instantané cohérent par `VACUUM INTO`).
/// `keep_previous` : la base de la référence est d'abord rangée dans `_conflits`.
pub fn push(
    root: &Path,
    reference: &Path,
    settings_path: &Path,
    keep_previous: bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Report> {
    if !reference.is_dir() {
        bail!(t!("Reference location unreachable: {folder}", folder = reference.display()));
    }
    let lock = Lock::acquire(reference)?;
    let when = stamp();
    let mut touched = Instant::now();
    let mut progress = |state: Progress| {
        if touched.elapsed() > LOCK_REFRESH {
            lock.touch();
            touched = Instant::now();
        }
        progress(state);
    };
    let progress: &mut dyn FnMut(Progress) = &mut progress;

    // 1. Instantané local, hors du lieu de référence.
    let snapshot = std::env::temp_dir().join(format!("papier-envoi-{}.sqlite3", uuid::Uuid::new_v4()));
    let result = (|| -> Result<Report> {
        {
            let conn = Connection::open(root.join(DATABASE)).context(t!("Opening the local database"))?;
            conn.execute("VACUUM INTO ?1", [snapshot.to_string_lossy().to_string()])
                .context(t!("Could not take a snapshot of the database"))?;
        }
        let info = read_database_info(&snapshot)?;
        if let Some(marker) = read_marker(reference) {
            if marker.bibliotheque != info.bibliotheque {
                bail!(t!("The reference location contains another Papier database: sending refused."));
            }
        }

        // 2. Pages : d'abord, pour que la base envoyée ne désigne jamais une page absente.
        let trash = reference.join(TRASH).join(&when);
        let pages = mirror(&root.join(PAGES), &reference.join(PAGES), &trash.join(PAGES), progress)?;

        // 3. Base : version précédente conservée en cas de conflit, puis remplacement.
        let remote_db = reference.join(DATABASE);
        let mut kept = None;
        if keep_previous && remote_db.exists() {
            let folder = reference.join("_conflits").join(&when);
            std::fs::create_dir_all(&folder)?;
            for suffix in ["", "-wal", "-shm"] {
                let file = reference.join(format!("{DATABASE}{suffix}"));
                if file.exists() {
                    copy_file(&file, &folder.join(format!("{DATABASE}{suffix}")))?;
                }
            }
            kept = Some(folder);
        }
        for suffix in ["-wal", "-shm"] {
            let file = reference.join(format!("{DATABASE}{suffix}"));
            if file.exists() {
                move_to_trash(&file, &trash, Path::new(&format!("{DATABASE}{suffix}")))?;
            }
        }
        copy_file(&snapshot, &remote_db)?;
        let check = read_database_info(&remote_db).context(t!("Checking the sent database"))?;
        if check != info {
            bail!(t!("Check failed: the sent database does not match the snapshot."));
        }

        // 4. Préférences.
        let preferences = root.join(PREFERENCES);
        if preferences.is_file() {
            copy_file(&preferences, &reference.join(PREFERENCES))?;
        }

        // 5. Marqueur, puis état mémorisé sur ce PC.
        let jeton = uuid::Uuid::new_v4().to_string();
        let marker = Marker {
            format: 1,
            bibliotheque: info.bibliotheque.clone(),
            jeton: jeton.clone(),
            modifie_le: info.modifie_le.clone(),
            envoye_le: now_text(),
            poste: computer_name(),
        };
        write_atomic(&reference.join(MARKER), serde_json::to_string_pretty(&marker)?.as_bytes())?;
        record_state(settings_path, reference, &info, &jeton, root)?;
        Ok(Report { pages, kept })
    })();
    let _ = std::fs::remove_file(&snapshot);
    result
}

// ---------------------------------------------------------------------------
// Récupération depuis la référence (au démarrage, base locale fermée)
// ---------------------------------------------------------------------------

/// Remplace la base locale `root` par celle de `reference`. À appeler avant
/// toute ouverture de la base locale. La base locale actuelle est conservée
/// dans `root/_avant-recuperation/<date>` ; les pages retirées vont dans
/// `root/_corbeille/<date>`.
/// `accept_other_library` : autorise une référence d'une autre base (reprise
/// après réinstallation).
pub fn pull(
    root: &Path,
    reference: &Path,
    settings_path: &Path,
    accept_other_library: bool,
    progress: &mut dyn FnMut(Progress),
) -> Result<Report> {
    let marker = read_marker(reference).context(t!("Reference location not found or not recognized"))?;
    let remote_db = reference.join(DATABASE);
    if !remote_db.is_file() {
        bail!(t!("The reference location contains no database."));
    }
    let local_db = root.join(DATABASE);
    if !accept_other_library && local_db.exists() {
        let local = read_database_info(&local_db)?;
        if local.bibliotheque != marker.bibliotheque {
            bail!(t!("The reference location contains another Papier database."));
        }
    }
    let lock = Lock::acquire_waiting(reference, Duration::from_secs(60))?;
    let when = stamp();
    std::fs::create_dir_all(root)?;
    let mut touched = Instant::now();
    let mut progress = |state: Progress| {
        if touched.elapsed() > LOCK_REFRESH {
            lock.touch();
            touched = Instant::now();
        }
        progress(state);
    };
    let progress: &mut dyn FnMut(Progress) = &mut progress;

    // 1. Copie de la base distante en local (fichiers bruts, puis mise au propre
    //    hors réseau) : SQLite ne travaille jamais à travers le réseau.
    let work = std::env::temp_dir().join(format!("papier-recu-{}", uuid::Uuid::new_v4()));
    let result = (|| -> Result<Report> {
        std::fs::create_dir_all(&work)?;
        for suffix in ["", "-wal"] {
            let file = reference.join(format!("{DATABASE}{suffix}"));
            if file.is_file() {
                copy_file(&file, &work.join(format!("{DATABASE}{suffix}")))?;
            }
        }
        let received = root.join(format!("{DATABASE}.recu"));
        let _ = std::fs::remove_file(&received);
        {
            let conn = Connection::open(work.join(DATABASE)).context(t!("Opening the received database"))?;
            conn.execute("VACUUM INTO ?1", [received.to_string_lossy().to_string()])
                .context(t!("Could not copy the received database"))?;
        }
        let info = read_database_info(&received)?;

        // 2. Base locale actuelle conservée.
        let mut kept = None;
        if local_db.exists() {
            let folder = root.join("_avant-recuperation").join(&when);
            std::fs::create_dir_all(&folder)?;
            let conn = Connection::open(&local_db).context(t!("Opening the local database"))?;
            conn.execute("VACUUM INTO ?1", [folder.join(DATABASE).to_string_lossy().to_string()])
                .context(t!("Could not back up the local database"))?;
            drop(conn);
            let preferences = root.join(PREFERENCES);
            if preferences.is_file() {
                copy_content(&preferences, &folder.join(PREFERENCES))?;
            }
            kept = Some(folder);
        }

        // 3. Pages (avant la base : la base reçue ne doit pas désigner de page absente).
        let trash = root.join(TRASH).join(&when);
        let pages = mirror(&reference.join(PAGES), &root.join(PAGES), &trash.join(PAGES), progress)?;

        // 4. Remplacement de la base.
        retry(Duration::from_secs(20), || {
            for suffix in ["-wal", "-shm"] {
                let file = root.join(format!("{DATABASE}{suffix}"));
                if file.exists() {
                    std::fs::remove_file(&file)
                        .with_context(|| t!("Local database still open ({file})", file = file.display()))?;
                }
            }
            std::fs::rename(&received, &local_db).context(t!("Could not replace the local database"))
        })?;
        let preferences = reference.join(PREFERENCES);
        if preferences.is_file() {
            copy_file(&preferences, &root.join(PREFERENCES))?;
        }
        record_state(settings_path, reference, &info, &marker.jeton, root)?;
        Ok(Report { pages, kept })
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

// ---------------------------------------------------------------------------
// Sauvegardes datées et contrôle de la référence
// ---------------------------------------------------------------------------

/// Dossier des sauvegardes datées, à la racine du lieu de référence.
pub const BACKUPS: &str = "_sauvegardes";
/// Sauvegardes récentes gardées par défaut.
pub const DEFAULT_BACKUP_KEEP: u32 = 10;
/// Une sauvegarde par jour au plus (sauf demande).
const BACKUP_INTERVAL: chrono::Duration = chrono::Duration::hours(24);
/// Après un échec, nouvel essai au bout d'une heure.
const BACKUP_RETRY: chrono::Duration = chrono::Duration::hours(1);
/// En plus des sauvegardes récentes : la dernière de chaque mois, sur un an.
const MONTHLY_BACKUPS: usize = 12;

/// Résultat d'une sauvegarde et du contrôle qui l'accompagne.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct BackupReport {
    /// Date de la tentative (RFC 3339).
    pub le: String,
    /// Nom du fichier zip créé dans `_sauvegardes` (vide en cas d'échec).
    #[serde(default)]
    pub fichier: String,
    #[serde(default)]
    pub taille: u64,
    #[serde(default)]
    pub documents: i64,
    /// Pages et fichiers d'origine désignés par la base.
    #[serde(default)]
    pub fichiers_controles: usize,
    /// Fichiers désignés par la base mais absents de la référence (10 au plus).
    #[serde(default)]
    pub manquants: Vec<String>,
    #[serde(default)]
    pub nombre_manquants: usize,
    /// Résultat de `PRAGMA integrity_check` (vrai : « ok »).
    #[serde(default)]
    pub base_saine: bool,
    /// Sauvegardes anciennes retirées par la rotation.
    #[serde(default)]
    pub retirees: usize,
    #[serde(default)]
    pub erreur: Option<String>,
}

impl BackupReport {
    /// Tout va bien : sauvegarde faite, base saine, aucun fichier manquant.
    pub fn healthy(&self) -> bool {
        self.erreur.is_none() && self.base_saine && self.nombre_manquants == 0
    }

    /// Résumé d'une ligne pour les Préférences et les messages.
    pub fn text(&self) -> String {
        let when = parse_time(&self.le)
            .map(|time| time.with_timezone(&chrono::Local).format(t!("%m/%d %H:%M")).to_string())
            .unwrap_or_default();
        if let Some(error) = &self.erreur {
            return t!("Backup failed ({time}): {error}", time = when, error = error);
        }
        if !self.base_saine {
            return t!("Backup of {time}: the database of the reference is damaged!", time = when);
        }
        if self.nombre_manquants > 0 {
            return t!(
                "Backup of {time}: {count} file(s) missing on the reference",
                time = when,
                count = self.nombre_manquants
            );
        }
        t!(
            "Last backup: {time} · database sound, {documents} document(s), no missing page ({size})",
            time = when,
            documents = self.documents,
            size = size_text(self.taille)
        )
    }
}

/// Une sauvegarde est-elle due ? (jamais faite, plus d'un jour, ou échec il y a plus d'une heure.)
pub fn backup_due(settings: &BackupSettings, now: DateTime<Utc>) -> bool {
    match settings.dernier.as_ref().and_then(|last| parse_time(&last.le).map(|time| (last, time))) {
        None => true,
        Some((last, time)) => {
            let wait = if last.erreur.is_some() { BACKUP_RETRY } else { BACKUP_INTERVAL };
            now - time >= wait
        }
    }
}

/// Nom d'une sauvegarde : `papier-AAAA-MM-JJ_HHMMSS.zip`.
fn backup_name(when: &str) -> String {
    format!("papier-{when}.zip")
}

/// Date d'une sauvegarde d'après son nom (`None` : autre fichier, jamais touché).
fn backup_date(name: &str) -> Option<chrono::NaiveDateTime> {
    let stamp = name.strip_prefix("papier-")?.strip_suffix(".zip")?;
    chrono::NaiveDateTime::parse_from_str(stamp, "%Y-%m-%d_%H%M%S").ok()
}

/// Sauvegardes à retirer : on garde les `keep` plus récentes, et la plus
/// récente de chacun des `MONTHLY_BACKUPS` derniers mois qui en ont une.
pub fn backups_to_remove(names: &[String], keep: usize) -> Vec<String> {
    let mut dated: Vec<(chrono::NaiveDateTime, &String)> =
        names.iter().filter_map(|name| backup_date(name).map(|date| (date, name))).collect();
    dated.sort_by(|a, b| b.0.cmp(&a.0));
    let mut kept: std::collections::HashSet<&String> = dated.iter().take(keep.max(1)).map(|(_, name)| *name).collect();
    let mut months = Vec::new();
    for (date, name) in &dated {
        let month = (chrono::Datelike::year(date), chrono::Datelike::month(date));
        if !months.contains(&month) {
            if months.len() >= MONTHLY_BACKUPS {
                break;
            }
            months.push(month);
            kept.insert(name);
        }
    }
    dated.iter().filter(|(_, name)| !kept.contains(name)).map(|(_, name)| (*name).clone()).collect()
}

/// Sauvegarde datée de la référence, avec contrôle :
/// 1. copie locale de la base de la référence (jamais ouverte à travers le réseau) ;
/// 2. `PRAGMA integrity_check` et présence, sur la référence, de chaque page et
///    fichier d'origine que la base désigne ;
/// 3. zip daté (base + préférences + marqueur) dans `_sauvegardes`, puis rotation.
/// Les pages ne sont pas dans le zip : la référence les garde déjà (et les
/// fichiers retirés vont dans `_corbeille`).
pub fn backup(reference: &Path, keep: u32) -> BackupReport {
    let mut report = BackupReport { le: now_text(), ..Default::default() };
    let work = std::env::temp_dir().join(format!("papier-sauvegarde-{}", uuid::Uuid::new_v4()));
    if let Err(error) = backup_into(reference, keep, &work, &mut report) {
        report.erreur = Some(format!("{error:#}"));
    }
    let _ = std::fs::remove_dir_all(&work);
    report
}

fn backup_into(reference: &Path, keep: u32, work: &Path, report: &mut BackupReport) -> Result<()> {
    if !reference.is_dir() {
        bail!(t!("Reference location unreachable: {folder}", folder = reference.display()));
    }
    let remote_db = reference.join(DATABASE);
    if !remote_db.is_file() {
        bail!(t!("The reference location contains no database."));
    }
    let _lock = Lock::acquire(reference)?;
    std::fs::create_dir_all(work)?;
    for suffix in ["", "-wal"] {
        let file = reference.join(format!("{DATABASE}{suffix}"));
        if file.is_file() {
            copy_file(&file, &work.join(format!("{DATABASE}{suffix}")))?;
        }
    }
    // Base copiée, mise au propre en un seul fichier.
    let clean = work.join("propre").join(DATABASE);
    std::fs::create_dir_all(clean.parent().expect("dossier"))?;
    let files: Vec<String> = {
        let conn = Connection::open(work.join(DATABASE)).context(t!("Opening the received database"))?;
        let check: String = conn
            .query_row("PRAGMA integrity_check", [], |row| row.get(0))
            .context(t!("Could not check the database"))?;
        report.base_saine = check == "ok";
        report.documents = database_info(&conn)?.documents;
        conn.execute("VACUUM INTO ?1", [clean.to_string_lossy().to_string()])
            .context(t!("Could not copy the received database"))?;
        let mut files: Vec<String> = conn
            .prepare("SELECT image FROM pages")?
            .query_map([], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        files.extend(
            conn.prepare("SELECT source_pdf FROM documents WHERE source_pdf<>''")?
                .query_map([], |row| row.get::<_, String>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()?,
        );
        files
    };
    // Présence des pages sur la référence.
    let present = list_files(&reference.join(PAGES))?;
    report.fichiers_controles = files.len();
    let missing: Vec<&String> = files
        .iter()
        .filter(|file| !present.contains_key(&PathBuf::from(file.as_str())))
        .collect();
    report.nombre_manquants = missing.len();
    report.manquants = missing.iter().take(10).map(|file| (*file).clone()).collect();
    // Zip daté.
    let name = backup_name(&stamp());
    let archive = work.join(&name);
    {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive)?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        for (inside, path) in [
            (DATABASE, clean.clone()),
            (PREFERENCES, reference.join(PREFERENCES)),
            (MARKER, reference.join(MARKER)),
        ] {
            if path.is_file() {
                zip.start_file(inside, options)?;
                let mut file = std::fs::File::open(&path)?;
                std::io::copy(&mut file, &mut zip)?;
            }
        }
        zip.finish()?.flush()?;
    }
    let folder = reference.join(BACKUPS);
    copy_file(&archive, &folder.join(&name))?;
    report.fichier = name;
    report.taille = std::fs::metadata(folder.join(&report.fichier)).map(|m| m.len()).unwrap_or(0);
    // Rotation.
    let names: Vec<String> = std::fs::read_dir(&folder)?
        .filter_map(|entry| entry.ok().map(|e| e.file_name().to_string_lossy().into_owned()))
        .collect();
    for old in backups_to_remove(&names, keep as usize) {
        if std::fs::remove_file(folder.join(&old)).is_ok() {
            report.retirees += 1;
        }
    }
    Ok(())
}

/// Retient le résultat d'une sauvegarde dans les réglages de ce PC.
fn record_backup(settings_path: &Path, report: &BackupReport) {
    let mut settings = Settings::load(settings_path);
    settings.sauvegarde.dernier = Some(report.clone());
    let _ = settings.save(settings_path);
}

/// Active ou non les sauvegardes et choisit leur nombre.
pub fn configure_backups(settings_path: &Path, active: bool, keep: u32) -> Result<()> {
    let mut settings = Settings::load(settings_path);
    settings.sauvegarde.active = active;
    settings.sauvegarde.garder = keep.clamp(1, 100);
    settings.save(settings_path)
}

// ---------------------------------------------------------------------------
// Fil de synchronisation en arrière-plan
// ---------------------------------------------------------------------------

/// État affiché dans Papier.
#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    /// Aucun lieu de référence configuré.
    Off,
    Checking,
    UpToDate { le: Option<String> },
    /// Modifications locales en attente d'envoi (référence joignable).
    Pending,
    Sending(Progress),
    /// Référence injoignable ; `pending` : des modifications attendent.
    Offline { pending: bool },
    /// Référence plus récente : récupération au redémarrage.
    NewerOnReference,
    NeedsConfirmation { local: i64, remote: i64 },
    Foreign,
    Unrecognized,
    /// Le NAS répond mais refuse la connexion mémorisée (explication).
    Refused(String),
    Error(String),
    /// Dernier envoi terminé (ou impossible) : Papier peut se fermer.
    Finished,
    /// Sauvegarde datée et contrôle de la référence en cours.
    BackingUp,
    /// Sauvegarde terminée (message ponctuel, suivi de l'état habituel).
    BackupDone(BackupReport),
    /// Envois du téléphone à importer (message ponctuel, voir `reception`).
    PhoneSends(Vec<crate::reception::Send>),
}

impl Status {
    /// Texte court pour l'en-tête et les Préférences.
    pub fn text(&self) -> String {
        match self {
            Status::Off => t!("No reference location").into(),
            Status::Checking => t!("Checking the reference…").into(),
            Status::UpToDate { le } => match le.as_deref().and_then(parse_time) {
                Some(time) => t!(
                    "Synchronized ({time})",
                    time = time.with_timezone(&chrono::Local).format(t!("%m/%d %H:%M"))
                ),
                None => t!("Synchronized").into(),
            },
            Status::Pending => t!("Changes to send…").into(),
            Status::Sending(state) if state.total() > 0 => t!(
                "Sending to the reference: {done}/{total} files ({detail})",
                done = state.done,
                total = state.total(),
                detail = state.detail()
            ),
            Status::Sending(_) => t!("Sending to the reference…").into(),
            Status::Offline { pending: true } => t!("Reference offline · changes waiting").into(),
            Status::Offline { pending: false } => t!("Reference offline").into(),
            Status::NewerOnReference => t!("The reference is more recent").into(),
            Status::NeedsConfirmation { local, remote } => t!(
                "Sending paused: {local} document(s) here against {remote} on the reference",
                local = local,
                remote = remote
            ),
            Status::Foreign => t!("The reference contains another database").into(),
            Status::Unrecognized => t!("Reference folder not recognized").into(),
            Status::Refused(_) => t!("Connection to the NAS refused").into(),
            Status::Error(error) => t!("Synchronization failed: {error}", error = error),
            Status::Finished => t!("Synchronization finished").into(),
            Status::BackingUp => t!("Backing up the reference…").into(),
            Status::BackupDone(report) => report.text(),
            Status::PhoneSends(_) => String::new(),
        }
    }

    /// Même texte pour la sauvegarde sur NAS (qui n'est pas la référence).
    pub fn nas_text(&self) -> String {
        match self {
            Status::Off => t!("No backup on a NAS").into(),
            Status::Checking => t!("Connecting to the NAS…").into(),
            Status::Sending(state) if state.total() > 0 => t!(
                "Sending to the NAS: {done}/{total} files ({detail})",
                done = state.done,
                total = state.total(),
                detail = state.detail()
            ),
            Status::Sending(_) => t!("Sending to the NAS…").into(),
            Status::Offline { pending: true } => t!("NAS offline · changes waiting").into(),
            Status::Offline { pending: false } => t!("NAS offline").into(),
            Status::NewerOnReference => t!("The copy on the NAS is more recent").into(),
            Status::NeedsConfirmation { local, remote } => t!(
                "Sending paused: {local} document(s) here against {remote} on the NAS",
                local = local,
                remote = remote
            ),
            Status::Foreign => t!("The NAS folder contains another database").into(),
            Status::Unrecognized => t!("NAS folder not recognized").into(),
            Status::BackingUp => t!("Dated backup on the NAS…").into(),
            _ => self.text(),
        }
    }
}

pub enum Command {
    /// Synchroniser tout de suite.
    Now,
    /// Envoyer malgré l'avertissement « beaucoup moins de documents ».
    ForcePush,
    /// Le réglage a changé (nouveau dossier ou désactivation).
    Reload,
    /// Papier se ferme : dernier envoi, retrait du témoin, puis `Status::Finished`.
    Finish,
    /// Sauvegarde datée et contrôle tout de suite (après synchronisation).
    BackupNow,
    Stop,
}

/// Intervalle entre deux vérifications.
pub const INTERVAL: Duration = Duration::from_secs(30);
/// Des modifications qui continuent d'arriver sont tout de même envoyées
/// au bout de ce délai.
const MAX_DELAY: Duration = Duration::from_secs(5 * 60);

pub struct Worker {
    pub commands: Sender<Command>,
    pub statuses: Receiver<Status>,
    /// Papier est aussi ouvert sur cet autre PC (témoin actif).
    pub elsewhere: Arc<Mutex<Option<Presence>>>,
}

/// Lance le fil de synchronisation de la base `root`. `notify` réveille
/// l'interface à chaque nouvel état.
pub fn start(root: PathBuf, settings_path: PathBuf, notify: impl Fn() + Send + 'static) -> Worker {
    let (commands, command_rx) = std::sync::mpsc::channel();
    let (status_tx, statuses) = std::sync::mpsc::channel();
    let elsewhere = Arc::new(Mutex::new(None));
    let shared = elsewhere.clone();
    std::thread::spawn(move || run(root, settings_path, command_rx, status_tx, shared, notify));
    Worker { commands, statuses, elsewhere }
}

fn run(
    root: PathBuf,
    settings_path: PathBuf,
    commands: Receiver<Command>,
    status: Sender<Status>,
    elsewhere: Arc<Mutex<Option<Presence>>>,
    notify: impl Fn(),
) {
    let send = |value: Status| {
        let _ = status.send(value);
        notify();
    };
    let since = now_text();
    let mut finishing = false;
    // Dernière référence où ce PC a posé son témoin (à retirer à la fin).
    let mut present_on: Option<PathBuf> = None;
    // Compteur local vu à la vérification précédente, et début de l'attente.
    let mut last_seen: Option<i64> = None;
    let mut pending_since: Option<Instant> = None;
    let mut force = false;
    let mut immediate = true;
    let mut first = true;
    let mut backup_requested = false;
    loop {
        let settings = Settings::load(&settings_path);
        // Lieu de référence retiré ou changé : le témoin laissé sur l'ancien est retiré.
        if let Some(old) = present_on.as_ref().filter(|old| settings.dossier.as_ref() != Some(*old)) {
            release_presence(old);
            present_on = None;
        }
        match settings.dossier.clone() {
            None => send(Status::Off),
            Some(reference) => 'access: {
                // NAS : connexion mémorisée. Un refus n'est pas retenté tout seul,
                // seulement quand l'utilisateur le demande.
                if settings.connexion.is_some() {
                    if immediate && !finishing && !first {
                        nas::retry();
                    }
                    match settings.open_access() {
                        nas::Access::Ready if reference.is_dir() => {}
                        nas::Access::Ready => {
                            send(Status::Error(t!("the folder {folder} no longer exists on the NAS", folder = nas::display(&reference))));
                            break 'access;
                        }
                        nas::Access::Unreachable => {
                            send(Status::Offline { pending: pending_changes(&root, settings.etat.as_ref()) });
                            break 'access;
                        }
                        nas::Access::Refused(message) => {
                            send(Status::Refused(message));
                            break 'access;
                        }
                    }
                }
                let inspection = inspect(&root, &reference, settings.etat.as_ref());
                match inspection {
                    Err(error) => send(Status::Error(format!("{error:#}"))),
                    Ok(inspection) => {
                        let counter = inspection.local.compteur;
                        let stable = last_seen == Some(counter);
                        last_seen = Some(counter);
                        let plan = match inspection.plan {
                            Plan::PushNeedsConfirmation { .. } if force => Plan::Push { conflict: true },
                            plan => plan,
                        };
                        if !matches!(plan, Plan::Unreachable { .. } | Plan::Foreign | Plan::Unrecognized) {
                            let other = refresh_presence(&reference, &since);
                            if other.is_none() {
                                present_on = Some(reference.clone());
                            }
                            if let Ok(mut shared) = elsewhere.lock() {
                                *shared = other;
                            }
                        }
                        match plan {
                            Plan::Unreachable { pending } => send(Status::Offline { pending }),
                            Plan::UpToDate => {
                                pending_since = None;
                                let known = settings.etat.as_ref().is_some_and(|state| {
                                    state.bibliotheque == inspection.local.bibliotheque
                                        && state.compteur == inspection.local.compteur
                                });
                                if !known {
                                    let _ = adopt(&root, &reference, &settings_path, &inspection.local);
                                }
                                if !finishing {
                                    backup_if_due(&reference, &settings_path, &mut backup_requested, &send);
                                }
                                announce_phone_sends(&reference, finishing, &elsewhere, &send);
                                let le = Settings::load(&settings_path).etat.map(|s| s.le);
                                send(Status::UpToDate { le })
                            }
                            Plan::Initialize | Plan::Push { .. } => {
                                let waited = pending_since.get_or_insert_with(Instant::now).elapsed();
                                // Envoi quand les modifications se sont calmées (une
                                // vérification sans changement), sur demande, ou au
                                // plus tard après MAX_DELAY.
                                let go = immediate || stable || waited > MAX_DELAY
                                    || matches!(plan, Plan::Initialize);
                                if go {
                                    let conflict = matches!(plan, Plan::Push { conflict: true });
                                    send(Status::Sending(Progress::default()));
                                    let mut last_report = Instant::now();
                                    let mut last_presence = Instant::now();
                                    let result = push(&root, &reference, &settings_path, conflict, &mut |state| {
                                        if last_presence.elapsed() > PRESENCE_REFRESH {
                                            last_presence = Instant::now();
                                            let _ = refresh_presence(&reference, &since);
                                        }
                                        if last_report.elapsed() > Duration::from_millis(500) || state.done == state.total() {
                                            last_report = Instant::now();
                                            let _ = status.send(Status::Sending(state));
                                            notify();
                                        }
                                    });
                                    match result {
                                        Ok(_) => {
                                            pending_since = None;
                                            force = false;
                                            if !finishing {
                                                backup_if_due(&reference, &settings_path, &mut backup_requested, &send);
                                            }
                                            announce_phone_sends(&reference, finishing, &elsewhere, &send);
                                            let le = Settings::load(&settings_path).etat.map(|s| s.le);
                                            send(Status::UpToDate { le });
                                        }
                                        Err(error) => {
                                            if reference.is_dir() {
                                                send(Status::Error(format!("{error:#}")))
                                            } else {
                                                send(Status::Offline { pending: true })
                                            }
                                        }
                                    }
                                } else {
                                    send(Status::Pending);
                                }
                            }
                            Plan::PushNeedsConfirmation { local, remote } => {
                                send(Status::NeedsConfirmation { local, remote })
                            }
                            Plan::Pull { .. } => send(Status::NewerOnReference),
                            Plan::Foreign => send(Status::Foreign),
                            Plan::Unrecognized => send(Status::Unrecognized),
                        }
                    }
                }
            }
        }
        immediate = false;
        first = false;
        if finishing {
            if let Some(reference) = present_on.take() {
                release_presence(&reference);
            }
            send(Status::Finished);
            return;
        }
        match commands.recv_timeout(INTERVAL) {
            Ok(Command::Now) | Ok(Command::Reload) => {
                immediate = true;
                send(Status::Checking);
            }
            Ok(Command::BackupNow) => {
                immediate = true;
                backup_requested = true;
                send(Status::Checking);
            }
            Ok(Command::ForcePush) => {
                immediate = true;
                force = true;
                send(Status::Checking);
            }
            Ok(Command::Finish) => {
                immediate = true;
                finishing = true;
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => {
                if let Some(reference) = present_on.take() {
                    release_presence(&reference);
                }
                return;
            }
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Signale les envois du téléphone, une fois la base et sa copie identiques.
/// Papier ouvert sur un autre PC : c'est lui qui les importera.
fn announce_phone_sends(reference: &Path, finishing: bool, elsewhere: &Mutex<Option<Presence>>, send: &dyn Fn(Status)) {
    if finishing || elsewhere.lock().is_ok_and(|other| other.is_some()) {
        return;
    }
    let sends = crate::reception::waiting(reference);
    if !sends.is_empty() {
        send(Status::PhoneSends(sends));
    }
}

/// Sauvegarde datée si elle est due (une par jour) ou demandée, juste après
/// une synchronisation réussie : la référence est alors identique à la base locale.
fn backup_if_due(reference: &Path, settings_path: &Path, requested: &mut bool, send: &dyn Fn(Status)) {
    let current = Settings::load(settings_path);
    if *requested || (current.sauvegarde.active && backup_due(&current.sauvegarde, Utc::now())) {
        *requested = false;
        send(Status::BackingUp);
        let report = backup(reference, current.sauvegarde.garder);
        record_backup(settings_path, &report);
        send(Status::BackupDone(report));
    }
}

/// Enregistre `reference` comme lieu de référence (`None` : désactivé) et crée
/// le dossier. Un nouveau dossier efface l'état mémorisé.
pub fn configure(settings_path: &Path, reference: Option<&Path>) -> Result<()> {
    configure_with(settings_path, reference, None)
}

/// Comme [`configure`], avec la connexion au NAS à mémoriser. Une connexion qui
/// ne sert plus est oubliée (mot de passe compris).
pub fn configure_with(settings_path: &Path, reference: Option<&Path>, connection: Option<&nas::Connection>) -> Result<()> {
    if let Some(folder) = reference {
        std::fs::create_dir_all(folder)
            .with_context(|| t!("Could not create {folder}", folder = folder.display()))?;
    }
    let mut settings = Settings::load(settings_path);
    if settings.dossier.as_deref() != reference {
        // Même dossier sous une autre adresse (nom du NAS, puis son IP) : le
        // jeton du dernier envoi le prouve, l'état reste valable.
        let same_place = reference.and_then(read_marker).is_some_and(|marker| {
            settings.etat.as_ref().is_some_and(|state| state.jeton == marker.jeton)
        });
        if !same_place {
            settings.etat = None;
            settings.sauvegarde.dernier = None;
        }
    }
    let old = std::mem::replace(&mut settings.connexion, connection.cloned());
    settings.dossier = reference.map(Path::to_path_buf);
    settings.save(settings_path)?;
    if let Some(old) = old {
        let replaced = connection.is_some_and(|new| new.partage.eq_ignore_ascii_case(&old.partage));
        if !replaced {
            nas::forget(&old);
        }
    }
    Ok(())
}

/// Connecte Papier au NAS avec ce que l'utilisateur a saisi, choisit le dossier
/// et mémorise le tout. Peut durer : à appeler hors du fil de l'interface.
/// `password` vide : garder le mot de passe déjà mémorisé.
pub fn connect_nas(root: &Path, address: &str, folder: &str, user: &str, password: &str) -> Result<(PathBuf, nas::Connection)> {
    let (partage, chosen) = nas::parse_location(address, folder)?;
    let connection = nas::Connection { partage, utilisateur: user.trim().to_string() };
    let password = nas::try_connection(&connection, password)?;
    let target = nas_target(root, &chosen, &Settings::load(&settings_file()))?;
    nas::remember(&connection, &password)?;
    configure_with(&nas_settings_file(), Some(&target), Some(&connection))?;
    Ok((target, connection))
}

/// Dossier à utiliser sur le NAS. Une copie d'une autre base est acceptée : rien
/// n'y est envoyé, mais on peut la récupérer (nouveau PC, réinstallation).
fn nas_target(root: &Path, chosen: &Path, reference: &Settings) -> Result<PathBuf> {
    let known = [chosen.to_path_buf(), chosen.join(SUBFOLDER)]
        .into_iter()
        .find_map(|folder| read_marker(&folder).map(|marker| (folder, marker)));
    let Some((folder, marker)) = known else {
        return reference_target(root, chosen, &local_identity(root)?);
    };
    // Chaque envoi a son jeton : le même des deux côtés désigne le même dossier.
    let is_reference = reference.dossier.is_some()
        && reference.etat.as_ref().is_some_and(|state| state.jeton == marker.jeton);
    if is_reference {
        bail!(t!("This folder is already the reference location. Choose another folder, or stop using it as the reference location first."));
    }
    Ok(folder)
}

/// Les deux côtés sont identiques mais ce PC ne le savait pas (première
/// liaison, réglages perdus) : on retient l'état actuel.
fn adopt(root: &Path, reference: &Path, settings_path: &Path, local: &DatabaseInfo) -> Result<()> {
    let marker = read_marker(reference).context(t!("Reference marker missing"))?;
    record_state(settings_path, reference, local, &marker.jeton, root)
}

/// Lecture rapide de l'identité de la base locale (pour le choix du dossier).
pub fn local_identity(root: &Path) -> Result<String> {
    Ok(read_database_info(&root.join(DATABASE))?.bibliotheque)
}

/// `true` si une récupération est utile au démarrage (diagnostic sans écriture).
pub fn reference_is_newer(root: &Path, settings_path: &Path) -> bool {
    let settings = Settings::load(settings_path);
    let Some(reference) = settings.dossier else { return false };
    inspect(root, &reference, settings.etat.as_ref())
        .map(|inspection| matches!(inspection.plan, Plan::Pull { .. }))
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Base minimale avec les tables suivies.
    fn library(root: &Path) -> Connection {
        std::fs::create_dir_all(root.join(PAGES)).unwrap();
        let conn = Connection::open(root.join(DATABASE)).unwrap();
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS documents(id TEXT PRIMARY KEY, title TEXT);
            CREATE TABLE IF NOT EXISTS pages(id TEXT PRIMARY KEY, image TEXT);
            CREATE TABLE IF NOT EXISTS tags(id TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS document_tags(document_id TEXT, tag_id TEXT);
            CREATE TABLE IF NOT EXISTS watched_imports(path TEXT PRIMARY KEY);
            CREATE TABLE IF NOT EXISTS paperwork_imports(source TEXT PRIMARY KEY);",
        )
        .unwrap();
        prepare_database(&conn).unwrap();
        conn
    }

    fn add_document(root: &Path, conn: &Connection, id: &str) {
        conn.execute("INSERT INTO documents VALUES(?1,?1)", [id]).unwrap();
        std::fs::create_dir_all(root.join(PAGES).join(id)).unwrap();
        std::fs::write(root.join(PAGES).join(id).join("p.png"), id.as_bytes()).unwrap();
    }

    fn titles(path: &Path) -> Vec<String> {
        let conn = Connection::open(path).unwrap();
        let mut statement = conn.prepare("SELECT id FROM documents ORDER BY id").unwrap();
        statement.query_map([], |row| row.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    fn plan(root: &Path, reference: &Path, settings: &Path) -> Plan {
        let settings = Settings::load(settings);
        inspect(root, reference, settings.etat.as_ref()).unwrap().plan
    }

    #[test]
    fn dated_backup_checks_the_reference() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("local");
        let reference = dir.path().join("ref");
        std::fs::create_dir_all(&reference).unwrap();
        let settings_path = dir.path().join("reference.json");
        let conn = library(&root);
        add_document(&root, &conn, "a");
        conn.execute_batch("ALTER TABLE documents ADD COLUMN source_pdf TEXT NOT NULL DEFAULT '';").unwrap();
        conn.execute("INSERT INTO pages VALUES('pa','a/p.png')", []).unwrap();
        drop(conn);
        push(&root, &reference, &settings_path, false, &mut |_| {}).unwrap();
        let report = backup(&reference, 10);
        assert!(report.healthy(), "{report:?}");
        assert_eq!(report.documents, 1);
        assert_eq!(report.fichiers_controles, 1);
        let archive = reference.join(BACKUPS).join(&report.fichier);
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&archive).unwrap()).unwrap();
        assert!(zip.by_name(DATABASE).is_ok());
        assert!(zip.by_name(MARKER).is_ok());
        // Page disparue de la référence : signalée.
        std::fs::remove_file(reference.join(PAGES).join("a").join("p.png")).unwrap();
        std::thread::sleep(Duration::from_millis(1100)); // nom daté à la seconde
        let report = backup(&reference, 10);
        assert!(!report.healthy());
        assert_eq!(report.nombre_manquants, 1);
        assert_eq!(report.manquants, vec!["a/p.png".to_string()]);
        assert!(report.text().contains('1'));
        // Référence injoignable : l'échec est retenu, avec un nouvel essai dans une heure.
        let failed = backup(&dir.path().join("absent"), 10);
        assert!(failed.erreur.is_some());
        let mut settings = BackupSettings { dernier: Some(failed), ..Default::default() };
        assert!(!backup_due(&settings, Utc::now()));
        assert!(backup_due(&settings, Utc::now() + chrono::Duration::minutes(61)));
        settings.dernier.as_mut().unwrap().erreur = None;
        assert!(!backup_due(&settings, Utc::now() + chrono::Duration::hours(23)));
        assert!(backup_due(&settings, Utc::now() + chrono::Duration::hours(24)));
        assert!(backup_due(&BackupSettings::default(), Utc::now()));
    }

    #[test]
    fn backup_rotation_keeps_recent_and_monthly() {
        let mut names: Vec<String> = Vec::new();
        // Une sauvegarde par jour du 1er octobre au 10 décembre 2026.
        let mut day = chrono::NaiveDate::from_ymd_opt(2026, 10, 1).unwrap();
        while day <= chrono::NaiveDate::from_ymd_opt(2026, 12, 10).unwrap() {
            names.push(format!("papier-{}_083000.zip", day.format("%Y-%m-%d")));
            day = day.succ_opt().unwrap();
        }
        names.push("notes.txt".into());
        let removed = backups_to_remove(&names, 5);
        let kept: Vec<&String> = names.iter().filter(|n| !removed.contains(n)).collect();
        // 5 récentes (6 → 10 décembre), fin octobre et fin novembre, et l'autre fichier.
        assert_eq!(kept.len(), 8, "{kept:?}");
        assert!(kept.contains(&&"papier-2026-10-31_083000.zip".to_string()));
        assert!(kept.contains(&&"papier-2026-11-30_083000.zip".to_string()));
        assert!(kept.contains(&&"papier-2026-12-06_083000.zip".to_string()));
        assert!(!kept.contains(&&"papier-2026-12-05_083000.zip".to_string()));
        assert!(!removed.contains(&"notes.txt".to_string()));
        // Réglages d'une version précédente : sauvegardes actives par défaut.
        let old: Settings = serde_json::from_str(r#"{"dossier":null}"#).unwrap();
        assert!(old.sauvegarde.active);
        assert_eq!(old.sauvegarde.garder, DEFAULT_BACKUP_KEEP);
    }

    #[test]
    fn counter_follows_every_change() {
        let dir = tempfile::tempdir().unwrap();
        let conn = library(dir.path());
        let before = database_info(&conn).unwrap();
        add_document(dir.path(), &conn, "a");
        conn.execute("UPDATE documents SET title='x'", []).unwrap();
        conn.execute("DELETE FROM documents", []).unwrap();
        let after = database_info(&conn).unwrap();
        assert_eq!(after.compteur, before.compteur + 3);
        assert_eq!(after.bibliotheque, before.bibliotheque);
        // Réouverture : l'identité ne change pas.
        prepare_database(&conn).unwrap();
        assert_eq!(database_info(&conn).unwrap().bibliotheque, before.bibliotheque);
    }

    #[test]
    fn full_cycle_offline_push_pull_and_conflicts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("local");
        let reference = dir.path().join("nas").join("Papier");
        let settings_path = dir.path().join("reference.json");
        let conn = library(&root);
        add_document(&root, &conn, "a");
        Settings { dossier: Some(reference.clone()), etat: None, ..Default::default() }.save(&settings_path).unwrap();

        // Référence absente (NAS hors ligne) : rien ne se passe.
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Unreachable { pending: true });

        // Dossier présent et vide : premier envoi.
        std::fs::create_dir_all(&reference).unwrap();
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Initialize);
        let report = push(&root, &reference, &settings_path, false, &mut |_| {}).unwrap();
        assert_eq!(report.pages.copied, 1);
        assert_eq!(titles(&reference.join(DATABASE)), ["a"]);
        assert!(reference.join(PAGES).join("a").join("p.png").is_file());
        assert!(!reference.join(LOCK).exists());
        assert_eq!(plan(&root, &reference, &settings_path), Plan::UpToDate);

        // Travail hors ligne : ajout de b, suppression de a.
        add_document(&root, &conn, "b");
        conn.execute("DELETE FROM documents WHERE id='a'", []).unwrap();
        std::fs::remove_dir_all(root.join(PAGES).join("a")).unwrap();
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Push { conflict: false });
        let mut seen = Vec::new();
        let report = push(&root, &reference, &settings_path, false, &mut |state| seen.push(state)).unwrap();
        assert_eq!(report.pages, MirrorReport { copied: 1, trashed: 1 });
        assert_eq!(seen.last(), Some(&Progress { done: 2, copy: 1, trash: 1 }));
        assert_eq!(seen[0].detail(), "1 à copier · 1 à mettre à la corbeille");
        assert_eq!(titles(&reference.join(DATABASE)), ["b"]);
        // La page retirée est dans la corbeille de la référence, pas effacée.
        let trash: Vec<_> = std::fs::read_dir(reference.join("_corbeille")).unwrap().collect();
        assert_eq!(trash.len(), 1);
        assert!(!reference.join(PAGES).join("a").exists());
        assert_eq!(plan(&root, &reference, &settings_path), Plan::UpToDate);
        // Vider la corbeille ne touche ni aux pages ni à la base.
        assert_eq!(trash_contents(&reference).unwrap().0, 1);
        assert_eq!(empty_trash(&reference).unwrap().0, 1);
        assert!(!reference.join(TRASH).exists());
        assert_eq!(trash_contents(&reference).unwrap(), (0, 0));
        assert!(reference.join(PAGES).join("b").join("p.png").is_file());
        assert!(!reference.join(LOCK).exists());
        assert_eq!(plan(&root, &reference, &settings_path), Plan::UpToDate);

        // La référence change ailleurs (plus récente) : récupération.
        std::thread::sleep(Duration::from_millis(20));
        {
            let remote = Connection::open(reference.join(DATABASE)).unwrap();
            remote.execute("INSERT INTO documents VALUES('c','c')", []).unwrap();
        }
        std::fs::create_dir_all(reference.join(PAGES).join("c")).unwrap();
        std::fs::write(reference.join(PAGES).join("c").join("p.png"), b"c").unwrap();
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Pull { conflict: false });
        drop(conn);
        let report = pull(&root, &reference, &settings_path, false, &mut |_| {}).unwrap();
        assert!(report.kept.is_some());
        assert_eq!(titles(&root.join(DATABASE)), ["b", "c"]);
        assert!(root.join(PAGES).join("c").join("p.png").is_file());
        assert_eq!(plan(&root, &reference, &settings_path), Plan::UpToDate);

        // Conflit : les deux changent, la locale est la plus récente → envoi,
        // l'ancienne référence est conservée dans _conflits.
        {
            let remote = Connection::open(reference.join(DATABASE)).unwrap();
            remote.execute("INSERT INTO documents VALUES('d','d')", []).unwrap();
        }
        std::thread::sleep(Duration::from_millis(20));
        let conn = Connection::open(root.join(DATABASE)).unwrap();
        conn.execute("INSERT INTO documents VALUES('e','e')", []).unwrap();
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Push { conflict: true });
        let report = push(&root, &reference, &settings_path, true, &mut |_| {}).unwrap();
        let kept = report.kept.unwrap();
        assert_eq!(titles(&kept.join(DATABASE)), ["b", "c", "d"]);
        assert_eq!(titles(&reference.join(DATABASE)), ["b", "c", "e"]);

        // Conflit inverse : la référence est la plus récente → récupération.
        conn.execute("INSERT INTO documents VALUES('f','f')", []).unwrap();
        std::thread::sleep(Duration::from_millis(20));
        {
            let remote = Connection::open(reference.join(DATABASE)).unwrap();
            remote.execute("INSERT INTO documents VALUES('g','g')", []).unwrap();
        }
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Pull { conflict: true });
    }

    #[test]
    fn other_library_and_suspicious_push_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("local");
        let reference = dir.path().join("nas");
        let settings_path = dir.path().join("reference.json");
        let conn = library(&root);
        for i in 0..12 {
            add_document(&root, &conn, &format!("doc{i:02}"));
        }
        std::fs::create_dir_all(&reference).unwrap();
        push(&root, &reference, &settings_path, false, &mut |_| {}).unwrap();

        // Une base neuve (autre identité) ne remplace jamais la référence.
        let other = dir.path().join("autre");
        let other_conn = library(&other);
        add_document(&other, &other_conn, "x");
        assert_eq!(plan(&other, &reference, &settings_path), Plan::Foreign);
        assert!(push(&other, &reference, &settings_path, false, &mut |_| {}).is_err());
        assert!(reference_target(&other, &reference, &local_identity(&other).unwrap()).is_err());
        assert_eq!(
            reference_target(&root, &reference, &local_identity(&root).unwrap()).unwrap(),
            reference
        );
        // … mais on peut volontairement la remplacer par la référence.
        drop(other_conn);
        pull(&other, &reference, &settings_path, true, &mut |_| {}).unwrap();
        assert_eq!(titles(&other.join(DATABASE)).len(), 12);

        // Beaucoup moins de documents en local : envoi suspendu.
        conn.execute("DELETE FROM documents WHERE id > 'doc02'", []).unwrap();
        assert!(matches!(
            plan(&root, &reference, &settings_path),
            Plan::PushNeedsConfirmation { local: 3, remote: 12 }
        ));
    }

    fn write_presence(reference: &Path, presence: &Presence) {
        std::fs::write(reference.join(PRESENCE), serde_json::to_string(presence).unwrap()).unwrap();
    }

    #[test]
    fn presence_of_another_computer() {
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path();
        assert!(presence_elsewhere(reference).is_none());

        // Papier ouvert sur un autre PC : signalé, jamais écrasé ni retiré par ce PC.
        let other = Presence { poste: "AUTRE-PC".into(), depuis: now_text(), vu_le: now_text() };
        write_presence(reference, &other);
        assert_eq!(presence_elsewhere(reference), Some(other.clone()));
        assert_eq!(refresh_presence(reference, &now_text()), Some(other.clone()));
        release_presence(reference);
        assert_eq!(read_presence(reference), Some(other.clone()));

        // Témoin abandonné (plus rafraîchi) : ignoré et remplacé.
        let old = (Utc::now() - chrono::Duration::minutes(10)).to_rfc3339();
        write_presence(reference, &Presence { vu_le: old, ..other.clone() });
        assert!(presence_elsewhere(reference).is_none());
        assert!(refresh_presence(reference, &now_text()).is_none());
        assert!(read_presence(reference).unwrap().is_mine());
        release_presence(reference);
        assert!(read_presence(reference).is_none());

        // « Ouvrir quand même » : ce PC prend la place de l'autre.
        write_presence(reference, &other);
        claim_presence(reference).unwrap();
        assert!(presence_elsewhere(reference).is_none());
        assert!(read_presence(reference).unwrap().is_mine());
    }

    #[test]
    fn second_computer_takes_newer_reference_at_startup() {
        let dir = tempfile::tempdir().unwrap();
        let reference = dir.path().join("nas");
        std::fs::create_dir_all(&reference).unwrap();
        // PC fixe : envoie sa base.
        let fixe = dir.path().join("fixe");
        let fixe_settings = dir.path().join("fixe.json");
        let conn = library(&fixe);
        add_document(&fixe, &conn, "a");
        Settings { dossier: Some(reference.clone()), etat: None, ..Default::default() }.save(&fixe_settings).unwrap();
        push(&fixe, &reference, &fixe_settings, false, &mut |_| {}).unwrap();
        // Portable : installé depuis la référence.
        let portable = dir.path().join("portable");
        let portable_settings = dir.path().join("portable.json");
        Settings { dossier: Some(reference.clone()), etat: None, ..Default::default() }.save(&portable_settings).unwrap();
        pull(&portable, &reference, &portable_settings, true, &mut |_| {}).unwrap();
        let check = startup_check(&portable, &portable_settings).unwrap();
        assert_eq!(check.pull, None);

        // Le fixe travaille puis envoie : à l'ouverture, le portable récupère.
        add_document(&fixe, &conn, "b");
        push(&fixe, &reference, &fixe_settings, false, &mut |_| {}).unwrap();
        let check = startup_check(&portable, &portable_settings).unwrap();
        assert_eq!(check.pull, Some(false));
        pull(&portable, &reference, &portable_settings, false, &mut |_| {}).unwrap();
        assert_eq!(titles(&portable.join(DATABASE)), ["a", "b"]);
        assert_eq!(startup_check(&portable, &portable_settings).unwrap().pull, None);
        // Et le fixe, lui, est à jour.
        assert_eq!(startup_check(&fixe, &fixe_settings).unwrap().pull, None);

        // Référence injoignable : rien à faire avant l'ouverture.
        Settings { dossier: Some(dir.path().join("absent")), etat: None, ..Default::default() }.save(&portable_settings).unwrap();
        assert!(startup_check(&portable, &portable_settings).is_none());
    }

    #[test]
    fn chosen_folder_rules() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("local");
        std::fs::create_dir_all(&root).unwrap();
        let busy = dir.path().join("nas");
        std::fs::create_dir_all(&busy).unwrap();
        std::fs::write(busy.join("autre.txt"), "x").unwrap();
        assert_eq!(reference_target(&root, &busy, "id").unwrap(), busy.join(SUBFOLDER));
        let empty = dir.path().join("vide");
        assert_eq!(reference_target(&root, &empty, "id").unwrap(), empty);
        assert!(reference_target(&root, &root.join("x"), "id").is_err());
    }

    #[test]
    fn nas_copy_beside_the_reference() {
        let temporary = tempfile::tempdir().unwrap();
        let root = temporary.path().join("local");
        let disk = temporary.path().join("disque");
        let share = temporary.path().join("partage");
        std::fs::create_dir_all(&share).unwrap();
        std::fs::write(share.join("autre.txt"), "x").unwrap();
        let conn = library(&root);
        add_document(&root, &conn, "a");
        let (disk_settings, nas_settings) = (temporary.path().join("reference.json"), temporary.path().join("nas.json"));
        configure(&disk_settings, Some(&disk)).unwrap();
        push(&root, &disk, &disk_settings, false, &mut |_| {}).unwrap();

        // Le disque de référence est refusé ; un partage déjà utilisé reçoit un sous-dossier.
        let reference = Settings::load(&disk_settings);
        assert!(nas_target(&root, &disk, &reference).is_err());
        let target = nas_target(&root, &share, &reference).unwrap();
        assert_eq!(target, share.join(SUBFOLDER));

        // Deux copies indépendantes, chacune avec son état.
        let connection = nas::Connection { partage: "\\\\nas\\essai".into(), utilisateur: "yves".into() };
        configure_with(&nas_settings, Some(&target), Some(&connection)).unwrap();
        push(&root, &target, &nas_settings, false, &mut |_| {}).unwrap();
        assert_eq!(plan(&root, &disk, &disk_settings), Plan::UpToDate);
        assert_eq!(plan(&root, &target, &nas_settings), Plan::UpToDate);
        add_document(&root, &conn, "b");
        push(&root, &disk, &disk_settings, false, &mut |_| {}).unwrap();
        assert_eq!(plan(&root, &target, &nas_settings), Plan::Push { conflict: false });
        assert!(pending_changes(&root, Settings::load(&nas_settings).etat.as_ref()));
        push(&root, &target, &nas_settings, false, &mut |_| {}).unwrap();

        // Même dossier sous une autre adresse : l'état est gardé.
        let moved = share.join("..").join("partage").join(SUBFOLDER);
        configure_with(&nas_settings, Some(&moved), Some(&connection)).unwrap();
        assert!(Settings::load(&nas_settings).etat.is_some());

        // Rien de secret dans les réglages ; l'arrêt oublie la connexion.
        let text = std::fs::read_to_string(&nas_settings).unwrap();
        assert!(text.contains("yves") && !text.contains("passe"));
        configure(&nas_settings, None).unwrap();
        assert_eq!(Settings::load(&nas_settings).connexion, None);
        assert_eq!(Settings::load(&disk_settings).dossier, Some(disk));

        // Copie d'une autre base sur le NAS : acceptée, mais rien n'y est envoyé.
        let fresh = temporary.path().join("neuf");
        library(&fresh);
        assert_eq!(nas_target(&fresh, &share, &Settings::default()).unwrap(), target);
        assert_eq!(plan(&fresh, &target, &nas_settings), Plan::Foreign);
        pull(&fresh, &target, &nas_settings, true, &mut |_| {}).unwrap();
        assert_eq!(titles(&fresh.join(DATABASE)).len(), 2);
    }
}
