# CADLearn (CADL) Architecture

CADL separates deterministic CAD log/geometry analysis, live observation, knowledge compilation, and construction planning from optional AI explanation and downstream user interfaces. Every interface—CLI, MCP server, desktop app, or AutoCAD plugin—consumes the same pure-Rust engine crates.

## 1. Hard Dependency Rule

> **Nothing inside `crates/` may depend on `apps/` or `integrations/`.**  
> Interfaces depend on the engine; the engine never depends on UI frameworks, CAD SDKs, or platform shells.

```text
CADLearn/
├── crates/                     # Pure Rust core workspace (zero UI, zero AutoCAD SDK deps)
│   ├── cadl-ingest/            # Layer 1: Raw .LOG/.DXF/asset intake, encoding, SHA-256
│   ├── cadl-log-parser/        # Layer 2: AutoCAD CLI parsing, aliases, non-destructive filtering
│   ├── cadl-analysis/          # Layer 3: GeometryScene (1.1.0), FeatureGraph, Defects, Diff
│   ├── cadl-trace/             # Live AutoCAD reactor trace schema & deterministic replay
│   ├── cadl-bridge/            # Isolated job dirs, CLR checks, atomic accoreconsole supervisor
│   ├── cadl-knowledge/         # Deterministic workflow DAGs, motifs, pitfalls, feedback ledger
│   ├── cadl-reconstruct/       # Layer 4: Deterministic process reconstruction & epistemic tagging
│   ├── cadl-planner/           # 2D simulator, diffing & deterministic reverse-construction planner
│   ├── cadl-explainer/         # Layer 5: Optional AI / external agent boundary + numeric verifier
│   ├── cadl-docgen/            # Layer 6: Editable Lesson IR + deterministic MD/HTML/SVG renderers
│   ├── cadl-cli/               # CLI entry point (analysis, trace, KB, planning, export, coach IPC)
│   └── cadl-mcp/               # Replaceable stdio JSON-RPC 2.0 MCP server (12 tools)
├── apps/
│   └── desktop/                # Phase 2: Separate Tauri 2 workspace + zero-build HTML/CSS/ES frontend
├── integrations/
│   └── autocad/                # Phase 3: Multi-target AutoCAD .NET (net10.0-windows / net8.0-windows)
│       ├── Cadl.Autocad.Core/  # Headless worker & plan-step executor (AutoCAD 2027 qualified)
│       ├── Cadl.Autocad.Live/  # Live reactor observer (AutoCAD 2027 qualified)
│       └── *.cs / *.csproj     # Thin read-only Guided Coach PaletteSet plugin
├── docs/                       # Public architecture, contracts, qualification & recording campaign docs
├── planning/                   # Public roadmap, scope, acceptance criteria, reference case index
├── scripts/                    # CI privacy & crate dependency-boundary gates
└── tests/fixtures/             # Scrubbed AutoCAD sessions & exercise campaign staging layout
```

## 2. Engine Dataflow

```mermaid
flowchart LR
  L1["L1: cadl-ingest\n(Raw bytes + SHA-256)"] --> L2["L2: cadl-log-parser\n(Transcript JSON)"]
  L1 --> L3["L3: cadl-analysis\n(Scene + FeatureGraph + Defects)"]
  L2 --> L4["L4: cadl-reconstruct\n(Typed steps + UNDO + Epistemic tags)"]
  L3 -. "Optional DXF Scene" .-> L4
  T["cadl-trace\n(Live events.jsonl)"] --> K["cadl-knowledge\n(DAGs, motifs, pitfalls)"]
  L3 --> K
  L3 --> P["cadl-planner\n(2D sim + synthetic plan)"]
  K --> P
  P -. "Synthetic process" .-> L4
  L4 --> L5["L5: cadl-explainer\n(Optional AI / Agent / No-AI)"]
  L4 --> L6["L6: cadl-docgen\n(Editable Lesson IR + Exporters)"]
  L5 -. "Verified Prose" .-> L6
  L3 --> M["cadl-mcp\n(Replaceable stdio MCP)"]
  P --> M
  K --> M
  B["cadl-bridge\n(accoreconsole supervisor)"] --> M
```

### Layer Responsibilities & Boundaries

