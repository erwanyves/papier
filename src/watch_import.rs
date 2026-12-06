use crate::model::OcrLanguage;
use crate::pages;
use rusqlite::{params, Connection};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender};
use std::time::{Duration, Instant, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    pub size: u64,
    pub modified: i64,
}

pub enum WatchCommand {
    Settings(PathBuf, bool),
    Stop,
}

pub enum WatchEvent {
    Imported(Result<pages::ImportReport, String>),
    Failed(PathBuf, String),
}

fn path_key(path: &Path) -> String {
    path.to_string_lossy().replace('/', "\\").to_lowercase()
}

fn stamp(path: &Path) -> Option<FileStamp> {
    let metadata = std::fs::metadata(path).ok()?;
    metadata.is_file().then_some(())?;
    Some(FileStamp {
        size: metadata.len(),
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs() as i64)
            .unwrap_or(0),
    })
}

fn supported(path: &Path) -> bool {
    if crate::office::is_temporary(path) {
        return false;
    }
    path.extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| {
            matches!(
                extension.to_ascii_lowercase().as_str(),
                "pdf" | "png" | "jpg" | "jpeg" | "bmp" | "tif"
            ) || crate::office::EXTENSIONS.contains(&extension.to_ascii_lowercase().as_str())
        })
        .unwrap_or(false)
}

fn already_imported(conn: &Connection, key: &str, stamp: FileStamp) -> bool {
    conn.query_row(
        "SELECT size,modified FROM watched_imports WHERE path=?1",
        [key],
        |row| Ok((row.get::<_, u64>(0)?, row.get::<_, i64>(1)?)),
    )
    .map(|(size, modified)| size == stamp.size && modified == stamp.modified)
    .unwrap_or(false)
}

fn remember(conn: &Connection, key: &str, stamp: FileStamp) -> Result<(), String> {
    conn.execute(
        "INSERT INTO watched_imports(path,size,modified) VALUES(?1,?2,?3)
         ON CONFLICT(path) DO UPDATE SET size=excluded.size,modified=excluded.modified",
        params![key, stamp.size, stamp.modified],
    )
    .map(|_| ())
    .map_err(|error| error.to_string())
}

fn import_one(
    root: &Path,
    path: &Path,
    language: OcrLanguage,
) -> Result<pages::ImportReport, String> {
    let report = pages::import_files(&[path.to_path_buf()], root, None, language)
        .map_err(|error| error.to_string())?;
    if report.documents.is_empty() {
        Err(crate::t!("The file could not be imported.").to_string())
    } else {
        Ok(report)
    }
}

fn process_folder<F>(
    folder: &Path,
    connection: &Connection,
    observed: &mut HashMap<String, (FileStamp, Instant)>,
    now: Instant,
    mut import: F,
) where
    F: FnMut(&Path) -> Result<(), String>,
{
    if !folder.is_dir() {
        observed.clear();
        return;
    }
    let mut files = std::fs::read_dir(folder)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| supported(path))
        .collect::<Vec<_>>();
    files.sort();
    for path in files {
        let key = path_key(&path);
        let Some(current_stamp) = stamp(&path) else {
            continue;
        };
        if already_imported(connection, &key, current_stamp) {
            observed.remove(&key);
            continue;
        }
        let stable_since = match observed.get(&key) {
            Some((old_stamp, since)) if *old_stamp == current_stamp => *since,
            _ => {
                observed.insert(key.clone(), (current_stamp, now));
                now
            }
        };
        if now.duration_since(stable_since) < Duration::from_secs(2) {
            continue;
        }
        match import(&path) {
            Ok(()) => {
                let _ = remember(connection, &key, current_stamp);
            }
            Err(_) => {
                // Évite une boucle toutes les trois secondes sur un fichier illisible.
                let _ = remember(connection, &key, current_stamp);
            }
        }
        observed.remove(&key);
    }
}

