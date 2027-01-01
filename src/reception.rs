//! Documents envoyés depuis le téléphone (application Papier pour Android).
//!
//! Le téléphone n'écrit jamais dans la base : il dépose chaque envoi dans un
//! dossier à part du NAS, `_envois-du-telephone/<identifiant>/`, à côté de la
//! copie de la base. `envoi.json`, écrit en dernier, marque un envoi complet.
//! Papier l'importe (un envoi = un document), puis range ce dossier dans la
//! `_corbeille` du NAS. L'identifiant est noté dans la base : un envoi déjà
//! importé n'est jamais importé deux fois, même si le rangement a échoué.
use crate::model::{Document, OcrLanguage};
use crate::pages::{ImportProgress, ImportReport};
use crate::store::Store;
use crate::t;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

pub const FOLDER: &str = "_envois-du-telephone";
const MANIFEST: &str = "envoi.json";

#[derive(Deserialize)]
struct Manifest {
    format: u32,
    #[serde(default)]
    titre: String,
    fichiers: Vec<ManifestFile>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
struct ManifestFile {
    nom: String,
    taille: u64,
}

/// Envoi complet, prêt à importer.
#[derive(Clone, Debug, PartialEq)]
pub struct Send {
    /// Dossier de l'envoi sur le NAS.
    pub folder: PathBuf,
    pub title: String,
    files: Vec<ManifestFile>,
}

impl Send {
    fn id(&self) -> String {
        self.folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
    }
}

/// Un nom de fichier simple, d'un type que Papier sait importer.
fn acceptable(name: &str) -> bool {
    let path = Path::new(name);
    !name.contains(['/', '\\', ':'])
        && path.file_name().is_some_and(|file| file.to_str() == Some(name))
        && path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| crate::office::ALL_IMPORT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

fn read_send(folder: &Path) -> Option<Send> {
    let text = std::fs::read_to_string(folder.join(MANIFEST)).ok()?;
    let manifest: Manifest = serde_json::from_str(&text).ok()?;
    if manifest.format != 1 || manifest.fichiers.is_empty() || !manifest.fichiers.iter().all(|f| acceptable(&f.nom)) {
        return None;
    }
    let complete = manifest
        .fichiers
        .iter()
        .all(|f| std::fs::metadata(folder.join(&f.nom)).is_ok_and(|m| m.is_file() && m.len() == f.taille));
    complete.then(|| Send { folder: folder.to_path_buf(), title: manifest.titre.trim().to_string(), files: manifest.fichiers })
}

/// Envois complets qui attendent à côté de la copie `reference`, dans l'ordre
/// où le téléphone les a nommés (date d'abord).
pub fn waiting(reference: &Path) -> Vec<Send> {
    let Ok(entries) = std::fs::read_dir(reference.join(FOLDER)) else { return Vec::new() };
    let mut sends: Vec<Send> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter_map(|path| read_send(&path))
        .collect();
    sends.sort_by(|a, b| a.folder.cmp(&b.folder));
    sends
}

/// Résultat de l'import des envois.
pub struct Outcome {
    pub report: ImportReport,
    /// Envois dont tous les fichiers étaient déjà dans la base (titre du document).
    pub known: Vec<String>,
    /// Envois impossibles à importer, laissés sur le NAS.
    pub failed: Vec<(Send, String)>,
}

/// Importe les envois dans la base `root`. Un envoi en échec ou annulé reste
/// entier sur le NAS, et rien de lui n'est gardé dans la base.
pub fn import(
    root: &Path,
    sends: &[Send],
    language: OcrLanguage,
    progress: &mut dyn FnMut(&ImportProgress) -> bool,
) -> Result<Outcome> {
    let store = Store::open(root.to_path_buf())?;
    let report = ImportReport { documents: Vec::new(), ocr_done: 0, ocr_failed: 0, cancelled: false };
    let mut outcome = Outcome { report, known: Vec::new(), failed: Vec::new() };
    for send in sends {
        if !store.phone_send_received(&send.id())? {
            let mut document = Document::new(if send.title.is_empty() { t!("Document from the phone").to_string() } else { send.title.clone() });
            match receive(root, &store, send, &mut document, language, progress) {
                Ok(Received::New) => {
                    let blank = document.pages.iter().filter(|page| page.ocr.trim().is_empty()).count();
                    outcome.report.ocr_done += document.pages.len() - blank;
                    outcome.report.ocr_failed += blank;
                    outcome.report.documents.push(document);
                }
                Ok(Received::Known(title)) => outcome.known.push(title),
                Ok(Received::Later) => continue,
                Ok(Received::Cancelled) => {
                    let _ = std::fs::remove_dir_all(root.join("pages").join(&document.id));
                    outcome.report.cancelled = true;
                    break;
                }
                Err(error) => {
                    let _ = std::fs::remove_dir_all(root.join("pages").join(&document.id));
                    outcome.failed.push((send.clone(), format!("{error:#}")));
                    continue;
                }
            }
        }
        // Échec du rangement : l'identifiant noté dans la base évite un doublon.
        if let Err(error) = put_away(send) {
            crate::report::background("phone folder", &error);
        }
    }
    Ok(outcome)
}

enum Received {
    New,
    Known(String),
    /// NAS coupé pendant la lecture : nouvel essai à la prochaine synchronisation.
    Later,
    Cancelled,
}

fn receive(
    root: &Path,
    store: &Store,
    send: &Send,
    document: &mut Document,
    language: OcrLanguage,
    progress: &mut dyn FnMut(&ImportProgress) -> bool,
) -> Result<Received> {
    // Copie locale d'abord : une coupure du réseau ne laisse pas un document à moitié lu.
    let work = std::env::temp_dir().join(format!("papier-telephone-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&work)?;
    let result = (|| {
        let mut files = Vec::new();
        for file in &send.files {
            let local = work.join(&file.nom);
            if crate::reference::copy_content(&send.folder.join(&file.nom), &local).is_err()
                || std::fs::metadata(&local).map(|m| m.len()).ok() != Some(file.taille)
            {
                return Ok(Received::Later);
            }
            files.push(local);
        }
        let duplicates = store.find_duplicates(&files)?;
        if files.iter().all(|file| duplicates.iter().any(|d| &d.path == file)) {
            store.record_phone_send(&send.id())?;
            return Ok(Received::Known(duplicates[0].title.clone()));
        }
        for (index, file) in files.iter().enumerate() {
            let (finished, _) = crate::pages::append_file(file, root, document, language, (index + 1, files.len()), progress)?;
            if !finished {
                return Ok(Received::Cancelled);
            }
        }
        document.modified_at = chrono::Utc::now();
        store.save_document(document)?;
        store.record_phone_send(&send.id())?;
        Ok(Received::New)
    })();
    let _ = std::fs::remove_dir_all(&work);
    result
}

/// Range l'envoi importé dans la corbeille du NAS, comme les fichiers retirés
/// par une synchronisation.
fn put_away(send: &Send) -> Result<()> {
    let reference = send.folder.parent().and_then(Path::parent).context("no parent")?;
    let day = chrono::Local::now().format("%Y-%m-%d_%H%M%S").to_string();
    let target = reference.join(crate::reference::TRASH).join(day).join(FOLDER);
    std::fs::create_dir_all(&target)?;
    let free = (1..)
        .map(|n| target.join(if n == 1 { send.id() } else { format!("{} ({n})", send.id()) }))
        .find(|path| !path.exists())
        .context("no free name")?;
    std::fs::rename(&send.folder, free)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn deposit(reference: &Path, id: &str, title: &str, files: &[(&str, &[u8])]) -> PathBuf {
        let folder = reference.join(FOLDER).join(id);
        std::fs::create_dir_all(&folder).unwrap();
        let mut list = Vec::new();
        for (name, bytes) in files {
            std::fs::write(folder.join(name), bytes).unwrap();
            list.push(serde_json::json!({"nom": name, "taille": bytes.len()}));
        }
        let manifest = serde_json::json!({"format": 1, "titre": title, "fichiers": list});
        std::fs::write(folder.join(MANIFEST), manifest.to_string()).unwrap();
        folder
    }

    #[test]
    fn envoi_importe_une_seule_fois_puis_range() {
        let dir = tempfile::tempdir().unwrap();
        let (root, nas) = (dir.path().join("base"), dir.path().join("nas"));
        let run = || import(&root, &waiting(&nas), OcrLanguage::French, &mut |_| true).unwrap();
        let folder = deposit(&nas, "2027-01-01_200000_a", "Courrier", &[("01.txt", b"Premiere page"), ("02.txt", b"Seconde page")]);
        let outcome = run();
        assert!(outcome.failed.is_empty() && outcome.known.is_empty());
        let store = Store::open(root.clone()).unwrap();
        let documents = store.documents().unwrap();
        assert_eq!(documents.len(), 1, "un envoi = un document");
        assert_eq!(documents[0].title, "Courrier");
        assert_eq!(documents[0].pages.len(), 2);
        assert!(documents[0].pages[0].ocr.contains("Premiere"));
        assert!(!folder.exists());
        assert!(nas.join("_corbeille").is_dir());
        // Rangement manqué la première fois : pas de doublon.
        deposit(&nas, "2027-01-01_200000_a", "Courrier", &[("01.txt", b"autre")]);
        run();
        // Même fichiers renvoyés sous un autre identifiant : déjà dans la base.
        deposit(&nas, "2027-01-01_210000_b", "Encore", &[("01.txt", b"Premiere page")]);
        assert_eq!(run().known, ["Courrier"]);
        assert_eq!(store.documents().unwrap().len(), 1);
        assert!(waiting(&nas).is_empty());
    }

    #[test]
    fn envois_incomplets_ou_douteux_ignores() {
        let dir = tempfile::tempdir().unwrap();
        let nas = dir.path();
        assert!(waiting(nas).is_empty());
        let folder = deposit(nas, "a", "", &[("a.txt", b"abc")]);
        assert_eq!(waiting(nas).len(), 1);
        std::fs::write(folder.join("a.txt"), "ab").unwrap();
        assert!(waiting(nas).is_empty(), "taille différente : envoi pas fini");
        std::fs::remove_file(folder.join(MANIFEST)).unwrap();
        assert!(waiting(nas).is_empty());
        for name in ["../a.txt", "..\\a.txt", "C:a.txt", "a.exe", ""] {
            assert!(!acceptable(name), "{name}");
        }
        assert!(acceptable("photo 01.JPG"));
    }

    #[test]
    fn fichier_illisible_reste_sur_le_nas() {
        let dir = tempfile::tempdir().unwrap();
        let (root, nas) = (dir.path().join("base"), dir.path().join("nas"));
        let bad = deposit(&nas, "a", "Abîmé", &[("a.txt", b"bon"), ("b.pdf", b"pas un pdf")]);
        deposit(&nas, "b", "Bon", &[("c.txt", b"texte")]);
        let outcome = import(&root, &waiting(&nas), OcrLanguage::French, &mut |_| true).unwrap();
        assert_eq!(outcome.failed.len(), 1);
        assert_eq!(outcome.report.documents.len(), 1);
        assert!(bad.exists());
        let store = Store::open(root.clone()).unwrap();
        assert_eq!(store.documents().unwrap().len(), 1);
        assert_eq!(std::fs::read_dir(root.join("pages")).unwrap().count(), 1, "rien ne reste de l'envoi en échec");
        // Annulé : rien n'est gardé, l'envoi reste.
        deposit(&nas, "c", "Annulé", &[("d.txt", b"autre texte")]);
        let sends: Vec<Send> = waiting(&nas).into_iter().filter(|s| s.title == "Annulé").collect();
        assert!(import(&root, &sends, OcrLanguage::French, &mut |_| false).unwrap().report.cancelled);
        assert_eq!(store.documents().unwrap().len(), 1);
        assert!(sends[0].folder.exists());
    }
}
