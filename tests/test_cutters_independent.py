"""Independent checks of the cutter-shape stock engines (job.tools, moves[i].tool).

Nothing here shares code or numbers with tests/test_rust_cutters.py or the crate tests. The
references are brute force: a swept Z envelope for three axes, point-in-swept-cutter lattices for
rotary, a closed-form plunge union, an analytic strike integral and an analytic surface of
revolution measured with tests/part_check.py. Nothing here authorizes machining.

Binary: CUTTERS_CORE, else MILLROOM_CORE, else the build in rust/target. The frozen reference is
out/targets/millroom-core-deployed-before-merge.
The default run takes under 30 s on an idle machine; CUTTERS_SLOW=1 adds finer and larger cases.

Known findings are written as expectedFailure tests so that a fix turns them into failures to remove.
(Currently the mesh findings only; the false-strike finding is fixed.)
"""

import collections
import json
import math
import os
import random
import re
import subprocess
import unittest
from pathlib import Path

try:
    import numpy as np
    from tests import part_check as pc
    from tests.test_part_check import outward, revolve
except ImportError:  # pragma: no cover
    np = None

ROOT = Path(__file__).resolve().parents[1]
FROZEN = ROOT / "out/targets/millroom-core-deployed-before-merge"  # the core before job.tools existed
CHECK = ROOT / "rust/target/x86_64-unknown-linux-musl/release/millroom-core"
CORE = Path(os.environ.get("CUTTERS_CORE") or os.environ.get("MILLROOM_CORE") or CHECK)
SLOW = bool(os.environ.get("CUTTERS_SLOW"))
READY = np is not None and CORE.is_file()


def call(command, request, binary=None):
    p = subprocess.run([str(binary or CORE), command], input=json.dumps(request).encode(),
                       capture_output=True, check=False)
    out = json.loads(p.stdout or b"null")
    if not isinstance(out, dict) or out.get("error"):
        raise ValueError(f"{command}: {out.get('error') if isinstance(out, dict) else p.stderr[:200]}")
    return out


def raw(command, request, binary):
    return subprocess.run([str(binary), command], input=json.dumps(request).encode(),
                          capture_output=True, check=False).stdout


def same_result(old, new):
    """Byte for byte the same, except the dexel mesh: its topology was mended after the frozen core (no edge
    with four faces any more). There the volume must agree and every new edge must join exactly two faces."""
    if old == new:
        return True
    old, new = json.loads(old), json.loads(new)
    if "dexel" not in (old.get("method"), new.get("method")):
        return False
    import base64
    a, b = old.pop("mesh"), new.pop("mesh")
    va, vb = old.pop("meshVolume"), new.pop("meshVolume")
    f = b["indices"]
    f = np.frombuffer(base64.b64decode(f), "<u4") if isinstance(f, str) else np.array(f)
    f = f.reshape(-1, 3)
    edges = np.sort(np.concatenate([f[:, [0, 1]], f[:, [1, 2]], f[:, [2, 0]]]), axis=1)
    counts = np.unique(edges, axis=0, return_counts=True)[1]
    return old == new and set(a) == set(b) and abs(va - vb) < 1e-6 * abs(va) and set(counts.tolist()) == {2}


# ------------------------------------------------------------------ cutters and requests
def tool(number, tip, diameter=6.0, flute=12.0, **kw):
    base = dict(number=number, sku=f"IND{number}", tip=tip, diameter=diameter, tip_radius=None,
                corner_radius=None, angle_deg=None, flute=flute, shank=diameter, length=60.0,
                stickout=30.0)
    base.update(kw)
    return base


BALL = tool(1, "ball")
VEE = tool(2, "vee", angle_deg=30.0, tip_radius=0.0)
TAPER = tool(3, "tapered_ball", tip_radius=0.8, angle_deg=10.0, flute=14.0)
BULL = tool(4, "bull", corner_radius=1.0)


def height(c):
    """Own formula of the cutter surface height above the tip at distance r (vectorised)."""
    R = c["diameter"] / 2

    def h(r):
        r = np.asarray(r, float)
        if c["tip"] == "ball":
            return R - np.sqrt(np.maximum(R * R - r * r, 0))
        if c["tip"] == "bull":
            k = c["corner_radius"]
            return np.where(r <= R - k, 0.0, k - np.sqrt(np.maximum(k * k - (r - R + k) ** 2, 0)))
        if c["tip"] == "vee":
            return np.maximum(r - (c["tip_radius"] or 0.0), 0) / math.tan(math.radians(c["angle_deg"]))
        rho, a = c["tip_radius"], math.radians(c["angle_deg"])
        s, co = math.sin(a), math.cos(a)
        return np.where(r <= rho * co, rho - np.sqrt(np.maximum(rho * rho - r * r, 0)),
                        rho * (1 - s) + (r - rho * co) * co / s)
    return h


def mv(x, y, z, t=None, a=None, rapid=False, line=1):
    end = {"X": x, "Y": y, "Z": z}
    if a is not None:
        end["A"] = a
    out = {"line": line, "rapid": rapid, "end": end}
    if t is not None:
        out["tool"] = t
    return out


def box(tools, moves, grid=None, command="stock", stock=(0, 0, -12, 40, 30, 0)):
    job = {"stock": list(stock), "tool": {"diameter": 6, "flute": 12}}
    if tools is not None:
        job["tools"] = tools
    req = {"job": job, "moves": moves, "rotary": False}
    if grid:
        req["gridMm"] = grid
    return call(command, req)


ROTARY_STOCK = [0, -10, -10, 36, 10, 10]


