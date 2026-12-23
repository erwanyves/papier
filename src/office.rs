//! Import des documents bureautiques et texte : Word (.docx, .doc), OpenDocument
//! (.odt), RTF et fichiers texte.
//!
//! Deux chemins :
//! 1. **LibreOffice présent** : conversion en PDF (`soffice --headless`), puis le
//!    PDF suit le circuit habituel. Pages fidèles (mise en forme, images).
//! 2. **Sans LibreOffice** : le texte est extrait directement (.docx, .odt, texte)
//!    et mis en page sur des pages A4 générées. Le texte reste exact et cherchable.
//!    Les formats .doc et .rtf demandent LibreOffice.

use crate::pages::RasterPage;
use anyhow::{bail, Context, Result};
use image::{DynamicImage, Rgb, RgbImage};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

/// Extensions traitées par ce module.
pub const EXTENSIONS: &[&str] = &["docx", "docm", "odt", "doc", "rtf", "txt", "text", "md", "csv", "log"];
/// Extensions acceptées par les boîtes d'import (PDF, images et bureautique).
pub const ALL_IMPORT_EXTENSIONS: &[&str] = &[
    "pdf", "png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff", "svg", "svgz", "docx", "docm", "odt", "doc", "rtf", "txt", "text", "md", "csv", "log",
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Docx,
    Odt,
    LegacyOnly, // .doc, .rtf : LibreOffice indispensable
    Text,
}

fn kind(path: &Path) -> Option<Kind> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "docx" | "docm" => Kind::Docx,
        "odt" => Kind::Odt,
        "doc" | "rtf" => Kind::LegacyOnly,
        "txt" | "text" | "md" | "csv" | "log" => Kind::Text,
        _ => return None,
    })
}

pub fn is_office(path: &Path) -> bool {
    kind(path).is_some()
}

/// Fichiers temporaires de Word (`~$rapport.docx`) et verrous LibreOffice
/// (`.~lock.rapport.odt#`) : à ne jamais importer.
pub fn is_temporary(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .map(|n| n.starts_with("~$") || n.starts_with(".~lock."))
        .unwrap_or(false)
}

// ---------------------------------------------------------------- LibreOffice

/// Chemin de `soffice`, cherché une seule fois : PATH, puis emplacements Windows habituels.
pub fn libreoffice() -> Option<&'static Path> {
    static FOUND: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOUND
        .get_or_init(|| {
            if let Ok(path) = which::which("soffice") {
                return Some(path);
            }
            let mut candidates = Vec::new();
            for variable in ["ProgramFiles", "ProgramFiles(x86)", "ProgramW6432"] {
                if let Some(base) = std::env::var_os(variable) {
                    candidates.push(PathBuf::from(base).join("LibreOffice").join("program").join("soffice.exe"));
                }
            }
            candidates.push(PathBuf::from(r"C:\Program Files\LibreOffice\program\soffice.exe"));
            candidates.push(PathBuf::from("/usr/bin/soffice"));
            candidates.push(PathBuf::from("/Applications/LibreOffice.app/Contents/MacOS/soffice"));
            candidates.into_iter().find(|p| p.is_file())
        })
        .as_deref()
}

