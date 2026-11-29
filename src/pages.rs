use crate::model::{Page, ScanSource};
use crate::pdf::page_spec;
use anyhow::{bail, Context, Result};
use image::{DynamicImage, GenericImageView, ImageBuffer, Rgba};
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct RasterPage {
    pub image: DynamicImage,
    pub text: String,
}

fn pdf_image(pdf: &hayro_syntax::Pdf, index: usize) -> Result<DynamicImage> {
    let page = pdf.pages().get(index).context("Page PDF introuvable")?;
    let interpreter = hayro_interpret::InterpreterSettings::default();
    let render = hayro::RenderSettings::default();
    let cache = hayro::RenderCache::default();
    let pixels = hayro::PixmapSettings {
        x_scale: 1.6,
        y_scale: 1.6,
        bg_color: hayro::vello_cpu::color::palette::css::WHITE,
    };
    let pixmap = hayro::render(page, &cache, &interpreter, &render, &pixels);
    let buffer = ImageBuffer::<Rgba<u8>, Vec<u8>>::from_raw(
        pixmap.width() as u32,
        pixmap.height() as u32,
        pixmap.data_as_u8_slice().to_vec(),
    )
    .context("Le rendu de la page PDF est invalide")?;
    Ok(DynamicImage::ImageRgba8(buffer))
}

pub fn load_raster(path: &Path) -> Result<RasterPage> {
    let extension = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    if extension == "pdf" || crate::office::is_office(path) {
        return rasters_for(path)?
            .into_iter()
            .next()
            .context("Ce document ne contient aucune page.");
    }
    let image = image::open(path)
        .with_context(|| format!("Impossible de lire l'image {}", path.display()))?;
    Ok(RasterPage {
        image,
        text: String::new(),
    })
}

pub fn transformed(image: &DynamicImage, page: &Page) -> DynamicImage {
    let rotated = match page.rotation.rem_euclid(360) {
        90 => image.rotate90(),
        180 => image.rotate180(),
        270 => image.rotate270(),
        _ => image.clone(),
    };
    let (w, h) = rotated.dimensions();
    let crop = page.crop;
    let x = (crop[0].clamp(0.0, 0.95) * w as f32) as u32;
    let y = (crop[1].clamp(0.0, 0.95) * h as f32) as u32;
    let cw = ((crop[2].clamp(0.05, 1.0) - crop[0]).max(0.01) * w as f32).round() as u32;
    let ch = ((crop[3].clamp(0.05, 1.0) - crop[1]).max(0.01) * h as f32).round() as u32;
    rotated.crop_imm(x.min(w - 1), y.min(h - 1), cw.min(w - x), ch.min(h - y))
}

/// Texte intégré d'un PDF, page par page. `pdf-extract` peut paniquer sur des PDF
/// anciens ou atypiques (« InvalidContentStream ») : la panique est interceptée et
/// le PDF est simplement traité comme sans texte.
///
/// Le texte est lu page par page (`extract_text_by_pages`) : `extract_text` renvoie
/// tout le document d'un seul bloc, qui se retrouvait entièrement sur la page 1.
pub fn pdf_text_safe(path: &Path) -> Vec<String> {
    let path = path.to_path_buf();
    std::panic::catch_unwind(move || pdf_extract::extract_text_by_pages(&path).unwrap_or_default())
        .unwrap_or_default()
        .into_iter()
        .map(|part| part.trim().to_string())
        .collect()
}

