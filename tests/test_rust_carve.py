"""millroom-core carve: gouge-free multi-tool toolpaths from a closed mesh.

Needs a core binary with `carve` (MILLROOM_CORE=<path>); skipped when it is missing or still
answers "is not implemented". The reference is closed form (sphere, cylinder) or an independent
dense check that shares no code with the generator: the swept cutter is sampled between path
points against a finely sampled surface. Generated programs are synthetic simulations.
"""

import copy
import json
import math
import unittest

import numpy as np

from tests import core as rust_core

BUILT = rust_core.binary().is_file()


def carve(request):
    try:
        return rust_core.call("carve", request)
    except ValueError as exc:
        if "is not implemented" in str(exc):
            raise unittest.SkipTest(str(exc)) from exc
        raise


# ---------------------------------------------------------------- meshes


def sphere(r, c, n=80, m=160):
    pos = [c[0], c[1], c[2] + r, c[0], c[1], c[2] - r]
    for i in range(1, n):
        th = math.pi * i / n
        for j in range(m):
            ph = 2 * math.pi * j / m
            pos += [
                c[0] + r * math.sin(th) * math.cos(ph),
                c[1] + r * math.sin(th) * math.sin(ph),
                c[2] + r * math.cos(th),
            ]
    ring = lambda i, j: 2 + (i - 1) * m + j % m
    idx = []
    for j in range(m):
        idx += [0, ring(1, j), ring(1, j + 1), 1, ring(n - 1, j + 1), ring(n - 1, j)]
    for i in range(1, n - 1):
        for j in range(m):
            a, b, c2, d = ring(i, j), ring(i, j + 1), ring(i + 1, j + 1), ring(i + 1, j)
            idx += [a, d, c2, a, c2, b]
    return {"positions": pos, "indices": idx}


def prism(poly, x0, x1):
    """Closed prism along X from a counter-clockwise (y, z) polygon (ear clipping)."""
    n = len(poly)
    pos = []
    for x in (x0, x1):
        for y, z in poly:
            pos += [x, y, z]
    idx = []
    for i in range(n):  # side faces, outward for a counter-clockwise polygon seen along +X
        j = (i + 1) % n
        idx += [i, j, n + j, i, n + j, n + i]
    rest = list(range(n))

    def cross(o, a, b):
        return (poly[a][0] - poly[o][0]) * (poly[b][1] - poly[o][1]) - (poly[a][1] - poly[o][1]) * (
            poly[b][0] - poly[o][0]
        )

    tris = []
    while len(rest) > 3:
        for k in range(len(rest)):
            a, b, c = rest[k - 1], rest[k], rest[(k + 1) % len(rest)]
            if cross(a, b, c) <= 0:
                continue
            if any(
                q not in (a, b, c)
                and cross(a, b, q) >= 0
                and cross(b, c, q) >= 0
                and cross(c, a, q) >= 0
                for q in rest
            ):
                continue
            tris.append((a, b, c))
            rest.pop(k)
            break
        else:
            raise ValueError("no ear")
    tris.append(tuple(rest))
    for a, b, c in tris:
        idx += [n + a, n + b, n + c]  # cap at x1
        idx += [a, c, b]  # cap at x0
    return {"positions": pos, "indices": idx}


def fix_winding(mesh):
    """Flip the whole mesh when its volume is negative."""
    p = np.array(mesh["positions"]).reshape(-1, 3)
    t = np.array(mesh["indices"]).reshape(-1, 3)
    v = np.einsum("ij,ij->i", p[t[:, 0]], np.cross(p[t[:, 1]], p[t[:, 2]])).sum() / 6
    if v < 0:
        t = t[:, [0, 2, 1]]
    return {"positions": mesh["positions"], "indices": t.ravel().tolist()}


def cylinder_x(r, x0, x1, m=240):
    poly = [(r * math.cos(2 * math.pi * k / m), r * math.sin(2 * math.pi * k / m)) for k in range(m)]
    mesh = prism_convex(poly, x0, x1)
    return fix_winding(mesh)


def prism_convex(poly, x0, x1):
    n = len(poly)
    pos = []
    for x in (x0, x1):
        for y, z in poly:
            pos += [x, y, z]
    idx = []
    for i in range(n):
        j = (i + 1) % n
        idx += [i, j, n + j, i, n + j, n + i]
    for i in range(1, n - 1):
        idx += [n, n + i, n + i + 1, 0, i + 1, i]
    return {"positions": pos, "indices": idx}


