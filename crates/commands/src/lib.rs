//! One command layer for every entry point (plan §13): the desktop UI, the
//! CLI and the MCP server all build [`Command`] values and run them through
//! [`History::execute`]. There is no second implementation of any operation.

pub mod macros;
mod propagate;

pub use propagate::{expand, PLACEMENT};

use creativity_core::{Error, NodeId, Result, Value};
use creativity_document::{Design, Document, Node, NodeMeta};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    CreateNode {
        node: Node,
        #[serde(default)]
        parent: Option<NodeId>,
        #[serde(default)]
        index: Option<usize>,
    },
    DeleteNode {
        id: NodeId,
    },
    SetProperty {
        id: NodeId,
        property: String,
        /// `None` clears the property (target default applies).
        value: Option<Value>,
    },
    Rename {
        id: NodeId,
        name: String,
    },
    Reparent {
        id: NodeId,
        parent: Option<NodeId>,
        #[serde(default)]
        index: Option<usize>,
    },
    SetMeta {
        id: NodeId,
        meta: NodeMeta,
    },
    /// Replace tokens, modes and scenarios.
    SetDesign {
        design: Design,
    },
    /// Several commands applied as one undo step.
    Group {
        label: String,
        commands: Vec<Command>,
    },
}

/// Static description of a command, used to build menus, CLI help and the
/// MCP tool list from the same source.
#[derive(Clone, Debug, Serialize)]
pub struct CommandSpec {
    pub name: &'static str,
    pub summary: &'static str,
    pub mutates: bool,
}

pub const REGISTRY: &[CommandSpec] = &[
    CommandSpec {
        name: "create_node",
        summary: "Create a node under a parent",
        mutates: true,
    },
    CommandSpec {
        name: "delete_node",
        summary: "Delete a node and its subtree",
        mutates: true,
    },
    CommandSpec {
        name: "set_property",
        summary: "Set or clear a typed property",
        mutates: true,
    },
    CommandSpec {
        name: "rename",
        summary: "Rename a node (its id does not change)",
        mutates: true,
    },
    CommandSpec {
        name: "reparent",
        summary: "Move a node to another parent",
        mutates: true,
    },
    CommandSpec {
        name: "set_meta",
        summary: "Change editor-only metadata",
        mutates: true,
    },
    CommandSpec {
        name: "set_design",
        summary: "Replace tokens, modes and simulated states",
        mutates: true,
    },
    CommandSpec {
        name: "group",
        summary: "Apply several commands as one undo step",
        mutates: true,
    },
];

impl Command {
    pub fn name(&self) -> &'static str {
        match self {
            Command::CreateNode { .. } => "create_node",
            Command::DeleteNode { .. } => "delete_node",
            Command::SetProperty { .. } => "set_property",
            Command::Rename { .. } => "rename",
            Command::Reparent { .. } => "reparent",
            Command::SetMeta { .. } => "set_meta",
            Command::SetDesign { .. } => "set_design",
            Command::Group { .. } => "group",
        }
    }

    pub fn label(&self) -> String {
        match self {
            Command::CreateNode { node, .. } => format!("Crear {}", node.name),
            Command::DeleteNode { .. } => "Eliminar".into(),
            Command::SetProperty { property, .. } => format!("Cambiar {property}"),
            Command::Rename { name, .. } => format!("Renombrar a {name}"),
            Command::Reparent { .. } => "Mover".into(),
            Command::SetMeta { .. } => "Editar metadatos".into(),
            Command::SetDesign { .. } => "Cambiar tokens o estados".into(),
            Command::Group { label, .. } => label.clone(),
        }
    }

    /// Apply to the document and return the exact inverse command. On error
    /// the document is left unchanged (groups roll back what they applied).
    pub fn apply(self, doc: &mut Document) -> Result<Command> {
        Ok(match self {
            Command::CreateNode {
                mut node,
                parent,
                index,
            } => {
                node.children.clear();
                let id = node.id.clone();
                doc.insert(node, parent, index)?;
                Command::DeleteNode { id }
            }
            Command::DeleteNode { id } => {
                let (removed, index) = doc.remove(&id)?;
                let mut cmds = Vec::with_capacity(removed.len());
                for (i, n) in removed.into_iter().enumerate() {
                    let parent = n.parent.clone();
                    cmds.push(Command::CreateNode {
                        node: n,
                        parent,
                        index: if i == 0 { Some(index) } else { None },
                    });
                }
                Command::Group {
                    label: "Restaurar".into(),
                    commands: cmds,
                }
            }
            Command::SetProperty {
                id,
                property,
                value,
            } => {
                let prev = doc.set_property(&id, &property, value)?;
                Command::SetProperty {
                    id,
                    property,
                    value: prev,
                }
            }
            Command::Rename { id, name } => {
                let n = doc
                    .get_mut(&id)
                    .ok_or_else(|| Error::NodeNotFound(id.clone()))?;
                let old = std::mem::replace(&mut n.name, name);
                Command::Rename { id, name: old }
            }
            Command::Reparent { id, parent, index } => {
                let (old_parent, old_index) = doc.reparent(&id, parent, index)?;
                Command::Reparent {
                    id,
                    parent: old_parent,
                    index: Some(old_index),
                }
            }
            Command::SetMeta { id, meta } => {
                let n = doc
                    .get_mut(&id)
                    .ok_or_else(|| Error::NodeNotFound(id.clone()))?;
                let old = std::mem::replace(&mut n.meta, meta);
                Command::SetMeta { id, meta: old }
            }
            Command::SetDesign { design } => Command::SetDesign {
                design: std::mem::replace(&mut doc.design, design),
            },
            Command::Group { label, commands } => {
                let mut inverses: Vec<Command> = Vec::with_capacity(commands.len());
                for c in commands {
                    match c.apply(doc) {
                        Ok(inv) => inverses.push(inv),
                        Err(e) => {
                            for inv in inverses.into_iter().rev() {
                                let _ = inv.apply(doc);
                            }
                            return Err(e);
                        }
                    }
                }
                inverses.reverse();
                Command::Group {
                    label,
                    commands: inverses,
                }
            }
        })
    }
}

