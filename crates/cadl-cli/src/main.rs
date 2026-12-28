//! CADL CLI binary (`cadl`) exposing deterministic ingestion, parsing, DXF geometry/feature/defect
//! analysis, live trace replay, AutoCAD host qualification, knowledge compilation, synthetic
//! planning, reconstruction, lesson export, and Guided Coach IPC.
//!
//! Licensed under the Apache License, Version 2.0.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

mod coach;

use cadl_analysis::{
    CivKitDxfAnalyzer, DefectDetector, DxfAnalyzer, FeatureGraphExtractor, GeometrySceneDto,
};
use cadl_bridge::{
    AccoreSupervisor, BridgeError, HeadlessOperation, JobDirectory, JobReceiptDto,
    PlanCommandStepDto, ProcessAccoreExecutor, ReceiptStatus, RunJobRequest, validate_safe_segment,
};
use cadl_docgen::{
    HtmlOptions, LessonBuildOptions, MarkdownOptions, build_lesson, render_html, render_markdown,
};
use cadl_ingest::{
    IngestOptions, SessionRequest, ingest_dxf_file, ingest_log_file, ingest_session_with_assets,
    write_atomic,
};
use cadl_knowledge::{
    KnowledgeBaseDto, apply_feedback_to_kb, canonical_json_pretty, compile_knowledge_base,
    load_exercises_from_dir, read_feedback_ledger, read_knowledge_base,
};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_ingested_log};
use cadl_planner::{
    CandidatePlanDto, ObservedWorkflowSummaryDto, PlanOptions, PlannedOpParams,
    default_guide_title_and_subtitle, evaluate_student_workflow, plan_construction,
    scene_to_sim_entities, summarize_process_commands, validate_plan_against_scene,
};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};
use cadl_trace::{TraceTimeline, read_trace_jsonl};

const ANALYSIS_BUNDLE_SCHEMA_ID: &str = "cadl.analysis.bundle";
const ANALYSIS_BUNDLE_SCHEMA_VERSION: &str = "1.0.0";

const USAGE: &str = "\
cadl — CADLearn deterministic AutoCAD command-log, DXF, planning, and teaching CLI

USAGE:
  cadl ingest --log <path> [--dxf <path>] [--allow-win1252] [--out <json>]
  cadl parse-log --log <path> [--allow-win1252] [--no-filter] [--out <json>]
  cadl analyze (--dxf <path> | --scene <scene.json>) [--feature-graph] [--defects] [--all] [--out <json>]
  cadl analyze-dxf --dxf <path> [--out <scene.json>]
  cadl trace-replay --trace <events.jsonl> [--at-seq <N>] [--out <json>]
  cadl bridge-qualify --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> [--out <json>]
  cadl extract-scene --input <dwg|dxf> --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> --work-dir <dir> [--job-id <id>] [--timeout <secs>] [--out <scene.json>]
  cadl convert-dwg --input <dwg|dxf> --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> --work-dir <dir> [--job-id <id>] [--timeout <secs>] [--out <out.dxf>]
  cadl kb-build --exercises <dir> [--feedback <feedback.json>] [--out <kb.json>]
  cadl feedback --kb <kb.json> --ledger <feedback.json> [--out <kb.json>]
  cadl plan (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--verify-accore --accore <exe> --dll <dll> --work-dir <dir> [--timeout <secs>]] [--out <plan.json>]
  cadl teach (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--title <title>] [--verify-accore --accore <exe> --dll <dll> --work-dir <dir> [--timeout <secs>]] [--out <lesson.md>] [--lesson-json <lesson.json>]
  cadl evaluate (--dxf <path> | --scene <scene.json>) (--log <path> | --trace <events.jsonl>) [--student-dxf <path> | --student-scene <scene.json>] [--kb <kb.json>] [--allow-win1252] [--no-filter] [--out <json>]
  cadl reconstruct --log <path> [--dxf <path> | --scene <scene.json>] [--allow-win1252] [--no-filter] [--out <json>]
  cadl export-md --log <path> [--dxf <path> | --scene <scene.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <lesson.md>] [--lesson-json <lesson.json>]
  cadl export-html --log <path> [--dxf <path> | --scene <scene.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <lesson.html>] [--lesson-json <lesson.json>]
  cadl coach-plan (--log <path> | --dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <plan.json>]
  cadl coach-verify --plan <plan.json> --events <events.jsonl> [--out <feedback.jsonl>]
  cadl coach-stdio --plan <plan.json>
  cadl --help | --version
";

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print!("{USAGE}");
        return Ok(());
    };

    match cmd {
        "-h" | "--help" | "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "-V" | "--version" => {
            println!("cadl {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        "ingest" => cmd_ingest(&args[1..]),
        "parse-log" => cmd_parse_log(&args[1..]),
        "analyze" => cmd_analyze(&args[1..]),
        "analyze-dxf" => cmd_analyze_dxf(&args[1..]),
        "trace-replay" => cmd_trace_replay(&args[1..]),
        "bridge-qualify" => cmd_bridge_qualify(&args[1..]),
        "extract-scene" => cmd_extract_scene(&args[1..]),
        "convert-dwg" => cmd_convert_dwg(&args[1..]),
        "kb-build" => cmd_kb_build(&args[1..]),
        "feedback" => cmd_feedback(&args[1..]),
        "plan" => cmd_plan(&args[1..]),
        "teach" => cmd_teach(&args[1..]),
        "evaluate" => cmd_evaluate(&args[1..]),
        "reconstruct" => cmd_reconstruct(&args[1..]),
        "export-md" => cmd_export_md(&args[1..]),
        "export-html" => cmd_export_html(&args[1..]),
        "coach-plan" => cmd_coach_plan(&args[1..]),
        "coach-verify" => cmd_coach_verify(&args[1..]),
        "coach-stdio" => cmd_coach_stdio(&args[1..]),
        other => Err(format!(
            "unknown subcommand '{other}'. Run `cadl --help` for usage."
        )),
    }
}