def cylinder_y(r, c, y0, y1, m=240):
    """Cylinder with its axis along Y through (c[0], c[2]); for planar tests."""
    mesh = cylinder_x(r, y0, y1, m)
    p = np.array(mesh["positions"]).reshape(-1, 3)
    # (x, y, z) of the X-cylinder -> (y, x, z): a reflection, so flip the winding back.
    q = np.stack([p[:, 1] + c[0], p[:, 0], p[:, 2] + c[2]], axis=1)
    t = np.array(mesh["indices"]).reshape(-1, 3)[:, [0, 2, 1]]
    return fix_winding({"positions": q.ravel().tolist(), "indices": t.ravel().tolist()})


def u_channel(x0, x1, half=6.0, floor=-3.0, gap=2.5):
    poly = [(-half, -half), (half, -half), (half, half), (gap, half), (gap, floor), (-gap, floor), (-gap, half), (-half, half)]
    return fix_winding(prism(poly, x0, x1))


# ---------------------------------------------------------------- tools

FLAT6 = {"number": 1, "tip": "flat", "diameter": 6, "flute": 27, "shank": 6, "length": 70}
FLAT35 = {"number": 2, "tip": "flat", "diameter": 3.5, "flute": 12, "shank": 6, "length": 60}
TAPER = {
    "number": 3, "tip": "tapered_ball", "diameter": 6, "tip_radius": 0.8, "angle_deg": 4.5,
    "flute": 25, "shank": 6, "length": 70,
}
BALL4 = {"number": 4, "tip": "ball", "diameter": 4, "flute": 12, "shank": 6, "length": 50}
BALL35 = {"number": 5, "tip": "ball", "diameter": 3.5, "flute": 12, "shank": 6, "length": 50}


def height(tool, r):
    """Cutter surface height above the tip at radius r (independent of the Rust code)."""
    t = tool["tip"]
    R = tool["diameter"] / 2
    if t == "flat":
        return 0.0
    if t == "ball":
        return R - math.sqrt(max(R * R - r * r, 0))
    rho = tool["tip_radius"]
    a = math.radians(tool["angle_deg"])
    join = rho * math.cos(a)
    if r <= join:
        return rho - math.sqrt(max(rho * rho - r * r, 0))
    return rho * (1 - math.sin(a)) + (r - join) / math.tan(a)


def height_np(tool, r):
    """`height` for an array of radii."""
    r = np.asarray(r, float)
    t = tool["tip"]
    R = tool["diameter"] / 2
    if t == "flat":
        return np.zeros_like(r)
    if t == "ball":
        return R - np.sqrt(np.maximum(R * R - r * r, 0))
    rho = tool["tip_radius"]
    a = math.radians(tool["angle_deg"])
    join = rho * math.cos(a)
    sphere_h = rho - np.sqrt(np.maximum(rho * rho - r * r, 0))
    cone_h = rho * (1 - math.sin(a)) + (r - join) / math.tan(a)
    return np.where(r <= join, sphere_h, cone_h)


def options(n, **kw):
    o = {
        "tolerance_mm": 0.02, "scallop_mm": 0.02, "allowance_mm": [0.0] * n, "stepdown_mm": [1.0] * n,
        "feed_mm_min": 800, "plunge_mm_min": 200, "spindle_rpm": [12000] * n, "clearance_mm": 4,
    }
    o.update(kw)
    return o


def request(mode, mesh, stock, tools, **kw):
    return {"mode": mode, "model": mesh, "stock": stock, "tools": tools, "options": options(len(tools), **kw)}


# ---------------------------------------------------------------- independent checks


