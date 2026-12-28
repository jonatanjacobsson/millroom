"""Pictures of the cup cases from the saved results (out/parts/cup/cup-*.result.json).

    python3 research/clearance/make_pictures.py out/parts/cup

The cup is rotationally symmetric, so every pose is drawn in the half-plane (radius, Z) through the
cup axis. The tool is the stacked assembly the check used. Synthetic cup, synthetic nut and body.
"""
import json
import math
import sys
from pathlib import Path

import matplotlib

matplotlib.use("Agg")
import matplotlib.pyplot as plt  # noqa: E402
from matplotlib.patches import Polygon  # noqa: E402

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from tests import clearance_check as cc  # noqa: E402

TITLES = {
    "good": "good: keeps the 1 mm margin",
    "rim": "bad: rapid through the rim",
    "stickout": "bad: stickout 12 mm, collet nut on the rim",
    "wall": "bad: engraving at r 36.5, 0.5 mm from the wall",
    "wall_hit": "bad: engraving at r 38.5, into the wall",
    "z": "bad: Z zero 2 mm too low (cup 2 mm high)",
    "z3": "bad: Z zero 3 mm too low",
}


def cup_outline(dz=0.0):
    c = cc.CUP
    radius, zc = cc.cup_sphere()
    pts = [(0, c["bottom"]), (c["outer_radius"], c["bottom"]), (c["outer_radius"], 0.0),
           (c["inner_radius"], 0.0), (c["inner_radius"], -c["wall_depth"])]
    for k in range(1, 81):
        r = c["inner_radius"] * (1 - k / 80)
        pts.append((r, zc - math.sqrt(radius * radius - r * r)))
    return [(r, z + dz) for r, z in pts]


def tool_polys(t, x, z):
    """Half-plane outline of the assembly with the tip at (x, z): mirrored about the tool axis."""
    r = t["diameter"] / 2
    a = math.radians(t["angle_deg"])
    tr = t["tip_radius"]
    zr = (r - tr) / math.tan(a)
    flute = [(-tr, 0), (tr, 0), (r, zr), (r, t["flute"]), (-r, t["flute"]), (-r, zr)]
    sh = t["shank"] / 2
    shank = [(-sh, t["flute"]), (sh, t["flute"]), (sh, t["stickout"]), (-sh, t["stickout"])]
    top = t["stickout"]
    nut = t["collet_nut"]
    nutp = [(-nut["diameter"] / 2, top), (nut["diameter"] / 2, top), (nut["diameter"] / 2, top + nut["length"]),
            (-nut["diameter"] / 2, top + nut["length"])]
    top += nut["length"]
    b = t["body"]
    body = [(-b["diameter"] / 2, top), (b["diameter"] / 2, top), (b["diameter"] / 2, top + b["length"]),
            (-b["diameter"] / 2, top + b["length"])]
    out = []
    for name, poly, col in (("flute", flute, "#d95f02"), ("shank", shank, "#7570b3"),
                            ("nut", nutp, "#1b9e77"), ("body", body, "#999999")):
        out.append((name, [(x + u, z + v) for u, v in poly], col))
    return out


