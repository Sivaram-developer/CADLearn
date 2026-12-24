//! End-to-end integration tests for the `cadl` CLI binary.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn cadl_bin() -> &'static str {
    env!("CARGO_BIN_EXE_cadl")
}

fn synthetic_log_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../cadl-log-parser/tests/synthetic_logs/s01_basic_drafting_synthetic.log")
}

#[test]
fn cli_reconstruct_and_export_md_succeed_end_to_end() {
    let log_path = synthetic_log_path();
    let out_dir = env::temp_dir().join(format!("cadl_cli_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create temp dir");

    // 1. reconstruct -> JSON
    let rec_out = Command::new(cadl_bin())
        .args(["reconstruct", "--log"])
        .arg(&log_path)
        .output()
        .expect("run cadl reconstruct");
    assert!(
        rec_out.status.success(),
        "reconstruct failed: {}",
        String::from_utf8_lossy(&rec_out.stderr)
    );
    let rec_json: serde_json::Value =
        serde_json::from_slice(&rec_out.stdout).expect("valid reconstruct json");
    assert_eq!(rec_json["schema"], "cadl.reconstruct.process");
    assert_eq!(rec_json["schema_version"], "1.0.0");

    // 2. export-md -> Markdown file + Lesson JSON file
    let md_path = out_dir.join("lesson.md");
    let lesson_json_path = out_dir.join("lesson.json");
    let exp_out = Command::new(cadl_bin())
        .args(["export-md", "--log"])
        .arg(&log_path)
        .args(["--title", "CLI Test Lesson", "--out"])
        .arg(&md_path)
        .arg("--lesson-json")
        .arg(&lesson_json_path)
        .output()
        .expect("run cadl export-md");
    assert!(
        exp_out.status.success(),
        "export-md failed: {}",
        String::from_utf8_lossy(&exp_out.stderr)
    );

    let md = fs::read_to_string(&md_path).expect("read markdown");
    assert!(md.contains("# CLI Test Lesson"));
    assert!(md.contains("OFFSET by distance 10"));
    assert!(md.contains("DXF_NOT_PROVIDED"));

    let lesson_raw = fs::read_to_string(&lesson_json_path).expect("read lesson json");
    let lesson_json: serde_json::Value =
        serde_json::from_str(&lesson_raw).expect("valid lesson json");
    assert_eq!(lesson_json["schema"], "cadl.docgen.lesson");

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn cli_rejects_unknown_subcommand_and_missing_required_flags() {
    let out = Command::new(cadl_bin())
        .arg("nonexistent")
        .output()
        .expect("run cadl nonexistent");
    assert!(!out.status.success());

    let out2 = Command::new(cadl_bin())
        .arg("parse-log")
        .output()
        .expect("run cadl parse-log without --log");
    assert!(!out2.status.success());
}
