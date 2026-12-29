"""Tool clearance against the material left in the stock and against protected bodies.

JSON in, JSON out. The NC is reviewed with the mill review (the moves come from that review,
never from a second parser), the moves are joined with the tool assemblies and sent to
`millroom-core clearance` (rust/crates/clearance). Nothing here authorizes machining: a result is a
calculation on the geometry that was given, with the grid and sampling error stated.

    .venv/bin/python tests/clearance_check.py request.json > result.json
    .venv/bin/python tests/clearance_check.py --cup out/parts/cup      # the synthetic cup test case

Request keys (millimetres, degrees):
    nc | nc_path        the program (reviewed first; the review status is returned unchanged)
    tools               [{number, tip, diameter, tip_radius, angle_deg, corner_radius, flute, shank,
                          stickout, length, collet_nut: {diameter, length}, body: {diameter, length}}]
                        stickout is the length from the tip to the collet nut face. A missing
                        shank or stickout is an error, a missing nut or body is "not checked".
    stock               {kind: box|cylinder_x|mesh, ...}  the start stock, a box, a cylinder about X
                        or a closed mesh {positions, indices, offset}
    protected           [{name, kind: box|tube_z|mesh, ...}]  bodies no part may come near
    margin_mm           required clearance
    start               {x, y, z, a} machine position before the first move (else not swept)
    cell_mm, sample_step_mm, track_mm, rapid_models, rapid_feed, max_findings   see the crate
    rapid_feed_from_controller   true takes the per-axis maximum feeds of the photographed
                        controller settings as the rapid rates of the "independent" path model
    default_tool        tool number for moves before any T word
"""
from __future__ import annotations

import argparse
import json
import math
import re
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tests import core  # noqa: E402

ROOT = Path(__file__).resolve().parents[1]
SETTINGS = ROOT / "research/masso/controller-settings-2026-12-22.json"
AXES = ROOT / "docs/axis-limits.json"
MACHINE = ROOT / "machine.json"
TOOL_WORD = re.compile(r"(?<![A-Z0-9.])T\s*(\d+)\b", re.I)


def controller_rapid_feed(path=AXES):
    """Per-axis maximum feeds that the checks use. Not a measured G0 rate."""
    axes = json.loads(Path(path).read_text())["axes"]
    return {
        "x": axes["X"]["max_feed_mm_min"],
        "y": axes["Y"]["max_feed_mm_min"],
        "z": axes["Z"]["max_feed_mm_min"],
        "a": axes["A"]["max_feed_deg_min"],
    }


def tool_by_line(source, default=None):
    """Tool number in force at each program line (1-based): the last T word seen above it."""
    out, current = {}, default
    for n, text in enumerate(source.splitlines(), 1):
        code = re.sub(r"\([^)]*\)|;.*", "", text)
        m = TOOL_WORD.search(code)
        if m and (re.search(r"M0?6\b", code) or re.fullmatch(r"\s*T\s*\d+\s*", code)):
            current = int(m.group(1))
        out[n] = current
    return out


def moves_from_review(report, source, default_tool=None, a0=0.0):
    """Moves for the core. The review gives each move's end (modal axes missing before they are
    first used) and, for arcs, a path of XYZ points. Missing axes carry over from the last move."""
    tools = tool_by_line(source, default_tool)
    cur = {"X": None, "Y": None, "Z": None, "A": a0}
    moves = []
    for m in report["moves"]:
        end = m["end"]
        for k in cur:
            if end.get(k) is not None:
                cur[k] = float(end[k])
        if None in (cur["X"], cur["Y"], cur["Z"]):
            continue  # a move before the position is known cannot be placed
        tool = tools.get(m["line"])
        if tool is None:
            raise ValueError(f"line {m['line']}: no tool is selected (T word) and no default_tool given")
        via = []
        for p in m.get("path") or []:
            via.append({"x": p["X"], "y": p["Y"], "z": p["Z"], "a": float(p.get("A", cur["A"]))})
        if via:
            via = via[:-1]  # the last path point is the end
        moves.append(
            {
                "line": m["line"], "rapid": bool(m["rapid"]), "tool": tool,
                "x": cur["X"], "y": cur["Y"], "z": cur["Z"], "a": cur["A"], "via": via,
            }
        )
    return moves


