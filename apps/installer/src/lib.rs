//! Installation logic of the Creativity installer, kept apart from the window
//! so it can be tested in a temporary folder.
//!
//! The files to install travel inside the installer as one deflate stream
//! (see build.rs). Installing is per user: no administrator rights, files in
//! `%LOCALAPPDATA%\Programs\Creativity`, shortcuts in the Start menu (and on the
//! desktop if asked) and an entry in Settings › Apps. Everything installed is
//! written down in `instalacion.json`, and uninstalling removes only that.

use flate2::read::DeflateDecoder;
use serde::{Deserialize, Serialize};
use std::io::Read;
use std::path::{Component, Path, PathBuf};

pub const APP: &str = "Creativity";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const PUBLISHER: &str = "Creativity";
/// What was installed, so uninstalling removes exactly that.
pub const RECORD: &str = "instalacion.json";
/// The installer copies itself here to work as the uninstaller.
pub const UNINSTALLER: &str = "desinstalar.exe";
/// Program the shortcuts open.
pub const MAIN_EXE: &str = "Creativity.exe";
const UNINSTALL_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\Creativity";

/// A `static`, not a constant, so the blob is in the program once.
static PAYLOAD: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/payload.bin"));

/// The files built into this installer.
pub fn payload() -> &'static [u8] {
    PAYLOAD
}

/// Same format build.rs writes; used by the tests.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    use std::io::Write;
    let mut raw = Vec::new();
    for (name, bytes) in files {
        raw.extend_from_slice(&(name.len() as u32).to_le_bytes());
        raw.extend_from_slice(name.as_bytes());
        raw.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        raw.extend_from_slice(bytes);
    }
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::fast());
    z.write_all(&raw).unwrap();
    z.finish().unwrap()
}

/// A file to install: path relative to the install folder (with `/`) and contents.
#[derive(Debug)]
pub struct Entry {
    pub name: String,
    pub data: Vec<u8>,
}

fn safe(name: &str) -> bool {
    let p = Path::new(name);
    !name.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)))
}

/// Unpack the blob. Names that would leave the install folder are refused.
pub fn entries(blob: &[u8]) -> Result<Vec<Entry>, String> {
    let mut raw = Vec::new();
    DeflateDecoder::new(blob).read_to_end(&mut raw).map_err(|e| format!("el instalador está dañado: {e}"))?;
    let mut out = Vec::new();
    let mut at = 0usize;
    let take = |at: &mut usize, n: usize| -> Result<&[u8], String> {
        let s = raw.get(*at..*at + n).ok_or("el instalador está dañado: archivo cortado")?;
        *at += n;
        Ok(s)
    };
    while at < raw.len() {
        let n = u32::from_le_bytes(take(&mut at, 4)?.try_into().unwrap()) as usize;
        let name = String::from_utf8(take(&mut at, n)?.to_vec()).map_err(|_| "el instalador está dañado: nombre inválido")?;
        let size = u64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap()) as usize;
        let data = take(&mut at, size)?.to_vec();
        if !safe(&name) {
            return Err(format!("el instalador contiene una ruta no permitida: {name}"));
        }
        out.push(Entry { name, data });
    }
    Ok(out)
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub version: String,
    /// Files relative to the install folder.
    pub files: Vec<String>,
    /// Shortcuts created, with their full path.
    #[serde(default)]
    pub shortcuts: Vec<PathBuf>,
    /// Whether the entry in Settings › Apps was written.
    #[serde(default)]
    pub registered: bool,
}

pub fn read_record(dir: &Path) -> Option<Record> {
    serde_json::from_slice(&std::fs::read(dir.join(RECORD)).ok()?).ok()
}

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub start_menu: bool,
    pub desktop: bool,
    /// Write the entry in Settings › Apps.
    pub register: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options { dir: default_dir(), start_menu: true, desktop: true, register: true }
    }
}

/// `%LOCALAPPDATA%\Programs\Creativity`.
pub fn default_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    base.join("Programs").join(APP)
}

fn friendly(path: &Path, e: std::io::Error) -> String {
    if e.kind() == std::io::ErrorKind::PermissionDenied || e.raw_os_error() == Some(32) {
        format!("no se puede escribir {}: ¿está Creativity abierto? Ciérralo y vuelve a intentarlo", path.display())
    } else {
        format!("no se puede escribir {}: {e}", path.display())
    }
}

