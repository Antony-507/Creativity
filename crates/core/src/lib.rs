//! Shared identifiers, typed property values and errors.
//!
//! This crate has no knowledge of editors, UI or Roblox transport. Everything
//! else depends on it; it depends on nothing in the workspace.

use serde::{Deserialize, Serialize};
use std::fmt;

macro_rules! id_type {
    ($name:ident, $prefix:literal) => {
        #[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
        #[serde(transparent)]
        pub struct $name(pub String);

        impl $name {
            /// New random, stable id. Ids survive renames and are never reused.
            pub fn new() -> Self {
                Self(format!("{}-{}", $prefix, uuid::Uuid::new_v4().simple()))
            }
            pub fn from_raw(s: impl Into<String>) -> Self {
                Self(s.into())
            }
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }
        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($name), self.0)
            }
        }
    };
}

id_type!(ProjectId, "prj");
id_type!(DocumentId, "doc");
id_type!(NodeId, "node");
id_type!(AssetId, "asset");
id_type!(BatchId, "batch");
id_type!(SessionId, "ses");

/// Monotonic document revision. Revision 0 means "nothing confirmed yet".
pub type Revision = u64;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Color3 {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl Color3 {
    pub fn rgb8(r: u8, g: u8, b: u8) -> Self {
        Self { r: r as f32 / 255.0, g: g as f32 / 255.0, b: b as f32 / 255.0 }
    }
    pub fn to_rgb8(self) -> [u8; 3] {
        let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        [c(self.r), c(self.g), c(self.b)]
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct UDim {
    pub scale: f32,
    pub offset: i32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct UDim2 {
    pub x: UDim,
    pub y: UDim,
}

impl UDim2 {
    pub fn new(xs: f32, xo: i32, ys: f32, yo: i32) -> Self {
        Self { x: UDim { scale: xs, offset: xo }, y: UDim { scale: ys, offset: yo } }
    }
    pub fn from_offset(x: i32, y: i32) -> Self {
        Self::new(0.0, x, 0.0, y)
    }
    pub fn from_scale(x: f32, y: f32) -> Self {
        Self::new(x, 0, y, 0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Vector2 {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub min: Vector2,
    pub max: Vector2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Vector3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vector3 {
    pub const ONE: Self = Self { x: 1.0, y: 1.0, z: 1.0 };
    pub fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    pub fn to_array(self) -> [f32; 3] {
        [self.x, self.y, self.z]
    }
}

/// Position in studs and orientation as a unit quaternion.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CFrame {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub qx: f32,
    pub qy: f32,
    pub qz: f32,
    pub qw: f32,
}

impl Default for CFrame {
    fn default() -> Self {
        Self { x: 0.0, y: 0.0, z: 0.0, qx: 0.0, qy: 0.0, qz: 0.0, qw: 1.0 }
    }
}

/// A typed property value. Serialized as `{ "type": "...", "value": ... }`
/// exactly as in the sync protocol (plan §12.4). Values are data: nothing in
/// the pipeline ever turns them into executable code.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    String(String),
    Number(f64),
    Bool(bool),
    Color3(Color3),
    #[serde(rename = "udim")]
    UDim(UDim),
    #[serde(rename = "udim2")]
    UDim2(UDim2),
    Vector2(Vector2),
    Rect(Rect),
    /// Roblox enum item, e.g. `{ "enum": "Font", "item": "GothamBold" }`.
    Enum {
        r#enum: String,
        item: String,
    },
    /// Content URI such as `rbxassetid://123`.
    Content(String),
    Vector3(Vector3),
    #[serde(rename = "cframe")]
    CFrame(CFrame),
    /// Another node of the same document (e.g. `Motor6D.Part0`).
    Ref(NodeId),
}

impl Value {
    /// Equal but for the rounding a value suffers inside Studio (rotations
    /// are stored there as matrices).
    pub fn close_to(&self, other: &Value) -> bool {
        let near = |a: f32, b: f32| (a - b).abs() <= 1e-4 * a.abs().max(b.abs()).max(1.0);
        match (self, other) {
            // Studio keeps most numbers (Transparency, sizes…) as 32-bit floats:
            // 0.6 comes back as 0.6000000238418579.
            (Value::Number(a), Value::Number(b)) => a == b || (*a as f32 == *b as f32) || (a - b).abs() <= 1e-6 * a.abs().max(b.abs()).max(1.0),
            (Value::Vector3(a), Value::Vector3(b)) => near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z),
            // A saved place keeps colours as 8 bits a channel: 0.9063 comes
            // back as 231/255 = 0.9059.
            (Value::Color3(a), Value::Color3(b)) => {
                let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round();
                byte(a.r) == byte(b.r) && byte(a.g) == byte(b.g) && byte(a.b) == byte(b.b)
            }
            (Value::CFrame(a), Value::CFrame(b)) => {
                let dot = a.qx * b.qx + a.qy * b.qy + a.qz * b.qz + a.qw * b.qw;
                near(a.x, b.x) && near(a.y, b.y) && near(a.z, b.z) && dot.abs() > 1.0 - 1e-6
            }
            _ => self == other,
        }
    }
    pub fn kind(&self) -> ValueKind {
        match self {
            Value::String(_) => ValueKind::String,
            Value::Number(_) => ValueKind::Number,
            Value::Bool(_) => ValueKind::Bool,
            Value::Color3(_) => ValueKind::Color3,
            Value::UDim(_) => ValueKind::UDim,
            Value::UDim2(_) => ValueKind::UDim2,
            Value::Vector2(_) => ValueKind::Vector2,
            Value::Rect(_) => ValueKind::Rect,
            Value::Enum { .. } => ValueKind::Enum,
            Value::Content(_) => ValueKind::Content,
            Value::Vector3(_) => ValueKind::Vector3,
            Value::CFrame(_) => ValueKind::CFrame,
            Value::Ref(_) => ValueKind::Ref,
        }
    }
    pub fn enum_item(e: &str, item: &str) -> Self {
        Value::Enum { r#enum: e.to_string(), item: item.to_string() }
    }
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) | Value::Content(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        if let Value::Number(n) = self {
            Some(*n)
        } else {
            None
        }
    }
    pub fn as_bool(&self) -> Option<bool> {
        if let Value::Bool(b) = self {
            Some(*b)
        } else {
            None
        }
    }
    pub fn as_color3(&self) -> Option<Color3> {
        if let Value::Color3(c) = self {
            Some(*c)
        } else {
            None
        }
    }
    pub fn as_udim2(&self) -> Option<UDim2> {
        if let Value::UDim2(u) = self {
            Some(*u)
        } else {
            None
        }
    }
    pub fn as_udim(&self) -> Option<UDim> {
        if let Value::UDim(u) = self {
            Some(*u)
        } else {
            None
        }
    }
    pub fn as_vector2(&self) -> Option<Vector2> {
        if let Value::Vector2(v) = self {
            Some(*v)
        } else {
            None
        }
    }
    pub fn as_vector3(&self) -> Option<Vector3> {
        if let Value::Vector3(v) = self {
            Some(*v)
        } else {
            None
        }
    }
    pub fn as_cframe(&self) -> Option<CFrame> {
        if let Value::CFrame(c) = self {
            Some(*c)
        } else {
            None
        }
    }
    pub fn as_ref_id(&self) -> Option<&NodeId> {
        if let Value::Ref(i) = self {
            Some(i)
        } else {
            None
        }
    }
    pub fn as_rect(&self) -> Option<Rect> {
        if let Value::Rect(r) = self {
            Some(*r)
        } else {
            None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ValueKind {
    String,
    Number,
    Bool,
    Color3,
    #[serde(rename = "udim")]
    UDim,
    #[serde(rename = "udim2")]
    UDim2,
    Vector2,
    Rect,
    Enum,
    Content,
    Vector3,
    #[serde(rename = "cframe")]
    CFrame,
    Ref,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("node not found: {0}")]
    NodeNotFound(NodeId),
    #[error("node already exists: {0}")]
    NodeExists(NodeId),
    #[error("invalid hierarchy: {0}")]
    InvalidHierarchy(String),
    #[error("validation failed: {0}")]
    Validation(String),
    #[error("unsupported schema version {found} (this build supports up to {supported})")]
    UnsupportedSchema { found: u32, supported: u32 },
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn value_wire_format_matches_protocol() {
        let v = Value::String("100 / 100".into());
        assert_eq!(serde_json::to_string(&v).unwrap(), r#"{"type":"string","value":"100 / 100"}"#);
        let e = Value::enum_item("Font", "GothamBold");
        let s = serde_json::to_string(&e).unwrap();
        assert_eq!(s, r#"{"type":"enum","value":{"enum":"Font","item":"GothamBold"}}"#);
        let back: Value = serde_json::from_str(&s).unwrap();
        assert_eq!(back, e);
    }

    #[test]
    fn ids_are_unique_and_prefixed() {
        let a = NodeId::new();
        let b = NodeId::new();
        assert_ne!(a, b);
        assert!(a.as_str().starts_with("node-"));
    }
}

#[cfg(test)]
mod close_tests {
    use super::Value;

    #[test]
    fn numbers_read_back_as_32_bit_floats_are_the_same_value() {
        assert!(Value::Number(0.6).close_to(&Value::Number(0.6000000238418579)));
        assert!(Value::Number(0.2).close_to(&Value::Number(0.20000000298023224)));
        assert!(!Value::Number(0.6).close_to(&Value::Number(0.61)));
        assert!(!Value::Number(1.0).close_to(&Value::Number(1.001)));
    }

    #[test]
    fn colours_saved_as_8_bits_are_the_same_colour() {
        use crate::Color3;
        let c = |r: f32| Value::Color3(Color3 { r, g: r, b: r });
        assert!(c(0.9063317).close_to(&c(0.90588236)), "231/255 after saving the place");
        assert!(!c(0.9063317).close_to(&c(0.9098039)), "232/255 is another colour");
    }
}
