//! Typed Luau module for a component: setters for exposed properties, a
//! variant switch and the buttons' signals. `<Name>.gen.luau` is rewritten on
//! every export; `<Name>.luau` is created once and belongs to the user.

use creativity_core::{NodeId, Value, ValueKind};
use creativity_document::{write_atomic, Document};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::path::{Path, PathBuf};

pub struct Module {
    pub name: String,
    pub generated: String,
    pub manual: String,
    pub warnings: Vec<String>,
}

/// ASCII identifier in PascalCase.
pub fn ident(s: &str) -> String {
    let mut out = String::new();
    let mut up = true;
    for c in s.chars() {
        let c = match c {
            'á' | 'à' | 'ä' | 'â' => 'a',
            'é' | 'è' | 'ë' | 'ê' => 'e',
            'í' | 'ì' | 'ï' | 'î' => 'i',
            'ó' | 'ò' | 'ö' | 'ô' => 'o',
            'ú' | 'ù' | 'ü' | 'û' => 'u',
            'ñ' => 'n',
            'Á' => 'A',
            'É' => 'E',
            'Í' => 'I',
            'Ó' => 'O',
            'Ú' => 'U',
            'Ñ' => 'N',
            c => c,
        };
        if c.is_ascii_alphanumeric() || c == '_' {
            out.push(if up { c.to_ascii_uppercase() } else { c });
            up = false;
        } else {
            up = true;
        }
    }
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, 'C');
    }
    out
}

