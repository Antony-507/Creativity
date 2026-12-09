//! Editing operations, as commands.

use crate::scene::{ancestors, bounds, local, parts, top, under, world};
use crate::xf::{v3, vector3, Quat, Vec3, Xf};
use creativity_commands::Command;
use creativity_core::{CFrame, NodeId, Value};
use creativity_document::{Document, Node};
use creativity_graphics::schema::{flag, vec3};
use creativity_graphics::spatial::can_hold;
use creativity_roblox::is_base_part;

pub type R<T> = Result<T, String>;

pub fn set(id: &NodeId, p: &str, v: Value) -> Command {
    Command::SetProperty { id: id.clone(), property: p.into(), value: Some(v) }
}

fn group(label: impl Into<String>, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

pub fn cf(x: Xf) -> Value {
    Value::CFrame(CFrame::from(x))
}

/// Selected nodes that can be moved, without the ones inside another.
pub fn movable(doc: &Document, ids: &[NodeId]) -> Vec<NodeId> {
    ids.iter()
        .filter(|i| doc.get(i).is_some_and(|n| matches!(n.class.as_str(), "Model" | "Part" | "MeshPart" | "Attachment" | "Bone" | "Render") && !n.meta.locked))
        .filter(|i| !ancestors(doc, i).iter().any(|a| ids.contains(a)))
        .cloned()
        .collect()
}

/// Where the handles of a selection go.
pub fn pivot(doc: &Document, ids: &[NodeId]) -> Option<Xf> {
    let m = movable(doc, ids);
    match m.as_slice() {
        [] => None,
        [one] => Some(world(doc, one)),
        many => {
            let (lo, hi) = many.iter().map(|i| world(doc, i).p).fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(p), h.max(p)));
            Some(Xf::at((lo + hi) / 2.0))
        }
    }
}

/// Apply a world-space motion to a selection.
pub fn transform(doc: &Document, ids: &[NodeId], by: Xf) -> Vec<Command> {
    movable(doc, ids)
        .into_iter()
        .map(|id| {
            let n = &doc.nodes[&id];
            let w = by * world(doc, &id);
            set(&id, "CFrame", cf(under(doc, n.parent.as_ref(), w)))
        })
        .collect()
}

pub fn translate(doc: &Document, ids: &[NodeId], d: Vec3) -> Vec<Command> {
    transform(doc, ids, Xf::at(d))
}

pub fn rotate(doc: &Document, ids: &[NodeId], axis: Vec3, radians: f32) -> Vec<Command> {
    let Some(p) = pivot(doc, ids) else {
        return Vec::new();
    };
    let q = Quat::from_axis_angle(axis.normalize_or(Vec3::Y), radians);
    transform(doc, ids, Xf::new(p.p - q * p.p, q))
}

pub fn snap(v: f32, step: f32) -> f32 {
    if step > 0.0 {
        (v / step).round() * step
    } else {
        v
    }
}

/// Grow a part by `d` studs along a local axis, keeping the opposite face.
pub fn stretch(doc: &Document, id: &NodeId, axis: usize, sign: f32, d: f32) -> R<Vec<Command>> {
    let n = doc.get(id).filter(|n| is_base_part(&n.class)).ok_or("solo se estiran piezas")?;
    let mut s = v3(vec3(n, "Size"));
    let new = (s[axis] + d).clamp(0.05, 2048.0);
    let mut shift = Vec3::ZERO;
    shift[axis] = (new - s[axis]) / 2.0 * sign;
    s[axis] = new;
    let x = local(n);
    Ok(vec![set(id, "Size", Value::Vector3(vector3(s))), set(id, "CFrame", cf(Xf::new(x.point(shift), x.q)))])
}

