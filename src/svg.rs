//! Import des images SVG : le dessin est rendu en une page (resvg), et le texte
//! écrit comme texte dans le fichier est repris tel quel, sans OCR.

use crate::pages::RasterPage;
use anyhow::{Context, Result};
use image::{DynamicImage, Rgb, RgbImage};
use resvg::{tiny_skia, usvg};
use std::path::{Component, Path};
use std::sync::{Arc, OnceLock};

/// Extensions traitées par ce module (.svgz : SVG compressé).
pub const EXTENSIONS: &[&str] = &["svg", "svgz"];

/// Grand côté de la page rendue, en pixels (environ 190 ppp sur une page A4).
const LONG_SIDE: f32 = 2200.0;

pub fn is_svg(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Rend un fichier SVG. Le travail se fait dans un fil à grande pile : un fichier
/// très imbriqué, ou qui fait paniquer la bibliothèque, donne une simple erreur.
pub fn load(path: &Path) -> Result<RasterPage> {
    let unreadable = || crate::t!("Could not read the image {file}", file = path.display());
    let data = std::fs::read(path).with_context(unreadable)?;
    let folder = path.parent().map(Path::to_path_buf);
    let page = std::thread::Builder::new()
        .name("svg".into())
        .stack_size(64 * 1024 * 1024)
        .spawn(move || render(&data, folder))?
        .join()
        .map_err(|_| anyhow::anyhow!(unreadable()))?
        .with_context(unreadable)?;
    page.with_context(|| crate::t!("This SVG image is empty, or Papier cannot display its content: {file}", file = path.display()))
}

/// `None` si le fichier est lisible mais ne dessine rien.
fn render(data: &[u8], folder: Option<std::path::PathBuf>) -> Result<Option<RasterPage>> {
    let options = usvg::Options { resources_dir: folder, ..Default::default() };
    let files = usvg::ImageHrefResolver::default_string_resolver();
    let resolvers = usvg::Resolvers {
        image_href: usvg::ImageHrefResolver {
            // Images liées : seulement à côté du SVG ou plus bas. Un chemin absolu ou
            // réseau (\\serveur\…) ne doit pas être ouvert parce qu'un fichier le demande.
            resolve_string: Box::new(move |href, options, resolvers| {
                beside(href).then(|| files(href, options, resolvers)).flatten()
            }),
            ..Default::default()
        },
        font: fonts(),
    };
    let tree = usvg::Tree::from_data(data, &options, &resolvers)?;
    let size = tree.size();
    let scale = LONG_SIDE / size.width().max(size.height());
    let width = ((size.width() * scale).round() as u32).max(1);
    let height = ((size.height() * scale).round() as u32).max(1);
    let mut pixmap = tiny_skia::Pixmap::new(width, height).context("pixmap")?;
    resvg::render(&tree, tiny_skia::Transform::from_scale(scale, scale), &mut pixmap.as_mut());
    let Some(image) = on_paper(&pixmap) else { return Ok(None) };
    Ok(Some(RasterPage { image: DynamicImage::ImageRgb8(image), text: text(&tree) }))
}

fn beside(href: &str) -> bool {
    !href.contains([':', '\\']) && Path::new(href).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

/// Pose le dessin sur un fond blanc, ou sur un fond foncé si rien ne se verrait
/// sur du blanc (logo blanc sur fond transparent). `None` si rien n'est dessiné.
fn on_paper(pixmap: &tiny_skia::Pixmap) -> Option<RgbImage> {
    if pixmap.pixels().iter().all(|p| p.alpha() == 0) {
        return None;
    }
    // Couleurs prémultipliées : résultat = couleur + fond × (1 − alpha).
    let over = |p: &tiny_skia::PremultipliedColorU8, background: u32| {
        let rest = background * (255 - p.alpha() as u32) / 255;
        [p.red(), p.green(), p.blue()].map(|c| (c as u32 + rest).min(255) as u8)
    };
    let visible = |p| over(p, 255).iter().any(|c| *c < 240);
    let transparent = pixmap.pixels().iter().any(|p| p.alpha() == 0);
    let background = if transparent && !pixmap.pixels().iter().any(visible) { 48 } else { 255 };
    let mut image = RgbImage::new(pixmap.width(), pixmap.height());
    for (target, source) in image.pixels_mut().zip(pixmap.pixels()) {
        *target = Rgb(over(source, background));
    }
    Some(image)
}

/// Polices du système, lues une seule fois, au premier texte rencontré. Inter
/// (fournie avec Papier) remplace les familles génériques absentes du système.
fn fonts() -> &'static usvg::FontdbResolver {
    static FONTS: OnceLock<usvg::FontdbResolver> = OnceLock::new();
    FONTS.get_or_init(|| {
        usvg::FontdbResolver::new(|| {
            let mut db = usvg::fontdb::Database::new();
            db.load_system_fonts();
            db.load_font_data(include_bytes!("../assets/fonts/Inter-Regular.ttf").to_vec());
            db.load_font_data(include_bytes!("../assets/fonts/Inter-SemiBold.ttf").to_vec());
            let pick = |names: &[&'static str]| {
                let known = |name: &&&str| db.faces().any(|f| f.families.iter().any(|(family, _)| family == **name));
                names.iter().find(known).copied().unwrap_or("Inter")
            };
            let serif = pick(&["Times New Roman", "Times", "Liberation Serif", "DejaVu Serif"]);
            let sans = pick(&["Arial", "Helvetica", "Liberation Sans", "DejaVu Sans"]);
            let mono = pick(&["Courier New", "Courier", "Liberation Mono", "DejaVu Sans Mono"]);
            db.set_serif_family(serif);
            db.set_sans_serif_family(sans);
            db.set_monospace_family(mono);
            Arc::new(db)
        })
    })
}

/// Texte du SVG, dans l'ordre de lecture (ligne par ligne, de gauche à droite).
/// Vide si une image occupe la moitié du dessin : c'est alors l'OCR qui lit la page.
fn text(tree: &usvg::Tree) -> String {
    let mut pieces = Vec::new();
    let mut image_area = 0.0;
    collect(tree.root(), &mut pieces, &mut image_area);
    if image_area > tree.size().width() * tree.size().height() / 2.0 {
        return String::new();
    }
    pieces.sort_by(|a, b| a.0.y().total_cmp(&b.0.y()));
    let mut lines: Vec<Vec<(usvg::Rect, String)>> = Vec::new();
    for piece in pieces {
        let middle = |r: &usvg::Rect| r.y() + r.height() / 2.0;
        match lines.last_mut() {
            Some(line) if (middle(&piece.0) - middle(&line[0].0)).abs() < line[0].0.height().min(piece.0.height()) / 2.0 => line.push(piece),
            _ => lines.push(vec![piece]),
        }
    }
    lines
        .into_iter()
        .map(|mut line| {
            line.sort_by(|a, b| a.0.x().total_cmp(&b.0.x()));
            line.into_iter().map(|(_, text)| text).collect::<Vec<_>>().join(" ")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn collect(group: &usvg::Group, pieces: &mut Vec<(usvg::Rect, String)>, image_area: &mut f32) {
    for node in group.children() {
        match node {
            usvg::Node::Group(group) => collect(group, pieces, image_area),
            usvg::Node::Image(image) => {
                let area = image.abs_bounding_box();
                *image_area += area.width() * area.height();
            }
            usvg::Node::Text(text) => {
                if text.chunks().iter().flat_map(|c| c.spans()).any(|s| s.is_visible()) {
                    let content = joined(text.chunks());
                    if !content.trim().is_empty() {
                        pieces.push((text.abs_bounding_box(), content));
                    }
                }
            }
            usvg::Node::Path(_) => {}
        }
    }
}

/// Texte d'un élément `<text>`. Un morceau est créé à chaque position imposée : une
/// position plus basse ou revenue à gauche est une nouvelle ligne ; des caractères
/// placés un par un (exports PDF → SVG) forment un mot, sans espace ajoutée.
fn joined(chunks: &[usvg::TextChunk]) -> String {
    let mut content = String::new();
    let (mut last_x, mut last_y) = (None, None);
    let mut letter = false;
    for chunk in chunks {
        let one = chunk.text().chars().count() == 1;
        let back = matches!((last_x, chunk.x()), (Some(before), Some(x)) if x <= before);
        let moved = matches!((last_y, chunk.y()), (Some(before), Some(y)) if y != before);
        if !content.is_empty() {
            if back || moved {
                content.push('\n');
            } else if !(one && letter) {
                content.push(' ');
            }
        }
        content.push_str(chunk.text());
        last_x = chunk.x().or(last_x);
        last_y = chunk.y().or(last_y);
        letter = one;
    }
    content
        .lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(folder: &Path, name: &str, content: &str) -> std::path::PathBuf {
        let path = folder.join(name);
        std::fs::write(&path, content).unwrap();
        path
    }

    const INVOICE: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 210 297">
        <rect x="10" y="10" width="50" height="20" fill="#c00"/>
        <text x="150" y="100" font-size="8">45,90 €</text>
        <text x="20" y="100" font-size="8">Total à payer</text>
        <text x="20" y="60" font-size="8">Facture d'électricité</text></svg>"##;

    #[test]
    fn rendu_et_texte() {
        let dir = tempfile::tempdir().unwrap();
        let page = load(&write(dir.path(), "f.SVG", INVOICE)).unwrap();
        assert_eq!((page.image.width(), page.image.height()), (1556, 2200));
        assert_eq!(page.text, "Facture d'électricité\nTotal à payer 45,90 €");
        let image = page.image.to_rgb8();
        assert_eq!(image.get_pixel(5, 5).0, [255, 255, 255]);
        assert_eq!(image.get_pixel(250, 150).0, [204, 0, 0]);
    }

    #[test]
    fn lignes_et_lettres_placees() {
        let dir = tempfile::tempdir().unwrap();
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100">
            <text font-size="10"><tspan x="5" y="10">Facture 118</tspan><tspan x="5" dy="12">12 mars 2026</tspan></text>
            <text font-size="10" y="60" x="5 12 19 26 33 40 47">Le mois</text></svg>"#;
        assert_eq!(load(&write(dir.path(), "l.svg", svg)).unwrap().text, "Facture 118\n12 mars 2026\nLe mois");
    }

    #[test]
    fn dessin_blanc_reste_visible() {
        let dir = tempfile::tempdir().unwrap();
        let logo = r#"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="6" fill="white"/></svg>"#;
        let image = load(&write(dir.path(), "logo.svg", logo)).unwrap().image.to_rgb8();
        assert_eq!(image.get_pixel(5, 5).0, [48, 48, 48]);
        assert_eq!(image.get_pixel(1100, 1100).0, [255, 255, 255]);
    }

    #[test]
    fn fichiers_inutilisables() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(&write(dir.path(), "faux.svg", "pas du svg")).is_err());
        let empty = load(&write(dir.path(), "vide.svg", r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9"/>"#));
        assert!(format!("{:#}", empty.err().unwrap()).contains("vide"));
        let deep = format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="9" height="9">{}{}</svg>"#, "<g opacity='.9'>".repeat(5000), "</g>".repeat(5000));
        assert!(load(&write(dir.path(), "profond.svg", &deep)).is_err());
    }

    #[test]
    fn images_liees_seulement_a_cote() {
        for ok in ["photo.png", "./img/photo.png"] {
            assert!(beside(ok), "{ok}");
        }
        for no in ["../photo.png", "/etc/photo.png", r"C:\photo.png", r"\\serveur\p\photo.png", "//serveur/p/photo.png", "file:///photo.png", "https://exemple.be/p.png"] {
            assert!(!beside(no), "{no}");
        }
        let dir = tempfile::tempdir().unwrap();
        RgbImage::from_pixel(4, 4, Rgb([0, 0, 255])).save(dir.path().join("photo.png")).unwrap();
        let scan = r#"<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><image href="photo.png" width="4" height="4"/><text font-size="1" y="2">a</text></svg>"#;
        let page = load(&write(dir.path(), "scan.svg", scan)).unwrap();
        assert_eq!(page.image.to_rgb8().get_pixel(2000, 2000).0, [0, 0, 255]);
        assert_eq!(page.text, "", "image dominante : l'OCR lira la page");
    }

    #[test]
    fn import_garde_l_original() {
        let dir = tempfile::tempdir().unwrap();
        let source = write(dir.path(), "facture.svg", INVOICE);
        let (files, ignored) = crate::pages::importable_files(&[source.clone()]);
        assert_eq!((files.len(), ignored), (1, 0));
        let root = dir.path().join("base");
        let report = crate::pages::import_files(&files, &root, None, crate::model::OcrLanguage::French).unwrap();
        let document = &report.documents[0];
        assert_eq!(document.pages.len(), 1);
        assert!(document.pages[0].ocr.contains("45,90 €"));
        assert_eq!(std::fs::read(&crate::pages::originals(&root, document)[0]).unwrap(), std::fs::read(&source).unwrap());
        assert!(crate::pages::native_export_useful(&root, document));
    }
}
