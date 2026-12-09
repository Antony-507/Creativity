//! Example Creativity extension: a separate program that speaks MCP on stdio
//! and only uses JSON, so the same can be written in any language.
//!
//! Tools:
//! - `contar`: counts the nodes of each class (read only).
//! - `mayusculas` / `minusculas`: change the `Text` of every text object
//!   (returns `set_property` commands; Creativity applies them as one step).

use serde_json::{json, Value};
use std::io::{BufRead, Write};

const VERSION: &str = "1.0.0";

fn tools() -> Value {
    let doc = json!({ "type": "object", "properties": { "document": { "type": "object" }, "args": { "type": "object" } }, "required": ["document"] });
    json!([
        { "name": "contar", "description": "Cuenta los objetos de cada clase.", "inputSchema": doc, "annotations": { "readOnlyHint": true } },
        { "name": "mayusculas", "description": "Pasa a mayúsculas todos los textos.", "inputSchema": doc, "annotations": { "readOnlyHint": false } },
        { "name": "minusculas", "description": "Pasa a minúsculas todos los textos.", "inputSchema": doc, "annotations": { "readOnlyHint": false } },
    ])
}

fn texts(doc: &Value) -> impl Iterator<Item = (&str, &str)> {
    doc["nodes"].as_object().into_iter().flatten().filter_map(|(id, n)| {
        let t = &n["properties"]["Text"];
        (t["type"] == "string").then(|| (id.as_str(), t["value"].as_str().unwrap_or("")))
    })
}

fn call(name: &str, args: &Value) -> Result<Value, String> {
    let doc = &args["document"];
    if !doc["nodes"].is_object() {
        return Err("falta el documento".into());
    }
    match name {
        "contar" => {
            let mut by = std::collections::BTreeMap::<String, u64>::new();
            for n in doc["nodes"].as_object().unwrap().values() {
                *by.entry(n["class"].as_str().unwrap_or("?").to_string()).or_default() += 1;
            }
            Ok(json!({ "commands": [], "counts": by }))
        }
        "mayusculas" | "minusculas" => {
            let up = name == "mayusculas";
            let commands: Vec<Value> = texts(doc)
                .filter_map(|(id, t)| {
                    let new = if up { t.to_uppercase() } else { t.to_lowercase() };
                    (new != t).then(|| json!({ "command": "set_property", "id": id, "property": "Text", "value": { "type": "string", "value": new } }))
                })
                .collect();
            let changed = commands.len();
            Ok(json!({ "commands": commands, "changed": changed }))
        }
        _ => Err(format!("herramienta desconocida: {name}")),
    }
}

fn main() {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        let Ok(msg) = serde_json::from_str::<Value>(&line) else { continue };
        let Some(id) = msg.get("id").cloned() else { continue };
        let result = match msg["method"].as_str().unwrap_or("") {
            "initialize" => json!({ "protocolVersion": "2025-06-18", "capabilities": { "tools": {} }, "serverInfo": { "name": "ext-ejemplo", "version": VERSION } }),
            "tools/list" => json!({ "tools": tools() }),
            "tools/call" => match call(msg["params"]["name"].as_str().unwrap_or(""), &msg["params"]["arguments"]) {
                Ok(v) => json!({ "content": [{ "type": "text", "text": v.to_string() }], "structuredContent": v, "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            },
            other => {
                let _ = writeln!(out, "{}", json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("método no soportado: {other}") } }));
                let _ = out.flush();
                continue;
            }
        };
        let _ = writeln!(out, "{}", json!({ "jsonrpc": "2.0", "id": id, "result": result }));
        let _ = out.flush();
    }
}
