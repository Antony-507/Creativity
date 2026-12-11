//! EPS: import runs the file's PostScript (creativity-eps) and turns what it
//! paints into Paths; export writes one artboard as vector EPS. No PDF is
//! made on either side. What does not survive is listed, never dropped in
//! silence.

use crate::geom;
use crate::render::Source;
use crate::schema::{color, flag, get, num, vec2};
use crate::svg::Import;
use creativity_core::{Color3, NodeId, Value, Vector2};
use creativity_document::{Document, Node};
use creativity_eps::read::out::Painted;
use creativity_eps::read::{self, Limits};
use creativity_eps::write::{self as ps, PathOps};
use std::collections::BTreeSet;
use std::fmt::Write;
use vello_cpu::kurbo::{Affine, BezPath, Cap, Join, Point, Rect, Shape, Stroke, StrokeOpts};

use creativity_eps::read::out::Clips;

const MAX_LAYERS: usize = 20_000;
const MAX_BYTES: usize = 100_000_000;

fn bez(segs: &[creativity_eps::read::out::Seg], tf: Affine) -> BezPath {
    use creativity_eps::read::out::Seg as S;
    let mut p = BezPath::new();
    let mut open = false;
    let pt = |x: f64, y: f64| tf * Point::new(x, y);
    for s in segs {
        match *s {
            S::Move(x, y) => {
                p.move_to(pt(x, y));
                open = true;
            }
            S::Line(x, y) if open => p.line_to(pt(x, y)),
            S::Curve(a, b, c, d, e, f) if open => p.curve_to(pt(a, b), pt(c, d), pt(e, f)),
            S::Close if open => p.close_path(),
            _ => {}
        }
    }
    p
}

fn rgb(c: [f64; 3]) -> Color3 {
    Color3 { r: c[0] as f32, g: c[1] as f32, b: c[2] as f32 }
}

/// A clip that is an upright rectangle around all of `b` changes nothing.
fn harmless(clip: &BezPath, b: Rect) -> bool {
    let cb = clip.bounding_box();
    (clip.area().abs() - cb.area()).abs() <= cb.area() * 1e-6 + 1e-6 && cb.inflate(1e-6, 1e-6).contains_rect(b)
}

/// `p` cut by the clips in force; None when nothing of it is left.
fn clipped(p: BezPath, even_odd: bool, clips: &Clips, tf: Affine) -> Option<(BezPath, bool)> {
    let b = p.bounding_box();
    let cuts: Vec<(BezPath, bool)> = clips.iter().map(|(c, eo)| (bez(c, tf), *eo)).filter(|(c, _)| !harmless(c, b)).collect();
    if cuts.is_empty() {
        return Some((p, even_odd));
    }
    let mut parts = vec![(p, even_odd)];
    parts.extend(cuts);
    let out = geom::boolean("Intersect", &parts);
    (!out.is_empty()).then_some((out, false))
}

fn path_node(name: &str, mut p: BezPath) -> Option<Node> {
    let b = p.bounding_box();
    if !b.is_finite() || p.is_empty() {
        return None;
    }
    let (w, h) = (b.width().max(0.01), b.height().max(0.01));
    p.apply_affine(Affine::translate(-b.origin().to_vec2()));
    let size = Value::Vector2(Vector2 { x: w as f32, y: h as f32 });
    Some(Node::new("Path", name).prop("Position", Value::Vector2(Vector2 { x: b.x0 as f32, y: b.y0 as f32 })).prop("Size", size.clone()).prop("Natural", size).prop("D", Value::String(geom::to_d(&p))))
}

fn join_name(j: i64) -> &'static str {
    match j {
        0 => "Miter",
        2 => "Bevel",
        _ => "Round",
    }
}

