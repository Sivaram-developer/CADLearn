//! Unit and integration tests for `cadl-trace` contracts, append-only I/O, and delta replay.

use std::collections::BTreeMap;
use std::env;
use std::fs;

use cadl_analysis::Point2Dto;
use cadl_trace::{
    CanonicalEntityRecordDto, CommandPhase, EntityDeltaDto, HostClrTarget, PromptInteractionKind,
    RecordingStatus, SysVarValueDto, TRACE_EVENT_SCHEMA_ID, TRACE_EVENT_SCHEMA_VERSION,
    TRACE_MANIFEST_SCHEMA_ID, TRACE_MANIFEST_SCHEMA_VERSION, TraceEventEnvelopeDto,
    TraceEventPayloadDto, TraceSessionManifestDto, TraceTimeline, UcsFrameDto, append_event,
    compute_state_sha256, parse_trace_jsonl, read_trace_jsonl, read_trace_jsonl_from,
};

fn sample_manifest(session_id: &str) -> TraceSessionManifestDto {
    TraceSessionManifestDto {
        schema: TRACE_MANIFEST_SCHEMA_ID.to_owned(),
        schema_version: TRACE_MANIFEST_SCHEMA_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        autocad_release: "AutoCAD 2027 (R26.0)".to_owned(),
        host_clr: HostClrTarget::Net10Windows,
        drawing_name: "plate_01.dwg".to_owned(),
        drawing_sha256: "a".repeat(64),
        units_insunits: Some(4),
        keyframe_interval: 25,
        events_file: "events.jsonl".to_owned(),
        paired_log_file: Some("session.log".to_owned()),
        paired_log_sha256: None,
        paired_dxf_file: Some("drawing.dxf".to_owned()),
        paired_dxf_sha256: None,
        status: RecordingStatus::Recording,
    }
}

fn line_rec(handle: &str, layer: &str, x2: f64) -> CanonicalEntityRecordDto {
    CanonicalEntityRecordDto {
        handle: handle.to_owned(),
        entity_type: "LINE".to_owned(),
        layer: layer.to_owned(),
        color_aci: None,
        true_color: None,
        linetype: None,
        lineweight: None,
        extrusion: None,
        center: None,
        start: Some(Point2Dto { x: 0.0, y: 0.0 }),
        end: Some(Point2Dto { x: x2, y: 0.0 }),
        radius: None,
        text_value: None,
        block_name: None,
        detail: None,
    }
}

fn env_evt(
    session_id: &str,
    seq: u64,
    command_id: Option<u64>,
    nest_depth: u32,
    ucs: Option<UcsFrameDto>,
    payload: TraceEventPayloadDto,
) -> TraceEventEnvelopeDto {
    TraceEventEnvelopeDto {
        schema: TRACE_EVENT_SCHEMA_ID.to_owned(),
        schema_version: TRACE_EVENT_SCHEMA_VERSION.to_owned(),
        session_id: session_id.to_owned(),
        seq,
        command_id,
        nest_depth,
        ucs,
        payload,
    }
}

