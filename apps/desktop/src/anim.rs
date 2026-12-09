//! Open animation documents: their state in the window and what can be done
//! with them. The viewport is in `acanvas`, the time in `atime`, the panels in
//! `apanel`.

use crate::app::App;
use crate::scene::{Orbit, Space, Tool};
use creativity_animation::clip::{self, Bound, Clip, Kind, Track};
use creativity_animation::diagnose::Found;
use creativity_animation::export::{self, Baked};
use creativity_animation::mix;
use creativity_animation::ops::{self, Copied, Mirror};
use creativity_animation::studio::{self, Comparison};
use creativity_animation::template;
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema;
use creativity_scene::rig;
use creativity_scene::scene::world;
use creativity_scene::xf::{Vec3, Xf};
use creativity_session::{EditSession, Recovery};
use creativity_sync::protocol::{AnimationOp, AnimationResult, RigReport};
use std::collections::HashSet;
use std::time::{Duration, Instant};

/// What is animated: a joint, the model or an actor's, the camera, a prop or
/// the goal of a constraint.
pub type Who = (Kind, NodeId);

pub const TOOLS: [(Tool, &str, &str, &str); 3] = [(Tool::Select, "select", "Seleccionar", "Ctrl+1"), (Tool::Move, "move", "Mover", "Ctrl+2"), (Tool::Rotate, "rotate", "Girar", "Ctrl+4")];

pub struct Anim {
    pub s: EditSession,
    pub recovery: Option<Recovery>,
    pub last_change: Instant,
    pub open: bool,
    /// Keys, markers, poses and references.
    pub sel: Vec<NodeId>,
    /// Picked in the viewport; the last one has the handles.
    pub who: Vec<Who>,
    /// Layer the keys of joints go to; none is the clip itself.
    pub layer: Option<NodeId>,
    pub frame: f64,
    pub playing: bool,
    pub tool: Tool,
    pub local: bool,
    pub orbit: Orbit,
    pub fit: bool,
    pub area: egui::Rect,
    /// Looking through the animated camera.
    pub through: bool,
    pub ghosts: bool,
    pub trails: bool,
    pub curves: bool,
    /// Channels shown as curves: position and rotation.
    pub channels: [bool; 6],
    /// Frames visible in the timeline.
    pub span: (f64, f64),
    pub scroll: f32,
    /// Where the timeline is in the window.
    pub time_area: egui::Rect,
    pub drag: Option<crate::acanvas::Drag>,
    pub sheet: Option<crate::atime::Drag>,
    pub cache: Option<(crate::acanvas::Key, egui::TextureHandle)>,
    pub slow: bool,
    /// Pose on a clone in Studio, following the playhead.
    pub live: bool,
    live_sent: Option<(u64, u64, f64)>,
    live_next: Instant,
    /// Jobs Studio is working on, and whether they compare.
    pub jobs: Vec<(u64, bool)>,
    /// Results, for the revision they belong to.
    pub compared: Option<(u64, Comparison)>,
    pub baked: Option<(u64, Vec<Baked>)>,
    pub found: Option<(u64, Vec<Found>)>,
}

#[derive(Default)]
pub struct Inputs {
    pub remove: Option<DocumentId>,
    pub pose: String,
    pub marker: String,
    pub layer: String,
    /// Bring the diagnosis into view.
    pub show_found: bool,
    pub cue: (String, String),
    /// Frames a lock lasts.
    pub lock: Option<f64>,
    pub published: String,
    pub factor: Option<f64>,
    pub copied: Option<Copied>,
    /// Rigs sent from Studio, waiting to be imported.
    pub rigs: Vec<RigReport>,
}

impl Anim {
    fn new(s: EditSession, recovery: Option<Recovery>) -> Self {
        let length = clip::root(&s.doc).map_or(30.0, |c| schema::num(c, "Length"));
        Self {
            s,
            recovery,
            last_change: Instant::now(),
            open: false,
            sel: Vec::new(),
            who: Vec::new(),
            layer: None,
            frame: 0.0,
            playing: false,
            tool: Tool::Rotate,
            local: true,
            orbit: Orbit { yaw: std::f32::consts::PI + 0.5, pitch: -0.2, ..Orbit::default() },
            fit: true,
            area: egui::Rect::NOTHING,
            through: false,
            ghosts: false,
            trails: false,
            curves: false,
            channels: [false, false, false, true, true, true],
            span: (-0.04 * length, 1.04 * length),
            scroll: 0.0,
            time_area: egui::Rect::NOTHING,
            drag: None,
            sheet: None,
            cache: None,
            slow: false,
            live: false,
            live_sent: None,
            live_next: Instant::now(),
            jobs: Vec::new(),
            compared: None,
            baked: None,
            found: None,
        }
    }

