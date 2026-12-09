//! Bring an interface read from elsewhere (a Rojo project) into the open
//! document as one undoable change. Objects are matched by id: new ones are
//! created, changed names, parents and properties are updated. Objects that
//! only exist here are listed and kept: nothing is deleted without asking.

use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::Document;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Merge {
    pub created: usize,
    pub changed: usize,
    /// Objects under the imported interfaces that the import does not have.
    pub only_here: Vec<String>,
}

/// Values equal once read back from a file (numbers are stored as 32 bits).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x - y).abs() <= 1e-4 * x.abs().max(1.0),
        (Value::Color3(x), Value::Color3(y)) => (x.r - y.r).abs() < 1e-4 && (x.g - y.g).abs() < 1e-4 && (x.b - y.b).abs() < 1e-4,
        _ => a == b,
    }
}

pub fn merge(current: &Document, imported: &Document) -> (Option<Command>, Merge) {
    let mut commands = Vec::new();
    let mut report = Merge::default();
    let mut known: std::collections::HashSet<NodeId> = current.nodes.keys().cloned().collect();
    for id in imported.walk() {
        let n = &imported.nodes[&id];
        let parent = n.parent.clone().filter(|p| known.contains(p));
        match current.get(&id) {
            None => {
                let mut node = n.clone();
                node.children.clear();
                node.parent = None;
                commands.push(Command::CreateNode { node, parent, index: None });
                known.insert(id.clone());
                report.created += 1;
            }
            Some(c) => {
                let before = commands.len();
                if c.name != n.name {
                    commands.push(Command::Rename { id: id.clone(), name: n.name.clone() });
                }
                if c.parent != parent && (parent.is_some() || n.parent.is_none()) {
                    commands.push(Command::Reparent { id: id.clone(), parent: parent.clone(), index: None });
                }
                for (k, v) in &n.properties {
                    if !c.properties.get(k).is_some_and(|old| same(old, v)) {
                        commands.push(Command::SetProperty { id: id.clone(), property: k.clone(), value: Some(v.clone()) });
                    }
                }
                for (k, old) in &c.properties {
                    // References do not travel through files: they stay as they are.
                    if !n.properties.contains_key(k) && !matches!(old, Value::Ref(_)) {
                        commands.push(Command::SetProperty { id: id.clone(), property: k.clone(), value: None });
                    }
                }
                if commands.len() > before {
                    report.changed += 1;
                }
            }
        }
    }
    for root in imported.roots.iter().filter(|r| current.contains(r)) {
        let mut stack = vec![root.clone()];
        while let Some(i) = stack.pop() {
            let Some(c) = current.get(&i) else { continue };
            if !imported.contains(&i) {
                report.only_here.push(c.name.clone());
            }
            stack.extend(c.children.iter().cloned());
        }
    }
    let cmd = (!commands.is_empty()).then(|| Command::Group { label: format!("Importar {}", imported.name), commands });
    (cmd, report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::ProjectId;
    use creativity_document::Node;

    #[test]
    fn an_import_creates_updates_and_never_deletes() {
        let mut cur = creativity_roblox::hud_template(ProjectId::new());
        let mut imp = cur.clone();
        let label = imp.find_by_name("HealthLabel").unwrap().id.clone();
        imp.get_mut(&label).unwrap().properties.insert("Text".into(), Value::String("Vida".into()));
        let bar = imp.find_by_name("HealthBar").unwrap().id.clone();
        imp.insert(Node::new("TextLabel", "Escudo"), Some(bar.clone()), None).unwrap();
        // Read back from a file: 0.2 became 0.2 in 32 bits, which is not a change.
        if let Some(Value::Number(t)) = imp.get_mut(&bar).unwrap().properties.get_mut("BackgroundTransparency") {
            *t = (*t as f32) as f64;
        }
        let fill = cur.find_by_name("Fill").unwrap().id.clone();
        let mut gone = imp.clone();
        gone.nodes.retain(|k, _| k != &fill);
        gone.get_mut(&bar).unwrap().children.retain(|c| c != &fill);
        let (cmd, r) = merge(&cur, &gone);
        assert_eq!((r.created, r.changed, r.only_here.clone()), (1, 1, vec!["Fill".to_string()]));
        cmd.unwrap().apply(&mut cur).unwrap();
        assert_eq!(cur.get(&label).unwrap().get("Text"), Some(&Value::String("Vida".into())));
        assert!(cur.find_by_name("Escudo").is_some() && cur.contains(&fill), "nothing is deleted");
        let (again, r) = merge(&cur, &gone);
        assert!(again.is_none() && r.created == 0 && r.changed == 0, "importing twice changes nothing");
    }
}
