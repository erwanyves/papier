//! « Publier Papier » : met la version dans Cargo.toml, lance les tests, enregistre
//! le commit et le tag, puis envoie le tout sur GitHub. GitHub Actions construit
//! ensuite les installeurs signés et la Release.
#![cfg_attr(windows, windows_subsystem = "windows")]

use eframe::egui::{self, Color32, RichText};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::Instant;

const ACTIONS: &str = "https://github.com/erwanyves/papier/actions";

// ---------------------------------------------------------------- versions

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
struct Version(u64, u64, u64);

impl Version {
    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.trim().trim_start_matches('v').split('.');
        let v = Version(
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
            parts.next()?.parse().ok()?,
        );
        parts.next().is_none().then_some(v)
    }
    fn patch(self) -> Self {
        Version(self.0, self.1, self.2 + 1)
    }
    fn minor(self) -> Self {
        Version(self.0, self.1 + 1, 0)
    }
    fn major(self) -> Self {
        Version(self.0 + 1, 0, 0)
    }
}

impl std::fmt::Display for Version {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Position (début, fin) du numéro dans la première ligne `version = "…"`.
fn version_span(cargo_toml: &str) -> Option<(usize, usize)> {
    let mut offset = 0;
    for line in cargo_toml.split_inclusive('\n') {
        if let Some(rest) = line.strip_prefix("version = \"") {
            let end = rest.find('"')?;
            let start = offset + "version = \"".len();
            return Some((start, start + end));
        }
        offset += line.len();
    }
    None
}

fn read_version(root: &Path) -> Result<(Version, String), String> {
    let text = std::fs::read_to_string(root.join("Cargo.toml"))
        .map_err(|e| format!("Lecture de Cargo.toml impossible : {e}"))?;
    let (start, end) = version_span(&text).ok_or("Ligne version introuvable dans Cargo.toml")?;
    let version = Version::parse(&text[start..end])
        .ok_or_else(|| format!("Version illisible dans Cargo.toml : {}", &text[start..end]))?;
    Ok((version, text))
}

fn with_version(text: &str, version: Version) -> Option<String> {
    let (start, end) = version_span(text)?;
    Some(format!("{}{}{}", &text[..start], version, &text[end..]))
}

/// Dossier du projet Papier : celui de l'exe, du dossier courant, ou un parent.
fn find_root() -> Option<PathBuf> {
    let mut starts = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        starts.extend(exe.parent().map(Path::to_path_buf));
    }
    starts.extend(std::env::current_dir().ok());
    starts.into_iter().find_map(|start| {
        start.ancestors().find(|dir| {
            std::fs::read_to_string(dir.join("Cargo.toml"))
                .map(|t| t.lines().any(|l| l.trim() == "name = \"papier\""))
                .unwrap_or(false)
        }).map(Path::to_path_buf)
    })
}

// ---------------------------------------------------------------- commandes

fn command(root: &Path, program: &str, args: &[&str]) -> Command {
    let mut command = Command::new(program);
    command.current_dir(root).args(args);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    command
}

