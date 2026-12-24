# CADLearn (CADL) — AutoCAD Drawing Process Explainer & Interactive CAD Tutor

[![License](https://img.shields.io/badge/License-Apache_2.0-blue.svg)](LICENSE)

CADL converts AutoCAD drawing sessions (command logs from `LOGFILEON` plus corresponding ASCII `.DXF` drawings) into structured, accurate, student-friendly teaching materials. It distinguishes explicitly between **observed command-log evidence**, **DXF geometry facts**, **heuristic inferences**, and **unknown/missing information**.

## Three-Phase Roadmap

1. **Phase 1 — Core Engine:** Deterministic ingestion, command-log parsing, DXF geometric reading/analysis, and process reconstruction—with a clean boundary so AI explanation can be plugged in (local AI, external agent/MCP/CLI integration, or purely deterministic no-AI mode).
2. **Phase 2 — Desktop Application:** Standalone desktop app that ingests AutoCAD command histories and drawings to generate reviewable, editable teaching content.
3. **Phase 3 — CAD Plugin & Interactive Tutor:** In-CAD plugin and next-generation app where students describe what they want to build and CADL guides them step-by-step.

## Workspace Layout

| Layer | Crate | Role | Status |
| --- | --- | --- | --- |
| 1. Command-log ingestion | `crates/cadl-ingest` | Raw `.LOG`, `.DXF`, screenshot/metadata intake, encoding detection & SHA-256 provenance (`cadl.ingest.session` `1.0.0`) | Implemented (synthetic-tested) |
| 2. Command parsing & normalisation | `crates/cadl-log-parser` | AutoCAD CLI command parsing, alias mapping, params/coords, non-destructive filtering (`cadl.log_parser.transcript` `1.0.0`) | Implemented (synthetic-tested) |
| 3. Geometric analysis | `crates/cadl-analysis` | Deterministic DXF reading and geometric analysis | Scaffold (Phase 1 design in progress) |
| 4. Drawing-process reconstruction | `crates/cadl-reconstruct` | Deterministic log ↔ geometry alignment with explicit epistemic tags | Scaffold |
| 5. AI-assisted explanation | `crates/cadl-explainer` | Configurable explanation layer / agent boundary + numeric verification | Scaffold |
| 6. Teaching-document generation | `crates/cadl-docgen` | Editable lesson IR & format-agnostic exporter | Scaffold |

## Engineering Methodology

CADLearn follows a tailored **Evidence-Gated Development** workflow (`G1–G7`): explicit requirements, independent verification evidence, clear epistemic boundaries, and gate-reviewed milestones. Internal project notes (internal decisions, AI handovers, scratch files) are kept local-only under `internal/` and excluded from version control via `.gitignore`.

## Paired Session Fixtures

Real AutoCAD `.LOG` + ASCII `.DXF` paired test sessions are tracked in [tests/fixtures/sessions/](tests/fixtures/sessions/README.md).

## Verification Commands

```powershell
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets
```

## License

Licensed under the [Apache License, Version 2.0](LICENSE).