/// Réparation des PDF importés avant la lecture page par page : le texte de tout
/// le document avait été rangé sur la page 1. Pour chaque document qui a gardé son
/// PDF d'origine et le même nombre de pages, la page 1 reçoit son propre texte et
/// chaque page reçoit le texte intégré du PDF quand il en a un.
/// Renvoie (documents corrigés, pages corrigées, documents ignorés).
pub fn repair_pdf_texts(root: &Path) -> Result<(usize, usize, usize)> {
    let store = crate::store::Store::open(root.to_path_buf())?;
    let (mut documents, mut pages, mut skipped) = (0, 0, 0);
    for doc in store.documents()? {
        let Some(source) = &doc.source_pdf else { continue };
        let Some(first) = doc.pages.first() else { continue };
        let pdf = root.join("pages").join(source);
        if !pdf.is_file() {
            continue;
        }
        let texts = pdf_text_safe(&pdf);
        // Seuls les documents touchés : la page 1 contient bien plus que son propre texte.
        let whole = first.ocr.trim().chars().count();
        let own = texts.first().map(|t| t.chars().count()).unwrap_or(0);
        if texts.len() < 2 || whole <= own * 2 + 200 {
            continue;
        }
        if texts.len() != doc.pages.len() {
            skipped += 1; // pages ajoutées ou supprimées depuis l'import
            continue;
        }
        let mut changed = 0;
        for (index, (page, text)) in doc.pages.iter().zip(&texts).enumerate() {
            let text = text.trim();
            if (index == 0 || !text.is_empty()) && page.ocr.trim() != text && store.replace_page_text(&page.id, &page.ocr, text)? {
                changed += 1;
            }
        }
        if changed > 0 {
            documents += 1;
            pages += changed;
        }
    }
    Ok((documents, pages, skipped))
}

/// Toutes les pages d'un fichier importé : PDF, document bureautique/texte ou image.
pub fn rasters_for(path: &Path) -> Result<Vec<RasterPage>> {
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .eq_ignore_ascii_case("pdf");
    if is_pdf {
        render_pdf_pages(path)
    } else if crate::office::is_office(path) {
        crate::office::office_pages(path)
    } else {
        Ok(vec![load_raster(path)?])
    }
}

/// Conserve dans la base une copie du PDF ou du fichier bureautique d'origine,
/// pour pouvoir le rouvrir tel quel (« Ouvrir le fichier original »).
fn keep_original(root: &Path, path: &Path, document: &mut crate::model::Document) -> Result<()> {
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if document.source_pdf.is_some() || !(is_pdf || crate::office::is_office(path)) {
        return Ok(());
    }
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_ascii_lowercase();
    let name = format!("document-original.{extension}");
    let folder = root.join("pages").join(&document.id);
    std::fs::create_dir_all(&folder)?;
    std::fs::copy(path, folder.join(&name)).context("Copie locale du fichier original impossible")?;
    document.source_pdf = Some(format!("{}/{}", document.id, name));
    Ok(())
}

pub fn render_pdf_pages(path: &Path) -> Result<Vec<RasterPage>> {
    let bytes = std::fs::read(path)?;
    let pdf = hayro_syntax::Pdf::new(Arc::new(bytes)).map_err(|e| anyhow::anyhow!("{:?}", e))?;
    let texts = pdf_text_safe(path);
    let mut parts = texts.iter().map(String::as_str);
    let mut output = Vec::new();
    for index in 0..pdf.pages().len() {
        let image = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pdf_image(&pdf, index))) {
            Ok(result) => result?,
            Err(_) => bail!("Le rendu de la page {} du PDF a échoué", index + 1),
        };
        output.push(RasterPage {
            image,
            text: parts.next().unwrap_or("").trim().to_string(),
        });
    }
    if output.is_empty() {
        bail!("Ce PDF ne contient aucune page.");
    }
    Ok(output)
}

pub fn save_page_image(
    root: &Path,
    document_id: &str,
    page_id: &str,
    image: &DynamicImage,
) -> Result<(String, u32, u32)> {
    let folder = root.join("pages").join(document_id);
    std::fs::create_dir_all(&folder)?;
    let name = format!("{}.jpg", page_id);
    let rgb = image.to_rgb8();
    let mut file = std::fs::File::create(folder.join(&name))?;
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 92)
        .encode_image(&DynamicImage::ImageRgb8(rgb))?;
    Ok((
        format!("{}/{}", document_id, name),
        image.width(),
        image.height(),
    ))
}

pub struct ImportReport {
    pub documents: Vec<crate::model::Document>,
    pub ocr_done: usize,
    pub ocr_failed: usize,
}

