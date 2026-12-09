//! Built-in screens that can be inserted into a ScreenGui. Plain editable
//! nodes: nothing here is special once inserted.

use creativity_commands::Command;
use creativity_core::{Color3, NodeId, UDim, UDim2, Value, Vector2};
use creativity_document::Node;

pub struct Template {
    pub id: &'static str,
    pub name: &'static str,
    pub summary: &'static str,
    build: fn(&mut Builder),
}

pub static TEMPLATES: &[Template] = &[
    Template { id: "health", name: "Barra de vida", summary: "Fondo, relleno y texto", build: health },
    Template { id: "abilities", name: "Habilidades", summary: "Cuatro botones con enfriamiento y tecla", build: abilities },
    Template { id: "inventory", name: "Inventario", summary: "Cuadrícula de doce casillas con cantidad", build: inventory },
    Template { id: "shop", name: "Tienda", summary: "Tres productos con precio y botón de compra", build: shop },
    Template { id: "characters", name: "Selector de personaje", summary: "Tres tarjetas y botón de jugar", build: characters },
];

pub fn template(id: &str) -> Option<&'static Template> {
    TEMPLATES.iter().find(|t| t.id == id)
}

impl Template {
    /// Commands that insert it under `parent`, and the new root's id.
    pub fn insert(&self, parent: NodeId) -> (NodeId, Command) {
        let mut b = Builder { stack: vec![parent], out: vec![] };
        (self.build)(&mut b);
        let root = match &b.out[0] {
            Command::CreateNode { node, .. } => node.id.clone(),
            _ => unreachable!(),
        };
        (root, Command::Group { label: format!("Insertar {}", self.name), commands: b.out })
    }
}

struct Builder {
    stack: Vec<NodeId>,
    out: Vec<Command>,
}

impl Builder {
    fn add(&mut self, node: Node, kids: impl FnOnce(&mut Self)) {
        let id = node.id.clone();
        self.out.push(Command::CreateNode { node, parent: self.stack.last().cloned(), index: None });
        self.stack.push(id);
        kids(self);
        self.stack.pop();
    }
    fn leaf(&mut self, node: Node) {
        self.add(node, |_| {});
    }
    fn corner(&mut self, px: i32) {
        self.leaf(Node::new("UICorner", "Corner").prop("CornerRadius", Value::UDim(UDim { scale: 0.0, offset: px })));
    }
    fn stroke(&mut self, c: [u8; 3]) {
        self.leaf(Node::new("UIStroke", "Stroke").prop("Color", rgb(c)).prop("Thickness", Value::Number(1.5)).prop("ApplyStrokeMode", Value::enum_item("ApplyStrokeMode", "Border")));
    }
    fn padding(&mut self, px: i32) {
        let mut n = Node::new("UIPadding", "Padding");
        for p in ["PaddingTop", "PaddingBottom", "PaddingLeft", "PaddingRight"] {
            n = n.prop(p, Value::UDim(UDim { scale: 0.0, offset: px }));
        }
        self.leaf(n);
    }
    fn list(&mut self, horizontal: bool, gap: i32) {
        self.leaf(
            Node::new("UIListLayout", "List")
                .prop("FillDirection", Value::enum_item("FillDirection", if horizontal { "Horizontal" } else { "Vertical" }))
                .prop("SortOrder", Value::enum_item("SortOrder", "LayoutOrder"))
                .prop("Padding", Value::UDim(UDim { scale: 0.0, offset: gap }))
                .prop("HorizontalAlignment", Value::enum_item("HorizontalAlignment", "Center")),
        );
    }
}

const PANEL: [u8; 3] = [24, 26, 34];
const CELL: [u8; 3] = [42, 46, 60];
const LINE: [u8; 3] = [92, 98, 120];
const GREEN: [u8; 3] = [24, 122, 72];
const WHITE: [u8; 3] = [255, 255, 255];

fn rgb([r, g, b]: [u8; 3]) -> Value {
    Value::Color3(Color3::rgb8(r, g, b))
}
fn u2(xs: f32, xo: i32, ys: f32, yo: i32) -> Value {
    Value::UDim2(UDim2::new(xs, xo, ys, yo))
}
fn n(v: f64) -> Value {
    Value::Number(v)
}

