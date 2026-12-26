//! `cadl-mcp` stdio server binary entry point.
//!
//! Licensed under the Apache License, Version 2.0.

use std::env;
use std::io;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use cadl_bridge::{BridgeError, HeadlessJobDto, JobDirectory, JobExecutor, ProcessAccoreExecutor};
use cadl_mcp::{McpRuntimeConfig, McpService, serve_reader_writer};

const USAGE: &str = "\
cadl-mcp — CADLearn replaceable pure-Rust stdio MCP server

USAGE:
  cadl-mcp [--workspace-root <dir>] [--accore <accoreconsole.exe>] [--worker-dll <Cadl.Autocad.Core.dll>]
  cadl-mcp --help | --version
";

/// Safe fallback executor when no `accoreconsole.exe` path is configured at startup.
struct UnconfiguredExecutor;

impl JobExecutor for UnconfiguredExecutor {
    fn execute(
        &self,
        _job_dir: &JobDirectory,
        _job: &HeadlessJobDto,
        _timeout: std::time::Duration,
    ) -> Result<(), BridgeError> {
        Err(BridgeError::InvalidField {
            detail: "accoreconsole.exe path is not configured on this cadl-mcp server".to_owned(),
        })
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let mut cfg = match parse_args(&args) {
        Ok(Some(c)) => c,
        Ok(None) => return ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            return ExitCode::FAILURE;
        }
    };

    let executor: Arc<dyn JobExecutor> = match &cfg.default_accore_path {
        Some(accore) => {
            if cfg.default_worker_dll_path.is_none() || cfg.default_workspace_root.is_none() {
                eprintln!(
                    "error: '--accore' requires both '--worker-dll' and '--workspace-root' so execution paths remain server-pinned"
                );
                return ExitCode::FAILURE;
            }
            cfg.execution_disabled = false;
            Arc::new(ProcessAccoreExecutor {
                accore_executable: accore.clone(),
            })
        }
        None => {
            cfg.execution_disabled = true;
            Arc::new(UnconfiguredExecutor)
        }
    };
    let service = McpService::new(cfg, executor);
    let stdin = io::stdin();
    let stdout = io::stdout();
    if let Err(err) = serve_reader_writer(&service, stdin.lock(), stdout.lock()) {
        eprintln!("error: stdio transport failure: {err}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn parse_args(args: &[String]) -> Result<Option<McpRuntimeConfig>, String> {
    let mut cfg = McpRuntimeConfig::default();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return Ok(None);
            }
            "-V" | "--version" => {
                println!("cadl-mcp {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--workspace-root" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after '--workspace-root'".to_owned())?;
                cfg.default_workspace_root = Some(PathBuf::from(v));
            }
            "--accore" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after '--accore'".to_owned())?;
                cfg.default_accore_path = Some(PathBuf::from(v));
            }
            "--worker-dll" => {
                i += 1;
                let v = args
                    .get(i)
                    .ok_or_else(|| "missing value after '--worker-dll'".to_owned())?;
                cfg.default_worker_dll_path = Some(PathBuf::from(v));
            }
            other => return Err(format!("unrecognized flag '{other}'")),
        }
        i += 1;
    }
    Ok(Some(cfg))
}
