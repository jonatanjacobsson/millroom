"""Measured error and time of the clearance check against the closed-form cup floor.

    MILLROOM_CORE=... python3 research/clearance/measure_error.py [out.json]

A rapid ends at a set height above the spherical floor. The true gap is the distance from the flat
tip disc to the sphere: R - |P - C|, with the disc edge on the outer side. Reported per grid cell:
the lower bound the check gives, its centre estimate, and both errors against that truth.
"""
import json
import math
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from tests import clearance_check as cc  # noqa: E402

TIP = 0.17


ANGLE = math.radians(17.5)


def truth(x, z, flute=9.0):
    """Smallest distance from the tool surface (tip disc and cone flank, y = 0 plane swept round the
    axis) to the cup: the spherical floor, the wall (r 40, Z -10..0) and the rim edge. Brute force
    over the tool surface, so the cone against the wall counts as well as the tip against the floor."""
    radius, zc = cc.cup_sphere()
    wall = cc.CUP["inner_radius"]
    best = 1e9
    for i in range(0, 721):
        ph = 2 * math.pi * i / 720
        for j in range(0, 181):
            h = flute * j / 180
            for rho in ([0.17] if h > 0 else [0.17 * k / 4 for k in range(5)]):
                rr = rho if h == 0 else TIP + h * math.tan(ANGLE)
                px, py, pz = x + rr * math.cos(ph), rr * math.sin(ph), z + h
                r = math.hypot(px, py)
                if r >= wall:
                    return 0.0
                d_floor = radius - math.hypot(r, pz - zc)
                d_wall = math.hypot(wall - r, max(-cc.CUP["wall_depth"] - pz, pz, 0.0))
                best = min(best, d_floor, d_wall)
    return best


def main():
    rows = []
    for cell in (1.0, 0.5, 0.25, 0.125):
        worst_lb, worst_est, over = 0.0, 0.0, 0.0
        t_build = t_total = 0.0
        n = 0
        for x in (0.0, 10.0, 25.0, 35.0):  # 35: the cone is nearest to the wall
            for h in (1.5, 3.0):
                z = cc.cup_floor_z(x) + h
                req = cc.cup_request("good", cell=cell)
                req["nc"] = f"G21 G90 G54\nT1 M6\nG0 X{x} Y0 Z40\nG0 Z{z:.4f}\n"
                req["start"] = {"x": x, "y": 0.0, "z": 40.0, "a": 0.0}
                req["protected"] = []
                req["max_cells"] = 120_000_000
                req["margin_mm"] = 0.0
                req["rapid_models"] = ["straight"]
                t0 = time.time()
                res = cc.check(req)
                dt = time.time() - t0
                c = res["closest"]["T1"]
                tr = truth(x, z)
                worst_lb = max(worst_lb, tr - c["gap_lower_bound_mm"])
                worst_est = max(worst_est, abs(tr - c["gap_estimate_mm"]))
                over = max(over, c["gap_lower_bound_mm"] - tr)  # must stay <= 0
                t_build += res["timing_ms"]["build"]
                t_total += res["timing_ms"]["total"]
                n += 1
        rows.append({"cell_mm": res["grid"]["cell_mm"], "cells": res["grid"]["cells"],
                     "stated_error_mm": res["error_mm"]["total"],
                     "max_truth_minus_lower_bound_mm": round(worst_lb, 4),
                     "max_abs_truth_minus_estimate_mm": round(worst_est, 4),
                     "lower_bound_above_truth_mm": round(max(over, 0.0), 6),
                     "build_ms": round(t_build / n), "call_ms": round(t_total / n),
                     "python_wall_ms": round(1000 * dt)})
        print(rows[-1], flush=True)
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(json.dumps(rows, indent=1))


if __name__ == "__main__":
    main()
