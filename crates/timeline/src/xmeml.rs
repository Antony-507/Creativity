//! Final Cut Pro 7 XML (xmeml 5): what Adobe Premiere Pro imports natively
//! (File > Import), and After Effects through Premiere. Cuts, times, tracks,
//! links to media and markers travel; what does not is listed.

use crate::seq::{Item, Sequence, What};
use crate::time::{seconds, Rate, Ticks};
use creativity_document::Project;
use std::collections::BTreeMap;
use std::fmt::Write;

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// Integer timebase and the NTSC flag (29.97 → 30 + TRUE).
fn timebase(r: Rate) -> (i64, bool) {
    let fps = r.fps();
    let ntsc = r.den == 1001;
    (if ntsc { (fps * 1.001).round() as i64 } else { fps.round() as i64 }, ntsc)
}

fn frames(t: Ticks, r: Rate) -> i64 {
    (seconds(t) * r.fps()).round() as i64
}

fn rate(r: Rate) -> String {
    let (tb, ntsc) = timebase(r);
    format!("<rate><timebase>{tb}</timebase><ntsc>{}</ntsc></rate>", if ntsc { "TRUE" } else { "FALSE" })
}

fn url(project: &Project, file: &str) -> String {
    let p = project.root.join(file).to_string_lossy().replace('\\', "/");
    let p: String = p.chars().map(|c| if c == ' ' { "%20".to_string() } else { c.to_string() }).collect();
    format!("file://localhost/{}", p.trim_start_matches('/'))
}

/// `(xml, lost)`. Fails when nothing could travel.
pub fn export(s: &Sequence, project: &Project) -> Result<(Vec<u8>, Vec<String>), String> {
    let r = s.rate;
    let mut lost = Vec::new();
    let mut files: BTreeMap<String, usize> = BTreeMap::new();
    let mut clips = 0usize;
    let duration = s.items().map(|(_, i)| frames(i.end(), r)).max().unwrap_or(0);
    let mut track = |items: &[Item], audio: bool, out: &mut String, lost: &mut Vec<String>| {
        out.push_str("<track>");
        for i in items {
            if i.file.is_empty() || (audio != (i.what == What::Audio) && i.what != What::Video) {
                if i.file.is_empty() {
                    lost.push(format!("«{}»: no tiene archivo (texto, gráfico, escena o animación); solo cuenta en Creativity", i.name));
                }
                continue;
            }
            if i.speed != 1000 {
                lost.push(format!("«{}»: su velocidad ({} %)", i.name, i.speed / 10));
            }
            if !i.keys.is_empty() {
                lost.push(format!("«{}»: sus claves de animación", i.name));
            }
            clips += 1;
            let (start, end) = (frames(i.start, r), frames(i.end(), r));
            let inp = frames(i.offset, r);
            let len = if i.length > 0 { frames(i.length, r) } else { inp + end - start };
            let _ = write!(out, "<clipitem id=\"clip-{clips}\"><name>{}</name><enabled>{}</enabled><duration>{len}</duration>{}<start>{start}</start><end>{end}</end><in>{inp}</in><out>{}</out>", esc(&i.name), if i.enabled { "TRUE" } else { "FALSE" }, rate(r), inp + end - start);
            let n = files.len() + 1;
            match files.get(&i.file) {
                Some(id) => {
                    let _ = write!(out, "<file id=\"file-{id}\"/>");
                }
                None => {
                    files.insert(i.file.clone(), n);
                    let name = i.file.rsplit('/').next().unwrap_or(&i.file);
                    let _ = write!(out, "<file id=\"file-{n}\"><name>{}</name><pathurl>{}</pathurl>{}<duration>{len}</duration></file>", esc(name), esc(&url(project, &i.file)), rate(r));
                }
            }
            if audio {
                out.push_str("<sourcetrack><mediatype>audio</mediatype><trackindex>1</trackindex></sourcetrack>");
            }
            out.push_str("</clipitem>");
        }
        out.push_str("</track>");
    };
    let mut video = String::new();
    let mut audio = String::new();
    for l in &s.lanes {
        if l.audio {
            track(&l.items, true, &mut audio, &mut lost);
        } else {
            track(&l.items, false, &mut video, &mut lost);
        }
    }
    if clips == 0 {
        return Err("la secuencia no tiene vídeos, imágenes ni sonidos con archivo: no hay nada que llevar a Premiere".into());
    }
    if s.items().any(|(_, i)| i.what != What::Audio && !i.file.is_empty()) {
        lost.push("posición, escala, color, fusión y transiciones de los elementos".into());
    }
    let mut x = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!DOCTYPE xmeml>\n<xmeml version=\"5\">");
    let _ = write!(x, "<sequence id=\"sequence-1\"><name>{}</name><duration>{duration}</duration>{}<media>", esc(&s.name), rate(r));
    let _ = write!(x, "<video><format><samplecharacteristics>{}<width>{}</width><height>{}</height><pixelaspectratio>square</pixelaspectratio></samplecharacteristics></format>{video}</video>", rate(r), s.width, s.height);
    let _ = write!(x, "<audio><format><samplecharacteristics><depth>16</depth><samplerate>{}</samplerate></samplecharacteristics></format>{audio}</audio></media>", s.sample_rate);
    for m in &s.markers {
        let _ = write!(x, "<marker><name>{}</name><comment>{}</comment><in>{}</in><out>-1</out></marker>", esc(&m.name), esc(&m.value), frames(m.time, r));
    }
    x.push_str("</sequence></xmeml>\n");
    lost.sort();
    lost.dedup();
    Ok((x.into_bytes(), lost))
}
