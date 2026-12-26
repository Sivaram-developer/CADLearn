//! Offline integration tests for `cadl-ingest` (Phase 1A).

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use cadl_ingest::{
    DetectedEncoding, DiagnosticSeverity, INGEST_SCHEMA_ID, INGEST_SCHEMA_VERSION, IngestError,
    IngestOptions, LineEndingStyle, SessionCompleteness, SessionManifestDto, SessionRequest,
    ingest_dxf_bytes, ingest_dxf_file, ingest_log_bytes, ingest_log_file, ingest_session,
    ingest_session_with_assets,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let dir = std::env::temp_dir().join(format!("cadl_ingest_test_{pid}_{n}_{label}"));
    fs::create_dir_all(&dir).expect("create temp test dir");
    dir
}

fn cleanup(dir: &PathBuf) {
    let _ = fs::remove_dir_all(dir);
}

#[test]
fn valid_log_and_dxf_pair_preserves_exact_bytes_and_associates_session() {
    let dir = temp_dir("valid_pair");
    let log_path = dir.join("session.LOG");
    let dxf_path = dir.join("drawing.DXF");
    let log_bytes =
        b"Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point: 10,0\r\n\r\n";
    let dxf_bytes = b"0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n";
    fs::write(&log_path, log_bytes).expect("write log");
    fs::write(&dxf_path, dxf_bytes).expect("write dxf");

    let session = ingest_session(
        "s01_synthetic",
        Some(&log_path),
        Some(&dxf_path),
        &IngestOptions::default(),
    )
    .expect("valid session");

    assert_eq!(session.session_id(), "s01_synthetic");
    assert_eq!(session.completeness(), SessionCompleteness::CompletePair);
    assert!(session.diagnostics().is_empty());

    let log = session.command_log().expect("log present");
    assert_eq!(log.raw_bytes(), log_bytes);
    assert_eq!(
        log.decoded_text(),
        "Command: LINE\r\nSpecify first point: 0,0\r\nSpecify next point: 10,0\r\n\r\n"
    );
    assert_eq!(log.metadata().encoding, Some(DetectedEncoding::Ascii));
    assert_eq!(log.metadata().line_ending, Some(LineEndingStyle::Crlf));
    assert_eq!(log.metadata().line_count, Some(4));
    assert_eq!(log.metadata().extension.as_deref(), Some("LOG"));
    assert_eq!(log.metadata().sha256.len(), 64);

    let dxf = session.dxf_drawing().expect("dxf present");
    assert_eq!(dxf.raw_bytes(), dxf_bytes);
    assert_eq!(dxf.metadata().encoding, Some(DetectedEncoding::Ascii));
    assert_eq!(dxf.metadata().line_ending, Some(LineEndingStyle::Crlf));
    assert_eq!(dxf.metadata().line_count, Some(8));

    let json = session.to_manifest_json().expect("serialize manifest");
    let decoded: SessionManifestDto = serde_json::from_str(&json).expect("deserialize manifest");
    assert_eq!(decoded.schema, INGEST_SCHEMA_ID);
    assert_eq!(decoded.schema_version, INGEST_SCHEMA_VERSION);
    assert_eq!(decoded.completeness, SessionCompleteness::CompletePair);
    assert!(decoded.command_log.is_some());
    assert!(decoded.dxf_drawing.is_some());
    assert!(decoded.log_limitations_notice.contains("LOGFILEON"));
    // Manifest must NOT inline raw file contents.
    assert!(!json.contains("Specify first point"));

    cleanup(&dir);
}

#[test]
fn missing_file_and_directory_fail_clearly() {
    let dir = temp_dir("missing");
    let missing = dir.join("nope.log");
    let err = ingest_log_file(&missing, &IngestOptions::default()).expect_err("missing must fail");
    assert!(matches!(err, IngestError::FileNotFound { .. }));
    assert_eq!(err.code(), "FILE_NOT_FOUND");
    let env = err.to_error_envelope();
    assert_eq!(env.schema_version, "1.0.0");
    assert_eq!(env.error.code, "FILE_NOT_FOUND");

    let fake_dir = dir.join("subdir.log");
    fs::create_dir_all(&fake_dir).expect("create dir named .log");
    let err = ingest_log_file(&fake_dir, &IngestOptions::default()).expect_err("dir must fail");
    assert!(matches!(err, IngestError::NotAFile { .. }));
    assert_eq!(err.code(), "NOT_A_FILE");

    cleanup(&dir);
}

