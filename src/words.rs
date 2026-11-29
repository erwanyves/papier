//! Position des mots sur une page, pour encadrer les résultats de recherche.
//! Les coordonnées sont relatives (0 à 1) à l'image d'origine de la page, avant
//! rotation et rognage : elles restent valables quand la page est tournée ou rognée.
//! Fichier : `pages/<document>/<page>.words.json`, à côté de l'image.
use crate::model::Page;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WordBox {
    pub text: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl WordBox {
    /// Mot en pixels dans une image de `width` × `height` ; `None` si vide ou hors image.
    pub fn from_pixels(text: &str, x: f32, y: f32, w: f32, h: f32, width: f32, height: f32) -> Option<Self> {
        let text = text.trim();
        if text.is_empty() || width <= 0.0 || height <= 0.0 || w <= 0.0 || h <= 0.0 {
            return None;
        }
        Some(Self {
            text: text.to_string(),
            x: (x / width).clamp(0.0, 1.0),
            y: (y / height).clamp(0.0, 1.0),
            w: (w / width).clamp(0.0, 1.0),
            h: (h / height).clamp(0.0, 1.0),
        })
    }
}

pub fn path(root: &Path, page: &Page) -> PathBuf {
    root.join("pages").join(&page.image).with_extension("words.json")
}

pub fn load(root: &Path, page: &Page) -> Option<Vec<WordBox>> {
    let bytes = std::fs::read(path(root, page)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn save(root: &Path, page: &Page, words: &[WordBox]) -> std::io::Result<()> {
    let json = serde_json::to_vec(words).map_err(std::io::Error::other)?;
    std::fs::write(path(root, page), json)
}

/// Mots à encadrer pour une recherche (voir `query::Query::highlight_terms`).
pub fn terms(search: &str) -> Vec<String> {
    crate::query::parse(search).highlight_terms()
}

/// Vrai si le texte reconnu de la page contient l'un des termes.
pub fn page_matches(page: &Page, terms: &[String]) -> bool {
    if terms.is_empty() {
        return false;
    }
    let text = crate::query::normalize(&page.ocr);
    terms.iter().any(|term| text.contains(term.as_str()))
}

/// Mots de la page qui contiennent l'un des termes.
pub fn matching<'a>(words: &'a [WordBox], terms: &[String]) -> impl Iterator<Item = &'a WordBox> + 'a {
    let terms = terms.to_vec();
    words.iter().filter(move |word| {
        let text = crate::query::normalize(&word.text);
        terms.iter().any(|term| text.contains(term.as_str()))
    })
}

/// Rectangle (x0, y0, x1, y1), relatif à la page affichée (après rotation puis
/// rognage, comme `pages::transformed`). `None` si le mot est rogné.
pub fn displayed(word: &WordBox, rotation: i32, crop: [f32; 4]) -> Option<[f32; 4]> {
    let corners = [(word.x, word.y), (word.x + word.w, word.y + word.h)];
    let turn = |(u, v): (f32, f32)| match rotation.rem_euclid(360) {
        90 => (1.0 - v, u),
        180 => (1.0 - u, 1.0 - v),
        270 => (v, 1.0 - u),
        _ => (u, v),
    };
    let (a, b) = (turn(corners[0]), turn(corners[1]));
    let (x0, x1) = (a.0.min(b.0), a.0.max(b.0));
    let (y0, y1) = (a.1.min(b.1), a.1.max(b.1));
    // Mêmes bornes que pages::transformed.
    let cx = crop[0].clamp(0.0, 0.95);
    let cy = crop[1].clamp(0.0, 0.95);
    let cw = (crop[2].clamp(0.05, 1.0) - crop[0]).max(0.01);
    let ch = (crop[3].clamp(0.05, 1.0) - crop[1]).max(0.01);
    let r = [(x0 - cx) / cw, (y0 - cy) / ch, (x1 - cx) / cw, (y1 - cy) / ch];
    if r[2] <= 0.0 || r[3] <= 0.0 || r[0] >= 1.0 || r[1] >= 1.0 {
        return None;
    }
    Some([r[0].max(0.0), r[1].max(0.0), r[2].min(1.0), r[3].min(1.0)])
}

/// Mots d'un fichier TSV de Tesseract (`tesseract image stdout tsv`).
pub fn from_tesseract_tsv(tsv: &str) -> Vec<WordBox> {
    let mut size = None;
    let mut words = Vec::new();
    for line in tsv.lines().skip(1) {
        let cols: Vec<&str> = line.split('\t').collect();
        if cols.len() < 12 {
            continue;
        }
        let num = |i: usize| cols[i].trim().parse::<f32>().ok();
        let (Some(level), Some(x), Some(y), Some(w), Some(h)) = (num(0), num(6), num(7), num(8), num(9)) else {
            continue;
        };
        if level == 1.0 {
            size = Some((w, h));
        } else if level == 5.0 && num(10).unwrap_or(-1.0) >= 0.0 {
            if let Some((width, height)) = size {
                words.extend(WordBox::from_pixels(cols[11], x, y, w, h, width, height));
            }
        }
    }
    words
}

/// Mots du résultat de l'OCR Windows : première ligne « largeur hauteur »,
/// puis « x  y  largeur  hauteur  texte » séparés par des tabulations.
pub fn from_windows_ocr(output: &str) -> Vec<WordBox> {
    let mut lines = output.lines();
    let Some((width, height)) = lines.next().and_then(|first| {
        let mut parts = first.split_whitespace().map(|v| v.parse::<f32>().ok());
        Some((parts.next()??, parts.next()??))
    }) else {
        return Vec::new();
    };
    lines
        .filter_map(|line| {
            let cols: Vec<&str> = line.splitn(5, '\t').collect();
            if cols.len() < 5 {
                return None;
            }
            let n = |i: usize| cols[i].trim().replace(',', ".").parse::<f32>().ok();
            WordBox::from_pixels(cols[4], n(0)?, n(1)?, n(2)?, n(3)?, width, height)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn word(x: f32, y: f32, w: f32, h: f32) -> WordBox {
        WordBox { text: "Facture".into(), x, y, w, h }
    }

    fn close(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn rotations_follow_pages_transformed() {
        let w = word(0.1, 0.2, 0.3, 0.1); // x 0.1-0.4, y 0.2-0.3
        let full = [0.0, 0.0, 1.0, 1.0];
        assert!(close(displayed(&w, 0, full).unwrap(), [0.1, 0.2, 0.4, 0.3]));
        assert!(close(displayed(&w, 90, full).unwrap(), [0.7, 0.1, 0.8, 0.4]));
        assert!(close(displayed(&w, 180, full).unwrap(), [0.6, 0.7, 0.9, 0.8]));
        assert!(close(displayed(&w, 270, full).unwrap(), [0.2, 0.6, 0.3, 0.9]));
    }

    #[test]
    fn rotation_matches_the_image_crate() {
        // Un pixel repère en (1, 0) d'une image 4 × 2, tourné comme pages::transformed.
        let mut image = image::RgbImage::new(4, 2);
        image.put_pixel(1, 0, image::Rgb([255, 0, 0]));
        let image = image::DynamicImage::ImageRgb8(image);
        let w = word(0.25, 0.0, 0.25, 0.5); // ce pixel, en coordonnées relatives
        for rotation in [90, 180, 270] {
            let turned = match rotation {
                90 => image.rotate90(),
                180 => image.rotate180(),
                _ => image.rotate270(),
            }
            .to_rgb8();
            let (tw, th) = turned.dimensions();
            let r = displayed(&w, rotation, [0.0, 0.0, 1.0, 1.0]).unwrap();
            let (px, py) = ((r[0] * tw as f32) as u32, (r[1] * th as f32) as u32);
            assert_eq!(turned.get_pixel(px, py).0, [255, 0, 0], "rotation {rotation}");
        }
    }

    #[test]
    fn crop_rescales_and_hides_words_outside() {
        let crop = [0.1, 0.1, 0.6, 0.6];
        let inside = displayed(&word(0.2, 0.2, 0.1, 0.05), 0, crop).unwrap();
        assert!(close(inside, [0.2, 0.2, 0.4, 0.3]));
        assert!(displayed(&word(0.7, 0.7, 0.1, 0.05), 0, crop).is_none());
    }

    #[test]
    fn matching_ignores_case_and_finds_parts_of_words() {
        let words = vec![word(0.0, 0.0, 0.1, 0.1), WordBox { text: "Total".into(), ..word(0.0, 0.0, 0.1, 0.1) }];
        let found: Vec<_> = matching(&words, &terms("FACT")).map(|w| w.text.as_str()).collect();
        assert_eq!(found, ["Facture"]);
    }

    #[test]
    fn tesseract_tsv_is_normalized_by_page_size() {
        let tsv = "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   1\t1\t0\t0\t0\t0\t0\t0\t1000\t2000\t-1\t\n\
                   5\t1\t1\t1\t1\t1\t100\t200\t300\t40\t91.5\tFacture\n\
                   5\t1\t1\t1\t1\t2\t500\t200\t50\t40\t-1\t \n";
        assert_eq!(from_tesseract_tsv(tsv), vec![WordBox { text: "Facture".into(), x: 0.1, y: 0.1, w: 0.3, h: 0.02 }]);
    }

    #[test]
    fn windows_output_accepts_decimal_commas() {
        let out = "1000 2000\n100\t200\t300\t40\tFacture\n10,5\t20\t30\t4\tà\n";
        let words = from_windows_ocr(out);
        assert_eq!(words.len(), 2);
        assert_eq!(words[1].text, "à");
        assert!((words[1].x - 0.0105).abs() < 1e-6);
    }
}
