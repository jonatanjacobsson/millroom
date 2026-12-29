"""A test job for every kind of cutter, alone and together with every other kind.

What a cutter should take away is worked out here from its stated sizes with formulas of its own, never with the
outline that Millroom makes. Programs go through the same server that the shop uses: review, remaining stock, series.
The collision check gets the request that the server builds.

Run it alone with  python -m unittest tests.test_cutter_jobs
"""
import itertools
import json
import math
import queue
import shutil
import subprocess
import unittest
from concurrent.futures import ThreadPoolExecutor

import numpy as np

from tests import core
from tests.core import CORE, ROOT, SERVER

LIBRARY = [c["tool"] | {"id": c["id"]} for c in json.loads((ROOT / "rust/crates/cutters/src/library.json").read_text())["cutters"]]
SHAPES = [s["shape"] for s in json.loads((ROOT / "rust/crates/cutters/src/standard.json").read_text())["shapes"]]
FLAT = ("straight", "upcut", "downcut", "compression", "face")
EDGE = ("roundover", "cove", "ogee", "chamfer")  # they follow the side of the board on a bearing
BOARD = [0, 0, -30, 80, 80, 0]
CELL = 0.1
SHOPS = queue.SimpleQueue()  # a server checks one program at a time, so there is one for each thread
AT = np.arange(CELL / 2, 80, CELL)  # middle of every column of the hand made board


def guide(t):
    """Radius of the bearing, or of the plain tip of an edge cutter without one."""
    return t.get("bearing_diameter", t.get("pilot_diameter", 0)) / 2


def lowest(t, r):
    """Height above the tip of the cutting edge at distance r from the middle. Infinite where nothing cuts."""
    s, big = t["shape"], t["diameter"] / 2
    r = np.minimum(r, 1e6)
    root = lambda v: np.sqrt(np.maximum(v, 0))
    if s in FLAT or s in ("tslot", "keyhole", "dovetail"):
        z = 0 * r
    elif s == "ball":
        z = big - root(big**2 - r**2)
    elif s == "bull":
        c = t["corner_radius"]
        z = np.where(r <= big - c, 0, c - root(c**2 - (r - big + c) ** 2))
    elif s == "tapered_ball":
        c, a = t["tip_radius"], math.radians(t["angle_deg"])
        z = np.where(r <= c * math.cos(a), c - root(c**2 - r**2), c * (1 - math.sin(a)) + (r - c * math.cos(a)) / math.tan(a))
    elif s in ("vee", "engraving", "drill"):
        whole = t.get("point_angle_deg", 118) if s == "drill" else t["included_angle_deg"]
        z = np.maximum(r - t.get("tip_diameter", 0) / 2, 0) / math.tan(math.radians(whole / 2))
    else:
        inner, p = guide(t), t.get("profile_radius")
        out = r - inner
        if s == "chamfer":
            z = out / math.tan(math.radians(t["angle_deg"]))
        elif s == "roundover":
            z = root(p**2 - (p - out) ** 2)
        elif s == "cove":
            z = p - root(p**2 - out**2)
        else:
            z = np.where(out <= p, root(p**2 - (p - out) ** 2), 2 * p - root(p**2 - (out - p) ** 2))
        z = np.where(out < 0, np.inf, z + t.get("bearing_height", 0))
    return np.where(r <= big, z, np.inf)


def depth_of(t):
    if t["shape"] in EDGE:  # until the widest part is level with the top of the board
        return float(lowest(t, np.array([t["diameter"] / 2 - 1e-9]))[0])
    if t["shape"] == "tslot":  # a neck that does not cut stays above the wood
        return 0.75 * t["head_height"]
    return min(0.8 * t["flute"], t["flute"] - 1.2, 9.0)  # the check wants 1 mm of air around the shank


