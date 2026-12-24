# CADLearn — Acceptance Criteria & Evidence Gates (`G1–G7`)

Adapted from *Evidence-Gated Development* (Standard profile). Every gate uses one of five dispositions: `pass`, `pass with limits`, `rework`, `hold`, or `stop`. A claim cannot outrun its evidence.

## Stage Gates

| Gate | Stage | Mandatory Exit Evidence |
| --- | --- | --- |
| **G1** | Frame & Qualify | Target user, CAD scope (`AutoCAD 2024–2027 Windows English`), and 3-phase architecture approved by maintainers. |
| **G2** | Specify & Bound | Observable requirements, schema contracts (`docs/API_DESIGN.md`), explicit deferrals (`MVP_SCOPE.md`), and benchmark session catalog (`REFERENCE_CASES.md`) agreed. |
| **G3** | Design & Plan | Architecture boundaries (`docs/ARCHITECTURE.md`), hard dependency rule, and vertical slice plan (`IMPLEMENTATION_PLAN.md`) accepted; CI baseline green. |
| **G4** | Build & Integrate | Each slice passes `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, and preserves backward-compatible JSON contracts. |
| **G5** | Verify & Validate | Phase 1: 3–5 real AutoCAD 2024–2027 paired `.LOG` + `.DXF` sessions pass expected assertions + numeric mutation checks + human review of generated Markdown. Phase 2: Desktop parity check vs CLI + real-session UI walkthrough. Phase 3: Rust event-replay verification + manual in-host AutoCAD checklist. |
| **G6** | Package & Release | Reproducible build from tagged revision, smoke test of shipped artifact (CLI binary, Tauri installer, or AutoCAD `.dll` bundle), explicit limitations & release notes reviewed. |
| **G7** | Operate, Learn, Close | Published release verified, issue triage active, retrospective logged, next phase opened cleanly. |

## Phase 1A Exit Checklist (Current Build Target)

- [ ] `cadl-analysis` exports versioned `GeometrySceneDto` (`1.0.0`), `DxfAnalyzer` trait, `NullDxfAnalyzer`, and JSON loader with unit tests.
- [ ] `cadl-reconstruct` exports versioned `ReconstructedProcessDto` (`1.0.0`) covering ~15 core 2D commands, `UNDO`/`OOPS`/cancel tracking, stage grouping, epistemic tags, `.LOG`-only disclosure, and optional DXF correlation with gap reporting.
- [ ] Numeric preservation tests verify exact parameters (e.g. `OFFSET 10`, `CIRCLE` radius, coordinates) and fail loudly on altered values or non-finite numbers.
- [ ] `cadl-docgen` exports versioned `LessonDto` (`1.0.0`) supporting instructor edit overlays plus deterministic no-AI Markdown export.
- [ ] `cadl-cli` runs `ingest`, `parse-log`, `reconstruct`, and `export-md` end-to-end with integration tests.
- [ ] `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` pass locally and in GitHub Actions CI.
- [ ] `git ls-files` contains zero `internal/` files, zero `AI_HANDOVER*` files, and zero secrets.
- [ ] Phase 1A explicitly retains `autocad_verified: false` until Phase 1B real AutoCAD benchmark captures pass G5.
