"""The collision step of the hook after a job is made: it names what is missing and never lifts a status."""
import json
import re
import unittest

from tests.core import job_hook, program_from, project, read, standin


def job(**tool):
    j = read("examples/setup.json")
    j["rectangle"] = read("examples/rectangle.json")
    j["tool"].update(tool)
    return j


def run(j, **more):
    return job_hook(program_from(j), j, **more)[0]


class Hook(unittest.TestCase):
    def test_old_job_lists_missing_and_keeps_blocked(self):
        j = job()
        r = run(j)
        c = r["clearance"]
        self.assertFalse(c["ran"])
        self.assertEqual(c["status"], "NOT CHECKED")
        self.assertIn("tool.shank", c["missing"])
        self.assertIn(r["status"], ("BLOCKED", "MANUAL REVIEW"))
        self.assertFalse(r["authorized"])
        for key in ("validation", "mill_review", "missing", "sha256", "status", "note", "out"):
            self.assertIn(key, r)

    def test_no_job_is_not_checked(self):
        r = job_hook(program_from(job()))[0]
        self.assertFalse(r["clearance"]["ran"])
        self.assertIn(r["status"], ("BLOCKED", "MANUAL REVIEW"))

    def test_core_without_an_answer_says_it_did_not_run(self):
        r = run(job(shank=6), env={"MILLROOM_CORE": standin('{"error": "usage: millroom-core review|stock"}', code=1)})
        self.assertFalse(r["clearance"]["ran"])
        self.assertIn("usage:", r["clearance"]["reason"])
        self.assertEqual(r["clearance"]["status"], "NOT CHECKED")
        self.assertIn(r["status"], ("BLOCKED", "MANUAL REVIEW"))

    def test_nut_and_body_come_from_setup_geometry(self):
        root = project(copied=("web",))
        path = root / "web/setup-geometry.json"
        g = json.loads(path.read_text())
        # a nut or a body wider than the way to this wall touches it, and a thin one does not
        j = job(shank=6)
        j["fixtures"] = [[60, 20, 0, 70, 40, 90]]
        found = lambda: {(x["finding"], x["severity"]) for x in run(j, root=root)["clearance"]["groups"] if "fixture" in x["finding"]}
        for part in ("nut", "body"):
            for diameter, touches in ((8, False), (200, True)):
                path.write_text(json.dumps({**g, part: {**g[part], "diameter": diameter}}))
                self.assertEqual(any(part in name for name, _ in found()), touches, (part, diameter, found()))
        for part in ("nut", "body"):
            path.write_text(json.dumps({k: v for k, v in g.items() if k != part}))
            step = run(j, root=root)["clearance"]
            self.assertEqual((step["ran"], step["status"]), (False, "NOT CHECKED"))
        path.write_text(json.dumps(g))
        self.assertEqual(run(job(), root=root)["clearance"]["missing"], ["tool.shank"])

    def test_collision_blocks_with_line_and_parts(self):
        j = job(shank=6)
        j["fixtures"] = j["fixtures"] + [[25, 5, 0, 30, 40, 12]]  # a clamp across the groove
        r = run(j)
        c = r["clearance"]
        self.assertTrue(c["ran"], c)
        self.assertEqual(r["status"], "BLOCKED")
        self.assertTrue(any(e.startswith("L") and "fixture 2" in e for e in r["mill_review"]["errors"]), c)

    def test_clean_run_never_lifts_status(self):
        r = run(job(shank=6))
        c = r["clearance"]
        self.assertTrue(c["ran"], c)
        self.assertFalse(c["authorizes_machining"])
        self.assertIn(r["status"], ("BLOCKED", "MANUAL REVIEW"))
        self.assertEqual(c["status"], "NO FINDINGS IN CHECKED GEOMETRY" if not c["not_checked"] else "INCOMPLETE")
        self.assertTrue(any("dust boot" in n for n in c["notes"]))

    def test_findings_workshop_already_has_are_not_repeated(self):
        j = job(shank=6)
        j["fixtures"] = j["fixtures"] + [[25, 5, 0, 30, 40, 12]]
        r = run(j)
        c = r["clearance"]
        self.assertTrue(c["ran"], c)
        errors = r["mill_review"]["errors"]
        self.assertTrue(any("fixture 2" in e for e in errors))
        self.assertGreater(c["duplicates_dropped"], 0)
        # a collision is reported once: no (line, part, target, severity) appears twice, whichever check found it
        keys = []
        for e in errors:
            m = re.match(r"L(\d+) (?:(collision|margin): (\w+) · (fixture \d+)|Clearance (\w+).*?: (\w+) vs (fixture \d+))", e)
            if m:
                keys.append((m[1], m[2] or "collision", m[3] or m[6], m[4] or m[7]))
        self.assertTrue(keys)
        self.assertEqual(len(keys), len(set(keys)), errors)
        # and the workshop's own line errors for the same fixture on a reported line are gone
        reported = {k[0] for k in keys}
        for e in errors:
            m = re.match(r"L(\d+) ", e)
            if m and m[1] in reported and "fixture 2" in e:
                self.assertRegex(e, r"^L\d+ (collision|margin): |Clearance ", e)
        self.assertEqual(r["status"], "BLOCKED")


if __name__ == "__main__":
    unittest.main()
