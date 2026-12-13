//! Export de plusieurs documents en une fois (sélection, collection, recherche
//! enregistrée) : un seul PDF avec un signet par document, un zip d'un PDF par
//! document, ou un zip des fichiers d'origine. Rien n'est modifié dans la base.

use crate::model::Document;
use anyhow::{bail, Context, Result};
use image::{DynamicImage, Rgb, RgbImage};
use std::io::Write;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Format {
    /// Un seul PDF, les documents à la suite.
    #[default]
    SinglePdf,
    /// Un zip, un PDF par document.
    ZipPdf,
    /// Un zip des fichiers d'origine (les scans en PDF).
    ZipOriginals,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Order {
    /// Date du document, la plus ancienne d'abord.
    #[default]
    OldestFirst,
    NewestFirst,
    /// Ordre de la liste (ou de la sélection).
    AsListed,
}

#[derive(Clone, Debug)]
pub struct Options {
    pub format: Format,
    pub order: Order,
    /// Une page de sommaire en tête (« 00 Sommaire.pdf » dans un zip).
    pub summary: bool,
    /// Couche de texte OCR dans les PDF produits.
    pub searchable: bool,
    /// Nom de l'ensemble (collection, recherche…) : titre du sommaire et du PDF.
    pub name: String,
}

/// Résultat : nombre de documents et de fichiers écrits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Report {
    pub documents: usize,
    pub files: usize,
}

/// Documents dans l'ordre demandé (tri stable : à date égale, ordre de la liste).
pub fn ordered(mut docs: Vec<Document>, order: Order) -> Vec<Document> {
    match order {
        Order::OldestFirst => docs.sort_by_key(|d| d.reference_date()),
        Order::NewestFirst => docs.sort_by_key(|d| std::cmp::Reverse(d.reference_date())),
        Order::AsListed => {}
    }
    docs
}

/// Nom de fichier lisible et valable sous Windows : « 2024-03-12 Acte de vente ».
pub fn file_stem(doc: &Document) -> String {
    let title: String = doc
        .title
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title: String = title.chars().take(90).collect();
    let title = title.trim_end_matches(['.', ' ']).to_string();
    let date = doc.reference_date().format("%Y-%m-%d");
    if title.is_empty() {
        date.to_string()
    } else {
        format!("{date} {title}")
    }
}

/// Nom proposé pour le fichier exporté (PDF ou zip), d'après le nom de l'ensemble.
pub fn suggested_name(name: &str, format: Format) -> String {
    let clean: String = name
        .chars()
        .map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { ' ' } else { c })
        .collect();
    let clean = clean.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = clean.trim_end_matches(['.', ' ']);
    let stem = if clean.is_empty() { crate::t!("Documents") } else { clean };
    match format {
        Format::SinglePdf => format!("{stem}.pdf"),
        _ => format!("{stem}.zip"),
    }
}

/// Nom unique dans le zip : « nom (2).pdf » si le nom est déjà pris.
fn unique(name: String, used: &mut std::collections::HashSet<String>) -> String {
    if used.insert(name.to_lowercase()) {
        return name;
    }
    let path = Path::new(&name);
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    let parent = path.parent().map(|p| p.to_string_lossy().into_owned()).filter(|p| !p.is_empty());
    for n in 2.. {
        let file = format!("{stem} ({n}){extension}");
        let candidate = match &parent {
            Some(parent) => format!("{parent}/{file}"),
            None => file,
        };
        if used.insert(candidate.to_lowercase()) {
            return candidate;
        }
    }
    unreachable!()
}

/// Lignes du sommaire par page.
const SUMMARY_ROWS: usize = 18;

/// Nombre de pages de sommaire pour `count` documents.
pub fn summary_page_count(count: usize) -> usize {
    count.div_ceil(SUMMARY_ROWS).max(1)
}

fn summary_fonts() -> Option<(ab_glyph::FontRef<'static>, ab_glyph::FontRef<'static>)> {
    let regular = ab_glyph::FontRef::try_from_slice(include_bytes!("../assets/fonts/Inter-Regular.ttf")).ok()?;
    let bold = ab_glyph::FontRef::try_from_slice(include_bytes!("../assets/fonts/Inter-SemiBold.ttf")).ok()?;
    Some((regular, bold))
}

/// Coupe un texte pour qu'il tienne dans `width` pixels (avec « … »).
fn fit(text: &str, font: &ab_glyph::FontRef<'_>, size: f32, width: u32) -> String {
    let measure = |t: &str| imageproc::drawing::text_size(ab_glyph::PxScale::from(size), font, t).0;
    if measure(text) <= width {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate = format!("{}…", chars.iter().collect::<String>().trim_end());
        if measure(&candidate) <= width {
            return candidate;
        }
    }
    "…".to_string()
}