def rotary(tools, moves, grid=None):
    job = {"stock": ROTARY_STOCK, "tool": {"diameter": 6, "flute": 12}}
    if tools is not None:
        job["tools"] = tools
    req = {"job": job, "moves": moves, "rotary": True}
    if grid:
        req["gridMm"] = grid
    return call("stock", req)


def rel(got, want):
    return abs(got - want) / abs(want)


# ------------------------------------------------------------------ references
def dense(p0, p1, step):
    p0, p1 = np.asarray(p0, float), np.asarray(p1, float)
    n = max(1, int(math.ceil(np.abs(p1[:3] - p0[:3]).max() / step)))
    return [p0 + (p1 - p0) * i / n for i in range(n + 1)]


def swept_height_volume(passes, tools, cell=0.1, extent=(40, 30), top=0.0, bottom=-12.0):
    """Material removed from a slab (heightfield stock) by tool poses: min over poses of z + h(r)."""
    xs = np.arange(cell / 2, extent[0], cell)
    ys = np.arange(cell / 2, extent[1], cell)
    X, Y = np.meshgrid(xs, ys, indexing="ij")
    Z = np.full(X.shape, top)
    for number, poses in passes:
        h, R = height(tools[number]), tools[number]["diameter"] / 2
        for px, py, pz in poses:
            i0, i1 = int(max(px - R, 0) / cell), int(min(px + R, extent[0]) / cell) + 1
            j0, j1 = int(max(py - R, 0) / cell), int(min(py + R, extent[1]) / cell) + 1
            sx, sy = X[i0:i1, j0:j1], Y[i0:i1, j0:j1]
            r = np.hypot(sx - px, sy - py)
            low = np.where(r <= R, pz + h(np.minimum(r, R)), np.inf)
            Z[i0:i1, j0:j1] = np.minimum(Z[i0:i1, j0:j1], low)
    return float((top - np.maximum(Z, bottom)).sum() * cell * cell)


def rotary_lattice(passes, tools, x_range, step=0.3, pose_step=0.2, radius=10.0):
    """Volume removed from the cylinder: a lattice of points, each tested against dense tool poses.
    A pass is (tool number, (x, y, z, a) start, (x, y, z, a) end); poses are linear in all four."""
    x0, x1 = x_range
    xs = np.arange(x0 + step / 2, x1, step)
    ys = np.arange(-radius + step / 2, radius, step)
    X, Y, Z = np.meshgrid(xs, ys, ys, indexing="ij")
    m = Y * Y + Z * Z <= radius * radius
    qx, qy, qz = X[m], Y[m], Z[m]
    alive = np.ones(len(qx), bool)
    for number, p0, p1 in passes:
        c = tools[number]
        h, R, fl = height(c), c["diameter"] / 2, c["flute"]
        p0, p1 = np.asarray(p0, float), np.asarray(p1, float)
        reach = max(abs(p1[0] - p0[0]), abs(p1[1] - p0[1]), abs(p1[2] - p0[2]),
                    abs(p1[3] - p0[3]) * math.pi / 180 * radius)
        n = max(1, int(math.ceil(reach / pose_step)))
        for i in range(n + 1):
            p = p0 + (p1 - p0) * i / n
            a = math.radians(p[3])
            s, co = math.sin(a), math.cos(a)
            idx = np.nonzero(alive)[0]
            y = qy[idx] * co - qz[idx] * s
            z = qz[idx] * co + qy[idx] * s
            r = np.hypot(qx[idx] - p[0], y - p[1])
            dz = z - p[2]
            hit = (r <= R) & (dz >= h(np.minimum(r, R))) & (dz <= fl)
            alive[idx[hit]] = False
    return float((~alive).sum() * step ** 3)


def plunge_union_volume(plunges, tools, x_range, step=0.12, radius=10.0):
    """Closed-form swept body of axial plunges: the cutter at the end pose, extended upward."""
    x0, x1 = x_range
    ys = np.arange(-radius + step / 2, radius, step)
    total = 0
    for x in np.arange(x0 + step / 2, x1, step):
        Y, Z = np.meshgrid(ys, ys, indexing="ij")
        inside = Y * Y + Z * Z <= radius * radius
        gone = np.zeros(Y.shape, bool)
        for number, (px, py, pz, a), top in plunges:
            c = tools[number]
            h, R = height(c), c["diameter"] / 2
            a = math.radians(a)
            s, co = math.sin(a), math.cos(a)
            y, z = Y * co - Z * s, Z * co + Y * s
            r = np.hypot(x - px, y - py)
            dz = z - pz
            gone |= (r <= R) & (dz >= h(np.minimum(r, R))) & (z <= top + c["flute"])
        total += (gone & inside).sum()
    return float(total * step ** 3)


