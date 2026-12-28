// Soft shapes: a solid is a function of a point, below zero inside it, and its skin is drawn where the function is zero.
// Roundings, hollows and parts that flow into each other cost nothing extra. Illustrative, never authorizes machining.
const { min, max, abs, hypot, sqrt } = Math;

// Both, or one of two, with a rounding of radius r where they meet.
export const both = (a, b, r = 0) => (r ? min(max(a, b), -r) + sqrt(max(a + r, 0) ** 2 + max(b + r, 0) ** 2) : max(a, b));
export const either = (a, b, r = 0) => -both(-a, -b, r);
export const cut = (a, b, r = 0) => both(a, -b, r);
export const box = (x, y, z, a, b, c, r = 0) => {
  const p = abs(x) - a + r, q = abs(y) - b + r, s = abs(z) - c + r;
  return sqrt(max(p, 0) ** 2 + max(q, 0) ** 2 + max(s, 0) ** 2) + min(max(p, q, s), 0) - r;
};
// a convex polygon, anticlockwise, with its corners rounded; it keeps its sides
export function plate(points, r) {
  const lines = points.map(([x, y], i) => {
    const [u, v] = points[(i + 1) % points.length], l = hypot(u - x, v - y), n = [(v - y) / l, (x - u) / l];
    return [...n, n[0] * x + n[1] * y - r];
  });
  const inner = lines.map(([a, b, c], i) => { // corners of the polygon moved in by r
    const [d, e, f] = lines[(i + lines.length - 1) % lines.length], q = a * e - b * d;
    return [(c * e - b * f) / q, (a * f - c * d) / q];
  });
  const n = lines.length, A = lines.map((l) => l[0]), B = lines.map((l) => l[1]), C = lines.map((l) => l[2]), X = inner.map((p) => p[0]), Y = inner.map((p) => p[1]);
  return (x, y) => {
    let inside = -1e9, away = 1e18;
    for (let i = 0; i < n; i++) { const v = A[i] * x + B[i] * y - C[i]; if (v > inside) inside = v; }
    if (inside <= 0) return inside - r;
    for (let i = 0; i < n; i++) {
      const k = i + 1 === n ? 0 : i + 1, ex = X[k] - X[i], ey = Y[k] - Y[i], px = x - X[i], py = y - Y[i];
      const t = min(1, max(0, (px * ex + py * ey) / (ex * ex + ey * ey))), u = px - t * ex, v = py - t * ey, l = u * u + v * v;
      if (l < away) away = l;
    }
    return sqrt(away) - r;
  };
}

// The skin of `solid` within [x0, y0, z0, x1, y1, z1], in cells of `step` mm. look(x, y, z) is false where nobody sees it:
// no skin is made there. With `shade` it gives the colour [r, g, b] of the point.
export function skin(T, solid, [x0, y0, z0, x1, y1, z1], step, look = () => true, shade = false) {
  const nx = Math.ceil((x1 - x0) / step) + 1, ny = Math.ceil((y1 - y0) / step) + 1, nz = Math.ceil((z1 - z0) / step) + 1;
  const d = new Float32Array(nx * ny * nz).fill(1), at = (i, j, k) => i + nx * (j + ny * k), B = 3, far = B * step * 0.5 * sqrt(3) * 1.15 + step;
  const near = [];
  // only blocks that the skin can pass are worked out
  for (let k = 0; k < nz; k += B) for (let j = 0; j < ny; j += B) for (let i = 0; i < nx; i += B) {
    const v = solid(x0 + (i + B / 2) * step, y0 + (j + B / 2) * step, z0 + (k + B / 2) * step), skip = abs(v) > far;
    if (!skip) near.push([i, j, k]);
    for (let c = k; c < min(nz, k + B); c++) for (let b = j; b < min(ny, j + B); b++) for (let a = i; a < min(nx, i + B); a++)
      d[at(a, b, c)] = skip ? v : solid(x0 + a * step, y0 + b * step, z0 + c * step);
  }
  const position = [], normal = [], color = [], index = [], point = new Int32Array(nx * ny * nz).fill(-1), e = step * 0.2;
  const cells = [];
  for (const [i0, j0, k0] of near) for (let k = max(0, k0 - 1); k < min(nz - 1, k0 + B); k++) for (let j = max(0, j0 - 1); j < min(ny - 1, j0 + B); j++) for (let i = max(0, i0 - 1); i < min(nx - 1, i0 + B); i++) {
    const c = at(i, j, k);
    if (point[c] !== -1) continue;
    let n = 0, px = 0, py = 0, pz = 0;
    for (let m = 0; m < 3; m++) for (let u = 0; u < 2; u++) for (let v = 0; v < 2; v++) {
      const s = m === 0 ? [0, u, v] : m === 1 ? [u, 0, v] : [u, v, 0], q = [...s];
      q[m] = 1;
      const a = d[at(i + s[0], j + s[1], k + s[2])], b = d[at(i + q[0], j + q[1], k + q[2])];
      if (a < 0 === b < 0) continue;
      const t = a / (a - b);
      px += s[0] + (m === 0 ? t : 0); py += s[1] + (m === 1 ? t : 0); pz += s[2] + (m === 2 ? t : 0); n++;
    }
    if (!n) { point[c] = -2; continue; }
    let x = x0 + (i + px / n) * step, y = y0 + (j + py / n) * step, z = z0 + (k + pz / n) * step;
    const tone = look(x, y, z);
    if (!tone) { point[c] = -2; continue; }
    const off = solid(x, y, z);
    let gx = solid(x + e, y, z) - off, gy = solid(x, y + e, z) - off, gz = solid(x, y, z + e) - off;
    const l = hypot(gx, gy, gz) || 1;
    gx /= l; gy /= l; gz /= l;
    if (abs(off) < step) { x -= gx * off; y -= gy * off; z -= gz * off; } // onto the skin itself
    point[c] = position.length / 3;
    position.push(x, y, z); normal.push(gx, gy, gz);
    if (shade) color.push(...tone);
    cells.push([i, j, k]);
  }
  for (const [i, j, k] of cells) for (let m = 0; m < 3; m++) {
    const u = (m + 1) % 3, v = (m + 2) % 3, q = [i, j, k];
    if (!q[u] || !q[v] || point[at(i, j, k)] < 0) continue;
    const far1 = [...q]; far1[m]++;
    const a = d[at(i, j, k)] < 0;
    if (a === d[at(...far1)] < 0) continue;
    const b = [...q], c = [...q], f = [...q]; b[u]--; c[u]--; c[v]--; f[v]--;
    const s = [q, b, c, f].map((r) => point[at(...r)]);
    if (s.some((r) => r < 0)) continue;
    index.push(...(a ? [s[0], s[1], s[2], s[0], s[2], s[3]] : [s[0], s[2], s[1], s[0], s[3], s[2]]));
  }
  const g = new T.BufferGeometry();
  g.setAttribute("position", new T.Float32BufferAttribute(position, 3));
  g.setAttribute("normal", new T.Float32BufferAttribute(normal, 3));
  if (shade) g.setAttribute("color", new T.Float32BufferAttribute(color, 3));
  g.setIndex(index);
  return g;
}
