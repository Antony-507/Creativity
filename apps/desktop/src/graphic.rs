//! Open graphic documents: their state in the window and what can be done
//! with them. The canvas is in `gcanvas`, the panels in `gpanel`.

use crate::app::{App, JobKind};
use crate::gcanvas::{Drag, Tool};
use creativity_assets::Catalog;
use creativity_commands::Command;
use creativity_core::{Color3, DocumentId, NodeId, Value};
use creativity_document::{Design, Document, Node, Project};
use creativity_graphics::kurbo::{BezPath, Point, Rect, Vec2};
use creativity_graphics::{derive, eps, geom, ops, presets, render, schema, svg};
use creativity_session::{EditSession, Recovery};
use std::collections::{HashMap, HashSet};
use std::time::Instant;

/// How an output is right now.
#[derive(Clone)]
pub struct Info {
    pub hash: Option<String>,
    /// The file, if it has been built.
    pub file: Option<String>,
    pub bytes: u64,
    pub size: (u32, u32),
}

pub struct Graphic {
    pub s: EditSession,
    pub recovery: Option<Recovery>,
    pub last_change: Instant,
    /// Has a tab.
    pub open: bool,
    pub sel: Vec<NodeId>,
    pub tool: Tool,
    /// Screen points per canvas unit, and the canvas point in the middle.
    pub zoom: f32,
    pub center: Point,
    pub fit: bool,
    /// Where the canvas is in the window.
    pub canvas: egui::Rect,
    /// Simulated state being shown and edited.
    pub state: Option<String>,
    pub drag: Option<Drag>,
    /// Anchor and outgoing handle of each pen point, in artboard coordinates.
    pub pen: Vec<(Point, Vec2)>,
    pub pen_board: Option<NodeId>,
    /// Point of the path being edited.
    pub point: Option<usize>,
    /// Area that limits the brush, in artboard coordinates.
    pub area: Option<(NodeId, BezPath)>,
    pub cache: Option<(crate::gcanvas::Key, egui::TextureHandle)>,
    /// The last full picture took long: draft quality while dragging.
    pub slow: bool,
    pub thumbs: HashMap<(NodeId, String), (u64, Design, egui::TextureHandle)>,
    pub collapsed: HashSet<NodeId>,
    info: Option<(u64, Design, HashMap<NodeId, Info>)>,
}

#[derive(Clone)]
pub struct Brush {
    pub size: f64,
    pub hardness: f64,
    pub transparency: f64,
    pub color: Color3,
}

impl Default for Brush {
    fn default() -> Self {
        Self { size: 24.0, hardness: 0.8, transparency: 0.0, color: Color3::rgb8(255, 211, 77) }
    }
}

/// Text fields of the graphics panels.
#[derive(Default)]
pub struct Inputs {
    pub state: String,
    /// Graphic being renamed, and its new name.
    pub rename: Option<(DocumentId, String)>,
    /// Graphic about to be removed from the project.
    pub remove: Option<DocumentId>,
    /// Outputs side by side.
    pub compare: bool,
}

/// Where the images of the UI stand with respect to one graphic.
#[derive(Default, Clone, PartialEq, Debug)]
pub struct Uses {
    pub total: usize,
    pub outdated: Vec<NodeId>,
    pub orphans: Vec<NodeId>,
}

impl Graphic {
    fn new(s: EditSession, recovery: Option<Recovery>) -> Self {
        Self {
            s,
            recovery,
            last_change: Instant::now(),
            open: false,
            sel: Vec::new(),
            tool: Tool::Select,
            zoom: 1.0,
            center: Point::ORIGIN,
            fit: true,
            canvas: egui::Rect::NOTHING,
            state: None,
            drag: None,
            pen: Vec::new(),
            pen_board: None,
            point: None,
            area: None,
            cache: None,
            slow: false,
            thumbs: HashMap::new(),
            collapsed: HashSet::new(),
            info: None,
        }
    }

    pub fn id(&self) -> &DocumentId {
        &self.s.doc.document_id
    }

    /// The document as shown: project tokens and the simulated state applied.
    pub fn view(&self, tokens: &Design) -> Document {
        derive::resolved(&self.s.doc, tokens, self.state.as_deref().unwrap_or(""))
    }

    pub fn boards(&self) -> Vec<NodeId> {
        self.s.doc.roots.iter().filter(|r| self.s.doc.nodes[*r].class == "Artboard").cloned().collect()
    }

    /// Artboard of the selection, else the first one.
    pub fn board(&self) -> Option<NodeId> {
        self.sel.iter().find_map(|s| geom::artboard_of(&self.s.doc, s)).or_else(|| self.boards().into_iter().next())
    }

    /// Output and atlas item status, recomputed when something changed.
    pub fn info(&mut self, tokens: &Design, project: &Project, images: &render::Images) -> &HashMap<NodeId, Info> {
        let rev = self.s.doc.revision;
        // A drag changes the document every frame; the status can wait.
        let wait = self.drag.is_some() && self.info.is_some();
        if !wait && !self.info.as_ref().is_some_and(|(r, t, _)| *r == rev && same_tokens(t, tokens)) {
            let d = &self.s.doc;
            let mut out = HashMap::new();
            for n in derive::outputs(d).into_iter().chain(derive::recipes(d).into_iter().filter(|n| n.class == "AtlasItem")) {
                let plan = derive::planned(d, tokens, project, images, &n.id);
                let path = plan.as_ref().and_then(|p| project.resolve(&p.rel_path).ok());
                let bytes = path.and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len());
                out.insert(n.id.clone(), Info { hash: plan.as_ref().map(|p| p.hash.clone()), size: plan.as_ref().map_or((0, 0), |p| p.file), file: bytes.and(plan.map(|p| p.rel_path)), bytes: bytes.unwrap_or(0) });
            }
            self.info = Some((rev, tokens.clone(), out));
        }
        &self.info.as_ref().unwrap().2
    }

    /// Files were built: sizes changed, hashes did not.
    pub fn built(&mut self) {
        self.info = None;
    }

    pub fn fix(&mut self) {
        let d = &self.s.doc;
        self.sel.retain(|i| d.contains(i));
        if self.state.as_ref().is_some_and(|s| !d.design.scenarios.iter().any(|x| &x.name == s)) {
            self.state = None;
        }
        if self.area.as_ref().is_some_and(|(b, _)| !d.contains(b)) {
            self.area = None;
        }
        if self.pen_board.as_ref().is_some_and(|b| !d.contains(b)) {
            self.pen.clear();
            self.pen_board = None;
        }
    }
}

