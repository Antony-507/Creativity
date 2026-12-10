//! Linked outputs (plan §6.3, C020): a graphic's outputs become files named
//! after their content, and the images that show them are updated as one
//! undoable change, with a trace of what changed and why.

use crate::geom;
use crate::render::{self, Images, Source};
use crate::schema::{get, is_layer, num, vec2};
use creativity_assets::{sha256_hex, Catalog};
use creativity_commands::Command;
use creativity_core::{NodeId, Value, Vector2};
use creativity_document::{write_atomic, Design, Document, GraphicRef, Node, Project};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;

/// Raise when the renderer changes what it draws, so old files are redone.
const RENDERER: u32 = 1;

/// Where a consumer finds its picture inside a file.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Region {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

#[derive(Clone, Debug, Serialize)]
pub struct Derived {
    /// Output, or atlas item, that images refer to.
    pub recipe: NodeId,
    pub name: String,
    pub artboard: NodeId,
    /// Content of the file plus the region inside it.
    pub hash: String,
    pub rel_path: String,
    pub width: u32,
    pub height: u32,
    pub bytes: u64,
    /// Only for atlas items.
    pub region: Option<Region>,
    /// Nine-slice center in pixels of the picture.
    pub slice: Option<[f32; 4]>,
    pub losses: Vec<String>,
}

impl Derived {
    /// Video memory once loaded, uncompressed.
    pub fn memory(&self) -> u64 {
        self.width as u64 * self.height as u64 * 4
    }
}

/// The document with project tokens and one simulated state applied.
pub fn resolved(doc: &Document, tokens: &Design, state: &str) -> Document {
    let mut d = doc.clone();
    for n in d.nodes.values_mut() {
        for (prop, token) in &n.meta.bindings {
            if let Some(v) = tokens.resolve(token).filter(|v| crate::schema::check_property(&n.class, prop, v).is_ok()) {
                n.properties.insert(prop.clone(), v.clone());
            }
        }
    }
    for o in doc.design.scenarios.iter().filter(|s| s.name == state).flat_map(|s| &s.overrides) {
        if let Some(n) = d.get_mut(&o.node) {
            n.properties.insert(o.property.clone(), o.value.clone());
        }
    }
    d
}

/// Hash of everything that decides how an artboard looks at a size.
pub fn look_hash(resolved: &Document, artboard: &NodeId, extra: &str, src: &Source) -> String {
    let mut parts: Vec<serde_json::Value> = vec![serde_json::json!([RENDERER, extra])];
    for id in resolved.subtree(artboard) {
        let n = &resolved.nodes[&id];
        if !is_layer(&n.class) && !matches!(n.class.as_str(), "Stroke" | "Artboard") {
            continue;
        }
        let mut props = n.properties.clone();
        if n.class == "Artboard" {
            // Moving an artboard around the canvas changes nothing.
            props.remove("Position");
            props.remove("SliceMin");
            props.remove("SliceMax");
        }
        let file = n.meta.local_image.as_ref().map(|rel| match src.images.get(src.project, rel) {
            Some(i) => format!("{}x{}:{}", i.width(), i.height(), sha256_hex(i.as_raw())),
            None => "missing".into(),
        });
        let font = (n.class == "Text").then(|| crate::text::fingerprint(&get(n, "Font")));
        let depth = n.children.iter().filter(|c| resolved.get(c).is_some_and(|c| c.class != "Output")).count();
        parts.push(serde_json::json!([n.class, props, n.meta.editor_hidden, file, font, depth]));
    }
    sha256_hex(serde_json::Value::Array(parts).to_string().as_bytes())
}

pub fn outputs(doc: &Document) -> Vec<&Node> {
    doc.walk().into_iter().filter_map(|i| doc.nodes.get(&i)).filter(|n| n.class == "Output").collect()
}

