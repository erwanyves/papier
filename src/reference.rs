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
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant, SystemTime};

/// Fichier posé à la racine du lieu de référence : identité de la base et
/// jeton du dernier envoi.
pub const MARKER: &str = "papier-reference.json";
/// Sous-dossier proposé quand le dossier choisi contient déjà autre chose.
pub const SUBFOLDER: &str = "Papier référence";
const DATABASE: &str = "papier.sqlite3";
const PAGES: &str = "pages";
const PREFERENCES: &str = "preferences.json";
const LOCK: &str = ".papier-verrou";
const TEMPORARY: &str = ".papier-tmp";
/// Un verrou plus ancien est celui d'une synchronisation interrompue
/// (une synchronisation en cours le rafraîchit toutes les 30 secondes).
const STALE_LOCK: Duration = Duration::from_secs(2 * 60);
const LOCK_REFRESH: Duration = Duration::from_secs(30);
/// Tolérance sur les dates de fichiers (FAT/exFAT : 2 secondes).
const MTIME_TOLERANCE_MS: i64 = 2_000;
/// Tables dont toute modification rend la base « à envoyer ».
const TRACKED_TABLES: [&str; 6] = [
    "documents",
    "pages",
    "tags",
    "document_tags",
    "watched_imports",
    "paperwork_imports",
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
        .unwrap_or_else(|_| "ce PC".into())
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
        .context("Base sans identité de synchronisation")?;
    let documents = conn
        .query_row("SELECT COUNT(*) FROM documents", [], |row| row.get(0))
        .unwrap_or(0);
    Ok(DatabaseInfo { bibliotheque, compteur, modifie_le, documents })
}

/// Lecture seule d'une base (locale ou distante) sans la modifier.
fn read_database_info(path: &Path) -> Result<DatabaseInfo> {
    let conn = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY)
        .with_context(|| format!("Ouverture impossible de {}", path.display()))?;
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
}

/// `%APPDATA%\Papier\reference.json`.
pub fn settings_file() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Papier")
        .join("reference.json")
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> Result<()> {
        write_atomic(path, serde_json::to_string_pretty(self)?.as_bytes())
            .context("Impossible d'enregistrer les réglages du lieu de référence")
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

/// Copie `from` vers `to` via un fichier temporaire, en gardant la date de
/// modification de l'original, puis vérifie la taille.
fn copy_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = temporary_name(to);
    std::fs::copy(from, &temporary)
        .with_context(|| format!("Copie impossible de {}", from.display()))?;
    let source = std::fs::metadata(from)?;
    if let Ok(modified) = source.modified() {
        if let Ok(file) = std::fs::OpenOptions::new().write(true).open(&temporary) {
            let _ = file.set_modified(modified);
        }
    }
    if std::fs::metadata(&temporary)?.len() != source.len() {
        let _ = std::fs::remove_file(&temporary);
        bail!("Copie incomplète de {}", from.display());
    }
    std::fs::rename(&temporary, to)
        .with_context(|| format!("Mise en place impossible de {}", to.display()))?;
    Ok(())
}

/// Range `path` dans la corbeille `trash` (même chemin relatif `relative`).
fn move_to_trash(path: &Path, trash: &Path, relative: &Path) -> Result<()> {
    let target = trash.join(relative);
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(path, &target).is_err() {
        std::fs::copy(path, &target)
            .with_context(|| format!("Mise à la corbeille impossible de {}", path.display()))?;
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
            .with_context(|| format!("Lecture impossible de {}", folder.display()))?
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

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MirrorReport {
    pub copied: usize,
    pub trashed: usize,
}

/// Rend `to` identique à `from` : fichiers absents ou différents copiés,
/// fichiers en trop rangés dans `trash`.
fn mirror(from: &Path, to: &Path, trash: &Path, progress: &mut dyn FnMut(usize, usize)) -> Result<MirrorReport> {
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
    let total = to_copy.len() + to_trash.len();
    let mut done = 0;
    progress(done, total);
    for relative in &to_copy {
        copy_file(&from.join(relative), &to.join(relative))?;
        done += 1;
        progress(done, total);
    }
    for relative in &to_trash {
        move_to_trash(&to.join(relative), trash, relative)?;
        done += 1;
        progress(done, total);
    }
    if !to_trash.is_empty() {
        remove_empty_dirs(to);
    }
    Ok(MirrorReport { copied: to_copy.len(), trashed: to_trash.len() })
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
                        bail!("Une synchronisation est déjà en cours sur le lieu de référence.");
                    }
                }
                Err(error) => {
                    return Err(error).context("Le lieu de référence n'accepte pas l'écriture");
                }
            }
        }
        bail!("Une synchronisation est déjà en cours sur le lieu de référence.")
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
// Choix du dossier de référence
// ---------------------------------------------------------------------------

