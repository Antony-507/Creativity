//! Links between documents (plan §6.4): a volume remembers the vector layer it
//! comes from, and a picture of a scene is an output that UI images can show.
//! Order of an update: graphic, then scenes that extrude it, then the UI.

use crate::ops::{self, set};
use crate::render;
use crate::scene::{mesh_hash, profile, scale_of, surface, tag, texture_file, world, Ctx, Meshes, MAPS};
use crate::shape;
use crate::xf::{v3, vector3, Vec3, Xf};
use creativity_assets::{sha256_hex, Catalog};
use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value};
use creativity_document::{write_atomic, Design, Document, GraphicRef, Node, Project};
use creativity_graphics::derive::{self, Derived, Update};
use creativity_graphics::geom;
use creativity_graphics::schema::{color, flag, get, num, vec3};
use std::collections::BTreeSet;

/// Space left between stacked layers, so they do not fight for the same depth.
const LAYER_GAP: f32 = 0.02;

/// Parts of a scene that come from a layer of this graphic.
pub fn extrusions<'a>(scene: &'a Document, graphic: &'a Document) -> impl Iterator<Item = (&'a Node, &'a GraphicRef)> {
    derive::consumers(scene, graphic).filter(|(n, _)| n.class == "MeshPart")
}

pub fn can_extrude(graphic: &Document, layer: &NodeId) -> bool {
    graphic.get(layer).is_some_and(|n| matches!(n.class.as_str(), "Rectangle" | "Ellipse" | "Polygon" | "Path" | "Text" | "Boolean") && !geom::outline(graphic, n).is_empty())
}

struct Volume {
    mesh: crate::mesh::Mesh,
    /// Center of the layer in the artboard, in studs, Y up.
    center: [f64; 2],
    color: Option<Color3>,
    hash: String,
}

/// `resolved` is the graphic with the project's tokens applied.
fn volume(resolved: &Document, layer: &NodeId, part: &Node) -> Result<Volume, String> {
    let n = resolved.get(layer).ok_or("la capa ya no existe en el gráfico")?;
    let k = 1.0 / num(part, "PixelsPerStud");
    let tf = geom::to_artboard(resolved, layer);
    let path = tf * geom::outline(resolved, n);
    let shapes = geom::shapes(&path, geom::even_odd(n));
    if shapes.is_empty() {
        return Err(format!("{}: no encierra ningún área", n.name));
    }
    let mut m = crate::mesh::Mesh::default();
    for s in &shapes {
        let cs: Vec<Vec<[f64; 2]>> = s
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut v: Vec<[f64; 2]> = c.iter().map(|p| [p[0] * k, -p[1] * k]).collect();
                let area: f64 = (0..v.len())
                    .map(|i| {
                        let (a, b) = (v[i], v[(i + 1) % v.len()]);
                        a[0] * b[1] - b[0] * a[1]
                    })
                    .sum();
                if (area > 0.0) != (i == 0) {
                    v.reverse();
                }
                v
            })
            .collect();
        m.append(&shape::extrude(&cs, num(part, "Depth") as f32, num(part, "Bevel") as f32).map_err(|e| format!("{}: {e}", n.name))?);
    }
    let c = m.recenter();
    let paint = (get(n, "Fill") != "None" && flag(part, "LinkColor")).then(|| color(n, "Color"));
    let hash = sha256_hex(format!("{}|{paint:?}", mesh_hash(&m)).as_bytes());
    Ok(Volume { mesh: m, center: [c.x as f64, c.y as f64], color: paint, hash })
}

pub(crate) fn store(project: &Project, meshes: &Meshes, name: &str, m: &crate::mesh::Mesh) -> Result<String, String> {
    let hash = mesh_hash(m);
    let rel = format!("assets/derived/{}-{}.glb", derive::clean(name), &hash[..12]);
    let path = project.resolve(&rel).map_err(|e| e.to_string())?;
    if !path.exists() {
        write_atomic(&path, &crate::scene::canonical(m, &tag(&hash))).map_err(|e| e.to_string())?;
    }
    meshes.retry();
    Ok(rel)
}