pub fn append_files_with_text(
    paths: &[PathBuf],
    texts: &[String],
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
) -> Result<(usize, usize)> {
    anyhow::ensure!(paths.len() == texts.len(), "Texte OCR incohérent");
    let mut ocr_done = 0;
    let mut ocr_failed = 0;
    for (path, supplied_text) in paths.iter().zip(texts) {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg") {
            let id = uuid::Uuid::new_v4().to_string();
            let (width, height) = image::image_dimensions(path)
                .with_context(|| format!("Impossible de lire le JPEG {}", path.display()))?;
            let image = format!("{id}.jpg");
            let destination = root.join("pages").join(&image);
            if let Some(parent) = destination.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::copy(path, &destination).with_context(|| format!("Copie du JPEG {}", path.display()))?;
            let text = if !supplied_text.trim().is_empty() {
                supplied_text.clone()
            } else {
                match crate::platform::ocr(&destination, language) {
                    Ok((text, _)) => { ocr_done += 1; text }
                    Err(_) => { ocr_failed += 1; String::new() }
                }
            };
            document.pages.push(crate::model::Page { id, image, ocr:text, rotation:0, crop:[0.0,0.0,1.0,1.0], width, height });
            continue;
        }
        let rasters = rasters_for(path)?;
        keep_original(root, path, document)?;
        for (index, raster) in rasters.into_iter().enumerate() {
            let id = uuid::Uuid::new_v4().to_string();
            let (image, width, height) = save_page_image(root, &document.id, &id, &raster.image)?;
            let text = if !supplied_text.trim().is_empty() && index == 0 {
                supplied_text.clone()
            } else if !raster.text.trim().is_empty() {
                raster.text
            } else {
                match crate::platform::ocr(&root.join("pages").join(&image), language) {
                    Ok((text, _)) => { ocr_done += 1; text }
                    Err(_) => { ocr_failed += 1; String::new() }
                }
            };
            document.pages.push(crate::model::Page { id, image, ocr:text, rotation:0, crop:[0.0,0.0,1.0,1.0], width, height });
        }
    }
    document.modified_at = chrono::Utc::now();
    Ok((ocr_done, ocr_failed))
}

pub fn append_files(
    paths: &[PathBuf],
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
) -> Result<(usize, usize)> {
    use crate::store::Store;
    let store = Store::open(root.to_path_buf())?;
    let mut ocr_done = 0;
    let mut ocr_failed = 0;
    for path in paths {
        let rasters = rasters_for(path)?;
        keep_original(root, path, document)?;
        for raster in rasters {
            let id = uuid::Uuid::new_v4().to_string();
            let (image, width, height) = save_page_image(root, &document.id, &id, &raster.image)?;
            let text = if !raster.text.trim().is_empty() {
                raster.text
            } else {
                match crate::platform::ocr(&root.join("pages").join(&image), language) {
                    Ok((text, _)) => {
                        ocr_done += 1;
                        text
                    }
                    Err(_) => {
                        ocr_failed += 1;
                        String::new()
                    }
                }
            };
            document.pages.push(crate::model::Page {
                id,
                image,
                ocr: text,
                rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0],
                width,
                height,
            });
        }
    }
    document.modified_at = chrono::Utc::now();
    store.save_document(document)?;
    Ok((ocr_done, ocr_failed))
}

/// Fichiers importables parmi des chemins déposés sur la fenêtre : les dossiers
/// sont parcourus (sous-dossiers compris), les fichiers temporaires de Word et
/// LibreOffice et les formats non pris en charge sont écartés. Renvoie les
/// fichiers retenus (dans l'ordre des noms pour un même dossier) et le nombre
/// de fichiers écartés.
pub fn importable_files(paths: &[PathBuf]) -> (Vec<PathBuf>, usize) {
    fn supported(path: &Path) -> bool {
        !crate::office::is_temporary(path)
            && path
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| crate::office::ALL_IMPORT_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
                .unwrap_or(false)
    }
    fn visit(path: &Path, files: &mut Vec<PathBuf>, ignored: &mut usize) {
        if path.is_dir() {
            let mut entries = std::fs::read_dir(path)
                .map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).collect::<Vec<_>>())
                .unwrap_or_default();
            entries.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            for entry in entries {
                visit(&entry, files, ignored);
            }
        } else if supported(path) {
            if !files.contains(&path.to_path_buf()) {
                files.push(path.to_path_buf());
            }
        } else {
            *ignored += 1;
        }
    }
    let mut files = Vec::new();
    let mut ignored = 0;
    for path in paths {
        visit(path, &mut files, &mut ignored);
    }
    (files, ignored)
}

