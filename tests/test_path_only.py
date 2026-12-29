"""An .nc file shows its path before its board and cutter are known, and nothing about it looks approved."""
import unittest

from tests import core

NC = "G90 G21 G17\nM3 S12000\nG0 X0 Y0 Z10\nG1 Z-2 F200\nX50 F900\nG0 Z10\nM30\n"


class PathOnly(unittest.TestCase):
    def test_the_path_is_read_and_the_board_and_cutter_are_asked_for(self):
        answer = core.server().api("/api/path", {"source": NC})
        report = answer["report"]
        self.assertEqual((answer["source"], report["status"]), (NC, "BLOCKED"))
        self.assertGreaterEqual(len(report["moves"]), 3)
        self.assertEqual([e.split(" · ")[0] for e in report["errors"][:2]], ["Board not stated", "Cutter not stated"])
        self.assertIn("collisions are not checked", " ".join(report["limitations"]))
        self.assertNotIn("rotary", report)

    def test_faults_in_the_file_are_told_too_and_a_words_are_seen(self):
        report = core.server().api("/api/path", {"source": NC.replace("X50 F900", "X50 A90 F900\nG77 X1")})["report"]
        self.assertTrue(report["rotary"])
        self.assertGreater(len(report["errors"]), 2)
        self.assertNotIn("rotary", core.server().api("/api/path", {"source": NC.replace("M30", "(A 90)\nM30")})["report"])

    def test_nothing_is_accepted_without_a_program_and_the_review_still_wants_the_setup(self):
        for bad in ({}, {"source": "  \n"}, {"source": 5}):
            with self.assertRaises(ValueError):
                core.server().api("/api/path", bad)
        with self.assertRaises(ValueError):
            core.server().api("/api/review", {"source": NC})


if __name__ == "__main__":
    unittest.main()