/// An EPS (plain or with a DOS preview header) as Paths on an artboard the
/// size of its bounding box, y down, one unit per point.
pub fn import(bytes: &[u8]) -> Result<Import, String> {
    if bytes.len() > MAX_BYTES {
        return Err("el EPS supera 100 MB".into());
    }
    let d = read::run(bytes, Limits::default())?;
    let [x0, y0, x1, y1] = d.bbox;
    let (w, h) = ((x1 - x0).abs().max(1.0), (y1 - y0).abs().max(1.0));
    // PostScript is y up from the box's corner; Creativity is y down.
    let tf = Affine::new([1.0, 0.0, 0.0, -1.0, -x0, y1]);
    let mut out = Import { size: (w, h), layers: Vec::new(), losses: Vec::new() };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let mut images = 0;
    let mut items = d.items.into_iter().peekable();
    while let Some(item) = items.next() {
        if out.layers.len() >= MAX_LAYERS {
            return Err(format!("el EPS tiene más de {MAX_LAYERS} formas"));
        }
        let name = format!("Forma {}", out.layers.len() + 1);
        match item {
            Painted::Fill { path, even_odd, rgb: c, clips } => {
                // Illustrator paints a filled and stroked shape as a fill, then a
                // stroke of the same path: one Path here.
                let stroke = match items.peek() {
                    Some(Painted::Stroke { path: sp, clips: sc, dash, .. }) if *sp == path && *sc == clips && dash.is_empty() => items.next(),
                    _ => None,
                };
                let Some((p, eo)) = clipped(bez(&path, tf), even_odd, &clips, tf) else { continue };
                let Some(mut n) = path_node(&name, p) else { continue };
                n = n.prop("Color", Value::Color3(rgb(c)));
                if eo {
                    n = n.prop("EvenOdd", Value::Bool(true));
                }
                if let Some(Painted::Stroke { width, join, rgb: sc, .. }) = stroke {
                    n = n.prop("Thickness", Value::Number(width.max(0.01))).prop("StrokeColor", Value::Color3(rgb(sc))).prop("Join", Value::enum_item("GfxJoin", join_name(join)));
                }
                out.layers.push(n);
            }
            Painted::Stroke { path, width, cap, join, miter, dash, rgb: c, clips } => {
                let p = bez(&path, tf);
                if !dash.is_empty() {
                    seen.insert("los trazos discontinuos (pasan como continuos)".into());
                }
                let cut = clips.iter().any(|(c, _)| !harmless(&bez(c, tf), p.bounding_box().inflate(width, width)));
                // Creativity draws round ends: square or flat ends of an open line are kept as an outline.
                let moves = path.iter().filter(|s| matches!(s, creativity_eps::read::out::Seg::Move(..))).count();
                let closes = path.iter().filter(|s| matches!(s, creativity_eps::read::out::Seg::Close)).count();
                if cut || (cap != 1 && closes < moves) || (join == 0 && miter < 4.0) {
                    // The stroke as a filled outline, cut by the clips.
                    let caps = match cap {
                        1 => Cap::Round,
                        2 => Cap::Square,
                        _ => Cap::Butt,
                    };
                    let joins = match join {
                        0 => Join::Miter,
                        2 => Join::Bevel,
                        _ => Join::Round,
                    };
                    let st = Stroke::new(width.max(0.01)).with_caps(caps).with_join(joins).with_miter_limit(miter);
                    let ring = vello_cpu::kurbo::stroke(p.iter(), &st, &StrokeOpts::default(), 0.05);
                    let Some((p, _)) = clipped(geom::boolean("Union", &[(ring, false)]), false, &clips, tf) else { continue };
                    if let Some(n) = path_node(&name, p) {
                        out.layers.push(n.prop("Color", Value::Color3(rgb(c))));
                    }
                    continue;
                }
                if let Some(n) = path_node(&name, p) {
                    out.layers.push(
                        n.prop("Fill", Value::enum_item("GfxFill", "None"))
                            .prop("Thickness", Value::Number(width.max(0.01)))
                            .prop("StrokeColor", Value::Color3(rgb(c)))
                            .prop("Join", Value::enum_item("GfxJoin", join_name(join))),
                    );
                }
            }
            Painted::Image { .. } => images += 1,
        }
    }
    if images > 0 {
        seen.insert(format!("{images} imagen(es) incrustada(s) en el EPS"));
    }
    if d.flattened > 0 {
        seen.insert(format!("{} degradado(s) o motivo(s): pasan como un color liso", d.flattened));
    }
    out.losses = seen.into_iter().map(|s| format!("no se importó del todo: {s}")).collect();
    out.losses.extend(d.warnings.into_iter().take(5).map(|w| format!("aviso del intérprete: {w}")));
    if out.layers.is_empty() {
        return Err("el EPS no dibuja formas que se puedan importar".into());
    }
    Ok(out)
}

