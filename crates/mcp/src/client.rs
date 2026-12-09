//! Client for the official Roblox Studio MCP server (plan §12.1, [R5]).
//!
//! Studio's server is a local process on stdio (`%LOCALAPPDATA%\Roblox\mcp.bat`
//! on Windows), enabled in Studio under Assistant → Manage MCP Servers. This is
//! an optional adapter: it negotiates by listing the server's tools and the
//! caller checks [`Client::lacks`] before relying on any of them. Edits still
//! go through the plugin bridge; this channel never replaces it.

use crate::PROTOCOL_VERSION;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

/// Studio tools Creativity uses: pick the session, read back what the plugin
/// wrote, and store a local image as an alternative upload route.
pub const STUDIO_TOOLS: &[&str] = &["list_roblox_studios", "inspect_instance", "search_game_tree", "store_image"];

pub struct Client {
    child: Child,
    stdin: ChildStdin,
    out: BufReader<ChildStdout>,
    next: u64,
    pub server: String,
    pub tools: Vec<String>,
}

/// The command Studio documents for Windows, resolved so a missing install
/// gives a clear error instead of a cmd.exe message.
pub fn studio_command() -> Result<(String, Vec<String>), String> {
    let bat = std::path::Path::new(&std::env::var("LOCALAPPDATA").unwrap_or_default()).join("Roblox").join("mcp.bat");
    if !bat.exists() {
        return Err(format!("No está el MCP de Studio ({}). Instala Roblox Studio y activa «Enable Studio as MCP server» en Assistant → Manage MCP Servers.", bat.display()));
    }
    Ok(("cmd.exe".into(), vec!["/c".into(), bat.display().to_string()]))
}

impl Client {
    pub fn studio() -> Result<Self, String> {
        let (cmd, args) = studio_command()?;
        Self::spawn(&cmd, &args)
    }

    /// Start the server, run the MCP handshake and list its tools.
    pub fn spawn(cmd: &str, args: &[String]) -> Result<Self, String> {
        let mut child = Command::new(cmd).args(args).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("No se pudo iniciar {cmd}: {e}"))?;
        let stdin = child.stdin.take().ok_or("sin stdin")?;
        let out = BufReader::new(child.stdout.take().ok_or("sin stdout")?);
        let mut c = Client { child, stdin, out, next: 0, server: String::new(), tools: vec![] };
        let init = c.request(
            "initialize",
            json!({
                "protocolVersion": PROTOCOL_VERSION,
                "capabilities": {},
                "clientInfo": { "name": "creativity", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?;
        c.server = init["serverInfo"]["name"].as_str().unwrap_or("").to_string();
        c.send(&json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }))?;
        let list = c.request("tools/list", json!({}))?;
        c.tools = list["tools"].as_array().into_iter().flatten().filter_map(|t| t["name"].as_str().map(String::from)).collect();
        Ok(c)
    }

    /// Tools from `needed` that this server does not offer.
    pub fn lacks<'a>(&self, needed: &[&'a str]) -> Vec<&'a str> {
        needed.iter().copied().filter(|n| !self.tools.iter().any(|t| t == n)).collect()
    }

    /// Call a tool; a tool-level error (`isError`) is returned as `Err`.
    pub fn call(&mut self, name: &str, arguments: Value) -> Result<Value, String> {
        let r = self.request("tools/call", json!({ "name": name, "arguments": arguments }))?;
        if r["isError"].as_bool() == Some(true) {
            return Err(r["content"][0]["text"].as_str().unwrap_or("error de la herramienta").to_string());
        }
        Ok(r)
    }

    fn send(&mut self, msg: &Value) -> Result<(), String> {
        writeln!(self.stdin, "{msg}").and_then(|_| self.stdin.flush()).map_err(|e| format!("el servidor MCP se cerró: {e}"))
    }

    // ponytail: blocking read with no timeout; add a reader thread + deadline if Studio is seen to hang.
    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        self.send(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let mut line = String::new();
        loop {
            line.clear();
            if self.out.read_line(&mut line).map_err(|e| e.to_string())? == 0 {
                return Err(format!("el servidor MCP terminó sin responder a {method}"));
            }
            // Skip notifications, server requests and non-JSON noise.
            let Ok(msg) = serde_json::from_str::<Value>(line.trim()) else {
                continue;
            };
            if msg["id"] != json!(id) || msg.get("method").is_some() {
                continue;
            }
            if let Some(e) = msg.get("error") {
                return Err(e["message"].as_str().unwrap_or("error MCP").to_string());
            }
            return Ok(msg["result"].clone());
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}
