use crate::model::{Collection, Document, Page, Tag};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// Durée de séjour dans la corbeille, en jours.
pub const TRASH_DAYS: i64 = 30;

/// Document de la corbeille.
#[derive(Clone)]
pub struct Trashed {
    pub document: Document,
    pub deleted_at: DateTime<Utc>,
}

impl Trashed {
    /// Jours restants avant la suppression définitive (0 : au prochain ménage).
    pub fn days_left(&self, now: DateTime<Utc>) -> i64 {
        (TRASH_DAYS - (now - self.deleted_at).num_days()).clamp(0, TRASH_DAYS)
    }
}

pub struct Store {
    pub conn: Connection,
    pub root: PathBuf,
}

impl Store {
    pub fn open(root: PathBuf) -> Result<Self> {
        std::fs::create_dir_all(root.join("pages"))?;
        let conn = Connection::open(root.join("papier.sqlite3"))?;
        conn.execute_batch(
            "PRAGMA foreign_keys=ON; PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS documents(
                id TEXT PRIMARY KEY, title TEXT NOT NULL,
                created_at TEXT NOT NULL, modified_at TEXT NOT NULL,
                auto_title TEXT NOT NULL DEFAULT '', source_pdf TEXT NOT NULL DEFAULT '');
            CREATE TABLE IF NOT EXISTS pages(
                id TEXT PRIMARY KEY, document_id TEXT NOT NULL,
                position INTEGER NOT NULL, image TEXT NOT NULL,
                ocr TEXT NOT NULL DEFAULT '', rotation INTEGER NOT NULL DEFAULT 0,
                crop TEXT NOT NULL DEFAULT '[0,0,1,1]',
                width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS tags(
                id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL, color TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS document_tags(
                document_id TEXT NOT NULL, tag_id TEXT NOT NULL,
                PRIMARY KEY(document_id, tag_id),
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE,
                FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS pages_document ON pages(document_id, position);
            CREATE INDEX IF NOT EXISTS tags_name ON tags(name);
            CREATE TABLE IF NOT EXISTS watched_imports(
                path TEXT PRIMARY KEY, size INTEGER NOT NULL, modified INTEGER NOT NULL);
            CREATE TABLE IF NOT EXISTS paperwork_imports(
                source TEXT PRIMARY KEY, document_id TEXT NOT NULL,
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS collections(
                id TEXT PRIMARY KEY, name TEXT UNIQUE NOT NULL COLLATE NOCASE,
                color TEXT NOT NULL, description TEXT NOT NULL DEFAULT '',
                position INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS collection_documents(
                collection_id TEXT NOT NULL, document_id TEXT NOT NULL,
                added_at TEXT NOT NULL,
                PRIMARY KEY(collection_id, document_id),
                FOREIGN KEY(collection_id) REFERENCES collections(id) ON DELETE CASCADE,
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS collection_documents_document ON collection_documents(document_id);
            CREATE TABLE IF NOT EXISTS tag_rules(
                id TEXT PRIMARY KEY, pattern TEXT NOT NULL, tag_id TEXT NOT NULL,
                automatic INTEGER NOT NULL DEFAULT 0, position INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY(tag_id) REFERENCES tags(id) ON DELETE CASCADE);
            CREATE TABLE IF NOT EXISTS file_fingerprints(
                document_id TEXT NOT NULL, file TEXT NOT NULL,
                hash TEXT NOT NULL, size INTEGER NOT NULL,
                PRIMARY KEY(document_id, file),
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);
            CREATE INDEX IF NOT EXISTS file_fingerprints_hash ON file_fingerprints(hash);
            CREATE TABLE IF NOT EXISTS ignored_duplicates(
                first TEXT NOT NULL, second TEXT NOT NULL, ignored_at TEXT NOT NULL,
                PRIMARY KEY(first, second),
                FOREIGN KEY(first) REFERENCES documents(id) ON DELETE CASCADE,
                FOREIGN KEY(second) REFERENCES documents(id) ON DELETE CASCADE);
            DROP TABLE IF EXISTS image_hashes;
            CREATE TABLE IF NOT EXISTS image_signatures(
                page_id TEXT PRIMARY KEY, stamp TEXT NOT NULL, signature BLOB NOT NULL);
            CREATE TABLE IF NOT EXISTS saved_searches(
                id TEXT PRIMARY KEY, name TEXT NOT NULL, search TEXT NOT NULL DEFAULT '',
                date_from TEXT NOT NULL DEFAULT '', date_to TEXT NOT NULL DEFAULT '',
                tag_id TEXT NOT NULL DEFAULT '', collection_id TEXT NOT NULL DEFAULT '',
                view TEXT NOT NULL DEFAULT '', position INTEGER NOT NULL DEFAULT 0);
            CREATE TABLE IF NOT EXISTS issuer_aliases(
                found TEXT PRIMARY KEY, issuer TEXT NOT NULL);
            CREATE TABLE IF NOT EXISTS file_origins(
                path TEXT PRIMARY KEY, document_id TEXT NOT NULL, file TEXT NOT NULL,
                pages TEXT NOT NULL DEFAULT '[]', hash TEXT NOT NULL,
                size INTEGER NOT NULL, modified INTEGER NOT NULL,
                ignored TEXT NOT NULL DEFAULT '',
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);",
        )?;
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='auto_title'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE documents ADD COLUMN auto_title TEXT NOT NULL DEFAULT ''", [])?;
        }
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='source_pdf'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE documents ADD COLUMN source_pdf TEXT NOT NULL DEFAULT ''", [])?;
        }
        // Date du document choisie à la main ('' = lue dans le texte, 'none' = sans date).
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='document_date'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE documents ADD COLUMN document_date TEXT NOT NULL DEFAULT ''", [])?;
        }
        // Échéance ('' = aucune, 'none' = proposition écartée, AAAA-MM-JJ),
        // libellé, délai de rappel en jours et rappel repoussé jusqu'au.
        for (column, definition) in [
            ("deadline", "TEXT NOT NULL DEFAULT ''"),
            ("deadline_label", "TEXT NOT NULL DEFAULT ''"),
            ("deadline_notice", "INTEGER NOT NULL DEFAULT 30"),
            ("deadline_snooze", "TEXT NOT NULL DEFAULT ''"),
            // « Le garder » dans « Peut être jeté » : ne plus le proposer.
            ("retention_keep", "INTEGER NOT NULL DEFAULT 0"),
            // Émetteur ('' = aucun) et montant en centimes ('' = aucun,
            // 'none' = proposition écartée), voir `amounts`.
            ("issuer", "TEXT NOT NULL DEFAULT ''"),
            ("amount", "TEXT NOT NULL DEFAULT ''"),
            // Mis à la corbeille le ('' = non), voir `trash_documents`.
            ("deleted_at", "TEXT NOT NULL DEFAULT ''"),
        ] {
            if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name=?1", [column], |row| row.get::<_, usize>(0))? == 0 {
                conn.execute(&format!("ALTER TABLE documents ADD COLUMN {column} {definition}"), [])?;
            }
        }
        // Durée de conservation d'une étiquette ('' = pour toujours, voir `retention`).
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('tags') WHERE name='retention'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE tags ADD COLUMN retention TEXT NOT NULL DEFAULT ''", [])?;
        }
        // Identité de la base et compteur de modifications (lieu de référence).
        crate::reference::prepare_database(&conn)?;
        // Vues de lecture pour les applications externes.
        crate::lecture::prepare_views(&conn)?;
        Ok(Self { conn, root })
    }

    pub fn page_path(&self, page: &Page) -> PathBuf {
        self.root.join("pages").join(&page.image)
    }

    /// Tous les documents, du plus récent au plus ancien, avec leurs pages,
    /// étiquettes et collections. Quatre requêtes en tout (et non trois par
    /// document) : le chargement reste rapide quand la base grossit.
    /// Les documents de la corbeille n'y sont pas (voir `trashed`).
    pub fn documents(&self) -> Result<Vec<Document>> {
        self.load_documents(false)
    }

    /// Documents de la corbeille, le dernier supprimé en tête. Ils gardent
    /// leurs pages, étiquettes et collections : les restaurer remet tout.
    pub fn trashed(&self) -> Result<Vec<Trashed>> {
        let dates: std::collections::HashMap<String, String> = self
            .conn
            .prepare("SELECT id,deleted_at FROM documents WHERE deleted_at<>''")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        if dates.is_empty() {
            return Ok(Vec::new());
        }
        let mut list: Vec<Trashed> = self
            .load_documents(true)?
            .into_iter()
            .map(|document| Trashed {
                // Date illisible : comptée à partir d'aujourd'hui (jamais effacé trop tôt).
                deleted_at: dates
                    .get(&document.id)
                    .and_then(|text| DateTime::parse_from_rfc3339(text).ok())
                    .map(|date| date.with_timezone(&Utc))
                    .unwrap_or_else(Utc::now),
                document,
            })
            .collect();
        list.sort_by(|a, b| b.deleted_at.cmp(&a.deleted_at));
        Ok(list)
    }

    /// Met des documents à la corbeille. Rien n'est effacé ni déplacé sur le
    /// disque : ils disparaissent seulement des listes et des recherches.
    pub fn trash_documents(&self, ids: &[String]) -> Result<()> {
        self.set_deleted_at(ids, &Utc::now().to_rfc3339())
    }

    /// Sort des documents de la corbeille.
    pub fn restore_documents(&self, ids: &[String]) -> Result<()> {
        self.set_deleted_at(ids, "")
    }

