"""tests/part_check.py against closed-form cases.

Expected values come from geometry written down here, never from the checker or the stock engine:
planes, boxes, a cylinder with a groove, revolved spheres and planted offsets. trimesh (when
installed) is only an independent brute-force distance. Run with .venv/bin/python (numpy, scipy).
PART_CHECK_BENCH=1 adds the 300,000-triangle timing test.
"""
import json
import math
import os
import struct
import tempfile
import time
import unittest
from pathlib import Path

try:
    import numpy as np

    from tests import part_check as pc

    HAVE = True
except ImportError:  # system python without numpy/scipy
    HAVE = False

try:
    import trimesh
except ImportError:
    trimesh = None

BENCH = bool(os.environ.get("PART_CHECK_BENCH"))


# ------------------------------------------------------------------------- mesh builders
def outward(points, faces):
    pts, f = np.asarray(points, float), np.asarray(faces, int)
    c = pts - pts.mean(axis=0)
    vol = np.einsum("ij,ij->i", c[f[:, 0]], np.cross(c[f[:, 1]], c[f[:, 2]])).sum() / 6.0
    return (pts, f[:, ::-1].copy()) if vol < 0 else (pts, f)


def revolve(profile, n):
    """Solid of revolution about X. profile: (x, r) from a pole (r = 0) to a pole."""
    prof = np.asarray(profile, float)
    pts, ring = [], []
    for x, r in prof:
        if r == 0:
            ring.append([len(pts)])
            pts.append([x, 0.0, 0.0])
        else:
            ring.append(list(range(len(pts), len(pts) + n)))
            t = 2 * math.pi * np.arange(n) / n
            pts += [[x, r * math.cos(a), r * math.sin(a)] for a in t]
    faces = []
    for j in range(len(prof) - 1):
        a, b = ring[j], ring[j + 1]
        for i in range(n):
            i1 = (i + 1) % n
            if len(a) == 1:
                faces.append([a[0], b[i], b[i1]])
            elif len(b) == 1:
                faces.append([a[i], b[0], a[i1]])
            else:
                faces += [[a[i], b[i], b[i1]], [a[i], b[i1], a[i1]]]
    return outward(pts, faces)


def sphere_profile(radius, steps):
    t = np.linspace(0, math.pi, steps + 1)
    return [(-radius * math.cos(a), radius * math.sin(a) if 0 < i < steps else 0.0) for i, a in enumerate(t)]


def slab(xs, ys, height, bottom=0.0):
    """Closed slab: top z = height(x, y) at the grid vertices, flat bottom at z = bottom."""
    nx, ny = len(xs), len(ys)
    pts = [[x, y, height(x, y)] for x in xs for y in ys]
    vid = lambda i, j: i * ny + j
    faces = []
    for i in range(nx - 1):
        for j in range(ny - 1):
            a, b, c, d = vid(i, j), vid(i + 1, j), vid(i + 1, j + 1), vid(i, j + 1)
            faces += [[a, b, c], [a, c, d]]
    perim = ([(i, 0) for i in range(nx - 1)] + [(nx - 1, j) for j in range(ny - 1)]
             + [(i, ny - 1) for i in range(nx - 1, 0, -1)] + [(0, j) for j in range(ny - 1, 0, -1)])
    top = [vid(i, j) for i, j in perim]
    base = len(pts)
    pts += [[pts[t][0], pts[t][1], bottom] for t in top]
    centre = len(pts)
    pts.append([0.5 * (xs[0] + xs[-1]), 0.5 * (ys[0] + ys[-1]), bottom])
    k = len(top)
    for q in range(k):
        q1 = (q + 1) % k
        faces += [[top[q], base + q, base + q1], [top[q], base + q1, top[q1]]]
        faces.append([centre, base + q1, base + q])
    return outward(pts, faces)


def box(sx, sy, sz, centre=(0, 0, 0)):
    h = np.array([sx, sy, sz]) / 2.0
    v = np.array([[x, y, z] for x in (-1, 1) for y in (-1, 1) for z in (-1, 1)]) * h + centre
    f = [[0, 1, 3], [0, 3, 2], [4, 6, 7], [4, 7, 5], [0, 4, 5], [0, 5, 1],
         [2, 3, 7], [2, 7, 6], [0, 2, 6], [0, 6, 4], [1, 5, 7], [1, 7, 3]]
    return outward(v, f)


def box_sdf(p, sx, sy, sz):
    q = np.abs(p) - np.array([sx, sy, sz]) / 2.0
    return np.linalg.norm(np.maximum(q, 0), axis=1) + np.minimum(q.max(axis=1), 0)


def mesh_dict(mesh):
    pts, f = mesh
    return {"positions": pts.ravel().tolist(), "indices": f.ravel().tolist()}


def stl_bytes(mesh):
    pts, f = mesh
    out = bytearray(80) + struct.pack("<I", len(f))
    for tri in f:
        out += struct.pack("<3f", 0, 0, 0)
        for i in tri:
            out += struct.pack("<3f", *pts[i])
        out += b"\0\0"
    return bytes(out)


