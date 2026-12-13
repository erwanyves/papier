use anyhow::{bail, Context, Result};
use chrono::Utc;
use font8x8::UnicodeFonts;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::{ColorType, DynamicImage, ImageEncoder, Rgb, RgbImage};
use std::io::Write;

const A4: (f32, f32) = (595.28, 841.89);

fn escape(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

/// Texte de la couche OCR en WinAnsi (police déclarée en /WinAnsiEncoding) :
/// les accents restent cherchables dans le PDF ; les caractères absents de
/// cet encodage deviennent « ? ». Parenthèses et barres obliques échappées.
fn win_ansi(text: &str) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(text.len());
    for c in text.chars() {
        let byte = match c {
            '\\' | '(' | ')' => {
                bytes.push(b'\\');
                c as u8
            }
            c if (c as u32) < 0x20 => b' ',
            c if (c as u32) < 0x7f => c as u8,
            c if (0xa0..=0xff).contains(&(c as u32)) => c as u32 as u8,
            '€' => 0x80,
            '‚' => 0x82,
            '„' => 0x84,
            '…' => 0x85,
            'Š' => 0x8a,
            'Œ' => 0x8c,
            'Ž' => 0x8e,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '–' => 0x96,
            '—' => 0x97,
            'š' => 0x9a,
            'œ' => 0x9c,
            'ž' => 0x9e,
            'Ÿ' => 0x9f,
            _ => b'?',
        };
        bytes.push(byte);
    }
    bytes
}

fn text(img: &mut RgbImage, x: i32, y: i32, value: &str, scale: u32, color: Rgb<u8>) {
    let mut cursor = x;
    for ch in value.chars() {
        if let Some(glyph) = font8x8::BASIC_FONTS
            .get(ch)
            .or_else(|| font8x8::BASIC_FONTS.get('?'))
        {
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        for sx in 0..scale {
                            for sy in 0..scale {
                                let px = cursor + (col * scale + sx) as i32;
                                let py = y + (row as u32 * scale + sy) as i32;
                                if px >= 0
                                    && py >= 0
                                    && px < img.width() as i32
                                    && py < img.height() as i32
                                {
                                    img.put_pixel(px as u32, py as u32, color);
                                }
                            }
                        }
                    }
                }
            }
        }
        cursor += (8 * scale) as i32;
    }
}

/// Texte en police bitmap 8×8 (repli quand aucune police système n'est trouvée).
pub fn draw_bitmap_text(img: &mut RgbImage, x: i32, y: i32, value: &str, scale: u32, color: Rgb<u8>) {
    text(img, x, y, value, scale, color)
}

/// A deliberately neutral sample page, not a reproduction of any existing document.
pub fn sample_page(number: u32) -> RgbImage {
    let mut img = RgbImage::from_pixel(1240, 1754, Rgb([255, 255, 255]));
    let ink = Rgb([48, 54, 65]);
    let muted = Rgb([124, 132, 145]);
    text(&mut img, 100, 94, "PAPIER", 4, Rgb([87, 105, 133]));
    text(&mut img, 100, 158, "ATELIER DES ARCHIVES", 2, muted);
    text(&mut img, 100, 260, "RECU DE CLASSEMENT", 4, ink);
    text(&mut img, 100, 322, "Exemple de document numerise", 2, muted);
    for y in [390, 391, 392] {
        for x in 100..1140 {
            img.put_pixel(x, y, Rgb([218, 222, 228]));
        }
    }
    text(&mut img, 100, 440, "REFERENCE", 2, muted);
    text(
        &mut img,
        100,
        480,
        &format!("PA-2026-{:03}", number + 41),
        3,
        ink,
    );
    text(&mut img, 100, 580, "DESCRIPTION", 2, muted);
    let lines = [
        "Classement et conservation de vos documents.",
        "Cette page sert a presenter la mise en page",
        "et a tester la recherche dans vos archives.",
        "",
        "Chaque document reste enregistre sur cet",
        "appareil. Vous pouvez ajouter des etiquettes,",
        "annoter son contenu et l'exporter en PDF.",
    ];
    for (i, line) in lines.iter().enumerate() {
        text(&mut img, 100, 635 + i as i32 * 42, line, 2, ink);
    }
    text(&mut img, 100, 1030, "DESTINATAIRE", 2, muted);
    text(&mut img, 100, 1070, "Dossier personnel", 2, ink);
    text(&mut img, 100, 1120, "12 rue des Archives", 2, ink);
    text(&mut img, 100, 1170, "75011 Paris", 2, ink);
    text(&mut img, 100, 1350, "TOTAL", 2, muted);
    text(&mut img, 100, 1400, "DOCUMENT NUMERIQUE", 3, ink);
    for y in 1490..1493 {
        for x in 100..1140 {
            img.put_pixel(x, y, Rgb([218, 222, 228]));
        }
    }
    text(
        &mut img,
        100,
        1570,
        "Document d'exemple - vos fichiers restent locaux",
        1,
        muted,
    );
    text(&mut img, 1080, 1570, &format!("{} / 3", number), 1, muted);
    img
}