    fn set_deleted_at(&self, ids: &[String], value: &str) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        for id in ids {
            transaction.execute("UPDATE documents SET deleted_at=?1 WHERE id=?2", params![value, id])?;
        }
        transaction.commit()?;
        Ok(())
    }

    /// Supprime définitivement les documents mis à la corbeille depuis plus de
    /// `TRASH_DAYS` jours à la date `now`. Renvoie leur nombre.
    pub fn purge_trash(&self, now: DateTime<Utc>) -> Result<usize> {
        let mut count = 0;
        for trashed in self.trashed()?.iter().filter(|t| t.days_left(now) <= 0) {
            self.delete_document(&trashed.document)?;
            count += 1;
        }
        Ok(count)
    }

    fn load_documents(&self, trashed: bool) -> Result<Vec<Document>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id,title,created_at,modified_at,source_pdf,document_date,deadline,deadline_label,deadline_notice,deadline_snooze,retention_keep,issuer,amount FROM documents WHERE (deleted_at<>'')=?1 ORDER BY created_at DESC",
        )?;
        let rows = statement.query_map([trashed], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, String>(5)?,
                crate::model::Deadline::from_columns(
                    &row.get::<_, String>(6)?,
                    &row.get::<_, String>(7)?,
                    row.get::<_, i64>(8)?,
                    &row.get::<_, String>(9)?,
                ),
                row.get::<_, i64>(10)? != 0,
                crate::amounts::Expense::from_columns(&row.get::<_, String>(11)?, &row.get::<_, String>(12)?),
            ))
        })?;
        let mut documents = Vec::new();
        for row in rows {
            let (id, title, created, modified, source_pdf, document_date, deadline, retention_keep, expense) = row?;
            let created_at = DateTime::parse_from_rfc3339(&created)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let modified_at = DateTime::parse_from_rfc3339(&modified)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or(created_at);
            documents.push(Document {
                id,
                title,
                created_at,
                modified_at,
                pages: Vec::new(),
                tags: Vec::new(),
                source_pdf: Some(source_pdf).filter(|value| !value.is_empty()),
                collections: Vec::new(),
                date_choice: crate::model::DateChoice::from_column(&document_date),
                deadline,
                retention_keep,
                expense,
            });
        }
        let index: std::collections::HashMap<String, usize> =
            documents.iter().enumerate().map(|(i, doc)| (doc.id.clone(), i)).collect();

        let mut pages = self.conn.prepare_cached(
            "SELECT document_id,id,image,ocr,rotation,crop,width,height FROM pages ORDER BY document_id, position",
        )?;
        let page_rows = pages.query_map([], |row| {
            let crop: String = row.get(5)?;
            Ok((
                row.get::<_, String>(0)?,
                Page {
                    id: row.get(1)?,
                    image: row.get(2)?,
                    ocr: row.get(3)?,
                    rotation: row.get(4)?,
                    crop: serde_json::from_str(&crop).unwrap_or([0.0, 0.0, 1.0, 1.0]),
                    width: row.get(6)?,
                    height: row.get(7)?,
                },
            ))
        })?;
        for row in page_rows {
            let (document_id, page) = row?;
            if let Some(&i) = index.get(&document_id) {
                documents[i].pages.push(page);
            }
        }

        let mut tags = self.conn.prepare_cached(
            "SELECT d.document_id,t.id,t.name,t.color,t.retention FROM tags t JOIN document_tags d ON d.tag_id=t.id ORDER BY t.name COLLATE NOCASE",
        )?;
        let tag_rows = tags.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, Tag {
                id: row.get(1)?,
                name: row.get(2)?,
                color: row.get(3)?,
                retention: crate::retention::Retention::from_column(&row.get::<_, String>(4)?),
            }))
        })?;
        for row in tag_rows {
            let (document_id, tag) = row?;
            if let Some(&i) = index.get(&document_id) {
                documents[i].tags.push(tag);
            }
        }

        let mut collections = self.conn.prepare_cached(
            "SELECT d.document_id,c.id,c.name,c.color FROM collections c JOIN collection_documents d ON d.collection_id=c.id ORDER BY c.position, c.name COLLATE NOCASE",
        )?;
        let collection_rows = collections.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, Collection { id: row.get(1)?, name: row.get(2)?, color: row.get(3)? }))
        })?;
        for row in collection_rows {
            let (document_id, collection) = row?;
            if let Some(&i) = index.get(&document_id) {
                documents[i].collections.push(collection);
            }
        }
        Ok(documents)
    }

    pub fn all_tags(&self) -> Result<Vec<Tag>> {
        let mut statement = self
            .conn
            .prepare("SELECT id,name,color,retention FROM tags ORDER BY name COLLATE NOCASE")?;
        let rows = statement.query_map([], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
                retention: crate::retention::Retention::from_column(&row.get::<_, String>(3)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn save_document(&self, doc: &Document) -> Result<()> {
        let auto_title = self.conn.query_row(
            "SELECT auto_title FROM documents WHERE id=?1",
            [&doc.id],
            |row| row.get::<_, String>(0),
        ).optional()?.unwrap_or_default();
        let auto_title = if auto_title.is_empty() && self.is_paperwork_document(&doc.id)? {
            crate::paperwork_import::title(doc.created_at.naive_local(), &doc.ocr_text())
        } else if doc.title == auto_title {
            auto_title
        } else {
            String::new()
        };
        self.conn.execute(
            "INSERT INTO documents(id,title,created_at,modified_at,auto_title,source_pdf,document_date,deadline,deadline_label,deadline_notice,deadline_snooze,issuer,amount) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)
            ON CONFLICT(id) DO UPDATE SET title=excluded.title, modified_at=excluded.modified_at, auto_title=excluded.auto_title, source_pdf=excluded.source_pdf, document_date=excluded.document_date,
                deadline=excluded.deadline, deadline_label=excluded.deadline_label, deadline_notice=excluded.deadline_notice, deadline_snooze=excluded.deadline_snooze,
                issuer=excluded.issuer, amount=excluded.amount",
            params![
                doc.id,
                doc.title,
                doc.created_at.to_rfc3339(),
                doc.modified_at.to_rfc3339(),
                auto_title,
                doc.source_pdf.as_deref().unwrap_or(""),
                doc.date_choice.to_column(),
                doc.deadline.date_column(),
                doc.deadline.label,
                doc.deadline.notice_days,
                doc.deadline.snoozed_until.map(|d| d.format("%Y-%m-%d").to_string()).unwrap_or_default(),
                doc.expense.issuer.trim(),
                doc.expense.amount_column(),
            ],
        )?;
        for (i, page) in doc.pages.iter().enumerate() {
            self.conn.execute("INSERT INTO pages(id,document_id,position,image,ocr,rotation,crop,width,height) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)
                ON CONFLICT(id) DO UPDATE SET position=excluded.position,image=excluded.image,ocr=excluded.ocr,rotation=excluded.rotation,crop=excluded.crop,width=excluded.width,height=excluded.height",
                params![page.id,doc.id,i,page.image,page.ocr,page.rotation,serde_json::to_string(&page.crop)?,page.width,page.height])?;
        }
        // Pages retirées du document (suppression en mode édition) : effacées de la base.
        let stored: Vec<String> = self
            .conn
            .prepare("SELECT id FROM pages WHERE document_id=?1")?
            .query_map([&doc.id], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in stored.iter().filter(|id| !doc.pages.iter().any(|p| &p.id == *id)) {
            self.conn.execute("DELETE FROM pages WHERE id=?1", [id])?;
        }
        self.conn
            .execute("DELETE FROM document_tags WHERE document_id=?", [&doc.id])?;
        for tag in &doc.tags {
            self.conn.execute(
                "INSERT OR IGNORE INTO tags(id,name,color) VALUES(?,?,?)",
                params![tag.id, tag.name, tag.color],
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO document_tags(document_id,tag_id) VALUES(?,?)",
                params![doc.id, tag.id],
            )?;
        }
        Ok(())
    }

    fn is_paperwork_document(&self, document_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM paperwork_imports WHERE document_id=?1)",
            [document_id],
            |row| row.get(0),
        )?)
    }

    pub fn new_document(&self, title: &str) -> Result<Document> {
        let doc = Document::new(title);
        self.save_document(&doc)?;
        Ok(doc)
    }

    pub fn save_reread_text(&self, page_id: &str, old: &str, new: &str) -> Result<bool> {
        let Some(text) = crate::ocr_reread::preferred_text(old, new) else {
            return Ok(false);
        };
        // Recheck the current value to avoid erasing an edit made during OCR.
        let changed = self.conn.execute(
            "UPDATE pages SET ocr=?1 WHERE id=?2 AND ocr=?3",
            params![text, page_id, old],
        )?;
        if changed > 0 {
            self.conn.execute(
                "UPDATE documents SET modified_at=?1 WHERE id=(SELECT document_id FROM pages WHERE id=?2)",
                params![chrono::Utc::now().to_rfc3339(), page_id],
            )?;
        }
        Ok(changed > 0)
    }

    /// Remplace le texte d'une page, sauf s'il a changé entre-temps.
    pub fn replace_page_text(&self, page_id: &str, old: &str, new: &str) -> Result<bool> {
        let changed = self.conn.execute(
            "UPDATE pages SET ocr=?1 WHERE id=?2 AND ocr=?3",
            params![new, page_id, old],
        )?;
        Ok(changed > 0)
    }

    /// Renomme ou recolore une étiquette. Si une autre étiquette porte déjà ce nom,
    /// les deux sont fusionnées : ses documents rejoignent l'étiquette existante.
    /// Renvoie l'identifiant de l'étiquette conservée.
    pub fn update_tag(&self, id: &str, name: &str, color: &str) -> Result<String> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!(crate::t!("The tag name is empty."));
        }
        let other: Option<String> = self
            .conn
            .query_row(
                "SELECT id FROM tags WHERE name=?1 COLLATE NOCASE AND id<>?2",
                params![name, id],
                |row| row.get(0),
            )
            .ok();
        match other {
            Some(target) => {
                self.conn.execute(
                    "INSERT OR IGNORE INTO document_tags(document_id,tag_id) SELECT document_id,?1 FROM document_tags WHERE tag_id=?2",
                    params![target, id],
                )?;
                // Les règles suivent l'étiquette fusionnée.
                self.conn.execute("UPDATE tag_rules SET tag_id=?1 WHERE tag_id=?2", params![target, id])?;
                self.conn.execute("DELETE FROM tags WHERE id=?", [id])?;
                Ok(target)
            }
            None => {
                self.conn.execute(
                    "UPDATE tags SET name=?1, color=?2 WHERE id=?3",
                    params![name, color.trim_start_matches('#'), id],
                )?;
                Ok(id.to_string())
            }
        }
    }

    /// Supprime une étiquette ; ses documents sont conservés.
    pub fn delete_tag(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM document_tags WHERE tag_id=?", [id])?;
        self.conn.execute("DELETE FROM tag_rules WHERE tag_id=?", [id])?;
        self.conn.execute("DELETE FROM tags WHERE id=?", [id])?;
        Ok(())
    }

    /// Étiquettes Paperwork mal importées (« diplome,rgb(30,144 ») : le nom est
    /// nettoyé et, si l'étiquette propre existe déjà, les deux sont fusionnées.
    pub fn repair_tag_names(&self) -> Result<usize> {
        let mut repaired = 0;
        for tag in self.all_tags()? {
            let lower = tag.name.to_lowercase();
            let Some(position) = lower.rfind(",rgb") else { continue };
            let clean = tag.name[..position].trim().to_string();
            if clean.is_empty() {
                continue;
            }
            self.update_tag(&tag.id, &clean, &tag.color)?;
            repaired += 1;
        }
        Ok(repaired)
    }

    pub fn paperwork_documents(&self) -> Result<Vec<String>> {
        let mut statement = self
            .conn
            .prepare("SELECT DISTINCT document_id FROM paperwork_imports ORDER BY source")?;
        let rows = statement.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn paperwork_title_is_automatic(&self, document_id: &str) -> Result<bool> {
        let state = self.conn.query_row(
            "SELECT d.title, d.auto_title, p.source FROM documents d JOIN paperwork_imports p ON p.document_id=d.id WHERE d.id=?1",
            [document_id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)),
        ).optional()?;
        Ok(match state {
            Some((title, automatic, _)) if !automatic.is_empty() => title == automatic,
            Some((title, _, source)) => crate::paperwork_import::source_date(&source)
                .map(|date| crate::paperwork_import::legacy_title_is_automatic(date, &title))
                .unwrap_or(false),
            None => false,
        })
    }

    pub fn regenerate_paperwork_title(&self, doc: &Document) -> Result<Option<String>> {
        if !self.paperwork_title_is_automatic(&doc.id)? {
            return Ok(None);
        }
        let Some(title) = crate::paperwork_import::title(doc.created_at.naive_local(), &doc.ocr_text())
            .split_once(" · ")
            .map(|(date, words)| (!words.is_empty()).then(|| format!("{date} · {words}")))
            .flatten()
        else {
            return Ok(None);
        };
        if title == doc.title {
            return Ok(None);
        }
        self.conn.execute(
            "UPDATE documents SET title=?1, auto_title=?1, modified_at=?2 WHERE id=?3",
            params![title, chrono::Utc::now().to_rfc3339(), doc.id],
        )?;
        Ok(Some(title))
    }

    pub fn paperwork_source_imported(&self, source: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM paperwork_imports WHERE source=?1)",
            [source],
            |row| row.get(0),
        )?)
    }

    pub fn save_paperwork_document(&self, doc: &Document, source: &str) -> Result<()> {
        let transaction = self.conn.unchecked_transaction()?;
        transaction.execute(
            "INSERT INTO documents(id,title,created_at,modified_at,auto_title,source_pdf,document_date) VALUES(?1,?2,?3,?4,?5,?6,?7)",
            params![doc.id, doc.title, doc.created_at.to_rfc3339(), doc.modified_at.to_rfc3339(), doc.title, doc.source_pdf.as_deref().unwrap_or(""), doc.date_choice.to_column()],
        )?;
        for (index, page) in doc.pages.iter().enumerate() {
            transaction.execute(
                "INSERT INTO pages(id,document_id,position,image,ocr,rotation,crop,width,height) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
                params![page.id,doc.id,index,page.image,page.ocr,page.rotation,serde_json::to_string(&page.crop)?,page.width,page.height],
            )?;
        }
        for tag in &doc.tags {
            transaction.execute("INSERT OR IGNORE INTO tags(id,name,color) VALUES(?,?,?)", params![tag.id,tag.name,tag.color])?;
            transaction.execute("INSERT INTO document_tags(document_id,tag_id) VALUES(?,?)", params![doc.id,tag.id])?;
        }
        transaction.execute("INSERT INTO paperwork_imports(source,document_id) VALUES(?1,?2)", params![source,doc.id])?;
        transaction.commit()?;
        Ok(())
    }

    /// Suppression définitive : base, pages et fichiers d'origine (un document
    /// supprimé par l'utilisateur passe d'abord par la corbeille).
    pub fn delete_document(&self, doc: &Document) -> Result<()> {
        self.conn
            .execute("DELETE FROM documents WHERE id=?", [&doc.id])?;
        for page in &doc.pages {
            let _ = std::fs::remove_file(self.page_path(page));
            let _ = std::fs::remove_file(crate::words::path(&self.root, page));
        }
        // Fichiers d'origine conservés (ancien emplacement et dossier `originaux`).
        if let Some(source) = &doc.source_pdf {
            let _ = std::fs::remove_file(self.root.join("pages").join(source));
        }
        let _ = std::fs::remove_dir_all(crate::pages::originals_folder(&self.root, &doc.id));
        Ok(())
    }

    /// Fusionne `others` dans `target_id`, dans l'ordre donné : les pages des
    /// autres documents sont ajoutées à la suite (avec leur texte, rotation et
    /// recadrage), leurs fichiers rangés dans le dossier du document gardé, leurs
    /// fichiers d'origine ajoutés à ses `originaux`, leurs étiquettes et collections
    /// ajoutées aux siennes. Les autres documents sont ensuite supprimés.
    /// En cas d'échec, rien n'est changé (base et fichiers remis en place).
    pub fn merge_documents(&self, target_id: &str, others: &[String]) -> Result<Document> {
        let documents = self.documents()?;
        let find = |id: &str| {
            documents
                .iter()
                .find(|d| d.id == id)
                .cloned()
                .with_context(|| crate::t!("Document not found: {id}", id = id))
        };
        let mut target = find(target_id)?;
        let mut sources = Vec::new();
        for id in others.iter().filter(|id| id.as_str() != target_id) {
            if !sources.iter().any(|d: &Document| &d.id == id) {
                sources.push(find(id)?);
            }
        }
        if sources.is_empty() {
            anyhow::bail!(crate::t!("Choose at least two documents to merge."));
        }
        let mut moved: Vec<(PathBuf, PathBuf)> = Vec::new();
        let result = self.merge_into(&mut target, &sources, &mut moved);
        if let Err(error) = result {
            // Fichiers remis à leur place d'origine.
            for (from, to) in moved.iter().rev() {
                let _ = move_file(to, from);
            }
            return Err(error);
        }
        for source in &sources {
            // Restes éventuels (fichiers non référencés) du document disparu.
            let folder = self.root.join("pages").join(&source.id);
            if !source.id.is_empty() && folder != self.root.join("pages") {
                let _ = std::fs::remove_dir_all(folder);
            }
        }
        Ok(target)
    }

    fn merge_into(
        &self,
        target: &mut Document,
        sources: &[Document],
        moved: &mut Vec<(PathBuf, PathBuf)>,
    ) -> Result<()> {
        let pages_root = self.root.join("pages");
        let originals = crate::pages::originals_folder(&self.root, &target.id);
        // Copies des fichiers d'origine : (ancien nom, nouveau), relatifs à `pages`.
        let mut renamed: Vec<(String, String)> = Vec::new();
        for source in sources {
            for page in &source.pages {
                let mut page = page.clone();
                let prefix = format!("{}/", source.id);
                if let Some(rest) = page.image.strip_prefix(&prefix) {
                    let new_image = format!("{}/{}", target.id, rest);
                    let words_from = crate::words::path(&self.root, &page);
                    let from = pages_root.join(&page.image);
                    let to = pages_root.join(&new_image);
                    if from.exists() {
                        if to.exists() {
                            anyhow::bail!(crate::t!("File already present: {file}", file = to.display()));
                        }
                        move_file(&from, &to)?;
                        moved.push((from, to));
                    }
                    page.image = new_image;
                    let words_to = crate::words::path(&self.root, &page);
                    if words_from.is_file() && !words_to.exists() {
                        move_file(&words_from, &words_to)?;
                        moved.push((words_from, words_to));
                    }
                }
                target.pages.push(page);
            }
            // Fichiers d'origine : ajoutés aux originaux du document gardé.
            let source_file = source.source_pdf.as_ref().map(|s| pages_root.join(s));
            for file in crate::pages::originals(&self.root, source) {
                std::fs::create_dir_all(&originals)?;
                let name = file.file_name().context(crate::t!("Invalid file name"))?.to_os_string();
                let to = crate::pages::free_path(&originals, &name);
                move_file(&file, &to)?;
                moved.push((file.clone(), to.clone()));
                if let (Ok(old), Ok(new)) = (file.strip_prefix(&pages_root), to.strip_prefix(&pages_root)) {
                    let text = |path: &Path| path.to_string_lossy().replace('\\', "/");
                    renamed.push((text(old), text(new)));
                }
                if target.source_pdf.is_none() && source_file.as_ref() == Some(&file) {
                    let name = to.file_name().unwrap_or_default().to_string_lossy();
                    target.source_pdf = Some(format!("{}/{}/{}", target.id, crate::pages::ORIGINALS, name));
                }
            }
            for tag in &source.tags {
                if !target.tags.iter().any(|t| t.id == tag.id) {
                    target.tags.push(tag.clone());
                }
            }
            for collection in &source.collections {
                if !target.collections.iter().any(|c| c.id == collection.id) {
                    target.collections.push(collection.clone());
                }
            }
        }
        target.tags.sort_by_key(|t| t.name.to_lowercase());
        target.modified_at = Utc::now();
        let transaction = self.conn.unchecked_transaction()?;
        for source in sources {
            self.conn.execute(
                "UPDATE pages SET document_id=?1 WHERE document_id=?2",
                params![target.id, source.id],
            )?;
            self.conn.execute(
                "INSERT OR IGNORE INTO collection_documents(collection_id,document_id,added_at)
                SELECT collection_id,?1,added_at FROM collection_documents WHERE document_id=?2",
                params![target.id, source.id],
            )?;
            // Un document venu de Paperwork reste « déjà importé » (pas de réimport).
            self.conn.execute(
                "UPDATE paperwork_imports SET document_id=?1 WHERE document_id=?2",
                params![target.id, source.id],
            )?;
        }
        self.save_document(target)?;
        for (old, new) in &renamed {
            self.conn.execute(
                "UPDATE file_origins SET document_id=?1, file=?2 WHERE file=?3",
                params![target.id, new, old],
            )?;
        }
        for source in sources {
            self.conn.execute("DELETE FROM documents WHERE id=?1", [&source.id])?;
        }
        transaction.commit()?;
        Ok(())
    }

    pub fn create_tag(&self, name: &str, color: &str) -> Result<Tag> {
        let existing: Option<Tag> = self
            .conn
            .query_row(
                "SELECT id,name,color,retention FROM tags WHERE name=? COLLATE NOCASE",
                [name],
                |row| {
                    Ok(Tag {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
                        retention: crate::retention::Retention::from_column(&row.get::<_, String>(3)?),
                    })
                },
            )
            .ok();
        if let Some(tag) = existing {
            return Ok(tag);
        }
        let tag = Tag {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.trim().to_string(),
            color: color.to_string(),
            retention: Default::default(),
        };
        self.conn.execute(
            "INSERT INTO tags(id,name,color) VALUES(?,?,?)",
            params![tag.id, tag.name, tag.color],
        )?;
        Ok(tag)
    }

    // -----------------------------------------------------------------------
    // Collections
    // -----------------------------------------------------------------------

    /// Règles d'étiquetage, dans l'ordre où elles ont été créées.
    pub fn tag_rules(&self) -> Result<Vec<crate::suggest::Rule>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT id,pattern,tag_id,automatic FROM tag_rules ORDER BY position, rowid")?;
        let rules = statement
            .query_map([], |row| {
                Ok(crate::suggest::Rule {
                    id: row.get(0)?,
                    pattern: row.get(1)?,
                    tag_id: row.get(2)?,
                    automatic: row.get::<_, i64>(3)? != 0,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rules)
    }

    /// Crée ou met à jour une règle (même identifiant).
    pub fn save_tag_rule(&self, rule: &crate::suggest::Rule) -> Result<()> {
        if rule.pattern.trim().is_empty() {
            anyhow::bail!(crate::t!("The rule text is empty."));
        }
        let updated = self.conn.execute(
            "UPDATE tag_rules SET pattern=?2, tag_id=?3, automatic=?4 WHERE id=?1",
            params![rule.id, rule.pattern.trim(), rule.tag_id, rule.automatic as i64],
        )?;
        if updated == 0 {
            self.conn.execute(
                "INSERT INTO tag_rules(id,pattern,tag_id,automatic,position)
                 VALUES(?1,?2,?3,?4,(SELECT COALESCE(MAX(position),0)+1 FROM tag_rules))",
                params![rule.id, rule.pattern.trim(), rule.tag_id, rule.automatic as i64],
            )?;
        }
        Ok(())
    }

    pub fn delete_tag_rule(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM tag_rules WHERE id=?", [id])?;
        Ok(())
    }

    /// Recherches enregistrées, dans l'ordre de création.
    /// Corrections d'émetteur retenues : texte reconnu → nom choisi.
    pub fn issuer_aliases(&self) -> Result<Vec<(String, String)>> {
        let mut statement = self.conn.prepare_cached("SELECT found,issuer FROM issuer_aliases ORDER BY found")?;
        let rows = statement.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)))?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Retient une correction : `found` (texte reconnu) donnera `issuer`.
    pub fn save_issuer_alias(&self, found: &str, issuer: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO issuer_aliases(found,issuer) VALUES(?1,?2) ON CONFLICT(found) DO UPDATE SET issuer=excluded.issuer",
            params![found, issuer],
        )?;
        Ok(())
    }

    pub fn saved_searches(&self) -> Result<Vec<crate::model::SavedSearch>> {
        let mut statement = self.conn.prepare_cached(
            "SELECT id,name,search,date_from,date_to,tag_id,collection_id,view FROM saved_searches ORDER BY position, rowid",
        )?;
        let some = |text: String| if text.is_empty() { None } else { Some(text) };
        let searches = statement
            .query_map([], |row| {
                Ok(crate::model::SavedSearch {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    search: row.get(2)?,
                    date_from: row.get(3)?,
                    date_to: row.get(4)?,
                    tag_id: some(row.get(5)?),
                    collection_id: some(row.get(6)?),
                    view: row.get(7)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(searches)
    }

    /// Crée ou met à jour une recherche enregistrée (même identifiant).
    pub fn save_search(&self, saved: &crate::model::SavedSearch) -> Result<()> {
        let name = saved.name.trim();
        if name.is_empty() {
            anyhow::bail!(crate::t!("The name is empty."));
        }
        let tag = saved.tag_id.clone().unwrap_or_default();
        let collection = saved.collection_id.clone().unwrap_or_default();
        let values = params![saved.id, name, saved.search, saved.date_from, saved.date_to, tag, collection, saved.view];
        let updated = self.conn.execute(
            "UPDATE saved_searches SET name=?2, search=?3, date_from=?4, date_to=?5,
             tag_id=?6, collection_id=?7, view=?8 WHERE id=?1",
            values,
        )?;
        if updated == 0 {
            self.conn.execute(
                "INSERT INTO saved_searches(id,name,search,date_from,date_to,tag_id,collection_id,view,position)
                 VALUES(?1,?2,?3,?4,?5,?6,?7,?8,(SELECT COALESCE(MAX(position),0)+1 FROM saved_searches))",
                values,
            )?;
        }
        Ok(())
    }

    pub fn delete_saved_search(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM saved_searches WHERE id=?", [id])?;
        Ok(())
    }

    pub fn all_collections(&self) -> Result<Vec<Collection>> {
        let mut statement = self
            .conn
            .prepare("SELECT id,name,color FROM collections ORDER BY position, name COLLATE NOCASE")?;
        let rows = statement.query_map([], |row| {
            Ok(Collection { id: row.get(0)?, name: row.get(1)?, color: row.get(2)? })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Crée une collection ; si une collection porte déjà ce nom (sans tenir
    /// compte des majuscules), c'est elle qui est renvoyée.
    pub fn create_collection(&self, name: &str, color: &str) -> Result<Collection> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!(crate::t!("The collection name is empty."));
        }
        let existing = self
            .conn
            .query_row(
                "SELECT id,name,color FROM collections WHERE name=?1 COLLATE NOCASE",
                [name],
                |row| Ok(Collection { id: row.get(0)?, name: row.get(1)?, color: row.get(2)? }),
            )
            .optional()?;
        if let Some(collection) = existing {
            return Ok(collection);
        }
        let collection = Collection {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.to_string(),
            color: color.trim_start_matches('#').to_string(),
        };
        let position: i64 = self
            .conn
            .query_row("SELECT COALESCE(MAX(position),0)+1 FROM collections", [], |row| row.get(0))?;
        self.conn.execute(
            "INSERT INTO collections(id,name,color,position,created_at) VALUES(?1,?2,?3,?4,?5)",
            params![collection.id, collection.name, collection.color, position, Utc::now().to_rfc3339()],
        )?;
        Ok(collection)
    }

    /// Renomme ou recolore une collection. Un nom déjà pris est refusé (les
    /// collections ne se fusionnent pas, contrairement aux étiquettes).
    pub fn update_collection(&self, id: &str, name: &str, color: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            anyhow::bail!(crate::t!("The collection name is empty."));
        }
        let taken: bool = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM collections WHERE name=?1 COLLATE NOCASE AND id<>?2)",
            params![name, id],
            |row| row.get(0),
        )?;
        if taken {
            anyhow::bail!(crate::t!("A collection “{name}” already exists.", name = name));
        }
        self.conn.execute(
            "UPDATE collections SET name=?1, color=?2 WHERE id=?3",
            params![name, color.trim_start_matches('#'), id],
        )?;
        Ok(())
    }

    /// Supprime une collection ; ses documents et leurs étiquettes sont conservés.
    pub fn delete_collection(&self, id: &str) -> Result<()> {
        self.conn.execute("DELETE FROM collection_documents WHERE collection_id=?1", [id])?;
        self.conn.execute("DELETE FROM collections WHERE id=?1", [id])?;
        Ok(())
    }

    /// Ajoute des documents à une collection (sans effet pour ceux qui y sont
    /// déjà). Renvoie le nombre de documents réellement ajoutés.
    pub fn add_to_collection(&self, collection_id: &str, document_ids: &[String]) -> Result<usize> {
        let now = Utc::now().to_rfc3339();
        let mut added = 0;
        for id in document_ids {
            added += self.conn.execute(
                "INSERT OR IGNORE INTO collection_documents(collection_id,document_id,added_at) VALUES(?1,?2,?3)",
                params![collection_id, id, now],
            )?;
        }
        Ok(added)
    }

    /// Pose ou retire une étiquette sur plusieurs documents sans réécrire
    /// leurs pages (sélection multiple).
    pub fn set_tag_on_documents(&self, tag: &Tag, document_ids: &[String], on: bool) -> Result<()> {
        if on {
            self.conn.execute(
                "INSERT OR IGNORE INTO tags(id,name,color) VALUES(?1,?2,?3)",
                params![tag.id, tag.name, tag.color],
            )?;
        }
        for id in document_ids {
            if on {
                self.conn.execute(
                    "INSERT OR IGNORE INTO document_tags(document_id,tag_id) VALUES(?1,?2)",
                    params![id, tag.id],
                )?;
            } else {
                self.conn.execute(
                    "DELETE FROM document_tags WHERE document_id=?1 AND tag_id=?2",
                    params![id, tag.id],
                )?;
            }
        }
        Ok(())
    }

    pub fn remove_from_collection(&self, collection_id: &str, document_id: &str) -> Result<()> {
        self.conn.execute(
            "DELETE FROM collection_documents WHERE collection_id=?1 AND document_id=?2",
            params![collection_id, document_id],
        )?;
        Ok(())
    }

    /// Transforme une étiquette en collection du même nom et de la même
    /// couleur : ses documents y sont ajoutés. Si une collection porte déjà ce
    /// nom, les documents la rejoignent. L'étiquette est supprimée sauf si
    /// `keep_tag`. Renvoie la collection et le nombre de documents ajoutés.
    pub fn convert_tag_to_collection(&self, tag_id: &str, keep_tag: bool) -> Result<(Collection, usize)> {
        let (name, color): (String, String) = self
            .conn
            .query_row("SELECT name,color FROM tags WHERE id=?1", [tag_id], |row| Ok((row.get(0)?, row.get(1)?)))
            .optional()?
            .ok_or_else(|| anyhow::anyhow!(crate::t!("This tag no longer exists.")))?;
        let transaction = self.conn.unchecked_transaction()?;
        let collection = self.create_collection(&name, &color)?;
        let added = transaction.execute(
            "INSERT OR IGNORE INTO collection_documents(collection_id,document_id,added_at)
            SELECT ?1,document_id,?2 FROM document_tags WHERE tag_id=?3",
            params![collection.id, Utc::now().to_rfc3339(), tag_id],
        )?;
        if !keep_tag {
            transaction.execute("DELETE FROM document_tags WHERE tag_id=?1", [tag_id])?;
            transaction.execute("DELETE FROM tags WHERE id=?1", [tag_id])?;
        }
        transaction.commit()?;
        Ok((collection, added))
    }

    /// Transforme une collection en étiquette du même nom et de la même
    /// couleur, posée sur tous ses documents. Si une étiquette porte déjà ce
    /// nom, c'est elle qui est posée. La collection est supprimée sauf si
    /// `keep_collection`. Renvoie l'étiquette et le nombre de documents qui
    /// l'ont reçue.
    pub fn convert_collection_to_tag(&self, collection_id: &str, keep_collection: bool) -> Result<(Tag, usize)> {
        let (name, color): (String, String) = self
            .conn
            .query_row("SELECT name,color FROM collections WHERE id=?1", [collection_id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()?
            .ok_or_else(|| anyhow::anyhow!(crate::t!("This collection no longer exists.")))?;
        let transaction = self.conn.unchecked_transaction()?;
        let tag = self.create_tag(&name, &color)?;
        let added = transaction.execute(
            "INSERT OR IGNORE INTO document_tags(document_id,tag_id)
            SELECT document_id,?1 FROM collection_documents WHERE collection_id=?2",
            params![tag.id, collection_id],
        )?;
        if !keep_collection {
            transaction.execute("DELETE FROM collection_documents WHERE collection_id=?1", [collection_id])?;
            transaction.execute("DELETE FROM collections WHERE id=?1", [collection_id])?;
        }
        transaction.commit()?;
        Ok((tag, added))
    }

    pub fn save_page_image(
        &self,
        doc: &Document,
        file_name: &str,
        bytes: &[u8],
    ) -> Result<PathBuf> {
        let folder = self.root.join("pages").join(&doc.id);
        std::fs::create_dir_all(&folder)?;
        let path = folder.join(file_name);
        std::fs::write(&path, bytes)
            .with_context(|| crate::t!("Could not save {file}", file = path.display()))?;
        Ok(path)
    }

    /// Met à jour les empreintes des fichiers d'origine conservés : calcule
    /// celles des fichiers qui n'en ont pas encore (imports, fusions, anciens
    /// documents) et oublie celles des fichiers disparus. Seuls les nouveaux
    /// fichiers sont lus : après le premier passage, c'est rapide.
    /// Renvoie le nombre d'empreintes calculées.
    pub fn index_fingerprints(&self) -> Result<usize> {
        let documents: Vec<(String, String)> = self
            .conn
            .prepare("SELECT id,source_pdf FROM documents")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let mut known: std::collections::HashSet<(String, String)> = self
            .conn
            .prepare("SELECT document_id,file FROM file_fingerprints")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let pages = self.root.join("pages");
        let mut computed = 0;
        for (id, source) in documents {
            for path in crate::pages::original_files(&self.root, &id, Some(&source)) {
                let Ok(relative) = path.strip_prefix(&pages) else { continue };
                let file = relative.to_string_lossy().replace('\\', "/");
                if known.remove(&(id.clone(), file.clone())) {
                    continue;
                }
                // Fichier illisible (nuage non téléchargé…) : repris la fois suivante.
                let Ok((hash, size)) = crate::fingerprint::of_file(&path) else { continue };
                self.conn.execute(
                    "INSERT OR REPLACE INTO file_fingerprints(document_id,file,hash,size) VALUES(?1,?2,?3,?4)",
                    params![id, file, hash, size as i64],
                )?;
                computed += 1;
            }
        }
        // Ce qui reste n'existe plus (document fusionné, fichier retiré).
        for (id, file) in known {
            self.conn.execute(
                "DELETE FROM file_fingerprints WHERE document_id=?1 AND file=?2",
                params![id, file],
            )?;
        }
        Ok(computed)
    }

    /// Cet envoi du téléphone a-t-il déjà été importé (voir `reception`) ?
    pub fn phone_send_received(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM watched_imports WHERE path=?1)", [format!("telephone:{id}")], |row| row.get(0))?)
    }

    /// Document présent, hors de la corbeille.
    pub fn has_document(&self, id: &str) -> Result<bool> {
        Ok(self.conn.query_row("SELECT EXISTS(SELECT 1 FROM documents WHERE id=?1 AND deleted_at='')", [id], |row| row.get(0))?)
    }

    pub fn record_phone_send(&self, id: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO watched_imports(path,size,modified) VALUES(?1,0,?2)",
            params![format!("telephone:{id}"), Utc::now().timestamp()],
        )?;
        Ok(())
    }

    /// Fichiers de `paths` déjà importés (même contenu, au bit près, qu'un
    /// fichier d'origine conservé), avec le document qui le contient.
    pub fn find_duplicates(&self, paths: &[PathBuf]) -> Result<Vec<crate::fingerprint::Duplicate>> {
        self.index_fingerprints()?;
        let mut found = Vec::new();
        let mut statement = self.conn.prepare(
            "SELECT d.id,d.title,d.created_at FROM file_fingerprints f JOIN documents d ON d.id=f.document_id
            WHERE f.hash=?1 AND f.size=?2 AND d.deleted_at='' ORDER BY d.created_at LIMIT 1",
        )?;
        for path in paths {
            let Ok((hash, size)) = crate::fingerprint::of_file(path) else { continue };
            let existing = statement
                .query_row(params![hash, size as i64], |row| {
                    Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?))
                })
                .optional()?;
            if let Some((document_id, title, created_at)) = existing {
                found.push(crate::fingerprint::Duplicate {
                    path: path.clone(),
                    document_id,
                    title,
                    imported_at: DateTime::parse_from_rfc3339(&created_at)
                        .map(|d| d.with_timezone(&Utc))
                        .unwrap_or_else(|_| Utc::now()),
                });
            }
        }
        Ok(found)
    }

    /// Paires de documents qui contiennent le même fichier d'origine.
    pub fn same_file_documents(&self) -> Result<Vec<(String, String)>> {
        let pairs = self
            .conn
            .prepare(
                "SELECT DISTINCT a.document_id, b.document_id FROM file_fingerprints a
                JOIN file_fingerprints b ON a.hash=b.hash AND a.size=b.size AND a.document_id<b.document_id
                WHERE NOT EXISTS(SELECT 1 FROM documents d WHERE d.id IN (a.document_id,b.document_id) AND d.deleted_at<>'')",
            )?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(pairs)
    }

    /// Durée de conservation d'une étiquette.
    pub fn set_tag_retention(&self, id: &str, retention: &crate::retention::Retention) -> Result<()> {
        self.conn.execute("UPDATE tags SET retention=?1 WHERE id=?2", params![retention.to_column(), id])?;
        Ok(())
    }

    /// « Le garder » (`keep`) dans « Peut être jeté », ou le reproposer.
    pub fn set_retention_keep(&self, id: &str, keep: bool) -> Result<()> {
        self.conn.execute("UPDATE documents SET retention_keep=?1 WHERE id=?2", params![keep as i64, id])?;
        Ok(())
    }

    /// Documents gardés à la main : de nouveau proposés s'ils ont dépassé leur durée.
    pub fn forget_retention_keeps(&self) -> Result<usize> {
        Ok(self.conn.execute("UPDATE documents SET retention_keep=0 WHERE retention_keep<>0", [])?)
    }

    /// Paires écartées dans la recherche des doublons (« ne plus proposer »).
    pub fn ignored_duplicates(&self) -> Result<std::collections::HashSet<(String, String)>> {
        let pairs = self
            .conn
            .prepare("SELECT first, second FROM ignored_duplicates")?
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(pairs)
    }

    pub fn ignore_duplicate(&self, a: &str, b: &str) -> Result<()> {
        let (first, second) = crate::duplicates::key(a, b);
        self.conn.execute(
            "INSERT OR IGNORE INTO ignored_duplicates(first, second, ignored_at) VALUES(?1,?2,?3)",
            params![first, second, Utc::now().to_rfc3339()],
        )?;
        Ok(())
    }

    /// Oublie les paires écartées : elles seront de nouveau proposées.
    pub fn forget_ignored_duplicates(&self) -> Result<usize> {
        Ok(self.conn.execute("DELETE FROM ignored_duplicates", [])?)
    }

    /// Aperçu réduit d'une page déjà calculé pour cet état (`stamp`).
    pub fn cached_image_signature(&self, page_id: &str, stamp: &str) -> Option<Vec<u8>> {
        self.conn
            .query_row(
                "SELECT signature FROM image_signatures WHERE page_id=?1 AND stamp=?2",
                params![page_id, stamp],
                |row| row.get::<_, Vec<u8>>(0),
            )
            .ok()
    }

    pub fn save_image_signature(&self, page_id: &str, stamp: &str, signature: &[u8]) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO image_signatures(page_id, stamp, signature) VALUES(?1,?2,?3)",
            params![page_id, stamp, signature],
        )?;
        Ok(())
    }

    pub fn copy_database(&self, destination: &Path) -> Result<()> {
        self.conn
            .execute("VACUUM INTO ?", [destination.to_string_lossy().to_string()])?;
        Ok(())
    }
}

