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
    assert_eq!(rec_json["schema_version"], "1.2.0");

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

    let out3 = Command::new(cadl_bin())
        .args(["analyze"])
        .output()
        .expect("run cadl analyze without --dxf or --scene");
    assert!(!out3.status.success());

    let out4 = Command::new(cadl_bin())
        .args(["reconstruct", "--log"])
        .arg(synthetic_log_path())
        .args(["--dxf", "a.dxf", "--scene", "b.json"])
        .output()
        .expect("run cadl reconstruct with both --dxf and --scene");
    assert!(!out4.status.success());
}

#[test]
fn cli_paired_log_and_dxf_correlation_on_real_autocad_2027_s01() {
    let base = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate");
    let log_path = base.join("session.log");
    let dxf_path = base.join("drawing.dxf");

    // 1. analyze-dxf -> valid GeometrySceneDto JSON
    let dxf_out = Command::new(cadl_bin())
        .args(["analyze-dxf", "--dxf"])
        .arg(&dxf_path)
        .output()
        .expect("run cadl analyze-dxf");
    assert!(
        dxf_out.status.success(),
        "analyze-dxf failed: {}",
        String::from_utf8_lossy(&dxf_out.stderr)
    );
    let scene_json: serde_json::Value =
        serde_json::from_slice(&dxf_out.stdout).expect("valid scene json");
    assert_eq!(scene_json["schema"], "cadl.analysis.geometry_scene");
    assert_eq!(scene_json["backend"], "civkit");

    // 2. export-md with --log and --dxf -> correlated Markdown with verified DXF geometry
    let md_out = Command::new(cadl_bin())
        .args(["export-md", "--log"])
        .arg(&log_path)
        .arg("--dxf")
        .arg(&dxf_path)
        .output()
        .expect("run cadl export-md with --dxf");
    assert!(
        md_out.status.success(),
        "export-md --dxf failed: {}",
        String::from_utf8_lossy(&md_out.stderr)
    );
    let md = String::from_utf8_lossy(&md_out.stdout);
    assert!(md.contains("Correlated with DXF geometry scene"));
    assert!(md.contains("**Verified DXF Geometry:**"));
    assert!(!md.contains("DXF_NOT_PROVIDED"));
    assert!(!md.contains("DXF_ENTITY_WITHOUT_LOG_MATCH"));

    // 2b. export-html with --log and --dxf -> standalone HTML with embedded SVG
    let html_out = Command::new(cadl_bin())
        .args(["export-html", "--log"])
        .arg(&log_path)
        .arg("--dxf")
        .arg(&dxf_path)
        .output()
        .expect("run cadl export-html with --dxf");
    assert!(
        html_out.status.success(),
        "export-html --dxf failed: {}",
        String::from_utf8_lossy(&html_out.stderr)
    );
    let html = String::from_utf8_lossy(&html_out.stdout);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("<svg "));
    assert!(html.contains("Verified 2D DXF Geometry"));

    // 3. Reject passing both --dxf and --scene together
    let conflict = Command::new(cadl_bin())
        .args(["reconstruct", "--log"])
        .arg(&log_path)
        .arg("--dxf")
        .arg(&dxf_path)
        .arg("--scene")
        .arg(&dxf_path)
        .output()
        .expect("run conflicting flags");
    assert!(!conflict.status.success());
}

