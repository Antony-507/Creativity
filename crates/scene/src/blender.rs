//! .blend and .fbx files, converted to GLB by the Blender installed in this
//! computer (plan §9.1: they are never parsed here).

use crate::import::{self, Asset};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const SCRIPT: &str = include_str!("../../../integrations/blender/convert.py");
const LIMIT: Duration = Duration::from_secs(300);

pub fn converts(path: &Path) -> bool {
    matches!(import::ext(path).as_str(), "blend" | "fbx")
}

/// `CREATIVITY_BLENDER`, then the PATH, then the newest usual install.
pub fn find() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("CREATIVITY_BLENDER").map(PathBuf::from) {
        return p.is_file().then_some(p);
    }
    let exe = if cfg!(windows) { "blender.exe" } else { "blender" };
    let path = std::env::var_os("PATH").unwrap_or_default();
    if let Some(p) = std::env::split_paths(&path).map(|d| d.join(exe)).find(|p| p.is_file()) {
        return Some(p);
    }
    let base = std::env::var_os("ProgramFiles").map(|d| PathBuf::from(d).join("Blender Foundation"))?;
    let mut all: Vec<PathBuf> = std::fs::read_dir(base).ok()?.flatten().map(|d| d.path().join(exe)).filter(|p| p.is_file()).collect();
    all.sort();
    all.pop()
}

/// Arguments for a conversion. Scripts inside the file are not run.
fn args(input: &Path, script: &Path, out: &Path) -> Vec<std::ffi::OsString> {
    let s = |x: &str| x.into();
    vec![s("--background"), s("--factory-startup"), s("--disable-autoexec"), s("--python-exit-code"), s("3"), s("--python"), script.into(), s("--"), input.into(), out.into()]
}

/// Convert to GLB.
pub fn convert(input: &Path, out: &Path) -> Result<(), String> {
    let blender = find().ok_or("Blender no está instalado. Exporta el archivo como GLB desde tu programa 3D, o instala Blender y vuelve a importarlo.")?;
    let script = out.with_extension("py");
    std::fs::write(&script, SCRIPT).map_err(|e| e.to_string())?;
    let mut child = std::process::Command::new(&blender)
        .args(args(input, &script, out))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("no se pudo abrir Blender: {e}"))?;
    let start = Instant::now();
    let status = loop {
        match child.try_wait().map_err(|e| e.to_string())? {
            Some(s) => break s,
            None if start.elapsed() > LIMIT => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Blender tardó más de 5 minutos; se canceló la conversión".into());
            }
            None => std::thread::sleep(Duration::from_millis(100)),
        }
    };
    let _ = std::fs::remove_file(&script);
    // Blender can leave with success and no file: that is not a success.
    if !status.success() || std::fs::metadata(out).map_or(0, |m| m.len()) == 0 {
        return Err(format!("Blender no pudo convertir {}", input.file_name().and_then(|n| n.to_str()).unwrap_or("el archivo")));
    }
    Ok(())
}

/// Read a .blend or .fbx through Blender.
pub fn read(path: &Path) -> Result<Asset, String> {
    if !converts(path) {
        return Err(format!("no se puede importar .{}; usa GLB, glTF u OBJ", import::ext(path)));
    }
    if !path.is_file() {
        return Err("el archivo no existe".into());
    }
    let dir = std::env::temp_dir().join(format!("creativity-{}", creativity_core::NodeId::new()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let out = dir.join("modelo.glb");
    let res = convert(&path.canonicalize().unwrap_or_else(|_| path.into()), &out).and_then(|_| import::read(&out));
    let _ = std::fs::remove_dir_all(&dir);
    let mut a = res?;
    a.losses.push(format!("Convertido con Blender desde .{}: los modificadores quedan aplicados", import::ext(path)));
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn foreign_files_need_blender_and_never_run_their_scripts() {
        let a = args(Path::new("a b.blend"), Path::new("c.py"), Path::new("o.glb"));
        assert!(a.iter().any(|x| x == "--disable-autoexec"));
        let cut = a.iter().position(|x| x == "--").unwrap();
        assert_eq!(a[cut + 1..], ["a b.blend", "o.glb"].map(std::ffi::OsString::from));
        assert!(read(Path::new("x.max")).unwrap_err().contains("GLB"));
        assert!(read(Path::new("no-existe.fbx")).unwrap_err().contains("no existe"));
        if find().is_none() {
            let f = std::env::temp_dir().join(format!("{}.blend", creativity_core::NodeId::new()));
            std::fs::write(&f, b"BLENDER").unwrap();
            assert!(read(&f).unwrap_err().contains("Blender no está instalado"));
            std::fs::remove_file(f).unwrap();
        }
    }
}
