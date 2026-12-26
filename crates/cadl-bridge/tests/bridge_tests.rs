//! Offline integration tests for `cadl-bridge` CLR guards, atomic job receipts,
//! lock-file refusal, cancellation races, and read-only `LiveSessionReader`.

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::{Arc, Barrier};
use std::thread;
use std::time::Duration;

use cadl_bridge::{
    AccoreSupervisor, BRIDGE_RECEIPT_SCHEMA_ID, BRIDGE_RECEIPT_SCHEMA_VERSION, HeadlessJobDto,
    HeadlessOperation, JobDirectory, JobExecutor, JobReceiptDto, LiveSessionReader, ReceiptStatus,
    RunJobRequest, SESSION_MANIFEST_FILE, assert_clr_compatible, parse_runtimeconfig_clr,
    write_synced_bytes,
};
use cadl_ingest::sha256_hex;
use cadl_trace::{
    HostClrTarget, RecordingStatus, TRACE_EVENT_SCHEMA_ID, TRACE_EVENT_SCHEMA_VERSION,
    TRACE_MANIFEST_SCHEMA_ID, TRACE_MANIFEST_SCHEMA_VERSION, TraceEventEnvelopeDto,
    TraceEventPayloadDto, TraceSessionManifestDto, append_event,
};

fn temp_dir(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!("cadl_bridge_{name}_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

struct MockWorker {
    tamper_output_sha: bool,
    skip_claim: bool,
}

impl JobExecutor for MockWorker {
    fn execute(
        &self,
        job_dir: &JobDirectory,
        _job: &HeadlessJobDto,
        _timeout: Duration,
    ) -> Result<(), cadl_bridge::BridgeError> {
        let claimed = if self.skip_claim {
            None
        } else {
            Some(job_dir.claim_job()?)
        };
        let out_bytes = br#"{"schema":"cadl.analysis.geometry_scene","entities":[]}"#;
        let out_sha = if self.tamper_output_sha {
            "0".repeat(64)
        } else {
            sha256_hex(out_bytes)
        };
        let job = claimed.as_ref().unwrap_or(_job);
        let out_path = job_dir.path().join(&job.output_file_name);
        write_synced_bytes(&out_path, out_bytes)?;
        let receipt = JobReceiptDto {
            schema: BRIDGE_RECEIPT_SCHEMA_ID.to_owned(),
            schema_version: BRIDGE_RECEIPT_SCHEMA_VERSION.to_owned(),
            job_id: job.job_id.clone(),
            status: ReceiptStatus::Done,
            host_clr: job.expected_host_clr.clone(),
            autocad_version: "AutoCAD 2027 (Mock)".to_owned(),
            worker_dll_sha256: job.worker_dll_sha256.clone(),
            input_drawing_sha256: job.input_drawing_sha256.clone(),
            dbmod: 0,
            output_file_name: Some(job.output_file_name.clone()),
            output_sha256: Some(out_sha),
            step_deltas_file: None,
            diagnostics: Vec::new(),
            error: None,
        };
        job_dir.write_receipt(&receipt)?;
        Ok(())
    }
}

#[test]
fn clr_guard_refuses_net8_net10_mixing_and_parses_runtimeconfigs() {
    let rc8 = r#"{"runtimeOptions":{"tfm":"net8.0","framework":{"name":"Microsoft.NETCore.App","version":"8.0.10"}}}"#;
    let rc10 = r#"{"runtimeOptions":{"frameworks":[{"name":"Microsoft.NETCore.App","version":"10.0.12"}]}}"#;
    let c8 = parse_runtimeconfig_clr(rc8).expect("parse net8");
    let c10 = parse_runtimeconfig_clr(rc10).expect("parse net10");
    assert_eq!(c8, HostClrTarget::Net8Windows);
    assert_eq!(c10, HostClrTarget::Net10Windows);
    assert!(assert_clr_compatible(&c10, &c10).is_ok());
    assert_eq!(
        assert_clr_compatible(&c10, &c8)
            .expect_err("net10 host must refuse net8 dll")
            .code(),
        "BRIDGE_CLR_MISMATCH"
    );
    assert_eq!(
        assert_clr_compatible(&HostClrTarget::Unknown, &c10)
            .expect_err("unknown host refused")
            .code(),
        "BRIDGE_CLR_MISMATCH"
    );
}

#[test]
fn supervisor_runs_isolated_job_verifies_receipt_and_rejects_locks_and_tampering() {
    let root = temp_dir("sup");
    let bin = root.join("bin");
    fs::create_dir_all(&bin).expect("bin dir");
    let accore = bin.join("accoreconsole.exe");
    let accore_rc = bin.join("accoreconsole.runtimeconfig.json");
    let dll = bin.join("Cadl.Autocad.Core.dll");
    let dll_rc = bin.join("Cadl.Autocad.Core.runtimeconfig.json");

    let rc10 = r#"{"runtimeOptions":{"tfm":"net10.0","framework":{"name":"Microsoft.NETCore.App","version":"10.0.12"}}}"#;
    fs::write(&accore, b"mock-exe").expect("exe");
    fs::write(&accore_rc, rc10).expect("exe rc");
    fs::write(&dll, b"mock-dll-v1").expect("dll");
    fs::write(&dll_rc, rc10).expect("dll rc");

    let qual = AccoreSupervisor::qualify_runtime(&accore, &dll).expect("qualify");
    assert!(qual.qualified);
    let sup = AccoreSupervisor::from_qualification(root.join("jobs"), qual).expect("supervisor");

    let src_dwg = root.join("part.dwg");
    fs::write(&src_dwg, b"DWG-PAYLOAD").expect("src dwg");

    // 1. Happy path produces verified claim + receipt + output hash.
    let (job_dir, receipt) = sup
        .run_job(
            &RunJobRequest {
                job_id: "job_001".to_owned(),
                source_drawing: src_dwg.clone(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "output_scene.json".to_owned(),
                timeout_secs: 15,
                steps: Vec::new(),
            },
            &MockWorker {
                tamper_output_sha: false,
                skip_claim: false,
            },
        )
        .expect("happy path succeeds");
    assert_eq!(receipt.status, ReceiptStatus::Done);
    assert!(job_dir.path().join("working_copy.dwg").is_file());
    assert!(job_dir.path().join("job.claimed.json").is_file());
    assert!(job_dir.path().join("receipt.done.json").is_file());
    assert!(job_dir.bootstrap_script_path().is_file());

    // 2. Tampered output SHA-256 must be rejected loudly.
    let err = sup
        .run_job(
            &RunJobRequest {
                job_id: "job_tamper".to_owned(),
                source_drawing: src_dwg.clone(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "output_scene.json".to_owned(),
                timeout_secs: 15,
                steps: Vec::new(),
            },
            &MockWorker {
                tamper_output_sha: true,
                skip_claim: false,
            },
        )
        .expect_err("tampered output hash rejected");
    assert_eq!(err.code(), "BRIDGE_HASH_MISMATCH");

    // 3. Receipt without claim must be refused.
    let err_unclaimed = sup
        .run_job(
            &RunJobRequest {
                job_id: "job_unclaimed".to_owned(),
                source_drawing: src_dwg.clone(),
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "output_scene.json".to_owned(),
                timeout_secs: 15,
                steps: Vec::new(),
            },
            &MockWorker {
                tamper_output_sha: false,
                skip_claim: true,
            },
        )
        .expect_err("unclaimed receipt refused");
    assert_eq!(err_unclaimed.code(), "BRIDGE_INVALID_TRANSITION");

    // 4. Sibling AutoCAD .dwl lock file must block headless execution.
    fs::write(root.join("part.dwl"), b"locked").expect("dwl");
    let err_locked = sup
        .run_job(
            &RunJobRequest {
                job_id: "job_locked".to_owned(),
                source_drawing: src_dwg,
                operation: HeadlessOperation::ExtractScene,
                output_file_name: "output_scene.json".to_owned(),
                timeout_secs: 15,
                steps: Vec::new(),
            },
            &MockWorker {
                tamper_output_sha: false,
                skip_claim: false,
            },
        )
        .expect_err("locked drawing refused");
    assert_eq!(err_locked.code(), "BRIDGE_DRAWING_LOCKED");

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn atomic_claim_vs_cancel_allows_exactly_one_winner() {
    let root = temp_dir("race");
    let job_dir = JobDirectory::create_fresh(&root, "race_01").expect("fresh job dir");
    let job = HeadlessJobDto {
        schema: cadl_bridge::BRIDGE_JOB_SCHEMA_ID.to_owned(),
        schema_version: cadl_bridge::BRIDGE_JOB_SCHEMA_VERSION.to_owned(),
        job_id: "race_01".to_owned(),
        operation: HeadlessOperation::ExtractScene,
        expected_host_clr: HostClrTarget::Net10Windows,
        worker_dll_path: "Cadl.Autocad.Core.dll".to_owned(),
        worker_dll_sha256: "b".repeat(64),
        working_copy_file: "working_copy.dwg".to_owned(),
        input_drawing_sha256: "c".repeat(64),
        output_file_name: "out.json".to_owned(),
        timeout_secs: 10,
        steps: Vec::new(),
    };
    job_dir.stage_job(&job).expect("stage");

    let barrier = Arc::new(Barrier::new(2));
    let d1 = job_dir.clone();
    let b1 = Arc::clone(&barrier);
    let t1 = thread::spawn(move || {
        b1.wait();
        d1.claim_job().is_ok()
    });
    let d2 = job_dir.clone();
    let b2 = Arc::clone(&barrier);
    let t2 = thread::spawn(move || {
        b2.wait();
        d2.cancel_unclaimed_job().is_ok()
    });

    let claim_won = t1.join().expect("claim thread");
    let cancel_won = t2.join().expect("cancel thread");
    assert_ne!(
        claim_won, cancel_won,
        "exactly one of claim or cancel must win (claim={claim_won}, cancel={cancel_won})"
    );
    let _ = fs::remove_dir_all(&root);
}

#[test]
fn live_session_reader_verifies_paired_hashes_and_tails_read_only() {
    let root = temp_dir("live");
    let dxf_bytes = b"0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n";
    let dxf_sha = sha256_hex(dxf_bytes);
    fs::write(root.join("drawing.dxf"), dxf_bytes).expect("dxf");

    let manifest = TraceSessionManifestDto {
        schema: TRACE_MANIFEST_SCHEMA_ID.to_owned(),
        schema_version: TRACE_MANIFEST_SCHEMA_VERSION.to_owned(),
        session_id: "live_01".to_owned(),
        autocad_release: "AutoCAD 2027 (R26.0)".to_owned(),
        host_clr: HostClrTarget::Net10Windows,
        drawing_name: "live.dwg".to_owned(),
        drawing_sha256: "d".repeat(64),
        units_insunits: Some(4),
        keyframe_interval: 25,
        events_file: "events.jsonl".to_owned(),
        paired_log_file: None,
        paired_log_sha256: None,
        paired_dxf_file: Some("drawing.dxf".to_owned()),
        paired_dxf_sha256: Some(dxf_sha),
        status: RecordingStatus::Recording,
    };
    fs::write(
        root.join(SESSION_MANIFEST_FILE),
        serde_json::to_string_pretty(&manifest).expect("ser manifest"),
    )
    .expect("write manifest");

    let ev0 = TraceEventEnvelopeDto {
        schema: TRACE_EVENT_SCHEMA_ID.to_owned(),
        schema_version: TRACE_EVENT_SCHEMA_VERSION.to_owned(),
        session_id: "live_01".to_owned(),
        seq: 0,
        command_id: None,
        nest_depth: 0,
        ucs: None,
        payload: TraceEventPayloadDto::SessionStart {
            manifest,
            initial_sysvars: BTreeMap::new(),
        },
    };
    append_event(&root.join("events.jsonl"), &ev0).expect("append ev0");

    let reader = LiveSessionReader;
    let loaded = reader.load_session(&root).expect("load live session");
    assert_eq!(loaded.events.len(), 1);
    assert!(loaded.paired_dxf_path.is_some());
    assert_eq!(
        loaded.replay_timeline().expect("replay").session_id,
        "live_01"
    );

    // Corrupt paired DXF must trigger hash mismatch.
    fs::write(root.join("drawing.dxf"), b"tampered").expect("tamper dxf");
    assert_eq!(
        reader
            .load_session(&root)
            .expect_err("tampered paired dxf rejected")
            .code(),
        "BRIDGE_HASH_MISMATCH"
    );

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn resolves_real_autocad_acdbmgd_runtimeconfig_fallback() {
    let root = temp_dir("rc_fallback");
    let exe = root.join("accoreconsole.exe");
    let acdb_rc = root.join("acdbmgd.runtimeconfig.json");
    let dll = root.join("Cadl.Autocad.Core.dll");
    let dll_rc = root.join("Cadl.Autocad.Core.runtimeconfig.json");
    let rc10 = r#"{"runtimeOptions":{"tfm":"net10.0","frameworks":[{"name":"Microsoft.NETCore.App","version":"10.0.0"}]}}"#;
    fs::write(&exe, b"exe").expect("exe");
    fs::write(&acdb_rc, rc10).expect("acdb rc");
    fs::write(&dll, b"dll").expect("dll");
    fs::write(&dll_rc, rc10).expect("dll rc");

    let qual = AccoreSupervisor::qualify_runtime(&exe, &dll).expect("qualify via acdbmgd");
    assert!(qual.qualified);
    assert_eq!(qual.host_clr, HostClrTarget::Net10Windows);
    let _ = fs::remove_dir_all(&root);
}