def opening(t, r, depth):
    """How deep the board is open from above at distance r from the path."""
    if t["shape"] == "dovetail":
        r = np.where(r <= t["diameter"] / 2 - depth * math.tan(math.radians(t["angle_deg"])), 0, np.inf)
    elif t["shape"] == "keyhole" and depth > t["head_height"]:
        r = np.where(r <= t["neck_diameter"] / 2, 0, np.inf)
    return np.maximum(depth - lowest(t, r), 0)


def path(t, second=False, depth=None, at=40, side=None):
    """The test track: straight across the board, along its side with a bearing, one hole with a drill.

    The second one runs across the first. Returns (program lines, what it takes away as a height map [x, y])."""
    depth, big = depth or depth_of(t), t["diameter"] / 2
    swap = (lambda x, y: f"X{y:g} Y{x:g}") if second else (lambda x, y: f"X{x:g} Y{y:g}")
    if t["shape"] == "drill":
        x, y = (40, at) if second else (20, at)
        r = np.hypot(AT[:, None] - x, AT[None, :] - y)
        return [f"G0 X{x} Y{y}", "G0 Z2", f"G1 Z{-depth:.4f} F300", "G0 Z15"], opening(t, r, depth)
    line = -(side or guide(t)) if t["shape"] in EDGE else at
    lines = [f"G0 {swap(-big - 5, line)}", f"G1 Z{-depth:.4f} F300", f"G1 {swap(85 + big, line)} F1000", "G0 Z15"]
    across = opening(t, np.abs(AT - line), depth)
    return lines, np.broadcast_to(across[:, None] if second else across[None, :], (AT.size, AT.size))


def program(*parts):
    """Each part is (number, lines)."""
    out = ["G90 G21 G17", "G94", "G54", "G0 Z15"]
    for number, lines in parts:
        out += ["M5", f"T{number} M6", "M3 S12000", *lines]
    return "\n".join([*out, "M5", "M30", ""])


def volume(heights):
    return float(heights.sum()) * CELL * CELL


def stated(t):
    """A cutter as its owner states it, fitted in the router."""
    t = {k: v for k, v in t.items() if k != "id"}
    t["center_cut"] = bool(t.get("center_cut"))
    return {**t, "stickout": max(t["flute"] + 12, 32), "holder": 25, "rpm_limit": 24000}


def first_of_each():
    return {s: stated(next(t for t in LIBRARY if t["shape"] == s)) for s in SHAPES}


def job(source, *tools):
    out = {"brief": "Cutter test", "material": "Pine", "stock": BOARD, "fixtures": [], "tool": tools[0]}
    if source:
        out["source"] = source
    if len(tools) > 1:
        out["tools"] = {str(i): t for i, t in enumerate(tools, 1)}
    return out


def collisions(j):
    """What the collision check finds, as {code: lines}."""
    server = SHOPS.get()
    try:
        answer = core.validated(j["source"], j, server)["result"]
    finally:
        SHOPS.put(server)
    unread = [n for n in answer["not_checked"] if "tool T" in n["what"]]
    return {g["code"]: g for g in answer["groups"]} | ({"not_checked": {"text": unread}} if unread else {})