/// Convertit `source` en PDF dans `out_dir`. Utilise un profil LibreOffice dédié,
/// sinon la conversion échoue en silence quand LibreOffice est déjà ouvert.
fn convert_to_pdf(soffice: &Path, source: &Path, out_dir: &Path) -> Result<PathBuf> {
    std::fs::create_dir_all(out_dir)?;
    // LibreOffice exige une URL file:/// pour le profil.
    let profile = std::env::temp_dir().join("papier-libreoffice-profil");
    let profile_path = profile.to_string_lossy().replace('\\', "/");
    let mut encoded = String::new();
    for byte in profile_path.trim_start_matches('/').bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b':' | b'-' | b'_' | b'.' | b'~' => encoded.push(byte as char),
            _ => encoded.push_str(&format!("%{byte:02X}")),
        }
    }
    let profile_url = format!("file:///{encoded}");
    let mut command = Command::new(soffice);
    command
        .arg(format!("-env:UserInstallation={profile_url}"))
        .args(["--headless", "--norestore", "--nologo", "--nodefault", "--convert-to", "pdf", "--outdir"])
        .arg(out_dir)
        .arg(source)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let mut child = command.spawn().context(crate::t!("Could not start LibreOffice"))?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            break;
        }
        // Le premier lancement (création du profil) peut prendre une vingtaine de secondes.
        if started.elapsed() > Duration::from_secs(180) {
            let _ = child.kill();
            bail!(crate::t!("LibreOffice is not responding (conversion abandoned after 3 minutes)"));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    let stem = source.file_stem().context(crate::t!("Invalid file name"))?;
    let pdf = out_dir.join(stem).with_extension("pdf");
    if !pdf.is_file() {
        bail!(crate::t!("LibreOffice did not produce a PDF"));
    }
    Ok(pdf)
}

// ---------------------------------------------------------------- Extraction du texte

/// Texte brut du document, sans LibreOffice.
pub fn extract_text(path: &Path) -> Result<String> {
    match kind(path).context(crate::t!("Format not supported"))? {
        Kind::Docx => xml_text(&zip_entry(path, "word/document.xml")?, Flavor::Word),
        Kind::Odt => xml_text(&zip_entry(path, "content.xml")?, Flavor::OpenDocument),
        Kind::Text => Ok(decode_text(&std::fs::read(path)?)),
        Kind::LegacyOnly => bail!(crate::t!("This format (.doc, .rtf) needs LibreOffice")),
    }
}

fn zip_entry(path: &Path, name: &str) -> Result<Vec<u8>> {
    let file = std::fs::File::open(path)?;
    let mut archive = zip::ZipArchive::new(file).context(crate::t!("The file is not a valid document (unreadable archive)"))?;
    let mut entry = archive.by_name(name).with_context(|| crate::t!("{name} missing from the document", name = name))?;
    let mut bytes = Vec::new();
    entry.read_to_end(&mut bytes)?;
    Ok(bytes)
}

#[derive(Clone, Copy, PartialEq)]
enum Flavor {
    Word,
    OpenDocument,
}

fn local_name(raw: &[u8]) -> &[u8] {
    raw.rsplit(|b| *b == b':').next().unwrap_or(raw)
}

