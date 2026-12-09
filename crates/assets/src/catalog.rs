//! Project asset catalog (plan §10.2 "catálogo SQLite", backlog C012):
//! every imported original with its hash, size and dimensions, plus the
//! remote links published from it. Identical files are stored once.

use crate::{detect_image, sha256_hex};
use creativity_document::{AssetLink, Document, Project};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub const CATALOG_FILE: &str = "catalog.sqlite";
const SCHEMA_VERSION: i64 = 1;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct AssetRecord {
    pub asset_id: String,
    pub name: String,
    pub rel_path: String,
    pub sha256: String,
    pub bytes: u64,
    pub mime: String,
    pub width: u32,
    pub height: u32,
    pub imported_at: u64,
}

pub struct Catalog {
    conn: Connection,
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn db_err(e: rusqlite::Error) -> String {
    format!("catálogo: {e}")
}

/// Width/height from PNG IHDR or JPEG SOF markers.
pub fn image_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() > 24 && bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        let w = u32::from_be_bytes(bytes[16..20].try_into().ok()?);
        let h = u32::from_be_bytes(bytes[20..24].try_into().ok()?);
        return Some((w, h));
    }
    if bytes.starts_with(&[0xFF, 0xD8]) {
        let mut i = 2;
        while i + 9 < bytes.len() {
            if bytes[i] != 0xFF {
                i += 1;
                continue;
            }
            let marker = bytes[i + 1];
            let len = u16::from_be_bytes([bytes[i + 2], bytes[i + 3]]) as usize;
            if matches!(marker, 0xC0..=0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF) {
                let h = u16::from_be_bytes([bytes[i + 5], bytes[i + 6]]) as u32;
                let w = u16::from_be_bytes([bytes[i + 7], bytes[i + 8]]) as u32;
                return Some((w, h));
            }
            i += 2 + len;
        }
    }
    None
}

impl Catalog {
    pub fn open(project: &Project) -> Result<Self, String> {
        Self::open_path(&project.root.join(CATALOG_FILE), Some(project))
    }

    fn open_path(path: &Path, project: Option<&Project>) -> Result<Self, String> {
        let conn = Connection::open(path).map_err(db_err)?;
        conn.busy_timeout(std::time::Duration::from_secs(3)).map_err(db_err)?;
        conn.execute_batch(
            "PRAGMA journal_mode=WAL;
             CREATE TABLE IF NOT EXISTS meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
             CREATE TABLE IF NOT EXISTS assets (
                asset_id TEXT PRIMARY KEY, name TEXT NOT NULL, rel_path TEXT NOT NULL UNIQUE,
                sha256 TEXT NOT NULL, bytes INTEGER NOT NULL, mime TEXT NOT NULL,
                width INTEGER NOT NULL, height INTEGER NOT NULL, imported_at INTEGER NOT NULL);
             CREATE INDEX IF NOT EXISTS assets_hash ON assets(sha256);
             CREATE TABLE IF NOT EXISTS links (
                source_hash TEXT NOT NULL, asset_type TEXT NOT NULL, owner TEXT NOT NULL,
                remote_id INTEGER NOT NULL, local_path TEXT NOT NULL, uploaded_at INTEGER NOT NULL,
                PRIMARY KEY (source_hash, asset_type, owner));",
        )
        .map_err(db_err)?;
        let v: Option<String> = conn.query_row("SELECT value FROM meta WHERE key='schema_version'", [], |r| r.get(0)).optional().map_err(db_err)?;
        match v.as_deref().map(|s| s.parse::<i64>().unwrap_or(0)) {
            Some(found) if found > SCHEMA_VERSION => return Err(format!("catálogo de una versión más nueva ({found})")),
            Some(_) => {}
            None => {
                conn.execute("INSERT INTO meta(key, value) VALUES ('schema_version', ?1)", params![SCHEMA_VERSION.to_string()]).map_err(db_err)?;
            }
        }
        let c = Self { conn };
        if let Some(p) = project {
            c.migrate_links_json(p)?;
        }
        Ok(c)
    }