class Grid:
    """Spatial hash for ball queries (numpy only)."""

    def __init__(self, pts, cell=2.0):
        self.pts, self.cell = np.asarray(pts, float), cell
        keys = np.floor(self.pts / cell).astype(np.int64)
        order = np.lexsort(keys.T[::-1])
        self.table = {}
        sk = keys[order]
        start = 0
        for i in range(1, len(order) + 1):
            if i == len(order) or (sk[i] != sk[start]).any():
                self.table[tuple(sk[start])] = order[start:i]
                start = i

    def ball(self, c, r):
        lo = np.floor((np.asarray(c) - r) / self.cell).astype(int)
        hi = np.floor((np.asarray(c) + r) / self.cell).astype(int)
        found = []
        for i in range(lo[0], hi[0] + 1):
            for j in range(lo[1], hi[1] + 1):
                for k in range(lo[2], hi[2] + 1):
                    got = self.table.get((i, j, k))
                    if got is not None:
                        found.append(got)
        if not found:
            return np.empty(0, int)
        idx = np.concatenate(found)
        return idx[np.linalg.norm(self.pts[idx] - c, axis=1) <= r]


def surface_points(mesh, step=0.2):
    """Points on every triangle, spaced about `step` apart, with their normals (vectorised)."""
    p = np.array(mesh["positions"]).reshape(-1, 3)
    t = np.array(mesh["indices"]).reshape(-1, 3)
    a, b, c = p[t[:, 0]], p[t[:, 1]], p[t[:, 2]]
    nn = np.cross(b - a, c - a)
    area = np.linalg.norm(nn, axis=1) / 2
    ok = area > 1e-12
    a, b, c, nn, area = a[ok], b[ok], c[ok], nn[ok], area[ok]
    edge = np.maximum(np.linalg.norm(b - a, axis=1), np.maximum(np.linalg.norm(c - a, axis=1), np.linalg.norm(c - b, axis=1)))
    k = np.maximum(1, np.ceil(edge / step)).astype(int)
    out, nor = [], []
    for kk in np.unique(k):
        sel = k == kk
        uv = [(i / kk, j / kk) for i in range(kk + 1) for j in range(kk + 1 - i)]
        u = np.array([q[0] for q in uv])[None, :, None]
        v = np.array([q[1] for q in uv])[None, :, None]
        pts = a[sel][:, None] + u * (b[sel] - a[sel])[:, None] + v * (c[sel] - a[sel])[:, None]
        out.append(pts.reshape(-1, 3))
        nor.append(np.repeat((nn[sel] / (2 * area[sel])[:, None]), len(uv), axis=0))
    return np.concatenate(out), np.concatenate(nor)


def rot_machine(q, a_deg):
    s, c = math.sin(math.radians(a_deg)), math.cos(math.radians(a_deg))
    return np.stack([q[:, 0], q[:, 1] * c - q[:, 2] * s, q[:, 1] * s + q[:, 2] * c], axis=1)


def material(p, a_deg):
    s, c = math.sin(math.radians(a_deg)), math.cos(math.radians(a_deg))
    return np.array([p[0], p[1] * c + p[2] * s, p[2] * c - p[1] * s])


def samples_of(path, tools, rows=None, step=0.3, limit=12000):
    """Interpolated cutter positions: (tool, x, y, z, a, feed move?)."""
    rows = path if rows is None else rows
    out = []
    for r0, r1 in zip(rows, rows[1:]):
        if r1[1]:
            seg_rapid = True
        else:
            seg_rapid = False
        d = math.hypot(math.hypot(r1[2] - r0[2], r1[3] - r0[3]), r1[4] - r0[4])
        n = max(1, math.ceil(max(d / step, abs(r1[5] - r0[5]) / 2.0)))
        for k in range(n + 1 if r1 is rows[-1] else n):
            f = k / n
            out.append([r1[0], *[r0[i] + f * (r1[i] - r0[i]) for i in range(2, 6)], seg_rapid])
    if len(out) > limit:
        out = out[:: math.ceil(len(out) / limit)]
    return out


def gouge(mesh, samples, tools_by_number, query=4.0):
    """Largest vertical penetration of the swept cutter into the surface, in mm."""
    pts, _ = surface_points(mesh)
    tree = Grid(pts, 4.0)
    worst = 0.0
    for tool_no, x, y, z, a, _rapid in samples:
        tool = tools_by_number[tool_no]
        tip_part = material(np.array([x, y, z]), a)
        R = tool["diameter"] / 2
        near = tree.ball(tip_part, R + query)
        if not len(near):
            continue
        m = rot_machine(pts[near], a)
        d = np.hypot(m[:, 0] - x, m[:, 1] - y)
        ok = d <= R
        if not ok.any():
            continue
        h = height_np(tool, d[ok])
        rel = m[ok, 2] - z
        # Penetration is the smaller of the vertical and the sideways overlap, so a point
        # next to a vertical wall is not judged by the wall's height.
        rtab = np.linspace(0.0, R, 600)
        r_at = np.interp(rel, height_np(tool, rtab), rtab, right=R)
        pen = np.minimum(rel - h, r_at - d[ok])
        inside = rel <= tool["flute"]
        if inside.any():
            worst = max(worst, float(pen[inside].max()))
    return worst