pub fn import_files(
    paths: &[PathBuf],
    root: &Path,
    title: Option<String>,
    language: crate::model::OcrLanguage,
) -> Result<ImportReport> {
    use crate::model::Document;
    let mut created = Vec::new();
    let mut ocr_done = 0;
    let mut ocr_failed = 0;
    for path in paths {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("Document importé");
        let mut document = Document::new(title.clone().unwrap_or_else(|| name.to_string()));
        let (done, failed) =
            append_files(std::slice::from_ref(path), root, &mut document, language)?;
        ocr_done += done;
        ocr_failed += failed;
        created.push(document);
    }
    Ok(ImportReport {
        documents: created,
        ocr_done,
        ocr_failed,
    })
}

/// Numérise avec le scanner choisi et enregistre les pages obtenues dans la base,
/// rattachées au document `document_id`. Le document lui-même n'est pas modifié :
/// l'appelant ajoute les pages renvoyées (nouveau document ou document actif).
pub fn scan_pages(
    root: &Path,
    document_id: &str,
    device: &crate::model::ScanDevice,
    source: ScanSource,
    ocr_language: crate::model::OcrLanguage,
) -> Result<Vec<crate::model::Page>> {
    let acquisition_folder = std::env::temp_dir().join("papier-winrt-scans");
    std::fs::create_dir_all(&acquisition_folder)?;
    let files = crate::scanner::scan(device, source, &acquisition_folder)?;
    let mut pages = Vec::new();
    for path in files {
        let raster = load_raster(&path)?;
        let ocr = crate::platform::ocr(&path, ocr_language)
            .map(|v| v.0)
            .unwrap_or_default();
        let id = uuid::Uuid::new_v4().to_string();
        let (image, width, height) = save_page_image(root, document_id, &id, &raster.image)?;
        pages.push(crate::model::Page {
            id,
            image,
            ocr,
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width,
            height,
        });
    }
    Ok(pages)
}

pub fn create_scanned(
    root: &Path,
    device: &crate::model::ScanDevice,
    source: ScanSource,
    ocr_language: crate::model::OcrLanguage,
) -> Result<crate::model::Document> {
    let mut doc = crate::model::Document::new(format!(
        "Scan EPSON du {}",
        chrono::Local::now().format("%d/%m/%Y")
    ));
    doc.pages = scan_pages(root, &doc.id, device, source, ocr_language)?;
    crate::store::Store::open(root.to_path_buf())?.save_document(&doc)?;
    Ok(doc)
}

pub fn export_document(
    root: &Path,
    doc: &crate::model::Document,
    destination: &Path,
    searchable: bool,
) -> Result<()> {
    let specs = doc
        .pages
        .iter()
        .map(|page| {
            let image = image::open(root.join("pages").join(&page.image))?;
            page_spec(&transformed(&image, page))
        })
        .collect::<Result<Vec<_>>>()?;
    let ocr = doc.pages.iter().map(|p| p.ocr.as_str()).collect::<Vec<_>>();
    crate::pdf::write_pdf(
        destination,
        &specs,
        &doc.title,
        if searchable {
            Some(ocr.as_slice())
        } else {
            None
        },
    )
}

#[cfg(test)]
mod tests {

