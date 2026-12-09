//! 3D scenes from the terminal (plan §8).

use crate::{graphic, open, read_commands, writable};
use anyhow::{anyhow, bail, Result};
use clap::Subcommand;
use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::NodeId;
use creativity_document::{Document, Project};
use creativity_graphics::derive;
use creativity_scene::contract::{self, Level};
use creativity_scene::render;
use creativity_scene::scene::{self, Ctx, Meshes};
use creativity_scene::studio::{self, Report};
use creativity_scene::{flow, link, modeling, texture, xf::Vec3};
use creativity_session::EditSession;
use std::path::{Path, PathBuf};

#[derive(Subcommand)]
pub enum SceneCmd {
    /// Scenes, their models with cost per profile, cameras and what is out of date.
    List { dir: PathBuf },
    /// Create an empty scene.
    New { dir: PathBuf, name: String },
    /// Import a model (GLB, glTF, OBJ; FBX and .blend through Blender). The scene is created if missing.
    Import {
        dir: PathBuf,
        scene: String,
        file: PathBuf,
        /// Update a model imported before, keeping your changes to it.
        #[arg(long)]
        onto: Option<String>,
        #[arg(long)]
        scale: Option<f32>,
        /// Only say what would change.
        #[arg(long)]
        check: bool,
        /// Import even if it breaks the asset contract.
        #[arg(long)]
        force: bool,
    },
    /// Apply a JSON array of commands (file path or `-` for stdin) to a scene.
    Apply { dir: PathBuf, scene: String, file: String },
    /// Check the asset contract; exits with 1 if there are errors.
    Check {
        dir: PathBuf,
        scene: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Draw a camera (or a model) to a PNG file.
    Render {
        dir: PathBuf,
        scene: String,
        /// Camera or model, by name or id; the whole scene by default.
        #[arg(long)]
        of: Option<String>,
        #[arg(long)]
        out: PathBuf,
        /// Side of the picture of a model.
        #[arg(long, default_value_t = 512)]
        side: u32,
    },
    /// Write a model (or the whole scene) as .glb or .obj, or .rbxmx for Studio.
    Export {
        dir: PathBuf,
        scene: String,
        #[arg(long)]
        of: Option<String>,
        #[arg(long)]
        out: PathBuf,
    },
    /// Give volume to vector layers of a graphic. The scene is created if missing.
    Extrude {
        dir: PathBuf,
        graphic: String,
        scene: String,
        /// Layers by name or id; every layer with area by default.
        #[arg(long)]
        layer: Vec<String>,
        #[arg(long)]
        depth: Option<f64>,
    },
    /// Update volumes from their vectors, and the images of the interface from their cameras.
    Update {
        dir: PathBuf,
        /// Change nothing; exit with 1 if something is out of date.
        #[arg(long)]
        check: bool,
    },
    /// Show a camera's picture in an image of the interface.
    Show { dir: PathBuf, scene: String, camera: String, image: String },
    /// What Studio still lacks; writes exports/*-mallas.glb for its 3D Importer.
    Meshes { dir: PathBuf },
    /// Write a model's joints to exports/*.rig.json.
    Rig { dir: PathBuf, scene: String, model: String },
    /// Paint a material with a graphic: its color map follows an artboard of the graphic.
    Texture {
        dir: PathBuf,
        scene: String,
        /// SurfaceAppearance, by name or id.
        material: String,
        graphic: String,
        /// Artboard of the graphic; the first one by default.
        #[arg(long)]
        artboard: Option<String>,
        /// Stop following the graphic (the material keeps its current file).
        #[arg(long)]
        unlink: bool,
    },
    /// Paint a dab on the surface of a material at a texture coordinate (0..1). Then run `scene update`.
    Paint {
        dir: PathBuf,
        scene: String,
        material: String,
        #[arg(long, value_delimiter = ',', num_args = 2)]
        uv: Vec<f32>,
        #[arg(long, default_value_t = 8.0)]
        radius: f32,
        /// #rrggbb
        #[arg(long, default_value = "#ffffff")]
        color: String,
    },
    /// Extrude faces of a MeshPart (numbers of the mesh file). Writes a new mesh; the source is kept.
    ExtrudeFaces {
        dir: PathBuf,
        scene: String,
        part: String,
        #[arg(long, value_delimiter = ',', required = true)]
        faces: Vec<usize>,
        #[arg(long, default_value_t = 1.0)]
        distance: f32,
    },
}

/// Caches behind every read of a scene.
#[derive(Default)]
pub struct Caches {
    images: creativity_graphics::render::Images,
    meshes: Meshes,
}

impl Caches {
    pub fn ctx<'a>(&'a self, p: &'a Project) -> Ctx<'a> {
        Ctx { project: Some(p), images: &self.images, meshes: &self.meshes }
    }
}

/// The interface and the scenes as Studio receives them.
pub fn gather(p: &Project) -> Result<(Document, Report)> {
    let c = Caches::default();
    studio::gather(&p.first_document()?, &[], &c.ctx(p)).map_err(|e| anyhow!(e))
}

/// One line per thing Studio lacks.
pub fn lacks(r: &Report) -> Vec<String> {
    let meshes = r.meshes.iter().map(|m| format!("{}: malla sin publicar, no se envía (creativity-cli scene meshes)", m.name));
    let textures = r.textures.iter().map(|t| format!("{}: {} sin publicar ({})", t.name, t.map, t.rel));
    meshes.chain(textures).chain(r.problems.iter().map(|p| p.1.clone())).collect()
}

pub(crate) fn id_of(p: &Project, name: &str) -> Result<creativity_core::DocumentId> {
    p.scenes().find(|s| s.name == name || s.document_id.to_string() == name).map(|s| s.document_id.clone()).ok_or_else(|| anyhow!("no hay ninguna escena «{name}»"))
}

fn load(p: &Project, name: &str) -> Result<Document> {
    Ok(p.load_document(&id_of(p, name)?)?)
}

/// A scene for editing. The session keeps the project's lock.
fn edit(s: &EditSession, name: &str) -> Result<EditSession> {
    match s.open_document(&id_of(&s.project, name)?)? {
        (e, None) => Ok(e),
        (_, Some(r)) => bail!("«{name}» tiene {} cambios de una sesión interrumpida: ábrelo en Creativity", r.entries),
    }
}

fn create(s: &mut EditSession, name: &str) -> Result<()> {
    if s.project.scenes().any(|d| d.name == name) {
        bail!("ya hay una escena «{name}»");
    }
    s.project.add_document(&Document::new_scene(s.project.manifest.project_id.clone(), name))?;
    println!("Escena «{name}» creada");
    Ok(())
}

fn edit_or_create(s: &mut EditSession, name: &str) -> Result<EditSession> {
    if id_of(&s.project, name).is_err() {
        create(s, name)?;
    }
    edit(s, name)
}

fn find(d: &Document, name: &str) -> Result<NodeId> {
    flow::find(d, name).map_err(|e| anyhow!(e))
}

/// The named model, or everything at the top level.
fn roots(d: &Document, name: Option<&str>) -> Result<Vec<NodeId>> {
    name.map_or_else(|| Ok(flow::subjects(d)), |n| Ok(vec![find(d, n)?]))
}

fn color(hex: &str) -> Result<creativity_core::Color3> {
    let h = hex.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).ok().filter(|_| h.len() == 6).ok_or_else(|| anyhow!("color inválido «{hex}»: usa #rrggbb"))?;
    Ok(creativity_core::Color3::rgb8((v >> 16) as u8, (v >> 8) as u8, v as u8))
}

