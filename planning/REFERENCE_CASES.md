# CADLearn — Reference Cases & Real AutoCAD Benchmark Suite

Real AutoCAD 2024–2027 paired sessions (`.LOG` from `LOGFILEON` + ASCII `.DXF` from `DXFOUT`) live in [tests/fixtures/sessions/](../tests/fixtures/sessions/README.md). Synthetic unit-test inputs live inside each crate's own `tests/` directory and **never** replace real captures for G5 verification.

## Planned Phase 1B Golden Benchmark Suite (`s01–s05`)

| Session ID | Drafting Scenario | Key Behaviors Under Test | Status |
| --- | --- | --- | --- |
| `s01_autocad2027_2d_plate` | Clean 2D plate with limits, units, dimstyle, xlines, plines, hatch, lines, arc, circles, undo, fillet, dimlinear, offset | `LIMITS`, `-UNITS`, `-DIMSTYLE`, `XLINE`, `PLINE` (+Arc/Close), `-HATCH` (`ANSI31`), `LINE` (abs/rel/polar), `ARC`, `CIRCLE` (R & D), `U` undo echo, `FILLET` + real repeat/`*Invalid selection*`/`*Cancel*`, `DIMLINEAR`, `OFFSET`, `ZOOM E` | **Captured (AutoCAD 2027 R26.0)** |
| `s02_modify_undo_recovery` | Part shaped with edits & mistakes | `OFFSET`, `TRIM`, `FILLET`, `CHAMFER`, `COPY`, `MOVE`, `MIRROR`, `ROTATE`, `*Cancel*`, `U`/`UNDO`, `ERASE` | Pending AutoCAD capture |
| `s03_layers_hatch_dims` | Multi-layer annotated detail | `LAYER`/`CLAYER`, `HATCH`, `DIMLINEAR`, `DIMALIGNED`, `DIMRADIUS`, `MTEXT`/`TEXT`, navigation noise (`ZOOM`/`PAN`) | Pending AutoCAD capture |
| `s04_blocks_and_gui_gaps` | Drawing with blocks + intentional ribbon/grip edits | `BLOCK`/`INSERT`, intentional GUI-only actions absent from `.LOG` (must be flagged as `unknown`/gap when DXF is correlated) | Pending AutoCAD capture |
| `s05_edge_cases_multiline` | Interrupted or resumed session | Mid-session `LOGFILEON`, truncated command, unknown command/alias, non-ASCII text in `MTEXT` | Pending AutoCAD capture |

## Recording & Verification Protocol

1. Follow the recording checklist in [tests/fixtures/sessions/README.md](../tests/fixtures/sessions/README.md).
2. Scrub any personal Windows paths (`C:\Users\<name>\...`) or private block names only if they appear outside raw command evidence—or better, record inside a neutral folder such as `C:\CADLearnSessions\s01\`.
3. Record exact AutoCAD version, DXF release version (e.g., AutoCAD 2018 ASCII DXF), decimal precision, and SHA-256 digests in `tests/fixtures/sessions/manifest.json`.
4. Author `expected.json` independently by hand from the actual drafting session, tagging each expected fact as `observed_log`, `established_geometry`, `inferred`, or `unknown`.