/// Déplace un fichier (renommage, sinon copie puis effacement).
fn move_file(from: &Path, to: &Path) -> Result<()> {
    if let Some(parent) = to.parent() {
        std::fs::create_dir_all(parent)?;
    }
    if std::fs::rename(from, to).is_err() {
        std::fs::copy(from, to)
            .with_context(|| crate::t!("Could not move {file}", file = from.display()))?;
        let _ = std::fs::remove_file(from);
    }
    Ok(())
}

#[cfg(test)]
mod tests {

    #[test]
    fn saved_searches_are_kept_renamed_and_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::Store::open(dir.path().to_path_buf()).unwrap();
        let mut saved = crate::model::SavedSearch {
            id: "r1".into(),
            name: " Impôts 2024 ".into(),
            search: "#impôts".into(),
            date_from: "2024".into(),
            date_to: "2025".into(),
            tag_id: None,
            collection_id: Some("c1".into()),
            view: String::new(),
        };
        store.save_search(&saved).unwrap();
        let listed = store.saved_searches().unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Impôts 2024");
        assert_eq!(listed[0].collection_id.as_deref(), Some("c1"));
        assert_eq!(listed[0].tag_id, None);
        saved.name = "Impôts".into();
        store.save_search(&saved).unwrap();
        assert_eq!(store.saved_searches().unwrap()[0].name, "Impôts");
        saved.name = "  ".into();
        assert!(store.save_search(&saved).is_err());
        store.delete_saved_search("r1").unwrap();
        assert!(store.saved_searches().unwrap().is_empty());
    }

    #[test]
    fn collections_are_independent_of_tags_and_readable_from_outside() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::Store::open(dir.path().to_path_buf()).unwrap();
        let mut facture = store.new_document("Facture EDF").unwrap();
        facture.pages.push(crate::model::Page {
            id: "p1".into(),
            image: format!("{}/p1.jpg", facture.id),
            ocr: "Montant 42 euros".into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 1,
            height: 1,
        });
        facture.tags.push(store.create_tag("Factures", "6B7C93").unwrap());
        store.save_document(&facture).unwrap();
        let sans_etiquette = store.new_document("Plan de la maison").unwrap();

        let compteur = |s: &super::Store| -> i64 {
            s.conn.query_row("SELECT compteur FROM synchro", [], |r| r.get(0)).unwrap()
        };
        let before = compteur(&store);
        let maison = store.create_collection("Maison", "#4C8B78").unwrap();
        assert_eq!(store.create_collection("maison", "000000").unwrap().id, maison.id);
        let impots = store.create_collection("Impôts", "B39654").unwrap();
        let ids = vec![facture.id.clone(), sans_etiquette.id.clone()];
        assert_eq!(store.add_to_collection(&maison.id, &ids).unwrap(), 2);
        assert_eq!(store.add_to_collection(&maison.id, &ids).unwrap(), 0);
        store.add_to_collection(&impots.id, &[facture.id.clone()]).unwrap();
        assert!(compteur(&store) > before, "les collections partent avec la synchro");

        // Réenregistrer un document ne touche pas à ses collections.
        store.save_document(&facture).unwrap();
        let docs = store.documents().unwrap();
        let get = |id: &str| docs.iter().find(|d| d.id == id).unwrap();
        assert_eq!(get(&facture.id).collections.len(), 2);
        assert_eq!(get(&sans_etiquette.id).collections[0].name, "Maison");
        assert!(get(&sans_etiquette.id).tags.is_empty());
        assert!(crate::query::parse("@maison -#factures").matches(get(&sans_etiquette.id)));

        // Étiquette posée puis retirée sur plusieurs documents d'un coup.
        let urgent = store.create_tag("Urgent", "C17E5E").unwrap();
        store.set_tag_on_documents(&urgent, &ids, true).unwrap();
        store.set_tag_on_documents(&urgent, &ids, true).unwrap();
        let tagged = store.documents().unwrap();
        assert!(tagged.iter().all(|d| d.tags.iter().any(|t| t.name == "Urgent")));
        assert_eq!(tagged.iter().find(|d| d.id == facture.id).unwrap().tags.len(), 2);
        store.set_tag_on_documents(&urgent, &ids, false).unwrap();
        assert!(store.documents().unwrap().iter().all(|d| !d.tags.iter().any(|t| t.name == "Urgent")));

        // Renommage : un nom déjà pris est refusé.
        assert!(store.update_collection(&impots.id, "MAISON", "000000").is_err());
        store.update_collection(&impots.id, "Impôts 2025", "000000").unwrap();

        // Vues de lecture, en lecture seule comme le ferait une application externe.
        let outside = rusqlite::Connection::open_with_flags(
            dir.path().join("papier.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )
        .unwrap();
        let version: i64 = outside.query_row("SELECT version FROM schema_lecture", [], |r| r.get(0)).unwrap();
        assert_eq!(version, crate::lecture::VERSION);
        let (titre, etiquettes, collections, texte, pages): (String, String, String, String, i64) = outside
            .query_row(
                "SELECT titre,etiquettes,collections,texte,nb_pages FROM v_documents WHERE id=?1",
                [&facture.id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!((titre.as_str(), etiquettes.as_str(), texte.as_str(), pages), ("Facture EDF", "Factures", "Montant 42 euros", 1));
        assert_eq!(collections, "Maison, Impôts 2025");
        let membres: i64 = outside
            .query_row("SELECT nb_documents FROM v_collections WHERE nom='Maison'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(membres, 2);
        let lignes: i64 = outside
            .query_row("SELECT COUNT(*) FROM v_documents_collection WHERE collection='Maison'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(lignes, 2);
        drop(outside);

        // Supprimer un document le retire de ses collections ; supprimer une
        // collection ne supprime aucun document.
        store.delete_document(&facture).unwrap();
        store.delete_collection(&maison.id).unwrap();
        let docs = store.documents().unwrap();
        assert_eq!(docs.len(), 1);
        assert!(docs[0].collections.is_empty());
        assert_eq!(store.all_collections().unwrap().len(), 1);

        // Réouverture : les vues ne sont pas recréées inutilement.
        drop(store);
        let reopened = super::Store::open(dir.path().to_path_buf()).unwrap();
        assert_eq!(reopened.all_collections().unwrap()[0].name, "Impôts 2025");
    }

    #[test]
    fn tags_and_collections_convert_into_each_other() {
        let dir = tempfile::tempdir().unwrap();
        let store = super::Store::open(dir.path().to_path_buf()).unwrap();
        let maison = store.create_tag("Maison", "4C8B78").unwrap();
        let mut ids = Vec::new();
        for titre in ["Plan", "Devis toiture", "Facture"] {
            let doc = store.new_document(titre).unwrap();
            ids.push(doc.id);
        }
        store.set_tag_on_documents(&maison, &ids[..2], true).unwrap();
        let get = |id: &str| store.documents().unwrap().into_iter().find(|d| d.id == id).unwrap();

        // Étiquette → collection : même nom, même couleur, étiquette retirée.
        let (collection, added) = store.convert_tag_to_collection(&maison.id, false).unwrap();
        assert_eq!((collection.name.as_str(), collection.color.as_str(), added), ("Maison", "4C8B78", 2));
        assert!(store.all_tags().unwrap().is_empty());
        assert!(get(&ids[0]).tags.is_empty());
        assert_eq!(get(&ids[1]).collections[0].id, collection.id);
        assert!(get(&ids[2]).collections.is_empty());

        // Collection → étiquette, en gardant la collection ; une étiquette du
        // même nom (casse ignorée) est réutilisée.
        store.add_to_collection(&collection.id, &[ids[2].clone()]).unwrap();
        let existante = store.create_tag("maison", "000000").unwrap();
        store.set_tag_on_documents(&existante, &[ids[2].clone()], true).unwrap();
        let (tag, added) = store.convert_collection_to_tag(&collection.id, true).unwrap();
        assert_eq!((tag.id.as_str(), added), (existante.id.as_str(), 2));
        assert_eq!(store.all_tags().unwrap().len(), 1);
        assert!(ids.iter().all(|id| get(id).tags.len() == 1));
        assert_eq!(store.all_collections().unwrap().len(), 1);

        // Puis sans la garder : la collection disparaît, pas les documents.
        store.convert_collection_to_tag(&collection.id, false).unwrap();
        assert!(store.all_collections().unwrap().is_empty());
        assert_eq!(store.documents().unwrap().len(), 3);

        // Vers une collection existante : les documents la rejoignent.
        let travaux = store.create_collection("Travaux", "B39654").unwrap();
        store.add_to_collection(&travaux.id, &[ids[0].clone()]).unwrap();
        let etiquette = store.create_tag("travaux", "6B7C93").unwrap();
        store.set_tag_on_documents(&etiquette, &ids, true).unwrap();
        let (cible, added) = store.convert_tag_to_collection(&etiquette.id, true).unwrap();
        assert_eq!((cible.id.as_str(), added), (travaux.id.as_str(), 2));
        assert_eq!(store.all_tags().unwrap().len(), 2);
        assert!(store.convert_tag_to_collection("inconnue", false).is_err());
    }

    /// Supprimer une étiquette ou une collection n'enlève que son nom : les
    /// documents et leurs fichiers restent, à l'octet près.
    #[test]
    fn deleting_a_tag_or_collection_keeps_documents_and_files() {
        fn files(folder: &std::path::Path) -> Vec<(std::path::PathBuf, Vec<u8>)> {
            let mut found = Vec::new();
            for entry in std::fs::read_dir(folder).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    found.extend(files(&path));
                } else {
                    found.push((path.clone(), std::fs::read(&path).unwrap()));
                }
            }
            found.sort();
            found
        }
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let tag = store.create_tag("Maison", "112233").unwrap();
        let collection = store.create_collection("Travaux", "445566").unwrap();
        let ids: Vec<String> = ["Plan", "Devis"].iter().map(|t| store.new_document(t).unwrap().id).collect();
        store.set_tag_on_documents(&tag, &ids, true).unwrap();
        store.add_to_collection(&collection.id, &ids).unwrap();
        for id in &ids {
            let pages = folder.path().join("documents").join(id);
            std::fs::create_dir_all(&pages).unwrap();
            std::fs::write(pages.join("page.png"), id).unwrap();
        }
        let before = files(&folder.path().join("documents"));
        assert_eq!(before.len(), 2);
        store.delete_tag(&tag.id).unwrap();
        store.delete_collection(&collection.id).unwrap();
        let documents = store.documents().unwrap();
        assert_eq!(documents.len(), 2);
        assert!(documents.iter().all(|d| d.tags.is_empty() && d.collections.is_empty()));
        assert!(store.trashed().unwrap().is_empty());
        assert!(files(&folder.path().join("documents")) == before, "les fichiers restent");
    }

    #[test]
    fn tags_are_renamed_merged_deleted_and_repaired() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let clean = store.create_tag("diplome", "112233").unwrap();
        let broken = store.create_tag("diplome,rgb(30,144", "6B7C93").unwrap();
        let other = store.create_tag("MATMUT,rgb(0,0", "6B7C93").unwrap();
        let mut a = Document::new("A");
        a.tags = vec![broken.clone()];
        store.save_document(&a).unwrap();
        let mut b = Document::new("B");
        b.tags = vec![clean.clone(), broken.clone()];
        store.save_document(&b).unwrap();
        assert_eq!(store.repair_tag_names().unwrap(), 2);
        let names: Vec<String> = store.all_tags().unwrap().into_iter().map(|t| t.name).collect();
        assert_eq!(names, ["diplome", "MATMUT"]);
        let docs = store.documents().unwrap();
        assert!(docs.iter().all(|d| d.tags.iter().any(|t| t.id == clean.id)), "fusion");
        assert_eq!(store.update_tag(&other.id, "Assurance", "#ABCDEF").unwrap(), other.id);
        let renamed = store.all_tags().unwrap().into_iter().find(|t| t.id == other.id).unwrap();
        assert_eq!((renamed.name.as_str(), renamed.color.as_str()), ("Assurance", "ABCDEF"));
        store.delete_tag(&clean.id).unwrap();
        assert_eq!(store.documents().unwrap().len(), 2, "les documents restent");
        assert!(store.documents().unwrap().iter().all(|d| d.tags.is_empty()));
        assert!(store.update_tag(&other.id, "  ", "000000").is_err());
    }

    use super::*;
    use crate::model::matches_search;

    #[test]
    fn les_regles_suivent_leur_etiquette() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let energie = store.create_tag("Énergie", "112233").unwrap();
        let edf = store.create_tag("EDF", "112233").unwrap();
        let mut rule = crate::suggest::Rule::new(" edf ", &edf.id);
        store.save_tag_rule(&rule).unwrap();
        rule.automatic = true;
        store.save_tag_rule(&rule).unwrap();
        store.save_tag_rule(&crate::suggest::Rule::new("engie", &energie.id)).unwrap();
        assert!(store.save_tag_rule(&crate::suggest::Rule::new("  ", &energie.id)).is_err());
        let rules = store.tag_rules().unwrap();
        assert_eq!(rules.len(), 2);
        assert_eq!((rules[0].pattern.as_str(), rules[0].automatic), ("edf", true));
        // Fusion : la règle passe à l'étiquette gardée ; suppression : la règle part.
        store.update_tag(&edf.id, "Énergie", "112233").unwrap();
        assert!(store.tag_rules().unwrap().iter().all(|r| r.tag_id == energie.id));
        store.delete_tag(&energie.id).unwrap();
        assert!(store.tag_rules().unwrap().is_empty());
        let other = store.create_tag("Autre", "112233").unwrap();
        let rule = crate::suggest::Rule::new("x", &other.id);
        store.save_tag_rule(&rule).unwrap();
        store.delete_tag_rule(&rule.id).unwrap();
        assert!(store.tag_rules().unwrap().is_empty());
    }

    #[test]
    fn a_deleted_page_stays_deleted_after_reopening() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let page = |id: &str| Page {
            id: id.into(),
            image: format!("{id}.jpg"),
            ocr: String::new(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 100,
            height: 100,
        };
        let mut document = Document::new("Carte");
        document.pages = vec![page("p1"), page("p2"), page("p3")];
        store.save_document(&document).unwrap();
        document.pages.remove(1);
        store.save_document(&document).unwrap();
        let loaded = Store::open(folder.path().to_path_buf()).unwrap().documents().unwrap();
        let ids: Vec<&str> = loaded[0].pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["p1", "p3"]);
    }

    #[test]
    fn regenerated_titles_keep_significant_words_and_manual_names() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let mut document = Document::new("8 avril 2013 · /@\\ z …");
        document.created_at = chrono::DateTime::parse_from_rfc3339("2013-04-08T10:00:00Z")
            .unwrap().with_timezone(&Utc);
        document.pages.push(Page {
            id: "p-titre".into(),
            image: "test.jpg".into(),
            ocr: "/@\\ z … Facture électricité contrat avril 2013".into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 100,
            height: 100,
        });
        store.save_paperwork_document(&document, "20130408_1000_00").unwrap();
        let title = store.regenerate_paperwork_title(&document).unwrap().unwrap();
        assert!(title.starts_with("8 avril 2013 · Facture électricité contrat"), "{title}");
        assert!(!title.contains("/@\\"));
        document.title = title;
        assert!(store.save_document(&document).is_ok());
        assert!(store.paperwork_title_is_automatic(&document.id).unwrap());
        document.title = "Mon dossier électricité".into();
        store.save_document(&document).unwrap();
        assert!(!store.paperwork_title_is_automatic(&document.id).unwrap());
        assert_eq!(store.regenerate_paperwork_title(&document).unwrap(), None);
        assert_eq!(Store::open(folder.path().to_path_buf()).unwrap().documents().unwrap()[0].title, "Mon dossier électricité");
    }

    #[test]
    fn documents_tags_and_search_survive_reopening() {
        let folder = tempfile::tempdir().unwrap();
        let mut document = Document::new("Facture électricité");
        document.pages.push(Page {
            id: "p1".into(),
            image: "test.jpg".into(),
            ocr: "Contrat bleu ciel du mois".into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 100,
            height: 100,
        });
        let tag = Tag {
            id: "t1".into(),
            name: "Maison".into(),
            color: "4C8B78".into(),
            retention: Default::default(),
        };
        document.tags.push(tag.clone());
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        store
            .conn
            .execute(
                "INSERT INTO tags(id,name,color) VALUES(?,?,?)",
                [&tag.id, &tag.name, &tag.color],
            )
            .unwrap();
        store.save_document(&document).unwrap();
        let loaded = Store::open(folder.path().to_path_buf())
            .unwrap()
            .documents()
            .unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].pages.len(), 1);
        assert!(matches_search(&loaded[0], "bleu maison", Some("t1")));
        assert!(!matches_search(&loaded[0], "bleu absent", None));
    }
}

