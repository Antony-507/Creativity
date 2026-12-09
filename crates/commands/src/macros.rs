//! Phase 7 macros (plan §13: «macros grabables con parámetros, versiones y
//! pausa ante conflictos»).
//!
//! A macro is a list of recorded commands kept in `macros/<name>.json` inside
//! the project. Text parameters are written as `{{name}}` in any string of a
//! step. Playing it first runs every step on a copy of the document: if one
//! step does not fit the document as it is now, the macro stops, names that
//! step and the document is not changed. Otherwise the steps are applied as a
//! single undoable change. Nodes a macro creates get new ids on every play, so
//! it can run more than once.

use crate::Command;
use creativity_core::{NodeId, Result};
use creativity_document::{write_atomic, Document, Project};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Raise when the stored format changes.
pub const MACRO_FORMAT: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Param {
    pub name: String,
    #[serde(default)]
    pub default: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub summary: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Macro {
    pub format: u32,
    pub name: String,
    /// Grows by one every time the macro is saved again.
    pub version: u32,
    #[serde(default)]
    pub params: Vec<Param>,
    pub steps: Vec<Command>,
}

/// Why a macro stopped.
#[derive(Clone, Debug, PartialEq)]
pub enum Stop {
    MissingParam(String),
    /// A step does not fit the document: number (from 1), its label and why.
    Conflict { step: usize, label: String, reason: String },
}

impl std::fmt::Display for Stop {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Stop::MissingParam(p) => write!(f, "falta el parámetro «{p}»"),
            Stop::Conflict { step, label, reason } => write!(f, "la macro se detuvo en el paso {step} («{label}»): {reason}. No se cambió nada"),
        }
    }
}

/// Collects the commands the user runs while recording.
#[derive(Default)]
pub struct Recorder {
    steps: Vec<Command>,
    last_key: Option<String>,
}

impl Recorder {
    pub fn push(&mut self, c: &Command) {
        self.record(c, None);
    }
    /// Commands with the same coalescing key as the previous one (a drag, a
    /// slider) are the same gesture: only the last value is kept.
    pub fn record(&mut self, c: &Command, key: Option<&str>) {
        if key.is_some() && key.map(str::to_string) == self.last_key {
            if let Some(last) = self.steps.last_mut() {
                *last = c.clone();
                return;
            }
        }
        self.last_key = key.map(str::to_string);
        self.steps.push(c.clone());
    }
    pub fn len(&self) -> usize {
        self.steps.len()
    }
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
    pub fn finish(self, name: &str) -> Macro {
        Macro { format: MACRO_FORMAT, name: name.into(), version: 1, params: Vec::new(), steps: self.steps }
    }
}

fn dir(project: &Project) -> std::path::PathBuf {
    project.root.join("macros")
}

/// File name for a macro: letters, digits, `-` and `_`.
pub fn file_stem(name: &str) -> String {
    let s: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() {
        "macro".into()
    } else {
        s
    }
}

/// Save a macro. An existing one with the same name is kept as
/// `<name>.v<version>.json` and the new one gets the next version.
pub fn save(project: &Project, m: &Macro) -> Result<Macro> {
    let d = dir(project);
    std::fs::create_dir_all(&d)?;
    let path = d.join(format!("{}.json", file_stem(&m.name)));
    let mut out = m.clone();
    out.format = MACRO_FORMAT;
    if let Ok(old) = load(project, &m.name) {
        std::fs::copy(&path, d.join(format!("{}.v{}.json", file_stem(&m.name), old.version)))?;
        out.version = old.version + 1;
    }
    write_atomic(&path, &serde_json::to_vec_pretty(&out)?)?;
    Ok(out)
}

pub fn load(project: &Project, name: &str) -> Result<Macro> {
    let path = dir(project).join(format!("{}.json", file_stem(name)));
    let m: Macro = serde_json::from_slice(&std::fs::read(path)?)?;
    if m.format > MACRO_FORMAT {
        return Err(creativity_core::Error::Validation(format!("la macro «{name}» es de una versión más nueva de Creativity")));
    }
    Ok(m)
}

/// Current macros of the project (old versions are not listed).
pub fn list(project: &Project) -> Vec<Macro> {
    let Ok(rd) = std::fs::read_dir(dir(project)) else { return Vec::new() };
    let mut out: Vec<Macro> = rd
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|x| x == "json") && !e.file_name().to_string_lossy().contains(".v"))
        .filter_map(|e| serde_json::from_slice(&std::fs::read(e.path()).ok()?).ok())
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// Ids of the nodes the steps create, in order.
fn created(c: &Command, out: &mut Vec<NodeId>) {
    match c {
        Command::CreateNode { node, .. } => out.push(node.id.clone()),
        Command::Group { commands, .. } => commands.iter().for_each(|c| created(c, out)),
        _ => {}
    }
}

