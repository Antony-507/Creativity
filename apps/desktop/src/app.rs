use crate::canvas::Tool;
use crate::ribbon::{self, Tab};
use crate::theme;
use creativity_assets::{Owner, UploadOutcome};
use creativity_bridge::{Bridge, BridgeConfig, DEFAULT_PORT};
use creativity_commands::Command;
use creativity_core::{DocumentId, NodeId, Value};
use creativity_document::{Document, Node, Project};
use creativity_jobs::{JobId, JobState, Jobs};
use creativity_session::{EditSession, LockError, Recovery};
use creativity_sync::{Conflict, Divergence, Key, Policy, Resolution};
use creativity_ui_editor::layout;
use creativity_ui_editor::rehearsal::Finding;
pub use creativity_ui_editor::rehearsal::SCREENS as PRESETS;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// File and published image of an image of the interface.
type UploadKey = (Option<String>, Option<Value>);

/// What to do with a finished job's result.
pub enum JobKind {
    /// A file for an image, or for every image that waits for it.
    Upload {
        rel: String,
        node: Option<NodeId>,
    },
    /// A model with meshes, whose ids the plugin has to read.
    Meshes,
    Export,
    VideoImport(crate::video::After),
    VideoOut,
    /// Local inference for the image of a node.
    Assist { node: NodeId },
}

pub struct Toast {
    pub text: String,
    pub error: bool,
    pub at: Instant,
}

pub struct Open {
    pub s: EditSession,
    pub recovery: Option<Recovery>,
    pub last_change: Instant,
    pub bridge: Option<Bridge>,
    pub bridge_error: Option<String>,
    pub view: std::cell::RefCell<Option<std::rc::Rc<crate::canvas::View>>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LeftTab {
    Toolbox,
    Code,
    Library,
    Design,
    Graphics,
    Scenes,
    Anims,
    Videos,
    Studio,
    Team,
    Effects,
}

/// Docked panels (Ver > Paneles).
pub struct Show {
    pub explorer: bool,
    pub properties: bool,
    pub left: bool,
    pub output: bool,
}

pub struct App {
    pub open: Option<Open>,
    pub selected: Option<NodeId>,
    /// More objects selected with Ctrl+click, valid while `also_of` is the
    /// primary selection (any plain selection elsewhere drops them).
    pub also: Vec<NodeId>,
    pub also_of: Option<NodeId>,
    pub preset: usize,
    pub textures: HashMap<String, egui::TextureHandle>,
    pub resolutions: BTreeMap<Key, Resolution>,
    pub conflicts: Vec<Conflict>,
    pub divergences: Vec<Divergence>,
    pub owner: String,
    /// Recently opened project folders, newest first.
    pub recent: Vec<PathBuf>,
    /// Last failed save: what was said and when, so autosave neither repeats
    /// the warning nor retries every frame.
    pub save_error: Option<(String, Instant)>,
    pub toasts: Vec<Toast>,
    pub jobs: Jobs,
    pub job_kinds: Vec<(JobId, JobKind)>,
    pub uploading: bool,
    /// Images Studio was asked to publish: file hash → project path.
    pub studio_uploads: std::collections::HashMap<String, String>,
    pub palette: Option<String>,
    pub left_tab: LeftTab,
    pub code: crate::code::CodeView,
    pub settings: crate::settings::Settings,
    pub show_settings: bool,
    /// Interface scale last given to egui.
    scale: Option<f32>,
    pub library: Option<Vec<creativity_assets::AssetRecord>>,
    pub library_query: String,
    /// Library file being moved: (current path, new path being typed).
    pub library_move: Option<(String, String)>,
    pub drag: Option<crate::canvas::Drag>,
    /// Smart guides of the gesture under way.
    pub guides: Vec<creativity_ui_editor::arrange::Guide>,
    /// Where a selection rectangle began, on screen.
    pub marquee: Option<egui::Pos2>,
    /// The interface on every device side by side.
    pub all_devices: bool,
    /// The prototype being presented, instead of the canvas.
    pub player: Option<creativity_ui_editor::prototype::Player>,
    /// Node material editor, while open.
    pub matnodes: Option<crate::matnodes::Editor>,
    /// A gap or padding being dragged on the canvas.
    pub spacing_drag: Option<crate::canvas::SpacingDrag>,
    pub show_fidelity: bool,
    pub tab: Tab,
    pub tool: Tool,
    pub show: Show,
    pub zoom: f32,
    pub pan: egui::Vec2,
    pub view_scale: f32,
    /// Where the canvas drew the device screen last frame.
    pub screen_rect: egui::Rect,
    pub port: u16,
    #[cfg(test)]
    pub themed: bool,
    pub grid: bool,
    pub snap: i32,
    pub live: bool,
    /// Last (session, revision) that live sync handed to the bridge.
    live_sent: Option<(creativity_core::SessionId, Vec<u64>)>,
    live_next: Instant,
    pub explorer_filter: String,
    pub prop_filter: String,
    pub collapsed: HashSet<NodeId>,
    pub renaming: Option<(NodeId, String)>,
    /// Scroll the Explorer to the selection once.
    pub reveal: bool,
    /// Move keyboard focus to the Text property once.
    pub focus_text: bool,
    pub log: VecDeque<(String, bool)>,
    pub plugin: crate::edit::PluginState,
    /// Simulated state being shown and edited.
    pub scenario: Option<String>,
    /// Preview with longer text.
    pub long_text: bool,
    pub findings: Option<Vec<Finding>>,
    pub figma: Option<crate::design::FigmaDialog>,
    pub inputs: crate::design::Inputs,
    /// PNG to render on the next frame (needs the GL context).
    pub png: bool,
    pub graphics: Vec<crate::graphic::Graphic>,
    pub scenes: Vec<crate::scene::Space>,
    pub anims: Vec<crate::anim::Anim>,
    pub videos: Vec<crate::video::Vid>,
    /// Graphic, scene, animation or video being shown; `None` is the interface.
    pub active: Option<DocumentId>,
    /// Decoded pictures, shared with the export jobs.
    pub images: Arc<creativity_graphics::render::Images>,
    pub brush: crate::graphic::Brush,
    pub ginputs: crate::graphic::Inputs,
    /// Meshes read from files, shared with the export jobs.
    pub meshes: Arc<creativity_scene::scene::Meshes>,
    pub sinputs: crate::scene::Inputs,
    pub ainputs: crate::anim::Inputs,
    pub vinputs: crate::video::Inputs,
    pub assist: crate::assist::Assist,
    pub team: crate::tpanel::TeamUi,
    pub fx: crate::fxpanel::FxUi,
    /// Snap in the viewport: studs and degrees.
    pub snap3: (f32, f32),
    pub grid3: bool,
    /// Files to upload before some published images can change.
    pub waiting: Vec<String>,
    /// Whether the image in the Properties is published with older content.
    pub upload_state: Option<(UploadKey, bool)>,
    /// Macro being recorded from the interface's commands.
    pub recorder: Option<creativity_commands::macros::Recorder>,
    /// Extensions of the project, with the tools they offer, found once.
    pub extensions: Option<Vec<crate::automate::Ext>>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, project: Option<PathBuf>) -> Self {
        egui_extras::install_image_loaders(&cc.egui_ctx);
        theme::install(&cc.egui_ctx);
        let mut app = Self::blank();
        if let Some(storage) = cc.storage {
            app.owner = storage.get_string("owner").unwrap_or_default();
            app.recent = storage.get_string("recent_projects").and_then(|s| serde_json::from_str::<Vec<PathBuf>>(&s).ok()).unwrap_or_default();
            app.settings = crate::settings::Settings::load(storage.get_string("settings"));
        }
        (app.grid, app.snap, app.port) = (app.settings.grid, app.settings.snap, app.settings.port);
        let reopen = app.settings.reopen_last;
        let last = || cc.storage.filter(|_| reopen).and_then(|s| s.get_string("last_project")).map(PathBuf::from).filter(|p| p.join("creativity.json").exists());
        if let Some(p) = project.or_else(last) {
            app.open_project(&p);
        }
        app
    }

