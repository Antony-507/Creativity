//! M06: piece sets sharing one recipe with their own resolution and overrides.
use crate::bake::{bake_recipe, BakeSettings, BakedTextures};
use crate::layers::{ChannelOpacity, Recipe, Surface};
use crate::mesh::Mesh;
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LayerOverride {
    /// Layer name in the shared recipe.
    pub layer: String,
    pub visible: Option<bool>,
    pub opacity: Option<ChannelOpacity>,
    pub surface: Option<Surface>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PieceSet {
    pub name: String,
    /// Mesh identifier the set applies to (e.g. torso, plates).
    pub meshes: Vec<String>,
    pub width: u32,
    pub height: u32,
    pub margin: u32,
    pub overrides: Vec<LayerOverride>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TextureProject {
    pub recipe: Recipe,
    pub sets: Vec<PieceSet>,
}

impl TextureProject {
    pub fn set(&self, name: &str) -> Result<&PieceSet> {
        self.sets.iter().find(|s| s.name == name).ok_or_else(|| TexturingError::SetName(name.into()))
    }

    /// Shared recipe with the set's exceptions applied.
    pub fn resolve_recipe(&self, set_name: &str) -> Result<Recipe> {
        let set = self.set(set_name)?;
        let mut r = self.recipe.clone();
        for o in &set.overrides {
            let i = r.layer_index(&o.layer)?;
            let l = &mut r.layers[i];
            if let Some(v) = o.visible { l.visible = v; }
            if let Some(op) = o.opacity { l.opacity = op; }
            if let Some(s) = o.surface { l.surface = s; }
        }
        Ok(r)
    }

    pub fn bake_set(&self, set_name: &str, mesh: &Mesh) -> Result<BakedTextures> {
        let set = self.set(set_name)?;
        let r = self.resolve_recipe(set_name)?;
        bake_recipe(&r, mesh, None, None, &BakeSettings { width: set.width, height: set.height, margin: set.margin })
    }

    pub fn to_json(&self) -> Result<String> { Ok(serde_json::to_string_pretty(self)?) }
    pub fn from_json(s: &str) -> Result<Self> { Ok(serde_json::from_str(s)?) }
}
