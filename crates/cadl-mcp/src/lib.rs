//! CADL Replaceable Pure-Rust MCP Server (`cadl-mcp`).
//!
//! Licensed under the Apache License, Version 2.0.
//!
//! # Architecture & Boundaries
//! - Pure-Rust transport adapter only (`#![forbid(unsafe_code)]`, zero AI/LLM, zero Python,
//!   zero AutoCAD SDK dependencies).
//! - Delegates every inspection, planning, teaching, and execution call directly to the existing
//!   CADLearn library crates (`cadl-analysis`, `cadl-knowledge`, `cadl-planner`, `cadl-reconstruct`,
//!   `cadl-docgen`, `cadl-trace`, `cadl-bridge`).
//! - Never exposes arbitrary AutoCAD command execution or raw script injection.
//! - Read-only tools never mutate source drawings or job directories; execution tools require
//!   `explicit_user_intent: true`, enforce the verified `PlanStepExecutor` allowlist, prevent
//!   duplicate job execution, and never silently upgrade unverified plans.

pub mod protocol;
pub mod safety;
pub mod service;
pub mod tools;
pub mod transport;

pub use protocol::{
    JsonRpcError, JsonRpcRequest, JsonRpcResponse, MCP_PROTOCOL_VERSION, RpcId, TextContent,
    ToolAnnotations, ToolCallResult, ToolDescriptor,
};
pub use safety::{
    EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS, SUPPORTED_HEADLESS_COMMANDS, normalize_command,
    validate_execution_steps,
};
pub use service::{McpRuntimeConfig, McpService};
pub use tools::{ToolErrorPayload, tool_catalog};
pub use transport::serve_reader_writer;