fn xml_text(xml: &[u8], flavor: Flavor) -> Result<String> {
    use quick_xml::events::Event;
    let mut reader = quick_xml::Reader::from_reader(xml);
    let mut buffer = Vec::new();
    let mut out = String::new();
    // Word : seul le contenu de <w:t> est du texte. OpenDocument : tout le texte du corps.
    let mut in_word_text = false;
    // OpenDocument : on ignore les notes, annotations et la zone de suivi des modifications.
    let mut skip_depth = 0usize;
    loop {
        match reader.read_event_into(&mut buffer) {
            Ok(Event::Start(e)) => {
                let name = e.name();
                let local = local_name(name.as_ref());
                match flavor {
                    Flavor::Word => match local {
                        b"t" => in_word_text = true,
                        b"tab" => out.push('\t'),
                        b"br" | b"cr" => out.push('\n'),
                        _ => {}
                    },
                    Flavor::OpenDocument => {
                        if skip_depth > 0 || matches!(local, b"annotation" | b"tracked-changes" | b"note-citation") {
                            skip_depth += 1;
                        }
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let name = e.name();
                let local = local_name(name.as_ref());
                match (flavor, local) {
                    (_, b"tab") => out.push('\t'),
                    (Flavor::Word, b"br" | b"cr") | (Flavor::OpenDocument, b"line-break") => out.push('\n'),
                    (Flavor::Word, b"p") | (Flavor::OpenDocument, b"p" | b"h") => out.push('\n'),
                    (Flavor::OpenDocument, b"s") if skip_depth == 0 => {
                        let count = e
                            .attributes()
                            .flatten()
                            .find(|a| local_name(a.key.as_ref()) == b"c")
                            .and_then(|a| std::str::from_utf8(&a.value).ok().and_then(|v| v.parse::<usize>().ok()))
                            .unwrap_or(1);
                        out.push_str(&" ".repeat(count.min(200)));
                    }
                    _ => {}
                }
            }
            Ok(Event::End(e)) => {
                let name = e.name();
                let local = local_name(name.as_ref());
                match flavor {
                    Flavor::Word => match local {
                        b"t" => in_word_text = false,
                        b"p" => out.push('\n'),
                        _ => {}
                    },
                    Flavor::OpenDocument => {
                        if skip_depth > 0 {
                            skip_depth -= 1;
                        } else if matches!(local, b"p" | b"h") {
                            out.push('\n');
                        }
                    }
                }
            }
            Ok(Event::Text(t)) => {
                let wanted = match flavor {
                    Flavor::Word => in_word_text,
                    Flavor::OpenDocument => skip_depth == 0,
                };
                if wanted {
                    let raw = String::from_utf8_lossy(t.as_ref()).into_owned();
                    out.push_str(&unescape_xml(&raw));
                }
            }
            Ok(Event::GeneralRef(r)) => {
                let wanted = match flavor {
                    Flavor::Word => in_word_text,
                    Flavor::OpenDocument => skip_depth == 0,
                };
                if wanted {
                    let raw = String::from_utf8_lossy(r.as_ref()).into_owned();
                    out.push_str(&unescape_xml(&format!("&{raw};")));
                }
            }
            Ok(Event::Eof) => break,
            Err(error) => bail!(crate::t!("Unreadable XML content: {error}", error = error)),
            _ => {}
        }
        buffer.clear();
    }
    Ok(tidy(&out))
}

fn unescape_xml(text: &str) -> String {
    if !text.contains('&') {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = rest.find('&') {
        out.push_str(&rest[..start]);
        let tail = &rest[start..];
        let Some(end) = tail.find(';') else {
            out.push_str(tail);
            return out;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32)
            }
            _ if entity.starts_with('#') => entity[1..].parse::<u32>().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => out.push(c),
            None => out.push_str(&tail[..=end]),
        }
        rest = &tail[end + 1..];
    }
    out.push_str(rest);
    out
}

/// Supprime les espaces en fin de ligne et limite les lignes vides consécutives à une.
fn tidy(text: &str) -> String {
    let mut out = String::new();
    let mut blank = 0;
    for line in text.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            blank += 1;
            if blank > 1 {
                continue;
            }
        } else {
            blank = 0;
        }
        out.push_str(line);
        out.push('\n');
    }
    out.trim().to_string()
}

/// UTF-8 (avec ou sans BOM), UTF-16 avec BOM, sinon Windows-1252 (anciens fichiers Windows).
pub fn decode_text(bytes: &[u8]) -> String {
    let text = if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(rest).into_owned()
    } else if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let little = bytes[0] == 0xFF;
        let units = bytes[2..]
            .chunks_exact(2)
            .map(|c| if little { u16::from_le_bytes([c[0], c[1]]) } else { u16::from_be_bytes([c[0], c[1]]) })
            .collect::<Vec<_>>();
        String::from_utf16_lossy(&units)
    } else if let Ok(text) = std::str::from_utf8(bytes) {
        text.to_string()
    } else {
        bytes.iter().map(|b| windows_1252(*b)).collect()
    };
    tidy(&text.replace("\r\n", "\n").replace('\r', "\n"))
}

fn windows_1252(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8D}', 'Ž', '\u{8F}',
        '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9D}', 'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9F => HIGH[(byte - 0x80) as usize],
        _ => byte as char,
    }
}

// ---------------------------------------------------------------- Mise en page du texte

const PAGE_W: u32 = 1240; // A4 à 150 ppp
const PAGE_H: u32 = 1754;
const MARGIN: u32 = 120;
const FONT_PX: f32 = 25.0; // ≈ 12 pt à 150 ppp
const LINE_PX: u32 = 34;

