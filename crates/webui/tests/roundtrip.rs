use creativity_commands::Command;
use creativity_core::{Color3, NodeId, ProjectId, UDim, UDim2, Value, Vector2};
use creativity_document::{Document, Node};
use creativity_webui::{export_html, export_tsx, fidelity, import_html, import_tsx, Fidelity};

fn id(s: &str) -> NodeId {
    NodeId::from_raw(s)
}

fn sample() -> Document {
    let mut d = Document::new_ui(ProjectId::new(), "HUD");
    let u2 = |a, b, c, e| Value::UDim2(UDim2::new(a, b, c, e));
    d.insert(Node::new("ScreenGui", "HUD").with_id("hud").prop("IgnoreGuiInset", Value::Bool(true)), None, None).unwrap();
    d.insert(
        Node::new("Frame", "Panel")
            .with_id("panel")
            .prop("Position", u2(0.5, 0, 1.0, -24))
            .prop("Size", u2(0.0, 320, 0.0, 200))
            .prop("AnchorPoint", Value::Vector2(Vector2 { x: 0.5, y: 1.0 }))
            .prop("BackgroundColor3", Value::Color3(Color3::rgb8(20, 24, 32)))
            .prop("BackgroundTransparency", Value::Number(0.2))
            .prop("BorderSizePixel", Value::Number(0.0)),
        Some(id("hud")),
        None,
    )
    .unwrap();
    d.insert(Node::new("UICorner", "Corner").with_id("corner").prop("CornerRadius", Value::UDim(UDim { scale: 0.0, offset: 12 })), Some(id("panel")), None).unwrap();
    d.insert(
        Node::new("UIStroke", "Stroke").with_id("stroke").prop("Color", Value::Color3(Color3::rgb8(255, 255, 255))).prop("Thickness", Value::Number(2.0)).prop("Transparency", Value::Number(0.5)),
        Some(id("panel")),
        None,
    )
    .unwrap();
    d.insert(
        Node::new("UIListLayout", "List").with_id("list").prop("Padding", Value::UDim(UDim { scale: 0.0, offset: 8 })).prop("HorizontalAlignment", Value::enum_item("HorizontalAlignment", "Center")),
        Some(id("panel")),
        None,
    )
    .unwrap();
    d.insert(
        Node::new("TextLabel", "Title")
            .with_id("title")
            .prop("Size", u2(1.0, 0, 0.0, 40))
            .prop("Text", Value::String("Misión \"1\" <hoy>".into()))
            .prop("TextColor3", Value::Color3(Color3::rgb8(255, 220, 0)))
            .prop("TextSize", Value::Number(24.0))
            .prop("Font", Value::enum_item("Font", "GothamBold"))
            .prop("TextXAlignment", Value::enum_item("TextXAlignment", "Left"))
            .prop("BackgroundTransparency", Value::Number(1.0))
            .prop("LayoutOrder", Value::Number(1.0)),
        Some(id("panel")),
        None,
    )
    .unwrap();
    d.insert(
        Node::new("TextButton", "Play Button").with_id("play").prop("Size", u2(0.0, 220, 0.0, 56)).prop("Text", Value::String("Jugar".into())).prop("AutoButtonColor", Value::Bool(false)),
        Some(id("panel")),
        None,
    )
    .unwrap();
    d.insert(
        Node::new("ImageLabel", "Icon").with_id("icon").prop("Image", Value::Content("rbxassetid://123".into())).prop("ScaleType", Value::enum_item("ScaleType", "Fit")).prop("Visible", Value::Bool(false)),
        Some(id("panel")),
        None,
    )
    .unwrap();
    d
}

fn apply(doc: &mut Document, cmd: Option<Command>) {
    if let Some(c) = cmd {
        c.apply(doc).unwrap();
    }
}

#[test]
fn untouched_html_round_trips_with_no_changes() {
    let d = sample();
    let e = export_html(&d, "hud.css");
    assert!(e.html.contains("data-creativity-id=\"play\""));
    assert!(e.html.contains("data-creativity-modifiers=\"UICorner:corner UIStroke:stroke UIListLayout:list\""));
    assert!(e.css.contains("left: 50%;") && e.css.contains("top: calc(100% - 24px);"));
    assert!(e.css.contains("transform: translate(-50%, -100%);"));
    assert!(e.css.contains("background-color: rgba(20, 24, 32, 0.8);"));
    assert!(e.css.contains("border-radius: 12px;") && e.css.contains("outline: 2px solid rgba(255, 255, 255, 0.5);"));
    assert!(e.css.contains("flex-direction: column;") && e.css.contains("gap: 8px;"));
    let imp = import_html(&d, &e.html, &e.css).unwrap();
    assert!(imp.command.is_none(), "{:?}", imp.changes);
    assert!(imp.unreflected.is_empty(), "{:?}", imp.unreflected);
    assert!(imp.verified);
}

