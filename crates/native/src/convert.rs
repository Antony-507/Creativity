//! Conversion of a `creativity_scene` document (Roblox parts: blocks, balls, cylinders,
//! wedges and imported meshes, with color, material and SurfaceAppearance maps) to a
//! render [`Scene`], plus the document's Render camera and light when present.

use crate::render::{Camera, Light, Material, MaterialMaps, MeshRef, Scene, SurfaceProps, Texture, V3};
use creativity_core::NodeId;
use creativity_document::{Document, Node};
use creativity_graphics::schema::{color, get, num, value};
use creativity_scene::render as sr;
use creativity_scene::scene::{profile, scale_of, surface, world, Ctx};
use creativity_scene::xf::Vec3;

/// Result of [`scene_from_creativity`].
pub struct CreativityScene {
    pub scene: Scene,
    /// The document's Render camera, or a three-quarter view framing the parts.
    pub camera: Camera,
    pub camera_from_document: bool,
    /// Parts converted.
    pub parts: usize,
}

fn lin(c: creativity_core::Color3) -> V3 {
    let f = creativity_scene::build::to_linear;
    V3(f(c.r), f(c.g), f(c.b))
}

/// Metalness and roughness of a Roblox material (same table as the viewport).
fn look(material: &str) -> (f32, f32) {
    match material {
        "Metal" | "DiamondPlate" => (0.9, 0.35),
        "CorrodedMetal" => (0.7, 0.7),
        "SmoothPlastic" => (0.0, 0.35),
        "Glass" | "Ice" => (0.0, 0.08),
        "Marble" => (0.0, 0.25),
        "Plastic" => (0.0, 0.55),
        _ => (0.0, 0.85),
    }
}

fn v3(v: Vec3) -> V3 { V3(v.x, v.y, v.z) }

/// Converts the visible parts under `roots` (all non-Render roots when empty).
/// The first Render node of the document gives camera, light and background.
pub fn scene_from_creativity(doc: &Document, ctx: &Ctx, roots: &[NodeId]) -> CreativityScene {
    let render_node = doc.roots.iter().flat_map(|r| doc.subtree(r)).filter_map(|i| doc.get(&i)).find(|n| n.class == "Render");
    let roots: Vec<NodeId> = if !roots.is_empty() {
        roots.to_vec()
    } else if let Some(r) = render_node {
        sr::shown_by(doc, r)
    } else {
        doc.roots.iter().filter(|i| doc.nodes[*i].class != "Render").cloned().collect()
    };
    let mut scene = Scene::default();
    let mut parts = 0;
    for id in sr::visible_parts(doc, &roots) {
        let Some(n) = doc.get(&id) else { continue };
        if add_part(&mut scene, doc, ctx, n) { parts += 1; }
    }
    // Light, ambient and background.
    let light = render_node.map(sr::light_of).unwrap_or_default();
    let (y, p) = (light.yaw.to_radians(), light.pitch.to_radians());
    let to_light = V3(y.sin() * p.cos(), p.sin(), y.cos() * p.cos());
    scene.lights.push(Light::Directional { dir: -to_light, color: V3(1.0, 1.0, 1.0), intensity: 3.0 * light.power.max(0.0) });
    scene.ambient = V3(1.0, 1.0, 1.0) * (light.ambient.max(0.0) * 0.3);
    scene.background = match render_node {
        Some(r) => lin(color(r, "Background")),
        None => V3(0.45, 0.55, 0.7),
    };
    let (camera, camera_from_document) = match render_node {
        Some(r) => (to_camera(sr::camera_of(doc, r)), true),
        None => {
            let (lo, hi) = scene.bounds().unwrap_or((V3(-1.0, -1.0, -1.0), V3(1.0, 1.0, 1.0)));
            let c = sr::frame(Vec3::new(lo.0, lo.1, lo.2), Vec3::new(hi.0, hi.1, hi.2), sr::three_quarter(), 45.0, 4.0 / 3.0, 0.05);
            (to_camera(c), false)
        }
    };
    CreativityScene { scene, camera, camera_from_document, parts }
}