/// Lance une commande ; en cas d'échec, renvoie la fin de sa sortie.
fn run(root: &Path, program: &str, args: &[&str]) -> Result<String, String> {
    let output = command(root, program, args)
        .output()
        .map_err(|e| format!("{program} introuvable : {e}"))?;
    let mut text = String::from_utf8_lossy(&output.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    if output.status.success() {
        Ok(text)
    } else {
        Err(format!("{program} {} a échoué :\n{}", args.join(" "), tail(&text, 40)))
    }
}

fn tail(text: &str, lines: usize) -> String {
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

fn tag_exists(root: &Path, tag: &str) -> bool {
    let local = run(root, "git", &["tag", "-l", tag]).map(|o| !o.trim().is_empty()).unwrap_or(false);
    let remote = run(root, "git", &["ls-remote", "--tags", "origin", &format!("refs/tags/{tag}")])
        .map(|o| !o.trim().is_empty())
        .unwrap_or(false);
    local || remote
}

fn changed_files(root: &Path) -> Option<usize> {
    run(root, "git", &["status", "--porcelain"])
        .ok()
        .map(|o| o.lines().filter(|l| !l.trim().is_empty()).count())
}

// ---------------------------------------------------------------- publication

const STEPS: [&str; 4] = [
    "Version dans Cargo.toml",
    "Tests (quelques minutes)",
    "Enregistrement (commit et tag)",
    "Envoi sur GitHub",
];

enum Message {
    Step(usize),
    Done,
    Failed(usize, String),
}

fn publish(root: PathBuf, version: Version, label: String, tx: Sender<Message>, ctx: egui::Context) {
    let send = |m: Message| {
        let _ = tx.send(m);
        ctx.request_repaint();
    };
    let tag = format!("v{version}");

    // 0. Workflows déposés hors de .github : on les range.
    let pending = root.join("workflows-a-deplacer");
    if let Ok(entries) = std::fs::read_dir(&pending) {
        let target = root.join(".github").join("workflows");
        let _ = std::fs::create_dir_all(&target);
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "yml") {
                let _ = std::fs::copy(&path, target.join(entry.file_name()))
                    .and_then(|_| std::fs::remove_file(&path));
            }
        }
    }

    // 1. Version
    send(Message::Step(0));
    let original = match read_version(&root) {
        Ok((_, text)) => text,
        Err(e) => return send(Message::Failed(0, e)),
    };
    let updated = with_version(&original, version).expect("version déjà lue");
    if let Err(e) = std::fs::write(root.join("Cargo.toml"), &updated) {
        return send(Message::Failed(0, format!("Écriture de Cargo.toml impossible : {e}")));
    }
    let restore = || {
        let _ = std::fs::write(root.join("Cargo.toml"), &original);
        let _ = run(&root, "git", &["checkout", "--", "Cargo.lock"]);
    };

    // 2. Tests
    send(Message::Step(1));
    match command(&root, "cargo", &["test", "--release"]).output() {
        Ok(output) => {
            let mut log = String::from_utf8_lossy(&output.stdout).into_owned();
            log.push_str(&String::from_utf8_lossy(&output.stderr));
            let _ = std::fs::write(root.join("publier.log"), &log);
            if !output.status.success() {
                restore();
                return send(Message::Failed(
                    1,
                    format!("Les tests échouent : rien n'est publié.\n\n{}", tail(&log, 40)),
                ));
            }
        }
        Err(e) => {
            restore();
            return send(Message::Failed(1, format!("cargo introuvable : {e}")));
        }
    }

    // 3. Commit et tag
    send(Message::Step(2));
    let staged = run(&root, "git", &["add", "-A"]).and_then(|_| {
        let nothing = command(&root, "git", &["diff", "--cached", "--quiet"])
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if nothing {
            Ok(String::new())
        } else {
            run(&root, "git", &["commit", "-q", "-m", &format!("Papier {version}")])
        }
    });
    if let Err(e) = staged.and_then(|_| run(&root, "git", &["tag", "-a", &tag, "-m", &label])) {
        return send(Message::Failed(2, e));
    }

    // 4. Envoi
    send(Message::Step(3));
    if let Err(e) = run(&root, "git", &["push", "-q", "origin", "HEAD"])
        .and_then(|_| run(&root, "git", &["push", "-q", "origin", &tag]))
    {
        return send(Message::Failed(
            3,
            format!("{e}\n\nLe commit et le tag {tag} sont enregistrés sur ce PC : relancez simplement l'envoi avec\ngit push origin HEAD {tag}"),
        ));
    }
    send(Message::Done);
}

// ---------------------------------------------------------------- interface

enum State {
    Ready,
    Running { step: usize, started: Instant },
    Done,
    Failed { step: usize, error: String },
}

struct App {
    root: Option<PathBuf>,
    current: Result<Version, String>,
    changes: Option<usize>,
    version: String,
    label: String,
    problem: Option<String>,
    state: State,
    rx: Option<Receiver<Message>>,
}

impl App {
    fn new() -> Self {
        let root = find_root();
        let mut app = App {
            root,
            current: Err(String::new()),
            changes: None,
            version: String::new(),
            label: String::new(),
            problem: None,
            state: State::Ready,
            rx: None,
        };
        app.refresh();
        app
    }

    fn refresh(&mut self) {
        let Some(root) = &self.root else {
            self.current = Err("Dossier du projet Papier introuvable : placez « Publier Papier.exe » dans le dossier papier.".into());
            return;
        };
        self.current = read_version(root).map(|(v, _)| v);
        if let Ok(current) = self.current {
            self.version = current.patch().to_string();
        }
        self.changes = changed_files(root);
    }

    /// Contrôles avant publication ; `None` si tout est bon.
    fn check(&self) -> Option<String> {
        let root = self.root.as_ref()?;
        let current = self.current.as_ref().ok()?;
        let Some(version) = Version::parse(&self.version) else {
            return Some("Numéro de version invalide (format attendu : 1.2.3).".into());
        };
        if version <= *current {
            return Some(format!("La nouvelle version doit être supérieure à {current}."));
        }
        if self.label.trim().is_empty() {
            return Some("Indiquez un libellé : il apparaît dans la Release et dans le bandeau de mise à jour.".into());
        }
        if tag_exists(root, &format!("v{version}")) {
            return Some(format!("La version v{version} existe déjà."));
        }
        None
    }