#[test]
fn untouched_tsx_round_trips_with_no_changes() {
    let d = sample();
    let e = export_tsx(&d);
    assert_eq!(e.screens.len(), 1);
    let s = &e.screens[0];
    assert_eq!(s.component, "HUD");
    assert!(s.source.contains("export interface HUDProps"));
    assert!(s.source.contains("playButton?: () => void;"));
    assert!(s.source.contains("{props.texts?.playButton ?? \"Jugar\"}"));
    assert!(s.source.contains("data-creativity-id=\"title\""));
    let imp = import_tsx(&d, &[&s.source]).unwrap();
    assert!(imp.command.is_none(), "{:?}", imp.changes);
    assert!(imp.unreflected.is_empty(), "{:?}", imp.unreflected);
}

#[test]
fn simple_html_edits_become_commands_and_keep_ids() {
    let mut d = sample();
    let e = export_html(&d, "hud.css");
    let html = e.html.replace(">Jugar<", ">Empezar<").replace("data-creativity-name=\"Panel\"", "data-creativity-name=\"Panel principal\"");
    let css = e
        .css
        .replace("color: rgb(255, 220, 0);", "color: #ff0000;")
        .replace("width: 220px;", "width: 260px;")
        .replace("border-radius: 12px;", "border-radius: 16px;")
        .replace("gap: 8px;", "gap: 10px;");
    // Hand-written inline style wins over the stylesheet.
    let html = html.replace("data-creativity-id=\"icon\"", "data-creativity-id=\"icon\" style=\"display: block\"");
    let imp = import_html(&d, &html, &css).unwrap();
    assert!(imp.verified, "{:?}", imp.unreflected);
    assert!(imp.unreflected.is_empty(), "{:?}", imp.unreflected);
    let props: Vec<&str> = imp.changes.iter().map(|c| c.property.as_str()).collect();
    for p in ["Text", "TextColor3", "Size", "CornerRadius", "Padding", "Visible", "(nombre)"] {
        assert!(props.contains(&p), "{p} not in {props:?}");
    }
    let before: Vec<NodeId> = d.nodes.keys().cloned().collect();
    apply(&mut d, imp.command);
    assert_eq!(before, d.nodes.keys().cloned().collect::<Vec<_>>(), "ids are kept");
    let n = |s: &str| d.get(&id(s)).unwrap().clone();
    assert_eq!(n("play").get("Text"), Some(&Value::String("Empezar".into())));
    assert_eq!(n("play").get("Size"), Some(&Value::UDim2(UDim2::from_offset(260, 56))));
    assert_eq!(n("title").get("TextColor3").and_then(Value::as_color3).unwrap().to_rgb8(), [255, 0, 0]);
    assert_eq!(n("corner").get("CornerRadius"), Some(&Value::UDim(UDim { scale: 0.0, offset: 16 })));
    assert_eq!(n("list").get("Padding"), Some(&Value::UDim(UDim { scale: 0.0, offset: 10 })));
    assert_eq!(n("icon").get("Visible"), Some(&Value::Bool(true)));
    assert_eq!(n("panel").name, "Panel principal");
    // Exporting again and importing gives nothing new.
    let e2 = export_html(&d, "hud.css");
    assert!(import_html(&d, &e2.html, &e2.css).unwrap().command.is_none());
}

