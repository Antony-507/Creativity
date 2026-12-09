//! What Studio and other programs receive: the UI and the scenes as one tree
//! of Roblox instances, files for a manual import, and Studio's changes
//! brought back.

use crate::glb::{self, Item, Material};
use crate::scene::{parts, profile, scale_of, surface, target, texture_file, under, world, Ctx, MAPS};
use crate::xf::Xf;
use creativity_assets::{sha256_hex, Catalog};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{write_atomic, AssetLink, Document, Node, Project};
use creativity_graphics::schema::{cframe, class, color, flag, get, num, vec3};
use creativity_roblox::is_base_part;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

pub const MESH: &str = "Mesh";
pub const MODEL: &str = "Model";

/// A mesh that Studio does not have yet.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissingMesh {
    pub node: NodeId,
    pub name: String,
    /// Name it carries in files and in Studio.
    pub tag: String,
    pub hash: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct MissingTexture {
    pub node: NodeId,
    pub name: String,
    pub map: &'static str,
    pub rel: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub meshes: Vec<MissingMesh>,
    pub textures: Vec<MissingTexture>,
    /// Files that could not be read, and things Studio will show differently.
    pub problems: Vec<(NodeId, String)>,
}

impl Report {
    pub fn complete(&self) -> bool {
        self.meshes.is_empty() && self.textures.is_empty() && self.problems.is_empty()
    }
}

fn asset_uri(id: u64) -> Value {
    Value::Content(format!("rbxassetid://{id}"))
}

/// Published mesh with this content.
pub fn mesh_link(catalog: Option<&Catalog>, hash: &str) -> Option<u64> {
    catalog?.links_for(hash).ok()?.into_iter().filter(|l| l.asset_type == MESH).max_by_key(|l| l.uploaded_at_unix).map(|l| l.asset_id)
}

/// Published image of a file. An `Image` is preferred over an older `Decal`.
pub fn image_link(catalog: Option<&Catalog>, project: Option<&Project>, rel: &str) -> Option<u64> {
    let bytes = std::fs::read(project?.resolve(rel).ok()?).ok()?;
    let l = catalog?.links_for(&sha256_hex(&bytes)).ok()?;
    l.iter().filter(|l| l.asset_type == "Image").max_by_key(|l| l.uploaded_at_unix).or(l.iter().find(|l| l.asset_type == "Decal")).map(|l| l.asset_id)
}

/// Biggest side Studio can publish from pixels (an `EditableImage`).
pub const STUDIO_IMAGE_SIDE: u32 = 1024;

/// An image as Studio's plugin publishes it: RGBA pixels, at most
/// [`STUDIO_IMAGE_SIDE`] a side, known by the SHA-256 of the file.
#[derive(Clone, Debug, PartialEq)]
pub struct StudioImage {
    pub hash: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    /// RGBA, base64.
    pub rgba: String,
}

/// Pixels of a project image for Studio to publish.
pub fn studio_image(project: &Project, rel: &str) -> Result<StudioImage, String> {
    use base64::Engine;
    let bytes = std::fs::read(project.resolve(rel).map_err(|e| e.to_string())?).map_err(|e| format!("{rel}: {e}"))?;
    let mut img = image::load_from_memory(&bytes).map_err(|e| format!("{rel}: {e}"))?;
    if img.width().max(img.height()) > STUDIO_IMAGE_SIDE {
        img = img.resize(STUDIO_IMAGE_SIDE, STUDIO_IMAGE_SIDE, image::imageops::FilterType::Lanczos3);
    }
    let px = img.to_rgba8();
    let name = std::path::Path::new(rel).file_stem().and_then(|s| s.to_str()).unwrap_or("imagen").to_string();
    Ok(StudioImage { hash: sha256_hex(&bytes), name, width: px.width(), height: px.height(), rgba: base64::engine::general_purpose::STANDARD.encode(px.as_raw()) })
}

/// Remember an image Studio published, so the files with these bytes are sent
/// with its id from now on.
pub fn link_image(catalog: &Catalog, hash: &str, rel: &str, asset_id: u64, owner: &str) -> Result<(), String> {
    if asset_id == 0 {
        return Err("Studio no dio un identificador".into());
    }
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    catalog.put_link(&AssetLink { source_hash: hash.into(), asset_type: "Image".into(), owner: owner.into(), asset_id, local_path: rel.into(), uploaded_at_unix: at })
}

