//! Mesh construction and the non-destructive modifiers.

use crate::mesh::Mesh;
use glam::{Vec2, Vec3};
use std::collections::HashMap;

impl Mesh {
    pub fn pos(&self, i: u32) -> Vec3 {
        self.positions[i as usize].into()
    }

    pub fn size(&self) -> Vec3 {
        self.bounds().map_or(Vec3::ZERO, |(lo, hi)| Vec3::from(hi) - Vec3::from(lo))
    }

    /// Move the box center to the origin; returns where it was.
    pub fn recenter(&mut self) -> Vec3 {
        let Some((lo, hi)) = self.bounds() else {
            return Vec3::ZERO;
        };
        let c = (Vec3::from(lo) + Vec3::from(hi)) / 2.0;
        for p in &mut self.positions {
            *p = (Vec3::from(*p) - c).to_array();
        }
        for b in self.skin.iter_mut().flat_map(|s| &mut s.bones) {
            b.bind.p -= c;
        }
        c
    }

    /// Geometry under a linear map. Mirrored maps keep the faces pointing out.
    pub fn transform(&mut self, m: glam::Mat3) {
        for p in &mut self.positions {
            *p = (m * Vec3::from(*p)).to_array();
        }
        let n = m.inverse().transpose();
        for v in &mut self.normals {
            let t = n * Vec3::from(*v);
            *v = t.try_normalize().unwrap_or(Vec3::Y).to_array();
        }
        if m.determinant() < 0.0 {
            self.triangles.iter_mut().for_each(|t| t.swap(1, 2));
        }
    }

    pub fn flip(&mut self) {
        self.triangles.iter_mut().for_each(|t| t.swap(1, 2));
        self.normals.iter_mut().flatten().for_each(|n| *n = -*n);
    }

    pub fn face_normal(&self, t: [u32; 3]) -> Vec3 {
        let [a, b, c] = t.map(|i| self.pos(i));
        (b - a).cross(c - a).normalize_or_zero()
    }

    /// Faces with no area, and vertices nothing uses.
    pub fn clean(&mut self) {
        let keep: Vec<bool> = (0..self.triangles.len()).map(|f| !self.is_degenerate(f)).collect();
        let mut k = keep.iter();
        self.triangles.retain(|_| *k.next().unwrap());
        self.compact();
    }

    pub fn compact(&mut self) {
        let mut new = vec![u32::MAX; self.positions.len()];
        let mut order = Vec::new();
        for i in self.triangles.iter_mut().flatten() {
            let n = &mut new[*i as usize];
            if *n == u32::MAX {
                *n = order.len() as u32;
                order.push(*i as usize);
            }
            *i = *n;
        }
        self.positions = order.iter().map(|i| self.positions[*i]).collect();
        if !self.normals.is_empty() {
            self.normals = order.iter().map(|i| self.normals[*i]).collect();
        }
        if !self.uvs.is_empty() {
            self.uvs = order.iter().map(|i| self.uvs[*i]).collect();
        }
    }

    /// Rebuild from one vertex per corner, sharing the equal ones.
    fn with_corners(&self, normals: Option<Vec<Vec3>>, uvs: Option<Vec<Vec2>>) -> Mesh {
        let mut m = Mesh { name: self.name.clone(), material: self.material.clone(), ..Mesh::default() };
        let mut seen: HashMap<[u32; 8], u32> = HashMap::new();
        for (f, t) in self.triangles.iter().enumerate() {
            m.triangles.push(std::array::from_fn(|k| {
                let (c, i) = (f * 3 + k, t[k] as usize);
                let p = self.positions[i];
                let n = normals.as_ref().map(|n| n[c].to_array()).or_else(|| self.normals.get(i).copied());
                let u = uvs.as_ref().map(|u| u[c].to_array()).or_else(|| self.uvs.get(i).copied());
                let b = |x: Option<f32>| (x.unwrap_or(0.0) + 0.0).to_bits();
                let key = [b(Some(p[0])), b(Some(p[1])), b(Some(p[2])), b(n.map(|n| n[0])), b(n.map(|n| n[1])), b(n.map(|n| n[2])), b(u.map(|u| u[0])), b(u.map(|u| u[1]))];
                *seen.entry(key).or_insert_with(|| {
                    m.positions.push(p);
                    m.normals.extend(n);
                    m.uvs.extend(u);
                    m.positions.len() as u32 - 1
                })
            }));
        }
        m
    }