@unittest.skipUnless(HAVE, "numpy and scipy are needed (use .venv/bin/python)")
class Engine(unittest.TestCase):
    def test_box_distance_is_exact_everywhere(self):
        """Faces, edges and corners, outside and inside, against the closed-form box distance."""
        S = pc.Surface(*box(10, 6, 4), name="box")
        rng = np.random.default_rng(3)
        P = np.vstack([rng.uniform(-9, 9, (40000, 3)),
                       rng.uniform(-5.5, 5.5, (20000, 3)) * [1, 0.6, 0.4]])
        d, _ = S.signed_distance(P)
        self.assertLess(np.abs(d - box_sdf(P, 10, 6, 4)).max(), 1e-9)

    def test_sign_and_distance_in_a_thin_wall(self):
        """A 0.1 mm plate: points inside the wall are negative and see the nearer face."""
        S = pc.Surface(*box(20, 20, 0.1), name="plate")
        z = np.array([-0.2, -0.06, -0.049, -0.01, 0.0, 0.01, 0.049, 0.06, 0.2])
        P = np.column_stack([np.full(len(z), 3.0), np.full(len(z), -2.0), z])
        d, _ = S.signed_distance(P)
        self.assertLess(np.abs(d - box_sdf(P, 20, 20, 0.1)).max(), 1e-12)
        self.assertTrue(((d < 0) == (np.abs(z) < 0.05)).all())

    @unittest.skipIf(trimesh is None, "trimesh is the independent reference")
    def test_against_an_independent_brute_force(self):
        m = trimesh.creation.icosphere(subdivisions=3, radius=20)
        S = pc.Surface(m.vertices, m.faces)
        rng = np.random.default_rng(5)
        P = rng.uniform(-30, 30, (300, 3))
        tri = m.triangles
        worst = 0.0
        for p in P:
            q = trimesh.triangles.closest_point(tri, np.tile(p, (len(tri), 1)))
            best = np.linalg.norm(q - p, axis=1).min()
            d, _ = S.signed_distance(p[None])
            worst = max(worst, abs(abs(d[0]) - best))
        self.assertLess(worst, 1e-9)

    def test_vertex_sampling_would_be_wrong_so_distance_is_to_the_triangle(self):
        """A point above the middle of a big face is its height, not the distance to a vertex."""
        S = pc.Surface(*box(100, 100, 100), name="big")
        d, _ = S.signed_distance(np.array([[0.0, 0.0, 51.0], [30.0, -20.0, -50.5]]))
        self.assertAlmostEqual(d[0], 1.0, places=12)
        self.assertAlmostEqual(d[1], 0.5, places=12)

    def test_rejects_inverted_open_and_nonmanifold_meshes(self):
        pts, f = box(10, 10, 10)
        with self.assertRaisesRegex(ValueError, "inside out"):
            pc.Surface(pts, f[:, ::-1], name="flipped")
        with self.assertRaisesRegex(ValueError, "open"):
            pc.Surface(pts, f[:-1], name="hole")
        twice = np.vstack([f, f])
        with self.assertRaises(ValueError):
            pc.Surface(pts, twice, name="doubled")
        with self.assertRaisesRegex(ValueError, "empty"):
            pc.Surface(pts, f[:0])

    def test_inverted_remaining_is_rejected_by_the_comparison(self):
        design = box(10, 10, 10)
        pts, f = design
        with self.assertRaisesRegex(ValueError, "inside out"):
            pc.check_part(design, (pts, f[:, ::-1]))
        with self.assertRaisesRegex(ValueError, "inside out"):
            pc.check_part((pts, f[:, ::-1]), design)

    def test_mesh_inputs_stl_json_and_arrays(self):
        mesh = box(8, 6, 4)
        with tempfile.TemporaryDirectory() as folder:
            stl = Path(folder) / "m.stl"
            stl.write_bytes(stl_bytes(mesh))
            js = Path(folder) / "m.json"
            js.write_text(json.dumps(mesh_dict(mesh)))
            for src in (stl, str(stl), js, mesh_dict(mesh), mesh, stl.read_bytes()):
                S = pc.Surface(*pc.load_mesh(src))
                self.assertAlmostEqual(S.volume, 8 * 6 * 4, places=4)

    def test_ascii_stl(self):
        pts, f = box(2, 2, 2)
        text = "solid x\n" + "".join(
            "facet normal 0 0 0\nouter loop\n" + "".join("vertex %.6f %.6f %.6f\n" % tuple(pts[i]) for i in tri)
            + "endloop\nendfacet\n" for tri in f) + "endsolid x\n"
        S = pc.Surface(*pc.read_stl(text.encode()))
        self.assertAlmostEqual(S.volume, 8.0, places=9)