pub fn sample_png(number: u32) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes).write_image(
        sample_page(number).as_raw(),
        1240,
        1754,
        ColorType::Rgb8.into(),
    )?;
    Ok(bytes)
}

#[derive(Clone)]
pub struct PageSpec {
    pub width: f32,
    pub height: f32,
    pub x: f32,
    pub y: f32,
    pub draw_width: f32,
    pub draw_height: f32,
    pub jpeg: Vec<u8>,
}

pub fn page_spec(image: &DynamicImage) -> Result<PageSpec> {
    let image = image.to_rgb8();
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90)
        .encode_image(&DynamicImage::ImageRgb8(image.clone()))?;
    let width = image.width() as f32;
    let height = image.height() as f32;
    let page_width = if width > height { A4.1 } else { A4.0 };
    let page_height = if width > height { A4.0 } else { A4.1 };
    let scale = (page_width / width).min(page_height / height);
    let draw_width = width * scale;
    let draw_height = height * scale;
    Ok(PageSpec {
        width: page_width,
        height: page_height,
        x: (page_width - draw_width) / 2.0,
        y: (page_height - draw_height) / 2.0,
        draw_width,
        draw_height,
        jpeg,
    })
}

fn object(data: &[u8]) -> Vec<u8> {
    let mut out = format!("<< /Length {} >>\nstream\n", data.len()).into_bytes();
    out.extend_from_slice(data);
    out.extend_from_slice(b"\nendstream");
    out
}

/// Write a standards-based image-only PDF without an external PDF installation.
pub fn write_pdf(
    path: &std::path::Path,
    pages: &[PageSpec],
    title: &str,
    ocr: Option<&[&str]>,
) -> Result<()> {
    write_pdf_with_outline(path, pages, title, ocr, &[])
}

/// Texte PDF en UTF-16BE (signets : accents et caractères hors ASCII).
fn utf16_text(text: &str) -> String {
    let mut hex = String::from("<FEFF");
    for unit in text.encode_utf16() {
        hex.push_str(&format!("{unit:04X}"));
    }
    hex.push('>');
    hex
}

