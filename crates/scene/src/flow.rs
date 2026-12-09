//! Whole operations shared by the app, the command line and MCP: each returns
//! what to execute and what to tell the user, and changes no document.

use crate::build::{self, Prepared};
use crate::import::{self, Asset};
use crate::scene::{self, Ctx};
use crate::xf::{Vec3, Xf};
use crate::{blender, contract, link, ops, studio};
use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{write_atomic, Design, Document, Node, Project};
use creativity_graphics::derive;
use std::path::{Path, PathBuf};

/// A file of any format that can be read, through Blender if needed.
pub fn read(path: &Path) -> Result<Asset, String> {
    if blender::converts(path) {
        blender::read(path)
    } else {
        import::read(path)
    }
}

pub fn file_name(p: &Path) -> String {
    p.file_name().and_then(|s| s.to_str()).unwrap_or("modelo").to_string()
}

pub fn stem(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("Modelo").to_string()
}

/// An import before it happens.
pub struct Plan {
    pub root: NodeId,
    pub command: Option<Command>,
    /// What will happen, in words.
    pub summary: Vec<String>,
    pub losses: Vec<String>,
    /// Contract errors it would bring.
    pub errors: Vec<String>,
    /// The scene after it.
    pub after: Document,
}

/// First import of a file, or a newer version of it over `root`.
pub fn plan(doc: &Document, ctx: &Ctx, p: &Prepared, source: &str, root: Option<&NodeId>, scale: f32) -> Result<Plan, String> {
    let names = |v: &[NodeId]| v.iter().filter_map(|i| doc.get(i)).map(|n| n.name.clone()).collect::<Vec<_>>();
    let list = |v: &[String]| format!("{}{}", v.iter().take(6).cloned().collect::<Vec<_>>().join(", "), if v.len() > 6 { format!(" y {} más", v.len() - 6) } else { String::new() });
    let mut summary = Vec::new();
    let (id, command, losses) = match root {
        Some(r) => {
            let re = build::reimport(doc, r, p, source)?;
            let kept: Vec<String> = re.kept.iter().filter_map(|(i, k)| Some(format!("{}.{k}", doc.get(i)?.name))).collect();
            for (what, v) in [
                ("Nuevo", re.added.clone()),
                ("Cambia", names(&re.changed)),
                ("Se quita", re.removed.clone()),
                ("Se conserva lo que editaste aquí", kept),
                ("Ya no está en el archivo, pero algo tuyo depende de ello", names(&re.held)),
            ] {
                if !v.is_empty() {
                    summary.push(format!("{what}: {}", list(&v)));
                }
            }
            if summary.is_empty() {
                summary.push("El archivo no trae cambios".into());
            }
            (r.clone(), re.command, re.losses)
        }
        None => {
            let (id, c) = build::place(p, source, scale, None);
            (id, Some(c), p.losses.clone())
        }
    };
    let mut after = doc.clone();
    let mut errors = Vec::new();
    if let Some(c) = &command {
        errors = contract::new_errors(doc, ctx, &id, c)?.into_iter().map(|f| f.message).collect();
        creativity_commands::expand(&after, c.clone()).and_then(|c| c.apply(&mut after)).map_err(|e| e.to_string())?;
    }
    let st = scene::stats(&after, ctx, &id, scene::profile(&after, &id));
    summary.push(format!("{} piezas, {} triángulos, {} texturas", st.parts, st.triangles, st.textures));
    summary.push(format!("Mide {:.2} × {:.2} × {:.2} studs", st.size[0], st.size[1], st.size[2]));
    Ok(Plan { root: id, command, summary, losses, errors, after })
}

/// Read a file and plan its import into a scene. A model that came from it
/// before (`onto`) is updated with its own scale unless one is given.
pub fn plan_file(doc: &Document, ctx: &Ctx, path: &Path, onto: Option<&NodeId>, scale: Option<f32>) -> Result<Plan, String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let root = match onto {
        Some(id) => Some(build::import_root(doc, id).ok_or("ese modelo no viene de un archivo")?),
        None => None,
    };
    let scale = scale.unwrap_or_else(|| root.as_ref().map_or(1.0, |r| build::scale_of_import(&doc.nodes[r])));
    if !(scale.is_finite() && scale > 0.0) {
        return Err("la escala debe ser mayor que cero".into());
    }
    let prep = build::prepare(project, &Catalog::open(project)?, ctx.meshes, &read(path)?, &stem(path), scale)?;
    plan(doc, ctx, &prep, &file_name(path), root.as_ref(), scale)
}

/// Refuse commands that would leave a scene malformed: unknown classes or
/// properties, wrong types, joints to nothing.
pub fn accept(doc: &Document, c: &Command) -> Result<(), String> {
    let mut after = doc.clone();
    creativity_commands::expand(&after, c.clone()).and_then(|c| c.apply(&mut after)).map_err(|e| e.to_string())?;
    let before = scene::check(doc);
    match scene::check(&after).into_iter().find(|p| !before.contains(p)) {
        Some((_, why)) => Err(why),
        None => Ok(()),
    }
}

