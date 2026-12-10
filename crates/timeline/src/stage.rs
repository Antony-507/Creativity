//! What a sequence looks like at an instant. Every frame is a graphic made of
//! layers, drawn by the same renderer as the graphics of the project; scenes
//! and animations are drawn by theirs, at the exact time.

use crate::media::{self, Frames, Media};
use crate::seq::{Cut, Item, Prop, Sequence, What};
use crate::time::{Rate, Ticks};
use creativity_animation::Bound;
use creativity_core::{Color3, NodeId, ProjectId, Value, Vector2};
use creativity_document::{Design, Document, Node, Project};
use creativity_graphics::schema::{color, get, num, vec2};
use creativity_graphics::{derive, render as draw};
use creativity_scene::render as render3;
use creativity_scene::scene::{Ctx, Meshes};
use creativity_scene::xf::Xf;
use image::RgbaImage;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

type R<T> = Result<T, String>;

/// Everything a sequence may show, as it was when this was made.
pub struct Stage {
    pub project: Project,
    /// Graphics, scenes and animations, by id.
    pub docs: BTreeMap<String, Arc<Document>>,
    pub tokens: Design,
    pub shared: Arc<Shared>,
    /// Use the light copies of videos.
    pub proxies: bool,
}

/// Caches that outlive a stage.
#[derive(Default)]
pub struct Shared {
    pub frames: Frames,
    pub images: draw::Images,
    pub meshes: Meshes,
    /// Pictures of graphics and still scenes.
    stills: Mutex<HashMap<String, Arc<RgbaImage>>>,
    /// Facts of the files in use, by project file.
    media: Mutex<HashMap<String, R<Arc<Media>>>>,
}

/// Enough for a few screens of stills.
const STILLS: usize = 64;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What a video frame needs before it can be drawn.
pub type Pictures = BTreeMap<NodeId, Arc<RgbaImage>>;

/// An item to draw at an instant, and how far its transitions are.
struct Shown<'a> {
    item: &'a Item,
    /// Coming in: kind and progress.
    tin: Option<(Cut, f64)>,
    tout: Option<(Cut, f64)>,
}

impl Stage {
    pub fn new(project: &Project, docs: impl IntoIterator<Item = Arc<Document>>, tokens: Design, shared: Arc<Shared>) -> Self {
        Self { project: project.clone(), docs: docs.into_iter().map(|d| (d.document_id.to_string(), d)).collect(), tokens, shared, proxies: false }
    }

    /// Everything in a saved project.
    pub fn open(project: &Project) -> Self {
        let refs = project.graphics().chain(project.scenes()).chain(project.animations());
        let docs: Vec<Arc<Document>> = refs.filter_map(|r| project.load_document(&r.document_id).ok()).map(Arc::new).collect();
        let tokens = project.first_document().map(|d| d.design).unwrap_or_default();
        Self::new(project, docs, tokens, Arc::default())
    }

    fn doc(&self, i: &Item) -> R<&Arc<Document>> {
        self.docs.get(&i.document).ok_or_else(|| format!("«{}» muestra un documento que ya no está en el proyecto", i.name))
    }

    /// Facts of the file of an item.
    pub fn media(&self, i: &Item) -> R<Arc<Media>> {
        if let Some(m) = lock(&self.shared.media).get(&i.file) {
            return m.clone();
        }
        let read = || -> R<Arc<Media>> {
            let p = self.project.resolve(&i.file).map_err(|e| e.to_string())?;
            if i.file.is_empty() || !p.is_file() {
                return Err(format!("falta {}", if i.file.is_empty() { &i.name } else { &i.file }));
            }
            Ok(Arc::new(Media { file: i.file.clone(), hash: i.hash.clone(), name: i.name.clone(), info: media::probe(&p)?, image: false }))
        };
        let m = read();
        lock(&self.shared.media).insert(i.file.clone(), m.clone());
        m
    }

    /// Look again for files that were missing.
    pub fn retry(&self) {
        lock(&self.shared.media).retain(|_, m| m.is_ok());
    }

