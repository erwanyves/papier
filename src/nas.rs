//! Connexion à un NAS (partage SMB de Windows) avec identifiant et mot de
//! passe mémorisés.
//!
//! Papier ouvre lui-même la connexion au partage : inutile d'ouvrir le NAS dans
//! l'Explorateur avant. Le mot de passe est confié au Gestionnaire
//! d'identification de Windows ; il n'est jamais écrit dans les réglages de
//! Papier, ni dans la base, ni sur le NAS.
//!
//! Une connexion refusée (mot de passe changé, compte bloqué) n'est pas
//! retentée toute seule : beaucoup de NAS bloquent l'adresse d'un PC après
//! quelques essais ratés.
use crate::t;
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

/// Port du partage de fichiers (SMB).
const PORT: u16 = 445;
/// Délai au bout duquel le NAS est considéré comme absent.
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);

/// Ce que Papier retient d'une connexion (sans le mot de passe).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Connection {
    /// `\\nas\partage`.
    pub partage: String,
    pub utilisateur: String,
}

/// Résultat d'une tentative de connexion.
#[derive(Clone, Debug, PartialEq)]
pub enum Access {
    Ready,
    /// NAS éteint ou hors réseau : on réessaiera.
    Unreachable,
    /// Le NAS répond mais refuse : l'utilisateur doit intervenir.
    Refused(String),
}

/// La connexion mémorisée existe seulement sous Windows.
pub fn supported() -> bool {
    cfg!(windows)
}

/// Sépare ce que l'utilisateur a saisi : partage `\\nas\partage` et dossier
/// complet. L'adresse peut contenir tout le chemin (`\\nas\partage\dossier`,
/// `smb://nas/partage`), `folder` complète alors le chemin.
pub fn parse_location(address: &str, folder: &str) -> Result<(String, PathBuf)> {
    let address = address.trim().replace('/', "\\");
    let address = match address.get(..4) {
        Some(prefix) if prefix.eq_ignore_ascii_case("smb:") => &address[4..],
        _ => address.as_str(),
    };
    let folder = folder.trim().replace('/', "\\");
    let mut parts: Vec<String> = address
        .split('\\')
        .chain(folder.split('\\'))
        .map(|part| part.trim().to_string())
        .filter(|part| !part.is_empty())
        .collect();
    let forbidden = |part: &String| part == "." || part == ".." || part.contains(['<', '>', ':', '"', '|', '?', '*']);
    if parts.is_empty() {
        bail!(t!("Enter the address of the NAS (its name or IP address)."));
    }
    // « utilisateur@nas » : l'identifiant a son propre champ.
    if let Some((_, host)) = parts[0].rsplit_once('@') {
        parts[0] = host.to_string();
    }
    if parts[0].is_empty() || parts[0].contains(' ') || forbidden(&parts[0]) {
        bail!(t!("The address of the NAS is not valid (examples: NAS or 192.168.1.20)."));
    }
    if parts.len() < 2 {
        bail!(t!("Enter the shared folder of the NAS (example: documents/Papier)."));
    }
    if parts[1..].iter().any(forbidden) {
        bail!(t!("The name of the shared folder is not valid."));
    }
    let share = format!("\\\\{}\\{}", parts[0], parts[1]);
    Ok((share, PathBuf::from(format!("\\\\{}", parts.join("\\")))))
}

/// Adresse et dossier affichés dans le formulaire pour un dossier déjà choisi.
pub fn split_location(folder: &Path) -> (String, String) {
    let text = folder.to_string_lossy();
    let mut parts = text.trim_start_matches('\\').splitn(2, '\\');
    let host = parts.next().unwrap_or_default().to_string();
    (host, parts.next().unwrap_or_default().to_string())
}

fn host(share: &str) -> &str {
    share.trim_start_matches('\\').split('\\').next().unwrap_or_default()
}

/// Le NAS répond-il ? Évite d'attendre longtemps Windows quand il est éteint.
fn answers(host: &str) -> bool {
    let Ok(addresses) = (host, PORT).to_socket_addrs() else { return false };
    addresses.take(4).any(|address| TcpStream::connect_timeout(&address, PROBE_TIMEOUT).is_ok())
}

