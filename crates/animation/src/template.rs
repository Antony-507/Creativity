//! Block rigs to start without Studio, with the joint and part names Roblox
//! uses. Proportions are those of the default block characters; a rig sent
//! from Studio is the one to use when the offsets must match exactly.

use creativity_commands::Command;
use creativity_core::{Color3, NodeId, Value, Vector3};
use creativity_document::Node;
use creativity_scene::ops::cf;
use creativity_scene::xf::{Mat3, Quat, Vec3, Xf};
use std::collections::BTreeMap;

pub const NAMES: &[&str] = &["R15", "R6"];

type P = (&'static str, [f32; 3]);
type J = (&'static str, &'static str, &'static str, Xf, Xf);

fn v(x: f32, y: f32, z: f32) -> Xf {
    Xf::at(Vec3::new(x, y, z))
}

fn r15() -> (Vec<P>, Vec<J>) {
    let mut p: Vec<P> = vec![("HumanoidRootPart", [2.0, 2.0, 1.0]), ("LowerTorso", [2.0, 0.4, 1.0]), ("UpperTorso", [2.0, 1.6, 1.0]), ("Head", [1.2, 1.2, 1.2])];
    let mut j: Vec<J> = vec![
        ("Root", "HumanoidRootPart", "LowerTorso", v(0.0, -1.0, 0.0), v(0.0, -0.2, 0.0)),
        ("Waist", "LowerTorso", "UpperTorso", v(0.0, 0.2, 0.0), v(0.0, -0.8, 0.0)),
        ("Neck", "UpperTorso", "Head", v(0.0, 0.8, 0.0), v(0.0, -0.6, 0.0)),
    ];
    for (s, names) in [
        (1.0, ["RightUpperArm", "RightLowerArm", "RightHand", "RightShoulder", "RightElbow", "RightWrist", "RightUpperLeg", "RightLowerLeg", "RightFoot", "RightHip", "RightKnee", "RightAnkle"]),
        (-1.0, ["LeftUpperArm", "LeftLowerArm", "LeftHand", "LeftShoulder", "LeftElbow", "LeftWrist", "LeftUpperLeg", "LeftLowerLeg", "LeftFoot", "LeftHip", "LeftKnee", "LeftAnkle"]),
    ] {
        let [ua, la, h, sh, el, wr, ul, ll, f, hip, kn, an] = names;
        p.extend([(ua, [1.0, 1.168, 1.0]), (la, [1.0, 1.052, 1.0]), (h, [1.0, 0.3, 1.0]), (ul, [1.0, 1.216, 1.0]), (ll, [1.0, 1.193, 1.0]), (f, [1.0, 0.3, 1.0])]);
        j.extend([
            (sh, "UpperTorso", ua, v(s, 0.563, 0.0), v(-0.5 * s, 0.394, 0.0)),
            (el, ua, la, v(0.0, -0.334, 0.0), v(0.0, 0.259, 0.0)),
            (wr, la, h, v(0.0, -0.501, 0.0), v(0.0, 0.125, 0.0)),
            (hip, "LowerTorso", ul, v(0.5 * s, -0.2, 0.0), v(0.0, 0.421, 0.0)),
            (kn, ul, ll, v(0.0, -0.401, 0.0), v(0.0, 0.379, 0.0)),
            (an, ll, f, v(0.0, -0.547, 0.0), v(0.0, 0.102, 0.0)),
        ]);
    }
    (p, j)
}

fn r6() -> (Vec<P>, Vec<J>) {
    // Rows of the rotations Roblox gives R6 joints.
    const UP: [[f32; 3]; 3] = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]];
    const RIGHT: [[f32; 3]; 3] = [[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]];
    const LEFT: [[f32; 3]; 3] = [[0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]];
    let m = |x: f32, y: f32, z: f32, rows: [[f32; 3]; 3]| Xf::new(Vec3::new(x, y, z), Quat::from_mat3(&Mat3::from_cols_array_2d(&rows).transpose()));
    let p: Vec<P> = vec![
        ("HumanoidRootPart", [2.0, 2.0, 1.0]),
        ("Torso", [2.0, 2.0, 1.0]),
        ("Head", [2.0, 1.0, 1.0]),
        ("Right Arm", [1.0, 2.0, 1.0]),
        ("Left Arm", [1.0, 2.0, 1.0]),
        ("Right Leg", [1.0, 2.0, 1.0]),
        ("Left Leg", [1.0, 2.0, 1.0]),
    ];
    let j: Vec<J> = vec![
        ("RootJoint", "HumanoidRootPart", "Torso", m(0.0, 0.0, 0.0, UP), m(0.0, 0.0, 0.0, UP)),
        ("Neck", "Torso", "Head", m(0.0, 1.0, 0.0, UP), m(0.0, -0.5, 0.0, UP)),
        ("Right Shoulder", "Torso", "Right Arm", m(1.0, 0.5, 0.0, RIGHT), m(-0.5, 0.5, 0.0, RIGHT)),
        ("Left Shoulder", "Torso", "Left Arm", m(-1.0, 0.5, 0.0, LEFT), m(0.5, 0.5, 0.0, LEFT)),
        ("Right Hip", "Torso", "Right Leg", m(1.0, -1.0, 0.0, RIGHT), m(0.5, 1.0, 0.0, RIGHT)),
        ("Left Hip", "Torso", "Left Leg", m(-1.0, -1.0, 0.0, LEFT), m(-0.5, 1.0, 0.0, LEFT)),
    ];
    (p, j)
}

