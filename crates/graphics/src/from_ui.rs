//! An interface, as the canvas lays it out, turned into an artboard of
//! vector layers, so the selection exports to PNG, SVG and PDF with the same
//! renderers graphics use. Backgrounds keep their corner radius and stroke,
//! text its size, colour, weight and alignment, images their picture.
//! Approximations: clipping (ClipsDescendants), image tint and Fit or Tile
//! scaling are not reproduced; text uses the editor's font.

use crate::geom;
use creativity_core::{Color3, NodeId, ProjectId, Value, Vector2};
use creativity_document::{Document, Node};

/// One visible interface object, where the layout put it.
pub struct UiItem<'a> {
    pub node: &'a Node,
    /// x, y, width, height on the device.
    pub rect: [f32; 4],
    pub corner: f32,
    /// UIStroke thickness and RGBA.
    pub stroke: Option<(f32, [f32; 4])>,
}

fn v(x: f32, y: f32) -> Value {
    Value::Vector2(Vector2 { x, y })
}

fn n(x: f64) -> Value {
    Value::Number(x)
}

fn num(node: &Node, p: &str, d: f64) -> f64 {
    node.get(p).and_then(Value::as_f64).unwrap_or(d)
}

fn pick(node: &Node, p: &str, lo: &str, hi: &str) -> f32 {
    match node.get(p) {
        Some(Value::Enum { item, .. }) if item == lo => 0.0,
        Some(Value::Enum { item, .. }) if item == hi => 1.0,
        _ => 0.5,
    }
}

/// An artboard the size of `bounds` with a layer per thing the items draw,
/// back to front. Returns the document and the artboard.
pub fn from_ui(project: ProjectId, name: &str, items: &[UiItem], bounds: [f32; 4]) -> (Document, NodeId) {
    let mut d = Document::new_ui(project, name);
    let ab = Node::new("Artboard", name).prop("Size", v(bounds[2].max(1.0), bounds[3].max(1.0)));
    let a = ab.id.clone();
    let _ = d.insert(ab, None, None);
    for it in items {
        let u = it.node;
        let [x, y, w, h] = it.rect;
        let (x, y) = (x - bounds[0], y - bounds[1]);
        let turn = num(u, "Rotation", 0.0);
        let bg_t = num(u, "BackgroundTransparency", 0.0);
        if bg_t < 1.0 || it.stroke.is_some() {
            let mut r = Node::new("Rectangle", &u.name).prop("Position", v(x, y)).prop("Size", v(w, h)).prop("CornerRadius", n(it.corner as f64)).prop("Rotation", n(turn));
            if bg_t < 1.0 {
                let c = u.get("BackgroundColor3").and_then(Value::as_color3).unwrap_or(Color3::rgb8(163, 162, 165));
                r = r.prop("Color", Value::Color3(c)).prop("FillTransparency", n(bg_t));
            } else {
                r = r.prop("Fill", Value::enum_item("GfxFill", "None"));
            }
            if let Some((t, [sr, sg, sb, sa])) = it.stroke {
                r = r.prop("Thickness", n(t as f64)).prop("StrokeColor", Value::Color3(Color3 { r: sr, g: sg, b: sb })).prop("StrokeTransparency", n(1.0 - sa as f64));
            }
            let _ = d.insert(r, Some(a.clone()), None);
        }
        if u.class.starts_with("Image") {
            if let Some(rel) = &u.meta.local_image {
                let mut i = Node::new("Image", &u.name).prop("Position", v(x, y)).prop("Size", v(w, h)).prop("Transparency", n(num(u, "ImageTransparency", 0.0))).prop("Rotation", n(turn));
                i.meta.local_image = Some(rel.clone());
                let _ = d.insert(i, Some(a.clone()), None);
            }
        }
        if u.class.starts_with("Text") {
            let text = u.get("Text").and_then(Value::as_str).unwrap_or_default().to_string();
            if text.trim().is_empty() {
                continue;
            }
            let scaled = u.get("TextScaled").and_then(Value::as_bool) == Some(true);
            let size = if scaled { (h * 0.7).max(4.0) as f64 } else { num(u, "TextSize", 14.0) };
            let bold = matches!(u.get("Font"), Some(Value::Enum { item, .. }) if item.contains("Bold") || item.contains("Black") || item.contains("Heavy"));
            let (xa, ya) = (pick(u, "TextXAlignment", "Left", "Right"), pick(u, "TextYAlignment", "Top", "Bottom"));
            let align = ["Left", "Center", "Right"][(xa * 2.0) as usize];
            let c = u.get("TextColor3").and_then(Value::as_color3).unwrap_or(Color3::rgb8(27, 42, 53));
            let mut t = Node::new("Text", &u.name)
                .prop("Text", Value::String(text))
                .prop("TextSize", n(size))
                .prop("Font", Value::enum_item("GfxFont", if bold { "SegoeUIBold" } else { "SegoeUI" }))
                .prop("Align", Value::enum_item("GfxAlign", align))
                .prop("Color", Value::Color3(c))
                .prop("FillTransparency", n(num(u, "TextTransparency", 0.0)));
            let b = geom::text_of(&t).1;
            let (bw, bh) = (b.width() as f32, b.height() as f32);
            let px = x + (w - bw) * xa - b.x0 as f32;
            let py = y + (h - bh) * ya - b.y0 as f32;
            t = t.prop("Position", v(px, py)).prop("Rotation", n(turn));
            let _ = d.insert(t, Some(a.clone()), None);
        }
    }
    (d, a)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{Images, Source};

    #[test]
    fn a_rounded_button_with_centred_text_renders_and_exports() {
        let btn = Node::new("TextButton", "Jugar")
            .prop("BackgroundColor3", Value::Color3(Color3::rgb8(40, 160, 90)))
            .prop("Text", Value::String("JUGAR".into()))
            .prop("TextSize", Value::Number(24.0))
            .prop("TextColor3", Value::Color3(Color3::rgb8(255, 255, 255)));
        let items = [UiItem { node: &btn, rect: [100.0, 50.0, 200.0, 60.0], corner: 12.0, stroke: Some((2.0, [0.0, 0.0, 0.0, 1.0])) }];
        let (doc, ab) = from_ui(ProjectId::new(), "Botón", &items, [100.0, 50.0, 200.0, 60.0]);
        let images = Images::default();
        let src = Source { project: None, images: &images };
        let img = crate::render::artboard(&doc, &ab, 200, &src).unwrap();
        assert_eq!(img.dimensions(), (200, 60));
        let green = img.get_pixel(30, 30).0;
        assert!(green[1] > green[0] + 60 && green[3] == 255, "the button's colour: {green:?}");
        assert!(img.get_pixel(0, 0).0[3] < 128, "the rounded corner stays clear");
        // White text in the middle, none at the left edge.
        let white = |x0: u32, x1: u32| (x0..x1).flat_map(|x| (20..40).map(move |y| (x, y))).filter(|(x, y)| img.get_pixel(*x, *y).0[0] > 200).count();
        assert!(white(60, 140) > 30 && white(4, 40) == 0);
        let (svg, _) = crate::svg::export(&doc, &ab, 200, &src).unwrap();
        assert!(svg.contains("<svg") && svg.contains("#28a05a"));
        let (pdf, warnings) = crate::pdf::export(&doc, &ab, &src).unwrap();
        assert!(pdf.starts_with(b"%PDF") && warnings.is_empty(), "{warnings:?}");
    }
}
