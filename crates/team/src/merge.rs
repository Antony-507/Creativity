//! Three-way merge of a document at property level (plan §15: revisions by
//! property and visible conflicts, no CRDT). `base` is what both sides last
//! agreed on; `theirs` is the shared version; `mine` is this copy.

use creativity_commands::Command;
use creativity_core::{NodeId, Value};
use creativity_document::{Document, Node};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub node: NodeId,
    pub name: String,
    /// Property name, or `#name`, `#parent`, `#meta`, `#deleted`, `#design`.
    pub key: String,
    pub mine: String,
    pub theirs: String,
}

#[derive(Debug, Default)]
pub struct Merge {
    /// One undo step, `None` when nothing comes in.
    pub command: Option<Command>,
    pub conflicts: Vec<Conflict>,
    pub incoming: usize,
}

fn show(v: Option<&Value>) -> String {
    v.map(|v| serde_json::to_string(v).unwrap_or_default()).unwrap_or_else(|| "(sin valor)".into())
}

fn depth(d: &Document, id: &NodeId) -> usize {
    let mut n = 0;
    let mut at = d.get(id).and_then(|n| n.parent.clone());
    while let Some(p) = at {
        n += 1;
        at = d.get(&p).and_then(|n| n.parent.clone());
    }
    n
}

/// `take`: conflicts (node, key) where the shared value wins.
pub fn merge(base: &Document, mine: &Document, theirs: &Document, take: &BTreeSet<(NodeId, String)>) -> Merge {
    let mut out = Merge::default();
    let mut creates = Vec::new();
    let mut later = Vec::new();
    let mut deletes = Vec::new();
    let wins = |id: &NodeId, key: &str| take.contains(&(id.clone(), key.to_string()));
    let ids: BTreeSet<&NodeId> = base.nodes.keys().chain(mine.nodes.keys()).chain(theirs.nodes.keys()).collect();
    let conflict = |out: &mut Merge, n: &Node, key: &str, m: String, t: String| {
        out.conflicts.push(Conflict { node: n.id.clone(), name: n.name.clone(), key: key.into(), mine: m, theirs: t });
    };
    for id in ids {
        let (b, m, t) = (base.get(id), mine.get(id), theirs.get(id));
        if b == t && b.is_some() {
            continue;
        }
        match (b, m, t) {
            (_, None, Some(t)) if b.is_none() => creates.push(t.clone()),
            (Some(b), Some(m), None) => {
                if m == b || wins(id, "#deleted") {
                    deletes.push(id.clone());
                } else {
                    conflict(&mut out, m, "#deleted", "editado aquí".into(), "borrado en el equipo".into());
                }
            }
            (Some(b), None, Some(t)) => {
                if wins(id, "#deleted") {
                    creates.push(t.clone());
                } else if b != t {
                    conflict(&mut out, t, "#deleted", "borrado aquí".into(), "editado en el equipo".into());
                }
            }
            (b, Some(m), Some(t)) => {
                let empty = Node::new(&t.class, &t.name);
                let b = b.unwrap_or(&empty);
                if t.name != b.name && t.name != m.name {
                    if m.name == b.name || wins(id, "#name") {
                        later.push(Command::Rename { id: id.clone(), name: t.name.clone() });
                    } else {
                        conflict(&mut out, m, "#name", m.name.clone(), t.name.clone());
                    }
                }
                if t.parent != b.parent && t.parent != m.parent {
                    if m.parent == b.parent || wins(id, "#parent") {
                        later.push(Command::Reparent { id: id.clone(), parent: t.parent.clone(), index: None });
                    } else {
                        conflict(&mut out, m, "#parent", format!("{:?}", m.parent), format!("{:?}", t.parent));
                    }
                }
                if t.meta != b.meta && t.meta != m.meta {
                    if m.meta == b.meta || wins(id, "#meta") {
                        later.push(Command::SetMeta { id: id.clone(), meta: t.meta.clone() });
                    } else {
                        conflict(&mut out, m, "#meta", "ajustes del editor de aquí".into(), "ajustes del editor del equipo".into());
                    }
                }
                let keys: BTreeSet<&String> = b.properties.keys().chain(m.properties.keys()).chain(t.properties.keys()).collect();
                for k in keys {
                    let (bv, mv, tv) = (b.properties.get(k), m.properties.get(k), t.properties.get(k));
                    if tv == bv || tv == mv {
                        continue;
                    }
                    if mv == bv || wins(id, k) {
                        later.push(Command::SetProperty { id: id.clone(), property: k.clone(), value: tv.cloned() });
                    } else {
                        conflict(&mut out, m, k, show(mv), show(tv));
                    }
                }
            }
            _ => {}
        }
    }
    let mut cmds = Vec::new();
    // Parents before children; a deleted parent takes its children along.
    creates.sort_by_key(|n| depth(theirs, &n.id));
    for n in creates {
        let mut n = n;
        n.children.clear();
        let parent = n.parent.clone().filter(|p| mine.get(p).is_some() || theirs.get(p).is_some());
        n.parent = None;
        cmds.push(Command::CreateNode { node: n, parent, index: None });
    }
    cmds.extend(later);
    let gone: BTreeSet<NodeId> = deletes.iter().cloned().collect();
    for id in deletes {
        let parent_gone = mine.get(&id).and_then(|n| n.parent.clone()).is_some_and(|p| gone.contains(&p));
        if !parent_gone {
            cmds.push(Command::DeleteNode { id });
        }
    }
    if theirs.design != base.design && theirs.design != mine.design {
        if mine.design == base.design || wins(&NodeId::from_raw("#design"), "#design") {
            cmds.push(Command::SetDesign { design: theirs.design.clone() });
        } else {
            out.conflicts.push(Conflict { node: NodeId::from_raw("#design"), name: "Diseño".into(), key: "#design".into(), mine: "tokens de aquí".into(), theirs: "tokens del equipo".into() });
        }
    }
    out.incoming = cmds.len();
    if !cmds.is_empty() {
        out.command = Some(Command::Group { label: "Traer cambios del equipo".into(), commands: cmds });
    }
    out
}

/// Nodes that differ between two versions (for locks).
pub fn touched(base: &Document, mine: &Document) -> BTreeSet<NodeId> {
    let ids: BTreeSet<&NodeId> = base.nodes.keys().chain(mine.nodes.keys()).collect();
    ids.into_iter().filter(|id| base.get(id) != mine.get(id)).cloned().collect()
}

