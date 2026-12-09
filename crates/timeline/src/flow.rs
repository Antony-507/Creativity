//! Sequences of a project by name, for the command line and MCP.

use crate::media::{self, Media};
use crate::ops::{self, Edge, New};
use crate::seq::{self, Prop, Sequence, What};
use crate::stage::Stage;
use crate::time::{self, Rate, Ticks};
use creativity_commands::Command;
use creativity_core::{Color3, DocumentId, NodeId, Value as V, Vector2};
use creativity_document::{Document, DocumentKind, Project};
use creativity_graphics::schema::{class, vec2, Def};
use creativity_graphics::temporal::{DIRECTIONS, EASES};
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

type R<T> = Result<T, String>;

pub fn find(p: &Project, name: &str) -> R<DocumentId> {
    p.videos().find(|a| a.name == name || a.document_id.to_string() == name).map(|a| a.document_id.clone()).ok_or_else(|| format!("no hay ningún vídeo «{name}»"))
}

pub fn load(p: &Project, name: &str) -> R<Document> {
    p.load_document(&find(p, name)?).map_err(|e| e.to_string())
}

/// What a file is made of in a sequence: its picture and its sound.
pub fn parts(m: &Media, rate: Rate) -> Vec<New> {
    let s = |v: &str| V::String(v.into());
    let mut common = vec![("File", s(&m.file)), ("Hash", s(&m.hash))];
    if let Some((w, h)) = m.info.size {
        common.push(("Natural", V::Vector2(Vector2 { x: w as f32, y: h as f32 })));
    }
    let len = ("Length", V::Number(m.info.duration as f64));
    // Whole frames, without asking for more than there is.
    let whole = rate.at(rate.frame(m.info.duration)).max(1).min(m.info.duration);
    if m.image {
        return vec![New { what: What::Image, name: m.name.clone(), duration: rate.snap(m.info.duration), props: common }];
    }
    let mut out = Vec::new();
    if m.info.size.is_some() {
        let props = common.iter().cloned().chain([len.clone()]).collect();
        out.push(New { what: What::Video, name: m.name.clone(), duration: whole, props });
    }
    if m.info.audio {
        let props = common.into_iter().filter(|c| c.0 != "Natural").chain([len]).collect();
        out.push(New { what: What::Audio, name: m.name.clone(), duration: if m.info.size.is_some() { whole } else { m.info.duration }, props });
    }
    out
}

/// A graphic, scene or animation of the project as an item.
pub fn document_item(d: &Document, target: &str, seconds: Option<f64>) -> R<New> {
    let what = match d.kind {
        DocumentKind::Graphic => What::Graphic,
        DocumentKind::Scene => What::Scene,
        DocumentKind::Animation => What::Anim,
        _ => return Err(format!("«{}» no se puede poner en un vídeo", d.name)),
    };
    let long = if what == What::Anim { creativity_animation::Clip::read(d)?.seconds() } else { 5.0 };
    let target = match target {
        "" => String::new(),
        t => d.nodes.values().find(|n| n.parent.is_none() && (n.name == t || n.id.as_str() == t)).map(|n| n.id.to_string()).ok_or_else(|| format!("«{}» no tiene «{t}»", d.name))?,
    };
    Ok(New::document(what, &d.name, d.document_id.as_str(), &target, time::ticks(seconds.unwrap_or(long)).max(1)))
}