pub fn atlases(doc: &Document) -> Vec<&Node> {
    doc.walk().into_iter().filter_map(|i| doc.nodes.get(&i)).filter(|n| n.class == "Atlas").collect()
}

/// Recipes an image can show: PNG and JPEG outputs, and atlas items.
pub fn recipes(doc: &Document) -> Vec<&Node> {
    doc.walk().into_iter().filter_map(|i| doc.nodes.get(&i)).filter(|n| (n.class == "Output" && !crate::schema::is_vector(&get(n, "Format"))) || n.class == "AtlasItem").collect()
}

/// "Icono / 256" style label.
pub fn label(doc: &Document, recipe: &NodeId) -> String {
    let Some(n) = doc.get(recipe) else {
        return "salida eliminada".into();
    };
    let parent = n.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.name.as_str()).unwrap_or("");
    format!("{parent} / {}", n.name)
}

pub fn clean(s: &str) -> String {
    let t: String = s.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
    if t.trim_matches('-').is_empty() {
        "salida".into()
    } else {
        t
    }
}

/// Path and hash an output would have now, without drawing it.
struct Plan {
    hash: String,
    rel: String,
    resolved: Document,
    artboard: NodeId,
    width: u32,
}

fn plan_output(doc: &Document, tokens: &Design, out: &Node, src: &Source) -> Result<Plan, String> {
    let artboard = out.parent.clone().ok_or("la salida no está en una mesa de trabajo")?;
    let board = doc.get(&artboard).ok_or("la mesa de trabajo no existe")?;
    let (format, state, width) = (get(out, "Format"), get(out, "State"), num(out, "Width").round() as u32);
    if !state.is_empty() && !doc.design.scenarios.iter().any(|s| s.name == state) {
        return Err(format!("{}: el estado «{state}» no existe", out.name));
    }
    let resolved = resolved(doc, tokens, &state);
    let quality = if format == "Jpeg" { num(out, "Quality") as u8 } else { 0 };
    let hash = look_hash(&resolved, &artboard, &format!("{format}:{width}:{quality}"), src);
    let ext = match format.as_str() {
        "Jpeg" => "jpg",
        "Svg" => "svg",
        "Eps" => "eps",
        _ => "png",
    };
    let rel = format!("assets/derived/{}-{}-{}.{ext}", clean(&board.name), clean(&out.name), &hash[..12]);
    Ok(Plan { hash, rel, resolved, artboard, width })
}

fn encode(p: &Plan, format: &str, quality: u8, src: &Source) -> Result<(Vec<u8>, Vec<String>), String> {
    if format == "Svg" {
        let (s, l) = crate::svg::export(&p.resolved, &p.artboard, p.width, src)?;
        return Ok((s.into_bytes(), l));
    }
    if format == "Eps" {
        return crate::eps::export(&p.resolved, &p.artboard, src);
    }
    let img = render::artboard(&p.resolved, &p.artboard, p.width, src)?;
    Ok((if format == "Jpeg" { render::jpeg(&img, quality)? } else { render::png(&img)? }, Vec::new()))
}

fn slice_of(board: &Node, width: u32) -> Option<[f32; 4]> {
    let (a, b) = (vec2(board, "SliceMin"), vec2(board, "SliceMax"));
    let s = vec2(board, "Size");
    (b.x > a.x && b.y > a.y && s.x > 0.0).then(|| {
        let k = width as f32 / s.x;
        [a.x, a.y, b.x.min(s.x), b.y.min(s.y)].map(|v| (v * k).round())
    })
}

