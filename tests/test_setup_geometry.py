"""The router and the Z plate from web/setup-geometry.json against fixtures and the travel of Z.

That a move is judged along its whole length, not only at its ends, is also a unit test in rust/crates/server/src/workshop.rs.
"""
import unittest

from tests.core import analyze, read

CFG = read("machine.json")


def findings(moves, fixtures=(), stock=(0, 0, -20, 100, 50, 0), **extra):
    job = {
        "tool": {"name": "Test", "diameter": 3.5, "flute": 15, "stickout": 27, "holder": 20,
                 "rpm_limit": 30000, "center_cut": True},
        "stock": list(stock), "fixtures": [list(f) for f in fixtures], "material": "Test",
        "breakthrough_allowance_mm": 100, **extra,
    }
    source = "\n".join(["G90 G94 G17", "G21", "G54", "M3 S1000", *moves, "M5", "M30"]) + "\n"
    return " | ".join(analyze(job, CFG, source)["report"]["errors"])


START = "G0 X0 Y0 Z40"


class SetupGeometryTests(unittest.TestCase):
    def test_plate_passes_a_tall_fixture_on_a_long_move(self):
        tall = (90, 70, -20, 110, 90, 45)
        self.assertIn("Z plate reaches fixture 1", findings([START, "G0 Z50", "G0 X200"], [tall]))

    def test_plate_clears_a_low_fixture(self):
        low = (90, 70, -20, 110, 90, 43.9)
        self.assertNotIn("Z plate", findings([START, "G0 Z50", "G0 X200"], [low]))

    def test_raised_plate_clears_and_moves_the_reach(self):
        tall = (90, 70, -20, 110, 90, 45)
        self.assertNotIn("Z plate", findings([START, "G0 Z50", "G0 X200"], [tall], plate_height_mm=86))
        # the nut is 22 mm higher at the top of its travel: 164 + 22 - 27 stickout - 20 stock
        self.assertIn("above the top of Z travel", findings([START, "G0 Z140"], plate_height_mm=86))
        self.assertNotIn("Z travel", findings([START, "G0 Z139"], plate_height_mm=86))

    def test_nut_and_body_reach_a_wall(self):
        wall = (20, -10, -20, 40, 10, 30)
        self.assertIn("Collet nut reaches fixture 1", findings([START, "G0 X10", "G1 Z-1 F100"], [wall]))
        high = (20, -10, -20, 40, 10, 60)
        self.assertIn("Router body reaches fixture 1", findings([START, "G0 X-5", "G1 Z-1 F100"], [high]))

    def test_z_reach(self):
        self.assertIn("above the top of Z travel", findings([START, "G0 Z118"]))
        self.assertNotIn("Z travel", findings([START, "G0 Z117"]))
        self.assertIn("below the reach of Z travel", findings([START, "G0 X-60", "G1 Z-43.5 F100"]))

    def test_bad_height(self):
        with self.assertRaises(ValueError):
            findings([START], plate_height_mm=-1)


if __name__ == "__main__":
    unittest.main()
