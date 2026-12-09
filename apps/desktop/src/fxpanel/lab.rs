//! Laboratorio del panel Efectos. Da entrada en la ventana a las funciones de
//! los catálogos que solo existían como biblioteca (auditoría del 8-12-2026):
//! máscaras y horneados de texturas (M03–M08), simulación avanzada (H01–H07,
//! H09, H11) y las funciones propias C01–C03, C05 y C06. Trabaja sobre la
//! receta y la simulación reales del panel, que se guardan con el proyecto.

use super::{muted, texture, uv_quad, FxUi};
use crate::app::App;
use crate::theme;
use creativity_particles as pt;
use creativity_proposals as pr;
use creativity_relations as rel;
use creativity_texturing as tx;
use egui::{Color32, RichText, TextureHandle, Ui};
use serde::{Deserialize, Serialize};

pub const LAB_FILE: &str = "laboratorio.json";
const EMITTERS: [&str; 3] = ["Punto", "Superficie", "Máscara pintada"];
const MASKS: [&str; 6] = ["Ruido", "Pendiente", "Curvatura", "Oclusión", "Material", "Ruido × pendiente"];
const INSPECT: [&str; 5] = ["Color", "Rugosidad", "Metálico", "Altura", "Normal"];
const PBD: [&str; 3] = ["Cuerda", "Tela", "Granos"];

/// Lo que se guarda con el proyecto en `effects/laboratorio.json`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LabSettings {
    /// H01: 0 punto, 1 superficie, 2 máscara pintada.
    pub emitter: usize,
    pub surface_size: f32,
    /// H03: vórtice alrededor del eje vertical.
    pub vortex: bool,
    pub vortex_strength: f32,
    /// H04: salpicaduras al chocar y suelo como malla.
    pub secondary: bool,
    pub secondary_count: usize,
    pub mesh_floor: bool,
    /// M06: conjuntos por pieza que comparten la receta.
    pub sets: Vec<tx::PieceSet>,
}

impl Default for LabSettings {
    fn default() -> Self {
        let set = |name: &str, size| tx::PieceSet { name: name.into(), meshes: vec![name.into()], width: size, height: size, margin: 2, overrides: vec![] };
        LabSettings { emitter: 0, surface_size: 4.0, vortex: false, vortex_strength: 2.0, secondary: false, secondary_count: 3, mesh_floor: false, sets: vec![set("Torso", 1024), set("Accesorios", 512)] }
    }
}

/// Estado del laboratorio: ajustes guardados y resultados de la sesión.
#[derive(Default)]
pub struct Lab {
    pub settings: LabSettings,
    layer: usize,
    mask_view: Option<TextureHandle>,
    relief: Option<TextureHandle>,
    margin: u32,
    bake_info: String,
    set_info: String,
    detail: Option<(TextureHandle, String)>,
    insp_channel: usize,
    insp_linear: bool,
    insp_dx: bool,
    insp_light: bool,
    insp_angle: f32,
    insp_view: Option<TextureHandle>,
    // Simulación
    sim: Option<pt::Simulation>,
    sim_info: String,
    pick: u64,
    track: Vec<pt::ParticleInspection>,
    field: Vec<([f32; 2], [f32; 2])>,
    graph_nan: bool,
    graph_info: String,
    scatter_min: f32,
    scatter: Vec<[f32; 2]>,
    scatter_info: String,
    pbd_kind: usize,
    pbd: Vec<[f32; 2]>,
    pbd_info: String,
    frac_pieces: usize,
    frac_groups: usize,
    frac: Vec<[f32; 2]>,
    frac_info: String,
    cache: Option<pt::CachedSimulation>,
    cache_t: f32,
    cache_info: String,
    // Funciones propias
    budget: usize,
    c01: Vec<[f32; 2]>,
    c01_info: String,
    c02_axis: usize,
    c02_limit: f32,
    c02: Option<(TextureHandle, tx::Layer)>,
    c02_info: String,
    c03_side: usize,
    c03: Option<pr::TransferProposal>,
    c03_rig: String,
    c05_scale: f32,
    c05_info: String,
    c06: Option<pr::Provenance>,
    c06_pick: usize,
    c06_info: String,
}

impl Lab {
    fn defaults(&mut self) {
        if self.scatter_min == 0.0 {
            (self.margin, self.insp_angle, self.scatter_min, self.frac_pieces, self.frac_groups, self.cache_t, self.budget, self.c02_limit, self.c05_scale) = (4, 45.0, 0.6, 12, 3, 2.0, 12, 100.0, 0.5);
        }
    }
}

/// H01, H03 y H04: aplica los ajustes avanzados a la simulación del panel.
pub fn apply_to_config(fx: &FxUi, c: &mut pt::SimConfig) {
    let s = &fx.lab.settings;
    if let Some(e) = c.emitters.first_mut() {
        match s.emitter {
            1 => e.shape = pt::EmitterShape::Surface { mesh: pt::TriMesh::plane(s.surface_size, 4), faces: None },
            2 => {
                let mesh = pt::TriMesh::plane(s.surface_size, 8);
                let weights = pr::face_weights_from_mask(&mesh, &layer_mask(fx, fx.lab.layer));
                e.shape = pt::EmitterShape::Mask { mesh, weights };
            }
            _ => {}
        }
    }
    if s.vortex {
        if let Some(k) = c.force_keys.first_mut() {
            k.field.forces.push(pt::Force::Vortex { center: pt::Vec3::ZERO, axis: pt::Vec3::Y, strength: s.vortex_strength, radius: 10.0 });
        }
    }
    if s.secondary {
        c.secondary = Some(pt::SecondaryEmission { count: s.secondary_count, speed: 1.5, life: 0.6, size: 0.05, recursive: false });
    }
    if s.mesh_floor {
        c.colliders.push(pt::Collider { name: "Malla".into(), shape: pt::ColliderShape::Mesh(pt::TriMesh::plane(8.0, 4)), restitution: 0.4, friction: 0.1, kill: false });
    }
}

/// La máscara de una capa de la receta, o ruido si no tiene.
fn layer_mask(fx: &FxUi, i: usize) -> tx::Mask {
    fx.recipe.layers.get(i).and_then(|l| l.mask.clone()).unwrap_or(tx::Mask::Noise { seed: 1, scale: 4.0, octaves: 3 })
}

fn title(ui: &mut Ui, id: &str, text: &str) {
    ui.add_space(4.0);
    ui.label(RichText::new(format!("{id} · {text}")).font(theme::bold(12.0)));
}

fn gray(v: f32) -> [u8; 4] {
    let g = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [g, g, g, 255]
}

fn rgba<T: Copy>(m: &tx::Map<T>, f: impl Fn(T) -> [u8; 4]) -> Vec<u8> {
    m.data.iter().flat_map(|v| f(*v)).collect()
}

fn normal_rgb(n: [f32; 3]) -> [u8; 4] {
    let c = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
    [c(n[0]), c(n[1]), c(n[2]), 255]
}

