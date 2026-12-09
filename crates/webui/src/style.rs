//! Roblox GUI properties <-> CSS declarations. One function builds the
//! declarations of a node; export and import both use it, so an untouched
//! declaration never produces a change.

use crate::{Fidelity, Report};
use creativity_core::{Color3, NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::{Document, Node};

pub type Decls = Vec<(String, String)>;

pub const TEXT_CLASSES: &[&str] = &["TextLabel", "TextButton", "TextBox"];
pub const IMAGE_CLASSES: &[&str] = &["ImageLabel", "ImageButton"];
/// Children that become CSS of their parent instead of elements.
pub const MODIFIERS: &[&str] = &["UICorner", "UIStroke", "UIPadding", "UIListLayout", "UIGridLayout", "UIAspectRatioConstraint", "UIGradient"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layout {
    Free,
    List,
    Grid,
}

pub fn is_text(class: &str) -> bool {
    TEXT_CLASSES.contains(&class)
}
pub fn is_image(class: &str) -> bool {
    IMAGE_CLASSES.contains(&class)
}

/// Number without trailing zeros, at most 3 decimals.
pub fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

pub fn udim_css(u: UDim) -> String {
    let p = num(u.scale as f64 * 100.0);
    match (u.scale == 0.0, u.offset) {
        (true, o) => format!("{o}px"),
        (false, 0) => format!("{p}%"),
        (false, o) if o < 0 => format!("calc({p}% - {}px)", -o),
        (false, o) => format!("calc({p}% + {o}px)"),
    }
}

pub fn parse_udim(s: &str) -> Option<UDim> {
    let s = s.trim();
    if s == "0" {
        return Some(UDim { scale: 0.0, offset: 0 });
    }
    let body = s.strip_prefix("calc(").and_then(|r| r.strip_suffix(')')).unwrap_or(s);
    let (mut scale, mut offset, mut sign) = (0f64, 0f64, 1f64);
    for tok in body.split_whitespace() {
        match tok {
            "+" => sign = 1.0,
            "-" => sign = -1.0,
            t => {
                if let Some(v) = t.strip_suffix('%') {
                    scale += sign * v.parse::<f64>().ok()? / 100.0;
                } else if let Some(v) = t.strip_suffix("px") {
                    offset += sign * v.parse::<f64>().ok()?;
                } else if t == "0" {
                } else {
                    return None;
                }
            }
        }
    }
    Some(UDim { scale: scale as f32, offset: offset.round() as i32 })
}

pub fn color_css(c: Color3, alpha: f64) -> String {
    let [r, g, b] = c.to_rgb8();
    if (alpha - 1.0).abs() < 1e-6 {
        format!("rgb({r}, {g}, {b})")
    } else {
        format!("rgba({r}, {g}, {b}, {})", num(alpha.clamp(0.0, 1.0)))
    }
}

/// Color and alpha from `#rgb`, `#rrggbb`, `rgb()`, `rgba()` or a few names.
pub fn parse_color(s: &str) -> Option<(Color3, f64)> {
    let s = s.trim().to_ascii_lowercase();
    let named = |r, g, b| Some((Color3::rgb8(r, g, b), 1.0));
    match s.as_str() {
        "white" => return named(255, 255, 255),
        "black" => return named(0, 0, 0),
        "red" => return named(255, 0, 0),
        "green" => return named(0, 128, 0),
        "blue" => return named(0, 0, 255),
        "yellow" => return named(255, 255, 0),
        "gray" | "grey" => return named(128, 128, 128),
        "transparent" => return Some((Color3::rgb8(0, 0, 0), 0.0)),
        _ => {}
    }
    if let Some(h) = s.strip_prefix('#') {
        let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.into() };
        if h.len() != 6 && h.len() != 8 {
            return None;
        }
        let b = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        let a = if h.len() == 8 { b(6)? as f64 / 255.0 } else { 1.0 };
        return Some((Color3::rgb8(b(0)?, b(2)?, b(4)?), a));
    }
    let inner = s.strip_prefix("rgba(").or_else(|| s.strip_prefix("rgb("))?.strip_suffix(')')?;
    let parts: Vec<&str> = inner.split([',', ' ', '/']).filter(|p| !p.is_empty()).collect();
    if parts.len() < 3 {
        return None;
    }
    let ch = |p: &str| p.parse::<f64>().ok().map(|v| v.round().clamp(0.0, 255.0) as u8);
    let a = match parts.get(3) {
        Some(p) => match p.strip_suffix('%') {
            Some(v) => v.parse::<f64>().ok()? / 100.0,
            None => p.parse::<f64>().ok()?,
        },
        None => 1.0,
    };
    Some((Color3::rgb8(ch(parts[0])?, ch(parts[1])?, ch(parts[2])?), a))
}

pub fn px(v: f64) -> String {
    format!("{}px", num(v))
}
pub fn parse_px(s: &str) -> Option<f64> {
    let s = s.trim();
    s.strip_suffix("px").unwrap_or(s).trim().parse().ok()
}

pub fn enum_item<'a>(n: &'a Node, p: &str) -> Option<&'a str> {
    match n.get(p) {
        Some(Value::Enum { item, .. }) => Some(item),
        _ => None,
    }
}
pub fn number(n: &Node, p: &str) -> Option<f64> {
    n.get(p).and_then(Value::as_f64)
}

