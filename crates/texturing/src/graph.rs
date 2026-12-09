//! Node materials: a graph of generators and filters evaluated on the CPU to
//! tileable PBR maps (base colour, roughness, metallic, height and the normal
//! map made from it), like Blender's shader nodes or a material designer.
//!
//! Every socket carries a colour; a single value is a grey colour, and a node
//! that wants a value takes the colour's brightness. Generators repeat across
//! the edges so the maps tile.

use crate::png::{encode_png, PngColor};
use crate::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

pub type Rgb = [f32; 3];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Kind {
    /// A flat colour (linear).
    Color { rgb: Rgb },
    /// A flat value.
    Value { v: f32 },
    /// Smooth noise in octaves; `scale` is how many blobs fit across.
    Noise { scale: f32, octaves: u32, seed: u32 },
    /// Distance to the nearest of scattered points: stones, cells, scales.
    Cells { scale: f32, seed: u32 },
    /// White bricks, black mortar.
    Bricks { rows: u32, cols: u32, mortar: f32, offset: f32 },
    Checker { n: u32 },
    /// From black to white along the width, or the height.
    Gradient { vertical: bool },
    /// A to B by the factor.
    Mix,
    Multiply,
    /// Value 0 gives `from`, 1 gives `to`.
    Ramp { from: Rgb, to: Rgb },
    /// Stretches `low..high` to `0..1`, optionally inverted.
    Levels { low: f32, high: f32, invert: bool },
    /// What the material is.
    Output,
}

impl Kind {
    /// Names of its inputs, in order.
    pub fn inputs(&self) -> &'static [&'static str] {
        match self {
            Kind::Mix => &["A", "B", "Factor"],
            Kind::Multiply => &["A", "B"],
            Kind::Ramp { .. } | Kind::Levels { .. } => &["Valor"],
            Kind::Output => &["Color base", "Rugosidad", "Metálico", "Relieve"],
            _ => &[],
        }
    }

    /// Whether it has an output to connect.
    pub fn has_output(&self) -> bool {
        !matches!(self, Kind::Output)
    }

    pub fn label(&self) -> &'static str {
        match self {
            Kind::Color { .. } => "Color",
            Kind::Value { .. } => "Valor",
            Kind::Noise { .. } => "Ruido",
            Kind::Cells { .. } => "Celdas",
            Kind::Bricks { .. } => "Ladrillos",
            Kind::Checker { .. } => "Damero",
            Kind::Gradient { .. } => "Degradado",
            Kind::Mix => "Mezclar",
            Kind::Multiply => "Multiplicar",
            Kind::Ramp { .. } => "Rampa de color",
            Kind::Levels { .. } => "Niveles",
            Kind::Output => "Salida del material",
        }
    }

    /// Every kind a user can add, with its starting settings.
    pub fn palette() -> Vec<Kind> {
        vec![
            Kind::Color { rgb: [0.8, 0.8, 0.8] },
            Kind::Value { v: 0.5 },
            Kind::Noise { scale: 8.0, octaves: 4, seed: 1 },
            Kind::Cells { scale: 6.0, seed: 1 },
            Kind::Bricks { rows: 8, cols: 4, mortar: 0.08, offset: 0.5 },
            Kind::Checker { n: 8 },
            Kind::Gradient { vertical: false },
            Kind::Mix,
            Kind::Multiply,
            Kind::Ramp { from: [0.0; 3], to: [1.0; 3] },
            Kind::Levels { low: 0.0, high: 1.0, invert: false },
        ]
    }

    /// What an input is when nothing is connected to it.
    fn default_input(&self, i: usize) -> Rgb {
        match (self, i) {
            (Kind::Mix, 0) => [0.0; 3],
            (Kind::Mix, 1) => [1.0; 3],
            (Kind::Mix, _) => [0.5; 3],
            (Kind::Multiply, _) => [1.0; 3],
            (Kind::Output, 0) => [0.8; 3],
            (Kind::Output, 1) => [0.5; 3],
            (Kind::Output, 2) => [0.0; 3],
            (Kind::Output, _) => [0.5; 3],
            _ => [0.0; 3],
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    pub id: u32,
    pub kind: Kind,
    /// Where it sits in the editor.
    pub pos: [f32; 2],
}

/// The output of `from` goes into input `input` of `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    pub from: u32,
    pub to: u32,
    pub input: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    pub name: String,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
    /// Height units per texel of the normal map.
    #[serde(default = "default_bump")]
    pub bump: f32,
}

fn default_bump() -> f32 {
    4.0
}

