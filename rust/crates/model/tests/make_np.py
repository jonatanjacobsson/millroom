"""Writes tests/fixtures/np.json.gz: answers of numpy and scipy for tests/np.rs. Run with the project's Python."""
import gzip
import json
from pathlib import Path

import numpy as np
from scipy import ndimage as ndi
from scipy.spatial import ConvexHull, cKDTree

r = np.random.default_rng(7)
out = {"rng": [], "sums": [], "grids": []}
for seed in (0, 1, 7, 12345, 2**40 + 3):
    p = np.random.default_rng(99).random(40)
    p /= p.sum()
    out["rng"].append(dict(
        seed=seed, random=np.random.default_rng(seed).random(5).tolist(), p=p.tolist(),
        choice=np.random.default_rng(seed).choice(40, size=30, p=p).tolist(),
        samples=[[n, k, np.random.default_rng(seed).choice(n, size=k, replace=False).tolist()]
                 for n, k in ((1, 1), (10, 10), (500, 20), (10001, 201), (10001, 200), (20000, 500), (30000, 30))]))
for n in (0, 1, 7, 8, 9, 127, 128, 129, 1000, 4099):
    v = (r.random(n) - .3) * 10.0 ** r.integers(-6, 6, n)
    out["sums"].append(dict(v=v.tolist(), sum=float(v.sum()), q=[float(np.percentile(v, q)) for q in (0, 5, 33.3, 50, 95, 100)] if n else []))
for shape, fill in (((7, 9, 11), .7), ((12, 5, 8), .35), ((1, 6, 6), .8), ((15, 14, 13), .97), ((9, 9, 9), .5)):
    m = r.random(shape) < fill
    if m.all():
        m[0, 0, 0] = False
    d = ndi.distance_transform_edt(m, sampling=.37)
    at = r.random((60, 3)) * (np.array(shape) + 1) - 1
    at[0] = np.array(shape) - 1
    at[1] = 0
    out["grids"].append(dict(shape=shape, mask=m.ravel().astype(int).tolist(), distance=d.ravel().tolist(),
                             faces=ndi.label(m)[0].ravel().tolist(), corners=ndi.label(m, structure=np.ones((3, 3, 3)))[0].ravel().tolist(),
                             filled=ndi.binary_fill_holes(m).ravel().astype(int).tolist(), max=ndi.maximum_filter(d, size=3).ravel().tolist(),
                             at=at.tolist(), linear=ndi.map_coordinates(d, at.T, order=1, mode="constant", cval=-5.0, prefilter=False).tolist()))
pts, q = r.random((900, 3)) * [10, 3, 1], r.random((60, 3)) * [12, 4, 2] - 1
t = cKDTree(pts)
dk, ik = t.query(q, k=5)
out["tree"] = dict(points=pts.tolist(), at=q.tolist(), distance=dk.tolist(), index=ik.tolist(), within=[sorted(x) for x in t.query_ball_point(q, .8)])
flat = r.random((200, 2))
out["hull"] = dict(points=flat.tolist(), corners=sorted(ConvexHull(flat).vertices.tolist()))
rows = r.integers(0, 4, (80, 3))
_, first, inverse, counts = np.unique(rows, axis=0, return_index=True, return_inverse=True, return_counts=True)
out["unique"] = dict(rows=rows.tolist(), first=first.tolist(), inverse=inverse.ravel().tolist(), counts=counts.tolist())
xs = np.sort(r.random(9))
x = np.concatenate([r.random(20) * 1.4 - .2, xs])
out["lines"] = dict(xs=xs.tolist(), ys=(xs * xs).tolist(), x=x.tolist(), interp=np.interp(x, xs, xs * xs).tolist(),
                    linspace=[[a, b, n, np.linspace(a, b, n).tolist()] for a, b, n in ((0, 1, 7), (-3.3, 9.1, 50), (2, 2, 3), (0, 360, 25))],
                    arange=[[a, b, s, np.arange(a, b, s).tolist()] for a, b, s in ((0, 1, .1), (.3, 7.7, .37), (5, 5, 1), (-2, 90, 4.6))],
                    round=[[v, n, float(np.round(v, n))] for v in (2.675, -1.005, .5, 1.5, 123.456789) for n in (0, 1, 2, 3)])
(Path(__file__).parent / "fixtures/np.json.gz").write_bytes(gzip.compress(json.dumps(out).encode(), mtime=0))
