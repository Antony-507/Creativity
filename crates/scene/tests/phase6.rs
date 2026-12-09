//! Phase 6 acceptance (plan §16): «Editar textura y actualizar material sin
//! perder la escena». A material follows a graphic; painting on the surface
//! changes the graphic, «Actualizar» moves only that material to the new file,
//! the rest of the scene is untouched and everything can be undone. Extruding
//! faces writes a new mesh and never changes the source file.

use creativity_core::{Color3, NodeId, Value, Vector2, Vector3};
use creativity_document::{Document, Node, Project};
use creativity_graphics::derive;
use creativity_graphics::render::Images;
use creativity_scene::render::pick;
use creativity_scene::scene::{canonical, Ctx, Meshes};
use creativity_scene::xf::Vec3;
use creativity_scene::{modeling, shape, texture};
use creativity_session::EditSession;

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn v2(x: f32, y: f32) -> Value {
    Value::Vector2(Vector2 { x, y })
}

#[test]
fn painting_the_texture_updates_only_its_material() {
    let dir = Dir(std::env::temp_dir().join(format!("creativity-f6-{}", uuid::Uuid::new_v4())));
    let mut p = Project::create(&dir.0, "Juego").unwrap();
    p.add_document(&Document::new_ui(p.manifest.project_id.clone(), "HUD")).unwrap();
    // A box with UVs from 0 to 1 on every face.
    std::fs::write(dir.0.join("assets/originals/caja.glb"), canonical(&shape::primitive("Block"), "caja")).unwrap();
    std::fs::write(dir.0.join("assets/originals/normal.png"), creativity_graphics::render::png(&image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]))).unwrap()).unwrap();

    let mut scene = Document::new_scene(p.manifest.project_id.clone(), "Props");
    let model = Node::new("Model", "Cofre");
    let m = model.id.clone();
    scene.insert(model, None, None).unwrap();
    let part = Node::new("MeshPart", "Caja").prop("Mesh", Value::String("assets/originals/caja.glb".into())).prop("Size", Value::Vector3(Vector3::new(4.0, 4.0, 4.0)));
    let box_id = part.id.clone();
    scene.insert(part, Some(m.clone()), None).unwrap();
    let sa = Node::new("SurfaceAppearance", "Material");
    let sa_id = sa.id.clone();
    scene.insert(sa, Some(box_id.clone()), None).unwrap();
    let other = Node::new("Part", "Tapa").prop("CFrame", Value::CFrame(creativity_scene::xf::Xf::at(Vec3::new(0.0, 3.0, 0.0)).into()));
    let other_id = other.id.clone();
    scene.insert(other, Some(m.clone()), None).unwrap();
    scene.insert(Node::new("SurfaceAppearance", "Relieve").prop("NormalFile", Value::String("assets/originals/normal.png".into())), Some(other_id.clone()), None).unwrap();
    p.add_document(&scene).unwrap();

    let mut g = Document::new_graphic(p.manifest.project_id.clone(), "Madera");
    let board = Node::new("Artboard", "Textura").prop("Size", v2(64.0, 64.0));
    let b = board.id.clone();
    g.insert(board, None, None).unwrap();
    g.insert(Node::new("Rectangle", "Fondo").prop("Size", v2(64.0, 64.0)).prop("Color", Value::Color3(Color3::rgb8(255, 255, 255))), Some(b.clone()), None).unwrap();
    p.add_document(&g).unwrap();
    drop(p);

    let (ui, _) = EditSession::open(&dir.0).unwrap();
    let (mut sc, _) = ui.open_document(&scene.document_id).unwrap();
    let (mut gr, _) = ui.open_document(&g.document_id).unwrap();
    let (images, meshes) = (Images::default(), Meshes::default());
    let tokens = ui.doc.design.clone();

    // Link: the material shows the graphic.
    let (out, create) = texture::output_of(&gr.doc, &b).unwrap();
    gr.execute(create.expect("the artboard had no output"), None, "test").unwrap();
    let built = derive::build_output(&gr.doc, &tokens, &ui.project, &images, &out).unwrap();
    sc.execute(texture::link(&sc.doc, &sa_id, &gr.doc, &built).unwrap(), None, "test").unwrap();
    assert_eq!(texture::consumers(&sc.doc, &gr.doc).len(), 1);
    let first = sc.doc.nodes[&sa_id].get(texture::MAP).and_then(Value::as_str).unwrap().to_string();
    assert!(texture::stale(&sc.doc, &gr.doc, &tokens, &ui.project, &images).is_empty());

    // Paint on the front face, through a pick like the 3D view does.
    let ctx = Ctx { project: Some(&ui.project), images: &images, meshes: &meshes };
    let roots = sc.doc.roots.clone();
    let hit = pick(&sc.doc, &ctx, &roots, Vec3::new(0.0, 0.0, 10.0), Vec3::new(0.0, 0.0, -1.0)).expect("the ray hits the box");
    assert_eq!(hit.id, box_id);
    let uv = texture::uv_of_hit(&sc.doc, &ctx, &hit).unwrap();
    assert!((uv[0] - 0.5).abs() < 0.01 && (uv[1] - 0.5).abs() < 0.01, "{uv:?}");
    let (_, dab) = texture::paint(&gr.doc, &b, uv, 8.0, Color3::rgb8(220, 20, 20)).unwrap();
    gr.execute(dab, None, "test").unwrap();
    // A second dab goes to the same paint layer.
    let (_, dab) = texture::paint(&gr.doc, &b, [0.1, 0.1], 4.0, Color3::rgb8(220, 20, 20)).unwrap();
    gr.execute(dab, None, "test").unwrap();
    assert_eq!(gr.doc.nodes[&b].children.iter().filter(|c| gr.doc.nodes[*c].class == "Paint").count(), 1);

    assert_eq!(texture::stale(&sc.doc, &gr.doc, &tokens, &ui.project, &images), std::slice::from_ref(&sa_id));
    let before = sc.doc.clone();
    let up = texture::update(&sc.doc, &gr.doc, &tokens, &ui.project, &images).unwrap().expect("one material changed");
    sc.execute(up, None, "test").unwrap();
    assert!(texture::update(&sc.doc, &gr.doc, &tokens, &ui.project, &images).unwrap().is_none(), "nothing left to update");
    assert!(texture::stale(&sc.doc, &gr.doc, &tokens, &ui.project, &images).is_empty());

    // Only the material changed, and only its color map.
    for (id, n) in &before.nodes {
        if id != &sa_id {
            assert_eq!(&sc.doc.nodes[id], n, "{} changed", n.name);
        }
    }
    let now = &sc.doc.nodes[&sa_id];
    let second = now.get(texture::MAP).and_then(Value::as_str).unwrap().to_string();
    assert_ne!(first, second);
    assert_eq!(now.properties.len(), before.nodes[&sa_id].properties.len());
    let px = |rel: &str, x: u32, y: u32| image::open(ui.project.resolve(rel).unwrap()).unwrap().to_rgba8().get_pixel(x, y).0;
    assert_eq!(px(&first, 32, 32)[..3], [255, 255, 255]);
    let red = px(&second, 32, 32);
    assert!(red[0] > 200 && red[1] < 60 && red[2] < 60, "{red:?}");
    assert_eq!(px(&second, 60, 60)[..3], [255, 255, 255], "far from the dab");

    // Undo goes back to the previous file; saving keeps the link.
    sc.undo("test").unwrap();
    assert_eq!(sc.doc.nodes[&sa_id].get(texture::MAP).and_then(Value::as_str), Some(first.as_str()));
    sc.redo("test").unwrap();
    sc.save().unwrap();
    gr.save().unwrap();
    let again = Project::open(&dir.0).unwrap().load_document(&scene.document_id).unwrap();
    assert_eq!(again.nodes[&sa_id].meta.graphic.as_ref().unwrap().output, out);
    assert_eq!(again.nodes[&sa_id].get(texture::MAP).and_then(Value::as_str), Some(second.as_str()));

    // Extrude the top of the box: a new file, the source stays as it was.
    let source = std::fs::read(dir.0.join("assets/originals/caja.glb")).unwrap();
    let mesh = meshes.source(Some(&ui.project), "assets/originals/caja.glb").unwrap();
    let top: Vec<usize> = (0..mesh.triangles.len()).filter(|f| mesh.face_normal(mesh.triangles[*f]).y > 0.9).collect();
    let (file, c) = modeling::extrude(&sc.doc, &ui.project, &meshes, &box_id, &top, 1.0).unwrap();
    sc.execute(c, None, "test").unwrap();
    assert_eq!(sc.doc.nodes[&box_id].get("Mesh").and_then(Value::as_str), Some(file.as_str()));
    assert!(ui.project.resolve(&file).unwrap().exists());
    let size = creativity_graphics::schema::vec3(&sc.doc.nodes[&box_id], "Size");
    assert!((size.y - 8.0).abs() < 1e-3 && (size.x - 4.0).abs() < 1e-3, "{size:?}");
    assert_eq!(std::fs::read(dir.0.join("assets/originals/caja.glb")).unwrap(), source, "the source file is not modified");
    let reread = meshes.source(Some(&ui.project), &file).unwrap();
    assert_eq!(reread.triangles.len(), mesh.triangles.len() + 2 * 4, "four walls of two triangles");
    sc.undo("test").unwrap();
    assert_eq!(sc.doc.nodes[&box_id].get("Mesh").and_then(Value::as_str), Some("assets/originals/caja.glb"));
    assert!(modeling::extrude(&sc.doc, &ui.project, &meshes, &other_id, &[0], 1.0).is_err(), "a Part has no mesh file");
    let _: Vec<NodeId> = texture::using(&sc.doc, &second);
}