/// The maps a graph gives, `size` × `size`, row by row from the top.
#[derive(Clone, Debug, PartialEq)]
pub struct Maps {
    pub size: u32,
    pub color: Vec<Rgb>,
    pub roughness: Vec<f32>,
    pub metallic: Vec<f32>,
    pub height: Vec<f32>,
    pub normal: Vec<Rgb>,
}

fn luma(c: Rgb) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

fn grey(v: f32) -> Rgb {
    [v, v, v]
}

fn lerp(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

fn hash(x: i64, y: i64, seed: u32) -> f32 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ (seed as u64).wrapping_mul(0x1656_67B1_9E37_79F9);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 40) as f32 / (1u64 << 24) as f32
}

/// Value noise that repeats every `period` cells.
fn value_noise(u: f32, v: f32, period: i64, seed: u32) -> f32 {
    let (x, y) = (u * period as f32, v * period as f32);
    let (x0, y0) = (x.floor() as i64, y.floor() as i64);
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let at = |i: i64, j: i64| hash(i.rem_euclid(period), j.rem_euclid(period), seed);
    let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * s(fx);
    let bottom = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * s(fx);
    top + (bottom - top) * s(fy)
}

fn noise(u: f32, v: f32, scale: f32, octaves: u32, seed: u32) -> f32 {
    let mut period = scale.round().max(1.0) as i64;
    let (mut sum, mut amp, mut total) = (0.0, 1.0, 0.0);
    for o in 0..octaves.clamp(1, 8) {
        sum += value_noise(u, v, period, seed.wrapping_add(o * 7919)) * amp;
        total += amp;
        amp *= 0.5;
        period *= 2;
    }
    sum / total
}

/// Distance to the nearest point, one point per cell, repeating.
fn cells(u: f32, v: f32, scale: f32, seed: u32) -> f32 {
    let p = scale.round().max(1.0) as i64;
    let (x, y) = (u * p as f32, v * p as f32);
    let (cx, cy) = (x.floor() as i64, y.floor() as i64);
    let mut best = f32::MAX;
    for j in -1..=1 {
        for i in -1..=1 {
            let (gx, gy) = (cx + i, cy + j);
            let (wx, wy) = (gx.rem_euclid(p), gy.rem_euclid(p));
            let px = gx as f32 + hash(wx, wy, seed);
            let py = gy as f32 + hash(wx, wy, seed ^ 0xA511_E9B3);
            best = best.min(((px - x).powi(2) + (py - y).powi(2)).sqrt());
        }
    }
    best.min(1.0)
}

fn bricks(u: f32, v: f32, rows: u32, cols: u32, mortar: f32, offset: f32) -> f32 {
    let (rows, cols) = (rows.max(1) as f32, cols.max(1) as f32);
    let row = (v * rows).floor();
    let shift = if row as i64 % 2 == 1 { offset } else { 0.0 };
    let fx = (u * cols + shift).rem_euclid(1.0);
    let fy = (v * rows).rem_euclid(1.0);
    // Same mortar thickness both ways, measured on the brick's height.
    let (my, mx) = (mortar / 2.0, mortar / 2.0 * cols / rows);
    if fx < mx || fx > 1.0 - mx || fy < my || fy > 1.0 - my {
        0.0
    } else {
        1.0
    }
}

impl Graph {
    /// An empty material: just its output.
    pub fn new(name: &str) -> Self {
        Graph { name: name.into(), nodes: vec![Node { id: 1, kind: Kind::Output, pos: [420.0, 120.0] }], links: Vec::new(), bump: default_bump() }
    }

    /// Red brick with grey mortar, rough, with relief.
    pub fn brick(name: &str) -> Self {
        let mut g = Graph::new(name);
        let out = g.output().unwrap();
        let b = g.add(Kind::Bricks { rows: 8, cols: 4, mortar: 0.08, offset: 0.5 }, [20.0, 40.0]);
        let n = g.add(Kind::Noise { scale: 16.0, octaves: 4, seed: 3 }, [20.0, 220.0]);
        let tint = g.add(Kind::Multiply, [200.0, 120.0]);
        let ramp = g.add(Kind::Ramp { from: [0.25, 0.24, 0.22], to: [0.45, 0.12, 0.07] }, [300.0, 40.0]);
        let rough = g.add(Kind::Levels { low: 0.0, high: 1.0, invert: true }, [300.0, 220.0]);
        for (from, to, input) in [(b, tint, 0), (n, tint, 1), (tint, ramp, 0), (ramp, out, 0), (b, rough, 0), (rough, out, 1), (tint, out, 3)] {
            g.connect(from, to, input).expect("the brick graph has no loops");
        }
        g
    }

