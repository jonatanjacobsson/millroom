// Geometry for the local linear-motion report. No network or controller access.
export function segments(report) {
  const paths = [];
  let previous = null,
    angle = 0;
  for (const { line, rapid, feed, inverse, end, diameter, tool, path } of report.moves) {
    const next = ["X", "Y", "Z"].map((axis) => end?.[axis]);
    if (!next.every(Number.isFinite)) {
      previous = null;
      continue;
    }
    const points = Array.isArray(path) && path.length
      ? path.map((p) => ["X", "Y", "Z"].map((axis) => p?.[axis]))
      : [next];
    if (points.some((p) => !p.every(Number.isFinite))) {
      previous = null;
      continue;
    }
    if (previous) {
      let from = previous;
      for (const to of points) {
        paths.push({
          line,
          rapid,
          feed,
          ...(inverse && { inverse, share: 1 / points.length }), // F is one over minutes for the whole block
          diameter,
          ...(tool != null && { tool }), // the number of the cutter, when the program changes it
          from,
          to,
          a0: angle,
          a1: end.A ?? 0,
        });
        from = to;
      }
    }
    angle = end.A ?? 0;
    previous = next;
  }
  return paths;
}

export function project(report, plane = "XY") {
  if (!["XY", "XZ", "YZ"].includes(plane))
    throw new RangeError("Unknown plane");
  const indices = [...plane].map((axis) => "XYZ".indexOf(axis));
  const flatten = (point) => indices.map((i) => point[i]);
  return {
    plane,
    status: report.status,
    errors: report.errors,
    missing: report.missing,
    limitations: report.limitations,
    sha256: report.sha256,
    paths: segments(report).map(({ from, to, ...move }) => ({
      ...move,
      from: flatten(from),
      to: flatten(to),
      z: to[2],
    })),
  };
}

// Draw in a Canvas 2D context. Caller supplies viewport transform in pixels/mm.
export function draw(ctx, view, { x, y, scale }) {
  if (![x, y, scale].every(Number.isFinite) || scale <= 0)
    throw new RangeError("Invalid viewport");
  ctx.save();
  try {
    for (const { from, to, rapid } of view.paths) {
      const px = x + to[0] * scale,
        py = y - to[1] * scale;
      ctx.strokeStyle = rapid ? "#c45500" : "#1057aa";
      ctx.setLineDash(rapid ? [5, 4] : []);
      ctx.beginPath();
      if (from[0] === to[0] && from[1] === to[1]) {
        ctx.arc(px, py, 3, 0, Math.PI * 2);
      } else {
        ctx.moveTo(x + from[0] * scale, y - from[1] * scale);
        ctx.lineTo(px, py);
      }
      ctx.stroke();
    }
  } finally {
    ctx.restore();
  }
}

// Inverse rotation into material coordinates. A is absolute and may span many turns.
export function material([x, y, z], degrees) {
  const a = (degrees * Math.PI) / 180,
    c = Math.cos(a),
    s = Math.sin(a);
  return [x, y * c + z * s, z * c - y * s];
}
export function rotaryPath(m) {
  const count = Math.max(1, Math.ceil(Math.abs(m.a1 - m.a0) / 5)),
    points = [];
  for (let j = 0; j <= count; j++) {
    const u = j / count;
    points.push(
      material(
        m.from.map((v, k) => v + u * (m.to[k] - v)),
        m.a0 + u * (m.a1 - m.a0),
      ),
    );
  }
  return points;
}
