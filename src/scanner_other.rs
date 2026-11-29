//! Numérisation directe hors Windows : non disponible.
//! Sur macOS et Linux, on numérise avec l'outil du système (Capture d'image,
//! Simple Scan…) dans le dossier surveillé, que Papier importe automatiquement.
use crate::model::{ScanDevice, ScanSource};
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

pub fn discover() -> Result<Vec<ScanDevice>> {
    Ok(Vec::new())
}

pub fn scan(_device: &ScanDevice, _source: ScanSource, _folder: &Path) -> Result<Vec<PathBuf>> {
    bail!("La numérisation directe n'est disponible que sous Windows. Numérisez avec l'outil du système dans le dossier surveillé : Papier importera les fichiers automatiquement.")
}
