//! Étiquettes suggérées pour un document, d'après son texte :
//! - les règles écrites par l'utilisateur (« si le texte contient EDF → Énergie »),
//!   qui utilisent la même syntaxe que la barre de recherche ;
//! - les étiquettes des documents déjà classés qui lui ressemblent le plus
//!   (mots en commun, pondérés par leur rareté). Tout est calculé sur le PC,
//!   sans service externe.

use crate::model::{Document, Tag};
use crate::query;
use std::collections::HashMap;

/// Règle d'étiquetage : si le document correspond à `pattern` (syntaxe de la
/// recherche : mots, "expressions", OU, -exclusions), proposer l'étiquette.
#[derive(Clone, Debug, PartialEq)]
pub struct Rule {
    pub id: String,
    pub pattern: String,
    pub tag_id: String,
    /// Ajouter l'étiquette sans demander (sinon : simple proposition).
    pub automatic: bool,
}

impl Rule {
    pub fn new(pattern: &str, tag_id: &str) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            pattern: pattern.trim().to_string(),
            tag_id: tag_id.to_string(),
            automatic: false,
        }
    }
}

/// Pourquoi une étiquette est proposée.
#[derive(Clone, Debug, PartialEq)]
pub enum Reason {
    /// Règle dont le texte est donné.
    Rule(String),
    /// Nombre de documents ressemblants qui portent l'étiquette.
    Similar(usize),
}

#[derive(Clone, Debug)]
pub struct Suggestion {
    pub tag: Tag,
    pub reason: Reason,
}

/// Résultat pour un document : étiquettes à proposer, et celles à ajouter
/// directement (règles « sans demander »).
#[derive(Clone, Debug, Default)]
pub struct Outcome {
    pub proposed: Vec<Suggestion>,
    pub automatic: Vec<Suggestion>,
}

/// Documents ressemblants retenus au plus.
const NEIGHBOURS: usize = 7;
/// Ressemblance minimale (cosinus) pour qu'un document compte.
const MIN_SIMILARITY: f32 = 0.12;
/// Étiquettes apprises proposées au plus.
const MAX_LEARNED: usize = 4;
/// Mots lus au plus par document (les très longs documents restent rapides).
const MAX_WORDS: usize = 6000;

/// Texte sur lequel portent les règles : titre et texte reconnu (pas les
/// étiquettes déjà posées, pour qu'une règle ne se déclenche pas sur elles).
fn rule_text(doc: &Document) -> String {
    query::normalize(&format!("{}\n{}", doc.title, doc.ocr_text()))
}

/// Le document correspond-il à la règle ? (règle vide : jamais)
pub fn rule_matches(rule: &Rule, doc: &Document) -> bool {
    let parsed = query::parse(&rule.pattern);
    !parsed.is_empty() && parsed.matches_text(doc, &rule_text(doc))
}

/// Mots significatifs d'un texte : au moins 3 lettres, pas seulement des chiffres.
fn words(doc: &Document) -> HashMap<String, f32> {
    let text = query::normalize(&format!("{}\n{}", doc.title, doc.ocr_text()));
    let mut counts: HashMap<String, f32> = HashMap::new();
    for word in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= 3 && !w.chars().all(|c| c.is_ascii_digit()))
        .take(MAX_WORDS)
    {
        *counts.entry(word.to_string()).or_insert(0.0) += 1.0;
    }
    counts
}

/// Vecteurs de mots des documents, préparés une fois pour un lot de suggestions.
pub struct Suggester {
    /// Nombre de documents contenant chaque mot.
    frequency: HashMap<String, usize>,
    total: usize,
    /// Documents étiquetés : (id, vecteur normé, étiquettes).
    tagged: Vec<(String, HashMap<String, f32>, Vec<Tag>)>,
    rules: Vec<Rule>,
    tags: Vec<Tag>,
    learn: bool,
}