pub fn run(cmd: SceneCmd) -> Result<()> {
    let caches = Caches::default();
    match cmd {
        SceneCmd::Texture { dir, scene, material, graphic, artboard, unlink } => {
            let s = writable(&dir)?;
            let mut e = edit(&s, &scene)?;
            let m = find(&e.doc, &material)?;
            if unlink {
                let c = texture::unlink(&e.doc, &m).ok_or_else(|| anyhow!("{material} no sigue a ningún gráfico"))?;
                e.execute(c, None, "cli")?;
                e.save()?;
                println!("{material} ya no sigue al gráfico");
                return Ok(());
            }
            let gref = s.project.graphics().find(|g| g.name == graphic || g.document_id.to_string() == graphic).cloned().ok_or_else(|| anyhow!("no hay ningún gráfico «{graphic}»"))?;
            let (mut g, _) = s.open_document(&gref.document_id)?;
            let board = match &artboard {
                Some(a) => g.doc.nodes.values().find(|n| n.class == "Artboard" && (&n.name == a || n.id.as_str() == a)).map(|n| n.id.clone()),
                None => g.doc.roots.iter().find(|r| g.doc.nodes[*r].class == "Artboard").cloned(),
            }
            .ok_or_else(|| anyhow!("el gráfico no tiene esa mesa de trabajo"))?;
            let (out, create) = texture::output_of(&g.doc, &board).map_err(|e| anyhow!(e))?;
            if let Some(c) = create {
                g.execute(c, None, "cli")?;
                g.save()?;
            }
            let d = derive::build_output(&g.doc, &s.doc.design, &s.project, &caches.images, &out).map_err(|e| anyhow!(e))?;
            e.execute(texture::link(&e.doc, &m, &g.doc, &d).map_err(|e| anyhow!(e))?, None, "cli")?;
            e.save()?;
            println!("{material} se pinta con {} ({})", g.doc.name, d.rel_path);
            Ok(())
        }
        SceneCmd::Paint { dir, scene, material, uv, radius, color: c } => {
            let s = writable(&dir)?;
            let d = load(&s.project, &scene)?;
            let m = find(&d, &material)?;
            let gr = d.nodes[&m].meta.graphic.clone().ok_or_else(|| anyhow!("{material} no sigue a ningún gráfico: usa antes «scene texture»"))?;
            let (mut g, _) = s.open_document(&gr.document)?;
            let board = g.doc.get(&gr.output).and_then(|o| o.parent.clone()).ok_or_else(|| anyhow!("la salida del gráfico ya no existe"))?;
            let (_, dab) = texture::paint(&g.doc, &board, [uv[0], uv[1]], radius, color(&c)?).map_err(|e| anyhow!(e))?;
            g.execute(dab, None, "cli")?;
            g.save()?;
            println!("Pintado en {} ({:.3}, {:.3}). «scene update» actualiza el material.", g.doc.name, uv[0], uv[1]);
            Ok(())
        }
        SceneCmd::ExtrudeFaces { dir, scene, part, faces, distance } => {
            let s = writable(&dir)?;
            let mut e = edit(&s, &scene)?;
            let id = find(&e.doc, &part)?;
            let (file, c) = modeling::extrude(&e.doc, &s.project, &caches.meshes, &id, &faces, distance).map_err(|e| anyhow!(e))?;
            e.execute(c, None, "cli")?;
            e.save()?;
            println!("{part}: {} caras extruidas {distance} → {file} (el archivo original no cambia)", faces.len());
            Ok(())
        }
        SceneCmd::List { dir } => list(&dir, &caches),
        SceneCmd::New { dir, name } => create(&mut writable(&dir)?, &name),
        SceneCmd::Import { dir, scene, file, onto, scale, check, force } => {
            if check {
                let (p, _) = open(&dir)?;
                let d = load(&p, &scene).or_else(|_| if onto.is_some() { Err(anyhow!("no hay ninguna escena «{scene}»")) } else { Ok(Document::new_scene(p.manifest.project_id.clone(), &scene)) })?;
                return plan(&d, &caches.ctx(&p), &file, onto.as_deref(), scale).map(drop);
            }
            let mut s = writable(&dir)?;
            // Read the file before a scene is created for it.
            let blank = Document::new_scene(s.project.manifest.project_id.clone(), &scene);
            let doc = load(&s.project, &scene).unwrap_or(blank);
            let pl = plan(&doc, &caches.ctx(&s.project), &file, onto.as_deref(), scale)?;
            if !pl.errors.is_empty() && !force {
                bail!("no cumple el contrato de assets; corrígelo o usa --force");
            }
            let Some(c) = pl.command else { return Ok(()) };
            let mut e = edit_or_create(&mut s, &scene)?;
            e.execute(c, None, "cli")?;
            e.save()?;
            println!("{} → «{}» ({})", flow::file_name(&file), scene, pl.root);
            Ok(())
        }
        SceneCmd::Apply { dir, scene, file } => {
            let s = writable(&dir)?;
            let mut e = edit(&s, &scene)?;
            let commands = read_commands(&file)?;
            let n = commands.len();
            let c = Command::Group { label: format!("CLI: {n} comandos"), commands };
            flow::accept(&e.doc, &c).map_err(|e| anyhow!(e))?;
            e.execute(c, None, "cli")?;
            e.save()?;
            println!("{n} comandos aplicados (rev {})", e.doc.revision);
            Ok(())
        }
        SceneCmd::Check { dir, scene, json } => {
            if check(&dir, scene.as_deref(), json, &caches)? > 0 {
                std::process::exit(1);
            }
            Ok(())
        }
        SceneCmd::Render { dir, scene, of, out, side } => {
            let (p, _) = open(&dir)?;
            let d = load(&p, &scene)?;
            let ctx = caches.ctx(&p);
            let ids = roots(&d, of.as_deref())?;
            let img = match ids.as_slice() {
                [one] if d.nodes[one].class == "Render" => render::picture(&d, &ctx, &d.nodes[one]).map_err(|e| anyhow!(e))?,
                _ => render::thumbnail(&d, &ctx, &ids, side.clamp(16, 4096)).ok_or_else(|| anyhow!("no hay nada que mostrar"))?,
            };
            std::fs::write(&out, creativity_graphics::render::png(&img).map_err(|e| anyhow!(e))?)?;
            println!("{} ({}×{})", out.display(), img.width(), img.height());
            Ok(())
        }
        SceneCmd::Export { dir, scene, of, out } => {
            let (p, _) = open(&dir)?;
            let d = load(&p, &scene)?;
            let ctx = caches.ctx(&p);
            if out.extension().is_some_and(|e| e.eq_ignore_ascii_case("rbxmx")) {
                if of.is_some() {
                    bail!(".rbxmx lleva la escena entera");
                }
                let (bytes, warnings, _) = studio::rbxmx(&d, &ctx, Catalog::open(&p).ok().as_ref()).map_err(|e| anyhow!(e))?;
                std::fs::write(&out, bytes)?;
                warnings.iter().for_each(|w| println!("aviso: {w}"));
                println!("{}", out.display());
            } else {
                for f in studio::export(&d, &ctx, &roots(&d, of.as_deref())?, &out).map_err(|e| anyhow!(e))? {
                    println!("{}", f.display());
                }
            }
            Ok(())
        }
        SceneCmd::Extrude { dir, graphic, scene, layer, depth } => {
            let mut s = writable(&dir)?;
            let g = graphic::one(&s.project, &graphic)?;
            let layers = if layer.is_empty() {
                g.walk().into_iter().filter(|l| link::can_extrude(&g, l)).collect()
            } else {
                layer.iter().map(|l| find(&g, l)).collect::<Result<Vec<_>>>()?
            };
            let doc = load(&s.project, &scene).unwrap_or(Document::new_scene(s.project.manifest.project_id.clone(), &scene));
            let (id, c) = flow::extrude(&doc, &g, &s.doc.design, &layers, &caches.ctx(&s.project), depth, Vec3::ZERO).map_err(|e| anyhow!(e))?;
            let mut e = edit_or_create(&mut s, &scene)?;
            e.execute(c, None, "cli")?;
            e.save()?;
            println!("«{}» en «{scene}» ({id})", e.doc.nodes[&id].name);
            Ok(())
        }
        SceneCmd::Update { dir, check } => {
            if check {
                let n = outdated(&dir, &caches)?;
                println!("{n} por actualizar");
                if n > 0 {
                    std::process::exit(1);
                }
                return Ok(());
            }
            update(&dir, &caches).map(drop)
        }
        SceneCmd::Show { dir, scene, camera, image } => {
            let mut s = writable(&dir)?;
            let d = load(&s.project, &scene)?;
            let (camera, image) = (find(&d, &camera)?, find(&s.doc, &image)?);
            let c = flow::show_render(&s.doc, &image, &d, &caches.ctx(&s.project), &camera).map_err(|e| anyhow!(e))?;
            s.execute(c, None, "cli")?;
            s.save()?;
            println!("{} muestra {} / {}", s.doc.nodes[&image].name, d.name, d.nodes[&camera].name);
            Ok(())
        }
        SceneCmd::Meshes { dir } => {
            let (p, _) = open(&dir)?;
            let (_, rep) = gather(&p)?;
            lacks(&rep).iter().for_each(|l| println!("{l}"));
            if rep.complete() {
                println!("Studio tiene todo lo que necesita");
            }
            for r in p.scenes() {
                let d = p.load_document(&r.document_id)?;
                if let Some(f) = flow::save_meshes(&d, &caches.ctx(&p), &rep).map_err(|e| anyhow!(e))? {
                    println!("{}\n  Impórtalo con el Importador 3D de Studio, selecciona lo importado y pulsa «Vincular mallas seleccionadas» en el plugin.", f.display());
                }
            }
            Ok(())
        }
        SceneCmd::Rig { dir, scene, model } => {
            let (p, _) = open(&dir)?;
            let d = load(&p, &scene)?;
            let (n, f) = flow::save_rig(&d, &caches.ctx(&p), &find(&d, &model)?).map_err(|e| anyhow!(e))?;
            println!("{} ({n} uniones)", f.display());
            Ok(())
        }
    }
}

