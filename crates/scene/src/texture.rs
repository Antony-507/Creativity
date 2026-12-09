//! Phase 6: a graphic document is the color map of a material.
//!
//! A `SurfaceAppearance` follows one output of a graphic (its paint layers,
//! shapes and images). Painting the graphic, or painting on the surface of the
//! mesh, changes that graphic; «Actualizar» then rebuilds the output and moves
//! only the materials that use it to the new file. Nothing else in the scene
//! is touched, and every change is one undoable command.

use crate::mesh::Mesh;
use crate::render::Hit;
use crate::scene::{profile, scale_of, world, Ctx};
use crate::xf::Vec3;
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value};
use creativity_document::{Design, Document, GraphicRef, Node, Project};
use creativity_graphics::derive::{self, Derived};
use creativity_graphics::render::Images;
use creativity_graphics::schema::vec2;
use creativity_graphics::{geom, ops as gops};

/// The map a graphic paints. Normal, metalness and roughness stay separate files.
pub const MAP: &str = "ColorFile";

/// Materials of the scene that show an output of this graphic.
pub fn consumers<'a>(scene: &'a Document, graphic: &'a Document) -> Vec<&'a Node> {
    scene.nodes.values().filter(|n| n.class == "SurfaceAppearance").filter(|n| n.meta.graphic.as_ref().is_some_and(|g| g.document == graphic.document_id)).collect()
}

/// The output a material can follow: the first one of the artboard, or a new
/// PNG output when it has none.
pub fn output_of(graphic: &Document, board: &NodeId) -> Result<(NodeId, Option<Command>), String> {
    let b = graphic.get(board).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    if let Some(o) = b.children.iter().filter_map(|c| graphic.get(c)).find(|c| c.class == "Output") {
        return Ok((o.id.clone(), None));
    }
    let width = vec2(b, "Size").x.round().max(1.0) as f64;
    let out = Node::new("Output", "Textura").prop("Width", Value::Number(width));
    let id = out.id.clone();
    Ok((id, Some(Command::CreateNode { node: out, parent: Some(board.clone()), index: None })))
}

/// Make a material show a built output of a graphic.
pub fn link(scene: &Document, surface: &NodeId, graphic: &Document, d: &Derived) -> Result<Command, String> {
    let n = scene.get(surface).filter(|n| n.class == "SurfaceAppearance").ok_or("el material no existe")?;
    let mut meta = n.meta.clone();
    meta.graphic = Some(GraphicRef { document: graphic.document_id.clone(), output: d.recipe.clone(), hash: d.hash.clone() });
    meta.local_image = Some(d.rel_path.clone());
    Ok(Command::Group {
        label: format!("Pintar {} con {}", n.name, graphic.name),
        commands: vec![Command::SetMeta { id: n.id.clone(), meta }, Command::SetProperty { id: n.id.clone(), property: MAP.into(), value: Some(Value::String(d.rel_path.clone())) }],
    })
}

/// Stop following the graphic; the material keeps the file it shows.
pub fn unlink(scene: &Document, surface: &NodeId) -> Option<Command> {
    let n = scene.get(surface)?;
    let mut meta = n.meta.clone();
    meta.graphic.take()?;
    Some(Command::SetMeta { id: n.id.clone(), meta })
}

/// Materials whose graphic changed since they were updated. `tokens` are the
/// project's design tokens (kept in the UI document).
pub fn stale(scene: &Document, graphic: &Document, tokens: &Design, project: &Project, images: &Images) -> Vec<NodeId> {
    consumers(scene, graphic)
        .into_iter()
        .filter(|n| {
            let g = n.meta.graphic.as_ref().unwrap();
            derive::planned(graphic, tokens, project, images, &g.output).is_some_and(|p| p.hash != g.hash)
        })
        .map(|n| n.id.clone())
        .collect()
}