@unittest.skipUnless(HAVE, "numpy and scipy are needed (use .venv/bin/python)")
class Deviation(unittest.TestCase):
    def test_offset_spheres_both_ways(self):
        """Concentric spheres 0.05 apart. The polyhedra differ from the spheres by the sagitta only."""
        R, delta, steps, n = 20.0, 0.05, 60, 120
        inner = revolve(sphere_profile(R, steps), n)
        outer = revolve(sphere_profile(R + delta, steps), n)
        sag = (R + delta) * (1 - math.cos(math.pi / steps / 2 * 1.0)) + (R + delta) * (1 - math.cos(math.pi / n))
        report, arrays = pc.check_part(inner, outer, tolerance=0.02)
        r2d, d2r = report["remaining_to_design"], report["design_to_remaining"]
        # remaining vertices are on the outer sphere, design faces are chords of the inner sphere
        self.assertGreaterEqual(arrays["remaining_vertices"].min(), delta - 1e-9)
        self.assertLessEqual(arrays["remaining_vertices"].max(), delta + sag)
        self.assertEqual(r2d["max_gouge_mm"], 0.0)
        self.assertGreaterEqual(r2d["max_excess_mm"], delta - 1e-9)
        self.assertLessEqual(r2d["max_excess_mm"], delta + sag)
        # design vertices lie inside the remaining solid: excess of at most delta, never a gouge
        self.assertEqual(d2r["max_gouge_mm"], 0.0)
        self.assertLessEqual(d2r["max_excess_mm"], delta + 1e-9)
        self.assertGreaterEqual(d2r["max_excess_mm"], delta - sag)
        self.assertGreater(r2d["area_outside_tolerance_percent"], 99.0)
        self.assertAlmostEqual(r2d["excess_volume_mm3"], delta * 4 * math.pi * (R + delta) ** 2, delta=0.02 *
                               delta * 4 * math.pi * R * R)
        # swapped roles: the same shells now show a gouge of the same size and no excess
        swapped, _ = pc.check_part(outer, inner, tolerance=0.02)
        self.assertEqual(swapped["remaining_to_design"]["max_excess_mm"], 0.0)
        self.assertGreaterEqual(swapped["remaining_to_design"]["max_gouge_mm"], delta - sag)
        self.assertLessEqual(swapped["remaining_to_design"]["max_gouge_mm"], delta + 1e-9)

    def groove(self, depth=0.05, n=180):
        design = revolve([(0, 0), (0, 10), (40, 10), (40, 0)], n)
        remaining = revolve([(0, 0), (0, 10), (18, 10), (18, 10 - depth), (22, 10 - depth), (22, 10), (40, 10), (40, 0)], n)
        return design, remaining

    def test_cylinder_with_a_known_groove(self):
        n, depth = 180, 0.05
        design, remaining = self.groove(depth, n)
        report, arrays = pc.check_part(design, remaining, tolerance=0.04)
        # a point radially under a vertex of the groove floor is 0.05 cos(half the facet angle) from the plane
        exact = depth * math.cos(math.pi / n)
        r2d = report["remaining_to_design"]
        self.assertAlmostEqual(r2d["max_gouge_mm"], exact, delta=1e-9)
        self.assertLess(r2d["max_excess_mm"], 1e-9)
        self.assertAlmostEqual(arrays["remaining_vertices"].min(), -exact, delta=1e-9)
        floor = 4.0 * n * 2 * (10 - depth) * math.sin(math.pi / n)
        self.assertAlmostEqual(r2d["area_outside_tolerance_mm2"], floor, delta=0.05 * floor)
        walls = 2 * n * 0.5 * depth * 2 * 10 * math.sin(math.pi / n)  # 2 rings of annular walls
        self.assertAlmostEqual(r2d["gouge_volume_mm3"], floor * exact + 0.5 * depth * walls, delta=0.03 * floor * exact)
        self.assertLess(r2d["excess_volume_mm3"], 1e-9)
        # the design sees the groove too: its midpoints over the groove are outside the remaining solid.
        # A design point on a vertex ray is nearest to a vertex of the floor polygon, a full 0.05 away.
        d2r = report["design_to_remaining"]
        self.assertAlmostEqual(d2r["max_gouge_mm"], depth, delta=1e-9)
        self.assertAlmostEqual(report["summary"]["max_gouge_mm"], depth, delta=1e-9)

    def test_x_limits_exclude_only_what_they_name(self):
        design, remaining = self.groove()
        whole, _ = pc.check_part(design, remaining, tolerance=0.04)
        away, _ = pc.check_part(design, remaining, tolerance=0.04, x_min=25.0)
        self.assertGreater(whole["remaining_to_design"]["max_gouge_mm"], 0.04)
        self.assertLess(away["remaining_to_design"]["max_gouge_mm"], 1e-9)
        self.assertLess(away["remaining_to_design"]["area_outside_tolerance_mm2"], 1e-9)
        self.assertGreater(away["remaining_to_design"]["excluded_by_x"]["samples"], 0)
        self.assertGreater(away["remaining_to_design"]["excluded_by_x"]["area_mm2"], 0.0)
        self.assertEqual(away["x_limits_mm"]["min"], 25.0)
        self.assertEqual(whole["remaining_to_design"]["excluded_by_x"]["samples"], 0)
        both, _ = pc.check_part(design, remaining, tolerance=0.04, x_min=15.0, x_max=25.0)
        self.assertGreater(both["remaining_to_design"]["max_gouge_mm"], 0.04)
        cut, _ = pc.check_part(design, remaining, tolerance=0.04, x_max=15.0)
        self.assertLess(cut["remaining_to_design"]["max_gouge_mm"], 1e-9)

    def planted(self, patch_z, nx=21):
        xs = list(np.linspace(-20, 20, nx))
        flat = slab(xs, xs, lambda x, y: 10.0)
        hit = slab(xs, xs, lambda x, y: 10.0 + (patch_z if abs(x) <= 4.0 and abs(y) <= 4.0 else 0.0))
        return flat, hit

    def test_planted_gouge_of_0_05(self):
        design, remaining = self.planted(-0.05)
        report, arrays = pc.check_part(design, remaining, tolerance=0.02)
        r2d = report["remaining_to_design"]
        self.assertAlmostEqual(r2d["max_gouge_mm"], 0.05, delta=1e-9)
        self.assertEqual(r2d["max_excess_mm"], 0.0)
        self.assertAlmostEqual(arrays["remaining_vertices"].min(), -0.05, delta=1e-9)
        self.assertEqual(int((arrays["remaining_vertices"] < -0.04).sum()), 25)  # the 5 x 5 patch vertices
        # 8 x 8 mm patch plus a ramp of one cell on two sides (a heightfield cannot make a wall)
        self.assertGreater(r2d["gouge_volume_mm3"], 0.05 * 64 * 0.9)
        self.assertLess(r2d["gouge_volume_mm3"], 0.05 * 144)
        self.assertAlmostEqual(report["summary"]["max_gouge_mm"], 0.05, delta=1e-9)
        self.assertEqual(report["summary"]["max_excess_mm"], 0.0)

    def test_planted_excess_of_0_05(self):
        design, remaining = self.planted(+0.05)
        report, arrays = pc.check_part(design, remaining, tolerance=0.02)
        r2d = report["remaining_to_design"]
        self.assertAlmostEqual(r2d["max_excess_mm"], 0.05, delta=1e-9)
        self.assertEqual(r2d["max_gouge_mm"], 0.0)
        self.assertAlmostEqual(arrays["remaining_vertices"].max(), 0.05, delta=1e-9)
        self.assertGreater(r2d["excess_volume_mm3"], 0.05 * 64 * 0.9)
        self.assertEqual(r2d["gouge_volume_mm3"], 0.0)
        self.assertGreater(r2d["area_outside_tolerance_mm2"], 60.0)
        # the same defect seen from the design: its surface is inside the remaining solid
        self.assertAlmostEqual(report["design_to_remaining"]["max_excess_mm"], 0.05, delta=1e-9)

    def test_a_gouge_between_vertices_needs_refinement(self):
        """A dent smaller than the mesh is missed by vertices and found when sampling is refined."""
        xs = list(np.linspace(-20, 20, 5))
        design = slab(xs, xs, lambda x, y: 10.0)
        fine = list(np.linspace(-20, 20, 81))
        dent = slab(fine, fine, lambda x, y: 10.0 - 0.05 * max(0.0, 1 - math.hypot(x, y) / 0.6))
        coarse, _ = pc.check_part(design, dent, tolerance=0.02)
        self.assertAlmostEqual(coarse["remaining_to_design"]["max_gouge_mm"], 0.05, delta=1e-9)  # remaining is fine
        report, _ = pc.check_part(dent, design, tolerance=0.02)
        self.assertEqual(report["remaining_to_design"]["max_gouge_mm"], 0.0)  # the coarse remaining has no dent
        self.assertAlmostEqual(report["design_to_remaining"]["max_gouge_mm"], 0.0, delta=1e-12)
        self.assertAlmostEqual(report["design_to_remaining"]["max_excess_mm"], 0.05, delta=1e-9)

    def test_identical_meshes_have_no_deviation(self):
        mesh = revolve(sphere_profile(10.0, 40), 80)
        report, arrays = pc.check_part(mesh, mesh)
        for key in ("rms_mm", "max_excess_mm", "max_gouge_mm", "area_outside_tolerance_mm2"):
            self.assertLess(report["summary"][key], 1e-9)
        self.assertLess(np.abs(arrays["remaining_vertices"]).max(), 1e-9)

    def test_vertex_array_follows_the_input_order_with_unwelded_vertices(self):
        """An STL repeats every vertex per triangle. The colour array must still have one value per input vertex."""
        design = box(10, 10, 10)
        remaining = box(10, 10, 10.1)
        pts, f = remaining
        tri_pts = pts[f].reshape(-1, 3)
        tri_f = np.arange(len(tri_pts)).reshape(-1, 3)
        report, arrays = pc.check_part(design, (tri_pts, tri_f))
        self.assertEqual(len(arrays["remaining_vertices"]), len(tri_pts))
        top = tri_pts[:, 2] > 5.04
        self.assertTrue(np.allclose(arrays["remaining_vertices"][top], 0.05, atol=1e-9))
        self.assertTrue(np.allclose(arrays["remaining_vertices"][tri_pts[:, 2] < 0], 0.05, atol=1e-9))  # bottom grew too

    def test_report_is_json_and_states_the_measuring_error(self):
        design, remaining = self.planted(-0.05)
        report, _ = pc.check_part(design, remaining, stock=[-20, -20, 0, 20, 20, 10], x_min=-19, x_max=19)
        text = json.dumps(report)
        self.assertIn("measuring_error_mm", text)
        err = report["measuring_error_mm"]
        self.assertLess(err["distance_engine"], 0.005)
        self.assertGreater(err["sampling_bound_rigorous"], 0.0)
        self.assertTrue(report["design_inside_stock"])
        self.assertIn("positive = excess", report["sign"])
        self.assertLessEqual(report["remaining_to_design"]["sampling_residual_mm"], 0.05 + 1e-9)

    def test_refined_sampling_bounds_the_sampling_error(self):
        design, remaining = self.planted(-0.05, nx=3)
        report, _ = pc.check_part(design, remaining, refine_mm=2.0)
        self.assertLessEqual(report["measuring_error_mm"]["sampling_bound_rigorous"], 2.0 / math.sqrt(3) + 1e-9)
        self.assertLess(report["remaining_to_design"]["max_excess_mm"], 1e-9)

    def test_carve_job_adapter(self):
        design, remaining = self.groove()
        flat = pc.check(mesh_dict(design), mesh_dict(remaining), tolerance_mm=0.04)
        for key in ("rms", "p95", "max_excess", "max_gouge", "rms_mm", "p95_abs_mm"):
            self.assertIn(key, flat)
        self.assertAlmostEqual(flat["max_gouge"], 0.05, delta=1e-9)
        self.assertAlmostEqual(flat["report"]["remaining_to_design"]["max_gouge_mm"], 0.05 * math.cos(math.pi / 180), delta=1e-9)