# ------------------------------------------------------------------ three axes
@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class SlopedMoves(unittest.TestCase):
    def cmp(self, name, c, moves, poses, limit=0.006, grid=0.1):
        got = box([c], moves, grid)
        self.assertEqual(got["method"], "heightfield")
        want = swept_height_volume([(c["number"], poses)], {c["number"]: c})
        e = rel(got["removedVolume"], want)
        print(f"{name}: engine {got['removedVolume']:.3f} reference {want:.3f} error {e:.2e}")
        self.assertLess(e, limit, name)

    def test_tapered_ball_on_a_slope(self):
        moves = [mv(8, 10, 5, rapid=True, t=3), mv(8, 10, -1, t=3), mv(32, 20, -5, t=3)]
        self.cmp("taper slope", TAPER, moves, dense((8, 10, -1), (32, 20, -5), 0.1))

    def test_vee_on_a_slope(self):
        moves = [mv(8, 10, 5, rapid=True, t=2), mv(8, 10, -1, t=2), mv(32, 20, -5, t=2)]
        self.cmp("vee slope", VEE, moves, dense((8, 10, -1), (32, 20, -5), 0.1))

    def test_vee_ramp_steeper_than_its_flank(self):
        # 70 degrees down: steeper than the 60 degree flank of a 30 degree vee.
        moves = [mv(8, 15, 3, rapid=True, t=2), mv(8, 15, 0, t=2), mv(14, 15, -8, t=2)]
        self.cmp("vee steep", VEE, moves, dense((8, 15, 0), (14, 15, -8), 0.1))

    def test_ball_and_bull_ramp(self):
        for c, t in ((BALL, 1), (BULL, 4)):
            moves = [mv(8, 15, 3, rapid=True, t=t), mv(8, 15, -0.5, t=t), mv(30, 12, -4, t=t)]
            self.cmp(f"{c['tip']} ramp", c, moves, dense((8, 15, -0.5), (30, 12, -4), 0.1))

    def test_translation_and_mirror_do_not_change_the_volume(self):
        base = [mv(8, 10, 5, rapid=True, t=3), mv(8, 10, -1, t=3), mv(20, 16, -4, t=3)]
        shift = [mv(8 + 4, 10 + 3, 5, rapid=True, t=3), mv(12, 13, -1, t=3), mv(24, 19, -4, t=3)]
        mirror = [mv(8, 30 - 10, 5, rapid=True, t=3), mv(8, 20, -1, t=3), mv(20, 14, -4, t=3)]
        v = [box([TAPER], m, 0.1)["removedVolume"] for m in (base, shift, mirror)]
        print("translation and mirror volumes", v)
        self.assertAlmostEqual(v[0], v[1], delta=2e-4 * v[0])
        self.assertAlmostEqual(v[0], v[2], delta=2e-4 * v[0])


@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class SeveralTools(unittest.TestCase):
    TOOLS = {1: BALL, 2: VEE, 3: TAPER}

    def program(self, order):
        legs = {
            1: [mv(6, 8, 5, rapid=True, t=1), mv(6, 8, -2, t=1), mv(16, 8, -2, t=1)],
            2: [mv(12, 14, 5, rapid=True, t=2), mv(12, 14, -2.5, t=2), mv(30, 20, -3, t=2)],
            3: [mv(8, 22, 5, rapid=True, t=3), mv(8, 22, -3, t=3), mv(28, 22, -1, t=3)],
        }
        return [m for k in order for m in legs[k]]

    def test_union_of_three_tools_matches_the_envelope(self):
        passes = [(1, dense((6, 8, -2), (16, 8, -2), 0.1)), (2, dense((12, 14, -2.5), (30, 20, -3), 0.1)),
                  (3, dense((8, 22, -3), (28, 22, -1), 0.1))]
        want = swept_height_volume(passes, self.TOOLS)
        got = box([BALL, VEE, TAPER], self.program((1, 2, 3)), 0.1)["removedVolume"]
        print(f"three tools: engine {got:.3f} reference {want:.3f} error {rel(got, want):.2e}")
        self.assertLess(rel(got, want), 0.006)

    def test_order_of_tools_does_not_matter(self):
        a = box([BALL, VEE, TAPER], self.program((1, 2, 3)), 0.1)
        for order in ((3, 2, 1), (2, 3, 1)):
            b = box([BALL, VEE, TAPER], self.program(order), 0.1)
            self.assertAlmostEqual(a["removedVolume"], b["removedVolume"], delta=1e-6 * a["removedVolume"])

    def test_tool_list_order_and_numbers_are_labels_only(self):
        moves = self.program((1, 2, 3))
        a = box([BALL, VEE, TAPER], moves, 0.1)["removedVolume"]
        b = box([TAPER, BALL, VEE], moves, 0.1)["removedVolume"]
        self.assertAlmostEqual(a, b, delta=1e-9 * a)

    def test_overlapping_tools_remove_the_union_once(self):
        # Ball groove, then the vee goes through the same line deeper: union, not the sum.
        moves = [mv(8, 15, 5, rapid=True, t=1), mv(8, 15, -2, t=1), mv(30, 15, -2, t=1),
                 mv(8, 15, 5, rapid=True, t=2), mv(8, 15, -2.5, t=2), mv(30, 15, -2.5, t=2)]
        passes = [(1, dense((8, 15, -2), (30, 15, -2), 0.1)), (2, dense((8, 15, -2.5), (30, 15, -2.5), 0.1))]
        want = swept_height_volume(passes, self.TOOLS)
        alone = [box([BALL], moves[:3], 0.1)["removedVolume"], box([VEE], moves[3:], 0.1)["removedVolume"]]
        got = box([BALL, VEE], moves, 0.1)["removedVolume"]
        print(f"overlap: engine {got:.3f} reference {want:.3f} alone {alone}")
        self.assertLess(rel(got, want), 0.006)
        self.assertLess(got, sum(alone) - 1.0)


