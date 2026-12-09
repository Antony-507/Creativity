//! Design operations. Each builds an ordinary [`Command`]; following the
//! main and the tokens happens in `creativity_commands::expand`.

use creativity_commands::{Command, PLACEMENT};
use creativity_core::{NodeId, Value};
use creativity_document::{Component, Design, Document, Exposed, Node, NodeMeta, Override, Scenario, Variant, BASE_MODE};
use std::collections::BTreeMap;

type R<T> = Result<T, String>;

fn group(label: impl Into<String>, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

fn node<'a>(doc: &'a Document, id: &NodeId) -> R<&'a Node> {
    doc.get(id).ok_or_else(|| "el objeto ya no existe".into())
}

fn set(id: &NodeId, property: &str, value: Option<Value>) -> Command {
    Command::SetProperty { id: id.clone(), property: property.into(), value }
}

fn set_meta(doc: &Document, id: &NodeId, f: impl FnOnce(&mut NodeMeta)) -> R<Command> {
    let mut meta = node(doc, id)?.meta.clone();
    f(&mut meta);
    Ok(Command::SetMeta { id: id.clone(), meta })
}

/// Copy a subtree with fresh ids. `edit` sees each copy and its original.
pub fn copy_subtree(doc: &Document, id: &NodeId, parent: Option<NodeId>, index: Option<usize>, mut edit: impl FnMut(&mut Node, &Node)) -> (NodeId, Vec<Command>) {
    let ids: BTreeMap<NodeId, NodeId> = doc.subtree(id).into_iter().map(|n| (n, NodeId::new())).collect();
    let cmds = doc
        .subtree(id)
        .iter()
        .map(|n| {
            let orig = &doc.nodes[n];
            let mut node = orig.clone();
            node.id = ids[n].clone();
            node.children.clear();
            node.meta.component = None;
            node.meta.origin = None;
            for v in node.properties.values_mut() {
                if let Value::Ref(t) = v {
                    if let Some(new) = ids.get(t) {
                        *t = new.clone();
                    }
                }
            }
            edit(&mut node, orig);
            let p = if n == id { parent.clone() } else { orig.parent.as_ref().map(|p| ids[p].clone()) };
            Command::CreateNode { node, parent: p, index: if n == id { index } else { None } }
        })
        .collect();
    (ids[id].clone(), cmds)
}

/// Duplicate next to the original. A copy of a whole instance stays linked; a
/// copy of part of one does not (two nodes would follow the same source).
pub fn duplicate(doc: &Document, id: &NodeId, parent: Option<NodeId>, index: Option<usize>) -> (NodeId, Vec<Command>) {
    let linked = instance_root(doc, id).as_ref() == Some(id);
    copy_subtree(doc, id, parent, index, |n, _| {
        if !linked {
            n.meta.source = None;
            n.meta.overrides.clear();
            n.meta.variant = None;
        }
    })
}

/// Hidden copy of a node carrying other values ("duplicar como variante").
/// A modifier is copied with the object it belongs to.
pub fn duplicate_with(doc: &Document, id: &NodeId, values: &[(String, Option<Value>)]) -> R<(NodeId, Command)> {
    if values.is_empty() {
        return Err("este conflicto no se puede duplicar: elige un lado".into());
    }
    let n = node(doc, id)?;
    let root = match &n.parent {
        Some(p) if !creativity_roblox::is_gui_object(&n.class) => p.clone(),
        _ => id.clone(),
    };
    let mut changed = None;
    let parent = node(doc, &root)?.parent.clone();
    let hide = if node(doc, &root)?.class == "ScreenGui" { "Enabled" } else { "Visible" };
    let (new, cmds) = copy_subtree(doc, &root, parent, None, |c, orig| {
        c.meta.source = None;
        c.meta.overrides.clear();
        c.meta.variant = None;
        if &orig.id == id {
            for (k, v) in values {
                match v {
                    Some(v) => c.properties.insert(k.clone(), v.clone()),
                    None => c.properties.remove(k),
                };
                c.meta.bindings.remove(k);
            }
            changed = Some(());
        }
        if orig.id == root {
            c.name = format!("{} (Studio)", orig.name);
            c.properties.insert(hide.into(), Value::Bool(false));
        }
    });
    changed.ok_or("el objeto ya no existe")?;
    Ok((new, group("Duplicar como variante", cmds)))
}

