# CADLearn Desktop (`apps/desktop/`)

Phase 2 desktop studio for CADLearn, built as a separate **Tauri 2** workspace calling the pure-Rust engine crates (`crates/cadl-*`) directly in-process, with a zero-build vanilla HTML/CSS/ES-module frontend (`ui/`).

## Features

- **Zero Node.js / npm toolchain required:** vanilla HTML/CSS/ES modules (`ui/`) served by a standalone Tauri 2 Rust workspace (`src-tauri/`).
- **Real-world editing:** open/save editable `.lesson.json`, preserve all edits (title, subtitle, section titles, instructor notes, visibility, step order, screenshot attachments) across non-destructive command filters, unified step & raw-log search (`Ctrl+F`), keyboard shortcuts (`Ctrl+O`, `Ctrl+S`, `Ctrl+P`, `↑/↓`), resizable 3-pane splitters, and local preferences persistence.
- **Verified visuals & safety:** exact 2D SVG polyline/bulge/hatch contours with step-handle highlighting, PNG/JPEG magic-byte-checked step screenshots (<= 5 MiB), strict `sandbox=""` preview iframe, scoped print CSS, and native OS unsaved-changes guard.

## Prerequisites

- **Windows:** Rust toolchain (`stable-x86_64-pc-windows-msvc` + Visual Studio C++ Build Tools) and Microsoft Edge WebView2 (preinstalled on Windows 10/11).
- **Linux:** Rust toolchain + Tauri 2 system libraries (`libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`).

## Run & Test

```powershell
# Run headless backend unit tests (no GUI required)
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml

# Launch the desktop app locally
cargo run --manifest-path apps/desktop/src-tauri/Cargo.toml
```

Once open, click **Load AutoCAD 2027 Sample** to explore the real paired `s01_autocad2027_2d_plate` session, or drag-and-drop any `.LOG` and optional ASCII `.DXF` file onto the window.
