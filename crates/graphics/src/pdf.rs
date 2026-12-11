//! Vector PDF of one artboard: shapes and text as paths (text is already
//! outlined by the layout), solid fills and strokes with their transparency,
//! and images embedded as compressed pixels with their alpha. What a PDF
//! page cannot carry this way (shadows, blur, blend modes, masks, brush
//! paint, adjustments, gradients) is listed, never dropped in silence.

use crate::geom;
use crate::render::Source;
use crate::schema::{color, flag, get, num, vec2};
use creativity_core::{Color3, NodeId};
use creativity_document::{Document, Node};
use std::collections::BTreeMap;
use std::fmt::Write;
use vello_cpu::kurbo::{Affine, BezPath, PathEl, Point};

struct Out<'a> {
    doc: &'a Document,
    src: &'a Source<'a>,
    ops: String,
    /// Alpha pairs (fill, stroke) in thousandths → graphics state name.
    states: BTreeMap<(u32, u32), String>,
    images: Vec<(String, Vec<u8>)>,
    warnings: Vec<String>,
}

fn f(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".into()
    } else {
        s.to_string()
    }
}

fn rgb(c: Color3) -> String {
    format!("{} {} {}", f(c.r.clamp(0.0, 1.0) as f64), f(c.g.clamp(0.0, 1.0) as f64), f(c.b.clamp(0.0, 1.0) as f64))
}

fn mix(a: Color3, b: Color3) -> Color3 {
    Color3 { r: (a.r + b.r) / 2.0, g: (a.g + b.g) / 2.0, b: (a.b + b.b) / 2.0 }
}

