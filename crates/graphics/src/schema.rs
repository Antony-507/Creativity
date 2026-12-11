//! Layer classes and their properties. The document is the same typed tree
//! the UI uses, so history, journal, Explorer and MCP work unchanged.

use creativity_core::{CFrame, Color3, NodeId, Value, ValueKind, Vector2, Vector3};
use creativity_document::{Document, Node};

#[derive(Clone, Copy, Debug)]
pub enum Def {
    N(f64),
    B(bool),
    S(&'static str),
    C(u8, u8, u8),
    V(f32, f32),
    E(&'static str),
    V3(f32, f32, f32),
    /// Identity CFrame.
    Cf,
    /// No node.
    R,
}

#[derive(Clone, Copy, Debug)]
pub struct Prop {
    pub name: &'static str,
    pub label: &'static str,
    pub group: &'static str,
    pub default: Def,
    /// Enum type and items.
    pub items: Option<(&'static str, &'static [&'static str])>,
    /// Numeric range.
    pub range: Option<(f64, f64)>,
}

impl Prop {
    pub fn kind(&self) -> ValueKind {
        self.value().kind()
    }
    pub fn value(&self) -> Value {
        match self.default {
            Def::N(n) => Value::Number(n),
            Def::B(b) => Value::Bool(b),
            Def::S(s) => Value::String(s.into()),
            Def::C(r, g, b) => Value::Color3(Color3::rgb8(r, g, b)),
            Def::V(x, y) => Value::Vector2(Vector2 { x, y }),
            Def::V3(x, y, z) => Value::Vector3(Vector3 { x, y, z }),
            Def::Cf => Value::CFrame(CFrame::default()),
            Def::R => Value::Ref(NodeId::from_raw("")),
            Def::E(i) => Value::enum_item(self.items.map(|(e, _)| e).unwrap_or(""), i),
        }
    }
}

pub(crate) const fn p(name: &'static str, label: &'static str, group: &'static str, default: Def) -> Prop {
    Prop { name, label, group, default, items: None, range: None }
}
pub(crate) const fn r(name: &'static str, label: &'static str, group: &'static str, default: f64, lo: f64, hi: f64) -> Prop {
    Prop { name, label, group, default: Def::N(default), items: None, range: Some((lo, hi)) }
}
pub(crate) const fn e(name: &'static str, label: &'static str, group: &'static str, default: &'static str, ty: &'static str, items: &'static [&'static str]) -> Prop {
    Prop { name, label, group, default: Def::E(default), items: Some((ty, items)), range: None }
}

pub const FILLS: &[&str] = &["None", "Solid", "Linear", "Radial"];
pub const BLENDS: &[&str] = &["Normal", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "ColorDodge", "ColorBurn", "HardLight", "SoftLight", "Difference", "Add"];
pub const OPS: &[&str] = &["Union", "Subtract", "Intersect", "Exclude"];
pub const FORMATS: &[&str] = &["Png", "Jpeg", "Svg", "Eps"];
pub const BLUR_KINDS: &[&str] = &["Gaussian", "Motion", "Zoom", "Spin"];
pub const DISTORTS: &[&str] = &["None", "Twirl", "Bulge", "Ripple", "Wave"];
pub const AREAS: &[&str] = &["All", "Linear", "Radial"];

/// The photo development controls of images and adjustment layers.
pub const DEVELOP: &[&str] = &["Exposure", "Temperature", "Tint", "Highlights", "Shadows", "Vibrance", "LevelBlack", "LevelWhite", "Gamma", "Vignette", "CurveShadows", "CurveDarks", "CurveLights", "CurveHighlights", "MixRedHue", "MixOrangeHue", "MixYellowHue", "MixGreenHue", "MixAquaHue", "MixBlueHue", "MixPurpleHue", "MixMagentaHue", "MixRedSat", "MixOrangeSat", "MixYellowSat", "MixGreenSat", "MixAquaSat", "MixBlueSat", "MixPurpleSat", "MixMagentaSat", "MixRedLum", "MixOrangeLum", "MixYellowLum", "MixGreenLum", "MixAquaLum", "MixBlueLum", "MixPurpleLum", "MixMagentaLum", "Lut", "LutAmount"];

/// The colour mixer's bands, in order.
pub const MIX_BANDS: [&str; 8] = ["Red", "Orange", "Yellow", "Green", "Aqua", "Blue", "Purple", "Magenta"];

/// A vector output format (a file, not pixels an image can show).
pub fn is_vector(format: &str) -> bool {
    matches!(format, "Svg" | "Eps")
}

const T: &str = "Posición";
const A: &str = "Apariencia";
const F: &str = "Relleno";
const S: &str = "Contorno";
const X: &str = "Efectos";
const D: &str = "Datos";

const LAYER: &[Prop] = &[
    p("Position", "Posición", T, Def::V(0.0, 0.0)),
    p("Rotation", "Giro", T, Def::N(0.0)),
    r("Transparency", "Transparencia", A, 0.0, 0.0, 1.0),
    p("Visible", "Visible", A, Def::B(true)),
    e("Blend", "Fusión", A, "Normal", "GfxBlend", BLENDS),
    p("Mask", "Máscara de las capas de encima", A, Def::B(false)),
    p("ShadowColor", "Color de sombra", X, Def::C(0, 0, 0)),
    r("ShadowTransparency", "Transparencia de sombra", X, 1.0, 0.0, 1.0),
    p("ShadowOffset", "Desplazamiento de sombra", X, Def::V(0.0, 6.0)),
    r("ShadowBlur", "Desenfoque de sombra", X, 8.0, 0.0, 200.0),
    r("Blur", "Desenfoque", X, 0.0, 0.0, 200.0),
    e("BlurKind", "Tipo de desenfoque", X, "Gaussian", "GfxBlurKind", BLUR_KINDS),
    p("BlurAngle", "Dirección del desenfoque", X, Def::N(0.0)),
    r("Glow", "Resplandor", X, 0.0, 0.0, 4.0),
    r("GlowRadius", "Radio del resplandor", X, 20.0, 0.0, 400.0),
    r("GlowThreshold", "Umbral del resplandor", X, 0.5, 0.0, 1.0),
    p("GlowColor", "Color del resplandor", X, Def::C(255, 255, 255)),
    e("Distort", "Distorsión", X, "None", "GfxDistort", DISTORTS),
    r("DistortAmount", "Intensidad de la distorsión", X, 0.5, -1.0, 1.0),
    r("DistortSize", "Tamaño de la onda", X, 40.0, 1.0, 4000.0),
    p("EffectCenter", "Desplazamiento del centro", X, Def::V(0.0, 0.0)),
];
/// Where an adjustment layer acts; its layers inside also mask it.
const AREA: &[Prop] = &[
    e("Area", "Zona", "Zona", "All", "GfxArea", AREAS),
    p("AreaFrom", "Inicio o centro", "Zona", Def::V(0.0, 0.0)),
    p("AreaTo", "Fin o borde", "Zona", Def::V(0.0, 200.0)),
    r("AreaFeather", "Suavizado", "Zona", 0.5, 0.0, 1.0),
    p("AreaInvert", "Invertir la zona", "Zona", Def::B(false)),
];
const SIZED: &[Prop] = &[p("Size", "Tamaño", T, Def::V(100.0, 100.0))];
const PAINTED: &[Prop] = &[
    e("Fill", "Tipo", F, "Solid", "GfxFill", FILLS),
    p("Color", "Color", F, Def::C(255, 255, 255)),
    r("FillTransparency", "Transparencia", F, 0.0, 0.0, 1.0),
    p("Color2", "Color final", F, Def::C(40, 120, 255)),
    r("FillTransparency2", "Transparencia final", F, 0.0, 0.0, 1.0),
    p("GradientAngle", "Ángulo del degradado", F, Def::N(90.0)),
    r("Thickness", "Grosor", S, 0.0, 0.0, 1000.0),
    p("StrokeColor", "Color", S, Def::C(20, 24, 34)),
    r("StrokeTransparency", "Transparencia", S, 0.0, 0.0, 1.0),
    e("Join", "Esquinas", S, "Round", "GfxJoin", &["Round", "Miter", "Bevel"]),
];
const SCALED: &[Prop] = &[p("Scale", "Escala", T, Def::V(1.0, 1.0))];
const RECT: &[Prop] = &[r("CornerRadius", "Radio de esquina", D, 0.0, 0.0, 4096.0)];
const POLYGON: &[Prop] = &[r("Sides", "Lados", D, 5.0, 3.0, 64.0), r("Inner", "Profundidad de estrella", D, 1.0, 0.05, 1.0)];
const PATH: &[Prop] = &[p("D", "Trazado", D, Def::S("")), p("Natural", "Tamaño del trazado", D, Def::V(100.0, 100.0)), p("EvenOdd", "Huecos alternos", D, Def::B(false))];
const TEXT: &[Prop] = &[
    p("Text", "Texto", D, Def::S("Texto")),
    e("Font", "Fuente", D, "SegoeUIBold", "GfxFont", crate::text::FONT_NAMES),
    r("TextSize", "Tamaño", D, 48.0, 1.0, 2000.0),
    p("Spacing", "Espaciado", D, Def::N(0.0)),
    e("Align", "Alineación", D, "Left", "GfxAlign", &["Left", "Center", "Right"]),
    p("Curve", "Curva que sigue", D, Def::S("")),
];
const IMAGE: &[Prop] = &[p("CropMin", "Recorte inicial", D, Def::V(0.0, 0.0)), p("CropMax", "Recorte final", D, Def::V(1.0, 1.0))];
const ADJUST: &[Prop] = &[
    r("Brightness", "Brillo", "Ajustes", 0.0, -1.0, 1.0),
    r("Contrast", "Contraste", "Ajustes", 0.0, -1.0, 1.0),
    r("Saturation", "Saturación", "Ajustes", 0.0, -1.0, 1.0),
    r("Hue", "Tono", "Ajustes", 0.0, -180.0, 180.0),
    r("Exposure", "Exposición", "Revelado", 0.0, -4.0, 4.0),
    r("Temperature", "Temperatura", "Revelado", 0.0, -1.0, 1.0),
    r("Tint", "Matiz", "Revelado", 0.0, -1.0, 1.0),
    r("Highlights", "Altas luces", "Revelado", 0.0, -1.0, 1.0),
    r("Shadows", "Sombras", "Revelado", 0.0, -1.0, 1.0),
    r("Vibrance", "Intensidad", "Revelado", 0.0, -1.0, 1.0),
    r("LevelBlack", "Punto negro", "Revelado", 0.0, 0.0, 1.0),
    r("LevelWhite", "Punto blanco", "Revelado", 1.0, 0.0, 1.0),
    r("Gamma", "Gamma", "Revelado", 1.0, 0.1, 5.0),
    r("Vignette", "Viñeta", "Revelado", 0.0, -1.0, 1.0),
    r("CurveShadows", "Sombras", "Curva", 0.0, -100.0, 100.0),
    r("CurveDarks", "Oscuros", "Curva", 0.0, -100.0, 100.0),
    r("CurveLights", "Claros", "Curva", 0.0, -100.0, 100.0),
    r("CurveHighlights", "Luces", "Curva", 0.0, -100.0, 100.0),
    r("MixRedHue", "Rojo: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixOrangeHue", "Naranja: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixYellowHue", "Amarillo: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixGreenHue", "Verde: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixAquaHue", "Aguamarina: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixBlueHue", "Azul: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixPurpleHue", "Morado: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixMagentaHue", "Magenta: tono", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixRedSat", "Rojo: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixOrangeSat", "Naranja: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixYellowSat", "Amarillo: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixGreenSat", "Verde: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixAquaSat", "Aguamarina: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixBlueSat", "Azul: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixPurpleSat", "Morado: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixMagentaSat", "Magenta: saturación", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixRedLum", "Rojo: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixOrangeLum", "Naranja: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixYellowLum", "Amarillo: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixGreenLum", "Verde: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixAquaLum", "Aguamarina: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixBlueLum", "Azul: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixPurpleLum", "Morado: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    r("MixMagentaLum", "Magenta: luminancia", "Color por tonos", 0.0, -100.0, 100.0),
    p("Lut", "Archivo LUT", "LUT", Def::S("")),
    r("LutAmount", "Cantidad", "LUT", 1.0, 0.0, 1.0),
];
const BOOLEAN: &[Prop] = &[e("Op", "Operación", D, "Union", "GfxOp", OPS)];
const STROKE: &[Prop] = &[
    p("D", "Trazado", D, Def::S("")),
    r("Width", "Grosor", D, 16.0, 0.1, 2000.0),
    p("Color", "Color", D, Def::C(255, 255, 255)),
    r("Transparency", "Transparencia", D, 0.0, 0.0, 1.0),
    r("Hardness", "Dureza", D, 1.0, 0.0, 1.0),
    p("Erase", "Borra", D, Def::B(false)),
    p("Filled", "Rellena", D, Def::B(false)),
    p("Clip", "Selección", D, Def::S("")),
];
const ARTBOARD: &[Prop] = &[
    p("Position", "Posición", T, Def::V(0.0, 0.0)),
    p("Size", "Tamaño", T, Def::V(512.0, 512.0)),
    p("Background", "Fondo", A, Def::C(255, 255, 255)),
    r("BackgroundTransparency", "Transparencia del fondo", A, 1.0, 0.0, 1.0),
    p("SliceMin", "Corte superior izquierdo", "Nueve segmentos", Def::V(0.0, 0.0)),
    p("SliceMax", "Corte inferior derecho", "Nueve segmentos", Def::V(0.0, 0.0)),
];
const OUTPUT: &[Prop] = &[
    e("Format", "Formato", "Salida", "Png", "GfxFormat", FORMATS),
    r("Width", "Ancho en píxeles", "Salida", 512.0, 1.0, 4096.0),
    p("State", "Estado", "Salida", Def::S("")),
    r("Quality", "Calidad JPEG", "Salida", 90.0, 1.0, 100.0),
];
const ATLAS: &[Prop] = &[r("MaxSize", "Ancho máximo", "Atlas", 1024.0, 16.0, 4096.0), r("Padding", "Separación", "Atlas", 2.0, 0.0, 64.0)];
const ATLAS_ITEM: &[Prop] = &[p("Artboard", "Mesa de trabajo", "Atlas", Def::S("")), r("Width", "Ancho en píxeles", "Atlas", 128.0, 1.0, 4096.0), p("State", "Estado", "Atlas", Def::S(""))];

pub struct Class {
    pub name: &'static str,
    pub label: &'static str,
    pub groups: &'static [&'static [Prop]],
}

pub static CLASSES: &[Class] = &[
    Class { name: "Artboard", label: "Mesa de trabajo", groups: &[ARTBOARD] },
    Class { name: "Rectangle", label: "Rectángulo", groups: &[LAYER, SIZED, RECT, PAINTED] },
    Class { name: "Ellipse", label: "Elipse", groups: &[LAYER, SIZED, PAINTED] },
    Class { name: "Polygon", label: "Polígono", groups: &[LAYER, SIZED, POLYGON, PAINTED] },
    Class { name: "Path", label: "Trazado", groups: &[LAYER, SIZED, PATH, PAINTED] },
    Class { name: "Text", label: "Texto", groups: &[LAYER, TEXT, PAINTED] },
    Class { name: "Image", label: "Imagen", groups: &[LAYER, SIZED, IMAGE, ADJUST] },
    Class { name: "Group", label: "Grupo", groups: &[LAYER, SCALED] },
    Class { name: "Boolean", label: "Booleana", groups: &[LAYER, SCALED, BOOLEAN, PAINTED] },
    Class { name: "Paint", label: "Pintura", groups: &[LAYER, SCALED] },
    Class { name: "Adjust", label: "Ajuste", groups: &[ADJUST, AREA, &[LAYER[3]]] },
    Class { name: "Stroke", label: "Pincelada", groups: &[STROKE] },
    Class { name: "Output", label: "Salida", groups: &[OUTPUT] },
    Class { name: "Atlas", label: "Atlas", groups: &[ATLAS] },
    Class { name: "AtlasItem", label: "Imagen del atlas", groups: &[ATLAS_ITEM] },
];

pub fn class(name: &str) -> Option<&'static Class> {
    CLASSES.iter().chain(crate::spatial::CLASSES).chain(crate::temporal::CLASSES).chain(crate::editorial::CLASSES).find(|c| c.name == name)
}

impl Class {
    pub fn props(&self) -> impl Iterator<Item = &'static Prop> {
        self.groups.iter().flat_map(|g| g.iter())
    }
    pub fn prop(&self, name: &str) -> Option<&'static Prop> {
        self.props().find(|p| p.name == name)
    }
}

/// Classes that draw something on an artboard.
pub fn is_layer(class: &str) -> bool {
    matches!(class, "Rectangle" | "Ellipse" | "Polygon" | "Path" | "Text" | "Image" | "Group" | "Boolean" | "Paint" | "Adjust")
}

/// Shapes with geometry: they can be combined, filled and stroked.
pub fn is_shape(class: &str) -> bool {
    matches!(class, "Rectangle" | "Ellipse" | "Polygon" | "Path" | "Text" | "Boolean")
}

pub fn can_hold(parent: Option<&str>, child: &str) -> bool {
    match parent {
        None => matches!(child, "Artboard" | "Atlas"),
        Some("Artboard") => is_layer(child) || child == "Output",
        Some("Group") => is_layer(child),
        // Layers inside an adjustment say where it acts.
        Some("Adjust") => is_layer(child) && child != "Adjust",
        Some("Boolean") => is_shape(child),
        Some("Paint") => child == "Stroke",
        Some("Atlas") => child == "AtlasItem",
        _ => false,
    }
}

pub fn check_property(class_name: &str, prop: &str, v: &Value) -> Result<(), String> {
    let c = class(class_name).ok_or_else(|| format!("la clase {class_name} no existe"))?;
    let p = c.prop(prop).ok_or_else(|| format!("{class_name} no tiene la propiedad {prop}"))?;
    if v.kind() != p.kind() {
        return Err(format!("{class_name}.{prop} espera {:?}", p.kind()));
    }
    let finite = match v {
        Value::Number(n) => n.is_finite(),
        Value::Vector2(v) => v.x.is_finite() && v.y.is_finite(),
        Value::Vector3(v) => v.to_array().iter().all(|n| n.is_finite()),
        Value::CFrame(c) => {
            let q = [c.qx, c.qy, c.qz, c.qw];
            [c.x, c.y, c.z].iter().all(|n| n.is_finite()) && (q.iter().map(|n| n * n).sum::<f32>() - 1.0).abs() < 1e-3
        }
        _ => true,
    };
    if !finite {
        return Err(format!("{class_name}.{prop} no es un número válido"));
    }
    if let (Value::Enum { item, .. }, Some((_, items))) = (v, p.items) {
        if !items.contains(&item.as_str()) {
            return Err(format!("{class_name}.{prop} no admite {item}"));
        }
    }
    if matches!(prop, "D" | "Curve" | "Clip") {
        crate::geom::parse(v.as_str().unwrap_or(""))?;
    }
    Ok(())
}

/// Problems that would make a layer or output not work, as (node, message).
pub fn check(doc: &Document) -> Vec<(creativity_core::NodeId, String)> {
    let mut out = Vec::new();
    for n in doc.nodes.values() {
        let parent = n.parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
        if !CLASSES.iter().any(|c| c.name == n.class) {
            out.push((n.id.clone(), format!("la clase {} no existe en un gráfico", n.class)));
            continue;
        }
        if !can_hold(parent, &n.class) {
            out.push((n.id.clone(), format!("{} no puede estar dentro de {}", n.class, parent.unwrap_or("la raíz"))));
        }
        for (k, v) in &n.properties {
            if let Err(e) = check_property(&n.class, k, v) {
                out.push((n.id.clone(), e));
            }
        }
        if n.class == "Image" && n.meta.local_image.is_none() {
            out.push((n.id.clone(), "no tiene imagen".into()));
        }
        if n.class == "Text" && !crate::text::available(&get(n, "Font")) {
            out.push((n.id.clone(), format!("la fuente {} no está en este equipo; se usa otra", get(n, "Font"))));
        }
        if n.class == "AtlasItem" && doc.get(&creativity_core::NodeId::from_raw(get(n, "Artboard"))).is_none_or(|a| a.class != "Artboard") {
            out.push((n.id.clone(), "apunta a una mesa de trabajo que ya no existe".into()));
        }
        let state = get(n, "State");
        if !state.is_empty() && !doc.design.scenarios.iter().any(|s| s.name == state) {
            out.push((n.id.clone(), format!("el estado «{state}» no existe")));
        }
    }
    out
}

/// Value of a property, or the class default.
pub fn value(n: &Node, prop: &str) -> Option<Value> {
    let spec = class(&n.class)?.prop(prop)?;
    Some(n.get(prop).filter(|v| v.kind() == spec.kind()).cloned().unwrap_or_else(|| spec.value()))
}

pub fn num(n: &Node, prop: &str) -> f64 {
    let v = value(n, prop).and_then(|v| v.as_f64()).unwrap_or(0.0);
    match class(&n.class).and_then(|c| c.prop(prop)).and_then(|p| p.range) {
        Some((lo, hi)) if v.is_finite() => v.clamp(lo, hi),
        _ if v.is_finite() => v,
        _ => 0.0,
    }
}

pub fn flag(n: &Node, prop: &str) -> bool {
    value(n, prop).and_then(|v| v.as_bool()).unwrap_or(false)
}

/// String value or enum item.
pub fn get(n: &Node, prop: &str) -> String {
    match value(n, prop) {
        Some(Value::String(s)) => s,
        Some(Value::Enum { item, .. }) => item,
        _ => String::new(),
    }
}

pub fn vec2(n: &Node, prop: &str) -> Vector2 {
    value(n, prop).and_then(|v| v.as_vector2()).filter(|v| v.x.is_finite() && v.y.is_finite()).unwrap_or(Vector2 { x: 0.0, y: 0.0 })
}

pub fn vec3(n: &Node, prop: &str) -> Vector3 {
    value(n, prop).and_then(|v| v.as_vector3()).filter(|v| v.to_array().iter().all(|n| n.is_finite())).unwrap_or_default()
}

pub fn cframe(n: &Node, prop: &str) -> CFrame {
    value(n, prop).filter(|v| check_property(&n.class, prop, v).is_ok()).and_then(|v| v.as_cframe()).unwrap_or_default()
}

pub fn color(n: &Node, prop: &str) -> Color3 {
    value(n, prop).and_then(|v| v.as_color3()).unwrap_or(Color3 { r: 1.0, g: 1.0, b: 1.0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_are_checked_against_the_class() {
        assert!(check_property("Rectangle", "CornerRadius", &Value::Number(4.0)).is_ok());
        assert!(check_property("Rectangle", "CornerRadius", &Value::Number(f64::NAN)).is_err());
        assert!(check_property("Rectangle", "Text", &Value::String("x".into())).is_err());
        assert!(check_property("Rectangle", "Fill", &Value::enum_item("GfxFill", "Rare")).is_err());
        assert!(check_property("Path", "D", &Value::String("M0 0 L1".into())).is_err());
        assert!(can_hold(Some("Boolean"), "Text") && !can_hold(Some("Boolean"), "Image") && !can_hold(None, "Text"));
        // Every class default passes its own check.
        for c in CLASSES {
            for p in c.props() {
                check_property(c.name, p.name, &p.value()).unwrap_or_else(|e| panic!("{e}"));
            }
        }
        assert_eq!(num(&Node::new("Polygon", "p").prop("Sides", Value::Number(1.0)), "Sides"), 3.0);
    }
}
