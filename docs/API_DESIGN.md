# CADLearn API & Schema Contracts

Every layer boundary exposes versioned, self-describing JSON DTOs decoupled from internal Rust structs. Consumers (CLI, MCP server, Desktop App, AutoCAD Plugin, or external AI agents) rely exclusively on these contracts.

## 1. Schema Registry

| Layer | Crate | Schema ID | Current Version | Status |
| --- | --- | --- | --- | --- |
| L1 | `cadl-ingest` | `cadl.ingest.session` | `1.0.0` | Implemented |
| L1 (Error) | `cadl-ingest` | `cadl.ingest.error` | `1.0.0` | Implemented |
| L2 | `cadl-log-parser` | `cadl.log_parser.transcript` | `1.2.0` | Implemented (`CommandLogParser` trait + `AutoCadLogParser` + `VerificationStatusDto`, backward-compat `autocad_2027_verified`) |
| L3 | `cadl-analysis` | `cadl.analysis.geometry_scene` | `1.1.0` | Implemented (`CivKitDxfAnalyzer`, flat + rich `detail` fields, backward-compatible with `1.0.0` JSON) |
| L3 | `cadl-analysis` | `cadl.analysis.feature_graph` | `1.0.0` | Slice A Implemented |
| L3 | `cadl-analysis` | `cadl.analysis.defects` | `1.0.0` | Slice A Implemented |
| L3 | `cadl-analysis` / CLI | `cadl.analysis.bundle` | `1.0.0` | Slice A Implemented |
| Obs | `cadl-trace` | `cadl.trace.manifest` | `1.0.0` | Slice B Implemented & AutoCAD 2027 qualified |
| Obs | `cadl-trace` | `cadl.trace.event` | `1.0.0` | Slice B Implemented & AutoCAD 2027 qualified |
| IPC | `cadl-bridge` | `cadl.bridge.job` | `1.0.0` | Slice B Implemented & AutoCAD 2027 qualified |
| IPC | `cadl-bridge` | `cadl.bridge.receipt` | `1.0.0` | Slice B Implemented & AutoCAD 2027 qualified |
| IPC | `cadl-bridge` | `cadl.bridge.qualification` | `1.0.0` | Slice B Implemented & AutoCAD 2027 qualified |
| Know | `cadl-knowledge` | `cadl.knowledge.kb` | `1.0.0` | Slice C Implemented |
| Know | `cadl-knowledge` | `cadl.knowledge.feedback` | `1.0.0` | Slice C Implemented |
| Plan | `cadl-planner` | `cadl.planner.result` | `1.0.0` | Slice D Implemented |
| Plan | `cadl-planner` | `cadl.planner.student_eval` | `1.0.0` | Implemented (student workflow vs synthesized plan + optional geometry diff) |
| L4 | `cadl-reconstruct` | `cadl.reconstruct.process` | `1.2.0` | Implemented (match confidence, candidates, `EXTEND`, undo mismatch guard, synthetic plan provenance, backward-compat `1.0.0`/`1.1.0`) |
| L5 | `cadl-explainer` | `cadl.explainer.step` | `1.0.0` | Implemented (offline-default trait + anti-fabrication verifier; no default HTTP deps) |
| L6 | `cadl-docgen` | `cadl.docgen.lesson` | `1.2.0` | Implemented (per-version verification, match statuses, synthetic-plan provenance & v1.1 HTML/MD parity without bogus `lines 0–0`, optional explanation overlay, SVG) |
| L6 (Template) | `cadl-docgen` | `cadl.docgen.template` | `1.0.0` | Implemented (reusable boilerplate & annotation snippets without session provenance) |
| MCP | `cadl-mcp` | `tools/list` + `tools/call` (15 tools, JSON-RPC 2.0 stdio) | `1.0.0` | Slice E Implemented (replaceable transport, zero core logic; includes `cadl_extract_scene`, `cadl_convert_dwg_to_dxf`, & `cadl_evaluate_session`) |
| Phase 3 (Coach) | `cadl-cli` | `cadl.coach.{plan,event,feedback}` | `1.0.0` | Implemented (pure-Rust replay engine + stdio NDJSON IPC + thin AutoCAD `.NET` plugin) |

## 2. Versioning Policy

- **Patch (`1.0.x`):** Bug fixes or diagnostic wording improvements that do not alter JSON structure or field semantics.
- **Minor (`1.x.0`):** Backward-compatible additive fields or new enum variants (consumers should ignore unknown fields when appropriate).
- **Major (`x.0.0`):** Breaking structural or semantic changes; requires updating affected downstream crates, tests, and this document in the same change.

## 3. Core Cross-Cutting Conventions

- **Serialization:** `serde` + `serde_json` with `float_roundtrip` enabled so floating-point coordinates and measurements round-trip losslessly. Non-finite floats (`NaN`, `±Infinity`) are never serialized; invalid values are rejected or reported as diagnostics.
- **Line Traceability:** All log line numbers (`line_start`, `line_end`, `line_number`) are **1-based, inclusive** matching the original `.LOG` file.
- **Explicit Uncertainty:** Missing values are serialized as `null` or explicit enum variants (`Unknown`, `NotProvided`) — never defaulted to `0`, `"mm"`, or fabricated handles.
- **Determinism:** Maps serialized in DTOs use `BTreeMap` or deterministically sorted `Vec` collections so repeated runs produce identical JSON output.