# ------------------------------------------------------------------ rotary
@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class RotaryTogether(unittest.TestCase):
    def run_case(self, name, c, a_end, end, limit, step=0.3, pose=0.2, grid=0.1):
        t = c["number"]
        moves = [mv(12, 0, 12, rapid=True, t=t, a=0), mv(12, 0, 7.5, t=t, a=0), mv(*end, t=t, a=a_end)]
        got = rotary([c], moves, grid)
        self.assertEqual(got["method"], "dexel")
        want = rotary_lattice([(t, (12, 0, 7.5, 0), (*end, a_end))], {t: c}, (8, 32), step, pose)
        e = rel(got["removedVolume"], want)
        print(f"{name}: engine {got['removedVolume']:.3f} lattice {want:.3f} error {e:.2e}")
        self.assertLess(e, limit, name)

    def test_ball_with_a_and_xyz_moving_together(self):
        self.run_case("rotary ball A+XYZ", BALL, 90, (24, 0, 7), 0.02)

    @unittest.skipUnless(SLOW, "CUTTERS_SLOW=1")
    def test_taper_and_vee_with_a_and_xyz_moving_together(self):
        self.run_case("rotary taper A+XYZ", TAPER, 120, (26, 2, 6.5), 0.012, 0.15, 0.1)
        self.run_case("rotary vee A+XYZ", VEE, -100, (26, -2, 7.0), 0.012, 0.15, 0.1)

    def test_undercut_reached_from_two_and_three_angles(self):
        # Axial plunges of a tapered ball from +8, -8 and 0 degrees (x 18, 18, 19.5): the cones overlap near
        # the axis. The swept body of a plunge is the end pose extended upward, so the union is exact.
        plunges = [(3, (18, 0, 4.5, 8), 14), (3, (18, 0, 4.5, -8), 14), (3, (19.5, 0, 4.5, 0), 14)]
        moves = []
        for i, (n, (x, y, z, a), top) in enumerate(plunges):
            moves += [mv(x, y, top, rapid=True, t=n, a=a), mv(x, y, z, t=n, a=a)]
        for k in (2, 3):
            want = plunge_union_volume(plunges[:k], {3: TAPER}, (10, 28))
            got = rotary([TAPER], moves[:2 * k], 0.1)["removedVolume"]
            singles = sum(plunge_union_volume([p], {3: TAPER}, (10, 28)) for p in plunges[:k])
            print(f"undercut from {k} angles: engine {got:.3f} reference {want:.3f} sum {singles:.3f} error {rel(got, want):.2e}")
            self.assertLess(rel(got, want), 0.015)
        self.assertLess(want, singles - 1.0, "the overlap must be removed once")

    def test_several_tools_in_one_rotary_program(self):
        legs = [(1, [mv(8, 0, 12, rapid=True, t=1, a=0), mv(8, 0, 7.5, t=1, a=0), mv(8, 0, 7.5, t=1, a=45)]),
                (2, [mv(16, 0, 12, rapid=True, t=2, a=45), mv(16, 0, 7.0, t=2, a=45), mv(26, 0, 7.0, t=2, a=45)]),
                (3, [mv(30, 0, 12, rapid=True, t=3, a=90), mv(30, 0, 7.0, t=3, a=90), mv(30, 0, 7.0, t=3, a=150)])]
        tools = [BALL, VEE, TAPER]
        alone = [rotary(tools, m, 0.15)["removedVolume"] for _, m in legs]
        both = rotary(tools, legs[0][1] + legs[1][1] + legs[2][1], 0.15)["removedVolume"]
        reversed_ = rotary(tools, legs[2][1] + legs[1][1] + legs[0][1], 0.15)["removedVolume"]
        # The three legs are far apart in X, so volumes add.
        self.assertAlmostEqual(both, sum(alone), delta=2e-3 * both)
        self.assertAlmostEqual(both, reversed_, delta=1e-6 * both)
        if SLOW:
            want = rotary_lattice([(1, (8, 0, 7.5, 0), (8, 0, 7.5, 45)), (2, (16, 0, 7, 45), (26, 0, 7, 45)),
                                   (3, (30, 0, 7, 90), (30, 0, 7, 150))], {1: BALL, 2: VEE, 3: TAPER}, (4, 36),
                                  0.15, 0.1)
            print(f"rotary three tools: engine {both:.3f} lattice {want:.3f} error {rel(both, want):.2e}")
            self.assertLess(rel(both, want), 0.012)

    def test_spiral_of_one_degree_moves_matches_the_corrected_ring_model(self):
        # Ball ring at tip radius 8.5 (centre 11.5). Per angle the centres span (turns-1)*pitch,
        # plus the two caps: volume = pi (100 - 8.5^2) (turns-1) pitch + 2 cap.
        cap = sum(math.pi * (100 - min(100, (11.5 - math.sqrt(9 - ((i + .5) * 3 / 60000) ** 2)) ** 2)) * 3 / 60000
                  for i in range(60000))
        pitch, turns = 0.3, 3
        moves = [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8.5, t=1, a=0)]
        moves += [mv(18 + pitch * i / 360, 0, 8.5, t=1, a=i) for i in range(1, 360 * turns + 1)]
        want = math.pi * (100 - 8.5 ** 2) * (turns - 1) * pitch + 2 * cap
        got = rotary([BALL], moves, 0.2)["removedVolume"]
        print(f"spiral: engine {got:.3f} model {want:.3f} error {rel(got, want):.2e}")
        self.assertLess(rel(got, want), 0.006)


# ------------------------------------------------------------------ shank
def strike_count(result):
    text = " ".join(result["limitations"])
    m = re.search(r"SHANK STRIKE.*?about ([0-9.]+) mm3", text)
    return float(m.group(1)) if m else None


