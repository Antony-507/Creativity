//! What the program paints, kept as a list of shapes and images (this
//! replaces craft-ps's PDF writer: nothing here makes a PDF).
//!
//! Paths arrive in device space (the EPS's default user space, y up). Each
//! paint keeps the clipping paths in force, so the importer can cut it.

use std::rc::Rc;

use crate::read::gstate::{clip_chain, Clip};
pub use crate::read::gstate::{DevColor, Seg, M};

/// The most path segments and images kept.
const MAX_SEGMENTS: usize = 20_000_000;
const MAX_IMAGES: usize = 100_000;

#[derive(Clone, Debug, PartialEq)]
pub enum ImgSpace {
    Gray,
    Rgb,
    Cmyk,
    Indexed { base: Box<ImgSpace>, hival: u8, lookup: Vec<u8> },
}

#[derive(Debug, Clone)]
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub bpc: u8,
    /// None for a stencil mask (`imagemask`).
    pub space: Option<ImgSpace>,
    pub decode: Option<Vec<f32>>,
    pub data: Vec<u8>,
    /// `data` is a JPEG (DCTDecode passed through).
    pub dct: bool,
    pub interpolate: bool,
    /// An 8-bit soft mask (w, h, alpha).
    pub smask: Option<(u32, u32, Vec<u8>)>,
}

/// The device space a shading's colours were sampled in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum OutSpace {
    Gray,
    Rgb,
    Cmyk,
}

impl OutSpace {
    fn comps(self) -> usize {
        match self {
            OutSpace::Gray => 1,
            OutSpace::Rgb => 3,
            OutSpace::Cmyk => 4,
        }
    }

    /// One colour of this space, 8-bit components, as RGB 0..1.
    fn rgb(self, c: &[u8]) -> [f64; 3] {
        let f = |i: usize| c.get(i).copied().unwrap_or(0) as f64 / 255.0;
        match self {
            OutSpace::Gray => [f(0); 3],
            OutSpace::Rgb => [f(0), f(1), f(2)],
            OutSpace::Cmyk => cmyk(f(0), f(1), f(2), f(3)),
        }
    }
}

fn cmyk(c: f64, m: f64, y: f64, k: f64) -> [f64; 3] {
    [(1.0 - c) * (1.0 - k), (1.0 - m) * (1.0 - k), (1.0 - y) * (1.0 - k)]
}

