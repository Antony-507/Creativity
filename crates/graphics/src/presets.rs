//! Starting points: whole graphic documents with their outputs.

use crate::ops::vec;
use creativity_core::{Color3, NodeId, ProjectId, Value};
use creativity_document::{Document, Node, Override, Scenario};
use vello_cpu::kurbo::Vec2;

pub struct Preset {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
}

pub const PRESETS: &[Preset] = &[
    Preset { id: "blank", name: "Vacío", summary: "Una mesa de 512 × 512 con salida PNG" },
    Preset { id: "icon", name: "Icono con estados", summary: "Icono de habilidad: normal, encima y bloqueado" },
    Preset { id: "emblem", name: "Emblema", summary: "Escudo con estrella y texto en curva, en dos tamaños" },
    Preset { id: "panel", name: "Botón de nueve segmentos", summary: "Se estira sin deformar las esquinas" },
    Preset { id: "atlas", name: "Atlas de iconos", summary: "Cuatro iconos en una sola imagen" },
    Preset { id: "thumbnail", name: "Miniatura del juego", summary: "1920 × 1080 en PNG y JPEG" },
    Preset { id: "decal", name: "Calcomanía", summary: "1024 × 1024 con fondo transparente" },
    Preset { id: "banner", name: "Banner", summary: "1600 × 400 para tienda o anuncios" },
];

fn c(hex: u32) -> Value {
    Value::Color3(Color3::rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8))
}
fn at(x: f64, y: f64) -> Value {
    vec(Vec2::new(x, y))
}
fn n(v: f64) -> Value {
    Value::Number(v)
}
fn s(v: &str) -> Value {
    Value::String(v.into())
}
fn e(ty: &str, item: &str) -> Value {
    Value::enum_item(ty, item)
}

struct B(Document);

impl B {
    fn add(&mut self, parent: Option<&NodeId>, class: &str, name: &str, props: &[(&str, Value)]) -> NodeId {
        let mut node = Node::new(class, name);
        node.properties = props.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
        let id = node.id.clone();
        self.0.insert(node, parent.cloned(), None).expect("preset tree");
        id
    }
    fn board(&mut self, name: &str, w: f64, h: f64) -> NodeId {
        let pos = crate::ops::free_place(&self.0);
        self.add(None, "Artboard", name, &[("Position", vec(pos)), ("Size", at(w, h))])
    }
    fn out(&mut self, b: &NodeId, name: &str, width: f64, state: &str) {
        self.add(Some(b), "Output", name, &[("Width", n(width)), ("State", s(state))]);
    }
    fn state(&mut self, name: &str, o: &[(&NodeId, &str, Value)]) {
        self.0.design.scenarios.push(Scenario {
            name: name.into(),
            overrides: o.iter().map(|(id, p, v)| Override { node: (*id).clone(), property: (*p).into(), value: v.clone() }).collect(),
        });
    }
    fn shield(&mut self, parent: &NodeId, color: u32, color2: u32) -> NodeId {
        self.add(
            Some(parent),
            "Path",
            "Escudo",
            &[
                ("Position", at(76.0, 40.0)),
                ("Size", at(360.0, 432.0)),
                ("Natural", at(100.0, 120.0)),
                ("D", s("M50 0 C64 10 82 14 100 14 L100 58 C100 90 78 110 50 120 C22 110 0 90 0 58 L0 14 C18 14 36 10 50 0 Z")),
                ("Fill", e("GfxFill", "Linear")),
                ("Color", c(color)),
                ("Color2", c(color2)),
                ("Thickness", n(14.0)),
                ("StrokeColor", c(0xf5d878)),
                ("ShadowTransparency", n(0.55)),
                ("ShadowOffset", at(0.0, 10.0)),
                ("ShadowBlur", n(18.0)),
            ],
        )
    }
    fn star(&mut self, parent: &NodeId, x: f64, y: f64, size: f64, color: u32) -> NodeId {
        self.add(Some(parent), "Polygon", "Estrella", &[("Position", at(x, y)), ("Size", at(size, size)), ("Sides", n(5.0)), ("Inner", n(0.45)), ("Color", c(color)), ("Thickness", n(size / 26.0)), ("StrokeColor", c(0x7a4a06))])
    }
}

