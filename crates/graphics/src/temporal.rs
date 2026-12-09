//! Classes of animation documents (plan §7). Same schema type as the rest, so
//! history, journal, panels and checks work unchanged.

use crate::schema::{e, p, r, Class, Def, Prop};

pub const KINDS: &[&str] = &["Joint", "Model", "Camera", "Prop", "Goal"];
pub const BLENDS: &[&str] = &["Additive", "Override"];
pub const CONSTRAINTS: &[&str] = &["IK", "Aim", "Limit"];
pub const CUES: &[&str] = &["Vfx", "Sound", "Light", "Focus"];
pub const EASES: &[&str] = &["Linear", "Constant", "Cubic", "Elastic", "Bounce", "Bezier"];
pub const DIRECTIONS: &[&str] = &["In", "Out", "InOut"];
pub const PRIORITIES: &[&str] = &["Core", "Idle", "Movement", "Action", "Action2", "Action3", "Action4"];
pub const ROOT_MOTION: &[&str] = &["InPlace", "Controlled"];

const C: &str = "Clip";
const G: &str = "Rig";
const P: &str = "Publicación";
const K: &str = "Clave";
const V: &str = "Curva";
const B: &str = "Horneado";
const W: &str = "Mezcla";
const T: &str = "Tiempo";
const O: &str = "Objetivo";

const CLIP: &[Prop] = &[
    r("Fps", "Fotogramas por segundo", C, 30.0, 1.0, 240.0),
    r("Length", "Duración en fotogramas", C, 30.0, 1.0, 144_000.0),
    p("Loop", "Bucle", C, Def::B(false)),
    e("Priority", "Prioridad", C, "Action", "AnmPriority", PRIORITIES),
    e("RootMotion", "Mover el modelo", C, "InPlace", "AnmRootMotion", ROOT_MOTION),
    p("Scene", "Escena", G, Def::S("")),
    p("Rig", "Modelo", G, Def::S("")),
    p("Fingerprint", "Huella del rig", G, Def::S("")),
    r("BakeStuds", "Tolerancia en studs", B, 0.01, 0.0001, 1.0),
    r("BakeDegrees", "Tolerancia en grados", B, 0.5, 0.01, 45.0),
    p("RetargetOf", "Adaptado de", G, Def::S("")),
    p("RetargetMap", "Parejas a mano", G, Def::S("")),
    p("RetargetRevision", "Revisión adaptada", G, Def::N(0.0)),
    p("PublishedId", "AnimationId", P, Def::S("")),
    p("PublishedRevision", "Revisión publicada", P, Def::N(0.0)),
    p("PublishedFingerprint", "Huella publicada", P, Def::S("")),
];
const TRACK: &[Prop] = &[e("Kind", "Anima", "Pista", "Joint", "AnmKind", KINDS), p("Target", "Destino", "Pista", Def::S("")), p("Enabled", "Activa", "Pista", Def::B(true))];
const KEY: &[Prop] = &[
    p("Frame", "Fotograma", K, Def::N(0.0)),
    p("CFrame", "Transformación", K, Def::Cf),
    r("Fov", "Campo de visión", K, 70.0, 1.0, 120.0),
    r("Weight", "Peso", K, 1.0, 0.0, 1.0),
    e("Ease", "Aceleración", V, "Linear", "AnmEase", EASES),
    e("Direction", "Dirección", V, "InOut", "AnmDirection", DIRECTIONS),
    p("HandleOut", "Tangente de salida", V, Def::V(0.33, 0.0)),
    p("HandleIn", "Tangente de llegada", V, Def::V(0.67, 1.0)),
];
const MARKER: &[Prop] = &[p("Frame", "Fotograma", "Marcador", Def::N(0.0)), p("Value", "Valor", "Marcador", Def::S(""))];
const POSED: &[Prop] = &[p("Target", "Unión", K, Def::S("")), p("CFrame", "Transformación", K, Def::Cf)];
const LAYER: &[Prop] = &[e("Mode", "Modo", W, "Additive", "AnmBlend", BLENDS), r("Weight", "Peso", W, 1.0, 0.0, 1.0), p("Enabled", "Activa", W, Def::B(true))];
const CONSTRAINT: &[Prop] = &[
    e("Type", "Tipo", O, "IK", "AnmConstraint", CONSTRAINTS),
    p("Target", "Unión", O, Def::S("")),
    p("Part", "Pieza", O, Def::S("")),
    r("Chain", "Uniones que dobla", O, 2.0, 1.0, 32.0),
    p("GoalNode", "Seguir a", O, Def::S("")),
    p("Orient", "Copiar su giro", O, Def::B(false)),
    p("Pole", "Hacia dónde dobla", O, Def::V3(0.0, 0.0, 0.0)),
    p("Axis", "Eje que apunta", O, Def::V3(0.0, 0.0, -1.0)),
    p("Min", "Giro mínimo", "Límites", Def::V3(-180.0, -180.0, -180.0)),
    p("Max", "Giro máximo", "Límites", Def::V3(180.0, 180.0, 180.0)),
    r("Weight", "Peso", W, 1.0, 0.0, 1.0),
    p("Enabled", "Activa", W, Def::B(true)),
];
const ACTOR: &[Prop] = &[p("Rig", "Modelo", G, Def::S("")), p("Fingerprint", "Huella del rig", G, Def::S("")), p("Enabled", "Activo", W, Def::B(true))];
const CLIP_REF: &[Prop] = &[
    p("Source", "Clip", T, Def::S("")),
    p("Start", "Empieza en", T, Def::N(0.0)),
    p("Offset", "Recorte inicial", T, Def::N(0.0)),
    r("Duration", "Fotogramas usados (0 = todos)", T, 0.0, 0.0, 144_000.0),
    r("Speed", "Velocidad", T, 1.0, 0.05, 20.0),
    r("Repeat", "Repeticiones", T, 1.0, 1.0, 1000.0),
    e("Mode", "Modo", W, "Override", "AnmBlend", BLENDS),
    r("FadeIn", "Entrada gradual", W, 0.0, 0.0, 144_000.0),
    r("FadeOut", "Salida gradual", W, 0.0, 0.0, 144_000.0),
    r("Weight", "Peso", W, 1.0, 0.0, 1.0),
    p("Enabled", "Activa", W, Def::B(true)),
];
const CUE: &[Prop] = &[
    p("Frame", "Fotograma", "Aviso", Def::N(0.0)),
    e("Kind", "Tipo", "Aviso", "Vfx", "AnmCue", CUES),
    p("Target", "Destino", "Aviso", Def::S("")),
    p("Value", "Valor", "Aviso", Def::N(1.0)),
    r("Duration", "Fotogramas que dura", "Aviso", 0.0, 0.0, 144_000.0),
];
const REFERENCE: &[Prop] = &[
    p("Position", "Posición en la vista", "Referencia", Def::V(0.02, 0.02)),
    r("Width", "Ancho en la vista", "Referencia", 0.3, 0.01, 2.0),
    r("Transparency", "Transparencia", "Referencia", 0.4, 0.0, 1.0),
    p("From", "Desde el fotograma", "Referencia", Def::N(0.0)),
    p("To", "Hasta el fotograma (0 = siempre)", "Referencia", Def::N(0.0)),
];