    pub fn output(&self) -> Option<u32> {
        self.nodes.iter().find(|n| n.kind == Kind::Output).map(|n| n.id)
    }

    pub fn node(&self, id: u32) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }

    pub fn node_mut(&mut self, id: u32) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }

    pub fn add(&mut self, kind: Kind, pos: [f32; 2]) -> u32 {
        let id = self.nodes.iter().map(|n| n.id).max().unwrap_or(0) + 1;
        self.nodes.push(Node { id, kind, pos });
        id
    }

    /// Removes a node and its links. The output stays.
    pub fn remove(&mut self, id: u32) {
        if self.node(id).is_some_and(|n| n.kind == Kind::Output) {
            return;
        }
        self.nodes.retain(|n| n.id != id);
        self.links.retain(|l| l.from != id && l.to != id);
    }

    /// Whether `to` feeds, directly or not, into `from`'s inputs.
    fn reaches(&self, from: u32, to: u32) -> bool {
        let mut todo = vec![from];
        let mut seen = std::collections::HashSet::new();
        while let Some(n) = todo.pop() {
            if n == to {
                return true;
            }
            if seen.insert(n) {
                todo.extend(self.links.iter().filter(|l| l.to == n).map(|l| l.from));
            }
        }
        false
    }

    /// Connects, replacing what went into that input. Refuses loops and
    /// sockets that do not exist.
    pub fn connect(&mut self, from: u32, to: u32, input: usize) -> std::result::Result<(), String> {
        let (Some(a), Some(b)) = (self.node(from), self.node(to)) else { return Err("ese nodo no existe".into()) };
        if !a.kind.has_output() {
            return Err(format!("«{}» no tiene salida", a.kind.label()));
        }
        if input >= b.kind.inputs().len() {
            return Err(format!("«{}» no tiene esa entrada", b.kind.label()));
        }
        if from == to || self.reaches(from, to) {
            return Err("esa conexión haría un bucle".into());
        }
        self.links.retain(|l| !(l.to == to && l.input == input));
        self.links.push(Link { from, to, input });
        Ok(())
    }

    pub fn disconnect(&mut self, to: u32, input: usize) {
        self.links.retain(|l| !(l.to == to && l.input == input));
    }

    fn source(&self, to: u32, input: usize) -> Option<u32> {
        self.links.iter().find(|l| l.to == to && l.input == input).map(|l| l.from)
    }

    /// The picture one node gives, `size` × `size`.
    pub fn image(&self, id: u32, size: u32) -> Vec<Rgb> {
        let mut memo = HashMap::new();
        self.eval(id, size.max(1), &mut memo, 0);
        memo.remove(&id).unwrap_or_else(|| vec![[0.0; 3]; (size.max(1) * size.max(1)) as usize])
    }

    fn eval(&self, id: u32, size: u32, memo: &mut HashMap<u32, Vec<Rgb>>, depth: usize) {
        if memo.contains_key(&id) || depth > 256 {
            return;
        }
        let Some(node) = self.node(id) else { return };
        let n = (size * size) as usize;
        let inputs: Vec<Vec<Rgb>> = (0..node.kind.inputs().len())
            .map(|i| match self.source(id, i) {
                Some(src) => {
                    self.eval(src, size, memo, depth + 1);
                    memo.get(&src).cloned().unwrap_or_else(|| vec![node.kind.default_input(i); n])
                }
                None => vec![node.kind.default_input(i); n],
            })
            .collect();
        let uv = |p: usize| (((p as u32 % size) as f32 + 0.5) / size as f32, ((p as u32 / size) as f32 + 0.5) / size as f32);
        let out: Vec<Rgb> = (0..n)
            .map(|p| {
                let (u, v) = uv(p);
                let input = |i: usize| inputs[i][p];
                match &node.kind {
                    Kind::Color { rgb } => *rgb,
                    Kind::Value { v } => grey(*v),
                    Kind::Noise { scale, octaves, seed } => grey(noise(u, v, *scale, *octaves, *seed)),
                    Kind::Cells { scale, seed } => grey(cells(u, v, *scale, *seed)),
                    Kind::Bricks { rows, cols, mortar, offset } => grey(bricks(u, v, *rows, *cols, *mortar, *offset)),
                    Kind::Checker { n } => {
                        let k = (*n).max(1) as f32;
                        grey(((u * k).floor() + (v * k).floor()).rem_euclid(2.0))
                    }
                    Kind::Gradient { vertical } => grey(if *vertical { v } else { u }),
                    Kind::Mix => lerp(input(0), input(1), luma(input(2)).clamp(0.0, 1.0)),
                    Kind::Multiply => {
                        let (a, b) = (input(0), input(1));
                        [a[0] * b[0], a[1] * b[1], a[2] * b[2]]
                    }
                    Kind::Ramp { from, to } => lerp(*from, *to, luma(input(0)).clamp(0.0, 1.0)),
                    Kind::Levels { low, high, invert } => {
                        let t = ((luma(input(0)) - low) / (high - low).max(1e-4)).clamp(0.0, 1.0);
                        grey(if *invert { 1.0 - t } else { t })
                    }
                    Kind::Output => input(0),
                }
            })
            .collect();
        memo.insert(id, out);
    }

    /// Every map of the material.
    pub fn evaluate(&self, size: u32) -> std::result::Result<Maps, String> {
        let out = self.output().ok_or("el material no tiene nodo de salida")?;
        let size = size.max(2);
        let mut memo = HashMap::new();
        let n = (size * size) as usize;
        let channel = |i: usize, memo: &mut HashMap<u32, Vec<Rgb>>| match self.source(out, i) {
            Some(src) => {
                self.eval(src, size, memo, 0);
                memo.get(&src).cloned().unwrap_or_default()
            }
            None => vec![Kind::Output.default_input(i); n],
        };
        let color = channel(0, &mut memo);
        let roughness = channel(1, &mut memo).into_iter().map(|c| luma(c).clamp(0.0, 1.0)).collect();
        let metallic = channel(2, &mut memo).into_iter().map(|c| luma(c).clamp(0.0, 1.0)).collect();
        let height: Vec<f32> = channel(3, &mut memo).into_iter().map(|c| luma(c).clamp(0.0, 1.0)).collect();
        let normal = normals(&height, size, self.bump);
        Ok(Maps { size, color, roughness, metallic, height, normal })
    }
}