fn to_camera(c: sr::Camera) -> Camera {
    let q = c.at.q;
    Camera { pos: v3(c.at.p), target: v3(c.at.p + q * Vec3::NEG_Z), up: v3(q * Vec3::Y), fov_y_deg: c.fov.clamp(1.0, 170.0) }
}

fn texture(ctx: &Ctx, s: &Node, prop: &str, srgb: bool) -> Option<Texture> {
    let rel = get(s, prop);
    if rel.is_empty() { return None; }
    let img = ctx.images.get(ctx.project, &rel)?;
    Texture::from_rgba8(img.width(), img.height(), img.as_raw(), srgb)
}

fn add_part(scene: &mut Scene, doc: &Document, ctx: &Ctx, n: &Node) -> bool {
    let Ok(shown) = ctx.meshes.shown(ctx.project, n, profile(doc, &n.id)) else { return false };
    let mut scale = scale_of(n, &shown.mesh);
    let deformed = creativity_scene::skin::deform(doc, &n.id, &shown.mesh, scale);
    let mesh = match &deformed { Some(m) => { scale = Vec3::ONE; m } None => &shown.mesh };
    if mesh.triangles.is_empty() { return false; }
    let at = world(doc, &n.id);
    let positions: Vec<[f32; 3]> = mesh.positions.iter().map(|p| at.point(Vec3::from(*p) * scale).to_array()).collect();
    let inv = Vec3::new(1.0 / scale.x.max(1e-6), 1.0 / scale.y.max(1e-6), 1.0 / scale.z.max(1e-6));
    let normals: Vec<[f32; 3]> = if mesh.normals.len() == mesh.positions.len() {
        mesh.normals.iter().map(|v| (at.q * (Vec3::from(*v) * inv)).normalize_or_zero().to_array()).collect()
    } else { Vec::new() };
    let material = get(n, "Material");
    let (mut metallic, mut roughness) = look(&material);
    let mut base = lin(color(n, "Color"));
    let mut emission = V3::default();
    if material == "Neon" { emission = base * 2.0; }
    let mut maps = MaterialMaps::default();
    if let Some(s) = surface(doc, n).filter(|s| !s.meta.editor_hidden) {
        let mut add = |t: Option<Texture>| t.map(|t| scene.add_texture(t));
        maps.color = add(texture(ctx, s, "ColorFile", true));
        maps.normal = add(texture(ctx, s, "NormalFile", false));
        maps.metallic = add(texture(ctx, s, "MetalnessFile", false));
        maps.roughness = add(texture(ctx, s, "RoughnessFile", false));
        maps.normal_flip_y = get(s, "NormalY") == "DirectX";
        if maps.color.is_some() && get(s, "AlphaMode") != "Overlay" { base = lin(color(s, "Color")); }
        metallic = if maps.metallic.is_some() { 1.0 } else { 0.0 };
        roughness = if maps.roughness.is_some() { 1.0 } else { 0.8 };
    }
    let m = Material { base_color: base, metallic, roughness, emission };
    let mat = if maps.color.is_some() || maps.normal.is_some() || maps.metallic.is_some() || maps.roughness.is_some() {
        scene.add_material_with_maps(m, maps)
    } else { scene.add_material(m) };
    // Transparency, Reflectance, Glass (at least 45 % see-through, as in the viewport), CastShadow.
    let mut transparency = (num(n, "Transparency") as f32).clamp(0.0, 1.0);
    let glass = material == "Glass";
    if glass { transparency = transparency.max(0.45); }
    let sp = SurfaceProps {
        transparency,
        reflectance: (num(n, "Reflectance") as f32).clamp(0.0, 1.0),
        glass,
        ior: 1.5,
        cast_shadow: value(n, "CastShadow").and_then(|v| v.as_bool()).unwrap_or(true),
    };
    if sp != SurfaceProps::default() { scene.set_surface(mat, sp); }
    let uvs: &[[f32; 2]] = if mesh.uvs.len() == mesh.positions.len() { &mesh.uvs } else { &[] };
    let before = scene.triangle_count();
    scene.add_mesh_ref(MeshRef { positions: &positions, normals: &normals, uvs, triangles: &mesh.triangles, material: mat });
    scene.triangle_count() > before
}
