import trimesh as tm, numpy as np

mesh = tm.load("models/elite.stl")
parts = sorted(mesh.split(only_watertight=False, repair=False), key=lambda p: -p.area)
print(mesh.bounds, len(parts))
for i, m in enumerate(parts):
    if max(m.extents) > 26:
        print(i, len(m.faces), *np.round(m.bounds.flatten(), 1))
