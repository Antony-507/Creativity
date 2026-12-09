//! The JSON written by `integrations/figma/code.js`, captured from a real
//! Figma file (frame with texts, an ellipse, a star and an instance of a
//! component that is also selected).

use creativity_commands::{expand, History};
use creativity_core::ProjectId;
use creativity_document::{Document, Node};
use creativity_ui_editor::figma;
use std::collections::BTreeSet;

const EXPORT: &[u8] = include_bytes!("fixtures/figma-tienda.json");

#[test]
fn a_real_plugin_export_imports_and_reimports_without_changes() {
    let imp = figma::parse(EXPORT).unwrap();
    assert_eq!(imp.images.len(), 1, "the star travels as a picture");
    assert!(imp.notes.iter().all(|n| n.level == figma::Level::Approximate), "{:?}", imp.notes);

    let mut d = Document::new_ui(ProjectId::new(), "t");
    let gui = Node::new("ScreenGui", "Gui");
    let gid = gui.id.clone();
    d.insert(gui, None, None).unwrap();
    let m = figma::merge(&d, &imp, &gid, &BTreeSet::new()).unwrap();
    assert_eq!(m.created, 12);
    let mut h = History::new();
    let c = expand(&d, m.command.unwrap()).unwrap();
    h.execute(&mut d, c).unwrap();
    d.check_integrity().unwrap();

    let class = |name: &str| d.nodes.values().filter(|n| n.name == name).map(|n| n.class.clone()).collect::<Vec<_>>();
    assert_eq!(class("Estrella"), ["ImageLabel"]);
    assert_eq!(class("Button Comprar"), ["TextButton", "TextButton"]);
    let main = d.nodes.values().find(|n| n.name == "Button Comprar" && n.meta.component.is_some()).expect("component main");
    let inst = d.nodes.values().find(|n| n.name == "Button Comprar" && n.meta.component.is_none()).unwrap();
    assert_eq!(inst.meta.source.as_ref(), Some(&main.id), "the instance stays linked to its component");

    let again = figma::merge(&d, &figma::parse(EXPORT).unwrap(), &gid, &BTreeSet::new()).unwrap();
    assert!(again.command.is_none() && again.conflicts.is_empty());
}