    /// Normals shared by faces at less than `degrees` from each other.
    pub fn smooth(&self, degrees: f32) -> Mesh {
        let cos = degrees.to_radians().cos() - 1e-4;
        let faces: Vec<Vec3> = self.triangles.iter().map(|t| self.face_normal(*t)).collect();
        let mut at: HashMap<[u32; 3], Vec<usize>> = HashMap::new();
        let key = |p: [f32; 3]| p.map(|x| (x + 0.0).to_bits());
        for (f, t) in self.triangles.iter().enumerate() {
            for i in t {
                at.entry(key(self.positions[*i as usize])).or_default().push(f);
            }
        }
        let mut out = Vec::with_capacity(faces.len() * 3);
        for (f, t) in self.triangles.iter().enumerate() {
            for i in t {
                let sum: Vec3 = at[&key(self.positions[*i as usize])].iter().map(|g| faces[*g]).filter(|n| n.dot(faces[f]) >= cos).sum();
                out.push(sum.try_normalize().unwrap_or(faces[f].try_normalize().unwrap_or(Vec3::Y)));
            }
        }
        self.with_corners(Some(out), None)
    }

    /// Box projection, one UV unit every `studs`.
    pub fn box_uv(&self, studs: f32) -> Mesh {
        let mut uv = Vec::with_capacity(self.triangles.len() * 3);
        for t in &self.triangles {
            let n = self.face_normal(*t).abs();
            for i in t {
                let p = self.pos(*i);
                uv.push(
                    if n.x >= n.y && n.x >= n.z {
                        Vec2::new(p.z, -p.y)
                    } else if n.y >= n.z {
                        Vec2::new(p.x, p.z)
                    } else {
                        Vec2::new(p.x, -p.y)
                    } / studs,
                );
            }
        }
        self.with_corners(None, Some(uv))
    }

    /// Keep about `ratio` of the triangles. UV and normal seams are respected,
    /// so it may stop earlier; it never makes the mesh larger.
    pub fn simplify(&self, ratio: f32) -> Mesh {
        let target = ((self.triangles.len() as f32 * ratio) as usize).max(4) * 3;
        let idx: Vec<u32> = self.triangles.iter().flatten().copied().collect();
        if idx.len() <= target {
            return self.clone();
        }
        let bytes: Vec<u8> = self.positions.iter().flatten().flat_map(|f| f.to_le_bytes()).collect();
        let Ok(v) = meshopt::VertexDataAdapter::new(&bytes, 12, 0) else {
            return self.clone();
        };
        let out = meshopt::simplify(&idx, &v, target, 0.5, meshopt::SimplifyOptions::None, None);
        let mut m = Mesh { triangles: out.as_chunks().0.to_vec(), ..self.clone() };
        if m.triangles.is_empty() {
            return self.clone();
        }
        m.compact();
        m
    }

