//! UI documents to HTML/CSS and React TSX, and back.
//!
//! Every element carries `data-creativity-id` (and its modifiers' ids in
//! `data-creativity-modifiers`), so an edited file maps back to the same
//! nodes. Import turns differences into ordinary [`Command`]s, never
//! deletes nodes, and lists what it could not reflect.

pub mod export;
pub mod import;
pub mod markup;
pub mod style;

use creativity_core::NodeId;
use creativity_document::Node;
use serde::Serialize;

pub use export::{export_html, export_tsx, fidelity, HtmlExport, TsxExport, TsxScreen};
pub use import::{import_html, import_tsx, Change, Import};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fidelity {
    Exact,
    Approximate,
    Lost,
}

impl Fidelity {
    pub fn label(self) -> &'static str {
        match self {
            Fidelity::Exact => "exacto",
            Fidelity::Approximate => "aproximado",
            Fidelity::Lost => "perdido",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PropertyFidelity {
    pub node: NodeId,
    pub name: String,
    pub class: String,
    pub property: String,
    pub fidelity: Fidelity,
    /// Spanish explanation for the user; empty when exact.
    pub note: String,
}

/// Fidelity of every property of every exported node.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Report {
    pub entries: Vec<PropertyFidelity>,
    /// Whole nodes that have no web element (unknown classes).
    pub warnings: Vec<String>,
}

impl Report {
    pub fn add(&mut self, n: &Node, property: &str, fidelity: Fidelity, note: &str) {
        self.entries.push(PropertyFidelity {
            node: n.id.clone(),
            name: n.name.clone(),
            class: n.class.clone(),
            property: property.into(),
            fidelity,
            note: note.into(),
        });
    }
    pub fn count(&self, f: Fidelity) -> usize {
        self.entries.iter().filter(|e| e.fidelity == f).count()
    }
    pub fn get(&self, node: &NodeId, property: &str) -> Option<&PropertyFidelity> {
        self.entries.iter().find(|e| &e.node == node && e.property == property)
    }
    /// One line for the user, e.g. "12 exactas, 2 aproximadas, 1 perdida".
    pub fn summary(&self) -> String {
        format!(
            "{} propiedades exactas, {} aproximadas, {} perdidas",
            self.count(Fidelity::Exact),
            self.count(Fidelity::Approximate),
            self.count(Fidelity::Lost)
        )
    }
    /// Non-exact entries, one per line, for the fidelity view.
    pub fn details(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .entries
            .iter()
            .filter(|e| e.fidelity != Fidelity::Exact)
            .map(|e| format!("«{}» {} ({}): {}", e.name, e.property, e.fidelity.label(), e.note))
            .collect();
        out.extend(self.warnings.iter().cloned());
        out
    }
}
