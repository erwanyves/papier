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
    let page = pdf.pages().get(index).context(crate::t!("PDF page not found"))?;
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
    .context(crate::t!("The rendering of the PDF page is invalid"))?;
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
            .context(crate::t!("This document contains no page."));
    }
    if crate::svg::is_svg(path) {
        return crate::svg::load(path);
    }
    let image = image::open(path)
        .with_context(|| crate::t!("Could not read the image {file}", file = path.display()))?;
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

/// Sous-dossier de `pages/<id du document>` qui garde les fichiers d'origine.
pub const ORIGINALS: &str = "originaux";

pub fn originals_folder(root: &Path, document_id: &str) -> PathBuf {
    root.join("pages").join(document_id).join(ORIGINALS)
}

/// Chemin libre dans `folder` pour `name` : `nom.ext`, sinon `nom (2).ext`, `nom (3).ext`…
pub fn free_path(folder: &Path, name: &std::ffi::OsStr) -> PathBuf {
    let first = folder.join(name);
    if !first.exists() {
        return first;
    }
    let name = Path::new(name);
    let stem = name.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let extension = name.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (2..)
        .map(|n| folder.join(format!("{stem} ({n}){extension}")))
        .find(|candidate| !candidate.exists())
        .expect("nom libre")
}

/// Conserve dans la base une copie à l'identique de chaque fichier importé (PDF,
/// bureautique, texte, image), sous son nom d'origine, dans
/// `pages/<id>/originaux`. Le premier PDF ou fichier bureautique reste aussi la
/// référence de « Ouvrir le fichier original ». Renvoie la copie, relative au
/// dossier `pages`.
fn keep_original(root: &Path, path: &Path, document: &mut crate::model::Document) -> Result<String> {
    let folder = originals_folder(root, &document.id);
    std::fs::create_dir_all(&folder)?;
    let name = path.file_name().context(crate::t!("Invalid file name"))?;
    let target = free_path(&folder, name);
    std::fs::copy(path, &target).context(crate::t!("Could not make a local copy of the original file"))?;
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    let file = target.file_name().unwrap_or_default().to_string_lossy();
    let relative = format!("{}/{}/{}", document.id, ORIGINALS, file);
    if document.source_pdf.is_none() && (is_pdf || crate::office::is_office(path)) {
        document.source_pdf = Some(relative.clone());
    }
    Ok(relative)
}

/// Nombre de pages qu'un fichier donne à l'import.
pub fn page_total(path: &Path) -> Result<usize> {
    let is_pdf = path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if is_pdf {
        let pdf = hayro_syntax::Pdf::new(Arc::new(std::fs::read(path)?)).map_err(|e| anyhow::anyhow!("{:?}", e))?;
        Ok(pdf.pages().len())
    } else if crate::office::is_office(path) {
        Ok(rasters_for(path)?.len())
    } else {
        Ok(1)
    }
}

/// Fichiers d'origine conservés pour un document : l'ancien `document-original.*`
/// (imports antérieurs) puis le contenu du dossier `originaux`, par nom.
pub fn originals(root: &Path, doc: &crate::model::Document) -> Vec<PathBuf> {
    original_files(root, &doc.id, doc.source_pdf.as_deref())
}

/// Comme `originals`, d'après l'identifiant et la colonne `source_pdf` seuls.
pub fn original_files(root: &Path, document_id: &str, source_pdf: Option<&str>) -> Vec<PathBuf> {
    let folder = originals_folder(root, document_id);
    let mut files = Vec::new();
    if let Some(source) = source_pdf.filter(|s| !s.is_empty()) {
        let path = root.join("pages").join(source);
        if path.is_file() && !path.starts_with(&folder) {
            files.push(path);
        }
    }
    let mut kept: Vec<PathBuf> = std::fs::read_dir(&folder)
        .map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect())
        .unwrap_or_default();
    kept.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
    files.extend(kept);
    files
}

