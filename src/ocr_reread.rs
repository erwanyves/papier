use crate::model::{Document, OcrLanguage};
use crate::store::Store;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

#[derive(Default, Debug)]
pub struct Report {
    pub processed: usize,
    pub updated: usize,
    pub kept: usize,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

pub enum Event {
    Started {
        total: usize,
    },
    Progress {
        done: usize,
        total: usize,
        current: String,
        document: String,
        page: String,
        previous: String,
        text: Option<String>,
    },
    Done(Report),
}

pub fn alphanumeric_count(text: &str) -> usize {
    text.chars().filter(|character| character.is_alphanumeric()).count()
}

pub fn preferred_text(old: &str, new: &str) -> Option<String> {
    (alphanumeric_count(new) > alphanumeric_count(old)).then(|| new.to_string())
}

/// Re-reads copied page images only. Paperwork's source library is never opened here.
pub fn run(
    documents: Vec<Document>,
    root: PathBuf,
    language: OcrLanguage,
    sender: Sender<Event>,
    cancel: Arc<AtomicBool>,
) {
    let total = documents.iter().map(|document| document.pages.len()).sum();
    let _ = sender.send(Event::Started { total });
    let mut report = Report::default();
    let store = match Store::open(root.clone()) {
        Ok(store) => store,
        Err(error) => {
            report.errors.push(crate::t!("Storage unavailable: {error}", error = error));
            let _ = sender.send(Event::Done(report));
            return;
        }
    };
    // Read Windows' actual limit once per batch. The fallback is conservative.
    let max_dimension = crate::platform::ocr_max_dimension().unwrap_or(2600);
    for document in documents {
        for (index, page) in document.pages.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                let _ = sender.send(Event::Done(report));
                return;
            }
            let current = format!("{} · {}", document.title, crate::t!("page {number}", number = index + 1));
            let path = root.join("pages").join(&page.image);
            let mut saved_text = None;
            match crate::platform::ocr_turned_with_limit(&path, page.rotation, language, max_dimension) {
                Ok((text, _engine)) => {
                    match store.save_reread_text(&page.id, &page.ocr, &text) {
                        Ok(true) => {
                            report.updated += 1;
                            saved_text = Some(text);
                        }
                        Ok(false) => report.kept += 1,
                        Err(error) => report
                            .errors
                            .push(crate::t!("{page}: could not save: {error}", page = current, error = error)),
                    }
                }
                Err(error) => report.errors.push(format!("{current} : {error}")),
            }
            report.processed += 1;
            let _ = sender.send(Event::Progress {
                done: report.processed,
                total,
                current,
                document: document.id.clone(),
                page: page.id.clone(),
                previous: page.ocr.clone(),
                text: saved_text,
            });
        }
    }
    let _ = sender.send(Event::Done(report));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_richer_text_replaces_the_old_one() {
        assert_eq!(alphanumeric_count("Ancien texte : 2013 !"), 15);
        assert_eq!(preferred_text("ancien", "plus"), None);
        assert_eq!(preferred_text("texte riche", "..."), None);
        assert_eq!(preferred_text("texte existant", ""), None);
        assert_eq!(preferred_text("haut", "La page entière"), Some("La page entière".into()));
        assert_eq!(preferred_text("", "Été 2026"), Some("Été 2026".into()));
    }

    #[test]
    fn cancellation_before_the_first_page_changes_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let mut document = Document::new("Paperwork");
        document.pages.push(crate::model::Page {
            id: "page".into(),
            image: "page.png".into(),
            ocr: "Texte original".into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 10,
            height: 10,
        });
        Store::open(folder.path().to_path_buf()).unwrap()
            .save_paperwork_document(&document, "source-test").unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        run(
            vec![document],
            folder.path().to_path_buf(),
            OcrLanguage::French,
            sender,
            Arc::new(AtomicBool::new(true)),
        );
        let report = loop {
            match receiver.recv().unwrap() {
                Event::Done(report) => break report,
                Event::Progress { .. } => panic!("Aucune page ne doit être traitée"),
                Event::Started { .. } => {}
            }
        };
        assert!(report.cancelled);
        assert_eq!(report.processed, 0);
        let saved = Store::open(folder.path().to_path_buf()).unwrap().documents().unwrap();
        assert_eq!(saved[0].pages[0].ocr, "Texte original");
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "OCR Windows requis")]
    fn two_real_sample_pages_report_progress_and_save_each_result() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_path_buf();
        let mut document = Document::new("Deux pages Paperwork");
        for index in 0..2 {
            let id = format!("sample-{index}");
            let image = image::DynamicImage::ImageRgb8(crate::pdf::sample_page(index + 1));
            let (name, width, height) = crate::pages::save_page_image(
                &root,
                &document.id,
                &id,
                &image,
            ).unwrap();
            document.pages.push(crate::model::Page {
                id,
                image: name,
                ocr: if index == 0 {
                    "PAPIER".into()
                } else {
                    "Ancien texte volontairement beaucoup plus complet que la reconnaissance. ".repeat(40)
                },
                rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0],
                width,
                height,
            });
        }
        let second_old = document.pages[1].ocr.clone();
        println!("Limite OCR Windows : {} pixels", crate::platform::ocr_max_dimension().unwrap());
        Store::open(root.clone()).unwrap()
            .save_paperwork_document(&document, "deux-pages-test").unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        run(
            vec![document.clone()],
            root.clone(),
            OcrLanguage::FrenchAndEnglish,
            sender,
            Arc::new(AtomicBool::new(false)),
        );
        let mut progress = Vec::new();
        let report = loop {
            match receiver.recv().unwrap() {
                Event::Started { total } => assert_eq!(total, 2),
                Event::Progress { done, total, text, .. } => {
                    println!("RELECTURE page {done}/{total} : {text:?}");
                    assert_eq!(total, 2);
                    if done == 1 {
                        println!("Première page améliorée : {}", text.is_some());
                    } else {
                        println!("Deuxième page conservée : {}", text.is_none());
                    }
                    progress.push(done);
                }
                Event::Done(report) => break report,
            }
        };
        assert_eq!(progress, vec![1, 2], "La progression arrive page par page");
        println!("Bilan OCR Windows : {report:?}");
        assert_eq!(report.processed, 2);
        assert_eq!((report.updated, report.kept), (1, 1));
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        assert!(!report.cancelled);
        let saved = Store::open(root).unwrap().documents().unwrap();
        assert!(alphanumeric_count(&saved[0].pages[0].ocr) > alphanumeric_count("PAPIER"));
        assert_eq!(saved[0].pages[1].ocr, second_old);
    }
}
