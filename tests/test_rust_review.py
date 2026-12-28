"""The review of a program (rust/crates/review) from the outside.

  1. Closed-form checks: every expected value is worked out by hand in the comments.
  2. The rules of rust/DIFFERENCES.md, each with a proof from geometry or cited evidence.
  3. Recorded answers for hand written programs, subprograms, the examples and made-up strange programs
     (tests/golden/review.json.gz). They were recorded when each had been compared with the Python review that
     this one replaced. After a wanted change: MILLROOM_RECORD=1 python -m unittest tests.test_rust_review
  4. Facts that hold for every report, on the private programs too when they are here.
"""
import gzip
import json
import math
import os
import re
import subprocess
import tempfile
import time
import unittest
from pathlib import Path

from tests.core import CORE, ROOT, binary, call, example, program_from
from tests.programs import INDEX, invariants, make_case, profiles, review_file, tight_profile
from tests.test_answers import differences, short

SLOW = bool(os.environ.get("REVIEW_TESTS_SLOW"))
RECORD = bool(os.environ.get("MILLROOM_RECORD"))
GOLDEN = ROOT / "tests/golden/review.json.gz"
HDR = "G21 G90 G17 G54\n"
RUN = HDR + "G0 Z5\nG0 X0 Y0\nS8000 M3\n"
TAIL = "G0 Z5\nM5\nM30\n"
TIGHT = tight_profile()


class Runner:
    """run(src, cfg, files={name: text|bytes}, main='main.nc') -> report. Raises on engine error."""

    def __call__(self, src, cfg=None, files=None, main="main.nc", symlinks=None):
        cfg = TIGHT if cfg is None else cfg
        with tempfile.TemporaryDirectory(prefix="rr-") as tmp:
            path = None
            if files is not None or symlinks:
                for name, data in (files or {}).items():
                    p = Path(tmp) / name
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(data if isinstance(data, bytes) else data.encode())
                for name, target in (symlinks or {}).items():
                    os.symlink(target, Path(tmp) / name)
                path = Path(tmp) / main
                path.write_text(src)
            report, err = review_file(src, cfg, path)
            if err:
                raise RuntimeError(err)
            return report


def ends(report):
    return [m["end"] for m in report["moves"]]


def finds(report, pattern):
    return [e for e in report["errors"] if re.search(pattern, e)]


def feed_moves(report):
    return [m for m in report["moves"] if not m["rapid"] and "end" in m and m["end"]]


# ------------------------------------------------------------------ closed-form checks
# Each function takes (t, run). Values are derived by hand in the comments.
CF = {}


def cf(name):
    def wrap(fn):
        CF[name] = fn
        return fn

    return wrap


@cf("inch_conversion")
def _(t, run):
    # 1 in = 25.4 mm exactly: X1 Y2 Z-0.5 -> 25.4 50.8 -12.7, F10 in/min -> 254 mm/min
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X0 Y0\nS10000 M3\nG1 X1 Y2 Z-0.5 F10\nG0 Z0.2\nM5\nM30\n", {})
    cut = feed_moves(r)[-1]
    for axis, want in (("X", 25.4), ("Y", 50.8), ("Z", -12.7)):
        t.assertAlmostEqual(cut["end"][axis], want, delta=1e-9)
    t.assertAlmostEqual(cut["feed"], 254.0, delta=1e-9)
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][1], 25.4, delta=1e-9)
    t.assertAlmostEqual(ex["Z"][0], -12.7, delta=1e-9)
    t.assertEqual(r["insight"]["units"], "inch")
    t.assertEqual(r["trace"]["units"], "inch")


@cf("inch_limits_in_mm")
def _(t, run):
    # tight profile is in mm: 5 in = 127 mm > 120, 4.7 in = 119.38 mm ok; F25 = 635 > 600, F23 = 584.2 ok
    base = "G20 G90 G17 G54\nG0 Z0.2\nG0 X0 Y0\nS10000 M3\n"
    bad = run(base + "G1 X5 F23\nG0 Z0.2\nM5\nM30\n")
    t.assertTrue(finds(bad, r"X outside tool-center bounds"))
    good = run(base + "G1 X4.7 F23\nG0 Z0.2\nM5\nM30\n")
    t.assertFalse(finds(good, r"outside tool-center bounds|max_feed"))
    fast = run(base + "G1 X1 F25\nG0 Z0.2\nM5\nM30\n")
    t.assertTrue(finds(fast, r"max_feed_mm_min exceeded"))
    deep = run(base + "G1 Z-0.2 F5\nG0 Z0.2\nM5\nM30\n")  # -5.08 mm < -3
    t.assertTrue(finds(deep, r"too deep"))
    ok = run(base + "G1 Z-0.1 F5\nG0 Z0.2\nM5\nM30\n")  # -2.54 mm
    t.assertFalse(finds(ok, r"too deep"))


@cf("units_switch_keeps_physical_position")
def _(t, run):
    # G20 X1 is 25.4 mm. After G21 and G91, G1 X10 lands at 25.4 + 10 = 35.4 mm.
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nS10000 M3\nG21\nG91\nG1 X10 F100\nG90\nG0 Z5\nM5\nM30\n", {})
    cut = feed_moves(r)[-1]
    t.assertAlmostEqual(cut["end"]["X"], 35.4, delta=1e-9)
    t.assertAlmostEqual(cut["end"]["Y"], 25.4, delta=1e-9)
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS10000 M3\nG20\nG91\nG1 X1 F10\nG90\nG0 Z5\nM5\nM30\n", {})
    cut = feed_moves(r)[-1]
    t.assertAlmostEqual(cut["end"]["X"], 35.4, delta=1e-9)  # 10 mm + 1 in
    t.assertAlmostEqual(cut["feed"], 254.0, delta=1e-9)  # the F word is read in the unit active on its line


@cf("units_switch_absolute_words")
def _(t, run):
    # Absolute words follow the unit active when they are read.
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nG21\nG0 X10\nG20\nG0 X2\nG21\nG0 Z5\nM30\n", {})
    xs = [m["end"].get("X") for m in r["moves"] if "X" in m["end"]]
    for got, want in zip(xs, [25.4, 10.0, 50.8]):
        t.assertAlmostEqual(got, want, delta=1e-9)


@cf("incremental_sums")
def _(t, run):
    # Five G91 X2 from X1 -> 11; Y -3 twice from 10 -> 4; back in G90 absolute X5 -> 5.
    src = (RUN + "G0 X1 Y10\nG91\n" + "G1 X2 F300\n" * 5 + "G1 Y-3\nG1 Y-3\nG90\nG1 X5\n" + TAIL)
    r = run(src, {})
    cuts = feed_moves(r)
    t.assertEqual([round(m["end"]["X"], 9) for m in cuts], [3, 5, 7, 9, 11, 11, 11, 5])
    t.assertEqual([round(m["end"]["Y"], 9) for m in cuts], [10, 10, 10, 10, 10, 7, 4, 4])


@cf("incremental_inch_sum")
def _(t, run):
    # ten G91 X0.1 in = 1 in = 25.4 mm from 0
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X0 Y0\nS10000 M3\nG91\n" + "G1 X0.1 F10\n" * 10 + "G90\nG0 Z0.2\nM30\n", {})
    t.assertAlmostEqual(feed_moves(r)[-1]["end"]["X"], 25.4, delta=1e-9)


@cf("incremental_from_unknown_stops")
def _(t, run):
    r = run("G21 G91 G17 G54\nG1 X5 F100\nG1 X5\nM30\n", {})
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"incremental X from unknown position"))
    t.assertEqual(r["moves"], [])


@cf("g92_offsets_later_words")
def _(t, run):
    # Machine is at X10 Y10. G92 X0 Y0 makes that point the origin of the shifted frame. X5 Y5 is then 5 further: 15, 15.
    r = run(RUN + "G0 X10 Y10\nG92 X0 Y0\nG1 X5 Y5 F300\n" + TAIL, {})
    t.assertTrue(finds(r, r"G92"))
    cut = feed_moves(r)[-1]
    t.assertAlmostEqual(cut["end"]["X"], 15, delta=1e-9)
    t.assertAlmostEqual(cut["end"]["Y"], 15, delta=1e-9)


G92_END = "G92 offset still active at program end; MASSO keeps it until G92.1"
G921 = "G92.1 cancels the temporary offset"


@cf("g92_end_of_program_and_cancel")
def _(t, run):
    # MASSO keeps G92 until G92.1: say so at the end of the program, unless it was cancelled.
    r = run(RUN + "G0 X10 Y10\nG92 X0 Y0\nG1 X5 Y5 F300\n" + TAIL, {})
    t.assertEqual(len(finds(r, re.escape(G92_END))), 1)
    r = run(RUN + "G0 X10 Y10\nG92 X0\nG92.1\nG1 X5 F300\n" + TAIL, {})
    t.assertTrue(finds(r, re.escape(G921)))
    t.assertFalse(finds(r, re.escape(G92_END)))
    t.assertFalse(r["trace"]["stopped"])
    # the axis did not move: after G92.1 the old coordinate is back, X5 is X5
    t.assertAlmostEqual(feed_moves(r)[-1]["end"]["X"], 5, delta=1e-9)
    r = run(RUN + "G0 X10 Y10\nG92 X0\nG92.1\nG92 X0\nG1 X5 F300\n" + TAIL, {})  # a new G92 after the cancel is active again
    t.assertTrue(finds(r, re.escape(G92_END)))
    t.assertAlmostEqual(feed_moves(r)[-1]["end"]["X"], 15, delta=1e-9)
    r = run(RUN + TAIL, {})
    t.assertFalse(finds(r, r"G92"))


@cf("g92_without_position_stops")
def _(t, run):
    r = run(HDR + "G92 X0\nG0 X5\nM30\n", {})
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"G92 from unknown position"))


@cf("g53_machine_move")
def _(t, run):
    r = run(RUN + "G0 X10 Y10\nG53 G0 Z-5\nG90 G0 Z5\n" + "M5\nM30\n")
    g53 = [m for m in r["moves"] if m.get("frame") == "G53"]
    t.assertEqual(len(g53), 1)
    t.assertEqual(g53[0]["end"], {})
    t.assertEqual(g53[0]["machine"], {"Z": -5})
    t.assertTrue(g53[0]["rapid"])
    t.assertTrue(finds(r, r"G53 machine coordinates recorded"))
    t.assertFalse(finds(r, r"too deep|outside tool-center"))  # machine frame is not the G54 frame


@cf("g28_home_unknown")
def _(t, run):
    r = run(RUN + "G0 X10 Y10 Z5\nG28 Z8\nG0 Z5\nM5\nM30\n")
    inter = [m for m in r["moves"] if m.get("frame") == "G28-intermediate"]
    t.assertEqual(len(inter), 1)
    t.assertEqual(inter[0]["end"]["Z"], 8)
    t.assertTrue(finds(r, r"G28 machine home recorded"))
    t.assertTrue(finds(r, r"G28 home pose unknown"))
    r = run(RUN + "G0 X10 Y10 Z5\nG91\nG28 Z0\nG90\nM5\nM30\n")
    inter = [m for m in r["moves"] if m.get("frame") == "G28-intermediate"]
    t.assertEqual(inter[0]["end"]["Z"], 5)  # incremental zero: the intermediate point is the current Z


def _cycle_run(run, body, cfg=None):
    return run(RUN + body + "G80\n" + TAIL, cfg)


@cf("g81_retract_modes")
def _(t, run):
    # G98 returns to the Z before the cycle (5), G99 to R (2). Bottom is Z-8 at feed.
    for mode, retract in (("G98", 5), ("G99", 2)):
        r = _cycle_run(run, f"{mode} G81 X10 Y10 Z-8 R2 F100\n")
        zs = [m["end"]["Z"] for m in r["moves"][2:6]]
        t.assertEqual(zs, [5, 2, -8, retract], mode)
        t.assertEqual([m["rapid"] for m in r["moves"][2:6]], [True, True, False, True])
        for m in r["moves"][2:6]:
            t.assertEqual((m["end"]["X"], m["end"]["Y"]), (10, 10))


@cf("g83_peck_depths")
def _(t, run):
    # R2 Q3 Z-8: pecks at 2-3=-1, -4, -7, then the remaining 1 mm to -8 (never deeper than Z)
    r = _cycle_run(run, "G98 G83 X10 Y10 Z-8 R2 Q3 F100\n")
    t.assertEqual([m["end"]["Z"] for m in feed_moves(r) if m["end"].get("X") == 10], [-1, -4, -7, -8])
    t.assertFalse(finds(r, r"peck count"))
    r = _cycle_run(run, "G98 G83 X10 Y10 Z-9 R2 Q3 F100\n")
    t.assertEqual([m["end"]["Z"] for m in feed_moves(r) if m["end"].get("X") == 10], [-1, -4, -7, -9])


