//! What a model has to satisfy to be a good Roblox prop: its own contract and
//! the platform's limits. Every problem points at the node and faces that
//! cause it, and offers a reversible fix when there is one.

use crate::mesh::{Issue, MAX_TRIANGLES};
use crate::ops::{self, set};
use crate::scene::{bounds, parts, profile, stats, surface, texture_file, world, Ctx, MAPS};
use crate::xf::{v3, vector3, Vec3, Xf};
use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::Document;
use creativity_graphics::schema::{cframe, flag, get, num, vec3};

/// Largest side of a part, in studs.
pub const MAX_PART: f32 = 2048.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Error,
    Warning,
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub node: NodeId,
    pub level: Level,
    /// Stable name of the rule.
    pub rule: &'static str,
    pub message: String,
    /// Faces of the shown mesh.
    pub faces: Vec<usize>,
    pub fix: Option<(String, Command)>,
}

struct Out(Vec<Finding>);

impl Out {
    fn add(&mut self, node: &NodeId, level: Level, rule: &'static str, message: impl Into<String>) -> &mut Finding {
        self.0.push(Finding { node: node.clone(), level, rule, message: message.into(), faces: Vec::new(), fix: None });
        self.0.last_mut().unwrap()
    }
}

impl Finding {
    fn fix(&mut self, label: &str, c: Command) -> &mut Self {
        self.fix = Some((label.into(), c));
        self
    }
}

fn group(label: &str, commands: Vec<Command>) -> Command {
    Command::Group { label: label.into(), commands }
}

/// Every problem of a model (or lone part), errors first.
pub fn check(doc: &Document, ctx: &Ctx, root: &NodeId) -> Vec<Finding> {
    let mut o = Out(Vec::new());
    for (id, m) in crate::scene::check(doc).into_iter().filter(|(i, _)| i == root || doc.is_ancestor(root, i)) {
        o.add(&id, Level::Error, "estructura", m);
    }
    for id in parts(doc, root) {
        part(doc, ctx, &id, &mut o);
    }
    if doc.subtree(root).iter().any(|i| doc.nodes[i].class == "Motor6D") && doc.nodes[root].class == "Model" {
        match crate::rig::read(doc, root) {
            Err(e) => {
                o.add(root, Level::Error, "rig", format!("Rig: {e}"));
            }
            Ok(r) => {
                for (j, _) in crate::rig::off_rest(doc, &r) {
                    let jt = r.joints.iter().find(|x| x.id == j).expect("listed");
                    let c0 = world(doc, &jt.part0).inv() * world(doc, &jt.part1) * Xf::from(jt.c1);
                    o.add(&j, Level::Warning, "rig", format!("{}: las piezas no están en la pose de reposo; Studio las moverá", jt.name)).fix("Usar la posición actual como reposo", set(&j, "C0", ops::cf(c0)));
                }
            }
        }
    }
    let all: Vec<NodeId> = doc.subtree(root).into_iter().filter(|i| doc.nodes[i].class == "Model").collect();
    for m in all {
        contract(doc, ctx, &m, &mut o);
    }
    o.0.sort_by_key(|f| f.level);
    o.0
}

