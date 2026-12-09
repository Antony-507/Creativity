//! The Studio MCP adapter speaks real stdio MCP. Without Studio installed we
//! point it at our own server binary: same transport, same handshake.

use creativity_mcp::client::{Client, STUDIO_TOOLS};

#[test]
fn client_handshakes_lists_tools_and_calls_over_stdio() {
    let dir = std::env::temp_dir().join(format!("crt-smcp-{}", uuid::Uuid::new_v4()));
    let cli = env!("CARGO_BIN_EXE_creativity-cli");
    assert!(std::process::Command::new(cli).args(["new", dir.to_str().unwrap()]).status().unwrap().success());

    let mut c = Client::spawn(cli, &["mcp".into(), dir.to_str().unwrap().into()]).unwrap();
    assert_eq!(c.server, "creativity");
    assert!(c.tools.iter().any(|t| t == "project_inspect"));
    // Capability negotiation: our server is not Studio, so every Studio tool is reported missing.
    assert_eq!(c.lacks(STUDIO_TOOLS), STUDIO_TOOLS.to_vec());

    let r = c.call("project_inspect", serde_json::json!({})).unwrap();
    assert!(r.to_string().contains("ScreenGui"), "{r}");
    let e = c.call("no_such_tool", serde_json::json!({})).unwrap_err();
    assert!(!e.is_empty());
    drop(c);
    std::fs::remove_dir_all(dir).ok();
}

#[test]
fn missing_studio_gives_a_clear_error() {
    let e = Client::spawn("no-existe-creativity-xyz", &[]).err().unwrap();
    assert!(e.contains("no-existe-creativity-xyz"), "{e}");
}
