//! Rendered view of the 3D viewport: the path tracer runs in the background
//! with the viewport's camera and the picture fills in pass after pass, like
//! Blender's rendered shading. Moving the camera or editing starts again.

use crate::fxpanel::Look;
use creativity_core::NodeId;
use creativity_native::render as nr;
use creativity_scene::render::Camera;
use creativity_scene::scene::Ctx;
use creativity_document::Document;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Samples per pixel the view stops at.
pub const SAMPLES: u32 = 128;

/// What the scene depends on: changing any of it converts the scene again.
#[derive(Clone, PartialEq)]
struct SceneKey {
    rev: u64,
    roots: Vec<NodeId>,
    env: usize,
    hdri: Option<PathBuf>,
    env_intensity: f32,
    env_rotation: f32,
    bounces: u32,
}

/// What one trace depends on.
#[derive(Clone, PartialEq)]
struct TraceKey {
    camera: Camera,
    size: [u32; 2],
    bounces: u32,
    aperture: f32,
    focus: f32,
}

type Latest = Arc<Mutex<Option<(nr::RenderImage, u32)>>>;

pub struct Live {
    scene: Option<(SceneKey, Arc<nr::Scene>)>,
    trace: Option<TraceKey>,
    cancel: Arc<AtomicBool>,
    latest: Latest,
    finished: Arc<AtomicBool>,
    /// Samples per pixel in the picture shown.
    pub samples: u32,
    /// Why there is no picture.
    pub error: Option<String>,
    picture: Option<nr::RenderImage>,
    developed: Option<(f32, bool)>,
    pub texture: Option<egui::TextureHandle>,
}

impl Default for Live {
    fn default() -> Self {
        Live {
            scene: None,
            trace: None,
            cancel: Arc::new(AtomicBool::new(false)),
            latest: Default::default(),
            finished: Arc::new(AtomicBool::new(true)),
            samples: 0,
            error: None,
            picture: None,
            developed: None,
            texture: None,
        }
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

impl Live {
    /// Still adding samples.
    pub fn running(&self) -> bool {
        !self.finished.load(Ordering::Relaxed)
    }

    /// Keeps the background trace in step with the document and the camera,
    /// and uploads whatever pass came in. `size` is in picture pixels.
    #[allow(clippy::too_many_arguments)]
    pub fn update(&mut self, ctx: &egui::Context, doc: &Document, sc: &Ctx, roots: &[NodeId], camera: Camera, size: [u32; 2], fx: &Look) {
        let skey = SceneKey { rev: doc.revision, roots: roots.to_vec(), env: fx.env, hdri: fx.hdri.clone(), env_intensity: fx.env_intensity, env_rotation: fx.env_rotation, bounces: fx.bounces };
        if self.scene.as_ref().is_none_or(|(k, _)| *k != skey) {
            let mut cs = nr::scene_from_creativity(doc, sc, roots).scene;
            match crate::fxpanel::environment(fx) {
                Ok(Some(env)) => {
                    if fx.bounces == 0 {
                        cs.ambient = env.average() * 0.5;
                    }
                    cs.environment = Some(env);
                    self.error = None;
                }
                Ok(None) => self.error = None,
                Err(e) => self.error = Some(e),
            }
            self.scene = Some((skey, Arc::new(cs)));
            self.trace = None;
        }
        let tkey = TraceKey { camera, size, bounces: fx.bounces, aperture: fx.aperture, focus: fx.focus };
        if self.trace.as_ref() != Some(&tkey) {
            self.start(&tkey);
            self.trace = Some(tkey);
        }
        let pass = self.latest.lock().ok().and_then(|mut g| g.take());
        if let Some((img, n)) = pass {
            self.samples = n;
            self.picture = Some(img);
            self.developed = None;
        }
        let look = (fx.exposure, fx.filmic);
        if let (Some(img), true) = (&self.picture, self.developed != Some(look)) {
            let rgba = img.developed(crate::fxpanel::develop(fx));
            let image = egui::ColorImage::from_rgba_unmultiplied([img.width as usize, img.height as usize], &rgba);
            match &mut self.texture {
                Some(t) if t.resolution() == [img.width as usize, img.height as usize] => t.set(image, egui::TextureOptions::LINEAR),
                _ => self.texture = Some(ctx.load_texture("scene-render", image, egui::TextureOptions::LINEAR)),
            }
            self.developed = Some(look);
        }
        if self.running() {
            ctx.request_repaint_after(std::time::Duration::from_millis(40));
        }
    }

    fn start(&mut self, key: &TraceKey) {
        self.cancel.store(true, Ordering::Relaxed);
        let Some((_, scene)) = &self.scene else { return };
        let (scene, cancel, latest, finished) = (scene.clone(), Arc::new(AtomicBool::new(false)), self.latest.clone(), Arc::new(AtomicBool::new(false)));
        self.cancel = cancel.clone();
        self.finished = finished.clone();
        let cam = nr::to_camera(key.camera);
        let s = nr::RenderSettings { width: key.size[0].max(1), height: key.size[1].max(1), samples: SAMPLES, ..Default::default() };
        let o = nr::TraceOptions { bounces: key.bounces, pass_samples: 1, aperture: key.aperture, focus: key.focus, ..Default::default() };
        std::thread::spawn(move || {
            let mut on_pass = |img: &nr::RenderImage, n: u32| {
                if cancel.load(Ordering::Relaxed) {
                    return false;
                }
                if let Ok(mut g) = latest.lock() {
                    *g = Some((img.clone(), n));
                }
                true
            };
            let _ = nr::render_progressive(&scene, &cam, &s, &o, &cancel, &|_, _| {}, &mut on_pass);
            finished.store(true, Ordering::Relaxed);
        });
    }
}