pub fn same_tokens(a: &Design, b: &Design) -> bool {
    a.tokens == b.tokens && a.mode == b.mode
}

pub fn uses(ui: &Document, g: &Document, info: &HashMap<NodeId, Info>) -> Uses {
    let mut u = Uses::default();
    for (n, r) in derive::consumers(ui, g) {
        u.total += 1;
        if g.get(&r.output).is_none() {
            u.orphans.push(n.id.clone());
        } else if info.get(&r.output).and_then(|i| i.hash.as_ref()).is_some_and(|h| *h != r.hash) {
            u.outdated.push(n.id.clone());
        }
    }
    u
}

impl App {
    pub fn tokens(&self) -> Design {
        self.open.as_ref().map(|o| o.s.doc.design.clone()).unwrap_or_default()
    }

    pub fn g(&self) -> Option<&Graphic> {
        self.active.as_ref().and_then(|a| self.graphics.iter().find(|g| g.id() == a))
    }

    pub fn g_mut(&mut self) -> Option<&mut Graphic> {
        let a = self.active.clone()?;
        self.graphics.iter_mut().find(|g| *g.id() == a)
    }

    /// Open every graphic of the project (their files are small).
    // ponytail: all at once; open on demand if projects reach hundreds.
    pub fn load_graphics(&mut self) {
        self.graphics.clear();
        self.active = None;
        self.images = Default::default();
        let Some(o) = &self.open else { return };
        let ids: Vec<DocumentId> = o.s.project.graphics().map(|g| g.document_id.clone()).collect();
        let mut errors = Vec::new();
        for id in ids {
            match o.s.open_document(&id) {
                Ok((s, r)) => self.graphics.push(Graphic::new(s, r)),
                Err(e) => errors.push(format!("No se pudo abrir un gráfico: {e}")),
            }
        }
        for e in errors {
            self.toast(e, true);
        }
    }

    /// Show a graphic, scene or animation, or the interface with `None`.
    pub fn show_graphic(&mut self, id: Option<DocumentId>) {
        use crate::ribbon::Tab;
        if let Some(id) = &id {
            if let Some(g) = self.graphics.iter_mut().find(|g| g.id() == id) {
                g.open = true;
                self.tab = Tab::Graphic;
            } else if let Some(s) = self.scenes.iter_mut().find(|s| s.id() == id) {
                s.open = true;
                self.tab = Tab::Scene;
            } else if let Some(a) = self.anims.iter_mut().find(|a| a.id() == id) {
                a.open = true;
                self.tab = Tab::Anim;
            } else if let Some(v) = self.videos.iter_mut().find(|v| v.id() == id) {
                v.open = true;
                self.tab = Tab::Video;
            } else {
                return;
            }
        } else if matches!(self.tab, Tab::Graphic | Tab::Scene | Tab::Anim | Tab::Video) {
            self.tab = crate::ribbon::Tab::Home;
        }
        if self.active != id {
            // Nothing plays or follows out of sight.
            self.a_live(false);
            if let Some(a) = self.an_mut() {
                a.playing = false;
            }
            self.v_stop();
        }
        self.active = id;
        self.renaming = None;
    }

    pub fn close_graphic(&mut self, id: &DocumentId) {
        self.save();
        if let Some(g) = self.graphics.iter_mut().find(|g| g.id() == id) {
            g.open = false;
        }
        if let Some(s) = self.scenes.iter_mut().find(|s| s.id() == id) {
            s.open = false;
        }
        if let Some(a) = self.anims.iter_mut().find(|a| a.id() == id) {
            a.open = false;
        }
        if let Some(v) = self.videos.iter_mut().find(|v| v.id() == id) {
            v.open = false;
        }
        if self.active.as_ref() == Some(id) {
            self.show_graphic(None);
        }
    }

    fn add_graphic(&mut self, mut doc: Document) {
        let Some(o) = &mut self.open else { return };
        let taken: HashSet<String> = o.s.project.graphics().map(|g| g.name.clone()).collect();
        let base = doc.name.clone();
        let mut k = 2;
        while taken.contains(&doc.name) {
            doc.name = format!("{base} {k}");
            k += 1;
        }
        if o.s.read_only() {
            self.toast("El proyecto está abierto en otra ventana de Creativity (solo lectura)", true);
            return;
        }
        match o.s.project.add_document(&doc).and_then(|_| o.s.open_document(&doc.document_id)) {
            Ok((s, r)) => {
                let id = doc.document_id.clone();
                self.graphics.push(Graphic::new(s, r));
                self.show_graphic(Some(id));
                self.show_graphics_panel();
            }
            Err(e) => self.toast(format!("No se pudo crear el gráfico: {e}"), true),
        }
    }

    pub fn new_graphic(&mut self, preset: &str) {
        let Some(o) = &self.open else { return };
        if let Some(doc) = presets::build(preset, o.s.project.manifest.project_id.clone()) {
            self.add_graphic(doc);
        }
    }