impl Suggester {
    /// `learn` : proposer aussi les étiquettes des documents ressemblants.
    pub fn new(documents: &[Document], tags: &[Tag], rules: &[Rule], learn: bool) -> Self {
        let mut frequency: HashMap<String, usize> = HashMap::new();
        let mut raw = Vec::new();
        if learn {
            for doc in documents {
                let counts = words(doc);
                if counts.is_empty() {
                    continue;
                }
                for word in counts.keys() {
                    *frequency.entry(word.clone()).or_insert(0) += 1;
                }
                if !doc.tags.is_empty() {
                    raw.push((doc.id.clone(), counts, doc.tags.clone()));
                }
            }
        }
        let total = documents.len().max(1);
        let mut suggester = Self { frequency, total, tagged: Vec::new(), rules: rules.to_vec(), tags: tags.to_vec(), learn };
        suggester.tagged = raw
            .into_iter()
            .map(|(id, counts, tags)| (id, suggester.vector(counts), tags))
            .collect();
        suggester
    }

    /// Poids des mots (fréquence amortie × rareté), vecteur de longueur 1.
    fn vector(&self, counts: HashMap<String, f32>) -> HashMap<String, f32> {
        let total = self.total as f32;
        let mut vector: HashMap<String, f32> = counts
            .into_iter()
            .filter_map(|(word, count)| {
                let df = *self.frequency.get(&word).unwrap_or(&1) as f32;
                // Mot présent partout : il ne distingue rien.
                let idf = ((total + 1.0) / (df + 0.5)).ln();
                (idf > 0.05).then(|| (word, (1.0 + count.ln()) * idf))
            })
            .collect();
        let norm = vector.values().map(|v| v * v).sum::<f32>().sqrt();
        if norm > 0.0 {
            vector.values_mut().for_each(|v| *v /= norm);
        }
        vector
    }

    /// Étiquettes à proposer pour `doc` (celles qu'il porte déjà sont exclues).
    pub fn suggest(&self, doc: &Document) -> Outcome {
        let mut outcome = Outcome::default();
        let has = |id: &str, outcome: &Outcome| {
            doc.tags.iter().any(|t| t.id == id)
                || outcome.proposed.iter().chain(&outcome.automatic).any(|s| s.tag.id == id)
        };
        if !self.rules.is_empty() {
            let text = rule_text(doc);
            for rule in &self.rules {
                let Some(tag) = self.tags.iter().find(|t| t.id == rule.tag_id) else { continue };
                if has(&tag.id, &outcome) {
                    continue;
                }
                let parsed = query::parse(&rule.pattern);
                if parsed.is_empty() || !parsed.matches_text(doc, &text) {
                    continue;
                }
                let suggestion = Suggestion { tag: tag.clone(), reason: Reason::Rule(rule.pattern.clone()) };
                if rule.automatic {
                    outcome.automatic.push(suggestion);
                } else {
                    outcome.proposed.push(suggestion);
                }
            }
        }
        if self.learn {
            for (tag, count) in self.learned(doc) {
                if !has(&tag.id, &outcome) {
                    outcome.proposed.push(Suggestion { tag, reason: Reason::Similar(count) });
                }
            }
        }
        outcome
    }

