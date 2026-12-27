//! Skyfall's MCP server. Claude Code starts `skyfall.exe --mcp`, a byte bridge to a named pipe
//! in the running app, so tool calls execute behind the app's own permission gate.
use crate::runtime::Runtime;
use anyhow::{Context, Result, bail};
use serde_json::{Value, json};
use std::{sync::Arc, time::Duration};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};

pub struct Endpoint { pub pipe: String, pub token: String }

impl Endpoint {
    pub fn random() -> Result<Self> {
        let mut b = [0u8; 32];
        getrandom::fill(&mut b).map_err(|e| anyhow::anyhow!("no secure random source: {e}"))?;
        let hex: String = b.iter().map(|x| format!("{x:02x}")).collect();
        Ok(Self { pipe: format!(r"\\.\pipe\skyfall-{}", &hex[..16]), token: hex[16..].into() })
    }
}

/// `skyfall.exe --mcp`
pub fn bridge() -> Result<()> {
    let pipe = std::env::var("SKYFALL_PIPE").context("SKYFALL_PIPE is not set; this mode is started by Skyfall")?;
    let token = std::env::var("SKYFALL_TOKEN")?;
    tokio::runtime::Builder::new_current_thread().enable_all().build()?.block_on(async {
        let (mut from_app, mut to_app) = tokio::io::split(ClientOptions::new().open(pipe)?);
        to_app.write_all(format!("{token}\n").as_bytes()).await?;
        let (mut stdin, mut stdout) = (tokio::io::stdin(), tokio::io::stdout());
        tokio::select! {
            r = tokio::io::copy(&mut stdin, &mut to_app) => r,
            r = tokio::io::copy(&mut from_app, &mut stdout) => r,
        }?;
        // The stdin reader thread cannot be cancelled, so a normal return would hang.
        std::process::exit(0)
    })
}

pub async fn serve(ep: Arc<Endpoint>, rt: Arc<Runtime>) -> Result<()> {
    let mut server = ServerOptions::new().first_pipe_instance(true).create(&ep.pipe)?;
    loop {
        server.connect().await?;
        let conn = std::mem::replace(&mut server, ServerOptions::new().create(&ep.pipe)?);
        let (ep, rt) = (ep.clone(), rt.clone());
        tokio::spawn(async move {
            if let Err(e) = client(conn, &ep.token, rt).await { tracing::warn!("mcp client: {e:#}"); }
        });
    }
}

async fn client(conn: tokio::net::windows::named_pipe::NamedPipeServer, token: &str, rt: Arc<Runtime>) -> Result<()> {
    let (r, w) = tokio::io::split(conn);
    let mut lines = BufReader::new(r).lines();
    let hello = tokio::time::timeout(Duration::from_secs(5), lines.next_line()).await??;
    if hello.as_deref() != Some(token) { bail!("rejected a client without the right token"); }
    let w = Arc::new(tokio::sync::Mutex::new(w));
    while let Some(line) = lines.next_line().await? {
        let Ok(req) = serde_json::from_str::<Value>(&line) else { continue };
        // Notifications have no id and need no reply.
        let Some(id) = req.get("id").cloned() else { continue };
        let (w, rt) = (w.clone(), rt.clone());
        tokio::spawn(async move {
            let reply = match handle(&req, rt).await {
                Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
                Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": e.to_string()}}),
            };
            let _ = w.lock().await.write_all(format!("{reply}\n").as_bytes()).await;
        });
    }
    Ok(())
}

async fn handle(req: &Value, rt: Arc<Runtime>) -> Result<Value> {
    Ok(match req["method"].as_str().unwrap_or_default() {
        "initialize" => json!({
            "protocolVersion": req["params"]["protocolVersion"],
            "capabilities": {"tools": {}},
            "serverInfo": {"name": "skyfall", "version": env!("CARGO_PKG_VERSION")}
        }),
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let (name, args) = (req["params"]["name"].as_str().unwrap_or_default().to_owned(), req["params"]["arguments"].clone());
            match tokio::task::spawn_blocking(move || rt.tool(&name, args)).await? {
                Ok(content) => json!({"content": content}),
                // Tool failures go back as results so that Claude can react to them.
                Err(e) => json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true}),
            }
        }
        m => bail!("method not found: {m}"),
    })
}

