# CADLearn (CADL) — Deterministic AutoCAD Learning Engine, MCP Server & Process Explainer

[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

CADL is a deterministic, pure-Rust AutoCAD learning engine that combines **geometry/feature/defect analysis**, **live AutoCAD observation traces**, **isolated headless AutoCAD execution**, **compiled workflow knowledge bases**, **reverse-construction planning**, a **replaceable stdio MCP server (`cadl-mcp`)**, and **command-log lesson generation**. It distinguishes explicitly between **observed command-log evidence**, **observed live reactor traces**, **established DXF geometry**, **verified synthetic plans**, **heuristic inferences**, **unverified synthetic fallbacks**, and **unknown/missing information**.

## Strategic Direction

`main` now consolidates the `autocad_mcp_learning_engine` architecture alongside the Phase 1B/2 core engine and desktop studio:

1. **Deterministic Core Engine (`crates/`):** Analysis (`cadl-analysis`: geometry scene `1.1.0`, feature graph, defect detector, scene diff), live observation traces (`cadl-trace`), multi-target AutoCAD bridge (`cadl-bridge`), knowledge base compilation (`cadl-knowledge`), 2D construction planning (`cadl-planner`), command-log ingestion/parsing/reconstruction (`cadl-ingest`, `cadl-log-parser`, `cadl-reconstruct`), offline explainer boundary (`cadl-explainer`), lesson IR & MD/HTML/SVG export (`cadl-docgen`), and the `cadl` CLI (`cadl-cli`).
2. **Replaceable MCP Transport (`crates/cadl-mcp`):** Pure-Rust newline-delimited JSON-RPC 2.0 stdio MCP server exposing 15 tools (including `cadl_extract_scene`, `cadl_convert_dwg_to_dxf`, and `cadl_evaluate_session`) with zero duplicated core logic, strict path pinning, 27 qualified headless ops, and opt-in execution.
3. **AutoCAD .NET Integrations (`integrations/autocad/`):** Multi-target AutoCAD .NET (`net10.0-windows` for AutoCAD `2026.1.2+`/`2027`; `net8.0-windows` for AutoCAD `2025`–`2026.1.1`, C#) headless worker (`Cadl.Autocad.Core`) and live observer (`Cadl.Autocad.Live`) — qualified on AutoCAD `2027` — alongside the thin read-only Guided Coach `PaletteSet` (`CADLearn.AutoCad.csproj`). Independent `.LOG` and ASCII `.DXF` ingestion remains compatible with AutoCAD `2024–2027`.
4. **Desktop Workbench (`apps/desktop/`):** Separate Tauri 2 workspace calling the Rust engine in-process with a zero-build HTML/CSS/ES-module UI across 5 modes (**Plan and teach**, **Log lesson**, **Knowledge base**, **Live trace**, **Host bridge**), shared **2D geometry / Analysis / Raw log / Preview** inspector, and Markdown, standalone HTML, JSON IR, and Print-to-PDF exports.

## Workspace Layout

| Layer | Crate | Role | Status |
| --- | --- | --- | --- |
| 1. Ingestion | `crates/cadl-ingest` | Raw `.LOG`, `.DXF`, asset intake, encoding & SHA-256 provenance (`cadl.ingest.session` `1.0.0`) | Verified |
| 2. Command parsing | `crates/cadl-log-parser` | `CommandLogParser` trait + `AutoCadLogParser`, alias mapping, non-destructive filtering (`cadl.log_parser.transcript` `1.2.0`) | Verified |
| 3. Geometric analysis | `crates/cadl-analysis` (+ vendored `civkit-*`) | Backend-agnostic `GeometrySceneDto` (`1.1.0`), `CivKitDxfAnalyzer`, `FeatureGraphExtractor`, `DefectDetector`, scene diff | Verified (Slice A + Phase 1B) |
| Obs. Live trace | `crates/cadl-trace` | Live AutoCAD event trace DTOs (`cadl.trace.{manifest,event}` `1.0.0`) & deterministic replay with cross-language canonical SHA-256 | Qualified on AutoCAD 2027 |
| IPC. Host bridge | `crates/cadl-bridge` | Isolated job directories, CLR compatibility checks, atomic protocol & `accoreconsole.exe` supervisor | Qualified on AutoCAD 2027 |
| Know. Knowledge base | `crates/cadl-knowledge` | Deterministic workflow DAGs, motif grammar, pitfall catalog, feedback ledger (`cadl.knowledge.{kb,feedback}` `1.0.0`) | Implemented (Slice C) |
| 4. Reconstruction | `crates/cadl-reconstruct` | Deterministic `.LOG` ↔ `.DXF` reconstruction, epistemic tags, match confidence, ambiguity preservation (`1.2.0`) | Verified |
| Plan. Synthetic planner | `crates/cadl-planner` | 2D simulation, target-geometry diffing, deterministic reverse-construction planning (`cadl.planner.result` `1.0.0`) | Implemented (Slice D) |
| 5. Explainer boundary | `crates/cadl-explainer` | Offline-default optional AI/agent trait + numeric anti-fabrication verifier (`1.0.0`) | Implemented (offline default) |
| 6. Lesson generation | `crates/cadl-docgen` | Editable Lesson IR (`1.2.0`), templates (`1.0.0`), Markdown, 2D SVG preview, offline HTML exporters | Verified |
| CLI | `crates/cadl-cli` | `cadl` CLI (`ingest`, `parse-log`, `analyze`, `analyze-dxf`, `trace-replay`, `bridge-qualify`, `extract-scene`, `convert-dwg`, `kb-build`, `feedback`, `plan [--verify-accore]`, `teach [--verify-accore]`, `evaluate`, `reconstruct`, `export-md`, `export-html`, `coach-plan`, `coach-verify`, `coach-stdio`) | Verified |
| MCP | `crates/cadl-mcp` | Replaceable pure-Rust stdio JSON-RPC 2.0 MCP server (15 tools, 27-op allowlist & pinned execution) | Implemented (Slice E + backend completion) |
| Desktop Workbench | `apps/desktop` | Separate Tauri 2 workspace + zero-build 5-mode UI (`Plan and teach`, `Log lesson`, `Knowledge base`, `Live trace`, `Host bridge`, `Analysis` inspector, MD/HTML/JSON/PDF export) | Verified |

## Documentation & Methodology

CADLearn follows a customized **Evidence-Gated Development** workflow (`G1–G7`, Standard profile):

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Engine-first dependency rule, layered architecture & MCP/AutoCAD surfaces
- [docs/ENGINEERING_STANDARDS.md](docs/ENGINEERING_STANDARDS.md) — Epistemic trust rules & verification standards
- [docs/API_DESIGN.md](docs/API_DESIGN.md) — Versioned JSON schemas, CLI contract & `cadl-mcp` contract
- [docs/HOST_QUALIFICATION.md](docs/HOST_QUALIFICATION.md) — Real AutoCAD `2027` (`accoreconsole.exe` & `acad.exe`) qualification evidence
- [docs/EXERCISE_RECORDING_CAMPAIGN.md](docs/EXERCISE_RECORDING_CAMPAIGN.md) — 30-exercise tiered 2D recording plan & Exercise 1 live qualification status
- [docs/CIVKIT_VENDORING.md](docs/CIVKIT_VENDORING.md) — Vendored CivKit crate boundaries & maintenance policy
- [planning/IMPLEMENTATION_PLAN.md](planning/IMPLEMENTATION_PLAN.md) — Phased roadmap & milestones
- [planning/MVP_SCOPE.md](planning/MVP_SCOPE.md) — In-scope items & explicit deferrals
- [planning/ACCEPTANCE_CRITERIA.md](planning/ACCEPTANCE_CRITERIA.md) — `G1–G7` gate checklists
- [planning/REFERENCE_CASES.md](planning/REFERENCE_CASES.md) — Real AutoCAD 2024–2027 benchmark suite
- [CONTRIBUTING.md](CONTRIBUTING.md) — Setup, checks, and contribution workflow

Internal project notes (internal decisions, AI handovers, scratch logs) live locally under gitignored `internal/` and are never pushed to GitHub.

## Verification Commands

```powershell
# Hygiene gates
python scripts/check_fixture_privacy.py
python scripts/check_boundaries.py

# Core engine workspace (including cadl-trace, cadl-bridge, cadl-knowledge, cadl-planner, cadl-mcp)
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Desktop studio (Tauri 2)
cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