/// The steps ready to run: parameters filled in and fresh ids for created nodes.
pub fn prepare(m: &Macro, args: &BTreeMap<String, String>) -> std::result::Result<Vec<Command>, Stop> {
    let mut text = serde_json::to_string(&m.steps).expect("commands serialize");
    for p in &m.params {
        let v = args.get(&p.name).cloned().unwrap_or_else(|| p.default.clone());
        if v.is_empty() && !args.contains_key(&p.name) {
            return Err(Stop::MissingParam(p.name.clone()));
        }
        // As a JSON string, so quotes or backslashes in the value cannot break the step.
        let quoted = serde_json::to_string(&v).unwrap();
        text = text.replace(&format!("{{{{{}}}}}", p.name), &quoted[1..quoted.len() - 1]);
    }
    let mut ids = Vec::new();
    m.steps.iter().for_each(|c| created(c, &mut ids));
    for id in ids {
        text = text.replace(&format!("\"{}\"", id.as_str()), &format!("\"{}\"", NodeId::new().as_str()));
    }
    serde_json::from_str(&text).map_err(|e| Stop::Conflict { step: 0, label: m.name.clone(), reason: e.to_string() })
}

/// Check the macro against the document without changing it, and return the
/// single command that plays it.
pub fn plan(doc: &Document, m: &Macro, args: &BTreeMap<String, String>) -> std::result::Result<Command, Stop> {
    let steps = prepare(m, args)?;
    let mut probe = doc.clone();
    for (i, s) in steps.iter().enumerate() {
        if let Err(e) = s.clone().apply(&mut probe) {
            return Err(Stop::Conflict { step: i + 1, label: s.label(), reason: e.to_string() });
        }
    }
    Ok(Command::Group { label: format!("Macro {}", m.name), commands: steps })
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{ProjectId, Value};
    use creativity_document::Node;

    #[test]
    fn records_plays_with_params_versions_and_stops_on_conflict() {
        let dir = std::env::temp_dir().join(format!("crt-macro-{}", uuid::Uuid::new_v4()));
        let p = Project::create(&dir, "M").unwrap();
        let mut doc = Document::new_ui(ProjectId::new(), "HUD");
        let gui = Node::new("ScreenGui", "Gui");
        let g = gui.id.clone();
        doc.insert(gui, None, None).unwrap();

        let label = Node::new("TextLabel", "Aviso");
        let l = label.id.clone();
        let mut rec = Recorder::default();
        rec.push(&Command::CreateNode { node: label, parent: Some(g.clone()), index: None });
        rec.push(&Command::SetProperty { id: l, property: "Text".into(), value: Some(Value::String("{{texto}}".into())) });
        let mut m = rec.finish("Aviso nuevo");
        m.params.push(Param { name: "texto".into(), default: "Hola".into(), summary: String::new() });
        let m = save(&p, &m).unwrap();
        assert_eq!(m.version, 1);

        let args = BTreeMap::from([("texto".to_string(), "Vida \"baja\"".to_string())]);
        for _ in 0..2 {
            let c = plan(&doc, &load(&p, "Aviso nuevo").unwrap(), &args).unwrap();
            c.apply(&mut doc).unwrap();
        }
        let made: Vec<&Node> = doc.nodes.values().filter(|n| n.name == "Aviso").collect();
        assert_eq!(made.len(), 2, "fresh ids on every play");
        assert!(made.iter().all(|n| n.get("Text") == Some(&Value::String("Vida \"baja\"".into()))));

        // Saving again keeps the old version.
        let v2 = save(&p, &m).unwrap();
        assert_eq!(v2.version, 2);
        assert!(dir.join("macros/Aviso_nuevo.v1.json").exists());
        assert_eq!(list(&p).len(), 1);

        // A step that no longer fits: stop, say where, change nothing.
        let mut broken = m.clone();
        broken.steps.push(Command::SetProperty { id: NodeId::from_raw("no-existe"), property: "Text".into(), value: None });
        let before = doc.clone();
        match plan(&doc, &broken, &args) {
            Err(Stop::Conflict { step, .. }) => assert_eq!(step, 3),
            other => panic!("{other:?}"),
        }
        assert_eq!(doc, before);
        let mut need = m.clone();
        need.params[0].default.clear();
        assert_eq!(plan(&doc, &need, &BTreeMap::new()), Err(Stop::MissingParam("texto".into())));
        std::fs::remove_dir_all(dir).ok();
    }
}