    fn start(&mut self, ctx: &egui::Context) {
        self.problem = self.check();
        if self.problem.is_some() {
            return;
        }
        let (Some(root), Some(version)) = (self.root.clone(), Version::parse(&self.version)) else {
            return;
        };
        let (tx, rx) = channel();
        self.rx = Some(rx);
        self.state = State::Running { step: 0, started: Instant::now() };
        let label = self.label.trim().to_string();
        let ctx = ctx.clone();
        std::thread::spawn(move || publish(root, version, label, tx, ctx));
    }

    fn poll(&mut self) {
        let Some(rx) = &self.rx else { return };
        while let Ok(message) = rx.try_recv() {
            self.state = match message {
                Message::Step(step) => match self.state {
                    State::Running { started, .. } => State::Running { step, started },
                    _ => State::Running { step, started: Instant::now() },
                },
                Message::Done => State::Done,
                Message::Failed(step, error) => State::Failed { step, error },
            };
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.poll();
        let running = matches!(self.state, State::Running { .. });
        if running {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            ui.heading("Publier une nouvelle version de Papier");
            ui.add_space(6.0);

            let current = match &self.current {
                Ok(v) => *v,
                Err(e) => {
                    ui.colored_label(Color32::from_rgb(200, 60, 60), e);
                    return;
                }
            };
            egui::Grid::new("form").num_columns(2).spacing([12.0, 10.0]).show(ui, |ui| {
                ui.label("Version actuelle");
                ui.label(RichText::new(current.to_string()).strong());
                ui.end_row();

                ui.label("Nouvelle version");
                ui.add_enabled_ui(!running, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.version).desired_width(80.0));
                        for (text, v) in [
                            ("Correctif", current.patch()),
                            ("Évolution", current.minor()),
                            ("Majeure", current.major()),
                        ] {
                            if ui.button(format!("{text} {v}")).clicked() {
                                self.version = v.to_string();
                            }
                        }
                    });
                });
                ui.end_row();

                ui.label("Libellé");
                ui.add_enabled(
                    !running,
                    egui::TextEdit::singleline(&mut self.label)
                        .hint_text("Ce qui change dans cette version")
                        .desired_width(f32::INFINITY),
                );
                ui.end_row();
            });
            match self.changes {
                Some(0) => ui.weak("Aucune modification en attente : seul le numéro de version changera."),
                Some(n) => ui.weak(format!("{n} fichier(s) modifié(s) seront inclus dans cette version.")),
                None => ui.weak("État Git inconnu (Git est-il installé ?)."),
            };

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let ready = matches!(self.state, State::Ready | State::Failed { .. });
                if ui
                    .add_enabled(ready, egui::Button::new(RichText::new("  Publier  ").strong()))
                    .clicked()
                {
                    self.start(ctx);
                }
                if ui.add_enabled(!running, egui::Button::new("Actualiser")).clicked() {
                    self.state = State::Ready;
                    self.problem = None;
                    self.refresh();
                }
            });
            if let Some(problem) = &self.problem {
                ui.colored_label(Color32::from_rgb(200, 60, 60), problem);
            }

            ui.separator();
            let (active, failed) = match &self.state {
                State::Ready => (None, None),
                State::Running { step, .. } => (Some(*step), None),
                State::Done => (Some(STEPS.len()), None),
                State::Failed { step, .. } => (None, Some(*step)),
            };
            for (i, name) in STEPS.iter().enumerate() {
                let (mark, color) = if failed == Some(i) {
                    ("✖", Color32::from_rgb(200, 60, 60))
                } else if failed.is_some_and(|f| i < f) || active.is_some_and(|a| i < a) {
                    ("✔", Color32::from_rgb(60, 150, 90))
                } else if active == Some(i) {
                    ("…", ui.visuals().strong_text_color())
                } else {
                    ("○", ui.visuals().weak_text_color())
                };
                ui.label(RichText::new(format!("{mark}  {name}")).color(color));
            }
            if let State::Running { started, .. } = &self.state {
                ui.weak(format!("En cours depuis {} s", started.elapsed().as_secs()));
            }
            match &self.state {
                State::Done => {
                    ui.add_space(6.0);
                    ui.label(RichText::new(format!("Papier {} est envoyé. GitHub construit maintenant les installeurs (20 minutes environ).", self.version)).strong());
                    if ui.button("Suivre la construction sur GitHub").clicked() {
                        let _ = open::that(ACTIONS);
                    }
                }
                State::Failed { error, .. } => {
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(&mut error.as_str())
                                .font(egui::TextStyle::Monospace)
                                .desired_width(f32::INFINITY),
                        );
                    });
                }
                _ => {}
            }
        });
    }
}

