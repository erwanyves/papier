//! Emplacement d'origine des fichiers importés : Papier retient d'où vient
//! chaque fichier et quelles pages il a données. Si ce fichier existe toujours
//! et que son contenu a changé, une mise à jour est proposée : les pages qui en
//! venaient sont remplacées par celles de la nouvelle version, sur place (le
//! titre, les étiquettes, les collections, l'échéance… du document restent).
//!
//! Le fichier d'origine n'est que lu, jamais modifié.
use crate::model::{Document, OcrLanguage, Page};
use crate::pages::ProgressFn;
use crate::store::Store;
use anyhow::{bail, Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::params;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

/// D'où vient un fichier d'origine conservé.
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// Emplacement du fichier au moment de l'import.
    pub path: PathBuf,
    pub document_id: String,
    /// Copie conservée, relative au dossier `pages` (comme `file_fingerprints`).
    pub file: String,
    /// Pages du document données par ce fichier. Vide : inconnues (document
    /// importé avant la 0.23.0, relié après coup).
    pub pages: Vec<String>,
    hash: String,
    size: i64,
    modified: i64,
    /// Version écartée par l'utilisateur (« taille-date-empreinte »).
    ignored: String,
}

/// Fichier d'origine dont le contenu n'est plus celui qui a été importé.
#[derive(Clone, Debug, PartialEq)]
pub struct Changed {
    pub origin: Origin,
    pub title: String,
    pub modified_at: DateTime<Utc>,
    version: String,
}