fn plan(d: &Document, ctx: &Ctx, file: &Path, onto: Option<&str>, scale: Option<f32>) -> Result<flow::Plan> {
    let onto = onto.map(|n| find(d, n)).transpose()?;
    let p = flow::plan_file(d, ctx, file, onto.as_ref(), scale).map_err(|e| anyhow!(e))?;
    p.summary.iter().for_each(|l| println!("{l}"));
    p.losses.iter().for_each(|l| println!("aviso: {l}"));
    p.errors.iter().for_each(|l| println!("error: {l}"));
    Ok(p)
}

fn list(dir: &Path, caches: &Caches) -> Result<()> {
    let (p, ui) = open(dir)?;
    let ctx = caches.ctx(&p);
    for r in p.scenes() {
        let d = p.load_document(&r.document_id)?;
        println!("{} (rev {})", d.name, d.revision);
        for id in flow::subjects(&d) {
            let n = &d.nodes[&id];
            let pr = scene::profile(&d, &id);
            let s = scene::stats(&d, &ctx, &id, pr);
            println!("  {} [{}]  {}: {} piezas, {} triángulos, {} texturas, {:.1} MB", n.name, n.class, pr.name, s.parts, s.triangles, s.textures, s.memory() as f64 / 1048576.0);
        }
        for c in link::renders(&d) {
            let uses = derive::consumers(&ui, &d).filter(|(_, g)| g.output == c.id).count();
            let side = |p| creativity_graphics::schema::num(c, p);
            println!("  {} [cámara]  {:.0}×{:.0}  usos:{uses}", c.name, side("Width"), side("Height"));
        }
    }
    Ok(())
}

