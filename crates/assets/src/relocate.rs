//! Moving a project file without breaking what uses it (F10).
//!
//! A file of the project is referenced by its relative path, either in a
//! node's `meta.local_image` (interface images, graphic layers, references,
//! materials) or in a text property (`Mesh`, `ColorFile`, `NormalFile`,
//! `MetalnessFile`, `RoughnessFile`, the `File` of a video clip…). Moving it
//! therefore means: move the file, update the catalog and rewrite every
//! reference in every document, as one undoable change per document.
//!
//! When the file was moved outside Creativity the references are broken.
//! The catalog remembers the content hash of each original, so a file with
//! the same bytes found elsewhere in the project is the same asset: the
//! references are pointed at it.

use crate::catalog::Catalog;
use crate::sha256_hex;
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Project};
use std::path::Path;

/// Where a document uses a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub node: NodeId,
    pub node_name: String,
    /// `meta.local_image` or the property name.
    pub field: String,
    pub path: String,
}

pub const META_FIELD: &str = "meta.local_image";

/// Whether a text looks like a file of the project (avoids touching names,
/// code or anything else that is not a path).
fn is_project_path(s: &str) -> bool {
    s.starts_with("assets/") && Path::new(s).extension().is_some()
}

/// Every file reference of a document.
pub fn all_references(doc: &Document) -> Vec<Reference> {
    let mut out = Vec::new();
    for id in doc.walk() {
        let Some(n) = doc.get(&id) else { continue };
        let mut push = |field: &str, path: &str| out.push(Reference { node: n.id.clone(), node_name: n.name.clone(), field: field.into(), path: path.into() });
        if let Some(p) = n.meta.local_image.as_deref() {
            push(META_FIELD, p);
        }
        for (k, v) in &n.properties {
            if let Value::String(s) = v {
                if is_project_path(s) {
                    push(k, s);
                }
            }
        }
    }
    out
}

/// The references of a document to one file.
pub fn references(doc: &Document, rel_path: &str) -> Vec<Reference> {
    all_references(doc).into_iter().filter(|r| r.path == rel_path).collect()
}

/// The undoable change that points a document's references from one file
/// to another, or `None` when the document does not use it.
pub fn retarget(doc: &Document, from: &str, to: &str) -> Option<Command> {
    let refs = references(doc, from);
    if refs.is_empty() {
        return None;
    }
    let mut commands = Vec::new();
    let mut metas = std::collections::BTreeSet::new();
    for r in &refs {
        if r.field == META_FIELD {
            if metas.insert(r.node.clone()) {
                let mut meta = doc.get(&r.node)?.meta.clone();
                meta.local_image = Some(to.to_string());
                commands.push(Command::SetMeta { id: r.node.clone(), meta });
            }
        } else {
            commands.push(Command::SetProperty { id: r.node.clone(), property: r.field.clone(), value: Some(Value::String(to.to_string())) });
        }
    }
    let name = |p: &str| Path::new(p).file_name().and_then(|s| s.to_str()).unwrap_or(p).to_string();
    Some(Command::Group { label: format!("Mover {} a {}", name(from), to), commands })
}

/// What a move changed.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RelocateReport {
    pub from: String,
    pub to: String,
    /// Documents rewritten on disk (the ones the caller did not have open).
    pub documents: Vec<String>,
    pub references: usize,
}

fn check_target(project: &Project, from: &str, to: &str) -> Result<(), String> {
    if from == to {
        return Err("el destino es el mismo archivo".into());
    }
    if !to.starts_with("assets/") {
        return Err("los recursos viven dentro de la carpeta assets/ del proyecto".into());
    }
    let ext = |p: &str| Path::new(p).extension().map(|e| e.to_ascii_lowercase());
    if ext(from) != ext(to) {
        return Err("el nuevo nombre debe conservar la extensión del archivo".into());
    }
    let src = project.resolve(from).map_err(|e| e.to_string())?;
    let dst = project.resolve(to).map_err(|e| e.to_string())?;
    if !src.is_file() {
        return Err(format!("no existe «{from}»"));
    }
    if dst.exists() {
        return Err(format!("ya existe «{to}»"));
    }
    Ok(())
}

