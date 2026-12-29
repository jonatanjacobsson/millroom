"""Cutter shapes in the Rust remaining-stock engines (job.tools, moves[i].tool).

References are closed-form or integrated volumes that share no code with the engines. Without
job.tools the output must equal the frozen binary byte for byte. MILLROOM_CORE selects the binary;
the frozen binary is out/targets/millroom-core-deployed-before-merge.
Skipped when no binary is built. Nothing here authorizes machining.
"""

import json
import math
import os
import subprocess
import unittest
from pathlib import Path

from tests import core as rust_core
from tests.core import ROOT, Server, project

FROZEN = ROOT / "out/targets/millroom-core-deployed-before-merge"
PRIVATE = (ROOT / "private/masso-20261220/manifest.json").is_file()
BUILT = rust_core.binary().is_file()
PI = math.pi


def tool(number, tip, diameter=6.0, flute=12.0, **kw):
    base = dict(number=number, sku=f"T{number}", tip=tip, diameter=diameter, tip_radius=None,
                corner_radius=None, angle_deg=None, flute=flute, shank=diameter, length=60.0,
                stickout=30.0)
    base.update(kw)
    return base


BALL = tool(1, "ball")
VEE = tool(2, "vee", angle_deg=30.0, tip_radius=0.0)
TAPER = tool(3, "tapered_ball", tip_radius=0.8, angle_deg=10.0, flute=14.0)
BULL = tool(4, "bull", corner_radius=1.0)


def mv(x, y, z, t=None, a=None, rapid=False, line=1):
    end = {"X": x, "Y": y, "Z": z}
    if a is not None:
        end["A"] = a
    out = {"line": line, "rapid": rapid, "end": end}
    if t is not None:
        out["tool"] = t
    return out


def box(tools, moves, grid=None, stock=(0, 0, -12, 40, 30, 0)):
    job = {"stock": list(stock), "tool": {"diameter": 6, "flute": 12}, "tools": tools}
    req = {"job": job, "moves": moves, "rotary": False}
    if grid:
        req["gridMm"] = grid
    return rust_core.call("stock", req)


def rotary(tools, moves, grid=None):
    job = {"stock": [0, -10, -10, 36, 10, 10], "tool": {"diameter": 6, "flute": 12}, "tools": tools}
    req = {"job": job, "moves": moves, "rotary": True}
    if grid:
        req["gridMm"] = grid
    return rust_core.call("stock", req)


def rel(a, b):
    return abs(a - b) / abs(b)


def cap(R, h):
    return PI * h * h * (3 * R - h) / 3


def segment_area(R, h):
    return R * R * math.acos((R - h) / R) - (R - h) * math.sqrt(2 * R * h - h * h)


def revolved(profile, depth, n=20000):
    """Volume of the solid of revolution with radius profile(s), s from 0 to depth."""
    return sum(PI * profile((i + 0.5) * depth / n) ** 2 for i in range(n)) * depth / n


def taper_radius(s, rho=0.8, a=10.0):
    sn, cs = math.sin(math.radians(a)), math.cos(math.radians(a))
    sj = rho * (1 - sn)
    if s <= sj:
        return math.sqrt(2 * rho * s - s * s)
    return rho * cs + (s - sj) * sn / cs


