//! Mises à jour : au démarrage, Papier lit `latest.json` dans la dernière Release
//! GitHub. Les installeurs sont signés (minisign) : une mise à jour dont la
//! signature ne correspond pas à la clé publique intégrée est refusée.
use anyhow::{Context, Result};
use cargo_packager_updater::{
    semver::Version, Config, Update, UpdaterBuilder, WindowsConfig, WindowsUpdateInstallMode,
};
use std::time::Duration;

/// Page des versions, ouverte quand l'installation automatique n'est pas possible.
pub const RELEASES_PAGE: &str = "https://github.com/erwanyves/papier/releases/latest";
const ENDPOINT: &str = "https://github.com/erwanyves/papier/releases/latest/download/latest.json";
const PUBLIC_KEY: &str = include_str!("../assets/papier.key.pub");

pub fn current_version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Nouvelle version trouvée sur GitHub.
#[derive(Clone)]
pub struct Available {
    pub version: String,
    pub notes: Option<String>,
    update: Update,
}

impl Available {
    /// Vrai si Papier peut remplacer lui-même l'application installée :
    /// installeur Windows, application macOS ou AppImage Linux. Faux pour un
    /// paquet .deb ou une compilation lancée depuis le dossier `target`.
    pub fn can_install(&self) -> bool {
        let from_build_folder = std::env::current_exe()
            .map(|exe| exe.components().any(|part| part.as_os_str() == "target"))
            .unwrap_or(true);
        if from_build_folder {
            return false;
        }
        if cfg!(target_os = "linux") {
            std::env::var_os("APPIMAGE").is_some()
        } else {
            cfg!(any(windows, target_os = "macos"))
        }
    }

    /// Télécharge, vérifie la signature et installe. Sous Windows, l'installeur
    /// prend la main et Papier se ferme ; ailleurs, il faut relancer Papier.
    pub fn install(&self) -> Result<()> {
        self.update
            .download_and_install()
            .context("Mise à jour impossible")
    }
}

/// Interroge GitHub. `Ok(None)` : Papier est à jour.
pub fn check() -> Result<Option<Available>> {
    let config = Config {
        endpoints: vec![ENDPOINT.parse().context("Adresse de mise à jour invalide")?],
        pubkey: PUBLIC_KEY.trim().to_string(),
        windows: Some(WindowsConfig {
            installer_args: None,
            install_mode: Some(WindowsUpdateInstallMode::Passive),
        }),
    };
    let current = Version::parse(current_version()).context("Version de Papier invalide")?;
    let update = UpdaterBuilder::new(current, config)
        .timeout(Duration::from_secs(20))
        .build()?
        .check()?;
    Ok(update.map(|update| Available {
        version: update.version.trim_start_matches('v').to_string(),
        notes: update.body.clone().filter(|notes| !notes.trim().is_empty()),
        update,
    }))
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_public_key_is_embedded() {
        assert!(super::PUBLIC_KEY.trim().len() > 40);
    }
}
