//! Built-in template for the first increment (plan §20): a health HUD, an
//! ability button and an image, inside one ScreenGui.

use creativity_core::{Color3, ProjectId, UDim, UDim2, Value, Vector2};
use creativity_document::{Document, Node};

pub const ABILITY_ICON_PATH: &str = "assets/originals/ability-icon.png";

pub fn hud_template(project_id: ProjectId) -> Document {
    let mut d = Document::new_ui(project_id, "HUD principal");
    let s = |t: &str| Value::String(t.to_string());
    let n = Value::Number;
    let c = |r, g, b| Value::Color3(Color3::rgb8(r, g, b));
    let u2 = |xs, xo, ys, yo| Value::UDim2(UDim2::new(xs, xo, ys, yo));
    let font = |f: &str| Value::enum_item("Font", f);

    let gui = Node::new("ScreenGui", "CreativityHUD").prop("ResetOnSpawn", Value::Bool(false)).prop("ZIndexBehavior", Value::enum_item("ZIndexBehavior", "Sibling"));
    let gui_id = gui.id.clone();
    d.insert(gui, None, None).unwrap();

    // Health bar: background frame + fill + label.
    let bar = Node::new("Frame", "HealthBar")
        .prop("AnchorPoint", Value::Vector2(Vector2 { x: 0.0, y: 1.0 }))
        .prop("Position", u2(0.0, 24, 1.0, -24))
        .prop("Size", u2(0.0, 320, 0.0, 34))
        .prop("BackgroundColor3", c(24, 24, 30))
        .prop("BackgroundTransparency", n(0.2))
        .prop("BorderSizePixel", n(0.0));
    let bar_id = bar.id.clone();
    d.insert(bar, Some(gui_id.clone()), None).unwrap();
    d.insert(Node::new("UICorner", "Corner").prop("CornerRadius", Value::UDim(UDim { scale: 0.0, offset: 8 })), Some(bar_id.clone()), None).unwrap();
    d.insert(Node::new("UIStroke", "Stroke").prop("Color", c(255, 255, 255)).prop("Thickness", n(1.5)).prop("Transparency", n(0.6)), Some(bar_id.clone()), None).unwrap();
    let fill = Node::new("Frame", "Fill").prop("Size", u2(0.8, 0, 1.0, 0)).prop("BackgroundColor3", c(220, 56, 72)).prop("BorderSizePixel", n(0.0));
    let fill_id = fill.id.clone();
    d.insert(fill, Some(bar_id.clone()), None).unwrap();
    d.insert(Node::new("UICorner", "Corner").prop("CornerRadius", Value::UDim(UDim { scale: 0.0, offset: 8 })), Some(fill_id), None).unwrap();
    d.insert(
        Node::new("TextLabel", "HealthLabel")
            .prop("Size", u2(1.0, 0, 1.0, 0))
            .prop("BackgroundTransparency", n(1.0))
            .prop("Text", s("80 / 100"))
            .prop("TextColor3", c(255, 255, 255))
            .prop("TextSize", n(18.0))
            .prop("Font", font("GothamBold"))
            .prop("ZIndex", n(2.0)),
        Some(bar_id),
        None,
    )
    .unwrap();

    // Ability button with icon.
    let btn = Node::new("TextButton", "AbilityButton")
        .prop("AnchorPoint", Value::Vector2(Vector2 { x: 1.0, y: 1.0 }))
        .prop("Position", u2(1.0, -24, 1.0, -24))
        .prop("Size", u2(0.0, 96, 0.0, 96))
        .prop("BackgroundColor3", c(40, 44, 60))
        .prop("Text", s("Q"))
        .prop("TextColor3", c(255, 214, 90))
        .prop("TextSize", n(22.0))
        .prop("Font", font("GothamBlack"))
        .prop("TextYAlignment", Value::enum_item("TextYAlignment", "Bottom"))
        .prop("AutoButtonColor", Value::Bool(true));
    let btn_id = btn.id.clone();
    d.insert(btn, Some(gui_id.clone()), None).unwrap();
    d.insert(Node::new("UICorner", "Corner").prop("CornerRadius", Value::UDim(UDim { scale: 0.5, offset: 0 })), Some(btn_id.clone()), None).unwrap();
    let mut icon = Node::new("ImageLabel", "AbilityIcon")
        .prop("AnchorPoint", Value::Vector2(Vector2 { x: 0.5, y: 0.5 }))
        .prop("Position", u2(0.5, 0, 0.42, 0))
        .prop("Size", u2(0.0, 52, 0.0, 52))
        .prop("BackgroundTransparency", n(1.0))
        .prop("ScaleType", Value::enum_item("ScaleType", "Fit"));
    icon.meta.local_image = Some(ABILITY_ICON_PATH.to_string());
    d.insert(icon, Some(btn_id), None).unwrap();
    d
}

#[cfg(test)]
mod tests {
    #[test]
    fn template_is_valid_except_pending_image() {
        let d = super::hud_template(creativity_core::ProjectId::new());
        d.check_integrity().unwrap();
        let r = crate::fidelity_report(&d);
        assert_eq!(r.issues.len(), 1, "{:?}", r.issues);
        assert_eq!(r.issues[0].property.as_deref(), Some("Image"));
    }
}