#[derive(Default)]
struct ParsedArgs {
    log: Option<PathBuf>,
    dxf: Option<PathBuf>,
    scene: Option<PathBuf>,
    trace: Option<PathBuf>,
    accore: Option<PathBuf>,
    dll: Option<PathBuf>,
    input: Option<PathBuf>,
    work_dir: Option<PathBuf>,
    job_id: Option<String>,
    timeout: Option<u64>,
    exercises: Option<PathBuf>,
    feedback: Option<PathBuf>,
    kb: Option<PathBuf>,
    ledger: Option<PathBuf>,
    plan: Option<PathBuf>,
    events: Option<PathBuf>,
    at_seq: Option<u64>,
    out: Option<PathBuf>,
    lesson_json: Option<PathBuf>,
    title: Option<String>,
    student_dxf: Option<PathBuf>,
    student_scene: Option<PathBuf>,
    verify_accore: bool,
    allow_win1252: bool,
    no_filter: bool,
    feature_graph: bool,
    defects: bool,
    all: bool,
}

fn parse_flags(args: &[String]) -> Result<ParsedArgs, String> {
    let mut parsed = ParsedArgs::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--log" => {
                parsed.log = Some(PathBuf::from(next_value(args, &mut i, "--log")?));
            }
            "--dxf" => {
                parsed.dxf = Some(PathBuf::from(next_value(args, &mut i, "--dxf")?));
            }
            "--scene" => {
                parsed.scene = Some(PathBuf::from(next_value(args, &mut i, "--scene")?));
            }
            "--trace" => {
                parsed.trace = Some(PathBuf::from(next_value(args, &mut i, "--trace")?));
            }
            "--accore" => {
                parsed.accore = Some(PathBuf::from(next_value(args, &mut i, "--accore")?));
            }
            "--dll" => {
                parsed.dll = Some(PathBuf::from(next_value(args, &mut i, "--dll")?));
            }
            "--input" => {
                parsed.input = Some(PathBuf::from(next_value(args, &mut i, "--input")?));
            }
            "--work-dir" => {
                parsed.work_dir = Some(PathBuf::from(next_value(args, &mut i, "--work-dir")?));
            }
            "--job-id" => {
                parsed.job_id = Some(next_value(args, &mut i, "--job-id")?);
            }
            "--timeout" => {
                let raw = next_value(args, &mut i, "--timeout")?;
                let secs = raw
                    .parse::<u64>()
                    .map_err(|err| format!("invalid --timeout value '{raw}': {err}"))?;
                parsed.timeout = Some(secs);
            }
            "--exercises" => {
                parsed.exercises = Some(PathBuf::from(next_value(args, &mut i, "--exercises")?));
            }
            "--feedback" => {
                parsed.feedback = Some(PathBuf::from(next_value(args, &mut i, "--feedback")?));
            }
            "--kb" => {
                parsed.kb = Some(PathBuf::from(next_value(args, &mut i, "--kb")?));
            }
            "--ledger" => {
                parsed.ledger = Some(PathBuf::from(next_value(args, &mut i, "--ledger")?));
            }
            "--plan" => {
                parsed.plan = Some(PathBuf::from(next_value(args, &mut i, "--plan")?));
            }
            "--events" => {
                parsed.events = Some(PathBuf::from(next_value(args, &mut i, "--events")?));
            }
            "--at-seq" => {
                let raw = next_value(args, &mut i, "--at-seq")?;
                let seq = raw
                    .parse::<u64>()
                    .map_err(|err| format!("invalid --at-seq value '{raw}': {err}"))?;
                parsed.at_seq = Some(seq);
            }
            "--out" => {
                parsed.out = Some(PathBuf::from(next_value(args, &mut i, "--out")?));
            }
            "--lesson-json" => {
                parsed.lesson_json =
                    Some(PathBuf::from(next_value(args, &mut i, "--lesson-json")?));
            }
            "--title" => {
                parsed.title = Some(next_value(args, &mut i, "--title")?);
            }
            "--student-dxf" => {
                parsed.student_dxf =
                    Some(PathBuf::from(next_value(args, &mut i, "--student-dxf")?));
            }
            "--student-scene" => {
                parsed.student_scene =
                    Some(PathBuf::from(next_value(args, &mut i, "--student-scene")?));
            }
            "--verify-accore" => parsed.verify_accore = true,
            "--allow-win1252" => parsed.allow_win1252 = true,
            "--no-filter" => parsed.no_filter = true,
            "--feature-graph" => parsed.feature_graph = true,
            "--defects" => parsed.defects = true,
            "--all" => parsed.all = true,
            other => return Err(format!("unrecognized flag '{other}'")),
        }
        i += 1;
    }
    Ok(parsed)
}

fn next_value(args: &[String], index: &mut usize, flag: &str) -> Result<String, String> {
    *index += 1;
    args.get(*index)
        .cloned()
        .ok_or_else(|| format!("missing value after '{flag}'"))
}

impl ParsedArgs {
    fn input_paths(&self) -> Vec<&Path> {
        [
            self.log.as_deref(),
            self.dxf.as_deref(),
            self.scene.as_deref(),
            self.trace.as_deref(),
            self.accore.as_deref(),
            self.dll.as_deref(),
            self.input.as_deref(),
            self.exercises.as_deref(),
            self.feedback.as_deref(),
            self.kb.as_deref(),
            self.ledger.as_deref(),
            self.plan.as_deref(),
            self.events.as_deref(),
            self.student_dxf.as_deref(),
            self.student_scene.as_deref(),
        ]
        .into_iter()
        .flatten()
        .collect()
    }
}

fn write_output(
    out_path: Option<&PathBuf>,
    content: &str,
    input_paths: &[&Path],
) -> Result<(), String> {
    if let Some(path) = out_path {
        if let Ok(out_canon) = fs::canonicalize(path) {
            for inp in input_paths {
                if let Ok(in_canon) = fs::canonicalize(inp)
                    && out_canon == in_canon
                {
                    return Err(format!(
                        "refusing to overwrite input file '{}'",
                        path.display()
                    ));
                }
            }
        }
        write_atomic(path, content.as_bytes())
            .map_err(|err| format!("failed to write '{}': {err}", path.display()))?;
    } else {
        print!("{content}");
    }
    Ok(())
}

