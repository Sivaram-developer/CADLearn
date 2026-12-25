# s03_layers_hatch_dims

- **AutoCAD Version:** Autodesk AutoCAD 2027 (`R26.0`, `accoreconsole.exe`, Windows x64, English)
- **DXF Export:** `AC1032` (AutoCAD 2018 ASCII DXF), precision 16, `$INSUNITS = 4` (millimeters), `$MEASUREMENT = 1`
- **Capture Date:** 2026-12-25 (recorded in neutral directory `C:\CADLearnSessions\s03_layers_hatch_dims\`)
- **Scenario:** `-LAYER` (creating `OUTLINE`, `HATCHING`, `DIMS`), `CLAYER`, closed `RECTANG` + closed `PLINE`, two associative `-HATCH` (`ANSI31` scale 4 angle 45 and scale 6 angle 0), `DIMLINEAR`, `DIMALIGNED` (exact `78.1025` vs logged rounded `78.1`), `CIRCLE` + `DIMRADIUS`, `-TEXT` (`PLATE A`), `-MTEXT` (`DETAIL B\PTHICK 10mm` with AutoCAD 2018+ trailing `101 Embedded Object`), plus navigation noise (`ZOOM`, `PAN`, `REGEN`).
- **Real Bugs Caught By This Fixture:** (1) `civkit-drawing` `parse_mtext` failed on trailing `101 Embedded Object` group code reuse; (2) `DIMALIGNED` rounded `Dimension text = 78.1` mismatched DXF `78.1025` until extension-point matching ran first; (3) associative `HATCH` required tracking multiple prior closed boundary handles instead of only the last one.
