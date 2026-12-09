//! Text as outlines, so it exports the same everywhere.
// ponytail: one glyph per character, no kerning or shaping; add a shaper if
// Arabic or ligatures are needed.

use skrifa::instance::{LocationRef, Size};
use skrifa::outline::{DrawSettings, OutlinePen};
use skrifa::{FontRef, MetadataProvider};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};
use vello_cpu::kurbo::{Affine, BezPath, ParamCurve, ParamCurveArclen, ParamCurveDeriv, Point, Rect, Shape, Vec2};

pub const FONT_NAMES: &[&str] = &["SegoeUIBold", "SegoeUI", "ArialBlack", "ArialBold", "Impact", "Bahnschrift", "TrebuchetBold", "VerdanaBold", "GeorgiaBold", "ComicSansBold", "ConsolasBold", "Ubuntu"];

const FILES: &[&str] = &["segoeuib.ttf", "segoeui.ttf", "ariblk.ttf", "arialbd.ttf", "impact.ttf", "bahnschrift.ttf", "trebucbd.ttf", "verdanab.ttf", "georgiab.ttf", "comicbd.ttf", "consolab.ttf"];

fn path(name: &str) -> Option<std::path::PathBuf> {
    let file = FONT_NAMES.iter().position(|n| *n == name).and_then(|i| FILES.get(i))?;
    Some(std::path::PathBuf::from(std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".into())).join("Fonts").join(file))
}

pub fn available(name: &str) -> bool {
    name == "Ubuntu" || path(name).is_some_and(|p| p.exists())
}

/// Font bytes; the bundled Ubuntu stands in for a font this computer lacks.
fn bytes(name: &str) -> Arc<Vec<u8>> {
    static CACHE: OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = OnceLock::new();
    let mut c = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    c.entry(name.to_string())
        .or_insert_with(|| {
            let b = path(name).and_then(|p| std::fs::read(p).ok()).filter(|b| FontRef::new(b).is_ok());
            Arc::new(b.unwrap_or_else(|| epaint_default_fonts::UBUNTU_LIGHT.to_vec()))
        })
        .clone()
}

/// Identifies the font file actually used, for output hashes.
pub fn fingerprint(name: &str) -> String {
    format!("{name}:{}", bytes(name).len())
}

struct Pen<'a>(&'a mut BezPath, Affine);

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Point {
        self.1 * Point::new(x as f64, -y as f64)
    }
}

impl OutlinePen for Pen<'_> {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to(self.at(x, y));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to(self.at(x, y));
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.quad_to(self.at(a, b), self.at(x, y));
    }
    fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
        self.0.curve_to(self.at(a, b), self.at(c, d), self.at(x, y));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

pub struct Style<'a> {
    pub font: &'a str,
    pub size: f64,
    pub spacing: f64,
    pub align: &'a str,
}