@unittest.skipUnless(SERVER.is_file() and CORE.is_file(), "Rust server or core is not built")
class CutterJobs(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        core.server().profile(core.read("machine.json"))  # another file may have left its own in the shared server
        cls.cutters = first_of_each()
        while SHOPS.qsize() < 4:
            SHOPS.put(core.Server())

    @classmethod
    def ask(cls, route, data):
        return core.server().ask("/api/" + route, data)[1]

    def each(self, work, cases):
        """Runs work(case) for all cases, four at a time, and reports every one that is wrong."""
        with ThreadPoolExecutor(4) as pool:
            for case, wrong in zip(cases, pool.map(work, cases)):
                with self.subTest(case=case if isinstance(case, (str, tuple)) else case.get("name")):
                    self.assertFalse(wrong, wrong)

    @staticmethod
    def allowed(want):
        """How far the volume may be off, in mm3: Millroom works in small columns, and so does the board made here."""
        return 0.015 * want + 2.5

    def wrong(self, j, heights, clean=True):
        """What differs between the program in Millroom and the board made by hand, as text."""
        out = []
        review = self.ask("review", j)
        if "error" in review:
            return review["error"]
        # travel and the machine profile are about the shop, not about the cutter
        bad = [e for e in review["report"]["errors"] if e.startswith("L") and "M06 tool change" not in e]
        if bad and clean:
            out.append(f"review: {bad[:3]}")
        stock = self.ask("stock", {"job": j, "source": j["source"]})
        if "error" in stock:
            return [*out, stock["error"]]
        want = volume(heights)
        if abs(stock["removedVolume"] - want) > self.allowed(want):
            out.append(f"takes {stock['removedVolume']:.1f} mm3, by hand {want:.1f}")
        if clean and (found := collisions(j)):
            out.append(f"collisions: { {k: g.get('message') or g.get('text') for k, g in found.items()} }")
        return out

    def test_the_library_has_a_cutter_of_every_shape(self):
        self.assertEqual({t["shape"] for t in LIBRARY}, set(SHAPES))
        self.assertEqual(set(self.cutters), set(SHAPES))

    def test_every_cutter_alone(self):
        def one(t):
            t = stated(t)
            lines, heights = path(t)
            return self.wrong(job(program((1, lines)), t), heights)

        self.each(one, LIBRARY)

    def test_every_size_shows_in_the_board(self):
        """Shallow and deep cuts, so that every size of a shape decides what is left. First that the cuts chosen here
        would show a size that is 25 % wrong, then that Millroom agrees at every depth."""
        sizes = {s["shape"]: s["sizes"] for s in json.loads((ROOT / "rust/crates/cutters/src/standard.json").read_text())["shapes"]}
        # seen by the collision check instead: test_one_cutter_makes_room_for_the_next, test_lifted_out_of_its_own_groove
        hidden = {("tslot", "head_height"), ("tslot", "neck_diameter"), ("keyhole", "head_height"),
                  ("engraving", "tip_diameter")}  # 0.1 mm, finer than the columns of the remaining stock

        def depths(t):
            if t["shape"] in EDGE:
                low = t.get("bearing_height", 0)
                return [low + 0.6, low + 2.5, depth_of(t)]
            if t["shape"] in ("tapered_ball", "vee", "engraving"):  # to the widest part, when the shaft has room
                return [0.25, 1, depth_of(t)]
            return [0.5, 1, depth_of(t), min(t.get("head_height", 3), t["flute"] - 1.2)]

        cases = [(s, d) for s in SHAPES for d in depths(self.cutters[s])]
        for s in SHAPES:
            t = self.cutters[s]
            for key in ["diameter", *sizes[s]]:
                if (s, key) in hidden or key not in t or key == "diameter" and s in (*EDGE, "vee", "engraving", "tapered_ball"):
                    continue  # the widest part of a tapered cutter follows from its angle and its flute
                seen = 0
                for d in depths(t):
                    was, now = (volume(path({**t, **new}, depth=d, side=guide(t))[1]) for new in ({}, {key: t[key] * 1.25}))
                    seen = max(seen, abs(now - was) - self.allowed(was))
                with self.subTest(size=(s, key)):
                    self.assertGreater(seen, 0)
        self.each(lambda c: self.wrong(job(program((1, path(self.cutters[c[0]], depth=c[1])[0])), self.cutters[c[0]]),
                                       path(self.cutters[c[0]], depth=c[1])[1], clean=False), cases)

    def test_every_pair_in_one_program(self):
        def one(pair):
            a, b = (self.cutters[s] for s in pair)
            (first, taken), (second, more) = path(a), path(b, True)
            return self.wrong(job(program((1, first), (2, second)), a, b), np.maximum(taken, more))

        self.each(one, list(itertools.product(SHAPES, SHAPES)))

    def test_all_shapes_in_one_program(self):
        """18 cutters, 18 changes, cuts that lie partly in each other."""
        order = SHAPES[::2] + SHAPES[1::2]
        cuts = [path(self.cutters[s], i % 2 == 1, at=6 + 4 * i) for i, s in enumerate(order)]
        j = job(program(*((i, lines) for i, (lines, _) in enumerate(cuts, 1))), *(self.cutters[s] for s in order))
        self.assertFalse(self.wrong(j, np.max([h for _, h in cuts], axis=0)))
        self.assertEqual([c["number"] for c in self.ask("review", j)["report"]["cutters"]], list(range(1, 19)))

    def test_a_cutter_that_comes_back(self):
        a, b = self.cutters["ball"], self.cutters["dovetail"]
        (one, first), (two, second), (three, third) = path(a, at=20), path(b, True), path(a, at=60)
        j = job(program((1, one), (2, two), (1, three)), a, b)
        self.assertFalse(self.wrong(j, np.max([first, second, third], axis=0)))

    def test_sizes_follow_the_number(self):
        """The same program with the two cutters exchanged: the cuts must change places, not only the names."""
        slots = [s for s in SHAPES if s not in (*EDGE, "drill")]
        lines = ["G0 X-30 Y40", "G1 Z-2 F300", "G1 X110 F1000", "G0 Z15"]
        across = ["G0 X40 Y-30", "G1 Z-2 F300", "G1 Y110 F1000", "G0 Z15"]

        def one(pair):
            out = []
            for a, b in (pair, pair[::-1]):
                a, b = self.cutters[a], self.cutters[b]
                want = np.maximum(path(a, depth=2)[1], path(b, True, depth=2)[1])
                out += self.wrong(job(program((1, lines), (2, across)), a, b), want)
            return out

        self.each(one, list(zip(slots, slots[1:] + slots[:1])))

    def test_every_shape_in_a_series(self):
        """Step 1 with one cutter and step 2 with the next: step 2 takes only what step 1 left."""
        def one(case):
            number, a, b, turned = case
            a, b = self.cutters[a], self.cutters[b]
            (first, taken), (second, more) = path(a), path(b, True)
            begin = job(program((1, first)), a)
            saved = self.ask("series", {"job": begin, "number": number, "step": 1, "name": "one"})
            if "error" in saved:
                return saved["error"]
            j = {**job(program((1, second)), b), "series": {"number": number, "step": 2, "name": "two", **turned}}
            out = []
            stock = self.ask("stock", {"job": j, "source": j["source"]})
            if "error" in stock:
                return stock["error"]
            # from the other side a cut that does not go through is still wood
            want = volume(more) if turned else volume(np.maximum(taken, more)) - volume(taken)
            if abs(stock["removedVolume"] - want) > 0.015 * (want + volume(taken)) + 1:
                out.append(f"step 2 takes {stock['removedVolume']:.1f} mm3, by hand {want:.1f}")
            if len(stock["before"]) != (0 if turned else 1):
                out.append(f"before: {stock['before']}")
            return out

        after = SHAPES[5:] + SHAPES[:5]
        cases = [(300 + i, a, b, {}) for i, (a, b) in enumerate(zip(SHAPES, after))]
        cases += [(400 + i, a, b, {"turned": "x"}) for i, (a, b) in enumerate(zip(SHAPES, after))]
        with ThreadPoolExecutor(4) as pool:
            for case, wrong in zip(cases, pool.map(one, cases)):
                with self.subTest(case=case):
                    self.assertFalse(wrong, wrong)

    def generated(self, tool, shape, heights, near=0.015):
        """A job from its description, as the app and Claude make it."""
        j = {**job(None, tool), "shape": {"clearance": 8, "rpm": 12000, "feed": 1500, "plunge": 300, **shape}}
        review = self.ask("review", j)
        if "error" in review:
            return review["error"]
        out = [e for e in review["report"]["errors"] if e.startswith("L") and "M06 tool change" not in e][:3]
        stock = self.ask("stock", {"job": j, "source": review["source"]})
        if "error" in stock:
            return [*out, stock["error"]]
        want = volume(heights)
        if abs(stock["removedVolume"] - want) > near * want + 1:
            out.append(f"takes {stock['removedVolume']:.1f} mm3, by hand {want:.1f}")
        out += [f"collision {c}" for c in collisions({**review["job"], "source": review["source"]})]
        return out

    def test_a_real_job_for_every_shape(self):
        x, y = AT[:, None], AT[None, :]
        round_ = np.hypot(x - 40, y - 40)

        def pocket(t, size, depth):
            # the outline is met at the top of the board: a tapered cutter is narrower there than at its widest
            wide = max(v for v in np.arange(0, t["diameter"] / 2, 0.001) if lowest(t, np.array([v]))[0] < depth)
            return opening(t, np.maximum(round_ - (size / 2 - wide), 0), depth)

        def line(t, depth):
            return opening(t, np.hypot(x - np.clip(x, 20, 60), y - 40), depth)

        def one(shape):
            t = self.cutters[shape]
            if shape == "face":
                return self.generated(t, {"kind": "surface", "depth": 1, "stepdown": 1, "stepover": 14}, np.ones((AT.size, AT.size)))
            if shape in (*FLAT, "bull", "ball", "tapered_ball"):
                narrow = shape in ("ball", "tapered_ball")
                step = t.get("tip_radius", t["diameter"] / 2) * 0.5 if narrow else t["diameter"] * 0.35
                size = 16 if shape == "tapered_ball" else 40
                shape_ = {"kind": "area", "x": 40, "y": 40, "diameter": size, "depth": 3, "stepdown": 1.5, "stepover": step}
                return self.generated(t, shape_, pocket(t, size, 3), 0.03 if narrow else 0.015)
            if shape in ("vee", "engraving"):
                return self.generated(t, {"kind": "engrave", "points": [[20, 40], [60, 40]], "depth": 2, "stepdown": 1}, line(t, 2))
            if shape in EDGE:
                inside = np.minimum(np.minimum(x, 80 - x), np.minimum(y, 80 - y))
                shape_ = {"kind": "edge", "x": 0, "y": 0, "width": 80, "height": 80, "stepdown": 3}
                return self.generated(t, shape_, opening(t, inside + guide(t), depth_of(t)))
            if shape in ("dovetail", "tslot"):
                depth = depth_of(t)
                return self.generated(t, {"kind": "groove", "points": [[0, 40], [80, 40]], "depth": depth}, path(t)[1])
            if shape == "keyhole":
                hole = np.where(np.hypot(x - 40, y - 20) <= t["diameter"] / 2, 9.0, 0)
                own = {**t, "center_cut": True}
                want = np.maximum(hole, line(t, 9).T)
                return self.generated(own, {"kind": "keyhole", "x": 40, "y": 20, "length": 40, "depth": 9}, want)
            hole = np.minimum(np.hypot(x - 20, y - 20), np.hypot(x - 60, y - 60))
            return self.generated(t, {"kind": "drill", "points": [[20, 20], [60, 60]], "depth": 9, "stepdown": 3}, opening(t, hole, 9))

        self.each(one, SHAPES)

    @unittest.skipUnless(shutil.which("node"), "node is not installed")
    def test_the_drawing_cuts_the_same(self):
        """The board that follows the slider is cut in the browser, by code of its own."""
        rows, wanted = [], []
        for s in SHAPES:
            t = self.cutters[s]
            depth, half = depth_of(t), t["diameter"] / 2
            lines, heights = path(t)
            y = -guide(t) if s in EDGE else 40
            track = [[20, 40, 0], [20, 40, -depth]] if s == "drill" else [[-half - 5, y, -depth], [85 + half, y, -depth]]
            rows.append({"tool": self.ask("cutters", {"tool": t, "material": "softwood"})["tool"], "from": track[0], "to": track[1]})
            wanted.append(volume(heights))
        script = """
            import { createCutting } from "./web/cutting.mjs";
            import { readFileSync } from "node:fs";
            const out = JSON.parse(readFileSync(0)).map(({ tool, from, to }) => {
              const c = createCutting({ stock: %s, moves: [{ line: 1, rapid: false, diameter: tool.diameter, from, to }], cutterOf: () => tool, maxNodes: 1000000 });
              if (!c) return null;
              const before = c.volume(); c.seek(1); return before - c.volume();
            });
            console.log(JSON.stringify(out));""" % json.dumps(BOARD)
        run = subprocess.run(["node", "--input-type=module", "-e", script], input=json.dumps(rows), capture_output=True, text=True, cwd=ROOT, timeout=60)
        self.assertEqual(run.returncode, 0, run.stderr)
        for s, want, got in zip(SHAPES, wanted, json.loads(run.stdout)):
            with self.subTest(case=s):
                if s in ("dovetail", "tslot", "keyhole"):  # they cut under the wood: the path is drawn in its place
                    self.assertIsNone(got)
                    continue
                self.assertIsNotNone(got)
                self.assertAlmostEqual(got, want, delta=0.04 * want + 8)  # its columns are 0.08 mm, one wide at each side

    def test_the_cutters_in_the_workshop(self):
        """The five that are owned, as the shop's catalog states them."""
        for t in json.loads((ROOT / "inventory/cmt.json").read_text()):
            tool = {**stated({k: v for k, v in t.items() if v is not None}), "name": t["sku"]}
            by_hand = dict(tool)
            if t["shape"] == "engraving":
                by_hand |= {"included_angle_deg": 35, "tip_diameter": 6 - 2 * 9 * math.tan(math.radians(17.5))}
            if t["shape"] == "tapered_ball":  # the catalog gives the tip as the diameter
                a = math.radians(4.5)
                by_hand |= {"angle_deg": 4.5, "diameter": 2 * (0.8 * math.cos(a) + (25 - 0.8 * (1 - math.sin(a))) * math.tan(a))}
            lines, heights = path(by_hand)
            with self.subTest(case=t["sku"]):
                self.assertFalse(self.wrong(job(program((1, lines)), tool), heights))


@unittest.skipUnless(SERVER.is_file() and CORE.is_file(), "Rust server or core is not built")
class Mistakes(CutterJobs):
    """What must be found, for every shape. A check that never says no proves nothing."""

    def found(self, lines, *tools, parts=None):
        return set(collisions(job(program(*(parts or [(1, lines)])), *tools)))

    def errors(self, lines, tool, source=None):
        r = self.ask("review", job(source or program((1, lines)), tool))
        return " ".join(r["report"]["errors"]) if "report" in r else r["error"]

    def test_deeper_than_the_cutter_reaches(self):
        for s in SHAPES:
            t = {**self.cutters[s], "stickout": self.cutters[s]["flute"] + 12}
            with self.subTest(case=s):
                deep = path(t, depth=min(t["flute"] + 4, 34 if s == "drill" else 29))[0]
                found = self.found(deep, t) & {"shank_stock", "engagement_over_flute", "neck_stock"}
                self.assertTrue(found or "Unfluted shank reaches stock" in self.errors(deep, t))

    def test_a_rapid_through_the_wood(self):
        for s in SHAPES:
            with self.subTest(case=s):
                lines = [l.replace("G1", "G0").split(" F")[0] for l in path(self.cutters[s])[0]]
                self.assertIn("flute_stock_rapid", self.found(lines, self.cutters[s]))
                self.assertIn("Rapid intersects stock", self.errors(lines, self.cutters[s]))

    def test_the_router_is_off(self):
        for s in SHAPES:
            with self.subTest(case=s):
                source = program((1, path(self.cutters[s])[0])).replace("M3 S12000\n", "")
                self.assertIn("spindle_off_in_cut", set(collisions(job(source, self.cutters[s]))))

    def test_straight_down_without_cutting_at_the_centre(self):
        down = ["G0 X40 Y40", "G1 Z-2 F300", "G0 Z15"]
        for s in SHAPES:
            t = {**self.cutters[s], "center_cut": False}
            pointed = s == "drill" or s in ("vee", "engraving") and t.get("tip_diameter", 0) <= 0.5
            with self.subTest(case=s):
                self.assertEqual("Descending cut" in self.errors(down, t), not pointed)
                if s not in ("vee", "engraving"):
                    self.assertNotIn("Descending cut", self.errors(down, {**t, "center_cut": True}))

    def test_lifted_out_of_its_own_groove(self):
        for s in SHAPES:
            t = self.cutters[s]
            if s in (*EDGE, "drill"):
                continue
            depth = depth_of(t)
            with self.subTest(case=s):
                lines = ["G0 X-30 Y40", f"G1 Z{-depth:.3f} F300", "G1 X40 F1000", "G1 Z15 F1000"]
                self.assertEqual("undercut_lift" in self.found(lines, t), s in ("dovetail", "keyhole"))
        # a T-slot cutter is held only when its head is under the wood beside the slot
        t, wide = self.cutters["tslot"], {**self.cutters["upcut"], "diameter": 10, "shank": 10, "flute": 26}
        slot = ["G0 X-30 Y40", "G1 Z-14 F300", "G1 X110 F1000", "G0 Z15"]
        stuck = ["G0 X-30 Y40", "G1 Z-14 F300", "G1 X40 F1000", "G1 Z15 F1000"]
        self.assertIn("undercut_lift", self.found(None, wide, t, parts=[(1, slot), (2, stuck)]))

    def test_the_bearing_meets_wood(self):
        for s in EDGE:
            t = self.cutters[s]
            with self.subTest(case=s):
                for depth in (2, t["bearing_height"], depth_of(t)):
                    lines = ["G0 X-30 Y40", f"G1 Z{-depth:.3f} F300", "G1 X110 F1000", "G0 Z15"]
                    self.assertIn("bearing_stock", self.found(lines, t), depth)
                # and it rolls along the side of the board, or along what a straight cutter has made, without a word
                self.assertEqual(self.found(path(t)[0], t), set())

    def test_too_fast_for_one_of_two(self):
        for s in SHAPES:
            slow = {**self.cutters[s], "rpm_limit": 10000}
            j = job(program((1, path(self.cutters["straight"])[0]), (2, path(slow, True)[0])), self.cutters["straight"], slow)
            with self.subTest(case=s):
                said = [e for e in self.ask("review", j)["report"]["errors"] if "RPM limit" in e]
                self.assertEqual(len(said), 1)
                self.assertGreater(int(said[0][1:].split()[0]), j["source"][: j["source"].index("T2 M6")].count("\n"))

    def test_a_size_that_is_missing_is_named(self):
        for s in SHAPES:
            for key in ("diameter", "flute", "stickout", "holder", "rpm_limit"):
                with self.subTest(case=(s, key)):
                    t = {k: v for k, v in self.cutters[s].items() if k != key}
                    r = self.ask("review", job(program((1, path(self.cutters[s])[0])), t))
                    self.assertIn(f"tool.{key}", r.get("error", ""))

    def test_one_cutter_makes_room_for_the_next(self):
        """What the second can do only after the first: right in order, found in the wrong order and alone."""
        wide = {**self.cutters["upcut"], "diameter": 12, "shank": 12, "flute": 26}
        slot = lambda depth: ["G0 X-30 Y40", f"G1 Z{-depth} F300", "G1 X110 F1000", "G0 Z15"]
        thin = {**self.cutters["upcut"], "stickout": 32}  # 5 mm of flute under a shaft of 3.175
        for name, t, first, second, code in (("T-slot", self.cutters["tslot"], 14, 14, "neck_stock"), ("thin", thin, 8, 11, "shank_stock")):
            a, b = (1, slot(first)), (2, slot(second))
            with self.subTest(case=name):
                self.assertEqual(self.found(None, wide, t, parts=[a, b]), set())
                self.assertIn(code, self.found(None, wide, t, parts=[b, a]))
                self.assertIn(code, self.found(slot(second), t))


for name in [n for n in dir(CutterJobs) if n.startswith("test_")]:
    setattr(Mistakes, name, None)  # not twice


if __name__ == "__main__":
    unittest.main()