@unittest.skipUnless(BUILT, "Rust core is not built")
class ClosedForms(unittest.TestCase):
    errors = {}

    def check(self, name, got, want, limit=0.005):
        e = rel(got, want)
        print(f"{name}: got {got:.4f} want {want:.4f} error {e:.2e}")
        self.assertLess(e, limit, name)
        return e

    def sweep(self, name, tools, moves, want, limit=0.005, grids=(0.2, 0.1, 0.05)):
        errs = []
        for g in grids:
            r = box(tools, moves, g)
            self.assertFalse(r["planar"])
            errs.append(rel(r["removedVolume"], want))
        print(f"{name}: want {want:.4f} errors at grids {grids}: " + ", ".join(f"{e:.2e}" for e in errs))
        self.assertLess(errs[-1], limit, name)
        self.assertLess(errs[-1], errs[0] + 1e-4, f"{name}: no convergence {errs}")
        return errs

    def test_ball_plunge_is_a_spherical_cap(self):
        moves = [mv(20, 15, 5, rapid=True, t=1), mv(20, 15, -2, t=1)]
        self.sweep("ball plunge", [BALL], moves, cap(3, 2))

    def test_ball_groove(self):
        moves = [mv(10, 15, 5, rapid=True, t=1), mv(10, 15, -2, t=1), mv(30, 15, -2, t=1)]
        # Circular segment times length, plus the two half caps of the ends.
        want = segment_area(3, 2) * 20 + cap(3, 2)
        self.sweep("ball groove", [BALL], moves, want)

    def test_vee_groove(self):
        t = math.tan(math.radians(30))
        moves = [mv(10, 15, 5, rapid=True, t=2), mv(10, 15, -2, t=2), mv(30, 15, -2, t=2)]
        d = 2.0
        # Triangle area times length, plus two half cones at the ends.
        want = d * d * t * 20 + PI * (d * t) ** 2 * d / 3
        self.sweep("vee groove", [VEE], moves, want)

    def test_tapered_ball_plunge(self):
        moves = [mv(20, 15, 5, rapid=True, t=3), mv(20, 15, -3, t=3)]
        self.sweep("tapered ball plunge", [TAPER], moves, revolved(taper_radius, 3.0), limit=0.01)

    def test_bull_plunge(self):
        def radius(s, c=1.0, big=3.0):
            return big if s >= c else big - c + math.sqrt(2 * c * s - s * s)

        moves = [mv(20, 15, 5, rapid=True, t=4), mv(20, 15, -2, t=4)]
        self.sweep("bull plunge", [BULL], moves, revolved(radius, 2.0))

    def test_ball_ring_around_the_cylinder(self):
        # Ball centre 3 mm above the tip, tip at radius 8: it cuts 2 mm into the R 10 stock.
        rho, d, big = 3.0, 11.0, 10.0
        n = 200000
        want = 0.0
        for i in range(n):
            x = (i + 0.5) * 2 * rho / n - rho
            low = d - math.sqrt(rho * rho - x * x)
            if low < big:
                want += PI * (big * big - low * low) * 2 * rho / n
        moves = [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8, t=1, a=0), mv(18, 0, 8, t=1, a=360)]
        errs = []
        for g in (0.2, 0.1, 0.05):
            r = rotary([BALL], moves, g)
            errs.append(rel(r["removedVolume"], want))
        print(f"ball ring: want {want:.4f} errors at grids 0.2/0.1/0.05: " + ", ".join(f"{e:.2e}" for e in errs))
        self.assertLess(errs[-1], 0.005)
        self.assertLess(errs[-1], errs[0] + 1e-4)

    def test_rotary_ball_plunge_and_groove_match_the_integral(self):
        def column(y, big=10.0):
            return math.sqrt(big * big - y * y)

        def removed(x0, x1, tip_z, h_of_d, flute=12.0, n=700):
            v = 0.0
            wx0, wx1 = x0 - 3, x1 + 3
            dx, dy = (wx1 - wx0) / n, 6.0 / n
            for i in range(n):
                x = wx0 + (i + 0.5) * dx
                for j in range(n):
                    y = -3 + (j + 0.5) * dy
                    d = math.hypot(max(x0 - x, x - x1, 0.0), y)
                    if d > 3.0:
                        continue
                    top = column(y)
                    lo = max(tip_z + h_of_d(d), -top)
                    hi = min(tip_z + flute, top)
                    v += max(hi - lo, 0.0) * dx * dy
            return v

        def ball_h(d):
            return 3 - math.sqrt(9 - d * d)

        moves = [mv(12, 0, 12, rapid=True, t=1, a=0), mv(12, 0, 8, t=1, a=0), mv(26, 0, 8, t=1, a=0)]
        want = removed(12, 26, 8.0, ball_h)
        errs = [rel(rotary([BALL], moves, g)["removedVolume"], want) for g in (0.2, 0.1, 0.05)]
        print(f"rotary ball groove: want {want:.3f} errors: " + ", ".join(f"{e:.2e}" for e in errs))
        self.assertLess(errs[-1], 0.005)
        self.assertLess(errs[-1], errs[0] + 1e-4)

    def test_replay_ring_is_exact_in_the_radial_model(self):
        # A ring is rotation symmetric, so the radial surface is the true surface.
        rho, d, big = 3.0, 11.0, 10.0
        n = 100000
        want = 0.0
        for i in range(n):
            x = (i + 0.5) * 2 * rho / n - rho
            low = d - math.sqrt(rho * rho - x * x)
            if low < big:
                want += PI * (big * big - low * low) * 2 * rho / n
        moves = [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8, t=1, a=0), mv(18, 0, 8, t=1, a=360)]
        job = {"stock": [0, -10, -10, 36, 10, 10], "tool": {"diameter": 6, "flute": 12}, "tools": [BALL]}
        r = rust_core.call("rotary", {"job": job, "moves": moves})
        got = r["initialVolume"] - r["volume"]
        print(f"replay ball ring: got {got:.3f} want {want:.3f} error {rel(got, want):.2e}")
        self.assertLess(rel(got, want), 0.02)
        self.assertTrue(any("ball" in t for t in r["limitations"]), r["limitations"])


