//! Open scene documents: their state in the window and what can be done with
//! them. The viewport is in `scanvas`, the panels in `spanel`.

use crate::app::{App, JobKind};
use creativity_assets::{Catalog, Owner};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value, Vector3};
use creativity_document::{Design, Document, Node, Project};
use creativity_graphics::{derive, schema};
use creativity_jobs::JobId;
use creativity_scene::build::{self, Prepared};
use creativity_scene::contract::{self, Finding, Level};
use creativity_scene::flow::{self, file_name, stem};
use creativity_scene::import::Asset;
use creativity_scene::render::{self, Camera, Light, Mode};
use creativity_scene::scene::{self, Ctx, Meshes};
use creativity_scene::studio::{self, Report};
use creativity_scene::xf::{vector3, Quat, Vec3, Xf};
use creativity_scene::{link, ops};
use creativity_session::{EditSession, Recovery};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;
use std::sync::Arc;
use std::time::Instant;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Select,
    Move,
    Scale,
    Rotate,
}

pub const TOOLS: [(Tool, &str, &str, &str); 4] =
    [(Tool::Select, "select", "Seleccionar", "Ctrl+1"), (Tool::Move, "move", "Mover", "Ctrl+2"), (Tool::Scale, "scale", "Escalar", "Ctrl+3"), (Tool::Rotate, "rotate", "Girar", "Ctrl+4")];

/// Camera that turns around a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Orbit {
    pub target: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub dist: f32,
}

pub const FOV: f32 = 45.0;

impl Orbit {
    pub fn turn(&self) -> Quat {
        Quat::from_rotation_y(self.yaw) * Quat::from_rotation_x(self.pitch)
    }
    pub fn camera(&self) -> Camera {
        let q = self.turn();
        Camera { at: Xf::new(self.target + q * Vec3::Z * self.dist, q), fov: FOV }
    }
}

impl Default for Orbit {
    fn default() -> Self {
        Self { target: Vec3::new(0.0, 2.0, 0.0), yaw: 0.62, pitch: -0.45, dist: 20.0 }
    }
}

/// Parts and images that no longer match what they come from.
#[derive(Clone, Default)]
pub struct Stale {
    pub parts: Vec<NodeId>,
    pub images: Vec<NodeId>,
    /// Materials painted with a graphic that changed since.
    pub textures: Vec<NodeId>,
}

pub struct Space {
    pub s: EditSession,
    pub recovery: Option<Recovery>,
    pub last_change: Instant,
    pub open: bool,
    pub sel: Vec<NodeId>,
    pub tool: Tool,
    pub local: bool,
    pub orbit: Orbit,
    pub fit: bool,
    /// Where the viewport is in the window.
    pub area: egui::Rect,
    pub mode: Mode,
    /// Path-traced picture instead of the raster one.
    pub rendered: bool,
    pub live: Option<crate::rview::Live>,
    pub light: Light,
    /// Looking through this camera of the scene.
    pub through: Option<NodeId>,
    pub drag: Option<crate::scanvas::Drag>,
    /// Faces shown in red.
    pub marked: BTreeMap<NodeId, Vec<usize>>,
    pub cache: Option<(crate::scanvas::Key, egui::TextureHandle)>,
    /// The last full picture took long: draft quality while something moves.
    pub slow: bool,
    pub collapsed: HashSet<NodeId>,
    pub thumbs: HashMap<NodeId, (u64, egui::TextureHandle)>,
    findings: Option<(u64, Vec<Finding>)>,
    pub(crate) stale: Option<(StaleKey, Stale)>,
}

type StaleKey = (u64, u64, Vec<(DocumentId, u64)>, Design);

/// A file being imported, before anything changes.
pub struct Importing {
    pub path: PathBuf,
    pub scale: f32,
    /// Model that the file updates.
    pub root: Option<NodeId>,
    asset: Option<Arc<Asset>>,
    #[allow(clippy::type_complexity)]
    rx: Option<Receiver<Result<(Arc<Asset>, Prepared), String>>>,
    pub error: Option<String>,
    pub ready: Option<Ready>,
}

pub struct Ready {
    pub plan: flow::Plan,
    pub picture: Option<image::RgbaImage>,
    pub texture: Option<egui::TextureHandle>,
}

/// Fields and caches of the scene panels.
#[derive(Default)]
pub struct Inputs {
    pub importing: Option<Importing>,
    /// Model whose variants are compared.
    pub compare: Option<NodeId>,
    pub remove: Option<DocumentId>,
    /// What Studio would receive, for these revisions.
    pub report: Option<(Vec<u64>, Report)>,
    /// Folder of the last import.
    pub folder: Option<PathBuf>,
}

impl Space {
    fn new(s: EditSession, recovery: Option<Recovery>) -> Self {
        Self {
            s,
            recovery,
            last_change: Instant::now(),
            open: false,
            sel: Vec::new(),
            tool: Tool::Select,
            local: false,
            orbit: Orbit::default(),
            fit: true,
            area: egui::Rect::NOTHING,
            mode: Mode::Shaded,
            rendered: false,
            live: None,
            light: Light::default(),
            through: None,
            drag: None,
            marked: BTreeMap::new(),
            cache: None,
            slow: false,
            collapsed: HashSet::new(),
            thumbs: HashMap::new(),
            findings: None,
            stale: None,
        }
    }

    pub fn id(&self) -> &DocumentId {
        &self.s.doc.document_id
    }

    /// Everything that is drawn.
    pub fn roots(&self) -> Vec<NodeId> {
        self.s.doc.roots.iter().filter(|r| self.s.doc.nodes[*r].class != "Render").cloned().collect()
    }