/// A sequence, with what keeps it from being exported. Times in seconds.
pub fn inspect(doc: &Document, stage: Option<&Stage>) -> R<Value> {
    let s = Sequence::read(doc)?;
    let sec = time::seconds;
    let lanes: Vec<Value> = s
        .lanes
        .iter()
        .map(|l| {
            let items: Vec<Value> = l
                .items
                .iter()
                .map(|i| {
                    let keys: Vec<Value> = i.keys.iter().flat_map(|(p, k)| k.iter().map(move |k| json!({ "id": k.id, "property": p.name(), "at": sec(i.start + k.time), "value": k.value, "ease": format!("{:?}", k.ease) }))).collect();
                    json!({ "id": i.id, "name": i.name, "kind": i.what.class(), "start": sec(i.start), "end": sec(i.end()), "offset": sec(i.offset), "speed": i.speed as f64 / 1000.0, "enabled": i.enabled, "file": i.file, "document": i.document, "link": i.link, "transition_in": format!("{:?}", i.tin.0), "transition_out": format!("{:?}", i.tout.0), "keys": keys })
                })
                .collect();
            json!({ "id": l.id, "name": l.name, "kind": if l.audio { "Audio" } else { "Video" }, "enabled": l.enabled, "locked": l.locked, "muted": l.muted, "items": items })
        })
        .collect();
    let markers: Vec<Value> = s.markers.iter().map(|m| json!({ "id": m.id, "name": m.name, "at": sec(m.time), "game": m.game, "value": m.value, "follows": m.follows, "on_frame": s.rate.on_grid(m.time) })).collect();
    let mut problems: Vec<String> = seq::check(doc).into_iter().map(|p| p.1).collect();
    if let Some(st) = stage {
        problems.extend(st.problems(&s).into_iter().map(|p| p.1));
    }
    Ok(
        json!({ "id": doc.document_id, "name": doc.name, "revision": doc.revision, "width": s.width, "height": s.height, "fps": [s.rate.num, s.rate.den], "sample_rate": s.sample_rate, "seconds": sec(s.length()), "frames": s.frames(), "off_frame": ops::off_grid(&s), "lanes": lanes, "markers": markers, "problems": problems }),
    )
}

fn yes() -> bool {
    true
}

/// One thing to do to a sequence. Times in seconds; things by name or id.
#[derive(Clone, Debug, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Edit {
    /// A file of the project: image, video or audio.
    Media {
        file: String,
        #[serde(default)]
        at: f64,
        #[serde(default)]
        seconds: Option<f64>,
        #[serde(default)]
        lane: Option<String>,
        #[serde(default)]
        insert: bool,
    },
    Text {
        text: String,
        #[serde(default)]
        at: f64,
        seconds: f64,
        #[serde(default)]
        lane: Option<String>,
    },
    /// A graphic, scene or animation of the project.
    Document {
        name: String,
        #[serde(default)]
        target: String,
        #[serde(default)]
        at: f64,
        #[serde(default)]
        seconds: Option<f64>,
        #[serde(default)]
        lane: Option<String>,
    },
    Split {
        at: f64,
        #[serde(default)]
        item: Option<String>,
    },
    /// `start` or `end` of an item, to a time.
    Trim {
        item: String,
        edge: String,
        to: f64,
        #[serde(default)]
        ripple: bool,
    },
    Move {
        item: String,
        to: f64,
        #[serde(default)]
        lanes: i64,
    },
    Delete {
        item: String,
        #[serde(default)]
        ripple: bool,
    },
    Speed {
        item: String,
        speed: f64,
        #[serde(default = "yes")]
        ripple: bool,
    },
    Transition {
        item: String,
        #[serde(default = "start")]
        edge: String,
        kind: String,
        #[serde(default = "half")]
        seconds: f64,
    },
    Key {
        item: String,
        property: String,
        at: f64,
        value: Vec<f64>,
        #[serde(default)]
        ease: Option<String>,
        #[serde(default)]
        direction: Option<String>,
    },
    /// Any property of an item, lane, marker or the sequence (`item` empty).
    Set {
        #[serde(default)]
        item: String,
        property: String,
        value: Value,
    },
    Marker {
        name: String,
        at: f64,
        #[serde(default)]
        game: bool,
        #[serde(default)]
        value: String,
        #[serde(default)]
        follow: Option<String>,
    },
    Rate {
        fps: String,
    },
    /// Cuts to whole frames.
    Snap {},
    Lane {
        #[serde(default)]
        audio: bool,
    },
}

