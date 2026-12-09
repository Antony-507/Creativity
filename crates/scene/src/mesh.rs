//! Triangle meshes: OBJ import and Roblox diagnostics (plan §8.5).
//! One [`Mesh`] per OBJ object and material, since a `MeshPart` holds one material.

use std::collections::{BTreeMap, HashMap};

/// Documented Roblox limit per mesh.
pub const MAX_TRIANGLES: usize = 20_000;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub name: String,
    pub material: Option<String>,
    pub positions: Vec<[f32; 3]>,
    /// Empty, or one per position.
    pub normals: Vec<[f32; 3]>,
    /// Empty, or one per position; V grows downwards (glTF/Roblox).
    pub uvs: Vec<[f32; 2]>,
    pub triangles: Vec<[u32; 3]>,
    pub skin: Option<crate::skin::Skin>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Issue {
    Empty,
    TooManyTriangles,
    /// Zero-area triangles; `faces` lists them.
    Degenerate,
    MissingNormals,
    MissingUvs,
    /// Edges used by one triangle only; `faces` lists them.
    OpenEdges,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Finding {
    pub issue: Issue,
    pub faces: Vec<usize>,
}

impl Mesh {
    pub fn bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let first = *self.positions.first()?;
        Some(self.positions.iter().fold((first, first), |(lo, hi), p| (std::array::from_fn(|i| lo[i].min(p[i])), std::array::from_fn(|i| hi[i].max(p[i])))))
    }

    /// Each finding names the faces that cause it, so the editor can select them.
    pub fn diagnose(&self) -> Vec<Finding> {
        let mut out = Vec::new();
        let mut add = |issue, faces: Vec<usize>| out.push(Finding { issue, faces });
        if self.triangles.is_empty() {
            add(Issue::Empty, vec![]);
            return out;
        }
        if self.triangles.len() > MAX_TRIANGLES {
            add(Issue::TooManyTriangles, vec![]);
        }
        if self.normals.is_empty() {
            add(Issue::MissingNormals, vec![]);
        }
        if self.uvs.is_empty() {
            add(Issue::MissingUvs, vec![]);
        }
        let flat: Vec<usize> = (0..self.triangles.len()).filter(|&f| self.is_degenerate(f)).collect();
        if !flat.is_empty() {
            add(Issue::Degenerate, flat);
        }
        let open = self.open_faces();
        if !open.is_empty() {
            add(Issue::OpenEdges, open);
        }
        out
    }

    pub(crate) fn is_degenerate(&self, face: usize) -> bool {
        let [a, b, c] = self.triangles[face].map(|i| self.positions[i as usize]);
        let u: [f32; 3] = std::array::from_fn(|i| b[i] - a[i]);
        let v: [f32; 3] = std::array::from_fn(|i| c[i] - a[i]);
        let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len2 = |w: [f32; 3]| w.iter().map(|x| x * x).sum::<f32>();
        // Relative to the edges, so small props are not reported.
        len2(cross) <= 1e-10 * len2(u).max(len2(v)).powi(2)
    }

    /// Edges are matched by position: UV and normal seams split vertices.
    fn open_faces(&self) -> Vec<usize> {
        let mut ids = HashMap::new();
        let cell = self.bounds().map_or(1.0, |(lo, hi)| (0..3).map(|i| hi[i] - lo[i]).fold(0.0, f32::max) * 1e-5).max(1e-12);
        let welded: Vec<usize> = self
            .positions
            .iter()
            .map(|p| {
                let n = ids.len();
                *ids.entry(p.map(|x| (x / cell).round() as i64)).or_insert(n)
            })
            .collect();
        let mut edges: HashMap<(usize, usize), Vec<usize>> = HashMap::new();
        for (f, t) in self.triangles.iter().enumerate() {
            for k in 0..3 {
                let (a, b) = (welded[t[k] as usize], welded[t[(k + 1) % 3] as usize]);
                edges.entry((a.min(b), a.max(b))).or_default().push(f);
            }
        }
        let mut faces: Vec<usize> = edges.into_values().filter(|f| f.len() == 1).flatten().collect();
        faces.sort_unstable();
        faces.dedup();
        faces
    }
}

