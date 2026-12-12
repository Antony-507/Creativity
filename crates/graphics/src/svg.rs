//! SVG subset: export (what SVG cannot express is embedded as an image) and
//! import (what is not supported is reported, never dropped in silence).

use crate::geom::{self, to_d};
use crate::render::{self, Source};
use crate::schema::{color, flag, get, is_layer, num, vec2};
use base64::Engine;
use creativity_core::{Color3, NodeId, Value, Vector2};
use creativity_document::{Document, Node};
use std::collections::{BTreeSet, HashMap};
use std::fmt::Write;
use vello_cpu::kurbo::{Affine, BezPath, Circle, Ellipse, Point, Rect, RoundedRect, Shape, Vec2};
use xml::reader::XmlEvent;

fn hex(c: Color3) -> String {
    let [r, g, b] = c.to_rgb8();
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

struct Out<'a> {
    doc: &'a Document,
    src: &'a Source<'a>,
    defs: String,
    body: String,
    ids: usize,
    losses: Vec<String>,
}

/// One artboard as SVG, with what had to be turned into an image.
pub fn export(doc: &Document, artboard: &NodeId, width: u32, src: &Source) -> Result<(String, Vec<String>), String> {
    let n = doc.get(artboard).filter(|n| n.class == "Artboard").ok_or("no es una mesa de trabajo")?;
    let r = geom::artboard_rect(n);
    let (w, h) = render::size_for(n, width);
    let mut o = Out { doc, src, defs: String::new(), body: String::new(), ids: 0, losses: Vec::new() };
    let alpha = 1.0 - num(n, "BackgroundTransparency");
    if alpha > 0.0 {
        let _ = writeln!(o.body, r#"<rect width="{}" height="{}" fill="{}" fill-opacity="{alpha}"/>"#, r.width(), r.height(), hex(color(n, "Background")));
    }
    if doc.subtree(artboard).iter().any(|i| doc.nodes[i].class == "Adjust") {
        o.losses.push(format!("{}: tiene capas de ajuste; se guardó entera como imagen", n.name));
        let img = render::artboard(doc, artboard, w, src)?;
        o.body.clear();
        o.embed(&img, Rect::new(0.0, 0.0, r.width(), r.height()))?;
    } else {
        o.children(&n.children)?;
    }
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{w}\" height=\"{h}\" viewBox=\"0 0 {} {}\">\n<defs>\n{}</defs>\n{}</svg>\n", r.width(), r.height(), o.defs, o.body);
    Ok((svg, o.losses))
}

