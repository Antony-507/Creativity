//! Editor-only design data: components, variants, tokens and scenarios.

use creativity_core::{DocumentId, NodeId, Value};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// A value for one property of one node.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Override {
    pub node: NodeId,
    pub property: String,
    pub value: Value,
}

/// Named set of overrides on the main's nodes.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Variant {
    pub name: String,
    pub overrides: Vec<Override>,
}

/// A property the Luau module exposes as a typed setter.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Exposed {
    pub name: String,
    pub node: NodeId,
    pub property: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Component {
    pub name: String,
    #[serde(default)]
    pub exposed: Vec<Exposed>,
    #[serde(default)]
    pub variants: Vec<Variant>,
}

impl Component {
    pub fn variant(&self, name: &str) -> Option<&Variant> {
        self.variants.iter().find(|v| v.name == name)
    }
}

/// External identity plus the values last imported, so a reimport can tell
/// a local edit from a change in the source.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Origin {
    pub source: String,
    pub id: String,
    #[serde(default)]
    pub name: String,
    /// External id of the parent it was imported under.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<String>,
    #[serde(default)]
    pub base: BTreeMap<String, Value>,
    /// On an import root: every id ever imported below it, so nodes deleted
    /// locally are not brought back.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub known: Vec<String>,
}

/// Which output of which graphic an image shows, and the hash of the content
/// it was last given. A different hash means the image is out of date.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GraphicRef {
    pub document: DocumentId,
    pub output: NodeId,
    pub hash: String,
}

/// Mode name -> value.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Token {
    pub values: BTreeMap<String, Value>,
}

/// Simulated state: values shown only in the preview.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scenario {
    pub name: String,
    pub overrides: Vec<Override>,
}

pub const BASE_MODE: &str = "Base";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Design {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub tokens: BTreeMap<String, Token>,
    /// Modes besides `Base`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub modes: Vec<String>,
    /// Active mode; `None` is `Base`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scenarios: Vec<Scenario>,
    /// Prototype: what objects do when clicked, hovered, on a key or in time.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub interactions: Vec<crate::Interaction>,
    /// The screen the prototype starts on; `None` is the first one shown.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<NodeId>,
}

impl Design {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }
    pub fn active_mode(&self) -> &str {
        self.mode.as_deref().unwrap_or(BASE_MODE)
    }
    /// Value in the active mode, falling back to `Base`.
    pub fn resolve(&self, token: &str) -> Option<&Value> {
        let t = self.tokens.get(token)?;
        t.values.get(self.active_mode()).or_else(|| t.values.get(BASE_MODE))
    }
}