@unittest.skipUnless(HAVE, "numpy and scipy are needed (use .venv/bin/python)")
class Reach(unittest.TestCase):
    XS = [-10, -5, -1.0, -0.55, -0.5, 0.5, 0.55, 1.0, 5, 10]
    YS = [-10, -5, 0, 5, 10]

    def slotted(self):
        return slab(self.XS, self.YS, lambda x, y: 4.0 if abs(x) <= 0.5 else 10.0)

    def cutter(self, d, tip="ball"):
        return {"number": 1, "tip": tip, "diameter": d, "tip_radius": d / 2, "flute": 8, "shank": d, "stickout": 20}

    def floor_flags(self, d):
        design = pc.Surface(*self.slotted(), name="slot")
        flags, info = pc.reach(design, [self.cutter(d)], "planar", voxel_mm=0.1)
        c = design.centroid
        floor = (np.abs(c[:, 0]) < 0.3) & (np.abs(c[:, 2] - 4.0) < 1e-9) & (design.N[:, 2] > 0.99)
        top = (np.abs(c[:, 0]) > 1.5) & (np.abs(c[:, 2] - 10.0) < 1e-9) & (design.N[:, 2] > 0.99)
        self.assertTrue(floor.any() and top.any())
        return flags[floor], flags[top], info

    def test_a_big_ball_cannot_reach_the_slot_floor(self):
        floor, top, info = self.floor_flags(3.0)
        self.assertFalse(floor.any())
        self.assertTrue(top.all())
        self.assertIn("estimate", info["note"].lower())

    def test_a_small_ball_reaches_it(self):
        floor, top, _ = self.floor_flags(0.6)
        self.assertTrue(floor.all())
        self.assertTrue(top.all())

    def test_a_flat_endmill_cannot_cut_a_slope_but_a_ball_can(self):
        xs = list(np.linspace(-10, 10, 21))
        ramp = pc.Surface(*slab(xs, xs, lambda x, y: 10.0 + 0.8 * x), name="ramp")  # about 38.7 degrees
        flat = {"number": 1, "tip": "flat", "diameter": 4, "flute": 8}
        ball = {"number": 2, "tip": "ball", "diameter": 4, "flute": 8}
        sloped = ramp.N[:, 2] < 0.99
        sloped &= ramp.N[:, 2] > 0.5
        a, _ = pc.reach(ramp, [flat], "planar", voxel_mm=0.2)
        b, _ = pc.reach(ramp, [ball], "planar", voxel_mm=0.2)
        top = sloped & (np.abs(ramp.centroid[:, 0]) < 8)
        self.assertTrue(top.any())
        self.assertFalse(a[top].any())
        self.assertTrue(b[top].all())

    def test_rotary_angle_makes_a_side_surface_reachable(self):
        """A vertical wall (normal along +Y) cannot be cut by a ball pointing -Z at A=0 but can once A turns."""
        part = pc.Surface(*box(20, 20, 20), name="cube")
        ball = {"number": 1, "tip": "ball", "diameter": 3, "flute": 6, "shank": 3, "stickout": 30}
        side = part.N[:, 1] > 0.99
        planar, _ = pc.reach(part, [ball], "planar", voxel_mm=0.2, tilt_deg=2.0)
        rotary, _ = pc.reach(part, [ball], "rotary", voxel_mm=0.2, tilt_deg=2.0)
        self.assertTrue(rotary[side].all())
        self.assertTrue(rotary.all())
        self.assertTrue(planar[part.N[:, 2] > 0.99].all())
        self.assertFalse(planar[part.N[:, 2] < -0.99].any())  # the underside is never reachable from above

    def test_report_splits_reachable_from_unreachable(self):
        design = self.slotted()
        xs = self.XS
        remaining = slab(xs, self.YS, lambda x, y: (4.0 if abs(x) <= 0.5 else 10.0) + (0.3 if abs(x) <= 0.5 else 0.0))
        report, _ = pc.check_part(design, remaining, [self.cutter(3.0)], mode="planar", tolerance=0.05, voxel_mm=0.1)
        r2d = report["remaining_to_design"]
        self.assertGreater(r2d["unreachable"]["max_excess_mm"], 0.2)  # the slot floor is 0.3 high
        self.assertGreater(r2d["unreachable"]["area_mm2"], 0.0)
        self.assertGreater(r2d["reachable"]["area_mm2"], r2d["unreachable"]["area_mm2"])
        self.assertAlmostEqual(r2d["reachable"]["area_mm2"] + r2d["unreachable"]["area_mm2"], r2d["area_mm2"], places=6)
        self.assertIn("reach", report)
        self.assertIsNotNone(report["reach"]["voxel_mm"])