    pub fn import_svg_dialog(&mut self) {
        if self.open.is_none() {
            return;
        }
        let Some(file) = rfd::FileDialog::new().add_filter("SVG o EPS", &["svg", "eps", "epsf", "epsi"]).add_filter("SVG", &["svg"]).add_filter("EPS", &["eps", "epsf", "epsi"]).pick_file() else {
            return;
        };
        self.import_vector_file(&file);
    }

    /// An SVG or an EPS (told apart by its content) as editable layers.
    pub fn import_vector_file(&mut self, file: &std::path::Path) {
        let bytes = match std::fs::read(file) {
            Ok(b) => b,
            Err(e) => return self.toast(format!("No se pudo leer {}: {e}", file.display()), true),
        };
        let kind = if eps::is_eps(&bytes) { "EPS" } else { "SVG" };
        let read = if kind == "EPS" { eps::import(&bytes) } else { svg::import(&bytes) };
        match read {
            Ok(i) => {
                let name = file.file_stem().and_then(|s| s.to_str()).unwrap_or(kind).to_string();
                self.insert_vector(&name, &i, kind);
            }
            Err(e) => self.toast(format!("No se pudo importar el {kind}: {e}"), true),
        }
    }

    /// Into the open graphic as a new artboard, or as a new graphic; `kind`
    /// names the source in messages.
    pub fn insert_vector(&mut self, name: &str, i: &svg::Import, kind: &str) {
        if let Some(g) = self.g_mut() {
            let (id, c) = ops::insert_svg(&g.s.doc, name, i);
            g.sel = vec![id];
            g.fit = true;
            self.g_exec(c);
        } else if let Some(o) = &self.open {
            let mut d = Document::new_graphic(o.s.project.manifest.project_id.clone(), name);
            let (_, c) = ops::insert_svg(&d, name, i);
            if let Err(e) = c.apply(&mut d) {
                self.toast(format!("No se pudo importar el {kind}: {e}"), true);
                return;
            }
            self.add_graphic(d);
        }
        for l in &i.losses {
            self.toast(format!("{kind}: {l}"), false);
        }
    }

    pub fn rename_graphic(&mut self, id: &DocumentId, name: &str) {
        let name = name.trim();
        let docs = self.graphics.iter_mut().map(|g| (&mut g.s, g.recovery.is_some())).chain(self.scenes.iter_mut().map(|s| (&mut s.s, s.recovery.is_some())));
        let mut docs = docs.chain(self.anims.iter_mut().map(|a| (&mut a.s, a.recovery.is_some()))).chain(self.videos.iter_mut().map(|v| (&mut v.s, v.recovery.is_some())));
        let (Some(o), Some((s, waits))) = (&mut self.open, docs.find(|d| d.0.doc.document_id == *id)) else {
            return;
        };
        if name.is_empty() || waits || s.read_only() {
            return;
        }
        s.doc.name = name.into();
        let done = o.s.project.add_document(&s.doc).and_then(|_| {
            s.project.manifest = o.s.project.manifest.clone();
            s.save()
        });
        if let Err(e) = done {
            self.toast(format!("No se pudo cambiar el nombre: {e}"), true);
        }
    }

    /// Take a graphic or scene out of the project; its file stays on disk.
    pub fn remove_graphic(&mut self, id: &DocumentId) {
        self.close_graphic(id);
        let Some(o) = &mut self.open else { return };
        match o.s.project.remove_document(id) {
            Ok(()) => {
                self.graphics.retain(|g| g.id() != id);
                self.scenes.retain(|s| s.id() != id);
                self.anims.retain(|a| a.id() != id);
                self.videos.retain(|v| v.id() != id);
                self.sinputs.report = None;
                self.toast("Documento quitado del proyecto. Su archivo sigue en documents/ y las imágenes que lo usan no cambian.", false);
            }
            Err(e) => self.toast(format!("No se pudo quitar: {e}"), true),
        }
    }

    /// Run a command on the open graphic. Property edits made while a state
    /// is shown go to that state.
    pub fn g_exec(&mut self, cmd: Command) {
        self.g_exec_coalesced(cmd, None);
    }

    pub fn g_exec_coalesced(&mut self, cmd: Command, key: Option<&str>) {
        let Some(g) = self.g_mut() else { return };
        if g.recovery.is_some() || matches!(&cmd, Command::Group { commands, .. } if commands.is_empty()) {
            return;
        }
        let cmd = match &g.state {
            Some(s) => ops::into_state(&g.s.doc, s, cmd),
            None => cmd,
        };
        let res = g.s.execute(cmd, key, "ui");
        g.fix();
        match res {
            Ok(()) => g.last_change = Instant::now(),
            Err(e) => self.toast(format!("No se pudo aplicar: {e}"), true),
        }
    }

