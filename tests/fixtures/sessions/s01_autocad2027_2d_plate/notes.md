# Session `s01_autocad2027_2d_plate`

- **Captured:** 2026-12-25 in **Autodesk AutoCAD 2027 (`R26.0`, English, Windows x64)** from clean `acadiso.dwt` template (`$INSUNITS = 4` mm, `$MEASUREMENT = 1` metric).
- **Exported DXF:** `AC1032` (AutoCAD 2018 ASCII DXF), 16 decimal places of precision, `$DWGCODEPAGE = ANSI_1252`.
- **Privacy-scrubbed preservation:** Both `session.log` (10,771 bytes) and `drawing.dxf` (127,738 bytes) retain exact AutoCAD 2027 structure, coordinates, handles, and line terminators; local user paths (`LOGFILENAME`, DWG source path) and `$LASTSAVEDBY` were replaced with neutral placeholders via `scripts/sanitize_session.py`.

## Commands Exercised
1. `LIMITS` (`0,0` to `420,297`)
2. `-UNITS` (Decimal `2`, precision `2`, Decimal degrees `1`, angle precision `2`, angle direction `0`, clockwise `N`)
3. `-DIMSTYLE` (`ST` status table output)
4. `XLINE` Horizontal through `0,0` and `XLINE` Vertical through `0,0`
5. `PLINE` #1 closed outer rectangle (`0,0 -> 160,0 -> 160,100 -> 0,100`, `C`)
6. `PLINE` #2 closed slot with `Arc` segment (`20,20 -> 70,20 -> A -> 70,60 -> L -> 20,60`, `C`)
7. `-HATCH` (`ANSI31`, scale `5`, angle `0`, `Select objects: L`)
8. `LINE` closed square using absolute, relative, and polar coordinates (`100,20 -> @40,0 -> @40<90 -> 100,60`, `C`)
9. `ARC` 3-point (`100,75 -> 120,90 -> 140,75`)
10. `CIRCLE` #1 (`40,80`, radius `8`) and `CIRCLE` #2 (`70,80`, diameter `12`)
11. `CIRCLE` #3 (`140,85`, radius `5`) immediately reversed by `U` (AutoCAD echoed `CIRCLE `)
12. `FILLET` (`R` `5`), followed by real empty-Enter repeat (`Command: \r\nFILLET`), `*Invalid selection*`, and `*Cancel*`
13. `DIMLINEAR` (`0,0 -> 160,0 -> 80,-15`, `Dimension text = 160`)
14. `OFFSET` (`5`, exited cleanly)
15. `ZOOM E`, `LOGFILENAME`, `LOGFILEOFF`

## Real AutoCAD 2027 Quirks Captured
- `[ AutoCAD - Fri Dec 25 01:01:03 2026  ]----...` session banner line
- Leading transparent command prefix `'_script`
- Idle `Command: *Cancel*` echoes
- Empty `Command: ` followed on the next line by echoed repeated command name (`FILLET`)
- Colon-less question prompt `Measure angles clockwise? [Yes/No] <N> N`
- Inline `*Cancel*` on a prompt line (`Select first object or [...]: *Cancel*`)
- Multi-line wrapped prompts (`Enter a dimension style option \r\n[...]: ST`, `Specify endpoint of arc ... or \r\n[...]: 70,60`, `Specify dimension line location or \r\n[...]: 80,-15`)
- Status echoes (`Dimension text = 160`, `Current line-width is 0.00`, `Current hatch pattern:  ANSI31`, `CIRCLE ` after `U`, `-DIMSTYLE ST` variable dump)
- Trailing lone `\r` at EOF on `Command: LOGFILEOFF\r`