fn system_font() -> Option<&'static ab_glyph::FontVec> {
    static FONT: OnceLock<Option<ab_glyph::FontVec>> = OnceLock::new();
    FONT.get_or_init(|| {
        let mut folders = Vec::new();
        if let Some(windir) = std::env::var_os("WINDIR") {
            folders.push(PathBuf::from(windir).join("Fonts"));
        }
        folders.push(PathBuf::from(r"C:\Windows\Fonts"));
        folders.push(PathBuf::from("/usr/share/fonts/truetype/dejavu"));
        folders.push(PathBuf::from("/usr/share/fonts/truetype/liberation"));
        let names = ["segoeui.ttf", "arial.ttf", "calibri.ttf", "DejaVuSans.ttf", "LiberationSans-Regular.ttf"];
        for folder in &folders {
            for name in names {
                if let Ok(bytes) = std::fs::read(folder.join(name)) {
                    if let Ok(font) = ab_glyph::FontVec::try_from_vec(bytes) {
                        return Some(font);
                    }
                }
            }
        }
        None
    })
    .as_ref()
}

/// Largeur d'un texte en pixels (police système, ou police bitmap 8×8 agrandie ×3).
fn width_of(text: &str) -> u32 {
    match system_font() {
        Some(font) => imageproc::drawing::text_size(ab_glyph::PxScale::from(FONT_PX), font, text).0,
        None => text.chars().count() as u32 * 24,
    }
}

/// Découpe le texte en lignes qui tiennent dans la largeur utile.
fn wrap(text: &str) -> Vec<String> {
    let usable = PAGE_W - 2 * MARGIN;
    let mut lines = Vec::new();
    for paragraph in text.split('\n') {
        let paragraph = paragraph.replace('\t', "    ");
        if paragraph.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        let mut current = String::new();
        for word in paragraph.split(' ') {
            let candidate = if current.is_empty() { word.to_string() } else { format!("{current} {word}") };
            if width_of(&candidate) <= usable {
                current = candidate;
                continue;
            }
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
            // Mot plus long que la ligne (adresse, URL…) : coupé par caractères.
            let mut piece = String::new();
            for c in word.chars() {
                piece.push(c);
                if width_of(&piece) > usable {
                    piece.pop();
                    lines.push(std::mem::take(&mut piece));
                    piece.push(c);
                }
            }
            current = piece;
        }
        lines.push(current);
    }
    lines
}

fn draw_line(image: &mut RgbImage, y: u32, line: &str) {
    let black = Rgb([20u8, 20, 20]);
    match system_font() {
        Some(font) => imageproc::drawing::draw_text_mut(image, black, MARGIN as i32, y as i32, ab_glyph::PxScale::from(FONT_PX), font, line),
        None => crate::pdf::draw_bitmap_text(image, MARGIN as i32, y as i32, line, 3, black),
    }
}

/// Met le texte en page sur des pages A4 blanches. Chaque page garde son propre texte.
pub fn render_text_pages(text: &str) -> Vec<RasterPage> {
    let lines = wrap(text);
    let per_page = ((PAGE_H - 2 * MARGIN) / LINE_PX).max(1) as usize;
    let mut pages = Vec::new();
    for chunk in lines.chunks(per_page) {
        // Pas de page composée uniquement de lignes vides.
        if chunk.iter().all(|l| l.trim().is_empty()) {
            continue;
        }
        let mut image = RgbImage::from_pixel(PAGE_W, PAGE_H, Rgb([255, 255, 255]));
        for (index, line) in chunk.iter().enumerate() {
            draw_line(&mut image, MARGIN + index as u32 * LINE_PX, line);
        }
        pages.push(RasterPage {
            image: DynamicImage::ImageRgb8(image),
            text: chunk.join("\n").trim().to_string(),
        });
    }
    pages
}

// ---------------------------------------------------------------- Point d'entrée