fn part(doc: &Document, ctx: &Ctx, id: &NodeId, o: &mut Out) {
    let n = &doc.nodes[id];
    let size = v3(vec3(n, "Size"));
    if size.max_element() > MAX_PART {
        o.add(id, Level::Error, "tamaño", format!("{}: mide {:.0} studs; el máximo es {MAX_PART:.0}", n.name, size.max_element()))
            .fix("Reducir", set(id, "Size", Value::Vector3(vector3(size * (MAX_PART / size.max_element())))));
    } else if size.max_element() < 0.05 {
        o.add(id, Level::Warning, "tamaño", format!("{}: mide menos de 0,05 studs; revisa la escala de importación", n.name));
    }
    let p = profile(doc, id);
    if n.class == "Part" {
        return;
    }
    let shown = match ctx.meshes.shown(ctx.project, n, p) {
        Ok(s) => s,
        Err(e) => {
            o.add(id, Level::Error, "malla", format!("{}: {e}", n.name));
            return;
        }
    };
    for f in shown.mesh.diagnose() {
        let count = f.faces.len();
        let x = match f.issue {
            Issue::Empty => o.add(id, Level::Error, "malla", format!("{}: la malla no tiene caras", n.name)),
            Issue::TooManyTriangles => {
                let t = shown.mesh.triangles.len();
                let d = (num(n, "Detail") * MAX_TRIANGLES as f64 * 0.97 / t as f64).max(0.01);
                o.add(id, Level::Error, "triángulos", format!("{}: {t} triángulos; Roblox admite {MAX_TRIANGLES} por malla", n.name))
                    .fix("Reducir el detalle", set(id, "Detail", Value::Number((d * 1000.0).floor() / 1000.0)))
            }
            Issue::Degenerate => o.add(id, Level::Warning, "degenerados", format!("{}: {count} caras sin área", n.name)).fix("Quitarlas", set(id, "Clean", Value::Bool(true))),
            Issue::MissingNormals => o.add(id, Level::Warning, "normales", format!("{}: no tiene normales", n.name)).fix("Recalcularlas (45°)", set(id, "Smooth", Value::Number(45.0))),
            Issue::MissingUvs => {
                let textured = surface(doc, n).is_some();
                if !textured {
                    continue;
                }
                o.add(id, Level::Error, "uv", format!("{}: tiene texturas pero no UV", n.name)).fix("Proyectar UV", set(id, "BoxUv", Value::Number(4.0)))
            }
            Issue::OpenEdges => {
                if flag(n, "DoubleSided") {
                    continue;
                }
                o.add(id, Level::Warning, "bordes", format!("{}: superficie abierta ({count} caras en el borde); por detrás no se verá", n.name)).fix("Doble cara", set(id, "DoubleSided", Value::Bool(true)))
            }
        };
        x.faces = f.faces;
    }
    let m = &shown.mesh;
    let opposite: Vec<usize> = if m.normals.is_empty() {
        Vec::new()
    } else {
        (0..m.triangles.len()).filter(|f| m.triangles[*f].iter().map(|i| Vec3::from(m.normals[*i as usize])).sum::<Vec3>().dot(m.face_normal(m.triangles[*f])) < -0.1).collect()
    };
    if opposite.len() * 2 > m.triangles.len() {
        o.add(id, Level::Warning, "orientación", format!("{}: las normales miran hacia dentro", n.name)).fix("Recalcular normales", set(id, "Smooth", Value::Number(45.0)));
    } else if !opposite.is_empty() {
        let m = format!("{}: {} caras con la normal al revés", n.name, opposite.len());
        o.add(id, Level::Warning, "orientación", m).fix("Recalcular normales", set(id, "Smooth", Value::Number(45.0))).faces = opposite;
    }
    if m.diagnose().iter().all(|f| f.issue != Issue::OpenEdges) {
        let vol: f32 = m.triangles.iter().map(|t| m.pos(t[0]).dot(m.pos(t[1]).cross(m.pos(t[2])))).sum();
        if vol < 0.0 {
            o.add(id, Level::Warning, "caras", format!("{}: las caras miran hacia dentro", n.name)).fix("Invertir caras", set(id, "Flip", Value::Bool(!flag(n, "Flip"))));
        }
    }
    let skins = n.children.iter().filter(|c| doc.get(c).is_some_and(|c| c.class == "SurfaceAppearance")).count();
    if skins > 1 {
        o.add(id, Level::Error, "material", format!("{}: {skins} materiales; una malla admite uno", n.name));
    }
    let Some(s) = surface(doc, n) else { return };
    for (f, _) in MAPS {
        if let Err(e) = texture_file(ctx, s, f, p) {
            o.add(&s.id, Level::Error, "textura", format!("{}: {e}", s.name));
        }
    }
    if let Some(i) = ctx.images.get(ctx.project, &get(s, "ColorFile")) {
        let see = i.pixels().any(|p| p[3] < 250);
        if see && get(s, "AlphaMode") == "Overlay" {
            o.add(&s.id, Level::Warning, "alfa", format!("{}: la textura tiene transparencia, pero se mezcla con el color de la pieza", s.name))
                .fix("Usar como transparencia", set(&s.id, "AlphaMode", Value::enum_item("AlphaMode", "Transparency")));
        }
    }
    if let Some(i) = ctx.images.get(ctx.project, &get(s, "NormalFile")) {
        let blue = i.pixels().step_by(97).map(|p| p[2] as u64).sum::<u64>() / (i.pixels().step_by(97).count().max(1) as u64);
        if blue < 140 {
            o.add(&s.id, Level::Warning, "normales", format!("{}: el mapa de normales no parece tangente (poco azul)", s.name));
        }
    }
}

