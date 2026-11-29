//! Vignettes des pages.
//!
//! Décoder une page numérisée en pleine résolution prend du temps : ce travail est
//! fait par des fils d'arrière-plan, jamais par l'interface. Les petites vignettes
//! (liste, bandeau des pages) sont en plus gardées sur disque dans `<base>/thumbs`,
//! si bien qu'aux lancements suivants elles se relisent en quelques millisecondes.
//!
//! Le nom du fichier en cache dépend de la page, de sa rotation, de son recadrage,
//! de la taille demandée et de la date/taille de l'image d'origine : toute
//! modification produit un nouveau nom, donc une vignette à jour.

use crate::model::Page;
use crate::pages;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::UNIX_EPOCH;

/// Au-delà de cette taille (aperçus agrandis), pas de cache disque : fichiers lourds
/// et peu réutilisés.
pub const DISK_CACHE_MAX: u32 = 400;

/// Nom du dossier de cache dans la base.
pub const FOLDER: &str = "thumbs";

pub struct Request {
    pub key: String,
    pub source: PathBuf,
    pub cache_dir: PathBuf,
    pub page: Page,
    pub max: u32,
}

pub struct Thumb {
    pub key: String,
    pub image: Option<image::RgbaImage>,
}

pub struct Thumbnailer {
    requests: Sender<Request>,
    results: Receiver<Thumb>,
}

impl Thumbnailer {
    /// Démarre les fils de travail. `wake` est appelé après chaque vignette prête
    /// (pour redessiner l'interface).
    pub fn start(wake: Arc<dyn Fn() + Send + Sync>) -> Self {
        let (requests, queue) = channel::<Request>();
        let (done, results) = channel();
        let queue = Arc::new(Mutex::new(queue));
        let workers = std::thread::available_parallelism()
            .map(|n| n.get().saturating_sub(1))
            .unwrap_or(1)
            .clamp(1, 4);
        for _ in 0..workers {
            let queue = queue.clone();
            let done = done.clone();
            let wake = wake.clone();
            std::thread::spawn(move || loop {
                let next = match queue.lock() {
                    Ok(queue) => queue.recv(),
                    Err(_) => return,
                };
                let Ok(request) = next else { return };
                let image = render(&request);
                if done.send(Thumb { key: request.key, image }).is_err() {
                    return;
                }
                wake();
            });
        }
        Self { requests, results }
    }

    /// Met une vignette en file d'attente ; `false` si les fils sont arrêtés.
    pub fn request(&self, request: Request) -> bool {
        self.requests.send(request).is_ok()
    }

    /// Vignettes terminées depuis le dernier appel.
    pub fn finished(&self) -> Vec<Thumb> {
        self.results.try_iter().collect()
    }
}

fn render(request: &Request) -> Option<image::RgbaImage> {
    let cached = if request.max <= DISK_CACHE_MAX {
        cache_file(request)
    } else {
        None
    };
    if let Some(path) = &cached {
        if let Ok(image) = image::open(path) {
            return Some(image.to_rgba8());
        }
    }
    let original = image::open(&request.source).ok()?;
    let image = pages::transformed(&original, &request.page);
    let thumb = image.thumbnail(request.max, request.max * 2);
    if let Some(path) = &cached {
        save(&thumb, &request.cache_dir, path);
    }
    Some(thumb.to_rgba8())
}

fn save(thumb: &image::DynamicImage, folder: &Path, path: &Path) {
    if std::fs::create_dir_all(folder).is_err() {
        return;
    }
    // Écriture dans un fichier temporaire puis renommage : jamais de vignette
    // à moitié écrite, même si Papier est fermé pendant l'opération.
    let temporary = path.with_extension("tmp");
    let written = std::fs::File::create(&temporary).ok().and_then(|file| {
        let mut writer = std::io::BufWriter::new(file);
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut writer, 85)
            .encode_image(&thumb.to_rgb8())
            .ok()
    });
    if written.is_some() {
        let _ = std::fs::rename(&temporary, path);
    } else {
        let _ = std::fs::remove_file(&temporary);
    }
}

fn cache_file(request: &Request) -> Option<PathBuf> {
    let meta = std::fs::metadata(&request.source).ok()?;
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs();
    let mut hash = Fnv::new();
    hash.write(&request.page.rotation.to_le_bytes());
    for value in request.page.crop {
        hash.write(&value.to_bits().to_le_bytes());
    }
    hash.write(&modified.to_le_bytes());
    hash.write(&meta.len().to_le_bytes());
    hash.write(&request.max.to_le_bytes());
    Some(request.cache_dir.join(format!("{}-{:016x}.jpg", request.page.id, hash.0)))
}

/// Supprime les vignettes dont la page n'existe plus dans la base.
pub fn prune(cache_dir: &Path, page_ids: &HashSet<String>) {
    let Ok(entries) = std::fs::read_dir(cache_dir) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        // « <id de page>-<16 chiffres hexadécimaux>.jpg » (ou .tmp abandonné)
        let Some(stem) = name.strip_suffix(".jpg").or_else(|| name.strip_suffix(".tmp")) else {
            continue;
        };
        let Some(id) = stem.len().checked_sub(17).and_then(|cut| stem.get(..cut)) else {
            continue;
        };
        if name.ends_with(".tmp") || !page_ids.contains(id) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// Hachage FNV-1a 64 bits : stable d'une compilation à l'autre, contrairement au
/// hacheur par défaut de Rust (sinon tout le cache serait refait après mise à jour).
struct Fnv(u64);

impl Fnv {
    fn new() -> Self {
        Self(0xcbf2_9ce4_8422_2325)
    }
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 ^= u64::from(*byte);
            self.0 = self.0.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(id: &str) -> Page {
        Page {
            id: id.into(),
            image: "x.png".into(),
            ocr: String::new(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 40,
            height: 60,
        }
    }

    #[test]
    fn vignette_mise_en_cache_puis_relue() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("x.png");
        image::RgbImage::from_pixel(400, 600, image::Rgb([200, 30, 30])).save(&source).unwrap();
        let request = Request {
            key: "k".into(),
            source: source.clone(),
            cache_dir: dir.path().join(FOLDER),
            page: page("abc-123"),
            max: 110,
        };
        let first = render(&request).unwrap();
        assert!(first.width() <= 110 && first.height() <= 220);
        let cached = cache_file(&request).unwrap();
        assert!(cached.is_file());
        // L'original disparu, la vignette vient bien du cache.
        std::fs::remove_file(&source).ok();
        let again = image::open(&cached).unwrap();
        assert_eq!(again.width(), first.width());

        let ids = HashSet::new();
        prune(&dir.path().join(FOLDER), &ids);
        assert!(!cached.is_file());
    }

    #[test]
    fn rotation_change_le_nom() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("x.png");
        image::RgbImage::new(10, 10).save(&source).unwrap();
        let mut request = Request {
            key: "k".into(),
            source,
            cache_dir: dir.path().into(),
            page: page("p"),
            max: 110,
        };
        let a = cache_file(&request).unwrap();
        request.page.rotation = 90;
        assert_ne!(a, cache_file(&request).unwrap());
    }
}
