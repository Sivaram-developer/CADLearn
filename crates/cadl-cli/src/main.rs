//! CADL CLI binary (`cadl`) exposing deterministic ingestion, parsing, reconstruction,
//! and no-AI Markdown lesson export.
//!
//! Licensed under the Apache License, Version 2.0.

use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

mod coach;

use cadl_analysis::{CivKitDxfAnalyzer, DxfAnalyzer, GeometrySceneDto};
use cadl_docgen::{
    HtmlOptions, LessonBuildOptions, MarkdownOptions, build_lesson, render_html, render_markdown,
};
use cadl_ingest::{
    IngestOptions, SessionRequest, ingest_dxf_file, ingest_log_file, ingest_session_with_assets,
};
use cadl_log_parser::{CommandRegistry, FilterConfig, ParserOptions, parse_ingested_log};
use cadl_reconstruct::{ReconstructOptions, reconstruct_process};

const USAGE: &str = "\
cadl — CADLearn deterministic AutoCAD command-log and DXF engine CLI

USAGE:
  cadl ingest --log <path> [--dxf <path>] [--allow-win1252] [--out <json>]
  cadl parse-log --log <path> [--allow-win1252] [--no-filter] [--out <json>]
  cadl analyze-dxf --dxf <path> [--out <scene.json>]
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
        "analyze-dxf" => cmd_analyze_dxf(&args[1..]),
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
    plan: Option<PathBuf>,
    events: Option<PathBuf>,
    out: Option<PathBuf>,
    lesson_json: Option<PathBuf>,
    title: Option<String>,
    allow_win1252: bool,
    no_filter: bool,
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
            "--plan" => {
                parsed.plan = Some(PathBuf::from(next_value(args, &mut i, "--plan")?));
            }
            "--events" => {
                parsed.events = Some(PathBuf::from(next_value(args, &mut i, "--events")?));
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

fn write_output(out_path: Option<&PathBuf>, content: &str) -> Result<(), String> {
    if let Some(path) = out_path {
        fs::write(path, content)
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

fn load_optional_scene(
    dxf_path: Option<&PathBuf>,
    scene_path: Option<&PathBuf>,
    allow_win1252: bool,
) -> Result<Option<GeometrySceneDto>, String> {
    if dxf_path.is_some() && scene_path.is_some() {
        return Err("pass either --dxf <path> or --scene <scene.json>, not both".to_owned());
    }
    if let Some(p) = dxf_path {
        let ingested =
            ingest_dxf_file(p, &ingest_options(allow_win1252)).map_err(|e| e.to_string())?;
        let scene = CivKitDxfAnalyzer::default()
            .analyze(&ingested)
            .map_err(|e| e.to_string())?;
        return Ok(Some(scene));
    }
    let Some(p) = scene_path else {
        return Ok(None);
    };
    let text = fs::read_to_string(p)
        .map_err(|err| format!("failed to read scene '{}': {err}", p.display()))?;
    let scene = GeometrySceneDto::from_json_str(&text).map_err(|err| err.to_string())?;
    Ok(Some(scene))
}

fn cmd_analyze_dxf(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let dxf_path = opts
        .dxf
        .ok_or_else(|| "`cadl analyze-dxf` requires --dxf <path>".to_owned())?;
    let ingested = ingest_dxf_file(&dxf_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let scene = CivKitDxfAnalyzer::default()
        .analyze(&ingested)
        .map_err(|e| e.to_string())?;
    let json = scene.to_json_pretty().map_err(|e| e.to_string())?;
    write_output(opts.out.as_ref(), &format!("{json}\n"))
}

fn cmd_ingest(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    if opts.log.is_none() && opts.dxf.is_none() {
        return Err("`cadl ingest` requires at least --log <path> or --dxf <path>".to_owned());
    }
    let req = SessionRequest {
        session_id: "cli_session".to_owned(),
        log_path: opts.log,
        dxf_path: opts.dxf,
        screenshot_paths: Vec::new(),
        metadata_paths: Vec::new(),
    };
    let session = ingest_session_with_assets(&req, &ingest_options(opts.allow_win1252))
        .map_err(|err| err.to_string())?;
    let json = session
        .to_manifest_json()
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"))
}

fn cmd_parse_log(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let log_path = opts
        .log
        .ok_or_else(|| "`cadl parse-log` requires --log <path>".to_owned())?;
    let ingested = ingest_log_file(&log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let json = transcript
        .to_json_pretty()
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"))
}

fn cmd_reconstruct(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let log_path = opts
        .log
        .ok_or_else(|| "`cadl reconstruct` requires --log <path>".to_owned())?;
    let ingested = ingest_log_file(&log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let scene = load_optional_scene(opts.dxf.as_ref(), opts.scene.as_ref(), opts.allow_win1252)?;
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let json = serde_json::to_string_pretty(&process)
        .map_err(|err| format!("serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"))
}

fn cmd_export_md(args: &[String]) -> Result<(), String> {
    cmd_export_doc(args, false)
}

fn cmd_export_html(args: &[String]) -> Result<(), String> {
    cmd_export_doc(args, true)
}

fn cmd_export_doc(args: &[String], as_html: bool) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let cmd_name = if as_html { "export-html" } else { "export-md" };
    let log_path = opts
        .log
        .ok_or_else(|| format!("`cadl {cmd_name}` requires --log <path>"))?;
    let ingested = ingest_log_file(&log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let scene = load_optional_scene(opts.dxf.as_ref(), opts.scene.as_ref(), opts.allow_win1252)?;
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let lesson = build_lesson(
        &process,
        &LessonBuildOptions {
            title: opts.title,
            ..LessonBuildOptions::default()
        },
    );
    if let Some(json_path) = opts.lesson_json.as_ref() {
        let json = serde_json::to_string_pretty(&lesson)
            .map_err(|err| format!("lesson serialization failed: {err}"))?;
        write_output(Some(json_path), &format!("{json}\n"))?;
    }
    let rendered = if as_html {
        render_html(&lesson, scene.as_ref(), &HtmlOptions::default())
    } else {
        render_markdown(&lesson, &MarkdownOptions::default())
    };
    write_output(opts.out.as_ref(), &rendered)
}

fn cmd_coach_plan(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let log_path = opts
        .log
        .ok_or_else(|| "`cadl coach-plan` requires --log <path>".to_owned())?;
    let ingested = ingest_log_file(&log_path, &ingest_options(opts.allow_win1252))
        .map_err(|e| e.to_string())?;
    let transcript = parse_ingested_log(&ingested, &parse_options(opts.no_filter));
    let scene = load_optional_scene(opts.dxf.as_ref(), opts.scene.as_ref(), opts.allow_win1252)?;
    let process = reconstruct_process(
        transcript.as_dto(),
        scene.as_ref(),
        &ReconstructOptions::default(),
    );
    let plan = coach::build_coach_plan(&process, opts.title);
    let json = serde_json::to_string_pretty(&plan)
        .map_err(|err| format!("coach plan serialization failed: {err}"))?;
    write_output(opts.out.as_ref(), &format!("{json}\n"))
}

fn load_coach_plan(path: &PathBuf) -> Result<coach::CoachPlanDto, String> {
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
        .ok_or_else(|| "`cadl coach-verify` requires --plan <plan.json>".to_owned())?;
    let events_path = opts
        .events
        .ok_or_else(|| "`cadl coach-verify` requires --events <events.jsonl>".to_owned())?;
    let plan = load_coach_plan(&plan_path)?;
    let events_text = fs::read_to_string(&events_path)
        .map_err(|err| format!("failed to read events '{}': {err}", events_path.display()))?;
    let feedback_jsonl = coach::replay_events_jsonl(&plan, &events_text)?;
    write_output(opts.out.as_ref(), &feedback_jsonl)
}

fn cmd_coach_stdio(args: &[String]) -> Result<(), String> {
    let opts = parse_flags(args)?;
    let plan_path = opts
        .plan
        .ok_or_else(|| "`cadl coach-stdio` requires --plan <plan.json>".to_owned())?;
    let plan = load_coach_plan(&plan_path)?;
    coach::run_stdio_loop(&plan)
}