def build_request(req, report, source):
    core = {k: req[k] for k in ("stock", "tools", "protected", "margin_mm", "start", "cell_mm",
                                "sample_step_mm", "track_mm", "rapid_models", "max_findings", "max_cells")
            if k in req}
    if req.get("rapid_feed_from_controller"):
        core["rapid_feed"] = controller_rapid_feed()
    elif req.get("rapid_feed"):
        core["rapid_feed"] = req["rapid_feed"]
    core["moves"] = moves_from_review(report, source, req.get("default_tool"))
    return core


def check(req, cfg=None, report=None):
    """Review the NC, then check its moves. Returns the core result plus the review summary.
    A review report of the same bytes may be given (the hook has one); it is not reviewed twice."""
    if "nc" in req:
        source = req["nc"]
    elif "nc_path" in req:
        source = Path(req["nc_path"]).read_text()
    else:
        raise ValueError("clearance request needs nc or nc_path")
    if cfg is None:
        cfg = json.loads(MACHINE.read_text())
    if report is None:
        report = core.review(source, cfg)
    core_req = build_request(req, report, source)
    result = core.call("clearance", core_req)
    result["review"] = {
        "status": report["status"],
        "errors": report.get("errors", []),
        "missing": report.get("missing", []),
    }
    result["authorizes_machining"] = False
    result["status"] = report["status"] if report["status"] in ("BLOCKED", "MANUAL REVIEW") else "BLOCKED"
    return result


def call(op, req):
    """The safe-travel operations: op is safe_height or route (see rust/crates/clearance)."""
    return core.call("clearance", {**req, "op": op})


# ---------------------------------------------------------------------------------------------
# The synthetic cup. A shallow round cup, rim 5 mm wide, a spherical floor. Closed forms below.

CUP = {
    "outer_radius": 45.0,  # outer diameter 90
    "inner_radius": 40.0,  # inner diameter 80
    "bottom": -18.0,       # flat outside bottom, 3 mm under the lowest point of the floor
    "wall_depth": 10.0,    # the straight inner wall runs from the rim (Z 0) down to Z -10
    "centre_depth": 15.0,  # the floor is 15 mm below the rim at the centre
}


def cup_sphere(c=CUP):
    """Floor radius and centre height: a cap of height h over base radius a has R = (a^2 + h^2) / 2h."""
    h = c["centre_depth"] - c["wall_depth"]
    a = c["inner_radius"]
    radius = (a * a + h * h) / (2 * h)
    return radius, -c["centre_depth"] + radius


def cup_floor_z(r, c=CUP):
    """Height of the floor at radius r (exact sphere)."""
    radius, zc = cup_sphere(c)
    return zc - math.sqrt(radius * radius - r * r)


