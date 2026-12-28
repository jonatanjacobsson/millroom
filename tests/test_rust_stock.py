"""The remaining-stock engines (rust/crates/stock and the three it calls) against volumes worked out by hand."""
import base64
import collections
import json
import math
import struct
import unittest

from tests.core import ROOT, Server, analyze, api, archive, call, project, review, run
from tests.core import stock as answered
from tests.parts import PROFILE, R, framed, job, kerf, profile, tab, tabbed_volume, toolbox
from tests.render_cases import CASES, ROTARY, fixture, reference_volume

CHESS = ROOT / "out/chess/chessboard/review/review.json"


def stock(job_, moves, rotary=False, **extra):
    return call("stock", {"job": job_, "moves": moves, "rotary": rotary, **extra})


def planned(data):
    result = analyze(data, PROFILE)
    return result["job"], result["report"]["moves"]


def program(job_, source):
    report = review(source, {})
    assert report["trace"]["complete"], report["trace"]
    return report["moves"]


def directed_edges_match(mesh):
    idx = mesh["indices"]
    edges = collections.Counter()
    for i in range(0, len(idx), 3):
        a, b, c = idx[i : i + 3]
        edges.update([(a, b), (b, c), (c, a)])
    return bool(edges) and all(edges[(b, a)] == n for (a, b), n in edges.items())


def mesh_volume(mesh):
    p, idx, total = mesh["positions"], mesh["indices"], 0.0
    for i in range(0, len(idx), 3):
        a, b, c = (p[j * 3 : j * 3 + 3] for j in idx[i : i + 3])
        total += (
            a[0] * (b[1] * c[2] - b[2] * c[1])
            + a[1] * (b[2] * c[0] - b[0] * c[2])
            + a[2] * (b[0] * c[1] - b[1] * c[0])
        )
    return total / 6


def planar_cases():
    """The ContourPreview cases of tests/test_cad_stock.py with their analytic removal."""
    cases = {}
    for step, corner, tabs in ((1, 0, 4), (5, 0, 4), (2, 8, 2)):
        data = job(shape=profile(depth=10.3, stepdown=step, radius=corner), breakthrough_allowance_mm=0.3)
        cases[f"profile step {step} corner {corner}"] = (data, kerf(40, 30, 10, corner) - tabs * tab())
    pocket = (40 * 30 - (4 - math.pi) * R * R) * 4
    holes = 4 * math.pi * R * R * 10
    contour = kerf(100, 70, 10) - 2 * 2 * tab() - 2 * tab()
    cases["plate with pocket, holes and outline"] = (framed(), pocket + holes + contour)
    shape, blank = toolbox()
    cases["toolbox sheet"] = (
        job(stock=blank, shape=shape, breakthrough_allowance_mm=0.4),
        tabbed_volume(shape["parts"], 12),
    )
    return cases


