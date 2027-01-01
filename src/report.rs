//! « Signaler un problème » : journal local des erreurs et rapport que
//! l'utilisateur relit avant de l'envoyer lui-même (issue GitHub préremplie ou
//! fichier). Papier n'envoie rien tout seul.
//!
//! Une issue GitHub est publique : rien de ce qui vient des documents n'entre
//! dans le journal. Un message affiché est retrouvé dans le catalogue des
//! traductions ; seuls son texte anglais, ses nombres et la cause technique
//! sont gardés. Les noms (titre, fichier, étiquette…) deviennent « […] ».
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Page des problèmes déjà signalés.
pub const ISSUES_PAGE: &str = "https://github.com/erwanyves/papier/issues";
const NEW_ISSUE: &str = "https://github.com/erwanyves/papier/issues/new";
/// Windows refuse d'ouvrir une adresse de plus de 2 081 caractères ; ailleurs,
/// la limite est celle de GitHub (environ 8 000).
const MAX_URL: usize = if cfg!(windows) { 2000 } else { 7000 };
/// Ce qui remplace un nom, un chemin ou un texte venant de l'utilisateur.
pub const HIDDEN: &str = "[…]";
const KEPT_ENTRIES: usize = 200;
const SHOWN_ENTRIES: usize = 15;
const MAX_STEPS: usize = 40;

/// Une erreur du journal, déjà débarrassée des données de l'utilisateur.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub at: String,
    pub version: String,
    /// « error », « scan », « background » ou « crash ».
    pub kind: String,
    pub message: String,
    #[serde(default)]
    pub steps: Vec<String>,
}

impl Entry {
    fn new(kind: &str, message: String, steps: Vec<String>) -> Self {
        Self {
            at: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            version: env!("CARGO_PKG_VERSION").into(),
            kind: kind.into(),
            message,
            steps,
        }
    }
}

// --- Journal -------------------------------------------------------------

fn folder() -> PathBuf {
    std::env::var_os("PAPIER_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| {
        dirs::data_local_dir().unwrap_or_else(|| PathBuf::from(".")).join("Papier")
    })
}

/// Journal des erreurs : une ligne JSON par erreur.
pub fn log_path() -> PathBuf {
    folder().join("errors.log")
}

fn crash_marker() -> PathBuf {
    folder().join("crash.pending")
}

fn read(path: &Path) -> Vec<Entry> {
    let bytes = std::fs::read(path).unwrap_or_default();
    String::from_utf8_lossy(&bytes).lines().filter_map(|line| serde_json::from_str(line).ok()).collect()
}

fn append(path: &Path, entry: &Entry) {
    let Ok(mut line) = serde_json::to_string(entry) else { return };
    line.push('\n');
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = file.write_all(line.as_bytes());
    }
}

/// Ne garde que les dernières erreurs.
fn trim(path: &Path) {
    let entries = read(path);
    if entries.len() <= KEPT_ENTRIES {
        return;
    }
    let text: String = entries[entries.len() - KEPT_ENTRIES..]
        .iter()
        .filter_map(|entry| serde_json::to_string(entry).ok())
        .map(|line| line + "\n")
        .collect();
    let _ = std::fs::write(path, text);
}

/// Note une erreur, sauf si c'est la même qu'il y a moins d'une minute.
fn add(entry: Entry) {
    static LAST: Mutex<Option<(String, Instant)>> = Mutex::new(None);
    if let Ok(mut last) = LAST.lock() {
        let key = format!("{} {}", entry.kind, entry.message);
        if last.as_ref().is_some_and(|(k, at)| *k == key && at.elapsed() < Duration::from_secs(60)) {
            return;
        }
        *last = Some((key, Instant::now()));
    }
    append(&log_path(), &entry);
}

/// Erreur affichée à l'utilisateur. `private` : titres, étiquettes, collections…
/// à masquer s'ils apparaissent. Renvoie faux pour un simple refus (« une tâche
/// est en cours »), qui n'a pas à être signalé.
pub fn displayed<'a>(text: &str, private: impl Iterator<Item = &'a str>) -> bool {
    add(Entry::new("error", hide_names(&describe(text), private), Vec::new()));
    is_failure(text)
}

