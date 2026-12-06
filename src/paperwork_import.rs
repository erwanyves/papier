use crate::model::{Document, OcrLanguage};
use crate::store::Store;
use anyhow::{bail, Context, Result};
use chrono::{Local, NaiveDateTime, TimeZone, Utc};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

/// L'OCR pendant l'import est très lent (OCR Windows page par page). L'import se
/// contente du texte existant ; la « Relecture OCR » complète ensuite en arrière-plan.
pub const OCR_DURING_IMPORT: bool = false;

#[derive(Default, Debug)]
pub struct Report {
    pub imported: usize,
    pub skipped: usize,
    pub unrecognized: Vec<String>,
    pub empty: Vec<String>,
    pub errors: Vec<String>,
    pub cancelled: bool,
}

pub enum Event {
    Started { total: usize },
    Progress { done: usize, total: usize, current: String, documents: Vec<Document> },
    Done(Report),
}

pub fn default_folder() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("OneDrive")
        .join("Documents")
        .join("Paperwork")
}

pub fn source_date(name: &str) -> Option<NaiveDateTime> {
    source_key(name).map(|(date, _)| date)
}

fn source_key(name: &str) -> Option<(NaiveDateTime, u32)> {
    if name.len() < 16 || !name.is_char_boundary(16) {
        return None;
    }
    let (stamp, suffix) = name.split_at(16);
    let suffix = if suffix.is_empty() {
        0
    } else {
        suffix.strip_prefix('_')?.parse::<u32>().ok()?
    };
    NaiveDateTime::parse_from_str(stamp, "%Y%m%d_%H%M_%S")
        .ok()
        .map(|date| (date, suffix))
}

pub fn legacy_title_is_automatic(date: NaiveDateTime, current_title: &str) -> bool {
    let date = title(date, "");
    current_title == date
        || current_title.strip_prefix(&(date + " · "))
            .map(|old| old.split_whitespace().count() <= 8 && !old.is_empty())
            .unwrap_or(false)
}

pub fn title(date: NaiveDateTime, text: &str) -> String {
    let local = Local.from_local_datetime(&date).single()
        .or_else(|| Local.from_local_datetime(&date).earliest())
        .unwrap_or_else(|| Local.from_utc_datetime(&date));
    let date = crate::model::long_date(local.with_timezone(&Utc));
    let words = text
        .split_whitespace()
        .filter(|word| word.chars().filter(|character| character.is_alphabetic()).count() >= 3)
        .take(8)
        .collect::<Vec<_>>()
        .join(" ");
    if words.is_empty() { date } else { format!("{date} · {words}") }
}

fn decode_entities(text: &str) -> String {
    let mut result = String::new();
    let mut rest = text;
    while let Some(index) = rest.find('&') {
        result.push_str(&rest[..index]);
        rest = &rest[index..];
        let Some(end) = rest.find(';') else { result.push_str(rest); return result };
        let entity = &rest[1..end];
        let decoded = match entity {
            "amp" => Some('&'), "lt" => Some('<'), "gt" => Some('>'),
            "quot" => Some('"'), "apos" | "#39" => Some('\''),
            _ => entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X"))
                .and_then(|v| u32::from_str_radix(v, 16).ok()).and_then(char::from_u32)
                .or_else(|| entity.strip_prefix('#').and_then(|v| v.parse::<u32>().ok()).and_then(char::from_u32)),
        };
        if let Some(character) = decoded { result.push(character); }
        rest = &rest[end + 1..];
    }
    result.push_str(rest);
    result
}

fn tag_parts(input: &str) -> Option<(bool, String, String)> {
    let input = input.trim();
    let closing = input.starts_with('/');
    let input = input.trim_start_matches('/').trim();
    if input.is_empty() || input.starts_with('!') || input.starts_with('?') { return None; }
    let split = input.find(char::is_whitespace).unwrap_or(input.len());
    let name = input[..split].to_ascii_lowercase();
    Some((closing, name, input[split..].to_ascii_lowercase()))
}

fn is_class(attributes: &str, class: &str) -> bool {
    let Some(start) = attributes.find("class") else { return false };
    let attributes = &attributes[start + 5..];
    let Some(start) = attributes.find(['\"', '\'']) else { return false };
    let quote = attributes.as_bytes()[start] as char;
    let rest = &attributes[start + 1..];
    let Some(end) = rest.find(quote) else { return false };
    rest[..end].split_whitespace().any(|value| value == class)
}

