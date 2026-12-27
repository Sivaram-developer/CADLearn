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
    AccoreSupervisor, HeadlessOperation, JobDirectory, JobReceiptDto, ProcessAccoreExecutor,
    ReceiptStatus, RunJobRequest,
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
use cadl_planner::{PlanOptions, default_guide_title_and_subtitle, plan_construction};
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
  cadl plan (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--out <plan.json>]
  cadl teach (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--title <title>] [--out <lesson.md>] [--lesson-json <lesson.json>]
  cadl reconstruct --log <path> [--dxf <path> | --scene <scene.json>] [--allow-win1252] [--no-filter] [--out <json>]
  cadl export-md --log <path> [--dxf <path> | --scene <scene.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <lesson.md>] [--lesson-json <lesson.json>]
  cadl export-html --log <path> [--dxf <path> | --scene <scene.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <lesson.html>] [--lesson-json <lesson.json>]
  cadl coach-plan --log <path> [--dxf <path> | --scene <scene.json>] [--title <title>] [--allow-win1252] [--no-filter] [--out <plan.json>]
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
    let req = RunJobRequest {
        job_id: opts
            .job_id
            .clone()
            .unwrap_or_else(|| default_job_id.to_owned()),
        source_drawing: input.to_path_buf(),
        operation,
        output_file_name: output_file_name.to_owned(),
        timeout_secs,
        steps: Vec::new(),
    };
    let (job_dir, receipt) = supervisor
        .run_job(
            &req,
            &ProcessAccoreExecutor {
                accore_executable: accore.to_path_buf(),
            },
        )
        .map_err(|err| err.to_string())?;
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

fn cmd_plan(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let scene = resolve_optional_scene(&opts)?.ok_or_else(|| {
        "`cadl plan` requires either --dxf <path> or --scene <scene.json>".to_owned()
    })?;
    let kb = load_optional_kb(opts.kb.as_deref())?;
    let plan_set = plan_construction(&scene, &kb, &PlanOptions::default());
    let json = canonical_json_pretty(&plan_set).map_err(|err| err.to_string())?;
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
    let md = render_markdown(&lesson, &MarkdownOptions::default());
    write_output(opts.out.as_ref(), &md, &inputs)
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
    let log_path = opts
        .log
        .as_ref()
        .ok_or_else(|| "`cadl coach-plan` requires --log <path>".to_owned())?;
    let scene = resolve_optional_scene(&opts)?;
    let ingested = ingest_log_file(log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let plan = coach::build_coach_plan(&process, opts.title.clone());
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
