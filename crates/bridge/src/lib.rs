//! Loopback HTTP bridge (plan §12.1–12.3).
//!
//! Creativity listens only on 127.0.0.1. The Studio plugin initiates every
//! request (HttpService): it pairs with a short-lived code, then polls for
//! batches and posts ACKs and Studio reports. Rust never touches the
//! DataModel directly.

use creativity_core::{ProjectId, SessionId};
use creativity_document::{write_atomic, Document};
use creativity_sync::protocol::*;
use creativity_sync::{Key, Plan, Policy, Resolution, SessionSync, Snapshot, Status, SyncState};
use rand::Rng;
use serde::Serialize;
use std::collections::{BTreeMap, VecDeque};
use std::io::Read;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// 34872 is Rojo's default; Creativity uses its own port so both can run.
pub const DEFAULT_PORT: u16 = 34880;
const POLL_MS: u64 = 300;
const MAX_BODY: usize = 8 * 1024 * 1024;
const MAX_BAD_CODES: u32 = 5;
const DISCONNECTED_AFTER: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct BridgeConfig {
    pub port: u16,
    pub project_id: ProjectId,
    pub project_name: String,
    /// Where per-place sync state and the batch journal are written.
    pub journal_dir: Option<PathBuf>,
}

struct SessionEntry {
    token: String,
    studio_session_id: String,
    place_name: String,
    place_id: u64,
    last_seen: Instant,
    sync: SessionSync,
    /// Uploaded models whose meshes this session is asked to read, once.
    models: Vec<u64>,
    capabilities: Vec<String>,
    /// Animation jobs, oldest first. Each is served until its result comes.
    jobs: VecDeque<AnimationJob>,
    /// Images this session is asked to publish, each served once.
    images: VecDeque<ImageJob>,
}

impl SessionEntry {
    fn place_key(&self) -> String {
        place_key(self.place_id, &self.place_name)
    }
}

