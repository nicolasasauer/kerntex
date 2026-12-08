//! A real MCP client talks to [`run`] over in-memory streams; a small rmcp
//! server plays the KernTeX app.

use super::*;
use rmcp::model::{CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData, ServerCapabilities, ServerConfig};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler, ServiceExt};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use tokio::io::DuplexStream;

/// Plays KernTeX: answers every tool call with the name of the agent it knows.
#[derive(Clone, Default)]
struct FakeApp {
    calls: Arc<AtomicUsize>,
}

impl ServerHandler for FakeApp {
    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
    }

    async fn call_tool(&self, request: CallToolRequestParams, context: RequestContext<RoleServer>) -> Result<CallToolResponse, ErrorData> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        let agent = context.peer.peer_info().map(|p| p.client_info.name.clone()).unwrap_or_else(|| "unknown".into());
        Ok(CallToolResult::success(vec![ContentBlock::text(format!("app ran {} for {agent}", request.name))]).into())
    }
}

/// How the fake app can be reached.
#[derive(Clone, Default)]
struct App {
    fake: FakeApp,
    connects: Arc<AtomicUsize>,
    /// Connection attempts that fail before one succeeds.
    failures: Arc<AtomicUsize>,
}

impl App {
    async fn connect(&self) -> Result<DuplexStream, String> {
        self.connects.fetch_add(1, Ordering::SeqCst);
        if self.failures.load(Ordering::SeqCst) > 0 {
            self.failures.fetch_sub(1, Ordering::SeqCst);
            return Err("KernTeX was started but didn't answer within 30 s.".into());
        }
        let (ours, theirs) = tokio::io::duplex(1 << 16);
        let fake = self.fake.clone();
        tokio::spawn(async move {
            if let Ok(running) = rmcp::serve_server(fake, theirs).await {
                let _ = running.waiting().await;
            }
        });
        Ok(ours)
    }
}

/// Starts the proxy; returns the agent's end of stdio.
fn start_proxy(app: &App) -> DuplexStream {
    let (agent, proxy_side) = tokio::io::duplex(1 << 16);
    let app = app.clone();
    tokio::spawn(async move {
        let (input, output) = tokio::io::split(proxy_side);
        let connect = move || {
            let app = app.clone();
            async move { app.connect().await }
        };
        let _ = run(input, output, connect).await;
    });
    agent
}

fn text(result: &CallToolResult) -> String {
    result.content.iter().filter_map(|c| c.as_text().map(|t| t.text.clone())).collect()
}

#[tokio::test]
async fn lists_the_tools_without_starting_kerntex() {
    let app = App::default();
    let client = ().serve(start_proxy(&app)).await.expect("initialize is answered");
    let info = client.peer_info().unwrap();
    let server = info.server_info.as_ref().unwrap();
    assert_eq!(server.name, "kerntex");
    assert_eq!(server.version, env!("CARGO_PKG_VERSION"));
    assert!(info.instructions.as_ref().unwrap().contains("edit_file"));
    let tools = client.list_all_tools().await.unwrap();
    let names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    assert_eq!(
        names,
        ["cancel_compile", "compile", "create_file", "edit_file", "get_diagnostics", "list_files", "new_project", "read_file", "search"]
    );
    assert_eq!(app.connects.load(Ordering::SeqCst), 0, "KernTeX was reached before any tool was used");
}

#[tokio::test]
async fn the_first_tool_call_opens_the_session_in_kerntex() {
    let app = App::default();
    let client = ().serve(start_proxy(&app)).await.unwrap();
    client.list_all_tools().await.unwrap();
    let result = client.call_tool(CallToolRequestParams::new("list_files")).await.unwrap();
    // The app knows the agent: it received the agent's own `initialize`.
    assert_eq!(text(&result), format!("app ran list_files for {}", rmcp::model::ClientConfig::default().client_info.name));
    let result = client.call_tool(CallToolRequestParams::new("read_file")).await.unwrap();
    assert!(text(&result).starts_with("app ran read_file"));
    assert_eq!(app.connects.load(Ordering::SeqCst), 1);
    assert_eq!(app.fake.calls.load(Ordering::SeqCst), 2);
    // Requests after the switch go to the app too.
    client.list_all_tools().await.unwrap();
}

#[tokio::test]
async fn a_tool_call_explains_why_kerntex_could_not_be_reached_and_retries_next_time() {
    let app = App::default();
    app.failures.store(1, Ordering::SeqCst);
    let client = ().serve(start_proxy(&app)).await.unwrap();
    let result = client.call_tool(CallToolRequestParams::new("compile")).await.unwrap();
    assert_eq!(result.is_error, Some(true));
    assert!(text(&result).contains("didn't answer within 30 s"), "{}", text(&result));
    let result = client.call_tool(CallToolRequestParams::new("compile")).await.unwrap();
    assert!(text(&result).starts_with("app ran compile"), "{}", text(&result));
    assert_eq!(app.connects.load(Ordering::SeqCst), 2);
}

/// Protocol 2026-07-28 has no `initialize`: every request carries its context.
#[tokio::test]
async fn stateless_requests_need_no_replayed_handshake() {
    let app = App::default();
    let agent = start_proxy(&app);
    let (from_proxy, mut to_proxy) = tokio::io::split(agent);
    let mut from_proxy = BufReader::new(from_proxy);
    let meta = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
        "io.modelcontextprotocol/clientInfo": { "name": "stateless-agent", "version": "1" }
    });
    let list = serde_json::json!({ "jsonrpc": "2.0", "id": 1, "method": "tools/list", "params": { "_meta": meta } });
    write_line(&mut to_proxy, &list.to_string()).await.unwrap();
    let answer: Value = serde_json::from_str(&read_message(&mut from_proxy).await.unwrap()).unwrap();
    assert_eq!(answer["id"], 1);
    assert_eq!(answer["result"]["tools"].as_array().unwrap().len(), 9);
    assert_eq!(app.connects.load(Ordering::SeqCst), 0);

    let call = serde_json::json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "search", "_meta": meta } });
    write_line(&mut to_proxy, &call.to_string()).await.unwrap();
    let answer: Value = serde_json::from_str(&read_message(&mut from_proxy).await.unwrap()).unwrap();
    assert_eq!(answer["id"], 2, "{answer}");
    assert!(answer["result"]["content"][0]["text"].as_str().unwrap().starts_with("app ran search"), "{answer}");
    assert_eq!(app.connects.load(Ordering::SeqCst), 1);
}