/// Dernier refus : pas de nouvel essai avant une demande de l'utilisateur.
static REFUSED: Mutex<Option<(Connection, String)>> = Mutex::new(None);

fn refusal(connection: &Connection) -> Option<String> {
    let refused = REFUSED.lock().ok()?;
    refused.as_ref().filter(|(known, _)| known == connection).map(|(_, message)| message.clone())
}

fn remember_refusal(value: Option<(Connection, String)>) {
    if let Ok(mut refused) = REFUSED.lock() {
        *refused = value;
    }
}

/// L'utilisateur demande un nouvel essai.
pub fn retry() {
    remember_refusal(None);
}

/// Connexion déjà ouverte par Papier depuis son lancement.
static OPENED: Mutex<Option<Connection>> = Mutex::new(None);

fn opened(connection: &Connection) -> bool {
    OPENED.lock().map(|known| known.as_ref() == Some(connection)).unwrap_or(false)
}

fn remember_opened(value: Option<Connection>) {
    if let Ok(mut opened) = OPENED.lock() {
        *opened = value;
    }
}

/// Ouvre la connexion mémorisée si `folder` n'est pas déjà accessible par elle.
/// À appeler hors du fil de l'interface.
pub fn open(connection: &Connection, folder: &Path) -> Access {
    if let Some(message) = refusal(connection) {
        return Access::Refused(message);
    }
    if !answers(host(&connection.partage)) {
        return Access::Unreachable;
    }
    if opened(connection) && folder.is_dir() {
        return Access::Ready;
    }
    let Some(password) = system::read_password(connection) else {
        let message = t!("The password of the NAS is no longer stored in Windows: enter it again.").to_string();
        remember_refusal(Some((connection.clone(), message.clone())));
        return Access::Refused(message);
    };
    match system::connect(connection, &password) {
        Ok(()) => {
            remember_opened(Some(connection.clone()));
            Access::Ready
        }
        Err(failure) => {
            if failure.lasting {
                remember_refusal(Some((connection.clone(), failure.message.clone())));
            }
            match failure.unreachable {
                true => Access::Unreachable,
                false => Access::Refused(failure.message),
            }
        }
    }
}

/// Essaie une connexion saisie par l'utilisateur. Mot de passe vide : celui
/// déjà mémorisé. Rien n'est mémorisé ici : voir [`remember`].
pub fn try_connection(connection: &Connection, password: &str) -> Result<String> {
    if connection.utilisateur.is_empty() {
        bail!(t!("Enter the user name of the NAS account."));
    }
    let password = if password.is_empty() {
        match system::read_password(connection) {
            Some(password) => password,
            None => bail!(t!("Enter the password of the NAS account.")),
        }
    } else {
        password.to_string()
    };
    let host = host(&connection.partage);
    if !answers(host) {
        bail!(t!(
            "{host} does not answer. Check that the NAS is on, that this PC is on the same network and that file sharing (SMB) is enabled on the NAS.",
            host = host
        ));
    }
    retry();
    remember_opened(None);
    // Une connexion déjà ouverte par Papier masquerait un mauvais mot de passe.
    system::disconnect(&connection.partage);
    match system::connect(connection, &password) {
        Ok(()) => {
            remember_opened(Some(connection.clone()));
            Ok(password)
        }
        Err(failure) => bail!(failure.message),
    }
}

/// Confie le mot de passe à Windows.
pub fn remember(connection: &Connection, password: &str) -> Result<()> {
    system::write_password(connection, password)
}

/// Efface le mot de passe mémorisé et ferme la connexion.
pub fn forget(connection: &Connection) {
    system::delete_password(connection);
    system::disconnect(&connection.partage);
    remember_opened(None);
    retry();
}

/// Échec de connexion, expliqué.
struct Failure {
    message: String,
    /// NAS absent : simple état « hors connexion ».
    unreachable: bool,
    /// Ne pas réessayer tout seul.
    lasting: bool,
}

