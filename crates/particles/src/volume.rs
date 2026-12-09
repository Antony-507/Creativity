//! Bounded smoke/fire grid and camera capture (H08).
use crate::math::Vec3;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RgbaImage {
    pub width: u32,
    pub height: u32,
    /// Row-major RGBA8.
    pub pixels: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: u32, height: u32) -> Self {
        Self { width, height, pixels: vec![0; (width * height * 4) as usize] }
    }
    pub fn get(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * self.width + x) * 4) as usize;
        [self.pixels[i], self.pixels[i + 1], self.pixels[i + 2], self.pixels[i + 3]]
    }
    pub fn set(&mut self, x: u32, y: u32, c: [u8; 4]) {
        let i = ((y * self.width + x) * 4) as usize;
        self.pixels[i..i + 4].copy_from_slice(&c);
    }
    pub fn alpha_sum(&self) -> u64 {
        self.pixels.chunks(4).map(|c| c[3] as u64).sum()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewAxis {
    /// Looking along -Z (image x = grid x, image y = grid y flipped).
    Front,
    /// Looking down -Y.
    Top,
    /// Looking along -X.
    Side,
}

/// Orthographic capture camera.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct OrthoCamera {
    pub axis: ViewAxis,
    pub width: u32,
    pub height: u32,
    /// Extinction scale for alpha accumulation.
    pub opacity: f32,
}

