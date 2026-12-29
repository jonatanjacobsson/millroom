"""A model all the way to a program: `millroom model_loop run` with a small model, one round.

The parts of the chain have their own tests in rust/crates/server/tests/model_loop.rs and rust/crates/model/tests.
"""
import functools
import gzip
import hashlib
import json
import struct
import subprocess
import unittest
from pathlib import Path

from tests.core import SERVER, environment, project, run
from tests.solids import bar, slab, write_stl

SKUS = ["191.060.11", "152.060.162"]
ROUND = {"mode": "rotary", "stock": [0, -9, -9, 12, 9, 9]}
FLAT = {"mode": "planar", "stock": [0, 0, -5, 20, 20, 0]}


def prepare(name="fixturepart", numbers=(1, 2), solid=None, root=None, settings=None, per_tool=False, **more):
    """(project, the arguments of a run of one round)"""
    root = root or project()
    write_stl(root / "m.stl", *(solid or bar(7, 3, 9)))
    plan = {"part": {"name": name, "model": "m.stl"}, "tolerance_mm": 0.5, "per_tool": per_tool, "setups": [{"name": "main"}],
            "tools": [{"number": n, "sku": sku, "stickout_mm": 32} for n, sku in zip(numbers, SKUS)],
            "settings": {"scallop_mm": 0.6, "tolerance_mm": 0.2, "stepdown_mm": 2, **(settings or {})}, **ROUND, **more}
    (root / "plan.json").write_text(json.dumps(plan))
    return root, ("model_loop", "run", "plan.json", "--rounds", "1", "--threads", "2")


class Made:
    def __init__(self, name="fixturepart", **more):
        self.root, arguments = prepare(name, **more)
        done = run(*arguments, root=self.root)
        if done.returncode:
            raise ValueError(done.stderr)
        self.name = name
        self.folder = self.root / "out/loop" / name
        self.bench = self.folder / "round-1/bench"
        self.result = json.loads((self.folder / "result.json").read_text())
        self.log = done.stderr

    def meta(self, part=""):
        return json.loads((self.bench / f"{self.name}r1{part}.json").read_text())

    def nc(self, part=""):
        name = f"{self.name}r1{part}"
        return (self.folder / f"round-1/work/{name}/{name}.nc").read_bytes()


made = functools.cache(lambda **more: Made(**more))


PRIVATE = Path(__file__).parent.parent / "research/masso/controller-settings-2026-12-22.json"
OWN_SETTINGS = unittest.skipUnless(PRIVATE.exists(), "the settings of the workshop's controller are not in a public copy")


