//! Recherche des doublons dans toute la base : documents qui sont probablement
//! le même papier (scanné deux fois, PDF reçu puis scanné…), même si leurs
//! fichiers diffèrent.
//!
//! La ressemblance combine plusieurs indices :
//! - même fichier d'origine (empreinte SHA-256, voir `fingerprint`) : certain ;
//! - texte reconnu : mots en commun pondérés par leur rareté (cosinus) ;
//! - nombres du texte (montants, références, dates) : deux factures du même
//!   fournisseur ont le même texte mais pas les mêmes nombres ;
//! - date du document et nombre de pages ;
//! - empreinte d'image de la première page (dHash 64 bits), surtout pour les
//!   pages sans texte (photos).
//!
//! Ici, on ne fait que proposer : rien n'est supprimé sans l'utilisateur.
use crate::model::Document;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

/// Ressemblance minimale pour proposer une paire.
pub const MIN_SCORE: f32 = 0.72;
/// Ressemblance du texte à partir de laquelle une paire est examinée.
const MIN_TEXT: f32 = 0.45;
/// En dessous de ce nombre de mots, le texte ne suffit pas : l'image décide.
const FEW_WORDS: usize = 15;
/// Ressemblance (corrélation) à partir de laquelle deux premières pages sont
/// sans doute le même papier : 0,98 et plus pour un même fichier relu, autour
/// de 0,85 pour un papier passé dans deux scanners, 0,7 au plus pour deux
/// ordonnances du même médecin (même en-tête, écriture différente).
const CLOSE_IMAGE: f32 = 0.8;
/// Pages sans texte : ressemblance d'image exigée pour proposer la paire.
const SAME_IMAGE: f32 = 0.92;
/// Taille de l'aperçu réduit comparé (niveaux de gris), proportions A4.
const WIDTH: usize = 64;
const HEIGHT: usize = 88;
/// Décalage cherché, en points de l'aperçu (marges, cadrage du scanner).
const SHIFT: isize = 3;
/// Mots lus au plus par document.
const MAX_WORDS: usize = 6000;

/// Pourquoi une paire est proposée (ou ce qui la rend moins sûre).
#[derive(Clone, Debug, PartialEq)]
pub enum Clue {
    /// Même fichier d'origine, au bit près.
    SameFile,
    /// Texte semblable (pourcentage).
    Text(u8),
    /// Mêmes nombres dans le texte (pourcentage en commun).
    Numbers(u8),
    SameDate,
    DifferentDates,
    SamePageCount,
    DifferentPageCounts,
    /// Premières pages semblables à l'œil.
    SimilarImage,
}

impl Clue {
    /// L'indice va contre le doublon.
    pub fn is_doubt(&self) -> bool {
        matches!(self, Clue::DifferentDates | Clue::DifferentPageCounts)
            || matches!(self, Clue::Numbers(p) if *p < 50)
    }
}

/// Deux documents qui se ressemblent.
#[derive(Clone, Debug)]
pub struct Pair {
    pub first: String,
    pub second: String,
    /// 0 à 1.
    pub score: f32,
    pub clues: Vec<Clue>,
}

/// Paire rangée (le plus petit identifiant d'abord) : clé des paires ignorées.
pub fn key(a: &str, b: &str) -> (String, String) {
    if a <= b {
        (a.to_string(), b.to_string())
    } else {
        (b.to_string(), a.to_string())
    }
}

/// Ce qui est retenu d'un document pour la comparaison.
struct Facts {
    /// Mots et nombre d'occurrences, puis vecteur pondéré de longueur 1.
    vector: HashMap<String, f32>,
    words: usize,
    numbers: HashSet<String>,
    date: Option<chrono::NaiveDate>,
    pages: usize,
}

