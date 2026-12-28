# CADLearn (CADL) — Implementation Plan & Roadmap

CADLearn follows a multi-phase roadmap governed by *Evidence-Gated Development* (`G1–G7`, Standard profile), now centered on the deterministic `autocad_mcp_learning_engine` architecture alongside the verified log explainer and desktop studio. See [ACCEPTANCE_CRITERIA.md](ACCEPTANCE_CRITERIA.md) for gate checklists, [MVP_SCOPE.md](MVP_SCOPE.md) for scope boundaries, and [HOST_QUALIFICATION.md](HOST_QUALIFICATION.md) for real AutoCAD `2027` qualification evidence.

## Milestone Tracker

| Milestone | Phase / Slice | Target Outcome | Status |
| --- | --- | --- | --- |
| **M0 — Baseline & Governance** | Slice 0 | Clean public Apache-2.0 repo, docs, CI, and engineering standards | Verified (`0113d6c`) |
| **M1 — Engine Core (.LOG + Contracts + CLI)** | Phase 1A | `cadl-analysis` contract, `cadl-reconstruct` typed 2D steps + UNDO/cancel + stages, `cadl-docgen` Lesson IR + deterministic Markdown, `cadl-cli` | Verified (`3d91d82`) |
| **M2 — Real AutoCAD Calibration & CivKit Plug-in** | Phase 1B | All 5 real AutoCAD 2027 (`R26.0`) `.LOG` + `.DXF` benchmarks (`s01–s05`) captured, scrubbed & verified; CivKit `MTEXT` fix; `GeometrySceneDto` `1.1.0`, `ReconstructedProcessDto` `1.2.0`; CI privacy & boundary gates | Verified |
| **M3 — AI Strategy Gate** | End of Phase 1 | Evidence-based choice between (a) packed local AI, (b) external agent/MCP integration, or (c) pure deterministic mode | Decided: Deterministic engine + replaceable stdio MCP server (`cadl-mcp`); `cadl-explainer` remains offline-default |
| **M4 — Desktop Workbench** | Phase 2 | Separate Tauri 2 workspace (`apps/desktop/`) covering all 5 engine modes (`Plan and teach`, `Log lesson`, `Knowledge base`, `Live trace`, `Host bridge`) + Light Drafting-Paper `/unslop` UI verified live | Verified |
| **M5 — AutoCAD Learning Engine (Slices A–E)** | `autocad_mcp_learning_engine` | `cadl-analysis` feature graph & defect detector (A), `cadl-trace` + `cadl-bridge` + `Cadl.Autocad.{Core,Live}` qualified on AutoCAD 2027 (B), `cadl-knowledge` (C), `cadl-planner` (D), `cadl-mcp` (E) | Merged to `main` (AutoCAD 2027 qualified; 30-exercise human recording campaign open) |
| **M6 — AutoCAD Guided Coach Plugin** | Phase 3 | Thin AutoCAD .NET (`net10.0-windows` for `2026.1.2+`/`2027`; `net8.0-windows` for `2025`–`2026.1.1`, C#) `PaletteSet` (`integrations/autocad/`) talking to local Rust engine (`cadl coach-stdio`) for live step-by-step read-only coaching | Implemented (Rust replay engine + stdio IPC + thin C# plugin; in-host `NETLOAD` checklist pending AutoCAD host) |

---

## Phase 1 — Core Engine (`crates/`)

### Phase 1A — Deterministic Log Reconstruction, DXF Contract & CLI
1. **`crates/cadl-analysis`:** Backend-agnostic `GeometrySceneDto` (`cadl.analysis.geometry_scene`), `DxfAnalyzer` trait, `NullDxfAnalyzer`, and JSON loader.
2. **`crates/cadl-reconstruct`:** Deterministic `ReconstructedProcessDto` (`cadl.reconstruct.process` `1.2.0`) with typed 2D operations, `UNDO`/`OOPS`/`REDO`/`*Cancel*` tracking, teaching stages, match confidence, ambiguity preservation, and explicit `GapItemDto` diagnostics.
3. **`crates/cadl-docgen`:** Editable `LessonDto` (`cadl.docgen.lesson` `1.2.0`), reusable templates (`1.0.0`), and deterministic Markdown/HTML/SVG renderers.
4. **`crates/cadl-cli`:** Core subcommands (`ingest`, `parse-log`, `analyze`, `analyze-dxf`, `reconstruct`, `export-md`, `export-html`).

### Phase 1B — Real AutoCAD Captures, CivKit Integration & G5 Verification
1. Scrubbed real AutoCAD 2027 paired `.LOG` + ASCII `.DXF` sessions (`s01–s05`) committed under [tests/fixtures/sessions/](../tests/fixtures/sessions/README.md) with CI SHA-256 & privacy verification.
2. CivKit DXF backend integrated exclusively behind `cadl_analysis::DxfAnalyzer` (enforced by `scripts/check_boundaries.py`).

### Learning Engine Direction (`autocad_mcp_learning_engine`, Slices A–E)
1. **Slice A (`cadl-analysis`):** Rich `1.1.0` entity details, `FeatureGraphExtractor`, and `DefectDetector`.
2. **Slice B (`cadl-trace`, `cadl-bridge`, `integrations/autocad/Cadl.Autocad.{Core,Live}`):** Live reactor traces, cross-language canonical hashing, isolated `accoreconsole.exe` supervisor, and AutoCAD `2027` qualification (`execute_plan_steps` 5/5 scenarios + `AC1032` disposable `.dwg` round-trip).
3. **Slice C (`cadl-knowledge`):** Deterministic DAGs, motif grammar, pitfall catalog, feedback ledger, and `kb-build`/`feedback` CLI commands.
4. **Slice D (`cadl-planner`):** 2D simulator, diffing, synthetic construction planning, and `plan`/`teach` CLI commands.
5. **Slice E (`cadl-mcp`):** Pure-Rust replaceable stdio JSON-RPC 2.0 MCP server (15 tools, 27-op allowlist, pinned execution paths, plus `cadl_extract_scene`, `cadl_convert_dwg_to_dxf`, and `cadl_evaluate_session`).
6. **Next — 30-Exercise Recording Campaign:** Collect genuine human recordings per [docs/EXERCISE_RECORDING_CAMPAIGN.md](../docs/EXERCISE_RECORDING_CAMPAIGN.md) and commit a scrubbed binary `.DWG` fixture under `tests/fixtures/`.

---

## Phase 2 — Desktop Workbench (`apps/desktop/`)

- Separate Tauri 2 workspace (`apps/desktop/src-tauri/`) calling `crates/` directly in-process + zero-build vanilla HTML/CSS/ES-module frontend (`apps/desktop/ui/`, zero Node.js dependency).
- Five modes matching the merged engine: **Plan and teach** (default DXF planning, `s01` / `f3` samples, scored plan comparison, subtitle/note edits), **Log lesson** (`.log` + `.dxf` / `.lesson.json`, command filters, templates, screenshots, raw-log line highlighting, timeline), **Knowledge base** (open/build/fold/save canonical `kb.json`), **Live trace** (`events.jsonl` replay scrubber + SHA-256 keyframe checks), and **Host bridge** (read-only CLR check + `cadl-mcp` info).
- Shared right inspector with per-mode isolation (**2D geometry**, **Analysis** [Relations + Defects], **Raw log**, **Preview**), synthetic-plan MD/HTML parity (no bogus `lines 0–0`), and Markdown / standalone HTML / Lesson IR JSON / Print-to-PDF export.

---

## Phase 3 — AutoCAD Plugin & Interactive Guided Coach (`integrations/autocad/`)

- Thin native AutoCAD .NET (`net10.0-windows` for AutoCAD `2026.1.2+`/`2027`; `net8.0-windows` for AutoCAD `2025`–`2026.1.1`, C#) `PaletteSet` plugin talking to the local Rust engine over localhost IPC. Independent `.LOG` + ASCII `.DXF` ingestion remains compatible with AutoCAD `2024–2027`.
- **Guided Coach Mode (Read-Only by Default):** Student describes what they want to build -> CADL produces a verified step-by-step AutoCAD plan -> plugin observes live `CommandWillStart`, `CommandEnded`, `CommandCancelled`, and `ObjectAppended`/`ObjectModified` events -> Rust engine verifies each step against expected commands/tolerances and guides the student forward.
