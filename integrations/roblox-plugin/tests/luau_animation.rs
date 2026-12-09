//! Runs the plugin's real Animation.lua under Luau against jobs made by the
//! Rust side, with a fake Animator that holds the last keyframe.

use creativity_animation::{export, ops, studio, template, Bound, Clip, Kind};
use creativity_core::{NodeId, ProjectId, Value};
use creativity_document::{Document, Node};
use creativity_scene::xf::{Quat, Vec3, Xf};
use creativity_scene::{rig, scene};
use creativity_sync::protocol::{AnimationJob, AnimationOp, AnimationResult, RigReport};
use mlua::{Function, Lua, LuaSerdeExt, SerializeOptions, Table};

struct Studio {
    lua: Lua,
}

impl Studio {
    fn new() -> Self {
        let lua = Lua::new();
        let env: Table = lua.load(include_str!("fake_roblox.lua")).eval().unwrap();
        let g = lua.globals();
        g.set("env", env).unwrap();
        g.set(
            "Protocol",
            lua.load(creativity_plugin::PROTOCOL_LUA)
                .eval::<Table>()
                .unwrap(),
        )
        .unwrap();
        g.set(
            "Animation",
            lua.load(creativity_plugin::ANIMATION_LUA)
                .eval::<Table>()
                .unwrap(),
        )
        .unwrap();
        lua.load(
            r#"
            env.workspace = env.Instance.new("Workspace")
            env.serverStorage = env.Instance.new("ServerStorage")
            env.replicatedStorage = env.Instance.new("ReplicatedStorage")
            anim = Animation.new(env, Protocol, "proyecto")
            function addRig(report)
                local model = env.Instance.new("Model")
                model.Name = report.model
                local parts = {}
                for _, p in report.parts do
                    local i = env.Instance.new(if p.mesh then "MeshPart" else "Part")
                    i.Name = p.name
                    i.Size = env.Vector3.new(p.size.x, p.size.y, p.size.z)
                    i.Color = env.Color3.new(p.color.r, p.color.g, p.color.b)
                    i.Transparency = 0
                    i.Anchored = true
                    i.CFrame = select(2, Protocol.readCFrame(env, p.cframe))
                    i.Parent = model
                    parts[p.name] = i
                end
                for _, j in report.joints do
                    if j.bone then
                        local b = env.Instance.new("Bone")
                        b.Name = j.part1
                        b.CFrame = select(2, Protocol.readCFrame(env, j.c0))
                        b.Parent = parts[j.part0]
                        parts[j.part1] = b
                        continue
                    end
                    local m = env.Instance.new("Motor6D")
                    m.Name = j.name
                    m.Part0, m.Part1 = parts[j.part0], parts[j.part1]
                    m.C0 = select(2, Protocol.readCFrame(env, j.c0))
                    m.C1 = select(2, Protocol.readCFrame(env, j.c1))
                    m.Parent = parts[j.part0]
                end
                local s = env.Instance.new("Script")
                s.Parent = model
                model.Parent = env.workspace
                return model
            end
            function run(job, model) return anim:run(job, { model }) end
            "#,
        )
        .exec()
        .unwrap();
        Self { lua }
    }
    fn value(&self, v: &impl serde::Serialize) -> mlua::Value {
        self.lua
            .to_value_with(
                v,
                SerializeOptions::new()
                    .serialize_none_to_null(false)
                    .serialize_unit_to_null(false),
            )
            .unwrap()
    }
    fn add(&self, r: &RigReport) -> Table {
        self.lua
            .globals()
            .get::<Function>("addRig")
            .unwrap()
            .call(self.value(r))
            .unwrap()
    }
    fn run(&self, job: &AnimationJob, model: &Table) -> AnimationResult {
        let r: mlua::Value = self
            .lua
            .globals()
            .get::<Function>("run")
            .unwrap()
            .call((self.value(job), model))
            .unwrap();
        self.lua.from_value(r).unwrap()
    }
    fn eval<T: mlua::FromLua>(&self, code: &str) -> T {
        self.lua.load(code).eval().unwrap()
    }
}

