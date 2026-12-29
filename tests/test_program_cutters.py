"""A program that changes cutter: every line is judged, drawn and taken away by the cutter that cuts it."""
import json
import math
import unittest

from tests.core import Server, analyze, api, golden, read, stock, validated

SIX = {"name": "Six", "diameter": 6, "flute": 22, "shank": 6, "stickout": 30, "holder": 25, "rpm_limit": 24000, "center_cut": True}
THREE = {**SIX, "name": "Three", "diameter": 3, "shank": 3, "flute": 8, "rpm_limit": 12000, "center_cut": False}
BALL = {**SIX, "name": "Ball", "shape": "tapered_ball", "tip_radius": 0.5, "angle_deg": 5, "diameter": 4, "shank": 6}
BULL = {**{k: v for k, v in SIX.items() if k not in ("diameter", "flute", "shank")}, "name": "Bull", "shape": "bull", "DC": 6, "APMX": 22, "DCONMS": 6, "RE": 1}
VEE = {**SIX, "name": "V", "shape": "vee", "diameter": 12.7, "included_angle_deg": 60, "flute": 11, "center_cut": False}
# T1 a slot at y 20, T2 one at y 40, both 60 mm long and 5 mm deep, 10 mm into the wood at x 80 to 90 with T2
TWO = """G90 G21 G17
G94
G0 Z15
T1 M6
M3 S18000
G0 X20 Y20
G1 Z-5 F300
G1 X80 F1000
G0 Z15
T2 (fetched only)
G0 X20 Y50
G1 Z-1 F300
G1 X80 F1000
G0 Z15
M5
M6
M3
G0 X20 Y40
G1 Z-5 F300
G1 X80 F1000
G1 Z-10 F300
G1 X90 F1000
G0 Z15
M5
M30
"""


def job(source=TWO, tools=None, **more):
    return {"brief": "Two cutters", "material": "Pine", "stock": [0, 0, -13, 100, 60, 0], "fixtures": [], "source": source,
            "tool": dict(SIX), "tools": {"1": dict(SIX), "2": dict(THREE)} if tools is None else tools, **more}


def said(errors, text):
    return [int(e[1:].split()[0]) for e in errors if text in e]


def area(result):
    return result["removedVolume"]