/// Une ligne du sommaire : date, titre, étiquettes, et à droite la page
/// (PDF unique) ou le nom du fichier (zip).
pub struct SummaryLine {
    pub date: String,
    pub title: String,
    pub detail: String,
    pub page: Option<usize>,
}

/// Pages du sommaire (A4 à 150 ppp).
pub fn summary_images(name: &str, subtitle: &str, lines: &[SummaryLine]) -> Vec<DynamicImage> {
    const WIDTH: u32 = 1240;
    const HEIGHT: u32 = 1754;
    const MARGIN: i32 = 110;
    let black = Rgb([20u8, 20, 22]);
    let gray = Rgb([110u8, 110, 116]);
    let rule = Rgb([215u8, 215, 220]);
    let Some((regular, bold)) = summary_fonts() else {
        return Vec::new();
    };
    let draw = |image: &mut RgbImage, color: Rgb<u8>, x: i32, y: i32, size: f32, font: &ab_glyph::FontRef<'_>, text: &str| {
        imageproc::drawing::draw_text_mut(image, color, x, y, ab_glyph::PxScale::from(size), font, text);
    };
    let total_pages = summary_page_count(lines.len());
    let mut pages = Vec::new();
    for page in 0..total_pages {
        let mut image = RgbImage::from_pixel(WIDTH, HEIGHT, Rgb([255, 255, 255]));
        let mut y = MARGIN;
        let heading = fit(name, &bold, 46.0, WIDTH - 2 * MARGIN as u32);
        draw(&mut image, black, MARGIN, y, 46.0, &bold, &heading);
        y += 66;
        draw(&mut image, gray, MARGIN, y, 24.0, &regular, subtitle);
        if total_pages > 1 {
            let number = format!("{}/{}", page + 1, total_pages);
            let w = imageproc::drawing::text_size(ab_glyph::PxScale::from(24.0), &regular, &number).0 as i32;
            draw(&mut image, gray, WIDTH as i32 - MARGIN - w, y, 24.0, &regular, &number);
        }
        y += 64;
        for line in lines.iter().skip(page * SUMMARY_ROWS).take(SUMMARY_ROWS) {
            imageproc::drawing::draw_filled_rect_mut(
                &mut image,
                imageproc::rect::Rect::at(MARGIN, y).of_size(WIDTH - 2 * MARGIN as u32, 2),
                rule,
            );
            y += 16;
            draw(&mut image, gray, MARGIN, y + 2, 24.0, &regular, &line.date);
            let page_text = line.page.map(|p| crate::t!("p. {page}", page = p)).unwrap_or_default();
            let page_width = if page_text.is_empty() {
                0
            } else {
                imageproc::drawing::text_size(ab_glyph::PxScale::from(26.0), &regular, &page_text).0 as i32
            };
            let title_x = MARGIN + 190;
            let title_width = (WIDTH as i32 - MARGIN - title_x - page_width - 24).max(100) as u32;
            draw(&mut image, black, title_x, y, 28.0, &bold, &fit(&line.title, &bold, 28.0, title_width));
            if !page_text.is_empty() {
                draw(&mut image, black, WIDTH as i32 - MARGIN - page_width, y + 2, 26.0, &regular, &page_text);
            }
            if !line.detail.is_empty() {
                draw(&mut image, gray, title_x, y + 38, 22.0, &regular, &fit(&line.detail, &regular, 22.0, title_width));
            }
            y += 70;
        }
        pages.push(DynamicImage::ImageRgb8(image));
    }
    pages
}

fn tag_names(doc: &Document) -> String {
    doc.tags.iter().map(|t| t.name.as_str()).collect::<Vec<_>>().join(" · ")
}

fn date_text(doc: &Document) -> String {
    doc.reference_date().format(crate::t!("%Y-%m-%d")).to_string()
}

fn subtitle(docs: &[Document]) -> String {
    let pages: usize = docs.iter().map(|d| d.pages.len()).sum();
    crate::t!(
        "Exported on {date} · {count} document(s) · {pages} page(s)",
        date = crate::model::long_date(chrono::Utc::now()),
        count = docs.len(),
        pages = pages
    )
}

