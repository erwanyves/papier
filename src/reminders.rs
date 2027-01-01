//! Rappels d'échéance à l'ouverture de session (`papier --rappels`).
//!
//! Ce lancement discret ne modifie jamais la base : il la lit en lecture seule,
//! la referme aussitôt, et ne touche ni au lieu de référence ni au NAS. Ce que
//! l'utilisateur y décide est déposé dans de petits fichiers, à côté de
//! `reference.json`, que Papier applique lui-même quand il est ouvert :
//! un rappel écrit directement dans la base la ferait passer pour modifiée, et
//! créerait un conflit avec un autre PC.
use crate::model::Deadline;
use anyhow::Result;
use chrono::NaiveDate;
use rusqlite::{Connection, OpenFlags};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// « Me le rappeler dans une semaine ».
pub const SNOOZE_DAYS: i64 = 7;
/// Une demande d'ouverture plus vieille n'intéresse plus personne (Papier a pu
/// mettre ce temps à s'ouvrir, s'il récupérait la base de référence).
const REQUEST_LIFETIME: Duration = Duration::from_secs(600);

fn file(name: &str) -> PathBuf {
    crate::reference::settings_file().with_file_name(name)
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

fn write(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    std::fs::write(&temporary, serde_json::to_string_pretty(value)?)?;
    std::fs::rename(&temporary, path)?;
    Ok(())
}

// --- Réglage (propre à ce PC) ----------------------------------------------

fn enabled_file() -> PathBuf {
    file("rappels-au-demarrage")
}

pub fn enabled() -> bool {
    enabled_file().is_file()
}

pub fn set_enabled(enabled: bool) -> Result<()> {
    crate::autostart::set(enabled)?;
    if enabled {
        if let Some(folder) = enabled_file().parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(enabled_file(), "")?;
    } else if enabled_file().exists() {
        std::fs::remove_file(enabled_file())?;
    }
    Ok(())
}

/// Au lancement de Papier : le programme a pu changer de place, ou l'inscription
/// être retirée par l'installeur pendant une mise à jour.
pub fn refresh_registration() {
    if enabled() {
        if let Err(error) = crate::autostart::set(true) {
            crate::report::background("startup reminders", error);
        }
    }
}

// --- Papier est-il ouvert sur ce PC ? --------------------------------------

static RUNNING: OnceLock<std::fs::File> = OnceLock::new();

/// Signale que Papier est ouvert, jusqu'à la fin du programme (le système
/// libère le verrou, même après un plantage). Sans effet si c'est déjà fait ;
/// à rappeler, car la fenêtre précédente peut finir de se fermer.
pub fn mark_running() {
    if RUNNING.get().is_none() {
        if let Some(lock) = try_lock(&file("papier-ouvert.lock")) {
            let _ = RUNNING.set(lock);
        }
    }
}

/// Papier est ouvert sur ce PC.
pub fn papier_running() -> bool {
    let path = file("papier-ouvert.lock");
    path.exists() && try_lock(&path).is_none()
}

fn try_lock(path: &Path) -> Option<std::fs::File> {
    let folder = path.parent()?;
    std::fs::create_dir_all(folder).ok()?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

// --- Demandes adressées à Papier -------------------------------------------

/// Ce que Papier doit montrer.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    Document(String),
    Deadlines,
}

fn request_file() -> PathBuf {
    file("rappels-ouvrir.json")
}

/// Montre `request` dans Papier, en le lançant s'il n'est pas ouvert.
pub fn open_in_papier(request: &Request) -> Result<()> {
    write(&request_file(), request)?;
    if papier_running() {
        crate::platform::let_others_come_forward();
    } else {
        std::process::Command::new(std::env::current_exe()?).spawn()?;
    }
    Ok(())
}

/// Demande en attente (lue une seule fois).
pub fn take_request() -> Option<Request> {
    take_recent(&request_file())
}

fn take_recent(path: &Path) -> Option<Request> {
    let age = std::fs::metadata(path).ok()?.modified().ok()?.elapsed().unwrap_or_default();
    let request = read(path);
    let _ = std::fs::remove_file(path);
    request.filter(|_| age < REQUEST_LIFETIME)
}

/// Rappel repoussé depuis la fenêtre du démarrage. L'échéance visée est notée :
/// changée entre-temps, son nouveau rappel n'est pas repoussé.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snooze {
    pub document: String,
    pub deadline: NaiveDate,
    pub until: NaiveDate,
}

impl Snooze {
    pub fn concerns(&self, id: &str, deadline: &Deadline) -> bool {
        self.document == id && deadline.date == Some(self.deadline)
    }
}

fn snooze_file() -> PathBuf {
    file("rappels-repousses.json")
}

fn snoozes() -> Vec<Snooze> {
    read(&snooze_file()).unwrap_or_default()
}

pub fn add_snooze(snooze: Snooze) -> Result<()> {
    let mut all = snoozes();
    all.retain(|other| other.document != snooze.document);
    all.push(snooze);
    write(&snooze_file(), &all)
}

/// Rappels repoussés, à enregistrer dans la base (lus une seule fois).
pub fn take_snoozes() -> Vec<Snooze> {
    if !snooze_file().exists() {
        return Vec::new();
    }
    let all = snoozes();
    let _ = std::fs::remove_file(snooze_file());
    all
}

// --- Lecture de la base ----------------------------------------------------

/// Une ligne de la fenêtre de rappels.
#[derive(Clone, Debug, PartialEq)]
pub struct Reminder {
    pub id: String,
    pub title: String,
    pub deadline: Deadline,
}

/// Rappels à montrer aujourd'hui, le plus proche d'abord.
pub fn due(root: &Path, today: NaiveDate) -> Result<Vec<Reminder>> {
    due_with(root, today, &snoozes())
}

