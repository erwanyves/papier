//! Glisser un document (ou une seule page) hors de Papier : le PDF est fabriqué
//! dans un dossier temporaire, puis confié au glisser-déposer de Windows (OLE),
//! si bien qu'on peut le poser dans l'Explorateur, un courriel, un autre logiciel…
//!
//! egui ne sait que recevoir des fichiers : le départ du glisser passe donc par
//! l'API du Shell (`SHDoDragDrop`), qui fournit elle-même l'objet de données
//! « fichier » et l'image qui suit la souris.

use crate::model::Document;
use anyhow::Result;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Un glisser vient de se terminer : Windows a gardé pour lui le relâchement du
/// bouton, egui doit l'apprendre (voir `after_drag`).
static RELEASE_PENDING: AtomicBool = AtomicBool::new(false);

/// Dossier où sont fabriqués les PDF glissés (un sous-dossier par glisser).
pub fn folder() -> PathBuf {
    std::env::temp_dir().join("Papier-glisser")
}

/// Fichier fabriqué par Papier pour un glisser (à ne pas réimporter s'il est
/// lâché sur Papier lui-même) ?
pub fn is_own_file(path: &Path) -> bool {
    path.starts_with(folder())
}

/// Nom de fichier lisible tiré du titre : accents et espaces conservés, seuls
/// les caractères interdits par Windows sont remplacés.
fn file_name(title: &str, page: Option<usize>) -> String {
    let clean: String = title
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c })
        .collect();
    let mut clean = clean.trim().trim_end_matches('.').trim().to_string();
    if clean.chars().count() > 120 {
        clean = clean.chars().take(120).collect::<String>().trim_end().to_string();
    }
    if clean.is_empty() {
        clean = "Document".into();
    }
    match page {
        Some(i) => format!("{clean} - {}.pdf", crate::t!("page {number}", number = i + 1)),
        None => format!("{clean}.pdf"),
    }
}

/// Retire les glisser de plus d'un jour (les applications qui ont reçu le PDF
/// ont eu tout le temps de le copier).
fn cleanup(base: &Path) {
    let Ok(entries) = std::fs::read_dir(base) else { return };
    let day = std::time::Duration::from_secs(24 * 3600);
    for entry in entries.flatten() {
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > day);
        if old {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// Fabrique le PDF du document entier (`page` = None) ou d'une seule page, avec
/// rotations et cadrage appliqués, comme l'export.
pub fn prepare(root: &Path, doc: &Document, page: Option<usize>, searchable: bool) -> Result<PathBuf> {
    let base = folder();
    cleanup(&base);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or_default();
    let dir = base.join(stamp.to_string());
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(file_name(&doc.title, page));
    match page {
        Some(i) => {
            let mut single = doc.clone();
            single.pages = doc.pages.get(i).cloned().into_iter().collect();
            anyhow::ensure!(!single.pages.is_empty(), crate::t!("Page not found."));
            crate::pages::export_document(root, &single, &path, searchable)?;
        }
        None => crate::pages::export_document(root, doc, &path, searchable)?,
    }
    Ok(path)
}

/// Lance le glisser-déposer Windows du fichier. Bloque jusqu'au dépôt (ou à
/// l'abandon, touche Échap) ; vrai si le fichier a été déposé quelque part.
#[cfg(windows)]
pub fn start(path: &Path) -> Result<bool> {
    use windows::core::HSTRING;
    use windows::Win32::System::Com::IDataObject;
    use windows::Win32::System::Ole::{IDropSource, OleInitialize, DROPEFFECT_COPY};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows::Win32::UI::Shell::{BHID_DataObject, IShellItem, SHCreateItemFromParsingName, SHDoDragDrop};
    unsafe {
        // Déjà fait par la fenêtre (dépôt de fichiers) : sans effet dans ce cas.
        let _ = OleInitialize(None);
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None)?;
        let data: IDataObject = item.BindToHandler(None, &BHID_DataObject)?;
        let window = GetActiveWindow();
        let window = (!window.is_invalid()).then_some(window);
        RELEASE_PENDING.store(true, Ordering::SeqCst);
        // Source par défaut du Shell : Échap annule, le bouton relâché dépose.
        let effect = SHDoDragDrop(window, &data, None::<&IDropSource>, DROPEFFECT_COPY)?;
        Ok(effect.0 != 0)
    }
}

#[cfg(not(windows))]
pub fn start(_path: &Path) -> Result<bool> {
    anyhow::bail!(crate::t!("Dragging to another application is only available on Windows."))
}

/// À appeler au début de chaque image (crochet d'entrée d'eframe) : rend à egui
/// le relâchement du bouton gardé par Windows pendant le glisser, et ignore le
/// PDF glissé s'il a été lâché sur Papier lui-même.
pub fn after_drag(raw: &mut egui::RawInput, pointer: Option<egui::Pos2>) {
    raw.hovered_files.retain(|f| !f.path.as_deref().is_some_and(is_own_file));
    raw.dropped_files.retain(|f| !f.path.as_deref().is_some_and(is_own_file));
    if RELEASE_PENDING.swap(false, Ordering::SeqCst) {
        let pos = pointer.unwrap_or_default();
        raw.events.push(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: raw.modifiers,
        });
        raw.events.push(egui::Event::PointerGone);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_names() {
        assert_eq!(file_name("Facture EDF : mars", None), "Facture EDF _ mars.pdf");
        assert_eq!(file_name("Reçu", Some(1)), "Reçu - page 2.pdf");
        assert_eq!(file_name("  ...  ", None), "Document.pdf");
    }

    #[test]
    fn own_files_are_recognised() {
        assert!(is_own_file(&folder().join("123").join("a.pdf")));
        assert!(!is_own_file(Path::new("C:/autre/a.pdf")));
    }
}