/// Puntos 2D en un recuadro, escalados para que quepan.
fn plot(ui: &mut Ui, pts: &[[f32; 2]], arrows: &[([f32; 2], [f32; 2])]) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(240.0), 150.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 2.0, theme::FIELD);
    let all: Vec<[f32; 2]> = pts.iter().copied().chain(arrows.iter().map(|a| a.0)).collect();
    if all.is_empty() {
        return;
    }
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for q in &all {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k]);
            hi[k] = hi[k].max(q[k]);
        }
    }
    let span = (hi[0] - lo[0]).max(hi[1] - lo[1]).max(1e-3);
    let at = |q: [f32; 2]| egui::pos2(rect.left() + 8.0 + (q[0] - lo[0]) / span * (rect.width() - 16.0), rect.bottom() - 8.0 - (q[1] - lo[1]) / span * (rect.height() - 16.0));
    for q in pts {
        p.circle_filled(at(*q), 1.8, theme::ACCENT);
    }
    for (o, d) in arrows {
        let a = at(*o);
        p.line_segment([a, a + egui::vec2(d[0], -d[1]) * 10.0], (1.2, Color32::from_rgb(230, 160, 60)));
    }
}

fn baked(fx: &FxUi, size: u32, margin: u32) -> Result<tx::BakedTextures, String> {
    tx::bake_recipe(&fx.recipe, &uv_quad(), None, None, &tx::BakeSettings { width: size, height: size, margin }).map_err(|e| e.to_string())
}

/// Malla de detalle en rejilla: relieve ondulado que cubre `extent` del ancho.
fn grid_mesh(n: u32, extent: f32, bump: f32) -> tx::Mesh {
    let mut m = tx::Mesh::default();
    for j in 0..=n {
        for i in 0..=n {
            let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
            let z = bump * ((u * 12.0).sin() * (v * 12.0).cos());
            m.positions.push([u * extent, v, z]);
            m.uvs.push([u, v]);
        }
    }
    let w = n + 1;
    for j in 0..n {
        for i in 0..n {
            let a = j * w + i;
            m.indices.extend([a, a + 1, a + w + 1, a, a + w + 1, a + w]);
        }
    }
    m
}

// ---------- Texturas: M03–M08 ----------

