//! Roblox knowledge for the UI MVP: which classes and properties Creativity
//! may write (the same allowlist the Studio plugin enforces), validation,
//! a per-property fidelity report (§5.3 "Mapa de fidelidad") and local
//! `.rbxmx` export through rbx-dom (fallback when Studio is not connected).

mod export;
pub mod rojo;
mod schema;

pub use export::{export_rbxmx, ATTR_NODE, ATTR_PROJECT};
pub use schema::{
    class_spec, is_base_part, is_gui_object, is_spatial, ClassSpec, PropSpec, CLASSES,
};

use creativity_core::{Value, ValueKind};
use creativity_document::Document;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Fidelity {
    /// Exported as an editable Roblox property.
    Editable,
    /// Not representable; will be dropped (reported, never silent).
    Dropped,
}

#[derive(Clone, Debug, Serialize)]
pub struct Issue {
    pub node_id: String,
    pub node_name: String,
    pub property: Option<String>,
    pub fidelity: Fidelity,
    pub message: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Report {
    pub issues: Vec<Issue>,
    pub editable_properties: usize,
}

impl Report {
    pub fn is_clean(&self) -> bool {
        self.issues.is_empty()
    }
}

/// Validate a single value against the allowlist.
pub fn validate_property(class: &str, prop: &str, value: &Value) -> Result<(), String> {
    let spec = class_spec(class).ok_or_else(|| format!("clase no permitida: {class}"))?;
    let p = spec
        .property(prop)
        .ok_or_else(|| format!("{class}.{prop} no está en la lista permitida"))?;
    if value.kind() != p.kind {
        return Err(format!(
            "{class}.{prop} espera {:?}, recibió {:?}",
            p.kind,
            value.kind()
        ));
    }
    match (value, p.enum_type) {
        (Value::Enum { r#enum, item }, Some(expected)) => {
            if r#enum != expected {
                return Err(format!(
                    "{class}.{prop} espera Enum.{expected}, recibió Enum.{}",
                    r#enum
                ));
            }
            if item.is_empty() || !item.chars().all(|c| c.is_ascii_alphanumeric()) {
                return Err(format!("nombre de Enum inválido: {item}"));
            }
        }
        (Value::Vector3(v), _) if v.to_array().iter().any(|n| !n.is_finite()) => {
            return Err(format!("{class}.{prop}: número no finito"))
        }
        (Value::CFrame(c), _) => {
            let q = [c.qx, c.qy, c.qz, c.qw];
            let len = q.iter().map(|n| n * n).sum::<f32>();
            if ![c.x, c.y, c.z].iter().chain(&q).all(|n| n.is_finite()) || (len - 1.0).abs() > 1e-3
            {
                return Err(format!("{class}.{prop}: CFrame inválido"));
            }
        }
        (Value::Number(n), _) if !n.is_finite() => {
            return Err(format!("{class}.{prop}: número no finito"))
        }
        (Value::Content(c), _)
            if !(c.is_empty()
                || c.starts_with("rbxassetid://")
                || c.starts_with("rbxasset://")) =>
        {
            return Err(format!("{class}.{prop}: contenido debe ser rbxassetid://…"));
        }
        _ => {}
    }
    if p.kind == ValueKind::String && prop == "Name" {
        return Err("Name se gestiona con el nombre del nodo".into());
    }
    Ok(())
}

/// Validate the hierarchy and every property of a document, producing the
/// fidelity report shown before "Enviar a Studio".
pub fn fidelity_report(doc: &Document) -> Report {
    let mut r = Report::default();
    for id in doc.walk() {
        let n = &doc.nodes[&id];
        let Some(spec) = class_spec(&n.class) else {
            r.issues.push(Issue {
                node_id: id.to_string(),
                node_name: n.name.clone(),
                property: None,
                fidelity: Fidelity::Dropped,
                message: format!("La clase {} no se exporta", n.class),
            });
            continue;
        };
        let parent_class = n
            .parent
            .as_ref()
            .and_then(|p| doc.get(p))
            .map(|p| p.class.as_str());
        if let Err(m) = spec.check_parent(parent_class) {
            r.issues.push(Issue {
                node_id: id.to_string(),
                node_name: n.name.clone(),
                property: None,
                fidelity: Fidelity::Dropped,
                message: m,
            });
        }
        for (k, v) in &n.properties {
            match validate_property(&n.class, k, v) {
                Ok(()) => r.editable_properties += 1,
                Err(m) => r.issues.push(Issue {
                    node_id: id.to_string(),
                    node_name: n.name.clone(),
                    property: Some(k.clone()),
                    fidelity: Fidelity::Dropped,
                    message: m,
                }),
            }
        }
        if n.meta.local_image.is_some()
            && n.get("Image")
                .and_then(|v| v.as_str())
                .is_none_or(str::is_empty)
        {
            r.issues.push(Issue {
                node_id: id.to_string(),
                node_name: n.name.clone(),
                property: Some("Image".into()),
                fidelity: Fidelity::Dropped,
                message: "La imagen local aún no tiene un ID de Roblox; súbela antes de enviar"
                    .into(),
            });
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use creativity_core::{ProjectId, UDim2};
    use creativity_document::Node;

    #[test]
    fn allowlist_and_types() {
        assert!(validate_property("TextLabel", "Text", &Value::String("a".into())).is_ok());
        assert!(validate_property("TextLabel", "Text", &Value::Number(1.0)).is_err());
        assert!(validate_property("TextLabel", "Source", &Value::String("x".into())).is_err());
        assert!(validate_property("Script", "Source", &Value::String("x".into())).is_err());
        assert!(
            validate_property("ImageLabel", "Image", &Value::Content("http://evil".into()))
                .is_err()
        );
        assert!(validate_property(
            "TextLabel",
            "Font",
            &Value::enum_item("Font", "Gotham Bold")
        )
        .is_err());
        assert!(
            validate_property("TextLabel", "Font", &Value::enum_item("Font", "GothamBold")).is_ok()
        );
    }

    /// Every class, property, type and enum the plugin may write exists in
    /// the real Roblox API, and scripts may write it.
    #[test]
    fn the_allowlist_is_real_roblox_api() {
        use rbx_reflection::{DataType, Scriptability};
        use rbx_types::VariantType as T;
        let db = rbx_reflection_database::get().unwrap();
        let mut bad = Vec::new();
        for c in CLASSES {
            let mut chain = Vec::new();
            let mut at = db.classes.get(c.name);
            if at.is_none() {
                bad.push(format!("no existe {}", c.name));
            }
            while let Some(k) = at {
                chain.push(k);
                at = k
                    .superclass
                    .as_ref()
                    .and_then(|s| db.classes.get(s as &str));
            }
            for p in c.properties() {
                let Some(d) = chain.iter().find_map(|k| k.properties.get(p.name)) else {
                    bad.push(format!("no existe {}.{}", c.name, p.name));
                    continue;
                };
                // Meshes are read-only: the plugin creates them with
                // `CreateMeshPartAsync` and swaps them with `ApplyMesh`.
                let by_call = (c.name, p.name) == ("MeshPart", "MeshId");
                if !by_call
                    && !matches!(
                        d.scriptability,
                        Scriptability::ReadWrite | Scriptability::Custom
                    )
                {
                    bad.push(format!(
                        "{}.{} no se puede escribir: {:?}",
                        c.name, p.name, d.scriptability
                    ));
                }
                let ok = match (&d.data_type, p.kind) {
                    (DataType::Enum(e), ValueKind::Enum) => Some(e as &str) == p.enum_type,
                    (DataType::Value(t), k) => matches!(
                        (t, k),
                        (T::String, ValueKind::String)
                            | (
                                T::Float32 | T::Float64 | T::Int32 | T::Int64,
                                ValueKind::Number
                            )
                            | (T::Bool, ValueKind::Bool)
                            | (T::Color3 | T::Color3uint8, ValueKind::Color3)
                            | (T::UDim, ValueKind::UDim)
                            | (T::UDim2, ValueKind::UDim2)
                            | (T::Vector2, ValueKind::Vector2)
                            | (T::Vector3, ValueKind::Vector3)
                            | (T::CFrame | T::OptionalCFrame, ValueKind::CFrame)
                            | (T::Rect, ValueKind::Rect)
                            | (T::Content | T::ContentId, ValueKind::Content)
                            | (T::Ref, ValueKind::Ref)
                    ),
                    _ => false,
                };
                if !ok {
                    bad.push(format!(
                        "{}.{}: {:?} no es {:?} {:?}",
                        c.name, p.name, p.kind, d.data_type, p.enum_type
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }

    #[test]
    fn report_flags_unexportable() {
        let mut d = Document::new_ui(ProjectId::new(), "t");
        let g = Node::new("ScreenGui", "G");
        let gid = g.id.clone();
        d.insert(g, None, None).unwrap();
        d.insert(
            Node::new("Frame", "F").prop("Size", Value::UDim2(UDim2::from_offset(1, 1))),
            Some(gid.clone()),
            None,
        )
        .unwrap();
        d.insert(Node::new("VideoFrame", "V"), Some(gid), None)
            .unwrap();
        let r = fidelity_report(&d);
        assert_eq!(r.editable_properties, 1);
        assert_eq!(r.issues.len(), 1);
    }
}

/// Generate the plugin's `Schema.lua` from the Rust allowlist, so both sides
/// enforce exactly the same classes, properties and types.
pub fn schema_lua() -> String {
    let mut out = String::from("--!strict\n-- GENERATED by `creativity-cli plugin schema` from crates/roblox/src/schema.rs. Do not edit.\nreturn {\n\tclasses = {\n");
    for c in CLASSES {
        let service = if is_spatial(c.name) {
            "Workspace"
        } else {
            "StarterGui"
        };
        out.push_str(&format!("\t\t{} = {{\n\t\t\ttop_level = {},\n\t\t\tmodifier = {},\n\t\t\tservice = \"{service}\",\n\t\t\tprops = {{\n", c.name, c.top_level, c.modifier));
        for p in c.properties() {
            let kind = serde_json::to_value(p.kind).unwrap();
            match p.enum_type {
                Some(e) => out.push_str(&format!(
                    "\t\t\t\t{} = {{ kind = {kind}, enum = \"{e}\" }},\n",
                    p.name
                )),
                None => out.push_str(&format!("\t\t\t\t{} = {{ kind = {kind} }},\n", p.name)),
            }
        }
        out.push_str("\t\t\t},\n\t\t},\n");
    }
    out.push_str("\t},\n}\n");
    out
}

mod template;
pub use template::{hud_template, ABILITY_ICON_PATH};