/// Fichiers à exporter « au format natif » avec le nom à leur donner : les
/// originaux conservés, ou à défaut (scans, imports anciens) les images des pages
/// telles qu'enregistrées, sans rotation ni recadrage.
pub fn native_files(root: &Path, doc: &crate::model::Document) -> Vec<(PathBuf, std::ffi::OsString)> {
    let kept = originals(root, doc);
    if !kept.is_empty() {
        return kept
            .into_iter()
            .map(|path| {
                let name = path.file_name().unwrap_or_default().to_os_string();
                (path, name)
            })
            .collect();
    }
    let title = crate::platform::export_filename(&doc.title);
    let stem = Path::new(&title).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "document".into());
    let several = doc.pages.len() > 1;
    doc.pages
        .iter()
        .enumerate()
        .map(|(index, page)| {
            let path = root.join("pages").join(&page.image);
            let extension = path.extension().map(|e| e.to_string_lossy().into_owned()).unwrap_or_else(|| "jpg".into());
            let name = if several {
                format!("{stem} - {} {:02}.{extension}", crate::t!("page"), index + 1)
            } else {
                format!("{stem}.{extension}")
            };
            (path, name.into())
        })
        .filter(|(path, _)| path.is_file())
        .collect()
}

/// « Exporter format natif » n'a d'intérêt que si le document a au moins un
/// fichier natif autre qu'un PDF (un document importé en PDF a déjà son PDF).
pub fn native_export_useful(root: &Path, doc: &crate::model::Document) -> bool {
    native_files(root, doc).iter().any(|(_, name)| {
        !Path::new(name)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
    })
}

/// Copie les fichiers natifs d'un document : vers `destination` s'il n'y en a
/// qu'un (chemin choisi par l'utilisateur), sinon dans le dossier `destination`
/// sans jamais écraser un fichier existant. Renvoie le nombre de fichiers copiés.
pub fn export_native(root: &Path, doc: &crate::model::Document, destination: &Path) -> Result<usize> {
    let files = native_files(root, doc);
    if files.is_empty() {
        bail!(crate::t!("This document has no file to export."));
    }
    if files.len() == 1 && !destination.is_dir() {
        std::fs::copy(&files[0].0, destination)
            .with_context(|| crate::t!("Could not copy to {folder}", folder = destination.display()))?;
        return Ok(1);
    }
    std::fs::create_dir_all(destination)?;
    for (path, name) in &files {
        let target = free_path(destination, name);
        std::fs::copy(path, &target).with_context(|| crate::t!("Could not copy {file}", file = path.display()))?;
    }
    Ok(files.len())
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
            Err(_) => bail!(crate::t!("Rendering page {number} of the PDF failed", number = index + 1)),
        };
        output.push(RasterPage {
            image,
            text: parts.next().unwrap_or("").trim().to_string(),
        });
    }
    if output.is_empty() {
        bail!(crate::t!("This PDF contains no page."));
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
    /// Import interrompu à la demande de l'utilisateur.
    pub cancelled: bool,
}

/// Rotation d'une nouvelle page dont le texte est déjà connu (PDF avec texte,
/// texte fourni) : 0 si le redressement automatique est coupé ou incertain.
fn known_text_rotation(image: &Path, text: &str, language: crate::model::OcrLanguage) -> i32 {
    if !crate::platform::auto_orientation() {
        return 0;
    }
    crate::platform::upright_rotation(image, text, language).unwrap_or(0)
}