## 4. `DxfAnalyzer` Plug-In Boundary (Layer 3)

`cadl-analysis` defines:

```rust
pub trait DxfAnalyzer {
    fn backend_name(&self) -> &'static str;
    fn analyze(&self, dxf: &cadl_ingest::IngestedDxf) -> Result<GeometrySceneDto, AnalysisError>;
}
```

- When no DXF backend is linked yet, `NullDxfAnalyzer` returns `AnalysisError::BackendNotConfigured`, and `cadl-reconstruct` operates cleanly in `.LOG`-only mode (`geometry_correlation_status = "not_provided_log_only"`).
- When a DXF reader backend (such as CivKit) is added, it implements `DxfAnalyzer` and populates `GeometrySceneDto` with no changes required to `cadl-ingest`, `cadl-log-parser`, `cadl-reconstruct`, or `cadl-docgen`.

## 5. CLI Contract (`cadl-cli`)

`cadl` writes valid JSON (or Markdown/HTML for `export-md`/`export-html`/`teach`) to `--out <path>` or `stdout`, and human-readable errors to `stderr` with non-zero exit codes on failure:

- `cadl ingest --log <path> [--dxf <path>] [--allow-win1252] [--out <json>]`
- `cadl parse-log --log <path> [--allow-win1252] [--no-filter] [--out <json>]`
- `cadl analyze (--dxf <path> | --scene <scene.json>) [--feature-graph] [--defects] [--all] [--out <json>]`
- `cadl analyze-dxf --dxf <path> [--out <scene.json>]`
- `cadl trace-replay --trace <events.jsonl> [--at-seq <N>] [--out <json>]`
- `cadl bridge-qualify --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> [--out <json>]`
- `cadl extract-scene --input <dwg|dxf> --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> --work-dir <dir> [--job-id <id>] [--timeout <secs>] [--out <scene.json>]`
- `cadl convert-dwg --input <dwg|dxf> --accore <accoreconsole.exe> --dll <Cadl.Autocad.Core.dll> --work-dir <dir> [--job-id <id>] [--timeout <secs>] [--out <out.dxf>]`
- `cadl kb-build --exercises <dir> [--feedback <feedback.json>] [--out <kb.json>]`
- `cadl feedback --kb <kb.json> --ledger <feedback.json> [--out <kb.json>]`
- `cadl plan (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--verify-accore --accore <exe> --dll <dll> --work-dir <dir> [--timeout <secs>]] [--out <plan.json>]`
- `cadl teach (--dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--title <title>] [--verify-accore --accore <exe> --dll <dll> --work-dir <dir> [--timeout <secs>]] [--out <lesson.md>] [--lesson-json <lesson.json>]`
- `cadl evaluate (--dxf <path> | --scene <scene.json>) (--log <path> | --trace <events.jsonl>) [--student-dxf <path> | --student-scene <scene.json>] [--kb <kb.json>] [--out <json>]`
- `cadl reconstruct --log <path> [--dxf <path> | --scene <geometry_scene.json>] [--out <json>]`
- `cadl export-md --log <path> [--dxf <path> | --scene <geometry_scene.json>] [--out <lesson.md>] [--lesson-json <lesson.json>]`
- `cadl export-html --log <path> [--dxf <path> | --scene <geometry_scene.json>] [--out <lesson.html>] [--lesson-json <lesson.json>]`
- `cadl coach-plan (--log <path> | --dxf <path> | --scene <scene.json>) [--kb <kb.json>] [--title <title>] [--out <plan.json>]`
- `cadl coach-verify --plan <plan.json> --events <events.jsonl> [--out <feedback.jsonl>]`
- `cadl coach-stdio --plan <plan.json>` (read-only NDJSON stdio IPC for `integrations/autocad/`)

## 6. Replaceable Stdio MCP Server (`cadl-mcp`)

- `cadl-mcp [--workspace-root <dir>] [--accore <accoreconsole.exe>] [--worker-dll <Cadl.Autocad.Core.dll>]`
- Speaks newline-delimited JSON-RPC 2.0 (MCP `2024-11-05` / `2025-03-26`) over stdin/stdout with zero duplicated core logic.
- Without `--accore`, both execution submission and cancellation are disabled (`EXECUTION_DISABLED`) while read-only inspection/planning/teaching tools remain available.
- When `--accore` is supplied, `--worker-dll` and `--workspace-root` are required at startup; all three paths are pinned and cannot be overridden by callers (`EXECUTION_PATH_OVERRIDE_FORBIDDEN`).
- Headless execution allowlist (`cadl-mcp/src/safety.rs`) mirrors all 29 AutoCAD `2027`-qualified pure-`AcDbMgd` commands in `PlanStepExecutor.cs` (`ARC`, `ARRAY`, `ARRAYPATH`, `ARRAYPOLAR`, `ARRAYRECT`, `CHAMFER`, `CIRCLE`, `COPY`, `DIMALIGNED`, `DIMLINEAR`, `DIMRADIUS`, `ERASE`, `EXTEND`, `FILLET`, `HATCH`, `INSERT`, `LAYER`, `LINE`, `MINSERT`, `MIRROR`, `MOVE`, `MTEXT`, `OFFSET`, `PLINE`, `RECTANG`, `ROTATE`, `TEXT`, `TRIM`, `UCS`); `EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS` is now empty.