fn facts(doc: &Document) -> (Facts, HashMap<String, f32>) {
    let text = crate::query::normalize(&doc.ocr_text());
    let mut counts: HashMap<String, f32> = HashMap::new();
    let mut words = 0;
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && w.chars().any(char::is_alphabetic))
        .take(MAX_WORDS)
    {
        words += 1;
        *counts.entry(word.to_string()).or_insert(0.0) += 1.0;
    }
    // Nombres : les chiffres d'un morceau sans séparateurs (« 1 234,56 » est lu
    // en deux morceaux, mais « 12/03/2024 » ou « 45,80 » restent entiers).
    let numbers = text
        .split_whitespace()
        .map(|token| token.chars().filter(char::is_ascii_digit).collect::<String>())
        .filter(|digits| digits.len() >= 3)
        .collect();
    let facts = Facts {
        vector: HashMap::new(),
        words,
        numbers,
        date: match doc.date_choice {
            crate::model::DateChoice::Without => None,
            _ => doc.document_date(),
        },
        pages: doc.pages.len(),
    };
    (facts, counts)
}

/// Prépare les documents : vecteurs de mots pondérés par leur rareté.
fn prepare(documents: &[Document]) -> Vec<Facts> {
    let mut all: Vec<(Facts, HashMap<String, f32>)> = documents.iter().map(facts).collect();
    let mut frequency: HashMap<String, usize> = HashMap::new();
    for (_, counts) in &all {
        for word in counts.keys() {
            *frequency.entry(word.clone()).or_insert(0) += 1;
        }
    }
    let total = documents.len().max(1) as f32;
    for (facts, counts) in &mut all {
        let mut vector: HashMap<String, f32> = counts
            .drain()
            .map(|(word, count)| {
                // Un mot d'un seul document (souvent une erreur de lecture) ne
                // pèse pas plus qu'un mot partagé par deux : sinon deux lectures
                // du même papier s'éloigneraient à chaque faute.
                let df = (*frequency.get(&word).unwrap_or(&1)).max(2) as f32;
                // Un mot présent partout compte peu, sans être ignoré : deux
                // documents seulement dans la base doivent pouvoir se comparer.
                let idf = ((total + 1.0) / df).ln() + 0.1;
                (word, (1.0 + count.ln()) * idf)
            })
            .collect();
        let norm = vector.values().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 0.0 {
            vector.values_mut().for_each(|v| *v /= norm);
        }
        facts.vector = vector;
    }
    all.into_iter().map(|(facts, _)| facts).collect()
}

fn cosine(a: &HashMap<String, f32>, b: &HashMap<String, f32>) -> f32 {
    let (small, large) = if a.len() < b.len() { (a, b) } else { (b, a) };
    small.iter().filter_map(|(w, v)| large.get(w).map(|o| v * o)).sum()
}

/// Paires dont le texte se ressemble assez pour être examinées : index inversé
/// sur les mots assez rares (les mots très courants coûteraient cher sans rien
/// distinguer), puis cosinus exact.
fn text_candidates(facts: &[Facts], cancel: &AtomicBool) -> Vec<(usize, usize, f32)> {
    let mut postings: HashMap<&str, Vec<(usize, f32)>> = HashMap::new();
    for (index, fact) in facts.iter().enumerate() {
        if fact.words < FEW_WORDS {
            continue;
        }
        for (word, weight) in &fact.vector {
            postings.entry(word.as_str()).or_default().push((index, *weight));
        }
    }
    let limit = (facts.len() / 10).max(40);
    let mut partial: HashMap<(usize, usize), f32> = HashMap::new();
    for list in postings.values() {
        if list.len() < 2 || list.len() > limit {
            continue;
        }
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        for (i, (a, wa)) in list.iter().enumerate() {
            for (b, wb) in &list[i + 1..] {
                *partial.entry((*a, *b)).or_insert(0.0) += wa * wb;
            }
        }
    }
    partial
        .into_iter()
        .filter(|(_, sum)| *sum >= MIN_TEXT * 0.5)
        .filter_map(|((a, b), _)| {
            let similarity = cosine(&facts[a].vector, &facts[b].vector);
            (similarity >= MIN_TEXT).then_some((a, b, similarity))
        })
        .collect()
}

/// Aperçu réduit d'une page : WIDTH × HEIGHT niveaux de gris.
pub type Signature = Vec<u8>;