pub fn append_files_with_text(
    paths: &[PathBuf],
    texts: &[String],
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
) -> Result<(usize, usize)> {
    anyhow::ensure!(paths.len() == texts.len(), crate::t!("Inconsistent OCR text"));
    let mut ocr_done = 0;
    let mut ocr_failed = 0;
    for (path, supplied_text) in paths.iter().zip(texts) {
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("");
        if extension.eq_ignore_ascii_case("jpg") || extension.eq_ignore_ascii_case("jpeg") {
            let id = uuid::Uuid::new_v4().to_string();
            let (width, height) = image::image_dimensions(path)
                .with_context(|| crate::t!("Could not read the JPEG {file}", file = path.display()))?;
            let image = format!("{id}.jpg");
            let destination = root.join("pages").join(&image);
            if let Some(parent) = destination.parent() { std::fs::create_dir_all(parent)?; }
            std::fs::copy(path, &destination).with_context(|| crate::t!("Copying the JPEG {file}", file = path.display()))?;
            let (text, rotation) = if !supplied_text.trim().is_empty() {
                (supplied_text.clone(), known_text_rotation(&destination, supplied_text, language))
            } else {
                match crate::platform::ocr_upright(&destination, language) {
                    Ok((text, _, rotation)) => { ocr_done += 1; (text, rotation) }
                    Err(_) => { ocr_failed += 1; (String::new(), 0) }
                }
            };
            document.pages.push(crate::model::Page { id, image, ocr:text, rotation, crop:[0.0,0.0,1.0,1.0], width, height });
            continue;
        }
        let rasters = rasters_for(path)?;
        keep_original(root, path, document)?;
        for (index, raster) in rasters.into_iter().enumerate() {
            let id = uuid::Uuid::new_v4().to_string();
            let (image, width, height) = save_page_image(root, &document.id, &id, &raster.image)?;
            let saved = root.join("pages").join(&image);
            let (text, rotation) = if !supplied_text.trim().is_empty() && index == 0 {
                (supplied_text.clone(), known_text_rotation(&saved, supplied_text, language))
            } else if !raster.text.trim().is_empty() {
                let rotation = known_text_rotation(&saved, &raster.text, language);
                (raster.text, rotation)
            } else {
                match crate::platform::ocr_upright(&saved, language) {
                    Ok((text, _, rotation)) => { ocr_done += 1; (text, rotation) }
                    Err(_) => { ocr_failed += 1; (String::new(), 0) }
                }
            };
            document.pages.push(crate::model::Page { id, image, ocr:text, rotation, crop:[0.0,0.0,1.0,1.0], width, height });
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
    append_files_with_progress(paths, root, document, language, &mut |_| true)
        .map(|(done, failed, _)| (done, failed))
}

/// Étape en cours d'un import, pour le bandeau de progression.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ImportStep {
    Reading,
    Converting,
    Rendering,
    Ocr,
}

impl ImportStep {
    pub fn label(self) -> &'static str {
        match self {
            ImportStep::Reading => crate::t!("Reading the file…"),
            ImportStep::Converting => crate::t!("Converting with LibreOffice…"),
            ImportStep::Rendering => crate::t!("Preparing page"),
            ImportStep::Ocr => crate::t!("Recognizing the text (OCR) of page"),
        }
    }
}

/// Où en est un import : fichier `file` sur `files`, `page` pages terminées
/// sur `pages` (0 tant que le nombre de pages n'est pas connu).
#[derive(Clone, Debug)]
pub struct ImportProgress {
    pub file: usize,
    pub files: usize,
    pub name: String,
    pub page: usize,
    pub pages: usize,
    pub step: ImportStep,
}

/// Rappel de progression : renvoie `false` pour demander l'annulation, qui
/// prend effet avant la page suivante (les pages déjà faites sont gardées).
pub type ProgressFn<'a> = &'a mut dyn FnMut(&ImportProgress) -> bool;

