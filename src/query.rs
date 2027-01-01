//! Recherche avancée : mots, "expressions exactes", #étiquettes, -exclusions,
//! opérateurs ET / OU et parenthèses.
//!
//! - `contrat emploi` : les deux mots (ET implicite, comme avant) ;
//! - `contrat OU emploi` : l'un ou l'autre (`OU`, `OR` ou `|`) ;
//! - `"mode d'emploi"` : l'expression exacte ;
//! - `#justin3d` ou `#"Justin 3D"` : étiquette (espaces, majuscules ignorés) ;
//! - `-brouillon`, `-#archive` : exclusion ;
//! - `#justin3d (contrat OU emploi)` : parenthèses pour grouper ;
//! - `@maison` ou `@"Mes impôts"` : collection (comme les étiquettes).
use crate::model::{Collection, Document, Tag};
use chrono::NaiveDate;
use std::cell::OnceCell;

/// Préfixes d'une période dans la barre de recherche (`date:2024`), dans les
/// langues de Papier.
const PERIOD_PREFIXES: [&str; 4] = ["date:", "datum:", "fecha:", "data:"];

/// Préfixes d'une recherche par échéance (`échéance:2027`), sans accents.
const DEADLINE_PREFIXES: [&str; 5] = ["echeance:", "deadline:", "frist:", "vencimiento:", "scadenza:"];

/// `échéance:2027` → Some(Some(période)) ; `échéance:` seul → Some(None).
fn deadline_token(word: &str) -> Option<Option<(NaiveDate, NaiveDate)>> {
    let folded = fold(&word.to_lowercase());
    let rest = DEADLINE_PREFIXES.iter().find_map(|p| folded.strip_prefix(p))?;
    if rest.is_empty() {
        return Some(None);
    }
    crate::dates::parse_period(rest).map(Some)
}

/// Mots de la recherche « peut être jeté » (`à-jeter:`), sans accents.
const DISCARD_WORDS: [&str; 6] = ["a-jeter:", "jeter:", "discard:", "wegwerfen:", "desechar:", "scartare:"];

fn discard_token(word: &str) -> bool {
    let folded = fold(&word.to_lowercase());
    DISCARD_WORDS.contains(&folded.as_str())
}

/// Préfixes d'une recherche par émetteur (`émetteur:edf`), sans accents.
const ISSUER_PREFIXES: [&str; 5] = ["emetteur:", "issuer:", "aussteller:", "emisor:", "emittente:"];

/// Préfixes d'une recherche par montant (`montant>100`), sans accents.
const AMOUNT_WORDS: [&str; 5] = ["montant", "amount", "betrag", "importe", "importo"];

/// Comparaison d'un montant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AmountTest {
    /// `montant:` seul : un montant est saisi.
    Any,
    /// `montant:84,20` (au centime près).
    Equal(i64),
    Above(i64),
    Below(i64),
    /// `montant:50..100` (bornes incluses).
    Between(i64, i64),
}

impl AmountTest {
    fn accepts(self, cents: i64) -> bool {
        match self {
            AmountTest::Any => true,
            AmountTest::Equal(value) => cents == value,
            AmountTest::Above(value) => cents > value,
            AmountTest::Below(value) => cents < value,
            AmountTest::Between(low, high) => low <= cents && cents <= high,
        }
    }
}

/// `émetteur:edf` → Some(« edf ») ; `émetteur:` seul → Some(« »).
fn issuer_prefix(word: &str) -> Option<String> {
    let folded = fold(&word.to_lowercase());
    let prefix = ISSUER_PREFIXES.iter().find(|p| folded.starts_with(*p))?;
    // Le reste garde l'écriture tapée (« é » et « e » comptent pour un caractère).
    Some(word.chars().skip(prefix.chars().count()).collect::<String>())
}

/// `montant>100`, `montant<50`, `montant:84,20`, `montant:50..100`, `montant:`.
fn amount_token(word: &str) -> Option<AmountTest> {
    let folded = fold(&word.to_lowercase());
    let word_len = AMOUNT_WORDS.iter().find(|w| folded.starts_with(*w))?.len();
    let rest = &folded[word_len..];
    let (op, value) = if let Some(v) = rest.strip_prefix(">=") {
        ('>', v)
    } else if let Some(v) = rest.strip_prefix("<=") {
        ('<', v)
    } else if let Some(v) = rest.strip_prefix('>') {
        ('>', v)
    } else if let Some(v) = rest.strip_prefix('<') {
        ('<', v)
    } else if let Some(v) = rest.strip_prefix(':').or_else(|| rest.strip_prefix('=')) {
        (':', v)
    } else {
        return None;
    };
    if value.is_empty() {
        return (op == ':').then_some(AmountTest::Any);
    }
    let parse = crate::amounts::parse_amount;
    match op {
        '>' => parse(value).map(|v| AmountTest::Above(if rest.starts_with(">=") { v - 1 } else { v })),
        '<' => parse(value).map(|v| AmountTest::Below(if rest.starts_with("<=") { v + 1 } else { v })),
        _ => match value.split_once("..") {
            Some((low, high)) => Some(AmountTest::Between(parse(low).unwrap_or(0), parse(high).unwrap_or(i64::MAX))),
            None => parse(value).map(AmountTest::Equal),
        },
    }
}

fn period_token(word: &str) -> Option<(NaiveDate, NaiveDate)> {
    let lower = word.to_lowercase();
    let rest = PERIOD_PREFIXES.iter().find_map(|p| lower.strip_prefix(p))?;
    crate::dates::parse_period(rest)
}

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    Text(String),
    Tag(String),
    Collection(String),
    /// `date:2024`, `date:2023..2024-06` : date du document dans la période (bornes incluses).
    Period(NaiveDate, NaiveDate),
    /// `échéance:2027` : échéance dans la période ; `échéance:` seul : une échéance.
    Deadline(Option<(NaiveDate, NaiveDate)>),
    /// `à-jeter:` : durée de conservation dépassée (voir `retention`).
    Discard,
    /// `émetteur:edf` (une partie du nom suffit) ; `émetteur:` seul : un émetteur.
    Issuer(String),
    /// `montant>100`, `montant:84,20`…
    Amount(AmountTest),
    Not(Box<Node>),
    And(Vec<Node>),
    Or(Vec<Node>),
}

#[derive(Clone, Debug, PartialEq)]
enum Token {
    Text(String),
    Tag(String),
    Collection(String),
    Period(NaiveDate, NaiveDate),
    Deadline(Option<(NaiveDate, NaiveDate)>),
    Discard,
    Issuer(String),
    Amount(AmountTest),
    Not,
    Or,
    And,
    Open,
    Close,
}

