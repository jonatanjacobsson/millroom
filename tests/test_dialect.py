import json
import unittest
from pathlib import Path

from tests.core import ROOT, insight, review


OPEN = ROOT / "examples" / "open-gcode"


def cfg():
    return {
        "setup_source": "synthetic dialect fixture",
        "installed_tool": "Demo 6 mm flat end mill",
        "firmware": "5-Axis v5.09",
        "g54_tool_center_bounds_mm": {
            "X": [-400, 400],
            "Y": [-400, 400],
            "Z": [-50, 50],
        },
        "clearance_z_mm": 1,
        "lowest_tip_z_mm": -40,
        "max_feed_mm_min": 4000,
        "max_plunge_mm_min": 2000,
        "rpm_range": [1000, 24000],
    }


class Dialect(unittest.TestCase):
    def test_n_words_and_parentheses_do_not_stop_trace(self):
        src = "N10 G21 G90 G17 G54\nN20 G0 Z5\nN30 G0 X10 Y10\nN40 S8000 M3\nN50 G1 Z-1 F90\nN60 G1 X20 F300\nN70 G0 Z5\nN80 M5\nN90 M30\n"
        report = review(src, cfg())
        self.assertGreaterEqual(len(report["moves"]), 4)
        self.assertTrue(report["trace"]["complete"])
        self.assertFalse(any("unsupported N" in e for e in report["errors"]))

    def test_semicolon_msg_s0_and_percent(self):
        src = "%\nG21 G90 G17 G54\nG0 Z5 ; clearance\nG0 X1 Y1\nS0\nMSG hello\nM5\nM30\n"
        report = review(src, cfg())
        self.assertTrue(report["trace"]["complete"])
        self.assertFalse(any("unparsed" in e for e in report["errors"]))
        info = insight(src)
        self.assertTrue(any("semicolon" in u for u in info["unparsed"]))

    def test_g20_converts_feeds_and_extents(self):
        src = "G20 G90 G17 G54\nG0 Z0.2\nG0 X1 Y1\nS8000 M3\nG1 Z-0.1 F60\nG1 X2 F120\nG0 Z0.2\nM5\nM30\n"
        info = insight(src)
        self.assertEqual(info["units"], "inch")
        self.assertEqual(info["feeds_native"], [60.0, 120.0])
        self.assertEqual(info["feeds_mm_min"], [1524.0, 3048.0])
        self.assertAlmostEqual(info["extents_mm"]["X"][1], 50.8)
        report = review(src, cfg())
        self.assertTrue(report["moves"])
        self.assertAlmostEqual(report["moves"][-1]["end"]["X"], 50.8)

    def test_m06_classified_handled(self):
        info = insight("T1 M06\n")
        codes = {c["code"]: c["class"] for c in info["codes"]}
        self.assertEqual(codes["M06"], "locally handled")
        report = review(
            "G21 G90 G17 G54\nT1 M6\nG0 Z5\nG0 X1 Y1\nS8000 M3\nG1 Z-1 F90\nG0 Z5\nM5\nM30\n",
            cfg(),
        )
        self.assertTrue(any("M06" in e for e in report["errors"]))
        self.assertTrue(report["moves"])

    def test_r_word_quarter_and_reject_long_sweep(self):
        quarter = (
            "G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS8000 M3\nG1 Z-1 F90\n"
            "G1 X15 Y10 F300\nG2 X10 Y5 R5 F300\nG0 Z5\nM5\nM30\n"
        )
        ok = review(quarter, cfg())
        self.assertTrue(any(m.get("arc") for m in ok["moves"]))
        self.assertFalse(ok["trace"]["stopped"])
        long_r = review(
            "G21 G90 G17 G54\nG0 Z5\nG0 X10 Y10\nS8000 M3\nG1 Z-1 F90\nG02 X20 Y10 R5 F300\nM5\nM30\n",
            cfg(),
        )
        self.assertTrue(any("R-word" in e for e in long_r["errors"]))

    def test_g18_lead_arc(self):
        src = (
            "G21 G90 G17 G54\nG0 Z15.24\nG0 X-160.02 Y62.941\nG0 Z5.08\nS5000 M3\n"
            "G18 G2 X-154.94 Z0 I5.08 K0 F1000\nG17\nG0 Z15.24\nM5\nM30\n"
        )
        report = review(src, cfg())
        arc = next(m for m in report["moves"] if m.get("arc"))
        self.assertEqual(arc["arc"]["plane"], "G18")
        self.assertFalse(report["trace"]["stopped"])

    def test_g81_cycle_from_masso_snippet_shape(self):
        src = "G21 G90 G17 G54\nG0 Z5\nS8000 M3\nG99 G81 X10 Y10 Z-8 R2 F100\nX20\nG80\nG0 Z5\nM5\nM30\n"
        report = review(src, cfg())
        zs = [m["end"].get("Z") for m in report["moves"] if "Z" in m["end"]]
        self.assertIn(-8, zs)
        self.assertFalse(report["trace"]["stopped"])

    def test_subprogram_followed_when_sibling_exists(self):
        main = OPEN / "onefinity-spoilboard-dog" / "main.nc"
        report = review(main.read_text(), {}, source_path=main)
        self.assertTrue(any(m.get("file") == "2.nc" for m in report["moves"]))
        self.assertFalse(any("sibling file missing" in e for e in report["errors"]))
        self.assertFalse(any("M98 subprogram not followed" in e for e in report["errors"]))

    def test_subprogram_stops_without_directory(self):
        src = "G21 G90\nM98 P1\nM30\n"
        report = review(src, {})
        self.assertTrue(any("M98" in e for e in report["errors"]))

    def test_rotary_a_recorded(self):
        src = "G21 G90 G17 G54\nG0 Z5\nG0 X1 Y1\nG0 A90\nG0 Z5\nM30\n"
        report = review(src, cfg())
        self.assertTrue(any(m["end"].get("A") == 90 for m in report["moves"]))

    def test_probe_stops_after_recording_search(self):
        src = "G21 G90 G17 G54\nG0 Z5\nG38.2 Z-10 F100\nG0 Z5\nM30\n"
        report = review(src, cfg())
        self.assertTrue(report["trace"]["stopped"])
        self.assertTrue(any("G38.2" in e for e in report["errors"]))

    def test_g41_stops_instead_of_ignoring_compensation(self):
        src = "G21 G90 G17 G54\nG0 Z5\nG0 X0 Y0\nS8000 M3\nG1 Z-1 F90\nG41\nG1 X10 F300\nM5\nM30\n"
        report = review(src, cfg())
        self.assertTrue(report["trace"]["stopped"])
        self.assertTrue(any("G41" in e for e in report["errors"]))

    def test_linuxcnc_macros_still_stop(self):
        src = (OPEN / "linuxcnc-dialect-control" / "3D_Chips.ngc").read_text()
        report = review(src, {})
        self.assertTrue(report["trace"]["stopped"] or any("unparsed" in e for e in report["errors"]))
        self.assertEqual(report["status"], "BLOCKED")

    def test_elite_masso_file_traces(self):
        path = OPEN / "onefinity-elite-test" / "Masso_Onefinity_Elite_Gen1_MassoTest_File.nc"
        report = review(path.read_text(), json.loads((ROOT / "machine.json").read_text()), source_path=path)
        self.assertGreater(len(report["moves"]), 100)
        self.assertTrue(report["trace"]["complete"])
        self.assertEqual(report["insight"]["units"], "inch")
        self.assertEqual(report["status"], "BLOCKED")

    def test_spindle_macros_trace_without_xyz(self):
        path = OPEN / "masso-gcode" / "CNCDepot18KBreakin.nc"
        report = review(path.read_text(), {}, source_path=path)
        self.assertTrue(report["trace"]["complete"])
        self.assertFalse(report["trace"]["stopped"])
        self.assertEqual(report["status"], "BLOCKED")
