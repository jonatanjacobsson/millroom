"""The render test jobs, the page's own check of a scene, and the handoff of a reviewed program to the controller."""
import json
import math
import re
import shutil
import subprocess
import sys
import unittest

from tests.core import ROOT, analyze, api, project, read, review, run, stock
from tests.render_cases import CASES, fixture


class GeometryTests(unittest.TestCase):
    def test_ring_entry_and_links(self):
        job = fixture("circle")[0]
        job["shape"]["stepover"] = 6
        out = analyze(job, read("machine.json"))
        self.assertIn("I-3.0", out["source"])
        self.assertFalse(any("Rapid intersects stock" in e for e in out["report"]["errors"]))
        self.assertTrue(out["report"]["trace"]["complete"])
        left = stock(job, out["source"])
        self.assertEqual(left["method"], "planar")
        self.assertTrue(math.isclose(left["removedVolume"], math.pi * 8**2 * 2, rel_tol=1e-5), left["removedVolume"])

    def test_partial_arc_is_exact_in_both_units_and_a_helix_is_sampled(self):
        job = fixture("circle")[0]
        cut = lambda source: stock(job, source)

        def program(scale, units, end=""):
            x, y, u, v, i, down, up, slow, fast = (repr(round(n * scale, 9)) for n in (10, 10, 12, 12, 2, -1, 5, 90, 200))
            return (f"{units} G17 G54 G90\nG0 X{x} Y{y} Z{up}\nS8000 M3\n"
                    f"G1 Z{down} F{slow}\nG2 X{u} Y{v} I{i} J0{end} F{fast}\nG0 Z{up}\nM5\nM30\n")

        mm, inch = cut(program(1, "G21")), cut(program(1 / 25.4, "G20"))
        self.assertEqual((mm["method"], inch["method"]), ("planar", "planar"))
        # A disc of 6 mm carried a quarter turn about a point 2 mm away. The footprint, counted on a fine grid.
        step, n = 0.01, 0
        for a in range(700, 1700):
            for b in range(700, 1700):
                x, y = a * step + step / 2 - 12, b * step + step / 2 - 10  # from the centre of the arc
                angle = min(max(math.atan2(y, -x), 0), math.pi / 2)  # nearest place on the way
                if abs(math.atan2(y, -x)) > math.pi * 0.75:
                    angle = min((0, math.pi / 2), key=lambda t: math.hypot(x + 2 * math.cos(t), y - 2 * math.sin(t)))
                n += math.hypot(x + 2 * math.cos(angle), y - 2 * math.sin(angle)) <= 3
        self.assertAlmostEqual(mm["removedVolume"], n * step * step, delta=0.02)
        self.assertAlmostEqual(inch["removedVolume"], mm["removedVolume"], delta=1e-4)
        helix = cut(program(1, "G21", " Z-2"))
        self.assertEqual((helix["method"], helix["approximate"]), ("heightfield", True))
        self.assertGreater(helix["removedVolume"], mm["removedVolume"])

    def test_wrong_depth_and_reversed_side_are_detected(self):
        """The page's own check finds a blank that was never cut, and a cut shown on the wrong side."""
        root = project()
        done = run("render-tests", "--case", "indexed", root=root)
        self.assertEqual(done.returncode, 0, done.stdout)
        path = root / "out/render" / json.loads(done.stdout)["run"] / "indexed/scene.json"
        scene = json.loads(path.read_text())
        scene["mesh"], scene["probes"] = scene["blank"], [[[24, 0, 0], [0, -1, 0], 7]]
        path.write_text(json.dumps(scene))
        found = subprocess.check_output(["node", "scripts/render_check.mjs", str(path)], cwd=ROOT)
        self.assertEqual(json.loads(found)["failures"], ["Surface probe 1", "Rotary path probe 1"])

    def test_cases_are_offline_and_bounded(self):
        refused = run("render-tests", "--case", "../private")
        self.assertEqual(refused.returncode, 1)
        self.assertIn("known render cases", refused.stderr)
        with self.assertRaises(ValueError):
            api("/api/render/run-test/../private")
        for name in CASES:
            job, source, _ = fixture(name)
            self.assertTrue(job["synthetic"])
            self.assertTrue(review(source, {})["trace"]["complete"])


@unittest.skipUnless(shutil.which("unshare"), "needs unshare: the made-up controller gets a network of its own")
class HandoffTests(unittest.TestCase):
    def test_handoff_to_a_made_up_controller(self):
        done = subprocess.run(["unshare", "-Un", "--map-current-user", "--keep-caps", "--", sys.executable, "-m", "tests.handoff_steps"],
                              cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(done.returncode, 0, done.stderr)
        self.assertRegex(done.stderr, re.compile(r"^Ran 3 tests .*^OK$", re.S | re.M))


if __name__ == "__main__":
    unittest.main()