def excess(mesh, samples, tools_by_number, mode, need_nz=0.5, query=3.0):
    """Material left above the surface along its normal, from the finishing samples."""
    pts, nor = surface_points(mesh, 0.9)
    if mode == "planar":
        keep = nor[:, 2] > need_nz
        pts, nor = pts[keep], nor[keep]
    arr = np.array([[s[0], *s[1:5]] for s in samples], float)
    tips = np.array([material(a[1:4], a[4]) for a in arr])
    tree = Grid(tips, 4.0)
    radius = np.array([tools_by_number[int(t)]["diameter"] / 2 for t in arr[:, 0]])
    sn, cs = np.sin(np.radians(arr[:, 4])), np.cos(np.radians(arr[:, 4]))
    res = []
    for p, n in zip(pts, nor):
        near = tree.ball(p, 2.2 + query)
        if not len(near):
            continue
        my = p[1] * cs[near] - p[2] * sn[near]
        mz = p[1] * sn[near] + p[2] * cs[near]
        d = np.hypot(p[0] - arr[near, 1], my - arr[near, 2])
        ok = d <= radius[near]
        if not ok.any():
            continue
        best = math.inf
        for tool_no in np.unique(arr[near][ok][:, 0]):
            sel = ok & (arr[near, 0] == tool_no)
            h = height_np(tools_by_number[int(tool_no)], d[sel])
            best = min(best, float((arr[near, 3][sel] + h - mz[sel]).min()))
        res.append(best * (n[2] if mode == "planar" else 1.0))
    return np.array(res)


def finishing_rows(result, name="finish"):
    for op in result["ops"]:
        if op["name"].startswith(name) or ("finish" in op["name"] and name == "finish"):
            yield op, result["path"][op["start"] : op["end"]]