/// Tangent-space normals (OpenGL, green up), wrapping at the edges.
fn normals(h: &[f32], size: u32, strength: f32) -> Vec<Rgb> {
    let s = size as i64;
    let at = |x: i64, y: i64| h[(y.rem_euclid(s) * s + x.rem_euclid(s)) as usize];
    (0..s * s)
        .map(|p| {
            let (x, y) = (p % s, p / s);
            let dx = (at(x + 1, y) - at(x - 1, y)) * 0.5 * strength;
            // Rows grow downward, the texture's v upward.
            let dv = (at(x, y - 1) - at(x, y + 1)) * 0.5 * strength;
            let l = (dx * dx + dv * dv + 1.0).sqrt();
            [-dx / l, -dv / l, 1.0 / l]
        })
        .collect()
}

fn srgb8(c: f32) -> u8 {
    let c = c.clamp(0.0, 1.0);
    let s = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

fn byte(c: f32) -> u8 {
    (c.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

impl Maps {
    /// PNG files: `("color", …)` in sRGB, then roughness, metalness and the
    /// normal map as data.
    pub fn pngs(&self) -> Result<Vec<(&'static str, Vec<u8>)>> {
        let s = self.size;
        let color: Vec<u8> = self.color.iter().flat_map(|c| c.map(srgb8)).collect();
        let normal: Vec<u8> = self.normal.iter().flat_map(|n| n.map(|c| byte(c * 0.5 + 0.5))).collect();
        let rough: Vec<u8> = self.roughness.iter().map(|&v| byte(v)).collect();
        let metal: Vec<u8> = self.metallic.iter().map(|&v| byte(v)).collect();
        Ok(vec![
            ("color", encode_png(s, s, PngColor::Rgb, &color)?),
            ("rugosidad", encode_png(s, s, PngColor::Gray, &rough)?),
            ("metalico", encode_png(s, s, PngColor::Gray, &metal)?),
            ("normal", encode_png(s, s, PngColor::Rgb, &normal)?),
        ])
    }

    /// The base colour as sRGB RGBA bytes, for a preview.
    pub fn preview(&self) -> Vec<u8> {
        self.color.iter().flat_map(|c| [srgb8(c[0]), srgb8(c[1]), srgb8(c[2]), 255]).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generators_repeat_across_the_edges() {
        for kind in [Kind::Noise { scale: 5.0, octaves: 3, seed: 9 }, Kind::Cells { scale: 4.0, seed: 2 }, Kind::Bricks { rows: 4, cols: 2, mortar: 0.1, offset: 0.5 }] {
            let mut g = Graph::new("x");
            let id = g.add(kind.clone(), [0.0, 0.0]);
            let size = 64;
            let img = g.image(id, size);
            // The last column runs into the first as smoothly as any two neighbours.
            let jump = |a: usize, b: usize| (0..size as usize).map(|y| (img[y * 64 + a][0] - img[y * 64 + b][0]).abs()).sum::<f32>();
            let across = jump(63, 0);
            let inside = (1..63).map(|x| jump(x, x + 1)).fold(0.0, f32::max);
            assert!(across <= inside * 1.5 + 1e-3, "{kind:?}: edge {across} vs worst inside {inside}");
        }
    }

    #[test]
    fn bricks_have_mortar_and_offset_rows() {
        let mut g = Graph::new("x");
        let id = g.add(Kind::Bricks { rows: 2, cols: 2, mortar: 0.1, offset: 0.5 }, [0.0, 0.0]);
        let img = g.image(id, 40);
        let at = |x: usize, y: usize| img[y * 40 + x][0];
        assert_eq!(at(0, 10), 0.0, "mortar on the left edge of the first row");
        assert_eq!(at(10, 10), 1.0, "brick in the middle");
        assert_eq!(at(10, 30), 0.0, "the second row is shifted half a brick");
        assert_eq!(at(20, 30), 1.0);
        assert_eq!(at(20, 0), 0.0, "mortar between rows");
    }

    #[test]
    fn links_refuse_loops_and_missing_sockets() {
        let mut g = Graph::new("x");
        let out = g.output().unwrap();
        let a = g.add(Kind::Multiply, [0.0, 0.0]);
        let b = g.add(Kind::Levels { low: 0.0, high: 1.0, invert: false }, [0.0, 0.0]);
        g.connect(a, b, 0).unwrap();
        assert!(g.connect(b, a, 0).is_err(), "a loop");
        assert!(g.connect(a, a, 1).is_err());
        assert!(g.connect(out, a, 0).is_err(), "the output has no output");
        assert!(g.connect(b, out, 9).is_err());
        g.connect(b, out, 0).unwrap();
        // Replacing what went in.
        g.connect(a, out, 0).unwrap();
        assert_eq!(g.links.iter().filter(|l| l.to == out).count(), 1);
        g.remove(a);
        assert!(g.links.is_empty());
        g.remove(out);
        assert!(g.output().is_some(), "the output stays");
    }

    #[test]
    fn the_brick_material_gives_every_map_and_survives_saving() {
        let g = Graph::brick("Ladrillo");
        let m = g.evaluate(256).unwrap();
        assert_eq!(m.color.len(), 256 * 256);
        let red = m.color.iter().filter(|c| c[0] > c[2] * 2.0).count();
        assert!(red > 256 * 256 / 2, "mostly red bricks: {red}");
        // Mortar is rough, brick less so.
        let (lo, hi) = m.roughness.iter().fold((1.0f32, 0.0f32), |(a, b), &r| (a.min(r), b.max(r)));
        assert!(lo < 0.1 && hi > 0.9);
        // Relief bends the normals at the mortar.
        assert!(m.normal.iter().any(|n| n[2] < 0.95) && m.normal.iter().any(|n| n[2] > 0.999));
        let files = m.pngs().unwrap();
        assert_eq!(files.iter().map(|f| f.0).collect::<Vec<_>>(), ["color", "rugosidad", "metalico", "normal"]);
        assert!(files.iter().all(|f| f.1.starts_with(b"\x89PNG")));
        let json = serde_json::to_string(&g).unwrap();
        assert_eq!(serde_json::from_str::<Graph>(&json).unwrap(), g);
    }

    #[test]
    fn mix_and_ramp_work_on_colours() {
        let mut g = Graph::new("x");
        let out = g.output().unwrap();
        let red = g.add(Kind::Color { rgb: [1.0, 0.0, 0.0] }, [0.0, 0.0]);
        let blue = g.add(Kind::Color { rgb: [0.0, 0.0, 1.0] }, [0.0, 0.0]);
        let grad = g.add(Kind::Gradient { vertical: false }, [0.0, 0.0]);
        let mix = g.add(Kind::Mix, [0.0, 0.0]);
        for (f, i) in [(red, 0), (blue, 1), (grad, 2)] {
            g.connect(f, mix, i).unwrap();
        }
        g.connect(mix, out, 0).unwrap();
        let m = g.evaluate(16).unwrap();
        assert!(m.color[0][0] > 0.9 && m.color[15][2] > 0.9, "red on the left, blue on the right");
        assert_eq!(m.metallic, vec![0.0; 256], "nothing connected: not metal");
    }
}