/// Build one output, reusing the file if it already exists.
pub fn build_output(doc: &Document, tokens: &Design, project: &Project, images: &Images, id: &NodeId) -> Result<Derived, String> {
    let src = Source { project: Some(project), images };
    let out = doc.get(id).filter(|n| n.class == "Output").ok_or("no es una salida")?;
    let p = plan_output(doc, tokens, out, &src)?;
    let path = project.resolve(&p.rel).map_err(|e| e.to_string())?;
    let mut losses = Vec::new();
    if !path.exists() {
        let (bytes, l) = encode(&p, &get(out, "Format"), num(out, "Quality") as u8, &src)?;
        losses = l;
        write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
    }
    let board = doc.get(&p.artboard).ok_or("la mesa de trabajo no existe")?;
    let (width, height) = render::size_for(board, p.width);
    let slice = slice_of(board, width);
    Ok(Derived {
        recipe: id.clone(),
        name: label(doc, id),
        artboard: p.artboard.clone(),
        hash: sha256_hex(format!("{}{slice:?}", p.hash).as_bytes()),
        bytes: std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
        rel_path: p.rel,
        width,
        height,
        region: None,
        slice,
        losses,
    })
}

/// Shelf packing in the items' order. Returns regions and the total size.
pub fn pack(sizes: &[(u32, u32)], max_w: u32, pad: u32) -> Result<(Vec<Region>, u32, u32), String> {
    let (mut x, mut y, mut shelf, mut w) = (pad, pad, 0, 0);
    let mut out = Vec::new();
    for (iw, ih) in sizes {
        if iw + pad * 2 > max_w {
            return Err(format!("una imagen de {iw} px no cabe en un atlas de {max_w} px"));
        }
        if x + iw + pad > max_w {
            x = pad;
            y += shelf + pad;
            shelf = 0;
        }
        out.push(Region { x, y, w: *iw, h: *ih });
        x += iw + pad;
        w = w.max(x);
        shelf = shelf.max(*ih);
    }
    let h = y + shelf + pad;
    if h > render::MAX_SIDE {
        return Err(format!("el atlas mediría {h} px de alto"));
    }
    Ok((out, w.max(1), h.max(1)))
}

struct AtlasItem {
    id: NodeId,
    board: NodeId,
    resolved: Document,
    size: (u32, u32),
    region: Region,
    slice: Option<[f32; 4]>,
    /// Hash of the whole sheet plus this region: the sheet is what gets
    /// published, so any change in it counts.
    hash: String,
}

/// Contents of an atlas, its size and its file, without drawing it.
#[allow(clippy::type_complexity)]
fn plan_atlas(doc: &Document, tokens: &Design, id: &NodeId, src: &Source) -> Result<(Vec<AtlasItem>, (u32, u32), String), String> {
    let atlas = doc.get(id).filter(|n| n.class == "Atlas").ok_or("no es un atlas")?;
    let mut items = Vec::new();
    let mut looks = Vec::new();
    for item in atlas.children.iter().filter_map(|c| doc.get(c)) {
        let board = NodeId::from_raw(get(item, "Artboard"));
        let node = doc.get(&board).filter(|n| n.class == "Artboard").ok_or(format!("{}: su mesa de trabajo ya no existe", item.name))?;
        let state = get(item, "State");
        if !state.is_empty() && !doc.design.scenarios.iter().any(|s| s.name == state) {
            return Err(format!("{}: el estado «{state}» no existe", item.name));
        }
        let resolved = resolved(doc, tokens, &state);
        let width = num(item, "Width").round() as u32;
        looks.push(look_hash(&resolved, &board, &format!("Png:{width}:0"), src));
        let region = Region { x: 0, y: 0, w: 0, h: 0 };
        items.push(AtlasItem { id: item.id.clone(), board, resolved, size: render::size_for(node, width), region, slice: slice_of(node, width), hash: String::new() });
    }
    let sizes: Vec<(u32, u32)> = items.iter().map(|i| i.size).collect();
    let (regions, w, h) = pack(&sizes, num(atlas, "MaxSize").round() as u32, num(atlas, "Padding").round() as u32)?;
    let key: Vec<String> = looks.iter().zip(&regions).map(|(l, r)| format!("{l}@{r:?}")).collect();
    let file = sha256_hex(format!("{w}x{h}:{}", key.join("|")).as_bytes());
    for (i, r) in items.iter_mut().zip(regions) {
        i.region = r;
        i.hash = sha256_hex(format!("{file}{r:?}{:?}", i.slice).as_bytes());
    }
    Ok((items, (w, h), format!("assets/derived/{}-{}.png", clean(&atlas.name), &file[..12])))
}