/// Explique un code d'erreur de Windows.
#[cfg_attr(not(windows), allow(dead_code))]
fn failure(code: u32, share: &str) -> Failure {
    let refused = |message: String| Failure { message, unreachable: false, lasting: true };
    match code {
        // Identifiant ou mot de passe.
        86 | 1326 | 2202 | 1244 => refused(t!("The NAS refused the user name or the password.").into()),
        5 | 65 | 1327 | 1385 => refused(t!("This account is not allowed to open {share} on the NAS.", share = share)),
        1330 | 1907 => refused(t!("The password of this NAS account has expired.").into()),
        1331 | 1909 => refused(t!("This NAS account is disabled or locked. Check it on the NAS, then try again.").into()),
        // Une seule identité par NAS et par session Windows.
        1219 => refused(t!(
            "Windows is already connected to this NAS with another account. Disconnect it in the Explorer, or enter the IP address of the NAS instead of its name."
        ).into()),
        // Partage inexistant.
        67 | 1200 => refused(t!("The shared folder {share} does not exist on the NAS.", share = share)),
        // Réseau.
        51 | 53 | 54 | 59 | 64 | 121 | 1203 | 1222 | 1231 | 1232 | 1236 => Failure {
            message: t!("The NAS cannot be reached (Windows error {code}).", code = code),
            unreachable: true,
            lasting: false,
        },
        _ => Failure {
            message: t!(
                "Connection to the NAS failed: {error}",
                error = std::io::Error::from_raw_os_error(code as i32)
            ),
            unreachable: false,
            lasting: false,
        },
    }
}

#[cfg(windows)]
mod system {
    use super::{failure, Connection, Failure};
    use crate::t;
    use anyhow::{Context, Result};
    use windows::core::{PCWSTR, PWSTR};
    use windows::Win32::NetworkManagement::WNet::{
        WNetAddConnection2W, WNetCancelConnection2W, CONNECT_TEMPORARY, NETRESOURCEW, NET_CONNECT_FLAGS,
        RESOURCETYPE_DISK,
    };
    use windows::Win32::Security::Credentials::{
        CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC,
    };

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(Some(0)).collect()
    }

    /// Nom de l'entrée dans le Gestionnaire d'identification.
    fn entry(connection: &Connection) -> Vec<u16> {
        wide(&format!("Papier NAS {}", connection.partage.to_lowercase()))
    }

    pub fn connect(connection: &Connection, password: &str) -> std::result::Result<(), Failure> {
        let mut share = wide(&connection.partage);
        let user = wide(&connection.utilisateur);
        let password = wide(password);
        let resource = NETRESOURCEW {
            dwType: RESOURCETYPE_DISK,
            lpRemoteName: PWSTR(share.as_mut_ptr()),
            ..Default::default()
        };
        // Sans lettre de lecteur, et sans que Windows la rétablisse à l'ouverture de session.
        let code = unsafe {
            WNetAddConnection2W(&resource, PCWSTR(password.as_ptr()), PCWSTR(user.as_ptr()), CONNECT_TEMPORARY)
        };
        match code.0 {
            0 => Ok(()),
            code => Err(failure(code, &connection.partage)),
        }
    }

    /// Ferme la connexion si aucun fichier n'y est ouvert.
    pub fn disconnect(share: &str) {
        let share = wide(share);
        let _ = unsafe { WNetCancelConnection2W(PCWSTR(share.as_ptr()), NET_CONNECT_FLAGS(0), false) };
    }

    pub fn write_password(connection: &Connection, password: &str) -> Result<()> {
        let mut target = entry(connection);
        let mut user = wide(&connection.utilisateur);
        let mut blob: Vec<u8> = password.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(target.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            // Ce PC seulement, pour ce compte Windows.
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            UserName: PWSTR(user.as_mut_ptr()),
            ..Default::default()
        };
        unsafe { CredWriteW(&credential, 0) }.context(t!("Windows could not store the password of the NAS"))
    }

    /// Mot de passe mémorisé pour ce partage et cet identifiant.
    pub fn read_password(connection: &Connection) -> Option<String> {
        let target = entry(connection);
        let mut found: *mut CREDENTIALW = std::ptr::null_mut();
        unsafe {
            CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &mut found).ok()?;
            let credential = &*found;
            let user = credential.UserName.to_string().unwrap_or_default();
            let password = if credential.CredentialBlob.is_null() {
                None
            } else {
                let bytes = std::slice::from_raw_parts(credential.CredentialBlob, credential.CredentialBlobSize as usize);
                let units: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
                String::from_utf16(&units).ok()
            };
            CredFree(found as *const core::ffi::c_void);
            password.filter(|_| user == connection.utilisateur)
        }
    }

    pub fn delete_password(connection: &Connection) {
        let target = entry(connection);
        let _ = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
    }
}

