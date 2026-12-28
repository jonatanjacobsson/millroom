"""Fault planter, clean programs and an independent brute-force reference for `millroom-core validate`.

Written from research/validate/CONTRACT.md alone. Nothing here reads the validate crate. All geometry
is stated in WORLD below (work coordinates, mm, Z 0 is the stock top, the table is the stock bottom).
Nothing here authorizes machining.

Pieces
    World / TOOLS         the setup every program is checked against
    Prog                  a program as a list of lines with line numbers; faults edit it and keep the truth
    clean_*()             clean programs (must give no finding)
    plant(...)            one single fault of a named kind at start / middle / last of the eligible places
    Reference             dense sampling of exact shapes against a voxel stock (planar and rotary)
    to_request(...)       the single place that turns a program and world into the validate request
    score(...)            found / missed / wrong line per kind

Assumptions are listed in ASSUMPTIONS and in the docstrings of the faults that rely on them.
"""

from __future__ import annotations

import json
import math
import random
import re
from dataclasses import dataclass, field
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]

ASSUMPTIONS = [
    "Work coordinates equal machine coordinates minus a stated G54 of 0; travel limits are given in work coordinates.",
    "The table is the plane z = stock bottom; breakthrough_allowance_mm is how far below it a feed may go inside the stock footprint.",
    "The Z plate is a slab (visual.plate.thickness) whose bottom is plate_height_mm above the table, 101 x 57 mm, centred on the "
    "cutter in X, from cutter Y + 73.75 to cutter Y + 130.75 (behind the cutter). The geometry file does not give the sign; "
    "the first reading (in front, -Y) was refuted by the core and is not used.",
    "Contact exactly at a surface (zero distance) is not a collision; margin_mm is set to 0 for those programs.",
    "A rapid that is straight up (X and Y unchanged, Z rising) is a retract and is allowed even inside the cut.",
    "Fixtures are axis-aligned boxes; floating bars are legal fixtures for the test (a bar stands for a wall at that height).",
]

TABLE_Z = -15.0
ALLOWANCE = 0.5
PLATE_HEIGHT = 64.0  # bottom of the plate above the table (web/setup-geometry.json plate.height)
PLATE = {"x": 101.0, "front": 73.75, "depth": 57.0}
GEO = json.loads((ROOT / "web/setup-geometry.json").read_text())
NUT_R, NUT_LEN = GEO["nut"]["diameter"] / 2, GEO["visual"]["nut_height"]
BODY_R = GEO["body"]["diameter"] / 2
BODY_FROM, BODY_TO = GEO["body"]["start_above_nut"], GEO["clamp"]["start_above_nut"]  # above the nut underside
PLATE_THICK = GEO["visual"]["plate"]["thickness"]
assert (PLATE["x"], PLATE["front"], PLATE["depth"], PLATE_HEIGHT) == (GEO["plate"]["width_x"], GEO["plate"]["front_from_cutter_centre"], GEO["plate"]["depth_y"], GEO["plate"]["height"])


# ---------------------------------------------------------------------------------------------- world
def tool(number, tip, diameter, flute, shank=None, stickout=30.0, **kw):
    """A tool as the job states it. Collet nut, router body, clamp and plate come from the geometry file."""
    t = dict(number=number, sku=f"IND{number}", tip=tip, diameter=diameter, tip_radius=None, corner_radius=None,
             angle_deg=None, flute=flute, shank=shank or diameter, length=60.0, stickout=stickout, center_cut=True)
    t.update(kw)
    return t


TOOLS = {
    1: tool(1, "flat", 6.0, 12.0),
    2: tool(2, "ball", 4.0, 10.0, stickout=28.0),
    3: tool(3, "flat", 3.0, 8.0, stickout=26.0),
    4: tool(4, "flat", 6.0, 6.0, shank=8.0),  # short flute and a shank wider than the cutter
}

STOCK = {"kind": "box", "min": [0.0, 0.0, TABLE_Z], "max": [60.0, 40.0, 0.0]}


def box(name, lo, hi):
    return {"name": name, "kind": "box", "min": list(lo), "max": list(hi)}


FIXTURES = [
    box("clamp-left", [-20, 5, TABLE_Z], [-6, 35, 8]),
    box("clamp-right", [66, 5, TABLE_Z], [80, 35, 8]),
    # Floating bars stand for walls at one height. At tip z 10 and stickout 30 the nut is z 40..54, the body z 67..118.
    box("wall-nut", [100, -50, 41], [160, 90, 44]),
    box("wall-body", [-160, -50, 82], [-100, 90, 96]),
    # Taller than the plate bottom (z 49). The plate is 73.75 .. 130.75 mm behind (+Y of) the cutter, so this clamp is
    # only reached when the cutter is at Y > 49.25.
    box("tall-clamp-back", [-50, 180, TABLE_Z], [200, 260, 70]),
]