/// Lettre sans son accent (« é » → « e », « œ » → « oe », « ß » → « ss »),
/// pour les langues de Papier. Attend une lettre déjà en minuscule.
fn push_folded(out: &mut String, c: char) {
    let plain = match c {
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'æ' => "ae",
        'ç' | 'ć' | 'č' => "c",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ė' | 'ę' | 'ě' => "e",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'ñ' | 'ń' | 'ň' => "n",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'œ' => "oe",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ů' => "u",
        'ý' | 'ÿ' => "y",
        'ß' => "ss",
        'š' | 'ś' => "s",
        'ž' | 'ź' | 'ż' => "z",
        _ => {
            out.push(c);
            return;
        }
    };
    out.push_str(plain);
}

/// Texte sans accents (déjà en minuscules).
fn fold(lower: &str) -> String {
    let mut out = String::with_capacity(lower.len());
    for c in lower.chars() {
        push_folded(&mut out, c);
    }
    out
}

/// Minuscules, accents ignorés (l'OCR les perd souvent, et on ne les tape pas
/// toujours), apostrophes typographiques unifiées, espaces regroupés.
pub fn normalize(text: &str) -> String {
    let lower = fold(&text.to_lowercase()).replace(['’', '‘', '`'], "'");
    lower.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Nom d'étiquette comparable : minuscules, sans accents, espaces ni ponctuation.
pub fn tag_key(name: &str) -> String {
    fold(&name.to_lowercase()).chars().filter(|c| c.is_alphanumeric()).collect()
}

fn is_quote(c: char) -> bool {
    matches!(c, '"' | '“' | '”' | '«' | '»')
}

fn tokens(input: &str) -> Vec<Token> {
    let chars: Vec<char> = input.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    let read_quoted = |i: &mut usize| {
        *i += 1; // guillemet ouvrant
        let start = *i;
        while *i < chars.len() && !is_quote(chars[*i]) {
            *i += 1;
        }
        let text: String = chars[start..*i].iter().collect();
        *i += 1; // guillemet fermant (ou fin)
        text
    };
    let read_word = |i: &mut usize| {
        let start = *i;
        while *i < chars.len() && !chars[*i].is_whitespace() && !matches!(chars[*i], '(' | ')') && !is_quote(chars[*i]) {
            *i += 1;
        }
        chars[start..*i].iter().collect::<String>()
    };
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '(' {
            out.push(Token::Open);
            i += 1;
        } else if c == ')' {
            out.push(Token::Close);
            i += 1;
        } else if c == '|' {
            out.push(Token::Or);
            i += 1;
        } else if c == '-' && i + 1 < chars.len() && !chars[i + 1].is_whitespace() && (i == 0 || chars[i - 1].is_whitespace() || chars[i - 1] == '(') {
            out.push(Token::Not);
            i += 1;
        } else if c == '#' {
            i += 1;
            let name = if i < chars.len() && is_quote(chars[i]) { read_quoted(&mut i) } else { read_word(&mut i) };
            if !tag_key(&name).is_empty() {
                out.push(Token::Tag(name));
            }
        } else if c == '@' {
            i += 1;
            let name = if i < chars.len() && is_quote(chars[i]) { read_quoted(&mut i) } else { read_word(&mut i) };
            if !tag_key(&name).is_empty() {
                out.push(Token::Collection(name));
            }
        } else if is_quote(c) {
            let text = read_quoted(&mut i);
            if !normalize(&text).is_empty() {
                out.push(Token::Text(text));
            }
        } else {
            let word = read_word(&mut i);
            if let Some(mut name) = issuer_prefix(&word) {
                // « émetteur:"Cuisines Dupont" » ou « émetteur: edf ».
                if name.is_empty() {
                    if i < chars.len() && is_quote(chars[i]) {
                        name = read_quoted(&mut i);
                    } else {
                        let mut j = i;
                        while j < chars.len() && chars[j].is_whitespace() {
                            j += 1;
                        }
                        if j > i && j < chars.len() && is_quote(chars[j]) {
                            i = j;
                            name = read_quoted(&mut i);
                        }
                    }
                }
                out.push(Token::Issuer(name));
                continue;
            }
            if let Some(test) = amount_token(&word) {
                out.push(Token::Amount(test));
                continue;
            }
            if discard_token(&word) {
                out.push(Token::Discard);
                continue;
            }
            if let Some(range) = deadline_token(&word) {
                // « échéance: 2027 » (espace après les deux-points).
                if range.is_none() {
                    let mut j = i;
                    while j < chars.len() && chars[j].is_whitespace() {
                        j += 1;
                    }
                    let next = read_word(&mut j);
                    if let Some(period) = crate::dates::parse_period(&next) {
                        out.push(Token::Deadline(Some(period)));
                        i = j;
                        continue;
                    }
                }
                out.push(Token::Deadline(range));
                continue;
            }
            if let Some((from, to)) = period_token(&word) {
                out.push(Token::Period(from, to));
                continue;
            }
            // « date: 2024 » (espace après les deux-points) : même sens que « date:2024 ».
            if PERIOD_PREFIXES.contains(&word.to_lowercase().as_str()) {
                let mut j = i;
                while j < chars.len() && chars[j].is_whitespace() {
                    j += 1;
                }
                let next = read_word(&mut j);
                if let Some((from, to)) = crate::dates::parse_period(&next) {
                    out.push(Token::Period(from, to));
                    i = j;
                    continue;
                }
            }
            match word.to_uppercase().as_str() {
                "OU" | "OR" => out.push(Token::Or),
                "ET" | "AND" => out.push(Token::And),
                _ if !word.is_empty() => out.push(Token::Text(word)),
                _ => i += 1,
            }
        }
    }
    out
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }
    // expr := and (OU and)*
    fn expr(&mut self) -> Option<Node> {
        let mut parts = Vec::new();
        parts.extend(self.and());
        while self.peek() == Some(&Token::Or) {
            self.pos += 1;
            parts.extend(self.and());
        }
        match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ => Some(Node::Or(parts)),
        }
    }
    // and := unary ((ET)? unary)*
    fn and(&mut self) -> Option<Node> {
        let mut parts = Vec::new();
        loop {
            match self.peek() {
                None | Some(Token::Or) | Some(Token::Close) => break,
                Some(Token::And) => self.pos += 1,
                _ => parts.extend(self.unary()),
            }
        }
        match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ => Some(Node::And(parts)),
        }
    }
    fn unary(&mut self) -> Option<Node> {
        match self.peek()?.clone() {
            Token::Not => {
                self.pos += 1;
                self.unary().map(|node| Node::Not(Box::new(node)))
            }
            Token::Open => {
                self.pos += 1;
                let inner = self.expr();
                if self.peek() == Some(&Token::Close) {
                    self.pos += 1;
                }
                inner
            }
            Token::Text(text) => {
                self.pos += 1;
                Some(Node::Text(text))
            }
            Token::Tag(name) => {
                self.pos += 1;
                Some(Node::Tag(name))
            }
            Token::Collection(name) => {
                self.pos += 1;
                Some(Node::Collection(name))
            }
            Token::Period(from, to) => {
                self.pos += 1;
                Some(Node::Period(from, to))
            }
            Token::Deadline(range) => {
                self.pos += 1;
                Some(Node::Deadline(range))
            }
            Token::Discard => {
                self.pos += 1;
                Some(Node::Discard)
            }
            Token::Issuer(name) => {
                self.pos += 1;
                Some(Node::Issuer(name))
            }
            Token::Amount(test) => {
                self.pos += 1;
                Some(Node::Amount(test))
            }
            Token::Close | Token::Or | Token::And => {
                self.pos += 1;
                None
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Query {
    pub root: Option<Node>,
}

pub fn parse(input: &str) -> Query {
    let mut parser = Parser { tokens: tokens(input), pos: 0 };
    let mut parts = Vec::new();
    while parser.pos < parser.tokens.len() {
        // Une parenthèse fermante en trop ne doit pas arrêter la lecture.
        match parser.expr() {
            Some(node) => parts.push(node),
            None => parser.pos += 1,
        }
    }
    Query {
        root: match parts.len() {
            0 => None,
            1 => parts.pop(),
            _ => Some(Node::And(parts)),
        },
    }
}

/// Texte d'un document tel que la recherche le voit : un mot tapé sans `#` ni
/// `@` trouve aussi les étiquettes et les collections. Leurs noms y sont tels
/// quels et collés (`justin3d` trouve « Justin 3D »).
pub fn document_text(doc: &Document) -> String {
    let mut text = format!("{}\n{}\n{}", doc.title, doc.expense.issuer, doc.ocr_text());
    let names = doc.tags.iter().map(|t| &t.name).chain(doc.collections.iter().map(|c| &c.name));
    for name in names {
        text.push('\n');
        text.push_str(name);
        text.push('\n');
        text.push_str(&tag_key(name));
    }
    normalize(&text)
}

/// Étiquette ou collection dont le nom est tapé comme un simple mot.
#[derive(Clone, Debug, PartialEq)]
pub struct Recognized {
    /// Place des mots dans la recherche (octets), sans le `-` d'une exclusion.
    pub range: std::ops::Range<usize>,
    pub name: String,
    pub collection: bool,
}

impl Recognized {
    /// La recherche où ces mots deviennent `#étiquette` ou `@collection`.
    pub fn apply(&self, input: &str) -> String {
        let token = if self.collection { collection_token(&self.name) } else { tag_token(&self.name) };
        format!("{}{token}{}", &input[..self.range.start], &input[self.range.end..])
    }
}

/// Mots simples et "expressions" de la recherche, avec leur place : ni
/// `#étiquette`, ni `@collection`, ni opérateur, ni `date:…`. Le booléen dit si
/// le mot suit directement le précédent (un nom composé peut les réunir).
fn plain_words(input: &str) -> Vec<(std::ops::Range<usize>, bool)> {
    let chars: Vec<(usize, char)> = input.char_indices().collect();
    let at = |i: usize| chars.get(i).map_or(input.len(), |(pos, _)| *pos);
    let mut out = Vec::new();
    let mut follows = false;
    let mut after_prefix = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i].1;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        if matches!(c, '(' | ')' | '|') {
            follows = false;
            i += 1;
            continue;
        }
        let mut start = i;
        let excluded = c == '-' && chars.get(i + 1).is_some_and(|(_, next)| !next.is_whitespace());
        if excluded {
            start += 1;
            i += 1;
        }
        // Jusqu'au prochain espace ; un texte entre guillemets compte d'un bloc.
        let mut quoted = false;
        while i < chars.len() {
            let c = chars[i].1;
            if is_quote(c) {
                quoted = !quoted;
            } else if !quoted && (c.is_whitespace() || matches!(c, '(' | ')')) {
                break;
            }
            i += 1;
        }
        let range = at(start)..at(i);
        let prefix = input[range.clone()].ends_with(':');
        let plain = match tokens(&input[range.clone()]).as_slice() {
            // « et » peut être dans un nom (« Eau et gaz ») ; `date: 2024` n'est pas un mot.
            [Token::Text(_) | Token::And] => !after_prefix && !prefix,
            _ => false,
        };
        if plain {
            out.push((range, follows && !excluded));
        }
        // Après une exclusion, le mot suivant n'est plus exclu : ne pas les réunir.
        follows = plain && !excluded;
        after_prefix = prefix;
    }
    out
}

/// Étiquettes et collections tapées comme de simples mots : le nom entier,
/// sans tenir compte des accents, des majuscules, des espaces ni d'un « s »
/// final (`facture` reconnaît « Factures », `mes impots` « Mes impôts »).
pub fn recognized(input: &str, tags: &[Tag], collections: &[Collection]) -> Vec<Recognized> {
    let key = |name: &str| {
        let key = tag_key(name);
        match key.strip_suffix('s') {
            Some(short) if short.chars().count() >= 3 => short.to_string(),
            _ => key,
        }
    };
    let words = plain_words(input);
    if words.is_empty() {
        return Vec::new();
    }
    let names: Vec<(String, &str, bool)> = tags
        .iter()
        .map(|t| (key(&t.name), t.name.as_str(), false))
        .chain(collections.iter().map(|c| (key(&c.name), c.name.as_str(), true)))
        .filter(|(key, ..)| !key.is_empty())
        .collect();
    let mut out = Vec::new();
    let mut first = 0;
    while first < words.len() {
        let mut last = first;
        while last + 1 < words.len() && words[last + 1].1 {
            last += 1;
        }
        // Le nom le plus long d'abord : « Mes impôts » avant « Impôts ».
        let mut next = first + 1;
        for end in (first..=last).rev() {
            let range = words[first].0.start..words[end].0.end;
            let typed = key(&input[range.clone()]);
            let before = out.len();
            out.extend(names.iter().filter(|(key, ..)| *key == typed).map(|(_, name, collection)| Recognized {
                range: range.clone(),
                name: name.to_string(),
                collection: *collection,
            }));
            if out.len() > before {
                next = end + 1;
                break;
            }
        }
        first = next;
    }
    out
}

fn tag_matches(tags: &[Tag], name: &str) -> bool {
    let key = tag_key(name);
    tags.iter().any(|tag| tag_key(&tag.name).contains(&key))
}

/// Même règle que pour les étiquettes : majuscules, espaces et ponctuation
/// ignorés, une partie du nom suffit (`@impôt` trouve « Impôts 2025 »).
fn collection_matches(collections: &[Collection], name: &str) -> bool {
    let key = tag_key(name);
    collections.iter().any(|c| tag_key(&c.name).contains(&key))
}

impl Node {
    /// `date` : date de référence du document, calculée seulement si la
    /// recherche contient une période.
    fn eval(&self, text: &str, doc: &Document, date: &OnceCell<NaiveDate>) -> bool {
        match self {
            Node::Text(word) => text.contains(&normalize(word)),
            Node::Tag(name) => tag_matches(&doc.tags, name),
            Node::Collection(name) => collection_matches(&doc.collections, name),
            Node::Period(from, to) => {
                let date = *date.get_or_init(|| doc.reference_date());
                *from <= date && date <= *to
            }
            Node::Deadline(range) => match (doc.deadline.date, range) {
                (Some(deadline), Some((from, to))) => *from <= deadline && deadline <= *to,
                (Some(_), None) => true,
                (None, _) => false,
            },
            Node::Discard => {
                let today = chrono::Local::now().date_naive();
                crate::retention::discardable(doc, today, || *date.get_or_init(|| doc.reference_date())).is_some()
            }
            Node::Issuer(name) => {
                let issuer = tag_key(&doc.expense.issuer);
                !issuer.is_empty() && issuer.contains(&tag_key(name))
            }
            Node::Amount(test) => doc.expense.amount.is_some_and(|cents| test.accepts(cents)),
            Node::Not(inner) => !inner.eval(text, doc, date),
            Node::And(parts) => parts.iter().all(|p| p.eval(text, doc, date)),
            Node::Or(parts) => parts.iter().any(|p| p.eval(text, doc, date)),
        }
    }

    fn positive_terms(&self, out: &mut Vec<String>) {
        match self {
            Node::Text(text) => out.extend(normalize(text).split(' ').filter(|w| !w.is_empty()).map(str::to_string)),
            Node::And(parts) | Node::Or(parts) => parts.iter().for_each(|p| p.positive_terms(out)),
            Node::Tag(_) | Node::Collection(_) | Node::Period(..) | Node::Deadline(_) | Node::Discard | Node::Issuer(_) | Node::Amount(_) | Node::Not(_) => {}
        }
    }
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.root.is_none()
    }

    /// La recherche contient une période (`date:…`).
    pub fn has_period(&self) -> bool {
        fn walk(node: &Node) -> bool {
            match node {
                Node::Period(..) => true,
                Node::Not(inner) => walk(inner),
                Node::And(parts) | Node::Or(parts) => parts.iter().any(walk),
                _ => false,
            }
        }
        self.root.as_ref().is_some_and(walk)
    }

    /// La recherche porte sur les échéances (`échéance:…`).
    pub fn has_deadline(&self) -> bool {
        fn walk(node: &Node) -> bool {
            match node {
                Node::Deadline(_) => true,
                Node::Not(_) => false,
                Node::And(parts) | Node::Or(parts) => parts.iter().any(walk),
                _ => false,
            }
        }
        self.root.as_ref().is_some_and(walk)
    }

    pub fn matches(&self, doc: &Document) -> bool {
        self.matches_text(doc, &document_text(doc))
    }

    /// Comme `matches`, avec le texte déjà préparé par `document_text`.
    pub fn matches_text(&self, doc: &Document, text: &str) -> bool {
        self.matches_prepared(doc, text, &OnceCell::new())
    }

    /// Comme `matches_text`, avec la date de référence gardée en cache.
    fn matches_prepared(&self, doc: &Document, text: &str, date: &OnceCell<NaiveDate>) -> bool {
        self.root.as_ref().is_none_or(|node| node.eval(text, doc, date))
    }

    /// Mots à encadrer sur les pages : mots et expressions cherchés, sans les
    /// étiquettes ni les exclusions.
    pub fn highlight_terms(&self) -> Vec<String> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            root.positive_terms(&mut out);
        }
        out.sort();
        out.dedup();
        out
    }
}