#[cfg(test)]
mod merge_tests {
    use super::Store;
    use crate::model::{Document, Page};

    fn page(doc: &Document, id: &str, text: &str) -> Page {
        Page {
            id: id.into(),
            image: format!("{}/{id}.jpg", doc.id),
            ocr: text.into(),
            rotation: 0,
            crop: [0.0, 0.0, 1.0, 1.0],
            width: 10,
            height: 10,
        }
    }

    #[test]
    fn documents_are_merged_in_the_chosen_order() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().to_path_buf();
        let store = Store::open(root.clone()).unwrap();
        let red = store.create_tag("rouge", "B66575").unwrap();
        let blue = store.create_tag("bleu", "578BAA").unwrap();
        let collection = store.create_collection("Maison", "6B7C93").unwrap();
        let mut a = Document::new("A");
        let mut b = Document::new("B");
        let mut c = Document::new("C");
        a.pages = vec![page(&a, "a1", "alpha")];
        b.pages = vec![page(&b, "b1", "beta"), page(&b, "b2", "beta2")];
        c.pages = vec![page(&c, "c1", "gamma")];
        a.tags = vec![red.clone()];
        b.tags = vec![blue.clone()];
        c.tags = vec![red.clone()];
        for doc in [&a, &b, &c] {
            store.save_document(doc).unwrap();
            for p in &doc.pages {
                let path = root.join("pages").join(&p.image);
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(&path, p.id.as_bytes()).unwrap();
                std::fs::write(crate::words::path(&root, p), b"[]").unwrap();
            }
        }
        let originals = crate::pages::originals_folder(&root, &b.id);
        std::fs::create_dir_all(&originals).unwrap();
        std::fs::write(originals.join("facture.pdf"), b"pdf").unwrap();
        b.source_pdf = Some(format!("{}/originaux/facture.pdf", b.id));
        store.save_document(&b).unwrap();
        store.add_to_collection(&collection.id, &[c.id.clone()]).unwrap();