    /// Where the frames of a video come from: path, rate.
    fn source(&self, i: &Item) -> R<(PathBuf, Rate)> {
        let m = self.media(i)?;
        let rate = m.info.rate.ok_or_else(|| format!("«{}» no tiene imagen", i.name))?;
        if self.proxies {
            let p = media::proxy_path(&self.project, &m.hash);
            if p.is_file() {
                return Ok((p, rate));
            }
        }
        Ok((media::constant(&self.project, &m, || Ok(()))?, rate))
    }

    // ---- which items --------------------------------------------------------

    fn shown<'a>(&self, s: &'a Sequence, t: Ticks) -> Vec<Vec<Shown<'a>>> {
        s.lanes
            .iter()
            .filter(|l| !l.audio && l.enabled)
            .map(|l| {
                let on = |i: &&Item| i.enabled;
                let Some(k) = l.items.iter().position(|i| i.covers(t)) else {
                    return vec![];
                };
                let i = &l.items[k];
                if !i.enabled {
                    return vec![];
                }
                let before = k.checked_sub(1).map(|k| &l.items[k]).filter(on).filter(|b| b.end() == i.start);
                let after = l.items.get(k + 1).filter(on).filter(|a| a.start == i.end() && a.tin.0 != Cut::None);
                let tin = (i.tin.0 != Cut::None && t < i.start + i.tin.1).then(|| (i.tin.0, (t - i.start) as f64 / i.tin.1 as f64));
                // The way in of the next one is also the way out of this one.
                let tout = (i.tout.0 != Cut::None && after.is_none() && t >= i.end() - i.tout.1).then(|| (i.tout.0, (t - (i.end() - i.tout.1)) as f64 / i.tout.1 as f64));
                let mut v = Vec::new();
                if let (Some((c, p)), Some(b)) = (tin, before) {
                    // What was there goes on underneath, past its end.
                    let fade = matches!(c, Cut::FadeBlack | Cut::FadeWhite).then_some((c, p));
                    v.push(Shown { item: b, tin: None, tout: fade });
                }
                v.push(Shown { item: i, tin, tout });
                v
            })
            .collect()
    }

    // ---- pictures ---------------------------------------------------------------

    /// Frames of the videos on screen, at most `scale` times the sequence.
    /// Reads in order, so call it frame after frame.
    pub fn pictures(&self, s: &Sequence, t: Ticks, scale: f64) -> R<Pictures> {
        let mut out = Pictures::new();
        for x in self.shown(s, t).into_iter().flatten().filter(|x| x.item.what == What::Video) {
            let i = x.item;
            let (path, rate) = self.source(i)?;
            let (nw, nh) = (i.natural[0].max(1.0), i.natural[1].max(1.0));
            let (_, _, w, h) = fit(s, i, (nw, nh));
            // Zooming in with keys needs the detail.
            let zoom = i.keys.get(&Prop::Scale).map_or(i.value(Prop::Scale, t)[0].abs(), |k| k.iter().map(|k| k.value[0].abs()).fold(0.0, f64::max)).max(0.01);
            let k = (w * zoom * scale / nw).max(h * zoom * scale / nh).min(1.0);
            let size = ((nw * k).round().max(2.0) as u32, (nh * k).round().max(2.0) as u32);
            let end = rate.frame(i.length - 1).max(0);
            let frame = rate.frame(i.source(t)).clamp(0, end);
            out.insert(i.id.clone(), self.shared.frames.get(&path, rate, size, frame)?);
        }
        Ok(out)
    }

    fn still(&self, key: String, make: impl FnOnce() -> R<RgbaImage>) -> R<Arc<RgbaImage>> {
        if let Some(i) = lock(&self.shared.stills).get(&key) {
            return Ok(i.clone());
        }
        let i = Arc::new(make()?);
        let mut m = lock(&self.shared.stills);
        if m.len() >= STILLS {
            m.clear();
        }
        m.insert(key, i.clone());
        Ok(i)
    }

    /// The artboard an item shows, and its size.
    fn board(&self, i: &Item) -> R<(&Arc<Document>, &Node, (f64, f64))> {
        let d = self.doc(i)?;
        let board = d
            .roots
            .iter()
            .filter_map(|r| d.get(r))
            .filter(|n| n.class == "Artboard")
            .find(|n| i.target.is_empty() || n.id.as_str() == i.target)
            .ok_or_else(|| format!("«{}» muestra una mesa de trabajo que ya no existe", i.name))?;
        let size = vec2(board, "Size");
        Ok((d, board, (size.x.max(1.0) as f64, size.y.max(1.0) as f64)))
    }

    fn graphic(&self, i: &Item, w: f64, h: f64) -> R<(Arc<RgbaImage>, (f64, f64))> {
        let (d, board, (bw, bh)) = self.board(i)?;
        let width = (bw * (w / bw).max(h / bh)).round().clamp(1.0, 4096.0) as u32;
        let key = format!("{}-{}-{}-{width}", i.document, d.revision, board.id);
        let img = self.still(key, || {
            let resolved = derive::resolved(d, &self.tokens, "");
            draw::artboard(&resolved, &board.id, width, &draw::Source { project: Some(&self.project), images: &self.shared.images })
        })?;
        Ok((img, (bw, bh)))
    }

    fn ctx(&self) -> Ctx<'_> {
        Ctx { project: Some(&self.project), images: &self.shared.images, meshes: &self.shared.meshes }
    }

    /// A scene seen by one of its cameras, or whole.
    fn picture3(&self, d: &Document, target: &str, eye: Option<render3::Camera>, w: u32, h: u32, smooth: u32) -> RgbaImage {
        let cam = d.roots.iter().filter_map(|r| d.get(r)).filter(|n| n.class == "Render").find(|n| target.is_empty() || n.id.as_str() == target);
        let roots = cam.map_or_else(|| d.roots.iter().filter(|r| d.nodes[*r].class != "Render").cloned().collect(), |r| render3::shown_by(d, r));
        let aspect = w as f32 / h as f32;
        let camera = eye.or_else(|| cam.map(|c| render3::camera_of(d, c))).unwrap_or_else(|| {
            let (lo, hi) = creativity_scene::scene::bounds(d, &render3::visible_parts(d, &roots), Xf::ID).unwrap_or_default();
            render3::frame(lo, hi, render3::three_quarter(), 35.0, aspect, 0.06)
        });
        let background = cam.map_or([0.0; 4], |r| {
            let b = color(r, "Background");
            [b.r, b.g, b.b, 1.0 - num(r, "BackgroundTransparency") as f32]
        });
        let (none, marked) = (BTreeSet::new(), BTreeMap::new());
        let view = render3::View {
            camera,
            width: w * smooth,
            height: h * smooth,
            mode: render3::Mode::Shaded,
            light: cam.map_or_else(Default::default, render3::light_of),
            background,
            grid: false,
            selected: &none,
            marked: &marked,
        };
        let big = render3::render(d, &self.ctx(), &roots, &view);
        if smooth > 1 {
            render3::shrink(&big, smooth)
        } else {
            big
        }
    }

    fn scene(&self, i: &Item, t: Ticks, w: u32, h: u32, smooth: u32) -> R<Arc<RgbaImage>> {
        let d = self.doc(i)?;
        if i.what == What::Scene {
            return self.still(format!("{}-{}-{}-{w}x{h}x{smooth}", i.document, d.revision, i.target), || Ok(self.picture3(d, &i.target, None, w, h, smooth)));
        }
        let clip = creativity_animation::Clip::read(d)?;
        let scene = self.docs.get(&clip.scene).ok_or_else(|| format!("la escena de «{}» ya no está en el proyecto", i.name))?;
        let lib: Vec<&Document> = self.docs.values().filter(|d| d.kind == creativity_document::DocumentKind::Animation).map(|d| &**d).collect();
        let b = Bound::open(d, scene, &lib).map_err(|e| format!("«{}»: {e}", i.name))?;
        // Real time, not a frame number: the clip has its own rate.
        let frame = b.clip.wrap(crate::time::seconds(i.source(t)) * b.clip.fps);
        let posed = b.scene_at(frame);
        let eye = if i.target.is_empty() { b.clip.camera(frame).map(|(at, fov)| render3::Camera { at, fov: fov as f32 }) } else { None };
        Ok(Arc::new(self.picture3(&posed, &i.target, eye, w, h, smooth)))
    }

    /// Centre, size and turn of an item in the sequence, in its pixels.
    pub fn bounds(&self, s: &Sequence, doc: &Document, i: &Item, t: Ticks) -> Option<([f64; 2], [f64; 2], f64)> {
        let natural = match i.what {
            What::Audio => return None,
            What::Text => words(doc.get(&i.id)?).1,
            What::Video | What::Image => (i.natural[0].max(1.0), i.natural[1].max(1.0)),
            What::Graphic => self.board(i).ok()?.2,
            What::Scene | What::Anim => (s.width as f64, s.height as f64),
        };
        let (w, h) = if i.what == What::Text {
            natural
        } else {
            let f = fit(s, i, natural);
            (f.2, f.3)
        };
        let (at, k) = (i.value(Prop::Position, t), i.value(Prop::Scale, t));
        Some(([at[0] * s.width as f64, at[1] * s.height as f64], [w * k[0].abs(), h * k[1].abs()], i.value(Prop::Rotation, t)[0]))
    }

    // ---- a frame --------------------------------------------------------------------

    /// The sequence at an instant, `width` pixels wide.
    pub fn frame(&self, s: &Sequence, doc: &Document, t: Ticks, width: u32, smooth: u32) -> R<RgbaImage> {
        let pics = self.pictures(s, t, width as f64 / s.width as f64)?;
        self.compose(s, doc, t, width, smooth, &pics)
    }

    /// [`Self::frame`] with the video frames already read. Can run in several
    /// threads at once.
    pub fn compose(&self, s: &Sequence, doc: &Document, t: Ticks, width: u32, smooth: u32, pics: &Pictures) -> R<RgbaImage> {
        let images = draw::Images::default();
        let mut g = Document::new_graphic(ProjectId::from_raw("frame"), "frame");
        let (sw, sh) = (s.width as f64, s.height as f64);
        let board = Node::new("Artboard", "frame").prop("Size", v2(sw, sh)).prop("Background", Value::Color3(s.background)).prop("BackgroundTransparency", Value::Number(1.0 - s.background_alpha));
        let board = add(&mut g, None, board);
        let scale = width as f64 / sw;
        for x in self.shown(s, t).into_iter().flatten() {
            let i = x.item;
            let opacity = i.value(Prop::Opacity, t)[0].clamp(0.0, 1.0);
            let (layer, size) = self.layer(s, doc, i, t, scale, smooth, pics, &images)?;
            let mut group = Node::new("Group", &i.name);
            let mut alpha = opacity;
            let (mut push, mut push_y, mut wipe, mut dip, mut zoom) = (0.0, 0.0, None, None, 1.0);
            for (incoming, c, p) in x.tin.map(|(c, p)| (true, c, p)).into_iter().chain(x.tout.map(|(c, p)| (false, c, p))) {
                // Progress towards fully shown.
                let k = if incoming { p } else { 1.0 - p };
                let from = if matches!(c, Cut::WipeLeft | Cut::SlideLeft | Cut::WipeUp | Cut::SlideUp) { 1.0 } else { -1.0 };
                let from = if incoming { from } else { -from };
                // Vertical wipes and pushes, split and zoom follow DeckCraft's
                // transitions (storytold/deckcraft, MIT OR Apache-2.0, commit
                // a198bef): the mask or the move drawn per item.
                match c {
                    Cut::None => {}
                    Cut::Dissolve => alpha *= k,
                    Cut::SlideLeft | Cut::SlideRight => push += from * (1.0 - k) * sw,
                    Cut::SlideUp | Cut::SlideDown => push_y += from * (1.0 - k) * sh,
                    Cut::WipeLeft | Cut::WipeRight => wipe = Some(if from > 0.0 { (sw * (1.0 - k), 0.0, sw * k, sh) } else { (0.0, 0.0, sw * k, sh) }),
                    Cut::WipeUp | Cut::WipeDown => wipe = Some(if from > 0.0 { (0.0, sh * (1.0 - k), sw, sh * k) } else { (0.0, 0.0, sw, sh * k) }),
                    Cut::Split => wipe = Some((sw * (1.0 - k) / 2.0, 0.0, sw * k, sh)),
                    Cut::Zoom => {
                        let eased = 1.0 - (1.0 - k).powi(3);
                        zoom *= 0.1 + 0.9 * eased;
                        alpha *= k;
                    }
                    Cut::FadeBlack | Cut::FadeWhite => {
                        // Half to go, half to come, if there was something before.
                        let both = x.tin.is_some() && incoming && self.follows(s, i);
                        let lone = !both && x.item.covers(t);
                        let k = match (incoming, lone) {
                            (_, true) => k,
                            (true, false) => (p * 2.0 - 1.0).max(0.0),
                            (false, false) => (1.0 - p * 2.0).max(0.0),
                        };
                        if both && p < 0.5 {
                            alpha = 0.0;
                        }
                        dip = Some((if c == Cut::FadeBlack { 0 } else { 255 }, k));
                    }
                }
            }
            if alpha <= 0.0 {
                continue;
            }
            let n = &doc.nodes[&i.id];
            group = group.prop("Transparency", Value::Number(1.0 - alpha)).prop("Blend", Value::enum_item("GfxBlend", &get(n, "Blend")));
            let gid = add(&mut g, Some(&board), group);
            if let Some((x0, y0, w, h)) = wipe {
                add(&mut g, Some(&gid), Node::new("Rectangle", "wipe").prop("Position", v2(x0, y0)).prop("Size", v2(w, h)).prop("Mask", Value::Bool(true)));
            }
            let at = i.value(Prop::Position, t);
            let k = i.value(Prop::Scale, t).map(|v| v * zoom);
            // Centre first, then scale and turn around it.
            let inner = Node::new("Group", "item").prop("Position", v2(at[0] * sw + push - size.0 * k[0] / 2.0, at[1] * sh + push_y - size.1 * k[1] / 2.0)).prop("Scale", v2(k[0], k[1]));
            let inner = add(&mut g, Some(&gid), inner);
            let mut turned = layer;
            turned.properties.insert("Rotation".into(), Value::Number(i.value(Prop::Rotation, t)[0]));
            add(&mut g, Some(&inner), turned);
            if let Some((c, k)) = dip {
                let dark = Node::new("Rectangle", "dip").prop("Size", v2(sw, sh)).prop("Color", Value::Color3(Color3::rgb8(c, c, c))).prop("Transparency", Value::Number(k));
                add(&mut g, Some(&board), dark);
            }
        }
        draw::artboard(&g, &board, width, &draw::Source { project: Some(&self.project), images: &images })
    }

    /// Whether something ends right where an item starts.
    fn follows(&self, s: &Sequence, i: &Item) -> bool {
        s.item(&i.id).is_some_and(|(l, _)| l.items.iter().any(|b| b.enabled && b.end() == i.start))
    }

    /// The layer of an item, and its size in the sequence.
    #[allow(clippy::too_many_arguments)]
    fn layer(&self, s: &Sequence, doc: &Document, i: &Item, t: Ticks, scale: f64, smooth: u32, pics: &Pictures, images: &draw::Images) -> R<(Node, (f64, f64))> {
        let n = doc.get(&i.id).ok_or("el elemento ya no existe")?;
        if i.what == What::Text {
            return Ok(words(n));
        }
        let (key, natural): (Arc<RgbaImage>, (f64, f64)) = match i.what {
            What::Video => (pics.get(&i.id).ok_or("falta el fotograma")?.clone(), (i.natural[0].max(1.0), i.natural[1].max(1.0))),
            What::Image => {
                let img = self.shared.images.get(Some(&self.project), &i.file).ok_or_else(|| format!("no se pudo leer la imagen {}", i.file))?;
                let d = (img.width() as f64, img.height() as f64);
                (img, d)
            }
            What::Graphic => {
                let k = i.value(Prop::Scale, t)[0].abs().max(0.01) * scale;
                self.graphic(i, s.width as f64 * k, s.height as f64 * k)?
            }
            _ => {
                let (w, h) = (s.width as f64, s.height as f64);
                (self.scene(i, t, ((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1), smooth)?, (w, h))
            }
        };
        let (a, b, w, h) = fit(s, i, natural);
        let name = i.id.to_string();
        images.share(&name, key);
        let mut x = Node::new("Image", &i.name).prop("Size", v2(w, h)).prop("CropMin", Value::Vector2(a)).prop("CropMax", Value::Vector2(b));
        for p in ["Brightness", "Contrast", "Saturation", "Hue"] {
            if num(n, p) != 0.0 {
                x = x.prop(p, Value::Number(num(n, p)));
            }
        }
        x.meta.local_image = Some(name);
        Ok((x, (w, h)))
    }

    /// What would keep the sequence from being drawn or heard, as (node, message).
    pub fn problems(&self, s: &Sequence) -> Vec<(NodeId, String)> {
        let mut out = Vec::new();
        for (_, i) in s.items().filter(|(_, i)| i.enabled) {
            let r = match i.what {
                What::Text => Ok(()),
                What::Image | What::Video | What::Audio => match self.project.resolve(&i.file) {
                    Ok(p) if !i.file.is_empty() && p.is_file() => Ok(()),
                    _ => Err(format!("falta el archivo {} de «{}»", i.file, i.name)),
                },
                What::Graphic | What::Scene => {
                    self.doc(i).and_then(|d| if i.target.is_empty() || d.contains(&NodeId::from_raw(i.target.clone())) { Ok(()) } else { Err(format!("«{}» muestra algo que ya no está en su documento", i.name)) })
                }
                What::Anim => {
                    self.doc(i).and_then(|d| creativity_animation::Clip::read(d)).and_then(|c| if self.docs.contains_key(&c.scene) { Ok(()) } else { Err(format!("la escena de «{}» ya no está en el proyecto", i.name)) })
                }
            };
            if let Err(e) = r {
                out.push((i.id.clone(), e));
            }
        }
        out
    }
}

