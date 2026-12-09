//! Wire protocol between Creativity and the Studio plugin (plan §12.4).
//! This is Creativity's own protocol, not a Roblox API.

use creativity_core::{BatchId, CFrame, Color3, DocumentId, NodeId, ProjectId, Revision, SessionId, Value, Vector3};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const PROTOCOL_VERSION: u32 = 1;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    Create {
        node_id: NodeId,
        class: String,
        name: String,
        /// `None` = the managed target container (StarterGui by default).
        parent_id: Option<NodeId>,
        properties: BTreeMap<String, Value>,
    },
    SetProperty {
        node_id: NodeId,
        property: String,
        /// `None` resets the property to the class default.
        value: Option<Value>,
    },
    Rename {
        node_id: NodeId,
        name: String,
    },
    Reparent {
        node_id: NodeId,
        parent_id: Option<NodeId>,
    },
    Delete {
        node_id: NodeId,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Batch {
    pub protocol_version: u32,
    pub project_id: ProjectId,
    pub session_id: SessionId,
    pub batch_id: BatchId,
    pub base_revision: Revision,
    pub target_revision: Revision,
    pub operations: Vec<Op>,
}

/// One managed instance as reported by the plugin, or derived from a document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SnapNode {
    pub node_id: NodeId,
    pub class: String,
    pub name: String,
    pub parent_id: Option<NodeId>,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpError {
    pub index: usize,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ack {
    pub batch_id: BatchId,
    pub ok: bool,
    /// Revision now held by Studio (the target on success, the base on failure).
    pub applied_revision: Revision,
    #[serde(default)]
    pub errors: Vec<OpError>,
    /// e.g. `stale_base`, `paused_play`, `validation`, `apply_failed`.
    #[serde(default)]
    pub code: Option<String>,
    /// Current managed state, sent on failure so the planner can rebase.
    #[serde(default)]
    pub snapshot: Option<Vec<SnapNode>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairRequest {
    pub code: String,
    pub protocol_versions: Vec<u32>,
    pub studio_session_id: String,
    #[serde(default)]
    pub place_name: String,
    #[serde(default)]
    pub place_id: u64,
    /// Revision recorded on the managed roots (0 if none).
    #[serde(default)]
    pub revision: Revision,
    #[serde(default)]
    pub snapshot: Vec<SnapNode>,
    /// Node ids found on more than one instance (e.g. after Ctrl+D in Studio).
    #[serde(default)]
    pub duplicates: Vec<String>,
    #[serde(default)]
    pub max_batch_ops: Option<usize>,
    /// What this plugin can do beyond batches, e.g. `animation`.
    #[serde(default)]
    pub capabilities: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PairResponse {
    pub token: String,
    pub session_id: SessionId,
    pub protocol_version: u32,
    pub project_id: ProjectId,
    pub project_name: String,
    pub max_batch_ops: usize,
    pub poll_interval_ms: u64,
}

/// Plugin -> Creativity: Studio changed managed instances (undo/redo or a
/// manual edit). Creativity marks divergence; it never auto-resends.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StudioReport {
    pub reason: String,
    pub revision: Revision,
    pub snapshot: Vec<SnapNode>,
    #[serde(default)]
    pub duplicates: Vec<String>,
    #[serde(default)]
    pub play_mode: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PollResponse {
    Idle {
        poll_interval_ms: u64,
    },
    Batch {
        batch: Batch,
    },
    /// Creativity asks for a fresh snapshot (after a stale base, for instance).
    SnapshotRequest,
    /// Uploaded models whose mesh ids Creativity needs to know.
    ResolveModels { asset_ids: Vec<u64> },
    Animation { job: AnimationJob },
    /// An image for Studio to publish with the user's own session.
    UploadImage { image: ImageJob },
}

/// Pixels of an image Studio publishes (`AssetService:CreateAssetAsync`).
/// The PNG cannot be decoded in Luau, so it travels as RGBA in base64.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ImageJob {
    /// SHA-256 of the file: how Creativity knows the image again.
    pub hash: String,
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: String,
}

/// What Studio says after trying to publish an [`ImageJob`].
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImageReport {
    pub hash: String,
    #[serde(default)]
    pub asset_id: u64,
    #[serde(default)]
    pub error: Option<String>,
}

/// A mesh found in Studio under the name Creativity gave it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MeshReport {
    pub name: String,
    pub mesh_id: String,
}

impl MeshReport {
    /// Name and numeric id, if both are what Creativity asks for.
    pub fn checked(&self) -> Option<(String, u64)> {
        let hex = self.name.strip_prefix("cr_")?;
        let ok = hex.len() == 16 && hex.bytes().all(|b| b.is_ascii_hexdigit());
        let id: u64 = self.mesh_id.strip_prefix("rbxassetid://")?.parse().ok()?;
        (ok && id > 0).then(|| (self.name.to_lowercase(), id))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MeshesRequest {
    pub meshes: Vec<MeshReport>,
    /// A model that could not be read.
    #[serde(default)]
    pub failed: Option<u64>,
}

// ---- animation (plan §12.7) -------------------------------------------------

/// A joint as both sides know it: by names and rest offsets.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct JointSpec {
    pub name: String,
    pub part0: String,
    pub part1: String,
    pub c0: CFrame,
    pub c1: CFrame,
    /// `part1` is a Bone, not a part.
    #[serde(default)]
    pub bone: bool,
}

/// What a rig in Studio must be to show a clip.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigSpec {
    pub model: String,
    pub root: String,
    pub fingerprint: String,
    /// Parents first.
    pub joints: Vec<JointSpec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SequencePose {
    pub part: String,
    pub cframe: CFrame,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub constant: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SequenceMarker {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SequenceFrame {
    /// Seconds.
    pub time: f64,
    pub poses: Vec<SequencePose>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<SequenceMarker>,
}

/// Data of a `KeyframeSequence`. Values only: the plugin builds the instances.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sequence {
    pub clip: DocumentId,
    pub revision: Revision,
    pub name: String,
    pub length: f64,
    pub looped: bool,
    pub priority: String,
    /// Published animation, for the managed link only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub published: Option<u64>,
    pub frames: Vec<SequenceFrame>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
#[allow(clippy::large_enum_variant)]
pub enum AnimationOp {
    /// Show a pose on a clone of the rig. Only the last one matters.
    Pose { transforms: BTreeMap<String, CFrame> },
    /// Evaluate the sequence with Studio's Animator, on a clone.
    Compare { sequence: Sequence, times: Vec<f64> },
    /// Create or replace the editable sequence.
    Install { sequence: Sequence },
    /// Remove the clone.
    Clear,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationJob {
    pub id: u64,
    pub rig: RigSpec,
    #[serde(flatten)]
    pub op: AnimationOp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AnimationSample {
    pub time: f64,
    /// Joint transform by the name of its Part1.
    pub transforms: BTreeMap<String, CFrame>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AnimationResult {
    pub id: u64,
    pub ok: bool,
    #[serde(default)]
    pub message: String,
    #[serde(default)]
    pub samples: Vec<AnimationSample>,
    #[serde(default)]
    pub length: f64,
    #[serde(default)]
    pub looped: bool,
    #[serde(default)]
    pub priority: String,
    /// Markers that fired while the clip played once.
    #[serde(default)]
    pub markers: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigPart {
    pub name: String,
    pub size: Vector3,
    pub cframe: CFrame,
    pub color: Color3,
    #[serde(default)]
    pub transparency: f64,
    #[serde(default)]
    pub shape: Option<String>,
    /// Shown as a block: its mesh stays in Studio.
    #[serde(default)]
    pub mesh: bool,
}

/// A rig selected in Studio.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RigReport {
    pub model: String,
    pub parts: Vec<RigPart>,
    pub joints: Vec<JointSpec>,
}
