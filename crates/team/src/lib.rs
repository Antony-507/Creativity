//! Team work over a shared folder (the *hub*: a network drive, OneDrive,
//! Dropbox…). Nobody edits the same file at the same time:
//!
//! * **Publish** writes this copy's documents to the hub, only if nobody else
//!   published since this copy last pulled, and never over objects another
//!   member has locked.
//! * **Pull** merges the hub into this copy property by property against the
//!   version both last agreed on. What both sides changed differently is a
//!   visible conflict; this copy keeps its value unless told otherwise. The
//!   result is one undo step.
//! * **Locks** claim objects; **comments** sit on objects; the **log** says
//!   who published what.

mod merge;

pub use merge::{merge, touched, Conflict, Merge};

use creativity_core::{DocumentId, NodeId};
use creativity_document::{write_atomic, Document, Manifest, Project};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

type R<T> = Result<T, String>;

const STATE: &str = "team/state.json";
const BASE: &str = "team/base";

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read<T: for<'de> Deserialize<'de>>(p: &Path) -> R<Option<T>> {
    match fs::read(p) {
        Ok(b) => serde_json::from_slice(&b).map(Some).map_err(|e| format!("{}: {e}", p.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", p.display())),
    }
}

fn put<T: Serialize>(p: &Path, v: &T) -> R<()> {
    write_atomic(p, &serde_json::to_vec_pretty(v).expect("serializable")).map_err(|e| format!("{}: {e}", p.display()))
}

/// Same content, whatever the local revision counter says.
pub fn same(a: &Document, b: &Document) -> bool {
    a.nodes == b.nodes && a.roots == b.roots && a.design == b.design && a.name == b.name
}

fn valid_member(m: &str) -> R<String> {
    let m = m.trim();
    if m.is_empty() || m.len() > 40 || m.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err(format!("nombre de miembro no válido: «{m}»"));
    }
    Ok(m.to_string())
}

// ---- hub files --------------------------------------------------------------

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HubInfo {
    pub project_id: String,
    pub name: String,
    pub created_by: String,
    pub created: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Published {
    pub revision: u64,
    pub author: String,
    pub time: u64,
    pub document: Document,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub time: u64,
    pub author: String,
    pub message: String,
    /// Document name → new revision.
    pub documents: BTreeMap<String, u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    pub document: String,
    pub node: NodeId,
    pub name: String,
    pub author: String,
    pub since: u64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Comment {
    pub id: String,
    pub document: String,
    pub node: Option<NodeId>,
    pub author: String,
    pub time: u64,
    pub text: String,
    #[serde(default)]
    pub resolved: bool,
}

/// Exclusive use of the hub while publishing or changing locks.
struct Mutex(PathBuf);

impl Mutex {
    fn take(hub: &Path, who: &str) -> R<Self> {
        let p = hub.join(".lock");
        for _ in 0..100 {
            match fs::OpenOptions::new().write(true).create_new(true).open(&p) {
                Ok(_) => {
                    let _ = fs::write(&p, who);
                    return Ok(Self(p));
                }
                Err(_) => {
                    // A crashed writer leaves it behind: after a minute it is stale.
                    let old = fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|e| e > Duration::from_secs(60));
                    if old {
                        let _ = fs::remove_file(&p);
                    } else {
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            }
        }
        Err(format!("la carpeta compartida está ocupada por {}; inténtalo en un momento", fs::read_to_string(&p).unwrap_or_default()))
    }
}

impl Drop for Mutex {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

// ---- this copy ---------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct State {
    hub: PathBuf,
    member: String,
    /// Document id → hub revision this copy last agreed on.
    base: BTreeMap<String, u64>,
}

/// What changed, per document.
#[derive(Clone, Debug, Serialize)]
pub struct DocStatus {
    pub id: DocumentId,
    pub name: String,
    pub changed_here: bool,
    /// Revisions published since this copy last pulled.
    pub behind: u64,
    pub only_here: bool,
    pub only_there: bool,
}

/// A document to merge (or add) on pull.
pub struct Pull {
    pub id: DocumentId,
    pub name: String,
    pub revision: u64,
    /// New in the hub: add it as is.
    pub added: Option<Document>,
    pub merge: Merge,
}

pub struct Team {
    pub root: PathBuf,
    pub hub: PathBuf,
    pub member: String,
    base: BTreeMap<String, u64>,
}

impl Team {
    pub fn is_member(root: &Path) -> bool {
        root.join(STATE).is_file()
    }

    pub fn open(root: &Path) -> R<Self> {
        let s: State = read(&root.join(STATE))?.ok_or("este proyecto no está en un equipo: usa `creativity-cli team init` o `team clone`")?;
        if !s.hub.join("hub.json").is_file() {
            return Err(format!("no se encuentra la carpeta compartida {}", s.hub.display()));
        }
        Ok(Self { root: root.into(), hub: s.hub, member: s.member, base: s.base })
    }

    fn save(&self) -> R<()> {
        put(&self.root.join(STATE), &State { hub: self.hub.clone(), member: self.member.clone(), base: self.base.clone() })
    }

    fn base_doc(&self, id: &DocumentId) -> R<Option<Document>> {
        read(&self.root.join(BASE).join(format!("{id}.json")))
    }

    fn set_base(&mut self, p: &Published) -> R<()> {
        put(&self.root.join(BASE).join(format!("{}.json", p.document.document_id)), &p.document)?;
        self.base.insert(p.document.document_id.to_string(), p.revision);
        self.save()
    }

    fn published(&self, id: &str) -> R<Option<Published>> {
        read(&self.hub.join("docs").join(format!("{id}.json")))
    }

    fn hub_docs(&self) -> R<Vec<Published>> {
        let mut out = Vec::new();
        let Ok(rd) = fs::read_dir(self.hub.join("docs")) else { return Ok(out) };
        for e in rd.flatten() {
            if e.path().extension().is_some_and(|x| x == "json") {
                if let Some(p) = read::<Published>(&e.path())? {
                    out.push(p);
                }
            }
        }
        out.sort_by(|a, b| a.document.name.cmp(&b.document.name));
        Ok(out)
    }

    /// Put an existing project in a new hub (empty folder), or join a hub made
    /// from this same project.
    pub fn init(p: &Project, hub: &Path, member: &str) -> R<Self> {
        let member = valid_member(member)?;
        fs::create_dir_all(hub.join("docs")).map_err(|e| e.to_string())?;
        let hub = &std::path::absolute(hub).map_err(|e| e.to_string())?;
        let mut t = Self { root: p.root.clone(), hub: hub.into(), member: member.clone(), base: BTreeMap::new() };
        match read::<HubInfo>(&hub.join("hub.json"))? {
            Some(h) if h.project_id != p.manifest.project_id.to_string() => return Err(format!("esa carpeta es del proyecto «{}», no de este", h.name)),
            Some(_) => {
                // Joining: what is in the hub is the common starting point.
                for d in t.hub_docs()? {
                    t.set_base(&d)?;
                }
                t.save()?;
            }
            None => {
                put(&hub.join("hub.json"), &HubInfo { project_id: p.manifest.project_id.to_string(), name: p.manifest.name.clone(), created_by: member, created: now() })?;
                t.save()?;
                t.publish(p, "Proyecto compartido")?;
            }
        }
        Ok(t)
    }

    /// A new copy of the hub's project in `dir`.
    pub fn clone_into(hub: &Path, dir: &Path, member: &str) -> R<Self> {
        let member = valid_member(member)?;
        let hub = &std::path::absolute(hub).map_err(|e| e.to_string())?;
        let info: HubInfo = read(&hub.join("hub.json"))?.ok_or("esa carpeta no es una carpeta compartida de Creativity")?;
        if dir.join("creativity.json").exists() {
            return Err(format!("{} ya tiene un proyecto", dir.display()));
        }
        let mut t = Self { root: dir.into(), hub: hub.into(), member, base: BTreeMap::new() };
        let docs = t.hub_docs()?;
        let manifest = Manifest {
            schema_version: creativity_document::CURRENT_SCHEMA,
            project_id: creativity_core::ProjectId::from_raw(info.project_id),
            name: info.name,
            documents: vec![],
            created_with: format!("creativity {} (equipo)", env!("CARGO_PKG_VERSION")),
        };
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        let mut project = Project { root: dir.into(), manifest };
        project.save_manifest().map_err(|e| e.to_string())?;
        for d in &docs {
            project.add_document(&d.document).map_err(|e| e.to_string())?;
            t.set_base(d)?;
        }
        copy_assets(&hub.join("assets"), &dir.join("assets"))?;
        t.save()?;
        Ok(t)
    }

    pub fn status(&self, p: &Project) -> R<Vec<DocStatus>> {
        let hub: BTreeMap<String, Published> = self.hub_docs()?.into_iter().map(|d| (d.document.document_id.to_string(), d)).collect();
        let mut out = Vec::new();
        for r in &p.manifest.documents {
            let mine = p.load_document(&r.document_id).map_err(|e| e.to_string())?;
            let base = self.base_doc(&r.document_id)?;
            let there = hub.get(r.document_id.as_str());
            out.push(DocStatus {
                id: r.document_id.clone(),
                name: r.name.clone(),
                changed_here: base.as_ref().is_none_or(|b| !same(b, &mine)),
                behind: there.map_or(0, |h| h.revision.saturating_sub(*self.base.get(r.document_id.as_str()).unwrap_or(&0))),
                only_here: there.is_none(),
                only_there: false,
            });
        }
        for (id, h) in &hub {
            if !p.manifest.documents.iter().any(|d| d.document_id.as_str() == id) {
                out.push(DocStatus { id: h.document.document_id.clone(), name: h.document.name.clone(), changed_here: false, behind: h.revision, only_here: false, only_there: true });
            }
        }
        Ok(out)
    }

    /// What pulling would do. Nothing is written.
    pub fn plan_pull(&self, p: &Project, take: &BTreeSet<(NodeId, String)>) -> R<Vec<Pull>> {
        let mut out = Vec::new();
        for h in self.hub_docs()? {
            let id = h.document.document_id.clone();
            let agreed = *self.base.get(id.as_str()).unwrap_or(&0);
            let local = p.manifest.documents.iter().any(|d| d.document_id == id);
            if !local {
                out.push(Pull { id, name: h.document.name.clone(), revision: h.revision, added: Some(h.document), merge: Merge::default() });
                continue;
            }
            if h.revision <= agreed {
                continue;
            }
            let mine = p.load_document(&id).map_err(|e| e.to_string())?;
            let base = self.base_doc(&id)?.unwrap_or_else(|| Document { nodes: Default::default(), roots: vec![], ..mine.clone() });
            let m = merge(&base, &mine, &h.document, take);
            out.push(Pull { id, name: h.document.name.clone(), revision: h.revision, added: None, merge: m });
        }
        Ok(out)
    }

    /// After a document's merge was applied (or it was added): the hub
    /// version becomes the agreed one. Assets missing here are copied.
    pub fn pulled(&mut self, id: &DocumentId) -> R<()> {
        let h = self.published(id.as_str())?.ok_or("el documento ya no está en la carpeta compartida")?;
        copy_assets(&self.hub.join("assets"), &self.root.join("assets"))?;
        self.set_base(&h)
    }

    /// Write what changed here. Refuses if someone published since the last
    /// pull, or if a change touches an object another member locked.
    pub fn publish(&mut self, p: &Project, message: &str) -> R<BTreeMap<String, u64>> {
        let _m = Mutex::take(&self.hub, &self.member)?;
        let locks = self.locks()?;
        let mut writes = Vec::new();
        for r in &p.manifest.documents {
            let mine = p.load_document(&r.document_id).map_err(|e| e.to_string())?;
            let there = self.published(r.document_id.as_str())?;
            let agreed = *self.base.get(r.document_id.as_str()).unwrap_or(&0);
            if let Some(h) = &there {
                if h.revision > agreed {
                    return Err(format!("{} publicó «{}» después de tu última actualización: trae los cambios primero (team pull)", h.author, r.name));
                }
                if same(&h.document, &mine) {
                    continue;
                }
            }
            let base = self.base_doc(&r.document_id)?;
            if let Some(b) = &base {
                let changed = touched(b, &mine);
                if let Some(l) = locks.iter().find(|l| l.author != self.member && l.document == r.document_id.as_str() && changed.contains(&l.node)) {
                    return Err(format!("«{}» de «{}» está bloqueado por {}: deshaz ese cambio o pídele que lo libere", l.name, r.name, l.author));
                }
            }
            writes.push(Published { revision: agreed + 1, author: self.member.clone(), time: now(), document: mine });
        }
        let mut done = BTreeMap::new();
        for w in writes {
            put(&self.hub.join("docs").join(format!("{}.json", w.document.document_id)), &w)?;
            done.insert(w.document.name.clone(), w.revision);
            self.set_base(&w)?;
        }
        copy_assets(&self.root.join("assets"), &self.hub.join("assets"))?;
        if !done.is_empty() {
            let e = Entry { time: now(), author: self.member.clone(), message: message.trim().chars().take(200).collect(), documents: done.clone() };
            let mut log = fs::OpenOptions::new().create(true).append(true).open(self.hub.join("log.jsonl")).map_err(|e| e.to_string())?;
            use std::io::Write;
            writeln!(log, "{}", serde_json::to_string(&e).expect("serializable")).map_err(|e| e.to_string())?;
        }
        Ok(done)
    }

    pub fn log(&self) -> R<Vec<Entry>> {
        let text = fs::read_to_string(self.hub.join("log.jsonl")).unwrap_or_default();
        Ok(text.lines().filter_map(|l| serde_json::from_str(l).ok()).collect())
    }

    // ---- locks ----

    pub fn locks(&self) -> R<Vec<Lock>> {
        Ok(read(&self.hub.join("locks.json"))?.unwrap_or_default())
    }

    /// Claim an object. Fails if someone else holds it.
    pub fn lock(&self, doc: &Document, node: &NodeId) -> R<Lock> {
        let n = doc.get(node).ok_or("ese objeto no existe")?;
        let _m = Mutex::take(&self.hub, &self.member)?;
        let mut all = self.locks()?;
        if let Some(l) = all.iter().find(|l| l.document == doc.document_id.as_str() && l.node == *node) {
            if l.author != self.member {
                return Err(format!("«{}» ya está bloqueado por {}", l.name, l.author));
            }
            return Ok(l.clone());
        }
        let l = Lock { document: doc.document_id.to_string(), node: node.clone(), name: n.name.clone(), author: self.member.clone(), since: now() };
        all.push(l.clone());
        put(&self.hub.join("locks.json"), &all)?;
        Ok(l)
    }

    /// Release own locks (all when `node` is `None`). Returns how many.
    pub fn unlock(&self, node: Option<&NodeId>) -> R<usize> {
        let _m = Mutex::take(&self.hub, &self.member)?;
        let mut all = self.locks()?;
        let before = all.len();
        all.retain(|l| !(l.author == self.member && node.is_none_or(|n| *n == l.node)));
        put(&self.hub.join("locks.json"), &all)?;
        Ok(before - all.len())
    }

    // ---- comments ----

    pub fn comments(&self) -> R<Vec<Comment>> {
        Ok(read(&self.hub.join("comments.json"))?.unwrap_or_default())
    }

    pub fn comment(&self, doc: &Document, node: Option<&NodeId>, text: &str) -> R<Comment> {
        let text = text.trim();
        if text.is_empty() || text.len() > 2000 {
            return Err("el comentario debe tener entre 1 y 2000 caracteres".into());
        }
        if let Some(n) = node {
            doc.get(n).ok_or("ese objeto no existe")?;
        }
        let _m = Mutex::take(&self.hub, &self.member)?;
        let mut all = self.comments()?;
        let c = Comment { id: uuid::Uuid::new_v4().simple().to_string()[..8].to_string(), document: doc.document_id.to_string(), node: node.cloned(), author: self.member.clone(), time: now(), text: text.into(), resolved: false };
        all.push(c.clone());
        put(&self.hub.join("comments.json"), &all)?;
        Ok(c)
    }

    pub fn resolve(&self, id: &str) -> R<()> {
        let _m = Mutex::take(&self.hub, &self.member)?;
        let mut all = self.comments()?;
        let c = all.iter_mut().find(|c| c.id == id).ok_or_else(|| format!("no existe el comentario {id}"))?;
        c.resolved = true;
        put(&self.hub.join("comments.json"), &all)
    }
}

/// Copy files missing at `to` (assets are content: never overwritten here).
fn copy_assets(from: &Path, to: &Path) -> R<()> {
    let Ok(rd) = fs::read_dir(from) else { return Ok(()) };
    for e in rd.flatten() {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if src.is_dir() {
            copy_assets(&src, &dst)?;
        } else if !dst.exists() {
            fs::create_dir_all(to).map_err(|e| e.to_string())?;
            fs::copy(&src, &dst).map_err(|e| format!("{}: {e}", src.display()))?;
        }
    }
    Ok(())
}

/// Add a document pulled from the hub to the project.
pub fn add_document(p: &mut Project, d: &Document) -> R<()> {
    p.add_document(d).map_err(|e| e.to_string())
}