pub static CLASSES: &[Class] = &[
    Class { name: "Clip", label: "Clip", groups: &[CLIP] },
    Class { name: "Track", label: "Pista", groups: &[TRACK] },
    Class { name: "Key", label: "Clave", groups: &[KEY] },
    Class { name: "Marker", label: "Marcador", groups: &[MARKER] },
    Class { name: "SavedPose", label: "Pose guardada", groups: &[] },
    Class { name: "PoseJoint", label: "Unión de una pose", groups: &[POSED] },
    Class { name: "Layer", label: "Capa", groups: &[LAYER] },
    Class { name: "Constraint", label: "Restricción", groups: &[CONSTRAINT] },
    Class { name: "Actor", label: "Actor", groups: &[ACTOR] },
    Class { name: "ClipRef", label: "Clip usado", groups: &[CLIP_REF] },
    Class { name: "Cue", label: "Aviso de escena", groups: &[CUE] },
    Class { name: "Reference", label: "Referencia", groups: &[REFERENCE] },
];

pub fn is_temporal(class: &str) -> bool {
    CLASSES.iter().any(|c| c.name == class)
}

pub fn can_hold(parent: Option<&str>, child: &str) -> bool {
    matches!(
        (parent, child),
        (None, "Clip")
            | (Some("Clip"), "Track" | "Marker" | "SavedPose" | "Reference" | "Layer" | "Constraint" | "Actor" | "ClipRef" | "Cue")
            | (Some("Layer" | "Constraint"), "Track")
            | (Some("Actor"), "Track" | "ClipRef")
            | (Some("Track"), "Key")
            | (Some("SavedPose"), "PoseJoint")
    )
}