fn contract(doc: &Document, ctx: &Ctx, id: &NodeId, o: &mut Out) {
    let n = &doc.nodes[id];
    let p = profile(doc, id);
    let s = stats(doc, ctx, id, p);
    let over = |limit: f64, v: f64| limit > 0.0 && v > limit;
    let (tri, count, side, mem) = (num(n, "MaxTriangles"), num(n, "MaxParts"), num(n, "MaxTexture"), num(n, "MaxMemory"));
    if over(tri, s.triangles as f64) {
        let k = tri / s.triangles as f64 * 0.95;
        let cut: Vec<Command> =
            parts(doc, id).iter().filter(|i| doc.nodes[*i].class == "MeshPart").map(|i| set(i, "Detail", Value::Number(((num(&doc.nodes[i], "Detail") * k).max(0.01) * 1000.0).floor() / 1000.0))).collect();
        let f = o.add(id, Level::Error, "presupuesto", format!("{}: {} triángulos; el contrato admite {tri:.0}", n.name, s.triangles));
        if !cut.is_empty() {
            f.fix("Reducir el detalle de sus mallas", group("Ajustar al presupuesto", cut));
        }
    }
    if over(count, s.parts as f64) {
        o.add(id, Level::Error, "presupuesto", format!("{}: {} piezas; el contrato admite {count:.0}", n.name, s.parts));
    }
    if over(side, s.max_side as f64) {
        let f = o.add(id, Level::Error, "texturas", format!("{}: texturas de {} px; el contrato admite {side:.0}", n.name, s.max_side));
        if let Some(q) = crate::scene::PROFILES.iter().rev().find(|q| q.side as f64 <= side) {
            f.fix("Usar un perfil que cumple", set(id, "Profile", Value::enum_item("ScnProfile", q.name)));
        }
    }
    let mb = s.memory() as f64 / (1024.0 * 1024.0);
    if over(mem, mb) {
        o.add(id, Level::Error, "memoria", format!("{}: {mb:.1} MB; el contrato admite {mem:.1}", n.name));
    }
    let max = v3(vec3(n, "MaxSize"));
    let size = Vec3::from(s.size);
    let k = (0..3).filter(|i| max[*i] > 0.0 && size[*i] > max[*i] + 1e-3).map(|i| max[i] / size[i]).reduce(f32::min);
    if let Some(k) = k {
        let f = o.add(id, Level::Error, "tamaño", format!("{}: mide {:.1} × {:.1} × {:.1}; el contrato admite {:.1} × {:.1} × {:.1}", n.name, size.x, size.y, size.z, max.x, max.y, max.z));
        if let Ok(c) = ops::scale(doc, std::slice::from_ref(id), k) {
            f.fix("Escalar para que quepa", c);
        }
    }
    let want = get(n, "Pivot");
    if want != "Libre" {
        if let Some(to) = ops::pivot_at(doc, id, &want) {
            let off = world(doc, id).p.distance(to.p);
            if off > 0.01 {
                let f = o.add(id, Level::Error, "pivote", format!("{}: el pivote está a {off:.2} studs de {}", n.name, if want == "Base" { "la base" } else { "el centro" }));
                if let Ok(c) = ops::set_pivot(doc, id, to) {
                    f.fix("Mover el pivote", c);
                }
            }
        }
    }
    let want = get(n, "Collision");
    if want != "Libre" {
        for i in parts(doc, id) {
            let m = &doc.nodes[&i];
            let collide = flag(m, "CanCollide");
            if want == "Ninguna" {
                if collide {
                    o.add(&i, Level::Error, "colisión", format!("{}: el contrato pide que no colisione", m.name)).fix("Quitar colisión", set(&i, "CanCollide", Value::Bool(false)));
                }
            } else if collide && m.class == "MeshPart" && get(m, "CollisionFidelity") != want {
                o.add(&i, Level::Error, "colisión", format!("{}: colisión {}, el contrato pide {want}", m.name, get(m, "CollisionFidelity")))
                    .fix("Cambiar colisión", set(&i, "CollisionFidelity", Value::enum_item("CollisionFidelity", &want)));
            }
        }
    }
    for i in parts(doc, id).into_iter().filter(|i| doc.nodes[i].class == "MeshPart") {
        let m = &doc.nodes[&i];
        let Ok(s) = ctx.meshes.shown(ctx.project, m, p) else {
            continue;
        };
        if s.mesh.skin.is_none() {
            continue;
        }
        let off = crate::skin::problems(doc, &i, &s.mesh, crate::scene::scale_of(m, &s.mesh));
        if let Some(first) = off.first() {
            o.add(&i, Level::Warning, "piel", format!("{}: {first}{}", m.name, if off.len() > 1 { format!(" (y {} más)", off.len() - 1) } else { String::new() }));
        }
        if num(m, "Detail") < 1.0 || p.ratio < 1.0 || flag(m, "Clean") || num(m, "BoxUv") > 0.0 || get(m, "Mirror") != "None" {
            o.add(&i, Level::Warning, "piel", format!("{}: una malla con piel no se simplifica ni se modifica", m.name));
        }
    }
    let sockets: Vec<String> = doc.subtree(id).iter().filter(|i| doc.nodes[*i].class == "Attachment").map(|i| doc.nodes[i].name.clone()).collect();
    for name in get(n, "Sockets").split(',').map(str::trim).filter(|s| !s.is_empty()) {
        if sockets.iter().any(|s| s == name) {
            continue;
        }
        let f = o.add(id, Level::Error, "sockets", format!("{}: falta el socket {name}", n.name));
        let intent = creativity_graphics::spatial::INTENTS.iter().find(|i| ops::socket_name(i) == name).copied().unwrap_or("Libre");
        if let Ok((new, c)) = ops::socket(doc, id, intent) {
            f.fix("Crearlo", group("Crear socket", vec![c, Command::Rename { id: new, name: name.into() }]));
        }
    }
    let x = Xf::from(cframe(n, "CFrame"));
    if bounds(doc, std::slice::from_ref(id), x).is_none() {
        o.add(id, Level::Warning, "vacío", format!("{}: no tiene piezas", n.name));
    }
}

