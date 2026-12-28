"""When the carver moves X, Y, Z and A together: on a part that twists, where it is faster, and nowhere else."""
import math
import unittest

from tests.test_rust_carve import (BALL35, FLAT6, carve, cylinder_x, excess, finishing_rows, fix_winding, gouge,
                                   request, samples_of)

LIMITS = {"x": 10160, "y": 10160, "z": 7620, "a": 1000}
START, END = 20.0, 80.0


def square_bar(turn, off=0.0, half=9.0, rows=120, around=64):
    """A square bar from START to END; `turn` degrees in all, its middle `off` mm beside the axis at half length."""
    pos, idx = [], []
    for i in range(rows + 1):
        part = i / rows
        s, c = math.sin(-math.radians(turn * part)), math.cos(-math.radians(turn * part))
        for j in range(around):
            t = 2 * math.pi * (j + 0.5) / around
            r = half / max(abs(math.cos(t)), abs(math.sin(t)))
            y, z = r * math.cos(t) + off * math.sin(math.pi * part), r * math.sin(t)
            pos += [START + (END - START) * part, y * c - z * s, y * s + z * c]
    for i in range(rows):
        for j in range(around):
            k = (j + 1) % around
            a, b, c, d = i * around + j, i * around + k, (i + 1) * around + k, (i + 1) * around + j
            idx += [a, b, c, a, c, d]
    first, last, middle = 0, rows * around, len(pos) // 3
    pos += [START, 0, 0, END, 0, 0]
    for j in range(around):
        k = (j + 1) % around
        idx += [middle, first + k, first + j, middle + 1, last + j, last + k]
    return fix_winding({"positions": pos, "indices": idx})


def ask(mesh, tool=FLAT6, **more):
    ends = [{"x": [-20, START], "a_deg": [0, 360], "reason": "end"}, {"x": [END, 120], "a_deg": [0, 360], "reason": "end"}]
    return request("rotary", mesh, [0, -16, -16, 100, 16, 16], [tool], **{
        "stepdown_mm": [3.0], "scallop_mm": 0.15, "tolerance_mm": 0.1, "feed_mm_min": 1800, "plunge_mm_min": 300,
        "clearance_mm": 5, "max_feed": LIMITS, "avoid_regions": ends, **more})


def together(result, axes):
    """Cutting moves that move all of `axes` (columns of a path row)."""
    path = result["path"]
    return sum(not q[1] and all(abs(q[k] - p[k]) > 1e-6 for k in axes) for p, q in zip(path, path[1:]))


class FourAxisChoiceTests(unittest.TestCase):
    def test_a_part_that_twists_beside_the_axis_moves_y_with_a(self):
        req = ask(square_bar(120, off=3.0))
        got = carve(req)
        said = got["stats"]["four_axis"]
        self.assertEqual("follow", said["chosen"], said)
        self.assertLess(said["follow_minutes"], 0.5 * said["usual_minutes"])
        self.assertAlmostEqual(120, said["part_turns_deg"], delta=4)
        self.assertGreater(together(got, (2, 3, 4, 5)), 200)
        self.assertTrue([text for text in got["limitations"] if "X, Y, Z and A move together" in text])
        # Independent of the planner: the cutter against the mesh at every place of the path.
        tools = {FLAT6["number"]: FLAT6}
        self.assertLessEqual(gouge(req["model"], samples_of(got["path"], tools, step=0.5), tools), 0.103)
        fin = [s for _, rows in finishing_rows(got) for s in samples_of(rows, tools, step=0.3, limit=10**6)]
        # The ends stay uncut, so not all of the surface.
        left = sorted(excess(req["model"], fin, tools, "rotary"))
        self.assertGreater(len(left), 1000)
        self.assertLess(left[len(left) * 9 // 10], 0.25)

    def test_a_ball_gains_nothing_from_a_level_side(self):
        said = carve(ask(square_bar(120, off=3.0), BALL35))["stats"]["four_axis"]
        self.assertEqual("usual", said["chosen"], said)

    def test_parts_that_do_not_twist_keep_the_usual_way(self):
        for name, mesh in (("square", square_bar(0)), ("beside the axis", square_bar(0, off=3.0)),
                           ("round", cylinder_x(10, START, END))):
            with self.subTest(name):
                got = carve(ask(mesh))
                self.assertNotIn("four_axis", got["stats"])
                self.assertFalse([op["name"] for op in got["ops"] if "follow" in op["name"]])
                self.assertEqual(0, together(got, (3, 5)))

    def test_the_a_limit_decides(self):
        """A fast A makes the usual way as good, and the choice says both times."""
        mesh = square_bar(30, half=9.0)
        slow, fast = carve(ask(mesh)), carve(ask(mesh, max_feed={**LIMITS, "a": 1e6}))
        gain = [r["stats"]["four_axis"]["usual_minutes"] / r["stats"]["four_axis"]["follow_minutes"] for r in (slow, fast)]
        self.assertGreater(gain[0], gain[1])
        for r in (slow, fast):
            said = r["stats"]["four_axis"]
            self.assertEqual(said["chosen"] == "follow", said["follow_minutes"] < 0.9 * said["usual_minutes"], said)

    def test_without_an_a_limit_the_usual_way_stays(self):
        said = carve(ask(square_bar(60), max_feed=None))["stats"]["four_axis"]
        self.assertEqual("usual", said["chosen"])
        self.assertIn("speed limit of A", said["why"])

    def test_it_can_be_turned_off(self):
        got = carve(ask(square_bar(120), follow="off"))
        self.assertFalse([op["name"] for op in got["ops"] if "follow" in op["name"]])
        with self.assertRaisesRegex(ValueError, "follow"):
            carve(ask(square_bar(120), follow="maybe"))


if __name__ == "__main__":
    unittest.main()