/// R15 with a key of every joint at each of the ten instants measured.
fn fixture() -> (Document, Document) {
    let mut s = Document::new_scene(ProjectId::new(), "Escena");
    let (m, c) = template::rig("R15").unwrap();
    c.apply(&mut s).unwrap();
    let mut d = ops::new_clip(&s, &m, "Ataque", 30.0, 5.0).unwrap();
    let joints = Bound::new(&d, &s).map(|b| ops::full_pose(&b, 0.0)).unwrap();
    for k in 0..10 {
        let pose: Vec<_> = joints
            .iter()
            .enumerate()
            .map(|(i, (j, n, _))| {
                (
                    j.clone(),
                    n.clone(),
                    Xf::new(
                        Vec3::new(0.0, 0.01 * k as f32, 0.0),
                        Quat::from_rotation_x(((i * 7 + k * 5) % 20) as f32 * 0.1 - 1.0),
                    ),
                )
            })
            .collect();
        ops::set_pose(&d, "pose", k as f64 * 15.0, &pose)
            .unwrap()
            .apply(&mut d)
            .unwrap();
    }
    ops::add_marker(&d, 45.0, "Golpe", "fuerte")
        .unwrap()
        .1
        .apply(&mut d)
        .unwrap();
    (s, d)
}

fn report(s: &Document, b: &Bound) -> RigReport {
    let parts = std::iter::once(&b.rig.root)
        .chain(b.rig.joints.iter().map(|j| &j.part1))
        .filter(|i| s.nodes[*i].class != "Bone")
        .map(|i| creativity_sync::protocol::RigPart {
            name: s.nodes[i].name.clone(),
            size: creativity_core::Vector3::new(1.0, 1.0, 1.0),
            cframe: scene::world(s, i).into(),
            color: creativity_core::Color3::rgb8(1, 2, 3),
            transparency: 0.0,
            shape: None,
            mesh: false,
        })
        .collect();
    RigReport {
        model: "R15".into(),
        parts,
        joints: studio::rig_spec(b).joints,
    }
}

fn job(id: u64, b: &Bound, op: AnimationOp) -> AnimationJob {
    AnimationJob {
        id,
        rig: studio::rig_spec(b),
        op,
    }
}

#[test]
fn ten_instants_measured_on_a_clone_match_and_the_rig_is_untouched() {
    let (s, d) = fixture();
    let b = Bound::new(&d, &s).unwrap();
    let st = Studio::new();
    let model = st.add(&report(&s, &b));
    let k = export::bake(&d, &b).unwrap();
    let r = st.run(
        &job(
            7,
            &b,
            AnimationOp::Compare {
                sequence: k.sequence.clone(),
                times: studio::instants(&b),
            },
        ),
        &model,
    );
    assert!(r.ok, "{}", r.message);
    assert_eq!(r.id, 7);
    let c = studio::compare(&b, &r).unwrap();
    assert!(c.ok(), "{c:?}");
    assert_eq!((c.instants.len(), c.markers), (10, (1, 1)));
    assert_eq!(
        st.eval::<usize>("return #env.workspace:GetChildren()"),
        1,
        "the clone is gone"
    );
    assert!(st.eval::<bool>("for _, i in env.workspace:GetDescendants() do if i.ClassName == 'Motor6D' and i.Transform then return false end end return true"));
}

#[test]
fn poses_go_to_one_clone_without_scripts() {
    let (s, d) = fixture();
    let b = Bound::new(&d, &s).unwrap();
    let st = Studio::new();
    let model = st.add(&report(&s, &b));
    for f in [0.0, 15.0, 15.0] {
        let r = st.run(
            &job(
                1,
                &b,
                AnimationOp::Pose {
                    transforms: studio::transforms(&b, f),
                },
            ),
            &model,
        );
        assert!(r.ok, "{}", r.message);
    }
    assert_eq!(st.eval::<usize>("return #env.workspace:GetChildren()"), 2);
    assert!(st.eval::<bool>("for _, i in anim.clone:GetDescendants() do if i.ClassName == 'Script' then return false end end return not anim.clone.Archivable"));
    // Only the root is held in place.
    assert_eq!(st.eval::<usize>("local n = 0 for _, i in anim.clone:GetDescendants() do if i.ClassName == 'Part' and i.Anchored then n += 1 end end return n"), 1);
    assert!(st.run(&job(2, &b, AnimationOp::Clear), &model).ok);
    assert_eq!(st.eval::<usize>("return #env.workspace:GetChildren()"), 1);
}