1. **`cadl-ingest` (Layer 1):** Validates file existence, extension, size limits, and encoding (UTF-8, UTF-16 BOM, opt-in Windows-1252, legacy single-byte DXF). Preserves raw bytes verbatim and computes FIPS 180-4 SHA-256 digests without parsing CAD semantics.
2. **`cadl-log-parser` (Layer 2):** Deterministically classifies `.LOG` lines into commands, repeats, prompts, inputs, cancellations, errors, headers, and ambiguous lines with 1-based line numbers and lossless raw text. Navigation noise (`ZOOM`, `PAN`, `REGEN`, etc.) is marked `filtered: true` non-destructively.
3. **`cadl-analysis` (Layer 3):** Owns `GeometrySceneDto` (`cadl.analysis.geometry_scene` `1.1.0`), `FeatureGraphDto`, `DrawingDefectsDto`, `SceneDiffDto`, and the `DxfAnalyzer` trait. Only `cadl-analysis` may depend on the vendored `civkit-*` crates (enforced in CI by `scripts/check_boundaries.py`; see [CIVKIT_VENDORING.md](CIVKIT_VENDORING.md)).
4. **`cadl-trace` & `cadl-bridge`:** Provide deterministic live-event replay with cross-language canonical SHA-256 parity and safe, isolated `accoreconsole.exe` job execution with CLR compatibility checks.
5. **`cadl-knowledge` & `cadl-planner`:** Compile verified human exercise traces into deterministic workflow DAGs, motif grammars, and pitfall catalogs (`cadl.knowledge.kb`), and synthesize verified 2D construction plans (`cadl.planner.result`) without claiming synthetic steps are historical.
6. **`cadl-reconstruct` (Layer 4):** Purely deterministic. Consumes `cadl_log_parser::CommandLogParser` transcripts, optional `GeometrySceneDto`, or synthetic plans. Separates source provenance (`EpistemicTag`) from match confidence (`MatchConfidence` / `StepMatchStatus`), preserves ambiguous candidate sets, tracks `UNDO`/`OOPS`/`REDO`/cancel chains conservatively, infers teaching stages, and reports gaps explicitly.
7. **`cadl-explainer` (Layer 5):** Optional, offline-by-default explanation boundary (`ExplainerProvider` trait, `DisabledProvider`, deterministic `MockProvider`, and anti-fabrication `verifier.rs`). Feeds structured Layer 4 DTOs only and checks cited numbers, commands, and handles against deterministic evidence.
8. **`cadl-docgen` (Layer 6):** Defines the human-editable `LessonDto` (`cadl.docgen.lesson` `1.2.0`) separating immutable provenance from instructor edits and reusable `.cadl-template.json` templates, plus deterministic renderers (Markdown, standalone HTML, SVG).
9. **`cadl-mcp`:** Pure-Rust replaceable stdio JSON-RPC 2.0 MCP server delegating 100% of domain logic to the core engine crates, enforcing allowlists, workspace roots, and pinned execution binaries.

## 3. Phase 2 & Phase 3 Integration Surfaces

- **Phase 2 (`apps/desktop/`):** Tauri 2 Rust backend imports `cadl-analysis`, `cadl-planner`, `cadl-knowledge`, `cadl-trace`, `cadl-bridge`, `cadl-reconstruct`, and `cadl-docgen` in-process and exposes typed commands + native OS dialogs to a zero-build 5-mode workbench UI (`Plan and teach`, `Log lesson`, `Knowledge base`, `Live trace`, `Host bridge`) with per-mode isolated inspector state.
- **Phase 3 (`integrations/autocad/`):** Multi-target AutoCAD .NET (C#) integration targeting the verified host CLR for both `acad.exe` and `accoreconsole.exe`: `net10.0-windows` for AutoCAD `2026.1.2+` and `2027` (`R26.0`, `AutoCAD.NET 26.0.x`), and `net8.0-windows` for AutoCAD `2025` (`R25.0`) through `2026.1.1`. AutoCAD `2024` (`R24.3`, `.NET Framework 4.8`) remains independently supported via `.LOG` + ASCII `.DXF` ingestion. Includes `Cadl.Autocad.Core` (headless execution), `Cadl.Autocad.Live` (live reactor observation), and the thin read-only Guided Coach `PaletteSet` (`CADLearn.AutoCad.csproj`). All verification rules and coaching logic live in Rust.