impl Out<'_> {
    fn state(&mut self, fill: f64, stroke: f64) -> String {
        let k = ((fill.clamp(0.0, 1.0) * 1000.0).round() as u32, (stroke.clamp(0.0, 1.0) * 1000.0).round() as u32);
        let n = self.states.len();
        self.states.entry(k).or_insert_with(|| format!("GS{n}")).clone()
    }

    fn path(&mut self, p: &BezPath, tf: Affine) {
        let mut last = Point::ZERO;
        for el in p.elements() {
            match *el {
                PathEl::MoveTo(a) => {
                    let a = tf * a;
                    let _ = writeln!(self.ops, "{} {} m", f(a.x), f(a.y));
                    last = a;
                }
                PathEl::LineTo(a) => {
                    let a = tf * a;
                    let _ = writeln!(self.ops, "{} {} l", f(a.x), f(a.y));
                    last = a;
                }
                PathEl::QuadTo(q, a) => {
                    let (q, a) = (tf * q, tf * a);
                    let c1 = last + (q - last) * (2.0 / 3.0);
                    let c2 = a + (q - a) * (2.0 / 3.0);
                    let _ = writeln!(self.ops, "{} {} {} {} {} {} c", f(c1.x), f(c1.y), f(c2.x), f(c2.y), f(a.x), f(a.y));
                    last = a;
                }
                PathEl::CurveTo(c1, c2, a) => {
                    let (c1, c2, a) = (tf * c1, tf * c2, tf * a);
                    let _ = writeln!(self.ops, "{} {} {} {} {} {} c", f(c1.x), f(c1.y), f(c2.x), f(c2.y), f(a.x), f(a.y));
                    last = a;
                }
                PathEl::ClosePath => self.ops.push_str("h\n"),
            }
        }
    }

    fn warn(&mut self, n: &Node, what: &str) {
        let w = format!("{}: {what}", n.name);
        if !self.warnings.contains(&w) {
            self.warnings.push(w);
        }
    }

    fn children(&mut self, ids: &[NodeId], tf: Affine, alpha: f64) {
        for id in ids {
            let Some(n) = self.doc.get(id) else { continue };
            if !crate::schema::is_layer(&n.class) || (n.get("Visible").is_some() && !flag(n, "Visible")) {
                continue;
            }
            self.layer(n, tf * geom::transform(self.doc, n), alpha * (1.0 - num(n, "Transparency")));
        }
    }

    fn layer(&mut self, n: &Node, tf: Affine, alpha: f64) {
        if num(n, "ShadowTransparency") < 1.0 {
            self.warn(n, "la sombra no pasa al PDF");
        }
        if num(n, "Blur") > 0.0 {
            self.warn(n, "el desenfoque no pasa al PDF");
        }
        if crate::render::has_pixel_effects(n) {
            self.warn(n, "el resplandor y la distorsión no pasan al PDF");
        }
        if !matches!(get(n, "Blend").as_str(), "" | "Normal") {
            self.warn(n, "el modo de fusión no pasa al PDF");
        }
        if flag(n, "Mask") {
            self.warn(n, "la máscara no pasa al PDF");
        }
        match n.class.as_str() {
            "Group" => self.children(&n.children, tf, alpha),
            "Image" => self.image(n, tf, alpha),
            "Paint" | "Adjust" => self.warn(n, "la pintura a pincel y los ajustes no pasan al PDF"),
            _ => self.shape(n, tf, alpha),
        }
    }

    fn shape(&mut self, n: &Node, tf: Affine, alpha: f64) {
        let p = geom::outline(self.doc, n);
        if p.elements().is_empty() {
            return;
        }
        let fill = get(n, "Fill");
        let fill_on = !matches!(fill.as_str(), "None");
        let fill_c = match fill.as_str() {
            "Linear" | "Radial" => {
                self.warn(n, "el degradado pasa al PDF como un color liso");
                mix(color(n, "Color"), color(n, "Color2"))
            }
            _ => color(n, "Color"),
        };
        let thick = num(n, "Thickness");
        let stroke_on = thick > 0.0;
        if !fill_on && !stroke_on {
            return;
        }
        let gs = self.state(alpha * (1.0 - num(n, "FillTransparency")), alpha * (1.0 - num(n, "StrokeTransparency")));
        let _ = writeln!(self.ops, "q /{gs} gs {} rg {} RG", rgb(fill_c), rgb(color(n, "StrokeColor")));
        if stroke_on {
            // Widths scale with the layer, as on the canvas.
            let k = tf.determinant().abs().sqrt();
            let join = match get(n, "Join").as_str() {
                "Miter" => 0,
                "Bevel" => 2,
                _ => 1,
            };
            let _ = writeln!(self.ops, "{} w {join} j", f(thick * k));
        }
        self.path(&p, tf);
        let eo = geom::even_odd(n);
        self.ops.push_str(match (fill_on, stroke_on, eo) {
            (true, true, false) => "B\n",
            (true, true, true) => "B*\n",
            (true, false, false) => "f\n",
            (true, false, true) => "f*\n",
            _ => "S\n",
        });
        self.ops.push_str("Q\n");
    }

    fn image(&mut self, n: &Node, tf: Affine, alpha: f64) {
        let s = vec2(n, "Size");
        let Some(img) = n.meta.local_image.as_ref().and_then(|rel| self.src.images.get(self.src.project, rel)) else {
            self.warn(n, "falta el archivo de la imagen");
            return;
        };
        if !crate::render::Adjust::of(n).is_none() {
            self.warn(n, "los ajustes de la imagen no pasan al PDF");
        }
        let (a, b) = (vec2(n, "CropMin"), vec2(n, "CropMax"));
        let (iw, ih) = (img.width() as f32, img.height() as f32);
        let (x0, y0) = ((a.x.clamp(0.0, 1.0) * iw) as u32, (a.y.clamp(0.0, 1.0) * ih) as u32);
        let (x1, y1) = (((b.x.clamp(0.0, 1.0) * iw) as u32).max(x0 + 1), ((b.y.clamp(0.0, 1.0) * ih) as u32).max(y0 + 1));
        let crop = image::imageops::crop_imm(&*img, x0, y0, (x1 - x0).min(img.width() - x0), (y1 - y0).min(img.height() - y0)).to_image();
        let name = format!("Im{}", self.images.len());
        self.images.push((name.clone(), image_object(&crop)));
        let gs = self.state(alpha, alpha);
        let m = tf * Affine::new([s.x as f64, 0.0, 0.0, -(s.y as f64), 0.0, s.y as f64]);
        let c = m.as_coeffs();
        let _ = writeln!(self.ops, "q /{gs} gs {} {} {} {} {} {} cm /{name} Do Q", f(c[0]), f(c[1]), f(c[2]), f(c[3]), f(c[4]), f(c[5]));
    }
}

