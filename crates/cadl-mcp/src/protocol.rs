//! Minimal JSON-RPC 2.0 and MCP protocol DTOs (zero external async/SDK dependency).

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Default supported MCP stdio protocol version.
pub const MCP_PROTOCOL_VERSION: &str = "2024-11-05";

/// JSON-RPC 2.0 parse error code.
pub const ERR_PARSE_ERROR: i32 = -32700;
/// JSON-RPC 2.0 invalid request code.
pub const ERR_INVALID_REQUEST: i32 = -32600;
/// JSON-RPC 2.0 method not found code.
pub const ERR_METHOD_NOT_FOUND: i32 = -32601;
/// JSON-RPC 2.0 invalid params code.
pub const ERR_INVALID_PARAMS: i32 = -32602;

/// JSON-RPC request/response identifier.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RpcId {
    /// Numeric request ID.
    Number(i64),
    /// String request ID.
    String(String),
    /// Explicit null ID (used on parse failures).
    Null,
}

/// Incoming JSON-RPC 2.0 request or notification.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: String,
    /// Optional request ID (omitted for notifications).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<RpcId>,
    /// RPC method name (`"initialize"`, `"tools/list"`, `"tools/call"`, `"ping"`, etc.).
    pub method: String,
    /// Optional method parameters.
    #[serde(default)]
    pub params: Option<Value>,
}

/// Structured JSON-RPC 2.0 protocol error.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcError {
    /// Standard JSON-RPC error code.
    pub code: i32,
    /// Human-readable error message.
    pub message: String,
    /// Optional structured error details.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

/// Outgoing JSON-RPC 2.0 response envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    /// Protocol version (`"2.0"`).
    pub jsonrpc: String,
    /// Correlated request ID.
    pub id: RpcId,
    /// Success payload (mutually exclusive with `error`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// Error payload (mutually exclusive with `result`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

impl JsonRpcResponse {
    /// Builds a successful JSON-RPC 2.0 response.
    #[must_use]
    pub fn ok(id: RpcId, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: Some(result),
            error: None,
        }
    }

    /// Builds a protocol-level JSON-RPC 2.0 error response.
    #[must_use]
    pub fn err(id: RpcId, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_owned(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// MCP tool annotations indicating read-only vs. mutating execution semantics.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolAnnotations {
    /// `true` when the tool never mutates drawings, files, or job directories.
    #[serde(rename = "readOnlyHint")]
    pub read_only_hint: bool,
    /// `true` when the tool requires explicit user intent before executing.
    #[serde(rename = "destructiveHint")]
    pub destructive_hint: bool,
}

/// MCP tool descriptor exposed by `tools/list`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolDescriptor {
    /// Stable tool identifier.
    pub name: String,
    /// Concise factual description.
    pub description: String,
    /// JSON Schema describing expected arguments.
    #[serde(rename = "inputSchema")]
    pub input_schema: Value,
    /// Read-only / safety hints.
    pub annotations: ToolAnnotations,
}

/// Single text content block returned by `tools/call`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TextContent {
    /// Always `"text"`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Serialized deterministic JSON or Markdown text.
    pub text: String,
}

/// MCP `tools/call` result envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolCallResult {
    /// Returned content items.
    pub content: Vec<TextContent>,
    /// `true` when the tool returned a structured domain/validation error.
    #[serde(rename = "isError")]
    pub is_error: bool,
}

impl ToolCallResult {
    /// Wraps a deterministic JSON payload as a successful tool result.
    #[must_use]
    pub fn ok_json(value: &Value) -> Self {
        let text = serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_owned());
        Self {
            content: vec![TextContent {
                kind: "text".to_owned(),
                text,
            }],
            is_error: false,
        }
    }

    /// Wraps a structured error `{ ok: false, error: { code, message } }` as an MCP error result.
    #[must_use]
    pub fn err(code: &str, message: impl Into<String>) -> Self {
        let payload = serde_json::json!({
            "ok": false,
            "error": {
                "code": code,
                "message": message.into(),
            }
        });
        let text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_owned());
        Self {
            content: vec![TextContent {
                kind: "text".to_owned(),
                text,
            }],
            is_error: true,
        }
    }
}
