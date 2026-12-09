//! Runs the plugin's real Protocol.lua under Luau (mlua) against batches
//! produced by the Rust planner, and checks that the plugin ends in exactly
//! the state the planner expects.

use creativity_core::{ProjectId, SessionId, Value};
use creativity_document::Document;
use creativity_sync::protocol::{Batch, PollResponse, SnapNode};
use creativity_sync::{Policy, SessionSync, Snapshot};
use mlua::{Lua, LuaSerdeExt, SerializeOptions, Table};
use std::collections::BTreeMap;

const FAKE: &str = include_str!("fake_roblox.lua");

struct Harness {
    lua: Lua,
}

impl Harness {
    fn new(project_id: &ProjectId) -> Self {
        let lua = Lua::new();
        let env: Table = lua.load(FAKE).set_name("fake_roblox").eval().unwrap();
        let schema: Table = lua
            .load(creativity_roblox::schema_lua())
            .set_name("Schema")
            .eval()
            .unwrap();
        let protocol: Table = lua
            .load(creativity_plugin::PROTOCOL_LUA)
            .set_name("Protocol")
            .eval()
            .unwrap();
        let g = lua.globals();
        g.set("env", env.clone()).unwrap();
        g.set("Protocol", protocol).unwrap();
        g.set("Schema", schema).unwrap();
        g.set("projectId", project_id.to_string()).unwrap();
        lua.load(
            r#"
            container = env.Instance.new("StarterGui")
            world = env.Instance.new("Workspace")
            containers = { StarterGui = container, Workspace = world }
            proto = Protocol.new(env, Schema, projectId)
            proto:scan(containers)
            function receive(batch)
                proto:scan(containers)
                if batch.base_revision ~= proto:revision() then
                    return { ok = false, code = "stale_base" }
                end
                local errors = proto:validate(batch)
                if #errors > 0 then return { ok = false, code = "validation", errors = errors } end
                errors = proto:prepare(batch)
                if #errors > 0 then return { ok = false, code = "validation", errors = errors } end
                local ok, errs = proto:apply(batch)
                return { ok = ok, errors = errs }
            end
            function snapshot()
                proto:scan(containers)
                return proto:snapshot()
            end
            function revision()
                proto:scan(containers)
                return proto:revision()
            end
            "#,
        )
        .exec()
        .unwrap();
        Self { lua }
    }

    fn receive(&self, batch: &Batch) -> (bool, Option<String>) {
        let opts = SerializeOptions::new()
            .serialize_none_to_null(false)
            .serialize_unit_to_null(false);
        let v = self.lua.to_value_with(batch, opts).unwrap();
        let f: mlua::Function = self.lua.globals().get("receive").unwrap();
        let r: Table = f.call(v).unwrap();
        let ok: bool = r.get("ok").unwrap();
        let mut msg: Option<String> = r.get("code").unwrap();
        if let Ok(errs) = r.get::<Table>("errors") {
            if let Ok(first) = errs.get::<Table>(1) {
                msg = Some(format!(
                    "{} | {}",
                    msg.unwrap_or_default(),
                    first.get::<String>("message").unwrap()
                ));
            }
        }
        (ok, msg)
    }

    fn snapshot(&self) -> Snapshot {
        let f: mlua::Function = self.lua.globals().get("snapshot").unwrap();
        let t: mlua::Value = f.call(()).unwrap();
        let nodes: Vec<SnapNode> = self.lua.from_value(t).unwrap();
        Snapshot::from_nodes(nodes)
    }

    fn revision(&self) -> u64 {
        let f: mlua::Function = self.lua.globals().get("revision").unwrap();
        f.call::<f64>(()).unwrap() as u64
    }
}

fn round_trip(sync: &mut SessionSync, h: &Harness, doc: &Document) -> (bool, Option<String>) {
    sync.begin(doc, Policy::Merge, &BTreeMap::new()).unwrap();
    let PollResponse::Batch { batch } = sync.poll(300) else {
        return (true, None);
    };
    let (ok, msg) = h.receive(&batch);
    let ack = creativity_sync::protocol::Ack {
        batch_id: batch.batch_id.clone(),
        ok,
        applied_revision: if ok {
            batch.target_revision
        } else {
            batch.base_revision
        },
        errors: vec![],
        code: msg.clone(),
        snapshot: None,
    };
    sync.ack(ack);
    (ok, msg)
}

fn normalize(mut s: Snapshot) -> Snapshot {
    // Lua numbers are doubles; compare through JSON to ignore f32/f64 noise.
    for n in s.nodes.values_mut() {
        for v in n.properties.values_mut() {
            if let Value::Number(x) = v {
                *x = (*x * 1000.0).round() / 1000.0;
            }
        }
    }
    s
}

