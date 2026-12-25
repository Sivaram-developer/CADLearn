# CADLearn (CADL) Workspace Agent Rules

## 1. Deterministic, AI-Free Core Invariants
- **Pure-Rust Learning & Reasoning (`crates/`):** All command/trace reconstruction, geometric feature-graph extraction, defect detection, dependency-DAG construction, motif mining, reverse-construction planning, error detection, and feedback folding MUST reside in pure Rust under `crates/` with `#![forbid(unsafe_code)]`, `unwrap_used = "warn"`, and `float_cmp = "warn"`.
- **Zero AI / Zero Hidden Weights in the Learning Engine:** The CAD learning engine is strictly deterministic and AI-free. Never introduce LLM calls, neural weights, random seeds, wall-clock timestamps, or `HashMap` iteration order into `cadl-analysis`, `cadl-trace`, `cadl-reconstruct`, `cadl-knowledge`, `cadl-planner`, or `cadl-docgen` outputs. Use `BTreeMap` and `serde_json` (`float_roundtrip`) so identical inputs + Knowledge Base (`cadl.knowledge.kb`) always emit byte-identical JSON.
- **Zero Python Runtime Dependency:** Do not add Python sidecars, `ezdxf` scripts, or `pywin32` bridges. Borrow architectural patterns (atomic job receipts, tool categorization) directly in Rust and modern .NET.
- **Hard Dependency Direction:** Nothing in `crates/` may link against `apps/`, `integrations/`, AutoCAD `.NET` SDK assemblies, MCP transport crates, AI/LLM clients, or UI frameworks. Existing `.LOG` + ASCII `.DXF` pipelines (`cadl-ingest`, `cadl-log-parser`, `CivKitDxfAnalyzer`) remain first-class supported inputs across AutoCAD 2024–2027 alongside `.jsonl` traces and `.DWG` headless jobs.

## 2. Replaceable MCP & Verified Multi-Target `.NET` AutoCAD Bridge
- **MCP as Transport Only (`crates/cadl-mcp`):** Keep MCP strictly as a replaceable stdio JSON-RPC communication adapter calling library crates. Never embed domain reasoning, motif rules, or geometric math inside MCP handlers.
- **Verified AutoCAD CLR Matrix (`acad.exe` and `accoreconsole.exe`):**
  - AutoCAD `2024` (`R24.3`): `.NET Framework 4.8` (`.LOG` / ASCII `.DXF` ingestion supported independently; excluded from modern `.NET` plugin targets).
  - AutoCAD `2025` (`R25.0`) and `2026.0`–`2026.1.1` (`R25.1`): **`.NET 8`** (`net8.0-windows`).
  - AutoCAD `2026.1.2+` (`R25.1` mid-cycle update ahead of `.NET 8` EOL on 2026-11-10) and AutoCAD `2027` (`R26.0`): **`.NET 10`** (`net10.0-windows`, binary-incompatible with `net8.0` assemblies).
  - Always verify the host executable's `.runtimeconfig.json` / `AutoCAD.NET` version before loading a bridge DLL; never mix `net8.0` and `net10.0` binaries across host CLR major versions.
- **Two-Assembly Split (`integrations/autocad/`):**
  - `Cadl.Autocad.Core` references **only** `AcCoreMgd.dll` and `AcDbMgd.dll` (`<Private>false</Private>`) so it loads cleanly in both headless `accoreconsole.exe` and live `acad.exe`.
  - `Cadl.Autocad.Live` references `Cadl.Autocad.Core` + `AcMgd.dll` strictly for passive human interaction observation and UI hooks. Keep all C# code devoid of planning or coaching heuristics so logic is testable in headless Rust CI.

## 3. Strict Live vs. Headless Execution Separation & Atomic Receipts
- **Never Mix Modes:** Live AutoCAD human observation (`acad.exe` + `Cadl.Autocad.Live`) and headless drawing inspection/validation (`accoreconsole.exe` + `Cadl.Autocad.Core` supervised by `crates/cadl-bridge`) are separate execution modes. Never steal foreground window focus, inject synthetic keystrokes into a user's open AutoCAD session, or open a user's live working `.DWG` in `accoreconsole.exe`.
- **Disposable Working Copies & Atomic NTFS Receipts:** Every headless `accoreconsole.exe` job must copy input drawings into a fresh isolated job directory and follow atomic same-directory rename transitions (`job.ready.json` -> `job.claimed.json` -> `receipt.done.json` or `receipt.failed.json`) with worker DLL SHA-256 verification and explicit process timeout cleanup.

## 4. Epistemic Transparency & Verification
- Every emitted step, parameter, defect, and teaching rationale must carry explicit provenance (`observed_log`, `observed_trace`, `established_geometry`, `verified_synthetic_plan`, `inferred`, `unverified_synthetic_fallback`, or `unknown`). Never silently fabricate commands, coordinates, units, handles, or geometric claims; surface residual/ambiguous geometry in `gaps[]` or `diagnostics[]`.
- Before completing any Rust change, verify:
  `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace`.