/// Properties of a part that Studio receives, written out even when they have
/// the default value: Studio's defaults are not Creativity's.
fn part_props(n: &Node, x: Xf) -> BTreeMap<String, Value> {
    let mut p = BTreeMap::new();
    let spec = creativity_roblox::class_spec(&n.class).expect("a part");
    let def = class(&n.class).expect("a part");
    for prop in def.groups.iter().flat_map(|g| g.iter()) {
        if spec.property(prop.name).is_some() && prop.name != "CFrame" {
            p.insert(prop.name.to_string(), n.get(prop.name).cloned().unwrap_or_else(|| prop.value()));
        }
    }
    p.insert("CFrame".into(), Value::CFrame(x.into()));
    p
}

/// Add a scene to the document that is sent. `with_meshes` false leaves parts
/// whose mesh is not published out of it.
pub fn flatten_into(out: &mut Document, doc: &Document, ctx: &Ctx, catalog: Option<&Catalog>) -> Report {
    let mut rep = Report::default();
    let mut skipped: BTreeSet<NodeId> = BTreeSet::new();
    for id in doc.walk() {
        let n = &doc.nodes[&id];
        let x = world(doc, &id);
        if n.class == "Render" {
            continue;
        }
        let left_out = n.parent.as_ref().is_some_and(|p| skipped.contains(p));
        if left_out {
            skipped.insert(id.clone());
            // Its textures are still needed once the mesh is there.
            if n.class != "SurfaceAppearance" {
                continue;
            }
        }
        let mut m = Node::new(&n.class, &n.name);
        m.id = id.clone();
        match n.class.as_str() {
            "Model" => {
                m.properties.insert("WorldPivot".into(), Value::CFrame(x.into()));
            }
            "Part" | "MeshPart" => {
                m.properties = part_props(n, x);
                if n.class == "MeshPart" {
                    match ctx.meshes.shown(ctx.project, n, profile(doc, &id)) {
                        Ok(s) => match mesh_link(catalog, &s.hash) {
                            Some(a) => {
                                m.properties.insert("MeshId".into(), asset_uri(a));
                            }
                            None => {
                                rep.meshes.push(MissingMesh { node: id.clone(), name: n.name.clone(), tag: s.tag(), hash: s.hash.clone() });
                                skipped.insert(id);
                                continue;
                            }
                        },
                        Err(e) => {
                            rep.problems.push((id.clone(), format!("{}: {e}", n.name)));
                            skipped.insert(id);
                            continue;
                        }
                    }
                }
            }
            "SurfaceAppearance" => {
                let t = color(n, "Color");
                m.properties.insert("Color".into(), Value::Color3(t));
                m.properties.insert("AlphaMode".into(), Value::enum_item("AlphaMode", &get(n, "AlphaMode")));
                for (f, map) in MAPS {
                    match texture_file(ctx, n, f, profile(doc, &id)) {
                        Ok(Some(rel)) => match image_link(catalog, ctx.project, &rel) {
                            Some(a) => {
                                m.properties.insert(map.into(), asset_uri(a));
                            }
                            None => rep.textures.push(MissingTexture { node: id.clone(), name: n.name.clone(), map, rel }),
                        },
                        Ok(None) => {}
                        Err(e) => rep.problems.push((id.clone(), format!("{}: {e}", n.name))),
                    }
                }
            }
            "Attachment" | "Bone" => {
                m.properties.insert("CFrame".into(), Value::CFrame(cframe(n, "CFrame")));
            }
            "WeldConstraint" | "Motor6D" => {
                for p in ["Part0", "Part1"] {
                    if let Some(t) = target(doc, n, p) {
                        m.properties.insert(p.into(), Value::Ref(t));
                    }
                }
                m.properties.insert("Enabled".into(), Value::Bool(flag(n, "Enabled")));
                if n.class == "Motor6D" {
                    for p in ["C0", "C1"] {
                        m.properties.insert(p.into(), Value::CFrame(cframe(n, p)));
                    }
                }
            }
            _ => continue,
        }
        if left_out {
            continue;
        }
        let parent = n.parent.clone();
        if let Err(e) = out.insert(m, parent, None) {
            rep.problems.push((id.clone(), format!("{}: {e}", n.name)));
            skipped.insert(id);
        }
    }
    rep
}

