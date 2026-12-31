"""plan_job: one description becomes the programs of a whole piece of work, each checked after the ones before it."""
import json
import math
import struct
import unittest
import zlib

from tests.core import Server, environment, run

TOOL = {"name": "6 mm upcut", "shape": "upcut", "diameter": 6, "flute": 32, "stickout": 45, "shank": 6, "holder": 40, "rpm_limit": 24000,
        "center_cut": True}
CUT = {"stepdown": 3, "clearance": 8, "rpm": 18000, "feed": 1500, "plunge": 400}
PINS = {"pin_diameter": 8, "table_depth": 10, "pin_cut": {**CUT, "stepover": 1.5}}


def job(plan, **more):
    return {"brief": "test", "material": "Pine", "fixtures": [], "tool": TOOL, "plan": plan, **more}


def groove(x, y, width, height, depth=3, **more):
    return {"kind": "contour", "side": "on", "x": x, "y": y, "width": width, "height": height, "depth": depth, **CUT, **more}


class Plans(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.server = Server()

    def call(self, arguments, tool="plan_job"):
        done = run("mcp", "--call", tool, json.dumps(arguments), root=self.server.root, env={"MILLROOM_URL": self.server.url})
        self.assertEqual(done.returncode, 0, done.stderr + done.stdout[:2000])
        return json.loads(done.stdout)

    def plan(self, plan, wanted=None, **more):
        saved = {k: more.pop(k) for k in ("save", "project", "name", "board") if k in more}
        out = self.call({"job": job(plan, **more), **saved})
        self.assertTrue(out.get("planned"), json.dumps(out)[:2000])
        self.assertEqual(out["findings"], 0, json.dumps([s["findings"] for s in out["steps"]])[:3000])
        for s in out["steps"]:
            self.assertNotEqual(s["result"], "FIX AND RUN AGAIN")
            self.assertFalse(s["series_problems"])
        if wanted:
            self.assertEqual([(s["board"], s["step"], s["name"]) for s in out["steps"]], wanted)
        return out

    def nc(self, step):
        return (self.server.root / step["out"] / "source.nc").read_text()

    def test_repeat_and_mirror_with_two_cutters(self):
        thin = {**TOOL, "name": "3 mm", "diameter": 3, "flute": 12, "stickout": 25}
        hole = {"kind": "circle", "x": 20, "y": 20, "diameter": 8, "depth": 4, "stepover": 1, "cutter": "thin", **CUT, "stepdown": 1.5}
        out = self.plan({"cutters": {"thin": thin}, "fill": True}, stock=[0, 0, -18, 200, 150, 0], operations=[
            groove(15, 60, 60, 30, mirror={"axis": "x", "at": 100, "keep": True}),
            {**hole, "repeat": {"columns": 3, "rows": 2, "dx": 80, "dy": 110}}])
        self.assertEqual([s["cutter"] for s in out["steps"]], ["6 mm upcut", "3 mm"])
        # six holes of 8 mm and two grooves of 6 mm
        ml = 6 * math.pi * 16 * 4 / 1000 + 2 * (180 * 6 - (36 - 9 * math.pi)) * 3 / 1000
        self.assertAlmostEqual(out["facts"]["fill_ml"], ml, delta=0.15)

    def test_parts_are_packed_and_the_offcut_is_used_next_time(self):
        part = {"name": "shelf", "count": 3, "grain": True, "operations": [
            {"kind": "contour", "side": "outside", "x": 0, "y": 0, "width": 200, "height": 90, "depth": 12, **CUT}]}
        more = {"breakthrough_allowance_mm": 0, "save": True, "project": "Hylla", "name": "hyllplan"}
        first = self.plan({"kind": "nest", "parts": [part], "offcuts": True, "count": 2}, stock=[0, 0, -12, 700, 400, 0], **more)
        self.assertTrue(first["saved"])
        self.assertEqual(len(first["offcuts_saved"]), 1)
        shelf = self.server.ask("/api/offcuts")[1]["offcuts"]
        self.assertEqual([o["data"]["thickness"] for o in shelf], [12])
        self.assertEqual(shelf[0]["data"]["from"], first["steps"][0]["file"][:3])
        small = {**part, "count": 1}
        second = self.plan({"kind": "nest", "parts": [small], "offcuts": True}, stock=[0, 0, -12, 700, 400, 0], **more)
        self.assertEqual(second["facts"]["boards"][0]["board"], f"offcut {shelf[0]['id']}")
        left = self.server.ask("/api/offcuts")[1]["offcuts"]
        self.assertNotIn(shelf[0]["id"], [o["id"] for o in left])

    def test_a_cut_over_a_holding_tab_is_found(self):
        def part(x):
            return {"kind": "contour", "side": "outside", "x": 0, "y": 0, "width": 100, "height": 60, "depth": 12, **CUT}, {
                "kind": "engrave", "points": [[x, 10], [x, 50]], "depth": 12, **CUT}
        more = {"stock": [0, 0, -12, 600, 400, 0], "breakthrough_allowance_mm": 0}
        # packed parts keep their tabs
        self.plan({"kind": "nest", "parts": [{"name": "p", "count": 8, "operations": [part(0)[0]]}]}, **more)
        plan = {"kind": "nest", "parts": [{"name": "p", "count": 2, "operations": [*part(103)]}]}
        out = self.call({"job": job(plan, **more), "save": True, "project": "Test", "name": "tabs"})
        found = out["steps"][0]["findings"]
        self.assertEqual((out["findings"], out["saved"], out["status"]), (2, False, "BLOCKED"))
        self.assertIn('engrave "p 1" cuts away 1 of the 4 tabs that hold the part of operations[0] contour "p 1": 0 of 8 mm', found[0]["finding"])
        self.assertTrue(found[0]["advice"].startswith("Move one of them"))
        one = {k: v for k, v in job(None, **more).items() if k != "plan"}
        two = [{**part(0)[0], "x": x, "y": y} for x, y in ((15, 20), (121, 40))]
        loop = self.call({"job": {**one, "operations": two}}, "run_job")["validation_loop"]
        self.assertEqual((loop["result"], len(loop["findings"])), ("FIX AND RUN AGAIN", 1))
        two[1]["y"] = 20
        loop = self.call({"job": {**one, "operations": two}}, "run_job")["validation_loop"]
        self.assertEqual(loop["findings"], [])

    def test_two_sides_meet_on_pins(self):
        out = self.plan({"kind": "two_sides", "axis": "x", **PINS}, [(1, 1, "lock pin holes"), (1, 2, "lock front"), (1, 3, "lock back")],
                        stock=[0, 0, -18, 260, 160, 0], operations=[groove(60, 40, 140, 80)], back=[groove(70, 50, 120, 60)],
                        save=True, project="Lock", name="lock")
        self.assertEqual([s["turned"] for s in out["steps"]], [None, None, "x"])
        self.assertRegex(out["steps"][0]["file"], r"^\d{3}-01-lock-pin-holes\.nc$")
        status, listed = self.server.ask("/api/series")
        self.assertEqual([s.get("turned") for s in listed["series"][0]["steps"]], [None, None, "x"])

    def test_a_long_board_in_stages_is_the_same_board_afterwards(self):
        whole = {"stock": [0, 0, -18, 1500, 200, 0], "operations": [groove(60, 50, 1380, 100), groove(700, 80, 90, 40, 5)]}
        out = self.plan({"kind": "stages", "axis": "x", "length": 800, **PINS}, **whole)
        self.assertGreaterEqual(out["facts"]["stages"], 2)
        # every place that the whole program cuts is cut in one of the stages, at the same depth
        cells = lambda nc, shift: {(round(x + shift, 0), round(y, 0), z) for x, y, z in walk(nc) if z < 0}
        steps = [s for s in out["steps"] if not s["name"].startswith("pins")]
        together = set()
        for i, s in enumerate(steps):
            together |= cells(self.nc(s), out["facts"]["move_mm"] * i)
            self.assertLessEqual(max(x for x, _, _ in walk(self.nc(s))) - min(x for x, _, _ in walk(self.nc(s))), 800)
        one = self.call({"job": job(None, **whole)}, "draft_nc")
        want = cells((self.server.root / one["out"] / "source.nc").read_text(), 0)
        near = {(x + i, y + j, z) for x, y, z in together for i in (-1, 0, 1) for j in (-1, 0, 1)}
        self.assertFalse(want - near)
        far = {(x + i, y + j, z) for x, y, z in want for i in (-1, 0, 1) for j in (-1, 0, 1)}
        self.assertFalse(together - far)

    def test_a_pattern_around_a_bar_and_work_on_a_square_pipe(self):
        out = self.plan({"kind": "around", "bar": {"diameter": 60, "to": 220}}, operations=[groove(80, -40, 60, 80, 2)])
        self.assertIn("A", self.nc(out["steps"][0]))
        hole = {"kind": "circle", "x": 110, "y": 0, "diameter": 10, "depth": 5, "stepover": 1.5, **CUT}
        plan = {"kind": "sides", "bar": {"width": 50, "height": 50, "wall": 4, "to": 220},
                "sides": [{"angle": a, "operations": [hole]} for a in (0, 90, 180, 270)]}
        self.plan(plan)

    def test_what_is_not_known_is_asked_for(self):
        for plan, more, text in [
            ({"kind": "stages", **PINS}, {"stock": [0, 0, -18, 1500, 200, 0], "operations": [groove(60, 50, 1380, 100)]}, "length"),
            ({"kind": "two_sides", "axis": "x"}, {"stock": [0, 0, -18, 260, 160, 0], "operations": [groove(60, 40, 140, 80)], "back": [groove(60, 40, 140, 80)]}, "pin_diameter"),
            ({"kind": "fold"}, {"stock": [0, 0, -18, 260, 160, 0], "operations": [groove(60, 40, 140, 80)]}, "plan.kind")]:
            done = run("mcp", "--call", "plan_job", json.dumps({"job": job(plan, **more)}), root=self.server.root, env={"MILLROOM_URL": self.server.url})
            self.assertIn(text, done.stdout + done.stderr)
        out = self.call({"job": job({"kind": "relief", "picture": "x.png"}, stock=[0, 0, -18, 60, 60, 0])})
        self.assertEqual(out["status"], "NEEDS INPUT")
        self.assertEqual(len(out["missing"]), 5)

    def test_a_relief_is_measured_against_its_solid(self):
        size = 80
        rows = b"".join(b"\0" + bytes(0 if math.hypot(x - 39.5, y - 39.5) < 30 else 255 for x in range(size)) for y in range(size))
        chunk = lambda k, d: struct.pack(">I", len(d)) + k + d + struct.pack(">I", zlib.crc32(k + d))
        png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 0, 0, 0, 0)) + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b"")
        (self.server.root / "disc.png").write_bytes(png)
        plan = {"kind": "relief", "picture": "disc.png", "name": "disc", "width": 24, "depth": 2, "style": "rounded", "detail": 0.5,
                "tolerance_mm": 0.6, "rounds": 1, "settings": {"scallop_mm": 0.6, "tolerance_mm": 0.2, "stepdown_mm": 2},
                "tools": [{"number": 1, "sku": "191.060.11", "stickout_mm": 32}, {"number": 2, "sku": "152.060.162", "stickout_mm": 32}]}
        out = self.call({"job": job(plan, stock=[0, 0, -8, 30, 30, 0])})
        self.assertTrue(out["started"], out)
        self.assertEqual((out["relief"]["x"], out["relief"]["height"]), (3, 24))
        import time
        for _ in range(240):
            state = self.call({"id": out["id"]}, "model_status")
            if state["status"] != "running":
                break
            time.sleep(0.5)
        self.assertTrue(state.get("answer") or state.get("rounds"), json.dumps(state)[:1500])