/// Hors de Windows : pas de connexion mémorisée (le formulaire n'est pas proposé).
#[cfg(not(windows))]
mod system {
    use super::{Connection, Failure};
    use anyhow::{bail, Result};

    pub fn connect(_: &Connection, _: &str) -> std::result::Result<(), Failure> {
        Err(Failure { message: "Windows only".into(), unreachable: false, lasting: true })
    }
    pub fn disconnect(_: &str) {}
    pub fn write_password(_: &Connection, _: &str) -> Result<()> {
        bail!("Windows only")
    }
    pub fn read_password(_: &Connection) -> Option<String> {
        None
    }
    pub fn delete_password(_: &Connection) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn location_forms() {
        let expected = ("\\\\NAS\\documents".to_string(), PathBuf::from("\\\\NAS\\documents\\Papier"));
        for (address, folder) in [
            ("NAS", "documents\\Papier"),
            (" \\\\NAS\\ ", "/documents/Papier/"),
            ("\\\\NAS\\documents\\Papier", ""),
            ("\\\\NAS\\documents", "Papier"),
            ("smb://NAS/documents/Papier", ""),
            ("SMB://yves@NAS/documents", "Papier"),
        ] {
            assert_eq!(parse_location(address, folder).unwrap(), expected, "{address} + {folder}");
        }
        assert_eq!(parse_location("192.168.1.20", "docs").unwrap().1, PathBuf::from("\\\\192.168.1.20\\docs"));
        for (address, folder) in [("", ""), ("", "docs"), ("NAS", ""), ("NAS", "docs\\..\\x"), ("C:\\docs", "x"), ("mon nas", "x"), ("NAS", "a*b")] {
            // « docs » seul est pris pour l'adresse : il manque alors le partage.
            assert!(parse_location(address, folder).is_err(), "{address} + {folder}");
        }
        assert_eq!(split_location(&expected.1), ("NAS".into(), "documents\\Papier".into()));
    }

    #[test]
    fn refusal_is_not_retried_alone() {
        let connection = Connection { partage: "\\\\127.0.0.1\\essai".into(), utilisateur: "yves".into() };
        remember_refusal(Some((connection.clone(), "refus".into())));
        assert_eq!(open(&connection, Path::new("")), Access::Refused("refus".into()));
        // Un autre identifiant n'est pas concerné.
        assert_eq!(refusal(&Connection { utilisateur: "autre".into(), ..connection.clone() }), None);
        retry();
        assert_eq!(refusal(&connection), None);
        assert!(failure(1326, "x").lasting && failure(1219, "x").lasting);
        assert!(failure(53, "x").unreachable && !failure(53, "x").lasting);
    }

    /// Écrit puis efface une entrée d'essai dans le Gestionnaire d'identification.
    #[cfg(windows)]
    #[test]
    fn password_is_kept_by_windows() {
        let connection = Connection { partage: "\\\\papier-essai\\test".into(), utilisateur: "yves".into() };
        remember(&connection, "mot de passe é€ 1").unwrap();
        assert_eq!(system::read_password(&connection).as_deref(), Some("mot de passe é€ 1"));
        let other = Connection { utilisateur: "autre".into(), ..connection.clone() };
        assert_eq!(system::read_password(&other), None);
        system::delete_password(&connection);
        assert_eq!(system::read_password(&connection), None);
    }
}
