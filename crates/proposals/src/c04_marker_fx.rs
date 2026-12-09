//! C04: bind particle bursts to clip markers of the native animator.
use crate::{ProposalError, Result};
use creativity_animation::Clip;
use creativity_particles::{Emitter, EmitterShape};
use creativity_scene::rig::RigDocument;
use serde::{Deserialize, Serialize};

pub const MARKER_FX_VERSION: u32 = 1;

/// Sockets a rig offers: bones (joint/part names) and named attachments on a bone.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct RigSockets {
    pub fingerprint: String,
    pub bones: Vec<String>,
    /// (attachment, bone)
    pub attachments: Vec<(String, String)>,
}

impl RigSockets {
    /// Collect joint names and moved-part names (`part_name` resolves Part1 ids).
    pub fn from_rig(rig: &RigDocument, part_name: impl Fn(&creativity_core::NodeId) -> Option<String>) -> Self {
        let mut bones = Vec::new();
        for j in &rig.joints {
            for n in [Some(j.name.clone()), part_name(&j.part1)].into_iter().flatten() {
                if !n.is_empty() && !bones.contains(&n) { bones.push(n); }
            }
        }
        Self { fingerprint: rig.fingerprint.clone(), bones, attachments: Vec::new() }
    }
    pub fn with_attachment(mut self, name: &str, bone: &str) -> Self {
        self.attachments.push((name.into(), bone.into()));
        self
    }
    /// Returns (bone, attachment) for a socket name.
    pub fn resolve(&self, socket: &str) -> Option<(String, String)> {
        if let Some((a, b)) = self.attachments.iter().find(|(a, _)| a == socket) {
            return Some((b.clone(), a.clone()));
        }
        self.bones.iter().find(|b| *b == socket).map(|b| (b.clone(), format!("{b}FX")))
    }
}