/// Uniform scale of whole models or parts around their pivot.
pub fn scale(doc: &Document, ids: &[NodeId], k: f32) -> R<Command> {
    if !(k.is_finite() && k > 1e-4 && k < 1e4) {
        return Err("escala no válida".into());
    }
    let mut out = Vec::new();
    for root in movable(doc, ids) {
        for id in doc.subtree(&root) {
            let n = &doc.nodes[&id];
            if is_base_part(&n.class) {
                out.push(set(&id, "Size", Value::Vector3(vector3(v3(vec3(n, "Size")) * k))));
            }
            if id != root && matches!(n.class.as_str(), "Model" | "Part" | "MeshPart" | "Attachment" | "Bone") {
                let x = local(n);
                out.push(set(&id, "CFrame", cf(Xf::new(x.p * k, x.q))));
            }
            for j in ["C0", "C1"].into_iter().filter(|_| n.class == "Motor6D") {
                let x = Xf::from(creativity_graphics::schema::cframe(n, j));
                out.push(set(&id, j, cf(Xf::new(x.p * k, x.q))));
            }
        }
    }
    if out.is_empty() {
        return Err("no hay nada que escalar".into());
    }
    Ok(group("Escalar", out))
}

/// Put the lowest point of a selection on the floor (Y = 0).
pub fn to_floor(doc: &Document, ids: &[NodeId]) -> R<Command> {
    let m = movable(doc, ids);
    let (lo, _) = bounds(doc, &m, Xf::ID).ok_or("la selección no tiene piezas")?;
    Ok(group("Apoyar en el suelo", translate(doc, &m, Vec3::new(0.0, -lo.y, 0.0))))
}

/// Line the selection up with its first element on one axis (0..3). `side` is
/// -1 for the low face, 0 the center and 1 the high face.
pub fn align(doc: &Document, ids: &[NodeId], axis: usize, side: i8) -> R<Command> {
    let m = movable(doc, ids);
    let edge = |i: &NodeId| -> R<f32> {
        let (lo, hi) = bounds(doc, std::slice::from_ref(i), Xf::ID).ok_or("solo se alinean piezas y modelos")?;
        Ok(match side {
            -1 => lo[axis],
            0 => (lo[axis] + hi[axis]) / 2.0,
            _ => hi[axis],
        })
    };
    let [first, rest @ ..] = m.as_slice() else {
        return Err("selecciona al menos dos elementos".into());
    };
    if rest.is_empty() {
        return Err("selecciona al menos dos elementos".into());
    }
    let to = edge(first)?;
    let mut out = Vec::new();
    for i in rest {
        let mut d = Vec3::ZERO;
        d[axis] = to - edge(i)?;
        out.extend(translate(doc, std::slice::from_ref(i), d));
    }
    Ok(group("Alinear", out))
}

/// Parent a new node of `class` can have, looking up from the selection.
pub fn parent_for(doc: &Document, sel: Option<&NodeId>, class: &str) -> Option<NodeId> {
    let start = sel?.clone();
    std::iter::once(start.clone()).chain(ancestors(doc, &start)).find(|i| {
        let c = doc.nodes[i].class.as_str();
        // Parts go into models, not inside other parts.
        can_hold(Some(c), class) && (c == "Model" || !matches!(class, "Part" | "MeshPart" | "Model"))
    })
}

/// Create a node at a world position, under the selection when it fits.
pub fn create(doc: &Document, sel: Option<&NodeId>, mut n: Node, at: Xf) -> R<(NodeId, Command)> {
    let parent = parent_for(doc, sel, &n.class);
    let class = parent.as_ref().map(|p| doc.nodes[p].class.as_str());
    if !can_hold(class, &n.class) {
        return Err(match n.class.as_str() {
            "Attachment" => "selecciona la pieza que llevará el socket".into(),
            "SurfaceAppearance" => "selecciona una malla".into(),
            c => format!("{c} no se puede crear aquí"),
        });
    }
    if n.class == "SurfaceAppearance" && crate::scene::surface(doc, &doc.nodes[parent.as_ref().unwrap()]).is_some() {
        return Err("la malla ya tiene material".into());
    }
    if creativity_graphics::schema::class(&n.class).is_some_and(|c| c.prop("CFrame").is_some()) {
        n.properties.insert("CFrame".into(), cf(under(doc, parent.as_ref(), at)));
    }
    let id = n.id.clone();
    Ok((id, group(format!("Crear {}", n.name), vec![Command::CreateNode { node: n, parent, index: None }])))
}