pub fn textures(app: &mut App, ui: &mut Ui) {
    let fx = &mut app.fx;
    fx.lab.defaults();
    let before = fx.recipe.clone();
    let lab_before = fx.lab.settings.clone();
    if fx.recipe.layers.is_empty() {
        ui.label(muted("Añade una capa en «Texturas» para usar estas herramientas."));
        return;
    }
    fx.lab.layer = fx.lab.layer.min(fx.recipe.layers.len() - 1);
    ui.horizontal(|ui| {
        let names: Vec<String> = fx.recipe.layers.iter().map(|l| l.name.clone()).collect();
        egui::ComboBox::new("lab-capa", "Capa").selected_text(&names[fx.lab.layer]).show_ui(ui, |ui| {
            for (i, n) in names.iter().enumerate() {
                ui.selectable_value(&mut fx.lab.layer, i, n);
            }
        });
    });
    let li = fx.lab.layer;

    // M03: máscaras procedurales.
    title(ui, "M03", "Máscara procedural de la capa");
    let kind = match &fx.recipe.layers[li].mask {
        Some(tx::Mask::Slope { .. }) => 1,
        Some(tx::Mask::Curvature { .. }) => 2,
        Some(tx::Mask::Occlusion { .. }) => 3,
        Some(tx::Mask::Material { .. }) => 4,
        Some(tx::Mask::Combine { .. }) => 5,
        _ => 0,
    };
    let mut pick = kind;
    egui::ComboBox::new("lab-mascara", "Tipo de máscara").selected_text(MASKS[kind]).show_ui(ui, |ui| {
        for (k, n) in MASKS.iter().enumerate() {
            ui.selectable_value(&mut pick, k, *n);
        }
    });
    if pick != kind {
        let noise = tx::Mask::Noise { seed: 1, scale: 4.0, octaves: 3 };
        fx.recipe.layers[li].mask = Some(match pick {
            1 => tx::Mask::Slope { min_deg: 30.0, max_deg: 60.0 },
            2 => tx::Mask::Curvature { min: 0.0, max: 2.0 },
            3 => tx::Mask::Occlusion { min: 0.3, max: 1.0 },
            4 => tx::Mask::Material { ids: vec![1] },
            5 => tx::Mask::Combine { op: tx::CombineOp::Multiply, a: Box::new(noise), b: Box::new(tx::Mask::Slope { min_deg: 30.0, max_deg: 60.0 }) },
            _ => noise,
        });
    }
    let slope = |ui: &mut Ui, min_deg: &mut f32, max_deg: &mut f32| {
        ui.add(egui::Slider::new(min_deg, 0.0..=90.0).text("Desde (°)"));
        ui.add(egui::Slider::new(max_deg, 0.0..=90.0).text("Hasta (°)"));
    };
    match &mut fx.recipe.layers[li].mask {
        Some(tx::Mask::Slope { min_deg, max_deg }) => slope(ui, min_deg, max_deg),
        Some(tx::Mask::Combine { a, b, .. }) => {
            if let tx::Mask::Noise { scale, .. } = a.as_mut() {
                ui.add(egui::Slider::new(scale, 0.5..=32.0).text("Escala del ruido"));
            }
            if let tx::Mask::Slope { min_deg, max_deg } = b.as_mut() {
                slope(ui, min_deg, max_deg);
            }
        }
        Some(tx::Mask::Curvature { min, max }) | Some(tx::Mask::Occlusion { min, max }) => {
            ui.add(egui::Slider::new(min, -2.0..=2.0).text("Mínimo"));
            ui.add(egui::Slider::new(max, -2.0..=4.0).text("Máximo"));
        }
        Some(tx::Mask::Material { ids }) => {
            let mut id = ids.first().copied().unwrap_or(1);
            if ui.add(egui::DragValue::new(&mut id).range(0..=15).prefix("Material ")).changed() {
                *ids = vec![id];
            }
        }
        _ => {}
    }
    if ui.button("Ver el peso sobre la malla").on_hover_text("Esfera de prueba: la mitad derecha es el material 1; la oclusión crece hacia abajo").clicked() || (fx.recipe != before && fx.lab.mask_view.is_some()) {
        let mask = layer_mask(fx, li);
        let n = 96u32;
        let mut img = Vec::with_capacity((n * n * 4) as usize);
        for y in 0..n {
            for x in 0..n {
                let (u, v) = ((x as f32 + 0.5) / n as f32 * 2.0 - 1.0, 1.0 - (y as f32 + 0.5) / n as f32 * 2.0);
                let r2 = u * u + v * v;
                if r2 > 1.0 {
                    img.extend([0, 0, 0, 0]);
                    continue;
                }
                let normal = [u, v, (1.0 - r2).sqrt()];
                let ctx = tx::MaskContext { coord: [u * 0.5 + 0.5, v * 0.5 + 0.5, normal[2]], normal, curvature: 1.0, occlusion: 0.5 + 0.5 * v, material_id: u32::from(u > 0.0) };
                img.extend(gray(mask.evaluate(&ctx)));
            }
        }
        fx.lab.mask_view = Some(texture(ui, "lab-peso", n, n, &img));
    }
    if let Some(t) = &fx.lab.mask_view {
        ui.image((t.id(), egui::vec2(96.0, 96.0)));
    }

    // M04: mezcla por altura y normales del relieve.
    title(ui, "M04", "Mezcla por altura");
    let l = &mut fx.recipe.layers[li];
    let mut on = l.height_blend.is_some();
    if ui.checkbox(&mut on, "Rellenar solo por debajo de una altura (grietas)").changed() {
        l.height_blend = on.then_some(tx::HeightBlend { threshold: 0.3, transition: 0.1 });
    }
    if let Some(hb) = &mut l.height_blend {
        ui.add(egui::Slider::new(&mut hb.threshold, 0.0..=1.0).text("Umbral"));
        ui.add(egui::Slider::new(&mut hb.transition, 0.0..=0.5).text("Transición"));
    }
    if ui.button("Normales del relieve").clicked() {
        match baked(fx, 64, 0) {
            Ok(b) => {
                let n = tx::normals_from_height(&b.height, fx.recipe.height_normal_strength.max(1.0));
                fx.lab.relief = Some(texture(ui, "lab-relieve", n.width, n.height, &rgba(&n, normal_rgb)));
            }
            Err(e) => fx.lab.bake_info = format!("No se pudo hornear: {e}"),
        }
    }
    if let Some(t) = &fx.lab.relief {
        ui.image((t.id(), egui::vec2(96.0, 96.0))).on_hover_text("Normales derivadas de la altura (perfil Roblox, OpenGL)");
    }

    // M05: proyección y margen.
    title(ui, "M05", "Proyección y costuras");
    let tri = matches!(fx.recipe.projection, tx::Projection::Triplanar { .. });
    let mut want = tri;
    ui.horizontal(|ui| {
        ui.radio_value(&mut want, false, "UV");
        ui.radio_value(&mut want, true, "Triplanar (sin costuras)");
    });
    if want != tri {
        fx.recipe.projection = if want { tx::Projection::Triplanar { scale: 3.0, sharpness: 4.0 } } else { tx::Projection::Uv { scale: 1.0 } };
    }
    if let tx::Projection::Triplanar { scale, sharpness } = &mut fx.recipe.projection {
        ui.add(egui::Slider::new(scale, 0.5..=16.0).text("Escala"));
        ui.add(egui::Slider::new(sharpness, 1.0..=16.0).text("Nitidez de la transición"));
    }
    ui.add(egui::Slider::new(&mut fx.lab.margin, 0..=16).text("Margen al hornear (px)"));
    if ui.button("Hornear con margen").clicked() {
        let half = tx::Mesh { positions: vec![[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [0.5, 1.0, 0.0], [0.0, 1.0, 0.0]], normals: vec![[0.0, 0.0, 1.0]; 4], uvs: vec![[0.0, 0.0], [0.5, 0.0], [0.5, 1.0], [0.0, 1.0]], indices: vec![0, 1, 2, 0, 2, 3], face_materials: vec![] };
        let s = tx::BakeSettings { width: 64, height: 64, margin: fx.lab.margin };
        fx.lab.bake_info = match (tx::bake_recipe(&fx.recipe, &half, None, None, &s), tx::bake_recipe(&fx.recipe, &half, None, None, &tx::BakeSettings { margin: 0, ..s })) {
            (Ok(a), Ok(b)) => {
                let covered = a.coverage.data.iter().filter(|c| **c).count();
                let filled = a.roughness.data.iter().zip(&b.roughness.data).filter(|(x, y)| x != y).count();
                format!("Media UV horneada: {covered} píxeles cubiertos y {filled} añadidos por el margen")
            }
            (Err(e), _) | (_, Err(e)) => format!("No se pudo hornear: {e}"),
        };
    }
    if !fx.lab.bake_info.is_empty() {
        ui.label(muted(&fx.lab.bake_info));
    }

    // M06: conjuntos por pieza.
    title(ui, "M06", "Conjuntos por pieza");
    let names: Vec<String> = fx.recipe.layers.iter().map(|l| l.name.clone()).collect();
    let mut remove = None;
    let mut bake = None;
    for (i, s) in fx.lab.settings.sets.iter_mut().enumerate() {
        ui.push_id(("conjunto", i), |ui| {
            ui.horizontal(|ui| {
                let l = ui.label("Nombre");
                ui.add(egui::TextEdit::singleline(&mut s.name).desired_width(110.0)).labelled_by(l.id);
                egui::ComboBox::new("res", "Resolución").selected_text(format!("{} px", s.width)).show_ui(ui, |ui| {
                    for r in [256, 512, 1024, 2048] {
                        if ui.selectable_value(&mut s.width, r, format!("{r} px")).changed() {
                            s.height = r;
                        }
                    }
                });
                if ui.small_button("Hornear").clicked() {
                    bake = Some(i);
                }
                if ui.small_button("Quitar").clicked() {
                    remove = Some(i);
                }
            });
            let hidden = s.overrides.iter().find(|o| o.visible == Some(false)).map(|o| o.layer.clone());
            let mut pick = hidden.clone().unwrap_or_default();
            egui::ComboBox::new("ocultar", "Excepción").selected_text(if pick.is_empty() { "Sin excepciones".to_string() } else { format!("Sin «{pick}»") }).show_ui(ui, |ui| {
                ui.selectable_value(&mut pick, String::new(), "Sin excepciones");
                for n in &names {
                    ui.selectable_value(&mut pick, n.clone(), format!("Sin «{n}»"));
                }
            });
            if Some(&pick) != hidden.as_ref() && !(pick.is_empty() && hidden.is_none()) {
                s.overrides.retain(|o| o.visible != Some(false));
                if !pick.is_empty() {
                    s.overrides.push(tx::LayerOverride { layer: pick, visible: Some(false), opacity: None, surface: None });
                }
            }
        });
    }
    if let Some(i) = remove {
        fx.lab.settings.sets.remove(i);
    }
    if ui.small_button("Añadir conjunto").clicked() {
        let n = fx.lab.settings.sets.len() + 1;
        fx.lab.settings.sets.push(tx::PieceSet { name: format!("Pieza {n}"), meshes: vec![], width: 512, height: 512, margin: 2, overrides: vec![] });
    }
    if let Some(i) = bake {
        let name = fx.lab.settings.sets[i].name.clone();
        let p = tx::TextureProject { recipe: fx.recipe.clone(), sets: fx.lab.settings.sets.clone() };
        fx.lab.set_info = match p.bake_set(&name, &uv_quad()) {
            Ok(t) => format!("«{name}» horneado a {}×{} con la receta compartida y sus excepciones", t.roughness.width, t.roughness.height),
            Err(e) => format!("No se pudo hornear «{name}»: {e}"),
        };
    }
    if !fx.lab.set_info.is_empty() {
        ui.label(muted(&fx.lab.set_info));
    }

    // M07: horneado desde una malla de detalle.
    title(ui, "M07", "Horneado desde malla de detalle");
    if ui.button("Hornear normales, curvatura y oclusión").on_hover_text("La malla de detalle cubre el 80 % del ancho: las caras del resto no reciben rayos").clicked() {
        let low = grid_mesh(4, 1.0, 0.0);
        let high = grid_mesh(24, 0.8, 0.03);
        let s = tx::DetailBakeSettings { width: 64, height: 64, max_distance: 0.2, ao_rays: 8, ao_distance: 0.5, margin: 0 };
        fx.lab.detail = match tx::bake_from_detail(&low, &high, &s) {
            Ok(d) => {
                let bad = d.faces_with_misses();
                let info = format!("{} de {} caras con rayos sin intersección: {}", bad.len(), d.faces.len(), bad.iter().map(|f| format!("{} ({}/{})", f.face, f.misses, f.texels)).collect::<Vec<_>>().join(", "));
                Some((texture(ui, "lab-detalle", d.tangent_normal.width, d.tangent_normal.height, &rgba(&d.tangent_normal, normal_rgb)), info))
            }
            Err(e) => {
                fx.lab.bake_info = format!("No se pudo hornear el detalle: {e}");
                None
            }
        };
    }
    if let Some((t, info)) = &fx.lab.detail {
        ui.image((t.id(), egui::vec2(96.0, 96.0))).on_hover_text("Normales en espacio tangente");
        ui.label(muted(info));
    }

    // M08: inspector de canales.
    title(ui, "M08", "Inspector de canales");
    let mut changed = false;
    egui::ComboBox::new("lab-canal", "Canal").selected_text(INSPECT[fx.lab.insp_channel]).show_ui(ui, |ui| {
        for (k, n) in INSPECT.iter().enumerate() {
            changed |= ui.selectable_value(&mut fx.lab.insp_channel, k, *n).changed();
        }
    });
    ui.horizontal(|ui| {
        changed |= ui.radio_value(&mut fx.lab.insp_linear, false, "sRGB").changed();
        changed |= ui.radio_value(&mut fx.lab.insp_linear, true, "Datos lineales").changed();
    });
    if fx.lab.insp_channel == 4 {
        ui.horizontal(|ui| {
            changed |= ui.radio_value(&mut fx.lab.insp_dx, false, "OpenGL (+Y)").changed();
            changed |= ui.radio_value(&mut fx.lab.insp_dx, true, "DirectX (−Y)").changed();
        });
        changed |= ui.checkbox(&mut fx.lab.insp_light, "Luz móvil").changed();
        if fx.lab.insp_light {
            changed |= ui.add(egui::Slider::new(&mut fx.lab.insp_angle, 0.0..=360.0).text("Ángulo de la luz")).changed();
        }
    }
    if changed || fx.recipe != before || fx.lab.insp_view.is_none() {
        let channel = [tx::Channel::BaseColor, tx::Channel::Roughness, tx::Channel::Metallic, tx::Channel::Height, tx::Channel::Normal][fx.lab.insp_channel];
        let a = fx.lab.insp_angle.to_radians();
        let i = tx::ChannelInspector {
            channel,
            view: if fx.lab.insp_linear { tx::ColorView::Linear } else { tx::ColorView::Srgb },
            convention: if fx.lab.insp_dx { tx::NormalConvention::DirectX } else { tx::NormalConvention::OpenGl },
            light: (fx.lab.insp_light && channel == tx::Channel::Normal).then(|| [a.cos(), a.sin(), 0.7]),
        };
        if let Ok(b) = baked(fx, 64, 0) {
            let m = tx::inspect(&b, &i);
            fx.lab.insp_view = Some(texture(ui, "lab-inspector", m.width, m.height, &rgba(&m, |p| p)));
        }
    }
    if let Some(t) = &fx.lab.insp_view {
        ui.image((t.id(), egui::vec2(96.0, 96.0)));
    }
    if fx.recipe != before || fx.lab.settings != lab_before {
        fx.dirty = true;
    }
}

// ---------- Simulación: H01–H07, H09, H11 ----------

fn config(fx: &FxUi) -> pt::SimConfig {
    super::sim_config(fx)
}

/// El grafo equivalente a la simulación del panel (H05).
fn graph_of(c: &pt::SimConfig, nan: bool) -> pt::Graph {
    let mut g = pt::Graph::new(c.seed, c.dt);
    if let Some(e) = c.emitters.first() {
        g.add("emisor", pt::NodeKind::Emit(e.clone()));
    }
    let mut forces: Vec<pt::Force> = c.force_keys.first().map(|k| k.field.forces.clone()).unwrap_or_default();
    if nan {
        forces.push(pt::Force::Wind { velocity: pt::Vec3::new(f32::NAN, 0.0, 0.0), strength: 1.0 });
    }
    for (i, f) in forces.iter().enumerate() {
        g.add(&format!("fuerza{i}"), pt::NodeKind::Force(f.clone()));
    }
    g.add("integrar", pt::NodeKind::Integrate);
    if !c.colliders.is_empty() {
        g.add("colision", pt::NodeKind::Collide(c.colliders.clone()));
    }
    g.add("salida", pt::NodeKind::Output);
    let _ = g.connect("emisor", "particles", "integrar", "particles");
    for i in 1..forces.len() {
        let _ = g.connect(&format!("fuerza{}", i - 1), "field", &format!("fuerza{i}"), "field");
    }
    if !forces.is_empty() {
        let _ = g.connect(&format!("fuerza{}", forces.len() - 1), "field", "integrar", "field");
    }
    let last = if c.colliders.is_empty() { "integrar" } else { "colision" };
    if last == "colision" {
        let _ = g.connect("integrar", "particles", "colision", "particles");
    }
    let _ = g.connect(last, "particles", "salida", "particles");
    g
}

pub fn simulation(app: &mut App, ui: &mut Ui) {
    let fx = &mut app.fx;
    fx.lab.defaults();
    let lab_before = fx.lab.settings.clone();
    ui.label(muted("Los ajustes de H01, H03 y H04 cambian también la simulación de «Partículas»."));

    title(ui, "H01", "Emisor");
    let s = &mut fx.lab.settings;
    egui::ComboBox::new("lab-emisor", "Forma del emisor").selected_text(EMITTERS[s.emitter.min(2)]).show_ui(ui, |ui| {
        for (k, n) in EMITTERS.iter().enumerate() {
            ui.selectable_value(&mut s.emitter, k, *n);
        }
    });
    if s.emitter > 0 {
        ui.add(egui::Slider::new(&mut s.surface_size, 0.5..=20.0).text("Tamaño de la superficie"));
    }
    if s.emitter == 2 {
        ui.label(muted("Nace donde pesa la máscara de la capa elegida en «Laboratorio de texturas»."));
    }
    title(ui, "H03", "Fuerzas y campo");
    ui.checkbox(&mut s.vortex, "Vórtice alrededor del eje vertical");
    if s.vortex {
        ui.add(egui::Slider::new(&mut s.vortex_strength, -10.0..=10.0).text("Fuerza del vórtice"));
    }
    title(ui, "H04", "Colisión y eventos");
    ui.checkbox(&mut s.mesh_floor, "Suelo como malla");
    ui.horizontal(|ui| {
        ui.checkbox(&mut s.secondary, "Salpicaduras al chocar");
        ui.add_enabled(s.secondary, egui::DragValue::new(&mut s.secondary_count).range(1..=12).suffix(" por choque"));
    });
    ui.horizontal(|ui| {
        if ui.button("Dibujar el campo").clicked() {
            let c = config(fx);
            fx.lab.field = c.force_keys.first().map(|k| k.field.sample_grid(pt::Vec3::new(-5.0, -5.0, 0.0), pt::Vec3::new(5.0, 5.0, 0.0), [9, 9, 1], pt::Vec3::ZERO)).unwrap_or_default().iter().map(|f| {
                let a = f.acceleration;
                let l = (a.x * a.x + a.y * a.y).sqrt().max(1e-6);
                ([f.position.x, f.position.y], [a.x / l, a.y / l])
            }).collect();
        }
        if ui.button("Simular con eventos").clicked() {
            let mut sim = pt::Simulation::new(config(fx));
            sim.run(fx.steps);
            let gen1 = sim.state.particles.iter().filter(|p| p.generation > 0).count();
            fx.lab.sim_info = match sim.event_log.first() {
                Some(e) => format!("{} choques. El primero: «{}» en ({:.2}, {:.2}, {:.2}), normal ({:.1}, {:.1}, {:.1}), a los {:.2} s. {gen1} partículas secundarias.", sim.event_log.len(), e.object, e.point.x, e.point.y, e.point.z, e.normal.x, e.normal.y, e.normal.z, e.time),
                None => format!("Sin choques en {} pasos. {} partículas vivas.", fx.steps, sim.state.particles.len()),
            };
            fx.lab.pick = sim.state.particles.first().map_or(0, |p| p.id);
            fx.lab.sim = Some(sim);
            fx.lab.track.clear();
        }
    });
    plot(ui, &[], &fx.lab.field);
    if !fx.lab.sim_info.is_empty() {
        ui.label(muted(&fx.lab.sim_info));
    }

    title(ui, "H02", "Atributos de una partícula");
    if let Some(sim) = &mut fx.lab.sim {
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut fx.lab.pick).prefix("Partícula nº "));
            if ui.button("Seguir 10 pasos").clicked() {
                fx.lab.track = sim.track(fx.lab.pick, 10);
            }
        });
        if fx.lab.track.is_empty() {
            ui.label(muted("Elige una partícula viva y síguela."));
        }
        egui::Grid::new("lab-traza").striped(true).show(ui, |ui| {
            if !fx.lab.track.is_empty() {
                for h in ["Tiempo", "Edad", "Altura", "Velocidad", "Tamaño"] {
                    ui.label(muted(h));
                }
                ui.end_row();
            }
            for t in &fx.lab.track {
                let p = &t.particle;
                ui.label(format!("{:.2} s", t.time));
                ui.label(format!("{:.2} s", p.age));
                ui.label(format!("{:.2}", p.position.y));
                ui.label(format!("{:.2}", p.velocity.length()));
                ui.label(format!("{:.2}", p.size));
                ui.end_row();
            }
        });
    } else {
        ui.label(muted("Pulsa «Simular con eventos» para inspeccionar partículas."));
    }

    title(ui, "H05", "Grafo procedural");
    ui.checkbox(&mut fx.lab.graph_nan, "Meter un valor no válido para probar el diagnóstico");
    if ui.button("Ejecutar como grafo").clicked() {
        let g = graph_of(&config(fx), fx.lab.graph_nan);
        fx.lab.graph_info = match g.run(fx.steps) {
            Ok(r) => format!("Emisor → fuerzas → integrar → colisión → salida: {} partículas y {} choques en {} pasos.", r.particles.len(), r.events.len(), r.steps),
            Err(e) => format!("El grafo se detuvo: {e}"),
        };
    }
    if !fx.lab.graph_info.is_empty() {
        ui.label(muted(&fx.lab.graph_info));
    }

    title(ui, "H06", "Distribución sobre una malla");
    ui.add(egui::Slider::new(&mut fx.lab.scatter_min, 0.2..=3.0).text("Distancia mínima"));
    if ui.button("Sembrar sobre un plano de 10 × 10").clicked() {
        let pts = pt::poisson_on_mesh(&pt::TriMesh::plane(10.0, 4), fx.lab.scatter_min, 2000, 300, fx.seed);
        let all: Vec<usize> = (0..pts.len()).collect();
        let inst = pt::to_instances(&pts, &all, "piedra", (0.8, 1.2), fx.seed);
        let c = pt::estimate_cost(inst.len(), 100, 60);
        fx.lab.scatter = pts.iter().map(|p| [p.position.x, p.position.z]).collect();
        fx.lab.scatter_info = format!("{} piedras de 100 triángulos: {} triángulos; {} KB como instancias frente a {} KB horneadas.", c.instances, c.triangles, c.instanced_bytes / 1024, c.baked_bytes / 1024);
    }
    if !fx.lab.scatter.is_empty() {
        plot(ui, &fx.lab.scatter, &[]);
        ui.label(muted(&fx.lab.scatter_info));
    }

    title(ui, "H07", "Cuerdas, telas y granos");
    ui.horizontal(|ui| {
        egui::ComboBox::new("lab-pbd", "Sistema").selected_text(PBD[fx.lab.pbd_kind]).show_ui(ui, |ui| {
            for (k, n) in PBD.iter().enumerate() {
                ui.selectable_value(&mut fx.lab.pbd_kind, k, *n);
            }
        });
        if ui.button("Simular 2 s").clicked() {
            let mut sys = match fx.lab.pbd_kind {
                1 => {
                    let mut c = pt::PbdSystem::cloth(pt::Vec3::ZERO, 8, 8, 0.25, 1.0);
                    c.pin(0);
                    c.pin(7);
                    c
                }
                2 => pt::PbdSystem::grains(&(0..30).map(|i| pt::Vec3::new((i % 5) as f32 * 0.21, 0.3 + (i / 5) as f32 * 0.21, 0.0)).collect::<Vec<_>>(), 0.1, 0.0),
                _ => {
                    let mut r = pt::PbdSystem::rope(pt::Vec3::ZERO, pt::Vec3::new(2.0, 0.0, 0.0), 12, 1.0);
                    r.pin(0);
                    r
                }
            };
            for _ in 0..120 {
                sys.step(1.0 / 60.0);
            }
            let export = match sys.export {
                pt::ExportMode::Joints => "articulaciones de Roblox",
                pt::ExportMode::BakedAnimation => "animación horneada",
                pt::ExportMode::LocalOnly => "solo vista previa",
            };
            fx.lab.pbd = sys.points.iter().map(|p| [p.position.x, p.position.y]).collect();
            fx.lab.pbd_info = format!("{} puntos, estiramiento máximo {:.1} %. Se exporta como {export}.", sys.points.len(), sys.max_stretch() * 100.0);
        }
    });
    if !fx.lab.pbd.is_empty() {
        plot(ui, &fx.lab.pbd, &[]);
        ui.label(muted(&fx.lab.pbd_info));
    }

    title(ui, "H09", "Fragmentación preparada");
    ui.horizontal(|ui| {
        ui.add(egui::DragValue::new(&mut fx.lab.frac_pieces).range(2..=64).prefix("Fragmentos "));
        ui.add(egui::DragValue::new(&mut fx.lab.frac_groups).range(1..=8).prefix("Grupos "));
        if ui.button("Fracturar un bloque de 2 × 1 × 1").clicked() {
            let r = pt::voronoi_fracture(pt::Vec3::ZERO, pt::Vec3::new(2.0, 1.0, 1.0), fx.lab.frac_pieces, fx.lab.frac_groups, fx.seed);
            let tris: usize = r.fragments.iter().map(|f| f.triangle_count()).sum();
            fx.lab.frac = r.fragments.iter().map(|f| [f.pivot.x, f.pivot.y]).collect();
            fx.lab.frac_info = format!("{} fragmentos en {} grupos, {tris} triángulos, volumen total {:.3} (el bloque mide 2). Cada pivote está dentro de su caja simplificada.", r.fragments.len(), r.groups, r.total_volume());
        }
    });
    if !fx.lab.frac.is_empty() {
        plot(ui, &fx.lab.frac, &[]);
        ui.label(muted(&fx.lab.frac_info));
    }

    title(ui, "H11", "Caché temporal");
    ui.horizontal(|ui| {
        if ui.button("Calcular 300 pasos").clicked() {
            let mut c = pt::CachedSimulation::new(config(fx), 30);
            let _ = c.state_at(300);
            fx.lab.cache_info = format!("{} pasos calculados, {} puntos de recuperación.", c.steps_computed, c.checkpoints.len());
            fx.lab.cache = Some(c);
        }
        ui.add(egui::Slider::new(&mut fx.lab.cache_t, 0.0..=9.0).text("s"));
    });
    if let Some(c) = &mut fx.lab.cache {
        ui.horizontal(|ui| {
            if ui.button("Añadir viento en ese segundo").clicked() {
                let mut field = c.config.force_keys.first().map(|k| k.field.clone()).unwrap_or_else(|| pt::ForceField::new(vec![]));
                field.forces.push(pt::Force::Wind { velocity: pt::Vec3::new(4.0, 0.0, 0.0), strength: 1.0 });
                let r = c.edit_force_at(fx.lab.cache_t, field);
                fx.lab.cache_info = format!("Invalidado desde el paso {}: {} fotogramas y {} puntos de recuperación posteriores. Lo anterior se conserva.", r.from_step, r.removed_frames, r.removed_checkpoints.len());
            }
            if ui.button("Recalcular").clicked() {
                let before = c.steps_computed;
                let _ = c.state_at(300);
                fx.lab.cache_info = format!("Recalculados solo {} pasos.", c.steps_computed - before);
            }
        });
    }
    if !fx.lab.cache_info.is_empty() {
        ui.label(muted(&fx.lab.cache_info));
    }
    if fx.lab.settings != lab_before {
        fx.dirty = true;
    }
}