#[test]
fn hud_template_applies_and_matches_planner() {
    let pid = ProjectId::new();
    let mut doc = creativity_roblox::hud_template(pid.clone());
    // Give the icon an image id so the whole template is exportable.
    let icon = doc.find_by_name("AbilityIcon").unwrap().id.clone();
    doc.set_property(
        &icon,
        "Image",
        Some(Value::Content("rbxassetid://123".into())),
    )
    .unwrap();
    let h = Harness::new(&pid);
    let mut sync = SessionSync::new(SessionId::new(), pid, 0, Snapshot::default(), None);

    let (ok, msg) = round_trip(&mut sync, &h, &doc);
    assert!(ok, "{msg:?}");
    let expected = Snapshot::from_document(&doc);
    let got = h.snapshot();
    assert_eq!(got.nodes.len(), expected.nodes.len());
    assert_eq!(normalize(got.clone()).nodes, normalize(expected).nodes);
    assert_eq!(h.revision(), 1);

    // Three successive edits; the plugin never duplicates.
    let label = doc.find_by_name("HealthLabel").unwrap().id.clone();
    for t in ["60 / 100", "40 / 100", "20 / 100"] {
        doc.set_property(&label, "Text", Some(Value::String(t.into())))
            .unwrap();
        assert!(round_trip(&mut sync, &h, &doc).0);
    }
    let got = h.snapshot();
    assert_eq!(got.nodes.len(), Snapshot::from_document(&doc).nodes.len());
    assert_eq!(
        got.nodes[&label].properties["Text"],
        Value::String("20 / 100".into())
    );
    assert_eq!(h.revision(), 4);

    // Nine-slice and atlas regions.
    let v = |x, y| creativity_core::Vector2 { x, y };
    let center = Value::Rect(creativity_core::Rect {
        min: v(8.0, 8.0),
        max: v(24.0, 24.0),
    });
    doc.set_property(&icon, "SliceCenter", Some(center.clone()))
        .unwrap();
    doc.set_property(&icon, "ImageRectSize", Some(Value::Vector2(v(64.0, 64.0))))
        .unwrap();
    assert!(round_trip(&mut sync, &h, &doc).0);
    assert_eq!(h.snapshot().nodes[&icon].properties["SliceCenter"], center);

    // Reset a property to the class default.
    doc.set_property(&label, "TextSize", None).unwrap();
    assert!(round_trip(&mut sync, &h, &doc).0);
    assert!(!h.snapshot().nodes[&label]
        .properties
        .contains_key("TextSize"));
}

#[test]
fn partial_failure_is_compensated() {
    let pid = ProjectId::new();
    let mut doc = creativity_roblox::hud_template(pid.clone());
    let icon = doc.find_by_name("AbilityIcon").unwrap().id.clone();
    doc.set_property(
        &icon,
        "Image",
        Some(Value::Content("rbxassetid://1".into())),
    )
    .unwrap();
    let h = Harness::new(&pid);
    let mut sync = SessionSync::new(SessionId::new(), pid, 0, Snapshot::default(), None);
    assert!(round_trip(&mut sync, &h, &doc).0);
    let before = h.snapshot();

    // Rename + a property the fake rejects at apply time ("boom").
    let label = doc.find_by_name("HealthLabel").unwrap().id.clone();
    doc.get_mut(&label).unwrap().name = "Renamed".into();
    doc.set_property(&label, "Text", Some(Value::String("boom".into())))
        .unwrap();
    let (ok, msg) = round_trip(&mut sync, &h, &doc);
    assert!(!ok);
    assert!(msg.unwrap().contains("simulated"));
    assert_eq!(
        h.snapshot(),
        before,
        "everything applied before the failure was reverted"
    );
    assert_eq!(h.revision(), 1);
}

