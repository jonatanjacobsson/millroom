"""The four-axis test part: one groove, as wide as the cutter, that winds round a bar while it swings to both sides
of the centre. The cutter fits in it one way only, so X, Y, Z and A must move together all along it.

`python3 -m tests.four_axis` writes the two programs in examples/four-axis. Each cutting move carries its own time
(G93), so what F means when A turns does not matter.
"""

import math

from tests.core import ROOT

FOLDER = ROOT / "examples/four-axis"
RADIUS = 25.0  # the bar, along X; Y0 Z0 is its centre
LENGTH = 180.0
CUTTER = 6.0
START, END = 60.0, 140.0  # the groove along X; the chuck holds the bar at X0
TURN = 150.0  # degrees over the groove
SWING = 8.0  # to each side of the centre
DEPTH = 4.0
STEPDOWN = 1.0
SAFE = 58.0  # over the jaws of the chuck, which reach 55 mm from the centre on this bar, and under the top of Z at 59
SPEED = 600.0  # mm/min along the groove, at the surface of the bar
A_RATE = 900.0  # deg/min; the limit was 1000 when this was made, now 6000
STEPS = 64

JOB = {
    "brief": "Four-axis test groove", "material": "pine",
    "stock": [0, -RADIUS, -RADIUS, LENGTH, RADIUS, RADIUS], "fixtures": [],
    "tool": {"name": "CMT 191.060.11", "shape": "upcut", "tip": "flat", "diameter": CUTTER, "flute": 27, "shank": 6,
             "stickout": 40, "holder": 32, "flutes": 2, "rpm_limit": 24000, "center_cut": False},
}


def top(y):
    """The highest wood under the cutter at this Y."""
    return math.sqrt(RADIUS**2 - max(0.0, abs(y) - CUTTER / 2) ** 2)


def pose(t, limit=DEPTH):
    """The cutter at a share t of the groove, not deeper than limit. The depth starts and ends at nothing, so the
    cutter slopes in and out and never goes straight down into wood."""
    s = min(1.0, t / 0.5, (1 - t) / 0.5)
    y = SWING * math.sin(2 * math.pi * t)
    return START + (END - START) * t, y, top(y) - min(limit, DEPTH * s * s * (3 - 2 * s)), TURN * t


def minutes(p, q):
    """The time of one move: the speed at the surface of the bar, and never more than A_RATE."""
    turn = abs(q[3] - p[3])
    way = math.hypot(math.dist(p[:3], q[:3]), math.radians(turn) * RADIUS)
    return max(way / SPEED, turn / A_RATE)


def words(p):
    return "X{:.3f} Y{:.3f} Z{:.3f} A{:.3f}".format(*(v + 0.0 for v in p))


def groove():
    out = [
        "(FOUR AXIS TEST GROOVE - NOT CHECKED ON THE MACHINE)",
        "(ROUND BAR 50 MM - CHUCK AT X0 - Y0 AND Z0 AT THE CENTRE OF THE BAR)",
        "(RUN TIMING.NC FIRST - THIS NEEDS G93)",
        "G21 G90 G17 G40 G80 G94", "G54", "T1 M6 (6 MM UPCUT)", "S18000 M3", "G4 P6000",
        f"G0 Z{SAFE:.0f}",
    ]
    for k in range(1, math.ceil(DEPTH / STEPDOWN) + 1):
        path = [pose(i / STEPS, k * STEPDOWN) for i in range(STEPS + 1)]
        x, y, z, a = path[0]
        out += [f"(PASS {k})", f"G0 X{x:.3f} Y{y:.3f} A{a:.3f}", f"G0 Z{z + 2:.3f}", "G94", f"G1 Z{z:.3f} F200", "G93"]
        out += [f"G1 {words(q)} F{1 / minutes(p, q):.2f}" for p, q in zip(path, path[1:])]
        out += ["G94", f"G0 Z{SAFE:.0f}"]
    return "\n".join([*out, "M5", "G0 A75 (THE GROOVE UP)", "M30", ""])


TIMED = (60.0, 8.0, 10.0, 120.0)  # one move of every axis, in the air


def times():
    """Seconds of the timed moves: G93 at F4, and G94 at F300 under the readings of F that are told apart."""
    x, y, z, a = TIMED
    line = math.hypot(x, y, z)
    return {"G93": 60 / 4, "slowest axis": a / 300 * 60, "all axes": math.hypot(line, a) / 300 * 60, "XYZ only": line / 300 * 60}