/// Build an atlas: one file, one `Derived` per item.
pub fn build_atlas(doc: &Document, tokens: &Design, project: &Project, images: &Images, id: &NodeId) -> Result<Vec<Derived>, String> {
    let src = Source { project: Some(project), images };
    let (items, (w, h), rel) = plan_atlas(doc, tokens, id, &src)?;
    if items.is_empty() {
        return Ok(Vec::new());
    }
    let path = project.resolve(&rel).map_err(|e| e.to_string())?;
    if !path.exists() {
        let mut sheet = image::RgbaImage::new(w, h);
        for i in &items {
            let img = render::artboard(&i.resolved, &i.board, i.size.0, &src)?;
            image::imageops::replace(&mut sheet, &img, i.region.x as i64, i.region.y as i64);
        }
        write_atomic(&path, &render::png(&sheet)?).map_err(|e| e.to_string())?;
    }
    let bytes = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    Ok(items
        .into_iter()
        .map(|i| Derived { name: label(doc, &i.id), recipe: i.id, artboard: i.board, hash: i.hash, rel_path: rel.clone(), width: w, height: h, bytes, region: Some(i.region), slice: i.slice, losses: Vec::new() })
        .collect())
}

/// Build the recipes of a graphic. `only` limits the work to those.
pub fn build(doc: &Document, tokens: &Design, project: &Project, images: &Images, only: Option<&[NodeId]>, progress: &mut dyn FnMut(f32, &str) -> Result<(), String>) -> Result<Vec<Derived>, String> {
    let wanted = |id: &NodeId| only.is_none_or(|o| o.contains(id));
    let outs: Vec<&Node> = outputs(doc).into_iter().filter(|n| wanted(&n.id)).collect();
    let ats: Vec<&Node> = atlases(doc).into_iter().filter(|a| a.children.iter().any(wanted)).collect();
    let total = (outs.len() + ats.len()).max(1) as f32;
    let mut out = Vec::new();
    for (i, n) in outs.iter().enumerate() {
        progress(i as f32 / total, &n.name)?;
        out.push(build_output(doc, tokens, project, images, &n.id)?);
    }
    for (i, a) in ats.iter().enumerate() {
        progress((outs.len() + i) as f32 / total, &a.name)?;
        out.extend(build_atlas(doc, tokens, project, images, &a.id)?.into_iter().filter(|d| wanted(&d.recipe)));
    }
    Ok(out)
}

/// Images of the UI that show an output of this graphic.
pub fn consumers<'a>(ui: &'a Document, graphic: &'a Document) -> impl Iterator<Item = (&'a Node, &'a GraphicRef)> {
    ui.nodes.values().filter_map(|n| n.meta.graphic.as_ref().map(|g| (n, g))).filter(move |(_, g)| g.document == graphic.document_id)
}

/// What a recipe would produce now.
pub struct Planned {
    pub hash: String,
    pub rel_path: String,
    /// Size of the file, and of the picture in it (atlas regions are smaller).
    pub file: (u32, u32),
    pub shown: (u32, u32),
}