#[test]
fn simple_tsx_edits_become_commands() {
    let mut d = sample();
    let src = export_tsx(&d).screens.remove(0).source;
    let src = src
        .replace("?? \"Jugar\"", "?? \"Start\"")
        .replace("backgroundColor: \"rgba(20, 24, 32, 0.8)\"", "backgroundColor: \"rgb(0, 0, 255)\"")
        .replace("fontSize: \"24px\"", "fontSize: 30")
        .replace("left: \"50%\"", "left: \"calc(50% + 10px)\"");
    let imp = import_tsx(&d, &[&src]).unwrap();
    assert!(imp.verified && imp.unreflected.is_empty(), "{:?}", imp.unreflected);
    apply(&mut d, imp.command);
    let n = |s: &str| d.get(&id(s)).unwrap().clone();
    assert_eq!(n("play").get("Text"), Some(&Value::String("Start".into())));
    assert_eq!(n("panel").get("BackgroundTransparency"), Some(&Value::Number(0.0)));
    assert_eq!(n("panel").get("BackgroundColor3").and_then(Value::as_color3).unwrap().to_rgb8(), [0, 0, 255]);
    assert_eq!(n("title").get("TextSize"), Some(&Value::Number(30.0)));
    assert_eq!(n("panel").get("Position"), Some(&Value::UDim2(UDim2::new(0.5, 10, 1.0, -24))));
    let again = export_tsx(&d).screens.remove(0).source;
    assert!(import_tsx(&d, &[&again]).unwrap().command.is_none());
}

#[test]
fn modifiers_are_created_and_removed() {
    let mut d = sample();
    let e = export_html(&d, "x.css");
    // Drop the stroke from the panel, add a corner to the button.
    let css = e.css.replace("  outline: 2px solid rgba(255, 255, 255, 0.5);\n", "");
    let html = e.html.replace("data-creativity-id=\"play\"", "data-creativity-id=\"play\" style=\"border-radius: 50%\"");
    let imp = import_html(&d, &html, &css).unwrap();
    assert!(imp.verified, "{:?}", imp.unreflected);
    apply(&mut d, imp.command);
    assert!(d.get(&id("stroke")).is_none());
    let corner = d.get(&id("play")).unwrap().children.iter().map(|c| &d.nodes[c]).find(|c| c.class == "UICorner").unwrap();
    assert_eq!(corner.get("CornerRadius"), Some(&Value::UDim(UDim { scale: 0.5, offset: 0 })));
}

#[test]
fn what_cannot_be_reflected_is_reported() {
    let d = sample();
    let e = export_html(&d, "x.css");
    let css = e.css.replace("gap: 8px;", "gap: 8px;\n  box-shadow: 0 0 4px black;");
    let html = e
        .html
        .replace("</body>", "<div>nuevo</div></body>")
        .replace("<span data-creativity-id=\"title\"", "<span data-creativity-id=\"title\" style=\"font-family: Comic Sans MS\"")
        .replace(&format!("<div data-creativity-id=\"icon\"{}", e.html.split("<div data-creativity-id=\"icon\"").nth(1).unwrap().split("</div>").next().unwrap()), "")
        .replace("data-creativity-id=\"hud\"", "data-creativity-id=\"hud\"><p data-creativity-id=\"ghost\">x</p");
    let imp = import_html(&d, &html, &css).unwrap();
    let all = imp.unreflected.join("\n");
    assert!(all.contains("box-shadow"), "{all}");
    assert!(all.contains("Comic Sans MS"), "{all}");
    assert!(all.contains("«Icon»: no aparece en el código"), "{all}");
    assert!(all.contains("«ghost» no está en el documento"), "{all}");
    assert!(d.get(&id("icon")).is_some());
}

#[test]
fn reparenting_in_the_markup_moves_the_node() {
    let mut d = sample();
    d.insert(Node::new("Frame", "Side").with_id("side").prop("Size", Value::UDim2(UDim2::from_offset(100, 100))), Some(id("hud")), None).unwrap();
    let e = export_html(&d, "x.css");
    // Move the Side frame inside the panel.
    let side_start = e.html.find("    <div data-creativity-id=\"side\"").unwrap();
    let side_end = e.html[side_start..].find("</div>\n").unwrap() + side_start + 7;
    let side = e.html[side_start..side_end].to_string();
    let html = e.html.replace(&side, "").replace("<button data-creativity-id=\"play\"", &format!("{side}<button data-creativity-id=\"play\""));
    let imp = import_html(&d, &html, &e.css).unwrap();
    apply(&mut d, imp.command);
    assert_eq!(d.get(&id("side")).unwrap().parent, Some(id("panel")));
}

