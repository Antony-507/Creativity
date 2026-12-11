//! CPU rendering (vello_cpu). The canvas, the exports and the linked outputs
//! all use this, so what you see is what is saved.

use crate::geom;
use crate::schema::{color, flag, get, num, vec2};
use creativity_core::NodeId;
use creativity_document::{Document, Node, Project};
use image::RgbaImage;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use vello_cpu::color::{AlphaColor, PremulRgba8, Srgb};
use vello_cpu::filter_effects::{EdgeMode, Filter, FilterPrimitive};
use vello_cpu::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Shape, Stroke, Vec2};
use vello_cpu::peniko::{BlendMode, ColorStop, ColorStops, Compose, Fill, Gradient, ImageAlphaType, ImageQuality, ImageSampler, LinearGradientPosition, Mix, RadialGradientPosition};
use vello_cpu::{Image, ImageSource, Mask, PaintType, PixelMetadata, Pixmap, RenderContext, Resources};

/// Largest side of a rendered image.
pub const MAX_SIDE: u32 = 8192;
/// Files with more pixels are refused.
const MAX_PIXELS: u64 = 64_000_000;

/// Decoded project images.
// ponytail: never evicted; add a size limit if projects hold hundreds of photos.
#[derive(Default)]
pub struct Images(Mutex<HashMap<String, Option<Arc<RgbaImage>>>>, Mutex<HashMap<String, Option<Arc<crate::develop::Lut3d>>>>);

impl Images {
    pub fn get(&self, project: Option<&Project>, rel: &str) -> Option<Arc<RgbaImage>> {
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(i) = m.get(rel) {
            return i.clone();
        }
        let img = project.and_then(|p| p.resolve(rel).ok()).and_then(|p| decode(&p)).map(Arc::new);
        m.insert(rel.to_string(), img.clone());
        img
    }
    pub fn share(&self, rel: &str, img: Arc<RgbaImage>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(rel.to_string(), Some(img));
    }
    pub fn insert(&self, rel: &str, img: RgbaImage) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(rel.to_string(), Some(Arc::new(img)));
    }
    /// A project `.cube` LUT, read once (None when missing or not valid).
    pub fn lut(&self, project: Option<&Project>, rel: &str) -> Option<Arc<crate::develop::Lut3d>> {
        let mut m = self.1.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(l) = m.get(rel) {
            return l.clone();
        }
        let text = project.and_then(|p| p.resolve(rel).ok()).filter(|p| std::fs::metadata(p).is_ok_and(|m| m.len() < 64_000_000)).and_then(|p| std::fs::read_to_string(p).ok());
        let lut = text.and_then(|t| crate::develop::Lut3d::parse_cube(&t).ok()).map(Arc::new);
        m.insert(rel.to_string(), lut.clone());
        lut
    }
    pub fn insert_lut(&self, rel: &str, lut: crate::develop::Lut3d) {
        self.1.lock().unwrap_or_else(|e| e.into_inner()).insert(rel.to_string(), Some(Arc::new(lut)));
    }
}

fn decode(path: &std::path::Path) -> Option<RgbaImage> {
    let (w, h) = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_dimensions().ok()?;
    if w as u64 * h as u64 > MAX_PIXELS || w > u16::MAX as u32 || h > u16::MAX as u32 {
        return None;
    }
    Some(image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?.to_rgba8())
}

pub struct Source<'a> {
    pub project: Option<&'a Project>,
    pub images: &'a Images,
}

/// One artboard, `width` pixels wide.
pub fn artboard(doc: &Document, id: &NodeId, width: u32, src: &Source) -> Result<RgbaImage, String> {
    let n = doc.get(id).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    let (w, h) = size_for(n, width);
    if w > MAX_SIDE || h > MAX_SIDE {
        return Err(format!("{w}×{h} supera el máximo de {MAX_SIDE} píxeles"));
    }
    let r = geom::artboard_rect(n);
    let view = Affine::scale_non_uniform(w as f64 / r.width(), h as f64 / r.height()) * Affine::translate((-r.x0, -r.y0));
    Ok(view_image(doc, std::slice::from_ref(id), view, w, h, src))
}

/// Pixel size of an artboard drawn `width` pixels wide.
pub fn size_for(n: &Node, width: u32) -> (u32, u32) {
    let r = geom::artboard_rect(n);
    (width.max(1), ((width as f64 * r.height() / r.width()).round() as u32).max(1))
}

/// Artboards seen through `view` (canvas coordinates to pixels).
pub fn view_image(doc: &Document, boards: &[NodeId], view: Affine, w: u32, h: u32, src: &Source) -> RgbaImage {
    let (w, h) = (w.clamp(1, MAX_SIDE), h.clamp(1, MAX_SIDE));
    let mut c = Canvas::new(w as u16, h as u16);
    let r = Renderer { doc, src };
    for id in boards {
        let Some(n) = doc.get(id).filter(|n| n.class == "Artboard") else {
            continue;
        };
        let rect = geom::artboard_rect(n);
        let tf = view * Affine::translate((rect.x0, rect.y0));
        let local = Rect::new(0.0, 0.0, rect.width(), rect.height());
        c.ctx.set_transform(tf);
        c.ctx.push_clip_layer(&local.to_path(0.1));
        let alpha = 1.0 - num(n, "BackgroundTransparency");
        if alpha > 0.0 {
            c.ctx.set_transform(tf);
            c.ctx.set_paint(rgba(color(n, "Background"), alpha));
            c.ctx.fill_rect(&local);
        }
        r.children(&mut c, &n.children, tf);
        c.ctx.pop_layer();
    }
    c.finish()
}

fn rgba(c: creativity_core::Color3, a: f64) -> AlphaColor<Srgb> {
    AlphaColor::new([c.r.clamp(0.0, 1.0), c.g.clamp(0.0, 1.0), c.b.clamp(0.0, 1.0), a.clamp(0.0, 1.0) as f32])
}

/// Drawing surface that can hand back its pixels midway.
struct Canvas {
    ctx: RenderContext,
    w: u16,
    h: u16,
}

impl Canvas {
    fn new(w: u16, h: u16) -> Self {
        Self { ctx: RenderContext::new(w, h), w, h }
    }

    fn pixmap(&mut self) -> Pixmap {
        let mut p = Pixmap::new(self.w, self.h);
        self.ctx.flush();
        self.ctx.render(&mut p, &mut Resources::new());
        p
    }

    fn finish(mut self) -> RgbaImage {
        let (w, h) = (self.w as u32, self.h as u32);
        RgbaImage::from_raw(w, h, self.pixmap().take_rgba8(ImageAlphaType::Alpha)).expect("size matches")
    }

    /// Draw pixels that already are in this canvas's space.
    fn blit(&mut self, p: Pixmap) {
        let Some(r) = painted(&p) else { return };
        self.ctx.set_transform(Affine::IDENTITY);
        self.ctx.set_paint_transform(Affine::IDENTITY);
        self.ctx.set_paint(Image { image: ImageSource::Pixmap(Arc::new(p)), sampler: ImageSampler { quality: ImageQuality::Low, ..Default::default() } });
        self.ctx.fill_rect(&r);
    }
}

/// Part of a pixmap with something on it; filters only pay for that.
fn painted(p: &Pixmap) -> Option<Rect> {
    let w = p.width() as usize;
    let (mut x0, mut x1, mut y0, mut y1) = (w, 0, usize::MAX, 0);
    for (y, row) in p.data().chunks_exact(w).enumerate() {
        if let Some(a) = row.iter().position(|q| q.a > 0) {
            let z = row.iter().rposition(|q| q.a > 0).unwrap_or(a);
            (x0, x1) = (x0.min(a), x1.max(z + 1));
            (y0, y1) = (y0.min(y), y + 1);
        }
    }
    (x1 > 0).then(|| Rect::new(x0 as f64, y0 as f64, x1 as f64, y1 as f64))
}