@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class ShankStrike(unittest.TestCase):
    def plunge(self, tip_z, flute, shank=6.0, y=0.0, x=18.0, grid=0.1):
        c = dict(BALL, flute=flute, shank=shank)
        return rotary([c], [mv(x, y, 12, rapid=True, t=1, a=0), mv(x, y, tip_z, t=1, a=0)], grid)

    def lateral(self, tip_z, flute, shank=6.0, grid=0.1):
        """Enter from outside the stock (x -5) at depth and cut along X: the flute leaves the stock above it."""
        c = dict(BALL, flute=flute, shank=shank)
        moves = [mv(-5, 0, 12, rapid=True, t=1, a=0), mv(-5, 0, tip_z, rapid=True, t=1, a=0),
                 mv(20, 0, tip_z, t=1, a=0)]
        return rotary([c], moves, grid)

    def test_lateral_strike_starts_exactly_when_the_flute_ends_below_the_stock(self):
        # The stock reaches z 10 on the axis plane; the flute ends at tip z + 4.
        for z in (6.4, 6.2):
            self.assertIsNone(strike_count(self.lateral(z, 4.0)), f"false strike at tip {z}")
        for z in (5.8, 5.0):
            self.assertIsNotNone(strike_count(self.lateral(z, 4.0)), f"missed strike at tip {z}")

    def test_lateral_strike_volume_matches_the_integral(self):
        # Tip 5, flute 4: the stock above z 9 inside the shank stadium (radius 3 about x -5..20).
        got = strike_count(self.lateral(5.0, 4.0))
        h = 0.02
        xs, ys = np.arange(h / 2, 23, h), np.arange(-3 + h / 2, 3, h)
        X, Y = np.meshgrid(xs, ys, indexing="ij")
        near = np.where(X > 20, np.hypot(X - 20, Y), np.abs(Y))
        top = np.sqrt(np.maximum(100 - Y ** 2, 0))
        want = float(np.where(near <= 3.0, np.maximum(top - 9.0, 0), 0).sum() * h * h)
        print(f"lateral strike volume: engine {got} integral {want:.3f}")
        self.assertIsNotNone(got)
        self.assertLess(abs(got - want), 0.04 * want)

    def test_lateral_strike_keeps_the_material(self):
        short, free = self.lateral(5.0, 4.0), self.lateral(5.0, 24.0)
        self.assertIsNone(strike_count(free))
        self.assertLess(short["removedVolume"], free["removedVolume"] - 5.0)

    def test_thin_shank_above_the_flute_still_strikes_on_the_axis(self):
        self.assertIsNotNone(strike_count(self.lateral(5.0, 4.0, shank=1.0)))

    @staticmethod
    def stock_above(cx, cy, r_shank, r_flute, z_flute_top, h=0.01, x_min=0.0):
        """Stock above the flute top inside the shank disc, minus the flute disc whose column the flute
        removes first in the same plunge (a vertical plunge sweeps the flute through it before the
        shank arrives). Stock: cylinder radius 10 about X, x from x_min."""
        xs, ys = np.arange(cx - r_shank + h / 2, cx + r_shank, h), np.arange(cy - r_shank + h / 2, cy + r_shank, h)
        X, Y = np.meshgrid(xs, ys, indexing="ij")
        top = np.sqrt(np.maximum(100 - Y ** 2, 0))
        d2 = (X - cx) ** 2 + (Y - cy) ** 2
        keep = (d2 <= r_shank ** 2) & (d2 > r_flute ** 2) & (X >= x_min) & (X <= 36)
        return float(np.where(keep, np.maximum(top - z_flute_top, 0), 0).sum() * h * h)

    def test_wide_shank_beside_the_flute_strikes_and_narrow_does_not(self):
        # Plunge at y 9, flute top at z 7. The flute (radius 3) removes its own column first, so the
        # shank (radius 6) only meets the annulus 3 < d <= 6: 43.39 mm3, not the 45.02 of the full disc.
        got = strike_count(self.plunge(3.0, 4.0, shank=12.0, y=9.0))
        want = self.stock_above(18, 9, 6, 3, 7.0)
        print(f"wide shank strike volume: engine {got} annulus {want:.3f}")
        self.assertIsNotNone(got)
        self.assertLess(abs(got - want), 0.01 * want)
        self.assertIsNone(strike_count(self.plunge(3.0, 4.0, shank=3.0, y=9.0)))

    def test_plunge_at_another_angle_gives_the_same_strike(self):
        a = strike_count(self.plunge(3.0, 4.0, shank=12.0, y=9.0))
        moves = [mv(18, 9, 12, rapid=True, t=1, a=60), mv(18, 9, 3.0, t=1, a=60)]
        b = strike_count(rotary([dict(BALL, flute=4.0, shank=12.0)], moves, 0.1))
        self.assertIsNotNone(b)
        self.assertLess(abs(a - b), 0.02 * a)

    def test_plunge_beside_the_stock_end_and_side(self):
        # Beside the end face (x -2): only the stock at x >= 0 is hit. Beside the side (y 12): the
        # flute disc reaches y 9 and the shank y 6.
        for x, y in ((-2.0, 0.0), (18.0, 12.0)):
            c = dict(BALL, flute=4.0, shank=12.0)
            r = rotary([c], [mv(x, y, 12, rapid=True, t=1, a=0), mv(x, y, 3.0, t=1, a=0)], 0.1)
            want = self.stock_above(x, y, 6, 3, 7.0)
            got = strike_count(r)
            print(f"plunge at x {x} y {y}: engine {got} reference {want:.3f}")
            self.assertIsNotNone(got, (x, y))
            self.assertLess(abs(got - want), 0.05 * want, (x, y))

    def test_retract_after_a_lateral_cut_keeps_the_strike(self):
        c = dict(BALL, flute=4.0, shank=6.0)
        moves = [mv(-5, 0, 12, rapid=True, t=1, a=0), mv(-5, 0, 5, rapid=True, t=1, a=0),
                 mv(20, 0, 5, t=1, a=0), mv(20, 0, 14, t=1, a=0), mv(-5, 0, 14, rapid=True, t=1, a=0)]
        r = rotary([c], moves, 0.1)
        base = strike_count(self.lateral(5.0, 4.0))
        self.assertIsNotNone(strike_count(r))
        self.assertGreaterEqual(strike_count(r), 0.95 * base)

    def test_ramps_into_the_stock(self):
        # Shallow ramp: the flute top stays at or above the stock (tip 8 -> 6.2): clean.
        # Deep ramp: the flute top falls to 8 (tip 8 -> 4): struck.
        c = dict(BALL, flute=4.0, shank=6.0)
        clean = [mv(-5, 0, 12, rapid=True, t=1, a=0), mv(-5, 0, 8, rapid=True, t=1, a=0), mv(20, 0, 6.2, t=1, a=0)]
        deep = [mv(-5, 0, 12, rapid=True, t=1, a=0), mv(-5, 0, 8, rapid=True, t=1, a=0), mv(20, 0, 4.0, t=1, a=0)]
        self.assertIsNone(strike_count(rotary([c], clean, 0.1)), "false strike on a shallow ramp")
        self.assertIsNotNone(strike_count(rotary([c], deep, 0.1)), "missed strike on a deep ramp")

    def test_plunge_in_steps_and_then_a_lateral_move(self):
        c = dict(BALL, flute=4.0, shank=6.0)
        steps = [mv(-5, 0, 12, rapid=True, t=1, a=0), mv(-5, 0, 7, t=1, a=0), mv(-5, 0, 5, t=1, a=0)]
        self.assertIsNone(strike_count(rotary([c], steps, 0.1)))
        self.assertIsNotNone(strike_count(rotary([c], steps + [mv(20, 0, 5, t=1, a=0)], 0.1)))

    @staticmethod
    def brute_strike(c, p0, p1, step=0.25, pose=0.08):
        """Lattice truth: a point is struck when the shank reaches it at a pose and no flute pose up to
        then (inclusive) has removed it. Poses are linear from p0 to p1 at A = 0."""
        R, rs, fl, h = c["diameter"] / 2, c["shank"] / 2, c["flute"], height(c)
        xs, ys = np.arange(-8 + step / 2, 24, step), np.arange(-10 + step / 2, 10, step)
        X, Y, Z = np.meshgrid(xs, ys, ys, indexing="ij")
        m = Y * Y + Z * Z <= 100
        qx, qy, qz = X[m], Y[m], Z[m]
        removed, struck = np.zeros(len(qx), bool), np.zeros(len(qx), bool)
        p0, p1 = np.asarray(p0, float), np.asarray(p1, float)
        n = int(math.ceil(np.abs(p1 - p0).max() / pose))
        for i in range(n + 1):
            p = p0 + (p1 - p0) * i / n
            r, dz = np.hypot(qx - p[0], qy - p[1]), qz - p[2]
            removed |= (r <= R) & (dz >= h(np.minimum(r, R))) & (dz <= fl)
            struck |= (r <= rs) & (dz > fl) & ~removed
        return float(struck.sum() * step ** 3)

    def test_oblique_descents_against_the_lattice(self):
        # Diagonal feed moves from outside the stock, shanks equal to and wider than the cutter: the
        # engine's strike volume must follow the brute-force sweep; moves that stay clear stay clear.
        cases = [(9.0, (-5, 0, 12), (10, 0, 3)), (6.0, (-5, 0, 12), (10, 0, 3)),
                 (9.0, (-4, 0.5, 12), (15, 1.6, 3.8)), (6.0, (-4, 0.5, 12), (6.0, -2.0, 4.6)),
                 (9.0, (-4, 0.5, 12), (15.3, 0.9, 7.5)), (6.0, (-4, 0.5, 12), (5.5, -3.0, 7.4))]
        for shank, start, end in cases if SLOW else cases[:2] + cases[-1:]:
            c = dict(BALL, flute=4.0, shank=shank)
            r = rotary([c], [mv(*start, rapid=True, t=1, a=0), mv(*end, t=1, a=0)], 0.1)
            got, want = strike_count(r), self.brute_strike(c, start, end)
            print(f"oblique shank {shank} to {end}: engine {got} lattice {want:.2f}")
            if want < 0.01:
                self.assertIsNone(got, "false strike")
            else:
                self.assertIsNotNone(got, "missed strike")
                self.assertLess(abs(got - want), max(0.12 * want, 0.4))

    def test_a_plunge_whose_flute_clears_the_shank_path_is_not_a_strike(self):
        # A vertical plunge sweeps the whole column with the flute before the shank arrives (shank no
        # wider than the cutter): nothing is left above the flute and the volume equals a long flute's.
        short, free = self.plunge(5.0, 4.0), self.plunge(5.0, 24.0)
        self.assertAlmostEqual(short["removedVolume"], free["removedVolume"], delta=1e-6)
        self.assertIsNone(strike_count(short))

    def test_heightfield_flute_limit_is_all_or_nothing_per_column(self):
        c = dict(BALL, diameter=3.0, flute=2.0, shank=3.0)
        lateral = [mv(10, 15, 5, rapid=True, t=1), mv(10, 15, -3, rapid=True, t=1), mv(30, 15, -3, t=1)]
        r = box([c], lateral, 0.1)
        self.assertTrue(any("reach deeper than" in t for t in r["limitations"]), r["limitations"])
        self.assertEqual(r["removedVolume"], 0.0)
        ok = box([dict(c, flute=3.0)], lateral, 0.1)  # flute reaches the top: no limit, no flag
        self.assertFalse(any("reach deeper than" in t for t in ok["limitations"]))
        self.assertGreater(ok["removedVolume"], 150.0)

    def test_heightfield_plunge_is_not_a_strike(self):
        # A plunge sweeps the material above the flute on its way down: no flag, full volume.
        c = dict(BALL, diameter=3.0, flute=2.0, shank=3.0)
        r = box([c], [mv(20, 15, 5, rapid=True, t=1), mv(20, 15, -3, t=1)], 0.1)
        self.assertFalse(any("reach deeper than" in t for t in r["limitations"]))
        self.assertAlmostEqual(r["removedVolume"], math.pi * 2.25 * 1.5 + 2 * math.pi * 1.5 ** 3 / 3, delta=0.2)