fn start() -> String {
    "start".into()
}
fn half() -> f64 {
    0.5
}

fn edge(s: &str) -> R<Edge> {
    match s {
        "start" => Ok(Edge::Start),
        "end" => Ok(Edge::End),
        _ => Err("el borde es start o end".into()),
    }
}

fn at(v: f64) -> R<Ticks> {
    if !v.is_finite() || !(0.0..=7200.0).contains(&v) {
        return Err(format!("{v} no es un instante válido"));
    }
    Ok(time::ticks(v))
}

/// An item, lane or marker by id or name; a name shared by several is refused.
fn node(doc: &Document, name: &str) -> R<NodeId> {
    let id = NodeId::from_raw(name);
    if doc.contains(&id) {
        return Ok(id);
    }
    let v: Vec<&NodeId> = doc.nodes.values().filter(|n| n.name == name && n.class != "ItemKey").map(|n| &n.id).collect();
    match v[..] {
        [one] => Ok(one.clone()),
        [] => Err(format!("no hay nada llamado «{name}»")),
        _ => {
            // Picture and sound of a file share the name: the picture is it.
            let pictures: Vec<&&NodeId> = v.iter().filter(|i| doc.nodes[**i].class != "AudioItem").collect();
            match pictures[..] {
                [one] => Ok((*one).clone()),
                _ => Err(format!("hay {} cosas llamadas «{name}»: usa su id", v.len())),
            }
        }
    }
}

/// A value for a property, from what it may be in JSON.
pub fn parse_value(class_name: &str, prop: &str, v: &Value) -> R<V> {
    let p = class(class_name).and_then(|c| c.prop(prop)).ok_or_else(|| format!("{class_name} no tiene la propiedad {prop}"))?;
    let bad = || format!("{prop} no admite {v}");
    let nums = || -> Option<Vec<f64>> { v.as_array()?.iter().map(Value::as_f64).collect() };
    let out = match p.default {
        Def::N(_) => V::Number(v.as_f64().ok_or_else(bad)?),
        Def::B(_) => V::Bool(v.as_bool().ok_or_else(bad)?),
        Def::S(_) => V::String(v.as_str().ok_or_else(bad)?.into()),
        Def::V(..) => match nums().ok_or_else(bad)?[..] {
            [x, y] => V::Vector2(Vector2 { x: x as f32, y: y as f32 }),
            _ => return Err(bad()),
        },
        Def::C(..) => match nums().ok_or_else(bad)?[..] {
            [r, g, b] if [r, g, b].iter().all(|c| (0.0..=255.0).contains(c)) => V::Color3(Color3::rgb8(r as u8, g as u8, b as u8)),
            _ => return Err(format!("{prop} es un color [rojo, verde, azul] de 0 a 255")),
        },
        Def::E(_) => V::enum_item(p.items.map_or("", |i| i.0), v.as_str().ok_or_else(bad)?),
        _ => return Err(bad()),
    };
    creativity_graphics::schema::check_property(class_name, prop, &out)?;
    Ok(out)
}

/// Properties that are times: given in seconds, kept in ticks.
pub fn is_time(p: &str) -> bool {
    matches!(p, "Start" | "Duration" | "Offset" | "Time" | "FadeIn" | "FadeOut" | "TransitionInTicks" | "TransitionOutTicks")
}

