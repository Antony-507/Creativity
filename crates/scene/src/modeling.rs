//! Phase 6 mesh editing. An edit never changes the source file: it writes a
//! new mesh named after its content and points the part at it, so undo goes
//! back to the previous file and other parts that share the source keep it.

use crate::mesh::Mesh;
use crate::scene::{canonical, mesh_hash, Meshes};
use creativity_commands::Command;
use creativity_core::{NodeId, Value, Vector3};
use creativity_document::{write_atomic, Document, Project};
use creativity_graphics::schema::{get, vec3};

/// Write an edited mesh next to the derived files and return its path.
pub fn store(project: &Project, meshes: &Meshes, source: &str, mesh: Mesh, what: &str) -> Result<String, String> {
    let hash = mesh_hash(&mesh);
    let stem = std::path::Path::new(source).file_stem().and_then(|s| s.to_str()).unwrap_or("malla");
    // A file that is already an edit keeps the original name, not a chain of suffixes.
    let stem = stem.split("-ext-").next().unwrap_or(stem);
    let rel = format!("assets/derived/{}-{what}-{}.glb", creativity_graphics::derive::clean(stem), &hash[..12]);
    let path = project.resolve(&rel).map_err(|e| e.to_string())?;
    if !path.exists() {
        write_atomic(&path, &canonical(&mesh, &crate::scene::tag(&hash))).map_err(|e| e.to_string())?;
    }
    meshes.insert(&rel, mesh);
    Ok(rel)
}

/// Extrude faces of a `MeshPart`'s mesh. Face numbers are those of the mesh
/// file (before modifiers). The part grows with the geometry, so the faces
/// that did not move stay the same size in studs.
pub fn extrude(doc: &Document, project: &Project, meshes: &Meshes, part: &NodeId, faces: &[usize], distance: f32) -> Result<(String, Command), String> {
    let n = doc.get(part).ok_or("la pieza no existe")?;
    if n.class != "MeshPart" {
        return Err(format!("{} es {}: solo se pueden editar las caras de un MeshPart", n.name, n.class));
    }
    let rel = get(n, "Mesh");
    let src = meshes.source(Some(project), &rel)?;
    let out = src.extrude_faces(faces, distance)?;
    let (before, after) = (src.size(), out.size());
    let size = vec3(n, "Size");
    let k = |s: f32, b: f32, a: f32| if b > 1e-6 { s * a / b } else { s };
    let new_size = Vector3::new(k(size.x, before.x, after.x), k(size.y, before.y, after.y), k(size.z, before.z, after.z));
    let file = store(project, meshes, &rel, out, "ext")?;
    let set = |p: &str, v: Value| Command::SetProperty { id: part.clone(), property: p.into(), value: Some(v) };
    Ok((file.clone(), Command::Group { label: format!("Extruir {} caras de {}", faces.len(), n.name), commands: vec![set("Mesh", Value::String(file)), set("Size", Value::Vector3(new_size))] }))
}
