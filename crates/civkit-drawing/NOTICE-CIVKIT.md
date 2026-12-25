# Upstream Attribution Notice — `civkit-drawing`

- **Origin:** `CivKit` (`crates/civkit-drawing`), commit `83456c2`, version `0.3.0` (`https://github.com/gowtham-sivarajan/civkit`).
- **License:** Apache License, Version 2.0. Full text retained in [LICENSE-APACHE-2.0](LICENSE-APACHE-2.0).
- **Scope:** Applies to this reused crate (Apache-2.0). The CADLearn workspace is also licensed under Apache-2.0 (see repository root [LICENSE](../../LICENSE)).
- **Modifications in CADL:**
  - **Phase 0b / Phase 1 (2026-12-21):**
    - `Cargo.toml`: Replaced workspace-inherited `version`, `license`, `repository`, `authors`, and `publish` fields with explicit crate-level metadata; removed the `civkit-units` dev-dependency because `civkit-units` was outside the approved migration set.
    - `tests/quantities.rs`: Removed `unit_factors_agree_with_civkit_units` (the sole test using `civkit-units`); added prominent top-of-file Apache-2.0 §4(b) notice and line 767 comment.
    - Excluded `fuzz/target/` build artifacts during copy.
  - **Phase 2.5 (2026-12-21):**
    - `src/model.rs`: Added `EntityStyle`, `Layer` styling fields (`color_raw`, `linetype`, `lineweight`), `Header`/`Drawing` `$DIMLFAC`, `Hatch` pattern/associativity fields, `HatchPath` `97`/`330` source boundary handle fields, `Dimension` extra fields (`10/11/15/16/50/3`), `Note::{HatchSourceHandlesMalformed, SplineCountMismatch}`, and additive `ExtendedEntity` (`ELLIPSE`, `SPLINE`, `MTEXT`).
    - `src/reader.rs`: Parsed the above additive fields under the existing `Budget`, `Limits`, and iterative parsing rules while keeping `Drawing::entities()`, `Drawing::unsupported()`, and `drawing.analyze` JSON/CSV backward-compatible.
    - `src/lib.rs`: Re-exported the new public types.
    - `tests/phase25_preservation.rs`: CADL-added test file (not from upstream CivKit) covering Phase 2.5 preservation and resource limits on synthetic DXFs.
  - All other `src/*.rs` files (`budget.rs`, `decode.rs`, `error.rs`, `expand.rs`, `measure.rs`, `pairs.rs`, `report.rs`) remain unmodified copies of `CivKit` commit `83456c2`.
