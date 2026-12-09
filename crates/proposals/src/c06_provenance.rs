//! C06: provenance graph from generated assets back to mask/layer/rig/revision; regeneration set.
use crate::{ProposalError, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ResourceKind { Mask, Layer, Rig, Revision, Emitter, Map, StudioAsset }

impl ResourceKind {
    /// Generated resources are rebuilt; the rest are authored sources.
    pub fn generated(self) -> bool { matches!(self, ResourceKind::Emitter | ResourceKind::Map | ResourceKind::StudioAsset) }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Resource { pub id: String, pub kind: ResourceKind, pub revision: u32 }

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Provenance {
    pub resources: BTreeMap<String, Resource>,
    /// output -> inputs it was built from.
    pub inputs: BTreeMap<String, BTreeSet<String>>,
}

impl Provenance {
    pub fn add(&mut self, id: &str, kind: ResourceKind) -> &mut Self {
        self.resources.insert(id.into(), Resource { id: id.into(), kind, revision: 1 });
        self
    }
    pub fn derive(&mut self, output: &str, from: &str) -> Result<()> {
        for id in [output, from] {
            if !self.resources.contains_key(id) { return Err(ProposalError::NotFound(id.into())); }
        }
        if output == from || self.ancestors(from).contains(output) {
            return Err(ProposalError::Invalid(format!("ciclo entre {from} y {output}")));
        }
        self.inputs.entry(output.into()).or_default().insert(from.into());
        Ok(())
    }
    pub fn ancestors(&self, id: &str) -> BTreeSet<String> {
        let mut seen = BTreeSet::new();
        let mut stack = vec![id.to_string()];
        while let Some(n) = stack.pop() {
            for i in self.inputs.get(&n).into_iter().flatten() {
                if seen.insert(i.clone()) { stack.push(i.clone()); }
            }
        }
        seen
    }
    /// Origins of a resource grouped by kind (mask, layer, rig, revision...).
    pub fn origins(&self, id: &str) -> BTreeMap<ResourceKind, Vec<String>> {
        let mut m: BTreeMap<ResourceKind, Vec<String>> = BTreeMap::new();
        for a in self.ancestors(id) { m.entry(self.resources[&a].kind).or_default().push(a); }
        m
    }
    /// Exactly the generated resources downstream of `changed`, in rebuild order.
    pub fn regenerate(&self, changed: &str) -> Result<Vec<String>> {
        if !self.resources.contains_key(changed) { return Err(ProposalError::NotFound(changed.into())); }
        let affected: BTreeSet<String> = self.resources.keys()
            .filter(|r| r.as_str() != changed && self.ancestors(r).contains(changed)).cloned().collect();
        let mut order: Vec<String> = affected.iter().filter(|r| self.resources[*r].kind.generated()).cloned().collect();
        order.sort_by_key(|r| (self.ancestors(r).len(), r.clone()));
        Ok(order)
    }
    /// Apply an edit: bump revisions of the changed source and everything rebuilt.
    pub fn apply_change(&mut self, changed: &str) -> Result<Vec<String>> {
        let regen = self.regenerate(changed)?;
        for id in std::iter::once(changed.to_string()).chain(regen.iter().cloned()) {
            if let Some(r) = self.resources.get_mut(&id) { r.revision += 1; }
        }
        Ok(regen)
    }
}
