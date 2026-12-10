//! Open video sequences: their state in the window and what can be done with
//! them. The monitor is in `vcanvas`, the timeline in `vtime`, the panels in
//! `vpanel` and the playback in `vplay`.

use crate::app::{App, JobKind};
use crate::design::upper;
use crate::vplay::{Player, Preview};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId};
use creativity_document::{Document, Project};
use creativity_jobs::{JobId, Jobs};
use creativity_session::{EditSession, Recovery};
use creativity_timeline::audio::{self, Waves};
use creativity_timeline::deliver::{self, FlipOptions};
use creativity_timeline::export::{self, Preset};
use creativity_timeline::media::{self, Media};
use creativity_timeline::ops::{self, Edge, New};
use creativity_timeline::seq::{self, Sequence, What};
use creativity_timeline::stage::Shared;
use creativity_timeline::{flow, time, Rate, Stage, Ticks};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Instant;

/// What is shown of a sequence: as it is, or as it would be after a drag.
#[derive(Clone)]
pub struct Shown {
    pub stamp: u64,
    pub doc: Arc<Document>,
    pub seq: Arc<Sequence>,
}

pub struct Vid {
    pub s: EditSession,
    pub recovery: Option<Recovery>,
    pub last_change: Instant,
    pub open: bool,
    /// Items, markers, keys and lanes.
    pub sel: Vec<NodeId>,
    pub t: Ticks,
    pub playing: bool,
    pub looped: bool,
    /// Trims and deletions close the gap.
    pub ripple: bool,
    pub snap: bool,
    pub proxies: bool,
    /// Seconds visible in the timeline.
    pub span: (f64, f64),
    pub scroll: f32,
    /// Where the timeline and the picture are in the window.
    pub time_area: egui::Rect,
    pub view_area: egui::Rect,
    pub drag: Option<crate::vtime::Drag>,
    pub grip: Option<crate::vcanvas::Grip>,
    /// The change a drag would make, if it can be made.
    pub ghost: Option<(Command, Shown)>,
    cache: Option<(u64, Shown)>,
    stamp: u64,
}

impl Vid {
    fn new(s: EditSession, recovery: Option<Recovery>) -> Self {
        let length = Sequence::read(&s.doc).map_or(0.0, |q| time::seconds(q.length()));
        Self {
            s,
            recovery,
            last_change: Instant::now(),
            open: false,
            sel: Vec::new(),
            t: 0,
            playing: false,
            looped: false,
            ripple: false,
            snap: true,
            proxies: true,
            span: whole(length),
            scroll: 0.0,
            time_area: egui::Rect::NOTHING,
            view_area: egui::Rect::NOTHING,
            drag: None,
            grip: None,
            ghost: None,
            cache: None,
            stamp: 0,
        }
    }

    pub fn id(&self) -> &DocumentId {
        &self.s.doc.document_id
    }

    /// The sequence as it is.
    pub fn base(&mut self) -> Option<Shown> {
        if self.cache.as_ref().is_none_or(|c| c.0 != self.s.doc.revision) {
            let seq = Arc::new(Sequence::read(&self.s.doc).ok()?);
            self.stamp += 1;
            self.cache = Some((self.s.doc.revision, Shown { stamp: self.stamp, doc: Arc::new(self.s.doc.clone()), seq }));
        }
        self.cache.as_ref().map(|c| c.1.clone())
    }

    /// The sequence as it would be after the drag, or as it is.
    pub fn shown(&mut self) -> Option<Shown> {
        match &self.ghost {
            Some(g) => Some(g.1.clone()),
            None => self.base(),
        }
    }

    /// Show a change without making it.
    pub fn propose(&mut self, res: Result<Command, String>) {
        self.ghost = None;
        let Ok(c) = res else { return };
        let mut d = self.s.doc.clone();
        if seq::accept(&d, &c).is_err() || c.clone().apply(&mut d).is_err() {
            return;
        }
        if let Ok(q) = Sequence::read(&d) {
            self.stamp += 1;
            self.ghost = Some((c, Shown { stamp: self.stamp, doc: Arc::new(d), seq: Arc::new(q) }));
        }
    }

    pub fn fix(&mut self) {
        let d = &self.s.doc;
        self.sel.retain(|i| d.contains(i));
        self.ghost = None;
        let end = Sequence::read(d).map_or(0, |q| q.length());
        self.t = self.t.clamp(0, end.max(0));
    }

    pub fn items(&self) -> Vec<NodeId> {
        self.sel.iter().filter(|i| self.s.doc.get(i).is_some_and(|n| What::named(&n.class).is_some())).cloned().collect()
    }

    pub fn keys(&self) -> Vec<NodeId> {
        self.sel.iter().filter(|i| self.s.doc.get(i).is_some_and(|n| n.class == "ItemKey")).cloned().collect()
    }
}

