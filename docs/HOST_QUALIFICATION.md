# AutoCAD Host Qualification Report (`Slice B`)

**Date:** `2026-12-26`  
**Git baseline:** `b2dfaa5` (Slice B) + headless qualification commit `640d8e1` + live-observer qualification fixes in this commit  
**Overall Disposition:** **PASS WITH STATED LIMITS — Slice C (`crates/cadl-knowledge`) AUTHORIZED** (Headless AutoCAD `2027` `accoreconsole.exe`: **PASS**; Live AutoCAD `2027` `acad.exe`: **PASS** interactive `live_qual_02`; AutoCAD `2025` `.NET 8`: **NOT VERIFIED — host absent**)

> Successful compilation and offline bridge tests are **not** treated as proof of AutoCAD host compatibility. Every status below reflects direct execution evidence captured on this machine.

---

## 1. Host Environment & Verified Versions

| Component | Exact Observed Value |
| --- | --- |
| OS | Windows 11 x64 (Build `26300`) |
| Rust / Cargo | `rustc 1.100.0` / `cargo 1.100.0` |
| Installed `.NET` SDKs | `8.0.428`, `10.0.405` (`C:\Program Files\dotnet\sdk`) |
| Installed `.NET` Runtimes (relevant) | `Microsoft.NETCore.App 10.0.12`, `Microsoft.WindowsDesktop.App 10.0.12`, `Microsoft.AspNetCore.App 10.0.0` |
| AutoCAD `2027` `acad.exe` | `C:\Program Files\Autodesk\AutoCAD 2027\acad.exe` — `R26.0.60.0.0` |
| AutoCAD `2027` `accoreconsole.exe` | `C:\Program Files\Autodesk\AutoCAD 2027\accoreconsole.exe` — `26.0.60.0.0` (`X.60.0.0`) |
| AutoCAD `2027` Managed DLLs | `accoremgd.dll`, `acdbmgd.dll`, `acmgd.dll` — all `26.0.60.0.0` |
| AutoCAD `2027` Host Runtime Config | `acdbmgd.runtimeconfig.json` (`tfm: "net10.0"`, `Microsoft.NETCore.App` / `WindowsDesktop.App` / `AspNetCore.App` `10.0.0`). **Neither `accoreconsole.runtimeconfig.json` nor `acad.runtimeconfig.json` exists in AutoCAD 2027.** |
| AutoCAD `2025` (`R25.0`, `.NET 8`) | **Not installed** (`C:\Program Files\Autodesk\AutoCAD 2025\{acad,accoreconsole}.exe` both absent) |
| NuGet Packages (`net8.0-windows`) | `AutoCAD.NET.Core 25.0.0`, `AutoCAD.NET 25.0.1` (`25.0.0` broken `-V058` pin; `25.0.2` targets `net10.0`) |
| NuGet Packages (`net10.0-windows`) | `AutoCAD.NET.Core 26.0.0`, `AutoCAD.NET 26.0.0` |
| Rebuilt `Cadl.Autocad.Core.dll` (`net10.0-windows`) | SHA-256 `100a0c6edbe3b47142de20496a663a41dbb6fd51f6da4fd4b129c75e7553ddc7` (`net8.0-windows`: `323fb68ae31b151b23a65e863ad978f6187a2f53e18666ef6e35a927ee992cb7`) |
| Rebuilt `Cadl.Autocad.Live.dll` (`net10.0-windows`) | SHA-256 `3eb19ae693dc9025a5c414fd3f4f12f11f4f4e13ef4b95807fb8d1bb16b2a37a` |
| Qualification Source Drawing | `tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf` (SHA-256 `17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`) |

---

## 2. Real-Host Bugs Caught & Fixed During Qualification

Offline compilation and mock bridge tests missed all of these; every single one was caught by real AutoCAD `2027` execution:

### A. Headless Qualification Fixes (`640d8e1`)
1. **Missing `accoreconsole.runtimeconfig.json` (`crates/cadl-bridge/src/clr.rs`):** AutoCAD `2027` ships `acdbmgd.runtimeconfig.json` rather than `accoreconsole.runtimeconfig.json`. Added `resolve_host_runtimeconfig_path()` checking `<exe_stem>.runtimeconfig.json` first and falling back to `acdbmgd.runtimeconfig.json` / `AcDbMgd.runtimeconfig.json`.
2. **Leaked `job.transition.lock` on Windows NTFS (`integrations/autocad/Cadl.Autocad.Core/AtomicProtocol.cs`):** `using FileStream _ = new(...)` stayed open inside `finally { File.Delete(lockPath); }`, causing `IOException` on delete and blocking subsequent `WriteReceipt()`. Fixed by explicitly disposing and nulling `lockStream` before deleting `lockPath`.
3. **Working-copy sharing violation (`integrations/autocad/Cadl.Autocad.Core/AtomicProtocol.cs`):** `accoreconsole.exe /i working_copy.dxf` holds the drawing open, so `File.OpenRead(workingCopyPath)` failed with a sharing violation. Fixed `Sha256FileHex()` to open with `FileShare.ReadWrite | FileShare.Delete`.
4. **`extract_scene` JSON contract mismatch (`integrations/autocad/Cadl.Autocad.Core/HeadlessJobRunner.cs`):** `output_scene.json` emitted `CanonicalEntityRecordDto` (`cadl-trace` shape) omitting `EntitySummaryDto.origin`, causing `cadl analyze --scene` to fail (`missing field 'origin'`). Fixed `extract_scene` to project `origin: "dxf_stored"`, `bbox_2d`, `length`, `area`, and `INSUNITS`-derived `units`.
5. **Working-directory log leakage (`crates/cadl-bridge/src/supervisor.rs`):** `accoreconsole.exe` writes `working_copy_*.log` and `ErrorReports/` into the child process CWD. Fixed `ProcessAccoreExecutor` to set `.current_dir(job_dir.path())` so all host logs stay strictly inside the isolated job directory.

### B. Interactive Live-Observer Fixes (This Commit, Caught in `live_qual_01`)
6. **Cross-language canonical `state_sha256` mismatch (`AtomicProtocol.cs` + `crates/cadl-trace/src/replay.rs`):** C# `System.Text.Json` emits `0` for `0.0`, escapes additional HTML/ASCII chars by default, and writes object properties in declaration order rather than sorted key order, while Rust `serde_json` emits `0.0`. Added matching canonical key-sorted JSON serializers in both Rust and C# (`0.0`/`-0.0` -> `0`, exact finite integer-valued floats `< 2^53` without `.0`, ordinal-sorted keys, minimal string escaping).
7. **Unseeded opening baseline keyframe (`crates/cadl-trace/src/replay.rs`):** Starting recording on an existing 13-entity drawing emits a `SceneKeyframe` at `seq: 1` (`command_count: 0`). Replay previously started empty and flagged all 13 pre-existing handles as `missing_handles`. Fixed replay to seed state from an opening baseline keyframe **only** before any `EntityDelta` or command has occurred and **only** when its own canonical `state_sha256` (and `sysvars`, if `SessionStart` was recorded) verifies. Added regression test `seeds_verified_opening_baseline_keyframe_and_rejects_tampered_baseline`.
8. **Observer control commands leaked into trace (`integrations/autocad/Cadl.Autocad.Live/LiveReactorManager.cs`):** `CADL_RECORD_START` emitted an orphan `Ended` event (empty command stack warning), and `CADL_RECORD_STOP` emitted an unclosed `WillStart` (inflating `command_count` to `2` and leaving `nest_depth: 1` on `session_end`). Filtered out `CADL_RECORD_START`/`STOP`/`PAUSE`/`RESUME`/`MARK_STAGE` (ignoring leading `_`/`.`) across command lifecycle reactors.
9. **No-op `ObjectModified` deltas (`integrations/autocad/Cadl.Autocad.Live/LiveReactorManager.cs`):** AutoCAD fired two identical `modified` notifications on handle `30C` right after `appended` (`before == after`). Fixed `OnObjectModified` to skip notifications whose `CanonicalJson(before)` equals `CanonicalJson(after)`.

---

## 3. Qualification Matrix & Observed Evidence

