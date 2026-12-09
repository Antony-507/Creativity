//! Playing a sequence. The sound goes to the device and its clock says where
//! the picture has to be; pictures are drawn in another thread, always the
//! last one asked for, so the window never waits.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use creativity_core::DocumentId;
use creativity_document::{Document, Project};
use creativity_timeline::audio::Mixer;
use creativity_timeline::{time, Sequence, Stage, Ticks};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Sound queued ahead of the device.
const AHEAD: f64 = 0.2;

#[derive(Default)]
struct Sound {
    stop: AtomicBool,
    /// Seconds being heard, and when that was true. Empty while it prepares.
    clock: Mutex<Option<(f64, Instant)>>,
    error: Mutex<Option<String>>,
    /// Loudest sample of the last moment.
    peak: AtomicU32,
}

/// A sequence being played from a time.
pub struct Player {
    sound: Arc<Sound>,
    from: Ticks,
}

impl Player {
    pub fn start(project: &Project, seq: &Sequence, from: Ticks) -> Self {
        let sound = Arc::new(Sound::default());
        let (s, p, q) = (sound.clone(), project.clone(), seq.clone());
        let started = std::thread::Builder::new().name("creativity-sonido".into()).spawn(move || speak(&p, q, time::seconds(from), &s));
        if started.is_err() {
            *lock(&sound.clock) = Some((time::seconds(from), Instant::now()));
        }
        Self { sound, from }
    }

    /// Where it is; `None` while the sound is being prepared.
    pub fn at(&self) -> Option<Ticks> {
        let (s, when) = (*lock(&self.sound.clock))?;
        Some(time::ticks(s + when.elapsed().as_secs_f64()).max(self.from))
    }

    /// Why it has no sound, once.
    pub fn error(&self) -> Option<String> {
        lock(&self.sound.error).take()
    }

    pub fn peak(&self) -> f32 {
        f32::from_bits(self.sound.peak.load(Relaxed))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.sound.stop.store(true, Relaxed);
    }
}