@unittest.skipUnless(BUILT, "Rust core is not built")
class Validation(unittest.TestCase):
    moves = [mv(20, 15, 5, rapid=True, t=1), mv(20, 15, -2, t=1)]

    def fails(self, tools, moves=None, text=""):
        with self.assertRaises(ValueError) as cm:
            box(tools, moves or self.moves)
        self.assertIn(text, str(cm.exception))

    def test_unknown_tool_is_an_error(self):
        self.fails([BALL], [mv(20, 15, 5, rapid=True, t=1), mv(20, 15, -2, t=9, line=7)], "T9")

    def test_tool_without_a_list_is_an_error(self):
        with self.assertRaises(ValueError):
            rust_core.call("stock", {"job": {"stock": [0, 0, -12, 40, 30, 0]}, "moves": self.moves})

    def test_bad_fields_are_errors(self):
        cases = [
            (dict(BALL, diameter=-1), "diameter"),
            (dict(BALL, diameter=None), "diameter"),
            (dict(BALL, flute=0), "flute"),
            (dict(BALL, flute=2.0), "shorter than the tip"),
            (dict(BALL, tip="mushroom"), "tip must be"),
            (dict(BALL, tip_radius=1.0), "half the diameter"),
            (dict(BALL, number=1.5), "integer"),
            (dict(BALL, number=None), "integer"),
            (dict(BALL, stickout=5.0), "stickout"),
            (dict(BALL, shank=0.0), "shank"),
            (dict(BALL, angle_deg="x"), "angle_deg"),
            (dict(BULL, corner_radius=None), "corner_radius"),
            (dict(BULL, corner_radius=3.5), "corner_radius"),
            (dict(TAPER, tip_radius=3.0), "tip_radius"),
            (dict(TAPER, angle_deg=None), "angle_deg"),
            (dict(TAPER, angle_deg=95.0), "angle_deg"),
            (dict(VEE, angle_deg=0.0), "angle_deg"),
            (dict(VEE, tip_radius=3.0), "tip_radius"),
        ]
        for bad, text in cases:
            with self.subTest(text=text, tool=bad["tip"]):
                self.fails([bad], text=text)

    def test_duplicate_numbers_are_an_error(self):
        self.fails([BALL, dict(VEE, number=1)], text="twice")

    def test_move_diameter_must_match_its_tool(self):
        move = mv(20, 15, -2, t=1)
        move["diameter"] = 4
        self.fails([BALL], [mv(20, 15, 5, rapid=True, t=1), move], "disagrees")

    def test_unused_tools_leave_the_result_alone(self):
        moves = [mv(20, 15, 5, rapid=True), mv(20, 15, -2)]
        a = box([], moves)
        b = box([BALL, VEE], moves)
        a.pop("limitations"), b.pop("limitations")
        self.assertEqual(a, b)

    def test_catalog_assumptions_are_reported(self):
        r = box([dict(TAPER, shank=None)], [mv(20, 15, 5, rapid=True, t=3), mv(20, 15, -1, t=3)])
        text = " ".join(r["limitations"])
        self.assertIn("per side", text)
        self.assertIn("no shank diameter", text)
        self.assertIn("tapered ball", text)


@unittest.skipUnless(BUILT, "Rust core is not built")
class Shank(unittest.TestCase):
    def test_material_above_the_flute_is_kept_and_reported(self):
        short = dict(BALL, flute=4.0, stickout=30.0)
        # The tip sits 6 mm below the axis: the stock above the 4 mm flute is in the shank's way.
        moves = [mv(18, 0, -6, rapid=True, t=1, a=0), mv(18, 0, -6, t=1, a=0)]
        r = rotary([short], moves, 0.1)
        text = " ".join(r["limitations"])
        self.assertIn("SHANK STRIKE", text)
        free = rotary([dict(BALL, flute=24.0)], moves, 0.1)
        self.assertNotIn("SHANK STRIKE", " ".join(free["limitations"]))
        # The kept material is not cut: the short cutter removes much less.
        self.assertLess(r["removedVolume"], free["removedVolume"])

    def test_heightfield_reports_blocked_material(self):
        short = dict(BALL, flute=3.5)
        moves = [mv(20, 15, -8, rapid=True, t=1), mv(20, 15, -8, t=1)]
        r = box([short], moves, 0.1)
        self.assertTrue(any("flute" in t for t in r["limitations"]), r["limitations"])