/// Étiquette écrite pour la barre de recherche (`#nom` ou `#"nom composé"`).
pub fn tag_token(name: &str) -> String {
    if name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') && !name.starts_with('-') {
        format!("#{name}")
    } else {
        format!("#\"{}\"", name.replace('"', ""))
    }
}

/// Collection écrite pour la barre de recherche (`@nom` ou `@"nom composé"`).
pub fn collection_token(name: &str) -> String {
    format!("@{}", &tag_token(name)[1..])
}

/// Mots d'un champ du formulaire, avec leur exclusion : `-brouillon` → (`brouillon`, exclu).
/// Les mots gardent l'écriture de la barre (`"mode d'emploi"`, `#étiquette`).
pub fn form_terms(input: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut excluded = false;
    for token in tokens(input) {
        let term = match token {
            Token::Not => {
                excluded = true;
                continue;
            }
            Token::Text(text) if text.contains(' ') => format!("\"{text}\""),
            Token::Text(text) => text,
            Token::Tag(name) => tag_token(&name),
            Token::Collection(name) => collection_token(&name),
            _ => {
                excluded = false;
                continue;
            }
        };
        out.push((term, excluded));
        excluded = false;
    }
    out
}

/// Ce que la fenêtre « Recherche avancée » sait montrer d'une recherche.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Form {
    /// (nom, exclue).
    pub tags: Vec<(String, bool)>,
    /// (mot écrit comme dans la barre, exclu).
    pub words: Vec<(String, bool)>,
    /// Émetteur (vide : tous).
    pub issuer: String,
    /// Montant « de … à … », bornes incluses, en centimes.
    pub amount: (Option<i64>, Option<i64>),
}

