//! F10: a texture shared by two models and an interface image keeps every
//! reference when it moves, whether it is moved from Creativity or by hand.

use creativity_assets::{broken, png, references, relocate, repair, retarget, Catalog};
use creativity_core::Value;
use creativity_document::{AssetLink, Document, Node, Project};

struct Fixture {
    project: Project,
    catalog: Catalog,
    rel: String,
    scene: Document,
    ui: Document,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.project.root);
    }
}

fn fixture() -> Fixture {
    let dir = std::env::temp_dir().join(format!("crt-reloc-{}", uuid::Uuid::new_v4()));
    let mut project = Project::create(&dir, "Torre").unwrap();
    let catalog = Catalog::open(&project).unwrap();
    let (a, _) = catalog.import_bytes(&project, "ladrillo", &png::ability_icon_png()).unwrap();
    let rel = a.rel_path.clone();
    std::fs::create_dir_all(dir.join("assets/meshes")).unwrap();
    std::fs::write(dir.join("assets/meshes/muro.glb"), b"glTF").unwrap();
    let mut scene = Document::new_scene(project.manifest.project_id.clone(), "Torre");
    for model in ["Muro norte", "Muro sur"] {
        let m = Node::new("MeshPart", model).prop("Mesh", Value::String("assets/meshes/muro.glb".into()));
        let mid = m.id.clone();
        scene.insert(m, None, None).unwrap();
        let s = Node::new("SurfaceAppearance", "Ladrillo").prop("ColorFile", Value::String(rel.clone())).prop("Name", Value::String("no es una ruta".into()));
        scene.insert(s, Some(mid), None).unwrap();
    }
    let mut ui = Document::new_ui(project.manifest.project_id.clone(), "HUD");
    let mut img = Node::new("ImageLabel", "Icono");
    img.meta.local_image = Some(rel.clone());
    ui.insert(img, None, None).unwrap();
    project.add_document(&scene).unwrap();
    project.add_document(&ui).unwrap();
    Fixture { project, catalog, rel, scene, ui }
}

#[test]
fn a_shared_texture_moved_from_creativity_keeps_both_models_and_the_interface() {
    let f = fixture();
    assert_eq!(references(&f.scene, &f.rel).len(), 2);
    let link = AssetLink { source_hash: f.catalog.by_path(&f.rel).unwrap().unwrap().sha256, asset_type: "Image".into(), owner: "user:1".into(), asset_id: 77, local_path: f.rel.clone(), uploaded_at_unix: 0 };
    f.catalog.put_link(&link).unwrap();

    let to = "assets/texturas/torre/ladrillo.png";
    let r = relocate(&f.project, &f.catalog, &f.rel, to, &[]).unwrap();
    assert_eq!((r.references, r.documents.len()), (3, 2), "{r:?}");
    assert!(!f.project.root.join(&f.rel).exists() && f.project.root.join(to).is_file());

    let scene = f.project.load_document(&f.scene.document_id).unwrap();
    let ui = f.project.load_document(&f.ui.document_id).unwrap();
    assert_eq!(references(&scene, to).len(), 2, "both models follow the texture");
    assert_eq!(references(&ui, to).len(), 1, "and so does the interface image");
    assert!(references(&scene, &f.rel).is_empty());
    let mesh = scene.nodes.values().find(|n| n.class == "MeshPart").unwrap();
    assert_eq!(mesh.properties["Mesh"], Value::String("assets/meshes/muro.glb".into()), "other paths are left alone");
    assert!(broken(&f.project, &f.catalog, &[&scene, &ui]).is_empty());

    let rec = f.catalog.by_path(to).unwrap().expect("the catalog follows the file");
    assert!(f.catalog.by_path(&f.rel).unwrap().is_none());
    assert_eq!(f.catalog.links_for(&rec.sha256).unwrap()[0].local_path, to, "the published link follows too: no new upload");
}

#[test]
fn a_texture_moved_by_hand_is_found_by_its_content_and_repaired() {
    let f = fixture();
    let to = "assets/otra-carpeta/ladrillo-final.png";
    std::fs::create_dir_all(f.project.root.join("assets/otra-carpeta")).unwrap();
    std::fs::rename(f.project.root.join(&f.rel), f.project.root.join(to)).unwrap();
    // An open document is left to its editor, which applies `retarget`.
    let b = broken(&f.project, &f.catalog, &[&f.ui]);
    assert_eq!(b.len(), 1);
    assert_eq!(b[0].found.as_deref(), Some(to));
    let mut ui = f.ui.clone();
    retarget(&ui, &f.rel, to).unwrap().apply(&mut ui).unwrap();
    assert_eq!(references(&ui, to).len(), 1);

    let (n, lost) = repair(&f.project, &f.catalog, std::slice::from_ref(&f.ui.document_id)).unwrap();
    assert_eq!((n, lost.len()), (2, 0));
    let scene = f.project.load_document(&f.scene.document_id).unwrap();
    assert_eq!(references(&scene, to).len(), 2);
    assert!(f.catalog.by_path(to).unwrap().is_some());
    let ui_on_disk = f.project.load_document(&f.ui.document_id).unwrap();
    assert_eq!(references(&ui_on_disk, &f.rel).len(), 1, "the open document was not rewritten behind its editor");
}

#[test]
fn a_lost_file_is_reported_and_bad_targets_are_refused() {
    let f = fixture();
    assert!(relocate(&f.project, &f.catalog, &f.rel, "fuera/ladrillo.png", &[]).unwrap_err().contains("assets/"));
    assert!(relocate(&f.project, &f.catalog, &f.rel, "assets/ladrillo.jpg", &[]).unwrap_err().contains("extensión"));
    assert!(relocate(&f.project, &f.catalog, &f.rel, "assets/../../x.png", &[]).is_err());
    std::fs::remove_file(f.project.root.join(&f.rel)).unwrap();
    let (n, lost) = repair(&f.project, &f.catalog, &[]).unwrap();
    assert_eq!((n, lost), (0, vec![f.rel.clone()]));
    assert!(relocate(&f.project, &f.catalog, &f.rel, "assets/b.png", &[]).unwrap_err().contains("no existe"));
}