// ---------- Funciones propias: C01–C03, C05, C06 ----------

fn example_rig() -> pr::Rig {
    let s = |n: &str, nx: f32| rel::Socket { name: n.into(), position: [0.0; 3], normal: [nx, 0.0, 0.0], accepts: vec![] };
    let b = |id: &str, sockets| rel::Body { id: id.into(), position: [0.0; 3], anchored: false, sockets, group: None };
    pr::Rig { name: "R15 de ejemplo".into(), height: 5.0, bodies: vec![b("RightHand", vec![s("RightWristRigAttachment", 1.0)]), b("LeftHand", vec![s("LeftWristRigAttachment", -1.0)]), b("Head", vec![s("HatAttachment", 0.0)])] }
}

fn door_rig(horizontal: bool, limit: f32) -> pr::DoorRig {
    let sock = |n: &str| rel::Socket { name: n.into(), position: [0.0; 3], normal: [0.0, 0.0, 1.0], accepts: vec![] };
    pr::DoorRig {
        frame: rel::Body { id: "marco".into(), position: [0.0; 3], anchored: true, sockets: vec![sock("bisagra")], group: None },
        door: rel::Body { id: "puerta".into(), position: [0.0; 3], anchored: false, sockets: vec![sock("bisagra")], group: None },
        hinge: rel::Joint {
            id: "bisagra".into(),
            kind: rel::JointKind::Hinge,
            a: ("marco".into(), "bisagra".into()),
            b: ("puerta".into(), "bisagra".into()),
            axis: if horizontal { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] },
            limits: Some(rel::Limits { min: 0.0, max: limit }),
            stiffness: None,
            damping: None,
            length: None,
            collide: true,
            animated: false,
        },
        width: 1.0,
        height: 2.0,
        contact_gap: 0.05,
    }
}