pub fn hocr_text(input: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut line_words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut line_depth: Option<usize> = None;
    let mut span_depth = 0usize;
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        if in_word || line_depth.is_some() {
            let text = decode_entities(&rest[..start]);
            if in_word { word.push_str(&text); }
            else { line_words.extend(text.split_whitespace().map(str::to_owned)); }
        }
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else { break };
        let raw = &rest[..end];
        rest = &rest[end + 1..];
        let Some((closing, name, attributes)) = tag_parts(raw) else { continue };
        if name == "span" {
            if !closing && is_class(&attributes, "ocrx_word") {
                in_word = true;
                word.clear();
            } else if closing && in_word {
                let value = word.split_whitespace().collect::<Vec<_>>().join(" ");
                if !value.is_empty() { line_words.push(value); }
                in_word = false;
                word.clear();
            }
            if !closing {
                span_depth += 1;
                if is_class(&attributes, "ocr_line") { line_depth = Some(span_depth); }
            }
            if closing && line_depth == Some(span_depth) && !in_word && !line_words.is_empty() {
                lines.push(line_words.join(" "));
                line_words.clear();
                line_depth = None;
            }
            if closing { span_depth = span_depth.saturating_sub(1); }
        }
    }
    if !line_words.is_empty() { lines.push(line_words.join(" ")); }
    lines.join("\n")
}

/// Mots d'un fichier hOCR de Paperwork avec leur position (`title="bbox x0 y0 x1 y1"`).
/// Coordonnées rapportées à la page hOCR (`ocr_page`), sinon à l'image `width` × `height`.
pub fn hocr_words(input: &str, width: u32, height: u32) -> Vec<crate::words::WordBox> {
    fn bbox(attributes: &str) -> Option<[f32; 4]> {
        let start = attributes.find("bbox")? + 4;
        let values: Vec<f32> = attributes[start..]
            .split(|c: char| c == ';' || c == '"' || c == '\'')
            .next()?
            .split_whitespace()
            .filter_map(|v| v.parse().ok())
            .collect();
        (values.len() >= 4).then(|| [values[0], values[1], values[2], values[3]])
    }
    let (mut page_w, mut page_h) = (width as f32, height as f32);
    let mut words = Vec::new();
    let mut current: Option<([f32; 4], String)> = None;
    let mut rest = input;
    while let Some(start) = rest.find('<') {
        if let Some((_, text)) = current.as_mut() {
            text.push_str(&decode_entities(&rest[..start]));
        }
        rest = &rest[start + 1..];
        let Some(end) = rest.find('>') else { break };
        let raw = &rest[..end];
        rest = &rest[end + 1..];
        let Some((closing, name, attributes)) = tag_parts(raw) else { continue };
        if !closing && is_class(&attributes, "ocr_page") {
            if let Some([x0, y0, x1, y1]) = bbox(&attributes) {
                if x1 > x0 && y1 > y0 {
                    (page_w, page_h) = (x1 - x0, y1 - y0);
                }
            }
        }
        if name == "span" {
            if !closing && is_class(&attributes, "ocrx_word") {
                current = bbox(&attributes).map(|b| (b, String::new()));
            } else if closing {
                if let Some(([x0, y0, x1, y1], text)) = current.take() {
                    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
                    words.extend(crate::words::WordBox::from_pixels(&text, x0, y0, x1 - x0, y1 - y0, page_w, page_h));
                }
            }
        }
    }
    words
}

