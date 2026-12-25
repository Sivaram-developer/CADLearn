# s04_blocks_and_gui_gaps

- **AutoCAD Version:** Autodesk AutoCAD 2027 (`R26.0`, desktop GUI `acad.exe`, Education Non-Commercial, Windows x64, English)
- **DXF Export:** `AC1032` (AutoCAD 2018 ASCII DXF), precision 16, `$INSUNITS = 4` (millimeters), `$MEASUREMENT = 1`
- **Capture Date:** 2026-12-25
- **Scenario:** `-BLOCK` (`BOLT`), two `-INSERT BOLT` references at `(60,50)` scale `1.0` and `(110,50)` scale `1.2`, followed by an intentional **mouse-only GUI `Circle`** drawn from the Home ribbon between the two bolts (leaving zero coordinates or radius in `session.log`).
- **Scrubbing Disclosure:** Line 80's default angle-bracket prompt hint originally displayed the local launch directory of `Drawing1.scr`; only that directory prefix was replaced with `C:\CADLearnSessions\s04_blocks_and_gui_gaps\` to remove personal path metadata. No command, prompt, coordinate, or DXF byte was altered.
- **Expected Honest Gap:** The two `INSERT BOLT` references correlate cleanly, while the mouse-only GUI `CIRCLE` is flagged as `DXF_ENTITY_WITHOUT_LOG_MATCH` (`unknown`).
