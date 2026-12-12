//! Classes of video sequences (plan §7.2). Times are whole ticks (see
//! `creativity-timeline`), never frames: a frame rate change moves nothing.

use crate::schema::{e, p, r, Class, Def, Prop, BLENDS};
use crate::temporal::{DIRECTIONS, EASES};

pub const LANES: &[&str] = &["Video", "Audio"];
pub const TRANSITIONS: &[&str] = &["None", "Dissolve", "FadeBlack", "FadeWhite", "WipeLeft", "WipeRight", "SlideLeft", "SlideRight", "WipeUp", "WipeDown", "SlideUp", "SlideDown", "Split", "Zoom"];
pub const FITS: &[&str] = &["Contain", "Cover", "Stretch", "Original"];
pub const PROPS: &[&str] = &["Position", "Scale", "Rotation", "Opacity", "Volume"];
pub const MARKERS: &[&str] = &["Edit", "Game"];

/// Two hours, in ticks.
const LONG: f64 = 5_080_320_000_000.0;

const Q: &str = "Secuencia";
const T: &str = "Tiempo";
const M: &str = "Archivo";
const C: &str = "Transformación";
const A: &str = "Ajustes de color";
const S: &str = "Sonido";
const X: &str = "Transición";
const K: &str = "Clave";
const E: &str = "Expresiones";

const SEQUENCE: &[Prop] = &[
    r("Width", "Ancho", Q, 1920.0, 16.0, 4096.0),
    r("Height", "Alto", Q, 1080.0, 16.0, 4096.0),
    r("FpsNum", "Fotogramas", Q, 30.0, 1.0, 240_000.0),
    r("FpsDen", "por cada (s)", Q, 1.0, 1.0, 100_000.0),
    r("SampleRate", "Muestras por segundo", Q, 48_000.0, 8_000.0, 96_000.0),
    p("Background", "Fondo", Q, Def::C(0, 0, 0)),
    r("BackgroundTransparency", "Transparencia del fondo", Q, 0.0, 0.0, 1.0),
    r("Volume", "Volumen general (dB)", S, 0.0, -60.0, 12.0),
    p("PublishedId", "Id del vídeo en Roblox", "Publicación", Def::S("")),
    p("PublishedRevision", "Revisión publicada", "Publicación", Def::N(0.0)),
];
const LANE: &[Prop] = &[
    e("Kind", "Tipo", "Pista", "Video", "VidLane", LANES),
    p("Enabled", "Activa", "Pista", Def::B(true)),
    p("Locked", "Bloqueada", "Pista", Def::B(false)),
    p("Muted", "Silenciada", S, Def::B(false)),
    p("Solo", "Solo esta", S, Def::B(false)),
    r("Volume", "Volumen (dB)", S, 0.0, -60.0, 12.0),
];
const TIMED: &[Prop] = &[
    r("Start", "Empieza", T, 0.0, 0.0, LONG),
    r("Duration", "Dura", T, 705_600_000.0, 1.0, LONG),
    p("Enabled", "Activo", T, Def::B(true)),
    p("Link", "Enlace", T, Def::S("")),
];
const SOURCED: &[Prop] = &[r("Offset", "Entrada en el original", T, 0.0, 0.0, LONG), r("Speed", "Velocidad", T, 1.0, 0.05, 20.0)];
/// Facts of the file when it was brought in.
const MEDIA: &[Prop] = &[
    p("File", "Archivo", M, Def::S("")),
    p("Hash", "Huella", M, Def::S("")),
    r("Length", "Duración del original", M, 0.0, 0.0, LONG),
    p("Natural", "Tamaño original", M, Def::V(0.0, 0.0)),
];
const PLACED: &[Prop] = &[
    p("Position", "Posición del centro", C, Def::V(0.5, 0.5)),
    p("Scale", "Escala", C, Def::V(1.0, 1.0)),
    p("Rotation", "Giro", C, Def::N(0.0)),
    r("Opacity", "Opacidad", C, 1.0, 0.0, 1.0),
    e("Blend", "Fusión", C, "Normal", "GfxBlend", BLENDS),
    e("Fit", "Encaje", C, "Contain", "VidFit", FITS),
    p("CropMin", "Recorte inicial", C, Def::V(0.0, 0.0)),
    p("CropMax", "Recorte final", C, Def::V(1.0, 1.0)),
    r("Brightness", "Brillo", A, 0.0, -1.0, 1.0),
    r("Contrast", "Contraste", A, 0.0, -1.0, 1.0),
    r("Saturation", "Saturación", A, 0.0, -1.0, 1.0),
    r("Hue", "Tono", A, 0.0, -180.0, 180.0),
    e("TransitionIn", "Al entrar", X, "None", "VidTransition", TRANSITIONS),
    r("TransitionInTicks", "Dura al entrar", X, 352_800_000.0, 1.0, LONG),
    e("TransitionOut", "Al salir", X, "None", "VidTransition", TRANSITIONS),
    r("TransitionOutTicks", "Dura al salir", X, 352_800_000.0, 1.0, LONG),
    p("ExprPosition", "Posición", E, Def::S("")),
    p("ExprScale", "Escala", E, Def::S("")),
    p("ExprRotation", "Giro", E, Def::S("")),
    p("ExprOpacity", "Opacidad", E, Def::S("")),
];
const HEARD: &[Prop] = &[
    r("Volume", "Volumen (dB)", S, 0.0, -60.0, 12.0),
    p("Muted", "Silenciado", S, Def::B(false)),
    r("FadeIn", "Entrada gradual", S, 0.0, 0.0, LONG),
    r("FadeOut", "Salida gradual", S, 0.0, 0.0, LONG),
    p("ExprVolume", "Volumen", E, Def::S("")),
];
const WORDS: &[Prop] = &[
    p("Text", "Texto", "Texto", Def::S("Título")),
    e("Font", "Fuente", "Texto", "SegoeUIBold", "GfxFont", crate::text::FONT_NAMES),
    r("TextSize", "Tamaño", "Texto", 96.0, 1.0, 2000.0),
    p("Spacing", "Espaciado", "Texto", Def::N(0.0)),
    e("Align", "Alineación", "Texto", "Center", "GfxAlign", &["Left", "Center", "Right"]),
    p("Color", "Color", "Texto", Def::C(255, 255, 255)),
    r("Thickness", "Grosor del contorno", "Texto", 0.0, 0.0, 1000.0),
    p("StrokeColor", "Color del contorno", "Texto", Def::C(0, 0, 0)),
    r("ShadowTransparency", "Transparencia de sombra", "Texto", 1.0, 0.0, 1.0),
];
const DOCUMENT: &[Prop] = &[p("Document", "Documento", M, Def::S("")), p("Target", "Qué se ve", M, Def::S(""))];
const KEYED: &[Prop] = &[
    e("Property", "Propiedad", K, "Opacity", "VidProp", PROPS),
    p("Time", "Instante", K, Def::N(0.0)),
    p("Value", "Valor", K, Def::V(0.0, 0.0)),
    e("Ease", "Aceleración", "Curva", "Linear", "AnmEase", EASES),
    e("Direction", "Dirección", "Curva", "InOut", "AnmDirection", DIRECTIONS),
    p("HandleOut", "Tangente de salida", "Curva", Def::V(0.33, 0.0)),
    p("HandleIn", "Tangente de llegada", "Curva", Def::V(0.67, 1.0)),
];
const MARKER: &[Prop] = &[
    r("Time", "Instante", "Marcador", 0.0, 0.0, LONG),
    e("Kind", "Tipo", "Marcador", "Edit", "VidMarker", MARKERS),
    p("Value", "Valor", "Marcador", Def::S("")),
    p("Follows", "Sigue a", "Marcador", Def::S("")),
];

