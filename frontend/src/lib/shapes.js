// The shapes of cutters in plain words, and the sizes each of them is made of. The server works out the
// outline from these sizes; what is missing is asked for, never guessed.
const BEARING = ["bearing_diameter", "bearing_height"];
export const SHAPES = {
  straight: { label: "Straight, flat end" },
  upcut: { label: "Spiral that lifts the chips" },
  downcut: { label: "Spiral that presses down" },
  compression: { label: "Compression spiral" },
  face: { label: "Wide cutter to flatten boards" },
  ball: { label: "Round end" },
  bull: { label: "Flat end with round corners", fields: ["corner_radius"] },
  tapered_ball: { label: "Tapered with a round tip", fields: ["tip_radius", "angle_deg"] },
  vee: { label: "V cutter", fields: ["included_angle_deg", "tip_diameter"] },
  engraving: { label: "Engraving cutter", fields: ["included_angle_deg", "tip_diameter"] },
  roundover: { label: "Rounds an edge", fields: ["profile_radius", ...BEARING, "pilot_diameter"] },
  cove: { label: "Hollows an edge", fields: ["profile_radius", ...BEARING, "pilot_diameter"] },
  ogee: { label: "S-shaped edge", fields: ["profile_radius", ...BEARING, "pilot_diameter"] },
  chamfer: { label: "Bevels an edge", fields: ["angle_deg", ...BEARING, "pilot_diameter"] },
  dovetail: { label: "Dovetail", fields: ["angle_deg"] },
  tslot: { label: "T-slot", fields: ["head_height", "neck_diameter"] },
  keyhole: { label: "Keyhole", fields: ["head_height", "neck_diameter"] },
  drill: { label: "Drill", fields: ["point_angle_deg"] },
};
export const SIZES = {
  corner_radius: "Radius of the corners (mm)", tip_radius: "Radius of the round tip (mm)", angle_deg: "Slope of one side, from upright (degrees)",
  included_angle_deg: "Whole angle of the point (degrees)", tip_diameter: "Width of the point (mm, empty if not known)", profile_radius: "Radius it leaves on the edge (mm)",
  bearing_diameter: "Diameter of the bearing (mm, empty if none)", bearing_height: "Height of the bearing (mm)", pilot_diameter: "Width at the tip without a bearing (mm)",
  head_height: "Height of the wide part (mm)", neck_diameter: "Diameter of the neck above it (mm)", point_angle_deg: "Angle of the point (degrees, empty = 118)",
};
export const SIZE_KEYS = Object.keys(SIZES);
export const sizesOf = (shape) => SHAPES[shape]?.fields ?? [];

// What the review adds to a cutter. It is worked out again from the sizes, so it is not kept.
const WORKED_OUT = ["tip", "profile", "undercut", "neck_cuts", "notes"];

export function readSize(tool, key) {
  if (tool[key] != null) return tool[key];
  if (key === "included_angle_deg") return tool.angle_deg != null ? 2 * tool.angle_deg : tool.catalog_angle_deg;
  if (key === "angle_deg" && tool.included_angle_deg != null) return tool.included_angle_deg / 2;
  if (key === "tip_diameter" && tool.tip_radius != null) return 2 * tool.tip_radius;
  return undefined;
}

// The cutter with a shape and the sizes that belong to it, nothing left over from another shape.
export function shapedTool(base, shape, sizes) {
  const tool = { ...base }, own = sizesOf(shape);
  if (shape in SHAPES) for (const key of [...WORKED_OUT, ...SIZE_KEYS]) delete tool[key];
  if (shape) tool.shape = shape;
  for (const key of own) if (sizes[key] != null && Number.isFinite(sizes[key])) tool[key] = sizes[key];
  return tool;
}

// The material of the start speeds, from what the user calls the wood. "" when it says nothing known.
export const MATERIALS = { softwood: "Pine and other soft wood", hardwood: "Hard wood", plywood: "Plywood", mdf: "MDF", hdpe: "HDPE plastic", acrylic: "Acrylic" };
export function materialOf(text) {
  const t = String(text ?? "").toLowerCase();
  const rules = [
    ["plywood", /ply|faner/], ["mdf", /mdf/], ["acrylic", /acryl|plexi/], ["hdpe", /hdpe|polyeth/],
    ["hardwood", /hard|oak|ash|beech|birch|maple|walnut|cherry|\bek\b|\bask\b|bok|björk|lönn|valnöt/], ["softwood", /soft|pine|spruce|fir|cedar|furu|gran|tall|ceder/],
  ];
  return rules.find(([, words]) => words.test(t))?.[0] ?? "";
}
