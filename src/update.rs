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
            .context(crate::t!("Update failed"))
    }
}

/// Interroge GitHub. `Ok(None)` : Papier est à jour.
pub fn check() -> Result<Option<Available>> {
    let config = Config {
        endpoints: vec![ENDPOINT.parse().context(crate::t!("Invalid update address"))?],
        pubkey: PUBLIC_KEY.trim().to_string(),
        windows: Some(WindowsConfig {
            installer_args: None,
            install_mode: Some(WindowsUpdateInstallMode::Passive),
        }),
    };
    let current = Version::parse(current_version()).context(crate::t!("Invalid Papier version"))?;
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

/// Dernière version de Tesseract installable sous Windows : celle de l'installeur
/// publié par UB Mannheim (le projet Tesseract sort parfois des versions avant
/// qu'un installeur Windows existe).
pub fn latest_tesseract() -> Result<String> {
    let page = reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("Papier/", env!("CARGO_PKG_VERSION")))
        .build()?
        .get(crate::platform::tesseract_download_page())
        .send()
        .context(crate::t!("UB Mannheim page unreachable"))?
        .error_for_status()?
        .text()
        .context(crate::t!("UB Mannheim page unreadable"))?;
    latest_installer_version(&page).context(crate::t!("No installer found on the UB Mannheim page"))
}

/// Plus grande version des installeurs « tesseract-ocr-w64-setup-5.5.3.20260724.exe » cités.
fn latest_installer_version(page: &str) -> Option<String> {
    page.split("tesseract-ocr-w64-setup-")
        .skip(1)
        .filter_map(|rest| rest.split(".exe").next())
        .map(|version| version.trim_start_matches('v'))
        .filter(|version| version.len() < 40 && version.chars().all(|c| c.is_ascii_digit() || c == '.'))
        .map(|version| version_parts(version).iter().map(u32::to_string).collect::<Vec<_>>().join("."))
        .filter(|version| !version.is_empty())
        .reduce(|best, version| if is_newer(&version, &best) { version } else { best })
}

/// Les trois premiers nombres d'une version (« 5.5.0.20241111 » → 5, 5, 0).
fn version_parts(version: &str) -> Vec<u32> {
    version
        .split(|c: char| !c.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

/// Vrai si `latest` est plus récente que `installed`.
pub fn is_newer(latest: &str, installed: &str) -> bool {
    let (latest, installed) = (version_parts(latest), version_parts(installed));
    !latest.is_empty() && !installed.is_empty() && latest > installed
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_latest_installer_is_read_from_the_page() {
        let page = r#"<a href="https://github.com/tesseract-ocr/tesseract/releases/download/5.5.3/tesseract-ocr-w64-setup-5.5.3.20260724.exe">tesseract-ocr-w64-setup-5.5.3.20260724.exe</a> (64 bit) <a href="x/tesseract-ocr-w64-setup-5.4.0.20240606.exe">"#;
        assert_eq!(super::latest_installer_version(page).as_deref(), Some("5.5.3"));
        assert_eq!(super::latest_installer_version("rien"), None);
    }

    #[test]
    fn tesseract_versions_are_compared() {
        assert!(super::is_newer("5.5.3", "5.5.0.20241111"));
        assert!(super::is_newer("6.0.0", "5.5.1"));
        assert!(!super::is_newer("5.5.1", "5.5.1"));
        assert!(!super::is_newer("5.5.0", "5.5.0.20241111"));
        assert!(!super::is_newer("", "5.5.1"));
    }

    #[test]
    fn the_public_key_is_embedded() {
        assert!(super::PUBLIC_KEY.trim().len() > 40);
    }
}