    pub(crate) fn blank() -> Self {
        Self {
            open: None,
            selected: None,
            also: Vec::new(),
            guides: Vec::new(),
            marquee: None,
            all_devices: false,
            player: None,
            matnodes: None,
            spacing_drag: None,
            also_of: None,
            preset: 0,
            textures: HashMap::new(),
            resolutions: BTreeMap::new(),
            conflicts: Vec::new(),
            divergences: Vec::new(),
            owner: String::new(),
            recent: Vec::new(),
            save_error: None,
            toasts: Vec::new(),
            jobs: Jobs::new(2),
            job_kinds: Vec::new(),
            uploading: false,
            studio_uploads: Default::default(),
            palette: None,
            left_tab: LeftTab::Toolbox,
            code: Default::default(),
            settings: Default::default(),
            show_settings: false,
            scale: None,
            library: None,
            library_query: String::new(),
            library_move: None,
            drag: None,
            show_fidelity: true,
            tab: Tab::Home,
            tool: Tool::Select,
            show: Show { explorer: true, properties: true, left: true, output: true },
            zoom: 1.0,
            pan: egui::Vec2::ZERO,
            view_scale: 1.0,
            screen_rect: egui::Rect::NOTHING,
            port: DEFAULT_PORT,
            #[cfg(test)]
            themed: false,
            grid: false,
            snap: 1,
            live: false,
            live_sent: None,
            live_next: Instant::now(),
            explorer_filter: String::new(),
            prop_filter: String::new(),
            collapsed: HashSet::new(),
            renaming: None,
            reveal: false,
            focus_text: false,
            log: VecDeque::new(),
            plugin: crate::studio::installed_plugin(),
            scenario: None,
            long_text: false,
            findings: None,
            figma: None,
            inputs: Default::default(),
            png: false,
            graphics: Vec::new(),
            scenes: Vec::new(),
            anims: Vec::new(),
            videos: Vec::new(),
            active: None,
            images: Default::default(),
            brush: Default::default(),
            ginputs: Default::default(),
            meshes: Default::default(),
            sinputs: Default::default(),
            ainputs: Default::default(),
            vinputs: Default::default(),
            assist: Default::default(),
            team: Default::default(),
            fx: Default::default(),
            snap3: (0.5, 15.0),
            grid3: true,
            waiting: Vec::new(),
            upload_state: None,
            recorder: None,
            extensions: None,
        }
    }

    pub fn toast(&mut self, text: impl Into<String>, error: bool) {
        let text = text.into();
        self.log.push_back((text.clone(), error));
        if self.log.len() > 300 {
            self.log.pop_front();
        }
        self.toasts.push(Toast { text, error, at: Instant::now() });
    }

    pub fn open_project(&mut self, dir: &Path) {
        // Release the current project (and its lock) first.
        self.save();
        // Graphics share the lock.
        self.graphics.clear();
        self.scenes.clear();
        self.anims.clear();
        self.videos.clear();
        self.show_graphic(None);
        self.ginputs.reset();
        self.waiting.clear();
        self.upload_state = None;
        self.open = None;
        self.scenario = None;
        self.findings = None;
        self.figma = None;
        match EditSession::open(dir) {
            Ok((s, recovery)) => {
                let project = &s.project;
                if let Ok(cat) = creativity_assets::Catalog::open(project) {
                    // Register originals referenced by the document (e.g. template icons).
                    for id in s.doc.walk() {
                        if let Some(rel) = &s.doc.nodes[&id].meta.local_image {
                            let _ = cat.register(project, rel);
                        }
                    }
                }
                let (bridge, bridge_error) =
                    match Bridge::start(BridgeConfig { port: self.port, project_id: project.manifest.project_id.clone(), project_name: project.manifest.name.clone(), journal_dir: Some(project.root.join("journal")) }) {
                        Ok(b) => (Some(b), None),
                        Err(e) => (None, Some(e)),
                    };
                self.open = Some(Open { s, recovery, last_change: Instant::now(), bridge, bridge_error, view: Default::default() });
                self.selected = None;
                self.live = false;
                self.live_sent = None;
                self.collapsed.clear();
                self.renaming = None;
                self.fit();
                self.textures.clear();
                self.resolutions.clear();
                self.conflicts.clear();
                self.divergences.clear();
                self.library = None;
                self.load_graphics();
                self.load_scenes();
                self.load_anims();
                self.load_videos();
                self.remember_recent(dir);
                self.toast(format!("Proyecto abierto: {}", dir.display()), false);
            }
            Err(LockError::Busy(_)) => self.toast("Ese proyecto ya está abierto en otra ventana de Creativity", true),
            Err(LockError::Io(e)) => self.toast(format!("No se pudo abrir «{}»: {}", dir.display(), explain_error(&e)), true),
        }
    }