/// Procedencia del proyecto abierto: revisión → máscaras → capas → mapas →
/// recursos de Studio, y la máscara o revisión que alimenta al emisor.
fn provenance(app: &App) -> pr::Provenance {
    let fx = &app.fx;
    let rev = format!("revisión {}", app.open.as_ref().map_or(0, |o| o.s.doc.revision));
    let mut p = pr::Provenance::default();
    p.add(&rev, pr::ResourceKind::Revision);
    let maps = format!("mapas de «{}»", fx.recipe.name);
    p.add(&maps, pr::ResourceKind::Map).add("textura en Studio", pr::ResourceKind::StudioAsset);
    let mut emitter_from = rev.clone();
    for (i, l) in fx.recipe.layers.iter().enumerate() {
        let layer = format!("capa «{}»", l.name);
        p.add(&layer, pr::ResourceKind::Layer);
        let from = if l.mask.is_some() {
            let m = format!("máscara de «{}»", l.name);
            p.add(&m, pr::ResourceKind::Mask);
            let _ = p.derive(&m, &rev);
            if i == fx.lab.layer && fx.lab.settings.emitter == 2 {
                emitter_from = m.clone();
            }
            m
        } else {
            rev.clone()
        };
        let _ = p.derive(&layer, &from);
        let _ = p.derive(&maps, &layer);
    }
    p.add("emisor de partículas", pr::ResourceKind::Emitter).add("partículas en Studio", pr::ResourceKind::StudioAsset);
    let _ = p.derive("emisor de partículas", &emitter_from);
    let _ = p.derive("textura en Studio", &maps);
    let _ = p.derive("partículas en Studio", "emisor de partículas");
    p
}

