"""Jobs in a series: names, what earlier steps cut, also from the other side of the board."""
import base64
import json
import subprocess
import unittest
import urllib.error
import urllib.request

from tests.core import ROOT, Server, validated

TOOL = {"name": "6 mm", "diameter": 6, "flute": 22, "shank": 6, "stickout": 30, "holder": 25, "rpm_limit": 24000, "center_cut": False}
HEAD = "G90 G21 G17\nG94\nG0 Z15\nM3 S18000\n"
END = "G0 Z15\nM5\nM30\n"


def job(body, **more):
    return {"brief": "Test part", "material": "Plywood", "stock": [0, 0, 0, 100, 60, 13], "fixtures": [], "tool": dict(TOOL),
            "breakthrough_allowance_mm": 0.5, "source": HEAD + body + END, **more}


# a slot along X at y = 20, x 20 to 80, right through
SLOT = "G0 X20 Y20\nG1 X80 Z6 F1000\nG1 X20 Z0 F1000\nG1 X80 F1000\n"
# straight down in the open slot, and at y = 40 where there is wood
DOWN = "G0 X50 Y{y}\nG1 Z2 F300\nG1 X60 F1000\n"


# a bar with a smaller end in the chuck, and a flat cut on one side of it at x 60 to 80, 10 deep
BAR = {"stock": [0, -25, -25, 120, 25, 25], "section": {"width": 40, "height": 30, "tenon": {"width": 24, "height": 20, "length": 40}}}
FLAT = "G0 X60 Y0 A{a}\nG0 Z17\nG1 X80 Z12 F800\nG1 X60 Z8.5\nG1 X80 Z5\nG1 X60\nG1 A{b} F500\nG1 X80 F800\n"


def bar(body, **more):
    j = job(body, **{**BAR, **more})
    return {**j, "source": j["source"].replace("G0 Z15", "G0 Z60")}


