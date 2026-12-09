//! The MVP allowlist. Keep in sync with `integrations/roblox-plugin/src/Schema.lua`
//! (a test in `apps/cli` compares both).

use creativity_core::ValueKind::{self, *};

#[derive(Debug)]
pub struct PropSpec {
    pub name: &'static str,
    pub kind: ValueKind,
    pub enum_type: Option<&'static str>,
}

const fn p(name: &'static str, kind: ValueKind) -> PropSpec {
    PropSpec { name, kind, enum_type: None }
}
const fn e(name: &'static str, enum_type: &'static str) -> PropSpec {
    PropSpec { name, kind: Enum, enum_type: Some(enum_type) }
}

#[derive(Debug)]
pub struct ClassSpec {
    pub name: &'static str,
    pub groups: &'static [&'static [PropSpec]],
    /// Allowed parents: `None` = a top-level container (StarterGui).
    pub top_level: bool,
    /// Can only live inside a GuiObject (layout/appearance modifiers).
    pub modifier: bool,
}

impl ClassSpec {
    pub fn property(&self, name: &str) -> Option<&'static PropSpec> {
        self.groups.iter().flat_map(|g| g.iter()).find(|p| p.name == name)
    }
    pub fn properties(&self) -> impl Iterator<Item = &'static PropSpec> {
        self.groups.iter().flat_map(|g| g.iter())
    }
    pub fn check_parent(&self, parent_class: Option<&str>) -> Result<(), std::string::String> {
        match parent_class {
            _ if is_spatial(self.name) => check_spatial(self.name, parent_class),
            Some(pc) if is_spatial(pc) => Err(format!("{} no puede estar en {pc}", self.name)),
            None if self.top_level => Ok(()),
            None => Err(format!("{} debe estar dentro de un ScreenGui", self.name)),
            Some(_) if self.top_level => Err(format!("{} debe ser raíz", self.name)),
            Some(pc) if self.modifier && !is_gui_object(pc) => Err(format!("{} necesita un padre visual, no {pc}", self.name)),
            Some(pc) if class_spec(pc).is_none_or(|s| s.modifier) => Err(format!("{pc} no admite hijos")),
            Some(_) => Ok(()),
        }
    }
}

pub fn is_base_part(class: &str) -> bool {
    matches!(class, "Part" | "MeshPart")
}

/// Classes that live in Workspace.
pub fn is_spatial(class: &str) -> bool {
    is_base_part(class) || matches!(class, "Model" | "SurfaceAppearance" | "Attachment" | "Bone" | "WeldConstraint" | "Motor6D")
}

fn check_spatial(class: &str, parent: Option<&str>) -> Result<(), std::string::String> {
    let ok = match class {
        "Model" | "Part" | "MeshPart" => parent.is_none_or(|p| p == "Model" || is_base_part(p)),
        "SurfaceAppearance" => parent == Some("MeshPart"),
        "Attachment" => parent.is_some_and(is_base_part),
        "Bone" => parent.is_some_and(|p| p == "Bone" || is_base_part(p)),
        _ => parent.is_some_and(|p| p == "Model" || is_base_part(p)),
    };
    if ok {
        Ok(())
    } else {
        Err(format!("{class} no puede estar en {}", parent.unwrap_or("la raíz")))
    }
}

const BASE_PART: &[PropSpec] = &[
    p("CFrame", CFrame),
    p("Size", Vector3),
    p("Color", Color3),
    e("Material", "Material"),
    p("Transparency", Number),
    p("Reflectance", Number),
    p("Anchored", Bool),
    p("CanCollide", Bool),
    p("CastShadow", Bool),
    p("Massless", Bool),
];
const PART: &[PropSpec] = &[e("Shape", "PartType")];
const MESH_PART: &[PropSpec] = &[p("MeshId", Content), e("CollisionFidelity", "CollisionFidelity"), e("RenderFidelity", "RenderFidelity"), p("DoubleSided", Bool)];
const SURFACE: &[PropSpec] = &[p("ColorMap", Content), p("NormalMap", Content), p("MetalnessMap", Content), p("RoughnessMap", Content), e("AlphaMode", "AlphaMode"), p("Color", Color3)];
const JOINT: &[PropSpec] = &[p("Part0", Ref), p("Part1", Ref), p("Enabled", Bool)];

