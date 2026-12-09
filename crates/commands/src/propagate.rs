//! Expands a command so component instances and token bindings follow it.
//! The result is a plain group: it undoes, redoes and replays as one step.
// ponytail: works on a clone and scans every node per follower lookup; index
// `source` if documents reach thousands of nodes.

use crate::Command;
use creativity_core::{Error, NodeId, Result, Value};
use creativity_document::{Document, NodeMeta};
use std::collections::BTreeSet;

/// Properties of an instance root that place it and never follow the main.
pub const PLACEMENT: &[&str] = &["Position", "AnchorPoint", "LayoutOrder", "ZIndex", "Visible", "Enabled", "DisplayOrder", "CFrame"];

pub fn expand(doc: &Document, cmd: Command) -> Result<Command> {
    let linked = |m: &NodeMeta| m.component.is_some() || m.source.is_some() || !m.bindings.is_empty();
    if !matches!(cmd, Command::Group { .. }) && !doc.nodes.values().any(|n| linked(&n.meta)) {
        return Ok(cmd);
    }
    let label = cmd.label();
    let mut x = Expander { doc: doc.clone(), out: Vec::new(), copies: BTreeSet::new() };
    x.command(cmd)?;
    Ok(if x.out.len() == 1 { x.out.remove(0) } else { Command::Group { label, commands: x.out } })
}

struct Expander {
    doc: Document,
    out: Vec<Command>,
    /// Copies this expansion made inside instances.
    copies: BTreeSet<NodeId>,
}

impl Expander {
    fn push(&mut self, c: Command) -> Result<()> {
        c.clone().apply(&mut self.doc)?;
        self.out.push(c);
        Ok(())
    }

    fn followers(&self, id: &NodeId) -> Vec<NodeId> {
        self.doc.nodes.values().filter(|n| n.meta.source.as_ref() == Some(id)).map(|n| n.id.clone()).collect()
    }

    fn all_followers(&self, id: &NodeId) -> Vec<NodeId> {
        let mut seen = BTreeSet::from([id.clone()]);
        let mut out = Vec::new();
        let mut todo = vec![id.clone()];
        while let Some(n) = todo.pop() {
            for f in self.followers(&n) {
                if seen.insert(f.clone()) {
                    out.push(f.clone());
                    todo.push(f);
                }
            }
        }
        out
    }

    fn is_main(&self, id: &NodeId) -> bool {
        self.doc.get(id).is_some_and(|n| n.meta.component.is_some())
    }

    fn edit_meta(&mut self, id: &NodeId, f: impl FnOnce(&mut NodeMeta)) -> Result<()> {
        let Some(n) = self.doc.get(id) else {
            return Ok(());
        };
        let mut meta = n.meta.clone();
        f(&mut meta);
        if meta != n.meta {
            self.push(Command::SetMeta { id: id.clone(), meta })?;
        }
        Ok(())
    }

