# Review rules where Python, NIST and MASSO differ

Decided 2026-12-22 from the MASSO documentation (pages last updated 5 October 2026). MASSO wins. LinuxCNC and NIST are not evidence of how this controller behaves. Where MASSO is silent the review says so instead of choosing quietly.

| Topic | Rule | Source |
|---|---|---|
| K in G81, G83 | Repeats at the same position. X and Y never step, also under G91. An incremental X or Y in the block is applied once. | [G81](https://docs.masso.com.au/supported-g-codes/g81-drilling-cycle) |
| Z or R in a canned cycle under G91 | Not documented. Report `G91 canned cycle Z and R reference is not documented by MASSO; hole depth unknown` and stop the trace. | [G91](https://docs.masso.com.au/supported-g-codes/g91-set-distance-mode-to-incremental) covers only programmed positions |
| G2, G3 under G18 | Right-handed ZX plane, as in the lead-in of the Fusion MASSO sample. Report once per program `G18 arc direction follows the Fusion MASSO post; MASSO does not document it`. | [G18](https://docs.masso.com.au/supported-g-codes/g18-zx-plane-selection), examples/open-gcode/fusion-masso-post |
| G2, G3 under G19 | Right-handed YZ plane. Report once per program `G19 arc direction is not documented by MASSO`. | [G19](https://docs.masso.com.au/supported-g-codes/g19-yz-plane-selection) |
| G92 | The axis does not move, its work coordinate becomes the stated value. Later absolute words use the shifted coordinate. | [G92](https://docs.masso.com.au/supported-g-codes/g92-temporary-work-offset) |
| G92.1 | Cancels all G92 offsets. Modeled, the trace continues. Record it as `G92.1 cancels the temporary offset`. | [G92.1](https://docs.masso.com.au/supported-g-codes/g92.1-cancel-temporary-work-offset) |
| Program end with an active G92 | Report `G92 offset still active at program end; MASSO keeps it until G92.1`. | [G92](https://docs.masso.com.au/supported-g-codes/g92-temporary-work-offset) |
| Parentheses | Everything between them is ignored, also a semicolon. | [Comments](https://docs.masso.com.au/supported-g-codes/comments) |
| Nested parentheses | Not allowed by MASSO. Report `nested parentheses are not allowed by MASSO` and keep tracing. | [Comments](https://docs.masso.com.au/supported-g-codes/comments) |
| Feed or spindle missing in a cycle | Reported like G1. MASSO does not say what happens. | D-014 |
| Non-ASCII look-alike letters | Unparsed text, stops the trace. | D-016 |
| Arc radius tolerance | Not documented. Unchanged, 0.02 program units. In an inch program report a mismatch above 0.02 mm as `arc endpoint radii differ by <n> mm` without stopping. | open |