def draw(ax, res, kind, tool):
    dz = {"z": 2.0, "z3": 3.0}.get(kind, 0.0)
    ax.add_patch(Polygon(cup_outline(dz), closed=True, fc="#c9b79c", ec="#6b5b3e", lw=1))
    ax.add_patch(Polygon([(-r, z) for r, z in cup_outline(dz)], closed=True, fc="#c9b79c", ec="#6b5b3e", lw=1))
    c = cc.CUP
    for sgn in (-1, 1):  # the margin around the protected wall and rim
        ax.plot([sgn * (c["inner_radius"] - 1.0)] * 2, [-c["wall_depth"] + dz, 1.0 + dz], ":", color="#c0392b", lw=0.8)
    where = res["closest"]["T1"]
    f = res["findings"][0] if res["findings"] else None
    at = (f or where)["position"]
    r = math.hypot(at["x"], at["y"]) * (1 if at["x"] >= 0 else -1)
    for name, poly, col in tool_polys(tool, r, at["z"]):
        ax.add_patch(Polygon(poly, closed=True, fc=col, ec="k", lw=0.5, alpha=0.85))
    if f:
        mp = f["material_point"]
        mr = math.hypot(mp[0], mp[1]) * (1 if r >= 0 else -1)
        ax.plot([mr], [mp[2]], "x", color="red", ms=9, mew=2)
        ax.annotate(f"L{f['line']} {f['part']} vs {f['target']}\n{f['kind']}, gap lb {f['gap_lower_bound_mm']:.2f}",
                    (r, at["z"]), (r + 4, at["z"] + 14), fontsize=7, arrowprops={"arrowstyle": "-", "lw": 0.5})
    else:
        ax.annotate(f"closest: L{where['line']} {where['part']} vs {where['target']}\n"
                    f"gap lb {where['gap_lower_bound_mm']:.2f}, est {where['gap_estimate_mm']:.2f}",
                    (r, at["z"]), (r + 6, at["z"] + 10), fontsize=7, arrowprops={"arrowstyle": "-", "lw": 0.5})
    ax.set_aspect("equal")
    ax.set_xlim(-62, 62)
    ax.set_ylim(-22, 52)
    ax.set_title(f"{TITLES[kind]}\n{res['verdict']}", fontsize=8)
    ax.tick_params(labelsize=6)


def main(folder):
    folder = Path(folder)
    tool_ok = cc.vee35()
    tool_short = cc.vee35(stickout=12.0)
    kinds = list(TITLES)
    fig, axes = plt.subplots(2, 4, figsize=(18, 8.5))
    for ax, kind in zip(axes.flat, kinds):
        res = json.loads((folder / f"cup-{kind}.result.json").read_text())
        draw(ax, res, kind, tool_short if kind == "stickout" else tool_ok)
        single, a1 = plt.subplots(figsize=(7, 5.2))
        draw(a1, res, kind, tool_short if kind == "stickout" else tool_ok)
        single.tight_layout()
        single.savefig(folder / f"cup-{kind}.png", dpi=130)
        plt.close(single)
    for ax in list(axes.flat)[len(kinds):]:
        ax.axis("off")
    # An error and speed panel in the spare cell.
    ax = axes.flat[-1]
    ax.axis("off")
    g = json.loads((folder / "cup-good.result.json").read_text())
    ax.text(0, 1, "good program\n"
            f"cell {g['grid']['cell_mm']} mm, {g['grid']['cells']:,} cells\n"
            f"error: cell {g['error_mm']['cell_half_diagonal']}, sampling {g['error_mm']['sampling']},\n"
            f"total {g['error_mm']['total']} mm; margin 1.0 -> needs {g['margin_with_error_mm']:.2f}\n"
            f"closest {g['closest']['T1']['gap_lower_bound_mm']:.2f} mm (lower bound)\n"
            f"build {g['timing_ms']['build']:.0f} ms, total {g['timing_ms']['total']:.0f} ms\n"
            "synthetic cup, nut and body", va="top", fontsize=9, family="monospace")
    fig.tight_layout()
    fig.savefig(folder / "cup-cases.png", dpi=110)
    print("wrote", folder / "cup-cases.png")

    # top view: the engraving circles against the wall, with the margin
    fig, ax = plt.subplots(figsize=(6, 6))
    c = cc.CUP
    for r, ls in ((c["inner_radius"], "-"), (c["outer_radius"], "-"), (c["inner_radius"] - 1.0, ":")):
        ax.add_patch(plt.Circle((0, 0), r, fill=False, ls=ls, color="#6b5b3e"))
    for r, col, lab in ((25, "#1b9e77", "good r25"), (12, "#1b9e77", "good r12"), (36.5, "#d95f02", "near wall r36.5"),
                        (38.5, "#c0392b", "into wall r38.5")):
        ax.add_patch(plt.Circle((0, 0), r, fill=False, color=col, lw=1.4))
        ax.text(r * 0.707, r * 0.707, lab, fontsize=7, color=col)
    ax.set_aspect("equal"); ax.set_xlim(-50, 50); ax.set_ylim(-50, 50)
    ax.set_title("top view: engraving circles, cup wall r40, rim to r45, margin ring r39", fontsize=8)
    fig.savefig(folder / "cup-top.png", dpi=120)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "out/parts/cup")
