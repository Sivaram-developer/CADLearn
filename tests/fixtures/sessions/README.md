# Paired AutoCAD Session Fixtures (`.LOG` + ASCII `.DXF`)

This directory holds **real AutoCAD 2027 paired session fixtures** used to verify and validate CADL across Layers 1–4.
`.gitattributes` preserves `*.log` and `*.dxf` files byte-exact (`-text`).

> No synthetic stand-in logs are stored here as if they were real AutoCAD output. Synthetic unit-test inputs live inside each crate's own test modules.

## Directory Layout (Per Session)

```text
tests/fixtures/sessions/
├── manifest.json                 # Registry of paired sessions, hashes, provenance, known gaps
├── README.md                     # This file
└── <session_id>/                 # e.g. s01_basic_bracket/
    ├── session.log               # Raw AutoCAD 2027 LOGFILEON output (unmodified)
    ├── drawing.dxf               # Matching ASCII DXF exported via DXFOUT (state version/precision)
    ├── expected.json             # Optional hand-verified expected operations, params & ambiguities
    ├── notes.md                  # Drawing context, intentional omissions, mouse-only steps, quirks
    └── screenshots/              # Optional intermediate or final screenshots
```

## Recording Checklist (AutoCAD 2027)

1. Start a clean drawing (or record initial state if continuing an existing drawing).
2. Enable logging with `LOGFILEON`; verify output path with `LOGFILENAME`.
3. Create the drawing normally. Note any GUI-only actions, `UNDO` sequences, or mid-session edits in `notes.md`.
4. Stop logging with `LOGFILEOFF`.
5. Export the final drawing as **ASCII DXF** (record exact DXF release and decimal precision, e.g., AutoCAD 2018 ASCII DXF, precision 16).
6. Record SHA-256 hashes of `session.log` and `drawing.dxf` in `manifest.json`.
7. Mark each entry in `expected.json` with epistemic tags (`observed_log`, `established_geometry`, `inferred`, `unknown`).

## Version Verification Matrix

| AutoCAD Release | Status | Backing Fixtures |
| --- | --- | --- |
| AutoCAD 2027 (`R26.0`, English, Windows) | **Verified** | `s01`–`s05` (`acad.exe` GUI + `accoreconsole.exe`) |
| AutoCAD 2026 | `pending_capture` | None yet |
| AutoCAD 2025 | `pending_capture` | None yet |
| AutoCAD 2024 | `pending_capture` | None yet |

## Privacy & Rights

Ensure every contributed session contains no customer secrets, proprietary client drawings, or personal file paths before committing. Run `python scripts/sanitize_session.py --log ... --dxf ... --in-place` on newly captured sessions, update SHA-256 digests in `manifest.json`, and verify with `python scripts/check_fixture_privacy.py` (enforced in CI).