/// Give volume to vector layers: one part per layer, stacked in their order,
/// inside a model when there are several.
#[allow(clippy::too_many_arguments)]
pub fn extrude(scene: &Document, graphic: &Document, tokens: &Design, layers: &[NodeId], project: &Project, meshes: &Meshes, template: Node, at: Xf) -> Result<(NodeId, Command), String> {
    let resolved = derive::resolved(graphic, tokens, "");
    let order = graphic.walk();
    // Walk order is paint order: the last layer is in front.
    let mut layers: Vec<&NodeId> = layers.iter().filter(|l| can_extrude(graphic, l)).collect();
    layers.sort_by_key(|l| order.iter().position(|o| &o == l));
    if layers.is_empty() {
        return Err("elige capas vectoriales con área (formas, trazados, texto o booleanos)".into());
    }
    let mut made = Vec::new();
    for l in &layers {
        let mut n = template.clone();
        n.id = NodeId::new();
        n.name = graphic.nodes[*l].name.clone();
        let v = volume(&resolved, l, &n)?;
        let rel = store(project, meshes, &n.name, &v.mesh)?;
        n = n.prop("Mesh", Value::String(rel)).prop("Size", Value::Vector3(vector3(v.mesh.size())));
        if let Some(c) = v.color {
            n = n.prop("Color", Value::Color3(c));
        }
        n.meta.graphic = Some(GraphicRef { document: graphic.document_id.clone(), output: (*l).clone(), hash: v.hash });
        made.push((n, v.center));
    }
    let mid = |i: usize| (made.iter().map(|m| m.1[i]).fold(f64::MAX, f64::min) + made.iter().map(|m| m.1[i]).fold(f64::MIN, f64::max)) / 2.0;
    let (mx, my) = (mid(0), mid(1));
    let depth = num(&template, "Depth") as f32;
    let single = made.len() == 1;
    let model = Node::new("Model", &graphic.name);
    let root = if single { made[0].0.id.clone() } else { model.id.clone() };
    let mut out = Vec::new();
    if !single {
        out.push(Command::CreateNode { node: model.prop("CFrame", ops::cf(at)), parent: None, index: Some(scene.roots.len()) });
    }
    for (i, (n, c)) in made.into_iter().enumerate() {
        let here = Xf::at(Vec3::new((c[0] - mx) as f32, (c[1] - my) as f32, i as f32 * (depth * 0.5 + LAYER_GAP)));
        let (n, p) = if single { (n.prop("CFrame", ops::cf(at)), None) } else { (n.prop("CFrame", ops::cf(here)), Some(root.clone())) };
        out.push(Command::CreateNode { node: n, parent: p, index: None });
    }
    Ok((root, Command::Group { label: "Extruir".into(), commands: out }))
}

#[derive(Default)]
pub struct Reextrude {
    pub command: Option<Command>,
    pub changed: Vec<NodeId>,
    /// Parts whose layer is gone or no longer has an area; they keep their
    /// last shape.
    pub problems: Vec<(NodeId, String)>,
}

/// Redo the parts whose layer, color or extrusion settings changed. Their
/// place, material and everything else the artist set stays.
pub fn reextrude(scene: &Document, graphic: &Document, tokens: &Design, project: &Project, meshes: &Meshes) -> Result<Reextrude, String> {
    let resolved = derive::resolved(graphic, tokens, "");
    let mut up = Reextrude::default();
    let mut out = Vec::new();
    for (n, g) in extrusions(scene, graphic) {
        // Instances follow their main.
        if n.meta.source.is_some() && !["Mesh", "Depth", "Bevel", "PixelsPerStud"].iter().any(|p| n.meta.overrides.contains(*p)) {
            continue;
        }
        let v = match volume(&resolved, &g.output, n) {
            Ok(v) => v,
            Err(e) => {
                up.problems.push((n.id.clone(), e));
                continue;
            }
        };
        if v.hash == g.hash {
            continue;
        }
        let rel = store(project, meshes, &n.name, &v.mesh)?;
        // A part the artist resized keeps its proportion to the vector.
        let k = meshes.source(Some(project), &get(n, "Mesh")).map_or(Vec3::ONE, |m| scale_of(n, &m));
        let size = v.mesh.size() * k;
        if get(n, "Mesh") != rel {
            out.push(set(&n.id, "Mesh", Value::String(rel)));
        }
        if !size.abs_diff_eq(v3(vec3(n, "Size")), 1e-5) {
            out.push(set(&n.id, "Size", Value::Vector3(vector3(size))));
        }
        if let Some(c) = v.color.filter(|c| *c != color(n, "Color")) {
            out.push(set(&n.id, "Color", Value::Color3(c)));
        }
        let mut meta = n.meta.clone();
        meta.graphic = Some(GraphicRef { hash: v.hash, ..g.clone() });
        out.push(Command::SetMeta { id: n.id.clone(), meta });
        up.changed.push(n.id.clone());
    }
    if !out.is_empty() {
        up.command = Some(Command::Group { label: format!("Actualizar volúmenes de {}", graphic.name), commands: out });
    }
    Ok(up)
}