    fn command(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::Group { commands, .. } => commands.into_iter().try_for_each(|c| self.command(c)),
            Command::SetProperty { id, property, value } => {
                self.mark_override(&id, &property, |main| main.properties.get(&property) == value.as_ref())?;
                self.set(&id, &property, &value)?;
                self.follow_property(&id, &property, &value, &mut BTreeSet::new())
            }
            Command::Rename { id, name } => {
                self.mark_override(&id, "Name", |main| main.name == name)?;
                self.push(Command::Rename { id: id.clone(), name: name.clone() })?;
                for f in self.all_followers(&id) {
                    let skip = self.doc.nodes[&f].meta.overrides.contains("Name") || self.doc.nodes[&f].meta.source.as_ref().is_some_and(|s| self.is_main(s));
                    if !skip {
                        self.push(Command::Rename { id: f, name: name.clone() })?;
                    }
                }
                Ok(())
            }
            Command::CreateNode { node, parent, index } => {
                if let (Some(s), Some(p)) = (&node.meta.source, &parent) {
                    self.refuse_cycle(&self.lineage(s), p)?;
                }
                // Restoring an instance's own node (e.g. replaying an inverse)
                // replaces the copy made when its main came back.
                let same = |c: &&NodeId| self.copies.contains(*c) && self.doc.nodes[*c].meta.source == node.meta.source;
                if let Some(c) = parent.as_ref().and_then(|p| self.doc.children_of(Some(p)).iter().find(same)).cloned() {
                    self.push(Command::DeleteNode { id: c })?;
                }
                let (id, was) = (node.id.clone(), parent.clone());
                self.push(Command::CreateNode { node, parent, index })?;
                match was {
                    Some(p) => self.follow_create(&id, &p, index),
                    None => Ok(()),
                }
            }
            Command::DeleteNode { id } => {
                for n in self.doc.subtree(&id) {
                    if self.is_main(&n) {
                        self.detach_followers(&n)?;
                    }
                }
                let followers = self.all_followers(&id);
                self.push(Command::DeleteNode { id })?;
                self.delete(followers)
            }
            Command::Reparent { id, parent, index } => self.reparent(id, parent, index),
            Command::SetMeta { id, meta } => {
                let old = self.doc.get(&id).ok_or_else(|| Error::NodeNotFound(id.clone()))?.meta.clone();
                if old.component.is_some() && meta.component.is_none() {
                    self.detach_followers(&id)?;
                }
                self.push(Command::SetMeta { id: id.clone(), meta: meta.clone() })?;
                let props: BTreeSet<&String> = old.bindings.keys().chain(meta.bindings.keys()).collect();
                for p in props {
                    let token = meta.bindings.get(p).cloned();
                    if token.as_ref() == old.bindings.get(p) {
                        continue;
                    }
                    for f in self.all_followers(&id) {
                        if !self.doc.nodes[&f].meta.overrides.contains(p) {
                            self.edit_meta(&f, |m| {
                                match &token {
                                    Some(t) => m.bindings.insert(p.clone(), t.clone()),
                                    None => m.bindings.remove(p),
                                };
                            })?;
                        }
                    }
                }
                Ok(())
            }
            Command::SetDesign { design } => {
                self.push(Command::SetDesign { design })?;
                let bound: Vec<(NodeId, String, String)> = self.doc.nodes.values().flat_map(|n| n.meta.bindings.iter().map(|(p, t)| (n.id.clone(), p.clone(), t.clone()))).collect();
                for (id, property, token) in bound {
                    match self.doc.design.resolve(&token).cloned() {
                        Some(v) if self.doc.nodes[&id].get(&property) != Some(&v) => {
                            self.push(Command::SetProperty { id, property, value: Some(v) })?;
                        }
                        Some(_) => {}
                        None => self.edit_meta(&id, |m| {
                            m.bindings.remove(&property);
                        })?,
                    }
                }
                Ok(())
            }
        }
    }

    /// Set a value, dropping a token binding it no longer matches.
    fn set(&mut self, id: &NodeId, property: &str, value: &Option<Value>) -> Result<()> {
        let keep = |t: &String| self.doc.design.resolve(t) == value.as_ref();
        if self.doc.get(id).and_then(|n| n.meta.bindings.get(property)).is_some_and(|t| !keep(t)) {
            self.edit_meta(id, |m| {
                m.bindings.remove(property);
            })?;
        }
        self.push(Command::SetProperty { id: id.clone(), property: property.into(), value: value.clone() })
    }

    fn mark_override(&mut self, id: &NodeId, key: &str, same: impl FnOnce(&creativity_document::Node) -> bool) -> Result<()> {
        let Some(main) = self.doc.get(id).and_then(|n| n.meta.source.as_ref()).and_then(|s| self.doc.get(s)) else {
            return Ok(());
        };
        if main.meta.component.is_some() && (PLACEMENT.contains(&key) || key == "Name") {
            return Ok(());
        }
        let same = same(main);
        self.edit_meta(id, |m| {
            if same {
                m.overrides.remove(key);
            } else {
                m.overrides.insert(key.to_string());
            }
        })
    }

    fn follow_property(&mut self, id: &NodeId, property: &str, value: &Option<Value>, seen: &mut BTreeSet<NodeId>) -> Result<()> {
        if !seen.insert(id.clone()) || (self.is_main(id) && PLACEMENT.contains(&property)) {
            return Ok(());
        }
        for f in self.followers(id) {
            if !self.doc.nodes[&f].meta.overrides.contains(property) {
                self.set(&f, property, value)?;
                self.follow_property(&f, property, value, seen)?;
            }
        }
        Ok(())
    }

    fn follow_create(&mut self, id: &NodeId, parent: &NodeId, index: Option<usize>) -> Result<()> {
        for p in self.followers(parent) {
            // An import may have created the instance's copy itself.
            if self.doc.children_of(Some(&p)).iter().any(|c| self.doc.nodes[c].meta.source.as_ref() == Some(id)) {
                continue;
            }
            let mut node = self.doc.nodes[id].clone();
            node.id = NodeId::new();
            node.children.clear();
            node.meta.source = Some(id.clone());
            node.meta.component = None;
            node.meta.origin = None;
            node.meta.overrides.clear();
            let copy = node.id.clone();
            self.copies.insert(copy.clone());
            let len = self.doc.children_of(Some(&p)).len();
            self.push(Command::CreateNode { node, parent: Some(p.clone()), index: index.map(|i| i.min(len)) })?;
            self.follow_create(&copy, &p, index)?;
        }
        Ok(())
    }

    fn delete(&mut self, ids: Vec<NodeId>) -> Result<()> {
        for id in ids {
            // An earlier deletion may have taken it along.
            if self.doc.contains(&id) {
                self.push(Command::DeleteNode { id })?;
            }
        }
        Ok(())
    }

    /// Instances of a main that goes away become plain nodes.
    fn detach_followers(&mut self, main: &NodeId) -> Result<()> {
        for n in self.doc.subtree(main) {
            for f in self.followers(&n) {
                self.edit_meta(&f, |m| {
                    m.source = None;
                    m.overrides.clear();
                    m.variant = None;
                })?;
            }
        }
        Ok(())
    }

    /// Nearest component main at or above `id`.
    fn main_of(&self, id: Option<&NodeId>) -> Option<NodeId> {
        let mut cur = id.cloned();
        while let Some(c) = cur {
            if self.is_main(&c) {
                return Some(c);
            }
            cur = self.doc.get(&c)?.parent.clone();
        }
        None
    }

    /// The node and everything it follows.
    fn lineage(&self, id: &NodeId) -> BTreeSet<NodeId> {
        let mut out = BTreeSet::new();
        let mut cur = Some(id.clone());
        while let Some(c) = cur {
            cur = self.doc.get(&c).and_then(|n| n.meta.source.clone());
            if !out.insert(c) {
                break;
            }
        }
        out
    }

    fn refuse_cycle(&self, what: &BTreeSet<NodeId>, parent: &NodeId) -> Result<()> {
        let mut cur = Some(parent.clone());
        while let Some(c) = cur {
            if !self.lineage(&c).is_disjoint(what) {
                return Err(Error::InvalidHierarchy("un componente no puede contenerse a sí mismo".into()));
            }
            cur = self.doc.get(&c).and_then(|n| n.parent.clone());
        }
        Ok(())
    }

    fn reparent(&mut self, id: NodeId, parent: Option<NodeId>, index: Option<usize>) -> Result<()> {
        let node = self.doc.get(&id).ok_or_else(|| Error::NodeNotFound(id.clone()))?;
        let from = self.main_of(node.parent.as_ref());
        let to = self.main_of(parent.as_ref());
        if node.parent != parent {
            if let Some(p) = &parent {
                for n in self.doc.subtree(&id) {
                    self.refuse_cycle(&self.lineage(&n), p)?;
                }
            }
        }
        self.push(Command::Reparent { id: id.clone(), parent: parent.clone(), index })?;
        if from == to {
            if let (Some(main), Some(p)) = (from, parent) {
                self.follow_reparent(&id, &p, &main, index)?;
            }
            return Ok(());
        }
        if from.is_some() {
            let gone = self.all_followers(&id);
            self.delete(gone)?;
        }
        if let (Some(_), Some(_)) = (to, parent) {
            for n in self.doc.subtree(&id) {
                let p = self.doc.nodes[&n].parent.clone().expect("reparented under a main");
                self.follow_create(&n, &p, if n == id { index } else { None })?;
            }
        }
        Ok(())
    }

    /// Repeat a move inside every instance of `main`.
    fn follow_reparent(&mut self, id: &NodeId, parent: &NodeId, main: &NodeId, index: Option<usize>) -> Result<()> {
        for f in self.followers(id) {
            let mut root = Some(f.clone());
            while let Some(r) = &root {
                if self.doc.nodes[r].meta.source.as_ref() == Some(main) {
                    break;
                }
                root = self.doc.nodes[r].parent.clone();
            }
            let Some(root) = root else { continue };
            let Some(p) = self.doc.subtree(&root).into_iter().find(|n| self.doc.nodes[n].meta.source.as_ref() == Some(parent)) else {
                continue;
            };
            if p == f || self.doc.is_ancestor(&f, &p) {
                continue;
            }
            let index = index.map(|i| i.min(self.doc.children_of(Some(&p)).len()));
            self.push(Command::Reparent { id: f.clone(), parent: Some(p.clone()), index })?;
            self.follow_reparent(&f, &p, &root, index)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::History;
    use creativity_core::ProjectId;
    use creativity_document::{Component, Design, Node, Token};

    fn num(v: f64) -> Option<Value> {
        Some(Value::Number(v))
    }

    /// Gui > Main(Frame, component) > Label, plus two hand-made instances.
    fn sample() -> (Document, [NodeId; 5]) {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        let id = |s: &str| NodeId::from_raw(s);
        d.insert(Node::new("ScreenGui", "Gui").with_id("gui"), None, None).unwrap();
        let mut main = Node::new("Frame", "Card").with_id("main");
        main.meta.component = Some(Component { name: "Card".into(), ..Default::default() });
        d.insert(main, Some(id("gui")), None).unwrap();
        d.insert(Node::new("TextLabel", "Label").with_id("label").prop("TextSize", Value::Number(10.0)), Some(id("main")), None).unwrap();
        for i in ["a", "b"] {
            let mut r = Node::new("Frame", i).with_id(i);
            r.meta.source = Some(id("main"));
            d.insert(r, Some(id("gui")), None).unwrap();
            let mut l = Node::new("TextLabel", "Label").with_id(&format!("{i}l")).prop("TextSize", Value::Number(10.0));
            l.meta.source = Some(id("label"));
            d.insert(l, Some(id(i)), None).unwrap();
        }
        (d, [id("gui"), id("main"), id("label"), id("al"), id("bl")])
    }

    fn run(d: &mut Document, h: &mut History, c: Command) {
        let c = expand(d, c).unwrap();
        h.execute(d, c).unwrap();
        d.check_integrity().unwrap();
    }

    fn set(id: &NodeId, p: &str, v: Option<Value>) -> Command {
        Command::SetProperty { id: id.clone(), property: p.into(), value: v }
    }

    #[test]
    fn main_edits_reach_instances_but_not_overrides() {
        let (mut d, [_, main, label, al, bl]) = sample();
        let mut h = History::new();
        run(&mut d, &mut h, set(&bl, "TextSize", num(99.0)));
        let before = d.clone();
        // Passing through the overridden value must not capture it.
        for v in [50.0, 99.0, 30.0] {
            run(&mut d, &mut h, set(&label, "TextSize", num(v)));
        }
        assert_eq!(d.get(&al).unwrap().get("TextSize"), num(30.0).as_ref());
        assert_eq!(d.get(&bl).unwrap().get("TextSize"), num(99.0).as_ref());
        run(&mut d, &mut h, set(&main, "ZIndex", num(5.0)));
        assert_eq!(d.get(&NodeId::from_raw("a")).unwrap().get("ZIndex"), None, "placement is per instance");
        for _ in 0..4 {
            h.undo(&mut d).unwrap();
        }
        assert_eq!(d.nodes, before.nodes);
        run(&mut d, &mut h, set(&bl, "TextSize", num(10.0)));
        assert!(d.get(&bl).unwrap().meta.overrides.is_empty(), "back to the main's value follows again");
    }

    #[test]
    fn structure_changes_are_mirrored_and_undoable() {
        let (mut d, [gui, main, label, al, _]) = sample();
        let mut h = History::new();
        let start = d.clone();
        let box_ = Node::new("Frame", "Box");
        let bid = box_.id.clone();
        run(&mut d, &mut h, Command::CreateNode { node: box_, parent: Some(main.clone()), index: Some(0) });
        assert_eq!(d.nodes.values().filter(|n| n.name == "Box").count(), 3);
        run(&mut d, &mut h, Command::Reparent { id: label.clone(), parent: Some(bid.clone()), index: None });
        let p = d.get(&al).unwrap().parent.clone().unwrap();
        assert_eq!(d.get(&p).unwrap().meta.source, Some(bid.clone()));
        run(&mut d, &mut h, Command::Rename { id: label.clone(), name: "Title".into() });
        assert_eq!(d.get(&al).unwrap().name, "Title");
        run(&mut d, &mut h, Command::Reparent { id: label.clone(), parent: Some(gui), index: None });
        assert!(!d.contains(&al), "leaving the main leaves the instances");
        run(&mut d, &mut h, Command::Reparent { id: label, parent: Some(bid.clone()), index: None });
        assert_eq!(d.nodes.values().filter(|n| n.name == "Title").count(), 3);
        run(&mut d, &mut h, Command::DeleteNode { id: bid });
        assert_eq!(d.nodes.values().filter(|n| n.name == "Box" || n.name == "Title").count(), 0);
        while h.undo(&mut d).unwrap().is_some() {}
        assert_eq!(d.nodes, start.nodes);
        while h.redo(&mut d).unwrap().is_some() {}
        assert_eq!(d.nodes.values().filter(|n| n.name == "Box" || n.name == "Title").count(), 0);
    }

    #[test]
    fn replaying_the_inverse_of_a_deletion_does_not_duplicate() {
        let (mut d, [_, _, label, al, _]) = sample();
        let start = d.clone();
        let del = expand(&d, Command::DeleteNode { id: label }).unwrap();
        let inverse = del.apply(&mut d).unwrap();
        expand(&d, inverse).unwrap().apply(&mut d).unwrap();
        assert_eq!(d.nodes.keys().collect::<Vec<_>>(), start.nodes.keys().collect::<Vec<_>>());
        assert!(d.contains(&al));
    }

    #[test]
    fn deleting_the_main_detaches_instances() {
        let (mut d, [_, main, _, al, _]) = sample();
        run(&mut d, &mut History::new(), Command::DeleteNode { id: main });
        assert!(d.contains(&al));
        assert!(d.nodes.values().all(|n| n.meta.source.is_none()));
    }

    #[test]
    fn a_component_cannot_contain_itself() {
        let (mut d, [_, main, _, _, _]) = sample();
        let mut n = Node::new("Frame", "loop");
        n.meta.source = Some(main.clone());
        assert!(expand(&d, Command::CreateNode { node: n, parent: Some(main.clone()), index: None }).is_err());
        assert!(expand(&d, Command::Reparent { id: NodeId::from_raw("a"), parent: Some(main.clone()), index: None }).is_err());
        // A hand-edited file with a source loop must not hang.
        d.get_mut(&main).unwrap().meta.source = Some(NodeId::from_raw("a"));
        expand(&d, set(&main, "BackgroundTransparency", num(1.0))).unwrap();
    }

    #[test]
    fn nested_instances_follow_through() {
        let (mut d, [gui, main, label, ..]) = sample();
        let mut h = History::new();
        let mut outer = Node::new("Frame", "Outer").with_id("outer");
        outer.meta.component = Some(Component { name: "Outer".into(), ..Default::default() });
        run(&mut d, &mut h, Command::CreateNode { node: outer, parent: Some(gui.clone()), index: None });
        let mut oi = Node::new("Frame", "oi").with_id("oi");
        oi.meta.source = Some(NodeId::from_raw("outer"));
        run(&mut d, &mut h, Command::CreateNode { node: oi, parent: Some(gui), index: None });
        let mut c = Node::new("Frame", "Card").with_id("c");
        c.meta.source = Some(main);
        run(&mut d, &mut h, Command::CreateNode { node: c, parent: Some(NodeId::from_raw("outer")), index: None });
        let mut l = Node::new("TextLabel", "Label").with_id("cl").prop("TextSize", Value::Number(10.0));
        l.meta.source = Some(label.clone());
        run(&mut d, &mut h, Command::CreateNode { node: l, parent: Some(NodeId::from_raw("c")), index: None });
        run(&mut d, &mut h, set(&label, "TextSize", num(44.0)));
        assert_eq!(d.nodes.values().filter(|n| n.get("TextSize") == num(44.0).as_ref()).count(), 5);
    }

    #[test]
    fn token_change_updates_bound_properties_in_one_step() {
        let (mut d, [_, _, label, al, _]) = sample();
        let mut h = History::new();
        let mut design = Design { modes: vec!["Noche".into()], ..Default::default() };
        design.tokens.insert("t".into(), Token { values: [("Base".to_string(), Value::Number(10.0)), ("Noche".to_string(), Value::Number(20.0))].into() });
        run(&mut d, &mut h, Command::SetDesign { design: design.clone() });
        let mut meta = d.get(&label).unwrap().meta.clone();
        meta.bindings.insert("TextSize".into(), "t".into());
        run(&mut d, &mut h, Command::SetMeta { id: label.clone(), meta });
        assert!(d.get(&al).unwrap().meta.bindings.contains_key("TextSize"), "instances get the binding");
        design.mode = Some("Noche".into());
        run(&mut d, &mut h, Command::SetDesign { design: design.clone() });
        assert_eq!(d.get(&al).unwrap().get("TextSize"), num(20.0).as_ref());
        h.undo(&mut d).unwrap();
        assert_eq!(d.get(&label).unwrap().get("TextSize"), num(10.0).as_ref());
        // Editing by hand unbinds.
        run(&mut d, &mut h, set(&label, "TextSize", num(13.0)));
        assert!(d.get(&label).unwrap().meta.bindings.is_empty() && d.get(&al).unwrap().meta.bindings.is_empty());
    }

    #[test]
    fn coalesced_override_survives_redo() {
        let (mut d, [_, _, _, al, _]) = sample();
        let mut h = History::new();
        for v in [11.0, 12.0] {
            let c = expand(&d, set(&al, "TextSize", num(v))).unwrap();
            h.execute_coalesced(&mut d, c, Some("k")).unwrap();
        }
        let after = d.clone();
        h.undo(&mut d).unwrap();
        assert!(d.get(&al).unwrap().meta.overrides.is_empty());
        h.redo(&mut d).unwrap();
        assert_eq!(d.nodes, after.nodes);
    }
}
