# Review: differences from `scripts/masso_trace.py`

The Python files named here were removed on 2026-12-23. They are in git under the tag `python-backend`.

The Rust review (`rust/crates/review`) is the same state machine as the Python review with the
deliberate improvements below. Python stays the default and the cross-check.

A request with `"compat": "python"` switches every item below off. In that mode the response equals
the Python response except for libm rounding (floats within 1e-9) and, for arcs whose sweep is a
whole multiple of 5 degrees, the number of sampled `path` points (see D-001). The differential test
compares in compat mode for exactness and in the default mode for the listed differences.

Each item: id, what changes, reason and evidence, test (Rust unit test in
`rust/crates/review/src/lib.rs`, `cargo test -p millroom-review`).

## Improvements

**D-001 Arc step count is robust to rounding noise.** Python takes `ceil(abs(sweep) / radians(5))`.
For an exact 60 degree arc, glibc gives a sweep of 60.00000000000001 and 13 path points, musl gives
59.99999999999999 and 12. Rust takes `ceil(ratio - 1e-9)`, so a sweep of k x 5 degrees always has k
points. Only the sampled `path` of an arc move changes. Evidence: geometry. Test
`d001_arc_steps_are_whole_for_multiples_of_five_degrees` (k = 1..35). Detect in a differential run:
`len(path)` differs by one and `sweep_deg / 5` is within 1e-9 of an integer. R-word arcs take their
centre from a square root, whose angle error is far above libm noise, so their ratio slack is 1e-6
(`R_STEP_SLACK`); `G1Z3X36.148Y.3` then `G2X62.59R26.442` is exactly 60 degrees and has 12 points. Test
`d001_r_arc_exact_sixty_degrees_has_twelve_points`.

**D-002 Feeds keep the units they were read in.** Python converts every F with the last G20/G21.
`G21 F100 ... G20 F100` gives `[254.0]`-style mixed results. Rust converts each feed with the units in
force at the end of its line and keeps `(native, units)` pairs, so `feeds_mm_min` may have more
entries than `feeds_native` (the same native number under two unit systems). A feed read before any
G20/G21 still uses the final units, as Python does (the cautious fallback, no new guess). Evidence:
G20/G21 are in `docs/gcodes.json` local_subset. Feeds that are equal in mm/min after conversion are listed once (`F300` then `G20 F300` gives
`[300, 7620]`, `F7620` in mm and `F300` in inch give `[7620]`). Test `d002_feeds_follow_their_units`,
`d002_equal_feeds_listed_once`.

**D-003 Insight keeps its pose in millimetres.** Python kept the insight pose in native units and
scaled arc extrema with the units of the line where the arc is, which is wrong when G20/G21 changed
between the start pose and the arc (`G21 G0 X25.4 ... G20 G3 ...`). Rust converts each word with the
units in force at the end of its line. The radius tolerance is not changed: it still counts in program
units (open question O-1). Test `d003_insight_arcs_use_mm_poses`.

**D-004 A unit change converts the known pose and says so.** The tracer stores poses in the units in
force. After `G21 ... G20` Python kept the old numbers, so `G91 X1` moved from the wrong place and
`last_position_mm` was wrong. Rust converts pos, G92 offsets, cycle R/Z/Q and the cycle initial Z
when the units change after a pose is known, and adds the finding
`G20 changes units after motion; known pose converted to inch` (or `G21 ... to mm`). A first G20/G21
with an unknown pose changes nothing. Findings removed as false: bounds, depth, clearance and arc
radius findings that Python derived from the unconverted pose (an inch number read as millimetres)
are removed as false, because the pose they test is not where the tool is. Evidence: geometry. Test `d004_unit_switch_converts_the_pose`.

**D-005 Insight extents under G91.** Python takes G91 words as coordinates, so `G91 G1 X5` twice from
X10 gave extents [5, 10]. Rust accumulates from the known pose ([10, 20]). A G91 move from an unknown
pose is left out of the extents and reported as
`L<n> G91 incremental move from unknown position; left out of extents`. Evidence: G91 is in
`docs/gcodes.json` and handled by the tracer the same way. Finding removed as false: Python's
`arc extents not expanded` is removed as false when the arc extents are now computed from the known
pose. When the extents of an arc cannot be computed (start pose not fully known, for example `Z4Y5G91X2`
then `G3X76R.7`) the finding stays: Rust keeps one whenever extents could not be computed. Test
`d005_incremental_extents`, `d005_arc_without_known_start_keeps_a_finding`.