pub fn run(
    root: PathBuf,
    initial_folder: PathBuf,
    initial_enabled: bool,
    language: OcrLanguage,
    commands: Receiver<WatchCommand>,
    events: Sender<WatchEvent>,
) {
    let mut folder = initial_folder;
    let mut enabled = initial_enabled;
    let mut observed: HashMap<String, (FileStamp, Instant)> = HashMap::new();
    let connection = match Connection::open(root.join("papier.sqlite3")) {
        Ok(connection) => connection,
        Err(error) => {
            let _ = events.send(WatchEvent::Failed(
                root.clone(),
                crate::t!("Database of watched imports unavailable: {error}", error = error),
            ));
            return;
        }
    };
    loop {
        while let Ok(command) = commands.try_recv() {
            match command {
                WatchCommand::Settings(new_folder, new_enabled) => {
                    folder = new_folder;
                    enabled = new_enabled;
                    observed.clear();
                }
                WatchCommand::Stop => return,
            }
        }
        if !enabled {
            std::thread::sleep(Duration::from_millis(300));
            continue;
        }
        process_folder(
            &folder,
            &connection,
            &mut observed,
            Instant::now(),
            |path| match import_one(&root, path, language) {
                Ok(report) => {
                    let _ = events.send(WatchEvent::Imported(Ok(report)));
                    Ok(())
                }
                Err(error) => {
                    let _ = events.send(WatchEvent::Failed(path.to_path_buf(), error.clone()));
                    Err(error)
                }
            },
        );
        std::thread::sleep(Duration::from_secs(3));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Store;

    #[test]
    fn only_requested_file_types_are_supported() {
        for name in ["a.pdf", "b.PNG", "c.jpg", "d.JPEG", "e.bmp", "f.TIF"] {
            assert!(supported(Path::new(name)), "{name}");
        }
        for name in ["a.webp", "b.tiff", "c.exe", "d"] {
            assert!(!supported(Path::new(name)), "{name}");
        }
    }

    #[test]
    fn imported_path_size_and_date_are_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let file = folder.path().join("scan.pdf");
        std::fs::write(&file, b"test").unwrap();
        let key = path_key(&file);
        let current = stamp(&file).unwrap();
        assert!(!already_imported(&store.conn, &key, current));
        remember(&store.conn, &key, current).unwrap();
        assert!(already_imported(&store.conn, &key, current));
        assert!(!already_imported(
            &store.conn,
            &key,
            FileStamp {
                size: current.size + 1,
                ..current
            }
        ));
        drop(store);
        let reopened = Store::open(folder.path().to_path_buf()).unwrap();
        assert!(already_imported(&reopened.conn, &key, current));
        assert!(file.exists());
    }

    #[test]
    fn copied_file_waits_then_imports_once_without_being_moved() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().join("data")).unwrap();
        let watched = folder.path().join("scans");
        std::fs::create_dir(&watched).unwrap();
        let image = folder.path().join("source.png");
        image::RgbaImage::new(12, 12).save(&image).unwrap();
        let copied = watched.join("nouveau-scan.png");
        std::fs::copy(&image, &copied).unwrap();
        let original = std::fs::read(&copied).unwrap();
        let mut observed = HashMap::new();
        let start = Instant::now();
        let mut imports = 0;
        process_folder(&watched, &store.conn, &mut observed, start, |_| {
            imports += 1;
            Ok(())
        });
        assert_eq!(imports, 0, "Un fichier qui vient d'arriver doit attendre.");
        process_folder(
            &watched,
            &store.conn,
            &mut observed,
            start + Duration::from_secs(1),
            |_| {
                imports += 1;
                Ok(())
            },
        );
        assert_eq!(imports, 0, "Deux secondes de stabilité sont nécessaires.");
        process_folder(
            &watched,
            &store.conn,
            &mut observed,
            start + Duration::from_secs(3),
            |_| {
                imports += 1;
                Ok(())
            },
        );
        assert_eq!(imports, 1);
        for elapsed in [6, 9, 30] {
            process_folder(
                &watched,
                &store.conn,
                &mut observed,
                start + Duration::from_secs(elapsed),
                |_| {
                    imports += 1;
                    Ok(())
                },
            );
        }
        assert_eq!(
            imports, 1,
            "Le même fichier ne doit jamais être importé deux fois."
        );
        assert_eq!(std::fs::read(&copied).unwrap(), original);
    }

    #[test]
    fn a_changed_file_is_not_considered_stable() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let file = folder.path().join("scan.png");
        std::fs::write(&file, b"premier").unwrap();
        let start = Instant::now();
        let mut observed = HashMap::new();
        let mut imports = 0;
        process_folder(folder.path(), &store.conn, &mut observed, start, |_| {
            imports += 1;
            Ok(())
        });
        std::fs::write(&file, b"deuxieme-plus-long").unwrap();
        process_folder(
            folder.path(),
            &store.conn,
            &mut observed,
            start + Duration::from_secs(3),
            |_| {
                imports += 1;
                Ok(())
            },
        );
        assert_eq!(imports, 0);
        process_folder(
            folder.path(),
            &store.conn,
            &mut observed,
            start + Duration::from_secs(5),
            |_| {
                imports += 1;
                Ok(())
            },
        );
        assert_eq!(imports, 1);
    }

    #[test]
    fn real_import_uses_existing_document_import_and_keeps_source() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().join("data");
        let _store = Store::open(root.clone()).unwrap();
        let original = folder.path().join("source.png");
        image::RgbaImage::new(12, 12).save(&original).unwrap();
        let watched = folder.path().join("scans");
        std::fs::create_dir(&watched).unwrap();
        let copied = watched.join("nouveau-scan.png");
        std::fs::copy(&original, &copied).unwrap();
        let bytes = std::fs::read(&copied).unwrap();
        let report = import_one(&root, &copied, OcrLanguage::FrenchAndEnglish).unwrap();
        assert_eq!(report.documents.len(), 1);
        assert_eq!(report.documents[0].title, "nouveau-scan");
        assert_eq!(report.documents[0].pages.len(), 1);
        assert_eq!(Store::open(root).unwrap().documents().unwrap().len(), 1);
        assert_eq!(std::fs::read(&copied).unwrap(), bytes);
    }
}