    /// Pull `faces` out by `distance` along their mean normal (a negative
    /// distance pushes them in). Walls close the edges between the moved faces
    /// and the rest, so a closed mesh stays closed. Returns a new mesh.
    pub fn extrude_faces(&self, faces: &[usize], distance: f32) -> Result<Mesh, String> {
        if self.skin.is_some() {
            return Err("una malla con huesos no se puede extruir".into());
        }
        let mut sel: Vec<usize> = faces.to_vec();
        sel.sort_unstable();
        sel.dedup();
        if sel.is_empty() {
            return Err("no hay caras elegidas".into());
        }
        if let Some(f) = sel.iter().find(|f| **f >= self.triangles.len()) {
            return Err(format!("la cara {f} no existe (la malla tiene {})", self.triangles.len()));
        }
        let dir = sel.iter().map(|f| self.face_normal(self.triangles[*f])).sum::<Vec3>().try_normalize().ok_or("las caras elegidas se anulan entre sí")?;
        let off = dir * distance;
        let mut m = self.clone();
        // Corners of the moved faces are new vertices, so the faces around stay where they are.
        let mut moved: HashMap<u32, u32> = HashMap::new();
        for f in &sel {
            for i in self.triangles[*f] {
                moved.entry(i).or_insert_with(|| {
                    let n = m.positions.len() as u32;
                    m.positions.push((self.pos(i) + off).to_array());
                    if !self.normals.is_empty() {
                        m.normals.push(self.normals[i as usize]);
                    }
                    if !self.uvs.is_empty() {
                        m.uvs.push(self.uvs[i as usize]);
                    }
                    n
                });
            }
            m.triangles[*f] = self.triangles[*f].map(|i| moved[&i]);
        }
        // Edges used once among the chosen faces are the border: each gets a wall.
        let cell = self.bounds().map_or(1.0, |(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f32::max) * 1e-5).max(1e-12);
        let key = |i: u32| self.positions[i as usize].map(|x| (x / cell).round() as i64);
        let mut count: HashMap<([i64; 3], [i64; 3]), usize> = HashMap::new();
        for f in &sel {
            let t = self.triangles[*f];
            for k in 0..3 {
                let (a, b) = (key(t[k]), key(t[(k + 1) % 3]));
                *count.entry((a.min(b), a.max(b))).or_default() += 1;
            }
        }
        for f in &sel {
            let t = self.triangles[*f];
            for k in 0..3 {
                let (ia, ib) = (t[k], t[(k + 1) % 3]);
                let (a, b) = (key(ia), key(ib));
                if count[&(a.min(b), a.max(b))] != 1 {
                    continue;
                }
                let (pa, pb) = (self.pos(ia), self.pos(ib));
                let c = [pa, pb, pb + off, pa + off];
                let n = (pb - pa).cross(off).normalize_or_zero();
                let base = m.positions.len() as u32;
                m.positions.extend(c.map(|p| p.to_array()));
                if !self.normals.is_empty() {
                    m.normals.extend([n.to_array(); 4]);
                }
                if !self.uvs.is_empty() {
                    m.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
                }
                m.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
            }
        }
        Ok(m)
    }

    /// The other mesh's skin is not kept.
    pub fn append(&mut self, o: &Mesh) {
        self.skin = None;
        let base = self.positions.len() as u32;
        self.positions.extend(&o.positions);
        self.normals.extend(&o.normals);
        self.uvs.extend(&o.uvs);
        self.triangles.extend(o.triangles.iter().map(|t| t.map(|i| i + base)));
    }

    fn quad(&mut self, c: [Vec3; 4]) {
        let b = self.positions.len() as u32;
        let n = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or_zero();
        self.positions.extend(c.map(|p| p.to_array()));
        self.normals.extend([n.to_array(); 4]);
        self.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]]);
        self.triangles.extend([[b, b + 1, b + 2], [b, b + 2, b + 3]]);
    }

    fn tri(&mut self, c: [Vec3; 3]) {
        let b = self.positions.len() as u32;
        let n = (c[1] - c[0]).cross(c[2] - c[0]).normalize_or_zero();
        self.positions.extend(c.map(|p| p.to_array()));
        self.normals.extend([n.to_array(); 3]);
        self.uvs.extend([[0.0, 1.0], [1.0, 1.0], [1.0, 0.0]]);
        self.triangles.push([b, b + 1, b + 2]);
    }
}