fn ingest_options(allow_win1252: bool) -> IngestOptions {
    IngestOptions {
        allow_windows_1252_log: allow_win1252,
        ..IngestOptions::default()
    }
}

fn parse_options(no_filter: bool) -> ParserOptions {
    ParserOptions {
        registry: CommandRegistry::with_defaults(),
        filter: if no_filter {
            FilterConfig::none()
        } else {
            FilterConfig::default_navigation_and_system()
        },
    }
}

fn analyze_dxf_path(path: &Path, allow_win1252: bool) -> Result<GeometrySceneDto, String> {
    let ingested =
        ingest_dxf_file(path, &ingest_options(allow_win1252)).map_err(|err| err.to_string())?;
    CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .map_err(|err| err.to_string())
}

fn load_scene_path(path: &Path) -> Result<GeometrySceneDto, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read scene '{}': {err}", path.display()))?;
    GeometrySceneDto::from_json_str(&text).map_err(|err| err.to_string())
}

fn resolve_optional_scene(opts: &ParsedArgs) -> Result<Option<GeometrySceneDto>, String> {
    match (opts.dxf.as_deref(), opts.scene.as_deref()) {
        (Some(_), Some(_)) => {
            Err("pass either --dxf <path> or --scene <scene.json>, not both".to_owned())
        }
        (Some(dxf_path), None) => Ok(Some(analyze_dxf_path(dxf_path, opts.allow_win1252)?)),
        (None, Some(scene_path)) => Ok(Some(load_scene_path(scene_path)?)),
        (None, None) => Ok(None),
    }
}

fn cmd_ingest(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    if opts.log.is_none() && opts.dxf.is_none() {
        return Err("`cadl ingest` requires at least --log <path> or --dxf <path>".to_owned());
    }
    let inputs = opts.input_paths();
    let req = SessionRequest {
        session_id: "cli_session".to_owned(),
        log_path: opts.log.clone(),
        dxf_path: opts.dxf.clone(),
        screenshot_paths: Vec::new(),
        metadata_paths: Vec::new(),
    };
    let session = ingest_session_with_assets(&req, &ingest_options(opts.allow_win1252))
        .map_err(|err| err.to_string())?;
    let json = session
        .to_manifest_json()
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &inputs)
}