/// Pages d'un document, prêtes pour le PDF (rotation et recadrage appliqués).
fn document_specs(root: &Path, doc: &Document) -> Result<Vec<crate::pdf::PageSpec>> {
    doc.pages
        .iter()
        .map(|page| {
            let path = root.join("pages").join(&page.image);
            let image = image::open(&path).with_context(|| crate::t!("Could not read {file}", file = path.display()))?;
            crate::pdf::page_spec(&crate::pages::transformed(&image, page))
        })
        .collect()
}

fn summary_specs(images: &[DynamicImage]) -> Result<Vec<crate::pdf::PageSpec>> {
    images.iter().map(crate::pdf::page_spec).collect()
}

fn cancelled(cancel: &AtomicBool) -> Result<()> {
    if cancel.load(Ordering::Relaxed) {
        bail!(crate::t!("Export cancelled."));
    }
    Ok(())
}

/// Exporte `docs` (déjà dans l'ordre voulu) vers `destination` (fichier .pdf
/// ou .zip). `progress(fait, total)` est appelé après chaque document.
pub fn export(
    root: &Path,
    docs: &[Document],
    options: &Options,
    destination: &Path,
    progress: &dyn Fn(usize, usize),
    cancel: &AtomicBool,
) -> Result<Report> {
    let docs: Vec<&Document> = docs.iter().filter(|d| !d.pages.is_empty() || options.format == Format::ZipOriginals).collect();
    if docs.is_empty() {
        bail!(crate::t!("No document to export."));
    }
    let owned: Vec<Document> = docs.iter().map(|d| (*d).clone()).collect();
    let subtitle = subtitle(&owned);
    let total = docs.len();
    // Écrire à côté puis renommer : un export annulé ou en échec ne laisse
    // pas un fichier à moitié écrit à la place de l'ancien.
    let partial = destination.with_extension("partiel");
    let result = match options.format {
        Format::SinglePdf => single_pdf(root, &docs, options, &subtitle, &partial, progress, cancel),
        Format::ZipPdf | Format::ZipOriginals => zip(root, &docs, options, &subtitle, &partial, progress, cancel),
    };
    match result {
        Ok(files) => {
            if destination.exists() {
                std::fs::remove_file(destination)
                    .with_context(|| crate::t!("Could not replace {file}", file = destination.display()))?;
            }
            std::fs::rename(&partial, destination)
                .with_context(|| crate::t!("Could not write {file}", file = destination.display()))?;
            Ok(Report { documents: total, files })
        }
        Err(error) => {
            let _ = std::fs::remove_file(&partial);
            Err(error)
        }
    }
}

fn single_pdf(
    root: &Path,
    docs: &[&Document],
    options: &Options,
    subtitle: &str,
    destination: &Path,
    progress: &dyn Fn(usize, usize),
    cancel: &AtomicBool,
) -> Result<usize> {
    let summary_count = if options.summary { summary_page_count(docs.len()) } else { 0 };
    let mut specs = Vec::new();
    let mut texts: Vec<String> = Vec::new();
    let mut outline = Vec::new();
    let mut lines = Vec::new();
    let mut next_page = summary_count;
    for (index, doc) in docs.iter().enumerate() {
        cancelled(cancel)?;
        outline.push((doc.title.clone(), next_page));
        lines.push(SummaryLine {
            date: date_text(doc),
            title: doc.title.clone(),
            detail: tag_names(doc),
            page: Some(next_page + 1),
        });
        specs.extend(document_specs(root, doc)?);
        texts.extend(doc.pages.iter().map(|p| p.ocr.clone()));
        next_page += doc.pages.len();
        progress(index + 1, docs.len());
    }
    if options.summary {
        let images = summary_images(&options.name, subtitle, &lines);
        let summary = summary_specs(&images)?;
        let count = summary.len();
        specs.splice(0..0, summary);
        texts.splice(0..0, std::iter::repeat_n(String::new(), count));
        outline.insert(0, (crate::t!("Contents").to_string(), 0));
    }
    let ocr: Vec<&str> = texts.iter().map(String::as_str).collect();
    crate::pdf::write_pdf_with_outline(
        destination,
        &specs,
        &options.name,
        if options.searchable { Some(ocr.as_slice()) } else { None },
        &outline,
    )?;
    Ok(1)
}