/// Enregistre une page (image + texte, OCR si besoin) à la fin du document.
fn add_page(
    root: &Path,
    document: &mut crate::model::Document,
    raster: RasterPage,
    language: crate::model::OcrLanguage,
    state: &mut ImportProgress,
    progress: ProgressFn,
    counts: &mut (usize, usize),
) -> Result<()> {
    let id = uuid::Uuid::new_v4().to_string();
    let (image, width, height) = save_page_image(root, &document.id, &id, &raster.image)?;
    let saved = root.join("pages").join(&image);
    let (text, rotation) = if !raster.text.trim().is_empty() {
        let rotation = known_text_rotation(&saved, &raster.text, language);
        (raster.text, rotation)
    } else {
        state.step = ImportStep::Ocr;
        // L'annulation éventuelle sera prise en compte avant la page suivante.
        let _ = progress(state);
        match crate::platform::ocr_upright(&saved, language) {
            Ok((text, _, rotation)) => {
                counts.0 += 1;
                (text, rotation)
            }
            Err(_) => {
                counts.1 += 1;
                (String::new(), 0)
            }
        }
    };
    document.pages.push(crate::model::Page {
        id,
        image,
        ocr: text,
        rotation,
        crop: [0.0, 0.0, 1.0, 1.0],
        width,
        height,
    });
    Ok(())
}

/// Ajoute toutes les pages d'un fichier au document, une à une, en signalant la
/// progression. Les PDF sont rendus page par page (pas tout le fichier d'abord),
/// pour que la barre avance dès la première page et limiter la mémoire.
/// Renvoie `false` si l'import a été annulé, et la copie conservée du fichier.
pub fn append_file(
    path: &Path,
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
    position: (usize, usize),
    progress: ProgressFn,
) -> Result<(bool, Option<String>)> {
    let mut kept = None;
    let finished = append_one(path, root, document, language, position, progress, &mut (0, 0), &mut kept)?;
    Ok((finished, kept))
}

#[allow(clippy::too_many_arguments)]
fn append_one(
    path: &Path,
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
    (file, files): (usize, usize),
    progress: ProgressFn,
    counts: &mut (usize, usize),
    kept: &mut Option<String>,
) -> Result<bool> {
    let mut state = ImportProgress {
        file,
        files,
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default(),
        page: 0,
        pages: 0,
        step: ImportStep::Reading,
    };
    if !progress(&state) {
        return Ok(false);
    }
    let is_pdf = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .eq_ignore_ascii_case("pdf");
    if is_pdf {
        let bytes = std::fs::read(path)?;
        let pdf = hayro_syntax::Pdf::new(Arc::new(bytes)).map_err(|e| anyhow::anyhow!("{:?}", e))?;
        let total = pdf.pages().len();
        if total == 0 {
            bail!(crate::t!("This PDF contains no page."));
        }
        state.pages = total;
        let _ = progress(&state);
        let texts = pdf_text_safe(path);
        *kept = Some(keep_original(root, path, document)?);
        for index in 0..total {
            state.page = index;
            state.step = ImportStep::Rendering;
            if !progress(&state) {
                return Ok(false);
            }
            let image = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| pdf_image(&pdf, index))) {
                Ok(result) => result?,
                Err(_) => bail!(crate::t!("Rendering page {number} of the PDF failed", number = index + 1)),
            };
            let text = texts.get(index).map(|t| t.trim().to_string()).unwrap_or_default();
            add_page(root, document, RasterPage { image, text }, language, &mut state, progress, counts)?;
        }
    } else {
        if crate::office::is_office(path) {
            state.step = ImportStep::Converting;
            if !progress(&state) {
                return Ok(false);
            }
        }
        let rasters = rasters_for(path)?;
        *kept = Some(keep_original(root, path, document)?);
        state.pages = rasters.len();
        for (index, raster) in rasters.into_iter().enumerate() {
            state.page = index;
            state.step = ImportStep::Rendering;
            if !progress(&state) {
                return Ok(false);
            }
            add_page(root, document, raster, language, &mut state, progress, counts)?;
        }
    }
    state.page = state.pages;
    let _ = progress(&state);
    Ok(true)
}

