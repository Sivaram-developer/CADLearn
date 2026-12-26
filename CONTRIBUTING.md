# Contributing to CADLearn

CADLearn is licensed under the [Apache License, Version 2.0](LICENSE). By contributing, you agree that your contributions are licensed under Apache-2.0.

## 1. Before You Change Code

1. Read [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) and [docs/ENGINEERING_STANDARDS.md](docs/ENGINEERING_STANDARDS.md).
2. Check [planning/IMPLEMENTATION_PLAN.md](planning/IMPLEMENTATION_PLAN.md) and [planning/MVP_SCOPE.md](planning/MVP_SCOPE.md) to verify the active phase and scope boundaries.
3. Respect the **hard dependency rule**: nothing inside `crates/` may depend on `apps/` or `integrations/`.

## 2. Development Setup (Windows — Primary Target)

| Tool | Notes | Needed For |
| --- | --- | --- |
| Git | 2.40+ | Everything |
| Rust (`rustup`) | Stable (`edition = "2024"`, MSRV `1.98`) with `rustfmt` and `clippy` | Phase 1 Engine & CLI |
| Tauri 2 prerequisites | WebView2 + Rust MSVC/GNU toolchain (zero Node.js/npm required) | Phase 2 Desktop Workbench (`apps/desktop/`) |
| Visual Studio + .NET SDK (`net10.0` / `net8.0`) | `net10.0` for AutoCAD `2026.1.2+`/`2027`; `net8.0` for `2025`–`2026.1.1`; plus AutoCAD managed DLLs (`acmgd.dll`, `acdbmgd.dll`, `accoremgd.dll`) | Phase 3 AutoCAD Plugin (`integrations/autocad/`) |
| AutoCAD 2024–2027 (Windows) | Optional; required for recording real benchmark `.LOG` + `.DXF` sessions and in-host plugin testing | Phase 1B / Phase 3 verification |

Install formatting and linting components on your active Rust toolchain:

```powershell
rustup component add rustfmt clippy
```

## 3. Local Verification Commands

Run all three before opening a pull request or pushing to `main`:

```powershell
python scripts/check_fixture_privacy.py
python scripts/check_boundaries.py

cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

cargo fmt --manifest-path apps/desktop/src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path apps/desktop/src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path apps/desktop/src-tauri/Cargo.toml
```

## 4. Branching, Commits & Privacy

- Use short imperative commit messages with a conventional prefix (`feat:`, `fix:`, `docs:`, `test:`, `chore:`, `refactor:`).
- For collaborative work, prefer topic branches (`feat/...`, `fix/...`, `docs/...`) and pull requests with CI green.
- **Never commit internal notes, secrets, or proprietary CAD files:**
  - Keep internal decisions and AI handovers in gitignored `internal/` (or `planning/AI_HANDOVER.md`).
  - Scrub personal file paths, usernames, and client drawings before adding real AutoCAD captures to `tests/fixtures/sessions/`.

## 5. Adding Real AutoCAD Reference Sessions

See [tests/fixtures/sessions/README.md](tests/fixtures/sessions/README.md) and [planning/REFERENCE_CASES.md](planning/REFERENCE_CASES.md) for the exact `LOGFILEON` / `DXFOUT` recording checklist, SHA-256 manifest format, and epistemic labeling rules.