/// Seconds that show a whole sequence.
pub fn whole(length: f64) -> (f64, f64) {
    let l = length.max(10.0);
    (-0.02 * l, 1.06 * l)
}

/// Where what is being imported goes.
#[derive(Clone)]
pub struct Place {
    pub video: DocumentId,
    pub at: Ticks,
    pub lane: Option<NodeId>,
    pub insert: bool,
}

/// What to do with imported files.
#[derive(Clone)]
pub enum After {
    /// Nothing: they stay in the project.
    Keep,
    Place(Place),
    /// A sequence with their size and frame rate.
    Sequence,
}

/// How a sequence leaves.
#[derive(Clone)]
pub enum Out {
    File(&'static Preset),
    Flipbook(FlipOptions),
    VideoFrame,
    Otio,
    Proxies,
}

pub struct Inputs {
    pub remove: Option<DocumentId>,
    pub copied: Option<ops::Copied>,
    pub marker: String,
    pub game: bool,
    pub title: String,
    pub published: String,
    pub preset: usize,
    pub flip: FlipOptions,
    /// Files of the project that can be put in a sequence.
    pub files: Option<Vec<String>>,
    pub preview: Option<Preview>,
    pub player: Option<(u64, Player)>,
    pub shared: Arc<Shared>,
    stage: Option<(Marks, bool, u64, Arc<Stage>)>,
    stamp: u64,
    /// What keeps the sequence from leaving, until something changes.
    blockers: Option<(Checked, Vec<String>)>,
    pub waves: Arc<Waves>,
    /// Waveforms, out of the list of jobs.
    quiet: Jobs,
    /// Export and import jobs, newest last.
    pub jobs: Vec<JobId>,
    pub ffmpeg: Option<Result<String, String>>,
}

impl Default for Inputs {
    fn default() -> Self {
        Self {
            remove: None,
            copied: None,
            marker: String::new(),
            game: false,
            title: String::new(),
            published: String::new(),
            preset: 0,
            flip: FlipOptions::default(),
            files: None,
            preview: None,
            player: None,
            shared: Arc::default(),
            stage: None,
            stamp: 0,
            blockers: None,
            waves: Arc::default(),
            quiet: Jobs::new(1),
            jobs: Vec::new(),
            ffmpeg: None,
        }
    }
}

/// Documents that may be shown, with their revision.
type Marks = Vec<(DocumentId, u64)>;
/// Sequence, its revision, what it uses and the preset.
type Checked = (DocumentId, u64, u64, &'static str);

/// Sizes most pieces start from.
pub const SHAPES: [(&str, u32, u32, i64); 5] = [
    ("Horizontal 1920×1080, 30 fps", 1920, 1080, 30),
    ("Horizontal 1920×1080, 60 fps", 1920, 1080, 60),
    ("Horizontal 1280×720, 30 fps", 1280, 720, 30),
    ("Vertical 1080×1920, 30 fps", 1080, 1920, 30),
    ("Cuadrado 1080×1080, 30 fps", 1080, 1080, 30),
];

impl App {
    /// The sequence being shown.
    pub fn vd(&self) -> Option<&Vid> {
        self.active.as_ref().and_then(|a| self.videos.iter().find(|x| x.id() == a))
    }

    pub fn vd_mut(&mut self) -> Option<&mut Vid> {
        let a = self.active.clone()?;
        self.videos.iter_mut().find(|x| *x.id() == a)
    }

    pub fn load_videos(&mut self) {
        self.videos.clear();
        self.vinputs.shared.frames.close();
        self.vinputs = Inputs::default();
        let Some(o) = &self.open else { return };
        let ids: Vec<DocumentId> = o.s.project.videos().map(|d| d.document_id.clone()).collect();
        let mut errors = Vec::new();
        for id in ids {
            match o.s.open_document(&id) {
                Ok((s, r)) => self.videos.push(Vid::new(s, r)),
                Err(e) => errors.push(format!("No se pudo abrir un vídeo: {e}")),
            }
        }
        for e in errors {
            self.toast(e, true);
        }
    }

    pub fn show_videos_panel(&mut self) {
        self.show_left(crate::app::LeftTab::Videos);
    }

    pub fn new_video(&mut self, name: &str, width: u32, height: u32, rate: Rate) -> Option<DocumentId> {
        let o = self.open.as_mut()?;
        if o.s.read_only() {
            self.toast("El proyecto está abierto en otra ventana de Creativity (solo lectura)", true);
            return None;
        }
        let taken: HashSet<String> = o.s.project.videos().map(|g| g.name.clone()).collect();
        let name = (1..).map(|k| if k == 1 { name.to_string() } else { format!("{name} {k}") }).find(|n| !taken.contains(n)).unwrap();
        let d = seq::new(o.s.project.manifest.project_id.clone(), &name, width, height, rate);
        match o.s.project.add_document(&d).and_then(|_| o.s.open_document(&d.document_id)) {
            Ok((s, r)) => {
                let id = d.document_id.clone();
                self.videos.push(Vid::new(s, r));
                self.show_graphic(Some(id.clone()));
                self.show_videos_panel();
                Some(id)
            }
            Err(e) => {
                self.toast(format!("No se pudo crear el vídeo: {e}"), true);
                None
            }
        }
    }

    // ---- editing ----------------------------------------------------------

    pub fn v_exec(&mut self, cmd: Command) -> bool {
        self.v_exec_coalesced(cmd, None)
    }

    pub fn v_exec_coalesced(&mut self, cmd: Command, key: Option<&str>) -> bool {
        match self.active.clone() {
            Some(id) => self.v_exec_on(&id, cmd, key),
            None => false,
        }
    }

    /// Returns whether the sequence changed.
    pub fn v_exec_on(&mut self, id: &DocumentId, cmd: Command, key: Option<&str>) -> bool {
        let Some(v) = self.videos.iter_mut().find(|v| v.id() == id) else {
            return false;
        };
        if v.recovery.is_some() || matches!(&cmd, Command::Group { commands, .. } if commands.is_empty()) {
            return false;
        }
        let res = seq::accept(&v.s.doc, &cmd).and_then(|_| v.s.execute(cmd, key, "ui").map_err(|e| e.to_string()));
        v.fix();
        match res {
            Ok(()) => {
                v.last_change = Instant::now();
                true
            }
            Err(e) => {
                let m = format!("No se pudo aplicar: {e}");
                if self.log.back().is_none_or(|l| l.0 != m) {
                    self.toast(m, true);
                }
                false
            }
        }
    }

    /// Run an operation on the sequence, and report why it was refused.
    pub fn v_edit(&mut self, op: impl FnOnce(&Document, &Vid) -> Result<Command, String>) -> bool {
        self.v_edit_coalesced(None, op)
    }

    pub fn v_edit_coalesced(&mut self, key: Option<&str>, op: impl FnOnce(&Document, &Vid) -> Result<Command, String>) -> bool {
        let Some(v) = self.vd() else { return false };
        match op(&v.s.doc, v) {
            Ok(c) => self.v_exec_coalesced(c, key),
            Err(e) => {
                self.toast(upper(&e), true);
                false
            }
        }
    }

    pub fn v_undo(&mut self, redo: bool) {
        let Some(v) = self.vd_mut() else { return };
        (v.drag, v.grip, v.ghost) = (None, None, None);
        let res = if redo { v.s.redo("ui") } else { v.s.undo("ui") };
        v.fix();
        match res {
            Ok(Some(l)) => {
                v.last_change = Instant::now();
                self.toast(format!("{}: {l}", if redo { "Rehecho" } else { "Deshecho" }), false);
            }
            Ok(None) => {}
            Err(e) => self.toast(format!("No se pudo {}: {e}", if redo { "rehacer" } else { "deshacer" }), true),
        }
    }

    /// Make the change a drag has been showing.
    pub fn v_commit(&mut self) {
        let Some(v) = self.vd_mut() else { return };
        (v.drag, v.grip) = (None, None);
        if let Some((c, _)) = v.ghost.take() {
            self.v_exec(c);
        }
    }

    /// Add at the playhead, and select what was added.
    pub fn v_add(&mut self, what: Result<Vec<New>, String>, insert: bool) -> bool {
        let Some(v) = self.vd() else { return false };
        let place = Place { video: v.id().clone(), at: v.t, lane: None, insert };
        self.v_place(what, &place)
    }

    pub fn v_place(&mut self, what: Result<Vec<New>, String>, at: &Place) -> bool {
        let Some(v) = self.videos.iter().find(|v| v.id() == &at.video) else {
            return false;
        };
        match what.and_then(|w| ops::add(&v.s.doc, &w, at.lane.as_ref(), at.at, at.insert)) {
            Ok((ids, c)) => {
                let done = self.v_exec_on(&at.video, c, None);
                if let (true, Some(v)) = (done, self.videos.iter_mut().find(|v| v.id() == &at.video)) {
                    v.sel = ids;
                    let end = Sequence::read(&v.s.doc).map_or(0.0, |q| time::seconds(q.length()));
                    if end > v.span.1 {
                        v.span = whole(end);
                    }
                }
                done
            }
            Err(e) => {
                self.toast(upper(&e), true);
                false
            }
        }
    }

    pub fn v_title(&mut self) {
        let words = std::mem::take(&mut self.vinputs.title);
        let words = if words.trim().is_empty() { "Título".to_string() } else { words };
        self.v_add(Ok(vec![New::text(&words, 3.0)]), false);
    }

    /// A graphic, scene or animation of the project.
    pub fn v_document(&mut self, id: &DocumentId, target: &str) {
        let what = match self.v_docs().find(|d| &d.document_id == id) {
            Some(d) => flow::document_item(d, target, None).map(|n| vec![n]),
            None => Err("ese documento ya no está en el proyecto".into()),
        };
        self.v_add(what, false);
    }

    /// What a sequence can show of the project.
    pub fn v_docs(&self) -> impl Iterator<Item = &Document> {
        self.graphics.iter().map(|g| &g.s.doc).chain(self.scenes.iter().map(|s| &s.s.doc)).chain(self.anims.iter().map(|a| &a.s.doc))
    }

    pub fn v_split(&mut self) {
        self.v_edit(|d, v| {
            // What is selected and under the playhead, or everything there.
            let s = Sequence::read(d)?;
            let on: Vec<NodeId> = s.linked(&v.items()).into_iter().filter(|i| s.item(i).is_some_and(|(_, i)| i.start < v.t && v.t < i.end())).collect();
            ops::split(d, &on, v.t)
        });
    }

    /// Trim what is under the playhead up to it.
    pub fn v_trim_here(&mut self, edge: Edge) {
        self.v_edit(|d, v| {
            let s = Sequence::read(d)?;
            let at = |i: &&creativity_timeline::Item| i.start < v.t && v.t < i.end();
            let mine = v.items();
            let found: Vec<_> = s.items().filter(|(l, _)| !l.locked).map(|(_, i)| i).collect();
            let pick = found.iter().find(|i| mine.contains(&i.id) && at(i)).or_else(|| found.iter().filter(|i| i.what != What::Audio).find(|i| at(i))).ok_or("no hay nada que recortar en este instante")?;
            ops::trim(d, &pick.id, edge, v.t, v.ripple)
        });
    }

    /// Slip, slide or roll the selected item by whole frames.
    pub fn v_fine(&mut self, fine: crate::vtime::Fine, frames: i64) {
        use crate::vtime::Fine;
        self.v_edit(|d, v| {
            let s = Sequence::read(d)?;
            let id = v.items().into_iter().next().ok_or("elige un elemento de la línea de tiempo")?;
            let by = s.rate.at(frames.abs()) * frames.signum();
            match fine {
                Fine::Slip => ops::slip(d, &id, by),
                Fine::Slide => ops::slide(d, &id, by),
                Fine::Roll => ops::roll(d, &id, by),
            }
        });
    }

    pub fn v_delete(&mut self, ripple: bool) {
        let Some(v) = self.vd() else { return };
        if !v.sel.is_empty() {
            let lanes: Vec<NodeId> = v.sel.iter().filter(|i| v.s.doc.get(i).is_some_and(|n| n.class == "Lane")).cloned().collect();
            if lanes.iter().any(|l| !v.s.doc.nodes[l].children.is_empty()) {
                return self.toast("Vacía la pista antes de eliminarla", true);
            }
            self.v_edit(|d, v| ops::delete(d, &v.sel, ripple || v.ripple));
        }
    }

    pub fn v_copy(&mut self) -> bool {
        let Some(v) = self.vd() else { return false };
        match ops::copy(&v.s.doc, &v.items()) {
            Ok(c) => {
                self.vinputs.copied = Some(c);
                true
            }
            Err(e) => {
                self.toast(upper(&e), true);
                false
            }
        }
    }

    pub fn v_paste(&mut self) {
        let Some(c) = self.vinputs.copied.clone() else {
            return self.toast("No hay nada copiado", true);
        };
        let mut new = Vec::new();
        if self.v_edit(|d, v| {
            let (ids, c) = ops::paste(d, &c, v.t)?;
            new = ids;
            Ok(c)
        }) {
            self.vd_mut().unwrap().sel = new;
        }
    }

    /// Duplicate right after the selection.
    pub fn v_duplicate(&mut self) {
        let Some(v) = self.vd() else { return };
        let Ok(s) = Sequence::read(&v.s.doc) else {
            return;
        };
        let Some(end) = s.linked(&v.items()).iter().filter_map(|i| s.item(i)).map(|(_, i)| i.end()).max() else {
            return;
        };
        let keep = self.vinputs.copied.take();
        if self.v_copy() {
            let v = self.vd_mut().unwrap();
            let was = std::mem::replace(&mut v.t, end);
            self.v_paste();
            self.vd_mut().unwrap().t = was;
        }
        self.vinputs.copied = keep;
    }

    pub fn v_marker(&mut self) {
        let name = std::mem::take(&mut self.vinputs.marker);
        let (name, game) = (if name.trim().is_empty() { "Marcador".to_string() } else { name }, self.vinputs.game);
        let mut id = None;
        if self.v_edit(|d, v| {
            let (i, c) = ops::add_marker(d, v.t, &name, game, "", None)?;
            id = Some(i);
            Ok(c)
        }) {
            self.vd_mut().unwrap().sel = id.into_iter().collect();
        }
    }

    pub fn v_rate(&mut self, rate: Rate) {
        let mut off = 0;
        if self.v_edit(|d, _| {
            let (n, c) = ops::set_rate(d, rate)?;
            off = n;
            Ok(c)
        }) && off > 0
        {
            self.toast(format!("{off} cortes y marcadores caen entre fotogramas; nada se ha movido. «Ajustar a fotogramas» los lleva al más cercano."), false);
        }
    }

    // ---- time ---------------------------------------------------------------

    pub fn v_seek(&mut self, t: Ticks) {
        self.vinputs.player = None;
        let Some(v) = self.vd_mut() else { return };
        v.playing = false;
        let Some(b) = v.base() else { return };
        v.t = b.seq.rate.snap(t).clamp(0, b.seq.length());
    }

    pub fn v_step(&mut self, frames: i64) {
        let Some((t, rate)) = self.vd_mut().and_then(|v| Some((v.t, v.base()?.seq.rate))) else {
            return;
        };
        self.v_seek(rate.at(rate.frame(t) + frames));
    }

    /// To the previous or next cut or marker.
    pub fn v_jump(&mut self, forward: bool) {
        let Some((t, b)) = self.vd_mut().and_then(|v| Some((v.t, v.base()?))) else {
            return;
        };
        let e = b.seq.edges(&[]);
        let to = if forward { e.iter().find(|x| **x > t) } else { e.iter().rfind(|x| **x < t) };
        if let Some(x) = to {
            self.v_seek(*x);
        }
    }

    pub fn v_play(&mut self) {
        let Some(project) = self.open.as_ref().map(|o| o.s.project.clone()) else {
            return;
        };
        let Some(v) = self.vd_mut() else { return };
        let Some(b) = v.base() else { return };
        if v.playing {
            v.playing = false;
            v.t = b.seq.rate.at(b.seq.rate.frame(v.t));
            self.vinputs.player = None;
            return;
        }
        if b.seq.length() == 0 {
            return self.toast("La secuencia está vacía", false);
        }
        if v.t + b.seq.rate.at(1) >= b.seq.length() {
            v.t = 0;
        }
        v.playing = true;
        self.vinputs.player = Some((b.stamp, Player::start(&project, &b.seq, v.t)));
    }

    pub fn v_stop(&mut self) {
        self.vinputs.player = None;
        if let Some(v) = self.vd_mut() {
            v.playing = false;
        }
    }

    pub fn v_tick(&mut self, ctx: &egui::Context) {
        let Some(project) = self.open.as_ref().map(|o| o.s.project.clone()) else {
            return;
        };
        let Some(v) = self.vd_mut().filter(|v| v.playing) else {
            return;
        };
        let Some(b) = v.base() else { return };
        let (t, looped) = (v.t, v.looped);
        let Some((stamp, p)) = &self.vinputs.player else {
            return;
        };
        if *stamp != b.stamp {
            // Edited while it plays: it goes on with the new sound.
            self.vinputs.player = Some((b.stamp, Player::start(&project, &b.seq, t)));
            return ctx.request_repaint();
        }
        let (at, error) = (p.at(), p.error());
        if let Some(e) = error {
            self.toast(upper(&e), true);
        }
        match at {
            Some(x) if x >= b.seq.length() => {
                if looped {
                    self.vd_mut().unwrap().t = 0;
                    self.vinputs.player = Some((b.stamp, Player::start(&project, &b.seq, 0)));
                } else {
                    self.v_stop();
                    self.vd_mut().unwrap().t = b.seq.rate.at(b.seq.frames() - 1);
                }
            }
            Some(x) => self.vd_mut().unwrap().t = b.seq.rate.at(b.seq.rate.frame(x)),
            None => {}
        }
        ctx.request_repaint();
    }

    // ---- what is drawn ----------------------------------------------------------

    /// Everything the sequences may show, as it is now.
    pub fn v_stage(&mut self) -> Option<(u64, Arc<Stage>)> {
        let o = self.open.as_ref()?;
        let proxies = self.vd()?.proxies;
        let marks: Marks = self.v_docs().map(|d| (d.document_id.clone(), d.revision)).chain([(o.s.doc.document_id.clone(), o.s.doc.revision)]).collect();
        if self.vinputs.stage.as_ref().is_none_or(|s| s.0 != marks || s.1 != proxies) {
            let old = self.vinputs.stage.as_ref().map(|s| s.3.clone());
            let keep = |d: &Document| old.as_ref().and_then(|s| s.docs.get(d.document_id.as_str())).filter(|x| x.revision == d.revision).cloned();
            let docs: Vec<Arc<Document>> = self.v_docs().map(|d| keep(d).unwrap_or_else(|| Arc::new(d.clone()))).collect();
            let mut s = Stage::new(&o.s.project, docs, o.s.doc.design.clone(), self.vinputs.shared.clone());
            s.proxies = proxies;
            self.vinputs.stamp += 1;
            self.vinputs.stage = Some((marks, proxies, self.vinputs.stamp, Arc::new(s)));
        }
        self.vinputs.stage.as_ref().map(|s| (s.2, s.3.clone()))
    }

    /// Look for missing files again.
    pub fn v_retry(&mut self) {
        if let Some(s) = self.vinputs.stage.take() {
            s.3.retry();
        }
    }

    /// Waveforms of the sounds in sight, as they get ready.
    pub fn v_waves(&mut self, b: &Shown, ctx: &egui::Context) {
        let Some(o) = &self.open else { return };
        for (_, i) in b.seq.items().filter(|(_, i)| i.what == What::Audio) {
            if self.vinputs.waves.get(&i.hash).is_some() || !self.vinputs.waves.claim(&i.hash) {
                continue;
            }
            let (waves, project, item, rate, ctx) = (self.vinputs.waves.clone(), o.s.project.clone(), i.clone(), b.seq.sample_rate, ctx.clone());
            self.vinputs.quiet.spawn(format!("Onda de {}", i.name), move |c| {
                let p = audio::peaks(&project, &item, rate, || c.progress(0.0, "leyendo"))?;
                waves.put(&item.hash, p);
                ctx.request_repaint();
                Ok(String::new())
            });
        }
    }

    // ---- files ---------------------------------------------------------------------

    pub fn v_pick_files() -> Vec<PathBuf> {
        let all: Vec<&str> = media::VIDEO.iter().chain(media::AUDIO).chain(media::IMAGE).copied().collect();
        rfd::FileDialog::new().add_filter("Vídeo, sonido e imagen", &all).pick_files().unwrap_or_default()
    }

    /// Bring files into the project, out of the window's thread.
    pub fn v_import(&mut self, files: Vec<PathBuf>, after: After) {
        let Some(o) = &self.open else { return };
        let files: Vec<PathBuf> = files.into_iter().filter(|f| flow::is_media(f)).collect();
        if files.is_empty() {
            return self.toast("Ninguno de esos archivos es un vídeo, sonido o imagen admitido", true);
        }
        if o.s.read_only() {
            return self.toast("El proyecto está abierto en otra ventana de Creativity (solo lectura)", true);
        }
        let project = o.s.project.clone();
        let label = if files.len() == 1 { format!("Importar {}", files[0].file_name().and_then(|n| n.to_str()).unwrap_or("archivo")) } else { format!("Importar {} archivos", files.len()) };
        let id = self.jobs.spawn(label, move |ctx| {
            let n = files.len() as f32;
            let mut out: Vec<Media> = Vec::new();
            for (k, f) in files.iter().enumerate() {
                let at = k as f32 / n;
                let m = media::bring(&project, f, &mut || ctx.progress(at, "copiando"))?;
                if m.info.variable {
                    media::constant(&project, &m, || ctx.progress(at, "fotogramas constantes"))?;
                }
                if m.info.audio {
                    media::pcm(&project, &m.hash, &m.file, 48_000, || ctx.progress(at, "leyendo el sonido"))?;
                }
                out.push(m);
            }
            serde_json::to_string(&out).map_err(|e| e.to_string())
        });
        self.vinputs.jobs.push(id);
        self.job_kinds.push((id, JobKind::VideoImport(after)));
    }

    /// Files are in the project: put them where they were wanted.
    pub fn v_imported(&mut self, message: &str, after: After) {
        let Ok(all) = serde_json::from_str::<Vec<Media>>(message) else {
            return;
        };
        self.vinputs.files = None;
        self.library = None;
        if let Some(o) = &self.open {
            if let Ok(cat) = creativity_assets::Catalog::open(&o.s.project) {
                for m in all.iter().filter(|m| m.image) {
                    let _ = cat.register(&o.s.project, &m.file);
                }
            }
        }
        let place = match after {
            After::Keep => None,
            After::Place(p) => Some(p),
            After::Sequence => {
                let shape = all.iter().filter(|m| !m.image).find_map(flow::shape_of).or_else(|| all.iter().find_map(flow::shape_of)).unwrap_or((1920, 1080, Rate::new(30, 1)));
                let name = all.first().map_or("Vídeo".to_string(), |m| m.name.clone());
                self.new_video(&name, shape.0, shape.1, shape.2).map(|video| Place { video, at: 0, lane: None, insert: false })
            }
        };
        let Some(mut p) = place else {
            return self.toast(format!("{} archivos en el proyecto", all.len()), false);
        };
        for m in &all {
            let Some(rate) = self.videos.iter().find(|v| v.id() == &p.video).and_then(|v| Sequence::read(&v.s.doc).ok()).map(|s| s.rate) else {
                return;
            };
            let parts = flow::parts(m, rate);
            let long = parts.iter().map(|x| x.duration).max().unwrap_or(0);
            if !self.v_place(Ok(parts), &p) {
                return;
            }
            p.at += long;
            p.lane = None;
        }
    }

    /// Files of the project that can be put in a sequence.
    pub fn v_files(&mut self) -> Vec<String> {
        if self.vinputs.files.is_none() {
            let Some(o) = &self.open else {
                return Vec::new();
            };
            let dir = std::fs::read_dir(o.s.project.root.join("assets/originals")).into_iter().flatten().flatten();
            let mut v: Vec<String> = dir.map(|e| e.path()).filter(|p| flow::is_media(p)).filter_map(|p| Some(format!("assets/originals/{}", p.file_name()?.to_str()?))).collect();
            v.sort_by_key(|f| f.to_lowercase());
            self.vinputs.files = Some(v);
        }
        self.vinputs.files.clone().unwrap_or_default()
    }

    pub fn v_use_file(&mut self, rel: &str, insert: bool) {
        let Some(path) = self.open.as_ref().and_then(|o| o.s.project.resolve(rel).ok()) else {
            return;
        };
        let Some(v) = self.vd() else { return };
        let place = Place { video: v.id().clone(), at: v.t, lane: None, insert };
        self.v_import(vec![path], After::Place(place));
    }

    // ---- leaving -------------------------------------------------------------------

    /// A stage of its own: exporting does not wait for the monitor.
    pub fn v_export_stage(&self) -> Option<Stage> {
        let o = self.open.as_ref()?;
        Some(Stage::new(&o.s.project, self.v_docs().map(|d| Arc::new(d.clone())), o.s.doc.design.clone(), Arc::default()))
    }

    /// Why the sequence shown cannot be exported.
    pub fn v_blockers(&mut self, p: &Preset) -> Vec<String> {
        let (Some((stamp, stage)), Some(v)) = (self.v_stage(), self.vd()) else {
            return Vec::new();
        };
        let key = (v.id().clone(), v.s.doc.revision, stamp, p.id);
        if self.vinputs.blockers.as_ref().is_none_or(|b| b.0 != key) {
            let found = export::blockers(&stage, &self.vd().unwrap().s.doc, p);
            self.vinputs.blockers = Some((key, found));
        }
        self.vinputs.blockers.as_ref().map(|b| b.1.clone()).unwrap_or_default()
    }

    pub fn v_export(&mut self, out: Out) {
        let (Some(stage), Some(v)) = (self.v_export_stage(), self.vd()) else {
            return;
        };
        let doc = v.s.doc.clone();
        if let Out::File(p) = &out {
            if let Some(why) = export::blockers(&stage, &doc, p).into_iter().next() {
                return self.toast(format!("No se puede exportar: {why}"), true);
            }
        }
        let what = match &out {
            Out::File(p) => p.label,
            Out::Flipbook(_) => "atlas animado",
            Out::VideoFrame => "VideoFrame para Studio",
            Out::Otio => "OpenTimelineIO",
            Out::Proxies => "copias ligeras",
        };
        let id = self.jobs.spawn(format!("{}: {what}", doc.name), move |ctx| {
            let mut go = |f: f32, m: &str| ctx.progress(f, m);
            let names = |v: &[PathBuf]| v.iter().filter_map(|p| p.file_name()?.to_str().map(str::to_string)).collect::<Vec<_>>().join(", ");
            match &out {
                Out::File(p) => {
                    let d = export::run(&stage, &doc, p, &mut go)?;
                    let mut t = format!("{} ({:.2} s, {:.1} MB)", d.path.display(), d.seconds, d.bytes as f64 / 1e6);
                    if let Some(db) = d.peak_db {
                        t += &format!(", pico {db:.1} dB");
                    }
                    for w in d.warnings {
                        t += &format!(". Aviso: {w}");
                    }
                    Ok(t)
                }
                Out::Flipbook(o) => {
                    let b = deliver::flipbook(&stage, &doc, o, &mut go)?;
                    Ok(format!("{} fotogramas de {}×{} en {} páginas, {:.1} MB de textura: {}", b.frames, b.cell.0, b.cell.1, b.pages.len(), b.memory as f64 / 1048576.0, names(&b.files)))
                }
                Out::VideoFrame => Ok(format!("{} en exports/", names(&deliver::video_frame(&stage, &doc)?))),
                Out::Otio => {
                    let (f, lost) = flow::save_otio(&stage.project, &doc)?;
                    Ok(if lost.is_empty() { f.display().to_string() } else { format!("{}. No viaja: {}", f.display(), lost.join("; ")) })
                }
                Out::Proxies => {
                    let s = Sequence::read(&doc)?;
                    let mut done: HashSet<String> = HashSet::new();
                    let all: Vec<_> = s.items().map(|(_, i)| i).filter(|i| i.what == What::Video && done.insert(i.hash.clone())).collect();
                    for (k, i) in all.iter().enumerate() {
                        let m = stage.media(i)?;
                        media::proxy(&stage.project, &m, || ctx.progress(k as f32 / all.len() as f32, "copia ligera"))?;
                    }
                    Ok(format!("{} copias ligeras listas", all.len()))
                }
            }
        });
        self.vinputs.jobs.push(id);
        self.job_kinds.push((id, JobKind::VideoOut));
    }

    pub fn v_open_exports(&mut self) {
        let Some(o) = &self.open else { return };
        let dir = o.s.project.root.join("exports");
        let _ = std::fs::create_dir_all(&dir);
        if let Err(e) = crate::settings::open_folder(&dir) {
            self.toast(format!("No se pudo abrir la carpeta: {e}"), true);
        }
    }

    pub fn v_published(&mut self) {
        let id = std::mem::take(&mut self.vinputs.published);
        if !self.v_edit(|d, _| ops::record_published(d, &id)) {
            self.vinputs.published = id;
        }
    }

    // ---- keyboard ---------------------------------------------------------------------

    pub fn v_shortcuts(&mut self, ctx: &egui::Context) {
        use egui::{Event, Key};
        let (cmd, shift) = ctx.input(|i| (i.modifiers.command, i.modifiers.shift));
        let down = |k: Key| ctx.input(|i| i.key_pressed(k));
        let (copy, cut, paste) = ctx.input(|i| {
            let has = |f: fn(&Event) -> bool| i.events.iter().any(f);
            (has(|e| matches!(e, Event::Copy)), has(|e| matches!(e, Event::Cut)), has(|e| matches!(e, Event::Paste(_))))
        });
        if (copy || cut) && self.v_copy() {
            // Pasting needs something in the clipboard to be told.
            ctx.copy_text("Creativity".into());
            if cut {
                self.v_delete(false);
            }
        }
        if paste {
            self.v_paste();
        }
        if cmd {
            if down(Key::A) {
                let v = self.vd_mut().unwrap();
                v.sel = v.s.doc.nodes.values().filter(|n| What::named(&n.class).is_some()).map(|n| n.id.clone()).collect();
            }
            if down(Key::L) {
                self.v_edit(|d, v| ops::link(d, &v.items()));
            }
            return;
        }
        if ctx.memory(|m| m.focused().is_some()) || self.palette.is_some() {
            return;
        }
        if down(Key::Space) {
            self.v_play();
        }
        if down(Key::S) {
            self.v_split();
        }
        if down(Key::Q) {
            self.v_trim_here(Edge::Start);
        }
        if down(Key::W) {
            self.v_trim_here(Edge::End);
        }
        if down(Key::M) {
            self.v_marker();
        }
        if down(Key::N) {
            let v = self.vd_mut().unwrap();
            v.snap = !v.snap;
        }
        if down(Key::F) {
            self.v_fit();
        }
        for (k, n) in [(Key::ArrowLeft, -1), (Key::ArrowRight, 1)] {
            if down(k) {
                self.v_step(if shift { n * 10 } else { n });
            }
        }
        if down(Key::ArrowUp) || down(Key::Comma) {
            self.v_jump(false);
        }
        if down(Key::ArrowDown) || down(Key::Period) {
            self.v_jump(true);
        }
        if down(Key::Home) {
            self.v_seek(0);
        }
        if down(Key::End) {
            self.v_seek(Ticks::MAX / 4);
        }
        if down(Key::Escape) {
            let v = self.vd_mut().unwrap();
            if v.ghost.is_some() || v.drag.is_some() || v.grip.is_some() {
                (v.ghost, v.drag, v.grip) = (None, None, None);
            } else {
                v.sel.clear();
            }
        }
    }

    pub fn v_fit(&mut self) {
        if let Some(v) = self.vd_mut() {
            let l = v.base().map_or(0.0, |b| time::seconds(b.seq.length()));
            v.span = whole(l);
        }
    }

    /// Files dropped on the window go where they are dropped.
    pub fn v_dropped(&mut self, ctx: &egui::Context) {
        let files: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).collect());
        if files.is_empty() {
            return;
        }
        let at = ctx.input(|i| i.pointer.latest_pos());
        let Some(v) = self.vd_mut() else {
            return self.v_import(files, After::Keep);
        };
        let g = crate::vtime::Geo::new(v.time_area, v);
        let t = at.filter(|p| g.lanes().contains(*p)).map_or(v.t, |p| time::ticks(g.seconds(p.x).max(0.0)));
        let rate = v.base().map_or(Rate::new(30, 1), |b| b.seq.rate);
        let place = Place { video: v.id().clone(), at: rate.snap(t), lane: None, insert: false };
        self.v_import(files, After::Place(place));
    }
}

/// Whether a project has a file for a light copy.
pub fn has_proxy(project: &Project, hash: &str) -> bool {
    media::proxy_path(project, hash).is_file()
}