@unittest.skipUnless(HAVE, "numpy and scipy are needed (use .venv/bin/python)")
class NcCheck(unittest.TestCase):
    TOOLS = [
        {"number": 1, "tip": "ball", "diameter": 2, "flute": 6, "shank": 3, "stickout": 20},
        {"number": 2, "tip": "flat", "diameter": 6, "flute": 8, "shank": 6, "stickout": 20},
    ]
    SOURCE = ("T1 M6\nG0 X-5 Y0 Z5\nG1 Z-0.05 F100\nG1 X5 F200\nG0 Z5\n"
              "T2 M6\nG0 X0 Y0 Z5\nG1 Z-0.2 F100\nG0 Z5\nM30\n")

    @staticmethod
    def moves(rows):
        out = []
        for line, rapid, end in rows:
            out.append({"line": line, "rapid": rapid, "end": end, "feed": None if rapid else 100.0})
        return out

    def plate(self):
        return box(12, 12, 4, centre=(0, 0, -2))

    def run_source(self, **kw):
        moves = self.moves([
            (2, True, {"X": -5.0, "Y": 0.0, "Z": 5.0}), (3, False, {"Z": -0.05}), (4, False, {"X": 5.0}),
            (5, True, {"Z": 5.0}), (7, True, {"X": 0.0, "Y": 0.0, "Z": 5.0}), (8, False, {"Z": -0.2}),
            (9, True, {"Z": 5.0})])
        return pc.check_nc(self.plate(), self.SOURCE, self.TOOLS, moves=moves, **kw)

    def test_tool_numbers_come_from_t_and_m6_lines(self):
        by = pc.tools_by_line("G21\nT3\nG0 X1\nM6\nG1 X2 (T9 M6 in a comment)\nT5 M06\nG0 X3 ; T7 M6\nM30\n")
        self.assertEqual(by, {1: None, 2: None, 3: None, 4: 3, 5: 3, 6: 5, 7: 5, 8: 5})
        self.assertEqual(pc.tools_by_line("T12M6\nG1 X1")[2], 12)

    def test_worst_gouge_per_tool_and_line(self):
        report = self.run_source(design_spacing_mm=0.02, step_mm=0.02)
        worst = report["worst_per_tool"]
        # tool 1: a ball of radius 1 buried 0.05 mm in a plane. Design samples are 0.02 apart, so the
        # read can be low by at most (0.02 / sqrt 2)**2 / 2.
        self.assertAlmostEqual(worst["1"]["gouge_mm"], 0.05, delta=1.1e-4)
        self.assertIn(worst["1"]["line"], (3, 4))
        self.assertLessEqual(worst["1"]["gouge_mm"], 0.05 + 1e-9)
        # tool 2: a flat bottom 0.2 under the surface reads exactly
        self.assertAlmostEqual(worst["2"]["gouge_mm"], 0.2, delta=1e-9)
        self.assertEqual(worst["2"]["line"], 8)
        lines = {(r["tool"], r["line"]) for r in report["lines_over_tolerance"]}
        self.assertIn((2, 8), lines)
        self.assertIn((1, 4), lines)
        self.assertEqual(report["tools_without_cutter"], [])
        self.assertAlmostEqual(worst["2"]["pose"]["Z"], -0.2, places=9)
        self.assertLess(report["measuring_error_mm"]["design_sampling_under_read"], 0.005)

    def test_read_error_stays_inside_the_stated_bound(self):
        for spacing in (0.2, 0.1, 0.05):
            report = self.run_source(design_spacing_mm=spacing, step_mm=0.05)
            read = report["worst_per_tool"]["1"]["gouge_mm"]
            bound = report["measuring_error_mm"]["design_sampling_under_read"]
            self.assertLessEqual(read, 0.05 + 1e-9)
            self.assertGreaterEqual(read, 0.05 - bound - 1e-9, spacing)

    def test_a_clear_path_reports_no_gouge(self):
        moves = self.moves([(2, True, {"X": -5.0, "Y": 0.0, "Z": 5.0}), (3, False, {"Z": 0.3}), (4, False, {"X": 5.0})])
        report = pc.check_nc(self.plate(), "T1 M6\nG0 X-5 Y0 Z5\nG1 Z0.3\nG1 X5\n", self.TOOLS, moves=moves)
        self.assertEqual(report["max_gouge_mm"], 0.0)
        self.assertEqual(report["lines_over_tolerance"], [])
        self.assertEqual(report["worst_per_tool"], {})

    def test_an_allowance_is_not_a_gouge(self):
        moves = self.moves([(2, True, {"X": -5.0, "Y": 0.0, "Z": 5.0}), (3, False, {"Z": 0.0}), (4, False, {"X": 5.0})])
        report = pc.check_nc(self.plate(), "T1 M6\nG0 X-5 Y0 Z5\nG1 Z0\nG1 X5\n", self.TOOLS, moves=moves)
        self.assertLess(report["max_gouge_mm"], 1e-9)

    def test_unknown_tool_and_missing_t_lines_are_reported(self):
        moves = self.moves([(1, False, {"X": 0.0, "Y": 0.0, "Z": 8.0}), (3, False, {"X": 1.0})])
        report = pc.check_nc(self.plate(), "G0 X0\nT9 M6\nG1 X1\nG1 X2\n", self.TOOLS, moves=moves)
        self.assertEqual(report["tools_without_cutter"], [9])
        self.assertGreater(report["samples_without_tool"], 0)

    def test_the_shank_is_a_separate_finding(self):
        """A tool with a thin cutting part and a fat shank: the shank touches a step the flutes clear."""
        stepped = slab([-20, -5, -4.9, 20], [-20, 20], lambda x, y: 5.0 if x < -4.95 else 0.0)
        tool = {"number": 1, "tip": "flat", "diameter": 1, "flute": 2, "shank": 6, "stickout": 20}
        moves = self.moves([(2, False, {"X": -4.0, "Y": 0.0, "Z": 0.5}), (3, False, {"X": -3.8})])
        report = pc.check_nc(stepped, "T1 M6\nG1 X-4 Y0 Z0.5\nG1 X-3.8\n", [tool], moves=moves, design_spacing_mm=0.1)
        self.assertLess(report["max_gouge_mm"], 1e-9)
        self.assertGreater(report["max_shank_mm"], 0.0)

    def test_rotary_a_axis_uses_the_part_frame(self):
        """A cylinder about X. At A = 0 and A = 90 the same radial plunge cuts the same depth."""
        part = revolve([(0, 0), (0, 10), (20, 10), (20, 0)], 360)
        tool = {"number": 1, "tip": "ball", "diameter": 2, "flute": 6, "shank": 3, "stickout": 20}
        for a, end in ((0.0, {"X": 10.0, "Y": 0.0, "Z": 9.95, "A": 0.0}), (90.0, {"X": 10.0, "Y": 0.0, "Z": 9.95, "A": 90.0}),
                       (-135.0, {"X": 10.0, "Y": 0.0, "Z": 9.95, "A": -135.0})):
            moves = self.moves([(2, False, {"X": 10.0, "Y": 0.0, "Z": 15.0, "A": a}), (3, False, end)])
            report = pc.check_nc(part, "T1 M6\nG1 X15 Y0 Z15\nG1 Z9.95\n", [tool], moves=moves,
                                 design_spacing_mm=0.03, step_mm=0.02, tolerance=0.02)
            self.assertAlmostEqual(report["max_gouge_mm"], 0.05, delta=5e-4, msg=f"A={a}")
        # A that does not turn the surface under the tool leaves it clear
        moves = self.moves([(2, False, {"X": 10.0, "Y": 0.0, "Z": 15.0, "A": 0.0}), (3, False, {"Z": 10.3, "A": 0.0})])
        self.assertEqual(pc.check_nc(part, "T1 M6\nG1 Z15\nG1 Z10.3\n", [tool], moves=moves)["max_gouge_mm"], 0.0)

    def test_arc_moves_are_followed_along_their_path(self):
        moves = [
            {"line": 2, "rapid": True, "end": {"X": 0.0, "Y": 0.0, "Z": 5.0}, "feed": None},
            {"line": 3, "rapid": False, "end": {"X": 10.0, "Y": 0.0, "Z": -0.05}, "feed": 100.0,
             "path": [{"X": 5 - 5 * math.cos(math.radians(t)), "Y": 5 * math.sin(math.radians(t)), "Z": -0.05}
                      for t in range(10, 181, 10)]},
        ]
        report = pc.check_nc(self.plate(), "T1 M6\nG0 X0 Y0 Z5\nG2 X10 Y0 I5 Z-0.05\n", self.TOOLS, moves=moves,
                             design_spacing_mm=0.05, step_mm=0.05)
        self.assertAlmostEqual(report["worst_per_tool"]["1"]["gouge_mm"], 0.05, delta=1e-3)
        self.assertEqual(report["worst_per_tool"]["1"]["line"], 3)

    def test_the_mill_review_moves_are_the_input(self):
        """End to end with the real review (whichever engine is the default). Skipped if it cannot run."""
        source = self.SOURCE
        try:
            report = pc.check_nc(self.plate(), source, self.TOOLS, design_spacing_mm=0.05, step_mm=0.05)
        except ValueError as exc:
            self.skipTest(str(exc))
        self.assertAlmostEqual(report["worst_per_tool"]["2"]["gouge_mm"], 0.2, delta=1e-6)
        self.assertEqual(report["worst_per_tool"]["2"]["line"], 8)
        self.assertGreater(report["worst_per_tool"]["1"]["gouge_mm"], 0.045)


