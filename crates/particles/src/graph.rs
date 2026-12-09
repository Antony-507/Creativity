//! Procedural node graph with typed ports (H05).
use crate::collision::{self, Collider, CollisionEvent};
use crate::emitter::Emitter;
use crate::forces::{Force, ForceField};
use crate::math::Rng;
use crate::particle::Particle;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PortType {
    Particles,
    Field,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum NodeKind {
    /// out: particles
    Emit(Emitter),
    /// in: field (optional, merged); out: field
    Force(Force),
    /// in: particles (new births, may be multiple), field; out: particles
    Integrate,
    /// in: particles; out: particles
    Collide(Vec<Collider>),
    /// in: particles. Its result feeds back into Integrate on the next step.
    Output,
}

impl NodeKind {
    pub fn inputs(&self) -> &'static [(&'static str, PortType)] {
        match self {
            NodeKind::Emit(_) => &[],
            NodeKind::Force(_) => &[("field", PortType::Field)],
            NodeKind::Integrate => &[("particles", PortType::Particles), ("field", PortType::Field)],
            NodeKind::Collide(_) | NodeKind::Output => &[("particles", PortType::Particles)],
        }
    }
    pub fn outputs(&self) -> &'static [(&'static str, PortType)] {
        match self {
            NodeKind::Emit(_) | NodeKind::Integrate | NodeKind::Collide(_) => &[("particles", PortType::Particles)],
            NodeKind::Force(_) => &[("field", PortType::Field)],
            NodeKind::Output => &[],
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: String,
    pub kind: NodeKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Edge {
    pub from: String,
    pub from_port: String,
    pub to: String,
    pub to_port: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum GraphError {
    UnknownNode(String),
    UnknownPort { node: String, port: String },
    TypeMismatch { from: PortType, to: PortType },
    Cycle,
    MissingOutput,
    /// First node (in evaluation order) whose output contains NaN/infinity.
    InvalidValue { node: String, port: String, step: u64 },
}

impl std::fmt::Display for GraphError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            GraphError::UnknownNode(n) => write!(f, "nodo desconocido: {n}"),
            GraphError::UnknownPort { node, port } => write!(f, "puerto desconocido {port} en {node}"),
            GraphError::TypeMismatch { from, to } => write!(f, "tipos incompatibles: {from:?} → {to:?}"),
            GraphError::Cycle => write!(f, "el grafo contiene un ciclo"),
            GraphError::MissingOutput => write!(f, "falta un nodo de salida"),
            GraphError::InvalidValue { node, port, step } => {
                write!(f, "valor inválido (NaN o infinito) en el nodo {node}, puerto {port}, paso {step}")
            }
        }
    }
}
impl std::error::Error for GraphError {}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphRun {
    pub particles: Vec<Particle>,
    pub events: Vec<CollisionEvent>,
    pub steps: u64,
}

#[derive(Debug, Clone)]
enum Value {
    Particles(Vec<Particle>),
    Field(ForceField),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    pub seed: u64,
    pub dt: f32,
}

impl Graph {
    pub fn new(seed: u64, dt: f32) -> Self {
        Self { nodes: vec![], edges: vec![], seed, dt }
    }
    pub fn add(&mut self, id: &str, kind: NodeKind) -> &mut Self {
        self.nodes.push(Node { id: id.into(), kind });
        self
    }
    fn node(&self, id: &str) -> Result<&Node, GraphError> {
        self.nodes.iter().find(|n| n.id == id).ok_or_else(|| GraphError::UnknownNode(id.into()))
    }
    /// Connect ports, checking that both exist and types match.
    pub fn connect(&mut self, from: &str, from_port: &str, to: &str, to_port: &str) -> Result<(), GraphError> {
        let port = |n: &Node, p: &str, outs: bool| {
            let list = if outs { n.kind.outputs() } else { n.kind.inputs() };
            list.iter().find(|(name, _)| *name == p).map(|(_, t)| *t).ok_or_else(|| GraphError::UnknownPort {
                node: n.id.clone(),
                port: p.into(),
            })
        };
        let a = port(self.node(from)?, from_port, true)?;
        let b = port(self.node(to)?, to_port, false)?;
        if a != b {
            return Err(GraphError::TypeMismatch { from: a, to: b });
        }
        self.edges.push(Edge { from: from.into(), from_port: from_port.into(), to: to.into(), to_port: to_port.into() });
        Ok(())
    }
    fn order(&self) -> Result<Vec<usize>, GraphError> {
        let idx: BTreeMap<&str, usize> = self.nodes.iter().enumerate().map(|(i, n)| (n.id.as_str(), i)).collect();
        let mut indeg = vec![0usize; self.nodes.len()];
        for e in &self.edges {
            indeg[*idx.get(e.to.as_str()).ok_or_else(|| GraphError::UnknownNode(e.to.clone()))?] += 1;
        }
        let mut q: VecDeque<usize> = (0..self.nodes.len()).filter(|&i| indeg[i] == 0).collect();
        let mut out = Vec::new();
        while let Some(i) = q.pop_front() {
            out.push(i);
            for e in self.edges.iter().filter(|e| e.from == self.nodes[i].id) {
                let j = idx[e.to.as_str()];
                indeg[j] -= 1;
                if indeg[j] == 0 {
                    q.push_back(j);
                }
            }
        }
        if out.len() != self.nodes.len() {
            return Err(GraphError::Cycle);
        }
        Ok(out)
    }