// ---- components -----------------------------------------------------------

pub fn components(doc: &Document) -> Vec<(&NodeId, &Component)> {
    doc.nodes.iter().filter_map(|(id, n)| n.meta.component.as_ref().map(|c| (id, c))).collect()
}

pub fn instances(doc: &Document, main: &NodeId) -> Vec<NodeId> {
    doc.nodes.values().filter(|n| n.meta.source.as_ref() == Some(main)).map(|n| n.id.clone()).collect()
}

/// Nearest node at or above `id` that instantiates a component main.
pub fn instance_root(doc: &Document, id: &NodeId) -> Option<NodeId> {
    let mut cur = Some(id.clone());
    while let Some(c) = cur {
        let n = doc.get(&c)?;
        if n.meta.source.as_ref().and_then(|s| doc.get(s)).is_some_and(|m| m.meta.component.is_some()) {
            return Some(c);
        }
        cur = n.parent.clone();
    }
    None
}

/// Nearest component main at or above `id`.
pub fn main_of(doc: &Document, id: &NodeId) -> Option<NodeId> {
    let mut cur = Some(id.clone());
    while let Some(c) = cur {
        let n = doc.get(&c)?;
        if n.meta.component.is_some() {
            return Some(c);
        }
        cur = n.parent.clone();
    }
    None
}

fn component<'a>(doc: &'a Document, main: &NodeId) -> R<&'a Component> {
    node(doc, main)?.meta.component.as_ref().ok_or_else(|| "no es un componente".into())
}

fn edit_component(doc: &Document, main: &NodeId, f: impl FnOnce(&mut Component)) -> R<Command> {
    let mut c = component(doc, main)?.clone();
    f(&mut c);
    set_meta(doc, main, |m| m.component = Some(c))
}

pub fn make_component(doc: &Document, id: &NodeId) -> R<Command> {
    let n = node(doc, id)?;
    if !creativity_roblox::is_gui_object(&n.class) && n.class != "Model" {
        return Err("solo un Frame, texto, botón, imagen o modelo puede ser un componente".into());
    }
    if n.meta.component.is_some() {
        return Err("ya es un componente".into());
    }
    if instance_root(doc, id).is_some() {
        return Err("una instancia ya pertenece a un componente; desvincúlala primero".into());
    }
    let taken: Vec<&str> = components(doc).iter().map(|(_, c)| c.name.as_str()).collect();
    let mut name = n.name.clone();
    let mut i = 2;
    while taken.contains(&name.as_str()) {
        name = format!("{} {i}", n.name);
        i += 1;
    }
    let meta = set_meta(doc, id, |m| m.component = Some(Component { name, ..Default::default() }))?;
    Ok(group("Crear componente", vec![meta]))
}

/// Instances become plain nodes.
pub fn remove_component(doc: &Document, main: &NodeId) -> R<Command> {
    component(doc, main)?;
    Ok(group("Quitar componente", vec![set_meta(doc, main, |m| m.component = None)?]))
}

pub fn instantiate(doc: &Document, main: &NodeId, parent: Option<NodeId>) -> R<(NodeId, Command)> {
    let c = component(doc, main)?;
    let (id, cmds) = copy_subtree(doc, main, parent, None, |n, orig| {
        n.meta.source = Some(orig.id.clone());
        // References follow the main; scenes read them inside the instance.
        n.properties = orig.properties.clone();
        n.meta.overrides.clear();
        n.meta.variant = None;
    });
    Ok((id, group(format!("Insertar {}", c.name), cmds)))
}

pub fn detach(doc: &Document, root: &NodeId) -> R<Command> {
    let cmds = doc
        .subtree(root)
        .iter()
        // An instance nested in this one keeps following its own component.
        .filter(|n| !instance_root(doc, n).is_some_and(|r| &r != root))
        .map(|n| {
            set_meta(doc, n, |m| {
                m.source = None;
                m.overrides.clear();
                m.variant = None;
            })
        })
        .collect::<R<Vec<_>>>()?;
    Ok(group("Desvincular instancia", cmds))
}