/// Émetteur et montant écrits comme dans la barre, dans la langue de Papier :
/// `émetteur:"Cuisines Dupont" montant:50,00..100,00`. `None` si rien n'est choisi.
pub fn expense_text(issuer: &str, amount: (Option<i64>, Option<i64>)) -> Option<String> {
    let mut parts = Vec::new();
    let issuer = issuer.trim().replace(is_quote, "");
    if !issuer.is_empty() {
        let plain = issuer.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_');
        parts.push(if plain { format!("{}{issuer}", crate::t!("issuer:")) } else { format!("{}\"{issuer}\"", crate::t!("issuer:")) });
    }
    let decimal = if crate::i18n::current() == crate::i18n::Lang::En { '.' } else { ',' };
    // « 50 » plutôt que « 50,00 ».
    let write = |cents: i64| {
        let text = crate::amounts::plain_amount(cents, decimal);
        text.strip_suffix(&format!("{decimal}00")).map(str::to_string).unwrap_or(text)
    };
    let word = crate::t!("amount");
    match amount {
        (Some(low), Some(high)) if low == high => parts.push(format!("{word}:{}", write(low))),
        (Some(low), Some(high)) => parts.push(format!("{word}:{}..{}", write(low.min(high)), write(low.max(high)))),
        (Some(low), None) => parts.push(format!("{word}>={}", write(low))),
        (None, Some(high)) => parts.push(format!("{word}<={}", write(high))),
        (None, None) => {}
    }
    (!parts.is_empty()).then(|| parts.join(" "))
}

