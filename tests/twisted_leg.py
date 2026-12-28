"""A twisted, tapered table leg, square in section: the kind of part that is worth cutting with all axes at once.

The cutter runs along the leg and the leg turns under it, so that one flat side stays level below the cutter all the
way. `python3 -m tests.twisted_leg` writes examples/four-axis/leg.nc. Each cutting move carries its own time (G93).
"""

import functools
import math

from tests.core import ROOT
from tests.four_axis import CUTTER, JOB as BASE, words

FILE = ROOT / "examples/four-axis/leg.nc"
RADIUS, LENGTH = 25.0, 500.0  # the bar; the chuck holds it at X0, Y0 Z0 is its centre
START, END = 50.0, 450.0  # the square part, with round ends
BLEND = 110.0  # from round to square at each end
TOP, FOOT = 17.0, 14.0  # half the width of the square, at the chuck and at the other end
TURN = 180.0
ROUGH_STEP, ROUGH_DEPTH, LEFT = 4.5, 3.0, 0.4  # beside, down and left for the last pass
FINE_STEP = 2.0
SPEED, A_RATE, SAFE = 1800.0, 900.0, 58.0  # over the jaws, 55 mm from the centre on this bar, and under the top of Z at 59
STEP = 4.0  # mm along the leg for each move

JOB = {**BASE, "brief": "Twisted table leg", "stock": [0, -RADIUS, -RADIUS, LENGTH, RADIUS, RADIUS]}


def smooth(s):
    s = min(1.0, max(0.0, s))
    return s * s * (3 - 2 * s)


def half(x):
    """From the centre to the flat side at x. At the round ends the sides lie outside the bar."""
    s = (x - START) / (END - START)
    side = TOP + (FOOT - TOP) * s
    return RADIUS - (RADIUS - side) * min(smooth((x - START) / BLEND), smooth((END - x) / BLEND))


def turn(x):
    return TURN * (x - START) / (END - START)


def width(x):
    """Half the width of the flat side at x: to the corner of the square, or to where the round bar cuts it off."""
    return min(half(x), math.sqrt(max(0.0, RADIUS**2 - half(x) ** 2)))


RIM = [(CUTTER / 2 * math.cos(math.pi * k / 12), CUTTER / 2 * math.sin(math.pi * k / 12)) for k in range(24)]


@functools.cache
def height(x, y):
    """The lowest the flat cutter can go at x, y without cutting into the leg: the side twists and slopes under it."""
    top = 0.0
    for dx, dy in [(0.0, 0.0), *RIM]:
        at = min(END, max(START, x + dx))
        w, a = width(at), math.radians(turn(at) - turn(x))
        v = min(w, max(-w, y + dy))
        top = max(top, half(at) * math.cos(a) - v * math.sin(a))
    return top


def lane(face, i, count, floor, left):
    """One run along the leg. The lanes fill the side, wide or narrow, so Y follows the taper."""
    n = round((END - START) / STEP)
    out = []
    for k in range(n + 1):
        x = START + (END - START) * k / n
        y = width(x) * (2 * i / (count - 1) - 1)
        out.append((x, y, max(floor, height(x, y) + left), turn(x) + 90 * face))
    return out


def way(p, q):
    return math.hypot(math.dist(p[:3], q[:3]), math.radians(q[3] - p[3]) * max(p[2], q[2]))


def minutes(p, q):
    return max(way(p, q) / SPEED, abs(q[3] - p[3]) / A_RATE)


def runs():
    """[(name, [runs to and fro])] in cutting order."""
    wide = math.ceil(2 * TOP / ROUGH_STEP) + 1
    levels = math.ceil((RADIUS - FOOT - LEFT) / ROUGH_DEPTH)
    out = []
    for face in range(4):
        rough = []
        for level in range(1, levels + 1):
            floor = RADIUS - ROUGH_DEPTH * level
            for i in range(wide):
                path = lane(face, i, wide, floor, LEFT)
                if any(math.hypot(max(0, abs(y) - CUTTER / 2), z) < RADIUS for _, y, z, _ in path):
                    rough.append(path)
        out.append((f"SIDE {face + 1} ROUGH", rough))
    fine = math.ceil(2 * TOP / FINE_STEP) + 1
    out += [(f"SIDE {face + 1} FINE", [lane(face, i, fine, 0, 0) for i in range(fine)]) for face in range(4)]
    return [(name, [p if i % 2 == 0 else p[::-1] for i, p in enumerate(paths)]) for name, paths in out]


def program():
    out = [
        "(TWISTED TABLE LEG - NOT CHECKED ON THE MACHINE)",
        "(ROUND BAR 50 X 500 MM - CHUCK AT X0 - Y0 AND Z0 AT THE CENTRE OF THE BAR)",
        "(RUN TIMING.NC FIRST - THIS NEEDS G93)",
        "G21 G90 G17 G40 G80 G94", "G54", "T1 M6 (6 MM UPCUT)", "S18000 M3", "G4 P6000", f"G0 Z{SAFE:.0f}",
    ]
    for name, paths in runs():
        out.append(f"({name})")
        for path in paths:
            x, y, z, a = path[0]
            out += [f"G0 X{x:.3f} Y{y:.3f} A{a:.3f}", f"G0 Z{z + 2:.3f}", f"G1 Z{z:.3f} F300", "G93"]
            out += [f"G1 {words(q)} F{1 / minutes(p, q):.2f}" for p, q in zip(path, path[1:])]
            out += ["G94", f"G0 Z{RADIUS + 5:.0f}"]
        out.append(f"G0 Z{SAFE:.0f}")
    return "\n".join([*out, "M5", "M30", ""])


def cutting_minutes():
    return sum(minutes(p, q) for _, paths in runs() for path in paths for p, q in zip(path, path[1:]))


if __name__ == "__main__":
    FILE.write_text(program())
    print(len(program().splitlines()), "lines", round(cutting_minutes()), "min", {n: len(p) for n, p in runs()})