#[test]
fn fidelity_report_per_property() {
    let d = sample();
    let r = fidelity(&d);
    let f = |n: &str, p: &str| r.get(&id(n), p).map(|e| e.fidelity);
    assert_eq!(f("panel", "Position"), Some(Fidelity::Exact));
    assert_eq!(f("panel", "BorderSizePixel"), Some(Fidelity::Lost));
    assert_eq!(f("title", "Font"), Some(Fidelity::Approximate));
    assert_eq!(f("title", "Text"), Some(Fidelity::Exact));
    assert_eq!(f("icon", "Image"), Some(Fidelity::Approximate));
    assert_eq!(f("hud", "IgnoreGuiInset"), Some(Fidelity::Lost));
    assert_eq!(f("play", "AutoButtonColor"), Some(Fidelity::Lost));
    assert_eq!(f("corner", "CornerRadius"), Some(Fidelity::Exact));
    assert!(r.summary().contains("exactas"));
    assert!(r.details().iter().any(|l| l.contains("Font (aproximado)")));
    assert_eq!(export_html(&d, "x").report, r);
}

#[test]
fn grid_and_scale_values_round_trip() {
    let mut d = Document::new_ui(ProjectId::new(), "Inv");
    d.insert(Node::new("ScreenGui", "Inventario").with_id("g"), None, None).unwrap();
    d.insert(Node::new("Frame", "Grid").with_id("f").prop("Size", Value::UDim2(UDim2::new(0.42, 0, 0.333, 10))).prop("Rotation", Value::Number(15.0)), Some(id("g")), None).unwrap();
    d.insert(
        Node::new("UIGridLayout", "Layout").with_id("l").prop("CellSize", Value::UDim2(UDim2::from_offset(64, 64))).prop("CellPadding", Value::UDim2(UDim2::from_offset(4, 6))),
        Some(id("f")),
        None,
    )
    .unwrap();
    d.insert(Node::new("ImageButton", "Slot").with_id("s").prop("Size", Value::UDim2(UDim2::from_offset(1, 1))), Some(id("f")), None).unwrap();
    let e = export_html(&d, "x.css");
    assert!(e.css.contains("grid-template-columns: repeat(auto-fill, 64px);") && e.css.contains("gap: 6px 4px;"));
    assert!(e.css.contains("width: 42%;") && e.css.contains("height: calc(33.3% + 10px);") && e.css.contains("rotate(15deg)"));
    assert!(import_html(&d, &e.html, &e.css).unwrap().command.is_none());
    let css = e.css.replace("repeat(auto-fill, 64px)", "repeat(auto-fill, 80px)").replace("rotate(15deg)", "rotate(30deg)");
    let imp = import_html(&d, &e.html, &css).unwrap();
    apply(&mut d, imp.command);
    assert_eq!(d.get(&id("l")).unwrap().get("CellSize"), Some(&Value::UDim2(UDim2::new(0.0, 80, 0.0, 64))));
    assert_eq!(d.get(&id("f")).unwrap().get("Rotation"), Some(&Value::Number(30.0)));
    let tsx = export_tsx(&d);
    assert_eq!(tsx.screens[0].component, "Inventario");
    assert!(tsx.screens[0].source.contains("slot?: () => void;"));
    assert!(import_tsx(&d, &[&tsx.screens[0].source]).unwrap().command.is_none());
}

#[test]
fn many_alternating_edits_keep_ids_and_state() {
    let mut d = sample();
    let ids: Vec<NodeId> = d.nodes.keys().cloned().collect();
    for i in 0..50 {
        if i % 2 == 0 {
            let e = export_html(&d, "x.css");
            let html = e.html.replace(&format!(">{}<", d.get(&id("play")).unwrap().get("Text").and_then(Value::as_str).unwrap()), &format!(">Jugar {i}<"));
            let imp = import_html(&d, &html, &e.css).unwrap();
            assert!(imp.verified);
            apply(&mut d, imp.command);
        } else {
            // Canvas edit, then the TSX must come back unchanged.
            Command::SetProperty { id: id("play"), property: "Size".into(), value: Some(Value::UDim2(UDim2::from_offset(200 + i, 50))) }.apply(&mut d).unwrap();
            let src = export_tsx(&d).screens.remove(0).source;
            assert!(src.contains(&format!("width: \"{}px\"", 200 + i)));
            assert!(import_tsx(&d, &[&src]).unwrap().command.is_none());
        }
    }
    assert_eq!(ids, d.nodes.keys().cloned().collect::<Vec<_>>());
    assert_eq!(d.get(&id("play")).unwrap().get("Text"), Some(&Value::String("Jugar 48".into())));
    d.check_integrity().unwrap();
}