LIMITS = {"feed": {"x": 5000.0, "y": 5000.0, "z": 2000.0, "a": 3000.0},
          "travel": {"x": [-200.0, 300.0], "y": [-150.0, 150.0], "z": [-40.0, 60.0], "a": [-720.0, 720.0]}}
SAFE_Z = 10.0


@dataclass
class World:
    stock: dict = field(default_factory=lambda: dict(STOCK))
    fixtures: list = field(default_factory=lambda: list(FIXTURES))
    tools: dict = field(default_factory=lambda: dict(TOOLS))
    limits: dict = field(default_factory=lambda: dict(LIMITS))
    allowance: float = ALLOWANCE
    plate_height: float = PLATE_HEIGHT
    margin: float = 0.0
    rotary: bool = False


# ---------------------------------------------------------------------------------------------- program
@dataclass
class Prog:
    lines: list
    tags: dict = field(default_factory=dict)  # tag -> [line numbers] (1-based) of eligible places
    truth: list = field(default_factory=list)  # [{"kind", "line"}] planted
    world: World = field(default_factory=World)
    name: str = ""

    def text(self):
        return "\n".join(self.lines) + "\n"

    def n(self):
        return len(self.lines)

    def copy(self):
        return Prog(list(self.lines), {k: list(v) for k, v in self.tags.items()}, list(self.truth), self.world, self.name)


class Builder:
    """Emit G-code and remember the line of each tagged place."""

    def __init__(self, tool_number=1):
        self.lines, self.tags = [], {}
        self.tool = tool_number
        self.cur = {}

    def add(self, text, *tags):
        self.lines.append(text)
        for t in tags:
            self.tags.setdefault(t, []).append(len(self.lines))
        return len(self.lines)

    def header(self, tool_number=1, rpm=12000):
        self.add("(independent test program)")
        self.add("G21 G90 G17 G54")
        self.add(f"T{tool_number} M6", "toolchange")
        self.add(f"S{rpm} M3", "spindle")
        self.tool = tool_number

    def footer(self):
        self.add(f"G0 Z{SAFE_Z:g}")
        self.add("M5")
        self.add("M30")

    @staticmethod
    def f(v):
        s = f"{v:.4f}".rstrip("0").rstrip(".")
        return "0" if s in ("-0", "") else s

    def move(self, g, x=None, y=None, z=None, a=None, feed=None, *tags):
        parts = [f"G{g}"]
        for ax, v in zip("XYZA", (x, y, z, a)):
            if v is not None:
                parts.append(f"{ax}{self.f(v)}")
        if feed is not None:
            parts.append(f"F{self.f(feed)}")
        return self.add(" ".join(parts), *tags)


def pocket_passes(b, x0, y0, x1, y1, depths, tool_r, feed=900, plunge=300, safe=SAFE_Z, tag=""):
    """Rectangular pocket cleared by concentric passes with a straight-up retract at the end."""
    cx, cy = (x0 + x1) / 2, (y0 + y1) / 2
    ring = [(x0 + tool_r, y0 + tool_r, x1 - tool_r, y1 - tool_r)]
    while True:
        a, c, d, e = ring[-1]
        if d - a < 2 * tool_r * 0.9 or e - c < 2 * tool_r * 0.9:
            break
        ring.append((a + tool_r * 1.2, c + tool_r * 1.2, d - tool_r * 1.2, e - tool_r * 1.2))
    b.move(0, x0 + tool_r, y0 + tool_r, None, None, None, "rapid_xy", tag + "approach")
    b.move(0, None, None, 2, None, None, "rapid_z")
    for z in depths:
        b.move(1, x0 + tool_r, y0 + tool_r, None, None, plunge, "plunge", tag + "plunge")
        b.move(1, None, None, z, None, plunge, "plunge_z", tag + "plunge_z")
        for (a, c, d, e) in ring:
            b.move(1, a, c, None, None, feed, "cut")
            b.move(1, d, c, None, None, None, "cut", "cut_x")
            b.move(1, d, e, None, None, None, "cut")
            b.move(1, a, e, None, None, None, "cut")
            b.move(1, a, c, None, None, None, "cut")
        b.move(1, x0 + tool_r, y0 + tool_r, None, None, feed, "cut")
    b.move(0, None, None, safe, None, None, "retract", tag + "retract")