struct Entry {
    label: String,
    forward: Command,
    inverse: Command,
    coalesce: Option<String>,
    /// First forward of a coalesced run: it may touch more than the last one
    /// (e.g. marking an override), so redo replays both.
    first: Option<Command>,
}

/// Undo/redo history. Every successful execute/undo/redo bumps the document
/// revision so sync can detect what changed.
#[derive(Default)]
pub struct History {
    undo: Vec<Entry>,
    redo: Vec<Entry>,
    pub limit: usize,
}

impl History {
    pub fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
            limit: 500,
        }
    }

    pub fn execute(&mut self, doc: &mut Document, cmd: Command) -> Result<()> {
        self.execute_coalesced(doc, cmd, None)
    }

    /// Execute; if `key` matches the previous entry's key, merge into it so
    /// that e.g. a whole drag is one undo step.
    pub fn execute_coalesced(
        &mut self,
        doc: &mut Document,
        cmd: Command,
        key: Option<&str>,
    ) -> Result<()> {
        let label = cmd.label();
        let forward = cmd.clone();
        let inverse = cmd.apply(doc)?;
        doc.revision += 1;
        self.redo.clear();
        if let (Some(k), Some(last)) = (key, self.undo.last_mut()) {
            if last.coalesce.as_deref() == Some(k) {
                let first = last
                    .first
                    .get_or_insert_with(|| last.forward.clone())
                    .clone();
                last.forward = Command::Group {
                    label,
                    commands: vec![first, forward],
                };
                return Ok(()); // keep the first inverse
            }
        }
        self.undo.push(Entry {
            label,
            forward,
            inverse,
            coalesce: key.map(str::to_string),
            first: None,
        });
        if self.limit > 0 && self.undo.len() > self.limit {
            self.undo.remove(0);
        }
        Ok(())
    }

    /// End the current coalescing run (e.g. on mouse release).
    pub fn seal(&mut self) {
        if let Some(last) = self.undo.last_mut() {
            last.coalesce = None;
        }
    }

    pub fn undo(&mut self, doc: &mut Document) -> Result<Option<String>> {
        Ok(self.undo_applied(doc)?.map(|(l, _)| l))
    }

    pub fn redo(&mut self, doc: &mut Document) -> Result<Option<String>> {
        Ok(self.redo_applied(doc)?.map(|(l, _)| l))
    }

    /// Undo, also returning the command that was applied to the document
    /// (used by the recovery journal to replay the exact same mutation).
    pub fn undo_applied(&mut self, doc: &mut Document) -> Result<Option<(String, Command)>> {
        let Some(e) = self.undo.pop() else {
            return Ok(None);
        };
        let applied = e.inverse.clone();
        let forward = e.inverse.apply(doc)?;
        doc.revision += 1;
        let label = e.label.clone();
        self.redo.push(Entry {
            label: e.label,
            forward: e.forward,
            inverse: forward,
            coalesce: None,
            first: None,
        });
        Ok(Some((label, applied)))
    }

    pub fn redo_applied(&mut self, doc: &mut Document) -> Result<Option<(String, Command)>> {
        let Some(e) = self.redo.pop() else {
            return Ok(None);
        };
        let applied = e.forward.clone();
        let inverse = e.forward.clone().apply(doc)?;
        doc.revision += 1;
        let label = e.label.clone();
        self.undo.push(Entry {
            label: e.label,
            forward: e.forward,
            inverse,
            coalesce: None,
            first: None,
        });
        Ok(Some((label, applied)))
    }

    /// The command that would undo the last step (for clients that want to
    /// revert explicitly, e.g. over MCP).
    pub fn last_inverse(&self) -> Option<&Command> {
        self.undo.last().map(|e| &e.inverse)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo_label(&self) -> Option<&str> {
        self.undo.last().map(|e| e.label.as_str())
    }
    pub fn redo_label(&self) -> Option<&str> {
        self.redo.last().map(|e| e.label.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{ProjectId, UDim2};

    fn doc() -> (Document, NodeId) {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        let g = Node::new("ScreenGui", "G");
        let id = g.id.clone();
        d.insert(g, None, None).unwrap();
        (d, id)
    }

    #[test]
    fn delete_subtree_undo_restores_exactly() {
        let (mut d, g) = doc();
        let mut h = History::new();
        let f = Node::new("Frame", "F");
        let fid = f.id.clone();
        h.execute(
            &mut d,
            Command::CreateNode {
                node: f,
                parent: Some(g.clone()),
                index: None,
            },
        )
        .unwrap();
        h.execute(
            &mut d,
            Command::CreateNode {
                node: Node::new("TextLabel", "L"),
                parent: Some(fid.clone()),
                index: None,
            },
        )
        .unwrap();
        h.execute(
            &mut d,
            Command::CreateNode {
                node: Node::new("Frame", "F2"),
                parent: Some(g.clone()),
                index: None,
            },
        )
        .unwrap();
        let before = d.clone();
        h.execute(&mut d, Command::DeleteNode { id: fid }).unwrap();
        assert_eq!(d.nodes.len(), 2);
        h.undo(&mut d).unwrap();
        assert_eq!(d.nodes, before.nodes);
        assert_eq!(d.roots, before.roots);
        h.redo(&mut d).unwrap();
        assert_eq!(d.nodes.len(), 2);
    }

    #[test]
    fn coalesced_drag_is_one_undo_step() {
        let (mut d, g) = doc();
        let mut h = History::new();
        for x in 0..10 {
            let cmd = Command::SetProperty {
                id: g.clone(),
                property: "Position".into(),
                value: Some(Value::UDim2(UDim2::from_offset(x, 0))),
            };
            h.execute_coalesced(&mut d, cmd, Some("drag")).unwrap();
        }
        h.seal();
        assert_eq!(
            d.get(&g).unwrap().get("Position"),
            Some(&Value::UDim2(UDim2::from_offset(9, 0)))
        );
        h.undo(&mut d).unwrap();
        assert_eq!(d.get(&g).unwrap().get("Position"), None);
        assert!(!h.can_undo());
    }

    #[test]
    fn failing_group_rolls_back() {
        let (mut d, g) = doc();
        let before = d.clone();
        let bad = Command::Group {
            label: "x".into(),
            commands: vec![
                Command::Rename {
                    id: g.clone(),
                    name: "new".into(),
                },
                Command::Rename {
                    id: NodeId::from_raw("missing"),
                    name: "y".into(),
                },
            ],
        };
        assert!(bad.apply(&mut d).is_err());
        assert_eq!(d, before);
    }

    #[test]
    fn command_json_is_stable() {
        let c = Command::SetProperty {
            id: NodeId::from_raw("n1"),
            property: "Text".into(),
            value: Some(Value::String("hi".into())),
        };
        let s = serde_json::to_string(&c).unwrap();
        assert_eq!(
            s,
            r#"{"command":"set_property","id":"n1","property":"Text","value":{"type":"string","value":"hi"}}"#
        );
    }
}
