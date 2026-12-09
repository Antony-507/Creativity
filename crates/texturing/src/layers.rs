//! M01 layer stack, M04 height blend and M05 projection.
use crate::masks::{Mask, MaskContext};
use crate::export::ExportPreset;
use crate::math::*;
use crate::paint::{PaintLayer, PaintStroke};
use crate::{Result, TexturingError};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Channel { BaseColor, Roughness, Metallic, Height, Normal }

impl Channel {
    pub const ALL: [Channel; 5] = [Channel::BaseColor, Channel::Roughness, Channel::Metallic, Channel::Height, Channel::Normal];
    /// Only base color is stored in sRGB; the rest is linear data.
    pub fn is_srgb(self) -> bool { matches!(self, Channel::BaseColor) }
}

/// PBR values. `base_color` is sRGB, the rest is linear; `normal` is tangent space (+Z out).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Surface {
    pub base_color: V3,
    pub roughness: f32,
    pub metallic: f32,
    pub height: f32,
    pub normal: V3,
}

impl Default for Surface {
    fn default() -> Self {
        Surface { base_color: [0.5, 0.5, 0.5], roughness: 0.5, metallic: 0.0, height: 0.5, normal: [0.0, 0.0, 1.0] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelOpacity {
    pub base_color: f32,
    pub roughness: f32,
    pub metallic: f32,
    pub height: f32,
    pub normal: f32,
}

impl Default for ChannelOpacity {
    fn default() -> Self { Self::uniform(1.0) }
}

impl ChannelOpacity {
    pub fn uniform(v: f32) -> Self { ChannelOpacity { base_color: v, roughness: v, metallic: v, height: v, normal: v } }
    pub fn get(&self, c: Channel) -> f32 {
        match c { Channel::BaseColor => self.base_color, Channel::Roughness => self.roughness, Channel::Metallic => self.metallic, Channel::Height => self.height, Channel::Normal => self.normal }
    }
    pub fn set(&mut self, c: Channel, v: f32) {
        let v = v.clamp(0.0, 1.0);
        match c { Channel::BaseColor => self.base_color = v, Channel::Roughness => self.roughness = v, Channel::Metallic => self.metallic = v, Channel::Height => self.height = v, Channel::Normal => self.normal = v }
    }
}

/// Fills where the height below is under `threshold`, with a soft `transition` band.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct HeightBlend {
    pub threshold: f32,
    pub transition: f32,
}

impl HeightBlend {
    pub fn factor(&self, below_height: f32) -> f32 {
        let h = self.transition.max(0.0) * 0.5;
        1.0 - smoothstep(self.threshold - h, self.threshold + h, below_height)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Layer {
    pub name: String,
    pub surface: Surface,
    pub opacity: ChannelOpacity,
    pub mask: Option<Mask>,
    pub height_blend: Option<HeightBlend>,
    pub visible: bool,
}

impl Layer {
    pub fn new(name: impl Into<String>, surface: Surface) -> Self {
        Layer { name: name.into(), surface, opacity: ChannelOpacity::default(), mask: None, height_blend: None, visible: true }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Projection {
    Uv { scale: f32 },
    Triplanar { scale: f32, sharpness: f32 },
}

/// Geometry at a sample point on the target mesh.
#[derive(Debug, Clone, Copy)]
pub struct GeometrySample {
    pub position: V3,
    pub normal: V3,
    pub uv: [f32; 2],
    pub curvature: f32,
    pub occlusion: f32,
    pub material_id: u32,
}

impl Default for GeometrySample {
    fn default() -> Self {
        GeometrySample { position: [0.0; 3], normal: [0.0, 0.0, 1.0], uv: [0.0; 2], curvature: 0.0, occlusion: 1.0, material_id: 0 }
    }
}

/// Serializable recipe. Layer 0 is the bottom of the stack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Recipe {
    pub name: String,
    pub layers: Vec<Layer>,
    pub projection: Projection,
    /// When set, only this layer is evaluated (over a neutral base).
    pub isolated: Option<usize>,
    /// Strength of normals derived from the height map when baking.
    pub height_normal_strength: f32,
    /// M02: painted strokes, applied on top of the stack in UV space.
    #[serde(default)]
    pub paint: PaintLayer,
    /// M09: export preset (resolution, normal convention, color space).
    #[serde(default)]
    pub export: Option<ExportPreset>,
}

impl Recipe {
    pub fn new(name: impl Into<String>) -> Self {
        Recipe { name: name.into(), layers: Vec::new(), projection: Projection::Uv { scale: 1.0 }, isolated: None, height_normal_strength: 1.0, paint: PaintLayer::default(), export: None }
    }

    pub fn push(&mut self, layer: Layer) -> usize { self.layers.push(layer); self.layers.len() - 1 }

    pub fn layer_index(&self, name: &str) -> Result<usize> {
        self.layers.iter().position(|l| l.name == name).ok_or_else(|| TexturingError::LayerName(name.to_string()))
    }

    /// Moves a layer to a new position in the stack.
    pub fn move_layer(&mut self, from: usize, to: usize) -> Result<()> {
        if from >= self.layers.len() { return Err(TexturingError::LayerIndex(from)); }
        if to >= self.layers.len() { return Err(TexturingError::LayerIndex(to)); }
        let l = self.layers.remove(from);
        self.layers.insert(to, l);
        Ok(())
    }

    pub fn isolate(&mut self, layer: Option<usize>) -> Result<()> {
        if let Some(i) = layer { if i >= self.layers.len() { return Err(TexturingError::LayerIndex(i)); } }
        self.isolated = layer;
        Ok(())
    }

    /// Evaluates the stack with an explicit mask context (no projection).
    pub fn evaluate(&self, ctx: &MaskContext) -> Surface {
        let mut out = Surface::default();
        let mut lin = out.base_color.map(srgb_to_linear);
        for (i, layer) in self.layers.iter().enumerate() {
            match self.isolated {
                Some(k) if k != i => continue,
                None if !layer.visible => continue,
                _ => {}
            }
            let mut w = layer.mask.as_ref().map_or(1.0, |m| m.evaluate(ctx));
            if let Some(hb) = &layer.height_blend { w *= hb.factor(out.height); }
            let o = &layer.opacity;
            let s = &layer.surface;
            lin = lerp3(lin, s.base_color.map(srgb_to_linear), w * o.base_color);
            out.roughness = lerp(out.roughness, s.roughness, w * o.roughness);
            out.metallic = lerp(out.metallic, s.metallic, w * o.metallic);
            out.height = lerp(out.height, s.height, w * o.height);
            out.normal = normalize(lerp3(out.normal, normalize(s.normal), w * o.normal));
        }
        out.base_color = lin.map(linear_to_srgb);
        out
    }

    /// Adds a paint stroke (clears the redo stack).
    pub fn paint_stroke(&mut self, stroke: PaintStroke) { self.paint.add(stroke); }
    /// Undoes the last stroke; false if there was none.
    pub fn undo_stroke(&mut self) -> bool { self.paint.undo() }
    /// Redoes the last undone stroke; false if there was none.
    pub fn redo_stroke(&mut self) -> bool { self.paint.redo() }

    /// Evaluates at a geometry sample using the recipe projection, then the paint layer.
    pub fn sample(&self, g: &GeometrySample) -> Surface {
        let mut s = self.sample_layers(g);
        // Paint is skipped while a single layer is isolated.
        if self.isolated.is_none() { self.paint.apply(&mut s, g.uv); }
        s
    }

    fn sample_layers(&self, g: &GeometrySample) -> Surface {
        let base = MaskContext { coord: [0.0; 3], normal: g.normal, curvature: g.curvature, occlusion: g.occlusion, material_id: g.material_id };
        match self.projection {
            Projection::Uv { scale } => {
                self.evaluate(&MaskContext { coord: [g.uv[0] * scale, g.uv[1] * scale, 0.0], ..base })
            }
            Projection::Triplanar { scale: tscale, sharpness } => {
                let n = normalize(g.normal);
                let mut w = n.map(|c| c.abs().powf(sharpness.max(1.0)));
                let sum = w[0] + w[1] + w[2];
                w = w.map(|c| c / sum);
                let p = scale_v(g.position, tscale);
                let coords = [[p[1], p[2], 0.0], [p[0], p[2], 0.0], [p[0], p[1], 0.0]];
                let mut acc: Option<(V3, Surface)> = None;
                for a in 0..3 {
                    if w[a] <= 0.0 { continue; }
                    let s = self.evaluate(&MaskContext { coord: coords[a], ..base });
                    let lin = s.base_color.map(srgb_to_linear);
                    acc = Some(match acc {
                        None => (scale(lin, w[a]), Surface { base_color: [0.0; 3], roughness: s.roughness * w[a], metallic: s.metallic * w[a], height: s.height * w[a], normal: scale(s.normal, w[a]) }),
                        Some((c, t)) => (add(c, scale(lin, w[a])), Surface { base_color: [0.0; 3], roughness: t.roughness + s.roughness * w[a], metallic: t.metallic + s.metallic * w[a], height: t.height + s.height * w[a], normal: add(t.normal, scale(s.normal, w[a])) }),
                    });
                }
                let (c, mut s) = acc.unwrap_or(([0.5; 3], Surface::default()));
                s.base_color = c.map(linear_to_srgb);
                s.normal = normalize(s.normal);
                s
            }
        }
    }
}

fn scale_v(a: V3, s: f32) -> V3 { scale(a, s) }