@unittest.skipUnless(BUILT, "Rust core is not built")
class CarveTests(unittest.TestCase):
    def test_planar_sphere_ball_matches_closed_form(self):
        r, R = 10.0, 2.0
        req = request("planar", sphere(r, (0, 0, -r)), [-14, -14, -20, 14, 14, 0], [BALL4], stepdown_mm=[2.5])
        res = carve(req)
        rows = [row for op, rr in finishing_rows(res) for row in rr if not row[1]]
        self.assertGreater(len(rows), 200)
        checked = 0
        for _tool, _rapid, x, y, z, a, _f in rows:
            d = math.hypot(x, y)
            if d > 7.0 or z > 0.0 - 1e-6 and d > 6.9:
                continue
            want = math.sqrt((r + R) ** 2 - d * d) - R - r
            if abs(z - want) < 0.5:  # skip plunges and links
                self.assertAlmostEqual(z, want, delta=0.004)
                checked += 1
        self.assertGreater(checked, 150)

    def test_planar_cylinder_flat_matches_closed_form(self):
        r = 8.0
        tool = {"number": 7, "tip": "flat", "diameter": 4, "flute": 12, "shank": 6}
        req = request("planar", cylinder_y(r, (0, 0, -r), -10, 10), [-12, -12, -20, 12, 12, 0], [tool], stepdown_mm=[3])
        res = carve(req)
        checked = 0
        for op, rows in finishing_rows(res):
            for _t, rapid, x, y, z, a, _f in rows:
                if rapid or abs(y) > 8 or abs(x) > 7.5:
                    continue
                u = abs(x)
                want = (math.sqrt(r * r - max(u - 2.0, 0.0) ** 2)) - r
                if abs(z - want) < 0.3:
                    self.assertAlmostEqual(z, want, delta=0.01)
                    checked += 1
        self.assertGreater(checked, 50)

    def test_rotary_sphere_and_cylinder_closed_form(self):
        r, R = 10.0, 2.0
        stock = [0, 0, 0, 40, 14, 0]
        res = carve(request("rotary", sphere(r, (20, 0, 0)), stock, [BALL4], stepdown_mm=[2.5]))
        n = 0
        for op, rows in finishing_rows(res):
            for _t, rapid, x, y, z, a, _f in rows:
                if rapid or abs(x - 20) > 7:
                    continue
                want = math.sqrt((r + R) ** 2 - (x - 20) ** 2) - R
                if abs(z - want) < 0.3:
                    self.assertAlmostEqual(z, want, delta=0.004)
                    self.assertAlmostEqual(y, 0.0, places=9)
                    n += 1
        self.assertGreater(n, 15)
        flat = {"number": 7, "tip": "flat", "diameter": 4, "flute": 12, "shank": 6}
        res = carve(request("rotary", cylinder_x(8.0, 5, 35), stock, [flat], stepdown_mm=[3]))
        n = 0
        for op, rows in finishing_rows(res):
            for _t, rapid, x, y, z, a, _f in rows:
                if rapid or not 9 < x < 31:
                    continue
                if abs(z - 8.0) < 0.3:
                    self.assertAlmostEqual(z, 8.0, delta=0.003)
                    n += 1
        self.assertGreater(n, 8)

    def test_planar_no_gouge_and_scallop(self):
        tools = [FLAT6, TAPER]
        req = request(
            "planar", sphere(10, (0, 0, -10), 60, 120), [-14, -14, -20, 14, 14, 0], tools,
            allowance_mm=[0.4, 0.0], stepdown_mm=[2.0, 1.0],
        )
        res = carve(req)
        by_no = {t["number"]: t for t in tools}
        samples = samples_of(res["path"], by_no)
        self.assertLessEqual(gouge(req["model"], samples, by_no), req["options"]["tolerance_mm"] + 0.003)
        fin = [s for op, rows in finishing_rows(res) for s in samples_of(rows, by_no, step=0.2, limit=10**6)]
        left = excess(req["model"], fin, by_no, "planar")
        self.assertGreater(len(left), 100)
        self.assertLessEqual(float(np.percentile(left, 99)), req["options"]["scallop_mm"] + req["options"]["tolerance_mm"] + 0.01)

    def test_rotary_no_gouge_sphere(self):
        tools = [FLAT6, TAPER]
        req = request(
            "rotary", sphere(10, (20, 0, 0), 60, 120), [0, 0, 0, 40, 14, 0], tools,
            allowance_mm=[0.4, 0.0], stepdown_mm=[2.0, 1.0],
        )
        res = carve(req)
        by_no = {t["number"]: t for t in tools}
        samples = samples_of(res["path"], by_no, step=0.5)
        self.assertLessEqual(gouge(req["model"], samples, by_no), req["options"]["tolerance_mm"] + 0.003)

    def test_only_indexed_passes_reach_the_channel(self):
        # Two lobes (the walls) and a channel between them, 5 mm wide: a 3.5 mm ball reaches the
        # walls only when it sits beside the centerline.
        mesh = u_channel(8, 32)
        stock = [0, 0, 0, 40, 9, 0]
        req = request("rotary", mesh, stock, [BALL35], stepdown_mm=[2])
        res = carve(req)
        names = [op["name"] for op in res["ops"]]
        self.assertTrue(any("indexed" in n for n in names), names)
        idx_rows = [r for op in res["ops"] if "indexed" in op["name"] for r in res["path"][op["start"] : op["end"]]]
        self.assertTrue(any(abs(r[3]) > 0.3 for r in idx_rows), "indexed passes sit beside the axis")
        # What stays are the four strips where the 1.75 mm ball radius meets wall and floor:
        # 4 x 1.75 x 24 = 168 mm2, listed with their size.
        lim = [l for l in res["limitations"] if l.startswith("unreachable")]
        self.assertTrue(lim, res["limitations"])
        self.assertAlmostEqual(res["stats"]["unreachable_area_mm2"], 168.0, delta=25.0)
        self.assertIn("corner", lim[0])
        by_no = {BALL35["number"]: BALL35}
        self.assertLessEqual(gouge(mesh, samples_of(res["path"], by_no, step=0.4), by_no), req["options"]["tolerance_mm"] + 0.003)
        # Without indexed passes the walls are unreachable too, and the report says how much.
        off = copy.deepcopy(req)
        off["options"]["max_index_angles"] = 0
        res0 = carve(off)
        self.assertGreater(res0["stats"]["unreachable_area_mm2"], 2 * res["stats"]["unreachable_area_mm2"])
        self.assertTrue(res0["limitations"])
        self.assertIn("mm2", res0["limitations"][1])

    def test_rest_machining_and_rapids(self):
        # The small flat is only needed where the big one cannot reach: a tool sequence on a
        # part with a narrow channel visits the channel, and rapids never leave the clearance.
        mesh = u_channel(8, 32)
        stock = [0, 0, 0, 40, 9, 0]
        tools = [FLAT6, BALL35]
        res = carve(request("rotary", mesh, stock, tools, allowance_mm=[0.3, 0.0], stepdown_mm=[1.5, 1.0]))
        self.assertEqual({op["tool"] for op in res["ops"]}, {1, 5})
        top = stock[4] + 4
        for a, b in zip(res["path"], res["path"][1:]):
            if b[1] and (abs(b[2] - a[2]) + abs(b[3] - a[3]) + abs(b[5] - a[5]) > 1e-9):
                # Sideways and rotary rapids happen at clearance.
                self.assertAlmostEqual(b[4], top, places=6)
                self.assertAlmostEqual(a[4], top, places=6)
            elif b[1]:
                # A vertical rapid stops above the stock estimate, never inside the part.
                self.assertGreater(b[4], 0.0)
        for op in res["ops"]:
            self.assertLessEqual(op["start"], op["end"])

    def test_deterministic_across_thread_counts(self):
        req = request("rotary", sphere(10, (20, 0, 0), 40, 80), [0, 0, 0, 40, 14, 0], [FLAT6, BALL4], allowance_mm=[0.3, 0.0], stepdown_mm=[2, 1])
        outs = []
        for threads in (1, 3, 12):
            req["options"]["threads"] = threads
            outs.append(json.dumps(carve(req)["path"]))
        self.assertEqual(outs[0], outs[1])
        self.assertEqual(outs[0], outs[2])

    def test_axis_limits_time_and_step_rounding(self):
        req = request("rotary", sphere(6, (10, 0, 0), 24, 48), [0, 0, 0, 20, 8, 0], [BALL4], stepdown_mm=[2])
        plain = carve(req)
        self.assertFalse(plain["stats"]["axis_limits_given"])
        self.assertIsNone(plain["stats"]["step_rounding"])
        req["options"]["max_feed"] = {"x": 10000, "y": 10000, "z": 7000, "a": 1000}
        req["options"]["step"] = {"x": 0.04, "y": 0.025, "z": 0.025, "a": 0.0375}
        res = carve(req)
        self.assertEqual(res["path"], plain["path"])
        ops = res["ops"]
        self.assertTrue(all(o["est_complete"] for o in ops))
        a_deg = sum(o["a_travel_deg"] for o in ops)
        # The run cannot be faster than the A travel at the A limit.
        self.assertGreaterEqual(res["stats"]["est_run_seconds"], a_deg / 1000 * 60 - 1e-6)
        self.assertAlmostEqual(sum(o["est_seconds"] for o in ops), res["stats"]["est_run_seconds"], places=6)
        sr = res["stats"]["step_rounding"]
        self.assertGreater(sr["max_error_mm"], 0.02)
        self.assertTrue(sr["exceeds_tolerance"])
        self.assertTrue(any("unverified" in l for l in res["limitations"]) == (res["stats"]["a_max_deg"] > 360))
        self.assertTrue(any("step rounding" in l for l in res["limitations"]))
        req["options"]["max_feed"]["a"] = -1
        with self.assertRaises(Exception):
            carve(req)

    def test_finishing_tool_never_enters_deep_uncut_stock(self):
        # The 3.5 ball is the only tool that fits the channel, so it meets stock a full channel
        # deep. It has to clear it in stepdown levels before it finishes, not plunge into it.
        tools = [FLAT6, BALL35]
        req = request("rotary", u_channel(8, 32), [0, 0, 0, 40, 9, 0], tools, allowance_mm=[0.3, 0.0], stepdown_mm=[2.0, 1.0])
        res = carve(req)
        self.assertFalse([l for l in res["limitations"] if "plunge deeper" in l], res["limitations"])
        names = [o["name"] for o in res["ops"] if o["tool"] == BALL35["number"]]
        first_finish = next(i for i, n in enumerate(names) if n.startswith("finish"))
        self.assertTrue(any(n.startswith("rest rough") for n in names[:first_finish]), names)
        # Rotary rings keep A within one turn.
        self.assertLessEqual(res["stats"]["a_max_deg"], 360.0 + 1e-6)
        self.assertGreaterEqual(min(r[5] for r in res["path"]), -1e-6)
        # Rapids stay at clearance or above the stock top plus the approach margin.
        for r0, r1 in zip(res["path"], res["path"][1:]):
            if r1[1] and abs(r1[2] - r0[2]) + abs(r1[3] - r0[3]) > 1e-9:
                self.assertGreaterEqual(min(r0[4], r1[4]), req["stock"][4] - 1e-6)

    def test_avoid_regions_per_tool_clearance_and_op_rows(self):
        tools = [FLAT6, BALL4]
        req = request("rotary", sphere(8, (20, 0, 0), 40, 80), [0, 0, 0, 40, 12, 0], tools, allowance_mm=[0.3, 0.0], stepdown_mm=[2.0, 1.0])
        req["options"]["clearance_mm"] = {"1": 3, "default": 6}
        base = carve(req)
        zc = {t["number"]: 12 + c for t, c in zip(tools, (3, 6))}
        seen = set()
        for a, r in zip(base["path"], base["path"][1:]):
            if r[1] and abs(r[2] - a[2]) + abs(r[3] - a[3]) + abs(r[5] - a[5]) > 1e-9:
                self.assertAlmostEqual(r[4], zc[r[0]], places=6)
                seen.add(r[0])
        self.assertEqual(seen, {FLAT6["number"], BALL4["number"]})
        for i, op in enumerate(base["ops"]):
            self.assertEqual(op["id"], i)
            self.assertEqual(op["rows"], [op["start"], op["end"]])
        region = {"tool": BALL4["number"], "x": [16, 24], "a_deg": [0, 360], "reason": "keep the nut out"}
        req["options"]["avoid_regions"] = [region]
        res = carve(req)
        lim = [l for l in res["limitations"] if l.startswith("avoid region 1")]
        self.assertTrue(lim, res["limitations"])
        self.assertIn("keep the nut out", lim[0])
        self.assertGreater(res["stats"]["avoid_region_left_mm2"], 5)
        self.assertEqual(base["stats"]["avoid_region_left_mm2"], 0)
        ball = [r for r in res["path"] if r[0] == BALL4["number"] and not r[1]]
        inside = [r for r in ball if 16 <= r[2] <= 24 and r[4] < 12]
        self.assertEqual(inside, [])
        # The other tool is not held out of it, and a wrong tool is an error.
        self.assertTrue(any(r[0] == FLAT6["number"] and 16 <= r[2] <= 24 for r in res["path"] if not r[1]))
        bad = copy.deepcopy(req)
        bad["options"]["avoid_regions"][0]["tool"] = 99
        with self.assertRaises(Exception):
            carve(bad)

    def test_rapids_stay_above_stock_envelope_plus_clearance(self):
        tools = [FLAT6, BALL4]
        req = request("rotary", sphere(8, (20, 0, 0), 40, 80), [0, 0, 0, 40, 12, 0], tools, allowance_mm=[0.3, 0.0], stepdown_mm=[2.0, 1.0])
        heights = []
        for clearance in (2.0, 6.0):
            req["options"]["clearance_mm"] = clearance
            res = carve(req)
            self.assertGreater(len(res["path"]), 100)
            top = 0.0
            for r in res["path"]:
                if r[1]:
                    envelope = math.sqrt(max(12.0**2 - r[3] ** 2, 0.0))
                    self.assertGreaterEqual(r[4], envelope + clearance - 1e-6)
                    top = max(top, r[4])
            heights.append(top)
        self.assertAlmostEqual(heights[1] - heights[0], 4.0, places=6)

    def test_ramp_entry_slope_and_no_gouge(self):
        tools = [FLAT6, TAPER]
        for mode, stock in (("planar", [-14, -14, -20, 14, 14, 0]), ("rotary", [0, 0, 0, 40, 14, 0])):
            mesh = sphere(10, (0, 0, -10), 60, 120) if mode == "planar" else sphere(10, (20, 0, 0), 60, 120)
            req = request(mode, mesh, stock, tools, allowance_mm=[0.4, 0.0], stepdown_mm=[2.0, 1.0], clearance_mm=3.0)
            plunged = carve(req)
            req["options"]["entry"] = "ramp"
            res = carve(req)
            self.assertGreater(res["stats"]["ramp_entries"], 3, mode)
            def drops(path):
                n = 0
                for r0, r1 in zip(path, path[1:]):
                    if r1[6] == 200 and r1[4] < r0[4] - 1e-9 and math.hypot(r1[2] - r0[2], r1[3] - r0[3]) < 1e-9:
                        n += r0[4] - r1[4] > 0.5
                return n
            self.assertGreater(drops(plunged["path"]), 0, mode)
            self.assertEqual(drops(res["path"]), 0, mode)
            by_no = {t["number"]: t for t in tools}
            samples = samples_of(res["path"], by_no, step=0.5)
            self.assertLessEqual(gouge(req["model"], samples, by_no), req["options"]["tolerance_mm"] + 0.003, mode)
        with self.assertRaises(Exception):
            req["options"]["ramp_slope"] = 0.3
            carve(req)

    def test_region_limits_pad_and_stepdown_cap(self):
        tools = [FLAT6, BALL4]
        req = request("rotary", sphere(8, (20, 0, 0), 40, 80), [0, 0, 0, 40, 12, 0], tools, allowance_mm=[0.3, 0.0], stepdown_mm=[2.0, 1.0])
        base = carve(req)
        req["options"]["region_limits"] = [{"tool": 1, "x": [10, 30], "a_deg": [0, 359.5], "max_depth_mm": 3.0, "stepdown_mm": 0.5, "reason": "jaw"}]
        res = carve(req)
        self.assertGreater(res["stats"]["region_limit_points"], 0)
        self.assertTrue([l for l in res["limitations"] if l.startswith("region limit 1")], res["limitations"])
        # the tool never goes deeper than 3 mm below the stock radius inside x 10..30
        for r in res["path"]:
            if r[0] == 1 and not r[1] and 10 <= r[2] <= 30:
                self.assertGreaterEqual(math.hypot(r[3], r[4]), 12 - 3.0 - 1e-6)
        # the smaller stepdown means more levels for tool 1
        rows = lambda out: sum(1 for r in out["path"] if r[0] == 1)
        self.assertGreater(rows(res), rows(base))
        # a pad widens an avoid region beyond the tool axis
        req["options"].pop("region_limits")
        req["options"]["avoid_regions"] = [{"tool": 4, "x": [18, 22], "a_deg": [0, 359.5], "pad_mm": 3.0}]
        res = carve(req)
        for r in res["path"]:
            if r[0] == 4 and not r[1]:
                self.assertFalse(15 + 1e-6 < r[2] < 25 - 1e-6 and r[4] < 12 - 1e-6, r)

    def test_errors(self):
        good = request("planar", sphere(5, (0, 0, -5), 12, 24), [-8, -8, -10, 8, 8, 0], [BALL4])
        carve(good)

        def bad(mutate, text):
            req = copy.deepcopy(good)
            mutate(req)
            with self.assertRaises(ValueError) as cm:
                carve(req)
            self.assertIn(text, str(cm.exception))

        def drop_triangle(r):
            r["model"]["indices"] = r["model"]["indices"][3:]

        def invert(r):
            i = r["model"]["indices"]
            r["model"]["indices"] = [v for k in range(0, len(i), 3) for v in (i[k], i[k + 2], i[k + 1])]

        bad(drop_triangle, "open")
        bad(invert, "inverted")
        bad(lambda r: r["model"]["positions"].__setitem__(0, None), "finite")
        bad(lambda r: r["options"].pop("tolerance_mm"), "tolerance_mm")
        bad(lambda r: r["options"].pop("stepdown_mm"), "stepdown_mm")
        bad(lambda r: r["options"].update(scallop_mm=-1), "scallop_mm")
        bad(lambda r: r["options"].update(allowance_mm=[0, 0]), "one per tool")
        bad(lambda r: r.update(mode="spiral"), "mode")
        bad(lambda r: r.update(stock=[-1, -1, -1, 1, 1, 0]), "fit")


if __name__ == "__main__":
    unittest.main()