    /// Ids of nodes that feed an Output node (directly or transitively); others are ignored by `run`.
    pub fn live_nodes(&self) -> std::collections::BTreeSet<String> {
        let mut live: std::collections::BTreeSet<String> =
            self.nodes.iter().filter(|n| matches!(n.kind, NodeKind::Output)).map(|n| n.id.clone()).collect();
        let mut changed = true;
        while changed {
            changed = false;
            for e in &self.edges {
                if live.contains(&e.to) && live.insert(e.from.clone()) {
                    changed = true;
                }
            }
        }
        live
    }
    /// Nodes not connected to any output.
    pub fn dead_nodes(&self) -> Vec<String> {
        let live = self.live_nodes();
        self.nodes.iter().filter(|n| !live.contains(&n.id)).map(|n| n.id.clone()).collect()
    }

    /// Evaluate the graph for `steps` fixed steps.
    pub fn run(&self, steps: u64) -> Result<GraphRun, GraphError> {
        if !self.nodes.iter().any(|n| matches!(n.kind, NodeKind::Output)) {
            return Err(GraphError::MissingOutput);
        }
        let live = self.live_nodes();
        let order: Vec<usize> = self.order()?.into_iter().filter(|i| live.contains(&self.nodes[*i].id)).collect();
        let mut state: Vec<Particle> = Vec::new();
        let mut next_id = 0u64;
        let mut events = Vec::new();
        for step in 0..steps {
            let t0 = step as f32 * self.dt;
            let mut values: BTreeMap<String, Value> = BTreeMap::new();
            let mut prev_pos: BTreeMap<u64, crate::math::Vec3> = BTreeMap::new();
            for &i in &order {
                let node = &self.nodes[i];
                let inputs = |port: &str| -> Vec<&Value> {
                    self.edges
                        .iter()
                        .filter(|e| e.to == node.id && e.to_port == port)
                        .filter_map(|e| values.get(&e.from))
                        .collect()
                };
                let parts = |port: &str| -> Vec<Particle> {
                    inputs(port)
                        .into_iter()
                        .flat_map(|v| if let Value::Particles(p) = v { p.clone() } else { vec![] })
                        .collect()
                };
                let field_in = |port: &str| -> ForceField {
                    let mut f = ForceField::default();
                    for v in inputs(port) {
                        if let Value::Field(ff) = v {
                            f.forces.extend(ff.forces.iter().cloned());
                        }
                    }
                    f
                };
                let out = match &node.kind {
                    NodeKind::Emit(e) => {
                        let mut rng = Rng::derive(&[self.seed, e.seed, step, i as u64]);
                        Some(Value::Particles(e.emit(i, self.dt, &mut rng, &mut next_id)))
                    }
                    NodeKind::Force(f) => {
                        let mut ff = field_in("field");
                        ff.forces.push(f.clone());
                        Some(Value::Field(ff))
                    }
                    NodeKind::Integrate => {
                        let field = field_in("field");
                        let mut ps = std::mem::take(&mut state);
                        ps.extend(parts("particles"));
                        for p in ps.iter_mut() {
                            prev_pos.insert(p.id, p.position);
                            field.integrate(p, self.dt);
                            p.age += self.dt;
                        }
                        ps.retain(|p| p.alive());
                        Some(Value::Particles(ps))
                    }
                    NodeKind::Collide(cs) => {
                        let mut ps = parts("particles");
                        for p in ps.iter_mut() {
                            let prev = prev_pos.get(&p.id).copied().unwrap_or(p.position - p.velocity * self.dt);
                            let (evs, _) = collision::resolve_multi(p, prev, cs, t0, self.dt, step, 4);
                            events.extend(evs);
                        }
                        Some(Value::Particles(ps))
                    }
                    NodeKind::Output => {
                        state = parts("particles");
                        None
                    }
                };
                if let Some(v) = out {
                    let ok = match &v {
                        Value::Particles(ps) => ps.iter().all(Particle::is_finite),
                        Value::Field(f) => f.is_finite(),
                    };
                    if !ok {
                        let port = node.kind.outputs().first().map(|p| p.0).unwrap_or("").to_string();
                        return Err(GraphError::InvalidValue { node: node.id.clone(), port, step });
                    }
                    values.insert(node.id.clone(), v);
                }
            }
        }
        Ok(GraphRun { particles: state, events, steps })
    }
}
