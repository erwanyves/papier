//! Emplacement de la base Papier (base SQLite + dossier `pages`) et déplacement
//! de cette base vers un autre dossier.
//!
//! L'emplacement choisi est noté dans un petit fichier fixe,
//! `%APPDATA%\Papier\emplacement.txt`, lu au démarrage. Sans ce fichier, la
//! base reste à l'emplacement historique `%LOCALAPPDATA%\Papier`.
use anyhow::{bail, Context, Result};
use rusqlite::Connection;
use std::path::{Path, PathBuf};

pub const DATABASE: &str = "papier.sqlite3";

/// Emplacement historique (et par défaut) de la base.
pub fn default_root() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Papier")
}

/// Petit fichier qui retient l'emplacement choisi par l'utilisateur.
pub fn pointer_file() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Papier")
        .join("emplacement.txt")
}

/// `true` quand l'emplacement est imposé par la variable PAPIER_DATA_DIR
/// (tests) : il ne peut alors pas être changé depuis l'application.
pub fn forced_by_environment() -> bool {
    std::env::var_os("PAPIER_DATA_DIR").is_some()
}

/// Dossier de la base à utiliser au démarrage.
pub fn resolve_root() -> PathBuf {
    if let Some(dir) = std::env::var_os("PAPIER_DATA_DIR") {
        return PathBuf::from(dir);
    }
    if let Ok(text) = std::fs::read_to_string(pointer_file()) {
        let path = PathBuf::from(text.trim());
        if !path.as_os_str().is_empty() {
            return path;
        }
    }
    default_root()
}

/// Enregistre le nouvel emplacement (écriture atomique : fichier temporaire
/// puis renommage, pour ne jamais laisser un fichier à moitié écrit).
pub fn set_root(root: &Path) -> Result<()> {
    let pointer = pointer_file();
    if let Some(parent) = pointer.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = pointer.with_extension("tmp");
    std::fs::write(&temporary, root.to_string_lossy().as_bytes())
        .context(crate::t!("Could not save the new location"))?;
    std::fs::rename(&temporary, &pointer)
        .context(crate::t!("Could not save the new location"))?;
    Ok(())
}

pub fn contains_database(folder: &Path) -> bool {
    folder.join(DATABASE).is_file()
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

/// Dossier de destination d'un déplacement vers `chosen` : le dossier choisi
/// s'il est vide, sinon un sous-dossier « Papier » (qui doit être vide ou absent).
pub fn move_target(current: &Path, chosen: &Path) -> Result<PathBuf> {
    let target = if !chosen.exists() || is_empty_dir(chosen) {
        chosen.to_path_buf()
    } else {
        chosen.join("Papier")
    };
    if is_inside(&target, current) || is_inside(current, &target) {
        bail!(crate::t!("Choose a folder outside the current location."));
    }
    if target.exists() && !is_empty_dir(&target) {
        bail!(crate::t!(
            "The folder {folder} is not empty. Choose an empty folder.",
            folder = target.display()
        ));
    }
    Ok(target)
}

/// Avertissement pour les dossiers synchronisés : une base SQLite ouverte n'y
/// est pas à l'abri des conflits de synchronisation.
pub fn synced_folder_warning(path: &Path) -> Option<&'static str> {
    let text = path.to_string_lossy().to_lowercase();
    ["onedrive", "dropbox", "google drive", "icloud"]
        .iter()
        .any(|name| text.contains(name))
        .then_some(crate::t!("Synchronized folder: avoid it for a database that is always open (risk of conflicts). Prefer a local folder and back it up."))
}

fn count(conn: &Connection, table: &str) -> Result<i64> {
    Ok(conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| row.get(0))?)
}

