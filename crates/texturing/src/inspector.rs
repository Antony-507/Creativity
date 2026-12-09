//! M08: channel inspector (isolation, sRGB vs linear, normal convention).
use crate::bake::{BakedTextures, Map};
use crate::layers::Channel;
use crate::math::*;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ColorView {
    /// Show stored values as display values (correct for sRGB color).
    Srgb,
    /// Decode sRGB to linear before showing (shows raw data for linear channels).
    Linear,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NormalConvention { OpenGl, DirectX }

impl NormalConvention {
    /// Converts an OpenGL (+Y) normal to this convention (or back; it is symmetric).
    pub fn convert(self, n: V3) -> V3 {
        match self { NormalConvention::OpenGl => n, NormalConvention::DirectX => [n[0], -n[1], n[2]] }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ChannelInspector {
    pub channel: Channel,
    pub view: ColorView,
    pub convention: NormalConvention,
    /// Tangent-space light direction; when set, normals are shown lit.
    pub light: Option<V3>,
}

/// Lambert term for a normal stored in `convention` lit from a tangent-space (OpenGL) light.
pub fn normal_lighting(n: V3, convention: NormalConvention, light: V3) -> f32 {
    dot(normalize(convention.convert(n)), normalize(light)).max(0.0)
}

fn to_u8(v: f32) -> u8 { (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8 }

/// Renders the selected channel as RGBA8 for display.
pub fn inspect(t: &BakedTextures, i: &ChannelInspector) -> Map<[u8; 4]> {
    let (w, h) = (t.base_color.width, t.base_color.height);
    let mut out = Map::new(w, h, [0, 0, 0, 255]);
    for k in 0..out.data.len() {
        let rgb: V3 = match i.channel {
            Channel::BaseColor => match i.view {
                ColorView::Srgb => t.base_color.data[k],
                ColorView::Linear => t.base_color.data[k].map(srgb_to_linear),
            },
            Channel::Roughness | Channel::Metallic | Channel::Height => {
                let v = match i.channel { Channel::Roughness => t.roughness.data[k], Channel::Metallic => t.metallic.data[k], _ => t.height.data[k] };
                // Linear data is shown raw; the sRGB view encodes it for perceptual display.
                let v = if i.view == ColorView::Srgb { linear_to_srgb(v) } else { v };
                [v; 3]
            }
            Channel::Normal => {
                let stored = i.convention.convert(t.normal.data[k]);
                match i.light {
                    Some(l) => [normal_lighting(stored, i.convention, l); 3],
                    None => stored.map(|c| c * 0.5 + 0.5),
                }
            }
        };
        out.data[k] = [to_u8(rgb[0]), to_u8(rgb[1]), to_u8(rgb[2]), 255];
    }
    out
}
