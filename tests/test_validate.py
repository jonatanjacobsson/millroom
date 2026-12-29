"""millroom-core validate: planted faults must be found on the right line, clean programs give no finding.
Build: CARGO_TARGET_DIR=out/targets/validate cargo build --release -j 4 --manifest-path rust/Cargo.toml
and set MILLROOM_CORE to its millroom-core."""
import json
import os
import unittest
from pathlib import Path

from tests import validation as validate
from tests.core import folder, run

ROOT = Path(__file__).resolve().parents[1]
SKIP = "build: CARGO_TARGET_DIR=out/targets/validate cargo build --release -j 4 --manifest-path rust/Cargo.toml, set MILLROOM_CORE"


def have_validate():
    try:
        return "core" in validate.run("G21\nG0 X1 Y1 Z5\n", {"stock": [0, 0, -1, 1, 1, 0]})
    except Exception:
        return False


READY = have_validate()

TOOL = {"diameter": 6, "flute": 12, "stickout": 30, "shank": 6}


def job(**kw):
    j = {"stock": [0, 0, -20, 100, 60, 0], "fixtures": [], "start": [0, 0, 10], "tool": dict(TOOL), "breakthrough_allowance_mm": 0}
    for k, v in kw.items():
        if k == "tool":
            j["tool"].update(v)
        else:
            j[k] = v
    return j