@cf("g83_needs_positive_q")
def _(t, run):
    for q in ("", " Q0", " Q-1"):
        r = _cycle_run(run, f"G83 X10 Y10 Z-8 R2{q} F100\n")
        t.assertTrue(r["trace"]["stopped"], q)
        t.assertTrue(finds(r, r"G83 requires positive Q"), q)


@cf("cycle_needs_r_and_z")
def _(t, run):
    r = _cycle_run(run, "G81 X10 Y10 Z-8 F100\n")
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"canned cycle requires R and Z"))


G91_CYCLE = "G91 canned cycle Z and R reference is not documented by MASSO; hole depth unknown"


@cf("cycle_g91_z_or_r_stops")
def _(t, run):
    # REVIEW-RULES: MASSO does not document Z/R of a cycle under G91. Finding plus stop, no hole is drawn.
    for words in ("X10 Z-5 R2", "X10 Z-5", "X10 R2"):
        r = run(RUN + f"G91 G99 G81 {words} F100\nG80\nG90\n" + TAIL, {})
        t.assertTrue(r["trace"]["stopped"], words)
        t.assertTrue(finds(r, re.escape(G91_CYCLE)), (words, r["errors"]))
        t.assertEqual(r["status"], "BLOCKED")
        t.assertFalse([m for m in r["moves"] if not m["rapid"] and m["end"].get("X") == 10], words)
    r = run(RUN + "G91 G83 X10 Z-5 R2 Q1 F100\n" + TAIL, {})
    t.assertTrue(finds(r, re.escape(G91_CYCLE)))
    t.assertTrue(r["trace"]["stopped"])
    r = run(RUN + "G90 G99 G81 X10 Z-5 R2 F100\nG80\nG91 G0 X1\nG90\n" + TAIL, {})  # G91 without a cycle is fine
    t.assertFalse(finds(r, re.escape(G91_CYCLE)))


@cf("cycle_k_repeats_same_position")
def _(t, run):
    # REVIEW-RULES (MASSO G81): K repeats at the same position. X and Y never step, also under G91.
    r = run(RUN + "G99 G81 X10 Y10 Z-2 R2 K3 F100\nG80\n" + TAIL, {})
    bottoms = [m["end"] for m in feed_moves(r) if m["end"].get("Z") == -2]
    t.assertEqual([(b["X"], b["Y"]) for b in bottoms], [(10, 10)] * 3)
    # An incremental X in the block is applied once, then K repeats at that place (Z and R stay modal and absolute).
    r = run(RUN + "G90 G99 G81 X10 Y10 Z-2 R2 F100\nG91 G81 X5 K3\nG90 G80\n" + TAIL, {})
    bottoms = [m["end"] for m in feed_moves(r) if m["end"].get("Z") == -2]
    t.assertEqual([(b["X"], b["Y"]) for b in bottoms], [(10, 10), (15, 10), (15, 10), (15, 10)])
    r = run(RUN + "G98 G83 X10 Y10 Z-2 R2 Q1 K2 F100\nG80\n" + TAIL, {})
    t.assertEqual(len([m for m in feed_moves(r) if m["end"].get("Z") == -2]), 2)
    for k in ("0", "1.5", "-1"):  # not a repeat count: one pass, as before
        r = run(RUN + f"G99 G81 X10 Y10 Z-2 R2 K{k} F100\nG80\n" + TAIL, {})
        t.assertEqual(len([m for m in feed_moves(r) if m["end"].get("Z") == -2]), 1, k)


@cf("cycle_profile_checks")
def _(t, run):
    # clearance 3: R2 is a rapid below clearance. Z-4 is below lowest_tip -3. F200 plunge > 150.
    r = _cycle_run(run, "G98 G81 X10 Y10 Z-4 R2 F200\n")
    t.assertTrue(finds(r, r"rapid below clearance"))
    t.assertTrue(finds(r, r"too deep"))
    t.assertTrue(finds(r, r"max_plunge_mm_min exceeded"))
    t.assertFalse(finds(r, r"max_feed_mm_min exceeded"))  # 200 < 600


@cf("cycle_needs_feed_and_spindle")
def _(t, run):
    # A drill cycle cuts at feed. Without F and without M3 it must be reported like a G1 would be.
    src = HDR + "G0 Z5\nG0 X0 Y0\nG98 G81 X10 Y10 Z-2 R4\nG80\nG0 Z5\nM30\n"
    r = run(src)
    t.assertTrue(finds(r, r"feed requires M3 and positive F"))


@cf("arc_g17_quarter_ccw")
def _(t, run):
    # Start (10,0), center (0,0), end (0,10) CCW: +90 degrees, X 0..10, Y 0..10
    r = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0 F300\n" + TAIL, {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], 90, delta=1e-9)
    t.assertAlmostEqual(arc["radius"], 10, delta=1e-9)
    t.assertFalse(arc["clockwise"])
    t.assertEqual(arc["plane"], "G17")
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][0], 0, delta=1e-9)
    t.assertAlmostEqual(ex["Y"][1], 10, delta=1e-9)
    path = [m for m in r["moves"] if m.get("arc")][0]["path"]
    for p in path:
        t.assertAlmostEqual(math.hypot(p["X"], p["Y"]), 10, delta=1e-6)


@cf("arc_full_circle_cw")
def _(t, run):
    r = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG2 X10 Y0 I-10 J0 F300\n" + TAIL, {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], -360, delta=1e-9)
    ex = r["insight"]["extents_mm"]
    t.assertEqual([round(v, 9) for v in ex["X"]], [-10, 10])
    t.assertEqual([round(v, 9) for v in ex["Y"]], [-10, 10])


@cf("arc_345_ccw_and_cw")
def _(t, run):
    # Center (0,0) r5, start (3,4), end (-3,4). CCW passes 90 deg: Ymax 5, Xmin -3 (end), Ymin 4. sweep 2*atan2(3,4)=73.7398 deg.
    pre = RUN + "G0 X3 Y4\nG1 Z-1 F100\n"
    r = run(pre + "G3 X-3 Y4 I-3 J-4 F300\n" + TAIL, {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], math.degrees(2 * math.atan2(3, 4)), delta=1e-9)
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["Y"][1], 5, delta=1e-9)
    # CW takes the long way: sweep -(360-73.7398), X -5..5, Y -5..4
    r = run(pre + "G2 X-3 Y4 I-3 J-4 F300\n" + TAIL, {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], -(360 - math.degrees(2 * math.atan2(3, 4))), delta=1e-9)
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][0], -5, delta=1e-9)
    t.assertAlmostEqual(ex["X"][1], 5, delta=1e-9)
    t.assertAlmostEqual(ex["Y"][0], -5, delta=1e-9)


@cf("arc_extremum_triggers_bounds")
def _(t, run):
    # Start (90,100) -> end (10,100), center (50,100), r40, CCW through (50,140). Endpoints are inside Y<=120; the apex is not.
    r = run(RUN + "G0 X90 Y100\nG1 Z-1 F100\nG3 X10 Y100 I-40 J0 F300\n" + TAIL)
    t.assertTrue(finds(r, r"Y outside tool-center bounds"))
    r = run(RUN + "G0 X90 Y100\nG1 Z-1 F100\nG2 X10 Y100 I-40 J0 F300\n" + TAIL)  # CW goes under: Ymin 60, inside
    t.assertFalse(finds(r, r"outside tool-center bounds"))