pub fn font_css(item: &str) -> (&'static str, bool) {
    let bold = item.contains("Bold") || item.contains("Black") || item.contains("Heavy");
    let fam = if item.starts_with("Gotham") || item.starts_with("Montserrat") {
        "Montserrat, sans-serif"
    } else if item.starts_with("SourceSans") {
        "\"Source Sans Pro\", sans-serif"
    } else if item.starts_with("Arial") {
        "Arial, sans-serif"
    } else if item == "Code" || item.starts_with("RobotoMono") {
        "monospace"
    } else if item.starts_with("Roboto") {
        "Roboto, sans-serif"
    } else if item == "Legacy" || item.starts_with("Fantasy") {
        "fantasy"
    } else {
        "sans-serif"
    };
    (fam, bold)
}

/// Font enum item for a CSS family list (first family wins).
pub fn font_from_css(family: &str, bold: bool) -> Option<&'static str> {
    let first = family.split(',').next()?.trim().trim_matches(['"', '\'']).to_ascii_lowercase();
    Some(match (first.as_str(), bold) {
        ("montserrat" | "gotham", false) => "GothamMedium",
        ("montserrat" | "gotham", true) => "GothamBold",
        ("source sans pro" | "sans-serif", false) => "SourceSans",
        ("source sans pro" | "sans-serif", true) => "SourceSansBold",
        ("arial", false) => "Arial",
        ("arial", true) => "ArialBold",
        ("monospace", _) => "Code",
        ("roboto", _) => "Roboto",
        ("fantasy", _) => "Fantasy",
        _ => return None,
    })
}

pub fn modifier<'a>(doc: &'a Document, id: &NodeId, class: &str) -> Option<&'a Node> {
    doc.get(id)?.children.iter().filter_map(|c| doc.get(c)).find(|c| c.class == class)
}

pub fn layout_of(doc: &Document, id: &NodeId) -> Layout {
    if modifier(doc, id, "UIGridLayout").is_some() {
        Layout::Grid
    } else if modifier(doc, id, "UIListLayout").is_some() {
        Layout::List
    } else {
        Layout::Free
    }
}

fn align(item: Option<&str>, default: &'static str) -> &'static str {
    match item {
        Some("Left" | "Top") => "flex-start",
        Some("Right" | "Bottom") => "flex-end",
        Some("Center") => "center",
        _ => default,
    }
}

pub fn align_item(css: &str, horizontal: bool) -> Option<&'static str> {
    Some(match (css.trim(), horizontal) {
        ("flex-start" | "start" | "left", true) => "Left",
        ("flex-start" | "start" | "top", false) => "Top",
        ("flex-end" | "end" | "right", true) => "Right",
        ("flex-end" | "end" | "bottom", false) => "Bottom",
        ("center", _) => "Center",
        _ => return None,
    })
}