/// Install the blob's files into `opts.dir`. `this_exe` (the running
/// installer) is copied as the uninstaller. `progress` gets a fraction and
/// what is being done.
pub fn install(blob: &[u8], opts: &Options, this_exe: Option<&Path>, progress: &mut dyn FnMut(f32, &str)) -> Result<Record, String> {
    progress(0.0, "Descomprimiendo");
    let files = entries(blob)?;
    if files.is_empty() {
        return Err("este instalador no contiene archivos".into());
    }
    let total: usize = files.iter().map(|f| f.data.len()).sum::<usize>().max(1);
    std::fs::create_dir_all(&opts.dir).map_err(|e| friendly(&opts.dir, e))?;
    let mut record = read_record(&opts.dir).unwrap_or_default();
    record.version = VERSION.into();
    let mut done = 0usize;
    for f in &files {
        progress(0.05 + 0.8 * done as f32 / total as f32, &f.name);
        let path = opts.dir.join(&f.name);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|e| friendly(parent, e))?;
        }
        // Written beside and renamed, so a cut leaves the old file whole.
        let tmp = path.with_extension("instalando");
        std::fs::write(&tmp, &f.data).map_err(|e| friendly(&tmp, e))?;
        if let Err(e) = std::fs::rename(&tmp, &path) {
            let _ = std::fs::remove_file(&tmp);
            return Err(friendly(&path, e));
        }
        if !record.files.contains(&f.name) {
            record.files.push(f.name.clone());
        }
        done += f.data.len();
    }
    if let Some(me) = this_exe {
        let target = opts.dir.join(UNINSTALLER);
        if me.canonicalize().ok() != target.canonicalize().ok() {
            progress(0.88, "Desinstalador");
            std::fs::copy(me, &target).map_err(|e| friendly(&target, e))?;
        }
        if !record.files.iter().any(|f| f == UNINSTALLER) {
            record.files.push(UNINSTALLER.into());
        }
    }
    let target = opts.dir.join(MAIN_EXE);
    if opts.start_menu {
        progress(0.92, "Acceso directo en el menú Inicio");
        if let Some(lnk) = start_menu_dir().map(|d| d.join(format!("{APP}.lnk"))) {
            shortcut(&lnk, &target, &opts.dir)?;
            remember(&mut record.shortcuts, lnk);
        }
    }
    if opts.desktop {
        progress(0.95, "Acceso directo en el escritorio");
        if let Some(lnk) = desktop_dir().map(|d| d.join(format!("{APP}.lnk"))) {
            shortcut(&lnk, &target, &opts.dir)?;
            remember(&mut record.shortcuts, lnk);
        }
    }
    if opts.register {
        progress(0.97, "Registrando en Aplicaciones");
        register(&opts.dir, total)?;
        record.registered = true;
    }
    std::fs::write(opts.dir.join(RECORD), serde_json::to_vec_pretty(&record).unwrap()).map_err(|e| friendly(&opts.dir, e))?;
    progress(1.0, "Listo");
    Ok(record)
}

fn remember(list: &mut Vec<PathBuf>, p: PathBuf) {
    if !list.contains(&p) {
        list.push(p);
    }
}

/// What uninstalling left for after the program closes.
#[derive(Debug, PartialEq)]
pub struct Uninstalled {
    /// The running uninstaller cannot delete itself; remove it once it exits.
    pub pending: Option<PathBuf>,
}

/// Remove what `instalacion.json` lists: files, shortcuts and the Apps entry.
/// Other files in the folder are left alone; empty folders are removed.
pub fn uninstall(dir: &Path, this_exe: Option<&Path>, progress: &mut dyn FnMut(f32, &str)) -> Result<Uninstalled, String> {
    let record = read_record(dir).ok_or_else(|| format!("no hay ninguna instalación de Creativity en {}", dir.display()))?;
    let me = this_exe.and_then(|p| p.canonicalize().ok());
    let mut pending = None;
    let n = record.files.len().max(1);
    for (i, f) in record.files.iter().enumerate() {
        if !safe(f) {
            continue;
        }
        progress(0.8 * i as f32 / n as f32, f);
        let path = dir.join(f);
        if me.is_some() && path.canonicalize().ok() == me {
            pending = Some(path);
            continue;
        }
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(friendly(&path, e)),
        }
        // Folders the install made, if nothing else is left in them.
        let mut parent = path.parent();
        while let Some(p) = parent {
            if p == dir || std::fs::remove_dir(p).is_err() {
                break;
            }
            parent = p.parent();
        }
    }
    progress(0.85, "Accesos directos");
    for s in &record.shortcuts {
        let _ = std::fs::remove_file(s);
    }
    if record.registered {
        progress(0.92, "Quitando de Aplicaciones");
        unregister();
    }
    let _ = std::fs::remove_file(dir.join(RECORD));
    if pending.is_none() {
        let _ = std::fs::remove_dir(dir);
    }
    progress(1.0, "Listo");
    Ok(Uninstalled { pending })
}