**D-006 Insight extents leave G53 words out** and, as in the tracer, a G53 or G28 block makes the work pose of
the named axes (all axes for a bare G28) unknown until a later absolute word establishes them again;
an arc that needs such a start reports `arc extents not expanded`. Under G91 an R-word arc whose start
is unknown still gets its 90 degree finding, because the sweep depends only on chord and R. (G28 words
are the intermediate move and stay in the extents.) Property test `insight_extents_equal_trace_extents`
now includes G53, G28 and R arcs; test `d005_g91_r_arc_sweep_without_start_and_g53_clears_pose`.

General rule (insight): G10, G30 and G38.x move the tool or the work origin to a place the review does not
model, and a subprogram
called with M98 can leave the tool anywhere, so the axes are unknown until absolute words establish them again. Later G91 moves and arcs from them
get findings. Every other code keeps the programmed pose, even when the tracer stops on it (G9, G41, G73).
The 90 degree R-word finding is added whenever the chord, or both plane axes of start and end, are known,
whatever the helix axis is (G17, G18, G19), and for every negative R. Python measured the sweep from a pose
the program no longer establishes; that finding is removed as false, and `arc extents not expanded` stays. The property test cannot cover these, because the tracer stops on
them. Unit test `d005_r_sweep_known_with_unknown_helix_axis_and_g30_clears_pose`.

Original D-006 text: **Insight extents leave G53 words out.** G53 words are machine coordinates (the tracer already
records them with "work transform unknown"). Python mixed them into the program extents. Rust skips
them and reports `L<n> G53 machine coordinates are not program coordinates; left out of extents`.
Test `d006_machine_frame_stays_out_of_extents`.

**D-007 One finding per block.** The same message for the same block (file, line) is kept once.
Python repeated it for every sampled arc point, every canned-cycle pass and for the two rapid
clearance conditions, so `group_findings` counts were inflated. A block that runs again (a subprogram
repeat) still reports again. Test `d007_same_finding_once_per_block`.

**D-008 Canned cycle R shares the Z frame under G92.** Python applied the G92 offset to the cycle
Z but not to R, so the hole depth R - Z was wrong by the offset. Rust applies the D-010 offset to both. The
depth is a difference of two Z coordinates, so this holds in any frame. Test
`d008_cycle_depth_under_g92`.

**D-009 Arc checks use exact bounds.** Bounds, depth and plunge checks and insight extents use the
arc's end points and its axis extrema (analytic) instead of also using the 5 degree samples, which lie
between them. The set of distinct findings is the same (a sampled point can only violate a limit the
extrema violate), the duplicates go away (with D-007), and ulp-level false hits at a limit go away. Findings removed as false: a limit finding that only a
sampled point caused (an ulp past the limit that the exact extrema do not reach) is removed as false,
because the sample lies on the arc and cannot exceed the extrema.
Covered by `d007_same_finding_once_per_block` and the unchanged differential results.