fn due_with(root: &Path, today: NaiveDate, snoozes: &[Snooze]) -> Result<Vec<Reminder>> {
    let conn = open_read_only(&root.join(crate::storage::DATABASE))?;
    let mut statement = conn.prepare(
        "SELECT id,title,deadline,deadline_label,deadline_notice,deadline_snooze FROM documents
         WHERE deleted_at='' AND deadline NOT IN ('','none') ORDER BY deadline, title",
    )?;
    let rows = statement.query_map([], |row| {
        Ok(Reminder {
            id: row.get(0)?,
            title: row.get(1)?,
            deadline: Deadline::from_columns(
                &row.get::<_, String>(2)?,
                &row.get::<_, String>(3)?,
                row.get(4)?,
                &row.get::<_, String>(5)?,
            ),
        })
    })?;
    let mut list = Vec::new();
    for row in rows {
        let mut reminder = row?;
        if let Some(snooze) = snoozes.iter().find(|s| s.concerns(&reminder.id, &reminder.deadline)) {
            reminder.deadline.snoozed_until = Some(snooze.until);
        }
        if reminder.deadline.should_remind(today) {
            list.push(reminder);
        }
    }
    Ok(list)
}

/// Ouvre la base sans rien écrire dans son dossier. Papier fermé, il n'y a pas
/// de journal (`-wal`) et `immutable` évite que SQLite en crée un.
fn open_read_only(database: &Path) -> Result<Connection> {
    let mut journal = database.as_os_str().to_os_string();
    journal.push("-wal");
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = if Path::new(&journal).exists() {
        Connection::open_with_flags(database, flags)?
    } else {
        Connection::open_with_flags(uri(database), flags | OpenFlags::SQLITE_OPEN_URI)?
    };
    conn.busy_timeout(Duration::from_secs(5))?;
    Ok(conn)
}

/// Adresse SQLite d'un fichier : `file:///C:/…`, `file:////serveur/…` ou `file:///home/…`.
fn uri(database: &Path) -> String {
    let path = database.to_string_lossy();
    let path = if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() };
    let path = path.replace('%', "%25").replace('?', "%3f").replace('#', "%23");
    let start = if path.starts_with('/') { "file://" } else { "file:///" };
    format!("{start}{path}?immutable=1")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Document;
    use crate::store::Store;

    fn day(text: &str) -> NaiveDate {
        NaiveDate::parse_from_str(text, "%Y-%m-%d").unwrap()
    }

    fn names(folder: &Path) -> Vec<String> {
        let mut names: Vec<String> =
            std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        names.sort();
        names
    }

    #[test]
    fn rappels_lus_sans_toucher_a_la_base() {
        let parent = tempfile::tempdir().unwrap();
        // Caractères spéciaux d'une adresse SQLite, espace et accent.
        let folder = parent.path().join("Éch #1 100%");
        let store = Store::open(folder.clone()).unwrap();
        let mut ids = Vec::new();
        for (title, date) in [("Passeport", "2030-06-20"), ("Garantie", "2030-06-01"), ("Bail", "2031-01-01")] {
            let mut doc = Document::new(title.to_string());
            doc.deadline.date = Some(day(date));
            store.save_document(&doc).unwrap();
            ids.push(doc.id);
        }
        store.save_document(&Document::new("Sans échéance".to_string())).unwrap();
        let today = day("2030-06-10");
        let titles = |list: Vec<Reminder>| list.into_iter().map(|r| r.title).collect::<Vec<_>>();

        // Papier ouvert (journal présent), puis fermé.
        assert_eq!(titles(due_with(&folder, today, &[]).unwrap()), ["Garantie", "Passeport"]);
        drop(store);
        let before = (names(&folder), std::fs::read(folder.join(crate::storage::DATABASE)).unwrap());
        assert_eq!(titles(due_with(&folder, today, &[]).unwrap()), ["Garantie", "Passeport"]);
        assert_eq!(before, (names(&folder), std::fs::read(folder.join(crate::storage::DATABASE)).unwrap()));

        // Repoussé ; puis l'échéance a changé depuis : le rappel revient.
        let mut snooze = Snooze { document: ids[0].clone(), deadline: day("2030-06-20"), until: day("2030-06-17") };
        assert_eq!(titles(due_with(&folder, today, std::slice::from_ref(&snooze)).unwrap()), ["Garantie"]);
        assert_eq!(titles(due_with(&folder, day("2030-06-17"), std::slice::from_ref(&snooze)).unwrap()), ["Garantie", "Passeport"]);
        snooze.deadline = day("2029-06-20");
        assert_eq!(titles(due_with(&folder, today, &[snooze]).unwrap()), ["Garantie", "Passeport"]);
    }

    #[test]
    fn demande_lue_une_fois_et_perimee() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("demande.json");
        write(&path, &Request::Document("abc".into())).unwrap();
        assert_eq!(take_recent(&path), Some(Request::Document("abc".into())));
        assert_eq!(take_recent(&path), None);
        write(&path, &Request::Deadlines).unwrap();
        let old = std::time::SystemTime::now() - REQUEST_LIFETIME * 2;
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(old).unwrap();
        assert_eq!(take_recent(&path), None);
        assert!(!path.exists());
    }

    #[test]
    fn verrou_libere_a_la_fermeture() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("ouvert.lock");
        let held = try_lock(&path).unwrap();
        assert!(try_lock(&path).is_none());
        drop(held);
        assert!(try_lock(&path).is_some());
    }

    #[test]
    fn adresses_sqlite() {
        if !cfg!(windows) {
            assert_eq!(uri(Path::new("/home/a b/p?.sqlite3")), "file:///home/a b/p%3f.sqlite3?immutable=1");
        }
    }
}
