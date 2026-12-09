//! Sync planning between a Creativity document and a Studio session.
//!
//! The planner keeps three snapshots per session:
//! - `l0`: what the local document looked like at the last confirmed batch,
//! - `s0`: what Studio held right after that batch,
//! - `s`:  what Studio holds now (equal to `s0` unless the plugin reported
//!   a change such as an undo).
//!
//! A local change (`L != l0`) is sent; a Studio change (`S != s0`) is kept
//! and reported as a divergence, never silently overwritten or re-sent;
//! when both changed the same key differently it is a conflict the user
//! resolves (plan §12.5).

pub mod protocol;
mod snapshot;

pub use snapshot::{Snapshot, K_CLASS, K_NAME, K_PARENT};

use creativity_core::{BatchId, NodeId, ProjectId, Revision, SessionId, Value};
use creativity_document::Document;
use protocol::*;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Resolution {
    KeepCreativity,
    KeepStudio,
}

/// Key identifying a mergeable unit: a property, a pseudo-property
/// (`$name`, `$parent`, `$class`) or the node's existence (`$exists`).
pub type Key = (NodeId, String);
pub const K_EXISTS: &str = "$exists";

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub node_id: NodeId,
    pub key: String,
    pub creativity: Option<Value>,
    pub studio: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Divergence {
    pub node_id: NodeId,
    pub key: String,
    pub creativity: Option<Value>,
    pub studio: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Policy {
    /// Three-way merge; Studio-side changes are kept and reported.
    #[default]
    Merge,
    /// Make Studio match Creativity exactly (explicit user action).
    ForceCreativity,
}

#[derive(Debug, Default)]
pub struct Plan {
    pub batch: Option<Batch>,
    pub conflicts: Vec<Conflict>,
    pub divergences: Vec<Divergence>,
    /// Values the user chose to keep from Studio; the UI applies them to the
    /// local document as ordinary commands so both sides agree.
    pub adopt: Vec<(NodeId, String, Option<Value>)>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Status {
    Ready,
    Applying { batch_id: BatchId, ops: usize },
    Confirmed { revision: Revision },
    Diverged { count: usize },
    Failed { message: String },
    PausedPlay,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct InFlight {
    batch: Batch,
    desired: Snapshot,
    local: Snapshot,
    attempts: u32,
}

/// Persisted per target place so a reconnect can rebase instead of
/// duplicating or blindly overwriting.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SyncState {
    pub revision: Revision,
    pub l0: Snapshot,
    pub s0: Snapshot,
}

pub struct SessionSync {
    pub session_id: SessionId,
    pub project_id: ProjectId,
    pub max_batch_ops: usize,
    state: SyncState,
    studio: Snapshot,
    in_flight: Option<InFlight>,
    /// Revision Studio last reported (its undo can move it backwards).
    studio_revision: Revision,
    pub status: Status,
    pub duplicates: Vec<String>,
    pub needs_snapshot: bool,
    /// Paired, but Studio has not sent its managed state yet.
    pub awaiting_baseline: bool,
}

impl SessionSync {
    /// Start a session from the plugin's pairing snapshot. `persisted` is the
    /// state saved for this place in a previous session, if any.
    pub fn new(
        session_id: SessionId,
        project_id: ProjectId,
        studio_revision: Revision,
        studio: Snapshot,
        persisted: Option<SyncState>,
    ) -> Self {
        let state = match persisted {
            Some(p) if p.revision == studio_revision && studio_revision > 0 => p,
            _ => SyncState {
                revision: studio_revision,
                l0: studio.clone(),
                s0: studio.clone(),
            },
        };
        let mut s = Self {
            session_id,
            project_id,
            max_batch_ops: 2000,
            state,
            studio,
            in_flight: None,
            studio_revision,
            status: Status::Ready,
            duplicates: Vec::new(),
            needs_snapshot: false,
            awaiting_baseline: false,
        };
        s.refresh_divergence_status();
        s
    }

    /// A session whose first Studio report becomes the baseline.
    pub fn awaiting(session_id: SessionId, project_id: ProjectId) -> Self {
        let mut s = Self::new(session_id, project_id, 0, Snapshot::default(), None);
        s.awaiting_baseline = true;
        s
    }

    /// Re-initialise from Studio's reported state, reusing the persisted
    /// state for this place only if Studio is at the same revision.
    pub fn rebase(
        &mut self,
        studio_revision: Revision,
        studio: Snapshot,
        persisted: Option<SyncState>,
    ) {
        let studio = match &persisted {
            Some(p) => studio.settle(&p.s0),
            None => studio,
        };
        let fresh = Self::new(
            self.session_id.clone(),
            self.project_id.clone(),
            studio_revision,
            studio,
            persisted,
        );
        let max = self.max_batch_ops;
        *self = fresh;
        self.max_batch_ops = max;
    }

    pub fn state(&self) -> &SyncState {
        &self.state
    }
    pub fn studio(&self) -> &Snapshot {
        &self.studio
    }
    pub fn revision(&self) -> Revision {
        self.state.revision
    }
    pub fn in_flight(&self) -> Option<&Batch> {
        self.in_flight.as_ref().map(|f| &f.batch)
    }

    /// What Studio has that differs from the last agreed state, as
    /// `Node.Property: agreed → Studio`, for the sync log.
    pub fn divergence_details(&self) -> Vec<String> {
        let show = |v: Option<Value>| v.map_or("(nada)".to_string(), |v| serde_json::to_string(&v).unwrap_or_default());
        diverged_keys(&self.state.s0, &self.studio)
            .into_iter()
            .map(|(id, k)| {
                let name = self.studio.nodes.get(&id).or_else(|| self.state.s0.nodes.get(&id)).map_or(id.to_string(), |n| n.name.clone());
                format!("{name}.{k}: {} → {}", show(self.state.s0.value(&id, &k)), show(self.studio.value(&id, &k)))
            })
            .collect()
    }

    fn refresh_divergence_status(&mut self) {
        if self.in_flight.is_some() {
            return;
        }
        let n = diverged_keys(&self.state.s0, &self.studio).len();
        if n > 0 {
            self.status = Status::Diverged { count: n };
        } else if matches!(self.status, Status::Diverged { .. }) {
            self.status = Status::Ready;
        }
    }

    /// Compute what to send. Does not change state; call [`Self::begin`] to
    /// put the batch in flight.
    pub fn plan(
        &self,
        doc: &Document,
        policy: Policy,
        resolutions: &BTreeMap<Key, Resolution>,
    ) -> Plan {
        let local = Snapshot::from_document(doc);
        let (desired, conflicts, divergences, adopt) = merge(
            &self.state.l0,
            &self.state.s0,
            &self.studio,
            &local,
            policy,
            resolutions,
        );
        let mut plan = Plan {
            conflicts,
            divergences,
            adopt,
            batch: None,
        };
        if !plan.conflicts.is_empty() {
            return plan;
        }
        let ops = diff(&self.studio, &desired);
        if !ops.is_empty() {
            plan.batch = Some(Batch {
                protocol_version: PROTOCOL_VERSION,
                project_id: self.project_id.clone(),
                session_id: self.session_id.clone(),
                batch_id: BatchId::new(),
                base_revision: self.studio_revision,
                target_revision: self.state.revision.max(self.studio_revision) + 1,
                operations: ops,
            });
        }
        plan
    }

    /// Put a planned batch in flight. Only one batch per session at a time,
    /// so the plugin can deduplicate retries by `batch_id`.
    pub fn begin(
        &mut self,
        doc: &Document,
        policy: Policy,
        resolutions: &BTreeMap<Key, Resolution>,
    ) -> Result<Plan, String> {
        if self.awaiting_baseline {
            return Err("esperando el estado inicial de Studio".into());
        }
        if self.in_flight.is_some() {
            return Err("ya hay un lote en curso".into());
        }
        if self.status == Status::PausedPlay {
            return Err("Studio está en modo Play; la sincronización está en pausa".into());
        }
        let mut plan = self.plan(doc, policy, resolutions);
        if let Some(b) = &plan.batch {
            if b.operations.len() > self.max_batch_ops {
                return Err(format!(
                    "el lote tiene {} operaciones; el máximo negociado es {}",
                    b.operations.len(),
                    self.max_batch_ops
                ));
            }
            let local = Snapshot::from_document(doc);
            let (desired, ..) = merge(
                &self.state.l0,
                &self.state.s0,
                &self.studio,
                &local,
                policy,
                resolutions,
            );
            self.status = Status::Applying {
                batch_id: b.batch_id.clone(),
                ops: b.operations.len(),
            };
            self.in_flight = Some(InFlight {
                batch: b.clone(),
                desired,
                local,
                attempts: 0,
            });
        }
        plan.batch = self.in_flight.as_ref().map(|f| f.batch.clone());
        Ok(plan)
    }

    /// Next message for a polling plugin. Re-sends the same in-flight batch
    /// (same `batch_id`) until it is acknowledged.
    pub fn poll(&mut self, interval_ms: u64) -> PollResponse {
        if self.needs_snapshot {
            return PollResponse::SnapshotRequest;
        }
        if let Some(f) = &mut self.in_flight {
            f.attempts += 1;
            return PollResponse::Batch {
                batch: f.batch.clone(),
            };
        }
        PollResponse::Idle {
            poll_interval_ms: interval_ms,
        }
    }

    /// Handle an ACK. Returns `true` if it confirmed a new revision.
    /// Unknown or duplicate ACKs are ignored.
    pub fn ack(&mut self, ack: Ack) -> bool {
        let Some(f) = &self.in_flight else {
            return false;
        };
        if f.batch.batch_id != ack.batch_id {
            return false;
        }
        let f = self.in_flight.take().unwrap();
        if ack.ok && ack.applied_revision == f.batch.target_revision {
            self.state = SyncState {
                revision: f.batch.target_revision,
                l0: f.local,
                s0: f.desired.clone(),
            };
            self.studio = f.desired;
            self.studio_revision = self.state.revision;
            self.status = Status::Confirmed {
                revision: self.state.revision,
            };
            self.refresh_divergence_status();
            true
        } else {
            let msg = if ack.errors.is_empty() {
                ack.code
                    .clone()
                    .unwrap_or_else(|| "fallo sin detalle".into())
            } else {
                ack.errors
                    .iter()
                    .map(|e| format!("op {}: {}", e.index, e.message))
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            if let Some(snap) = ack.snapshot {
                self.studio = Snapshot::from_nodes(snap).settle(&self.state.s0);
            }
            if ack.code.as_deref() == Some("stale_base") {
                // Studio is at another revision: rebase on what it reports.
                self.studio_revision = ack.applied_revision;
                self.state.revision = self.state.revision.max(ack.applied_revision);
                self.state.s0 = self.studio.clone();
            }
            self.status = if ack.code.as_deref() == Some("paused_play") {
                Status::PausedPlay
            } else {
                Status::Failed { message: msg }
            };
            false
        }
    }

    /// Studio reported its current managed state (undo/redo, manual edit,
    /// Play mode toggle). Marks divergence; never re-sends automatically.
    pub fn studio_report(&mut self, report: StudioReport) {
        self.needs_snapshot = false;
        self.duplicates = report.duplicates;
        self.studio = Snapshot::from_nodes(report.snapshot).settle(&self.state.s0);
        self.studio_revision = report.revision;
        if report.play_mode {
            self.status = Status::PausedPlay;
            return;
        }
        if self.status == Status::PausedPlay {
            self.status = Status::Ready;
        }
        self.refresh_divergence_status();
    }

    /// Drop the in-flight batch (e.g. the plugin disconnected before acking)
    /// and ask for a fresh snapshot on reconnection.
    pub fn abandon_in_flight(&mut self) {
        if self.in_flight.take().is_some() {
            self.needs_snapshot = true;
            self.status = Status::Ready;
        }
    }
}

fn exists(s: &Snapshot, id: &NodeId) -> Option<Value> {
    s.nodes.contains_key(id).then_some(Value::Bool(true))
}

fn diverged_keys(s0: &Snapshot, s: &Snapshot) -> Vec<Key> {
    let ids: BTreeSet<&NodeId> = s0.nodes.keys().chain(s.nodes.keys()).collect();
    let mut out = Vec::new();
    for id in ids {
        if exists(s0, id) != exists(s, id) {
            out.push((id.clone(), K_EXISTS.to_string()));
            continue;
        }
        let keys: BTreeSet<String> = s0.keys(id).into_iter().chain(s.keys(id)).collect();
        for k in keys {
            if s0.value(id, &k) != s.value(id, &k) {
                out.push((id.clone(), k));
            }
        }
    }
    out
}

type MergeOut = (
    Snapshot,
    Vec<Conflict>,
    Vec<Divergence>,
    Vec<(NodeId, String, Option<Value>)>,
);

/// Per-key three-way merge producing the desired Studio state.
fn merge(
    l0: &Snapshot,
    s0: &Snapshot,
    s: &Snapshot,
    l: &Snapshot,
    policy: Policy,
    res: &BTreeMap<Key, Resolution>,
) -> MergeOut {
    let mut conflicts = Vec::new();
    let mut divergences = Vec::new();
    let mut adopt = Vec::new();

    // Decide one key; returns the chosen value.
    let mut decide = |id: &NodeId,
                      key: &str,
                      lv: Option<Value>,
                      l0v: Option<Value>,
                      sv: Option<Value>,
                      s0v: Option<Value>|
     -> Option<Value> {
        if policy == Policy::ForceCreativity {
            return lv;
        }
        let lc = lv != l0v;
        let sc = sv != s0v;
        match (lc, sc) {
            (true, false) => lv,
            (false, false) => {
                if sv != lv && key != K_CLASS {
                    divergences.push(Divergence {
                        node_id: id.clone(),
                        key: key.into(),
                        creativity: lv,
                        studio: sv.clone(),
                    });
                }
                sv
            }
            (false, true) => {
                if sv != lv {
                    divergences.push(Divergence {
                        node_id: id.clone(),
                        key: key.into(),
                        creativity: lv,
                        studio: sv.clone(),
                    });
                }
                sv
            }
            (true, true) if lv == sv => lv,
            (true, true) => match res.get(&(id.clone(), key.to_string())) {
                Some(Resolution::KeepCreativity) => lv,
                Some(Resolution::KeepStudio) => {
                    adopt.push((id.clone(), key.to_string(), sv.clone()));
                    sv
                }
                None => {
                    conflicts.push(Conflict {
                        node_id: id.clone(),
                        key: key.into(),
                        creativity: lv,
                        studio: sv.clone(),
                    });
                    sv
                }
            },
        }
    };

    let mut desired = Snapshot::default();
    // Candidate order: local order first, then Studio-only nodes.
    let mut order: Vec<NodeId> = l.order.clone();
    for id in s.order.iter().chain(s0.order.iter()).chain(l0.order.iter()) {
        if !l.nodes.contains_key(id) && !order.contains(id) {
            order.push(id.clone());
        }
    }
    for id in &order {
        let keep = decide(
            id,
            K_EXISTS,
            exists(l, id),
            exists(l0, id),
            exists(s, id),
            exists(s0, id),
        );
        if keep.is_none() {
            continue;
        }
        // Source of the node's shape: whichever side has it.
        let base = l
            .nodes
            .get(id)
            .or_else(|| s.nodes.get(id))
            .cloned()
            .unwrap();
        let mut node = base.clone();
        node.properties.clear();
        let keys: BTreeSet<String> = [l, l0, s, s0].iter().flat_map(|x| x.keys(id)).collect();
        for k in keys {
            // Without the node on one side, compare against that side's
            // absence so a new node takes all its values from where it lives.
            let v = decide(
                id,
                &k,
                l.value(id, &k),
                l0.value(id, &k),
                s.value(id, &k),
                s0.value(id, &k),
            );
            match k.as_str() {
                K_NAME => {
                    node.name = v
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or(base.name.clone())
                }
                K_CLASS => {
                    node.class = v
                        .and_then(|v| v.as_str().map(str::to_string))
                        .unwrap_or(base.class.clone())
                }
                K_PARENT => {
                    node.parent_id = v
                        .and_then(|v| v.as_str().map(str::to_string))
                        .filter(|p| !p.is_empty())
                        .map(NodeId::from_raw)
                }
                _ => {
                    if let Some(v) = v {
                        node.properties.insert(k, v);
                    }
                }
            }
        }
        desired.nodes.insert(id.clone(), node);
    }
    // Drop nodes whose parent did not survive, then fix order parent-first.
    let list = desired.nodes.into_values().collect::<Vec<_>>();
    let desired = Snapshot::from_nodes_keep_orphans_out(list);
    (desired, conflicts, divergences, adopt)
}

impl Snapshot {
    fn from_nodes_keep_orphans_out(list: Vec<SnapNode>) -> Self {
        let ids: BTreeSet<NodeId> = list.iter().map(|n| n.node_id.clone()).collect();
        let kept: Vec<SnapNode> = list
            .into_iter()
            .filter(|n| n.parent_id.as_ref().is_none_or(|p| ids.contains(p)))
            .collect();
        Snapshot::from_nodes(kept)
    }
}

/// Operations that turn Studio state `from` into `to`. Order: deletes for
/// class changes, creates (parent-first), reparents, renames, properties,
/// then remaining deletes (top-most only) so moved children survive.
pub fn diff(from: &Snapshot, to: &Snapshot) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut recreate: BTreeSet<NodeId> = BTreeSet::new();
    let mut refs: Vec<Op> = Vec::new();
    for id in &to.order {
        if let (Some(a), Some(b)) = (from.nodes.get(id), to.nodes.get(id)) {
            if a.class != b.class {
                ops.push(Op::Delete {
                    node_id: id.clone(),
                });
                // Descendants in Studio are destroyed with it.
                let mut stack = vec![id.clone()];
                while let Some(x) = stack.pop() {
                    recreate.insert(x.clone());
                    for n in from
                        .nodes
                        .values()
                        .filter(|n| n.parent_id.as_ref() == Some(&x))
                    {
                        stack.push(n.node_id.clone());
                    }
                }
            }
        }
    }
    for id in &to.order {
        let b = &to.nodes[id];
        if !from.nodes.contains_key(id) || recreate.contains(id) {
            // References wait until every instance exists.
            let (links, properties): (BTreeMap<_, _>, BTreeMap<_, _>) = b
                .properties
                .clone()
                .into_iter()
                .partition(|(_, v)| v.as_ref_id().is_some());
            ops.push(Op::Create {
                node_id: id.clone(),
                class: b.class.clone(),
                name: b.name.clone(),
                parent_id: b.parent_id.clone(),
                properties,
            });
            refs.extend(links.into_iter().map(|(k, v)| Op::SetProperty {
                node_id: id.clone(),
                property: k,
                value: Some(v),
            }));
        }
    }
    ops.append(&mut refs);
    for id in &to.order {
        let b = &to.nodes[id];
        let Some(a) = from.nodes.get(id) else {
            continue;
        };
        if recreate.contains(id) {
            continue;
        }
        if a.parent_id != b.parent_id {
            ops.push(Op::Reparent {
                node_id: id.clone(),
                parent_id: b.parent_id.clone(),
            });
        }
        if a.name != b.name {
            ops.push(Op::Rename {
                node_id: id.clone(),
                name: b.name.clone(),
            });
        }
        let keys: BTreeSet<&String> = a.properties.keys().chain(b.properties.keys()).collect();
        for k in keys {
            let (va, vb) = (a.properties.get(k), b.properties.get(k));
            let stale = vb
                .and_then(Value::as_ref_id)
                .is_some_and(|t| recreate.contains(t));
            if va != vb || stale {
                ops.push(Op::SetProperty {
                    node_id: id.clone(),
                    property: k.clone(),
                    value: vb.cloned(),
                });
            }
        }
    }
    for id in &from.order {
        if to.nodes.contains_key(id) || recreate.contains(id) {
            continue;
        }
        let parent_also_deleted = from.nodes[id]
            .parent_id
            .as_ref()
            .is_some_and(|p| from.nodes.contains_key(p) && !to.nodes.contains_key(p));
        if !parent_also_deleted {
            ops.push(Op::Delete {
                node_id: id.clone(),
            });
        }
    }
    ops
}

/// Apply operations to a snapshot exactly as the plugin would. Used by the
/// simulated Studio in tests and by `creativity-cli diff`.
pub fn apply_ops(s: &Snapshot, ops: &[Op]) -> Result<Snapshot, OpError> {
    let mut nodes = s.nodes.clone();
    for (index, op) in ops.iter().enumerate() {
        let err = |m: &str| OpError {
            index,
            message: m.to_string(),
        };
        match op {
            Op::Create {
                node_id,
                class,
                name,
                parent_id,
                properties,
            } => {
                if nodes.contains_key(node_id) {
                    return Err(err("duplicado"));
                }
                if let Some(p) = parent_id {
                    if !nodes.contains_key(p) {
                        return Err(err("padre inexistente"));
                    }
                }
                nodes.insert(
                    node_id.clone(),
                    SnapNode {
                        node_id: node_id.clone(),
                        class: class.clone(),
                        name: name.clone(),
                        parent_id: parent_id.clone(),
                        properties: properties.clone(),
                    },
                );
            }
            Op::SetProperty {
                node_id,
                property,
                value,
            } => {
                let n = nodes.get_mut(node_id).ok_or_else(|| err("no existe"))?;
                match value {
                    Some(v) => n.properties.insert(property.clone(), v.clone()),
                    None => n.properties.remove(property),
                };
            }
            Op::Rename { node_id, name } => {
                nodes.get_mut(node_id).ok_or_else(|| err("no existe"))?.name = name.clone()
            }
            Op::Reparent { node_id, parent_id } => {
                if let Some(p) = parent_id {
                    if !nodes.contains_key(p) {
                        return Err(err("padre inexistente"));
                    }
                }
                nodes
                    .get_mut(node_id)
                    .ok_or_else(|| err("no existe"))?
                    .parent_id = parent_id.clone();
            }
            Op::Delete { node_id } => {
                if nodes.remove(node_id).is_none() {
                    return Err(err("no existe"));
                }
                loop {
                    let orphans: Vec<NodeId> = nodes
                        .values()
                        .filter(|n| n.parent_id.as_ref().is_some_and(|p| !nodes.contains_key(p)))
                        .map(|n| n.node_id.clone())
                        .collect();
                    if orphans.is_empty() {
                        break;
                    }
                    for o in orphans {
                        nodes.remove(&o);
                    }
                }
            }
        }
    }
    Ok(Snapshot::from_nodes(nodes.into_values().collect()))
}

#[cfg(test)]
mod tests;