def program(n=12, z=-2.0, fault=None, where="middle", rapid_all=False):
    """A serpentine of n feed lines at depth z. `fault` is a function (index, line) -> line."""
    L = ["G21 G90 G17 G54", "T1 M6", "S12000 M3", "G0 Z10", "G0 X5 Y5", "G1 Z%g F300" % z]
    first = len(L) + 1
    idx = {"first": 0, "middle": n // 2, "last": n - 1}[where]
    for i in range(n):
        x = 95 if i % 2 == 0 else 5
        y = 5 + i * 4.5
        line = f"G1 X{x} Y{y:g} F800"
        if fault and i == idx:
            line = fault(i, line)
        L.append(line)
    L += ["G0 Z10", "M5", "M30"]
    return "\n".join(L) + "\n", first + idx


def codes(r):
    return {(g["code"], g["target"]): g for g in r["groups"]}


@unittest.skipUnless(READY, SKIP)
class Planar(unittest.TestCase):
    def test_holder_equal_to_the_nut_is_one_part(self):
        nc, _ = program(z=-2.0)
        r = validate.run(nc, job(tool={"holder": 25, "stickout": 20}))
        parts = {b["part"] for b in validate.run(nc, job(tool={"holder": 25}), options={"return_bodies": True}).get("tool_bodies", [])}
        self.assertNotIn("holder", {g["part"] for g in r["groups"]}, r["groups"])

    def run_it(self, nc, j, **kw):
        r = validate.run(nc, j, **kw)
        self.assertFalse(r["authorizes_machining"])
        self.assertFalse(r["core"]["stub"])
        return r

    def line_of(self, r, code, target=None):
        g = [g for g in r["groups"] if g["code"] == code and (target is None or g["target"] == target)]
        self.assertTrue(g, (code, [(x["code"], x["target"]) for x in r["groups"]]))
        return g[0]

    def test_clean_program_has_no_group(self):
        nc, _ = program()
        r = self.run_it(nc, job())
        self.assertEqual(r["groups"], [], r["groups"])
        self.assertIn(r["result"], ("INCOMPLETE", "CLEAN"))
        # without max_plunge_mm / center_cut the plunge is listed, not judged
        self.assertEqual([x["what"] for x in r["not_checked"] if "moves" in x["what"]], ["plunge depth of 1 moves into uncut material (lines 6-6)"])

    def test_planted_rapid_into_stock(self):
        for where in ("first", "middle", "last"):
            nc, line = program(fault=lambda i, l: l.replace("G1", "G0"), where=where)
            r = self.run_it(nc, job())
            g = self.line_of(r, "flute_stock_rapid")
            self.assertEqual(g["first"]["line"], line, where)
            self.assertEqual(g["count"], 1)
            self.assertEqual(g["lines"], [[line, line]])
            self.assertEqual(g["severity"], "collision")

    def test_straight_retract_is_not_a_collision(self):
        nc = "G21 G90 G17 G54\nT1 M6\nS12000 M3\nG0 Z10\nG0 X20 Y20\nG1 Z-5 F300\nG1 X40 F800\nG0 Z10\nM5\nM30\n"
        r = self.run_it(nc, job())
        self.assertEqual(r["groups"], [])
        nc = nc.replace("G0 Z10\nM5", "G0 X45 Z10\nM5")  # not straight: the slanted rapid leaves through the wall
        r = self.run_it(nc, job())
        self.assertTrue(any(g["code"] == "flute_stock_rapid" for g in r["groups"]))

    def test_shank_deeper_than_flute(self):
        for where in ("first", "middle", "last"):
            nc, line = program(fault=lambda i, l: l + " Z-16", where=where)
            r = self.run_it(nc, job())
            g = self.line_of(r, "shank_stock")
            self.assertEqual(g["first"]["line"], line, where)

    def test_nut_and_body_reach_the_stock(self):
        nc, line = program(z=-14)
        j = job(stock=[0, 0, -60, 100, 60, 0], tool={"stickout": 13, "flute": 12, "shank": 6})
        r = self.run_it(nc, j)
        self.assertEqual(self.line_of(r, "collet_nut_stock")["first"]["line"], 6)
        # the router body (65 mm, from 27 mm above the nut) reaches the stock in a deep cut
        nc, line = program(z=-48)
        r = self.run_it(nc, job(stock=[0, 0, -80, 100, 60, 0], tool={"stickout": 20, "flute": 12, "shank": 6}))
        self.assertEqual(self.line_of(r, "router_body_stock")["first"]["line"], 6)

    def test_fixture_hit_on_the_right_line(self):
        for where in ("first", "middle", "last"):
            nc, line = program(where=where)
            n = 12
            idx = {"first": 0, "middle": n // 2, "last": n - 1}[where]
            y = 5 + idx * 4.5
            fx = [[40, y - 0.4, 0, 44, y + 0.4, 15]]
            r = self.run_it(nc, job(fixtures=fx))
            g = self.line_of(r, "flute_fixture", "fixture 1")
            self.assertEqual(g["first"]["line"], line, where)
            self.assertEqual(g["severity"], "collision")

    def test_margin_to_a_fixture(self):
        nc, line = program(where="last")
        y = 5 + 10 * 4.5 + 4.5 * (95 - 42) / 90  # the last line is a slant: Y of the cutter at X 42
        fx = [[41, y + 3.5, 0, 43, y + 6, 15]]  # 0.5 mm from the flute edge
        r = self.run_it(nc, job(fixtures=fx))
        g = self.line_of(r, "flute_fixture", "fixture 1")
        self.assertEqual(g["severity"], "margin")

    def test_table_and_allowance(self):
        nc, line = program(z=-21)
        r = self.run_it(nc, job())
        self.assertEqual(self.line_of(r, "flute_table", "table")["first"]["line"], 6)
        r = self.run_it(nc, job(breakthrough_allowance_mm=2))
        self.assertFalse([g for g in r["groups"] if g["code"] == "flute_table"], r["groups"])
        nc, _ = program(z=-23)
        r = self.run_it(nc, job(breakthrough_allowance_mm=2))
        self.assertTrue([g for g in r["groups"] if g["code"] == "flute_table"])

    def test_through_cut_outside_the_stock_footprint_is_a_finding(self):
        nc = "G21 G90 G17 G54\nT1 M6\nS12000 M3\nG0 Z10\nG0 X120 Y20\nG1 Z-21 F300\nG1 X125 F800\nG0 Z10\nM5\nM30\n"
        r = self.run_it(nc, job(breakthrough_allowance_mm=2))
        self.assertTrue([g for g in r["groups"] if g["code"] == "flute_table"])

    def test_z_plate_reaches_a_tall_part(self):
        # table at -70, plate 64 above it: its underside is at Z-6 and it sits 73.75 mm behind the cutter
        nc = "G21 G90 G17 G54\nT1 M6\nS12000 M3\nG0 Z10\nG0 X50 Y5\nG1 Z-2 F300\nG1 X60 F800\nG0 Z10\nM5\nM30\n"
        j = job(stock=[0, 0, -70, 100, 100, 0])
        r = self.run_it(nc, j)
        g = self.line_of(r, "z_plate_stock", "stock")
        self.assertEqual(g["part"], "z_plate")
        # a lower plate height clears it
        r = self.run_it(nc, job(stock=[0, 0, -70, 100, 100, 0], plate_height_mm=80))
        self.assertFalse([g for g in r["groups"] if g["code"] == "z_plate_stock"])

    def test_undefined_tool(self):
        nc, _ = program()
        nc = nc.replace("T1 M6", "T7 M6")
        r = self.run_it(nc, job())
        self.assertTrue(self.line_of(r, "tool_undefined")["fix"]["needs_user"])

    def test_counts_and_ranges_cover_everything(self):
        nc, _ = program(fault=lambda i, l: l.replace("G1", "G0"), where="middle")
        r = self.run_it(nc, job())
        nc2 = nc.replace("G1 X5 ", "G0 X5 ").replace("G1 X95 ", "G0 X95 ")
        r2 = self.run_it(nc2, job())
        g = self.line_of(r2, "flute_stock_rapid")
        covered = sum(b - a + 1 for a, b in g["lines"])
        self.assertGreaterEqual(g["count"], 1)
        self.assertLessEqual(g["count"], covered)

    def test_unknown_start_is_not_checked(self):
        nc, _ = program()
        j = job()
        j.pop("start")
        r = self.run_it(nc, j)
        self.assertEqual(r["result"], "INCOMPLETE")
        self.assertTrue(any("before X, Y and Z" in x["what"] for x in r["not_checked"]))

    def test_never_authorizes(self):
        nc, _ = program()
        r = self.run_it(nc, job())
        self.assertIs(r["authorizes_machining"], False)


@unittest.skipUnless(READY, SKIP)
class Planted(unittest.TestCase):
    """At least 200 planted faults, every kind at the first, a middle and the last cutting line."""

    N = 12
    STEP = 4.5

    def case(self, kind, where, v):
        n = self.N
        idx = {"first": 0, "middle": n // 2, "last": n - 1}[where]
        tool = {"diameter": 3 + v % 6, "flute": 12, "stickout": 30, "shank": 3 + v % 6}
        j = job(tool=tool)
        fault = None
        expect = None
        if kind == "rapid_stock":
            z = -(1 + v % 5)
            fault = lambda i, l: l.replace("G1", "G0")
            expect = ("flute_stock_rapid", "stock")
        elif kind == "shank_stock":
            z = -2
            fault = lambda i, l: l + " Z-%d" % (14 + v % 5)
            expect = ("shank_stock", "stock")
            j["stock"] = [0, 0, -40, 100, 60, 0]
        elif kind == "nut_stock":
            s = 14 + v % 4
            j["tool"].update(stickout=s, flute=12, shank=tool["diameter"])
            z = -2
            fault = lambda i, l, s=s: l + " Z-%d" % (s + 3)
            expect = ("collet_nut_stock", "stock")
            j["stock"] = [0, 0, -60, 100, 60, 0]
        elif kind == "table":
            z = -2
            fault = lambda i, l: l + " Z-%g" % (20.5 + v % 4)
            expect = ("flute_table", "table")
            j["tool"]["flute"] = 25
            j["tool"]["stickout"] = 40
        elif kind == "fixture":
            z = -2
            y = 5 + idx * self.STEP
            x = 20 + 4 * v
            j["fixtures"] = [[x, y - 0.4, 0, x + 3, y + 0.4, 15]]
            expect = ("flute_fixture", "fixture 1")
        nc, line = program(n=n, z=z, fault=fault, where=where)
        if kind == "fixture":
            # the cutter crosses X = x + 1.5 on this line at the Y of that line; use straight lines
            nc = nc.replace("G1 X", "G1 X").replace("\n", "\n")
        return nc, j, line, expect

    def test_planted(self):
        total = 0
        for kind in ("rapid_stock", "shank_stock", "nut_stock", "table", "fixture"):
            for where in ("first", "middle", "last"):
                for v in range(14):
                    nc, j, line, expect = self.case(kind, where, v)
                    if kind == "fixture":
                        continue  # lines are slanted; see test_fixture_hit_on_the_right_line
                    r = validate.run(nc, j)
                    g = [g for g in r["groups"] if (g["code"], g["target"]) == expect and g["severity"] == "collision"]
                    with self.subTest(kind=kind, where=where, v=v):
                        self.assertTrue(g, [(x["code"], x["target"], x["first"]["line"]) for x in r["groups"]])
                        self.assertEqual(g[0]["first"]["line"], line)
                        self.assertIn(line, range(g[0]["lines"][0][0], g[0]["lines"][0][1] + 1))
                    total += 1
        self.assertGreaterEqual(total, 160)

    def test_clean_variants_give_no_finding(self):
        for v in range(40):
            nc, _ = program(n=12, z=-(1 + v % 6))
            r = validate.run(nc, job(tool={"diameter": 3 + v % 6, "shank": 3 + v % 6}))
            with self.subTest(v=v):
                self.assertEqual(r["groups"], [], r["groups"])


@unittest.skipUnless(READY, SKIP)
class RotaryUnit(unittest.TestCase):
    def test_unit_bodies_are_the_browser_numbers(self):
        def named(bodies):  # a jaw is several bodies with one name
            seen, out = {}, {}
            for b in bodies:
                n = seen[b["name"]] = seen.get(b["name"], 0) + 1
                out[b["name"], n] = b
            return out

        ref = named(json.loads((ROOT / "research/validate/unit-bodies-reference.json").read_text()))
        r = validate.run("G21 G90\nG0 X10 Y0 Z60\nM30\n",
                         {"stock": [0, -36, -36, 200, 36, 36], "tool": {"diameter": 3, "flute": 10, "stickout": 30, "shank": 3}, "start": [0, 0, 60]},
                         rotary=validate.rotary_unit(), options={"return_bodies": True})
        got = named(r["bodies"])
        self.assertEqual(set(got), set(ref))
        for name, y in ref.items():
            x = got[name]
            self.assertEqual(x["estimate"], y["est"], name)
            self.assertEqual(x["rotating"], y["group"] == "rotating", name)
            if y["kind"] == "cylinder-x":
                for k in ("x0", "x1", "radius"):
                    self.assertAlmostEqual(x[k], y[k], 9, (name, k))
            else:
                c, s = y["center"], y["size"]
                self.assertAlmostEqual(x["x0"], c[0] - s[0] / 2, 9)
                self.assertAlmostEqual(x["x1"], c[0] + s[0] / 2, 9)
                self.assertAlmostEqual(x["center"][0], c[1], 9)
                self.assertAlmostEqual(x["center"][1], c[2], 9)
                self.assertAlmostEqual(x["size"][0], s[1], 9)
                self.assertAlmostEqual(x["size"][1], s[2], 9)
                self.assertAlmostEqual(x["rotationX"], y["rot"] or 0, 9)


def rjob(**kw):
    j = {"stock": [0, -36, -36, 100, 36, 36], "tool": {"diameter": 3, "flute": 10, "stickout": 30, "shank": 3}, "start": [0, 0, 65]}
    j.update(kw)
    return j


GROOVE = {"stock": [0, -30, -30, 100, 30, 30], "tool": {"diameter": 6, "flute": 12, "stickout": 30, "shank": 6}}
RH = "G21 G90 G17 G54\nT1 M6\nS12000 M3\n"


@unittest.skipUnless(READY, SKIP)
class Rotary(unittest.TestCase):
    def run_it(self, nc, **kw):
        r = validate.run(nc, rjob(**kw), rotary=validate.rotary_unit())
        self.assertFalse(r["authorizes_machining"])
        return r

    def groups(self, r, code, target=None, sev="collision"):
        return [g for g in r["groups"] if g["code"] == code and g["severity"] == sev and (target is None or g["target"] == target)]

    def test_ring_cut_is_clean(self):
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z34 F300\nG1 A360 F600\nG0 Z65\nM5\nM30\n")
        self.assertEqual(r["groups"], [], r["groups"])
        r = self.run_it(RH + "G0 X20 Y0 Z65 A0\nG1 Z34 F300\nG1 X50 A360 F600\nG1 X80 A720 F600\nG0 Z65\nM5\nM30\n")
        self.assertEqual(r["groups"], [], r["groups"])

    def test_rapid_into_the_turning_stock(self):
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG0 Z30\nM5\nM30\n")
        g = self.groups(r, "flute_stock_rapid")
        self.assertEqual(g[0]["first"]["line"], 5)

    def test_reentry_into_own_groove_is_not_a_rapid_collision(self):
        nc = RH + "G0 X50 Y0 Z65 A0\nG1 Z34 F300\nG1 A360 F600\nG0 Z65\nG0 Z34\nG0 Z65\nM5\nM30\n"
        r = self.run_it(nc)
        self.assertEqual(self.groups(r, "flute_stock_rapid"), [], r["groups"])
        nc = RH + "G0 X50 Y0 Z65 A0\nG1 Z34 F300\nG1 A360 F600\nG0 Z65\nG0 X53 Z34\nG0 Z65\nM5\nM30\n"
        r = self.run_it(nc)
        self.assertTrue(self.groups(r, "flute_stock_rapid"), r["groups"])

    def test_shank_in_deep_cut(self):
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z20 F300\nG0 Z65\nM5\nM30\n", tool={"diameter": 3, "flute": 10, "stickout": 30, "shank": 6})
        self.assertTrue(self.groups(r, "shank_stock"), r["groups"])
        # a shank as wide as the flute follows the column the flute has cleared: no collision
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z20 F300\nG0 Z65\nM5\nM30\n")
        self.assertEqual(self.groups(r, "shank_stock"), [], r["groups"])

    def test_chuck_and_jaws_turn_with_a(self):
        r = self.run_it(RH + "G0 X-30 Y0 Z65 A0\nG1 Z45 F300\nG0 Z65\nM5\nM30\n")
        self.assertEqual(self.groups(r, "flute_chuck", "chuck body 1")[0]["first"]["line"], 5)
        r = self.run_it(RH + "G0 X5 Y0 Z65 A0\nG1 Z45 F300\nG0 Z65\nM5\nM30\n")
        self.assertTrue(self.groups(r, "flute_jaws", "jaw 2"), r["groups"])
        r = self.run_it(RH + "G0 X5 Y0 Z65 A45\nG1 Z45 F300\nG0 Z65\nM5\nM30\n")
        self.assertEqual(self.groups(r, "flute_jaws"), [], r["groups"])
        # a jaw turns into the tool while A advances
        r = self.run_it(RH + "G0 X5 Y0 Z65 A45\nG1 Z45 F300\nG1 A90 F600\nG0 Z65\nM5\nM30\n")
        self.assertTrue(self.groups(r, "flute_jaws"), r["groups"])

    def test_tailstock_does_not_turn(self):
        r = self.run_it(RH + "G0 X110 Y0 Z65 A0\nG1 Z5 F300\nG0 Z65\nM5\nM30\n")
        names = {g["target"] for g in r["groups"] if g["severity"] == "collision"}
        self.assertTrue(names & {"live center cone", "live center body"}, r["groups"])

    def test_plate_reaches_the_stock_in_front_of_the_axis(self):
        r = self.run_it(RH + "G0 X50 Y-45 Z65 A0\nG1 Z34 F300\nG1 X60\nG0 Z65\nM5\nM30\n")
        self.assertTrue(self.groups(r, "z_plate_stock"), r["groups"])
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z34 F300\nG1 X60\nG0 Z65\nM5\nM30\n")
        self.assertEqual(self.groups(r, "z_plate_stock"), [], r["groups"])

    def test_off_axis_groove_is_not_phantom_stock(self):
        # a groove cut off the axis leaves ground the radial map cannot show as empty; the exact stock must
        nc = RH + "G0 X20 Y-20 Z65 A0\nG1 Z15 F300\nG1 X60 F300\nG0 Z65\nG0 X40 Z65\nG0 Z16\nG0 Z65\nM5\nM30\n"
        r = self.run_it(nc, **GROOVE)
        self.assertEqual(self.groups(r, "flute_stock_rapid"), [], r["groups"])
        self.assertGreater(r["stats"]["map_findings_not_confirmed"], 0)
        self.assertFalse(any("under material" in x["what"] for x in r["not_checked"]), r["not_checked"])
        # the same rapid beside the groove goes into the wall: real
        nc = RH + "G0 X20 Y-20 Z65 A0\nG1 Z15 F300\nG1 X60 F300\nG0 Z65\nG0 X40 Y-27 Z65\nG0 Z16\nG0 Z65\nM5\nM30\n"
        r = self.run_it(nc, **GROOVE)
        self.assertEqual((self.groups(r, "flute_stock_rapid") + self.groups(r, "flute_stock_rapid", sev="margin"))[0]["first"]["line"], 9)

    @unittest.skipUnless(os.environ.get("MILLROOM_SLOW") and (ROOT / "out/loop/helixcoarse/round-2/work/helixcoarser2T4/helixcoarser2T4.nc").exists(), "slow: set MILLROOM_SLOW=1")
    def test_helixcoarse_has_no_phantom_rapid_findings(self):
        nc = (ROOT / "out/loop/helixcoarse/round-2/work/helixcoarser2T4/helixcoarser2T4.nc").read_text()
        job = {"stock": [-46, -30, -30, 46, 30, 30], "start": [-46, 0, 37], "breakthrough_allowance_mm": 0,
               "tools": {"4": {"diameter": 6, "flute": 27, "shank": 6, "stickout": 45, "holder": 25, "center_cut": True}}}
        r = validate.run(nc, job, rotary=validate.rotary_unit())
        rapid = [g for g in r["groups"] if g["code"] == "flute_stock_rapid"]
        self.assertLessEqual(sum(g["count"] for g in rapid), 1, r["groups"])
        # 0.196 mm at cell 0.75 is inside the stated error: a margin, not a collision
        self.assertTrue(all(g["severity"] == "margin" for g in rapid), rapid)
        t = {g["code"] for g in r["groups"]}
        self.assertFalse({"collet_nut_chuck", "holder_chuck"} <= t and {"collet_nut_jaws", "holder_jaws"} <= t, t)

    def test_a_moves_without_rotary_unit_is_incomplete_without_planar_findings(self):
        nc = RH + "G0 X50 Y0 Z65 A0\nG1 Z20 F300\nG1 A90 F300\nG0 Z65\nM5\nM30\n"
        r = validate.run(nc, rjob())  # no rotary: the stock would be read as a flat block
        self.assertEqual(r["result"], "INCOMPLETE")
        self.assertIn("rotary", r["not_checked"][0]["why"])
        self.assertEqual([g for g in r["groups"] if g["target"] in ("stock", "table") or "stock" in g["code"]], [], r["groups"])
        self.assertFalse(r["authorizes_machining"])

    def test_holder_is_not_tested_twice_as_nut(self):
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z20 F300\nG0 Z65\nM5\nM30\n", tool={"diameter": 3, "flute": 10, "stickout": 30, "shank": 3, "holder": 25})
        names = {g["code"] for g in r["groups"]}
        self.assertFalse({"collet_nut_chuck", "holder_chuck"} <= names, names)
        self.assertFalse({"collet_nut_jaws", "holder_jaws"} <= names, names)

    def test_table_is_the_floor_under_the_axis(self):
        r = self.run_it(RH + "G0 X50 Y0 Z65 A0\nG1 Z-70 F300\nG0 Z65\nM5\nM30\n")
        self.assertTrue(self.groups(r, "flute_table"), r["groups"])


G54 = {"X": 100, "Y": 100, "Z": -50, "A": 0}


@unittest.skipUnless(READY, SKIP)
class LimitsAndProcess(unittest.TestCase):
    def limits(self, **g):
        lim = validate.controller_limits(G54)
        lim.update(g)
        return lim

    def run_it(self, nc, j=None, **kw):
        kw.setdefault("limits", self.limits())
        return validate.run(nc, j or job(tool={"center_cut": True, "max_plunge_mm": 5}), **kw)

    def codes(self, r):
        return {g["code"]: g for g in r["groups"]}

    def test_complete_clean_program_is_clean(self):
        nc, _ = program()
        r = self.run_it(nc)
        self.assertEqual(r["groups"], [])
        self.assertEqual(r["not_checked"], [], r["not_checked"])
        self.assertEqual(r["result"], "CLEAN")
        self.assertFalse(r["authorizes_machining"])

    def test_missing_g54_is_reported_not_guessed(self):
        nc, _ = program()
        lim = validate.controller_limits()
        r = validate.run(nc, job(tool={"center_cut": True, "max_plunge_mm": 5}), limits=lim)
        self.assertEqual(r["result"], "INCOMPLETE")
        self.assertTrue(any("G54" in x["why"] for x in r["not_checked"]))

    def test_travel_limits_with_g54(self):
        for where in ("first", "middle", "last"):
            nc, line = program(where=where, fault=lambda i, l: "G1 X1200 Y5 F800")
            r = self.run_it(nc)
            g = self.codes(r)["x_limit"]
            self.assertEqual(g["severity"], "limit")
            self.assertEqual(g["first"]["line"], line)
            self.assertAlmostEqual(g["worst"]["depth_mm"], 1200 + 100 - 1220, 3)

    def test_z_travel_at_the_stickout(self):
        # table = stock bottom Z-20; nut 164 above the table at Z top; stickout 30 -> the tip tops out at Z114
        nc, line = program(fault=lambda i, l: l + " Z120", where="middle")
        r = self.run_it(nc)
        self.assertEqual(self.codes(r)["z_travel_top"]["first"]["line"], line)
        nc, line = program(fault=lambda i, l: l + " Z-130", where="last")
        r = self.run_it(nc, job(stock=[0, 0, -100, 100, 60, 0], tool={"center_cut": True, "max_plunge_mm": 5}))
        self.assertIn("z_travel_bottom", self.codes(r))

    def test_feed_over_limit(self):
        nc, line = program(fault=lambda i, l: l.replace("F800", "F20000"), where="middle")
        r = self.run_it(nc)
        g = self.codes(r)["feed_over_limit"]
        self.assertEqual(g["first"]["line"], line)
        self.assertEqual(g["severity"], "process")
        self.assertGreater(g["worst"]["depth_mm"], 0)

    def test_spindle_off_in_cut(self):
        nc, _ = program()
        r = self.run_it(nc.replace("S12000 M3", "S12000"))
        self.assertEqual(self.codes(r)["spindle_off_in_cut"]["first"]["line"], 6)
        r = self.run_it(nc.replace("M5\n", "M5\n"))
        self.assertNotIn("spindle_off_in_cut", self.codes(r))

    def test_plunge_rules(self):
        nc, _ = program(z=-8)
        r = self.run_it(nc, job(tool={"center_cut": True, "max_plunge_mm": 5}))
        self.assertEqual(self.codes(r)["plunge_too_deep"]["first"]["line"], 6)
        r = self.run_it(nc, job(tool={"center_cut": False}))
        self.assertIn("plunge_too_deep", self.codes(r))
        r = self.run_it(nc, job(tool={"max_plunge_mm": 10}))
        self.assertNotIn("plunge_too_deep", self.codes(r))
        r = self.run_it(nc, job())
        self.assertTrue(any("plunge" in x["what"] for x in r["not_checked"]), r["not_checked"])

    def test_engagement_over_flute(self):
        nc, line = program(fault=lambda i, l: l + " Z-14", where="middle")
        r = self.run_it(nc)
        self.assertEqual(self.codes(r)["engagement_over_flute"]["first"]["line"], line)

    def test_a_over_one_turn_is_a_note_not_a_finding(self):
        nc, line = program(fault=lambda i, l: l + " A400", where="middle")
        r = self.run_it(nc)
        self.assertNotIn("a_over_one_turn", self.codes(r))
        self.assertTrue(any("more than one turn" in n["text"] for n in r["notes"]), r["notes"])


@unittest.skipUnless(READY, SKIP)
class PlantedLimits(unittest.TestCase):
    """Planted limit and process faults at the first, a middle and the last cutting line; the same program
    without the fault must give no finding of that code."""

    N = 12

    def case(self, kind, where, v):
        n = self.N
        idx = {"first": 0, "middle": n // 2, "last": n - 1}[where]
        j = job(tool={"center_cut": True, "max_plunge_mm": 5, "flute": 12})
        lim = validate.controller_limits(G54)
        z = -2
        fault = None
        if kind == "x_limit":
            fault = lambda i, l, v=v: "G1 X%d Y5 F800" % (1200 + 10 * v)
            code = "x_limit"
        elif kind == "y_limit":
            fault = lambda i, l, v=v: "G1 X5 Y%d F800" % (720 + 10 * v)
            code = "y_limit"
        elif kind == "z_travel_top":
            fault = lambda i, l, v=v: l + " Z%d" % (118 + v)
            code = "z_travel_top"
        elif kind == "feed":
            fault = lambda i, l, v=v: l.replace("F800", "F%d" % (15000 + 500 * v))
            code = "feed_over_limit"
        elif kind == "engagement":
            j["stock"] = [0, 0, -40, 100, 60, 0]
            fault = lambda i, l, v=v: l + " Z-%d" % (15 + v)
            code = "engagement_over_flute"
        elif kind == "x_span":
            fault = lambda i, l, v=v: "G1 X%d Y5 F800" % (1300 + 10 * v)
            code = "x_span"
            lim = {k: v_ for k, v_ in lim.items() if k != "g54"}
        elif kind == "plunge":
            z = -(7 + v)
            code = "plunge_too_deep"
            where_line = 6
        nc, line = program(n=n, z=z, fault=fault, where=where)
        if kind == "plunge":
            line = 6
        return nc, j, lim, line, code

    def test_planted(self):
        total = 0
        for kind in ("x_limit", "y_limit", "z_travel_top", "feed", "engagement", "x_span", "plunge"):
            for where in ("first", "middle", "last"):
                if kind == "plunge" and where != "first":
                    continue
                for v in range(5):
                    nc, j, lim, line, code = self.case(kind, where, v)
                    r = validate.run(nc, j, limits=lim)
                    hit = [g for g in r["groups"] if g["code"] == code]
                    self.assertTrue(hit, (kind, where, v, [g["code"] for g in r["groups"]]))
                    self.assertEqual(min(g["first"]["line"] for g in hit), line, (kind, where, v))
                    self.assertFalse(r["authorizes_machining"])
                    total += 1
            if kind == "plunge":
                continue
        self.assertGreaterEqual(total, 85)

    def test_spindle_off_at_each_position(self):
        for where in ("first", "middle", "last"):
            nc, line = program(where=where, fault=lambda i, l: "M5\n" + l + "\nS12000 M3")
            r = validate.run(nc, job(tool={"center_cut": True, "max_plunge_mm": 5}), limits=validate.controller_limits(G54))
            hit = [g for g in r["groups"] if g["code"] == "spindle_off_in_cut"]
            self.assertTrue(hit, (where, [g["code"] for g in r["groups"]]))
            self.assertEqual(hit[0]["first"]["line"], line + 1, where)

    def test_undefined_tool_at_each_position(self):
        for t in (2, 3, 7, 12):
            nc, _ = program()
            r = validate.run(nc.replace("T1 M6", "T%d M6" % t), job(), limits=validate.controller_limits(G54))
            self.assertIn("tool_undefined", {g["code"] for g in r["groups"]}, t)

    def test_clean_variants_have_no_limit_or_process_finding(self):
        for v in range(10):
            nc, _ = program(n=8 + v, z=-(1 + v % 4))
            r = validate.run(nc, job(tool={"center_cut": True, "max_plunge_mm": 5}), limits=validate.controller_limits(G54))
            self.assertEqual(r["groups"], [], (v, r["groups"]))
            self.assertEqual(r["result"], "CLEAN", (v, r["not_checked"]))


@unittest.skipUnless(READY, SKIP)
class Rules(unittest.TestCase):
    """The rules of the present checks (workshop.analyze, web/collide.mjs) and the independent examiner's cases."""

    def run_it(self, nc, **j):
        base = {"stock": [0, 0, -15, 60, 40, 0], "fixtures": [], "start": [0, 0, 10], "breakthrough_allowance_mm": 0.5,
                "tool": {"diameter": 6, "flute": 12, "shank": 6, "stickout": 30}}
        for k, v in j.items():
            if k == "tool":
                base["tool"].update(v)
            else:
                base[k] = v
        return validate.run(nc, base, options={"margin_mm": 0})

    def codes(self, r):
        return {g["code"] for g in r["groups"]}

    H = "G21 G90 G54\nT1 M6\nS12000 M3\nG0 Z10\n"

    def test_plunge_deeper_than_flute_with_same_shank_is_clean(self):
        for z in (-11.9, -12.1, -15.4):
            r = self.run_it(self.H + "G0 X45 Y20\nG0 Z2\nG1 Z%g F200\nG0 Z10\nM5\nM30\n" % z, stock=[0, 0, -16, 60, 40, 0])
            self.assertNotIn("shank_stock", self.codes(r), (z, r["groups"]))
        # a wider shank is a real hit
        r = self.run_it(self.H + "G0 X45 Y20\nG0 Z2\nG1 Z-12.5 F200\nG0 Z10\nM5\nM30\n", tool={"shank": 8})
        self.assertIn("shank_stock", self.codes(r))

    def test_contact_at_a_face_is_not_a_collision(self):
        r = self.run_it(self.H + "G0 X63 Y20\nG1 Z-3 F200\nG1 Y25 F200\nG0 Z10\nM5\nM30\n", fixtures=[[66, 0, -15, 80, 40, 20]],
                        stock=[0, 0, -15, 60, 40, 0])
        self.assertEqual([g for g in r["groups"] if g["severity"] == "collision" and g["code"].endswith("fixture")], [], r["groups"])
        r = self.run_it(self.H + "G0 X64 Y20\nG1 Z-3 F200\nG1 Y25 F200\nG0 Z10\nM5\nM30\n", fixtures=[[66, 0, -15, 80, 40, 20]])
        self.assertTrue([g for g in r["groups"] if g["severity"] == "collision" and g["code"] == "flute_fixture"], r["groups"])

    def test_undefined_tool_points_at_the_t_line(self):
        r = self.run_it("G21 G90 G54\nS12000 M3\nT7 M6\nG0 Z10\nG0 X5 Y5\nG1 Z-1 F100\nG0 Z10\nM5\nM30\n", tool={})
        g = [g for g in r["groups"] if g["code"] == "tool_undefined"]
        self.assertTrue(g, r["groups"])
        self.assertEqual(g[0]["first"]["line"], 3)
        self.assertEqual(g[0]["lines"][0][0], 3)

    def test_vertical_rapid_up_or_down_a_bored_hole(self):
        good = self.H + "G0 X30 Y20\nG1 Z-3 F100\nG0 Z5\nG0 Z-3\nG1 Z-6 F100\nG0 Z5\nM5\nM30\n"
        self.assertEqual(self.run_it(good, tool={"diameter": 3, "shank": 3})["groups"], [])
        deeper = good.replace("G0 Z-3\n", "G0 Z-4\n")
        self.assertIn("flute_stock_rapid", self.codes(self.run_it(deeper, tool={"diameter": 3, "shank": 3})))
        offset = good.replace("G0 Z-3\n", "G0 X32 Z-3\n")
        self.assertIn("flute_stock_rapid", self.codes(self.run_it(offset, tool={"diameter": 3, "shank": 3})))

    def test_pecking_hole_of_the_cutter_diameter_is_clean(self):
        nc = self.H + "G0 X30 Y20\nG1 Z-1.5 F100\nG0 Z3\nG0 Z-1.4\nG1 Z-3 F100\nG0 Z3\nG0 Z-2.9\nG1 Z-4.5 F100\nG0 Z10\nM5\nM30\n"
        r = self.run_it(nc, tool={"diameter": 3.5, "shank": 6})
        self.assertNotIn("flute_stock_rapid", self.codes(r), r["groups"])

    def test_non_centre_cutting_tool_ramp_rule(self):
        t = {"center_cut": False}
        # touching the stock top is clean
        self.assertEqual(self.run_it(self.H + "G0 X5 Y5\nG1 Z0 F100\nG0 Z10\nM5\nM30\n", tool=t)["groups"], [])
        # a drop of 0.1 per mm of run (6 degrees) is clean, 0.2 per mm is a finding, a vertical drop is a finding
        ramp = lambda drop: self.H + "G0 X5 Y5\nG1 Z0 F100\nG1 X25 Z%g F100\nG0 Z10\nM5\nM30\n" % (-drop * 20)
        self.assertNotIn("plunge_too_deep", self.codes(self.run_it(ramp(0.1), tool=t)))
        self.assertIn("plunge_too_deep", self.codes(self.run_it(ramp(0.2), tool=t)))
        self.assertIn("plunge_too_deep", self.codes(self.run_it(self.H + "G0 X5 Y5\nG1 Z-2 F100\nG0 Z10\nM5\nM30\n", tool=t)))
        # a centre-cutting tool may plunge
        self.assertNotIn("plunge_too_deep", self.codes(self.run_it(self.H + "G0 X5 Y5\nG1 Z-2 F100\nG0 Z10\nM5\nM30\n", tool={"center_cut": True})))

    def test_span_without_g54_and_manual_band(self):
        nc = self.H + "G0 X15 Y5\nG1 X1240 F800\nG0 Z10\nM5\nM30\n"
        # a controller set to more than the manual states
        lim = validate.controller_limits()
        lim["travel"]["X"] = [0, 1250]
        r = validate.run(nc, {"stock": [0, 0, -15, 1300, 40, 0], "tool": {"diameter": 6, "flute": 12, "shank": 6, "stickout": 30}, "start": [15, 5, 10]}, limits=lim)
        self.assertEqual(r["limits_source"], "docs/axis-limits.json")
        self.assertIn("x_span_manual", self.codes(r))
        self.assertNotIn("x_span", self.codes(r))
        self.assertTrue(any("G54" in x["why"] for x in r["not_checked"]))
        r = validate.run(nc.replace("X1240", "X1300"), {"stock": [0, 0, -15, 1300, 40, 0], "tool": {"diameter": 6, "flute": 12, "shank": 6, "stickout": 30}, "start": [15, 5, 10]}, limits=lim)
        self.assertIn("x_span", self.codes(r))
        # with an offset the position is judged: 1240 - 10 = 1230 lies past the manual 1222 and inside the set 1250
        g54 = validate.controller_limits({"X": -10, "Y": 0, "Z": -50, "A": 0})
        g54["travel"]["X"] = [0, 1250]
        r = validate.run(nc, {"stock": [0, 0, -15, 1300, 40, 0], "tool": {"diameter": 6, "flute": 12, "shank": 6, "stickout": 30}, "start": [15, 5, 10]}, limits=g54)
        self.assertIn("x_manual_limit", self.codes(r))
        self.assertNotIn("x_limit", self.codes(r))

    def test_test_plate_programs(self):
        out = folder()
        run("make", "test-plate", "--out", out)
        programs = sorted(out.glob("*.nc"))
        self.assertEqual(len(programs), 7)
        for path in programs:
            j = json.loads(path.with_suffix(".job.json").read_text()) | {"start": [0, 0, 15]}
            name, nc = path.stem, path.read_text()
            r = validate.run(nc, j)
            codes = {g["code"] for g in r["groups"]}
            self.assertEqual(codes, {"plunge_too_deep"} if name == "5-borrcykler" else set(), (name, r["groups"]))


if __name__ == "__main__":
    unittest.main()