fn page_files(folder: &Path) -> Result<Vec<PathBuf>> {
    let mut pages = BTreeMap::<u32, (bool, PathBuf)>::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() { continue; }
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
        let edited = name.strip_prefix("paper.").and_then(|s| s.strip_suffix(".edited.png").or_else(|| s.strip_suffix(".edited.jpg")));
        let ordinary = name.strip_prefix("paper.").and_then(|s| s.strip_suffix(".jpg").or_else(|| s.strip_suffix(".png")));
        let (number, edited) = if let Some(number) = edited {
            (number.parse::<u32>().ok(), true)
        } else if let Some(number) = ordinary {
            (number.parse::<u32>().ok(), false)
        } else { (None, false) };
        let Some(number) = number else { continue };
        let replace = match pages.get(&number) {
            None => true,
            Some((was_edited, _)) if edited && !*was_edited => true,
            Some((was_edited, previous)) if edited == *was_edited => {
                let was_jpeg = previous.extension().and_then(|v| v.to_str()).unwrap_or("").eq_ignore_ascii_case("jpg");
                let is_jpeg = path.extension().and_then(|v| v.to_str()).unwrap_or("").eq_ignore_ascii_case("jpg");
                is_jpeg && !was_jpeg
            }
            _ => false,
        };
        if replace {
            pages.insert(number, (edited, path));
        }
    }
    if pages.is_empty() {
        // Numérisations Paperwork inachevées : seules subsistent les images brutes
        // rotated.N.bmp (N commence à 0). On les reprend comme pages N+1.
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() { continue; }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if let Some(number) = name.strip_prefix("rotated.").and_then(|s| s.strip_suffix(".bmp")).and_then(|n| n.parse::<u32>().ok()) {
                pages.insert(number + 1, (false, entry.path()));
            }
        }
    }
    if pages.is_empty() {
        // Dernier recours : l'image pleine page a disparu mais la vignette et le texte
        // Paperwork subsistent. On garde la vignette pour ne pas perdre le document.
        for entry in std::fs::read_dir(folder)? {
            let entry = entry?;
            if !entry.file_type()?.is_file() { continue; }
            let name = entry.file_name().to_string_lossy().to_ascii_lowercase();
            if let Some(number) = name.strip_prefix("paper.").and_then(|s| s.strip_suffix(".thumb.jpg")).and_then(|n| n.parse::<u32>().ok()) {
                pages.insert(number, (false, entry.path()));
            }
        }
    }
    Ok(pages.into_values().map(|(_, path)| path).collect())
}

/// Vrai si le dossier ne contient aucun fichier utile (ni page, ni PDF).
fn is_empty_folder(folder: &Path) -> bool {
    std::fs::read_dir(folder)
        .map(|entries| entries.filter_map(|e| e.ok()).all(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            name.ends_with(".thumb.jpg") || name == "labels" || !e.file_type().map(|t| t.is_file()).unwrap_or(false)
        }))
        .unwrap_or(false)
}

fn supplied_text(folder: &Path, number: u32) -> Result<String> {
    let words = folder.join(format!("paper.{number}.words"));
    if words.is_file() {
        let text = hocr_text(&std::fs::read_to_string(&words).unwrap_or_else(|_| String::from_utf8_lossy(&std::fs::read(&words).unwrap_or_default()).into_owned()));
        if !text.trim().is_empty() { return Ok(text); }
    }
    let text = folder.join(format!("paper.{number}.txt"));
    if text.is_file() {
        return std::fs::read_to_string(&text)
            .or_else(|_| std::fs::read(&text).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()))
            .with_context(|| crate::t!("Reading the text of page {number}", number = number));
    }
    Ok(String::new())
}

/// Ligne du fichier `labels` de Paperwork : `nom,#rrrrggggbbbb` ou `nom,rgb(r,g,b)`.
/// Renvoie le nom et la couleur en hexadécimal (`rrggbb`).
fn label_line(line: &str) -> Option<(&str, String)> {
    let lower = line.to_lowercase();
    if let Some(position) = lower.rfind(",rgb") {
        let values: Vec<u8> = line[position..]
            .split(|c: char| !c.is_ascii_digit())
            .filter_map(|v| v.parse().ok())
            .take(3)
            .collect();
        let color = if values.len() == 3 {
            format!("{:02x}{:02x}{:02x}", values[0], values[1], values[2])
        } else {
            "6B7C93".to_string()
        };
        return Some((&line[..position], color));
    }
    let (name, color) = line.rsplit_once(',')?;
    let color = color.trim().trim_start_matches('#');
    let valid = color.len() == 12 && color.bytes().all(|b| b.is_ascii_hexdigit());
    let color = if valid {
        color[..2].to_string() + &color[4..6] + &color[8..10]
    } else if color.len() == 6 && color.bytes().all(|b| b.is_ascii_hexdigit()) {
        color.to_string()
    } else {
        "6B7C93".to_string()
    };
    Some((name, color))
}

fn labels(folder: &Path, store: &Store) -> Result<Vec<crate::model::Tag>> {
    let path = folder.join("labels");
    if !path.is_file() { return Ok(Vec::new()); }
    let mut tags = Vec::new();
    for line in std::fs::read_to_string(path)?.lines() {
        let line = line.trim();
        if line.is_empty() { continue; }
        let Some((name, color)) = label_line(line) else { continue };
        let name = name.trim();
        if name.is_empty() { continue; }
        tags.push(store.create_tag(name, &color)?);
    }
    Ok(tags)
}