    /// Put a folder first in the recent list (no repeats, at most 8).
    pub fn remember_recent(&mut self, dir: &Path) {
        let dir = dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf());
        let dir = crate::app::strip_verbatim(dir);
        self.recent.retain(|p| p != &dir);
        self.recent.insert(0, dir);
        self.recent.truncate(8);
    }

    /// Recent folders that still hold a project.
    pub fn recent_projects(&self) -> Vec<PathBuf> {
        self.recent.iter().filter(|p| p.join("creativity.json").exists()).cloned().collect()
    }

    pub fn resolve_recovery(&mut self, recover: bool) {
        if let Some(o) = &self.open {
            o.view.take();
        }
        for i in 0..self.graphics.len() {
            let g = &mut self.graphics[i];
            if g.recovery.take().is_none() {
                continue;
            }
            g.last_change = Instant::now();
            if !recover {
                g.s.discard_recovery();
            } else if let Err(e) = g.s.recover() {
                let name = g.s.doc.name.clone();
                self.toast(format!("No se pudo recuperar «{name}»: {e}"), true);
            }
        }
        for i in 0..self.scenes.len() {
            let sp = &mut self.scenes[i];
            if sp.recovery.take().is_none() {
                continue;
            }
            sp.last_change = Instant::now();
            sp.recheck();
            if !recover {
                sp.s.discard_recovery();
            } else if let Err(e) = sp.s.recover() {
                let name = sp.s.doc.name.clone();
                self.toast(format!("No se pudo recuperar «{name}»: {e}"), true);
            }
        }
        for i in 0..self.anims.len() {
            let a = &mut self.anims[i];
            if a.recovery.take().is_none() {
                continue;
            }
            a.last_change = Instant::now();
            if !recover {
                a.s.discard_recovery();
            } else if let Err(e) = a.s.recover() {
                let name = a.s.doc.name.clone();
                self.toast(format!("No se pudo recuperar «{name}»: {e}"), true);
            }
        }
        for i in 0..self.videos.len() {
            let v = &mut self.videos[i];
            if v.recovery.take().is_none() {
                continue;
            }
            v.last_change = Instant::now();
            if !recover {
                v.s.discard_recovery();
            } else if let Err(e) = v.s.recover() {
                let name = v.s.doc.name.clone();
                self.toast(format!("No se pudo recuperar «{name}»: {e}"), true);
            }
        }
        let Some(o) = &mut self.open else { return };
        if o.recovery.take().is_none() {
            return;
        }
        if recover {
            match o.s.recover() {
                Ok(n) => {
                    o.last_change = Instant::now();
                    self.toast(format!("Recuperados {n} cambios de la sesión interrumpida"), false);
                }
                Err(e) => self.toast(format!("No se pudo recuperar: {e}"), true),
            }
        } else {
            o.s.discard_recovery();
            self.toast("Cambios descartados (se guardó una copia en journal/)", false);
        }
    }

    pub fn new_project_dialog(&mut self) {
        let Some(dir) = rfd::FileDialog::new().set_title("Carpeta vacía para el nuevo proyecto").pick_folder() else {
            return;
        };
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or("Proyecto").to_string();
        let result = (|| -> Result<(), String> {
            let mut p = Project::create(&dir, &name).map_err(|e| e.to_string())?;
            let doc = creativity_roblox::hud_template(p.manifest.project_id.clone());
            let icon = p.resolve(creativity_roblox::ABILITY_ICON_PATH).map_err(|e| e.to_string())?;
            std::fs::write(icon, creativity_assets::png::ability_icon_png()).map_err(|e| e.to_string())?;
            creativity_assets::Catalog::open(&p)?.register(&p, creativity_roblox::ABILITY_ICON_PATH)?;
            p.add_document(&doc).map_err(|e| e.to_string())
        })();
        match result {
            Ok(()) => self.open_project(&dir),
            Err(e) => self.toast(format!("No se pudo crear el proyecto: {e}"), true),
        }
    }

    /// Show a left panel and the ribbon tab it belongs to.
    pub fn show_left(&mut self, t: LeftTab) {
        self.show.left = true;
        self.left_tab = t;
        self.tab = crate::shell::tab_for(t);
    }

    /// Save, copy the project to an empty folder and continue in the copy.
    pub fn save_copy_dialog(&mut self) {
        if self.open.is_none() {
            return;
        }
        let Some(dir) = rfd::FileDialog::new().set_title("Carpeta vacía para la copia del proyecto").pick_folder() else {
            return;
        };
        self.save_copy_to(&dir);
    }

    /// The selected objects of the interface, primary first.
    pub fn selection(&self) -> Vec<NodeId> {
        let Some(p) = &self.selected else { return Vec::new() };
        let mut v = vec![p.clone()];
        if self.also_of.as_ref() == Some(p) {
            let doc = self.doc();
            for i in &self.also {
                if !v.contains(i) && doc.is_none_or(|d| d.contains(i)) {
                    v.push(i.clone());
                }
            }
        }
        v
    }

    /// Ctrl+click: add an object to the selection, or take it out.
    pub fn toggle_selected(&mut self, id: NodeId) {
        let mut all = self.selection();
        match all.iter().position(|x| *x == id) {
            Some(i) => {
                all.remove(i);
            }
            None => all.push(id),
        }
        self.selected = all.first().cloned();
        self.also = all.into_iter().skip(1).collect();
        self.also_of = self.selected.clone();
    }

    pub fn save_copy_to(&mut self, dir: &Path) {
        self.save();
        let Some(o) = &self.open else { return };
        // What could not be saved here goes straight into the copy.
        let copied = o.s.project.copy_to(dir).and_then(|()| {
            let sessions = std::iter::once(&o.s)
                .chain(self.graphics.iter().map(|g| &g.s))
                .chain(self.scenes.iter().map(|x| &x.s))
                .chain(self.anims.iter().map(|x| &x.s))
                .chain(self.videos.iter().map(|x| &x.s));
            let copy = creativity_document::Project::open(dir)?;
            for s in sessions.filter(|s| s.dirty()) {
                copy.save_document(&s.doc)?;
            }
            Ok(())
        });
        match copied {
            Ok(()) => self.open_project(dir),
            Err(creativity_core::Error::Validation(m)) => self.toast(format!("No se pudo copiar el proyecto: {m}"), true),
            Err(e) => self.toast(format!("No se pudo copiar el proyecto: {}", explain_error(&e)), true),
        }
    }

    pub fn open_project_dialog(&mut self) {
        if let Some(dir) = rfd::FileDialog::new().set_title("Abrir proyecto de Creativity").pick_folder() {
            self.open_project(&dir);
        }
    }

    /// Run a command through the shared history. Property edits made while a
    /// simulated state is active go to that state.
    pub fn exec(&mut self, cmd: Command) {
        self.exec_coalesced(cmd, None);
    }

    pub fn exec_coalesced(&mut self, cmd: Command, key: Option<&str>) {
        let cmd = match (&self.scenario, self.doc()) {
            (Some(s), Some(d)) => into_scenario(d, s, &cmd).unwrap_or(cmd),
            _ => cmd,
        };
        self.exec_document_coalesced(cmd, key);
    }

    /// Change the document itself, whatever state is being shown.
    pub fn exec_document(&mut self, cmd: Command) {
        self.exec_document_coalesced(cmd, None);
    }

    pub fn exec_document_coalesced(&mut self, cmd: Command, key: Option<&str>) {
        let Some(o) = &mut self.open else { return };
        if o.recovery.is_some() {
            return;
        }
        let recorded = self.recorder.is_some().then(|| cmd.clone());
        match o.s.execute(cmd, key, "ui") {
            Ok(()) => {
                o.last_change = Instant::now();
                if let (Some(r), Some(c)) = (&mut self.recorder, recorded) {
                    r.record(&c, key);
                }
            }
            Err(e) => {
                let msg = format!("No se pudo aplicar: {e}");
                self.toast(msg, true);
            }
        }
        if let Some(sel) = &self.selected {
            if !self.open.as_ref().is_some_and(|o| o.s.doc.contains(sel)) {
                self.selected = None;
            }
        }
    }

    pub fn undo(&mut self) {
        if self.sp().is_some() {
            return self.s_undo(false);
        }
        if self.an().is_some() {
            return self.a_undo(false);
        }
        if self.vd().is_some() {
            return self.v_undo(false);
        }
        if self.active.is_some() {
            return self.g_undo(false);
        }
        if let Some(o) = &mut self.open {
            if let Ok(Some(l)) = o.s.undo("ui") {
                o.last_change = Instant::now();
                self.toast(format!("Deshecho: {l}"), false);
            }
        }
        self.fix_selection();
    }

    pub fn redo(&mut self) {
        if self.sp().is_some() {
            return self.s_undo(true);
        }
        if self.an().is_some() {
            return self.a_undo(true);
        }
        if self.vd().is_some() {
            return self.v_undo(true);
        }
        if self.active.is_some() {
            return self.g_undo(true);
        }
        if let Some(o) = &mut self.open {
            if let Ok(Some(l)) = o.s.redo("ui") {
                o.last_change = Instant::now();
                self.toast(format!("Rehecho: {l}"), false);
            }
        }
        self.fix_selection();
    }

    fn fix_selection(&mut self) {
        if let (Some(sel), Some(o)) = (&self.selected, &self.open) {
            if !o.s.doc.contains(sel) {
                self.selected = None;
            }
        }
        // An undone state cannot stay active.
        let gone = |s: &String| self.doc().is_none_or(|d| !d.design.scenarios.iter().any(|x| &x.name == s));
        if self.scenario.as_ref().is_some_and(gone) {
            self.scenario = None;
        }
    }

    pub fn save(&mut self) {
        self.save_inner(false);
    }

    /// `auto`: an autosave, which stays quiet about an error already shown.
    fn save_inner(&mut self, auto: bool) {
        crate::fxpanel::save_if_dirty(self);
        let mut errors = Vec::new();
        let docs = self.graphics.iter_mut().map(|g| (&mut g.s, g.recovery.is_some())).chain(self.scenes.iter_mut().map(|s| (&mut s.s, s.recovery.is_some())));
        let docs = docs.chain(self.anims.iter_mut().map(|a| (&mut a.s, a.recovery.is_some()))).chain(self.videos.iter_mut().map(|v| (&mut v.s, v.recovery.is_some())));
        for (s, waits) in docs {
            if !waits && s.dirty() {
                if let Err(e) = s.save() {
                    errors.push(format!("No se pudo guardar «{}»: {}", s.doc.name, explain_error(&e)));
                }
            }
        }
        if let Some(o) = &mut self.open {
            if o.recovery.is_none() && o.s.dirty() {
                if let Err(e) = o.s.save() {
                    errors.push(format!("No se pudo guardar: {}. Los cambios siguen a salvo en el diario de recuperación; usa Archivo → Guardar una copia para guardarlos en otra carpeta", explain_error(&e)));
                }
            }
        }
        if errors.is_empty() {
            self.save_error = None;
            return;
        }
        let said = errors.join("\n");
        let repeat = self.save_error.as_ref().is_some_and(|(m, _)| m == &said);
        self.save_error = Some((said, Instant::now()));
        if !(auto && repeat) {
            for e in errors {
                self.toast(e, true);
            }
        }
    }

    /// Autosave shortly after the last change (atomic write).
    pub fn autosave(&mut self) {
        if !self.settings.autosave {
            return;
        }
        let wait = Duration::from_millis(800);
        let due = self.open.as_ref().is_some_and(|o| o.s.dirty() && o.recovery.is_none() && o.last_change.elapsed() > wait);
        let graphic = self.graphics.iter().any(|g| g.s.dirty() && g.recovery.is_none() && g.last_change.elapsed() > wait);
        let scene = self.scenes.iter().any(|s| s.s.dirty() && s.recovery.is_none() && s.drag.is_none() && s.last_change.elapsed() > wait);
        let anim = self.anims.iter().any(|a| a.s.dirty() && a.recovery.is_none() && a.drag.is_none() && a.last_change.elapsed() > wait);
        let video = self.videos.iter().any(|v| v.s.dirty() && v.recovery.is_none() && v.last_change.elapsed() > wait);
        // After a failure, try again every 10 s rather than every frame.
        let backoff = self.save_error.as_ref().is_some_and(|(_, at)| at.elapsed() < Duration::from_secs(10));
        if (due || graphic || scene || anim || video) && !backoff {
            self.save_inner(true);
        }
    }

    pub fn insert(&mut self, class: &str) {
        if self.sp().is_some() {
            return self.s_insert(class);
        }
        if self.an().is_some() || self.vd().is_some() {
            return;
        }
        if self.active.is_some() {
            return self.g_insert(class);
        }
        let Some(o) = &self.open else { return };
        // Parent: the selection if it can hold children, else the first ScreenGui.
        let sel_parent = self.selected.as_ref().and_then(|s| o.s.doc.get(s)).and_then(|n| if creativity_roblox::class_spec(&n.class).is_some_and(|c| !c.modifier) { Some(n.id.clone()) } else { n.parent.clone() });
        let parent = sel_parent.or_else(|| o.s.doc.roots.first().cloned());
        let mut node = Node::new(class, class);
        if creativity_roblox::is_gui_object(class) {
            node = node
                .prop("Position", Value::UDim2(creativity_core::UDim2::from_offset(40, 40)))
                .prop("Size", Value::UDim2(layout::default_size(class)))
                .prop("BackgroundColor3", Value::Color3(creativity_core::Color3::rgb8(60, 64, 80)));
        }
        match class {
            "TextLabel" | "TextButton" => {
                node = node
                    .prop("Text", Value::String(if class == "TextButton" { "Botón".into() } else { "Texto".into() }))
                    .prop("TextColor3", Value::Color3(creativity_core::Color3::rgb8(255, 255, 255)))
                    .prop("TextSize", Value::Number(18.0))
            }
            "UICorner" => node = node.prop("CornerRadius", Value::UDim(creativity_core::UDim { scale: 0.0, offset: 8 })),
            "UIStroke" => node = node.prop("Thickness", Value::Number(2.0)).prop("Color", Value::Color3(creativity_core::Color3::rgb8(255, 255, 255))),
            "ScreenGui" => node = node.prop("ResetOnSpawn", Value::Bool(false)),
            _ => {}
        }
        let parent = if class == "ScreenGui" { None } else { parent };
        let parent_class = parent.as_ref().and_then(|p| o.s.doc.get(p)).map(|p| p.class.clone());
        if let Some(Err(e)) = creativity_roblox::class_spec(class).map(|c| c.check_parent(parent_class.as_deref())) {
            let hint = if parent_class.is_none() { "Crea primero un ScreenGui" } else { "Selecciona antes un Frame, texto o imagen" };
            self.toast(format!("{e}. {hint}."), true);
            return;
        }
        let id = node.id.clone();
        if let Some(p) = &parent {
            self.collapsed.remove(p);
        }
        self.exec_document(Command::CreateNode { node, parent, index: None });
        self.selected = self.open.as_ref().filter(|o| o.s.doc.contains(&id)).map(|_| id);
        self.reveal = true;
    }

    pub fn delete_selected(&mut self) {
        if self.sp().is_some() {
            return self.s_delete();
        }
        if self.an().is_some() {
            return self.a_delete();
        }
        if self.vd().is_some() {
            return self.v_delete(false);
        }
        if self.active.is_some() {
            return self.g_delete();
        }
        if let Some(id) = self.selected.take() {
            self.exec(Command::DeleteNode { id });
        }
    }

    pub fn can_reparent(&self, id: &NodeId, parent: &NodeId) -> bool {
        let Some(d) = self.open.as_ref().map(|o| &o.s.doc) else {
            return false;
        };
        let (Some(n), Some(p)) = (d.get(id), d.get(parent)) else {
            return false;
        };
        id != parent && n.parent.as_ref() != Some(parent) && !d.is_ancestor(id, parent) && creativity_roblox::class_spec(&n.class).is_some_and(|c| c.check_parent(Some(&p.class)).is_ok())
    }

    /// Move one place among its siblings.
    pub fn reorder(&mut self, id: &NodeId, down: bool) {
        let Some(o) = &self.open else { return };
        let Some(parent) = o.s.doc.get(id).map(|n| n.parent.clone()) else {
            return;
        };
        let sib = o.s.doc.children_of(parent.as_ref());
        let Some(i) = sib.iter().position(|c| c == id) else {
            return;
        };
        let to = if down { i + 1 } else { i.wrapping_sub(1) };
        if to < sib.len() {
            self.exec(Command::Reparent { id: id.clone(), parent, index: Some(to) });
        }
    }

    pub fn fit(&mut self) {
        if let Some(sp) = self.sp_mut() {
            sp.fit = true;
            return;
        }
        if let Some(a) = self.an_mut() {
            a.fit = true;
            return;
        }
        if self.vd().is_some() {
            return self.v_fit();
        }
        if let Some(g) = self.g_mut() {
            g.fit = true;
            return;
        }
        self.zoom = 1.0;
        self.pan = egui::Vec2::ZERO;
    }

    pub fn target(&self) -> Option<creativity_bridge::SessionInfo> {
        self.open.as_ref()?.bridge.as_ref()?.sessions().into_iter().find(|s| s.is_target)
    }

    pub fn toggle_live(&mut self) {
        self.live = !self.live;
        self.live_sent = None;
        let msg = match (self.live, self.target().is_some()) {
            (false, _) => "En vivo desactivado",
            (true, true) => "En vivo: cada cambio se envía a Studio",
            (true, false) => "En vivo activado: empezará al conectar Studio",
        };
        self.toast(msg, false);
    }

    /// Send pending edits when live sync is on and Studio can take them.
    fn live_sync(&mut self) {
        if !self.live || Instant::now() < self.live_next {
            return;
        }
        let Some(t) = self.target() else { return };
        let Some(o) = &self.open else { return };
        let mark = (t.session_id.clone(), self.marks());
        let idle = self.scenes.iter().map(|s| s.last_change).chain([o.last_change]).map(|t| t.elapsed().as_millis()).min().unwrap_or(0);
        if o.recovery.is_some()
            || self.scenes.iter().any(|s| s.recovery.is_some() || s.drag.is_some())
            || !crate::edit::live_ready(true, t.connected, &t.status, self.live_sent.as_ref() == Some(&mark), idle, self.conflicts.len())
        {
            return;
        }
        self.live_next = Instant::now() + Duration::from_millis(500);
        if self.send_with(Policy::Merge, true) {
            self.live_sent = Some(mark);
        }
    }

    /// Duplicate the selected subtree with fresh ids (never reuses identity).
    pub fn duplicate_selected(&mut self) {
        if self.sp().is_some() {
            return self.s_duplicate();
        }
        if self.an().is_some() {
            return self.a_duplicate();
        }
        if self.vd().is_some() {
            return self.v_duplicate();
        }
        if self.active.is_some() {
            return self.g_duplicate();
        }
        let Some(o) = &self.open else { return };
        let Some(sel) = self.selected.clone() else {
            return;
        };
        let d = &o.s.doc;
        let parent = d.get(&sel).and_then(|n| n.parent.clone());
        let (id, mut cmds) = creativity_ui_editor::ops::duplicate(d, &sel, parent, None);
        if let Some(Command::CreateNode { node: n, .. }) = cmds.first_mut() {
            n.name = format!("{} copia", n.name);
            if let Some(Value::UDim2(mut p)) = n.get("Position").cloned() {
                p.x.offset += 16;
                p.y.offset += 16;
                n.properties.insert("Position".into(), Value::UDim2(p));
            }
        }
        self.exec_document(Command::Group { label: "Duplicar".into(), commands: cmds });
        self.select(id);
    }

    pub fn import_image(&mut self, node: NodeId) {
        let Some(file) = rfd::FileDialog::new().add_filter("Imagen", &["png", "jpg", "jpeg"]).pick_file() else {
            return;
        };
        let Some(o) = &self.open else { return };
        let imported = creativity_assets::Catalog::open(&o.s.project).and_then(|c| c.import(&o.s.project, &file)).map(|(a, _)| a.rel_path);
        self.library = None;
        match imported {
            Ok(rel) => {
                let mut meta = o.s.doc.nodes[&node].meta.clone();
                meta.local_image = Some(rel.clone());
                meta.graphic = None;
                self.textures.remove(&rel);
                self.exec(Command::Group { label: "Importar imagen".into(), commands: vec![Command::SetMeta { id: node.clone(), meta }, Command::SetProperty { id: node, property: "Image".into(), value: None }] });
            }
            Err(e) => self.toast(format!("No se pudo importar: {e}"), true),
        }
    }

    pub fn start_upload(&mut self, node: NodeId) {
        let Some(rel) = self.doc().and_then(|d| d.get(&node)?.meta.local_image.clone()) else {
            return;
        };
        self.upload_file(&rel, Some(node));
    }

    pub fn upload_file(&mut self, local: &str, node: Option<NodeId>) {
        let Some(o) = &self.open else { return };
        let Some(owner) = Owner::parse(self.owner.trim()) else {
            self.toast("Indica el propietario como user:<id> o group:<id>", true);
            return;
        };
        let Some(key) = creativity_assets::api_key() else {
            self.toast("Falta la API key de Open Cloud: ejecuta `creativity-cli set-key` o define CREATIVITY_ROBLOX_API_KEY", true);
            return;
        };
        let file = Path::new(local).file_stem().and_then(|s| s.to_str()).unwrap_or("imagen").to_string();
        let name = node.as_ref().and_then(|n| o.s.doc.get(n)).map_or(file, |n| n.name.clone());
        let rel = local.to_string();
        let local = rel.clone();
        let root = o.s.project.root.clone();
        self.uploading = true;
        let id = self.jobs.spawn(format!("Subir {name}"), move |ctx| {
            ctx.progress(0.1, "preparando")?;
            let p = Project::open(&root).map_err(|e| e.to_string())?;
            ctx.progress(0.3, "subiendo a Open Cloud")?;
            let o = creativity_assets::upload_image(&p, &local, &owner, &key, &name)?;
            Ok(format!("{}|{}", o.link().asset_id, matches!(o, UploadOutcome::Cached(_))))
        });
        self.job_kinds.push((id, JobKind::Upload { rel, node }));
    }

    /// Apply results of finished jobs (on the UI thread, through commands).
    pub fn poll_jobs(&mut self) {
        let finished: Vec<(JobId, JobState)> = self.job_kinds.iter().filter_map(|(id, _)| self.jobs.get(*id).filter(|j| j.state.finished()).map(|j| (*id, j.state))).collect();
        for (id, state) in finished {
            let pos = self.job_kinds.iter().position(|(j, _)| *j == id).unwrap();
            let (_, kind) = self.job_kinds.remove(pos);
            match (kind, state) {
                (JobKind::Upload { rel, node }, JobState::Done { message }) => {
                    self.uploading = false;
                    let (asset, cached) = message.split_once('|').unwrap_or((&message, "false"));
                    // Every image with this file shows the same picture.
                    let image = Value::Content(format!("rbxassetid://{asset}"));
                    let commands: Vec<Command> = self.doc().map_or(Vec::new(), |d| {
                        let same = |n: &Node| n.meta.local_image.as_deref() == Some(&rel) && (node.as_ref() == Some(&n.id) || n.meta.graphic.is_some());
                        d.nodes.values().filter(|n| same(n) && n.get("Image") != Some(&image)).map(|n| Command::SetProperty { id: n.id.clone(), property: "Image".into(), value: Some(image.clone()) }).collect()
                    });
                    if !commands.is_empty() {
                        self.exec_document(Command::Group { label: "Asignar imagen publicada".into(), commands });
                    }
                    if self.waiting.contains(&rel) {
                        let ids: Vec<DocumentId> = self.graphics.iter().map(|g| g.id().clone()).collect();
                        self.update_uses(&ids);
                    }
                    self.upload_state = None;
                    self.sinputs.report = None;
                    self.library = None;
                    self.toast(format!("Imagen {}: rbxassetid://{asset}", if cached == "true" { "reutilizada" } else { "subida" }), false);
                }
                (JobKind::Upload { .. }, JobState::Failed { error }) => {
                    self.uploading = false;
                    self.toast(format!("Subida fallida: {error}"), true);
                }
                (JobKind::Upload { .. }, _) => self.uploading = false,
                (JobKind::Meshes, JobState::Done { message }) => {
                    self.uploading = false;
                    let bridge = self.open.as_ref().and_then(|o| o.bridge.clone()).ok_or("no hay conexión con Studio".to_string());
                    let asked = message.parse().map_err(|_| "Roblox no devolvió el modelo".to_string()).and_then(|id: u64| bridge?.resolve_models(&[id]));
                    match asked {
                        Ok(()) => self.toast("Mallas subidas. El plugin está leyendo sus identificadores.", false),
                        Err(e) => self.toast(format!("Mallas subidas, pero {e}. Conecta Studio y vuelve a pulsar Subir mallas: no se suben dos veces."), true),
                    }
                }
                (JobKind::Meshes, JobState::Failed { error }) => {
                    self.uploading = false;
                    self.toast(format!("Subida fallida: {error}"), true);
                }
                (JobKind::Meshes, _) => self.uploading = false,
                (JobKind::Export, JobState::Done { message }) => {
                    self.graphics.iter_mut().for_each(|g| g.built());
                    self.toast(format!("Exportado: {message}"), false);
                }
                (JobKind::Export, JobState::Failed { error }) => self.toast(format!("Exportación fallida: {error}"), true),
                (JobKind::Export, _) => {}
                (JobKind::VideoImport(after), JobState::Done { message }) => self.v_imported(&message, after),
                (JobKind::VideoImport(_), JobState::Failed { error }) => self.toast(format!("No se pudo importar: {error}"), true),
                (JobKind::VideoImport(_), _) => self.toast("Importación cancelada", false),
                (JobKind::VideoOut, JobState::Done { message }) => self.toast(format!("Listo: {message}"), false),
                (JobKind::VideoOut, JobState::Failed { error }) => self.toast(format!("No se pudo exportar: {error}"), true),
                (JobKind::VideoOut, _) => self.toast("Exportación cancelada: no queda nada a medias", false),
                (JobKind::Assist { node }, state) => crate::assist::finished(self, node, state),
            }
        }
    }

    /// "Enviar a Studio".
    pub fn send(&mut self, policy: Policy) {
        self.send_with(policy, false);
    }

    /// Returns whether the bridge accepted the request. `quiet` skips routine toasts.
    fn send_with(&mut self, policy: Policy, quiet: bool) -> bool {
        let Some(o) = &self.open else { return false };
        let Some(b) = o.bridge.clone() else {
            return false;
        };
        let (doc, report) = match self.gather() {
            Ok(g) => g,
            Err(e) => {
                self.toast(format!("No se pudo preparar el envío: {e}"), true);
                return false;
            }
        };
        match b.send(&doc, policy, &self.resolutions) {
            Ok(plan) => {
                self.conflicts = plan.conflicts;
                self.divergences = plan.divergences;
                let adopt = plan.adopt;
                let sent = plan.batch.map(|b| b.operations.len());
                if !adopt.is_empty() {
                    self.adopt(adopt);
                }
                if !quiet && !report.complete() {
                    let (m, t) = (report.meshes.len(), report.textures.len());
                    self.toast(format!("Sin enviar: {m} mallas y {t} texturas sin publicar, {} problemas. Mira el panel Escenas.", report.problems.len()), true);
                }
                match sent {
                    Some(n) => {
                        self.resolutions.clear();
                        if !quiet {
                            self.toast(format!("Enviado a Studio: {n} operaciones"), false)
                        }
                    }
                    None if !self.conflicts.is_empty() => self.toast(format!("{} conflictos: elige qué conservar", self.conflicts.len()), true),
                    None if quiet => {}
                    None => self.toast("Studio ya está al día", false),
                }
                true
            }
            Err(e) => {
                if !quiet {
                    self.toast(e, true);
                }
                false
            }
        }
    }

    pub fn export_rbxmx(&mut self) {
        if self.open.is_none() {
            return;
        }
        let Some(path) = rfd::FileDialog::new().add_filter("Modelo Roblox", &["rbxmx"]).set_file_name("CreativityHUD.rbxmx").save_file() else {
            return;
        };
        let (doc, report) = match self.gather() {
            Ok(g) => g,
            Err(e) => return self.toast(format!("No se pudo exportar: {e}"), true),
        };
        let missing = report.meshes.len() + report.textures.len() + report.problems.len();
        let id = self.jobs.spawn("Exportar .rbxmx", move |ctx| {
            ctx.progress(0.2, "serializando")?;
            let (bytes, warnings) = creativity_roblox::export_rbxmx(&doc)?;
            ctx.progress(0.8, "escribiendo")?;
            creativity_document::write_atomic(&path, &bytes).map_err(|e| e.to_string())?;
            let left = if missing > 0 { format!(", {missing} mallas y texturas sin publicar omitidas") } else { String::new() };
            Ok(format!("{} ({} avisos{left})", path.display(), warnings.len()))
        });
        self.job_kinds.push((id, JobKind::Export));
    }

    /// History of the document being shown.
    pub fn history(&self) -> Option<&creativity_commands::History> {
        if let Some(sp) = self.sp() {
            return Some(&sp.s.history);
        }
        if let Some(a) = self.an() {
            return Some(&a.s.history);
        }
        if let Some(v) = self.vd() {
            return Some(&v.s.history);
        }
        match self.g() {
            Some(g) => Some(&g.s.history),
            None => self.open.as_ref().map(|o| &o.s.history),
        }
    }

    pub fn any_selected(&self) -> bool {
        if let Some(sp) = self.sp() {
            return !sp.sel.is_empty();
        }
        if let Some(a) = self.an() {
            return !a.sel.is_empty();
        }
        if let Some(v) = self.vd() {
            return !v.sel.is_empty();
        }
        self.g().map_or(self.selected.is_some(), |g| !g.sel.is_empty())
    }

    pub fn dirty(&self) -> bool {
        self.open.as_ref().is_some_and(|o| o.s.dirty())
            || self.graphics.iter().any(|g| g.s.dirty())
            || self.scenes.iter().any(|s| s.s.dirty())
            || self.anims.iter().any(|a| a.s.dirty())
            || self.videos.iter().any(|v| v.s.dirty())
    }

    pub fn texture(&mut self, ctx: &egui::Context, rel: &str) -> Option<egui::TextureHandle> {
        if let Some(t) = self.textures.get(rel) {
            return Some(t.clone());
        }
        let o = self.open.as_ref()?;
        let t = crate::png::load(ctx, &o.s.project, rel)?;
        self.textures.insert(rel.to_string(), t.clone());
        Some(t)
    }
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("owner", self.owner.clone());
        storage.set_string("settings", serde_json::to_string(&self.settings).unwrap_or_default());
        storage.set_string("recent_projects", serde_json::to_string(&self.recent).unwrap_or_default());
        if let Some(o) = &self.open {
            storage.set_string("last_project", o.s.project.root.display().to_string());
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save();
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.png) {
            self.export_png(frame);
        }
        self.frame(ui);
    }
}

