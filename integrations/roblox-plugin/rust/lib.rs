//! Packaging for the Creativity Bridge plugin. The Luau sources live in
//! `src/`; `Schema.lua` is generated from the Rust allowlist.

use rbx_dom_weak::{InstanceBuilder, WeakDom};
use rbx_types::Variant;

pub const MAIN_LUA: &str = include_str!("../src/CreativityBridge.server.lua");
pub const PROTOCOL_LUA: &str = include_str!("../src/Protocol.lua");
pub const ANIMATION_LUA: &str = include_str!("../src/Animation.lua");
pub const SCHEMA_LUA_COMMITTED: &str = include_str!("../src/Schema.lua");

/// Build the plugin as an `.rbxmx` model: a Script with three ModuleScripts.
/// Drop it in `%LOCALAPPDATA%\Roblox\Plugins` (or use `creativity-cli plugin install`).
pub fn build_rbxmx() -> Result<Vec<u8>, String> {
    let mut dom = WeakDom::new(InstanceBuilder::new("Folder"));
    let root = dom.root_ref();
    let script = dom.insert(
        root,
        InstanceBuilder::new("Script")
            .with_name("CreativityBridge")
            .with_property("Source", Variant::String(MAIN_LUA.to_string())),
    );
    dom.insert(
        script,
        InstanceBuilder::new("ModuleScript")
            .with_name("Protocol")
            .with_property("Source", Variant::String(PROTOCOL_LUA.to_string())),
    );
    dom.insert(
        script,
        InstanceBuilder::new("ModuleScript")
            .with_name("Animation")
            .with_property("Source", Variant::String(ANIMATION_LUA.to_string())),
    );
    dom.insert(
        script,
        InstanceBuilder::new("ModuleScript")
            .with_name("Schema")
            .with_property("Source", Variant::String(creativity_roblox::schema_lua())),
    );
    let mut out = Vec::new();
    rbx_xml::to_writer_default(&mut out, &dom, &[script]).map_err(|e| e.to_string())?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    #[test]
    fn committed_schema_matches_rust_allowlist() {
        assert_eq!(
            super::SCHEMA_LUA_COMMITTED.replace("\r\n", "\n"),
            creativity_roblox::schema_lua(),
            "run `cargo run -p creativity-cli -- plugin schema > integrations/roblox-plugin/src/Schema.lua` to regenerate Schema.lua"
        );
    }

    #[test]
    fn builds_model() {
        let bytes = super::build_rbxmx().unwrap();
        let dom = rbx_xml::from_reader_default(bytes.as_slice()).unwrap();
        let s = dom.get_by_ref(dom.root().children()[0]).unwrap();
        assert_eq!(s.class, "Script");
        assert_eq!(s.children().len(), 3);
    }
}