/// Dossier à utiliser comme référence pour `chosen` : le dossier lui-même s'il
/// est vide ou contient déjà la référence de cette base, sinon un sous-dossier
/// « Papier référence ».
pub fn reference_target(root: &Path, chosen: &Path, bibliotheque: &str) -> Result<PathBuf> {
    if is_inside(chosen, root) || is_inside(root, chosen) {
        bail!("Choisissez un dossier situé en dehors de la base locale (un NAS ou un disque externe).");
    }
    for candidate in [chosen.to_path_buf(), chosen.join(SUBFOLDER)] {
        if let Some(marker) = read_marker(&candidate) {
            if marker.bibliotheque == bibliotheque {
                return Ok(candidate);
            }
            bail!(
                "{} contient la référence d'une autre base Papier. Choisissez un autre dossier.",
                candidate.display()
            );
        }
    }
    if !chosen.exists() || is_empty_dir(chosen) {
        return Ok(chosen.to_path_buf());
    }
    let sub = chosen.join(SUBFOLDER);
    if !sub.exists() || is_empty_dir(&sub) {
        return Ok(sub);
    }
    bail!("Le dossier {} n'est pas vide. Choisissez un dossier vide.", sub.display())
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

pub fn inspect(root: &Path, reference: &Path, state: Option<&SyncedState>) -> Result<Inspection> {
    let local = read_database_info(&root.join(DATABASE))?;
    let local_preferences = file_signature(&root.join(PREFERENCES)).map(|(_, date)| date);
    let local_changed = match state {
        Some(state) if state.bibliotheque == local.bibliotheque => {
            state.compteur != local.compteur || state.preferences_date_ms != local_preferences
        }
        _ => true,
    };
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
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Report> {
    if !reference.is_dir() {
        bail!("Lieu de référence inaccessible : {}", reference.display());
    }
    let lock = Lock::acquire(reference)?;
    let when = stamp();
    let mut touched = Instant::now();
    let mut progress = |done: usize, total: usize| {
        if touched.elapsed() > LOCK_REFRESH {
            lock.touch();
            touched = Instant::now();
        }
        progress(done, total);
    };
    let progress: &mut dyn FnMut(usize, usize) = &mut progress;

    // 1. Instantané local, hors du lieu de référence.
    let snapshot = std::env::temp_dir().join(format!("papier-envoi-{}.sqlite3", uuid::Uuid::new_v4()));
    let result = (|| -> Result<Report> {
        {
            let conn = Connection::open(root.join(DATABASE)).context("Ouverture de la base locale")?;
            conn.execute("VACUUM INTO ?1", [snapshot.to_string_lossy().to_string()])
                .context("Instantané de la base impossible")?;
        }
        let info = read_database_info(&snapshot)?;
        if let Some(marker) = read_marker(reference) {
            if marker.bibliotheque != info.bibliotheque {
                bail!("Le lieu de référence contient une autre base Papier : envoi refusé.");
            }
        }

        // 2. Pages : d'abord, pour que la base envoyée ne désigne jamais une page absente.
        let trash = reference.join("_corbeille").join(&when);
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
        let check = read_database_info(&remote_db).context("Vérification de la base envoyée")?;
        if check != info {
            bail!("Vérification échouée : la base envoyée ne correspond pas à l'instantané.");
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
    progress: &mut dyn FnMut(usize, usize),
) -> Result<Report> {
    let marker = read_marker(reference).context("Lieu de référence introuvable ou non reconnu")?;
    let remote_db = reference.join(DATABASE);
    if !remote_db.is_file() {
        bail!("Le lieu de référence ne contient pas de base.");
    }
    let local_db = root.join(DATABASE);
    if !accept_other_library && local_db.exists() {
        let local = read_database_info(&local_db)?;
        if local.bibliotheque != marker.bibliotheque {
            bail!("Le lieu de référence contient une autre base Papier.");
        }
    }
    let lock = Lock::acquire_waiting(reference, Duration::from_secs(60))?;
    let when = stamp();
    std::fs::create_dir_all(root)?;
    let mut touched = Instant::now();
    let mut progress = |done: usize, total: usize| {
        if touched.elapsed() > LOCK_REFRESH {
            lock.touch();
            touched = Instant::now();
        }
        progress(done, total);
    };
    let progress: &mut dyn FnMut(usize, usize) = &mut progress;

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
            let conn = Connection::open(work.join(DATABASE)).context("Ouverture de la base reçue")?;
            conn.execute("VACUUM INTO ?1", [received.to_string_lossy().to_string()])
                .context("Copie de la base reçue impossible")?;
        }
        let info = read_database_info(&received)?;

        // 2. Base locale actuelle conservée.
        let mut kept = None;
        if local_db.exists() {
            let folder = root.join("_avant-recuperation").join(&when);
            std::fs::create_dir_all(&folder)?;
            let conn = Connection::open(&local_db).context("Ouverture de la base locale")?;
            conn.execute("VACUUM INTO ?1", [folder.join(DATABASE).to_string_lossy().to_string()])
                .context("Sauvegarde de la base locale impossible")?;
            drop(conn);
            let preferences = root.join(PREFERENCES);
            if preferences.is_file() {
                std::fs::copy(&preferences, folder.join(PREFERENCES))?;
            }
            kept = Some(folder);
        }

        // 3. Pages (avant la base : la base reçue ne doit pas désigner de page absente).
        let trash = root.join("_corbeille").join(&when);
        let pages = mirror(&reference.join(PAGES), &root.join(PAGES), &trash.join(PAGES), progress)?;

        // 4. Remplacement de la base.
        retry(Duration::from_secs(20), || {
            for suffix in ["-wal", "-shm"] {
                let file = root.join(format!("{DATABASE}{suffix}"));
                if file.exists() {
                    std::fs::remove_file(&file)
                        .with_context(|| format!("Base locale encore ouverte ({})", file.display()))?;
                }
            }
            std::fs::rename(&received, &local_db).context("Remplacement de la base locale impossible")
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
    Sending { done: usize, total: usize },
    /// Référence injoignable ; `pending` : des modifications attendent.
    Offline { pending: bool },
    /// Référence plus récente : récupération au redémarrage.
    NewerOnReference,
    NeedsConfirmation { local: i64, remote: i64 },
    Foreign,
    Unrecognized,
    Error(String),
}

impl Status {
    /// Texte court pour l'en-tête et les Préférences.
    pub fn text(&self) -> String {
        match self {
            Status::Off => "Aucun lieu de référence".into(),
            Status::Checking => "Vérification de la référence…".into(),
            Status::UpToDate { le } => match le.as_deref().and_then(parse_time) {
                Some(time) => format!(
                    "Synchronisé ({})",
                    time.with_timezone(&chrono::Local).format("%d/%m %H:%M")
                ),
                None => "Synchronisé".into(),
            },
            Status::Pending => "Modifications à envoyer…".into(),
            Status::Sending { done, total } if *total > 0 => format!("Envoi vers la référence ({done}/{total})"),
            Status::Sending { .. } => "Envoi vers la référence…".into(),
            Status::Offline { pending: true } => "Référence hors ligne · modifications en attente".into(),
            Status::Offline { pending: false } => "Référence hors ligne".into(),
            Status::NewerOnReference => "La référence est plus récente".into(),
            Status::NeedsConfirmation { local, remote } => format!(
                "Envoi suspendu : {local} document(s) ici contre {remote} sur la référence"
            ),
            Status::Foreign => "La référence contient une autre base".into(),
            Status::Unrecognized => "Dossier de référence non reconnu".into(),
            Status::Error(error) => format!("Synchronisation impossible : {error}"),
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
}

/// Lance le fil de synchronisation de la base `root`. `notify` réveille
/// l'interface à chaque nouvel état.
pub fn start(root: PathBuf, settings_path: PathBuf, notify: impl Fn() + Send + 'static) -> Worker {
    let (commands, command_rx) = std::sync::mpsc::channel();
    let (status_tx, statuses) = std::sync::mpsc::channel();
    std::thread::spawn(move || run(root, settings_path, command_rx, status_tx, notify));
    Worker { commands, statuses }
}

fn run(
    root: PathBuf,
    settings_path: PathBuf,
    commands: Receiver<Command>,
    status: Sender<Status>,
    notify: impl Fn(),
) {
    let send = |value: Status| {
        let _ = status.send(value);
        notify();
    };
    // Compteur local vu à la vérification précédente, et début de l'attente.
    let mut last_seen: Option<i64> = None;
    let mut pending_since: Option<Instant> = None;
    let mut force = false;
    let mut immediate = true;
    loop {
        let settings = Settings::load(&settings_path);
        match settings.dossier.clone() {
            None => send(Status::Off),
            Some(reference) => {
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
                                    send(Status::Sending { done: 0, total: 0 });
                                    let mut last_report = Instant::now();
                                    let result = push(&root, &reference, &settings_path, conflict, &mut |done, total| {
                                        if last_report.elapsed() > Duration::from_millis(500) || done == total {
                                            last_report = Instant::now();
                                            let _ = status.send(Status::Sending { done, total });
                                            notify();
                                        }
                                    });
                                    match result {
                                        Ok(_) => {
                                            pending_since = None;
                                            force = false;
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
        match commands.recv_timeout(INTERVAL) {
            Ok(Command::Now) | Ok(Command::Reload) => {
                immediate = true;
                send(Status::Checking);
            }
            Ok(Command::ForcePush) => {
                immediate = true;
                force = true;
                send(Status::Checking);
            }
            Ok(Command::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
}

/// Enregistre `reference` comme lieu de référence (`None` : désactivé) et crée
/// le dossier. Un nouveau dossier efface l'état mémorisé.
pub fn configure(settings_path: &Path, reference: Option<&Path>) -> Result<()> {
    if let Some(folder) = reference {
        std::fs::create_dir_all(folder)
            .with_context(|| format!("Impossible de créer {}", folder.display()))?;
    }
    let mut settings = Settings::load(settings_path);
    if settings.dossier.as_deref() != reference {
        settings.etat = None;
    }
    settings.dossier = reference.map(Path::to_path_buf);
    settings.save(settings_path)
}

/// Les deux côtés sont identiques mais ce PC ne le savait pas (première
/// liaison, réglages perdus) : on retient l'état actuel.
fn adopt(root: &Path, reference: &Path, settings_path: &Path, local: &DatabaseInfo) -> Result<()> {
    let marker = read_marker(reference).context("Marqueur de la référence absent")?;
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
        Settings { dossier: Some(reference.clone()), etat: None }.save(&settings_path).unwrap();

        // Référence absente (NAS hors ligne) : rien ne se passe.
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Unreachable { pending: true });

        // Dossier présent et vide : premier envoi.
        std::fs::create_dir_all(&reference).unwrap();
        assert_eq!(plan(&root, &reference, &settings_path), Plan::Initialize);
        let report = push(&root, &reference, &settings_path, false, &mut |_, _| {}).unwrap();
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
        let report = push(&root, &reference, &settings_path, false, &mut |_, _| {}).unwrap();
        assert_eq!(report.pages, MirrorReport { copied: 1, trashed: 1 });
        assert_eq!(titles(&reference.join(DATABASE)), ["b"]);
        // La page retirée est dans la corbeille de la référence, pas effacée.
        let trash: Vec<_> = std::fs::read_dir(reference.join("_corbeille")).unwrap().collect();
        assert_eq!(trash.len(), 1);
        assert!(!reference.join(PAGES).join("a").exists());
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
        let report = pull(&root, &reference, &settings_path, false, &mut |_, _| {}).unwrap();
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
        let report = push(&root, &reference, &settings_path, true, &mut |_, _| {}).unwrap();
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
        push(&root, &reference, &settings_path, false, &mut |_, _| {}).unwrap();

        // Une base neuve (autre identité) ne remplace jamais la référence.
        let other = dir.path().join("autre");
        let other_conn = library(&other);
        add_document(&other, &other_conn, "x");
        assert_eq!(plan(&other, &reference, &settings_path), Plan::Foreign);
        assert!(push(&other, &reference, &settings_path, false, &mut |_, _| {}).is_err());
        assert!(reference_target(&other, &reference, &local_identity(&other).unwrap()).is_err());
        assert_eq!(
            reference_target(&root, &reference, &local_identity(&root).unwrap()).unwrap(),
            reference
        );
        // … mais on peut volontairement la remplacer par la référence.
        drop(other_conn);
        pull(&other, &reference, &settings_path, true, &mut |_, _| {}).unwrap();
        assert_eq!(titles(&other.join(DATABASE)).len(), 12);

        // Beaucoup moins de documents en local : envoi suspendu.
        conn.execute("DELETE FROM documents WHERE id > 'doc02'", []).unwrap();
        assert!(matches!(
            plan(&root, &reference, &settings_path),
            Plan::PushNeedsConfirmation { local: 3, remote: 12 }
        ));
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
}