fn cmd_parse_log(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let log_path = opts
        .log
        .as_deref()
        .ok_or_else(|| "`cadl parse-log` requires --log <path>".to_owned())?;
    let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let json = transcript
        .to_json_pretty()
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn cmd_analyze(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let scene = resolve_optional_scene(&opts)?.ok_or_else(|| {
        "`cadl analyze` requires either --dxf <path> or --scene <scene.json>".to_owned()
    })?;

    let json = if opts.all || (opts.feature_graph && opts.defects) {
        let feature_graph = FeatureGraphExtractor::default().extract(&scene);
        let defects = DefectDetector::default().detect(&scene);
        let bundle = serde_json::json!({
            "schema": ANALYSIS_BUNDLE_SCHEMA_ID,
            "schema_version": ANALYSIS_BUNDLE_SCHEMA_VERSION,
            "scene": scene,
            "feature_graph": feature_graph,
            "defects": defects,
        });
        serde_json::to_string_pretty(&bundle)
            .map_err(|err| format!("bundle serialization failed: {err}"))?
    } else if opts.feature_graph {
        let graph = FeatureGraphExtractor::default().extract(&scene);
        graph.to_json_pretty().map_err(|err| err.to_string())?
    } else if opts.defects {
        let defects = DefectDetector::default().detect(&scene);
        defects.to_json_pretty().map_err(|err| err.to_string())?
    } else {
        scene.to_json_pretty().map_err(|err| err.to_string())?
    };

    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn cmd_analyze_dxf(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let dxf_path = opts
        .dxf
        .as_deref()
        .ok_or_else(|| "`cadl analyze-dxf` requires --dxf <path>".to_owned())?;
    let scene = analyze_dxf_path(dxf_path, opts.allow_win1252)?;
    let json = scene.to_json_pretty().map_err(|err| err.to_string())?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn cmd_trace_replay(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let trace_path = opts
        .trace
        .as_deref()
        .ok_or_else(|| "`cadl trace-replay` requires --trace <events.jsonl>".to_owned())?;
    let events = read_trace_jsonl(trace_path).map_err(|err| err.to_string())?;
    let timeline = match opts.at_seq {
        Some(seq) => TraceTimeline::replay_until_seq(&events, seq),
        None => TraceTimeline::replay(&events),
    }
    .map_err(|err| err.to_string())?;
    let json = serde_json::to_string_pretty(&timeline)
        .map_err(|err| format!("timeline serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn cmd_bridge_qualify(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let accore = opts
        .accore
        .as_deref()
        .ok_or_else(|| "`cadl bridge-qualify` requires --accore <accoreconsole.exe>".to_owned())?;
    let dll = opts
        .dll
        .as_deref()
        .ok_or_else(|| "`cadl bridge-qualify` requires --dll <Cadl.Autocad.Core.dll>".to_owned())?;
    let qual = AccoreSupervisor::qualify_runtime(accore, dll).map_err(|err| err.to_string())?;
    let json = serde_json::to_string_pretty(&qual)
        .map_err(|err| format!("qualification serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn resolve_job_id(explicit: Option<&str>, work_dir: &Path, base: &str) -> Result<String, String> {
    if let Some(id) = explicit {
        validate_safe_segment(id, "job_id").map_err(|err| err.to_string())?;
        return Ok(id.to_owned());
    }
    if !work_dir.join(base).exists() {
        return Ok(base.to_owned());
    }
    let mut n = 2usize;
    loop {
        let cand = format!("{base}_{n}");
        if !work_dir.join(&cand).exists() {
            return Ok(cand);
        }
        n += 1;
    }
}

fn run_headless_job(
    opts: &ParsedArgs,
    cmd: &str,
    operation: HeadlessOperation,
    default_job_id: &str,
    output_file_name: &str,
) -> Result<(JobDirectory, JobReceiptDto), String> {
    let input = opts
        .input
        .as_deref()
        .ok_or_else(|| format!("`cadl {cmd}` requires --input <dwg|dxf>"))?;
    let accore = opts
        .accore
        .as_deref()
        .ok_or_else(|| format!("`cadl {cmd}` requires --accore <accoreconsole.exe>"))?;
    let dll = opts
        .dll
        .as_deref()
        .ok_or_else(|| format!("`cadl {cmd}` requires --dll <Cadl.Autocad.Core.dll>"))?;
    let work_dir = opts
        .work_dir
        .as_deref()
        .ok_or_else(|| format!("`cadl {cmd}` requires --work-dir <dir>"))?;
    let timeout_secs = opts.timeout.unwrap_or(60);
    if !(1..=600).contains(&timeout_secs) {
        return Err(format!("--timeout must be in 1..=600 (got {timeout_secs})"));
    }
    let qual = AccoreSupervisor::qualify_runtime(accore, dll).map_err(|err| err.to_string())?;
    if !qual.qualified {
        return Err(qual
            .reason
            .unwrap_or_else(|| "runtime qualification failed".to_owned()));
    }
    let supervisor = AccoreSupervisor::from_qualification(work_dir.to_path_buf(), qual)
        .map_err(|err| err.to_string())?;
    let executor = ProcessAccoreExecutor {
        accore_executable: accore.to_path_buf(),
    };
    let max_attempts = if opts.job_id.is_some() { 1 } else { 8 };
    let mut result = None;
    for _ in 0..max_attempts {
        let job_id = resolve_job_id(opts.job_id.as_deref(), work_dir, default_job_id)?;
        let req = RunJobRequest {
            job_id,
            source_drawing: input.to_path_buf(),
            operation,
            output_file_name: output_file_name.to_owned(),
            timeout_secs,
            steps: Vec::new(),
        };
        match supervisor.run_job(&req, &executor) {
            Ok(pair) => {
                result = Some(pair);
                break;
            }
            Err(BridgeError::JobDirectoryExists { .. }) if opts.job_id.is_none() => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    let (job_dir, receipt) = result.ok_or_else(|| {
        format!(
            "failed to claim a unique job directory under '{}'",
            work_dir.display()
        )
    })?;
    if receipt.status != ReceiptStatus::Done {
        let detail = receipt
            .error
            .as_ref()
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| format!("{:?}", receipt.status));
        return Err(format!(
            "headless job '{}' failed: {detail}",
            receipt.job_id
        ));
    }
    Ok((job_dir, receipt))
}

fn cmd_extract_scene(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let (job_dir, receipt) = run_headless_job(
        &opts,
        "extract-scene",
        HeadlessOperation::ExtractScene,
        "cli_extract_scene",
        "output_scene.json",
    )?;
    let out_file = receipt
        .output_file_name
        .as_deref()
        .unwrap_or("output_scene.json");
    let text = fs::read_to_string(job_dir.path().join(out_file))
        .map_err(|err| format!("failed to read extracted scene '{out_file}': {err}"))?;
    write_output(opts.out.as_ref(), &text, &opts.input_paths())
}

fn cmd_convert_dwg(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let (job_dir, receipt) = run_headless_job(
        &opts,
        "convert-dwg",
        HeadlessOperation::ConvertDwgToDxf,
        "cli_convert_dwg",
        "exported.dxf",
    )?;
    let out_file = receipt
        .output_file_name
        .as_deref()
        .unwrap_or("exported.dxf");
    let text = fs::read_to_string(job_dir.path().join(out_file))
        .map_err(|err| format!("failed to read converted DXF '{out_file}': {err}"))?;
    write_output(opts.out.as_ref(), &text, &opts.input_paths())
}

fn cmd_kb_build(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let ex_dir = opts
        .exercises
        .as_deref()
        .ok_or_else(|| "`cadl kb-build` requires --exercises <dir>".to_owned())?;
    let exercises = load_exercises_from_dir(ex_dir).map_err(|err| err.to_string())?;
    let feedback = match opts.feedback.as_deref() {
        Some(path) => Some(read_feedback_ledger(path).map_err(|err| err.to_string())?),
        None => None,
    };
    let kb =
        compile_knowledge_base(&exercises, feedback.as_ref()).map_err(|err| err.to_string())?;
    let json = canonical_json_pretty(&kb).map_err(|err| err.to_string())?;
    write_output(opts.out.as_ref(), &json, &opts.input_paths())
}

fn cmd_feedback(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let kb_path = opts
        .kb
        .as_deref()
        .ok_or_else(|| "`cadl feedback` requires --kb <kb.json>".to_owned())?;
    let ledger_path = opts
        .ledger
        .as_deref()
        .ok_or_else(|| "`cadl feedback` requires --ledger <feedback.json>".to_owned())?;
    let mut kb = read_knowledge_base(kb_path).map_err(|err| err.to_string())?;
    let ledger = read_feedback_ledger(ledger_path).map_err(|err| err.to_string())?;
    apply_feedback_to_kb(&mut kb, &ledger).map_err(|err| err.to_string())?;
    let json = canonical_json_pretty(&kb).map_err(|err| err.to_string())?;
    write_output(opts.out.as_ref(), &json, &opts.input_paths())
}

fn load_optional_kb(path: Option<&Path>) -> Result<KnowledgeBaseDto, String> {
    match path {
        Some(p) => read_knowledge_base(p).map_err(|err| err.to_string()),
        None => Ok(KnowledgeBaseDto::empty()),
    }
}

fn blank_metric_dxf() -> &'static str {
    "0\nSECTION\n2\nHEADER\n9\n$ACADVER\n1\nAC1032\n9\n$INSUNITS\n70\n4\n9\n$MEASUREMENT\n70\n1\n0\nENDSEC\n0\nSECTION\n2\nENTITIES\n0\nENDSEC\n0\nEOF\n"
}

fn lower_plan_to_bridge_steps(
    plan: &CandidatePlanDto,
    target_scene: &GeometrySceneDto,
) -> Result<Vec<PlanCommandStepDto>, String> {
    let mut handle_to_entity: std::collections::BTreeMap<&str, &cadl_analysis::EntitySummaryDto> =
        std::collections::BTreeMap::new();
    for ent in &target_scene.entities {
        if let Some(h) = ent.handle.as_deref() {
            handle_to_entity.insert(h, ent);
        }
    }
    let mut handle_to_op: std::collections::BTreeMap<&str, usize> =
        std::collections::BTreeMap::new();
    for s in &plan.steps {
        for h in &s.target_handles {
            handle_to_op.entry(h.as_str()).or_insert(s.op_index);
        }
    }
    let mut out = Vec::with_capacity(plan.steps.len());
    for op in &plan.steps {
        let sid = format!("step-{:03}", op.op_index + 1);
        let inputs = match &op.params {
            PlannedOpParams::SetUcs { origin, angle_deg } => vec![
                "mode=origin".to_owned(),
                format!("origin={},{}", origin.x, origin.y),
                format!("angle_deg={angle_deg}"),
            ],
            PlannedOpParams::ResetUcsWorld => vec!["mode=world".to_owned()],
            PlannedOpParams::Line { start, end } => vec![
                format!("layer={}", op.layer),
                format!("start={},{}", start.x, start.y),
                format!("end={},{}", end.x, end.y),
            ],
            PlannedOpParams::Rectang { corner0, corner1 } => vec![
                format!("layer={}", op.layer),
                format!("corner0={},{}", corner0.x, corner0.y),
                format!("corner1={},{}", corner1.x, corner1.y),
            ],
            PlannedOpParams::Polyline { vertices, closed } => {
                let encoded = vertices
                    .iter()
                    .map(|v| format!("{},{},{}", v.x, v.y, v.bulge))
                    .collect::<Vec<_>>()
                    .join(";");
                vec![
                    format!("layer={}", op.layer),
                    format!("closed={closed}"),
                    format!("vertices={encoded}"),
                ]
            }
            PlannedOpParams::Circle { center, radius } => vec![
                format!("layer={}", op.layer),
                format!("center={},{}", center.x, center.y),
                format!("radius={radius}"),
            ],
            PlannedOpParams::Arc {
                center,
                radius,
                start_deg,
                end_deg,
            } => vec![
                format!("layer={}", op.layer),
                format!("center={},{}", center.x, center.y),
                format!("radius={radius}"),
                format!("start_deg={start_deg}"),
                format!("end_deg={end_deg}"),
            ],
            PlannedOpParams::Offset {
                source_op_index,
                distance,
                target_start,
                target_end,
            } => {
                let mid_x = (target_start.x + target_end.x) * 0.5;
                let mid_y = (target_start.y + target_end.y) * 0.5;
                vec![
                    format!("source=step-{:03}", source_op_index + 1),
                    format!("distance={distance}"),
                    format!("side_point={mid_x},{mid_y}"),
                ]
            }
            PlannedOpParams::Mirror {
                source_op_indices,
                axis_p1,
                axis_p2,
            } => {
                let refs = source_op_indices
                    .iter()
                    .map(|i| format!("step-{:03}", i + 1))
                    .collect::<Vec<_>>()
                    .join(",");
                vec![
                    format!("source={refs}"),
                    format!("axis_p1={},{}", axis_p1.x, axis_p1.y),
                    format!("axis_p2={},{}", axis_p2.x, axis_p2.y),
                ]
            }
            PlannedOpParams::Fillet {
                target_op_indices,
                radius,
                ..
            } => {
                let refs = target_op_indices
                    .iter()
                    .map(|i| format!("step-{:03}", i + 1))
                    .collect::<Vec<_>>()
                    .join(",");
                vec![format!("target={refs}"), format!("radius={radius}")]
            }
            PlannedOpParams::Chamfer {
                target_op_indices,
                dist_a,
                dist_b,
                ..
            } => {
                let refs = target_op_indices
                    .iter()
                    .map(|i| format!("step-{:03}", i + 1))
                    .collect::<Vec<_>>()
                    .join(",");
                vec![
                    format!("target={refs}"),
                    format!("dist_a={dist_a}"),
                    format!("dist_b={dist_b}"),
                ]
            }
            PlannedOpParams::PolarArray {
                source_op_index,
                center,
                count,
                step_deg,
            } => vec![
                format!("source=step-{:03}", source_op_index + 1),
                format!("center={},{}", center.x, center.y),
                format!("count={count}"),
                format!("step_deg={step_deg}"),
            ],
            PlannedOpParams::LinearArray {
                source_op_index,
                count,
                step_vec,
            } => vec![
                format!("source=step-{:03}", source_op_index + 1),
                "rows=1".to_owned(),
                format!("cols={count}"),
                format!("row_spacing={}", step_vec.y),
                format!("col_spacing={}", step_vec.x),
            ],
            PlannedOpParams::InsertBlock {
                block_name,
                position,
                scale,
                rotation_deg,
            } => vec![
                format!("layer={}", op.layer),
                format!("block={block_name}"),
                format!("position={},{}", position.x, position.y),
                format!("scale={scale}"),
                format!("rotation_deg={rotation_deg}"),
            ],
            PlannedOpParams::Hatch {
                pattern_name,
                boundary_op_indices,
                ..
            } => {
                // Prefer exact source_handles stored on the target HATCH entity when available,
                // because planner dependencies may include all prior geometry rather than only the loop.
                let mut exact_refs: Vec<usize> = Vec::new();
                for th in &op.target_handles {
                    if let Some(ent) = handle_to_entity.get(th.as_str())
                        && let Some(paths) = ent.hatch_paths.as_deref()
                    {
                        for hp in paths {
                            for sh in &hp.source_handles {
                                if let Some(&src_idx) = handle_to_op.get(sh.as_str())
                                    && src_idx < op.op_index
                                    && !exact_refs.contains(&src_idx)
                                {
                                    exact_refs.push(src_idx);
                                }
                            }
                        }
                    }
                }
                let chosen = if !exact_refs.is_empty() {
                    exact_refs
                } else {
                    // Never forward open LINE/ARC dependencies into AutoCAD Hatch.AppendLoop.
                    boundary_op_indices
                        .iter()
                        .copied()
                        .filter(|&bi| {
                            plan.steps.get(bi).is_some_and(|s| {
                                matches!(
                                    s.params,
                                    PlannedOpParams::Rectang { .. }
                                        | PlannedOpParams::Polyline { closed: true, .. }
                                )
                            })
                        })
                        .collect()
                };
                if chosen.is_empty() {
                    return Err(format!(
                        "HATCH op '{sid}' lacks associative source_handles or a closed loop boundary"
                    ));
                }
                let refs = chosen
                    .iter()
                    .map(|i| format!("step-{:03}", i + 1))
                    .collect::<Vec<_>>()
                    .join(",");
                let mut h_inputs = vec![
                    format!("layer={}", op.layer),
                    format!("pattern={}", pattern_name.as_deref().unwrap_or("ANSI31")),
                    format!("boundary={refs}"),
                ];
                if let Some(ent) = op
                    .target_handles
                    .first()
                    .and_then(|th| handle_to_entity.get(th.as_str()))
                {
                    if let Some(sc) = ent.hatch_scale
                        && sc.is_finite()
                        && sc > 0.0
                    {
                        h_inputs.push(format!("scale={sc}"));
                    }
                    if let Some(ang) = ent.hatch_angle_deg
                        && ang.is_finite()
                    {
                        h_inputs.push(format!("angle_deg={ang}"));
                    }
                }
                h_inputs
            }
            PlannedOpParams::Dimension {
                first_point,
                second_point,
                ..
            } => {
                let detail = op
                    .target_handles
                    .first()
                    .and_then(|th| handle_to_entity.get(th.as_str()))
                    .and_then(|e| match &e.detail {
                        Some(cadl_analysis::EntityGeometryDetailDto::DimensionAnchors {
                            def_point,
                            third_point,
                            text_midpoint,
                            ..
                        }) => Some((def_point, third_point, text_midpoint)),
                        _ => None,
                    });
                if op.command == "DIMRADIUS" {
                    let Some((Some(center), Some(chord), text_mid)) = detail else {
                        return Err(format!(
                            "DIMRADIUS op '{sid}' lacks def_point/third_point anchor data"
                        ));
                    };
                    let mut d_inputs = vec![
                        format!("layer={}", op.layer),
                        format!("center={},{}", center.x, center.y),
                        format!("chord_point={},{}", chord.x, chord.y),
                    ];
                    if let Some(tm) = text_mid {
                        let len = (tm.x - chord.x).hypot(tm.y - chord.y);
                        if len.is_finite() && len > 1e-6 {
                            d_inputs.push(format!("leader_length={len}"));
                        }
                    }
                    d_inputs
                } else {
                    let fp = first_point.unwrap_or(cadl_analysis::Point2Dto { x: 0.0, y: 0.0 });
                    let sp = second_point.unwrap_or(cadl_analysis::Point2Dto { x: 10.0, y: 0.0 });
                    let mut d_inputs = vec![
                        format!("layer={}", op.layer),
                        format!("p1={},{}", fp.x, fp.y),
                        format!("p2={},{}", sp.x, sp.y),
                    ];
                    if let Some((Some(dp), _, _)) = detail {
                        d_inputs.push(format!("dim_line={},{}", dp.x, dp.y));
                    }
                    d_inputs
                }
            }
            PlannedOpParams::Text { position, value } => vec![
                format!("layer={}", op.layer),
                format!("text={value}"),
                format!("position={},{}", position.x, position.y),
            ],
            PlannedOpParams::Trim { .. } => {
                return Err(format!(
                    "plan op '{sid}' uses conceptual multi-segment TRIM without a single source handle"
                ));
            }
        };
        out.push(PlanCommandStepDto {
            step_id: sid,
            global_command: format!("_{}", op.command),
            inputs,
        });
    }
    Ok(out)
}

fn verify_plan_accore(
    opts: &ParsedArgs,
    plan: &CandidatePlanDto,
    target_scene: &GeometrySceneDto,
) -> Result<serde_json::Value, String> {
    let accore = opts
        .accore
        .as_deref()
        .ok_or_else(|| "--verify-accore requires --accore <accoreconsole.exe>".to_owned())?;
    let dll = opts
        .dll
        .as_deref()
        .ok_or_else(|| "--verify-accore requires --dll <Cadl.Autocad.Core.dll>".to_owned())?;
    let work_dir = opts
        .work_dir
        .as_deref()
        .ok_or_else(|| "--verify-accore requires --work-dir <dir>".to_owned())?;
    let timeout_secs = opts.timeout.unwrap_or(60);
    if !(1..=600).contains(&timeout_secs) {
        return Err(format!("--timeout must be in 1..=600 (got {timeout_secs})"));
    }
    let steps = lower_plan_to_bridge_steps(plan, target_scene)?;
    let base_id = format!("verify_{}", plan.plan_id);
    // Validate explicit --job-id before staging verify_blank_{job_id}.dxf inside work_dir.
    if let Some(id) = opts.job_id.as_deref() {
        validate_safe_segment(id, "job_id").map_err(|err| err.to_string())?;
    }
    fs::create_dir_all(work_dir)
        .map_err(|err| format!("failed to create work-dir '{}': {err}", work_dir.display()))?;
    let qual = AccoreSupervisor::qualify_runtime(accore, dll).map_err(|err| err.to_string())?;
    if !qual.qualified {
        return Err(qual
            .reason
            .unwrap_or_else(|| "runtime qualification failed".to_owned()));
    }
    let supervisor = AccoreSupervisor::from_qualification(work_dir.to_path_buf(), qual)
        .map_err(|err| err.to_string())?;
    let executor = ProcessAccoreExecutor {
        accore_executable: accore.to_path_buf(),
    };
    let max_attempts = if opts.job_id.is_some() { 1 } else { 8 };
    let mut run_pair = None;
    for _ in 0..max_attempts {
        let job_id = resolve_job_id(opts.job_id.as_deref(), work_dir, &base_id)?;
        let blank_path = work_dir.join(format!("verify_blank_{job_id}.dxf"));
        write_atomic(&blank_path, blank_metric_dxf().as_bytes())
            .map_err(|err| format!("failed to stage blank input DXF: {err}"))?;
        let req = RunJobRequest {
            job_id,
            source_drawing: blank_path.clone(),
            operation: HeadlessOperation::ExecutePlanSteps,
            output_file_name: "verified.dxf".to_owned(),
            timeout_secs,
            steps: steps.clone(),
        };
        let run_res = supervisor.run_job(&req, &executor);
        let _ = fs::remove_file(&blank_path);
        match run_res {
            Ok(pair) => {
                run_pair = Some(pair);
                break;
            }
            Err(BridgeError::JobDirectoryExists { .. }) if opts.job_id.is_none() => continue,
            Err(err) => return Err(err.to_string()),
        }
    }
    let (job_dir, receipt) = run_pair.ok_or_else(|| {
        format!(
            "failed to claim a unique verification job directory under '{}'",
            work_dir.display()
        )
    })?;
    if receipt.status != ReceiptStatus::Done {
        let detail = receipt
            .error
            .as_ref()
            .map(|e| format!("{}: {}", e.code, e.message))
            .unwrap_or_else(|| format!("{:?}", receipt.status));
        return Err(format!(
            "accoreconsole verification job '{}' failed: {detail}",
            receipt.job_id
        ));
    }
    let out_name = receipt
        .output_file_name
        .as_deref()
        .unwrap_or("verified.dxf");
    let executed_scene = analyze_dxf_path(&job_dir.path().join(out_name), false)?;
    let executed_sim = scene_to_sim_entities(&executed_scene);
    let locus_report = validate_plan_against_scene(
        target_scene,
        &plan.steps,
        &executed_sim,
        plan.validation.tolerance_used,
    );
    Ok(serde_json::json!({
        "accoreconsole_verified": locus_report.exact_match,
        "plan_id": plan.plan_id,
        "job_id": receipt.job_id,
        "worker_dll_sha256": receipt.worker_dll_sha256,
        "output_sha256": receipt.output_sha256,
        "target_entity_count": locus_report.target_entity_count,
        "executed_entity_count": executed_scene.entities.len(),
        "matched_entity_count": locus_report.matched_entity_count,
        "missing_target_indices": locus_report.missing_target_indices,
        "extra_executed_count": locus_report.extra_simulated_count,
        "tolerance_used": locus_report.tolerance_used,
        "details": locus_report.details,
    }))
}

fn summarize_trace_commands(
    events: &[cadl_trace::TraceEventEnvelopeDto],
) -> ObservedWorkflowSummaryDto {
    let s = cadl_trace::summarize_trace_commands(events);
    ObservedWorkflowSummaryDto {
        source_kind: "observed_trace".to_owned(),
        command_counts: s.command_counts,
        cancelled_count: s.cancelled_count,
        undo_count: s.undo_count,
    }
}

fn cmd_plan(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let scene = resolve_optional_scene(&opts)?.ok_or_else(|| {
        "`cadl plan` requires either --dxf <path> or --scene <scene.json>".to_owned()
    })?;
    let kb = load_optional_kb(opts.kb.as_deref())?;
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let json = if opts.verify_accore {
        let top = plan_set
            .plans
            .first()
            .ok_or_else(|| "no candidate plan available to verify".to_owned())?;
        let ver = verify_plan_accore(&opts, top, &scene)?;
        let mut root = serde_json::to_value(&plan_set)
            .map_err(|err| format!("plan serialization failed: {err}"))?;
        if let Some(obj) = root.as_object_mut() {
            obj.insert("accore_verification".to_owned(), ver);
        }
        canonical_json_pretty(&root).map_err(|err| err.to_string())?
    } else {
        canonical_json_pretty(&plan_set).map_err(|err| err.to_string())?
    };
    write_output(opts.out.as_ref(), &json, &opts.input_paths())
}

fn cmd_teach(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let inputs = opts.input_paths();
    let scene = resolve_optional_scene(&opts)?.ok_or_else(|| {
        "`cadl teach` requires either --dxf <path> or --scene <scene.json>".to_owned()
    })?;
    let kb = load_optional_kb(opts.kb.as_deref())?;
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let accore_note = if opts.verify_accore {
        let top = plan_set
            .plans
            .first()
            .ok_or_else(|| "no candidate plan available to verify".to_owned())?;
        let ver = verify_plan_accore(&opts, top, &scene)?;
        let ok = ver["accoreconsole_verified"].as_bool().unwrap_or(false);
        let sha = ver["worker_dll_sha256"].as_str().unwrap_or("");
        Some(if ok {
            format!(
                "\n> **AutoCAD Core Console Verification:** `PASS` (entity type/count parity on blank `AC1032`, `Core.dll` `{sha}`)\n"
            )
        } else {
            format!(
                "\n> **AutoCAD Core Console Verification:** `MISMATCH` (`Core.dll` `{sha}`, target={} vs executed={})\n",
                ver["target_entity_count"], ver["executed_entity_count"]
            )
        })
    } else {
        None
    };
    let process = plan_set.to_reconstructed_process(None);
    let (title, subtitle) = default_guide_title_and_subtitle(&scene, opts.title.clone());
    let lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: Some(title),
            subtitle: Some(subtitle),
        },
    );
    if let Some(json_path) = opts.lesson_json.as_ref() {
        let json = canonical_json_pretty(&lesson).map_err(|err| err.to_string())?;
        write_output(Some(json_path), &json, &inputs)?;
    }
    let mut md = render_markdown(&lesson, &MarkdownOptions::default());
    if let Some(note) = accore_note {
        md.push_str(&note);
    }
    write_output(opts.out.as_ref(), &md, &inputs)
}

fn cmd_evaluate(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let target_scene = resolve_optional_scene(&opts)?.ok_or_else(|| {
        "`cadl evaluate` requires target --dxf <path> or --scene <scene.json>".to_owned()
    })?;
    let observed = match (opts.log.as_deref(), opts.trace.as_deref()) {
        (Some(_), Some(_)) => {
            return Err("pass either --log <path> or --trace <events.jsonl>, not both".to_owned());
        }
        (Some(log_path), None) => {
            let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
                .map_err(|e| e.to_string())?;
            let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
            let process = reconstruct_process(
                transcript.as_dto(),
                Some(&target_scene),
                &ReconstructOptions::default(),
            );
            summarize_process_commands(&process)
        }
        (None, Some(trace_path)) => {
            let events = read_trace_jsonl(trace_path).map_err(|err| err.to_string())?;
            let _ = TraceTimeline::replay(&events).map_err(|err| err.to_string())?;
            summarize_trace_commands(&events)
        }
        (None, None) => {
            return Err(
                "`cadl evaluate` requires either --log <path> or --trace <events.jsonl>".to_owned(),
            );
        }
    };
    let student_scene = match (opts.student_dxf.as_deref(), opts.student_scene.as_deref()) {
        (Some(_), Some(_)) => {
            return Err(
                "pass either --student-dxf <path> or --student-scene <json>, not both".to_owned(),
            );
        }
        (Some(p), None) => Some(analyze_dxf_path(p, opts.allow_win1252)?),
        (None, Some(p)) => Some(load_scene_path(p)?),
        (None, None) => None,
    };
    let kb = load_optional_kb(opts.kb.as_deref())?;
    let plan_set = plan_construction(&target_scene, &kb, &PlanOptions::default());
    let eval =
        evaluate_student_workflow(&target_scene, &plan_set, &observed, student_scene.as_ref());
    let json = canonical_json_pretty(&eval).map_err(|err| err.to_string())?;
    write_output(opts.out.as_ref(), &json, &opts.input_paths())
}

fn cmd_reconstruct(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let log_path = opts
        .log
        .as_ref()
        .ok_or_else(|| "`cadl reconstruct` requires --log <path>".to_owned())?;
    let scene = resolve_optional_scene(&opts)?;
    let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let json = serde_json::to_string_pretty(&process)
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &opts.input_paths())
}

fn cmd_export_md(args: &[String]) -> Result<(), String> {
    cmd_export_doc(args, false)
}

fn cmd_export_html(args: &[String]) -> Result<(), String> {
    cmd_export_doc(args, true)
}

fn cmd_export_doc(args: &[String], as_html: bool) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let inputs = opts.input_paths();
    let cmd_name = if as_html { "export-html" } else { "export-md" };
    let log_path = opts
        .log
        .as_ref()
        .ok_or_else(|| format!("`cadl {cmd_name}` requires --log <path>"))?;
    let scene = resolve_optional_scene(&opts)?;
    let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: opts.title.clone(),
            ..LessonBuildOptions::default()
        },
    );
    if let Some(json_path) = opts.lesson_json.as_ref() {
        let json = serde_json::to_string_pretty(&lesson)
            .map_err(|err| format!("lesson serialization failed: {err}"))?;
        write_output(Some(json_path), &format!("{json}\n"), &inputs)?;
    }
    let rendered = if as_html {
        render_html(&lesson, scene.as_ref(), &HtmlOptions::default())
    } else {
        render_markdown(&lesson, &MarkdownOptions::default())
    };
    write_output(opts.out.as_ref(), &rendered, &inputs)
}

fn cmd_coach_plan(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let inputs = opts.input_paths();
    let scene = resolve_optional_scene(&opts)?;
    let plan = if let Some(log_path) = opts.log.as_deref() {
        let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
            .map_err(|e| e.to_string())?;
        let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
        let process = reconstruct_process(
            transcript.as_dto(),
            scene.as_ref(),
            &ReconstructOptions::default(),
        );
        coach::build_coach_plan(&process, opts.title.clone())
    } else if let Some(target_scene) = scene {
        let kb = load_optional_kb(opts.kb.as_deref())?;
        let plan_set = plan_construction(&target_scene, &kb, &PlanOptions::default());
        let process = plan_set.to_reconstructed_process(None);
        let (default_title, _) =
            default_guide_title_and_subtitle(&target_scene, opts.title.clone());
        coach::build_coach_plan(&process, Some(default_title))
    } else {
        return Err(
            "`cadl coach-plan` requires --log <path> or unseen --dxf <path> / --scene <scene.json>"
                .to_owned(),
        );
    };
    let json = serde_json::to_string_pretty(&plan)
        .map_err(|err| format!("coach plan serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"), &inputs)
}

fn load_coach_plan(path: &Path) -> Result<coach::CoachPlanDto, String> {
    let text = fs::read_to_string(path)
        .map_err(|err| format!("failed to read coach plan '{}': {err}", path.display()))?;
    let plan: coach::CoachPlanDto = serde_json::from_str(&text)
        .map_err(|err| format!("invalid coach plan '{}': {err}", path.display()))?;
    if plan.schema != coach::COACH_PLAN_SCHEMA_ID {
        return Err(format!(
            "unsupported coach plan schema '{}'; expected '{}'",
            plan.schema,
            coach::COACH_PLAN_SCHEMA_ID
        ));
    }
    Ok(plan)
}

fn cmd_coach_verify(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let plan_path = opts
        .plan
        .as_deref()
        .ok_or_else(|| "`cadl coach-verify` requires --plan <plan.json>".to_owned())?;
    let events_path = opts
        .events
        .as_deref()
        .ok_or_else(|| "`cadl coach-verify` requires --events <events.jsonl>".to_owned())?;
    let plan = load_coach_plan(plan_path)?;
    let events_text = fs::read_to_string(events_path)
        .map_err(|err| format!("failed to read events '{}': {err}", events_path.display()))?;
    let feedback_jsonl = coach::replay_events_jsonl(&plan, &events_text)?;
    write_output(opts.out.as_ref(), &feedback_jsonl, &opts.input_paths())
}

fn cmd_coach_stdio(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let plan_path = opts
        .plan
        .ok_or_else(|| "`cadl coach-stdio` requires --plan <plan.json>".to_owned())?;
    let plan = load_coach_plan(&plan_path)?;
    coach::run_stdio_loop(&plan)
}