impl Out<'_> {
    fn id(&mut self) -> String {
        self.ids += 1;
        format!("c{}", self.ids)
    }

    fn embed(&mut self, img: &image::RgbaImage, at: Rect) -> Result<(), String> {
        let data = base64::engine::general_purpose::STANDARD.encode(render::png(img)?);
        let _ = writeln!(self.body, r#"<image x="{}" y="{}" width="{}" height="{}" preserveAspectRatio="none" href="data:image/png;base64,{data}"/>"#, at.x0, at.y0, at.width(), at.height());
        Ok(())
    }

    fn children(&mut self, ids: &[NodeId]) -> Result<(), String> {
        let doc = self.doc;
        let nodes: Vec<&Node> = ids.iter().filter_map(|i| doc.get(i)).filter(|n| is_layer(&n.class) && flag(n, "Visible") && !n.meta.editor_hidden).collect();
        let Some(i) = nodes.iter().position(|n| flag(n, "Mask")) else {
            return nodes.iter().try_for_each(|n| self.node(n));
        };
        nodes[..i].iter().try_for_each(|n| self.node(n))?;
        let body = std::mem::take(&mut self.body);
        self.node(nodes[i])?;
        let mask = std::mem::replace(&mut self.body, body);
        let id = self.id();
        let _ = writeln!(self.defs, "<mask id=\"{id}\" style=\"mask-type:alpha\" maskUnits=\"userSpaceOnUse\" x=\"-100000\" y=\"-100000\" width=\"200000\" height=\"200000\">\n{mask}</mask>");
        let _ = writeln!(self.body, "<g mask=\"url(#{id})\">");
        let rest: Vec<NodeId> = nodes[i + 1..].iter().map(|n| n.id.clone()).collect();
        self.children(&rest)?;
        self.body.push_str("</g>\n");
        Ok(())
    }

    fn node(&mut self, n: &Node) -> Result<(), String> {
        let c = geom::transform(self.doc, n).as_coeffs().map(|v| (v * 10000.0).round() / 10000.0);
        let mut attrs = format!(r#"transform="matrix({} {} {} {} {} {})""#, c[0], c[1], c[2], c[3], c[4], c[5]);
        let alpha = 1.0 - num(n, "Transparency");
        if alpha < 1.0 {
            let _ = write!(attrs, r#" opacity="{alpha}""#);
        }
        let css = match get(n, "Blend").as_str() {
            "Multiply" => "multiply",
            "Screen" => "screen",
            "Overlay" => "overlay",
            "Darken" => "darken",
            "Lighten" => "lighten",
            "ColorDodge" => "color-dodge",
            "ColorBurn" => "color-burn",
            "HardLight" => "hard-light",
            "SoftLight" => "soft-light",
            "Difference" => "difference",
            "Add" => "plus-lighter",
            _ => "",
        };
        if !css.is_empty() {
            let _ = write!(attrs, r#" style="mix-blend-mode:{css}""#);
        }
        let shadow = 1.0 - num(n, "ShadowTransparency");
        let blur = if get(n, "BlurKind") == "Gaussian" { num(n, "Blur") } else { 0.0 };
        if shadow > 0.0 || blur > 0.0 {
            let id = self.id();
            let _ = write!(self.defs, "<filter id=\"{id}\" x=\"-100%\" y=\"-100%\" width=\"300%\" height=\"300%\">");
            if blur > 0.0 {
                let _ = write!(self.defs, "<feGaussianBlur stdDeviation=\"{}\"/>", blur / 2.0);
            }
            if shadow > 0.0 {
                let s = vec2(n, "ShadowOffset");
                if num(n, "Rotation") != 0.0 {
                    self.losses.push(format!("{}: en SVG la sombra gira con la capa", n.name));
                }
                let _ = write!(self.defs, "<feDropShadow dx=\"{}\" dy=\"{}\" stdDeviation=\"{}\" flood-color=\"{}\" flood-opacity=\"{shadow}\"/>", s.x, s.y, num(n, "ShadowBlur") / 2.0, hex(color(n, "ShadowColor")));
            }
            self.defs.push_str("</filter>\n");
            let _ = write!(attrs, r#" filter="url(#{id})""#);
        }
        let _ = writeln!(self.body, r#"<g id="{}" {attrs}>"#, esc(&n.name));
        let fx = render::has_pixel_effects(n);
        match n.class.as_str() {
            "Group" if !fx => self.children(&n.children)?,
            _ if fx => {
                self.losses.push(format!("{}: sus efectos se guardaron como imagen", n.name));
                self.raster(n)?
            }
            "Paint" | "Image" => self.raster(n)?,
            _ => self.shape(n),
        }
        self.body.push_str("</g>\n");
        Ok(())
    }

    fn raster(&mut self, n: &Node) -> Result<(), String> {
        if n.class == "Paint" {
            self.losses.push(format!("{}: las pinceladas se guardaron como imagen", n.name));
        }
        // The layer alone, untransformed, at twice its size.
        // Room for what the effects spread past the layer.
        let b = geom::local_box(self.doc, n);
        let zoom = if render::has_pixel_effects(n) && matches!(get(n, "BlurKind").as_str(), "Zoom" | "Spin") { b.width().max(b.height()) * 0.5 } else { 0.0 };
        let reach = if render::has_pixel_effects(n) { render::effects_reach(n) + zoom } else { 0.0 };
        let b = b.inflate(reach, reach).expand();
        if b.width() < 1.0 || b.height() < 1.0 {
            return Ok(());
        }
        let mut d = Document::new_graphic(self.doc.project_id.clone(), "capa");
        let board = Node::new("Artboard", "a").prop("Size", Value::Vector2(Vector2 { x: b.width() as f32, y: b.height() as f32 }));
        let id = board.id.clone();
        d.insert(board, None, None).map_err(|e| e.to_string())?;
        let mut copy = n.clone();
        for p in ["Rotation", "Transparency", "Blend", "Scale", "ShadowTransparency", "Mask"] {
            copy.properties.remove(p);
        }
        if get(n, "BlurKind") == "Gaussian" {
            copy.properties.remove("Blur");
        }
        copy.properties.insert("Position".into(), Value::Vector2(Vector2 { x: -b.x0 as f32, y: -b.y0 as f32 }));
        let kids = std::mem::take(&mut copy.children);
        let parent = copy.id.clone();
        d.insert(copy, Some(id.clone()), None).map_err(|e| e.to_string())?;
        copy_into(self.doc, &mut d, &kids, &parent)?;
        let img = render::artboard(&d, &id, ((b.width() * 2.0) as u32).clamp(1, 4096), self.src)?;
        self.embed(&img, b)
    }

    fn shape(&mut self, n: &Node) {
        let path = geom::outline(self.doc, n);
        if path.is_empty() {
            return;
        }
        let a1 = 1.0 - num(n, "FillTransparency");
        let (c1, c2) = (color(n, "Color"), color(n, "Color2"));
        let kind = get(n, "Fill");
        let fill = match kind.as_str() {
            "None" => "fill=\"none\"".to_string(),
            "Linear" | "Radial" => {
                let id = self.id();
                let b = path.bounding_box();
                let (tag, geo) = if kind == "Linear" {
                    let (s, e) = render::gradient_line(b, num(n, "GradientAngle"));
                    ("linearGradient", format!(r#"x1="{}" y1="{}" x2="{}" y2="{}""#, s.x, s.y, e.x, e.y))
                } else {
                    let c = b.center();
                    ("radialGradient", format!(r#"cx="{}" cy="{}" r="{}""#, c.x, c.y, b.width().max(b.height()) / 2.0))
                };
                let _ = writeln!(
                    self.defs,
                    "<{tag} id=\"{id}\" gradientUnits=\"userSpaceOnUse\" {geo}><stop offset=\"0\" stop-color=\"{}\" stop-opacity=\"{a1}\"/><stop offset=\"1\" stop-color=\"{}\" stop-opacity=\"{}\"/></{tag}>",
                    hex(c1),
                    hex(c2),
                    1.0 - num(n, "FillTransparency2")
                );
                format!("fill=\"url(#{id})\"")
            }
            _ => format!("fill=\"{}\" fill-opacity=\"{a1}\"", hex(c1)),
        };
        let t = num(n, "Thickness");
        let stroke = if t > 0.0 {
            format!(
                " stroke=\"{}\" stroke-opacity=\"{}\" stroke-width=\"{t}\" stroke-linecap=\"round\" stroke-linejoin=\"{}\"",
                hex(color(n, "StrokeColor")),
                1.0 - num(n, "StrokeTransparency"),
                get(n, "Join").to_lowercase()
            )
        } else {
            String::new()
        };
        let rule = if geom::even_odd(n) { " fill-rule=\"evenodd\"" } else { "" };
        let _ = writeln!(self.body, "<path d=\"{}\" {fill}{stroke}{rule}/>", to_d(&path));
    }
}

/// Layers read from an SVG, ready to insert, and what was not understood.
pub struct Import {
    pub size: (f64, f64),
    pub layers: Vec<Node>,
    pub losses: Vec<String>,
}

#[derive(Clone)]
struct St {
    tf: Affine,
    fill: String,
    stroke: String,
    width: f64,
    fill_a: f64,
    stroke_a: f64,
    opacity: f64,
    color: String,
    even_odd: bool,
    hidden: bool,
}

#[derive(Default, Clone)]
struct Grad {
    radial: bool,
    stops: Vec<(Color3, f64)>,
    angle: f64,
}

const MAX_LAYERS: usize = 5000;
const MAX_DEPTH: usize = 64;

pub fn import(bytes: &[u8]) -> Result<Import, String> {
    if bytes.len() > 10_000_000 {
        return Err("el SVG supera 10 MB".into());
    }
    let grads = gradients(bytes)?;
    let mut out = Import { size: (0.0, 0.0), layers: Vec::new(), losses: Vec::new() };
    let mut seen: BTreeSet<String> = BTreeSet::new();
    let root = St { tf: Affine::IDENTITY, fill: "#000".into(), stroke: "none".into(), width: 1.0, fill_a: 1.0, stroke_a: 1.0, opacity: 1.0, color: "#000".into(), even_odd: false, hidden: false };
    let mut stack = vec![root];
    for ev in xml::EventReader::new(bytes) {
        match ev.map_err(|e| format!("SVG no válido: {e}"))? {
            XmlEvent::StartElement { name, attributes, .. } => {
                if stack.len() > MAX_DEPTH {
                    return Err("el SVG tiene demasiados niveles".into());
                }
                let a: HashMap<String, String> = attributes.into_iter().map(|a| (a.name.local_name, a.value)).collect();
                let mut st = stack.last().unwrap().clone();
                st.read(&a);
                let tag = name.local_name.as_str();
                let f = |k: &str| a.get(k).map(|v| length(v)).unwrap_or(0.0);
                match tag {
                    "svg" if out.size.0 == 0.0 => {
                        let vb: Vec<f64> = a.get("viewBox").map(|v| numbers(v)).unwrap_or_default();
                        if let [x, y, w, h] = vb[..] {
                            out.size = (w, h);
                            st.tf *= Affine::translate((-x, -y));
                        } else {
                            out.size = (f("width"), f("height"));
                        }
                    }
                    "defs" | "clipPath" | "mask" | "symbol" | "marker" | "pattern" | "linearGradient" | "radialGradient" | "stop" | "metadata" | "style" | "filter" => {
                        st.hidden = true;
                        if matches!(tag, "clipPath" | "mask" | "pattern" | "filter" | "style") {
                            seen.insert(format!("<{tag}>"));
                        }
                    }
                    "g" | "a" | "svg" | "title" | "desc" => {}
                    "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" if !st.hidden => {
                        let path = match tag {
                            "path" => a.get("d").map(|d| geom::parse(d)).transpose().unwrap_or_else(|e| {
                                seen.insert(e);
                                None
                            }),
                            "rect" => {
                                let r = Rect::new(f("x"), f("y"), f("x") + f("width"), f("y") + f("height"));
                                let rad = if f("rx") > 0.0 { f("rx") } else { f("ry") };
                                Some(if rad > 0.0 { RoundedRect::from_rect(r, rad).to_path(0.01) } else { r.to_path(0.01) })
                            }
                            "circle" => Some(Circle::new((f("cx"), f("cy")), f("r")).to_path(0.01)),
                            "ellipse" => Some(Ellipse::new((f("cx"), f("cy")), (f("rx"), f("ry")), 0.0).to_path(0.01)),
                            "line" => Some(poly(&[f("x1"), f("y1"), f("x2"), f("y2")], false)),
                            _ => Some(poly(&a.get("points").map(|p| numbers(p)).unwrap_or_default(), tag == "polygon")),
                        };
                        if let Some(p) = path.filter(|p| !p.is_empty()) {
                            if out.layers.len() >= MAX_LAYERS {
                                return Err(format!("el SVG tiene más de {MAX_LAYERS} formas"));
                            }
                            let label = a.get("id").cloned().unwrap_or_else(|| format!("{tag} {}", out.layers.len() + 1));
                            if let Some(n) = layer(p, &st, &grads, &label, &mut seen) {
                                out.layers.push(n);
                            }
                        }
                    }
                    _ if st.hidden => {}
                    other => {
                        seen.insert(format!("<{other}>"));
                    }
                }
                for k in ["clip-path", "mask", "filter"] {
                    if !st.hidden && a.contains_key(k) {
                        seen.insert(k.to_string());
                    }
                }
                stack.push(st);
            }
            XmlEvent::EndElement { .. } => {
                stack.pop();
            }
            _ => {}
        }
    }
    if out.layers.is_empty() {
        return Err("el SVG no tiene formas compatibles".into());
    }
    if out.size.0 <= 0.0 || out.size.1 <= 0.0 || !out.size.0.is_finite() || !out.size.1.is_finite() {
        let b = out.layers.iter().map(|n| Rect::from_origin_size(geom::v(vec2(n, "Position")).to_point(), geom::v(vec2(n, "Size")).to_size())).reduce(|a, b| a.union(b)).unwrap_or(Rect::ZERO);
        out.size = (b.x1.max(1.0), b.y1.max(1.0));
    }
    out.losses = seen.into_iter().map(|s| format!("no se importó {s}")).collect();
    Ok(out)
}

fn layer(mut p: BezPath, st: &St, grads: &HashMap<String, Grad>, name: &str, seen: &mut BTreeSet<String>) -> Option<Node> {
    p.apply_affine(st.tf);
    let b = p.bounding_box();
    if !b.is_finite() {
        return None;
    }
    // Keep sizes away from zero, so straight lines can be scaled.
    let (w, h) = (b.width().max(0.01), b.height().max(0.01));
    p.apply_affine(Affine::translate(-b.origin().to_vec2()));
    let size = Value::Vector2(Vector2 { x: w as f32, y: h as f32 });
    let mut n = Node::new("Path", name).prop("Position", Value::Vector2(Vector2 { x: b.x0 as f32, y: b.y0 as f32 })).prop("Size", size.clone()).prop("Natural", size).prop("D", Value::String(to_d(&p)));
    if st.even_odd {
        n = n.prop("EvenOdd", Value::Bool(true));
    }
    if st.opacity < 1.0 {
        n = n.prop("Transparency", Value::Number(1.0 - st.opacity));
    }
    match st.fill.as_str() {
        "none" | "transparent" => n = n.prop("Fill", Value::enum_item("GfxFill", "None")),
        f if f.starts_with("url(") => {
            let id = f.trim_start_matches("url(").trim_end_matches(')').trim_matches(['\'', '"', '#']);
            match grads.get(id).filter(|g| !g.stops.is_empty()) {
                Some(g) => {
                    if g.stops.len() > 2 {
                        seen.insert("los colores intermedios de los degradados".into());
                    }
                    let (a, z) = (g.stops[0], g.stops[g.stops.len() - 1]);
                    n = n
                        .prop("Fill", Value::enum_item("GfxFill", if g.radial { "Radial" } else { "Linear" }))
                        .prop("Color", Value::Color3(a.0))
                        .prop("FillTransparency", Value::Number(1.0 - a.1 * st.fill_a))
                        .prop("Color2", Value::Color3(z.0))
                        .prop("FillTransparency2", Value::Number(1.0 - z.1 * st.fill_a))
                        .prop("GradientAngle", Value::Number(g.angle));
                }
                None => {
                    seen.insert(format!("el relleno {f}"));
                }
            }
        }
        f => {
            let c = paint(f, &st.color).unwrap_or_else(|| {
                seen.insert(format!("el color {f}"));
                Color3 { r: 0.0, g: 0.0, b: 0.0 }
            });
            n = n.prop("Color", Value::Color3(c));
            if st.fill_a < 1.0 {
                n = n.prop("FillTransparency", Value::Number(1.0 - st.fill_a));
            }
        }
    }
    if let Some(c) = paint(&st.stroke, &st.color).filter(|_| st.stroke != "none" && st.width > 0.0) {
        n = n.prop("Thickness", Value::Number(st.width * st.tf.determinant().abs().sqrt())).prop("StrokeColor", Value::Color3(c));
        if st.stroke_a < 1.0 {
            n = n.prop("StrokeTransparency", Value::Number(1.0 - st.stroke_a));
        }
    }
    Some(n)
}

impl St {
    fn read(&mut self, a: &HashMap<String, String>) {
        let mut all = a.clone();
        for (k, v) in a.get("style").into_iter().flat_map(|s| s.split(';')).filter_map(|d| d.split_once(':')) {
            all.insert(k.trim().into(), v.trim().into());
        }
        let alpha = |v: &str| v.strip_suffix('%').and_then(|p| p.parse::<f64>().ok().map(|p| p / 100.0)).or_else(|| v.parse().ok()).unwrap_or(1.0).clamp(0.0, 1.0);
        for (k, v) in &all {
            match k.as_str() {
                "fill" => self.fill = v.clone(),
                "stroke" => self.stroke = v.clone(),
                "color" => self.color = v.clone(),
                "stroke-width" => self.width = length(v),
                "fill-opacity" => self.fill_a = alpha(v),
                "stroke-opacity" => self.stroke_a = alpha(v),
                "opacity" => self.opacity *= alpha(v),
                "fill-rule" => self.even_odd = v == "evenodd",
                "transform" => self.tf *= transform(v),
                "display" if v == "none" => self.hidden = true,
                _ => {}
            }
        }
    }
}

fn gradients(bytes: &[u8]) -> Result<HashMap<String, Grad>, String> {
    let mut out: HashMap<String, Grad> = HashMap::new();
    let mut links = Vec::new();
    let mut cur: Option<String> = None;
    for ev in xml::EventReader::new(bytes) {
        match ev.map_err(|e| format!("SVG no válido: {e}"))? {
            XmlEvent::StartElement { name, attributes, .. } => {
                let mut a: HashMap<String, String> = attributes.into_iter().map(|a| (a.name.local_name, a.value)).collect();
                match name.local_name.as_str() {
                    t @ ("linearGradient" | "radialGradient") => {
                        let id = a.get("id").cloned().unwrap_or_default();
                        let g = |k: &str, d: f64| a.get(k).map(|v| length(v)).unwrap_or(d);
                        let d = Vec2::new(g("x2", 1.0) - g("x1", 0.0), g("y2", 0.0) - g("y1", 0.0));
                        out.insert(id.clone(), Grad { radial: t == "radialGradient", stops: vec![], angle: d.y.atan2(d.x).to_degrees() });
                        if let Some(h) = a.get("href") {
                            links.push((id.clone(), h.trim_start_matches('#').to_string()));
                        }
                        cur = Some(id);
                    }
                    "stop" => {
                        let style = a.get("style").cloned().unwrap_or_default();
                        for (k, v) in style.split(';').filter_map(|d| d.split_once(':')) {
                            a.insert(k.trim().into(), v.trim().into());
                        }
                        let c = a.get("stop-color").and_then(|c| paint(c, "#000")).unwrap_or(Color3 { r: 0.0, g: 0.0, b: 0.0 });
                        let o = a.get("stop-opacity").and_then(|v| v.parse().ok()).unwrap_or(1.0f64);
                        if let Some(g) = cur.as_ref().and_then(|c| out.get_mut(c)) {
                            g.stops.push((c, o.clamp(0.0, 1.0)));
                        }
                    }
                    _ => {}
                }
            }
            XmlEvent::EndElement { name } if name.local_name.ends_with("Gradient") => cur = None,
            _ => {}
        }
    }
    for (id, from) in links {
        if let Some(stops) = out.get(&from).map(|g| g.stops.clone()) {
            if let Some(g) = out.get_mut(&id).filter(|g| g.stops.is_empty()) {
                g.stops = stops;
            }
        }
    }
    Ok(out)
}

fn numbers(s: &str) -> Vec<f64> {
    s.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|t| t.parse().ok()).filter(|v: &f64| v.is_finite()).collect()
}

fn length(s: &str) -> f64 {
    let t = s.trim();
    let (num, k) = match t {
        t if t.ends_with('%') => (&t[..t.len() - 1], 0.01),
        t if t.ends_with("px") => (&t[..t.len() - 2], 1.0),
        t if t.ends_with("pt") => (&t[..t.len() - 2], 4.0 / 3.0),
        t if t.ends_with("mm") => (&t[..t.len() - 2], 96.0 / 25.4),
        t => (t, 1.0),
    };
    num.trim().parse::<f64>().ok().filter(|v| v.is_finite()).unwrap_or(0.0) * k
}

fn poly(n: &[f64], close: bool) -> BezPath {
    let mut p = BezPath::new();
    for (i, c) in n.as_chunks::<2>().0.iter().enumerate() {
        if i == 0 {
            p.move_to((c[0], c[1]));
        } else {
            p.line_to((c[0], c[1]));
        }
    }
    if close && !p.is_empty() {
        p.close_path();
    }
    p
}

fn transform(s: &str) -> Affine {
    let mut tf = Affine::IDENTITY;
    for part in s.split(')') {
        let Some((name, args)) = part.split_once('(') else {
            continue;
        };
        let n = numbers(args);
        let g = |i: usize, d: f64| n.get(i).copied().unwrap_or(d);
        tf *= match name.trim_matches(|c: char| c == ',' || c.is_whitespace()) {
            "translate" => Affine::translate((g(0, 0.0), g(1, 0.0))),
            "scale" => Affine::scale_non_uniform(g(0, 1.0), g(1, g(0, 1.0))),
            "rotate" => Affine::rotate_about(g(0, 0.0).to_radians(), Point::new(g(1, 0.0), g(2, 0.0))),
            "matrix" if n.len() == 6 => Affine::new([n[0], n[1], n[2], n[3], n[4], n[5]]),
            "skewX" => Affine::skew(g(0, 0.0).to_radians().tan(), 0.0),
            "skewY" => Affine::skew(0.0, g(0, 0.0).to_radians().tan()),
            _ => Affine::IDENTITY,
        };
    }
    tf
}

fn paint(s: &str, current: &str) -> Option<Color3> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("currentColor") {
        return if current.eq_ignore_ascii_case("currentColor") { None } else { paint(current, "#000") };
    }
    if let Some(body) = s.strip_prefix("rgb").map(|b| b.trim_start_matches('a').trim_start_matches('(').trim_end_matches(')')) {
        let v: Vec<f64> = body
            .split(|c: char| c == ',' || c == '/' || c.is_whitespace())
            .filter(|t| !t.is_empty())
            .filter_map(|t| t.strip_suffix('%').map(|p| p.parse().ok().map(|p: f64| p * 2.55)).unwrap_or_else(|| t.parse().ok()))
            .collect();
        return (v.len() >= 3).then(|| Color3 { r: (v[0] / 255.0) as f32, g: (v[1] / 255.0) as f32, b: (v[2] / 255.0) as f32 });
    }
    // Hex and CSS names, from the color library vello already brings.
    let c = s.parse::<vello_cpu::color::AlphaColor<vello_cpu::color::Srgb>>().ok()?;
    let [r, g, b, _] = c.components;
    Some(Color3 { r, g, b })
}

/// Copy layers and everything inside them under `parent` of another document.
fn copy_into(src: &Document, d: &mut Document, ids: &[NodeId], parent: &NodeId) -> Result<(), String> {
    for n in ids.iter().filter_map(|k| src.get(k)) {
        let mut c = n.clone();
        let kids = std::mem::take(&mut c.children);
        d.insert(c, Some(parent.clone()), None).map_err(|e| e.to_string())?;
        copy_into(src, d, &kids, &n.id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::tests::{add, board, vec};
    use crate::render::tests::draw;
    use crate::render::Images;

    const ICON: &str = r##"<?xml version="1.0"?>
<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="10 0 100 50">
<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#f00"/><stop offset="1" style="stop-color:rgb(0,0,255);stop-opacity:.5"/></linearGradient></defs>
<g fill="lime" transform="translate(10 0)"><rect width="50" height="50" style="opacity:.5"/><circle cx="75" cy="25" r="20" fill="url(#g)" stroke="currentColor" color="white" stroke-width="2"/></g>
<path d="M10 0h5v5h-5z" fill="none" stroke="#123"/><text x="1">hola</text><use href="#g"/></svg>"##;

    #[test]
    fn imports_shapes_styles_and_reports_the_rest() {
        let i = import(ICON.as_bytes()).unwrap();
        assert_eq!((i.size, i.layers.len()), ((100.0, 50.0), 3));
        let r = &i.layers[0];
        assert_eq!((vec2(r, "Position"), vec2(r, "Size")), (Vector2 { x: 0.0, y: 0.0 }, Vector2 { x: 50.0, y: 50.0 }));
        assert_eq!((color(r, "Color").to_rgb8(), num(r, "Transparency")), ([0, 255, 0], 0.5));
        let c = &i.layers[1];
        assert_eq!((get(c, "Fill").as_str(), num(c, "GradientAngle"), num(c, "FillTransparency2"), num(c, "Thickness")), ("Linear", 90.0, 0.5, 2.0));
        assert_eq!(color(c, "StrokeColor").to_rgb8(), [255, 255, 255]);
        assert_eq!(get(&i.layers[2], "Fill"), "None");
        assert!(i.losses.iter().any(|l| l.contains("<text>")) && i.losses.iter().any(|l| l.contains("<use>")), "{:?}", i.losses);
    }

    #[test]
    fn hostile_files_are_refused() {
        assert!(import(b"<svg").is_err() && import(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_err());
        let bomb = r#"<!DOCTYPE l [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;"><!ENTITY d "&c;&c;&c;&c;&c;&c;&c;&c;&c;&c;"><!ENTITY e "&d;&d;&d;&d;&d;&d;&d;&d;&d;&d;"><!ENTITY f "&e;&e;&e;&e;&e;&e;&e;&e;&e;&e;"><!ENTITY g "&f;&f;&f;&f;&f;&f;&f;&f;&f;&f;">]><svg><g id="&g;"/></svg>"#;
        assert!(import(bomb.as_bytes()).is_err());
        let deep = format!("<svg>{}</svg>", "<g>".repeat(200));
        assert!(import(deep.as_bytes()).is_err());
    }

    #[test]
    fn export_reads_back_the_same_picture() {
        let (mut d, a) = board(60.0, 60.0);
        let b = add(&mut d, Some(&a), Node::new("Boolean", "corte & <1>").prop("Op", Value::enum_item("GfxOp", "Subtract")).prop("Color", Value::Color3(Color3::rgb8(200, 30, 30))));
        add(&mut d, Some(&b), Node::new("Rectangle", "r").prop("Position", vec(10.0, 10.0)).prop("Size", vec(40.0, 40.0)));
        add(&mut d, Some(&b), Node::new("Ellipse", "e").prop("Position", vec(20.0, 20.0)).prop("Size", vec(20.0, 20.0)));
        let images = Images::default();
        let src = Source { project: None, images: &images };
        let (svg, losses) = export(&d, &a, 60, &src).unwrap();
        assert!(losses.is_empty());
        let back = import(svg.as_bytes()).unwrap();
        let (mut d2, a2) = board(60.0, 60.0);
        for n in back.layers {
            add(&mut d2, Some(&a2), n);
        }
        let (x, y) = (draw(&d, &a, 60), draw(&d2, &a2, 60));
        let worst = x.pixels().zip(y.pixels()).flat_map(|(a, b)| (0..4).map(move |i| a.0[i].abs_diff(b.0[i]))).max().unwrap();
        assert!(worst <= 8, "{worst}");

        // What SVG cannot say is embedded and reported.
        let p = add(&mut d, Some(&a), Node::new("Paint", "p"));
        add(&mut d, Some(&p), Node::new("Stroke", "s").prop("D", Value::String("M5 5 L20 20".into())));
        let (svg, losses) = export(&d, &a, 60, &src).unwrap();
        assert!(svg.contains("data:image/png;base64,") && losses.len() == 1);
        // A glowing layer goes as a picture with room for its light.
        let g = add(&mut d, Some(&a), Node::new("Ellipse", "g").prop("Size", vec(10.0, 10.0)).prop("Glow", Value::Number(1.0)));
        let (svg, losses) = export(&d, &a, 60, &src).unwrap();
        assert!(losses.iter().any(|l| l.contains("efectos")) && svg.matches("data:image/png;base64,").count() == 2);
        d.remove(&g).unwrap();
        // So does a group with effects, with what is inside it.
        let gr = add(&mut d, Some(&a), Node::new("Group", "gr").prop("Distort", Value::enum_item("GfxDistort", "Twirl")));
        let inner = add(&mut d, Some(&gr), Node::new("Group", "in"));
        add(&mut d, Some(&inner), Node::new("Rectangle", "r").prop("Size", vec(10.0, 10.0)));
        let (svg, losses) = export(&d, &a, 60, &src).unwrap();
        assert!(losses.iter().any(|l| l.contains("gr: sus efectos")) && svg.matches("data:image/png;base64,").count() == 2);
        d.remove(&gr).unwrap();
        add(&mut d, Some(&a), Node::new("Adjust", "j").prop("Hue", Value::Number(20.0)));
        let (svg, losses) = export(&d, &a, 60, &src).unwrap();
        assert!(!svg.contains("<path") && losses[0].contains("ajuste"));
    }
}