fn frame(name: &str, size: Value, color: [u8; 3]) -> Node {
    Node::new("Frame", name).prop("Size", size).prop("BackgroundColor3", rgb(color)).prop("BorderSizePixel", n(0.0))
}
fn clear(name: &str, size: Value) -> Node {
    frame(name, size, PANEL).prop("BackgroundTransparency", n(1.0))
}
fn place(node: Node, pos: Value, ax: f32, ay: f32) -> Node {
    node.prop("Position", pos).prop("AnchorPoint", Value::Vector2(Vector2 { x: ax, y: ay }))
}
fn text(class: &str, name: &str, t: &str, size: Value, px: f64) -> Node {
    Node::new(class, name)
        .prop("Size", size)
        .prop("Text", Value::String(t.into()))
        .prop("TextColor3", rgb(WHITE))
        .prop("TextSize", n(px))
        .prop("Font", Value::enum_item("Font", "GothamBold"))
        .prop("BorderSizePixel", n(0.0))
        .prop("BackgroundTransparency", n(1.0))
}
fn label(name: &str, t: &str, size: Value, px: f64) -> Node {
    text("TextLabel", name, t, size, px)
}
fn button(name: &str, t: &str, size: Value, color: [u8; 3]) -> Node {
    text("TextButton", name, t, size, 16.0).prop("BackgroundTransparency", n(0.0)).prop("BackgroundColor3", rgb(color))
}
fn order(node: Node, i: usize) -> Node {
    node.prop("LayoutOrder", n(i as f64))
}

fn health(b: &mut Builder) {
    b.add(place(frame("HealthBar", u2(0.0, 320, 0.0, 34), PANEL), u2(0.0, 24, 1.0, -24), 0.0, 1.0), |b| {
        b.corner(8);
        b.stroke(LINE);
        b.add(frame("Fill", u2(0.8, 0, 1.0, 0), [176, 40, 56]), |b| b.corner(8));
        b.leaf(label("Value", "80 / 100", u2(1.0, 0, 1.0, 0), 18.0).prop("ZIndex", n(2.0)));
    });
}

fn abilities(b: &mut Builder) {
    b.add(place(clear("Abilities", u2(0.0, 296, 0.0, 68)), u2(0.5, 0, 1.0, -24), 0.5, 1.0), |b| {
        b.list(true, 8);
        for (i, key) in ["Q", "E", "R", "F"].into_iter().enumerate() {
            b.add(order(button(&format!("Ability{key}"), "", u2(0.0, 68, 1.0, 0), CELL), i), |b| {
                b.corner(10);
                b.stroke(LINE);
                b.add(
                    place(frame("Cooldown", u2(1.0, 0, if i == 1 { 0.6 } else { 0.0 }, 0), [0, 0, 0]), u2(0.0, 0, 1.0, 0), 0.0, 1.0).prop("BackgroundTransparency", n(0.45)),
                    |b| b.corner(10),
                );
                b.leaf(label("Seconds", "3", u2(1.0, 0, 1.0, 0), 24.0).prop("Visible", Value::Bool(i == 1)).prop("ZIndex", n(2.0)));
                b.leaf(place(label("Key", key, u2(0.0, 20, 0.0, 18), 14.0), u2(0.0, 4, 1.0, -2), 0.0, 1.0).prop("ZIndex", n(2.0)));
            });
        }
    });
}

fn inventory(b: &mut Builder) {
    b.add(place(frame("Inventory", u2(0.0, 352, 0.0, 330), PANEL), u2(0.5, 0, 0.5, 0), 0.5, 0.5), |b| {
        b.corner(12);
        b.stroke(LINE);
        b.leaf(label("Title", "Inventario", u2(1.0, -32, 0.0, 44), 20.0).prop("Position", u2(0.0, 16, 0.0, 0)).prop("TextXAlignment", Value::enum_item("TextXAlignment", "Left")));
        b.add(clear("Slots", u2(1.0, -32, 1.0, -60)).prop("Position", u2(0.0, 16, 0.0, 48)), |b| {
            b.leaf(
                Node::new("UIGridLayout", "Grid")
                    .prop("CellSize", u2(0.0, 74, 0.0, 84))
                    .prop("CellPadding", u2(0.0, 8, 0.0, 8))
                    .prop("SortOrder", Value::enum_item("SortOrder", "LayoutOrder")),
            );
            for i in 0..12 {
                b.add(order(Node::new("ImageButton", &format!("Slot{:02}", i + 1)).prop("BackgroundColor3", rgb(CELL)).prop("BorderSizePixel", n(0.0)), i), |b| {
                    b.corner(8);
                    b.leaf(
                        place(label("Count", if i < 3 { "x1" } else { "" }, u2(0.0, 40, 0.0, 18), 14.0), u2(1.0, -6, 1.0, -4), 1.0, 1.0)
                            .prop("TextXAlignment", Value::enum_item("TextXAlignment", "Right")),
                    );
                });
            }
        });
    });
}