/// Corrélation de deux aperçus décalés de (dx, dy) ; `flip` : le second tourné
/// d'un demi-tour (page enregistrée à l'envers d'un côté seulement).
fn correlation(a: &[u8], b: &[u8], dx: isize, dy: isize, flip: bool, step: usize) -> f32 {
    let (w, h) = (WIDTH as isize, HEIGHT as isize);
    let (mut n, mut sa, mut sb, mut saa, mut sbb, mut sab) = (0f32, 0f32, 0f32, 0f32, 0f32, 0f32);
    for y in (0..h).step_by(step) {
        let by = y + dy;
        if !(0..h).contains(&by) {
            continue;
        }
        for x in (0..w).step_by(step) {
            let bx = x + dx;
            if !(0..w).contains(&bx) {
                continue;
            }
            let (bx, by) = if flip { (w - 1 - bx, h - 1 - by) } else { (bx, by) };
            let va = a[(y * w + x) as usize] as f32;
            let vb = b[(by * w + bx) as usize] as f32;
            n += 1.0;
            sa += va;
            sb += vb;
            saa += va * va;
            sbb += vb * vb;
            sab += va * vb;
        }
    }
    if n < 4.0 {
        return 0.0;
    }
    let cov = sab - sa * sb / n;
    let var = (saa - sa * sa / n) * (sbb - sb * sb / n);
    if var <= 1e-6 {
        // Deux pages unies : semblables seulement si elles ont la même teinte.
        return if (sa / n - sb / n).abs() < 8.0 { 1.0 } else { 0.0 };
    }
    cov / var.sqrt()
}

/// Ressemblance à l'œil de deux premières pages (−1 à 1) : la meilleure
/// corrélation en décalant un peu l'une et en la tournant d'un demi-tour.
pub fn image_similarity(a: &[u8], b: &[u8]) -> f32 {
    if a.len() != WIDTH * HEIGHT || b.len() != WIDTH * HEIGHT {
        return 0.0;
    }
    let mut best = f32::MIN;
    for flip in [false, true] {
        // Grossièrement d'abord (un point sur deux, sans décalage) : un sens
        // qui ne ressemble pas du tout n'est pas détaillé.
        if correlation(a, b, 0, 0, flip, 2) < 0.4 {
            continue;
        }
        for dy in -SHIFT..=SHIFT {
            for dx in -SHIFT..=SHIFT {
                best = best.max(correlation(a, b, dx, dy, flip, 1));
            }
        }
    }
    best.max(0.0)
}

/// Ressemblance d'une paire d'après le texte, les nombres, la date, les pages
/// et l'image. `None` : pas assez d'indices.
fn score(a: &Facts, b: &Facts, text: Option<f32>, image: Option<f32>) -> Option<(f32, Vec<Clue>)> {
    let mut clues = Vec::new();
    let mut score;
    if a.words >= FEW_WORDS && b.words >= FEW_WORDS {
        let text = text?;
        score = text;
        clues.push(Clue::Text((text * 100.0).round().min(100.0) as u8));
        if a.numbers.len() >= 3 && b.numbers.len() >= 3 {
            let common = a.numbers.intersection(&b.numbers).count() as f32;
            let union = a.numbers.union(&b.numbers).count() as f32;
            let shared = common / union.max(1.0);
            score *= 0.55 + 0.45 * shared.min(0.9) / 0.9;
            clues.push(Clue::Numbers((shared * 100.0).round() as u8));
        }
    } else {
        // Peu ou pas de texte (photo, page blanche, pas encore lue) : seule
        // l'image peut parler, et elle doit être presque identique.
        let similarity = image?;
        if similarity < SAME_IMAGE {
            return None;
        }
        score = 0.6 + (similarity - SAME_IMAGE) * 4.0;
    }
    match (a.date, b.date) {
        (Some(x), Some(y)) if x == y => {
            score += (1.0 - score) * 0.2;
            clues.push(Clue::SameDate);
        }
        (Some(_), Some(_)) => {
            score *= 0.7;
            clues.push(Clue::DifferentDates);
        }
        _ => {}
    }
    if a.pages == b.pages {
        clues.push(Clue::SamePageCount);
    } else {
        // Une page oubliée au scanner n'empêche pas le doublon.
        score *= 0.9;
        clues.push(Clue::DifferentPageCounts);
    }
    if let Some(similarity) = image.filter(|s| *s >= CLOSE_IMAGE) {
        if a.words >= FEW_WORDS && b.words >= FEW_WORDS {
            // Plus les pages se ressemblent, plus l'image compte (une écriture
            // à la main est lue différemment à chaque scan). Mais des papiers
            // du même modèle se ressemblent aussi : si les dates ou les
            // nombres diffèrent, elle compte peu (et pas du tout pour les dates).
            let mut weight = 0.4 + 0.5 * ((similarity - CLOSE_IMAGE) / (1.0 - CLOSE_IMAGE)).min(1.0);
            if clues.contains(&Clue::DifferentDates) {
                weight = 0.0;
            } else if clues.iter().any(Clue::is_doubt) {
                weight *= 0.3;
            }
            score += (1.0 - score) * weight;
        }
        clues.push(Clue::SimilarImage);
    }
    Some((score.clamp(0.0, 1.0), clues))
}