#[test]
fn cli_analyze_and_direct_dxf_correlation_work_end_to_end() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_dir = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate");
    let s01_log = s01_dir.join("session.log");
    let s01_dxf = s01_dir.join("drawing.dxf");
    let f3_dxf = root.join("tests/fixtures/dxf/f3_units_mismatch.dxf");

    // 1. analyze --dxf -> geometry_scene 1.1.0
    let scene_out = Command::new(cadl_bin())
        .args(["analyze", "--dxf"])
        .arg(&s01_dxf)
        .output()
        .expect("run cadl analyze --dxf");
    assert!(
        scene_out.status.success(),
        "analyze failed: {}",
        String::from_utf8_lossy(&scene_out.stderr)
    );
    let scene_json: serde_json::Value =
        serde_json::from_slice(&scene_out.stdout).expect("valid scene json");
    assert_eq!(scene_json["schema"], "cadl.analysis.geometry_scene");
    assert_eq!(scene_json["schema_version"], "1.1.0");

    // 2. analyze --dxf --feature-graph -> feature_graph 1.0.0
    let fg_out = Command::new(cadl_bin())
        .args(["analyze", "--dxf"])
        .arg(&s01_dxf)
        .arg("--feature-graph")
        .output()
        .expect("run cadl analyze --feature-graph");
    assert!(fg_out.status.success());
    let fg_json: serde_json::Value = serde_json::from_slice(&fg_out.stdout).expect("valid fg json");
    assert_eq!(fg_json["schema"], "cadl.analysis.feature_graph");

    // 3. analyze --dxf --defects on f3 -> DIMENSION_OVERRIDE_MISMATCH
    let def_out = Command::new(cadl_bin())
        .args(["analyze", "--dxf"])
        .arg(&f3_dxf)
        .arg("--defects")
        .output()
        .expect("run cadl analyze --defects");
    assert!(def_out.status.success());
    let def_json: serde_json::Value =
        serde_json::from_slice(&def_out.stdout).expect("valid defects json");
    assert_eq!(def_json["schema"], "cadl.analysis.defects");
    assert!(def_json["defect_counts"]["DIMENSION_OVERRIDE_MISMATCH"].is_u64());
    assert!(def_json["defect_counts"]["UNITS_HEADER_CONFLICT"].is_u64());

    // 4. analyze --dxf --all -> bundle 1.0.0
    let bundle_out = Command::new(cadl_bin())
        .args(["analyze", "--dxf"])
        .arg(&s01_dxf)
        .arg("--all")
        .output()
        .expect("run cadl analyze --all");
    assert!(bundle_out.status.success());
    let bundle_json: serde_json::Value =
        serde_json::from_slice(&bundle_out.stdout).expect("valid bundle json");
    assert_eq!(bundle_json["schema"], "cadl.analysis.bundle");

    // 5. reconstruct --log --dxf correlates directly without intermediate scene JSON.
    let rec_out = Command::new(cadl_bin())
        .args(["reconstruct", "--log"])
        .arg(&s01_log)
        .arg("--dxf")
        .arg(&s01_dxf)
        .output()
        .expect("run cadl reconstruct --dxf");
    assert!(
        rec_out.status.success(),
        "reconstruct --dxf failed: {}",
        String::from_utf8_lossy(&rec_out.stderr)
    );
    let rec_json: serde_json::Value =
        serde_json::from_slice(&rec_out.stdout).expect("valid reconstruct json");
    assert_eq!(rec_json["geometry_correlation_status"], "correlated");

    // 6. export-md --log --dxf includes correlated DXF geometry references.
    let md_out = Command::new(cadl_bin())
        .args(["export-md", "--log"])
        .arg(&s01_log)
        .arg("--dxf")
        .arg(&s01_dxf)
        .output()
        .expect("run cadl export-md --dxf");
    assert!(md_out.status.success());
    let md = String::from_utf8_lossy(&md_out.stdout);
    assert!(md.contains("Correlated with DXF geometry scene"));
    assert!(md.contains("[Geometry]"));
}

