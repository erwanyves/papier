//! Connexion au NAS sous Linux.
//!
//! Le partage est ouvert par GVfs (`gio mount`), comme le fait le gestionnaire
//! de fichiers du bureau : ni droits d'administrateur, ni modification du
//! système. Le mot de passe est confié au trousseau du bureau (Secret Service :
//! GNOME Keyring, KWallet) et donné à `gio` par son entrée standard, jamais sur
//! la ligne de commande.
use super::{account, link, set_link, share_url, shown, Connection, Failure};
use crate::t;
use anyhow::{bail, Context, Result};
use secret_service::blocking::SecretService;
use secret_service::EncryptionType;
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::mpsc::{channel, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Délai laissé à `gio` pour ouvrir le partage.
const MOUNT_TIMEOUT: Duration = Duration::from_secs(40);
/// Délai laissé au dossier du partage pour apparaître.
const FOLDER_TIMEOUT: Duration = Duration::from_secs(5);
/// Après l'ouverture, Linux garde environ une seconde ce qu'il savait du dossier
/// quand il était fermé : la copie déjà présente sur le NAS semblerait absente.
const CACHE_TIME: Duration = Duration::from_millis(1500);

fn gio() -> Command {
    let mut command = Command::new("gio");
    // Réponses en anglais, pour les reconnaître. Les bibliothèques de l'AppImage
    // ne doivent pas servir à un programme du système.
    command
        .env("LC_ALL", "C.UTF-8")
        .env("LANGUAGE", "C")
        .env_remove("LD_LIBRARY_PATH")
        .env_remove("GIO_MODULE_DIR")
        .env_remove("GIO_EXTRA_MODULES");
    command
}

fn url(connection: &Connection) -> String {
    share_url(&connection.partage, Some(&connection.utilisateur))
}

/// Dossier local du partage ouvert, donné par GVfs.
fn local_folder(connection: &Connection) -> Option<PathBuf> {
    let output = gio().arg("info").arg(url(connection)).stdin(Stdio::null()).output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    let path = text.lines().find_map(|line| line.trim().strip_prefix("local path: "))?;
    Some(PathBuf::from(path)).filter(|path| path.is_dir())
}

fn missing_parts() -> Failure {
    Failure {
        message: t!("Papier opens the NAS with GVfs, which is missing or incomplete on this computer: install the packages gvfs-backends and gvfs-fuse (their names may vary), then try again.").into(),
        unreachable: false,
        lasting: true,
    }
}

pub fn connect(connection: &Connection, password: &str) -> std::result::Result<(), Failure> {
    let mut already = mount(connection, password)?;
    let start = Instant::now();
    loop {
        if let Some(folder) = local_folder(connection) {
            if !already {
                std::thread::sleep(CACHE_TIME);
            }
            return set_link(&connection.partage, &folder).map_err(|error| Failure {
                message: t!("Connection to the NAS failed: {error}", error = format!("{error:#}")),
                unreachable: false,
                lasting: false,
            });
        }
        if start.elapsed() > FOLDER_TIMEOUT {
            if !already {
                return Err(missing_parts());
            }
            // Partage encore ouvert pour GVfs mais mort (NAS redémarré) : on le rouvre.
            let _ = gio().args(["mount", "-u", "-f"]).arg(url(connection)).stdin(Stdio::null()).output();
            already = mount(connection, password)?;
            if already {
                return Err(missing_parts());
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Ouvre le partage. `true` : il l'était déjà.
fn mount(connection: &Connection, password: &str) -> std::result::Result<bool, Failure> {
    let mut child = match gio()
        .arg("mount")
        .arg(url(connection))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(child) => child,
        Err(_) => return Err(missing_parts()),
    };
    let mut input = child.stdin.take();
    let mut errors = child.stderr.take().expect("stderr");
    let mut output = child.stdout.take().expect("stdout");
    let errors = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = errors.read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let (sender, receiver) = channel();
    std::thread::spawn(move || {
        let mut buffer = [0u8; 512];
        while let Ok(read) = output.read(&mut buffer) {
            if read == 0 || sender.send(buffer[..read].to_vec()).is_err() {
                break;
            }
        }
    });

    let start = Instant::now();
    let mut pending = Vec::new();
    let mut answered = false;
    let mut stop = |failure: Failure| {
        let _ = child.kill();
        let _ = child.wait();
        failure
    };
    loop {
        let left = MOUNT_TIMEOUT.saturating_sub(start.elapsed());
        match receiver.recv_timeout(left) {
            Ok(bytes) => pending.extend(bytes),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                return Err(stop(Failure {
                    message: t!("The NAS did not answer in time.").into(),
                    unreachable: true,
                    lasting: false,
                }))
            }
        }
        let answer = match question(&String::from_utf8_lossy(&pending)) {
            None => continue,
            // Une question après le mot de passe : il a été refusé.
            Some(_) if answered => return Err(stop(refused(connection))),
            Some(Question::Password) => {
                answered = true;
                password
            }
            Some(Question::User) => account(&connection.utilisateur).1,
            Some(Question::Domain) => account(&connection.utilisateur).0.unwrap_or(""),
            Some(Question::Other) => return Err(stop(refused(connection))),
        };
        pending.clear();
        if let Some(input) = input.as_mut() {
            let _ = input.write_all(format!("{answer}\n").as_bytes());
            let _ = input.flush();
        }
    }
    drop(input);
    let success = child.wait().map(|status| status.success()).unwrap_or(false);
    let errors = errors.join().unwrap_or_default();
    if success {
        return Ok(false);
    }
    match explain(&errors, connection) {
        None => Ok(true),
        Some(failure) => Err(failure),
    }
}

#[derive(Debug, PartialEq)]
enum Question {
    User,
    Domain,
    Password,
    Other,
}

/// Question posée par `gio mount` à la fin de ce qu'il a écrit.
fn question(text: &str) -> Option<Question> {
    let last = text.rsplit('\n').next().unwrap_or_default().trim_start();
    if !last.ends_with(": ") && !last.ends_with("? ") {
        return None;
    }
    Some(match last {
        _ if last.contains("Password") => Question::Password,
        _ if last.contains("Domain") => Question::Domain,
        _ if last.contains("User") => Question::User,
        _ => Question::Other,
    })
}

fn refused(connection: &Connection) -> Failure {
    Failure {
        message: t!(
            "The NAS refused the user name or the password, or this account is not allowed to open {share}.",
            share = shown(&connection.partage)
        ),
        unreachable: false,
        lasting: true,
    }
}

/// Explique l'échec de `gio`. `None` : le partage était déjà ouvert.
fn explain(errors: &str, connection: &Connection) -> Option<Failure> {
    // Les avertissements de GVfs (« GVFS-WARNING ** ») ne concernent pas le partage.
    let message = errors
        .lines()
        .map(str::trim)
        .rfind(|line| !line.is_empty() && !line.contains("WARNING **"))
        .unwrap_or("gio mount")
        .trim_start_matches("gio: ")
        .to_string();
    let has = |parts: &[&str]| parts.iter().any(|part| message.contains(part));
    let failure = |message: String, unreachable: bool, lasting: bool| Some(Failure { message, unreachable, lasting });
    if has(&["already mounted"]) {
        return None;
    }
    if has(&["No such file or directory"]) {
        return failure(t!("The shared folder {share} does not exist on the NAS.", share = shown(&connection.partage)), false, true);
    }
    if has(&["not supported", "implement mount", "not mountable", "autorun.inf"]) {
        return Some(missing_parts());
    }
    if has(&["Permission denied", "Access denied", "not permitted"]) {
        return Some(refused(connection));
    }
    let unreachable = has(&["timed out", "refused", "unreachable", "No route to host", "Host is down"]);
    failure(t!("Connection to the NAS failed: {error}", error = message), unreachable, false)
}

/// Ferme le partage ouvert par Papier.
pub fn disconnect(connection: &Connection) {
    let _ = gio().args(["mount", "-u"]).arg(url(connection)).stdin(Stdio::null()).output();
    let _ = std::fs::remove_file(link(&connection.partage));
}

/// Le partage est-il toujours ouvert ? Le dossier de GVfs disparaît avec lui.
pub fn alive(connection: &Connection) -> bool {
    link(&connection.partage).is_dir()
}

fn attributes(connection: &Connection) -> HashMap<&'static str, String> {
    HashMap::from([
        ("application", "papier-nas".to_string()),
        ("partage", connection.partage.to_lowercase()),
        ("utilisateur", connection.utilisateur.clone()),
    ])
}

fn borrowed<'a>(attributes: &'a HashMap<&'static str, String>) -> HashMap<&'a str, &'a str> {
    attributes.iter().map(|(name, value)| (*name, value.as_str())).collect()
}

pub fn write_password(connection: &Connection, password: &str) -> Result<()> {
    let store = || -> std::result::Result<(), secret_service::Error> {
        let service = SecretService::connect(EncryptionType::Dh)?;
        let collection = service.get_any_collection()?;
        collection.ensure_unlocked().or_else(|_| collection.unlock())?;
        let label = format!("Papier NAS {}", shown(&connection.partage));
        collection.create_item(&label, borrowed(&attributes(connection)), password.as_bytes(), true, "text/plain")?;
        Ok(())
    };
    store().context(t!("Could not store the password of the NAS: this desktop needs a keyring (GNOME Keyring or KWallet)"))?;
    if read_password(connection).as_deref() != Some(password) {
        bail!(t!("Could not store the password of the NAS: this desktop needs a keyring (GNOME Keyring or KWallet)"));
    }
    Ok(())
}

/// Mot de passe mémorisé pour ce partage et cet identifiant.
pub fn read_password(connection: &Connection) -> Option<String> {
    let service = SecretService::connect(EncryptionType::Dh).ok()?;
    let found = service.search_items(borrowed(&attributes(connection))).ok()?;
    let item = match found.unlocked.first() {
        Some(item) => item,
        None => {
            // Trousseau fermé : le bureau demande à l'utilisateur de l'ouvrir.
            let item = found.locked.first()?;
            item.unlock().ok()?;
            item
        }
    };
    String::from_utf8(item.get_secret().ok()?).ok()
}

pub fn delete_password(connection: &Connection) {
    let Ok(service) = SecretService::connect(EncryptionType::Dh) else { return };
    let Ok(found) = service.search_items(borrowed(&attributes(connection))) else { return };
    for item in found.unlocked.iter().chain(&found.locked) {
        let _ = item.delete();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn connection() -> Connection {
        Connection { partage: "\\\\nas\\docs".into(), utilisateur: "yves".into() }
    }

    #[test]
    fn questions_of_gio() {
        let start = "Authentication Required\nEnter password for share “docs” on “nas”:\n";
        assert_eq!(question(start), None);
        assert_eq!(question(&format!("{start}User [root]: ")), Some(Question::User));
        assert_eq!(question(&format!("{start}Domain [WORKGROUP]: ")), Some(Question::Domain));
        assert_eq!(question("Password: "), Some(Question::Password));
        assert_eq!(question("Choice: "), Some(Question::Other));
    }

    #[test]
    fn failures_of_gio() {
        let noise = "\n(gio mount:1): GVFS-RemoteVolumeMonitor-WARNING **: 22:06: monitor org.gtk is not supported\n";
        let explained = |line: &str| explain(&format!("{noise}{line}\n"), &connection());
        assert!(explained("gio: smb://nas/docs/: Location is already mounted").is_none());
        let absent = explained("gio: smb://nas/docs/: Failed to mount Windows share: No such file or directory").unwrap();
        assert!(absent.lasting && absent.message.contains("smb://nas/docs"));
        assert!(explained("gio: smb://nas/docs/: Failed to mount Windows share: Connection timed out").unwrap().unreachable);
        assert!(explained("gio: smb://nas/docs/: Operation not supported").unwrap().message.contains("gvfs-fuse"));
        assert!(!explained("gio: smb://nas/docs/: autre").unwrap().lasting);
    }

    /// Parcours complet sur un vrai partage. À lancer dans une session D-Bus avec
    /// GVfs et un trousseau ouvert :
    /// `PAPIER_NAS_ESSAI="nas/partage|compte|mot de passe" cargo test real_share -- --ignored`
    #[test]
    #[ignore = "demande un partage SMB"]
    fn real_share() {
        use crate::{nas, reference};
        let setup = std::env::var("PAPIER_NAS_ESSAI").expect("PAPIER_NAS_ESSAI");
        let [place, user, password] = setup.split('|').collect::<Vec<_>>()[..] else { panic!("nas/partage|compte|mot de passe") };
        let local = tempfile::tempdir().unwrap();
        let root = local.path().join("base");
        let store = crate::store::Store::open(root.clone()).unwrap();
        let document = store.new_document("Facture").unwrap();
        store.save_page_image(&document, "essai.png", b"image").unwrap();
        let folder = format!("essai {}", uuid::Uuid::new_v4());
        let attempt = |place: &str, password: &str| reference::connect_nas(&root, place, &folder, user, password);

        // Refus et partage absent, expliqués.
        assert!(format!("{:#}", attempt(place, "mauvais").unwrap_err()).contains("refusé"));
        assert!(format!("{:#}", attempt(&format!("{place}-absent"), password).unwrap_err()).contains("n'existe pas"));

        let (target, connection) = attempt(place, password).unwrap();
        assert_eq!(nas::display(&target), format!("smb://{place}/{folder}"));
        let settings = reference::nas_settings_file();
        let push = || reference::push(&root, &target, &settings, false, &mut |_| {}).map(|report| report.pages.copied);
        assert_eq!(push().unwrap(), 1);
        // Dates gardées sur le NAS : rien à renvoyer.
        assert_eq!(push().unwrap(), 0);
        assert!(target.join("papier.sqlite3").is_file());
        assert!(!std::fs::read_to_string(&settings).unwrap().contains(password));
        let report = reference::backup(&target, 10);
        assert_eq!(report.erreur, None);

        // Partage fermé par ailleurs : rien ne s'écrit à côté, puis il est rouvert
        // avec le mot de passe du trousseau.
        let _ = gio().args(["mount", "-u"]).arg(url(&connection)).output();
        assert!(!target.is_dir() && std::fs::create_dir_all(&target).is_err());
        assert_eq!(nas::open(&connection, &target), nas::Access::Ready);
        assert!(target.is_dir());
        // Mot de passe vide : celui du trousseau.
        assert_eq!(attempt(place, "").unwrap().0, target);

        store.new_document("Contrat").unwrap();
        push().unwrap();
        let copy = local.path().join("copie");
        std::fs::create_dir_all(&copy).unwrap();
        crate::store::Store::open(copy.clone()).unwrap();
        reference::pull(&copy, &target, &local.path().join("autre.json"), true, &mut |_| {}).unwrap();
        assert_eq!(crate::store::Store::open(copy).unwrap().documents().unwrap().len(), 2);

        std::fs::remove_dir_all(&target).unwrap();
        reference::configure(&settings, None).unwrap();
        assert_eq!(read_password(&connection), None);
        assert!(!link(&connection.partage).exists());
    }
}