    /// Model or lone part the selection is in.
    pub fn subject(&self) -> Option<NodeId> {
        let d = &self.s.doc;
        let first = self.sel.first()?;
        std::iter::once(first.clone()).chain(scene::ancestors(d, first)).find(|i| d.nodes[i].class == "Model").or_else(|| Some(scene::top(d, first)).filter(|t| d.nodes[t].class != "Render"))
    }

    pub fn camera(&self) -> Camera {
        match self.through.as_ref().and_then(|t| self.s.doc.get(t)) {
            Some(r) => render::camera_of(&self.s.doc, r),
            None => self.orbit.camera(),
        }
    }

    pub fn fix(&mut self) {
        let d = &self.s.doc;
        self.sel.retain(|i| d.contains(i));
        self.marked.retain(|i, _| d.contains(i));
        if self.through.as_ref().is_some_and(|t| !d.contains(t)) {
            self.through = None;
        }
    }

    /// Problems of every model, recomputed when something changed.
    pub fn findings(&mut self, ctx: &Ctx) -> &[Finding] {
        let rev = self.s.doc.revision;
        // A drag changes the document every frame; the checks can wait.
        let wait = self.drag.is_some() && self.findings.is_some();
        if !wait && self.findings.as_ref().is_none_or(|f| f.0 != rev) {
            let mut all: Vec<Finding> = self.roots().iter().flat_map(|r| contract::check(&self.s.doc, ctx, r)).collect();
            all.sort_by_key(|f| f.level);
            self.findings = Some((rev, all));
            self.marked.clear();
        }
        &self.findings.as_ref().unwrap().1
    }

    pub fn recheck(&mut self) {
        self.findings = None;
        self.cache = None;
        self.stale = None;
        self.thumbs.clear();
    }

    pub fn stale(&mut self, ui: &Document, graphics: &[crate::graphic::Graphic], ctx: &Ctx) -> Stale {
        if self.drag.is_some() || graphics.iter().any(|g| g.drag.is_some()) {
            return self.stale.as_ref().map(|s| s.1.clone()).unwrap_or_default();
        }
        let d = &ui.design;
        let key = (self.s.doc.revision, ui.revision, graphics.iter().map(|g| (g.id().clone(), g.s.doc.revision)).collect(), Design { tokens: d.tokens.clone(), mode: d.mode.clone(), ..Default::default() });
        if self.stale.as_ref().is_none_or(|s| s.0 != key) {
            let parts: Vec<NodeId> = graphics.iter().flat_map(|g| link::outdated(&self.s.doc, &g.s.doc, d)).collect();
            let images = link::outdated_images(ui, &self.s.doc, ctx);
            let textures = match ctx.project {
                Some(p) => graphics.iter().flat_map(|g| creativity_scene::texture::stale(&self.s.doc, &g.s.doc, d, p, ctx.images)).collect(),
                None => Vec::new(),
            };
            self.stale = Some((key, Stale { parts, images, textures }));
        }
        self.stale.as_ref().unwrap().1.clone()
    }
}

