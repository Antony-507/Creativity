// Shared by the build scripts of every Creativity .exe (`include!`d, not a module).
// Embeds assets/brand/logo.ico as the program icon, so Explorer and the taskbar show the logo.
// GNU toolchains use `windres`, MSVC uses `rc.exe`; if neither is found the build goes on without an icon.

#[allow(dead_code)]
fn embed_logo_icon() {
    use std::path::PathBuf;
    use std::process::Command;
    let manifest = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());
    let ico = manifest.join("../../assets/brand/logo.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let ico = match ico.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            println!("cargo:warning=No se encontró assets/brand/logo.ico; el .exe queda sin icono");
            return;
        }
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    let path = ico.to_string_lossy().trim_start_matches(r"\\?\").replace('\\', "/");
    let rc = out.join("creativity-icon.rc");
    std::fs::write(&rc, format!("1 ICON \"{path}\"\n")).unwrap();
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc");
    let (obj, ok) = if msvc {
        let res = out.join("creativity-icon.res");
        let ok = Command::new("rc.exe").arg("/nologo").arg("/fo").arg(&res).arg(&rc).status().map(|s| s.success()).unwrap_or(false);
        (res, ok)
    } else {
        let o = out.join("creativity-icon.o");
        let ok = ["windres", "x86_64-w64-mingw32-windres"]
            .iter()
            .any(|tool| Command::new(tool).arg("-i").arg(&rc).arg("-O").arg("coff").arg("-o").arg(&o).status().map(|s| s.success()).unwrap_or(false));
        (o, ok)
    };
    if ok {
        println!("cargo:rustc-link-arg-bins={}", obj.display());
    } else {
        println!("cargo:warning=No hay compilador de recursos (windres o rc.exe); el .exe queda sin icono");
    }
}