/// An image XObject body and dictionary, with a soft mask when it has alpha.
/// Returned as the `<<…>> stream … endstream` text of the object, plus the
/// mask object if any, separated later.
fn image_object(img: &image::RgbaImage) -> Vec<u8> {
    let (w, h) = img.dimensions();
    let rgb: Vec<u8> = img.pixels().flat_map(|p| [p.0[0], p.0[1], p.0[2]]).collect();
    let alpha: Vec<u8> = img.pixels().map(|p| p.0[3]).collect();
    let mut out = Vec::new();
    // Layout: 4-byte big-endian sizes, then the data, read back by `pdf`.
    let color = miniz_oxide::deflate::compress_to_vec_zlib(&rgb, 6);
    let mask = if alpha.iter().any(|a| *a < 255) { miniz_oxide::deflate::compress_to_vec_zlib(&alpha, 6) } else { Vec::new() };
    for v in [w, h, color.len() as u32, mask.len() as u32] {
        out.extend(v.to_be_bytes());
    }
    out.extend(color);
    out.extend(mask);
    out
}

/// The artboard as a one-page PDF, at one PDF point per artboard unit.
/// Returns the file and what did not make it.
pub fn export(doc: &Document, artboard: &NodeId, src: &Source) -> Result<(Vec<u8>, Vec<String>), String> {
    let n = doc.get(artboard).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    let r = geom::artboard_rect(n);
    let (w, h) = (r.width(), r.height());
    let mut o = Out { doc, src, ops: String::new(), states: BTreeMap::new(), images: Vec::new(), warnings: Vec::new() };
    // Top-left origin, y down, as everywhere else in Creativity.
    let _ = writeln!(o.ops, "1 0 0 -1 0 {} cm", f(h));
    let bg = 1.0 - num(n, "BackgroundTransparency");
    if bg > 0.0 {
        let gs = o.state(bg, bg);
        let _ = writeln!(o.ops, "q /{gs} gs {} rg 0 0 {} {} re f Q", rgb(color(n, "Background")), f(w), f(h));
    }
    let _ = writeln!(o.ops, "0 0 {} {} re W n", f(w), f(h));
    o.children(&n.children, Affine::IDENTITY, 1.0);
    Ok((assemble(w, h, &o), o.warnings))
}