def cup_mesh(c=CUP, around=360, arc=64):
    """Closed mesh, outward winding, by revolving the section about Z."""
    radius, zc = cup_sphere(c)
    a = c["inner_radius"]
    sec = [(0.0, c["bottom"]), (c["outer_radius"], c["bottom"]), (c["outer_radius"], 0.0),
           (a, 0.0), (a, -c["wall_depth"])]
    for k in range(1, arc + 1):  # the floor arc from the wall to the centre
        r = a * (1 - k / arc)
        sec.append((r, zc - math.sqrt(radius * radius - r * r)))
    # sec runs bottom centre -> out -> up -> rim -> in -> down the wall -> along the floor to the axis
    pos, idx = [], []
    ring = []  # vertex index per (section point, step); points on the axis are shared
    for si, (r, z) in enumerate(sec):
        if r == 0.0:
            pos += [0.0, 0.0, z]
            ring.append([len(pos) // 3 - 1] * around)
            continue
        row = []
        for s in range(around):
            t = 2 * math.pi * s / around
            pos += [r * math.cos(t), r * math.sin(t), z]
            row.append(len(pos) // 3 - 1)
        ring.append(row)
    for si in range(len(sec) - 1):
        for s in range(around):
            s2 = (s + 1) % around
            a0, a1 = ring[si][s], ring[si][s2]
            b0, b1 = ring[si + 1][s], ring[si + 1][s2]
            for tri in ((a0, b1, b0), (a0, a1, b1)):
                if len(set(tri)) == 3:
                    idx += list(tri)
    return {"positions": pos, "indices": idx}


def vee35(number=1, stickout=25.0, nut=36.0, nut_len=20.0, body=70.0, body_len=90.0):
    """CMT 758.002.11, 35 degree engraving cutter, 6 mm shank. inventory/cmt.json gives diameter 6,
    flute 9, 35 degrees and no tip radius. The catalog does not say if 35 is per side or included.
    Per side it would need a flute of 9.5 mm to reach 6 mm, so the included angle (17.5 per side)
    with a 0.17 mm flat tip, which makes the 9 mm flute exact, is used here. The nut and body are
    illustrative numbers that nobody measured."""
    return {
        "number": number, "tip": "vee", "diameter": 6.0, "tip_radius": 0.17, "angle_deg": 17.5,
        "flute": 9.0, "shank": 6.0, "stickout": stickout, "length": 50.0,
        "collet_nut": {"diameter": nut, "length": nut_len},
        "body": {"diameter": body, "length": body_len},
    }


OWNER = "research/masso/controller-settings-2026-12-22.json (owner_confirmed_2026_12_22)"


def owner_settings(path=SETTINGS):
    return json.loads(Path(path).read_text()).get("owner_confirmed_2026_12_22", {})


GEOMETRY = ROOT / "web/setup-geometry.json"


def workshop_holder(stickout, body_length, body_diameter=None, body_start="cautious", geometry=None):
    """Collet nut and router body of this workshop from web/setup-geometry.json, the one source of
    the setup dimensions (nut diameter, start of the wide body above the nut: 27 mm read from a photo is
    the cautious default, 35 mm the measured start). stickout and body_length are required; the body
    diameter comes from the file unless given."""
    if None in (stickout, body_length):
        raise ValueError("stickout and body_length must be given; there is no default")
    g = geometry if geometry is not None else json.loads(GEOMETRY.read_text())
    body = g.get("body") or {}
    start = {"cautious": body.get("start_above_nut"), "measured": body.get("start_measured")}[body_start]
    width = (g.get("nut") or {}).get("diameter")
    diameter = body_diameter if body_diameter is not None else body.get("diameter")
    if not width or not start or not diameter:
        raise ValueError("nut diameter, body start or body diameter missing in " + str(GEOMETRY))
    return {
        "collet_nut": {"diameter": float(width), "length": float(start)},
        "body": {"diameter": float(diameter), "length": float(body_length)},
        "stickout": float(stickout),
        "provenance": f"web/setup-geometry.json; body start {start} mm ({body_start})",
    }


def _slab(p, q, lo, hi):
    """First parameter t in [0, 1] at which the segment p -> q is inside the box lo..hi (closed), or None."""
    t0, t1 = 0.0, 1.0
    for k in range(2):
        d = q[k] - p[k]
        if abs(d) < 1e-12:
            if not lo[k] <= p[k] <= hi[k]:
                return None
            continue
        u, v = (lo[k] - p[k]) / d, (hi[k] - p[k]) / d
        t0, t1 = max(t0, min(u, v)), min(t1, max(u, v))
        if t0 > t1:
            return None
    return t0


def _sagitta(pts):
    """Conservative bound of how far the arc through consecutive path points bulges past each chord:
    from the circumscribed radius of each point triple (the largest of the neighbouring triples)."""
    sag = 0.0
    for a, b, c in zip(pts, pts[1:], pts[2:]):
        ab, bc, ca = math.dist(a, b), math.dist(b, c), math.dist(c, a)
        area2 = abs((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]))
        if area2 < 1e-12:
            continue
        r = ab * bc * ca / (2 * area2)
        for ch in (ab, bc):
            if ch < 2 * r:
                sag = max(sag, r - math.sqrt(r * r - ch * ch / 4))
    return sag


def _paths(prev, m):
    """Polylines the cutter centre may follow for a move: the review's path for an arc (chords, with
    the sagitta bound), and for a rapid the straight line plus both dog-legs (X then Y, Y then X)."""
    end = (m["x"], m["y"])
    via = [(v["x"], v["y"]) for v in m.get("via") or []]
    if m.get("rapid"):
        return [[prev, end], [prev, (end[0], prev[1]), end], [prev, (prev[0], end[1]), end]], 0.0
    pts = [prev, *via, end]
    return [pts], _sagitta(pts)


def attached_bodies_check(plate, moves, items, margin=1.0, boot=None, start=None):
    """Bodies that keep their height above the table and travel with the cutter in X and Y: the
    bottom plate of the Z assembly (64 mm above the table, owner, approximate) and optionally the dust
    boot. They do not follow Z, so they are not in the tool assembly.

    plate / boot: {height_above_table_mm, offset_mm: [dx, dy] of the footprint centre from the cutter
    centre, size_mm: [w, d]}. The offset, the size and the boot height are not measured: while any is
    missing the result for that body is UNKNOWN. items: parts that stand on the table, {name,
    box: [x0, y0, x1, y1] in work X Y, top_above_table_mm}. Work Z zero is tied to the table by the
    caller (top_above_table_mm), it is not derived here.

    moves: [{line, x, y, rapid?, via?: [{x, y}]}], start: {x, y} before the first move (else the first
    move's end is the first position). The footprint is swept exactly along every straight segment (the
    item box grown by half the footprint, slab test). Arc chords are grown by a stated sagitta bound,
    returned as `chord_error_mm`. Rapids add both dog-leg paths. One row per body and item, the worst
    result, with the first line that gives it. Empty moves or items are NOT CHECKED, never NO FINDING.
    """
    if not moves or not items:
        return [{"result": "NOT CHECKED", "reason": "no moves" if not moves else "no items"}]
    out = []
    for name, b in [("plate", plate)] + ([("dust boot", boot)] if boot is not None else []):
        b = b or {}
        h = b.get("height_above_table_mm")
        missing = [k for k in ("height_above_table_mm", "offset_mm", "size_mm") if not b.get(k)]
        for it in items:
            top = it["top_above_table_mm"]
            row = {"body": name, "item": it["name"], "top_mm": top, "body_height_mm": h}
            if missing:
                row.update(result="UNKNOWN", missing=missing)
                if h is not None and top >= h - margin:
                    row["note"] = (f"{it['name']} is {top} mm high, at or over {h} - {margin}: it cannot pass "
                                   "under the body wherever its footprint reaches; where is unknown")
                out.append(row)
                continue
            dx, dy = b["offset_mm"]
            w, d = b["size_mm"]
            x0, y0, x1, y1 = it["box"]
            prev = (start["x"], start["y"]) if start else (moves[0]["x"], moves[0]["y"])
            first, err = None, 0.0
            if start is None:  # the first position itself counts
                first = _slab(prev, prev, (x0 - w / 2 - dx, y0 - d / 2 - dy), (x1 + w / 2 - dx, y1 + d / 2 - dy))
                first = moves[0]["line"] if first is not None else None
            for m in moves:
                polys, sag = _paths(prev, m)
                err = max(err, sag)
                lo = (x0 - w / 2 - dx - sag, y0 - d / 2 - dy - sag)
                hi = (x1 + w / 2 - dx + sag, y1 + d / 2 - dy + sag)
                for pts in polys:
                    if first is None and any(_slab(p, q, lo, hi) is not None for p, q in zip(pts, pts[1:])):
                        first = m["line"]
                prev = (m["x"], m["y"])
            row["chord_error_mm"] = round(err, 4)
            if first is None:
                row.update(result="NO FINDING", gap_mm=round(h - top, 3), line=None)
            elif top >= h:
                row.update(result="COLLISION", line=first)
            elif top > h - margin:
                row.update(result="WITHIN MARGIN", line=first, gap_mm=round(h - top, 3))
            else:
                row.update(result="NO FINDING", line=first, gap_mm=round(h - top, 3),
                           note="footprint reaches the item with the stated height gap")
            out.append(row)
    return out


def cup_protected(c=CUP):
    """The wall and rim: nothing may touch them, the floor is what is engraved."""
    return [{"name": "cup wall and rim", "kind": "tube_z", "center": [0.0, 0.0],
             "r_in": c["inner_radius"], "r_out": c["outer_radius"],
             "z0": -c["wall_depth"], "z1": 0.0}]


def circle_nc(r, depth, feed=300.0, plunge=100.0, clearance=2.5, segments=72):
    """Engrave a circle of radius r that follows the floor, `depth` mm under it. Returns lines."""
    zc = cup_floor_z(r) - depth
    za = cup_floor_z(r) + clearance
    lines = [f"G0 X{r:.4f} Y0", f"G0 Z{za:.4f}", f"G1 Z{zc:.4f} F{plunge:g}"]
    for k in range(1, segments + 1):
        t = 2 * math.pi * k / segments
        lines.append(f"G1 X{r * math.cos(t):.4f} Y{r * math.sin(t):.4f} F{feed:g}")
    lines.append(f"G0 Z{za:.4f}")
    return lines


def cup_program(kind="good", depth=0.3):
    """NC of the cup cases, tool T1. All are the same shape: two circles on the floor, then out."""
    head = ["(synthetic cup engraving, clearance test)", "G21 G90 G54", "T1 M6", "G0 Z40"]
    if kind == "wall":      # too near the wall
        r1, r2 = 36.5, 12.0
    elif kind == "wall_hit":
        r1, r2 = 38.5, 12.0
    else:
        r1, r2 = 25.0, 12.0
    body = circle_nc(r1, depth) + circle_nc(r2, depth)
    if kind == "rim":       # leaves at the height of the engraving and rapids sideways through the rim
        tail = ["G0 Z-3", "G0 X-60 Y0"]
    else:
        tail = ["G0 Z40", "G0 X-60 Y0"]
    return "\n".join(head + body + tail) + "\n"


def cup_request(kind="good", cell=0.25, margin=1.0, z_error=0.0):
    """kind: good | rim | stickout | wall | wall_hit | z | z3. z_error lifts the cup that far above
    where the program thinks it is (touch-off on the wrong face): z is 2 mm, z3 is 3 mm."""
    mesh = cup_mesh()
    z_error = {"z": 2.0, "z3": 3.0}.get(kind, z_error)
    stock = {"kind": "mesh", **mesh, "offset": [0.0, 0.0, z_error]}
    nc = cup_program({"z": "good", "z3": "good", "stickout": "good"}.get(kind, kind))
    tool = vee35(stickout=12.0 if kind == "stickout" else 25.0)
    return {
        "nc": nc, "tools": [tool], "stock": stock, "protected": cup_protected(),
        "margin_mm": margin, "cell_mm": cell, "start": {"x": 0.0, "y": 0.0, "z": 40.0, "a": 0.0},
        "rapid_feed_from_controller": True, "default_tool": 1,
    }


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("request", nargs="?", help="request JSON file, or - for stdin")
    ap.add_argument("--cup", metavar="DIR", help="write the cup cases (NC, request, result) to DIR")
    args = ap.parse_args(argv)
    if args.cup:
        out = Path(args.cup)
        out.mkdir(parents=True, exist_ok=True)
        for kind in ("good", "rim", "stickout", "wall", "wall_hit", "z", "z3"):
            req = cup_request(kind)
            (out / f"cup-{kind}.nc").write_text(req["nc"])
            res = check(req)
            (out / f"cup-{kind}.result.json").write_text(json.dumps(res, indent=1))
            print(f"{kind:9} {res['verdict']:48} findings {res['findings_total']}")
        return 0
    if not args.request:
        ap.error("give a request file or --cup DIR")
    text = sys.stdin.read() if args.request == "-" else Path(args.request).read_text()
    json.dump(check(json.loads(text)), sys.stdout, indent=1)
    sys.stdout.write("\n")
    return 0


if __name__ == "__main__":
    sys.exit(main())