/// The whole project as Studio sees it: the UI plus every scene.
pub fn flatten(ui: &Document, scenes: &[&Document], ctx: &Ctx, catalog: Option<&Catalog>) -> (Document, Report) {
    let mut out = ui.clone();
    let mut rep = Report::default();
    for s in scenes {
        let r = flatten_into(&mut out, s, ctx, catalog);
        rep.meshes.extend(r.meshes);
        rep.textures.extend(r.textures);
        rep.problems.extend(r.problems);
    }
    (out, rep)
}

/// Same, reading the scenes from the project. Scenes in `open` are used
/// instead of their files, which may be older.
pub fn gather(ui: &Document, open: &[&Document], ctx: &Ctx) -> Result<(Document, Report), String> {
    let project = ctx.project.ok_or("sin proyecto")?;
    let mut loaded = Vec::new();
    for r in project.scenes() {
        if !open.iter().any(|d| d.document_id == r.document_id) {
            loaded.push(project.load_document(&r.document_id).map_err(|e| format!("{}: {e}", r.name))?);
        }
    }
    let mut all: Vec<&Document> = open.to_vec();
    all.extend(&loaded);
    let cat = Catalog::open(project).ok();
    Ok(flatten(ui, &all, ctx, cat.as_ref()))
}

/// Remember meshes Studio reported. Returns how many were new.
pub fn link_meshes(catalog: &Catalog, wanted: &[MissingMesh], reported: &[(String, u64)], owner: &str) -> Result<usize, String> {
    let mut n = 0;
    let mut done = BTreeSet::new();
    for (name, id) in reported {
        for w in wanted.iter().filter(|w| &w.tag == name) {
            if *id == 0 || !done.insert(w.hash.clone()) {
                continue;
            }
            let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            catalog.put_link(&AssetLink { source_hash: w.hash.clone(), asset_type: MESH.into(), owner: owner.into(), asset_id: *id, local_path: w.tag.clone(), uploaded_at_unix: at })?;
            n += 1;
        }
    }
    Ok(n)
}

/// A change made in Studio, as a change to the scene. Transforms come in world
/// space; apply them parents first ([`depth`]).
pub fn adopt(doc: &Document, id: &NodeId, key: &str, value: Option<&Value>) -> Option<Command> {
    let n = doc.get(id)?;
    let set = |p: &str, v: Value| Some(Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) });
    match (n.class.as_str(), key, value?) {
        ("Model", "WorldPivot", Value::CFrame(c)) => set("CFrame", crate::ops::cf(under(doc, n.parent.as_ref(), Xf::from(*c)))),
        ("Part" | "MeshPart", "CFrame", Value::CFrame(c)) => set("CFrame", crate::ops::cf(under(doc, n.parent.as_ref(), Xf::from(*c)))),
        (_, "MeshId" | "ColorMap" | "NormalMap" | "MetalnessMap" | "RoughnessMap", _) => None,
        (_, "$name", Value::String(s)) => Some(Command::Rename { id: id.clone(), name: s.clone() }),
        (c, k, v) => creativity_graphics::schema::check_property(c, k, v).ok().and_then(|_| set(k, v.clone())),
    }
}

pub fn depth(doc: &Document, id: &NodeId) -> usize {
    crate::scene::ancestors(doc, id).len()
}

// ---- files ----------------------------------------------------------------

fn bytes_of(ctx: &Ctx, rel: &str) -> Option<Vec<u8>> {
    std::fs::read(ctx.project?.resolve(rel).ok()?).ok()
}