/// What the creator asks for.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BurstRequest {
    pub marker: String,
    pub socket: String,
    pub emitter_name: String,
    pub count: u32,
    pub emitter: Emitter,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BurstParams {
    pub speed: f32,
    pub spread: f32,
    pub life: f32,
    pub size: f32,
    pub color: [f32; 4],
    pub seed: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerBinding {
    pub marker: String,
    pub frame: f64,
    pub time: f64,
    pub emitter: String,
    pub socket: String,
    pub bone: String,
    pub attachment: String,
    pub count: u32,
    pub params: BurstParams,
    /// Point emitter direction (local), used for EmissionDirection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub direction: Option<[f32; 3]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MarkerFxManifest {
    pub version: u32,
    pub clip: String,
    pub rig_fingerprint: String,
    pub fps: f64,
    pub bindings: Vec<MarkerBinding>,
    /// Spanish notes on what does not travel to Roblox.
    pub not_carried: Vec<String>,
}

impl MarkerFxManifest {
    pub fn new(clip: &Clip, rig: &RigSockets) -> Self {
        Self { version: MARKER_FX_VERSION, clip: clip.name.clone(), rig_fingerprint: rig.fingerprint.clone(), fps: clip.fps, bindings: Vec::new(), not_carried: Vec::new() }
    }

    /// Validate and place one burst on a marker of the clip.
    pub fn place(&mut self, clip: &Clip, rig: &RigSockets, req: &BurstRequest) -> Result<&MarkerBinding> {
        if clip.name != self.clip { return Err(ProposalError::Invalid(format!("el clip «{}» no es el del manifiesto", clip.name))); }
        if !clip.fingerprint.is_empty() && !rig.fingerprint.is_empty() && clip.fingerprint != rig.fingerprint {
            return Err(ProposalError::Invalid("el rig no coincide con el del clip".into()));
        }
        let m = clip.markers.iter().find(|m| m.name == req.marker)
            .ok_or_else(|| ProposalError::NotFound(format!("marca «{}» en el clip «{}»", req.marker, clip.name)))?;
        let (bone, attachment) = rig.resolve(&req.socket)
            .ok_or_else(|| ProposalError::NotFound(format!("socket o hueso «{}» en el rig", req.socket)))?;
        if req.count == 0 { return Err(ProposalError::Invalid("la ráfaga debe emitir al menos una partícula".into())); }
        if req.emitter_name.trim().is_empty() { return Err(ProposalError::Invalid("el emisor necesita nombre".into())); }
        if self.bindings.iter().any(|b| b.marker == req.marker && b.emitter == req.emitter_name) {
            return Err(ProposalError::Invalid(format!("«{}» ya está en la marca «{}»", req.emitter_name, req.marker)));
        }
        let e = &req.emitter;
        let fps = if clip.fps > 0.0 { clip.fps } else { 30.0 };
        let mut notes = Vec::new();
        match &e.shape {
            EmitterShape::Point { .. } => notes.push(format!("«{}»: la posición y dirección del punto se sustituyen por el Attachment «{attachment}»", req.emitter_name)),
            _ => notes.push(format!("«{}»: la forma de superficie o máscara no viaja; Roblox emite desde el Attachment", req.emitter_name)),
        }
        if e.seed != 0 { notes.push(format!("«{}»: la semilla no viaja; Roblox no es determinista", req.emitter_name)); }
        if e.spread > 0.0 { notes.push(format!("«{}»: la dispersión se aproxima con SpreadAngle", req.emitter_name)); }
        if !m.value.is_empty() { notes.push(format!("marca «{}»: su valor se pasa al controlador pero no se usa", m.name)); }
        for n in notes { if !self.not_carried.contains(&n) { self.not_carried.push(n); } }
        self.bindings.push(MarkerBinding {
            marker: m.name.clone(), frame: m.frame, time: m.frame / fps,
            emitter: req.emitter_name.clone(), socket: req.socket.clone(), bone, attachment, count: req.count,
            params: BurstParams { speed: e.speed, spread: e.spread, life: e.life, size: e.size, color: e.color, seed: e.seed },
            direction: match &e.shape { EmitterShape::Point { direction, .. } => Some([direction.x, direction.y, direction.z]), _ => None },
        });
        Ok(self.bindings.last().unwrap())
    }

    pub fn to_json(&self) -> String { serde_json::to_string_pretty(self).unwrap_or_default() }
    pub fn from_json(s: &str) -> Result<Self> {
        let m: Self = serde_json::from_str(s).map_err(|e| ProposalError::Invalid(e.to_string()))?;
        if m.version > MARKER_FX_VERSION { return Err(ProposalError::Invalid(format!("versión {} no admitida", m.version))); }
        Ok(m)
    }

    /// Fixed report of things that never travel, plus per-binding notes.
    pub fn report(&self) -> Vec<String> {
        let mut r = vec![
            "La simulación propia (fuerzas, colisiones, caché) no viaja: Roblox usa su ParticleEmitter.".to_string(),
            "El tiempo de la marca lo decide la reproducción en Roblox; el manifiesto guarda el tiempo solo como referencia.".to_string(),
            "La velocidad y la vida se traducen a rangos fijos (NumberRange) sin variación por partícula.".to_string(),
        ];
        r.extend(self.not_carried.iter().cloned());
        r
    }

    /// Readable Luau controller: one connection per marker, checks and Disconnect.
    pub fn luau(&self) -> String { self.luau_with(&LuauOptions::default()) }

    /// Luau controller with options. With `create_missing`, the Attachment and
    /// ParticleEmitter are created (once) with translated properties.
    pub fn luau_with(&self, opts: &LuauOptions) -> String {
        if opts.create_missing { return self.luau_creating(); }
        let mut s = String::new();
        s.push_str(&format!("-- Generated by Creativity (C04). Clip: {}\n", lua_str(&self.clip)));
        s.push_str("-- Usage: local stop = Controller.bind(track, character); stop() to disconnect.\n");
        s.push_str("local Controller = {}\n\n");
        s.push_str("local function findEmitter(character, bone, attachment, emitter)\n");
        s.push_str("\tlocal part = character:FindFirstChild(bone, true)\n");
        s.push_str("\tif not part then warn(\"Creativity: missing bone \" .. bone) return nil end\n");
        s.push_str("\tlocal att = part:FindFirstChild(attachment)\n");
        s.push_str("\tif not (att and att:IsA(\"Attachment\")) then warn(\"Creativity: missing Attachment \" .. attachment) return nil end\n");
        s.push_str("\tlocal fx = att:FindFirstChild(emitter)\n");
        s.push_str("\tif not (fx and fx:IsA(\"ParticleEmitter\")) then warn(\"Creativity: missing ParticleEmitter \" .. emitter) return nil end\n");
        s.push_str("\treturn fx\nend\n\n");
        s.push_str("local BINDINGS = {\n");
        for b in &self.bindings {
            s.push_str(&format!("\t{{ marker = {}, bone = {}, attachment = {}, emitter = {}, count = {} }},\n",
                lua_str(&b.marker), lua_str(&b.bone), lua_str(&b.attachment), lua_str(&b.emitter), b.count));
        }
        s.push_str("}\n\n");
        s.push_str("function Controller.bind(track, character)\n");
        s.push_str("\tassert(typeof(track) == \"Instance\" and track:IsA(\"AnimationTrack\"), \"Creativity: expected an AnimationTrack\")\n");
        s.push_str("\tassert(typeof(character) == \"Instance\", \"Creativity: expected a character\")\n");
        s.push_str("\tlocal connections = {}\n");
        // Group bindings per marker so each marker gets a single connection.
        let mut markers: Vec<&str> = Vec::new();
        for b in &self.bindings { if !markers.contains(&b.marker.as_str()) { markers.push(&b.marker); } }
        for m in markers {
            s.push_str(&format!("\ttable.insert(connections, track:GetMarkerReachedSignal({}):Connect(function()\n", lua_str(m)));
            s.push_str("\t\tfor _, b in BINDINGS do\n");
            s.push_str(&format!("\t\t\tif b.marker == {} then\n", lua_str(m)));
            s.push_str("\t\t\t\tlocal fx = findEmitter(character, b.bone, b.attachment, b.emitter)\n");
            s.push_str("\t\t\t\tif fx then fx:Emit(b.count) end\n");
            s.push_str("\t\t\tend\n\t\tend\n\tend))\n");
        }
        s.push_str("\tlocal function stop()\n\t\tfor _, c in connections do c:Disconnect() end\n\t\ttable.clear(connections)\n\tend\n");
        s.push_str("\ttable.insert(connections, track.Stopped:Connect(stop))\n");
        s.push_str("\treturn stop\nend\n\nreturn Controller\n");
        s
    }
}

/// Quote a string as a Luau literal with escapes.
pub fn lua_str(v: &str) -> String {
    let mut o = String::from("\"");
    for c in v.chars() {
        match c {
            '\\' => o.push_str("\\\\"),
            '"' => o.push_str("\\\""),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            '\0' => o.push_str("\\0"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\{}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Options for [`MarkerFxManifest::luau_with`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct LuauOptions {
    /// Create the Attachment under the bone and the ParticleEmitter if missing.
    pub create_missing: bool,
}

/// ParticleEmitter properties translated from a Creativity emitter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ParticleProps {
    pub rate: f32,
    pub lifetime: (f32, f32),
    pub speed: (f32, f32),
    /// Degrees (x, y).
    pub spread_angle: (f32, f32),
    /// NumberSequence keypoints (time, value).
    pub size: Vec<(f32, f32)>,
    /// ColorSequence keypoints (time, rgb 0..1).
    pub color: Vec<(f32, [f32; 3])>,
    /// NumberSequence keypoints (time, value).
    pub transparency: Vec<(f32, f32)>,
    pub light_emission: f32,
    pub texture: Option<String>,
    /// Enum.NormalId item name.
    pub emission_direction: String,
    /// Spanish notes on what was approximated.
    pub approximations: Vec<String>,
}

fn fin(v: f32, d: f32) -> f32 { if v.is_finite() { v } else { d } }

fn normal_id(d: Option<[f32; 3]>) -> &'static str {
    let Some([x, y, z]) = d else { return "Top" };
    let (ax, ay, az) = (fin(x, 0.0).abs(), fin(y, 0.0).abs(), fin(z, 0.0).abs());
    if ax == 0.0 && ay == 0.0 && az == 0.0 { return "Top"; }
    if ay >= ax && ay >= az { if y >= 0.0 { "Top" } else { "Bottom" } }
    else if ax >= az { if x >= 0.0 { "Right" } else { "Left" } }
    else if z >= 0.0 { "Back" } else { "Front" }
}

impl ParticleProps {
    /// Translate stored burst params (and optional point direction).
    pub fn from_params(p: &BurstParams, direction: Option<[f32; 3]>, texture: Option<&str>) -> Self {
        let mut ap = Vec::new();
        let life = fin(p.life, 1.0).max(0.0);
        let speed = fin(p.speed, 0.0);
        let spread = fin(p.spread, 0.0).clamp(0.0, 1.0);
        let size = fin(p.size, 0.1).max(0.0);
        let c = p.color.map(|v| fin(v, 1.0).max(0.0));
        let peak = c[0].max(c[1]).max(c[2]);
        let light = (peak - 1.0).clamp(0.0, 1.0);
        let rgb = [c[0].min(1.0), c[1].min(1.0), c[2].min(1.0)];
        let alpha = c[3].clamp(0.0, 1.0);
        ap.push("Rate = 0: solo emite por ráfagas (Emit)".to_string());
        ap.push("Lifetime y Speed son rangos fijos sin variación por partícula".to_string());
        if spread > 0.0 { ap.push(format!("dispersión {spread:.2} → SpreadAngle {:.0}° (lineal 0..180)", spread * 180.0)); }
        if speed < 0.0 { ap.push("velocidad negativa: se usa su valor absoluto y la dirección no se invierte".to_string()); }
        if light > 0.0 { ap.push(format!("color por encima de 1 → LightEmission {light:.2} con color recortado")); }
        if alpha < 1.0 { ap.push(format!("alfa {alpha:.2} → Transparency {:.2}", 1.0 - alpha)); }
        if direction.is_some_and(|d| d.iter().filter(|v| **v != 0.0).count() > 1) {
            ap.push(format!("dirección redondeada al eje dominante: EmissionDirection {}", normal_id(direction)));
        }
        if direction.is_none() { ap.push("sin dirección de punto: EmissionDirection Top".to_string()); }
        if texture.is_none() { ap.push("sin textura: se usa la de Roblox por defecto".to_string()); }
        let sp = speed.abs();
        Self {
            rate: 0.0,
            lifetime: (life, life),
            speed: (sp, sp),
            spread_angle: (spread * 180.0, spread * 180.0),
            size: vec![(0.0, size), (1.0, size)],
            color: vec![(0.0, rgb), (1.0, rgb)],
            transparency: vec![(0.0, 1.0 - alpha), (1.0, 1.0 - alpha)],
            light_emission: light,
            texture: texture.map(str::to_string),
            emission_direction: normal_id(direction).to_string(),
            approximations: ap,
        }
    }

    /// Translate a `creativity_particles::Emitter`.
    pub fn from_emitter(e: &Emitter, texture: Option<&str>) -> Self {
        let p = BurstParams { speed: e.speed, spread: e.spread, life: e.life, size: e.size, color: e.color, seed: e.seed };
        let dir = match &e.shape { EmitterShape::Point { direction, .. } => Some([direction.x, direction.y, direction.z]), _ => None };
        let mut r = Self::from_params(&p, dir, texture);
        if !matches!(e.shape, EmitterShape::Point { .. }) { r.approximations.push("forma de superficie o máscara: emite desde el Attachment".into()); }
        if e.seed != 0 { r.approximations.push("la semilla no viaja".into()); }
        r
    }

    pub fn from_binding(b: &MarkerBinding) -> Self { Self::from_params(&b.params, b.direction, None) }

    /// Luau table constructor setting the properties on `fx`.
    pub fn luau_assignments(&self, var: &str) -> String {
        let mut s = String::new();
        let mut set = |k: &str, v: String| s.push_str(&format!("{var}.{k} = {v}\n"));
        set("Rate", lnum(self.rate));
        set("Lifetime", format!("NumberRange.new({}, {})", lnum(self.lifetime.0), lnum(self.lifetime.1)));
        set("Speed", format!("NumberRange.new({}, {})", lnum(self.speed.0), lnum(self.speed.1)));
        set("SpreadAngle", format!("Vector2.new({}, {})", lnum(self.spread_angle.0), lnum(self.spread_angle.1)));
        set("Size", lua_numseq(&self.size));
        set("Transparency", lua_numseq(&self.transparency));
        let kps: Vec<String> = self.color.iter().map(|(t, c)| format!("ColorSequenceKeypoint.new({}, Color3.new({}, {}, {}))", lnum(*t), lnum(c[0]), lnum(c[1]), lnum(c[2]))).collect();
        set("Color", format!("ColorSequence.new({{{}}})", kps.join(", ")));
        set("LightEmission", lnum(self.light_emission));
        set("EmissionDirection", format!("Enum.NormalId.{}", self.emission_direction));
        if let Some(t) = &self.texture { set("Texture", lua_str(t)); }
        s
    }
}

fn lnum(v: f32) -> String {
    let v = fin(v, 0.0);
    let r = (v as f64 * 10000.0).round() / 10000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

fn lua_numseq(k: &[(f32, f32)]) -> String {
    let kps: Vec<String> = k.iter().map(|(t, v)| format!("NumberSequenceKeypoint.new({}, {})", lnum(*t), lnum(*v))).collect();
    format!("NumberSequence.new({{{}}})", kps.join(", "))
}

fn xml_esc(v: &str) -> String {
    let mut o = String::new();
    for c in v.chars() {
        match c {
            '&' => o.push_str("&amp;"), '<' => o.push_str("&lt;"), '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"), '\'' => o.push_str("&apos;"),
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => {}
            c => o.push(c),
        }
    }
    o
}

const NORMAL_IDS: [&str; 6] = ["Right", "Top", "Back", "Left", "Bottom", "Front"];

impl MarkerFxManifest {
    /// Emitters to ensure: unique (bone, attachment, emitter) with their props (first binding wins).
    pub fn emitter_specs(&self) -> Vec<(String, String, String, ParticleProps)> {
        let mut out: Vec<(String, String, String, ParticleProps)> = Vec::new();
        for b in &self.bindings {
            if !out.iter().any(|(bo, a, e, _)| *bo == b.bone && *a == b.attachment && *e == b.emitter) {
                out.push((b.bone.clone(), b.attachment.clone(), b.emitter.clone(), ParticleProps::from_binding(b)));
            }
        }
        out
    }

    fn luau_creating(&self) -> String {
        let mut s = String::new();
        s.push_str(&format!("-- Generated by Creativity (C04). Clip: {}\n", lua_str(&self.clip)));
        s.push_str("-- Usage: local stop = Controller.bind(track, character); stop() to disconnect.\n");
        s.push_str("-- Missing Attachments and ParticleEmitters are created once (never duplicated).\n");
        s.push_str("local Controller = {}\n\n");
        s.push_str("local SETUP = {}\n");
        for (i, (_, _, _, p)) in self.emitter_specs().iter().enumerate() {
            s.push_str(&format!("SETUP[{}] = function(fx)\n", i + 1));
            for line in p.luau_assignments("fx").lines() { s.push_str(&format!("\t{line}\n")); }
            s.push_str("end\n");
        }
        s.push_str("\nlocal SPECS = {\n");
        for (i, (bo, a, e, _)) in self.emitter_specs().iter().enumerate() {
            s.push_str(&format!("\t{{ bone = {}, attachment = {}, emitter = {}, setup = {} }},\n", lua_str(bo), lua_str(a), lua_str(e), i + 1));
        }
        s.push_str("}\n\n");
        s.push_str("local function ensureEmitter(character, bone, attachment, emitter)\n");
        s.push_str("\tlocal part = character:FindFirstChild(bone, true)\n");
        s.push_str("\tif not part then warn(\"Creativity: missing bone \" .. bone) return nil end\n");
        s.push_str("\tlocal att = part:FindFirstChild(attachment)\n");
        s.push_str("\tif att and not att:IsA(\"Attachment\") then warn(\"Creativity: \" .. attachment .. \" is not an Attachment\") return nil end\n");
        s.push_str("\tif not att then\n\t\tatt = Instance.new(\"Attachment\")\n\t\tatt.Name = attachment\n\t\tatt.Parent = part\n\tend\n");
        s.push_str("\tlocal fx = att:FindFirstChild(emitter)\n");
        s.push_str("\tif fx and not fx:IsA(\"ParticleEmitter\") then warn(\"Creativity: \" .. emitter .. \" is not a ParticleEmitter\") return nil end\n");
        s.push_str("\tif not fx then\n\t\tfx = Instance.new(\"ParticleEmitter\")\n\t\tfx.Name = emitter\n");
        s.push_str("\t\tfor _, spec in SPECS do\n\t\t\tif spec.bone == bone and spec.attachment == attachment and spec.emitter == emitter then SETUP[spec.setup](fx) break end\n\t\tend\n");
        s.push_str("\t\tfx.Enabled = true\n\t\tfx.Parent = att\n\tend\n");
        s.push_str("\treturn fx\nend\n\n");
        s.push_str("local BINDINGS = {\n");
        for b in &self.bindings {
            s.push_str(&format!("\t{{ marker = {}, bone = {}, attachment = {}, emitter = {}, count = {} }},\n",
                lua_str(&b.marker), lua_str(&b.bone), lua_str(&b.attachment), lua_str(&b.emitter), b.count));
        }
        s.push_str("}\n\n");
        s.push_str("function Controller.bind(track, character)\n");
        s.push_str("\tassert(typeof(track) == \"Instance\" and track:IsA(\"AnimationTrack\"), \"Creativity: expected an AnimationTrack\")\n");
        s.push_str("\tassert(typeof(character) == \"Instance\", \"Creativity: expected a character\")\n");
        s.push_str("\tfor _, spec in SPECS do ensureEmitter(character, spec.bone, spec.attachment, spec.emitter) end\n");
        s.push_str("\tlocal connections = {}\n");
        let mut markers: Vec<&str> = Vec::new();
        for b in &self.bindings { if !markers.contains(&b.marker.as_str()) { markers.push(&b.marker); } }
        for m in markers {
            s.push_str(&format!("\ttable.insert(connections, track:GetMarkerReachedSignal({}):Connect(function()\n", lua_str(m)));
            s.push_str("\t\tfor _, b in BINDINGS do\n");
            s.push_str(&format!("\t\t\tif b.marker == {} then\n", lua_str(m)));
            s.push_str("\t\t\t\tlocal fx = ensureEmitter(character, b.bone, b.attachment, b.emitter)\n");
            s.push_str("\t\t\t\tif fx then fx:Emit(b.count) end\n");
            s.push_str("\t\t\tend\n\t\tend\n\tend))\n");
        }
        s.push_str("\tlocal function stop()\n\t\tfor _, c in connections do c:Disconnect() end\n\t\ttable.clear(connections)\n\tend\n");
        s.push_str("\ttable.insert(connections, track.Stopped:Connect(stop))\n");
        s.push_str("\treturn stop\nend\n\nreturn Controller\n");
        s
    }

    /// `.rbxmx` model: Model > Folder per bone > Attachment > ParticleEmitter.
    /// Drag each bone folder's Attachment onto the matching part in Studio.
    pub fn rbxmx(&self) -> String {
        let mut s = String::from("<roblox xmlns:xmime=\"http://www.w3.org/2005/05/xmlmime\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"http://www.roblox.com/roblox.xsd\" version=\"4\">\n");
        let mut n = 0u32;
        let mut r = || { n += 1; format!("RBXC04{n:08}") };
        let name = |v: &str| format!("<string name=\"Name\">{}</string>", xml_esc(v));
        s.push_str(&format!("<Item class=\"Model\" referent=\"{}\"><Properties>{}</Properties>\n", r(), name(&format!("{} FX", self.clip))));
        let specs = self.emitter_specs();
        let mut bones: Vec<&str> = Vec::new();
        for (b, ..) in &specs { if !bones.contains(&b.as_str()) { bones.push(b); } }
        for bone in bones {
            s.push_str(&format!("<Item class=\"Folder\" referent=\"{}\"><Properties>{}</Properties>\n", r(), name(bone)));
            let mut atts: Vec<&str> = Vec::new();
            for (b, a, ..) in &specs { if b == bone && !atts.contains(&a.as_str()) { atts.push(a); } }
            for att in atts {
                s.push_str(&format!("<Item class=\"Attachment\" referent=\"{}\"><Properties>{}</Properties>\n", r(), name(att)));
                for (_, _, e, p) in specs.iter().filter(|(b, a, ..)| b == bone && a == att) {
                    s.push_str(&format!("<Item class=\"ParticleEmitter\" referent=\"{}\"><Properties>{}", r(), name(e)));
                    s.push_str(&format!("<float name=\"Rate\">{}</float>", lnum(p.rate)));
                    s.push_str(&format!("<NumberRange name=\"Lifetime\">{} {} </NumberRange>", lnum(p.lifetime.0), lnum(p.lifetime.1)));
                    s.push_str(&format!("<NumberRange name=\"Speed\">{} {} </NumberRange>", lnum(p.speed.0), lnum(p.speed.1)));
                    s.push_str(&format!("<Vector2 name=\"SpreadAngle\"><X>{}</X><Y>{}</Y></Vector2>", lnum(p.spread_angle.0), lnum(p.spread_angle.1)));
                    let ns = |k: &[(f32, f32)]| k.iter().map(|(t, v)| format!("{} {} 0 ", lnum(*t), lnum(*v))).collect::<String>();
                    s.push_str(&format!("<NumberSequence name=\"Size\">{}</NumberSequence>", ns(&p.size)));
                    s.push_str(&format!("<NumberSequence name=\"Transparency\">{}</NumberSequence>", ns(&p.transparency)));
                    let cs: String = p.color.iter().map(|(t, c)| format!("{} {} {} {} 0 ", lnum(*t), lnum(c[0]), lnum(c[1]), lnum(c[2]))).collect();
                    s.push_str(&format!("<ColorSequence name=\"Color\">{cs}</ColorSequence>"));
                    s.push_str(&format!("<float name=\"LightEmission\">{}</float>", lnum(p.light_emission)));
                    let ni = NORMAL_IDS.iter().position(|x| *x == p.emission_direction).unwrap_or(1);
                    s.push_str(&format!("<token name=\"EmissionDirection\">{ni}</token>"));
                    if let Some(t) = &p.texture { s.push_str(&format!("<Content name=\"Texture\"><url>{}</url></Content>", xml_esc(t))); }
                    s.push_str("</Properties></Item>\n");
                }
                s.push_str("</Item>\n");
            }
            s.push_str("</Item>\n");
        }
        s.push_str("</Item>\n</roblox>\n");
        s
    }

    /// Place a burst, replacing a previous one with the same marker and emitter.
    pub fn upsert(&mut self, clip: &Clip, rig: &RigSockets, req: &BurstRequest) -> Result<&MarkerBinding> {
        let old = self.bindings.iter().position(|b| b.marker == req.marker && b.emitter == req.emitter_name);
        let saved = old.map(|i| self.bindings.remove(i));
        match self.place(clip, rig, req) {
            Ok(_) => {
                if let Some(i) = old { let b = self.bindings.pop().unwrap(); self.bindings.insert(i, b); return Ok(&self.bindings[i]); }
                Ok(self.bindings.last().unwrap())
            }
            Err(e) => { if let (Some(i), Some(b)) = (old, saved) { self.bindings.insert(i, b); } Err(e) }
        }
    }

    /// Merge a new burst into an existing manifest JSON (or start a new one).
    /// Fails if the existing manifest is for another clip or rig.
    pub fn merge_burst(existing: Option<&str>, clip: &Clip, rig: &RigSockets, req: &BurstRequest) -> Result<Self> {
        let mut m = match existing.filter(|s| !s.trim().is_empty()) {
            Some(j) => {
                let m = Self::from_json(j)?;
                if m.clip != clip.name { return Err(ProposalError::Invalid(format!("el manifiesto es del clip «{}», no de «{}»", m.clip, clip.name))); }
                if !m.rig_fingerprint.is_empty() && !rig.fingerprint.is_empty() && m.rig_fingerprint != rig.fingerprint {
                    return Err(ProposalError::Invalid("el manifiesto es de otro rig".into()));
                }
                m
            }
            None => Self::new(clip, rig),
        };
        m.upsert(clip, rig, req)?;
        Ok(m)
    }
}
