//! Opt-in, localhost-only MCP (Model Context Protocol) server (#228).
//!
//! Disabled by default. Binds strictly to loopback (`127.0.0.1`), requires a
//! secret bearer token, never exposes credentials from the secret store, and
//! routes mutations through Caskade's application-layer commands and validation.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use caskade_core::accounts::AccountService;
use caskade_core::bus::Bus;
use caskade_core::db::LibraryStore;
use caskade_core::emulation::GameControls;
use caskade_core::model::ListGames;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;

const MAX_HTTP_BYTES: usize = 256 * 1024;

/// Configuration for starting the local MCP server.
#[derive(Clone)]
pub struct McpConfig {
    /// Bearer token required on `Authorization: Bearer <token>`.
    pub token: String,
    /// Loopback port (`0` picks an ephemeral port, useful for tests).
    pub port: u16,
    /// User themes directory where `save_user_theme` writes validated draft themes.
    pub user_themes_dir: PathBuf,
}

#[derive(Clone)]
struct AppState {
    token: String,
    store: LibraryStore,
    accounts: AccountService,
    bus: Bus,
    user_themes_dir: PathBuf,
}

/// Handle to a running loopback MCP server; dropping or calling `stop` shuts it down.
pub struct McpServerHandle {
    addr: SocketAddr,
    shutdown: Option<oneshot::Sender<()>>,
}

impl McpServerHandle {
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    pub fn stop(mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

impl Drop for McpServerHandle {
    fn drop(&mut self) {
        if let Some(tx) = self.shutdown.take() {
            let _ = tx.send(());
        }
    }
}

#[derive(Debug, Deserialize)]
struct JsonRpcRequest {
    #[allow(dead_code)]
    jsonrpc: Option<String>,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Debug, Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<JsonRpcError>,
}

#[derive(Debug, Serialize)]
struct JsonRpcError {
    code: i32,
    message: String,
}

/// Starts the loopback-only MCP HTTP/1.1 JSON-RPC server on `127.0.0.1:<port>`.
pub async fn start_local_mcp(
    config: McpConfig,
    store: LibraryStore,
    accounts: AccountService,
    bus: Bus,
) -> std::io::Result<McpServerHandle> {
    let listener = TcpListener::bind(("127.0.0.1", config.port)).await?;
    let addr = listener.local_addr()?;
    let state = Arc::new(AppState {
        token: config.token,
        store,
        accounts,
        bus,
        user_themes_dir: config.user_themes_dir,
    });
    let (tx, mut rx) = oneshot::channel::<()>();
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => break,
                accepted = listener.accept() => {
                    let Ok((stream, _peer)) = accepted else { break };
                    let state = state.clone();
                    tokio::spawn(async move {
                        let _ = handle_connection(stream, state).await;
                    });
                }
            }
        }
    });
    Ok(McpServerHandle {
        addr,
        shutdown: Some(tx),
    })
}