struct Renderer<'a> {
    doc: &'a Document,
    src: &'a Source<'a>,
}

fn shown(n: &Node) -> bool {
    !n.meta.editor_hidden && flag(n, "Visible")
}

impl Renderer<'_> {
    /// Draw siblings bottom to top, with masks and adjustments.
    fn children(&self, c: &mut Canvas, ids: &[NodeId], tf: Affine) {
        let nodes: Vec<&Node> = ids.iter().filter_map(|i| self.doc.get(i)).filter(|n| crate::schema::is_layer(&n.class) && shown(n)).collect();
        // Adjustments change what is below them, so they need real pixels.
        if nodes.iter().any(|n| n.class == "Adjust") {
            let mut sub = Canvas::new(c.w, c.h);
            let mut from = 0;
            for (i, n) in nodes.iter().enumerate() {
                if n.class == "Adjust" {
                    self.masked(&mut sub, &nodes[from..i], tf);
                    let mut p = sub.pixmap();
                    let weight = self.area(n, tf, c.w, c.h);
                    adjust_pixmap(&mut p, &Adjust::of_in(n, self.src), weight.as_deref());
                    sub = Canvas::new(c.w, c.h);
                    sub.blit(p);
                    from = i + 1;
                }
            }
            self.masked(&mut sub, &nodes[from..], tf);
            c.blit(sub.pixmap());
            return;
        }
        self.masked(c, &nodes, tf);
    }

    /// How much an adjustment acts on each pixel (0 to 1): its zone times
    /// the layers inside it, maybe inverted. None when it acts everywhere.
    fn area(&self, n: &Node, tf: Affine, w: u16, h: u16) -> Option<Vec<f32>> {
        let atf = tf * geom::transform(self.doc, n);
        let kind = get(n, "Area");
        let masks = n.children.iter().filter_map(|i| self.doc.get(i)).any(|c| crate::schema::is_layer(&c.class) && shown(c));
        let invert = flag(n, "AreaInvert");
        if kind == "All" && !masks && !invert {
            return None;
        }
        let (w, h) = (w as usize, h as usize);
        let mut out = vec![1.0f32; w * h];
        if kind != "All" && atf.determinant().abs() > 1e-12 {
            let inv = atf.inverse();
            let (a, b) = (geom::v(vec2(n, "AreaFrom")), geom::v(vec2(n, "AreaTo")));
            let (d, feather) = (b - a, num(n, "AreaFeather"));
            let (len2, r) = (d.hypot2(), d.hypot());
            let smooth = |t: f64| t * t * (3.0 - 2.0 * t);
            for (i, o) in out.iter_mut().enumerate() {
                let q = (inv * Point::new((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)).to_vec2() - a;
                *o = if kind == "Linear" {
                    // Full at the start, none at the end.
                    if len2 < 1e-9 { 1.0 } else { 1.0 - smooth((q.dot(d) / len2).clamp(0.0, 1.0)) }
                } else {
                    let (dist, inner) = (q.hypot(), r * (1.0 - feather));
                    if dist <= inner && r > 1e-9 {
                        1.0
                    } else if dist >= r {
                        0.0
                    } else {
                        1.0 - smooth((dist - inner) / (r - inner))
                    }
                } as f32;
            }
        }
        if masks {
            let mut m = Canvas::new(w as u16, h as u16);
            self.children(&mut m, &n.children, atf);
            for (o, px) in out.iter_mut().zip(m.pixmap().data()) {
                *o *= px.a as f32 / 255.0;
            }
        }
        if invert {
            out.iter_mut().for_each(|o| *o = 1.0 - *o);
        }
        Some(out)
    }

    /// A mask shows the siblings above it only where it paints.
    fn masked(&self, c: &mut Canvas, nodes: &[&Node], tf: Affine) {
        let Some(i) = nodes.iter().position(|n| flag(n, "Mask")) else {
            for n in nodes {
                self.node(c, n, tf);
            }
            return;
        };
        for n in &nodes[..i] {
            self.node(c, n, tf);
        }
        let mut m = Canvas::new(c.w, c.h);
        self.node(&mut m, nodes[i], tf);
        let mask = Mask::new_alpha(&m.pixmap());
        // Rendered apart: masks must match the context's size, and a filter
        // layer around this one may have shifted it.
        let mut sub = Canvas::new(c.w, c.h);
        sub.ctx.push_mask_layer(mask);
        self.masked(&mut sub, &nodes[i + 1..], tf);
        sub.ctx.pop_layer();
        c.blit(sub.pixmap());
    }

    fn node(&self, c: &mut Canvas, n: &Node, parent: Affine) {
        let tf = parent * geom::transform(self.doc, n);
        let alpha = 1.0 - num(n, "Transparency");
        if alpha <= 0.0 || tf.determinant().abs() < 1e-9 {
            return;
        }
        let blend = blend(&get(n, "Blend"));
        let mut layers = 0;
        if alpha < 1.0 || blend != BlendMode::default() {
            c.ctx.push_layer(None, Some(blend), Some(alpha as f32), None, None);
            layers += 1;
        }
        // Effects are measured in document units whatever the rotation.
        let k = tf.determinant().abs().sqrt();
        let shadow = 1.0 - num(n, "ShadowTransparency");
        let blur = if get(n, "BlurKind") == "Gaussian" { num(n, "Blur") / 2.0 * k } else { 0.0 };
        let plain = |c: &mut Canvas| {
            let mut inner = 0;
            if blur > 0.05 {
                c.ctx.set_transform(Affine::IDENTITY);
                c.ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::gaussian_blur(blur as f32, EdgeMode::None)));
                inner += 1;
            }
            self.content(c, n, tf);
            for _ in 0..inner {
                c.ctx.pop_layer();
            }
        };
        let fx = Fx::of(n, parent, k);
        let content = |c: &mut Canvas| match &fx {
            Some(fx) => {
                let mut sub = Canvas::new(c.w, c.h);
                plain(&mut sub);
                let mut p = sub.pixmap();
                fx.apply(&mut p);
                c.blit(p);
            }
            None => plain(c),
        };
        if shadow > 0.0 {
            // Drawn by hand: the shadow falls in artboard axes even when the
            // layer is rotated.
            let mut sub = Canvas::new(c.w, c.h);
            content(&mut sub);
            let mut p = sub.pixmap();
            let col = color(n, "ShadowColor").to_rgb8();
            c.blit_shadow(&mut p, col, shadow, parent, crate::geom::v(vec2(n, "ShadowOffset")), num(n, "ShadowBlur") / 2.0 * k);
            c.blit(sub.pixmap());
        } else {
            content(c);
        }
        for _ in 0..layers {
            c.ctx.pop_layer();
        }
    }

    fn content(&self, c: &mut Canvas, n: &Node, tf: Affine) {
        match n.class.as_str() {
            "Group" => self.children(c, &n.children, tf),
            "Paint" => self.paint(c, n, tf),
            "Image" => self.image(c, n, tf),
            _ => {
                let path = geom::outline(self.doc, n);
                if !path.is_empty() {
                    shape(c, n, &path, tf);
                }
            }
        }
    }

    fn paint(&self, c: &mut Canvas, n: &Node, tf: Affine) {
        // Erasing must not reach what is under the layer.
        c.ctx.push_layer(None, None, None, None, None);
        for s in n.children.iter().filter_map(|i| self.doc.get(i)).filter(|s| s.class == "Stroke") {
            let path = geom::parse(&get(s, "D")).unwrap_or_default();
            if path.is_empty() {
                continue;
            }
            let compose = if flag(s, "Erase") { Compose::DestOut } else { Compose::SrcOver };
            c.ctx.push_layer(None, Some(BlendMode::new(Mix::Normal, compose)), Some((1.0 - num(s, "Transparency")) as f32), None, None);
            let clip = geom::parse(&get(s, "Clip")).unwrap_or_default();
            if !clip.is_empty() {
                c.ctx.set_transform(tf);
                c.ctx.push_clip_layer(&clip);
            }
            let (width, soft) = (num(s, "Width"), 1.0 - num(s, "Hardness"));
            let std = width * soft / 4.0 * tf.determinant().abs().sqrt();
            if std > 0.05 {
                c.ctx.set_transform(Affine::IDENTITY);
                c.ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::gaussian_blur(std as f32, EdgeMode::None)));
            }
            c.ctx.set_transform(tf);
            c.ctx.set_paint(rgba(color(s, "Color"), 1.0));
            if flag(s, "Filled") {
                c.ctx.set_fill_rule(Fill::NonZero);
                c.ctx.fill_path(&path);
            } else {
                // The soft edge reaches outside: keep the same visual width.
                c.ctx.set_stroke(Stroke::new(width * (1.0 - soft * 0.5)).with_caps(Cap::Round).with_join(Join::Round));
                c.ctx.stroke_path(&path);
            }
            if std > 0.05 {
                c.ctx.pop_layer();
            }
            if !clip.is_empty() {
                c.ctx.pop_layer();
            }
            c.ctx.pop_layer();
        }
        c.ctx.pop_layer();
    }

    fn image(&self, c: &mut Canvas, n: &Node, tf: Affine) {
        let s = vec2(n, "Size");
        let rect = Rect::new(0.0, 0.0, (s.x as f64).max(0.0), (s.y as f64).max(0.0));
        let Some(img) = n.meta.local_image.as_ref().and_then(|rel| self.src.images.get(self.src.project, rel)) else {
            // Placeholder, so a missing file is visible.
            c.ctx.set_transform(tf);
            c.ctx.set_paint(AlphaColor::<Srgb>::from_rgba8(150, 150, 160, 90));
            c.ctx.fill_rect(&rect);
            return;
        };
        let (iw, ih) = (img.width() as f64, img.height() as f64);
        let (a, b) = (vec2(n, "CropMin"), vec2(n, "CropMax"));
        let (x0, y0) = (a.x.clamp(0.0, 1.0) as f64 * iw, a.y.clamp(0.0, 1.0) as f64 * ih);
        let (cw, ch) = ((b.x.clamp(0.0, 1.0) as f64 * iw - x0).max(1.0), (b.y.clamp(0.0, 1.0) as f64 * ih - y0).max(1.0));
        // Shrink first when drawn much smaller: bilinear sampling would alias.
        let k = tf.determinant().abs().sqrt();
        let ratio = (cw / (rect.width() * k).max(1.0)).min(ch / (rect.height() * k).max(1.0));
        let shrink = if ratio > 1.5 { ratio } else { 1.0 };
        let mut px = if shrink > 1.0 { image::imageops::thumbnail(&*img, ((iw / shrink).round() as u32).max(1), ((ih / shrink).round() as u32).max(1)) } else { (*img).clone() };
        let adj = Adjust::of_in(n, self.src);
        if !adj.is_none() {
            // The vignette darkens towards the corners of the part shown.
            let (k, kx, ky) = (px.width() as f32 / iw as f32, x0 as f32, y0 as f32);
            let (cw32, ch32) = (cw as f32, ch as f32);
            for (x, y, p) in px.enumerate_pixels_mut() {
                let [r, g, b, a] = p.0;
                let v = if adj.has_vignette() { Adjust::vignette_at((x as f32 + 0.5) / k - kx, (y as f32 + 0.5) / k - ky, cw32, ch32) } else { 0.0 };
                let o = adj.apply_at([r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0], v);
                p.0 = [(o[0] * 255.0).round() as u8, (o[1] * 255.0).round() as u8, (o[2] * 255.0).round() as u8, a];
            }
        }
        let (sx, sy) = (px.width() as f64 / iw, px.height() as f64 / ih);
        let (w, h) = (px.width() as u16, px.height() as u16);
        let pm = Pixmap::from_parts(px.into_raw(), w, h, PixelMetadata { alpha_type: ImageAlphaType::Alpha, may_have_transparency: true });
        c.ctx.set_transform(tf);
        c.ctx.set_paint_transform(Affine::scale_non_uniform(rect.width() / (cw * sx), rect.height() / (ch * sy)) * Affine::translate((-x0 * sx, -y0 * sy)));
        c.ctx.set_paint(Image { image: ImageSource::Pixmap(Arc::new(pm)), sampler: ImageSampler { quality: ImageQuality::Medium, ..Default::default() } });
        c.ctx.fill_rect(&rect);
        c.ctx.set_paint_transform(Affine::IDENTITY);
    }
}

