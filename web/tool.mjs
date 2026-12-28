// Shared cutter / shank / holder stack. Missing sizes stay unknown.
// Collision still fills illustrative defaults in setupTool; this module does not.

export function knownMm(value) {
  return typeof value === "number" && Number.isFinite(value) && value > 0
    ? value
    : null;
}

// Shapes that cut like a plain cylinder with a flat end.
export const FLAT_SHAPES = ["straight", "upcut", "downcut", "compression", "face"];

// Outline of the cutting part from the tip up, as [radius, height]. null for a plain cylinder or when
// the sizes that decide the shape are missing. Angles are taken per side.
export function cutterProfile(raw = {}) {
  const flute = knownMm(raw.flute), diameter = knownMm(raw.diameter), kind = raw.tip || raw.shape;
  if (!flute || !diameter) return null;
  // the outline the server worked out from the stated sizes
  if (Array.isArray(raw.profile) && raw.profile.length > 1) return [...(raw.profile[0][0] > 0 ? [[0, 0]] : []), ...raw.profile];
  const arc = (r, to) => Array.from({ length: 13 }, (_, i) => (to * i) / 12).map((q) => [r * Math.sin(q), r * (1 - Math.cos(q))]);
  if (kind === "tapered_ball") {
    const r = knownMm(raw.tip_radius), angle = knownMm(raw.angle_deg) ?? knownMm(raw.catalog_angle_deg);
    if (!r || !angle || angle >= 45) return null;
    const a = (angle * Math.PI) / 180, points = arc(r, Math.PI / 2 - a), [r0, z0] = points.at(-1);
    // The catalog gives the tip as the diameter; the flute then widens to the shank at most.
    const widest = diameter > 2 * r + 1e-6 ? diameter / 2 : (knownMm(raw.shank) ?? Infinity) / 2;
    const top = Math.min(flute, z0 + (widest - r0) / Math.tan(a));
    points.push([r0 + (top - z0) * Math.tan(a), top]);
    if (top < flute - 1e-6) points.push([points.at(-1)[0], flute]);
    return points;
  }
  if (kind === "bull") {
    const r = knownMm(raw.corner_radius), flat = diameter / 2 - r;
    if (!r || flat < -1e-9) return null;
    return [[0, 0], ...arc(r, Math.PI / 2).map(([x, z]) => [flat + x, z]), [diameter / 2, flute]];
  }
  if (kind === "ball") return [...arc(diameter / 2, Math.PI / 2), ...(flute > diameter / 2 ? [[diameter / 2, flute]] : [])];
  if (kind === "vee" || kind === "engraving") {
    const angle = knownMm(raw.angle_deg) ?? knownMm(raw.catalog_angle_deg);
    if (!angle || angle >= 89) return null;
    const r = Math.min(diameter / 2, knownMm(raw.tip_radius) ?? 0), top = Math.min(flute, (diameter / 2 - r) / Math.tan((angle * Math.PI) / 180));
    return [[0, 0], ...(r ? [[r, 0]] : []), [r + top * Math.tan((angle * Math.PI) / 180), top], ...(top < flute - 1e-6 ? [[diameter / 2, flute]] : [])];
  }
  return null;
}

