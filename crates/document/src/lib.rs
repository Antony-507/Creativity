//! The editable document model (plan §11), independent of Roblox (A07).
//!
//! A UI document is a tree of nodes. Each node has a stable [`NodeId`], a
//! class name (the target class, e.g. `Frame`), a display name, typed
//! properties and editor-only metadata that is never sent to Studio.

mod design;
mod persist;
mod project;
mod proto;

pub use design::{
    Component, Design, Exposed, GraphicRef, Origin, Override, Scenario, Token, Variant, BASE_MODE,
};
pub use persist::{load_document, save_document, write_atomic, CURRENT_SCHEMA};
pub use project::{AssetLink, DocRef, Manifest, Project};
pub use proto::{Action, Easing, Edge, Interaction, Motion, Transition, Trigger};

use creativity_core::{DocumentId, Error, NodeId, ProjectId, Result, Revision, Value};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NodeMeta {
    /// Local image file (relative to the project) used for preview and upload.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub local_image: Option<String>,
    /// Hidden in the editor canvas only (does not change `Visible`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub editor_hidden: bool,
    /// Locked against canvas manipulation.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub locked: bool,
    /// This node is the main of a reusable component.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub component: Option<Component>,
    /// This node is part of an instance; the main's node it follows.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<NodeId>,
    /// Properties of an instance node that no longer follow the main.
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub overrides: BTreeSet<String>,
    /// Variant applied to this instance root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    /// Property -> token name.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub bindings: BTreeMap<String, String>,
    /// Where an imported node came from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<Origin>,
    /// This image shows an output of a graphic document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub graphic: Option<GraphicRef>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: NodeId,
    pub class: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<NodeId>,
    #[serde(default)]
    pub children: Vec<NodeId>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub meta: NodeMeta,
}

