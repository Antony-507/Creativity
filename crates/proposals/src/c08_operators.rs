//! C08: typed plugin operators and an MCP-style seed trial returning thumbnails, costs and an applicable change.
use crate::{ProposalError, Result};
use creativity_particles::{SimConfig, Simulation};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParamType { Float, Int, Bool, Text }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum ParamValue { Bool(bool), Int(i64), Float(f64), Text(String) }

impl ParamValue {
    fn matches(&self, t: ParamType) -> bool {
        matches!((self, t), (ParamValue::Bool(_), ParamType::Bool) | (ParamValue::Int(_), ParamType::Int)
            | (ParamValue::Float(_), ParamType::Float) | (ParamValue::Int(_), ParamType::Float) | (ParamValue::Text(_), ParamType::Text))
    }
    pub fn as_f64(&self) -> Option<f64> {
        match self { ParamValue::Float(v) => Some(*v), ParamValue::Int(v) => Some(*v as f64), _ => None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParamSpec { pub name: String, pub ty: ParamType, pub default: Option<ParamValue> }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OperatorSpec { pub id: String, pub plugin: String, pub description: String, pub params: Vec<ParamSpec> }

pub type Params = BTreeMap<String, ParamValue>;
type OpFn = Box<dyn Fn(&Params, &mut SimConfig) + Send + Sync>;

#[derive(Default)]
pub struct OperatorRegistry { ops: BTreeMap<String, (OperatorSpec, OpFn)> }

impl OperatorRegistry {
    pub fn register(&mut self, spec: OperatorSpec, f: impl Fn(&Params, &mut SimConfig) + Send + Sync + 'static) -> Result<()> {
        if self.ops.contains_key(&spec.id) { return Err(ProposalError::Invalid(format!("operador duplicado {}", spec.id))); }
        self.ops.insert(spec.id.clone(), (spec, Box::new(f)));
        Ok(())
    }
    pub fn specs(&self) -> Vec<&OperatorSpec> { self.ops.values().map(|(s, _)| s).collect() }
    /// Type-check params and fill defaults.
    pub fn validate(&self, op: &str, params: &Params) -> Result<Params> {
        let (spec, _) = self.ops.get(op).ok_or_else(|| ProposalError::NotFound(format!("operador {op}")))?;
        let mut out = Params::new();
        for p in &spec.params {
            match params.get(&p.name).or(p.default.as_ref()) {
                Some(v) if v.matches(p.ty) => { out.insert(p.name.clone(), v.clone()); }
                Some(_) => return Err(ProposalError::Invalid(format!("el parámetro {} debe ser {:?}", p.name, p.ty))),
                None => return Err(ProposalError::Invalid(format!("falta el parámetro {}", p.name))),
            }
        }
        if let Some(k) = params.keys().find(|k| !spec.params.iter().any(|p| &p.name == *k)) {
            return Err(ProposalError::Invalid(format!("parámetro desconocido {k}")));
        }
        Ok(out)
    }
    pub fn apply(&self, change: &ApplicableChange, cfg: &mut SimConfig) -> Result<()> {
        let params = self.validate(&change.operator, &change.params)?;
        (self.ops[&change.operator].1)(&params, cfg);
        cfg.seed = change.seed;
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeedTrialRequest {
    pub operator: String,
    pub params: Params,
    pub base: SimConfig,
    pub seeds: Vec<u64>,
    pub steps: u64,
    pub thumbnail_size: u32,
}

/// Grayscale top-down (XZ) density preview.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Preview { pub width: u32, pub height: u32, pub pixels: Vec<u8> }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Trial { pub seed: u64, pub preview: Preview, pub particles: usize, pub cost: u64 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ApplicableChange { pub operator: String, pub params: Params, pub seed: u64 }

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SeedTrialResponse { pub trials: Vec<Trial>, pub change: ApplicableChange }

fn preview(sim: &Simulation, size: u32) -> Preview {
    let s = size.max(1);
    let mut px = vec![0u32; (s * s) as usize];
    let ps = &sim.state.particles;
    let (mut lo, mut hi) = (creativity_particles::Vec3::new(f32::MAX, 0.0, f32::MAX), creativity_particles::Vec3::new(f32::MIN, 0.0, f32::MIN));
    for p in ps { lo = lo.min(p.position); hi = hi.max(p.position); }
    for p in ps {
        let u = ((p.position.x - lo.x) / (hi.x - lo.x).max(1e-6) * (s - 1) as f32) as u32;
        let v = ((p.position.z - lo.z) / (hi.z - lo.z).max(1e-6) * (s - 1) as f32) as u32;
        px[(v.min(s - 1) * s + u.min(s - 1)) as usize] += 1;
    }
    let max = px.iter().copied().max().unwrap_or(0).max(1);
    Preview { width: s, height: s, pixels: px.iter().map(|&c| (c * 255 / max) as u8).collect() }
}

/// Run the operator once per seed; the suggested change is the cheapest non-empty trial.
pub fn run_seed_trials(reg: &OperatorRegistry, req: &SeedTrialRequest) -> Result<SeedTrialResponse> {
    if req.seeds.is_empty() { return Err(ProposalError::Invalid("no hay semillas que probar".into())); }
    let params = reg.validate(&req.operator, &req.params)?;
    let f = &reg.ops[&req.operator].1;
    let mut trials = Vec::new();
    for &seed in &req.seeds {
        let mut cfg = req.base.clone();
        f(&params, &mut cfg);
        cfg.seed = seed;
        let mut sim = Simulation::new(cfg);
        sim.run(req.steps);
        trials.push(Trial { seed, preview: preview(&sim, req.thumbnail_size), particles: sim.state.particles.len(), cost: sim.state.particle_steps });
    }
    let best = trials.iter().filter(|t| t.particles > 0).min_by_key(|t| (t.cost, t.seed)).unwrap_or(&trials[0]);
    let change = ApplicableChange { operator: req.operator.clone(), params, seed: best.seed };
    Ok(SeedTrialResponse { trials, change })
}

/// MCP-style JSON entry point: request JSON in, response JSON (or Spanish error) out.
pub fn handle_mcp(reg: &OperatorRegistry, json: &str) -> std::result::Result<String, String> {
    let req: SeedTrialRequest = serde_json::from_str(json).map_err(|e| format!("petición no válida: {e}"))?;
    let resp = run_seed_trials(reg, &req).map_err(|e| e.to_string())?;
    serde_json::to_string(&resp).map_err(|e| e.to_string())
}