#[test]
fn cli_trace_replay_and_bridge_qualify_work_offline() {
    let out_dir = env::temp_dir().join(format!("cadl_cli_b_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    fs::create_dir_all(&out_dir).expect("create temp dir");

    let trace_path = out_dir.join("events.jsonl");
    let ev0 = serde_json::json!({
        "schema": "cadl.trace.event",
        "schema_version": "1.0.0",
        "session_id": "cli_trace_01",
        "seq": 0,
        "nest_depth": 0,
        "payload": {
            "event_kind": "stage_marker",
            "label": "setup"
        }
    });
    fs::write(
        &trace_path,
        format!("{}\n", serde_json::to_string(&ev0).expect("ser")),
    )
    .expect("write trace");

    let replay_out = Command::new(cadl_bin())
        .args(["trace-replay", "--trace"])
        .arg(&trace_path)
        .output()
        .expect("run cadl trace-replay");
    assert!(
        replay_out.status.success(),
        "trace-replay failed: {}",
        String::from_utf8_lossy(&replay_out.stderr)
    );
    let tl: serde_json::Value =
        serde_json::from_slice(&replay_out.stdout).expect("valid timeline json");
    assert_eq!(tl["session_id"], "cli_trace_01");
    assert_eq!(tl["event_count"], 1);

    let qual_out = Command::new(cadl_bin())
        .args([
            "bridge-qualify",
            "--accore",
            "C:\\missing\\accoreconsole.exe",
            "--dll",
            "C:\\missing\\Cadl.Autocad.Core.dll",
        ])
        .output()
        .expect("run cadl bridge-qualify");
    assert!(qual_out.status.success());
    let qual: serde_json::Value =
        serde_json::from_slice(&qual_out.stdout).expect("valid qualification json");
    assert_eq!(qual["schema"], "cadl.bridge.qualification");
    assert_eq!(qual["qualified"], false);

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn cli_kb_build_and_feedback_produce_byte_identical_kb() {
    let out_dir = env::temp_dir().join(format!("cadl_cli_c_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&out_dir);
    let ex_dir = out_dir.join("exercises").join("t1_01_demo");
    fs::create_dir_all(&ex_dir).expect("create ex dir");

    let trace = serde_json::json!({
        "schema": "cadl.trace.event",
        "schema_version": "1.0.0",
        "session_id": "cli_kb_01",
        "seq": 0,
        "command_id": 1,
        "nest_depth": 1,
        "payload": {
            "event_kind": "command_lifecycle",
            "phase": "will_start",
            "global_name": "LINE"
        }
    });
    let trace_end = serde_json::json!({
        "schema": "cadl.trace.event",
        "schema_version": "1.0.0",
        "session_id": "cli_kb_01",
        "seq": 1,
        "command_id": 1,
        "nest_depth": 0,
        "payload": {
            "event_kind": "command_lifecycle",
            "phase": "ended",
            "global_name": "LINE"
        }
    });
    fs::write(
        ex_dir.join("events.jsonl"),
        format!(
            "{}\n{}\n",
            serde_json::to_string(&trace).expect("ser 0"),
            serde_json::to_string(&trace_end).expect("ser 1"),
        ),
    )
    .expect("write events.jsonl");

    let kb1_path = out_dir.join("kb1.json");
    let kb2_path = out_dir.join("kb2.json");
    let ex_root = out_dir.join("exercises");
    for target in [&kb1_path, &kb2_path] {
        let out = Command::new(cadl_bin())
            .args(["kb-build", "--exercises"])
            .arg(&ex_root)
            .args(["--out"])
            .arg(target)
            .output()
            .expect("run cadl kb-build");
        assert!(
            out.status.success(),
            "kb-build failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let kb1 = fs::read_to_string(&kb1_path).expect("read kb1");
    let kb2 = fs::read_to_string(&kb2_path).expect("read kb2");
    assert_eq!(kb1, kb2);

    let ledger_path = out_dir.join("feedback.json");
    let ledger = serde_json::json!({
        "schema": "cadl.knowledge.feedback",
        "schema_version": "1.0.0",
        "entries": [{
            "feedback_id": "fb-cli-1",
            "author_role": "instructor",
            "approval_status": "approved",
            "rationale": "Set micro-gap threshold",
            "action": {
                "action": "adjust_defect_threshold",
                "defect_code": "OPEN_CONTOUR_MICRO_GAP",
                "value": 0.1
            }
        }]
    });
    fs::write(
        &ledger_path,
        serde_json::to_string_pretty(&ledger).expect("ser ledger"),
    )
    .expect("write ledger");

    let fb_out = Command::new(cadl_bin())
        .args(["feedback", "--kb"])
        .arg(&kb1_path)
        .args(["--ledger"])
        .arg(&ledger_path)
        .output()
        .expect("run cadl feedback");
    assert!(
        fb_out.status.success(),
        "feedback failed: {}",
        String::from_utf8_lossy(&fb_out.stderr)
    );
    let updated: serde_json::Value =
        serde_json::from_slice(&fb_out.stdout).expect("parse updated kb");
    assert_eq!(updated["schema"], "cadl.knowledge.kb");
    assert_eq!(updated["defect_thresholds"]["OPEN_CONTOUR_MICRO_GAP"], 0.1);
    assert_eq!(
        updated["applied_feedback_ids"],
        serde_json::json!(["fb-cli-1"])
    );

    let _ = fs::remove_dir_all(&out_dir);
}

#[test]
fn cli_plan_and_teach_work_end_to_end_on_real_s01_dxf() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_dxf = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");

    let plan_out = Command::new(cadl_bin())
        .args(["plan", "--dxf"])
        .arg(&s01_dxf)
        .output()
        .expect("run cadl plan");
    assert!(
        plan_out.status.success(),
        "plan failed: {}",
        String::from_utf8_lossy(&plan_out.stderr)
    );
    let plan_json: serde_json::Value =
        serde_json::from_slice(&plan_out.stdout).expect("valid plan json");
    assert_eq!(plan_json["schema"], "cadl.planner.result");
    assert!(plan_json["plans"].as_array().is_some_and(|a| !a.is_empty()));
    assert_eq!(plan_json["plans"][0]["is_historical"], false);

    let teach_out = Command::new(cadl_bin())
        .args(["teach", "--dxf"])
        .arg(&s01_dxf)
        .output()
        .expect("run cadl teach");
    assert!(
        teach_out.status.success(),
        "teach failed: {}",
        String::from_utf8_lossy(&teach_out.stderr)
    );
    let md = String::from_utf8_lossy(&teach_out.stdout);
    assert!(md.contains("Synthetic construction guide: drawing.dxf"));
    assert!(md.contains("**Why This Step:**"));
    assert!(md.contains("Source DXF"));
}

#[test]
fn cli_verify_accore_rejects_traversal_job_id_before_writing_blank_dxf() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_dxf = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let tmp = std::env::temp_dir().join(format!("cadl_cli_jobid_{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let work_dir = tmp.join("work");
    fs::create_dir_all(&work_dir).expect("create work dir");

    let out = Command::new(cadl_bin())
        .args([
            "plan",
            "--dxf",
            &s01_dxf.to_string_lossy(),
            "--verify-accore",
            "--accore",
            "missing_accore.exe",
            "--dll",
            "missing.dll",
            "--work-dir",
            &work_dir.to_string_lossy(),
            "--job-id",
            "../escape",
        ])
        .output()
        .expect("run cadl plan --verify-accore");
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("job_id"), "unexpected stderr: {stderr}");
    assert!(!tmp.join("verify_blank_escape.dxf").exists());
    assert!(!work_dir.join("verify_blank_../escape.dxf").exists());

    let _ = fs::remove_dir_all(&tmp);
}