#[test]
fn append_only_roundtrip_replay_and_keyframe_checksum_succeed() {
    let dir = env::temp_dir().join(format!("cadl_trace_test_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("events.jsonl");

    let sid = "sess_2026_001";
    let mut initial_sysvars = BTreeMap::new();
    initial_sysvars.insert("CLAYER".to_owned(), SysVarValueDto::Text("0".to_owned()));
    initial_sysvars.insert("FILLETRAD".to_owned(), SysVarValueDto::Float(0.0));

    let rotated_ucs = UcsFrameDto {
        name: Some("FLANGE_35".to_owned()),
        origin: [10.0, 20.0, 0.0],
        x_axis: [0.819_152, 0.573_576, 0.0],
        y_axis: [-0.573_576, 0.819_152, 0.0],
    };

    let l_before = line_rec("10A", "0", 100.0);
    let l_after = line_rec("10A", "OUTLINE", 80.0);

    let mut expected_entities = BTreeMap::new();
    expected_entities.insert("10A".to_owned(), l_after.clone());
    let mut expected_sysvars = initial_sysvars.clone();
    expected_sysvars.insert(
        "CLAYER".to_owned(),
        SysVarValueDto::Text("OUTLINE".to_owned()),
    );
    let kf_sha = compute_state_sha256(&expected_entities, &expected_sysvars).expect("hash");

    let events = vec![
        env_evt(
            sid,
            0,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionStart {
                manifest: sample_manifest(sid),
                initial_sysvars,
            },
        ),
        env_evt(
            sid,
            1,
            Some(10),
            1,
            Some(rotated_ucs.clone()),
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "_LINE".to_owned(),
                local_name: Some("L".to_owned()),
                status_note: None,
            },
        ),
        env_evt(
            sid,
            2,
            Some(10),
            1,
            None,
            TraceEventPayloadDto::PromptInteraction {
                prompt: "Specify first point:".to_owned(),
                kind: PromptInteractionKind::PickPoint {
                    wcs: [0.0, 0.0, 0.0],
                    ucs: [0.0, 0.0, 0.0],
                    osmode_active: 4135,
                },
            },
        ),
        env_evt(
            sid,
            3,
            Some(10),
            1,
            None,
            TraceEventPayloadDto::EntityDelta {
                delta: EntityDeltaDto::Appended {
                    handle: "10A".to_owned(),
                    after: Box::new(l_before.clone()),
                },
            },
        ),
        env_evt(
            sid,
            4,
            Some(10),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "_LINE".to_owned(),
                local_name: Some("L".to_owned()),
                status_note: None,
            },
        ),
        env_evt(
            sid,
            5,
            Some(11),
            1,
            None,
            TraceEventPayloadDto::SysVarDelta {
                name: "CLAYER".to_owned(),
                before: Some(SysVarValueDto::Text("0".to_owned())),
                after: SysVarValueDto::Text("OUTLINE".to_owned()),
            },
        ),
        env_evt(
            sid,
            6,
            Some(11),
            1,
            None,
            TraceEventPayloadDto::EntityDelta {
                delta: EntityDeltaDto::Modified {
                    handle: "10A".to_owned(),
                    before: Box::new(l_before),
                    after: Box::new(l_after),
                },
            },
        ),
        env_evt(
            sid,
            7,
            None,
            0,
            None,
            TraceEventPayloadDto::SceneKeyframe {
                command_count: 1,
                entity_count: 1,
                state_sha256: kf_sha,
                entities: expected_entities,
                sysvars: expected_sysvars,
            },
        ),
        env_evt(
            sid,
            8,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionEnd {
                final_command_count: 1,
                status: RecordingStatus::Completed,
            },
        ),
    ];

    for ev in &events {
        append_event(&path, ev).expect("append event");
    }

    let loaded = read_trace_jsonl(&path).expect("read full trace");
    assert_eq!(loaded, events);

    // Incremental tail read from seq 6 returns 3 events (6, 7, 8).
    let tailed = read_trace_jsonl_from(&path, sid, 6).expect("tail from seq 6");
    assert_eq!(tailed.len(), 3);
    assert_eq!(tailed[0].seq, 6);

    // Full replay verifies keyframe checksum cleanly.
    let timeline = TraceTimeline::replay(&loaded).expect("replay succeeds");
    assert_eq!(timeline.completed_command_count, 1);
    assert_eq!(timeline.status, RecordingStatus::Completed);
    assert!(timeline.open_commands.is_empty());
    assert!(timeline.warnings.is_empty());
    assert_eq!(timeline.keyframe_checks.len(), 1);
    assert!(timeline.keyframe_checks[0].matched);
    assert_eq!(timeline.active_ucs, Some(rotated_ucs));

    // Partial replay at seq 3 captures intermediate pre-modify state.
    let mid = TraceTimeline::replay_until_seq(&loaded, 3).expect("replay until seq 3");
    assert_eq!(mid.entities["10A"].layer, "0");
    assert_eq!(
        mid.entities["10A"].end,
        Some(Point2Dto { x: 100.0, y: 0.0 })
    );

    // GeometrySceneDto projection preserves exact handle & layer.
    let scene = timeline.to_geometry_scene();
    assert_eq!(scene.entities.len(), 1);
    assert_eq!(scene.entities[0].handle.as_deref(), Some("10A"));
    assert_eq!(scene.entities[0].layer, "OUTLINE");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn rejects_sequence_gaps_session_mismatches_and_corrupted_before_deltas() {
    let sid = "s_err";
    let e0 = env_evt(
        sid,
        0,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "start".to_owned(),
        },
    );
    let e2_gap = env_evt(
        sid,
        2,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "gap".to_owned(),
        },
    );
    let gap_jsonl = format!(
        "{}\n{}\n",
        serde_json::to_string(&e0).expect("ser e0"),
        serde_json::to_string(&e2_gap).expect("ser e2")
    );
    assert_eq!(
        parse_trace_jsonl(&gap_jsonl, None, 0)
            .expect_err("gap rejected")
            .code(),
        "TRACE_SEQUENCE_ERROR"
    );

    let e1_other = env_evt(
        "other_session",
        1,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "oops".to_owned(),
        },
    );
    let mismatch_jsonl = format!(
        "{}\n{}\n",
        serde_json::to_string(&e0).expect("ser e0"),
        serde_json::to_string(&e1_other).expect("ser e1")
    );
    assert_eq!(
        parse_trace_jsonl(&mismatch_jsonl, None, 0)
            .expect_err("session mismatch rejected")
            .code(),
        "TRACE_SESSION_MISMATCH"
    );

    // Corrupted before-snapshot on modify must fail replay loudly.
    let e1_app = env_evt(
        sid,
        1,
        None,
        0,
        None,
        TraceEventPayloadDto::EntityDelta {
            delta: EntityDeltaDto::Appended {
                handle: "1A".to_owned(),
                after: Box::new(line_rec("1A", "0", 10.0)),
            },
        },
    );
    let e2_bad_mod = env_evt(
        sid,
        2,
        None,
        0,
        None,
        TraceEventPayloadDto::EntityDelta {
            delta: EntityDeltaDto::Modified {
                handle: "1A".to_owned(),
                before: Box::new(line_rec("1A", "WRONG_LAYER", 10.0)),
                after: Box::new(line_rec("1A", "FINAL", 20.0)),
            },
        },
    );
    assert_eq!(
        TraceTimeline::replay(&[e0, e1_app, e2_bad_mod])
            .expect_err("before mismatch rejected")
            .code(),
        "TRACE_STATE_MISMATCH"
    );
}

