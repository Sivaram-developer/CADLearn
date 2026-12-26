---
name: autocad-headless-validation
description: >-
  Supervises isolated headless AutoCAD Core Console (accoreconsole.exe) jobs on Windows
  using Cadl.Autocad.Core (.NET 10 for AutoCAD 2026.1.2+/2027; .NET 8 for AutoCAD
  2025-2026.1.1) for binary DWG scene extraction and closed-loop geometric validation
  of reverse-constructed CAD plans. Use when validating synthesized CAD construction
  steps, qualifying headless AutoCAD 2025-2027 binaries, or debugging accoreconsole IPC
  job receipts.
---

# Headless AutoCAD (`accoreconsole.exe`) Validation Runbook

## Prerequisites, CLR Alignment & Safety Invariants
1. **Verify host CLR before building/loading:**
   - AutoCAD `2025` (`R25.0`) and `2026.0`–`2026.1.1`: build `net8.0-windows` (`AutoCAD.NET` `25.x`).
   - AutoCAD `2026.1.2+` and `2027` (`R26.0`): build `net10.0-windows` (`AutoCAD.NET` `26.0.x`).
   - Never load a `net8.0-windows` DLL into a `.NET 10` `accoreconsole.exe` host (or vice versa); AutoCAD `2025–2027` stores its host runtime config at `acdbmgd.runtimeconfig.json` (not `accoreconsole.runtimeconfig.json`), checked via `resolve_host_runtimeconfig_path()` alongside the worker DLL's `.runtimeconfig.json`.
2. **Never pass an original or currently open `.DWG`/`.DXF` directly to `accoreconsole.exe`.** Always copy inputs into a fresh per-job scratch directory (`<job_dir>/working_copy.dwg`).
3. Verify `Cadl.Autocad.Core.dll` references **only** `AcCoreMgd.dll` and `AcDbMgd.dll` (`<Private>false</Private>`). Any reference to `AcMgd.dll`, WPF, or WinForms will fail assembly load inside `accoreconsole.exe`.

## Atomic Job Execution Protocol
1. **Build & Hash Check:**
   - Build the core worker matching the host CLR target:
     `dotnet build integrations/autocad/Cadl.Autocad.Core/Cadl.Autocad.Core.csproj -c Release -f <net10.0-windows|net8.0-windows>`
   - Record SHA-256 of `Cadl.Autocad.Core.dll` in the job request so `receipt.done.json` proves exact binary parity.
2. **Stage Job Envelope Atomically:**
   - Write `<job_dir>/job.tmp.json` (specifying `operation`: `extract_scene` or `verify_plan`, target tolerances, and step payload).
   - Rename `job.tmp.json` -> `job.ready.json` in the same directory (atomic NTFS ownership).
   - Generate `<job_dir>/bootstrap.scr` containing trusted-path check, `(command "_.NETLOAD" "<full_path>/Cadl.Autocad.Core.dll")`, `CADL_RUN_JOB`, and `_.QUIT _Y`.
3. **Invoke Isolated Headless Process:**
   - Run via `crates/cadl-bridge` supervisor (or CLI `cadl plan --verify-accore`) with `/i "<job_dir>\working_copy.dwg" /s "<job_dir>\bootstrap.scr" /l en-US /isolate`.
   - Enforce a hard wall-clock timeout (default 30s) and terminate any orphaned child process on timeout.
4. **Verify Receipt & Geometric Equivalence:**
   - Accept output **only** if `job.claimed.json` and `receipt.done.json` exist with matching `job_id`, host CLR target, and `worker_dll_sha256`.
   - Run `cadl-planner` geometric diff (`output_scene.json` vs target `GeometrySceneDto`). Only steps passing tolerance diff receive `VerifiedSyntheticPlan` (`accoreconsole_verified: true`); surface any mismatched entities as explicit `GapItemDto` diagnostics.
