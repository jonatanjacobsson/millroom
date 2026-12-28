"""The job playbook of F8, as the page gets it. The text itself is compared in rust/crates/playbook/tests and test_answers.py."""
import unittest
from copy import deepcopy

from tests.core import ROOT, api, read, server

CUT = {"depth": 2, "stepdown": 1, "clearance": 5, "rpm": 8000, "feed": 300, "plunge": 90}
DEEP = dict(CUT, depth=4)


class Playbook(unittest.TestCase):
    def setUp(self):
        self.profile = read("machine.json")
        server().profile(self.profile)
        self.job = read("examples/setup.json")

    def book(self, **changes):
        job = {k: v for k, v in self.job.items() if k != "rectangle"} | changes if changes else self.job
        return api("/api/playbook", deepcopy(job))

    def rows(self, book):
        return {item["label"]: item for item in book["sections"][1]["facts"]}

    def test_generated_from_reviewed_job(self):
        book, reviewed = self.book(), api("/api/review", self.job)
        self.assertEqual(book["sha256"], reviewed["report"]["sha256"])
        self.assertEqual(book["status"], "BLOCKED")
        for key in ("authorizes_machining", "authorizes_cycle_start", "authorizes_usb_load"):
            self.assertIs(book[key], False)
        self.assertIn("cannot authorize machining", book["disclaimer"])
        self.assertEqual([s["id"] for s in book["sections"]], ["identity", "program", "field", "blockers", "controller", "after"])

    def test_missing_setup_stays_missing(self):
        book = self.book()
        identity = {item["label"]: item for item in book["sections"][0]["facts"]}
        self.assertEqual(identity["Brief"]["value"], self.job["brief"])
        self.assertEqual((identity["Profile installed tool"]["value"], identity["Profile installed tool"]["missing"]), ("Missing", True))
        self.assertTrue(identity["Profile g54 tool center bounds mm"]["missing"])
        self.assertLessEqual({"setup_source", "installed_tool"}, set(book["missing"]))

    def test_same_status_and_findings_as_the_review(self):
        operations = [dict(CUT, kind="pocket", x=20, y=20, width=20, height=15, stepover=2.4),
                      dict(CUT, kind="circle", x=70, y=30, diameter=8, stepover=2.4)]
        for changes in ({}, {"rectangle": self.job["rectangle"], "fixtures": [[20, 20, -5, 30, 30, 12]]}, {"operations": operations}):
            with self.subTest(sorted(changes)):
                book = self.book(**changes)
                job = {k: v for k, v in self.job.items() if k != "rectangle"} | changes if changes else self.job
                report = api("/api/review", job)["report"]
                for key in ("status", "errors", "missing", "findings", "sha256"):
                    self.assertEqual(book[key], report[key], key)
                self.assertNotIn("example", book)

    def test_another_digest_is_refused(self):
        with self.assertRaisesRegex(ValueError, "digest"):
            api("/api/playbook", {"job": self.job, "report": {"sha256": "0" * 64}})

    def test_builtin_sample_is_labelled(self):
        book = api("/api/playbook")
        self.assertIs(book["example"], True)
        self.assertEqual((book["job_source"], book["title"]), ("examples/setup.json", self.job["brief"]))

    def test_unpostable_job_with_source_keeps_missing_values(self):
        shape = dict(DEEP, kind="profile", x=10, y=10, width=40, height=25)
        job = {k: v for k, v in self.job.items() if k != "rectangle"} | {"shape": shape}
        source = api("/api/review", job)["source"]
        without = {k: v for k, v in shape.items() if k != "rpm"}
        with self.assertRaises(ValueError):
            api("/api/review", {**job, "shape": without})  # alone it cannot be written as a program
        book = api("/api/playbook", {**job, "shape": without, "source": source})
        self.assertEqual(book["status"], "BLOCKED")
        self.assertIn("S Missing", self.rows(book)["Cutting values"]["value"])

    def test_millroom_hosts_playbook_on_f8(self):
        web = lambda name: (ROOT / "web" / name).read_text()
        html, app, renderer = web("index.html"), web("app.mjs"), web("playbook.mjs")
        self.assertIn('id="playbook"', html)
        self.assertIn("F8 · Job playbook", html)
        self.assertIn("Job playbook", app)
        self.assertIn("/^F[124-8]$/", app)
        self.assertIn("#f([124-8])", app)
        self.assertIn('append(text, "strong", action)', renderer)
        self.assertEqual(server().ask("/playbook.mjs")[0], 200)
        self.assertIn("cannot authorize", html)
        self.assertIn("Cycle Start, or USB load", html)
        self.assertIn('placeholder = "Missing"', renderer)
        self.assertIn("Recorded value", renderer)
        self.assertIn("saveEvidence(\"f8\"", renderer)
        self.assertIn("millroom.f8.evidence", web("evidence.mjs"))
        self.assertIn("Empty fields stay Missing", html)


if __name__ == "__main__":
    unittest.main()
