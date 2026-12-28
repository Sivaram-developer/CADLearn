# Scrubbed Binary `.DWG` Fixtures

Fixtures in this directory are deterministic, zero-PII binary AutoCAD drawings committed for offline/headless integration checks.

| File | Format | Bytes | SHA-256 | Origin & Sanitization |
| --- | --- | --- | --- | --- |
| `s01_plate_ac1032.dwg` | `AC1032` | `32788` | `6abafe8e031c3f5a2732b11aeb8fb386b28e6d4e4d23e7bf26491a8bdce2c1e1` | Derived from `tests/fixtures/sessions/s01_basic_plate/` DXF and saved with AutoCAD `2027` `accoreconsole.exe` (`DwgVersion.Current`) after setting `DatabaseSummaryInfoBuilder` `Author` and `LastSavedBy` to `"cadlearnfixture"` so binary header and `SummaryInfo` XML metadata carry zero user PII with valid CRCs. Verified: `AUDIT` `Total errors found 0 fixed 0`, ASCII/UTF-16 PII hits `0`, `cadl extract-scene` (`13` entities, `2` layers, `4` blocks, `millimeters`), and `cadl convert-dwg` -> `cadl analyze` (`11` CivKit entities, `0` unsupported). |