#[cfg(windows)]
fn hidden(cmd: &mut std::process::Command) -> &mut std::process::Command {
    use std::os::windows::process::CommandExt;
    cmd.creation_flags(0x0800_0000) // CREATE_NO_WINDOW
}

#[cfg(windows)]
fn powershell(script: &str, env: &[(&str, &Path)]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script]);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = hidden(&mut cmd).output().map_err(|e| format!("no se pudo ejecutar PowerShell: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

#[cfg(windows)]
fn start_menu_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|a| PathBuf::from(a).join(r"Microsoft\Windows\Start Menu\Programs"))
}

#[cfg(windows)]
fn desktop_dir() -> Option<PathBuf> {
    // The real desktop, which may be inside OneDrive.
    powershell("[Environment]::GetFolderPath('Desktop')", &[]).ok().filter(|s| !s.is_empty()).map(PathBuf::from)
}

#[cfg(windows)]
fn shortcut(lnk: &Path, target: &Path, dir: &Path) -> Result<(), String> {
    // Paths go through the environment, so no quoting can break the script.
    let script = "$s=(New-Object -ComObject WScript.Shell).CreateShortcut($env:CRT_LNK);$s.TargetPath=$env:CRT_TARGET;$s.WorkingDirectory=$env:CRT_DIR;$s.IconLocation=$env:CRT_TARGET+',0';$s.Description='Creativity';$s.Save()";
    powershell(script, &[("CRT_LNK", lnk), ("CRT_TARGET", target), ("CRT_DIR", dir)]).map(|_| ()).map_err(|e| format!("no se pudo crear el acceso directo {}: {e}", lnk.display()))
}