@cf("arc_g19_quarter")
def _(t, run):
    # G19 plane order is Y then Z. Start Y10 Z0 center origin, CCW to Y0 Z10: +90
    r = run(RUN + "G0 Z0\nG0 X0 Y10\nG19\nG3 Y0 Z10 J-10 K0 F300\nG17\nG0 Z5\nM5\nM30\n", {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertEqual(arc["plane"], "G19")
    t.assertAlmostEqual(arc["sweep_deg"], 90, delta=1e-9)


@cf("arc_g18_direction_follows_zx_order")
def _(t, run):
    # NIST RS274NGC / LinuxCNC: arcs turn in the right-handed plane of the selected pair, G18 = Z then X.
    # Start X10 Z0 center origin, end X0 Z10: in (Z,X) the start is at 90 deg and the end at 0 deg, so G2 is -90 and G3 is +270.
    pre = RUN + "G0 Z0\nG0 X10 Y0\nG18\n"
    r = run(pre + "G2 X0 Z10 I-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", {})
    t.assertAlmostEqual([m for m in r["moves"] if m.get("arc")][0]["arc"]["sweep_deg"], -90, delta=1e-9)
    r = run(pre + "G3 X0 Z10 I-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", {})
    t.assertAlmostEqual([m for m in r["moves"] if m.get("arc")][0]["arc"]["sweep_deg"], 270, delta=1e-9)


@cf("arc_g18_repo_lead_arc_is_a_quarter")
def _(t, run):
    # tests/test_dialect.py lead arc: from X-160.02 Z5.08 with I5.08 K0 to X-154.94 Z0. Center X-154.94 Z5.08, radius 5.08.
    # Start is at the center's -X side, end at its -Z side: a lead-in quarter, which in Z-then-X order is -90 for G2.
    src = ("G21 G90 G17 G54\nG0 Z15.24\nG0 X-160.02 Y62.941\nG0 Z5.08\nS5000 M3\n"
           "G18 G2 X-154.94 Z0 I5.08 K0 F1000\nG17\nG0 Z15.24\nM5\nM30\n")
    arc = [m for m in run(src, {})["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], -90, delta=1e-6)


G18_NOTE = "G18 arc direction follows the Fusion MASSO post; MASSO does not document it"
G19_NOTE = "G19 arc direction is not documented by MASSO"


@cf("arc_plane_notes_once_per_program")
def _(t, run):
    pre = RUN + "G0 Z0\nG0 X10 Y0\n"
    r = run(pre + "G18\nG2 X0 Z10 I-10 K0 F300\nG3 X10 Z0 I0 K-10\nG17\nG0 Z15\nM5\nM30\n", {})
    t.assertEqual(len(finds(r, re.escape(G18_NOTE))), 1)
    t.assertFalse(finds(r, re.escape(G19_NOTE)))
    r = run(RUN + "G0 Z0\nG0 X0 Y10\nG19\nG3 Y0 Z10 J-10 K0 F300\nG2 Y10 Z0 J0 K-10\nG17\nG0 Z15\nM5\nM30\n", {})
    t.assertEqual(len(finds(r, re.escape(G19_NOTE))), 1)
    t.assertFalse(finds(r, re.escape(G18_NOTE)))
    r = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0 F300\n" + TAIL, {})
    t.assertFalse(finds(r, r"G1[89] arc direction"))
    r = run(RUN + "G0 Z0\nG0 X10 Y0\nG18\nG0 X5\nG17\n" + TAIL, {})  # plane selected, no arc: nothing to say
    t.assertFalse(finds(r, r"G18 arc direction"))


@cf("arc_r_word_quarter")
def _(t, run):
    # From (15,10) G2 to (10,5) R5: centers (10,10) [sweep -90] and (15,5) [sweep -270]. R>0 picks the minor arc.
    r = run(RUN + "G0 X15 Y10\nG1 Z-1 F100\nG2 X10 Y5 R5 F300\n" + TAIL, {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["sweep_deg"], -90, delta=1e-6)
    path = [m for m in r["moves"] if m.get("arc")][0]["path"]
    for p in path:
        t.assertAlmostEqual(math.hypot(p["X"] - 10, p["Y"] - 10), 5, delta=1e-6)
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][1], 15, delta=1e-9)


@cf("arc_r_word_rejections")
def _(t, run):
    pre = RUN + "G0 X15 Y10\nG1 Z-1 F100\n"
    half = run(pre + "G2 X5 Y10 R5 F300\n" + TAIL, {})  # chord 10, r5: 180 degrees, over MASSO's 90 limit
    t.assertTrue(half["trace"]["stopped"])
    t.assertTrue(finds(half, r"R-word"))
    neg = run(pre + "G2 X10 Y5 R-5 F300\n" + TAIL, {})
    t.assertTrue(neg["trace"]["stopped"])
    short = run(pre + "G2 X0 Y10 R4 F300\n" + TAIL, {})  # chord 15 needs r >= 7.5
    t.assertTrue(short["trace"]["stopped"])
    t.assertTrue(finds(short, r"R-word radius shorter than half chord"))


@cf("arc_radius_tolerance")
def _(t, run):
    # End radius 10.01 (diff 0.01 <= 0.02 mm) accepted. 10.05 rejected.
    ok = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10.01 I-10 J0 F300\n" + TAIL, {})
    t.assertFalse(ok["trace"]["stopped"])
    bad = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10.05 I-10 J0 F300\n" + TAIL, {})
    t.assertTrue(bad["trace"]["stopped"])
    t.assertTrue(finds(bad, r"unequal endpoint radii"))


@cf("arc_inch_radius_difference_note")
def _(t, run):
    # REVIEW-RULES: tolerance unchanged (0.02 program units) but a mismatch above 0.02 mm in an inch program is noted.
    pre = "G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nS10000 M3\nG1 Z-0.05 F5\n"
    ok = run(pre + "G3 X0 Y1.0003 I-1 J0 F10\nG0 Z0.2\nM30\n", {})  # 0.0003 in = 0.0076 mm
    t.assertFalse(finds(ok, r"arc endpoint radii differ"))
    r = run(pre + "G3 X0 Y1.001 I-1 J0 F10\nG0 Z0.2\nM30\n", {})  # 0.001 in = 0.0254 mm
    note = finds(r, r"arc endpoint radii differ by [0-9.]+ mm")
    t.assertEqual(len(note), 1)
    t.assertAlmostEqual(float(re.search(r"differ by ([0-9.]+) mm", note[0]).group(1)), 0.0254, delta=1e-3)
    t.assertFalse(r["trace"]["stopped"])
    r = run(pre + "G3 X0 Y1.05 I-1 J0 F10\nG0 Z0.2\nM30\n", {})  # 0.05 in is above 0.02 program units: stops
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"unequal endpoint radii"))
    r = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10.01 I-10 J0 F300\n" + TAIL, {})  # mm program: no note
    t.assertFalse(finds(r, r"arc endpoint radii differ"))


@cf("arc_helix")
def _(t, run):
    # 90 degrees from Z0 to Z-2: sample at 45 degrees is at Z-1, plunge limit 150 < F300, feed limit 600 is fine.
    r = run(RUN + "G0 Z0\nG0 X10 Y0\nG3 X0 Y10 Z-2 I-10 J0 F300\n" + TAIL)
    arc = [m for m in r["moves"] if m.get("arc")][0]
    t.assertAlmostEqual(arc["end"]["Z"], -2, delta=1e-9)
    mid = arc["path"][len(arc["path"]) // 2 - 1]
    t.assertAlmostEqual(mid["Z"], -1, delta=1e-9)
    t.assertTrue(finds(r, r"max_plunge_mm_min exceeded"))
    t.assertFalse(finds(r, r"max_feed_mm_min exceeded"))


@cf("arc_flat_not_plunge")
def _(t, run):
    r = run(RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0 F300\n" + TAIL)
    t.assertFalse(finds(r, r"max_plunge"))


@cf("arc_fields_in_mm")
def _(t, run):
    # 1 in radius arc: radius 25.4 mm, center offset I-25.4 mm, like every other length in the report
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nS10000 M3\nG1 Z-0.05 F5\nG3 X0 Y1 I-1 J0 F10\nG0 Z0.2\nM30\n", {})
    arc = [m for m in r["moves"] if m.get("arc")][0]["arc"]
    t.assertAlmostEqual(arc["radius"], 25.4, delta=1e-9)
    t.assertAlmostEqual(arc["i"], -25.4, delta=1e-9)
    t.assertAlmostEqual(arc["sweep_deg"], 90, delta=1e-9)


@cf("arc_from_unknown_position")
def _(t, run):
    r = run(HDR + "G3 X0 Y10 I-10 J0 F300\nM30\n", {})
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"arc from unknown position|unknown"))


@cf("profile_edges_inclusive")
def _(t, run):
    pre = RUN + "G1 Z1 F100\n"
    for word, bad in (("X120", False), ("X120.001", True), ("Y-20", False), ("Y-20.001", True), ("X-20.001", True)):
        r = run(pre + f"G1 {word} F300\n" + TAIL)
        t.assertEqual(bool(finds(r, r"outside tool-center bounds")), bad, word)
    for z, bad in (("-3", False), ("-3.001", True)):
        r = run(pre + f"G1 Z{z} F100\n" + TAIL)
        t.assertEqual(bool(finds(r, r"too deep")), bad, z)
    r = run(RUN + "G1 Z31 F100\n" + TAIL)  # Z hi is 30
    t.assertTrue(finds(r, r"Z outside tool-center bounds"))


@cf("profile_clearance")
def _(t, run):
    r = run(RUN + "G0 Z3\nG0 Z2.9\nM5\nG0 Z5\nM30\n")
    t.assertEqual(len(finds(r, r"rapid below clearance")), 1)
    r = run(RUN + "G1 Z2 F100\nG0 X5\nG0 Z5\nM5\nM30\n")  # XY rapid while below clearance
    t.assertTrue(finds(r, r"rapid below clearance"))
    r = run(RUN + "G1 Z2 F100\nM5\nM30\n")
    t.assertTrue(finds(r, r"final clearance missing"))


@cf("profile_feed_plunge")
def _(t, run):
    pre = RUN + "G0 Z2\n"
    r = run(pre + "G1 Z1 F150\nG1 X5 F600\n" + TAIL)
    t.assertFalse(finds(r, r"max_(feed|plunge)"))
    r = run(pre + "G1 Z1 F151\n" + TAIL)
    t.assertEqual([x for x in r["errors"] if "max_" in x][0].split(" ", 1)[1], "max_plunge_mm_min exceeded")
    t.assertFalse(finds(r, r"max_feed_mm_min exceeded"))
    r = run(pre + "G1 Z1 F601\n" + TAIL)
    t.assertTrue(finds(r, r"max_feed_mm_min exceeded") and finds(r, r"max_plunge_mm_min exceeded"))
    r = run(pre + "G1 X5 F601\n" + TAIL)  # lateral: feed limit only
    t.assertTrue(finds(r, r"max_feed_mm_min exceeded"))
    t.assertFalse(finds(r, r"max_plunge"))
    r = run(pre + "G93\nG1 X5 F9999\n" + TAIL)  # inverse time: F is not mm/min
    t.assertTrue(finds(r, r"G93 inverse time"))
    t.assertFalse(finds(r, r"max_feed"))


@cf("profile_feed_required")
def _(t, run):
    r = run(HDR + "G0 Z5\nG0 X0 Y0\nG1 X5\nM30\n")  # no M3, no F
    t.assertTrue(finds(r, r"feed requires M3 and positive F"))
    r = run(RUN + "G1 X5 F0\n" + TAIL)
    t.assertTrue(finds(r, r"nonpositive feed") and finds(r, r"feed requires"))
    r = run(RUN + "G1 X5\n" + TAIL)  # M3 on, no F ever
    t.assertTrue(finds(r, r"feed requires"))


@cf("profile_rpm")
def _(t, run):
    pre = HDR + "G0 Z5\nG0 X0 Y0\n"
    for s, msg in ((7999, "RPM outside setup"), (12001, "RPM outside setup"), (0, "spindle commanded on with S0")):
        r = run(pre + f"S{s} M3\nM5\nM30\n")
        t.assertTrue(finds(r, msg), s)
    for s in (8000, 12000):
        r = run(pre + f"S{s} M3\nM5\nM30\n")
        t.assertFalse(finds(r, r"RPM|spindle"), s)
    r = run(pre + "M3\nM5\nM30\n")
    t.assertTrue(finds(r, r"missing spindle speed"))
    r = run(pre + "S8000.5 M3\nM5\nM30\n")
    t.assertTrue(finds(r, r"invalid RPM"))
    r = run(pre + "S9000 M3\nM30\n")
    t.assertTrue(finds(r, r"spindle still commanded on"))
    r = run(pre + "S-5\nM30\n")
    t.assertTrue(finds(r, r"invalid RPM"))


@cf("profile_g55_not_checked_but_reported")
def _(t, run):
    r = run(HDR.replace("G54", "G55") + "G0 Z5\nG0 X500 Y0\nM30\n")
    t.assertTrue(finds(r, r"G55 work offset recorded; G54 bounds are not applied"))
    t.assertFalse(finds(r, r"outside tool-center"))


@cf("profile_invalid_and_missing")
def _(t, run):
    names = ["setup_source", "installed_tool", "firmware", "g54_tool_center_bounds_mm", "clearance_z_mm",
             "lowest_tip_z_mm", "max_feed_mm_min", "max_plunge_mm_min", "rpm_range"]
    r = run(RUN + TAIL, {})
    t.assertEqual(r["missing"], names)
    t.assertEqual(r["status"], "BLOCKED")
    bad = dict(TIGHT, g54_tool_center_bounds_mm={"X": [5, 5], "Y": [0, 1], "Z": [0, 1]})
    r = run(RUN + TAIL, bad)
    t.assertEqual(r["errors"], ["invalid XYZ bounds"])
    t.assertEqual((r["status"], r["moves"]), ("BLOCKED", []))
    t.assertNotIn("trace", r)
    r = run(RUN + TAIL, dict(TIGHT, clearance_z_mm=-3, lowest_tip_z_mm=-3))
    t.assertEqual(r["errors"], ["inconsistent clearance and minimum depth"])
    for key, value in (("max_feed_mm_min", 0), ("max_feed_mm_min", -1), ("lowest_tip_z_mm", False),
                       ("clearance_z_mm", True), ("rpm_range", [12000, 8000]),
                       ("rpm_range", [-1, 5]), ("rpm_range", [True, 10]), ("firmware", " "), ("setup_source", 5)):
        r = run(RUN + TAIL, dict(TIGHT, **{key: value}))
        t.assertEqual(r["errors"], ["invalid " + key], (key, value))


@cf("profile_text_where_number_expected")
def _(t, run):
    for key, value in (("clearance_z_mm", "3"), ("lowest_tip_z_mm", "-3"), ("max_feed_mm_min", "600")):
        r = run(RUN + TAIL, dict(TIGHT, **{key: value}))
        t.assertEqual(r["errors"], ["invalid " + key], key)
        t.assertEqual(r["status"], "BLOCKED")


@cf("end_of_program_findings")
def _(t, run):
    r = run(RUN + "G1 X5 F100\nG0 Z5\nM5\n")  # no M30
    t.assertTrue(finds(r, r"M30 missing or trace incomplete"))
    r = run(RUN + TAIL + "G1 X1\n")
    t.assertTrue(finds(r, r"content after M30"))
    r = run(HDR + "M5\nM30\n", {})
    t.assertTrue(finds(r, r"no commanded XYZ path|incomplete XYZ path"))
    r = run(RUN + "M2\nG1 X3 F100\n")
    t.assertTrue(finds(r, r"content after M30"))


@cf("only_clean_program_is_manual_review")
def _(t, run):
    src = RUN + "G1 Z1 F100\nG1 X10 F300\nG0 Z5\nM5\nM30\n"
    r = run(src)
    t.assertEqual(r["errors"], [])
    t.assertEqual(r["status"], "MANUAL REVIEW")
    t.assertTrue(r["trace"]["complete"])
    t.assertFalse(r["trace"]["stopped"])
    t.assertIsNone(r["trace"]["stopped_at"])


@cf("comments_and_words")
def _(t, run):
    src = RUN + "G0 X1 (rapid (to) start)\nN20 g1 x5 y5 f300 ; note\n(only a comment)\nMSG G1 X900\n%\nG1X6Y6F300\n" + TAIL
    r = run(src)
    t.assertFalse(r["trace"]["stopped"])
    xs = [m["end"]["X"] for m in feed_moves(r)]
    t.assertEqual(xs[-2:], [5, 6])
    t.assertNotIn(900, xs)


@cf("comment_with_semicolon_inside_parentheses")
def _(t, run):
    r = run(RUN + "G0 X1 (rapid; to start)\nG0 X2\n" + TAIL)
    t.assertFalse(r["trace"]["stopped"])
    t.assertFalse(finds(r, r"unparsed"))


@cf("nested_parentheses_reported_not_stopping")
def _(t, run):
    # REVIEW-RULES: MASSO does not allow nested parentheses. Report and keep tracing; everything inside is a comment.
    note = "nested parentheses are not allowed by MASSO"
    r = run(RUN + "G0 X1 (a (b) c)\nG0 X2\n" + TAIL)
    t.assertTrue(finds(r, re.escape(note)))
    t.assertFalse(r["trace"]["stopped"])
    t.assertEqual(list(dict.fromkeys(m["end"].get("X") for m in r["moves"] if m["end"].get("X") in (1, 2))), [1, 2])
    r = run(RUN + "G0 X1 (a (b (c)))\nG0 X2 (d (e))\n" + TAIL)
    t.assertFalse(r["trace"]["stopped"])
    t.assertTrue(finds(r, re.escape(note)))
    r = run(RUN + "G0 X1 (plain)\n" + TAIL)
    t.assertFalse(finds(r, r"nested parentheses"))


@cf("unbalanced_parenthesis_stops")
def _(t, run):
    r = run(RUN + "G0 X1 (open\nG0 X2\n" + TAIL)
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"unparsed syntax"))
    r = run(RUN + "G0 X1 ) \n" + TAIL)
    t.assertTrue(r["trace"]["stopped"])


