//! Answers MCP requests while KernTeX isn't running yet.
//!
//! Agents start their MCP servers as soon as they start (Claude Desktop does
//! so at launch) and ask for the server's info and tools right away. Starting
//! KernTeX for that would open its window every time the agent starts, so
//! this small rmcp server answers those requests from a copy of what the app
//! would say (`offline.json`, kept current by a test in the app). The first
//! tool call starts KernTeX (see `proxy.rs`); if that fails, the call is
//! answered here with the reason.

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, ErrorData, ListToolsResult, PaginatedRequestParams,
    ServerConfig, Tool,
};
use rmcp::service::RequestContext;
use rmcp::{RoleServer, ServerHandler};
use std::sync::{Arc, Mutex};

const SNAPSHOT: &str = include_str!("offline.json");

pub struct OfflineServer {
    config: ServerConfig,
    tools: Vec<Tool>,
    /// Why KernTeX couldn't be reached, for the answer to a tool call.
    unavailable: Arc<Mutex<String>>,
}

impl OfflineServer {
    pub fn new() -> OfflineServer {
        #[derive(serde::Deserialize)]
        struct Snapshot {
            server: ServerConfig,
            tools: Vec<Tool>,
        }
        let mut snapshot: Snapshot = serde_json::from_str(SNAPSHOT).expect("offline.json is valid");
        snapshot.server.server_info.version = env!("CARGO_PKG_VERSION").into();
        OfflineServer {
            config: snapshot.server,
            tools: snapshot.tools,
            unavailable: Arc::new(Mutex::new("KernTeX isn't running. Open KernTeX, then try again.".into())),
        }
    }

    /// Where to put the reason a tool call couldn't reach KernTeX.
    pub fn unavailable(&self) -> Arc<Mutex<String>> {
        self.unavailable.clone()
    }
}

impl ServerHandler for OfflineServer {
    fn get_info(&self) -> ServerConfig {
        self.config.clone()
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        Ok(ListToolsResult::with_all_items(self.tools.clone()))
    }

    async fn call_tool(
        &self,
        _request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        let reason = self.unavailable.lock().unwrap().clone();
        Ok(CallToolResult::error(vec![ContentBlock::text(reason)]).into())
    }
}