/// Differences between an instance and its main, on the main's nodes.
pub fn differences(doc: &Document, root: &NodeId) -> Vec<Override> {
    let mut out = Vec::new();
    for id in doc.subtree(root) {
        let n = &doc.nodes[&id];
        let Some(src) = n.meta.source.as_ref().filter(|s| doc.contains(s)) else {
            continue;
        };
        for p in &n.meta.overrides {
            // ponytail: a cleared property (no value) cannot be stored in a variant.
            if let Some(v) = n.get(p) {
                out.push(Override { node: src.clone(), property: p.clone(), value: v.clone() });
            }
        }
    }
    out
}

fn reset_commands(doc: &Document, root: &NodeId) -> Vec<Command> {
    let mut cmds = Vec::new();
    for id in doc.subtree(root) {
        let n = &doc.nodes[&id];
        let Some(src) = n.meta.source.as_ref().and_then(|s| doc.get(s)) else {
            continue;
        };
        for p in &n.meta.overrides {
            cmds.push(match p.as_str() {
                "Name" => Command::Rename { id: id.clone(), name: src.name.clone() },
                _ => set(&id, p, src.get(p).cloned()),
            });
        }
    }
    cmds
}

pub fn reset(doc: &Document, root: &NodeId) -> R<Command> {
    let mut cmds = vec![set_meta(doc, root, |m| m.variant = None)?];
    cmds.extend(reset_commands(doc, root));
    Ok(group("Restablecer instancia", cmds))
}

pub fn expose(doc: &Document, id: &NodeId, property: &str, on: bool) -> R<Command> {
    let main = main_of(doc, id).ok_or("no está dentro de un componente")?;
    let n = node(doc, id)?;
    let base = format!("{}{}", if *id == main { String::new() } else { n.name.clone() }, property);
    edit_component(doc, &main, |c| {
        c.exposed.retain(|e| !(e.node == *id && e.property == property));
        if on {
            let mut name = base.clone();
            let mut i = 2;
            while c.exposed.iter().any(|e| e.name == name) {
                name = format!("{base}{i}");
                i += 1;
            }
            c.exposed.push(Exposed { name, node: id.clone(), property: property.into() });
        }
    })
}

/// Store what an instance changes as a variant. Other instances using that
/// variant move to the new values unless they were edited since.
pub fn save_variant(doc: &Document, root: &NodeId, name: &str) -> R<Command> {
    let name = name.trim();
    if name.is_empty() {
        return Err("la variante necesita un nombre".into());
    }
    let main = node(doc, root)?.meta.source.clone().ok_or("no es una instancia")?;
    let new = differences(doc, root);
    let old: Vec<Override> = component(doc, &main)?.variant(name).map(|v| v.overrides.clone()).unwrap_or_default();
    let mut cmds = vec![
        edit_component(doc, &main, |c| match c.variants.iter_mut().find(|v| v.name == name) {
            Some(v) => v.overrides = new.clone(),
            None => c.variants.push(Variant { name: name.into(), overrides: new.clone() }),
        })?,
        set_meta(doc, root, |m| m.variant = Some(name.into()))?,
    ];
    let at = |list: &[Override], o: &Override| list.iter().find(|x| x.node == o.node && x.property == o.property).map(|x| x.value.clone());
    for other in instances(doc, &main) {
        if other == *root || doc.nodes[&other].meta.variant.as_deref() != Some(name) {
            continue;
        }
        for o in new.iter().chain(old.iter().filter(|o| at(&new, o).is_none())) {
            let Some(target) = counterpart(doc, &other, &o.node) else {
                continue;
            };
            let base = doc.get(&o.node).and_then(|n| n.get(&o.property)).cloned();
            let expected = at(&old, o).or_else(|| base.clone());
            if doc.nodes[&target].get(&o.property) == expected.as_ref() {
                cmds.push(set(&target, &o.property, at(&new, o).or(base)));
            }
        }
    }
    Ok(group(format!("Guardar variante {name}"), cmds))
}

/// The node of instance `root` that follows `source`.
pub fn counterpart(doc: &Document, root: &NodeId, source: &NodeId) -> Option<NodeId> {
    doc.subtree(root).into_iter().find(|n| doc.nodes[n].meta.source.as_ref() == Some(source))
}