    pub fn id(&self) -> &DocumentId {
        &self.s.doc.document_id
    }

    pub fn fix(&mut self) {
        let d = &self.s.doc;
        self.sel.retain(|i| d.contains(i));
        self.who.retain(|w| w.0 != Kind::Goal || d.contains(&w.1));
        self.layer = self.layer.take().filter(|l| d.contains(l));
        if let Ok(c) = Clip::read(d) {
            self.frame = self.frame.clamp(0.0, c.length);
        }
    }

    pub fn active(&self) -> Option<&Who> {
        self.who.last()
    }

    /// Keys of the selection.
    pub fn keys(&self) -> Vec<NodeId> {
        self.sel.iter().filter(|i| self.s.doc.get(i).is_some_and(|n| n.class == "Key")).cloned().collect()
    }
}

fn with<'a>(scenes: &'a [Space], anims: &[Anim], doc: &Document, open: fn(&Document, &'a Document, &[&Document]) -> Result<Bound<'a>, String>) -> Result<Bound<'a>, String> {
    let c = Clip::read(doc)?;
    let s = scenes.iter().find(|s| s.id().to_string() == c.scene).ok_or("la escena del clip ya no está en el proyecto")?;
    open(doc, &s.s.doc, &anims.iter().map(|a| &a.s.doc).collect::<Vec<_>>())
}

/// The clip with its rig, as long as it still has one, and the clips it uses.
pub fn bound<'a>(scenes: &'a [Space], anims: &[Anim], doc: &Document) -> Result<Bound<'a>, String> {
    with(scenes, anims, doc, Bound::open)
}

pub fn strict<'a>(scenes: &'a [Space], anims: &[Anim], doc: &Document) -> Result<Bound<'a>, String> {
    with(scenes, anims, doc, Bound::strict)
}

/// The track with the keys of something, in the layer being edited.
pub fn track<'c>(c: &'c Clip, layer: Option<&NodeId>, (kind, id): &Who) -> Option<&'c Track> {
    match c.actors.iter().find(|a| *kind == Kind::Model && &a.rig == id) {
        Some(a) => a.path.as_ref(),
        None => c.track_in(layer, *kind, id),
    }
}

/// Value at a frame of something animated, the place it is relative to, and
/// its name: world = place × value.
pub fn value(b: &Bound, (kind, id): &Who, frame: f64) -> Option<(Xf, Xf, String)> {
    let at = b.clip.track(*kind, id).and_then(|t| t.at(frame)).map(|v| v.0);
    Some(match kind {
        Kind::Joint => {
            let j = b.rig.joints.iter().find(|j| &j.id == id)?;
            (b.pivot(id, frame)?, b.transforms(frame).get(id).copied().unwrap_or(Xf::ID), b.part_name(j))
        }
        Kind::Model if *id != b.clip.rig => {
            let a = b.clip.actors.iter().find(|a| &a.rig == id)?;
            let x = a.path.as_ref().and_then(|t| t.at(frame)).map_or(Xf::ID, |v| v.0);
            (world(b.scene, &b.cast.get(&a.id)?.root), x, a.name.clone())
        }
        Kind::Goal => {
            let c = b.clip.constraints.iter().find(|c| &c.id == id && (c.goal.is_some() || c.follows.is_some()))?;
            (b.goal_base(c, frame, &b.pose(frame)), at.unwrap_or(Xf::ID), c.name.clone())
        }
        Kind::Model => (b.root_at_rest(), b.clip.displacement(frame), b.scene.get(&b.clip.rig)?.name.clone()),
        Kind::Camera => (Xf::ID, at?, "Cámara".into()),
        Kind::Prop => {
            let n = b.scene.get(id)?;
            let place = n.parent.as_ref().map_or(Xf::ID, |p| world(&b.scene_at(frame), p));
            (place, at.unwrap_or(schema::cframe(n, "CFrame").into()), n.name.clone())
        }
    })
}

