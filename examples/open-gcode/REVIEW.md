# mill-review of the open samples

Run from the project root on 2026-12-20 after the MASSO dialect tracer landed:

`scripts/millroom mill review FILE --profile machine.json --out out/open-gcode/UNIQUE`

Every `review.json` status remains BLOCKED. `machine.json` still has null setup, tool, bounds, clearance, feed and RPM fields. Rapid rate is null. No review authorizes machining.

MASSO documentation snippets, the Sherline header and the Fusion post excerpt stay on the workshop machine. Their licenses do not grant redistribution.

The strict trace no longer produces zero moves on every file. Preview coverage is separate from machine clearance. A complete trace still leaves setup missing.

## Trace result

| File | Trace | Moves | Why it still blocks or stops |
| --- | --- | --- | --- |
| Elite Masso test | complete | 607 | Inch G20 path, N words, T1 M06, G80, G02/G03. No G54. Missing machine setup. |
| Elite Redline test | complete | 607 | Not MASSO, but the inch arc path now traces. Missing setup. |
| Elite Buildbotics test | complete | 609 | `%`, G20, G49 recorded as unlisted. Missing setup. |
| Spoilboard `main.nc` | stops in `2.nc` | 5 | Semicolon comments, G20, M06, G4, S0 and M98/M99 are followed. Incremental Y in `2.nc` starts from an unknown Y. The author assumed (0,0); the tracer does not invent that pose. |
| Spoilboard `1.nc` | stops in `2.nc` | 4 | Same unknown Y. Units unset because this file is not standalone. |
| Spoilboard `2.nc` | stops | 2 | Incremental X from unknown X. R-word quarters are never reached from a standalone review. |
| Spindle break-in and warm-up | complete | 0 | G20, G80, G40, G49, MSG, M01, G04, S words, M30. No XYZ motion. |
| Center-probe macro | stops | 0 | Not MASSO dialect. `#` variables and `IF/THEN` remain unparsed. |
| LinuxCNC `3D_Chips.ngc` | stops | 0 | Named parameters remain unparsed. |
| Fusion excerpt | stops at skip marker | 66 | G18 lead arcs and helical G17 arcs trace until `!!! BLOCKS SKIPPED HERE !!!`. Incomplete program. |
| Sherline header | complete | 6 | G20, T M6, G53. No cutting moves. G53 clears work XY. |
| MASSO arc/helix snippets | complete path, incomplete program | 2 | N words no longer stop the first block. Units often unset in the snippet. |
| `g81-drill.nc` / `g83-peck.nc` | cycles expand | 16 / 124 | Documented drill and peck examples reconstruct hole motions. No M30. |
| `g04-dwell.nc` | dwell only | 0 | Incomplete snippet. |
| `m06-toolchange.nc` | tool change only | 0 | T5 M06 recorded. |
| `g53-machine.nc` | machine move recorded | 1 | Work transform unknown. |
| `g93-rotary.nc` | traces A and X | 2 | Inverse-time feed flagged. |
| `g28-rotary-unwind.nc` | A then G28 | 2 | Home pose unknown. |
| `g38.2` / `g38.6` snippets | stop at probe | 1–2 | Probe hit pose unknown. |
| `g41-comp.nc` | stops at G41 | 2 | Compensation path not reconstructed. |
| `probe-z-init.nc` | stops at `Tx` | 0 | Vendor placeholder is not a tool number. MSG and G21 parse. |

## USB archive

Private originals under `private/masso-20261220/` were re-reviewed locally and are not in the hosted repository. Every archive review stays BLOCKED for missing setup.

| File | mill-review moves | Trace |
| --- | --- | --- |
| `hole.nc` | 8 | complete. Historical replay still tessellates the full circle separately. |
| `cricket.nc` and other flat jobs | full feed path | complete. Semicolon comments and M00/M02 parse. |
| `egg.nc`, `1001.nc`, `Lightsaber.nc` | full path including A | complete. G91.1 and G43 recorded as unlisted. Rotary sweep still unmodeled. |

## Failures fixed tonight

- Optional N numbers no longer stop the trace and appear in insight.
- G20 programs convert extents and feeds. Insight no longer labels inch F words as mm/min only.
- Semicolon comments, `%`, MSG and S0 parse.
- M06 is locally handled. T before M06 is recorded. Tool length stays unverified.
- G04, G18, G20, G28, G40, G53, G80, G81, G83, G91, G92, G93, G94, G98 and G99 no longer halt a reconstructable path.
- M98/M99 follow sibling numeric files when the review path is known.
- R-word arcs are listed and traced when the sweep is at most 90 degrees.
- Rotary A motion is recorded.

## Still stopped or unknown

- G38.2 and G38.6 probe hits
- G41/G42 cutter compensation
- G10 work-offset writes
- LinuxCNC macros and the claimed center-probe `#` language
- Fusion skip markers
- Spoilboard unknown starting Y/X
- Probe snippet placeholder `Tx`
- Missing setup on every file

Commanded extents are not machine limits. A clean static check would not authorize machining, and none of these checks is clean.