class Cutters(unittest.TestCase):
    def errors(self, j):
        return analyze(j, {})["report"]["errors"]

    def test_each_line_with_its_cutter(self):
        e = self.errors(job())
        self.assertEqual(said(e, "Descending cut"), [19, 21])
        self.assertEqual(set(said(e, "Unfluted shank")), {21, 22, 23})
        # 18000 is still on when the 12000 cutter starts to cut
        self.assertEqual(said(e, "RPM limit"), [19])
        report = analyze(job(), {})["report"]
        self.assertEqual([(c["number"], c["line"]) for c in report["cutters"]], [(1, 4), (2, 16)])
        self.assertEqual({m["diameter"] for m in report["moves"] if m["line"] < 16}, {6})
        self.assertEqual({m["diameter"] for m in report["moves"] if m["line"] > 16}, {3})

    def test_a_cutter_without_sizes_is_a_finding(self):
        e = self.errors(job(tools={"1": SIX}))
        self.assertEqual(said(e, "Cutter T2 has no sizes"), [16])
        with self.assertRaisesRegex(ValueError, "Cutter T2 · Incomplete tool setup · tool.holder"):
            self.errors(job(tools={"1": SIX, "2": {**THREE, "holder": None}}))

    def test_stock_says_which_cutter_has_no_sizes(self):
        known, unknown = stock(job(), TWO), stock(job(tools={"1": SIX}), TWO)
        self.assertNotIn("missing", known)
        self.assertEqual(unknown["missing"], ["tools.2"])
        self.assertTrue([t for t in unknown["limitations"] if "Cutter T2 has no sizes" in t])
        self.assertEqual({m.get("no_sizes") for m in analyze(job(tools={"1": SIX}), {})["report"]["moves"] if m["line"] > 16}, {2})
        self.assertFalse([m for m in analyze(job(), {})["report"]["moves"] if "no_sizes" in m])
        # one cutter in the program, and the job lists another number only
        one = TWO.replace("T1 M6", "T7 M6").replace("\nM6\n", "\n")
        other = {k: v for k, v in job(one, tools={"1": SIX}).items() if k != "tool"}
        self.assertEqual(stock(other, one)["missing"], ["tools.7"])

    def test_the_job_cutter_does_not_stand_in_for_a_number_without_sizes(self):
        """job.tool is the first cutter, but not when job.tools has it under another number."""
        three = TWO.replace("T1 M6", "T3 M6")
        self.assertEqual(said(self.errors(job(three)), "Cutter T3 has no sizes"), [4])
        self.assertEqual(stock(job(three), three)["missing"], ["tools.3"])
        self.assertEqual(self.errors(job(three, {"2": THREE})), [e.replace("T1", "T3") for e in self.errors(job())])
        # the collision check leaves such a number out in place of taking job.tool for it
        checked = validated(TWO, job(tools={"2": THREE}, tool=THREE))["result"]
        self.assertTrue([g for g in checked["not_checked"] if "T1" in json.dumps(g)], checked["not_checked"])

    def test_flat_then_ball(self):
        """T1 is a 6 mm flat cutter, T2 a 6 mm ball: only the slot of T2 has a round floor."""
        ball = {**SIX, "name": "Ball 6", "shape": "ball", "center_cut": False, "flute": 12}
        both = {"1": SIX, "2": ball}
        listed = [{"number": n, **t} for n, t in ((2, ball), (1, SIX))]
        flat, mixed = stock(job(tools={"1": SIX, "2": SIX}), TWO), stock(job(tools=both), TWO)
        # what a ball leaves standing beside its tip: a prism along the slot, and a ring at the two ends
        corner = 2 * 3 * 3 - math.pi * 3 * 3 / 2
        ends = math.pi * 3 ** 2 * 3 - 2 / 3 * math.pi * 3 ** 3
        # T2 also ends the 10 mm deep part, where the half round start is 5 mm above the deep floor
        left = area(flat) - area(mixed)
        self.assertGreater(left, corner * 70 + ends)
        self.assertLess(left, corner * 85 + 2 * ends)
        self.assertAlmostEqual(area(stock(job(tools=listed), TWO)), area(mixed), places=6)
        self.assertEqual(self.errors(job(tools=listed)), self.errors(job(tools=both)))
        e = self.errors(job(tools={"1": SIX, "2": {**ball, "flute": 8}}))
        self.assertEqual(said(e, "Descending cut"), [19, 21])
        self.assertEqual(set(said(e, "Unfluted shank")), {21, 22, 23})

    def test_one_cutter_with_another_number(self):
        source = TWO.replace("T1 M6", "T7 M6").replace("\nM6\n", "\n")
        listed = analyze(job(source, [{"number": 7, **THREE}], tool=THREE), {})
        self.assertNotIn("tools", listed["job"])
        self.assertEqual(listed["report"]["errors"], self.errors({**job(source), "tool": THREE, "tools": {}}))
        # the collision check is told the number too: without it the cutter would have no sizes there
        checked = validated(source, listed["job"])["result"]
        self.assertFalse([g for g in checked["not_checked"] if "T7" in json.dumps(g)], checked["not_checked"])
        self.assertTrue(checked["groups"])

    def test_remaining_stock(self):
        def slot(length, d, depth):
            return (length * d + math.pi * d * d / 4) * depth

        long = {"1": SIX, "2": {**THREE, "flute": 12}}  # what is deeper than the flute is left standing
        flat = stock(job(tools=long), TWO)
        by_hand = slot(60, 6, 5) + slot(60, 6, 1)  # T1
        by_hand += slot(70, 3, 5) + slot(10, 3, 5)  # T2: the last 10 mm twice as deep
        self.assertAlmostEqual(area(flat), by_hand, delta=0.02 * by_hand)
        one = stock({k: v for k, v in job().items() if k != "tools"}, TWO)
        self.assertGreater(area(one), area(flat) + 500)
        ball = stock(job(tools={"1": SIX, "2": BALL}), TWO)
        self.assertLess(area(ball), area(flat))

    def test_a_later_step_knows_both_slots(self):
        server = Server()
        self.addCleanup(server.stop)
        server.api("/api/series", {"job": job(), "number": 88})
        self.assertEqual([t["name"] for t in server.api("/api/series")["series"][0]["steps"][0]["tools"]], ["Six", "Three"])

        def later(x, y):
            return {**job(f"G90 G21 G17\nG94\nG0 Z15\nM3 S9000\nG0 X{x} Y{y}\nG1 Z-4 F300\nG0 Z15\nM5\nM30\n"), "tools": {}, "tool": THREE,
                    "series": {"number": 88, "step": 2}}

        def problems(j):
            return server.api("/api/review", j)["report"]["series"]["problems"]

        def cut(j):
            return server.api("/api/stock", {"job": j, "source": j["source"]})

        self.assertEqual(problems(later(50, 40)), [])
        hole = math.pi * 1.5 ** 2 * 4
        # both slots are open, the first 6 mm wide and the second 3 mm: beside the second there is wood
        for x, y, removed in ((50, 40, 0), (50, 20, 0), (50, 21.4, 0), (50, 44, hole)):
            out = cut(later(x, y))
            self.assertEqual(out["before"], ["088-01-two-cutters"])
            self.assertAlmostEqual(out["removedVolume"], removed, delta=1.5, msg=(x, y))
        (server.root / "out/series/088/01.json").write_text(json.dumps(job(tools={"1": SIX}, series={"number": 88, "step": 1})))
        self.assertRegex(problems(later(50, 40))[0], "its cutter T2 has no sizes")

    def test_shapes_and_iso_codes_in_a_program_with_several_cutters(self):
        cfg = read("machine.json")
        stated = job(tools={"1": BULL, "2": VEE})
        out = analyze(stated, cfg)
        first, second = out["job"]["tools"]["1"], out["job"]["tools"]["2"]
        self.assertEqual((first["diameter"], first["flute"], first["tip"], first["corner_radius"]), (6, 22, "bull", 1))
        self.assertEqual(second["tip"], "vee")
        # a pointed V goes straight down without cutting at its centre; the straight one does not
        self.assertEqual(said(out["report"]["errors"], "Descending cut"), [])
        self.assertTrue(said(analyze(job(), cfg)["report"]["errors"], "Descending cut"))
        # sent to the collision check as stated, a V is a V: it reaches the board's full depth only at its point
        def check(tools):
            return validated(TWO, job(tools=tools))["result"]
        stated_check, worked_out = check({"1": BULL, "2": VEE}), check(out["job"]["tools"])
        for key in ("result", "groups", "checked"):
            self.assertEqual(stated_check[key], worked_out[key], key)
        cut = stock(stated, TWO)
        self.assertLess(area(cut), area(stock(job(tools={"1": SIX, "2": {**THREE, "diameter": 12.7, "flute": 12}}), TWO)))

    def test_fitted_by_m6(self):
        """A T word alone fetches, M6 fits. In a comment neither counts, and T with M6 on one line is that cutter."""
        source = "G21 G90 G17\n(T9 M6)\nT3\nG0 X1 ; T4 M6\nM60\nM06\nT05M6\nM30\n"
        five = {**THREE, "name": "Five"}
        report = analyze(job(source, {"3": THREE, "5": five}), {})["report"]
        self.assertEqual([(c["number"], c["line"]) for c in report["cutters"]], [(3, 6), (5, 7)])
        errors = analyze(job(source, {"1": SIX}), {})["report"]["errors"]
        self.assertEqual(said(errors, "Cutter T5 has no sizes"), [7])
        self.assertFalse([e for e in errors if "T9" in e or "T4" in e])

    def test_the_answers_as_recorded(self):
        """Six jobs as they were answered when the Python program still gave the same answers."""
        cfg = read("machine.json")
        seven = TWO.replace("T1 M6", "T7 M6").replace("\nM6\n", "\n")
        jobs = {"two": job(), "one without sizes": job(tools={"1": SIX}), "as a list": job(tools=[{"number": 1, **SIX}, {"number": 2, **BALL}]),
                "number seven": job(seven, {"7": THREE}), "iso": job(tools={"1": BULL, "2": VEE}),
                "no tool": {k: v for k, v in job().items() if k != "tool"}}
        answers = {}
        for name, j in jobs.items():
            out, cut = analyze(j, cfg), stock(j, j["source"])
            answers[name] = {
                "job": out["job"], "stock": {key: cut[key] for key in ("remainingVolume", "removedVolume", "limitations", "before", "mesh")},
                "report": {key: out["report"].get(key) for key in ("errors", "missing", "moves", "limitations", "status", "revision", "findings", "cutters")}}
        golden(self, "program_cutters", answers)
        bad = job(tools={"1": SIX, "2": {**THREE, "holder": None}})
        with self.assertRaisesRegex(ValueError, "^Cutter T2 · Incomplete tool setup · tool.holder$"):
            api("/api/review", bad)


if __name__ == "__main__":
    unittest.main()
