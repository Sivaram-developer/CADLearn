# CADLearn (CADL) Architecture

CADL separates deterministic CAD log/geometry analysis from optional AI explanation and downstream user interfaces. Every interface—CLI, desktop app, or AutoCAD plugin—consumes the same pure-Rust engine crates.

## 1. Hard Dependency Rule

> **Nothing inside `crates/` may depend on `apps/` or `integrations/`.**  
> Interfaces depend on the engine; the engine never depends on UI frameworks, CAD SDKs, or platform shells.

```text
CADLearn/
├── crates/                     # Pure Rust core workspace (zero UI, zero AutoCAD SDK deps)
│   ├── cadl-ingest/            # Layer 1: Raw .LOG/.DXF/asset intake, encoding, SHA-256
│   ├── cadl-log-parser/        # Layer 2: AutoCAD CLI parsing, aliases, non-destructive filtering
│   ├── cadl-analysis/          # Layer 3: Backend-agnostic GeometryScene contract + DxfAnalyzer trait
│   ├── cadl-reconstruct/       # Layer 4: Deterministic process reconstruction & epistemic tagging
│   ├── cadl-explainer/         # Layer 5: Optional AI / external agent boundary + numeric verifier
│   ├── cadl-docgen/            # Layer 6: Editable Lesson IR + deterministic Markdown/HTML/SVG renderers
│   └── cadl-cli/               # CLI entry point (JSON IR, Markdown export, Phase 3 local IPC)
├── apps/
│   └── desktop/                # Phase 2: Separate Tauri 2 workspace + zero-build HTML/CSS/ES frontend
├── integrations/
│   └── autocad/                # Phase 3: Thin AutoCAD .NET (C#, net10.0) PaletteSet plugin
├── docs/                       # Public architecture, engineering standards, API contracts
├── planning/                   # Public roadmap, scope, acceptance criteria, reference case index
└── tests/fixtures/sessions/    # Real paired AutoCAD .LOG + ASCII .DXF benchmark sessions
```

## 2. Six-Layer Engine Dataflow

```mermaid
flowchart LR
  L1["L1: cadl-ingest\n(Raw bytes + SHA-256)"] --> L2["L2: cadl-log-parser\n(Transcript JSON)"]
  L1 --> L3["L3: cadl-analysis\n(DxfAnalyzer trait -> GeometryScene)"]
  L2 --> L4["L4: cadl-reconstruct\n(Typed steps + UNDO + Epistemic tags)"]
  L3 -. "Optional DXF Scene" .-> L4
  L4 --> L5["L5: cadl-explainer\n(Optional AI / Agent / No-AI)"]
  L4 --> L6["L6: cadl-docgen\n(Editable Lesson IR + Exporters)"]
  L5 -. "Verified Prose" .-> L6
```

### Layer Responsibilities & Boundaries

1. **`cadl-ingest` (Layer 1):** Validates file existence, extension, size limits, and encoding (UTF-8, UTF-16 BOM, opt-in Windows-1252, legacy single-byte DXF). Preserves raw bytes verbatim and computes FIPS 180-4 SHA-256 digests without parsing CAD semantics.
2. **`cadl-log-parser` (Layer 2):** Deterministically classifies `.LOG` lines into commands, repeats, prompts, inputs, cancellations, errors, headers, and ambiguous lines with 1-based line numbers and lossless raw text. Navigation noise (`ZOOM`, `PAN`, `REGEN`, etc.) is marked `filtered: true` non-destructively.
3. **`cadl-analysis` (Layer 3):** Owns the versioned `GeometrySceneDto` (`cadl.analysis.geometry_scene`) and the `DxfAnalyzer` trait. It is **backend-agnostic**: only `cadl-analysis` may depend on the vendored `civkit-*` crates (enforced in CI by `scripts/check_boundaries.py`; see [CIVKIT_VENDORING.md](CIVKIT_VENDORING.md)). Alternate DXF readers implement `DxfAnalyzer` without coupling downstream layers to reader internals.
4. **`cadl-reconstruct` (Layer 4):** Purely deterministic. Consumes the CAD-neutral transcript DTO produced via `cadl_log_parser::CommandLogParser` (currently implemented by `AutoCadLogParser`) and an optional `GeometrySceneDto`. Separates source provenance (`EpistemicTag`) from match confidence (`MatchConfidence` / `StepMatchStatus`), preserves ambiguous candidate sets instead of forcing greedy matches, tracks `UNDO`/`OOPS`/`REDO`/cancel chains conservatively, infers teaching stages, and reports gaps explicitly.
5. **`cadl-explainer` (Layer 5):** Optional, offline-by-default explanation boundary (`ExplainerProvider` trait, `DisabledProvider`, deterministic `MockProvider`, and anti-fabrication `verifier.rs`). Feeds structured Layer 4 DTOs only — never raw unrestricted logs/DXF — and checks every cited number, command, and handle against deterministic evidence.
6. **`cadl-docgen` (Layer 6):** Defines the human-editable `LessonDto` (`cadl.docgen.lesson`) separating immutable provenance from instructor edits (reorder, hide, annotate, optional verified explanation overlays) and reusable `.cadl-template.json` templates, plus deterministic renderers (Markdown, standalone HTML, SVG).

## 3. Phase 2 & Phase 3 Integration Surfaces

- **Phase 2 (`apps/desktop/`):** Tauri 2 Rust backend imports `crates/cadl-*` directly in-process and exposes typed Tauri commands + native OS file dialogs to a zero-build vanilla HTML/CSS/ES-module editor/preview UI.
- **Phase 3 (`integrations/autocad/`):** Thin AutoCAD .NET (`net10.0`, C#) `PaletteSet` plugin subscribes to live AutoCAD events (`CommandWillStart`, `CommandEnded`, `CommandCancelled`, `ObjectAppended`, `ObjectModified`) and streams normalized events to the local Rust CADL engine over localhost IPC. All verification rules and coaching logic live in Rust, keeping the AutoCAD plugin thin and auditable.