/// Wrap a selection in a model whose pivot is the center of its box.
pub fn wrap(doc: &Document, ids: &[NodeId]) -> R<(NodeId, Command)> {
    let m: Vec<NodeId> = movable(doc, ids).into_iter().filter(|i| can_hold(Some("Model"), &doc.nodes[i].class)).collect();
    let first = m.first().ok_or("no hay nada que agrupar")?;
    let parent = doc.nodes[first].parent.clone();
    if m.iter().any(|i| doc.nodes[i].parent != parent) {
        return Err("solo se agrupan elementos del mismo nivel".into());
    }
    let (lo, hi) = bounds(doc, &m, Xf::ID).unwrap_or_default();
    let at = Xf::at((lo + hi) / 2.0);
    let model = Node::new("Model", "Modelo").prop("CFrame", cf(under(doc, parent.as_ref(), at)));
    let id = model.id.clone();
    let index = doc.children_of(parent.as_ref()).iter().position(|c| c == first);
    let mut out = vec![Command::CreateNode { node: model, parent, index }];
    for i in &m {
        out.push(Command::Reparent { id: i.clone(), parent: Some(id.clone()), index: None });
        out.push(set(i, "CFrame", cf(at.inv() * world(doc, i))));
    }
    Ok((id, group("Agrupar", out)))
}

pub fn unwrap(doc: &Document, id: &NodeId) -> R<(Vec<NodeId>, Command)> {
    let n = doc.get(id).filter(|n| n.class == "Model").ok_or("selecciona un modelo")?;
    if n.meta.component.is_some() || n.meta.source.is_some() {
        return Err("el modelo es un componente o una variante; desvincúlalo primero".into());
    }
    let up = n.parent.as_ref().map(|p| doc.nodes[p].class.as_str());
    let kids: Vec<NodeId> = n.children.clone();
    if kids.iter().any(|k| !can_hold(up, &doc.nodes[k].class)) {
        return Err("el modelo contiene uniones que no pueden quedar sueltas".into());
    }
    let mut out = Vec::new();
    for k in &kids {
        out.push(Command::Reparent { id: k.clone(), parent: n.parent.clone(), index: None });
        out.push(set(k, "CFrame", cf(under(doc, n.parent.as_ref(), world(doc, k)))));
    }
    out.push(Command::DeleteNode { id: id.clone() });
    Ok((kids, group("Desagrupar", out)))
}

/// Move a node to another parent without moving it in the world.
pub fn reparent(doc: &Document, id: &NodeId, parent: Option<NodeId>, index: Option<usize>) -> R<Command> {
    let n = doc.get(id).ok_or("no existe")?;
    let class = parent.as_ref().and_then(|p| doc.get(p)).map(|p| p.class.as_str());
    if !can_hold(class, &n.class) {
        return Err(format!("{} no puede estar en {}", n.class, class.unwrap_or("la raíz")));
    }
    let mut out = vec![Command::Reparent { id: id.clone(), parent: parent.clone(), index }];
    if n.get("CFrame").is_some() && n.parent != parent {
        out.push(set(id, "CFrame", cf(under(doc, parent.as_ref(), world(doc, id)))));
    }
    Ok(group("Mover", out))
}

/// Move a model's pivot; nothing in it moves.
pub fn set_pivot(doc: &Document, id: &NodeId, to: Xf) -> R<Command> {
    let n = doc.get(id).filter(|n| n.class == "Model").ok_or("selecciona un modelo")?;
    let mut out = vec![set(id, "CFrame", cf(under(doc, n.parent.as_ref(), to)))];
    for c in n.children.iter().filter_map(|c| doc.get(c)).filter(|c| creativity_graphics::schema::class(&c.class).is_some_and(|k| k.prop("CFrame").is_some())) {
        out.push(set(&c.id, "CFrame", cf(to.inv() * world(doc, &c.id))));
    }
    Ok(group("Mover pivote", out))
}

/// Pivot asked for by a contract: center of the box, or of its base.
pub fn pivot_at(doc: &Document, id: &NodeId, which: &str) -> Option<Xf> {
    let w = world(doc, id);
    let (lo, hi) = bounds(doc, std::slice::from_ref(id), w)?;
    let mut c = (lo + hi) / 2.0;
    if which == "Base" {
        c.y = lo.y;
    }
    Some(Xf::new(w.point(c), w.q))
}

// ---- sockets and joints ---------------------------------------------------