@cf("non_ascii_lookalikes_do_not_become_words")
def _(t, run):
    for ch, label in (("\u017f", "S"), ("\u0131", "I"), ("\u00df", "S")):
        r = run(RUN.replace("S8000", ch + "8000") + "G0 Z5\nM30\n", {})
        t.assertTrue(r["trace"]["stopped"], hex(ord(ch)))
        t.assertTrue(finds(r, r"unparsed syntax"), hex(ord(ch)))


@cf("fullwidth_and_foreign_digits_rejected")
def _(t, run):
    for text in ("G1 X\uff15 F100", "G1 X\u0665 F100", "G1 X5\u00a0F100"):
        r = run(RUN + text + "\n" + TAIL)
        t.assertTrue(r["trace"]["stopped"] or r["errors"], repr(text))
        t.assertTrue(r["trace"]["stopped"], repr(text))


@cf("malformed_numbers_and_words")
def _(t, run):
    for bad in ("G1 X", "G", "G1 X1.2.3 F100", "G1 X--1 F100", "G1 X1e5 F100", "G1 X0x10 F100", "G1 X+ F100",
                "G1 X12345678901234567 F100", "G1 X5 X6 F100", "G1 B5 F100", "O100 sub", "G1 X5 $", "G1 #1=5"):
        r = run(RUN + bad + "\n" + TAIL)
        t.assertTrue(r["trace"]["stopped"], bad)
        t.assertTrue(r["errors"] and r["status"] == "BLOCKED", bad)
    for good in ("G1 X+5 F100", "G1 X.5 F100", "G1 X-.5 F100", "G1 X5. F100", "G01 X00005 F100", "G1 X99999999999999 F100"):
        r = run(RUN + good + "\n" + TAIL)
        t.assertFalse(r["trace"]["stopped"], good)


@cf("number_value_forms")
def _(t, run):
    r = run(RUN + "G1 X+5 F100\nG1 X.5\nG1 X-.5\nG1 X5.\nG1 X00007\n" + TAIL, {})
    t.assertEqual([m["end"]["X"] for m in feed_moves(r)], [5, 0.5, -0.5, 5, 7])


@cf("conflicting_blocks_stop")
def _(t, run):
    for bad in ("G0 G1 X5", "G2 G3 X5", "M3 M5", "G1 X5 F100 F200", "G1 X1 X2"):
        r = run(RUN + bad + "\n" + TAIL)
        t.assertTrue(r["trace"]["stopped"], bad)
        t.assertTrue(finds(r, r"duplicate/conflicting"), bad)


@cf("every_unmodeled_g_code_is_reported")
def _(t, run):
    quiet = {0, 1, 2, 3, 4, 17, 18, 19, 20, 21, 40, 54, 80, 81, 83, 90, 91, 94, 98, 99}
    for n in list(range(0, 130)) + [200, 300, 500, 999]:
        if n in quiet:
            continue
        label = f"G{n}"
        src = RUN + f"G1 Z1 F100\n{label} X5\nG0 Z5\nM5\nM30\n"
        r = run(src)
        t.assertTrue(r["errors"], label)
        if n in (2, 3):
            continue
        t.assertTrue(finds(r, rf"G0*{n}\b"), (label, r["errors"]))
    for dec in ("G38.2", "G38.3", "G38.6", "G38.7", "G54.1", "G59.3", "G61.1", "G91.1", "G92.1", "G64", "G43.1"):
        r = run(RUN + f"G1 Z1 F100\n{dec} Z-1 F10\nG0 Z5\nM5\nM30\n")
        t.assertTrue(finds(r, re.escape(dec.rstrip("0"))), dec)


@cf("probe_and_compensation_stop")
def _(t, run):
    for code in ("G38.2", "G38.6", "G41", "G42", "G10", "G73", "G82"):
        r = run(RUN + f"G1 Z1 F100\n{code} X5 F50\nG0 Z5\nM5\nM30\n")
        t.assertTrue(r["trace"]["stopped"], code)
        t.assertEqual(r["status"], "BLOCKED")
    r = run(RUN + "G1 Z1 F100\nG41\nG1 X5 F300\n" + TAIL)
    t.assertTrue(r["trace"]["stopped"])
    t.assertEqual(r["trace"]["stopped_at"], 6)


@cf("every_unmodeled_m_code_is_reported")
def _(t, run):
    for n in list(range(0, 130)) + [300, 999]:
        if n in (3, 5, 8, 9, 30, 2):
            continue
        r = run(RUN + f"G1 Z1 F100\nM{n}\nG0 Z5\nM5\nM30\n")
        t.assertTrue(r["errors"], n)
        t.assertTrue(finds(r, rf"M0*{n}\b"), (n, r["errors"]))
    for n in (7, 10, 17, 100):
        r = run(RUN + f"G1 Z1 F100\nM{n}\nG0 Z5\nM5\nM30\n")
        t.assertTrue(r["trace"]["stopped"], n)


@cf("every_unmodeled_word_letter_is_reported")
def _(t, run):
    for letter in "BCDEOUVW":
        r = run(RUN + f"G1 X5 {letter}5 F100\n" + TAIL)
        t.assertTrue(r["trace"]["stopped"], letter)
        t.assertTrue(finds(r, rf"unsupported {letter}"), letter)


@cf("m6_and_pauses")
def _(t, run):
    r = run(RUN + "T3 M6\nM0\nM1\n" + TAIL)
    t.assertTrue(finds(r, r"M06 tool change to T3"))
    t.assertTrue(finds(r, r"M00 pause recorded"))
    t.assertTrue(finds(r, r"M01 pause recorded"))
    t.assertFalse(r["trace"]["stopped"])
    r = run(RUN + "M6\n" + TAIL)
    t.assertTrue(finds(r, r"M06 without a preceding or same-block T word"))


@cf("g_and_m_misc_findings")
def _(t, run):
    for word, text in (("G43 H1", "G43"), ("G49", "G49"), ("G64", "G64"), ("G91.1", "G91.1"), ("G93", "G93 inverse time")):
        r = run(RUN + f"G1 Z1 F100\n{word}\n" + TAIL)
        t.assertTrue(finds(r, text), word)
        t.assertFalse(r["trace"]["stopped"], word)
    r = run(RUN + "G4 P1\nG94\nG40\nM8\nM9\n" + TAIL)
    t.assertEqual(r["errors"], [])


@cf("motion_modal_and_missing")
def _(t, run):
    r = run(HDR + "X5 Y5\nM30\n", {})
    t.assertTrue(finds(r, r"explicit initial motion missing"))
    t.assertTrue(r["trace"]["stopped"])
    r = run(RUN + "G1 X5 F100\nX6\nY7\nG0 X8\nX9\n" + TAIL)
    t.assertEqual([m["rapid"] for m in r["moves"][-5:-1]], [False, False, True, True])


@cf("modes_unset_reported_once")
def _(t, run):
    r = run("G0 Z5\nG0 X0 Y0\nG0 X1\nM30\n", {})
    for text in ("units unset", "G90/G91 unset", "G17/G18/G19 unset", "work offset unset"):
        t.assertEqual(len(finds(r, text)), 1, text)


@cf("crlf_matches_lf")
def _(t, run):
    lf = RUN + "G1 Z1 F100\nG1 X5 F300\nG1 X900 F300\n" + TAIL
    a, b = run(lf, {}), run(lf.replace("\n", "\r\n"), {})
    t.assertEqual(a["errors"], b["errors"])
    t.assertEqual(ends(a), ends(b))
    t.assertEqual(a["status"], b["status"])


@cf("empty_and_blank_sources")
def _(t, run):
    for src in ("", "\n", "   \n\t\n", "(only comment)", "%\n"):
        r = run(src, {})
        t.assertEqual(r["status"], "BLOCKED", repr(src))
        t.assertTrue(finds(r, r"M30 missing"), repr(src))
        t.assertEqual(r["moves"], [])


@cf("huge_inputs_terminate")
def _(t, run):
    start = time.monotonic()
    body = "G1 X1 Y1 F100\nG1 X2 Y2\n" * 25000
    r = run(RUN + "G1 Z1 F100\n" + body + TAIL, {})
    t.assertEqual(len(r["moves"]), 50004)
    r = run(RUN + "G0 X1 (" + "x" * 1_000_000 + ")\n" + TAIL, {})
    t.assertFalse(r["trace"]["stopped"])
    r = run(RUN + "G0 X1 " + "(" * 3000 + ")" * 3000 + "\n" + TAIL, {})
    t.assertFalse(r["trace"]["stopped"])
    r = run(RUN + "G0 X1 " + "(" * 200000 + "\n" + TAIL, {})  # deep unbalanced: must stop with a finding, not crash
    t.assertTrue(r["trace"]["stopped"])
    r = run("G0 X1 " + " " * 2_000_000 + "\n" + TAIL, {})
    t.assertTrue(r["errors"])
    t.assertLess(time.monotonic() - start, 120)


# ------------------------------------------------------------------ M98 fixtures
MAIN98 = RUN + "G1 Z1 F100\nM98 P1{extra}\nG0 Z5\nM5\nM30\n"


@cf("m98_basic_follow")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={"1.nc": "G1 X5 F100\nM99\n"})
    sub = [m for m in r["moves"] if m["file"] == "1.nc"]
    t.assertEqual([m["end"]["X"] for m in sub], [5])
    t.assertEqual({m["file"] for m in r["moves"] if m not in sub}, {"main.nc"})
    t.assertFalse(finds(r, r"ended without M99"))
    t.assertFalse(r["trace"]["stopped"])
    t.assertEqual(r["trace"]["file"], "main.nc")


@cf("m98_repeat_count")
def _(t, run):
    r = run(MAIN98.format(extra=" L3"), files={"1.nc": "G1 X5 F100\nM99\n"})
    t.assertEqual(len([m for m in r["moves"] if m["file"] == "1.nc"]), 3)
    r = run(MAIN98.format(extra=" L100"), files={"1.nc": "G1 X5 F100\nM99\n"})
    t.assertEqual(len([m for m in r["moves"] if m["file"] == "1.nc"]), 100)
    for bad in (" L0", " L101", " L-1"):
        r = run(MAIN98.format(extra=bad), files={"1.nc": "G1 X5 F100\nM99\n"})
        t.assertTrue(r["trace"]["stopped"], bad)
        t.assertTrue(finds(r, r"M98 L repeat out of local range"), bad)


@cf("m98_missing_and_bad_p")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={})
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"M98 P1 sibling file missing"))
    r = run(RUN + "M98\nM30\n", files={"1.nc": "M99\n"})
    t.assertTrue(finds(r, r"M98 requires P"))
    r = run(RUN + "M98 P1.5\nM30\n", files={"1.nc": "M99\n"})
    t.assertTrue(finds(r, r"M98 P must be an integer"))
    r = run(RUN + "M98 P1\nM30\n")  # no source path at all
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"M98"))


@cf("m98_names_and_dirs")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={"1.NC": "G1 X7 F100\nM99\n"})
    t.assertEqual([m["end"]["X"] for m in r["moves"] if m["file"] == "1.NC"], [7])
    r = run(MAIN98.format(extra=""), files={"1.cnc": "G1 X8 F100\nM99\n"})
    t.assertEqual([m["end"]["X"] for m in r["moves"] if m["file"] == "1.cnc"], [8])
    r = run(MAIN98.format(extra=""), files={"1.nc/inner.txt": "x"})  # a directory named 1.nc is not a program
    t.assertTrue(finds(r, r"sibling file missing"))
    r = run(RUN + "M98 P01\nM30\n", files={"1.nc": "G1 X5 F100\nM99\n"})  # leading zero
    t.assertTrue(any(m["file"] == "1.nc" for m in r["moves"]))