fn import_one(folder: &Path, root: &Path, language: OcrLanguage, cancel: &AtomicBool) -> Result<(Document, Vec<String>)> {
    if cancel.load(Ordering::Relaxed) { bail!(crate::t!("Cancelled.")); }
    let store = Store::open(root.to_path_buf())?;
    let date = folder.file_name().and_then(|v| v.to_str()).and_then(source_date).context(crate::t!("Invalid Paperwork folder name"))?;
    let pdf = folder.join("doc.pdf");
    let (paths, texts) = if pdf.is_file() {
        (Vec::new(), Vec::new())
    } else {
        let paths = page_files(folder)?;
        if paths.is_empty() { bail!(crate::t!("No page and no doc.pdf")) }
        let mut texts = paths.iter().map(|path| supplied_text(folder, crate::paperwork_worker::page_number(path)))
            .collect::<Result<Vec<_>>>()?;
        // Texte de pages dont l'image a disparu : on l'ajoute à la dernière page pour
        // qu'il reste cherchable.
        let covered = paths.iter().map(|path| crate::paperwork_worker::page_number(path)).collect::<std::collections::HashSet<_>>();
        let mut orphan_numbers = std::fs::read_dir(folder)?.filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_prefix("paper.")).and_then(|n| n.strip_suffix(".words")).and_then(|n| n.parse::<u32>().ok()))
            .filter(|n| !covered.contains(n))
            .collect::<Vec<_>>();
        orphan_numbers.sort();
        for number in orphan_numbers {
            let extra = supplied_text(folder, number)?;
            if !extra.trim().is_empty() {
                if let Some(last) = texts.last_mut() {
                    last.push_str(&format!("\n\n[page {number}]\n{extra}"));
                }
            }
        }
        (paths, texts)
    };
    let mut document = Document::new(crate::model::long_date(Utc::now()));
    let local = Local.from_local_datetime(&date).single().or_else(|| Local.from_local_datetime(&date).earliest()).map(|d| d.with_timezone(&Utc)).unwrap_or_else(|| Utc.from_utc_datetime(&date));
    document.created_at = local;
    document.modified_at = local;
    let mut warnings = Vec::new();
    if pdf.is_file() {
        import_pdf(folder, &pdf, root, &mut document, language, cancel, &mut warnings)?;
    } else {
        for (path, supplied) in paths.iter().zip(texts.iter()) {
            if cancel.load(Ordering::Relaxed) { bail!(crate::t!("Cancelled.")); }
            let raster = crate::pages::load_raster(path)?;
            let id = uuid::Uuid::new_v4().to_string();
            let (image, width, height) = if supplied.trim().is_empty() {
                crate::pages::save_page_image(root, &document.id, &id, &raster.image)?
            } else {
                let (width, height) = (raster.image.width(), raster.image.height());
                crate::pages::append_files_with_text(&[path.clone()], &[supplied.clone()], root, &mut document, language)?;
                let page = document.pages.pop().context("Page ajoutée")?;
                (page.image, width, height)
            };
            let text = if !supplied.trim().is_empty() {
                supplied.clone()
            } else if !OCR_DURING_IMPORT {
                String::new()
            } else {
                let workspace = std::env::temp_dir().join("papier-paperwork").join(format!("ocr-{}", uuid::Uuid::new_v4()));
                let (outcome, text) = crate::paperwork_worker::ocr_page(&root.join("pages").join(&image), &workspace, language, cancel, crate::paperwork_worker::DEFAULT_TIMEOUT);
                let _ = std::fs::remove_dir_all(&workspace);
                match outcome {
                    crate::paperwork_worker::Outcome::Completed => text.unwrap_or_default(),
                    crate::paperwork_worker::Outcome::Cancelled => bail!(crate::t!("Cancelled.")),
                    crate::paperwork_worker::Outcome::TimedOut => {
                        warnings.push(crate::t!("Page {number}: OCR timed out", number = crate::paperwork_worker::page_number(path)));
                        String::new()
                    }
                    crate::paperwork_worker::Outcome::Failed(error) => {
                        warnings.push(format!("{}: {error}", crate::t!("Page {number}", number = crate::paperwork_worker::page_number(path))));
                        String::new()
                    }
                }
            };
            let page = crate::model::Page { id, image, ocr: text, rotation: 0, crop: [0.0, 0.0, 1.0, 1.0], width, height };
            // Positions des mots fournies par Paperwork : reprises pour les cadres de recherche.
            if let Ok(hocr) = std::fs::read(path.with_extension("words")) {
                let found = hocr_words(&String::from_utf8_lossy(&hocr), raster.image.width(), raster.image.height());
                if !found.is_empty() {
                    let _ = crate::words::save(root, &page, &found);
                }
            }
            document.pages.push(page);
        }
    }
    if document.pages.is_empty() { bail!(crate::t!("No importable page")); }
    document.title = title(date, &document.ocr_text());
    if !warnings.is_empty() {
        document.title = format!("{} · {}", document.title, crate::t!("error: timeout or rendering"));
    }
    document.tags = labels(folder, &store)?;
    let source = folder.file_name().and_then(|v| v.to_str()).context(crate::t!("Invalid folder name"))?;
    store.save_paperwork_document(&document, source)?;
    Ok((document, warnings))
}