# ------------------------------------------------------------------ mesh
def directed_edges(indices):
    count = collections.Counter()
    for a, b, c in indices:
        for u, v in ((a, b), (b, c), (c, a)):
            count[(u, v)] += 1
    return count


@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class Mesh(unittest.TestCase):
    @staticmethod
    def arrays(r):
        return (np.array(r["mesh"]["positions"]).reshape(-1, 3), np.array(r["mesh"]["indices"]).reshape(-1, 3))

    def test_every_edge_has_its_opposite_in_each_engine(self):
        cases = [
            box([TAPER], [mv(8, 10, 5, rapid=True, t=3), mv(8, 10, -1, t=3), mv(20, 16, -4, t=3)], 0.2),
            rotary([VEE], [mv(18, 0, 12, rapid=True, t=2, a=0), mv(18, 0, 8, t=2, a=0), mv(18, 0, 8, t=2, a=360)], 0.2),
        ]
        for r in cases:
            P, F = self.arrays(r)
            d = directed_edges(F)
            self.assertEqual([e for e in d if (e[1], e[0]) not in d], [])
            self.assertTrue(np.isfinite(P).all() and F.max() < len(P))

    def test_mesh_volume_agrees_with_the_reported_volume(self):
        for r in (box([BALL], [mv(10, 15, 5, rapid=True, t=1), mv(10, 15, -2, t=1), mv(30, 15, -2, t=1)], 0.1),
                  rotary([BALL], [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8.5, t=1, a=0),
                                  mv(18, 0, 8.5, t=1, a=360)], 0.2)):
            self.assertLess(rel(r["meshVolume"], r["remainingVolume"]), 0.002)

    def test_cut_surface_against_the_exact_ring_with_part_check(self):
        """Ball, taper and vee rings have an exact surface of revolution; measure the mesh against it."""
        for c, t, rho in ((BALL, 1, 8.5), (TAPER, 3, 8.5), (VEE, 2, 8.0)):
            h, R = height(c), c["diameter"] / 2
            grid = 0.2
            r = rotary([c], [mv(18, 0, 12, rapid=True, t=t, a=0), mv(18, 0, rho, t=t, a=0),
                             mv(18, 0, rho, t=t, a=360)], grid)
            xs = np.unique(np.concatenate([[0.0], np.linspace(18 - R, 18 + R, 61), [36.0]]))
            prof = [(0.0, 0.0)] + [(x, min(10.0, rho + float(h(abs(x - 18)))) if abs(x - 18) < R else 10.0)
                                   for x in xs] + [(36.0, 0.0)]
            design = pc.Surface(*revolve(prof, 90), name="design")
            P, F = self.arrays(r)
            cut = (np.hypot(P[:, 1], P[:, 2]) < 9.9) & (P[:, 0] > 18 - R - 0.5) & (P[:, 0] < 18 + R + 0.5)
            d, _ = design.signed_distance(P[cut])
            print(f"{c['tip']} ring grid {grid}: {int(cut.sum())} vertices, excess {d.max():.4f} gouge {-d.min():.4f} "
                  f"rms {math.sqrt(np.mean(d ** 2)):.4f} (limit 0.71 cell = {0.71 * grid:.3f})")
            self.assertLess(d.max(), 0.75 * grid)
            self.assertLess(-d.min(), 0.75 * grid)
            self.assertLess(rel(r["remainingVolume"], design.volume), 0.002)

    def test_mesh_is_manifold_once_coincident_vertices_are_welded(self):
        # Finding: stair-step cells that touch along an edge or at a corner leave coincident vertices,
        # so welded by position the mesh is not a manifold (tests/part_check.Surface rejects it, an
        # STL export would not be watertight). The frozen binary does the same for flat cutters.
        r = rotary([BALL], [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8.5, t=1, a=0),
                            mv(18, 0, 8.5, t=1, a=360)], 0.2)
        P, F = self.arrays(r)
        pc.Surface(P, F, name="engine mesh")

    @unittest.expectedFailure
    def test_no_triangle_bridges_the_groove(self):
        # Finding: a sliver whose vertices are 5 mm apart in X lies across the open ring groove at the
        # stock skin. Its area is tiny but its centroid is 1.3 mm from the true surface.
        r = rotary([BALL], [mv(18, 0, 12, rapid=True, t=1, a=0), mv(18, 0, 8.5, t=1, a=0),
                            mv(18, 0, 8.5, t=1, a=360)], 0.2)
        P, F = self.arrays(r)
        tri = P[F]
        span = tri[:, :, 0].max(axis=1) - tri[:, :, 0].min(axis=1)
        inside = (np.hypot(tri[:, :, 1], tri[:, :, 2]).min(axis=1) > 9.9) & (tri[:, :, 0].min(axis=1) > 14) & (tri[:, :, 0].max(axis=1) < 22)
        self.assertFalse((inside & (span > 1.0)).any())


