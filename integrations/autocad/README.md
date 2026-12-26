# CADLearn AutoCAD Guided Coach Plugin (Phase 3 / M5)

> **Project Layout Note:** `CADLearn.AutoCad.csproj` targets **`net10.0-windows` only** (AutoCAD `2026.1.2+` / `2027`) and sits standalone alongside `Cadl.Autocad.sln` (`Cadl.Autocad.Core` + `Cadl.Autocad.Live`, which multi-target **`net8.0-windows` & `net10.0-windows`** for AutoCAD `2025`–`2027`).

Thin, **read-only** Autodesk AutoCAD .NET (`net10.0-windows`, C#) `PaletteSet` plugin that hooks live AutoCAD events and forwards them to the local pure-Rust engine (`cadl coach-stdio`) over stdio NDJSON IPC.

> **Read-Only Safety Guarantee:** `AutoCadEventBridge` never starts write transactions or modifies drawing entities. All command verification, alias normalization, and coaching state live inside `crates/cadl-cli/src/coach.rs`.

## Files

- `CADLearn.AutoCad.csproj` — standalone `net10.0-windows` project (AutoCAD `2026.1.2+`/`2027`); enables `AUTOCAD_SDK` automatically when `-p:AutoCadDir=<path>` points at an installation containing `acmgd.dll`, `acdbmgd.dll`, and `accoremgd.dll`.
- `Cadl.Autocad.sln` — solution containing `Cadl.Autocad.Core` and `Cadl.Autocad.Live`, multi-targeting `net8.0-windows` (AutoCAD `2025`–`2026.1.1`) and `net10.0-windows` (AutoCAD `2026.1.2+`/`2027`).
- `CoachProtocol.cs` — `cadl.coach.{plan,event,feedback}` (`1.0.0`) DTOs (compiles without AutoCAD DLLs).
- `CoachEngineClient.cs` — stdio NDJSON client launching `cadl coach-stdio --plan <plan.json>`.
- `AutoCadEventBridge.cs` — hooks `CommandWillStart`, `CommandEnded`, `CommandCancelled`, `ObjectAppended`, and `ObjectModified`.
- `CoachPalettePlugin.cs` — `IExtensionApplication` registering `CADLCOACH`.

## Build & Verify

### 1. Rust Engine & Offline Event-Replay Tests (No AutoCAD Required)
```bash
cargo test -p cadl-cli
cadl coach-plan --log tests/fixtures/sessions/s01_autocad2027_2d_plate/session.log --dxf tests/fixtures/sessions/s01_autocad2027_2d_plate/drawing.dxf --out plan.json
cadl coach-verify --plan plan.json --events events.jsonl
```

### 2. Build Protocol Library Only (No AutoCAD DLLs Required)
```bash
dotnet build integrations/autocad/CADLearn.AutoCad.csproj
```

### 3. Build Live AutoCAD Plugin DLL (Licensed AutoCAD Windows Host)
```powershell
dotnet build integrations/autocad/CADLearn.AutoCad.csproj -c Release -p:AutoCadDir="C:\Program Files\Autodesk\AutoCAD 2027"
```

Set `CADL_CLI_PATH` to your built `cadl.exe` (or put `cadl.exe` on `PATH`), start AutoCAD, run `NETLOAD`, pick `bin\Release\net10.0-windows\CADLearn.AutoCad.dll`, then run `CADLCOACH`.

## Manual In-Host AutoCAD Checklist (Phase 3 G5)

- [ ] `NETLOAD` loads cleanly without missing-assembly dialogs.
- [ ] `CADLCOACH` opens the docked read-only `PaletteSet` without blocking AutoCAD input.
- [ ] Loading `plan.json` shows `Step 0 / N` and the first expected command.
- [ ] Running `ZOOM` / `PAN` keeps state `waiting` (no false deviation).
- [ ] Running the wrong command reports `deviation` without advancing.
- [ ] Pressing `Esc` (`CommandCancelled`) reports `cancelled` and keeps the step active.
- [ ] Completing the expected command advances to the next step; final step shows `completed`.
- [ ] Closing AutoCAD or unloading terminates the child `cadl.exe` process cleanly with zero entity mutations.
