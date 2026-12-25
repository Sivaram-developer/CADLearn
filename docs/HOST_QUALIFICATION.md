# AutoCAD Host Qualification Report (`Slice B`)

**Date:** `2026-12-25`  
**Git baseline:** `b2dfaa5` (Slice B) + qualification fixes applied in this commit  
**Overall Disposition:** **PASS WITH STATED LIMITS** (Headless AutoCAD `2027` `accoreconsole.exe`: **PASS**; Live AutoCAD `2027` `acad.exe`: **NOT VERIFIED — non-interactive launch timed out**; AutoCAD `2025` `.NET 8`: **NOT VERIFIED — host absent**)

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
| Qualification Source Drawing | `tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf` (SHA-256 `17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`) |

---

## 2. Four Real-Host Bugs Caught & Fixed During Qualification

Offline compilation and mock bridge tests missed all four of these; every single one was caught by real AutoCAD `2027` execution:

1. **Missing `accoreconsole.runtimeconfig.json` (`crates/cadl-bridge/src/clr.rs`):** AutoCAD `2027` ships `acdbmgd.runtimeconfig.json` rather than `accoreconsole.runtimeconfig.json`. Added `resolve_host_runtimeconfig_path()` checking `<exe_stem>.runtimeconfig.json` first and falling back to `acdbmgd.runtimeconfig.json` / `AcDbMgd.runtimeconfig.json`.
2. **Leaked `job.transition.lock` on Windows NTFS (`integrations/autocad/Cadl.Autocad.Core/AtomicProtocol.cs`):** `using FileStream _ = new(...)` stayed open inside `finally { File.Delete(lockPath); }`, causing `IOException` on delete and blocking subsequent `WriteReceipt()`. Fixed by explicitly disposing and nulling `lockStream` before deleting `lockPath`.
3. **Working-copy sharing violation (`integrations/autocad/Cadl.Autocad.Core/AtomicProtocol.cs`):** `accoreconsole.exe /i working_copy.dxf` holds the drawing open, so `File.OpenRead(workingCopyPath)` failed with a sharing violation. Fixed `Sha256FileHex()` to open with `FileShare.ReadWrite | FileShare.Delete`.
4. **`extract_scene` JSON contract mismatch (`integrations/autocad/Cadl.Autocad.Core/HeadlessJobRunner.cs`):** `output_scene.json` emitted `CanonicalEntityRecordDto` (`cadl-trace` shape) omitting `EntitySummaryDto.origin`, causing `cadl analyze --scene` to fail (`missing field 'origin'`). Fixed `extract_scene` to project `origin: "dxf_stored"`, `bbox_2d`, `length`, `area`, and `INSUNITS`-derived `units`.
5. **Working-directory log leakage (`crates/cadl-bridge/src/supervisor.rs`):** `accoreconsole.exe` writes `working_copy_*.log` and `ErrorReports/` into the child process CWD. Fixed `ProcessAccoreExecutor` to set `.current_dir(job_dir.path())` so all host logs stay strictly inside the isolated job directory.

---

## 3. Qualification Matrix & Observed Evidence

### A. Headless Path — AutoCAD `2027` `accoreconsole.exe` (`net10.0-windows`)

| Test Case | Outcome | Observed Evidence |
| --- | --- | --- |
| `cadl bridge-qualify` (`net10.0-windows` DLL) | **PASS** | `qualified: true`, `host_clr: "net10_windows"`, `worker_clr: "net10_windows"`, SHA-256 `61898cbdb8a1...` |
| `cadl bridge-qualify` (`net8.0-windows` DLL) | **PASS** | `qualified: false`, refused with `CLR compatibility mismatch (host=Net10Windows, worker=Net8Windows)` |
| `q_extract_v4` (`extract_scene` on disposable `s01` DXF) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, `autocad_version: "26.0"`, `dbmod: 0`, `job.claimed.json` + `receipt.done.json`, `worker_dll_sha256: "22c096e5a7c5..."`, `output_sha256: "03af1e343bb8..."`, **13 entities** extracted (`2 XLINE`, `2 LWPOLYLINE`, `1 HATCH`, `4 LINE`, `1 ARC`, `2 CIRCLE`, `1 DIMENSION`). Round-tripped into `cadl analyze --scene output_scene.json --feature-graph`: **EXIT `0`** (`drawing_diag: 161.245`, `collinear_trim_split: 2`, `endpoint_coincident: 4`, `parallel_offset: 9`). |
| `q_convert` (`convert_dwg_to_dxf` on disposable `s01` DXF) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, `dbmod: 0`, `receipt.done.json`, `exported.dxf` verified via `cadl analyze --dxf`: **EXIT `0`**, `11` interpreted entities (+ `2 XLINE` unsupported, matching source `s01`). |
| `q_bad_hash` (tampered `worker_dll_sha256`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, clean `receipt.failed.json` (`WORKER_EXCEPTION: Worker DLL SHA-256 mismatch`). |
| `q_unimpl` (`execute_plan_steps`, deferred to Slice D) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, clean `receipt.failed.json` (`WORKER_EXCEPTION: execute_plan_steps is deferred to Slice D`). |
| `q_cancel` (pre-cancelled `job.cancelled.json`) | **PASS** | `EXIT=0`, `LOCK_LEAKED=False`, refused execution; zero `job.claimed.json` and zero receipt written. |
| `q_timeout` (interrupted at 1s wall-clock timeout) | **PASS** | `TIMEOUT_KILLED`, `LOCK_LEAKED=False`, zero leaked child process. |
| Original drawing isolation (all runs above) | **PASS** | `s01_autocad2027_2d_plate/drawing.dxf` SHA-256 before == after (`17eb644c4de4383ecd21ed46dba9c1ac571126f4ec2a6a20575a7d75fd641b27`). |

### B. Live Observation Path — AutoCAD `2027` `acad.exe` (`net10.0-windows`)

| Test Case | Outcome | Observed Evidence & Limitation |
| --- | --- | --- |
| Automated non-interactive `acad.exe /b live_smoke.scr` (`Cadl.Autocad.Live.dll`) | **NOT VERIFIED (Timed Out)** | Timed out after `60s` (`LIVE_TIMEOUT_KILLING_PID=29156`, terminated cleanly); `SESSION_DIR_NOT_CREATED`. Non-interactive startup of GUI `acad.exe` likely awaited an interactive dialog/start screen or security trust prompt. **Interactive manual verification inside visible AutoCAD 2027 is required before claiming live observer qualification.** |

Manual interactive checklist for AutoCAD `2027` `acad.exe`:
1. Open a **disposable copy** of `s01_autocad2027_2d_plate/drawing.dxf` in AutoCAD `2027`.
2. Run `NETLOAD` -> `integrations\autocad\Cadl.Autocad.Live\bin\x64\Release\net10.0-windows\Cadl.Autocad.Live.dll`.
3. Run `CADL_RECORD_START`, enter a neutral temp path (e.g., `C:\CADLearnSessions\live_qual_01`), draw one `LINE` from `0,0` to `50,0`, then run `CADL_RECORD_STOP`.
4. Verify `cadl trace-replay --trace C:\CADLearnSessions\live_qual_01\events.jsonl` exits `0` with matching `SceneKeyframe` checksums (`matched: true`).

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
4. **Live `acad.exe` & AutoCAD `2025`:** Pending interactive AutoCAD `2027` verification and access to an AutoCAD `2025` `.NET 8` host.