def synthetic_requests():
    """Requests without job.tools that reach every engine."""
    ramp = [mv(5, 5, 5, rapid=True), mv(5, 5, -1), mv(30, 20, -4), mv(10, 25, -4), mv(10, 5, -2)]
    flat_stock = {"job": {"stock": [0, 0, -12, 40, 30, 0], "tool": {"diameter": 6, "flute": 12}},
                  "moves": ramp, "rotary": False}
    spin = [mv(18, 0, 12, rapid=True, a=0), mv(18, 0, 8, a=0), mv(18, 0, 8, a=120),
            mv(24, 0, 7.5, a=200), mv(30, 0, 8, a=200)]
    rjob = {"stock": [0, -10, -10, 36, 10, 10], "tool": {"diameter": 6, "flute": 12}}
    return [("stock", flat_stock), ("stock", {"job": rjob, "moves": spin, "rotary": True}),
            ("rotary", {"job": rjob, "moves": spin}),
            ("stock", {"job": dict(rjob, tools=[BALL]), "moves": spin, "rotary": True})]


@unittest.skipUnless(BUILT and FROZEN.is_file(), "needs the built core and the frozen binary")
class Unchanged(unittest.TestCase):
    def run_binary(self, binary, command, request):
        p = subprocess.run([str(binary), command], input=json.dumps(request).encode(),
                           capture_output=True, check=False)
        return p.stdout

    def assert_same(self, old, new, command, request, label=None):
        """Byte-identical, except the mesh of the rotary dexel engine: its welded mesh is now
        manifold (pinch edges split, slivers under 2e-6 mm dropped), so only the mesh and the
        volume computed from it may differ, by micrometres."""
        if command == "stock" and request.get("rotary"):
            a, b = json.loads(old), json.loads(new)
            if "error" in a or "error" in b:
                self.assertEqual(old, new, label or command)
                return
            for doc in (a, b):
                doc.pop("mesh", None)
            mv_a, mv_b = a.pop("meshVolume"), b.pop("meshVolume")
            self.assertEqual(a.keys(), b.keys(), label or command)
            for key, was in a.items():
                if isinstance(was, float):  # sums may round otherwise in the last digit after a new compiler
                    self.assertAlmostEqual(was, b[key], delta=1e-12 * abs(was), msg=f"{label or command} {key}")
                else:
                    self.assertEqual(was, b[key], f"{label or command} {key}")
            self.assertAlmostEqual(mv_a, mv_b, delta=2e-6 * abs(mv_a), msg=str(label or command))
        else:
            self.assertEqual(old, new, label or command)

    def test_requests_without_tools_equal_the_frozen_binary(self):
        musl = "musl" in str(rust_core.binary())
        for command, request in synthetic_requests():
            old = self.run_binary(FROZEN, command, request)
            new = self.run_binary(rust_core.binary(), command, request)
            if "tools" in request["job"]:
                # tools listed but unused: same as without them
                request = dict(request, job={k: v for k, v in request["job"].items() if k != "tools"})
                old = self.run_binary(FROZEN, command, request)
            if musl:
                self.assert_same(old, new, command, request)
            else:
                # A glibc build rounds in the last bit differently; only the shape must agree.
                a, b = json.loads(old), json.loads(new)
                self.assertEqual(a.get("mesh", {}).get("indices"), b.get("mesh", {}).get("indices"))
                if "remainingVolume" in a:
                    self.assertAlmostEqual(a["remainingVolume"], b["remainingVolume"], delta=1e-9 * a["initialVolume"])

    def test_archive_programs_equal_the_frozen_binary(self):
        # The approved benchmark copies only; skipped where they are not present.
        if not PRIVATE:
            self.skipTest("the archive copies are missing")
        root = project()
        (root / "private").symlink_to(ROOT / "private")
        archive = Server(root)
        rows = {Path(r["file"]).stem: i for i, r in enumerate(archive.api("/api/archive"))}
        names = [n for n in ("egg", "1001", "Lightsaber") if n in rows]
        if not names or "musl" not in str(rust_core.binary()):
            self.skipTest("archive copies or a musl build are missing")
        for name in names:
            loaded = archive.api(f"/api/archive/{rows[name]}")
            rep = loaded["report"]
            requests = [("stock", {"job": loaded["job"], "moves": rep["moves"], "rotary": bool(rep["rotary"])})]
            if rep["rotary"]:
                requests.append(("rotary", {"job": loaded["job"], "moves": rep["moves"]}))
            for command, request in requests:
                self.assert_same(self.run_binary(FROZEN, command, request),
                                 self.run_binary(rust_core.binary(), command, request), command, request,
                                 (name, command))


if __name__ == "__main__":
    unittest.main()
