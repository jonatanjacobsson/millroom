"""Generate grouped triangle buffers from supplied CAD for the local viewer."""

from pathlib import Path
import numpy as np
import trimesh as tm
import json

out = Path("web")
mesh = tm.load("models/elite.stl")
parts = sorted(mesh.split(only_watertight=False, repair=False), key=lambda p: -p.area)
groups = {}
for i, m in enumerate(parts):
    x, y, z = m.bounds.mean(axis=0)
    if 480 < x < 680 and y < 494:
        continue  # old router, collet & front clamp
    if i == 25:
        continue
    if 480 < x < 680 and m.extents[0] < 230:
        g = (
            "z"
            if i in (65, 66, 67, 68, 69, 72, 73, 74, 75)
            or (y < 535 and z < 220 and m.extents[2] < 80)
            else "x"
        )
    elif 450 < y < 680 and m.extents[1] < 300:
        g = "y"
    else:
        g = "base"
    color = (
        "steel"
        if i in (*range(7), 18, 26, 27, 54, 55, 57)
        else "dark"
        if i in (7, 12, 45, 46, 47, 48)
        else "body"
    )
    groups.setdefault((g, color), []).append(m)


def write(name, items):
    meta = []
    with open(out / (name + ".bin"), "wb") as f:
        for (g, color), ms in items.items():
            m = tm.util.concatenate(ms)
            meta.append([g, color, len(m.vertices), len(m.faces)])
            np.asarray(m.vertices, dtype="<f4").tofile(f)
            np.asarray(m.faces, dtype="<u4").tofile(f)
    (out / (name + ".json")).write_text(json.dumps(meta))
    print(name, meta)


write("elite", groups)
write("reference", {("base", "body"): [tm.load("models/reference.stl")]})