/// Erreur d'une tâche d'arrière-plan, que l'utilisateur ne voit pas.
pub fn background(what: &str, error: impl std::fmt::Display) {
    let error = format!("{error:#}");
    eprintln!("{what} : {error}");
    add(Entry::new("background", format!("{what}: {}", describe(&error)), Vec::new()));
}

/// Échec du scanner, avec les étapes qui l'ont précédé.
pub fn scan_failed(text: &str) {
    let steps = TRACE.lock().map(|trace| trace.all()).unwrap_or_default();
    // Toujours noté : deux essais de suite peuvent échouer à des étapes différentes.
    append(&log_path(), &Entry::new("scan", describe(text), steps));
}

/// Plantage (appelé par le crochet de panique).
pub fn crashed(message: &str, place: &str) {
    append(&log_path(), &Entry::new("crash", format!("{} ({place})", sanitize(message)), Vec::new()));
    // Un plantage rattrapé (lecture d'un PDF…) n'arrête pas Papier : `closed`
    // retire alors la marque.
    if RUNNING.load(Ordering::Relaxed) && std::thread::current().name() == Some("main") {
        let _ = std::fs::write(crash_marker(), "");
    }
}

static RUNNING: AtomicBool = AtomicBool::new(false);

/// La fenêtre de Papier s'ouvre. Vrai si la fois précédente a fini par un plantage.
pub fn opened() -> bool {
    RUNNING.store(true, Ordering::Relaxed);
    trim(&log_path());
    std::fs::remove_file(crash_marker()).is_ok()
}

/// Papier se ferme normalement.
pub fn closed() {
    RUNNING.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_file(crash_marker());
}

// --- Étapes du scanner ---------------------------------------------------

struct Trace {
    detection: Vec<String>,
    scan: Vec<String>,
    scanning: bool,
}

impl Trace {
    fn all(&self) -> Vec<String> {
        self.detection.iter().chain(&self.scan).cloned().collect()
    }
}

static TRACE: Mutex<Trace> = Mutex::new(Trace { detection: Vec::new(), scan: Vec::new(), scanning: false });

pub fn detection_started() {
    if let Ok(mut trace) = TRACE.lock() {
        *trace = Trace { detection: Vec::new(), scan: Vec::new(), scanning: false };
    }
}

pub fn scan_started() {
    if let Ok(mut trace) = TRACE.lock() {
        trace.scan.clear();
        trace.scanning = true;
    }
}

/// Étape technique, en anglais, sans donnée de l'utilisateur (le texte des
/// erreurs passe par `describe`).
pub fn scan_step(text: impl Into<String>) {
    let text = text.into();
    eprintln!("Scanner : {text}");
    if let Ok(mut trace) = TRACE.lock() {
        let steps = if trace.scanning { &mut trace.scan } else { &mut trace.detection };
        if steps.len() < MAX_STEPS {
            steps.push(text);
        }
    }
}

// --- Anonymisation -------------------------------------------------------

/// Valeurs qui décrivent la panne elle-même ; toutes les autres sont masquées.
const TECHNICAL: [&str; 9] = ["error", "details", "detail", "log", "reason", "message", "step", "code", "version"];

fn is_failure(text: &str) -> bool {
    match crate::i18n::recognize(text) {
        Some((_, values)) => values.iter().any(|(name, _)| TECHNICAL.contains(name)),
        None => true,
    }
}

/// Message affiché (dans n'importe quelle langue) → anglais, sans données de
/// l'utilisateur.
pub fn describe(text: &str) -> String {
    describe_at(text.trim(), 0)
}