fn import_pdf(folder: &Path, pdf: &Path, root: &Path, document: &mut Document, language: OcrLanguage, cancel: &AtomicBool, warnings: &mut Vec<String>) -> Result<()> {
    let mut supplied = Vec::new();
    for number in 1.. {
        let text = supplied_text(folder, number)?;
        if text.is_empty() { break; }
        supplied.push(text);
    }
    let workspace = std::env::temp_dir().join("papier-paperwork").join(format!("pdf-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&workspace)?;
    std::fs::write(workspace.join("supplied.json"), serde_json::to_vec(&supplied)?)?;
    let timeout = std::env::var("PAPIER_PDF_TIMEOUT_MS").ok().and_then(|value| value.parse::<u64>().ok())
        .map(std::time::Duration::from_millis).unwrap_or(crate::paperwork_worker::DEFAULT_TIMEOUT);
    let (outcome, result) = crate::paperwork_worker::render_pdf(pdf, &workspace, language, cancel, timeout);
    if matches!(outcome, crate::paperwork_worker::Outcome::Cancelled) {
        let _ = std::fs::remove_dir_all(&workspace);
        bail!(crate::t!("Cancelled."));
    }
    let embedded = std::fs::read(workspace.join("text.json")).ok()
        .and_then(|bytes| serde_json::from_slice::<Vec<String>>(&bytes).ok())
        .unwrap_or_default();
    let mut paths = Vec::new();
    let mut texts = Vec::new();
    if let Some(result) = &result {
        if !result.pages.is_empty() {
            for (index, page) in result.pages.iter().enumerate() {
                paths.push(workspace.join(&page.image));
                let text = supplied.get(index).filter(|text| !text.trim().is_empty()).cloned()
                    .or_else(|| (!page.text.trim().is_empty()).then(|| page.text.clone()))
                    .or_else(|| embedded.get(index).filter(|text| !text.trim().is_empty()).cloned())
                    .unwrap_or_default();
                texts.push(text);
            }
        }
        if let Some(warning) = &result.warning { warnings.push(warning.clone()); }
    }
    match outcome {
        crate::paperwork_worker::Outcome::Completed => {}
        crate::paperwork_worker::Outcome::TimedOut => warnings.push(crate::t!("error: timed out").into()),
        crate::paperwork_worker::Outcome::Failed(error) => warnings.push(crate::t!("error: {error}", error = error)),
        crate::paperwork_worker::Outcome::Cancelled => unreachable!(),
    }
    if paths.is_empty() {
        let fallback = crate::paperwork_worker::fallback_image(&workspace)?;
        let count = supplied.len().max(embedded.len()).max(1);
        for index in 0..count {
            paths.push(fallback.clone());
            texts.push(supplied.get(index).cloned().or_else(|| embedded.get(index).cloned()).unwrap_or_default());
        }
        warnings.push(crate::t!("PDF kept with a replacement thumbnail").into());
    }
    crate::pages::append_files_with_text(&paths, &texts, root, document, language)?;
    let original = root.join("pages").join(&document.id).join("document-original.pdf");
    if let Some(parent) = original.parent() { std::fs::create_dir_all(parent)?; }
    std::fs::copy(pdf, &original).context(crate::t!("Could not make a local copy of the original PDF"))?;
    document.source_pdf = Some(format!("{}/document-original.pdf", document.id));
    let _ = std::fs::remove_dir_all(&workspace);
    Ok(())
}

/// Journal complet du dernier import, lisible pour le diagnostic.
fn write_log(root: &Path, report: &Report) {
    let mut text = format!(
        "Import Paperwork du {}\nimportés: {}\ndéjà importés: {}\ndossiers vides: {}\nnoms non reconnus: {}\nannulé: {}\n\n",
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S"),
        report.imported, report.skipped, report.empty.len(), report.unrecognized.len(), report.cancelled
    );
    for name in &report.empty { text.push_str(&format!("VIDE {name}\n")); }
    for name in &report.unrecognized { text.push_str(&format!("NOM {name}\n")); }
    for error in &report.errors { text.push_str(&format!("ERREUR {}\n", error.replace('\n', " | "))); }
    let _ = std::fs::write(root.join("import-paperwork.log"), text);
}

pub fn run(folder: PathBuf, root: PathBuf, language: OcrLanguage, sender: Sender<Event>, cancel: Arc<AtomicBool>) {
    let mut report = Report::default();
    let mut folders = match std::fs::read_dir(&folder) {
        Ok(entries) => {
            let mut folders = Vec::new();
            for entry in entries.filter_map(|entry| entry.ok()).filter(|entry| {
                entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false)
            }) {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name == "paperwork" {
                    continue;
                }
                match source_key(&name) {
                    Some(key) => folders.push((key, entry.path())),
                    None => report.unrecognized.push(name),
                }
            }
            report.unrecognized.sort();
            folders
        }
        Err(error) => {
            report.errors.push(crate::t!("Reading the library: {error}", error = error));
            let _ = sender.send(Event::Done(report));
            return;
        }
    };
    folders.sort_by(|(left, _), (right, _)| left.cmp(right));
    let total = folders.len();
    let _ = sender.send(Event::Started { total });
    for (index, (_, path)) in folders.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) { report.cancelled = true; break; }
        let source = path.file_name().and_then(|v| v.to_str()).unwrap_or("");
        let mut documents = Vec::new();
        match Store::open(root.clone()).and_then(|store| store.paperwork_source_imported(source)) {
            Ok(true) => report.skipped += 1,
            Ok(false) if is_empty_folder(path) => report.empty.push(source.to_owned()),
            Ok(false) => match import_one(path, &root, language, &cancel) {
                Ok((document, warnings)) => {
                    report.imported += 1;
                    for warning in warnings { report.errors.push(format!("{source} : {warning}")); }
                    documents.push(document);
                }
                Err(_) if cancel.load(Ordering::Relaxed) => { report.cancelled = true; break; }
                Err(error) => report.errors.push(format!("{source} : {error:#}")),
            },
            Err(error) => report.errors.push(format!("{source} : {error:#}")),
        }
        let _ = sender.send(Event::Progress { done:index + 1, total, current:source.to_owned(), documents });
    }
    write_log(&root, &report);
    let _ = sender.send(Event::Done(report));
}

