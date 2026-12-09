//! Packs the files to install into one compressed blob that is built into the
//! installer. The folder comes from `CREATIVITY_PAYLOAD` (scripts/instalador.ps1
//! sets it); without it the installer is built empty, which the tests use.

include!("../../assets/brand/winres.rs");

use std::io::Write;
use std::path::{Path, PathBuf};

fn files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) {
    let mut entries: Vec<_> = std::fs::read_dir(dir).unwrap().filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            files(root, &p, out);
        } else {
            out.push(p.strip_prefix(root).unwrap().to_path_buf());
        }
    }
}

fn main() {
    embed_logo_icon();
    println!("cargo:rerun-if-env-changed=CREATIVITY_PAYLOAD");
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("payload.bin");
    let mut raw = Vec::new();
    if let Some(dir) = std::env::var_os("CREATIVITY_PAYLOAD").map(PathBuf::from) {
        println!("cargo:rerun-if-changed={}", dir.display());
        let mut list = Vec::new();
        files(&dir, &dir, &mut list);
        for rel in list {
            println!("cargo:rerun-if-changed={}", dir.join(&rel).display());
            let name = rel.to_string_lossy().replace('\\', "/");
            let bytes = std::fs::read(dir.join(&rel)).unwrap();
            raw.extend_from_slice(&(name.len() as u32).to_le_bytes());
            raw.extend_from_slice(name.as_bytes());
            raw.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            raw.extend_from_slice(&bytes);
        }
    } else {
        println!("cargo:warning=CREATIVITY_PAYLOAD no está definido: el instalador se compila sin archivos (solo sirve para pruebas)");
    }
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&raw).unwrap();
    std::fs::write(out, z.finish().unwrap()).unwrap();
}
