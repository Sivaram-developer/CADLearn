# Recorded 2D Exercise Sessions (`tests/fixtures/exercises/`)

This directory holds **observed, scrubbed AutoCAD `2025–2027` interaction recordings** fed into `cadl kb-build`.

- **Exercise specifications (separate from recordings):** See [docs/EXERCISE_RECORDING_CAMPAIGN.md](../../../docs/EXERCISE_RECORDING_CAMPAIGN.md).
- **Recording & scrubbing procedure:** See [.agents/skills/cad-exercise-recording/SKILL.md](../../../.agents/skills/cad-exercise-recording/SKILL.md).

> Do **not** commit fabricated recordings, unverified stand-ins, customer drawings, or unscrubbed personal paths here. Only add an `<exercise_id>/` folder once genuine recording capture, `cadl trace-replay` parity, and PII checks pass.

## Expected Layout Per Recorded Exercise

```text
tests/fixtures/exercises/<exercise_id>/
├── exercise.json           # { "exercise_id": "...", "tier": "T1", "operator_kind": "...", "notes": "..." }
├── session.manifest.json   # Produced by Cadl.Autocad.Live (status: "completed", SHA-256 digests)
├── events.jsonl            # Append-only delta trace (verified via cadl trace-replay exit 0)
├── drawing.dxf             # Paired AC1032 ASCII DXF (16-decimal precision)
├── session.log             # Optional raw LOGFILEON output (scrubbed)
└── notes.md                # Operator context, intentional variations, or recovery notes
```
