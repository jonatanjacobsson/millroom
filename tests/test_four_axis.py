"""The four-axis test part: the files are the generated ones, every cut moves all four axes, the times are right, and
the simulated bar has the groove where it should be."""

import math
import re
import unittest

import numpy as np

from tests import core, four_axis as part, validation

BUILT = core.binary().is_file() and core.SERVER.is_file()


def blocks(nc):
    """(line text, pose before, pose after) of every G93 move."""
    at, timed, out = dict.fromkeys("XYZA", 0.0), False, []
    for line in nc.splitlines():
        code = re.sub(r"\([^)]*\)", "", line)
        timed = (timed or "G93" in code) and "G94" not in code
        to = {**at, **{k: float(v) for k, v in re.findall(r"([XYZA])(-?[\d.]+)", code)}}
        if timed and code.startswith("G1 "):
            out.append((code, at, to))
        at = to
    return out


def counted(h=0.5, steps=4):
    """Removed mm3 without the core: turn a grid of points in the bar and drop those inside the cutter."""
    grid = np.arange(-part.RADIUS + h / 2, part.RADIUS, h)
    y, z = (v.ravel() for v in np.meshgrid(grid, grid))
    ring = (np.hypot(y, z) <= part.RADIUS) & (np.hypot(y, z) > part.RADIUS - 2 * part.DEPTH)
    y, z, x = y[ring], z[ring], np.arange(part.START - 5 + h / 2, part.END + 5, h)
    gone, r = np.zeros((len(x), len(y)), bool), part.CUTTER / 2
    for k in range(1, 5):
        for i in range(part.STEPS * steps):
            px, py, pz, a = part.pose((i + 0.5) / (part.STEPS * steps), k * part.STEPDOWN)
            c, s = math.cos(math.radians(a)), math.sin(math.radians(a))
            off, up = y * c - z * s - py, y * s + z * c
            hit = np.nonzero((up >= pz) & (abs(off) <= r))[0]
            near = np.nonzero(abs(x - px) <= r)[0]
            gone[near[:, None], hit] |= np.hypot(x[near, None] - px, off[hit]) <= r
    return gone.sum() * h**3


class Program(unittest.TestCase):
    def test_the_files_are_the_generated_ones(self):
        self.assertEqual((part.FOLDER / "groove.nc").read_text(), part.groove())
        self.assertEqual((part.FOLDER / "timing.nc").read_text(), part.timing())
        self.assertEqual((part.FOLDER / "a-axis.nc").read_text(), part.a_axis())
        self.assertEqual((part.FOLDER / "a-speed.nc").read_text(), part.a_speed())

    def test_every_cut_moves_all_four_axes_inside_the_limits(self):
        cuts = blocks(part.groove())
        self.assertEqual(len(cuts), 4 * part.STEPS)
        for code, a, b in cuts:
            self.assertTrue(all(abs(b[k] - a[k]) > 1e-4 for k in "XYA"), code)
            seconds = 60 / float(code.split("F")[1])
            self.assertLessEqual(abs(b["A"] - a["A"]) / seconds * 60, 1000, code)
            self.assertLessEqual(math.dist([a[k] for k in "XYZ"], [b[k] for k in "XYZ"]) / seconds * 60, part.SPEED * 1.01)
        self.assertGreater(sum(abs(b["Z"] - a["Z"]) > 1e-3 for _, a, b in cuts) / len(cuts), 0.9)  # it rests where the top of the bar is flat

    def test_it_never_goes_steeply_into_wood(self):
        for i in range(part.STEPS):
            p, q = part.pose(i / part.STEPS), part.pose((i + 1) / part.STEPS)
            deeper = (part.top(q[1]) - q[2]) - (part.top(p[1]) - p[2])
            way = math.hypot(math.dist(p[:2], q[:2]), math.radians(q[3] - p[3]) * part.RADIUS)
            self.assertLess(math.degrees(math.atan2(deeper, way)), 7)

    def test_the_air_test_of_a_stays_inside_its_box_and_the_limit_of_a(self):
        at, inverse = {"X": 0.0, "Y": 0.0, "Z": 20.0, "A": 0.0}, False
        for line in part.a_axis().splitlines():
            inverse = {"G93": True, "G94": False}.get(line, inverse)
            if not line.startswith("G1 "):
                continue
            new = {w[0]: float(w[1:]) for w in line.split()[1:]}
            f, to = new.pop("F"), {**at, **new}
            self.assertTrue(0 <= to["X"] <= 60 and 0 <= to["Y"] <= 8 and to["Z"] == 20, line)
            turn = abs(to["A"] - at["A"])
            self.assertLessEqual(turn * f if inverse else f, part.FAST * 1.001, line)
            at = to
        self.assertEqual((at["X"], at["A"]), (0, 0))

    def test_the_stopwatch_tells_the_readings_of_f_apart(self):
        t = sorted(v for k, v in part.times().items() if k != "G93")
        self.assertTrue(all(b - a > 2 for a, b in zip(t, t[1:])), t)


@unittest.skipUnless(BUILT, "needs the musl build")
class Simulated(unittest.TestCase):
    def test_no_collision_with_the_rotary_unit(self):
        r = validation.run(part.groove(), {**part.JOB, "start": [0, 0, 59]}, rotary=validation.rotary_unit(),
                           limits=validation.controller_limits())
        self.assertEqual(r["groups"], [])

    def test_the_server_takes_a_bar_with_zero_in_its_middle(self):
        report = core.analyze(part.JOB, core.read("machine.json"), part.groove())["report"]
        self.assertTrue(report["rotary"])
        self.assertEqual(report["status"], "BLOCKED")
        self.assertFalse([e for e in report["errors"] if "stock" in e or "reaches" in e], report["errors"])
        shown = core.stock(part.JOB, part.groove(), progressive=True)
        self.assertGreater(len(shown["animation"]["frames"]), 10)

    def test_only_a_program_that_turns_a_bar_may_have_zero_inside_the_wood(self):
        cfg = core.read("machine.json")
        still = "G21 G90 G17 G94\nG54\nT1 M6\nS18000 M3\nG0 Z50\nG0 X60 Y0 (A20)\nG1 Z24 F200\nG0 Z50\nM5\nM30\n"
        for job, nc in ((part.JOB, still), ({**part.JOB, "stock": [0, -25, -20, 180, 25, 25]}, part.groove())):
            with self.assertRaisesRegex(Exception, "Z0 must be the top"):
                core.analyze(job, cfg, nc)

    def test_the_groove_is_where_it_should_be(self):
        done = core.stock(part.JOB, part.groove())
        self.assertLess(abs(done["removedVolume"] / counted() - 1), 0.03)


if __name__ == "__main__":
    unittest.main()