/// Comme `write_pdf`, avec des signets : (titre, index de la première page).
/// Le lecteur PDF les affiche dans son panneau latéral.
pub fn write_pdf_with_outline(
    path: &std::path::Path,
    pages: &[PageSpec],
    title: &str,
    ocr: Option<&[&str]>,
    outline: &[(String, usize)],
) -> Result<()> {
    if pages.is_empty() {
        bail!(crate::t!("Add at least one page before exporting."));
    }
    let count = pages.len();
    let outline: Vec<&(String, usize)> = outline.iter().filter(|(_, page)| *page < count).collect();
    let outline_root = 5 + count * 4;
    let objects = 4 + count * 4 + if outline.is_empty() { 0 } else { 1 + outline.len() };
    let mut output = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = vec![0usize; objects + 1];
    let write_obj = |index: usize, bytes: &[u8], output: &mut Vec<u8>, offsets: &mut [usize]| {
        offsets[index] = output.len();
        output.extend_from_slice(format!("{} 0 obj\n", index).as_bytes());
        output.extend_from_slice(bytes);
        output.extend_from_slice(b"\nendobj\n");
    };
    let catalog = if outline.is_empty() {
        "<< /Type /Catalog /Pages 2 0 R >>".to_string()
    } else {
        format!("<< /Type /Catalog /Pages 2 0 R /Outlines {outline_root} 0 R /PageMode /UseOutlines >>")
    };
    write_obj(1, catalog.as_bytes(), &mut output, &mut offsets);
    let kids = (0..count)
        .map(|i| format!("{} 0 R", 5 + i * 4))
        .collect::<Vec<_>>()
        .join(" ");
    write_obj(
        2,
        format!("<< /Type /Pages /Count {} /Kids [{}] >>", count, kids).as_bytes(),
        &mut output,
        &mut offsets,
    );
    write_obj(
        3,
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
        &mut output,
        &mut offsets,
    );
    let info = format!(
        "<< /Title ({}) /Producer (Papier) /CreationDate (D:{}) >>",
        escape(title),
        Utc::now().format("%Y%m%d%H%M%S")
    );
    write_obj(4, info.as_bytes(), &mut output, &mut offsets);
    for (i, page) in pages.iter().enumerate() {
        let base = 5 + i * 4;
        write_obj(base,format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.2} {:.2}] /Resources << /XObject << /Im{} {} 0 R >> /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",page.width,page.height,i,base+1,base+2).as_bytes(),&mut output,&mut offsets);
        let rgb = image::load_from_memory(&page.jpeg)?.to_rgb8();
        write_obj(base+1,format!("<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream",rgb.width(),rgb.height(),page.jpeg.len()).as_bytes(),&mut output,&mut offsets);
        // Replace the object header just written with the binary stream, preserving its xref.
        output.truncate(offsets[base + 1]);
        output.extend_from_slice(format!("{} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /DCTDecode /Length {} >>\nstream\n",base+1,rgb.width(),rgb.height(),page.jpeg.len()).as_bytes());
        output.extend_from_slice(&page.jpeg);
        output.extend_from_slice(b"\nendstream\nendobj\n");
        let mut stream = format!(
            "q\n{:.3} 0 0 {:.3} {:.3} {:.3} cm\n/Im{} Do\nQ\n",
            page.draw_width, page.draw_height, page.x, page.y, i
        )
        .into_bytes();
        if let Some(text) = ocr.and_then(|lines| lines.get(i)) {
            stream.extend_from_slice(b"BT\n/F1 9 Tf\n3 Tr\n");
            for line in text.lines().filter(|line| !line.trim().is_empty()).take(65) {
                stream.extend_from_slice(b"1 0 0 1 40 30 Tm (");
                stream.extend_from_slice(&win_ansi(line));
                stream.extend_from_slice(b") Tj\n");
            }
            stream.extend_from_slice(b"ET\n");
        }
        write_obj(
            base + 2,
            object(&stream).as_slice(),
            &mut output,
            &mut offsets,
        );
        write_obj(
            base + 3,
            b"<< /Producer (Papier) >>",
            &mut output,
            &mut offsets,
        );
    }
    if !outline.is_empty() {
        let first = outline_root + 1;
        let last = outline_root + outline.len();
        write_obj(
            outline_root,
            format!("<< /Type /Outlines /First {first} 0 R /Last {last} 0 R /Count {} >>", outline.len()).as_bytes(),
            &mut output,
            &mut offsets,
        );
        for (index, (label, page)) in outline.iter().enumerate() {
            let number = first + index;
            let mut item = format!(
                "<< /Title {} /Parent {outline_root} 0 R /Dest [{} 0 R /Fit]",
                utf16_text(label),
                5 + page * 4
            );
            if index > 0 {
                item.push_str(&format!(" /Prev {} 0 R", number - 1));
            }
            if number < last {
                item.push_str(&format!(" /Next {} 0 R", number + 1));
            }
            item.push_str(" >>");
            write_obj(number, item.as_bytes(), &mut output, &mut offsets);
        }
    }
    let start = output.len();
    output.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects + 1).as_bytes());
    for offset in offsets.iter().skip(1) {
        output.extend_from_slice(format!("{:010} 00000 n \n", offset).as_bytes());
    }
    output.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 4 0 R >>\nstartxref\n{}\n%%EOF\n",
            objects + 1,
            start
        )
        .as_bytes(),
    );
    std::fs::File::create(path)?
        .write_all(&output)
        .context(crate::t!("Could not write the PDF"))?;
    Ok(())
}

#[cfg(test)]
mod win_ansi_tests {
    #[test]
    fn ocr_layer_keeps_accents() {
        assert_eq!(super::win_ansi("Échéance (3€)"), b"\xc9ch\xe9ance \\(3\x80\\)".to_vec());
        assert_eq!(super::win_ansi("œuvre 漢"), b"\x9cuvre ?".to_vec());
    }
}