/// Until it is told to stop: mix, and hand it to the device.
fn speak(project: &Project, mut seq: Sequence, from: f64, sound: &Arc<Sound>) {
    let heard = seq.audible().iter().any(|l| l.items.iter().any(|i| i.enabled && !i.muted));
    // Tests run where nobody wants to hear them.
    let device = if heard && !cfg!(test) { cpal::default_host().default_output_device() } else { None };
    let found = device.and_then(|d| d.default_output_config().ok().map(|c| (d, c))).filter(|(_, c)| matches!(c.sample_format(), cpal::SampleFormat::F32 | cpal::SampleFormat::I16));
    let mut mixer = None;
    if let Some((_, c)) = &found {
        // The mixer works at the rate of the device: nothing is converted after.
        seq.sample_rate = c.sample_rate();
        match Mixer::new(project, &seq, || if sound.stop.load(Relaxed) { Err("detenido".into()) } else { Ok(()) }) {
            Ok(m) => mixer = Some(m),
            Err(e) => *lock(&sound.error) = Some(e),
        }
    } else if heard && !cfg!(test) {
        *lock(&sound.error) = Some("No hay salida de sonido: se reproduce sin él".into());
    }
    let free = || *lock(&sound.clock) = Some((from, Instant::now()));
    let (Some((device, config)), Some(mut mixer)) = (found, mixer) else {
        return free();
    };
    let rate = seq.sample_rate;
    let queue: Arc<Mutex<VecDeque<f32>>> = Arc::default();
    let mut at = (from * rate as f64).round() as i64;
    let mut buf = vec![0f32; (rate as usize / 100) * 2];
    let mut fill = |queue: &Mutex<VecDeque<f32>>| {
        while lock(queue).len() < (AHEAD * rate as f64) as usize * 2 && !sound.stop.load(Relaxed) {
            mixer.mix(at, &mut buf);
            at += (buf.len() / 2) as i64;
            let p = buf.iter().fold(0f32, |m, v| m.max(v.abs()));
            let held = f32::from_bits(sound.peak.load(Relaxed)) * 0.9;
            sound.peak.store(p.max(held).to_bits(), Relaxed);
            lock(queue).extend(&buf);
        }
    };
    fill(&queue);
    let stream = match config.sample_format() {
        cpal::SampleFormat::I16 => open::<i16>(&device, config.config(), from, &queue, sound),
        _ => open::<f32>(&device, config.config(), from, &queue, sound),
    };
    let playing = stream.and_then(|s| s.play().map(|_| s).map_err(|e| e.to_string()));
    let _stream = match playing {
        Ok(s) => s,
        Err(e) => {
            *lock(&sound.error) = Some(format!("No se pudo usar la salida de sonido: {e}"));
            return free();
        }
    };
    while !sound.stop.load(Relaxed) {
        fill(&queue);
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn open<T: cpal::SizedSample + cpal::FromSample<f32>>(device: &cpal::Device, config: cpal::StreamConfig, from: f64, queue: &Arc<Mutex<VecDeque<f32>>>, sound: &Arc<Sound>) -> Result<cpal::Stream, String> {
    let (queue, clock, bad) = (queue.clone(), sound.clone(), sound.clone());
    let (channels, rate) = (config.channels.max(1) as usize, config.sample_rate as f64);
    let mut played = 0u64;
    let give = move |data: &mut [T], info: &cpal::OutputCallbackInfo| {
        let late = info.timestamp().playback.saturating_duration_since(info.timestamp().callback).as_secs_f64().min(0.5);
        *lock(&clock.clock) = Some((from + played as f64 / rate - late, Instant::now()));
        let mut q = lock(&queue);
        for frame in data.chunks_mut(channels) {
            // With nothing to play, time does not go on either.
            let pair = if q.len() >= 2 {
                played += 1;
                [q.pop_front().unwrap_or(0.0), q.pop_front().unwrap_or(0.0)]
            } else {
                [0.0; 2]
            };
            for (i, v) in frame.iter_mut().enumerate() {
                let x = match (channels, i) {
                    (1, _) => (pair[0] + pair[1]) / 2.0,
                    (_, 0 | 1) => pair[i],
                    _ => 0.0,
                };
                *v = T::from_sample(x);
            }
        }
    };
    let lost = move |e: cpal::Error| {
        if !matches!(e.kind(), cpal::ErrorKind::DeviceChanged | cpal::ErrorKind::Xrun | cpal::ErrorKind::RealtimeDenied) {
            *lock(&bad.error) = Some(format!("Se perdió la salida de sonido: {e}"));
        }
    };
    device.build_output_stream(config, give, lost, None).map_err(|e| e.to_string())
}

/// Document, stamp of what it shows, stamp of what it uses, time and width.
pub type Key = (DocumentId, u64, u64, Ticks, u32);

pub struct Ask {
    pub key: Key,
    pub stage: Arc<Stage>,
    pub seq: Arc<Sequence>,
    pub doc: Arc<Document>,
}

struct Drawn {
    key: Key,
    image: Result<egui::ColorImage, String>,
    took: Duration,
}

/// Draws instants of a sequence out of the window's thread.
pub struct Preview {
    ask: Sender<Ask>,
    done: Receiver<Drawn>,
    asked: Option<Key>,
    pub shown: Option<(Key, egui::TextureHandle)>,
    pub error: Option<String>,
    /// How long the last one took.
    pub took: Duration,
    /// Mean colour of what is shown.
    #[cfg(test)]
    pub mean: [u8; 3],
}

impl Preview {
    pub fn new(ctx: &egui::Context) -> Self {
        let (ask, asks) = channel::<Ask>();
        let (tell, done) = channel();
        let ctx = ctx.clone();
        let work = move || {
            while let Ok(mut a) = asks.recv() {
                // Only the last one matters.
                while let Ok(b) = asks.try_recv() {
                    a = b;
                }
                let t0 = Instant::now();
                let drawn = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| a.stage.frame(&a.seq, &a.doc, a.key.3, a.key.4, 1))).unwrap_or_else(|_| Err("el dibujo falló inesperadamente".into()));
                let image = drawn.map(|i| egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()));
                if tell.send(Drawn { key: a.key, image, took: t0.elapsed() }).is_err() {
                    return;
                }
                ctx.request_repaint();
            }
        };
        // If it does not start, asking will say so.
        let _ = std::thread::Builder::new().name("creativity-monitor".into()).spawn(work);
        Self {
            ask,
            done,
            asked: None,
            shown: None,
            error: None,
            took: Duration::ZERO,
            #[cfg(test)]
            mean: [0; 3],
        }
    }

    /// Ask for an instant, if it is not there or on its way. While one is on
    /// its way and `wait` is set, a new one is not asked for.
    pub fn want(&mut self, a: Ask, wait: bool) {
        let there = self.asked.is_none() && self.shown.as_ref().is_some_and(|s| s.0 == a.key);
        if there || self.asked.as_ref() == Some(&a.key) || wait && self.asked.is_some() {
            return;
        }
        let key = a.key.clone();
        if self.ask.send(a).is_ok() {
            self.asked = Some(key);
        } else {
            self.error = Some("no se pudo iniciar el monitor".into());
        }
    }

    /// Take what has been drawn since.
    pub fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(d) = self.done.try_recv() {
            if self.asked.as_ref() == Some(&d.key) {
                self.asked = None;
            }
            self.took = d.took;
            match d.image {
                Ok(i) => {
                    self.error = None;
                    #[cfg(test)]
                    {
                        let of = |f: fn(&egui::Color32) -> u8| (i.pixels().iter().map(|c| f(c) as usize).sum::<usize>() / i.pixels().len().max(1)) as u8;
                        self.mean = [of(|c| c.r()), of(|c| c.g()), of(|c| c.b())];
                    }
                    match &mut self.shown {
                        Some((k, t)) => {
                            t.set(i, egui::TextureOptions::LINEAR);
                            *k = d.key;
                        }
                        None => self.shown = Some((d.key, ctx.load_texture("monitor", i, egui::TextureOptions::LINEAR))),
                    }
                }
                Err(e) => {
                    self.error = Some(e);
                    // What cannot be drawn is not asked for again and again.
                    match &mut self.shown {
                        Some((k, _)) => *k = d.key,
                        None => {
                            let blank = egui::ColorImage::filled([2, 2], egui::Color32::BLACK);
                            self.shown = Some((d.key, ctx.load_texture("monitor", blank, egui::TextureOptions::LINEAR)));
                        }
                    }
                }
            }
        }
    }

    pub fn busy(&self) -> bool {
        self.asked.is_some()
    }
}