# ------------------------------------------------------------------ unchanged without job.tools
def random_requests(seed):
    rnd = random.Random(seed)
    out = []
    for rotary_mode in (False, True):
        for k in range(2):
            moves, x, y, z, a = [], rnd.uniform(5, 30), rnd.uniform(-6, 6) if rotary_mode else rnd.uniform(5, 25), 5.0, 0.0
            moves.append(mv(x, y, z, rapid=True, a=a if rotary_mode else None))
            for i in range(14):
                x = min(max(x + rnd.uniform(-6, 6), 2), 33)
                y = min(max(y + rnd.uniform(-5, 5), -7 if rotary_mode else 2), 7 if rotary_mode else 28)
                z = rnd.uniform(6, 8.5) if rotary_mode else rnd.uniform(-5, 0.5)
                a = a + rnd.uniform(-90, 90)
                moves.append(mv(x, y, z, a=a if rotary_mode else None, rapid=(i % 7 == 6), line=i + 2))
            stock = ROTARY_STOCK if rotary_mode else [0, 0, -12, 40, 30, 0]
            req = {"job": {"stock": stock, "tool": {"diameter": rnd.choice([3, 6]), "flute": 12}},
                   "moves": moves, "rotary": rotary_mode, "gridMm": 0.25}
            out.append(("stock", req))
            if rotary_mode:
                out.append(("rotary", {"job": req["job"], "moves": moves}))
    flat = [mv(5, 5, 5, rapid=True)] + [mv(x, y, -2) for x, y in ((5, 5), (30, 5), (30, 20), (5, 20), (5, 5))]
    out.append(("stock", {"job": {"stock": [0, 0, -12, 40, 30, 0], "tool": {"diameter": 6, "flute": 12}},
                          "moves": flat, "rotary": False}))
    return out