/// A device colour as RGB 0..1.
pub fn dev_rgb(c: &DevColor) -> [f64; 3] {
    let k = |v: f64| v.clamp(0.0, 1.0);
    match *c {
        DevColor::Gray(g) => [k(g); 3],
        DevColor::Rgb(r, g, b) => [k(r), k(g), k(b)],
        DevColor::Cmyk(c, m, y, b) => cmyk(k(c), k(m), k(y), k(b)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum ShadeKind {
    Axial([f64; 4]),
    Radial([f64; 6]),
    /// A function of (x, y) over its domain, mapped by `matrix`.
    Function {
        domain: [f64; 4],
        matrix: M,
    },
    /// Vertices in threes; `Coons` and `Tensor` patches of 12 and 16 points.
    Triangles,
    Coons,
    Tensor,
}

/// A smooth shading with its colours sampled.
#[derive(Clone, Debug)]
pub struct Shading {
    pub kind: ShadeKind,
    pub extend: [bool; 2],
    pub space: OutSpace,
    pub data: Vec<u8>,
    pub samples: usize,
    pub bbox: Option<[f64; 4]>,
    pub points: Vec<(f64, f64)>,
}

impl Shading {
    /// Its colours averaged: what a flat fill shows of it.
    fn average(&self) -> [f64; 3] {
        let n = self.space.comps();
        let colours: Vec<[f64; 3]> = self.data.chunks(n).filter(|c| c.len() == n).map(|c| self.space.rgb(c)).collect();
        if colours.is_empty() {
            return [0.5; 3];
        }
        let s = colours.iter().fold([0.0; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]);
        s.map(|v| v / colours.len() as f64)
    }

    /// First and last colour along an axial or radial shading, and its geometry.
    pub fn ends(&self) -> Option<([f64; 3], [f64; 3])> {
        let n = self.space.comps();
        let first = self.data.get(..n)?;
        let last = self.data.get(self.data.len().checked_sub(n)?..)?;
        Some((self.space.rgb(first), self.space.rgb(last)))
    }
}

/// A tiling pattern cell, shown as the average colour of what it draws.
pub struct Tiling {
    colour: [f64; 3],
}

/// Where a pattern cell's drawing starts in the list, while it is captured.
pub struct Capture {
    from: usize,
}

/// The most Separation and DeviceN spaces kept; further ones paint in their alternate.
pub const MAX_SPOT_SPACES: usize = 256;

/// The most colourants a DeviceN space may have.
pub const MAX_COLORANTS: usize = 8;

/// A Separation (one colourant) or DeviceN space, its tint transform sampled into `alt`.
#[derive(Clone, Debug, PartialEq)]
pub struct SpotSpace {
    pub names: Vec<Vec<u8>>,
    pub alt: OutSpace,
    /// Samples along each input; `samples` holds `size^names.len()` colours of 8-bit `alt`
    /// components, the first input varying fastest.
    pub size: usize,
    pub samples: Vec<u8>,
}

/// The colour a paint lays down.
#[derive(Clone, Debug, PartialEq)]
pub enum Ink {
    Device(DevColor),
    /// Tints in spot space `n` (from [`Out::spot_space`]).
    Spot(usize, Vec<f64>),
}

/// What a fill or stroke paints.
#[derive(Clone, Debug, PartialEq)]
pub struct Paint {
    pub ink: Ink,
    pub overprint: bool,
}

pub struct StrokeParams<'a> {
    pub width: f64,
    pub cap: i64,
    pub join: i64,
    pub miter: f64,
    pub dash: &'a (Vec<f64>, f64),
}

/// The clipping paths in force, outermost first.
pub type Clips = Vec<(Vec<Seg>, bool)>;

/// One thing painted, in device space.
#[derive(Clone, Debug)]
pub enum Painted {
    Fill { path: Vec<Seg>, even_odd: bool, rgb: [f64; 3], clips: Clips },
    Stroke { path: Vec<Seg>, width: f64, cap: i64, join: i64, miter: f64, dash: Vec<f64>, rgb: [f64; 3], clips: Clips },
    /// An image filling the unit square mapped by `matrix`.
    Image { matrix: M, image: Image, stencil: Option<[f64; 3]>, clips: Clips },
}

pub struct Out {
    pub items: Vec<Painted>,
    spots: Vec<SpotSpace>,
    tilings: Vec<Tiling>,
    pub origin: (f64, f64),
    segments: usize,
    images: usize,
    /// Anything painted at all.
    pub painted: bool,
    /// Shadings and patterns shown flat, counted for a warning.
    pub flattened: usize,
}

fn clips(c: &Option<Rc<Clip>>) -> Clips {
    clip_chain(c).iter().map(|c| (c.path.clone(), c.eo)).collect()
}

impl Out {
    pub fn new(origin: (f64, f64)) -> Self {
        Out { items: Vec::new(), spots: Vec::new(), tilings: Vec::new(), origin, segments: 0, images: 0, painted: false, flattened: 0 }
    }

    pub fn begin_actual_text(&mut self, _text: &str, _clip: &Option<Rc<Clip>>) -> Result<(), String> {
        Ok(())
    }

    pub fn end_actual_text(&mut self) {}

    fn count(&mut self, path: &[Seg]) -> Result<(), String> {
        self.segments += path.len();
        if self.segments > MAX_SEGMENTS {
            return Err("the EPS draws too many path segments".into());
        }
        Ok(())
    }

    pub fn spot_space(&mut self, s: SpotSpace) -> Option<usize> {
        if self.spots.len() >= MAX_SPOT_SPACES {
            return None;
        }
        self.spots.push(s);
        Some(self.spots.len() - 1)
    }

    /// An ink as RGB 0..1.
    pub fn rgb(&self, ink: &Ink) -> [f64; 3] {
        match ink {
            Ink::Device(c) => dev_rgb(c),
            Ink::Spot(n, tints) => {
                let Some(s) = self.spots.get(*n) else { return [0.0; 3] };
                let size = s.size.max(1);
                let mut index = 0usize;
                let mut stride = 1usize;
                for t in tints.iter().take(s.names.len().max(1)) {
                    index += ((t.clamp(0.0, 1.0) * (size - 1) as f64).round() as usize) * stride;
                    stride *= size;
                }
                let n = s.alt.comps();
                s.samples.get(index * n..index * n + n).map(|c| s.alt.rgb(c)).unwrap_or([0.0; 3])
            }
        }
    }

    pub fn fill(&mut self, clip: &Option<Rc<Clip>>, path: &[Seg], eo: bool, paint: &Paint) -> Result<(), String> {
        self.count(path)?;
        self.painted = true;
        let rgb = self.rgb(&paint.ink);
        self.items.push(Painted::Fill { path: path.to_vec(), even_odd: eo, rgb, clips: clips(clip) });
        Ok(())
    }

    pub fn stroke(&mut self, clip: &Option<Rc<Clip>>, path: &[Seg], ctm: &M, p: &StrokeParams, paint: &Paint) -> Result<(), String> {
        self.count(path)?;
        self.painted = true;
        // The width is in user space; the path is already in device space.
        let scale = (ctm.0[0] * ctm.0[3] - ctm.0[1] * ctm.0[2]).abs().sqrt();
        let width = (p.width * scale).max(0.0);
        let rgb = self.rgb(&paint.ink);
        let dash = p.dash.0.iter().map(|d| d * scale).collect();
        self.items.push(Painted::Stroke { path: path.to_vec(), width, cap: p.cap, join: p.join, miter: p.miter, dash, rgb, clips: clips(clip) });
        Ok(())
    }

    pub fn image(&mut self, clip: &Option<Rc<Clip>>, cm: &M, img: Image, fill: Option<&Ink>, _overprint: bool) -> Result<(), String> {
        self.images += 1;
        if self.images > MAX_IMAGES {
            return Err("the EPS draws too many images".into());
        }
        self.painted = true;
        let stencil = fill.map(|i| self.rgb(i));
        self.items.push(Painted::Image { matrix: *cm, image: img, stencil, clips: clips(clip) });
        Ok(())
    }

    pub fn begin_cell(&mut self) -> Capture {
        Capture { from: self.items.len() }
    }

    pub fn end_cell(&mut self, cap: Capture, _bbox: [f64; 4], _step: (f64, f64), _matrix: M) -> Result<usize, String> {
        let drawn: Vec<Painted> = self.items.drain(cap.from.min(self.items.len())..).collect();
        let colours: Vec<[f64; 3]> = drawn
            .iter()
            .filter_map(|p| match p {
                Painted::Fill { rgb, .. } | Painted::Stroke { rgb, .. } => Some(*rgb),
                Painted::Image { .. } => None,
            })
            .collect();
        let colour = if colours.is_empty() { [0.5; 3] } else { colours.iter().fold([0.0; 3], |a, c| [a[0] + c[0], a[1] + c[1], a[2] + c[2]]).map(|v| v / colours.len() as f64) };
        self.tilings.push(Tiling { colour });
        Ok(self.tilings.len() - 1)
    }

    pub fn fill_tiling(&mut self, clip: &Option<Rc<Clip>>, path: &[Seg], eo: bool, n: usize, _overprint: bool) -> Result<(), String> {
        self.count(path)?;
        self.painted = true;
        self.flattened += 1;
        let rgb = self.tilings.get(n).map(|t| t.colour).unwrap_or([0.5; 3]);
        self.items.push(Painted::Fill { path: path.to_vec(), even_odd: eo, rgb, clips: clips(clip) });
        Ok(())
    }

    pub fn shade(&mut self, clip: &Option<Rc<Clip>>, path: Option<&[Seg]>, eo: bool, _m: &M, s: Shading, _overprint: bool) -> Result<(), String> {
        self.painted = true;
        self.flattened += 1;
        let rgb = s.average();
        // `shfill` with no path paints the clip (or the shading's box).
        let area: Vec<Seg> = match path {
            Some(p) => p.to_vec(),
            None => match (s.bbox, clip_chain(clip).last()) {
                (_, Some(c)) => c.path.clone(),
                (Some([x0, y0, x1, y1]), None) => vec![Seg::Move(x0, y0), Seg::Line(x1, y0), Seg::Line(x1, y1), Seg::Line(x0, y1), Seg::Close],
                (None, None) => return Ok(()),
            },
        };
        self.count(&area)?;
        self.items.push(Painted::Fill { path: area, even_odd: eo, rgb, clips: clips(clip) });
        Ok(())
    }

    pub fn segments(&self) -> usize {
        self.segments
    }
}
