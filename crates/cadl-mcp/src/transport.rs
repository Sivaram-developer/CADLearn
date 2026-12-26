//! Replaceable newline-delimited JSON-RPC 2.0 stdio transport for `cadl-mcp`.

use std::io::{self, BufRead, Write};

use crate::protocol::{
    ERR_INVALID_REQUEST, ERR_PARSE_ERROR, JsonRpcRequest, JsonRpcResponse, RpcId,
};
use crate::service::McpService;

/// Maximum accepted single newline-delimited JSON-RPC message length (16 MiB).
pub const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;

enum LineRead {
    Eof,
    Line(String),
    TooLong,
}

fn read_line_limited<R: BufRead>(reader: &mut R, max_bytes: usize) -> io::Result<LineRead> {
    let mut buf = Vec::new();
    let mut too_long = false;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() && !too_long {
                return Ok(LineRead::Eof);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if !too_long {
                let take = &available[..pos];
                if buf.len().saturating_add(take.len()) > max_bytes {
                    too_long = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(take);
                }
            }
            reader.consume(pos + 1);
            break;
        }
        let len = available.len();
        if !too_long {
            if buf.len().saturating_add(len) > max_bytes {
                too_long = true;
                buf.clear();
            } else {
                buf.extend_from_slice(available);
            }
        }
        reader.consume(len);
    }
    if too_long {
        return Ok(LineRead::TooLong);
    }
    if buf.ends_with(b"\r") {
        buf.pop();
    }
    String::from_utf8(buf)
        .map(LineRead::Line)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))
}

/// Processes newline-delimited JSON-RPC 2.0 messages from `reader` and writes responses to `writer`.
pub fn serve_reader_writer<R: BufRead, W: Write>(
    service: &McpService,
    mut reader: R,
    mut writer: W,
) -> io::Result<()> {
    loop {
        let response = match read_line_limited(&mut reader, MAX_LINE_BYTES)? {
            LineRead::Eof => break,
            LineRead::TooLong => Some(JsonRpcResponse::err(
                RpcId::Null,
                ERR_INVALID_REQUEST,
                format!("JSON-RPC line exceeds maximum allowed size of {MAX_LINE_BYTES} bytes"),
            )),
            LineRead::Line(line) => {
                if line.trim().is_empty() {
                    continue;
                }
                match serde_json::from_str::<JsonRpcRequest>(&line) {
                    Ok(req) => service.handle_jsonrpc(&req),
                    Err(err) => Some(JsonRpcResponse::err(
                        RpcId::Null,
                        ERR_PARSE_ERROR,
                        format!("invalid JSON-RPC payload: {err}"),
                    )),
                }
            }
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