/// Pages d'un document bureautique ou texte.
pub fn office_pages(path: &Path) -> Result<Vec<RasterPage>> {
    let kind = kind(path).context(crate::t!("Format not supported"))?;
    // Les fichiers texte n'ont aucune mise en forme : inutile de lancer LibreOffice.
    if kind != Kind::Text {
        if let Some(soffice) = libreoffice() {
            let workspace = std::env::temp_dir().join(format!("papier-office-{}", uuid::Uuid::new_v4()));
            let converted = convert_to_pdf(soffice, path, &workspace).and_then(|pdf| crate::pages::render_pdf_pages(&pdf));
            let _ = std::fs::remove_dir_all(&workspace);
            match converted {
                Ok(mut pages) => {
                    // Texte du PDF vide (rare) : on reprend le texte extrait du document.
                    if pages.iter().all(|p| p.text.trim().is_empty()) {
                        if let (Ok(text), Some(first)) = (extract_text(path), pages.first_mut()) {
                            first.text = text;
                        }
                    }
                    return Ok(pages);
                }
                // .doc/.rtf : pas de solution de repli.
                Err(error) if kind == Kind::LegacyOnly => return Err(error),
                Err(_) => {} // sinon, repli sur l'extraction du texte
            }
        } else if kind == Kind::LegacyOnly {
            bail!(crate::t!(
                "“{file}”: .doc and .rtf files need LibreOffice. Save it as .docx or .odt, or install LibreOffice.",
                file = path.file_name().and_then(|n| n.to_str()).unwrap_or("document")
            ));
        }
    }
    let text = extract_text(path)?;
    if text.trim().is_empty() {
        bail!(crate::t!("This document contains no text."));
    }
    Ok(render_text_pages(&text))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(path: &Path, name: &str, content: &str) {
        let file = std::fs::File::create(path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        zip.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
        zip.finish().unwrap();
    }

    #[test]
    fn docx_text_is_extracted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.docx");
        zip_with(&path, "word/document.xml", r#"<?xml version="1.0"?><w:document xmlns:w="x"><w:body><w:p><w:r><w:t>Facture n°</w:t></w:r><w:r><w:t xml:space="preserve"> 42 &amp; TVA</w:t></w:r></w:p><w:p><w:r><w:t>Été</w:t><w:tab/><w:t>2026</w:t></w:r></w:p></w:body></w:document>"#);
        assert_eq!(extract_text(&path).unwrap(), "Facture n° 42 & TVA\nÉté\t2026");
    }

    #[test]
    fn odt_text_is_extracted() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.odt");
        zip_with(&path, "content.xml", r#"<?xml version="1.0"?><office:document-content xmlns:office="o" xmlns:text="t"><office:body><office:text><text:h>Titre</text:h><text:p>Un<text:s text:c="2"/>deux<office:annotation><text:p>note cachée</text:p></office:annotation></text:p><text:p>L&apos;été</text:p></office:text></office:body></office:document-content>"#);
        assert_eq!(extract_text(&path).unwrap(), "Titre\nUn  deux\nL'été");
    }

    #[test]
    fn legacy_text_encodings_are_decoded() {
        assert_eq!(decode_text(&[0x45, 0x74, 0xE9, 0x20, 0x80]), "Eté €");
        assert_eq!(decode_text("\u{feff}déjà".as_bytes()), "déjà");
        assert_eq!(decode_text(&[0xFF, 0xFE, 0xE9, 0x00]), "é");
    }

    #[test]
    fn long_text_is_paginated() {
        let text = (0..200).map(|i| format!("Ligne {i}")).collect::<Vec<_>>().join("\n");
        let pages = render_text_pages(&text);
        assert!(pages.len() >= 4);
        assert!(pages[0].text.starts_with("Ligne 0"));
        assert!(pages.last().unwrap().text.ends_with("Ligne 199"));
    }

    #[test]
    fn temporary_files_are_ignored() {
        assert!(is_temporary(Path::new("~$rapport.docx")));
        assert!(is_temporary(Path::new(".~lock.rapport.odt#")));
        assert!(!is_temporary(Path::new("rapport.docx")));
    }
}
