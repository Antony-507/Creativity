//! Phase 7 acceptance (plan §16): «Extensión de ejemplo compatible con
//! versiones y permisos». The example extension is a separate program; it runs
//! only once granted, read-only grants refuse changes, and a new version or a
//! replaced program needs a new grant. Its changes are one undo step.

use creativity_core::Value;
use creativity_document::{Document, Project};
use creativity_mcp::ext::{self, Permission};
use creativity_session::EditSession;
use serde_json::json;

struct Dir(std::path::PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn texts(d: &Document) -> Vec<String> {
    let mut t: Vec<String> = d.nodes.values().filter_map(|n| n.get("Text").and_then(Value::as_str).map(String::from)).collect();
    t.sort();
    t
}

#[test]
fn example_extension_respects_versions_and_permissions() {
    let dir = Dir(std::env::temp_dir().join(format!("creativity-f7-{}", uuid::Uuid::new_v4())));
    std::env::set_var("CREATIVITY_CONFIG", dir.0.join("usuario"));
    let root = dir.0.join("proyecto");
    let mut p = Project::create(&root, "Juego").unwrap();
    let mut hud = creativity_roblox::hud_template(p.manifest.project_id.clone());
    let gui = hud.roots[0].clone();
    hud.insert(creativity_document::Node::new("TextLabel", "Aviso").prop("Text", Value::String("Vida Baja".into())), Some(gui), None).unwrap();
    p.add_document(&hud).unwrap();
    let folder = root.join("extensions/ejemplo");
    std::fs::create_dir_all(&folder).unwrap();
    let exe = format!("ext-ejemplo{}", std::env::consts::EXE_SUFFIX);
    std::fs::copy(env!("CARGO_BIN_EXE_ext-ejemplo"), folder.join(&exe)).unwrap();
    let manifest = |version: &str| json!({ "name": "Ejemplo", "version": version, "description": "Cambia mayúsculas", "command": exe, "permission": "edit" });
    std::fs::write(folder.join(ext::MANIFEST), manifest("1.0.0").to_string()).unwrap();

    let e = ext::find(&p, "Ejemplo").unwrap();
    assert_eq!(ext::list(&p).len(), 1);
    assert_eq!(ext::tools(&e).unwrap(), ["contar", "mayusculas", "minusculas"]);
    let (mut s, _) = EditSession::open(&root).unwrap();
    let original = texts(&s.doc);
    assert!(original.iter().any(|t| t.chars().any(char::is_uppercase)), "{original:?}");

    // Not granted: nothing runs.
    let err = ext::run(&e, "minusculas", json!({}), &mut s).unwrap_err();
    assert!(err.contains("no tiene permiso"), "{err}");

    // Edit grant: the change is one undo step, recorded with its origin.
    ext::grant(&e, Permission::Edit).unwrap();
    assert_eq!(ext::granted(&e), Some(Permission::Edit));
    let out = ext::run(&e, "minusculas", json!({}), &mut s).unwrap();
    assert!(out["changed"].as_u64().unwrap() > 0);
    assert!(texts(&s.doc).iter().all(|t| !t.chars().any(char::is_uppercase)));
    assert_eq!(s.history.undo_label(), Some("Ejemplo: minusculas"));
    assert!(std::fs::read_to_string(s.journal_file()).unwrap().contains("ext:Ejemplo"));
    s.undo("test").unwrap();
    assert_eq!(texts(&s.doc), original);

    // Read-only grant: reading works, changing is refused and nothing changes.
    ext::grant(&e, Permission::Read).unwrap();
    let counts = ext::run(&e, "contar", json!({}), &mut s).unwrap();
    assert!(counts["counts"]["ScreenGui"].as_u64().unwrap() >= 1);
    let err = ext::run(&e, "mayusculas", json!({}), &mut s).unwrap_err();
    assert!(err.contains("solo lectura"), "{err}");
    assert_eq!(texts(&s.doc), original);

    // A new version, or a replaced program, must be granted again.
    std::fs::write(folder.join(ext::MANIFEST), manifest("1.1.0").to_string()).unwrap();
    let e2 = ext::find(&p, "Ejemplo").unwrap();
    assert_eq!(ext::granted(&e2), None);
    ext::grant(&e2, Permission::Edit).unwrap();
    let mut bytes = std::fs::read(folder.join(&exe)).unwrap();
    bytes.extend_from_slice(b"cambiado");
    std::fs::write(folder.join(&exe), bytes).unwrap();
    assert_eq!(ext::granted(&e2), None, "the program changed");
    assert!(ext::run(&e2, "minusculas", json!({}), &mut s).is_err());

    // Grants live in the user's folder, never in the project.
    assert!(dir.0.join("usuario/extensiones.json").exists());
    assert!(!root.join("extensiones.json").exists());
    assert!(ext::revoke("Ejemplo").unwrap());
    // A manifest that points outside its folder is ignored.
    let evil = root.join("extensions/mala");
    std::fs::create_dir_all(&evil).unwrap();
    std::fs::write(evil.join(ext::MANIFEST), json!({ "name": "Mala", "version": "1", "command": "../../x.exe", "permission": "edit" }).to_string()).unwrap();
    assert!(ext::find(&p, "Mala").is_err());
}
