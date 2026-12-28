"""The first test job: every program is clean in the checks. Its sizes and entries are tested in rust/crates/job-plates."""
import json
import tempfile
import unittest
from pathlib import Path

from tests import core

PROFILE = json.loads((core.ROOT / "machine.json").read_text())


class Plate(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        folder = tempfile.TemporaryDirectory()
        cls.addClassCleanup(folder.cleanup)
        done = core.run("make", "test_plate", "--out", folder.name)
        assert done.returncode == 0, done
        cls.jobs = {p.name.removesuffix(".job.json"): json.loads(p.read_text()) for p in sorted(Path(folder.name).glob("*.job.json"))}

    def errors(self, source):
        job = {**self.jobs["2-marken-och-nivaer"], "source": source}
        return " ".join(core.analyze(job, PROFILE)["report"]["errors"])

    def test_programs_are_clean_or_ask_one_known_question(self):
        self.assertEqual(len(self.jobs), 7)
        known = {"5-borrcykler": "non-center-cutting", "7-koder-i-luften": "arc direction"}
        for name, job in self.jobs.items():
            loop = core.call_tool("run_job", {"job": job, "preview": False})["validation_loop"]
            left = [f["finding"] for f in loop["findings"] if not (known.get(name, "-") in f["finding"]
                            or name == "5-borrcykler" and "cut at its centre" in str(f))]
            # the work offset and the position the program starts from are never guessed
            open_ = [n for n in loop["not_checked"] if "limits.g54" not in n and "job.start" not in n]
            self.assertEqual((left, open_), ([], []), name)
            self.assertEqual(bool(loop["findings"]), name in known, name)

    def test_rapid_down_is_allowed_only_in_its_own_hole(self):
        good = "G21 G90 G17 G54\nG0 Z5\nG0 X50 Y50\nS1000 M3\nG1 Z-3 F100\nG0 Z5\nG0 Z-3\nG1 Z-5 F100\nG0 Z5\nM5\nM30\n"
        self.assertNotIn("Rapid", self.errors(good))
        self.assertIn("L7 Rapid", self.errors(good.replace("G0 Z5\nG0 Z-3\n", "G0 Z5\nG0 Z-4\n")))
        self.assertIn("L7 Rapid", self.errors(good.replace("G0 Z-3\n", "G0 X52 Z-3\n")))

    def test_steep_entry_is_still_reported(self):
        job = self.jobs["2-marken-och-nivaer"]
        self.assertIn("G1 Z0 F300", job["source"])
        self.assertIn("non-center", self.errors(job["source"].replace("G1 Z0 F300", "G1 Z-1 F300", 1)))


if __name__ == "__main__":
    unittest.main()