/// Is this file an EPS (plain, or with a DOS preview header)?
pub fn is_eps(bytes: &[u8]) -> bool {
    read::is_eps(bytes)
}

struct Out<'a> {
    doc: &'a Document,
    src: &'a Source<'a>,
    ps: String,
    warnings: Vec<String>,
}

fn setrgb(c: Color3) -> String {
    format!("{} {} {} rg", ps::num(c.r.clamp(0.0, 1.0) as f64), ps::num(c.g.clamp(0.0, 1.0) as f64), ps::num(c.b.clamp(0.0, 1.0) as f64))
}

fn mix(a: Color3, b: Color3) -> Color3 {
    Color3 { r: (a.r + b.r) / 2.0, g: (a.g + b.g) / 2.0, b: (a.b + b.b) / 2.0 }
}

impl Out<'_> {
    fn warn(&mut self, n: &Node, what: &str) {
        let w = format!("{}: {what}", n.name);
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    fn children(&mut self, ids: &[NodeId], tf: Affine, alpha: f64) {
        for id in ids {
            let Some(n) = self.doc.get(id) else { continue };
            if !crate::schema::is_layer(&n.class) || (n.get("Visible").is_some() && !flag(n, "Visible")) || n.meta.editor_hidden {
                continue;
            }
            self.layer(n, tf * geom::transform(self.doc, n), alpha * (1.0 - num(n, "Transparency")));
        }
    }

    fn layer(&mut self, n: &Node, tf: Affine, alpha: f64) {
        if num(n, "ShadowTransparency") < 1.0 {
            self.warn(n, "la sombra no pasa al EPS");
        }
        if num(n, "Blur") > 0.0 {
            self.warn(n, "el desenfoque no pasa al EPS");
        }
        if crate::render::has_pixel_effects(n) {
            self.warn(n, "el resplandor y la distorsión no pasan al EPS");
        }
        if !matches!(get(n, "Blend").as_str(), "" | "Normal") {
            self.warn(n, "el modo de fusión no pasa al EPS");
        }
        if flag(n, "Mask") {
            self.warn(n, "la máscara no pasa al EPS");
        }
        match n.class.as_str() {
            "Group" => self.children(&n.children, tf, alpha),
            "Image" => self.image(n, tf, alpha),
            "Paint" | "Adjust" => self.warn(n, "la pintura a pincel y los ajustes no pasan al EPS"),
            _ => self.shape(n, tf, alpha),
        }
    }

    fn shape(&mut self, n: &Node, tf: Affine, alpha: f64) {
        let mut p = geom::outline(self.doc, n);
        if p.elements().is_empty() {
            return;
        }
        let fill = get(n, "Fill");
        let fill_on = !matches!(fill.as_str(), "None");
        let fill_c = match fill.as_str() {
            "Linear" | "Radial" => {
                self.warn(n, "el degradado pasa al EPS como un color liso");
                mix(color(n, "Color"), color(n, "Color2"))
            }
            _ => color(n, "Color"),
        };
        let thick = num(n, "Thickness");
        let stroke_on = thick > 0.0;
        if !fill_on && !stroke_on {
            return;
        }
        let fa = alpha * (1.0 - num(n, "FillTransparency"));
        let sa = alpha * (1.0 - num(n, "StrokeTransparency"));
        if (fill_on && fa < 0.999) || (stroke_on && sa < 0.999) {
            self.warn(n, "la transparencia no pasa al EPS (se pinta opaco)");
        }
        p.apply_affine(tf);
        let eo = geom::even_odd(n);
        if fill_on {
            let _ = writeln!(self.ps, "{}", setrgb(fill_c));
            ps::push_path(&mut self.ps, &p, PathOps::SHORT);
            self.ps.push_str(if eo { "f*\n" } else { "f\n" });
        }
        if stroke_on {
            // Widths scale with the layer, as on the canvas.
            let k = tf.determinant().abs().sqrt();
            let join = match get(n, "Join").as_str() {
                "Miter" => 0,
                "Bevel" => 2,
                _ => 1,
            };
            let _ = writeln!(self.ps, "{} {} w {join} j 1 J", setrgb(color(n, "StrokeColor")), ps::num(thick * k));
            ps::push_path(&mut self.ps, &p, PathOps::SHORT);
            self.ps.push_str("S\n");
        }
    }

    fn image(&mut self, n: &Node, tf: Affine, alpha: f64) {
        let s = vec2(n, "Size");
        let Some(img) = n.meta.local_image.as_ref().and_then(|rel| self.src.images.get(self.src.project, rel)) else {
            self.warn(n, "falta el archivo de la imagen");
            return;
        };
        if !crate::render::Adjust::of(n).is_none() {
            self.warn(n, "los ajustes de la imagen no pasan al EPS");
        }
        let (a, b) = (vec2(n, "CropMin"), vec2(n, "CropMax"));
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let (x0, y0) = ((a.x.clamp(0.0, 1.0) * iw) as u32, (a.y.clamp(0.0, 1.0) * ih) as u32);
        let (x1, y1) = (((b.x.clamp(0.0, 1.0) * iw) as u32).max(x0 + 1), ((b.y.clamp(0.0, 1.0) * ih) as u32).max(y0 + 1));
        let crop = image::imageops::crop_imm(&*img, x0, y0, (x1 - x0).min(img.width() - x0), (y1 - y0).min(img.height() - y0)).to_image();
        let (w, h) = crop.dimensions();
        let mut see_through = alpha < 0.999;
        // EPS images have no alpha: what is see-through is laid over white.
        let pixels: Vec<u8> = crop
            .pixels()
            .flat_map(|p| {
                let a = p.0[3] as f64 / 255.0 * alpha;
                see_through |= a < 0.999;
                [0, 1, 2].map(|i| (p.0[i] as f64 * a + 255.0 * (1.0 - a)).round() as u8)
            })
            .collect();
        if see_through {
            self.warn(n, "la transparencia de la imagen se mezcla con blanco en el EPS");
        }
        let data = creativity_eps::container::ascii85::encode(&ps::deflate(&pixels));
        let m = tf * Affine::new([s.x as f64, 0.0, 0.0, s.y as f64, 0.0, 0.0]);
        let prelude = format!("gsave {} concat /DeviceRGB setcolorspace\n", ps::matrix(m));
        let dict = format!("<< /ImageType 1 /Width {w} /Height {h} /BitsPerComponent 8 /Decode [0 1 0 1 0 1] /ImageMatrix [{w} 0 0 {h} 0 0]");
        ps::push_inline_image(&mut self.ps, "CrSrc", &prelude, &dict, "/FlateDecode", "image", &data);
        self.ps.push_str("\ngrestore\n");
    }
}