impl Node {
    pub fn new(class: &str, name: &str) -> Self {
        Self {
            id: NodeId::new(),
            class: class.to_string(),
            name: name.to_string(),
            parent: None,
            children: Vec::new(),
            properties: BTreeMap::new(),
            meta: NodeMeta::default(),
        }
    }
    pub fn with_id(mut self, id: &str) -> Self {
        self.id = NodeId::from_raw(id);
        self
    }
    pub fn prop(mut self, name: &str, value: Value) -> Self {
        self.properties.insert(name.to_string(), value);
        self
    }
    pub fn get(&self, prop: &str) -> Option<&Value> {
        self.properties.get(prop)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub schema_version: u32,
    pub project_id: ProjectId,
    pub document_id: DocumentId,
    pub name: String,
    pub kind: DocumentKind,
    /// Local revision; increments on every committed command.
    pub revision: Revision,
    pub roots: Vec<NodeId>,
    pub nodes: BTreeMap<NodeId, Node>,
    /// Tokens and simulated states. Editor data, never sent to Studio.
    #[serde(default, skip_serializing_if = "Design::is_empty")]
    pub design: Design,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentKind {
    #[default]
    Ui,
    /// Vector, raster and text layers (plan §6).
    Graphic,
    /// Parts, meshes and joints (plan §8).
    Scene,
    /// Keys, curves and markers of a clip (plan §7).
    Animation,
    /// Lanes of video, images, text and audio (plan §7.2).
    Video,
}

impl Document {
    pub fn new_ui(project_id: ProjectId, name: &str) -> Self {
        Self {
            schema_version: CURRENT_SCHEMA,
            project_id,
            document_id: DocumentId::new(),
            name: name.to_string(),
            kind: DocumentKind::Ui,
            revision: 0,
            roots: Vec::new(),
            nodes: BTreeMap::new(),
            design: Design::default(),
        }
    }

    pub fn new_graphic(project_id: ProjectId, name: &str) -> Self {
        Self {
            kind: DocumentKind::Graphic,
            ..Self::new_ui(project_id, name)
        }
    }

    pub fn new_animation(project_id: ProjectId, name: &str) -> Self {
        Self {
            kind: DocumentKind::Animation,
            ..Self::new_ui(project_id, name)
        }
    }

    pub fn new_video(project_id: ProjectId, name: &str) -> Self {
        Self {
            kind: DocumentKind::Video,
            ..Self::new_ui(project_id, name)
        }
    }

    pub fn new_scene(project_id: ProjectId, name: &str) -> Self {
        Self {
            kind: DocumentKind::Scene,
            ..Self::new_ui(project_id, name)
        }
    }

    pub fn get(&self, id: &NodeId) -> Option<&Node> {
        self.nodes.get(id)
    }
    pub fn get_mut(&mut self, id: &NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(id)
    }
    pub fn contains(&self, id: &NodeId) -> bool {
        self.nodes.contains_key(id)
    }

    pub fn children_of(&self, parent: Option<&NodeId>) -> &[NodeId] {
        match parent {
            None => &self.roots,
            Some(p) => self
                .nodes
                .get(p)
                .map(|n| n.children.as_slice())
                .unwrap_or(&[]),
        }
    }

    fn children_mut(&mut self, parent: Option<&NodeId>) -> Result<&mut Vec<NodeId>> {
        match parent {
            None => Ok(&mut self.roots),
            Some(p) => self
                .nodes
                .get_mut(p)
                .map(|n| &mut n.children)
                .ok_or_else(|| Error::NodeNotFound(p.clone())),
        }
    }

    /// Insert a single node (its `children` must be empty) under `parent`.
    pub fn insert(
        &mut self,
        mut node: Node,
        parent: Option<NodeId>,
        index: Option<usize>,
    ) -> Result<()> {
        if self.nodes.contains_key(&node.id) {
            return Err(Error::NodeExists(node.id));
        }
        if !node.children.is_empty() {
            return Err(Error::InvalidHierarchy(
                "insert expects a node without children".into(),
            ));
        }
        node.parent = parent.clone();
        let id = node.id.clone();
        let siblings = self.children_mut(parent.as_ref())?;
        let at = index.unwrap_or(siblings.len()).min(siblings.len());
        siblings.insert(at, id.clone());
        self.nodes.insert(id, node);
        Ok(())
    }

    /// Remove a node and its subtree. Returns removed nodes parent-first, with
    /// the original index of the top node among its siblings, so the removal
    /// can be undone exactly.
    pub fn remove(&mut self, id: &NodeId) -> Result<(Vec<Node>, usize)> {
        let node = self
            .nodes
            .get(id)
            .ok_or_else(|| Error::NodeNotFound(id.clone()))?;
        let parent = node.parent.clone();
        let siblings = self.children_mut(parent.as_ref())?;
        let index = siblings.iter().position(|c| c == id).unwrap_or(0);
        siblings.retain(|c| c != id);
        let order = self.subtree(id);
        let mut removed = Vec::with_capacity(order.len());
        for nid in order {
            if let Some(mut n) = self.nodes.remove(&nid) {
                n.children.clear();
                removed.push(n);
            }
        }
        Ok((removed, index))
    }

    /// Ids of a subtree, parent-first (pre-order).
    pub fn subtree(&self, id: &NodeId) -> Vec<NodeId> {
        let mut out = Vec::new();
        let mut stack = vec![id.clone()];
        while let Some(n) = stack.pop() {
            if let Some(node) = self.nodes.get(&n) {
                for c in node.children.iter().rev() {
                    stack.push(c.clone());
                }
                out.push(n);
            }
        }
        out
    }

    /// All node ids in pre-order from the roots.
    pub fn walk(&self) -> Vec<NodeId> {
        self.roots.iter().flat_map(|r| self.subtree(r)).collect()
    }

    pub fn is_ancestor(&self, ancestor: &NodeId, of: &NodeId) -> bool {
        let mut cur = self.nodes.get(of).and_then(|n| n.parent.clone());
        while let Some(p) = cur {
            if &p == ancestor {
                return true;
            }
            cur = self.nodes.get(&p).and_then(|n| n.parent.clone());
        }
        false
    }

    /// Move a node to a new parent. Returns (old_parent, old_index).
    pub fn reparent(
        &mut self,
        id: &NodeId,
        new_parent: Option<NodeId>,
        index: Option<usize>,
    ) -> Result<(Option<NodeId>, usize)> {
        if !self.contains(id) {
            return Err(Error::NodeNotFound(id.clone()));
        }
        if let Some(p) = &new_parent {
            if p == id || self.is_ancestor(id, p) {
                return Err(Error::InvalidHierarchy(
                    "cannot parent a node inside itself".into(),
                ));
            }
            if !self.contains(p) {
                return Err(Error::NodeNotFound(p.clone()));
            }
        }
        let old_parent = self.nodes[id].parent.clone();
        let old_siblings = self.children_mut(old_parent.as_ref())?;
        let old_index = old_siblings.iter().position(|c| c == id).unwrap_or(0);
        old_siblings.retain(|c| c != id);
        let siblings = self.children_mut(new_parent.as_ref())?;
        let at = index.unwrap_or(siblings.len()).min(siblings.len());
        siblings.insert(at, id.clone());
        self.nodes.get_mut(id).unwrap().parent = new_parent;
        Ok((old_parent, old_index))
    }

    /// Set or clear a property. Returns the previous value.
    pub fn set_property(
        &mut self,
        id: &NodeId,
        prop: &str,
        value: Option<Value>,
    ) -> Result<Option<Value>> {
        let node = self
            .nodes
            .get_mut(id)
            .ok_or_else(|| Error::NodeNotFound(id.clone()))?;
        Ok(match value {
            Some(v) => node.properties.insert(prop.to_string(), v),
            None => node.properties.remove(prop),
        })
    }

    pub fn find_by_name(&self, name: &str) -> Option<&Node> {
        self.walk()
            .into_iter()
            .filter_map(|id| self.nodes.get(&id))
            .find(|n| n.name == name)
    }

    /// Structural integrity check, used after load and in tests.
    pub fn check_integrity(&self) -> Result<()> {
        let mut seen = 0usize;
        for id in self.walk() {
            let n = &self.nodes[&id];
            for c in &n.children {
                let child = self
                    .nodes
                    .get(c)
                    .ok_or_else(|| Error::NodeNotFound(c.clone()))?;
                if child.parent.as_ref() != Some(&id) {
                    return Err(Error::InvalidHierarchy(format!(
                        "{c} has wrong parent link"
                    )));
                }
            }
            seen += 1;
        }
        if seen != self.nodes.len() {
            return Err(Error::InvalidHierarchy(format!(
                "{} nodes stored, {} reachable from roots",
                self.nodes.len(),
                seen
            )));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::UDim2;

    fn sample() -> (Document, NodeId, NodeId) {
        let mut d = Document::new_ui(ProjectId::new(), "HUD");
        let gui = Node::new("ScreenGui", "HUD");
        let gid = gui.id.clone();
        d.insert(gui, None, None).unwrap();
        let f =
            Node::new("Frame", "Health").prop("Size", Value::UDim2(UDim2::from_offset(200, 30)));
        let fid = f.id.clone();
        d.insert(f, Some(gid.clone()), None).unwrap();
        (d, gid, fid)
    }

    #[test]
    fn insert_remove_roundtrip() {
        let (mut d, gid, fid) = sample();
        d.check_integrity().unwrap();
        let (removed, idx) = d.remove(&gid).unwrap();
        assert_eq!(removed.len(), 2);
        assert_eq!(removed[0].id, gid);
        assert_eq!(idx, 0);
        assert!(d.nodes.is_empty());
        // reinsert parent-first restores the tree
        for n in removed {
            let p = n.parent.clone();
            d.insert(n, p, None).unwrap();
        }
        d.check_integrity().unwrap();
        assert_eq!(d.get(&fid).unwrap().parent.as_ref(), Some(&gid));
    }

    #[test]
    fn reparent_rejects_cycles() {
        let (mut d, gid, fid) = sample();
        assert!(d.reparent(&gid, Some(fid.clone()), None).is_err());
        d.reparent(&fid, None, None).unwrap();
        assert_eq!(d.roots.len(), 2);
        d.check_integrity().unwrap();
    }
}
