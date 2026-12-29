"""The measuring steps of the app: what the user read off is used, only where it holds, and approves nothing."""
import json
import time
import unittest

from tests import core
from tests.test_start_guide import SMALL

MACHINE = {"ends_mm": {"X": [0, 815], "Y": [0, 816], "Z": [-133, 0]}, "max_feed_mm_min": 5000, "max_plunge_mm_min": 3000,
           "rpm_range": [5000, 30000], "nut_height_mm": 165}
JOB = {**SMALL, "fixtures": []}


class Measures(unittest.TestCase):
    def installed(self, **said):
        root = core.project(profile={"controller": None})
        (root / "installed.json").write_text("{}")
        server = core.Server(root)
        self.addCleanup(server.stop)
        server.api("/api/machine", {"controller": "masso6", **said})
        return server

    def review(self, server, job=JOB):
        return server.api("/api/review", job)["report"]

    def standing(self, server, **more):
        return {"sha256": self.review(server)["sha256"], "installed_tool": "6 mm", "zero_mm": {"X": 300, "Y": 200, "Z": -60},
                "clearance_z_mm": 5, "lowest_tip_z_mm": -6, **more}

    def validated(self, server):
        nc = server.api("/api/review", JOB)["source"]
        state = server.api("/api/validate", {"nc": nc, "job": JOB})
        for _ in range(600):
            if state["state"] in ("done", "error"):
                break
            time.sleep(0.05)
            state = server.api("/api/validate/" + state["id"])
        self.assertEqual(state["state"], "done", state)
        return json.dumps(state)

    def test_a_downloaded_copy_can_reach_manual_review_and_never_more(self):
        server = self.installed()
        self.assertEqual(self.review(server)["status"], "BLOCKED")
        server.api("/api/measures", {"machine": MACHINE})
        report = self.review(server)
        self.assertEqual(set(report["missing"]), {"installed_tool", "g54_tool_center_bounds_mm", "clearance_z_mm", "lowest_tip_z_mm"})
        self.assertEqual(report["status"], "BLOCKED")
        server.api("/api/measures", {"program": self.standing(server)})
        report = self.review(server)
        self.assertEqual((report["errors"], report["missing"], report["status"]), ([], [], "MANUAL REVIEW"))
        self.assertIn("height of the nut and the Z travel, 133 mm", " ".join(report["limitations"]))
        self.assertNotIn("G54 work offset is not given", self.validated(server))

    def test_every_answer_left_out_stays_missing(self):
        server = self.installed()
        for key, name in (("max_feed_mm_min",) * 2, ("max_plunge_mm_min",) * 2, ("rpm_range",) * 2, ("ends_mm", "g54_tool_center_bounds_mm")):
            server.api("/api/measures", {"machine": {k: v for k, v in MACHINE.items() if k != key}})
            server.api("/api/measures", {"program": self.standing(server)})
            report = self.review(server)
            self.assertEqual((report["missing"], report["status"]), ([name], "BLOCKED"))

    def test_the_size_in_the_name_is_not_taken_for_the_travel(self):
        server = self.installed(area_mm=[813, 813], z_travel_mm=133)
        server.api("/api/measures", {"machine": {**MACHINE, "ends_mm": None}, "program": self.standing(server)})
        self.assertIn("g54_tool_center_bounds_mm", self.review(server)["missing"])
        self.assertIn("G54 work offset is not given", self.validated(server))

    def test_the_program_is_compared_with_the_numbers(self):
        server = self.installed()
        for machine, program, found in (
            ({"rpm_range": [10000, 30000]}, {}, "RPM outside setup"), ({"max_feed_mm_min": 200}, {}, "max_feed_mm_min exceeded"),
            ({"max_plunge_mm_min": 50}, {}, "max_plunge_mm_min exceeded"), ({}, {"clearance_z_mm": 20}, "rapid below clearance"),
            ({}, {"lowest_tip_z_mm": -1}, "too deep"), ({}, {"zero_mm": {"X": 780, "Y": 200, "Z": -60}}, "X outside tool-center bounds"),
            ({}, {"installed_tool": "V bit"}, "Selected tool not confirmed"),
        ):
            server.api("/api/measures", {"machine": {**MACHINE, **machine}, "program": self.standing(server, **program)})
            report = self.review(server)
            self.assertIn(found, " ".join(report["errors"]))
            self.assertEqual(report["status"], "BLOCKED")

    def test_a_has_a_limit_of_its_own_that_may_be_left_out(self):
        server = self.installed()
        nc = "G21\nG90\nG17\nG40\nG54\nM3 S12000\nG0 Z10\nG0 X10 Y10 A0\nG1 Z-1 F300\nG1 {}\nG0 Z10\nM5\nM30\n"
        job = {k: v for k, v in JOB.items() if k not in ("rectangle", "shape", "operations", "source")}
        for limit, move, found in ((None, "A90 F6000", "max_feed_mm_min"), (4000, "A90 F4000", None), (4000, "A90 F6000", "max_a_feed_deg_min"),
                                   (4000, "X20 F6000", "max_feed_mm_min")):
            server.api("/api/measures", {"machine": {**MACHINE, "max_a_feed_deg_min": limit}})
            report = self.review(server, {**job, "source": nc.format(move)})
            self.assertEqual([e.split(" ")[1] for e in report["errors"] if "exceeded" in e], [found] if found else [], (limit, move))
            self.assertNotIn("max_a_feed_deg_min", report["missing"])

    def test_they_hold_for_that_program_and_for_twelve_hours(self):
        server = self.installed()
        server.api("/api/measures", {"machine": MACHINE, "program": self.standing(server)})
        other = {**JOB, "rectangle": {**JOB["rectangle"], "depth": 1}}
        self.assertIn("installed_tool", self.review(server, other)["missing"])
        file = server.root / "out/measures.json"
        kept = json.loads(file.read_text())
        kept["program"]["at"] -= 11 * 3600
        file.write_text(json.dumps(kept))
        self.assertEqual(self.review(server)["status"], "MANUAL REVIEW")
        server.api("/api/measures", {"program": self.standing(server)})  # one more answer does not make the first ones younger
        self.assertEqual(json.loads(file.read_text())["program"]["at"], kept["program"]["at"])
        kept["program"]["at"] -= 3600
        file.write_text(json.dumps(kept))
        self.assertEqual(self.review(server)["status"], "BLOCKED")
        self.assertEqual(server.api("/api/profile")["max_feed_mm_min"], 5000)  # the machine's own stay

    def test_wrong_answers_are_refused_and_what_was_kept_stays(self):
        server = self.installed()
        server.api("/api/measures", {"machine": MACHINE})
        good = self.standing(server)
        for bad in ({}, {"other": {}}, {"machine": {"rpm_range": [2, 1]}}, {"machine": 5}, {"program": {**good, "zero_mm": {"X": 900}}},
                    {"program": {**good, "sha256": "x"}}, {"program": {**good, "clearance_z_mm": -7}}):
            with self.assertRaises(ValueError):
                server.api("/api/measures", bad)
        got = server.api("/api/measures")
        self.assertEqual((got["machine"]["ends_mm"], got["program"]), (MACHINE["ends_mm"], None))

    def test_the_workshop_is_not_asked_for_what_it_has_measured(self):
        server = core.Server(core.project())
        self.addCleanup(server.stop)
        self.assertFalse(server.api("/api/measures")["asks_reach"])
        server.api("/api/measures", {"machine": {"ends_mm": {"X": [0, 1]}, "nut_height_mm": 1}, "program": self.standing(server)})
        report = self.review(server)
        self.assertNotIn("g54_tool_center_bounds_mm", report["missing"])
        self.assertNotIn("tool-center bounds", " ".join(report["errors"]))  # the ends of the controller count, not these
        self.assertIsNone(json.loads((server.root / "machine.json").read_text())["g54_tool_center_bounds_mm"])


if __name__ == "__main__":
    unittest.main()