/// Inverse de [`compose`] et de [`expense_text`] : la recherche de la barre en
/// étiquettes, mots, émetteur et montant, pour la reprendre dans la recherche
/// avancée. `None` si elle utilise ce que la fenêtre ne sait pas montrer (OU,
/// parenthèses, collection, période, échéance…).
pub fn decompose(input: &str) -> Option<Form> {
    let mut form = Form::default();
    let Form { tags, words, issuer, amount } = &mut form;
    let mut excluded = false;
    for token in tokens(input) {
        match token {
            Token::Not => {
                excluded = !excluded;
                continue;
            }
            Token::And => continue,
            Token::Tag(name) => tags.push((name, excluded)),
            Token::Text(text) if text.contains(' ') => words.push((format!("\"{text}\""), excluded)),
            Token::Text(text) => words.push((text, excluded)),
            Token::Issuer(name) if !excluded && issuer.is_empty() && !name.trim().is_empty() => *issuer = name,
            Token::Amount(test) if !excluded && *amount == (None, None) => {
                *amount = match test {
                    AmountTest::Any => return None,
                    AmountTest::Equal(value) => (Some(value), Some(value)),
                    AmountTest::Above(value) => (Some(value + 1), None),
                    AmountTest::Below(value) => (None, Some(value - 1)),
                    AmountTest::Between(low, i64::MAX) => (Some(low), None),
                    AmountTest::Between(low, high) => (Some(low), Some(high)),
                }
            }
            _ => return None,
        }
        excluded = false;
    }
    Some(form)
}

/// Période du champ « Date » (« du 2023 au 2024-06 ») écrite comme dans la barre.
/// « Du » seul : cette période-là ; « Au » seul : jusqu'à cette date ;
/// `None` si les deux champs sont vides ou la période illisible.
pub fn period_text(from: &str, to: &str) -> Option<String> {
    let (from, to) = (from.trim(), to.trim());
    let text = match (from.is_empty(), to.is_empty()) {
        (true, true) => return None,
        // « Du » seul : cette période-là (2023 → toute l'année 2023).
        (false, true) => from.to_string(),
        _ if from == to => from.to_string(),
        _ => format!("{from}..{to}"),
    };
    crate::dates::parse_period(&text).map(|_| format!("date:{}", text.replace(' ', "")))
}

/// Recherche composée par le formulaire « Recherche avancée » : tout ce qui
/// est choisi doit y être (ET), tout ce qui est exclu ne doit pas y être.
/// `tags` et `words` : (nom ou mot, exclu).
pub fn compose(tags: &[(String, bool)], words: &[(String, bool)]) -> String {
    let with = tags.iter().filter(|(_, ex)| !ex).map(|(t, _)| tag_token(t));
    let with_words = words.iter().filter(|(_, ex)| !ex).map(|(w, _)| w.clone());
    let without = tags.iter().filter(|(_, ex)| *ex).map(|(t, _)| format!("-{}", tag_token(t)));
    let without_words = words.iter().filter(|(_, ex)| *ex).map(|(w, _)| format!("-{w}"));
    with.chain(with_words).chain(without).chain(without_words).collect::<Vec<_>>().join(" ")
}

/// Filtre de la liste des documents, gardé d'une image à l'autre.
///
/// L'interface est redessinée à chaque mouvement de souris : sans cache, il
/// faudrait à chaque fois relire la recherche et reconstruire le texte de tous
/// les documents (avec tout l'OCR). Ici, le texte de chaque document n'est
/// recalculé que si le document change, et le résultat seulement si la
/// recherche, les filtres ou un document changent.
///
/// Plusieurs résultats sont gardés à la fois (liste, compteurs des étiquettes
/// et des collections), avec un seul exemplaire du texte des documents.
#[derive(Default)]
pub struct FilterCache {
    texts: std::collections::HashMap<String, (u64, String, OnceCell<NaiveDate>)>,
    /// Derniers résultats demandés : (clé, positions), le plus récent en dernier.
    results: Vec<(u64, Vec<usize>)>,
}

/// Documents montrés dans la liste, en plus de la recherche et des filtres.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ListView {
    #[default]
    All,
    /// « À classer » : ni étiquette ni collection.
    Unfiled,
    /// « Échéances » : documents qui ont une échéance, de la plus proche à la plus lointaine.
    Deadlines,
}

/// La liste est triée par échéance (vue « Échéances » ou recherche `échéance:`).
pub fn sorted_by_deadline(search: &str, view: ListView) -> bool {
    view == ListView::Deadlines || parse(search).has_deadline()
}

/// Document « à classer » : ni étiquette ni collection.
pub fn is_unfiled(doc: &Document) -> bool {
    doc.tags.is_empty() && doc.collections.is_empty()
}

/// Nombre de résultats différents gardés par `FilterCache`.
const KEPT_RESULTS: usize = 12;

/// Empreinte de ce que la recherche lit dans un document. Pour l'OCR, la
/// longueur et l'adresse du texte suffisent (pas de lecture du texte entier).
fn signature(doc: &Document) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    doc.id.hash(&mut h);
    doc.title.hash(&mut h);
    doc.date_choice.hash(&mut h);
    doc.deadline.hash(&mut h);
    doc.created_at.hash(&mut h);
    doc.retention_keep.hash(&mut h);
    doc.expense.hash(&mut h);
    for tag in &doc.tags {
        tag.id.hash(&mut h);
        tag.name.hash(&mut h);
        tag.retention.hash(&mut h);
    }
    for collection in &doc.collections {
        collection.id.hash(&mut h);
        collection.name.hash(&mut h);
    }
    for page in &doc.pages {
        page.id.hash(&mut h);
        page.ocr.len().hash(&mut h);
        (page.ocr.as_ptr() as usize).hash(&mut h);
    }
    h.finish()
}