#[test]
fn another_rig_is_refused_by_name() {
    let (s, d) = fixture();
    let b = Bound::new(&d, &s).unwrap();
    let st = Studio::new();
    let base = report(&s, &b);
    let pose = || AnimationOp::Pose {
        transforms: studio::transforms(&b, 0.0),
    };
    let mut less = base.clone();
    less.joints.retain(|j| j.part1 != "LeftHand");
    assert!(st
        .run(&job(1, &b, pose()), &st.add(&less))
        .message
        .contains("LeftHand"));
    let mut moved = base.clone();
    moved
        .joints
        .iter_mut()
        .find(|j| j.part1 == "Head")
        .unwrap()
        .c0
        .y += 0.2;
    assert!(st
        .run(&job(1, &b, pose()), &st.add(&moved))
        .message
        .contains("otra pose base"));
    let mut more = base.clone();
    let mut tail = more.parts[1].clone();
    tail.name = "Cola".into();
    more.parts.push(tail);
    let mut j = more.joints[0].clone();
    j.part1 = "Cola".into();
    more.joints.push(j);
    assert!(st
        .run(&job(1, &b, pose()), &st.add(&more))
        .message
        .contains("16 uniones"));
}

#[test]
fn bones_are_compared_installed_and_brought_back() {
    let mut s = Document::new_scene(ProjectId::new(), "Escena");
    let node = |class: &str, name: &str, x: Xf| {
        Node::new(class, name).prop("CFrame", Value::CFrame(x.into()))
    };
    let model = node("Model", "Bicho", Xf::ID);
    let body = node("Part", "Cuerpo", Xf::ID);
    let a = node(
        "Bone",
        "Base",
        Xf::new(Vec3::new(0.3, 1.0, 0.0), Quat::from_rotation_z(0.4)),
    );
    let b = node(
        "Bone",
        "Punta",
        Xf::new(Vec3::new(0.0, 1.5, -0.2), Quat::from_rotation_x(-0.6)),
    );
    let (m, ids) = (
        model.id.clone(),
        [body.id.clone(), a.id.clone(), b.id.clone()],
    );
    s.insert(model, None, None).unwrap();
    s.insert(body, Some(m.clone()), None).unwrap();
    s.insert(a, Some(ids[0].clone()), None).unwrap();
    s.insert(b, Some(ids[1].clone()), None).unwrap();
    let mut d = ops::new_clip(&s, &m, "Menea", 30.0, 1.0).unwrap();
    for k in 0..10 {
        let x = |z: f32| Xf::new(Vec3::ZERO, Quat::from_rotation_z(z * k as f32 * 0.1));
        ops::set_pose(
            &d,
            "pose",
            k as f64 * 3.0,
            &[
                (ids[1].clone(), "Base".into(), x(1.0)),
                (ids[2].clone(), "Punta".into(), x(-2.0)),
            ],
        )
        .unwrap()
        .apply(&mut d)
        .unwrap();
    }
    let b = Bound::new(&d, &s).unwrap();
    assert!(b.rig.joints.iter().all(|j| j.id == j.part1));
    let st = Studio::new();
    let r = report(&s, &b);
    let model = st.add(&r);
    let k = export::bake(&d, &b).unwrap();
    let got = st.run(
        &job(
            1,
            &b,
            AnimationOp::Compare {
                sequence: k.sequence.clone(),
                times: studio::instants(&b),
            },
        ),
        &model,
    );
    let c = studio::compare(&b, &got).unwrap();
    assert!(c.ok(), "{c:?}");
    let got = st.run(
        &job(
            2,
            &b,
            AnimationOp::Install {
                sequence: k.sequence,
            },
        ),
        &model,
    );
    assert!(got.ok, "{}", got.message);
    assert_eq!(st.eval::<String>("local p = env.serverStorage:GetChildren()[1]:GetChildren()[1]:GetChildren()[2]:GetChildren()[1] return p.Name .. p:GetChildren()[1].Name .. p:GetChildren()[1]:GetChildren()[1].Name"), "CuerpoBasePunta");
    // A bone of hair is not the rig's, and a clip of parts does not mind bones.
    st.lua.globals().set("model", &model).unwrap();
    st.lua.load("local a = env.Instance.new('Accessory') local h = env.Instance.new('Part') local b = env.Instance.new('Bone') b.Name = 'Base' b.CFrame = env.CFrame.new(0, 0, 0, 0, 0, 0, 1) b.Parent = h h.Parent = a a.Parent = model").exec().unwrap();
    let back: mlua::Value = st.eval("return (anim:collectRig({ model }))");
    let back: RigReport = st.lua.from_value(back).unwrap();
    assert_eq!((back.parts.len(), back.joints.len()), (1, 2));
    let mut there = Document::new_scene(ProjectId::new(), "Otra");
    let i = studio::import(&there, &back).unwrap();
    i.command.apply(&mut there).unwrap();
    let rig = rig::read(&there, &i.model).unwrap();
    assert!(
        rig.joints.len() == 2
            && rig
                .joints
                .iter()
                .all(|j| there.nodes[&j.id].class == "Bone")
    );
    // Sent again after turning a bone: same identities, new bind pose.
    let mut turned = back.clone();
    turned
        .joints
        .iter_mut()
        .find(|j| j.part1 == "Punta")
        .unwrap()
        .c0
        .x += 0.5;
    let again = studio::import(&there, &turned).unwrap();
    again.command.apply(&mut there).unwrap();
    let after = rig::read(&there, &again.model).unwrap();
    assert!(
        again.model == i.model
            && after.joints[1].id == rig.joints[1].id
            && after.fingerprint != rig.fingerprint
    );
    let mut twice = back.clone();
    twice.joints[1].part1 = "Base".into();
    assert!(studio::import(&there, &twice)
        .unwrap_err()
        .contains("dos cosas"));
}