/// A part's material for glTF, with roughness and metalness packed together.
pub fn material(doc: &Document, ctx: &Ctx, n: &Node) -> Result<Material, String> {
    let c = color(n, "Color");
    let mut m = Material {
        name: n.name.clone(),
        color: [crate::build::to_linear(c.r), crate::build::to_linear(c.g), crate::build::to_linear(c.b), 1.0 - num(n, "Transparency") as f32],
        roughness: 0.8,
        double_sided: n.class == "MeshPart" && flag(n, "DoubleSided"),
        ..Material::default()
    };
    m.blend = m.color[3] < 0.999;
    let Some(s) = surface(doc, n) else {
        return Ok(m);
    };
    m.name = s.name.clone();
    let p = profile(doc, &n.id);
    let file = |f: &str| texture_file(ctx, s, f, p);
    if let Some(rel) = file("ColorFile")? {
        let t = color(s, "Color");
        m.color = [crate::build::to_linear(t.r), crate::build::to_linear(t.g), crate::build::to_linear(t.b), m.color[3]];
        m.blend |= get(s, "AlphaMode") == "Transparency" && ctx.images.get(ctx.project, &rel).is_some_and(|i| i.pixels().any(|p| p[3] < 250));
        m.color_map = bytes_of(ctx, &rel);
    }
    m.normal_map = file("NormalFile")?.and_then(|r| bytes_of(ctx, &r));
    let image = |f: &str| -> Result<_, String> { Ok(file(f)?.and_then(|r| ctx.images.get(ctx.project, &r))) };
    let (r, me) = (image("RoughnessFile")?, image("MetalnessFile")?);
    if let Some(any) = r.as_ref().or(me.as_ref()) {
        let (w, h) = (any.width(), any.height());
        let px = |i: &Option<std::sync::Arc<image::RgbaImage>>, x: u32, y: u32, d: u8| i.as_ref().map_or(d, |i| i.get_pixel(x * i.width() / w, y * i.height() / h)[0]);
        let pack = image::RgbaImage::from_fn(w, h, |x, y| image::Rgba([255, px(&r, x, y, 204), px(&me, x, y, 0), 255]));
        m.rough_metal = Some(creativity_graphics::render::png(&pack)?);
        (m.roughness, m.metallic) = (1.0, 1.0);
    }
    Ok(m)
}

/// Files of a model for other programs: GLB and OBJ as seen here.
pub fn export(doc: &Document, ctx: &Ctx, roots: &[NodeId], path: &std::path::Path) -> Result<Vec<PathBuf>, String> {
    export_scaled(doc, ctx, roots, path, 1.0)
}

/// Studs to meters for other engines.
pub const STUD_METERS: f32 = 0.28;

/// Like [`export`], with every size and position multiplied by `factor`.
pub fn export_scaled(doc: &Document, ctx: &Ctx, roots: &[NodeId], path: &std::path::Path, factor: f32) -> Result<Vec<PathBuf>, String> {
    let ids: Vec<NodeId> = roots.iter().flat_map(|r| parts(doc, r)).collect();
    if ids.is_empty() {
        return Err("no hay piezas que exportar".into());
    }
    let mut shown = Vec::new();
    for id in &ids {
        let n = &doc.nodes[id];
        let s = ctx.meshes.shown(ctx.project, n, profile(doc, id)).map_err(|e| format!("{}: {e}", n.name))?;
        if s.mesh.triangles.is_empty() {
            return Err(format!("{}: la malla no tiene caras", n.name));
        }
        shown.push((n, s));
    }
    let mut items = Vec::new();
    for (n, s) in &shown {
        let mut at = world(doc, &n.id);
        at.p *= factor;
        items.push(Item { name: n.name.clone(), mesh: &s.mesh, scale: scale_of(n, &s.mesh) * factor, at, material: Some(material(doc, ctx, n)?) });
    }
    match path.extension().and_then(|e| e.to_str()).map(str::to_lowercase).as_deref() {
        Some("glb") => {
            write_atomic(path, &glb::write(&items)).map_err(|e| e.to_string())?;
            Ok(vec![path.into()])
        }
        Some("obj") => {
            let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("modelo").to_string();
            let mtl = format!("{}.mtl", creativity_graphics::derive::clean(&stem));
            let mut out = vec![path.to_path_buf()];
            // Textures next to the OBJ, one file per distinct content.
            let mut names: BTreeMap<String, String> = BTreeMap::new();
            let mut maps = BTreeMap::new();
            for (i, it) in items.iter_mut().enumerate() {
                let Some(m) = it.material.as_mut() else {
                    continue;
                };
                // OBJ shares materials by name; keep each part's own.
                m.name = format!("{}-{}", creativity_graphics::derive::clean(&m.name), i + 1);
                let Some(b) = m.color_map.as_ref() else {
                    continue;
                };
                let ext = if creativity_assets::detect_image(b) == Some("image/jpeg") { "jpg" } else { "png" };
                let k = names.len() + 1;
                let name = names.entry(sha256_hex(b)).or_insert_with(|| format!("{}-{k}.{ext}", creativity_graphics::derive::clean(&stem))).clone();
                let to = path.with_file_name(&name);
                if !out.contains(&to) {
                    write_atomic(&to, b).map_err(|e| e.to_string())?;
                    out.push(to);
                }
                maps.insert(m.name.clone(), name);
            }
            let (o, m) = glb::write_obj(&items, &mtl, &maps);
            write_atomic(path, o.as_bytes()).map_err(|e| e.to_string())?;
            write_atomic(&path.with_file_name(&mtl), m.as_bytes()).map_err(|e| e.to_string())?;
            out.push(path.with_file_name(&mtl));
            Ok(out)
        }
        _ => Err("la exportación admite .glb y .obj".into()),
    }
}