/// Rebuild the outputs the scene uses and move only the changed materials to
/// the new files. `None` when every material is up to date.
pub fn update(scene: &Document, graphic: &Document, tokens: &Design, project: &Project, images: &Images) -> Result<Option<Command>, String> {
    let users = consumers(scene, graphic);
    let mut used: Vec<NodeId> = users.iter().map(|n| n.meta.graphic.as_ref().unwrap().output.clone()).filter(|o| graphic.get(o).is_some()).collect();
    used.sort();
    used.dedup();
    if used.is_empty() {
        return Ok(None);
    }
    let built = derive::build(graphic, tokens, project, images, Some(&used), &mut |_, _| Ok(()))?;
    let mut commands = Vec::new();
    for n in users {
        let g = n.meta.graphic.as_ref().unwrap();
        if let Some(d) = built.iter().find(|d| d.recipe == g.output && d.hash != g.hash) {
            if let Command::Group { commands: c, .. } = link(scene, &n.id, graphic, d)? {
                commands.extend(c);
            }
        }
    }
    Ok((!commands.is_empty()).then(|| Command::Group { label: format!("Actualizar texturas de {}", graphic.name), commands }))
}

/// Texture coordinate of a point of a face, by barycentric interpolation.
/// `local` is in the mesh's own space. `None` for meshes without UV.
pub fn uv_at(mesh: &Mesh, face: usize, local: Vec3) -> Option<[f32; 2]> {
    let t = *mesh.triangles.get(face)?;
    if mesh.uvs.is_empty() {
        return None;
    }
    let [a, b, c] = t.map(|i| mesh.pos(i));
    let (v0, v1, v2) = (b - a, c - a, local - a);
    let (d00, d01, d11, d20, d21) = (v0.dot(v0), v0.dot(v1), v1.dot(v1), v2.dot(v0), v2.dot(v1));
    let den = d00 * d11 - d01 * d01;
    if den.abs() < 1e-12 {
        return None;
    }
    let v = (d11 * d20 - d01 * d21) / den;
    let w = (d00 * d21 - d01 * d20) / den;
    let u = 1.0 - v - w;
    let [ta, tb, tc] = t.map(|i| mesh.uvs[i as usize]);
    Some([ta[0] * u + tb[0] * v + tc[0] * w, ta[1] * u + tb[1] * v + tc[1] * w])
}

/// Texture coordinate under a pick on the scene.
pub fn uv_of_hit(doc: &Document, ctx: &Ctx, hit: &Hit) -> Option<[f32; 2]> {
    let n = doc.get(&hit.id)?;
    let s = ctx.meshes.shown(ctx.project, n, profile(doc, &hit.id)).ok()?;
    let local = world(doc, &hit.id).inv().point(hit.at) / scale_of(n, &s.mesh);
    uv_at(&s.mesh, hit.face, local)
}

/// A round dab of paint at a texture coordinate of the artboard. UVs outside
/// 0..1 repeat, as the texture does on the surface.
pub fn paint(graphic: &Document, board: &NodeId, uv: [f32; 2], radius: f32, color: Color3) -> Result<(NodeId, Command), String> {
    let b = graphic.get(board).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    let size = vec2(b, "Size");
    let (x, y) = (uv[0].rem_euclid(1.0) * size.x, uv[1].rem_euclid(1.0) * size.y);
    let path = geom::parse(&format!("M {x} {y} L {} {y}", x + 0.01))?;
    let dab = Node::new("Stroke", "Pincelada").prop("Width", Value::Number((radius * 2.0).max(0.1) as f64)).prop("Color", Value::Color3(color));
    // Every dab goes to the same paint layer, so the surface keeps one layer to edit.
    let layer = b.children.iter().filter_map(|c| graphic.get(c)).find(|c| c.class == "Paint" && !c.meta.locked).map(|c| c.id.clone());
    Ok(gops::stroke(graphic, layer.as_ref(), board, &path, None, dab))
}

/// Materials of the scene that use a given file for their color map.
pub fn using(scene: &Document, rel: &str) -> Vec<NodeId> {
    scene.nodes.values().filter(|n| n.class == "SurfaceAppearance" && n.get(MAP).and_then(Value::as_str) == Some(rel)).map(|n| n.id.clone()).collect()
}
