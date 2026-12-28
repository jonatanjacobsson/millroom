"""The review-and-correct loop: false alarms stay out, real collisions are found, allowed fixes are made."""
import copy
import unittest

from tests.core import call_tool, program_from, read, standin

TOOL = read("examples/setup.json")["tool"]
CUT = {"stepdown": 1, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90, "stepover": 2.4}


def plate(**change):
    ops = [dict(CUT, kind="pocket", x=30, y=20, width=40, height=30, depth=4, name="pocket")]
    ops += [dict(CUT, kind="circle", x=x, y=y, diameter=6, depth=10.5, name="hole")
            for x, y in ((8, 8), (92, 8), (92, 62), (8, 62))]
    job = {"brief": "Loop test", "material": "Synthetic", "stock": [0, 0, -10, 100, 70, 0], "fixtures": [],
           "tool": dict(TOOL, flute=12, stickout=22), "breakthrough_allowance_mm": 0.5, "operations": ops}
    return job | change


def run(job, env=None):
    return call_tool("run_job", {"job": copy.deepcopy(job), "synthetic": True, "preview": False, "generate_model": False}, env=env)


class Loop(unittest.TestCase):
    """The loop with the real collision check. A job states no work offset and no position before the program, so
    those two are always named as not checked, and the answer is never plainly clean."""

    def assert_nothing_found(self, loop):
        self.assertEqual((loop["findings"], loop["result"]), ([], "NOT FULLY CHECKED"), loop)
        self.assertEqual(len(loop["not_checked"]), 1)
        self.assertRegex(loop["not_checked"][0], r"^X, Y, Z and A positions against the travel limits · the G54 work offset is not given [^;]*; it is not "
                         r"guessed\. [^;]*; \d+ moves before X, Y and Z were all known [^;]*; give job\.start [^;]*$")

    def test_clean_part_has_no_findings_in_any_check(self):
        out = run(plate())
        self.assert_nothing_found(out["validation_loop"])
        self.assertEqual(len(out["validation_loop"]["rounds"]), 1)
        self.assertEqual(out["status"], "BLOCKED")  # the machine setup is still unconfirmed

    def test_rapid_through_a_clamp_is_found_and_corrected(self):
        job = plate(fixtures=[[44, 54, 0, 56, 70, 8]])
        out = run(job)
        loop = out["validation_loop"]
        self.assertGreater(loop["rounds"][0]["findings"], 0)
        self.assert_nothing_found(loop)
        self.assertIn("5 to 13 mm", loop["rounds"][1]["change"])
        for before, after in zip(job["operations"], out["job"]["operations"]):
            self.assertEqual({k: v for k, v in before.items() if k != "clearance"},
                             {k: v for k, v in after.items() if k != "clearance"})
        self.assertEqual(out["job"]["fixtures"], job["fixtures"])
        self.assertIn("G0 Z13", out["source"])

    def test_cut_through_a_clamp_is_returned_with_the_line_and_advice(self):
        job = plate(fixtures=[[40, 30, 0, 50, 40, 8]])
        out = run(job)
        loop = out["validation_loop"]
        self.assertEqual(loop["result"], "FIX AND RUN AGAIN")
        self.assertTrue(any("fixture" in f["finding"].lower() for f in loop["findings"]))
        self.assertTrue(all("fixture" in f["advice"] and f["lines"] for f in loop["findings"]), loop)
        self.assertEqual(out["job"]["fixtures"], job["fixtures"])

    def test_bad_posted_nc_is_found_and_its_corrected_version_passes(self):
        job = {k: v for k, v in plate().items() if k != "operations"}
        good = program_from(plate())
        head, tail = good.split("(OP 2 OF 5", 1)  # leave the pocket without retracting
        self.assertTrue(head.endswith("G0 Z5\n"))
        bad = head.removesuffix("G0 Z5\n") + "(OP 2 OF 5" + tail.replace("G0 Z5\n", "", 1)
        first = run(job | {"source": bad})["validation_loop"]
        self.assertEqual(first["result"], "FIX AND RUN AGAIN")
        self.assert_nothing_found(run(job | {"source": good})["validation_loop"])

    def test_hole_deeper_than_the_stated_allowance_is_a_finding(self):
        out = run(plate(breakthrough_allowance_mm=0.2))["validation_loop"]
        self.assertEqual(out["result"], "FIX AND RUN AGAIN")

    def test_a_check_that_did_not_run_is_never_clean(self):
        loop = run(plate(), {"MILLROOM_CORE": "/nonexistent/core"})["validation_loop"]
        self.assertEqual(loop["result"], "NOT FULLY CHECKED")
        self.assertTrue(loop["not_checked"])