impl Canvas {
    fn blit_shadow(&mut self, p: &mut Pixmap, col: [u8; 3], alpha: f64, parent: Affine, offset: Vec2, std: f64) {
        let Some(r) = painted(p) else { return };
        for px in p.data_mut() {
            let a = (px.a as f64 * alpha).round() as u32;
            let m = |c: u8| ((c as u32 * a + 127) / 255) as u8;
            *px = PremulRgba8 { r: m(col[0]), g: m(col[1]), b: m(col[2]), a: a as u8 };
        }
        p.set_may_have_transparency(true);
        let d = parent * Point::new(offset.x, offset.y) - parent * Point::ORIGIN;
        let blurred = std > 0.05;
        if blurred {
            self.ctx.set_transform(Affine::IDENTITY);
            self.ctx.push_filter_layer(Filter::from_primitive(FilterPrimitive::gaussian_blur(std as f32, EdgeMode::None)));
        }
        self.ctx.set_transform(Affine::translate(d));
        self.ctx.set_paint_transform(Affine::IDENTITY);
        self.ctx.set_paint(Image { image: ImageSource::Pixmap(Arc::new(p.clone())), sampler: ImageSampler { quality: ImageQuality::Medium, ..Default::default() } });
        self.ctx.fill_rect(&r);
        if blurred {
            self.ctx.pop_layer();
        }
    }
}

fn shape(c: &mut Canvas, n: &Node, path: &BezPath, tf: Affine) {
    c.ctx.set_transform(tf);
    c.ctx.set_paint_transform(Affine::IDENTITY);
    if let Some(p) = fill_paint(n, path.bounding_box()) {
        c.ctx.set_paint(p);
        c.ctx.set_fill_rule(if geom::even_odd(n) { Fill::EvenOdd } else { Fill::NonZero });
        c.ctx.fill_path(path);
    }
    let t = num(n, "Thickness");
    let alpha = 1.0 - num(n, "StrokeTransparency");
    if t > 0.0 && alpha > 0.0 {
        c.ctx.set_paint(rgba(color(n, "StrokeColor"), alpha));
        c.ctx.set_stroke(Stroke::new(t).with_caps(Cap::Round).with_join(join(&get(n, "Join"))));
        c.ctx.stroke_path(path);
    }
}

pub fn join(s: &str) -> Join {
    match s {
        "Miter" => Join::Miter,
        "Bevel" => Join::Bevel,
        _ => Join::Round,
    }
}

/// Gradient line through a box at an angle (0 = left to right, 90 = downwards).
pub fn gradient_line(b: Rect, degrees: f64) -> (Point, Point) {
    let a = degrees.to_radians();
    let d = Vec2::new(a.cos(), a.sin());
    let half = (b.width() * d.x.abs() + b.height() * d.y.abs()) / 2.0;
    (b.center() - d * half, b.center() + d * half)
}

fn fill_paint(n: &Node, b: Rect) -> Option<PaintType> {
    let (a1, a2) = (1.0 - num(n, "FillTransparency"), 1.0 - num(n, "FillTransparency2"));
    let c1 = rgba(color(n, "Color"), a1);
    let stops = || ColorStops::from([ColorStop::from((0.0, c1)), ColorStop::from((1.0, rgba(color(n, "Color2"), a2)))].as_slice());
    Some(match get(n, "Fill").as_str() {
        "None" => return None,
        "Linear" => {
            let (start, end) = gradient_line(b, num(n, "GradientAngle"));
            Gradient { kind: LinearGradientPosition { start, end }.into(), stops: stops(), ..Default::default() }.into()
        }
        "Radial" => {
            let r = (b.width().max(b.height()) / 2.0).max(0.01) as f32;
            Gradient { kind: RadialGradientPosition { start_center: b.center(), start_radius: 0.0, end_center: b.center(), end_radius: r }.into(), stops: stops(), ..Default::default() }.into()
        }
        _ => c1.into(),
    })
}