impl Changed {
    pub fn file_name(&self) -> String {
        self.origin.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Nouvelle version prête (pages et copie du fichier déjà enregistrées dans le
/// dossier du document), à poser avec [`Store::apply_update`].
#[derive(Clone)]
pub struct Update {
    pub origin: Origin,
    pages: Vec<Page>,
    /// Pages de l'ancienne version.
    replaced: Vec<String>,
    /// Copie du nouveau fichier, relative au dossier `pages`.
    file: String,
    size: i64,
    modified: i64,
}

impl Update {
    pub fn page_count(&self) -> usize {
        self.pages.len()
    }

    /// Efface les fichiers préparés (document supprimé entre-temps).
    pub fn discard(&self, root: &Path) {
        remove_pages(root, &self.pages);
        let _ = std::fs::remove_file(root.join("pages").join(&self.file));
    }
}

/// Taille et date de modification (secondes) d'un fichier.
pub fn stat(path: &Path) -> Option<(i64, i64)> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some((meta.len() as i64, modified as i64))
}

/// Même fichier ? Sous Windows, la casse des chemins ne compte pas.
fn same_path(a: &Path, b: &Path) -> bool {
    if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    }
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
}

fn remove_pages(root: &Path, pages: &[Page]) {
    for page in pages {
        let _ = std::fs::remove_file(root.join("pages").join(&page.image));
        let _ = std::fs::remove_file(crate::words::path(root, page));
    }
}

/// Lit la nouvelle version du fichier : rendu des pages, texte, copie du
/// fichier. Rien n'est changé dans la base. `None` : annulé.
pub fn prepare_update(
    root: &Path,
    changed: &Changed,
    document: &Document,
    language: OcrLanguage,
    position: (usize, usize),
    progress: ProgressFn,
) -> Result<Option<Update>> {
    let origin = &changed.origin;
    let replaced: Vec<String> = if origin.pages.is_empty() {
        // Pages inconnues : sûr seulement si le document est exactement ce fichier.
        let kept = root.join("pages").join(&origin.file);
        let alone = crate::pages::originals(root, document).len() == 1;
        if !alone || crate::pages::page_total(&kept)? != document.pages.len() {
            bail!(crate::t!("Pages were added to or removed from this document since the import: Papier cannot tell which ones to replace. Import the new version as a separate document."));
        }
        document.pages.iter().map(|page| page.id.clone()).collect()
    } else {
        origin.pages.clone()
    };
    let (size, modified) = stat(&origin.path)
        .with_context(|| crate::t!("File not found: {file}", file = origin.path.display()))?;
    let before: HashSet<PathBuf> = crate::pages::originals(root, document).into_iter().collect();
    // Document provisoire : même dossier, sans toucher au vrai.
    let mut scratch = Document::new("");
    scratch.id = document.id.clone();
    let result = crate::pages::append_file(&origin.path, root, &mut scratch, language, position, progress);
    match result {
        Ok((true, Some(file))) => Ok(Some(Update { origin: origin.clone(), pages: scratch.pages, replaced, file, size, modified })),
        other => {
            remove_pages(root, &scratch.pages);
            for file in crate::pages::originals(root, document) {
                if !before.contains(&file) {
                    let _ = std::fs::remove_file(file);
                }
            }
            other.map(|_| None)
        }
    }
}

impl Store {
    pub fn origins(&self) -> Result<Vec<Origin>> {
        let origins = self
            .conn
            .prepare("SELECT path,document_id,file,pages,hash,size,modified,ignored FROM file_origins ORDER BY path")?
            .query_map([], |row| {
                Ok(Origin {
                    path: PathBuf::from(row.get::<_, String>(0)?),
                    document_id: row.get(1)?,
                    file: row.get(2)?,
                    pages: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or_default(),
                    hash: row.get(4)?,
                    size: row.get(5)?,
                    modified: row.get(6)?,
                    ignored: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        Ok(origins)
    }

    /// Retient l'emplacement d'un fichier importé. `file` : sa copie conservée ;
    /// `stat` : taille et date lues juste avant la copie. Un emplacement ne suit
    /// qu'un document : le dernier importé.
    pub fn record_origin(&self, document_id: &str, path: &Path, file: &str, pages: &[String], stat: (i64, i64)) -> Result<()> {
        let path = absolute(path);
        if path.starts_with(&self.root) {
            return Ok(());
        }
        let (hash, _) = crate::fingerprint::of_file(&self.root.join("pages").join(file))?;
        for known in self.origins()? {
            if same_path(&known.path, &path) || (known.document_id == document_id && known.file == file) {
                self.conn.execute("DELETE FROM file_origins WHERE path=?1", [known.path.to_string_lossy()])?;
            }
        }
        self.conn.execute(
            "INSERT OR REPLACE INTO file_origins(path,document_id,file,pages,hash,size,modified) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![path.to_string_lossy(), document_id, file, serde_json::to_string(pages)?, hash, stat.0, stat.1],
        )?;
        Ok(())
    }

    /// Titre et pages actuelles de chaque document.
    fn titles_and_pages(&self) -> Result<HashMap<String, (String, HashSet<String>)>> {
        let mut documents: HashMap<String, (String, HashSet<String>)> = self
            .conn
            .prepare("SELECT id,title FROM documents WHERE deleted_at=''")?
            .query_map([], |row| Ok((row.get(0)?, (row.get(1)?, HashSet::new()))))?
            .collect::<rusqlite::Result<_>>()?;
        let mut statement = self.conn.prepare("SELECT document_id,id FROM pages")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        for row in rows {
            let (document, page) = row?;
            if let Some((_, pages)) = documents.get_mut(&document) {
                pages.insert(page);
            }
        }
        Ok(documents)
    }

    /// Fichiers d'origine modifiés depuis l'import, sans ceux dont la version
    /// actuelle a été écartée. Seuls les fichiers dont la taille ou la date a
    /// bougé sont lus ; un fichier absent ou illisible (disque débranché, nuage,
    /// ouvert ailleurs) est laissé pour la fois suivante.
    pub fn changed_originals(&self) -> Result<Vec<Changed>> {
        self.changed(None)
    }

    /// Parmi `paths` (fichiers à importer), ceux qui ont déjà été importés
    /// depuis cet emplacement et ont changé, même si la version a été écartée.
    pub fn changed_among(&self, paths: &[PathBuf]) -> Result<Vec<Changed>> {
        self.changed(Some(paths))
    }

    fn changed(&self, among: Option<&[PathBuf]>) -> Result<Vec<Changed>> {
        let documents = self.titles_and_pages()?;
        let among: Option<Vec<PathBuf>> = among.map(|paths| paths.iter().map(|p| absolute(p)).collect());
        let mut found = Vec::new();
        for origin in self.origins()? {
            if among.as_ref().is_some_and(|paths| !paths.iter().any(|p| same_path(p, &origin.path))) {
                continue;
            }
            let Some((title, pages)) = documents.get(&origin.document_id) else { continue };
            // Toutes ses pages ont été retirées du document : plus rien à mettre à jour.
            if !origin.pages.is_empty() && !origin.pages.iter().any(|id| pages.contains(id)) {
                continue;
            }
            // Un fichier vide est en cours d'écriture.
            let Some((size, modified)) = stat(&origin.path).filter(|(size, _)| *size > 0) else { continue };
            if (size, modified) == (origin.size, origin.modified)
                || (among.is_none() && origin.ignored.starts_with(&format!("{size}-{modified}-")))
            {
                continue;
            }
            let Ok((hash, _)) = crate::fingerprint::of_file(&origin.path) else { continue };
            let version = format!("{size}-{modified}-{hash}");
            let path = origin.path.to_string_lossy().into_owned();
            if hash == origin.hash {
                // Enregistré sans changement : seule la date est à retenir.
                self.conn.execute(
                    "UPDATE file_origins SET size=?1, modified=?2 WHERE path=?3",
                    params![size, modified, path],
                )?;
                continue;
            }
            if among.is_none() && origin.ignored.ends_with(&format!("-{hash}")) {
                self.conn.execute("UPDATE file_origins SET ignored=?1 WHERE path=?2", params![version, path])?;
                continue;
            }
            found.push(Changed {
                title: title.clone(),
                modified_at: DateTime::from_timestamp(modified, 0).unwrap_or_else(Utc::now),
                version,
                origin,
            });
        }
        Ok(found)
    }

    /// « Ignorer cette version » : reproposé seulement si le fichier change encore.
    pub fn ignore_version(&self, changed: &Changed) -> Result<()> {
        self.conn.execute(
            "UPDATE file_origins SET ignored=?1 WHERE path=?2",
            params![changed.version, changed.origin.path.to_string_lossy()],
        )?;
        Ok(())
    }

    /// Remplace les pages de l'ancienne version par celles de la nouvelle, à la
    /// même place, puis efface l'ancienne. Les pages venues d'ailleurs (scans ou
    /// fichiers ajoutés) ne bougent pas.
    pub fn apply_update(&self, document: &mut Document, update: &Update) -> Result<()> {
        let old_file = &update.origin.file;
        let mut updated = document.clone();
        let is_old = |page: &Page| update.replaced.contains(&page.id);
        let position = updated.pages.iter().position(is_old).unwrap_or(updated.pages.len());
        let removed: Vec<Page> = updated.pages.iter().filter(|p| is_old(p)).cloned().collect();
        updated.pages.retain(|page| !is_old(page));
        updated.pages.splice(position..position, update.pages.iter().cloned());
        let was_source = updated.source_pdf.as_ref() == Some(old_file);
        if was_source {
            updated.source_pdf = Some(update.file.clone());
        }
        updated.modified_at = Utc::now();
        let transaction = self.conn.unchecked_transaction()?;
        self.save_document(&updated)?;
        let ids: Vec<String> = update.pages.iter().map(|page| page.id.clone()).collect();
        self.record_origin(&updated.id, &update.origin.path, &update.file, &ids, (update.size, update.modified))?;
        self.conn.execute(
            "DELETE FROM file_fingerprints WHERE document_id=?1 AND file IN (?2,?3)",
            params![updated.id, old_file, update.file],
        )?;
        transaction.commit()?;
        *document = updated;

        // La nouvelle version est enregistrée : l'ancienne peut partir, et la
        // copie du fichier reprend le nom de la précédente.
        remove_pages(&self.root, &removed);
        let folder = self.root.join("pages");
        let _ = std::fs::remove_file(folder.join(old_file));
        let in_originals = old_file.starts_with(&format!("{}/{}/", document.id, crate::pages::ORIGINALS));
        if in_originals && !folder.join(old_file).exists() && std::fs::rename(folder.join(&update.file), folder.join(old_file)).is_ok() {
            self.conn.execute(
                "UPDATE file_origins SET file=?1 WHERE document_id=?2 AND file=?3",
                params![old_file, document.id, update.file],
            )?;
            if was_source {
                document.source_pdf = Some(old_file.clone());
                self.save_document(document)?;
            }
        }
        Ok(())
    }

    /// Retrouve dans des dossiers les fichiers déjà importés (même contenu) dont
    /// l'emplacement n'est pas connu ou n'existe plus. Renvoie (fichiers reliés,
    /// fichiers examinés).
    pub fn link_originals(&self, folders: &[PathBuf]) -> Result<(usize, usize)> {
        self.index_fingerprints()?;
        let located: HashSet<(String, String)> = self
            .origins()?
            .into_iter()
            .filter(|origin| origin.path.is_file())
            .map(|origin| (origin.document_id, origin.file))
            .collect();
        let mut wanted: HashMap<i64, Vec<(String, String, String)>> = HashMap::new();
        let mut statement = self.conn.prepare("SELECT size,hash,document_id,file FROM file_fingerprints WHERE document_id IN (SELECT id FROM documents WHERE deleted_at='')")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, i64>(0)?, (row.get(1)?, row.get(2)?, row.get(3)?))))?;
        for row in rows {
            let (size, entry): (i64, (String, String, String)) = row?;
            if !located.contains(&(entry.1.clone(), entry.2.clone())) {
                wanted.entry(size).or_default().push(entry);
            }
        }
        let pages_known: HashMap<(String, String), Vec<String>> =
            self.origins()?.into_iter().map(|o| ((o.document_id, o.file), o.pages)).collect();
        let (files, _) = crate::pages::importable_files(folders);
        let mut linked = 0;
        for path in &files {
            if path.starts_with(&self.root) {
                continue;
            }
            let Some(stat) = stat(path) else { continue };
            // Seuls les fichiers d'une taille connue sont lus.
            let Some(entries) = wanted.get_mut(&stat.0).filter(|entries| !entries.is_empty()) else { continue };
            let Ok((hash, _)) = crate::fingerprint::of_file(path) else { continue };
            let Some(index) = entries.iter().position(|entry| entry.0 == hash) else { continue };
            let (_, document_id, file) = entries.remove(index);
            let pages = pages_known.get(&(document_id.clone(), file.clone())).cloned().unwrap_or_default();
            self.record_origin(&document_id, path, &file, &pages, stat)?;
            linked += 1;
        }
        Ok((linked, files.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_image(path: &Path, color: [u8; 3]) {
        image::RgbImage::from_pixel(60, 80, image::Rgb(color)).save(path).unwrap();
    }

    fn touch(path: &Path, seconds: u64) {
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
        std::fs::File::options().write(true).open(path).unwrap().set_modified(time).unwrap();
    }

    fn import(root: &Path, path: &Path) -> Document {
        crate::pages::import_files(&[path.to_path_buf()], root, None, OcrLanguage::French).unwrap().documents.remove(0)
    }

    fn update(store: &Store, document: &mut Document) -> Result<Update> {
        let changed = store.changed_originals()?.remove(0);
        let update =
            prepare_update(&store.root, &changed, document, OcrLanguage::French, (1, 1), &mut |_| true)?.context("annulé")?;
        store.apply_update(document, &update)?;
        Ok(update)
    }

    #[test]
    fn un_original_modifie_remplace_ses_pages_sur_place() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = Store::open(base.path().to_path_buf()).unwrap();
        let (first, second) = (disk.path().join("plan.png"), disk.path().join("annexe.png"));
        write_image(&first, [10, 10, 10]);
        write_image(&second, [200, 0, 0]);
        let mut doc = import(base.path(), &first);
        crate::pages::append_files(&[second.clone()], base.path(), &mut doc, OcrLanguage::French).unwrap();
        doc.title = "Mon titre".into();
        store.save_document(&doc).unwrap();
        assert!(store.changed_originals().unwrap().is_empty());

        // Même contenu, autre date : rien à proposer.
        touch(&first, 1_700_000_000);
        assert!(store.changed_originals().unwrap().is_empty());

        write_image(&first, [240, 240, 10]);
        touch(&first, 1_700_000_100);
        let (old, annex) = (doc.pages[0].clone(), doc.pages[1].id.clone());
        update(&store, &mut doc).unwrap();
        assert_eq!(doc.pages.len(), 2);
        assert_ne!(doc.pages[0].id, old.id);
        assert_eq!(doc.pages[1].id, annex);
        assert!(!store.page_path(&old).exists() && store.page_path(&doc.pages[0]).is_file());
        let stored = store.documents().unwrap().remove(0);
        assert_eq!(stored.title, "Mon titre");
        assert_eq!(stored.pages[0].id, doc.pages[0].id);
        // La copie conservée est la nouvelle version, sous le même nom.
        let names: Vec<String> = crate::pages::originals(base.path(), &doc)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["annexe.png", "plan.png"]);
        assert!(store.changed_originals().unwrap().is_empty());
        assert_eq!(store.find_duplicates(&[first.clone()]).unwrap().len(), 1);

        // Une seconde modification est proposée à son tour.
        write_image(&first, [0, 90, 0]);
        touch(&first, 1_700_000_200);
        update(&store, &mut doc).unwrap();
        assert_eq!(doc.pages[1].id, annex);
    }

    #[test]
    fn une_version_ignoree_n_est_plus_proposee() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = Store::open(base.path().to_path_buf()).unwrap();
        let file = disk.path().join("a.png");
        write_image(&file, [1, 2, 3]);
        let doc = import(base.path(), &file);
        write_image(&file, [100, 2, 3]);
        touch(&file, 1_700_000_000);
        let changed = store.changed_originals().unwrap();
        assert_eq!(changed[0].title, doc.title);
        store.ignore_version(&changed[0]).unwrap();
        assert!(store.changed_originals().unwrap().is_empty());
        touch(&file, 1_700_000_050);
        assert!(store.changed_originals().unwrap().is_empty());
        // À l'import, l'utilisateur redonne ce fichier : on le lui signale quand même.
        assert_eq!(store.changed_among(&[file.clone()]).unwrap().len(), 1);
        write_image(&file, [100, 200, 3]);
        touch(&file, 1_700_000_100);
        assert_eq!(store.changed_originals().unwrap().len(), 1);
        // Fichier déplacé ou disque débranché : rien.
        std::fs::remove_file(&file).unwrap();
        assert!(store.changed_originals().unwrap().is_empty());
    }

    #[test]
    fn un_ancien_document_est_relie_a_son_fichier() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = Store::open(base.path().to_path_buf()).unwrap();
        let file = disk.path().join("a.png");
        write_image(&file, [1, 2, 3]);
        let mut doc = import(base.path(), &file);
        store.conn.execute("DELETE FROM file_origins", []).unwrap();
        assert_eq!(store.link_originals(&[disk.path().to_path_buf()]).unwrap(), (1, 1));
        assert_eq!(store.link_originals(&[disk.path().to_path_buf()]).unwrap(), (0, 1));
        write_image(&file, [250, 2, 3]);
        touch(&file, 1_700_000_000);
        update(&store, &mut doc).unwrap();
        assert_eq!(doc.pages.len(), 1);

        // Pages ajoutées depuis : on ne devine pas lesquelles remplacer.
        store.conn.execute("UPDATE file_origins SET pages='[]'", []).unwrap();
        let mut extra = doc.pages[0].clone();
        extra.id = "ajoutee".into();
        doc.pages.push(extra);
        store.save_document(&doc).unwrap();
        write_image(&file, [0, 0, 255]);
        touch(&file, 1_700_000_100);
        let before = crate::pages::originals(base.path(), &doc);
        assert!(update(&store, &mut doc).is_err());
        assert_eq!(doc.pages.len(), 2);
        assert_eq!(crate::pages::originals(base.path(), &doc), before);
    }

    #[test]
    fn la_fusion_garde_l_emplacement() {
        let (base, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let store = Store::open(base.path().to_path_buf()).unwrap();
        std::fs::create_dir(disk.path().join("b")).unwrap();
        let (a, b) = (disk.path().join("x.png"), disk.path().join("b").join("x.png"));
        write_image(&a, [1, 2, 3]);
        write_image(&b, [90, 2, 3]);
        let (first, second) = (import(base.path(), &a), import(base.path(), &b));
        let mut merged = store.merge_documents(&first.id, &[second.id.clone()]).unwrap();
        write_image(&b, [90, 200, 3]);
        touch(&b, 1_700_000_000);
        update(&store, &mut merged).unwrap();
        assert_eq!(merged.pages[0].id, first.pages[0].id);
        assert_ne!(merged.pages[1].id, second.pages[0].id);
        assert_eq!(crate::pages::originals(base.path(), &merged).len(), 2);
    }
}