/// A model with that rig, standing on the floor.
pub fn rig(name: &str) -> Result<(NodeId, Command), String> {
    let (parts, joints) = match name {
        "R15" => r15(),
        "R6" => r6(),
        _ => return Err(format!("no hay plantilla «{name}»: usa {}", NAMES.join(" o "))),
    };
    let mut at: BTreeMap<&str, Xf> = BTreeMap::from([("HumanoidRootPart", Xf::ID)]);
    for (_, p0, p1, c0, c1) in &joints {
        let x = creativity_scene::rig::part1(at[p0], *c0, Xf::ID, *c1);
        at.insert(p1, x);
    }
    let low = parts.iter().map(|(n, s)| at[n].p.y - s[1] / 2.0).fold(f32::MAX, f32::min);
    let model = Node::new("Model", name).prop("CFrame", cf(Xf::at(Vec3::new(0.0, -low, 0.0))));
    let root = model.id.clone();
    let mut out = vec![Command::CreateNode { node: model, parent: None, index: None }];
    let mut ids: BTreeMap<&str, NodeId> = BTreeMap::new();
    for (n, s) in &parts {
        let shell = *n == "HumanoidRootPart";
        let color = if n.contains("Torso") {
            Color3::rgb8(13, 105, 172)
        } else if n.contains("Leg") || n.contains("Foot") {
            Color3::rgb8(75, 151, 75)
        } else {
            Color3::rgb8(245, 205, 48)
        };
        let node = Node::new("Part", n)
            .prop("CFrame", cf(at[n]))
            .prop("Size", Value::Vector3(Vector3::new(s[0], s[1], s[2])))
            .prop("Color", Value::Color3(color))
            .prop("Material", Value::enum_item("Material", "SmoothPlastic"))
            .prop("Transparency", Value::Number(if shell { 1.0 } else { 0.0 }))
            .prop("Anchored", Value::Bool(shell))
            .prop("CanCollide", Value::Bool(false));
        ids.insert(n, node.id.clone());
        out.push(Command::CreateNode { node, parent: Some(root.clone()), index: None });
    }
    for (n, p0, p1, c0, c1) in joints {
        let node = Node::new("Motor6D", n).prop("Part0", Value::Ref(ids[p0].clone())).prop("Part1", Value::Ref(ids[p1].clone())).prop("C0", cf(c0)).prop("C1", cf(c1));
        out.push(Command::CreateNode { node, parent: Some(ids[p0].clone()), index: None });
    }
    Ok((root, Command::Group { label: format!("Rig {name}"), commands: out }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::ProjectId;
    use creativity_document::Document;
    use creativity_scene::{rig as srig, scene};

    #[test]
    fn templates_are_valid_rigs_at_rest_on_the_floor() {
        for (name, joints) in [("R15", 15), ("R6", 6)] {
            let mut d = Document::new_scene(ProjectId::new(), "t");
            let (m, c) = rig(name).unwrap();
            c.apply(&mut d).unwrap();
            assert!(scene::check(&d).is_empty(), "{:?}", scene::check(&d));
            let r = srig::read(&d, &m).unwrap();
            assert_eq!(r.joints.len(), joints);
            assert!(srig::off_rest(&d, &r).is_empty(), "{:?}", srig::off_rest(&d, &r));
            let (lo, hi) = scene::bounds(&d, &[m], Xf::ID).unwrap();
            assert!(lo.y.abs() < 1e-3 && (4.5..6.0).contains(&hi.y), "{lo} {hi}");
            // Facing -Z, left is -X.
            let left = d.nodes.values().find(|n| n.class == "Part" && n.name.starts_with("Left")).unwrap();
            assert!(scene::world(&d, &left.id).p.x < 0.0);
        }
        assert!(rig("R7").is_err());
    }
}