pub fn own(app: &mut App, ui: &mut Ui) {
    app.fx.lab.defaults();
    let scene_bodies: Vec<rel::Body> = super::scene_doc(app).map(super::bodies).unwrap_or_default();
    let fx = &mut app.fx;
    let before = fx.recipe.clone();

    title(ui, "C01", "Pintar dónde nace un efecto");
    ui.label(muted("Usa la máscara de la capa elegida en el laboratorio de texturas."));
    ui.add(egui::Slider::new(&mut fx.lab.budget, 1..=64).text("Puntos de emisión en Studio"));
    ui.horizontal(|ui| {
        if ui.button("Calcular").clicked() {
            let mesh = pt::TriMesh::plane(2.0, 8);
            let w = pr::face_weights_from_mask(&mesh, &layer_mask(fx, fx.lab.layer));
            let res = pr::mask_emitter(&mesh, w, fx.rate / 4.0, fx.seed).and_then(|e| pr::studio_points(&e, fx.lab.budget, fx.seed).map(|p| (e, p)));
            match res {
                Ok((e, pts)) => {
                    let total: f32 = pts.iter().map(|p| p.rate).sum();
                    fx.lab.c01 = pts.iter().map(|p| [p.position.x, p.position.z]).collect();
                    fx.lab.c01_info = format!("{} puntos para Studio que reparten {total:.0} partículas/s (el emisor local da {:.0}/s).", pts.len(), e.expected_count(1.0));
                }
                Err(e) => fx.lab.c01_info = format!("No se pudo: {e}"),
            }
        }
        if ui.button("Usar como emisor de partículas").clicked() {
            fx.lab.settings.emitter = 2;
            fx.lab.settings.surface_size = 2.0;
            fx.dirty = true;
        }
    });
    if !fx.lab.c01.is_empty() {
        plot(ui, &fx.lab.c01, &[]);
        ui.label(muted(&fx.lab.c01_info));
    }

    title(ui, "C02", "Convertir contactos en desgaste");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fx.lab.c02_axis, 0, "Bisagra vertical");
        ui.radio_value(&mut fx.lab.c02_axis, 1, "Horizontal");
    });
    ui.add(egui::Slider::new(&mut fx.lab.c02_limit, 10.0..=170.0).text("Apertura máxima (°)"));
    if ui.button("Simular la puerta").clicked() {
        match pr::simulate_hinge(&door_rig(fx.lab.c02_axis == 1, fx.lab.c02_limit), 3, 40) {
            Ok(contacts) => {
                let map = pr::accumulate(&contacts, 64);
                let wear = pr::WearLayer::from_contacts("Desgaste de la bisagra", "bisagra", map.clone(), tx::Surface { base_color: [0.35, 0.3, 0.25], roughness: 0.9, ..Default::default() });
                fx.lab.c02 = Some((texture(ui, "lab-desgaste", map.width, map.height, &rgba(&map, gray)), wear.to_recipe_layer()));
                fx.lab.c02_info = format!("{} contactos acumulados sobre las UV del marco.", contacts.len());
            }
            Err(e) => fx.lab.c02_info = format!("No se pudo simular: {e}"),
        }
    }
    if let Some((t, layer)) = &fx.lab.c02 {
        ui.image((t.id(), egui::vec2(96.0, 96.0)));
        if ui.button("Añadir como capa editable").clicked() {
            fx.recipe.push(layer.clone());
            fx.lab.c02_info = "Capa añadida a la receta: se puede pintar y ajustar como cualquier otra.".into();
        }
    }
    if !fx.lab.c02_info.is_empty() {
        ui.label(muted(&fx.lab.c02_info));
    }

    title(ui, "C03", "Transferir un efecto entre rigs");
    ui.horizontal(|ui| {
        ui.radio_value(&mut fx.lab.c03_side, 0, "Muñeca derecha");
        ui.radio_value(&mut fx.lab.c03_side, 1, "Izquierda");
        if ui.button("Sugerir").clicked() {
            let rig = if scene_bodies.iter().any(|b| !b.sockets.is_empty()) { pr::Rig { name: "rig de la escena".into(), height: 5.0, bodies: scene_bodies.clone() } } else { example_rig() };
            let intent = pr::EffectIntent::wrist("efecto", Some(if fx.lab.c03_side == 0 { "right" } else { "left" }), [1.0, 0.0, 0.0], 5.0);
            fx.lab.c03_rig = rig.name.clone();
            fx.lab.c03 = Some(pr::suggest_transfer(&intent, &rig));
        }
    });
    if let Some(p) = &mut fx.lab.c03 {
        ui.label(muted(format!("Sobre el {}", fx.lab.c03_rig)));
        if p.suggestions.is_empty() {
            ui.label(muted("Ningún socket encaja con «sale de la muñeca»."));
        }
        let mut accept = None;
        for (i, s) in p.suggestions.iter().enumerate() {
            ui.horizontal(|ui| {
                let mark = if p.accepted == Some(i) { "Aceptada: " } else { "" };
                ui.label(format!("{mark}{} · {} · puntuación {:.2} · escala ×{:.2}", s.body, s.socket, s.score, s.scale)).on_hover_text(&s.reason);
                if p.accepted != Some(i) && ui.small_button("Aceptar").clicked() {
                    accept = Some(i);
                }
            });
        }
        if let Some(i) = accept {
            let _ = p.accept(i);
        }
    }

    title(ui, "C05", "Comparar el original con la salida jugable");
    ui.add(egui::Slider::new(&mut fx.lab.c05_scale, 0.1..=1.0).text("Partículas de la versión jugable"));
    if ui.button("Comparar con el mismo reloj").clicked() {
        let local = config(fx);
        let mut approx = local.clone();
        for e in &mut approx.emitters {
            e.density *= fx.lab.c05_scale;
        }
        fx.lab.c05_info = match pr::compare(&graph_of(&local, false), &graph_of(&approx, false), 30) {
            Ok(r) => format!("30 fotogramas con semilla {}: diferencia máxima de {} partículas y desvío medio del centro de {:.3}. Falta la captura desde Studio para la verificación final.", r.seed, r.max_count_diff(), r.mean_centroid_distance()),
            Err(e) => format!("No se pudo comparar: {e}"),
        };
    }
    if !fx.lab.c05_info.is_empty() {
        ui.label(muted(&fx.lab.c05_info));
    }

    let rebuilt = fx.recipe != before;
    if rebuilt {
        fx.dirty = true;
    }
    title(ui, "C06", "Rastrear un cambio hasta Studio");
    if ui.button("Rastrear el proyecto").clicked() || (rebuilt && app.fx.lab.c06.is_some()) {
        app.fx.lab.c06 = Some(provenance(app));
        app.fx.lab.c06_pick = 0;
    }
    let fx = &mut app.fx;
    if let Some(p) = &fx.lab.c06 {
        let ids: Vec<String> = p.resources.keys().cloned().collect();
        fx.lab.c06_pick = fx.lab.c06_pick.min(ids.len().saturating_sub(1));
        let mut pick = fx.lab.c06_pick;
        egui::ComboBox::new("lab-procedencia", "Recurso").selected_text(ids.get(pick).cloned().unwrap_or_default()).show_ui(ui, |ui| {
            for (i, id) in ids.iter().enumerate() {
                ui.selectable_value(&mut pick, i, id);
            }
        });
        if let Some(id) = ids.get(pick) {
            let origins: Vec<String> = p.origins(id).values().flatten().cloned().collect();
            let regen = p.regenerate(id).unwrap_or_default();
            fx.lab.c06_info = format!(
                "Procede de: {}. Si lo retocas se regeneran: {}.",
                if origins.is_empty() { "nada (es una fuente)".to_string() } else { origins.join(", ") },
                if regen.is_empty() { "nada".to_string() } else { regen.join(", ") }
            );
        }
        fx.lab.c06_pick = pick;
        ui.label(muted(&fx.lab.c06_info));
    }
}