fn zip(
    root: &Path,
    docs: &[&Document],
    options: &Options,
    subtitle: &str,
    destination: &Path,
    progress: &dyn Fn(usize, usize),
    cancel: &AtomicBool,
) -> Result<usize> {
    let file = std::fs::File::create(destination)
        .with_context(|| crate::t!("Could not write {file}", file = destination.display()))?;
    let mut writer = zip::ZipWriter::new(file);
    // Les JPEG et les PDF d'images ne se compressent presque pas.
    // Date des fichiers dans le zip : maintenant (sinon 1980).
    let now = chrono::Local::now().naive_local();
    let stamp = {
        use chrono::{Datelike, Timelike};
        zip::DateTime::from_date_and_time(now.year() as u16, now.month() as u8, now.day() as u8, now.hour() as u8, now.minute() as u8, now.second() as u8)
            .unwrap_or_default()
    };
    let stored = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Stored)
        .last_modified_time(stamp);
    let deflated = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .last_modified_time(stamp);
    let mut used = std::collections::HashSet::new();
    let mut lines = Vec::new();
    let mut files = 0;
    let temporary = std::env::temp_dir().join(format!("papier-export-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&temporary)?;
    let outcome = (|| -> Result<()> {
        for (index, doc) in docs.iter().enumerate() {
            cancelled(cancel)?;
            let stem = file_stem(doc);
            let mut names = Vec::new();
            let originals = if options.format == Format::ZipOriginals { crate::pages::originals(root, doc) } else { Vec::new() };
            if originals.is_empty() {
                // PDF du document (scan, ou zip « un PDF par document »).
                let name = unique(format!("{stem}.pdf"), &mut used);
                let pdf = temporary.join("document.pdf");
                let specs = document_specs(root, doc)?;
                let texts: Vec<&str> = doc.pages.iter().map(|p| p.ocr.as_str()).collect();
                crate::pdf::write_pdf(&pdf, &specs, &doc.title, if options.searchable { Some(texts.as_slice()) } else { None })?;
                writer.start_file(name.as_str(), stored)?;
                std::io::copy(&mut std::fs::File::open(&pdf)?, &mut writer)?;
                names.push(name);
            } else {
                // Un fichier : renommé « date titre.ext » ; plusieurs : dans un dossier.
                let several = originals.len() > 1;
                for path in &originals {
                    let original = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                    let extension = path.extension().map(|e| format!(".{}", e.to_string_lossy().to_lowercase())).unwrap_or_default();
                    let name = if several { format!("{stem}/{original}") } else { format!("{stem}{extension}") };
                    let name = unique(name, &mut used);
                    let compress = matches!(extension.as_str(), ".txt" | ".rtf" | ".bmp" | ".tif" | ".tiff" | ".csv");
                    writer.start_file(name.as_str(), if compress { deflated } else { stored })?;
                    std::io::copy(
                        &mut std::fs::File::open(path).with_context(|| crate::t!("Could not read {file}", file = path.display()))?,
                        &mut writer,
                    )?;
                    names.push(name);
                }
            }
            files += names.len();
            let mut detail = tag_names(doc);
            let shown = if names.len() == 1 { names[0].clone() } else { format!("{stem}/") };
            if detail.is_empty() {
                detail = shown;
            } else {
                detail = format!("{detail}  —  {shown}");
            }
            lines.push(SummaryLine { date: date_text(doc), title: doc.title.clone(), detail, page: None });
            progress(index + 1, docs.len());
        }
        if options.summary {
            let images = summary_images(&options.name, subtitle, &lines);
            let specs = summary_specs(&images)?;
            let pdf = temporary.join("sommaire.pdf");
            crate::pdf::write_pdf(&pdf, &specs, &options.name, None)?;
            let name = unique(format!("00 {}.pdf", crate::t!("Contents")), &mut used);
            writer.start_file(name.as_str(), stored)?;
            std::io::copy(&mut std::fs::File::open(&pdf)?, &mut writer)?;
            files += 1;
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&temporary);
    outcome?;
    writer.finish()?.flush()?;
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, Page};

    fn document(root: &Path, title: &str, date: &str, pages: usize) -> Document {
        let mut doc = Document::new(title);
        doc.created_at = chrono::DateTime::parse_from_rfc3339(&format!("{date}T10:00:00Z")).unwrap().with_timezone(&chrono::Utc);
        std::fs::create_dir_all(root.join("pages")).unwrap();
        for n in 0..pages {
            let image = format!("{}-{n}.jpg", doc.id);
            RgbImage::from_pixel(120, 170, Rgb([250, 250, 250])).save(root.join("pages").join(&image)).unwrap();
            doc.pages.push(Page {
                id: format!("{}-{n}", doc.id),
                image,
                ocr: format!("page {n} de {title}"),
                rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0],
                width: 120,
                height: 170,
            });
        }
        doc
    }

    fn options(format: Format) -> Options {
        Options { format, order: Order::OldestFirst, summary: true, searchable: true, name: "Maison (achat)".into() }
    }

    #[test]
    fn file_names_are_dated_and_valid() {
        let dir = tempfile::tempdir().unwrap();
        let doc = document(dir.path(), "Acte: vente / notaire?", "2024-03-12", 1);
        assert_eq!(file_stem(&doc), "2024-03-12 Acte vente notaire");
        assert_eq!(suggested_name("Maison (achat)", Format::SinglePdf), "Maison (achat).pdf");
        assert_eq!(suggested_name("a/b", Format::ZipPdf), "a b.zip");
    }

    #[test]
    fn order_by_document_date() {
        let dir = tempfile::tempdir().unwrap();
        let a = document(dir.path(), "A", "2024-05-01", 1);
        let b = document(dir.path(), "B", "2023-01-01", 1);
        let titles = |docs: Vec<Document>| docs.into_iter().map(|d| d.title).collect::<Vec<_>>();
        assert_eq!(titles(ordered(vec![a.clone(), b.clone()], Order::OldestFirst)), ["B", "A"]);
        assert_eq!(titles(ordered(vec![b.clone(), a.clone()], Order::NewestFirst)), ["A", "B"]);
        assert_eq!(titles(ordered(vec![a, b], Order::AsListed)), ["A", "B"]);
    }

    #[test]
    fn single_pdf_has_summary_bookmarks_and_all_pages() {
        let dir = tempfile::tempdir().unwrap();
        let docs = vec![document(dir.path(), "Compromis", "2024-01-10", 2), document(dir.path(), "Acte de vente", "2024-03-12", 3)];
        let out = dir.path().join("maison.pdf");
        let cancel = AtomicBool::new(false);
        let report = export(dir.path(), &docs, &options(Format::SinglePdf), &out, &|_, _| {}, &cancel).unwrap();
        assert_eq!(report, Report { documents: 2, files: 1 });
        let bytes = std::fs::read(&out).unwrap();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("/Count 6 "), "1 page de sommaire + 5 pages");
        assert!(text.contains("/Type /Outlines"));
        assert!(text.contains("/PageMode /UseOutlines"));
        let pages = crate::pages::render_pdf_pages(&out).unwrap();
        assert_eq!(pages.len(), 6);
        assert!(!dir.path().join("maison.partiel").exists());
    }

    #[test]
    fn zip_has_one_pdf_per_document_and_a_summary() {
        let dir = tempfile::tempdir().unwrap();
        let docs = vec![document(dir.path(), "Facture", "2024-01-10", 1), document(dir.path(), "Facture", "2024-01-10", 2)];
        let out = dir.path().join("dossier.zip");
        let cancel = AtomicBool::new(false);
        let report = export(dir.path(), &docs, &options(Format::ZipPdf), &out, &|_, _| {}, &cancel).unwrap();
        assert_eq!(report.files, 3);
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        assert_eq!(names, ["00 Sommaire.pdf", "2024-01-10 Facture (2).pdf", "2024-01-10 Facture.pdf"]);
    }

    #[test]
    fn zip_of_originals_keeps_imported_files() {
        let dir = tempfile::tempdir().unwrap();
        let mut doc = document(dir.path(), "Contrat", "2024-02-02", 1);
        let folder = crate::pages::originals_folder(dir.path(), &doc.id);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("contrat.docx"), b"docx").unwrap();
        doc.source_pdf = None;
        let scan = document(dir.path(), "Scan", "2024-02-03", 1);
        let out = dir.path().join("originaux.zip");
        let mut opts = options(Format::ZipOriginals);
        opts.summary = false;
        let cancel = AtomicBool::new(false);
        export(dir.path(), &[doc, scan], &opts, &out, &|_, _| {}, &cancel).unwrap();
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
        let mut names: Vec<String> = (0..archive.len()).map(|i| archive.by_index(i).unwrap().name().to_string()).collect();
        names.sort();
        assert_eq!(names, ["2024-02-02 Contrat.docx", "2024-02-03 Scan.pdf"]);
    }

    #[test]
    fn cancelled_export_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let docs = vec![document(dir.path(), "A", "2024-01-10", 1)];
        let out = dir.path().join("a.pdf");
        let cancel = AtomicBool::new(true);
        assert!(export(dir.path(), &docs, &options(Format::SinglePdf), &out, &|_, _| {}, &cancel).is_err());
        assert!(!out.exists());
        assert!(!dir.path().join("a.partiel").exists());
    }
}