/// `None` returns to the main's look.
pub fn apply_variant(doc: &Document, root: &NodeId, name: Option<&str>) -> R<Command> {
    let Some(name) = name else {
        return reset(doc, root);
    };
    let main = node(doc, root)?.meta.source.clone().ok_or("no es una instancia")?;
    let v = component(doc, &main)?.variant(name).ok_or("esa variante ya no existe")?.clone();
    let mut cmds = vec![set_meta(doc, root, |m| m.variant = Some(name.into()))?];
    cmds.extend(reset_commands(doc, root));
    for o in v.overrides {
        if let Some(id) = counterpart(doc, root, &o.node) {
            cmds.push(set(&id, &o.property, Some(o.value)));
        }
    }
    Ok(group(format!("Variante {name}"), cmds))
}

pub fn delete_variant(doc: &Document, main: &NodeId, name: &str) -> R<Command> {
    let mut cmds = vec![edit_component(doc, main, |c| c.variants.retain(|v| v.name != name))?];
    for i in instances(doc, main) {
        if doc.nodes[&i].meta.variant.as_deref() == Some(name) {
            cmds.push(set_meta(doc, &i, |m| m.variant = None)?);
        }
    }
    Ok(group(format!("Eliminar variante {name}"), cmds))
}

/// True when the property is shown as overridden on an instance node.
pub fn overridden(doc: &Document, id: &NodeId, property: &str) -> bool {
    doc.get(id).is_some_and(|n| n.meta.overrides.contains(property)) && !(instance_root(doc, id).as_ref() == Some(id) && PLACEMENT.contains(&property))
}

// ---- tokens ---------------------------------------------------------------

fn edit_design(doc: &Document, label: &str, f: impl FnOnce(&mut Design)) -> Command {
    let mut design = doc.design.clone();
    f(&mut design);
    group(label, vec![Command::SetDesign { design }])
}

/// Writes the value for the active mode.
pub fn set_token(doc: &Document, name: &str, value: Value) -> R<Command> {
    let name = name.trim();
    if name.is_empty() {
        return Err("el token necesita un nombre".into());
    }
    if let Some(v) = doc.design.resolve(name) {
        if v.kind() != value.kind() {
            return Err(format!("el token «{name}» es de otro tipo"));
        }
    }
    Ok(edit_design(doc, &format!("Token {name}"), |d| {
        let mode = d.active_mode().to_string();
        let t = d.tokens.entry(name.into()).or_default();
        if t.values.is_empty() {
            t.values.insert(BASE_MODE.into(), value.clone());
        }
        t.values.insert(mode, value);
    }))
}

pub fn delete_token(doc: &Document, name: &str) -> Command {
    edit_design(doc, &format!("Eliminar token {name}"), |d| {
        d.tokens.remove(name);
    })
}

pub fn bind_token(doc: &Document, id: &NodeId, property: &str, token: Option<&str>) -> R<Command> {
    let Some(t) = token else {
        return set_meta(doc, id, |m| {
            m.bindings.remove(property);
        });
    };
    let v = doc.design.resolve(t).cloned().ok_or("ese token ya no existe")?;
    creativity_roblox::validate_property(&node(doc, id)?.class, property, &v)?;
    Ok(group(
        format!("{property} usa {t}"),
        vec![
            set_meta(doc, id, |m| {
                m.bindings.insert(property.into(), t.into());
            })?,
            set(id, property, Some(v)),
        ],
    ))
}

pub fn add_mode(doc: &Document, name: &str) -> R<Command> {
    let name = name.trim();
    if name.is_empty() || name == BASE_MODE || doc.design.modes.iter().any(|m| m == name) {
        return Err("el modo necesita un nombre nuevo".into());
    }
    Ok(edit_design(doc, &format!("Modo {name}"), |d| {
        d.modes.push(name.into());
        d.mode = Some(name.into());
    }))
}

pub fn set_mode(doc: &Document, name: Option<&str>) -> Command {
    edit_design(doc, &format!("Modo {}", name.unwrap_or(BASE_MODE)), |d| d.mode = name.map(str::to_string))
}

// ---- simulated states -----------------------------------------------------

pub fn add_scenario(doc: &Document, name: &str) -> R<Command> {
    let name = name.trim();
    if name.is_empty() || doc.design.scenarios.iter().any(|s| s.name == name) {
        return Err("el estado necesita un nombre nuevo".into());
    }
    Ok(edit_design(doc, &format!("Estado {name}"), |d| d.scenarios.push(Scenario { name: name.into(), overrides: vec![] })))
}