/// Names Studio and other tools look for, by intent.
pub fn socket_name(intent: &str) -> &'static str {
    match intent {
        "Mano" => "HandAttachment",
        "Agarre" => "RightGripAttachment",
        "Suelo" => "GroundAttachment",
        "Efecto" => "EffectAttachment",
        _ => "Attachment",
    }
}

/// Socket placed where its intent expects it: floor at the base of the model,
/// effect on top, hand and grip at the center of the part.
pub fn socket(doc: &Document, sel: &NodeId, intent: &str) -> R<(NodeId, Command)> {
    let part = part_of(doc, sel).ok_or("selecciona una pieza o un modelo con piezas")?;
    let root = top(doc, &part);
    let (lo, hi) = bounds(doc, std::slice::from_ref(&root), Xf::ID).ok_or("el modelo no tiene piezas")?;
    let mid = (lo + hi) / 2.0;
    let at = match intent {
        "Suelo" => Xf::at(Vec3::new(mid.x, lo.y, mid.z)),
        "Efecto" => Xf::at(Vec3::new(mid.x, hi.y, mid.z)),
        _ => world(doc, &part),
    };
    let n = Node::new("Attachment", socket_name(intent)).prop("Intent", Value::enum_item("ScnIntent", intent));
    create(doc, Some(&part), n, at)
}

/// The part itself, or the biggest of a model.
pub fn part_of(doc: &Document, id: &NodeId) -> Option<NodeId> {
    let n = doc.get(id)?;
    if n.class == "Attachment" {
        return n.parent.clone();
    }
    parts(doc, id).into_iter().max_by(|a, b| {
        let v = |i: &NodeId| v3(vec3(&doc.nodes[i], "Size")).element_product();
        v(a).total_cmp(&v(b)).then(b.cmp(a))
    })
}

/// Bring a model so that its socket matches another, and weld them.
pub fn mount(doc: &Document, socket: &NodeId, onto: &NodeId) -> R<Command> {
    let at = |i: &NodeId| doc.get(i).filter(|n| n.class == "Attachment").ok_or("elige dos sockets");
    let (a, b) = (at(socket)?, at(onto)?);
    let root = top(doc, socket);
    if root == top(doc, onto) {
        return Err("los dos sockets son del mismo modelo".into());
    }
    let by = world(doc, onto) * world(doc, socket).inv();
    let mut out = transform(doc, std::slice::from_ref(&root), by);
    let (pa, pb) = (a.parent.clone().ok_or("socket sin pieza")?, b.parent.clone().ok_or("socket sin pieza")?);
    let joint = Node::new("WeldConstraint", "Montaje").prop("Part0", Value::Ref(pb)).prop("Part1", Value::Ref(pa.clone()));
    out.push(Command::CreateNode { node: joint, parent: Some(pa), index: None });
    Ok(group("Montar", out))
}

/// Weld or Motor6D between two parts, where they are now.
pub fn joint(doc: &Document, class: &str, p0: &NodeId, p1: &NodeId) -> R<(NodeId, Command)> {
    let ok = |i: &NodeId| doc.get(i).is_some_and(|n| is_base_part(&n.class));
    if p0 == p1 || !ok(p0) || !ok(p1) {
        return Err("selecciona dos piezas distintas".into());
    }
    let mut n = Node::new(class, &format!("{} {}", if class == "Motor6D" { "Motor" } else { "Soldadura" }, doc.nodes[p1].name));
    n.properties.insert("Part0".into(), Value::Ref(p0.clone()));
    n.properties.insert("Part1".into(), Value::Ref(p1.clone()));
    if class == "Motor6D" {
        // Rest pose: Part1 = Part0 * C0 * C1^-1.
        n.properties.insert("C0".into(), cf(world(doc, p0).inv() * world(doc, p1)));
        n.properties.insert("C1".into(), cf(Xf::ID));
        if crate::rig::would_cycle(doc, p0, p1) {
            return Err("ese motor cerraría un ciclo en el rig".into());
        }
    }
    let id = n.id.clone();
    Ok((id, group("Unir piezas", vec![Command::CreateNode { node: n, parent: Some(p0.clone()), index: None }])))
}