#[test]
fn detects_keyframe_checksum_mismatch_without_silent_overwrite() {
    let sid = "s_kf";
    let e0 = env_evt(
        sid,
        0,
        None,
        0,
        None,
        TraceEventPayloadDto::EntityDelta {
            delta: EntityDeltaDto::Appended {
                handle: "H1".to_owned(),
                after: Box::new(line_rec("H1", "0", 50.0)),
            },
        },
    );
    let mut kf_entities = BTreeMap::new();
    kf_entities.insert("H1".to_owned(), line_rec("H1", "0", 51.0));
    let kf_sysvars = BTreeMap::new();
    let e1 = env_evt(
        sid,
        1,
        None,
        0,
        None,
        TraceEventPayloadDto::SceneKeyframe {
            command_count: 0,
            entity_count: 1,
            state_sha256: compute_state_sha256(&kf_entities, &kf_sysvars).expect("hash"),
            entities: kf_entities,
            sysvars: kf_sysvars,
        },
    );
    let tl = TraceTimeline::replay(&[e0, e1]).expect("replays and flags mismatch");
    assert_eq!(tl.keyframe_checks.len(), 1);
    assert!(!tl.keyframe_checks[0].matched);
    assert_eq!(tl.keyframe_checks[0].differing_handles, vec!["H1"]);
}