/// Roblox part shapes in a unit box.
pub fn primitive(shape: &str) -> Mesh {
    let mut m = Mesh { name: shape.into(), ..Mesh::default() };
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) * 0.5;
    match shape {
        "Ball" => {
            let (rows, cols) = (16u32, 32u32);
            for i in 0..=rows {
                let (s, c) = if i == rows { (0.0, -1.0) } else { (std::f32::consts::PI * i as f32 / rows as f32).sin_cos() };
                for j in 0..=cols {
                    let (sa, ca) = (std::f32::consts::TAU * (j % cols) as f32 / cols as f32).sin_cos();
                    let n = [s * ca, c, -s * sa];
                    m.positions.push(n.map(|x| x * 0.5));
                    m.normals.push(n);
                    m.uvs.push([j as f32 / cols as f32, i as f32 / rows as f32]);
                }
            }
            for i in 0..rows {
                for j in 0..cols {
                    let a = i * (cols + 1) + j;
                    let b = a + cols + 1;
                    if i > 0 {
                        m.triangles.push([a, b, a + 1]);
                    }
                    if i + 1 < rows {
                        m.triangles.push([a + 1, b, b + 1]);
                    }
                }
            }
        }
        // Roblox cylinders lie along X.
        "Cylinder" => {
            let n = 32u32;
            let ring = |x: f32, i: u32| {
                let (s, c) = (std::f32::consts::TAU * (i % n) as f32 / n as f32).sin_cos();
                (Vec3::new(x, c * 0.5, s * 0.5), Vec3::new(0.0, c, s))
            };
            for i in 0..=n {
                for x in [-0.5, 0.5] {
                    let (p, nn) = ring(x, i);
                    m.positions.push(p.to_array());
                    m.normals.push(nn.to_array());
                    m.uvs.push([i as f32 / n as f32, x + 0.5]);
                }
            }
            for i in 0..n {
                let a = i * 2;
                m.triangles.extend([[a, a + 3, a + 1], [a, a + 2, a + 3]]);
            }
            for x in [-0.5f32, 0.5] {
                let b = m.positions.len() as u32;
                for i in 0..n {
                    let (p, _) = ring(x, i);
                    m.positions.push(p.to_array());
                    m.normals.push([x.signum(), 0.0, 0.0]);
                    m.uvs.push([p.z + 0.5, 0.5 - p.y]);
                }
                for i in 1..n - 1 {
                    m.triangles.push(if x > 0.0 { [b, b + i, b + i + 1] } else { [b, b + i + 1, b + i] });
                }
            }
        }
        // Slope rises towards +Z.
        "Wedge" => {
            m.quad([v(-1., -1., -1.), v(1., -1., -1.), v(1., -1., 1.), v(-1., -1., 1.)]);
            m.quad([v(-1., -1., 1.), v(1., -1., 1.), v(1., 1., 1.), v(-1., 1., 1.)]);
            m.quad([v(1., -1., -1.), v(-1., -1., -1.), v(-1., 1., 1.), v(1., 1., 1.)]);
            m.tri([v(-1., -1., -1.), v(-1., -1., 1.), v(-1., 1., 1.)]);
            m.tri([v(1., -1., 1.), v(1., -1., -1.), v(1., 1., 1.)]);
        }
        _ => {
            m.quad([v(-1., -1., 1.), v(1., -1., 1.), v(1., 1., 1.), v(-1., 1., 1.)]);
            m.quad([v(1., -1., -1.), v(-1., -1., -1.), v(-1., 1., -1.), v(1., 1., -1.)]);
            m.quad([v(1., -1., 1.), v(1., -1., -1.), v(1., 1., -1.), v(1., 1., 1.)]);
            m.quad([v(-1., -1., -1.), v(-1., -1., 1.), v(-1., 1., 1.), v(-1., 1., -1.)]);
            m.quad([v(-1., 1., 1.), v(1., 1., 1.), v(1., 1., -1.), v(-1., 1., -1.)]);
            m.quad([v(-1., -1., -1.), v(1., -1., -1.), v(1., -1., 1.), v(-1., -1., 1.)]);
        }
    }
    m
}