#[test]
fn unsupported_and_missing_extensions_rejected() {
    let err = ingest_log_bytes(
        "notes.txt",
        b"Command: LINE\n".to_vec(),
        &IngestOptions::default(),
    )
    .expect_err("txt must fail for log");
    assert!(matches!(err, IngestError::UnsupportedExtension { .. }));
    assert_eq!(err.code(), "UNSUPPORTED_EXTENSION");

    let err = ingest_log_bytes(
        "noext",
        b"Command: LINE\n".to_vec(),
        &IngestOptions::default(),
    )
    .expect_err("missing ext must fail");
    assert!(matches!(
        err,
        IngestError::UnsupportedExtension {
            extension: None,
            ..
        }
    ));

    let err = ingest_dxf_bytes("drawing.dwg", b"AC1032".to_vec(), &IngestOptions::default())
        .expect_err("dwg must fail");
    assert_eq!(err.code(), "UNSUPPORTED_EXTENSION");
}

#[test]
fn empty_files_rejected_by_default_and_warned_when_allowed() {
    let err = ingest_log_bytes("empty.log", Vec::new(), &IngestOptions::default())
        .expect_err("empty log rejected by default");
    assert_eq!(err.code(), "EMPTY_FILE");

    let err = ingest_dxf_bytes("empty.dxf", Vec::new(), &IngestOptions::default())
        .expect_err("empty dxf rejected by default");
    assert_eq!(err.code(), "EMPTY_FILE");

    let opts = IngestOptions {
        allow_empty_files: true,
        ..IngestOptions::default()
    };
    let log = ingest_log_bytes("empty.log", Vec::new(), &opts).expect("empty allowed");
    assert_eq!(log.metadata().byte_len, 0);
    assert_eq!(log.metadata().line_count, Some(0));
    assert_eq!(log.diagnostics()[0].code, "EMPTY_LOG_FILE");
    assert_eq!(log.diagnostics()[0].severity, DiagnosticSeverity::Warning);
}

