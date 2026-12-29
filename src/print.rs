//! Impression d'un document, avec rotations et recadrages appliqués.
//!
//! - Windows : fenêtre d'impression du système (imprimante, pages, copies,
//!   recto verso…), puis pages dessinées sur l'imprimante (GDI).
//! - macOS et Linux : une fenêtre de Papier demande l'imprimante, les pages et
//!   les copies, puis un PDF est confié à CUPS (`lp`).
//!
//! Chaque page est agrandie ou réduite pour remplir la feuille sans être
//! coupée, et tournée si son sens n'est pas celui de la feuille.
use crate::model::Document;
#[cfg(windows)]
use crate::model::Page;
use anyhow::{Context, Result};
#[cfg(windows)]
use image::DynamicImage;
use std::path::Path;

/// Pages demandées (« 1-3, 5 »), numérotées à partir de 0, dans l'ordre et sans
/// répétition. `None` si le texte est illisible ou hors du document.
pub fn parse_pages(text: &str, count: usize) -> Option<Vec<usize>> {
    let mut pages = std::collections::BTreeSet::new();
    for part in text.split([',', ';', ' ']).map(str::trim).filter(|part| !part.is_empty()) {
        let (from, to) = part.split_once(['-', '–']).unwrap_or((part, part));
        let (from, to): (usize, usize) = (from.trim().parse().ok()?, to.trim().parse().ok()?);
        if from == 0 || to < from || to > count {
            return None;
        }
        pages.extend(from - 1..to);
    }
    (!pages.is_empty()).then(|| pages.into_iter().collect())
}

/// Image d'une page telle qu'elle est affichée.
#[cfg(windows)]
fn page_image(root: &Path, page: &Page) -> Result<DynamicImage> {
    let image = image::open(root.join("pages").join(&page.image))?;
    Ok(crate::pages::transformed(&image, page))
}

/// Place d'une image sur la feuille, en points de l'imprimante.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placement {
    /// Tourner l'image d'un quart de tour avant de la dessiner.
    pub turn: bool,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// `area` : zone imprimable en points ; `dpi` : points par pouce en largeur et
/// en hauteur (certaines imprimantes ont deux valeurs différentes).
pub fn place(image: (u32, u32), area: (i32, i32), dpi: (i32, i32)) -> Placement {
    let inches = (f64::from(area.0) / f64::from(dpi.0.max(1)), f64::from(area.1) / f64::from(dpi.1.max(1)));
    let turn = (image.0 > image.1) != (inches.0 > inches.1) && image.0 != image.1;
    let (w, h) = if turn { (image.1, image.0) } else { image };
    let (w, h) = (f64::from(w.max(1)), f64::from(h.max(1)));
    let scale = (inches.0 / w).min(inches.1 / h);
    let width = ((w * scale * f64::from(dpi.0)).round() as i32).min(area.0);
    let height = ((h * scale * f64::from(dpi.1)).round() as i32).min(area.1);
    Placement { turn, x: (area.0 - width) / 2, y: (area.1 - height) / 2, width, height }
}

/// Impression par CUPS (macOS et Linux).
#[cfg(not(windows))]
pub mod cups {
    use super::*;
    use std::process::Command;

    /// Choix faits dans la fenêtre « Imprimer ».
    #[derive(Clone, Debug, Default, PartialEq)]
    pub struct Options {
        /// Vide : imprimante par défaut.
        pub printer: String,
        pub copies: u32,
        pub two_sided: bool,
    }