async fn handle_connection(mut stream: TcpStream, state: Arc<AppState>) -> std::io::Result<()> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end = loop {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            return Ok(());
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.len() > MAX_HTTP_BYTES {
            write_http(
                &mut stream,
                413,
                "Payload Too Large",
                r#"{"error":"too large"}"#,
            )
            .await?;
            return Ok(());
        }
        if let Some(pos) = find_header_end(&buf) {
            break pos;
        }
    };

    let head = String::from_utf8_lossy(&buf[..header_end]);
    let mut lines = head.lines();
    let request_line = lines.next().unwrap_or_default();
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default();
    let path = parts.next().unwrap_or_default();

    let mut content_length: usize = 0;
    let mut auth_header: Option<String> = None;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            let kl = k.trim().to_ascii_lowercase();
            let v = v.trim();
            if kl == "content-length" {
                content_length = v.parse().unwrap_or(0);
            } else if kl == "authorization" {
                auth_header = Some(v.to_owned());
            }
        }
    }

    if method != "POST" || path != "/mcp" {
        write_http(&mut stream, 404, "Not Found", r#"{"error":"not found"}"#).await?;
        return Ok(());
    }
    if content_length > MAX_HTTP_BYTES {
        write_http(
            &mut stream,
            413,
            "Payload Too Large",
            r#"{"error":"too large"}"#,
        )
        .await?;
        return Ok(());
    }

    let body_start = header_end + 4;
    while buf.len() < body_start + content_length {
        let n = stream.read(&mut chunk).await?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body_end = (body_start + content_length).min(buf.len());
    let body = &buf[body_start..body_end];

    let req: JsonRpcRequest = match serde_json::from_slice(body) {
        Ok(req) => req,
        Err(err) => {
            let resp = JsonRpcResponse {
                jsonrpc: "2.0",
                id: Value::Null,
                result: None,
                error: Some(JsonRpcError {
                    code: -32700,
                    message: format!("Parse error: {err}"),
                }),
            };
            write_http(
                &mut stream,
                400,
                "Bad Request",
                &serde_json::to_string(&resp).unwrap(),
            )
            .await?;
            return Ok(());
        }
    };

    let id = req.id.unwrap_or(Value::Null);
    if !authorized(auth_header.as_deref(), &state.token) {
        let resp = JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError {
                code: -32001,
                message: "Unauthorized: missing or invalid bearer token".into(),
            }),
        };
        write_http(
            &mut stream,
            401,
            "Unauthorized",
            &serde_json::to_string(&resp).unwrap(),
        )
        .await?;
        return Ok(());
    }

    let outcome = match req.method.as_str() {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "serverInfo": { "name": "caskade-local-mcp", "version": "0.1.0" },
            "capabilities": { "tools": {} }
        })),
        "tools/list" => Ok(tool_definitions()),
        "tools/call" => dispatch_tool(&state, &req.params).await,
        other => Err((-32601, format!("Unknown method: {other}"))),
    };

    let resp = match outcome {
        Ok(result) => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: Some(result),
            error: None,
        },
        Err((code, message)) => JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(JsonRpcError { code, message }),
        },
    };
    write_http(
        &mut stream,
        200,
        "OK",
        &serde_json::to_string(&resp).unwrap(),
    )
    .await
}

fn find_header_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

async fn write_http(
    stream: &mut TcpStream,
    code: u16,
    reason: &str,
    body: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {code} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn authorized(header: Option<&str>, expected: &str) -> bool {
    let Some(val) = header else {
        return false;
    };
    let Some(provided) = val.strip_prefix("Bearer ") else {
        return false;
    };
    !expected.is_empty() && constant_time_eq(provided.as_bytes(), expected.as_bytes())
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn tool_definitions() -> Value {
    json!({
        "tools": [
            {
                "name": "search_games",
                "description": "Search the user's Caskade library by title, platform, or filter.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string" },
                        "platform": { "type": "string" },
                        "limit": { "type": "integer", "minimum": 1, "maximum": 100 }
                    }
                }
            },
            {
                "name": "get_game",
                "description": "Inspect one library game's details, releases, playtime, and notes.",
                "inputSchema": {
                    "type": "object",
                    "required": ["gameId"],
                    "properties": { "gameId": { "type": "string" } }
                }
            },
            {
                "name": "library_stats",
                "description": "Read library totals and counts visible to the active account.",
                "inputSchema": { "type": "object", "properties": {} }
            },
            {
                "name": "update_game_notes",
                "description": "Save or clear the active account's personal notes for a game.",
                "inputSchema": {
                    "type": "object",
                    "required": ["gameId", "body"],
                    "properties": {
                        "gameId": { "type": "string" },
                        "body": { "type": "string" }
                    }
                }
            },
            {
                "name": "update_game_controls",
                "description": "Save per-game Controls at a glance annotations and combos.",
                "inputSchema": {
                    "type": "object",
                    "required": ["gameId", "controls"],
                    "properties": {
                        "gameId": { "type": "string" },
                        "controls": { "type": "object" }
                    }
                }
            },
            {
                "name": "save_user_theme",
                "description": "Validate and write a draft custom Caskade theme (theme.json + theme.css) into the user themes folder.",
                "inputSchema": {
                    "type": "object",
                    "required": ["id", "name", "css"],
                    "properties": {
                        "id": { "type": "string" },
                        "name": { "type": "string" },
                        "css": { "type": "string" }
                    }
                }
            }
        ]
    })
}