/// Calcule les paires probables. `same_files` : paires de documents qui
/// contiennent le même fichier d'origine ; `image` : empreinte de la première
/// page d'un document (appelée seulement quand elle peut servir) ;
/// `ignored` : paires écartées par l'utilisateur (voir [`key`]).
pub fn find(
    documents: &[Document],
    same_files: &[(String, String)],
    ignored: &HashSet<(String, String)>,
    image: impl FnMut(&Document) -> Option<Signature>,
    progress: impl FnMut(usize, usize),
    cancel: &AtomicBool,
) -> Vec<Pair> {
    find_above(documents, same_files, ignored, None, image, progress, cancel, MIN_SCORE)
}

/// `only` : seules les paires qui citent un de ces documents sont cherchées.
#[allow(clippy::too_many_arguments)]
fn find_above(
    documents: &[Document],
    same_files: &[(String, String)],
    ignored: &HashSet<(String, String)>,
    only: Option<&HashSet<String>>,
    mut image: impl FnMut(&Document) -> Option<Signature>,
    mut progress: impl FnMut(usize, usize),
    cancel: &AtomicBool,
    min_score: f32,
) -> Vec<Pair> {
    let facts = prepare(documents);
    let index: HashMap<&str, usize> = documents.iter().enumerate().map(|(i, d)| (d.id.as_str(), i)).collect();
    let mut found: HashMap<(usize, usize), Pair> = HashMap::new();
    let ordered = |a: usize, b: usize| if a < b { (a, b) } else { (b, a) };
    let is_ignored = |a: usize, b: usize| ignored.contains(&key(&documents[a].id, &documents[b].id));
    let concerned = |a: usize, b: usize| {
        only.is_none_or(|ids| ids.contains(&documents[a].id) || ids.contains(&documents[b].id))
    };
    for (x, y) in same_files {
        let (Some(&a), Some(&b)) = (index.get(x.as_str()), index.get(y.as_str())) else { continue };
        if a == b || is_ignored(a, b) || !concerned(a, b) {
            continue;
        }
        found.insert(ordered(a, b), Pair {
            first: documents[a].id.clone(),
            second: documents[b].id.clone(),
            score: 1.0,
            clues: vec![Clue::SameFile],
        });
    }
    let mut candidates: Vec<(usize, usize, Option<f32>)> = text_candidates(&facts, cancel)
        .into_iter()
        .filter(|(a, b, _)| concerned(*a, *b))
        .map(|(a, b, s)| (a, b, Some(s)))
        .collect();
    // Documents presque sans texte : comparés par l'image seulement.
    let mut few: Vec<usize> = (0..facts.len()).filter(|&i| facts[i].words < FEW_WORDS && facts[i].pages > 0).collect();
    if !few.iter().any(|&i| concerned(i, i)) {
        few.clear();
    }
    let mut wanted: Vec<usize> = candidates.iter().flat_map(|(a, b, _)| [*a, *b]).chain(few.iter().copied()).collect();
    wanted.sort_unstable();
    wanted.dedup();
    // Aperçu de la première page (gardé en cache : seules les pages nouvelles
    // ou modifiées sont relues).
    let mut images: HashMap<usize, Signature> = HashMap::new();
    for (done, &i) in wanted.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        progress(done, wanted.len());
        if let Some(signature) = image(&documents[i]) {
            images.insert(i, signature);
        }
    }
    progress(wanted.len(), wanted.len());
    for (i, &a) in few.iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            return Vec::new();
        }
        for &b in &few[i + 1..] {
            if !concerned(a, b) {
                continue;
            }
            if let (Some(x), Some(y)) = (images.get(&a), images.get(&b)) {
                if image_similarity(x, y) >= SAME_IMAGE {
                    candidates.push((a, b, None));
                }
            }
        }
    }
    for (a, b, text) in candidates {
        let pair = ordered(a, b);
        if found.contains_key(&pair) || is_ignored(a, b) {
            continue;
        }
        let similarity = match (images.get(&a), images.get(&b)) {
            (Some(x), Some(y)) => Some(image_similarity(x, y)),
            _ => None,
        };
        let Some((score, clues)) = score(&facts[a], &facts[b], text, similarity) else { continue };
        if score >= min_score {
            found.insert(pair, Pair { first: documents[a].id.clone(), second: documents[b].id.clone(), score, clues });
        }
    }
    let mut pairs: Vec<Pair> = found.into_values().collect();
    // Les plus sûres d'abord ; à égalité, dans l'ordre des documents.
    pairs.sort_by(|x, y| y.score.total_cmp(&x.score).then_with(|| x.first.cmp(&y.first)));
    pairs
}