class Series(unittest.TestCase):
    def setUp(self):
        self.server = Server()
        self.addCleanup(self.server.stop)
        self.base = self.server.root / "out/series"

    def save(self, data):
        return self.server.api("/api/series", data)

    def listing(self):
        return self.server.api("/api/series")

    def stock(self, j):
        return self.server.api("/api/stock", {"job": j, "source": j["source"]})

    def report(self, j):
        return self.server.api("/api/review", j)["report"]

    def test_numbers_and_names(self):
        first = self.save({"job": job(SLOT), "name": "Drakens vingar å", "number": 88})
        self.assertEqual(first["file"], "088-01-drakens-vingar-a.nc")
        self.assertEqual(self.save({"job": job(DOWN.format(y=20)), "number": 88})["file"], "088-02-test-part.nc")
        self.assertEqual(self.listing()["next"], 89)
        self.assertEqual([s["step"] for s in self.listing()["series"][0]["steps"]], [1, 2])
        with self.assertRaisesRegex(ValueError, "already has a step 01"):
            self.save({"job": job(DOWN.format(y=20)), "number": 88, "step": 1})
        self.save({"job": job(DOWN.format(y=20)), "number": 88, "step": 1, "replace": True})
        self.assertEqual(len(list((self.base / "088").glob("*.old"))), 1)
        self.assertEqual(self.server.api("/api/series/88/2")["series"]["step"], 2)
        for bad in ({"number": 1000, "step": 1}, {"number": 1, "step": 0}, {"number": 1, "step": 1, "turned": "z"}, {"number": True, "step": 1}):
            with self.assertRaises(ValueError):
                self.report(job(SLOT, series=bad))
        with self.assertRaises(ValueError):
            self.server.api("/api/series/../x")

    def test_a_board_says_what_it_belongs_to(self):
        saved = self.save({"job": job(SLOT), "number": 88, "project": " Åttaboll ", "board": "Halvor"})
        self.assertEqual((saved["project"], saved["board"]), ("Åttaboll", "Halvor"))
        self.assertNotIn("project", saved["job"]["series"])
        program = (self.base / "088/01.json").read_bytes()
        self.save({"job": job(DOWN.format(y=20)), "number": 88})  # a later step keeps the names
        self.save({"number": 88, "board": "Halves"})
        row = self.listing()["series"][0]
        self.assertEqual((row["project"], row["board"], len(row["steps"])), ("Åttaboll", "Halves", 2))
        self.assertEqual((self.base / "088/01.json").read_bytes(), program)
        for bad in ({"number": 89, "project": "x"}, {"number": 88}, {"number": 88, "project": " "}, {"number": 88, "board": "x" * 61}, {"number": 88, "board": 3}):
            with self.assertRaises(ValueError):
                self.save(bad)

    def test_the_example_is_three_jobs_that_are_nowhere_else(self):
        row = self.server.api("/api/series/example")
        self.assertEqual([s["file"] for s in row["steps"]], ["000-01-logo.nc", "000-02-text.nc", "000-03-outline.nc"])
        self.assertEqual(self.listing()["series"], [])
        for step, before in ((1, []), (2, ["000-01-logo"]), (3, ["000-01-logo", "000-02-text"])):
            example = self.server.api(f"/api/series/0/{step}")
            self.assertIs(example["synthetic"], True)
            result = self.server.api("/api/review", example)
            self.assertEqual([b["name"] for b in result["report"]["series"]["before"]], before)
            self.assertEqual(result["report"]["errors"], ["Selected tool not confirmed against machine profile"])
            asked = {key: example[key] for key in ("stock", "series", "synthetic")}  # what the page sends to draw the board
            self.assertEqual(bool(self.server.api("/api/stock", {"earlier": True, "job": asked})["cuts"]), bool(before))
            self.assertNotIn("M6", result["source"])  # one cutter in each: no tool changer needed
        self.assertEqual(self.save({"job": example})["file"], "001-03-outline.nc")  # saved, it is a board like any other
        with self.assertRaises(ValueError):
            self.server.api("/api/series/0/4")
        with self.assertRaises(ValueError):
            self.report(job(SLOT, series={"number": 0, "step": 1}))

    def picture(self, path):
        with urllib.request.urlopen(self.server.url + "/api/series/" + path, timeout=30) as reply:
            return reply.headers["Content-Type"], reply.read()

    def test_pictures(self):
        self.save({"job": job(SLOT), "number": 88, "step": 1})
        kind, slot = self.picture("88/1.png")
        self.assertEqual((kind, slot[:8]), ("image/png", b"\x89PNG\r\n\x1a\n"))
        self.save({"job": job(DOWN.format(y=20)), "number": 88, "step": 2})
        second = self.picture("88/2.png")[1]
        self.assertNotEqual(second, slot)
        self.assertEqual(self.picture("88/2.png")[1], second)
        # the first step is cut away in the picture of the second, so a new first step gives a new picture
        self.save({"job": job(DOWN.format(y=35)), "number": 88, "step": 1, "replace": True})
        self.assertNotEqual(self.picture("88/2.png")[1], second)
        text = base64.b64encode(slot).decode()
        name = self.save({"number": 88, "picture": text})["picture"]
        self.assertEqual(self.listing()["series"][0]["picture"], name)
        self.assertEqual(self.picture(f"88/{name}"), ("image/png", slot))
        for bad in ("88/3.png", "89/1.png", "88/about.json", "88/product-00000000.png", "88/..%2f88%2f01.json"):
            with self.assertRaises(urllib.error.HTTPError):
                self.picture(bad)
        for bad in ("", "!", base64.b64encode(b"<svg/>").decode(), 3):
            with self.assertRaises(ValueError):
                self.save({"number": 88, "picture": bad})

    def second(self, y, **s):
        return job(DOWN.format(y=y), series={"number": 88, "step": 2, **s})

    def plunges(self, j):
        return [g for g in validated(j["source"], j, self.server)["result"]["groups"] if g["severity"] in ("collision", "process") and "plunge" in json.dumps(g)]

    def test_wood_already_cut_away(self):
        alone = self.plunges(job(DOWN.format(y=20)))
        self.assertTrue(alone)
        self.save({"job": job(SLOT), "number": 88})
        self.assertFalse(self.plunges(self.second(20)))
        self.assertTrue(self.plunges(self.second(40)))
        report = self.report(self.second(20))
        self.assertEqual(report["series"]["before"][0]["name"], "088-01-test-part")
        self.assertFalse([e for e in report["errors"] if "Descending" in e])

    def test_a_bar_that_stays_in_the_chuck(self):
        first, down = bar(FLAT.format(a=90, b=95)), "G0 X70 Y0 A{a}\nG0 Z5.5\nG1 Z5.2 F300\nG1 X75 F800\n"
        second = lambda a, **s: bar(down.format(a=a), series={"number": 88, "step": 2, **s})
        rapids = lambda j: [g for g in validated(j["source"], j, self.server)["result"]["groups"] if "rapid" in json.dumps(g)]
        self.assertTrue(rapids(bar(down.format(a=90))))
        self.save({"job": first, "number": 88})
        self.assertFalse(rapids(second(90)))
        self.assertTrue(rapids(second(270)))
        self.assertEqual(self.report(second(90))["series"]["before"][0]["name"], "088-01-test-part")
        out, alone = self.stock(second(90)), self.stock(first)
        whole = 40 * 30 * 80 + 24 * 20 * 40
        self.assertAlmostEqual(alone["initialVolume"], whole, delta=1)
        self.assertAlmostEqual(out["initialVolume"], alone["remainingVolume"], delta=whole * 0.002)
        self.assertLess(alone["remainingVolume"], whole - 1000)
        other = second(90)
        other["section"] = {"width": 40, "height": 30}
        for j in (second(90, turned="x"), other):
            self.assertTrue([e for e in self.report(j)["errors"] if "not taken out of the bar" in e])
        self.assertEqual(self.earlier(second(90))["cuts"], [])
        # the browser sends 40 where the saved step has 40.0
        decimals = second(90)
        decimals["section"] = {"width": 40.0, "height": 30.0, "tenon": {"width": 24.0, "height": 20.0, "length": 40.0}}
        self.assertFalse([e for e in self.report(decimals)["errors"] if "not taken out of the bar" in e])

    def test_a_bar_gets_its_pictures(self):
        self.save({"job": bar(FLAT.format(a=0, b=5)), "number": 88})
        second = bar(FLAT.format(a=180, b=185), series={"number": 88, "step": 2})
        self.save({"job": second, "number": 88, "step": 2})
        one, two = self.picture("88/1.png"), self.picture("88/2.png")
        self.assertEqual((one[0], one[1][:8]), ("image/png", b"\x89PNG\r\n\x1a\n"))
        self.assertNotEqual(one[1], two[1])
        self.assertEqual(self.listing()["series"][0]["steps"][0]["section"], BAR["section"])

    def test_the_jaws_stand_on_the_tenon(self):
        # beside the tenon the cutter may go down where a bar of full size would be, but not into the jaws
        near = lambda x: bar(f"G0 X{x} Y0 A0\nG0 Z12\nG1 X{x + 3} F800\n")
        hits = lambda j: [g for g in validated(j["source"], j, self.server)["result"]["groups"] if g["severity"] == "collision"]
        self.assertFalse([g for g in hits(near(34)) if "stock" in json.dumps(g)])
        self.assertTrue([g for g in hits(near(38)) if "stock" in json.dumps(g)])
        full = near(34)
        full["section"] = {"width": 40, "height": 30}
        self.assertTrue([g for g in hits(full) if "stock" in json.dumps(g)])

    def test_turned_board(self):
        self.save({"job": job(SLOT), "number": 88})
        # turned over around X the slot is at y = 40, around Y it stays at y = 20
        self.assertFalse(self.plunges(self.second(40, turned="x")))
        self.assertTrue(self.plunges(self.second(20, turned="x")))
        self.assertFalse(self.plunges(self.second(20, turned="y")))
        # a third step turned back sees the first face again
        self.save({"job": self.second(40, turned="x"), "number": 88})
        third = job(DOWN.format(y=20), series={"number": 88, "step": 3, "turned": "x"})
        self.assertEqual([b["other_side"] for b in self.report(third)["series"]["before"]], [False, True])
        self.assertFalse(self.plunges(third))

    def test_a_pocket_from_the_other_side_is_left_as_wood_and_said(self):
        pocket = "G0 X20 Y20\nG1 X80 Z6 F1000\n"
        self.save({"job": job(pocket), "number": 88})
        out = self.stock(self.second(40, turned="x"))
        self.assertEqual(out["initialVolume"], 100 * 60 * 13)
        for limits in (out["limitations"], self.report(self.second(40, turned="x"))["limitations"]):
            self.assertTrue([v for v in limits if v.startswith("Pockets cut from the other side are not taken out")], limits)
        self.assertTrue(self.plunges(self.second(40, turned="x")))

    def test_missing_or_other_board_is_a_finding(self):
        report = self.report(self.second(20))
        self.assertTrue([e for e in report["errors"] if "Step 01 of series 088 is not saved" in e])
        self.assertTrue([e for e in report["errors"] if "Descending" in e])
        other = job(SLOT)
        other["stock"] = [0, 0, 0, 200, 60, 13]
        self.save({"job": other, "number": 88})
        self.assertIn("another stock size", " ".join(self.report(self.second(20))["series"]["problems"]))

    def test_zero_may_move_between_steps(self):
        self.save({"job": job(SLOT), "number": 88})
        slot = self.stock(self.second(20))["initialVolume"]
        for y, wood in ((-10, False), (20, True)):
            body = f"G0 X0 Y{y}\nG1 Z-11 F300\nG1 X10 F1000\n"
            moved = job(body, stock=[-50, -30, -13, 50, 30, 0], series={"number": 88, "step": 2})
            self.assertEqual(bool(self.plunges(moved)), wood, y)
            self.assertAlmostEqual(self.stock(moved)["initialVolume"], slot, delta=1)

    def test_remaining_stock_starts_from_the_cut_board(self):
        self.save({"job": job(SLOT), "number": 88})
        out = self.stock(self.second(40))
        slot = (60 * 6 + 3.14159 * 9) * 13
        self.assertAlmostEqual(out["initialVolume"], 100 * 60 * 13 - slot, delta=slot * 0.05)
        self.assertLess(out["remainingVolume"], out["initialVolume"])
        self.assertEqual(out["before"], ["088-01-test-part"])
        self.assertGreater(len(out["checkpoints"][0]["mesh"]["indices"]), 36)

    def browser(self, j):
        """Volumes before and after, as the finished part in the browser has them."""
        given = {"report": self.report(j), "job": j, "cuts": self.earlier(j)["cuts"]}
        script = """
            import { segments } from "./web/toolpath.mjs";
            import { finishPart, packProgram } from "./web/finish.mjs";
            import { readFileSync } from "node:fs";
            const { report, job, cuts } = JSON.parse(readFileSync(0));
            const part = finishPart({ stock: job.stock, program: packProgram(segments(report), () => job.tool), earlier: cuts });
            console.log(JSON.stringify([part.initialVolume, part.remainingVolume]));"""
        run = subprocess.run(["node", "--input-type=module", "-e", script], input=json.dumps(given), capture_output=True, text=True, cwd=ROOT, timeout=60)
        self.assertEqual(run.returncode, 0, run.stderr)
        return json.loads(run.stdout)

    def earlier(self, j):
        return self.server.api("/api/stock", {"earlier": True, "job": {"stock": j["stock"], "series": j["series"]}})

    def test_the_browser_leaves_the_same_wood(self):
        self.save({"job": job(SLOT), "number": 88})
        moved = job("G0 X0 Y20\nG1 Z-11 F300\nG1 X10 F1000\n", stock=[-50, -30, -13, 50, 30, 0], series={"number": 88, "step": 2})
        for name, j in (("same side", self.second(40)), ("turned around x", self.second(20, turned="x")),
                        ("turned around y", self.second(40, turned="y")), ("zero moved", moved)):
            with self.subTest(case=name):
                server, (before, after) = self.stock(j), self.browser(j)
                self.assertAlmostEqual(before, server["initialVolume"], delta=0.01 * server["initialVolume"])
                self.assertAlmostEqual(after, server["remainingVolume"], delta=0.01 * server["remainingVolume"])
                self.assertAlmostEqual(before - after, server["removedVolume"], delta=0.03 * server["removedVolume"])

    def test_earlier_cuts_come_without_a_model(self):
        self.save({"job": job(SLOT), "number": 88})
        out = self.earlier(self.second(40))
        self.assertEqual((out["before"], len(out["cuts"]), out["limitations"]), (["088-01-test-part"], 1, []))
        self.assertEqual(out["cuts"][0]["paths"][0][:6], [20, 20, 15, 80, 20, 6])
        self.assertNotIn("mesh", out)
        pocket = job("G0 X20 Y20\nG1 X80 Z6 F1000\n")
        self.save({"job": pocket, "number": 88, "step": 1, "replace": True})
        out = self.earlier(self.second(40, turned="x"))
        self.assertEqual(out["cuts"], [])
        self.assertTrue(out["limitations"][0].startswith("Pockets cut from the other side"))
        self.assertEqual(self.earlier(job(SLOT, series={"number": 88, "step": 1})), {"before": [], "cuts": [], "limitations": []})

    def test_an_earlier_cut_over_a_holding_tab(self):
        cut = {"stepdown": 3, "clearance": 5, "rpm": 18000, "feed": 1000, "plunge": 300}
        out = {"kind": "contour", "x": 25, "y": 23, "width": 50, "height": 27, "depth": 13, **cut}
        second = job("", series={"number": 88, "step": 2}, operations=[out], stock=[0, 0, -13, 100, 60, 0])
        second["tool"]["center_cut"] = True
        del second["source"]
        # the slot of the first step lies along the lower side of the part; the same slot 4 mm up does not reach the tabs
        for z, found in ((0, 1), (4, 0)):
            self.save({"job": job(SLOT.replace("Z0", f"Z{z}").replace("Z6", f"Z{max(z, 6)}")), "number": 88, "step": 1, "replace": True})
            tabs = [e for e in self.report(second)["errors"] if " tabs that hold " in e]
            self.assertEqual(len(tabs), found, tabs)
            self.assertTrue(all(e.startswith("088-01-test-part cuts away 1 of the") for e in tabs), tabs)

    def test_stored_program_is_recognised(self):
        kept = lambda: self.server.api("/api/controller/program/old-name.nc")["job"]
        keep = lambda source, j: self.server.api("/api/controller/program", {"name": "old-name.nc", "content": source, "job": j})
        plain = job(SLOT)
        keep(plain["source"], plain)
        self.assertNotIn("series", kept())
        self.save({"job": plain, "number": 88})
        self.assertEqual(kept()["series"]["number"], 88)
        keep(plain["source"] + "\n", plain)
        self.assertNotIn("series", kept())


if __name__ == "__main__":
    unittest.main()