    fn run(program: &str, arguments: &[&str]) -> Result<String> {
        let output = Command::new(program)
            .args(arguments)
            // Réponses non traduites, pour pouvoir les lire.
            .env("LC_ALL", "C")
            .output()
            .with_context(|| crate::t!("Printing service (CUPS) not found on this computer"))?;
        if !output.status.success() {
            anyhow::bail!("{}", String::from_utf8_lossy(&output.stderr).trim());
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Imprimantes du système, celle par défaut en tête.
    pub fn printers() -> Result<Vec<String>> {
        let list = match run("lpstat", &["-e"]) {
            Ok(list) => list,
            // Anciennes versions de CUPS : « nom accepting requests since… ».
            Err(_) => run("lpstat", &["-a"])?,
        };
        let mut names: Vec<String> = list.lines().filter_map(|line| line.split_whitespace().next()).map(str::to_string).collect();
        let default = run("lpstat", &["-d"]).unwrap_or_default();
        if let Some((_, default)) = default.trim().rsplit_once(": ") {
            if let Some(index) = names.iter().position(|name| name == default) {
                names[..=index].rotate_right(1);
            }
        }
        Ok(names)
    }

    /// Imprime les pages `pages` du document. Renvoie leur nombre.
    pub fn print(root: &Path, document: &Document, pages: &[usize], options: &Options) -> Result<usize> {
        let folder = std::env::temp_dir().join(format!("papier-impression-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&folder)?;
        let result = send(root, document, pages, options, &folder.join("document.pdf"));
        // `lp` a gardé sa propre copie.
        let _ = std::fs::remove_dir_all(&folder);
        result
    }

    fn send(root: &Path, document: &Document, pages: &[usize], options: &Options, file: &Path) -> Result<usize> {
        let mut part = document.clone();
        part.pages = pages.iter().filter_map(|&index| document.pages.get(index).cloned()).collect();
        crate::pages::export_document(root, &part, file, false)?;
        let copies = options.copies.max(1).to_string();
        let file = file.to_string_lossy();
        // Un titre qui commence par « - » serait pris pour une option.
        let title = document.title.trim_start_matches('-').trim();
        let title = if title.is_empty() { "Papier" } else { title };
        let sides = if options.two_sided { "sides=two-sided-long-edge" } else { "sides=one-sided" };
        let mut arguments = vec!["-n", &copies, "-t", title, "-o", "fit-to-page", "-o", sides];
        if !options.printer.is_empty() {
            arguments.extend(["-d", &options.printer]);
        }
        arguments.extend(["--", &file]);
        run("lp", &arguments)?;
        Ok(part.pages.len())
    }
}

/// Impression par Windows (fenêtre commune et GDI).
#[cfg(windows)]
pub mod gdi {
    use super::*;
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{GlobalFree, HGLOBAL, HWND};
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::Storage::Xps::{AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
    use windows::Win32::UI::Controls::Dialogs::*;

    /// Imprimante choisie, prête à dessiner. Fermée quand elle n'est plus utilisée.
    pub struct Printer(HDC);

    // Le contexte passe de la fenêtre au fil d'impression, jamais aux deux à la fois.
    unsafe impl Send for Printer {}

    impl Drop for Printer {
        fn drop(&mut self) {
            unsafe {
                let _ = DeleteDC(self.0);
            }
        }
    }

    /// Fenêtre d'impression de Windows. `current` : page affichée (à partir de
    /// 0). `None` : l'utilisateur a annulé.
    pub fn choose(owner: isize, count: usize, current: usize) -> Result<Option<(Printer, Vec<usize>)>> {
        let mut ranges = [PRINTPAGERANGE::default(); 32];
        ranges[0] = PRINTPAGERANGE { nFromPage: 1, nToPage: count as u32 };
        let mut dialog = PRINTDLGEXW {
            lStructSize: std::mem::size_of::<PRINTDLGEXW>() as u32,
            hwndOwner: HWND(owner as *mut _),
            // Copies et assemblage confiés au pilote : le recto verso reste juste.
            Flags: PD_RETURNDC | PD_USEDEVMODECOPIESANDCOLLATE | PD_NOSELECTION | PD_HIDEPRINTTOFILE | PD_ALLPAGES,
            nPageRanges: 1,
            nMaxPageRanges: ranges.len() as u32,
            lpPageRanges: ranges.as_mut_ptr(),
            nMinPage: 1,
            nMaxPage: count as u32,
            nCopies: 1,
            nStartPage: START_PAGE_GENERAL,
            ..Default::default()
        };
        if count <= 1 {
            dialog.Flags |= PD_NOPAGENUMS | PD_NOCURRENTPAGE;
        }
        let answer = unsafe { PrintDlgExW(&mut dialog) };
        for memory in [dialog.hDevMode, dialog.hDevNames] {
            if memory != HGLOBAL::default() {
                unsafe {
                    let _ = GlobalFree(Some(memory));
                }
            }
        }
        let printer = (!dialog.hDC.is_invalid()).then(|| Printer(dialog.hDC));
        answer.context(crate::t!("Could not open the print window"))?;
        if dialog.dwResultAction != PD_RESULT_PRINT {
            return Ok(None);
        }
        let printer = printer.context(crate::t!("Could not open the print window"))?;
        let has = |flag: PRINTDLGEX_FLAGS| dialog.Flags.0 & flag.0 != 0;
        let pages = if has(PD_CURRENTPAGE) {
            vec![current]
        } else if has(PD_PAGENUMS) {
            let chosen: std::collections::BTreeSet<usize> = ranges
                .iter()
                .take(dialog.nPageRanges as usize)
                .flat_map(|range| range.nFromPage.min(range.nToPage).max(1)..=range.nFromPage.max(range.nToPage).min(count as u32))
                .map(|number| number as usize - 1)
                .collect();
            chosen.into_iter().collect()
        } else {
            (0..count).collect()
        };
        Ok(Some((printer, pages)))
    }

    /// Imprime les pages `pages` du document. Renvoie leur nombre.
    pub fn print(printer: Printer, root: &Path, document: &Document, pages: &[usize]) -> Result<usize> {
        draw(&printer, root, document, pages, None)
    }

    /// `output` : fichier où écrire au lieu de l'imprimante (essais).
    fn draw(printer: &Printer, root: &Path, document: &Document, pages: &[usize], output: Option<&HSTRING>) -> Result<usize> {
        let dc = printer.0;
        let failed = || {
            anyhow::Error::from(windows::core::Error::from_win32()).context(crate::t!("The printer refused the document"))
        };
        let title = HSTRING::from(document.title.as_str());
        let info = DOCINFOW {
            cbSize: std::mem::size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: output.map_or(PCWSTR::null(), |file| PCWSTR(file.as_ptr())),
            ..Default::default()
        };
        if unsafe { StartDocW(dc, &info) } <= 0 {
            return Err(failed());
        }
        let mut count = 0;
        for page in pages.iter().filter_map(|&index| document.pages.get(index)) {
            let result = page_image(root, page).and_then(|image| {
                if draw_page(dc, &image) { Ok(()) } else { Err(failed()) }
            });
            if let Err(error) = result {
                unsafe { AbortDoc(dc) };
                return Err(error);
            }
            count += 1;
        }
        if unsafe { EndDoc(dc) } <= 0 {
            return Err(failed());
        }
        Ok(count)
    }

    fn draw_page(dc: HDC, image: &DynamicImage) -> bool {
        let cap = |index| unsafe { GetDeviceCaps(Some(dc), index) };
        let spot = place(
            (image.width(), image.height()),
            (cap(HORZRES), cap(VERTRES)),
            (cap(LOGPIXELSX), cap(LOGPIXELSY)),
        );
        let turned;
        let image = if spot.turn {
            turned = image.rotate90();
            &turned
        } else {
            image
        };
        let (width, height, bits) = bitmap(image);
        let header = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: height,
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB.0,
                biSizeImage: bits.len() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            if StartPage(dc) <= 0 {
                return false;
            }
            SetStretchBltMode(dc, HALFTONE);
            let _ = SetBrushOrgEx(dc, 0, 0, None);
            let lines = StretchDIBits(
                dc, spot.x, spot.y, spot.width, spot.height, 0, 0, width, height,
                Some(bits.as_ptr().cast()), &header, DIB_RGB_COLORS, SRCCOPY,
            );
            // 0 ou GDI_ERROR (-1) : rien n'a été dessiné.
            lines > 0 && EndPage(dc) > 0
        }
    }

    /// Image au format de Windows : bleu, vert, rouge ; dernière ligne en tête
    /// (des pilotes refusent l'autre sens) ; lignes alignées sur 4 octets.
    fn bitmap(image: &DynamicImage) -> (i32, i32, Vec<u8>) {
        let rgb = image.to_rgb8();
        let (width, height) = rgb.dimensions();
        let row = width as usize * 3;
        let stride = row.div_ceil(4) * 4;
        let mut bits = vec![0u8; stride * height as usize];
        for (source, target) in rgb.as_raw().chunks_exact(row).rev().zip(bits.chunks_exact_mut(stride)) {
            for (from, to) in source.chunks_exact(3).zip(target.chunks_exact_mut(3)) {
                to.copy_from_slice(&[from[2], from[1], from[0]]);
            }
        }
        (width as i32, height as i32, bits)
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn bitmap_is_bottom_up_and_aligned() {
            let mut image = image::RgbImage::new(1, 2);
            image.put_pixel(0, 0, image::Rgb([1, 2, 3]));
            image.put_pixel(0, 1, image::Rgb([4, 5, 6]));
            let (width, height, bits) = bitmap(&DynamicImage::ImageRgb8(image));
            assert_eq!((width, height, bits), (1, 2, vec![6, 5, 4, 0, 3, 2, 1, 0]));
        }

        /// Vraie impression : PAPIER_IMPRIMANTE (nom) et PAPIER_SORTIE (fichier).
        #[test]
        #[ignore]
        fn real_printer() {
            let folder = tempfile::tempdir().unwrap();
            let document = super::super::tests::two_pages(folder.path());
            let name = HSTRING::from(std::env::var("PAPIER_IMPRIMANTE").unwrap());
            let output = std::env::var("PAPIER_SORTIE").ok().map(HSTRING::from);
            let driver = HSTRING::from("WINSPOOL");
            let dc = unsafe { CreateDCW(PCWSTR(driver.as_ptr()), PCWSTR(name.as_ptr()), None, None) };
            assert!(!dc.is_invalid(), "imprimante introuvable");
            assert_eq!(draw(&Printer(dc), folder.path(), &document, &[0, 1], output.as_ref()).unwrap(), 2);
        }

        /// Vraie fenêtre d'impression, à valider à la main.
        #[test]
        #[ignore]
        fn real_window() {
            let folder = tempfile::tempdir().unwrap();
            let document = super::super::tests::two_pages(folder.path());
            let owner = unsafe { windows::Win32::UI::WindowsAndMessaging::GetDesktopWindow() };
            match choose(owner.0 as isize, 2, 1).unwrap() {
                None => println!("annulé"),
                Some((printer, pages)) => {
                    println!("pages {pages:?}");
                    assert_eq!(print(printer, folder.path(), &document, &pages).unwrap(), pages.len());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    /// Une page en hauteur avec un repère rouge en haut à gauche, une en largeur.
    pub(super) fn two_pages(root: &Path) -> Document {
        let mut document = Document::new("Essai d'impression");
        std::fs::create_dir_all(root.join("pages")).unwrap();
        for (id, width, height) in [("haut", 620u32, 877u32), ("large", 877, 620)] {
            let mut image = image::RgbImage::from_pixel(width, height, image::Rgb([225, 235, 245]));
            for (x, y) in (0..120).flat_map(|x| (0..60).map(move |y| (x, y))) {
                image.put_pixel(x, y, image::Rgb([220, 30, 30]));
            }
            image.save(root.join("pages").join(format!("{id}.png"))).unwrap();
            document.pages.push(Page {
                id: id.into(), image: format!("{id}.png"), ocr: String::new(), rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0], width, height,
            });
        }
        document
    }

    #[test]
    fn page_lists_are_read() {
        assert_eq!(parse_pages("1-3, 5", 5), Some(vec![0, 1, 2, 4]));
        assert_eq!(parse_pages("5;2 2", 5), Some(vec![1, 4]));
        for wrong in ["", " ", "0", "6", "3-1", "a", "1-", "2-9"] {
            assert_eq!(parse_pages(wrong, 5), None, "{wrong}");
        }
    }

    #[test]
    fn pages_fill_the_sheet_without_distortion() {
        // A4 en hauteur à 100 points par pouce.
        let sheet = (827, 1169);
        let page = place((2480, 3508), sheet, (100, 100));
        assert!(!page.turn);
        assert_eq!((page.width, page.height, page.x), (826, 1169, 0));
        // Page en largeur : tournée.
        let wide = place((3508, 2480), sheet, (100, 100));
        assert_eq!(Placement { turn: true, ..page }, wide);
        // Ticket étroit : toute la hauteur, centré.
        let ticket = place((300, 1200), sheet, (100, 100));
        assert_eq!((ticket.width, ticket.height, ticket.y), (292, 1169, 0));
        assert_eq!(ticket.x, (827 - 292) / 2);
        // Deux résolutions différentes : la page garde ses proportions sur le papier.
        let double = place((2480, 3508), (827 * 2, 1169), (200, 100));
        assert_eq!((double.width, double.height), (1653, page.height));
    }

    /// Vraie impression par CUPS : PAPIER_IMPRIMANTE (nom).
    #[cfg(not(windows))]
    #[test]
    #[ignore]
    fn real_cups() {
        let folder = tempfile::tempdir().unwrap();
        let document = two_pages(folder.path());
        let printer = std::env::var("PAPIER_IMPRIMANTE").unwrap();
        assert!(cups::printers().unwrap().contains(&printer));
        let options = cups::Options { printer, copies: 1, two_sided: false };
        assert_eq!(cups::print(folder.path(), &document, &[0, 1], &options).unwrap(), 2);
    }
}