fn one(doc: &Document, project: &Project, stage: &Stage, e: &Edit) -> R<Command> {
    let s = Sequence::read(doc)?;
    let lane = |l: &Option<String>| l.as_deref().map(|n| node(doc, n).and_then(|i| if s.lane(&i).is_some() { Ok(i) } else { Err(format!("«{n}» no es una pista")) })).transpose();
    match e {
        Edit::Media { file, at: t, seconds, lane: l, insert } => {
            let path = project.resolve(file).map_err(|e| e.to_string())?;
            let m = media::bring(project, &path, &mut || Ok(()))?;
            let mut all = parts(&m, s.rate);
            if let Some(x) = seconds {
                let d = at(*x)?;
                for p in &mut all {
                    if !m.image && d > p.duration {
                        return Err(format!("{file} dura {:.2} s", time::seconds(p.duration)));
                    }
                    p.duration = d;
                }
            }
            Ok(ops::add(doc, &all, lane(l)?.as_ref(), at(*t)?, *insert)?.1)
        }
        Edit::Text { text, at: t, seconds, lane: l } => {
            at(*seconds)?;
            Ok(ops::add(doc, &[New::text(text, *seconds)], lane(l)?.as_ref(), at(*t)?, false)?.1)
        }
        Edit::Document { name, target, at: t, seconds, lane: l } => {
            let d = stage.docs.values().find(|d| d.name == *name || d.document_id.as_str() == name).ok_or_else(|| format!("no hay ningún gráfico, escena ni animación «{name}»"))?;
            if let Some(x) = seconds {
                at(*x)?;
            }
            Ok(ops::add(doc, &[document_item(d, target, *seconds)?], lane(l)?.as_ref(), at(*t)?, false)?.1)
        }
        Edit::Split { at: t, item } => ops::split(doc, &item.as_deref().map(|i| node(doc, i)).transpose()?.into_iter().flat_map(|i| s.linked(&[i])).collect::<Vec<_>>(), at(*t)?),
        Edit::Trim { item, edge: x, to, ripple } => ops::trim(doc, &node(doc, item)?, edge(x)?, at(*to)?, *ripple),
        Edit::Move { item, to, lanes } => {
            let id = node(doc, item)?;
            let from = s.item(&id).ok_or_else(|| format!("«{item}» no es un elemento"))?.1.start;
            ops::shift(doc, &[id], at(*to)? - from, *lanes)
        }
        Edit::Delete { item, ripple } => ops::delete(doc, &[node(doc, item)?], *ripple),
        Edit::Speed { item, speed, ripple } => ops::set_speed(doc, &node(doc, item)?, *speed, *ripple),
        Edit::Transition { item, edge: x, kind, seconds } => ops::transition(doc, &node(doc, item)?, edge(x)?, kind, at(*seconds)?),
        Edit::Key { item, property, at: t, value, ease, direction } => {
            let p = Prop::named(property).ok_or_else(|| format!("no se anima «{property}»: usa Position, Scale, Rotation, Opacity o Volume"))?;
            let v = match value[..] {
                [x] if x.is_finite() && !p.pair() => [x, 0.0],
                [x, y] if x.is_finite() && y.is_finite() && p.pair() => [x, y],
                _ => return Err(format!("{property} lleva {} número(s)", if p.pair() { 2 } else { 1 })),
            };
            let (id, c) = ops::set_key(doc, &node(doc, item)?, p, at(*t)?, v)?;
            let Some(ease) = ease else { return Ok(c) };
            let dir = direction.as_deref().unwrap_or("InOut");
            if !EASES.contains(&ease.as_str()) || !DIRECTIONS.contains(&dir) {
                return Err(format!("no existe la aceleración {ease} {dir}: usa {} y {}", EASES.join(", "), DIRECTIONS.join(", ")));
            }
            let mut d = doc.clone();
            c.clone().apply(&mut d).map_err(|e| e.to_string())?;
            Ok(Command::Group { label: c.label(), commands: vec![c, ops::set_ease(&d, &[id], ease, dir)?] })
        }
        Edit::Set { item, property, value } => {
            let id = if item.is_empty() { s.id.clone() } else { node(doc, item)? };
            let secs = is_time(property).then(|| value.as_f64().ok_or("un tiempo se da en segundos").and_then(|v| at(v).map_err(|_| "el instante no es válido"))).transpose()?;
            let v = match secs {
                Some(t) => V::Number(t as f64),
                None => parse_value(&doc.nodes[&id].class, property, value)?,
            };
            Ok(ops::set(&id, property, v))
        }
        Edit::Marker { name, at: t, game, value, follow } => Ok(ops::add_marker(doc, at(*t)?, name, *game, value, follow.as_deref().map(|f| node(doc, f)).transpose()?.as_ref())?.1),
        Edit::Rate { fps } => Ok(ops::set_rate(doc, Rate::parse(fps).ok_or_else(|| format!("«{fps}» no son fotogramas por segundo válidos"))?)?.1),
        Edit::Snap {} => ops::snap_all(doc),
        Edit::Lane { audio } => Ok(ops::add_lane(doc, *audio)?.1),
    }
}

