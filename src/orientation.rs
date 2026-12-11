//! Pages à l'envers ou couchées : repérage du sens de lecture et vérification
//! de toute la base.
//!
//! La détection elle-même est dans `platform` (Tesseract OSD, ou comparaison du
//! texte reconnu à l'endroit et à l'envers). Ici : l'appréciation d'un texte
//! reconnu, la vérification de la base (qui ne fait que proposer) et la relecture
//! des pages redressées.
use crate::model::{Document, OcrLanguage};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;

/// Nombre de « vrais mots » d'un texte reconnu et nombre total de morceaux.
/// Un vrai mot : au moins 3 lettres, une voyelle, et des majuscules à une place
/// normale (« Facture », « EDF », « montant »). Une page lue à l'envers donne
/// surtout des morceaux comme « SIoW », « 21qW829p » ou « eJ ».
pub fn word_score(text: &str) -> (usize, usize) {
    let mut good = 0;
    let mut total = 0;
    for token in text.split_whitespace() {
        total += 1;
        let token = token.rsplit(['\'', '’']).next().unwrap_or(token);
        let word = token.trim_matches(|c: char| !c.is_alphanumeric());
        let letters = word.chars().count();
        if letters < 3 || !word.chars().all(char::is_alphabetic) {
            continue;
        }
        let has_vowel = word.chars().any(|c| {
            "aeiouyàâäéèêëîïôöùûüÿæœáíóúñ".contains(c.to_lowercase().next().unwrap_or(c))
        });
        let rest: String = word.chars().skip(1).collect();
        let normal_case = rest.chars().all(char::is_lowercase) || word.chars().all(char::is_uppercase);
        if has_vowel && normal_case {
            good += 1;
        }
    }
    (good, total)
}

/// Petits mots très fréquents (français, anglais). Une page lue à l'envers en
/// contient presque jamais, alors qu'elle peut donner des « mots » plausibles
/// (« uonuly », « seeoeus ») ou des majuscules (« UN », « ET », lettres retournées).
const COMMON_WORDS: &[&str] = &[
    "de", "la", "le", "les", "des", "du", "et", "en", "un", "une", "pour", "par", "sur", "au", "aux",
    "avec", "dans", "est", "vous", "nous", "votre", "vos", "ce", "cette", "qui", "que", "pas", "plus",
    "the", "and", "of", "to", "for", "with", "is", "your", "are", "this", "that", "from",
];

/// Nombre de petits mots courants, écrits en minuscules ou avec une majuscule
/// initiale (« de », « Le »), dans un texte reconnu.
pub fn common_words(text: &str) -> usize {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'' && c != '’')
        .filter_map(|token| token.rsplit(['\'', '’']).next())
        .filter(|word| {
            let rest: String = word.chars().skip(1).collect();
            !word.is_empty() && rest.chars().all(char::is_lowercase)
        })
        .filter(|word| COMMON_WORDS.contains(&word.to_lowercase().as_str()))
        .count()
}

/// Le texte reconnu ressemble à une page lue dans le bon sens : quelques petits
/// mots courants, en proportion raisonnable (un formulaire en a peu, une page
/// lue à l'envers presque aucun).
pub fn looks_upright(text: &str) -> bool {
    let common = common_words(text);
    let tokens = text.split_whitespace().count();
    common >= 3 && common * 25 >= tokens
}

/// La lecture de la page tournée de `rotation` (`turned`) confirme qu'il faut
/// la tourner, par rapport à la lecture telle quelle (`as_is`).
/// À l'envers, Tesseract ne lit presque rien de sensé : la page tournée doit
/// donner un texte correct et plus de petits mots courants (deux fois plus si
/// la lecture telle quelle semblait déjà correcte).
/// Couchée, Tesseract lit souvent le texte quand même : la page tournée doit
/// seulement donner un texte correct, pas plus mauvais.
pub fn confirms(rotation: i32, turned: &str, as_is: &str) -> bool {
    if !looks_upright(turned) {
        return false;
    }
    let (new, old) = (common_words(turned), common_words(as_is));
    match rotation.rem_euclid(360) {
        // Telle quelle, la lecture ne ressemble à rien : il suffit que la page tournée soit meilleure.
        180 => new > old && (!looks_upright(as_is) || new >= old * 2 + 2),
        90 | 270 => new * 5 >= old * 4,
        _ => false,
    }
}

/// Le texte relu après redressement est meilleur que l'ancien.
pub fn better_text(new: &str, old: &str) -> bool {
    let (a, b) = (common_words(new), common_words(old));
    a > b || (a == b && word_score(new).0 > word_score(old).0)
}

/// Une page à redresser, trouvée par la vérification de la base.
#[derive(Clone, Debug)]
pub struct Proposal {
    pub document: String,
    pub title: String,
    pub page: String,
    /// Position de la page dans le document (0 = première).
    pub index: usize,
    /// Rotation proposée (sens horaire, comme `Page::rotation`).
    pub rotation: i32,
}

#[derive(Default, Debug)]
pub struct Report {
    pub checked: usize,
    /// Pages déjà tournées à la main : laissées telles quelles.
    pub manual: usize,
    pub proposals: Vec<Proposal>,
    pub cancelled: bool,
}