/// A node by id, or by a name no other node has.
pub fn find(doc: &Document, name: &str) -> Result<NodeId, String> {
    let id = NodeId::from_raw(name);
    if doc.contains(&id) {
        return Ok(id);
    }
    let all: Vec<&Node> = doc.nodes.values().filter(|n| n.name == name).collect();
    if all.is_empty() {
        return Err(format!("no hay nada llamado «{name}»"));
    }
    // A model and something inside it often share a name.
    let outer = all.iter().find(|n| all.iter().all(|o| o.id == n.id || doc.is_ancestor(&n.id, &o.id)));
    outer.map(|n| n.id.clone()).ok_or_else(|| format!("hay {} llamados «{name}»: usa el id", all.len()))
}

/// What a scene holds at its top level, cameras aside.
pub fn subjects(doc: &Document) -> Vec<NodeId> {
    doc.roots.iter().filter(|r| doc.nodes[*r].class != "Render").cloned().collect()
}

/// Volumes of vector layers, standing on the floor.
pub fn extrude(doc: &Document, graphic: &Document, tokens: &Design, layers: &[NodeId], ctx: &Ctx, depth: Option<f64>, at: Vec3) -> Result<(NodeId, Command), String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let mut t = Node::new("MeshPart", "Volumen").prop("Material", Value::enum_item("Material", "SmoothPlastic")).prop("Bevel", Value::Number(0.08));
    if let Some(d) = depth {
        t = t.prop("Depth", Value::Number(d));
        creativity_graphics::schema::check_property("MeshPart", "Depth", &Value::Number(d))?;
    }
    let (id, c) = link::extrude(doc, graphic, tokens, layers, project, ctx.meshes, t, Xf::at(at))?;
    let mut d = doc.clone();
    c.clone().apply(&mut d).map_err(|e| e.to_string())?;
    let floor = ops::to_floor(&d, std::slice::from_ref(&id))?;
    Ok((id, Command::Group { label: "Extruir".into(), commands: vec![c, floor] }))
}

/// Show a camera's picture in an image of the interface.
pub fn show_render(ui: &Document, image: &NodeId, doc: &Document, ctx: &Ctx, camera: &NodeId) -> Result<Command, String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let n = ui.get(image).ok_or("no existe esa imagen")?;
    if !matches!(n.class.as_str(), "ImageLabel" | "ImageButton") {
        return Err(format!("«{}» no es una imagen", n.name));
    }
    let d = link::build_render(doc, ctx, camera)?;
    let cat = Catalog::open(project)?;
    cat.register(project, &d.rel_path)?;
    let mut trace = Vec::new();
    let commands = derive::assign(n, doc, &d, Some(&cat), &mut trace);
    derive::log(project, &trace)?;
    Ok(Command::Group { label: "Usar una imagen 3D".into(), commands })
}

/// GLB with the meshes of a scene Studio lacks, for its 3D Importer. `None`
/// when it lacks none.
pub fn save_meshes(doc: &Document, ctx: &Ctx, rep: &studio::Report) -> Result<Option<PathBuf>, String> {
    let mine: Vec<_> = rep.meshes.iter().filter(|m| doc.contains(&m.node)).cloned().collect();
    if mine.is_empty() {
        return Ok(None);
    }
    let bytes = studio::mesh_bundle(doc, ctx, &mine)?;
    save(ctx.project, &format!("{}-mallas.glb", derive::clean(&doc.name)), &bytes).map(Some)
}

/// Joints of a model for animation tools.
pub fn save_rig(doc: &Document, ctx: &Ctx, model: &NodeId) -> Result<(usize, PathBuf), String> {
    let r = crate::rig::read(doc, model)?;
    let json = serde_json::to_vec_pretty(&r).map_err(|e| e.to_string())?;
    let path = save(ctx.project, &format!("{}.rig.json", derive::clean(&doc.nodes[model].name)), &json)?;
    Ok((r.joints.len(), path))
}

/// A file in the project's exports folder.
fn save(project: Option<&Project>, name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let dir = project.ok_or("sin proyecto")?.root.join("exports");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let path = dir.join(name);
    write_atomic(&path, bytes).map_err(|e| e.to_string())?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::testing::{add, doc};

    #[test]
    fn nodes_are_found_by_id_or_by_a_name_that_is_not_ambiguous() {
        let mut d = doc();
        let m = add(&mut d, None, Node::new("Model", "Cofre"));
        let inner = add(&mut d, Some(&m), Node::new("Model", "Cofre"));
        let p = add(&mut d, Some(&inner), Node::new("Part", "Cofre"));
        add(&mut d, Some(&m), Node::new("Part", "Asa"));
        add(&mut d, Some(&m), Node::new("Part", "Asa"));
        assert_eq!(find(&d, "Cofre").unwrap(), m, "the outer model");
        assert_eq!(find(&d, &p.to_string()).unwrap(), p);
        assert!(find(&d, "Asa").unwrap_err().contains("usa el id"));
        assert!(find(&d, "x").is_err());
    }
}
