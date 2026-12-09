//! Pure editing logic behind the canvas, the Properties panel and live sync.

use creativity_core::{Color3, UDim, UDim2, Value, ValueKind, Vector2};
use creativity_sync::Status;

/// Edges being dragged: -1 = left/top, 1 = right/bottom, 0 = not moving.
pub type Handle = (i8, i8);
pub const HANDLES: [Handle; 8] = [(-1, -1), (0, -1), (1, -1), (1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0)];

/// Nearest multiple of `grid` (grid <= 1 disables snapping).
pub fn snap(v: f32, grid: i32) -> i32 {
    if grid <= 1 {
        v.round() as i32
    } else {
        (v / grid as f32).round() as i32 * grid
    }
}

fn resize_axis(edge: i8, delta: f32, px: f32, anchor: f32, pos: UDim, size: UDim, grid: i32) -> (UDim, UDim) {
    if edge == 0 {
        return (pos, size);
    }
    let wanted = snap(size.offset as f32 + delta * edge as f32, grid);
    // Never below one pixel, whatever part of the size comes from Scale.
    let min = size.offset + (1.0 - px).ceil() as i32;
    let new = wanted.max(min);
    let grow = (new - size.offset) as f32;
    // Keep the opposite edge still, taking the anchor into account.
    let shift = if edge > 0 { anchor * grow } else { -(1.0 - anchor) * grow };
    (UDim { offset: pos.offset + shift.round() as i32, ..pos }, UDim { offset: new, ..size })
}

/// New (Position, Size) after dragging `handle` by `delta` pixels from a node that measured `px`.
pub fn resize(handle: Handle, delta: (f32, f32), px: (f32, f32), anchor: Vector2, pos: UDim2, size: UDim2, grid: i32) -> (UDim2, UDim2) {
    let (xp, xs) = resize_axis(handle.0, delta.0, px.0, anchor.x, pos.x, size.x, grid);
    let (yp, ys) = resize_axis(handle.1, delta.1, px.1, anchor.y, pos.y, size.y, grid);
    (UDim2 { x: xp, y: yp }, UDim2 { x: xs, y: ys })
}

/// Roblox's value for a property that the document does not set.
pub fn default_value(class: &str, prop: &str, kind: ValueKind) -> Value {
    match kind {
        ValueKind::Bool => Value::Bool(matches!(prop, "Visible" | "Enabled" | "ResetOnSpawn" | "AutoButtonColor")),
        ValueKind::Number => Value::Number(match prop {
            "TextSize" => 14.0,
            "ZIndex" | "SliceScale" | "BorderSizePixel" | "Thickness" | "AspectRatio" => 1.0,
            _ => 0.0,
        }),
        ValueKind::Color3 => Value::Color3(match prop {
            "BackgroundColor3" => Color3::rgb8(163, 162, 165),
            "TextColor3" => Color3::rgb8(27, 42, 53),
            "Color" => Color3::rgb8(0, 0, 0),
            _ => Color3::rgb8(255, 255, 255),
        }),
        ValueKind::UDim => Value::UDim(UDim { scale: 0.0, offset: if prop == "CornerRadius" { 8 } else { 0 } }),
        ValueKind::UDim2 => Value::UDim2(match prop {
            "Size" => creativity_ui_editor::layout::default_size(class),
            "CellSize" => UDim2::from_offset(100, 100),
            "CellPadding" => UDim2::from_offset(5, 5),
            _ => UDim2::from_offset(0, 0),
        }),
        ValueKind::Vector2 => Value::Vector2(Vector2 { x: 0.0, y: 0.0 }),
        ValueKind::Rect => Value::Rect(creativity_core::Rect { min: Vector2 { x: 0.0, y: 0.0 }, max: Vector2 { x: 0.0, y: 0.0 } }),
        ValueKind::String => Value::String(
            match class {
                "TextButton" => "Button",
                "TextLabel" => "Label",
                _ => "",
            }
            .into(),
        ),
        ValueKind::Content => Value::Content(String::new()),
        ValueKind::Vector3 => Value::Vector3(creativity_core::Vector3::ONE),
        ValueKind::CFrame => Value::CFrame(Default::default()),
        ValueKind::Ref => Value::Ref(creativity_core::NodeId::from_raw("")),
        ValueKind::Enum => {
            let item = match prop {
                "Font" => "SourceSans",
                "TextXAlignment" | "TextYAlignment" => "Center",
                "ScaleType" => "Stretch",
                "ZIndexBehavior" => "Global",
                "ApplyStrokeMode" => "Contextual",
                "FillDirection" if class == "UIGridLayout" => "Horizontal",
                "FillDirection" => "Vertical",
                "SortOrder" => "LayoutOrder",
                "HorizontalAlignment" => "Left",
                "VerticalAlignment" => "Top",
                "AutomaticSize" => "None",
                _ => "",
            };
            Value::enum_item(prop, item)
        }
    }
}

/// Properties-panel sections, in display order.
pub const CATEGORIES: [&str; 6] = ["Apariencia", "Datos", "Texto", "Imagen", "Distribución", "Comportamiento"];