/// CSS declarations of a node and, if `report` is given, the fidelity of
/// each of its properties (and of its modifiers').
pub fn node_decls(doc: &Document, id: &NodeId, mut report: Option<&mut Report>) -> Decls {
    use Fidelity::*;
    let Some(n) = doc.get(id) else { return Vec::new() };
    let mut d: Decls = Vec::new();
    let mut rep = |node: &Node, prop: &str, f: Fidelity, note: &str| {
        if let Some(r) = report.as_deref_mut() {
            r.add(node, prop, f, note);
        }
    };
    macro_rules! put {
        ($k:expr, $v:expr) => {
            d.push(($k.to_string(), $v.to_string()))
        };
    }
    let parent_layout = n.parent.as_ref().map(|p| layout_of(doc, p)).unwrap_or(Layout::Free);
    let own_layout = layout_of(doc, id);

    if n.class == "ScreenGui" {
        put!("position", "relative");
        put!("width", "100%");
        put!("height", "100%");
        put!("overflow", "hidden");
        if n.get("Enabled").and_then(Value::as_bool) == Some(false) {
            put!("display", "none");
        }
        if let Some(z) = number(n, "DisplayOrder") {
            put!("z-index", num(z));
        }
        for p in n.properties.keys() {
            match p.as_str() {
                "Enabled" | "DisplayOrder" => rep(n, p, Exact, ""),
                _ => rep(n, p, Lost, "solo existe en Roblox; se conserva en el documento"),
            }
        }
        return d;
    }

    put!("box-sizing", "border-box");
    // Lists and grids place their children themselves.
    if parent_layout == Layout::Free {
        put!("position", "absolute");
        let pos = n.get("Position").and_then(Value::as_udim2).unwrap_or(UDim2::new(0.0, 0, 0.0, 0));
        put!("left", udim_css(pos.x));
        put!("top", udim_css(pos.y));
    } else {
        put!("position", "relative");
        put!("flex-shrink", "0");
    }
    if parent_layout != Layout::Grid {
        if let Some(s) = n.get("Size").and_then(Value::as_udim2) {
            put!("width", udim_css(s.x));
            put!("height", udim_css(s.y));
        }
    }
    let anchor = n.get("AnchorPoint").and_then(Value::as_vector2).unwrap_or(Vector2 { x: 0.0, y: 0.0 });
    let rot = number(n, "Rotation").unwrap_or(0.0);
    let mut tf = Vec::new();
    if parent_layout == Layout::Free && (anchor.x != 0.0 || anchor.y != 0.0) {
        tf.push(format!("translate({}%, {}%)", num(-anchor.x as f64 * 100.0), num(-anchor.y as f64 * 100.0)));
    }
    if rot != 0.0 {
        tf.push(format!("rotate({}deg)", num(rot)));
    }
    if !tf.is_empty() {
        put!("transform", tf.join(" "));
    }
    let bg = n.get("BackgroundColor3").and_then(Value::as_color3);
    let bgt = number(n, "BackgroundTransparency");
    if bg.is_some() || bgt.is_some() {
        put!("background-color", color_css(bg.unwrap_or(Color3::rgb8(255, 255, 255)), 1.0 - bgt.unwrap_or(0.0)));
    }
    let visible = n.get("Visible").and_then(Value::as_bool) != Some(false);
    let text = is_text(&n.class);
    if !visible {
        put!("display", "none");
    } else if own_layout == Layout::Grid {
        put!("display", "grid");
    } else if own_layout == Layout::List || text {
        put!("display", "flex");
    }
    if let Some(z) = number(n, "ZIndex") {
        put!("z-index", num(z));
    }
    if let Some(o) = number(n, "LayoutOrder") {
        put!("order", num(o));
    }
    if n.get("ClipsDescendants").and_then(Value::as_bool) == Some(true) {
        put!("overflow", "hidden");
    }
    if text {
        let tc = n.get("TextColor3").and_then(Value::as_color3);
        let tt = number(n, "TextTransparency");
        if tc.is_some() || tt.is_some() {
            put!("color", color_css(tc.unwrap_or(Color3::rgb8(0, 0, 0)), 1.0 - tt.unwrap_or(0.0)));
        }
        if let Some(s) = number(n, "TextSize") {
            put!("font-size", px(s));
        }
        if let Some(f) = enum_item(n, "Font") {
            let (fam, bold) = font_css(f);
            put!("font-family", fam);
            if bold {
                put!("font-weight", "700");
            }
        }
        put!("justify-content", align(enum_item(n, "TextXAlignment"), "center"));
        put!("align-items", align(enum_item(n, "TextYAlignment"), "center"));
        let wrapped = n.get("TextWrapped").and_then(Value::as_bool) == Some(true);
        put!("white-space", if wrapped { "pre-wrap" } else { "pre" });
        let ta = match enum_item(n, "TextXAlignment") {
            Some("Left") => "left",
            Some("Right") => "right",
            _ => "center",
        };
        put!("text-align", ta);
    }
    if is_image(&n.class) {
        if let Some(src) = n.get("Image").and_then(Value::as_str) {
            put!("background-image", format!("url({})", serde_json::to_string(src).unwrap_or_default()));
        }
        let size = match enum_item(n, "ScaleType") {
            Some("Fit") => "contain",
            Some("Crop") => "cover",
            _ => "100% 100%",
        };
        put!("background-size", size);
        put!("background-position", "center");
        put!("background-repeat", "no-repeat");
        if let Some(t) = number(n, "ImageTransparency") {
            put!("opacity", num(1.0 - t));
        }
    }

    for p in n.properties.keys() {
        let (f, note) = match p.as_str() {
            "Position" if parent_layout != Layout::Free => (Exact, "la lista o rejilla decide la posición, igual que en Roblox"),
            "Size" if parent_layout == Layout::Grid => (Exact, "la rejilla decide el tamaño, igual que en Roblox"),
            "Position" | "Size" | "AnchorPoint" | "Rotation" | "ZIndex" | "LayoutOrder" | "Visible" | "ClipsDescendants" | "Text" | "TextColor3" | "TextTransparency" | "TextSize" | "TextXAlignment" | "TextYAlignment" | "TextWrapped" | "BackgroundColor3" | "BackgroundTransparency" => (Exact, ""),
            "Font" => (Approximate, "la fuente web es parecida, no idéntica"),
            "Image" => (Approximate, "el identificador de Roblox debe resolverse a una URL web"),
            "ImageTransparency" => (Approximate, "la opacidad web también afecta al fondo y a los hijos"),
            "ScaleType" if matches!(enum_item(n, "ScaleType"), Some("Tile" | "Slice")) => (Approximate, "mosaico y 9-slice se muestran estirados"),
            "ScaleType" => (Exact, ""),
            "TextScaled" => (Approximate, "el texto web no se ajusta solo a la caja"),
            "RichText" => (Approximate, "las etiquetas de texto enriquecido se muestran tal cual"),
            "AutoButtonColor" => (Lost, "sin cambio de color automático al pulsar"),
            "BorderSizePixel" => (Lost, "el borde clásico de Roblox no se exporta"),
            _ => (Lost, "sin equivalente web; se conserva en el documento"),
        };
        rep(n, p, f, note);
    }

    for c in n.children.iter().filter_map(|c| doc.get(c)) {
        match c.class.as_str() {
            "UICorner" => {
                let r = c.get("CornerRadius").and_then(Value::as_udim).unwrap_or(UDim { scale: 0.0, offset: 8 });
                put!("border-radius", udim_css(r));
                if r.scale == 0.0 {
                    rep(c, "CornerRadius", Exact, "");
                } else {
                    rep(c, "CornerRadius", Approximate, "en Roblox el porcentaje es del lado menor");
                }
            }
            "UIStroke" => {
                let col = c.get("Color").and_then(Value::as_color3).unwrap_or(Color3::rgb8(0, 0, 0));
                let t = number(c, "Thickness").unwrap_or(1.0);
                let a = 1.0 - number(c, "Transparency").unwrap_or(0.0);
                let on_text = text && enum_item(c, "ApplyStrokeMode") != Some("Border");
                if on_text {
                    put!("-webkit-text-stroke", format!("{} {}", px(t), color_css(col, a)));
                } else {
                    put!("outline", format!("{} solid {}", px(t), color_css(col, a)));
                }
                for p in c.properties.keys() {
                    if p == "Thickness" && on_text {
                        rep(c, p, Approximate, "el trazo web del texto va centrado, no por fuera");
                    } else {
                        rep(c, p, Exact, "");
                    }
                }
            }
            "UIPadding" => {
                for (p, k) in [("PaddingTop", "padding-top"), ("PaddingBottom", "padding-bottom"), ("PaddingLeft", "padding-left"), ("PaddingRight", "padding-right")] {
                    if let Some(u) = c.get(p).and_then(Value::as_udim) {
                        put!(k, udim_css(u));
                        if u.scale == 0.0 {
                            rep(c, p, Exact, "");
                        } else {
                            rep(c, p, Approximate, "en CSS el porcentaje vertical se calcula sobre el ancho");
                        }
                    }
                }
            }
            "UIListLayout" => {
                let vertical = enum_item(c, "FillDirection") != Some("Horizontal");
                put!("flex-direction", if vertical { "column" } else { "row" });
                if let Some(u) = c.get("Padding").and_then(Value::as_udim) {
                    put!("gap", udim_css(u));
                }
                let h = align(enum_item(c, "HorizontalAlignment"), "flex-start");
                let v = align(enum_item(c, "VerticalAlignment"), "flex-start");
                let (j, a) = if vertical { (v, h) } else { (h, v) };
                put!("justify-content", j);
                put!("align-items", a);
                for p in c.properties.keys() {
                    if p == "SortOrder" && enum_item(c, "SortOrder") == Some("Name") {
                        rep(c, p, Approximate, "se mantiene el orden del documento, no el alfabético");
                    } else {
                        rep(c, p, Exact, "");
                    }
                }
            }
            "UIGridLayout" => {
                let cell = c.get("CellSize").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(100, 100));
                let pad = c.get("CellPadding").and_then(Value::as_udim2).unwrap_or(UDim2::from_offset(5, 5));
                put!("grid-template-columns", format!("repeat(auto-fill, {})", udim_css(cell.x)));
                put!("grid-auto-rows", udim_css(cell.y));
                put!("gap", format!("{} {}", udim_css(pad.y), udim_css(pad.x)));
                let by_columns = enum_item(c, "FillDirection") == Some("Vertical");
                if by_columns {
                    put!("grid-auto-flow", "column");
                }
                for p in c.properties.keys() {
                    match p.as_str() {
                        "CellSize" | "CellPadding" if cell.y.scale != 0.0 || pad.y.scale != 0.0 => rep(c, p, Approximate, "las alturas en porcentaje dependen del contenedor"),
                        "FillDirection" if by_columns => rep(c, p, Approximate, "relleno por columnas aproximado"),
                        _ => rep(c, p, Exact, ""),
                    }
                }
            }
            "UIAspectRatioConstraint" => {
                if let Some(r) = number(c, "AspectRatio") {
                    put!("aspect-ratio", num(r));
                }
                for p in c.properties.keys() {
                    rep(c, p, Approximate, "CSS ajusta la altura; Roblox elige el eje según el modo");
                }
            }
            "UIGradient" => {
                rep(c, "(degradado)", Lost, "el esquema aún no guarda los colores del degradado");
            }
            _ => {}
        }
    }
    // Last value wins, as in CSS.
    let mut out: Decls = Vec::new();
    for (k, v) in d {
        out.retain(|(o, _)| *o != k);
        out.push((k, v));
    }
    out
}