impl FilterCache {
    /// Date de référence d'un document (`Document::reference_date`), gardée
    /// en cache avec son texte.
    pub fn reference_date(&self, doc: &Document) -> NaiveDate {
        match self.texts.get(&doc.id) {
            Some((sig, _, date)) if *sig == signature(doc) => *date.get_or_init(|| doc.reference_date()),
            _ => doc.reference_date(),
        }
    }

    /// Positions dans `docs` des documents retenus, dans l'ordre de `docs`.
    pub fn filter(
        &mut self,
        docs: &[Document],
        search: &str,
        tag: Option<&str>,
        collection: Option<&str>,
        view: ListView,
    ) -> &[usize] {
        use std::hash::{Hash, Hasher};
        let signatures: Vec<u64> = docs.iter().map(signature).collect();
        let mut h = std::collections::hash_map::DefaultHasher::new();
        search.hash(&mut h);
        tag.hash(&mut h);
        collection.hash(&mut h);
        view.hash(&mut h);
        signatures.hash(&mut h);
        let key = h.finish();
        if let Some(found) = self.results.iter().position(|(k, _)| *k == key) {
            let entry = self.results.remove(found);
            self.results.push(entry);
            return &self.results.last().expect("résultat").1;
        }
        let query = parse(search);
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for (i, (doc, &sig)) in docs.iter().zip(&signatures).enumerate() {
            seen.insert(doc.id.as_str());
            let keep = match view {
                    ListView::All => true,
                    ListView::Unfiled => is_unfiled(doc),
                    ListView::Deadlines => doc.deadline.date.is_some(),
                }
                && tag.is_none_or(|id| doc.tags.iter().any(|t| t.id == id))
                && collection.is_none_or(|id| doc.collections.iter().any(|c| c.id == id))
                && (query.is_empty() || {
                    let entry = self.texts.entry(doc.id.clone()).or_insert((!sig, String::new(), OnceCell::new()));
                    if entry.0 != sig {
                        *entry = (sig, document_text(doc), OnceCell::new());
                    }
                    query.matches_prepared(doc, &entry.1, &entry.2)
                });
            if keep {
                result.push(i);
            }
        }
        self.texts.retain(|id, _| seen.contains(id.as_str()));
        // Recherche par période : du document le plus récent au plus ancien,
        // d'après la date du document (celle que l'on filtre et qu'affiche la carte).
        if view == ListView::Deadlines || query.has_deadline() {
            // Échéances : de la plus proche (ou la plus dépassée) à la plus lointaine.
            result.sort_by_key(|&i| docs[i].deadline.date.unwrap_or(NaiveDate::MAX));
        } else if query.has_period() {
            let mut dated: Vec<(NaiveDate, usize)> = result.iter().map(|&i| (self.reference_date(&docs[i]), i)).collect();
            dated.sort_by(|a, b| b.0.cmp(&a.0));
            result = dated.into_iter().map(|(_, i)| i).collect();
        }
        if self.results.len() >= KEPT_RESULTS {
            self.results.remove(0);
        }
        self.results.push((key, result));
        &self.results.last().expect("résultat").1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Document, Page, Tag};

    fn doc(text: &str, tags: &[&str]) -> Document {
        let mut doc = Document::new("Titre");
        doc.pages.push(Page {
            id: "p".into(),
            image: "x.png".into(),
            ocr: text.into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 1,
            height: 1,
        });
        doc.tags = tags.iter().map(|n| Tag { id: n.to_string(), name: n.to_string(), color: "#000".into(), retention: Default::default() }).collect();
        doc
    }

    #[test]
    fn emetteur_et_montant() {
        let mut d = doc("Facture", &[]);
        d.expense = crate::amounts::Expense { issuer: "Cuisines Dupont".into(), amount: Some(8420), proposal_dismissed: false };
        assert!(parse("émetteur:dupont").matches(&d));
        assert!(parse("emetteur:\"cuisines dupont\"").matches(&d));
        assert!(parse("émetteur: \"Cuisines Dupont\"").matches(&d));
        assert!(parse("issuer:").matches(&d));
        assert!(!parse("émetteur:edf").matches(&d));
        assert!(parse("dupont").matches(&d), "l'émetteur est aussi cherché comme un mot");
        assert!(parse("montant>84").matches(&d));
        assert!(!parse("montant>100").matches(&d));
        assert!(parse("montant<100 montant>=84,20").matches(&d));
        assert!(parse("montant:84,20").matches(&d));
        assert!(parse("amount:50..100").matches(&d));
        assert!(parse("montant:").matches(&d));
        assert!(!parse("-montant:").matches(&d));
        let empty = doc("Autre", &[]);
        assert!(!parse("montant:").matches(&empty));
        assert!(!parse("émetteur:").matches(&empty));
        assert!(parse("montant").matches(&doc("Montant", &[])), "le mot seul reste un mot");
    }

    fn collection(name: &str) -> Collection {
        Collection { id: name.into(), name: name.into(), color: "#000".into() }
    }

    #[test]
    fn un_mot_trouve_aussi_les_collections_et_etiquettes() {
        let mut d = doc("facture edf", &["Justin 3D"]);
        d.collections = vec![collection("Mes impôts")];
        for search in ["impots", "mes impôts", "\"mes impots\"", "mesimpots", "justin3d", "justin 3d edf"] {
            assert!(parse(search).matches(&d), "{search}");
        }
        assert!(!parse("-impots").matches(&d));
        assert!(!parse("maison").matches(&d));
    }

    #[test]
    fn noms_reconnus_dans_la_recherche() {
        let d = doc("", &["Factures", "Impôts", "EDF", "2024", "Eau et gaz"]);
        let collections = [collection("Mes impôts"), collection("Maison"), collection("edf")];
        let find = |input: &str| -> Vec<String> {
            recognized(input, &d.tags, &collections).iter().map(|r| r.apply(input)).collect()
        };
        assert_eq!(find("facture 2023"), ["#Factures 2023"]);
        assert_eq!(find("eau et gaz"), ["#\"Eau et gaz\""]);
        assert!(find("date: 2024").is_empty());
        assert_eq!(find("eau mes impots OU gaz"), ["eau @\"Mes impôts\" OU gaz"]);
        assert_eq!(find("été impots"), ["été #Impôts"]);
        assert_eq!(find("\"mes impôts\""), ["@\"Mes impôts\""]);
        assert_eq!(find("(maison OU eau) -facture"), ["(@Maison OU eau) -facture", "(maison OU eau) -#Factures"]);
        assert_eq!(find("-mes impots"), ["-mes #Impôts"], "l'exclusion ne porte que sur « mes »");
        assert_eq!(find("mes OU impots"), ["mes OU #Impôts"]);
        assert_eq!(find("edf"), ["#EDF", "@edf"], "étiquette et collection du même nom");
        for search in ["", "#factures", "@maison", "#\"mes impôts\"", "émetteur:edf", "émetteur:\"edf\"", "fact", "mais", "\"maison"] {
            let expected = usize::from(search == "\"maison");
            assert_eq!(find(search).len(), expected, "{search}");
        }
    }