/// Linked copy of a model at a device profile, beside the original. Changes to
/// the source reach every variant.
pub fn variant(doc: &Document, model: &NodeId, profile: &str) -> R<(NodeId, Command)> {
    let n = doc.get(model).filter(|n| n.class == "Model").ok_or("selecciona un modelo")?;
    let main = match &n.meta.source {
        Some(s) if creativity_ui_editor::ops::instance_root(doc, model).as_ref() == Some(model) => Some(s.clone()),
        _ => n.meta.component.is_some().then(|| model.clone()),
    };
    let mut d = doc.clone();
    let mut cmds = Vec::new();
    let main = match main {
        Some(m) => m,
        None => {
            let c = creativity_ui_editor::ops::make_component(doc, model)?;
            c.clone().apply(&mut d).map_err(|e| e.to_string())?;
            cmds.push(c);
            model.clone()
        }
    };
    let (id, c) = creativity_ui_editor::ops::instantiate(&d, &main, n.parent.clone())?;
    c.clone().apply(&mut d).map_err(|e| e.to_string())?;
    cmds.push(c);
    let width = bounds(doc, std::slice::from_ref(model), Xf::ID).map_or(4.0, |(lo, hi)| (hi.x - lo.x) * 1.25);
    let used = creativity_ui_editor::ops::instances(doc, &main).len() as f32 + 1.0;
    let label = match profile {
        "Movil" => "móvil",
        "Estandar" => "estándar",
        _ => "alta",
    };
    cmds.push(Command::Rename { id: id.clone(), name: format!("{} ({label})", doc.nodes[&main].name) });
    cmds.extend(translate(&d, std::slice::from_ref(&id), Vec3::new(width * used, 0.0, 0.0)));
    cmds.push(set(&id, "Profile", Value::enum_item("ScnProfile", profile)));
    Ok((id, group(format!("Variante {label}"), cmds)))
}

/// Parts a ray or a list can select: visible and unlocked.
pub fn selectable(doc: &Document, id: &NodeId) -> bool {
    !std::iter::once(id.clone()).chain(ancestors(doc, id)).any(|i| doc.get(&i).is_some_and(|n| n.meta.editor_hidden || n.meta.locked))
}

pub fn visible(doc: &Document, id: &NodeId) -> bool {
    !std::iter::once(id.clone()).chain(ancestors(doc, id)).any(|i| doc.get(&i).is_some_and(|n| n.meta.editor_hidden))
}

