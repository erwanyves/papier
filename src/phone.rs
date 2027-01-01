//! Fenêtre « Papier sur votre téléphone » : codes QR pour installer
//! l'application Android et pour lui transmettre les réglages du NAS.
//!
//! Le second code ne contient jamais le mot de passe.
use crate::nas::Connection;
use std::path::Path;

/// Toujours la dernière version publiée (le fichier garde le même nom).
pub const DOWNLOAD: &str = "https://github.com/erwanyves/papier-android/releases/latest/download/Papier-Android.apk";
pub const PROJECT_PAGE: &str = "https://github.com/erwanyves/papier-android";

/// Code QR : côté en modules, et modules noirs ligne par ligne.
pub struct Code {
    pub side: usize,
    pub dark: Vec<bool>,
}

pub fn code(text: &str) -> Option<Code> {
    // Correction la plus faible : des modules moins nombreux, donc plus gros à l'écran.
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::L).ok()?;
    Some(Code { side: code.width(), dark: code.to_colors().iter().map(|c| *c == qrcode::Color::Dark).collect() })
}

fn encoded(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Réglages lus par l'application Android (`NasLocation.fromCode`). `ip` lui
/// sert si elle ne trouve pas le NAS par son nom.
pub fn nas_link(connection: &Connection, folder: &Path, ip: Option<&str>) -> String {
    let (host, inside) = crate::nas::split_location(folder);
    format!(
        "papier://nas?adresse={}&dossier={}&identifiant={}&ip={}",
        encoded(&host),
        encoded(&inside.replace('\\', "/")),
        encoded(&connection.utilisateur),
        encoded(ip.unwrap_or_default())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_du_nas_sans_mot_de_passe() {
        let connection = Connection { partage: "\\\\NAS\\Docs".into(), utilisateur: "zoé & co".into() };
        let (_, folder) = crate::nas::parse_location("NAS", "Docs/Sauvegardes/Papier été").unwrap();
        let link = nas_link(&connection, &folder, Some("192.168.1.20"));
        assert_eq!(
            link,
            "papier://nas?adresse=NAS&dossier=Docs%2FSauvegardes%2FPapier%20%C3%A9t%C3%A9&identifiant=zo%C3%A9%20%26%20co&ip=192.168.1.20"
        );
        let code = code(&link).unwrap();
        assert_eq!(code.dark.len(), code.side * code.side);
    }
}