#[test]
fn seeds_verified_opening_baseline_keyframe_and_rejects_tampered_baseline() {
    let sid = "s_baseline";
    let mut initial_sysvars = BTreeMap::new();
    initial_sysvars.insert("CLAYER".to_owned(), SysVarValueDto::Text("0".to_owned()));
    initial_sysvars.insert("CHAMFERA".to_owned(), SysVarValueDto::Float(0.0));

    let mut base_entities = BTreeMap::new();
    base_entities.insert("2E0".to_owned(), line_rec("2E0", "0", 40.0));
    let base_sha = compute_state_sha256(&base_entities, &initial_sysvars).expect("base hash");

    let mut end_entities = base_entities.clone();
    end_entities.insert("30C".to_owned(), line_rec("30C", "0", 50.0));
    let end_sha = compute_state_sha256(&end_entities, &initial_sysvars).expect("end hash");

    let events = vec![
        env_evt(
            sid,
            0,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionStart {
                manifest: sample_manifest(sid),
                initial_sysvars: initial_sysvars.clone(),
            },
        ),
        env_evt(
            sid,
            1,
            None,
            0,
            None,
            TraceEventPayloadDto::SceneKeyframe {
                command_count: 0,
                entity_count: 1,
                state_sha256: base_sha,
                entities: base_entities.clone(),
                sysvars: initial_sysvars.clone(),
            },
        ),
        env_evt(
            sid,
            2,
            Some(1),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "LINE".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        env_evt(
            sid,
            3,
            Some(1),
            1,
            None,
            TraceEventPayloadDto::EntityDelta {
                delta: EntityDeltaDto::Appended {
                    handle: "30C".to_owned(),
                    after: Box::new(line_rec("30C", "0", 50.0)),
                },
            },
        ),
        env_evt(
            sid,
            4,
            Some(1),
            0,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::Ended,
                global_name: "LINE".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        env_evt(
            sid,
            5,
            None,
            0,
            None,
            TraceEventPayloadDto::SceneKeyframe {
                command_count: 1,
                entity_count: 2,
                state_sha256: end_sha,
                entities: end_entities,
                sysvars: initial_sysvars.clone(),
            },
        ),
        env_evt(
            sid,
            6,
            None,
            0,
            None,
            TraceEventPayloadDto::SessionEnd {
                final_command_count: 1,
                status: RecordingStatus::Completed,
            },
        ),
    ];

    let tl = TraceTimeline::replay(&events).expect("baseline replay succeeds");
    assert_eq!(tl.entities.len(), 2);
    assert!(tl.warnings.is_empty());
    assert!(tl.keyframe_checks.iter().all(|k| k.matched));

    // Tampered baseline digest must NOT seed state silently.
    let mut bad = events;
    if let TraceEventPayloadDto::SceneKeyframe { state_sha256, .. } = &mut bad[1].payload {
        *state_sha256 = "0".repeat(64);
    }
    let bad_tl = TraceTimeline::replay(&bad).expect("tampered baseline recorded");
    assert!(!bad_tl.keyframe_checks[0].matched);
    assert!(!bad_tl.keyframe_checks[1].matched);
    assert_eq!(bad_tl.keyframe_checks[1].missing_handles, vec!["2E0"]);
}

#[test]
fn canonical_state_sha256_pins_float_formatting_vectors() {
    let empty_entities = BTreeMap::new();
    let mut sysvars = BTreeMap::new();
    sysvars.insert("a_zero".to_owned(), SysVarValueDto::Float(0.0));
    sysvars.insert("b_neg_zero".to_owned(), SysVarValueDto::Float(-0.0));
    sysvars.insert("c_1e_5".to_owned(), SysVarValueDto::Float(1e-5));
    sysvars.insert("d_1e_15".to_owned(), SysVarValueDto::Float(1e-15));
    sysvars.insert("e_1e20".to_owned(), SysVarValueDto::Float(1e20));

    let expected_json = r#"{"entities":{},"sysvars":{"a_zero":{"value":0,"var_type":"float"},"b_neg_zero":{"value":0,"var_type":"float"},"c_1e_5":{"value":0.00001,"var_type":"float"},"d_1e_15":{"value":0.000000000000001,"var_type":"float"},"e_1e20":{"value":100000000000000000000,"var_type":"float"}}}"#;
    let actual_sha = compute_state_sha256(&empty_entities, &sysvars).expect("hash vectors");
    assert_eq!(
        actual_sha,
        cadl_ingest::sha256_hex(expected_json.as_bytes())
    );

    let mut pos_zero = BTreeMap::new();
    pos_zero.insert("z".to_owned(), SysVarValueDto::Float(0.0));
    let mut neg_zero = BTreeMap::new();
    neg_zero.insert("z".to_owned(), SysVarValueDto::Float(-0.0));
    assert_eq!(
        compute_state_sha256(&empty_entities, &pos_zero).expect("pos zero"),
        compute_state_sha256(&empty_entities, &neg_zero).expect("neg zero")
    );
}

#[test]
fn replay_until_seq_rejects_gaps_and_untrusted_baseline_after_open_command() {
    let sid = "s_gap";
    let e0 = env_evt(
        sid,
        0,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "a".to_owned(),
        },
    );
    let e2 = env_evt(
        sid,
        2,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "b".to_owned(),
        },
    );
    let e1 = env_evt(
        sid,
        1,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "c".to_owned(),
        },
    );
    assert_eq!(
        TraceTimeline::replay_until_seq(&[e0, e2, e1], 1)
            .expect_err("gap before target_seq cutoff rejected")
            .code(),
        "TRACE_SEQUENCE_ERROR"
    );

    // Untrusted command_count=0 must NOT allow baseline seeding once a command has opened.
    let mut kf_entities = BTreeMap::new();
    kf_entities.insert("H9".to_owned(), line_rec("H9", "0", 12.0));
    let kf_sysvars = BTreeMap::new();
    let kf_sha = compute_state_sha256(&kf_entities, &kf_sysvars).expect("hash");
    let open_cmd = vec![
        env_evt(
            sid,
            0,
            Some(1),
            1,
            None,
            TraceEventPayloadDto::CommandLifecycle {
                phase: CommandPhase::WillStart,
                global_name: "_LINE".to_owned(),
                local_name: None,
                status_note: None,
            },
        ),
        env_evt(
            sid,
            1,
            Some(1),
            1,
            None,
            TraceEventPayloadDto::SceneKeyframe {
                command_count: 0,
                entity_count: 1,
                state_sha256: kf_sha,
                entities: kf_entities,
                sysvars: kf_sysvars,
            },
        ),
    ];
    let tl = TraceTimeline::replay(&open_cmd).expect("replays without seeding");
    assert!(tl.entities.is_empty());
    assert!(!tl.keyframe_checks[0].matched);
    assert_eq!(tl.keyframe_checks[0].extra_handles.len(), 0);
    assert_eq!(tl.keyframe_checks[0].missing_handles, vec!["H9"]);
}