/// How many errors there are.
fn check(dir: &Path, name: Option<&str>, json: bool, caches: &Caches) -> Result<usize> {
    let (p, _) = open(dir)?;
    let ctx = caches.ctx(&p);
    if let Some(n) = name {
        id_of(&p, n)?;
    }
    let (mut out, mut errors, mut total) = (Vec::new(), 0, 0);
    for r in p.scenes().filter(|r| name.is_none_or(|n| r.name == n || r.document_id.to_string() == n)) {
        let d = p.load_document(&r.document_id)?;
        for root in flow::subjects(&d) {
            for f in contract::check(&d, &ctx, &root) {
                errors += usize::from(f.level == Level::Error);
                total += 1;
                if json {
                    out.push(serde_json::json!({ "scene": d.name, "node": f.node, "level": f.level == Level::Error, "rule": f.rule, "message": f.message, "faces": f.faces }));
                } else {
                    println!("{}: {}: {} [{}]", d.name, if f.level == Level::Error { "error" } else { "aviso" }, f.message, f.rule);
                }
            }
        }
    }
    if json {
        println!("{}", serde_json::to_string_pretty(&out)?);
    } else {
        println!("{errors} errores, {} avisos", total - errors);
    }
    Ok(errors)
}

fn outdated(dir: &Path, caches: &Caches) -> Result<usize> {
    let (p, ui) = open(dir)?;
    let ctx = caches.ctx(&p);
    let mut n = 0;
    for r in p.scenes() {
        let d = p.load_document(&r.document_id)?;
        for g in p.graphics() {
            let g = p.load_document(&g.document_id)?;
            for id in link::outdated(&d, &g, &ui.design) {
                println!("{}: {} no sigue a {}", d.name, d.nodes[&id].name, g.name);
                n += 1;
            }
            for id in texture::stale(&d, &g, &ui.design, &p, &caches.images) {
                println!("{}: la textura de {} no está al día con {}", d.name, d.nodes[&id].name, g.name);
                n += 1;
            }
        }
        for id in link::outdated_images(&ui, &d, &ctx) {
            println!("{}: {} no está al día", d.name, ui.nodes[&id].name);
            n += 1;
        }
    }
    Ok(n)
}