fn tools() -> Value {
    let hwnd = json!({"type": "integer", "description": "Window handle from `windows`"});
    let point = |d: &str| json!({"type": "integer", "description": d});
    json!({"tools": [
        {"name": "windows", "description": "List open windows front to back (hwnd, app, title) and monitors. Fast.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "inspect", "description": "Read a window's controls and text through Windows accessibility: ids, roles, names, values. Works for web pages in browsers. Prefer this to a screenshot. Ids are valid until the next inspect.",
         "inputSchema": {"type": "object", "properties": {"hwnd": hwnd}, "required": ["hwnd"]}},
        {"name": "screenshot", "description": "See a window or a whole monitor. Omit both for the front window. Click coordinates in `act` are pixels in the latest screenshot.",
         "inputSchema": {"type": "object", "properties": {"hwnd": hwnd, "monitor": {"type": "integer"}}}},
        {"name": "selected_text", "description": "Text the user has selected.", "inputSchema": {"type": "object", "properties": {}}},
        {"name": "find_apps", "description": "Search installed applications by name; returns app_id values for launch_app.",
         "inputSchema": {"type": "object", "properties": {"query": {"type": "string"}}, "required": ["query"]}},
        {"name": "highlight", "description": "Draw boxes or arrows on the user's screen, by element ids from the latest inspect. An empty list clears them.",
         "inputSchema": {"type": "object", "properties": {"marks": {"type": "array", "items": {"type": "object", "properties": {
            "element": {"type": "integer"}, "shape": {"enum": ["box", "arrow"]}, "label": {"type": "string"}}, "required": ["element"]}}}, "required": ["marks"]}},
        {"name": "wait", "description": "Wait for something on screen to finish, up to 5000 ms.",
         "inputSchema": {"type": "object", "properties": {"ms": {"type": "integer"}}, "required": ["ms"]}},
        {"name": "act", "description": "Operate the computer. Runs the actions in order and stops at the first failure. Fields by kind:\n\
open_url{url}; launch_app{app_id,name}; open_path{path}; search_files{query}; focus_window{hwnd,title}; previous_window; \
window{op: minimize|maximize|restore|close|snap_left|snap_right, hwnd}; volume{op: {set|up|down: 0-100} or mute|unmute|toggle_mute}; \
media{op: play|pause|play_pause|next|previous|stop}; hotkey{keys: [\"ctrl\",\"t\"]}; type_text{text} into the focused control; \
invoke_element{hwnd,element} (press a control, best way to click); set_element_text{hwnd,element,text} (replace a field's text); \
click{x,y,button: left|right|middle,count}; move_cursor{x,y}; scroll{x,y,dx,dy} in wheel notches, dy negative scrolls down; drag{from:[x,y],to:[x,y]}; \
create_folder{path}; move_path{from,to}; copy_path{from,to}; delete_path{path,permanent}.",
         "inputSchema": {"type": "object", "properties": {"actions": {"type": "array", "minItems": 1, "maxItems": 10, "items": {"type": "object",
            "properties": {
                "kind": {"enum": ["open_url","launch_app","open_path","search_files","focus_window","previous_window","window","volume","media","hotkey","type_text",
                    "invoke_element","set_element_text","click","move_cursor","scroll","drag","create_folder","move_path","copy_path","delete_path"]},
                "url": {"type": "string"}, "app_id": {"type": "string"}, "name": {"type": "string"}, "path": {"type": "string"}, "query": {"type": "string"},
                "hwnd": hwnd, "title": {"type": "string"}, "op": {}, "keys": {"type": "array", "items": {"type": "string"}}, "text": {"type": "string"},
                "element": {"type": "integer"}, "x": point("Screenshot pixels"), "y": point("Screenshot pixels"), "dx": {"type": "integer"}, "dy": {"type": "integer"},
                "button": {"enum": ["left","right","middle"]}, "count": {"type": "integer"},
                "from": {}, "to": {}, "permanent": {"type": "boolean"}
            }, "required": ["kind"]}}}, "required": ["actions"]}}
    ]})
}