fn blend(s: &str) -> BlendMode {
    let mix = match s {
        "Multiply" => Mix::Multiply,
        "Screen" => Mix::Screen,
        "Overlay" => Mix::Overlay,
        "Darken" => Mix::Darken,
        "Lighten" => Mix::Lighten,
        "ColorDodge" => Mix::ColorDodge,
        "ColorBurn" => Mix::ColorBurn,
        "HardLight" => Mix::HardLight,
        "SoftLight" => Mix::SoftLight,
        "Difference" => Mix::Difference,
        "Add" => return BlendMode::new(Mix::Normal, Compose::Plus),
        _ => Mix::Normal,
    };
    BlendMode::new(mix, Compose::SrcOver)
}

/// Colour adjustments of an image or an adjustment layer: the basic ones
/// (brightness, contrast, saturation, hue) and a photo development stage
/// before them (exposure, white balance, highlights and shadows, levels,
/// vibrance and a vignette), in the order a raw developer applies them.
pub struct Adjust {
    brightness: f32,
    contrast: f32,
    saturation: f32,
    hue: [f32; 2],
    exposure: f32,
    temperature: f32,
    tint: f32,
    vibrance: f32,
    highlights: f32,
    shadows: f32,
    black: f32,
    white: f32,
    gamma: f32,
    vignette: f32,
    curve: Option<crate::develop::ParametricCurve>,
    mixer: crate::develop::Mixer,
    /// The LUT and how much of it shows; `lut_named` when one is set at all
    /// (even if its file could not be read).
    lut: Option<(Arc<crate::develop::Lut3d>, f32)>,
    lut_named: bool,
}