#[test]
fn strips_utf8_bom_validates_prefix_on_from_seq_and_supports_byte_offset_tail() {
    let dir = env::temp_dir().join(format!("cadl_trace_bom_tail_{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp dir");
    let path = dir.join("events.jsonl");

    let sid = "s_bom";
    let e0 = env_evt(
        sid,
        0,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "zero".to_owned(),
        },
    );
    let e1 = env_evt(
        sid,
        1,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "one".to_owned(),
        },
    );
    let e2 = env_evt(
        sid,
        2,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "two".to_owned(),
        },
    );

    let line0 = serde_json::to_string(&e0).expect("ser 0");
    let line1 = serde_json::to_string(&e1).expect("ser 1");
    let line2 = serde_json::to_string(&e2).expect("ser 2");
    let bom_payload = format!("\u{FEFF}{line0}\n{line1}\n");
    fs::write(&path, bom_payload.as_bytes()).expect("write bom trace");

    let parsed = parse_trace_jsonl(&bom_payload, Some(sid), 0).expect("parse with BOM");
    assert_eq!(parsed, vec![e0.clone(), e1.clone()]);

    let loaded = read_trace_jsonl(&path).expect("read with BOM");
    assert_eq!(loaded, vec![e0.clone(), e1.clone()]);

    let (chunk1, offset1) =
        cadl_trace::read_trace_jsonl_from_offset(&path, sid, 0, 0).expect("offset read 1");
    assert_eq!(chunk1, vec![e0, e1]);
    assert_eq!(offset1, bom_payload.len() as u64);

    // Append partial line without trailing newline: offset reader holds offset steady.
    let partial = format!("{line2}\n");
    let split = partial.len() / 2;
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("open append");
    std::io::Write::write_all(&mut file, &partial.as_bytes()[..split]).expect("write half");
    drop(file);
    let (empty, same_offset) =
        cadl_trace::read_trace_jsonl_from_offset(&path, sid, offset1, 2).expect("partial ignored");
    assert!(empty.is_empty());
    assert_eq!(same_offset, offset1);

    // Finish line 2 and tail incrementally.
    let mut file = fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .expect("open append 2");
    std::io::Write::write_all(&mut file, &partial.as_bytes()[split..]).expect("write rest");
    drop(file);
    let (chunk2, offset2) =
        cadl_trace::read_trace_jsonl_from_offset(&path, sid, offset1, 2).expect("offset read 2");
    assert_eq!(chunk2, vec![e2]);
    assert_eq!(offset2, offset1 + partial.len() as u64);

    // read_trace_jsonl_from must reject corrupt session_id before from_seq.
    let bad_path = dir.join("bad_prefix.jsonl");
    let bad_e0 = env_evt(
        "wrong_session",
        0,
        None,
        0,
        None,
        TraceEventPayloadDto::StageMarker {
            label: "bad".to_owned(),
        },
    );
    let bad_content = format!(
        "{}\n{line1}\n",
        serde_json::to_string(&bad_e0).expect("ser")
    );
    fs::write(&bad_path, bad_content.as_bytes()).expect("write bad prefix");
    assert_eq!(
        read_trace_jsonl_from(&bad_path, sid, 1)
            .expect_err("corrupt prefix rejected")
            .code(),
        "TRACE_SESSION_MISMATCH"
    );

    let _ = fs::remove_dir_all(&dir);
}
