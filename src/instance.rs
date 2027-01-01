//! Une seule fenêtre de Papier par session : un second lancement ramène au
//! premier plan celle qui est déjà ouverte.
//!
//! Papier ouvert garde un verrou, libéré par le système à la fin du programme,
//! même après un plantage. Sous Windows il note aussi sa fenêtre, que le second
//! lancement ramène directement : une fenêtre réduite n'est plus dessinée et ne
//! lirait pas une demande. Ailleurs, et pendant l'ouverture, la demande passe
//! par un fichier (`reminders::Request::Show`).
use crate::reminders::{self, Request};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Argument d'un Papier relancé par lui-même : l'ancien finit de se fermer.
pub const RELAUNCHED: &str = "--relance";
/// Sans réponse du Papier déjà ouvert, on demande à l'utilisateur.
const PATIENCE: Duration = Duration::from_secs(20);

static RUNNING: OnceLock<std::fs::File> = OnceLock::new();

fn lock_file() -> PathBuf {
    reminders::file("papier-ouvert.lock")
}

fn window_file() -> PathBuf {
    reminders::file("papier-fenetre.txt")
}

/// Signale que Papier est ouvert. Vrai si c'est bien ce programme qui tient le
/// verrou. À rappeler : la fenêtre précédente peut finir de se fermer.
pub fn mark_running() -> bool {
    if RUNNING.get().is_some() {
        return true;
    }
    let Some(lock) = try_lock(&lock_file()) else { return false };
    // Fenêtre d'une session précédente.
    let _ = std::fs::remove_file(window_file());
    RUNNING.set(lock).is_ok()
}

/// Papier est ouvert sur ce PC.
pub fn papier_running() -> bool {
    let path = lock_file();
    path.exists() && try_lock(&path).is_none()
}

fn try_lock(path: &Path) -> Option<std::fs::File> {
    std::fs::create_dir_all(path.parent()?).ok()?;
    let lock = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(path).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

/// Note la fenêtre de ce Papier (Windows), s'il tient le verrou.
pub fn remember_window(window: isize) {
    if RUNNING.get().is_some() {
        let _ = std::fs::write(window_file(), window.to_string());
    }
}

/// Ramène directement la fenêtre notée. Faux : aucune (Papier s'ouvre encore).
pub fn bring_forward() -> bool {
    std::fs::read_to_string(window_file())
        .ok()
        .and_then(|text| text.trim().parse().ok())
        .is_some_and(crate::platform::bring_window_forward)
}

#[derive(Debug, PartialEq)]
pub enum Launch {
    /// Aucun autre Papier : on ouvre.
    First,
    /// L'autre a été ramené au premier plan : ce lancement s'arrête.
    Shown,
    /// Un autre est ouvert mais ne répond pas.
    NoAnswer,
}

/// À appeler au lancement, avant toute autre chose.
pub fn launch() -> Launch {
    if mark_running() {
        return Launch::First;
    }
    // L'utilisateur vient de cliquer sur ce lancement-ci : Windows lui permet de
    // céder le premier plan.
    crate::platform::let_others_come_forward();
    if bring_forward() {
        return Launch::Shown;
    }
    reminders::ask_to_show();
    let start = Instant::now();
    while start.elapsed() < PATIENCE {
        std::thread::sleep(Duration::from_millis(100));
        if mark_running() {
            // L'autre s'est fermé entre-temps.
            reminders::forget_show();
            return Launch::First;
        }
        if bring_forward() {
            reminders::forget_show();
            return Launch::Shown;
        }
        if !reminders::request_pending() {
            return Launch::Shown;
        }
    }
    reminders::forget_show();
    Launch::NoAnswer
}

/// Une petite fenêtre du lancement (vérification, récupération) répond-elle à
/// un second lancement ? Les autres demandes attendent la fenêtre principale.
pub fn asked_to_show() -> bool {
    reminders::peek_request() == Some(Request::Show) && {
        reminders::forget_show();
        true
    }
}

// --- Durée du lancement ----------------------------------------------------

static STEPS: Mutex<Vec<(&str, Duration)>> = Mutex::new(Vec::new());

/// Note la durée d'une étape du lancement.
pub fn step(name: &'static str, duration: Duration) {
    if let Ok(mut steps) = STEPS.lock() {
        steps.push((name, duration));
    }
}

/// La fenêtre est affichée : une ligne dans `lancement.log` (les 30 derniers
/// lancements), sans aucune donnée de l'utilisateur.
pub fn opened() {
    let Ok(mut steps) = STEPS.lock() else { return };
    if steps.is_empty() {
        return;
    }
    let text: Vec<String> = steps.drain(..).map(|(name, d)| format!("{name} {:.1}s", d.as_secs_f32())).collect();
    let line = format!("{}  {}  {}", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), env!("CARGO_PKG_VERSION"), text.join("  "));
    let path = reminders::file("lancement.log");
    let old = std::fs::read_to_string(&path).unwrap_or_default();
    let mut lines: Vec<&str> = old.lines().collect();
    lines.push(&line);
    let start = lines.len().saturating_sub(30);
    let _ = std::fs::write(path, lines[start..].join("\n") + "\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verrou_libere_a_la_fermeture() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("ouvert.lock");
        let held = try_lock(&path).unwrap();
        assert!(try_lock(&path).is_none());
        drop(held);
        assert!(try_lock(&path).is_some());
    }
}
