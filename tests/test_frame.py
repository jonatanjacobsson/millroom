"""The QCW frame under the board, the screws that hold it, and the rotary unit sunk into the bay to the right."""
import time
import unittest

from tests.core import analyze, api, run, folder

TOOL = {"name": "6 mm", "diameter": 6, "flute": 22, "stickout": 25, "shank": 6, "holder": 25, "rpm_limit": 24000, "center_cut": True}
HEAD = "G21 G90 G17 G40 G80 G94 G54\nG0 Z60\nS18000 M3\n"


def flat(source, **more):
    return {"material": "Plywood", "stock": [0, 0, -12, 1000, 600, 0], "tool": TOOL, "source": HEAD + source + "\nG0 Z60\nM5\nM30\n",
            "breakthrough_allowance_mm": 40, "frame": {"middle_x": 500, "front_y": -100}, **more}


def bar(source, **more):
    return {"material": "Pine", "stock": [0, -30, -30, 200, 30, 30], "tool": TOOL, "mount": "qcw_box",
            "source": HEAD + "G0 X0 Y-150 A0\n" + source + "\nG0 Z60\nM5\nM30\n", **more}


def checked(job):
    got = api("/api/validate", {"nc": job["source"], "job": job})
    while got["state"] in ("queued", "running"):
        time.sleep(0.05)
        got = api("/api/validate/" + got["id"])
    return {g["code"]: g for g in got["result"]["groups"]}


class Frame(unittest.TestCase):
    def errors(self, job):
        return [e for e in analyze(job, {})["report"]["errors"] if "eaches" in e or "wood" in e]

    def test_screws_and_cutter_stay_out_of_the_metal(self):
        good = flat("G0 X500 Y300\nG1 Z-12.5 F300", screws=[{"x": 500, "y": 200, "length": 25}])
        self.assertEqual(self.errors(good), [])
        self.assertIn("T-track", self.errors({**good, "screws": [{"x": 621, "y": 200, "length": 25}]})[0])
        self.assertIn("bearer", self.errors({**good, "screws": [{"x": 595, "y": 200, "length": 40}]})[0])
        self.assertIn("screw 1", self.errors({**good, "screws": [{"x": 505, "y": 300, "length": 25}]})[0])
        self.assertIn("T-track", self.errors(flat("G0 X621 Y300\nG1 Z-20 F300"))[0])

    def test_a_job_without_them_is_as_before(self):
        job = flat("G0 X500 Y300\nG1 Z-5 F300")
        del job["frame"]
        report = analyze(job, {})["report"]
        self.assertNotIn("frame", report)
        self.assertFalse([t for t in report["limitations"] if "frame" in t])


class Sunk(unittest.TestCase):
    def test_the_program_runs_along_y_and_is_judged_along_the_bar(self):
        out = analyze(bar("G0 Z35\nG1 Z28 F500\nG1 Y-50 A360 F800\nG1 X5"), {})
        self.assertEqual(out["report"]["mount"], "qcw_box")
        ends = [(m["end"]["X"], m["end"]["Y"]) for m in out["report"]["moves"] if m["end"].get("X") is not None and m["end"].get("Y") is not None]
        self.assertIn((150, 0), ends)
        self.assertEqual(ends[-1], (50, 5))
        self.assertIn("G1 Y-50 A360", out["source"])

    def test_the_box_and_the_table_are_in_the_way(self):
        self.assertEqual(checked(bar("G0 Z35\nG1 Z28 F500\nG1 Y-50 A360 F800")), {})
        # 130 mm to the right of the axis is the ear of the box, 17 mm over the axis; 200 mm is the table, 9 mm over it
        self.assertIn("flute_rotary_box", checked(bar("G0 X130\nG1 Z10 F500 A1")))
        self.assertIn("flute_table_edge", checked(bar("G0 X200\nG1 Z5 F500 A1")))
        self.assertEqual(checked(bar("G0 X200\nG1 Z15 F500 A1")), {})

    def test_the_plate_behind_the_router_is_behind_it_in_y(self):
        # 64 mm over the table is 73 over the axis: a bar of 75 mm radius meets it only where it lies behind the cutter
        thick = {"stock": [0, -75, -75, 200, 75, 75]}
        found = lambda y: checked(bar(f"G0 Z90\nG0 Y{y} A1\nG1 Z80 F500", **thick)).get("z_plate_stock", {}).get("severity")
        self.assertEqual(found(-190), "collision")
        self.assertNotEqual(found(-20), "collision")

    def test_what_is_not_a_bar_or_not_a_mount_is_refused(self):
        with self.assertRaisesRegex(Exception, "mount"):
            analyze(bar("G1 Z20 F500 A1", mount="box"), {})
        with self.assertRaisesRegex(Exception, "bar"):
            analyze({**flat("G1 X1 F300"), "mount": "qcw_box"}, {})

    def test_a_program_along_x_is_turned_by_the_command(self):
        made = folder()
        (made / "x.nc").write_text("G0 X10 Y-2 A90\n")
        run("along-y", "--nc", made / "x.nc", "--out", made / "y.nc")
        self.assertEqual((made / "y.nc").read_text(), "G0 Y-10 X-2 A90\n")


if __name__ == "__main__":
    unittest.main()