/// A texture published from Studio with the user's own session: pixels go
/// out at most 1024 a side, the id that comes back is what the file sends.
#[test]
fn an_image_published_from_studio_is_sent_with_its_id() {
    use base64::Engine;
    use creativity_scene::studio::{image_link, link_image, studio_image, STUDIO_IMAGE_SIDE};
    let dir = Dir(std::env::temp_dir().join(format!("creativity-f6i-{}", uuid::Uuid::new_v4())));
    let p = Project::create(&dir.0, "Juego").unwrap();
    let big = image::RgbaImage::from_pixel(2048, 1024, image::Rgba([200, 10, 10, 255]));
    std::fs::write(dir.0.join("assets/originals/tex.png"), creativity_graphics::render::png(&big).unwrap()).unwrap();
    let rel = "assets/originals/tex.png";
    let img = studio_image(&p, rel).unwrap();
    assert_eq!((img.width, img.height, img.name.as_str()), (STUDIO_IMAGE_SIDE, 512, "tex"));
    let px = base64::engine::general_purpose::STANDARD.decode(&img.rgba).unwrap();
    assert_eq!(px.len(), 1024 * 512 * 4);
    assert_eq!(&px[..4], &[200, 10, 10, 255]);
    let cat = creativity_assets::Catalog::open(&p).unwrap();
    assert_eq!(image_link(Some(&cat), Some(&p), rel), None);
    assert!(link_image(&cat, &img.hash, rel, 0, "studio").is_err(), "no id, no link");
    link_image(&cat, &img.hash, rel, 4242, "studio").unwrap();
    assert_eq!(image_link(Some(&cat), Some(&p), rel), Some(4242));
    assert!(studio_image(&p, "assets/originals/no.png").is_err());
}