fn place_key(place_id: u64, place_name: &str) -> String {
    if place_id > 0 {
        format!("place-{place_id}")
    } else {
        let clean: String = place_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .take(48)
            .collect();
        format!("local-{clean}")
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct SessionInfo {
    pub session_id: SessionId,
    pub place_name: String,
    pub place_id: u64,
    pub connected: bool,
    pub is_target: bool,
    pub status: Status,
    pub revision: u64,
    pub duplicates: Vec<String>,
}

struct State {
    cfg: BridgeConfig,
    pairing_code: String,
    bad_codes: u32,
    sessions: BTreeMap<SessionId, SessionEntry>,
    target: Option<SessionId>,
    log: VecDeque<String>,
    /// Meshes reported by Studio that the app has not taken yet.
    meshes: Vec<(String, u64)>,
    failed_models: Vec<u64>,
    next_job: u64,
    results: Vec<AnimationResult>,
    rigs: Vec<RigReport>,
    /// What Studio said about images it was asked to publish.
    images: Vec<ImageReport>,
}

impl State {
    fn event(&mut self, msg: impl Into<String>) {
        let t = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let line = format!("[{t}] {}", msg.into());
        if let Some(dir) = &self.cfg.journal_dir {
            use std::io::Write;
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("sync.log"))
            {
                let _ = writeln!(f, "{line}");
            }
        }
        self.log.push_back(line);
        while self.log.len() > 200 {
            self.log.pop_front();
        }
    }

    fn persisted(&self, key: &str) -> Option<SyncState> {
        let dir = self.cfg.journal_dir.as_ref()?;
        let bytes = std::fs::read(dir.join(format!("sync-{key}.json"))).ok()?;
        serde_json::from_slice(&bytes).ok()
    }

    fn persist(&self, sid: &SessionId) {
        let (Some(dir), Some(e)) = (&self.cfg.journal_dir, self.sessions.get(sid)) else {
            return;
        };
        if let Ok(bytes) = serde_json::to_vec_pretty(e.sync.state()) {
            let _ = write_atomic(&dir.join(format!("sync-{}.json", e.place_key())), &bytes);
        }
    }
}

fn new_code() -> String {
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
}

fn new_token() -> String {
    let mut b = [0u8; 24];
    rand::thread_rng().fill(&mut b);
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Handle owned by the desktop app or the CLI.
#[derive(Clone)]
pub struct Bridge {
    state: Arc<Mutex<State>>,
    pub port: u16,
    _listener: Arc<Listener>,
}

/// Stops the server thread and frees the port with the last [`Bridge`] handle.
struct Listener {
    server: Arc<tiny_http::Server>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.server.unblock();
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A listener that was just dropped needs a moment to release the port.
fn listen(port: u16) -> Result<tiny_http::Server, String> {
    let mut tries = 0;
    loop {
        match tiny_http::Server::http(("127.0.0.1", port)) {
            Ok(s) => return Ok(s),
            Err(_) if tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => return Err(format!("no se pudo escuchar en 127.0.0.1:{port}: {e}")),
        }
    }
}

impl Bridge {
    /// Bind to 127.0.0.1 and serve on a background thread.
    pub fn start(cfg: BridgeConfig) -> Result<Self, String> {
        let server = Arc::new(listen(cfg.port)?);
        let port = server
            .server_addr()
            .to_ip()
            .map(|a| a.port())
            .unwrap_or(cfg.port);
        if let Some(d) = &cfg.journal_dir {
            let _ = std::fs::create_dir_all(d);
        }
        let state = Arc::new(Mutex::new(State {
            cfg,
            pairing_code: new_code(),
            bad_codes: 0,
            sessions: BTreeMap::new(),
            target: None,
            log: VecDeque::new(),
            meshes: Vec::new(),
            failed_models: Vec::new(),
            next_job: 1,
            results: Vec::new(),
            rigs: Vec::new(),
            images: Vec::new(),
        }));
        let st = state.clone();
        let srv = server.clone();
        let thread = std::thread::Builder::new()
            .name("creativity-bridge".into())
            .spawn(move || {
                for req in srv.incoming_requests() {
                    handle(&st, req);
                }
            })
            .map_err(|e| e.to_string())?;
        let b = Self {
            state,
            port,
            _listener: Arc::new(Listener {
                server,
                thread: Some(thread),
            }),
        };
        b.lock()
            .event(format!("Puente escuchando en 127.0.0.1:{port}"));
        Ok(b)
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn pairing_code(&self) -> String {
        self.lock().pairing_code.clone()
    }
    pub fn regenerate_code(&self) -> String {
        let mut s = self.lock();
        s.pairing_code = new_code();
        s.bad_codes = 0;
        s.pairing_code.clone()
    }

    pub fn sessions(&self) -> Vec<SessionInfo> {
        let s = self.lock();
        s.sessions
            .iter()
            .map(|(id, e)| SessionInfo {
                session_id: id.clone(),
                place_name: e.place_name.clone(),
                place_id: e.place_id,
                connected: e.last_seen.elapsed() < DISCONNECTED_AFTER,
                is_target: s.target.as_ref() == Some(id),
                status: e.sync.status.clone(),
                revision: e.sync.revision(),
                duplicates: e.sync.duplicates.clone(),
            })
            .collect()
    }

    pub fn target(&self) -> Option<SessionId> {
        self.lock().target.clone()
    }

    /// Choose the destination explicitly; batches never go to "the first
    /// session found" (§12.2).
    pub fn set_target(&self, id: Option<SessionId>) {
        let mut s = self.lock();
        if let Some(i) = &id {
            if !s.sessions.contains_key(i) {
                return;
            }
        }
        s.target = id;
    }

    pub fn disconnect(&self, id: &SessionId) {
        let mut s = self.lock();
        if s.sessions.remove(id).is_some() {
            if s.target.as_ref() == Some(id) {
                s.target = None;
            }
            s.event("Sesión desconectada desde Creativity; token revocado");
        }
    }

    pub fn log(&self) -> Vec<String> {
        self.lock().log.iter().cloned().collect()
    }

    /// Preview what "Enviar a Studio" would do for the target session.
    pub fn plan(
        &self,
        doc: &Document,
        policy: Policy,
        res: &BTreeMap<Key, Resolution>,
    ) -> Result<Plan, String> {
        let s = self.lock();
        let t = s
            .target
            .clone()
            .ok_or("no hay una sesión de Studio seleccionada")?;
        Ok(s.sessions[&t].sync.plan(doc, policy, res))
    }

    /// "Enviar a Studio": plan and put the batch in flight for the target.
    pub fn send(
        &self,
        doc: &Document,
        policy: Policy,
        res: &BTreeMap<Key, Resolution>,
    ) -> Result<Plan, String> {
        let mut s = self.lock();
        let t = s
            .target
            .clone()
            .ok_or("no hay una sesión de Studio seleccionada")?;
        let e = s.sessions.get_mut(&t).ok_or("sesión no encontrada")?;
        if e.last_seen.elapsed() > DISCONNECTED_AFTER {
            return Err("Studio no responde; revisa que el plugin siga conectado".into());
        }
        let plan = e.sync.begin(doc, policy, res)?;
        let msg = match &plan.batch {
            Some(b) => format!(
                "Lote {} enviado: {} operaciones (rev {} → {})",
                b.batch_id,
                b.operations.len(),
                b.base_revision,
                b.target_revision
            ),
            None if !plan.conflicts.is_empty() => format!(
                "{} conflictos pendientes; nada enviado",
                plan.conflicts.len()
            ),
            None => "Sin cambios que enviar".into(),
        };
        s.event(msg);
        Ok(plan)
    }

    /// Wait until the target's in-flight batch is acknowledged (CLI/tests).
    pub fn wait_idle(&self, timeout: Duration) -> Option<Status> {
        let start = Instant::now();
        while start.elapsed() < timeout {
            {
                let s = self.lock();
                if let Some(t) = &s.target {
                    if let Some(e) = s.sessions.get(t) {
                        if e.sync.in_flight().is_none() {
                            return Some(e.sync.status.clone());
                        }
                    }
                }
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        None
    }

    /// Ask the target session for the mesh ids inside uploaded models.
    pub fn resolve_models(&self, ids: &[u64]) -> Result<(), String> {
        let mut s = self.lock();
        let t = s
            .target
            .clone()
            .ok_or("no hay una sesión de Studio seleccionada")?;
        let e = s.sessions.get_mut(&t).ok_or("sesión no encontrada")?;
        e.models.extend_from_slice(ids);
        Ok(())
    }

    /// Ask the target session to publish these images with the user's own
    /// Studio session. Needs a plugin that says it can.
    pub fn upload_images(&self, images: Vec<ImageJob>) -> Result<(), String> {
        let mut s = self.lock();
        let t = s.target.clone().ok_or("no hay una sesión de Studio seleccionada")?;
        let e = s.sessions.get_mut(&t).ok_or("sesión no encontrada")?;
        if !e.capabilities.iter().any(|c| c == "images") {
            return Err("el complemento de Studio es antiguo: instala el nuevo para subir imágenes".into());
        }
        for i in images {
            if !e.images.iter().any(|q| q.hash == i.hash) {
                e.images.push_back(i);
            }
        }
        let n = e.images.len();
        s.event(format!("{n} imágenes en cola para que Studio las publique"));
        Ok(())
    }

    /// Answers about images since the last call.
    pub fn take_images(&self) -> Vec<ImageReport> {
        std::mem::take(&mut self.lock().images)
    }

    /// Meshes reported since the last call, and models that failed.
    pub fn take_meshes(&self) -> (Vec<(String, u64)>, Vec<u64>) {
        let mut s = self.lock();
        (
            std::mem::take(&mut s.meshes),
            std::mem::take(&mut s.failed_models),
        )
    }

    /// Queue an animation job for the target session. Poses replace the pose
    /// still waiting; returns the job's id.
    pub fn animate(&self, rig: RigSpec, op: AnimationOp) -> Result<u64, String> {
        let mut s = self.lock();
        let t = s
            .target
            .clone()
            .ok_or("no hay una sesión de Studio seleccionada")?;
        let id = s.next_job;
        let e = s.sessions.get_mut(&t).ok_or("sesión no encontrada")?;
        if !e.capabilities.iter().any(|c| c == "animation") {
            return Err(
                "el plugin de Studio es anterior a las animaciones: instala el nuevo".into(),
            );
        }
        if e.last_seen.elapsed() > DISCONNECTED_AFTER {
            return Err("Studio no responde; revisa que el plugin siga conectado".into());
        }
        if matches!(op, AnimationOp::Pose { .. }) {
            e.jobs.retain(|j| !matches!(j.op, AnimationOp::Pose { .. }));
        }
        e.jobs.push_back(AnimationJob { id, rig, op });
        s.next_job += 1;
        Ok(id)
    }

    /// Results of animation jobs since the last call.
    pub fn take_results(&self) -> Vec<AnimationResult> {
        std::mem::take(&mut self.lock().results)
    }

    /// Rigs sent from Studio since the last call.
    pub fn take_rigs(&self) -> Vec<RigReport> {
        std::mem::take(&mut self.lock().rigs)
    }

    pub fn studio_snapshot(&self) -> Option<Snapshot> {
        let s = self.lock();
        let t = s.target.as_ref()?;
        Some(s.sessions.get(t)?.sync.studio().clone())
    }
}

fn respond(req: tiny_http::Request, code: u16, body: &impl Serialize) {
    let json = serde_json::to_vec(body).unwrap_or_else(|_| b"{}".to_vec());
    let header =
        tiny_http::Header::from_bytes(&b"Content-Type"[..], &b"application/json"[..]).unwrap();
    let _ = req.respond(
        tiny_http::Response::from_data(json)
            .with_status_code(code)
            .with_header(header),
    );
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    error: &'a str,
}

fn header<'a>(req: &'a tiny_http::Request, name: &'static str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

fn handle(state: &Arc<Mutex<State>>, mut req: tiny_http::Request) {
    // Browsers attach Origin; the Studio plugin does not. Rejecting Origin
    // and foreign Host headers blocks DNS-rebinding from web pages.
    let host_ok = header(&req, "Host")
        .is_none_or(|h| h.starts_with("127.0.0.1") || h.starts_with("localhost"));
    if header(&req, "Origin").is_some() || !host_ok {
        return respond(
            req,
            403,
            &ErrorBody {
                error: "origin not allowed",
            },
        );
    }
    let mut body = Vec::new();
    if req
        .as_reader()
        .take(MAX_BODY as u64 + 1)
        .read_to_end(&mut body)
        .is_err()
        || body.len() > MAX_BODY
    {
        return respond(
            req,
            413,
            &ErrorBody {
                error: "body too large",
            },
        );
    }
    let url = req.url().to_string();
    let token = header(&req, "X-Creativity-Token").map(str::to_string);
    let mut s = state.lock().unwrap_or_else(|p| p.into_inner());

    if url == "/v1/info" {
        #[derive(Serialize)]
        struct Info<'a> {
            app: &'a str,
            version: &'a str,
            protocol_versions: [u32; 1],
            project_name: String,
        }
        let info = Info {
            app: "creativity",
            version: env!("CARGO_PKG_VERSION"),
            protocol_versions: [PROTOCOL_VERSION],
            project_name: s.cfg.project_name.clone(),
        };
        drop(s);
        return respond(req, 200, &info);
    }

    if url == "/v1/pair" && *req.method() == tiny_http::Method::Post {
        let Ok(p) = serde_json::from_slice::<PairRequest>(&body) else {
            drop(s);
            return respond(
                req,
                400,
                &ErrorBody {
                    error: "bad pair request",
                },
            );
        };
        if p.code.trim() != s.pairing_code {
            s.bad_codes += 1;
            if s.bad_codes >= MAX_BAD_CODES {
                s.pairing_code = new_code();
                s.bad_codes = 0;
                s.event("Demasiados códigos incorrectos: código de emparejamiento renovado");
            }
            drop(s);
            return respond(
                req,
                403,
                &ErrorBody {
                    error: "código incorrecto",
                },
            );
        }
        if !p.protocol_versions.contains(&PROTOCOL_VERSION) {
            drop(s);
            return respond(
                req,
                409,
                &ErrorBody {
                    error: "versión de protocolo incompatible",
                },
            );
        }
        // Re-pairing from the same Studio process replaces its old session.
        let old: Vec<SessionId> = s
            .sessions
            .iter()
            .filter(|(_, e)| e.studio_session_id == p.studio_session_id)
            .map(|(k, _)| k.clone())
            .collect();
        for k in &old {
            s.sessions.remove(k);
        }
        let key = place_key(p.place_id, &p.place_name);
        let sid = SessionId::new();
        // The plugin learns the project id from this response, so its managed
        // state arrives in the first report; until then nothing is planned.
        let mut sync = if p.snapshot.is_empty() && p.revision == 0 {
            SessionSync::awaiting(sid.clone(), s.cfg.project_id.clone())
        } else {
            let persisted = s.persisted(&key);
            SessionSync::new(
                sid.clone(),
                s.cfg.project_id.clone(),
                p.revision,
                Snapshot::from_nodes(p.snapshot),
                persisted,
            )
        };
        sync.duplicates = p.duplicates;
        let max_ops = p.max_batch_ops.unwrap_or(2000).clamp(1, 5000);
        sync.max_batch_ops = max_ops;
        let token = new_token();
        s.sessions.insert(
            sid.clone(),
            SessionEntry { token: token.clone(), studio_session_id: p.studio_session_id, place_name: p.place_name.clone(), place_id: p.place_id, last_seen: Instant::now(), sync, models: Vec::new(), capabilities: p.capabilities, jobs: VecDeque::new(), images: VecDeque::new() },
        );
        // Pairing with a code typed in that Studio window is an explicit
        // choice of destination.
        s.target = Some(sid.clone());
        s.pairing_code = new_code();
        s.bad_codes = 0;
        s.event(format!(
            "Studio emparejado: «{}» (rev {})",
            p.place_name, p.revision
        ));
        let resp = PairResponse {
            token,
            session_id: sid,
            protocol_version: PROTOCOL_VERSION,
            project_id: s.cfg.project_id.clone(),
            project_name: s.cfg.project_name.clone(),
            max_batch_ops: max_ops,
            poll_interval_ms: POLL_MS,
        };
        drop(s);
        return respond(req, 200, &resp);
    }

    // Everything else requires a session token.
    let sid = token.and_then(|t| {
        s.sessions
            .iter()
            .find(|(_, e)| e.token == t)
            .map(|(k, _)| k.clone())
    });
    let Some(sid) = sid else {
        drop(s);
        return respond(
            req,
            401,
            &ErrorBody {
                error: "token inválido o sesión cerrada",
            },
        );
    };
    s.sessions.get_mut(&sid).unwrap().last_seen = Instant::now();

    match url.as_str() {
        "/v1/poll" => {
            let e = s.sessions.get_mut(&sid).unwrap();
            let r = match e.sync.poll(POLL_MS) {
                PollResponse::Idle { .. } if !e.models.is_empty() => PollResponse::ResolveModels { asset_ids: std::mem::take(&mut e.models) },
                PollResponse::Idle { .. } if !e.jobs.is_empty() => PollResponse::Animation { job: e.jobs[0].clone() },
                PollResponse::Idle { .. } if !e.images.is_empty() => PollResponse::UploadImage { image: e.images.pop_front().unwrap() },
                r => r,
            };
            drop(s);
            respond(req, 200, &r)
        }
        "/v1/ack" => {
            let Ok(ack) = serde_json::from_slice::<Ack>(&body) else {
                drop(s);
                return respond(req, 400, &ErrorBody { error: "bad ack" });
            };
            let id = ack.batch_id.clone();
            let errs = ack.errors.len();
            let confirmed = s.sessions.get_mut(&sid).unwrap().sync.ack(ack);
            if confirmed {
                s.persist(&sid);
                let rev = s.sessions[&sid].sync.revision();
                s.event(format!("Lote {id} confirmado por Studio (rev {rev})"));
            } else {
                let st = s.sessions[&sid].sync.status.clone();
                s.event(format!("Lote {id} no aplicado ({errs} errores): {st:?}"));
            }
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/report" => {
            let Ok(rep) = serde_json::from_slice::<StudioReport>(&body) else {
                drop(s);
                return respond(
                    req,
                    400,
                    &ErrorBody {
                        error: "bad report",
                    },
                );
            };
            let reason = rep.reason.clone();
            let key = s.sessions[&sid].place_key();
            if s.sessions[&sid].sync.awaiting_baseline {
                let persisted = s.persisted(&key);
                let e = s.sessions.get_mut(&sid).unwrap();
                e.sync.duplicates = rep.duplicates.clone();
                e.sync
                    .rebase(rep.revision, Snapshot::from_nodes(rep.snapshot), persisted);
                e.sync.duplicates = rep.duplicates;
                let n = e.sync.studio().nodes.len();
                s.event(format!(
                    "Estado inicial de Studio recibido: {n} nodos administrados"
                ));
                drop(s);
                return respond(req, 200, &serde_json::json!({ "ok": true }));
            }
            s.sessions.get_mut(&sid).unwrap().sync.studio_report(rep);
            let st = s.sessions[&sid].sync.status.clone();
            let details = s.sessions[&sid].sync.divergence_details();
            s.event(format!("Studio informó «{reason}»: {st:?}"));
            for d in details.into_iter().take(20) {
                s.event(format!("  {d}"));
            }
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/meshes" => {
            let Ok(m) = serde_json::from_slice::<MeshesRequest>(&body) else {
                drop(s);
                return respond(
                    req,
                    400,
                    &ErrorBody {
                        error: "bad meshes",
                    },
                );
            };
            let found: Vec<(String, u64)> =
                m.meshes.iter().filter_map(MeshReport::checked).collect();
            s.event(match m.failed {
                Some(id) => format!("Studio no pudo leer el modelo {id}"),
                None => format!("Studio informó {} mallas", found.len()),
            });
            s.failed_models.extend(m.failed);
            s.meshes.extend(found);
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/animation" => {
            let Ok(r) = serde_json::from_slice::<AnimationResult>(&body) else {
                // Asking again would get the same answer.
                let job = s.sessions.get_mut(&sid).unwrap().jobs.pop_front();
                s.results.extend(job.map(|j| AnimationResult {
                    id: j.id,
                    message: "Studio respondió algo que no se entiende".into(),
                    ..Default::default()
                }));
                drop(s);
                return respond(
                    req,
                    400,
                    &ErrorBody {
                        error: "bad animation result",
                    },
                );
            };
            let jobs = &mut s.sessions.get_mut(&sid).unwrap().jobs;
            // A repeated or superseded result changes nothing.
            if let Some(i) = jobs.iter().position(|j| j.id == r.id) {
                let job = jobs.remove(i).unwrap();
                if !matches!(job.op, AnimationOp::Pose { .. }) || !r.ok {
                    s.event(if r.ok {
                        "Studio terminó una tarea de animación".to_string()
                    } else {
                        format!("Animación en Studio: {}", r.message)
                    });
                }
                s.results.push(r);
                let extra = s.results.len().saturating_sub(64);
                s.results.drain(..extra);
            }
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/image" => {
            let Ok(r) = serde_json::from_slice::<ImageReport>(&body) else {
                drop(s);
                return respond(req, 400, &ErrorBody { error: "bad image" });
            };
            s.event(match (&r.error, r.asset_id) {
                (None, id) if id > 0 => format!("Studio publicó una imagen: rbxassetid://{id}"),
                (e, _) => format!("Studio no pudo publicar una imagen: {}", e.as_deref().unwrap_or("sin identificador")),
            });
            s.images.push(r);
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/rig" => {
            let Ok(r) = serde_json::from_slice::<RigReport>(&body) else {
                drop(s);
                return respond(req, 400, &ErrorBody { error: "bad rig" });
            };
            s.event(format!("Studio envió el rig «{}»", r.model));
            s.rigs.push(r);
            let extra = s.rigs.len().saturating_sub(8);
            s.rigs.drain(..extra);
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        "/v1/disconnect" => {
            s.sessions.remove(&sid);
            if s.target.as_ref() == Some(&sid) {
                s.target = None;
            }
            s.event("Studio se desconectó; token revocado");
            drop(s);
            respond(req, 200, &serde_json::json!({ "ok": true }))
        }
        _ => {
            drop(s);
            respond(req, 404, &ErrorBody { error: "not found" })
        }
    }
}

#[cfg(test)]
mod tests;