#[test]
fn validation_rejects_without_mutating() {
    let pid = ProjectId::new();
    let h = Harness::new(&pid);
    let bad = serde_json::json!({
        "protocol_version": 1, "project_id": pid.to_string(), "session_id": "s", "batch_id": "b",
        "base_revision": 0, "target_revision": 1,
        "operations": [
            { "op": "create", "node_id": "n1", "class": "ScreenGui", "name": "G", "properties": {} },
            { "op": "create", "node_id": "n2", "class": "Script", "name": "Evil", "parent_id": "n1", "properties": {} }
        ]
    });
    let batch: Batch = serde_json::from_value(bad).unwrap();
    let (ok, msg) = h.receive(&batch);
    assert!(!ok);
    assert!(msg.unwrap().contains("clase no permitida"));
    assert!(h.snapshot().nodes.is_empty());

    let other_project = serde_json::json!({
        "protocol_version": 1, "project_id": "prj-other", "session_id": "s", "batch_id": "b2",
        "base_revision": 0, "target_revision": 1,
        "operations": [ { "op": "create", "node_id": "n1", "class": "ScreenGui", "name": "G", "properties": {} } ]
    });
    let (ok, _) = h.receive(&serde_json::from_value(other_project).unwrap());
    assert!(!ok);

    let bad_enum = serde_json::json!({
        "protocol_version": 1, "project_id": pid.to_string(), "session_id": "s", "batch_id": "b3",
        "base_revision": 0, "target_revision": 1,
        "operations": [ { "op": "create", "node_id": "n1", "class": "ScreenGui", "name": "G",
            "properties": { "ZIndexBehavior": { "type": "enum", "value": { "enum": "ZIndexBehavior", "item": "Nope" } } } } ]
    });
    let (ok, msg) = h.receive(&serde_json::from_value(bad_enum).unwrap());
    assert!(!ok, "{msg:?}");
}

