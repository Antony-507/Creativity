//! Classes of scene documents (plan §8). They share the schema type with the
//! graphics layers, so the property panel and the checks are the same.

use crate::schema::{e, p, r, Class, Def, Prop};

pub const PROFILES: &[&str] = &["Movil", "Estandar", "Alta"];
pub const SHAPES: &[&str] = &["Block", "Ball", "Cylinder", "Wedge"];
pub const MATERIALS: &[&str] = &[
    "Plastic",
    "SmoothPlastic",
    "Wood",
    "WoodPlanks",
    "Metal",
    "DiamondPlate",
    "CorrodedMetal",
    "Concrete",
    "Brick",
    "Cobblestone",
    "Granite",
    "Marble",
    "Slate",
    "Rock",
    "Sand",
    "Grass",
    "Ice",
    "Fabric",
    "Glass",
    "Neon",
    "ForceField",
];
pub const INTENTS: &[&str] = &["Libre", "Mano", "Agarre", "Suelo", "Efecto"];

const T: &str = "Transformación";
const A: &str = "Apariencia";
const F: &str = "Física";
const M: &str = "Modificadores";
const X: &str = "Extrusión";
const K: &str = "Contrato";
const S: &str = "Texturas";
const J: &str = "Unión";
const C: &str = "Cámara";
const L: &str = "Luz";