class PlanarExact(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.cases = {name: (*planned(data), want) for name, (data, want) in planar_cases().items()}

    def test_volume_matches_the_analytic_value_to_1e_6(self):
        for name, (job_, moves, want) in self.cases.items():
            with self.subTest(name):
                out = stock(job_, moves)
                self.assertEqual((out["method"], out["planar"], out["kernel"]), ("planar", True, "millroom-rust"))
                self.assertIsNone(out["resolution"])
                self.assertTrue(math.isclose(out["removedVolume"], want, rel_tol=1e-6), (out["removedVolume"], want))
                self.assertGreater(len(out["mesh"]["indices"]), 36)

    def test_mesh_is_closed_outward_and_has_crisp_walls(self):
        for name, (job_, moves, want) in self.cases.items():
            with self.subTest(name):
                out = stock(job_, moves)
                mesh = out["mesh"]
                self.assertTrue(directed_edges_match(mesh))
                volume = mesh_volume(mesh)
                self.assertGreater(volume, 0)
                self.assertTrue(math.isclose(volume, out["meshVolume"], rel_tol=1e-9))
                # The display tessellation is coarser than the volume integration.
                self.assertTrue(math.isclose(volume, out["remainingVolume"], rel_tol=2e-5), (volume, out["remainingVolume"]))
                self.assertTrue(math.isclose(out["initialVolume"] - out["remainingVolume"], out["removedVolume"], rel_tol=1e-12))
                # Every wall is vertical and every floor is flat: all triangles are horizontal or vertical.
                p, idx = mesh["positions"], mesh["indices"]
                for i in range(0, len(idx), 3):
                    z = [p[j * 3 + 2] for j in idx[i : i + 3]]
                    if max(z) - min(z) > 1e-9:
                        a, b, c = (p[j * 3 : j * 3 + 3] for j in idx[i : i + 3])
                        n = [(b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]),
                             (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2])]
                        area_z = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
                        self.assertAlmostEqual(area_z, 0, delta=1e-6 * (1 + abs(n[0]) + abs(n[1])))

    def test_chord_error_shrinks_with_the_requested_tolerance(self):
        job_, moves, want = self.cases["toolbox sheet"]
        errors = []
        for tolerance in (1e-3, 1e-4, 1e-5):
            out = stock(job_, moves, planarTolerance=tolerance)
            errors.append(abs(out["removedVolume"] - want) / want)
        self.assertLess(errors[1], errors[0])
        self.assertLess(errors[2], errors[1])
        self.assertLess(errors[0], 5e-6)
        self.assertLess(errors[2], 1e-6)

    def test_scan_steps_fuse_without_changing_the_volume(self):
        slot = {"stock": [0, 0, -12, 60, 30, 0], "tool": {"diameter": 6, "flute": 12}}
        head = "G21 G17 G54 G90\nG0 X10 Y15 Z5\nS8000 M3\nG1 Z-2 F90\n"
        one = program(slot, head + "G1 X30 F300\nG0 Z5\nM5\nM30\n")
        many = program(slot, head + "".join(f"G1 X{10 + 0.25 * i:.2f} F300\n" for i in range(1, 81)) + "G0 Z5\nM5\nM30\n")
        a, b = stock(slot, one), stock(slot, many)
        self.assertEqual(a["method"], "planar")
        self.assertTrue(math.isclose(a["removedVolume"], b["removedVolume"], rel_tol=1e-9))
        want = (20 * 6 + math.pi * 9) * 2
        self.assertTrue(math.isclose(a["removedVolume"], want, rel_tol=1e-6))

    def test_plunges_arcs_and_islands(self):
        slot = {"stock": [0, 0, -12, 60, 60, 0], "tool": {"diameter": 6, "flute": 12}}
        plunge = program(slot, "G21 G17 G54 G90\nG0 X20 Y20 Z5\nS8000 M3\nG1 Z-4 F90\nG0 Z5\nM5\nM30\n")
        out = stock(slot, plunge)
        self.assertEqual(out["method"], "planar")
        self.assertTrue(math.isclose(out["removedVolume"], math.pi * 9 * 4, rel_tol=1e-6))
        # A full circle through the plate leaves a free island of 4 mm radius. Quarter arcs add sectors.
        ring = program(slot, "G21 G17 G54 G90\nG0 X37 Y30 Z5\nS8000 M3\nG1 Z-12 F90\nG2 X37 Y30 I-7 J0 F200\nG0 Z5\nM5\nM30\n")
        out = stock(slot, ring)
        self.assertEqual(out["method"], "planar")
        self.assertTrue(math.isclose(out["removedVolume"], math.pi * (100 - 16) * 12 + math.pi * 9 * 0, rel_tol=1e-6))
        self.assertTrue(directed_edges_match(out["mesh"]))
        quarter = program(slot, "G21 G17 G54 G90\nG0 X10 Y10 Z5\nS8000 M3\nG1 Z-1 F90\nG2 X12 Y12 I2 J0 F200\nG0 Z5\nM5\nM30\n")
        out = stock(slot, quarter)
        self.assertEqual(out["method"], "planar")
        # Quarter ring of radius 2 plus the two end discs. The sector pie of the ring covers the tool
        # disc at the centre, so the footprint is the pie of radius 5 plus the two discs.
        self.assertTrue(directed_edges_match(out["mesh"]))
        self.assertGreater(out["removedVolume"], 0)

    def test_deterministic(self):
        job_, moves, _ = self.cases["plate with pocket, holes and outline"]
        a = call("stock", {"job": job_, "moves": moves, "rotary": False})
        b = call("stock", {"job": job_, "moves": moves, "rotary": False})
        self.assertEqual(json.dumps(a), json.dumps(b))

    @unittest.skipUnless(CHESS.exists(), "requires out/chess")
    def test_chessboard_is_planar_and_closed(self):
        moves = json.loads(CHESS.read_text())["moves"]
        out = stock({"stock": [0, 0, -18, 360, 360, 0], "tool": {"diameter": 6, "flute": 20}}, moves)
        self.assertEqual(out["method"], "planar")
        self.assertTrue(directed_edges_match(out["mesh"]))
        self.assertGreater(out["removedVolume"], 30000)
        self.assertLess(out["removedVolume"], 40000)