/// Outlines of `text` and its box (0,0)-(w,h). With a curve, the box is the
/// outlines' own.
pub fn layout(text: &str, st: &Style, curve: Option<&BezPath>) -> (BezPath, Rect) {
    let data = bytes(st.font);
    let mut out = BezPath::new();
    let Ok(font) = FontRef::new(&data) else {
        return (out, Rect::ZERO);
    };
    let size = Size::new(st.size as f32);
    let (map, gm, m, outlines) = (font.charmap(), font.glyph_metrics(size, LocationRef::default()), font.metrics(size, LocationRef::default()), font.outline_glyphs());
    let advance = |c: char| map.map(c).and_then(|g| gm.advance_width(g)).unwrap_or(st.size as f32 * 0.5) as f64 + st.spacing;
    let width = |l: &str| (l.chars().map(advance).sum::<f64>() - st.spacing).max(0.0);
    let factor = match st.align {
        "Center" => 0.5,
        "Right" => 1.0,
        _ => 0.0,
    };
    let mut draw = |c: char, tf: Affine| {
        if let Some(g) = map.map(c).and_then(|g| outlines.get(g)) {
            let _ = g.draw(DrawSettings::unhinted(size, LocationRef::default()), &mut Pen(&mut out, tf));
        }
    };
    if let Some(curve) = curve {
        let segs: Vec<_> = curve.segments().map(|s| (s, s.arclen(0.1))).filter(|(_, l)| *l > 0.0).collect();
        let total: f64 = segs.iter().map(|(_, l)| l).sum();
        let line = text.replace('\n', " ");
        let mut x = (total - width(&line)) * factor;
        for c in line.chars() {
            let adv = advance(c);
            let mid = x + (adv - st.spacing) / 2.0;
            x += adv;
            // Text longer than the curve continues straight past its ends.
            let mut s = mid;
            let mut place = None;
            for (i, (seg, len)) in segs.iter().enumerate() {
                if s <= *len || i + 1 == segs.len() {
                    let t = seg.inv_arclen(s.clamp(0.0, *len), 0.1);
                    let (p, d) = tangent(seg, t);
                    place = Some((p + d * (s - s.clamp(0.0, *len)), d));
                    break;
                }
                s -= len;
            }
            if let Some((p, d)) = place {
                draw(c, Affine::translate(p.to_vec2()) * Affine::rotate(d.y.atan2(d.x)) * Affine::translate((-(adv - st.spacing) / 2.0, 0.0)));
            }
        }
        let b = if out.is_empty() { Rect::ZERO } else { out.bounding_box() };
        return (out, b);
    }
    let lines: Vec<&str> = text.split('\n').collect();
    let w = lines.iter().map(|l| width(l)).fold(1.0, f64::max);
    let (asc, line_h) = (m.ascent as f64, (m.ascent - m.descent + m.leading) as f64);
    for (i, l) in lines.iter().enumerate() {
        let mut x = (w - width(l)) * factor;
        for c in l.chars() {
            draw(c, Affine::translate((x, asc + line_h * i as f64)));
            x += advance(c);
        }
    }
    (out, Rect::new(0.0, 0.0, w, line_h * lines.len() as f64))
}

fn tangent(seg: &vello_cpu::kurbo::PathSeg, t: f64) -> (Point, Vec2) {
    use vello_cpu::kurbo::PathSeg::*;
    let d = match seg {
        Line(l) => l.p1 - l.p0,
        Quad(q) => q.deriv().eval(t).to_vec2(),
        Cubic(c) => c.deriv().eval(t).to_vec2(),
    };
    // A handle on top of its anchor has no derivative there.
    let d = if d.hypot() > 1e-6 { d } else { seg.eval((t + 0.01).min(1.0)) - seg.eval((t - 0.01).max(0.0)) };
    (seg.eval(t), if d.hypot() > 1e-9 { d.normalize() } else { Vec2::new(1.0, 0.0) })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ST: Style = Style { font: "Ubuntu", size: 40.0, spacing: 0.0, align: "Left" };

    #[test]
    fn lines_grow_and_align() {
        let (a, one) = layout("Hola", &ST, None);
        let (_, two) = layout("Hola\nH", &ST, None);
        assert!(!a.is_empty() && one.width() > 40.0);
        assert!((two.height() - one.height() * 2.0).abs() < 0.01 && two.width() == one.width());
        let (right, _) = layout("H\nHola", &Style { align: "Right", ..ST }, None);
        let (left, _) = layout("H\nHola", &ST, None);
        assert!(right.bounding_box().x0 > left.bounding_box().x0 - 1.0 && right != left);
    }

    #[test]
    fn text_follows_a_curve() {
        let mut arc = BezPath::new();
        arc.move_to((0.0, 100.0));
        arc.curve_to((0.0, 0.0), (200.0, 0.0), (200.0, 100.0));
        let (p, b) = layout("MMMM", &Style { align: "Center", size: 30.0, ..ST }, Some(&arc));
        assert!(!p.is_empty());
        // The ends hang lower than a straight line would.
        assert!(b.height() > 25.0, "{b:?}");
        let degenerate = BezPath::from_svg("M0 0 L0 0").unwrap();
        assert!(layout("x", &ST, Some(&degenerate)).0.is_empty());
    }

    #[test]
    fn missing_fonts_fall_back() {
        assert!(!available("NoExiste"));
        assert_eq!(layout("a", &Style { font: "NoExiste", ..ST }, None).0, layout("a", &ST, None).0);
    }
}