/// Plan of a recipe without drawing it.
pub fn planned(doc: &Document, tokens: &Design, project: &Project, images: &Images, recipe: &NodeId) -> Option<Planned> {
    let src = Source { project: Some(project), images };
    let n = doc.get(recipe)?;
    match n.class.as_str() {
        "Output" => {
            let p = plan_output(doc, tokens, n, &src).ok()?;
            let size = render::size_for(doc.get(&p.artboard)?, p.width);
            let slice = slice_of(doc.get(&p.artboard)?, size.0);
            Some(Planned { hash: sha256_hex(format!("{}{slice:?}", p.hash).as_bytes()), rel_path: p.rel, file: size, shown: size })
        }
        "AtlasItem" => {
            let (items, sheet, rel) = plan_atlas(doc, tokens, n.parent.as_ref()?, &src).ok()?;
            items.into_iter().find(|i| &i.id == recipe).map(|i| Planned { hash: i.hash, rel_path: rel, file: sheet, shown: i.size })
        }
        _ => None,
    }
}

/// One line per updated image: what it showed, what it shows, and from where.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Trace {
    pub at: u64,
    pub graphic: String,
    pub graphic_revision: u64,
    pub output: String,
    pub node: String,
    pub node_name: String,
    pub from: Option<String>,
    pub to: String,
    /// The published image that is kept until the new one is uploaded.
    pub keeps_image: Option<String>,
}

pub struct Update {
    /// `None` when every image is up to date.
    pub command: Option<Command>,
    pub trace: Vec<Trace>,
    /// Images whose output no longer exists.
    pub orphans: Vec<NodeId>,
    /// Images left as they were because their region or nine-slice only fits
    /// the published file; they change once the new file is uploaded.
    pub waiting: Vec<(NodeId, String)>,
}

/// Commands that make the UI's images show `derived`.
pub fn relink(ui: &Document, graphic: &Document, derived: &[Derived], catalog: Option<&Catalog>) -> Update {
    let by: BTreeMap<&NodeId, &Derived> = derived.iter().map(|d| (&d.recipe, d)).collect();
    let mut up = Update { command: None, trace: Vec::new(), orphans: Vec::new(), waiting: Vec::new() };
    let mut commands = Vec::new();
    for (n, g) in consumers(ui, graphic) {
        match by.get(&g.output) {
            Some(d) if d.hash != g.hash => {
                let old = n.get("Image").and_then(Value::as_str).unwrap_or("");
                let coupled = d.region.is_some() || d.slice.is_some() || n.get("SliceCenter").is_some();
                let new_file = n.meta.local_image.as_deref() != Some(&d.rel_path);
                if coupled && new_file && !old.is_empty() && catalog.and_then(|c| published(c, &d.rel_path, old)).is_none() {
                    up.waiting.push((n.id.clone(), d.rel_path.clone()));
                } else {
                    commands.extend(assign(n, graphic, d, catalog, &mut up.trace));
                }
            }
            Some(_) => {}
            None if graphic.get(&g.output).is_none() => up.orphans.push(n.id.clone()),
            None => {}
        }
    }
    if !commands.is_empty() {
        up.command = Some(Command::Group { label: format!("Actualizar usos de {}", graphic.name), commands });
    }
    up
}

