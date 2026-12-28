import json
import unittest

from tests.core import ROOT, analyze, example, insight, job_hook, program_from, read, review


HEADER = "G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS8000 M3\nG1 Z-1 F90\n"


def cfg():
    return {
        "setup_source": "synthetic mill-review arc fixture",
        "installed_tool": "Demo 6 mm flat end mill",
        "firmware": "5-Axis v5.09",
        "g54_tool_center_bounds_mm": {
            "X": [-5, 80],
            "Y": [-5, 80],
            "Z": [-5, 10],
        },
        "clearance_z_mm": 4,
        "lowest_tip_z_mm": -4,
        "max_feed_mm_min": 800,
        "max_plunge_mm_min": 200,
        "rpm_range": [1000, 12000],
    }


class MillReview(unittest.TestCase):
    def test_insight_unknown_rapid_and_unsupported(self):
        src = "G21 G90\nT1 M6\nG0 X1 Y2 Z3\nG02 X4 Y5 I1 J0 F200\nG94\n"
        info = insight(src)
        self.assertIsNone(info["rapid_rate"])
        self.assertIn("unknown", info["rapid_note"].lower())
        self.assertEqual(info["tools"], [1.0])
        self.assertEqual(info["feeds_mm_min"], [200.0])
        self.assertEqual(info["extents_mm"]["X"], [1.0, 4.0])
        self.assertFalse(any(c["code"] in {"M03", "M05", "M30", "M06", "G94"} for c in info["unsupported"]))
        handled = {c["code"] for c in info["codes"] if c["class"] == "locally handled"}
        self.assertIn("G94", handled)
        self.assertIn("M06", handled)

    def test_g2_full_circle_ij(self):
        src = HEADER + "G1 X20 Y10 F300\nG02 X20 Y10 I-5 J0 F300\nG0 Z5\nM5\nM30\n"
        report = review(src, cfg())
        arc = next(m for m in report["moves"] if m.get("arc"))
        self.assertTrue(arc["arc"]["clockwise"])
        xs = [p["X"] for p in arc["path"]]
        ys = [p["Y"] for p in arc["path"]]
        self.assertLess(min(xs), 10.1)
        self.assertGreater(max(xs), 19.9)
        self.assertLess(min(ys), 5.1)
        self.assertGreater(max(ys), 14.9)
        self.assertEqual(arc["end"]["X"], 20)
        self.assertNotIn("trace stops", " ".join(report["errors"]))

    def test_g3_quarter_opposite_g2(self):
        cw = review(
            HEADER + "G1 X20 Y10 F300\nG02 X15 Y15 I-5 J0 F300\nG0 Z5\nM5\nM30\n",
            cfg(),
        )
        ccw = review(
            HEADER + "G1 X20 Y10 F300\nG03 X15 Y15 I-5 J0 F300\nG0 Z5\nM5\nM30\n",
            cfg(),
        )
        cw_ys = [p["Y"] for p in next(m for m in cw["moves"] if m.get("arc"))["path"]]
        ccw_ys = [p["Y"] for p in next(m for m in ccw["moves"] if m.get("arc"))["path"]]
        self.assertLess(min(cw_ys), 10)
        self.assertGreater(max(ccw_ys), 10)

    def test_rejects_r_and_unequal_radius(self):
        r = review(HEADER + "G02 X20 Y10 R5 F300\nM5\nM30\n", cfg())
        self.assertTrue(any("R-word" in e for e in r["errors"]))
        bad = review(
            HEADER + "G1 X20 Y10 F300\nG02 X30 Y10 I-5 J0 F300\nM5\nM30\n",
            cfg(),
        )
        self.assertTrue(any("unequal endpoint radii" in e for e in bad["errors"]))

    def test_helix_and_interior_bound(self):
        helix = review(
            HEADER + "G1 X20 Y10 F300\nG03 X20 Y10 I-5 J0 Z-2 F80\nG0 Z5\nM5\nM30\n",
            cfg(),
        )
        arc = next(m for m in helix["moves"] if m.get("arc"))
        self.assertEqual(arc["path"][-1]["Z"], -2)
        tight = cfg()
        tight["g54_tool_center_bounds_mm"]["X"] = [14, 21]
        boxed = review(
            HEADER + "G1 X20 Y10 F300\nG02 X20 Y10 I-5 J0 F300\nG0 Z5\nM5\nM30\n",
            tight,
        )
        self.assertTrue(any("outside tool-center bounds" in e for e in boxed["errors"]))

    def test_rectangle_draft_still_linear(self):
        src = program_from(json.loads((ROOT / "examples/setup.json").read_text()) | {"vacuum": False})
        report = review(src, {})
        self.assertFalse(any(m.get("arc") for m in report["moves"]))
        self.assertTrue(report["insight"]["feeds_mm_min"])
        self.assertFalse(
            any(c["code"] in {"M03", "M05", "M30"} for c in report["insight"]["unsupported"])
        )

    def test_pocket_and_circle_drafts_review(self):
        pocket = example("pocket")
        circle = example("circle")
        pocket_src = program_from(pocket | {"vacuum": False})
        circle_src = program_from(circle | {"vacuum": False})
        pocket_report = review(pocket_src, {})
        circle_report = review(circle_src, {})
        self.assertFalse(any(m.get("arc") for m in pocket_report["moves"]))
        self.assertTrue(any(m.get("arc") for m in circle_report["moves"]))
        self.assertNotIn("trace stops", " ".join(pocket_report["errors"]))
        self.assertNotIn("trace stops", " ".join(circle_report["errors"]))
        job = json.loads((ROOT / "examples/setup.json").read_text())
        job.pop("rectangle")
        job["shape"] = pocket["shape"]
        analyzed = analyze(job, cfg())
        self.assertEqual(analyzed["source"], program_from(pocket))
        self.assertIn(analyzed["report"]["status"], {"BLOCKED", "MANUAL REVIEW"})

    def test_dust_collector_runs_from_spindle_start_to_the_end(self):
        for name in ("setup", "pocket", "circle"):
            data = example(name) if name in ("pocket", "circle") else read("examples/setup.json")
            lines = program_from(data).split("\n")
            self.assertEqual((lines.count("M8"), lines.count("M9")), (1, 1), name)
            start = next(i for i, t in enumerate(lines) if t.endswith(" M3"))
            self.assertEqual(lines[start - 1], "M8", name)
            self.assertEqual(lines[-4:], ["M9", "M5", "M30", ""], name)
            off = program_from(data | {"vacuum": False}).split("\n")
            self.assertEqual([t for t in lines if t not in ("M8", "M9")], off, name)
            old, new = (review("\n".join(x), {})["errors"] for x in (off, lines))
            self.assertEqual(len(old), len(new), name)
        with self.assertRaisesRegex(ValueError, "vacuum"):
            program_from(data | {"vacuum": "yes"})

    def test_program_saved_before_the_dust_collector_still_matches(self):
        job = json.loads((ROOT / "examples/setup.json").read_text())
        old = program_from(job | {"vacuum": False})
        found = lambda nc: " ".join(job_hook(nc, job, cfg())[0]["job_check"]["errors"])
        self.assertNotIn("NC differs", found(old))
        self.assertIn("NC differs", found(old.replace("G0 Z", "G0 Z1", 1)))

    def test_nested_sheet_toolbox_draft_reviews(self):
        job = json.loads((ROOT / "examples/toolbox.json").read_text())
        parts = job["shape"]["parts"]
        self.assertEqual(len(parts), 6)
        self.assertTrue(any(p["profile"] == "gable" for p in parts))
        src = program_from(job)
        self.assertIn("G81", src)
        self.assertIn("G3", src)
        report = review(src, {})
        self.assertFalse(report["trace"]["stopped"])
        self.assertTrue(any(m.get("arc") for m in report["moves"]))
        self.assertNotIn("trace stops", " ".join(report["errors"]))
        self.assertIn(analyze(job, {})["report"]["status"], {"BLOCKED", "MANUAL REVIEW"})

    def test_insight_expands_full_circle(self):
        src = HEADER + "G1 X20 Y10 F300\nG02 X20 Y10 I-5 J0 F300\nG0 Z5\nM5\nM30\n"
        info = insight(src)
        self.assertLessEqual(info["extents_mm"]["X"][0], 10.01)
        self.assertGreaterEqual(info["extents_mm"]["X"][1], 19.99)
        self.assertLessEqual(info["extents_mm"]["Y"][0], 5.01)
        self.assertGreaterEqual(info["extents_mm"]["Y"][1], 14.99)

    def test_analyze_collision_uses_arc_samples(self):
        job = json.loads((ROOT / "examples/setup.json").read_text())
        job.pop("rectangle")
        job["source"] = (
            HEADER + "G1 X20 Y10 F300\nG02 X20 Y10 I-5 J0 F300\nG0 Z5\nM5\nM30\n"
        )
        job["fixtures"] = [[14.2, 4.2, -2, 15.8, 5.8, 1]]
        job["stock"] = [0, 0, -12, 80, 55, 0]
        text = "\n".join(analyze(job, cfg())["report"]["errors"])
        self.assertIn("fixture", text)
