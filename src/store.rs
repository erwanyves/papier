use crate::model::{Document, Page, Tag};
use anyhow::{Context, Result};
use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::{Path, PathBuf};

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
                FOREIGN KEY(document_id) REFERENCES documents(id) ON DELETE CASCADE);",
        )?;
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='auto_title'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE documents ADD COLUMN auto_title TEXT NOT NULL DEFAULT ''", [])?;
        }
        if conn.query_row("SELECT COUNT(*) FROM pragma_table_info('documents') WHERE name='source_pdf'", [], |row| row.get::<_, usize>(0))? == 0 {
            conn.execute("ALTER TABLE documents ADD COLUMN source_pdf TEXT NOT NULL DEFAULT ''", [])?;
        }
        // Identité de la base et compteur de modifications (lieu de référence).
        crate::reference::prepare_database(&conn)?;
        Ok(Self { conn, root })
    }

    pub fn page_path(&self, page: &Page) -> PathBuf {
        self.root.join("pages").join(&page.image)
    }

    pub fn documents(&self) -> Result<Vec<Document>> {
        let mut statement = self.conn.prepare(
            "SELECT id,title,created_at,modified_at,source_pdf FROM documents ORDER BY created_at DESC",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, String>(4)?,
            ))
        })?;
        let mut documents = Vec::new();
        for row in rows {
            let (id, title, created, modified, source_pdf) = row?;
            let created_at = DateTime::parse_from_rfc3339(&created)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or_else(|_| Utc::now());
            let modified_at = DateTime::parse_from_rfc3339(&modified)
                .map(|d| d.with_timezone(&Utc))
                .unwrap_or(created_at);
            let mut doc = Document {
                id,
                title,
                created_at,
                modified_at,
                pages: Vec::new(),
                tags: Vec::new(),
                source_pdf: Some(source_pdf).filter(|value| !value.is_empty()),
            };
            let mut pages = self.conn.prepare("SELECT id,image,ocr,rotation,crop,width,height FROM pages WHERE document_id=? ORDER BY position")?;
            let page_rows = pages.query_map([&doc.id], |row| {
                let crop: String = row.get(4)?;
                Ok(Page {
                    id: row.get(0)?,
                    image: row.get(1)?,
                    ocr: row.get(2)?,
                    rotation: row.get(3)?,
                    crop: serde_json::from_str(&crop).unwrap_or([0.0, 0.0, 1.0, 1.0]),
                    width: row.get(5)?,
                    height: row.get(6)?,
                })
            })?;
            for page in page_rows {
                doc.pages.push(page?);
            }
            let mut tags = self.conn.prepare("SELECT t.id,t.name,t.color FROM tags t JOIN document_tags d ON d.tag_id=t.id WHERE d.document_id=? ORDER BY t.name COLLATE NOCASE")?;
            let tag_rows = tags.query_map([&doc.id], |row| {
                Ok(Tag {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    color: row.get(2)?,
                })
            })?;
            for tag in tag_rows {
                doc.tags.push(tag?);
            }
            documents.push(doc);
        }
        Ok(documents)
    }

    pub fn all_tags(&self) -> Result<Vec<Tag>> {
        let mut statement = self
            .conn
            .prepare("SELECT id,name,color FROM tags ORDER BY name COLLATE NOCASE")?;
        let rows = statement.query_map([], |row| {
            Ok(Tag {
                id: row.get(0)?,
                name: row.get(1)?,
                color: row.get(2)?,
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
            "INSERT INTO documents(id,title,created_at,modified_at,auto_title,source_pdf) VALUES(?1,?2,?3,?4,?5,?6)
            ON CONFLICT(id) DO UPDATE SET title=excluded.title, modified_at=excluded.modified_at, auto_title=excluded.auto_title, source_pdf=excluded.source_pdf",
            params![
                doc.id,
                doc.title,
                doc.created_at.to_rfc3339(),
                doc.modified_at.to_rfc3339(),
                auto_title,
                doc.source_pdf.as_deref().unwrap_or(""),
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
            anyhow::bail!("Le nom de l’étiquette est vide.");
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
            "INSERT INTO documents(id,title,created_at,modified_at,auto_title,source_pdf) VALUES(?1,?2,?3,?4,?5,?6)",
            params![doc.id, doc.title, doc.created_at.to_rfc3339(), doc.modified_at.to_rfc3339(), doc.title, doc.source_pdf.as_deref().unwrap_or("")],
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

    pub fn create_tag(&self, name: &str, color: &str) -> Result<Tag> {
        let existing: Option<Tag> = self
            .conn
            .query_row(
                "SELECT id,name,color FROM tags WHERE name=? COLLATE NOCASE",
                [name],
                |row| {
                    Ok(Tag {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        color: row.get(2)?,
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
        };
        self.conn.execute(
            "INSERT INTO tags(id,name,color) VALUES(?,?,?)",
            params![tag.id, tag.name, tag.color],
        )?;
        Ok(tag)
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
            .with_context(|| format!("Impossible d'enregistrer {}", path.display()))?;
        Ok(path)
    }

    pub fn copy_database(&self, destination: &Path) -> Result<()> {
        self.conn
            .execute("VACUUM INTO ?", [destination.to_string_lossy().to_string()])?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {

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