/// Whether a joint is active.
pub fn active(n: &Node) -> bool {
    flag(n, "Enabled")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scene::testing::*;

    fn run(d: &mut Document, c: Command) {
        creativity_commands::expand(d, c).unwrap().apply(d).unwrap();
        d.check_integrity().unwrap();
    }

    fn scene() -> (Document, NodeId, NodeId, NodeId) {
        let mut d = doc();
        let m = add(&mut d, None, at(Node::new("Model", "M"), 5.0, 0.0, 0.0));
        let a = add(&mut d, Some(&m), at(size(Node::new("Part", "A"), 2.0, 2.0, 2.0), 0.0, 3.0, 0.0));
        let b = add(&mut d, Some(&m), at(size(Node::new("Part", "B"), 1.0, 1.0, 1.0), 0.0, 5.0, 1.0));
        (d, m, a, b)
    }

    #[test]
    fn moves_rotates_scales_and_rests() {
        let (mut d, m, a, b) = scene();
        for c in rotate(&d, std::slice::from_ref(&m), Vec3::Y, std::f32::consts::FRAC_PI_2) {
            run(&mut d, c);
        }
        assert!(world(&d, &b).p.abs_diff_eq(Vec3::new(6.0, 5.0, 0.0), 1e-4));
        let c = scale(&d, std::slice::from_ref(&m), 2.0).unwrap();
        run(&mut d, c);
        assert!(world(&d, &b).p.abs_diff_eq(Vec3::new(7.0, 10.0, 0.0), 1e-4));
        assert_eq!(vec3(&d.nodes[&a], "Size").x, 4.0);
        let c = to_floor(&d, std::slice::from_ref(&m)).unwrap();
        run(&mut d, c);
        assert!(bounds(&d, std::slice::from_ref(&m), Xf::ID).unwrap().0.y.abs() < 1e-4);
        // Selecting a part and its model moves it once.
        let before = world(&d, &a).p;
        for c in translate(&d, &[m.clone(), a.clone()], Vec3::X) {
            run(&mut d, c);
        }
        assert!(world(&d, &a).p.abs_diff_eq(before + Vec3::X, 1e-4));
        for c in stretch(&d, &a, 1, 1.0, 1.0).unwrap() {
            run(&mut d, c);
        }
        assert!((world(&d, &a).p.y - before.y - 0.5).abs() < 1e-4);
    }

    #[test]
    fn grouping_and_pivots_leave_the_world_alone() {
        let (mut d, m, a, b) = scene();
        let (wa, wb) = (world(&d, &a), world(&d, &b));
        let (g, c) = wrap(&d, &[a.clone(), b.clone()]).unwrap();
        run(&mut d, c);
        let c = set_pivot(&d, &m, Xf::new(Vec3::new(1.0, 2.0, 3.0), Quat::from_rotation_x(0.7))).unwrap();
        run(&mut d, c);
        let base = pivot_at(&d, &g, "Base").unwrap();
        let c = set_pivot(&d, &g, base).unwrap();
        run(&mut d, c);
        for (id, w) in [(&a, wa), (&b, wb)] {
            assert!(world(&d, id).p.abs_diff_eq(w.p, 1e-4));
        }
        let (_, c) = unwrap(&d, &g).unwrap();
        run(&mut d, c);
        assert!(world(&d, &b).p.abs_diff_eq(wb.p, 1e-4) && d.nodes[&b].parent == Some(m.clone()));
        let c = reparent(&d, &a, None, None).unwrap();
        run(&mut d, c);
        assert!(world(&d, &a).p.abs_diff_eq(wa.p, 1e-4));
        assert!(reparent(&d, &m, Some(b), None).is_ok() && reparent(&d, &m, Some(m.clone()), None).is_ok_and(|c| c.apply(&mut d.clone()).is_err()));
    }

    #[test]
    fn mounts_by_socket() {
        let (mut d, m, a, _) = scene();
        let sword = add(&mut d, None, at(Node::new("Model", "Espada"), -20.0, 0.0, 0.0));
        add(&mut d, Some(&sword), at(size(Node::new("Part", "Hoja"), 1.0, 4.0, 1.0), 0.0, 2.0, 0.0));
        let (hand, c) = socket(&d, &a, "Mano").unwrap();
        run(&mut d, c);
        let (grip, c) = socket(&d, &sword, "Suelo").unwrap();
        run(&mut d, c);
        assert!(world(&d, &grip).p.abs_diff_eq(Vec3::new(-20.0, 0.0, 0.0), 1e-4));
        let c = mount(&d, &grip, &hand).unwrap();
        run(&mut d, c);
        assert!(world(&d, &grip).p.abs_diff_eq(world(&d, &hand).p, 1e-4));
        assert!(d.nodes.values().any(|n| n.class == "WeldConstraint") && crate::scene::check(&d).is_empty());
        assert!(mount(&d, &grip, &grip).is_err());
        let _ = m;
    }

    #[test]
    fn variants_follow_their_source() {
        let (mut d, m, a, _) = scene();
        let (v, c) = variant(&d, &m, "Movil").unwrap();
        run(&mut d, c);
        run(&mut d, set(&a, "Color", Value::Color3(creativity_core::Color3::rgb8(9, 9, 9))));
        let copy = parts(&d, &v).into_iter().find(|i| d.nodes[i].name == "A").unwrap();
        assert_eq!(d.nodes[&copy].get("Color"), d.nodes[&a].get("Color"));
        let c = translate(&d, std::slice::from_ref(&m), Vec3::X * 100.0).remove(0);
        run(&mut d, c);
        assert!(world(&d, &copy).p.x < 50.0, "each copy keeps its place");
        assert_eq!(crate::scene::profile(&d, &copy).name, "Movil");
        let (w, c) = variant(&d, &v, "Estandar").unwrap();
        run(&mut d, c);
        assert_eq!(creativity_ui_editor::ops::instances(&d, &m).len(), 2);
        assert!(unwrap(&d, &w).is_err());
    }
}
