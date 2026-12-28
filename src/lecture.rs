//! Contrat de lecture pour les applications externes.
//!
//! Papier est le seul à modifier sa base. Une autre application (par exemple
//! l'application compagnon) la lit en lecture seule à travers les vues
//! ci-dessous, sans dépendre des tables internes, qui peuvent changer :
//!
//! - `v_collections` : id, nom, couleur, description, position, cree_le, nb_documents ;
//! - `v_documents` : id, titre, cree_le, modifie_le, nb_pages, etiquettes,
//!   collections (noms séparés par « , »), fichier_origine (chemin relatif
//!   au dossier `pages` de la base, vide sans fichier d'origine), texte ;
//! - `v_documents_collection` : collection_id, collection, document_id, titre,
//!   cree_le, ajoute_le (une ligne par document et par collection) ;
//! - `v_etiquettes` : document_id, etiquette, couleur ;
//! - `v_pages` : document_id, position, image (relatif au dossier `pages`), texte.
//!
//! Les documents mis à la corbeille n'apparaissent dans aucune vue.
//!
//! La table `schema_lecture` donne la version de ce contrat. Papier s'engage
//! à ne pas retirer ni renommer de colonne sans augmenter cette version.
//! Ouvrir la base en lecture seule (`SQLITE_OPEN_READ_ONLY`, ou
//! `file:…papier.sqlite3?mode=ro` en URI) ; c'est possible pendant que Papier
//! est ouvert.
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

/// Version du contrat de lecture.
/// 2 : mêmes colonnes, documents de la corbeille écartés.
pub const VERSION: i64 = 2;

const VIEWS: &str = "
DROP VIEW IF EXISTS v_collections;
DROP VIEW IF EXISTS v_documents;
DROP VIEW IF EXISTS v_documents_collection;
DROP VIEW IF EXISTS v_etiquettes;
DROP VIEW IF EXISTS v_pages;
CREATE VIEW v_collections AS
    SELECT c.id, c.name AS nom, c.color AS couleur, c.description, c.position,
        c.created_at AS cree_le,
        (SELECT COUNT(*) FROM collection_documents m JOIN documents d ON d.id=m.document_id
            WHERE m.collection_id=c.id AND d.deleted_at='') AS nb_documents
    FROM collections c;
CREATE VIEW v_pages AS
    SELECT document_id, position, image, ocr AS texte FROM pages
    WHERE document_id IN (SELECT id FROM documents WHERE deleted_at='');
CREATE VIEW v_etiquettes AS
    SELECT dt.document_id, t.name AS etiquette, t.color AS couleur
    FROM document_tags dt JOIN tags t ON t.id=dt.tag_id
    WHERE dt.document_id IN (SELECT id FROM documents WHERE deleted_at='');
CREATE VIEW v_documents_collection AS
    SELECT c.id AS collection_id, c.name AS collection, d.id AS document_id,
        d.title AS titre, d.created_at AS cree_le, m.added_at AS ajoute_le
    FROM collection_documents m
    JOIN collections c ON c.id=m.collection_id
    JOIN documents d ON d.id=m.document_id
    WHERE d.deleted_at='';
CREATE VIEW v_documents AS
    SELECT d.id, d.title AS titre, d.created_at AS cree_le, d.modified_at AS modifie_le,
        (SELECT COUNT(*) FROM pages p WHERE p.document_id=d.id) AS nb_pages,
        COALESCE((SELECT group_concat(name, ', ') FROM (SELECT t.name FROM document_tags dt
            JOIN tags t ON t.id=dt.tag_id WHERE dt.document_id=d.id ORDER BY t.name COLLATE NOCASE)), '') AS etiquettes,
        COALESCE((SELECT group_concat(name, ', ') FROM (SELECT c.name FROM collection_documents m
            JOIN collections c ON c.id=m.collection_id WHERE m.document_id=d.id ORDER BY c.position, c.name COLLATE NOCASE)), '') AS collections,
        d.source_pdf AS fichier_origine,
        COALESCE((SELECT group_concat(ocr, char(10)) FROM (SELECT p.ocr FROM pages p
            WHERE p.document_id=d.id ORDER BY p.position)), '') AS texte
    FROM documents d WHERE d.deleted_at='';
";

/// Crée ou met à jour les vues de lecture (seulement si leur version a changé,
/// pour ne pas réécrire la base à chaque ouverture).
pub fn prepare_views(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_lecture(
            id INTEGER PRIMARY KEY CHECK(id=1), version INTEGER NOT NULL, mis_a_jour TEXT NOT NULL);",
    )?;
    let current: Option<i64> = conn
        .query_row("SELECT version FROM schema_lecture WHERE id=1", [], |row| row.get(0))
        .optional()?;
    let present: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='view' AND name IN
            ('v_collections','v_documents','v_documents_collection','v_etiquettes','v_pages')",
        [],
        |row| row.get(0),
    )?;
    if current == Some(VERSION) && present == 5 {
        return Ok(());
    }
    conn.execute_batch(VIEWS)?;
    conn.execute(
        "INSERT INTO schema_lecture(id,version,mis_a_jour) VALUES(1,?1,?2)
        ON CONFLICT(id) DO UPDATE SET version=excluded.version, mis_a_jour=excluded.mis_a_jour",
        params![VERSION, chrono::Utc::now().to_rfc3339()],
    )?;
    Ok(())
}