/// Make one image show an output. Used to place it and to update it.
pub fn assign(n: &Node, graphic: &Document, d: &Derived, catalog: Option<&Catalog>, trace: &mut Vec<Trace>) -> Vec<Command> {
    let mut meta = n.meta.clone();
    let from = meta.local_image.replace(d.rel_path.clone());
    let same_output = meta.graphic.as_ref().is_some_and(|g| g.output == d.recipe);
    meta.graphic = Some(GraphicRef { document: graphic.document_id.clone(), output: d.recipe.clone(), hash: d.hash.clone() });
    let set = |p: &str, v: Option<Value>| Command::SetProperty { id: n.id.clone(), property: p.into(), value: v };
    let mut out = vec![Command::SetMeta { id: n.id.clone(), meta }];
    let mut put = |p: &str, v: Option<Value>| {
        if n.get(p) != v.as_ref() {
            out.push(set(p, v));
        }
    };
    let two = |x: u32, y: u32| Some(Value::Vector2(Vector2 { x: x as f32, y: y as f32 }));
    put("ImageRectOffset", d.region.and_then(|r| two(r.x, r.y)));
    put("ImageRectSize", d.region.and_then(|r| two(r.w, r.h)));
    if let Some([x0, y0, x1, y1]) = d.slice {
        put("ScaleType", Some(Value::enum_item("ScaleType", "Slice")));
        put("SliceCenter", Some(Value::Rect(creativity_core::Rect { min: Vector2 { x: x0, y: y0 }, max: Vector2 { x: x1, y: y1 } })));
    } else if n.get("SliceCenter").is_some() {
        put("SliceCenter", None);
        put("ScaleType", None);
    }
    // The published image: the new content's if it was uploaded for the same
    // owner; otherwise keep the old one until it is, unless it shows
    // something else.
    let old = n.get("Image").and_then(Value::as_str).unwrap_or("").to_string();
    let published = catalog.and_then(|c| published(c, &d.rel_path, &old));
    match &published {
        Some(id) => put("Image", Some(Value::Content(id.clone()))),
        None if !same_output => put("Image", None),
        None => {}
    }
    trace.push(Trace {
        at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_secs()).unwrap_or(0),
        graphic: graphic.document_id.to_string(),
        graphic_revision: graphic.revision,
        output: d.recipe.to_string(),
        node: n.id.to_string(),
        node_name: n.name.clone(),
        from,
        to: d.rel_path.clone(),
        keeps_image: (published.is_none() && same_output && !old.is_empty()).then_some(old),
    });
    out
}

/// ID already published for a file, for the owner of the image shown now.
fn published(c: &Catalog, rel: &str, old_image: &str) -> Option<String> {
    let hash = c.by_path(rel).ok()??.sha256;
    let links = c.links_for(&hash).ok()?;
    let owner = old_image.strip_prefix("rbxassetid://").and_then(|i| i.parse().ok()).and_then(|id| c.owner_of(id).ok().flatten());
    let l = match owner {
        Some(o) => links.into_iter().find(|l| l.owner == o),
        None if links.len() == 1 => links.into_iter().next(),
        None => None,
    }?;
    Some(format!("rbxassetid://{}", l.asset_id))
}

/// Whether the published image is of an older file than the one shown here.
pub fn outdated_upload(c: &Catalog, n: &Node) -> bool {
    let (Some(rel), Some(id)) = (&n.meta.local_image, n.get("Image").and_then(Value::as_str).and_then(|i| i.strip_prefix("rbxassetid://")).and_then(|i| i.parse().ok())) else {
        return false;
    };
    let Ok(Some(rec)) = c.by_path(rel) else {
        return false;
    };
    // Only images this project uploaded are known.
    matches!(c.owner_of(id), Ok(Some(_))) && c.links_for(&rec.sha256).is_ok_and(|l| !l.iter().any(|l| l.asset_id == id))
}

