//! Connexion au NAS sous macOS.
//!
//! Le partage est ouvert par NetFS, comme « Se connecter au serveur » du Finder,
//! mais sans fenêtre. Le mot de passe est confié au trousseau d'accès.
use super::{link, set_link, share_name, share_url, shown, Connection, Failure};
use crate::t;
use anyhow::{Context, Result};
use core_foundation::array::{CFArray, CFArrayRef};
use core_foundation::base::{kCFAllocatorDefault, CFRelease, TCFType};
use core_foundation::dictionary::{CFMutableDictionary, CFMutableDictionaryRef};
use core_foundation::string::{CFString, CFStringRef};
use core_foundation::url::{CFURLCreateWithString, CFURLRef};
use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

#[link(name = "NetFS", kind = "framework")]
extern "C" {
    fn NetFSMountURLSync(
        url: CFURLRef,
        mountpath: CFURLRef,
        user: CFStringRef,
        passwd: CFStringRef,
        open_options: CFMutableDictionaryRef,
        mount_options: CFMutableDictionaryRef,
        mountpoints: *mut CFArrayRef,
    ) -> i32;
}

/// Partages déjà ouverts sur ce Mac.
fn mounts() -> String {
    Command::new("/sbin/mount")
        .stdin(Stdio::null())
        .output()
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
        .unwrap_or_default()
}

fn failed(error: impl std::fmt::Display) -> Failure {
    Failure { message: t!("Connection to the NAS failed: {error}", error = error), unreachable: false, lasting: false }
}

fn use_folder(connection: &Connection, folder: &Path) -> std::result::Result<(), Failure> {
    set_link(&connection.partage, folder).map_err(|error| failed(format!("{error:#}")))
}

pub fn connect(connection: &Connection, password: &str) -> std::result::Result<(), Failure> {
    // Déjà ouvert, par Papier ou par le Finder.
    if let Some((folder, true)) = super::find_mount(&mounts(), connection) {
        return use_folder(connection, &folder);
    }
    let (code, folder) = mount(connection, password);
    match (code, folder) {
        (0, Some(folder)) => use_folder(connection, &folder),
        (code, _) => match super::find_mount(&mounts(), connection) {
            Some((folder, true)) => use_folder(connection, &folder),
            Some((_, false)) => Err(Failure {
                message: t!("This Mac is already connected to this shared folder with another account. Eject it in the Finder, then try again.").into(),
                unreachable: false,
                lasting: true,
            }),
            None => Err(super::macos_failure(code, &connection.partage)),
        },
    }
}

fn mount(connection: &Connection, password: &str) -> (i32, Option<PathBuf>) {
    let text = CFString::new(&share_url(&connection.partage, None));
    let user = CFString::new(&connection.utilisateur);
    let password = CFString::new(password);
    // Jamais de fenêtre de macOS : Papier explique lui-même un refus.
    let mut options: CFMutableDictionary<CFString, CFString> = CFMutableDictionary::new();
    options.set(CFString::new("UIOption"), CFString::new("NoUI"));
    let mut points: CFArrayRef = std::ptr::null();
    unsafe {
        let url = CFURLCreateWithString(kCFAllocatorDefault, text.as_concrete_TypeRef(), std::ptr::null());
        if url.is_null() {
            return (libc_einval(), None);
        }
        let code = NetFSMountURLSync(
            url,
            std::ptr::null(),
            user.as_concrete_TypeRef(),
            password.as_concrete_TypeRef(),
            options.as_concrete_TypeRef(),
            std::ptr::null_mut(),
            &mut points,
        );
        CFRelease(url.cast());
        if points.is_null() {
            return (code, None);
        }
        let points: CFArray<CFString> = CFArray::wrap_under_create_rule(points);
        let folder = points.get(0).map(|path| PathBuf::from(path.to_string()));
        (code, folder)
    }
}

/// EINVAL.
fn libc_einval() -> i32 {
    22
}

/// Éjecte le partage ouvert par Papier, si aucun fichier n'y est ouvert.
pub fn disconnect(connection: &Connection) {
    let path = link(&connection.partage);
    if let Some((folder, true)) = super::find_mount(&mounts(), connection) {
        let _ = Command::new("/sbin/umount").arg(folder).stdin(Stdio::null()).output();
    }
    let _ = std::fs::remove_file(path);
}

/// Le partage est-il toujours ouvert ? Sans lui, son dossier pourrait n'être
/// qu'un dossier vide du Mac.
pub fn alive(connection: &Connection) -> bool {
    let target = std::fs::read_link(link(&connection.partage)).ok();
    match (super::find_mount(&mounts(), connection), target) {
        (Some((folder, true)), Some(target)) => folder == target,
        _ => false,
    }
}

/// Nom de l'entrée dans le trousseau.
fn service(connection: &Connection) -> String {
    format!("Papier NAS {}", share_name(&connection.partage).to_lowercase())
}

pub fn write_password(connection: &Connection, password: &str) -> Result<()> {
    set_generic_password(&service(connection), &connection.utilisateur, password.as_bytes())
        .with_context(|| t!("The keychain of macOS could not store the password of {share}", share = shown(&connection.partage)))
}

/// Mot de passe mémorisé pour ce partage et cet identifiant.
pub fn read_password(connection: &Connection) -> Option<String> {
    let bytes = get_generic_password(&service(connection), &connection.utilisateur).ok()?;
    String::from_utf8(bytes).ok()
}

pub fn delete_password(connection: &Connection) {
    let _ = delete_generic_password(&service(connection), &connection.utilisateur);
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Aucun NAS à cette adresse : NetFS répond par une erreur, sans fenêtre.
    #[test]
    #[ignore = "réseau et trousseau du Mac"]
    fn mount_and_keychain() {
        let connection = Connection { partage: "\\\\127.0.0.1\\papier-essai".into(), utilisateur: "yves".into() };
        assert!(connect(&connection, "x").is_err());
        write_password(&connection, "é€ 1").unwrap();
        assert_eq!(read_password(&connection).as_deref(), Some("é€ 1"));
        delete_password(&connection);
        assert_eq!(read_password(&connection), None);
    }
}