/// The text of an item as a layer, and its size.
fn words(n: &Node) -> (Node, (f64, f64)) {
    let mut x = Node::new("Text", &n.name);
    for p in ["Text", "Font", "TextSize", "Spacing", "Align", "Color", "Thickness", "StrokeColor", "ShadowTransparency"] {
        if let Some(v) = n.get(p) {
            x.properties.insert(p.into(), v.clone());
        }
    }
    for p in ["Text", "TextSize", "Align", "Font"] {
        // Defaults that are not the ones of a graphic.
        x.properties.entry(p.into()).or_insert_with(|| creativity_graphics::schema::value(n, p).expect("class has it"));
    }
    let b = creativity_graphics::geom::text_of(&x).1;
    (x, (b.width(), b.height()))
}

fn v2(x: f64, y: f64) -> Value {
    Value::Vector2(Vector2 { x: x as f32, y: y as f32 })
}

fn add(d: &mut Document, parent: Option<&NodeId>, n: Node) -> NodeId {
    let id = n.id.clone();
    d.insert(n, parent.cloned(), None).expect("new node");
    id
}

/// Crop and size of an item in the sequence, before its own scale.
fn fit(s: &Sequence, i: &Item, natural: (f64, f64)) -> (Vector2, Vector2, f64, f64) {
    let (a, b) = i.crop;
    let cw = ((b[0] - a[0]) * natural.0).max(1.0);
    let ch = ((b[1] - a[1]) * natural.1).max(1.0);
    let (sw, sh) = (s.width as f64, s.height as f64);
    let (w, h) = match i.fit.as_str() {
        "Stretch" => (sw, sh),
        "Original" => (cw, ch),
        f => {
            let (kx, ky) = (sw / cw, sh / ch);
            let k = if f == "Cover" { kx.max(ky) } else { kx.min(ky) };
            (cw * k, ch * k)
        }
    };
    let v = |p: [f64; 2]| Vector2 { x: p[0] as f32, y: p[1] as f32 };
    (v(a), v(b), w, h)
}

/// How an item is cropped and fitted.
pub(crate) fn framing(n: &Node) -> (([f64; 2], [f64; 2]), String) {
    if creativity_graphics::schema::class(&n.class).is_none_or(|c| c.prop("Fit").is_none()) {
        return (([0.0; 2], [1.0; 2]), String::new());
    }
    let v = |p: &str| {
        let v = vec2(n, p);
        [(v.x as f64).clamp(0.0, 1.0), (v.y as f64).clamp(0.0, 1.0)]
    };
    let (a, b) = (v("CropMin"), v("CropMax"));
    let ok = b[0] > a[0] && b[1] > a[1];
    (if ok { (a, b) } else { ([0.0; 2], [1.0; 2]) }, get(n, "Fit"))
}
