use crate::protocol::SnapNode;
use creativity_core::{NodeId, Value};
use creativity_document::Document;
use std::collections::BTreeMap;

/// Flattened state of managed instances. `order` is parent-first.
#[derive(Clone, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Snapshot {
    pub nodes: BTreeMap<NodeId, SnapNode>,
    pub order: Vec<NodeId>,
}

/// Pseudo-properties used by the three-way merge.
pub const K_NAME: &str = "$name";
pub const K_PARENT: &str = "$parent";
pub const K_CLASS: &str = "$class";

impl Snapshot {
    /// Exportable view of a document: only allowlisted classes and properties
    /// (the fidelity report lists what is left out).
    pub fn from_document(doc: &Document) -> Self {
        let mut s = Snapshot::default();
        for id in doc.walk() {
            let n = &doc.nodes[&id];
            if creativity_roblox::class_spec(&n.class).is_none() {
                continue;
            }
            // Skip nodes whose parent was skipped.
            if let Some(p) = &n.parent {
                if !s.nodes.contains_key(p) {
                    continue;
                }
            }
            let properties = n.properties.iter().filter(|(k, v)| creativity_roblox::validate_property(&n.class, k, v).is_ok()).map(|(k, v)| (k.clone(), v.clone())).collect();
            s.order.push(id.clone());
            s.nodes.insert(id.clone(), SnapNode { node_id: id.clone(), class: n.class.clone(), name: n.name.clone(), parent_id: n.parent.clone(), properties });
        }
        let known: std::collections::BTreeSet<NodeId> = s.nodes.keys().cloned().collect();
        for n in s.nodes.values_mut() {
            n.properties.retain(|_, v| v.as_ref_id().is_none_or(|t| known.contains(t)));
        }
        s
    }

    /// Take `reference`'s exact values where Studio only rounded them.
    pub fn settle(mut self, reference: &Snapshot) -> Self {
        for (id, n) in &mut self.nodes {
            let Some(r) = reference.nodes.get(id) else {
                continue;
            };
            for (k, v) in &mut n.properties {
                if let Some(x) = r.properties.get(k).filter(|x| x.close_to(v)) {
                    *v = x.clone();
                }
            }
        }
        self
    }

    /// Build from a plugin report, re-deriving a parent-first order and
    /// dropping nodes whose parent is unknown (they become unmanaged).
    pub fn from_nodes(list: Vec<SnapNode>) -> Self {
        let mut by_id: BTreeMap<NodeId, SnapNode> = BTreeMap::new();
        for n in list {
            by_id.entry(n.node_id.clone()).or_insert(n);
        }
        let mut s = Snapshot::default();
        let mut children: BTreeMap<Option<NodeId>, Vec<NodeId>> = BTreeMap::new();
        for n in by_id.values() {
            let p = n.parent_id.clone().filter(|p| by_id.contains_key(p));
            children.entry(p).or_default().push(n.node_id.clone());
        }
        let mut stack: Vec<NodeId> = children.get(&None).cloned().unwrap_or_default();
        stack.reverse();
        while let Some(id) = stack.pop() {
            if let Some(c) = children.get(&Some(id.clone())) {
                for k in c.iter().rev() {
                    stack.push(k.clone());
                }
            }
            let mut n = by_id[&id].clone();
            if n.parent_id.as_ref().is_some_and(|p| !by_id.contains_key(p)) {
                n.parent_id = None;
            }
            s.order.push(id.clone());
            s.nodes.insert(id, n);
        }
        s
    }

    pub fn to_nodes(&self) -> Vec<SnapNode> {
        self.order.iter().map(|id| self.nodes[id].clone()).collect()
    }

    /// Flattened value for a key (property or pseudo-property).
    pub fn value(&self, id: &NodeId, key: &str) -> Option<Value> {
        let n = self.nodes.get(id)?;
        match key {
            K_NAME => Some(Value::String(n.name.clone())),
            K_CLASS => Some(Value::String(n.class.clone())),
            K_PARENT => Some(Value::String(n.parent_id.as_ref().map(|p| p.to_string()).unwrap_or_default())),
            k => n.properties.get(k).cloned(),
        }
    }

    pub fn keys(&self, id: &NodeId) -> Vec<String> {
        let mut v = vec![K_CLASS.to_string(), K_NAME.to_string(), K_PARENT.to_string()];
        if let Some(n) = self.nodes.get(id) {
            v.extend(n.properties.keys().cloned());
        }
        v
    }
}