@cf("m98_symlink_not_followed")
def _(t, run):
    with tempfile.TemporaryDirectory(prefix="rr-secret-") as other:
        target = Path(other) / "real.nc"
        target.write_text("G1 X777 F100\nM99\n")
        r = run(MAIN98.format(extra=""), files={}, symlinks={"1.nc": str(target)})
        t.assertTrue(r["trace"]["stopped"])
        t.assertTrue(finds(r, r"M98 P1 sibling file missing"))
        t.assertFalse(any(m["end"].get("X") == 777 for m in r["moves"]))
    with tempfile.TemporaryDirectory(prefix="rr-secret-") as other:
        (Path(other) / "x").write_text("secret words G1 X5")
        r = run(MAIN98.format(extra=""), files={}, symlinks={"1.nc": str(Path(other) / "x")})
        t.assertNotIn("secret", json.dumps(r))
    r = run(MAIN98.format(extra=""), files={}, symlinks={"1.nc": "/nonexistent/path.nc"})  # dangling link
    t.assertTrue(r["trace"]["stopped"])
    r = run(MAIN98.format(extra=""), files={}, symlinks={"1.nc": "/dev/zero"})  # must not be read to the end
    t.assertTrue(r["trace"]["stopped"])


@cf("m98_unreadable_sibling")
def _(t, run):
    # Invalid UTF-8 in a sibling must produce a finding, not a crash and not silent acceptance.
    # A loud error (the bridge raises it, nothing is silently accepted) or a BLOCKED report with a finding are both safe.
    try:
        r = run(MAIN98.format(extra=""), files={"1.nc": b"G1 X5 F100\n\xff\xfe\nM99\n"})
    except RuntimeError as exc:
        t.assertRegex(str(exc), r"(?i)utf-?8|decode|unreadable|invalid")
        return
    t.assertTrue(r["trace"]["stopped"] or r["errors"])
    t.assertEqual(r["status"], "BLOCKED")


@cf("m98_bom_in_sibling")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={"1.nc": b"\xef\xbb\xbfG1 X5 F100\nM99\n"})
    t.assertEqual([m["end"]["X"] for m in r["moves"] if m["file"] == "1.nc"], [5])


@cf("m98_no_m99_and_end_codes")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={"1.nc": "G1 X5 F100\n"})
    t.assertTrue(finds(r, r"1\.nc ended without M99"))
    t.assertFalse(r["trace"]["stopped"])
    r = run(MAIN98.format(extra=""), files={"1.nc": "G1 X5 F100\nM30\n"})  # M30 inside a sub ends that sub
    t.assertFalse(finds(r, r"ended without M99"))
    t.assertTrue(r["trace"]["complete"])
    r = run(RUN + "G1 Z1 F100\nM99\nG1 X5 F100\n" + TAIL)
    t.assertTrue(finds(r, r"M99 in the main program recorded"))


@cf("m98_nested_ok_and_recursion_stops")
def _(t, run):
    r = run(MAIN98.format(extra=""), files={"1.nc": "M98 P2\nM99\n", "2.nc": "M98 P3\nM99\n", "3.nc": "G1 X5 F100\nM99\n"})
    t.assertFalse(r["trace"]["stopped"])
    t.assertEqual([m["file"] for m in r["moves"] if m["file"] != "main.nc"], ["3.nc"])
    start = time.monotonic()
    r = run(MAIN98.format(extra=""), files={"1.nc": "G1 X1 F100\nM98 P1\nM99\n"})  # calls itself
    t.assertTrue(r["trace"]["stopped"])
    t.assertEqual(r["status"], "BLOCKED")
    t.assertLess(len([m for m in r["moves"]]), 5000)
    t.assertLess(time.monotonic() - start, 20)


@cf("m98_depth_chain")
def _(t, run):
    # Chain of n files 1.nc -> 2.nc ... ; the limit is an implementation choice but a chain of 8 must work
    # and an endless chain must stop with a finding.
    files = {f"{i}.nc": f"M98 P{i + 1}\nM99\n" for i in range(1, 8)}
    files["8.nc"] = "G1 X5 F100\nM99\n"
    r = run(MAIN98.format(extra=""), files=files)
    t.assertFalse(r["trace"]["stopped"], r["errors"])
    files = {f"{i}.nc": f"M98 P{i + 1}\nM99\n" for i in range(1, 60)}
    files["60.nc"] = "G1 X5 F100\nM99\n"
    r = run(MAIN98.format(extra=""), files=files)
    t.assertTrue(r["trace"]["stopped"])
    t.assertTrue(finds(r, r"depth"))


@cf("m98_state_flows_through")
def _(t, run):
    # Modal state set in a sub (G91, units) carries into the main program, a position established in the sub is kept.
    r = run(RUN + "G1 Z1 F100\nM98 P1\nG1 X10 F300\n" + TAIL, files={"1.nc": "G1 X5 F100\nM99\n"})
    t.assertEqual([m["end"]["X"] for m in feed_moves(r)][-2:], [5, 10])


@cf("m98_explosion_is_bounded")
def _(t, run):
    # L100 at every one of 8 levels is 100**8 sub runs. The review must end with a finding in bounded time.
    files = {f"{i}.nc": f"M98 P{i + 1} L100\nM99\n" for i in range(1, 8)}
    files["8.nc"] = "G1 X5 F100\nM99\n"
    start = time.monotonic()
    try:
        r = run(MAIN98.format(extra=" L100"), files=files)
    except RuntimeError as exc:  # a loud, bounded refusal is as safe as a BLOCKED report
        t.assertRegex(str(exc), r"(?i)too many|limit|exceed")
        r = None
    t.assertLess(time.monotonic() - start, 60)
    if r is not None:
        t.assertEqual(r["status"], "BLOCKED")
        t.assertTrue(r["trace"]["stopped"])


class ClosedForm(unittest.TestCase):
    maxDiff = None


for _name, _fn in CF.items():
    setattr(ClosedForm, f"test_{_name}", lambda self, fn=_fn: fn(self, Runner()))