fn assemble(w: f64, h: f64, o: &Out) -> Vec<u8> {
    let mut objects: Vec<Vec<u8>> = Vec::new();
    // 1 catalog, 2 pages, 3 page, 4 contents; then images (and their masks).
    let mut xobjects = String::new();
    let mut extra: Vec<Vec<u8>> = Vec::new();
    let first = 5;
    for (name, data) in &o.images {
        let be = |i: usize| u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        let (iw, ih, cl, ml) = (be(0), be(4), be(8), be(12));
        let color = &data[16..16 + cl];
        let mask = &data[16 + cl..16 + cl + ml];
        let id = first + extra.len();
        let smask = if ml > 0 { format!(" /SMask {} 0 R", id + 1) } else { String::new() };
        let mut obj = format!("<< /Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {cl}{smask} >>\nstream\n").into_bytes();
        obj.extend_from_slice(color);
        obj.extend_from_slice(b"\nendstream");
        extra.push(obj);
        if ml > 0 {
            let mut m = format!("<< /Type /XObject /Subtype /Image /Width {iw} /Height {ih} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /FlateDecode /Length {ml} >>\nstream\n").into_bytes();
            m.extend_from_slice(mask);
            m.extend_from_slice(b"\nendstream");
            extra.push(m);
        }
        let _ = write!(xobjects, " /{name} {id} 0 R");
    }
    let mut states = String::new();
    for ((fa, sa), name) in &o.states {
        let _ = write!(states, " /{name} << /ca {} /CA {} >>", f(*fa as f64 / 1000.0), f(*sa as f64 / 1000.0));
    }
    let content = miniz_oxide::deflate::compress_to_vec_zlib(o.ops.as_bytes(), 6);
    objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objects.push(b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_vec());
    objects.push(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /ExtGState <<{states} >> /XObject <<{xobjects} >> >> /Contents 4 0 R >>", f(w), f(h)).into_bytes());
    let mut c = format!("<< /Filter /FlateDecode /Length {} >>\nstream\n", content.len()).into_bytes();
    c.extend(content);
    c.extend_from_slice(b"\nendstream");
    objects.push(c);
    objects.extend(extra);

    let mut out = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, obj) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n", i + 1).into_bytes());
        out.extend_from_slice(obj);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).into_bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").into_bytes());
    }
    out.extend(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1).into_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::Images;
    use creativity_core::{ProjectId, Value, Vector2};

    #[test]
    fn an_artboard_becomes_a_valid_one_page_vector_pdf() {
        let mut d = Document::new_ui(ProjectId::new(), "Cartel");
        let v = |x: f32, y: f32| Value::Vector2(Vector2 { x, y });
        let ab = Node::new("Artboard", "A").prop("Size", v(200.0, 100.0)).prop("BackgroundTransparency", Value::Number(0.0));
        let a = ab.id.clone();
        d.insert(ab, None, None).unwrap();
        d.insert(Node::new("Rectangle", "Caja").prop("Position", v(10.0, 10.0)).prop("Size", v(80.0, 40.0)).prop("CornerRadius", Value::Number(8.0)).prop("FillTransparency", Value::Number(0.5)).prop("Thickness", Value::Number(2.0)), Some(a.clone()), None).unwrap();
        d.insert(Node::new("Text", "Título").prop("Position", v(100.0, 20.0)).prop("Text", Value::String("Hola".into())).prop("TextSize", Value::Number(24.0)), Some(a.clone()), None).unwrap();
        d.insert(Node::new("Ellipse", "Sombra").prop("ShadowTransparency", Value::Number(0.2)), Some(a.clone()), None).unwrap();
        let images = Images::default();
        let (pdf, warnings) = export(&d, &a, &Source { project: None, images: &images }).unwrap();
        assert!(pdf.starts_with(b"%PDF-1.4") && pdf.ends_with(b"%%EOF\n"));
        // One char per byte, so offsets in the text are offsets in the file.
        let text: String = pdf.iter().map(|b| if b.is_ascii() { *b as char } else { '?' }).collect();
        assert!(text.contains("/MediaBox [0 0 200 100]"));
        // Every object the cross-reference table points to starts there.
        let xref = text.rfind("xref\n").unwrap();
        for line in text[xref..].lines().skip(3).take_while(|l| l.ends_with(" n ")) {
            let off: usize = line[..10].parse().unwrap();
            assert!(text[off..off + 12].contains(" 0 obj"), "{line}");
        }
        let start = text.find("stream\n").unwrap() + 7;
        let len: usize = text[..start].rsplit("/Length ").next().unwrap().split(' ').next().unwrap().parse().unwrap();
        let ops = String::from_utf8(miniz_oxide::inflate::decompress_to_vec_zlib(&pdf[start..start + len]).unwrap()).unwrap();
        assert!(ops.contains(" c\n") && ops.contains("B\n"), "rounded box filled and stroked as curves");
        assert!(ops.matches(" m\n").count() > 3, "the text is outlined into paths");
        assert!(text.contains("/ca 0.5"), "the fill keeps its transparency");
        assert_eq!(warnings, vec!["Sombra: la sombra no pasa al PDF".to_string()]);
    }
}