fn collect_files(folder: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
    if !folder.exists() {
        return Ok(());
    }
    for entry in std::fs::read_dir(folder)
        .with_context(|| crate::t!("Could not read {file}", file = folder.display()))?
    {
        let path = entry?.path();
        if path.is_dir() {
            collect_files(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

/// Copie la base de `from` vers `to` (qui doit être vide) et vérifie la copie.
/// Le dossier `from` n'est ni modifié ni supprimé ; l'appelant enregistre
/// ensuite le nouvel emplacement avec `set_root`. `progress(fait, total)` est appelé pendant la copie.
pub fn copy_library(from: &Path, to: &Path, mut progress: impl FnMut(usize, usize)) -> Result<()> {
    std::fs::create_dir_all(to)
        .with_context(|| crate::t!("Could not create {folder}", folder = to.display()))?;
    if !is_empty_dir(to) {
        bail!(crate::t!("The folder {folder} is not empty.", folder = to.display()));
    }

    // 1. Base de données : copie cohérente, journal WAL compris.
    let source = Connection::open(from.join(DATABASE)).context(crate::t!("Opening the current database"))?;
    let destination_db = to.join(DATABASE);
    source
        .execute("VACUUM INTO ?1", [destination_db.to_string_lossy().to_string()])
        .context(crate::t!("Could not copy the database"))?;

    // 2. Pages et fichiers d'origine.
    let pages = from.join("pages");
    let mut files = Vec::new();
    collect_files(&pages, &mut files)?;
    let total = files.len();
    progress(0, total);
    for (index, file) in files.iter().enumerate() {
        let relative = file.strip_prefix(from).unwrap_or(file);
        let target = to.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(file, &target)
            .with_context(|| crate::t!("Could not copy {file}", file = file.display()))?;
        let expected = std::fs::metadata(file)?.len();
        let copied = std::fs::metadata(&target)?.len();
        if expected != copied {
            bail!(crate::t!("Incomplete copy of {file}", file = file.display()));
        }
        if index % 20 == 0 || index + 1 == total {
            progress(index + 1, total);
        }
    }
    std::fs::create_dir_all(to.join("pages"))?;

    // 3. Préférences.
    let preferences = from.join("preferences.json");
    if preferences.is_file() {
        std::fs::copy(&preferences, to.join("preferences.json"))?;
    }

    // 4. Vérification : mêmes nombres de documents, pages et étiquettes.
    let copy = Connection::open(&destination_db).context(crate::t!("Opening the copy"))?;
    for table in ["documents", "pages", "tags", "document_tags"] {
        let (a, b) = (count(&source, table)?, count(&copy, table)?);
        if a != b {
            bail!(crate::t!("Check failed ({table}: {a} in the original, {b} in the copy).", table = table, a = a, b = b));
        }
    }
    let mut missing = 0usize;
    {
        let mut statement = copy.prepare("SELECT image FROM pages")?;
        let images = statement.query_map([], |row| row.get::<_, String>(0))?;
        for image in images {
            let image = image?;
            if from.join("pages").join(&image).is_file() && !to.join("pages").join(&image).is_file() {
                missing += 1;
            }
        }
    }
    if missing > 0 {
        bail!(crate::t!("Check failed: {missing} page(s) missing from the copy.", missing = missing));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_is_copied_and_verified() {
        let from = tempfile::tempdir().unwrap();
        let to = tempfile::tempdir().unwrap();
        let target = to.path().join("Nouvelle base");
        {
            let store = crate::store::Store::open(from.path().to_path_buf()).unwrap();
            let mut doc = store.new_document("Essai").unwrap();
            store.save_page_image(&doc, "p.png", b"image").unwrap();
            doc.pages.push(crate::model::Page {
                id: "p".into(),
                image: format!("{}/p.png", doc.id),
                ocr: "texte".into(),
                rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0],
                width: 1,
                height: 1,
            });
            store.save_document(&doc).unwrap();
        }
        let mut last = (0, 0);
        copy_library(from.path(), &target, |done, total| last = (done, total)).unwrap();
        assert_eq!(last, (1, 1));
        let copy = crate::store::Store::open(target.clone()).unwrap();
        let docs = copy.documents().unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].pages[0].ocr, "texte");
        assert!(copy.page_path(&docs[0].pages[0]).is_file());
        // L'original est intact.
        assert!(from.path().join(DATABASE).is_file());
        // Une destination non vide est refusée.
        assert!(copy_library(from.path(), &target, |_, _| {}).is_err());
        assert!(move_target(from.path(), from.path()).is_err());
        assert!(move_target(from.path(), &from.path().join("pages")).is_err());
    }

    #[test]
    fn non_empty_folder_gets_a_papier_subfolder() {
        let current = tempfile::tempdir().unwrap();
        let chosen = tempfile::tempdir().unwrap();
        std::fs::write(chosen.path().join("autre.txt"), "x").unwrap();
        let target = move_target(current.path(), chosen.path()).unwrap();
        assert_eq!(target, chosen.path().join("Papier"));
        let empty = tempfile::tempdir().unwrap();
        assert_eq!(move_target(current.path(), empty.path()).unwrap(), empty.path());
    }
}
