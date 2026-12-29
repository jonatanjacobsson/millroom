#!/usr/bin/env python3
"""The Onefinity sign of the release clips and of "Try an example" in the app: three jobs on one board, one for each cutter,
in demo/jobs/sign-1.json to sign-3.json. demo/jobs/logo.json is the first draft of job 1, with its fast moves too low.

    python3 demo/release/sign.py

The shapes are the outlines of the Onefinity logo, which belongs to Onefinity: see onefinity-logo.txt. Sizes and speeds are examples.
"""
import json
from pathlib import Path

JOBS = Path(__file__).resolve().parents[1] / "jobs"
S, X0, Y0 = 0.2014, 59, 258.27  # mm for each pixel of the picture, and where pixel 148, 0 of it lies on the board


def shapes():
    """The outlines in onefinity-logo.txt: name of the part, then one list of rings for each letter."""
    parts, now = {}, None
    for line in (Path(__file__).parent / "onefinity-logo.txt").read_text().splitlines():
        if line.startswith("["):
            now = parts.setdefault(line.strip("[]"), [])
        elif now is not None:
            n = [int(v) for v in line.split()]
            ring = list(zip(n[::2], n[1::2]))
            inside = now and min(y for _, y in now[-1][0]) < min(y for _, y in ring) and max(x for x, _ in ring) < max(x for x, _ in now[-1][0])
            now[-1].append(ring) if inside else now.append([ring])
    return parts


def outline(letters):
    """Its lower left corner and size on the board, and an SVG path."""
    rings = [r for letter in letters for r in letter]
    xs, ys = [x for r in rings for x, _ in r], [y for r in rings for _, y in r]
    path = " ".join("M" + " L".join(f"{x * S:.2f} {y * S:.2f}" for x, y in r) + " Z" for r in rings)
    return {"svg": path, "x": round((min(xs) - 148) * S + X0, 3), "y": round(Y0 - max(ys) * S, 3), "width": round((max(xs) - min(xs)) * S, 3)}


HIGH = 21  # rapid height of the whole sign, over the clamps
BOARD = [0, 0, -18, 720, 305, 0]
CLAMPS = [[x, y, 0, x + 40, y + 26, 16] for x in (195, 485) for y in (0, 279)]
SIGN = {"x": 40, "y": 40, "width": 640, "height": 225, "radius": 14}
TOOLS = {
    1: {"name": "V cutter 90 degrees 25.4 mm", "shape": "vee", "diameter": 25.4, "flute": 16, "shank": 6.35, "included_angle_deg": 90, "stickout": 32, "center_cut": True},
    2: {"name": "Engraving cutter 60 degrees", "shape": "engraving", "diameter": 6, "flute": 5.2, "shank": 6, "included_angle_deg": 60, "tip_diameter": 0.2, "stickout": 28, "center_cut": True},
    3: {"name": "Downcut 6 mm", "shape": "downcut", "diameter": 6, "flute": 22, "shank": 6, "stickout": 40, "center_cut": True},
}
for t in TOOLS.values():
    t.update(holder=25, rpm_limit=24000)
NAMES = {1: "logo", 2: "text", 3: "outline"}


def operations(clearance):
    logo = shapes()
    vee = {"clearance": clearance, "rpm": 14000, "feed": 1800, "plunge": 400, "stepdown": 4}
    fine = {"clearance": clearance, "rpm": 18000, "feed": 1500, "plunge": 400, "stepdown": 1.5}
    six = {"clearance": clearance, "rpm": 16000, "feed": 2000, "plunge": 400, "stepdown": 3}
    return {
        1: [{**vee, "kind": "vcarve", "name": f"band {i + 1}", "depth": 4, "stepover": 0.8, **outline([p])} for i, p in enumerate(logo["band"])]
           + [{**vee, "kind": "vcarve", "name": f"letter {n}", "depth": 4, "stepover": 0.8, **outline([g])} for n, g in zip("ONEFINITY", logo["name"])]
           + [{**vee, "kind": "drill", "name": f"mark for screw {i + 1}", "x": x, "y": y, "depth": 3} for i, (x, y) in enumerate(((705, 290), (15, 290), (15, 15), (705, 15)))],
        2: [{**fine, "kind": "vcarve", "name": "text", "depth": 3, **outline(logo["line"])}],
        3: [{**six, "kind": "contour", "name": "cut out", "depth": 18.3, "tab_width": 8, "tab_height": 2.5, **SIGN}],
    }


def job(number, ops):
    return {"brief": "Onefinity sign", "origin": "Front left corner, top of the board", "material": "Pine", "stock": BOARD, "fixtures": CLAMPS, "tool": TOOLS[number],
            "breakthrough_allowance_mm": 0.3, "operations": ops}


def main():
    def write(name, j):
        (JOBS / f"{name}.json").write_text(json.dumps(j, indent=1) + "\n")

    write("logo", job(1, operations(5)[1]))
    for step, ops in operations(HIGH).items():
        write(f"sign-{step}", {**job(step, ops), "series": {"number": 91, "step": step, "name": NAMES[step]}})


if __name__ == "__main__":
    main()