def timing():
    x, y, z, a = TIMED
    out = f"""(FOUR AXIS TIMING - IN THE AIR - ROUTER UNPLUGGED - NO CUTTER - NO BAR)
(SET X0 Y0 Z0 A0 WITH 100 MM FREE IN X, 20 IN Y AND NOTHING UNDER THE ROUTER)
G21 G90 G17 G40 G80 G94
G54
G0 Z20
G0 X0 Y0 A0
(MOVE 1 - TIME IT - 15 SECONDS WHEN G93 WORKS)
M0
G93
G1 X{x:g} Y{y:g} Z{20 + z:g} A{a:g} F4
G94
(MOVE 2 - TIME IT - THIS SHOWS WHAT F MEANS WITHOUT G93)
M0
G1 X0 Y0 Z20 A0 F300
M30
"""
    return out


FAST = 1000  # deg/min, the limit of A when this was made
TURNS = 3
SMOOTH = (100, 500)  # the same 20 second way in this many moves
SMOOTH_S = 20


def wave(t):
    """In the air: X, Y and A never stop, and Y swings between 0 and 8."""
    return 60 * t, 4 * (1 - math.cos(4 * math.pi * t)), 240 * t


def a_axis():
    """Turns at full speed, many short moves, and the play in the drive. In the air."""
    out = [
        "(A AXIS TEST - IN THE AIR - ROUTER UNPLUGGED - NO CUTTER - NO BAR)",
        "(SET X0 Y0 Z0 A0 WITH 100 MM FREE IN X, 20 IN Y AND NOTHING UNDER THE ROUTER)",
        "G21 G90 G17 G40 G80 G94", "G54", "G0 Z20", "G0 X0 Y0 A0",
        f"(TEST 1 - {TURNS} TURNS AND BACK AT FULL SPEED - {2 * TURNS * 360 / FAST * 60:.0f} SECONDS)", "M0",
        f"G1 A{TURNS * 360} F{FAST}", f"G1 A0 F{FAST}",
    ]
    for k, n in enumerate(SMOOTH):
        way = [wave(i / n) for i in range(n + 1)]
        if k:
            way.reverse()
        out += [f"({'MARK UP AGAIN? THEN ' if not k else ''}TEST {k + 2} - {n} SHORT MOVES - {SMOOTH_S} SECONDS)", "M0", "G93"]
        out += [f"G1 X{x + 0:.3f} Y{y + 0:.3f} A{a:.3f} F{n * 60 / SMOOTH_S:g}" for x, y, a in way[1:]]
        out.append("G94")
    return "\n".join([
        *out, "(TEST 4 - PLAY - A GOES TO 30 FROM BELOW)", "M0", "G1 A30 F500",
        "(DRAW A LINE FROM THE CHUCK TO THE HOUSING)", "M0", "G1 A60 F500", "G1 A30 F500",
        "(THE LINES SHOULD MEET - NOW FROM ABOVE)", "M0", "G1 A0 F500", "M30", ""])


SPEEDS, ACCEL = (2000, 3000, 4000, 6000), 120  # degrees a minute; degrees/s2 as set in MASSO on 2026-12-22


def a_speed():
    """How fast A can turn before it loses steps: whole turns, then quick changes of direction, faster each time."""
    out = [
        "(A AXIS SPEED TEST - IN THE AIR - ROUTER UNPLUGGED - NO CUTTER - NO BAR - CHUCK KEY OUT)",
        f"(FIRST SET MAX FEED OF A TO {SPEEDS[-1]} ON F1 - ONLY A MOVES)",
        "(DRAW A LINE FROM THE CHUCK TO THE HOUSING AT A0)",
        "(STOP AT THE FIRST SPEED WHERE THE LINES DO NOT MEET OR THE MOTOR HOWLS OR STALLS)",
        "G21 G90 G17 G40 G80 G94", "G54", "G1 A0 F500",
    ]
    for f in SPEEDS:
        turns = max(3, f // 1000 + 1)
        far, near = turns * 360, 90
        seconds = 2 * (far / (f / 60) + f / 60 / ACCEL) + 20 * (near / (f / 60) + f / 60 / ACCEL)
        out += [f"(SPEED {f} - {turns} TURNS AND BACK, THEN 10 SWINGS - ABOUT {seconds:.0f} SECONDS)", "M0",
                f"G1 A{far} F{f}", "G1 A0"] + ["G1 A90", "G1 A0"] * 10
    return "\n".join([*out, "(LAST LOOK - DO THE LINES MEET?)", "M0", "M30", ""])


if __name__ == "__main__":
    FOLDER.mkdir(exist_ok=True)
    (FOLDER / "groove.nc").write_text(groove())
    (FOLDER / "timing.nc").write_text(timing())
    (FOLDER / "a-axis.nc").write_text(a_axis())
    (FOLDER / "a-speed.nc").write_text(a_speed())
    print(times())