/// A property-only command recorded inside a scenario; `None` for the rest.
fn into_scenario(doc: &Document, scenario: &str, cmd: &Command) -> Option<Command> {
    fn leaves<'a>(c: &'a Command, out: &mut Vec<&'a Command>) -> bool {
        match c {
            Command::Group { commands, .. } => commands.iter().all(|c| leaves(c, out)),
            Command::SetProperty { .. } => {
                out.push(c);
                true
            }
            _ => false,
        }
    }
    let mut list = Vec::new();
    if !leaves(cmd, &mut list) {
        return None;
    }
    let mut tmp = doc.clone();
    for c in list {
        if let Command::SetProperty { id, property, value } = c {
            let step = creativity_ui_editor::ops::set_in_scenario(&tmp, scenario, id, property, value.clone());
            step.apply(&mut tmp).ok()?;
        }
    }
    Some(Command::Group { label: format!("{} en {scenario}", cmd.label()), commands: vec![Command::SetDesign { design: tmp.design }] })
}

impl App {
    fn export_png(&mut self, frame: &eframe::Frame) {
        let Some(doc) = self.view_doc() else { return };
        let doc = if self.long_text { std::rc::Rc::new(creativity_ui_editor::rehearsal::pseudo_view(&doc)) } else { doc };
        let (Some(o), Some(gl)) = (&self.open, frame.gl()) else {
            return;
        };
        let (_, w, h) = PRESETS[self.preset];
        let state = self.scenario.as_deref().unwrap_or("base");
        let clean = |s: &str| s.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).take(40).collect::<String>();
        let path = o.s.project.root.join("exports").join(format!("{}-{}-{w}x{h}.png", clean(&o.s.doc.name), clean(state)));
        match crate::png::export(gl, &doc, &o.s.project, w as u32, h as u32, &path) {
            Ok(()) => self.toast(format!("Imagen guardada en {}", path.display()), false),
            Err(e) => self.toast(format!("No se pudo exportar el PNG: {e}"), true),
        }
    }

    pub(crate) fn frame(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        if self.scale != Some(self.settings.ui_scale) {
            ctx.set_zoom_factor(self.settings.ui_scale);
            self.scale = Some(self.settings.ui_scale);
        }
        crate::settings::window(self, &ctx);
        self.poll_jobs();
        self.poll_meshes();
        self.poll_studio_images();
        self.poll_animation();
        self.autosave();
        self.shortcuts(&ctx);
        self.a_tick(&ctx);
        self.v_tick(&ctx);
        if self.open.is_some() {
            self.v_dropped(&ctx);
        }
        if ctx.input(|i| i.pointer.any_released()) {
            if let Some(o) = &mut self.open {
                o.s.history.seal();
            }
            if let Some(g) = self.g_mut() {
                g.s.history.seal();
            }
            if let Some(sp) = self.sp_mut() {
                sp.s.history.seal();
            }
            if let Some(a) = self.an_mut() {
                a.s.history.seal();
            }
            if let Some(v) = self.vd_mut() {
                v.s.history.seal();
            }
        }

        self.live_sync();
        ribbon::top(self, ui);

        if self.open.is_none() {
            egui::CentralPanel::default().show(ui, |ui| self.welcome(ui));
            crate::shell::palette(self, &ctx);
            self.draw_toasts(&ctx);
            return;
        }

        ribbon::status_bar(self, ui);
        let dock = || egui::Frame::new().fill(theme::BG);
        if self.show.left {
            {
                // Code reads better wide; it keeps its own width.
                let code = self.left_tab == LeftTab::Code;
                egui::Panel::left(if code { "left_code" } else { "left" }).default_size(if code { 520.0 } else { 250.0 }).size_range(200.0..=if code { 900.0 } else { 420.0 })
            }
            .resizable(true)
            .frame(dock())
            .show(ui, |ui| crate::shell::left(self, ui));
        }
        if self.show.explorer || self.show.properties {
            egui::Panel::right("right").default_size(310.0).size_range(240.0..=520.0).resizable(true).frame(dock()).show(ui, |ui| {
                if self.show.explorer && self.show.properties {
                    egui::Panel::bottom("props").default_size(ui.available_height() * 0.56).min_size(120.0).resizable(true).frame(dock()).show(ui, |ui| crate::inspector::panel(self, ui));
                    crate::shell::explorer_panel(self, ui);
                } else if self.show.explorer {
                    crate::shell::explorer_panel(self, ui);
                } else {
                    crate::inspector::panel(self, ui);
                }
            });
        }
        if self.show.output {
            egui::Panel::bottom("output").default_size(130.0).min_size(70.0).resizable(true).frame(dock()).show(ui, |ui| crate::shell::output(self, ui));
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BAR)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            crate::gpanel::tabs(self, ui);
            if self.sp().is_some() {
                crate::spanel::toolbar(self, ui);
                crate::scanvas::canvas(self, ui);
            } else if self.an().is_some() {
                crate::apanel::toolbar(self, ui);
                egui::Panel::bottom("timeline").default_size(230.0).size_range(96.0..=700.0).resizable(true).frame(dock()).show(ui, |ui| crate::atime::panel(self, ui));
                crate::acanvas::canvas(self, ui);
            } else if self.vd().is_some() {
                crate::vpanel::toolbar(self, ui);
                egui::Panel::bottom("video-timeline").default_size(270.0).size_range(120.0..=700.0).resizable(true).frame(dock()).show(ui, |ui| crate::vtime::panel(self, ui));
                crate::vcanvas::canvas(self, ui);
            } else if self.active.is_some() {
                crate::gpanel::toolbar(self, ui);
                crate::gcanvas::canvas(self, ui);
            } else if self.player.is_some() {
                crate::prototype::present(self, ui)
            } else {
                crate::canvas::canvas(self, ui)
            }
        });
        crate::shell::recovery_modal(self, &ctx);
        crate::design::figma_dialog(self, &ctx);
        crate::spanel::windows(self, &ctx);
        crate::matnodes::window(self, &ctx);
        crate::shell::palette(self, &ctx);
        self.draw_toasts(&ctx);
        // Keep polling bridge status and jobs.
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl App {
    fn shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        // The presentation takes every key for the prototype.
        if self.player.is_some() {
            return;
        }
        if !typing && self.open.is_some() && self.active.is_none() && ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::ALT, egui::Key::Enter)) {
            self.start_presentation();
            return;
        }
        let (undo, redo, save, del, dup) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            (
                cmd && !i.modifiers.shift && i.key_pressed(egui::Key::Z),
                cmd && (i.key_pressed(egui::Key::Y) || (i.modifiers.shift && i.key_pressed(egui::Key::Z))),
                cmd && i.key_pressed(egui::Key::S),
                i.key_pressed(egui::Key::Delete),
                cmd && i.key_pressed(egui::Key::D),
            )
        });
        if save {
            self.save();
        }
        if typing || self.renaming.is_some() {
            return;
        }
        if undo {
            self.undo();
        }
        if redo {
            self.redo();
        }
        if del {
            if self.vd().is_some() {
                self.v_delete(ctx.input(|i| i.modifiers.shift));
            } else {
                self.delete_selected();
            }
        }
        if dup {
            self.duplicate_selected();
        }
        if self.active.is_some() {
            if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
                let n = self.g().and_then(|g| g.s.doc.get(g.sel.first()?)).or(self.sp().and_then(|s| s.s.doc.get(s.sel.first()?))).map(|n| (n.id.clone(), n.name.clone()));
                self.renaming = n.or(self.renaming.take());
                return;
            }
            if self.sp().is_some() {
                return self.s_shortcuts(ctx);
            }
            if self.an().is_some() {
                return self.a_shortcuts(ctx);
            }
            if self.vd().is_some() {
                return self.v_shortcuts(ctx);
            }
            return self.g_shortcuts(ctx);
        }
        use egui::Key;
        let (fit, esc, rename, send, tool, nudge) = ctx.input(|i| {
            let c = i.modifiers.command;
            let step = if i.modifiers.shift { 10 } else { 1 };
            let ax = |n: Key, p: Key| step * (i.key_pressed(p) as i32 - i.key_pressed(n) as i32);
            let tool = [(Key::Num1, Tool::Select), (Key::Num2, Tool::Move), (Key::Num3, Tool::Scale)].into_iter().find(|(k, _)| c && i.key_pressed(*k));
            (!c && i.key_pressed(Key::F), i.key_pressed(Key::Escape), i.key_pressed(Key::F2), c && i.key_pressed(Key::Enter), tool.map(|t| t.1), (ax(Key::ArrowLeft, Key::ArrowRight), ax(Key::ArrowUp, Key::ArrowDown)))
        });
        if fit {
            self.fit();
        }
        if esc && self.palette.is_none() {
            self.selected = None;
        }
        if send && self.target().is_some_and(|t| crate::studio::can_send(&t)) {
            self.save();
            self.send(Policy::Merge);
        }
        if let Some(t) = tool {
            self.tool = t;
        }
        let free = ctx.memory(|m| m.focused().is_none()) && self.palette.is_none();
        if free {
            self.arrange_shortcuts(ctx);
        }
        let Some(node) = self.selected.as_ref().and_then(|s| self.view_doc()?.get(s).cloned()) else {
            return;
        };
        if rename {
            self.renaming = Some((node.id.clone(), node.name.clone()));
            self.reveal = true;
        }
        // Arrow keys belong to the focused widget, if any.
        let free = ctx.memory(|m| m.focused().is_none()) && self.palette.is_none();
        if nudge != (0, 0) && free {
            self.nudge_selected(nudge.0, nudge.1);
        }
    }

    pub fn menu_bar(&mut self, ui: &mut egui::Ui) {
        ui.scope(|ui| {
            ui.spacing_mut().button_padding.x = 6.0;
            ui.visuals_mut().widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
            crate::brand::image(ui, 18.0);
            ui.menu_button("Archivo", |ui| {
                if ui.button("Nuevo proyecto (plantilla HUD)…").clicked() {
                    ui.close();
                    self.new_project_dialog();
                }
                if ui.button("Abrir proyecto…").clicked() {
                    ui.close();
                    self.open_project_dialog();
                }
                let recent = self.recent_projects();
                ui.add_enabled_ui(!recent.is_empty(), |ui| {
                    ui.menu_button("Proyectos recientes", |ui| {
                        for p in &recent {
                            if ui.button(p.display().to_string()).clicked() {
                                ui.close();
                                self.open_project(p);
                            }
                        }
                    });
                });
                ui.separator();
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Guardar  (Ctrl+S)")).clicked() {
                    ui.close();
                    self.save();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Guardar una copia…")).on_hover_text("Copia el proyecto a otra carpeta y sigue trabajando en la copia").clicked() {
                    ui.close();
                    self.save_copy_dialog();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar a proyecto Rojo…")).on_hover_text("Escribe la interfaz como proyecto Rojo: un .rbxmx por interfaz y su Luau, con los identificadores de Creativity").clicked() {
                    ui.close();
                    self.rojo_export_dialog();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Importar cambios de un proyecto Rojo…")).on_hover_text("Trae lo que cambió en los .rbxmx de StarterGui como un solo paso que se puede deshacer; no borra nada").clicked() {
                    ui.close();
                    self.rojo_import_dialog();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar prototipo a Luau…")).on_hover_text("Un LocalScript que hace en Roblox lo mismo que la presentación, con TweenService").clicked() {
                    ui.close();
                    self.export_prototype_dialog();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar selección (PNG, SVG o PDF)…")).on_hover_text("Lo seleccionado en el lienzo, solo y sobre fondo transparente").clicked() {
                    ui.close();
                    self.export_selection_dialog();
                }
                ui.add_enabled_ui(self.open.is_some(), |ui| {
                    ui.menu_button("Nuevo gráfico", |ui| {
                        for p in creativity_graphics::presets::PRESETS {
                            if ui.button(p.name).on_hover_text(p.summary).clicked() {
                                ui.close();
                                self.new_graphic(p.id);
                            }
                        }
                    });
                });
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Nueva escena 3D")).clicked() {
                    ui.close();
                    self.new_scene("Escena");
                }
                ui.add_enabled_ui(self.open.is_some(), |ui| ui.menu_button("Nueva animación", |ui| crate::apanel::new_menu(self, ui)));
                ui.add_enabled_ui(self.open.is_some(), |ui| ui.menu_button("Nuevo vídeo", |ui| crate::vpanel::new_menu(self, ui)));
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Importar modelo 3D…")).clicked() {
                    ui.close();
                    self.import_model_dialog(None);
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Importar SVG o EPS…")).clicked() {
                    ui.close();
                    self.import_svg_dialog();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Importar de Figma…")).clicked() {
                    ui.close();
                    self.import_figma_dialog();
                }
                ui.separator();
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar .rbxmx…")).clicked() {
                    ui.close();
                    self.export_rbxmx();
                }
                if ui.add_enabled(self.sp().is_some(), egui::Button::new("Exportar GLB u OBJ…")).clicked() {
                    ui.close();
                    self.export_model();
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar PNG")).clicked() {
                    ui.close();
                    self.png = true;
                }
                if ui.add_enabled(self.open.is_some(), egui::Button::new("Exportar código Luau")).clicked() {
                    ui.close();
                    self.export_luau();
                }
                ui.separator();
                if ui.button("Configuración…").clicked() {
                    ui.close();
                    self.show_settings = true;
                }
                ui.menu_button("Opciones avanzadas", |ui| crate::settings::advanced_menu(self, ui));
            });
            ui.menu_button("Editar", |ui| {
                if ui.button("Paleta de comandos  (Ctrl+K)").clicked() {
                    ui.close();
                    self.palette = Some(String::new());
                }
                ui.separator();
                let (u, r) = self.history().map(|h| (h.undo_label().map(str::to_string), h.redo_label().map(str::to_string))).unwrap_or((None, None));
                let sel = self.any_selected();
                if ui.add_enabled(u.is_some(), egui::Button::new(format!("Deshacer {}  (Ctrl+Z)", u.unwrap_or_default()))).clicked() {
                    ui.close();
                    self.undo();
                }
                if ui.add_enabled(r.is_some(), egui::Button::new(format!("Rehacer {}  (Ctrl+Y)", r.unwrap_or_default()))).clicked() {
                    ui.close();
                    self.redo();
                }
                ui.separator();
                if ui.add_enabled(sel, egui::Button::new("Duplicar  (Ctrl+D)")).clicked() {
                    ui.close();
                    self.duplicate_selected();
                }
                if ui.add_enabled(sel, egui::Button::new("Eliminar  (Supr)")).clicked() {
                    ui.close();
                    self.delete_selected();
                }
            });
            ui.add_enabled_ui(self.open.is_some() && self.active.is_none(), |ui| {
                ui.menu_button(if self.recorder.is_some() { "Automatizar ●" } else { "Automatizar" }, |ui| crate::automate::menu(self, ui));
            });
            ui.add_enabled_ui(self.open.is_some() && self.active.is_none(), |ui| {
                ui.menu_button("Insertar", |ui| {
                    for c in ["ScreenGui", "Frame", "TextLabel", "TextButton", "ImageLabel", "ImageButton"] {
                        if ui.button(c).clicked() {
                            ui.close();
                            self.insert(c);
                        }
                    }
                    ui.separator();
                    for c in ["UICorner", "UIStroke", "UIPadding", "UIListLayout", "UIGridLayout", "UIAspectRatioConstraint"] {
                        if ui.button(c).clicked() {
                            ui.close();
                            self.insert(c);
                        }
                    }
                });
            });
        });
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.2).min(140.0));
            crate::brand::image(ui, 96.0);
            ui.label(egui::RichText::new("Creativity").font(theme::bold(28.0)));
            ui.label(egui::RichText::new("Diseña interfaces y llévalas a Roblox Studio sin duplicados.").size(14.0).color(theme::MUTED));
            ui.add_space(24.0);
            let primary = egui::Button::new(egui::RichText::new("Nuevo proyecto con HUD").color(egui::Color32::WHITE)).fill(theme::SELECT);
            if ui.add_sized([280.0, 36.0], primary).clicked() {
                self.new_project_dialog();
            }
            if ui.add_sized([280.0, 36.0], egui::Button::new("Abrir proyecto")).clicked() {
                self.open_project_dialog();
            }
            let recent = self.recent_projects();
            if !recent.is_empty() {
                ui.add_space(18.0);
                ui.label(egui::RichText::new("Recientes").color(theme::MUTED));
                for p in recent {
                    let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| p.display().to_string());
                    if ui.add_sized([280.0, 26.0], egui::Button::new(name)).on_hover_text(p.display().to_string()).clicked() {
                        self.open_project(&p);
                    }
                }
            }
        });
    }

    fn draw_toasts(&mut self, ctx: &egui::Context) {
        self.toasts.retain(|t| t.at.elapsed() < Duration::from_secs(if t.error { 8 } else { 4 }));
        if self.toasts.is_empty() {
            return;
        }
        egui::Area::new(egui::Id::unique("creativity-toasts")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -40.0]).show(ctx, |ui| {
            for t in &self.toasts {
                let color = if t.error { egui::Color32::from_rgb(170, 50, 60) } else { egui::Color32::from_rgb(20, 62, 102) };
                egui::Frame::new().fill(color).corner_radius(6).inner_margin(8).show(ui, |ui| {
                    ui.colored_label(egui::Color32::WHITE, &t.text);
                });
            }
        });
        ctx.request_repaint_after(Duration::from_millis(500));
    }
}