pub enum Event {
    Started { total: usize },
    Progress { done: usize, total: usize, current: String },
    Found(Proposal),
    Done(Report),
    /// Texte relu d'une page redressée (`None` : l'ancien texte est gardé).
    Reread { document: String, page: String, previous: String, text: Option<String> },
    RereadDone { pages: usize, improved: usize },
}

/// Vérifie le sens de toutes les pages. Ne modifie rien : les pages à redresser
/// sont envoyées une à une (`Event::Found`), l'utilisateur choisit ensuite.
pub fn check(documents: Vec<Document>, root: PathBuf, language: OcrLanguage, sender: Sender<Event>, cancel: Arc<AtomicBool>) {
    let total = documents.iter().map(|document| document.pages.len()).sum();
    let _ = sender.send(Event::Started { total });
    let mut report = Report::default();
    let mut done = 0;
    for document in &documents {
        for (index, page) in document.pages.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                report.cancelled = true;
                let _ = sender.send(Event::Done(report));
                return;
            }
            let current = format!("{} · {}", document.title, crate::t!("page {number}", number = index + 1));
            let _ = sender.send(Event::Progress { done, total, current });
            if page.rotation.rem_euclid(360) != 0 {
                report.manual += 1;
            } else {
                let path = root.join("pages").join(&page.image);
                if let Some(rotation) = crate::platform::upright_rotation(&path, &page.ocr, language) {
                    if rotation != 0 {
                        let proposal = Proposal {
                            document: document.id.clone(),
                            title: document.title.clone(),
                            page: page.id.clone(),
                            index,
                            rotation,
                        };
                        report.proposals.push(proposal.clone());
                        let _ = sender.send(Event::Found(proposal));
                    }
                }
                report.checked += 1;
            }
            done += 1;
        }
    }
    let _ = sender.send(Event::Progress { done, total, current: String::new() });
    let _ = sender.send(Event::Done(report));
}

/// Une page redressée à relire : (document, page, image, rotation, texte actuel).
pub type RereadPage = (String, String, PathBuf, i32, String);

/// Relit les pages qui viennent d'être redressées. Le nouveau texte remplace
/// l'ancien seulement s'il est meilleur (`better_text` : un texte lu à l'envers
/// ne contient presque pas de petits mots courants) ; un texte n'est jamais vidé.
pub fn reread(pages: Vec<RereadPage>, language: OcrLanguage, sender: Sender<Event>) {
    let mut improved = 0;
    let count = pages.len();
    for (document, page, image, rotation, previous) in pages {
        let text = crate::platform::ocr_turned(&image, rotation, language)
            .ok()
            .map(|(text, _)| text)
            .filter(|text| !text.trim().is_empty() && better_text(text, &previous));
        if text.is_some() {
            improved += 1;
        }
        let _ = sender.send(Event::Reread { document, page, previous, text });
    }
    let _ = sender.send(Event::RereadDone { pages: count, improved });
}

#[cfg(test)]
mod tests {
    use super::*;

    const UPRIGHT: &str = "Facture d'électricité EDF du mois de novembre 2026, montant total à payer avant le 15 décembre. Merci de conserver ce document.";
    const UPSIDE_DOWN: &str = "J0/ed e |210} juequou ‘9702 S1qusAou 8p SIoW np 4q3 22112818, 81n] 2 SP ID1SN ‘21qW829p GT 2] juene JeAed e [2107 jUeJUoUWU ‘9702 21quisAou 18N ‘21q828p GT 2] juene JoÂed e";

    #[test]
    fn a_page_read_upside_down_does_not_look_upright() {
        assert!(looks_upright(UPRIGHT));
        assert!(!looks_upright(UPSIDE_DOWN));
        assert!(!looks_upright(""));
        assert!(confirms(180, UPRIGHT, UPSIDE_DOWN));
        assert!(!confirms(180, UPSIDE_DOWN, UPRIGHT));
        // Page à l'endroit : la lire à l'envers ne donne jamais un texte correct.
        assert!(!confirms(180, UPSIDE_DOWN, ""));
        // Même texte des deux côtés : pas de retournement.
        assert!(!confirms(180, UPRIGHT, UPRIGHT));
        // Couchée : Tesseract lit souvent le texte des deux façons.
        assert!(confirms(90, UPRIGHT, UPRIGHT));
        assert!(!confirms(270, UPSIDE_DOWN, UPRIGHT));
    }

