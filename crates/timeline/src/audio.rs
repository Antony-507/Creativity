//! The mix: sources already at the sequence's rate, placed by sample. Changing
//! the speed of a sound changes its pitch, like a tape.

use crate::media;
use crate::seq::{Item, Prop, Sequence, What};
use crate::time;
use creativity_document::Project;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

type R<T> = Result<T, String>;

pub fn gain(db: f64) -> f64 {
    if db <= -60.0 {
        0.0
    } else {
        10f64.powf(db / 20.0)
    }
}

pub fn db(peak: f32) -> f32 {
    20.0 * peak.max(1e-6).log10()
}

struct Pcm {
    file: File,
    /// Stereo samples in the file.
    len: i64,
    at: i64,
    buf: Vec<[f32; 2]>,
}

/// Samples read at once.
const BLOCK: usize = 16_384;

impl Pcm {
    fn open(p: &Path) -> R<Self> {
        let file = File::open(p).map_err(|e| e.to_string())?;
        let len = (file.metadata().map_err(|e| e.to_string())?.len() / 4) as i64;
        Ok(Self { file, len, at: 0, buf: Vec::new() })
    }
    fn get(&mut self, i: i64) -> [f32; 2] {
        if i < 0 || i >= self.len {
            return [0.0; 2];
        }
        if i < self.at || i >= self.at + self.buf.len() as i64 {
            let mut b = vec![0u8; BLOCK * 4];
            let start = (i - 64).max(0);
            let mut n = 0;
            if self.file.seek(SeekFrom::Start(start as u64 * 4)).is_ok() {
                while let Ok(k @ 1..) = self.file.read(&mut b[n..]) {
                    n += k;
                }
            }
            let v = |c: &[u8]| i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0;
            self.buf = b[..n / 4 * 4].as_chunks::<4>().0.iter().map(|c| [v(c), v(&c[2..])]).collect();
            self.at = start;
        }
        self.buf.get((i - self.at) as usize).copied().unwrap_or_default()
    }
}

/// Mixes a sequence block by block, in any order.
pub struct Mixer {
    seq: Sequence,
    paths: BTreeMap<String, PathBuf>,
    open: HashMap<String, Pcm>,
    /// Loudest sample so far.
    pub peak: f32,
    /// Samples that did not fit and were cut.
    pub clipped: u64,
}

/// Samples between two evaluations of a gain.
const STEP: usize = 32;

impl Mixer {
    /// Prepares the sounds of a sequence; `go` is asked while it does.
    pub fn new(project: &Project, seq: &Sequence, mut go: impl FnMut() -> R<()>) -> R<Self> {
        let mut paths = BTreeMap::new();
        for i in seq.audible().into_iter().flat_map(|l| &l.items).filter(|i| i.enabled && !i.muted) {
            if !paths.contains_key(&i.hash) {
                paths.insert(i.hash.clone(), media::pcm(project, &i.hash, &i.file, seq.sample_rate, &mut go).map_err(|e| format!("«{}»: {e}", i.name))?);
            }
        }
        Ok(Self { seq: seq.clone(), paths, open: HashMap::new(), peak: 0.0, clipped: 0 })
    }

    /// Samples from `from`, left and right in turn.
    pub fn mix(&mut self, from: i64, out: &mut [f32]) {
        out.fill(0.0);
        let sr = self.seq.sample_rate;
        let n = (out.len() / 2) as i64;
        let master = gain(self.seq.gain);
        for l in self.seq.audible() {
            let lane = gain(l.gain) * master;
            for i in l.items.iter().filter(|i| i.enabled && !i.muted) {
                let (s0, s1) = (time::sample(i.start, sr), time::sample(i.end(), sr));
                let (a, b) = (s0.max(from), s1.min(from + n));
                if a >= b {
                    continue;
                }
                let Some(p) = self.paths.get(&i.hash) else {
                    continue;
                };
                let pcm = match self.open.entry(i.hash.clone()) {
                    std::collections::hash_map::Entry::Occupied(e) => e.into_mut(),
                    std::collections::hash_map::Entry::Vacant(e) => match Pcm::open(p) {
                        Ok(x) => e.insert(x),
                        Err(_) => continue,
                    },
                };
                let first = time::sample(i.offset, sr);
                let mut g = (0.0, 0.0);
                for k in a..b {
                    let j = (k - from) as usize;
                    let step = (k - a) as usize % STEP;
                    if step == 0 {
                        let at = |k: i64| {
                            let t = time::scale(k, time::PER_SECOND, sr as i64);
                            gain(i.value(Prop::Volume, t)[0]) * i.fade(t) * lane
                        };
                        let (g0, g1) = (at(k), at((k + STEP as i64).min(s1)));
                        g = (g0, (g1 - g0) / STEP as f64);
                    }
                    let v = (g.0 + g.1 * step as f64) as f32;
                    let x = if i.speed == 1000 {
                        pcm.get(first + k - s0)
                    } else {
                        let m = (k - s0) as i128 * i.speed as i128;
                        let (w, f) = (m.div_euclid(1000) as i64, m.rem_euclid(1000) as f32 / 1000.0);
                        let (p, q) = (pcm.get(first + w), pcm.get(first + w + 1));
                        [p[0] + (q[0] - p[0]) * f, p[1] + (q[1] - p[1]) * f]
                    };
                    out[j * 2] += x[0] * v;
                    out[j * 2 + 1] += x[1] * v;
                }
            }
        }
        for v in out {
            self.peak = self.peak.max(v.abs());
            if v.abs() > 1.0 {
                self.clipped += 1;
                *v = v.clamp(-1.0, 1.0);
            }
        }
    }
}

/// Loudest sample of each stretch of a sound, 100 per second.
pub type Peaks = Arc<Vec<f32>>;

pub const PEAKS: i64 = 100;

/// Shapes of sounds, computed once each.
#[derive(Default)]
pub struct Waves(Mutex<HashMap<String, Option<Peaks>>>);

impl Waves {
    /// The shape of a sound if it is known; `None` while it is not.
    pub fn get(&self, hash: &str) -> Option<Peaks> {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(hash).cloned().flatten()
    }
    /// Mark as being computed; false if it already was.
    pub fn claim(&self, hash: &str) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(hash.into(), None).is_none()
    }
    pub fn put(&self, hash: &str, p: Vec<f32>) {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).insert(hash.into(), Some(Arc::new(p)));
    }
}

/// Reads the shape of a sound from its converted file.
pub fn peaks(project: &Project, i: &Item, rate: u32, go: impl FnMut() -> R<()>) -> R<Vec<f32>> {
    debug_assert!(i.what == What::Audio);
    let p = media::pcm(project, &i.hash, &i.file, rate, go)?;
    let mut f = std::io::BufReader::with_capacity(1 << 20, File::open(p).map_err(|e| e.to_string())?);
    let per = (rate as i64 / PEAKS) as usize * 4;
    let (mut b, mut out) = (vec![0u8; per], Vec::new());
    loop {
        let mut n = 0;
        while n < per {
            match f.read(&mut b[n..]).map_err(|e| e.to_string())? {
                0 => break,
                k => n += k,
            }
        }
        if n == 0 {
            return Ok(out);
        }
        out.push(b[..n / 2 * 2].as_chunks::<2>().0.iter().map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs()).max().unwrap_or(0) as f32 / 32768.0);
    }
}