@unittest.skipUnless(HAVE, "numpy and scipy are needed (use .venv/bin/python)")
class Cli(unittest.TestCase):
    def test_deviation_command_writes_report_and_colour_array(self):
        design, remaining = Deviation().planted(-0.05)
        with tempfile.TemporaryDirectory() as folder:
            f = Path(folder)
            (f / "d.stl").write_bytes(stl_bytes(design))
            (f / "r.json").write_text(json.dumps(mesh_dict(remaining)))
            (f / "c.json").write_text(json.dumps([{"number": 1, "tip": "ball", "diameter": 2, "flute": 6}]))
            rc = pc.main(["deviation", "--design", str(f / "d.stl"), "--remaining", str(f / "r.json"),
                          "--cutters", str(f / "c.json"), "--mode", "planar", "--tolerance", "0.02",
                          "--out", str(f / "report.json"), "--deviation", str(f / "dev.npy")])
            self.assertEqual(rc, 0)
            report = json.loads((f / "report.json").read_text())
            self.assertAlmostEqual(report["remaining_to_design"]["max_gouge_mm"], 0.05, delta=1e-7)
            dev = np.load(f / "dev.npy")
            self.assertEqual(dev.shape, (len(remaining[0]),))
            self.assertAlmostEqual(float(dev.min()), -0.05, places=6)

    def test_nc_command(self):
        with tempfile.TemporaryDirectory() as folder:
            f = Path(folder)
            (f / "d.stl").write_bytes(stl_bytes(box(40, 40, 10, centre=(0, 0, -5))))
            (f / "c.json").write_text(json.dumps(NcCheck.TOOLS))
            (f / "p.nc").write_text(NcCheck.SOURCE)
            try:
                rc = pc.main(["nc", "--design", str(f / "d.stl"), "--nc", str(f / "p.nc"),
                              "--cutters", str(f / "c.json"), "--out", str(f / "nc.json")])
            except ValueError as exc:
                self.skipTest(str(exc))
            self.assertEqual(rc, 0)
            self.assertIn("worst_per_tool", json.loads((f / "nc.json").read_text()))