pub fn build(id: &str, project: ProjectId) -> Option<Document> {
    let p = PRESETS.iter().find(|p| p.id == id)?;
    let mut b = B(Document::new_graphic(project, if id == "blank" { "Gráfico" } else { p.name }));
    match id {
        "icon" => {
            let a = b.board("Icono", 512.0, 512.0);
            let back = b.add(
                Some(&a),
                "Rectangle",
                "Fondo",
                &[("Position", at(16.0, 16.0)), ("Size", at(480.0, 480.0)), ("CornerRadius", n(104.0)), ("Fill", e("GfxFill", "Linear")), ("Color", c(0x3d7bff)), ("Color2", c(0x1a2f8f)), ("Thickness", n(14.0)), ("StrokeColor", c(0x0b1746))],
            );
            let bolt = b.add(
                Some(&a),
                "Path",
                "Rayo",
                &[
                    ("Position", at(140.0, 76.0)),
                    ("Size", at(232.0, 360.0)),
                    ("Natural", at(58.0, 90.0)),
                    ("D", s("M34 0 L0 50 L24 50 L16 90 L58 34 L33 34 Z")),
                    ("Fill", e("GfxFill", "Linear")),
                    ("Color", c(0xfff3a0)),
                    ("Color2", c(0xffb020)),
                    ("Thickness", n(12.0)),
                    ("StrokeColor", c(0x0b1746)),
                    ("ShadowTransparency", n(0.6)),
                ],
            );
            let gray = b.add(Some(&a), "Adjust", "Gris al bloquear", &[("Visible", Value::Bool(false)), ("Saturation", n(-1.0)), ("Brightness", n(-0.15))]);
            let lock = b.add(Some(&a), "Group", "Candado", &[("Visible", Value::Bool(false)), ("Position", at(316.0, 300.0))]);
            b.add(Some(&lock), "Rectangle", "Arco", &[("Position", at(28.0, 0.0)), ("Size", at(84.0, 100.0)), ("CornerRadius", n(42.0)), ("Fill", e("GfxFill", "None")), ("Thickness", n(22.0)), ("StrokeColor", c(0xf2f4f8))]);
            b.add(Some(&lock), "Rectangle", "Cuerpo", &[("Position", at(0.0, 56.0)), ("Size", at(140.0, 112.0)), ("CornerRadius", n(22.0)), ("Color", c(0xf2f4f8)), ("Thickness", n(8.0)), ("StrokeColor", c(0x0b1746))]);
            b.state("Encima", &[(&back, "Color", c(0x6aa0ff)), (&bolt, "Rotation", n(-6.0))]);
            b.state("Bloqueado", &[(&gray, "Visible", Value::Bool(true)), (&lock, "Visible", Value::Bool(true))]);
            b.out(&a, "Normal", 256.0, "");
            b.out(&a, "Encima", 256.0, "Encima");
            b.out(&a, "Bloqueado", 256.0, "Bloqueado");
        }
        "emblem" => {
            let a = b.board("Emblema", 512.0, 512.0);
            b.shield(&a, 0xc8323c, 0x5e0f24);
            b.star(&a, 166.0, 176.0, 180.0, 0xffd34d);
            b.add(
                Some(&a),
                "Text",
                "Lema",
                &[("Text", s("CAMPEONES")), ("TextSize", n(46.0)), ("Color", c(0xfff4d6)), ("Align", e("GfxAlign", "Center")), ("Curve", s("M126,166 C190,128 322,128 386,166"))],
            );
            b.out(&a, "512", 512.0, "");
            b.out(&a, "Icono 128", 128.0, "");
            b.add(Some(&a), "Output", "Vector", &[("Width", n(512.0)), ("Format", e("GfxFormat", "Svg"))]);
        }
        "panel" => {
            let a = b.board("Botón", 192.0, 96.0);
            let face = b.add(
                Some(&a),
                "Rectangle",
                "Cara",
                &[("Position", at(4.0, 4.0)), ("Size", at(184.0, 84.0)), ("CornerRadius", n(22.0)), ("Fill", e("GfxFill", "Linear")), ("Color", c(0x58c46a)), ("Color2", c(0x2d8a45)), ("Thickness", n(6.0)), ("StrokeColor", c(0x123d1f))],
            );
            b.add(Some(&a), "Rectangle", "Brillo", &[("Position", at(16.0, 12.0)), ("Size", at(160.0, 24.0)), ("CornerRadius", n(12.0)), ("FillTransparency", n(0.75))]);
            for (p, v) in [("SliceMin", at(32.0, 40.0)), ("SliceMax", at(160.0, 56.0))] {
                b.0.set_property(&a, p, Some(v)).expect("artboard");
            }
            b.state("Pulsado", &[(&face, "Color", c(0x2d8a45)), (&face, "Color2", c(0x1f6633))]);
            b.out(&a, "Normal", 192.0, "");
            b.out(&a, "Pulsado", 192.0, "Pulsado");
        }
        "atlas" => {
            let moneda = b.board("Moneda", 128.0, 128.0);
            b.add(Some(&moneda), "Ellipse", "Moneda", &[("Position", at(10.0, 10.0)), ("Size", at(108.0, 108.0)), ("Fill", e("GfxFill", "Radial")), ("Color", c(0xffe28a)), ("Color2", c(0xe09a16)), ("Thickness", n(7.0)), ("StrokeColor", c(0x8a5606))]);
            b.star(&moneda, 36.0, 34.0, 56.0, 0xfff3c4);
            let vida = b.board("Vida", 128.0, 128.0);
            b.add(
                Some(&vida),
                "Path",
                "Corazón",
                &[("Position", at(12.0, 16.0)), ("Size", at(104.0, 96.0)), ("Natural", at(52.0, 48.0)), ("D", s("M26 48 C8 34 0 25 0 14 C0 6 6 0 14 0 C19 0 23.500 2.500 26 7 C28.500 2.500 33 0 38 0 C46 0 52 6 52 14 C52 25 44 34 26 48 Z")), ("Fill", e("GfxFill", "Linear")), ("Color", c(0xff6b7d)), ("Color2", c(0xc21f3a)), ("Thickness", n(6.0)), ("StrokeColor", c(0x5c0a1b))],
            );
            let gema = b.board("Gema", 128.0, 128.0);
            b.add(Some(&gema), "Polygon", "Gema", &[("Position", at(14.0, 10.0)), ("Size", at(100.0, 108.0)), ("Sides", n(6.0)), ("Fill", e("GfxFill", "Linear")), ("Color", c(0x8ef0ff)), ("Color2", c(0x1d7fd1)), ("Thickness", n(6.0)), ("StrokeColor", c(0x0c3d6b))]);
            let estrella = b.board("Estrella", 128.0, 128.0);
            b.star(&estrella, 10.0, 12.0, 108.0, 0xffd34d);
            let atlas = b.add(None, "Atlas", "Iconos", &[("MaxSize", n(512.0)), ("Padding", n(2.0))]);
            for id in [moneda, vida, gema, estrella] {
                let item = crate::ops::atlas_item(&b.0.nodes[&id]);
                b.0.insert(item, Some(atlas.clone()), None).expect("preset tree");
            }
        }
        "thumbnail" => {
            let a = b.board("Miniatura", 1920.0, 1080.0);
            b.add(Some(&a), "Rectangle", "Cielo", &[("Size", at(1920.0, 1080.0)), ("Fill", e("GfxFill", "Linear")), ("Color", c(0x1b2a6b)), ("Color2", c(0xff8a4c))]);
            b.add(Some(&a), "Ellipse", "Sol", &[("Position", at(1180.0, 380.0)), ("Size", at(520.0, 520.0)), ("Fill", e("GfxFill", "Radial")), ("Color", c(0xfff0b8)), ("Color2", c(0xffc04d)), ("ShadowColor", c(0xffd98a)), ("ShadowTransparency", n(0.2)), ("ShadowOffset", at(0.0, 0.0)), ("ShadowBlur", n(120.0))]);
            b.add(Some(&a), "Path", "Montañas", &[("Position", at(0.0, 640.0)), ("Size", at(1920.0, 440.0)), ("Natural", at(192.0, 44.0)), ("D", s("M0 44 L0 26 L30 8 L52 22 L84 2 L118 24 L146 12 L192 30 L192 44 Z")), ("Color", c(0x141a3a))]);
            b.add(Some(&a), "Text", "Título", &[("Text", s("TU JUEGO")), ("TextSize", n(260.0)), ("Position", at(110.0, 180.0)), ("Thickness", n(22.0)), ("StrokeColor", c(0x141a3a)), ("ShadowTransparency", n(0.4)), ("ShadowOffset", at(0.0, 16.0)), ("ShadowBlur", n(24.0))]);
            b.out(&a, "PNG", 1920.0, "");
            b.add(Some(&a), "Output", "JPEG", &[("Width", n(1920.0)), ("Format", e("GfxFormat", "Jpeg"))]);
        }
        "decal" => {
            let a = b.board("Calcomanía", 1024.0, 1024.0);
            b.star(&a, 112.0, 112.0, 800.0, 0xffd34d);
            b.out(&a, "1024", 1024.0, "");
            b.out(&a, "512", 512.0, "");
        }
        "banner" => {
            let a = b.board("Banner", 1600.0, 400.0);
            b.add(Some(&a), "Rectangle", "Fondo", &[("Size", at(1600.0, 400.0)), ("Fill", e("GfxFill", "Linear")), ("GradientAngle", n(0.0)), ("Color", c(0x5a1fb8)), ("Color2", c(0xe0357a))]);
            b.star(&a, 1240.0, 60.0, 280.0, 0xffd34d);
            b.add(Some(&a), "Text", "Oferta", &[("Text", s("Pase de temporada")), ("TextSize", n(130.0)), ("Position", at(90.0, 100.0))]);
            b.out(&a, "PNG", 1600.0, "");
        }
        _ => {
            let a = b.board("Mesa 1", 512.0, 512.0);
            b.out(&a, "512", 512.0, "");
        }
    }
    Some(b.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::tests::draw;

    #[test]
    fn presets_are_valid_and_draw_something() {
        for p in PRESETS {
            let d = build(p.id, ProjectId::new()).unwrap();
            d.check_integrity().unwrap();
            // Fonts depend on the computer.
            let bad: Vec<_> = crate::schema::check(&d).into_iter().filter(|(_, m)| !m.contains("fuente")).collect();
            assert!(bad.is_empty(), "{}: {bad:?}", p.id);
            assert!(!crate::derive::outputs(&d).is_empty() || !crate::derive::atlases(&d).is_empty(), "{}", p.id);
            if p.id != "blank" {
                for a in d.roots.iter().filter(|r| d.nodes[*r].class == "Artboard") {
                    assert!(draw(&d, a, 64).pixels().any(|p| p.0[3] > 200), "{}", p.id);
                }
            }
        }
        assert!(build("nope", ProjectId::new()).is_none());
    }
}