pub(crate) fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c if c.is_control() => {
                let _ = write!(out, "\\u{{{:x}}}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

pub(crate) fn literal(v: &Value) -> String {
    match v {
        Value::String(s) | Value::Content(s) => quote(s),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => b.to_string(),
        Value::Vector3(v) => format!("Vector3.new({}, {}, {})", v.x, v.y, v.z),
        Value::CFrame(c) => format!("CFrame.new({}, {}, {}, {}, {}, {}, {})", c.x, c.y, c.z, c.qx, c.qy, c.qz, c.qw),
        Value::Ref(_) => "nil".into(),
        Value::Color3(c) => {
            let [r, g, b] = c.to_rgb8();
            format!("Color3.fromRGB({r}, {g}, {b})")
        }
        Value::UDim(u) => format!("UDim.new({}, {})", u.scale, u.offset),
        Value::UDim2(u) => format!("UDim2.new({}, {}, {}, {})", u.x.scale, u.x.offset, u.y.scale, u.y.offset),
        Value::Vector2(v) => format!("Vector2.new({}, {})", v.x, v.y),
        Value::Rect(r) => format!("Rect.new({}, {}, {}, {})", r.min.x, r.min.y, r.max.x, r.max.y),
        Value::Enum { .. } => {
            // Names were validated as identifiers by the schema.
            let j = serde_json::to_value(v).unwrap_or_default();
            let part = |k: &str| j["value"][k].as_str().or(j[k].as_str()).unwrap_or_default().to_string();
            format!("Enum.{}.{}", part("enum"), part("item"))
        }
    }
}

fn luau_type(class: &str, property: &str) -> String {
    let spec = creativity_roblox::class_spec(class).and_then(|c| c.property(property));
    match spec.map(|p| (p.kind, p.enum_type)) {
        Some((ValueKind::Enum, Some(e))) => format!("Enum.{e}"),
        Some((ValueKind::Number, _)) => "number".into(),
        Some((ValueKind::Bool, _)) => "boolean".into(),
        Some((ValueKind::String | ValueKind::Content, _)) => "string".into(),
        Some((ValueKind::Color3, _)) => "Color3".into(),
        Some((ValueKind::UDim, _)) => "UDim".into(),
        Some((ValueKind::UDim2, _)) => "UDim2".into(),
        Some((ValueKind::Vector2, _)) => "Vector2".into(),
        Some((ValueKind::Rect, _)) => "Rect".into(),
        _ => "any".into(),
    }
}

pub fn generate(doc: &Document, main: &NodeId) -> Result<Module, String> {
    let root = doc.get(main).ok_or("el componente ya no existe")?;
    let comp = root.meta.component.as_ref().ok_or("no es un componente")?;
    let name = ident(&comp.name);
    let mut warnings = Vec::new();

    // Nodes the module touches, each with a field name.
    let mut fields: BTreeMap<NodeId, String> = BTreeMap::new();
    let mut lookups = String::new();
    let mut field = |id: &NodeId, warnings: &mut Vec<String>| -> Option<String> {
        if let Some(f) = fields.get(id) {
            return Some(f.clone());
        }
        let n = doc.get(id)?;
        if id == main {
            fields.insert(id.clone(), "root".into());
            return Some("root".into());
        }
        let mut path = Vec::new();
        let mut cur = id.clone();
        while &cur != main {
            let c = doc.get(&cur)?;
            let parent = c.parent.clone()?;
            if doc.children_of(Some(&parent)).iter().filter(|s| doc.nodes[*s].name == c.name).count() > 1 {
                warnings.push(format!("hay varios «{}» juntos: dales nombres distintos para que el código encuentre el correcto", c.name));
            }
            path.push(quote(&c.name));
            cur = parent;
        }
        path.reverse();
        let f = format!("n{}", fields.len() + 1);
        let _ = writeln!(lookups, "\tlocal {f} = find(root, {}) :: {}", path.join(", "), n.class);
        fields.insert(id.clone(), f.clone());
        Some(f)
    };

    let mut setters = String::new();
    for e in &comp.exposed {
        let Some(n) = doc.get(&e.node) else { continue };
        let Some(f) = field(&e.node, &mut warnings) else {
            continue;
        };
        let _ = writeln!(setters, "\nfunction {name}.set{}(self: {name}, value: {})\n\tself.{f}.{} = value\nend", ident(&e.name), luau_type(&n.class, &e.property), e.property);
    }

    let mut events = String::new();
    let mut used: Vec<String> = Vec::new();
    for id in doc.subtree(main) {
        let n = &doc.nodes[&id];
        if n.class.ends_with("Button") {
            let Some(f) = field(&id, &mut warnings) else {
                continue;
            };
            let base = format!("on{}Activated", ident(&n.name));
            let mut ev = base.clone();
            let mut i = 2;
            while used.contains(&ev) {
                ev = format!("{base}{i}");
                i += 1;
            }
            let _ = writeln!(events, "\t\t{ev} = {f}.Activated,");
            used.push(ev);
        }
    }

    // Variants: put back what any variant touches, then apply the chosen one.
    let mut touched: BTreeMap<(NodeId, String), Option<Value>> = BTreeMap::new();
    for o in comp.variants.iter().flat_map(|v| &v.overrides) {
        if let Some(n) = doc.get(&o.node) {
            touched.insert((o.node.clone(), o.property.clone()), n.get(&o.property).cloned());
        }
    }
    let mut base_fields = String::new();
    let mut variants = String::new();
    if !comp.variants.is_empty() {
        let mut reset = String::new();
        for ((id, p), v) in &touched {
            let Some(f) = field(id, &mut warnings) else {
                continue;
            };
            match v {
                Some(v) => {
                    let _ = writeln!(reset, "\tself.{f}.{p} = {}", literal(v));
                }
                None => {
                    let _ = writeln!(base_fields, "\t\tbase_{f}_{p} = {f}.{p},");
                    let _ = writeln!(reset, "\tself.{f}.{p} = self.base_{f}_{p}");
                }
            }
        }
        let names: Vec<String> = std::iter::once("Base".to_string()).chain(comp.variants.iter().map(|v| v.name.clone())).map(|n| quote(&n)).collect();
        let _ = write!(variants, "\nexport type Variant = {}\n\nfunction {name}.setVariant(self: {name}, variant: Variant)\n{reset}", names.join(" | "));
        for (i, v) in comp.variants.iter().enumerate() {
            let _ = writeln!(variants, "\t{} variant == {} then", if i == 0 { "if" } else { "elseif" }, quote(&v.name));
            for o in &v.overrides {
                if let Some(f) = field(&o.node, &mut warnings) {
                    let _ = writeln!(variants, "\t\tself.{f}.{} = {}", o.property, literal(&o.value));
                }
            }
        }
        variants.push_str("\tend\nend\n");
    }

    let refs: String = fields.values().filter(|f| *f != "root").map(|f| format!("\t\t{f} = {f},\n")).collect();
    let generated = format!(
        "--!strict\n-- Generado por Creativity. Se reescribe al exportar: tu código va en {name}.luau.\n\nlocal {name} = {{}}\n{name}.__index = {name}\n\n\
         local function find(root: Instance, ...: string): any\n\tlocal at: Instance = root\n\tfor _, name in {{ ... }} do\n\t\tat = at:WaitForChild(name)\n\tend\n\treturn at\nend\n\n\
         function {name}.new(root: {class})\n{lookups}\treturn setmetatable({{\n\t\troot = root,\n{refs}{events}{base_fields}\t}}, {name})\nend\n\n\
         export type {name} = typeof({name}.new(nil :: any))\n{setters}{variants}\nreturn {name}\n",
        class = root.class,
    );
    let manual = format!("--!strict\n-- Este archivo es tuyo: Creativity lo crea una vez y no lo vuelve a tocar.\n\nlocal {name} = require(script.Parent[\"{name}.gen\"])\n\nreturn {name}\n");
    warnings.sort();
    warnings.dedup();
    Ok(Module { name, generated, manual, warnings })
}

/// Write the module to `dir`. Returns the written paths and the warnings.
pub fn write_module(doc: &Document, main: &NodeId, dir: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let m = generate(doc, main)?;
    let gen = dir.join(format!("{}.gen.luau", m.name));
    write_atomic(&gen, m.generated.as_bytes()).map_err(|e| e.to_string())?;
    let mut out = vec![gen];
    let manual = dir.join(format!("{}.luau", m.name));
    if !manual.exists() {
        write_atomic(&manual, m.manual.as_bytes()).map_err(|e| e.to_string())?;
        out.push(manual);
    }
    Ok((out, m.warnings))
}

/// Every component of the document; two that map to one file name are refused.
pub fn write_all(doc: &Document, dir: &Path) -> Result<(Vec<PathBuf>, Vec<String>), String> {
    let comps = crate::ops::components(doc);
    if comps.is_empty() {
        return Err("no hay componentes: selecciona un objeto y usa «Crear componente»".into());
    }
    let mut names = BTreeMap::new();
    for (_, c) in &comps {
        if let Some(other) = names.insert(ident(&c.name).to_lowercase(), &c.name) {
            return Err(format!("«{other}» y «{}» generan el mismo archivo; cambia un nombre", c.name));
        }
    }
    let (mut files, mut warnings) = (Vec::new(), Vec::new());
    for (id, _) in comps {
        let (f, w) = write_module(doc, id, dir)?;
        files.extend(f);
        warnings.extend(w);
    }
    Ok((files, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{Color3, ProjectId};
    use creativity_document::{Component, Exposed, Node, Override, Variant};

    fn sample() -> (Document, NodeId) {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        d.insert(Node::new("ScreenGui", "G").with_id("g"), None, None).unwrap();
        let ov = |node: &str, p: &str, v| Override { node: NodeId::from_raw(node), property: p.into(), value: v };
        let mut m = Node::new("Frame", "Card").with_id("m");
        m.meta.component = Some(Component {
            name: "tarjeta de misión".into(),
            exposed: vec![Exposed { name: "Título".into(), node: NodeId::from_raw("l"), property: "Text".into() }],
            variants: vec![Variant { name: "Peligro \"1\"".into(), overrides: vec![ov("l", "TextColor3", Value::Color3(Color3::rgb8(255, 0, 0))), ov("m", "ZIndex", Value::Number(2.0))] }],
        });
        d.insert(m, Some(NodeId::from_raw("g")), None).unwrap();
        d.insert(Node::new("TextLabel", "Title").with_id("l").prop("TextColor3", Value::Color3(Color3::rgb8(1, 2, 3))), Some(NodeId::from_raw("m")), None).unwrap();
        d.insert(Node::new("TextButton", "Comprar").with_id("b"), Some(NodeId::from_raw("m")), None).unwrap();
        (d, NodeId::from_raw("m"))
    }

    #[test]
    fn module_runs_in_luau() {
        let (d, m) = sample();
        let m = generate(&d, &m).unwrap();
        assert_eq!(m.name, "TarjetaDeMision");
        let lua = mlua::Lua::new();
        let card: mlua::Table = lua.load(&m.generated).eval().unwrap_or_else(|e| panic!("{e}\n{}", m.generated));
        lua.globals().set("Card", card).unwrap();
        let script = r#"
            Color3 = { fromRGB = function(r, g, b) return r .. "," .. g .. "," .. b end }
            local kids = { Title = { Text = "", TextColor3 = "x" }, Comprar = { Activated = "signal" } }
            local root = { ZIndex = 7, WaitForChild = function(_, n) return kids[n] end }
            local c = Card.new(root)
            c:setTitulo("Hola")
            assert(kids.Title.Text == "Hola")
            assert(c.onComprarActivated == "signal")
            c:setVariant('Peligro "1"')
            assert(kids.Title.TextColor3 == "255,0,0" and root.ZIndex == 2)
            c:setVariant("Base")
            assert(kids.Title.TextColor3 == "1,2,3" and root.ZIndex == 7)
        "#;
        lua.load(script).exec().unwrap_or_else(|e| panic!("{e}\n{}", m.generated));
        assert!(lua.load(&m.manual).into_function().is_ok());
    }

    #[test]
    fn enum_literals_and_ambiguous_names() {
        assert_eq!(literal(&Value::enum_item("Font", "GothamBold")), "Enum.Font.GothamBold");
        let (mut d, m) = sample();
        d.insert(Node::new("Frame", "Comprar"), Some(m.clone()), None).unwrap();
        assert_eq!(generate(&d, &m).unwrap().warnings.len(), 1);
    }

    #[test]
    fn export_never_overwrites_the_users_file() {
        let dir = std::env::temp_dir().join(NodeId::new().to_string());
        let (d, m) = sample();
        assert_eq!(write_module(&d, &m, &dir).unwrap().0.len(), 2);
        let mine = dir.join("TarjetaDeMision.luau");
        std::fs::write(&mine, "mío").unwrap();
        assert_eq!(write_module(&d, &m, &dir).unwrap().0.len(), 1);
        assert_eq!(std::fs::read_to_string(&mine).unwrap(), "mío");
        std::fs::remove_dir_all(dir).ok();
    }
}