pub fn delete_scenario(doc: &Document, name: &str) -> Command {
    edit_design(doc, &format!("Eliminar estado {name}"), |d| d.scenarios.retain(|s| s.name != name))
}

/// Record a property edit inside a scenario; the document itself is untouched.
pub fn set_in_scenario(doc: &Document, scenario: &str, id: &NodeId, property: &str, value: Option<Value>) -> Command {
    edit_design(doc, &format!("{property} en {scenario}"), |d| {
        if let Some(s) = d.scenarios.iter_mut().find(|s| s.name == scenario) {
            s.overrides.retain(|o| !(o.node == *id && o.property == property));
            if let Some(value) = value {
                s.overrides.push(Override { node: id.clone(), property: property.into(), value });
            }
        }
    })
}

/// The document as it looks in a scenario. Preview only.
pub fn scenario_view(doc: &Document, scenario: &str) -> Document {
    let mut d = doc.clone();
    if let Some(s) = doc.design.scenarios.iter().find(|s| s.name == scenario) {
        for o in &s.overrides {
            if let Some(n) = d.get_mut(&o.node) {
                n.properties.insert(o.property.clone(), o.value.clone());
            }
        }
    }
    d
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_commands::{expand, History};
    use creativity_core::{Color3, ProjectId, UDim2};

    struct T {
        d: Document,
        h: History,
        main: NodeId,
        label: NodeId,
    }

    impl T {
        fn new() -> Self {
            let mut d = Document::new_ui(ProjectId::new(), "t");
            let g = Node::new("ScreenGui", "Gui");
            let gid = g.id.clone();
            d.insert(g, None, None).unwrap();
            let m = Node::new("Frame", "Card").prop("Size", Value::UDim2(UDim2::from_offset(200, 80)));
            let main = m.id.clone();
            d.insert(m, Some(gid), None).unwrap();
            let l = Node::new("TextLabel", "Title").prop("Text", Value::String("Hola".into()));
            let label = l.id.clone();
            d.insert(l, Some(main.clone()), None).unwrap();
            let mut t = Self { d, h: History::new(), main: main.clone(), label };
            let c = make_component(&t.d, &main).unwrap();
            t.run(c);
            t
        }
        fn run(&mut self, c: Command) {
            let c = expand(&self.d, c).unwrap();
            self.h.execute(&mut self.d, c).unwrap();
            self.d.check_integrity().unwrap();
        }
        fn instance(&mut self) -> (NodeId, NodeId) {
            let gid = self.d.roots[0].clone();
            let (id, c) = instantiate(&self.d, &self.main, Some(gid)).unwrap();
            self.run(c);
            let l = counterpart(&self.d, &id, &self.label).unwrap();
            (id, l)
        }
        fn text(&self, id: &NodeId) -> &str {
            self.d.get(id).unwrap().get("Text").unwrap().as_str().unwrap()
        }
    }

    fn text(id: &NodeId, v: &str) -> Command {
        set(id, "Text", Some(Value::String(v.into())))
    }

    #[test]
    fn variant_updated_three_times_moves_its_instances_without_duplicates() {
        let mut t = T::new();
        let (a, al) = t.instance();
        let (b, bl) = t.instance();
        let (c, cl) = t.instance();
        t.run(text(&al, "v0"));
        let s = save_variant(&t.d, &a, "Peligro").unwrap();
        t.run(s);
        for i in [&b, &c] {
            let v = apply_variant(&t.d, i, Some("Peligro")).unwrap();
            t.run(v);
        }
        t.run(text(&cl, "a mano"));
        let n = t.d.nodes.len();
        for i in 1..=3 {
            t.run(text(&al, &format!("v{i}")));
            let s = save_variant(&t.d, &a, "Peligro").unwrap();
            t.run(s);
            assert_eq!(t.text(&bl), format!("v{i}"));
            assert_eq!(t.text(&cl), "a mano", "local edit wins");
        }
        assert_eq!(t.d.nodes.len(), n);
        assert_eq!(component(&t.d, &t.main).unwrap().variants.len(), 1);
        let r = apply_variant(&t.d, &b, None).unwrap();
        t.run(r);
        assert_eq!(t.text(&bl), "Hola");
        t.run(text(&t.label.clone(), "Nuevo"));
        assert_eq!(t.text(&bl), "Nuevo", "a reset instance follows the main");
    }

    #[test]
    fn detach_keeps_the_look_and_stops_following() {
        let mut t = T::new();
        let (a, al) = t.instance();
        let c = detach(&t.d, &a).unwrap();
        t.run(c);
        t.run(text(&t.label.clone(), "Otro"));
        assert_eq!(t.text(&al), "Hola");
        t.h.undo(&mut t.d).unwrap();
        t.h.undo(&mut t.d).unwrap();
        assert_eq!(instance_root(&t.d, &al), Some(a));
    }

    #[test]
    fn duplicating_main_or_part_never_links_twice() {
        let mut t = T::new();
        let (a, al) = t.instance();
        let gui = t.d.roots[0].clone();
        for (what, parent) in [(t.main.clone(), gui.clone()), (al, a.clone())] {
            let (_, cmds) = duplicate(&t.d, &what, Some(parent), None);
            t.run(group("dup", cmds));
        }
        assert_eq!(components(&t.d).len(), 1);
        assert_eq!(t.d.nodes.values().filter(|n| n.meta.source.as_ref() == Some(&t.label)).count(), 1);
        let (_, cmds) = duplicate(&t.d, &a, Some(gui), None);
        t.run(group("dup", cmds));
        assert_eq!(instances(&t.d, &t.main).len(), 2, "a copied instance stays linked");
    }

    #[test]
    fn studio_version_becomes_a_hidden_copy() {
        let mut t = T::new();
        let corner = Node::new("UICorner", "Corner");
        let cid = corner.id.clone();
        let main = t.main.clone();
        t.run(Command::CreateNode { node: corner, parent: Some(main.clone()), index: None });
        let studio = Value::UDim(creativity_core::UDim { scale: 0.0, offset: 99 });
        let (copy, c) = duplicate_with(&t.d, &cid, &[("CornerRadius".into(), Some(studio.clone()))]).unwrap();
        t.run(c);
        let copy = t.d.get(&copy).unwrap();
        assert_eq!((copy.class.as_str(), copy.get("Visible"), copy.meta.component.is_some()), ("Frame", Some(&Value::Bool(false)), false));
        assert!(copy.children.iter().any(|c| t.d.nodes[c].get("CornerRadius") == Some(&studio)));
        assert_eq!(t.d.get(&cid).unwrap().get("CornerRadius"), None, "the original keeps Creativity's value");
        assert!(duplicate_with(&t.d, &main, &[]).is_err());
    }

    #[test]
    fn tokens_bind_by_type_and_follow_modes() {
        let mut t = T::new();
        let color = |r| Value::Color3(Color3::rgb8(r, 0, 0));
        let c = set_token(&t.d, "marca", color(10)).unwrap();
        t.run(c);
        assert!(set_token(&t.d, "marca", Value::Number(1.0)).is_err());
        assert!(bind_token(&t.d, &t.label, "Text", Some("marca")).is_err());
        let c = bind_token(&t.d, &t.label, "TextColor3", Some("marca")).unwrap();
        t.run(c);
        let c = add_mode(&t.d, "Noche").unwrap();
        t.run(c);
        let c = set_token(&t.d, "marca", color(99)).unwrap();
        t.run(c);
        assert_eq!(t.d.get(&t.label).unwrap().get("TextColor3"), Some(&color(99)));
        let c = set_mode(&t.d, None);
        t.run(c);
        assert_eq!(t.d.get(&t.label).unwrap().get("TextColor3"), Some(&color(10)));
        let c = delete_token(&t.d, "marca");
        t.run(c);
        assert!(t.d.get(&t.label).unwrap().meta.bindings.is_empty());
        assert_eq!(t.d.get(&t.label).unwrap().get("TextColor3"), Some(&color(10)), "keeps the value");
    }

    #[test]
    fn scenarios_only_change_the_preview() {
        let mut t = T::new();
        let c = add_scenario(&t.d, "Sin vida").unwrap();
        t.run(c);
        let c = set_in_scenario(&t.d, "Sin vida", &t.label, "Text", Some(Value::String("0".into())));
        t.run(c);
        assert_eq!(t.text(&t.label), "Hola");
        assert_eq!(scenario_view(&t.d, "Sin vida").get(&t.label).unwrap().get("Text"), Some(&Value::String("0".into())));
        t.run(Command::DeleteNode { id: t.label.clone() });
        scenario_view(&t.d, "Sin vida");
    }
}