def clean_pockets(world=None, tool_number=1, name="planar25d", seed=0):
    """Two pockets (about 8..24 and 36..52, Y 8..24), three step-downs, straight retracts between.
    `seed` moves and resizes them within limits that keep them apart and clear of the clamps."""
    w = world or World()
    rnd = random.Random(seed)
    b = Builder()
    b.header(tool_number)
    r = w.tools[tool_number]["diameter"] / 2
    b.move(0, None, None, SAFE_Z)
    dx, dy, size = (rnd.uniform(-2, 2), rnd.uniform(0, 6), rnd.uniform(0, 4)) if seed else (0.0, 0.0, 0.0)
    depth = (-2, -4, -6) if seed % 2 == 0 else (-3, -6, -9)
    pocket_passes(b, 8 + dx, 8 + dy, 24 + dx + size, 24 + dy, depth, r, tag="A_")
    pocket_passes(b, 36 + dx, 8 + dy, 52 + dx, 24 + dy + size, depth, r, tag="B_")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_helical(world=None, name="helical"):
    """Helical entry (descending arcs approximated by short G1 moves), then a slot, then a through hole to the allowance."""
    w = world or World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    b.move(0, 20, 20, None, None, None, "rapid_xy", "approach")
    b.move(0, None, None, 2, None, None, "rapid_z")
    # Helix radius 4 around (20, 20): tool radius 3, so the hole is 14 mm wide. Down 1 mm per turn to -5.
    n = 36
    for turn in range(5):
        for i in range(n + 1):
            ang = 2 * math.pi * i / n
            z = -turn - i / n
            b.move(1, 20 + 4 * math.cos(ang), 20 + 4 * math.sin(ang), z, None, 300 if (turn == 0 and i == 0) else None,
                   "helix")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    # Through hole at (45, 20): straight plunge to the stated allowance (0.5 below the table) then straight out.
    b.move(0, 45, 20, None, None, None, "rapid_xy", "approach")
    b.move(0, None, None, 2, None, None, "rapid_z")
    b.move(1, None, None, TABLE_Z - ALLOWANCE + 0.1, None, 200, "through")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_raster(rows=14, per_row=22, world=None, name="carved", tool_number=2):
    """Carved dome with a ball cutter: rows at 0.8 mm, points 1 mm. Feed moves inside the stock, rapids only above it."""
    w = world or World()
    b = Builder()
    b.header(tool_number)
    r = w.tools[tool_number]["diameter"] / 2
    b.move(0, None, None, SAFE_Z)
    x0, y0 = 14.0, 10.0
    for j in range(rows):
        y = y0 + 0.8 * j
        xs = [x0 + i for i in range(per_row)]
        if j % 2:
            xs = xs[::-1]
        z = lambda x: -6.0 * max(0.0, 1.0 - ((x - 25.0) ** 2 + (y - 16.0) ** 2) / 150.0) - 0.4
        b.move(0, xs[0], y, None, None, None, "rapid_xy", "approach")
        b.move(1, None, None, z(xs[0]), None, 300, "plunge", "plunge_z")
        for x in xs[1:]:
            b.move(1, x, y, z(x), None, 700, "cut")
        b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_multitool(world=None, name="multitool"):
    """Three tools in turn: a flat pocket, a ball groove and a small flat slot, each with its own change."""
    w = world or World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    pocket_passes(b, 6, 6, 20, 20, (-3, -6), 3.0, tag="A_")
    b.add("T2 M6", "toolchange")
    b.add("S10000 M3", "spindle")
    b.move(0, 30, 12, None, None, None, "rapid_xy", "approach")
    b.move(1, None, None, -3, None, 300, "plunge", "plunge_z")
    b.move(1, 50, 12, -3, None, 600, "cut")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.add("T3 M6", "toolchange")
    b.add("S16000 M3", "spindle")
    b.move(0, 30, 30, None, None, None, "rapid_xy", "approach")
    b.move(1, None, None, -4, None, 250, "plunge", "plunge_z")
    b.move(1, 50, 30, -4, None, 500, "cut")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_huge(moves=200000, world=None, name="huge"):
    """About `moves` short feed moves: a raster over the top 0.3 mm of the stock, rapids only above it."""
    w = world or World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    per_row = 400
    rows = max(1, moves // per_row)
    for j in range(rows):
        y = 5 + (j % 300) * 0.1
        z = -0.3 - 0.3 * (j // 300)
        xs = np.linspace(5, 55, per_row)
        if j % 2:
            xs = xs[::-1]
        b.move(0, xs[0], y, None, None, None, "rapid_xy", "approach")
        b.move(1, None, None, z, None, 300, "plunge", "plunge_z")
        for x in xs[1:]:
            b.move(1, float(x), y, z, None, 1200, "cut")
        b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


# ---------------------------------------------------------------------------------------------- faults
KINDS = ["rapid_stock", "rapid_clamp", "missing_retract", "too_deep_table", "shank_in_material", "nut_wall",
         "body_wall", "plate_clamp", "wrong_tool", "no_spindle", "feed_limit", "z_travel"]

# Where each kind is planted: the tag of the eligible places (sorted by line) and the editing function.


def _replace(p, idx, new, kind, line=None):
    p.lines[idx - 1] = new
    p.truth.append({"kind": kind, "line": line or idx})


def _insert_after(p, idx, news, kind, hit=0):
    """Insert lines after line idx; the fault is on news[hit]. Later tag numbers shift."""
    p.lines[idx:idx] = news
    for k, v in p.tags.items():
        p.tags[k] = [x + len(news) if x > idx else x for x in v]
    p.truth = [{**t, "line": t["line"] + len(news) if t["line"] > idx else t["line"]} for t in p.truth]
    p.truth.append({"kind": kind, "line": idx + 1 + hit})


def _pick(places, where):
    if not places:
        raise LookupError("no eligible place")
    if where == "first":
        return places[0]
    if where == "last":
        return places[-1]
    return places[len(places) // 2]


def _first_feed_after(p, line):
    """First feed (G1) line number strictly after `line`."""
    for i in range(line, len(p.lines)):
        if p.lines[i].startswith("G1"):
            return i + 1
    raise LookupError


def _first_cut_after(p, line):
    """First feed after `line` that ends below the stock top (Z 0): a feed in the air is not a cut."""
    z = None
    for i, text in enumerate(p.lines):
        m = re.search(r"Z(-?[\d.]+)", text)
        z = float(m.group(1)) if m else z
        if i >= line and text.startswith("G1") and z is not None and z < 0:
            return i + 1
    raise LookupError


def plant(prog, kind, where, rnd=None):
    """Return a copy with one fault of `kind`. where: first | middle | last. Raises LookupError if the base has no place.

    The truth line is the line a person would point at: the line whose own move or word is wrong, or for
    missing_retract and no_spindle the first line that then goes wrong."""
    p = prog.copy()
    t = p.tags
    if kind == "rapid_stock":
        # The feed plunge into uncut stock becomes a rapid.
        line = _pick([x for x in t.get("plunge_z", []) if p.lines[x - 1].startswith("G1 Z")], where)
        z = float(re.search(r"Z(-?[\d.]+)", p.lines[line - 1]).group(1))
        _replace(p, line, f"G0 Z{z:g}", kind)
    elif kind == "rapid_clamp":
        # A rapid into the left clamp (x -20..-6, y 5..35, top z 8) at Z 5: the flute (z 5..17) is inside it.
        line = _pick(t["retract"], where)
        _insert_after(p, line, ["G0 X-14 Z5"], kind)
    elif kind == "missing_retract":
        # The retract only goes to Z -1: the next approach rapid then sweeps the flute through uncut stock.
        if p.name in ("carved", "huge"):
            raise LookupError("the raster stepover is below the cutter radius: nothing uncut is crossed")
        cands = t["retract"][:-1] if len(t["retract"]) > 1 else t["retract"]
        line = _pick(cands, where)
        nxt = min((x for x in t["approach"] if x > line), default=None)
        if nxt is None:
            raise LookupError("no approach after the retract")
        _replace(p, line, "G0 Z-1", kind, line=nxt)
    elif kind == "too_deep_table":
        line = _pick(t["plunge_z"], where)
        _replace(p, line, f"G1 Z{TABLE_Z - ALLOWANCE - 1.5:g} F300", kind)
    elif kind == "shank_in_material":
        line = _pick(t["plunge_z"], where)
        for i, ln in enumerate(p.lines):
            if re.match(r"T\d+ M6", ln):
                p.lines[i] = "T4 M6"
        _replace(p, line, "G1 Z-8 F300", kind)
    elif kind == "nut_wall":
        line = _pick(t["retract"], where)
        _insert_after(p, line, ["G0 X92"], kind)
    elif kind == "body_wall":
        line = _pick(t["retract"], where)
        _insert_after(p, line, ["G0 X-70"], kind)
    elif kind == "plate_clamp":
        line = _pick(t["retract"], where)
        _insert_after(p, line, ["G0 Y60"], kind)
    elif kind == "wrong_tool":
        line = _pick(t["toolchange"], where)
        _replace(p, line, "T7 M6", kind)
    elif kind == "no_spindle":
        if where == "first":
            line = t["spindle"][0]
            _replace(p, line, "(spindle start removed)", kind, line=_first_cut_after(p, line))
        else:
            def _off(x):
                nxt = _first_feed_after(p, x) if any(l.startswith("G1") for l in p.lines[x:]) else None
                return nxt is not None and not any("M3" in l for l in p.lines[x:nxt])

            cands = [x for x in t["retract"] if _off(x)]
            line = _pick(cands, where)
            _insert_after(p, line, ["M5"], kind)
            p.truth[-1]["line"] = _first_cut_after(p, line + 1)
    elif kind == "feed_limit":
        line = _pick(t["cut_x"] if "cut_x" in t else t["cut"], where)
        _replace(p, line, re.sub(r" F[\d.]+", "", p.lines[line - 1]) + " F9000", kind)
    elif kind == "z_travel":
        line = _pick(t["retract"], where)
        _replace(p, line, "G0 Z80", kind)
    else:
        raise ValueError(kind)
    return p


# ---------------------------------------------------------------------------------------------- program trace
WORD = re.compile(r"([A-Z])\s*(-?\d+\.?\d*|-?\.\d+)")


def trace(text, world=None):
    """Own parser for the generated programs (absolute, G0/G1, X Y Z A F S T M). Returns moves and process events.

    A move is {line, rapid, a:(x,y,z,a) start, b: end, tool, spindle, feed}. Events: tool number without
    definition, A beyond one turn."""
    w = world or World()
    pos = [0.0, 0.0, SAFE_Z, 0.0]
    tool_no, spindle, feed, mode = 1, False, 0.0, 0
    moves, events = [], []
    for n, raw in enumerate(text.splitlines(), 1):
        code = re.sub(r"\(.*?\)|;.*$", "", raw)
        words = [(m.group(1), float(m.group(2))) for m in WORD.finditer(code)]
        d = dict(words)
        for k, v in words:
            if k == "G" and v in (0, 1):
                mode = int(v)
            if k == "T":
                tool_no = int(v)
            if k == "M" and v == 3:
                spindle = True
            if k == "M" and v == 5:
                spindle = False
            if k == "F":
                feed = v
        if tool_no not in w.tools:
            events.append({"line": n, "kind": "tool_undefined"})
        if any(k in d for k in "XYZA"):
            new = [d.get("X", pos[0]), d.get("Y", pos[1]), d.get("Z", pos[2]), d.get("A", pos[3])]
            moves.append({"line": n, "rapid": mode == 0, "a": tuple(pos), "b": tuple(new), "tool": tool_no,
                          "spindle": spindle, "feed": feed})
            pos = list(new)
    return moves, events


# ---------------------------------------------------------------------------------------------- reference
def _box_dist2d(px, py, lo, hi):
    dx = np.maximum(np.maximum(lo[0] - px, px - hi[0]), 0.0)
    dy = np.maximum(np.maximum(lo[1] - py, py - hi[1]), 0.0)
    return np.hypot(dx, dy)


class Reference:
    """Dense sampling of exact vertical-axis cutters (flat and ball flutes, cylinder shank, nut and body) against
    a voxel stock (box stock) and the fixtures. Planar (3 axis) only here; rotary is `RotaryReference`.

    Events are (line, kind) with kinds: rapid_stock, flute_fixture, shank_stock, shank_fixture, nut_fixture,
    body_fixture, plate_fixture, table, tool_undefined, no_spindle, feed_limit, travel."""

    def __init__(self, world, cell=0.5, step=0.4):
        self.w, self.cell, self.step = world, cell, step
        lo, hi = np.array(world.stock["min"], float), np.array(world.stock["max"], float)
        self.lo, self.hi = lo, hi
        self.n = np.ceil((hi - lo) / cell).astype(int)
        gx = lo[0] + (np.arange(self.n[0]) + 0.5) * cell
        gy = lo[1] + (np.arange(self.n[1]) + 0.5) * cell
        gz = lo[2] + (np.arange(self.n[2]) + 0.5) * cell
        self.gx, self.gy, self.gz = gx, gy, gz
        self.vox = np.ones(self.n, bool)

    def flute_mask(self, t, p, i0, i1, j0, j1):
        R, fl = t["diameter"] / 2, t["flute"]
        X, Y = np.meshgrid(self.gx[i0:i1], self.gy[j0:j1], indexing="ij")
        r = np.hypot(X - p[0], Y - p[1])
        inside = r < R
        if t["tip"] == "ball":
            h = R - np.sqrt(np.maximum(R * R - np.minimum(r, R) ** 2, 0))
        else:
            h = np.zeros_like(r)
        Z = self.gz[None, None, :]
        return inside[:, :, None] & (Z > p[2] + h[:, :, None]) & (Z < p[2] + fl)

    def window(self, p, R):
        i0 = max(int((p[0] - R - self.lo[0]) / self.cell) - 1, 0)
        i1 = min(int((p[0] + R - self.lo[0]) / self.cell) + 2, self.n[0])
        j0 = max(int((p[1] - R - self.lo[1]) / self.cell) - 1, 0)
        j1 = min(int((p[1] + R - self.lo[1]) / self.cell) + 2, self.n[1])
        return i0, i1, j0, j1

    def cyl_box(self, p, r, z0, z1, f, margin=0.0):
        lo, hi = f["min"], f["max"]
        if z1 <= lo[2] - margin or z0 >= hi[2] + margin:
            return False
        return float(_box_dist2d(p[0], p[1], lo, hi)) < r + margin - 1e-9

    def run(self, text):
        w = self.w
        moves, events = trace(text, w)
        out = [(e["line"], e["kind"]) for e in events]
        seen = set()

        def add(line, kind):
            if (line, kind) not in seen:
                seen.add((line, kind))
                out.append((line, kind))

        for m in moves:
            t = w.tools.get(m["tool"])
            if t is None:
                continue
            a, b = np.array(m["a"][:3]), np.array(m["b"][:3])
            d = b - a
            length = float(np.linalg.norm(d))
            n = max(1, int(math.ceil(length / self.step)))
            straight_up = m["rapid"] and abs(d[0]) < 1e-9 and abs(d[1]) < 1e-9 and d[2] > 0
            if not m["rapid"] and not m["spindle"]:
                add(m["line"], "no_spindle")
            lim = w.limits["feed"]
            if not m["rapid"]:
                dd = np.abs(d)
                fx = m["feed"] * dd / length if length > 0 else dd
                for ax, k in zip(range(3), "xyz"):
                    if fx[ax] > lim[k] + 1e-6:
                        add(m["line"], "feed_limit")
            tr = w.limits["travel"]
            for ax, k in zip(range(3), "xyz"):
                for v in (a[ax], b[ax]):
                    if v < tr[k][0] - 1e-9 or v > tr[k][1] + 1e-9:
                        add(m["line"], "travel")
            R = t["diameter"] / 2
            stick, fl = t["stickout"], t["flute"]
            nut_r, nut_len = NUT_R, NUT_LEN
            for i in range(n + 1):
                p = a + d * (i / n)
                z = p[2]
                # parts: (radius, z0, z1, name)
                for f in w.fixtures:
                    if self.cyl_box(p, R, z, z + fl, f, w.margin):
                        add(m["line"], "flute_fixture")
                    if self.cyl_box(p, t["shank"] / 2, z + fl, z + stick, f, w.margin):
                        add(m["line"], "shank_fixture")
                    if self.cyl_box(p, nut_r, z + stick, z + stick + nut_len, f, w.margin):
                        add(m["line"], "nut_fixture")
                    if self.cyl_box(p, BODY_R, z + stick + BODY_FROM, z + stick + BODY_TO, f, w.margin):
                        add(m["line"], "body_fixture")
                # Z plate: fixed height above the table, follows X and Y
                pb = TABLE_Z + w.plate_height
                px0, px1 = p[0] - PLATE["x"] / 2, p[0] + PLATE["x"] / 2
                py0, py1 = p[1] + PLATE["front"], p[1] + PLATE["front"] + PLATE["depth"]
                for f in w.fixtures:
                    lo, hi = f["min"], f["max"]
                    if hi[2] > pb and lo[2] < pb + PLATE_THICK and px0 < hi[0] and px1 > lo[0] and py0 < hi[1] and py1 > lo[1]:
                        add(m["line"], "plate_fixture")
                # table: tip below the stock bottom beyond the allowance inside the footprint, or any contact outside
                inside = (self.lo[0] <= p[0] <= self.hi[0]) and (self.lo[1] <= p[1] <= self.hi[1])
                floor = TABLE_Z - (w.allowance if (inside and (not m["rapid"] or straight_up)) else 0.0)
                if z < floor - 1e-9:
                    add(m["line"], "table")
                # stock
                i0, i1, j0, j1 = self.window(p, R)
                if i1 > i0 and j1 > j0:
                    mask = self.flute_mask(t, p, i0, i1, j0, j1)
                    sub = self.vox[i0:i1, j0:j1, :]
                    hit = mask & sub
                    if m["rapid"] and hit.any() and not straight_up:
                        add(m["line"], "rapid_stock")
                    if not m["rapid"]:
                        sub[mask] = False
                    # shank, nut, body vs remaining stock (cylinders, exact in XY, voxel centres in Z)
                    for r_, z0_, z1_, kind in ((t["shank"] / 2, z + fl, z + stick, "shank_stock"),
                                               (nut_r, z + stick, z + stick + nut_len, "nut_stock")):
                        if z0_ >= self.hi[2]:
                            continue
                        wi = self.window(p, r_)
                        X, Y = np.meshgrid(self.gx[wi[0]:wi[1]], self.gy[wi[2]:wi[3]], indexing="ij")
                        inside_xy = np.hypot(X - p[0], Y - p[1]) < r_
                        Zs = self.gz[None, None, :]
                        mk = inside_xy[:, :, None] & (Zs > z0_) & (Zs < z1_)
                        if (mk & self.vox[wi[0]:wi[1], wi[2]:wi[3], :]).any():
                            add(m["line"], kind)
        return out


# planted kind -> acceptable reference kinds (the reference finds its own events on the planted line)
PLANT_TO_REF = {
    "rapid_stock": {"rapid_stock"},
    "rapid_clamp": {"flute_fixture"},
    "missing_retract": {"rapid_stock"},
    "too_deep_table": {"table"},
    "shank_in_material": {"shank_stock"},
    "nut_wall": {"nut_fixture"},
    "body_wall": {"body_fixture"},
    "plate_clamp": {"plate_fixture"},
    "wrong_tool": {"tool_undefined"},
    "no_spindle": {"no_spindle"},
    "feed_limit": {"feed_limit"},
    "z_travel": {"travel"},
}


# ---------------------------------------------------------------------------------------------- request and score
def to_request(prog, margin=None, options=None, limits=None, threads=0):
    """The one place that knows the validate request layout (research/validate/FORMAT.md)."""
    from tests import validation as bridge

    w = prog.world
    box6 = lambda b: list(b["min"]) + list(b["max"])
    job = {
        "stock": box6(w.stock),
        "fixtures": [box6(f) for f in w.fixtures],
        "tools": {str(k): dict(v) for k, v in w.tools.items()},
        "breakthrough_allowance_mm": w.allowance,
        "plate_height_mm": w.plate_height,
        "start": [0.0, 0.0, SAFE_Z],
    }
    opts = {"margin_mm": w.margin if margin is None else margin, "cell_mm": None, "max_groups": 200,
            "threads": threads, "time_limit_s": None}
    opts.update(options or {})
    lim = limits if limits is not None else {
        "feed": {k.upper(): v for k, v in w.limits["feed"].items()},
        "travel": {k.upper(): v for k, v in w.limits["travel"].items()},
        "g54": {"X": 0, "Y": 0, "Z": 0, "A": 0}}
    return bridge.request(prog.text(), job, limits=lim, options=opts)


# Reference event kind -> regular expression on the group `code`.
CODE = {
    "rapid_stock": r"^flute_stock_rapid$|^flute_stock$",
    "flute_fixture": r"^flute_(fixture|protected)$",
    "shank_stock": r"^shank_stock$",
    "shank_fixture": r"^shank_(fixture|protected)$",
    "nut_stock": r"^collet_nut_stock$",
    "nut_fixture": r"^collet_nut_(fixture|protected)$",
    "body_fixture": r"^router_body_(fixture|protected)$",
    "plate_fixture": r"^z_plate_(fixture|protected)$",
    "table": r"_table$",
    "tool_undefined": r"^tool_undefined$",
    "no_spindle": r"^spindle_off_in_cut$",
    "feed_limit": r"^feed_over_limit$",
    "travel": r"^(z_travel_top|z_travel_bottom|[xyza]_limit|z_limit)$",
}
REF_CODE = {  # for the mock response built from the reference
    "rapid_stock": "flute_stock_rapid", "flute_fixture": "flute_fixture", "shank_stock": "shank_stock",
    "shank_fixture": "shank_fixture", "nut_stock": "collet_nut_stock", "nut_fixture": "collet_nut_fixture",
    "body_fixture": "router_body_fixture", "plate_fixture": "z_plate_fixture", "table": "flute_table",
    "tool_undefined": "tool_undefined", "no_spindle": "spindle_off_in_cut", "feed_limit": "feed_over_limit",
    "travel": "z_travel_top"}


def reference_response(prog, **kw):
    """A response in the FORMAT.md shape built from the reference events: used to test the scoring."""
    ev = Reference(prog.world, **kw).run(prog.text())
    by = {}
    for line, kind in ev:
        by.setdefault(kind, []).append(line)
    groups = []
    for kind, lines in sorted(by.items()):
        lines = sorted(set(lines))
        groups.append({"id": f"g{len(groups)}", "code": REF_CODE[kind], "kind": "collision", "severity": "collision",
                       "count": len(lines), "lines": [[n, n] for n in lines]})
    return {"result": "FINDINGS" if groups else "CLEAN", "groups": groups, "not_checked": []}


def group_lines(group):
    return {n for a, b in group.get("lines", []) for n in range(a, b + 1)}


def matches(group, ref_kind):
    return re.search(CODE[ref_kind], str(group.get("code", ""))) is not None


NOT_BUILT_KINDS = {"feed_limit", "z_travel", "no_spindle"}  # "travel, feed and process limits"


def not_built(response):
    """Planted kinds the response says it did not check ("not built yet" in a not_checked reason)."""
    gone = set()
    for n in response.get("not_checked", []):
        text = (str(n.get("what")) + " " + str(n.get("why"))).lower()
        if "not built" in text and ("limit" in text):
            gone |= NOT_BUILT_KINDS
    return gone


def score(response, truth, ref_kinds=None):
    """Compare groups with the planted truth. One of found | wrong_line | missed | not_built per fault.

    found: some group covers the planted line and its code fits the planted kind;
    wrong_line: a group with a fitting code exists but covers other lines only;
    missed: no group with a fitting code; not_built: the response lists that check as not built."""
    out = []
    groups = response.get("groups", [])
    gone = not_built(response)
    for t in truth:
        refs = (ref_kinds or PLANT_TO_REF)[t["kind"]]
        on_line = [g for g in groups if t["line"] in group_lines(g)]
        if [g for g in on_line if any(matches(g, r) for r in refs)]:
            out.append("found")
        elif t["kind"] in gone:
            out.append("not_built")
        elif [g for g in groups if any(matches(g, r) for r in refs)]:
            out.append("wrong_line")
        else:
            out.append("missed")
    return out


def bases(seeds=(0, 1, 2, 3)):
    """The clean base programs the faults are planted into."""
    out = [clean_pockets(seed=s, name=f"planar25d-{s}") for s in seeds]
    out += [clean_helical(), clean_raster(name="carved"), clean_raster(rows=10, per_row=18, name="carved"), clean_multitool()]
    return out


def all_faults(seeds=(0, 1, 2, 3)):
    """Every (base, kind, where) that has a place: >= 200 single faults. Yields Prog with .truth set."""
    for base in bases(seeds):
        for kind in KINDS:
            for where in ("first", "middle", "last"):
                try:
                    yield plant(base, kind, where)
                except LookupError:
                    continue


def clean_contacts(name="contacts"):
    """Contact exactly at a surface is not a collision (margin 0): flute against the right clamp, nut against the
    nut wall, body against its wall, a flat tip exactly on the stock top while traversing, tip exactly on the table."""
    w = World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    # flute side (radius 3) touches clamp-right (x 66): feed along Y at X 63 with the tip below the clamp top
    b.move(0, 63, 10, None, None, None, "rapid_xy")
    b.move(0, None, None, 2, None, None)
    b.move(1, None, 30, None, None, 500, "cut")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    # nut (radius 12.5) touches the nut wall at x 100: tip at 10 puts the nut at z 40..54
    b.move(0, 87.5, 20, None, None, None, "rapid_xy")
    b.move(0, 20, 20, None, None, None, "rapid_xy")
    # body (radius 32.5) touches its wall at x -100
    b.move(0, -67.5, 20, None, None, None, "rapid_xy")
    b.move(0, 20, 20, None, None, None, "rapid_xy")
    # flat tip exactly on the stock top, traversing above uncut stock
    b.move(0, 5, 5, None, None, None, "rapid_xy")
    b.move(0, None, None, 0, None, None)
    b.move(0, 55, 5, None, None, None, "rapid_xy")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    # tip exactly on the table, outside the stock footprint and clear of the clamps
    b.move(0, 30, 45, None, None, None, "rapid_xy")
    b.move(0, None, None, TABLE_Z, None, None, "rapid_z")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_cleared_rapids(name="cleared"):
    """Rapids inside an area already cleared: after the pocket the tool comes back down and traverses low inside it."""
    w = World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    pocket_passes(b, 8, 8, 28, 28, (-2, -4), 3.0, tag="A_")
    b.move(0, 13, 13, None, None, None, "rapid_xy")
    b.move(0, None, None, 2, None, None)
    b.move(0, None, None, -1.5, None, None, "rapid_z")
    b.move(0, 23, 13, None, None, None, "rapid_xy")
    b.move(0, 23, 23, None, None, None, "rapid_xy")
    b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_straight_retracts(name="retracts"):
    """Feed to depth and rapid straight back out of the cut, at four places."""
    w = World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    for x, y in ((10, 10), (30, 12), (50, 30), (20, 30)):
        b.move(0, x, y, None, None, None, "rapid_xy", "approach")
        b.move(0, None, None, 2, None, None)
        b.move(1, None, None, -8, None, 300, "plunge_z")
        b.move(0, None, None, SAFE_Z, None, None, "retract")
    b.footer()
    return Prog(b.lines, b.tags, [], w, name)


def clean_programs():
    return [clean_pockets(), clean_helical(), clean_raster(), clean_multitool(), clean_straight_retracts(),
            clean_cleared_rapids(), clean_contacts()]


def random_program(seed, n=24):
    """Random mix of rapids and feeds over and around the setup. The reference decides what it finds."""
    rnd = random.Random(seed)
    w = World()
    b = Builder()
    b.header(1)
    b.move(0, None, None, SAFE_Z)
    for i in range(n):
        x = rnd.choice([rnd.uniform(-40, 110), rnd.uniform(5, 55)])
        y = rnd.choice([rnd.uniform(-30, 70), rnd.uniform(3, 37)])
        z = rnd.choice([SAFE_Z, 5.0, 2.0, 0.0, -3.0, -8.0, -14.0])
        if rnd.random() < 0.5:
            b.move(0, x, y, SAFE_Z if rnd.random() < 0.5 else None, None, None, "approach")
            if rnd.random() < 0.5:
                b.move(0, None, None, z, None, None)
        else:
            b.move(1, x, y, z, None, rnd.choice([300, 800, 1500]), "cut")
    b.footer()
    return Prog(b.lines, b.tags, [], w, f"random-{seed}")
