"""Independent part checker. Compares a remaining-stock mesh with the design and checks posted NC.

Run with .venv/bin/python (numpy, scipy). Nothing here authorizes machining and nothing is shared
with rust/crates/carve or the stock engine. Units are mm and degrees. Conventions (rust/CARVE.md):

* The design frame is the work frame at A = 0. Rotary parts turn about the X axis and the tool
  points along -Z. A machine point p touches the part at material(p, A) (restated here).
* Deviation is signed: positive is excess (material left outside the design), negative is gouge.

    remaining -> design : signed distance of every remaining surface sample to the design solid
    design -> remaining : signed distance of every design surface sample to the remaining solid,
                          sign flipped so that the same convention holds

Distance is the exact point-to-triangle distance (Ericson closest point). The sign comes from the
angle-weighted pseudo-normal of the nearest feature (face, edge or vertex), which is right on
edges, at corners and in thin walls for a closed, consistently wound mesh. A mesh that is open,
non-manifold or inside out is rejected.

Measuring error (what this module does and does not promise):

* Distance engine: exact in float64. Against analytic boxes and an independent trimesh query the
  difference stays below 1e-9 mm (tests/test_part_check.py).
* Sampling: statistics are taken at vertices and edge midpoints (area quadrature at midpoints).
  Deviation is 1-Lipschitz, so a peak between samples can exceed the sampled peak by at most
  `sampling_bound_mm` (rigorous, usually pessimistic). `sampling_residual_mm` is the largest
  second-order change seen along an edge and is the practical estimate. Pass refine_mm to sample
  the surface more densely.
* Volumes are the integral of the signed deviation over the surface: an estimate that is exact for
  thin shells.
* Reach is an estimate: tip shape, tilt window and a voxel clearance test (voxel_mm resolution).
  It ignores holders, fixtures, stock and the stems.
* NC gouge: the design surface is sampled at design_spacing_mm; a ball of radius r then
  under-reads a gouge by at most (spacing/sqrt(2))**2 / (2 r). The tool path is sampled every
  step_mm; the under-reading from that is at most step**2 / (8 r) for a round tip.
"""
from __future__ import annotations

import argparse
import json
import math
import re
import struct
import sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import numpy as np
from scipy import ndimage
from scipy.spatial import cKDTree

REACH_NOTE = (
    "Reach is an estimate from tip shape, the A angle, a tilt window and a voxel clearance test of "
    "the design alone. Holders, fixtures, stock, stems and chip clearance are not modelled."
)


# ------------------------------------------------------------------------------ mesh input
def read_stl(data: bytes) -> tuple[np.ndarray, np.ndarray]:
    """Binary or ASCII STL to (positions, faces). Vertices are not merged."""
    if len(data) >= 84:
        n = struct.unpack_from("<I", data, 80)[0]
        if 84 + 50 * n == len(data):
            rec = np.frombuffer(
                data, dtype=np.dtype([("n", "<f4", 3), ("v", "<f4", (3, 3)), ("a", "<u2")]), count=n, offset=84
            )
            pts = rec["v"].reshape(-1, 3).astype(np.float64)
            return pts, np.arange(len(pts)).reshape(-1, 3)
    found = re.findall(
        r"vertex\s+([-+0-9.eE]+)\s+([-+0-9.eE]+)\s+([-+0-9.eE]+)", data.decode("utf-8", "replace")
    )
    if not found or len(found) % 3:
        raise ValueError("Not a readable STL")
    pts = np.array(found, dtype=np.float64)
    return pts, np.arange(len(pts)).reshape(-1, 3)


def load_mesh(source) -> tuple[np.ndarray, np.ndarray]:
    """Path (.stl or .json), bytes, {positions, indices} or (positions, faces) to arrays."""
    if isinstance(source, Surface):
        return source.raw_points, source.raw_faces
    if isinstance(source, (str, Path)):
        path = Path(source)
        data = path.read_bytes()
        if path.suffix.lower() == ".json":
            source = json.loads(data)
        else:
            return read_stl(data)
    if isinstance(source, (bytes, bytearray)):
        return read_stl(bytes(source))
    if isinstance(source, dict):
        pos = np.asarray(source["positions"], dtype=np.float64).reshape(-1, 3)
        idx = np.asarray(source["indices"], dtype=np.int64).reshape(-1, 3)
        return pos, idx
    pos, idx = source
    return np.asarray(pos, dtype=np.float64).reshape(-1, 3), np.asarray(idx, dtype=np.int64).reshape(-1, 3)


# --------------------------------------------------------------------- closest-point engine
def _dot(a, b):
    return np.einsum("ij,ij->i", a, b)


def _closest_on_triangles(p, a, b, c):
    """Closest point of each triangle (a,b,c) to p. Returns point and region.

    Region: 0 face, 1/2/3 vertex a/b/c, 4 edge ab, 5 edge bc, 6 edge ca."""
    ab, ac, ap = b - a, c - a, p - a
    d1, d2 = _dot(ab, ap), _dot(ac, ap)
    bp = p - b
    d3, d4 = _dot(ab, bp), _dot(ac, bp)
    cp = p - c
    d5, d6 = _dot(ab, cp), _dot(ac, cp)
    vc, vb, va = d1 * d4 - d3 * d2, d5 * d2 - d1 * d6, d3 * d6 - d5 * d4
    with np.errstate(all="ignore"):
        den = va + vb + vc
        v, w = vb / den, vc / den
        reg = np.zeros(len(p), np.int8)
        m = (va <= 0) & ((d4 - d3) >= 0) & ((d5 - d6) >= 0)
        t = (d4 - d3) / ((d4 - d3) + (d5 - d6))
        v, w, reg = np.where(m, 1 - t, v), np.where(m, t, w), np.where(m, 5, reg)
        m = (vb <= 0) & (d2 >= 0) & (d6 <= 0)
        t = d2 / (d2 - d6)
        v, w, reg = np.where(m, 0.0, v), np.where(m, t, w), np.where(m, 6, reg)
        m = (d6 >= 0) & (d5 <= d6)
        v, w, reg = np.where(m, 0.0, v), np.where(m, 1.0, w), np.where(m, 3, reg)
        m = (vc <= 0) & (d1 >= 0) & (d3 <= 0)
        t = d1 / (d1 - d3)
        v, w, reg = np.where(m, t, v), np.where(m, 0.0, w), np.where(m, 4, reg)
        m = (d3 >= 0) & (d4 <= d3)
        v, w, reg = np.where(m, 1.0, v), np.where(m, 0.0, w), np.where(m, 2, reg)
        m = (d1 <= 0) & (d2 <= 0)
        v, w, reg = np.where(m, 0.0, v), np.where(m, 0.0, w), np.where(m, 1, reg)
    return a + ab * v[:, None] + ac * w[:, None], reg