/// Aperçu réduit d'une image : WIDTH × HEIGHT niveaux de gris. Résiste aux
/// changements de résolution ; la corrélation ([`image_similarity`]) ignore
/// la luminosité et le contraste.
pub fn signature(image: &image::DynamicImage) -> Signature {
    image
        .grayscale()
        .resize_exact(WIDTH as u32, HEIGHT as u32, image::imageops::FilterType::Triangle)
        .to_luma8()
        .into_raw()
}

/// Aperçu de la première page d'un document telle qu'elle s'affiche
/// (rotation et recadrage compris).
pub fn first_page_signature(root: &Path, doc: &Document) -> Option<Signature> {
    let page = doc.pages.first()?;
    let original = image::open(root.join("pages").join(&page.image)).ok()?;
    // Réduire d'abord : tourner une page pleine résolution coûte cher.
    let reduced = original.thumbnail(512, 512);
    Some(signature(&crate::pages::transformed(&reduced, page)))
}

/// Ce que la recherche envoie à l'interface.
#[derive(Clone, Debug)]
pub enum Event {
    /// Étape en cours : comparaison des textes, puis des images.
    Progress { done: usize, total: usize },
    Done(Report),
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    pub pairs: Vec<Pair>,
    pub compared: usize,
    pub cancelled: bool,
    pub error: Option<String>,
}

/// Recherche dans toute la base, en arrière-plan (ouvre sa propre connexion).
pub fn search(root: PathBuf, documents: Vec<Document>, events: Sender<Event>, cancel: Arc<AtomicBool>) {
    let mut report = Report { compared: documents.len(), ..Report::default() };
    let _ = events.send(Event::Progress { done: 0, total: 0 });
    let store = match crate::store::Store::open(root.clone()) {
        Ok(store) => store,
        Err(error) => {
            report.error = Some(format!("{error:#}"));
            let _ = events.send(Event::Done(report));
            return;
        }
    };
    if let Err(error) = store.index_fingerprints() {
        crate::report::background("duplicates, fingerprints", &error);
    }
    let same_files = store.same_file_documents().unwrap_or_default();
    let ignored = store.ignored_duplicates().unwrap_or_default();
    let progress_events = events.clone();
    report.pairs = find(
        &documents,
        &same_files,
        &ignored,
        |doc| cached_signature(&store, doc),
        |done, total| {
            let _ = progress_events.send(Event::Progress { done, total });
        },
        &cancel,
    );
    report.cancelled = cancel.load(Ordering::Relaxed);
    let _ = events.send(Event::Done(report));
}