/// What a click on a part of the scene picks.
pub fn who_of(b: &Bound, part: &NodeId) -> Who {
    if let Some(j) = b.rig.joints.iter().find(|j| &j.part1 == part) {
        return (Kind::Joint, j.id.clone());
    }
    let top = creativity_scene::scene::top(b.scene, part);
    if top == b.clip.rig || creativity_scene::scene::ancestors(b.scene, part).contains(&b.clip.rig) {
        return (Kind::Model, b.clip.rig.clone());
    }
    match b.clip.actors.iter().find(|a| a.rig == top || creativity_scene::scene::ancestors(b.scene, part).contains(&a.rig)) {
        Some(a) => (Kind::Model, a.rig.clone()),
        None => (Kind::Prop, top),
    }
}

/// Models of the project that can be animated.
pub fn rigs(scenes: &[Space]) -> Vec<(DocumentId, NodeId, String)> {
    let models = |s: &Space| -> Vec<(NodeId, String)> { s.s.doc.nodes.values().filter(|n| n.class == "Model").map(|n| (n.id.clone(), n.name.clone())).collect() };
    scenes.iter().flat_map(|s| models(s).into_iter().filter(|(i, _)| rig::read(&s.s.doc, i).is_ok_and(|r| !r.joints.is_empty())).map(|(i, n)| (s.id().clone(), i, format!("{n} ({})", s.s.doc.name)))).collect()
}

impl App {
    /// The animation being shown.
    pub fn an(&self) -> Option<&Anim> {
        self.active.as_ref().and_then(|a| self.anims.iter().find(|x| x.id() == a))
    }

    pub fn an_mut(&mut self) -> Option<&mut Anim> {
        let a = self.active.clone()?;
        self.anims.iter_mut().find(|x| *x.id() == a)
    }

    pub fn load_anims(&mut self) {
        self.anims.clear();
        self.ainputs = Inputs::default();
        let Some(o) = &self.open else { return };
        let ids: Vec<DocumentId> = o.s.project.animations().map(|d| d.document_id.clone()).collect();
        let mut errors = Vec::new();
        for id in ids {
            match o.s.open_document(&id) {
                Ok((s, r)) => self.anims.push(Anim::new(s, r)),
                Err(e) => errors.push(format!("No se pudo abrir una animación: {e}")),
            }
        }
        for e in errors {
            self.toast(e, true);
        }
    }

    pub fn show_anims_panel(&mut self) {
        self.show_left(crate::app::LeftTab::Anims);
    }

    pub fn new_anim(&mut self, scene: &DocumentId, model: &NodeId) {
        let Some(o) = &mut self.open else { return };
        if o.s.read_only() {
            return self.toast("El proyecto está abierto en otra ventana de Creativity (solo lectura)", true);
        }
        let taken: HashSet<String> = o.s.project.animations().map(|g| g.name.clone()).collect();
        let name = (1..).map(|k| if k == 1 { "Animación".to_string() } else { format!("Animación {k}") }).find(|n| !taken.contains(n)).unwrap();
        let made = match self.scenes.iter().find(|s| s.id() == scene) {
            Some(sp) => ops::new_clip(&sp.s.doc, model, &name, 30.0, 2.0),
            None => Err("esa escena ya no está en el proyecto".into()),
        };
        self.a_adopt(made);
    }

    /// Put a new clip in the project and show it.
    pub fn a_adopt(&mut self, made: Result<Document, String>) -> bool {
        let Some(o) = &mut self.open else {
            return false;
        };
        match made.and_then(|d| o.s.project.add_document(&d).and_then(|_| o.s.open_document(&d.document_id)).map(|r| (d.document_id, r)).map_err(|e| e.to_string())) {
            Ok((id, (s, r))) => {
                self.anims.push(Anim::new(s, r));
                self.show_graphic(Some(id));
                self.show_anims_panel();
                true
            }
            Err(e) => {
                self.toast(format!("No se pudo crear la animación: {e}"), true);
                false
            }
        }
    }

    /// Scene that receives rigs: the one being shown, the clip's, the first
    /// or a new one.
    fn rig_scene(&mut self) -> Option<DocumentId> {
        let of_clip = self.an().and_then(|a| Clip::read(&a.s.doc).ok()).map(|c| c.scene);
        let found = self.sp().or_else(|| self.scenes.iter().find(|s| Some(s.id().to_string()) == of_clip)).or(self.scenes.first()).map(|s| s.id().clone());
        if found.is_none() {
            self.new_scene("Escena");
        }
        found.or_else(|| self.scenes.first().map(|s| s.id().clone()))
    }