    /// Run an operation on the open graphic as it is shown, and report why
    /// it was refused.
    pub fn g_op(&mut self, op: impl FnOnce(&Document, &[NodeId]) -> Result<(Vec<NodeId>, Command), String>) {
        let tokens = self.tokens();
        let Some(g) = self.g() else { return };
        match op(&g.view(&tokens), &g.sel) {
            Ok((sel, c)) => {
                self.g_exec(c);
                if let Some(g) = self.g_mut() {
                    g.sel = sel;
                    g.fix();
                }
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    /// Add a layer, output, atlas… where the selection says.
    pub fn g_insert(&mut self, class: &str) {
        match class {
            "Artboard" => self.g_op(|d, _| Ok(ops::artboard(d, &format!("Mesa {}", d.roots.len() + 1), 512.0, 512.0)).map(|(i, c)| (vec![i], c))),
            "Atlas" => self.g_op(|d, _| ops::atlas(d).map(|(i, c)| (vec![i], c))),
            "Output" => {
                let Some(b) = self.g().and_then(|g| g.board()) else {
                    return;
                };
                let state = self.g().and_then(|g| g.state.clone()).unwrap_or_default();
                self.g_op(|d, _| {
                    let w = schema::vec2(&d.nodes[&b], "Size").x as f64;
                    let name = if state.is_empty() { format!("{w}") } else { state.clone() };
                    let mut n = Node::new("Output", &name).prop("Width", Value::Number(w.clamp(1.0, 4096.0)));
                    if !state.is_empty() {
                        n = n.prop("State", Value::String(state));
                    }
                    Ok((vec![n.id.clone()], Command::CreateNode { node: n, parent: Some(b), index: None }))
                });
            }
            "AtlasItem" => self.g_op(|d, sel| {
                let atlas = sel.iter().find_map(|s| if d.nodes[s].class == "Atlas" { Some(s.clone()) } else { d.nodes[s].parent.clone().filter(|p| d.nodes[p].class == "Atlas") }).ok_or("selecciona un atlas")?;
                let b = d.roots.iter().find(|r| d.nodes[*r].class == "Artboard").ok_or("crea primero una mesa de trabajo")?;
                let n = ops::atlas_item(&d.nodes[b]);
                Ok((vec![n.id.clone()], Command::CreateNode { node: n, parent: Some(atlas), index: None }))
            }),
            _ => {
                let Some(b) = self.g().and_then(|g| g.board()) else {
                    self.toast("Crea primero una mesa de trabajo", true);
                    return;
                };
                let n = self.new_layer(class);
                self.g_op(|d, sel| {
                    let s = schema::vec2(&d.nodes[&b], "Size");
                    let (c, w) = (Point::new(s.x as f64 / 2.0, s.y as f64 / 2.0), s.x.min(s.y) as f64 * 0.4);
                    let at = sel.first().filter(|s| geom::artboard_of(d, s).as_ref() == Some(&b)).cloned().unwrap_or(b);
                    ops::create(d, Some(&at), n, Rect::from_center_size(c, (w, w))).map(|(i, c)| (vec![i], c))
                });
            }
        }
    }

    /// A layer with the colors chosen in the ribbon.
    pub fn new_layer(&self, class: &str) -> Node {
        let label = schema::class(class).map_or(class, |c| c.label);
        let mut n = Node::new(class, label);
        if schema::class(class).is_some_and(|c| c.prop("Color").is_some()) && class != "Stroke" {
            n = n.prop("Color", Value::Color3(self.brush.color));
        }
        if class == "Text" {
            n = n.prop("TextSize", Value::Number(64.0));
        }
        n
    }

    pub fn brush_stroke(&self, erase: bool) -> Node {
        let b = &self.brush;
        Node::new("Stroke", if erase { "Borrado" } else { "Trazo" })
            .prop("Width", Value::Number(b.size))
            .prop("Hardness", Value::Number(b.hardness))
            .prop("Transparency", Value::Number(b.transparency))
            .prop("Color", Value::Color3(b.color))
            .prop("Erase", Value::Bool(erase))
    }

    /// Import a picture as a layer.
    pub fn g_image(&mut self, rel: &str) {
        let Some(g) = self.g() else { return };
        let Some(board) = g.board() else { return };
        let Some(img) = self.images.get(Some(&g.s.project), rel) else {
            self.toast("No se pudo leer la imagen", true);
            return;
        };
        let name = std::path::Path::new(rel).file_stem().and_then(|s| s.to_str()).unwrap_or("Imagen").to_string();
        let mut n = Node::new("Image", &name);
        n.meta.local_image = Some(rel.into());
        let (w, h) = (img.width() as f64, img.height() as f64);
        self.g_op(|d, sel| {
            let s = schema::vec2(&d.nodes[&board], "Size");
            let k = (s.x as f64 / w).min(s.y as f64 / h).min(1.0);
            let r = Rect::from_center_size((s.x as f64 / 2.0, s.y as f64 / 2.0), (w * k, h * k));
            ops::create(d, sel.first().or(Some(&board)), n, r).map(|(i, c)| (vec![i], c))
        });
    }

    pub fn g_import_image(&mut self) {
        let Some(file) = rfd::FileDialog::new().add_filter("Imagen", &["png", "jpg", "jpeg"]).pick_file() else {
            return;
        };
        let Some(o) = &self.open else { return };
        match Catalog::open(&o.s.project).and_then(|c| c.import(&o.s.project, &file)) {
            Ok((a, _)) => {
                self.library = None;
                self.g_image(&a.rel_path);
            }
            Err(e) => self.toast(format!("No se pudo importar: {e}"), true),
        }
    }

    pub fn g_delete(&mut self) {
        let Some(g) = self.g_mut() else { return };
        if let (Tool::Nodes, Some(el), [id]) = (g.tool, g.point.take(), &g.sel[..]) {
            let id = id.clone();
            self.g_op(|d, _| {
                let n = d.get(&id).ok_or("la capa no existe")?;
                Ok((vec![id.clone()], ops::set_path(d, &id, &ops::delete_point(&geom::outline(d, n), el)?)?))
            });
            return;
        }
        let ids = ops::top_level(&g.s.doc, &g.sel);
        if !ids.is_empty() {
            self.g_exec(Command::Group { label: "Eliminar".into(), commands: ids.into_iter().map(|id| Command::DeleteNode { id }).collect() });
        }
    }

    pub fn g_duplicate(&mut self) {
        self.g_op(|d, sel| {
            let (mut new, mut out) = (Vec::new(), Vec::new());
            for id in ops::top_level(d, sel) {
                let n = &d.nodes[&id];
                let (i, mut cmds) = creativity_ui_editor::ops::duplicate(d, &id, n.parent.clone(), None);
                if let Some(Command::CreateNode { node, .. }) = cmds.first_mut() {
                    node.name = format!("{} copia", n.name);
                    let pos = if n.class == "Artboard" { Some(ops::free_place(d)) } else { schema::class(&n.class).and_then(|c| c.prop("Position")).map(|_| geom::v(schema::vec2(n, "Position")) + Vec2::new(16.0, 16.0)) };
                    if let Some(p) = pos {
                        node.properties.insert("Position".into(), ops::vec(p));
                    }
                }
                new.push(i);
                out.extend(cmds);
            }
            if out.is_empty() {
                return Err("selecciona alguna capa".into());
            }
            Ok((new, Command::Group { label: "Duplicar".into(), commands: out }))
        });
    }

    pub fn g_group(&mut self) {
        self.g_op(|d, sel| ops::group(d, sel).map(|(i, c)| (vec![i], c)));
    }

    pub fn g_ungroup(&mut self) {
        self.g_op(|d, sel| ops::ungroup(d, sel.first().ok_or("selecciona un grupo")?));
    }

    pub fn g_boolean(&mut self, op: &str) {
        self.g_op(|d, sel| ops::boolean(d, sel, op).map(|(i, c)| (vec![i], c)));
    }

    pub fn g_to_path(&mut self) {
        self.g_op(|d, sel| ops::to_path(d, sel.first().ok_or("selecciona una forma")?).map(|(i, c)| (vec![i], c)));
    }

    pub fn g_align(&mut self, edge: &str) {
        self.g_op(|d, sel| ops::align(d, sel, edge).map(|c| (sel.to_vec(), c)));
    }

    pub fn g_distribute(&mut self, vertical: bool) {
        self.g_op(|d, sel| ops::distribute(d, sel, vertical).map(|c| (sel.to_vec(), c)));
    }

    pub fn g_order(&mut self, up: bool) {
        self.g_op(|d, sel| Ok((sel.to_vec(), ops::reorder(d, sel, up).unwrap_or(Command::Group { label: String::new(), commands: vec![] }))));
    }

    /// The selected shape's stroke as a shape of its own.
    pub fn g_outline_stroke(&mut self) {
        self.g_op(|d, sel| ops::outline_stroke(d, sel.first().ok_or("selecciona una forma")?).map(|(i, c)| (vec![i], c)));
    }

    /// A grown (or shrunk, if negative) copy of the selected shape.
    pub fn g_offset(&mut self, distance: f64) {
        self.g_op(|d, sel| ops::offset_path(d, sel.first().ok_or("selecciona una forma")?, distance).map(|(i, c)| (vec![i], c)));
    }

    /// Sets the selected image's black and white points from its histogram.
    pub fn g_auto_levels(&mut self) {
        let images = self.images.clone();
        let project = self.open.as_ref().map(|o| o.s.project.clone());
        self.g_op(|d, sel| {
            let id = sel.first().ok_or("selecciona una imagen")?;
            let n = d.get(id).filter(|n| n.class == "Image").ok_or("selecciona una imagen")?;
            let rel = n.meta.local_image.clone().ok_or("la imagen no tiene archivo")?;
            let img = images.get(project.as_ref(), &rel).ok_or_else(|| format!("no se encuentra {rel}"))?;
            let (lo, hi) = render::auto_levels(&img).ok_or("la imagen es transparente")?;
            let r = |v: f64| Some(creativity_core::Value::Number((v * 1000.0).round() / 1000.0));
            Ok((vec![id.clone()], ops::set_many(id, "Niveles automáticos", &[("LevelBlack", r(lo)), ("LevelWhite", r(hi))])))
        });
    }

    /// Asks for a `.cube` LUT for the selected image or adjustment.
    pub fn g_load_lut_dialog(&mut self) {
        let Some(file) = rfd::FileDialog::new().add_filter("LUT de color", &["cube"]).pick_file() else {
            return;
        };
        self.g_load_lut(&file);
    }

    /// Copies a `.cube` LUT into the project (`assets/luts/`, with its
    /// fingerprint in the name) and gives it to the selected image or
    /// adjustment, at full strength.
    pub fn g_load_lut(&mut self, file: &std::path::Path) {
        let Some(o) = &self.open else { return };
        let project = o.s.project.clone();
        let read = std::fs::read(file).map_err(|e| e.to_string()).and_then(|b| {
            if b.len() > 64_000_000 {
                return Err("la LUT supera 64 MB".into());
            }
            let text = String::from_utf8(b.clone()).map_err(|_| "no es un archivo de texto".to_string())?;
            let lut = creativity_graphics::develop::Lut3d::parse_cube(&text)?;
            let stem: String = file.file_stem().and_then(|s| s.to_str()).unwrap_or("lut").chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).take(40).collect();
            let rel = format!("assets/luts/{stem}-{}.cube", &creativity_assets::sha256_hex(&b)[..10]);
            let path = project.resolve(&rel).map_err(|e| e.to_string())?;
            if !path.exists() {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::write(&path, &b).map_err(|e| e.to_string())?;
            }
            Ok((rel, lut))
        });
        let (rel, lut) = match read {
            Ok(r) => r,
            Err(e) => return self.toast(format!("No se pudo cargar la LUT: {e}"), true),
        };
        self.images.insert_lut(&rel, lut);
        self.g_op(|d, sel| {
            let id = sel.first().filter(|i| d.get(i).is_some_and(|n| matches!(n.class.as_str(), "Image" | "Adjust"))).ok_or("selecciona una imagen o un ajuste")?;
            Ok((vec![id.clone()], ops::set_many(id, "Cargar LUT", &[("Lut", Some(creativity_core::Value::String(rel.clone()))), ("LutAmount", None)])))
        });
    }

    /// Takes the selected layer's LUT away.
    pub fn g_clear_lut(&mut self) {
        self.g_op(|_, sel| {
            let id = sel.first().ok_or("selecciona una imagen o un ajuste")?;
            Ok((vec![id.clone()], ops::set_many(id, "Quitar LUT", &[("Lut", None), ("LutAmount", None)])))
        });
    }

    /// Takes the selected layer's photo development back to none.
    pub fn g_reset_develop(&mut self) {
        self.g_op(|_, sel| {
            let id = sel.first().ok_or("selecciona una imagen o un ajuste")?;
            let clear: Vec<(&str, Option<creativity_core::Value>)> = schema::DEVELOP.iter().map(|k| (*k, None)).collect();
            Ok((vec![id.clone()], ops::set_many(id, "Restablecer revelado", &clear)))
        });
    }

    /// Draws the selected shape's stroke with the library brush `id`.
    pub fn g_brush(&mut self, id: &str) {
        let Some(brush) = creativity_graphics::brush::by_id(id) else { return };
        self.g_op(|d, sel| ops::apply_brush(d, sel.first().ok_or("selecciona una forma")?, &brush).map(|(i, c)| (vec![i], c)));
    }

    /// Traces the selected image into shapes of `colors` colours, placed over it.
    pub fn g_trace(&mut self, colors: usize) {
        let images = self.images.clone();
        let project = self.open.as_ref().map(|o| o.s.project.clone());
        self.g_op(|d, sel| {
            let id = sel.first().ok_or("selecciona una imagen")?;
            let n = d.get(id).filter(|n| n.class == "Image").ok_or("selecciona una imagen")?;
            let rel = n.meta.local_image.clone().ok_or("la imagen no tiene archivo")?;
            let img = images.get(project.as_ref(), &rel).ok_or_else(|| format!("no se encuentra {rel}"))?;
            // Large photos are traced at most 1024 pixels across.
            let side = img.width().max(img.height());
            let img = if side > 1024 {
                let k = 1024.0 / side as f32;
                image::imageops::resize(&*img, ((img.width() as f32 * k).round() as u32).max(1), ((img.height() as f32 * k).round() as u32).max(1), image::imageops::FilterType::Triangle)
            } else {
                (*img).clone()
            };
            let traced = creativity_graphics::trace::trace(&img, &creativity_graphics::trace::TraceOptions { colors, ..Default::default() });
            ops::place_trace(d, id, (img.width(), img.height()), &traced).map(|(i, c)| (vec![i], c))
        });
    }

    pub fn g_text_on_curve(&mut self) {
        self.g_op(|d, sel| {
            let is_text = |i: &&NodeId| d.nodes[*i].class == "Text";
            let t = sel.iter().find(is_text).ok_or("selecciona un texto y una forma")?;
            let s = sel.iter().find(|i| !is_text(i)).ok_or("selecciona un texto y una forma")?;
            Ok((vec![t.clone()], ops::text_on_curve(d, t, s)?))
        });
    }

    /// Make the selected layer a mask of the ones above it, or stop.
    pub fn g_mask(&mut self) {
        self.g_op(|d, sel| {
            let id = sel.first().filter(|i| d.nodes[*i].class != "Adjust" && schema::is_layer(&d.nodes[*i].class)).ok_or("selecciona la capa que hará de máscara, debajo de las que recorta")?;
            let on = schema::flag(&d.nodes[id], "Mask");
            Ok((sel.to_vec(), ops::set(id, "Mask", Value::Bool(!on))))
        });
    }

    /// Nine-slice guides at thirds, or none.
    pub fn g_slice(&mut self) {
        let Some(b) = self.g().and_then(|g| g.board()) else {
            return;
        };
        self.g_op(|d, _| {
            let s = schema::vec2(&d.nodes[&b], "Size");
            let on = schema::vec2(&d.nodes[&b], "SliceMax").x > schema::vec2(&d.nodes[&b], "SliceMin").x;
            let m = (s.x.min(s.y) / 3.0).round() as f64;
            let (lo, hi) = if on { (Vec2::ZERO, Vec2::ZERO) } else { (Vec2::new(m, m), Vec2::new(s.x as f64 - m, s.y as f64 - m)) };
            Ok((vec![b.clone()], Command::Group { label: "Nueve segmentos".into(), commands: vec![ops::set(&b, "SliceMin", ops::vec(lo)), ops::set(&b, "SliceMax", ops::vec(hi))] }))
        });
    }

    /// Fill or erase the marked area.
    pub fn g_area(&mut self, erase: bool) {
        let Some((board, area)) = self.g().and_then(|g| g.area.clone()) else {
            self.toast("Marca antes un área con Marco o Lazo", true);
            return;
        };
        let n = self.brush_stroke(erase).prop("Filled", Value::Bool(true)).prop("Hardness", Value::Number(1.0));
        self.g_op(|d, sel| {
            let (layer, c) = ops::stroke(d, sel.first(), &board, &area, None, n);
            Ok((vec![layer], c))
        });
    }

    pub fn finish_pen(&mut self, closed: bool) {
        let Some(g) = self.g_mut() else { return };
        let pts = std::mem::take(&mut g.pen);
        let board = g.pen_board.take();
        if pts.len() < 2 {
            return;
        }
        let Some(board) = board else { return };
        let path = pen_path(&pts, closed);
        let mut n = self.new_layer("Path");
        if !closed {
            let c = n.properties.remove("Color").unwrap_or(Value::Color3(self.brush.color));
            n = n.prop("Fill", Value::enum_item("GfxFill", "None")).prop("StrokeColor", c).prop("Thickness", Value::Number(8.0));
        }
        self.g_op(|d, sel| {
            let at = sel.first().filter(|s| geom::artboard_of(d, s).as_ref() == Some(&board)).cloned().unwrap_or(board);
            ops::create_path(d, Some(&at), &path, n).map(|(i, c)| (vec![i], c))
        });
        if let Some(g) = self.g_mut() {
            g.tool = Tool::Select;
        }
    }

    pub fn add_state(&mut self, name: &str) {
        let Some(g) = self.g() else { return };
        match ops::add_state(&g.s.doc, name) {
            Ok(c) => {
                if let Some(g) = self.g_mut() {
                    g.state = None;
                }
                self.g_exec(c);
                if let Some(g) = self.g_mut() {
                    g.state = Some(name.trim().to_string());
                    g.fix();
                }
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    /// Show an output in an image of the interface.
    pub fn place_output(&mut self, id: &DocumentId, recipe: &NodeId, node: &NodeId) {
        let tokens = self.tokens();
        let (Some(o), Some(g)) = (&self.open, self.graphics.iter_mut().find(|g| g.id() == id)) else {
            return;
        };
        let Some(n) = o.s.doc.get(node) else { return };
        let built = derive::build(&g.s.doc, &tokens, &o.s.project, &self.images, Some(std::slice::from_ref(recipe)), &mut |_, _| Ok(()));
        let res = built.and_then(|mut d| {
            let d = d.pop().ok_or("la salida no existe")?;
            let cat = Catalog::open(&o.s.project)?;
            cat.register(&o.s.project, &d.rel_path)?;
            let mut trace = Vec::new();
            let c = derive::assign(n, &g.s.doc, &d, Some(&cat), &mut trace);
            derive::log(&o.s.project, &trace)?;
            Ok(c)
        });
        g.built();
        match res {
            Ok(c) => {
                self.library = None;
                self.exec_document(Command::Group { label: "Usar un gráfico".into(), commands: c });
            }
            Err(e) => self.toast(format!("No se pudo generar la salida: {e}"), true),
        }
    }

    /// Insert an ImageLabel that shows an output.
    pub fn insert_output(&mut self, id: &DocumentId, recipe: &NodeId) {
        let tokens = self.tokens();
        let Some(g) = self.graphics.iter().find(|g| g.id() == id) else {
            return;
        };
        let Some(o) = &self.open else { return };
        let size = derive::planned(&g.s.doc, &tokens, &o.s.project, &self.images, recipe).map_or((128, 128), |p| p.shown);
        self.insert_picture(size.0 as f64, size.1 as f64, |app, node| app.place_output(id, recipe, node));
    }

    /// Insert an ImageLabel with these proportions and fill it.
    pub fn insert_picture(&mut self, w: f64, h: f64, fill: impl FnOnce(&mut Self, &NodeId)) {
        self.show_graphic(None);
        self.insert("ImageLabel");
        let Some(node) = self.selected.clone().filter(|s| self.doc().is_some_and(|d| d.get(s).is_some_and(|n| n.class == "ImageLabel"))) else {
            return;
        };
        let k = (256.0 / w.max(h)).min(1.0);
        let dims = creativity_core::UDim2::from_offset((w * k) as i32, (h * k) as i32);
        let set = |p: &str, v: Value| Command::SetProperty { id: node.clone(), property: p.into(), value: Some(v) };
        self.exec_document(Command::Group { label: "Colocar".into(), commands: vec![set("Size", Value::UDim2(dims)), set("BackgroundTransparency", Value::Number(1.0))] });
        fill(self, &node);
    }

    /// Everything that comes from something else.
    pub fn update_all(&mut self) {
        let ids: Vec<DocumentId> = self.graphics.iter().map(|g| g.id().clone()).collect();
        self.update_uses(&ids);
    }

    /// Bring what shows these graphics up to date: volumes of the scenes,
    /// then images of the interface. One undoable change per document, with
    /// its trace.
    pub fn update_uses(&mut self, ids: &[DocumentId]) {
        let (mut changed, mut waiting, mut orphans) = (self.update_volumes(), Vec::new(), 0);
        let mut k = 0;
        while k < ids.len() + self.scenes.len() {
            let i = k;
            k += 1;
            let Some(o) = &self.open else { return };
            // ponytail: drawn here, on the UI thread; move to a job if big
            // graphics make the window wait.
            let (name, res) = match ids.get(i) {
                Some(id) => {
                    let Some(g) = self.graphics.iter_mut().find(|g| g.id() == id) else {
                        continue;
                    };
                    let r = derive::update(&o.s.doc, &g.s.doc, &o.s.project, &self.images);
                    g.built();
                    (g.s.doc.name.clone(), r)
                }
                None => {
                    let sp = &self.scenes[i - ids.len()];
                    (sp.s.doc.name.clone(), self.with_ctx(|c| creativity_scene::link::update_images(&o.s.doc, &sp.s.doc, c)))
                }
            };
            match res {
                Ok((u, _)) => {
                    waiting.extend(u.waiting.iter().map(|w| w.1.clone()));
                    orphans += u.orphans.len();
                    if let Some(c) = u.command {
                        let before = self.doc().map(|d| d.revision);
                        self.exec_document(c);
                        if self.doc().map(|d| d.revision) != before {
                            changed += u.trace.len();
                            if let Some(Err(e)) = self.open.as_ref().map(|o| derive::log(&o.s.project, &u.trace)) {
                                self.toast(format!("No se pudo escribir la traza: {e}"), true);
                            }
                        }
                    }
                }
                Err(e) => self.toast(format!("{name}: {e}"), true),
            }
        }
        self.library = None;
        waiting.sort();
        waiting.dedup();
        self.waiting = waiting;
        if changed > 0 {
            self.toast(format!("{changed} volúmenes e imágenes actualizados; queda registrado en journal/derivados.jsonl"), false);
        }
        if !self.waiting.is_empty() {
            self.toast("Hay imágenes publicadas que esperan a que subas el archivo nuevo (panel Gráficos)", false);
        }
        if orphans > 0 {
            self.toast(format!("{orphans} imágenes muestran una salida que ya no existe"), true);
        }
        if changed == 0 && self.waiting.is_empty() && orphans == 0 {
            self.toast("Todo está al día", false);
        }
    }

    /// Every output and atlas of the open graphic, as a cancellable job.
    pub fn export_graphic(&mut self) {
        let tokens = self.tokens();
        let Some(g) = self.g() else { return };
        let (doc, root, images) = (g.s.doc.clone(), g.s.project.root.clone(), self.images.clone());
        let id = self.jobs.spawn(format!("Exportar {}", doc.name), move |ctx| {
            let p = Project::open(&root).map_err(|e| e.to_string())?;
            let (dir, n) = derive::export_all(&doc, &tokens, &p, &images, &mut |f, m| ctx.progress(f, m))?;
            Ok(format!("{n} archivos en {}", dir.display()))
        });
        self.job_kinds.push((id, JobKind::Export));
    }

    pub fn show_graphics_panel(&mut self) {
        self.show_left(crate::app::LeftTab::Graphics);
    }

    pub fn g_undo(&mut self, redo: bool) {
        let Some(g) = self.g_mut() else { return };
        g.drag = None;
        let res = if redo { g.s.redo("ui") } else { g.s.undo("ui") };
        g.fix();
        match res {
            Ok(Some(l)) => {
                g.last_change = Instant::now();
                self.toast(format!("{}: {l}", if redo { "Rehecho" } else { "Deshecho" }), false);
            }
            Ok(None) => {}
            Err(e) => self.toast(format!("No se pudo {}: {e}", if redo { "rehacer" } else { "deshacer" }), true),
        }
    }

    pub fn g_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::Key;
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let down = |k: Key| ctx.input(|i| i.key_pressed(k));
        if cmd {
            if down(Key::G) {
                if shift {
                    self.g_ungroup();
                } else {
                    self.g_group();
                }
            }
            if down(Key::OpenBracket) || down(Key::CloseBracket) {
                self.g_order(down(Key::CloseBracket));
            }
            if down(Key::A) {
                if let Some(g) = self.g_mut() {
                    if let Some(b) = g.board() {
                        g.sel = g.s.doc.nodes[&b].children.iter().filter(|c| schema::is_layer(&g.s.doc.nodes[*c].class)).cloned().collect();
                    }
                }
            }
            return;
        }
        let tool = crate::gcanvas::TOOLS.iter().find(|t| down(t.3));
        if let Some(t) = tool {
            self.set_tool(t.0);
        }
        if down(Key::Enter) {
            self.finish_pen(false);
        }
        if down(Key::Backspace) {
            if let Some(g) = self.g_mut() {
                g.pen.pop();
            }
        }
        if down(Key::Escape) && self.palette.is_none() {
            if let Some(g) = self.g_mut() {
                if !g.pen.is_empty() {
                    self.finish_pen(false);
                } else if g.area.take().is_none() {
                    if g.tool != Tool::Select {
                        g.tool = Tool::Select;
                    } else {
                        g.sel.clear();
                    }
                }
            }
        }
        if down(Key::F) {
            self.fit();
        }
        let step = if shift { 10.0 } else { 1.0 };
        let ax = |n: Key, p: Key| step * (down(p) as i32 - down(n) as i32) as f64;
        let d = Vec2::new(ax(Key::ArrowLeft, Key::ArrowRight), ax(Key::ArrowUp, Key::ArrowDown));
        if d != Vec2::ZERO && ctx.memory(|m| m.focused().is_none()) && self.palette.is_none() {
            let tokens = self.tokens();
            let Some(g) = self.g() else { return };
            let view = g.view(&tokens);
            let ids = movable(&view, &g.sel);
            let key = format!("nudge:{ids:?}");
            let c = Command::Group { label: "Mover".into(), commands: ops::translate(&view, &ids, d, 1.0) };
            self.g_exec_coalesced(c, Some(&key));
        }
    }

    pub fn set_tool(&mut self, t: Tool) {
        if let Some(g) = self.g_mut() {
            if t != Tool::Pen && !g.pen.is_empty() {
                self.finish_pen(false);
            }
        }
        if let Some(g) = self.g_mut() {
            g.tool = t;
            g.point = None;
            g.drag = None;
        }
    }
}

/// Selected layers that can be dragged.
pub fn movable(doc: &Document, sel: &[NodeId]) -> Vec<NodeId> {
    ops::top_level(doc, sel).into_iter().filter(|i| schema::is_layer(&doc.nodes[i].class) && doc.nodes[i].class != "Adjust" && !doc.nodes[i].meta.locked).collect()
}

/// Path of the pen's points.
pub fn pen_path(pts: &[(Point, Vec2)], closed: bool) -> BezPath {
    let mut p = BezPath::new();
    let Some(first) = pts.first() else { return p };
    p.move_to(first.0);
    let mut seg = |a: &(Point, Vec2), b: &(Point, Vec2)| {
        if a.1 == Vec2::ZERO && b.1 == Vec2::ZERO {
            p.line_to(b.0);
        } else {
            p.curve_to(a.0 + a.1, b.0 - b.1, b.0);
        }
    };
    for w in pts.windows(2) {
        seg(&w[0], &w[1]);
    }
    if closed {
        let last = &pts[pts.len() - 1];
        if first.1 != Vec2::ZERO || last.1 != Vec2::ZERO {
            seg(last, first);
        }
        p.close_path();
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pen_points_make_lines_and_curves() {
        let pts = [(Point::new(0.0, 0.0), Vec2::ZERO), (Point::new(10.0, 0.0), Vec2::ZERO), (Point::new(10.0, 10.0), Vec2::new(-3.0, 0.0))];
        assert_eq!(pen_path(&pts, false).segments().count(), 2);
        let closed = pen_path(&pts, true);
        assert_eq!(closed.segments().count(), 3);
        assert!(closed.elements().iter().any(|e| matches!(e, creativity_graphics::kurbo::PathEl::CurveTo(..))));
        assert!(pen_path(&[], true).is_empty());
    }
}