/// Aperçu de la première page, gardé en cache dans la base.
fn cached_signature(store: &crate::store::Store, doc: &Document) -> Option<Signature> {
    let page = doc.pages.first()?;
    let stamp = image_stamp(&store.root, page)?;
    if let Some(signature) = store.cached_image_signature(&page.id, &stamp) {
        return Some(signature);
    }
    let signature = first_page_signature(&store.root, doc)?;
    let _ = store.save_image_signature(&page.id, &stamp, &signature);
    Some(signature)
}

/// Après un import ou un scan : documents déjà dans la base qui ressemblent aux
/// nouveaux (`new`). Les fichiers identiques à un document existant sont laissés
/// de côté : ils ont déjà été signalés avant l'import. `versions` : nouvelles
/// versions importées à part exprès (fichier, document de l'ancienne version).
pub fn similar_to_new(
    store: &crate::store::Store,
    documents: &[Document],
    new: &HashSet<String>,
    versions: &[(PathBuf, String)],
) -> anyhow::Result<Vec<Pair>> {
    store.index_fingerprints()?;
    let same_files = store.same_file_documents()?;
    let mut ignored = store.ignored_duplicates()?;
    ignored.extend(same_files.iter().filter(|(a, b)| new.contains(a) != new.contains(b)).map(|(a, b)| key(a, b)));
    if !versions.is_empty() {
        for origin in store.origins()?.iter().filter(|origin| new.contains(&origin.document_id)) {
            ignored.extend(versions.iter().filter(|(path, _)| *path == origin.path).map(|(_, old)| key(old, &origin.document_id)));
        }
    }
    let cancel = AtomicBool::new(false);
    Ok(find_above(documents, &same_files, &ignored, Some(new), |doc| cached_signature(store, doc), |_, _| {}, &cancel, MIN_SCORE))
}