GROUP = {"id": "g1", "kind": "rapid_in_stock", "part": "flutes", "target": "stock", "severity": "collision", "count": 4000,
         "lines": [[40, 90], [200, 300]], "tool": 1, "worst": {"line": 55, "nc": "G0 X10 Y10", "point": [10, 10, -2, 0], "depth_mm": 2},
         "first": {"line": 40, "nc": "G0 X1", "point": [1, 1, -1, 0]},
         "fix": {"action": "retract_before_rapid", "value": None, "unit": "mm", "needs_user": False, "text": "Retract before the rapid."}}


def backend(**result):
    return {"MILLROOM_CORE": standin({"groups": [], "not_checked": [], **result})}


class Backend(unittest.TestCase):
    def test_groups_are_returned_short_and_most_serious_first(self):
        margin = dict(GROUP, id="g2", severity="margin", kind="close", count=2, lines=[[5, 6]])
        loop = run(plate(), backend(result="FINDINGS", groups=[margin, GROUP]))["validation_loop"]
        self.assertEqual(loop["result"], "FIX AND RUN AGAIN")
        first = loop["findings"][0]
        self.assertEqual((first["severity"], first["count"], first["lines"]), ("collision", 4000, ["L40-90", "L200-300"]))
        self.assertIn("L55: G0 X10 Y10", first["worst"])
        self.assertEqual(loop["findings"][1]["severity"], "margin")
        self.assertNotIn("_ranges", first)

    def test_clean_backend_result_is_clean_and_same_for_review_nc(self):
        job = plate()
        env = backend(result="CLEAN")
        a = run(job, env)["validation_loop"]
        b = call_tool("review_nc", {"source": program_from(job), "job": {k: v for k, v in job.items() if k != "operations"}, "synthetic": True},
                      env=env)["validation_loop"]
        self.assertEqual(a["result"], "NO COLLISIONS FOUND", a)
        self.assertEqual(a["result"], b["result"])
        self.assertEqual(a["findings"], b["findings"])

    def test_incomplete_error_and_still_running_are_never_clean(self):
        loop = run(plate(), backend(result="INCOMPLETE", not_checked=[{"what": "rotary", "why": "no unit"}]))["validation_loop"]
        self.assertEqual(loop["result"], "NOT FULLY CHECKED")
        self.assertIn("rotary", loop["not_checked"][0])
        for title, env in {
            "error": {"MILLROOM_CORE": standin({"error": "boom"}, code=1)},
            "garbage": {"MILLROOM_CORE": standin("not json")},
            "time limit": {"MILLROOM_CORE": standin({"result": "CLEAN"}, seconds=5), "MILLROOM_VALIDATE_LIMIT_S": 0.3},
            "still running": {"MILLROOM_CORE": standin({"result": "CLEAN"}, seconds=4), "MILLROOM_VALIDATE_WAIT_S": 0.3},
        }.items():
            with self.subTest(title):
                loop = run(plate(), env)["validation_loop"]
                self.assertEqual(loop["result"], "NOT FULLY CHECKED")
                self.assertTrue(loop["not_checked"])


if __name__ == "__main__":
    unittest.main()