**D-010 G92 keeps the pose in the G54 frame.** Python set `g92 = pose - stated`, set the pose to the
stated coordinate and then computed absolute words as `value - g92`. For `G21 G90 G54`, pose X10,
`G92 X0`, `G1 X5` it produced X-5 (a 5 mm move in -X) where every reading of G92 gives +5 mm. Rust
leaves the pose where it is, stores `offset = pose - stated` per axis (a second G92 replaces it) and
places absolute words at `value + offset`, so the case ends at X15. G54 bounds, `lowest_tip_z_mm` and
clearance are checked in that frame; canned cycle R and Z (D-008) use the same offset, and G20/G21
(D-004) convert it. For an axis whose pose is unknown no offset is invented: the axis stays unknown,
absolute words on it are not placed, and the findings `G92 <axes> from unknown position; ...` and
`G92 offset of <axes> unknown; absolute <axes> not placed in the G54 frame` say so. The G92 finding
text is unchanged. Insight: G92 words declare the program frame and are not moves, so they are left
out of the extents and reported as `L<n> G92 declares program coordinates; left out of extents`.
Insight keeps its pose in the G54 frame (mm) with the same offset (`pose - stated`, cleared by G92.1,
unaffected by G20/G21 because it is stored in mm), so absolute words after a G92 enter the extents
at `value + offset`: `G0 X10`, `G92 X0`, `G1 X5`, `G92.1`, `G1 X5` gives X [5, 15], as the trace does.
An absolute word on an axis whose pose was unknown at G92 is left out and reported as
`L<n> G92 offset unknown; word left out of extents`. G91 and arcs use the offset-free pose, so they
need none. The offset logic is small and kept separate in insight.rs and tracer.rs (the insight pose
is mm-only), checked against each other by the property test
`insight_extents_equal_trace_extents` (400 seeded programs with G92, G92.1, G90/G91, G20/G21 and
half-circle arcs; programs that do not trace completely are skipped).
Reason: geometry, holds for every definition of G92. MASSO agrees: the axis does not move and its work
coordinate becomes the stated value ([G92](https://docs.masso.com.au/supported-g-codes/g92-temporary-work-offset)). Tests `d010_*` (move +5, second G92, Z shift
followed by a cut below `lowest_tip_z_mm`, bounds, clearance, unknown axis, unit change, extents).

**D-011 Text where a number belongs does not raise.** Python raised `TypeError` from the clearance versus
lowest-tip comparison when either value was text. Rust reports `invalid <key>` (already the Python
finding) and skips the comparison. Reason: a crash hides every other finding. Test `d011_*`.

**D-012 Arc lengths are millimetres.** Python left `i`, `j`, `r` and `radius` of the arc record in
program units under G20, unlike every other length in the report, and listed the K offset of G19 as
`j`. Rust scales them by 25.4 and reports the offset of the second plane axis as `j`. Reason: unit
consistency of the response (docs/gcodes.json G20/G21). Test `d012_*`.

**D-013 G18 is the right-handed plane Z then X.** Python measured angles X then Z, which swaps G2 and
G3 and turned the repository lead-in quarter arc into 270 degrees. Rust uses Z as the first axis and K
before I. Evidence: the lead-in arc of the Fusion MASSO post (examples/open-gcode/fusion-masso-post) is a
quarter turn only in Z-then-X order, and [G18](https://docs.masso.com.au/supported-g-codes/g18-zx-plane-selection)
selects the ZX plane; MASSO does not document the arc direction, so the first G18 arc reports
`G18 arc direction follows the Fusion MASSO post; MASSO does not document it` (once per program). LinuxCNC
and NIST are not evidence for this controller. G19 is the right-handed YZ plane (unchanged from Python)
and its first arc reports `G19 arc direction is not documented by MASSO` (once per program,
[G19](https://docs.masso.com.au/supported-g-codes/g19-yz-plane-selection)). Test `d013_*`,
`g92_1_g92_end_nested_parens_and_plane_notes`.

**D-014 Missing feed or M3 inside a canned cycle is reported.** Python skipped the check while a cycle
was active. Rust reports it like a G1. MASSO does not say what happens, so this is a finding, not a
behaviour claim. Evidence: [G81](https://docs.masso.com.au/supported-g-codes/g81-drilling-cycle) drills
at the programmed feed. Test: tests/test_rust_review.py `cycle_needs_feed_and_spindle`.

**D-015 A semicolon inside parentheses stays in the comment.** Python cut at the first semicolon,
leaving an unbalanced parenthesis that stopped the trace. Evidence: MASSO ignores everything between
parentheses, also a semicolon ([Comments](https://docs.masso.com.au/supported-g-codes/comments)). Test
`d015_*`.

**D-016 Only ASCII letters are words.** Python `str.upper()` mapped U+017F and U+00DF to S and U+0131 to
I, so look-alike characters became spindle and arc words. Rust upper-cases ASCII only, so they stay
unparsed text and stop the trace (REVIEW-RULES.md: non-ASCII look-alike letters are unparsed text).
Evidence: MASSO documents G-code words as ASCII letters; no page lists any other character as a word
letter. Test `d015_*`.

**D-017 G91 canned cycle Z and R stop the trace.** In G91 Python took Z from the current Z. MASSO
documents G91 only for programmed positions ([G91](https://docs.masso.com.au/supported-g-codes/g91-set-distance-mode-to-incremental)),
not for the Z and R of a cycle, so Rust does not choose: it reports
`G91 canned cycle Z and R reference is not documented by MASSO; hole depth unknown` and stops. A G91
cycle block without Z and R is traced. Test `d017_g91_cycle_z_and_r_stop`.

**D-018 withdrawn.** An earlier version stepped X and Y on every K repeat in G91 (from NIST). MASSO
documents K as repeating at the same position ([G81](https://docs.masso.com.au/supported-g-codes/g81-drilling-cycle)),
so X and Y never step, also under G91, and an incremental X or Y in the block is applied once. This is
the Python behaviour, so there is no difference. Test `k_repeats_at_the_same_position`.

**D-019 G92.1 is modeled and an active G92 is reported at program end.** Python stopped at G92.1
(`unsupported G92.1`). Rust clears all G92 offsets, continues and records
`G92.1 cancels the temporary offset` ([G92.1](https://docs.masso.com.au/supported-g-codes/g92.1-cancel-temporary-work-offset)).
At M2 or M30 with an offset active it reports
`G92 offset still active at program end; MASSO keeps it until G92.1`
([G92](https://docs.masso.com.au/supported-g-codes/g92-temporary-work-offset)). Test
`g92_1_g92_end_nested_parens_and_plane_notes`.

**D-020 Nested parentheses are reported.** Python removed nested parentheses silently. MASSO does not
allow them ([Comments](https://docs.masso.com.au/supported-g-codes/comments)), so Rust reports
`nested parentheses are not allowed by MASSO` for the block and keeps tracing (the comment is still
ignored). Test `g92_1_g92_end_nested_parens_and_plane_notes`.

**D-021 Inch arc radius mismatch is a finding.** The endpoint-radius tolerance is 0.02 program units
(unchanged, open question O-1), which is 0.508 mm in an inch program. Rust reports a mismatch above
0.02 mm as `arc endpoint radii differ by <n> mm` and does not stop. Test
`inch_arc_radius_mismatch_is_a_finding`.

**D-022 A missing or unreadable subprogram is a clear error.** An M98 file that is not valid UTF-8 returns
an error naming the file, the M98 P number and the byte offset instead of a codec message. A text
`clearance_z_mm`, `lowest_tip_z_mm` or `max_*` value gives our own finding `invalid <key>` (D-011) and
never a Python TypeError text. Test `d011_text_profile_values_do_not_raise`.

**D-023 R of a canned cycle is not an arc radius in insight.** After G2 or G3, Python kept the arc motion through
`G81`/`G83` and read the retract plane R as a radius: a false `R-word arc sweep exceeds MASSO 90 degree limit`
or `arc extents not expanded`, and wrong extents. Both findings are removed as false for cycle blocks and for
G28 blocks. The tracer already handled the cycle as a cycle. Test `d023_cycle_r_is_not_an_arc_radius`.

## Same as Python on purpose (open questions, not guessed)

- **O-1 Arc radius tolerance in inch programs.** `RADIUS_TOL_MM = 0.02` is compared with program
  units, so a G20 program accepts 0.02 inch (0.508 mm) of endpoint radius mismatch. Scaling it to
  0.02 mm would stop the trace on ordinary 3-decimal inch files (the Buildbotics example stops at
  L30), and MASSO's own tolerance is not documented here. Kept.
- **G53 and G28 moves** do not run the profile checks (no limits are checked for them). Kept.
- **G4x/G10/G38 behaviour**, MASSO 90 degree R limit, tool length offsets: unchanged.
- A feed or plunge limit is compared with the programmed F, not with the helix slope. Kept.

## Python behaviour reproduced that you may want to fix in Python

- Probe moves (`G38.2`/`G38.6`) with G91 from an unknown position raise `ValueError` out of
  `review()`; Rust returns an error too (the bridge raises).
- `content after program end` sets `stopped` without a stop line.
- A subprogram that ends with M30 is accepted and un-ended.
- A mixed-type pair of `clearance_z_mm` / `lowest_tip_z_mm` raises `TypeError` in `_profile_errors` (fixed in Rust, D-011).
- Limits of the Rust core, returned as an error: more than 20 million moves, more than 200 million
  executed blocks, a G/M number longer than 65535 characters, a non-finite number in the result.
