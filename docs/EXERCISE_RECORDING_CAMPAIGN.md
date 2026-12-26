# 30-Exercise Tiered 2D Human Recording Campaign

**Purpose:** Reproducible data-collection specification for compiling CADLearn's deterministic, AI-free Knowledge Base (`cadl.knowledge.kb` `1.0.0`) from genuine AutoCAD `2025–2027` human interaction recordings.  
**Runbook:** Follow [.agents/skills/cad-exercise-recording/SKILL.md](../.agents/skills/cad-exercise-recording/SKILL.md) for recording, scrubbing, replay parity, and KB compilation.  
**Separation Rule:** This document contains **exercise specifications only**. Observed recordings live separately under `tests/fixtures/exercises/<exercise_id>/` (or external staging `C:\CADLearnSessions\<exercise_id>\` before scrubbing) and are **never** fabricated or marked complete prior to genuine recording and replay verification.

> **Current Campaign Status:** `0 / 30` manual `human_manual` recordings completed. Exercise 1 (`t1_01_ortho_datum_frame`) has **passed live-observer qualification** in AutoCAD `2027` via rebuilt `Cadl.Autocad.Live.dll` (`83b0addf...`, `operator_kind: "gui_automation_qual"` — see `docs/HOST_QUALIFICATION.md` Section 9), unblocking genuine human recording of Exercises 1–30.

---

## 1. Ground Rules & Epistemic Hygiene

1. **No single prescribed command script:** Every exercise defines *what* target geometry and relationships must exist—never one mandatory command sequence. Different legitimate workflows (e.g., `LINE` loop vs `RECTANG` vs `PLINE`, `FILLET` vs bulged `PLINE` vs `ARC`+`TRIM`, `MIRROR` vs direct symmetric drafting) are explicitly welcome so `cadl-knowledge` retains multi-path alternatives.
2. **Preserve ordinary human corrections:** Do **not** discard organic drafting slips (`*Cancel*`, `U`/`UNDO`, wrong `FILLETRAD`, `ERASE`+redraw, stray overshoot fixed with `TRIM`, layer change after draw). Those events feed the Pitfall Catalog (`cadl.knowledge.kb` `pitfalls`).
3. **Neutral path, metric units & zero PII:** Record inside `C:\CADLearnSessions\<exercise_id>\` on explicit template units (`-UNITS` / `$INSUNITS = 4` **and** `MEASUREMENT = 1` for metric mm so AutoCAD does not default `$MEASUREMENT = 0` and emit `UNITS_HEADER_CONFLICT`). Write `exercise.json` in **UTF-8 without BOM** (PowerShell 5.1 `Set-Content -Encoding UTF8` adds a BOM). Never include customer drawings, proprietary blocks, or personal desktop paths.
4. **Recording workflow per exercise:**
   - Open a clean disposable template drawing inside `C:\CADLearnSessions\<exercise_id>_input\`.
   - `NETLOAD` the CLR-matching `Cadl.Autocad.Live.dll` (`net10.0-windows` for AutoCAD `2026.1.2+`/`2027`; `net8.0-windows` for AutoCAD `2025`–`2026.1.1`).
   - Run `CADL_RECORD_START`, draft naturally (use `CADL_RECORD_MARK_STAGE` between major logical phases when helpful), then run `CADL_RECORD_STOP`.
   - Record provenance truthfully in `exercise.json` (`operator_kind`: `"human_manual"` vs `"gui_automation_qual"` — never label automated GUI checks as human recordings).
5. **Standard validation evidence for every completed exercise:**
   - `session.manifest.json` (`status: "completed"`, `host_clr`, `autocad_release`, `drawing_sha256` matching exported `drawing.dxf`).
   - `events.jsonl` passing `cadl trace-replay --trace events.jsonl` with **exit `0`**, zero `open_commands`, zero `warnings`, and `matched: true` on every `SceneKeyframe` checksum.
   - `drawing.dxf` (`AC1032` ASCII, 16-decimal precision) passing `cadl analyze --dxf drawing.dxf --feature-graph --defects` with expected entity families and no unintended defects (unless intentional recovery/defect exercise).
   - `session.log` (when `LOGFILEON` active) verified scrubbed for personal paths.
   - `cadl kb-build` run twice over the staged exercise directory confirming **byte-identical** `cadl.knowledge.kb` SHA-256 output.
6. **Common completion criteria:** All files present under a scrubbed directory, SHA-256 digests recorded, replay parity verified, `exercise.json` authored (`exercise_id`, `tier`, `operator_kind`, `notes`), zero unintended source mutation, and PII scan clean.

### Directory Separation

- **Specifications (Git-tracked):** `docs/EXERCISE_RECORDING_CAMPAIGN.md` (this file).
- **Observed Recordings (separate, populated only after genuine capture):** `tests/fixtures/exercises/<exercise_id>/` containing `events.jsonl`, `session.manifest.json`, `drawing.dxf`, optional `session.log`, `exercise.json`, and `notes.md`. See [tests/fixtures/exercises/README.md](../tests/fixtures/exercises/README.md).

---

## 2. Campaign Overview (30 Exercises, 6 Tiers)

| Tier | Theme | Count | IDs | Complexity Range |
| --- | --- | --- | --- | --- |
| Tier 1 | Basic primitives & geometric relationships | 5 | `t1_01`–`t1_05` | 4–12 entities |
| Tier 2 | Editing operations & corrections | 5 | `t2_01`–`t2_05` | 6–16 entities |
| Tier 3 | Multi-step construction workflows | 5 | `t3_01`–`t3_05` | 10–24 entities |
| Tier 4 | Repetition, arrays, layers & blocks | 5 | `t4_01`–`t4_05` | 12–40 entities |
| Tier 5 | Annotation & presentation | 5 | `t5_01`–`t5_05` | 12–30 entities |
| Tier 6 | Mixed workflows, alternative paths & recovery | 5 | `t6_01`–`t6_05` | 18–50+ entities |

---

## 3. Tier 1 — Basic Primitives and Geometric Relationships

### `t1_01_ortho_datum_frame` (Tier 1 — **Exercise 1 Live Qualification Target**)
- **Target geometry & expected entities:** Closed rectangular datum plate `100 × 60 mm` at `(0,0)`, one internal centerline or datum reference segment, and one centered/offset `CIRCLE` hole (`R = 8 mm`). Expected: `LWPOLYLINE` (or 4 `LINE`s), `LINE` (datum/centerline), `CIRCLE` (3–6 entities).
- **Required complexity:** Low (3–6 entities, WCS only, 1–2 layers).
- **Suggested difficulty:** Beginner.
- **Target behaviors / relationships & valid variations:** Explicit metric unit setup (`$INSUNITS = 4`), `endpoint_coincident`, concentric/center snapping, `RECTANG` vs `LINE` loop vs `PLINE` variations; ordinary cursor hover jitter and optional single `UNDO`/retry.
- **Expected validation evidence:** `session.manifest.json`, `events.jsonl` (`cadl trace-replay` exit `0`, keyframe `matched: true`), `drawing.dxf` (`cadl analyze --dxf --feature-graph` showing closed outline + circle), SHA-256 digests, and `operator_kind` tag.
- **Completion criteria:** Rebuilt `Cadl.Autocad.Live.dll` (`83b0addf...`) loads cleanly, captures start/end keyframes + real geometry delta(s) + stop event cleanly, passes `trace-replay` with zero warnings, and passes `kb-build` byte-identity smoke test.
- **Status:** `OPEN — Not Recorded (human_manual)` *(rebuilt `Cadl.Autocad.Live.dll` `83b0addf...` observer qualification **PASS** via `gui_automation_qual`, `sess_1a746b51399a491383dd825ceae85a1e`; see `docs/HOST_QUALIFICATION.md` Section 9)*

### `t1_02_concentric_ring_flange` (Tier 1)
- **Target geometry & expected entities:** Two concentric `CIRCLE`s (`Ø80`, `Ø40 mm`) plus vertical/horizontal quadrant crosshair `LINE`s (4 entities).
- **Required complexity:** Low (4–6 entities, single datum center).
- **Suggested difficulty:** Beginner.
- **Target behaviors / relationships & valid variations:** `concentric` relation, `CEN`/`QUA` OSNAP picks, diameter (`D`) vs radius (`R`) entry modes, crosshair via `LINE` vs `XLINE` clipped later.
- **Expected validation evidence:** Trace replay parity + `feature_graph` detects `concentric` + `endpoint_coincident`; DXF confirms radii `40` and `20`.
- **Completion criteria:** Common criteria met; at least one `concentric` relation confirmed in `feature_graph`.
- **Status:** `OPEN — Not Recorded`

### `t1_03_slot_and_arcs` (Tier 1)
- **Target geometry & expected entities:** Stadium slot (`L = 70 mm`, `W = 20 mm`) built from two parallel edges and two semicircular end arcs (`LINE` + `ARC`, or closed bulged `LWPOLYLINE`).
- **Required complexity:** Low (2–6 entities).
- **Suggested difficulty:** Beginner.
- **Target behaviors / relationships & valid variations:** Tangency transitions (`parallel_offset`, `tangent_fillet_candidate`), `PLINE` arc-mode vs `ARC` + `LINE` vs two `CIRCLE`s + tangent `LINE`s + `TRIM`.
- **Expected validation evidence:** Trace replay parity + closed profile confirmed in DXF (`gap_tol` clean).
- **Completion criteria:** Common criteria met; closed stadium slot geometry matches `70 × 20` extents.
- **Status:** `OPEN — Not Recorded`

### `t1_04_triangle_perp_reference` (Tier 1)
- **Target geometry & expected entities:** Right triangle (`80 × 50 mm`) with an altitude/perpendicular construction line dropped from the right-angle vertex to the hypotenuse and a midpoint reference tick (5–7 entities).
- **Required complexity:** Low (5–8 entities).
- **Suggested difficulty:** Beginner.
- **Target behaviors / relationships & valid variations:** `PER` and `MID` object snaps, angled line construction, `XLINE`/construction helper vs direct `LINE`, temporary helper retained or erased.
- **Expected validation evidence:** Trace replay parity + `endpoint_coincident` graph + `PromptedForPoint` picks correlated to triangle vertices.
- **Completion criteria:** Common criteria met; triangle vertices and perpendicular foot verified in DXF.
- **Status:** `OPEN — Not Recorded`

### `t1_05_tangent_belt_loop` (Tier 1)
- **Target geometry & expected entities:** Two unequal `CIRCLE`s (`R = 25`, `R = 12 mm`, center distance `90 mm`) connected by two external common tangent `LINE`s (4 entities).
- **Required complexity:** Low–Medium (4–8 entities).
- **Suggested difficulty:** Easy–Intermediate.
- **Target behaviors / relationships & valid variations:** `TAN` OSNAP deferred picking, `parallel`/symmetric envelope (`bilateral_symmetry`), optional `MIRROR` of the first tangent line across center axis.
- **Expected validation evidence:** Trace replay parity + tangency verified within DXF tolerance + `bilateral_symmetry` detected when mirrored or drafted symmetrically.
- **Completion criteria:** Common criteria met; zero gap/kink at tangent contacts in `cadl analyze --defects`.
- **Status:** `OPEN — Not Recorded`

---

## 4. Tier 2 — Editing Operations and Corrections

### `t2_01_rounded_plate_fillet_retry` (Tier 2)
- **Target geometry & expected entities:** Closed rectangular plate `120 × 70 mm` with `R = 8 mm` fillets on all four corners (`LWPOLYLINE` with 4 bulged arcs or 4 `LINE`s + 4 `ARC`s).
- **Required complexity:** Low–Medium (1–8 entities, deliberate edit pass).
- **Suggested difficulty:** Easy.
- **Target behaviors / relationships & valid variations:** `FILLET` polyline mode vs corner-by-corner vs bulged `PLINE`; **natural correction:** attempting `FILLET` with default `R = 0` or oversized radius and correcting via `U`/`FILLETRAD` retry.
- **Expected validation evidence:** Trace captures `FILLET` command delta (`modified` handle or `ARC` append) + any cancel/retry pitfall signature; `feature_graph` reports 4 `tangent_fillet_candidate` corners.
- **Completion criteria:** Common criteria met; all 4 corners have `R = 8 mm` tangency with zero `non_tangent_fillet_kink`.
- **Status:** `OPEN — Not Recorded`

### `t2_02_chamfer_gusset_trim` (Tier 2)
- **Target geometry & expected entities:** L-shaped gusset bracket (`100 × 80 mm`, web `25 mm`) with one `10 × 10 mm` `CHAMFER`, one `15 × 20 mm` asymmetric chamfer, and trimmed overlapping corner tails (6–10 entities).
- **Required complexity:** Medium (6–12 entities).
- **Suggested difficulty:** Easy–Intermediate.
- **Target behaviors / relationships & valid variations:** `CHAMFER` symmetric vs asymmetric vs manual `LINE`+`TRIM`; overshoot creation + `TRIM` cleanup (`collinear_trim_split` or erased helper).
- **Expected validation evidence:** Trace captures `modified`/`erased` deltas during trim/chamfer; `feature_graph` detects `chamfer_candidate` edges.
- **Completion criteria:** Common criteria met; closed gusset boundary with zero duplicate/overlapping segments.
- **Status:** `OPEN — Not Recorded`

### `t2_03_offset_pocket_wall` (Tier 2)
- **Target geometry & expected entities:** Outer housing profile (`140 × 90 mm`, rounded or chamfered corners) plus inward `OFFSET` wall (`t = 8 mm`) and one interior stiffener rib extended/trimmed to the inner wall (8–14 entities).
- **Required complexity:** Medium (8–14 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `OFFSET` inward on closed `PLINE` vs individual segments + `FILLET`, `EXTEND`/`TRIM` rib junctions, recovering if offset went to the wrong side (`U` or `ERASE` + redo).
- **Expected validation evidence:** Trace captures `OFFSET` + `EXTEND`/`TRIM` handle lifecycle; `feature_graph` reports `parallel_offset` pairs.
- **Completion criteria:** Common criteria met; inner wall sits uniformly `8 mm` inside outer boundary.
- **Status:** `OPEN — Not Recorded`

### `t2_04_mirror_extend_cleanup` (Tier 2)
- **Target geometry & expected entities:** Symmetric T-slot mounting flange half drafted first, mirrored across centerline, then extended/trimmed across the seam with one centerline `LINE` erased or kept on construction layer (10–16 entities).
- **Required complexity:** Medium (10–16 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `MIRROR` (keep vs erase source), duplicate seam cleanup (`OVERKILL` or manual `ERASE`), `bilateral_symmetry`, accidental duplicate detection if left behind.
- **Expected validation evidence:** Trace captures `MIRROR` batch append + cleanup; `cadl analyze --defects` checks zero unintended duplicate segments.
- **Completion criteria:** Common criteria met; symmetric geometry verified on both sides of axis.
- **Status:** `OPEN — Not Recorded`

### `t2_05_stretch_rotate_correction` (Tier 2)
- **Target geometry & expected entities:** Stepped bracket initially drafted `80 mm` wide, then widened to `105 mm` via `STRETCH` (or `MOVE` + `EXTEND`), with an angled tab rotated `25°` after an initial wrong-sign rotation corrected with `U` or second `ROTATE` (8–14 entities).
- **Required complexity:** Medium (8–16 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `STRETCH` crossing-window edits, `ROTATE` sign reversal recovery (`UndoAndReconstruct` or `PropertyPatchup` pitfall), `MOVE` basepoint discipline.
- **Expected validation evidence:** Trace captures `modified` deltas showing dimensional shift and recovery sequence; DXF confirms final `105 mm` width and `25°` tab angle.
- **Completion criteria:** Common criteria met; final state clean with recorded edit/recovery history preserved.
- **Status:** `OPEN — Not Recorded`

---

## 5. Tier 3 — Multi-Step Construction Workflows

### `t3_01_xline_scaffold_plate` (Tier 3)
- **Target geometry & expected entities:** Mounting plate (`160 × 100 mm`) built from orthogonal `XLINE` construction scaffold, 4 corner holes (`Ø12 mm`), 1 central bore (`Ø32 mm`), and rounded outer corners (`R = 12 mm`). Construction lines retained on dedicated layer or hidden (12–20 entities).
- **Required complexity:** Medium (12–20 entities, construction + geometry layers).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** Top-down `XLINE` -> `OFFSET` -> `TRIM` -> `FILLET` peel vs `RECTANG` + `OFFSET` + `CIRCLE` hole layout; `ExecutesInFrame` + `SnapsToGeometry` DAG edges.
- **Expected validation evidence:** Trace captures scaffold creation and downstream geometry referencing scaffold intersections; `feature_graph` extracts `collinear_trim_split`, `parallel_offset`, `bilateral_symmetry`, and `tangent_fillet_candidate`.
- **Completion criteria:** Common criteria met; all 5 hole centers match symmetric datum offsets.
- **Status:** `OPEN — Not Recorded`

### `t3_02_rotated_ucs_rib_plate` (Tier 3)
- **Target geometry & expected entities:** Base plate in WCS carrying a rectangular sub-pocket and 2 mounting holes aligned in a local frame rotated `35°` and translated `(40, 25)` (10–18 entities).
- **Required complexity:** Medium (10–18 entities, non-world `UCS`).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `UCS` origin/Z-rotation -> ortho drafting -> restore `UCS World` vs manual polar coordinates / `ROTATE` after drafting in WCS. Tests `rotated_frame_cluster` extraction and frame-normalized DAG equivalence.
- **Expected validation evidence:** Trace records `UCS` change events (if `UCS` path used) and final DXF shows `35°` cluster detected by `cadl analyze --feature-graph`.
- **Completion criteria:** Common criteria met; sub-pocket aligns at `35°` within angular tolerance (`near_ortho_drift` clean).
- **Status:** `OPEN — Not Recorded`

### `t3_03_stepped_shaft_profile` (Tier 3)
- **Target geometry & expected entities:** Half-section stepped shaft (`3` stepped diameters, chamfers, relief undercut, and center axis) mirrored to form full profile (16–24 entities).
- **Required complexity:** Medium (16–24 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** Centerline-first incremental axial `OFFSET` + `TRIM` vs `PLINE` polyline tracing + `MIRROR`; relief fillet/undercut sequencing; `bilateral_symmetry`.
- **Expected validation evidence:** Trace captures axial construction order and mirror step; DXF confirms exact symmetry across shaft axis.
- **Completion criteria:** Common criteria met; stepped widths/diameters closed and symmetric.
- **Status:** `OPEN — Not Recorded`

### `t3_04_architectural_wall_openings` (Tier 3)
- **Target geometry & expected entities:** Small single-room floor-plan shell (`4000 × 3000 mm`, wall thickness `200 mm`, `1` door opening `900 mm` with swing arc, `2` window openings `1200 mm` with sill lines) (18–26 entities).
- **Required complexity:** Medium (18–26 entities, multi-layer `WALL`/`DOOR`/`WIN` or equivalent).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `OFFSET` outer shell -> construction cut lines -> `TRIM` wall breaks -> door arc vs `MLINE`/individual `LINE`s; real-scale meter/mm discipline (`$INSUNITS`).
- **Expected validation evidence:** Trace captures wall breaks and door arc attachment; `feature_graph` identifies `parallel_offset` walls and `collinear_trim_split` openings.
- **Completion criteria:** Common criteria met; wall thickness uniform `200 mm` and door arc hinges on jamb corner.
- **Status:** `OPEN — Not Recorded`

### `t3_05_angled_bracket_dual_arc` (Tier 3)
- **Target geometry & expected entities:** Bent-profile 2D bracket with two mounting bosses (`R = 20 mm`, `R = 14 mm`) connected by a `30°` angled arm blended with `R = 10 mm` internal fillets and concentric bolt holes (12–20 entities).
- **Required complexity:** Medium (12–20 entities).
- **Suggested difficulty:** Intermediate–Hard.
- **Target behaviors / relationships & valid variations:** Construction center-to-center baseline -> boss circles -> offset arm flanks -> `FILLET` blend -> `TRIM` excess arcs vs `PLINE` tangents.
- **Expected validation evidence:** Trace captures multi-stage boss-to-blend order; zero `non_tangent_fillet_kink` defects in DXF.
- **Completion criteria:** Common criteria met; smooth tangent outer profile verified.
- **Status:** `OPEN — Not Recorded`

---

## 6. Tier 4 — Repetition, Arrays, Layers and Blocks

### `t4_01_polar_bolt_circle_flange` (Tier 4)
- **Target geometry & expected entities:** Pipe flange (`OD Ø180`, `ID Ø90`, PCD `Ø140 mm`) with `6` or `8` equally spaced bolt holes (`Ø14 mm`) and centerline bolt circle (12–18 entities or associative array + base circles).
- **Required complexity:** Medium (12–20 entities, radial symmetry).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `ARRAYPOLAR` (associative vs exploded) vs `ROTATE`+`COPY` loop; `polar_repetition` detection; accidental wrong item count fixed via edit or `U`.
- **Expected validation evidence:** Trace records array/copy creation and item count; DXF confirms angular spacing (`60°` or `45°`) and radial PCD equality.
- **Completion criteria:** Common criteria met; all bolt holes evenly distributed on PCD.
- **Status:** `OPEN — Not Recorded`

### `t4_02_linear_vent_slot_grille` (Tier 4)
- **Target geometry & expected entities:** Enclosure panel (`200 × 120 mm`) containing a `2 × 6` rectangular grid of rounded vent slots (`24 × 6 mm`) created via `ARRAYRECT` or repeated `COPY` (14–36 entities).
- **Required complexity:** Medium–High (14–36 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `ARRAYRECT` (rows/cols/spacing) vs `ARRAY` classic vs `COPY`+`OFFSET`; `linear_array_group` extraction; spacing correction via retry or property edit.
- **Expected validation evidence:** Trace captures single seed slot creation preceding grid expansion; `feature_graph` extracts `linear_array_group` (or exploded slot positions).
- **Completion criteria:** Common criteria met; panel encloses 12 evenly pitched slots without overlap.
- **Status:** `OPEN — Not Recorded`

### `t4_03_multilayer_discipline_part` (Tier 4)
- **Target geometry & expected entities:** Mechanical bearing plate split cleanly across `GEOM`, `CENTER`, `HIDDEN`, `DIM`/`CONSTRUCTION` layers with distinct colors/linetypes (`Continuous`, `CENTER`, `DASHED`) and one entity moved from `0` to its proper layer after creation (14–22 entities).
- **Required complexity:** Medium (14–22 entities, 4+ layers).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** Layer-first drafting vs draw-on-`0`-then-`MATCHPROP`/`CHPROP`; tests `PropertyPatchup` pitfall detection and `LAYER_DISCIPLINE_ANOMALY` sensitivity.
- **Expected validation evidence:** Trace captures layer creation, entity layer migration (`modified` delta), and final `drawing.dxf` layer table (`linetype`/`lineweight`).
- **Completion criteria:** Common criteria met; zero geometry left erroneously on layer `0` (unless documented).
- **Status:** `OPEN — Not Recorded`

### `t4_04_block_definition_and_inserts` (Tier 4)
- **Target geometry & expected entities:** One reusable local `BLOCK` definition (e.g., hex bolt head or door symbol, `6–8` internal primitives) inserted `4` times across a mounting plate with at least two rotations (`0°`, `90°`, `180°`) and one non-default scale (12–20 top-level/insert entities).
- **Required complexity:** Medium–High (block table + 4 `INSERT`s).
- **Suggested difficulty:** Intermediate–Hard.
- **Target behaviors / relationships & valid variations:** `BLOCK` -> `INSERT` (including picking correct basepoint vs fixing wrong basepoint with `MOVE`/`BEDIT`), `COPY`+`ROTATE` of existing `INSERT` vs fresh `INSERT` calls.
- **Expected validation evidence:** Trace captures `BLOCK`/`INSERT` commands and insertion transforms; DXF preserves block definition and 4 `INSERT` records.
- **Completion criteria:** Common criteria met; `cadl analyze --dxf` lists all `INSERT` counts and transforms cleanly.
- **Status:** `OPEN — Not Recorded`

### `t4_05_path_or_radial_sprocket_teeth` (Tier 4)
- **Target geometry & expected entities:** Simplified `12`-tooth gear/sprocket wheel profile with central bore, keyway notch, and repeated tooth profile (16–40 entities).
- **Required complexity:** High (16–45 entities).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** Seed tooth (`LINE`+`ARC` or `PLINE`) -> `ARRAYPOLAR` -> `TRIM` root ring vs `EXPLODE` + `JOIN`; keyway `RECTANG` + `TRIM` on bore circle.
- **Expected validation evidence:** Trace captures radial tooth expansion + keyway cut; `feature_graph` identifies `polar_repetition` and `concentric` pitch/root/bore circles.
- **Completion criteria:** Common criteria met; closed keyway bore and uniform 12-tooth angular pitch verified.
- **Status:** `OPEN — Not Recorded`

---

## 7. Tier 5 — Annotation and Presentation

### `t5_01_linear_aligned_dim_plate` (Tier 5)
- **Target geometry & expected entities:** Stepped bracket plate (`120 × 70 mm` with `30°` bevel) fully annotated with `DIMLINEAR` overall/step dimensions and one `DIMALIGNED` bevel dimension (12–18 entities).
- **Required complexity:** Medium (12–18 entities, geometry + dimensions).
- **Suggested difficulty:** Easy–Intermediate.
- **Target behaviors / relationships & valid variations:** Geometry-before-annotation DAG dependency (`anchor`), clean OSNAP picking to vertices rather than arbitrary points, layer switch to `DIM`.
- **Expected validation evidence:** Trace records dimensions placed strictly after target edges; DXF stores associative/anchored `DIMENSION` entities with zero `dimension_override_mismatch`.
- **Completion criteria:** Common criteria met; measured vs displayed dimension values match exactly.
- **Status:** `OPEN — Not Recorded`

### `t5_02_hatch_section_with_island` (Tier 5)
- **Target geometry & expected entities:** Rectangular cross-section (`100 × 60 mm`) containing one circular and one rectangular cutout island, filled with `ANSI31` (or `ANSI32`) `HATCH` respecting islands (10–16 entities).
- **Required complexity:** Medium (10–16 entities, closed loop + islands).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** `HATCH` pick-point vs select-objects boundary, hatch scale/angle adjustment after initial overly dense/sparse preview (`PropertyPatchup`).
- **Expected validation evidence:** Trace captures closed boundaries prior to `HATCH` append and any scale revision; DXF stores `HATCH` pattern name and loop/island geometry.
- **Completion criteria:** Common criteria met; hatch encloses outer region without filling interior islands.
- **Status:** `OPEN — Not Recorded`

### `t5_03_radial_angular_dim_detail` (Tier 5)
- **Target geometry & expected entities:** Curved mounting lug (`R = 25`, `R = 12 mm`, `45°` V-notch) annotated with `DIMRADIUS`, `DIMDIAMETER`, `DIMANGULAR`, and `CENTERMARK`/`CENTERLINE` (12–18 entities).
- **Required complexity:** Medium (12–18 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** Arc/circle annotation order, radial vs diameter convention on full circles vs partial arcs, center-mark placement before angular reference.
- **Expected validation evidence:** Trace captures radial/diameter/angular dimensions; DXF confirms exact nominal values with no manual text override.
- **Completion criteria:** Common criteria met; all 4 annotation types present and readable without overlap.
- **Status:** `OPEN — Not Recorded`

### `t5_04_text_mtext_leader_notes` (Tier 5)
- **Target geometry & expected entities:** Small machined block outline carrying `1` `TEXT` title/label, `1` multi-line `MTEXT` general-notes block, and `2` `MLEADER`/`LEADER` callouts (e.g., chamfer note, hole spec) (14–22 entities).
- **Required complexity:** Medium (14–22 entities).
- **Suggested difficulty:** Intermediate.
- **Target behaviors / relationships & valid variations:** Leader arrow snapped to feature before text entry, `MTEXT` sizing/wrap adjustment, `TEXT` vs `MTEXT` choice for short labels.
- **Expected validation evidence:** Trace records annotation creation after referenced features; DXF stores text/mtext strings (scrubbed of PII) and insertion points.
- **Completion criteria:** Common criteria met; zero personal names or customer text embedded in notes.
- **Status:** `OPEN — Not Recorded`

### `t5_05_annotated_title_border_layout` (Tier 5)
- **Target geometry & expected entities:** Simple `A4`/`A3`-proportion border frame with corner title block grid, scale note, one hatched & dimensioned plate view inside, and `DIMENSION` override deliberately **avoided** (20–30 entities).
- **Required complexity:** Medium–High (20–30 entities, presentation framing).
- **Suggested difficulty:** Intermediate–Hard.
- **Target behaviors / relationships & valid variations:** Model-space border framing vs layout separation (keep primary geometry in Model Space per CADLearn analyzer), `RECTANG` + `OFFSET` title grid, `TEXT` alignment.
- **Expected validation evidence:** Trace captures framing + notes sequence; `cadl analyze --dxf` extracts model-space geometry/annotations cleanly.
- **Completion criteria:** Common criteria met; units header consistent with title-block note.
- **Status:** `OPEN — Not Recorded`

---

## 8. Tier 6 — Mixed Workflows, Alternative Construction Paths and Recovery

### `t6_01_twin_path_bracket_peel_vs_direct` (Tier 6)
- **Target geometry & expected entities:** Identical rounded slotted bracket (`140 × 80 mm`, `R = 10 mm` corners, `1` slot, `2` bolt holes) constructed via **peel-and-modify** (`RECTANG` -> `FILLET` -> `OFFSET`/construction -> `TRIM` -> `ARRAY`/`MIRROR`) in this recording (compare later against `t6_02`) (16–24 entities).
- **Required complexity:** High (16–24 entities).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** Intentional Variant A for **same target geometry** so `cadl-knowledge` proves multi-path motif clustering (`motif_id` shared across `t6_01` and `t6_02`, distinct `variant_id`s).
- **Expected validation evidence:** Trace replay parity + DXF geometry matches `t6_02` target envelope/holes within tolerance.
- **Completion criteria:** Common criteria met; paired target tag recorded in `exercise.json` (`notes` referencing `t6_02`).
- **Status:** `OPEN — Not Recorded`

### `t6_02_twin_path_bracket_ucs_pline` (Tier 6)
- **Target geometry & expected entities:** **Same target geometry** as `t6_01` (`140 × 80 mm` rounded slotted bracket, `R = 10 mm`, `1` slot, `2` bolt holes), constructed via an **independent valid path** (e.g., direct bulged `PLINE` + local `UCS` + `COPY`/explicit `CIRCLE`s) (12–20 entities).
- **Required complexity:** High (12–20 entities).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** Intentional Variant B proving geometric validity != single canonical command sequence; exercises `cadl-knowledge` alternative-path retention and `cadl-planner` ranking.
- **Expected validation evidence:** Trace replay parity + `kb-build` over `{t6_01, t6_02}` retains **2** distinct valid `WorkflowVariantDto` paths without erasing either.
- **Completion criteria:** Common criteria met; both paths geometrically equivalent against target scene.
- **Status:** `OPEN — Not Recorded`

### `t6_03_recovery_bad_units_and_dim_override` (Tier 6)
- **Target geometry & expected entities:** Small fixture block started under mismatched/wrong units or containing an intentional temporary `DIM` text override & tiny open gap, explicitly **diagnosed and repaired** mid-session (`UNITS`/`SCALE`, real geometry fix, override cleared, corner closed) (16–26 entities).
- **Required complexity:** High (16–26 entities, multi-step repair).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** Real `UndoAndReconstruct`, `EraseAndRedraw`, and `PropertyPatchup` pitfall recovery sequences; tests trace capture across destructive cleanup and repair.
- **Expected validation evidence:** Trace retains the mistake + recovery steps verbatim; final DXF passes `cadl analyze --defects` clean (or documents any residual intentionally kept defect).
- **Completion criteria:** Common criteria met; `notes.md` documents what failed and how the human operator repaired it.
- **Status:** `OPEN — Not Recorded`

### `t6_04_complex_assembly_plate_full_stack` (Tier 6)
- **Target geometry & expected entities:** Complete 2D sub-assembly base plate combining rotated `UCS` lug (`20°`), `ARRAYPOLAR` bolt ring (`6×`), `BLOCK` dowel symbol (`2×`), `GEOM`/`CENTER`/`HIDDEN`/`HATCH`/`DIM` layers, `ANSI31` pocket hatch, and linear/radial/leader annotations (30–50+ entities).
- **Required complexity:** High (30–50+ entities, all core features combined).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** End-to-end human CAD workflow ordering (units -> layers -> scaffold -> primary -> modifiers -> repetition -> hatch -> dimensions -> leaders -> final audit).
- **Expected validation evidence:** Trace replay parity across long command sequence with multiple `CADL_RECORD_MARK_STAGE` checkpoints; `feature_graph` extracts multiple concurrent relation families.
- **Completion criteria:** Common criteria met; all layers/blocks/hatches/dimensions verified in final DXF.
- **Status:** `OPEN — Not Recorded`

### `t6_05_unseen_holdout_cover_gasket` (Tier 6 — **KB Hold-Out Benchmark**)
- **Target geometry & expected entities:** Asymmetric multi-hole cover gasket (`~180 × 130 mm`) featuring mixed corner fillets (`R = 6`, `R = 14 mm`), internal cut pocket, `1` linear bolt row (`3×`), `1` circular cutout with polar holes (`4×`), centerline crosshairs, and basic dimensions (24–40 entities).
- **Required complexity:** High (24–40 entities).
- **Suggested difficulty:** Hard.
- **Target behaviors / relationships & valid variations:** **Held out from `kb-build` training set** so `cadl plan` + `cadl teach` can be evaluated honestly on unseen real human-authored DXF geometry (`exact_match`, alternative paths, fallback count, and human feedback review).
- **Expected validation evidence:** Full recording validated via `trace-replay` + DXF analyzed independently + evaluated against KB compiled from `t1_01`–`t6_04` (marked explicitly as hold-out in `exercise.json`).
- **Completion criteria:** Common criteria met; kept excluded from training KB during benchmark runs and documented honestly in qualification report.
- **Status:** `OPEN — Not Recorded`

---

## 9. Batch Reproducibility Check (After Recording Batches)

Once real recordings populate `tests/fixtures/exercises/<exercise_id>/` (excluding `t6_05` during hold-out testing):

```powershell
cargo run -p cadl-cli -- kb-build --exercises tests/fixtures/exercises --out knowledge/cadl_kb.json
cargo run -p cadl-cli -- kb-build --exercises tests/fixtures/exercises --out "$env:TEMP\cadl_kb_check.json"
(Get-FileHash knowledge/cadl_kb.json -Algorithm SHA256).Hash -eq (Get-FileHash "$env:TEMP\cadl_kb_check.json" -Algorithm SHA256).Hash
```

Expected result: `True` (byte-identical deterministic KB JSON).
