//! C03: store an effect intent by socket role and retarget it to another rig (accept required).
use crate::{ProposalError, Result};
use creativity_relations::{Body, Vec3};
use serde::{Deserialize, Serialize};

/// "Comes out of the wrist": role + synonyms, local offset and reference scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EffectIntent {
    pub effect: String,
    pub role: String,
    pub synonyms: Vec<String>,
    /// Preferred side ("right"/"left"), if any.
    pub side: Option<String>,
    pub direction: Vec3,
    pub source_rig_height: f32,
}

impl EffectIntent {
    pub fn wrist(effect: &str, side: Option<&str>, direction: Vec3, rig_height: f32) -> Self {
        EffectIntent {
            effect: effect.into(), role: "wrist".into(),
            synonyms: ["wrist", "muneca", "muñeca", "hand", "mano", "forearm"].map(String::from).to_vec(),
            side: side.map(String::from), direction, source_rig_height: rig_height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Rig {
    pub name: String,
    pub height: f32,
    pub bodies: Vec<Body>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferSuggestion {
    pub body: String,
    pub socket: String,
    /// Effect direction in the new socket frame (socket normal blended with intent).
    pub orientation: Vec3,
    pub scale: f32,
    pub score: f32,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransferProposal {
    pub intent: EffectIntent,
    pub rig: String,
    pub suggestions: Vec<TransferSuggestion>,
    pub accepted: Option<usize>,
}

fn norm(v: Vec3) -> Vec3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 { [0.0, 1.0, 0.0] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// Rank every socket of the new rig against the intent.
pub fn suggest_transfer(intent: &EffectIntent, rig: &Rig) -> TransferProposal {
    let mut out = Vec::new();
    for b in &rig.bodies {
        for s in &b.sockets {
            let name = format!("{} {}", b.id, s.name).to_lowercase();
            let mut score = 0.0;
            let mut why = Vec::new();
            if name.contains(&intent.role) { score += 0.6; why.push("rol exacto".to_string()); }
            else if let Some(syn) = intent.synonyms.iter().find(|w| name.contains(w.as_str())) {
                score += 0.4; why.push(format!("sinónimo «{syn}»"));
            }
            if score == 0.0 { continue; }
            if let Some(side) = &intent.side {
                let alt = if side == "right" { ["right", "derech", "r_"] } else { ["left", "izquierd", "l_"] };
                if alt.iter().any(|a| name.contains(a)) { score += 0.3; why.push("mismo lado".into()); }
            }
            let n = norm(s.normal);
            let d = norm(intent.direction);
            let align = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
            score += 0.1 * align.max(0.0);
            out.push(TransferSuggestion {
                body: b.id.clone(), socket: s.name.clone(),
                orientation: norm([n[0] + d[0], n[1] + d[1], n[2] + d[2]]),
                scale: rig.height / intent.source_rig_height.max(1e-6),
                score, reason: why.join(", "),
            });
        }
    }
    out.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap().then(a.socket.cmp(&b.socket)));
    TransferProposal { intent: intent.clone(), rig: rig.name.clone(), suggestions: out, accepted: None }
}

impl TransferProposal {
    pub fn accept(&mut self, i: usize) -> Result<()> {
        if i >= self.suggestions.len() { return Err(ProposalError::NotFound(format!("sugerencia {i}"))); }
        self.accepted = Some(i);
        Ok(())
    }
    /// Final binding; only after explicit acceptance.
    pub fn binding(&self) -> Result<&TransferSuggestion> {
        self.accepted.map(|i| &self.suggestions[i]).ok_or(ProposalError::NotAccepted)
    }
}