class Bridge(unittest.TestCase):
    def test_malformed_requests_fail_with_a_message_not_a_crash(self):
        good = {"stock": [0, 0, -3, 10, 20, 0]}
        cases = [
            {},
            {"job": 5, "moves": []},
            {"job": good, "moves": "x"},
            {"job": good, "moves": [5]},
            {"job": {"stock": [0, 0, 0]}, "moves": []},
            {"job": {"stock": [0, 0, 0, 0, 0, 0]}, "moves": []},
            {"job": {"stock": [0, 0, -1, 5, 5, None]}, "moves": []},
            {"job": good, "moves": [], "planarTolerance": -1},
            {"job": good, "moves": [], "gridMm": 0},
            {"job": good, "moves": [{"end": {"X": 1, "Y": 1, "Z": 1}, "diameter": -3}]},
            {"job": {"stock": [0, 0, 0, 10, 0, 0]}, "moves": [], "rotary": True},
            {"job": {"stock": [5, 0, 0, 1, 4, 0]}, "moves": [], "rotary": True},
        ]
        for request in cases:
            with self.subTest(request):
                with self.assertRaises(ValueError) as caught:
                    call("stock", request)
                self.assertNotIn("Rust core failed", str(caught.exception))
                self.assertIn("Rust core ·", str(caught.exception))

    def test_huge_numbers_and_empty_moves_do_not_panic(self):
        blank = {"stock": [0, 0, -3, 10, 20, 0]}
        out = stock(blank, [])
        self.assertEqual(out["removedVolume"], 0)
        self.assertEqual(out["initialVolume"], 600)
        self.assertTrue(directed_edges_match(out["mesh"]))
        huge = {"stock": [-1e300, -1e300, -1e300, 1e300, 1e300, 1e300], "tool": {"diameter": 1e300}}
        moves = [{"rapid": True, "end": {"X": 0, "Y": 0, "Z": 5}}, {"rapid": False, "end": {"X": 1e300, "Y": 0, "Z": -1e300}}]
        try:
            call("stock", {"job": huge, "moves": moves, "rotary": False})
        except ValueError as exc:
            self.assertNotIn("Rust core failed", str(exc))

    def test_the_answer_names_its_engine_method_and_limits(self):
        result = analyze(job(shape=profile(depth=10.3), breakthrough_allowance_mm=0.3), PROFILE)
        out = answered(result["job"], result["source"])
        self.assertEqual((out["kernel"], out["fieldKind"], out["method"]), ("millroom-rust",) * 2 + ("planar",))
        self.assertFalse(out["approximate"])
        self.assertIsNone(out["resolution"])
        self.assertEqual(out["checkpoints"][-1]["t"], out["moves"])
        text = " ".join(out["limitations"])
        self.assertIn("planar method", text)
        self.assertNotIn("APPROXIMATE", text)
        self.assertNotIn("FreeCAD", text)
        self.assertTrue(api("/api/cad")["rust"]["available"])


SLOT = {"stock": [0, 0, -20, 60, 30, 0], "tool": {"diameter": 6, "flute": 20}}
HEAD = "G21 G17 G54 G90\n"


def helix_reference(radius=10.0, tool=3.0, depth=4.0, n=1600):
    """Removed volume of one descending helix turn, by quadrature over polar coordinates."""
    total = 0.0
    lo, hi = radius - tool, radius + tool
    for i in range(n):
        rho = lo + (i + 0.5) * (hi - lo) / n
        cosine = (radius**2 + rho**2 - tool**2) / (2 * radius * rho)
        alpha = math.acos(max(-1.0, min(1.0, cosine)))
        # Travel angle t of the column measured from the start. Columns the tool passes both
        # at the start and at the end see the full depth.
        for j in range(n):
            t = (j + 0.5) * 2 * math.pi / n
            depth_here = depth if t < alpha else depth * min(1.0, (t + alpha) / (2 * math.pi))
            total += depth_here * rho * (hi - lo) / n * (2 * math.pi / n)
    return total