/// Parts that no longer match their layer.
pub fn outdated(scene: &Document, graphic: &Document, tokens: &Design) -> Vec<NodeId> {
    let resolved = derive::resolved(graphic, tokens, "");
    extrusions(scene, graphic).filter(|(n, g)| volume(&resolved, &g.output, n).map_or(true, |v| v.hash != g.hash)).map(|(n, _)| n.id.clone()).collect()
}

// ---- pictures -------------------------------------------------------------

pub fn renders(doc: &Document) -> Vec<&Node> {
    doc.roots.iter().filter_map(|i| doc.get(i)).filter(|n| n.class == "Render").collect()
}

/// Hash of everything that decides how a picture looks.
fn picture_hash(doc: &Document, ctx: &Ctx, r: &Node) -> Result<String, String> {
    let mut all = vec![serde_json::json!([render::VERSION, r.properties])];
    let roots = render::shown_by(doc, r);
    let ids = render::visible_parts(doc, &roots);
    if ids.is_empty() {
        return Err(format!("{}: no hay nada que mostrar", r.name));
    }
    for id in ids {
        let n = &doc.nodes[&id];
        let p = profile(doc, &id);
        let m = ctx.meshes.shown(ctx.project, n, p).map_err(|e| format!("{}: {e}", n.name))?;
        let props = ["Size", "Color", "Material", "Transparency", "CastShadow", "DoubleSided"].map(|k| n.get(k));
        let skin = surface(doc, n).map(|s| {
            let maps = MAPS.map(|(f, _)| ctx.images.get(ctx.project, &get(s, f)).map(|i| sha256_hex(i.as_raw())));
            (["Color", "AlphaMode", "NormalY"].map(|k| s.get(k)), maps, s.meta.editor_hidden)
        });
        let x = world(doc, &id);
        all.push(serde_json::json!([m.hash, x.p.to_array(), x.q.to_array(), props, skin]));
    }
    Ok(sha256_hex(serde_json::Value::Array(all).to_string().as_bytes()))
}

/// Render one camera to a file named after its content, reusing it if there.
pub fn build_render(doc: &Document, ctx: &Ctx, id: &NodeId) -> Result<Derived, String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let r = doc.get(id).filter(|n| n.class == "Render").ok_or("no es una cámara")?;
    let hash = picture_hash(doc, ctx, r)?;
    let rel = format!("assets/derived/{}-{}-{}.png", derive::clean(&doc.name), derive::clean(&r.name), &hash[..12]);
    let path = project.resolve(&rel).map_err(|e| e.to_string())?;
    if !path.exists() {
        let img = render::picture(doc, ctx, r)?;
        write_atomic(&path, &creativity_graphics::render::png(&img)?).map_err(|e| e.to_string())?;
    }
    Ok(Derived {
        recipe: id.clone(),
        name: format!("{} / {}", doc.name, r.name),
        artboard: id.clone(),
        hash,
        bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        rel_path: rel,
        width: num(r, "Width").round() as u32,
        height: num(r, "Height").round() as u32,
        region: None,
        slice: None,
        losses: Vec::new(),
    })
}

/// Render what the UI shows of a scene and plan the change of its images.
pub fn update_images(ui: &Document, scene: &Document, ctx: &Ctx) -> Result<(Update, Vec<Derived>), String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let used: BTreeSet<NodeId> = derive::consumers(ui, scene).map(|(_, g)| g.output.clone()).filter(|o| scene.contains(o)).collect();
    let mut made = Vec::new();
    let cat = Catalog::open(project)?;
    for id in used {
        let d = build_render(scene, ctx, &id)?;
        cat.register(project, &d.rel_path)?;
        made.push(d);
    }
    Ok((derive::relink(ui, scene, &made, Some(&cat)), made))
}

/// Images of the UI whose picture of this scene is out of date.
pub fn outdated_images(ui: &Document, scene: &Document, ctx: &Ctx) -> Vec<NodeId> {
    derive::consumers(ui, scene).filter(|(_, g)| scene.get(&g.output).is_none_or(|r| picture_hash(scene, ctx, r).map_or(true, |h| h != g.hash))).map(|(n, _)| n.id.clone()).collect()
}

/// Every texture a model sends, built.
pub fn textures(doc: &Document, ctx: &Ctx, root: &NodeId) -> Vec<(NodeId, &'static str, Result<String, String>)> {
    let mut out = Vec::new();
    for id in crate::scene::parts(doc, root) {
        let Some(s) = surface(doc, &doc.nodes[&id]) else {
            continue;
        };
        for (f, map) in MAPS {
            match texture_file(ctx, s, f, profile(doc, &id)) {
                Ok(Some(rel)) => out.push((s.id.clone(), map, Ok(rel))),
                Ok(None) => {}
                Err(e) => out.push((s.id.clone(), map, Err(e))),
            }
        }
    }
    out
}