/// `canonicalize` on Windows gives `\\?\C:\...`; keep the usual form.
pub(crate) fn strip_verbatim(p: PathBuf) -> PathBuf {
    match p.to_str().and_then(|s| s.strip_prefix(r"\\?\")) {
        Some(rest) if !rest.starts_with("UNC") => PathBuf::from(rest),
        _ => p,
    }
}

/// A storage error in words a person can act on.
pub(crate) fn explain_error(e: &creativity_core::Error) -> String {
    use creativity_core::Error as E;
    match e {
        E::UnsupportedSchema { found, supported } => {
            format!("lo guardó una versión más nueva de Creativity (formato {found}; esta admite hasta el {supported}). Actualiza Creativity para abrirlo; el archivo no se ha modificado")
        }
        E::Io(io) => match io.kind() {
            std::io::ErrorKind::NotFound => "falta el archivo creativity.json o algún documento: ¿se movió o se borró parte de la carpeta?".into(),
            std::io::ErrorKind::PermissionDenied => "no hay permiso para leer o escribir en esa carpeta. Prueba a copiar el proyecto a otra ubicación".into(),
            _ => format!("error de disco ({io})"),
        },
        E::Json(j) => format!("un archivo del proyecto está dañado o incompleto (línea {}, columna {}). Se conserva tal cual; si hay copias .bak junto a él, puedes recuperarlas", j.line(), j.column()),
        E::Validation(m) | E::InvalidHierarchy(m) => format!("el proyecto no es válido: {m}"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod recent_tests {
    use super::*;

    #[test]
    fn recent_projects_have_no_repeats_and_skip_missing_folders() {
        let base = std::env::temp_dir().join(format!("creativity-recientes-{}", std::process::id()));
        let a = base.join("Proyecto con espacios y tildes ñandú");
        let b = base.join("otro");
        for d in [&a, &b] {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(d.join("creativity.json"), "{}").unwrap();
        }
        let mut app = App::blank();
        app.remember_recent(&a);
        app.remember_recent(&b);
        app.remember_recent(&a);
        let got = app.recent_projects();
        assert_eq!(got.len(), 2);
        assert!(got[0].ends_with("Proyecto con espacios y tildes ñandú"));
        assert!(!got[0].to_string_lossy().starts_with(r"\\?\"));
        std::fs::remove_dir_all(&b).unwrap();
        assert_eq!(app.recent_projects().len(), 1);
        for i in 0..12 {
            app.remember_recent(&base.join(format!("p{i}")));
        }
        assert_eq!(app.recent.len(), 8);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn storage_errors_are_explained_in_spanish() {
        let future = explain_error(&creativity_core::Error::UnsupportedSchema { found: 9, supported: 5 });
        assert!(future.contains("versión más nueva") && future.contains("no se ha modificado"));
        let missing = explain_error(&creativity_core::Error::Io(std::io::Error::from(std::io::ErrorKind::NotFound)));
        assert!(missing.contains("creativity.json"));
        let torn = serde_json::from_str::<serde_json::Value>("{\"a\": ").unwrap_err();
        assert!(explain_error(&creativity_core::Error::Json(torn)).contains("dañado"));
    }
}