#[test]
fn the_controller_cuts_fires_each_cue_once_and_stops() {
    let (s, mut d) = fixture();
    for (f, x) in [(0.0, 5.0), (60.0, 50.0), (150.0, 60.0)] {
        ops::set_key(
            &d,
            Kind::Camera,
            &NodeId::from_raw(""),
            "Cam",
            f,
            Xf::at(Vec3::X * x),
            Some(50.0),
        )
        .unwrap()
        .apply(&mut d)
        .unwrap();
    }
    let k = Clip::read(&d)
        .unwrap()
        .track(Kind::Camera, &NodeId::from_raw(""))
        .unwrap()
        .keys[0]
        .id
        .clone();
    ops::set_ease(&d, &[k], "Constant", "Out")
        .apply(&mut d)
        .unwrap();
    for (f, target) in [(0.0, "inicio"), (75.0, "medio"), (150.0, "fin")] {
        creativity_animation::mix::add_cue(&d, f, "Vfx", target, 1.5)
            .unwrap()
            .1
            .apply(&mut d)
            .unwrap();
    }
    let run = |d: &Document, seconds: f64| -> String {
        let b = Bound::new(d, &s).unwrap();
        let lua = Lua::new();
        lua.load(
            r#"
            local C = {}
            C.new = function(x, ...) return { X = x, Lerp = function(a, b, k) return C.new(a.X + (b.X - a.X) * k) end } end
            CFrame = C
            "#,
        )
        .exec()
        .unwrap();
        let m: Table = lua
            .load(export::controller(&b, &export::bake_all(d, &b).unwrap()).unwrap())
            .eval()
            .unwrap();
        lua.globals().set("M", m).unwrap();
        lua.globals().set("seconds", seconds).unwrap();
        lua.load(
            r#"
            local out, cam, plays = {}, 0, ""
            local track = { Play = function() plays ..= "P" end, Stop = function() plays ..= "S" end }
            local run = M.start({
                tracks = { [M.sequences[1].name] = track },
                set = function(name, kind, cf, fov) cam = cf.X assert(kind == "Camera" and fov == 50) end,
                cue = function(c) table.insert(out, c.target) assert(c.kind == "Vfx" and c.value == 1.5) end,
            })
            run:step(0)
            for _ = 1, seconds * 60 do run:step(1 / 60) end
            return table.concat(out, ",") .. "|" .. plays .. "|" .. math.floor(cam + 0.5)
            "#,
        )
        .eval()
        .unwrap()
    };
    // Just before the cut the first shot is still there.
    assert_eq!(run(&d, 1.95), "inicio|P|5");
    assert_eq!(run(&d, 2.1), "inicio|P|50");
    assert_eq!(run(&d, 7.0), "inicio,medio,fin|PS|60");
    let id = creativity_animation::clip::root(&d).unwrap().id.clone();
    ops::set(&id, "Loop", Value::Bool(true))
        .apply(&mut d)
        .unwrap();
    assert!(
        run(&d, 7.0).starts_with("inicio,medio,fin,inicio|P|"),
        "{}",
        run(&d, 7.0)
    );
}