/// Retient d'où vient un fichier importé (voir `origins`). Un échec ici ne fait
/// pas échouer l'import : le document ne sera simplement pas suivi.
fn remember_origin(
    store: &crate::store::Store,
    document: &crate::model::Document,
    path: &Path,
    stat: Option<(i64, i64)>,
    range: std::ops::Range<usize>,
    kept: Option<String>,
) {
    let (Some(stat), Some(kept)) = (stat, kept) else { return };
    let pages: Vec<String> = document.pages[range].iter().map(|page| page.id.clone()).collect();
    if pages.is_empty() {
        return;
    }
    if let Err(error) = store.record_origin(&document.id, path, &kept, &pages, stat) {
        crate::report::background("original location", &error);
    }
}

/// Comme `append_files`, avec suivi de progression et annulation possible.
/// Renvoie (pages reconnues par OCR, OCR à reprendre, annulé).
pub fn append_files_with_progress(
    paths: &[PathBuf],
    root: &Path,
    document: &mut crate::model::Document,
    language: crate::model::OcrLanguage,
    progress: ProgressFn,
) -> Result<(usize, usize, bool)> {
    use crate::store::Store;
    let store = Store::open(root.to_path_buf())?;
    let mut counts = (0, 0);
    let mut cancelled = false;
    let mut imported = Vec::new();
    for (index, path) in paths.iter().enumerate() {
        let (stat, first, mut kept) = (crate::origins::stat(path), document.pages.len(), None);
        let finished = append_one(path, root, document, language, (index + 1, paths.len()), progress, &mut counts, &mut kept)?;
        imported.push((path, stat, first..document.pages.len(), kept));
        if !finished {
            cancelled = true;
            break;
        }
    }
    document.modified_at = chrono::Utc::now();
    store.save_document(document)?;
    for (path, stat, range, kept) in imported {
        remember_origin(&store, document, path, stat, range, kept);
    }
    Ok((counts.0, counts.1, cancelled))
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
    import_files_with_progress(paths, root, title, language, &mut |_| true)
}