fn describe_at(text: &str, depth: usize) -> String {
    if depth > 6 || text.is_empty() {
        return sanitize(text);
    }
    if let Some((template, values)) = crate::i18n::recognize(text) {
        let values: Vec<(&str, String)> = values
            .into_iter()
            .map(|(name, value)| {
                let number = !value.is_empty() && value.chars().all(|c| c.is_ascii_digit());
                let value = if number {
                    value.to_string()
                } else if TECHNICAL.contains(&name) {
                    describe_at(value.trim(), depth + 1)
                } else {
                    // « Impossible d'enregistrer {file} » suivi de « : cause ».
                    match cause(value, depth) {
                        Some(cause) => format!("{HIDDEN}: {cause}"),
                        None => HIDDEN.to_string(),
                    }
                };
                (name, value)
            })
            .collect();
        let values: Vec<(&str, &dyn std::fmt::Display)> =
            values.iter().map(|(name, value)| (*name, value as &dyn std::fmt::Display)).collect();
        return crate::i18n::fill(template, &values);
    }
    // Chaîne de causes : « contexte : cause ».
    for (at, _) in text.match_indices(": ") {
        let (left, right) = (text[..at].trim_end(), text[at + 2..].trim_start());
        if crate::i18n::recognize(left).is_some() {
            return format!("{}: {}", describe_at(left, depth + 1), describe_at(right, depth + 1));
        }
    }
    sanitize(text)
}

/// Cause technique qui suit un nom masqué, seulement si elle est sûre : texte
/// de Papier, ou code d'erreur du système.
fn cause(value: &str, depth: usize) -> Option<String> {
    for (at, _) in value.match_indices(": ") {
        let right = value[at + 2..].trim_start();
        if crate::i18n::recognize(right).is_some() {
            return Some(describe_at(right, depth + 1));
        }
    }
    let at = value.rfind("(os error ")?;
    let code: String = value[at + 10..].chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    Some(format!("os error {code}"))
}

/// Masque dans `text` les noms connus de la base (4 lettres au moins).
fn hide_names<'a>(text: &str, names: impl Iterator<Item = &'a str>) -> String {
    let mut text = text.to_string();
    for name in names {
        let name = name.trim();
        if name.chars().count() >= 4 && text.contains(name) {
            text = text.replace(name, HIDDEN);
        }
    }
    text
}

const EXTENSIONS: [&str; 22] = [
    ".pdf", ".docx", ".doc", ".odt", ".rtf", ".txt", ".jpg", ".jpeg", ".png", ".bmp", ".tif", ".tiff", ".webp",
    ".svg", ".svgz", ".zip", ".csv", ".xlsx", ".xls", ".ods", ".eml", ".html",
];

/// Texte technique (système, bibliothèques) : masque ce qui peut venir de
/// l'utilisateur (citations, chemins, fichiers, adresses, nom de session).
pub fn sanitize(text: &str) -> String {
    let text = hide_quotes(text);
    let text = hide_paths(&text);
    let text = text.split('\n').map(hide_files).collect::<Vec<_>>().join("\n");
    let text = hide_words(&text);
    let session = ["USERNAME", "USER", "COMPUTERNAME", "HOSTNAME"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .filter(|name| name.chars().count() >= 3 && !["root", "user", "admin"].contains(&name.as_str()))
        .collect::<Vec<_>>();
    session.iter().fold(text, |text, name| text.replace(name.as_str(), HIDDEN))
}

/// “…”, «…», "…", `…` et '…' (pas l'apostrophe de « l'image »).
fn hide_quotes(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let close = match c {
            '“' => '”',
            '„' => '“',
            '«' => '»',
            '"' | '`' => c,
            '\'' if i == 0 || !chars[i - 1].is_alphanumeric() => c,
            _ => {
                out.push(c);
                i += 1;
                continue;
            }
        };
        out.push(c);
        out.push_str(HIDDEN);
        let end = (i + 1..chars.len()).find(|&j| {
            chars[j] == close && (close != '\'' || chars.get(j + 1).is_none_or(|next| !next.is_alphanumeric()))
        });
        match end {
            Some(end) => {
                out.push(close);
                i = end + 1;
            }
            // Citation coupée : la suite peut être du texte d'un document.
            None => break,
        }
    }
    out
}