### A. Headless Path — AutoCAD `2027` `accoreconsole.exe` (`net10.0-windows`)

| Test Case | Outcome | Observed Evidence |
| --- | --- | --- |
| `cadl bridge-qualify` (`net10.0-windows` DLL, rebuilt) | **PASS** | `qualified: true`, `host_clr: "net10_windows"`, `worker_clr: "net10_windows"`, SHA-256 `100a0c6edbe3b47142de20496a663a41dbb6fd51f6da4fd4b129c75e7553ddc7` |
| `cadl bridge-qualify` (`net8.0-windows` DLL, rebuilt) | **PASS** | `qualified: false`, refused with `CLR compatibility mismatch (host=Net10Windows, worker=Net8Windows)`, SHA-256 `323fb68ae31b151b23a65e863ad978f6187a2f53e18666ef6e35a927ee992cb7` |
| `q_extract_v4` (`extract_scene` on disposable `s01` DXF, `640d8e1`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, `autocad_version: "26.0"`, `dbmod: 0`, `job.claimed.json` + `receipt.done.json`, `worker_dll_sha256: "22c096e5a7c5..."`, `output_sha256: "03af1e343bb8..."`, **13 entities** extracted (`2 XLINE`, `2 LWPOLYLINE`, `1 HATCH`, `4 LINE`, `1 ARC`, `2 CIRCLE`, `1 DIMENSION`). Round-tripped into `cadl analyze --scene output_scene.json --feature-graph`: **EXIT `0`** (`drawing_diag: 161.245`, `collinear_trim_split: 2`, `endpoint_coincident: 4`, `parallel_offset: 9`). |
| `q_convert` (`convert_dwg_to_dxf` on disposable `s01` DXF, `640d8e1`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, `dbmod: 0`, `receipt.done.json`, `exported.dxf` verified via `cadl analyze --dxf`: **EXIT `0`**, `11` interpreted entities (+ `2 XLINE` unsupported, matching source `s01`). |
| `q_bad_hash` (tampered `worker_dll_sha256`, `640d8e1`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, clean `receipt.failed.json` (`WORKER_EXCEPTION: Worker DLL SHA-256 mismatch`). |
| `q_unimpl` (`execute_plan_steps`, deferred to Slice D, `640d8e1`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, clean `receipt.failed.json` (`WORKER_EXCEPTION: execute_plan_steps is deferred to Slice D`). |
| `q_cancel` (pre-cancelled `job.cancelled.json`, `640d8e1`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, refused execution; zero `job.claimed.json` and zero receipt written. |
| `q_timeout` (interrupted at 1s wall-clock timeout, `640d8e1`) | **PASS** | `TIMEOUT_KILLED`, `LOCK_LEAKED=False`, zero leaked child process. |
| Original drawing isolation (all runs above) | **PASS** | `s01_autocad2027_2d_plate/drawing.dxf` SHA-256 before == after (`17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`). |

### B. Live Observation Path — AutoCAD `2027` `acad.exe` (`net10.0-windows`)

| Test Case | Outcome | Observed Evidence & Limitation |
| --- | --- | --- |
| Automated non-interactive `acad.exe /b live_smoke.scr` (`640d8e1`) | **NOT VERIFIED (Timed Out)** | Timed out after `60s` (`LIVE_TIMEOUT_KILLING_PID=29156`, terminated cleanly); `SESSION_DIR_NOT_CREATED`. Superseded by interactive desktop run below. |
| Interactive desktop run `live_qual_01` (pre-fix `Cadl.Autocad.Live.dll`) | **FAIL (Caught 4 Bugs)** | `session_id: "sess_f7a9bf9d4bd446a38c46a884970a5b6d"`, 19 events (`seq 0..18`). Loaded cleanly (`Command: nil`), captured `LINE` `30C` `(0,0)->(50,0)`, exported `drawing.dxf` (`4e9d799a6c4c730e104a2c592ab4a609a066b68c5239e83ea089f7b1f0cb1c0b`). Failed `cadl trace-replay` parity due to bugs #6–#9 above (both keyframes `matched: false`, 13 `missing_handles`, 2 observer-command warnings, 2 no-op `modified` deltas). |
| Interactive desktop run `live_qual_02` (post-fix `Cadl.Autocad.Live.dll` `3eb19ae693dc...`) | **PASS** | `session_id: "sess_58471cc2e1f14eb1a05432f41d8e1c4c"`, `autocad_release: "26.0s (LMS Tech)"`, `host_clr: "net10_windows"`, `status: "completed"`, 14 events (`seq 0..13`), zero security prompt, `[CADL] Recording stopped cleanly -> C:\CADLearnSessions\live_qual_02`. |
| `cadl trace-replay --trace C:\CADLearnSessions\live_qual_02\events.jsonl` | **PASS** | **EXIT `0`**, `event_count: 14`, `completed_command_count: 1`, `cancelled_command_count: 0`, `failed_command_count: 0`, `open_commands: []`, `warnings: []`, `entities: 14` (`13` baseline + `30C` `LINE` `(0,0)->(50,0)`), zero no-op `modified` deltas. **Cross-language C# == Rust `state_sha256` exact match:** `seq 1` (`609d72eefae9cafdfa3e1f7cf7ca5d52479bc68c82b054114a44ec20e423a8fe`, `matched: true`) and `seq 12` (`980ed1f8aa8b78ef4107967f270d6eef920eb251f14d16be9b42f636729d9a40`, `matched: true`). |
| Paired `DXFOUT` & source isolation (`live_qual_02`) | **PASS** | `drawing.dxf` SHA-256 `6386235a35140f34179ff26d6efde3f20685a8f7b7e4d32d8f6f46d79e28d9e2` matches `session.manifest.json` `paired_dxf_sha256` identically; `cadl analyze --dxf` EXIT `0` confirms handle `"30C"` `LINE` is stored. Source `s01` fixture SHA-256 unchanged (`17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`). |

All four interactive manual checklist steps passed in real AutoCAD `2027` (`acad.exe R26.0.60.0.0`, `net10.0-windows`):
1. Disposable copy opened cleanly at `C:\CADLearnSessions\live_qual_02_input\drawing.dxf`.
2. `NETLOAD` loaded `integrations\autocad\Cadl.Autocad.Live\bin\x64\Release\net10.0-windows\Cadl.Autocad.Live.dll` with `Command: nil`.
3. `CADL_RECORD_START` -> `_.LINE` `0,0` `50,0` Enter -> `CADL_RECORD_STOP` produced complete `session.manifest.json`, `events.jsonl`, and `drawing.dxf`.
4. `cadl trace-replay` exited `0` with `warnings: []`, `open_commands: []`, and `matched: true` on both `SceneKeyframe` records (`seq 1` and `seq 12`).

### C. AutoCAD `2025` (`.NET 8` / `net8.0-windows`)

| Test Case | Outcome | Observed Evidence & Limitation |
| --- | --- | --- |
| `Cadl.Autocad.Core` & `Cadl.Autocad.Live` (`net8.0-windows`) build | **PASS (Build Only)** | Compiled cleanly with `0 Warning(s)`, `0 Error(s)` against `AutoCAD.NET.Core 25.0.0` / `AutoCAD.NET 25.0.1` and emitted `tfm: "net8.0"` `.runtimeconfig.json`. |
| In-host AutoCAD `2025` (`acad.exe` / `accoreconsole.exe`) | **NOT VERIFIED (Host Absent)** | AutoCAD `2025` is not installed on this workstation. No `.NET 8` AutoCAD runtime claim may be made until tested on an AutoCAD `2025`–`2026.1.1` host. |

---

## 4. Remaining Unresolved Limitations
1. **Binary `.DWG` fixture:** Headless qualification used disposable `.dxf` input because no scrubbed public `.dwg` fixture is committed in `tests/fixtures/`. Binary `.DWG` extraction and `DxfOut` conversion should be exercised on a scrubbed `.dwg` sample once added.
2. **Headless `layers` / `blocks` / `length` / `area`:** `HeadlessJobRunner.cs` `extract_scene` currently emits entity records with `bbox_2d: null`, `length: null`, `area: null`, and empty `layers`/`blocks` tables (sufficient for entity/handle/feature-graph inspection; CivKit remains the authoritative source for DXF areas/lengths/layer tables).
3. **`execute_plan_steps`:** Intentionally returns `receipt.failed.json` (`deferred to Slice D`).
4. **Extra `Editor.PromptedForPoint` cursor-tracking samples:** During `LINE`, AutoCAD fired intermediate `prompt_interaction` points (`seq 4–7`, `seq 10`) reflecting cursor rubber-band/hover tracking between the typed endpoints `[0,0,0]` (`seq 3`) and `[50,0,0]` (`seq 8`). All are preserved verbatim; Slice C's provenance DAG should correlate picks with `EntityDelta` endpoints rather than treating every `prompt_interaction` as a committed vertex.
5. **Rebuilt `Cadl.Autocad.Core.dll` headless jobs:** Full headless job cases (`q_extract_v4` through `q_timeout`) passed at commit `640d8e1`; after the `AtomicProtocol.cs` canonical-JSON addition, `bridge-qualify` (`net10.0` `qualified: true`, `net8.0` `qualified: false`) was re-verified and canonical hashing was validated live in AutoCAD `2027`. Full headless job replay should be re-run before Slice D's `execute_plan_steps`.
6. **AutoCAD `2025` (`.NET 8`):** Remains explicitly **NOT VERIFIED (Host Absent)** until tested on an AutoCAD `2025`–`2026.1.1` host.

---

## 5. Slice Authorization
With both **headless AutoCAD `2027` (`accoreconsole.exe`)** and **interactive live AutoCAD `2027` (`acad.exe`)** qualified independently on `net10.0-windows` (and AutoCAD `2025` `.NET 8` kept explicitly `UNVERIFIED`), **Slice C (`crates/cadl-knowledge`) is authorized to proceed.**

---

## 6. Project Validation Ledger & Slice C Smoke Evidence

### Real `live_qual_02` Knowledge Base Smoke Test (Slice C)
- Executed twice via `cadl kb-build --exercises <staged live_qual_02>` (`source_exercise_ids: ["live_qual_02"]`, `trace_sha256: "222b81cf742d5f14fb92ee14bedf8af14a51c445d44ce52db3ac757691252f9b"`, `drawing_sha256: "6386235a35140f34179ff26d6efde3f20685a8f7b7e4d32d8f6f46d79e28d9e2"`).
- Both runs exited `0`, emitting **byte-identical** LF-terminated JSON (`cadl.knowledge.kb` `1.0.0`, SHA-256 **`6B7430D6CD618C5D281D2DA570754AC147D02555E29E69A0F4ABDE50D0EADC0`**), `variant_id: "v_line_38a9c1e7"`, `length_ratio: 0.264999`, `validity.status: "geometrically_valid"`.

### Outstanding Validation Ledger (NOT Closed)

| Item | Status | Notes |
| --- | --- | --- |
| AutoCAD `2027` `accoreconsole.exe` headless suite (`640d8e1`) | **PASS (at `640d8e1`)** | Superseded by Sections 7 & 8 below |
| Default `bin\x64\Release` rebuild + `execute_plan_steps` (Section 8) | **PASS (5/5 scenarios)** | `Cadl.Autocad.Core.dll` `923234af...` (`net10.0-windows`) & `Cadl.Autocad.Live.dll` `83b0addf...` rebuilt with `0 Warning(s), 0 Error(s)` |
| Binary `.DWG` (`AC1032`) runtime round-trip (Section 8) | **PASS (Disposable DWG)** | `extract_scene` (`dbmod: 0`, 13 entities) + `convert_dwg_to_dxf` + `cadl analyze` verified on AutoCAD `2027`-saved `s01_binary.dwg`; committed `.dwg` fixture remains **OPEN** |
| Committed scrubbed binary `.DWG` fixture under `tests/fixtures/` | **OPEN** | Not yet committed in repository; runtime path passed using disposable `AC1032` `.dwg` |
| AutoCAD `2025` (`.NET 8` / `net8.0-windows`) in-host qualification | **OPEN (UNVERIFIED)** | Host absent on this workstation; build-only pass (`e11f7572...` / `63b11280...`) |
| ~30-exercise Tier 1–6 human recording campaign | **OPEN (`0/30` human)** | Campaign plan in `docs/EXERCISE_RECORDING_CAMPAIGN.md`; Exercise 1 live-observer qualification passed (`gui_automation_qual`, Section 9), unblocking genuine human recordings |
| Live re-smoke of rebuilt `Cadl.Autocad.Live.dll` (`83b0addf...`) | **PASS (Section 9)** | Exercise 1 (`t1_01_ortho_datum_frame`, `sess_1a746b51...`) passed `trace-replay`, DXF hash parity, source preservation, and byte-identical `kb-build` |

---

## 7. Headless `execute_plan_steps` Qualification (`AutoCAD 2027`, Post-Slice D `179de68`)

Validated the boundary between `cadl-planner` (pure Rust, simulator equivalence `sim2d`) and real AutoCAD `2027` execution (`accoreconsole.exe 26.0.60.0.0`, `net10.0-windows`, `.NET 10.0.12`, `Cadl.Autocad.Core.dll` SHA-256 `cebefff2c018823728a8b4497711796d693c99a1fab71452420de0a26166eb38`) via reproducible ignored test `crates/cadl-cli/tests/headless_plan_qual.rs` (`cargo test -p cadl-cli --test headless_plan_qual -- --ignored --nocapture`, exit `0` in `37.56s`).

### Two Additional Real-Host Bugs Caught & Fixed in `Cadl.Autocad.Core`
1. **`eLockViolation` (`HeadlessJobRunner.cs`):** `CADL_RUN_JOB` executes with `CommandFlags.Session`, so mutating `doc.Database` threw `eLockViolation` until wrapped in `using DocumentLock _docLock = doc.LockDocument();`.
2. **`eDegenerateGeometry` (`PlanStepExecutor.cs`):** Shrinking a closed `Polyline` to 0 vertices via `RemoveVertexAt` before re-adding filleted vertices threw `eDegenerateGeometry`. Fixed by appending the 8 rounded vertices before removing the original 4 (`NumberOfVertices` never drops below 8).

### Execution & Separate Equivalence Matrix

| Scenario | Plan ID & Operations | Receipt & Provenance | `sim2d` Exact | AutoCAD `2027` Reopen Exact | CivKit Reopen Exact | Output DXF SHA-256 |
| --- | --- | --- | --- | --- | --- | --- |
| 1. KB-aligned structural peel | `plan_structural_peel` (`motif_rounded_plate`: `_RECTANG` -> `_FILLET`) | **Done** (`dbmod: 1`, `step_deltas.jsonl`, no lock leak) | `true` | `true` | `true` | `f9c9216ac770cef14bca6578035fbd43eca21c2bc56ff5a2e9bc3099d56ce1db` |
| 2. Geometrically valid alternative | `plan_direct_primitives` (explicit bulged `_PLINE`) | **Done** (`dbmod: 1`, `step_deltas.jsonl`, no lock leak) | `true` | `true` | `true` | `695c6238b7ec4be6950a76e6ff3e275b7a49a1aa5826bcfbf729514a64d83b29` |
| 3. Unverified fallback plan | `plan_structural_peel` (unpeeled `_ARC`, `unverified_count: 1`) | **Done** (`epistemic` preserved: `UnverifiedSyntheticFallback` — **NOT upgraded**) | `true` | `true` | `true` | `86769ee5669a42dffe9e5d60d26941891c4596af5bd3b9987cceb00685ce441d` |
| 4a. Hatch bad dependency order | `_HATCH` (`boundary=step-002` before creation) | **Failed** (`step_deltas.jsonl`: `"status":"failed"`, `"HATCH step 'step-001' depends on missing/unexecuted boundary step 'step-002'."`) | N/A | N/A | N/A | — |
| 4b. Hatch + dim valid order | `_RECTANG` -> `_HATCH (ANSI31)` -> `_DIMLINEAR` | **Done** (`3` entities: `LWPOLYLINE`, `HATCH`, `DIMENSION`) | N/A | N/A (re-extracted via CivKit) | 3/3 types verified | `22562cf262d1506bbf9835a063fc3d17682f0a65ba5b1353f6cb7ea45980297f` |
| 5a. Invalid geometry failure | `_RECTANG (100x60)` -> `_FILLET (radius=999)` | **Failed** (`lock_leaked: false`, `"FILLET radius 999 too large for rectangle edge lengths (60.00, 100.00)."`) | N/A | N/A | N/A | — |
| 5b. Pre-cancelled job | `job.cancelled.json` passed to real `accoreconsole.exe` | **Refused** (`claimed: false`, `cancelled: true`, `receipt: false`, `lock_leaked: false`) | N/A | N/A | N/A | — |
| 5c. Wall-clock timeout | `timeout_secs: 1` on real `accoreconsole.exe` | **Timeout Killed** (`lock_leaked: false`, `process: CLEAN`) | N/A | N/A | N/A | — |
| Original drawing isolation | `s01_autocad2027_2d_plate/drawing.dxf` & `blank_source.dxf` | **PASS** (`s01_unchanged: true`, `blank_unchanged: true`, `s01_sha: 17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`) | — | — | — | — |

### Known Limitations of `PlanStepExecutor.cs` (Before Slice E)
1. **Implemented subset:** `UCS`, `LAYER`, `LINE`, `RECTANG`, `PLINE`, `CIRCLE`, `ARC`, `FILLET` (closed 4-vertex rectangular polyline), `ARRAYPOLAR`, `HATCH` (`AppendLoop` + `EvaluateHatch(true)`), and `DIMLINEAR` (`RotatedDimension`). Any other command (`OFFSET`, `TRIM`, `CHAMFER`, `MIRROR`, `ARRAYRECT`, `INSERT`, `TEXT`, standalone-line `FILLET`) fails loudly with `receipt.failed.json` (`NotSupportedException`).
2. **Non-UI database execution:** `PlanStepExecutor.cs` drives `AcDbMgd` (`accoreconsole.exe`'s real AutoCAD `2027` geometry kernel) rather than interactive prompt strings, ensuring zero dialog blocking and deterministic handle capture in `step_deltas.jsonl`.
3. **Default `bin\x64\Release` rebuild:** Because the interactive AutoCAD `2027` GUI (`PID 26888`) remained open from live qualification (locking `Live.dll` / `Core.dll`), this run qualified an isolated `bin_qual_exec` build (`cebefff2c018...`, deleted after capture). Rebuild `integrations/autocad/Cadl.Autocad.sln -c Release` after closing `PID 26888`.
4. **No automated epistemic upgrade:** `UnverifiedSyntheticFallback` steps remain explicitly unverified even after matching DXF output in `accoreconsole.exe` — execution equivalence is reported independently of plan epistemic provenance.
5. **Slice E (`crates/cadl-mcp`) remains gated** pending user review of this qualification report.

---

## 8. Default `bin\x64\Release` Rebuild & Binary `.DWG` Qualification (Post-Slice E `c32bc8a`)

Following Slice E commit `c32bc8a` (separate from `ebe809c`), AutoCAD `2027` GUI was closed and the default solution outputs rebuilt cleanly without file locks (`dotnet build integrations/autocad/Cadl.Autocad.sln -c Release --nologo`: **0 Warning(s), 0 Error(s), `3.77s`**).

### Rebuilt Default Assembly SHA-256 Digests (`bin\x64\Release`)

| Assembly | Target | SHA-256 |
| --- | --- | --- |
| `Cadl.Autocad.Core.dll` | `net10.0-windows` | `923234af755698c24fa2d3d1987a7b455739c708f40110c6b7a29cc3cd14b54a` |
| `Cadl.Autocad.Core.dll` | `net8.0-windows` | `e11f75729c43caee2737ea0cdd11b3cfe2d5973c4821dcef645059e85c0873d8` |
| `Cadl.Autocad.Live.dll` | `net10.0-windows` | `83b0addfd8f1a723cc51c25d6c4d9c389798abbee3cec66ecae9a81474099bb7` |
| `Cadl.Autocad.Live.dll` | `net8.0-windows` | `63b11280e1e54abf240c2b012ca637f7b70b413073a82b4f432dec724375a35e` |

### Default `bin\x64\Release` Qualification Results (`accoreconsole.exe 26.0.60.0.0`)

| Test Case | Outcome | Observed Evidence |
| --- | --- | --- |
| `cadl bridge-qualify` (`net10.0-windows` default DLL) | **PASS** | `qualified: true`, `host_clr: "net10_windows"`, `worker_clr: "net10_windows"`, SHA-256 `923234af755698c24fa2d3d1987a7b455739c708f40110c6b7a29cc3cd14b54a` |
| `cadl bridge-qualify` (`net8.0-windows` default DLL) | **PASS** | `qualified: false` (expected refusal: `CLR compatibility mismatch (host=Net10Windows, worker=Net8Windows)`), SHA-256 `e11f75729c43caee2737ea0cdd11b3cfe2d5973c4821dcef645059e85c0873d8` |
| `headless_plan_qual` (`5/5` scenarios on default DLL `923234af...`) | **PASS** (`28.41s`) | Case 1 `plan_structural_peel` (`sim_exact=true`, `autocad_reopen_exact=true`, `civkit_exact=true`, `dbmod=1`, out `c5c83473...`); Case 2 `plan_direct_primitives` (`sim_exact=true`, `autocad_reopen_exact=true`, `civkit_exact=true`, out `119cf533...`); Case 3 unverified fallback preserved (`UnverifiedSyntheticFallback`, `unverified_count=1`, out `f678c71a...`); Case 4a bad hatch order `Failed`; Case 4b valid hatch+dim `Done` (3 entities, out `dd74f03e...`); Case 5a bad fillet radius `Failed`; Case 5b pre-cancelled refused (`claimed=false`, `cancelled=true`, `receipt=false`, `lock_leaked=false`); Case 5c `1s` timeout `TIMEOUT_KILLED` (`lock_leaked=false`, `process=CLEAN`); `s01` & `blank` unchanged |
| Disposable binary `.DWG` (`AC1032`) `extract_scene` | **PASS** | AutoCAD `2027` saved `s01_binary.dwg` (`34419` bytes, header `AC1032`, SHA-256 `74a61169d4625805320d77f9a6135ce2e9280ccc35f324a3421df8b591512b9a`). `dwg_extract` `rc=0`, `done=True`, `dbmod=0`, `lock_leaked=False`, `output_sha256: "03af1e343bb8ac7f950b71884c0d6ee3e9aaf2755e91547622f25a3b8fe7a2d3"` (matches DXF extraction `q_extract_v4` identically). `cadl analyze --scene --feature-graph` exit `0`: `13` entities (`ARC: 1`, `CIRCLE: 2`, `DIMENSION: 1`, `HATCH: 1`, `LINE: 4`, `LWPOLYLINE: 2`, `XLINE: 2`), `diag: 161.24515496597098` |
| Disposable binary `.DWG` (`AC1032`) `convert_dwg_to_dxf` | **PASS** | `dwg_convert` `rc=0`, `done=True`, `dbmod=0`, `lock_leaked=False`, `output_sha256: "7d54815b094fb8ff22d328037b6cbe408c08df4c1587a2a2afe60b6bdc268a17"`. `cadl analyze --dxf exported.dxf` exit `0`: `11` interpreted entities (consistent with `s01` DXF). Both `s01_binary.dwg` and `s01` DXF SHA-256 unchanged (`17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`) |

### Items Still Explicitly OPEN
1. **Committed scrubbed binary `.DWG` fixture** under `tests/fixtures/` (disposable `AC1032` runtime round-trip passed; no `.dwg` file has been committed yet).
2. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent on this machine; build-only pass).
3. **~30-exercise Tier 1–6 human recording campaign** in live AutoCAD using rebuilt `Cadl.Autocad.Live.dll` (`83b0addfd8f1...`) and `.agents/skills/cad-exercise-recording/SKILL.md`.
4. **Live re-smoke of rebuilt `Cadl.Autocad.Live.dll` (`83b0addf...`):** Superseded as **PASS** by Section 9 below.

---

## 9. Exercise 1 Live Qualification (`t1_01_ortho_datum_frame`, Rebuilt `Cadl.Autocad.Live.dll`)

Qualified the rebuilt default `integrations/autocad/Cadl.Autocad.Live/bin/x64/Release/net10.0-windows/Cadl.Autocad.Live.dll` (SHA-256 `83b0addfd8f1a723cc51c25d6c4d9c389798abbee3cec66ecae9a81474099bb7`) in the actual **AutoCAD `2027` GUI (`acad.exe R26.0.60.0.0`, `"26.0s (LMS Tech)"`, `net10.0-windows`)**.

> **Provenance Note:** Driven interactively via desktop UI automation (`windows-mcp`) — tagged truthfully as `operator_kind: "gui_automation_qual"`, **not** counted as a manual human recording (`0/30` `human_manual` recordings completed).

| Check | Outcome | Observed Evidence |
| --- | --- | --- |
| Assembly load (`NETLOAD`) | **PASS** | `Command: nil`, zero security prompt, `Cadl.Autocad.Live.dll` (`83b0addfd8f1...`) |
| Disposable input & isolation | **PASS** | `C:\CADLearnSessions\t1_01_live_qual_input\drawing.dxf` (`AC1032`, `$INSUNITS=4`) SHA-256 before == after (`3a52f3b20e4a2ccc58d63695fdee7f0b45c2c4ca01f4745b2da989b22de3330b`); AutoCAD exited cleanly via `_.QUIT` without saving |
| Session manifest & outputs | **PASS** | `session_id: "sess_1a746b51399a491383dd825ceae85a1e"`, `status: "completed"`, `events.jsonl` (`17557` bytes, SHA-256 `0f6819394a756d02d5d69be088b9864546df3f9e3d17d6974f8fcbe2d30c5194`), `drawing.dxf` (`78183` bytes, SHA-256 `37340ff7eea59c1f087e83dc90dce45067384d71b153c9f7c4aeee0dcd3e9503` matching `paired_dxf_sha256`) |
| `cadl trace-replay` parity | **PASS** | EXIT `0`, `event_count: 39` (`seq 0..38`), `completed_command_count: 4` (`RECTANG`, `LINE`, `CIRCLE`, `ZOOM`), `cancelled_command_count: 0`, `failed_command_count: 0`, `open_commands: []`, `warnings: []`, `stage_marker: "datum_and_hole"` (`seq 14`), genuine `CIRCLE` `7B` `(0,0,R=0) -> (50,30,R=8)` delta (`seq 32..33`). **C# == Rust `state_sha256` exact match:** `seq 1` (`f0f3cd9fb994b55916e65e2a024b9b9534479a875e21b9a4fa9e7599c919ba68`, `matched: true`) and `seq 37` (`220976f3c21086eef7a2e6e379b5e2b4c37127eb65c788a8c88d475979e832fc`, `matched: true`) |
| `cadl analyze --dxf --feature-graph --defects` | **PASS** | EXIT `0`, `3` entities (`79` `LWPOLYLINE` area `6000.0`, `7A` `LINE` len `100.0`, `7B` `CIRCLE` `(50,30)` `R=8.0`), `parallel_offset: 1` (`30.0`). Caught real template warning **`UNITS_HEADER_CONFLICT`** (`$INSUNITS = 4` mm vs AutoCAD default `$MEASUREMENT = 0` imperial) |
| Deterministic `cadl kb-build` smoke | **PASS** | Two runs exited `0`, **byte-identical** `cadl.knowledge.kb` `1.0.0` (SHA-256 `1f25f4de7331c8a9926ad29369711cd5266df43aa5c2a9653f7aed0da2b7a720`), `motif_offset_a7c88a40` (`variants: 1`, `epistemic: "inferred"`), `pitfalls: ["defect_units_header_conflict"]` |
| PII scan | **PASS** | Zero personal username/path matches in `session.manifest.json`, `events.jsonl`, or `drawing.dxf` |

### Practical Findings Folded Into Recording Campaign
1. Metric templates must set **both** `$INSUNITS = 4` **and** `$MEASUREMENT = 1` (command `MEASUREMENT` -> `1`) to prevent AutoCAD defaulting `$MEASUREMENT = 0` and raising `UNITS_HEADER_CONFLICT`.
2. Write `exercise.json` in **UTF-8 without BOM** (PowerShell 5.1 `Set-Content -Encoding UTF8` writes a BOM that `serde_json` rejects).

### Items Still Explicitly OPEN
1. **Committed scrubbed binary `.DWG` fixture** under `tests/fixtures/`.
2. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent).
3. **30-exercise human recording campaign (`0/30` `human_manual` recordings)** — unblocked for live AutoCAD `2027` collection now that Exercise 1 observer qualification passed.

---

## 10. Post-`940afce` Backend Expansion: 24 Headless Commands, Enriched `extract_scene`, and M6 Build Fix

Following fast-forward sync to `origin/main` commit `940afce` (`fix: remediate ponytail-audit security, correctness, scale, and lean findings`), the backend was expanded and re-qualified against AutoCAD `2027` (`accoreconsole.exe 26.0.60.0.0`, `net10.0-windows`). `CanonicalSerializer.cs` was intentionally left untouched so historical `live_qual_02` and `t1_01` `state_sha256` digests remain intact.

### Rebuilt Assembly SHA-256 Digests (`Release`)

| Assembly | Target | Build Status | SHA-256 |
| --- | --- | --- | --- |
| `Cadl.Autocad.Core.dll` | `net10.0-windows` | `0 Warning(s), 0 Error(s)` | `f63a9e685177001a535ca1baadd0f826f006efc0d8a0b2807d7bd02ea0f8457e` |
| `Cadl.Autocad.Core.dll` | `net8.0-windows` | `0 Warning(s), 0 Error(s)` | `13c7d9cb30fa8816cce93a6cc3ae2e6173d7a5752cfc68635ed8bbefa86a635f` |
| `Cadl.Autocad.Live.dll` | `net10.0-windows` | unchanged from `940afce` | `79422e5d1e5ca7caa4b92618ccf644a5e13deb93e48bc1fe9865914386867746` |
| `Cadl.Autocad.Live.dll` | `net8.0-windows` | unchanged from `940afce` | `65c9e7db81784f974b30dbe774a8ff709e38a5c3eb66644ac2ec311fff7f5fe8` |
| `CADLearn.AutoCad.dll` (M6 Coach) | `net10.0-windows` | `0 Error(s)` standalone & AutoCAD `2027` SDK (1 benign `MSB3277` `WindowsBase` notice) | `b59b79ab1996b67d2de53358eb4058e3864038394ce9ec300616d19c13032301` |

### Summary of Backend Changes
1. **M6 `CADLearn.AutoCad.csproj` build fixes:** Excluded `Cadl.Autocad.Core\**;Cadl.Autocad.Live\**` from SDK default globs and resolved `CS0104` ambiguities (`AcadApp`, `System.Windows.Forms.OpenFileDialog`, `System.Exception`) in `AutoCadEventBridge.cs` and `CoachPalettePlugin.cs`.
2. **`PlanStepExecutor.cs` (`11 -> 24` pure-`AcDbMgd` headless 2D commands):** Preserved existing `UCS`, `LAYER` (optional `color_aci=`), `LINE`, `RECTANG`, `PLINE`, `CIRCLE`, `ARC`, `FILLET` (extended with 2-`LINE` analytic corner mode), `ARRAYPOLAR`, `HATCH` (optional `scale=`, `angle_deg=`), and `DIMLINEAR`; added `OFFSET`, `MIRROR`, `MOVE`, `COPY`, `ROTATE`, `ERASE`, `ARRAYRECT`, `CHAMFER`, `TRIM`, `EXTEND`, `TEXT`, `MTEXT`, and `INSERT` (strict `BlockTable.Has` check).
3. **`HeadlessJobRunner.cs` enriched `extract_scene`:** Added real `units` naming + `$MEASUREMENT` conflict detection, full sorted `layers` and `blocks` tables, `dimlfac`, real `bbox_2d` / `length` / `area`, and `DIMENSION`/`HATCH` `detail`.
4. **`cadl-mcp/src/safety.rs` allowlist parity:** Updated `SUPPORTED_HEADLESS_COMMANDS` to all 24 qualified commands with strict per-command parameter and dependency validation; only `["ARRAY", "ARRAYPATH", "MINSERT"]` remain in `EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS`.

### Verification Results (`accoreconsole.exe 26.0.60.0.0`, `Core.dll` `f63a9e68...`)

| Check | Outcome | Observed Evidence |
| --- | --- | --- |
| `cadl bridge-qualify` (`net10.0-windows`) | **PASS** | `qualified: true`, `host_clr: "net10_windows"`, `worker_clr: "net10_windows"`, SHA-256 `f63a9e685177001a535ca1baadd0f826f006efc0d8a0b2807d7bd02ea0f8457e` |
| `cadl bridge-qualify` (`net8.0-windows`) | **PASS** | `qualified: false` (expected CLR mismatch refusal), SHA-256 `13c7d9cb30fa8816cce93a6cc3ae2e6173d7a5752cfc68635ed8bbefa86a635f` |
| `headless_plan_qual` (`2/2` ignored tests) | **PASS** (`34.78s`) | `qualify_autocad_2027_headless_plan_execution` (`CASE_1_PEEL` `42a9ff44...`, `CASE_2_ALT` `c3b1abc2...`, `CASE_3_FALLBACK` `UnverifiedSyntheticFallback` `da5bba69...`, `CASE_4A_BAD_ORDER` `Failed`, `CASE_4B_GOOD_ORDER` `Done` `22a5c425...`, `CASE_5A_FAIL` `Failed`, `CASE_5B_CANCEL` `claimed=false lock_leaked=false`, `CASE_5C_TIMEOUT` `TIMEOUT_KILLED lock_leaked=false`, `s01` SHA-256 `16e4281e412aa4a433b41c8cd60298557b220c3fa3eb2a0f02265d4a391cbaad` unchanged); `qualify_extended_24_commands_and_enriched_extract_scene` (`EXT_EXTRACT_SCENE layers=2 blocks=4 entities=13 units=Known { insunits_code: 4, unit_name: "millimeters" }`, `EXT_24_OPS status=Done types={"ARC", "CIRCLE", "LINE", "LWPOLYLINE", "MTEXT", "TEXT"} entity_count=21 out_sha=aea439a3...`, `EXT_INSERT ok_bolt_count=3 missing_block_failed=true`, `EXT_ISOLATION s01_unchanged=true s04_unchanged=true`) |
| Rust checks & CI scripts | **PASS** | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --quiet`, `scripts/check_boundaries.py` (`15 manifests`), `scripts/check_fixture_privacy.py` — all exit `0` |
| Fixture end-to-end CLI smoke (`s01`–`s05`) | **PASS** | `analyze --all`, `plan`, `teach`, and `coach-plan` exited `0` across `s01_autocad2027_2d_plate` through `s05_edge_cases_multiline` |

### Items Still Explicitly OPEN
1. **Remaining unsupported headless commands:** `ARRAY` (ambiguous mode alias), `ARRAYPATH`, and `MINSERT`.
2. **Headless `.DWG` CLI / MCP exposure:** `cadl-bridge` + `HeadlessJobRunner.cs` support `extract_scene` and `convert_dwg_to_dxf`, but neither `cadl-cli` nor `cadl-mcp` exposes them directly yet (`cadl-mcp` currently exposes only `execute_plan_steps`).
3. **M6 live `NETLOAD` check:** `CADLearn.AutoCad.dll` (`b59b79ab...`) compiles cleanly; interactive `CADLCOACH` palette load inside AutoCAD `2027` GUI has not been run.
4. **Committed scrubbed binary `.DWG` fixture** under `tests/fixtures/`.
5. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent).
6. **30-exercise human recording campaign (`0/30` `human_manual` recordings)** — Pilot 1 (`t1_01`–`t1_03`) staged for manual AutoCAD `2027` capture.

---

## 11. Closing Remaining Automatable Backend Gaps (Post-`55a9c8f`)

After pushing `a27481a` (backend) and `55a9c8f` (parked UI WIP) to `origin/autocad_mcp_learning_engine`, the remaining automatable backend gaps were patched minimally and re-qualified against AutoCAD `2027` (`accoreconsole.exe 26.0.60.0.0`, `net10.0-windows`).

### Rebuilt `Cadl.Autocad.Core.dll` SHA-256 Digests (`0 Warning(s), 0 Error(s)`)

| Assembly | Target | SHA-256 |
| --- | --- | --- |
| `Cadl.Autocad.Core.dll` | `net10.0-windows` | `1c7e2acb74b587093cac6783060d3941adb5d9d3320eb2d4a3fcc53fe5a97bbc` |
| `Cadl.Autocad.Core.dll` | `net8.0-windows` | `0b38abb71c80b9b996c86dba0888ac5e2bd460a19dc855bdd9faf3f7a8b569dc` |

### Summary of Patches
1. **All 27 headless commands qualified (`PlanStepExecutor.cs` + `cadl-mcp/src/safety.rs`):** Added `ARRAYPATH` (`Curve.GetPointAtDist` + optional tangent alignment), `MINSERT` (`MInsertBlock` with `BlockTable.Has` guard), and `ARRAY` (`mode=polar|rect|path` delegating to shared `ExecuteArray*` helpers). `EXPLICITLY_UNSUPPORTED_HEADLESS_COMMANDS` is now `&[]`.
2. **Headless `.DWG` ops exposed on `cadl-cli` & `cadl-mcp`:** Added `cadl extract-scene` / `cadl convert-dwg` (sharing `run_headless_job` in `crates/cadl-cli/src/main.rs`) and `cadl_extract_scene` (`ro_tool`) / `cadl_convert_dwg_to_dxf` (`rw_tool`, `explicit_user_intent: true`) sharing `run_bridge_job` in `crates/cadl-mcp/src/tools.rs` (`12 -> 14` MCP tools).
3. **Root-cause fix in `cadl-bridge` (`crates/cadl-bridge/src/supervisor.rs`):** Live smoke of `cadl extract-scene` with a relative `--dll` path failed (`missing job.claimed.json`) because `accoreconsole.exe` executes with `cwd = job_dir`. Fixed once inside `AccoreSupervisor::qualify_runtime` using `std::path::absolute` (no `\\?\` prefix) for both `accore_executable` and `worker_dll_path`.

### Verification Results
- `headless_plan_qual` (`2/2` ignored tests, `32.80s`): **PASS**, including `EXT_27_OPS` (`status=Done circles_added=7 bolt_refs=3 civkit_entities=12 civkit_unsupported={} out_sha=74431589...`), `EXT_EXTRACT_SCENE`, `EXT_24_OPS`, `EXT_INSERT`, and Cases `1`–`5C` with `s01` (`16e4281e...`) and `s04` unchanged.
- `cadl extract-scene` (relative `--dll`) on disposable `s01`: **PASS** (`entities=13 layers=2 blocks=4 units=millimeters`).
- `cadl convert-dwg` (relative `--dll`) -> `cadl analyze`: **PASS** (`civkit_entities=11`).
- `cadl-mcp` stdio smoke: `mcp_tools=14 supported=27 unsupported=0 extract_disabled_err=EXECUTION_DISABLED`.
- `cadl bridge-qualify`: `net10_windows` `qualified: true` (`1c7e2acb...`), `net8_windows` `qualified: false` (`0b38abb7...`, expected CLR refusal).
- `scripts/check_boundaries.py` (`15 manifests`), `scripts/check_fixture_privacy.py`: **PASS**.

### Binary `.DWG` Fixture Check (Why Still OPEN)
- Saving sanitized `s01` via AutoCAD `2027` `accoreconsole.exe` (`_.SAVEAS 2018`) produced a valid `34066`-byte `AC1032` `.DWG`, but redaction scan caught **2 UTF-16 `<USER>` occurrences** (`0x136` binary header `LastSavedBy` and `0x1032` `SummaryInfo` XML `<prop id="8">`). Overwriting those bytes in-place cleared PII but broke the DWG section CRC (`accoreconsole.exe` `AUDIT` exited `53`). It was **not** committed; generating a committable scrubbed `.DWG` requires saving under a neutral account/CI container or a CRC-aware DWG writer.

### Items Still Explicitly OPEN (Cannot Be Completed Headlessly Here)
1. **Committed scrubbed binary `.DWG` fixture** (see CRC/PII finding above).
2. **M6 live GUI `NETLOAD` check** of `CADLearn.AutoCad.dll` (`b59b79ab...`, `CADLCOACH` palette in `acad.exe`).
3. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent).
4. **30-exercise human recording campaign (`0/30` `human_manual` recordings)** — Pilot 1 (`t1_01`–`t1_03`) staged for manual AutoCAD `2027` capture.

---

## 12. Full Backend Completion, Desktop Wiring & Live AutoCAD `2027` Verification (Post-`7421d55`)

Completed remaining actionable roadmap items (`student_eval.rs`, `--verify-accore` on `plan`/`teach`, unseen-DXF `coach-plan`, desktop workbench wiring, docs sync, and removal of 12 stray `accoreconsole` root logs).

### Key Additions & Fixes
1. **`student_eval.rs` (`cadl.planner.student_eval` `1.0.0`):** Added deterministic student workflow evaluation in `crates/cadl-planner/src/student_eval.rs`, exposed via `cadl evaluate`, `cadl-mcp` `cadl_evaluate_session` (`14 -> 15` tools), and Desktop `evaluate_student_cmd`.
2. **Closed-loop CLI verification (`--verify-accore`):** Added `lower_plan_to_bridge_steps` and `verify_plan_accore` to `crates/cadl-cli/src/main.rs` on `cadl plan` and `cadl teach`. Real AutoCAD `2027` testing on `s01` caught `HATCH` `eInvalidInput` because planner dependencies included all prior geometry steps rather than only the hatch loop; fixed cleanly by matching `hatch_paths[].source_handles` (`"2DB"`) to producer `target_handles` and forwarding `hatch_scale` / `hatch_angle_deg`.
3. **Unseen-DXF Guided Coach (`cadl coach-plan`):** Now accepts either `--log <path>` or unseen `--dxf <path>` / `--scene <scene.json>` (with optional `--kb <kb.json>`).
4. **Desktop Workbench (`apps/desktop/`):** Wired `extract_scene_headless_cmd` (`dwg`/`dxf` picker, disposable temp dir, `ApprovedPaths` enforced) and `evaluate_student_cmd`, and updated UI copy to `15` MCP tools / `27` qualified headless commands.

### Live Verification Results (`Core.dll` `1c7e2acb...`, `accoreconsole.exe 26.0.60.0.0`)

| Check | Outcome | Observed Evidence |
| --- | --- | --- |
| `headless_plan_qual` (re-run post-`std::path::absolute`) | **PASS** (`56.71s`) | `2/2` ignored tests passed (`EXT_27_OPS` `civkit_unsupported={}`, `s01` `16e4281e...` unchanged) |
| `cadl plan --verify-accore` on `s01` | **PASS** | `accoreconsole_verified: true`, `11/11` entities (`ARC:1, CIRCLE:2, DIMENSION:1, HATCH:1, LINE:4, LWPOLYLINE:2`), `output_sha256: "42186685800fa9c56b67cf6004ff3dfde85ffcd0b74054e1b02dc4f76ab30233"` |
| `cadl teach --verify-accore` on `s01` | **PASS** | Exit `0`, appended verified `AC1032` footer with `Core.dll` SHA-256 `1c7e2acb...` |
| `cadl coach-plan --dxf s01` (no `.LOG`) | **PASS** | Exit `0`, `schema: "cadl.coach.plan"`, `steps: 11`, `read_only: true` |
| `cadl evaluate` on `s01` | **PASS** | Exit `0`, `schema: "cadl.planner.student_eval"`, `obs: 15`, `ref: 11`, `findings: 1` |
| Live `cadl-mcp` stdio (`--workspace-root`, `--accore`, `--worker-dll`) | **PASS** | `mcp_tools=15`, `cadl_extract_scene` (`ok=True`, `13` entities), `cadl_convert_dwg_to_dxf` (`ok=True`, output exists), `cadl_evaluate_session` (`cadl.planner.student_eval`) |
| Core + Desktop static/unit gates | **PASS** | `cargo fmt`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (core workspace + desktop `6/6`), `node --check apps/desktop/ui/app.js`, `check_boundaries.py` (`15 manifests`), `check_fixture_privacy.py` |
| GitHub Actions (`CI` + `CodeQL`) | **PASS on `main`** | Latest `main` (`940afce`) both `success`; branch `autocad_mcp_learning_engine` has no CI run yet (runs on `main`/PRs) |

### Items Still Blocked / Requiring External or Human Action
1. **Committed scrubbed binary `.DWG` fixture** (DWG CRC vs UTF-16 `LastSavedBy` metadata).
2. **M6 live GUI `NETLOAD` (`CADLCOACH`)** in interactive `acad.exe` (build-verified only).
3. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent).
4. **30-exercise human recording campaign (`0/30` `human_manual`)** — Pilot 1 (`t1_01`–`t1_03`) staged.

---

## 13. `/ponytail-audit` Remediation (All 14 Findings + 3 Smaller Notes, Post-`3f80947`)

Rebuilt all AutoCAD `.NET` assemblies with **`0 Warning(s), 0 Error(s)`** (including `CADLearn.AutoCad.csproj` with AutoCAD `2027` SDK after adding `<UseWPF>true</UseWPF>` + `using System.IO;`, eliminating `MSB3277`).

### Rebuilt Assembly SHA-256 Digests (`Release`)

| Assembly | Target | SHA-256 |
| --- | --- | --- |
| `Cadl.Autocad.Core.dll` | `net10.0-windows` | `19dac118b25a9b1f8a78083e45b11b9d47cc1da39767ef07d3fea55ff2d21485` |
| `Cadl.Autocad.Core.dll` | `net8.0-windows` | `8be2a79fbdcf89e36b71afb9bf76847151c8dfe43cef101605811151f1744290` |
| `Cadl.Autocad.Live.dll` | `net10.0-windows` | `d0e0774fd3cdc4b4002edc9a55d5bd3eb32f488966e51b0cd18d476447c43026` |
| `Cadl.Autocad.Live.dll` | `net8.0-windows` | `0ae0337311bef4fa22e51381c47291cec8908ec8fad31fbc8ec7d786e02782a7` |
| `CADLearn.AutoCad.dll` | `net10.0-windows` | `8a88fc4de5b7775dbc0c9d1f2385f2af290d8933233bb6e6bf7d61a540bd1305` |

### Fixes & Verification
1. **C# hardening:** `(long)rows * cols` overflow guard in `PlanStepExecutor.cs` (`MINSERT`, `ARRAYRECT`), 500 ms backoff retry on `job.transition.lock` in `AtomicProtocol.cs`, descriptive `ParseInt`/`ParseShort`/`ParseBool` helpers, `CoachEngineClient.cs` `stderr` capture on exit/timeout, `LiveReactorManager.cs` error logging on document-close `Stop` failure, and `CADLearn.AutoCad.csproj` `MSB3277` fix (`0 Warning(s), 0 Error(s)`).
2. **Rust / bridge / planner / CLI / MCP / desktop hardening:** post-timeout stale `job.transition.lock` cleanup in `supervisor.rs`; shared `normalize_cad_command` + `CAD_HOUSEKEEPING_COMMANDS` (with `'` strip and `SAVEAS`) in `cadl-ingest` + shared `summarize_trace_commands` in `cadl-trace`; shared `scene_to_sim_entities` in `cadl-planner/src/diff.rs`; `cadl plan --verify-accore` unique default `job_id`, per-job blank DXF cleanup, full bijective locus diff (`validate_plan_against_scene`), closed-loop-only non-associative `HATCH` fallback, and `BTreeMap` handle indexing; synthetic live `events.jsonl` test in `mcp_tests.rs`; `async` `spawn_blocking` `extract_scene_headless_cmd` and retained diagnostic dir on failure in `apps/desktop/src-tauri/`.
3. **Verification results:** `cargo fmt --all`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --quiet`, Desktop `clippy`/`test` (`6/6`), `check_boundaries.py` (`15 manifests`), `check_fixture_privacy.py`, `headless_plan_qual` (`2/2` PASS, `38.30s`), and repeat `cadl plan --verify-accore` on `s01` (`verify_plan_structural_peel` & `verify_plan_structural_peel_2`, both `accoreconsole_verified: true`, `11/11` exact 1-to-1 match within tolerance `0.018868`, `leftover_blanks=0`).

---

## 14. Release EXEs (`4ab97c2`), Scrubbed Binary `.DWG` Fixture & `evaluate`/`s02–s05` Checks

### Rebuilt Release Binaries (`4ab97c2`)

| Binary | Bytes | SHA-256 |
| --- | --- | --- |
| `target/release/cadl.exe` | `5417984` | `21712e0b72941047aef435c8e581d3386c727d88cf25518f8fc90c2cd519a091` |
| `target/release/cadl-mcp.exe` | `4720640` | `66c178b002f4999d0fc5bfc1ed8aaed6453c741c0bf66b4e90cef9e7f346b7c6` |
| `apps/desktop/src-tauri/target/release/cadl-desktop.exe` | `15960576` | `2c3f6f8ff28d52abe191a853f81be8f119eb2dac88588cb6285bf964dd6f328d` |

### Committed Scrubbed Binary `.DWG` Fixture (`CLOSED`)
- **`tests/fixtures/dwg/s01_plate_ac1032.dwg`** (`32788` bytes, header `AC1032`, SHA-256 `6abafe8e031c3f5a2732b11aeb8fb386b28e6d4e4d23e7bf26491a8bdce2c1e1`).
- Scrubbed natively via `DatabaseSummaryInfoBuilder` (`Author = "cadlearnfixture"`, `LastSavedBy = "cadlearnfixture"`) inside AutoCAD `2027` `accoreconsole.exe` (`DwgVersion.Current`) instead of raw byte-patching, preserving valid section CRCs.
- Verification: `ASCII_HITS=0`, `UTF16_HITS=0`, `scripts/check_fixture_privacy.py` **PASS**, `accoreconsole.exe` `AUDIT` -> **`AUDIT_EXIT=0`**, **`Total errors found 0 fixed 0`**, release `cadl.exe extract-scene` -> **`EX_RC=0`** (`13` entities, `2` layers, `4` blocks, `millimeters`), release `cadl.exe convert-dwg` -> `cadl.exe analyze` -> **`CV_RC=0`** (`11` CivKit entities, `0` unsupported).

### Additional Runtime Checks
- **`cadl.exe evaluate --trace` on `live_qual_02`:** **PASS** (`source_kind: "observed_trace"`, `observed_command_total: 1`, `reference_step_count: 12`, `cancelled_count: 0`, `undo_count: 0`, `findings: []`).
- **`cadl plan --verify-accore` across `s02–s05` (baseline before `DIMALIGNED`/`DIMRADIUS`):**
  - `s02_modify_undo_recovery`: **PASS** (`6/6`, `extra=0`, `accoreconsole_verified: true`).
  - `s03_layers_hatch_dims`: `rc=0`, **`accoreconsole_verified: false` (`8/10`, `extra=2`)** — locus diff caught `target[5]` (`dimtype=aligned`, handle `2FB`) and `target[7]` (`dimtype=radius`, handle `315`), both lowered as `DIMLINEAR` (`RotatedDimension`).
  - `s04_blocks_and_gui_gaps`: `rc=1` (expected: blank DXF lacks block definition `BOLT`).
  - `s05_edge_cases_multiline`: **PASS** (`4/4`, `extra=0`, `accoreconsole_verified: true`).

### Items Still Explicitly OPEN
1. **M6 live GUI `NETLOAD` (`CADLCOACH`)** in interactive AutoCAD `2027` `acad.exe` (compiled `0 Warning(s), 0 Error(s)` against AutoCAD `2027` SDK; runtime GUI load pending).
2. **AutoCAD `2025` / `.NET 8` (`net8.0-windows`) in-host qualification** (host absent).
3. **30-exercise human recording campaign (`0/30` `human_manual`)** — Pilot 1 (`t1_01`–`t1_03`) staged.

---

## 15. `DIMALIGNED` & `DIMRADIUS` Support (`27 -> 29` Headless Ops, `s03` `10/10`)

Upgraded dimension lowering and headless execution so `s03_layers_hatch_dims` passes full bijective locus verification **`10/10`** (`extra_executed_count: 0`, `tolerance_used: 0.0178`).

- **`cadl-planner/src/planner.rs`:** Maps `dimension_type` `"aligned"` -> `"DIMALIGNED"` and `"radius"` -> `"DIMRADIUS"` (keeps `PlannedOpParams::Dimension` schema intact).
- **`cadl-cli/src/main.rs` (`lower_plan_to_bridge_steps`):** Passes `dim_line` (`def_point`) for `DIMLINEAR`/`DIMALIGNED` and `center`/`chord_point`/optional `leader_length` for `DIMRADIUS`.
- **`cadl-mcp/src/safety.rs` & `PlanStepExecutor.cs`:** Added `DIMALIGNED` (`AlignedDimension`) and `DIMRADIUS` (`RadialDimension`, `leader_length > 0`) — `29` supported commands, `0` explicitly unsupported.

### Rebuilt Artifacts & SHA-256 Digests (`0 Warning(s), 0 Error(s)`)

| Artifact | Target | Bytes | SHA-256 |
| --- | --- | --- | --- |
| `target/release/cadl.exe` | release | `5422592` | `6446538da99d1c1e9c33ac714f5317b4cae1b9a3251f67f864cb11d35d800e77` |
| `target/release/cadl-mcp.exe` | release | `4721664` | `1694a1daa9fc94f2736aaef8ac6262519586e06beb3bee0a6d9a53475a483038` |
| `apps/desktop/src-tauri/target/release/cadl-desktop.exe` | release | `15961088` | `824b761023d48394d1891ac397595e0a3a597120218387e6d619650c98b56a4a` |
| `Cadl.Autocad.Core.dll` | `net10.0-windows` | `101888` | `fefd8a7339b35170c50da24abaee6dc9eabbe8470e0ca7ac0e1d0c377775eead` |
| `Cadl.Autocad.Core.dll` | `net8.0-windows` | `101888` | `e995fe6ed70ddff1dc9fd7144e4fa19c4338569456a6353d379989f8dd192ad8` |
| `Cadl.Autocad.Live.dll` | `net10.0-windows` | `35840` | `b008d7ac6fbc69ccad66637e30055dc6063a236793430568230c9077f5cb2083` |
| `Cadl.Autocad.Live.dll` | `net8.0-windows` | `35840` | `022ffcbfc9e1c5e31d31cc0e167d041381abc6eff046557139f5c5581cde2235` |

### Verification Results
- `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --quiet`: **PASS**.
- `scripts/check_boundaries.py` (`15 manifests`), `scripts/check_fixture_privacy.py`: **PASS**.
- `cadl-mcp.exe` stdio smoke: `MCP_SUPPORTED_COUNT=29`, `UNSUPPORTED=0`.
- `cadl plan --verify-accore` (`Core.dll` `fefd8a73...`, `accoreconsole.exe 2027`):
  - `s01_autocad2027_2d_plate`: **PASS** (`accoreconsole_verified: true`, `out_sha=bc6c460d...`).
  - `s02_modify_undo_recovery`: **PASS** (`accoreconsole_verified: true`, `out_sha=27dcf673...`).
  - `s03_layers_hatch_dims`: **PASS** (`accoreconsole_verified: true`, **`10/10`**, `extra=0`, `tol=0.0178`, `out_sha=e4d8e1ad...`).
  - `s05_edge_cases_multiline`: **PASS** (`accoreconsole_verified: true`, `out_sha=065d9a5f...`).
- `headless_plan_qual` (`--ignored`): **`2/2` PASS** (`76.21s`, zero leaked locks, `s01`/`s04`/`blank` unchanged).