/// A command with everything it changes, on one undo step.
fn group(label: impl Into<String>, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

impl App {
    /// The scene being shown.
    pub fn sp(&self) -> Option<&Space> {
        self.active.as_ref().and_then(|a| self.scenes.iter().find(|s| s.id() == a))
    }

    pub fn sp_mut(&mut self) -> Option<&mut Space> {
        let a = self.active.clone()?;
        self.scenes.iter_mut().find(|s| *s.id() == a)
    }

    /// Run something that reads the project's files.
    pub fn with_ctx<T>(&self, f: impl FnOnce(&Ctx) -> T) -> T {
        f(&Ctx { project: self.open.as_ref().map(|o| &o.s.project), images: &self.images, meshes: &self.meshes })
    }

    /// Open every scene of the project (their files are small; meshes are
    /// read when they are drawn).
    pub fn load_scenes(&mut self) {
        self.scenes.clear();
        self.sinputs = Default::default();
        self.meshes = Arc::new(Meshes::default());
        let Some(o) = &self.open else { return };
        let ids: Vec<DocumentId> = o.s.project.scenes().map(|d| d.document_id.clone()).collect();
        let mut errors = Vec::new();
        for id in ids {
            match o.s.open_document(&id) {
                Ok((s, r)) => self.scenes.push(Space::new(s, r)),
                Err(e) => errors.push(format!("No se pudo abrir una escena: {e}")),
            }
        }
        for e in errors {
            self.toast(e, true);
        }
    }

    pub fn new_scene(&mut self, base: &str) {
        let Some(o) = &mut self.open else { return };
        if o.s.read_only() {
            self.toast("El proyecto está abierto en otra ventana de Creativity (solo lectura)", true);
            return;
        }
        let taken: HashSet<String> = o.s.project.scenes().map(|g| g.name.clone()).collect();
        let name = (1..).map(|k| if k == 1 { base.to_string() } else { format!("{base} {k}") }).find(|n| !taken.contains(n)).unwrap();
        let doc = Document::new_scene(o.s.project.manifest.project_id.clone(), &name);
        match o.s.project.add_document(&doc).and_then(|_| o.s.open_document(&doc.document_id)) {
            Ok((s, r)) => {
                self.scenes.push(Space::new(s, r));
                self.show_graphic(Some(doc.document_id));
                self.show_scenes_panel();
            }
            Err(e) => self.toast(format!("No se pudo crear la escena: {e}"), true),
        }
    }

    pub fn show_scenes_panel(&mut self) {
        self.show_left(crate::app::LeftTab::Scenes);
    }

    // ---- editing ----------------------------------------------------------

    pub fn s_exec(&mut self, cmd: Command) {
        self.s_exec_coalesced(cmd, None);
    }

    pub fn s_exec_coalesced(&mut self, cmd: Command, key: Option<&str>) {
        if let Some(id) = self.sp().map(|s| s.id().clone()) {
            self.s_exec_on(&id, cmd, key);
        }
    }

    /// Returns whether the scene changed.
    pub fn s_exec_on(&mut self, id: &DocumentId, cmd: Command, key: Option<&str>) -> bool {
        let Some(sp) = self.scenes.iter_mut().find(|s| s.id() == id) else {
            return false;
        };
        if sp.recovery.is_some() || matches!(&cmd, Command::Group { commands, .. } if commands.is_empty()) {
            return false;
        }
        let res = sp.s.execute(cmd, key, "ui");
        sp.fix();
        match res {
            Ok(()) => {
                sp.last_change = Instant::now();
                true
            }
            Err(e) => {
                self.toast(format!("No se pudo aplicar: {e}"), true);
                false
            }
        }
    }

    /// Run an operation on the scene and report why it was refused.
    pub fn s_op(&mut self, op: impl FnOnce(&Document, &[NodeId]) -> Result<(Vec<NodeId>, Command), String>) {
        let Some(sp) = self.sp() else { return };
        match op(&sp.s.doc, &sp.sel) {
            Ok((sel, c)) => {
                self.s_exec(c);
                if let Some(sp) = self.sp_mut() {
                    sp.sel = sel;
                    sp.fix();
                }
                self.reveal = true;
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    pub fn s_undo(&mut self, redo: bool) {
        let Some(sp) = self.sp_mut() else { return };
        sp.drag = None;
        let res = if redo { sp.s.redo("ui") } else { sp.s.undo("ui") };
        sp.fix();
        match res {
            Ok(Some(l)) => {
                sp.last_change = Instant::now();
                self.toast(format!("{}: {l}", if redo { "Rehecho" } else { "Deshecho" }), false);
            }
            Ok(None) => {}
            Err(e) => self.toast(format!("No se pudo {}: {e}", if redo { "rehacer" } else { "deshacer" }), true),
        }
    }

    /// Add a primitive, model, socket, joint, material or camera.
    pub fn s_insert(&mut self, what: &str) {
        let Some(sp) = self.sp() else { return };
        let (at, cam) = (sp.orbit.target, sp.camera());
        let step = self.snap3.0.max(0.01);
        // On the floor, under the point the view turns around.
        let floor = Vec3::new(ops::snap(at.x, step), 0.0, ops::snap(at.z, step));
        match what {
            "Block" | "Ball" | "Cylinder" | "Wedge" => {
                let name = match what {
                    "Block" => "Bloque",
                    "Ball" => "Esfera",
                    "Cylinder" => "Cilindro",
                    _ => "Cuña",
                };
                let n = Node::new("Part", name).prop("Shape", Value::enum_item("PartType", what)).prop("Size", Value::Vector3(Vector3 { x: 4.0, y: 4.0, z: 4.0 }));
                self.s_op(|d, sel| ops::create(d, sel.first(), n, Xf::at(floor + Vec3::Y * 2.0)).map(|(i, c)| (vec![i], c)));
            }
            "Model" => self.s_op(|d, sel| {
                if ops::movable(d, sel).iter().any(|i| d.nodes[i].class != "Render") {
                    ops::wrap(d, sel).map(|(i, c)| (vec![i], c))
                } else {
                    ops::create(d, None, Node::new("Model", "Modelo"), Xf::at(floor)).map(|(i, c)| (vec![i], c))
                }
            }),
            "WeldConstraint" | "Motor6D" => self.s_op(|d, sel| {
                let p: Vec<NodeId> = sel.iter().filter_map(|i| ops::part_of(d, i)).collect();
                let [a, b] = &p[..] else {
                    return Err("selecciona dos piezas".into());
                };
                ops::joint(d, what, a, b).map(|(i, c)| (vec![i], c))
            }),
            "SurfaceAppearance" => self.s_op(|d, sel| {
                let first = sel.first().ok_or("selecciona una malla")?;
                let m = if d.nodes[first].class == "MeshPart" {
                    first.clone()
                } else {
                    scene::parts(d, first).into_iter().find(|p| d.nodes[p].class == "MeshPart").ok_or("el material se pone en una malla; importa una o extruye un vector")?
                };
                ops::create(d, Some(&m), Node::new("SurfaceAppearance", "Material"), Xf::ID).map(|(i, c)| (vec![i], c))
            }),
            "Render" => self.s_op(|d, sel| {
                let mut n = Node::new("Render", "Cámara").prop("CFrame", ops::cf(Xf::new(cam.at.p, cam.at.q)));
                if let Some(t) = sel.iter().find(|i| matches!(d.nodes[*i].class.as_str(), "Model" | "Part" | "MeshPart")) {
                    n = n.prop("Target", Value::Ref(t.clone()));
                    n.name = format!("Cámara {}", d.nodes[t].name);
                }
                let id = n.id.clone();
                Ok((vec![id], Command::CreateNode { node: n, parent: None, index: None }))
            }),
            _ => {
                // "Socket" or "Socket:<uso>".
                let intent = what.split_once(':').map_or("Libre", |p| p.1);
                self.s_op(|d, sel| ops::socket(d, sel.first().ok_or("selecciona la pieza o el modelo que llevará el socket")?, intent).map(|(i, c)| (vec![i], c)))
            }
        }
    }

    pub fn s_delete(&mut self) {
        let Some(sp) = self.sp() else { return };
        let d = &sp.s.doc;
        let ids: Vec<NodeId> = sp.sel.iter().filter(|i| !scene::ancestors(d, i).iter().any(|a| sp.sel.contains(a))).cloned().collect();
        if !ids.is_empty() {
            self.s_exec(group("Eliminar", ids.into_iter().map(|id| Command::DeleteNode { id }).collect()));
        }
    }

    pub fn s_duplicate(&mut self) {
        self.s_op(|d, sel| {
            let (mut new, mut out) = (Vec::new(), Vec::new());
            for id in sel.iter().filter(|i| !scene::ancestors(d, i).iter().any(|a| sel.contains(a))) {
                let n = &d.nodes[id];
                if n.class == "SurfaceAppearance" {
                    return Err("cada malla lleva un solo material".into());
                }
                let (i, mut cmds) = creativity_ui_editor::ops::duplicate(d, id, n.parent.clone(), None);
                let w = scene::bounds(d, std::slice::from_ref(id), Xf::ID).map_or(1.0, |(lo, hi)| hi.x - lo.x);
                if let Some(Command::CreateNode { node, .. }) = cmds.first_mut() {
                    node.name = format!("{} copia", n.name);
                    if n.get("CFrame").is_some() || n.class != "WeldConstraint" && n.class != "Motor6D" {
                        let x = scene::world(d, id);
                        node.properties.insert("CFrame".into(), ops::cf(scene::under(d, n.parent.as_ref(), Xf::new(x.p + Vec3::X * w, x.q))));
                    }
                }
                new.push(i);
                out.extend(cmds);
            }
            if out.is_empty() {
                return Err("selecciona algo".into());
            }
            Ok((new, group("Duplicar", out)))
        });
    }

    /// Operations of the ribbon and the menus that keep the selection.
    pub fn s_keep(&mut self, op: impl FnOnce(&Document, &[NodeId]) -> Result<Command, String>) {
        self.s_op(|d, sel| op(d, sel).map(|c| (sel.to_vec(), c)));
    }

    pub fn s_group(&mut self) {
        self.s_op(|d, sel| ops::wrap(d, sel).map(|(i, c)| (vec![i], c)));
    }

    pub fn s_ungroup(&mut self) {
        self.s_op(|d, sel| ops::unwrap(d, sel.first().ok_or("selecciona un modelo")?));
    }

    pub fn s_mount(&mut self) {
        self.s_keep(|d, sel| match sel {
            [a, b] => ops::mount(d, a, b),
            _ => Err("selecciona el socket que se mueve y después el socket de destino".into()),
        });
    }

    pub fn s_variant(&mut self, profile: &str) {
        self.s_op(|d, sel| ops::variant(d, sel.first().ok_or("selecciona un modelo")?, profile).map(|(i, c)| (vec![i], c)));
    }

    pub fn s_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let down = |k: Key| ctx.input(|i| i.key_pressed(k));
        // The right button flies with WASD.
        if ctx.input(|i| i.pointer.secondary_down()) {
            return;
        }
        if cmd {
            for (k, (t, ..)) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4].into_iter().zip(TOOLS) {
                if down(k) {
                    self.sp_mut().unwrap().tool = t;
                }
            }
            if down(Key::G) {
                if shift {
                    self.s_ungroup();
                } else {
                    self.s_group();
                }
            }
            if down(Key::L) {
                let sp = self.sp_mut().unwrap();
                sp.local = !sp.local;
            }
            if down(Key::R) {
                self.s_keep(|d, sel| Ok(group("Girar", ops::rotate(d, sel, Vec3::Y, std::f32::consts::FRAC_PI_2))));
            }
            if down(Key::A) {
                let sp = self.sp_mut().unwrap();
                sp.sel = sp.roots();
            }
            return;
        }
        if down(Key::F) {
            self.sp_mut().unwrap().fit = true;
        }
        if down(Key::Escape) && self.palette.is_none() {
            let sp = self.sp_mut().unwrap();
            if sp.drag.take().is_some() {
                let _ = sp.s.undo("ui");
                sp.fix();
            } else if sp.through.take().is_none() && std::mem::take(&mut sp.marked).is_empty() {
                sp.sel.clear();
            }
        }
        let step = self.snap3.0.max(0.01) * if shift { 10.0 } else { 1.0 };
        let ax = |n: Key, p: Key| step * (down(p) as i32 - down(n) as i32) as f32;
        let d = Vec3::new(ax(Key::ArrowLeft, Key::ArrowRight), ax(Key::PageDown, Key::PageUp), ax(Key::ArrowUp, Key::ArrowDown));
        if d != Vec3::ZERO && ctx.memory(|m| m.focused().is_none()) && self.palette.is_none() {
            let Some(sp) = self.sp() else { return };
            let c = group("Mover", ops::translate(&sp.s.doc, &sp.sel, d));
            let key = format!("nudge:{:?}", sp.sel);
            self.s_exec_coalesced(c, Some(&key));
        }
    }

    // ---- import -----------------------------------------------------------

    pub fn import_model_dialog(&mut self, root: Option<NodeId>) {
        if self.open.is_none() {
            return;
        }
        let mut f = rfd::FileDialog::new().add_filter("Modelo 3D", &["glb", "gltf", "obj", "blend", "fbx"]);
        if let Some(d) = &self.sinputs.folder {
            f = f.set_directory(d);
        }
        if let Some(p) = f.pick_file() {
            self.start_import(p, root);
        }
    }

    /// Read a file in the background and show what importing it would do.
    pub fn start_import(&mut self, path: PathBuf, root: Option<NodeId>) {
        self.sinputs.folder = path.parent().map(Path::to_path_buf);
        let scale = root.as_ref().and_then(|r| self.sp()?.s.doc.get(r)).map_or(1.0, build::scale_of_import);
        self.sinputs.importing = Some(Importing { path, scale, root, asset: None, rx: None, error: None, ready: None });
        self.prepare_import();
    }

    /// Read again, for instance at another scale.
    pub fn prepare_import(&mut self) {
        let (Some(o), Some(i)) = (&self.open, &mut self.sinputs.importing) else {
            return;
        };
        let (tx, rx) = std::sync::mpsc::channel();
        let (path, scale, root, meshes, asset) = (i.path.clone(), i.scale, o.s.project.root.clone(), self.meshes.clone(), i.asset.clone());
        i.rx = Some(rx);
        i.ready = None;
        i.error = None;
        std::thread::spawn(move || {
            let run = || {
                let a = match asset {
                    Some(a) => a,
                    None => Arc::new(flow::read(&path)?),
                };
                let p = Project::open(&root).map_err(|e| e.to_string())?;
                let prep = build::prepare(&p, &Catalog::open(&p)?, &meshes, &a, &stem(&path), scale)?;
                Ok((a, prep))
            };
            let _ = tx.send(run());
        });
    }

    /// Take the background result, if it is there.
    pub fn poll_import(&mut self) {
        let Some(i) = &mut self.sinputs.importing else {
            return;
        };
        let Some(res) = i.rx.as_ref().and_then(|r| r.try_recv().ok()) else {
            return;
        };
        i.rx = None;
        let (path, root, scale) = (i.path.clone(), i.root.clone(), i.scale);
        let out = res.and_then(|(asset, prep)| {
            let ready = self.describe_import(&prep, &path, root.as_ref(), scale)?;
            Ok((asset, ready))
        });
        let Some(i) = &mut self.sinputs.importing else {
            return;
        };
        match out {
            Ok((a, r)) => {
                i.asset = Some(a);
                i.ready = Some(r);
            }
            Err(e) => i.error = Some(e),
        }
        self.library = None;
    }

    fn describe_import(&self, p: &Prepared, path: &Path, root: Option<&NodeId>, scale: f32) -> Result<Ready, String> {
        let o = self.open.as_ref().ok_or("sin proyecto")?;
        let blank = Document::new_scene(o.s.project.manifest.project_id.clone(), "Escena");
        let doc = self.sp().map_or(&blank, |s| &s.s.doc);
        self.with_ctx(|ctx| {
            let plan = flow::plan(doc, ctx, p, &file_name(path), root, scale)?;
            let picture = render::thumbnail(&plan.after, ctx, std::slice::from_ref(&plan.root), 220);
            Ok(Ready { plan, picture, texture: None })
        })
    }

    pub fn finish_import(&mut self) {
        let Some(i) = self.sinputs.importing.take() else {
            return;
        };
        let Some(r) = i.ready else { return };
        if self.sp().is_none() {
            self.new_scene(&stem(&i.path));
        }
        if let Some(c) = r.plan.command {
            self.s_exec(c);
        }
        if let Some(sp) = self.sp_mut() {
            sp.sel = vec![r.plan.root];
            sp.fix();
            sp.fit |= i.root.is_none();
            sp.recheck();
        }
        for l in &r.plan.losses {
            self.toast(format!("{}: {l}", file_name(&i.path)), false);
        }
        self.toast(format!("{}: {}", if i.root.is_some() { "Actualizado" } else { "Importado" }, file_name(&i.path)), false);
        self.library = None;
    }

    // ---- links with graphics and the interface ------------------------------

    /// Give volume to the selected layers of the open graphic.
    pub fn extrude_selection(&mut self, scene: Option<DocumentId>) {
        let tokens = self.tokens();
        let Some((graphic, layers)) = self.g().map(|g| (g.s.doc.clone(), g.sel.clone())) else {
            return;
        };
        if !layers.iter().any(|l| link::can_extrude(&graphic, l)) {
            self.toast("Selecciona capas vectoriales con área: formas, trazados, texto o booleanos", true);
            return;
        }
        match scene {
            Some(s) => self.show_graphic(Some(s)),
            None => self.new_scene(&graphic.name),
        }
        let Some(sp) = self.sp() else { return };
        let at = Vec3::new(sp.orbit.target.x, 5.0, sp.orbit.target.z);
        let res = self.with_ctx(|ctx| flow::extrude(&sp.s.doc, &graphic, &tokens, &layers, ctx, None, at));
        match res {
            Ok((id, c)) => {
                self.s_exec(c);
                if let Some(sp) = self.sp_mut() {
                    sp.sel = vec![id];
                    sp.fix();
                    sp.fit = true;
                }
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    /// Bring volumes up to date with their vectors. Returns how many changed.
    pub fn update_volumes(&mut self) -> usize {
        let tokens = self.tokens();
        let mut changed = 0;
        for k in 0..self.scenes.len() {
            for g in 0..self.graphics.len() {
                let (sp, gr) = (&self.scenes[k], &self.graphics[g]);
                match link::reextrude(&sp.s.doc, &gr.s.doc, &tokens, &sp.s.project, &self.meshes) {
                    Ok(up) => {
                        let problems: Vec<String> = up.problems.iter().map(|(i, e)| format!("{}: {e}", sp.s.doc.get(i).map_or("?", |n| &n.name))).collect();
                        let id = sp.id().clone();
                        if up.command.is_some_and(|c| self.s_exec_on(&id, c, None)) {
                            changed += up.changed.len();
                        }
                        problems.into_iter().for_each(|p| self.toast(p, true));
                    }
                    Err(e) => self.toast(e, true),
                }
                // Materials painted with the graphic: only the ones that changed move.
                let (sp, gr) = (&self.scenes[k], &self.graphics[g]);
                match creativity_scene::texture::update(&sp.s.doc, &gr.s.doc, &tokens, &sp.s.project, &self.images) {
                    Ok(Some(c)) => {
                        let n = match &c {
                            Command::Group { commands, .. } => commands.iter().filter(|c| matches!(c, Command::SetMeta { .. })).count(),
                            _ => 1,
                        };
                        let id = sp.id().clone();
                        if self.s_exec_on(&id, c, None) {
                            changed += n;
                        }
                    }
                    Ok(None) => {}
                    Err(e) => self.toast(e, true),
                }
            }
        }
        changed
    }

    /// Paint a material with a graphic: its color map follows the first output
    /// of the graphic's first artboard (one is made if it has none).
    pub fn paint_with_graphic(&mut self, material: &NodeId, graphic: &DocumentId) {
        let tokens = self.tokens();
        let Some(gi) = self.graphics.iter().position(|g| g.id() == graphic) else { return };
        let Some(board) = self.graphics[gi].s.doc.roots.iter().find(|r| self.graphics[gi].s.doc.nodes[*r].class == "Artboard").cloned() else {
            self.toast("Ese gráfico no tiene ninguna mesa de trabajo", true);
            return;
        };
        let res = creativity_scene::texture::output_of(&self.graphics[gi].s.doc, &board);
        let out = match res {
            Ok((out, Some(c))) => {
                if let Err(e) = self.graphics[gi].s.execute(c, None, "ui") {
                    self.toast(e.to_string(), true);
                    return;
                }
                out
            }
            Ok((out, None)) => out,
            Err(e) => return self.toast(e, true),
        };
        let g = &self.graphics[gi];
        let built = creativity_graphics::derive::build_output(&g.s.doc, &tokens, &g.s.project, &self.images, &out);
        let Some(sp) = self.sp() else { return };
        match built.and_then(|d| creativity_scene::texture::link(&sp.s.doc, material, &g.s.doc, &d)) {
            Ok(c) => self.s_exec(c),
            Err(e) => self.toast(e, true),
        }
    }

    /// Show the picture of a camera in an image of the interface.
    pub fn place_render(&mut self, id: &DocumentId, camera: &NodeId, node: &NodeId) {
        let (Some(o), Some(sp)) = (&self.open, self.scenes.iter().find(|s| s.id() == id)) else {
            return;
        };
        let res = self.with_ctx(|ctx| flow::show_render(&o.s.doc, node, &sp.s.doc, ctx, camera));
        match res {
            Ok(c) => {
                self.library = None;
                self.exec_document(c);
            }
            Err(e) => self.toast(format!("No se pudo generar la imagen: {e}"), true),
        }
    }

    pub fn insert_render(&mut self, id: &DocumentId, camera: &NodeId) {
        let Some(r) = self.scenes.iter().find(|s| s.id() == id).and_then(|s| s.s.doc.get(camera)) else {
            return;
        };
        let (w, h) = (schema::num(r, "Width"), schema::num(r, "Height"));
        let camera = camera.clone();
        self.insert_picture(w, h, |app, node| app.place_render(id, &camera, node));
    }

    // ---- files --------------------------------------------------------------

    /// Pictures of the project, for texture lists.
    pub fn library_images(&mut self) -> Vec<creativity_assets::AssetRecord> {
        if !self.library_query.is_empty() || self.library.is_none() {
            let Some(o) = &self.open else {
                return Vec::new();
            };
            let all = Catalog::open(&o.s.project).and_then(|c| c.search("")).unwrap_or_default();
            if self.library_query.is_empty() {
                self.library = Some(all.clone());
            }
            return all;
        }
        self.library.clone().unwrap_or_default()
    }

    /// Import a picture chosen by the user.
    pub fn pick_image(&mut self) -> Option<String> {
        let file = rfd::FileDialog::new().add_filter("Imagen", &["png", "jpg", "jpeg"]).pick_file()?;
        let o = self.open.as_ref()?;
        let res = Catalog::open(&o.s.project).and_then(|c| c.import(&o.s.project, &file));
        self.library = None;
        match res {
            Ok((a, _)) => Some(a.rel_path),
            Err(e) => {
                self.toast(format!("No se pudo importar: {e}"), true);
                None
            }
        }
    }

    /// The selected model, or the whole scene, for other programs.
    pub fn export_model(&mut self) {
        let Some(sp) = self.sp() else { return };
        let roots = sp.subject().map_or_else(|| sp.roots(), |s| vec![s]);
        let name = derive::clean(roots.first().filter(|_| roots.len() == 1).and_then(|r| sp.s.doc.get(r)).map_or(&sp.s.doc.name, |n| &n.name));
        let Some(path) = rfd::FileDialog::new().add_filter("glTF binario", &["glb"]).add_filter("OBJ", &["obj"]).set_file_name(format!("{name}.glb")).save_file() else {
            return;
        };
        let (doc, root, images, meshes) = (sp.s.doc.clone(), sp.s.project.root.clone(), self.images.clone(), self.meshes.clone());
        self.export_job("Exportar modelo 3D", move || {
            let p = Project::open(&root).map_err(|e| e.to_string())?;
            let files = studio::export(&doc, &Ctx { project: Some(&p), images: &images, meshes: &meshes }, &roots, &path)?;
            Ok(format!("{} ({} archivos)", path.display(), files.len()))
        });
    }

    pub fn export_job(&mut self, label: &str, f: impl FnOnce() -> Result<String, String> + Send + 'static) {
        let id: JobId = self.jobs.spawn(label.to_string(), move |ctx| {
            ctx.progress(0.2, "generando")?;
            f()
        });
        self.job_kinds.push((id, JobKind::Export));
    }

    /// Joints of the selected model, for animation tools.
    pub fn export_rig(&mut self) {
        let Some(sp) = self.sp() else { return };
        let res = sp.subject().ok_or("selecciona un modelo".to_string()).and_then(|m| {
            let (n, path) = self.with_ctx(|ctx| flow::save_rig(&sp.s.doc, ctx, &m))?;
            Ok(format!("Rig de {n} uniones guardado en {}", path.display()))
        });
        match res {
            Ok(m) => self.toast(m, false),
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    // ---- Studio ---------------------------------------------------------------

    /// Revisions that decide what Studio receives.
    pub fn marks(&self) -> Vec<u64> {
        self.open.iter().map(|o| o.s.doc.revision).chain(self.scenes.iter().map(|s| s.s.doc.revision)).collect()
    }

    /// Interface and scenes as Studio sees them.
    pub fn gather(&self) -> Result<(Document, Report), String> {
        let o = self.open.as_ref().ok_or("no hay proyecto")?;
        let open: Vec<&Document> = self.scenes.iter().map(|s| &s.s.doc).collect();
        self.with_ctx(|ctx| studio::gather(&o.s.doc, &open, ctx))
    }

    /// What Studio still lacks; kept until something changes.
    pub fn report(&mut self) -> Report {
        if self.scenes.is_empty() {
            return Report::default();
        }
        let marks = self.marks();
        let busy = self.scenes.iter().any(|s| s.drag.is_some());
        if self.sinputs.report.as_ref().is_none_or(|r| r.0 != marks && !busy) {
            match self.gather() {
                Ok((_, r)) => self.sinputs.report = Some((marks, r)),
                Err(e) => {
                    let r = Report { problems: vec![(NodeId::from_raw(""), e)], ..Default::default() };
                    self.sinputs.report = Some((marks, r));
                }
            }
        }
        self.sinputs.report.as_ref().unwrap().1.clone()
    }

    /// Take values that were only changed in Studio.
    pub fn adopt(&mut self, list: Vec<(NodeId, String, Option<Value>)>) {
        let (ui, rest): (Vec<_>, Vec<_>) = list.into_iter().partition(|(i, ..)| self.doc().is_some_and(|d| d.contains(i)));
        let cmds: Vec<Command> = ui.into_iter().filter(|(_, k, _)| !k.starts_with('$')).map(|(id, property, value)| Command::SetProperty { id, property, value }).collect();
        if !cmds.is_empty() {
            self.exec_document(group("Adoptar valores de Studio", cmds));
        }
        for k in 0..self.scenes.len() {
            let doc = &self.scenes[k].s.doc;
            let mut mine: Vec<_> = rest.iter().filter(|(i, ..)| doc.contains(i)).collect();
            mine.sort_by_key(|(i, ..)| studio::depth(doc, i));
            let mut tmp = doc.clone();
            let mut out = Vec::new();
            for (i, key, v) in mine {
                if let Some(c) = studio::adopt(&tmp, i, key, v.as_ref()) {
                    if c.clone().apply(&mut tmp).is_ok() {
                        out.push(c);
                    }
                }
            }
            let id = self.scenes[k].id().clone();
            self.s_exec_on(&id, group("Adoptar valores de Studio", out), None);
        }
    }

    /// Name of a node of any document that goes to Studio.
    pub fn name_of(&self, id: &NodeId) -> String {
        let docs = self.open.iter().map(|o| &o.s.doc).chain(self.scenes.iter().map(|s| &s.s.doc));
        docs.into_iter().find_map(|d| d.get(id)).map_or_else(|| id.to_string(), |n| n.name.clone())
    }

    /// One GLB with the meshes of a scene Studio lacks, for the 3D Importer.
    pub fn save_mesh_bundle(&mut self) {
        let rep = self.report();
        let mut done = Vec::new();
        let mut fail = None;
        for sp in &self.scenes {
            match self.with_ctx(|ctx| flow::save_meshes(&sp.s.doc, ctx, &rep)) {
                Ok(p) => done.extend(p),
                Err(e) => fail = Some(e),
            }
        }
        for p in done {
            self.toast(format!("Mallas guardadas en {}. Impórtalas con el Importador 3D de Studio, selecciónalas y pulsa «Vincular mallas seleccionadas» en el plugin.", p.display()), false);
        }
        if let Some(e) = fail {
            self.toast(e, true);
        }
    }

    /// Upload the meshes Studio lacks as models; their ids come back through
    /// the plugin.
    pub fn upload_meshes(&mut self) {
        let Some(owner) = Owner::parse(self.owner.trim()) else {
            self.toast("Indica el propietario como user:<id> o group:<id>", true);
            return;
        };
        let Some(key) = creativity_assets::api_key() else {
            self.toast("Falta la API key de Open Cloud: ejecuta `creativity-cli set-key` o define CREATIVITY_ROBLOX_API_KEY", true);
            return;
        };
        if self.target().is_none() {
            self.toast("Conecta Studio antes: el plugin lee los identificadores de las mallas subidas", true);
            return;
        }
        let rep = self.report();
        let mut jobs = Vec::new();
        for sp in &self.scenes {
            let mine: Vec<_> = rep.meshes.iter().filter(|m| sp.s.doc.contains(&m.node)).cloned().collect();
            if mine.is_empty() {
                continue;
            }
            match self.with_ctx(|ctx| studio::mesh_bundle(&sp.s.doc, ctx, &mine)) {
                Ok(b) => jobs.push((sp.s.doc.name.clone(), sp.s.project.root.clone(), b)),
                Err(e) => {
                    self.toast(e, true);
                    return;
                }
            }
        }
        for (name, root, bytes) in jobs {
            let (owner, key) = (owner.clone(), key.clone());
            self.uploading = true;
            let id = self.jobs.spawn(format!("Subir mallas de {name}"), move |ctx| {
                ctx.progress(0.2, "preparando")?;
                let p = Project::open(&root).map_err(|e| e.to_string())?;
                let rel = format!("assets/derived/{}-{}.glb", derive::clean(&name), &creativity_assets::sha256_hex(&bytes)[..12]);
                let path = p.resolve(&rel).map_err(|e| e.to_string())?;
                creativity_document::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
                ctx.progress(0.4, "subiendo a Open Cloud")?;
                let o = creativity_assets::upload_model(&p, &rel, &owner, &key, &format!("{name} mallas"))?;
                Ok(o.link().asset_id.to_string())
            });
            self.job_kinds.push((id, JobKind::Meshes));
        }
    }

    /// Ask Studio's plugin to publish these images with the user's own
    /// session: no Open Cloud key needed. Studio asks the user to confirm.
    pub fn upload_via_studio(&mut self, rels: &[String]) {
        let Some(o) = self.open.as_ref() else { return };
        let project = o.s.project.clone();
        let Some(b) = o.bridge.clone() else {
            self.toast("Conecta Studio primero (Studio › Conexión)", true);
            return;
        };
        let mut jobs = Vec::new();
        for rel in rels {
            match studio::studio_image(&project, rel) {
                Ok(i) => {
                    self.studio_uploads.insert(i.hash.clone(), rel.clone());
                    jobs.push(creativity_sync::protocol::ImageJob { hash: i.hash, name: i.name, width: i.width, height: i.height, rgba: i.rgba });
                }
                Err(e) => self.toast(format!("No se pudo preparar {rel}: {e}"), true),
            }
        }
        if jobs.is_empty() {
            return;
        }
        let n = jobs.len();
        match b.upload_images(jobs) {
            Ok(()) => self.toast(format!("{n} imágenes enviadas a Studio para publicar. Acepta la subida en Studio."), false),
            Err(e) => self.toast(e, true),
        }
    }

    /// Ids of the images Studio published.
    pub fn poll_studio_images(&mut self) {
        let Some(b) = self.open.as_ref().and_then(|o| o.bridge.clone()) else { return };
        let got = b.take_images();
        if got.is_empty() {
            return;
        }
        let cat = match Catalog::open(&self.open.as_ref().unwrap().s.project) {
            Ok(c) => c,
            Err(e) => return self.toast(format!("No se pudo abrir el catálogo: {e}"), true),
        };
        let mut ok = 0;
        for r in got {
            let Some(rel) = self.studio_uploads.remove(&r.hash) else { continue };
            if let Some(e) = &r.error {
                self.toast(format!("Studio no publicó {rel}: {e}"), true);
                continue;
            }
            match studio::link_image(&cat, &r.hash, &rel, r.asset_id, "studio") {
                Ok(()) => ok += 1,
                Err(e) => self.toast(format!("{rel}: {e}"), true),
            }
        }
        if ok > 0 {
            self.sinputs.report = None;
            self.toast(format!("{ok} imágenes publicadas desde Studio; ya se pueden enviar"), false);
        }
    }

    /// Mesh ids the plugin found.
    pub fn poll_meshes(&mut self) {
        let Some(b) = self.open.as_ref().and_then(|o| o.bridge.clone()) else {
            return;
        };
        let (found, failed) = b.take_meshes();
        for id in failed {
            self.toast(format!("Studio no pudo leer el modelo {id}. Espera a que Roblox lo modere y vuelve a subirlo."), true);
        }
        if found.is_empty() {
            return;
        }
        self.sinputs.report = None;
        let wanted = self.report().meshes;
        let res = Catalog::open(&self.open.as_ref().unwrap().s.project).and_then(|c| studio::link_meshes(&c, &wanted, &found, self.owner.trim()));
        self.sinputs.report = None;
        match res {
            Ok(0) => self.toast("Ninguna de esas mallas es de este proyecto", true),
            Ok(n) => self.toast(format!("{n} mallas vinculadas; ya se pueden enviar"), false),
            Err(e) => self.toast(format!("No se pudieron vincular las mallas: {e}"), true),
        }
    }
}

/// How many errors and warnings.
pub fn tally(f: &[Finding]) -> (usize, usize) {
    let e = f.iter().filter(|f| f.level == Level::Error).count();
    (e, f.len() - e)
}

pub fn in_interface(app: &App, id: &NodeId) -> bool {
    app.doc().is_some_and(|d| d.contains(id))
}

/// Size typed in the panel: never zero.
pub fn solid(v: Vector3) -> Vector3 {
    vector3(Vec3::new(v.x, v.y, v.z).clamp(Vec3::splat(0.05), Vec3::splat(2048.0)))
}

pub fn set_of(v: &[NodeId]) -> BTreeSet<NodeId> {
    v.iter().cloned().collect()
}