const PLACED: &[Prop] = &[p("CFrame", "Posición", T, Def::Cf)];
const SIZED: &[Prop] = &[p("Size", "Tamaño", T, Def::V3(4.0, 4.0, 4.0))];
const MODEL: &[Prop] = &[
    e("Profile", "Perfil", K, "Alta", "ScnProfile", PROFILES),
    e("Pivot", "Pivote", K, "Libre", "ScnPivot", &["Libre", "Centro", "Base"]),
    r("MaxTriangles", "Triángulos máximos", K, 0.0, 0.0, 10_000_000.0),
    r("MaxParts", "Piezas máximas", K, 0.0, 0.0, 10_000.0),
    r("MaxTexture", "Lado máximo de textura", K, 0.0, 0.0, 8192.0),
    r("MaxMemory", "Memoria máxima (MB)", K, 0.0, 0.0, 100_000.0),
    p("MaxSize", "Tamaño máximo", K, Def::V3(0.0, 0.0, 0.0)),
    e("Collision", "Colisión", K, "Libre", "ScnCollision", &["Libre", "Ninguna", "Box", "Hull", "Default", "PreciseConvexDecomposition"]),
    p("Sockets", "Sockets requeridos", K, Def::S("")),
];
const BASE_PART: &[Prop] = &[
    p("Color", "Color", A, Def::C(163, 162, 165)),
    e("Material", "Material", A, "Plastic", "Material", MATERIALS),
    r("Transparency", "Transparencia", A, 0.0, 0.0, 1.0),
    r("Reflectance", "Reflejo", A, 0.0, 0.0, 1.0),
    p("CastShadow", "Proyecta sombra", A, Def::B(true)),
    p("Anchored", "Anclada", F, Def::B(true)),
    p("CanCollide", "Colisiona", F, Def::B(true)),
    p("Massless", "Sin masa", F, Def::B(false)),
];
const PART: &[Prop] = &[e("Shape", "Forma", A, "Block", "PartType", SHAPES)];
const MESH: &[Prop] = &[
    p("DoubleSided", "Doble cara", A, Def::B(false)),
    e("CollisionFidelity", "Forma de colisión", F, "Default", "CollisionFidelity", &["Default", "Hull", "Box", "PreciseConvexDecomposition"]),
    e("RenderFidelity", "Detalle a distancia", A, "Automatic", "RenderFidelity", &["Automatic", "Performance", "Precise"]),
    r("Detail", "Detalle", M, 1.0, 0.01, 1.0),
    p("Clean", "Quitar caras degeneradas", M, Def::B(false)),
    p("Flip", "Invertir caras", M, Def::B(false)),
    e("Mirror", "Espejo", M, "None", "ScnAxis", &["None", "X", "Y", "Z"]),
    r("Smooth", "Recalcular normales (ángulo)", M, 0.0, 0.0, 180.0),
    r("BoxUv", "Proyectar UV (studs)", M, 0.0, 0.0, 1000.0),
    r("Depth", "Grosor", X, 0.5, 0.001, 2048.0),
    r("Bevel", "Bisel", X, 0.0, 0.0, 100.0),
    r("PixelsPerStud", "Píxeles por stud", X, 64.0, 0.01, 10_000.0),
    p("LinkColor", "Seguir el color del vector", X, Def::B(true)),
    p("Mesh", "Archivo de malla", M, Def::S("")),
];
const SURFACE: &[Prop] = &[
    p("Color", "Tinte", S, Def::C(255, 255, 255)),
    e("AlphaMode", "Alfa", S, "Overlay", "AlphaMode", &["Overlay", "Transparency"]),
    e("NormalY", "Orientación de normales", S, "OpenGL", "ScnNormal", &["OpenGL", "DirectX"]),
    p("ColorFile", "Color", S, Def::S("")),
    p("NormalFile", "Normales", S, Def::S("")),
    p("MetalnessFile", "Metal", S, Def::S("")),
    p("RoughnessFile", "Rugosidad", S, Def::S("")),
];
const ATTACHMENT: &[Prop] = &[e("Intent", "Uso", J, "Libre", "ScnIntent", INTENTS)];
const JOINT: &[Prop] = &[p("Part0", "Pieza 0", J, Def::R), p("Part1", "Pieza 1", J, Def::R), p("Enabled", "Activa", J, Def::B(true))];
const MOTOR: &[Prop] = &[p("C0", "C0", J, Def::Cf), p("C1", "C1", J, Def::Cf)];
const RENDER: &[Prop] = &[
    p("Target", "Modelo", C, Def::R),
    p("Fit", "Encuadrar automáticamente", C, Def::B(true)),
    r("Fov", "Campo de visión", C, 35.0, 5.0, 120.0),
    r("Margin", "Margen", C, 0.08, 0.0, 0.45),
    r("Width", "Ancho en píxeles", C, 512.0, 1.0, 2048.0),
    r("Height", "Alto en píxeles", C, 512.0, 1.0, 2048.0),
    p("Background", "Fondo", C, Def::C(30, 32, 38)),
    r("BackgroundTransparency", "Transparencia del fondo", C, 1.0, 0.0, 1.0),
    r("LightYaw", "Dirección de la luz", L, 35.0, -180.0, 180.0),
    r("LightPitch", "Altura de la luz", L, 50.0, -90.0, 90.0),
    r("Light", "Intensidad", L, 1.0, 0.0, 10.0),
    r("Ambient", "Luz ambiente", L, 0.45, 0.0, 5.0),
    p("Shadows", "Sombras", L, Def::B(true)),
];

pub static CLASSES: &[Class] = &[
    Class { name: "Model", label: "Modelo", groups: &[PLACED, MODEL] },
    Class { name: "Part", label: "Pieza", groups: &[PLACED, SIZED, PART, BASE_PART] },
    Class { name: "MeshPart", label: "Malla", groups: &[PLACED, SIZED, BASE_PART, MESH] },
    Class { name: "SurfaceAppearance", label: "Material", groups: &[SURFACE] },
    Class { name: "Attachment", label: "Socket", groups: &[PLACED, ATTACHMENT] },
    Class { name: "Bone", label: "Hueso", groups: &[PLACED] },
    Class { name: "WeldConstraint", label: "Soldadura", groups: &[JOINT] },
    Class { name: "Motor6D", label: "Motor6D", groups: &[JOINT, MOTOR] },
    Class { name: "Render", label: "Cámara", groups: &[PLACED, RENDER] },
];

pub fn is_spatial(class: &str) -> bool {
    CLASSES.iter().any(|c| c.name == class)
}

pub fn can_hold(parent: Option<&str>, child: &str) -> bool {
    if child == "Render" {
        return parent.is_none();
    }
    creativity_roblox::class_spec(child).is_some_and(|c| creativity_roblox::is_spatial(child) && c.check_parent(parent).is_ok())
}
