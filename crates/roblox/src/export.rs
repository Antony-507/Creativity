//! Local `.rbxmx` export through rbx-dom. Managed instances carry the same
//! identity attributes the Studio plugin uses, so a model inserted by hand
//! is recognised by the bridge later instead of being duplicated.

use creativity_core::Value;
use creativity_document::Document;
use rbx_dom_weak::{InstanceBuilder, WeakDom};
use rbx_types::{Attributes, CFrame, Color3, Enum, Matrix3, Rect, UDim, UDim2, Variant, Vector2, Vector3};

pub const ATTR_PROJECT: &str = "CreativityProject";
pub const ATTR_NODE: &str = "CreativityNode";
pub const ATTR_PROPS: &str = "CreativityProps";

fn to_variant(class: &str, prop: &str, v: &Value) -> Result<Variant, String> {
    Ok(match v {
        Value::String(s) => Variant::String(s.clone()),
        Value::Content(s) => Variant::Content(s.clone().into()),
        Value::Number(n) => {
            // Integer-typed properties must be written as Int32 for rbxmx.
            match prop {
                "BorderSizePixel" | "ZIndex" | "LayoutOrder" | "DisplayOrder" => Variant::Int32(*n as i32),
                _ => Variant::Float32(*n as f32),
            }
        }
        Value::Bool(b) => Variant::Bool(*b),
        Value::Color3(c) => Variant::Color3(Color3::new(c.r, c.g, c.b)),
        Value::UDim(u) => Variant::UDim(UDim::new(u.scale, u.offset)),
        Value::UDim2(u) => Variant::UDim2(UDim2::new(UDim::new(u.x.scale, u.x.offset), UDim::new(u.y.scale, u.y.offset))),
        Value::Vector2(p) => Variant::Vector2(Vector2::new(p.x, p.y)),
        Value::Vector3(v) => Variant::Vector3(Vector3::new(v.x, v.y, v.z)),
        Value::CFrame(c) if prop == "WorldPivot" => Variant::OptionalCFrame(Some(cframe(c))),
        Value::CFrame(c) => Variant::CFrame(cframe(c)),
        // Written once every instance exists.
        Value::Ref(_) => return Err(format!("{prop}: referencia")),
        Value::Rect(r) => Variant::Rect(Rect::new(Vector2::new(r.min.x, r.min.y), Vector2::new(r.max.x, r.max.y))),
        Value::Enum { r#enum, item } => {
            let db = rbx_reflection_database::get().map_err(|e| e.to_string())?;
            let en = db.enums.get(r#enum.as_str()).ok_or_else(|| format!("Enum.{} desconocido", r#enum))?;
            let n = en.items.get(item.as_str()).ok_or_else(|| format!("Enum.{}.{} desconocido ({class}.{prop})", r#enum, item))?;
            Variant::Enum(Enum::from_u32(*n))
        }
    })
}

fn cframe(c: &creativity_core::CFrame) -> CFrame {
    let (x, y, z, w) = (c.qx, c.qy, c.qz, c.qw);
    let m = Matrix3::new(
        Vector3::new(1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y - z * w), 2.0 * (x * z + y * w)),
        Vector3::new(2.0 * (x * y + z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z - x * w)),
        Vector3::new(2.0 * (x * z - y * w), 2.0 * (y * z + x * w), 1.0 - 2.0 * (x * x + y * y)),
    );
    CFrame::new(Vector3::new(c.x, c.y, c.z), m)
}

/// Serialize the whole document (all roots) to rbxmx bytes. Properties that
/// fail conversion are returned as warnings and omitted.
pub fn export_rbxmx(doc: &Document) -> Result<(Vec<u8>, Vec<String>), String> {
    let mut dom = WeakDom::new(InstanceBuilder::new("Folder").with_name("CreativityExport"));
    let root = dom.root_ref();
    let mut warnings = Vec::new();
    let mut refs = std::collections::HashMap::new();
    let mut links = Vec::new();
    for id in doc.walk() {
        let n = &doc.nodes[&id];
        let mut attrs = Attributes::new();
        attrs.insert(ATTR_PROJECT.to_string(), Variant::String(doc.project_id.to_string()));
        attrs.insert(ATTR_NODE.to_string(), Variant::String(id.to_string()));
        let mut managed: Vec<&str> = Vec::new();
        let mut b = InstanceBuilder::new(n.class.as_str()).with_name(n.name.as_str());
        for (k, v) in &n.properties {
            if crate::validate_property(&n.class, k, v).is_err() {
                warnings.push(format!("{}.{k} omitido (no permitido)", n.name));
                continue;
            }
            if let Value::Ref(target) = v {
                links.push((id.clone(), k.clone(), target.clone()));
                continue;
            }
            match to_variant(&n.class, k, v) {
                Ok(var) => {
                    b = b.with_property(k.as_str(), var);
                    managed.push(k.as_str());
                }
                Err(w) => warnings.push(w),
            }
        }
        managed.sort();
        attrs.insert(ATTR_PROPS.to_string(), Variant::String(managed.join(",")));
        b = b.with_property("Attributes", attrs);
        let parent = n.parent.as_ref().and_then(|p| refs.get(p).copied()).unwrap_or(root);
        let r = dom.insert(parent, b);
        refs.insert(id.clone(), r);
    }
    for (id, prop, target) in links {
        match refs.get(&target) {
            Some(t) => {
                dom.get_by_ref_mut(refs[&id]).unwrap().properties.insert(prop.as_str().into(), Variant::Ref(*t));
            }
            None => warnings.push(format!("{}.{prop} omitido (el destino no se exporta)", doc.nodes[&id].name)),
        }
    }
    let top: Vec<_> = dom.root().children().to_vec();
    let mut out = Vec::new();
    rbx_xml::to_writer_default(&mut out, &dom, &top).map_err(|e| e.to_string())?;
    Ok((out, warnings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{Color3 as C3, ProjectId, UDim2 as U2};
    use creativity_document::Node;

    #[test]
    fn exports_and_reads_back() {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        let g = Node::new("ScreenGui", "HUD").prop("ZIndexBehavior", Value::enum_item("ZIndexBehavior", "Sibling"));
        let gid = g.id.clone();
        d.insert(g, None, None).unwrap();
        d.insert(
            Node::new("TextLabel", "Hp")
                .prop("Text", Value::String("100".into()))
                .prop("Size", Value::UDim2(U2::from_offset(200, 30)))
                .prop("TextColor3", Value::Color3(C3::rgb8(255, 0, 0)))
                .prop("Font", Value::enum_item("Font", "GothamBold"))
                .prop("ZIndex", Value::Number(2.0)),
            Some(gid),
            None,
        )
        .unwrap();
        let (bytes, warnings) = export_rbxmx(&d).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let back = rbx_xml::from_reader_default(bytes.as_slice()).unwrap();
        let gui = back.get_by_ref(back.root().children()[0]).unwrap();
        assert_eq!(gui.class, "ScreenGui");
        let label = back.get_by_ref(gui.children()[0]).unwrap();
        assert_eq!(label.name, "Hp");
        let text = label.properties.iter().find(|(k, _)| k.as_str() == "Text").map(|(_, v)| v.clone());
        assert_eq!(text, Some(Variant::String("100".into())));
    }
}