        // Ordre choisi : C, A, B (C est gardé).
        store.merge_documents(&c.id, &[a.id.clone(), b.id.clone()]).unwrap();

        let loaded = Store::open(root.clone()).unwrap().documents().unwrap();
        assert_eq!(loaded.len(), 1);
        let merged = &loaded[0];
        assert_eq!(merged.id, c.id);
        assert_eq!(merged.title, "C");
        let ids: Vec<&str> = merged.pages.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["c1", "a1", "b1", "b2"]);
        assert_eq!(merged.ocr_text(), "gamma\nalpha\nbeta\nbeta2");
        for p in &merged.pages {
            assert!(p.image.starts_with(&format!("{}/", c.id)));
            assert_eq!(std::fs::read(root.join("pages").join(&p.image)).unwrap(), p.id.as_bytes());
            assert!(crate::words::path(&root, p).is_file());
        }
        let mut tags: Vec<&str> = merged.tags.iter().map(|t| t.name.as_str()).collect();
        tags.sort();
        assert_eq!(tags, ["bleu", "rouge"]);
        assert_eq!(merged.collections.len(), 1);
        assert_eq!(merged.source_pdf.as_deref(), Some(format!("{}/originaux/facture.pdf", c.id).as_str()));
        assert!(crate::pages::originals_folder(&root, &c.id).join("facture.pdf").is_file());
        assert!(!root.join("pages").join(&a.id).exists());
        assert!(!root.join("pages").join(&b.id).exists());
    }

    #[test]
    fn la_date_choisie_est_gardee() {
        use crate::model::DateChoice;
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let mut doc = store.new_document("Facture").unwrap();
        assert_eq!(store.documents().unwrap()[0].date_choice, DateChoice::Auto);
        let date = chrono::NaiveDate::from_ymd_opt(2024, 3, 12).unwrap();
        doc.date_choice = DateChoice::Set(date);
        store.save_document(&doc).unwrap();
        assert_eq!(store.documents().unwrap()[0].date_choice, DateChoice::Set(date));
        doc.date_choice = DateChoice::Without;
        store.save_document(&doc).unwrap();
        let reopened = Store::open(folder.path().to_path_buf()).unwrap();
        assert_eq!(reopened.documents().unwrap()[0].date_choice, DateChoice::Without);
    }

    #[test]
    fn emetteur_et_montant_gardes() {
        use crate::amounts::Expense;
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let mut doc = store.new_document("Facture EDF").unwrap();
        assert_eq!(store.documents().unwrap()[0].expense, Expense::default());
        doc.expense = Expense { issuer: "EDF".into(), amount: Some(8420), proposal_dismissed: false };
        store.save_document(&doc).unwrap();
        let reopened = Store::open(folder.path().to_path_buf()).unwrap();
        assert_eq!(reopened.documents().unwrap()[0].expense, doc.expense);
        doc.expense = Expense { proposal_dismissed: true, ..Default::default() };
        store.save_document(&doc).unwrap();
        assert_eq!(store.documents().unwrap()[0].expense, doc.expense);
        store.save_issuer_alias("electricite de france", "EDF").unwrap();
        store.save_issuer_alias("electricite de france", "EDF Pro").unwrap();
        assert_eq!(store.issuer_aliases().unwrap(), vec![("electricite de france".to_string(), "EDF Pro".to_string())]);
    }

    #[test]
    fn l_echeance_est_gardee() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::open(folder.path().to_path_buf()).unwrap();
        let mut doc = store.new_document("Passeport").unwrap();
        assert_eq!(store.documents().unwrap()[0].deadline, crate::model::Deadline::default());
        doc.deadline.date = chrono::NaiveDate::from_ymd_opt(2030, 5, 12);
        doc.deadline.label = "à renouveler".into();
        doc.deadline.notice_days = 90;
        doc.deadline.snoozed_until = chrono::NaiveDate::from_ymd_opt(2030, 3, 1);
        store.save_document(&doc).unwrap();
        let reopened = Store::open(folder.path().to_path_buf()).unwrap();
        assert_eq!(reopened.documents().unwrap()[0].deadline, doc.deadline);
        doc.deadline = crate::model::Deadline { proposal_dismissed: true, ..Default::default() };
        store.save_document(&doc).unwrap();
        assert_eq!(store.documents().unwrap()[0].deadline, doc.deadline);
    }

    #[test]
    fn trash_keeps_everything_until_the_delay_is_over() {
        use super::{Page, Store, Utc, TRASH_DAYS};
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().to_path_buf()).unwrap();
        let mut doc = store.new_document("Facture EDF").unwrap();
        let image = format!("{}/p1.png", doc.id);
        store.save_page_image(&doc, "p1.png", b"image").unwrap();
        doc.pages.push(Page { id: "p1".into(), image: image.clone(), ocr: "42 euros".into(), rotation: 0, crop: [0.0, 0.0, 1.0, 1.0], width: 1, height: 1 });
        let tag = store.create_tag("Factures", "B39654").unwrap();
        doc.tags.push(tag);
        store.save_document(&doc).unwrap();
        let maison = store.create_collection("Maison", "B39654").unwrap();
        store.add_to_collection(&maison.id, std::slice::from_ref(&doc.id)).unwrap();
        let other = store.new_document("Autre").unwrap();
        // Le même fichier dans les deux documents.
        for id in [&doc.id, &other.id] {
            store.conn.execute("INSERT INTO file_fingerprints(document_id,file,hash,size) VALUES(?1,'f','h',1)", [id]).unwrap();
        }
        assert_eq!(store.same_file_documents().unwrap().len(), 1);

        store.trash_documents(std::slice::from_ref(&doc.id)).unwrap();
        assert_eq!(store.documents().unwrap().iter().map(|d| d.title.as_str()).collect::<Vec<_>>(), ["Autre"]);
        assert!(store.same_file_documents().unwrap().is_empty());
        let seen = |sql: &str| store.conn.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(seen("SELECT COUNT(*) FROM v_documents"), 1);
        assert_eq!(seen("SELECT COUNT(*) FROM v_pages"), 0);
        assert_eq!(seen("SELECT COUNT(*) FROM v_etiquettes"), 0);
        assert_eq!(seen("SELECT nb_documents FROM v_collections"), 0);
        assert_eq!(seen("SELECT COUNT(*) FROM v_documents_collection"), 0);
        // Un travail d'arrière-plan qui enregistre le document ne l'en sort pas.
        store.save_document(&doc).unwrap();
        let trash = store.trashed().unwrap();
        assert_eq!(trash.len(), 1);
        assert_eq!(trash[0].days_left(Utc::now()), TRASH_DAYS);

        store.restore_documents(std::slice::from_ref(&doc.id)).unwrap();
        assert!(store.trashed().unwrap().is_empty());
        let back = store.documents().unwrap().into_iter().find(|d| d.id == doc.id).unwrap();
        assert_eq!((back.pages.len(), back.tags.len(), back.collections.len()), (1, 1, 1));

        store.trash_documents(std::slice::from_ref(&doc.id)).unwrap();
        assert_eq!(store.purge_trash(Utc::now() + chrono::Duration::days(29)).unwrap(), 0);
        assert!(dir.path().join("pages").join(&image).is_file());
        assert_eq!(store.purge_trash(Utc::now() + chrono::Duration::days(31)).unwrap(), 1);
        assert!(!dir.path().join("pages").join(&image).exists());
        assert!(store.trashed().unwrap().is_empty());
        assert_eq!(store.documents().unwrap().len(), 1);
    }
}
