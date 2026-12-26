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

## Phase 1B & Phase 2 Stabilization Checklist

- [x] `cadl-analysis` exports versioned `GeometrySceneDto` (`1.1.0`, backward-compatible with `1.0.0`) with polyline vertices/bulges, hatch loops/`source_handles`/pattern metadata, and `dimension_type`.
- [x] `civkit-drawing` handles AutoCAD 2018+ `MTEXT` trailing `101 Embedded Object` blocks cleanly.
- [x] `cadl-reconstruct` (`1.2.0`) splits extractors by command category (`draw`, `modify`, `setup`, `annotate`), adds typed `TEXT`/`MTEXT` and `INSERT`, matches associative `HATCH` via `source_handles`, and matches `DIMENSION` by extension points before rounded text.
- [x] All 5 real AutoCAD 2027 paired sessions (`s01–s05`) pass expected assertions, mutation checks, and byte-identical determinism.
- [x] `cadl-docgen` (`1.2.0`) shares section/lifecycle helpers, renders real SVG polyline/bulge/hatch contours, embeds validated PNG/JPEG step screenshots offline in HTML, omits bogus `lines 0–0` on synthetic plans, and matches Markdown v1.1 plan fields in HTML.
- [x] `apps/desktop` preserves all instructor edits across filter toggles, supports `.lesson.json` save/open, dirty-state close/switch guards (`core:window:allow-destroy`), search across steps/raw log, editable section titles, keyboard shortcuts, resizable splitters, local prefs, screenshot attachments, strict `sandbox=""` preview, and scoped print CSS.
- [x] Full 5-mode workbench UI (`Plan and teach`, `Log lesson`, `Knowledge base`, `Live trace`, `Host bridge` + `Analysis` Relations/Defects tab) verified via live `/computer-use` screenshots (`s01` & `f3`) and `/unslop` Light Drafting-Paper pass.
- [x] `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (core + desktop), and GitHub Actions `CI` + `CodeQL` pass green.
- [x] `git ls-files` contains zero `internal/` files, zero `AI_HANDOVER*` files, and zero secrets.
