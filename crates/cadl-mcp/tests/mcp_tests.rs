//! Comprehensive contract, safety, determinism, and transport tests for `cadl-mcp`.

use std::env;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use cadl_bridge::{
    BRIDGE_JOB_SCHEMA_ID, BRIDGE_JOB_SCHEMA_VERSION, BRIDGE_RECEIPT_SCHEMA_ID,
    BRIDGE_RECEIPT_SCHEMA_VERSION, BridgeError, HeadlessJobDto, HeadlessOperation, JobDirectory,
    JobExecutor, JobReceiptDto, ReceiptStatus,
};
use cadl_ingest::sha256_hex;
use cadl_knowledge::{
    EpistemicClassification, GeometricValidityDto, GeometricValidityStatus, KnowledgeBaseDto,
    MistakeCategory, MotifDto, ObservedFrequencyDto, OperationRole, PitfallCatalogEntryDto,
    PriorityScoreBreakdownDto, ProvenanceRefDto, SequenceOrigin, StepTemplateDto,
    TargetFeatureSignatureDto, WorkflowVariantDto, write_knowledge_base,
};
use cadl_mcp::{
    EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS, JsonRpcRequest, McpRuntimeConfig, McpService,
    SUPPORTED_HEADLESS_COMMANDS, serve_reader_writer, validate_execution_steps,
};
use cadl_trace::{
    HostClrTarget, RecordingStatus, TRACE_EVENT_SCHEMA_ID, TRACE_EVENT_SCHEMA_VERSION,
};
use serde_json::{Value, json};

enum MockBehavior {
    CompleteJob,
    Timeout,
}

struct MockExecutor {
    behavior: MockBehavior,
    calls: AtomicUsize,
}

impl MockExecutor {
    fn new(behavior: MockBehavior) -> Arc<Self> {
        Arc::new(Self {
            behavior,
            calls: AtomicUsize::new(0),
        })
    }
}

impl JobExecutor for MockExecutor {
    fn execute(
        &self,
        job_dir: &JobDirectory,
        job: &HeadlessJobDto,
        _timeout: Duration,
    ) -> Result<(), BridgeError> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        match self.behavior {
            MockBehavior::Timeout => Err(BridgeError::Timeout {
                job_id: job.job_id.clone(),
                timeout_secs: job.timeout_secs,
            }),
            MockBehavior::CompleteJob => {
                let claimed = job_dir.claim_job()?;
                let out_path = job_dir.path().join(&claimed.output_file_name);
                let out_bytes = b"0\nEOF\n";
                fs::write(&out_path, out_bytes).expect("write mock output");
                let delta_path = job_dir.path().join("step_deltas.jsonl");
                fs::write(
                    &delta_path,
                    "{\"schema\":\"cadl.bridge.step_delta\",\"step_id\":\"step-001\",\"status\":\"ok\"}\n",
                )
                .expect("write deltas");
                job_dir.write_receipt(&JobReceiptDto {
                    schema: BRIDGE_RECEIPT_SCHEMA_ID.to_owned(),
                    schema_version: BRIDGE_RECEIPT_SCHEMA_VERSION.to_owned(),
                    job_id: claimed.job_id,
                    status: ReceiptStatus::Done,
                    host_clr: HostClrTarget::Net10Windows,
                    autocad_version: "26.0".to_owned(),
                    worker_dll_sha256: claimed.worker_dll_sha256,
                    input_drawing_sha256: claimed.input_drawing_sha256,
                    dbmod: 1,
                    output_file_name: Some(claimed.output_file_name),
                    output_sha256: Some(sha256_hex(out_bytes)),
                    step_deltas_file: Some("step_deltas.jsonl".to_owned()),
                    diagnostics: vec!["mock executed".to_owned()],
                    error: None,
                })?;
                Ok(())
            }
        }
    }
}

fn setup_fake_runtime(dir: &Path) -> (PathBuf, PathBuf) {
    let accore = dir.join("accoreconsole.exe");
    let accore_rc = dir.join("acdbmgd.runtimeconfig.json");
    let dll = dir.join("Cadl.Autocad.Core.dll");
    let dll_rc = dir.join("Cadl.Autocad.Core.runtimeconfig.json");
    let rc_json = r#"{"runtimeOptions":{"tfm":"net10.0","frameworks":[{"name":"Microsoft.NETCore.App","version":"10.0.0"}]}}"#;
    fs::write(&accore, b"fake_accore").expect("write fake accore");
    fs::write(&accore_rc, rc_json).expect("write accore rc");
    fs::write(&dll, b"fake_dll").expect("write fake dll");
    fs::write(&dll_rc, rc_json).expect("write dll rc");
    (accore, dll)
}