pub fn category(prop: &str) -> &'static str {
    match prop {
        "Position" | "Size" | "AutomaticSize" | "AnchorPoint" | "Rotation" | "ZIndex" | "LayoutOrder" | "DisplayOrder" => "Datos",
        p if p == "Font" || p == "RichText" || p.starts_with("Text") => "Texto",
        p if p == "ScaleType" || p.starts_with("Slice") || p.starts_with("Image") => "Imagen",
        p if p.contains("Padding") || p.ends_with("Alignment") => "Distribución",
        "CellSize" | "FillDirection" | "SortOrder" | "AspectRatio" => "Distribución",
        "Enabled" | "ResetOnSpawn" | "IgnoreGuiInset" | "ZIndexBehavior" | "AutoButtonColor" | "ClipsDescendants" => "Comportamiento",
        _ => "Apariencia",
    }
}

/// Whether live sync may start a batch now. Merge batches never overwrite
/// Studio edits, so divergence does not block; conflicts need the user.
pub fn live_ready(enabled: bool, connected: bool, status: &Status, already_sent: bool, idle_ms: u128, conflicts: usize) -> bool {
    enabled && connected && !already_sent && idle_ms >= 250 && conflicts == 0 && !matches!(status, Status::Applying { .. } | Status::PausedPlay)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PluginState {
    Missing,
    Outdated,
    Current,
}

pub fn plugin_state(installed: Option<&[u8]>, built: &[u8]) -> PluginState {
    match installed {
        None => PluginState::Missing,
        Some(b) if b == built => PluginState::Current,
        Some(_) => PluginState::Outdated,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A0: Vector2 = Vector2 { x: 0.0, y: 0.0 };

    #[test]
    fn right_bottom_resize_keeps_top_left() {
        let (p, s) = resize((1, 1), (20.0, 10.0), (100.0, 50.0), A0, UDim2::from_offset(5, 5), UDim2::from_offset(100, 50), 1);
        assert_eq!((p, s), (UDim2::from_offset(5, 5), UDim2::from_offset(120, 60)));
    }

    #[test]
    fn left_resize_keeps_right_edge() {
        let (p, s) = resize((-1, 0), (-30.0, 99.0), (100.0, 50.0), A0, UDim2::from_offset(50, 5), UDim2::from_offset(100, 50), 1);
        assert_eq!((p, s), (UDim2::from_offset(20, 5), UDim2::from_offset(130, 50)));
    }

    #[test]
    fn anchored_resize_keeps_opposite_edges() {
        let a = Vector2 { x: 1.0, y: 0.5 };
        let (p, s) = resize((1, -1), (10.0, -20.0), (96.0, 96.0), a, UDim2::new(1.0, -24, 0.5, 0), UDim2::from_offset(96, 96), 1);
        assert_eq!(s, UDim2::from_offset(106, 116));
        assert_eq!(p, UDim2::new(1.0, -14, 0.5, -10));
    }

    #[test]
    fn resize_never_collapses_scaled_size() {
        let (_, s) = resize((1, 0), (-5000.0, 0.0), (320.0, 40.0), A0, UDim2::from_offset(0, 0), UDim2::new(0.5, 0, 0.0, 40), 1);
        assert_eq!(s.x, UDim { scale: 0.5, offset: -319 });
    }

    #[test]
    fn snapping() {
        assert_eq!(snap(13.0, 8), 16);
        assert_eq!(snap(-13.0, 8), -16);
        assert_eq!(snap(13.4, 1), 13);
    }

    #[test]
    fn unset_properties_show_roblox_defaults() {
        assert_eq!(default_value("Frame", "Visible", ValueKind::Bool), Value::Bool(true));
        assert_eq!(default_value("Frame", "ClipsDescendants", ValueKind::Bool), Value::Bool(false));
        assert_eq!(default_value("TextLabel", "TextSize", ValueKind::Number), Value::Number(14.0));
        assert_eq!(default_value("Frame", "ZIndex", ValueKind::Number), Value::Number(1.0));
        // Every schema property has a default of the right kind with a usable enum item.
        for c in creativity_roblox::CLASSES.iter().filter(|c| !creativity_roblox::is_spatial(c.name)) {
            for p in c.properties() {
                let v = default_value(c.name, p.name, p.kind);
                assert!(creativity_roblox::validate_property(c.name, p.name, &v).is_ok(), "{}.{} {v:?}", c.name, p.name);
                assert!(CATEGORIES.contains(&category(p.name)));
            }
        }
    }

    #[test]
    fn live_sync_gate() {
        let ready = |st: &Status, sent, idle, conf| live_ready(true, true, st, sent, idle, conf);
        assert!(ready(&Status::Ready, false, 300, 0));
        assert!(ready(&Status::Diverged { count: 2 }, false, 300, 0));
        assert!(!ready(&Status::Ready, true, 300, 0));
        assert!(!ready(&Status::Ready, false, 100, 0));
        assert!(!ready(&Status::Ready, false, 300, 1));
        assert!(!ready(&Status::PausedPlay, false, 300, 0));
        assert!(!live_ready(false, true, &Status::Ready, false, 300, 0));
        assert!(!live_ready(true, false, &Status::Ready, false, 300, 0));
    }

    #[test]
    fn plugin_detection() {
        assert_eq!(plugin_state(None, b"x"), PluginState::Missing);
        assert_eq!(plugin_state(Some(b"y"), b"x"), PluginState::Outdated);
        assert_eq!(plugin_state(Some(b"x"), b"x"), PluginState::Current);
    }
}
