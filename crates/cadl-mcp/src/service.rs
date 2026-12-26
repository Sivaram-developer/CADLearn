//! Pure synchronous MCP service layer decoupled from stdio transport.

use std::path::PathBuf;
use std::sync::Arc;

use cadl_bridge::JobExecutor;
use serde_json::{Value, json};

use crate::protocol::{
    ERR_INVALID_PARAMS, ERR_INVALID_REQUEST, ERR_METHOD_NOT_FOUND, JsonRpcRequest, JsonRpcResponse,
    MCP_PROTOCOL_VERSION, ToolCallResult,
};
use crate::tools::{dispatch_tool, tool_catalog};

/// Optional server defaults for execution and status tools.
#[derive(Debug, Clone)]
pub struct McpRuntimeConfig {
    /// Default isolated job root directory (`workspace_root/<job_id>`).
    pub default_workspace_root: Option<PathBuf>,
    /// Default path to `accoreconsole.exe`.
    pub default_accore_path: Option<PathBuf>,
    /// Default path to `Cadl.Autocad.Core.dll`.
    pub default_worker_dll_path: Option<PathBuf>,
    /// When `true` (the secure default), `cadl_submit_execution_job` and `cadl_cancel_job`
    /// are refused before staging or mutating any job directory.
    pub execution_disabled: bool,
}

impl Default for McpRuntimeConfig {
    fn default() -> Self {
        Self {
            default_workspace_root: None,
            default_accore_path: None,
            default_worker_dll_path: None,
            execution_disabled: true,
        }
    }
}

/// Transport-independent MCP service wrapping existing CADLearn library crates.
pub struct McpService {
    config: McpRuntimeConfig,
    executor: Arc<dyn JobExecutor>,
}

impl McpService {
    /// Creates a new service backed by an injected [`JobExecutor`] implementation.
    #[must_use]
    pub fn new(config: McpRuntimeConfig, executor: Arc<dyn JobExecutor>) -> Self {
        Self { config, executor }
    }

    /// Directly invokes a tool by name (useful for unit tests and alternate transports).
    #[must_use]
    pub fn call_tool(&self, name: &str, args: Value) -> ToolCallResult {
        dispatch_tool(name, args, &self.config, self.executor.as_ref())
    }

    /// Handles a single JSON-RPC 2.0 request or notification (`None` for notifications).
    #[must_use]
    pub fn handle_jsonrpc(&self, req: &JsonRpcRequest) -> Option<JsonRpcResponse> {
        let id = req.id.clone()?;
        if req.jsonrpc != "2.0" {
            return Some(JsonRpcResponse::err(
                id,
                ERR_INVALID_REQUEST,
                format!("unsupported jsonrpc version '{}'", req.jsonrpc),
            ));
        }

        match req.method.as_str() {
            "initialize" => {
                let negotiated = req
                    .params
                    .as_ref()
                    .and_then(|p| p.get("protocolVersion"))
                    .and_then(Value::as_str)
                    .filter(|v| matches!(*v, "2024-11-05" | "2025-03-26"))
                    .unwrap_or(MCP_PROTOCOL_VERSION);
                Some(JsonRpcResponse::ok(
                    id,
                    json!({
                        "protocolVersion": negotiated,
                        "capabilities": {
                            "tools": { "listChanged": false }
                        },
                        "serverInfo": {
                            "name": "cadl-mcp",
                            "version": env!("CARGO_PKG_VERSION")
                        }
                    }),
                ))
            }
            "ping" => Some(JsonRpcResponse::ok(id, json!({}))),
            "tools/list" => Some(JsonRpcResponse::ok(id, json!({ "tools": tool_catalog() }))),
            "tools/call" => {
                let Some(params) = req.params.as_ref() else {
                    return Some(JsonRpcResponse::err(
                        id,
                        ERR_INVALID_PARAMS,
                        "tools/call requires params object with 'name'",
                    ));
                };
                let Some(name) = params.get("name").and_then(Value::as_str) else {
                    return Some(JsonRpcResponse::err(
                        id,
                        ERR_INVALID_PARAMS,
                        "tools/call requires string field 'name'",
                    ));
                };
                let arguments = params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({}));
                let result = self.call_tool(name, arguments);
                let val = serde_json::to_value(result).unwrap_or_else(|_| json!({}));
                Some(JsonRpcResponse::ok(id, val))
            }
            other => Some(JsonRpcResponse::err(
                id,
                ERR_METHOD_NOT_FOUND,
                format!("method '{other}' not supported"),
            )),
        }
    }
}