#[cfg(test)]
mod tests {
    use crate::app::App;
    use egui_kittest::kittest::Queryable;
    use egui_kittest::Harness;

    /// Folder of the test project, removed at the end.
    struct Dir(std::path::PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// One section of the panel, drawn with its real widgets in a window tall
    /// enough to show all of it, over an open project.
    fn window(section: fn(&mut App, &mut egui::Ui)) -> (Harness<'static, App>, Dir) {
        let dir = std::env::temp_dir().join(format!("creativity-lab-{}", creativity_core::NodeId::new()));
        let mut p = creativity_document::Project::create(&dir, "Laboratorio").unwrap();
        p.add_document(&creativity_roblox::hud_template(p.manifest.project_id.clone())).unwrap();
        let mut app = App::blank();
        app.port = 0;
        app.open_project(&dir);
        super::super::ensure_loaded(&mut app);
        let h = Harness::builder().with_size(egui::vec2(700.0, 4000.0)).build_ui_state(
            move |ui, app: &mut App| {
                if app.themed {
                    section(app, ui);
                } else {
                    crate::theme::install(ui.ctx());
                    app.themed = true;
                }
            },
            app,
        );
        (h, Dir(dir))
    }

    fn open(h: &mut Harness<'_, App>, _section: &str) {
        h.run_steps(3);
    }

    fn click(h: &mut Harness<'_, App>, label: &str) {
        h.get_by_label(label).click();
        h.run_steps(3);
    }

    fn lab<'a>(h: &'a Harness<'_, App>) -> &'a super::Lab {
        &h.state().fx.lab
    }

    /// M03–M08 from the window, and what they change is saved with the project.
    #[test]
    fn texture_tools_m03_to_m08_work_from_the_window_and_are_saved() {
        let (mut h, _d) = window(super::textures);
        open(&mut h, "Laboratorio de texturas");
        // M03: the layer gets a slope mask from the combo, and its weight is shown.
        click(&mut h, "Tipo de máscara");
        click(&mut h, "Pendiente");
        let li = lab(&h).layer;
        assert!(matches!(h.state().fx.recipe.layers[li].mask, Some(creativity_texturing::Mask::Slope { .. })));
        click(&mut h, "Ver el peso sobre la malla");
        assert!(lab(&h).mask_view.is_some());
        // M04
        click(&mut h, "Rellenar solo por debajo de una altura (grietas)");
        assert!(h.state().fx.recipe.layers[li].height_blend.is_some());
        click(&mut h, "Normales del relieve");
        assert!(lab(&h).relief.is_some());
        // M05
        click(&mut h, "Triplanar (sin costuras)");
        assert!(matches!(h.state().fx.recipe.projection, creativity_texturing::Projection::Triplanar { .. }));
        click(&mut h, "Hornear con margen");
        assert!(lab(&h).bake_info.contains("añadidos por el margen") && !lab(&h).bake_info.contains(" 0 añadidos"), "{}", lab(&h).bake_info);
        // M06
        h.get_all_by_label("Hornear").next().unwrap().click();
        h.run_steps(3);
        assert!(lab(&h).set_info.contains("1024×1024"), "{}", lab(&h).set_info);
        // M07
        click(&mut h, "Hornear normales, curvatura y oclusión");
        let info = &lab(&h).detail.as_ref().expect("detail bake").1;
        assert!(info.contains("caras con rayos sin intersección") && !info.starts_with("0 de"), "{info}");
        // M08
        click(&mut h, "Canal");
        click(&mut h, "Normal");
        click(&mut h, "DirectX (−Y)");
        assert!(lab(&h).insp_dx && lab(&h).insp_channel == 4 && lab(&h).insp_view.is_some());

        assert!(h.state().fx.dirty);
        let root = crate::fxpanel::save_project(h.state_mut()).unwrap().parent().unwrap().to_path_buf();
        let mut back = crate::fxpanel::FxUi::default();
        assert!(crate::fxpanel::load_effects(&mut back, &root).is_empty());
        assert_eq!(back.recipe, h.state().fx.recipe);
        assert_eq!(back.lab.settings, h.state().fx.lab.settings);
    }

    /// H01–H07, H09 and H11 from the window; H01, H03 and H04 reach the panel's simulation.
    #[test]
    fn simulation_tools_h01_to_h11_work_from_the_window() {
        let (mut h, _d) = window(super::simulation);
        open(&mut h, "Simulación avanzada");
        click(&mut h, "Forma del emisor");
        click(&mut h, "Superficie");
        click(&mut h, "Vórtice alrededor del eje vertical");
        click(&mut h, "Suelo como malla");
        click(&mut h, "Salpicaduras al chocar");
        let c = crate::fxpanel::sim_config(&h.state().fx);
        assert!(matches!(c.emitters[0].shape, creativity_particles::EmitterShape::Surface { .. }));
        assert!(c.force_keys[0].field.forces.iter().any(|f| matches!(f, creativity_particles::Force::Vortex { .. })));
        assert!(c.secondary.is_some() && c.colliders.iter().any(|k| k.name == "Malla"));

        click(&mut h, "Dibujar el campo");
        assert_eq!(lab(&h).field.len(), 81);
        click(&mut h, "Simular con eventos");
        assert!(lab(&h).sim.is_some() && lab(&h).sim_info.contains("choques"), "{}", lab(&h).sim_info);
        click(&mut h, "Seguir 10 pasos");
        assert!(!lab(&h).track.is_empty(), "the first particle is followed");
        click(&mut h, "Ejecutar como grafo");
        assert!(lab(&h).graph_info.contains("partículas"), "{}", lab(&h).graph_info);
        click(&mut h, "Meter un valor no válido para probar el diagnóstico");
        click(&mut h, "Ejecutar como grafo");
        assert!(lab(&h).graph_info.contains("se detuvo"), "{}", lab(&h).graph_info);
        click(&mut h, "Sembrar sobre un plano de 10 × 10");
        assert!(lab(&h).scatter.len() > 20);
        click(&mut h, "Simular 2 s");
        assert_eq!(lab(&h).pbd.len(), 13, "rope of 12 segments");
        click(&mut h, "Fracturar un bloque de 2 × 1 × 1");
        assert_eq!(lab(&h).frac.len(), 12);
        click(&mut h, "Calcular 300 pasos");
        assert!(lab(&h).cache_info.starts_with("300 pasos"), "{}", lab(&h).cache_info);
        click(&mut h, "Añadir viento en ese segundo");
        assert!(lab(&h).cache_info.contains("desde el paso 60"), "{}", lab(&h).cache_info);
        click(&mut h, "Recalcular");
        assert!(lab(&h).cache_info.contains("240 pasos"), "{}", lab(&h).cache_info);
        assert!(h.state().fx.dirty, "the advanced settings are saved with the project");
    }

    /// C01–C03, C05 and C06 from the window.
    #[test]
    fn own_functions_c01_c02_c03_c05_c06_work_from_the_window() {
        let (mut h, _d) = window(super::own);
        open(&mut h, "Funciones propias");
        click(&mut h, "Calcular");
        assert_eq!(lab(&h).c01.len(), 12, "{}", lab(&h).c01_info);
        click(&mut h, "Usar como emisor de partículas");
        assert_eq!(lab(&h).settings.emitter, 2);
        assert!(matches!(crate::fxpanel::sim_config(&h.state().fx).emitters[0].shape, creativity_particles::EmitterShape::Mask { .. }));

        click(&mut h, "Simular la puerta");
        assert!(lab(&h).c02.is_some(), "{}", lab(&h).c02_info);
        let layers = h.state().fx.recipe.layers.len();
        click(&mut h, "Añadir como capa editable");
        assert_eq!(h.state().fx.recipe.layers.len(), layers + 1);
        assert!(matches!(h.state().fx.recipe.layers.last().unwrap().mask, Some(creativity_texturing::Mask::Map { .. })));

        click(&mut h, "Sugerir");
        let first = lab(&h).c03.as_ref().unwrap().suggestions[0].socket.clone();
        assert_eq!(first, "RightWristRigAttachment");
        h.get_all_by_label("Aceptar").next().unwrap().click();
        h.run_steps(3);
        assert_eq!(lab(&h).c03.as_ref().unwrap().accepted, Some(0));

        click(&mut h, "Comparar con el mismo reloj");
        assert!(lab(&h).c05_info.contains("diferencia máxima"), "{}", lab(&h).c05_info);
        click(&mut h, "Rastrear el proyecto");
        assert!(lab(&h).c06_info.contains("Si lo retocas"), "{}", lab(&h).c06_info);
        let p = lab(&h).c06.as_ref().unwrap();
        assert_eq!(p.regenerate("emisor de partículas").unwrap(), vec!["partículas en Studio".to_string()]);
    }
}
