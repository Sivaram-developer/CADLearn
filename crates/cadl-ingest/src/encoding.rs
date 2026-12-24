//! Encoding detection and lossless decoding helpers for command logs and DXF sanity checks.
//!
//! Raw bytes are never modified. Ambiguous 8-bit encodings are never guessed silently:
//! Windows-1252 decoding for `.LOG` files runs only when explicitly opted into via options.

use serde::{Deserialize, Serialize};

/// Detected character encoding of an ingested text asset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DetectedEncoding {
    /// Pure 7-bit ASCII (valid UTF-8 subset).
    Ascii,
    /// Valid UTF-8 without byte-order mark.
    Utf8,
    /// Valid UTF-8 prefixed with a byte-order mark (`EF BB BF`).
    Utf8Bom,
    /// Valid UTF-16 little-endian prefixed with BOM (`FF FE`).
    Utf16LeBom,
    /// Valid UTF-16 big-endian prefixed with BOM (`FE FF`).
    Utf16BeBom,
    /// Explicitly permitted Windows-1252 single-byte text.
    Windows1252,
    /// Non-UTF-8 single-byte ASCII DXF content; raw bytes preserved for Layer 3 `$DWGCODEPAGE` decoding.
    LegacySingleByteDxf,
    /// Binary or unsupported encoding (not decoded).
    BinaryOrUnsupported,
}

/// Line-ending style observed in the decoded text or ASCII byte stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEndingStyle {
    /// Unix LF (`\n`) only.
    Lf,
    /// Windows CRLF (`\r\n`) only.
    Crlf,
    /// Legacy CR (`\r`) only.
    Cr,
    /// More than one line-ending style appears in the file.
    Mixed,
    /// No line terminators present (single line or empty).
    None,
}

/// Windows-1252 mapping for bytes `0x80..=0x9F`; `None` marks undefined code points.
const CP1252_HIGH: [Option<char>; 32] = [
    Some('\u{20AC}'),
    None,
    Some('\u{201A}'),
    Some('\u{0192}'),
    Some('\u{201E}'),
    Some('\u{2026}'),
    Some('\u{2020}'),
    Some('\u{2021}'),
    Some('\u{02C6}'),
    Some('\u{2030}'),
    Some('\u{0160}'),
    Some('\u{2039}'),
    Some('\u{0152}'),
    None,
    Some('\u{017D}'),
    None,
    None,
    Some('\u{2018}'),
    Some('\u{2019}'),
    Some('\u{201C}'),
    Some('\u{201D}'),
    Some('\u{2022}'),
    Some('\u{2013}'),
    Some('\u{2014}'),
    Some('\u{02DC}'),
    Some('\u{2122}'),
    Some('\u{0161}'),
    Some('\u{203A}'),
    Some('\u{0153}'),
    None,
    Some('\u{017E}'),
    Some('\u{0178}'),
];

pub(crate) struct DecodedText {
    pub(crate) text: String,
    pub(crate) encoding: DetectedEncoding,
    pub(crate) has_bom: bool,
    pub(crate) line_ending: LineEndingStyle,
    pub(crate) line_count: usize,
}

pub(crate) fn decode_log_bytes(
    bytes: &[u8],
    allow_windows_1252: bool,
) -> Result<DecodedText, &'static str> {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        let rest = &bytes[3..];
        if rest.contains(&0) {
            return Err("UTF-8 BOM log contains NUL bytes");
        }
        let text = std::str::from_utf8(rest).map_err(|_| "invalid UTF-8 sequence after BOM")?;
        let (line_ending, line_count) = inspect_lines_str(text);
        return Ok(DecodedText {
            text: text.to_owned(),
            encoding: DetectedEncoding::Utf8Bom,
            has_bom: true,
            line_ending,
            line_count,
        });
    }

    if bytes.starts_with(&[0xFF, 0xFE]) {
        let text = decode_utf16(&bytes[2..], false)?;
        let (line_ending, line_count) = inspect_lines_str(&text);
        return Ok(DecodedText {
            text,
            encoding: DetectedEncoding::Utf16LeBom,
            has_bom: true,
            line_ending,
            line_count,
        });
    }

    if bytes.starts_with(&[0xFE, 0xFF]) {
        let text = decode_utf16(&bytes[2..], true)?;
        let (line_ending, line_count) = inspect_lines_str(&text);
        return Ok(DecodedText {
            text,
            encoding: DetectedEncoding::Utf16BeBom,
            has_bom: true,
            line_ending,
            line_count,
        });
    }

    if bytes.contains(&0) {
        return Err("log contains NUL bytes (binary or UTF-16 without BOM is unsupported)");
    }

    if let Ok(text) = std::str::from_utf8(bytes) {
        let encoding = if bytes.is_ascii() {
            DetectedEncoding::Ascii
        } else {
            DetectedEncoding::Utf8
        };
        let (line_ending, line_count) = inspect_lines_str(text);
        return Ok(DecodedText {
            text: text.to_owned(),
            encoding,
            has_bom: false,
            line_ending,
            line_count,
        });
    }

    if allow_windows_1252 {
        let text = decode_windows_1252(bytes)?;
        let (line_ending, line_count) = inspect_lines_str(&text);
        return Ok(DecodedText {
            text,
            encoding: DetectedEncoding::Windows1252,
            has_bom: false,
            line_ending,
            line_count,
        });
    }

    Err(
        "log is not valid UTF-8 (enable explicit Windows-1252 opt-in only if source encoding is known)",
    )
}

