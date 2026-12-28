---
name: mill-review
description: Review, trace and preview MASSO mill NC or G-code files for G3-Touch-12345, including CAM output, feed changes, clearance and setup checks.
---
Read docs/setup.md. Preserve the source. After a job or NC is created, the post-create hook runs basic validation first, then this review on the exact bytes. Run `scripts/millroom mill review FILE --profile machine.json --out out/UNIQUE`, or `scripts/millroom job-hook --nc FILE --out out/UNIQUE` when the file was just drafted. The CLI passes the file path so M98 can follow sibling numeric subprograms. Read review.json even on exit 2. Compare the digest to the file under review. Inspect preview.svg, report.trace and the per-line endpoints and feeds. State first failing block and last known position. A stopped trace leaves the rest unknown. Never strip unsupported operations to make the check pass. Preview coverage is not machine clearance.

Check modal state, tool and length offsets, work zero, stock, holder sweep, entry, retract, spindle direction and run-up, chip evacuation and remaining material separately. Compare the actual tool radius to the programmed centerline and verify limits after coordinate transforms. For arcs check plane, center convention, direction, radius consistency, swept extrema and helix independently. Require a capable CAM simulation for unsupported geometry. Use camotics-compare only as an optional XYZ comparator after this review. Review controller event effects with masso-lua.

Report BLOCKED or MANUAL REVIEW, exact evidence, missing inputs and remediation. A clean static check cannot authorize machine operation.

When classifying rejected G words, consult docs/gcodes.json and docs/setup.md. Distinguish documented but locally unmodeled, unlisted, and confirmed machine-specific behavior. Preserve decimal codes. Never infer support from the integer prefix.