#[test]
fn encoding_detection_preserves_bom_and_rejects_ambiguous_or_binary_inputs() {
    // UTF-8 with BOM preserves original BOM bytes while decoding text cleanly.
    let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
    utf8_bom.extend_from_slice("Command: TEXT\n café\n".as_bytes());
    let log = ingest_log_bytes("bom.log", utf8_bom.clone(), &IngestOptions::default())
        .expect("utf8 bom ok");
    assert_eq!(log.raw_bytes(), utf8_bom.as_slice());
    assert_eq!(log.metadata().encoding, Some(DetectedEncoding::Utf8Bom));
    assert!(log.metadata().has_bom);
    assert!(log.decoded_text().contains("café"));

    // UTF-16 LE with BOM.
    let mut utf16_le = vec![0xFF, 0xFE];
    for unit in "Command: LINE\r\n".encode_utf16() {
        utf16_le.extend_from_slice(&unit.to_le_bytes());
    }
    let log = ingest_log_bytes("u16le.log", utf16_le.clone(), &IngestOptions::default())
        .expect("utf16 le ok");
    assert_eq!(log.raw_bytes(), utf16_le.as_slice());
    assert_eq!(log.metadata().encoding, Some(DetectedEncoding::Utf16LeBom));
    assert!(log.decoded_text().starts_with("Command: LINE"));

    // Invalid UTF-8 rejected unless Windows-1252 is explicitly permitted.
    let cp1252 = b"Command: TEXT\ncaf\xe9 \x80\n".to_vec();
    let err = ingest_log_bytes("cp.log", cp1252.clone(), &IngestOptions::default())
        .expect_err("non-utf8 rejected by default");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");

    let opts = IngestOptions {
        allow_windows_1252_log: true,
        ..IngestOptions::default()
    };
    let log = ingest_log_bytes("cp.log", cp1252.clone(), &opts).expect("explicit cp1252 ok");
    assert_eq!(log.raw_bytes(), cp1252.as_slice());
    assert_eq!(log.metadata().encoding, Some(DetectedEncoding::Windows1252));
    assert!(log.decoded_text().contains("café €"));
    assert_eq!(log.diagnostics()[0].code, "LOG_DECODED_WINDOWS_1252");

    // Undefined Windows-1252 byte (0x81) still rejected even with opt-in.
    let err = ingest_log_bytes("bad_cp.log", b"abc\x81def".to_vec(), &opts)
        .expect_err("undefined cp1252 rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");

    // NUL bytes in log rejected.
    let err = ingest_log_bytes(
        "bin.log",
        b"Command:\0LINE".to_vec(),
        &IngestOptions::default(),
    )
    .expect_err("nul rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
}

#[test]
fn dxf_container_checks_reject_binary_and_preserve_legacy_single_byte() {
    let err = ingest_dxf_bytes(
        "bin.dxf",
        b"AutoCAD Binary DXF\r\n\x1a\x00".to_vec(),
        &IngestOptions::default(),
    )
    .expect_err("binary dxf rejected");
    assert_eq!(err.code(), "NOT_ASCII_DXF");

    let err = ingest_dxf_bytes(
        "fake.dxf",
        b"{\"not\":\"a dxf\"}".to_vec(),
        &IngestOptions::default(),
    )
    .expect_err("json disguised as dxf rejected");
    assert_eq!(err.code(), "NOT_ASCII_DXF");

    // Self-contained legacy ANSI_1252 DXF must be accepted with warning & untouched raw bytes.
    let dir = temp_dir("dxf_validation");
    let legacy_path = dir.join("synthetic_r2000_ansi1252.dxf");
    let mut legacy_bytes = b"0\r\nSECTION\r\n2\r\nHEADER\r\n9\r\n$ACADVER\r\n1\r\nAC1015\r\n9\r\n$DWGCODEPAGE\r\n3\r\nANSI_1252\r\n0\r\nENDSEC\r\n0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nTEXT\r\n8\r\n0\r\n1\r\nCaf".to_vec();
    legacy_bytes.push(0xE9); // Windows-1252 'é' (invalid UTF-8)
    legacy_bytes.extend_from_slice(b"\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n");
    fs::write(&legacy_path, &legacy_bytes).expect("write legacy dxf");
    let dxf = ingest_dxf_file(&legacy_path, &IngestOptions::default()).expect("legacy dxf ok");
    assert_eq!(dxf.raw_bytes(), legacy_bytes.as_slice());
    assert_eq!(
        dxf.metadata().encoding,
        Some(DetectedEncoding::LegacySingleByteDxf)
    );
    assert!(
        dxf.diagnostics()
            .iter()
            .any(|d| d.code == "DXF_NON_UTF8_BYTES")
    );

    // Self-contained minimal UTF-8 ASCII DXF must pass untouched.
    let ascii_path = dir.join("synthetic_minimal_ascii.dxf");
    let ascii_raw = b"0\r\nSECTION\r\n2\r\nENTITIES\r\n0\r\nLINE\r\n8\r\n0\r\n10\r\n0.0\r\n20\r\n0.0\r\n11\r\n10.0\r\n21\r\n0.0\r\n0\r\nENDSEC\r\n0\r\nEOF\r\n";
    fs::write(&ascii_path, ascii_raw).expect("write ascii dxf");
    let ascii = ingest_dxf_file(&ascii_path, &IngestOptions::default()).expect("ascii dxf ok");
    assert_eq!(ascii.raw_bytes(), ascii_raw.as_slice());
}

#[test]
fn incomplete_sessions_warn_or_reject_based_on_options_and_support_auxiliary_assets() {
    let dir = temp_dir("incomplete");
    let log_path = dir.join("only.log");
    let png_path = dir.join("step1.png");
    let meta_path = dir.join("meta.json");
    fs::write(&log_path, b"Command: CIRCLE\n").expect("write log");
    fs::write(&png_path, b"\x89PNG\r\n\x1a\nfake").expect("write png");
    fs::write(&meta_path, b"{\"note\":\"test\"}").expect("write meta");

    let req = SessionRequest {
        session_id: "partial_01".to_owned(),
        log_path: Some(log_path.clone()),
        dxf_path: None,
        screenshot_paths: vec![png_path],
        metadata_paths: vec![meta_path],
    };
    let session = ingest_session_with_assets(&req, &IngestOptions::default())
        .expect("partial allowed by default");
    assert_eq!(session.completeness(), SessionCompleteness::LogOnly);
    assert_eq!(session.screenshots().len(), 1);
    assert_eq!(session.metadata_files().len(), 1);
    assert!(
        session
            .diagnostics()
            .iter()
            .any(|d| d.code == "INCOMPLETE_SESSION_NO_DXF")
    );

    let strict = IngestOptions {
        require_complete_pair: true,
        ..IngestOptions::default()
    };
    let err = ingest_session_with_assets(&req, &strict).expect_err("strict rejects partial");
    assert_eq!(err.code(), "INCOMPLETE_SESSION");

    let blank_id = ingest_session("   ", Some(&log_path), None, &IngestOptions::default())
        .expect_err("blank session id rejected");
    assert_eq!(blank_id.code(), "INVALID_SESSION_ID");

    let empty_sess = ingest_session("empty_s", None, None, &IngestOptions::default())
        .expect_err("empty session rejected");
    assert_eq!(empty_sess.code(), "EMPTY_SESSION");

    cleanup(&dir);
}

#[test]
fn size_limits_and_mixed_line_endings_are_reported() {
    let opts = IngestOptions {
        max_log_bytes: 8,
        ..IngestOptions::default()
    };
    let err = ingest_log_bytes("big.log", b"0123456789".to_vec(), &opts)
        .expect_err("oversized log rejected");
    assert_eq!(err.code(), "FILE_TOO_LARGE");

    let mixed = ingest_log_bytes(
        "mixed.log",
        b"Command: LINE\r\n0,0\n10,0\r\n".to_vec(),
        &IngestOptions::default(),
    )
    .expect("mixed ok with warning");
    assert_eq!(mixed.metadata().line_ending, Some(LineEndingStyle::Mixed));
    assert!(
        mixed
            .diagnostics()
            .iter()
            .any(|d| d.code == "MIXED_LINE_ENDINGS")
    );
}

#[test]
fn ingests_real_autocad_2027_paired_session_fixture_verbatim() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate");
    let log_path = base.join("session.log");
    let dxf_path = base.join("drawing.dxf");

    let session = ingest_session(
        "s01_autocad2027_2d_plate",
        Some(&log_path),
        Some(&dxf_path),
        &IngestOptions::default(),
    )
    .expect("real AutoCAD 2027 paired session must ingest cleanly");

    assert_eq!(session.completeness(), SessionCompleteness::CompletePair);
    let log_meta = session.command_log().expect("log present").metadata();
    let dxf_meta = session.dxf_drawing().expect("dxf present").metadata();
    assert_eq!(
        log_meta.sha256,
        "7b5c2c00e3d97c373a07a036a059ccd14f309224f4b65b5101af0bc1c64ad8c2"
    );
    assert_eq!(
        dxf_meta.sha256,
        "16e4281e412aa4a433b41c8cd60298557b220c3fa3eb2a0f02265d4a391cbaad"
    );
    assert_eq!(log_meta.byte_len, 10_771);
    assert_eq!(dxf_meta.byte_len, 127_738);
}