/// Chemins Windows, réseau et Unix, espaces compris, jusqu'à une ponctuation.
fn hide_paths(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let at = |i: usize| chars.get(i).copied().unwrap_or('\0');
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let boundary = i == 0 || !(chars[i - 1].is_alphanumeric() || "/\\:.<".contains(chars[i - 1]));
        let drive = boundary && at(i).is_ascii_alphabetic() && at(i + 1) == ':' && matches!(at(i + 2), '\\' | '/');
        let network = boundary && at(i) == '\\' && at(i + 1) == '\\';
        let unix = boundary && matches!(at(i), '/' | '~') && (at(i + 1).is_alphanumeric() || at(i + 1) == '/');
        let share = boundary
            && ["smb://", "file://", "afp://", "nfs://"]
                .iter()
                .any(|scheme| scheme.chars().enumerate().all(|(k, c)| at(i + k).to_ascii_lowercase() == c));
        if !(drive || network || unix || share) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        out.push_str(HIDDEN);
        // « C: » et « smb: » ne terminent pas le chemin.
        i += if share { 7 } else { 3 };
        while i < chars.len() {
            let c = chars[i];
            if "\n\"<>|;,()".contains(c) || (c == ':' && matches!(at(i + 1), ' ' | '\0' | '\n')) {
                break;
            }
            i += 1;
        }
    }
    out
}

/// Nom de fichier sans chemin : masqué depuis la ponctuation précédente, car un
/// nom peut contenir des espaces.
fn hide_files(line: &str) -> String {
    let mut line = line.to_string();
    let mut from = 0;
    loop {
        // Longueurs inchangées par la mise en minuscules ASCII.
        let lower = line.to_ascii_lowercase();
        let found = EXTENSIONS
            .iter()
            .filter_map(|ext| {
                lower[from..].match_indices(ext).map(|(at, _)| (from + at, from + at + ext.len())).find(|&(at, end)| {
                    lower[..at].ends_with(|c: char| !c.is_whitespace())
                        && !lower[end..].starts_with(|c: char| c.is_alphanumeric())
                })
            })
            .min();
        let Some((at, end)) = found else { return line };
        let start = line[..at].rfind(": ").map(|p| p + 2).unwrap_or(0);
        line.replace_range(start..end, HIDDEN);
        from = start + HIDDEN.len();
    }
}

/// Adresses e-mail et adresses IP.
fn hide_words(text: &str) -> String {
    text.split_inclusive(char::is_whitespace)
        .map(|word| {
            let bare = word.trim_matches(|c: char| !c.is_alphanumeric());
            let ip = bare.split(':').next().unwrap_or("").split('.').collect::<Vec<_>>();
            let ip = ip.len() == 4 && ip.iter().all(|part| part.parse::<u8>().is_ok());
            if !bare.is_empty() && (ip || bare.contains('@')) {
                word.replace(bare, HIDDEN)
            } else {
                word.to_string()
            }
        })
        .collect()
}

// --- Rapport -------------------------------------------------------------

/// Rapport en cours de relecture dans la fenêtre « Signaler un problème ».
#[derive(Clone)]
pub struct Draft {
    /// Ce que l'utilisateur faisait, avec ses mots.
    pub note: String,
    /// Détails techniques, modifiables avant l'envoi.
    pub details: String,
    pub title: String,
    /// Proposé au lancement, après un plantage.
    pub after_crash: bool,
}

impl Draft {
    pub fn new(after_crash: bool) -> Self {
        let entries = read(&log_path());
        Self { note: String::new(), details: details(&entries), title: title(&entries), after_crash }
    }

    /// Texte complet, pour le fichier et le presse-papiers.
    pub fn text(&self) -> String {
        body(&self.note, &self.details)
    }

    /// Adresse de l'issue préremplie. Le booléen est faux quand le rapport est
    /// trop long pour l'adresse : il faut alors coller le texte complet.
    pub fn issue_url(&self) -> (String, bool) {
        issue_url(&self.title, &self.note, &self.details, MAX_URL)
    }
}

fn title(entries: &[Entry]) -> String {
    let version = env!("CARGO_PKG_VERSION");
    let text = match entries.last() {
        Some(entry) => {
            let first = entry.message.lines().next().unwrap_or_default();
            format!("[{version}] {}: {first}", entry.kind)
        }
        None => format!("[{version}] Problem report"),
    };
    shorten(&text, 100)
}

