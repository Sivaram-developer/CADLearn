# CADLearn (CADL) — AutoCAD Drawing Process Explainer & Interactive CAD Tutor

[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

CADL converts AutoCAD drawing sessions (command logs from `LOGFILEON` plus optional ASCII `.DXF` drawings) into structured, accurate, student-friendly teaching materials. It distinguishes explicitly between **observed command-log evidence**, **established DXF geometry**, **heuristic inferences**, and **unknown/missing information**.

## Three-Phase Roadmap

1. **Phase 1 — Core Engine (`crates/`):** Deterministic `.LOG` ingestion, AutoCAD CLI parsing, backend-agnostic DXF geometry contract (`DxfAnalyzer`), typed 2D process reconstruction, editable Lesson IR, deterministic no-AI Markdown export, and `cadl` CLI — culminating in an evidence-gated **AI Strategy Decision** (local AI / external AI agents / no AI).
2. **Phase 2 — Desktop Application (`apps/desktop/`):** Separate Tauri 2 workspace calling the Rust engine in-process with a zero-build HTML/CSS/ES-module UI to inspect, filter, edit, preview 2D DXF SVG geometry, and export lessons to Markdown, standalone HTML, JSON IR, and Print-to-PDF.
3. **Phase 3 — AutoCAD Plugin & Interactive Tutor (`integrations/autocad/`):** Thin AutoCAD .NET (`net10.0`, C#) docked `PaletteSet` in **Guided Coach** mode — students describe what they want to build and CADL verifies each step live as they draw.

## Workspace Layout

| Layer | Crate | Role | Status |
| --- | --- | --- | --- |
| 1. Command-log ingestion | `crates/cadl-ingest` | Raw `.LOG`, `.DXF`, asset intake, encoding & SHA-256 provenance (`cadl.ingest.session` `1.0.0`) | Phase 1B verified |
| 2. Command parsing & normalisation | `crates/cadl-log-parser` | AutoCAD CLI command parsing, alias mapping, params/coords, non-destructive filtering (`cadl.log_parser.transcript` `1.0.0`) | Phase 1B verified |
| 3. Geometric analysis | `crates/cadl-analysis` (+ vendored `civkit-*`) | Backend-agnostic `GeometryScene` contract + `CivKitDxfAnalyzer` | Phase 1B verified |
| 4. Drawing-process reconstruction | `crates/cadl-reconstruct` | Deterministic `.LOG` ↔ `.DXF` reconstruction with epistemic tags (`cadl.reconstruct.process` `1.0.0`) | Phase 1B verified |
| 5. AI-assisted explanation | `crates/cadl-explainer` | Optional AI / agent boundary + numeric anti-fabrication verifier | Deferred (pure deterministic mode active) |
| 6. Teaching-document generation | `crates/cadl-docgen` | Editable Lesson IR (`cadl.docgen.lesson` `1.0.0`), deterministic Markdown, 2D SVG preview, and offline print-ready HTML exporters | Phase 2 verified |
| CLI | `crates/cadl-cli` | `cadl` CLI (`ingest`, `parse-log`, `analyze-dxf`, `reconstruct`, `export-md`, `export-html`) | Phase 2 verified |
| Desktop Studio | `apps/desktop` | Separate Tauri 2 workspace + zero-build UI (filter panel, lesson editor, SVG preview, raw log inspector, MD/HTML/JSON/PDF export) | Phase 2 verified |

## Documentation & Methodology

CADLearn follows a customized **Evidence-Gated Development** workflow (`G1–G7`, Standard profile):

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — Engine-first dependency rule & 3-phase architecture
- [docs/ENGINEERING_STANDARDS.md](docs/ENGINEERING_STANDARDS.md) — Epistemic trust rules & verification standards
- [docs/API_DESIGN.md](docs/API_DESIGN.md) — Versioned JSON schemas & CLI contract
- [planning/IMPLEMENTATION_PLAN.md](planning/IMPLEMENTATION_PLAN.md) — Phased roadmap & milestones
- [planning/MVP_SCOPE.md](planning/MVP_SCOPE.md) — In-scope items & explicit deferrals
- [planning/ACCEPTANCE_CRITERIA.md](planning/ACCEPTANCE_CRITERIA.md) — `G1–G7` gate checklists
- [planning/REFERENCE_CASES.md](planning/REFERENCE_CASES.md) — Real AutoCAD 2024–2027 benchmark suite
- [CONTRIBUTING.md](CONTRIBUTING.md) — Setup, checks, and contribution workflow

Internal project notes (internal decisions, AI handovers, scratch logs) live locally under gitignored `internal/` and are never pushed to GitHub.

## Verification Commands

```powershell
# Core engine workspace
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Phase 2 desktop studio (Tauri 2)
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