/// A face and its holes, extruded along Z around 0 with rounded-off corners
/// of `bevel`. Outer contours run counter-clockwise (Y up), holes clockwise.
pub fn extrude(contours: &[Vec<[f64; 2]>], depth: f32, bevel: f32) -> Result<Mesh, String> {
    let (outer, holes) = contours.split_first().ok_or("el contorno está vacío")?;
    let mut flat: Vec<f64> = outer.iter().flatten().copied().collect();
    let mut starts = Vec::new();
    for h in holes {
        starts.push(flat.len() / 2);
        flat.extend(h.iter().flatten());
    }
    let tri = earcutr::earcut(&flat, &starts, 2).map_err(|e| format!("no se puede triangular: {e:?}"))?;
    if tri.is_empty() {
        return Err("el contorno no encierra ningún área".into());
    }
    let pts: Vec<Vec2> = flat.as_chunks::<2>().0.iter().map(|p| Vec2::new(p[0] as f32, p[1] as f32)).collect();
    // Inset of every point for the bevel, limited so thin shapes do not fold.
    let mut inset = pts.clone();
    let mut begin = 0;
    let mut out = Vec::with_capacity(pts.len());
    let (lo, hi) = pts.iter().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
    let b = bevel.min(depth * 0.49).min((hi - lo).min_element() * 0.2).max(0.0);
    for c in contours {
        let n = c.len();
        for i in 0..n {
            let p = |k: usize| pts[begin + k % n];
            let (prev, cur, next) = (p(i + n - 1), p(i), p(i + 1));
            let nl = |a: Vec2, b: Vec2| (b - a).normalize_or_zero().perp();
            let (n0, n1) = (nl(prev, cur), nl(cur, next));
            let m = (n0 + n1).normalize_or_zero();
            let reach = ((cur - prev).length().min((next - cur).length()) * 0.45).max(1e-5);
            inset[begin + i] = cur + m * (b / m.dot(n0).max(0.35)).min(if n0.dot(n1) > 0.9 { b } else { reach.max(b.min(reach)) });
            out.push(-m);
        }
        begin += n;
    }
    let mut m = Mesh::default();
    let h = depth / 2.0;
    let span = (hi - lo).max(Vec2::splat(1e-6));
    let uv = |p: Vec2| [(p.x - lo.x) / span.x, 1.0 - (p.y - lo.y) / span.y];
    let ring = if b > 0.0 { &inset } else { &pts };
    for z in [h, -h] {
        let base = m.positions.len() as u32;
        for p in ring {
            m.positions.push([p.x, p.y, z]);
            m.normals.push([0.0, 0.0, z.signum()]);
            m.uvs.push(uv(*p));
        }
        for t in tri.as_chunks::<3>().0 {
            let [x, y, w] = [t[0] as u32 + base, t[1] as u32 + base, t[2] as u32 + base];
            let up = (pts[t[1]] - pts[t[0]]).perp_dot(pts[t[2]] - pts[t[0]]) > 0.0;
            m.triangles.push(if up == (z > 0.0) { [x, y, w] } else { [x, w, y] });
        }
    }
    let mut begin = 0;
    for c in contours {
        let n = c.len();
        for i in 0..n {
            let (a, d) = (begin + i, begin + (i + 1) % n);
            let mut band = |a0: Vec2, d0: Vec2, z0: f32, a1: Vec2, d1: Vec2, z1: f32| {
                let k = m.positions.len() as u32;
                let face = [Vec3::new(a0.x, a0.y, z0), Vec3::new(d0.x, d0.y, z0), Vec3::new(d1.x, d1.y, z1), Vec3::new(a1.x, a1.y, z1)];
                let nn = (face[1] - face[0]).cross(face[2] - face[0]).normalize_or_zero();
                // Gentle corners (curves) share normals; sharp ones stay crisp.
                for (j, v) in face.iter().enumerate() {
                    let o = out[if j == 0 || j == 3 { a } else { d }];
                    let soft = Vec3::new(o.x, o.y, nn.z).normalize_or_zero();
                    m.normals.push(if soft.dot(nn) > 0.9 { soft } else { nn }.to_array());
                    m.positions.push(v.to_array());
                    m.uvs.push(uv(v.truncate()));
                }
                m.triangles.extend([[k, k + 1, k + 2], [k, k + 2, k + 3]]);
            };
            if b > 0.0 {
                band(pts[a], pts[d], h - b, inset[a], inset[d], h);
                band(pts[a], pts[d], b - h, pts[a], pts[d], h - b);
                band(inset[a], inset[d], -h, pts[a], pts[d], b - h);
            } else {
                band(pts[a], pts[d], -h, pts[a], pts[d], h);
            }
        }
        begin += n;
    }
    Ok(m)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mesh::Issue;

    /// Signed volume: positive when the faces point out.
    pub fn volume(m: &Mesh) -> f32 {
        m.triangles.iter().map(|t| m.pos(t[0]).dot(m.pos(t[1]).cross(m.pos(t[2]))) / 6.0).sum()
    }

    fn solid(m: &Mesh, expect: f32, tol: f32) {
        assert!(m.diagnose().iter().all(|f| f.issue != Issue::OpenEdges && f.issue != Issue::Degenerate), "{:?}", m.diagnose());
        assert!((volume(m) - expect).abs() < tol, "{} {}", m.name, volume(m));
        for t in &m.triangles {
            let n: Vec3 = t.iter().map(|i| Vec3::from(m.normals[*i as usize])).sum();
            assert!(n.dot(m.face_normal(*t)) > 0.0, "{}: normal against its face", m.name);
        }
    }

    #[test]
    fn primitives_are_closed_and_face_outwards() {
        solid(&primitive("Block"), 1.0, 1e-4);
        solid(&primitive("Wedge"), 0.5, 1e-4);
        solid(&primitive("Cylinder"), 0.785, 0.02);
        solid(&primitive("Ball"), std::f32::consts::FRAC_PI_6, 0.02);
        for s in creativity_graphics::spatial::SHAPES {
            assert!(primitive(s).size().abs_diff_eq(Vec3::ONE, 1e-3), "{s}");
        }
    }

    #[test]
    fn extrudes_holes_and_bevels() {
        let sq = |r: f64, cw: bool| {
            let mut v = vec![[-r, -r], [r, -r], [r, r], [-r, r]];
            if cw {
                v.reverse();
            }
            v
        };
        let m = extrude(&[sq(2.0, false), sq(1.0, true)], 0.5, 0.0).unwrap();
        solid(&m, 6.0, 1e-3);
        let b = extrude(&[sq(2.0, false), sq(1.0, true)], 0.5, 0.1).unwrap();
        solid(&b, 5.76, 1e-3);
        assert!(b.size().abs_diff_eq(Vec3::new(4.0, 4.0, 0.5), 1e-4));
        assert!(extrude(&[vec![[0.0, 0.0], [1.0, 0.0], [2.0, 0.0]]], 1.0, 0.0).is_err());
    }

    #[test]
    fn extruding_faces_keeps_the_mesh_closed() {
        let cube = primitive("Block");
        let top: Vec<usize> = (0..cube.triangles.len()).filter(|f| cube.face_normal(cube.triangles[*f]).y > 0.9).collect();
        assert_eq!(top.len(), 2);
        let up = cube.extrude_faces(&top, 1.0).unwrap();
        solid(&up, 2.0, 1e-4);
        assert!(up.size().abs_diff_eq(Vec3::new(1.0, 2.0, 1.0), 1e-4));
        assert_eq!(cube, primitive("Block"), "the source is not modified");
        let down = cube.extrude_faces(&top, -0.25).unwrap();
        assert!((volume(&down) - 0.75).abs() < 1e-4);
        assert!(cube.extrude_faces(&[], 1.0).is_err());
        assert!(cube.extrude_faces(&[99], 1.0).is_err());
    }

    #[test]
    fn modifiers() {
        let ball = primitive("Ball");
        let s = ball.simplify(0.3);
        assert!(s.triangles.len() < ball.triangles.len() / 2 && s.triangles.len() > 50, "{}", s.triangles.len());
        assert_eq!(s.normals.len(), s.positions.len());
        let mut f = ball.clone();
        f.flip();
        assert!(volume(&f) < 0.0);
        let mut mir = ball.clone();
        mir.transform(glam::Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0)));
        solid(&mir, std::f32::consts::FRAC_PI_6, 0.02);
        let mut cube = primitive("Block");
        cube.normals.clear();
        assert_eq!(cube.smooth(30.0).positions.len(), 24, "cube corners stay sharp");
        let round = Mesh { uvs: vec![], ..cube }.smooth(180.0);
        assert_eq!(round.positions.len(), 8);
        let uv = round.box_uv(1.0);
        assert!(uv.uvs.len() == uv.positions.len() && uv.diagnose().is_empty());
    }
}
