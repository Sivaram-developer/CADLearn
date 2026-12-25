---
name: cad-exercise-recording
description: >-
  Records, scrubs, validates, and compiles real AutoCAD 2025-2027 2D human interaction
  exercises (events.jsonl delta traces, LOGFILEON logs, ASCII DXF, and feedback ledgers)
  into CADLearn's deterministic Knowledge Base (cadl.knowledge.kb). Use when adding one
  of the ~30 tiered CAD exercises, replaying trace timelines, or folding human feedback
  into the Knowledge Base.
---

# 2D CAD Exercise Recording & Deterministic KB Rebuild Procedure

## 1. Recording an Exercise Session in Live AutoCAD (2025–2027)
1. Work inside a neutral path free of personal usernames (e.g., `C:\CADLearnSessions\<tier>_<slug>\`) to prevent PII leakage in raw `.LOG` or `.jsonl` records.
2. Select the `Cadl.Autocad.Live.dll` build matching the installed AutoCAD host CLR (`net8.0-windows` for AutoCAD `2025`–`2026.1.1`; `net10.0-windows` for AutoCAD `2026.1.2+` and `2027`).
3. In AutoCAD, `NETLOAD` `Cadl.Autocad.Live.dll` and run `CADL_RECORD_START` on a clean template with explicit units (`-UNITS` / `$INSUNITS`).
4. Draft the exercise naturally—retaining genuine construction lines (`XLINE`/centerlines), local `UCS` rotations, `OFFSET`/`TRIM`/`FILLET`/`MIRROR`/`ARRAY` sequences, and any organic corrections (`*Cancel*`, `U`/`UNDO`, `ERASE`). Do not sanitize mistakes; the motif miner extracts `PitfallSignatureDto` warnings from real correction sequences.
5. Run `CADL_RECORD_STOP` to flush the final `SceneKeyframe`, close `events.jsonl`, write ASCII `drawing.dxf` (`AC1032`, 16-decimal precision), and flush `session.log`.

## 2. Scrubbing, Replay Parity & Fixture Registration
1. Verify zero personal paths or proprietary blocks exist in `session.log`, `drawing.dxf`, and `events.jsonl`.
2. Run deterministic timeline verification (available once `cadl-trace` / Slice B ships):
   ```powershell
   cargo run -p cadl-cli -- trace-replay --trace <dir>/events.jsonl --out <dir>/replayed_scene.json
   ```
   Confirm every periodic `SceneKeyframe` checksum passes and final handle counts match `drawing.dxf`.
3. Compute SHA-256 digests for `events.jsonl`, `session.log`, and `drawing.dxf`, author `expected_motifs.json` with explicit epistemic tags, and register the entry in `manifest.json`.

## 3. Rebuilding & Verifying `cadl.knowledge.kb`
1. Compile the Knowledge Base from all registered exercise traces plus the replayable human feedback ledger (`cadl.knowledge.feedback`, available once `cadl-knowledge` / Slice C ships):
   ```powershell
   cargo run -p cadl-cli -- kb-build --exercises tests/fixtures/exercises --feedback knowledge/feedback_ledger.json --out knowledge/cadl_kb.json
   ```
2. Run a second build to a temporary path and assert byte-for-byte SHA-256 identity (confirming zero non-determinism), then run `cargo test --workspace` to verify hold-out reverse-construction benchmarks remain green.