/// Parse Wavefront OBJ. Polygons are fan-triangulated; indices may be relative.
/// Malformed input is an error naming the line, never an empty success.
pub fn parse_obj(text: &str) -> Result<Vec<Mesh>, String> {
    let (mut v, mut vt, mut vn) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 2]>::new(), Vec::<[f32; 3]>::new());
    let (mut object, mut material) = ("objeto".to_string(), None::<String>);
    type Corner = (usize, Option<usize>, Option<usize>);
    let mut groups: BTreeMap<(String, Option<String>), Vec<[Corner; 3]>> = BTreeMap::new();

    for (n, line) in text.lines().enumerate() {
        let at = |m: &str| format!("OBJ, línea {}: {m}", n + 1);
        let line = line.split('#').next().unwrap_or("").trim();
        let (key, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
        let nums = |min: usize| -> Result<Vec<f32>, String> {
            let x: Vec<f32> = rest.split_whitespace().map(|s| s.parse().map_err(|_| at("número inválido"))).collect::<Result<_, _>>()?;
            if x.len() < min || x.iter().any(|f| !f.is_finite()) {
                return Err(at("faltan coordenadas o no son finitas"));
            }
            Ok(x)
        };
        match key {
            "v" => v.push(nums(3)?[..3].try_into().unwrap()),
            "vn" => vn.push(nums(3)?[..3].try_into().unwrap()),
            "vt" => {
                let x = nums(2)?;
                vt.push([x[0], 1.0 - x[1]]);
            }
            "o" | "g" if !rest.trim().is_empty() => object = rest.trim().to_string(),
            "usemtl" => material = Some(rest.trim().to_string()),
            "f" => {
                let corner = |s: &str| -> Result<Corner, String> {
                    let index = |s: Option<&str>, len: usize| -> Result<Option<usize>, String> {
                        let Some(s) = s.filter(|s| !s.is_empty()) else {
                            return Ok(None);
                        };
                        let i: i64 = s.parse().map_err(|_| at("índice inválido"))?;
                        let i = if i < 0 { len as i64 + i } else { i - 1 };
                        usize::try_from(i).ok().filter(|i| *i < len).map(Some).ok_or_else(|| at("índice fuera de rango"))
                    };
                    let mut it = s.split('/');
                    let p = index(it.next(), v.len())?.ok_or_else(|| at("cara sin vértice"))?;
                    Ok((p, index(it.next(), vt.len())?, index(it.next(), vn.len())?))
                };
                let c: Vec<Corner> = rest.split_whitespace().map(corner).collect::<Result<_, _>>()?;
                if c.len() < 3 {
                    return Err(at("una cara necesita al menos tres vértices"));
                }
                let g = groups.entry((object.clone(), material.clone())).or_default();
                g.extend((1..c.len() - 1).map(|i| [c[0], c[i], c[i + 1]]));
            }
            _ => {}
        }
    }
    if groups.is_empty() {
        return Err("el OBJ no contiene caras".into());
    }

    Ok(groups
        .into_iter()
        .map(|((name, material), faces)| {
            // Roblox needs all or none: partial UVs/normals are dropped and reported.
            let uv = faces.iter().flatten().all(|c| c.1.is_some());
            let nm = faces.iter().flatten().all(|c| c.2.is_some());
            let mut m = Mesh { name, material, ..Mesh::default() };
            let mut seen = HashMap::new();
            for f in faces {
                m.triangles.push(f.map(|(p, t, n)| {
                    let key = (p, t.filter(|_| uv), n.filter(|_| nm));
                    *seen.entry(key).or_insert_with(|| {
                        m.positions.push(v[p]);
                        m.uvs.extend(key.1.map(|t| vt[t]));
                        m.normals.extend(key.2.map(|n| vn[n]));
                        m.positions.len() as u32 - 1
                    })
                }));
            }
            m
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUBE: &str = "v -1 -1 -1\nv 1 -1 -1\nv 1 1 -1\nv -1 1 -1\nv -1 -1 1\nv 1 -1 1\nv 1 1 1\nv -1 1 1\n\
        f 1 4 3 2\nf 5 6 7 8\nf 1 2 6 5\nf 2 3 7 6\nf 3 4 8 7\nf 4 1 5 8\n";

    fn issues(m: &Mesh) -> Vec<Issue> {
        m.diagnose().into_iter().map(|f| f.issue).collect()
    }

    #[test]
    fn closed_cube_has_no_open_edges() {
        let m = &parse_obj(CUBE).unwrap()[0];
        assert_eq!((m.positions.len(), m.triangles.len()), (8, 12));
        assert_eq!(m.bounds(), Some(([-1.0; 3], [1.0; 3])));
        assert_eq!(issues(m), [Issue::MissingNormals, Issue::MissingUvs]);
    }

    #[test]
    fn splits_by_object_and_material_and_flips_v() {
        let s = "v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0.25\nvn 0 0 1\no A\nusemtl Rojo\nf 1/1/1 2/1/1 3/1/1\nusemtl Azul\nf -3/1/1 -2/1/1 -1/1/1\n";
        let m = parse_obj(s).unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[1].material.as_deref(), Some("Rojo"));
        assert_eq!(m[0].uvs[0], [0.0, 0.75]);
        assert_eq!(m[0].positions[2], [0.0, 1.0, 0.0]);
        assert_eq!(issues(&m[0]), [Issue::OpenEdges]);
    }

    #[test]
    fn seams_do_not_count_as_holes() {
        let mut m = parse_obj(CUBE).unwrap().remove(0);
        let p = m.positions.clone();
        m.positions = m.triangles.iter().flatten().map(|i| p[*i as usize]).collect();
        m.triangles = (0..12).map(|f| [f * 3, f * 3 + 1, f * 3 + 2]).collect();
        assert!(!issues(&m).contains(&Issue::OpenEdges));
    }

    #[test]
    fn degenerate_faces_are_located_at_any_scale() {
        let m = &parse_obj("v 0 0 0\nv .001 0 0\nv 0 .001 0\nv .002 0 0\nf 1 2 3\nf 1 2 4\n").unwrap()[0];
        let f = m.diagnose().into_iter().find(|f| f.issue == Issue::Degenerate).unwrap();
        assert_eq!(f.faces, [1]);
    }

    #[test]
    fn bad_input_is_an_error() {
        for s in ["", "v 0 0 0\nf 1 2 3\n", "v 0 0\n", "v 0 0 nan\n", "v 0 0 0\nf 1 1\n", "v 0 0 0\nf 0 1 1\n"] {
            assert!(parse_obj(s).is_err(), "{s:?}");
        }
    }
}
