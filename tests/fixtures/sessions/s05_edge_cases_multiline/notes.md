# s05_edge_cases_multiline

- **AutoCAD Version:** Autodesk AutoCAD 2027 (`R26.0`, `accoreconsole.exe`, Windows x64, English)
- **DXF Export:** `AC1032` (AutoCAD 2018 ASCII DXF), precision 16, `$INSUNITS = 4` (millimeters), `$MEASUREMENT = 1`
- **Capture Date:** 2026-12-25 (recorded in neutral directory `C:\CADLearnSessions\s05_edge_cases_multiline\`)
- **Scenario:** Pre-existing `RECTANG` created *before* `LOGFILEON`, mid-session `LOGFILEON`, `CIRCLE`, non-ASCII `-MTEXT` (`Hole Ø12 ±0.1°` exhibiting genuine AutoCAD ANSI/UTF-8 mojibake `Hole Ã˜12 Â±0.1Â°` when read from UTF-8 `.scr`), `LINE`, and unknown command `NOTACOMMAND` (placed after `DXFOUT` because `accoreconsole.exe` stops script execution on `Unknown command`).
- **Expected Honest Gaps:** `NOTACOMMAND` (`COMMAND_ERROR_REPORTED`, `observed_log`) and pre-existing `RECTANG` (`DXF_ENTITY_WITHOUT_LOG_MATCH`, `unknown`).
