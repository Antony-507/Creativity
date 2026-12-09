//! The validated test model: written here, byte by byte, so it has a known
//! origin and licence and needs no download.
//!
//! "Quitar fondo verde": `mask = sigmoid(10·r − 20·g + 10·b + 2)` per pixel,
//! a 1×1 convolution followed by a sigmoid. Green-screen pixels go to 0, the
//! rest stay near 1. It exists to prove the pipeline, not to compete with a
//! trained model.

use crate::package::{ModelManifest, Preprocess, Task, MANIFEST, MODEL};
use sha2::{Digest, Sha256};
use std::path::Path;

pub const SAMPLE_ID: &str = "quitar-fondo-verde";

// ---- minimal protobuf writer ------------------------------------------------

fn varint(out: &mut Vec<u8>, mut v: u64) {
    loop {
        let b = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(b);
            return;
        }
        out.push(b | 0x80);
    }
}

#[derive(Default)]
struct Msg(Vec<u8>);

impl Msg {
    fn int(mut self, field: u32, v: i64) -> Self {
        varint(&mut self.0, (field as u64) << 3);
        varint(&mut self.0, v as u64);
        self
    }
    fn bytes(mut self, field: u32, b: &[u8]) -> Self {
        varint(&mut self.0, ((field as u64) << 3) | 2);
        varint(&mut self.0, b.len() as u64);
        self.0.extend_from_slice(b);
        self
    }
    fn str(self, field: u32, s: &str) -> Self {
        self.bytes(field, s.as_bytes())
    }
    fn msg(self, field: u32, m: Msg) -> Self {
        self.bytes(field, &m.0)
    }
}

const FLOAT: i64 = 1;

fn dim(d: &Dim) -> Msg {
    match d {
        Dim::N(v) => Msg::default().int(1, *v),
        Dim::P(p) => Msg::default().str(2, p),
    }
}

enum Dim {
    N(i64),
    P(&'static str),
}

/// ValueInfoProto for a float tensor.
fn value(name: &str, dims: &[Dim]) -> Msg {
    let shape = dims.iter().fold(Msg::default(), |m, d| m.msg(1, dim(d)));
    let tensor = Msg::default().int(1, FLOAT).msg(2, shape);
    Msg::default().str(1, name).msg(2, Msg::default().msg(1, tensor))
}

/// TensorProto with raw little-endian floats.
fn initializer(name: &str, dims: &[i64], data: &[f32]) -> Msg {
    let raw: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
    let m = dims.iter().fold(Msg::default(), |m, d| m.int(1, *d));
    m.int(2, FLOAT).str(8, name).bytes(9, &raw)
}

fn node(op: &str, inputs: &[&str], output: &str) -> Msg {
    let m = inputs.iter().fold(Msg::default(), |m, i| m.str(1, i));
    m.str(2, output).str(3, &format!("{op}_0")).str(4, op)
}

/// `model.onnx` bytes (IR 8, opset 13).
pub fn sample_model() -> Vec<u8> {
    let graph = Msg::default()
        .msg(1, node("Conv", &["image", "w", "b"], "logit"))
        .msg(1, node("Sigmoid", &["logit"], "mask"))
        .str(2, "quitar_fondo_verde")
        .msg(5, initializer("w", &[1, 3, 1, 1], &[10.0, -20.0, 10.0]))
        .msg(5, initializer("b", &[1], &[2.0]))
        .msg(11, value("image", &[Dim::N(1), Dim::N(3), Dim::P("H"), Dim::P("W")]))
        .msg(12, value("mask", &[Dim::N(1), Dim::N(1), Dim::P("H"), Dim::P("W")]));
    Msg::default()
        .int(1, 8)
        .str(2, "Creativity")
        .str(3, env!("CARGO_PKG_VERSION"))
        .msg(7, graph)
        .msg(8, Msg::default().str(1, "").int(2, 13))
        .0
}

pub fn sample_manifest(model: &[u8]) -> ModelManifest {
    ModelManifest {
        id: SAMPLE_ID.into(),
        name: "Quitar fondo verde (modelo de prueba)".into(),
        version: "1.0.0".into(),
        task: Task::Segmentation,
        description: "Modelo de prueba validado: separa el fondo verde por color. Sirve para comprobar la asistencia local de principio a fin.".into(),
        license: "MIT OR Apache-2.0".into(),
        source: "Generado por Creativity (crates/inference/src/sample.rs)".into(),
        sha256: hex::encode(Sha256::digest(model)),
        input: "image".into(),
        output: "mask".into(),
        preprocess: Preprocess { mean: [0.0; 3], std: [1.0; 3], tile: Some(256), size: None },
        threshold: 0.5,
        memory_mb: 4,
    }
}

/// Write the test package (`model.onnx` + `model.json`) into `dir`.
pub fn write_sample_package(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let model = sample_model();
    std::fs::write(dir.join(MODEL), &model).map_err(|e| e.to_string())?;
    let json = serde_json::to_string_pretty(&sample_manifest(&model)).expect("serializable");
    std::fs::write(dir.join(MANIFEST), json).map_err(|e| e.to_string())
}
