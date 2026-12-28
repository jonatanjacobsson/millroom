"""What is left of the board after a job, against volumes worked out by hand. The limits of the picture are stated."""
import math
import unittest

from tests.core import analyze, api, example, program_from, read, review, stock
from tests.parts import PROFILE, R, framed, job, kerf, profile, tab, tabbed_volume, toolbox


def preview(data):
    result = analyze(data, PROFILE)
    return stock(result["job"], result["source"])


class CadStock(unittest.TestCase):
    def test_the_program_says_what_works_the_stock_out(self):
        info = api("/api/cad")
        self.assertEqual(info["kernel"], "millroom-rust")
        self.assertFalse(info["manifold_authority"])
        self.assertIn("cannot authorize machining", info["note"])

    def test_slot_remaining_solid_comes_from_cad(self):
        job = {
            "brief": "Synthetic slot",
            "material": "Synthetic stock",
            "stock": [0, 0, -12, 40, 30, 0],
            "fixtures": [],
            "tool": {
                "name": "Demo 6 mm flat end mill",
                "diameter": 6,
                "flute": 12,
                "stickout": 22,
                "holder": 32,
                "rpm_limit": 12000,
                "center_cut": True,
            },
            "source": "G21 G90 G17 G54\nG0 X10 Y15 Z5\nG1 Z-2 F90\nG1 X30 F300\nG0 Z5\nM30\n",
        }
        report = review(job["source"], read("machine.json"))
        self.assertEqual(report["status"], "BLOCKED")
        left = stock(job, job["source"])
        self.assertEqual(left["kernel"], "millroom-rust")
        self.assertEqual(left["status"], "BLOCKED")
        self.assertGreater(left["removedVolume"], 200)
        self.assertLess(left["remainingVolume"], left["initialVolume"])
        self.assertGreater(len(left["mesh"]["indices"]), 12)
        self.assertTrue(
            any("Millroom only visualizes" in line for line in left["limitations"])
        )

    def test_pocket_finished_solid_stays_blocked(self):
        job = read("examples/setup.json")
        pocket = example("pocket")
        job.pop("rectangle")
        job["shape"] = pocket["shape"]
        source = program_from(pocket)
        report = review(source, read("machine.json"))
        self.assertEqual(report["status"], "BLOCKED")
        left = stock(job, source)
        self.assertEqual(left["status"], "BLOCKED")
        self.assertEqual(left["kernel"], "millroom-rust")
        self.assertGreater(left["removedVolume"], 800)
        self.assertGreater(len(left["mesh"]["indices"]), 36)


class ContourPreview(unittest.TestCase):
    def check(self, left, expected):
        self.assertEqual(left["kernel"], "millroom-rust")
        self.assertFalse(left["approximate"])
        self.assertFalse([line for line in left["limitations"] if "APPROXIMATE" in line])
        self.assertTrue(math.isclose(left["removedVolume"], expected, rel_tol=1e-6),
                        (left["removedVolume"], expected))
        self.assertGreater(len(left["mesh"]["indices"]), 36)

    def test_profile_keeps_exactly_its_tabs(self):
        # An 8 mm corner leaves the 14 mm short sides too short for a tab.
        for step, corner, tabs in ((1, 0, 4), (5, 0, 4), (2, 8, 2)):
            data = job(shape=profile(depth=10.3, stepdown=step, radius=corner),
                       breakthrough_allowance_mm=0.3)
            self.check(preview(data), kerf(40, 30, 10, corner) - tabs * tab())

    def test_plate_with_pocket_holes_and_final_profile(self):
        pocket = (40 * 30 - (4 - math.pi) * R * R) * 4
        holes = 4 * math.pi * R * R * 10
        contour = kerf(100, 70, 10) - 2 * 2 * tab() - 2 * tab()
        self.check(preview(framed()), pocket + holes + contour)

    def test_toolbox_sheet_with_arcs_holes_and_tabs(self):
        shape, board = toolbox()
        data = job(stock=board, shape=shape, breakthrough_allowance_mm=0.4)
        self.check(preview(data), tabbed_volume(shape["parts"], 12))

    def test_a_sampled_result_is_labelled(self):
        """A ramp cannot be worked out exactly, and the answer says so first."""
        source = "G21 G90 G17 G54\nG0 X30 Y40 Z5\nM3 S8000\nG0 Z0.5\nG1 X60 Z-3 F300\nG0 Z5\nM5\nM30\n"
        left = stock({**job(), "source": source}, source)
        self.assertTrue(left["approximate"])
        self.assertTrue(left["limitations"][0].startswith("APPROXIMATE"), left["limitations"][0])


if __name__ == "__main__":
    unittest.main()
