use super::*;
use creativity_document::{Document, Node, Project};

fn project() -> PathBuf {
    let dir = std::env::temp_dir().join(format!("crt-mcp-{}", uuid::Uuid::new_v4()));
    let mut p = Project::create(&dir, "M").unwrap();
    let mut d = Document::new_ui(p.manifest.project_id.clone(), "HUD");
    d.insert(Node::new("ScreenGui", "G").with_id("g"), None, None).unwrap();
    d.insert(Node::new("TextLabel", "Hp").with_id("hp").prop("Text", creativity_core::Value::String("100".into())), Some(creativity_core::NodeId::from_raw("g")), None).unwrap();
    p.add_document(&d).unwrap();
    dir
}

fn call(s: &mut Server, name: &str, args: Value) -> Value {
    let r = s.handle(json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": name, "arguments": args } })).unwrap();
    r["result"].clone()
}

#[test]
fn handshake_and_tool_list() {
    let dir = project();
    let mut s = Server::new(&dir);
    let init = s.handle(json!({ "jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {} })).unwrap();
    assert_eq!(init["result"]["protocolVersion"], PROTOCOL_VERSION);
    assert!(s.handle(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" })).is_none());
    let list = s.handle(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
    let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"project_inspect") && names.contains(&"document_apply_commands") && names.contains(&"roblox_diff"));
    for n in &names {
        assert!(n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'), "MCP tool names must be [a-zA-Z0-9_-]");
    }
    let bad = s.handle(json!({ "jsonrpc": "2.0", "id": 3, "method": "nope" })).unwrap();
    assert_eq!(bad["error"]["code"], -32601);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn apply_is_reversible_and_audited() {
    let dir = project();
    let mut s = Server::new(&dir);
    let r = call(
        &mut s,
        "document_apply_commands",
        json!({ "label": "test", "commands": [
            { "command": "set_property", "id": "hp", "property": "Text", "value": { "type": "string", "value": "50" } }
        ]}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let inverse = r["structuredContent"]["inverse"].clone();
    let inspect = call(&mut s, "project_inspect", json!({}));
    let nodes = inspect["structuredContent"]["document"]["nodes"].as_array().unwrap().clone();
    let hp = nodes.iter().find(|n| n["id"] == "hp").unwrap();
    assert_eq!(hp["properties"]["Text"]["value"], "50");
    // Revert with the returned inverse.
    let r = call(&mut s, "document_apply_commands", json!({ "commands": [inverse] }));
    assert_eq!(r["isError"], false, "{r}");
    let inspect = call(&mut s, "project_inspect", json!({}));
    let hp = inspect["structuredContent"]["document"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "hp").unwrap().clone();
    assert_eq!(hp["properties"]["Text"]["value"], "100");
    let log = std::fs::read_to_string(dir.join("journal/mcp.log")).unwrap();
    assert!(log.contains("\"[1 elementos]\""), "payloads are filtered: {log}");
    std::fs::remove_dir_all(dir).ok();
}

/// Plan C011 and §12.4: commands are bounded to what Roblox has.
#[test]
fn commands_outside_roblox_are_refused_and_change_nothing() {
    let dir = project();
    let mut s = Server::new(&dir);
    for bad in [
        json!({ "command": "set_property", "id": "hp", "property": "NoExiste", "value": { "type": "bool", "value": true } }),
        json!({ "command": "set_property", "id": "hp", "property": "Text", "value": { "type": "number", "value": 3 } }),
        json!({ "command": "create_node", "node": { "id": "x", "class": "Script", "name": "S" }, "parent": "g" }),
        json!({ "command": "create_node", "node": { "id": "y", "class": "TextLabel", "name": "T" } }),
    ] {
        let r = call(&mut s, "document_apply_commands", json!({ "commands": [bad] }));
        assert_eq!(r["isError"], true, "{bad} → {r}");
    }
    let inspect = call(&mut s, "project_inspect", json!({}));
    assert_eq!(inspect["structuredContent"]["document"]["nodes"].as_array().unwrap().len(), 2);
    // Clearing a property is always allowed.
    let ok = call(&mut s, "document_apply_commands", json!({ "commands": [{ "command": "set_property", "id": "hp", "property": "Text", "value": null }] }));
    assert_eq!(ok["isError"], false, "{ok}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn writes_refused_while_desktop_holds_the_project() {
    let dir = project();
    let (_desktop, _) = EditSession::open(&dir).unwrap();
    let mut s = Server::new(&dir);
    let r = call(&mut s, "document_apply_commands", json!({ "commands": [{ "command": "rename", "id": "hp", "name": "x" }] }));
    assert_eq!(r["isError"], true);
    assert!(r["content"][0]["text"].as_str().unwrap().contains("app de escritorio"));
    // Reads still work.
    assert_eq!(call(&mut s, "compatibility_report", json!({}))["isError"], false);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn export_and_diff() {
    let dir = project();
    let mut s = Server::new(&dir);
    let r = call(&mut s, "export_run", json!({ "name": "../../evil" }));
    assert_eq!(r["isError"], false, "{r}");
    let path = r["structuredContent"]["path"].as_str().unwrap().to_string();
    assert!(path.contains("exports") && !path.contains(".."), "{path}");
    assert!(std::path::Path::new(&path).exists());
    let d = call(&mut s, "roblox_diff", json!({}));
    assert_eq!(d["structuredContent"]["status"], "sin_sincronizaciones");
    let jobs = call(&mut s, "jobs_status", json!({}));
    assert_eq!(jobs["structuredContent"]["jobs"].as_array().unwrap().len(), 1);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn graphics_are_edited_and_their_uses_updated() {
    let dir = project();
    let mut s = Server::new(&dir);
    let made = call(&mut s, "graphic_new", json!({ "preset": "icon", "name": "Icono" }));
    assert_eq!(made["isError"], false, "{made}");
    assert_eq!(call(&mut s, "graphic_new", json!({ "preset": "icon", "name": "Icono" }))["isError"], true);
    let list = call(&mut s, "graphics_list", json!({}))["structuredContent"]["graphics"][0].clone();
    let layer = list["layers"].as_array().unwrap().iter().find(|l| l["name"] == "Rayo").unwrap()["id"].clone();
    let out = list["outputs"][0]["id"].as_str().unwrap().to_string();

    // An image of the interface shows it.
    {
        let (mut e, _) = EditSession::open(&dir).unwrap();
        let img = Node::new("ImageLabel", "Icono").with_id("img");
        e.execute(Command::CreateNode { node: img.clone(), parent: Some(creativity_core::NodeId::from_raw("g")), index: None }, None, "t").unwrap();
        let g = graphic(&e, &json!({ "graphic": "Icono" })).unwrap();
        let d = derive::build(&g, &e.doc.design, &e.project, &render::Images::default(), Some(&[creativity_core::NodeId::from_raw(&out)]), &mut |_, _| Ok(())).unwrap().remove(0);
        let c = derive::assign(&img, &g, &d, None, &mut Vec::new());
        e.execute(Command::Group { label: "t".into(), commands: c }, None, "t").unwrap();
        e.save().unwrap();
    }
    assert_eq!(call(&mut s, "graphics_update", json!({}))["structuredContent"]["updated"], json!([]));
    let r = call(
        &mut s,
        "graphic_apply_commands",
        json!({ "graphic": "Icono", "commands": [
            { "command": "set_property", "id": layer, "property": "Color", "value": { "type": "color3", "value": { "r": 1.0, "g": 0.0, "b": 0.0 } } }
        ]}),
    );
    assert_eq!(r["isError"], false, "{r}");
    let used = call(&mut s, "graphics_list", json!({}))["structuredContent"]["graphics"][0]["outputs"][0]["used_by"][0].clone();
    assert_eq!((used["name"].as_str(), used["up_to_date"].as_bool()), (Some("Icono"), Some(false)));
    let r = call(&mut s, "graphics_update", json!({}));
    assert_eq!(r["structuredContent"]["updated"].as_array().map(Vec::len), Some(1), "{r}");
    let back = call(&mut s, "document_apply_commands", json!({ "commands": r["structuredContent"]["inverse"] }));
    assert_eq!(back["isError"], false, "{back}");
    let r = call(&mut s, "graphic_export", json!({ "graphic": "Icono" }));
    assert!(r["structuredContent"]["files"].as_u64().unwrap() > 0, "{r}");
    assert_eq!(call(&mut s, "graphic_export", json!({ "graphic": "../x" }))["isError"], true);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn scenes_are_imported_checked_and_kept_inside_the_project() {
    let dir = project();
    let mut s = Server::new(&dir);
    assert_eq!(call(&mut s, "scene_new", json!({ "name": "Props" }))["isError"], false);
    assert_eq!(call(&mut s, "scene_new", json!({ "name": "Props" }))["isError"], true);
    std::fs::create_dir_all(dir.join("inbox")).unwrap();
    let obj = "o Caja\nv 0 0 0\nv 2 0 0\nv 0 2 0\nv 0 0 2\nvt 0 0\nvt 1 0\nvt 0 1\nvt 1 1\nf 1/1 3/3 2/2\nf 1/1 2/2 4/4\nf 1/1 4/4 3/3\nf 2/2 3/3 4/4\n";
    std::fs::write(dir.join("inbox/caja.obj"), obj).unwrap();
    std::fs::write(dir.join("fuera.obj"), obj).unwrap();

    for bad in ["../fuera.obj", "..", "", "nada.obj", &dir.join("fuera.obj").display().to_string()] {
        assert_eq!(call(&mut s, "scene_import", json!({ "scene": "Props", "file": bad }))["isError"], true, "{bad}");
    }
    let r = call(&mut s, "scene_import", json!({ "scene": "Props", "file": "caja.obj", "check": true }));
    assert_eq!((r["isError"].as_bool(), &r["structuredContent"]["applied"]), (Some(false), &Value::Null), "{r}");
    let r = call(&mut s, "scene_import", json!({ "scene": "Props", "file": "caja.obj" }));
    assert_eq!(r["isError"], false, "{r}");
    let root = r["structuredContent"]["plan"]["root"].clone();

    let list = call(&mut s, "scenes_list", json!({}))["structuredContent"]["scenes"][0].clone();
    assert_eq!(list["models"][0]["id"], root);
    assert_eq!(list["models"][0]["costs"].as_array().unwrap().len(), 3);
    let rename = |n: &str| json!({ "scene": "Props", "commands": [{ "command": "rename", "id": root, "name": n }] });
    let r = call(&mut s, "scene_apply_commands", rename("Cofre"));
    assert_eq!(r["isError"], false, "{r}");
    let back = call(&mut s, "scene_apply_commands", json!({ "scene": "Props", "commands": [r["structuredContent"]["inverse"]] }));
    assert_eq!(back["isError"], false, "{back}");
    let bad = call(&mut s, "scene_apply_commands", json!({ "scene": "Props", "commands": [{ "command": "set_property", "id": root, "property": "Text", "value": { "type": "string", "value": "x" } }] }));
    assert_eq!(bad["isError"], true);

    assert_eq!(call(&mut s, "scene_check", json!({ "scene": "Props" }))["isError"], false);
    let m = call(&mut s, "scenes_missing", json!({}))["structuredContent"].clone();
    assert_eq!((m["complete"].as_bool(), m["report"]["meshes"].as_array().map(Vec::len)), (Some(false), Some(1)), "{m}");
    let pre = call(&mut s, "export_preview", json!({}));
    assert!(pre["structuredContent"]["export_warnings"].to_string().contains("sin publicar"), "{pre}");
    let files = call(&mut s, "scene_export", json!({ "scene": "Props", "format": "obj" }))["structuredContent"]["files"].clone();
    assert!(files[0].as_str().unwrap().contains("exports"), "{files}");

    call(&mut s, "graphic_new", json!({ "preset": "emblem", "name": "Emblema" }));
    let r = call(&mut s, "scene_extrude", json!({ "scene": "Props", "graphic": "Emblema", "depth": 0.5 }));
    assert_eq!(r["isError"], false, "{r}");
    let r = call(&mut s, "scenes_update", json!({}));
    assert_eq!((r["isError"].as_bool(), r["structuredContent"]["volumes"].as_array().map(Vec::len)), (Some(false), Some(0)), "{r}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn clips_are_posed_sampled_and_baked_within_limits() {
    let dir = project();
    let mut s = Server::new(&dir);
    call(&mut s, "scene_new", json!({ "name": "Rigs" }));
    let new = json!({ "name": "Saludo", "scene": "Rigs", "template": "R15", "seconds": 1 });
    assert_eq!(call(&mut s, "animation_new", json!({ "name": "Larga", "scene": "Rigs", "template": "R15", "seconds": 4000 }))["isError"], true, "too long");
    assert_eq!(call(&mut s, "animations_list", json!({}))["structuredContent"]["rigs"], json!([]), "and no rig is left behind");
    let r = call(&mut s, "animation_new", new.clone());
    assert_eq!(r["isError"], false, "{r}");
    assert_eq!(call(&mut s, "animation_new", new)["isError"], true, "taken");
    let keys = json!({ "animation": "Saludo", "keys": [{ "part": "Head", "frame": 0 }, { "part": "Head", "frame": 30, "rotation": [30, 0, 0] }] });
    let r = call(&mut s, "animation_apply", keys);
    assert_eq!(r["isError"], false, "{r}");
    let v = call(&mut s, "animation_sample", json!({ "animation": "Saludo", "times": [0.5] }));
    assert!((v["structuredContent"]["samples"][0]["joints"]["Head"]["transform"]["rotation"][0].as_f64().unwrap() - 15.0).abs() < 1e-3, "{v}");
    let b = call(&mut s, "animation_bake", json!({ "animation": "Saludo" }));
    assert_eq!((b["isError"].as_bool(), b["structuredContent"]["reports"][0]["out_of_tolerance"].as_array().map(Vec::len)), (Some(false), Some(0)), "{b}");
    assert!(b["structuredContent"]["files"].as_array().unwrap().iter().all(|f| std::path::Path::new(f.as_str().unwrap()).exists()), "{b}");
    // Outside the clip, unknown parts and durations over the limit are refused.
    for bad in [json!([{ "part": "Head", "frame": 31 }]), json!([{ "part": "Cola", "frame": 0 }])] {
        assert_eq!(call(&mut s, "animation_apply", json!({ "animation": "Saludo", "keys": bad }))["isError"], true);
    }
    let i = call(&mut s, "animation_inspect", json!({ "animation": "Saludo" }))["structuredContent"].clone();
    let long = json!({ "animation": "Saludo", "commands": [{ "command": "set_property", "id": i["clip"], "property": "Length", "value": { "type": "number", "value": 100000.0 } }] });
    let e = call(&mut s, "animation_apply", long);
    assert_eq!(e["isError"], true, "{e}");
    assert!(!e.to_string().contains("comandos inválidos"), "the limit refused it, not the parser: {e}");
    assert_eq!(call(&mut s, "animation_sample", json!({ "animation": "Saludo", "times": [9.0] }))["isError"], true);
    let back = call(&mut s, "animation_apply", json!({ "animation": "Saludo", "commands": [r["structuredContent"]["inverse"]] }));
    assert_eq!(back["isError"], false, "{back}");
    assert_eq!(call(&mut s, "animation_inspect", json!({ "animation": "Saludo" }))["structuredContent"]["tracks"], json!([]));
    // Layers, restraints, another rig: the whole set or nothing.
    let bad = json!({ "animation": "Saludo", "edits": [{ "do": "layer", "name": "Capa" }, { "do": "lock", "part": "Cola", "from": 0, "to": 9 }] });
    assert_eq!(call(&mut s, "animation_edit", bad)["isError"], true);
    let r = call(&mut s, "animation_edit", json!({ "animation": "Saludo", "edits": [{ "do": "layer", "name": "Capa" }, { "do": "lock", "part": "LeftFoot", "from": 0, "to": 9 }] }));
    assert_eq!(r["isError"], false, "{r}");
    let i = call(&mut s, "animation_inspect", json!({ "animation": "Saludo" }))["structuredContent"].clone();
    assert_eq!((i["layers"].as_array().unwrap().len(), i["constraints"][0]["part"].as_str()), (1, Some("LeftFoot")), "{i}");
    assert_eq!(call(&mut s, "animation_diagnose", json!({ "animation": "Saludo" }))["structuredContent"]["found"], json!([]));
    let adapt = json!({ "animation": "Saludo", "name": "Saludo 2", "model": "R15" });
    let r = call(&mut s, "animation_retarget", adapt.clone());
    assert_eq!((r["isError"].as_bool(), r["structuredContent"]["map"]["not_copied"].as_array().map(Vec::len)), (Some(false), Some(0)), "{r}");
    assert_eq!(call(&mut s, "animation_retarget", adapt)["isError"], true, "taken");
    assert_eq!(call(&mut s, "animation_edit", json!({ "animation": "Saludo 2", "edits": [{ "do": "refresh" }] }))["isError"], false);
    let list = call(&mut s, "animations_list", json!({}))["structuredContent"].clone();
    assert_eq!((list["animations"].as_array().unwrap().iter().any(|a| a["name"] == "Saludo").then_some("Saludo"), list["rigs"][0]["joints"].as_u64()), (Some("Saludo"), Some(15)), "{list}");
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn videos_are_edited_exported_and_cancelled() {
    let dir = project();
    let mut s = Server::new(&dir);
    assert_eq!(call(&mut s, "video_new", json!({ "name": "Corto", "width": 64, "height": 36 }))["isError"], false);
    assert_eq!(call(&mut s, "video_new", json!({ "name": "Corto" }))["isError"], true, "taken");
    assert_eq!(call(&mut s, "video_new", json!({ "name": "Otro", "fps": "0" }))["isError"], true);
    let title = json!([{ "do": "text", "text": "Hola", "seconds": 2 }, { "do": "marker", "name": "Golpe", "at": 1.5, "game": true }]);
    let r = call(&mut s, "video_edit", json!({ "video": "Corto", "edits": title }));
    assert_eq!(r["isError"], false, "{r}");
    // All or nothing.
    let bad = json!([{ "do": "text", "text": "Otro", "seconds": 1, "at": 3 }, { "do": "media", "file": "assets/originals/nada.png" }]);
    assert_eq!(call(&mut s, "video_edit", json!({ "video": "Corto", "edits": bad }))["isError"], true);
    for (file, why) in [("../fuera.png", "outside the project"), ("C:/Windows/win.ini", "outside the project")] {
        assert_eq!(call(&mut s, "video_edit", json!({ "video": "Corto", "edits": [{ "do": "media", "file": file }] }))["isError"], true, "{why}");
        assert_eq!(call(&mut s, "media_probe", json!({ "file": file }))["isError"], true, "{why}");
    }
    let i = call(&mut s, "video_inspect", json!({ "video": "Corto" }))["structuredContent"].clone();
    assert_eq!((i["seconds"].as_f64(), i["markers"][0]["at"].as_f64()), (Some(2.0), Some(1.5)), "{i}");
    let f = call(&mut s, "video_frame", json!({ "video": "Corto", "at": 1, "width": 64 }));
    assert!(std::path::Path::new(f["structuredContent"]["path"].as_str().unwrap()).exists(), "{f}");
    assert_eq!(call(&mut s, "video_export", json!({ "video": "Corto", "format": "avi" }))["isError"], true);
    let job = call(&mut s, "video_export", json!({ "video": "Corto", "format": "gif" }))["structuredContent"]["job"].as_u64().unwrap();
    assert!(matches!(s.jobs.wait(job, Duration::from_secs(60)), Some(JobState::Done { .. })), "{:?}", s.jobs.list());
    assert!(dir.join("exports/Corto.gif").exists());
    // A long one is stopped, and what was there before stays.
    let long = json!([{ "do": "set", "item": i["lanes"][0]["items"][0]["id"], "property": "Duration", "value": 600 }]);
    assert_eq!(call(&mut s, "video_edit", json!({ "video": "Corto", "edits": long }))["isError"], false);
    let before = std::fs::read(dir.join("exports/Corto.gif")).unwrap();
    let r = call(&mut s, "video_export", json!({ "video": "Corto", "format": "gif" }));
    let job = r["structuredContent"]["job"].as_u64().unwrap();
    assert_eq!(call(&mut s, "jobs_cancel", json!({ "id": job }))["structuredContent"]["cancelled"], true);
    assert!(matches!(s.jobs.wait(job, Duration::from_secs(60)), Some(JobState::Cancelled)), "{:?}", s.jobs.list());
    assert_eq!(std::fs::read(dir.join("exports/Corto.gif")).unwrap(), before);
    let l = call(&mut s, "videos_list", json!({}))["structuredContent"].clone();
    assert_eq!((l["videos"].as_array().unwrap().len(), l["formats"].as_array().unwrap().len() > 5), (1, true), "{l}");
    std::fs::remove_dir_all(dir).ok();
}

mod creacion {
    use super::*;
    use creativity_particles::{Emitter, SimConfig, Vec3, VariantSweep};

    fn cfg() -> Value {
        let mut c = SimConfig::new(7, 1.0 / 30.0);
        let mut e = Emitter::point(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), 60.0);
        e.spread = 1.0;
        c.emitters.push(e);
        serde_json::to_value(c).unwrap()
    }

    fn ok(r: &Value) -> &Value {
        assert_eq!(r["isError"], false, "{r}");
        &r["structuredContent"]
    }

    #[test]
    fn listed_and_named() {
        let dir = project();
        let mut s = Server::new(&dir);
        let list = s.handle(json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/list" })).unwrap();
        let names: Vec<&str> = list["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
        for t in ["texture_bake", "particles_simulate", "particles_variants", "render_cpu", "webui_export", "webui_import", "relations_check", "effect_reduce", "seed_trials", "texture_paint", "texture_export", "particles_flipbook", "marker_fx"] {
            assert!(names.contains(&t), "{t}");
        }
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn texture_and_render_write_inside_exports() {
        let dir = project();
        let mut s = Server::new(&dir);
        let mut recipe = creativity_texturing::Recipe::new("Óxido");
        recipe.push(creativity_texturing::Layer::new("base", creativity_texturing::Surface::default()));
        let r = call(&mut s, "texture_bake", json!({ "recipe": recipe, "width": 16, "height": 16, "name": "../fuera" }));
        let out = ok(&r);
        assert_eq!(out["files"].as_array().unwrap().len(), 5);
        assert!(dir.join("exports/textures/___fuera_normal.png").is_file(), "{out}");
        let bad = call(&mut s, "texture_bake", json!({ "recipe": { "name": 3 } }));
        assert_eq!(bad["isError"], true);

        let r = call(&mut s, "render_cpu", json!({ "name": "cubo", "width": 24, "height": 16, "samples": 1,
            "meshes": [{ "positions": [[-1,-1,0],[1,-1,0],[0,1,0]], "triangles": [[0,1,2]], "color": [0.9,0.2,0.2] }],
            "camera": { "position": [0,0,4], "target": [0,0,0] } }));
        assert_eq!(ok(&r)["width"], 24);
        assert!(dir.join("exports/render/cubo.png").is_file());
        let bad = call(&mut s, "render_cpu", json!({ "meshes": [{ "positions": [[0,0,0]], "triangles": [[0,1,2]] }], "camera": { "position": [0,0,4], "target": [0,0,0] } }));
        assert!(bad["content"][0]["text"].as_str().unwrap().contains("vértice"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn texture_paint_and_export() {
        let dir = project();
        let mut s = Server::new(&dir);
        let mut recipe = creativity_texturing::Recipe::new("Pintura");
        recipe.push(creativity_texturing::Layer::new("base", creativity_texturing::Surface::default()));
        let stroke = creativity_texturing::PaintStroke::new(
            creativity_texturing::Brush::default(),
            creativity_texturing::PaintChannels { roughness: Some(0.1), ..Default::default() },
            vec![creativity_texturing::StrokePoint { uv: [0.2, 0.2], pressure: 1.0 }, creativity_texturing::StrokePoint { uv: [0.8, 0.8], pressure: 0.5 }],
        );
        let r = call(&mut s, "texture_paint", json!({ "recipe": recipe, "strokes": [stroke] }));
        let out = ok(&r).clone();
        assert_eq!(out["strokes_added"], 1);
        let painted: creativity_texturing::Recipe = serde_json::from_value(out["recipe"].clone()).unwrap();
        assert_ne!(painted, recipe);
        let bad = call(&mut s, "texture_paint", json!({ "recipe": recipe, "strokes": [{ "brush": { "radius": 5.0, "hardness": 0.5, "spacing": 0.25, "flow": 1.0, "seed": 0, "jitter": 0.0 }, "channels": {}, "points": [{ "uv": [0.1, 0.1], "pressure": 1.0 }] }] }));
        assert!(bad["content"][0]["text"].as_str().unwrap().contains("radio"), "{bad}");

        let r = call(&mut s, "texture_export", json!({ "recipe": painted, "preset": "orm", "size": 16, "name": "../orm" }));
        let out = ok(&r);
        let files = out["files"].as_array().unwrap();
        assert!(!files.is_empty());
        assert!(files.iter().all(|f| f.as_str().unwrap().contains("textures") && std::path::Path::new(f.as_str().unwrap()).is_file()), "{out}");
        assert!(dir.join("exports/textures").read_dir().unwrap().any(|e| e.unwrap().file_name().to_string_lossy().starts_with("___orm")), "{out}");
        assert_eq!(call(&mut s, "texture_export", json!({ "recipe": recipe, "preset": "nada" }))["isError"], true);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn flipbook_writes_atlas() {
        let dir = project();
        let mut s = Server::new(&dir);
        let r = call(&mut s, "particles_flipbook", json!({ "config": cfg(), "frames": 4, "steps_per_frame": 3, "atlas_size": 64, "name": "chispa" }));
        let out = ok(&r);
        assert_eq!(out["layout"], "Grid2x2");
        assert_eq!(out["frames"], 4);
        assert!(out["warnings"].is_array());
        assert!(dir.join("exports/flipbooks/chispa.png").is_file());
        let bad = call(&mut s, "particles_flipbook", json!({ "config": cfg(), "frames": 4, "atlas_size": 100 }));
        assert!(bad["content"][0]["text"].as_str().unwrap().contains("potencia de dos"), "{bad}");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn marker_fx_and_scene_render() {
        let dir = project();
        let mut s = Server::new(&dir);
        call(&mut s, "scene_new", json!({ "name": "Rigs" }));
        let r = call(&mut s, "animation_new", json!({ "name": "Golpe", "scene": "Rigs", "template": "R15", "seconds": 1 }));
        assert_eq!(r["isError"], false, "{r}");
        let p = Project::open(&dir).unwrap();
        let d = creativity_animation::flow::load(&p, "Golpe").unwrap();
        let (_, cmd) = creativity_animation::ops::add_marker(&d, 10.0, "Impacto", "").unwrap();
        let r = call(&mut s, "animation_apply", json!({ "animation": "Golpe", "commands": [cmd] }));
        assert_eq!(r["isError"], false, "{r}");

        let emitter = creativity_particles::Emitter::point(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 1.0, 0.0), 10.0);
        let burst = json!({ "marker": "Impacto", "socket": "RightHand", "emitter_name": "Chispas", "count": 12, "emitter": emitter });
        let r = call(&mut s, "marker_fx", json!({ "animation": "Golpe", "bursts": [burst], "name": "golpe/fx" }));
        let out = ok(&r).clone();
        assert_eq!(out["manifest"]["bindings"][0]["bone"], "RightHand", "{out}");
        assert!(out["luau"].as_str().unwrap().contains("Chispas"));
        assert!(!out["report"].as_array().unwrap().is_empty());
        assert!(dir.join("exports/fx/golpe_fx.lua").is_file() && dir.join("exports/fx/golpe_fx.fx.json").is_file());
        // Regenerado desde el manifiesto.
        let r = call(&mut s, "marker_fx", json!({ "manifest": out["manifest"], "name": "copia" }));
        assert_eq!(ok(&r)["luau"], out["luau"]);
        let bad = call(&mut s, "marker_fx", json!({ "animation": "Golpe", "bursts": [{ "marker": "Nada", "socket": "RightHand", "emitter_name": "X", "count": 1, "emitter": emitter }] }));
        assert_eq!(bad["isError"], true);

        let r = call(&mut s, "render_cpu", json!({ "document": "Rigs", "width": 16, "height": 12, "samples": 1, "bounces": 1, "denoise": true }));
        let out = ok(&r);
        assert!(out["parts"].as_u64().unwrap() > 0, "{out}");
        assert_eq!(out["denoised"], true);
        assert!(dir.join("exports/render/Rigs.png").is_file());
        assert_eq!(call(&mut s, "render_cpu", json!({ "document": "Nada" }))["isError"], true);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn particles_variants_reduce_and_seeds() {
        let dir = project();
        let mut s = Server::new(&dir);
        let r = call(&mut s, "particles_simulate", json!({ "config": cfg(), "steps": 30 }));
        assert!(ok(&r)["particles"].as_u64().unwrap() > 0);
        assert_eq!(call(&mut s, "particles_simulate", json!({ "config": cfg(), "steps": 99_999 }))["isError"], true);

        let sweep = VariantSweep { base: serde_json::from_value(cfg()).unwrap(), seeds: vec![1, 2], winds: vec![], density_scales: vec![0.5, 1.0], steps: 10, thumb_size: 8, view_min: Vec3::new(-2.0, -2.0, 0.0), view_max: Vec3::new(2.0, 2.0, 0.0) };
        let r = call(&mut s, "particles_variants", json!({ "sweep": sweep }));
        assert_eq!(ok(&r)["variants"].as_array().unwrap().len(), 4);

        let r = call(&mut s, "effect_reduce", json!({ "spec": { "config": cfg(), "atlas_size": 64, "steps": 20 }, "priority": "FlashDuration", "tolerance": 0.2 }));
        assert!(ok(&r)["chosen"].is_string());

        let r = call(&mut s, "seed_trials", json!({ "operator": "densidad", "params": { "factor": 0.5 }, "base": cfg(), "seeds": [1, 2, 3], "steps": 10, "thumbnail_size": 8 }));
        let out = ok(&r);
        assert_eq!(out["trials"].as_array().unwrap().len(), 3);
        assert_eq!(out["change"]["operator"], "densidad");
        let bad = call(&mut s, "seed_trials", json!({ "operator": "nada", "base": cfg(), "seeds": [1], "steps": 1 }));
        assert!(bad["content"][0]["text"].as_str().unwrap().contains("no encontrado"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn relations_suggest_and_roblox() {
        let dir = project();
        let mut s = Server::new(&dir);
        let bodies = json!([
            { "id": "marco", "position": [0,0,0], "anchored": true, "sockets": [{ "name": "bisagra", "position": [1,0,0], "normal": [1,0,0] }] },
            { "id": "puerta", "position": [1.1,0,0], "sockets": [{ "name": "bisagra", "position": [0,0,0], "normal": [-1,0,0] }] }
        ]);
        let joint = creativity_relations::Preset::Door.joint("j1", ("marco", "bisagra"), ("puerta", "bisagra"));
        let r = call(&mut s, "relations_check", json!({ "bodies": bodies, "relations": { "joints": [joint] }, "moving": "puerta", "reach": 1.0 }));
        let out = ok(&r);
        assert_eq!(out["valid"], true, "{out}");
        assert_eq!(out["roblox"]["joints"].as_array().unwrap().len(), 1);
        let r = call(&mut s, "relations_check", json!({ "bodies": bodies, "moving": "nadie" }));
        assert_eq!(r["isError"], true);
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn webui_round_trip_is_undoable() {
        let dir = project();
        let mut s = Server::new(&dir);
        let r = call(&mut s, "webui_export", json!({ "format": "html" }));
        let files = ok(&r)["files"].as_array().unwrap().clone();
        let html = std::fs::read_to_string(files[0].as_str().unwrap()).unwrap();
        let css = std::fs::read_to_string(files[1].as_str().unwrap()).unwrap();
        assert_eq!(ok(&call(&mut s, "webui_export", json!({ "format": "tsx" })))["files"].as_array().unwrap().len(), 1);
        assert_eq!(call(&mut s, "webui_export", json!({ "format": "pdf" }))["isError"], true);

        let same = call(&mut s, "webui_import", json!({ "html": html, "css": css, "check": true }));
        assert!(ok(&same)["changes"].as_array().unwrap().is_empty(), "{same}");
        let edited = html.replace(">100<", ">75<");
        assert_ne!(edited, html, "{html}");
        let r = call(&mut s, "webui_import", json!({ "html": edited, "css": css }));
        let out = ok(&r).clone();
        assert_eq!(out["applied"], true, "{out}");
        let r = call(&mut s, "document_apply_commands", json!({ "commands": [out["inverse"]] }));
        ok(&r);
        let inspect = call(&mut s, "project_inspect", json!({}));
        let hp = inspect["structuredContent"]["document"]["nodes"].as_array().unwrap().iter().find(|n| n["id"] == "hp").unwrap().clone();
        assert_eq!(hp["properties"]["Text"]["value"], "100");
        std::fs::remove_dir_all(dir).ok();
    }
}
