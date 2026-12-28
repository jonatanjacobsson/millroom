"""The twisted table leg: the file is the generated one, all axes run inside the limits, and the wood that the cutter
leaves is the leg."""

import math
import unittest

import numpy as np

from tests import core, twisted_leg as part, validation

BUILT = core.binary().is_file() and core.SERVER.is_file()


def left_over(x, v):
    """How much wood stays on the flat side at x, v across it: under every place of the cutter in the last passes,
    straight out from the side. Below zero is a cut into the leg."""
    fine = [path for name, paths in part.runs() if name.endswith("FINE") for path in paths]
    p = np.array([[a + (b - a) * k / 4 for a, b in zip(q, r)] for path in fine for q, r in zip(path, path[1:]) for k in range(4)])
    p = p[abs(p[:, 0] - x) <= part.CUTTER / 2]
    a = np.radians(p[:, 3] - part.turn(x))
    h, out = part.half(x), 9.0
    # the line out from the side, turned with the bar: point (v, h + s) for s = 0 is on the side
    for s in np.arange(-0.6, 0.6, 0.01):
        y, z = v * np.cos(a) - (h + s) * np.sin(a), v * np.sin(a) + (h + s) * np.cos(a)
        if ((z >= p[:, 2]) & (np.hypot(p[:, 0] - x, y - p[:, 1]) <= part.CUTTER / 2)).any():
            return s
    return out


class Leg(unittest.TestCase):
    def test_the_file_is_the_generated_one(self):
        self.assertEqual(part.FILE.read_text(), part.program())

    def test_the_limits(self):
        for _, paths in part.runs():
            for path in paths:
                for p, q in zip(path, path[1:]):
                    t = part.minutes(p, q)
                    self.assertLessEqual(abs(q[3] - p[3]) / t, 1000)
                    self.assertLessEqual(math.dist(p[:3], q[:3]) / t, 2500)
                    self.assertLess(math.degrees(math.atan2(abs(q[2] - p[2]), abs(q[0] - p[0]))), 10)

    def test_the_sides_are_flat_and_not_cut_into(self):
        for x in range(100, 420, 23):
            for share in (-0.97, -0.6, -0.25, 0, 0.3, 0.7, 0.97):
                got = left_over(x, share * part.width(x))
                self.assertGreater(got, -0.03, (x, share))
                self.assertLess(got, 0.25, (x, share))

    @unittest.skipUnless(BUILT, "needs the musl build")
    def test_no_collision_and_the_server_shows_it(self):
        r = validation.run(part.program(), {**part.JOB, "start": [0, 0, 59]}, rotary=validation.rotary_unit())
        self.assertEqual(r["groups"], [])
        self.assertTrue(core.stock(part.JOB, part.program(), progressive=True)["animation"]["frames"])


if __name__ == "__main__":
    unittest.main()