#[cfg(test)]
mod tests {

    #[test]
    fn paperwork_label_colors_in_both_formats() {
        assert_eq!(label_line("diplome,rgb(30,144,255)"), Some(("diplome", "1e90ff".to_string())));
        assert_eq!(label_line("Justin 3D,rgba(193,126,94,1)"), Some(("Justin 3D", "c17e5e".to_string())));
        assert_eq!(label_line("Factures,#ffff00000000"), Some(("Factures", "ff0000".to_string())));
        assert_eq!(label_line("A, B,#aabbccddeeff"), Some(("A, B", "aaccee".to_string())));
    }

    use super::*;

    fn page(folder: &Path, name: &str) {
        image::DynamicImage::new_rgb8(12, 12).save(folder.join(name)).unwrap();
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "OCR Windows requis")]
    fn imports_three_examples_without_changing_sources() {
        // OCR Windows réel : dépend des langues installées et du binaire papier.exe
        // déjà compilé ; vérifié sur le PC de développement, pas sur GitHub Actions.
        if std::env::var_os("GITHUB_ACTIONS").is_some() {
            eprintln!("Test ignoré sur GitHub Actions.");
            return;
        }
        let temporary = tempfile::tempdir().unwrap();
        let library = temporary.path().join("library");
        let root = temporary.path().join("store");
        let one = library.join("20240103_1020_30");
        std::fs::create_dir_all(&one).unwrap();
        page(&one, "paper.1.jpg");
        page(&one, "paper.2.png");
        page(&one, "paper.2.edited.png");
        page(&one, "paper.1.thumb.jpg");
        page(&one, "rotated.1.bmp");
        std::fs::create_dir_all(one.join("paperwork")).unwrap();
        std::fs::write(one.join("paper.1.words"), r#"<html><body><span class='ocr_line'>Bonjour <span class='ocrx_word'>Monde</span> &amp; <span class='ocrx_word'>Papier</span></span></body></html>"#).unwrap();
        std::fs::write(one.join("paper.2.txt"), "Deuxième page").unwrap();
        std::fs::write(one.join("labels"), "Factures,#ffff00000000\nMaison,#aabbccddeeff\n").unwrap();
        let two = library.join("20240204_1121_31");
        std::fs::create_dir_all(&two).unwrap();
        page(&two, "paper.1.jpg");
        std::fs::write(two.join("paper.1.txt"), "Texte simple conservé").unwrap();
        let three = library.join("20240305_1222_32");
        std::fs::create_dir_all(&three).unwrap();
        let image = image::DynamicImage::new_rgb8(20, 20);
        let spec = crate::pdf::page_spec(&image).unwrap();
        crate::pdf::write_pdf(&three.join("doc.pdf"), &[spec], "Test", None).unwrap();
        std::fs::create_dir_all(library.join("paperwork")).unwrap();
        let before = std::fs::read_dir(&one).unwrap().count();
        let (sender, receiver) = std::sync::mpsc::channel();
        run(library.clone(), root.clone(), OcrLanguage::French, sender, Arc::new(AtomicBool::new(false)));
        let mut documents = Vec::new();
        let mut events = Vec::new();
        let report = loop {
            match receiver.recv().unwrap() {
                Event::Started { total } => events.push(format!("start:{total}")),
                Event::Progress { done, current, documents: mut new, .. } => {
                    events.push(format!("{done}:{current}"));
                    documents.append(&mut new);
                }
                Event::Done(report) => { println!("Bilan: {report:?}"); break report; },
            }
        };
        assert_eq!(events.first().map(String::as_str), Some("start:3"));
        assert_eq!(events.len(), 4);
        assert_eq!((report.imported, report.skipped, report.errors.len()), (3, 0, 0));
        assert_eq!(documents.len(), 3);
        assert_eq!(documents[0].pages.len(), 2);
        assert!(documents[0].pages[0].ocr.contains("Monde & Papier"));
        assert!(documents[0].title.contains("janvier 2024"));
        assert!(documents[0].title.contains("Monde Papier"));
        assert!(!documents[0].title.contains("Bonjour Monde &"));
        assert_eq!(documents[0].tags[0].color, "ff0000");
        assert!(documents[0].pages[1].image.ends_with(".jpg"));
        assert_eq!(std::fs::read(one.join("paper.1.jpg")).unwrap(), std::fs::read(root.join("pages").join(&documents[0].pages[0].image)).unwrap());
        assert_eq!(std::fs::read_dir(&one).unwrap().count(), before);
        let store = Store::open(root.clone()).unwrap();
        let tag = store.create_tag("Maison", "000000").unwrap();
        assert_eq!(tag.color, "aaccee");
        let (sender, receiver) = std::sync::mpsc::channel();
        run(library.clone(), root.clone(), OcrLanguage::French, sender, Arc::new(AtomicBool::new(false)));
        let report = loop {
            match receiver.recv().unwrap() { Event::Done(report) => break report, _ => {} }
        };
        assert_eq!((report.imported, report.skipped, report.errors.len()), (0, 3, 0));
        let (sender, receiver) = std::sync::mpsc::channel();
        run(library, root, OcrLanguage::French, sender, Arc::new(AtomicBool::new(true)));
        let report = loop {
            match receiver.recv().unwrap() { Event::Done(report) => break report, _ => {} }
        };
        assert!(report.cancelled);
        assert_eq!(report.imported, 0);
    }

    #[test]
    fn suffixed_sources_are_sorted_numerically_and_invalid_names_are_listed() {
        let temporary = tempfile::tempdir().unwrap();
        let library = temporary.path().join("library");
        let root = temporary.path().join("store");
        let names = [
            "20230223_1241_51_16",
            "20191118_1758_14_2",
            "20230223_1241_51_1",
            "20191118_1758_14_1",
            "nom-inconnu",
        ];
        for name in names {
            let folder = library.join(name);
            std::fs::create_dir_all(&folder).unwrap();
            page(&folder, "paper.1.jpg");
            std::fs::write(folder.join("paper.1.txt"), "Document exemple valide").unwrap();
        }
        let (sender, receiver) = std::sync::mpsc::channel();
        run(library, root.clone(), OcrLanguage::French, sender, Arc::new(AtomicBool::new(false)));
        let mut order = Vec::new();
        let report = loop {
            match receiver.recv().unwrap() {
                Event::Progress { current, .. } => order.push(current),
                Event::Done(report) => break report,
                Event::Started { .. } => {}
            }
        };
        assert_eq!(order, [
            "20191118_1758_14_1",
            "20191118_1758_14_2",
            "20230223_1241_51_1",
            "20230223_1241_51_16",
        ]);
        assert_eq!(report.imported, 4);
        assert_eq!(report.unrecognized, ["nom-inconnu"]);
        let store = Store::open(root).unwrap();
        for name in &names[..4] {
            assert!(store.paperwork_source_imported(name).unwrap(), "Le nom complet doit rester la clé : {name}");
        }
        assert!(!store.paperwork_source_imported("20230223_1241_51").unwrap());
    }

    #[test]
    fn pdf_is_rendered_with_supplied_text_and_corruption_does_not_block() {
        let temporary = tempfile::tempdir().unwrap();
        let library = temporary.path().join("library");
        let good = library.join("20130505_2146_38");
        std::fs::create_dir_all(&good).unwrap();
        let image = image::RgbImage::from_pixel(600, 800, image::Rgb([255, 255, 255]));
        let spec = crate::pdf::page_spec(&image::DynamicImage::ImageRgb8(image)).unwrap();
        crate::pdf::write_pdf(&good.join("doc.pdf"), &[spec], "Exemple PDF", None).unwrap();
        std::fs::write(good.join("paper.1.txt"), "Texte Paperwork déjà disponible").unwrap();
        let bad = library.join("20130505_2148_25");
        std::fs::create_dir_all(&bad).unwrap();
        std::fs::write(bad.join("doc.pdf"), b"%PDF-faux corrompu").unwrap();
        std::fs::write(bad.join("paper.1.txt"), "Texte du PDF corrompu").unwrap();
        let (sender, receiver) = std::sync::mpsc::channel();
        run(library, temporary.path().join("store"), OcrLanguage::French, sender, Arc::new(AtomicBool::new(false)));
        let report = loop {
            if let Event::Done(report) = receiver.recv().unwrap() { break report; }
        };
        assert_eq!(report.imported, 2, "{:?}", report.errors);
        let store = Store::open(temporary.path().join("store")).unwrap();
        let documents = store.documents().unwrap();
        assert_eq!(documents.len(), 2);
        assert!(documents.iter().any(|doc| doc.ocr_text().contains("Texte Paperwork déjà disponible")));
        let corrupt = documents.iter().find(|doc| doc.ocr_text().contains("Texte du PDF corrompu")).unwrap();
        assert!(corrupt.title.contains("en erreur"));
        assert!(corrupt.source_pdf.is_some());
        assert!(report.errors.iter().any(|error| error.contains("20130505_2148_25")));
    }

    #[test]
    #[cfg_attr(not(windows), ignore = "ping Windows requis")]
    fn worker_timeout_and_cancellation_interrupt_a_hung_pdf() {
        let temporary = tempfile::tempdir().unwrap();
        let pdf = temporary.path().join("doc.pdf");
        std::fs::write(&pdf, b"test").unwrap();
        let cancel = AtomicBool::new(false);
        let child = std::process::Command::new("ping").args(["-n", "10", "127.0.0.1"])
            .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
        let outcome = crate::paperwork_worker::supervise(child, &cancel, std::time::Duration::from_millis(150));
        assert!(matches!(outcome, crate::paperwork_worker::Outcome::TimedOut));
        let cancel = Arc::new(AtomicBool::new(false));
        let request = cancel.clone();
        let thread = std::thread::spawn(move || {
            let child = std::process::Command::new("ping").args(["-n", "10", "127.0.0.1"])
                .stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn().unwrap();
            crate::paperwork_worker::supervise(child, &request, std::time::Duration::from_secs(5))
        });
        std::thread::sleep(std::time::Duration::from_millis(100));
        cancel.store(true, Ordering::Relaxed);
        assert!(matches!(thread.join().unwrap(), crate::paperwork_worker::Outcome::Cancelled));
    }

    #[test]
    fn parses_word_spans_and_entities() {
        assert_eq!(hocr_text("<span class=\"ocr_line\"><span class=\"ocrx_word\">A &lt; B</span> <span class=\"ocrx_word\">&amp;</span></span>"), "A < B &");
        let words = hocr_words("<div class='ocr_page' title='image \"x.jpg\"; bbox 0 0 1000 2000'><span class='ocr_line' title='bbox 100 200 600 240'><span class='ocrx_word' title='bbox 100 200 400 240; x_wconf 93'>Fac&amp;ture</span> <span class='ocrx_word' title='bbox 450 200 600 240'>Eau</span></span></div>", 10, 10);
        assert_eq!(words.len(), 2);
        assert_eq!(words[0], crate::words::WordBox { text: "Fac&ture".into(), x: 0.1, y: 0.1, w: 0.3, h: 0.02 });
        assert_eq!(words[1].text, "Eau");
    }
}
