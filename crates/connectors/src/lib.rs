//! Connectors with other programs under one contract (plan §9.5): every
//! adapter declares what it does, and implements inspect, validate, preview,
//! execute and report. What cannot run says so; there is no empty success.
//!
//! None of these programs is needed to use Creativity: an adapter only writes
//! files (and a script for the other program) into `exports/`.

use creativity_document::{DocumentKind, Project};
use serde::Serialize;
use std::path::{Path, PathBuf};

mod editorial;
mod engines;

pub use editorial::{Otio, Premiere};
pub use engines::{tscn, Engine, GenericEngine, Godot, Unity, Unreal};

/// What an adapter declares about itself.
#[derive(Clone, Debug, Serialize)]
pub struct Info {
    pub id: &'static str,
    pub name: &'static str,
    pub version: &'static str,
    /// Destination program and format.
    pub target: &'static str,
    pub exports: &'static [&'static str],
    pub imports: &'static [&'static str],
    /// Licences of what is written and of what the other side needs.
    pub licence: &'static str,
    /// What has to be installed on the other side.
    pub install: &'static str,
    pub losses: &'static [&'static str],
    pub ownership: &'static str,
    /// Whether it changes the Creativity project (it never does: only exports/).
    pub writes_project: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Video,
    Scene,
}

/// A document the adapter can carry.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Resource {
    pub kind: Kind,
    pub name: String,
}

/// What `execute` would write, without writing.
#[derive(Clone, Debug, Serialize)]
pub struct Preview {
    pub files: Vec<PathBuf>,
    pub lost: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub resource: String,
    pub files: Vec<PathBuf>,
    pub lost: Vec<String>,
    pub error: Option<String>,
}

/// One line per resource.
#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub adapter: &'static str,
    pub outcomes: Vec<Outcome>,
}

impl Report {
    pub fn ok(&self) -> bool {
        !self.outcomes.is_empty() && self.outcomes.iter().all(|o| o.error.is_none())
    }
}

pub trait Adapter {
    fn info(&self) -> Info;
    /// Documents of the project this adapter can carry.
    fn inspect(&self, p: &Project) -> Vec<Resource>;
    /// Why a resource cannot travel, if it cannot.
    fn validate(&self, p: &Project, r: &Resource) -> Result<(), String>;
    fn preview(&self, p: &Project, r: &Resource) -> Result<Preview, String>;
    fn execute(&self, p: &Project, r: &Resource) -> Result<Preview, String>;
}

/// Every adapter, in the order they are shown.
pub fn all() -> Vec<Box<dyn Adapter>> {
    vec![Box::new(Premiere), Box::new(Otio), Box::new(Unity), Box::new(Unreal), Box::new(Godot), Box::new(GenericEngine)]
}

pub fn get(id: &str) -> Option<Box<dyn Adapter>> {
    all().into_iter().find(|a| a.info().id == id)
}

/// Run an adapter on one resource (by name) or on all it can carry.
pub fn report(a: &dyn Adapter, p: &Project, only: Option<&str>) -> Result<Report, String> {
    let mut res = a.inspect(p);
    if let Some(n) = only {
        res.retain(|r| r.name == n);
        if res.is_empty() {
            return Err(format!("{} no puede llevar «{n}»", a.info().name));
        }
    }
    if res.is_empty() {
        return Err(format!("el proyecto no tiene nada que {} pueda llevar", a.info().name));
    }
    let outcomes = res
        .iter()
        .map(|r| match a.validate(p, r).and_then(|_| a.execute(p, r)) {
            Ok(pv) => Outcome { resource: r.name.clone(), files: pv.files, lost: pv.lost, error: None },
            Err(e) => Outcome { resource: r.name.clone(), files: vec![], lost: vec![], error: Some(e) },
        })
        .collect();
    Ok(Report { adapter: a.info().id, outcomes })
}

pub(crate) fn docs(p: &Project, kind: DocumentKind) -> Vec<String> {
    p.manifest.documents.iter().filter(|d| d.kind == kind).map(|d| d.name.clone()).collect()
}

pub(crate) fn load(p: &Project, kind: DocumentKind, name: &str) -> Result<creativity_document::Document, String> {
    let d = p.manifest.documents.iter().find(|d| d.kind == kind && d.name == name).ok_or_else(|| format!("no existe «{name}»"))?;
    p.load_document(&d.document_id).map_err(|e| e.to_string())
}

pub(crate) fn clean(s: &str) -> String {
    creativity_graphics::derive::clean(s)
}

pub(crate) fn exports(p: &Project, sub: &str) -> PathBuf {
    let base = p.root.join("exports");
    if sub.is_empty() {
        base
    } else {
        base.join(sub)
    }
}

pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    creativity_document::write_atomic(path, bytes).map_err(|e| e.to_string())
}