class Chain(unittest.TestCase):
    def test_rotary_fixture_runs_the_whole_chain(self):
        done = made()
        meta, nc = done.meta(), done.nc()
        self.assertEqual(meta["sha256"], hashlib.sha256(nc).hexdigest())
        self.assertEqual(gzip.decompress((done.bench / "fixturepartr1.nc.gz").read_bytes()), nc)
        self.assertEqual(meta["status"], "BLOCKED")
        self.assertEqual([s["label"][:2] for s in meta["stages"]], ["T1", "T2"])
        self.assertLess(meta["stages"][0]["start"], meta["stages"][1]["start"])
        for s in meta["stages"]:
            for key in ("rms", "p95", "excess", "gouge"):
                self.assertGreaterEqual(s[key], 0, key)
        # the finishing cutter leaves less wood than the roughing one did
        self.assertLess(meta["stages"][1]["rms"], meta["stages"][0]["rms"])
        for key in ("trace", "errors", "missing", "title", "titleNote", "size", "segments", "frames",
                    "grid", "removed", "meshVolume64", "kernelVolume", "kernelDifference", "limits"):
            self.assertIn(key, meta)
        self.assertTrue(meta["rotary"])
        self.assertIn("T1 191.060.11: stickout", meta["missing"])
        self.assertIn("MASSO counts a degree as a millimetre", meta["limits"])
        self.assertIn("not recommendations", meta["limits"])
        self.assertTrue(meta["trace"]["complete"])
        animation = json.loads(gzip.decompress((done.bench / "fixturepartr1.mesh.gz").read_bytes()))
        self.assertEqual(len(animation["frames"]), meta["frames"])
        self.assertTrue((done.bench / "fixturepartr1.stl.gz").is_file())
        self.assertEqual(nc.count(b"M6"), 2)
        self.assertFalse(done.result["authorizes_machining"])

    def test_planar_fixture_packs_one_grid_layer_per_tool(self):
        done = made(name="planarpart", solid=slab_model(), **FLAT)
        meta = done.meta()
        self.assertFalse(meta["rotary"])
        self.assertEqual(len(meta["stages"]), 2)
        rows, columns = meta["shape"]
        raw = gzip.decompress((done.bench / "planarpartr1.mesh.gz").read_bytes())
        self.assertEqual(len(raw), 2 * rows * columns * 3)
        samples = [v / 500 for (v,) in struct.iter_unpack("<h", raw)]
        design, first, last = (samples[i * rows * columns:(i + 1) * rows * columns] for i in range(3))
        self.assertEqual(set(design), {-2.0})
        self.assertLessEqual(max(first), 0)
        # nothing is cut deeper than the model, and the last cutter leaves its floor
        self.assertGreaterEqual(min(last), -2.1)
        self.assertLess(sorted(last)[len(last) // 2], -1.5)
        self.assertTrue(all(b <= a + 1e-9 for a, b in zip(first, last)))

    @OWN_SETTINGS
    def test_multi_tool_program_is_blocked_with_conflicts_and_limits(self):
        meta = made().meta()
        self.assertEqual(meta["status"], "BLOCKED")
        self.assertTrue(any(e.startswith("BLOCKER: Auto Tool Zero") for e in meta["errors"]))
        self.assertEqual(len(meta["toolConflicts"]), 2)
        self.assertIn("cannot show undercuts", meta["limits"])

    def test_tool_change_stops_and_spinup_are_in_the_nc(self):
        meta, lines = made().meta(), [line.strip() for line in made().nc().decode().splitlines()]
        m0 = [i for i, line in enumerate(lines) if line == "M0"]
        m6 = [i for i, line in enumerate(lines) if line.startswith("T") and line.endswith("M6")]
        self.assertEqual(len(m0), 1)  # only the hand tool change
        self.assertEqual(lines[m0[0] - 3:m0[0] - 1], ["M5", "M9"])
        self.assertLess(m0[0], m6[1])
        self.assertIn("STOP", lines[m0[0] - 1])
        self.assertIn("SET Z BY HAND", lines[m0[0] - 1])
        first_feed = next(i for i, line in enumerate(lines) if line.startswith("G1 "))
        self.assertTrue(any(line.startswith("G4") for line in lines[:first_feed]))
        self.assertTrue(any(line.startswith("M3") for line in lines[:first_feed]))
        self.assertEqual([p for p in meta["problems"] if "no M0" in p or "no M5" in p or "no M3" in p or "no G4" in p], [])
        self.assertIn("switched by the controller's outlet", meta["limits"])

    def test_vacuum_outlet_can_be_turned_off(self):
        done = made(name="quiet", settings=Settings(vacuum_m8=False))
        self.assertNotIn(b"M8", done.nc())
        self.assertIn("Feed hold is reported to stop the vacuum but not the router", done.meta()["limits"])

    def test_vacuum_outlet_is_switched_on_again_after_the_change(self):
        lines = [line.strip() for line in made().nc().decode().splitlines()]
        self.assertEqual(lines.count("M8"), 2)
        for i in [i for i, line in enumerate(lines) if line.startswith("M3")]:
            self.assertEqual(lines[i - 1], "M8")

    @OWN_SETTINGS
    def test_one_program_per_tool_with_the_stated_numbers(self):
        done = made(name="apart", numbers=(4, 11), per_tool=True)
        cases = [done.meta(part) for part in ("T4", "T11")]
        self.assertFalse((done.bench / "apartr1.mesh.gz").exists())
        for part, meta in zip(("T4", "T11"), cases):
            nc = done.nc(part)
            self.assertEqual(hashlib.sha256(nc).hexdigest(), meta["sha256"])
            self.assertEqual(nc.count(b"M6"), 1)
            self.assertIn(f"{part} M6".encode(), nc)
            self.assertEqual([s["label"].split()[0] for s in meta["stages"]], [part])
            self.assertFalse(any(e.startswith("BLOCKER") for e in meta["errors"]))
            self.assertTrue(any("Z zero set by hand" in x for x in meta["missing"]))
            self.assertTrue((done.bench / f"{meta['id']}.mesh.gz").is_file())
        self.assertNotEqual(cases[0]["sha256"], cases[1]["sha256"])
        self.assertGreater(cases[1]["stages"][0]["start"], cases[0]["stages"][0]["start"])

    def test_shank_strike_becomes_a_problem(self):
        """A blank much thicker than the model: the cutter goes deeper than its flute is long."""
        self.assertFalse([p for p in made().meta()["problems"] if "SHANK STRIKE" in p])
        meta = made(name="deep", stock=(0, -36, -36, 12, 36, 36), settings=Settings(stepdown_mm=8)).meta()
        self.assertEqual(meta["status"], "BLOCKED")
        for key in ("problems", "errors"):
            self.assertTrue(any("SHANK STRIKE" in text for text in meta[key]), key)
        self.assertTrue(meta["titleNote"].startswith("SHANK STRIKE"))

    def test_a_changed_nc_is_refused(self):
        root, arguments = prepare("changed")
        loop = subprocess.Popen([SERVER, *arguments], cwd=root, env=environment(root), stdout=subprocess.PIPE,
                                stderr=subprocess.PIPE, text=True)
        log = ""
        for line in loop.stderr:
            log += line
            if "moves tagged" in line:  # reviewed, and its remaining stock is being worked out
                with (root / "out/loop/changed/round-1/work/changedr1/changedr1.nc").open("a") as nc:
                    nc.write("(changed)\n")
        answer = loop.stdout.read()
        loop.stdout.close()
        loop.stderr.close()
        self.assertNotEqual(loop.wait(), 0, answer)
        self.assertIn("NC digest changed before", log + answer)


class Settings(dict):
    """Settings that functools.cache can keep a result for."""

    def __hash__(self):
        return hash(tuple(sorted(self.items())))


def slab_model():
    points, faces = slab(20, 20, -5, -2)
    return tuple(points), tuple(faces)


FLAT = {"mode": "planar", "stock": (0, 0, -5, 20, 20, 0)}

if __name__ == "__main__":
    unittest.main()