fn sample_kb_file(path: &Path) {
    let mut kb = KnowledgeBaseDto::empty();
    let prov = ProvenanceRefDto {
        session_id: "sess_mcp_01".to_owned(),
        exercise_id: "t1_01_demo".to_owned(),
        tier: Some("T1".to_owned()),
        source_file_name: "events.jsonl".to_owned(),
        trace_sha256: "a".repeat(64),
        drawing_sha256: None,
        seq_start: 0,
        seq_end: 2,
        command_ids: vec![1],
        handles: vec!["10".to_owned()],
        epistemic: EpistemicClassification::ObservedTrace,
        sequence_origin: SequenceOrigin::RecordedHumanTrace,
    };
    kb.source_exercise_ids.push("t1_01_demo".to_owned());
    kb.source_trace_digests
        .insert("t1_01_demo".to_owned(), "a".repeat(64));
    kb.pitfalls.insert(
        "p_fillet".to_owned(),
        PitfallCatalogEntryDto {
            pitfall_id: "p_fillet".to_owned(),
            category: MistakeCategory::ImmediateCancelRetry,
            title: "Set FILLETRAD first".to_owned(),
            trigger_signature: "FILLET".to_owned(),
            drafting_mistake: "Ran FILLET at default radius 0.".to_owned(),
            consequence: "Sharp corner unchanged.".to_owned(),
            recovery_operations: vec!["FILLET(R)".to_owned()],
            preventive_guidance: "Set radius before picking edges.".to_owned(),
            observed_support_count: 1,
            epistemic: EpistemicClassification::ObservedTrace,
            sequence_origin: SequenceOrigin::RecordedHumanTrace,
            provenance: vec![prov.clone()],
        },
    );
    kb.motifs.insert(
        "m_plate".to_owned(),
        MotifDto {
            motif_id: "m_plate".to_owned(),
            title: "Demo Plate".to_owned(),
            target_signature: TargetFeatureSignatureDto {
                entity_counts: std::collections::BTreeMap::from([("LWPOLYLINE".to_owned(), 1)]),
                relation_counts: std::collections::BTreeMap::new(),
                aspect_ratio_bucket: "wide".to_owned(),
                symmetry_order: 2,
                uses_rotated_ucs: false,
                has_fillet: true,
                has_chamfer: false,
                has_trim: false,
                has_offset: false,
                has_array: false,
                has_hatch: false,
                has_dimension: false,
                is_closed_profile: true,
            },
            workflows: vec![WorkflowVariantDto {
                variant_id: "v_1".to_owned(),
                label: "RECTANG -> FILLET".to_owned(),
                step_templates: vec![StepTemplateDto {
                    step_order: 0,
                    role: OperationRole::CreatePrimitive,
                    canonical_command: "RECTANG".to_owned(),
                    parameter_slots: vec!["corner0".to_owned(), "corner1".to_owned()],
                    bindings: Vec::new(),
                }],
                context_guards: Vec::new(),
                validity: GeometricValidityDto {
                    status: GeometricValidityStatus::GeometricallyValid,
                    evidence_basis: "live_trace_keyframe_verified".to_owned(),
                    notes: Vec::new(),
                },
                observed_frequency: ObservedFrequencyDto {
                    support_count: 1,
                    total_matching_exercises: 1,
                    session_ids: std::collections::BTreeSet::from(["sess_mcp_01".to_owned()]),
                },
                priority_breakdown: PriorityScoreBreakdownDto::compute(1000, 950, 0),
                epistemic: EpistemicClassification::Inferred,
                sequence_origin: SequenceOrigin::InferredGeneralization,
                provenance: vec![prov.clone()],
            }],
            linked_pitfall_ids: vec!["p_fillet".to_owned()],
            epistemic: EpistemicClassification::Inferred,
            provenance: vec![prov],
        },
    );
    write_knowledge_base(path, &kb).expect("write kb");
}

fn parse_tool_json(res: &cadl_mcp::ToolCallResult) -> Value {
    serde_json::from_str(&res.content[0].text).expect("valid json payload")
}

#[test]
fn stdio_protocol_lists_all_tools_and_rejects_malformed_requests() {
    let mock = MockExecutor::new(MockBehavior::CompleteJob);
    let svc = McpService::new(McpRuntimeConfig::default(), mock);

    let input = concat!(
        "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"initialize\",\"params\":{\"protocolVersion\":\"2025-03-26\"}}\n",
        "{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":2,\"method\":\"ping\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/list\"}\n",
        "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"no_such_method\"}\n",
        "{not valid json\n"
    );
    let mut output = Vec::new();
    serve_reader_writer(&svc, Cursor::new(input), &mut output).expect("serve stdio");

    let lines: Vec<Value> = String::from_utf8(output)
        .expect("utf8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid resp json"))
        .collect();
    // Notification yields no response -> 5 responses total.
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["result"]["protocolVersion"], "2025-03-26");
    assert_eq!(lines[1]["id"], 2);
    let tools = lines[2]["result"]["tools"].as_array().expect("tools array");
    assert_eq!(tools.len(), 15);
    assert_eq!(lines[3]["error"]["code"], -32601);
    assert_eq!(lines[4]["error"]["code"], -32700);

    // All 29 PlanStepExecutor commands are now supported; none stay explicitly unsupported.
    assert!(EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS.is_empty());
    for cmd in [
        "ARRAY",
        "ARRAYPATH",
        "MINSERT",
        "DIMALIGNED",
        "DIMRADIUS",
        "OFFSET",
        "TRIM",
        "EXTEND",
        "MIRROR",
        "MOVE",
        "COPY",
        "ROTATE",
        "ERASE",
        "ARRAYRECT",
        "CHAMFER",
        "INSERT",
        "TEXT",
        "MTEXT",
    ] {
        assert!(SUPPORTED_HEADLESS_COMMANDS.contains(&cmd));
        assert!(!EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS.contains(&cmd));
    }

    // DIMRADIUS requires center + chord_point and rejects non-positive leader_length.
    let bad_rad = vec![cadl_bridge::PlanCommandStepDto {
        step_id: "step-001".to_owned(),
        global_command: "_DIMRADIUS".to_owned(),
        inputs: vec!["layer=DIMS".to_owned(), "center=40,25".to_owned()],
    }];
    assert_eq!(
        validate_execution_steps(&bad_rad)
            .expect_err("DIMRADIUS missing chord_point must fail")
            .0,
        "INVALID_STEP_INPUT"
    );
    let ok_dims = vec![
        cadl_bridge::PlanCommandStepDto {
            step_id: "step-001".to_owned(),
            global_command: "_DIMALIGNED".to_owned(),
            inputs: vec![
                "layer=DIMS".to_owned(),
                "p1=100,0".to_owned(),
                "p2=160,50".to_owned(),
            ],
        },
        cadl_bridge::PlanCommandStepDto {
            step_id: "step-002".to_owned(),
            global_command: "_DIMRADIUS".to_owned(),
            inputs: vec![
                "layer=DIMS".to_owned(),
                "center=40,25".to_owned(),
                "chord_point=48,31".to_owned(),
                "leader_length=5".to_owned(),
            ],
        },
    ];
    assert!(validate_execution_steps(&ok_dims).is_ok());

    // Notifications produce None directly on service.
    let notif = JsonRpcRequest {
        jsonrpc: "2.0".to_owned(),
        id: None,
        method: "notifications/initialized".to_owned(),
        params: None,
    };
    assert!(svc.handle_jsonrpc(&notif).is_none());
}