    #[test]
    fn a_form_scanned_upside_down_is_turned() {
        // Rapport de chantier (formulaire, écriture manuscrite) lu tel quel puis à l'envers.
        let upright = "Rapport de chantier VENDEUR MONTEUR | DATE DU CHANTIER | PIECE(S) DEFECTUEUSE(S) A RECOMMANDER D em Temps de pose estimé à heure(s) TRAVAUX RESTANTS À RÉPARER Délai pour la réalisation semaine(s) Temps estimé pour la finition heure(s) Heure(s) prestée(s) hors forfait à 45€ HTVA Cuisine terminée Signature client : N.B : ce document est un reçu. Le courrier officiel (bon comptoir ou facture) vous parviendra par courrier";
        let upside_down = "Je1INOd Jd bipuselaiod SNOA (sinjop} NO 1101dWu109 UO) 18194J0 1811n09 87 nde1 UN 38 JUSLUNDOP 89 ni | 43AVd V WLOL : INSJUOW e1nyouBis : ue e1njouBis Ru ane n$ey VALH 1V1OL NON [] INOT] ®9uiuie euisino (s)inequouu / [1] (s)eineu uonluy oj nod etunse sdue] UORIUH [] i re A ur uOnIULy ne EL ee ee + 414vdJù4 Y SINVIS34 XNVAVAL pre LUE li ee à | Y3aILNVHO Nd 31VQ | Le | NV] NOIVTIVISNI [] AVS 1N3NTIdNOO [] ANISINOC] CETTE ET EN oN";
        assert!(looks_upright(upright));
        assert!(!looks_upright(upside_down));
        assert!(confirms(180, upright, upside_down));
        assert!(!confirms(180, upside_down, upright));
        assert!(better_text(upright, upside_down));
    }

    #[test]
    fn the_tesseract_osd_output_is_read() {
        let output = "Page number: 0\nOrientation in degrees: 180\nRotate: 180\nOrientation confidence: 21.34\nScript: Latin\nScript confidence: 8.13\n";
        assert_eq!(crate::platform::parse_osd(output), Some((180, 21.34)));
        assert_eq!(crate::platform::parse_osd("Rotate: 90\nOrientation confidence: 0.5"), Some((90, 0.5)));
        assert_eq!(crate::platform::parse_osd("Too few characters. Skipping this page\nError during processing."), None);
    }
}

/// Essai réel avec Tesseract : `PAPIER_ORIENTATION_IMAGES=dossier cargo test orientation -- --ignored`
/// (dossier contenant up.png, r180.png, ccw90.png et cw90.png).
#[cfg(test)]
mod real_tests {
    #[test]
    #[ignore = "Tesseract et des images d'essai requis"]
    fn tesseract_finds_the_direction() {
        let folder = std::path::PathBuf::from(std::env::var("PAPIER_ORIENTATION_IMAGES").unwrap());
        for (name, expected) in [("up.png", 0), ("r180.png", 180), ("ccw90.png", 90), ("cw90.png", 270)] {
            let image = folder.join(name);
            assert_eq!(crate::platform::detect_rotation(&image), Some(expected), "{name}");
            let (text, _, rotation) = crate::platform::ocr_upright(&image, crate::model::OcrLanguage::French).unwrap();
            assert_eq!(rotation, expected, "{name}");
            assert!(super::looks_upright(&text), "{name}: {text}");
            assert_eq!(crate::platform::upright_rotation(&image, "", crate::model::OcrLanguage::French), Some(expected), "{name}");
            let words = crate::platform::ocr_words_turned(&image, rotation, crate::model::OcrLanguage::French).unwrap();
            assert!(words.iter().any(|word| word.text.contains("Facture")), "{name}");
        }
    }
}

#[cfg(test)]
mod fallback_tests {
    #[test]
    #[ignore = "Tesseract sans osd.traineddata et des images d'essai requis"]
    fn without_osd_upside_down_pages_are_found() {
        let folder = std::path::PathBuf::from(std::env::var("PAPIER_ORIENTATION_IMAGES").unwrap());
        assert_eq!(crate::platform::orientation_method(), crate::platform::OrientationMethod::Text);
        for (name, expected) in [("up.png", 0), ("r180.png", 180), ("form180.png", 180)] {
            let (_, _, rotation) = crate::platform::ocr_upright(&folder.join(name), crate::model::OcrLanguage::French).unwrap();
            assert_eq!(rotation, expected, "{name}");
            // Texte connu illisible (PDF mal extrait) : la page à l'endroit ne doit pas être retournée.
            assert_eq!(crate::platform::upright_rotation(&folder.join(name), "xQz 1b2 Ab", crate::model::OcrLanguage::French), Some(expected), "{name}");
        }
    }
}

/// Pages à l'endroit difficiles (diapositive, page presque vide, magazine) :
/// `PAPIER_UPRIGHT_IMAGES=dossier cargo test upright_pages -- --ignored`.
#[cfg(test)]
mod upright_pages {
    #[test]
    #[ignore = "Tesseract et des images d'essai requis"]
    fn upright_pages_are_never_turned() {
        let folder = std::path::PathBuf::from(std::env::var("PAPIER_UPRIGHT_IMAGES").unwrap());
        for entry in std::fs::read_dir(folder).unwrap() {
            let image = entry.unwrap().path();
            for known in ["", "xQz 1b2 Ab"] {
                assert_eq!(crate::platform::upright_rotation(&image, known, crate::model::OcrLanguage::French), Some(0), "{image:?}");
            }
            let (_, _, rotation) = crate::platform::ocr_upright(&image, crate::model::OcrLanguage::French).unwrap();
            assert_eq!(rotation, 0, "{image:?}");
        }
    }
}

