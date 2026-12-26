# CADLearn Workbench (`apps/desktop/`)

Tauri 2 desktop workbench calling the pure-Rust engine crates (`crates/cadl-*`) directly in-process, with a zero-build vanilla HTML/CSS/ES-module frontend (`ui/`) in a calm Light Drafting-Paper theme.

## Modes

- **Plan and teach** *(default)* — analyze an ASCII `.dxf` into a feature graph and defect report, attach an optional `kb.json`, compare scored candidate plans on a common scale, edit guide titles/subtitles/notes, and load built-in `s01` or `f3` samples.
- **Log lesson** — open paired `.log` + `.dxf` or `.lesson.json` files (plus bundled `s01` sample), toggle non-destructive command filters, apply/save templates, attach validated PNG/JPEG screenshots (`<= 5 MiB`), search steps & raw log (`Ctrl+F`), reorder/hide steps, and scrub playback.
- **Knowledge base** — open, build from an exercises folder, fold feedback ledgers, inspect motifs/variants/pitfalls/grammar/thresholds, and save canonical `kb.json`.
- **Live trace** — read-only `events.jsonl` replay scrubber with canonical SHA-256 keyframe checks, entity counts, and warnings.
- **Host bridge** — read-only `.NET` CLR compatibility check (`net8.0` vs `net10.0`) for `accoreconsole.exe` + `Cadl.Autocad.Core.dll`, worker SHA-256 readout, and `cadl-mcp` launch command.

## Shared Inspector & Safety

- **Right inspector (4 tabs, isolated per mode):** **2D geometry** (pan/zoom SVG with handle highlighting for steps, relations, and defects + DXF checkpoint diff), **Analysis** (Relations & Defects), **Raw log**, and **Preview** (HTML in `sandbox=""` iframe & Markdown).
- **Exports & shortcuts:** Markdown, standalone HTML, editable Lesson IR JSON (`Ctrl+S`), scoped Print-to-PDF (`Ctrl+P`), panel toggles (`Ctrl+[` / `Ctrl+]`), resizable 3-pane splitters, local prefs persistence, and native unsaved-changes guard (`core:window:allow-close` + `core:window:allow-destroy`).
- **Zero Node.js / npm toolchain required:** vanilla ES modules served directly by `src-tauri/`.

## Prerequisites

- **Windows:** Rust toolchain (`stable-x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools) and Microsoft Edge WebView2 (preinstalled on Windows 10/11).
- **Linux:** Rust toolchain + Tauri 2 system libraries (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).

## Run & Test

```powershell
# Run headless backend unit tests (no GUI required)
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml

# Launch the desktop workbench locally
cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Once open, click **Load AutoCAD 2027 s01 plate** (or **Load f3 defect check**) in **Plan and teach**, or drag and drop `.dxf`, `.log`, `.jsonl`, or `.json` files onto the window.
