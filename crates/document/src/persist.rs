//! Versioned JSON persistence with atomic writes and forward migrations.

use crate::Document;
use creativity_core::{Error, Result};
use std::fs;
use std::io::Write;
use std::path::Path;

/// Schema version written by this build.
pub const CURRENT_SCHEMA: u32 = 5;

/// Write bytes atomically: temp file in the same directory, flush+sync, then
/// rename over the destination. A crash leaves either the old or new file.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension(format!("{}.creativity-tmp", path.extension().and_then(|e| e.to_str()).unwrap_or("")));
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

pub fn save_document(path: &Path, doc: &Document) -> Result<()> {
    let json = serde_json::to_vec_pretty(doc)?;
    write_atomic(path, &json)
}

/// Load a document, migrating older schemas. Before migrating, a copy of the
/// original file is kept next to it as `<name>.v<old>.bak`.
pub fn load_document(path: &Path) -> Result<Document> {
    let bytes = fs::read(path)?;
    let mut raw: serde_json::Value = serde_json::from_slice(&bytes)?;
    let found = raw.get("schema_version").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
    if found > CURRENT_SCHEMA {
        return Err(Error::UnsupportedSchema { found, supported: CURRENT_SCHEMA });
    }
    if found < CURRENT_SCHEMA {
        let backup = path.with_extension(format!("v{found}.bak"));
        fs::write(&backup, &bytes)?;
        raw = migrate(raw, found)?;
    }
    let doc: Document = serde_json::from_value(raw)?;
    doc.check_integrity()?;
    Ok(doc)
}

fn migrate(mut raw: serde_json::Value, from: u32) -> Result<serde_json::Value> {
    let mut v = from;
    while v < CURRENT_SCHEMA {
        raw = match v {
            // v0 (pre-release fixtures) had no schema_version and no kind.
            0 => {
                let obj = raw.as_object_mut().ok_or_else(|| Error::Validation("document is not an object".into()))?;
                obj.entry("kind").or_insert_with(|| "ui".into());
                obj.entry("revision").or_insert_with(|| 0.into());
                raw
            }
            // v2 to v5 only add optional fields and kinds; the bump stops older
            // builds from opening the document and silently dropping them.
            1..=4 => raw,
            _ => unreachable!(),
        };
        v += 1;
    }
    raw["schema_version"] = CURRENT_SCHEMA.into();
    Ok(raw)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Document, Node};
    use creativity_core::ProjectId;

    #[test]
    fn save_and_reload() {
        let dir = std::env::temp_dir().join(format!("crt-doc-{}", uuid::Uuid::new_v4()));
        let path = dir.join("doc.json");
        let mut d = Document::new_ui(ProjectId::new(), "t");
        d.insert(Node::new("ScreenGui", "G"), None, None).unwrap();
        save_document(&path, &d).unwrap();
        let back = load_document(&path).unwrap();
        assert_eq!(back, d);
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn migrates_v0_and_keeps_backup() {
        let dir = std::env::temp_dir().join(format!("crt-mig-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("old.json");
        fs::write(&path, r#"{"project_id":"prj-1","document_id":"doc-1","name":"old","roots":[],"nodes":{}}"#).unwrap();
        let d = load_document(&path).unwrap();
        assert_eq!(d.schema_version, CURRENT_SCHEMA);
        assert!(dir.join("old.v0.bak").exists());
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn rejects_future_schema() {
        let dir = std::env::temp_dir().join(format!("crt-fut-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("f.json");
        fs::write(&path, r#"{"schema_version":99}"#).unwrap();
        assert!(matches!(load_document(&path), Err(Error::UnsupportedSchema { .. })));
        fs::remove_dir_all(dir).ok();
    }
}