/// Ce qui change quand l'image affichée change : fichier (date, taille),
/// rotation et recadrage. Sert de clé au cache des empreintes d'image.
fn image_stamp(root: &Path, page: &crate::model::Page) -> Option<String> {
    let meta = std::fs::metadata(root.join("pages").join(&page.image)).ok()?;
    let modified = meta.modified().ok()?.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs();
    Some(format!("{}-{}-{}-{:?}", modified, meta.len(), page.rotation, page.crop))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{DateChoice, Page};

    fn doc(id: &str, pages: &[&str]) -> Document {
        let mut d = Document::new(id);
        d.id = id.into();
        for (i, text) in pages.iter().enumerate() {
            d.pages.push(Page {
                id: format!("{id}-{i}"),
                image: String::new(),
                ocr: text.to_string(),
                rotation: 0,
                crop: [0.0, 0.0, 1.0, 1.0],
                width: 0,
                height: 0,
            });
        }
        d
    }

    const FACTURE: &str = "EDF Facture d'électricité n° 4512 7789 du 12/03/2024. Client : M. Dupont, 3 rue des Lilas, 35000 Rennes. \
        Période du 01/02/2024 au 29/02/2024. Consommation 452 kWh, compteur Linky 0123456789. Abonnement 14,23 €, \
        consommation 98,45 €, taxes 21,08 €. Montant total à payer : 133,76 € avant le 28/03/2024. Prélèvement automatique.";

    fn run(documents: &[Document], ignored: &HashSet<(String, String)>) -> Vec<Pair> {
        find(documents, &[], ignored, |_| None, |_, _| {}, &AtomicBool::new(false))
    }

    fn base() -> Vec<Document> {
        vec![
            doc("autre1", &["Avis d'impôt sur le revenu 2023, direction générale des finances publiques, revenu fiscal de référence 32 450, nombre de parts 2, impôt net 1 234 €, centre des finances publiques de Rennes"]),
            doc("autre2", &["Ordonnance du docteur Martin, pharmacie du centre, amoxicilline 1 g, trois fois par jour pendant 7 jours, remboursement sécurité sociale, mutuelle, carte vitale, rendez-vous de contrôle"]),
            doc("autre3", &["Contrat d'assurance habitation MAIF, numéro de sociétaire 1234567, garantie dégâts des eaux, vol, incendie, responsabilité civile, franchise 150 €, échéance annuelle au 1er janvier"]),
        ]
    }

    #[test]
    fn le_meme_papier_lu_deux_fois_est_un_doublon() {
        let mut docs = base();
        docs.push(doc("pdf", &[FACTURE]));
        // Le même papier scanné : quelques erreurs de lecture.
        let scanned = FACTURE.replace("électricité", "e1ectricité").replace("Prélèvement", "Pré1èvement").replace("Lilas", "Li1as");
        docs.push(doc("scan", &[&scanned]));
        let pairs = run(&docs, &HashSet::new());
        assert_eq!(pairs.len(), 1, "{pairs:?}");
        assert_eq!(key(&pairs[0].first, &pairs[0].second), key("pdf", "scan"));
        assert!(pairs[0].score > 0.85, "{pairs:?}");
        assert!(pairs[0].clues.contains(&Clue::SamePageCount));
        // Paire écartée par l'utilisateur : plus proposée.
        let ignored = HashSet::from([key("scan", "pdf")]);
        assert!(run(&docs, &ignored).is_empty());
    }

    #[test]
    fn a_l_import_seuls_les_nouveaux_sont_compares() {
        let mut documents = base();
        let (mut a, mut b) = (documents[0].clone(), documents[0].clone());
        a.id = "copie-a".into();
        b.id = "copie-b".into();
        documents.extend([a, b]);
        let folder = tempfile::tempdir().unwrap();
        let store = crate::store::Store::open(folder.path().to_path_buf()).unwrap();
        for doc in &documents {
            store.save_document(doc).unwrap();
        }
        let new = HashSet::from(["copie-b".to_string()]);
        let pairs = similar_to_new(&store, &documents, &new, &[]).unwrap();
        assert_eq!(pairs.len(), 2);
        assert!(pairs.iter().all(|p| p.first == "copie-b" || p.second == "copie-b"));
    }

    #[test]
    fn deux_factures_du_meme_fournisseur_ne_sont_pas_des_doublons() {
        let mut docs = base();
        docs.push(doc("mars", &[FACTURE]));
        let avril = FACTURE
            .replace("4512 7789", "4513 1022")
            .replace("12/03/2024", "11/04/2024")
            .replace("01/02/2024 au 29/02/2024", "01/03/2024 au 31/03/2024")
            .replace("452 kWh", "389 kWh")
            .replace("98,45", "84,71")
            .replace("21,08", "18,93")
            .replace("133,76", "117,87")
            .replace("28/03/2024", "26/04/2024");
        docs.push(doc("avril", &[&avril]));
        assert!(run(&docs, &HashSet::new()).is_empty());
    }

    #[test]
    fn des_documents_differents_ne_sont_pas_proposes() {
        assert!(run(&base(), &HashSet::new()).is_empty());
    }

    #[test]
    fn meme_fichier_d_origine_et_pages_sans_texte() {
        let mut docs = base();
        let mut a = doc("photo1", &[""]);
        let mut b = doc("photo2", &[""]);
        a.date_choice = DateChoice::Without;
        b.date_choice = DateChoice::Without;
        docs.push(a);
        docs.push(b);
        docs.push(doc("photo3", &[""]));
        let same = vec![("autre1".to_string(), "autre3".to_string())];
        let pairs = find(
            &docs,
            &same,
            &HashSet::new(),
            |d| {
                let pattern = |f: fn(usize, usize) -> u8| (0..WIDTH * HEIGHT).map(|i| f(i % WIDTH, i / WIDTH)).collect::<Vec<u8>>();
                match d.id.as_str() {
                    "photo1" => Some(pattern(|x, y| (x * 2 + y) as u8)),
                    "photo2" => Some(pattern(|x, y| (x * 2 + y + 20) as u8)),
                    "photo3" => Some(pattern(|x, y| if (x / 4 + y / 3) % 3 == 0 { 200 } else { 30 })),
                    _ => None,
                }
            },
            |_, _| {},
            &AtomicBool::new(false),
        );
        assert_eq!(pairs.len(), 2, "{pairs:?}");
        assert_eq!(pairs[0].clues, vec![Clue::SameFile]);
        assert_eq!(key(&pairs[1].first, &pairs[1].second), key("photo1", "photo2"));
        assert!(pairs[1].clues.contains(&Clue::SimilarImage));
    }

    /// Aperçu d'après les vignettes en cache (déjà tournées) : la plus grande.
    fn thumb_signature(root: &Path, doc: &Document) -> Option<Signature> {
        let page = doc.pages.first()?;
        let prefix = format!("{}-", page.id);
        let best = std::fs::read_dir(root.join("thumbs")).ok()?
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with(&prefix))
            .max_by_key(|e| e.metadata().map(|m| m.len()).unwrap_or(0))?;
        Some(signature(&image::open(best.path()).ok()?))
    }

    /// Essai sur une vraie base (copie !) : PAPIER_DOUBLONS_BASE=<dossier>.
    #[test]
    #[ignore]
    fn vraie_base() {
        let Ok(root) = std::env::var("PAPIER_DOUBLONS_BASE") else { return };
        let store = crate::store::Store::open(PathBuf::from(root)).unwrap();
        let docs = store.documents().unwrap();
        let started = std::time::Instant::now();
        let folder = PathBuf::from(std::env::var("PAPIER_DOUBLONS_BASE").unwrap());
        let pairs = find_above(&docs, &store.same_file_documents().unwrap(), &HashSet::new(), None, |d| first_page_signature(&folder, d).or_else(|| thumb_signature(&folder, d)), |_, _| {}, &AtomicBool::new(false), 0.5);
        println!("{} documents, {} paires ≥ 0,5 en {:?}", docs.len(), pairs.len(), started.elapsed());
        let title = |id: &str| docs.iter().find(|d| d.id == id).map(|d| format!("{} ({} p., {:?})", d.title, d.pages.len(), d.document_date())).unwrap_or_default();
        for pair in &pairs {
            println!("{:.2} {:?}\n   {}\n   {}", pair.score, pair.clues, title(&pair.first), title(&pair.second));
        }
    }

    #[test]
    fn empreinte_d_image_stable() {
        // Plus clair vers la droite, avec une bande sombre en haut à gauche.
        let mut light = image::RgbImage::new(120, 160);
        for (x, y, pixel) in light.enumerate_pixels_mut() {
            let value = if x < 40 && y < 40 { 20 } else { (40 + x * 3 / 2 + y / 4) as u8 };
            *pixel = image::Rgb([value, value, value]);
        }
        let mut dark = light.clone();
        dark.pixels_mut().for_each(|p| p.0 = p.0.map(|v| v / 2 + 10));
        let a = signature(&image::DynamicImage::ImageRgb8(light.clone()));
        let b = signature(&image::DynamicImage::ImageRgb8(dark));
        let c = signature(&image::DynamicImage::ImageRgb8(image::imageops::rotate180(&light)));
        let d = signature(&image::DynamicImage::ImageRgb8(image::imageops::rotate90(&light)));
        assert!(image_similarity(&a, &b) > 0.98);
        // Enregistrée à l'envers d'un côté : reconnue quand même.
        assert!(image_similarity(&a, &c) > 0.98);
        assert!(image_similarity(&a, &d) < SAME_IMAGE, "{}", image_similarity(&a, &d));
    }
}