#[cfg(windows)]
fn reg(args: &[&str]) -> Result<(), String> {
    let mut cmd = std::process::Command::new("reg.exe");
    cmd.args(args);
    let out = hidden(&mut cmd).output().map_err(|e| format!("no se pudo ejecutar reg.exe: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(windows)]
fn register(dir: &Path, bytes: usize) -> Result<(), String> {
    let d = dir.display().to_string();
    let exe = dir.join(MAIN_EXE).display().to_string();
    let un = format!("\"{}\"", dir.join(UNINSTALLER).display());
    let kb = (bytes / 1024).to_string();
    let values: [(&str, &str, &str); 9] = [
        ("DisplayName", "REG_SZ", APP),
        ("DisplayVersion", "REG_SZ", VERSION),
        ("Publisher", "REG_SZ", PUBLISHER),
        ("DisplayIcon", "REG_SZ", &exe),
        ("InstallLocation", "REG_SZ", &d),
        ("UninstallString", "REG_SZ", &un),
        ("NoModify", "REG_DWORD", "1"),
        ("NoRepair", "REG_DWORD", "1"),
        ("EstimatedSize", "REG_DWORD", &kb),
    ];
    for (name, kind, value) in values {
        reg(&["add", UNINSTALL_KEY, "/v", name, "/t", kind, "/d", value, "/f"]).map_err(|e| format!("no se pudo registrar Creativity en Aplicaciones: {e}"))?;
    }
    Ok(())
}

#[cfg(windows)]
fn unregister() {
    let _ = reg(&["delete", UNINSTALL_KEY, "/f"]);
}

/// Delete the uninstaller (and the folder, if empty) a moment after it exits.
#[cfg(windows)]
pub fn delete_after_exit(file: &Path) {
    let dir = file.parent().unwrap_or(file);
    let script = format!("ping 127.0.0.1 -n 3 >nul & del /f /q \"{}\" & rmdir \"{}\"", file.display(), dir.display());
    use std::os::windows::process::CommandExt;
    let mut cmd = std::process::Command::new("cmd.exe");
    // As written: cmd.exe does not understand the escaping of ordinary arguments.
    cmd.arg("/c").raw_arg(&script);
    let _ = hidden(&mut cmd).spawn();
}

#[cfg(not(windows))]
fn start_menu_dir() -> Option<PathBuf> {
    None
}
#[cfg(not(windows))]
fn desktop_dir() -> Option<PathBuf> {
    None
}
#[cfg(not(windows))]
fn shortcut(_: &Path, _: &Path, _: &Path) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
fn register(_: &Path, _: usize) -> Result<(), String> {
    Ok(())
}
#[cfg(not(windows))]
fn unregister() {}
#[cfg(not(windows))]
pub fn delete_after_exit(file: &Path) {
    let _ = std::fs::remove_file(file);
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn opts(dir: &Path) -> Options {
        Options { dir: dir.to_path_buf(), start_menu: false, desktop: false, register: false }
    }

    #[test]
    fn installs_updates_and_uninstalls_only_its_files() {
        let t = Dir(std::env::temp_dir().join(format!("crt-inst-{}", uuid::Uuid::new_v4())));
        let dir = t.0.join("Programs/Creativity");
        let blob = pack(&[("Creativity.exe", b"app v1"), ("creativity-cli.exe", b"cli"), ("extensions/ejemplo/extension.json", b"{}")]);
        let me = t.0.join("Instalar-Creativity.exe");
        std::fs::create_dir_all(&t.0).unwrap();
        std::fs::write(&me, b"instalador").unwrap();

        let mut steps = Vec::new();
        let r = install(&blob, &opts(&dir), Some(&me), &mut |f, s| steps.push((f, s.to_string()))).unwrap();
        assert_eq!(std::fs::read(dir.join("Creativity.exe")).unwrap(), b"app v1");
        assert_eq!(std::fs::read(dir.join(UNINSTALLER)).unwrap(), b"instalador");
        assert!(dir.join("extensions/ejemplo/extension.json").exists());
        assert_eq!(r.files.len(), 4);
        assert!(steps.windows(2).all(|w| w[0].0 <= w[1].0), "progress only grows");
        assert_eq!(steps.last().unwrap().0, 1.0);
        assert_eq!(read_record(&dir), Some(r));

        // Installing again over it updates the files and keeps one record.
        let blob2 = pack(&[("Creativity.exe", b"app v2"), ("creativity-cli.exe", b"cli")]);
        let r2 = install(&blob2, &opts(&dir), Some(&me), &mut |_, _| {}).unwrap();
        assert_eq!(std::fs::read(dir.join("Creativity.exe")).unwrap(), b"app v2");
        assert_eq!(r2.files.len(), 4);

        // A file the user put there survives uninstalling.
        std::fs::write(dir.join("mis-notas.txt"), b"mio").unwrap();
        let u = uninstall(&dir, Some(&dir.join(UNINSTALLER)), &mut |_, _| {}).unwrap();
        assert_eq!(u.pending, Some(dir.join(UNINSTALLER)), "the running uninstaller is removed after it exits");
        assert!(!dir.join("Creativity.exe").exists());
        assert!(!dir.join("extensions").exists(), "empty folders go away");
        assert!(!dir.join(RECORD).exists());
        assert!(dir.join("mis-notas.txt").exists());
        assert!(uninstall(&dir, None, &mut |_, _| {}).is_err(), "nothing left to uninstall");
    }

    #[test]
    fn refuses_damaged_or_escaping_payloads() {
        assert!(entries(&pack(&[("../fuera.exe", b"x")])).unwrap_err().contains("no permitida"));
        assert!(entries(&pack(&[("C:/Windows/x.exe", b"x")])).is_err());
        let noise: Vec<u8> = (0..4096u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        let whole = pack(&[("Creativity.exe", &noise)]);
        assert!(entries(&whole[..whole.len() / 2]).is_err(), "a cut installer is refused");
        let t = Dir(std::env::temp_dir().join(format!("crt-inst-{}", uuid::Uuid::new_v4())));
        assert!(install(&pack(&[]), &opts(&t.0), None, &mut |_, _| {}).unwrap_err().contains("no contiene"));
    }
}
