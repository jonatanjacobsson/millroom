"""What the model loop sends to the collision check. Its other rules: rust/crates/server/tests/model_loop.rs."""
import json
import sys
import unittest

from tests.core import folder, read, run
from tests.solids import bar, slab
from tests.test_carve_job import FLAT, prepare

RECORDER = """#!{python}
import pathlib, sys
if sys.argv[1:] == ["version"]:
    print("recorder"); sys.exit(0)
pathlib.Path({file!r}).write_text(sys.stdin.read())
sys.exit(3)
"""


class Sent(unittest.TestCase):
    def sent(self, setup=None, **more):
        """The request, taken by a program in the place of the check. The loop then ends with an error."""
        where = folder()
        core = where / "core"
        core.write_text(RECORDER.format(python=sys.executable, file=str(where / "request.json")))
        core.chmod(0o755)
        root, arguments = prepare("sent", setups=[{"name": "main", **(setup or {})}], **more)
        done = run(*arguments, root=root, env={"MILLROOM_CORE": core})
        self.assertNotEqual(done.returncode, 0)  # an answer that failed is never a clean one
        return json.loads((where / "request.json").read_text())

    def test_a_rotary_plan_without_a_unit_is_never_validated_as_flat(self):
        sent = self.sent(solid=bar(8, 3, 6))
        self.assertEqual(sent["rotary"], {"unit": read("research/rotary/dimensions.json")})
        self.assertTrue(sent["limits"]["feed"])  # and it knows the limits of the controller
        self.assertNotIn("g54", sent["limits"])  # the work offset is never guessed

    def test_a_flat_plan_has_no_unit_and_a_stated_work_offset_is_passed_on(self):
        offset = {"X": 100, "Y": 100, "Z": -50, "A": 0}
        sent = self.sent({"g54": offset, "fixtures": [[1, 1, 0, 2, 2, 5]]}, solid=slab(20, 20, -5, -2), **FLAT)
        self.assertIsNone(sent["rotary"])
        self.assertEqual(sent["limits"]["g54"], offset)
        self.assertEqual(sent["job"]["fixtures"], [[1, 1, 0, 2, 2, 5]])


if __name__ == "__main__":
    unittest.main()
