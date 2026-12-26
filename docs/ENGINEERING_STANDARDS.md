# CADLearn Engineering Standards

Adapted from *Evidence-Gated Development* (`G1–G7`, Standard profile). These rules apply to every crate, CLI command, desktop view, and AutoCAD plugin feature.

## 1. Epistemic Trust Principles

CADLearn is a teaching tool: confidently stating a wrong command, coordinate, or dimension misleads students.

- **Explicit Epistemic Provenance:** Every reconstructed step, plan step, defect, and parameter distinguishes seven evidence levels:
  - `observed_log` — directly proven by literal command-log text and line numbers.
  - `observed_trace` — directly observed from live AutoCAD reactor events (`Cadl.Autocad.Live`).
  - `established_geometry` — directly proven by parsed DXF geometry facts.
  - `verified_synthetic_plan` — synthesized plan step verified by deterministic 2D replay equivalence (never claimed historical).
  - `inferred` — heuristic grouping, repeat detection, or stage boundary derived from evidence.
  - `unverified_synthetic_fallback` — direct fallback entity step lacking a verified higher-order motif peel.
  - `unknown` — missing, truncated, ambiguous, or GUI-only information not present in the source files.
- **Zero Silent Fabrication:** Never invent missing coordinates, units, entity handles, or AutoCAD commands. If `$INSUNITS` is absent, report units as unknown. If a step was done via mouse/GUI without log evidence, surface it as a gap rather than guessing.
- **Lossless Source Preservation:** Raw `.LOG` and `.DXF` bytes and line numbers are never mutated or silently discarded. Filtered navigation commands (`ZOOM`, `PAN`, `REGEN`) remain in the transcript marked `filtered: true`.
- **Deterministic Core:** Layers 1–4 and Layer 6 produce byte-identical JSON for identical inputs and options. No random seeds, system timestamps, or network calls inside deterministic outputs.
- **AI Explains, Never Invents:** If an AI layer is enabled after the Phase 1 gate, every cited AutoCAD command, coordinate, radius, distance, or layer name must be verified against Layer 4's deterministic output.

## 2. Independent Verification & Reference Sessions

- **Synthetic vs. Real AutoCAD Evidence:** Unit tests on synthetic logs verify parser/reconstructor logic, **not** AutoCAD compatibility. Compatibility claims for AutoCAD 2024–2027 require passing golden benchmark sessions captured directly from AutoCAD (`LOGFILEON` + ASCII `DXFOUT`) in `tests/fixtures/sessions/` (see [planning/REFERENCE_CASES.md](../planning/REFERENCE_CASES.md)).
- **Narrow Claims When Evidence Is Partial:** If a real AutoCAD capture is missing for a command or entity type, keep verification flags explicitly `false` and document the limitation next to outputs.
- **Mutation & Boundary Checks:** Numeric extraction tests must verify exact values (e.g., `OFFSET 10`, `CIRCLE` radius, coordinates) and reject non-finite (`NaN`/`Infinity`) or malformed tokens cleanly.

## 3. Rust & Interface Standards

- **Rust Edition & MSRV:** Rust `2024` edition, MSRV `1.98`, `#![forbid(unsafe_code)]` (`unsafe_code = "forbid"` in workspace lints).
- **Lints:** `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace` must pass on every PR.
- **Parity Across Interfaces:** Given the same session input and options, the Rust library API, `cadl-cli`, Desktop App, and Plugin must emit identical contract JSON.
- **Thin CAD Plugin:** AutoCAD `.NET` plugins cannot run in headless GitHub Actions CI. Keep C# code strictly limited to AutoCAD event hooks, IPC transport, and `PaletteSet` rendering; test all coaching/verification logic in Rust by replaying captured event streams, and validate in-host behavior with a manual AutoCAD test checklist.

## 4. Public vs. Local-Only Records

- **Public on GitHub:** Code, tests, `docs/`, `planning/` (roadmap, scope, acceptance criteria, reference catalog), `CONTRIBUTING.md`, and CI workflows.
- **Local-Only (Gitignored):** Internal decision logs (`internal/DECISIONS.md`), AI session handovers (`internal/AI_HANDOVER.md`, `planning/AI_HANDOVER.md`), scratch experiments, and secrets/credentials.
- **Privacy in Fixtures:** Real AutoCAD `.LOG` and `.DXF` sessions committed to `tests/fixtures/sessions/` must never contain client drawings, personal file paths, usernames, or proprietary blocks.
