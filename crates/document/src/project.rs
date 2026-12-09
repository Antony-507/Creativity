//! Project folder layout (plan §11):
//!
//! ```text
//! MyProject/
//!   creativity.json        manifest
//!   documents/<id>.json    editable documents
//!   assets/originals/      imported files (never modified)
//!   assets/derived/        regenerable by hash (thumbnails, baked images)
//!   links.json             remote asset links (hash -> rbxassetid)
//!   journal/               sync batch journal
//! ```

use crate::{load_document, save_document, write_atomic, Document, DocumentKind, CURRENT_SCHEMA};
use creativity_core::{DocumentId, Error, ProjectId, Result};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

pub const MANIFEST_FILE: &str = "creativity.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DocRef {
    pub document_id: DocumentId,
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub kind: DocumentKind,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Manifest {
    pub schema_version: u32,
    pub project_id: ProjectId,
    pub name: String,
    pub documents: Vec<DocRef>,
    #[serde(default)]
    pub created_with: String,
}

/// A published remote asset. The cache key is (hash, asset type, owner):
/// an identical file under another owner does not guarantee access (§12.6).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AssetLink {
    pub source_hash: String,
    pub asset_type: String,
    pub owner: String,
    pub asset_id: u64,
    pub local_path: String,
    pub uploaded_at_unix: u64,
}

#[derive(Clone)]
pub struct Project {
    pub root: PathBuf,
    pub manifest: Manifest,
}

impl Project {
    pub fn create(root: &Path, name: &str) -> Result<Self> {
        if root.join(MANIFEST_FILE).exists() {
            return Err(Error::Validation(format!("{} already contains a project", root.display())));
        }
        for sub in ["documents", "assets/originals", "assets/derived", "journal"] {
            fs::create_dir_all(root.join(sub))?;
        }
        let manifest = Manifest {
            schema_version: CURRENT_SCHEMA,
            project_id: ProjectId::new(),
            name: name.to_string(),
            documents: Vec::new(),
            created_with: format!("creativity {}", env!("CARGO_PKG_VERSION")),
        };
        let p = Self { root: root.to_path_buf(), manifest };
        p.save_manifest()?;
        Ok(p)
    }

    pub fn open(root: &Path) -> Result<Self> {
        let bytes = fs::read(root.join(MANIFEST_FILE))?;
        let mut manifest: Manifest = serde_json::from_slice(&bytes)?;
        if manifest.schema_version > CURRENT_SCHEMA {
            return Err(Error::UnsupportedSchema { found: manifest.schema_version, supported: CURRENT_SCHEMA });
        }
        // Like documents: keep the original, and write the current version on
        // the next save, so an older build refuses kinds it does not know.
        if manifest.schema_version < CURRENT_SCHEMA {
            let backup = root.join(format!("creativity.v{}.bak", manifest.schema_version));
            if !backup.exists() {
                fs::write(&backup, &bytes)?;
            }
            manifest.schema_version = CURRENT_SCHEMA;
        }
        Ok(Self { root: root.to_path_buf(), manifest })
    }

    /// Write the manifest in the current schema. A manifest from an older
    /// version is first kept as `creativity.v<old>.bak`, like documents.
    pub fn save_manifest(&self) -> Result<()> {
        let path = self.root.join(MANIFEST_FILE);
        let mut m = self.manifest.clone();
        if m.schema_version < CURRENT_SCHEMA {
            let backup = self.root.join(format!("creativity.v{}.bak", m.schema_version));
            if path.exists() && !backup.exists() {
                fs::copy(&path, &backup)?;
            }
            m.schema_version = CURRENT_SCHEMA;
        }
        write_atomic(&path, &serde_json::to_vec_pretty(&m)?)
    }

    /// Whether the manifest on disk is from an older version.
    pub fn manifest_outdated(&self) -> bool {
        self.manifest.schema_version < CURRENT_SCHEMA
    }

    /// Resolve a project-relative path, refusing anything that escapes the
    /// project folder (limits paths when opening untrusted projects).
    pub fn resolve(&self, rel: &str) -> Result<PathBuf> {
        let p = Path::new(rel);
        // On Windows `\\x` and `C:x` are not absolute, but joining them leaves the folder.
        if p.components().any(|c| !matches!(c, std::path::Component::Normal(_) | std::path::Component::CurDir)) {
            return Err(Error::Validation(format!("path escapes project: {rel}")));
        }
        Ok(self.root.join(p))
    }