/// Text to show inside the element.
pub fn node_text(n: &Node) -> Option<String> {
    is_text(&n.class).then(|| n.get("Text").and_then(Value::as_str).unwrap_or("").to_string())
}

/// Lower-case, single spaces, no spaces after commas or inside parentheses.
pub fn norm(v: &str) -> String {
    let s = v.split_whitespace().collect::<Vec<_>>().join(" ").to_ascii_lowercase();
    s.replace(", ", ",").replace("( ", "(").replace(" )", ")").replace('\'', "\"")
}

pub fn parse_decls(s: &str) -> Decls {
    let mut out = Vec::new();
    let push = |part: &str, out: &mut Decls| {
        if let Some((k, v)) = part.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().trim_end_matches("!important").trim();
            if !k.is_empty() {
                out.retain(|(o, _): &(String, String)| *o != k);
                out.push((k, v.to_string()));
            }
        }
    };
    let (mut depth, mut quote, mut start) = (0i32, None::<char>, 0usize);
    for (i, c) in s.char_indices() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => quote = Some(c),
            (None, '(') => depth += 1,
            (None, ')') => depth -= 1,
            (None, ';') if depth == 0 => {
                push(&s[start..i], &mut out);
                start = i + 1;
            }
            _ => {}
        }
    }
    push(&s[start..], &mut out);
    out
}

/// `background-image: url("x")` -> `x`.
pub fn parse_url(s: &str) -> Option<String> {
    let inner = s.trim().strip_prefix("url(")?.strip_suffix(')')?.trim();
    if inner.starts_with(['"', '\'']) {
        crate::markup::js_string(inner).map(|v| v.0)
    } else {
        Some(inner.to_string())
    }
}

/// CSS name to React style key and back.
pub fn camel(k: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for (i, c) in k.chars().enumerate() {
        if c == '-' {
            up = i > 0;
            continue;
        }
        if up || (i == 1 && k.starts_with('-')) {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}
pub fn kebab(k: &str) -> String {
    let mut out = String::new();
    for c in k.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else {
            out.push(c);
        }
    }
    out
}