    #[test]
    fn plain_words_keep_the_old_behaviour() {
        let d = doc("Contrat d'emploi signé", &[]);
        assert!(parse("contrat EMPLOI").matches(&d));
        assert!(!parse("contrat absent").matches(&d));
        assert!(parse("").matches(&d));
    }

    #[test]
    fn or_tags_phrases_and_exclusions() {
        let contract = doc("Contrat de location", &["Justin 3D"]);
        let job = doc("Mode d’emploi de la pompe", &["Justin 3D", "Manuels"]);
        let other = doc("Contrat de travail", &["Banque"]);
        let q = parse("#justin3d (contrat OU emploi)");
        assert!(q.matches(&contract) && q.matches(&job) && !q.matches(&other));
        assert!(parse("\"mode d'emploi\"").matches(&job), "apostrophe typographique");
        assert!(!parse("\"pompe de mode\"").matches(&job));
        assert!(parse("contrat -location").matches(&other));
        assert!(!parse("contrat -location").matches(&contract));
        assert!(!parse("-#manuels").matches(&job));
        assert!(parse("#\"Justin 3D\" ET #manuels").matches(&job));
        assert!(parse("location | travail").matches(&other));
    }

    #[test]
    fn hyphenated_words_are_not_exclusions() {
        let d = doc("Pompe duo-mix connect", &[]);
        assert!(parse("duo-mix").matches(&d));
        assert!(parse("pompe -absent").matches(&d));
    }

    #[test]
    fn broken_queries_do_not_hide_everything() {
        let d = doc("Contrat", &[]);
        assert!(parse("contrat )").matches(&d));
        assert!(parse("(contrat").matches(&d));
        assert!(parse("OU contrat").matches(&d));
        assert!(parse("\"contrat").matches(&d));
    }

    #[test]
    fn highlight_terms_skip_tags_and_exclusions() {
        let q = parse("#justin3d (contrat OU \"mode d'emploi\") -brouillon");
        assert_eq!(q.highlight_terms(), ["contrat", "d'emploi", "mode"]);
    }

    #[test]
    fn the_form_composes_a_readable_query() {
        let tags = vec![("Justin 3D".to_string(), false), ("Banque".to_string(), false), ("AXA".to_string(), true)];
        let words = form_terms("contrat \"mode d'emploi\" -brouillon");
        assert_eq!(words, [("contrat".to_string(), false), ("\"mode d'emploi\"".to_string(), false), ("brouillon".to_string(), true)]);
        assert_eq!(compose(&tags, &words), "#\"Justin 3D\" #Banque contrat \"mode d'emploi\" -#AXA -brouillon");
        let q = parse(&compose(&tags[..1], &form_terms("contrat")));
        assert!(q.matches(&doc("Contrat", &["Justin 3D"])));
        let q = parse(&compose(&tags[2..], &[]));
        assert!(q.matches(&doc("Contrat", &["Banque"])));
        assert!(!q.matches(&doc("Contrat", &["AXA"])));
    }

    #[test]
    fn collections_are_searched_like_tags() {
        use crate::model::Collection;
        let mut d = doc("Facture EDF", &["Factures"]);
        d.collections = vec![Collection { id: "c".into(), name: "Mes impôts".into(), color: "#000".into() }];
        let other = doc("Facture EDF", &[]);
        assert!(parse("@impôts").matches(&d));
        assert!(parse("@\"mes impôts\" edf").matches(&d));
        assert!(!parse("@impôts").matches(&other));
        assert!(parse("-@impôts").matches(&other));
        assert!(parse("@maison OU #factures").matches(&d));
        // Une adresse électronique reste un mot ordinaire.
        assert!(!parse("jean@exemple.fr").matches(&d));
        assert_eq!(collection_token("Mes impôts"), "@\"Mes impôts\"");
        assert_eq!(collection_token("maison"), "@maison");
    }

    #[test]
    fn le_cache_du_filtre_suit_les_changements() {
        let mut docs = vec![doc("facture eau", &["maison"]), doc("contrat emploi", &[])];
        let mut cache = FilterCache::default();
        assert_eq!(cache.filter(&docs, "facture", None, None, ListView::All), &[0]);
        assert_eq!(cache.filter(&docs, "facture", None, None, ListView::All), &[0], "même résultat sans recalcul");
        assert_eq!(cache.filter(&docs, "", Some("maison"), None, ListView::All), &[0]);
        assert_eq!(cache.filter(&docs, "", None, None, ListView::All), &[0, 1]);
        // « À classer » : seulement le document sans étiquette ni collection.
        assert_eq!(cache.filter(&docs, "", None, None, ListView::Unfiled), &[1]);
        assert_eq!(cache.filter(&docs, "facture", None, None, ListView::Unfiled), &[] as &[usize]);
        // Texte relu par l'OCR : le cache doit le voir.
        docs[1].pages[0].ocr = "facture électricité".into();
        assert_eq!(cache.filter(&docs, "facture", None, None, ListView::All), &[0, 1]);
        // Titre modifié.
        docs[0].title = "Relevé".into();
        assert_eq!(cache.filter(&docs, "relevé", None, None, ListView::All), &[0]);
        // Document supprimé.
        docs.remove(0);
        assert_eq!(cache.filter(&docs, "facture", None, None, ListView::All), &[0]);
    }

    #[test]
    fn les_accents_sont_ignores() {
        let d = doc("Facture d'électricité — Müller & Søn, cœur", &["Impôts"]);
        for search in ["electricite", "électricité", "ELECTRICITÉ", "muller", "coeur", "#impots", "#Impôts"] {
            assert!(parse(search).matches(&d), "{search}");
        }
        assert!(!parse("-electricite").matches(&d));
        assert_eq!(parse("Électricité").highlight_terms(), vec!["electricite".to_string()]);
    }