#[test]
fn delete_subtree_and_duplicates_detected() {
    let pid = ProjectId::new();
    let mut doc = creativity_roblox::hud_template(pid.clone());
    let icon = doc.find_by_name("AbilityIcon").unwrap().id.clone();
    doc.set_property(
        &icon,
        "Image",
        Some(Value::Content("rbxassetid://1".into())),
    )
    .unwrap();
    let h = Harness::new(&pid);
    let mut sync = SessionSync::new(SessionId::new(), pid, 0, Snapshot::default(), None);
    assert!(round_trip(&mut sync, &h, &doc).0);
    let btn = doc.find_by_name("AbilityButton").unwrap().id.clone();
    doc.remove(&btn).unwrap();
    assert!(round_trip(&mut sync, &h, &doc).0);
    assert_eq!(
        h.snapshot().nodes.len(),
        Snapshot::from_document(&doc).nodes.len()
    );

    // Simulate Ctrl+D in Studio on the health label.
    h.lua
        .load(
            r#"
            local label
            for _, d in container:GetDescendants() do if d.Name == "HealthLabel" then label = d end end
            local copy = env.Instance.new("TextLabel")
            copy:SetAttribute(Protocol.ATTR_PROJECT, projectId)
            copy:SetAttribute(Protocol.ATTR_NODE, label:GetAttribute(Protocol.ATTR_NODE))
            copy.Parent = label.Parent
            proto:scan(containers)
            assert(#proto.duplicates == 1, "duplicate not detected")
            "#,
        )
        .exec()
        .unwrap();
}

fn prop(
    doc: &mut Document,
    parent: Option<&creativity_core::NodeId>,
    class: &str,
    name: &str,
    props: &[(&str, Value)],
) -> creativity_core::NodeId {
    let mut n = creativity_document::Node::new(class, name);
    for (k, v) in props {
        n.properties.insert(k.to_string(), v.clone());
    }
    let id = n.id.clone();
    doc.insert(n, parent.cloned(), None).unwrap();
    id
}

#[test]
fn a_prop_goes_to_workspace_with_its_meshes_and_joints() {
    use creativity_core::{CFrame, Vector3};
    let pid = ProjectId::new();
    let mut doc = creativity_roblox::hud_template(pid.clone());
    let gui_nodes = Snapshot::from_document(&doc).nodes.len();
    // A rotation that a wrong matrix or quaternion order cannot survive.
    let cf = |x: f32| {
        Value::CFrame(CFrame {
            x,
            y: 2.0,
            z: -3.0,
            qx: 0.182_574_19,
            qy: 0.365_148_37,
            qz: 0.547_722_6,
            qw: 0.730_296_7,
        })
    };
    let mesh = |id: u32| Value::Content(format!("rbxassetid://{id}"));
    let m = prop(&mut doc, None, "Model", "Farol", &[("WorldPivot", cf(1.0))]);
    let box3 = Value::Vector3(Vector3::new(2.0, 3.0, 4.0));
    let part = |id: u32| {
        [
            ("MeshId", mesh(id)),
            ("Size", box3.clone()),
            ("CFrame", cf(id as f32)),
            (
                "CollisionFidelity",
                Value::enum_item("CollisionFidelity", "Hull"),
            ),
            (
                "RenderFidelity",
                Value::enum_item("RenderFidelity", "Precise"),
            ),
            ("Anchored", Value::Bool(true)),
        ]
    };
    // The joint is first in the tree and points forward.
    let a = prop(&mut doc, Some(&m), "MeshPart", "A", &part(77));
    let j = prop(&mut doc, Some(&a), "Motor6D", "J", &[("C0", cf(0.5))]);
    let b = prop(&mut doc, Some(&m), "MeshPart", "B", &part(77));
    prop(
        &mut doc,
        Some(&b),
        "SurfaceAppearance",
        "S",
        &[
            ("ColorMap", mesh(5)),
            ("AlphaMode", Value::enum_item("AlphaMode", "Overlay")),
        ],
    );
    doc.set_property(&j, "Part0", Some(Value::Ref(a.clone())))
        .unwrap();
    doc.set_property(&j, "Part1", Some(Value::Ref(b.clone())))
        .unwrap();
    let h = Harness::new(&pid);
    let mut sync = SessionSync::new(SessionId::new(), pid, 0, Snapshot::default(), None);
    let (ok, msg) = round_trip(&mut sync, &h, &doc);
    assert!(ok, "{msg:?}");
    let same = |h: &Harness, d: &Document| {
        let want = Snapshot::from_document(d);
        let got = h.snapshot().settle(&want);
        for (id, n) in &want.nodes {
            assert_eq!(got.nodes.get(id), Some(n));
        }
        assert_eq!(got.nodes.len(), want.nodes.len());
    };
    same(&h, &doc);
    h.lua.load("assert(#world:GetChildren() == 1 and #container:GetChildren() == 1 and #env.loaded == 1, 'each service gets its own; the mesh loads once')").exec().unwrap();
    assert!(gui_nodes > 3);

    // A new mesh keeps the part, its size and its references.
    doc.set_property(&b, "MeshId", Some(mesh(88))).unwrap();
    doc.set_property(
        &b,
        "CollisionFidelity",
        Some(Value::enum_item("CollisionFidelity", "Box")),
    )
    .unwrap();
    assert!(round_trip(&mut sync, &h, &doc).0);
    same(&h, &doc);

    // A mesh that cannot be loaded stops the batch before anything changes.
    let before = (h.snapshot(), h.revision());
    let mut broken = doc.clone();
    broken.set_property(&b, "MeshId", Some(mesh(404))).unwrap();
    broken.get_mut(&m).unwrap().name = "Otro".into();
    let (ok, msg) = round_trip(&mut sync, &h, &broken);
    assert!(!ok && msg.unwrap().contains("no se pudo cargar la malla"));
    assert_eq!((h.snapshot(), h.revision()), before);

    // An imported mesh is recognised by its name.
    h.lua
        .load(
            r#"
            local model = env.Instance.new("Model")
            local p = env.createMesh("rbxassetid://31", env.Enum.CollisionFidelity.Default, env.Enum.RenderFidelity.Precise)
            p.Name = "cr_00aa11bb22cc33dd"
            p.Parent = model
            local other = env.createMesh("rbxassetid://32", env.Enum.CollisionFidelity.Default, env.Enum.RenderFidelity.Precise)
            other.Name = "Silla"
            other.Parent = model
            local found = Protocol.collectMeshes({ model })
            assert(#found == 1 and found[1].name == "cr_00aa11bb22cc33dd" and found[1].mesh_id == "rbxassetid://31")
            "#,
        )
        .exec()
        .unwrap();
}

#[test]
fn main_plugin_script_compiles_as_luau() {
    let lua = Lua::new();
    lua.load(creativity_plugin::MAIN_LUA)
        .set_name("CreativityBridge")
        .into_function()
        .expect("syntax error in CreativityBridge.server.lua");
    lua.load(creativity_plugin::PROTOCOL_LUA)
        .set_name("Protocol")
        .into_function()
        .unwrap();
}

/// Images arrive as RGBA in base64; the plugin decodes them into a buffer.
#[test]
fn base64_pixels_decode_to_the_same_bytes() {
    use base64::Engine;
    let lua = Lua::new();
    let protocol: Table = lua.load(creativity_plugin::PROTOCOL_LUA).set_name("Protocol").eval().unwrap();
    lua.globals().set("Protocol", protocol).unwrap();
    for len in [0usize, 1, 2, 3, 4, 5, 1000, 4096] {
        let bytes: Vec<u8> = (0..len).map(|i| (i * 37 % 256) as u8).collect();
        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
        let back: mlua::String = lua.load(format!("return buffer.tostring(Protocol.decodeBase64({b64:?}))")).eval().unwrap();
        assert_eq!(back.as_bytes().to_vec(), bytes, "length {len}");
    }
}
