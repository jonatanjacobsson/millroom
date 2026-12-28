// Loads web/setup-geometry.json, the single source for the measured router and Z assembly.
// Browser: fetch. Node tests: read the file. Nothing here authorizes machining.
async function load() {
  if (typeof process !== "undefined" && process.versions?.node) {
    const { readFile } = await import("node:fs/promises");
    return JSON.parse(await readFile(new URL("./setup-geometry.json", import.meta.url), "utf8"));
  }
  const response = await fetch("/setup-geometry.json");
  if (!response.ok) throw Error("setup-geometry.json " + response.status);
  return response.json();
}

export const baseGeometry = await load();

// A job may state plate_height_mm (optional). Same rule as rust/crates/server/src/geometry.rs:
// the plate and the router move together, so the nut height at Z top shifts by the same amount.
export function geometryFor(job = {}, base = baseGeometry) {
  const g = structuredClone(base);
  const height = job?.plate_height_mm;
  if (height === undefined || height === null || height === "") return g;
  if (typeof height !== "number" || !Number.isFinite(height) || !(height > 0 && height < 300))
    throw Error("plate_height_mm must be the plate's height above the table in mm");
  g.z.nut_to_table_at_top += height - g.plate.height;
  g.plate.height = height;
  return g;
}