# ------------------------------------------------------------------ recorded answers
HAND = {
    "empty": ("", {}),
    "only_comment": ("(hello)\n", {}),
    "percent_wrapped": ("%\n" + RUN + "G1 Z1 F100\n" + TAIL + "%\n", TIGHT),
    "unit_switch_between_moves": ("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nS10000 M3\nG21\nG1 X10 F100\nG20\nG1 X2 F10\nG0 Z0.2\nM30\n", TIGHT),
    "unit_switch_incremental": ("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nG21\nG91\nG1 X10 F100\nG90\nM30\n", TIGHT),
    "g91_arc": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG91\nG3 X-10 Y10 I-10 J0 F300\nG90\n" + TAIL, TIGHT),
    "g91_cycle": (RUN + "G91 G99 G81 X10 Z-5 R2 F100\nG80\nG90\n" + TAIL, TIGHT),
    "g92_chain": (RUN + "G0 X10 Y10\nG92 X0 Y0\nG1 X5 Y5 F300\nG92 X0\nG1 X1 F300\n" + TAIL, TIGHT),
    "g92_without_axes": (RUN + "G0 X10 Y10\nG92\nG1 X5 F300\n" + TAIL, TIGHT),
    "g53_then_absolute": (RUN + "G0 X10 Y10\nG53 G0 Z0\nG90 G0 Z5\nG1 X3 F300\n" + TAIL, TIGHT),
    "g53_all_axes": (RUN + "G53 G0 X0 Y0 Z0\nG0 X1 Y1 Z5\n" + TAIL, TIGHT),
    "g28_axes": (RUN + "G0 X10 Y10\nG28 X0 Y0\nG0 X1 Y1\n" + TAIL, TIGHT),
    "g28_bare": (RUN + "G0 X10 Y10\nG28\nG0 Z5\n" + TAIL, TIGHT),
    "g28_incremental": (RUN + "G0 X10 Y10\nG91 G28 Z0\nG90\n" + TAIL, TIGHT),
    "r_arcs": (RUN + "G0 X15 Y10\nG1 Z-1 F100\nG2 X10 Y5 R5 F300\nG3 X15 Y0 R5\nG3 X15 Y0 R5\n" + TAIL, TIGHT),
    "r_arc_half": (RUN + "G0 X15 Y10\nG1 Z-1 F100\nG2 X5 Y10 R5 F300\n" + TAIL, TIGHT),
    "r_arc_exactly_90": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 R10 F300\n" + TAIL, TIGHT),
    "r_arc_slightly_over_90": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X-0.01 Y9.9999 R10 F300\n" + TAIL, TIGHT),
    "r_arc_with_ij": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 R10 I-10 J0 F300\n" + TAIL, TIGHT),
    "r_arc_same_point": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X10 Y0 R10 F300\n" + TAIL, TIGHT),
    "arc_ij_both_zero": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I0 J0 F300\n" + TAIL, TIGHT),
    "arc_wrong_axis_offsets": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 K-10 F300\n" + TAIL, TIGHT),
    "arc_only_i": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 F300\n" + TAIL, TIGHT),
    "g18_arc": (RUN + "G0 Z0\nG0 X10 Y0\nG18\nG2 X0 Z10 I-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", TIGHT),
    "g18_arc_r": (RUN + "G0 Z0\nG0 X10 Y0\nG18\nG3 X0 Z10 R10 F300\nG17\nG0 Z15\nM5\nM30\n", TIGHT),
    "g19_arc": (RUN + "G0 Z0\nG0 X0 Y10\nG19\nG3 Y0 Z10 J-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", TIGHT),
    "g19_full_helix": (RUN + "G0 Z0\nG0 X0 Y10\nG19\nG2 X5 Y10 Z0 J-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", TIGHT),
    "g18_helix_y": (RUN + "G0 Z0\nG0 X10 Y0\nG18\nG2 X10 Y8 Z0 I-10 K0 F300\nG17\nG0 Z15\nM5\nM30\n", TIGHT),
    "arc_in_inches": ("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nS10000 M3\nG1 Z-0.05 F5\nG3 X0 Y1 I-1 J0 F10\nG0 Z0.2\nM30\n", TIGHT),
    "arc_radius_tolerance": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10.0199 I-10 J0 F300\nG3 X-10 Y0.0201 I0 J-10.02 F300\n" + TAIL, TIGHT),
    "arc_tiny": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X10 Y0.0000001 I-10 J0 F300\n" + TAIL, TIGHT),
    "arc_mixed_motion": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0\nG1 X0.5\nG2 X0 Y0.5 I-0.5 J0\n" + TAIL, TIGHT),
    "cycle_all": (RUN + "G98 G81 X10 Y10 Z-2 R2 F100\nX20\nY20 Z-3\nG99 G83 X30 Y30 Z-6 R1 Q2 F80\nX40\nG80\nG0 Z5\n" + TAIL, TIGHT),
    "cycle_k": (RUN + "G99 G81 X10 Y10 Z-2 R2 K3 F100\nG99 G81 X10 Y10 Z-2 R2 K0 F100\nG81 X10 Z-2 R2 K1.5\nG80\n" + TAIL, TIGHT),
    "cycle_z_above_r": (RUN + "G98 G81 X10 Y10 Z5 R2 F100\nG98 G83 X10 Y10 Z5 R2 Q1 F100\nG80\n" + TAIL, TIGHT),
    "cycle_no_xy": (RUN + "G81 Z-2 R2 F100\nG80\n" + TAIL, TIGHT),
    "cycle_unknown_xy": (HDR + "S8000 M3\nG81 Z-2 R2 F100\nM30\n", TIGHT),
    "cycle_tiny_q": (RUN + "G98 G83 X10 Y10 Z-8 R2 Q0.001 F100\nG80\n" + TAIL, TIGHT),
    "cycle_then_motion_without_g": (RUN + "G81 X10 Y10 Z-2 R2 F100\nG80\nX5\n" + TAIL, TIGHT),
    "cycle_with_g1_same_line": (RUN + "G81 G1 X10 Y10 Z-2 R2 F100\n" + TAIL, TIGHT),
    "cycle_m_same_line": (RUN + "G81 X10 Y10 Z-2 R2 F100 M8\nG80\n" + TAIL, TIGHT),
    "cycle_g91": (RUN + "G91 G98 G81 X5 Y5 Z-1 R1 F100\nG80\nG90\n" + TAIL, TIGHT),
    "cycle_inch": ("G20 G90 G17 G54\nG0 Z0.2\nG0 X0 Y0\nS8000 M3\nG98 G81 X1 Y1 Z-0.1 R0.1 F10\nG80\nG0 Z0.2\nM30\n", TIGHT),
    "work_offsets": (RUN + "G55\nG0 X500 Y500\nG59\nG54\nG0 X1\n" + TAIL, TIGHT),
    "feed_modes": (RUN + "G93\nG1 X5 F100000\nG94\nG1 X6 F100000\n" + TAIL, TIGHT),
    "spindle_cases": (HDR + "G0 Z5\nG0 X0 Y0\nM3\nS100\nS0\nS12000.5\nS5000 M3\nS-1\nM5\nM3 S9999\nM30\n", TIGHT),
    "tool_change": (RUN + "T5\nM6\nM06\nT3 M6\nM6 T4\n" + TAIL, TIGHT),
    "pauses": (RUN + "M0\nM00\nM1\nM01\n" + TAIL, TIGHT),
    "m_codes_unknown": (RUN + "M7\n" + TAIL, TIGHT),
    "m_decimal": (RUN + "M3.5\nM8.0\nM08\nM 3\n" + TAIL, TIGHT),
    "g_decimal_forms": (RUN + "G1.0 X5 F100\nG01 X6\nG0.0 X7\nG1.5 X8\nG 1 X9\n" + TAIL, TIGHT),
    "spaces_in_words": (RUN + "G1 X 5 Y 6 F 100\nG 1 X7\nX 8\n" + TAIL, TIGHT),
    "lowercase": (RUN.lower() + "g1 x5 f100\ng0 z5\nm5\nm30\n", TIGHT),
    "n_words": (RUN + "N10 G1 X5 F100\nN20\nN30.5 G1 X6\nN G1 X7\nN-1 X8\n" + TAIL, TIGHT),
    "msg_forms": (RUN + "MSG\nMSG G1 X500\nmsg hello\nMSGX5\n  MSG\n" + TAIL, TIGHT),
    "comment_forms": (RUN + "G0 X1 ()\nG0 X2 (a)(b)\nG0 X3 (a (b) c)\n(x)G0 X4(y)\n(((())))\nG0 X5 ;(\nG0 X6 ; )\n" + TAIL, TIGHT),
    "comment_semicolon_in_parens": (RUN + "G0 X1 (a; b)\nG0 X2 ; (\nG0 X3 (a) ; b (\n" + TAIL, TIGHT),
    "comment_unbalanced": (RUN + "G0 X1 (a\nG0 X2\n" + TAIL, TIGHT),
    "comment_unbalanced_close": (RUN + "G0 X1 a)\nG0 X2\n" + TAIL, TIGHT),
    "percent_in_middle": (RUN + "G0 X1 %\n" + TAIL, TIGHT),
    "percent_twice": ("%\n%\n" + RUN + TAIL, TIGHT),
    "unicode_lookalikes": (RUN + "G0 \u017f9000 X1\n\u0131 5\nG0 X1 \u00df\n" + TAIL, TIGHT),
    "unicode_in_comment": (RUN + "G0 X1 (\u00e5\u00e4\u00f6 \u2028 \u2603)\n" + TAIL, TIGHT),
    "unicode_whitespace": (RUN + "G0\u00a0X1\nG0\u3000X2\nG0\u2003X3\n" + TAIL, TIGHT),
    "unicode_digits": (RUN + "G0 X\u0665\nG0 X\uff15\n" + TAIL, TIGHT),
    "bom_first": ("\ufeff" + RUN + TAIL, TIGHT),
    "nul": (RUN + "G0 X1\x00\n" + TAIL, TIGHT),
    "crlf": ((RUN + "G1 Z1 F100\nG1 X900 F300\n" + TAIL).replace("\n", "\r\n"), TIGHT),
    "lone_cr": ((RUN + "G1 Z1 F100\nG1 X900 F300\n" + TAIL).replace("\n", "\r"), TIGHT),
    "ls_separator": (RUN + "G1 Z1 F100\u2028G1 X900 F300\u2028" + TAIL, TIGHT),
    "ps_separator": (RUN + "G1 Z1 F100\u2029G1 X900 F300\u2029" + TAIL, TIGHT),
    "nel_separator": (RUN + "G1 Z1 F100\x85G1 X900 F300\x85" + TAIL, TIGHT),
    "vt_ff_separators": (RUN + "G1 Z1 F100\x0bG1 X900 F300\x0c" + TAIL, TIGHT),
    "fs_gs_rs_separators": (RUN + "G1 Z1 F100\x1cG1 X900 F300\x1dG1 X800 F300\x1e" + TAIL, TIGHT),
    "separator_in_comment": (RUN + "G0 X1 (a\u2028b)\nG0 X2\n" + TAIL, TIGHT),
    "no_trailing_newline": (RUN + "G1 Z1 F100\n" + TAIL.rstrip("\n"), TIGHT),
    "blank_lines_between": (RUN.replace("\n", "\n\n") + TAIL, TIGHT),
    "tabs": (RUN.replace(" ", "\t") + TAIL, TIGHT),
    "number_forms": (RUN + "G1 X1e5 F100\n" + TAIL, TIGHT),
    "long_number_14": (RUN + "G1 X1.234567890123 F100\n" + TAIL, TIGHT),
    "long_number_15": (RUN + "G1 X1.2345678901234 F100\n" + TAIL, TIGHT),
    "long_int_with_sign": (RUN + "G1 X+1234567890123 F100\nG1 X-1234567890123 F100\n" + TAIL, TIGHT),
    "huge_x": (RUN + "G1 X99999999999999 F100\n" + TAIL, TIGHT),
    "huge_g": (RUN + "G99999999999999\n" + TAIL, TIGHT),
    "negative_zero": (RUN + "G1 X-0 Y-0.0 F100\n" + TAIL, TIGHT),
    "m30_early": (RUN + "M30\nG1 X1\nG1 X2\n", TIGHT),
    "m2_early": (RUN + "M2\n(comment)\nMSG\n%\n\n", TIGHT),
    "m30_with_spindle": (RUN + "M30\n", TIGHT),
    "stop_codes": (RUN + "G41\nG1 X5\n", TIGHT),
    "bad_profile_bounds": (RUN + TAIL, dict(TIGHT, g54_tool_center_bounds_mm={"X": [1, 0], "Y": [0, 1], "Z": [0, 1]})),
    "bad_profile_bounds_shape": (RUN + TAIL, dict(TIGHT, g54_tool_center_bounds_mm=[1, 2])),
    "bad_profile_bool": (RUN + TAIL, dict(TIGHT, clearance_z_mm=True)),
    "bad_profile_string": (RUN + TAIL, dict(TIGHT, max_feed_mm_min="600")),
    "bad_profile_rpm": (RUN + TAIL, dict(TIGHT, rpm_range=[8000])),
    "bad_profile_neg_rpm": (RUN + TAIL, dict(TIGHT, rpm_range=[-1, 10])),
    "bad_profile_text": (RUN + TAIL, dict(TIGHT, firmware="")),
    "bad_profile_numeric_text": (RUN + TAIL, dict(TIGHT, installed_tool=5)),
    "bad_profile_clearance": (RUN + TAIL, dict(TIGHT, clearance_z_mm=-5, lowest_tip_z_mm=-3)),
    "bad_profile_several": (RUN + TAIL, dict(TIGHT, clearance_z_mm="x", max_plunge_mm_min=0, rpm_range=[5, 1])),
    "profile_extra_keys": (RUN + TAIL, dict(TIGHT, unknown_key=1)),
    "profile_float_values": (RUN + "G1 Z-2.9999 F599.9999\n" + TAIL, dict(TIGHT, max_feed_mm_min=600.0, clearance_z_mm=3.0)),
    "profile_partial": (RUN + "G1 X500 Y500 Z-50 F9999\n" + TAIL, {"clearance_z_mm": 3}),
    "profile_only_bounds": (RUN + "G1 X500 Y500 Z-50 F9999\n" + TAIL, {"g54_tool_center_bounds_mm": TIGHT["g54_tool_center_bounds_mm"]}),
    "profile_null_values": (RUN + TAIL, {k: None for k in TIGHT}),
    "profile_rpm_int_float": (HDR + "G0 Z5\nG0 X0 Y0\nS8000.0 M3\nM5\nM30\n", dict(TIGHT, rpm_range=[8000.0, 12000.0])),
    "rapid_rules": (RUN + "G1 Z2 F100\nG0 X5\nG0 Z1\nG0 Z4\nG0 X0 Y0 Z2\n" + TAIL, TIGHT),
    "no_motion_word_data": (RUN + "G1 F100\nG1 S9000\nT1\nG1 F200 Z1\n" + TAIL, TIGHT),
    "a_axis": (RUN + "G0 A90\nG1 A180 X5 F100\nG91\nG1 A10\nG90\n" + TAIL, TIGHT),
    "a_axis_inch": ("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nG0 A90\nG1 A180 X2 F10\nM30\n", TIGHT),
    "a_axis_first": (HDR + "G0 A90\nM30\n", TIGHT),
    "probe_g38": (RUN + "G38.2 Z-10 F100\n" + TAIL, TIGHT),
    "probe_g38_6": (RUN + "G38.6 Z-10 F100\n" + TAIL, TIGHT),
    "probe_incremental": (RUN + "G91 G38.2 Z-10 F100\n" + TAIL, TIGHT),
    "unknown_letter": (RUN + "G1 X5 B5 F100\n" + TAIL, TIGHT),
    "sub_words_ignored": (RUN + "G1 X5 H5 P5 Q5 L5 F100\n" + TAIL, TIGHT),
    "word_overflow_same_line": (RUN + "G1 X5 F100 G1\n" + TAIL, TIGHT),
    "g0_with_f": (RUN + "G0 X5 F9999\nG1 X6\n" + TAIL, TIGHT),
    "f_before_motion": (RUN + "F300\nG1 X6\n" + TAIL, TIGHT),
    "initial_motion_missing": (HDR + "G0 Z5\nX5\n", TIGHT),
    "words_without_motion_after_cycle": (HDR + "G0 Z5\nG0 X0 Y0\nS8000 M3\nG81 X1 Y1 Z-1 R1 F100\nG80\nX5\nM30\n", TIGHT),
    "modal_arc_words": (RUN + "G0 X10 Y0\nG1 Z-1 F100\nG3 X0 Y10 I-10 J0 F300\nX-10 Y0 I0 J-10\nG1 X-9\n" + TAIL, TIGHT),
    "g4_dwell": (RUN + "G4 P1\nG4 X1\nG4\n" + TAIL, TIGHT),
    "g40_g49": (RUN + "G40\nG49\nG43 H1\nG64 P0.01\n" + TAIL, TIGHT),
    "decimal_g_blocks": (RUN + "G91.1\nG92.1\nG54.1 P1\nG59.1\n" + TAIL, TIGHT),
}

