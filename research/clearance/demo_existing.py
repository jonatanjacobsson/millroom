"""What the existing checks say about small programs that the new clearance check separates.

    MILLROOM_CORE=... python3 research/clearance/demo_existing.py [out.json]

For every case: mill-review (masso_trace.review, which knows no stock), the static boxes of
workshop.analyze with the best setup a user can state, and the new check. Synthetic programs and
synthetic tool and holder sizes; nothing here is a measured setup and nothing authorizes machining.
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))
from tests import clearance_check as cc, core  # noqa: E402

CFG = json.loads((ROOT / "machine.json").read_text())
HEAD = "G21 G90 G17 G54\nT1 M6\nS8000 M3\n"
TAIL = "M5\nM30\n"
BLOCK = [0, 0, -12, 80, 55, 0]
FLAT = {"name": "Demo 6 mm flat", "diameter": 6, "flute": 12, "shank": 6, "stickout": 22, "holder": 32,
        "rpm_limit": 12000, "center_cut": True}
FLAT_NEW = {"number": 1, "tip": "flat", "diameter": 6, "flute": 12, "shank": 6, "stickout": 22,
            "collet_nut": {"diameter": 32, "length": 20}, "body": {"diameter": 70, "length": 80}}
NOISE = ("tool change", "G17/G18/G19", "M30 missing", "Selected tool not confirmed", "feed requires")


def box(b):
    return {"kind": "box", "min": b[:3], "max": b[3:]}


def run(name, nc, stock=BLOCK, fixtures=(), tool=None, new_tool=None, new_stock=None, protected=(),
        margin=1.0, models=None, cell=0.5, start=(0, 0, 20), rapid_feed=True, cup=None):
    tool = tool or FLAT
    job = {"brief": name, "material": "x", "stock": stock, "fixtures": [list(f) for f in fixtures],
           "tool": tool, "source": nc, "breakthrough_allowance_mm": 0}
    rep = core.analyze(job, CFG)["report"]
    static = [f"{f['message']} x{f['count']}" for f in rep["findings"] if not f["message"].startswith(NOISE)]
    review = core.review(nc, CFG)
    req = {"nc": nc, "tools": [new_tool or FLAT_NEW], "stock": new_stock or box(stock),
           "protected": [dict(box(f), name=f"fixture {i + 1}") for i, f in enumerate(fixtures)] + list(protected),
           "margin_mm": margin, "cell_mm": cell, "default_tool": 1,
           "start": dict(zip("xyz", start), a=0), "rapid_feed_from_controller": rapid_feed}
    if models:
        req["rapid_models"] = models
    new = cc.check(req)
    seen = []
    for f in new["findings"]:
        k = f"L{f['line']} {f['part']} {f['kind']} vs {f['target']} ({f['move']}, {f['path_model']})"
        if k not in seen:
            seen.append(k)
    return {"case": name, "review_status": review["status"], "review_geometry_findings": 0,
            "static_boxes": static, "new_verdict": new["verdict"], "new": seen[:6],
            "new_total": new["findings_total"], "error_mm": new["error_mm"]["total"]}


def cases():
    out = []
    # 1 rapid through material that is still there / through the tool's own cut
    out.append(run("1a rapid through uncut material",
                   HEAD + "G0 X10 Y10 Z5\nG1 Z-3 F100\nG1 X50 F300\nG0 Y40\nG0 Z5\n" + TAIL))
    out.append(run("1b rapid back through its own slot",
                   HEAD + "G0 X10 Y10 Z5\nG1 Z-3 F100\nG1 X50 F300\nG0 X10\nG0 Z5\n" + TAIL))
    # 2 zero margin
    out.append(run("2 rapid stops 0.2 mm over the stock",
                   HEAD + "G0 X10 Y10 Z5\nG0 Z0.2\nG0 Z5\n" + TAIL, margin=1.0))
    # 3 diagonal rapid, the axes may not arrive together: a wall 5 mm thick, 10 mm over the stock
    wall = [40, 0, -12, 45, 55, 10]
    out.append(run("3 diagonal rapid past a wall (axis order unknown)",
                   HEAD + "G0 X20 Y25 Z20\nG0 X60 Z8\nG0 Z20\n" + TAIL, fixtures=[wall], start=(20, 25, 20),
                   models=["straight", "z_first", "z_last", "x_then_y", "y_then_x"]))
    out.append(run("3b the same, straight line only",
                   HEAD + "G0 X20 Y25 Z20\nG0 X60 Z8\nG0 Z20\n" + TAIL, fixtures=[wall], start=(20, 25, 20),
                   models=["straight"]))
    # 4 tool without a shank field in the job: the shank is taken as the cutter diameter
    wide = dict(FLAT, shank=12, flute=5)
    nos = {k: v for k, v in wide.items() if k != "shank"}
    nw = dict(FLAT_NEW, shank=12, flute=5)
    nc = HEAD + "G0 X40 Y27 Z5\nG1 Z-8 F100\nG0 Z5\n" + TAIL
    out.append(run("4a plunge, 12 mm shank over a 5 mm flute (shank given)", nc, tool=wide, new_tool=nw))
    out.append(run("4b the same, job.tool has no shank field", nc, tool=nos, new_tool=nw))
    # 5 holder as one diameter: the body is wider than the nut and reaches a tall post
    post = [50, 0, -12, 55, 55, 80]
    out.append(run("5 body wider than the nut reaches a tall post",
                   HEAD + "G0 X20 Y27 Z5\nG1 Z-2 F100\nG0 Z5\n" + TAIL, fixtures=[post], start=(20, 27, 5)))
    # 6 the cup: the start stock is not a block
    for kind in ("good", "rim", "stickout", "wall_hit", "z"):
        req = cc.cup_request(kind, cell=0.25)
        job = {"brief": "cup " + kind, "material": "x", "stock": [-45, -45, -18, 45, 45, 0], "fixtures": [],
               "tool": {"name": "vee35", "diameter": 6, "flute": 9, "shank": 6, "stickout": req["tools"][0]["stickout"],
                        "holder": 36, "rpm_limit": 24000, "center_cut": True},
               "source": req["nc"], "breakthrough_allowance_mm": 0}
        rep = core.analyze(job, CFG)["report"]
        static = [f"{f['message']} x{f['count']} ({f['lines'][:24]})" for f in rep["findings"]
                  if not f["message"].startswith(NOISE)]
        new = cc.check(req)
        out.append({"case": "6 cup " + kind, "static_boxes": static, "new_verdict": new["verdict"],
                    "new_total": new["findings_total"], "error_mm": new["error_mm"]["total"]})
    return out


if __name__ == "__main__":
    res = cases()
    for r in res:
        print(f"\n## {r['case']}")
        print("  static boxes :", r["static_boxes"] or "no finding")
        print("  new check    :", r["new_verdict"], r.get("new") or "")
    if len(sys.argv) > 1:
        Path(sys.argv[1]).write_text(json.dumps(res, indent=1))
