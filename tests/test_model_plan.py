"""The hold of a planned round part. The other rules of the planner: rust/crates/model/tests/plan.rs."""
import json
import unittest

from tests.core import project, run
from tests.solids import bar, write_stl


class Hold(unittest.TestCase):
    def found(self, *stock):
        root = project()
        write_stl(root / "bar.stl", *bar(8, 0, 60))
        more = ("--stock", *map(str, stock)) if stock else ()
        done = run("model_plan", "bar.stl", "--mode", "rotary", "--quality", "test", "--out", "plan", *more, root=root)
        self.assertEqual(done.returncode, 0, done.stderr[-500:])
        return json.loads((root / "plan/plan.json").read_text())["setups"][0]["hold"]["unit_check"]["findings"]

    def test_too_short_a_grip_finds_the_jaws(self):
        self.assertEqual(self.found(), [])  # the bar that the planner chose itself
        self.assertEqual(self.found(-60, -10, -10, 90, 10, 10), [])
        short = self.found(-12, -10, -10, 64, 10, 10)  # the jaws hold 12 mm or more: nothing is left for the cutter
        self.assertTrue([g for g in short if g["severity"] == "collision" and g["target"].startswith("jaw")], short)


if __name__ == "__main__":
    unittest.main()