class Surface:
    """A closed, consistently wound triangle mesh with an exact signed-distance query."""

    def __init__(self, points, faces, name="mesh", weld_mm=1e-7):
        pts = np.asarray(points, dtype=np.float64).reshape(-1, 3)
        raw_faces = np.asarray(faces, dtype=np.int64).reshape(-1, 3)
        if not len(raw_faces) or not len(pts):
            raise ValueError(f"{name}: empty mesh")
        if not np.isfinite(pts).all():
            raise ValueError(f"{name}: non-finite coordinates")
        if raw_faces.min() < 0 or raw_faces.max() >= len(pts):
            raise ValueError(f"{name}: face index out of range")
        self.name = name
        self.raw_points, self.raw_faces = pts, raw_faces
        key = np.round(pts / weld_mm).astype(np.int64)
        _, first, inverse = np.unique(key, axis=0, return_index=True, return_inverse=True)
        inverse = inverse.reshape(-1)
        self.V = pts[first]
        self.vmap = inverse
        F = inverse[raw_faces]
        a, b, c = self.V[F[:, 0]], self.V[F[:, 1]], self.V[F[:, 2]]
        cross = np.cross(b - a, c - a)
        area = 0.5 * np.linalg.norm(cross, axis=1)
        diag = float(np.ptp(self.V, axis=0).max()) or 1.0
        keep = (F[:, 0] != F[:, 1]) & (F[:, 1] != F[:, 2]) & (F[:, 0] != F[:, 2]) & (area > 1e-14 * diag * diag)
        self.dropped = int((~keep).sum())
        self.F = F[keep]
        self.face_source = np.nonzero(keep)[0]
        a, b, c = self.V[self.F[:, 0]], self.V[self.F[:, 1]], self.V[self.F[:, 2]]
        cross = np.cross(b - a, c - a)
        self.area = 0.5 * np.linalg.norm(cross, axis=1)
        self.N = cross / (2.0 * self.area[:, None])
        self._topology(name)
        centred = self.V - self.V.mean(axis=0)
        ca, cb, cc = centred[self.F[:, 0]], centred[self.F[:, 1]], centred[self.F[:, 2]]
        self.volume = float(np.einsum("ij,ij->i", ca, np.cross(cb, cc)).sum() / 6.0)
        if not self.volume > 0:
            raise ValueError(
                f"{name}: the mesh is inside out (signed volume {self.volume:.6g} mm3). "
                "Winding must be counter-clockwise seen from outside."
            )
        self.bbox = (self.V.min(axis=0), self.V.max(axis=0))
        self._buckets()

    # --- topology and pseudo-normals
    def _topology(self, name):
        F, m, nv = self.F, len(self.F), len(self.V)
        edges = np.concatenate([F[:, [0, 1]], F[:, [1, 2]], F[:, [2, 0]]])
        key = edges[:, 0] * nv + edges[:, 1]
        rkey = edges[:, 1] * nv + edges[:, 0]
        order = np.argsort(key, kind="stable")
        sk = key[order]
        if (sk[1:] == sk[:-1]).any():
            raise ValueError(
                f"{name}: an edge is used twice in the same direction (non-manifold or inconsistent winding)"
            )
        pos = np.minimum(np.searchsorted(sk, rkey), len(sk) - 1)
        partner = order[pos]
        open_edges = sk[pos] != rkey
        if open_edges.any():
            raise ValueError(f"{name}: the mesh is open ({int(open_edges.sum())} boundary edges)")
        pf = (partner % m).reshape(3, m).T  # partner face of edge k of face f
        self.EN = self.N[:, None, :] + self.N[pf]  # (m, 3, 3) edge pseudo-normals
        # angle-weighted vertex pseudo-normals
        VN = np.zeros((nv, 3))
        P = self.V[F]
        for k in range(3):
            e1 = P[:, (k + 1) % 3] - P[:, k]
            e2 = P[:, (k + 2) % 3] - P[:, k]
            ang = np.arctan2(np.linalg.norm(np.cross(e1, e2), axis=1), _dot(e1, e2))
            for j in range(3):
                VN[:, j] += np.bincount(F[:, k], weights=ang * self.N[:, j], minlength=nv)
        self.VN = VN
        # unique undirected edges with their two faces (for the quadrature samples)
        fwd = edges[:, 0] < edges[:, 1]
        idx = np.nonzero(fwd)[0]
        self.edge_ab = edges[idx]
        self.edge_f1 = idx % m
        self.edge_f2 = partner[idx] % m
        self.vertex_face = np.zeros(nv, np.int64)
        self.vertex_face[F.ravel()] = np.repeat(np.arange(m), 3)

    def _buckets(self):
        P = self.V[self.F]
        self.A, self.B, self.C = P[:, 0], P[:, 1], P[:, 2]
        self.centroid = P.mean(axis=1)
        # Slivers (long thin triangles) would make every centroid query return half the mesh. Candidate
        # search therefore runs on pieces: a triangle is bisected along its longest edge until its pieces
        # are about as wide as the triangle. Exactness holds because the closest point of a triangle lies
        # in one of its pieces; the distance itself is always computed on the whole triangle.
        a = np.linalg.norm(self.B - self.C, axis=1)
        b = np.linalg.norm(self.C - self.A, axis=1)
        c = np.linalg.norm(self.A - self.B, axis=1)
        width = 2.0 * self.area / np.maximum(np.maximum(np.maximum(a, b), c), 1e-300)
        PA, PB, PC = self.A.copy(), self.B.copy(), self.C.copy()
        parent = np.arange(len(self.F))
        limit = 3.0 * width
        for _ in range(40):
            cen = (PA + PB + PC) / 3.0
            rho = np.maximum(np.maximum(np.linalg.norm(PA - cen, axis=1), np.linalg.norm(PB - cen, axis=1)),
                             np.linalg.norm(PC - cen, axis=1))
            split = rho > limit[parent]
            if not split.any() or len(PA) > 6_000_000:
                break
            keep = ~split
            sa, sb, sc = PA[split], PB[split], PC[split]
            lab, lbc, lca = (np.linalg.norm(sa - sb, axis=1), np.linalg.norm(sb - sc, axis=1),
                             np.linalg.norm(sc - sa, axis=1))
            # rotate so the longest edge is (b, c)
            r1 = (lab >= lbc) & (lab >= lca)
            r2 = (lca > lab) & (lca >= lbc)
            na = np.where(r1[:, None], sc, np.where(r2[:, None], sb, sa))
            nb = np.where(r1[:, None], sa, np.where(r2[:, None], sc, sb))
            nc = np.where(r1[:, None], sb, np.where(r2[:, None], sa, sc))
            mid = 0.5 * (nb + nc)
            PA = np.vstack([PA[keep], na, na])
            PB = np.vstack([PB[keep], nb, mid])
            PC = np.vstack([PC[keep], mid, nc])
            parent = np.concatenate([parent[keep], parent[split], parent[split]])
        cen = (PA + PB + PC) / 3.0
        rho = np.maximum(np.maximum(np.linalg.norm(PA - cen, axis=1), np.linalg.norm(PB - cen, axis=1)),
                         np.linalg.norm(PC - cen, axis=1))
        low = max(float(rho.min()), 1e-12)
        level = np.floor(np.log(np.maximum(rho, low) / low) / math.log(2.0)).astype(int)
        self.buckets = []
        for lv in np.unique(level):
            ids = np.nonzero(level == lv)[0]
            box = (PA[ids], PB[ids], PC[ids])
            lo = np.minimum(np.minimum(box[0], box[1]), box[2]).min(axis=0)
            hi = np.maximum(np.maximum(box[0], box[1]), box[2]).max(axis=0)
            self.buckets.append((parent[ids], cKDTree(cen[ids]) if len(ids) > 3 else None, float(rho[ids].max()), lo, hi, np.minimum(np.minimum(box[0], box[1]), box[2]), np.maximum(np.maximum(box[0], box[1]), box[2])))

    # --- signed distance
    def _query_chunk(self, P):
        n = len(P)
        best = np.full(n, np.inf)
        bface = np.full(n, -1, np.int64)
        breg = np.zeros(n, np.int8)
        bq = np.zeros((n, 3))

        def consider(pi, fi):
            q, reg = _closest_on_triangles(P[pi], self.A[fi], self.B[fi], self.C[fi])
            d2 = _dot(P[pi] - q, P[pi] - q)
            order = np.lexsort((d2, pi))
            ps = pi[order]
            lead = np.r_[True, ps[1:] != ps[:-1]]
            sel = order[lead]
            tgt = pi[sel]
            better = d2[sel] < best[tgt]
            t, s = tgt[better], sel[better]
            best[t] = d2[s]
            bface[t] = fi[s]
            breg[t] = reg[s]
            bq[t] = q[s]

        every = np.arange(n)
        small = [bk for bk in self.buckets if bk[1] is None]
        trees = sorted((bk for bk in self.buckets if bk[1] is not None), key=lambda bk: -len(bk[0]))
        for ids, *_ in small:
            for f in np.unique(ids):
                consider(every, np.full(n, f))
        if trees:
            # the biggest bucket gives every point a good upper bound from its k nearest pieces
            ids, tree, rho, lo, hi, plo, phi = trees[0]
            k = min(8, len(ids))
            dk, ix = tree.query(P, k=k)
            dk = dk.reshape(n, k)
            pi, pj = np.repeat(every, k), ix.reshape(-1)
            consider(pi, ids[pj])
            bad = np.nonzero(np.sqrt(best) > dk[:, -1] - rho)[0]
            todo = [(bad, trees[0])]
            # the others are searched within best + rho only, and only for points near their box
            for bk in trees[1:]:
                ids, tree, rho, lo, hi, plo, phi = bk
                gap = np.linalg.norm(np.maximum(np.maximum(lo - P, P - hi), 0.0), axis=1)
                todo.append((np.nonzero(gap <= np.sqrt(best) + rho)[0], bk))
            for pts_idx, (ids, tree, rho, lo, hi, plo, phi) in todo:
                if not len(pts_idx):
                    continue
                lists = tree.query_ball_point(P[pts_idx], np.sqrt(best[pts_idx]) + rho + 1e-9)
                counts = np.fromiter((len(x) for x in lists), np.int64, len(lists))
                if counts.sum():
                    flat = np.concatenate([np.asarray(x, np.int64) for x in lists if len(x)])
                    who = np.repeat(pts_idx, counts)
                    # a piece whose box is farther than the best distance cannot win
                    q = P[who]
                    lower = np.linalg.norm(np.maximum(np.maximum(plo[flat] - q, q - phi[flat]), 0.0), axis=1)
                    live = lower <= np.sqrt(best[who])
                    who, tri, lower = who[live], ids[flat[live]], lower[live]
                    # nearest box first; each round re-prunes the rest with the improved bound
                    for _ in range(6):
                        if not len(who):
                            break
                        order = np.lexsort((lower, who))
                        first = np.r_[True, who[order][1:] != who[order][:-1]]
                        pick = order[first]
                        consider(who[pick], tri[pick])
                        rest = np.ones(len(who), bool)
                        rest[pick] = False
                        rest &= lower <= np.sqrt(best[who])
                        who, tri, lower = who[rest], tri[rest], lower[rest]
                    if len(who):
                        consider(who, tri)
        pn = self.N[bface].copy()
        for r, k in ((1, 0), (2, 1), (3, 2)):
            m = breg == r
            pn[m] = self.VN[self.F[bface[m], k]]
        for r, k in ((4, 0), (5, 1), (6, 2)):
            m = breg == r
            pn[m] = self.EN[bface[m], k]
        sign = np.where(_dot(P - bq, pn) < 0, -1.0, 1.0)
        return sign * np.sqrt(best), bface

    def signed_distance(self, points, chunk=16384, workers=4):
        """Signed distance (positive outside) and nearest face for each point."""
        P = np.ascontiguousarray(points, dtype=np.float64).reshape(-1, 3)
        parts = [P[i : i + chunk] for i in range(0, len(P), chunk)]
        if len(parts) > 1 and workers > 1:
            with ThreadPoolExecutor(workers) as pool:
                out = list(pool.map(self._query_chunk, parts))
        else:
            out = [self._query_chunk(x) for x in parts]
        if not out:
            return np.zeros(0), np.zeros(0, np.int64)
        return np.concatenate([o[0] for o in out]), np.concatenate([o[1] for o in out])

    # --- samples
    def covering_bound(self):
        """Largest distance from a surface point to the nearest of the 6 quadrature samples."""
        a = np.linalg.norm(self.B - self.C, axis=1)
        b = np.linalg.norm(self.C - self.A, axis=1)
        c = np.linalg.norm(self.A - self.B, axis=1)
        long_edge = np.maximum(np.maximum(a, b), c)
        with np.errstate(all="ignore"):
            circum = a * b * c / (4.0 * self.area)
        acute = (a * a + b * b > c * c) & (b * b + c * c > a * a) & (a * a + c * c > b * b)
        cover = np.where(acute, circum, long_edge / 2.0)
        return float(0.5 * cover.max())

    def quadrature(self):
        """Vertices (weight 0) and edge midpoints (weight (A1+A2)/3): exact area for quadratics."""
        mid = 0.5 * (self.V[self.edge_ab[:, 0]] + self.V[self.edge_ab[:, 1]])
        w = (self.area[self.edge_f1] + self.area[self.edge_f2]) / 3.0
        pts = np.vstack([self.V, mid])
        weight = np.concatenate([np.zeros(len(self.V)), w])
        owner = np.concatenate([self.vertex_face, self.edge_f1])
        return pts, weight, owner

    def dense(self, spacing, cap=6_000_000):
        """Points on every face with spacing <= `spacing`. Returns points, owner face, weight, spacing used."""
        a = np.linalg.norm(self.B - self.C, axis=1)
        b = np.linalg.norm(self.C - self.A, axis=1)
        c = np.linalg.norm(self.A - self.B, axis=1)
        longest = np.maximum(np.maximum(a, b), c)
        while True:
            n = np.maximum(1, np.ceil(longest / spacing)).astype(np.int64)
            total = int(((n + 1) * (n + 2) // 2).sum())
            if total <= cap:
                break
            spacing *= math.sqrt(total / cap) * 1.02
        pts, owner, weight = [], [], []
        for k in np.unique(n):
            ids = np.nonzero(n == k)[0]
            i, j = np.meshgrid(np.arange(k + 1), np.arange(k + 1), indexing="ij")
            keep = (i + j) <= k
            u, v = (i[keep] / k), (j[keep] / k)
            w0 = 1.0 - u - v
            cnt = len(u)
            P = (
                self.A[ids][:, None, :] * w0[None, :, None]
                + self.B[ids][:, None, :] * u[None, :, None]
                + self.C[ids][:, None, :] * v[None, :, None]
            )
            pts.append(P.reshape(-1, 3))
            owner.append(np.repeat(ids, cnt))
            weight.append(np.repeat(self.area[ids] / cnt, cnt))
        return np.vstack(pts), np.concatenate(owner), np.concatenate(weight), float(spacing)


# ---------------------------------------------------------------------------- statistics
def _weighted_quantile(values, weights, q):
    if not len(values) or weights.sum() <= 0:
        return 0.0
    order = np.argsort(values)
    v, w = values[order], weights[order]
    cum = np.cumsum(w)
    return float(v[min(np.searchsorted(cum, q * cum[-1]), len(v) - 1)])


def _stats(dev, w, tol, extremes=None):
    """Statistics over samples. `dev` signed deviation, `w` area weights (0 for extreme-only samples)."""
    out = {}
    area = float(w.sum())
    if extremes is None:
        extremes = dev
    out["samples"] = int(len(dev))
    out["area_mm2"] = area
    if area <= 0:
        out.update(rms_mm=0.0, p95_abs_mm=0.0, area_outside_tolerance_mm2=0.0, area_outside_tolerance_percent=0.0,
                   excess_area_mm2=0.0, gouge_area_mm2=0.0, excess_volume_mm3=0.0, gouge_volume_mm3=0.0)
    else:
        out["rms_mm"] = float(math.sqrt((w * dev * dev).sum() / area))
        out["p95_abs_mm"] = _weighted_quantile(np.abs(dev), w, 0.95)
        outside = np.abs(dev) > tol
        out["area_outside_tolerance_mm2"] = float(w[outside].sum())
        out["area_outside_tolerance_percent"] = float(100.0 * w[outside].sum() / area)
        out["excess_area_mm2"] = float(w[dev > tol].sum())
        out["gouge_area_mm2"] = float(w[dev < -tol].sum())
        out["excess_volume_mm3"] = float((w * np.maximum(dev, 0.0)).sum())
        out["gouge_volume_mm3"] = float((w * np.maximum(-dev, 0.0)).sum())
    out["max_excess_mm"] = float(max(extremes.max(), 0.0)) if len(extremes) else 0.0
    out["max_gouge_mm"] = float(max(-extremes.min(), 0.0)) if len(extremes) else 0.0
    return out


def _direction(src, dst, sign, tol, x_limits, reach_face, refine, workers):
    """Deviation of src's surface samples against dst. sign +1: remaining->design, -1: design->remaining."""
    pts, weight, owner = src.quadrature()
    bound = src.covering_bound()
    if refine:
        dpts, downer, dweight, used = src.dense(refine)
        pts = np.vstack([src.V, dpts])
        weight = np.concatenate([np.zeros(len(src.V)), dweight])
        owner = np.concatenate([src.vertex_face, downer])
        bound = used / math.sqrt(3.0)
    dist, nearest = dst.signed_distance(pts, workers=workers)
    dev = sign * dist
    x = pts[:, 0]
    keep = np.ones(len(pts), bool)
    if x_limits[0] is not None:
        keep &= x >= x_limits[0]
    if x_limits[1] is not None:
        keep &= x <= x_limits[1]
    # reach label: of the design face that the sample lies on (design->remaining) or is nearest to
    if reach_face is None:
        label = None
    else:
        face = nearest if sign > 0 else owner
        label = reach_face[face]
    report = _stats(dev[keep], weight[keep], tol)
    excluded = ~keep
    report["excluded_by_x"] = {"samples": int(excluded.sum()), "area_mm2": float(weight[excluded].sum())}
    if label is not None:
        report["reachable"] = _stats(dev[keep & label], weight[keep & label], tol)
        report["unreachable"] = _stats(dev[keep & ~label], weight[keep & ~label], tol)
    # second-order residual along edges: how far the midpoint is from the mean of its two ends
    nv = len(src.V)
    mid = dev[nv : nv + len(src.edge_ab)] if not refine else None
    if mid is not None:
        ea = dev[src.edge_ab[:, 0]]
        eb = dev[src.edge_ab[:, 1]]
        ek = keep[nv : nv + len(src.edge_ab)] & keep[src.edge_ab[:, 0]] & keep[src.edge_ab[:, 1]]
        report["sampling_residual_mm"] = float(np.abs(mid - 0.5 * (ea + eb))[ek].max()) if ek.any() else 0.0
    report["sampling_bound_mm"] = float(bound)
    return report, dev[:nv], nearest[:nv] if sign > 0 else None


# ------------------------------------------------------------------------------- cutters
def cutter_profile(c, arc_deg=3.0):
    """Outline (rho, h) from the axis at the tip upward. Returns dict with polyline and zone per segment."""
    tip = c.get("tip") or "flat"
    R = float(c["diameter"]) / 2.0
    flute = float(c.get("flute") or c.get("length") or 2.0 * R)
    flute = max(flute, 1e-3)
    shank = c.get("shank")
    stick = c.get("stickout")
    pts = [(0.0, 0.0)]
    if tip == "flat":
        pts += [(R, 0.0)]
    elif tip in ("ball", "bull"):
        rc = R if tip == "ball" else float(c.get("corner_radius") or c.get("tip_radius") or 0.0)
        rc = min(max(rc, 0.0), R)
        if R - rc > 1e-12:
            pts += [(R - rc, 0.0)]
        if rc > 1e-12:
            for t in np.radians(np.linspace(0, 90, int(90 / arc_deg) + 1))[1:]:
                pts.append((R - rc + rc * math.sin(t), rc * (1 - math.cos(t))))
    elif tip in ("tapered_ball", "vee"):
        rt = float(c.get("tip_radius") or 0.0)
        half = math.radians(float(c.get("angle_deg") or 0.0))
        if not 0.0 < half < math.pi / 2:
            raise ValueError(f"cutter {c.get('number')}: {tip} needs angle_deg per side between 0 and 90")
        if rt > 1e-12:
            for t in np.radians(np.linspace(0, 90 - math.degrees(half), max(2, int((90 - math.degrees(half)) / arc_deg) + 1)))[1:]:
                pts.append((rt * math.sin(t), rt * (1 - math.cos(t))))
        r0, h0 = pts[-1]
        h_full = h0 + (R - r0) / math.tan(half)
        pts.append((R, h_full))
    else:
        raise ValueError(f"cutter {c.get('number')}: unknown tip {tip!r}")
    zone = [0] * (len(pts) - 1)
    if pts[-1][1] < flute:
        pts.append((R, flute))
        zone.append(0)
    else:  # cone/shape already reaches past the flute: cut at the flute
        while len(pts) > 2 and pts[-2][1] >= flute:
            pts.pop()
            zone.pop()
        r0, h0 = pts[-1]
        rp, hp = pts[-2] if len(pts) > 1 else (0.0, 0.0)
        s = (flute - hp) / (h0 - hp) if h0 > hp else 1.0
        pts[-1] = (rp + (r0 - rp) * s, flute)
    if stick and shank and float(stick) > flute:
        rs = float(shank) / 2.0
        if abs(rs - pts[-1][0]) > 1e-12:
            pts.append((rs, flute))
            zone.append(1)
        pts.append((rs, float(stick)))
        zone.append(1)
    poly = np.array(pts)
    return {"poly": poly, "zone": np.array(zone), "flute": flute, "radius": R, "tip": tip,
            "rho_max": float(poly[:, 0].max()), "height": float(poly[-1, 1])}


def _profile_contacts(prof, tilt):
    """Candidate contacts: (psi degrees, rho, h) from the cutting zone, sorted by psi."""
    poly, zone = prof["poly"], prof["zone"]
    rows = []
    for k in range(len(poly) - 1):
        if zone[k]:
            continue
        (r0, h0), (r1, h1) = poly[k], poly[k + 1]
        psi = math.degrees(math.atan2(h1 - h0, r1 - r0))
        if k == 0 and abs(h1 - h0) < 1e-12:
            rows.append((0.0, 0.0, 0.0))  # the flat bottom touches at the centre
        elif abs(psi - 90.0) < 1e-9:
            rows.append((90.0, 0.5 * (r0 + r1), min(0.5 * (h0 + h1), h0 + 3.0)))
        else:
            rows.append((psi, 0.5 * (r0 + r1), 0.5 * (h0 + h1)))
    rows.sort()
    return np.array(rows)


def _boundary_points(prof, per_quarter=6):
    """Points on the outline, (rho, h), for clearance tests."""
    poly = prof["poly"]
    out = []
    for k in range(len(poly) - 1):
        (r0, h0), (r1, h1) = poly[k], poly[k + 1]
        length = math.hypot(r1 - r0, h1 - h0)
        n = 1 if length < 0.6 else min(4, int(length / 0.6) + 1)
        for s in np.linspace(0.0, 1.0, n, endpoint=False):
            out.append((r0 + (r1 - r0) * s, h0 + (h1 - h0) * s))
    out.append(tuple(poly[-1]))
    # drop duplicated neighbours of the dense tip arc
    pts = np.array(out)
    keep = [0]
    for i in range(1, len(pts)):
        if np.linalg.norm(pts[i] - pts[keep[-1]]) > 0.35 * prof["radius"] / 2 or i == len(pts) - 1:
            keep.append(i)
    return pts[keep]


# ----------------------------------------------------------------------- reach (estimate)
class Voxels:
    """Signed distance of the design on a grid. Resolution voxel_mm; error about one voxel."""

    def __init__(self, design: Surface, voxel_mm=None, pad=None, max_voxels=12_000_000):
        lo, hi = design.bbox
        diag = float(np.linalg.norm(hi - lo))
        h = voxel_mm or max(0.1, min(0.5, diag / 250.0))
        while True:
            pad_mm = pad if pad is not None else 4 * h
            shape = np.ceil((hi - lo + 2 * pad_mm) / h).astype(int) + 1
            if int(np.prod(shape)) <= max_voxels:
                break
            h *= 1.1
        self.h, self.origin, self.shape = float(h), lo - pad_mm, shape
        pts, _, _, _ = design.dense(h / 2.0, cap=8_000_000)
        idx = np.floor((pts - self.origin) / h).astype(int)
        idx = np.clip(idx, 0, shape - 1)
        mask = np.zeros(shape, bool)
        mask[idx[:, 0], idx[:, 1], idx[:, 2]] = True
        filled = ndimage.binary_fill_holes(mask)
        dist = ndimage.distance_transform_edt(~mask, sampling=h)
        dist[filled & ~mask] *= -1.0
        self.sdf = dist.astype(np.float32)
        self.far = float(pad_mm)

    def at(self, points):
        g = (np.asarray(points) - self.origin) / self.h - 0.5
        return ndimage.map_coordinates(self.sdf, g.T, order=1, mode="constant", cval=self.far, prefilter=False)


def _rot_u(a_deg):
    r = np.radians(a_deg)
    return np.stack([np.zeros_like(r), np.sin(r), np.cos(r)], axis=-1)


def reach(design: Surface, cutters, mode="rotary", voxel_mm=None, a_step=15.0, tilt_deg=2.0, max_faces=None):
    """Per design face: can any cutter touch it? Returns (bool array, info). An estimate."""
    vox = Voxels(design, voxel_mm)
    N, C = design.N, design.centroid
    m = len(N)
    ok = np.zeros(m, bool)
    by_cutter = {}
    clear_tol = 1.5 * vox.h
    base = np.degrees(np.arctan2(N[:, 1], N[:, 2]))
    steps = [0] if mode == "planar" else [0] + [s * k for k in range(1, int(90 // a_step) + 1) for s in (1, -1)]
    for cutter in cutters:
        prof = cutter_profile(cutter)
        contacts = _profile_contacts(prof, tilt_deg)
        psi = contacts[:, 0]
        boundary = _boundary_points(prof)
        phis = np.radians(np.arange(0, 360, 60))
        # tool-frame offsets of the boundary points: (rho cos, h, rho sin) as (e1, u, e2) coefficients
        coef = np.array([(r * math.cos(p), h, r * math.sin(p)) for r, h in boundary for p in (phis if r > 1e-9 else [0.0])])
        done = np.zeros(m, bool)
        for step in steps:
            todo = np.nonzero(~done)[0]
            if not len(todo):
                break
            a = np.zeros(len(todo)) if mode == "planar" else base[todo] + step
            u = _rot_u(a) if mode != "planar" else np.tile([0.0, 0.0, 1.0], (len(todo), 1))
            n = N[todo]
            cos_t = np.clip(_dot(n, u), -1.0, 1.0)
            theta = np.degrees(np.arccos(cos_t))
            i = np.clip(np.searchsorted(psi, theta), 1, len(psi)) if len(psi) > 1 else np.ones(len(todo), int)
            if len(psi) > 1:
                lo_i, hi_i = i - 1, np.minimum(i, len(psi) - 1)
                pick = np.where(np.abs(psi[lo_i] - theta) <= np.abs(psi[hi_i] - theta), lo_i, hi_i)
            else:
                pick = np.zeros(len(todo), int)
            gap = np.abs(psi[pick] - theta)
            admissible = gap <= max(tilt_deg, 1.0)
            if not admissible.any():
                continue
            sel = np.nonzero(admissible)[0]
            todo_s, u_s, n_s, pick_s = todo[sel], u[sel], n[sel], pick[sel]
            rho_c, h_c = contacts[pick_s, 1], contacts[pick_s, 2]
            perp = n_s - (_dot(n_s, u_s))[:, None] * u_s
            norm = np.linalg.norm(perp, axis=1)
            e_dir = np.where(norm[:, None] > 1e-9, -perp / np.maximum(norm, 1e-12)[:, None], 0.0)
            origin = C[todo_s] - u_s * h_c[:, None] - e_dir * rho_c[:, None]
            e1 = np.tile([1.0, 0.0, 0.0], (len(sel), 1))
            e2 = np.cross(u_s, e1)
            good = np.ones(len(sel), bool)
            for s0 in range(0, len(sel), 4000):
                sl = slice(s0, s0 + 4000)
                P = (origin[sl, None, :] + coef[None, :, 0:1] * e1[sl, None, :]
                     + coef[None, :, 1:2] * u_s[sl, None, :] + coef[None, :, 2:3] * e2[sl, None, :])
                v = vox.at(P.reshape(-1, 3)).reshape(P.shape[:2])
                good[sl] = (v >= -clear_tol).all(axis=1)
            done[todo_s[good]] = True
        by_cutter[str(cutter.get("number", len(by_cutter)))] = float(design.area[done].sum())
        ok |= done
    info = {
        "method": "tip-shape normal window + voxel clearance of the design alone",
        "voxel_mm": vox.h,
        "tilt_window_deg": tilt_deg,
        "a_step_deg": None if mode == "planar" else a_step,
        "reachable_area_by_cutter_mm2": by_cutter,
        "note": REACH_NOTE,
    }
    return ok, info


# ----------------------------------------------------------------------------- the report
def check_part(design, remaining, cutters=None, mode="rotary", stock=None, tolerance=0.05,
               x_min=None, x_max=None, refine_mm=None, voxel_mm=None, workers=4):
    """Compare a remaining mesh with the design. Returns (report, arrays).

    arrays: remaining_vertices (signed deviation per vertex of the remaining mesh, input order),
    design_vertices (same for the design mesh, positive is excess)."""
    if mode not in ("rotary", "planar"):
        raise ValueError("mode must be rotary or planar")
    if not tolerance > 0:
        raise ValueError("tolerance must be positive")
    D = design if isinstance(design, Surface) else Surface(*load_mesh(design), name="design")
    R = remaining if isinstance(remaining, Surface) else Surface(*load_mesh(remaining), name="remaining")
    limits = (x_min, x_max)
    reach_face = None
    reach_info = None
    if cutters:
        reach_face, reach_info = reach(D, cutters, mode, voxel_mm)
    rem_to_design, rem_vertex, rem_face = _direction(R, D, +1, tolerance, limits, reach_face, refine_mm, workers)
    design_to_rem, des_vertex, _ = _direction(D, R, -1, tolerance, limits, reach_face, refine_mm, workers)
    rem_vertex_all = rem_vertex[R.vmap]
    des_vertex_all = des_vertex[D.vmap]
    summary = {
        "rms_mm": max(rem_to_design["rms_mm"], design_to_rem["rms_mm"]),
        "p95_abs_mm": max(rem_to_design["p95_abs_mm"], design_to_rem["p95_abs_mm"]),
        "max_excess_mm": max(rem_to_design["max_excess_mm"], design_to_rem["max_excess_mm"]),
        "max_gouge_mm": max(rem_to_design["max_gouge_mm"], design_to_rem["max_gouge_mm"]),
        "area_outside_tolerance_mm2": rem_to_design["area_outside_tolerance_mm2"],
        "area_outside_tolerance_percent": rem_to_design["area_outside_tolerance_percent"],
        "excess_volume_mm3": rem_to_design["excess_volume_mm3"],
        "gouge_volume_mm3": rem_to_design["gouge_volume_mm3"],
        "basis": "worst of the two directions; areas and volumes from remaining->design",
    }
    in_stock = None
    if stock is not None:
        s = [float(v) for v in stock]
        lo, hi = np.array(s[:3]), np.array(s[3:6])
        in_stock = bool((D.bbox[0] >= lo - 1e-6).all() and (D.bbox[1] <= hi + 1e-6).all())
    report = {
        "tool": "tests/part_check.py",
        "mode": mode,
        "tolerance_mm": tolerance,
        "stock": None if stock is None else [float(v) for v in stock],
        "design_inside_stock": in_stock,
        "x_limits_mm": {"min": x_min, "max": x_max,
                        "note": "Only these explicit limits exclude surface from the statistics."},
        "sign": "positive = excess (material outside the design), negative = gouge",
        "design": {"triangles": int(len(D.F)), "vertices": int(len(D.V)), "volume_mm3": D.volume,
                   "area_mm2": float(D.area.sum()), "degenerate_faces_dropped": D.dropped},
        "remaining": {"triangles": int(len(R.F)), "vertices": int(len(R.V)), "volume_mm3": R.volume,
                      "area_mm2": float(R.area.sum()), "degenerate_faces_dropped": R.dropped},
        "summary": summary,
        "remaining_to_design": rem_to_design,
        "design_to_remaining": design_to_rem,
        "reach": reach_info,
        "measuring_error_mm": {
            "distance_engine": 1e-9,
            "sampling_bound_rigorous": max(rem_to_design["sampling_bound_mm"], design_to_rem["sampling_bound_mm"]),
            "sampling_residual_estimate": max(rem_to_design.get("sampling_residual_mm", 0.0),
                                              design_to_rem.get("sampling_residual_mm", 0.0)),
            "note": "Extremes are taken at samples. A peak between samples can be larger by at most the "
                    "rigorous bound; the residual is the practical estimate. Pass refine_mm to sample denser.",
        },
        "limitations": [
            "Deviation is the distance to the nearest surface; volumes integrate it over the surface (estimate).",
            "A distance can exceed the machining error where the part has thin walls closer than the deviation.",
            *( [REACH_NOTE] if cutters else ["No cutters given: no reachable / unreachable split."] ),
            "Nothing here authorizes machining.",
        ],
    }
    return report, {"remaining_vertices": rem_vertex_all, "design_vertices": des_vertex_all}


def check(design, remaining, tolerance_mm=0.05, **kw):
    """Adapter for one comparison: flat numbers plus the full report."""
    report, arrays = check_part(design, remaining, tolerance=tolerance_mm, **kw)
    s = report["summary"]
    return {**s, "rms": s["rms_mm"], "p95": s["p95_abs_mm"], "max_excess": s["max_excess_mm"],
            "max_gouge": s["max_gouge_mm"], "report": report}


# ---------------------------------------------------------------------- NC check (gouge)
TOOL_WORD = re.compile(r"(?<![A-Z])T\s*0*(\d+)")
CHANGE_WORD = re.compile(r"(?<![A-Z])M\s*0*6(?!\d)")


def tools_by_line(source: str) -> dict[int, int | None]:
    """Active tool number at each 1-based line: T selects, M6 makes it active."""
    pending = active = None
    out = {}
    for no, raw in enumerate(source.splitlines(), 1):
        text = re.sub(r"\([^)]*\)", "", raw.split(";")[0]).upper()
        for m in TOOL_WORD.finditer(text):
            pending = int(m.group(1))
        if CHANGE_WORD.search(text) and pending is not None:
            active = pending
        out[no] = active
    return out


def poses_from_moves(moves):
    """Complete (X, Y, Z, A) end pose of each move (the review moves are modal)."""
    pose = {"X": 0.0, "Y": 0.0, "Z": 0.0, "A": 0.0}
    out = []
    for i, mv in enumerate(moves):
        start = dict(pose)
        pose.update({k: float(v) for k, v in mv["end"].items() if k in pose})
        # the pose before the first move is unknown: do not invent a path from the origin
        out.append((dict(pose) if i == 0 else start, dict(pose)))
    return out


def _dense_path(moves, step_mm, rapid_step_mm, a_equiv_mm):
    """Sample every move. Returns arrays pos (n,4), move index (n,)."""
    ends = poses_from_moves(moves)
    P, M = [], []
    for i, (mv, (s, e)) in enumerate(zip(moves, ends)):
        if mv.get("path"):
            line = [(s["X"], s["Y"], s["Z"])] + [(p.get("X", e["X"]), p.get("Y", e["Y"]), p.get("Z", e["Z"])) for p in mv["path"]]
            line = np.array(line)
            fr = np.linspace(0, 1, len(line))
            a_of = lambda t: s["A"] + (e["A"] - s["A"]) * t
        else:
            line = np.array([(s["X"], s["Y"], s["Z"]), (e["X"], e["Y"], e["Z"])])
            fr = np.array([0.0, 1.0])
            a_of = lambda t: s["A"] + (e["A"] - s["A"]) * t
        seg = np.linalg.norm(np.diff(line, axis=0), axis=1)
        da = abs(e["A"] - s["A"]) * math.pi / 180.0 * a_equiv_mm
        total = seg.sum() + da
        h = rapid_step_mm if mv.get("rapid") else step_mm
        n = max(1, int(math.ceil(total / h)))
        t = np.linspace(0.0, 1.0, n + 1)
        if len(seg) == 1:
            xyz = line[0] + (line[1] - line[0]) * t[:, None]
        else:
            cum = np.r_[0.0, np.cumsum(seg)]
            along = t * cum[-1]
            xyz = np.stack([np.interp(along, cum, line[:, k]) for k in range(3)], axis=1)
        pos = np.column_stack([xyz, a_of(t)])
        P.append(pos if i == 0 else pos[1:])
        M.append(np.full(len(P[-1]), i))
    return np.vstack(P), np.concatenate(M)


def _boundary_depth(rho, h, poly):
    """Distance from (rho, h) to the outline polyline (2D)."""
    best = np.full(len(rho), np.inf)
    for k in range(len(poly) - 1):
        p0, p1 = poly[k], poly[k + 1]
        d = p1 - p0
        L2 = float(d @ d)
        if L2 < 1e-24:
            continue
        t = np.clip(((rho - p0[0]) * d[0] + (h - p0[1]) * d[1]) / L2, 0.0, 1.0)
        dist = np.hypot(rho - (p0[0] + t * d[0]), h - (p0[1] + t * d[1]))
        best = np.minimum(best, dist)
    return best


def _cover(prof):
    """Spheres centred on the axis whose union holds the cutter: [(height of centre, radius)].

    The outline is cut into chunks. Each sphere is the smallest axis-centred ball that holds a chunk
    and the axis between its ends; the solid of the chunk lies in the hull of those points."""
    limit = max(0.75 * prof["rho_max"], 0.2)
    rows = [prof["poly"][0]]
    for a, b in zip(prof["poly"][:-1], prof["poly"][1:]):
        n = max(1, int(math.ceil(float(np.hypot(*(b - a))) / limit)))
        rows += [a + (b - a) * (i / n) for i in range(1, n + 1)]
    poly = np.array(rows)
    out, start, run = [], 0, 0.0
    for k in range(1, len(poly) + 1):
        if k < len(poly):
            run += float(np.hypot(*(poly[k] - poly[k - 1])))
            if run < limit:
                continue
        chunk = poly[start : k + 1]
        if len(chunk) >= 2:
            h0, h1 = float(chunk[:, 1].min()), float(chunk[:, 1].max())
            lo_h, hi_h = h0, h1
            for _ in range(60):
                m1, m2 = lo_h + (hi_h - lo_h) / 3.0, hi_h - (hi_h - lo_h) / 3.0
                f1 = np.hypot(chunk[:, 0], chunk[:, 1] - m1).max()
                f2 = np.hypot(chunk[:, 0], chunk[:, 1] - m2).max()
                if f1 < f2:
                    hi_h = m2
                else:
                    lo_h = m1
            hc = 0.5 * (lo_h + hi_h)
            radius = max(float(np.hypot(chunk[:, 0], chunk[:, 1] - hc).max()), 0.5 * (h1 - h0))
            out.append((hc, radius + 1e-6))
        start, run = k, 0.0
    return out


def _pairs(tree, O, U, pieces, extra):
    """Design points near the cutter at each pose: (sample, point) pairs from the cover spheres."""
    ps, pp = [], []
    for h_mid, radius in pieces:
        found = tree.query_ball_point(O + U * h_mid, radius + extra)
        counts = np.fromiter((len(x) for x in found), np.int64, len(found))
        if counts.sum():
            ps.append(np.repeat(np.arange(len(O)), counts))
            pp.append(np.concatenate([np.asarray(x, np.int64) for x in found if len(x)]))
    if not ps:
        return None, None, O, U
    return np.concatenate(ps), np.concatenate(pp), O, U


def check_nc(design, source, cutters, moves=None, tolerance=0.02, step_mm=0.1, design_spacing_mm=0.1,
             rapid_step_mm=1.0, offset=(0.0, 0.0, 0.0), top=20, cfg=None):
    """Cutter shape against the design along the posted path. Returns a report. Needs no stock engine.

    `moves` default to mill-review's moves of `source` (tests.core.review). Tool numbers come from
    T and M6 lines. gouge_mm is how far a design surface point is inside the cutter, worst per line."""
    D = design if isinstance(design, Surface) else Surface(*load_mesh(design), name="design")
    if moves is None:
        from tests.core import review

        rep = review(source, cfg or {})
        moves = rep["moves"]
    by_number = {}
    for c in cutters:
        fine = cutter_profile(c, arc_deg=0.5)
        coarse = cutter_profile(c, arc_deg=6.0)
        fine["coarse"] = coarse["poly"]
        fine["coarse_sag"] = fine["rho_max"] * (1.0 - math.cos(math.radians(3.0)))
        by_number[int(c["number"])] = (c, fine)
    tool_of = tools_by_line(source)
    dpts, _, _, used = D.dense(design_spacing_mm, cap=4_000_000)
    tree = cKDTree(dpts)
    coarse_spacing = max(0.25, 5.0 * used)
    coarse_pts, _, _, coarse_spacing = D.dense(coarse_spacing, cap=1_000_000)
    coarse_tree = cKDTree(coarse_pts)
    r_part = float(np.linalg.norm(np.maximum(np.abs(D.bbox[0][1:]), np.abs(D.bbox[1][1:]))))
    pos, mi = _dense_path(moves, step_mm, rapid_step_mm, max(r_part, 1e-6))
    lines = np.array([moves[i]["line"] for i in mi])
    tools = np.array([(-1 if tool_of.get(int(l)) is None else tool_of[int(l)]) for l in lines])
    rapid = np.array([bool(moves[i].get("rapid")) for i in mi])
    off = np.asarray(offset, float)
    a = np.radians(pos[:, 3])
    s, c = np.sin(a), np.cos(a)
    p = pos[:, :3] - off
    mat = np.column_stack([p[:, 0], p[:, 1] * c + p[:, 2] * s, p[:, 2] * c - p[:, 1] * s])
    u = np.column_stack([np.zeros(len(a)), s, c])
    gouge = np.zeros(len(pos))
    shank = np.zeros(len(pos))
    missing = sorted({int(t) for t in np.unique(tools) if t >= 0 and t not in by_number})
    lo, hi = D.bbox
    for number, (cut, prof) in by_number.items():
        sel = np.nonzero(tools == number)[0]
        if not len(sel):
            continue
        rmax = prof["rho_max"]
        H = prof["height"]
        pieces = _cover(prof)
        # cheap prefilter: tool axis segment bbox vs design bbox
        tip = mat[sel]
        top_pt = tip + u[sel] * H
        seg_lo = np.minimum(tip, top_pt) - rmax
        seg_hi = np.maximum(tip, top_pt) + rmax
        close = ((seg_hi >= lo) & (seg_lo <= hi)).all(axis=1)
        sel = sel[close]
        if not len(sel):
            continue
        poly, zone = prof["poly"], prof["zone"]
        flute = prof["flute"]
        # stage 1: a coarse design lattice finds the samples where the cutter is at most `margin` from
        # the design. Every fine point lies within margin of a coarse point, so nothing is missed.
        margin = coarse_spacing
        touching = np.zeros(len(sel), bool)
        for s0 in range(0, len(sel), 20000):
            idx = np.arange(s0, min(s0 + 20000, len(sel)))
            ps, pp, O, U = _pairs(coarse_tree, mat[sel[idx]], u[sel[idx]], pieces, margin)
            if ps is None:
                continue
            d = coarse_pts[pp] - O[ps]
            hh = _dot(d, U[ps])
            rr = np.linalg.norm(d - hh[:, None] * U[ps], axis=1)
            near = (hh >= -margin) & (hh <= H + margin) & (rr <= np.interp(hh, poly[:, 1], poly[:, 0]) + margin)
            touching[idx[np.unique(ps[near])]] = True
        sel = sel[touching]
        for s0 in range(0, len(sel), 4000):
            idx = sel[s0 : s0 + 4000]
            ps, pp, O, U = _pairs(tree, mat[idx], u[idx], pieces, 0.0)
            if ps is None:
                continue
            d = dpts[pp] - O[ps]
            hh = _dot(d, U[ps])
            rr = np.linalg.norm(d - hh[:, None] * U[ps], axis=1)
            inside = (hh >= 0.0) & (hh <= H) & (rr <= np.interp(hh, poly[:, 1], poly[:, 0]) + 1e-12)
            if not inside.any():
                continue
            r_in, h_in, s_in = rr[inside], hh[inside], ps[inside]
            # rank by a coarse outline first; the fine outline only for points that can still be the worst
            rough = _boundary_depth(r_in, h_in, prof["coarse"])
            peak = np.zeros(len(idx))
            np.maximum.at(peak, s_in, rough)
            keep = rough >= peak[s_in] - 2.0 * prof["coarse_sag"] - 1e-9
            r_in, h_in, s_in = r_in[keep], h_in[keep], s_in[keep]
            depth = _boundary_depth(r_in, h_in, poly)
            zone_hit = h_in > flute + 1e-9
            sample = idx[s_in]
            np.maximum.at(gouge, sample[~zone_hit], depth[~zone_hit])
            np.maximum.at(shank, sample[zone_hit], depth[zone_hit])
    # worst per (tool, line)
    rows = {}
    for kind, arr in (("gouge", gouge), ("shank", shank)):
        hit = np.nonzero(arr > 0)[0]
        for i in hit:
            key = (int(tools[i]), int(lines[i]))
            row = rows.setdefault(key, {"tool": key[0], "line": key[1], "gouge_mm": 0.0, "shank_mm": 0.0,
                                        "rapid": bool(rapid[i]), "pose": None})
            field = "gouge_mm" if kind == "gouge" else "shank_mm"
            if arr[i] > row[field]:
                row[field] = float(arr[i])
                if kind == "gouge" or row["pose"] is None:
                    row["pose"] = {k: float(v) for k, v in zip("XYZA", pos[i])}
    ordered = sorted(rows.values(), key=lambda r: -max(r["gouge_mm"], r["shank_mm"]))
    worst = {}
    for r in ordered:
        w = worst.setdefault(str(r["tool"]), {"tool": r["tool"], "gouge_mm": 0.0, "line": None, "shank_mm": 0.0,
                                              "shank_line": None})
        if r["gouge_mm"] > w["gouge_mm"]:
            w["gouge_mm"], w["line"], w["pose"] = r["gouge_mm"], r["line"], r["pose"]
        if r["shank_mm"] > w["shank_mm"]:
            w["shank_mm"], w["shank_line"] = r["shank_mm"], r["line"]
    over = [r for r in ordered if r["gouge_mm"] > tolerance or r["shank_mm"] > tolerance]
    smallest = min((p[1]["radius"] if p[1]["tip"] in ("ball", "bull") else p[1]["rho_max"]) for p in by_number.values()) \
        if by_number else 1.0
    return {
        "tool": "tests/part_check.py nc",
        "tolerance_mm": tolerance,
        "samples": int(len(pos)),
        "step_mm": step_mm,
        "rapid_step_mm": rapid_step_mm,
        "design_spacing_mm": used,
        "coarse_spacing_mm": coarse_spacing,
        "tools_without_cutter": missing,
        "samples_without_tool": int((tools < 0).sum()),
        "worst_per_tool": worst,
        "lines_over_tolerance": over[:top],
        "lines_over_tolerance_count": len(over),
        "max_gouge_mm": float(gouge.max()) if len(gouge) else 0.0,
        "max_shank_mm": float(shank.max()) if len(shank) else 0.0,
        "measuring_error_mm": {
            "design_sampling_under_read": (used / math.sqrt(2)) ** 2 / (2.0 * max(smallest, 1e-6)),
            "path_sampling_under_read": step_mm**2 / (8.0 * max(smallest, 1e-6)),
            "note": "Upper bounds for a round tip of the smallest tool radius; flat faces read exactly.",
        },
        "limitations": [
            "Tool tip is the programmed Z (no length offset is applied). Holder and fixtures are not modelled.",
            "The pose before the first move is unknown, so only the first move's end point is checked. Axes never programmed stay at 0.",
            "gouge_mm is how deep design surface lies inside the cutter; shank_mm is the same above the flutes.",
            "Rapid moves are sampled at rapid_step_mm. Nothing here authorizes machining.",
        ],
    }


# ------------------------------------------------------------------------------------ CLI
def _json_default(o):
    if isinstance(o, (np.floating, np.integer)):
        return o.item()
    if isinstance(o, np.ndarray):
        return o.tolist()
    raise TypeError(type(o))


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    d = sub.add_parser("deviation", help="remaining mesh against the design")
    d.add_argument("--design", required=True)
    d.add_argument("--remaining", required=True)
    d.add_argument("--cutters", help="JSON list of cutters")
    d.add_argument("--mode", default="rotary", choices=("rotary", "planar"))
    d.add_argument("--stock", type=float, nargs=6)
    d.add_argument("--tolerance", type=float, default=0.05)
    d.add_argument("--x-min", type=float)
    d.add_argument("--x-max", type=float)
    d.add_argument("--refine", type=float)
    d.add_argument("--out", help="report JSON (default stdout)")
    d.add_argument("--deviation", help="per-vertex deviation of the remaining mesh (.npy or .json)")
    n = sub.add_parser("nc", help="posted NC against the design")
    n.add_argument("--design", required=True)
    n.add_argument("--nc", required=True)
    n.add_argument("--cutters", required=True)
    n.add_argument("--tolerance", type=float, default=0.02)
    n.add_argument("--step", type=float, default=0.1)
    n.add_argument("--out")
    args = ap.parse_args(argv)
    cutters = json.loads(Path(args.cutters).read_text()) if args.cutters else None
    if args.cmd == "deviation":
        report, arrays = check_part(args.design, args.remaining, cutters, args.mode, args.stock, args.tolerance,
                                    args.x_min, args.x_max, args.refine)
        if args.deviation:
            if args.deviation.endswith(".json"):
                Path(args.deviation).write_text(json.dumps(arrays["remaining_vertices"].tolist()))
            else:
                np.save(args.deviation, arrays["remaining_vertices"].astype(np.float32))
    else:
        report = check_nc(args.design, Path(args.nc).read_text(), cutters, tolerance=args.tolerance, step_mm=args.step)
    text = json.dumps(report, indent=2, default=_json_default)
    if args.out:
        Path(args.out).write_text(text)
    else:
        print(text)
    return 0


if __name__ == "__main__":
    sys.exit(main())