fn valid_theme_id(id: &str) -> bool {
    let parts: Vec<&str> = id.split('.').collect();
    id.len() <= 128
        && parts.len() >= 2
        && parts.iter().all(|part| {
            !part.is_empty()
                && part
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
                && !part.starts_with('-')
                && !part.ends_with('-')
        })
}

async fn dispatch_tool(state: &AppState, params: &Value) -> Result<Value, (i32, String)> {
    let name = params
        .get("name")
        .and_then(Value::as_str)
        .ok_or((-32602, "missing tool name".to_owned()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    match name {
        "search_games" => {
            let query = ListGames {
                query: args.get("query").and_then(Value::as_str).map(str::to_owned),
                platform: args
                    .get("platform")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                limit: args
                    .get("limit")
                    .and_then(Value::as_u64)
                    .unwrap_or(25)
                    .clamp(1, 100) as u32,
                ..Default::default()
            };
            let page = crate::commands::library::list_games(&state.store, &state.accounts, &query)
                .await
                .map_err(|e| (-32000, e.summary))?;
            Ok(
                json!({ "content": [{ "type": "text", "text": serde_json::to_string(&page).unwrap_or_default() }] }),
            )
        }
        "get_game" => {
            let game_id = args
                .get("gameId")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing gameId".to_owned()))?;
            let details = crate::commands::library::get_game(&state.store, game_id)
                .await
                .map_err(|e| (-32000, e.summary))?;
            let notes = crate::commands::game_edit::game_notes_get(
                &state.store,
                &state.accounts,
                game_id.to_owned(),
            )
            .await
            .map_err(|e| (-32000, e.summary))?;
            let payload = json!({ "game": details, "notes": notes });
            Ok(json!({ "content": [{ "type": "text", "text": payload.to_string() }] }))
        }
        "library_stats" => {
            let stats = crate::commands::library::library_stats(&state.store, &state.accounts)
                .await
                .map_err(|e| (-32000, e.summary))?;
            Ok(
                json!({ "content": [{ "type": "text", "text": serde_json::to_string(&stats).unwrap_or_default() }] }),
            )
        }
        "update_game_notes" => {
            let game_id = args
                .get("gameId")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing gameId".to_owned()))?
                .to_owned();
            let body = args
                .get("body")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned();
            let Some(account_id) = state.accounts.active_id() else {
                return Err((-32003, "no account is signed in".to_owned()));
            };
            let saved = state
                .store
                .set_game_note(&account_id, &game_id, &body)
                .await
                .map_err(|e| (-32000, e.to_string()))?;
            state
                .bus
                .emit(caskade_core::bus::Event::LibraryGameUpdated { game_id });
            Ok(
                json!({ "content": [{ "type": "text", "text": serde_json::to_string(&saved).unwrap_or_default() }] }),
            )
        }
        "update_game_controls" => {
            let game_id = args
                .get("gameId")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing gameId".to_owned()))?
                .to_owned();
            let controls: GameControls =
                serde_json::from_value(args.get("controls").cloned().unwrap_or(Value::Null))
                    .map_err(|e| (-32602, format!("invalid controls payload: {e}")))?;
            if state.accounts.active_id().is_none() {
                return Err((-32003, "no account is signed in".to_owned()));
            }
            let saved = state
                .store
                .set_game_controls(&game_id, &controls)
                .await
                .map_err(|e| (-32000, e.to_string()))?;
            state
                .bus
                .emit(caskade_core::bus::Event::LibraryGameUpdated { game_id });
            Ok(
                json!({ "content": [{ "type": "text", "text": serde_json::to_string(&saved).unwrap_or_default() }] }),
            )
        }
        "save_user_theme" => {
            let theme_id = args
                .get("id")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing theme id".to_owned()))?;
            if !valid_theme_id(theme_id) {
                return Err((-32602, "invalid reverse-DNS theme id".to_owned()));
            }
            let theme_name = args
                .get("name")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing theme name".to_owned()))?;
            let css = args
                .get("css")
                .and_then(Value::as_str)
                .ok_or((-32602, "missing theme css".to_owned()))?;
            if css.len() > 64 * 1024 {
                return Err((-32602, "theme css exceeds 64 KiB limit".to_owned()));
            }
            let dir = state.user_themes_dir.join(theme_id);
            std::fs::create_dir_all(&dir).map_err(|e| (-32000, e.to_string()))?;
            let manifest = json!({
                "id": theme_id,
                "name": theme_name,
                "version": "0.1.0",
                "api": "^0.1",
                "author": "User",
                "stylesheet": "theme.css"
            });
            std::fs::write(
                dir.join("theme.json"),
                serde_json::to_string_pretty(&manifest).unwrap(),
            )
            .map_err(|e| (-32000, e.to_string()))?;
            std::fs::write(dir.join("theme.css"), css).map_err(|e| (-32000, e.to_string()))?;
            Ok(
                json!({ "content": [{ "type": "text", "text": json!({"saved": theme_id}).to_string() }] }),
            )
        }
        other => Err((-32601, format!("Unknown tool: {other}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use caskade_core::model::Game;

    async fn post_json(addr: SocketAddr, token: Option<&str>, body: &Value) -> (u16, Value) {
        let mut stream = TcpStream::connect(addr).await.unwrap();
        let text = body.to_string();
        let auth = token
            .map(|t| format!("Authorization: Bearer {t}\r\n"))
            .unwrap_or_default();
        let req = format!(
            "POST /mcp HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{text}",
            text.len()
        );
        stream.write_all(req.as_bytes()).await.unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).await.unwrap();
        let end = find_header_end(&raw).unwrap();
        let status_line = String::from_utf8_lossy(&raw[..end])
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let status: u16 = status_line
            .split_whitespace()
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        let json: Value = serde_json::from_slice(&raw[end + 4..]).unwrap();
        (status, json)
    }

    #[tokio::test]
    async fn local_mcp_enforces_bearer_token_and_serves_tools() {
        let store = LibraryStore::in_memory().await.unwrap();
        let bus = Bus::default();
        let accounts = AccountService::open(store.clone(), bus.clone())
            .await
            .unwrap();
        let mut game = Game::new("Hollow Knight");
        game.id = "g-hk".into();
        store.upsert_game(&game).await.unwrap();

        let themes_dir = tempfile::tempdir().unwrap();
        let handle = start_local_mcp(
            McpConfig {
                token: "test-secret-token".into(),
                port: 0,
                user_themes_dir: themes_dir.path().to_path_buf(),
            },
            store.clone(),
            accounts,
            bus,
        )
        .await
        .unwrap();
        assert!(handle.addr().ip().is_loopback());

        // Missing token -> 401
        let (code, _) = post_json(
            handle.addr(),
            None,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/list"}),
        )
        .await;
        assert_eq!(code, 401);

        // Valid token lists tools
        let (code, list_res) = post_json(
            handle.addr(),
            Some("test-secret-token"),
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .await;
        assert_eq!(code, 200);
        assert!(list_res["result"]["tools"].as_array().unwrap().len() >= 6);

        // Update personal notes
        let (_, note_res) = post_json(
            handle.addr(),
            Some("test-secret-token"),
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "update_game_notes",
                    "arguments": { "gameId": "g-hk", "body": "Check City of Tears" }
                }
            }),
        )
        .await;
        assert!(note_res["error"].is_null());

        // Path-traversal theme id rejected
        let (_, bad_theme) = post_json(
            handle.addr(),
            Some("test-secret-token"),
            &json!({
                "jsonrpc": "2.0",
                "id": 4,
                "method": "tools/call",
                "params": {
                    "name": "save_user_theme",
                    "arguments": { "id": "../evil", "name": "Evil", "css": "" }
                }
            }),
        )
        .await;
        assert!(bad_theme["error"].is_object());

        // Valid theme written cleanly
        let (_, ok_theme) = post_json(
            handle.addr(),
            Some("test-secret-token"),
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": {
                    "name": "save_user_theme",
                    "arguments": { "id": "user.midnight", "name": "Midnight", "css": ":root { --cs-accent: #38bdf8; }" }
                }
            }),
        )
        .await;
        assert!(ok_theme["error"].is_null());
        assert!(themes_dir.path().join("user.midnight/theme.css").is_file());

        handle.stop();
    }
}
