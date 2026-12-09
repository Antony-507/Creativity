//! Background jobs (plan §10.2 "Concurrencia", §14 "Exportación larga: la UI
//! permanece interactiva"). Long work (uploads, exports, later renders and
//! inference) runs off the UI thread with progress and cooperative
//! cancellation, at most `max_running` at a time.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

pub type JobId = u64;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum JobState {
    Queued,
    Running { progress: f32, message: String },
    Done { message: String },
    Failed { error: String },
    Cancelled,
}

impl JobState {
    pub fn finished(&self) -> bool {
        matches!(self, JobState::Done { .. } | JobState::Failed { .. } | JobState::Cancelled)
    }
}

#[derive(Clone, Debug, Serialize)]
pub struct JobInfo {
    pub id: JobId,
    pub label: String,
    pub state: JobState,
    #[serde(skip)]
    pub started: Option<Instant>,
}

struct Entry {
    info: JobInfo,
    cancel: Arc<AtomicBool>,
}

type Work = Box<dyn FnOnce(&JobCtx) -> Result<String, String> + Send>;

struct Inner {
    jobs: Vec<Entry>,
    queue: VecDeque<(JobId, Work)>,
    running: usize,
    max_running: usize,
    next_id: JobId,
}

/// Handle passed to the work closure.
pub struct JobCtx {
    id: JobId,
    cancel: Arc<AtomicBool>,
    shared: Arc<(Mutex<Inner>, Condvar)>,
}

impl JobCtx {
    pub fn id(&self) -> JobId {
        self.id
    }
    pub fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
    /// Report progress in `0.0..=1.0`. Returns `Err` if cancelled, so work can
    /// use `ctx.progress(..)?` as a cancellation point.
    pub fn progress(&self, fraction: f32, message: impl Into<String>) -> Result<(), String> {
        if self.is_cancelled() {
            return Err(CANCELLED.into());
        }
        let (m, _) = &*self.shared;
        let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(e) = g.jobs.iter_mut().find(|e| e.info.id == self.id) {
            e.info.state = JobState::Running { progress: fraction.clamp(0.0, 1.0), message: message.into() };
        }
        Ok(())
    }
}

const CANCELLED: &str = "__cancelled__";

#[derive(Clone)]
pub struct Jobs {
    shared: Arc<(Mutex<Inner>, Condvar)>,
}

impl Default for Jobs {
    fn default() -> Self {
        Self::new(2)
    }
}

impl Jobs {
    pub fn new(max_running: usize) -> Self {
        Self { shared: Arc::new((Mutex::new(Inner { jobs: Vec::new(), queue: VecDeque::new(), running: 0, max_running: max_running.max(1), next_id: 1 }), Condvar::new())) }
    }

    pub fn spawn(&self, label: impl Into<String>, work: impl FnOnce(&JobCtx) -> Result<String, String> + Send + 'static) -> JobId {
        let (m, _) = &*self.shared;
        let id = {
            let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
            let id = g.next_id;
            g.next_id += 1;
            g.jobs.push(Entry { info: JobInfo { id, label: label.into(), state: JobState::Queued, started: None }, cancel: Arc::new(AtomicBool::new(false)) });
            g.queue.push_back((id, Box::new(work)));
            id
        };
        self.pump();
        id
    }