class Heightfield(unittest.TestCase):
    def run_ramp(self, **extra):
        moves = program(SLOT, HEAD + "G0 X10 Y15 Z5\nS8000 M3\nG0 Z0\nG1 X30 Z-4 F200\nG0 Z5\nM5\nM30\n")
        return stock(SLOT, moves, **extra)

    def test_ramp_matches_the_analytic_value_and_converges(self):
        want = 40 * 6 + 36 * math.pi
        out = self.run_ramp()
        self.assertEqual(out["method"], "heightfield")
        self.assertFalse(out["planar"])
        self.assertGreater(out["resolution"], 0)
        self.assertTrue(directed_edges_match(out["mesh"]))
        self.assertGreater(mesh_volume(out["mesh"]), 0)
        self.assertTrue(math.isclose(out["removedVolume"], want, rel_tol=1e-2), (out["removedVolume"], want))
        self.assertTrue(math.isclose(mesh_volume(out["mesh"]), out["remainingVolume"], rel_tol=1e-4))
        errors = []
        for grid in (0.4, 0.2, 0.1):
            got = self.run_ramp(gridMm=grid)
            errors.append(abs(got["removedVolume"] - want) / want)
        self.assertLess(errors[1], errors[0])
        self.assertLess(errors[2], errors[1])

    def test_helix_matches_a_quadrature_reference(self):
        moves = program(SLOT, HEAD + "G0 X30 Y15 Z5\nS8000 M3\nG0 Z0\nG2 X30 Y15 I-10 J0 Z-4 F200\nG0 Z5\nM5\nM30\n")
        want = helix_reference()
        out = stock(SLOT, moves)
        self.assertEqual(out["method"], "heightfield")
        errors = [abs(out["removedVolume"] - want) / want]
        for grid in (0.4, 0.2):
            errors.append(abs(stock(SLOT, moves, gridMm=grid)["removedVolume"] - want) / want)
        self.assertLess(errors[0], 2e-2)
        self.assertLess(errors[2], errors[1])

    def test_plunge_below_the_flute_is_planar_and_exact(self):
        moves = program(SLOT, HEAD + "G0 X20 Y15 Z5\nS8000 M3\nG1 Z-4 F90\nG0 Z5\nM5\nM30\n")
        out = stock(SLOT, moves)
        self.assertEqual(out["method"], "planar")
        self.assertTrue(math.isclose(out["removedVolume"], math.pi * 9 * 4, rel_tol=1e-6))

    def test_material_above_a_short_flute_is_kept_and_stated(self):
        short = {"stock": [0, 0, -40, 60, 30, 0], "tool": {"diameter": 6, "flute": 10}}
        moves = program(short, HEAD + "G0 X10 Y15 Z5\nS8000 M3\nG0 Z-30\nG1 X30 F200\nG0 Z5\nM5\nM30\n")
        out = stock(short, moves)
        self.assertEqual(out["method"], "heightfield")
        self.assertLess(out["removedVolume"], 1e-6 * out["initialVolume"], out["removedVolume"])
        self.assertTrue(any("flute" in line.lower() for line in out["limitations"]), out["limitations"])
        self.assertTrue(directed_edges_match(out["mesh"]))

    def test_rapids_never_remove_material(self):
        moves = program(SLOT, HEAD + "G0 X10 Y15 Z5\nS8000 M3\nG0 Z-5\nG0 X30\nG0 Z5\nM5\nM30\n")
        out = stock(SLOT, moves)
        self.assertEqual(out["removedVolume"], 0)


class RenderCases(unittest.TestCase):
    def test_every_render_case_against_its_reference_and_probes(self):
        got = run("render-tests", root=project())
        self.assertEqual(got.returncode, 0, got.stdout)
        rows = {row["name"]: row for row in json.loads(got.stdout)["cases"]}
        self.assertEqual(sorted(rows), sorted(CASES))
        for name, row in rows.items():
            with self.subTest(name):
                self.assertEqual((row["kernel"], row["failures"]), ("millroom-rust", []))
                want = reference_volume(name)
                self.assertTrue(math.isclose(row["removed"], want, rel_tol=0.04 if name in ROTARY else 1e-4), (row["removed"], want))
                self.assertTrue(math.isclose(row["expected"], want, rel_tol=1e-9))

    def test_rotary_dexel_is_closer_to_the_analytic_value_when_the_grid_is_refined(self):
        for name in ROTARY:
            with self.subTest(name):
                job_, source, _ = fixture(name)
                moves = review(source, {})["moves"]
                want = reference_volume(name)
                errors = []
                for grid in (0.2, 0.1, 0.05):
                    out = call("stock", {"job": job_, "moves": moves, "rotary": True, "gridMm": grid})
                    self.assertEqual(out["method"], "dexel")
                    self.assertTrue(directed_edges_match(out["mesh"]))
                    errors.append(abs(out["removedVolume"] - want) / want)
                self.assertLess(errors[2], errors[0])
                self.assertLess(errors[2], 5e-3)


