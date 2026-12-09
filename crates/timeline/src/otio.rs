//! OpenTimelineIO: cuts, times and links to media for other editors. It says
//! what does not travel (plan §7.7).

use crate::seq::{Cut, Item, Sequence, What};
use crate::time::{Rate, Ticks};
use creativity_document::Project;
use serde_json::{json, Value};

type R<T> = Result<T, String>;

fn at(t: Ticks, r: Rate) -> Value {
    json!({ "OTIO_SCHEMA": "RationalTime.1", "rate": r.fps(), "value": crate::time::seconds(t) * r.fps() })
}

fn span(start: Ticks, duration: Ticks, r: Rate) -> Value {
    json!({ "OTIO_SCHEMA": "TimeRange.1", "start_time": at(start, r), "duration": at(duration, r) })
}

fn clip(i: &Item, project: &Project, r: Rate) -> Value {
    let media = if i.file.is_empty() {
        json!({ "OTIO_SCHEMA": "MissingReference.1", "name": i.name, "metadata": { "creativity": { "document": i.document } } })
    } else {
        let p = project.root.join(&i.file).to_string_lossy().replace('\\', "/");
        let range = if i.length > 0 { span(0, i.length, r) } else { Value::Null };
        json!({ "OTIO_SCHEMA": "ExternalReference.1", "target_url": format!("file:///{}", p.trim_start_matches('/')), "available_range": range })
    };
    let mut effects = vec![];
    if i.speed != 1000 {
        effects.push(json!({ "OTIO_SCHEMA": "LinearTimeWarp.1", "name": "Velocidad", "effect_name": "LinearTimeWarp", "time_scalar": i.speed as f64 / 1000.0, "metadata": {} }));
    }
    json!({
        "OTIO_SCHEMA": "Clip.2", "name": i.name, "source_range": span(i.offset, i.duration, r), "effects": effects, "markers": [],
        "enabled": i.enabled, "media_references": { "DEFAULT_MEDIA": media }, "active_media_reference_key": "DEFAULT_MEDIA", "metadata": { "creativity": { "id": i.id } }
    })
}

/// The timeline, and what another editor will not get.
pub fn export(s: &Sequence, project: &Project) -> R<(Vec<u8>, Vec<String>)> {
    let r = s.rate;
    let mut lost = Vec::new();
    let tracks: Vec<Value> = s
        .lanes
        .iter()
        .map(|l| {
            let mut kids = Vec::new();
            let mut now = 0;
            for (k, i) in l.items.iter().enumerate() {
                if i.start > now {
                    kids.push(json!({ "OTIO_SCHEMA": "Gap.1", "source_range": span(0, i.start - now, r) }));
                }
                let joined = k > 0 && l.items[k - 1].end() == i.start;
                if i.tin.0 == Cut::Dissolve && joined {
                    // Starts at the cut: nothing before it, all of it after.
                    kids.push(json!({ "OTIO_SCHEMA": "Transition.1", "transition_type": "SMPTE_Dissolve", "in_offset": at(0, r), "out_offset": at(i.tin.1, r) }));
                }
                if i.tin.0 != Cut::None && !(i.tin.0 == Cut::Dissolve && joined) || i.tout.0 != Cut::None {
                    lost.push(format!("«{}»: una transición", i.name));
                }
                if !i.keys.is_empty() {
                    lost.push(format!("«{}»: sus claves", i.name));
                }
                if matches!(i.what, What::Text | What::Graphic | What::Scene | What::Anim) {
                    lost.push(format!("«{}»: solo su sitio en el tiempo, no lo que se ve", i.name));
                }
                if i.fade_in + i.fade_out > 0 {
                    lost.push(format!("«{}»: sus entradas o salidas graduales de sonido", i.name));
                }
                kids.push(clip(i, project, r));
                now = i.end();
            }
            json!({ "OTIO_SCHEMA": "Track.1", "name": l.name, "kind": if l.audio { "Audio" } else { "Video" }, "children": kids, "enabled": l.enabled })
        })
        .collect();
    if s.items().any(|(_, i)| i.what != What::Audio) {
        lost.push("posición, escala, color y fusión de los elementos".into());
    }
    let markers: Vec<Value> = s.markers.iter().map(|m| json!({ "OTIO_SCHEMA": "Marker.2", "name": m.name, "comment": m.value, "color": if m.game { "RED" } else { "GREEN" }, "marked_range": span(m.time, 0, r) })).collect();
    let v = json!({
        "OTIO_SCHEMA": "Timeline.1", "name": s.name, "global_start_time": Value::Null, "metadata": { "creativity": { "fps": [r.num, r.den], "lost": lost } },
        "tracks": { "OTIO_SCHEMA": "Stack.1", "name": "tracks", "children": tracks, "markers": markers, "effects": [], "source_range": Value::Null }
    });
    Ok((serde_json::to_vec_pretty(&v).map_err(|e| e.to_string())?, lost))
}