    #[test]
    fn pdf_text_is_split_by_page() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("deux-pages.pdf");
        let blank = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(600, 800, image::Rgb([255, 255, 255])));
        let spec = || crate::pdf::page_spec(&blank).unwrap();
        crate::pdf::write_pdf(&path, &[spec(), spec()], "Essai", Some(&["Premiere page alpha", "Seconde page beta"])).unwrap();
        let texts = pdf_text_safe(&path);
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].contains("alpha") && !texts[0].contains("beta"), "{texts:?}");
        assert!(texts[1].contains("beta") && !texts[1].contains("alpha"), "{texts:?}");
    }

    use super::*;

    #[test]
    fn dropped_folders_are_walked_and_unsupported_files_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sous-dossier");
        std::fs::create_dir_all(&sub).unwrap();
        for name in ["b.pdf", "a.JPG", "notes.docx", "~$notes.docx", "archive.zip"] {
            std::fs::write(dir.path().join(name), "x").unwrap();
        }
        std::fs::write(sub.join("c.png"), "x").unwrap();
        let single = dir.path().join("b.pdf");
        let (files, ignored) = importable_files(&[dir.path().to_path_buf(), single]);
        let names: Vec<_> = files
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["a.JPG", "b.pdf", "notes.docx", "c.png"]);
        assert_eq!(ignored, 2);
    }

    #[test]
    fn page_rotation_and_crop_are_applied() {
        let image = DynamicImage::new_rgb8(100, 200);
        let page = Page {
            id: "test".into(),
            image: "test.png".into(),
            ocr: String::new(),
            rotation: 90,
            crop: [0.1, 0.1, 0.9, 0.9],
            width: 100,
            height: 200,
        };
        let transformed = transformed(&image, &page);
        assert_eq!(transformed.dimensions(), (160, 80));
    }
}


/// Zone utile d'une page scannée : bornes (gauche, haut, droite, bas) en fraction de la
/// page, après suppression des marges claires. `None` si rien à retirer.
pub fn content_bounds(image: &DynamicImage) -> Option<[f32; 4]> {
    let small = image.thumbnail(900, 900).to_luma8();
    let (w, h) = small.dimensions();
    if w < 20 || h < 20 { return None; }
    // Fond = gris du coin le plus clair ; contenu = nettement plus sombre que ce fond.
    let corner = |x0: u32, y0: u32| {
        let mut sum = 0u64;
        for y in y0..y0 + 8 { for x in x0..x0 + 8 { sum += small.get_pixel(x, y)[0] as u64; } }
        (sum / 64) as i32
    };
    let background = [corner(0, 0), corner(w - 8, 0), corner(0, h - 8), corner(w - 8, h - 8)].into_iter().max().unwrap_or(255);
    // Prudence : seul un pixel très proche du fond compte comme marge, pour ne pas
    // confondre une photo claire ou un fond coloré pâle avec du blanc.
    let threshold = (background - 12).clamp(90, 245) as u8;
    let dark = |x: u32, y: u32| small.get_pixel(x, y)[0] < threshold;
    // Une ligne/colonne est « du contenu » si au moins 0,4 % de ses pixels s'écartent du fond.
    let row_has = |y: u32| (0..w).filter(|&x| dark(x, y)).count() as f32 > w as f32 * 0.004;
    let col_has = |x: u32| (0..h).filter(|&y| dark(x, y)).count() as f32 > h as f32 * 0.004;
    let top = (0..h).find(|&y| row_has(y))?;
    let bottom = (0..h).rev().find(|&y| row_has(y))?;
    let left = (0..w).find(|&x| col_has(x))?;
    let right = (0..w).rev().find(|&x| col_has(x))?;
    // Petite marge de confort de 1,5 %.
    let pad_x = w as f32 * 0.015;
    let pad_y = h as f32 * 0.015;
    let bounds = [
        ((left as f32 - pad_x) / w as f32).max(0.0),
        ((top as f32 - pad_y) / h as f32).max(0.0),
        ((right as f32 + 1.0 + pad_x) / w as f32).min(1.0),
        ((bottom as f32 + 1.0 + pad_y) / h as f32).min(1.0),
    ];
    // Rien à gagner (moins de 3 % retirés) ou zone trop petite : on ne touche pas.
    let kept = (bounds[2] - bounds[0]) * (bounds[3] - bounds[1]);
    if kept > 0.97 || bounds[2] - bounds[0] < 0.1 || bounds[3] - bounds[1] < 0.1 { return None; }
    Some(bounds)
}