def walk(nc):
    """Points along the cutting moves of a flat program, a millimetre apart."""
    at, out = [0.0, 0.0, 9.0], []
    mode = "0"
    for line in nc.splitlines():
        words = {t[0]: float(t[1:]) for t in line.split() if t[0] in "GXYZIJ" and t[1:].replace(".", "").replace("-", "").isdigit()}
        if not line.startswith("G") or not {"X", "Y", "Z"} & set(words):
            continue
        mode = line.split()[0][1:]
        to = [words.get(k, v) for k, v in zip("XYZ", at)]
        if mode in "23" and mode != "0":
            c = [at[0] + words.get("I", 0), at[1] + words.get("J", 0)]
            r, a, b = math.dist(c, at[:2]), math.atan2(at[1] - c[1], at[0] - c[0]), math.atan2(to[1] - c[1], to[0] - c[0])
            turn = (a - b) % (2 * math.pi) if mode == "2" else (b - a) % (2 * math.pi)
            n = max(1, math.ceil(r * turn))
            sign = -1 if mode == "2" else 1
            out += [(c[0] + r * math.cos(a + sign * turn * i / n), c[1] + r * math.sin(a + sign * turn * i / n), round(at[2] + (to[2] - at[2]) * i / n, 2)) for i in range(n + 1)]
        elif mode == "1":
            n = max(1, math.ceil(math.dist(at, to)))
            out += [(at[0] + (to[0] - at[0]) * i / n, at[1] + (to[1] - at[1]) * i / n, round(at[2] + (to[2] - at[2]) * i / n, 2)) for i in range(n + 1)]
        at = to
    # going straight down passes other depths on the way
    return [p for i, p in enumerate(out) if i == 0 or abs(p[2] - out[i - 1][2]) < 1e-9]


if __name__ == "__main__":
    unittest.main()