/// Comme `import_files`, avec suivi de progression et annulation possible : en
/// cas d'annulation, les documents terminés et les pages déjà faites du document
/// en cours sont gardés.
pub fn import_files_with_progress(
    paths: &[PathBuf],
    root: &Path,
    title: Option<String>,
    language: crate::model::OcrLanguage,
    progress: ProgressFn,
) -> Result<ImportReport> {
    use crate::model::Document;
    use crate::store::Store;
    let store = Store::open(root.to_path_buf())?;
    let mut created = Vec::new();
    let mut counts = (0, 0);
    let mut cancelled = false;
    for (index, path) in paths.iter().enumerate() {
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(crate::t!("Imported document"));
        let mut document = Document::new(title.clone().unwrap_or_else(|| name.to_string()));
        let (stat, mut kept) = (crate::origins::stat(path), None);
        let finished = append_one(path, root, &mut document, language, (index + 1, paths.len()), progress, &mut counts, &mut kept)?;
        if finished || !document.pages.is_empty() {
            document.modified_at = chrono::Utc::now();
            store.save_document(&document)?;
            remember_origin(&store, &document, path, stat, 0..document.pages.len(), kept);
            created.push(document);
        }
        if !finished {
            cancelled = true;
            break;
        }
    }
    Ok(ImportReport {
        documents: created,
        ocr_done: counts.0,
        ocr_failed: counts.1,
        cancelled,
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
        let (ocr, rotation) = crate::platform::ocr_upright(&path, ocr_language)
            .map(|(text, _, rotation)| (text, rotation))
            .unwrap_or_default();
        let id = uuid::Uuid::new_v4().to_string();
        let (image, width, height) = save_page_image(root, document_id, &id, &raster.image)?;
        pages.push(crate::model::Page {
            id,
            image,
            ocr,
            rotation,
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
    let mut doc = crate::model::Document::new(crate::t!(
        "Scan of {date}",
        date = crate::model::short_date(chrono::Local::now())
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
    fn every_imported_file_is_kept_and_exported_natively() {
        let source = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let png = source.path().join("photo.png");
        image::RgbImage::from_pixel(40, 30, image::Rgb([200, 10, 10])).save(&png).unwrap();
        let other = source.path().join("sous").join("photo.png");
        std::fs::create_dir_all(other.parent().unwrap()).unwrap();
        image::RgbImage::from_pixel(20, 20, image::Rgb([0, 0, 0])).save(&other).unwrap();
        let mut doc = crate::model::Document::new("Essai");
        append_files(&[png.clone(), other.clone()], root.path(), &mut doc, crate::model::OcrLanguage::French).unwrap();
        let kept = originals(root.path(), &doc);
        assert_eq!(kept.len(), 2);
        let folder = originals_folder(root.path(), &doc.id);
        assert_eq!(std::fs::read(folder.join("photo.png")).unwrap(), std::fs::read(&png).unwrap());
        assert_eq!(std::fs::read(folder.join("photo (2).png")).unwrap(), std::fs::read(&other).unwrap());
        assert!(doc.source_pdf.is_none());
        assert!(native_export_useful(root.path(), &doc));
        let out = tempfile::tempdir().unwrap();
        assert_eq!(export_native(root.path(), &doc, out.path()).unwrap(), 2);
        assert_eq!(std::fs::read(out.path().join("photo.png")).unwrap(), std::fs::read(&png).unwrap());
        assert!(out.path().join("photo (2).png").is_file());
        // Suppression du document : les originaux partent avec lui.
        let store = crate::store::Store::open(root.path().to_path_buf()).unwrap();
        store.delete_document(&doc).unwrap();
        assert!(!originals_folder(root.path(), &doc.id).exists());
    }

    #[test]
    fn a_file_already_imported_is_recognized_even_renamed() {
        let source = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let png = source.path().join("facture.png");
        image::RgbImage::from_pixel(40, 30, image::Rgb([200, 10, 10])).save(&png).unwrap();
        let renamed = source.path().join("copie de facture.png");
        std::fs::copy(&png, &renamed).unwrap();
        let other = source.path().join("autre.png");
        image::RgbImage::from_pixel(40, 30, image::Rgb([0, 10, 10])).save(&other).unwrap();
        let store = crate::store::Store::open(root.path().to_path_buf()).unwrap();
        assert!(store.find_duplicates(&[png.clone()]).unwrap().is_empty());
        let mut doc = crate::model::Document::new("Facture");
        append_files(&[png.clone()], root.path(), &mut doc, crate::model::OcrLanguage::French).unwrap();
        store.save_document(&doc).unwrap();
        let found = store.find_duplicates(&[renamed.clone(), other.clone()]).unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].path, renamed);
        assert_eq!(found[0].document_id, doc.id);
        assert_eq!(found[0].title, "Facture");
        // Second passage : rien à recalculer.
        assert_eq!(store.index_fingerprints().unwrap(), 0);
        // Document supprimé : le fichier n'est plus un doublon.
        store.delete_document(&doc).unwrap();
        assert!(store.find_duplicates(&[renamed]).unwrap().is_empty());
    }

    #[test]
    fn pdf_import_does_not_need_native_export() {
        let source = tempfile::tempdir().unwrap();
        let root = tempfile::tempdir().unwrap();
        let pdf = source.path().join("facture.pdf");
        let blank = image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 400, image::Rgb([255, 255, 255])));
        crate::pdf::write_pdf(&pdf, &[crate::pdf::page_spec(&blank).unwrap()], "Facture", Some(&["Montant"])).unwrap();
        let mut doc = crate::model::Document::new("Facture");
        append_files(&[pdf.clone()], root.path(), &mut doc, crate::model::OcrLanguage::French).unwrap();
        assert_eq!(doc.source_pdf.as_deref(), Some(format!("{}/originaux/facture.pdf", doc.id).as_str()));
        assert_eq!(originals(root.path(), &doc).len(), 1);
        assert!(!native_export_useful(root.path(), &doc));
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