    #[test]
    fn periodes_de_recherche() {
        use chrono::TimeZone;
        let mut d = doc("Facture du 12/03/2024", &[]);
        d.created_at = chrono::Utc.with_ymd_and_hms(2026, 1, 5, 10, 0, 0).unwrap();
        assert!(parse("date:2024").matches(&d));
        assert!(parse("date:2024-03").matches(&d));
        assert!(parse("facture date:2023..2024").matches(&d));
        assert!(!parse("date:2025").matches(&d));
        assert!(parse("-date:2025").matches(&d));
        assert!(parse("Datum:..2024").matches(&d), "préfixe allemand, majuscule");
        // Date choisie à la main, puis document sans date : date d'import.
        d.date_choice = crate::model::DateChoice::Set(chrono::NaiveDate::from_ymd_opt(2020, 6, 1).unwrap());
        assert!(parse("date:2020").matches(&d));
        d.date_choice = crate::model::DateChoice::Without;
        assert!(parse("date:2026-01").matches(&d));
        // Formulaire.
        assert_eq!(period_text("2023", "2024-06").as_deref(), Some("date:2023..2024-06"));
        assert_eq!(period_text("2024", "2024").as_deref(), Some("date:2024"));
        assert_eq!(period_text("", "2020").as_deref(), Some("date:..2020"));
        assert_eq!(period_text("", ""), None);
        assert_eq!(period_text("bientôt", ""), None);
        assert_eq!(period_text("2024", "").as_deref(), Some("date:2024"), "« du » seul = toute l'année");
        // « date: 2024 » avec une espace, et formats jour/mois/année.
        assert!(parse("date: 2026").matches(&d));
        assert!(!parse("date: 2025").matches(&d));
        assert!(parse("date:2023-2026").matches(&d));
        assert_eq!(period_text("01/01/2023", "31/12/2023").as_deref(), Some("date:01/01/2023..31/12/2023"));
        assert!(parse("date:x").has_period() == false && parse("a OU -date:2024").has_period());
    }

    #[test]
    fn period_search_sorts_by_document_date() {
        use chrono::TimeZone;
        let mut docs = Vec::new();
        for (id, text) in [("a", "Facture du 05/01/2023"), ("b", "Lettre du 20/06/2024"), ("c", "Relevé du 01/02/2024")] {
            let mut d = doc(text, &[]);
            d.id = id.into();
            d.created_at = chrono::Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap();
            docs.push(d);
        }
        let mut cache = FilterCache::default();
        assert_eq!(cache.filter(&docs, "date:23..24", None, None, ListView::All), &[1, 2, 0]);
        assert_eq!(cache.filter(&docs, "date: 2024", None, None, ListView::All), &[1, 2]);
        assert_eq!(cache.filter(&docs, "du", None, None, ListView::All), &[0, 1, 2], "sans période : ordre d'import");
    }

    #[test]
    fn recherche_a_jeter() {
        let mut docs = vec![doc("Avis d'impôt 14/09/2015", &["Impôts"]), doc("Avis d'impôt", &["Diplômes"])];
        docs[0].tags[0].retention = crate::retention::Retention::new(36, false);
        let mut cache = FilterCache::default();
        assert_eq!(cache.filter(&docs, "à-jeter:", None, None, ListView::All), &[0]);
        assert_eq!(cache.filter(&docs, "-discard:", None, None, ListView::All), &[1]);
        docs[0].retention_keep = true;
        assert!(cache.filter(&docs, "jeter:", None, None, ListView::All).is_empty());
    }

    #[test]
    fn recherche_et_vue_par_echeance() {
        let mut docs = vec![doc("passeport", &[]), doc("garantie lave-linge", &[]), doc("facture", &[])];
        docs[0].deadline.date = NaiveDate::from_ymd_opt(2031, 5, 12);
        docs[1].deadline.date = NaiveDate::from_ymd_opt(2027, 6, 1);
        let mut cache = FilterCache::default();
        assert_eq!(cache.filter(&docs, "", None, None, ListView::Deadlines), &[1, 0]);
        assert_eq!(cache.filter(&docs, "échéance:2027", None, None, ListView::All), &[1]);
        assert_eq!(cache.filter(&docs, "echeance: 2031", None, None, ListView::All), &[0]);
        assert_eq!(cache.filter(&docs, "échéance:", None, None, ListView::All), &[1, 0]);
        assert_eq!(cache.filter(&docs, "deadline:2027..2031 passeport", None, None, ListView::All), &[0]);
        assert!(sorted_by_deadline("Scadenza:2027", ListView::All));
        assert!(!sorted_by_deadline("date:2027", ListView::All));
    }
}

#[cfg(test)]
mod decompose_tests {
    use super::*;

    #[test]
    fn composed_searches_come_back() {
        let tags = vec![("Impôts".to_string(), false), ("Voiture neuve".to_string(), true)];
        let words = vec![("facture".to_string(), false), ("\"bon de commande\"".to_string(), false), ("devis".to_string(), true)];
        let text = compose(&tags, &words);
        let form = decompose(&text).unwrap();
        assert_eq!(form.tags, vec![("Impôts".to_string(), false), ("Voiture neuve".to_string(), true)]);
        assert_eq!(form.words, words);
    }

    #[test]
    fn issuer_and_amount_come_back() {
        for (issuer, amount, text) in [
            ("EDF", (None, None), "émetteur:EDF"),
            ("Cuisines Dupont", (Some(5000), Some(10050)), "émetteur:\"Cuisines Dupont\" montant:50..100,50"),
            ("", (Some(8420), Some(8420)), "montant:84,20"),
            ("", (Some(10000), None), "montant>=100"),
            ("", (None, Some(10000)), "montant<=100"),
        ] {
            assert_eq!(expense_text(issuer, amount).unwrap(), text);
            let form = decompose(&format!("facture {text}")).unwrap();
            assert_eq!((form.issuer.as_str(), form.amount), (issuer, amount), "{text}");
        }
        assert_eq!(expense_text(" ", (None, None)), None);
        // Bornes inversées : remises dans l'ordre.
        assert_eq!(expense_text("", (Some(200), Some(100))).unwrap(), "montant:1..2");
        // Ce que la fenêtre ne sait pas montrer.
        assert!(decompose("montant:").is_none());
        assert!(decompose("-émetteur:edf").is_none());
        assert!(decompose("émetteur:edf émetteur:orange").is_none());
    }

    #[test]
    fn or_and_collections_are_refused() {
        assert!(decompose("facture OR devis").is_none());
        assert!(decompose("(a b)").is_none());
        assert!(decompose("@Maison facture").is_none());
        assert_eq!(decompose("").unwrap(), Form::default());
    }
}