export function describeTool(raw = {}) {
  const diameter = knownMm(raw.diameter);
  const profile = cutterProfile(raw);
  const flute = knownMm(raw.flute);
  const stickout = knownMm(raw.stickout);
  const shank = knownMm(raw.shank);
  const holder = knownMm(raw.holder);
  const holderLength = knownMm(raw.holderLength);
  const length = knownMm(raw.length);
  const shape = raw.shape || "straight";
  const missing = [];
  const notes = [];
  const parts = [];

  if (!diameter) missing.push("diameter");
  if (!flute) missing.push("flute length");
  if (!stickout) missing.push("stickout");
  if (!shank) missing.push("shank Ø");
  if (!holder) missing.push("holder Ø");
  if (!holderLength) missing.push("holder length");
  missing.push("collet");
  missing.push("Makita RT0700 / RT0701 assembly");

  if (!FLAT_SHAPES.includes(shape)) {
    notes.push(
      "Catalog shape " +
        shape +
        (profile ? " · drawn from the stated tip and angle, not measured" : " · profile unverified · envelope only"),
    );
  }
  if (raw.catalog_angle_deg != null) {
    notes.push(
      "Catalog angle " + raw.catalog_angle_deg + "° · convention unverified",
    );
  }
  if (raw.tip_radius != null) {
    notes.push("Catalog tip radius R " + raw.tip_radius + " mm · profile unverified");
  }
  notes.push(
    "Makita RT0700 / RT0701 family confirmed. Assembly dimensions and spindle control unverified.",
  );

  if (diameter && flute) {
    parts.push({
      name: "cutter",
      kind: "cylinder",
      z0: 0,
      z1: flute,
      radius: profile ? Math.max(...profile.map((p) => p[0])) : diameter / 2,
      ...(profile && { profile }),
      label: "Ø " + diameter + " mm · flute " + flute + " mm",
    });
  }

  const shankTop = stickout ?? (length && flute && length > flute ? length : null);
  if (flute && shankTop && shankTop > flute) {
    const radius = shank
      ? Math.max(diameter ?? shank, shank) / 2
      : diameter
        ? diameter / 2
        : shank / 2;
    if (radius) {
      const catalogOnly = !stickout && !!length;
      parts.push({
        name: catalogOnly ? "catalog shank" : "shank",
        kind: "cylinder",
        z0: flute,
        z1: shankTop,
        radius,
        shankUnknown: !shank,
        label: catalogOnly
          ? "Catalog overall length " +
            length +
            " mm · stickout unknown" +
            (shank ? " · shank Ø " + shank + " mm" : " · shank Ø unknown")
          : (shank ? "Shank Ø " + shank + " mm" : "Shank Ø unknown · drawn at cutter Ø") +
            " · stickout " +
            stickout +
            " mm",
      });
    }
  } else if (stickout && flute && stickout < flute) {
    notes.push("Stickout shorter than flute · shank not drawn");
  }

  if (stickout && length && length > stickout && (shank || diameter)) {
    parts.push({
      name: "catalog length",
      kind: "cylinder",
      z0: stickout,
      z1: length,
      radius: (shank ?? diameter) / 2,
      label:
        "Catalog overall length " +
        length +
        " mm beyond stickout · not holder geometry",
    });
  }

  if (stickout && holder && holderLength) {
    parts.push({
      name: "holder",
      kind: "cylinder",
      z0: stickout,
      z1: stickout + holderLength,
      radius: holder / 2,
      label: "Holder Ø " + holder + " mm · length " + holderLength + " mm",
    });
  } else if (stickout && holder) {
    parts.push({
      name: "holder ring",
      kind: "ring",
      z: stickout,
      radius: holder / 2,
      label: "Holder Ø " + holder + " mm · length unknown",
    });
  } else if (holder && !stickout) {
    notes.push("Holder Ø " + holder + " mm recorded · stickout unknown so holder is not placed");
  }

  const top = parts.reduce((z, p) => Math.max(z, p.z1 ?? p.z ?? 0), 0);
  const radius = parts.reduce((r, p) => Math.max(r, p.radius ?? 0), diameter ? diameter / 2 : 1);

  return {
    name: raw.name || "Tool",
    shape,
    diameter,
    flute,
    stickout,
    shank,
    holder,
    holderLength,
    length,
    parts,
    missing,
    notes,
    height: top,
    radius,
  };
}

export function formTool(base, fields) {
  const tool = { ...base };
  for (const [key, value] of Object.entries(fields)) {
    tool[key] = value === "" || value == null || Number.isNaN(value) ? null : value;
  }
  return tool;
}