/// Pinhole perspective capture camera (world space).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct PerspectiveCamera {
    pub eye: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub fov_y_deg: f32,
    pub width: u32,
    pub height: u32,
    pub opacity: f32,
    /// Ray-march samples per pixel.
    pub steps: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum SmokeCamera {
    Ortho(OrthoCamera),
    Perspective(PerspectiveCamera),
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SmokeGrid {
    pub res: [usize; 3],
    pub cell: f32,
    pub origin: Vec3,
    pub density: Vec<f32>,
    pub temperature: Vec<f32>,
    pub velocity: Vec<Vec3>,
    pub buoyancy: f32,
    pub density_weight: f32,
    pub dissipation: f32,
    pub cooling: f32,
    /// Temperature above which cells render as fire.
    pub ignition: f32,
    /// Pressure-projection SOR iterations per step (0 = compressible, legacy behaviour).
    #[serde(default)]
    pub pressure_iterations: usize,
}

impl SmokeGrid {
    pub fn new(res: [usize; 3], cell: f32, origin: Vec3) -> Self {
        let n = res[0] * res[1] * res[2];
        Self {
            res, cell, origin, density: vec![0.0; n], temperature: vec![0.0; n], velocity: vec![Vec3::ZERO; n],
            buoyancy: 1.0, density_weight: 0.1, dissipation: 0.05, cooling: 0.5, ignition: 1.0, pressure_iterations: 0,
        }
    }
    pub fn idx(&self, i: usize, j: usize, k: usize) -> usize {
        (k * self.res[1] + j) * self.res[0] + i
    }
    pub fn total_density(&self) -> f32 {
        self.density.iter().sum()
    }
    /// Inject density/temperature/velocity in a cell box (inclusive min, exclusive max).
    pub fn add_source(&mut self, min: [usize; 3], max: [usize; 3], density: f32, temperature: f32, velocity: Vec3) {
        for k in min[2]..max[2].min(self.res[2]) {
            for j in min[1]..max[1].min(self.res[1]) {
                for i in min[0]..max[0].min(self.res[0]) {
                    let c = self.idx(i, j, k);
                    self.density[c] += density;
                    self.temperature[c] = self.temperature[c].max(temperature);
                    self.velocity[c] += velocity;
                }
            }
        }
    }
    fn sample<T: Copy + Default + std::ops::Add<Output = T> + std::ops::Mul<f32, Output = T>>(&self, f: &[T], p: [f32; 3]) -> T {
        let mut base = [0usize; 3];
        let mut fr = [0f32; 3];
        for a in 0..3 {
            let x = p[a].clamp(0.0, (self.res[a] - 1) as f32);
            let b = (x.floor() as usize).min(self.res[a].saturating_sub(2));
            base[a] = b;
            fr[a] = if self.res[a] > 1 { x - b as f32 } else { 0.0 };
        }
        let mut acc = T::default();
        for corner in 0..8 {
            let o = [corner & 1, (corner >> 1) & 1, (corner >> 2) & 1];
            let mut w = 1.0;
            let mut ix = [0usize; 3];
            for a in 0..3 {
                ix[a] = (base[a] + o[a]).min(self.res[a] - 1);
                w *= if o[a] == 1 { fr[a] } else { 1.0 - fr[a] };
            }
            acc = acc + f[self.idx(ix[0], ix[1], ix[2])] * w;
        }
        acc
    }
    /// One step: buoyancy, semi-Lagrangian advection, dissipation, cooling, closed borders.
    pub fn step(&mut self, dt: f32) {
        let [nx, ny, nz] = self.res;
        for c in 0..self.density.len() {
            let lift = self.buoyancy * self.temperature[c] - self.density_weight * self.density[c];
            self.velocity[c].y += lift * dt;
        }
        if self.pressure_iterations > 0 {
            self.project(self.pressure_iterations);
        }
        let inv = dt / self.cell;
        let (mut d2, mut t2, mut v2) = (self.density.clone(), self.temperature.clone(), self.velocity.clone());
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let c = self.idx(i, j, k);
                    let v = self.velocity[c];
                    let p = [i as f32 - v.x * inv, j as f32 - v.y * inv, k as f32 - v.z * inv];
                    d2[c] = self.sample(&self.density, p);
                    t2[c] = self.sample(&self.temperature, p);
                    v2[c] = self.sample(&self.velocity, p);
                }
            }
        }
        let keep = (1.0 - self.dissipation * dt).max(0.0);
        let cool = (1.0 - self.cooling * dt).max(0.0);
        for c in 0..d2.len() {
            d2[c] = (d2[c] * keep).max(0.0);
            t2[c] = (t2[c] * cool).max(0.0);
        }
        // Bounded region: no flow through the walls.
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let c = self.idx(i, j, k);
                    if i == 0 || i + 1 == nx { v2[c].x = 0.0; }
                    if j == 0 || j + 1 == ny { v2[c].y = 0.0; }
                    if k == 0 || k + 1 == nz { v2[c].z = 0.0; }
                }
            }
        }
        self.density = d2;
        self.temperature = t2;
        self.velocity = v2;
        if self.pressure_iterations > 0 {
            self.project(self.pressure_iterations);
        }
    }
    /// Staggered face velocities averaged from cell centers; wall faces are zero.
    fn faces(&self) -> [Vec<f32>; 3] {
        let [nx, ny, nz] = self.res;
        let mut f = [vec![0.0; (nx + 1) * ny * nz], vec![0.0; nx * (ny + 1) * nz], vec![0.0; nx * ny * (nz + 1)]];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let v = self.velocity[self.idx(i, j, k)];
                    if i > 0 { f[0][(k * ny + j) * (nx + 1) + i] = 0.5 * (v.x + self.velocity[self.idx(i - 1, j, k)].x); }
                    if j > 0 { f[1][(k * (ny + 1) + j) * nx + i] = 0.5 * (v.y + self.velocity[self.idx(i, j - 1, k)].y); }
                    if k > 0 { f[2][(k * ny + j) * nx + i] = 0.5 * (v.z + self.velocity[self.idx(i, j, k - 1)].z); }
                }
            }
        }
        f
    }
    fn face_div(&self, f: &[Vec<f32>; 3]) -> Vec<f32> {
        let [nx, ny, nz] = self.res;
        let mut d = vec![0.0; nx * ny * nz];
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let u = |ii: usize| f[0][(k * ny + j) * (nx + 1) + ii];
                    let v = |jj: usize| f[1][(k * (ny + 1) + jj) * nx + i];
                    let w = |kk: usize| f[2][(kk * ny + j) * nx + i];
                    d[self.idx(i, j, k)] = (u(i + 1) - u(i) + v(j + 1) - v(j) + w(k + 1) - w(k)) / self.cell;
                }
            }
        }
        d
    }
    /// Max |divergence| of the current velocity (staggered estimate, closed walls).
    pub fn max_divergence(&self) -> f32 {
        self.face_div(&self.faces()).iter().fold(0.0, |a, b| a.max(b.abs()))
    }
    /// Pressure projection (SOR Gauss-Seidel, Neumann walls). Returns max |div| (before, after)
    /// on the staggered face field; centers are then rebuilt by averaging faces.
    pub fn project(&mut self, iterations: usize) -> (f32, f32) {
        let [nx, ny, nz] = self.res;
        let h = self.cell;
        let mut f = self.faces();
        let div = self.face_div(&f);
        let before = div.iter().fold(0.0f32, |a, b| a.max(b.abs()));
        let mut p = vec![0.0f32; div.len()];
        let omega = 1.7;
        for _ in 0..iterations {
            for k in 0..nz {
                for j in 0..ny {
                    for i in 0..nx {
                        let c = self.idx(i, j, k);
                        let (mut sum, mut cnt) = (0.0f32, 0.0f32);
                        if i > 0 { sum += p[c - 1]; cnt += 1.0; }
                        if i + 1 < nx { sum += p[c + 1]; cnt += 1.0; }
                        if j > 0 { sum += p[c - nx]; cnt += 1.0; }
                        if j + 1 < ny { sum += p[c + nx]; cnt += 1.0; }
                        if k > 0 { sum += p[c - nx * ny]; cnt += 1.0; }
                        if k + 1 < nz { sum += p[c + nx * ny]; cnt += 1.0; }
                        if cnt == 0.0 { continue; }
                        let gs = (sum - h * h * div[c]) / cnt;
                        p[c] += omega * (gs - p[c]);
                    }
                }
            }
        }
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let c = self.idx(i, j, k);
                    if i > 0 { f[0][(k * ny + j) * (nx + 1) + i] -= (p[c] - p[c - 1]) / h; }
                    if j > 0 { f[1][(k * (ny + 1) + j) * nx + i] -= (p[c] - p[c - nx]) / h; }
                    if k > 0 { f[2][(k * ny + j) * nx + i] -= (p[c] - p[c - nx * ny]) / h; }
                }
            }
        }
        let after = self.face_div(&f).iter().fold(0.0f32, |a, b| a.max(b.abs()));
        for k in 0..nz {
            for j in 0..ny {
                for i in 0..nx {
                    let c = self.idx(i, j, k);
                    self.velocity[c] = Vec3::new(
                        0.5 * (f[0][(k * ny + j) * (nx + 1) + i] + f[0][(k * ny + j) * (nx + 1) + i + 1]),
                        0.5 * (f[1][(k * (ny + 1) + j) * nx + i] + f[1][(k * (ny + 1) + j + 1) * nx + i]),
                        0.5 * (f[2][(k * ny + j) * nx + i] + f[2][((k + 1) * ny + j) * nx + i]),
                    );
                }
            }
        }
        (before, after)
    }
    /// Perspective ray-marched capture (world-space camera).
    pub fn capture_perspective(&self, cam: &PerspectiveCamera) -> RgbaImage {
        let fwd = (cam.target - cam.eye).normalize();
        let right = fwd.cross(cam.up).normalize();
        let up = right.cross(fwd);
        let tan = (cam.fov_y_deg.to_radians() * 0.5).tan();
        let aspect = cam.width as f32 / cam.height.max(1) as f32;
        let lo = self.origin;
        let hi = self.origin + Vec3::new(self.res[0] as f32, self.res[1] as f32, self.res[2] as f32) * self.cell;
        let steps = cam.steps.max(1);
        let mut img = RgbaImage::new(cam.width, cam.height);
        for py in 0..cam.height {
            for px in 0..cam.width {
                let sx = ((px as f32 + 0.5) / cam.width as f32 * 2.0 - 1.0) * tan * aspect;
                let sy = (1.0 - (py as f32 + 0.5) / cam.height as f32 * 2.0) * tan;
                let dir = (fwd + right * sx + up * sy).normalize();
                // Slab test against the grid box.
                let (mut t0, mut t1) = (0.0f32, f32::MAX);
                for (o, d, a, b) in [(cam.eye.x, dir.x, lo.x, hi.x), (cam.eye.y, dir.y, lo.y, hi.y), (cam.eye.z, dir.z, lo.z, hi.z)] {
                    if d.abs() < 1e-9 {
                        if o < a || o > b { t1 = -1.0; }
                    } else {
                        let (ta, tb) = ((a - o) / d, (b - o) / d);
                        t0 = t0.max(ta.min(tb));
                        t1 = t1.min(ta.max(tb));
                    }
                }
                if t1 <= t0 {
                    continue;
                }
                let ds = (t1 - t0) / steps as f32;
                let (mut dsum, mut tmax) = (0.0f32, 0.0f32);
                for s in 0..steps {
                    let w = cam.eye + dir * (t0 + (s as f32 + 0.5) * ds);
                    let g = (w - lo) * (1.0 / self.cell);
                    let q = [g.x - 0.5, g.y - 0.5, g.z - 0.5];
                    dsum += self.sample(&self.density, q) * ds / self.cell;
                    tmax = tmax.max(self.sample(&self.temperature, q));
                }
                let alpha = 1.0 - (-dsum * cam.opacity * self.cell).exp();
                let fire = ((tmax - self.ignition) / self.ignition.max(1e-6)).clamp(0.0, 1.0);
                let grey = 0.6;
                let rgb = [grey + (1.0 - grey) * fire, grey + (0.5 - grey) * fire, grey * (1.0 - fire)];
                let to8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                img.set(px, py, [to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), to8(alpha.max(fire * 0.8))]);
            }
        }
        img
    }
    /// Capture with either camera kind.
    pub fn capture_with(&self, cam: &SmokeCamera) -> RgbaImage {
        match cam {
            SmokeCamera::Ortho(c) => self.capture(c),
            SmokeCamera::Perspective(c) => self.capture_perspective(c),
        }
    }
    /// Orthographic capture to RGBA (premultiplied-free; fire tints emissive orange).
    pub fn capture(&self, cam: &OrthoCamera) -> RgbaImage {
        let [nx, ny, nz] = self.res;
        let (u_n, v_n, depth) = match cam.axis {
            ViewAxis::Front => (nx, ny, nz),
            ViewAxis::Top => (nx, nz, ny),
            ViewAxis::Side => (nz, ny, nx),
        };
        let mut img = RgbaImage::new(cam.width, cam.height);
        for py in 0..cam.height {
            for px in 0..cam.width {
                let u = ((px as f32 + 0.5) / cam.width as f32 * u_n as f32) as usize;
                let v = (((cam.height - 1 - py) as f32 + 0.5) / cam.height as f32 * v_n as f32) as usize;
                let (u, v) = (u.min(u_n - 1), v.min(v_n - 1));
                let (mut dsum, mut tmax) = (0.0f32, 0.0f32);
                for d in 0..depth {
                    let c = match cam.axis {
                        ViewAxis::Front => self.idx(u, v, d),
                        ViewAxis::Top => self.idx(u, d, v),
                        ViewAxis::Side => self.idx(d, v, u),
                    };
                    dsum += self.density[c];
                    tmax = tmax.max(self.temperature[c]);
                }
                let alpha = 1.0 - (-dsum * cam.opacity * self.cell).exp();
                let fire = ((tmax - self.ignition) / self.ignition.max(1e-6)).clamp(0.0, 1.0);
                let grey = 0.6;
                let rgb = [grey + (1.0 - grey) * fire, grey + (0.5 - grey) * fire, grey * (1.0 - fire)];
                let to8 = |x: f32| (x.clamp(0.0, 1.0) * 255.0).round() as u8;
                img.set(px, py, [to8(rgb[0]), to8(rgb[1]), to8(rgb[2]), to8(alpha.max(fire * 0.8))]);
            }
        }
        img
    }
}

/// Pack equal-size frames into a grid atlas with `padding` transparent pixels around cells.
pub fn atlas(frames: &[RgbaImage], columns: u32, padding: u32) -> RgbaImage {
    if frames.is_empty() {
        return RgbaImage::new(0, 0);
    }
    let (fw, fh) = (frames[0].width, frames[0].height);
    let cols = columns.max(1);
    let rows = (frames.len() as u32).div_ceil(cols);
    let (cw, ch) = (fw + 2 * padding, fh + 2 * padding);
    let mut out = RgbaImage::new(cols * cw, rows * ch);
    for (n, f) in frames.iter().enumerate() {
        let (cx, cy) = ((n as u32 % cols) * cw + padding, (n as u32 / cols) * ch + padding);
        for y in 0..fh.min(f.height) {
            for x in 0..fw.min(f.width) {
                out.set(cx + x, cy + y, f.get(x, y));
            }
        }
    }
    out
}