/// Several edits, each one over what the ones before left.
pub fn edits(doc: &Document, project: &Project, stage: &Stage, list: &[Edit]) -> R<Command> {
    if list.is_empty() || list.len() > 500 {
        return Err("pide entre 1 y 500 cambios".into());
    }
    let mut d = doc.clone();
    let mut out = Vec::new();
    for (i, e) in list.iter().enumerate() {
        let c = one(&d, project, stage, e).and_then(|c| seq::accept(&d, &c).map(|_| c)).map_err(|w| format!("cambio {}: {w}", i + 1))?;
        c.clone().apply(&mut d).map_err(|w| w.to_string())?;
        out.push(c);
    }
    Ok(Command::Group { label: format!("{} cambios", list.len()), commands: out })
}

/// A picture of an instant, in `exports/`.
pub fn still(stage: &Stage, doc: &Document, t: Ticks, width: u32) -> R<PathBuf> {
    let s = Sequence::read(doc)?;
    let img = stage.frame(&s, doc, t, width.clamp(16, 4096), 2)?;
    let p = stage.project.root.join("exports").join(format!("{}-{}.png", creativity_graphics::derive::clean(&doc.name), s.rate.frame(t)));
    creativity_document::write_atomic(&p, &creativity_graphics::render::png(&img)?).map_err(|e| e.to_string())?;
    Ok(p)
}

/// Sequence settings that fit what is put in first.
pub fn shape_of(m: &Media) -> Option<(u32, u32, Rate)> {
    let (w, h) = m.info.size?;
    let even = |v: u32| (v.clamp(16, 4096) / 2 * 2).max(16);
    Some((even(w), even(h), m.info.rate.filter(|r| r.valid()).unwrap_or(Rate::new(30, 1))))
}

/// Size of what an item shows, for handles and labels.
pub fn natural(doc: &Document, id: &NodeId) -> Option<(f32, f32)> {
    let v = vec2(doc.get(id)?, "Natural");
    (v.x > 0.0 && v.y > 0.0).then_some((v.x, v.y))
}

/// Write the OTIO of a sequence. Returns the file and what does not travel.
pub fn save_otio(project: &Project, doc: &Document) -> R<(PathBuf, Vec<String>)> {
    let (b, lost) = crate::otio::export(&Sequence::read(doc)?, project)?;
    let p = project.root.join("exports").join(format!("{}.otio", creativity_graphics::derive::clean(&doc.name)));
    creativity_document::write_atomic(&p, &b).map_err(|e| e.to_string())?;
    Ok((p, lost))
}

/// Whether a path is something that can be put in a sequence.
pub fn is_media(p: &Path) -> bool {
    media::supported(p)
}

/// Final Cut Pro 7 XML that Premiere Pro imports, in `exports/`.
pub fn save_xmeml(project: &Project, doc: &Document) -> R<(PathBuf, Vec<String>)> {
    let (b, lost) = crate::xmeml::export(&Sequence::read(doc)?, project)?;
    let p = project.root.join("exports").join(format!("{}.premiere.xml", creativity_graphics::derive::clean(&doc.name)));
    creativity_document::write_atomic(&p, &b).map_err(|e| e.to_string())?;
    Ok((p, lost))
}