const GUI_OBJECT: &[PropSpec] = &[
    p("Position", UDim2),
    p("Size", UDim2),
    p("AnchorPoint", Vector2),
    p("BackgroundColor3", Color3),
    p("BackgroundTransparency", Number),
    p("BorderSizePixel", Number),
    p("Visible", Bool),
    p("ZIndex", Number),
    p("LayoutOrder", Number),
    p("Rotation", Number),
    p("ClipsDescendants", Bool),
    e("AutomaticSize", "AutomaticSize"),
];
const TEXT: &[PropSpec] = &[
    p("Text", String),
    p("TextColor3", Color3),
    p("TextSize", Number),
    p("TextScaled", Bool),
    p("TextWrapped", Bool),
    p("TextTransparency", Number),
    p("RichText", Bool),
    e("Font", "Font"),
    e("TextXAlignment", "TextXAlignment"),
    e("TextYAlignment", "TextYAlignment"),
];
const IMAGE: &[PropSpec] = &[
    p("Image", Content),
    p("ImageColor3", Color3),
    p("ImageTransparency", Number),
    e("ScaleType", "ScaleType"),
    p("SliceCenter", Rect),
    p("SliceScale", Number),
    p("ImageRectOffset", Vector2),
    p("ImageRectSize", Vector2),
];
const BUTTON: &[PropSpec] = &[p("AutoButtonColor", Bool)];
const SCREEN_GUI: &[PropSpec] = &[p("Enabled", Bool), p("ResetOnSpawn", Bool), p("IgnoreGuiInset", Bool), p("DisplayOrder", Number), e("ZIndexBehavior", "ZIndexBehavior")];
const UI_CORNER: &[PropSpec] = &[p("CornerRadius", UDim)];
const UI_STROKE: &[PropSpec] = &[p("Color", Color3), p("Thickness", Number), p("Transparency", Number), e("ApplyStrokeMode", "ApplyStrokeMode")];
const UI_PADDING: &[PropSpec] = &[p("PaddingTop", UDim), p("PaddingBottom", UDim), p("PaddingLeft", UDim), p("PaddingRight", UDim)];
const UI_LIST: &[PropSpec] = &[p("Padding", UDim), e("FillDirection", "FillDirection"), e("SortOrder", "SortOrder"), e("HorizontalAlignment", "HorizontalAlignment"), e("VerticalAlignment", "VerticalAlignment")];
const UI_GRID: &[PropSpec] = &[p("CellSize", UDim2), p("CellPadding", UDim2), e("SortOrder", "SortOrder"), e("FillDirection", "FillDirection")];
const UI_ASPECT: &[PropSpec] = &[p("AspectRatio", Number)];

pub static CLASSES: &[ClassSpec] = &[
    ClassSpec { name: "ScreenGui", groups: &[SCREEN_GUI], top_level: true, modifier: false },
    ClassSpec { name: "Frame", groups: &[GUI_OBJECT], top_level: false, modifier: false },
    ClassSpec { name: "TextLabel", groups: &[GUI_OBJECT, TEXT], top_level: false, modifier: false },
    ClassSpec { name: "TextButton", groups: &[GUI_OBJECT, TEXT, BUTTON], top_level: false, modifier: false },
    ClassSpec { name: "ImageLabel", groups: &[GUI_OBJECT, IMAGE], top_level: false, modifier: false },
    ClassSpec { name: "ImageButton", groups: &[GUI_OBJECT, IMAGE, BUTTON], top_level: false, modifier: false },
    ClassSpec { name: "UICorner", groups: &[UI_CORNER], top_level: false, modifier: true },
    ClassSpec { name: "UIStroke", groups: &[UI_STROKE], top_level: false, modifier: true },
    ClassSpec { name: "UIPadding", groups: &[UI_PADDING], top_level: false, modifier: true },
    ClassSpec { name: "UIListLayout", groups: &[UI_LIST], top_level: false, modifier: true },
    ClassSpec { name: "UIGridLayout", groups: &[UI_GRID], top_level: false, modifier: true },
    ClassSpec { name: "UIAspectRatioConstraint", groups: &[UI_ASPECT], top_level: false, modifier: true },
    ClassSpec { name: "Model", groups: &[&[p("WorldPivot", CFrame)]], top_level: true, modifier: false },
    ClassSpec { name: "Part", groups: &[BASE_PART, PART], top_level: true, modifier: false },
    ClassSpec { name: "MeshPart", groups: &[BASE_PART, MESH_PART], top_level: true, modifier: false },
    ClassSpec { name: "SurfaceAppearance", groups: &[SURFACE], top_level: false, modifier: true },
    ClassSpec { name: "Attachment", groups: &[&[p("CFrame", CFrame)]], top_level: false, modifier: true },
    ClassSpec { name: "Bone", groups: &[&[p("CFrame", CFrame)]], top_level: false, modifier: true },
    ClassSpec { name: "WeldConstraint", groups: &[JOINT], top_level: false, modifier: true },
    ClassSpec { name: "Motor6D", groups: &[JOINT, &[p("C0", CFrame), p("C1", CFrame)]], top_level: false, modifier: true },
];

pub fn class_spec(name: &str) -> Option<&'static ClassSpec> {
    CLASSES.iter().find(|c| c.name == name)
}

pub fn is_gui_object(class: &str) -> bool {
    matches!(class, "Frame" | "TextLabel" | "TextButton" | "ImageLabel" | "ImageButton")
}
