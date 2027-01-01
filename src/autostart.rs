//! Lancement de Papier à l'ouverture de session, seulement pour les rappels
//! d'échéance (`papier --rappels`, voir reminders.rs).
//!
//! Sans droits d'administrateur, pour l'utilisateur courant : clé `Run` du
//! registre sous Windows, agent de lancement sous macOS, dossier `autostart`
//! du bureau sous Linux.
use anyhow::{Context, Result};
use std::path::PathBuf;

/// Argument du lancement discret.
pub const ARGUMENT: &str = "--rappels";

/// Programme à lancer : l'AppImage elle-même et non son contenu, monté dans un
/// dossier temporaire qui change à chaque fois.
fn program() -> Result<PathBuf> {
    #[cfg(target_os = "linux")]
    if let Some(image) = std::env::var_os("APPIMAGE") {
        return Ok(PathBuf::from(image));
    }
    std::env::current_exe().context("Papier executable not found")
}

/// Inscrit (ou retire) le lancement à l'ouverture de session.
pub fn set(enabled: bool) -> Result<()> {
    if enabled {
        register(&program()?)
    } else {
        unregister()
    }
}

#[cfg(windows)]
const RUN_KEY: windows::core::PCWSTR = windows::core::w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Nom de la valeur, retirée aussi par packaging/installer.nsi.
#[cfg(windows)]
const RUN_VALUE: windows::core::PCWSTR = windows::core::w!("Papier rappels");

#[cfg(windows)]
fn register(program: &std::path::Path) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let mut command: Vec<u16> = vec![u16::from(b'"')];
    command.extend(program.as_os_str().encode_wide());
    command.extend(format!("\" {ARGUMENT}\0").encode_utf16());
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN_KEY,
            RUN_VALUE,
            REG_SZ.0,
            Some(command.as_ptr().cast()),
            (command.len() * 2) as u32,
        )
        .ok()
        .context("registry")
    }
}

#[cfg(windows)]
fn unregister() -> Result<()> {
    use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
    use windows::Win32::System::Registry::{RegDeleteKeyValueW, HKEY_CURRENT_USER};
    let result = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN_KEY, RUN_VALUE) };
    if result == ERROR_FILE_NOT_FOUND {
        return Ok(());
    }
    result.ok().context("registry")
}

#[cfg(target_os = "macos")]
fn entry() -> Result<PathBuf> {
    Ok(dirs::home_dir().context("home folder")?.join("Library/LaunchAgents/be.yvesg.papier.rappels.plist"))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn entry() -> Result<PathBuf> {
    Ok(dirs::config_dir().context("configuration folder")?.join("autostart/papier-rappels.desktop"))
}

#[cfg(unix)]
fn register(program: &std::path::Path) -> Result<()> {
    let program = program.to_str().context("Papier is in a folder whose name cannot be written")?;
    let text = if cfg!(target_os = "macos") { launch_agent(program) } else { desktop_entry(program) };
    let entry = entry()?;
    // Déjà à jour : rien à réécrire (macOS signale chaque nouvel élément d'ouverture).
    if std::fs::read_to_string(&entry).is_ok_and(|old| old == text) {
        return Ok(());
    }
    if let Some(folder) = entry.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(&entry, text)?;
    Ok(())
}

#[cfg(unix)]
fn unregister() -> Result<()> {
    match std::fs::remove_file(entry()?) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(error.into()),
        _ => Ok(()),
    }
}

/// Agent macOS : lancé à l'ouverture de session, pas relancé ensuite.
#[cfg(any(unix, test))]
fn launch_agent(program: &str) -> String {
    let program = program.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>be.yvesg.papier.rappels</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>{ARGUMENT}</string>
    </array>
    <key>RunAtLoad</key>
    <true/>
    <key>ProcessType</key>
    <string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// Entrée `autostart` : règles d'échappement de la clé `Exec` (freedesktop.org),
/// guillemets d'abord, puis barres obliques inverses de la chaîne elle-même.
#[cfg(any(unix, test))]
fn desktop_entry(program: &str) -> String {
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '"' | '`' | '$' | '\\' => {
                quoted.push('\\');
                quoted.push(c);
            }
            '%' => quoted.push_str("%%"),
            _ => quoted.push(c),
        }
    }
    let quoted = quoted.replace('\\', "\\\\");
    format!("[Desktop Entry]\nType=Application\nName=Papier\nExec=\"{quoted}\" {ARGUMENT}\nTerminal=false\nNoDisplay=true\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chemins_proteges() {
        let agent = launch_agent("/Applications/Papier & Co.app/Contents/MacOS/papier");
        assert!(agent.contains("<string>/Applications/Papier &amp; Co.app/Contents/MacOS/papier</string>"));
        assert!(agent.contains("<string>--rappels</string>"));
        let entry = desktop_entry("/home/a b/100%/pa$pier");
        assert!(entry.contains("Exec=\"/home/a b/100%%/pa\\\\$pier\" --rappels\n"), "{entry}");
    }
}