pub static CLASSES: &[Class] = &[
    Class { name: "Sequence", label: "Secuencia", groups: &[SEQUENCE] },
    Class { name: "Lane", label: "Pista", groups: &[LANE] },
    Class { name: "VideoItem", label: "Vídeo", groups: &[TIMED, SOURCED, PLACED, MEDIA] },
    Class { name: "ImageItem", label: "Imagen", groups: &[TIMED, PLACED, MEDIA] },
    Class { name: "TextItem", label: "Texto", groups: &[TIMED, PLACED, WORDS] },
    Class { name: "GraphicItem", label: "Gráfico", groups: &[TIMED, PLACED, DOCUMENT] },
    Class { name: "SceneItem", label: "Escena", groups: &[TIMED, PLACED, DOCUMENT] },
    Class { name: "AnimItem", label: "Animación", groups: &[TIMED, SOURCED, PLACED, DOCUMENT] },
    Class { name: "AudioItem", label: "Audio", groups: &[TIMED, SOURCED, HEARD, MEDIA] },
    Class { name: "ItemKey", label: "Clave", groups: &[KEYED] },
    Class { name: "TimeMarker", label: "Marcador", groups: &[MARKER] },
];

pub fn is_editorial(class: &str) -> bool {
    CLASSES.iter().any(|c| c.name == class)
}

pub fn is_item(class: &str) -> bool {
    matches!(class, "VideoItem" | "ImageItem" | "TextItem" | "GraphicItem" | "SceneItem" | "AnimItem" | "AudioItem")
}

pub fn can_hold(parent: Option<&str>, child: &str) -> bool {
    match parent {
        None => child == "Sequence",
        Some("Sequence") => matches!(child, "Lane" | "TimeMarker"),
        Some("Lane") => is_item(child),
        Some(p) => is_item(p) && child == "ItemKey",
    }
}