    /// One-time import of Phase 0 `links.json` (kept as `links.json.migrated`).
    fn migrate_links_json(&self, p: &Project) -> Result<(), String> {
        let path = p.root.join("links.json");
        if !path.exists() {
            return Ok(());
        }
        for l in p.links().map_err(|e| e.to_string())? {
            self.put_link(&l)?;
        }
        std::fs::rename(&path, p.root.join("links.json.migrated")).map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Register an image already inside the project (e.g. created by a template).
    pub fn register(&self, project: &Project, rel_path: &str) -> Result<AssetRecord, String> {
        if let Some(r) = self.by_path(rel_path)? {
            return Ok(r);
        }
        let bytes = std::fs::read(project.resolve(rel_path).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        let name = Path::new(rel_path).file_stem().and_then(|s| s.to_str()).unwrap_or("imagen").to_string();
        self.insert(rel_path, &name, &bytes)
    }

    /// Import a file from outside the project. Returns the existing record if
    /// an identical file was already imported (no duplicate copy).
    pub fn import(&self, project: &Project, src: &Path) -> Result<(AssetRecord, bool), String> {
        let bytes = std::fs::read(src).map_err(|e| format!("{}: {e}", src.display()))?;
        self.import_bytes(project, src.file_stem().and_then(|s| s.to_str()).unwrap_or("imagen"), &bytes)
    }

    pub fn import_bytes(&self, project: &Project, stem: &str, bytes: &[u8]) -> Result<(AssetRecord, bool), String> {
        if bytes.len() > crate::MAX_IMAGE_BYTES {
            return Err("la imagen supera el tamaño máximo".into());
        }
        detect_image(bytes).ok_or("formato no admitido (solo PNG o JPEG)")?;
        let hash = sha256_hex(bytes);
        if let Some(existing) = self.by_hash(&hash)? {
            return Ok((existing, true));
        }
        let clean: String = stem.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).take(60).collect();
        let ext = if detect_image(bytes) == Some("image/png") { "png" } else { "jpg" };
        let mut rel = format!("assets/originals/{clean}.{ext}");
        let mut n = 2;
        while project.resolve(&rel).map(|p| p.exists()).unwrap_or(false) {
            rel = format!("assets/originals/{clean}-{n}.{ext}");
            n += 1;
        }
        let dst = project.resolve(&rel).map_err(|e| e.to_string())?;
        std::fs::create_dir_all(dst.parent().unwrap()).map_err(|e| e.to_string())?;
        std::fs::write(&dst, bytes).map_err(|e| e.to_string())?;
        Ok((self.insert(&rel, stem, bytes)?, false))
    }

    fn insert(&self, rel_path: &str, name: &str, bytes: &[u8]) -> Result<AssetRecord, String> {
        let (width, height) = image_size(bytes).unwrap_or((0, 0));
        let r = AssetRecord {
            asset_id: creativity_core::AssetId::new().to_string(),
            name: name.to_string(),
            rel_path: rel_path.to_string(),
            sha256: sha256_hex(bytes),
            bytes: bytes.len() as u64,
            mime: detect_image(bytes).unwrap_or("application/octet-stream").to_string(),
            width,
            height,
            imported_at: now(),
        };
        self.conn
            .execute("INSERT INTO assets VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)", params![r.asset_id, r.name, r.rel_path, r.sha256, r.bytes as i64, r.mime, r.width, r.height, r.imported_at as i64])
            .map_err(db_err)?;
        Ok(r)
    }

    fn row(r: &rusqlite::Row) -> rusqlite::Result<AssetRecord> {
        Ok(AssetRecord {
            asset_id: r.get(0)?,
            name: r.get(1)?,
            rel_path: r.get(2)?,
            sha256: r.get(3)?,
            bytes: r.get::<_, i64>(4)? as u64,
            mime: r.get(5)?,
            width: r.get(6)?,
            height: r.get(7)?,
            imported_at: r.get::<_, i64>(8)? as u64,
        })
    }

    pub fn by_hash(&self, hash: &str) -> Result<Option<AssetRecord>, String> {
        self.conn.query_row("SELECT * FROM assets WHERE sha256=?1 LIMIT 1", params![hash], Self::row).optional().map_err(db_err)
    }

    pub fn by_path(&self, rel: &str) -> Result<Option<AssetRecord>, String> {
        self.conn.query_row("SELECT * FROM assets WHERE rel_path=?1", params![rel], Self::row).optional().map_err(db_err)
    }

    /// Case-insensitive search by name or path; empty query lists everything.
    pub fn search(&self, query: &str) -> Result<Vec<AssetRecord>, String> {
        let like = format!("%{}%", query.replace(['%', '_'], ""));
        let mut st = self.conn.prepare("SELECT * FROM assets WHERE name LIKE ?1 OR rel_path LIKE ?1 ORDER BY imported_at DESC, name").map_err(db_err)?;
        let rows = st.query_map(params![like], Self::row).map_err(db_err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
    }

    pub fn link(&self, hash: &str, asset_type: &str, owner: &str) -> Result<Option<AssetLink>, String> {
        self.conn
            .query_row("SELECT source_hash, asset_type, owner, remote_id, local_path, uploaded_at FROM links WHERE source_hash=?1 AND asset_type=?2 AND owner=?3", params![hash, asset_type, owner], |r| {
                Ok(AssetLink { source_hash: r.get(0)?, asset_type: r.get(1)?, owner: r.get(2)?, asset_id: r.get::<_, i64>(3)? as u64, local_path: r.get(4)?, uploaded_at_unix: r.get::<_, i64>(5)? as u64 })
            })
            .optional()
            .map_err(db_err)
    }

    pub fn links_for(&self, hash: &str) -> Result<Vec<AssetLink>, String> {
        let mut st = self.conn.prepare("SELECT source_hash, asset_type, owner, remote_id, local_path, uploaded_at FROM links WHERE source_hash=?1").map_err(db_err)?;
        let rows = st
            .query_map(params![hash], |r| {
                Ok(AssetLink { source_hash: r.get(0)?, asset_type: r.get(1)?, owner: r.get(2)?, asset_id: r.get::<_, i64>(3)? as u64, local_path: r.get(4)?, uploaded_at_unix: r.get::<_, i64>(5)? as u64 })
            })
            .map_err(db_err)?;
        rows.collect::<rusqlite::Result<Vec<_>>>().map_err(db_err)
    }

    /// Owner of an image this project published.
    pub fn owner_of(&self, remote_id: u64) -> Result<Option<String>, String> {
        self.conn.query_row("SELECT owner FROM links WHERE remote_id=?1 LIMIT 1", params![remote_id as i64], |r| r.get(0)).optional().map_err(db_err)
    }

    /// A file of the catalog now lives at another path. Its published links
    /// follow it, so moving a file never uploads it again.
    pub fn repath(&self, from: &str, to: &str) -> Result<(), String> {
        self.conn.execute("UPDATE assets SET rel_path=?2 WHERE rel_path=?1", params![from, to]).map_err(db_err)?;
        self.conn.execute("UPDATE links SET local_path=?2 WHERE local_path=?1", params![from, to]).map_err(db_err)?;
        Ok(())
    }

    pub fn put_link(&self, l: &AssetLink) -> Result<(), String> {
        self.conn.execute("INSERT OR REPLACE INTO links VALUES (?1, ?2, ?3, ?4, ?5, ?6)", params![l.source_hash, l.asset_type, l.owner, l.asset_id as i64, l.local_path, l.uploaded_at_unix as i64]).map_err(db_err)?;
        Ok(())
    }
}

/// Nodes of a document that use an original (dependency tracking).
pub fn usages<'a>(doc: &'a Document, rel_path: &str) -> Vec<&'a creativity_document::Node> {
    doc.walk().into_iter().filter_map(|id| doc.nodes.get(&id)).filter(|n| n.meta.local_image.as_deref() == Some(rel_path)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project() -> Project {
        let dir = std::env::temp_dir().join(format!("crt-cat-{}", uuid::Uuid::new_v4()));
        Project::create(&dir, "C").unwrap()
    }

    #[test]
    fn import_dedupes_by_content_and_searches() {
        let p = project();
        let c = Catalog::open(&p).unwrap();
        let src = std::env::temp_dir().join(format!("icon-{}.png", uuid::Uuid::new_v4()));
        std::fs::write(&src, crate::png::ability_icon_png()).unwrap();
        let (a, dup) = c.import(&p, &src).unwrap();
        assert!(!dup);
        assert_eq!((a.width, a.height), (128, 128));
        let copy = src.with_file_name("otro-nombre.png");
        std::fs::copy(&src, &copy).unwrap();
        let (b, dup) = c.import(&p, &copy).unwrap();
        assert!(dup, "same bytes reuse the existing asset");
        assert_eq!(a.asset_id, b.asset_id);
        assert_eq!(c.search("").unwrap().len(), 1);
        assert_eq!(c.search("ICON").unwrap().len(), 1);
        assert!(c.search("nada").unwrap().is_empty());
        std::fs::remove_dir_all(&p.root).ok();
    }

    #[test]
    fn migrates_links_json_and_persists() {
        let p = project();
        let l = AssetLink { source_hash: "h".into(), asset_type: "Decal".into(), owner: "user:1".into(), asset_id: 5, local_path: "x".into(), uploaded_at_unix: 0 };
        p.save_links(std::slice::from_ref(&l)).unwrap();
        {
            let c = Catalog::open(&p).unwrap();
            assert_eq!(c.link("h", "Decal", "user:1").unwrap(), Some(l.clone()));
            assert!(c.link("h", "Decal", "user:2").unwrap().is_none());
        }
        assert!(!p.root.join("links.json").exists());
        let c = Catalog::open(&p).unwrap();
        assert_eq!(c.links_for("h").unwrap().len(), 1);
        std::fs::remove_dir_all(&p.root).ok();
    }

    #[test]
    fn jpeg_size() {
        // Minimal SOF0 header: FFD8, FFC0 len=17, precision 8, h=0x0010, w=0x0020
        let mut j = vec![0xFF, 0xD8, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x00, 0x10, 0x00, 0x20];
        j.extend([0u8; 12]);
        assert_eq!(image_size(&j), Some((32, 16)));
    }
}