fn shorten(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    text.chars().take(max - 1).chain(['…']).collect()
}

fn details(entries: &[Entry]) -> String {
    let mut text = format!(
        "Papier {} · {} · {} · interface: {}\n",
        env!("CARGO_PKG_VERSION"),
        system(),
        std::env::consts::ARCH,
        crate::i18n::current().code()
    );
    if entries.is_empty() {
        text.push_str("\nNo error recorded.\n");
    }
    // La plus récente d'abord : c'est la fin qui est coupée si c'est trop long.
    for entry in entries.iter().rev().take(SHOWN_ENTRIES) {
        text.push_str(&format!("\n{} · {} · {}\n{}\n", entry.at, entry.version, entry.kind, entry.message));
        for step in &entry.steps {
            text.push_str(&format!("  - {step}\n"));
        }
    }
    text
}

fn body(note: &str, details: &str) -> String {
    let note = note.trim();
    let note = if note.is_empty() { String::new() } else { format!("{note}\n\n") };
    format!("{note}```text\n{}\n```\n", details.trim_end().replace("```", "'''"))
}

fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len() * 2);
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(byte as char),
            b' ' => out.push('+'),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn issue_url(title: &str, note: &str, details: &str, max: usize) -> (String, bool) {
    let url = |note: &str, details: &str, end: &str| {
        format!("{NEW_ISSUE}?title={}&body={}", encode(title), encode(&(body(note, details) + end)))
    };
    let whole = url(note, details, "");
    if whole.len() <= max {
        return (whole, true);
    }
    let end = format!("\n{}\n", crate::t!("(Report shortened. The full text has been copied: paste it here.)"));
    // La description d'abord, sans prendre plus de la moitié de la place.
    let mut note = note.trim().to_string();
    while encode(&note).len() > max / 2 {
        note = shorten(&note, note.chars().count() * 9 / 10);
    }
    let mut lines: Vec<&str> = details.lines().collect();
    while lines.len() > 1 && url(&note, &lines.join("\n"), &end).len() > max {
        lines.pop();
    }
    (url(&note, &lines.join("\n"), &end), false)
}

fn output_of(program: &str, args: &[&str]) -> Option<String> {
    let mut command = std::process::Command::new(program);
    command.args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    let output = command.output().ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    (output.status.success() && !text.is_empty()).then_some(text)
}

