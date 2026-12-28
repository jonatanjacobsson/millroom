// Small things this browser remembers: the board and the cutters used last, and which details stay open.
const LAST = "millroom.last", OPEN = "millroom.open", LOADS = "millroom.loads";
function read(key) {
  try {
    return JSON.parse(localStorage.getItem(key)) ?? {};
  } catch {
    return {};
  }
}
function write(key, value) {
  try {
    localStorage.setItem(key, JSON.stringify(value));
  } catch {
    /* Only a convenience. */
  }
}

// { material, stock, tools: { "1": cutter } }. Example values are never remembered.
export const lastSetup = () => read(LAST);
export function keepSetup(job) {
  if (!job || job.synthetic || !Array.isArray(job.stock)) return;
  write(LAST, { material: job.material, stock: job.stock, tools: { ...read(LAST).tools, ...(job.tools ?? (job.tool && { 1: job.tool })) } });
}

// { speed: { check: 1.2, ... }, lines: { "archive/3": 40000 } }: how long programs took to open, see lib/eta.js.
export const lastLoads = () => read(LOADS);
export const keepLoads = (loads) => write(LOADS, loads);

// {@attach stayOpen("name")} on <details>: it opens again if it was open the last time it was used.
export const stayOpen = (name) => (node) => {
  if (read(OPEN)[name]) node.open = true;
  // Only a press of the person counts, not when the page opens it.
  const pressed = (e) => e.target.closest("summary")?.parentElement === node && setTimeout(() => write(OPEN, { ...read(OPEN), [name]: node.open }));
  node.addEventListener("click", pressed);
  return () => node.removeEventListener("click", pressed);
};