    /// A template rig in a scene, and a clip over it.
    pub fn new_anim_template(&mut self, name: &str) {
        let Some(scene) = self.rig_scene() else {
            return;
        };
        match template::rig(name) {
            Ok((model, c)) => {
                if self.s_exec_on(&scene, c, None) {
                    self.new_anim(&scene, &model);
                }
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    /// Bring a rig sent from Studio into a scene.
    pub fn import_rig(&mut self, i: usize) {
        if i >= self.ainputs.rigs.len() {
            return;
        }
        let Some(scene) = self.rig_scene() else {
            return;
        };
        let r = self.ainputs.rigs.remove(i);
        let sp = self.scenes.iter().find(|s| s.id() == &scene).unwrap();
        match studio::import(&sp.s.doc, &r) {
            Ok(m) => {
                if self.s_exec_on(&scene, m.command, None) {
                    let name = self.scenes.iter().find(|s| s.id() == &scene).map(|s| s.s.doc.name.clone()).unwrap_or_default();
                    self.toast(format!("Rig «{}» importado en «{name}»", r.model), false);
                    for n in m.notes {
                        self.toast(n, false);
                    }
                    if self.rigs_unused(&scene, &m.model) {
                        self.new_anim(&scene, &m.model);
                    }
                }
            }
            Err(e) => self.toast(format!("No se pudo importar el rig: {e}"), true),
        }
    }

    fn rigs_unused(&self, scene: &DocumentId, model: &NodeId) -> bool {
        !self.anims.iter().filter_map(|a| Clip::read(&a.s.doc).ok()).any(|c| c.scene == scene.to_string() && &c.rig == model)
    }

    // ---- editing ----------------------------------------------------------

    pub fn a_exec(&mut self, cmd: Command) {
        self.a_exec_coalesced(cmd, None);
    }

    /// Returns whether the clip changed.
    pub fn a_exec_coalesced(&mut self, cmd: Command, key: Option<&str>) -> bool {
        let Some(a) = self.an_mut() else { return false };
        if a.recovery.is_some() || matches!(&cmd, Command::Group { commands, .. } if commands.is_empty()) {
            return false;
        }
        let res = clip::accept(&a.s.doc, &cmd).and_then(|_| a.s.execute(cmd, key, "ui").map_err(|e| e.to_string()));
        a.fix();
        match res {
            Ok(()) => {
                a.last_change = Instant::now();
                true
            }
            Err(e) => {
                let m = format!("No se pudo aplicar: {e}");
                // A value dragged over a forbidden one says it once.
                if self.log.back().is_none_or(|l| l.0 != m) {
                    self.toast(m, true);
                }
                false
            }
        }
    }

    /// Run an operation that needs the rig, and report why it was refused.
    pub fn a_op(&mut self, key: Option<&str>, op: impl FnOnce(&Document, &Bound, &Anim) -> Result<Command, String>) -> bool {
        let Some(a) = self.an() else { return false };
        let res = bound(&self.scenes, &self.anims, &a.s.doc).and_then(|b| op(&a.s.doc, &b, a));
        self.a_result(res, key)
    }

    pub fn a_result(&mut self, res: Result<Command, String>, key: Option<&str>) -> bool {
        match res {
            Ok(c) => self.a_exec_coalesced(c, key),
            Err(e) => {
                self.toast(crate::design::upper(&e), true);
                false
            }
        }
    }

    /// Run an operation on the clip alone.
    pub fn a_edit(&mut self, op: impl FnOnce(&Document, &Anim) -> Result<Command, String>) -> bool {
        let Some(a) = self.an() else { return false };
        let res = op(&a.s.doc, a);
        self.a_result(res, None)
    }

    pub fn a_undo(&mut self, redo: bool) {
        let Some(a) = self.an_mut() else { return };
        (a.drag, a.sheet) = (None, None);
        let res = if redo { a.s.redo("ui") } else { a.s.undo("ui") };
        a.fix();
        match res {
            Ok(Some(l)) => {
                a.last_change = Instant::now();
                self.toast(format!("{}: {l}", if redo { "Rehecho" } else { "Deshecho" }), false);
            }
            Ok(None) => {}
            Err(e) => self.toast(format!("No se pudo {}: {e}", if redo { "rehacer" } else { "deshacer" }), true),
        }
    }

    /// Key of one thing at the playhead.
    pub fn a_set(&mut self, who: &Who, x: Xf, key: Option<&str>) -> bool {
        let who = who.clone();
        self.a_op(key, |d, b, a| {
            let name = value(b, &who, a.frame).map_or("Cámara".into(), |v| v.2);
            key_of(d, b, a, &who, &name, x)
        })
    }

    /// Keys of what is picked, or of every joint, as it looks now.
    pub fn a_key(&mut self) {
        self.a_op(None, |d, b, a| {
            if a.who.is_empty() {
                return mix::set_layered(d, b, a.layer.as_ref(), "Clave de la pose", a.frame, &ops::full_pose(b, a.frame));
            }
            let mut after = d.clone();
            let mut out = Vec::new();
            for w in &a.who {
                let Some((_, x, name)) = value(b, w, a.frame) else {
                    continue;
                };
                let c = key_of(&after, b, a, w, &name, x)?;
                c.clone().apply(&mut after).map_err(|e| e.to_string())?;
                out.push(c);
            }
            Ok(ops::group("Insertar claves", out))
        });
    }

    /// Camera key from the view.
    pub fn a_camera(&mut self) {
        let Some(a) = self.an() else { return };
        let cam = a.orbit.camera();
        self.a_op(None, |d, _, a| ops::set_key(d, Kind::Camera, &NodeId::from_raw(""), "Cámara", a.frame, Xf::new(cam.at.p, cam.at.q), Some(cam.fov as f64)));
    }

    pub fn a_delete(&mut self) {
        let Some(a) = self.an() else { return };
        if !a.sel.is_empty() {
            self.a_exec(ops::delete(&a.s.doc, &a.sel));
        }
    }

    pub fn a_copy(&mut self) -> Option<String> {
        let a = self.an()?;
        match ops::copy(&a.s.doc, &a.sel) {
            Ok(c) => {
                let text = serde_json::to_string(&c).ok();
                self.ainputs.copied = Some(c);
                text
            }
            Err(e) => {
                self.toast(crate::design::upper(&e), true);
                None
            }
        }
    }

    pub fn a_paste(&mut self, text: Option<&str>, mirrored: bool) {
        let Some(c) = text.and_then(|t| serde_json::from_str(t).ok()).or(self.ainputs.copied.clone()) else {
            return self.toast("No hay claves copiadas", true);
        };
        let mut new = Vec::new();
        let done = self.a_op(None, |d, b, a| {
            let m = Mirror::new(b.scene, &b.rig);
            let (ids, c) = ops::paste(d, &c, a.frame, mirrored.then_some(&m))?;
            new = ids;
            Ok(c)
        });
        if let (true, Some(a)) = (done, self.an_mut()) {
            a.sel = new;
            a.fix();
        }
    }

    /// Duplicate the selected keys at the playhead.
    pub fn a_duplicate(&mut self) {
        let Some(a) = self.an() else { return };
        if let Ok(c) = ops::copy(&a.s.doc, &a.sel) {
            let keep = self.ainputs.copied.replace(c);
            self.a_paste(None, false);
            self.ainputs.copied = keep;
        }
    }

    pub fn a_marker(&mut self) {
        let name = std::mem::take(&mut self.ainputs.marker);
        let name = if name.trim().is_empty() { "Evento".to_string() } else { name };
        let mut id = None;
        if self.a_edit(|d, a| {
            let (i, c) = ops::add_marker(d, a.frame, &name, "")?;
            id = Some(i);
            Ok(c)
        }) {
            self.an_mut().unwrap().sel = id.into_iter().collect();
        }
    }

    pub fn a_save_pose(&mut self) {
        let name = std::mem::take(&mut self.ainputs.pose);
        self.a_op(None, |d, b, a| {
            let only: Vec<NodeId> = a.who.iter().filter(|w| w.0 == Kind::Joint).map(|w| w.1.clone()).collect();
            ops::save_pose(d, b, a.frame, &name, &only).map(|r| r.1)
        });
    }

    pub fn a_apply_pose(&mut self, pose: &NodeId, mirrored: bool) {
        self.a_op(None, |d, b, a| ops::apply_pose(d, b, a.layer.as_ref(), pose, a.frame, mirrored));
    }

    /// Picture to animate against.
    pub fn a_reference(&mut self, rel: &str) {
        let name = std::path::Path::new(rel).file_stem().and_then(|s| s.to_str()).unwrap_or("Referencia").to_string();
        self.a_edit(|d, _| {
            let mut n = Node::new("Reference", &name);
            n.meta.local_image = Some(rel.to_string());
            Ok(Command::CreateNode { node: n, parent: Some(clip::root(d).ok_or("el documento no tiene clip")?.id.clone()), index: None })
        });
    }

    pub fn a_step_key(&mut self, forward: bool) {
        let Some(a) = self.an_mut() else { return };
        let Ok(c) = Clip::read(&a.s.doc) else { return };
        let k = c.key_frames();
        let to = if forward { k.iter().copied().find(|f| *f > a.frame + clip::SAME) } else { k.iter().copied().rfind(|f| *f < a.frame - clip::SAME) };
        if let Some(f) = to {
            a.playing = false;
            a.frame = f;
        }
    }

    pub fn a_play(&mut self) {
        let Some(a) = self.an_mut() else { return };
        let Ok(c) = Clip::read(&a.s.doc) else { return };
        a.playing = !a.playing;
        if a.playing && a.frame >= c.length - 1e-6 {
            a.frame = 0.0;
        }
        if !a.playing {
            a.frame = a.frame.round().min(c.length);
        }
    }

    pub fn a_tick(&mut self, ctx: &egui::Context) {
        let Some(a) = self.an_mut().filter(|a| a.playing) else {
            return;
        };
        let Ok(c) = Clip::read(&a.s.doc) else { return };
        let next = a.frame + ctx.input(|i| i.stable_dt).min(0.1) as f64 * c.fps;
        a.frame = c.wrap(next);
        if next >= c.length && !c.looped {
            a.playing = false;
        }
        ctx.request_repaint();
    }

    pub fn a_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key};
        if ctx.input(|i| i.pointer.secondary_down()) {
            return;
        }
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let down = |k: Key| ctx.input(|i| i.key_pressed(k));
        let (copy, paste) = ctx.input(|i| {
            let copy = i.events.iter().any(|e| matches!(e, Event::Copy));
            (copy, i.events.iter().find_map(|e| if let Event::Paste(t) = e { Some(t.clone()) } else { None }))
        });
        if copy {
            if let Some(t) = self.a_copy() {
                ctx.copy_text(t);
            }
        }
        if let Some(t) = paste {
            self.a_paste(Some(&t), shift);
        }
        if cmd {
            for (k, t) in [(Key::Num1, Tool::Select), (Key::Num2, Tool::Move), (Key::Num4, Tool::Rotate)] {
                if down(k) {
                    self.an_mut().unwrap().tool = t;
                }
            }
            if down(Key::L) {
                let a = self.an_mut().unwrap();
                a.local = !a.local;
            }
            if down(Key::A) {
                let a = self.an_mut().unwrap();
                a.sel = a.s.doc.nodes.values().filter(|n| n.class == "Key").map(|n| n.id.clone()).collect();
            }
            return;
        }
        if down(Key::F) {
            self.an_mut().unwrap().fit = true;
        }
        if down(Key::K) {
            self.a_key();
        }
        if down(Key::M) {
            self.a_marker();
        }
        if down(Key::Comma) {
            self.a_step_key(false);
        }
        if down(Key::Period) {
            self.a_step_key(true);
        }
        if down(Key::Escape) && self.palette.is_none() {
            let a = self.an_mut().unwrap();
            if a.sheet.take().is_some() {
            } else if a.drag.take().is_some() {
                let _ = a.s.undo("ui");
                a.fix();
            } else if !a.sel.is_empty() {
                a.sel.clear();
            } else {
                a.who.clear();
                a.through = false;
            }
        }
        // Keys a focused widget also uses.
        if ctx.memory(|m| m.focused().is_some()) || self.palette.is_some() {
            return;
        }
        if down(Key::Space) {
            self.a_play();
        }
        let step = down(Key::ArrowRight) as i32 - down(Key::ArrowLeft) as i32;
        let a = self.an_mut().unwrap();
        let length = Clip::read(&a.s.doc).map_or(0.0, |c| c.length);
        let to = match () {
            _ if step != 0 => Some((a.frame + step as f64 * if shift { 10.0 } else { 1.0 }).round()),
            _ if down(Key::Home) => Some(0.0),
            _ if down(Key::End) => Some(length),
            _ => None,
        };
        if let Some(f) = to {
            a.playing = false;
            a.frame = f.clamp(0.0, length);
        }
    }

    // ---- delivery -----------------------------------------------------------

    /// What exporting the clip gives, with its differences.
    pub fn a_bake(&mut self) -> Option<Vec<Baked>> {
        let a = self.an()?;
        match strict(&self.scenes, &self.anims, &a.s.doc).and_then(|b| export::bake_all(&a.s.doc, &b)) {
            Ok(b) => {
                let off: usize = b.iter().map(|k| k.out_of_tolerance().len()).sum();
                if off > 0 {
                    self.toast(format!("{off} uniones se desvían más de lo tolerado al exportar. Mira el panel Animaciones."), true);
                }
                let a = self.an_mut().unwrap();
                a.baked = Some((a.s.doc.revision, b.clone()));
                Some(b)
            }
            Err(e) => {
                self.toast(format!("No se puede exportar: {e}"), true);
                None
            }
        }
    }

    pub fn a_export(&mut self) {
        let Some(a) = self.an() else { return };
        let res = strict(&self.scenes, &self.anims, &a.s.doc).and_then(|b| export::save(&a.s.project, &a.s.doc, &b));
        match res {
            Ok((b, files)) => {
                let rev = a.s.doc.revision;
                self.an_mut().unwrap().baked = Some((rev, b));
                for f in files {
                    self.toast(format!("Guardado en {}", f.display()), false);
                }
            }
            Err(e) => self.toast(format!("No se puede exportar: {e}"), true),
        }
    }

    fn a_send(&mut self, op: AnimationOp) -> Option<u64> {
        let a = self.an()?;
        let bridge = self.open.as_ref().and_then(|o| o.bridge.clone()).ok_or("no hay conexión con Studio".to_string());
        let res = bound(&self.scenes, &self.anims, &a.s.doc).and_then(|b| bridge?.animate(studio::rig_spec(&b), op));
        match res {
            Ok(id) => Some(id),
            Err(e) => {
                self.toast(crate::design::upper(&e), true);
                None
            }
        }
    }

    /// Evaluate the clip with Studio's own Animator and compare.
    pub fn a_compare(&mut self) {
        let Some(b) = self.a_bake().and_then(|v| v.into_iter().next()) else {
            return;
        };
        let Some(times) = self.an().and_then(|a| bound(&self.scenes, &self.anims, &a.s.doc).ok()).map(|b| studio::instants(&b)) else {
            return;
        };
        self.a_live(false);
        if let Some(id) = self.a_send(AnimationOp::Compare { sequence: b.sequence, times }) {
            let a = self.an_mut().unwrap();
            (a.jobs, a.compared) = (vec![(id, true)], None);
            self.toast("Studio está midiendo el clip en diez instantes", false);
        }
    }

    /// Send the editable sequences, one per rig. Publishing them stays in
    /// Studio's hands.
    pub fn a_install(&mut self) {
        let Some(all) = self.a_bake() else { return };
        let Some(bridge) = self.open.as_ref().and_then(|o| o.bridge.clone()) else {
            return self.toast("No hay conexión con Studio", true);
        };
        for k in all {
            match bridge.animate(k.rig, AnimationOp::Install { sequence: k.sequence }) {
                Ok(id) => self.an_mut().unwrap().jobs.push((id, false)),
                Err(e) => return self.toast(crate::design::upper(&e), true),
            }
        }
    }

    pub fn a_live(&mut self, on: bool) {
        let Some(a) = self.an_mut() else { return };
        if a.live == on {
            return;
        }
        (a.live, a.live_sent) = (on, None);
        if !on {
            self.a_send(AnimationOp::Clear);
        }
    }

    /// Follow the playhead on Studio's clone, and take what Studio answered.
    pub fn poll_animation(&mut self) {
        let Some(bridge) = self.open.as_ref().and_then(|o| o.bridge.clone()) else {
            return;
        };
        for r in bridge.take_rigs() {
            self.toast(format!("Studio envió el rig «{}». Impórtalo en el panel Animaciones.", r.model), false);
            self.ainputs.rigs.retain(|x| x.model != r.model);
            self.ainputs.rigs.push(r);
        }
        for r in bridge.take_results() {
            self.animation_result(r);
        }
        let Some(i) = self.an().filter(|a| a.live && Instant::now() >= a.live_next).and_then(|a| self.anims.iter().position(|x| x.id() == a.id())) else {
            return;
        };
        let a = &self.anims[i];
        let Ok(b) = bound(&self.scenes, &self.anims, &a.s.doc) else {
            return;
        };
        let mark = (a.s.doc.revision, b.scene.revision, a.frame);
        if a.live_sent == Some(mark) {
            return;
        }
        let sent = bridge.animate(studio::rig_spec(&b), AnimationOp::Pose { transforms: studio::transforms(&b, a.frame) });
        let a = &mut self.anims[i];
        a.live_sent = Some(mark);
        a.live_next = Instant::now() + Duration::from_millis(80);
        if let Err(e) = sent {
            a.live = false;
            self.toast(format!("Vista previa detenida: {e}"), true);
        }
    }

    fn animation_result(&mut self, r: AnimationResult) {
        let Some(i) = self.anims.iter().position(|a| a.jobs.iter().any(|j| j.0 == r.id)) else {
            if !r.ok {
                self.anims.iter_mut().for_each(|a| a.live = false);
                self.toast(format!("Studio no pudo mostrar la pose: {}", r.message), true);
            }
            return;
        };
        let jobs = &mut self.anims[i].jobs;
        let compares = jobs.remove(jobs.iter().position(|j| j.0 == r.id).unwrap()).1;
        if !compares {
            let m = if r.ok {
                if r.message.is_empty() {
                    "Secuencia creada en Studio".into()
                } else {
                    r.message.clone()
                }
            } else {
                format!("Studio no pudo crear la secuencia: {}", r.message)
            };
            return self.toast(m, !r.ok);
        }
        let a = &self.anims[i];
        let res = strict(&self.scenes, &self.anims, &a.s.doc).and_then(|b| studio::compare(&b, &r));
        match res {
            Ok(c) => {
                self.toast(format!("Comparado con Studio: {}", c.summary()), !c.ok());
                let a = &mut self.anims[i];
                a.compared = Some((a.s.doc.revision, c));
            }
            Err(e) => self.toast(format!("No se pudo comparar: {e}"), true),
        }
    }

    /// Accept the rig as it is now.
    pub fn a_relink(&mut self, scene: &DocumentId, model: &NodeId) {
        let Some(a) = self.an() else { return };
        let Some(sp) = self.scenes.iter().find(|s| s.id() == scene) else {
            return;
        };
        match ops::relink(&a.s.doc, &sp.s.doc, model) {
            Ok(r) => {
                if self.a_exec_coalesced(r.command, None) {
                    for s in r.summary {
                        self.toast(s, false);
                    }
                }
            }
            Err(e) => self.toast(crate::design::upper(&e), true),
        }
    }

    /// The id Studio showed after publishing by hand.
    pub fn a_published(&mut self) {
        let text = self.ainputs.published.clone();
        if self.a_edit(|d, _| ops::record_published(d, &text)) {
            self.ainputs.published.clear();
        }
    }

    pub fn a_unpublish(&mut self) {
        self.a_edit(|d, _| {
            let c = clip::root(d).ok_or("el documento no tiene clip")?;
            let drop = |p: &str| Command::SetProperty { id: c.id.clone(), property: p.into(), value: None };
            Ok(ops::group("Quitar AnimationId", ["PublishedId", "PublishedRevision", "PublishedFingerprint"].map(drop).to_vec()))
        });
    }
}

/// The key that leaves something where it has to be.
fn key_of(d: &Document, b: &Bound, a: &Anim, who: &Who, name: &str, x: Xf) -> Result<Command, String> {
    match who.0 {
        Kind::Joint => mix::set_layered(d, b, a.layer.as_ref(), &format!("Clave de {name}"), a.frame, &[(who.1.clone(), name.into(), x)]),
        Kind::Model if who.1 != b.clip.rig => {
            let actor = b.clip.actors.iter().find(|c| c.rig == who.1).ok_or("ese modelo no es un actor del clip")?;
            mix::set_path(d, b, &actor.id, a.frame, x)
        }
        Kind::Model if !b.clip.controlled => Err("el clip no mueve el modelo: pon «Mover el modelo» en Controlado en las propiedades del clip".into()),
        _ => ops::set_key(d, who.0, &who.1, name, a.frame, x, None),
    }
}

/// Where something animated is in the world at a frame.
pub fn place(b: &Bound, w: &Who, frame: f64) -> Option<Vec3> {
    match w.0 {
        Kind::Joint => {
            let j = b.rig.joints.iter().find(|j| j.id == w.1)?;
            b.pose(frame).get(&j.part1).map(|x| x.p)
        }
        _ => value(b, w, frame).map(|(place, x, _)| (place * x).p),
    }
}

pub fn clock(frame: f64, fps: f64) -> String {
    format!("{:.2} s", frame / fps)
}

pub fn text(n: &Node, p: &str) -> String {
    match schema::value(n, p) {
        Some(Value::String(s)) => s,
        _ => String::new(),
    }
}