    fn pump(&self) {
        loop {
            let (m, cv) = &*self.shared;
            let next = {
                let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
                if g.running >= g.max_running {
                    return;
                }
                let Some((id, work)) = g.queue.pop_front() else {
                    return;
                };
                let e = g.jobs.iter_mut().find(|e| e.info.id == id).unwrap();
                if e.cancel.load(Ordering::Relaxed) {
                    e.info.state = JobState::Cancelled;
                    cv.notify_all();
                    continue;
                }
                e.info.state = JobState::Running { progress: 0.0, message: String::new() };
                e.info.started = Some(Instant::now());
                let cancel = e.cancel.clone();
                g.running += 1;
                (id, work, cancel)
            };
            let (id, work, cancel) = next;
            let jobs = self.clone();
            std::thread::Builder::new()
                .name(format!("creativity-job-{id}"))
                .spawn(move || {
                    let ctx = JobCtx { id, cancel: cancel.clone(), shared: jobs.shared.clone() };
                    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&ctx)));
                    let state = match result {
                        _ if cancel.load(Ordering::Relaxed) => JobState::Cancelled,
                        Ok(Ok(message)) => JobState::Done { message },
                        Ok(Err(e)) if e == CANCELLED => JobState::Cancelled,
                        Ok(Err(error)) => JobState::Failed { error },
                        Err(_) => JobState::Failed { error: "el trabajo falló inesperadamente".into() },
                    };
                    {
                        let (m, cv) = &*jobs.shared;
                        let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
                        if let Some(e) = g.jobs.iter_mut().find(|e| e.info.id == id) {
                            e.info.state = state;
                        }
                        g.running -= 1;
                        cv.notify_all();
                    }
                    jobs.pump();
                })
                .expect("spawn job thread");
        }
    }

    /// Request cancellation. Queued jobs never start; running jobs stop at
    /// their next cancellation point.
    pub fn cancel(&self, id: JobId) -> bool {
        let (m, _) = &*self.shared;
        let g = m.lock().unwrap_or_else(|p| p.into_inner());
        match g.jobs.iter().find(|e| e.info.id == id) {
            Some(e) if !e.info.state.finished() => {
                e.cancel.store(true, Ordering::Relaxed);
                true
            }
            _ => false,
        }
    }

    pub fn list(&self) -> Vec<JobInfo> {
        let (m, _) = &*self.shared;
        m.lock().unwrap_or_else(|p| p.into_inner()).jobs.iter().map(|e| e.info.clone()).collect()
    }

    pub fn get(&self, id: JobId) -> Option<JobInfo> {
        self.list().into_iter().find(|j| j.id == id)
    }

    /// Remove finished jobs from the list.
    pub fn clear_finished(&self) {
        let (m, _) = &*self.shared;
        m.lock().unwrap_or_else(|p| p.into_inner()).jobs.retain(|e| !e.info.state.finished());
    }

    /// Block until the job finishes (CLI and tests).
    pub fn wait(&self, id: JobId, timeout: Duration) -> Option<JobState> {
        let (m, cv) = &*self.shared;
        let deadline = Instant::now() + timeout;
        let mut g = m.lock().unwrap_or_else(|p| p.into_inner());
        loop {
            let st = g.jobs.iter().find(|e| e.info.id == id)?.info.state.clone();
            if st.finished() {
                return Some(st);
            }
            let left = deadline.checked_duration_since(Instant::now())?;
            g = cv.wait_timeout(g, left).unwrap_or_else(|p| p.into_inner()).0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_reports_and_finishes() {
        let jobs = Jobs::new(2);
        let id = jobs.spawn("ok", |ctx| {
            ctx.progress(0.5, "mitad")?;
            Ok("listo".into())
        });
        assert_eq!(jobs.wait(id, Duration::from_secs(2)), Some(JobState::Done { message: "listo".into() }));
        let bad = jobs.spawn("bad", |_| Err("falló".into()));
        assert!(matches!(jobs.wait(bad, Duration::from_secs(2)), Some(JobState::Failed { .. })));
        let boom = jobs.spawn("panic", |_| panic!("x"));
        assert!(matches!(jobs.wait(boom, Duration::from_secs(2)), Some(JobState::Failed { .. })));
    }

    #[test]
    fn cancel_running_and_queued() {
        let jobs = Jobs::new(1);
        let long = jobs.spawn("long", |ctx| {
            for i in 0..1000 {
                ctx.progress(i as f32 / 1000.0, "trabajando")?;
                std::thread::sleep(Duration::from_millis(2));
            }
            Ok("no debería terminar".into())
        });
        let queued = jobs.spawn("queued", |_| Ok("nunca".into()));
        std::thread::sleep(Duration::from_millis(20));
        assert!(matches!(jobs.get(queued).unwrap().state, JobState::Queued), "concurrency limit respected");
        assert!(jobs.cancel(queued));
        assert!(jobs.cancel(long));
        assert_eq!(jobs.wait(long, Duration::from_secs(2)), Some(JobState::Cancelled));
        assert_eq!(jobs.wait(queued, Duration::from_secs(2)), Some(JobState::Cancelled));
        assert!(!jobs.cancel(long), "already finished");
        jobs.clear_finished();
        assert!(jobs.list().is_empty());
    }
}