    pub fn add_document(&mut self, doc: &Document) -> Result<()> {
        let rel = format!("documents/{}.json", doc.document_id);
        save_document(&self.resolve(&rel)?, doc)?;
        self.manifest.documents.retain(|d| d.document_id != doc.document_id);
        self.manifest.documents.push(DocRef { document_id: doc.document_id.clone(), path: rel, name: doc.name.clone(), kind: doc.kind });
        self.save_manifest()
    }

    pub fn save_document(&self, doc: &Document) -> Result<()> {
        let r = self
            .manifest
            .documents
            .iter()
            .find(|d| d.document_id == doc.document_id)
            .ok_or_else(|| Error::Validation("document not registered in project".into()))?;
        save_document(&self.resolve(&r.path)?, doc)?;
        // The documents are now in the current schema: so must the manifest
        // that lists them, or an older build would open them and drop fields.
        // Read from disk: opening already brings the in-memory manifest up.
        let on_disk = fs::read(self.root.join(MANIFEST_FILE)).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()).and_then(|v| v["schema_version"].as_u64());
        if self.manifest_outdated() || on_disk.is_some_and(|v| v < CURRENT_SCHEMA as u64) {
            self.save_manifest()?;
        }
        Ok(())
    }

    pub fn load_document(&self, id: &DocumentId) -> Result<Document> {
        let r = self
            .manifest
            .documents
            .iter()
            .find(|d| &d.document_id == id)
            .ok_or_else(|| Error::Validation(format!("unknown document {id}")))?;
        load_document(&self.resolve(&r.path)?)
    }

    /// The UI document: the one that is sent to Studio.
    pub fn first_document(&self) -> Result<Document> {
        let r = self.manifest.documents.iter().find(|d| d.kind == DocumentKind::Ui).ok_or_else(|| Error::Validation("project has no documents".into()))?;
        self.load_document(&r.document_id.clone())
    }

    pub fn graphics(&self) -> impl Iterator<Item = &DocRef> {
        self.manifest.documents.iter().filter(|d| d.kind == DocumentKind::Graphic)
    }

    pub fn scenes(&self) -> impl Iterator<Item = &DocRef> {
        self.manifest.documents.iter().filter(|d| d.kind == DocumentKind::Scene)
    }

    pub fn animations(&self) -> impl Iterator<Item = &DocRef> {
        self.manifest.documents.iter().filter(|d| d.kind == DocumentKind::Animation)
    }

    pub fn videos(&self) -> impl Iterator<Item = &DocRef> {
        self.manifest.documents.iter().filter(|d| d.kind == DocumentKind::Video)
    }

    /// Take a document out of the project. Its file stays on disk.
    pub fn remove_document(&mut self, id: &DocumentId) -> Result<()> {
        self.manifest.documents.retain(|d| &d.document_id != id);
        self.save_manifest()
    }

    pub fn links(&self) -> Result<Vec<AssetLink>> {
        let p = self.root.join("links.json");
        if !p.exists() {
            return Ok(Vec::new());
        }
        Ok(serde_json::from_slice(&fs::read(p)?)?)
    }

    pub fn save_links(&self, links: &[AssetLink]) -> Result<()> {
        write_atomic(&self.root.join("links.json"), &serde_json::to_vec_pretty(links)?)
    }

    /// Copy a file into `assets/originals/`, returning its project-relative path.
    pub fn import_original(&self, src: &Path) -> Result<String> {
        let name = src.file_name().and_then(|n| n.to_str()).ok_or_else(|| Error::Validation("bad file name".into()))?;
        let rel = format!("assets/originals/{name}");
        let dst = self.resolve(&rel)?;
        if dst != src {
            fs::create_dir_all(dst.parent().unwrap())?;
            fs::copy(src, &dst)?;
        }
        Ok(rel)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_roundtrip_and_path_guard() {
        let dir = std::env::temp_dir().join(format!("crt-prj-{}", uuid::Uuid::new_v4()));
        let mut p = Project::create(&dir, "Demo").unwrap();
        let d = Document::new_ui(p.manifest.project_id.clone(), "HUD");
        p.add_document(&d).unwrap();
        let p2 = Project::open(&dir).unwrap();
        assert_eq!(p2.first_document().unwrap(), d);
        for out in ["../x", "a/../../x", "/x", "\\x", "C:/x", "C:x", "//server/share/x", "\\\\server\\share\\x"] {
            let r = p2.resolve(out);
            assert!(r.is_err(), "{out}: {r:?}");
        }
        assert!(p2.resolve("assets/originals/a.png").is_ok());
        fs::remove_dir_all(dir).ok();
    }
}