#[test]
fn installing_replaces_only_what_this_project_manages() {
    let (s, mut d) = fixture();
    let st = Studio::new();
    let model = st.add(&report(&s, &Bound::new(&d, &s).unwrap()));
    st.lua.load("local f = env.Instance.new('Folder') f.Name = 'CreativityAnimations' f.Parent = env.serverStorage local k = env.Instance.new('KeyframeSequence') k.Name = 'Ataque' k.Parent = f").exec().unwrap();
    let install = |d: &Document| {
        let b = Bound::new(d, &s).unwrap();
        let r = st.run(
            &job(
                1,
                &b,
                AnimationOp::Install {
                    sequence: export::bake(d, &b).unwrap().sequence,
                },
            ),
            &model,
        );
        assert!(r.ok, "{}", r.message);
    };
    let count = "return #env.serverStorage:GetChildren()[1]:GetChildren()";
    install(&d);
    assert_eq!(
        st.eval::<usize>(count),
        2,
        "the user's sequence with the same name stays"
    );
    assert_eq!(
        st.eval::<usize>("return #env.replicatedStorage:GetChildren()"),
        0,
        "nothing published, no link"
    );
    ops::record_published(&d, "123")
        .unwrap()
        .apply(&mut d)
        .unwrap();
    d.revision += 5;
    install(&d);
    install(&d);
    assert_eq!(st.eval::<usize>(count), 2);
    assert_eq!(st.eval::<String>("local c = env.replicatedStorage:GetChildren()[1]:GetChildren() return #c .. c[1].AnimationId"), "1rbxassetid://123");
    assert_eq!(st.eval::<f64>("return env.serverStorage:GetChildren()[1]:GetChildren()[2]:GetAttribute('CreativityRevision')") as u64, d.revision);
    // Poses hang by hierarchy and joints without keys weigh nothing.
    assert_eq!(st.eval::<String>("local k = env.serverStorage:GetChildren()[1]:GetChildren()[2]:GetChildren()[1] local p = k:GetChildren()[1] return p.Name .. p.Weight .. p:GetChildren()[1].Name"), "HumanoidRootPart0LowerTorso");
}

#[test]
fn malformed_data_never_errors_out() {
    let (s, d) = fixture();
    let b = Bound::new(&d, &s).unwrap();
    let st = Studio::new();
    let model = st.add(&report(&s, &b));
    let mut k = export::bake(&d, &b).unwrap().sequence;
    k.frames[3].time = f64::NAN;
    assert!(st
        .run(&job(1, &b, AnimationOp::Install { sequence: k }), &model)
        .message
        .contains("instante"));
    let mut k = export::bake(&d, &b).unwrap().sequence;
    k.priority = "Action; evil()".into();
    let r = st.run(
        &job(
            2,
            &b,
            AnimationOp::Compare {
                sequence: k,
                times: vec![],
            },
        ),
        &model,
    );
    assert!(!r.ok && r.message.contains("prioridad"));
    assert_eq!(st.eval::<usize>("return #env.workspace:GetChildren()"), 1);
    let r: Table = st
        .lua
        .globals()
        .get::<Function>("run")
        .unwrap()
        .call((st.lua.create_table().unwrap(), &model))
        .unwrap();
    assert!(!r.get::<bool>("ok").unwrap());
}

#[test]
fn a_selected_rig_comes_back_as_a_scene_model() {
    let (s, d) = fixture();
    let b = Bound::new(&d, &s).unwrap();
    let st = Studio::new();
    st.lua
        .globals()
        .set("model", st.add(&report(&s, &b)))
        .unwrap();
    let r: mlua::Value = st.eval("local extra = env.Instance.new('Part') extra.Name = 'Handle' extra.Parent = model return (anim:collectRig({ model:GetChildren()[1] }))");
    let r: RigReport = st.lua.from_value(r).unwrap();
    assert_eq!(
        (r.parts.len(), r.joints.len()),
        (16, 15),
        "loose parts are not the rig"
    );
    let mut there = Document::new_scene(ProjectId::new(), "Otra");
    let i = studio::import(&there, &r).unwrap();
    i.command.apply(&mut there).unwrap();
    let rig = rig::read(&there, &i.model).unwrap();
    assert!(rig::off_rest(&there, &rig).is_empty());
    // The clip made for the template accepts it: same joints by name.
    let m = ops::relink(&d, &there, &i.model).unwrap();
    let mut d2 = d.clone();
    m.command.apply(&mut d2).unwrap();
    let j = Clip::read(&d2)
        .unwrap()
        .track(Kind::Joint, &NodeId::from_raw(""))
        .is_none();
    assert!(j && Bound::new(&d2, &there).is_ok());
    let none: Option<String> = st.eval("return select(2, anim:collectRig({}))");
    assert!(none.unwrap().contains("Selecciona"));
}