/// Move the file and its catalog entry. References are not touched: see
/// [`relocate`], or [`retarget`] for documents that are open in an editor.
pub fn move_file(project: &Project, catalog: &Catalog, from: &str, to: &str) -> Result<(), String> {
    check_target(project, from, to)?;
    let dst = project.resolve(to).map_err(|e| e.to_string())?;
    if let Some(dir) = dst.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::rename(project.resolve(from).map_err(|e| e.to_string())?, &dst).map_err(|e| format!("no se pudo mover «{from}»: {e}"))?;
    catalog.repath(from, to)
}

/// Move a file and rewrite every document that uses it, except the ones in
/// `open`: their editors must run [`retarget`] so the change joins their
/// history. Saves each rewritten document atomically.
pub fn relocate(project: &Project, catalog: &Catalog, from: &str, to: &str, open: &[DocumentId]) -> Result<RelocateReport, String> {
    check_target(project, from, to)?;
    // Read every document first: nothing moves if one cannot be read.
    let mut docs = Vec::new();
    for r in project.manifest.documents.iter().filter(|r| !open.contains(&r.document_id)) {
        docs.push(project.load_document(&r.document_id).map_err(|e| format!("{}: {e}", r.name))?);
    }
    move_file(project, catalog, from, to)?;
    let mut report = RelocateReport { from: from.into(), to: to.into(), ..Default::default() };
    for mut doc in docs {
        let Some(cmd) = retarget(&doc, from, to) else { continue };
        report.references += references(&doc, from).len();
        cmd.apply(&mut doc).map_err(|e| e.to_string())?;
        project.save_document(&doc).map_err(|e| e.to_string())?;
        report.documents.push(doc.name.clone());
    }
    Ok(report)
}

/// A reference whose file is not in the project any more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Broken {
    pub reference: Reference,
    /// The file with the same content found elsewhere in the project.
    pub found: Option<String>,
}

fn files_under(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            files_under(&p, root, out);
        } else if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// The broken references of some documents, each with the file of equal
/// content that replaces it when there is one (by the catalog's hash).
pub fn broken(project: &Project, catalog: &Catalog, docs: &[&Document]) -> Vec<Broken> {
    let missing: Vec<Reference> = docs.iter().flat_map(|d| all_references(d)).filter(|r| !project.resolve(&r.path).map(|p| p.is_file()).unwrap_or(false)).collect();
    if missing.is_empty() {
        return Vec::new();
    }
    let mut files = Vec::new();
    files_under(&project.root.join("assets"), &project.root, &mut files);
    let mut by_hash = std::collections::HashMap::new();
    for f in files {
        if let Ok(bytes) = std::fs::read(project.root.join(&f)) {
            by_hash.entry(sha256_hex(&bytes)).or_insert(f);
        }
    }
    missing
        .into_iter()
        .map(|r| {
            let found = catalog.by_path(&r.path).ok().flatten().and_then(|a| by_hash.get(&a.sha256).cloned());
            Broken { reference: r, found }
        })
        .collect()
}

/// Point the broken references of the documents not open in an editor at
/// the files found by [`broken`], and update the catalog. Returns the number
/// of references repaired and the paths that could not be found.
pub fn repair(project: &Project, catalog: &Catalog, open: &[DocumentId]) -> Result<(usize, Vec<String>), String> {
    let mut docs = Vec::new();
    for r in project.manifest.documents.iter().filter(|r| !open.contains(&r.document_id)) {
        docs.push(project.load_document(&r.document_id).map_err(|e| format!("{}: {e}", r.name))?);
    }
    let found = broken(project, catalog, &docs.iter().collect::<Vec<_>>());
    let mut lost: Vec<String> = found.iter().filter(|b| b.found.is_none()).map(|b| b.reference.path.clone()).collect();
    lost.sort();
    lost.dedup();
    let moves: std::collections::BTreeMap<String, String> = found.into_iter().filter_map(|b| Some((b.reference.path, b.found?))).collect();
    let mut repaired = 0;
    for mut doc in docs {
        let mut changed = false;
        for (from, to) in &moves {
            if let Some(cmd) = retarget(&doc, from, to) {
                repaired += references(&doc, from).len();
                cmd.apply(&mut doc).map_err(|e| e.to_string())?;
                changed = true;
            }
        }
        if changed {
            project.save_document(&doc).map_err(|e| e.to_string())?;
        }
    }
    for (from, to) in &moves {
        if catalog.by_path(to)?.is_none() {
            catalog.repath(from, to)?;
        }
    }
    Ok((repaired, lost))
}