@unittest.skipUnless(READY and FROZEN.is_file(), "needs the built core and the frozen binary")
class WithoutTools(unittest.TestCase):
    def test_random_programs_are_byte_identical_to_the_frozen_binary(self):
        methods = set()
        for seed in (1, 2):
            for command, request in random_requests(seed):
                old = raw(command, request, FROZEN)
                new = raw(command, request, CORE)
                self.assertTrue(same_result(old, new), (seed, command))
                methods.add(json.loads(old).get("method", command))
        print("methods compared:", sorted(methods))
        self.assertTrue({"planar", "heightfield", "dexel"} <= methods, methods)

    def test_unused_tool_list_changes_only_the_limitations(self):
        for command, request in random_requests(3)[:3]:
            plain = json.loads(raw(command, request, CORE))
            listed = json.loads(raw(command, dict(request, job=dict(request["job"], tools=[BALL, VEE])), CORE))
            plain.pop("limitations", None), listed.pop("limitations", None)
            self.assertEqual(plain, listed, command)

    def test_a_tool_number_without_a_list_is_an_error_not_a_flat_cutter(self):
        with self.assertRaises(ValueError):
            box(None, [mv(10, 10, 5, rapid=True, t=1), mv(10, 10, -1, t=1)])


# ------------------------------------------------------------------ speed
@unittest.skipUnless(READY, "needs numpy and a built Rust core")
class Speed(unittest.TestCase):
    @staticmethod
    def spiral(n, pitch):
        moves = [mv(3, 0, 12, rapid=True, t=1, a=0), mv(3, 0, 8.5, t=1, a=0)]
        x = 3.0
        for i in range(1, n + 1):
            x += pitch / 360
            moves.append(mv(x, 0, 8.5, t=1, a=i, line=i + 2))
        return moves

    @staticmethod
    def model(n, pitch):
        cap = sum(math.pi * (100 - min(100, (11.5 - math.sqrt(9 - ((i + .5) * 3 / 60000) ** 2)) ** 2)) * 3 / 60000
                  for i in range(60000))
        return math.pi * 27.75 * (n / 360 * pitch - pitch) + 2 * cap

    @unittest.skipUnless(SLOW, "CUTTERS_SLOW=1")
    def test_work_budget_keeps_the_grid_coarse_not_the_time_long(self):
        import time
        rows = []
        for n in (1080, 4320):
            t = time.process_time()
            wall = time.time()
            r = rotary([BALL], self.spiral(n, 0.3), None)
            rows.append((n, r["resolution"], time.time() - wall, rel(r["removedVolume"], self.model(n, 0.3))))
        print("n, grid, wall s, volume error:", [tuple(round(v, 4) for v in row) for row in rows])
        self.assertGreaterEqual(rows[1][1], rows[0][1] - 1e-9)
        for n, h, _, e in rows:
            self.assertLess(e, 0.01, (n, h))

    @unittest.skipUnless(SLOW, "CUTTERS_SLOW=1")
    def test_skull_sized_spirals(self):
        import time
        for n, pitch in ((36000, 0.3), (400000, 30.0 * 360 / 400000)):
            wall = time.time()
            r = rotary([BALL], self.spiral(n, pitch), None)
            dt = time.time() - wall
            e = rel(r["removedVolume"], self.model(n, pitch))
            print(f"{n} moves: grid {r['resolution']:.3f} mm ({r['resolution'] / 1.5:.2f} of the cutter radius), "
                  f"{dt:.1f} s wall, volume error {e:.2e}, {len(r['mesh']['indices']) // 3} triangles")
            self.assertLess(e, 0.01)
            self.assertLess(dt, 240)


if __name__ == "__main__":
    unittest.main()
