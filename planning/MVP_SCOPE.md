# CADLearn — Scope & Explicit Deferrals

Every feature is either **In Scope** for its phase or **Deferred** with a stated reason and reopen trigger.

## Target Environment (Phases 1–3)

- **CAD Software:** AutoCAD Windows desktop (`2024–2027`, English CLI).
- **Schema Design:** CAD-agnostic JSON contracts so additional CAD suites (BricsCAD, ZWCAD, FreeCAD, etc.) can be added later without breaking schemas.

---

## Phase 1 — Core Engine (`crates/`)

### In Scope
- Lossless `.LOG` and ASCII `.DXF` ingestion with SHA-256 provenance (`cadl-ingest`).
- Deterministic AutoCAD CLI command parsing, alias normalization, coordinate/number parsing, and non-destructive filtering (`cadl-log-parser`).
- Backend-agnostic `GeometrySceneDto` + `DxfAnalyzer` trait (`cadl-analysis`), ready for CivKit plug-in.
- Deterministic `.LOG`-only and optional-DXF process reconstruction (`cadl-reconstruct`) covering ~15 core 2D commands, `UNDO`/`OOPS`/cancel tracking, stage grouping, epistemic tags, and gap reporting.
- Editable Lesson IR (`cadl-docgen`) + deterministic no-AI Markdown exporter.
- `cadl` CLI binary (`cadl-cli`) emitting versioned JSON & Markdown.
- Calibration and G5 verification against 3–5 real AutoCAD 2024–2027 paired sessions.

### Deferred Beyond Phase 1
| Item | Reason | Reopen Trigger |
| --- | --- | --- |
| Local LLM / Commercial AI runtime | Keep learning core deterministic & AI-free (`cadl-mcp` stdio MCP server shipped for external agent access) | Opt-in external explainer only (`cadl-explainer` remains offline-default) |
| Custom `acad.pgp` alias file ingestion | Standard aliases cover core drafting | Real user logs with custom aliases |
| Localized (non-English) AutoCAD prompts | Pin English CLI rules accurately first | Multi-language demand after Phase 2 |
| 3D modeling commands (`EXTRUDE`, `REVOLVE`, etc.) | Focus on rock-solid 2D drafting first | After 2D benchmark suite passes G5 |
| Binary `.DWG` or binary `.DXF` parsing | ASCII `.DXF` is verifiable and open | Only if real user workflow blocks on `DXFOUT` |
| Desktop UI, HTML/PDF/DOCX export | Keep engine decoupled from UI | Phase 2 (`apps/desktop/`) |

---

## Phase 2 — Desktop Application (`apps/desktop/`)

### In Scope
- Tauri 2 Windows desktop workbench (`apps/desktop/`) invoking `crates/` in-process with a zero-build HTML/CSS/ES-module UI (zero Node.js/npm dependency).
- Five modes: **Plan and teach** (DXF analysis, defect checks, ranked plans), **Log lesson** (review, filtering, search, reordering, hiding, section title editing, screenshots, `.lesson.json` resume, annotation), **Knowledge base** (open/build/fold/save `kb.json`), **Live trace** (`events.jsonl` replay & keyframe checks), and **Host bridge** (read-only CLR qualification & `cadl-mcp` command).
- Export to Markdown, standalone HTML (with real embedded 2D SVG contours, synthetic-plan v1.1 fields, and PNG/JPEG screenshots), and Print-to-PDF.

### Deferred Beyond Phase 2
| Item | Reason | Reopen Trigger |
| --- | --- | --- |
| DOCX export | Markdown/HTML/PDF cover primary teaching needs | Instructor demand after Phase 2 release |
| macOS / Linux desktop builds | Primary AutoCAD user base is Windows | Cross-platform user demand |
| Cloud sync / user accounts | Local-first privacy for student & instructor files | Explicit product requirement |

---

## Phase 3 — AutoCAD Plugin & Interactive Guided Coach (`integrations/autocad/`)

### In Scope
- Thin AutoCAD .NET (`net10.0-windows` for AutoCAD `2026.1.2+`/`2027`; `net8.0-windows` for AutoCAD `2025`–`2026.1.1`, C#) docked `PaletteSet` communicating with local Rust CADL engine via IPC. Independent `.LOG` and ASCII `.DXF` ingestion supports AutoCAD `2024–2027`.
- Guided Coach mode: student goal -> verified step-by-step AutoCAD plan -> live command/entity verification while the student draws.

### Deferred Beyond Phase 3
| Item | Reason | Reopen Trigger |
| --- | --- | --- |
| Auto-drafting / Co-Pilot canvas mutation | Students learn best by executing commands themselves | Explicit optional "preview/demo" request after Guided Coach stabilizes |
| Multi-CAD plugins (BricsCAD, FreeCAD, etc.) | Validate AutoCAD .NET architecture first | After Phase 3 Guided Coach passes G5/G6 |
