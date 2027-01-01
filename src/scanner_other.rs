//! Numérisation directe hors Windows : non disponible.
//! Sur macOS et Linux, on numérise avec l'outil du système (Capture d'image,
//! Simple Scan…) dans le dossier surveillé, que Papier importe automatiquement.
use crate::model::{ScanDevice, ScanSource};
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

pub fn discover() -> Result<Vec<ScanDevice>> {
    Ok(Vec::new())
}

/// Sources d'un scanner déjà ouvert : jamais, hors Windows.
pub fn known_sources(_id: &str) -> Option<(bool, bool)> {
    None
}

pub fn scan(_device: &ScanDevice, _source: ScanSource, _folder: &Path) -> Result<Vec<PathBuf>> {
    bail!(crate::t!("Direct scanning is only available on Windows. Scan with the system tool, then drag the files into the Papier window to import them."))
}