/// Append to the project's trace of updates.
pub fn log(project: &Project, trace: &[Trace]) -> Result<(), String> {
    if trace.is_empty() {
        return Ok(());
    }
    let dir = project.root.join("journal");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let mut f = std::fs::OpenOptions::new().create(true).append(true).open(dir.join("derivados.jsonl")).map_err(|e| e.to_string())?;
    for t in trace {
        writeln!(f, "{}", serde_json::to_string(t).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn read_log(project: &Project) -> Vec<Trace> {
    let Ok(s) = std::fs::read_to_string(project.root.join("journal/derivados.jsonl")) else {
        return Vec::new();
    };
    s.lines().filter_map(|l| serde_json::from_str(l).ok()).collect()
}

/// Build what the UI uses, register the files and plan the update.
pub fn update(ui: &Document, graphic: &Document, project: &Project, images: &Images) -> Result<(Update, Vec<Derived>), String> {
    let mut used: Vec<NodeId> = consumers(ui, graphic).map(|(_, g)| g.output.clone()).filter(|o| graphic.get(o).is_some()).collect();
    used.sort();
    used.dedup();
    let derived = build(graphic, &ui.design, project, images, Some(&used), &mut |_, _| Ok(()))?;
    let cat = Catalog::open(project)?;
    for d in &derived {
        cat.register(project, &d.rel_path)?;
    }
    Ok((relink(ui, graphic, &derived, Some(&cat)), derived))
}

/// Every output and atlas to `exports/<graphic>/`, with a manifest.
pub fn export_all(doc: &Document, tokens: &Design, project: &Project, images: &Images, progress: &mut dyn FnMut(f32, &str) -> Result<(), String>) -> Result<(std::path::PathBuf, usize), String> {
    let derived = build(doc, tokens, project, images, None, progress)?;
    if derived.is_empty() {
        return Err("este gráfico no tiene salidas".into());
    }
    let dir = project.root.join("exports").join(clean(&doc.name));
    let mut files: BTreeMap<String, &str> = BTreeMap::new();
    let mut entries = Vec::new();
    for d in &derived {
        let src = project.resolve(&d.rel_path).map_err(|e| e.to_string())?;
        let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png");
        // One file per atlas; readable names for the rest.
        let base = match (&d.region, doc.get(&d.recipe).and_then(|n| n.parent.as_ref()).and_then(|p| doc.get(p))) {
            (Some(_), Some(atlas)) => clean(&atlas.name),
            _ => clean(&d.name.replace(" / ", "-")),
        };
        let mut name = format!("{base}.{ext}");
        let mut k = 2;
        while files.get(&name.to_lowercase()).is_some_and(|f| *f != d.rel_path) {
            name = format!("{base}-{k}.{ext}");
            k += 1;
        }
        if files.insert(name.to_lowercase(), &d.rel_path).is_none() {
            let bytes = std::fs::read(&src).map_err(|e| e.to_string())?;
            write_atomic(&dir.join(&name), &bytes).map_err(|e| e.to_string())?;
        }
        entries.push(
            serde_json::json!({ "file": name, "output": d.recipe, "name": d.name, "width": d.width, "height": d.height, "bytes": d.bytes, "hash": d.hash, "region": d.region, "slice": d.slice, "losses": d.losses }),
        );
    }
    let manifest = serde_json::json!({ "graphic": doc.name, "document": doc.document_id, "revision": doc.revision, "files": entries });
    write_atomic(&dir.join("manifest.json"), &serde_json::to_vec_pretty(&manifest).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    Ok((dir, files.len()))
}

/// A thumbnail of any artboard, for lists.
pub fn thumbnail(doc: &Document, tokens: &Design, project: &Project, images: &Images, artboard: &NodeId, side: u32) -> Option<image::RgbaImage> {
    let n = doc.get(artboard)?;
    let r = geom::artboard_rect(n);
    let w = if r.width() >= r.height() { side as f64 } else { side as f64 * r.width() / r.height() };
    render::artboard(&resolved(doc, tokens, ""), artboard, w.round() as u32, &Source { project: Some(project), images }).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packing_keeps_order_and_never_overlaps() {
        let sizes = [(60, 40), (60, 20), (30, 90), (100, 10)];
        let (r, w, h) = pack(&sizes, 128, 2).unwrap();
        for (i, a) in r.iter().enumerate() {
            assert!(a.x + a.w <= w && a.y + a.h <= h && (a.w, a.h) == sizes[i]);
            for b in &r[i + 1..] {
                assert!(a.x + a.w < b.x || b.x + b.w < a.x || a.y + a.h < b.y || b.y + b.h < a.y, "{a:?} {b:?}");
            }
        }
        assert!(w <= 128);
        assert!(pack(&[(127, 1)], 128, 2).is_err());
        assert_eq!(clean("a/b: ñ"), "a-b--ñ");
        assert_eq!(clean("///"), "salida");
    }
}
