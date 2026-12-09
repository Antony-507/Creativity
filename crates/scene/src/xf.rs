//! Rigid transforms. A `CFrame` in a document is relative to the parent model
//! or part; Studio gets world ones.

use creativity_core::{CFrame, Vector3};
pub use glam::{EulerRot, Mat3, Mat4, Quat, Vec2, Vec3, Vec4};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Xf {
    pub p: Vec3,
    pub q: Quat,
}

impl Xf {
    pub const ID: Xf = Xf { p: Vec3::ZERO, q: Quat::IDENTITY };
    pub fn at(p: Vec3) -> Self {
        Self { p, q: Quat::IDENTITY }
    }
    pub fn new(p: Vec3, q: Quat) -> Self {
        Self { p, q: q.normalize() }
    }
    pub fn inv(self) -> Self {
        let q = self.q.conjugate();
        Self { p: q * -self.p, q }
    }
    pub fn point(self, v: Vec3) -> Vec3 {
        self.q * v + self.p
    }
    pub fn mat(self) -> Mat4 {
        Mat4::from_rotation_translation(self.q, self.p)
    }
    /// Camera at `eye` looking along -Z at `to`.
    pub fn look(eye: Vec3, to: Vec3) -> Self {
        let f = (to - eye).try_normalize().unwrap_or(Vec3::NEG_Z);
        let up = if f.y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
        let r = f.cross(up).normalize();
        Self::new(eye, Quat::from_mat3(&Mat3::from_cols(r, r.cross(f), -f)))
    }
}

impl std::ops::Mul for Xf {
    type Output = Xf;
    fn mul(self, o: Xf) -> Xf {
        Xf::new(self.q * o.p + self.p, self.q * o.q)
    }
}

impl From<CFrame> for Xf {
    fn from(c: CFrame) -> Self {
        let q = Quat::from_xyzw(c.qx, c.qy, c.qz, c.qw);
        Self { p: Vec3::new(c.x, c.y, c.z), q: if q.length_squared() > 1e-6 { q.normalize() } else { Quat::IDENTITY } }
    }
}

impl From<Xf> for CFrame {
    /// Rounded below what matters in Studio; `w` is never negative.
    fn from(x: Xf) -> Self {
        let q = if x.q.w < 0.0 { -x.q } else { x.q }.normalize();
        let (q, p) = (clean(q.into(), 1e7), clean(x.p.to_array(), 1e5));
        CFrame { x: p[0], y: p[1], z: p[2], qx: q[0], qy: q[1], qz: q[2], qw: q[3] }
    }
}

fn clean<const N: usize>(v: [f32; N], k: f64) -> [f32; N] {
    v.map(|x| ((x as f64 * k).round() / k) as f32 + 0.0)
}

pub fn v3(v: Vector3) -> Vec3 {
    Vec3::new(v.x, v.y, v.z)
}

pub fn vector3(v: Vec3) -> Vector3 {
    let [x, y, z] = clean(v.to_array(), 1e5);
    Vector3 { x, y, z }
}

/// Degrees around Y, X and Z, in the order Studio shows as Orientation.
pub fn to_euler(c: CFrame) -> [f32; 3] {
    let (y, x, z) = Xf::from(c).q.to_euler(glam::EulerRot::YXZ);
    clean([x, y, z].map(f32::to_degrees), 1e3)
}

pub fn from_euler(p: [f32; 3], deg: [f32; 3]) -> CFrame {
    let [x, y, z] = deg.map(f32::to_radians);
    Xf::new(p.into(), Quat::from_euler(glam::EulerRot::YXZ, y, x, z)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composes_inverts_and_round_trips() {
        let a = Xf::new(Vec3::new(1.0, 2.0, 3.0), Quat::from_euler(glam::EulerRot::YXZ, 0.3, -1.1, 2.0));
        let b = Xf::new(Vec3::new(-4.0, 0.5, 9.0), Quat::from_rotation_z(2.9));
        let p = Vec3::new(7.0, -3.0, 1.0);
        assert!((a * b).point(p).abs_diff_eq(a.point(b.point(p)), 1e-4));
        assert!((a * a.inv()).point(p).abs_diff_eq(p, 1e-4));
        let c = CFrame::from(a);
        assert!(c.qw >= 0.0);
        assert!(Xf::from(c).point(p).abs_diff_eq(a.point(p), 1e-4));
        let e = to_euler(c);
        let back = from_euler([c.x, c.y, c.z], e);
        assert!(Xf::from(back).point(p).abs_diff_eq(a.point(p), 1e-3));
        let cam = Xf::look(Vec3::new(5.0, 5.0, 5.0), Vec3::ZERO);
        assert!((cam.q * Vec3::NEG_Z).abs_diff_eq(Vec3::splat(-1.0).normalize(), 1e-5));
    }
}