#[test]
fn read_only_inspection_planning_and_teaching_tools_preserve_sources_and_determinism() {
    let dir = env::temp_dir().join(format!("cadl_mcp_ro_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create dir");

    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let s01_dxf = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    let s01_log = root.join("tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log");
    let dxf_sha_before = sha256_hex(&fs::read(&s01_dxf).expect("read s01 dxf"));
    let log_sha_before = sha256_hex(&fs::read(&s01_log).expect("read s01 log"));

    let kb_path = dir.join("kb.json");
    sample_kb_file(&kb_path);
    let trace_path = dir.join("events.jsonl");
    let ev0 = json!({
        "schema": TRACE_EVENT_SCHEMA_ID,
        "schema_version": TRACE_EVENT_SCHEMA_VERSION,
        "session_id": "mcp_trace_01",
        "seq": 0,
        "nest_depth": 0,
        "payload": { "event_kind": "stage_marker", "label": "start" }
    });
    let ev1 = json!({
        "schema": TRACE_EVENT_SCHEMA_ID,
        "schema_version": TRACE_EVENT_SCHEMA_VERSION,
        "session_id": "mcp_trace_01",
        "seq": 1,
        "nest_depth": 0,
        "payload": { "event_kind": "session_end", "final_command_count": 0, "status": RecordingStatus::Completed }
    });
    fs::write(&trace_path, format!("{ev0}\n{ev1}\n")).expect("write trace");

    let svc = McpService::new(
        McpRuntimeConfig::default(),
        MockExecutor::new(MockBehavior::CompleteJob),
    );

    // 1. Inspection tools.
    let insp = svc.call_tool(
        "cadl_inspect_drawing",
        json!({ "dxf_path": s01_dxf, "include_all": true }),
    );
    assert!(!insp.is_error);
    assert_eq!(parse_tool_json(&insp)["schema"], "cadl.analysis.bundle");

    let kb_res = svc.call_tool(
        "cadl_inspect_knowledge",
        json!({ "kb_path": kb_path, "motif_id": "m_plate" }),
    );
    assert!(!kb_res.is_error);
    assert_eq!(parse_tool_json(&kb_res)["motif"]["motif_id"], "m_plate");

    let missing_motif = svc.call_tool(
        "cadl_inspect_knowledge",
        json!({ "kb_path": kb_path, "motif_id": "missing" }),
    );
    assert!(missing_motif.is_error);
    assert_eq!(
        parse_tool_json(&missing_motif)["error"]["code"],
        "MOTIF_NOT_FOUND"
    );

    let pitfall_res = svc.call_tool(
        "cadl_inspect_knowledge",
        json!({ "kb_path": kb_path, "pitfall_id": "p_fillet" }),
    );
    assert!(!pitfall_res.is_error);
    assert_eq!(
        parse_tool_json(&pitfall_res)["pitfall"]["pitfall_id"],
        "p_fillet"
    );

    let kb_dags = svc.call_tool(
        "cadl_inspect_knowledge",
        json!({ "kb_path": kb_path, "include_dags": true }),
    );
    assert!(!kb_dags.is_error);
    assert!(parse_tool_json(&kb_dags).get("dags").is_some());

    let tr_res = svc.call_tool(
        "cadl_inspect_trace",
        json!({ "trace_path": trace_path, "at_seq": 0 }),
    );
    assert!(!tr_res.is_error);
    assert_eq!(parse_tool_json(&tr_res)["event_count"], 1);

    let caps = svc.call_tool("cadl_execution_capabilities", json!({}));
    assert!(!caps.is_error);
    assert_eq!(parse_tool_json(&caps)["arbitrary_command_execution"], false);

    // 2. Planning tools (byte-identical determinism + alternatives + step explanation).
    let p1 = svc.call_tool(
        "cadl_plan_construction",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path }),
    );
    let p2 = svc.call_tool(
        "cadl_plan_construction",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path }),
    );
    assert!(!p1.is_error);
    assert_eq!(p1.content[0].text, p2.content[0].text);
    assert_eq!(parse_tool_json(&p1)["plans"][0]["is_historical"], false);

    let alts = svc.call_tool(
        "cadl_list_plan_alternatives",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path }),
    );
    assert!(!alts.is_error);
    assert_eq!(
        parse_tool_json(&alts)["multiple_valid_plans_available"],
        true
    );

    let step = svc.call_tool(
        "cadl_explain_plan_step",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path, "op_index": 0 }),
    );
    assert!(!step.is_error);
    assert_eq!(parse_tool_json(&step)["is_historical"], false);

    // 3. Teaching tools (synthetic walkthrough + legacy LOG + DXF).
    let walk = svc.call_tool(
        "cadl_generate_walkthrough",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path, "include_lesson_ir": true }),
    );
    assert!(!walk.is_error);
    let w_json = parse_tool_json(&walk);
    assert_eq!(w_json["is_historical"], false);
    assert!(
        w_json["markdown"]
            .as_str()
            .expect("md")
            .contains("**Why This Step:**")
    );

    let log_res = svc.call_tool(
        "cadl_reconstruct_log_lesson",
        json!({ "log_path": s01_log, "dxf_path": s01_dxf }),
    );
    assert!(!log_res.is_error);
    assert_eq!(parse_tool_json(&log_res)["schema_version"], "1.2.0");

    let bad_plan_walk = svc.call_tool(
        "cadl_generate_walkthrough",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path, "plan_id": "no_such_plan" }),
    );
    assert!(bad_plan_walk.is_error);
    assert_eq!(
        parse_tool_json(&bad_plan_walk)["error"]["code"],
        "PLAN_NOT_FOUND"
    );

    let bad_max_0 = svc.call_tool(
        "cadl_plan_construction",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path, "max_plans": 0 }),
    );
    assert!(bad_max_0.is_error);
    assert_eq!(
        parse_tool_json(&bad_max_0)["error"]["code"],
        "INVALID_ARGUMENTS"
    );
    let bad_max_21 = svc.call_tool(
        "cadl_plan_construction",
        json!({ "dxf_path": s01_dxf, "kb_path": kb_path, "max_plans": 21 }),
    );
    assert!(bad_max_21.is_error);
    assert_eq!(
        parse_tool_json(&bad_max_21)["error"]["code"],
        "INVALID_ARGUMENTS"
    );

    // 4. Error handling: missing files, mutually exclusive args, unknown tool.
    assert!(
        svc.call_tool(
            "cadl_inspect_drawing",
            json!({ "dxf_path": "C:/nope/x.dxf" })
        )
        .is_error
    );
    assert!(
        svc.call_tool(
            "cadl_inspect_drawing",
            json!({ "dxf_path": s01_dxf, "scene_path": "a.json" })
        )
        .is_error
    );
    assert!(svc.call_tool("cadl_unknown", json!({})).is_error);

    // Source files strictly untouched!
    assert_eq!(
        dxf_sha_before,
        sha256_hex(&fs::read(&s01_dxf).expect("re-read s01 dxf"))
    );
    assert_eq!(
        log_sha_before,
        sha256_hex(&fs::read(&s01_log).expect("re-read s01 log"))
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn execution_tools_enforce_intent_allowlist_idempotency_cancel_timeout_and_epistemic_preservation()
{
    let dir = env::temp_dir().join(format!("cadl_mcp_exec_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create dir");
    let ws = dir.join("jobs");
    fs::create_dir_all(&ws).expect("create jobs dir");
    let (accore, dll) = setup_fake_runtime(&dir);
    let src_dxf = ws.join("source.dxf");
    fs::write(&src_dxf, b"0\nEOF\n").expect("write source dxf");
    let src_sha = sha256_hex(b"0\nEOF\n");

    let mock = MockExecutor::new(MockBehavior::CompleteJob);
    let svc = McpService::new(
        McpRuntimeConfig {
            default_workspace_root: Some(ws.clone()),
            default_accore_path: Some(accore),
            default_worker_dll_path: Some(dll),
            execution_disabled: false,
        },
        mock.clone(),
    );

    let valid_steps = json!([
        { "step_id": "step-001", "global_command": "_RECTANG", "inputs": ["layer=0", "corner0=0,0", "corner1=100,60"] },
        { "step_id": "step-002", "global_command": "_FILLET", "inputs": ["target=step-001", "radius=5"] }
    ]);

    // 1. Refuse missing explicit user intent.
    let no_intent = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": false,
            "job_id": "j_no_intent",
            "source_drawing": src_dxf,
            "plan_steps": valid_steps
        }),
    );
    assert!(no_intent.is_error);
    assert_eq!(
        parse_tool_json(&no_intent)["error"]["code"],
        "USER_INTENT_REQUIRED"
    );

    // 2. Refuse arbitrary/unsupported commands and raw non-kv tokens.
    let bad_cmd = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_cmd",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_UNKNOWNCMD", "inputs": ["x=1"] }]
        }),
    );
    assert!(bad_cmd.is_error);
    assert_eq!(
        parse_tool_json(&bad_cmd)["error"]["code"],
        "UNSUPPORTED_HEADLESS_COMMAND"
    );
    let bad_array_mode = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_arr",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_ARRAY", "inputs": ["mode=bogus"] }]
        }),
    );
    assert!(bad_array_mode.is_error);
    assert_eq!(
        parse_tool_json(&bad_array_mode)["error"]["code"],
        "INVALID_STEP_INPUT"
    );
    let bad_minsert = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_minsert",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_MINSERT", "inputs": ["block=A", "position=0,0", "rows=1", "cols=1", "row_spacing=10", "col_spacing=10"] }]
        }),
    );
    assert!(bad_minsert.is_error);
    assert_eq!(
        parse_tool_json(&bad_minsert)["error"]["code"],
        "INVALID_STEP_INPUT"
    );
    let bad_offset = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_off",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_OFFSET", "inputs": ["source=step-999", "distance=5"] }]
        }),
    );
    assert!(bad_offset.is_error);
    assert_eq!(
        parse_tool_json(&bad_offset)["error"]["code"],
        "INVALID_STEP_DEPENDENCY"
    );
    let bad_trim = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_trim",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_TRIM", "inputs": ["target=step-000", "boundary=step-002", "keep_point=1,1"] }]
        }),
    );
    assert!(bad_trim.is_error);
    assert_eq!(
        parse_tool_json(&bad_trim)["error"]["code"],
        "INVALID_STEP_DEPENDENCY"
    );

    let raw_tok = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_raw",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_LINE", "inputs": ["(command \"QUIT\")"] }]
        }),
    );
    assert!(raw_tok.is_error);
    assert_eq!(
        parse_tool_json(&raw_tok)["error"]["code"],
        "INVALID_STEP_INPUT"
    );

    // 3. Refuse forward HATCH dependency and negative FILLET radius.
    let fwd_hatch = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_hatch",
            "source_drawing": src_dxf,
            "plan_steps": [{ "step_id": "step-001", "global_command": "_HATCH", "inputs": ["boundary=step-002"] }]
        }),
    );
    assert!(fwd_hatch.is_error);
    assert_eq!(
        parse_tool_json(&fwd_hatch)["error"]["code"],
        "INVALID_STEP_DEPENDENCY"
    );

    // 4. Refuse overriding server-configured accore_path, worker_dll_path, or workspace_root.
    let override_err = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_ovr",
            "source_drawing": src_dxf,
            "accore_path": "C:\\Windows\\System32\\cmd.exe",
            "plan_steps": valid_steps
        }),
    );
    assert!(override_err.is_error);
    assert_eq!(
        parse_tool_json(&override_err)["error"]["code"],
        "EXECUTION_PATH_OVERRIDE_FORBIDDEN"
    );
    let dll_ovr = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_dll_ovr",
            "source_drawing": src_dxf,
            "worker_dll_path": "C:\\Windows\\System32\\evil.dll",
            "plan_steps": valid_steps
        }),
    );
    assert!(dll_ovr.is_error);
    assert_eq!(
        parse_tool_json(&dll_ovr)["error"]["code"],
        "EXECUTION_PATH_OVERRIDE_FORBIDDEN"
    );
    let ws_ovr = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_ws_ovr",
            "source_drawing": src_dxf,
            "workspace_root": dir.join("other_jobs"),
            "plan_steps": valid_steps
        }),
    );
    assert!(ws_ovr.is_error);
    assert_eq!(
        parse_tool_json(&ws_ovr)["error"]["code"],
        "EXECUTION_PATH_OVERRIDE_FORBIDDEN"
    );
    let neg_rad = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_neg_rad",
            "source_drawing": src_dxf,
            "plan_steps": [
                { "step_id": "step-001", "global_command": "_RECTANG", "inputs": ["corner0=0,0", "corner1=100,60"] },
                { "step_id": "step-002", "global_command": "_FILLET", "inputs": ["target=step-001", "radius=-5"] }
            ]
        }),
    );
    assert!(neg_rad.is_error);
    assert_eq!(
        parse_tool_json(&neg_rad)["error"]["code"],
        "INVALID_STEP_INPUT"
    );
    let bad_timeout = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_bad_to",
            "source_drawing": src_dxf,
            "timeout_secs": 0,
            "plan_steps": valid_steps
        }),
    );
    assert!(bad_timeout.is_error);
    assert_eq!(
        parse_tool_json(&bad_timeout)["error"]["code"],
        "INVALID_TIMEOUT"
    );
    let cancel_no_intent = svc.call_tool(
        "cadl_cancel_job",
        json!({ "explicit_user_intent": false, "job_id": "j_any" }),
    );
    assert!(cancel_no_intent.is_error);
    assert_eq!(
        parse_tool_json(&cancel_no_intent)["error"]["code"],
        "USER_INTENT_REQUIRED"
    );
    let ro_svc = McpService::new(
        McpRuntimeConfig {
            execution_disabled: true,
            ..McpRuntimeConfig::default()
        },
        mock.clone(),
    );
    let exec_off = ro_svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_exec_off",
            "source_drawing": src_dxf,
            "plan_steps": valid_steps
        }),
    );
    assert!(exec_off.is_error);
    assert_eq!(
        parse_tool_json(&exec_off)["error"]["code"],
        "EXECUTION_DISABLED"
    );
    let cancel_off = ro_svc.call_tool(
        "cadl_cancel_job",
        json!({ "explicit_user_intent": true, "job_id": "j_exec_off", "workspace_root": ws }),
    );
    assert!(cancel_off.is_error);
    assert_eq!(
        parse_tool_json(&cancel_off)["error"]["code"],
        "EXECUTION_DISABLED"
    );
    let extra_step_field = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_extra_field",
            "source_drawing": src_dxf,
            "plan_steps": [{
                "step_id": "step-001",
                "global_command": "_LINE",
                "inputs": ["start=0,0", "end=10,0"],
                "raw_script": "_.QUIT"
            }]
        }),
    );
    assert!(extra_step_field.is_error);
    assert_eq!(
        parse_tool_json(&extra_step_field)["error"]["code"],
        "INVALID_ARGUMENTS"
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 0);

    // 5. Happy-path execution via bridge preserves epistemic status (never upgrades fallback!).
    let ok = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_ok_01",
            "source_drawing": src_dxf,
            "plan_epistemic": "unverified_synthetic_fallback",
            "plan_steps": valid_steps
        }),
    );
    assert!(!ok.is_error);
    let ok_json = parse_tool_json(&ok);
    assert_eq!(ok_json["receipt"]["status"], "done");
    assert_eq!(
        ok_json["plan_epistemic_preserved"],
        "unverified_synthetic_fallback"
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);
    assert_eq!(
        src_sha,
        sha256_hex(&fs::read(&src_dxf).expect("source unchanged"))
    );

    // 6. Duplicate job_id refused cleanly (executor NOT invoked again!), plus authorization is NOT reused.
    let dup = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_ok_01",
            "source_drawing": src_dxf,
            "plan_steps": valid_steps
        }),
    );
    assert!(dup.is_error);
    assert_eq!(parse_tool_json(&dup)["error"]["code"], "DUPLICATE_JOB_ID");
    let no_reuse = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": false,
            "job_id": "j_no_reuse",
            "source_drawing": src_dxf,
            "plan_steps": valid_steps
        }),
    );
    assert!(no_reuse.is_error);
    assert_eq!(
        parse_tool_json(&no_reuse)["error"]["code"],
        "USER_INTENT_REQUIRED"
    );
    let cancel_no_reuse = svc.call_tool(
        "cadl_cancel_job",
        json!({ "explicit_user_intent": false, "job_id": "j_ok_01" }),
    );
    assert!(cancel_no_reuse.is_error);
    assert_eq!(
        parse_tool_json(&cancel_no_reuse)["error"]["code"],
        "USER_INTENT_REQUIRED"
    );
    assert_eq!(mock.calls.load(Ordering::SeqCst), 1);

    // 7. Job status read-only check & cancelling already-claimed job refused.
    let st = svc.call_tool("cadl_get_job_status", json!({ "job_id": "j_ok_01" }));
    assert!(!st.is_error);
    assert_eq!(parse_tool_json(&st)["state"], "done");
    let st_missing = svc.call_tool("cadl_get_job_status", json!({ "job_id": "j_missing" }));
    assert_eq!(parse_tool_json(&st_missing)["state"], "not_found");

    let cancel_claimed = svc.call_tool(
        "cadl_cancel_job",
        json!({ "explicit_user_intent": true, "job_id": "j_ok_01" }),
    );
    assert!(cancel_claimed.is_error);
    assert_eq!(
        parse_tool_json(&cancel_claimed)["error"]["code"],
        "BRIDGE_ALREADY_CLAIMED"
    );

    // 8. Cancellation isolation: cancelling j_staged leaves sibling j_sibling untouched in 'ready' state.
    for jid in ["j_staged", "j_sibling"] {
        let staged = JobDirectory::create_fresh(&ws, jid).expect("staged");
        let s_sha = staged
            .copy_disposable_input(&src_dxf, "working_copy.dxf")
            .expect("copy");
        staged
            .stage_job(&HeadlessJobDto {
                schema: BRIDGE_JOB_SCHEMA_ID.to_owned(),
                schema_version: BRIDGE_JOB_SCHEMA_VERSION.to_owned(),
                job_id: jid.to_owned(),
                operation: HeadlessOperation::ExecutePlanSteps,
                expected_host_clr: HostClrTarget::Net10Windows,
                worker_dll_path: dir.join("Cadl.Autocad.Core.dll").display().to_string(),
                worker_dll_sha256: sha256_hex(b"fake_dll"),
                working_copy_file: "working_copy.dxf".to_owned(),
                input_drawing_sha256: s_sha,
                output_file_name: "executed.dxf".to_owned(),
                timeout_secs: 60,
                steps: Vec::new(),
            })
            .expect("stage");
    }
    let cancel_ok = svc.call_tool(
        "cadl_cancel_job",
        json!({ "explicit_user_intent": true, "job_id": "j_staged" }),
    );
    assert!(!cancel_ok.is_error);
    assert_eq!(parse_tool_json(&cancel_ok)["state"], "cancelled");
    let sib_status = svc.call_tool("cadl_get_job_status", json!({ "job_id": "j_sibling" }));
    assert!(!sib_status.is_error);
    assert_eq!(parse_tool_json(&sib_status)["state"], "ready");
    let dup_cancelled = svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_staged",
            "source_drawing": src_dxf,
            "plan_steps": valid_steps
        }),
    );
    assert!(dup_cancelled.is_error);
    assert_eq!(
        parse_tool_json(&dup_cancelled)["error"]["code"],
        "DUPLICATE_JOB_ID"
    );

    // 9. Timeout propagates structured BRIDGE_TIMEOUT.
    let t_mock = MockExecutor::new(MockBehavior::Timeout);
    let t_svc = McpService::new(
        McpRuntimeConfig {
            default_workspace_root: Some(ws),
            default_accore_path: Some(dir.join("accoreconsole.exe")),
            default_worker_dll_path: Some(dir.join("Cadl.Autocad.Core.dll")),
            execution_disabled: false,
        },
        t_mock,
    );
    let t_res = t_svc.call_tool(
        "cadl_submit_execution_job",
        json!({
            "explicit_user_intent": true,
            "job_id": "j_timeout",
            "source_drawing": src_dxf,
            "timeout_secs": 1,
            "plan_steps": valid_steps
        }),
    );
    assert!(t_res.is_error);
    assert_eq!(parse_tool_json(&t_res)["error"]["code"], "BRIDGE_TIMEOUT");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn default_config_disables_execution_and_blocks_capability_probing_and_workspace_escapes() {
    let default_cfg = McpRuntimeConfig::default();
    assert!(default_cfg.execution_disabled);

    let dir = env::temp_dir().join(format!("cadl_mcp_sec_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ws = dir.join("ws");
    let outside = dir.join("outside");
    fs::create_dir_all(&ws).expect("create ws");
    fs::create_dir_all(&outside).expect("create outside");
    let (accore, dll) = setup_fake_runtime(&outside);
    let outside_dxf = outside.join("secret.dxf");
    fs::write(&outside_dxf, b"0\nEOF\n").expect("write outside dxf");

    // 1. execution_disabled: true refuses caller-supplied probing in cadl_execution_capabilities.
    let disabled_svc = McpService::new(
        McpRuntimeConfig::default(),
        MockExecutor::new(MockBehavior::CompleteJob),
    );
    let probe_disabled = disabled_svc.call_tool(
        "cadl_execution_capabilities",
        json!({ "accore_path": accore, "worker_dll_path": dll }),
    );
    assert!(probe_disabled.is_error);
    assert_eq!(
        parse_tool_json(&probe_disabled)["error"]["code"],
        "EXECUTION_DISABLED"
    );

    // 2. Pinned runtime paths forbid probing alternate caller-supplied paths even when enabled.
    let pinned_svc = McpService::new(
        McpRuntimeConfig {
            default_workspace_root: Some(ws.clone()),
            default_accore_path: Some(accore.clone()),
            default_worker_dll_path: Some(dll.clone()),
            execution_disabled: false,
        },
        MockExecutor::new(MockBehavior::CompleteJob),
    );
    let probe_override = pinned_svc.call_tool(
        "cadl_execution_capabilities",
        json!({ "accore_path": "C:\\other\\accoreconsole.exe" }),
    );
    assert!(probe_override.is_error);
    assert_eq!(
        parse_tool_json(&probe_override)["error"]["code"],
        "EXECUTION_PATH_OVERRIDE_FORBIDDEN"
    );

    // 3. Workspace confinement rejects traversal, absolute outside paths, UNC paths, and NUL.
    for bad_path in [
        "../outside/secret.dxf".to_owned(),
        outside_dxf.display().to_string(),
        r"\\server\share\evil.dxf".to_owned(),
        "valid\0.dxf".to_owned(),
    ] {
        let res = pinned_svc.call_tool("cadl_inspect_drawing", json!({ "dxf_path": bad_path }));
        assert!(res.is_error, "expected error for path {bad_path:?}");
    }

    // 4. Symlink escape inside workspace_root is rejected when the OS allows creating symlinks.
    let link_path = ws.join("escape.dxf");
    #[cfg(unix)]
    let link_created = std::os::unix::fs::symlink(&outside_dxf, &link_path).is_ok();
    #[cfg(windows)]
    let link_created = std::os::windows::fs::symlink_file(&outside_dxf, &link_path).is_ok();
    if link_created {
        let sym_res =
            pinned_svc.call_tool("cadl_inspect_drawing", json!({ "dxf_path": link_path }));
        assert!(sym_res.is_error);
        assert_eq!(
            parse_tool_json(&sym_res)["error"]["code"],
            "PATH_OUTSIDE_WORKSPACE"
        );
    }

    // 5. Oversized stdio line yields a JSON-RPC error frame without aborting subsequent requests.
    let mut input = vec![b'x'; cadl_mcp::transport::MAX_LINE_BYTES + 16];
    input.push(b'\n');
    input.extend_from_slice(b"{\"jsonrpc\":\"2.0\",\"id\":7,\"method\":\"ping\"}\n");
    let mut output = Vec::new();
    serve_reader_writer(&disabled_svc, Cursor::new(input), &mut output).expect("serve oversized");
    let lines: Vec<Value> = String::from_utf8(output)
        .expect("utf8")
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid resp json"))
        .collect();
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[0]["error"]["code"], -32600);
    assert_eq!(lines[1]["id"], 7);

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mcp_extract_scene_and_convert_dwg_enforce_gates_and_delegate_to_bridge() {
    let dir = env::temp_dir().join(format!("cadl_mcp_dwg_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let ws = dir.join("ws");
    fs::create_dir_all(&ws).expect("create ws");
    let (accore, dll) = setup_fake_runtime(&dir);
    let src_dxf = ws.join("plate.dxf");
    let s01_dxf = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf");
    fs::copy(s01_dxf, &src_dxf).expect("copy s01");

    let disabled_svc = McpService::new(
        McpRuntimeConfig::default(),
        MockExecutor::new(MockBehavior::CompleteJob),
    );
    let ex_disabled = disabled_svc.call_tool(
        "cadl_extract_scene",
        json!({ "job_id": "ex_dis", "source_drawing": src_dxf }),
    );
    assert!(ex_disabled.is_error);
    assert_eq!(
        parse_tool_json(&ex_disabled)["error"]["code"],
        "EXECUTION_DISABLED"
    );

    let svc = McpService::new(
        McpRuntimeConfig {
            default_workspace_root: Some(ws.clone()),
            default_accore_path: Some(accore),
            default_worker_dll_path: Some(dll),
            execution_disabled: false,
        },
        MockExecutor::new(MockBehavior::CompleteJob),
    );
    let ex_ok = svc.call_tool(
        "cadl_extract_scene",
        json!({ "job_id": "ex_ok", "source_drawing": src_dxf }),
    );
    assert!(!ex_ok.is_error, "{ex_ok:?}");
    let ex_body = parse_tool_json(&ex_ok);
    assert_eq!(ex_body["ok"], true);
    assert_eq!(ex_body["receipt"]["output_file_name"], "output_scene.json");

    let cv_no_intent = svc.call_tool(
        "cadl_convert_dwg_to_dxf",
        json!({ "explicit_user_intent": false, "job_id": "cv_no", "source_drawing": src_dxf }),
    );
    assert!(cv_no_intent.is_error);
    assert_eq!(
        parse_tool_json(&cv_no_intent)["error"]["code"],
        "USER_INTENT_REQUIRED"
    );

    let cv_ok = svc.call_tool(
        "cadl_convert_dwg_to_dxf",
        json!({ "explicit_user_intent": true, "job_id": "cv_ok", "source_drawing": src_dxf }),
    );
    assert!(!cv_ok.is_error, "{cv_ok:?}");
    let cv_body = parse_tool_json(&cv_ok);
    assert_eq!(cv_body["ok"], true);
    assert_eq!(cv_body["receipt"]["output_file_name"], "exported.dxf");
    assert!(
        cv_body["output_path"]
            .as_str()
            .expect("output_path string")
            .ends_with("exported.dxf")
    );

    // Verify cadl_evaluate_session on real s01 log + dxf.
    let s01_log = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log");
    let eval_res = disabled_svc.call_tool(
        "cadl_evaluate_session",
        json!({ "dxf_path": src_dxf, "log_path": s01_log, "student_dxf_path": src_dxf }),
    );
    assert!(!eval_res.is_error, "{eval_res:?}");
    let eval_body = parse_tool_json(&eval_res);
    assert_eq!(eval_body["schema"], "cadl.planner.student_eval");
    assert_eq!(eval_body["is_historical"], false);
    assert!(eval_body["geometry_diff"].is_object());

    // Verify cadl_evaluate_session live events.jsonl trace branch (Ended, Cancelled, UNDO, ZOOM, SAVEAS).
    let trace_path = dir.join("events.jsonl");
    let ucs =
        r#"{"name":"World","origin":[0.0,0.0,0.0],"x_axis":[1.0,0.0,0.0],"y_axis":[0.0,1.0,0.0]}"#;
    let trace_lines = [
        format!(
            r#"{{"schema":"cadl.trace.event","schema_version":"1.0.0","session_id":"sess_eval","seq":0,"command_id":1,"nest_depth":0,"ucs":{ucs},"payload":{{"event_kind":"command_lifecycle","phase":"ended","global_name":"_'LINE"}}}}"#
        ),
        format!(
            r#"{{"schema":"cadl.trace.event","schema_version":"1.0.0","session_id":"sess_eval","seq":1,"command_id":2,"nest_depth":0,"ucs":{ucs},"payload":{{"event_kind":"command_lifecycle","phase":"cancelled","global_name":"_FILLET"}}}}"#
        ),
        format!(
            r#"{{"schema":"cadl.trace.event","schema_version":"1.0.0","session_id":"sess_eval","seq":2,"command_id":3,"nest_depth":0,"ucs":{ucs},"payload":{{"event_kind":"command_lifecycle","phase":"ended","global_name":"_UNDO"}}}}"#
        ),
        format!(
            r#"{{"schema":"cadl.trace.event","schema_version":"1.0.0","session_id":"sess_eval","seq":3,"command_id":4,"nest_depth":0,"ucs":{ucs},"payload":{{"event_kind":"command_lifecycle","phase":"ended","global_name":"_ZOOM"}}}}"#
        ),
        format!(
            r#"{{"schema":"cadl.trace.event","schema_version":"1.0.0","session_id":"sess_eval","seq":4,"command_id":5,"nest_depth":0,"ucs":{ucs},"payload":{{"event_kind":"command_lifecycle","phase":"ended","global_name":"_SAVEAS"}}}}"#
        ),
    ];
    fs::write(&trace_path, format!("{}\n", trace_lines.join("\n"))).expect("write trace");
    let eval_tr = disabled_svc.call_tool(
        "cadl_evaluate_session",
        json!({ "dxf_path": src_dxf, "trace_path": trace_path }),
    );
    assert!(!eval_tr.is_error, "{eval_tr:?}");
    let tr_body = parse_tool_json(&eval_tr);
    assert_eq!(tr_body["observed"]["source_kind"], "observed_trace");
    assert_eq!(tr_body["observed_command_total"], 1);
    assert_eq!(tr_body["observed"]["command_counts"]["LINE"], 1);
    assert_eq!(tr_body["observed"]["cancelled_count"], 1);
    assert_eq!(tr_body["observed"]["undo_count"], 1);
    assert!(
        tr_body["findings"]
            .as_array()
            .expect("findings")
            .iter()
            .any(|f| f["code"] == "CORRECTION_CHURN")
    );

    let _ = fs::remove_dir_all(&dir);
}