/// Errors a command would add, seen before it changes anything.
pub fn new_errors(doc: &Document, ctx: &Ctx, root: &NodeId, command: &Command) -> Result<Vec<Finding>, String> {
    let key = |f: &Finding| (f.node.clone(), f.rule);
    let before: std::collections::BTreeSet<_> = check(doc, ctx, root).iter().filter(|f| f.level == Level::Error).map(key).collect();
    let mut d = doc.clone();
    creativity_commands::expand(&d, command.clone()).and_then(|c| c.apply(&mut d)).map_err(|e| e.to_string())?;
    Ok(check(&d, ctx, root).into_iter().filter(|f| f.level == Level::Error && !before.contains(&key(f))).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Mesh;
    use crate::scene::testing::*;
    use crate::scene::Meshes;
    use crate::shape::primitive;
    use creativity_document::Node;
    use creativity_graphics::render::Images;

    fn rules(v: &[Finding]) -> Vec<&'static str> {
        let mut r: Vec<_> = v.iter().map(|f| f.rule).collect();
        r.sort();
        r.dedup();
        r
    }

    fn mesh_part(name: &str, mesh: &str) -> Node {
        size(Node::new("MeshPart", name), 4.0, 4.0, 4.0).prop("Mesh", Value::String(mesh.into()))
    }

    #[test]
    fn every_fix_removes_its_finding_and_undoes() {
        let (images, meshes) = (Images::default(), Meshes::default());
        let ctx = Ctx { project: None, images: &images, meshes: &meshes };
        let mut bad = primitive("Ball");
        bad.triangles.remove(5);
        bad.triangles.push([0, 0, 0]);
        bad.uvs.clear();
        bad.normals.clear();
        meshes.insert("bad", bad);
        let mut inside = primitive("Block");
        inside.flip();
        meshes.insert("inside", inside);
        images.insert("c.png", image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 100])));
        let mut d = doc();
        let m = add(
            &mut d,
            None,
            Node::new("Model", "M")
                .prop("MaxTriangles", Value::Number(700.0))
                .prop("MaxSize", Value::Vector3(creativity_core::Vector3::new(5.0, 0.0, 0.0)))
                .prop("Pivot", Value::enum_item("ScnPivot", "Base"))
                .prop("Collision", Value::enum_item("ScnCollision", "Hull"))
                .prop("Sockets", Value::String("RightGripAttachment, Punta".into())),
        );
        let a = add(&mut d, Some(&m), mesh_part("A", "bad"));
        add(&mut d, Some(&a), Node::new("SurfaceAppearance", "S").prop("ColorFile", Value::String("c.png".into())));
        add(&mut d, Some(&m), at(mesh_part("B", "inside"), 9.0, 0.0, 0.0));
        let start = check(&d, &ctx, &m);
        assert_eq!(rules(&start), ["alfa", "bordes", "caras", "colisión", "degenerados", "normales", "pivote", "presupuesto", "sockets", "tamaño", "uv"]);
        assert_eq!(start.iter().find(|f| f.rule == "degenerados").unwrap().faces.len(), 1);
        let original = d.clone();
        let mut undo = Vec::new();
        for _ in 0..40 {
            let Some((_, c)) = check(&d, &ctx, &m).into_iter().find_map(|f| f.fix) else {
                break;
            };
            undo.push(c.apply(&mut d).unwrap());
        }
        let end = check(&d, &ctx, &m);
        assert!(end.is_empty(), "{end:?}");
        undo.into_iter().rev().for_each(|c| drop(c.apply(&mut d).unwrap()));
        assert_eq!(d.nodes, original.nodes);
    }

    #[test]
    fn violations_are_seen_before_overwriting() {
        let (images, meshes) = (Images::default(), Meshes::default());
        let ctx = Ctx { project: None, images: &images, meshes: &meshes };
        meshes.insert("ok", primitive("Block"));
        let mut heavy = Mesh::default();
        for i in 0..70 {
            let mut b = primitive("Ball");
            b.positions.iter_mut().for_each(|p| p[0] += i as f32 * 2.0);
            heavy.append(&b);
        }
        meshes.insert("heavy", heavy);
        let mut d = doc();
        let m = add(&mut d, None, Node::new("Model", "M"));
        let a = add(&mut d, Some(&m), mesh_part("A", "ok"));
        assert!(check(&d, &ctx, &m).is_empty());
        let c = set(&a, "Mesh", Value::String("heavy".into()));
        let e = new_errors(&d, &ctx, &m, &c).unwrap();
        assert_eq!(rules(&e), ["triángulos"]);
        assert_eq!(d.nodes[&a].get("Mesh").unwrap().as_str(), Some("ok"), "nothing changed");
        let gone = set(&a, "Mesh", Value::String("nope".into()));
        assert_eq!(rules(&new_errors(&d, &ctx, &m, &gone).unwrap()), ["malla"]);
    }
}