fn to_linear(v: f32) -> f32 {
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(v: f32) -> f32 {
    if v <= 0.003_130_8 {
        v * 12.92
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

impl Adjust {
    pub fn of(n: &Node) -> Self {
        let h = (num(n, "Hue") as f32).to_radians();
        // Missing level points mean the full range.
        let or = |k: &str, d: f64| if n.get(k).is_some() { num(n, k) } else { d } as f32;
        Self {
            brightness: num(n, "Brightness") as f32,
            contrast: num(n, "Contrast") as f32,
            saturation: num(n, "Saturation") as f32,
            hue: [h.cos(), h.sin()],
            exposure: num(n, "Exposure") as f32,
            temperature: num(n, "Temperature") as f32,
            tint: num(n, "Tint") as f32,
            vibrance: num(n, "Vibrance") as f32,
            highlights: num(n, "Highlights") as f32,
            shadows: num(n, "Shadows") as f32,
            black: or("LevelBlack", 0.0),
            white: or("LevelWhite", 1.0),
            gamma: or("Gamma", 1.0),
            vignette: num(n, "Vignette") as f32,
            curve: {
                let amounts = ["CurveShadows", "CurveDarks", "CurveLights", "CurveHighlights"].map(|k| num(n, k));
                amounts.iter().any(|a| *a != 0.0).then(|| crate::develop::ParametricCurve::new(amounts, [0.25, 0.5, 0.75]))
            },
            mixer: {
                let band = |kind: &str| crate::schema::MIX_BANDS.map(|b| num(n, &format!("Mix{b}{kind}")) as f32);
                crate::develop::Mixer { hue: band("Hue"), sat: band("Sat"), lum: band("Lum") }
            },
            lut: None,
            lut_named: !get(n, "Lut").is_empty(),
        }
    }

    /// With its LUT read from the project.
    pub fn of_in(n: &Node, src: &Source) -> Self {
        let mut a = Self::of(n);
        let rel = get(n, "Lut");
        if !rel.is_empty() {
            let amount = if n.get("LutAmount").is_some() { num(n, "LutAmount") } else { 1.0 } as f32;
            a.lut = src.images.lut(src.project, &rel).filter(|_| amount > 0.0).map(|l| (l, amount.clamp(0.0, 1.0)));
        }
        a
    }

    fn develops(&self) -> bool {
        self.exposure != 0.0 || self.temperature != 0.0 || self.tint != 0.0 || self.vibrance != 0.0 || self.highlights != 0.0 || self.shadows != 0.0 || self.black != 0.0 || self.white != 1.0 || self.gamma != 1.0 || self.curve.is_some() || !self.mixer.is_neutral() || self.lut.is_some()
    }

    pub fn is_none(&self) -> bool {
        self.brightness == 0.0 && self.contrast == 0.0 && self.saturation == 0.0 && self.hue[1] == 0.0 && self.hue[0] > 0.0 && !self.develops() && self.vignette == 0.0 && !self.lut_named
    }

    /// Does it darken or lighten by place (and so needs [`Adjust::apply_at`])?
    pub fn has_vignette(&self) -> bool {
        self.vignette != 0.0
    }

    /// How much of the vignette a pixel gets: 0 in the middle of a
    /// `w` × `h` area, 1 in its corners.
    pub fn vignette_at(x: f32, y: f32, w: f32, h: f32) -> f32 {
        let (dx, dy) = ((x / w.max(1.0)) * 2.0 - 1.0, (y / h.max(1.0)) * 2.0 - 1.0);
        let r = ((dx * dx + dy * dy) / 2.0).sqrt();
        let t = ((r - 0.35) / 0.65).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    /// The development stage: light, colour balance and tones.
    fn develop(&self, rgb: [f32; 3]) -> [f32; 3] {
        let mut c = rgb;
        if self.exposure != 0.0 || self.temperature != 0.0 || self.tint != 0.0 {
            // In linear light, as a camera would: stops double the light; warm
            // adds red and takes blue, tint takes green towards magenta.
            let k = 2f32.powf(self.exposure);
            let gains = [1.0 + 0.25 * self.temperature, 1.0 - 0.2 * self.tint, 1.0 - 0.25 * self.temperature];
            for (v, g) in c.iter_mut().zip(gains) {
                *v = to_srgb((to_linear(v.clamp(0.0, 1.0)) * k * g.max(0.0)).min(1.0));
            }
        }
        if self.highlights != 0.0 || self.shadows != 0.0 {
            // Each moves its own third of the tones and leaves black and white.
            let l = luma(c).clamp(0.0, 1.0);
            let ws = l * (1.0 - l) * (1.0 - l) * 6.75;
            let wh = l * l * (1.0 - l) * 6.75;
            let to = (l + 0.25 * (self.shadows * ws + self.highlights * wh)).clamp(0.0, 1.0);
            if l > 1e-4 {
                c = c.map(|v| (v * to / l).clamp(0.0, 1.0));
            } else {
                c = c.map(|v| v + to);
            }
        }
        if self.black != 0.0 || self.white != 1.0 || self.gamma != 1.0 {
            let span = (self.white - self.black).max(1e-3);
            let g = 1.0 / self.gamma.max(0.01);
            c = c.map(|v| ((v - self.black) / span).clamp(0.0, 1.0).powf(g));
        }
        if self.vibrance != 0.0 {
            // Dull colours move more than vivid ones, so skin keeps its tone.
            let (hi, lo) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let k = 1.0 + self.vibrance * (1.0 - (hi - lo)).clamp(0.0, 1.0);
            let l = luma(c);
            c = c.map(|v| (l + (v - l) * k).clamp(0.0, 1.0));
        }
        if let Some(curve) = &self.curve {
            c = c.map(|v| curve.at(v));
        }
        if !self.mixer.is_neutral() {
            c = self.mixer.apply(c.map(to_linear)).map(|v| to_srgb(v.clamp(0.0, 1.0)));
        }
        if let Some((lut, amount)) = &self.lut {
            let o = lut.apply(c);
            c = [0, 1, 2].map(|i| (c[i] + (o[i] - c[i]) * amount).clamp(0.0, 1.0));
        }
        c
    }

    /// Straight RGB in and out, at a pixel that gets `vignette` (0 to 1) of
    /// the vignette.
    pub fn apply_at(&self, rgb: [f32; 3], vignette: f32) -> [f32; 3] {
        let mut o = self.apply(rgb);
        if self.vignette != 0.0 && vignette > 0.0 {
            let k = 1.0 + self.vignette * 0.8 * vignette;
            o = if self.vignette < 0.0 { o.map(|v| v * k) } else { o.map(|v| 1.0 - (1.0 - v) * (2.0 - k)) };
        }
        o
    }

    /// Straight RGB in and out.
    pub fn apply(&self, rgb: [f32; 3]) -> [f32; 3] {
        let rgb = if self.develops() { self.develop(rgb) } else { rgb };
        let [r, g, b] = rgb;
        let (c, s) = (self.hue[0], self.hue[1]);
        // Luminance-preserving hue rotation (the one SVG defines).
        let m = [
            [0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928],
            [0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283],
            [0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072],
        ];
        let mut o = m.map(|row| row[0] * r + row[1] * g + row[2] * b);
        let l = 0.2126 * o[0] + 0.7152 * o[1] + 0.0722 * o[2];
        // Contrast 1 triples the distance to middle gray; -1 flattens it.
        let k = if self.contrast > 0.0 { 1.0 + self.contrast * 2.0 } else { 1.0 + self.contrast };
        for v in &mut o {
            *v = l + (*v - l) * (1.0 + self.saturation);
            *v = ((*v - 0.5) * k + 0.5 + self.brightness).clamp(0.0, 1.0);
        }
        o
    }
}

/// Adjust every pixel, each by its `weight` (0 to 1) when there is one.
fn adjust_pixmap(p: &mut Pixmap, adj: &Adjust, weight: Option<&[f32]>) {
    if adj.is_none() {
        return;
    }
    let (w, h) = (p.width() as usize, p.height() as usize);
    for (i, px) in p.data_mut().iter_mut().enumerate() {
        let k = weight.and_then(|ws| ws.get(i).copied()).unwrap_or(1.0);
        if px.a == 0 || k <= 0.0 {
            continue;
        }
        let a = px.a as f32;
        let v = if adj.has_vignette() { Adjust::vignette_at((i % w.max(1)) as f32 + 0.5, (i / w.max(1)) as f32 + 0.5, w as f32, h as f32) } else { 0.0 };
        let input = [px.r as f32 / a, px.g as f32 / a, px.b as f32 / a].map(|v| v.min(1.0));
        let mut o = adj.apply_at(input, v);
        if k < 1.0 {
            o = [0, 1, 2].map(|c| input[c] + (o[c] - input[c]) * k);
        }
        let m = |v: f32| (v * a).round() as u8;
        *px = PremulRgba8 { r: m(o[0]), g: m(o[1]), b: m(o[2]), a: px.a };
    }
}

/// Does the layer have effects worked out on its pixels (glow, distortion,
/// or a blur other than the plain one)?
pub fn has_pixel_effects(n: &Node) -> bool {
    (num(n, "Blur") > 0.0 && get(n, "BlurKind") != "Gaussian") || num(n, "Glow") > 0.0 || (get(n, "Distort") != "None" && num(n, "DistortAmount") != 0.0)
}

/// How far those effects may reach past the layer, in document units; zoom
/// and spin blurs add a share of the layer's size on top.
pub fn effects_reach(n: &Node) -> f64 {
    let mut m = 0.0f64;
    if get(n, "BlurKind") == "Motion" {
        m = m.max(num(n, "Blur") / 2.0);
    }
    if num(n, "Glow") > 0.0 {
        m = m.max(glow_sigma(num(n, "GlowRadius")) * 3.0);
    }
    if matches!(get(n, "Distort").as_str(), "Ripple" | "Wave") {
        m = m.max(num(n, "DistortAmount").abs() * num(n, "DistortSize") / 4.0);
    }
    m + vec2(n, "EffectCenter").x.hypot(vec2(n, "EffectCenter").y) as f64
}

/// The glow's blur for a radius: σ = 0.384 × radius, as EffectCraft fitted it.
fn glow_sigma(radius: f64) -> f64 {
    radius * 0.384
}

/// A layer's pixel effects, measured in canvas pixels.
struct Fx {
    /// Motion (length), zoom (fraction of the distance) or spin (degrees).
    blur: Option<(String, f64)>,
    /// Direction of the motion blur and of the waves, in canvas axes.
    dir: (f64, f64),
    glow: Option<(f32, f64, f32, [f32; 3])>,
    distort: Option<(String, f64, f64)>,
    offset: Vec2,
    reach: f64,
}

impl Fx {
    fn of(n: &Node, parent: Affine, k: f64) -> Option<Self> {
        if !has_pixel_effects(n) {
            return None;
        }
        // Angles and offsets are in the artboard's axes, like the shadow.
        let a = num(n, "BlurAngle").to_radians();
        let v = parent * Point::new(a.cos(), a.sin()) - parent * Point::ORIGIN;
        let dir = if v.hypot() > 1e-9 { (v.x / v.hypot(), v.y / v.hypot()) } else { (1.0, 0.0) };
        let amount = num(n, "Blur");
        let blur = match get(n, "BlurKind").as_str() {
            _ if amount <= 0.0 => None,
            "Motion" => Some(("Motion".into(), amount * k)),
            "Zoom" => Some(("Zoom".into(), amount / 200.0)),
            "Spin" => Some(("Spin".into(), amount * 0.25)),
            _ => None,
        };
        let glow = (num(n, "Glow") > 0.0).then(|| {
            let c = color(n, "GlowColor");
            (num(n, "GlowThreshold") as f32, glow_sigma(num(n, "GlowRadius")) * k, num(n, "Glow") as f32, [c.r, c.g, c.b])
        });
        let kind = get(n, "Distort");
        let d = num(n, "DistortAmount");
        let distort = (kind != "None" && d != 0.0).then(|| (kind, d, num(n, "DistortSize") * k));
        let o = geom::v(vec2(n, "EffectCenter"));
        let offset = parent * Point::new(o.x, o.y) - parent * Point::ORIGIN;
        Some(Self { blur, dir, glow, distort, offset, reach: effects_reach(n) * k + 2.0 })
    }

    fn apply(&self, p: &mut Pixmap) {
        let Some(r) = painted(p) else { return };
        let (pw, ph) = (p.width() as usize, p.height() as usize);
        let whole = matches!(self.blur.as_ref().map(|b| b.0.as_str()), Some("Zoom" | "Spin"));
        let reg = if whole { Rect::new(0.0, 0.0, pw as f64, ph as f64) } else { r.inflate(self.reach, self.reach).intersect(Rect::new(0.0, 0.0, pw as f64, ph as f64)) };
        let (x0, y0) = (reg.x0.floor().max(0.0) as usize, reg.y0.floor().max(0.0) as usize);
        let (x1, y1) = ((reg.x1.ceil() as usize).min(pw), (reg.y1.ceil() as usize).min(ph));
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        let mut img = crate::effects::Img::new(x1 - x0, y1 - y0);
        let data = p.data();
        for y in y0..y1 {
            for x in x0..x1 {
                let q = data[y * pw + x];
                img.data[(y - y0) * img.w + x - x0] = [q.r, q.g, q.b, q.a].map(|v| v as f32 / 255.0);
            }
        }
        let c = (r.center().x + self.offset.x - x0 as f64, r.center().y + self.offset.y - y0 as f64);
        let radius = r.width().hypot(r.height()) / 2.0;
        use crate::effects as e;
        if let Some((kind, amount, size)) = &self.distort {
            img = match kind.as_str() {
                "Twirl" => e::twirl(&img, c, radius, amount * std::f64::consts::TAU),
                "Bulge" => e::bulge(&img, c, radius, *amount),
                "Ripple" => e::ripple(&img, c, radius + self.reach, *size, amount * size / 4.0),
                "Wave" => e::wave(&img, self.dir, *size, amount * size / 4.0),
                _ => img,
            };
        }
        if let Some((kind, amount)) = &self.blur {
            img = match kind.as_str() {
                "Motion" => e::directional_blur(&img, self.dir, *amount),
                "Zoom" => e::radial_blur(&img, c, *amount, true),
                _ => e::radial_blur(&img, c, *amount, false),
            };
        }
        if let Some((thr, sigma, intensity, tint)) = self.glow {
            e::glow(&mut img, thr, sigma, intensity, tint);
        }
        let out = p.data_mut();
        for y in y0..y1 {
            for x in x0..x1 {
                let v = img.data[(y - y0) * img.w + x - x0];
                let a = v[3].clamp(0.0, 1.0);
                let m = |c: f32| (c.clamp(0.0, a) * 255.0).round() as u8;
                out[y * pw + x] = PremulRgba8 { r: m(v[0]), g: m(v[1]), b: m(v[2]), a: (a * 255.0).round() as u8 };
            }
        }
        p.set_may_have_transparency(true);
    }
}

/// Black and white points that stretch a photo's tones to the full range,
/// leaving out the darkest and brightest half percent (transparent pixels
/// do not count). None when it has no visible pixels.
pub fn auto_levels(img: &RgbaImage) -> Option<(f64, f64)> {
    let mut hist = [0u64; 256];
    for p in img.pixels().filter(|p| p.0[3] > 0) {
        let [r, g, b, _] = p.0;
        hist[((0.2126 * r as f32 + 0.7152 * g as f32 + 0.0722 * b as f32).round() as usize).min(255)] += 1;
    }
    let total: u64 = hist.iter().sum();
    if total == 0 {
        return None;
    }
    let clip = total / 200;
    let pick = |order: Vec<usize>| {
        let mut seen = 0;
        order.into_iter().find(|&i| {
            seen += hist[i];
            seen > clip
        })
    };
    let lo = pick((0..256).collect())?;
    let hi = pick((0..256).rev().collect())?;
    // A flat picture keeps a sensible span.
    let (lo, hi) = if hi <= lo + 8 { (lo.saturating_sub(4), (hi + 4).min(255)) } else { (lo, hi) };
    Some((lo as f64 / 255.0, hi as f64 / 255.0))
}

pub fn png(img: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = std::io::Cursor::new(Vec::new());
    image::write_buffer_with_format(&mut out, img, img.width(), img.height(), image::ExtendedColorType::Rgba8, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}

/// JPEG has no transparency: it is flattened over white.
pub fn jpeg(img: &RgbaImage, quality: u8) -> Result<Vec<u8>, String> {
    let rgb: Vec<u8> = img
        .pixels()
        .flat_map(|p| {
            let a = p.0[3] as u32;
            [0, 1, 2].map(|i| ((p.0[i] as u32 * a + 255 * (255 - a) + 127) / 255) as u8)
        })
        .collect();
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100)).encode(&rgb, img.width(), img.height(), image::ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::geom::tests::{add, board, vec};
    use creativity_core::{Color3, Value};

    pub fn draw(d: &Document, a: &NodeId, w: u32) -> RgbaImage {
        artboard(d, a, w, &Source { project: None, images: &Images::default() }).unwrap()
    }
    fn rect(x: f32, y: f32, w: f32, h: f32, c: [u8; 3]) -> Node {
        Node::new("Rectangle", "r").prop("Position", vec(x, y)).prop("Size", vec(w, h)).prop("Color", Value::Color3(Color3::rgb8(c[0], c[1], c[2])))
    }
    fn near(a: image::Rgba<u8>, b: [u8; 4]) -> bool {
        a.0.iter().zip(b).all(|(x, y)| x.abs_diff(y) <= 3)
    }
    const RED: [u8; 3] = [255, 0, 0];

    #[test]
    fn fills_scale_and_stay_transparent_outside() {
        let (mut d, a) = board(10.0, 20.0);
        add(&mut d, Some(&a), rect(0.0, 0.0, 5.0, 20.0, RED));
        let i = draw(&d, &a, 40);
        assert_eq!(i.dimensions(), (40, 80));
        assert!(near(*i.get_pixel(5, 40), [255, 0, 0, 255]) && near(*i.get_pixel(30, 40), [0, 0, 0, 0]));
        assert!(artboard(&d, &a, 9000, &Source { project: None, images: &Images::default() }).is_err());
    }

    #[test]
    fn opacity_blend_and_gradient() {
        let (mut d, a) = board(10.0, 10.0);
        d.set_property(&a, "BackgroundTransparency", Some(Value::Number(0.0))).unwrap();
        add(&mut d, Some(&a), rect(0.0, 0.0, 5.0, 10.0, RED).prop("Transparency", Value::Number(0.5)));
        add(&mut d, Some(&a), rect(5.0, 0.0, 5.0, 10.0, [255, 255, 0]).prop("Blend", Value::enum_item("GfxBlend", "Multiply")));
        let i = draw(&d, &a, 10);
        assert!(near(*i.get_pixel(2, 5), [255, 128, 128, 255]), "{:?}", i.get_pixel(2, 5));
        assert!(near(*i.get_pixel(7, 5), [255, 255, 0, 255]));
        let (mut d, a) = board(100.0, 10.0);
        add(
            &mut d,
            Some(&a),
            rect(0.0, 0.0, 100.0, 10.0, [0, 0, 0]).prop("Fill", Value::enum_item("GfxFill", "Linear")).prop("GradientAngle", Value::Number(0.0)).prop("Color2", Value::Color3(Color3::rgb8(255, 255, 255))),
        );
        let i = draw(&d, &a, 100);
        assert!(i.get_pixel(5, 5).0[0] < 30 && i.get_pixel(95, 5).0[0] > 225 && i.get_pixel(50, 5).0[0].abs_diff(128) < 12);
    }

    #[test]
    fn masks_clip_only_what_is_above() {
        let (mut d, a) = board(30.0, 10.0);
        add(&mut d, Some(&a), rect(0.0, 0.0, 10.0, 10.0, [0, 0, 255]));
        add(&mut d, Some(&a), rect(10.0, 0.0, 10.0, 10.0, [9, 9, 9]).prop("Mask", Value::Bool(true)));
        add(&mut d, Some(&a), rect(0.0, 0.0, 30.0, 10.0, RED));
        let i = draw(&d, &a, 30);
        assert!(near(*i.get_pixel(5, 5), [0, 0, 255, 255]) && near(*i.get_pixel(15, 5), [255, 0, 0, 255]) && near(*i.get_pixel(25, 5), [0, 0, 0, 0]));
    }

    #[test]
    fn erasing_stays_inside_its_layer_and_selection() {
        let (mut d, a) = board(30.0, 10.0);
        add(&mut d, Some(&a), rect(0.0, 0.0, 30.0, 10.0, RED));
        let p = add(&mut d, Some(&a), Node::new("Paint", "p"));
        let st = |d: &str| Node::new("Stroke", "s").prop("D", Value::String(d.into())).prop("Width", Value::Number(10.0));
        add(&mut d, Some(&p), st("M0 5 L30 5").prop("Color", Value::Color3(Color3::rgb8(0, 255, 0))));
        add(&mut d, Some(&p), st("M15 5 L30 5").prop("Erase", Value::Bool(true)).prop("Clip", Value::String("M0 0 H20 V10 H0 Z".into())));
        let i = draw(&d, &a, 30);
        assert!(near(*i.get_pixel(5, 5), [0, 255, 0, 255]), "painted");
        assert!(near(*i.get_pixel(17, 5), [255, 0, 0, 255]), "erased down to the rectangle");
        assert!(near(*i.get_pixel(25, 5), [0, 255, 0, 255]), "outside the selection");
    }

    #[test]
    fn adjustments_and_images() {
        let (mut d, a) = board(20.0, 10.0);
        add(&mut d, Some(&a), rect(0.0, 0.0, 10.0, 10.0, RED));
        add(&mut d, Some(&a), Node::new("Adjust", "g").prop("Saturation", Value::Number(-1.0)));
        add(&mut d, Some(&a), rect(10.0, 0.0, 10.0, 10.0, RED));
        let i = draw(&d, &a, 20);
        let g = i.get_pixel(5, 5).0;
        assert!(g[0] == g[1] && g[1] == g[2] && g[3] == 255, "{g:?}");
        assert!(near(*i.get_pixel(15, 5), [255, 0, 0, 255]), "above the adjustment");

        let images = Images::default();
        images.insert("x.png", RgbaImage::from_fn(40, 10, |x, _| image::Rgba(if x < 20 { [255, 0, 0, 255] } else { [0, 0, 255, 255] })));
        let (mut d, a) = board(20.0, 10.0);
        let mut n = Node::new("Image", "i").prop("Size", vec(20.0, 10.0)).prop("CropMin", vec(0.25, 0.0));
        n.meta.local_image = Some("x.png".into());
        add(&mut d, Some(&a), n);
        let i = artboard(&d, &a, 30, &Source { project: None, images: &images }).unwrap();
        assert!(near(*i.get_pixel(3, 7), [255, 0, 0, 255]) && near(*i.get_pixel(15, 7), [0, 0, 255, 255]), "{:?}", i.get_pixel(15, 7));
        let hue = Adjust::of(&Node::new("Adjust", "h").prop("Hue", Value::Number(180.0))).apply([1.0, 0.0, 0.0]);
        assert!(hue[0] < 0.1 && hue[1] > 0.3);
    }

    /// An adjustment acts only in its zone and where its layers inside
    /// paint; inverting swaps the two sides.
    #[test]
    fn adjustments_act_in_their_zone_and_under_their_mask_layers() {
        let grey = |p: image::Rgba<u8>| p.0[..3].iter().max().unwrap() - p.0[..3].iter().min().unwrap() <= 4;
        let setup = |props: &[(&str, Value)]| {
            let (mut d, a) = board(40.0, 10.0);
            add(&mut d, Some(&a), rect(0.0, 0.0, 40.0, 10.0, RED));
            let mut n = Node::new("Adjust", "z").prop("Saturation", Value::Number(-1.0));
            for (k, v) in props {
                n = n.prop(k, v.clone());
            }
            let id = add(&mut d, Some(&a), n);
            (d, a, id)
        };
        // Linear: full at the start, nothing past the end.
        let (d, a, _) = setup(&[("Area", Value::enum_item("GfxArea", "Linear")), ("AreaFrom", vec(0.0, 0.0)), ("AreaTo", vec(20.0, 0.0))]);
        let i = draw(&d, &a, 40);
        assert!(grey(*i.get_pixel(0, 5)) && near(*i.get_pixel(30, 5), [255, 0, 0, 255]));
        let mid = i.get_pixel(10, 5).0;
        assert!(mid[1] > 0 && mid[0] > mid[1], "half way it is half grey: {mid:?}");
        // Radial and inverted: the centre keeps its colour, the outside greys.
        let (d, a, _) = setup(&[("Area", Value::enum_item("GfxArea", "Radial")), ("AreaFrom", vec(20.0, 5.0)), ("AreaTo", vec(25.0, 5.0)), ("AreaInvert", Value::Bool(true))]);
        let i = draw(&d, &a, 40);
        assert!(near(*i.get_pixel(20, 5), [255, 0, 0, 255]) && grey(*i.get_pixel(2, 5)));
        // A layer inside paints the mask: only under it is grey.
        let (mut d, a, id) = setup(&[]);
        add(&mut d, Some(&id), rect(30.0, 0.0, 10.0, 10.0, [0, 0, 0]));
        let i = draw(&d, &a, 40);
        assert!(grey(*i.get_pixel(35, 5)) && near(*i.get_pixel(10, 5), [255, 0, 0, 255]), "the mask layer itself is not drawn");
    }

    /// Glow spills light out, motion blur smears along its direction and a
    /// distortion moves the pixels, all measured in document units.
    #[test]
    fn layers_glow_blur_and_distort_their_pixels() {
        let lone = |props: &[(&str, Value)]| {
            let (mut d, a) = board(40.0, 40.0);
            let mut n = rect(15.0, 15.0, 10.0, 10.0, [255, 255, 255]);
            for (k, v) in props {
                n = n.prop(k, v.clone());
            }
            add(&mut d, Some(&a), n);
            draw(&d, &a, 80)
        };
        let plain = lone(&[]);
        assert_eq!(plain.get_pixel(20, 40).0[3], 0);
        let glow = lone(&[("Glow", Value::Number(2.0)), ("GlowRadius", Value::Number(6.0)), ("GlowThreshold", Value::Number(0.0)), ("GlowColor", Value::Color3(Color3::rgb8(255, 120, 0)))]);
        let p = glow.get_pixel(25, 40).0;
        assert!(p[3] > 0 && p[0] > p[2], "the glow reaches out, tinted: {p:?}");
        let motion = lone(&[("Blur", Value::Number(16.0)), ("BlurKind", Value::enum_item("GfxBlurKind", "Motion")), ("BlurAngle", Value::Number(0.0))]);
        assert!(motion.get_pixel(25, 40).0[3] > 0 && motion.get_pixel(40, 25).0[3] == 0, "sideways only");
        let up = lone(&[("Blur", Value::Number(16.0)), ("BlurKind", Value::enum_item("GfxBlurKind", "Motion")), ("BlurAngle", Value::Number(90.0))]);
        assert!(up.get_pixel(40, 25).0[3] > 0 && up.get_pixel(25, 40).0[3] == 0, "turned a quarter, it smears up and down");
        let twirl = lone(&[("Distort", Value::enum_item("GfxDistort", "Twirl")), ("DistortAmount", Value::Number(0.25))]);
        assert!(twirl.as_raw() != plain.as_raw() && twirl.get_pixel(40, 40).0[3] > 200, "the middle stays, the corners turn");
        assert!(has_pixel_effects(&rect(0.0, 0.0, 1.0, 1.0, RED).prop("Glow", Value::Number(1.0))) && !has_pixel_effects(&rect(0.0, 0.0, 1.0, 1.0, RED).prop("Blur", Value::Number(3.0))));
    }

    /// The development stage behaves like a raw developer's: each control
    /// moves its own tones and leaves the rest.
    #[test]
    fn photos_develop_with_exposure_white_balance_tones_and_levels() {
        let adj = |k: &str, v: f64| Adjust::of(&Node::new("Adjust", "a").prop(k, Value::Number(v)));
        let gray = [0.5f32; 3];
        // One stop doubles the light: 0.5 sRGB is 0.214 linear, 0.428 is 0.686 sRGB.
        let up = adj("Exposure", 1.0).apply(gray);
        assert!((up[0] - 0.686).abs() < 0.01 && up[0] == up[2], "{up:?}");
        assert!(adj("Exposure", -1.0).apply(gray)[1] < 0.4);
        let warm = adj("Temperature", 1.0).apply(gray);
        assert!(warm[0] > 0.55 && warm[2] < 0.45, "{warm:?}");
        let magenta = adj("Tint", 1.0).apply(gray);
        assert!(magenta[1] < magenta[0] && magenta[0] == magenta[2], "{magenta:?}");
        // Shadows lift the dark third and leave black, white and the highlights nearly alone.
        let s = adj("Shadows", 1.0);
        assert!(s.apply([0.25; 3])[0] > 0.35, "{:?}", s.apply([0.25; 3]));
        assert_eq!(s.apply([0.0; 3]), [0.0; 3]);
        assert_eq!(s.apply([1.0; 3]), [1.0; 3]);
        assert!(s.apply([0.9; 3])[0] - 0.9 < 0.03);
        let h = adj("Highlights", -1.0);
        assert!(h.apply([0.75; 3])[0] < 0.67 && (h.apply([0.1; 3])[0] - 0.1).abs() < 0.02);
        // Levels stretch 0.2–0.8 to the full range; gamma lifts the middle.
        let lv = Adjust::of(&Node::new("Adjust", "l").prop("LevelBlack", Value::Number(0.2)).prop("LevelWhite", Value::Number(0.8)));
        assert_eq!(lv.apply([0.2; 3]), [0.0; 3]);
        assert_eq!(lv.apply([0.8; 3]), [1.0; 3]);
        assert!((lv.apply([0.5; 3])[0] - 0.5).abs() < 1e-4);
        assert!(adj("Gamma", 2.0).apply(gray)[0] > 0.7);
        // Vibrance moves a dull colour more than a vivid one.
        let v = adj("Vibrance", 1.0);
        let (dull, vivid) = ([0.5, 0.45, 0.4], [0.9, 0.1, 0.1]);
        let spread = |c: [f32; 3]| c[0] - c[2];
        assert!(spread(v.apply(dull)) / spread(dull) > spread(v.apply(vivid)).max(1e-3) / spread(vivid) + 0.3);
        // Nothing set changes nothing, and the old controls are unchanged.
        assert!(Adjust::of(&Node::new("Adjust", "n")).is_none());
        assert!(!adj("Vignette", -0.5).is_none());
    }

    #[test]
    fn automatic_levels_skip_stray_pixels_and_transparency() {
        let mut img = RgbaImage::from_fn(100, 100, |x, _| {
            let v = 60 + x as u8;
            image::Rgba([v, v, v, 255])
        });
        // A few stray black and white pixels and a clear corner do not count.
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 255]));
        img.put_pixel(1, 0, image::Rgba([255, 255, 255, 255]));
        for x in 90..100 {
            for y in 90..100 {
                img.put_pixel(x, y, image::Rgba([255, 255, 255, 0]));
            }
        }
        let (lo, hi) = auto_levels(&img).unwrap();
        assert!((lo * 255.0 - 60.0).abs() <= 1.5 && (hi * 255.0 - 159.0).abs() <= 1.5, "{} {}", lo * 255.0, hi * 255.0);
        assert!(auto_levels(&RgbaImage::new(4, 4)).is_none());
    }

    /// Curve, colour mixer and LUT reach the drawn pixels, in that order.
    #[test]
    fn a_photo_takes_its_curve_mixer_and_lut() {
        let images = Images::default();
        images.insert("p.png", RgbaImage::from_fn(20, 10, |x, _| image::Rgba(if x < 10 { [150, 150, 150, 255] } else { [20, 40, 220, 255] })));
        let mut cube = String::from("LUT_3D_SIZE 2
");
        for b in 0..2 {
            for g in 0..2 {
                for r in 0..2 {
                    cube.push_str(&format!("{} {} {}
", 1 - r, 1 - g, 1 - b));
                }
            }
        }
        images.insert_lut("assets/luts/negativo.cube", crate::develop::Lut3d::parse_cube(&cube).unwrap());
        let shot = |props: &[(&str, Value)]| {
            let (mut d, a) = board(20.0, 10.0);
            let mut n = Node::new("Image", "p").prop("Size", vec(20.0, 10.0));
            for (k, v) in props {
                n = n.prop(k, v.clone());
            }
            n.meta.local_image = Some("p.png".into());
            add(&mut d, Some(&a), n);
            artboard(&d, &a, 20, &Source { project: None, images: &images }).unwrap()
        };
        let plain = shot(&[]);
        let lights = shot(&[("CurveLights", Value::Number(100.0))]);
        assert!(lights.get_pixel(3, 5).0[0] > plain.get_pixel(3, 5).0[0] + 15, "the curve lifts the light grey");
        let grey_blue = shot(&[("MixBlueSat", Value::Number(-100.0))]);
        let [r, g, b, _] = grey_blue.get_pixel(15, 5).0;
        assert!(b.abs_diff(r) < 30 && b.abs_diff(g) < 30, "blue turns grey: {r} {g} {b}");
        assert_eq!(grey_blue.get_pixel(3, 5).0, plain.get_pixel(3, 5).0, "grey is left alone");
        let neg = shot(&[("Lut", Value::String("assets/luts/negativo.cube".into()))]);
        assert!(neg.get_pixel(3, 5).0[0].abs_diff(255 - 150) <= 2, "{:?}", neg.get_pixel(3, 5));
        let half = shot(&[("Lut", Value::String("assets/luts/negativo.cube".into())), ("LutAmount", Value::Number(0.5))]);
        assert!(half.get_pixel(3, 5).0[0].abs_diff(128) <= 3, "{:?}", half.get_pixel(3, 5));
        // A LUT that cannot be read leaves the picture as it is.
        let missing = shot(&[("Lut", Value::String("assets/luts/no.cube".into()))]);
        assert_eq!(missing.get_pixel(3, 5).0, plain.get_pixel(3, 5).0);
    }

    #[test]
    fn a_vignette_darkens_the_corners_of_the_part_shown() {
        let images = Images::default();
        images.insert("g.png", RgbaImage::from_pixel(40, 40, image::Rgba([200, 200, 200, 255])));
        let (mut d, a) = board(40.0, 40.0);
        let mut n = Node::new("Image", "i").prop("Size", vec(40.0, 40.0)).prop("Vignette", Value::Number(-1.0));
        n.meta.local_image = Some("g.png".into());
        add(&mut d, Some(&a), n);
        let i = artboard(&d, &a, 40, &Source { project: None, images: &images }).unwrap();
        let (mid, corner) = (i.get_pixel(20, 20).0[0], i.get_pixel(1, 1).0[0]);
        assert!(mid >= 198, "the middle keeps its light: {mid}");
        assert!(corner < 80, "the corners go dark: {corner}");
        // As an adjustment layer it darkens the corners of the whole artboard.
        let (mut d, a) = board(40.0, 40.0);
        add(&mut d, Some(&a), rect(0.0, 0.0, 40.0, 40.0, [255, 255, 255]));
        add(&mut d, Some(&a), Node::new("Adjust", "v").prop("Vignette", Value::Number(-1.0)));
        let i = draw(&d, &a, 40);
        assert!(i.get_pixel(20, 20).0[0] > 250 && i.get_pixel(39, 0).0[0] < 100);
    }

    #[test]
    fn shadows_fall_down_even_if_rotated() {
        for turn in [0.0, 90.0] {
            let (mut d, a) = board(60.0, 60.0);
            add(
                &mut d,
                Some(&a),
                rect(20.0, 20.0, 20.0, 20.0, RED).prop("Rotation", Value::Number(turn)).prop("ShadowTransparency", Value::Number(0.0)).prop("ShadowOffset", vec(0.0, 14.0)).prop("ShadowBlur", Value::Number(0.0)),
            );
            let i = draw(&d, &a, 60);
            assert!(near(*i.get_pixel(30, 48), [0, 0, 0, 255]), "{turn}: {:?}", i.get_pixel(30, 48));
            assert!(near(*i.get_pixel(30, 30), [255, 0, 0, 255]) && near(*i.get_pixel(30, 12), [0, 0, 0, 0]));
        }
    }

    #[test]
    fn jpeg_is_flattened_over_white() {
        let i = RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 0]));
        let back = image::load_from_memory(&jpeg(&i, 95).unwrap()).unwrap().to_rgb8();
        assert!(back.get_pixel(4, 4).0.iter().all(|c| *c > 250));
        assert_eq!(image::load_from_memory(&png(&i).unwrap()).unwrap().to_rgba8(), i);
    }
}
