//! Two members on one shared folder: publish, pull with a property merge,
//! conflicts kept visible, locks and comments.

use creativity_commands::{expand, Command, History};
use creativity_core::{ProjectId, Value};
use creativity_document::{Document, Node, Project};
use creativity_team::Team;
use std::collections::BTreeSet;
use std::path::PathBuf;

fn tmp(tag: &str) -> PathBuf {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
    std::env::temp_dir().join(format!("crt-team-{tag}-{t:x}"))
}

/// Apply a command to the first document and save, as a session would.
fn edit(dir: &std::path::Path, c: Command) {
    let p = Project::open(dir).unwrap();
    let mut d = p.first_document().unwrap();
    let c = expand(&d, c).unwrap();
    History::new().execute(&mut d, c).unwrap();
    p.save_document(&d).unwrap();
}

fn doc(dir: &std::path::Path) -> Document {
    Project::open(dir).unwrap().first_document().unwrap()
}

fn pull(t: &mut Team, dir: &std::path::Path, take: &BTreeSet<(creativity_core::NodeId, String)>) -> Vec<creativity_team::Conflict> {
    let mut p = Project::open(dir).unwrap();
    let mut conflicts = vec![];
    for pl in t.plan_pull(&p, take).unwrap() {
        if let Some(d) = &pl.added {
            creativity_team::add_document(&mut p, d).unwrap();
        } else if let Some(c) = pl.merge.command {
            edit(dir, c);
        }
        conflicts.extend(pl.merge.conflicts);
        t.pulled(&pl.id).unwrap();
    }
    conflicts
}

fn text(d: &Document, name: &str) -> Value {
    d.find_by_name(name).unwrap().get("Text").cloned().unwrap()
}

#[test]
fn two_members_publish_pull_merge_lock_and_comment() {
    let (a, b, hub) = (tmp("ana"), tmp("beto"), tmp("hub"));
    let mut p = Project::create(&a, "Juego").unwrap();
    let mut d = Document::new_ui(p.manifest.project_id.clone(), "HUD");
    let gui = Node::new("ScreenGui", "Gui");
    let gid = gui.id.clone();
    d.insert(gui, None, None).unwrap();
    for n in ["Titulo", "Puntos"] {
        let mut l = Node::new("TextLabel", n);
        l.properties.insert("Text".into(), Value::String(n.into()));
        d.insert(l, Some(gid.clone()), None).unwrap();
    }
    p.add_document(&d).unwrap();
    let _ = ProjectId::new();

    let mut ana = Team::init(&p, &hub, "Ana").unwrap();
    let mut beto = Team::clone_into(&hub, &b, "Beto").unwrap();
    assert_eq!(doc(&b).nodes, doc(&a).nodes, "the clone has the same document");
    assert_eq!(ana.log().unwrap().len(), 1);

    // Different properties: both survive.
    let title = doc(&a).find_by_name("Titulo").unwrap().id.clone();
    let points = doc(&a).find_by_name("Puntos").unwrap().id.clone();
    let set = |id: &creativity_core::NodeId, v: &str| Command::SetProperty { id: id.clone(), property: "Text".into(), value: Some(Value::String(v.into())) };
    edit(&a, set(&title, "Tienda"));
    edit(&b, set(&points, "0 monedas"));
    ana.publish(&Project::open(&a).unwrap(), "título").unwrap();
    let late = beto.publish(&Project::open(&b).unwrap(), "puntos");
    assert!(late.unwrap_err().contains("trae los cambios primero"), "nobody overwrites a newer publication");
    assert!(pull(&mut beto, &b, &BTreeSet::new()).is_empty());
    assert_eq!(text(&doc(&b), "Titulo"), Value::String("Tienda".into()));
    assert_eq!(text(&doc(&b), "Puntos"), Value::String("0 monedas".into()), "the local change is kept");
    beto.publish(&Project::open(&b).unwrap(), "puntos").unwrap();
    assert!(pull(&mut ana, &a, &BTreeSet::new()).is_empty());
    assert_eq!(text(&doc(&a), "Puntos"), Value::String("0 monedas".into()));

    // Same property, different values: a visible conflict, the local value stays.
    edit(&a, set(&title, "Tienda VIP"));
    edit(&b, set(&title, "Mercado"));
    ana.publish(&Project::open(&a).unwrap(), "vip").unwrap();
    let c = pull(&mut beto, &b, &BTreeSet::new());
    assert_eq!(c.len(), 1);
    assert_eq!((c[0].name.as_str(), c[0].key.as_str()), ("Titulo", "Text"));
    assert_eq!(text(&doc(&b), "Titulo"), Value::String("Mercado".into()));

    // A new object and a deletion travel too.
    let mut extra = Node::new("TextLabel", "Aviso");
    extra.properties.insert("Text".into(), Value::String("¡Oferta!".into()));
    edit(&b, Command::CreateNode { node: extra, parent: Some(gid.clone()), index: None });
    beto.publish(&Project::open(&b).unwrap(), "aviso y mercado").unwrap();
    pull(&mut ana, &a, &BTreeSet::new());
    let da = doc(&a);
    assert_eq!(text(&da, "Aviso"), Value::String("¡Oferta!".into()));
    assert_eq!(text(&da, "Titulo"), Value::String("Mercado".into()), "Ana had nothing new: Beto's value comes in");
    da.check_integrity().unwrap();

    // Locks: Beto cannot publish a change to what Ana claimed.
    ana.lock(&doc(&a), &points).unwrap();
    assert!(beto.lock(&doc(&b), &points).unwrap_err().contains("Ana"));
    edit(&b, set(&points, "99"));
    assert!(beto.publish(&Project::open(&b).unwrap(), "x").unwrap_err().contains("bloqueado por Ana"));
    assert_eq!(ana.unlock(None).unwrap(), 1);
    beto.publish(&Project::open(&b).unwrap(), "x").unwrap();

    // Comments on an object.
    let c = ana.comment(&doc(&a), Some(&title), "¿Mercado o Tienda?").unwrap();
    assert_eq!(beto.comments().unwrap()[0].text, "¿Mercado o Tienda?");
    beto.resolve(&c.id).unwrap();
    assert!(ana.comments().unwrap()[0].resolved);
    assert!(ana.log().unwrap().len() >= 5);
    assert!(Team::clone_into(&hub, &b, "Otro").is_err(), "never over an existing project");
    for d in [a, b, hub] {
        std::fs::remove_dir_all(d).ok();
    }
}