/// « Windows 10.0.26100.1 », « macOS 15.1 », « Ubuntu 24.04 LTS (wayland) ».
fn system() -> String {
    if cfg!(windows) {
        // Le mot « version » est traduit par Windows : seuls les chiffres comptent.
        let version = output_of("cmd", &["/c", "ver"]).unwrap_or_default();
        let version: String = version
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect();
        format!("Windows {version}").trim_end().to_string()
    } else if cfg!(target_os = "macos") {
        format!("macOS {}", output_of("sw_vers", &["-productVersion"]).unwrap_or_default()).trim_end().to_string()
    } else {
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let name = release
            .lines()
            .find_map(|line| line.strip_prefix("PRETTY_NAME="))
            .map(|name| name.trim_matches('"').to_string())
            .unwrap_or_else(|| "Linux".into());
        match std::env::var("XDG_SESSION_TYPE") {
            Ok(session) if !session.is_empty() => format!("{name} ({session})"),
            _ => name,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_message_francais_devient_anglais_sans_nom() {
        let shown = crate::t!("Could not save {file}", file = "C:\\Users\\yves\\Facture EDF.pdf");
        assert_eq!(describe(&shown), "Could not save […]");
        let chain = format!("{shown}: Accès refusé. (os error 5)");
        assert_eq!(describe(&chain), "Could not save […]: os error 5");
        let busy = crate::t!("The scanner is busy. Close the other scanning applications, then try again.");
        assert_eq!(
            describe(&crate::t!("The Windows scan did not succeed: {details}", details = busy)),
            "The Windows scan did not succeed: The scanner is busy. Close the other scanning applications, then try again."
        );
    }

    #[test]
    fn un_titre_avec_deux_points_ne_passe_pas() {
        let shown = crate::t!("The tag “{name}” already exists.", name = "Divorce: avocat Lilas");
        assert_eq!(describe(&shown), "The tag “[…]” already exists.");
        assert!(!is_failure(&shown));
        let shown = crate::t!("Could not save {file}", file = "Divorce: avocat Lilas");
        assert!(!describe(&shown).contains("Lilas"));
    }

    #[test]
    fn textes_du_systeme_masques() {
        for (text, expected) in [
            (r"open C:\Users\yves\Mes papiers\a b.pdf: Access denied (os error 5)", "open […]: Access denied (os error 5)"),
            (r"\\NAS\partage\impots (53)", "[…](53)"),
            ("no file at /home/yves/Mes documents/x", "no file at […]"),
            ("Failed: Facture EDF janvier.pdf is damaged", "Failed: […] is damaged"),
            ("smb://nas.local/privé: refused", "[…]: refused"),
            ("byte index 5 is not a char boundary; it is inside 'é' (bytes 4..6) of `Cher Monsieur`", "byte index 5 is not a char boundary; it is inside '[…]' (bytes 4..6) of `[…]`"),
            ("connect 192.168.1.20:445 failed", "connect […] failed"),
            ("mail yves@example.org refused", "mail […] refused"),
            ("l'image n'a pas été lue (0x80210006)", "l'image n'a pas été lue (0x80210006)"),
            ("src/main.rs:12 https://github.com/x failed", "src/main.rs:12 https://github.com/x failed"),
            ("cut `Cher Mons", "cut `[…]"),
        ] {
            assert_eq!(sanitize(text), expected);
        }
        assert_eq!(hide_names("bad Assurance Lilas 3", ["Lilas", "3"].into_iter()), "bad Assurance […] 3");
    }

    #[test]
    fn un_refus_n_est_pas_une_panne() {
        assert!(!is_failure(crate::t!("A task is running: try again when it is finished.")));
        assert!(is_failure(&crate::t!("Could not print: {error}", error = "x")));
        assert!(is_failure("database disk image is malformed"));
    }

    #[test]
    fn le_journal_garde_les_dernieres_erreurs() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sous-dossier").join("errors.log");
        for i in 0..KEPT_ENTRIES + 20 {
            append(&path, &Entry::new("error", format!("e{i}"), Vec::new()));
        }
        // Ligne coupée par une extinction : ignorée.
        std::fs::OpenOptions::new().append(true).open(&path).unwrap().write_all(b"{\"at\":\"2").unwrap();
        trim(&path);
        let entries = read(&path);
        assert_eq!(entries.len(), KEPT_ENTRIES);
        assert_eq!(entries.last().unwrap().message, format!("e{}", KEPT_ENTRIES + 19));
    }

    #[test]
    fn adresse_de_l_issue() {
        let scan = Entry::new("scan", "No page was scanned.".into(), vec!["Model: X & Y #1".into()]);
        let entries = [Entry::new("error", "old".into(), vec![]), scan];
        let details = details(&entries);
        assert!(details.find("No page").unwrap() < details.find("old").unwrap());
        let (url, whole) = issue_url(&title(&entries), "été ?", &details, 2000);
        assert!(whole);
        assert!(url.starts_with("https://github.com/erwanyves/papier/issues/new?title=%5B"));
        assert!(url.contains("%C3%A9t%C3%A9+%3F") && url.contains("X+%26+Y+%231"));
        assert_eq!(url.matches('&').count(), 1);

        let long: Vec<Entry> = (0..15).map(|i| Entry::new("error", format!("{i} {}", "mot ".repeat(60)), vec![])).collect();
        for note in ["court".to_string(), "é".repeat(5000)] {
            let (url, whole) = issue_url(&title(&long), &note, &super::details(&long), 2000);
            assert!(!whole);
            assert!(url.len() <= 2000, "{}", url.len());
            // Le bloc de code reste fermé.
            assert_eq!(url.matches("%60%60%60").count(), 2);
        }
    }
}