    /// Étiquettes des documents qui ressemblent le plus à `doc`, avec le
    /// nombre de ces documents qui les portent.
    fn learned(&self, doc: &Document) -> Vec<(Tag, usize)> {
        let target = self.vector(words(doc));
        if target.is_empty() {
            return Vec::new();
        }
        let mut neighbours: Vec<(f32, &Vec<Tag>)> = self
            .tagged
            .iter()
            .filter(|(id, _, _)| id != &doc.id)
            .filter_map(|(_, vector, tags)| {
                let (small, large) = if vector.len() < target.len() { (vector, &target) } else { (&target, vector) };
                let similarity: f32 = small.iter().filter_map(|(w, v)| large.get(w).map(|o| v * o)).sum();
                (similarity >= MIN_SIMILARITY).then_some((similarity, tags))
            })
            .collect();
        neighbours.sort_by(|a, b| b.0.total_cmp(&a.0));
        neighbours.truncate(NEIGHBOURS);
        let weight: f32 = neighbours.iter().map(|(s, _)| s).sum();
        let mut scores: Vec<(Tag, f32, usize, f32)> = Vec::new();
        for (similarity, tags) in &neighbours {
            for tag in tags.iter() {
                match scores.iter_mut().find(|(t, ..)| t.id == tag.id) {
                    Some((_, score, count, best)) => {
                        *score += similarity;
                        *count += 1;
                        *best = best.max(*similarity);
                    }
                    None => scores.push((tag.clone(), *similarity, 1, *similarity)),
                }
            }
        }
        // Une étiquette est proposée si elle domine parmi les voisins, et si
        // elle est portée par deux d'entre eux ou par un document très proche.
        scores.retain(|(_, score, count, best)| *score >= 0.4 * weight && (*count >= 2 || *best >= 0.35));
        scores.sort_by(|a, b| b.1.total_cmp(&a.1));
        scores.truncate(MAX_LEARNED);
        scores.into_iter().map(|(tag, _, count, _)| (tag, count)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Page;

    fn tag(id: &str) -> Tag {
        Tag { id: id.into(), name: id.into(), color: "6B7C93".into(), retention: Default::default() }
    }

    fn doc(id: &str, text: &str, tags: &[&str]) -> Document {
        let mut d = Document::new(id);
        d.id = id.into();
        d.pages.push(Page {
            id: format!("{id}-p"),
            image: String::new(),
            ocr: text.into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 0,
            height: 0,
        });
        d.tags = tags.iter().map(|t| tag(t)).collect();
        d
    }

    fn library() -> Vec<Document> {
        vec![
            doc("a", "Facture EDF électricité consommation kWh compteur Linky abonnement", &["energie"]),
            doc("b", "EDF facture d'électricité, consommation en kWh, relevé du compteur", &["energie"]),
            doc("c", "Avis d'impôt sur le revenu, direction générale des finances publiques", &["impots"]),
            doc("d", "Impôt sur le revenu : avis, revenu fiscal de référence, finances publiques", &["impots"]),
            doc("e", "Ordonnance du docteur, pharmacie, remboursement sécurité sociale", &["sante"]),
            doc("f", "Recette de cuisine : tarte aux pommes", &[]),
        ]
    }

    #[test]
    fn les_documents_ressemblants_proposent_leurs_etiquettes() {
        let docs = library();
        let tags = vec![tag("energie"), tag("impots"), tag("sante")];
        let suggester = Suggester::new(&docs, &tags, &[], true);
        let new = doc("n", "Votre facture EDF : consommation électricité 450 kWh, compteur", &[]);
        let outcome = suggester.suggest(&new);
        let names: Vec<_> = outcome.proposed.iter().map(|s| s.tag.id.as_str()).collect();
        assert_eq!(names, ["energie"]);
        assert_eq!(outcome.proposed[0].reason, Reason::Similar(2));
        // Un texte sans rapport ne propose rien.
        let unrelated = doc("u", "Carte postale de vacances à la mer", &[]);
        assert!(suggester.suggest(&unrelated).proposed.is_empty());
    }

    #[test]
    fn les_regles_proposent_ou_ajoutent_sans_demander() {
        let docs = library();
        let tags = vec![tag("energie"), tag("impots"), tag("sante")];
        let mut auto = Rule::new("impot OU \"finances publiques\"", "impots");
        auto.automatic = true;
        let rules = vec![Rule::new("edf", "energie"), auto, Rule::new("pharmacie -veterinaire", "sante")];
        let suggester = Suggester::new(&docs, &tags, &rules, false);
        let new = doc("n", "EDF : échéancier. Direction des Finances Publiques", &[]);
        let outcome = suggester.suggest(&new);
        assert_eq!(outcome.proposed.len(), 1);
        assert_eq!(outcome.proposed[0].tag.id, "energie");
        assert_eq!(outcome.proposed[0].reason, Reason::Rule("edf".into()));
        assert_eq!(outcome.automatic.len(), 1);
        assert_eq!(outcome.automatic[0].tag.id, "impots");
        // Étiquette déjà posée : rien à proposer ; exclusion respectée.
        let tagged = doc("t", "Facture EDF", &["energie"]);
        assert!(suggester.suggest(&tagged).proposed.is_empty());
        let vet = doc("v", "Pharmacie vétérinaire", &[]);
        assert!(suggester.suggest(&vet).proposed.is_empty());
        assert!(rule_matches(&rules[2], &doc("p", "Pharmacie du centre", &[])));
    }
}