#[test]
fn handles_utf16_be_odd_length_invalid_surrogates_and_bom_nul() {
    let opts = IngestOptions::default();

    // UTF-16 BE with BOM preserves raw bytes and decodes cleanly.
    let mut utf16_be = vec![0xFE, 0xFF];
    for unit in "Command: LINE\r\n".encode_utf16() {
        utf16_be.extend_from_slice(&unit.to_be_bytes());
    }
    let log = ingest_log_bytes("u16be.log", utf16_be.clone(), &opts).expect("utf16 be ok");
    assert_eq!(log.raw_bytes(), utf16_be.as_slice());
    assert_eq!(log.metadata().encoding, Some(DetectedEncoding::Utf16BeBom));
    assert!(log.metadata().has_bom);
    assert_eq!(log.decoded_text(), "Command: LINE\r\n");
    assert_eq!(log.diagnostics()[0].code, "LOG_UTF16_DECODED");

    // Odd-length UTF-16 streams rejected for both LE and BE.
    let err = ingest_log_bytes("odd_le.log", vec![0xFF, 0xFE, 0x41], &opts)
        .expect_err("odd-length utf16 le rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
    let err = ingest_log_bytes("odd_be.log", vec![0xFE, 0xFF, 0x41], &opts)
        .expect_err("odd-length utf16 be rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");

    // Unpaired UTF-16 high surrogates rejected for both LE and BE.
    let err = ingest_log_bytes("sur_le.log", vec![0xFF, 0xFE, 0x00, 0xD8], &opts)
        .expect_err("invalid utf16 le surrogate rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
    let err = ingest_log_bytes("sur_be.log", vec![0xFE, 0xFF, 0xD8, 0x00], &opts)
        .expect_err("invalid utf16 be surrogate rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");

    // BOM + NUL rejected for UTF-8, UTF-16 LE, and UTF-16 BE.
    let err = ingest_log_bytes(
        "bom_nul_u8.log",
        vec![0xEF, 0xBB, 0xBF, b'A', 0x00, b'B'],
        &opts,
    )
    .expect_err("utf8 bom with nul rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
    let err = ingest_log_bytes("bom_nul_le.log", vec![0xFF, 0xFE, 0x00, 0x00], &opts)
        .expect_err("utf16 le bom with nul rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
    let err = ingest_log_bytes("bom_nul_be.log", vec![0xFE, 0xFF, 0x00, 0x00], &opts)
        .expect_err("utf16 be bom with nul rejected");
    assert_eq!(err.code(), "UNSUPPORTED_ENCODING");
}
