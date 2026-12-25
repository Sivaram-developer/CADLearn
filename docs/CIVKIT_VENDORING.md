# CivKit Vendoring & Update Policy

CADLearn vendors two Apache-2.0 crates from [CivKit](https://github.com/gowtham-sivarajan/civkit) behind the `cadl_analysis::DxfAnalyzer` boundary so DXF parsing and 2D geometry primitives stay deterministic, offline, and replaceable.

## 1. Pinned Origin & Scope

| Vendored Crate | Upstream Path | Pinned Commit | Version | License |
| --- | --- | --- | --- | --- |
| `crates/civkit-geometry` | `crates/civkit-geometry` | `83456c2` | `0.3.0` | Apache-2.0 |
| `crates/civkit-drawing` | `crates/civkit-drawing` | `83456c2` | `0.3.0` | Apache-2.0 |

- Upstream attribution and Apache-2.0 §4(b) modification logs live in:
  - [`crates/civkit-drawing/NOTICE-CIVKIT.md`](../crates/civkit-drawing/NOTICE-CIVKIT.md)
  - [`crates/civkit-geometry/NOTICE-CIVKIT.md`](../crates/civkit-geometry/NOTICE-CIVKIT.md)

## 2. Isolation Invariant (Enforced in CI)

> **Only `cadl-analysis` may depend on `civkit-drawing` or `civkit-geometry`** (aside from `civkit-drawing`'s internal dependency on `civkit-geometry`).

- `cadl-analysis/src/lib.rs` exports only CADL-owned DTOs (`GeometrySceneDto`, `EntitySummaryDto`, etc.), `DxfAnalyzer`, `CivKitDxfAnalyzer`, and `NullDxfAnalyzer`. Zero `civkit_*` types cross the crate boundary.
- `scripts/check_boundaries.py` runs in CI on every PR and fails if any other crate declares a `civkit-*` dependency or if any crate in `crates/` depends on `apps/` or `integrations/`.

## 3. Local Patch Inventory (vs. `83456c2`)

- **Phase 0b / Phase 1:** explicit crate metadata in `Cargo.toml`, removed out-of-scope `civkit-units` dev-dep and its single test in `tests/quantities.rs`, excluded `fuzz/target/`.
- **Phase 2.5 (`civkit-drawing`):**
  - `src/model.rs`: `EntityStyle`, layer styling fields (`color_raw`, `linetype`, `lineweight`), `$DIMLFAC`, hatch pattern/associativity fields, `HatchPath` `97`/`330` source handles, extra `DIMENSION` fields (`10/11/15/16/50/3`), `Note::{HatchSourceHandlesMalformed, SplineCountMismatch}`, additive `ExtendedEntity` (`ELLIPSE`, `SPLINE`, `MTEXT`).
  - `src/reader.rs`: parses the additive fields under existing `Budget`/`Limits` and iterative parsing rules while keeping existing analysis JSON/CSV backward-compatible.
  - `src/lib.rs`: re-exports new public types.
  - `tests/phase25_preservation.rs`: CADL-owned preservation and resource-limit tests.
- All other `src/*.rs` files in `civkit-drawing` remain unmodified from `83456c2`.

## 4. Upstream Re-Sync / Update Procedure

Vendor updates always ship on a **dedicated PR** — never mixed with reconstruction or UI changes.

1. Pin the target CivKit commit SHA and review its diff from `83456c2` (checking `LICENSE`, `Cargo.toml` dependencies, and `unsafe` usage).
2. Diff upstream `crates/civkit-{geometry,drawing}` against our vendored copies and reapply any still-needed CADL-local Phase 2.5 patches.
3. Update pinned commit/version metadata and Apache-2.0 §4(b) modification entries in both `NOTICE-CIVKIT.md` files and this document.
4. Run full verification:
   - `python scripts/check_boundaries.py`
   - `cargo deny check` (license and advisory guard against `deny.toml`)
   - `cargo clippy --workspace --all-targets -- -D warnings`
   - `cargo test --workspace` (including `dxf_analyzer_contract` and `s01`–`s05` regressions)
5. Confirm `cadl-reconstruct` and `cadl-docgen` required zero changes (proving backend independence).

## 5. Swapping an Alternate DXF Backend

To evaluate or replace CivKit with another DXF reader:

1. Implement `cadl_analysis::DxfAnalyzer` in a new private module (or optional feature-gated crate) under `cadl-analysis`.
2. Pass it through `crates/cadl-analysis/tests/dxf_analyzer_contract.rs`.
3. Run the `s01`–`s05` paired session regressions and compare serialized `GeometrySceneDto` outputs.