@unittest.skipUnless(HAVE and BENCH, "set PART_CHECK_BENCH=1 for the 300,000-triangle timing")
class Speed(unittest.TestCase):
    def test_300k_triangles_each_side_in_under_60_seconds(self):
        if trimesh is not None:  # a quasi-uniform mesh, like a scanned or sculpted part
            ico = lambda r: (lambda m: (np.asarray(m.vertices), np.asarray(m.faces)))(
                trimesh.creation.icosphere(subdivisions=7, radius=r))
            design, remaining = ico(20.0), ico(20.05)
        else:  # a revolved sphere: poles give thin triangles, so this is the slower case
            design, remaining = revolve(sphere_profile(20.0, 400), 400), revolve(sphere_profile(20.05, 400), 400)
        self.assertGreater(len(design[1]), 300_000)
        cutters = [{"number": 1, "tip": "ball", "diameter": 3, "flute": 8, "shank": 3, "stickout": 20}]
        start = time.perf_counter()
        report, arrays = pc.check_part(design, remaining, cutters, mode="rotary", tolerance=0.02)
        elapsed = time.perf_counter() - start
        print(f"\n300k-triangle check with reach: {elapsed:.1f} s")
        self.assertLess(elapsed, 60.0)
        self.assertGreaterEqual(arrays["remaining_vertices"].min(), 0.05 - 1e-9)
        self.assertEqual(report["summary"]["max_gouge_mm"], 0.0)


if __name__ == "__main__":
    unittest.main()