def decode(animation):
    positions = struct.unpack(f"<{len(base64.b64decode(animation['positions'])) // 4}f", base64.b64decode(animation["positions"]))
    indices = struct.unpack(f"<{len(base64.b64decode(animation['indices'])) // 4}I", base64.b64decode(animation["indices"]))
    return list(positions), list(indices)


class Replay(unittest.TestCase):
    def loaded(self, name="sector"):
        job_, source, _ = fixture(name)
        report = review(source, {})
        report["sha256"] = "synthetic-" + name
        return job_, report

    def test_animation_format_and_closed_surface(self):
        job_, report = self.loaded()
        animation = call("rotary", {"job": job_, "moves": report["moves"]})
        self.assertEqual(list(animation), ["positions", "indices", "frames", "dx", "degrees", "volume", "initialVolume", "limitations"])
        positions, indices = decode(animation)
        self.assertEqual(len(positions) % 3, 0)
        self.assertTrue(directed_edges_match({"positions": positions, "indices": indices}))
        previous = 0
        count = len(positions) // 3
        for frame in animation["frames"]:
            self.assertGreater(frame["t"], previous)
            previous = frame["t"]
            ids = struct.unpack(f"<{len(base64.b64decode(frame['ids'])) // 4}I", base64.b64decode(frame["ids"]))
            yz = base64.b64decode(frame["yz"])
            self.assertEqual(len(yz), len(ids) * 8)
            self.assertEqual(list(ids), sorted(set(ids)))
            self.assertLess(max(ids), count)
        self.assertLessEqual(previous, len(report["moves"]))
        self.assertGreater(animation["volume"], 0)
        # Payload stays reasonable for a browser.
        self.assertLess(len(json.dumps(animation)), 40_000_000)

    @staticmethod
    def flutes(depth, below=False):
        """Two passes along X in more than a thousand short lines each: long programs take the radial replay.

        The first lies at 20 mm, which is the radius the blank is taken to have, so only the second removes wood.
        """
        lines = ["G21 G90 G17 G54", "G0 Z40", "G0 X10 Y0 A0", "S10000 M3"]
        for angle, z in ((0, 20), (180, depth)):
            lines += ["G0 Z40", f"G0 X10 A{angle}", f"G1 Z{z} F200"]
            lines += [f"G1 X{10 + i / 25:.2f} F800" for i in range(1, 1101)]
        return "\n".join(lines + (["G1 Z-1 F100"] if below else []) + ["G0 Z40", "M5", "M30", ""])

    def test_the_replay_of_an_archived_program(self):
        """Another program in its place is worked out again."""
        ask = lambda server: server.api("/api/stock", {"archive": 0, "progressive": True})
        root, base = archive(a=self.flutes(18))
        server = Server(root)
        first = ask(server)
        self.assertEqual(first["kernel"], "Millroom Rust radial preview")
        self.assertEqual(ask(server), first)
        self.assertTrue(math.isclose(first["initialVolume"] - first["removedVolume"], first["remainingVolume"]))
        self.assertGreater(first["removedVolume"], 0)
        other, _ = archive(a=self.flutes(15))
        for name in ("a.nc", "manifest.json"):
            (base / name).write_bytes((other / "private/masso-20261220" / name).read_bytes())
        self.assertGreater(ask(server)["removedVolume"], first["removedVolume"])

    def test_a_cut_below_the_axis_does_not_take_the_radial_replay(self):
        """That replay knows one radius for each angle, so it cannot show such a cut."""
        root, _ = archive(a=self.flutes(18, below=True))
        self.assertNotEqual(Server(root).api("/api/stock", {"archive": 0, "progressive": True})["kernel"], "Millroom Rust radial preview")


if __name__ == "__main__":
    unittest.main()
