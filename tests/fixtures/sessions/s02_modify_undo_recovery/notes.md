# s02_modify_undo_recovery

- **AutoCAD Version:** Autodesk AutoCAD 2027 (`R26.0`, `accoreconsole.exe`, Windows x64, English)
- **DXF Export:** `AC1032` (AutoCAD 2018 ASCII DXF), precision 16, `$INSUNITS = 4` (millimeters), `$MEASUREMENT = 1`
- **Capture Date:** 2026-12-25 (recorded in neutral directory `C:\CADLearnSessions\s02_modify_undo_recovery\`)
- **Scenario:** `LIMITS`, `RECTANG`, `OFFSET` (real geometry creation), `LINE`, `TRIM` (Fence), `FILLET` (R=8, Polyline), `CHAMFER` (D=5/5, Polyline), `CIRCLE`, `COPY`, `MOVE`, `ROTATE`, `MIRROR`, `CIRCLE` + `U`, `ERASE` + `OOPS`, `CIRCLE` + `UNDO 1` + `REDO` + `ERASE`.
- **Expected Honest Gaps:** `OOPS_STATE_UNCERTAIN`, `REDO_STATE_UNCERTAIN`, trimmed `LINE` (`LOG_STEP_WITHOUT_DXF_MATCH`), and modified/transformed polylines and circles (`DXF_ENTITY_WITHOUT_LOG_MATCH`) because standard `LOGFILEON` omits entity handles and object picks.
