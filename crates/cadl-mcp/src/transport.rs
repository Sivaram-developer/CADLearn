//! Replaceable newline-delimited JSON-RPC 2.0 stdio transport for `cadl-mcp`.

use std::io::{self, BufRead, Write};

use crate::protocol::{ERR_PARSE_ERROR, JsonRpcRequest, JsonRpcResponse, RpcId};
use crate::service::McpService;

/// Processes newline-delimited JSON-RPC 2.0 messages from `reader` and writes responses to `writer`.
pub fn serve_reader_writer<R: BufRead, W: Write>(
    service: &McpService,
    reader: R,
    mut writer: W,
) -> io::Result<()> {
    for line_res in reader.lines() {
        let line = line_res?;
        if line.trim().is_empty() {
            continue;
        }
        let response = match serde_json::from_str::<JsonRpcRequest>(&line) {
            Ok(req) => service.handle_jsonrpc(&req),
            Err(err) => Some(JsonRpcResponse::err(
                RpcId::Null,
                ERR_PARSE_ERROR,
                format!("invalid JSON-RPC payload: {err}"),
            )),
        };
        if let Some(resp) = response {
            let encoded = serde_json::to_string(&resp)
                .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
            writer.write_all(encoded.as_bytes())?;
            writer.write_all(b"\n")?;
            writer.flush()?;
        }
    }
    Ok(())
}