fn decode_utf16(bytes: &[u8], big_endian: bool) -> Result<String, &'static str> {
    if !bytes.len().is_multiple_of(2) {
        return Err("UTF-16 stream has odd byte length");
    }
    let (pairs, _) = bytes.as_chunks::<2>();
    let units = pairs.iter().map(|&pair| {
        if big_endian {
            u16::from_be_bytes(pair)
        } else {
            u16::from_le_bytes(pair)
        }
    });
    let mut out = String::with_capacity(bytes.len() / 2);
    for ch in char::decode_utf16(units) {
        let ch = ch.map_err(|_| "invalid UTF-16 surrogate pair")?;
        if ch == '\0' {
            return Err("UTF-16 log contains NUL character");
        }
        out.push(ch);
    }
    Ok(out)
}

fn decode_windows_1252(bytes: &[u8]) -> Result<String, &'static str> {
    let mut out = String::with_capacity(bytes.len());
    for &b in bytes {
        match b {
            0x00..=0x7F => out.push(char::from(b)),
            0x80..=0x9F => match CP1252_HIGH[usize::from(b - 0x80)] {
                Some(ch) => out.push(ch),
                None => return Err("undefined Windows-1252 byte encountered"),
            },
            0xA0..=0xFF => out.push(char::from(b)),
        }
    }
    Ok(out)
}

pub(crate) fn inspect_lines_str(text: &str) -> (LineEndingStyle, usize) {
    inspect_lines_bytes(text.as_bytes())
}

pub(crate) fn inspect_lines_bytes(bytes: &[u8]) -> (LineEndingStyle, usize) {
    if bytes.is_empty() {
        return (LineEndingStyle::None, 0);
    }
    let mut has_lf = false;
    let mut has_crlf = false;
    let mut has_cr = false;
    let mut terminators = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        match bytes[i] {
            b'\r' => {
                terminators += 1;
                if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                    has_crlf = true;
                    i += 2;
                } else {
                    has_cr = true;
                    i += 1;
                }
            }
            b'\n' => {
                has_lf = true;
                terminators += 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    let ends_with_newline = matches!(bytes.last(), Some(b'\n' | b'\r'));
    let line_count = if ends_with_newline {
        terminators
    } else {
        terminators + 1
    };
    let style = match (has_lf, has_crlf, has_cr) {
        (false, false, false) => LineEndingStyle::None,
        (true, false, false) => LineEndingStyle::Lf,
        (false, true, false) => LineEndingStyle::Crlf,
        (false, false, true) => LineEndingStyle::Cr,
        _ => LineEndingStyle::Mixed,
    };
    (style, line_count)
}

/// Validates basic ASCII-DXF container characteristics without modifying bytes or parsing geometry.
/// Returns `(DetectedEncoding, has_bom, line_ending, line_count)`.
pub(crate) fn inspect_ascii_dxf(
    bytes: &[u8],
) -> Result<(DetectedEncoding, bool, LineEndingStyle, usize), &'static str> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err("binary DXF is not supported; export as ASCII DXF");
    }
    let (has_bom, body) = match bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        Some(rest) => (true, rest),
        None => (false, bytes),
    };
    if body.contains(&0) {
        return Err("DXF contains NUL bytes and does not appear to be ASCII DXF");
    }
    // Check that the first non-empty line is a valid integer DXF group code (e.g. `0` or `999`).
    let first_non_empty = body
        .split(|&b| b == b'\n' || b == b'\r')
        .map(|line| line.trim_ascii())
        .find(|line| !line.is_empty());
    if let Some(first) = first_non_empty {
        let valid_code = std::str::from_utf8(first)
            .ok()
            .and_then(|s| s.parse::<i32>().ok())
            .is_some();
        if !valid_code {
            return Err("first non-empty line is not a DXF integer group code");
        }
    }
    let (line_ending, line_count) = inspect_lines_bytes(body);
    let encoding = if has_bom {
        if std::str::from_utf8(body).is_err() {
            return Err("UTF-8 BOM DXF contains invalid UTF-8 bytes");
        }
        DetectedEncoding::Utf8Bom
    } else if body.is_ascii() {
        DetectedEncoding::Ascii
    } else if std::str::from_utf8(body).is_ok() {
        DetectedEncoding::Utf8
    } else {
        // Pre-R2007 ASCII DXF files may use a legacy single-byte code page declared in `$DWGCODEPAGE`.
        // Raw bytes are preserved untouched for Layer 3 decoding.
        DetectedEncoding::LegacySingleByteDxf
    };
    Ok((encoding, has_bom, line_ending, line_count))
}
