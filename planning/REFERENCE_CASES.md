# CADLearn — Reference Cases & Real AutoCAD Benchmark Suite

Real AutoCAD 2024–2027 paired sessions (`.LOG` from `LOGFILEON` + ASCII `.DXF` from `DXFOUT`) live in [tests/fixtures/sessions/](../tests/fixtures/sessions/README.md). Synthetic unit-test inputs live inside each crate's own `tests/` directory and **never** replace real captures for G5 verification.

## Planned Phase 1B Golden Benchmark Suite (`s01–s05`)

| Session ID | Drafting Scenario | Key Behaviors Under Test | Status |
| --- | --- | --- | --- |
| `s01_autocad2027_2d_plate` | Clean 2D plate with limits, units, dimstyle, xlines, plines, hatch, lines, arc, circles, undo, fillet, dimlinear, offset | `LIMITS`, `-UNITS`, `-DIMSTYLE`, `XLINE`, `PLINE` (+Arc/Close), `-HATCH` (`ANSI31`), `LINE` (abs/rel/polar), `ARC`, `CIRCLE` (R & D), `U` undo echo, `FILLET` + real repeat/`*Invalid selection*`/`*Cancel*`, `DIMLINEAR`, `OFFSET`, `ZOOM E` | **Captured & Verified (11/11 matched)** |
| `s02_modify_undo_recovery` | Part shaped with edits & mistakes | `OFFSET`, `TRIM`, `FILLET`, `CHAMFER`, `COPY`, `MOVE`, `MIRROR`, `ROTATE`, `U`/`UNDO`, `REDO`, `OOPS`, `ERASE` | **Captured & Verified (honest mod/undo gaps)** |
| `s03_layers_hatch_dims` | Multi-layer annotated detail | `-LAYER`, `CLAYER`, two associative `-HATCH`, `DIMLINEAR`, `DIMALIGNED`, `DIMRADIUS`, `-TEXT`, `-MTEXT` (`101 Embedded Object`), `ZOOM`/`PAN`/`REGEN` | **Captured & Verified (10/10 matched)** |
| `s04_blocks_and_gui_gaps` | Drawing with blocks + intentional mouse-only ribbon edit | `-BLOCK`, `-INSERT` (`BOLT` x2), mouse-only ribbon `Circle` absent from `.LOG` | **Captured & Verified (GUI gap flagged)** |
| `s05_edge_cases_multiline` | Interrupted/mid-session log & non-ASCII text | Pre-existing `RECTANG` before `LOGFILEON`, unknown command (`NOTACOMMAND`), non-ASCII `-MTEXT` | **Captured & Verified (error + gap flagged)** |

## Recording & Verification Protocol

1. Follow the recording checklist in [tests/fixtures/sessions/README.md](../tests/fixtures/sessions/README.md).
2. Scrub any personal Windows paths (`C:\Users\<name>\...`) or private block names only if they appear outside raw command evidence—or better, record inside a neutral folder such as `C:\CADLearnSessions\s01\`.
3. Record exact AutoCAD version, DXF release version (e.g., AutoCAD 2018 ASCII DXF), decimal precision, and SHA-256 digests in `tests/fixtures/sessions/manifest.json`.
4. Author `expected.json` independently by hand from the actual drafting session, tagging each expected fact as `observed_log`, `established_geometry`, `inferred`, or `unknown`.