/// One GLB with the meshes Studio lacks, each named after its content, for the
/// 3D Importer. Meshes used twice are written once.
pub fn mesh_bundle(doc: &Document, ctx: &Ctx, missing: &[MissingMesh]) -> Result<Vec<u8>, String> {
    let mut seen = BTreeSet::new();
    let mut shown = Vec::new();
    for m in missing {
        if let Some(n) = doc.get(&m.node).filter(|_| seen.insert(m.hash.clone())) {
            shown.push((m, ctx.meshes.shown(ctx.project, n, profile(doc, &n.id))?));
        }
    }
    if shown.is_empty() {
        return Err("no hay mallas pendientes".into());
    }
    // Side by side, so they can be told apart.
    let mut x = 0.0;
    let items: Vec<Item> = shown
        .iter()
        .map(|(m, s)| {
            let w = s.mesh.size().x;
            let at = Xf::at(crate::xf::Vec3::X * (x + w / 2.0));
            x += w + 1.0;
            Item { name: m.tag.clone(), mesh: &s.mesh, scale: crate::xf::Vec3::ONE, at, material: None }
        })
        .collect();
    Ok(glb::write(&items))
}

/// The scene as `.rbxmx`: complete only if every mesh is published.
pub fn rbxmx(doc: &Document, ctx: &Ctx, catalog: Option<&Catalog>) -> Result<(Vec<u8>, Vec<String>, Report), String> {
    let mut out = Document::new_scene(doc.project_id.clone(), &doc.name);
    let rep = flatten_into(&mut out, doc, ctx, catalog);
    if out.nodes.values().all(|n| !is_base_part(&n.class)) {
        let why = if rep.meshes.is_empty() { "no hay piezas".to_string() } else { format!("{} mallas sin publicar; súbelas o impórtalas primero", rep.meshes.len()) };
        return Err(format!("no hay nada que exportar: {why}"));
    }
    let (b, mut w) = creativity_roblox::export_rbxmx(&out)?;
    w.extend(rep.meshes.iter().map(|m| format!("{}: malla sin publicar, omitida", m.name)));
    w.extend(rep.textures.iter().map(|m| format!("{}: {} sin publicar, omitido", m.name, m.map)));
    w.extend(rep.problems.iter().map(|p| p.1.clone()));
    Ok((b, w, rep))
}

/// What Roblox will draw differently from the preview.
pub fn differences(doc: &Document, root: &NodeId) -> Vec<String> {
    let mut out = BTreeSet::new();
    for id in parts(doc, root) {
        let n = &doc.nodes[&id];
        let m = get(n, "Material");
        if surface(doc, n).is_none() && !matches!(m.as_str(), "Plastic" | "SmoothPlastic" | "Neon") {
            out.insert(format!("Material {m}: Studio usa su propia textura; aquí se ve un acabado liso"));
        }
        if m == "ForceField" {
            out.insert("ForceField: la animación solo se ve en Studio".into());
        }
        if num(n, "Reflectance") > 0.0 {
            out.insert("Reflejo: aquí se aproxima con el cielo neutro".into());
        }
        if n.class == "MeshPart" && get(n, "RenderFidelity") != "Precise" {
            out.insert("Detalle a distancia: Studio simplifica la malla al alejarse".into());
        }
        if n.class == "MeshPart" && vec3(n, "Size").to_array().iter().any(|s| *s < 0.05) {
            out.insert("Piezas de menos de 0,05 studs: Studio las ensancha".into());
        }
    }
    out.insert("Luz: Studio usa la iluminación del lugar (Lighting), no la de esta vista".into());
    out.into_iter().collect()
}