/// How many things changed.
fn update(dir: &Path, caches: &Caches) -> Result<usize> {
    let mut s = writable(dir)?;
    let mut n = 0;
    let names: Vec<(String, creativity_core::DocumentId)> = s.project.scenes().map(|r| (r.name.clone(), r.document_id.clone())).collect();
    for (_, id) in &names {
        let mut e = edit(&s, &id.to_string())?;
        for g in s.project.graphics() {
            let g = s.project.load_document(&g.document_id)?;
            let up = link::reextrude(&e.doc, &g, &s.doc.design, &s.project, &caches.meshes).map_err(|e| anyhow!(e))?;
            for (i, why) in &up.problems {
                println!("{}: {}: {why}", e.doc.name, e.doc.nodes[i].name);
            }
            if let Some(c) = up.command {
                e.execute(c, None, "cli")?;
                e.save()?;
                for i in &up.changed {
                    println!("{}: {} actualizado desde {}", e.doc.name, e.doc.nodes[i].name, g.name);
                }
                n += up.changed.len();
            }
            // Materials painted with this graphic.
            if let Some(c) = texture::update(&e.doc, &g, &s.doc.design, &s.project, &caches.images).map_err(|e| anyhow!(e))? {
                let before = e.doc.clone();
                e.execute(c, None, "cli")?;
                e.save()?;
                for m in texture::consumers(&e.doc, &g).into_iter().filter(|m| before.nodes.get(&m.id) != Some(m)) {
                    println!("{}: textura de {} actualizada desde {}", e.doc.name, m.name, g.name);
                    n += 1;
                }
            }
        }
    }
    for (_, id) in &names {
        let d = s.project.load_document(id)?;
        let (u, _) = link::update_images(&s.doc, &d, &caches.ctx(&s.project)).map_err(|e| anyhow!("{}: {e}", d.name))?;
        for (_, rel) in &u.waiting {
            println!("{}: espera a que subas {rel} (desde la app)", d.name);
        }
        for o in &u.orphans {
            println!("{}: {} muestra una cámara eliminada", d.name, s.doc.nodes[o].name);
        }
        if let Some(c) = u.command {
            s.execute(c, None, "cli")?;
            s.save()?;
            derive::log(&s.project, &u.trace).map_err(|e| anyhow!(e))?;
        }
        for t in &u.trace {
            println!("{}: {} → {}", t.node_name, t.from.as_deref().unwrap_or("(nada)"), t.to);
        }
        n += u.trace.len();
    }
    println!("{n} actualizados");
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::Value;

    fn commands(dir: &Path, scene: &str, list: Vec<Command>) -> Result<()> {
        let f = dir.join("commands.json");
        std::fs::write(&f, serde_json::to_string(&list).unwrap()).unwrap();
        run(SceneCmd::Apply { dir: dir.into(), scene: scene.into(), file: f.display().to_string() })
    }

    #[test]
    fn a_prop_travels_from_a_file_to_studio_without_the_app() {
        let dir = std::env::temp_dir().join(format!("crt-cli-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        let c = Caches::default();
        let obj = dir.join("caja.obj");
        std::fs::write(&obj, "o Caja\nv 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nf 1 3 2\nf 1 2 4\nf 1 4 3\nf 2 3 4\n").unwrap();
        let import = |onto: Option<&str>, check| run(SceneCmd::Import { dir: dir.clone(), scene: "Props".into(), file: obj.clone(), onto: onto.map(str::to_string), scale: None, check, force: true });
        import(None, true).unwrap();
        assert_eq!(Project::open(&dir).unwrap().scenes().count(), 0, "--check changes nothing");
        let bad = run(SceneCmd::Import { dir: dir.clone(), scene: "Props".into(), file: dir.join("nada.glb"), onto: None, scale: None, check: false, force: false });
        assert!(bad.is_err() && Project::open(&dir).unwrap().scenes().count() == 0, "a file that fails leaves no empty scene");
        import(None, false).unwrap();
        let d = load(&Project::open(&dir).unwrap(), "Props").unwrap();
        let model = flow::subjects(&d)[0].clone();
        let part = scene::parts(&d, &model)[0].clone();

        // Moved here: an update from the same file keeps it.
        commands(&dir, "Props", vec![creativity_scene::ops::set(&model, "CFrame", creativity_scene::ops::cf(creativity_scene::xf::Xf::at(Vec3::X * 9.0)))]).unwrap();
        import(Some(&model.to_string()), false).unwrap();
        let p = Project::open(&dir).unwrap();
        assert_eq!(scene::local(&load(&p, "Props").unwrap().nodes[&model]).p, Vec3::X * 9.0);
        assert!(import(Some("no existe"), false).is_err());
        assert!(commands(&dir, "Props", vec![creativity_scene::ops::set(&part, "Text", Value::Bool(true))]).is_err(), "unknown properties are refused");

        // Not published yet: kept out of the send, and said so.
        let (doc, rep) = gather(&p).unwrap();
        assert!(!doc.contains(&part) && rep.meshes.len() == 1 && lacks(&rep)[0].contains("sin publicar"));
        run(SceneCmd::Meshes { dir: dir.clone() }).unwrap();
        assert!(dir.join("exports/Props-mallas.glb").exists());
        let out = dir.join("envio.rbxmx");
        assert!(run(SceneCmd::Export { dir: dir.clone(), scene: "Props".into(), of: None, out: out.clone() }).is_err(), "never an empty success");
        let cat = Catalog::open(&p).unwrap();
        studio::link_meshes(&cat, &rep.meshes, &[(rep.meshes[0].tag.clone(), 77)], "user:1").unwrap();
        run(SceneCmd::Export { dir: dir.clone(), scene: "Props".into(), of: None, out: out.clone() }).unwrap();
        assert!(std::fs::read_to_string(&out).unwrap().contains("rbxassetid://77"));
        assert!(gather(&p).unwrap().0.contains(&part));

        for f in ["caja.glb", "copia.obj"] {
            run(SceneCmd::Export { dir: dir.clone(), scene: "Props".into(), of: Some(model.to_string()), out: dir.join(f) }).unwrap();
        }
        assert!(creativity_scene::import::read(&dir.join("caja.glb")).is_ok());
        run(SceneCmd::Render { dir: dir.clone(), scene: "Props".into(), of: None, out: dir.join("v.png"), side: 64 }).unwrap();
        assert!(dir.join("v.png").exists());
        assert_eq!(check(&dir, None, true, &c).unwrap(), check(&dir, Some("Props"), false, &c).unwrap());
        assert!(check(&dir, Some("x"), false, &c).is_err());
        run(SceneCmd::List { dir: dir.clone() }).unwrap();
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn an_emblem_becomes_a_volume_then_a_picture_and_follows_its_vector() {
        let dir = std::env::temp_dir().join(format!("crt-cli-{}", uuid::Uuid::new_v4()));
        crate::new_project(&dir, "P").unwrap();
        graphic::run(graphic::GraphicCmd::New { dir: dir.clone(), preset: "emblem".into(), name: Some("Emblema".into()) }).unwrap();
        run(SceneCmd::Extrude { dir: dir.clone(), graphic: "Emblema".into(), scene: "Insignia".into(), layer: vec![], depth: Some(0.6) }).unwrap();
        let cam = creativity_document::Node::new("Render", "Foto").prop("Width", Value::Number(32.0)).prop("Height", Value::Number(32.0));
        commands(&dir, "Insignia", vec![Command::CreateNode { node: cam, parent: None, index: None }]).unwrap();
        let (p, ui) = open(&dir).unwrap();
        let image = ui.nodes.values().find(|n| n.class == "ImageLabel" || n.class == "ImageButton").unwrap();
        run(SceneCmd::Show { dir: dir.clone(), scene: "Insignia".into(), camera: "Foto".into(), image: image.id.to_string() }).unwrap();
        let c = Caches::default();
        assert_eq!(outdated(&dir, &c).unwrap(), 0);

        // Recolour a vector layer: volume and picture follow.
        let g = graphic::one(&p, "Emblema").unwrap();
        let d = load(&p, "Insignia").unwrap();
        let layer = d.nodes.values().find_map(|n| n.meta.graphic.as_ref()).unwrap().output.clone();
        let f = dir.join("c.json");
        let red = Command::SetProperty { id: layer, property: "Color".into(), value: Some(Value::Color3(creativity_core::Color3 { r: 1.0, g: 0.0, b: 0.0 })) };
        std::fs::write(&f, serde_json::to_string(&[red]).unwrap()).unwrap();
        graphic::run(graphic::GraphicCmd::Apply { dir: dir.clone(), graphic: g.name.clone(), file: f.display().to_string() }).unwrap();
        assert_eq!(outdated(&dir, &c).unwrap(), 1, "the volume; the picture depends on it");
        assert_eq!(update(&dir, &c).unwrap(), 2);
        assert_eq!(outdated(&dir, &c).unwrap(), 0);
        let shown = open(&dir).unwrap().1.nodes[&image.id].meta.local_image.clone().unwrap();
        assert!(dir.join(&shown).exists() && Some(shown) != image.meta.local_image);
        std::fs::remove_dir_all(dir).ok();
    }
}