SUBPROGRAMS = {
    "basic": ({"1.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "repeat": ({"1.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra=" L4")),
    "repeat_fractional": ({"1.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra=" L1.5")),
    "repeat_zero": ({"1.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra=" L0")),
    "repeat_101": ({"1.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra=" L101")),
    "no_m99": ({"1.nc": "G1 X5 F100\n"}, MAIN98.format(extra="")),
    "sub_m30": ({"1.nc": "G1 X5 F100\nM30\n"}, MAIN98.format(extra="")),
    "sub_stops": ({"1.nc": "G1 X5 F100\nG41\nM99\n"}, MAIN98.format(extra="")),
    "sub_error_labels": ({"1.nc": "G1 X5000 F9000\nM99\n"}, MAIN98.format(extra="")),
    "sub_arc": ({"1.nc": "G3 X0 Y10 I-10 J0 F300\nM99\n"}, RUN + "G0 X10 Y0\nM98 P1\n" + TAIL),
    "sub_sets_modal": ({"1.nc": "G91\nG1 X1 F100\nM99\n"}, MAIN98.format(extra="") + ""),
    "sub_g20": ({"1.nc": "G20\nG1 X1 F10\nM99\n"}, MAIN98.format(extra="")),
    "sub_percent": ({"1.nc": "%\nG1 X5 F100\nM99\n%\n"}, MAIN98.format(extra="")),
    "sub_content_after_m99": ({"1.nc": "G1 X5 F100\nM99\nG1 X6\n"}, MAIN98.format(extra="")),
    "sub_empty": ({"1.nc": ""}, MAIN98.format(extra="")),
    "sub_bom": ({"1.nc": b"\xef\xbb\xbfG1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "sub_crlf": ({"1.nc": b"G1 X5 F100\r\nM99\r\n"}, MAIN98.format(extra="")),
    "sub_separators": ({"1.nc": "G1 X5 F100\u2028M99\n"}, MAIN98.format(extra="")),
    "nested": ({"1.nc": "M98 P2\nM99\n", "2.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "self": ({"1.nc": "M98 P1\nM99\n"}, MAIN98.format(extra="")),
    "mutual": ({"1.nc": "M98 P2\nM99\n", "2.nc": "M98 P1\nM99\n"}, MAIN98.format(extra="")),
    "chain8": ({**{f"{i}.nc": f"M98 P{i + 1}\nM99\n" for i in range(1, 8)}, "8.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "chain9": ({**{f"{i}.nc": f"M98 P{i + 1}\nM99\n" for i in range(1, 9)}, "9.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "chain10": ({**{f"{i}.nc": f"M98 P{i + 1}\nM99\n" for i in range(1, 10)}, "10.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "fan_out": ({"1.nc": "M98 P2 L10\nM99\n", "2.nc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra=" L10")),
    "upper_ext": ({"1.NC": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "cnc_ext": ({"1.cnc": "G1 X5 F100\nM99\n"}, MAIN98.format(extra="")),
    "both_exts": ({"1.nc": "G1 X5 F100\nM99\n", "1.cnc": "G1 X9 F100\nM99\n"}, MAIN98.format(extra="")),
    "p_leading_zero": ({"1.nc": "G1 X5 F100\nM99\n"}, RUN + "M98 P0001\nM30\n"),
    "p_negative": ({"1.nc": "M99\n"}, RUN + "M98 P-1\nM30\n"),
    "p_fraction": ({"1.nc": "M99\n"}, RUN + "M98 P1.5\nM30\n"),
    "p_whole_float": ({"1.nc": "G1 X5 F100\nM99\n"}, RUN + "M98 P1.0\nM30\n"),
    "p_missing": ({"1.nc": "M99\n"}, RUN + "M98\nM30\n"),
    "m98_with_motion": ({"1.nc": "G1 X5 F100\nM99\n"}, RUN + "G1 X2 F100 M98 P1\nM30\n"),
    "m98_with_m3": ({"1.nc": "M99\n"}, RUN + "M3 M98 P1\nM30\n"),
    "m99_in_main": ({}, RUN + "M99\nG1 X1 F100\n" + TAIL),
    "m99_with_p": ({"1.nc": "M99 P2\n"}, MAIN98.format(extra="")),
    "sub_with_m98_no_dir": ({"1.nc": "M98 P2\nM99\n"}, MAIN98.format(extra="")),
    "sub_units_unset": ({"1.nc": "G0 X1\nM99\n"}, HDR.replace("G21 ", "") + "G0 Z5\nG0 X0 Y0\nM98 P1\nM30\n"),
    "sub_with_profile_findings": ({"1.nc": "G1 X500 Z-20 F9000\nM99\n"}, MAIN98.format(extra="")),
    "dir_named_1nc": ({"1.nc/x": "y"}, MAIN98.format(extra="")),
}


def examples():
    """(name, source) of the example programs and of the example jobs."""
    for path in sorted((ROOT / "examples").rglob("*")):
        if path.suffix.lower() in (".nc", ".ngc", ".cnc", ".tap", ".gcode") or path.name.endswith(".nc.draft.txt"):
            yield str(path.relative_to(ROOT)), path.read_text(encoding="utf-8-sig", errors="replace")
    for path in sorted((ROOT / "examples").glob("*.json")):
        data = json.loads(path.read_text())
        if any(k in data for k in ("operations", "shape", "rectangle")):
            yield "draft:" + path.name, program_from(data if "stock" in data else example(path.stem))


def made_up():
    """The programs to record: name -> (source, profile, files beside it)."""
    tracked = set(subprocess.run(["git", "ls-files", "examples"], cwd=ROOT, check=True, capture_output=True, text=True).stdout.splitlines())
    out = {}
    for name, source in examples():
        if (name if "/" in name else "examples/" + name.removeprefix("draft:")) in tracked and len(source) < 200_000:
            out.update({f"{name} · {cfg}": (source, cfg, {}) for cfg in ("tight", "machine", "empty")})
    for name, (source, cfg) in HAND.items():
        if cfg == TIGHT:
            out.update({f"hand · {name} · {p}": (source, p, {}) for p in ("tight", "machine", "empty")})
        else:
            out[f"hand · {name}"] = (source, cfg, {})
    for name, (files, source) in SUBPROGRAMS.items():
        files = {k: v if isinstance(v, str) else v.decode() for k, v in files.items()}
        out.update({f"m98 · {name} · {p}": (source, p, files) for p in ("tight", "empty")})
    for name in ("main.nc", "Part A (1).nc", "a b.NC", "å.nc", "x"):
        out[f"file name · {name}"] = (RUN + "G1 X900 F900\n" + TAIL, "tight", {"": name})
    for seed in range(1_000_003, 1_000_303):
        source, cfg = make_case(seed)
        out[f"strange · {seed}"] = (source, cfg, {})
    return out


def answer(source, cfg, files):
    if not files:
        report, error = review_file(source, cfg)
    else:
        with tempfile.TemporaryDirectory(prefix="rr-") as folder:
            main = Path(folder) / files.get("", "main.nc")
            for name, text in files.items():
                if name:
                    (Path(folder) / name).parent.mkdir(exist_ok=True)
                    (Path(folder) / name).write_bytes(text.encode())
            main.write_text(source)
            report, error = review_file(source, cfg, main)
    return report, short({"error": error} if error else report)


class Recorded(unittest.TestCase):
    def test_the_answers_as_recorded(self):
        if RECORD:
            cfgs = profiles()
            rows = {name: {"source": source, "cfg": cfg, "files": files, "answer": answer(source, cfgs[cfg] if isinstance(cfg, str) else cfg, files)[1]}
                    for name, (source, cfg, files) in made_up().items()}
            text = json.dumps({"profiles": cfgs, "programs": rows}, ensure_ascii=False, separators=(",", ":"))
            GOLDEN.write_bytes(gzip.compress(text.encode("utf-8", "surrogatepass"), mtime=0))
        golden = json.loads(gzip.decompress(GOLDEN.read_bytes()))
        self.assertGreater(len(golden["programs"]), 700)
        for name, row in golden["programs"].items():
            with self.subTest(name):
                cfg = golden["profiles"][row["cfg"]] if isinstance(row["cfg"], str) else row["cfg"]
                report, now = answer(row["source"], cfg, row["files"])
                if report:
                    self.assertEqual(invariants(report), [])
                found = differences(row["answer"], now)
                self.assertFalse(found, "\n".join(f"{at}\n  recorded {str(a)[:300]}\n  now      {str(b)[:300]}" for at, a, b in found[:6]))

    def test_the_recordings_have_findings_of_every_kind(self):
        """Else they prove nothing about that check."""
        text = "\n".join(e for row in json.loads(gzip.decompress(GOLDEN.read_bytes()))["programs"].values()
                         for e in row["answer"].get("errors") or [] if isinstance(e, str))
        for finding in ("outside tool-center bounds", "rapid below clearance", "max_feed_mm_min exceeded", "max_plunge_mm_min exceeded",
                        "RPM outside setup", "too deep", "feed requires"):
            self.assertIn(finding, text)

    def test_more_strange_programs_and_the_private_ones(self):
        """Not recorded: what holds for every report must hold for these too."""
        until = time.monotonic() + 8
        for seed in range(2_000_003, 2_004_003):
            source, cfg = make_case(seed)
            report, error = review_file(source, profiles()[cfg])
            self.assertEqual(invariants(report) if report else [], [], f"seed {seed}")
            self.assertTrue(report or error)
            if time.monotonic() > until:
                break
        for number, path in enumerate(sorted((ROOT / "private/masso-20261220").glob("*.nc"))):
            source = path.read_text(encoding="utf-8-sig", errors="replace")
            if len(source) < 1_000_000 or SLOW:
                for cfg in profiles().values():
                    report, _ = review_file(source, cfg, path)
                    self.assertEqual(invariants(report), [], f"private#{number}")
                    self.assertEqual(report["status"], "BLOCKED")


class Links(unittest.TestCase):
    """A subprogram is read only as an ordinary file beside the program."""

    def test_a_subprogram_behind_a_link(self):
        with tempfile.TemporaryDirectory(prefix="rr-link-") as other:
            real = Path(other) / "real.nc"
            real.write_text("G1 X5 F100\nM99\n")
            for name, target in {"link_to_file": str(real), "link_dangling": other + "/nope.nc", "link_to_dir": other, "link_loop": "1.nc",
                                 "link_relative": f"../{Path(other).name}/real.nc", "link_to_dev_zero": "/dev/zero"}.items():
                with self.subTest(name):
                    r = Runner()(MAIN98.format(extra=""), symlinks={"1.nc": target})
                    self.assertEqual(r["status"], "BLOCKED")
                    self.assertTrue(r["trace"]["stopped"])
                    self.assertFalse([m for m in feed_moves(r) if m["end"].get("X") == 5])

    def test_the_program_itself_behind_a_link(self):
        with tempfile.TemporaryDirectory(prefix="rr-link-") as folder:
            real = Path(folder) / "real"
            real.mkdir()
            (real / "1.nc").write_text("G1 X5 F100\nM99\n")
            source = MAIN98.format(extra="")
            (real / "main.nc").write_text(source)
            (Path(folder) / "linkdir").symlink_to(real)
            (Path(folder) / "mainlink.nc").symlink_to(real / "main.nc")
            for path in (real / "main.nc", Path(folder) / "linkdir/main.nc", Path(folder) / "mainlink.nc"):
                with self.subTest(path.name):
                    report, error = review_file(source, TIGHT, path)
                    self.assertIsNone(error)
                    self.assertTrue(report["trace"]["complete"])
                    self.assertEqual(feed_moves(report)[-1]["end"]["X"], 5)

    def test_a_program_that_is_not_on_disk(self):
        report, error = review_file(RUN + "G1 X900 F900\n" + TAIL, TIGHT, "/tmp/no-such-folder/ghost.nc")
        self.assertIsNone(error)
        self.assertTrue(finds(report, "X outside tool-center bounds"))


class Requests(unittest.TestCase):
    def test_request_edges(self):
        ask = lambda **more: call("review", {"cfg": TIGHT, "source_path": None, "index": INDEX, **more})
        for cfg in ({}, None):  # a null cfg behaves like {}
            self.assertEqual(ask(source=RUN + TAIL, cfg=cfg)["status"], "BLOCKED")
        for wrong in ({"source": 5}, {}):  # an error, never a silent pass
            with self.assertRaises(ValueError):
                ask(**wrong)
        # without an index the codes are still all reported, never accepted quietly
        self.assertTrue(ask(source=RUN + "G73 X1\n" + TAIL, index={})["trace"]["stopped"])
        codes = ask(source=RUN + "G73 X1\n" + TAIL)["insight"]["codes"]
        self.assertTrue(any(c["code"] == "G73" and c["class"] == "documented but locally unmodeled" for c in codes))


# ------------------------------------------------------------------ the rules of rust/DIFFERENCES.md
PROOFS = {}


def proof(diff_id):
    """Register callable(test_case, run) proving the value from geometry or cited evidence, never from the program."""

    def wrap(fn):
        PROOFS[diff_id] = fn
        return fn

    return wrap


def _arc_end(radius, degrees):
    a = math.radians(degrees)
    return radius * math.cos(a), radius * math.sin(a)


@proof("D-001")
def _(t, run):
    # Center (0,0), r=10, start (10,0), CCW to k*5 degrees: a polyline of 5 degree chords has exactly k points.
    for k in range(1, 36):
        ex, ey = _arc_end(10, 5 * k)
        i = -10.0
        src = RUN + f"G0 X10 Y0\nG1 Z-1 F100\nG3 X{ex:.10f} Y{ey:.10f} I{i:.10f} J0 F300\n" + TAIL
        r = run(src, {})
        move = [m for m in r["moves"] if m.get("arc")][0]
        path = move["path"]
        t.assertEqual(len(path), k, k)
        t.assertAlmostEqual(move["arc"]["sweep_deg"], 5 * k, delta=1e-8)
        prev = 0.0
        for p in path:
            t.assertAlmostEqual(math.hypot(p["X"], p["Y"]), 10, delta=1e-9)
            ang = math.degrees(math.atan2(p["Y"], p["X"])) % 360
            t.assertAlmostEqual((ang - prev) % 360, 5, delta=1e-7)
            prev = ang
        t.assertAlmostEqual(path[-1]["X"], ex, delta=1e-9)
        t.assertAlmostEqual(path[-1]["Y"], ey, delta=1e-9)
        t.assertFalse(r["trace"]["stopped"], k)


@proof("D-002")
def _(t, run):
    # F100 read under G21 is 100 mm/min; F100 read under G20 is 100 x 25.4 = 2540 mm/min.
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X0 Y0\nG1 F100 X1\nG20\nG1 F100 X0.1\nM30\n", {})
    t.assertEqual(r["insight"]["feeds_native"], [100.0])
    t.assertEqual(r["insight"]["feeds_mm_min"], [100.0, 2540.0])
    cuts = feed_moves(r)
    t.assertAlmostEqual(cuts[0]["feed"], 100.0, delta=1e-9)
    t.assertAlmostEqual(cuts[1]["feed"], 2540.0, delta=1e-9)


@proof("D-003")
def _(t, run):
    # The insight pose is kept in mm: physical start (25.4,0) mm set under G21, arc read under G20 with I-1 in,
    # end (0, 1 in): extents X 0..25.4 and Y 0..25.4 mm (center (0,0), r 25.4 mm).
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X25.4 Y0\nG20\nG3 X0 Y1 I-1 J0 F10\nM30\n", {})
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][0], 0, delta=1e-9)
    t.assertAlmostEqual(ex["X"][1], 25.4, delta=1e-9)
    t.assertAlmostEqual(ex["Y"][0], 0, delta=1e-9)
    t.assertAlmostEqual(ex["Y"][1], 25.4, delta=1e-9)
    # inch pose, mm arc: start (1 in, 0) = (25.4, 0) mm, center offset I-25.4 mm, end (0, 25.4) mm
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y0\nG21\nG3 X0 Y25.4 I-25.4 J0 F100\nM30\n", {})
    ex = r["insight"]["extents_mm"]
    t.assertAlmostEqual(ex["X"][1], 25.4, delta=1e-9)
    t.assertAlmostEqual(ex["Y"][1], 25.4, delta=1e-9)


@proof("D-004")
def _(t, run):
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nS10000 M3\nG21\nG91\nG1 X10 F100\nG90\nG0 Z5\nM5\nM30\n", {})
    t.assertAlmostEqual(feed_moves(r)[-1]["end"]["X"], 35.4, delta=1e-9)  # 1 in + 10 mm
    t.assertTrue(finds(r, r"G21 changes units after motion; known pose converted to mm"))
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS10000 M3\nG20\nG91\nG1 X1 F10\nG90\nG0 Z5\nM5\nM30\n", {})
    t.assertAlmostEqual(feed_moves(r)[-1]["end"]["X"], 35.4, delta=1e-9)
    t.assertTrue(finds(r, r"G20 changes units after motion; known pose converted to inch"))
    r = run("G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nG21\nM30\n", {})
    t.assertAlmostEqual(r["trace"]["last_position_mm"]["X"], 25.4, delta=1e-9)
    r = run("G21 G90\nG20\nG0 X1\nM30\n", {})  # no pose yet: nothing to convert, nothing to say
    t.assertFalse(finds(r, r"changes units after motion"))


@proof("D-005")
def _(t, run):
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X10 Y0\nG91\nG1 X5 F100\nG1 X5\nG90\nM30\n", {})
    ex = r["insight"]["extents_mm"]["X"]
    t.assertEqual([round(v, 9) for v in ex], [10, 20])
    r = run("G21 G91\nG1 X5 F100\nM30\n", {})
    t.assertTrue(any("G91 incremental move from unknown position; left out of extents" in e for e in r["insight"]["unparsed"] + r["errors"]))
    t.assertIsNone(r["insight"]["extents_mm"]["X"])


@proof("D-006")
def _(t, run):
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nG53 G0 Z-100\nM30\n", {})
    t.assertEqual([round(v, 9) for v in r["insight"]["extents_mm"]["Z"]], [5, 5])
    t.assertTrue(any("G53 machine coordinates are not program coordinates; left out of extents" in e for e in r["insight"]["unparsed"] + r["errors"]))


@proof("D-007")
def _(t, run):
    # One block, one finding, however many arc samples or cycle passes exceed the limit.
    r = run(RUN + "G0 X90 Y100\nG1 Z-1 F100\nG3 X10 Y100 I-40 J0 F300\n" + TAIL)
    arc_line = next(m["line"] for m in r["moves"] if m.get("arc"))
    t.assertEqual(len(finds(r, rf"^L{arc_line} Y outside tool-center bounds")), 1)
    r = run(RUN + "G98 G83 X10 Y10 Z-2 R2 Q0.5 F100\nG80\n" + TAIL)
    t.assertEqual(len(finds(r, r"rapid below clearance")), 1)
    # A block that runs again reports again: two repeats of a subprogram line with a violation.
    r = run(MAIN98.format(extra=" L2"), files={"1.nc": "G1 X500 F100\nM99\n"})
    t.assertEqual(len(finds(r, r"^1\.nc L1 X outside tool-center bounds")), 2)


@proof("D-008")
def _(t, run):
    # Hole depth is R - Z = 10 mm in any frame. G92 Z0 at Z5 shifts the frame; bottom minus R plane stays -10.
    r = run(RUN + "G0 Z5\nG92 Z0\nG98 G81 X10 Y10 Z-8 R2 F100\nG80\n" + TAIL)
    cyc = [m for m in r["moves"] if m["end"].get("X") == 10 and m["end"].get("Y") == 10]
    rapids = [m["end"]["Z"] for m in cyc if m["rapid"]]
    bottom = [m["end"]["Z"] for m in cyc if not m["rapid"]]
    t.assertEqual(len(bottom), 1)
    t.assertAlmostEqual(rapids[1] - bottom[0], 10, delta=1e-9)


@proof("D-010")
def _(t, run):
    # G92 X0 at X10 makes X0 the point where the tool stands. X5 is then 5 mm further: 15 in the G54 frame.
    r = run(RUN + "G0 X10 Y10\nG92 X0 Y0\nG1 X5 Y5 F300\nG92 X1\nG1 X2 F300\n" + TAIL, {})
    cuts = feed_moves(r)
    t.assertAlmostEqual(cuts[0]["end"]["X"], 15, delta=1e-9)
    t.assertAlmostEqual(cuts[0]["end"]["Y"], 15, delta=1e-9)
    # a second G92 replaces the offset: the tool stands at X15 and calls it X1, so X2 is 16
    t.assertAlmostEqual(cuts[1]["end"]["X"], 16, delta=1e-9)
    # limits apply in the G54 frame: X5 after G92 X0 at X118 is X123, outside 120
    r = run(RUN + "G0 X118 Y10\nG92 X0\nG1 X5 F300\n" + TAIL)
    t.assertTrue(finds(r, r"X outside tool-center bounds"))
    # no pose, no invented offset
    r = run(HDR + "G92 X0\nG1 X5 F100\nM30\n", {})
    t.assertTrue(r["errors"])


@proof("D-009")
def _(t, run):
    # Quarter circle from (120,0) CCW about (cx,0): its largest X is exactly cx + r = 120, the inclusive limit.
    # No rounding noise from sampling may report a violation, and a real overshoot (120.001) must still be found.
    for cx in (90.1, 91.3, 95.7, 99.9, 100.0, 103.3):
        r_ = round(120 - cx, 10)
        src = RUN + f"G0 X120 Y0\nG1 Z-1 F100\nG3 X{cx:.10f} Y{r_:.10f} I{-r_:.10f} J0 F300\n" + TAIL
        rep = run(src)
        t.assertFalse(finds(rep, r"X outside tool-center bounds"), cx)
    # A real overshoot only at the extremum: r = 20.001 about (100,0), CW from 30 to -60 degrees passes angle 0 at X=120.001.
    r_ = 20.001
    sx, sy = 100 + r_ * math.cos(math.radians(30)), r_ * math.sin(math.radians(30))
    ex, ey = 100 + r_ * math.cos(math.radians(-60)), r_ * math.sin(math.radians(-60))
    rep = run(RUN + f"G0 X{sx:.10f} Y{sy:.10f}\nG1 Z-1 F100\nG2 X{ex:.10f} Y{ey:.10f} I{100 - sx:.10f} J{-sy:.10f} F300\n" + TAIL)
    t.assertTrue(finds(rep, r"X outside tool-center bounds"))


def _use(name):
    def proof_fn(t, run):
        CF[name](t, run)

    return proof_fn


@proof("D-023")
def _(t, run):
    # The drilled hole after an arc: R2 is a retract height. The arc itself spans X 0 to 10 and nothing else is one.
    r = run("G21 G90 G17 G54\nG0 Z5\nG0 X0 Y0\nG2 X10 Y10 I10 J0 F100\nG98 G81 X50 Y5 Z-3 R2 F90\nG80\nM30\n", {})
    t.assertFalse([e for e in r["insight"]["unparsed"] if "arc" in e])
    t.assertEqual([round(v, 9) for v in r["insight"]["extents_mm"]["X"]], [0, 50])


PROOFS["D-011"] = _use("profile_text_where_number_expected")
PROOFS["D-012"] = _use("arc_fields_in_mm")
PROOFS["D-013"] = lambda t, run: (CF["arc_g18_direction_follows_zx_order"](t, run), CF["arc_g18_repo_lead_arc_is_a_quarter"](t, run))
PROOFS["D-014"] = _use("cycle_needs_feed_and_spindle")
PROOFS["D-015"] = _use("comment_with_semicolon_inside_parentheses")
PROOFS["D-016"] = _use("non_ascii_lookalikes_do_not_become_words")
PROOFS["D-017"] = _use("cycle_g91_z_or_r_stops")
PROOFS["D-019"] = _use("g92_end_of_program_and_cancel")
PROOFS["D-020"] = _use("nested_parentheses_reported_not_stopping")
PROOFS["D-021"] = _use("arc_inch_radius_difference_note")
PROOFS["D-022"] = _use("profile_text_where_number_expected")


class Rules(unittest.TestCase):
    def test_every_rule_has_a_proof(self):
        documented = {}
        for line in (ROOT / "rust/DIFFERENCES.md").read_text().split("\n## ")[0:]:
            if re.match(r".*(same as python|python behaviou?r)", line.split("\n")[0], re.I):
                continue
            for found in re.finditer(r"^\s*(?:#{1,6}\s+|\|\s*|[-*]\s+)?(?:\*\*)?`?(D-\d{1,4})\b(.*)$", line, re.M):
                documented.setdefault(found[1], found[2])
        self.assertEqual(sorted(set(PROOFS) ^ {k for k, v in documented.items() if "withdrawn" not in v.lower()}), [])

    def test_proofs_hold(self):
        for rule, fn in PROOFS.items():
            with self.subTest(rule):
                fn(self, Runner())


class BinaryHealth(unittest.TestCase):
    def test_binary_is_static(self):
        for path in (binary(), CORE):
            self.assertEqual(Path(path).read_bytes()[:4], b"\x7fELF")
            ldd = subprocess.run(["ldd", str(path)], capture_output=True, text=True)
            self.assertRegex(ldd.stdout + ldd.stderr, "not a dynamic executable|statically linked")

    def test_failure_protocol(self):
        def ask(command, text):
            done = subprocess.run([CORE, command], input=text, capture_output=True, text=True, timeout=30)
            return done.returncode, json.loads(done.stdout)

        for command, text in (("review", "{not json"), ("nonsense", "{}")):
            code, said = ask(command, text)
            self.assertEqual(code, 1)
            self.assertIn("error", said)
        code, said = ask("review", json.dumps({"source": "G21\n", "cfg": {}, "source_path": None, "index": INDEX}))
        self.assertEqual(code, 0)
        self.assertNotIn("error", said)

    def test_deterministic_output(self):
        source, name = make_case(77)
        first = review_file(source, profiles()[name])
        for _ in range(3):
            self.assertEqual(review_file(source, profiles()[name]), first)


if __name__ == "__main__":
    unittest.main()
