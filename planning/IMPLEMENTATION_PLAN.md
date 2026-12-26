# CADLearn (CADL) — Implementation Plan & Roadmap

CADLearn follows a three-phase roadmap governed by *Evidence-Gated Development* (`G1–G7`, Standard profile). See [ACCEPTANCE_CRITERIA.md](ACCEPTANCE_CRITERIA.md) for gate checklists and [MVP_SCOPE.md](MVP_SCOPE.md) for scope boundaries.

## Milestone Tracker

| Milestone | Phase | Target Outcome | Status |
| --- | --- | --- | --- |
| **M0 — Baseline & Governance** | Slice 0 | Clean public Apache-2.0 repo, docs, CI, and engineering standards | Verified (`0113d6c`) |
| **M1 — Engine Core (.LOG + Contracts + CLI)** | Phase 1A | `cadl-analysis` contract, `cadl-reconstruct` typed 2D steps + UNDO/cancel + stages, `cadl-docgen` Lesson IR + deterministic Markdown, `cadl-cli` | Verified (`3d91d82`) |
| **M2 — Real AutoCAD Calibration & CivKit Plug-in** | Phase 1B | All 5 real AutoCAD 2027 (`R26.0`) `.LOG` + `.DXF` benchmarks (`s01–s05`) captured & verified (`s01` 11/11, `s03` 10/10, `s04` GUI circle gap, `s05` `NOTACOMMAND` + pre-existing `RECTANG`, `s02` mod/undo gaps); CivKit `101 Embedded Object` `MTEXT` bug fixed; `GeometrySceneDto` `1.1.0` & `ReconstructedProcessDto` `1.1.0`; extractors split by category | Verified |
| **M3 — AI Strategy Gate** | End of Phase 1 | Evidence-based choice between (a) packed local AI, (b) external agent/MCP integration, or (c) pure deterministic mode | Decided: Pure deterministic (no AI) for now; `cadl-explainer` & JSON DTOs remain open for future MCP or local model |
| **M4 — Desktop Application** | Phase 2 | Separate Tauri 2 workspace (`apps/desktop/`) stabilized for real-world use (`.lesson.json` resume, edit preservation across filters, unsaved-changes guard, search, section editing, resizable splitters, local prefs, screenshot attachments, real SVG arc/hatch contours, strict `sandbox=""`, scoped print CSS) & live `/unslop` Light Drafting-Paper UI verified | Verified |
| **M5 — AutoCAD Guided Coach Plugin** | Phase 3 | Thin AutoCAD .NET (`net10.0-windows`, C#) `PaletteSet` (`integrations/autocad/`) talking to local Rust engine (`cadl coach-stdio`) for live step-by-step read-only coaching | Implemented (Rust replay engine + stdio IPC + thin C# plugin; in-host `NETLOAD` checklist pending AutoCAD host) |

---

## Phase 1 — Core Engine (`crates/`)

### Phase 1A — Deterministic Log Reconstruction, DXF Contract & CLI
1. **`crates/cadl-analysis`:** Define backend-agnostic `GeometrySceneDto` (`cadl.analysis.geometry_scene` `1.0.0`), `DxfAnalyzer` trait, `NullDxfAnalyzer`, and JSON loader so CivKit plugs in later without touching downstream crates.
2. **`crates/cadl-reconstruct`:** Implement deterministic `ReconstructedProcessDto` (`cadl.reconstruct.process` `1.0.0`):
   - Typed extractors for top ~15 core 2D AutoCAD commands (`LINE`, `PLINE`, `CIRCLE`, `ARC`, `RECTANG`, `OFFSET`, `TRIM`, `FILLET`, `CHAMFER`, `COPY`, `MOVE`, `MIRROR`, `ROTATE`, `HATCH`, `LAYER`/`CLAYER`, `DIM*`) plus lossless `Generic` fallback.
   - Explicit `UNDO`, `OOPS`, `REDO`, and `*Cancel*` state tracking without deleting source provenance.
   - Conservative teaching-stage grouping (`Inferred` boundaries).
   - Optional DXF correlation against `GeometrySceneDto` with explicit `GapReport` diagnostics.
3. **`crates/cadl-docgen`:** Implement editable `LessonDto` (`cadl.docgen.lesson` `1.0.0`) with immutable provenance + instructor edit overlays, plus deterministic no-AI Markdown export.
4. **`crates/cadl-cli`:** Ship `cadl ingest`, `cadl parse-log`, `cadl reconstruct`, and `cadl export-md`.

### Phase 1B — Real AutoCAD Captures, CivKit Integration & G5 Verification
1. Capture 3–5 real AutoCAD 2024–2027 paired `.LOG` + ASCII `.DXF` sessions into [tests/fixtures/sessions/](../tests/fixtures/sessions/README.md) (cataloged in [REFERENCE_CASES.md](REFERENCE_CASES.md)).
2. Calibrate `cadl-log-parser` and `cadl-reconstruct` against real `LOGFILEON` output and flip `autocad_verified` only once backed by passing tests.
3. Integrate the co-creator's CivKit DXF backend via `cadl_analysis::DxfAnalyzer` and validate end-to-end paired `.LOG` + `.DXF` correlation.

### Phase 1 Exit — AI Strategy Decision Gate
Evaluate deterministic Markdown output on real benchmark sessions and choose:
- **Local AI** (bundled/loopback OpenAI-compatible runtime + `cadl-explainer` anti-fabrication verifier),
- **External AI Agents** (read-only MCP server + CLI JSON contracts), or
- **No AI** (pure deterministic templates + instructor editing).

---

## Phase 2 — Desktop Application (`apps/desktop/`)

- Separate Tauri 2 workspace (`apps/desktop/src-tauri/`) calling `crates/` directly in-process + zero-build vanilla HTML/CSS/ES-module frontend (`apps/desktop/ui/`, zero Node.js dependency).
- Session drag-and-drop import & native OS file pickers (`.LOG`, optional `.DXF`, plus bundled AutoCAD 2027 `s01` sample loader).
- Non-destructive command filter panel (`ZOOM`, `PAN`, `REGEN`, per-command chips) and raw-log provenance inspector with 1-based line highlighting.
- Interactive Lesson Editor (editable title/subtitle, reorder/hide steps, instructor tips, toggle epistemic badges, interactive 2D SVG preview with correlated handle highlighting).
- Exporters: Markdown (`.md`), standalone offline HTML with embedded SVG (`.html`), editable Lesson IR (`.json`), and clean Print-to-PDF sheet.

---

## Phase 3 — AutoCAD Plugin & Interactive Guided Coach (`integrations/autocad/`)

- Thin native AutoCAD .NET (`net10.0`, C#) `PaletteSet` plugin talking to the local Rust engine over localhost IPC.
- **Guided Coach Mode (Read-Only by Default):** Student describes what they want to build -> CADL produces a verified step-by-step AutoCAD plan -> plugin observes live `CommandWillStart`, `CommandEnded`, `CommandCancelled`, and `ObjectAppended`/`ObjectModified` events -> Rust engine verifies each step against expected commands/tolerances and guides the student forward.