/// The artboard as an EPS at one point per artboard unit, and what did not
/// make it.
pub fn export(doc: &Document, artboard: &NodeId, src: &Source) -> Result<(Vec<u8>, Vec<String>), String> {
    let n = doc.get(artboard).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    let r = geom::artboard_rect(n);
    let (w, h) = (r.width(), r.height());
    let mut o = Out { doc, src, ps: String::new(), warnings: Vec::new() };
    let bg = 1.0 - num(n, "BackgroundTransparency");
    if bg > 0.0 {
        if bg < 0.999 {
            o.warnings.push(format!("{}: el fondo semitransparente pasa opaco al EPS", n.name));
        }
        let _ = writeln!(o.ps, "{} 0 0 {} {} re f", setrgb(color(n, "Background")), ps::num(w), ps::num(h));
    }
    o.children(&n.children, Affine::IDENTITY, 1.0);
    let title: String = n.name.chars().filter(|c| !c.is_control()).collect();
    let mut out = String::new();
    let _ = write!(
        out,
        "%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 {} {}\n%%HiResBoundingBox: 0 0 {} {}\n%%Creator: Creativity\n%%Title: {}\n%%LanguageLevel: 3\n%%Pages: 1\n%%EndComments\n%%BeginProlog\n\
/CreativityDict 20 dict def CreativityDict begin\n\
/m {{moveto}} bind def /l {{lineto}} bind def /c {{curveto}} bind def /h {{closepath}} bind def\n\
/f {{fill}} bind def /f* {{eofill}} bind def /S {{stroke}} bind def\n\
/w {{setlinewidth}} bind def /j {{setlinejoin}} bind def /J {{setlinecap}} bind def\n\
/rg {{setrgbcolor}} bind def /re {{4 dict begin /hh exch def /ww exch def /yy exch def /xx exch def xx yy moveto ww 0 rlineto 0 hh rlineto ww neg 0 rlineto closepath end}} bind def\n\
end\n%%EndProlog\n%%Page: 1 1\nsave CreativityDict begin\n\
[1 0 0 -1 0 {}] concat\n\
newpath 0 0 {} {} re clip newpath\n",
        w.ceil() as i64,
        h.ceil() as i64,
        ps::num(w),
        ps::num(h),
        title,
        ps::num(h),
        ps::num(w),
        ps::num(h),
    );
    out.push_str(&o.ps);
    out.push_str("end restore\nshowpage\n%%Trailer\n%%EOF\n");
    Ok((out.into_bytes(), o.warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Images;
    use creativity_core::ProjectId;

    fn board() -> (Document, NodeId) {
        let mut d = Document::new_ui(ProjectId::new(), "Cartel");
        let v = |x: f32, y: f32| Value::Vector2(Vector2 { x, y });
        let ab = Node::new("Artboard", "A").prop("Size", v(200.0, 100.0)).prop("BackgroundTransparency", Value::Number(1.0));
        let a = ab.id.clone();
        d.insert(ab, None, None).unwrap();
        let red = Value::Color3(Color3 { r: 1.0, g: 0.0, b: 0.0 });
        d.insert(Node::new("Rectangle", "Caja").prop("Position", v(10.0, 20.0)).prop("Size", v(80.0, 40.0)).prop("Color", red), Some(a.clone()), None).unwrap();
        let blue = Value::Color3(Color3 { r: 0.0, g: 0.0, b: 1.0 });
        d.insert(Node::new("Ellipse", "Aro").prop("Position", v(120.0, 10.0)).prop("Size", v(60.0, 60.0)).prop("Fill", Value::enum_item("GfxFill", "None")).prop("Thickness", Value::Number(4.0)).prop("StrokeColor", blue), Some(a.clone()), None).unwrap();
        (d, a)
    }

    #[test]
    fn an_artboard_goes_out_as_eps_and_comes_back_as_the_same_shapes() {
        let (d, a) = board();
        let images = Images::default();
        let (eps, warnings) = export(&d, &a, &Source { project: None, images: &images }).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let text = String::from_utf8(eps.clone()).unwrap();
        assert!(text.starts_with("%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 200 100\n"));
        assert!(is_eps(&eps));

        let back = import(&eps).unwrap();
        assert_eq!(back.size, (200.0, 100.0));
        assert_eq!(back.layers.len(), 2, "{:?}", back.losses);
        let (caja, aro) = (&back.layers[0], &back.layers[1]);
        // Same place, y down as on the artboard.
        let p = vec2(caja, "Position");
        let s = vec2(caja, "Size");
        assert!((p.x - 10.0).abs() < 0.01 && (p.y - 20.0).abs() < 0.01, "{p:?}");
        assert!((s.x - 80.0).abs() < 0.01 && (s.y - 40.0).abs() < 0.01, "{s:?}");
        assert_eq!(color(caja, "Color").to_rgb8(), [255, 0, 0]);
        assert_eq!(get(aro, "Fill"), "None");
        assert!((num(aro, "Thickness") - 4.0).abs() < 0.01);
        assert_eq!(color(aro, "StrokeColor").to_rgb8(), [0, 0, 255]);
        let q = vec2(aro, "Position");
        assert!((q.x - 120.0).abs() < 0.1 && (q.y - 10.0).abs() < 0.1, "{q:?}");
    }

    #[test]
    fn a_hand_written_eps_with_cmyk_a_clip_and_a_curve_is_read() {
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0
%%BoundingBox: 100 100 300 200
%%EndComments
0 1 1 0 setcmykcolor
newpath 100 100 moveto 300 100 lineto 300 200 lineto 100 200 lineto closepath fill
gsave
newpath 150 100 moveto 250 100 lineto 250 200 lineto 150 200 lineto closepath clip
newpath
0.5 setgray 200 150 80 0 360 arc closepath fill
grestore
0 0 1 setrgbcolor 3 setlinewidth
newpath 100 100 moveto 200 200 300 100 300 150 curveto stroke
showpage
";
        let i = import(eps).unwrap();
        assert_eq!(i.size, (200.0, 100.0));
        assert_eq!(i.layers.len(), 3, "{:?}", i.losses);
        // CMYK 0 1 1 0 is red.
        assert_eq!(color(&i.layers[0], "Color").to_rgb8(), [255, 0, 0]);
        // The circle is cut by the clip to 100 wide.
        let s = vec2(&i.layers[1], "Size");
        assert!((s.x - 100.0).abs() < 0.5 && (s.y - 100.0).abs() < 0.5, "{s:?}");
        assert_eq!(color(&i.layers[1], "Color").to_rgb8(), [128, 128, 128]);
        // The curve is a stroke with butt caps, outlined to keep its ends.
        assert_eq!(color(&i.layers[2], "Color").to_rgb8(), [0, 0, 255]);
        assert!(geom::outline(&Document::new_ui(ProjectId::new(), "x"), &i.layers[2]).elements().len() > 4);
    }

    #[test]
    fn a_picture_is_written_as_pixels_the_interpreter_reads_back() {
        let (mut d, a) = board();
        let v = |x: f32, y: f32| Value::Vector2(Vector2 { x, y });
        let mut pic = Node::new("Image", "Foto").prop("Position", v(0.0, 0.0)).prop("Size", v(40.0, 20.0));
        pic.meta.local_image = Some("foto.png".into());
        d.insert(pic, Some(a.clone()), None).unwrap();
        let images = Images::default();
        let mut img = image::RgbaImage::from_pixel(4, 2, image::Rgba([0, 255, 0, 255]));
        img.put_pixel(0, 0, image::Rgba([0, 0, 0, 0]));
        images.insert("foto.png", img);
        let (eps, warnings) = export(&d, &a, &Source { project: None, images: &images }).unwrap();
        assert_eq!(warnings, vec!["Foto: la transparencia de la imagen se mezcla con blanco en el EPS".to_string()]);
        let drawn = read::run(&eps, Limits::default()).unwrap();
        assert!(drawn.warnings.is_empty(), "{:?}", drawn.warnings);
        let pics: Vec<_> = drawn.items.iter().filter_map(|p| if let Painted::Image { image, .. } = p { Some(image) } else { None }).collect();
        assert_eq!(pics.len(), 1);
        assert_eq!((pics[0].w, pics[0].h, pics[0].bpc), (4, 2, 8));
        assert_eq!(&pics[0].data[..6], &[255, 255, 255, 0, 255, 0], "see-through over white, then green");
        // The shapes after the picture are still read.
        assert_eq!(drawn.items.len(), 3);
    }

    #[test]
    fn something_that_is_not_an_eps_is_refused() {
        assert!(import(b"hello").is_err());
        assert!(import(b"%!PS-Adobe-3.0\n1 2 add\n").is_err(), "no bounding box");
    }
}