fn shop(b: &mut Builder) {
    b.add(place(frame("Shop", u2(0.0, 372, 0.0, 336), PANEL), u2(0.5, 0, 0.5, 0), 0.5, 0.5), |b| {
        b.corner(12);
        b.stroke(LINE);
        b.leaf(label("Title", "Tienda", u2(1.0, -80, 0.0, 48), 20.0).prop("Position", u2(0.0, 16, 0.0, 0)).prop("TextXAlignment", Value::enum_item("TextXAlignment", "Left")));
        b.leaf(place(button("Close", "X", u2(0.0, 44, 0.0, 44), PANEL), u2(1.0, -4, 0.0, 4), 1.0, 0.0));
        b.add(clear("Products", u2(1.0, -32, 1.0, -68)).prop("Position", u2(0.0, 16, 0.0, 52)), |b| {
            b.list(false, 8);
            for (i, (name, price)) in [("Espada", "120"), ("Escudo", "80"), ("Poción", "25")].into_iter().enumerate() {
                b.add(order(frame(&format!("Product{}", i + 1), u2(1.0, 0, 0.0, 80), CELL), i), |b| {
                    b.corner(8);
                    b.add(Node::new("ImageLabel", "Icon").prop("Position", u2(0.0, 10, 0.0, 10)).prop("Size", u2(0.0, 60, 0.0, 60)).prop("BackgroundColor3", rgb(LINE)).prop("BorderSizePixel", n(0.0)), |b| b.corner(6));
                    b.leaf(label("Name", name, u2(1.0, -200, 1.0, 0), 16.0).prop("Position", u2(0.0, 82, 0.0, 0)).prop("TextXAlignment", Value::enum_item("TextXAlignment", "Left")));
                    b.add(place(button("Buy", price, u2(0.0, 100, 0.0, 48), GREEN), u2(1.0, -10, 0.5, 0), 1.0, 0.5), |b| b.corner(8));
                });
            }
        });
    });
}

fn characters(b: &mut Builder) {
    b.add(place(clear("CharacterSelect", u2(0.0, 372, 0.0, 300)), u2(0.5, 0, 0.5, 0), 0.5, 0.5), |b| {
        b.add(clear("Cards", u2(1.0, 0, 1.0, -64)), |b| {
            b.list(true, 12);
            for (i, name) in ["Norte", "Brasa", "Marea"].into_iter().enumerate() {
                b.add(order(button(&format!("Card{}", i + 1), "", u2(0.0, 116, 1.0, 0), CELL), i), |b| {
                    b.corner(10);
                    b.stroke(if i == 0 { WHITE } else { LINE });
                    b.padding(8);
                    b.add(Node::new("ImageLabel", "Portrait").prop("Size", u2(1.0, 0, 1.0, -44)).prop("BackgroundColor3", rgb(LINE)).prop("BorderSizePixel", n(0.0)), |b| b.corner(8));
                    b.leaf(place(label("Name", name, u2(1.0, 0, 0.0, 36), 16.0), u2(0.0, 0, 1.0, 0), 0.0, 1.0));
                });
            }
        });
        b.add(place(button("Play", "Jugar", u2(0.0, 200, 0.0, 52), GREEN), u2(0.5, 0, 1.0, 0), 0.5, 1.0), |b| b.corner(10));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_document::Document;

    #[test]
    fn every_template_exports_whole_and_passes_the_rehearsal() {
        for t in TEMPLATES {
            let mut d = Document::new_ui(creativity_core::ProjectId::new(), "t");
            let g = Node::new("ScreenGui", "G");
            let gid = g.id.clone();
            d.insert(g, None, None).unwrap();
            let (root, cmd) = t.insert(gid);
            cmd.apply(&mut d).unwrap();
            assert!(d.contains(&root));
            let r = creativity_roblox::fidelity_report(&d);
            assert!(r.issues.is_empty(), "{}: {:?}", t.id, r.issues);
            let f = crate::rehearsal::rehearse(&d);
            assert!(f.is_empty(), "{}: {f:#?}", t.id);
        }
    }
}