fn icon() -> egui::IconData {
    match image::load_from_memory(include_bytes!("../../../assets/papier.png")) {
        Ok(image) => {
            let image = image.into_rgba8();
            let (width, height) = image.dimensions();
            egui::IconData { rgba: image.into_raw(), width, height }
        }
        Err(_) => egui::IconData::default(),
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Publier Papier")
            .with_inner_size([620.0, 520.0])
            .with_icon(icon()),
        ..Default::default()
    };
    eframe::run_native("Publier Papier", options, Box::new(|_| Ok(Box::new(App::new()))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_and_increment() {
        let v = Version::parse("0.1.9").unwrap();
        assert_eq!(v.patch().to_string(), "0.1.10");
        assert_eq!(v.minor().to_string(), "0.2.0");
        assert_eq!(v.major().to_string(), "1.0.0");
        assert!(Version::parse("0.1.10").unwrap() > v);
        assert!(Version::parse("v1.2").is_none());
        assert!(Version::parse("1.2.3.4").is_none());
    }

    #[test]
    fn only_the_package_version_changes_and_line_endings_stay() {
        let toml = "[package]\r\nname = \"papier\"\r\nversion = \"0.1.1\"\r\n\r\n[dependencies]\r\nanyhow = { version = \"1.0\" }\r\n";
        let out = with_version(toml, Version(0, 1, 2)).unwrap();
        assert_eq!(out, toml.replace("0.1.1", "0.1.2"));
        assert!(out.contains("version = \"1.0\""));
    }
}

#[cfg(test)]
mod publish_tests {
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        assert!(Command::new("git").current_dir(dir).args(args).status().unwrap().success(), "git {args:?}");
    }

    #[test]
    #[ignore = "crée un dépôt et compile un petit projet : cargo test -- --ignored"]
    fn full_publication_on_a_scratch_repository() {
        let base = std::env::temp_dir().join(format!("publier-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, remote) = (base.join("papier"), base.join("remote.git"));
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("workflows-a-deplacer")).unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\r\nname = \"papier\"\r\nversion = \"0.1.1\"\r\nedition = \"2021\"\r\n\r\n[workspace]\r\n").unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n#[test] fn ok() {}\n").unwrap();
        std::fs::write(root.join(".gitignore"), "/target/\npublier.log\n").unwrap();
        git(&base, &["init", "-q", "--bare", "remote.git"]);
        git(&root, &["init", "-q", "-b", "main"]);
        git(&root, &["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-q", "--allow-empty", "-m", "init"]);
        git(&root, &["remote", "add", "origin", remote.to_str().unwrap()]);
        git(&root, &["config", "user.name", "t"]);
        git(&root, &["config", "user.email", "t@t"]);
        std::fs::write(root.join("workflows-a-deplacer/release.yml"), "name: x\n").unwrap();

        let (tx, rx) = channel();
        publish(root.clone(), Version(0, 1, 2), "Essai".into(), tx, egui::Context::default());
        let messages: Vec<String> = rx.try_iter().map(|m| match m {
            Message::Step(s) => format!("step{s}"),
            Message::Done => "done".into(),
            Message::Failed(s, e) => format!("failed{s}: {e}"),
        }).collect();
        assert_eq!(messages, ["step0", "step1", "step2", "step3", "done"], "{messages:?}");
        let toml = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        assert!(toml.contains("version = \"0.1.2\"\r\n"));
        assert!(root.join(".github/workflows/release.yml").is_file());
        assert!(!root.join("workflows-a-deplacer/release.yml").exists());
        let tags = run(&remote, "git", &["tag", "-l", "-n1"]).unwrap();
        assert!(tags.contains("v0.1.2") && tags.contains("Essai"), "{tags}");
        let log = run(&remote, "git", &["log", "--oneline", "main"]).unwrap();
        assert!(log.contains("Papier 0.1.2"), "{log}");
        assert!(tag_exists(&root, "v0.1.2"));

        // Tests en échec : rien n'est publié et Cargo.toml revient à l'identique.
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n#[test] fn ko() { panic!() }\n").unwrap();
        let before = std::fs::read_to_string(root.join("Cargo.toml")).unwrap();
        let (tx, rx) = channel();
        publish(root.clone(), Version(0, 1, 3), "Rate".into(), tx, egui::Context::default());
        assert!(rx.try_iter().any(|m| matches!(m, Message::Failed(1, _))));
        assert_eq!(std::fs::read_to_string(root.join("Cargo.toml")).unwrap(), before);
        assert!(!tag_exists(&root, "v0.1.3"));
        let _ = std::fs::remove_dir_all(&base);
    }
}
