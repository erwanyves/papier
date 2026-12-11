//! Empreinte des fichiers importés (SHA-256 du contenu) : sert à repérer un
//! fichier déjà importé, même renommé ou déplacé.
use anyhow::Result;
use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Empreinte (hexadécimal) et taille d'un fichier.
pub fn of_file(path: &Path) -> Result<(String, u64)> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1 << 16];
    let mut size = 0u64;
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        size += read as u64;
        hasher.update(&buffer[..read]);
    }
    let hash = hasher.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((hash, size))
}

/// Fichier proposé à l'import alors que son contenu est déjà dans la base.
#[derive(Clone, Debug, PartialEq)]
pub struct Duplicate {
    pub path: PathBuf,
    /// Document qui contient déjà ce fichier.
    pub document_id: String,
    pub title: String,
    pub imported_at: DateTime<Utc>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_content_same_fingerprint() {
        let folder = tempfile::tempdir().unwrap();
        let a = folder.path().join("a.pdf");
        let b = folder.path().join("autre nom.pdf");
        let c = folder.path().join("c.pdf");
        std::fs::write(&a, b"%PDF contenu").unwrap();
        std::fs::write(&b, b"%PDF contenu").unwrap();
        std::fs::write(&c, b"%PDF autre contenu").unwrap();
        assert_eq!(of_file(&a).unwrap(), of_file(&b).unwrap());
        assert_ne!(of_file(&a).unwrap().0, of_file(&c).unwrap().0);
        assert_eq!(of_file(&a).unwrap().1, 12);
    }
}
